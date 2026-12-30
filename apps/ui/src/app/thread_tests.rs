//! A thread of several people over `FakeCore`.

use pulse_core::ports::MessageRepo;
use pulse_core::testing::FakeCore;
use pulse_core::testing::fixtures::{OWNER, batch, incoming};

use super::harness::Harness;
use super::tests::open_with_composer;

/// Two people wrote to a thread: it says who wrote, and who gets the answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_shows_its_authors_and_who_gets_the_answer() {
    let fake = FakeCore::new().await;
    let to = [OWNER, "ben@pulse.example"];
    let mail = incoming("t1@pulse.example", "anna@pulse.example", &to, 1_000);
    let mail = batch(&fake.world.account, vec![mail], None);
    let id = fake.world.store.ingest(&mail).await.unwrap().conversations[0];
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, id).await;
    let html = app
        .until("the recipients", |html| html.contains("<summary>To: "))
        .await;
    assert!(
        html.contains("To: anna@pulse.example, ben@pulse.example"),
        "{html}"
    );
    let author = html.split("author-line").nth(1).unwrap_or_default();
    assert!(author[..200].contains("anna@pulse.example"), "{html}");
}

/// The thread is called what it began with; a line says where its people
/// turned to something else.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_subject_shows_where_it_begins() {
    let fake = FakeCore::new().await;
    let to = [OWNER, "ben@pulse.example"];
    let mail = |id: &str, subject: &str, date: i64| {
        let mut mail = incoming(id, "anna@pulse.example", &to, date);
        mail.references = vec!["t1@pulse.example".into()];
        mail.subject = Some(subject.into());
        mail
    };
    let mails = vec![
        mail("t1@pulse.example", "Moving", 1_000),
        mail("t2@pulse.example", "Re: Moving", 2_000),
        mail("t3@pulse.example", "Fwd: Boxes", 3_000),
    ];
    let mail = batch(&fake.world.account, mails, None);
    let id = fake.world.store.ingest(&mail).await.unwrap().conversations[0];
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, id).await;
    let html = app
        .until("the last message", |html| {
            html.contains("Body of t3@pulse.example")
        })
        .await;
    let line = html.find(r#"aria-label="Subject: Boxes""#);
    let last = html.rfind("Body of t3@pulse.example");
    assert!(line.is_some() && line < last, "{html}");
    assert_eq!(html.matches(r#"class="subject""#).count(), 1, "{html}");
}
