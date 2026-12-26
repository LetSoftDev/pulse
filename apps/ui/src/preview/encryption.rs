//! The end-to-end encryption screens of the gallery (ADR 0025).

use std::collections::HashSet;

use dioxus::prelude::*;
use pulse_core::model::Encryption;

use super::fixtures::{NOW, at, message, with_file, zone};
use super::gallery::settings;
use crate::components::ConfirmDialog;
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::view::encryption::fill;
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
    ];
    let mut items = build(&messages, None, NOW, &zone(), s);
    fill(&mut items, &HashSet::from([messages[2].message.id]));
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
