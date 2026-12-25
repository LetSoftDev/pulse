//! Tests of leaving a newsletter.

use super::*;
use crate::MessageId;
use crate::model::UnsubscribeLink;
use crate::ports::MessageRepo;
use crate::testing::fixtures::OWNER;
use crate::testing::server_fixture::ServerFixture;
use crate::testing::{FakeMimeCodec, FakeUnsubscriber};

const ONE_CLICK: &str =
    "List-Unsubscribe: https://news.example/u\r\nList-Unsubscribe-Post: yes\r\n";

struct World {
    server: ServerFixture,
    unsubscriber: Arc<FakeUnsubscriber>,
    service: UnsubscribeService,
}

impl World {
    async fn new() -> Self {
        let server = ServerFixture::new().await;
        let unsubscriber = Arc::new(FakeUnsubscriber::new());
        let service = UnsubscribeService::new(
            server.store.clone(),
            server.sessions.clone(),
            Arc::new(FakeMimeCodec),
            unsubscriber.clone(),
        );
        Self {
            server,
            unsubscriber,
            service,
        }
    }

    /// The `number`-th issue of a newsletter, with these header lines.
    async fn issue(&self, number: i64, headers: &str) -> MessageId {
        let id = format!("n{number}@shop.example");
        let mail = FakeMimeCodec::mail(&id, "news@shop.example", &[OWNER], number * 1_000);
        let raw = [headers.as_bytes(), &mail].concat();
        self.server.arrive(&raw).await
    }

    async fn chat_of(&self, message: MessageId) -> ConversationId {
        let message = self.server.store.message(message).await.unwrap();
        message.conversation_id
    }
}

fn link(url: &str) -> UnsubscribeLink {
    FakeUnsubscriber::new().check(url).unwrap()
}

#[tokio::test]
async fn the_newest_issue_that_says_how_is_the_offer() {
    let world = World::new().await;
    world
        .issue(1, "List-Unsubscribe: https://old.example/u\r\n")
        .await;
    let second = world.issue(2, ONE_CLICK).await;
    let third = world.issue(3, "").await;

    let offer = world.service.offer(world.chat_of(third).await).await;

    assert_eq!(
        offer.unwrap(),
        UnsubscribeOffer {
            message: second,
            subject: Some("Hello".into()),
            date: crate::Timestamp::from_millis(2_000),
            way: UnsubscribeWay::OneClick(link("https://news.example/u")),
        }
    );
}

/// Looking is not asking: the sender must learn nothing before the user
/// agrees, and then exactly once.
#[tokio::test]
async fn only_the_agreed_request_reaches_the_sender() {
    let world = World::new().await;
    let message = world.issue(1, ONE_CLICK).await;
    let chat = world.chat_of(message).await;

    let offer = world.service.offer(chat).await.unwrap();
    assert_eq!(world.unsubscriber.asked(), [""; 0]);

    world.service.unsubscribe(&offer).await.unwrap();
    assert_eq!(world.unsubscriber.asked(), ["https://news.example/u"]);
}

#[tokio::test]
async fn a_failed_request_is_not_repeated() {
    let world = World::new().await;
    let message = world.issue(1, ONE_CLICK).await;
    let chat = world.chat_of(message).await;
    let offer = world.service.offer(chat).await.unwrap();
    let refused = CoreError::Protocol("refused".into());
    world.unsubscriber.fail_with(refused.clone());

    assert_eq!(world.service.unsubscribe(&offer).await, Err(refused));
    assert_eq!(world.unsubscriber.asked().len(), 1);
}

#[tokio::test]
async fn a_page_is_offered_but_never_asked() {
    let world = World::new().await;
    let header = "List-Unsubscribe: http://a.test/ https://page.example/u\r\n";
    let message = world.issue(1, header).await;
    let chat = world.chat_of(message).await;

    let offer = world.service.offer(chat).await.unwrap();
    // The first address is one Pulse does not contact.
    let page = UnsubscribeWay::Page(link("https://page.example/u"));
    assert_eq!(offer.way, page);

    let outcome = world.service.unsubscribe(&offer).await;
    assert!(matches!(outcome, Err(CoreError::Validation(_))));
    assert_eq!(world.unsubscriber.asked(), [""; 0]);
}

#[tokio::test]
async fn without_an_address_the_newest_issue_is_named() {
    let world = World::new().await;
    world.issue(1, "").await;
    let newest = world.issue(2, "").await;

    let offer = world.service.offer(world.chat_of(newest).await).await;
    let offer = offer.unwrap();
    assert_eq!(offer.message, newest);
    assert_eq!(offer.way, UnsubscribeWay::NotOffered);
}

/// The offer leads to that message's original, so it must still be there.
#[tokio::test]
async fn without_an_address_the_message_named_is_still_there() {
    let world = World::new().await;
    let first = world.issue(1, "").await;
    let second = world.issue(2, "").await;
    let chat = world.chat_of(second).await;
    let login = world.server.account.login_name().to_owned();
    world.server.server.expunge(&login, "INBOX", 2);

    let offer = world.service.offer(chat).await.unwrap();
    assert_eq!(offer.message, first);
    assert_eq!(offer.way, UnsubscribeWay::NotOffered);
}

/// An address Pulse refuses is no reason to look at older mail, which may
/// belong to another newsletter.
#[tokio::test]
async fn an_unusable_address_offers_nothing() {
    let world = World::new().await;
    world.issue(1, ONE_CLICK).await;
    let newest = world
        .issue(2, "List-Unsubscribe: https://127.0.0.1/\r\n")
        .await;

    let offer = world.service.offer(world.chat_of(newest).await).await;
    let offer = offer.unwrap();
    assert_eq!(offer.message, newest);
    assert_eq!(offer.way, UnsubscribeWay::NotOffered);
}

#[tokio::test]
async fn only_the_five_newest_are_asked_for() {
    let world = World::new().await;
    world.issue(1, ONE_CLICK).await;
    let mut newest = None;
    for number in 2..=6 {
        newest = Some(world.issue(number, "").await);
    }
    let chat = world.chat_of(newest.unwrap()).await;
    let offer = world.service.offer(chat).await.unwrap();
    assert_eq!(offer.way, UnsubscribeWay::NotOffered);
}

#[tokio::test]
async fn issues_gone_from_the_server_are_passed_over() {
    let world = World::new().await;
    let first = world.issue(1, ONE_CLICK).await;
    let second = world.issue(2, ONE_CLICK).await;
    let chat = world.chat_of(second).await;
    let login = world.server.account.login_name().to_owned();

    world.server.server.expunge(&login, "INBOX", 2);
    let offer = world.service.offer(chat).await.unwrap();
    assert_eq!(offer.message, first);

    world.server.server.expunge(&login, "INBOX", 1);
    let outcome = world.service.offer(chat).await;
    assert!(matches!(outcome, Err(CoreError::NotFound(_))));
}

#[tokio::test]
async fn without_a_connection_the_error_says_so() {
    let world = World::new().await;
    let message = world.issue(1, ONE_CLICK).await;
    let chat = world.chat_of(message).await;
    world.server.server.set_offline(true);
    let outcome = world.service.offer(chat).await;
    assert!(matches!(outcome, Err(CoreError::Network(_))));
}

#[tokio::test]
async fn a_chat_without_received_mail_has_no_offer() {
    let world = World::new().await;
    let outcome = world.service.offer(ConversationId::new()).await;
    assert!(matches!(outcome, Err(CoreError::NotFound(_))));
}
