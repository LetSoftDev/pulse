//! Pushing the read marks made in Pulse to the server (`\Seen`). The
//! marks wait in the store (`SyncStateRepo::seen_to_push`), so one made
//! offline or just before a quit is pushed by a later pass.

use pulse_core::model::{Flag, FlagChange, MessageLocation};
use pulse_core::{AccountId, CoreError, CoreResult};

use crate::SyncContext;
use crate::connection::Connection;

/// UIDs per `UID STORE`, so a large backlog never builds one huge command.
const PUSH_CHUNK: usize = 500;

/// Pushes the queued read marks of `account`, grouped by folder and
/// UIDVALIDITY, at most [`PUSH_CHUNK`] UIDs per command. A group the
/// `UID STORE` finds gone (`NotFound`: the folder or its UIDVALIDITY
/// changed) or refuses (`Protocol`: a read-only folder) is cleared too,
/// so it is never retried forever. Any connect error, and `Network`,
/// `Auth` and storage errors, end the pass like any sync error, and the
/// marks stay queued.
pub(crate) async fn push_seen(
    conn: &mut Connection,
    ctx: &SyncContext,
    account: AccountId,
) -> CoreResult<()> {
    let queued = ctx.store.seen_to_push(account).await?;
    for group in groups(&queued) {
        let uids: Vec<u32> = group.iter().map(|location| location.uid).collect();
        let (folder, uidvalidity) = (&group[0].folder, group[0].uidvalidity);
        // A connect error says nothing about this group: it ends the pass
        // (no session was opened, so there is none to drop) and the marks
        // stay queued. Only the STORE's own answer may drop them.
        let result = conn
            .session()
            .await?
            .store_flags(folder, uidvalidity, &uids, FlagChange::Add(Flag::Seen))
            .await;
        match conn.after(result) {
            Ok(()) => {}
            Err(error @ (CoreError::NotFound(_) | CoreError::Protocol(_))) => {
                tracing::debug!(?account, ?error, "read marks dropped");
            }
            Err(error) => return Err(error),
        }
        ctx.store.seen_pushed(account, group).await?;
    }
    Ok(())
}

/// `queued` (sorted by folder, UIDVALIDITY, UID) cut into runs of one
/// folder and UIDVALIDITY, each at most [`PUSH_CHUNK`] long.
fn groups(queued: &[MessageLocation]) -> Vec<&[MessageLocation]> {
    let mut groups = Vec::new();
    let mut rest = queued;
    while let Some(first) = rest.first() {
        let same = rest
            .iter()
            .take(PUSH_CHUNK)
            .take_while(|l| l.folder == first.folder && l.uidvalidity == first.uidvalidity)
            .count();
        let (group, tail) = rest.split_at(same);
        groups.push(group);
        rest = tail;
    }
    groups
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pulse_core::events::EventBus;
    use pulse_core::model::Account;
    use pulse_core::ports::{AccountRepo, ConversationRepo, MessageRepo};
    use pulse_core::services::CredentialService;
    use pulse_core::testing::fixtures::{OWNER, account, batch, incoming};
    use pulse_core::testing::{
        FakeAuthenticator, FakeMimeCodec, FixedClock, InMemoryBlobStore, InMemoryMailServer,
        InMemorySecretStore, InMemoryStore, RecordingNotifier,
    };
    use pulse_core::{Secret, Timestamp};

    use super::*;
    use crate::SyncSettings;

    /// A context over the fakes, with one account whose message in INBOX
    /// (UIDVALIDITY 1, UID 7) is read in Pulse and waits to be pushed.
    async fn queued_mark() -> (Arc<SyncContext>, Account, InMemoryMailServer) {
        let server = InMemoryMailServer::new();
        let secret = Secret::from("owner-pw".to_owned());
        server.add_user(OWNER, &secret);
        let store = Arc::new(InMemoryStore::new());
        let account = account();
        store.insert_account(&account).await.unwrap();
        let clock = Arc::new(FixedClock::new(Timestamp::from_millis(10_000)));
        let credentials = Arc::new(CredentialService::new(
            Arc::new(InMemorySecretStore::new()),
            Arc::new(FakeAuthenticator::new()),
            clock.clone(),
        ));
        credentials.save_password(&account, &secret).await.unwrap();
        let mut message = incoming("m1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
        message.location = Some(at("INBOX", 1, 7));
        let outcome = store
            .ingest(&batch(&account, vec![message], None))
            .await
            .unwrap();
        store.mark_read(outcome.conversations[0]).await.unwrap();
        let ctx = Arc::new(SyncContext {
            store,
            blobs: Arc::new(InMemoryBlobStore::new()),
            transport: Arc::new(server.clone()),
            codec: Arc::new(FakeMimeCodec),
            credentials,
            clock,
            events: EventBus::default(),
            notifier: Arc::new(RecordingNotifier::new()),
            settings: SyncSettings::default(),
        });
        (ctx, account, server)
    }

    /// A connect failure says nothing about the marks: a `Protocol` one
    /// (an untrusted certificate, a login refused without a code) ends
    /// the pass and the marks stay queued for the next one.
    #[tokio::test]
    async fn a_failed_connect_keeps_the_marks_queued() {
        let (ctx, account, server) = queued_mark().await;
        server.fail_next_connection(CoreError::Protocol("untrusted certificate".into()));
        let mut conn = Connection::new(ctx.clone(), account.clone());

        let result = push_seen(&mut conn, &ctx, account.id).await;

        assert!(matches!(result, Err(CoreError::Protocol(_))), "{result:?}");
        assert_eq!(ctx.store.seen_to_push(account.id).await.unwrap().len(), 1);
    }

    fn at(folder: &str, uidvalidity: u32, uid: u32) -> MessageLocation {
        MessageLocation {
            folder: folder.into(),
            uidvalidity,
            uid,
        }
    }

    #[test]
    fn groups_split_by_folder_uidvalidity_and_size() {
        let mut queued = vec![at("Archive", 1, 1), at("INBOX", 1, 1), at("INBOX", 2, 1)];
        queued.extend((1..=u32::try_from(PUSH_CHUNK).unwrap() + 1).map(|uid| at("Sent", 1, uid)));

        let sizes: Vec<usize> = groups(&queued).iter().map(|group| group.len()).collect();

        assert_eq!(sizes, vec![1, 1, 1, PUSH_CHUNK, 1]);
    }
}
