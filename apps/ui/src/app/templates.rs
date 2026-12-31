//! The user's templates over the facade: inserting one into the open
//! message, and changing them in Settings.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::Template;
use pulse_core::{CoreError, CoreResult};

use super::composer::{Change, Owner, edit_draft, may_edit};
use super::env::AppEnv;
use super::state::AppState;
use crate::components::InfoDialog;
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::screens::{TemplateDialog, TemplatePicker};
use crate::view::templates::{TemplateForm, TemplatePick, found, template_rows};

/// The templates as they were read.
type Loaded = CoreResult<Vec<Template>>;

/// The templates, read again whenever Settings change something.
pub(super) fn use_templates(pulse: Arc<dyn Pulse>, state: AppState) -> Resource<Loaded> {
    use_resource(move || {
        let _ = (state.settings)();
        let pulse = pulse.clone();
        async move { pulse.templates().await }
    })
}

/// A slash was typed into the message of `owner`: opens the list if the
/// message is empty and there is a template, else returns false. Without
/// templates a slash is only a slash.
pub(super) fn slash(
    env: &AppEnv,
    owner: Owner,
    state: AppState,
    templates: &Option<Loaded>,
) -> bool {
    let some = matches!(templates, Some(Ok(all)) if !all.is_empty());
    let opens = some && may_edit(env, owner, state) && state.composer.peek().text.is_empty();
    if opens {
        open(state, Some(String::new()));
    }
    opens
}

/// Opens the list over the message being written; see [`TemplatePick::slash`].
fn open(state: AppState, slash: Option<String>) {
    let mut picking = state.picking_template;
    picking.set(Some(TemplatePick {
        slash,
        ..TemplatePick::default()
    }));
}

/// The user typed into the message, which has `text` now. With the list open
/// they still type what they look for.
pub(super) fn typed_beside(state: AppState, text: &str) {
    if state.picking_template.peek().is_some() {
        change(state.picking_template, |pick| {
            pick.slash = pick.slash.take().map(|_| text.to_owned());
        });
    }
}

/// The list, while it is open, for the message of `owner`. It opens for each
/// change of `state.insert_template`, too (the menu bar).
#[component]
pub(super) fn TemplatePickerContainer(owner: Owner, templates: Resource<Loaded>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut picking = state.picking_template;
    let mut done = use_hook(|| CopyValue::new(*state.insert_template.peek()));
    let ask_env = env.clone();
    use_effect(move || {
        let asked = (state.insert_template)();
        if *done.peek() != asked {
            done.set(asked);
            if may_edit(&ask_env, owner, state) {
                open(state, None);
            }
        }
    });
    // Another chat may open under it, by a clicked notification.
    use_drop(move || picking.set(None));
    let Some(pick) = picking() else {
        return rsx! {};
    };
    let cancel_env = env.clone();
    let oncancel = move |()| cancel(&cancel_env, owner, state, s);
    let all = templates.read();
    let all = match &*all {
        Some(Ok(all)) if !all.is_empty() => all,
        // They are read when the chat opens, in a moment.
        None => return rsx! {},
        Some(nothing) => {
            let text = match nothing {
                Ok(_) => s.templates_none,
                Err(error) => error_text(s, error).headline,
            };
            return rsx! {
                InfoDialog { title: s.template_insert, text, close: s.key_close, escapes: true, onclose: oncancel }
            };
        }
    };
    let rows = template_rows(found(all, &pick.search));
    let len = rows.len();
    rsx! {
        TemplatePicker {
            pick,
            rows,
            onsearch: move |text| change(picking, |pick| pick.search(text)),
            onstep: move |key| change(picking, |pick| pick.step(key, len)),
            onchoose: move |id| {
                let all = templates.peek();
                let mut all = all.iter().flatten().flatten();
                if let Some(template) = all.find(|template| template.id == id) {
                    choose(&env, owner, state, template, s);
                }
            },
            oncancel,
        }
    }
}

fn change<T: 'static>(mut open: Signal<Option<T>>, edit: impl FnOnce(&mut T)) {
    if let Some(open) = open.write().as_mut() {
        edit(open);
    }
}

/// Puts `template` into the message and closes the list. The user sends it.
pub(super) fn choose(
    env: &AppEnv,
    owner: Owner,
    state: AppState,
    template: &Template,
    s: &'static Strings,
) {
    let pick = state.picking_template.peek().clone().unwrap_or_default();
    let text = pick.taken(&state.composer.peek().text, &template.text);
    close(env, owner, state, Some(text), s);
}

/// Closes the list. A slash that opened it stays in the message with what
/// was typed after it: the user may have wanted just that.
pub(super) fn cancel(env: &AppEnv, owner: Owner, state: AppState, s: &'static Strings) {
    let pick = state.picking_template.peek().clone().unwrap_or_default();
    let text = pick.cancelled(&state.composer.peek().text);
    close(env, owner, state, text, s);
}

/// Closes the list; the message has `text` now, if any, and the focus. Says so
/// if the message takes no text at this moment (it is being sent).
fn close(env: &AppEnv, owner: Owner, state: AppState, text: Option<String>, s: &'static Strings) {
    let (mut picking, mut focus) = (state.picking_template, state.composer_focus);
    picking.set(None);
    if text.is_some_and(|text| !edit_draft(env, owner, state, Change::Text(text))) {
        let mut notice = state.notice;
        notice.set(Some(s.template_not_inserted.to_owned()));
    }
    focus += 1;
}

/// *Edit* on a template in Settings, or *New template*.
pub(super) fn edit(state: AppState, template: Option<&Template>) {
    let (mut editing, mut forms) = (state.editing_template, state.template_forms);
    forms += 1;
    editing.set(Some(TemplateForm {
        number: *forms.peek(),
        ..template.map(TemplateForm::of).unwrap_or_default()
    }));
}

/// The form in Settings, while it is open.
#[component]
pub(super) fn TemplateDialogContainer() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut editing = state.editing_template;
    // A clicked notification leaves Settings under the dialog.
    use_drop(move || editing.set(None));
    let Some(form) = editing() else {
        return rsx! {};
    };
    let (save_pulse, delete_pulse) = (env.pulse.clone(), env.pulse.clone());
    rsx! {
        TemplateDialog {
            form,
            onname: move |name| change(editing, |form| form.name(name)),
            ontext: move |text| change(editing, |form| form.text(text)),
            onsave: move |()| save(save_pulse.clone(), state, s),
            onasking: move |asking| change(editing, |form| {
                form.deleting = asking;
                form.error = None;
            }),
            ondelete: move |()| delete(delete_pulse.clone(), state, s),
            oncancel: move |()| editing.set(None),
        }
    }
}

/// *Save* in the form.
pub(super) fn save(pulse: Arc<dyn Pulse>, state: AppState, s: &'static Strings) {
    let Some(form) = begin(state) else {
        return;
    };
    // Not tied to the pane: leaving it must not drop the text.
    spawn_forever(async move {
        let saved = pulse.save_template(form.template()).await;
        finish(state, form.number, saved, s);
    });
}

/// *Delete* after the question.
pub(super) fn delete(pulse: Arc<dyn Pulse>, state: AppState, s: &'static Strings) {
    let Some((number, id)) = begin(state).and_then(|form| Some((form.number, form.id?))) else {
        return;
    };
    spawn_forever(async move {
        let deleted = pulse.delete_template(id).await;
        finish(state, number, deleted, s);
    });
}

/// The open form, now busy; `None` if it was already.
fn begin(state: AppState) -> Option<TemplateForm> {
    let mut editing = state.editing_template;
    let mut open = editing.write();
    let form = open.as_mut().filter(|form| !form.busy)?;
    form.busy = true;
    Some(form.clone())
}

/// Closes the form with this `number`, or says in it what went wrong. The user
/// may have left it, and opened another: that one stays as it is.
fn finish(state: AppState, number: u64, result: CoreResult<()>, s: &'static Strings) {
    let (mut editing, mut generation) = (state.editing_template, state.settings);
    let open = editing.peek().as_ref().map(|form| form.number) == Some(number);
    let failed = result.err().map(|error| match error {
        CoreError::Validation(_) => s.template_too_long,
        error => error_text(s, &error).headline,
    });
    match failed {
        None => {
            if open {
                editing.set(None);
            }
            generation += 1;
        }
        Some(why) if open => change(editing, |form| {
            form.busy = false;
            form.error = Some(why);
        }),
        Some(why) => {
            let mut notice = state.notice;
            notice.set(Some(why.to_owned()));
        }
    }
}
