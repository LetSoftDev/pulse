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
            InfoDialog {
                title: view.title,
                text: view.text,
                close: view.cancel,
                escapes: true,
                onclose: oncancel,
            }
        };
    };
    // The outcome is another dialog than the question (its title differs),
    // so it takes the focus the disabled buttons lost. Dioxus compares keys
    // only in lists.
    rsx! {
        for view in [view] {
            ConfirmDialog {
                key: "{view.title}",
                title: view.title,
                text: view.text,
                detail: view.source,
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
}

#[cfg(test)]
mod tests {
    use dioxus::dioxus_core::{Mutation, Mutations};

    use super::*;
    use crate::i18n::Language;

    fn view(title: &str, busy: bool) -> UnsubscribeView {
        UnsubscribeView {
            title: title.into(),
            text: String::new(),
            source: None,
            warning: None,
            confirm: Some("Go on"),
            page: None,
            cancel: "Cancel",
            busy,
        }
    }

    #[allow(non_snake_case)]
    fn App() -> Element {
        use_context_provider(|| Signal::new(Language::English));
        let view = use_context_provider(|| Signal::new(view("Leave?", false)));
        rsx! {
            UnsubscribeDialog { view: view(), onconfirm: |()| {}, oncancel: |()| {} }
        }
    }

    /// Shows `next`; whether an element appeared that takes the focus.
    fn takes_focus(dom: &mut VirtualDom, next: UnsubscribeView) -> bool {
        dom.in_scope(ScopeId::APP, || {
            consume_context::<Signal<UnsubscribeView>>().set(next);
        });
        let mut changes = Mutations::default();
        dom.render_immediate(&mut changes);
        assert!(!changes.edits.is_empty(), "it is drawn again");
        changes.edits.iter().any(
            |edit| matches!(edit, Mutation::NewEventListener { name, .. } if name == "mounted"),
        )
    }

    /// The buttons wait during the request and lose the focus; without it
    /// the outcome could not be closed from the keyboard.
    #[test]
    fn the_outcome_takes_the_focus() {
        let mut dom = VirtualDom::new(App);
        dom.rebuild_in_place();
        assert!(!takes_focus(&mut dom, view("Leave?", true)));
        assert!(takes_focus(&mut dom, view("Accepted", false)));
    }
}
