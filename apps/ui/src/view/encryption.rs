//! End-to-end encryption as the user sees it (ADR 0025): the mark of an
//! encrypted message, what stands for one that could not be read, and the
//! accounts' keys in Settings.
//!
//! The words promise no more than Pulse checked: a signature matches a key
//! seen before, it does not prove who the sender is.

use std::collections::HashSet;

use pulse_core::model::Encryption;
use pulse_core::views::{AccountView, MessageView};
use pulse_core::{AccountId, MessageId};

use super::timeline::TimelineItem;
use crate::i18n::Strings;

/// What a bubble says about its message's encryption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncryptionView {
    /// It was read: a line under the bubble.
    Read {
        /// That it was encrypted, and about its signature.
        mark: &'static str,
        /// Whether the signature is wrong.
        danger: bool,
    },
    /// It was not encrypted, in a chat whose lock is closed: a line under the
    /// bubble.
    Clear {
        /// That.
        mark: &'static str,
    },
    /// It was not read: this stands instead of its text.
    Locked {
        /// Why.
        reason: &'static str,
        /// Whether *Decrypt* is offered.
        decrypt: Decrypt,
    },
}

/// *Decrypt* on a message that was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decrypt {
    /// Would change nothing.
    No,
    /// Can be tried.
    Offered,
    /// Under way.
    Running,
}

impl EncryptionView {
    /// Whether the message was read.
    #[must_use]
    pub const fn is_read(self) -> bool {
        matches!(self, Self::Read { .. } | Self::Clear { .. })
    }
}

/// What the bubble of a message with `encryption` says; `outgoing`: the
/// user wrote it.
#[must_use]
pub const fn encryption_view(
    encryption: Encryption,
    outgoing: bool,
    s: &Strings,
) -> EncryptionView {
    match encryption {
        Encryption::NoKey => EncryptionView::Locked {
            reason: s.locked_no_key,
            decrypt: Decrypt::Offered,
        },
        Encryption::NotLoaded => EncryptionView::Locked {
            reason: s.locked_not_loaded,
            decrypt: Decrypt::Offered,
        },
        Encryption::Damaged => EncryptionView::Locked {
            reason: s.locked_damaged,
            decrypt: Decrypt::No,
        },
        Encryption::Unsigned => EncryptionView::Read {
            mark: s.encrypted_unsigned,
            danger: false,
        },
        Encryption::Signed => EncryptionView::Read {
            mark: if outgoing {
                s.encrypted_signed_by_you
            } else {
                s.encrypted_signed
            },
            danger: false,
        },
        Encryption::UnknownSigner => EncryptionView::Read {
            mark: s.encrypted_unknown_signer,
            danger: false,
        },
        Encryption::BadSignature => EncryptionView::Read {
            mark: s.encrypted_bad_signature,
            danger: true,
        },
    }
}

/// Marks every message in the clear, for a chat whose lock is closed. Anybody
/// can write one in another's name, the user's included, and the closed lock
/// beside the composer would vouch for it.
pub fn mark_clear(items: &mut [TimelineItem], s: &Strings) {
    for item in items {
        if let TimelineItem::Message(bubble) = item
            && bubble.encryption.is_none()
        {
            bubble.encryption = Some(EncryptionView::Clear {
                mark: s.not_encrypted,
            });
        }
    }
}

/// Marks the messages being decrypted right now.
pub fn fill(items: &mut [TimelineItem], decrypting: &HashSet<MessageId>) {
    for item in items {
        let TimelineItem::Message(bubble) = item else {
            continue;
        };
        if let Some(EncryptionView::Locked { decrypt, .. }) = &mut bubble.encryption
            && *decrypt == Decrypt::Offered
            && decrypting.contains(&bubble.id)
        {
            *decrypt = Decrypt::Running;
        }
    }
}

/// Whether what the user writes answers an encrypted message: the one
/// chosen with *Reply*, or else the last of `messages`.
#[must_use]
pub fn answers_encrypted(messages: &[MessageView], reply_to: Option<MessageId>) -> bool {
    let answered = match reply_to {
        Some(id) => messages.iter().find(|view| view.message.id == id),
        None => messages.last(),
    };
    answered.is_some_and(|view| view.message.encryption.is_some())
}

/// An account in the encryption group of Settings. No `Debug`: it holds the
/// address and the number of its key.
#[derive(Clone, PartialEq, Eq)]
pub struct EncryptionRowView {
    /// The account.
    pub id: AccountId,
    /// Its address.
    pub address: String,
    /// The number of its key; `None` while encryption is off.
    pub fingerprint: Option<String>,
}

/// The row of `view`.
#[must_use]
pub fn encryption_row(view: &AccountView) -> EncryptionRowView {
    EncryptionRowView {
        id: view.account.id,
        address: view.account.address.as_str().to_owned(),
        fingerprint: view
            .encryption_key
            .as_ref()
            .map(|key| grouped(key.as_str())),
    }
}

/// What the user asks for in the encryption group of Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRequest {
    /// *Turn on…*: a key for this account.
    TurnOn(AccountId),
    /// *Save public key…*, for others.
    SavePublic(AccountId),
    /// *Replace key…*.
    Replace(AccountId),
}

impl KeyRequest {
    /// The account it is about.
    #[must_use]
    pub const fn account(self) -> AccountId {
        match self {
            Self::TurnOn(id) | Self::SavePublic(id) | Self::Replace(id) => id,
        }
    }
}

/// `digits` in groups of four, as people read them to each other.
pub(super) fn grouped(digits: &str) -> String {
    let digits: Vec<char> = digits.chars().collect();
    let groups: Vec<String> = digits
        .chunks(4)
        .map(|group| group.iter().collect())
        .collect();
    groups.join(" ")
}

#[cfg(test)]
#[path = "encryption_tests.rs"]
mod tests;
