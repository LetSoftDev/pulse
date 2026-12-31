//! The menu of a message.

use dioxus::prelude::*;

use super::menu::{Menu, MenuItem};
use crate::context::use_strings;
use crate::view::blocked::BlockOffer;

/// The actions button and its menu: *React…*, *Reply*, *Forward…*, *Star* or *Remove star* and *Delete from
/// server…* (once the message is sent or received), *Show original*, *Print…*, *Save
/// original*, and in a thread *Block sender…* or *Unblock sender*. One that could not be decrypted can be neither forwarded,
/// shown nor printed; its original is saved as it came.
#[component]
pub(super) fn MessageActions(
    can_react: bool,
    onreact: EventHandler<()>,
    can_reply: bool,
    can_forward: bool,
    star: Option<bool>,
    is_readable: bool,
    can_delete: bool,
    block: Option<BlockOffer>,
    onreply: EventHandler<()>,
    onforward: EventHandler<()>,
    onstar: EventHandler<bool>,
    onshow_original: EventHandler<()>,
    onprint: EventHandler<()>,
    onsave_original: EventHandler<()>,
    onblock: EventHandler<BlockOffer>,
    ondelete: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let shown = [
        can_react,
        can_reply,
        can_forward,
        star.is_some(),
        is_readable,
        is_readable,
        true,
        block.is_some(),
        can_delete,
    ];
    let items = shown.into_iter().filter(|shown| *shown).count();
    rsx! {
        Menu { label: s.message_actions, class: "message-actions", items,
            if can_react {
                MenuItem { onclick: onreact, {s.react_more} }
            }
            if can_reply {
                MenuItem { onclick: onreply, {s.reply} }
            }
            if can_forward {
                MenuItem { onclick: onforward, {s.forward} }
            }
            if let Some(starred) = star {
                MenuItem {
                    onclick: move |()| onstar.call(!starred),
                    if starred { {s.star_remove} } else { {s.star_add} }
                }
            }
            if is_readable {
                MenuItem { onclick: onshow_original, {s.show_original} }
                MenuItem { onclick: onprint, {s.print} }
            }
            MenuItem { onclick: onsave_original, {s.save_original} }
            if let Some(offer) = block {
                MenuItem {
                    onclick: {
                        let offer = offer.clone();
                        move |()| onblock.call(offer.clone())
                    },
                    if offer.blocked { {s.unblock_sender} } else { {s.block_sender} }
                }
            }
            if can_delete {
                MenuItem { danger: true, onclick: ondelete, {s.delete_from_server} }
            }
        }
    }
}
