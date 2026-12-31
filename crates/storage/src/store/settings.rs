//! [`SettingsRepo`] on SQLite: one `settings` row per value, defaults
//! for rows never saved.

use async_trait::async_trait;
use pulse_core::CoreResult;
use pulse_core::model::{
    Accent, AutoLock, DarkTheme, LanguageSetting, LightTheme, NotificationContent, OwnMessages,
    Rgb, Settings, SkinTone, Theme,
};
use pulse_core::ports::SettingsRepo;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::SqliteStore;
use super::codec::{enum_value, parse};
use crate::StorageError;

const CONTENT: &str = "notifications.content";
const CHATS: &str = "notifications.chats";
const OTHER_MAIL: &str = "notifications.other_mail";
const NEWSLETTERS: &str = "notifications.newsletters";
const CACHE_BYTES: &str = "attachments.cache_bytes";
const UNDO_SEND: &str = "sending.undo";
const THEME: &str = "appearance.theme";
const LIGHT_THEME: &str = "appearance.light_theme";
const DARK_THEME: &str = "appearance.dark_theme";
const ACCENT: &str = "appearance.accent";
const OWN_ACCENT: &str = "appearance.own_accent";
const OWN_MESSAGES: &str = "appearance.own_messages";
const LANGUAGE: &str = "appearance.language";
const OPEN_AT_LOGIN: &str = "system.open_at_login";
const SHOW_CONTACTS: &str = "system.show_contacts";
const SKIN_TONE: &str = "emoji.skin_tone";
/// Not among [`rows`]: whoever saves the settings leaves it alone.
const AUTO_LOCK: &str = "system.auto_lock";

#[async_trait]
impl SettingsRepo for SqliteStore {
    async fn settings(&self) -> CoreResult<Settings> {
        Ok(self.db.read(load_settings).await?)
    }

    async fn save_settings(&self, settings: &Settings) -> CoreResult<()> {
        let settings = *settings;
        Ok(self
            .db
            .call(move |conn| {
                let transaction = conn.transaction()?;
                save_settings(&transaction, &settings)?;
                transaction.commit()?;
                Ok(())
            })
            .await?)
    }

    async fn auto_lock(&self) -> CoreResult<AutoLock> {
        Ok(self.db.read(load_auto_lock).await?)
    }

    async fn save_auto_lock(&self, auto: AutoLock) -> CoreResult<()> {
        Ok(self
            .db
            .call(move |conn| save(conn, AUTO_LOCK, auto.as_str()))
            .await?)
    }
}

/// Writes every value of `settings`, in the caller's transaction.
pub(super) fn save_settings(conn: &Connection, settings: &Settings) -> Result<(), StorageError> {
    for (key, value) in rows(settings) {
        save(conn, key, &value)?;
    }
    Ok(())
}

fn save(conn: &Connection, key: &str, value: &str) -> Result<(), StorageError> {
    conn.prepare_cached(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )?
    .execute(params![key, value])?;
    Ok(())
}

/// Off if never saved. A value that does not parse is an error, never off.
fn load_auto_lock(conn: &Connection) -> Result<AutoLock, StorageError> {
    let saved: Option<String> = conn
        .prepare_cached("SELECT value FROM settings WHERE key = ?1")?
        .query_row([AUTO_LOCK], |row| row.get(0))
        .optional()?;
    saved.map_or(Ok(AutoLock::Off), |value| {
        enum_value(&value, AutoLock::parse, AUTO_LOCK)
    })
}

/// Every stored row over the defaults. An unknown key (written by a newer
/// Pulse) is ignored; a value that does not parse is `CorruptRow`.
pub(super) fn load_settings(conn: &Connection) -> Result<Settings, StorageError> {
    let mut settings = Settings::default();
    let mut statement = conn.prepare_cached("SELECT key, value FROM settings")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        let value: String = row.get(1)?;
        let notifications = &mut settings.notifications;
        match key.as_str() {
            CONTENT => {
                notifications.content =
                    enum_value(&value, NotificationContent::parse, "notifications.content")?;
            }
            CHATS => notifications.chats = flag(&value, CHATS)?,
            OTHER_MAIL => notifications.other_mail = flag(&value, OTHER_MAIL)?,
            NEWSLETTERS => notifications.newsletters = flag(&value, NEWSLETTERS)?,
            CACHE_BYTES => settings.attachment_cache_bytes = parse(&value, CACHE_BYTES)?,
            UNDO_SEND => settings.undo_send = flag(&value, UNDO_SEND)?,
            THEME => settings.theme = enum_value(&value, Theme::parse, THEME)?,
            LIGHT_THEME => {
                settings.light_theme = enum_value(&value, LightTheme::parse, LIGHT_THEME)?;
            }
            DARK_THEME => {
                settings.dark_theme = enum_value(&value, DarkTheme::parse, DARK_THEME)?;
            }
            ACCENT => settings.accent = enum_value(&value, Accent::parse, ACCENT)?,
            OWN_ACCENT => settings.own_accent = enum_value(&value, Rgb::parse, OWN_ACCENT)?,
            OWN_MESSAGES => {
                settings.own_messages = enum_value(&value, OwnMessages::parse, OWN_MESSAGES)?;
            }
            LANGUAGE => settings.language = enum_value(&value, LanguageSetting::parse, LANGUAGE)?,
            OPEN_AT_LOGIN => settings.open_at_login = flag(&value, OPEN_AT_LOGIN)?,
            SHOW_CONTACTS => settings.show_contacts = flag(&value, SHOW_CONTACTS)?,
            SKIN_TONE => settings.skin_tone = enum_value(&value, SkinTone::parse, SKIN_TONE)?,
            _ => {}
        }
    }
    Ok(settings)
}

fn rows(settings: &Settings) -> [(&'static str, String); 16] {
    let n = &settings.notifications;
    let flag = |on: bool| if on { "1" } else { "0" }.to_owned();
    [
        (CONTENT, n.content.as_str().to_owned()),
        (CHATS, flag(n.chats)),
        (OTHER_MAIL, flag(n.other_mail)),
        (NEWSLETTERS, flag(n.newsletters)),
        (CACHE_BYTES, settings.attachment_cache_bytes.to_string()),
        (UNDO_SEND, flag(settings.undo_send)),
        (THEME, settings.theme.as_str().to_owned()),
        (LIGHT_THEME, settings.light_theme.as_str().to_owned()),
        (DARK_THEME, settings.dark_theme.as_str().to_owned()),
        (ACCENT, settings.accent.as_str().to_owned()),
        (OWN_ACCENT, settings.own_accent.to_string()),
        (OWN_MESSAGES, settings.own_messages.to_string()),
        (LANGUAGE, settings.language.as_str().to_owned()),
        (OPEN_AT_LOGIN, flag(settings.open_at_login)),
        (SHOW_CONTACTS, flag(settings.show_contacts)),
        (SKIN_TONE, settings.skin_tone.as_str().to_owned()),
    ]
}

fn flag(value: &str, what: &'static str) -> Result<bool, StorageError> {
    match value {
        "1" => Ok(true),
        "0" => Ok(false),
        _ => Err(StorageError::CorruptRow(what)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_unknown_key_is_ignored_and_a_bad_value_is_corrupt() {
        let store = SqliteStore::open_in_memory().unwrap();
        store
            .db
            .call(|conn| {
                conn.execute_batch(
                    "INSERT INTO settings VALUES ('from.a.newer.pulse', 'x');
                     INSERT INTO settings VALUES ('notifications.chats', '0');",
                )?;
                Ok(())
            })
            .await
            .unwrap();
        let settings = store.settings().await.unwrap();
        assert!(!settings.notifications.chats);
        store
            .db
            .call(|conn| {
                conn.execute_batch(
                    "UPDATE settings SET value = 'yes' WHERE key = 'notifications.chats'",
                )?;
                Ok(())
            })
            .await
            .unwrap();
        assert!(store.settings().await.is_err());
        store
            .db
            .call(|conn| {
                conn.execute_batch(
                    "UPDATE settings SET value = '1' WHERE key = 'notifications.chats';
                     INSERT INTO settings VALUES ('appearance.theme', 'sepia');",
                )?;
                Ok(())
            })
            .await
            .unwrap();
        assert!(store.settings().await.is_err());
    }
}
