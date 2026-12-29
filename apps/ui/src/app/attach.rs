//! Files added to the message: picked with the paperclip, dropped on the
//! conversation, or pasted into the text field.

use dioxus::html::FileData;
use dioxus::prelude::*;
use tokio::sync::broadcast::error::RecvError;

use super::composer::{Owner, remember_pending, save_now};
use super::env::{AppEnv, Paste};
use super::state::AppState;
use crate::i18n::{Strings, error_text};
use crate::view::files::{check_attach_size, mime_for};

/// Adds picked or dropped files to the draft (each at most 25 MiB, refused
/// before it is read), then saves the draft so it refers to them.
pub async fn attach(
    env: AppEnv,
    owner: Owner,
    picked: Vec<FileData>,
    state: AppState,
    s: &'static Strings,
) {
    for file in picked {
        let name = name_of(&file);
        if !size_fits(&name, file.size(), state, s) {
            continue;
        }
        let content = file.read_bytes().await.ok().map(|bytes| bytes.to_vec());
        add(&env, owner, (name, content), state, s).await;
    }
    save_now(env, owner, state, None).await;
}

/// The file's name. Not `FileData::name`, which panics for a path without
/// one: the startup disk can be dropped too.
fn name_of(file: &FileData) -> String {
    let path = file.path();
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Adds the files pasted into this conversation's composer while it shows.
pub(super) fn use_pasted_files(env: AppEnv, owner: Owner, state: AppState, s: &'static Strings) {
    use_hook(|| {
        let mut pasted = env.platform.pasted_files.subscribe();
        spawn(async move {
            loop {
                match pasted.recv().await {
                    Ok(paste) => attach_pasted(&env, owner, &paste, state, s).await,
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                }
            }
        });
    });
}

/// [`attach`] for files the client has read from the clipboard.
async fn attach_pasted(
    env: &AppEnv,
    owner: Owner,
    paste: &Paste,
    state: AppState,
    s: &'static Strings,
) {
    let mut notice = state.notice;
    let here = paste.conversation == owner.0.to_string();
    for file in &paste.files {
        if !here {
            notice.set(Some((s.file_not_attached)(&file.name)));
            continue;
        }
        if size_fits(&file.name, file.size, state, s) {
            let file = (file.name.clone(), file.content.clone());
            add(env, owner, file, state, s).await;
        }
    }
    save_now(env.clone(), owner, state, None).await;
}

/// Whether a file of `size` bytes may be attached; says so if not.
fn size_fits(name: &str, size: u64, state: AppState, s: &Strings) -> bool {
    let fits = check_attach_size(size).is_ok();
    if !fits {
        let mut notice = state.notice;
        notice.set(Some((s.file_too_large)(name)));
    }
    fits
}

/// Stores a file and adds it to the draft; `None` content could not be
/// read (a folder, for one).
async fn add(
    env: &AppEnv,
    owner: Owner,
    (name, content): (String, Option<Vec<u8>>),
    state: AppState,
    s: &Strings,
) {
    let (mut composer, mut notice) = (state.composer, state.notice);
    let Some(content) = content else {
        notice.set(Some((s.file_unreadable)(&name)));
        return;
    };
    let mime = mime_for(&name).to_owned();
    match env.pulse.attach_file(name.clone(), mime, content).await {
        Ok(attachment) => {
            // A file stored for a draft that is gone is collected at the
            // next start.
            let accepted = {
                let mut draft = composer.write();
                let accepted = draft.may_save(owner.0) && !env.drafts.is_behind(owner.0);
                if accepted {
                    draft.files.push(attachment);
                    draft.edited();
                }
                accepted
            };
            if accepted {
                remember_pending(env, owner, state);
            } else {
                // A send is in flight, another conversation opened, or the
                // draft is loaded anew in a moment.
                notice.set(Some((s.file_not_attached)(&name)));
            }
        }
        Err(error) => notice.set(Some(error_text(s, &error).headline.to_owned())),
    }
}
