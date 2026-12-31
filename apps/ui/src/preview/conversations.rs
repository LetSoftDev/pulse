//! The conversation screens of the gallery: Anna's chat plain, with its
//! menu, the delete question, a search, forwarded messages, and an
//! original shown as HTML and as text.

use dioxus::prelude::*;
use pulse_core::model::{Category, CleanHtml, PeopleBook, RemoteImages};
use pulse_core::views::{OriginalView, SenderImages};

use super::encryption::encrypted_timeline;
use super::fixtures::{address, anna_timeline, chat_rows, forwarded_timeline};
use super::gallery::list;
use super::joining::{joined_timeline, receivers};
use super::meetings::meetings_timeline;
use super::newsletter::{newsletter_header, newsletter_timeline};
use super::photos::{draft_files, files_timeline, table};
use super::reactions::{emoji_picker, reactions_timeline, undo_pill};
use super::send_later::later_timeline;
use super::sign_in_code::{codes_header, codes_timeline};
use super::threads::{thread_header, thread_recipients, thread_timeline};
use crate::components::{BlockedLine, Composer, ConfirmDialog, NewAddressLine};
use crate::context::{use_language, use_strings};
use crate::i18n::Strings;
use crate::screens::{ConversationPane, DesktopLayout, OriginalPane, Tab};
use crate::view::address_choice::AddressChoice;
use crate::view::blocked::without_reply;
use crate::view::chat_menu::ChatAction;
use crate::view::chat_rows::ChatRowView;
use crate::view::chat_search::{ChatSearchView, Highlight, HitRow};
use crate::view::lock::LockView;
use crate::view::original::{Pictures, original_screen};
use crate::view::recipients::recipients_view;
use crate::view::timeline::{QuoteView, TimelineItem};

/// What a conversation screen of the gallery shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// Anna's conversation.
    Plain,
    /// Its chat menu open, for a chat sorted by hand.
    Menu,
    /// The search for "Friday" inside it, its newest hit highlighted.
    Search,
    /// The conversation with forwarded messages instead.
    Forwarded,
    /// The conversation with photos and files instead.
    Files,
    /// A thread of three people, without a reply chosen.
    Thread,
    /// Anna's conversation with files held over it.
    Drop,
    /// The chat of a newsletter instead.
    Newsletter,
    /// The sign-in codes of a site instead.
    Codes,
    /// Reactions instead.
    Reactions,
    /// The same with all emoji open for the last message.
    Emoji,
    /// Messages for later instead.
    Later,
    /// Encrypted messages instead, the lock closed.
    Encrypted,
    /// The same with the lock open.
    LockOpen,
    /// The same with a closed lock that holds the message back.
    LockHeld,
    /// The same, for a key that changed.
    KeyChanged,
    /// Anna's conversation, written from another address and signed.
    Sender,
    /// Anna's conversation once she is blocked.
    Blocked,
    /// Somebody else who calls themselves Anna.
    NewAddress,
    /// Invitations from Anna instead.
    Meetings,
    /// Mail with two addresses of Anna instead.
    Joined,
}

/// The address of somebody who calls themselves Anna.
const NEW_ADDRESS: &str = "anna.novak@letters.example";

pub(super) fn conversation() -> Element {
    conversation_screen(Shown::Plain)
}

pub(super) fn conversation_menu() -> Element {
    conversation_screen(Shown::Menu)
}

pub(super) fn conversation_search() -> Element {
    conversation_screen(Shown::Search)
}

pub(super) fn conversation_forwarded() -> Element {
    conversation_screen(Shown::Forwarded)
}

pub(super) fn conversation_files() -> Element {
    conversation_screen(Shown::Files)
}

pub(super) fn conversation_thread() -> Element {
    conversation_screen(Shown::Thread)
}

pub(super) fn newsletter_screen() -> Element {
    conversation_screen(Shown::Newsletter)
}

pub(super) fn conversation_codes() -> Element {
    conversation_screen(Shown::Codes)
}

pub(super) fn conversation_reactions() -> Element {
    conversation_screen(Shown::Reactions)
}

pub(super) fn conversation_emoji() -> Element {
    conversation_screen(Shown::Emoji)
}

pub(super) fn conversation_later() -> Element {
    conversation_screen(Shown::Later)
}

pub(super) fn conversation_encrypted() -> Element {
    conversation_screen(Shown::Encrypted)
}

pub(super) fn conversation_lock_open() -> Element {
    conversation_screen(Shown::LockOpen)
}

pub(super) fn conversation_lock_held() -> Element {
    conversation_screen(Shown::LockHeld)
}

/// A closed lock, and another key came for Anna.
pub(super) fn conversation_key_changed() -> Element {
    conversation_screen(Shown::KeyChanged)
}

/// The question before the lock of a chat opens.
pub(super) fn conversation_lock_question() -> Element {
    let s = use_strings();
    rsx! {
        {conversation_screen(Shown::Encrypted)}
        ConfirmDialog {
            title: s.lock_question,
            text: s.lock_question_text,
            confirm: s.lock_question_confirm,
            onconfirm: |()| {},
            oncancel: |()| {},
        }
    }
}

/// The first message, from another of the user's addresses.
pub(super) fn conversation_sender() -> Element {
    conversation_screen(Shown::Sender)
}

/// The question before a sender is blocked.
pub(super) fn conversation_block() -> Element {
    let s = use_strings();
    rsx! {
        {conversation_screen(Shown::Plain)}
        ConfirmDialog {
            title: (s.block_question)("anna@pulse.example"),
            text: s.block_question_text,
            confirm: s.block_confirm,
            onconfirm: |()| {},
            oncancel: |()| {},
        }
    }
}

pub(super) fn conversation_blocked() -> Element {
    conversation_screen(Shown::Blocked)
}

pub(super) fn conversation_new_address() -> Element {
    conversation_screen(Shown::NewAddress)
}

pub(super) fn conversation_meetings() -> Element {
    conversation_screen(Shown::Meetings)
}

pub(super) fn joined_screen() -> Element {
    conversation_screen(Shown::Joined)
}

pub(super) fn conversation_drop() -> Element {
    conversation_screen(Shown::Drop)
}

/// The question before deleting a message on the server.
pub(super) fn conversation_delete() -> Element {
    let s = use_strings();
    rsx! {
        {conversation_screen(Shown::Plain)}
        ConfirmDialog {
            title: s.delete_message_title,
            text: s.delete_message_text,
            confirm: s.delete,
            danger: true,
            onconfirm: |()| {},
            oncancel: |()| {},
        }
    }
}

/// The question before deleting a whole chat on the server.
pub(super) fn conversation_delete_chat() -> Element {
    let s = use_strings();
    rsx! {
        {conversation_screen(Shown::Plain)}
        ConfirmDialog {
            title: s.delete_chat_title,
            text: s.delete_chat_text,
            warning: s.delete_chat_warning.to_owned(),
            confirm: s.delete,
            danger: true,
            onconfirm: |()| {},
            oncancel: |()| {},
        }
    }
}

/// Anna's conversation as `shown` says.
fn conversation_screen(shown: Shown) -> Element {
    let s = use_strings();
    let rows = chat_rows(s);
    let (codes, copied) = codes_timeline(s);
    let mut items = match shown {
        Shown::Forwarded => forwarded_timeline(s),
        Shown::Files => files_timeline(s),
        Shown::Thread => thread_timeline(s),
        Shown::Newsletter => newsletter_timeline(s),
        Shown::Codes => codes,
        Shown::Reactions | Shown::Emoji => reactions_timeline(use_language()),
        Shown::Later => later_timeline(s),
        Shown::Meetings => meetings_timeline(s),
        Shown::Joined => joined_timeline(s),
        Shown::Encrypted | Shown::LockOpen | Shown::LockHeld | Shown::KeyChanged => {
            encrypted_timeline(s)
        }
        _ => anna_timeline(s),
    };
    if shown == Shown::Blocked {
        without_reply(&mut items);
    }
    if matches!(shown, Shown::Search | Shown::Encrypted) {
        star(&mut items);
    }
    let files = if shown == Shown::Files {
        draft_files()
    } else {
        vec![table()]
    };
    let menu_open = shown == Shown::Menu;
    let last = items.iter().rev().find_map(|item| match item {
        TimelineItem::Message(bubble) => Some(bubble.id),
        _ => None,
    });
    let picking_for = last.filter(|_| shown == Shown::Emoji);
    let picker = picking_for.map(|_| emoji_picker(&items));
    let search = (shown == Shown::Search).then(|| friday_search(&items));
    let highlighted = search.as_ref().map(|search| Highlight {
        message: search.hits[0].id,
        turn: 0,
    });
    let thread = shown == Shown::Thread;
    let lock = sample_lock(shown, s);
    let annas = lock.is_none()
        && !matches!(
            shown,
            Shown::Thread | Shown::Newsletter | Shown::Codes | Shown::Blocked | Shown::Joined
        );
    let (replying_to, quote) = anna_quote(&items).filter(|_| annas).unzip();
    let header = match shown {
        Shown::Thread => thread_header(s),
        Shown::Newsletter => newsletter_header(s),
        Shown::Codes => codes_header(s),
        Shown::Blocked => ChatRowView {
            blocked: true,
            ..rows[0].clone()
        },
        Shown::NewAddress => ChatRowView {
            title: "Anna Novak".to_owned(),
            address: Some(NEW_ADDRESS.to_owned()),
            ..rows[0].clone()
        },
        Shown::Joined => ChatRowView {
            address: Some(receivers().options.join(", ")),
            ..rows[0].clone()
        },
        _ => rows[0].clone(),
    };
    let blocked = shown == Shown::Blocked;
    let mut chat_actions = vec![
        ChatAction::Unpin,
        ChatAction::Mute,
        ChatAction::Archive,
        ChatAction::MoveTo(Category::OtherMail),
        ChatAction::MoveTo(Category::Newsletter),
        ChatAction::SortAutomatically,
        ChatAction::Join,
        ChatAction::Block,
        ChatAction::Delete,
    ];
    if shown == Shown::Newsletter {
        chat_actions.insert(2, ChatAction::Unsubscribe);
    }
    rsx! {
        DesktopLayout {
            list: list(true, Tab::Chats),
            pane: rsx! {
                ConversationPane {
                    header,
                    chat_actions,
                    menu_open,
                    dropping: shown == Shown::Drop,
                    search,
                    highlighted,
                    replying_to,
                    picking_for,
                    toast: if shown == Shown::Reactions { undo_pill(s) } else { VNode::empty() },
                    items,
                    code_copied: copied,
                    has_more: true,
                    notice: Some((s.saved_to)("Contract.pdf")),
                    composer: rsx! {
                        if blocked {
                            BlockedLine { onunblock: |()| {} }
                        } else {
                        if shown == Shown::NewAddress {
                            NewAddressLine {
                                known: "anna@northfold.example",
                                address: NEW_ADDRESS,
                                onsame: |()| {},
                                onfine: |()| {},
                                onblock: |()| {},
                            }
                        }
                        Composer {
                            text: "One month is fine",
                            files,
                            reply: quote,
                            recipients: recipients_view(&thread_recipients(), &PeopleBook::default(), thread, s),
                            sender: (shown == Shown::Sender).then(sample_sender),
                            receiver: (shown == Shown::Joined).then(receivers),
                            signature: (shown == Shown::Sender).then(|| "Nina Weber\nStudio North".to_owned()),
                            answers_encrypted: lock.is_some(),
                            lock,
                            can_send: true,
                            oninput: |_| {},
                            onsend: |()| {},
                            onsend_later: |()| {},
                            onattach: |_| {},
                            onremove_file: |_| {},
                            onclear_reply: |()| {},
                            onlock: |()| {},
                            onkey: |_| {},
                        }
                        }
                    },
                    onchat: |_| {},
                    onsearch: |_| {},
                    onmore: |()| {},
                    oncopy_code: |_| {},
                    onreact: |_| {},
                    onpickemoji: |_| {},
                    onreply: |_| {},
                    onforward: |_| {},
                    onshow_original: |_| {}, onstar: |_| {}, onprint: |_| {},
                    onsave_original: |_| {},
                    onblock: |_| {},
                    ondelete: |_| {},
                    ondecrypt: |_| {},
                    onfile: |_| {},
                    onretry: |_| {},
                    onedit: |_| {},
                    onconfirm: |_| {},
                    ondropfiles: |_| {},
                }
            },
        }
        {picker}
    }
}

/// The user's addresses, the second one picked.
fn sample_sender() -> AddressChoice {
    AddressChoice {
        options: vec!["nina@pulse.example".into(), "nina@studio.example".into()],
        selected: 1,
    }
}

/// The lock beside the composer in the encrypted chats.
fn sample_lock(shown: Shown, s: &Strings) -> Option<LockView> {
    let (closed, held) = match shown {
        Shown::Encrypted => (true, None),
        Shown::LockOpen => (false, None),
        Shown::LockHeld => (true, Some((s.lock_no_key)("Anna", 0))),
        Shown::KeyChanged => (true, Some((s.lock_key_changed)("Anna", 0))),
        _ => return None,
    };
    let ask_about = (shown == Shown::KeyChanged).then(|| address("anna@northfold.example"));
    Some(LockView {
        closed,
        held,
        ask_about,
    })
}

/// The reply the composer shows: Anna's first message without files.
fn anna_quote(items: &[TimelineItem]) -> Option<(pulse_core::MessageId, QuoteView)> {
    items.iter().find_map(|item| match item {
        TimelineItem::Message(bubble) if !bubble.outgoing && bubble.files.is_empty() => {
            let quote = QuoteView {
                author: "Anna".into(),
                text: bubble.text.clone(),
            };
            Some((bubble.id, quote))
        }
        _ => None,
    })
}

/// Puts a star on a message of each side.
fn star(items: &mut [TimelineItem]) {
    for outgoing in [false, true] {
        let mut bubbles = items.iter_mut().filter_map(|item| match item {
            TimelineItem::Message(bubble) => Some(bubble),
            _ => None,
        });
        if let Some(bubble) = bubbles.find(|bubble| bubble.outgoing == outgoing) {
            bubble.star = Some(true);
        }
    }
}

/// The search for "Friday" in `items`: the bubbles that mention it,
/// newest first.
fn friday_search(items: &[TimelineItem]) -> ChatSearchView {
    let hits = items
        .iter()
        .rev()
        .filter_map(|item| match item {
            TimelineItem::Message(bubble) if bubble.text.contains("Friday") => Some(HitRow {
                id: bubble.id,
                snippet: bubble.text.clone(),
                date: bubble.time_line.clone(),
            }),
            _ => None,
        })
        .collect();
    ChatSearchView {
        text: "Friday".into(),
        starred: false,
        hits,
        no_results: false,
        focus: 0,
    }
}

/// An HTML original, as the core cleaned it, with remote images left out,
/// some of them trackers, and a picture of its own that could not be fetched.
pub(super) fn conversation_original() -> Element {
    let html = "<h2 style=\"font-family:Georgia,serif\">Moving day</h2>\
        <p>Hi Anna,</p><p>The van is booked for <b>Saturday at 9</b>. \
        Bring the keys and the blue boxes.</p>\
        <p><a href=\"https://moving.pulse.example/plan\">The plan</a></p>";
    let clean = CleanHtml::new(html.into(), 9)
        .with_trackers_removed(3)
        .with_embedded_missing(1);
    original_of(
        OriginalView::Html(clean),
        Pictures::Failed,
        RemoteImages::Blocked,
    )
}

/// An original whose sender's remote images load without asking.
pub(super) fn conversation_original_remembered() -> Element {
    let html = "<p>Hi Anna,</p><p>The photos of the flat are below.</p>";
    let clean = CleanHtml::new(html.into(), 0).with_trackers_removed(1);
    original_of(
        OriginalView::Html(clean),
        Pictures::NotAsked,
        RemoteImages::Allowed,
    )
}

/// A plain-text original: its new text, then its quote.
pub(super) fn conversation_original_text() -> Element {
    let text = "Hi Anna,\n\nThe van is booked for Saturday at 9.\n\n\
        > On Tue, Anna wrote:\n> Do we have a van for the move?";
    original_of(
        OriginalView::Text(text.into()),
        Pictures::NotAsked,
        RemoteImages::Blocked,
    )
}

/// The original's pane for `view`, with its own pictures at `pictures`,
/// over Anna's conversation, whose remote images are `remembered`.
fn original_of(view: OriginalView, pictures: Pictures, remembered: RemoteImages) -> Element {
    let s = use_strings();
    let choice = SenderImages {
        sender: address("anna@pulse.example"),
        images: remembered,
    };
    let screen = original_screen(&Ok(view), remembered, Some(&choice), pictures, s);
    rsx! {
        DesktopLayout {
            list: list(true, Tab::Chats),
            pane: rsx! {
                OriginalPane {
                    document: screen.document,
                    note: screen.note,
                    remote: screen.remote,
                    pictures: screen.pictures,
                    notice: None,
                    onback: |()| {},
                    onload_images: |()| {},
                    onremember: |_| {},
                    onload_pictures: |()| {},
                    onprint: |()| {}, onsave: |()| {},
                }
            },
        }
    }
}
