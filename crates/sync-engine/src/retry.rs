//! Fetching unreadable messages again: a refusal or a missing body may
//! have been the server's trouble, not the message's
//! ([`UNREADABLE_RETRY_GAPS`](pulse_core::model::UNREADABLE_RETRY_GAPS)).

use pulse_core::model::Account;
use pulse_core::services::IngestService;
use pulse_core::{CoreResult, MessageId};

use crate::SyncContext;
use crate::connection::Connection;
use crate::fetch::{Source, fetch_range};

/// Records fetched again per pass, so a long list never delays new mail.
const RETRIES_PER_PASS: usize = 10;

/// What fetching the due records again stored.
#[derive(Debug, Default)]
pub(crate) struct Retried {
    /// Messages stored.
    pub(crate) inserted: usize,
    /// Those of them whose record was found among arriving mail: new mail
    /// to notify.
    pub(crate) arrived: Vec<MessageId>,
}

/// Fetches the folder's due records again: a message read now is stored
/// (which ends its record), one that fails again is rescheduled, and one
/// no longer in the folder is forgotten. While the server withholds the
/// folder's mail the records are left as they are.
pub(crate) async fn retry_unreadable(
    conn: &mut Connection,
    ctx: &SyncContext,
    ingest: &IngestService,
    account: &Account,
    source: &Source<'_>,
) -> CoreResult<Retried> {
    let now = ctx.clock.now();
    let due = ctx
        .store
        .unreadable_due(account.id, source.folder, now)
        .await?;
    let mut retried = Retried::default();
    for record in due
        .into_iter()
        // Records of an older UIDVALIDITY go with the folder's reset.
        .filter(|record| record.location.uidvalidity == source.uidvalidity)
        .take(RETRIES_PER_PASS)
    {
        let uid = record.location.uid;
        let fetched = fetch_range(conn, ctx, source, uid..=uid).await?;
        if fetched.withheld {
            // Nothing is sent from the folder now: the records wait, due,
            // for a later pass.
            break;
        }
        if let Some(failed) = fetched.unreadable.first() {
            let again = record.failed_again(failed.reason, now);
            ingest
                .ingest_folder(account, Vec::new(), vec![again], None)
                .await?;
        } else if fetched.messages.is_empty() {
            ctx.store
                .forget_unreadable(account.id, &record.location)
                .await?;
        } else {
            let outcome = ingest
                .ingest_folder(account, fetched.messages, Vec::new(), None)
                .await?;
            retried.inserted += outcome.inserted.len();
            if record.arrived {
                retried.arrived.extend(outcome.inserted);
            }
        }
    }
    Ok(retried)
}
