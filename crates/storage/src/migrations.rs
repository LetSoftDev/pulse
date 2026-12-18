//! Schema migrations, tracked in `PRAGMA user_version`.
//!
//! To change the schema, add `migrations/NNNN_name.sql` to [`MIGRATIONS`].
//! Never edit a migration that has been released.
//!
//! Rules for migration files:
//! - No `BEGIN`/`COMMIT`: the runner wraps each file in a transaction.
//! - `PRAGMA foreign_keys` cannot be changed inside a transaction (SQLite
//!   ignores it), so a migration that rebuilds tables must not rely on it.

use rusqlite::Connection;

use crate::StorageError;
use crate::search_fold::register_search_fold;

/// Every migration, in order. Index + 1 is the schema version it produces.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_mail_data.sql"),
    include_str!("../migrations/0003_bcc.sql"),
    include_str!("../migrations/0004_sync.sql"),
    include_str!("../migrations/0005_drafts.sql"),
];

/// Brings the schema up to date, one transaction per migration.
///
/// Also registers the SQL functions the schema calls (`pulse_fold`): every
/// connection runs this before its first query, so none can miss them.
pub(crate) fn migrate(connection: &mut Connection) -> Result<(), StorageError> {
    register_search_fold(connection)?;
    apply(connection, MIGRATIONS)
}

/// Runs the migrations in `migrations` that the database has not seen yet.
/// Separate from [`migrate`] so tests can feed it their own list.
fn apply(connection: &mut Connection, migrations: &[&str]) -> Result<(), StorageError> {
    let current: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let current = usize::try_from(current).map_err(|_| StorageError::CorruptRow("user_version"))?;
    if current > migrations.len() {
        return Err(StorageError::SchemaTooNew {
            found: current,
            supported: migrations.len(),
        });
    }
    for (version, sql) in (1_i64..).zip(migrations).skip(current) {
        let transaction = connection.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.pragma_update(None, "user_version", version)?;
        transaction.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(connection: &Connection) -> i64 {
        connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn migrate_is_idempotent() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        migrate(&mut connection).unwrap();
        assert_eq!(
            version(&connection),
            i64::try_from(MIGRATIONS.len()).unwrap()
        );
    }

    #[test]
    fn a_failing_migration_rolls_back_ddl_and_version() {
        let mut connection = Connection::open_in_memory().unwrap();
        let result = apply(
            &mut connection,
            &[
                "CREATE TABLE first (x TEXT);",
                "CREATE TABLE second (x TEXT); THIS IS NOT SQL;",
            ],
        );
        assert!(matches!(result, Err(StorageError::Sqlite(_))));
        assert_eq!(version(&connection), 1);
        let tables: Vec<String> = connection
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(tables, ["first"]);
    }

    #[test]
    fn newer_schema_is_refused() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(
            migrate(&mut connection),
            Err(StorageError::SchemaTooNew { found: 99, .. })
        ));
    }
}
