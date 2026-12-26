//! What the user is told about encrypted messages.

use pulse_core::model::{AccountActivity, Direction, Fingerprint};

use super::*;
use crate::i18n::{EN, RU};
use crate::preview::fixtures::{NOW, account, message, zone};
use crate::view::timeline::{BubbleView, build};

fn sealed(id: &str, text: &str, encryption: Encryption) -> MessageView {
    let mut view = message(id, text, NOW, false);
    view.message.encryption = Some(encryption);
    view
}

fn bubbles(messages: &[MessageView]) -> Vec<BubbleView> {
    let items = build(messages, None, NOW, &zone(), &EN);
    let bubbles = items.into_iter().filter_map(|item| match item {
        TimelineItem::Message(bubble) => Some(*bubble),
        _ => None,
    });
    bubbles.collect()
}

#[test]
fn a_message_that_was_read_says_whose_signature_it_has() {
    for (encryption, text, wrong) in [
        (Encryption::Unsigned, EN.encrypted_unsigned, false),
        (Encryption::Signed, EN.encrypted_signed, false),
        (
            Encryption::UnknownSigner,
            EN.encrypted_unknown_signer,
            false,
        ),
        (Encryption::BadSignature, EN.encrypted_bad_signature, true),
    ] {
        let bubble = bubbles(&[sealed("e@pulse.example", "Hi", encryption)]).remove(0);
        let expected = EncryptionView::Read {
            mark: text,
            danger: wrong,
        };
        assert_eq!(bubble.encryption, Some(expected));
        assert!(bubble.can_forward && bubble.can_reply);
    }
    let mut mine = sealed("o@pulse.example", "Hi", Encryption::Signed);
    mine.message.direction = Direction::Outgoing;
    let mark = bubbles(&[mine]).remove(0).encryption;
    assert!(
        matches!(mark, Some(EncryptionView::Read { mark, .. }) if mark == EN.encrypted_signed_by_you)
    );
    let plain = bubbles(&[message("m@pulse.example", "Hi", NOW, false)]).remove(0);
    assert_eq!(plain.encryption, None);
    assert!(plain.can_forward);
}

#[test]
fn a_locked_message_says_why_and_cannot_be_forwarded() {
    for (encryption, why, offered) in [
        (Encryption::NoKey, EN.locked_no_key, Decrypt::Offered),
        (
            Encryption::NotLoaded,
            EN.locked_not_loaded,
            Decrypt::Offered,
        ),
        (Encryption::Damaged, EN.locked_damaged, Decrypt::No),
    ] {
        let bubble = bubbles(&[sealed("e@pulse.example", "", encryption)]).remove(0);
        let expected = EncryptionView::Locked {
            reason: why,
            decrypt: offered,
        };
        assert_eq!(bubble.encryption, Some(expected));
        assert!(!bubble.can_forward && bubble.can_reply);
    }
}

#[test]
fn only_the_message_being_decrypted_waits() {
    let messages = [
        sealed("e1@pulse.example", "", Encryption::NoKey),
        sealed("e2@pulse.example", "", Encryption::NoKey),
    ];
    let mut items = build(&messages, None, NOW, &zone(), &EN);

    fill(&mut items, &HashSet::from([messages[1].message.id]));

    let states = items.iter().filter_map(|item| match item {
        TimelineItem::Message(bubble) => match bubble.encryption {
            Some(EncryptionView::Locked { decrypt, .. }) => Some(decrypt),
            _ => None,
        },
        _ => None,
    });
    assert_eq!(
        states.collect::<Vec<_>>(),
        [Decrypt::Offered, Decrypt::Running]
    );
}

#[test]
fn a_quote_of_a_locked_message_is_not_empty() {
    let mut answer = message("a@pulse.example", "What was that?", NOW, true);
    answer.message.in_reply_to = Some("e@pulse.example".into());
    let messages = [sealed("e@pulse.example", "", Encryption::NoKey), answer];
    let quote = bubbles(&messages).remove(1).quote;
    assert_eq!(
        quote.map(|quote| quote.text).as_deref(),
        Some("Encrypted message")
    );
}

#[test]
fn an_answer_is_to_the_chosen_message_or_the_last() {
    let secret = sealed("e@pulse.example", "Hi", Encryption::Signed);
    let plain = message("m@pulse.example", "Hi", NOW, false);
    let (secret_id, plain_id) = (secret.message.id, plain.message.id);

    let messages = [secret, plain];

    assert!(!answers_encrypted(&messages, None));
    assert!(answers_encrypted(&messages[..1], None));
    assert!(answers_encrypted(&messages, Some(secret_id)));
    assert!(!answers_encrypted(&messages, Some(plain_id)));
    assert!(!answers_encrypted(&[], None));
}

#[test]
fn a_fingerprint_is_read_in_groups() {
    let mut view = account("me@pulse.example", AccountActivity::Idle);
    assert_eq!(encryption_row(&view).fingerprint, None);
    view.encryption_key = Some(Fingerprint::new("4F1C09AB27"));
    let row = encryption_row(&view);
    assert_eq!(row.fingerprint.as_deref(), Some("4F1C 09AB 27"));
    assert_eq!(row.address, "me@pulse.example");
}

/// A signature says "the key we saw before", never "verified".
#[test]
fn no_wording_promises_who_the_sender_is() {
    for s in [&EN, &RU] {
        for text in [s.encrypted_signed, s.encrypted_unsigned, s.encryption_note] {
            let text = text.to_lowercase();
            for promise in [
                "verified",
                "проверен ",
                "подлинн",
                "genuine",
                "anonym",
                "аноним",
            ] {
                assert!(!text.contains(promise), "{text}");
            }
        }
    }
}

/// The closed lock beside the composer must not vouch for it.
#[test]
fn a_message_in_the_clear_stands_out_in_an_encrypted_chat() {
    let mut mine = message("o@pulse.example", "Hi", NOW, true);
    mine.message.direction = Direction::Outgoing;
    let messages = [
        message("m@pulse.example", "Pay here", NOW, false),
        sealed("e@pulse.example", "Hi", Encryption::Signed),
        mine,
    ];
    let mut items = build(&messages, None, NOW, &zone(), &EN);
    mark_clear(&mut items, &EN);
    let marks = items.into_iter().filter_map(|item| match item {
        TimelineItem::Message(bubble) => {
            assert!(bubble.can_forward);
            Some(matches!(
                bubble.encryption,
                Some(EncryptionView::Clear { .. })
            ))
        }
        _ => None,
    });
    // Anybody can write in the user's name, too.
    assert_eq!(marks.collect::<Vec<_>>(), [true, false, true]);
}
