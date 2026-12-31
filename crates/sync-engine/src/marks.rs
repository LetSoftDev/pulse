//! Read marks and stars between Pulse and the server: taking over what the
//! server says, and pushing those made in Pulse (`\Seen` and `\Flagged` set or
//! removed). The marks wait in the store
//! (`MarkRepo::marks_to_push`), so one made offline or just
//! before a quit is pushed by a later pass.

use pulse_core::events::CoreEvent;
use pulse_core::model::{FlagBatch, ServerMark};
use pulse_core::{AccountId, CoreError, CoreResult};

use crate::SyncContext;
use crate::connection::Connection;

/// UIDs per `UID STORE`, so a large backlog never builds one huge command.
const PUSH_CHUNK: usize = 500;

/// Pushes the queued marks of `account`, grouped by flag, folder,
/// UIDVALIDITY and state, at most [`PUSH_CHUNK`] UIDs per command. A group the
/// `UID STORE` finds gone (`NotFound`: the folder or its UIDVALIDITY
/// changed) or refuses (`Protocol`: a read-only folder) is cleared too,
/// so it is never retried forever: the message keeps its state here. Any connect error, and `Network`,
/// `Auth` and storage errors, end the pass like any sync error, and the
/// marks stay queued.
pub(crate) async fn push_marks(
    conn: &mut Connection,
    ctx: &SyncContext,
    account: AccountId,
) -> CoreResult<()> {
    let queued = ctx.store.marks_to_push(account).await?;
    for group in groups(&queued) {
        let uids: Vec<u32> = group.iter().map(|mark| mark.location.uid).collect();
        let (at, change) = (&group[0].location, group[0].change());
        // A connect error says nothing about this group: it ends the pass
        // (no session was opened, so there is none to drop) and the marks
        // stay queued. Only the STORE's own answer may drop them.
        let result = conn
            .session()
            .await?
            .store_flags(&at.folder, at.uidvalidity, &uids, change)
            .await;
        match conn.after(result) {
            Ok(()) => ctx.store.marks_pushed(account, group).await?,
            Err(error @ (CoreError::NotFound(_) | CoreError::Protocol(_))) => {
                tracing::debug!(?account, ?error, "marks dropped");
                ctx.store.marks_refused(account, group).await?;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Takes over what the server says about messages in `folder`, and tells the
/// UI what changed.
pub(crate) async fn take_over_flags(
    ctx: &SyncContext,
    account: AccountId,
    folder: &str,
    batch: &FlagBatch,
) -> CoreResult<()> {
    let changed = ctx
        .store
        .apply_server_flags(account, folder, batch.uidvalidity, &batch.flags)
        .await?;
    if !changed.is_empty() {
        ctx.events
            .publish(CoreEvent::ConversationsChanged { account });
    }
    for conversation in changed {
        ctx.events
            .publish(CoreEvent::MessagesChanged { conversation });
    }
    Ok(())
}

/// `queued` (sorted by flag, folder, UIDVALIDITY, UID) cut into runs of one flag,
/// folder, UIDVALIDITY and state, each at most [`PUSH_CHUNK`] long.
fn groups(queued: &[ServerMark]) -> Vec<&[ServerMark]> {
    let mut groups = Vec::new();
    let mut rest = queued;
    while let Some(first) = rest.first() {
        let same = rest
            .iter()
            .take(PUSH_CHUNK)
            .take_while(|mark| {
                mark.change() == first.change()
                    && mark.location.folder == first.location.folder
                    && mark.location.uidvalidity == first.location.uidvalidity
            })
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
    use pulse_core::model::{Account, Mark, MessageLocation};
    use pulse_core::ports::{AccountRepo, MarkRepo, MessageRepo};
    use pulse_core::services::CredentialService;
    use pulse_core::testing::fixtures::{OWNER, account, batch, incoming};
    use pulse_core::testing::{
        FakeAuthenticator, FixedClock, InMemoryBlobStore, InMemoryMailServer, InMemorySecretStore,
        InMemoryStore, RecordingNotifier, mail_reader, mail_writer, no_address_book, no_app_lock,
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
        let secrets = Arc::new(InMemorySecretStore::new());
        let blobs = Arc::new(InMemoryBlobStore::new());
        let (_, reader) = mail_reader(store.clone(), secrets.clone(), clock.clone());
        let writer = mail_writer(store.clone(), blobs.clone(), secrets.clone(), clock.clone());
        let credentials = Arc::new(CredentialService::new(
            secrets,
            Arc::new(FakeAuthenticator::new()),
            clock.clone(),
        ));
        credentials.save_password(&account, &secret).await.unwrap();
        let mut message = incoming("m1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
        message.location = Some(read("INBOX", 1, 7).location);
        let outcome = store
            .ingest(&batch(&account, vec![message], None))
            .await
            .unwrap();
        store.mark_read(outcome.conversations[0]).await.unwrap();
        let ctx = Arc::new(SyncContext {
            store: store.clone(),
            blobs,
            transport: Arc::new(server.clone()),
            reader,
            writer,
            credentials,
            clock,
            events: EventBus::default(),
            notifier: Arc::new(RecordingNotifier::new()),
            address_book: no_address_book(store.clone()),
            app_lock: no_app_lock(store.clone()),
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

        let result = push_marks(&mut conn, &ctx, account.id).await;

        assert!(matches!(result, Err(CoreError::Protocol(_))), "{result:?}");
        assert_eq!(ctx.store.marks_to_push(account.id).await.unwrap().len(), 1);
    }

    fn read(folder: &str, uidvalidity: u32, uid: u32) -> ServerMark {
        ServerMark {
            location: MessageLocation {
                folder: folder.into(),
                uidvalidity,
                uid,
            },
            mark: Mark::Read,
            set: true,
        }
    }

    #[test]
    fn groups_split_by_folder_uidvalidity_flag_state_and_size() {
        let mut queued = vec![
            read("Archive", 1, 1),
            read("INBOX", 1, 1),
            read("INBOX", 2, 1),
            ServerMark {
                set: false,
                ..read("INBOX", 2, 2)
            },
            ServerMark {
                mark: Mark::Star,
                ..read("INBOX", 2, 3)
            },
        ];
        queued.extend((1..=u32::try_from(PUSH_CHUNK).unwrap() + 1).map(|uid| read("Sent", 1, uid)));

        let sizes: Vec<usize> = groups(&queued).iter().map(|group| group.len()).collect();

        assert_eq!(sizes, vec![1, 1, 1, 1, 1, PUSH_CHUNK, 1]);
    }
}
