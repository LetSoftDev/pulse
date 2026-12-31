//! Someone's encryption key over the facade (ADR 0028): the dialog that
//! compares the numbers, answers which key is right and loads a file.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::html::FileData;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::KeyDecision;
use pulse_core::views::{LoadedKey, PersonKeys};
use pulse_core::{AccountId, CoreResult, EmailAddress, EncryptionError};

use super::env::AppEnv;
use super::state::AppState;
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::screens::KeyCheckDialog;
use crate::view::key_check::key_check;

/// The largest file read: keys are far smaller, and the file picker offers
/// any `.txt`.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Whose key the dialog shows. No `Debug`: it holds the address.
#[derive(Clone, PartialEq, Eq)]
pub struct Checking {
    /// The user's account it is about.
    pub account: AccountId,
    /// The person.
    pub address: EmailAddress,
    /// Whether an answer is being stored.
    pub busy: bool,
    /// Why the last answer or file was not taken.
    pub problem: Option<String>,
    /// What the last file brought, when the numbers do not tell.
    pub note: Option<&'static str>,
}

/// Opens the dialog about the key `account` knows for `address`.
pub fn ask(state: AppState, account: AccountId, address: EmailAddress) {
    let mut checking = state.checking_key;
    checking.set(Some(Checking {
        account,
        address,
        busy: false,
        problem: None,
        note: None,
    }));
}

/// Closes the dialog; an answer already given is still stored.
pub fn close(state: AppState) {
    let mut checking = state.checking_key;
    checking.set(None);
}

/// Stores what the user says about the key.
pub fn decide(pulse: Arc<dyn Pulse>, state: AppState, decision: KeyDecision, s: &'static Strings) {
    run(state, s, move |account, address| async move {
        pulse.decide_key(account, address, decision).await?;
        Ok(None)
    });
}

/// Takes the key from the file the user picked.
pub fn load(pulse: Arc<dyn Pulse>, state: AppState, file: FileData, s: &'static Strings) {
    run(state, s, move |account, address| async move {
        let content = if file.size() > MAX_FILE_BYTES {
            None
        } else {
            file.read_bytes().await.ok()
        };
        let content = content.ok_or(EncryptionError::NotAKeyFile)?;
        let loaded = pulse.load_key(account, address, content.to_vec()).await?;
        // Of the others the dialog shows the number.
        Ok((loaded == LoadedKey::Known).then_some(s.key_loaded_known))
    });
}

/// Runs what the user asked for about the key on screen, one thing at a
/// time. The dialog then shows the keys as they are, since the core says
/// that the account changed.
fn run<F>(
    state: AppState,
    s: &'static Strings,
    work: impl FnOnce(AccountId, EmailAddress) -> F + 'static,
) where
    F: Future<Output = CoreResult<Option<&'static str>>> + 'static,
{
    let mut checking = state.checking_key;
    let (account, address) = match &mut *checking.write() {
        Some(checked) if !checked.busy => {
            (checked.busy, checked.problem, checked.note) = (true, None, None);
            (checked.account, checked.address.clone())
        }
        _ => return,
    };
    // Not tied to the dialog: closing it must not drop the answer.
    spawn_forever(async move {
        let result = work(account, address.clone()).await;
        let (note, problem) = match result {
            Ok(note) => (note, None),
            Err(error) => (None, Some(error_text(s, &error).headline.to_owned())),
        };
        // Another person's may be open by now.
        if let Some(checked) = &mut *checking.write()
            && (checked.account, &checked.address) == (account, &address)
        {
            (checked.busy, checked.problem, checked.note) = (false, problem, note);
        }
    });
}

/// The keys of each of `addresses`, read again with every change of the chats
/// or the accounts: mail may have brought another one. Best effort: empty until
/// it is there.
pub fn use_person_keys(
    pulse: Arc<dyn Pulse>,
    state: AppState,
    addresses: Memo<Vec<String>>,
) -> impl Fn(&str) -> Vec<PersonKeys> {
    let keys = use_resource(move || {
        let _ = (state.chats)();
        let (addresses, pulse) = (addresses(), pulse.clone());
        async move {
            let mut read = Vec::new();
            for address in addresses {
                if let Ok(parsed) = EmailAddress::parse(&address)
                    && let Ok(keys) = pulse.person_keys(parsed).await
                {
                    read.push((address, keys));
                }
            }
            read
        }
    });
    move |address| match &*keys.read() {
        Some(read) => keys_of(read, address),
        None => Vec::new(),
    }
}

/// What was `read` last about `address`; nothing if that was about the person
/// shown before: nobody is to compare a number under another name.
pub(super) fn keys_of(read: &[(String, Vec<PersonKeys>)], address: &str) -> Vec<PersonKeys> {
    let mut read = read.iter();
    let found = read.find(|(of, _)| of == address);
    found.map_or_else(Vec::new, |(_, keys)| keys.clone())
}

/// The dialog, while it is open.
#[component]
pub fn KeyCheckContainer() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let address = use_memo(move || {
        let checking = state.checking_key.read();
        let checked = checking.iter();
        checked.map(|checked| checked.address.to_string()).collect()
    });
    let keys = use_person_keys(env.pulse.clone(), state, address);
    let Some(checked) = (state.checking_key)() else {
        return rsx! {};
    };
    let address = checked.address.as_str().to_owned();
    let keys = keys(&address);
    let of_account = keys.iter().find(|keys| keys.account == checked.account);
    let (decide_pulse, load_pulse) = (env.pulse.clone(), env.pulse);
    rsx! {
        KeyCheckDialog {
            address,
            view: of_account.map(|keys| key_check(keys, s)),
            problem: checked.problem,
            note: checked.note,
            busy: checked.busy,
            ondecide: move |decision| decide(decide_pulse.clone(), state, decision, s),
            onfile: move |file| load(load_pulse.clone(), state, file, s),
            onclose: move |()| close(state),
        }
    }
}
