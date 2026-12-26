//! The end-to-end encryption screens of the gallery (ADR 0025 and
//! 0028).

use std::collections::HashSet;

use dioxus::prelude::*;
use pulse_core::AccountId;
use pulse_core::model::{Encryption, Fingerprint, KeyState};
use pulse_core::views::{KnownKeyView, PersonKeys};

use super::fixtures::{NOW, address, at, message, with_file, zone};
use super::gallery::settings;
use super::people::people_tab;
use crate::components::ConfirmDialog;
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::KeyCheckDialog;
use crate::view::encryption::{fill, mark_clear};
use crate::view::key_check::key_check;
use crate::view::timeline::{TimelineItem, build};

/// Every state of an encrypted message: read with each kind of signature,
/// not read for each reason, and one being decrypted.
pub(super) fn encrypted_timeline(s: &Strings) -> Vec<TimelineItem> {
    let sealed = |n: i64, text, outgoing, encryption: Encryption| {
        let id = format!("e{n}@pulse.example");
        let mut view = message(&id, text, at(0, 9, n), outgoing);
        view.message.encryption = Some(encryption);
        view
    };
    let messages = [
        sealed(1, "", false, Encryption::NoKey),
        sealed(2, "", false, Encryption::NotLoaded),
        sealed(3, "", true, Encryption::NotLoaded),
        sealed(4, "", false, Encryption::Damaged),
        sealed(5, "The door code is 0000", false, Encryption::BadSignature),
        sealed(6, "Who is this?", true, Encryption::Unsigned),
        sealed(7, "A new phone, sorry", false, Encryption::UnknownSigner),
        with_file(
            sealed(8, "Here is the contract", false, Encryption::Signed),
            "Contract.pdf",
            184_320,
        ),
        sealed(9, "Thank you!", true, Encryption::Signed),
        message("e10@pulse.example", "Pay here instead", at(0, 9, 10), false),
    ];
    let mut items = build(&messages, None, NOW, &zone(), s);
    fill(&mut items, &HashSet::from([messages[2].message.id]));
    mark_clear(&mut items, s);
    items
}

/// The question before switching encryption on.
pub(super) fn settings_encryption() -> Element {
    let s = use_strings();
    rsx! {
        {settings()}
        ConfirmDialog {
            title: s.encryption_question,
            text: (s.encryption_question_text)("work@company.example"),
            detail: s.encryption_question_detail.to_owned(),
            confirm: s.encryption_turn_on,
            onconfirm: |()| {},
            oncancel: |()| {},
        }
    }
}

/// The question before the key is replaced.
pub(super) fn settings_replace_key() -> Element {
    let s = use_strings();
    rsx! {
        {settings()}
        ConfirmDialog {
            title: s.replace_key_question,
            text: (s.replace_key_text)("me@pulse.example"),
            detail: s.replace_key_detail.to_owned(),
            confirm: s.replace_key_confirm,
            onconfirm: |()| {},
            oncancel: |()| {},
        }
    }
}

/// What is known of Anna's key: `verified`, and whether another one came.
/// `None` until she sent one.
pub(super) fn annas_key(state: Option<(bool, bool)>) -> PersonKeys {
    let number = |digits: &str| Fingerprint::new(digits.repeat(5));
    PersonKeys {
        account: AccountId::new(),
        account_address: address("me@pulse.example"),
        own: number("8C41F02B"),
        known: state.map(|(verified, _)| KnownKeyView {
            fingerprint: number("3FA7D915"),
            verified,
            state: KeyState::Usable,
        }),
        offered: state
            .filter(|(_, changed)| *changed)
            .map(|_| number("B06E72C4")),
    }
}

/// The dialog about the key of somebody who sent none.
pub(super) fn key_unknown() -> Element {
    key_screen(None)
}

/// The dialog about a key nobody compared yet.
pub(super) fn key_compare() -> Element {
    key_screen(Some((false, false)))
}

/// The dialog with the question about another key.
pub(super) fn key_changed() -> Element {
    key_screen(Some((true, true)))
}

fn key_screen(state: Option<(bool, bool)>) -> Element {
    let s = use_strings();
    rsx! {
        {people_tab()}
        KeyCheckDialog {
            address: "anna@northfold.example",
            view: key_check(&annas_key(state), s),
            ondecide: |_| {},
            onfile: |_| {},
            onclose: |()| {},
        }
    }
}
