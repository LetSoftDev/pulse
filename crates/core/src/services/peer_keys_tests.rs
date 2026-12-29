//! Tests of the keys of other people, over the fakes.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

use super::*;
use crate::model::PublicKey;
use crate::ports::{Clock, KeyRepo};
use crate::rules::{LockState, OwnKeyUse};
use crate::testing::FakeOpenPgp;
use crate::testing::fixtures::{addr, mailbox};
use crate::testing::server_fixture::ServerFixture;

const ANNA: &str = "anna@pulse.example";
const BEN: &str = "ben@pulse.example";

/// Anna's first and second key.
fn keys() -> (PublicKey, PublicKey) {
    (FakeOpenPgp::key_of(ANNA, 1), FakeOpenPgp::key_of(ANNA, 2))
}

/// The first key is known, and a minute later the second one came.
async fn changed() -> (ServerFixture, PublicKey, PublicKey) {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let (first, second) = keys();
    f.learns(ANNA, first.clone(), true).await;
    f.clock.advance(Duration::from_secs(60));
    f.learns(ANNA, second.clone(), true).await;
    (f, first, second)
}

async fn known(f: &ServerFixture) -> PeerKey {
    let known = f.store.peer_key(f.account.id, &addr(ANNA)).await;
    known.unwrap().unwrap()
}

/// `key` came with a message dated `date`.
async fn heard(f: &ServerFixture, key: &PublicKey, date: Timestamp) {
    let sent = SentKey {
        key: key.bytes.clone(),
        asks: false,
    };
    let learned = f.keys.learn(&f.account, &addr(ANNA), &sent, date).await;
    learned.unwrap();
}

async fn load(f: &ServerFixture, keys: &[&PublicKey]) -> CoreResult<LoadedKey> {
    let keys: Vec<&[u8]> = keys.iter().map(|key| key.bytes.as_slice()).collect();
    let file = keys.join(&b"; "[..]);
    f.keys.load(f.account.id, &addr(ANNA), file).await
}

/// The first key of a sender stays: another may be somebody else's.
#[tokio::test]
async fn another_key_is_only_offered() {
    let f = ServerFixture::new().await;
    let (first, second) = keys();
    let mut junk = first.clone();
    junk.bytes = b"junk".to_vec();
    f.learns(ANNA, junk, true).await;
    let nothing = f.store.peer_key(f.account.id, &addr(ANNA)).await.unwrap();
    assert_eq!(nothing, None);

    f.learns(ANNA, first.clone(), false).await;
    let old = Timestamp::from_millis(f.clock.now().as_millis() - 1);
    heard(&f, &second, old).await;
    assert_eq!(known(&f).await.offered, [], "that was before");
    f.clock.advance(Duration::from_secs(60));
    f.learns(ANNA, second.clone(), true).await;

    let anna = known(&f).await;
    assert_eq!((anna.public, anna.offered), (first, vec![second]));
    assert!(!anna.asks, "the other key asked, not this one");
}

/// A date in the future would outdo every later message.
#[tokio::test]
async fn a_message_is_never_from_the_future() {
    let f = ServerFixture::new().await;
    let (first, second) = keys();
    let next_year = f.clock.now().plus(Duration::from_secs(365 * 24 * 60 * 60));
    heard(&f, &first, next_year).await;
    assert_eq!(known(&f).await.since, f.clock.now());
    f.clock.advance(Duration::from_secs(60));
    f.learns(ANNA, second.clone(), false).await;
    assert_eq!(known(&f).await.offered, [second]);
}

/// Mail without the wish does not take it back: anybody can write it.
#[tokio::test]
async fn a_sender_who_asked_once_asks() {
    let f = ServerFixture::new().await;
    let (key, _) = keys();
    for (asks, expected) in [(false, false), (true, true), (false, true)] {
        f.learns(ANNA, key.clone(), asks).await;
        assert_eq!(known(&f).await.asks, expected);
    }
}

/// The owner prolonged the key, or withdrew it: it is the same one.
#[tokio::test]
async fn a_newer_copy_of_a_key_replaces_it() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let (first, _) = keys();
    let copy = |at, revoked| FakeOpenPgp::copy_of(&first, Timestamp::from_millis(at), revoked);
    f.learns(ANNA, copy(5, false), false).await;
    let hear = async |key: PublicKey| {
        f.clock.advance(Duration::from_secs(60));
        f.learns(ANNA, key, false).await;
        known(&f).await.public
    };

    assert_eq!(hear(copy(6, false)).await, copy(6, false));
    assert_eq!(hear(copy(4, false)).await, copy(6, false), "an old copy");
    assert_eq!(hear(copy(1, true)).await, copy(1, true));
    assert_eq!(hear(copy(9, false)).await, copy(1, true), "for good");
    let shown = f.keys.of_person(&addr(ANNA)).await.unwrap();
    assert_eq!(shown[0].known.as_ref().unwrap().state, KeyState::Revoked);
}

#[tokio::test]
async fn a_key_that_cannot_be_used_is_not_offered() {
    let f = ServerFixture::new().await;
    let (first, second) = keys();
    let revoked = FakeOpenPgp::copy_of(&second, f.clock.now(), true);
    f.learns(ANNA, revoked.clone(), false).await;
    let nothing = f.store.peer_key(f.account.id, &addr(ANNA)).await.unwrap();
    assert_eq!(nothing, None);
    f.learns(ANNA, first, false).await;
    f.clock.advance(Duration::from_secs(60));
    f.learns(ANNA, revoked, false).await;
    assert_eq!(known(&f).await.offered, []);
}

/// The user reads their own mail anyway, so a copy to them needs no key.
#[tokio::test]
async fn the_readers_of_a_message_are_everybody_else() {
    let f = ServerFixture::new().await;
    let me = f.account.address.as_str().to_owned();
    let to = |to: &[&str], cc: &[&str], bcc: &[&str]| Recipients {
        to: to.iter().map(|at| mailbox(at, None)).collect(),
        cc: cc.iter().map(|at| mailbox(at, None)).collect(),
        bcc: bcc.iter().map(|at| mailbox(at, None)).collect(),
    };
    let now = f.clock.now();
    let readers = async |to: Recipients| f.keys.of_readers(&f.account, &to, now).await.unwrap();
    let key = FakeOpenPgp::key_of(ANNA, 1);
    f.learns(ANNA, key.clone(), true).await;

    let anna = readers(to(&[ANNA], &[&me], &[])).await;
    assert_eq!(anna.keys, std::slice::from_ref(&key));
    assert!(anna.readers.all_ask && !anna.readers.hidden);
    assert_eq!(anna.readers.without_key, []);

    let both = readers(to(&[ANNA], &[BEN], &[])).await;
    assert_eq!(both.readers.without_key, [addr(BEN)]);
    assert!(!both.readers.all_ask);

    let ben = FakeOpenPgp::key_of(BEN, 1);
    f.learns(BEN, ben.clone(), false).await;
    let both = readers(to(&[ANNA], &[BEN], &[&me])).await;
    assert_eq!(both.keys, [key, ben]);
    assert!(!both.readers.all_ask, "Ben did not ask");
    assert!(both.readers.hidden);

    let own = readers(to(&[&me], &[], &[])).await;
    assert!(own.keys.is_empty() && !own.readers.all_ask);
}

/// Mail that says it is from the user must not replace the user's own key.
#[tokio::test]
async fn nobody_can_bring_a_key_for_the_user() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let own = f.store.own_key(f.account.id).await.unwrap().unwrap();
    let me = f.account.address.clone();
    let forged = FakeOpenPgp::key_of(me.as_str(), 9);

    f.learns(me.as_str(), forged, true).await;

    assert_eq!(f.store.peer_key(f.account.id, &me).await.unwrap(), None);
    let known = f.keys.of_sender(&f.account, &me).await.unwrap();
    assert_eq!(known, Some(own.public));

    // Nor for another of their addresses (ADR 0031).
    let work = addr("me@work.example");
    let mut account = f.account.clone();
    account.aliases = vec![work.clone()];
    let forged = SentKey {
        key: FakeOpenPgp::key_of(work.as_str(), 9).bytes,
        asks: true,
    };
    let now = f.clock.now();
    f.keys.learn(&account, &work, &forged, now).await.unwrap();
    assert_eq!(f.store.peer_key(account.id, &work).await.unwrap(), None);
}

/// Nothing goes out encrypted until the user says which key is right.
#[tokio::test]
async fn a_changed_key_is_nobodys_until_the_user_decides() {
    let (f, _, second) = changed().await;
    let to = Recipients {
        to: vec![mailbox(ANNA, None)],
        cc: Vec::new(),
        bcc: Vec::new(),
    };
    let now = f.clock.now();
    let readers = async || f.keys.of_readers(&f.account, &to, now).await.unwrap();

    let before = readers().await;
    assert!(before.keys.is_empty() && before.readers.all_ask);
    assert_eq!(before.readers.changed, [addr(ANNA)]);
    let accept = KeyDecision::Accept(second.fingerprint.clone());
    let decided = f.keys.decide(f.account.id, &addr(ANNA), &accept).await;
    decided.unwrap();

    let after = readers().await;
    assert_eq!(after.keys, [second]);
    assert_eq!(after.readers.changed, []);
}

#[tokio::test]
async fn an_answer_that_comes_too_late_is_refused() {
    let (f, first, second) = changed().await;
    let anna = addr(ANNA);
    let answer = async |decision| f.keys.decide(f.account.id, &anna, &decision).await;
    let before = known(&f).await;

    let late = answer(KeyDecision::Accept(first.fingerprint.clone())).await;
    assert_eq!(late, Err(EncryptionError::KeyChanged.into()));
    assert_eq!(known(&f).await, before);

    answer(KeyDecision::Verified(first.fingerprint))
        .await
        .unwrap();
    answer(KeyDecision::Keep(second.fingerprint)).await.unwrap();
    let after = known(&f).await;
    assert!(after.verified && after.offered.is_empty());
    let nobody = KeyDecision::Verified(after.public.fingerprint);
    let nobody = f.keys.decide(f.account.id, &addr(BEN), &nobody).await;
    assert!(matches!(nobody, Err(CoreError::NotFound(_))), "{nobody:?}");
}

#[tokio::test]
async fn the_user_sees_all_keys_of_a_person() {
    let f = ServerFixture::new().await;
    let shown = async |address: &str| f.keys.of_person(&addr(address)).await.unwrap();
    assert_eq!(shown(ANNA).await, [], "encryption is off");

    let (f, first, second) = changed().await;
    let shown = async |address: &str| f.keys.of_person(&addr(address)).await.unwrap();
    let own = f.store.own_key(f.account.id).await.unwrap().unwrap();
    let anna = shown(ANNA).await;
    let expected = PersonKeys {
        account: f.account.id,
        account_address: f.account.address.clone(),
        own: own.public.fingerprint,
        known: Some(KnownKeyView {
            fingerprint: first.fingerprint,
            verified: false,
            state: KeyState::Usable,
        }),
        offered: Some(second.fingerprint),
    };
    assert_eq!(anna, [expected]);
    let ben = shown(BEN).await;
    assert_eq!((&ben[0].known, &ben[0].offered), (&None, &None));
    assert_eq!(shown(f.account.address.as_str()).await, [], "the user");
}

#[tokio::test]
async fn a_file_brings_the_first_key_or_asks_which_is_right() {
    let f = ServerFixture::new().await;
    let (first, second) = keys();
    let off = load(&f, &[&first]).await;
    assert_eq!(off, Err(EncryptionError::OwnKeyMissing.into()));
    f.keys.enable(f.account.id).await.unwrap();

    assert_eq!(load(&f, &[&first]).await, Ok(LoadedKey::Stored));
    assert_eq!(known(&f).await.public, first);
    assert_eq!(load(&f, &[&first]).await, Ok(LoadedKey::Known));

    // Even if the user said no before: they ask for it themselves.
    let mut anna = known(&f).await;
    anna.declined = vec![second.fingerprint.clone()];
    f.store.save_peer_key(&anna).await.unwrap();
    assert_eq!(load(&f, &[&second]).await, Ok(LoadedKey::Offered));
    let anna = known(&f).await;
    assert_eq!((anna.public, anna.offered), (first, vec![second]));
}

/// What a person gives out after replacing their key: the new one, and the
/// old one revoked.
#[tokio::test]
async fn a_file_with_the_old_key_revoked_brings_both() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let (first, second) = keys();
    f.learns(ANNA, first.clone(), false).await;
    let revoked = FakeOpenPgp::copy_of(&first, f.clock.now(), true);

    let loaded = load(&f, &[&second, &revoked]).await;

    assert_eq!(loaded, Ok(LoadedKey::Offered));
    let anna = known(&f).await;
    assert_eq!((anna.public, anna.offered), (revoked, vec![second]));
}

/// Somebody who did not revoke the old key gives out both.
#[tokio::test]
async fn a_file_with_the_key_in_use_brings_only_a_newer_one() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let (first, second) = keys();
    f.learns(ANNA, first.clone(), false).await;
    assert_eq!(load(&f, &[&second, &first]).await, Ok(LoadedKey::Known));
    assert_eq!(known(&f).await.offered, []);
    let newer = FakeOpenPgp::copy_of(&second, f.clock.now(), false);
    assert_eq!(load(&f, &[&newer, &first]).await, Ok(LoadedKey::Offered));
    assert_eq!(known(&f).await.offered, [newer]);
}

/// The user may be on the phone with her. Whoever has her old key could send
/// it again and again.
#[tokio::test]
async fn no_mail_takes_the_question_back() {
    let (f, first, second) = changed().await;
    let third = FakeOpenPgp::key_of(ANNA, 3);
    for key in [&first, &third] {
        f.clock.advance(Duration::from_secs(60));
        f.learns(ANNA, key.clone(), true).await;
        assert_eq!(known(&f).await.offered.first(), Some(&second));
    }
}

/// The user must not accept a key its owner has withdrawn already.
#[tokio::test]
async fn a_revoked_key_is_not_in_question_any_more() {
    for from_file in [false, true] {
        let (f, first, second) = changed().await;
        f.clock.advance(Duration::from_secs(60));
        let revoked = FakeOpenPgp::copy_of(&second, f.clock.now(), true);
        if from_file {
            let nothing = load(&f, &[&revoked]).await;
            assert_eq!(nothing, Err(EncryptionError::KeyNotUsable.into()));
        } else {
            f.learns(ANNA, revoked, false).await;
        }
        // Whoever stole it still has the copy without the revocation.
        f.clock.advance(Duration::from_secs(60));
        f.learns(ANNA, second, false).await;
        let anna = known(&f).await;
        assert_eq!((anna.public, anna.offered), (first, vec![]), "{from_file}");
    }
}

/// Prolonged by its owner while the user was asking.
#[tokio::test]
async fn an_offered_key_is_kept_up_to_date() {
    let (f, _, second) = changed().await;
    f.clock.advance(Duration::from_secs(60));
    let newer = FakeOpenPgp::copy_of(&second, f.clock.now(), false);
    f.learns(ANNA, newer.clone(), false).await;
    assert_eq!(known(&f).await.offered, std::slice::from_ref(&newer));
    assert_eq!(load(&f, &[&second]).await, Ok(LoadedKey::Offered));
    assert_eq!(known(&f).await.offered, [newer], "the file is older");
}

/// A forged message with the known key, dated now, must not make the owner's
/// own look old.
#[tokio::test]
async fn a_new_key_is_offered_whenever_the_known_one_was_heard_last() {
    let f = ServerFixture::new().await;
    let (first, second) = keys();
    f.learns(ANNA, first.clone(), false).await;
    let written = f.clock.now().plus(Duration::from_secs(30));
    f.clock.advance(Duration::from_secs(60));
    f.learns(ANNA, first, false).await;
    heard(&f, &second, written).await;
    assert_eq!(known(&f).await.offered, [second]);
}

#[tokio::test]
async fn a_huge_key_is_not_taken_from_mail() {
    let f = ServerFixture::new().await;
    let (mut huge, _) = keys();
    huge.bytes.resize(MAX_MAILED_KEY_BYTES + 1, b' ');
    f.learns(ANNA, huge, false).await;
    let nothing = f.store.peer_key(f.account.id, &addr(ANNA)).await.unwrap();
    assert_eq!(nothing, None);
}

/// She asked for encrypted mail: whatever becomes of her key, the lock does
/// not open by itself.
#[tokio::test]
async fn what_becomes_of_a_key_opens_no_lock() {
    let (f, first, second) = changed().await;
    let to = Recipients {
        to: vec![mailbox(ANNA, None)],
        cc: Vec::new(),
        bcc: Vec::new(),
    };
    let closed = async || {
        let readers = f.keys.of_readers(&f.account, &to, f.clock.now()).await;
        LockState::new(None, OwnKeyUse::Ready, readers.unwrap().readers).closed
    };
    assert!(closed().await, "another key came");
    let accept = KeyDecision::Accept(second.fingerprint.clone());
    let decided = f.keys.decide(f.account.id, &addr(ANNA), &accept).await;
    decided.unwrap();
    assert!(closed().await, "it was accepted");
    let revoked = FakeOpenPgp::copy_of(&second, f.clock.now(), true);
    assert_eq!(load(&f, &[&revoked, &first]).await, Ok(LoadedKey::Offered));
    assert!(closed().await, "it was revoked");
    let keep = KeyDecision::Keep(first.fingerprint);
    let kept = f.keys.decide(f.account.id, &addr(ANNA), &keep).await;
    kept.unwrap();
    assert!(closed().await, "nothing is left to encrypt with");
}

#[tokio::test]
async fn a_file_that_brings_no_key_says_why() {
    let f = ServerFixture::new().await;
    f.keys.enable(f.account.id).await.unwrap();
    let (first, second) = keys();
    let ben = FakeOpenPgp::key_of(BEN, 1);
    let mut junk = first.clone();
    junk.bytes = b"junk".to_vec();
    let revoked = FakeOpenPgp::copy_of(&second, f.clock.now(), true);
    let cases = [
        (&junk, EncryptionError::NotAKeyFile),
        (&ben, EncryptionError::NotTheirKey),
        (&revoked, EncryptionError::KeyNotUsable),
    ];
    for known in [false, true] {
        for (key, problem) in cases {
            assert_eq!(load(&f, &[key]).await, Err(problem.into()), "{known}");
        }
        f.learns(ANNA, first.clone(), false).await;
    }
    // One of the two is hers.
    assert_eq!(load(&f, &[&ben, &first]).await, Ok(LoadedKey::Known));
}
