//! Tests of [`NoticeService`](super::NoticeService).

use super::*;
use crate::events::EventBus;
use crate::model::{
    AutoLock, Category, NotificationContent, NotificationSettings, OutboxState, SendProblem,
    Settings,
};
use crate::ports::{
    AccountRepo, BlockedSenderRepo, ConversationRepo, JoinedAddressRepo, MessageRepo, OutboxRepo,
    SettingsRepo,
};
use crate::services::{SendRequest, SendService};
use crate::testing::fixtures::{OWNER, account, addr, batch, incoming, mailbox};
use crate::testing::{
    FakeAddressBook, FakeOwnerCheck, FixedClock, InMemoryBlobStore, InMemorySecretStore,
    InMemoryStore, RecordingNotifier, RecordingWorkers, mail_writer,
};
use crate::{CoreError, MessageId, Timestamp};

struct Fixture {
    store: Arc<InMemoryStore>,
    notifier: Arc<RecordingNotifier>,
    address_book: Arc<FakeAddressBook>,
    app_lock: Arc<AppLockService>,
    service: NoticeService,
    account: crate::model::Account,
}

async fn fixture() -> Fixture {
    let store = Arc::new(InMemoryStore::new());
    let notifier = Arc::new(RecordingNotifier::new());
    let account = account();
    store.insert_account(&account).await.unwrap();
    let address_book = Arc::new(FakeAddressBook::new());
    let app_lock = Arc::new(AppLockService::new(
        Arc::new(FakeOwnerCheck::new()),
        store.clone(),
        notifier.clone(),
        Arc::new(FixedClock::new(Timestamp::from_millis(0))),
        EventBus::default(),
        AutoLock::Off,
    ));
    let service = NoticeService::new(
        store.clone(),
        notifier.clone(),
        Arc::new(AddressBookService::new(
            address_book.clone(),
            store.clone(),
            EventBus::default(),
        )),
        app_lock.clone(),
    );
    Fixture {
        address_book,
        app_lock,
        store,
        notifier,
        service,
        account,
    }
}

impl Fixture {
    /// Stores one message from `from` (named `name`) with `body`.
    async fn receive(&self, id: &str, from: &str, name: Option<&str>, body: &str) -> MessageId {
        let mut message = incoming(id, from, &[OWNER], 1_000);
        message.from = mailbox(from, name);
        message.body_text = body.into();
        self.store_one(message).await
    }

    /// The user wants the names of the address book.
    async fn read_book(&self) {
        let mut settings = self.store.settings().await.unwrap();
        settings.show_contacts = true;
        self.store.save_settings(&settings).await.unwrap();
        self.service.address_book.read().await.unwrap();
    }

    async fn store_one(&self, message: crate::model::IncomingMessage) -> MessageId {
        let outcome = self
            .store
            .ingest(&batch(&self.account, vec![message], None))
            .await
            .unwrap();
        outcome.inserted[0]
    }

    async fn chat_of(&self, message: MessageId) -> crate::ConversationId {
        self.store.message(message).await.unwrap().conversation_id
    }

    async fn set_content(&self, content: NotificationContent) {
        let mut settings = Settings::default();
        settings.notifications.content = content;
        self.store.save_settings(&settings).await.unwrap();
    }
}

#[tokio::test]
async fn a_new_message_shows_sender_and_text_by_default() {
    let f = fixture().await;
    let id = f
        .receive(
            "m1@pulse.example",
            "anna@pulse.example",
            Some("Anna"),
            "Shall we meet?",
        )
        .await;
    f.service.new_mail(&[id]).await.unwrap();
    let conversation = f.store.message(id).await.unwrap().conversation_id;
    assert_eq!(
        f.notifier.notices(),
        [Notice::NewMessage {
            conversation,
            group: false,
            sender: Some("Anna".into()),
            text: Some("Shall we meet?".into()),
        }]
    );
}

/// macOS keeps what a notice said, out of reach of Pulse's encryption.
#[tokio::test]
async fn the_text_of_an_encrypted_message_is_not_shown() {
    let f = fixture().await;
    let mut message = incoming("e1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    message.body_text = "The secret plan".into();
    message.encryption = Some(crate::model::Encryption::Signed);
    let id = f.store_one(message).await;

    f.service.new_mail(&[id]).await.unwrap();

    let [Notice::NewMessage { sender, text, .. }] = &f.notifier.notices()[..] else {
        panic!("{:?}", f.notifier.notices());
    };
    assert_eq!(sender.as_deref(), Some("anna@pulse.example"));
    assert_eq!(*text, None);
}

#[tokio::test]
async fn a_muted_chat_is_silent_and_others_are_not() {
    let f = fixture().await;
    let anna = f
        .receive("m1@pulse.example", "anna@pulse.example", Some("Anna"), "Hi")
        .await;
    let marek = f
        .receive("m2@pulse.example", "marek@pulse.example", None, "Hello")
        .await;
    let chat = f.store.message(anna).await.unwrap().conversation_id;
    f.store.set_muted(chat, true).await.unwrap();
    f.service.new_mail(&[anna, marek]).await.unwrap();
    assert!(matches!(
        &f.notifier.notices()[..],
        [Notice::NewMessage { sender: Some(sender), .. }] if sender == "marek@pulse.example"
    ));
}

#[tokio::test]
async fn a_sender_without_a_name_is_shown_by_address() {
    let f = fixture().await;
    let id = f
        .receive("m1@pulse.example", "anna@pulse.example", None, "Hi")
        .await;
    f.service.new_mail(&[id]).await.unwrap();
    assert!(matches!(
        &f.notifier.notices()[0],
        Notice::NewMessage { sender: Some(sender), .. } if sender == "anna@pulse.example"
    ));
}

#[tokio::test]
async fn the_content_setting_narrows_the_notice() {
    let f = fixture().await;
    let id = f
        .receive(
            "m1@pulse.example",
            "anna@pulse.example",
            Some("Anna"),
            "Shall we meet?",
        )
        .await;
    f.set_content(NotificationContent::SenderOnly).await;
    f.service.new_mail(&[id]).await.unwrap();
    f.set_content(NotificationContent::Nothing).await;
    f.service.new_mail(&[id]).await.unwrap();
    let shown: Vec<_> = f
        .notifier
        .notices()
        .into_iter()
        .map(|notice| match notice {
            Notice::NewMessage { sender, text, .. } => (sender, text),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(shown, [(Some("Anna".into()), None), (None, None)]);
}

#[tokio::test]
async fn own_read_and_switched_off_mail_does_not_notify() {
    let f = fixture().await;
    let own = f
        .store_one(incoming(
            "m1@pulse.example",
            OWNER,
            &["anna@pulse.example"],
            1_000,
        ))
        .await;
    let mut read = incoming("m2@pulse.example", "ben@pulse.example", &[OWNER], 1_000);
    read.seen = true;
    let read = f.store_one(read).await;
    let newsletter = f
        .receive("m3@pulse.example", "news@pulse.example", None, "Issue 7")
        .await;
    let conversation = f.store.message(newsletter).await.unwrap().conversation_id;
    f.store
        .set_category(conversation, Some(Category::Newsletter))
        .await
        .unwrap();
    let settings = Settings {
        notifications: NotificationSettings {
            newsletters: false,
            ..NotificationSettings::default()
        },
        ..Settings::default()
    };
    f.store.save_settings(&settings).await.unwrap();

    f.service.new_mail(&[own, read, newsletter]).await.unwrap();
    assert!(
        f.notifier.notices().is_empty(),
        "{:?}",
        f.notifier.notices()
    );
}

#[tokio::test]
async fn more_than_three_new_messages_make_one_summary() {
    let f = fixture().await;
    let mut ids = Vec::new();
    for n in 1..=4 {
        let from = format!("person{n}@pulse.example");
        ids.push(
            f.receive(&format!("m{n}@pulse.example"), &from, None, "Hi")
                .await,
        );
    }
    f.service.new_mail(&ids[..3]).await.unwrap();
    assert_eq!(f.notifier.notices().len(), 3);
    f.service.new_mail(&ids).await.unwrap();
    assert_eq!(
        f.notifier.notices().last(),
        Some(&Notice::NewMessages { count: 4 })
    );
    assert_eq!(f.notifier.notices().len(), 4);
}

#[tokio::test]
async fn failed_and_uncertain_sends_notify() {
    let f = fixture().await;
    let chat = f
        .store
        .open_direct(
            f.account.id,
            &mailbox("anna@pulse.example", Some("Anna")),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap();
    let send = SendService::new(
        f.store.clone(),
        Arc::new(InMemoryBlobStore::new()),
        mail_writer(
            f.store.clone(),
            Arc::new(InMemoryBlobStore::new()),
            Arc::new(InMemorySecretStore::new()),
            Arc::new(FixedClock::new(Timestamp::from_millis(5_000))),
        ),
        Arc::new(RecordingWorkers::new()),
        Arc::new(FixedClock::new(Timestamp::from_millis(5_000))),
        EventBus::default(),
    );
    let job = send
        .send(SendRequest {
            conversation: chat.id,
            body_text: "Here is the plan".into(),
            bcc: Vec::new(),
            attachments: Vec::new(),
            reply_to: None,
            forward_of: None,
            encrypted: false,
            reveals_encrypted: false,
            draft_revision: None,
            send_at: None,
            from: None,
            to: None,
            unsigned: false,
        })
        .await
        .unwrap();
    let mut job = f.store.outbox_job(job).await.unwrap();
    f.service.send_problem(&job).await.unwrap();
    assert!(
        f.notifier.notices().is_empty(),
        "a queued job is no problem"
    );
    for (state, problem) in [
        (OutboxState::Failed, SendProblem::Failed),
        (OutboxState::Uncertain, SendProblem::Uncertain),
    ] {
        job.state = state;
        f.service.send_problem(&job).await.unwrap();
        assert_eq!(
            f.notifier.notices().last(),
            Some(&Notice::SendProblem {
                conversation: chat.id,
                problem,
                // The outgoing message keeps the address only.
                recipient: Some("anna@pulse.example".into()),
                text: Some("Here is the plan".into()),
            })
        );
    }
}

#[tokio::test]
async fn a_notifier_error_is_returned_to_the_caller() {
    let f = fixture().await;
    let id = f
        .receive("m1@pulse.example", "anna@pulse.example", None, "Hi")
        .await;
    f.notifier
        .fail_next(CoreError::Protocol("no notification center".into()));
    assert!(f.service.new_mail(&[id]).await.is_err());
}

#[tokio::test]
async fn nothing_new_notifies_nothing() {
    let f = fixture().await;
    f.service.new_mail(&[]).await.unwrap();
    assert!(f.notifier.notices().is_empty());
}

/// A batch's messages are read in one call, not one by one.
#[tokio::test]
async fn new_mail_reads_its_messages_at_once() {
    let f = fixture().await;
    let mut ids = Vec::new();
    for index in 0..10 {
        let from = if index % 2 == 0 {
            "anna@pulse.example"
        } else {
            "ben@pulse.example"
        };
        ids.push(
            f.receive(&format!("n{index}@pulse.example"), from, None, "Hi")
                .await,
        );
    }

    f.service.new_mail(&ids).await.unwrap();

    assert_eq!(f.store.message_reads(), 0);
    assert_eq!(
        f.notifier.notices(),
        vec![Notice::NewMessages { count: 10 }]
    );
}

/// A reminder is asked for by hand: a mute and a category switched off do
/// not hold it back. It names who wrote last, as far as the setting allows.
#[tokio::test]
async fn a_reminder_names_who_wrote_last_even_in_a_quiet_chat() {
    let f = fixture().await;
    let id = f
        .receive("m1@pulse.example", "anna@pulse.example", Some("Anna"), "Hi")
        .await;
    let chat = f.store.message(id).await.unwrap().conversation_id;
    f.store.set_muted(chat, true).await.unwrap();
    let mut settings = Settings::default();
    settings.notifications.chats = false;
    f.store.save_settings(&settings).await.unwrap();

    let expected = |person: Option<&str>, text: Option<&str>| Notice::Reminder {
        conversation: chat,
        no_reply: false,
        person: person.map(str::to_owned),
        text: text.map(str::to_owned),
    };
    f.service.reminders(&[chat]).await.unwrap();
    f.set_content(NotificationContent::SenderOnly).await;
    f.service.reminders(&[chat]).await.unwrap();
    f.set_content(NotificationContent::Nothing).await;
    f.service.reminders(&[chat]).await.unwrap();
    assert_eq!(
        f.notifier.notices(),
        [
            expected(Some("Anna"), Some("Hi")),
            expected(Some("Anna"), None),
            expected(None, None),
        ]
    );
}

#[tokio::test]
async fn a_reminder_about_the_users_own_message_says_nobody_answered() {
    let f = fixture().await;
    let mut sent = incoming("s1@pulse.example", OWNER, &["anna@pulse.example"], 1_000);
    sent.body_text = "Shall I say 10?".into();
    let id = f.store_one(sent).await;
    let conversation = f.store.message(id).await.unwrap().conversation_id;
    let expected = |no_reply| Notice::Reminder {
        conversation,
        no_reply,
        person: Some("anna@pulse.example".into()),
        text: Some("Shall I say 10?".into()),
    };
    // The second: the message went out at the very time of the reminder
    // (*Send later*); nobody had time to answer.
    for at in [2_000, 1_000] {
        let at = Timestamp::from_millis(at);
        let reminder = crate::model::Reminder::new(at, Timestamp::from_millis(500));
        f.store.set_reminder(conversation, reminder).await.unwrap();
        f.service.reminders(&[conversation]).await.unwrap();
    }
    assert_eq!(f.notifier.notices(), [expected(true), expected(false)]);
}

#[tokio::test]
async fn many_reminders_make_one_summary_and_none_make_nothing() {
    let f = fixture().await;
    f.service.reminders(&[]).await.unwrap();
    assert!(f.notifier.notices().is_empty());
    let chats: Vec<_> = (0..4).map(|_| crate::ConversationId::new()).collect();
    f.service.reminders(&chats).await.unwrap();
    assert_eq!(f.notifier.notices(), [Notice::Reminders { count: 4 }]);
}

/// One chat's failure keeps no other from being shown: they are back in
/// the list and are not looked for again.
#[tokio::test]
async fn a_failed_reminder_notice_does_not_stop_the_next() {
    let f = fixture().await;
    let chats = [crate::ConversationId::new(), crate::ConversationId::new()];
    f.notifier
        .fail_next(CoreError::Protocol("no notification center".into()));
    assert!(f.service.reminders(&chats).await.is_err());
    let notices = f.notifier.notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(
        matches!(&notices[0], Notice::Reminder { conversation, .. } if *conversation == chats[1])
    );
}

/// The notice names the sender only: its *Reply* must say who gets it.
#[tokio::test]
async fn a_message_to_several_people_is_marked() {
    let f = fixture().await;
    let to = [OWNER, "bo@pulse.example"];
    let message = incoming("g1@pulse.example", "anna@pulse.example", &to, 1_000);
    let id = f.store_one(message).await;
    f.service.new_mail(&[id]).await.unwrap();
    let notices = f.notifier.notices();
    assert!(matches!(
        notices[..],
        [Notice::NewMessage { group: true, .. }]
    ));
}

/// Also in a thread with others.
#[tokio::test]
async fn a_blocked_sender_is_silent() {
    let f = fixture().await;
    let spam = crate::testing::fixtures::addr("win@casino.example");
    f.store.block_sender(&spam).await.unwrap();
    let blocked = f
        .receive("m1@pulse.example", spam.as_str(), None, "You won")
        .await;
    let anna = f
        .receive("m2@pulse.example", "anna@pulse.example", Some("Anna"), "Hi")
        .await;

    let to = [OWNER, "anna@pulse.example"];
    let mut in_thread = incoming("g2@pulse.example", spam.as_str(), &to, 3_000);
    in_thread.references = vec!["g1@pulse.example".into()];
    let thread = f.store_one(in_thread).await;

    f.service.new_mail(&[blocked, anna, thread]).await.unwrap();

    let [Notice::NewMessage { sender, .. }] = &f.notifier.notices()[..] else {
        panic!("{:?}", f.notifier.notices());
    };
    assert_eq!(sender.as_deref(), Some("Anna"));
}

/// A name in the user's address book goes before the one the sender chose,
/// for every address of theirs; what the user hides stays hidden.
#[tokio::test]
async fn people_have_their_names_from_the_address_book() {
    let f = fixture().await;
    f.address_book.add("Mum", &["anna@home.example"]);
    let (home, work) = (addr("anna@home.example"), addr("anna@work.example"));
    f.store.join_addresses(&work, &home).await.unwrap();
    f.read_book().await;
    let ids = [
        f.receive("1@x.example", "anna@home.example", Some("A. Weber"), "Hi")
            .await,
        f.receive("2@x.example", "anna@work.example", None, "Hi")
            .await,
        f.receive("3@x.example", "ben@pulse.example", Some("Ben"), "Hi")
            .await,
    ];
    f.service.new_mail(&ids).await.unwrap();
    f.service
        .reminders(&[f.chat_of(ids[0]).await])
        .await
        .unwrap();
    f.service
        .reply_failed(f.chat_of(ids[1]).await)
        .await
        .unwrap();
    f.set_content(NotificationContent::Nothing).await;
    f.service.new_mail(&ids[..1]).await.unwrap();
    let names = f.notifier.notices().into_iter().map(|notice| match notice {
        Notice::NewMessage { sender, .. } => sender,
        Notice::Reminder { person, .. } => person,
        Notice::SendProblem { recipient, .. } => recipient,
        _ => None,
    });
    let mum = || Some("Mum".to_owned());
    let expected = [mum(), mum(), Some("Ben".to_owned()), mum(), mum(), None];
    assert_eq!(names.collect::<Vec<_>>(), expected);
}

/// The notice is all that is seen of a forged sender, so it has the address.
#[tokio::test]
async fn a_known_name_on_a_new_address_comes_with_the_address() {
    let f = fixture().await;
    let anna = ("anna@work.example", Some("Anna Novak"));
    f.receive("a1@x.example", anna.0, anna.1, "Hi").await;
    let answer = incoming("a2@x.example", OWNER, &[anna.0], 2_000);
    f.store_one(answer).await;
    let known = f.receive("a3@x.example", anna.0, anna.1, "Hi").await;
    let new = f
        .receive("s1@x.example", "x@other.example", anna.1, "Pay")
        .await;
    f.service.new_mail(&[known, new]).await.unwrap();
    let senders = f.notifier.notices().into_iter().map(|notice| match notice {
        Notice::NewMessage { sender, .. } => sender.unwrap(),
        other => panic!("{other:?}"),
    });
    let senders: Vec<_> = senders.collect();
    assert_eq!(senders, ["Anna Novak", "x@other.example (Anna Novak)"]);
}

impl Fixture {
    async fn lock(&self) {
        let auto = AutoLock::Hour;
        self.app_lock.set_auto(auto, "test").await.unwrap();
        self.app_lock.lock().await.unwrap();
    }
}

#[tokio::test]
async fn while_locked_a_notice_only_counts() {
    let f = fixture().await;
    let one = f
        .receive("a", "anna@pulse.example", Some("Anna"), "secret")
        .await;
    f.lock().await;
    f.service.new_mail(&[one]).await.unwrap();
    // Without a chat: no buttons, and nothing to click through to.
    assert_eq!(f.notifier.notices(), [Notice::NewMessages { count: 1 }]);
}

#[tokio::test]
async fn while_locked_reminders_and_problems_name_nobody() {
    let f = fixture().await;
    let id = f
        .receive("a", "anna@pulse.example", Some("Anna"), "secret")
        .await;
    let chat = f.store.message(id).await.unwrap().conversation_id;
    f.lock().await;
    f.service.reminders(&[chat]).await.unwrap();
    f.service.reply_failed(chat).await.unwrap();
    assert!(matches!(
        &f.notifier.notices()[..],
        [
            Notice::Reminder {
                person: None,
                text: None,
                ..
            },
            Notice::SendProblem {
                recipient: None,
                text: None,
                ..
            },
        ]
    ));
}

/// Locks Pulse while a notice is on its way to the screen.
struct LocksMeanwhile {
    shown: RecordingNotifier,
    lock: std::sync::OnceLock<Arc<AppLockService>>,
}

#[async_trait::async_trait]
impl Notifier for LocksMeanwhile {
    async fn notify(&self, notice: Notice) -> CoreResult<()> {
        if let Some(lock) = self.lock.get() {
            lock.lock().await?;
        }
        self.shown.notify(notice).await
    }

    async fn withdraw(&self, conversations: &[ConversationId]) -> CoreResult<()> {
        self.shown.withdraw(conversations).await
    }

    async fn withdraw_all(&self) -> CoreResult<()> {
        self.shown.withdraw_all().await
    }
}

#[tokio::test]
async fn a_notice_shown_as_pulse_locks_is_taken_back() {
    let f = fixture().await;
    let id = f
        .receive("a", "anna@pulse.example", Some("Anna"), "secret")
        .await;
    f.app_lock.set_auto(AutoLock::Hour, "test").await.unwrap();
    let notifier = Arc::new(LocksMeanwhile {
        shown: RecordingNotifier::new(),
        lock: std::sync::OnceLock::new(),
    });
    let _ = notifier.lock.set(f.app_lock.clone());
    let service = NoticeService::new(
        f.store.clone(),
        notifier.clone(),
        crate::testing::no_address_book(f.store.clone()),
        f.app_lock.clone(),
    );
    service.new_mail(&[id]).await.unwrap();
    assert_eq!(notifier.shown.notices().len(), 1);
    assert_eq!(notifier.shown.withdrawals(), 1);
}
