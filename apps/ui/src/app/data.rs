//! Export from Settings and import on the welcome screen (plan U26–U29)
//! over the facade. The passphrase lives only in the form's signal and
//! leaves it for each call, whatever the outcome; the core gets it as a
//! [`Secret`], zeroized when dropped (the codec normalises it to NFC).

use std::sync::Arc;

use dioxus::html::FileData;
use dioxus::prelude::*;
use pulse_core::Secret;
use pulse_core::facade::Pulse;

use super::env::AppEnv;
use super::state::{AppState, Pane};
use crate::i18n::{Strings, error_text};
use crate::screens::{ExportInput, ImportInput};
use crate::view::export::{
    ExportForm, ImportForm, export_name, file_too_large, passphrase_problem,
};

/// What the export form does with `input`.
pub fn on_export(
    env: &AppEnv,
    mut form: Signal<ExportForm>,
    input: ExportInput,
    s: &'static Strings,
) {
    match input {
        ExportInput::Toggle => {
            let mut current = form.write();
            let open = !current.open;
            *current = ExportForm {
                open,
                ..ExportForm::default()
            };
        }
        ExportInput::Open => {
            if !form.peek().open {
                on_export(env, form, ExportInput::Toggle, s);
            }
        }
        ExportInput::Passphrase(text) => form.write().passphrase = text,
        ExportInput::Again(text) => form.write().again = text,
        ExportInput::Submit => {
            spawn(export(env.clone(), form, s));
        }
    }
}

/// Exports under the form's passphrase and saves the file to Downloads
/// as `Pulse export YYYY-MM-DD.pulse`; the form then says where, or why
/// not.
pub async fn export(env: AppEnv, mut form: Signal<ExportForm>, s: &'static Strings) {
    let passphrase = {
        let mut current = form.write();
        current.error = None;
        current.saved = None;
        match current.take_passphrase() {
            Ok(passphrase) => {
                current.problem = None;
                current.busy = true;
                passphrase
            }
            Err(problem) => {
                current.problem = Some(problem);
                return;
            }
        }
    };
    let outcome = save_export(&env, Secret::from(passphrase), s).await;
    let mut current = form.write();
    current.busy = false;
    match outcome {
        Ok((name, key_missing)) => {
            current.open = false;
            current.saved = Some((s.saved_to)(&name));
            current.error = key_missing.then(|| s.export_key_missing.to_owned());
        }
        Err(text) => current.error = Some(text),
    }
}

/// The export file, saved: the name it got and whether a key is missing in
/// it. Otherwise what the form says.
async fn save_export(
    env: &AppEnv,
    passphrase: Secret,
    s: &'static Strings,
) -> Result<(String, bool), String> {
    let file = env
        .pulse
        .export(passphrase)
        .await
        .map_err(|error| error_text(s, &error).headline.to_owned())?;
    let name = export_name(env.clock.now(), &env.time_zone);
    let saved = (env.platform.save_download)(name, file.bytes).await;
    saved
        .map(|name| (name, file.key_missing))
        .map_err(|_| s.error_save.to_owned())
}

/// The import form's state: the form and the picked file (unread).
#[derive(Clone, Copy)]
pub struct ImportState {
    /// The form.
    pub form: Signal<ImportForm>,
    /// The picked file, not read until *Import*.
    pub file: Signal<Option<FileData>>,
}

impl ImportState {
    /// A closed form, no file.
    pub fn use_new() -> Self {
        Self {
            form: use_signal(ImportForm::default),
            file: use_signal(|| None),
        }
    }
}

/// What the import form does with `input`.
pub fn on_import(
    pulse: &Arc<dyn Pulse>,
    state: AppState,
    mut import: ImportState,
    input: ImportInput,
    s: &'static Strings,
) {
    match input {
        ImportInput::Toggle => {
            let open = !import.form.peek().open;
            import.form.set(ImportForm {
                open,
                ..ImportForm::default()
            });
            import.file.set(None);
        }
        ImportInput::File(chosen) => {
            // The size is known before a byte is read (U29).
            let too_large = chosen
                .as_ref()
                .is_some_and(|file| file_too_large(file.size()));
            import.form.write().error = too_large.then(|| s.export_error_too_large.to_owned());
            import.file.set(chosen.filter(|_| !too_large));
        }
        ImportInput::Passphrase(text) => import.form.write().passphrase = text,
        ImportInput::Submit => {
            spawn(submit_import(pulse.clone(), state, import, s));
        }
    }
}

/// Checks the passphrase and the file, reads the file, imports it.
async fn submit_import(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    import: ImportState,
    s: &'static Strings,
) {
    let mut form = import.form;
    let Some(file) = ready_file(form, import.file.peek().clone(), s) else {
        return;
    };
    form.write().busy = true;
    match file.read_bytes().await {
        Ok(bytes) => self::import(pulse, state, form, bytes.to_vec(), s).await,
        Err(_) => {
            let mut current = form.write();
            current.passphrase.clear();
            current.busy = false;
            current.error = Some(s.import_unreadable.to_owned());
        }
    }
}

/// `file` when it and the typed passphrase can be used, before a byte
/// is read; otherwise the form says why and keeps no passphrase.
fn ready_file(
    mut form: Signal<ImportForm>,
    file: Option<FileData>,
    s: &'static Strings,
) -> Option<FileData> {
    let mut current = form.write();
    let problem = passphrase_problem(&current.passphrase, &current.passphrase);
    let refusal = match &file {
        None => Some(s.import_no_file),
        Some(file) if file_too_large(file.size()) => Some(s.export_error_too_large),
        Some(_) => None,
    };
    if problem.is_none() && refusal.is_none() {
        return file;
    }
    current.passphrase.clear();
    current.problem = problem;
    current.error = refusal.map(str::to_owned);
    None
}

/// Imports `file` under the form's passphrase. On success the app shows
/// the imported accounts (each asks to sign in again); on failure the
/// form says why, in the user's language.
pub async fn import(
    pulse: Arc<dyn Pulse>,
    mut state: AppState,
    mut form: Signal<ImportForm>,
    file: Vec<u8>,
    s: &'static Strings,
) {
    let passphrase = {
        let mut current = form.write();
        current.busy = true;
        current.problem = None;
        current.error = None;
        std::mem::take(&mut current.passphrase)
    };
    let result = pulse.import(file, Secret::from(passphrase)).await;
    match result {
        Ok(_) => {
            form.write().busy = false;
            state.pane.set(Pane::Empty);
            state.accounts += 1;
            state.chats += 1;
        }
        Err(error) => {
            let mut current = form.write();
            current.busy = false;
            current.error = Some(error_text(s, &error).headline.to_owned());
        }
    }
}
