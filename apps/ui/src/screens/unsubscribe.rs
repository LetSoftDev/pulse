//! The dialog about leaving a newsletter (ADR 0020).

use dioxus::prelude::*;

use crate::components::{ConfirmDialog, InfoDialog};
use crate::view::unsubscribe::UnsubscribeView;

/// The dialog as `view` says; while there is nothing to agree to, only the
/// button that closes it.
#[component]
pub fn UnsubscribeDialog(
    view: UnsubscribeView,
    onconfirm: EventHandler<()>,
    oncancel: EventHandler<()>,
) -> Element {
    let Some(confirm) = view.confirm else {
        return rsx! {
            InfoDialog { title: view.title, text: view.text, close: view.cancel, onclose: oncancel }
        };
    };
    rsx! {
        ConfirmDialog {
            title: view.title,
            text: view.text,
            warning: view.warning.map(str::to_owned),
            confirm,
            href: view.page,
            cancel: view.cancel.to_owned(),
            busy: view.busy,
            onconfirm,
            oncancel,
        }
    }
}
