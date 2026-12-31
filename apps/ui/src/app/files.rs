//! A file card's buttons: *Download* saves the attachment to Downloads,
//! *Open* hands it to another app (plan U33, U48), both through the
//! client's [`Platform`](super::env::Platform). And a meeting's *Open in
//! calendar*.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::views::MessageView;
use pulse_core::{AttachmentId, CoreError, MessageId};

use super::env::{AppEnv, OpenFile, OpenMeeting, SaveDownload};
use super::state::AppState;
use crate::components::{FileRequest, FileState};
use crate::i18n::{Strings, error_text};
use crate::view::files::opens_safely;

/// What a file card's buttons do. The work goes on when the user leaves the
/// pane, or its card would say *Saving…* for ever. `name_of` finds an attachment's
/// (sanitized) name among those the pane shows.
pub(super) fn handler(
    env: &AppEnv,
    state: AppState,
    name_of: impl Fn(AttachmentId) -> Option<String> + 'static,
    s: &'static Strings,
) -> EventHandler<FileRequest> {
    let env = env.clone();
    let name_of = move |id| name_of(id).unwrap_or_else(|| "file".to_owned());
    EventHandler::new(move |request| {
        let pulse = env.pulse.clone();
        match request {
            FileRequest::Download(attachment) => {
                let name = name_of(attachment);
                let save = env.platform.save_download.clone();
                spawn_forever(save_attachment(pulse, save, attachment, name, state, s));
            }
            FileRequest::Open(attachment) => {
                let name = name_of(attachment);
                let open = env.platform.open_file.clone();
                spawn_forever(open_attachment(pulse, open, attachment, name, state, s));
            }
            FileRequest::OpenMeeting(message, attachment) => {
                let open = env.platform.open_meeting.clone();
                spawn_forever(open_meeting(pulse, open, (message, attachment), state, s));
            }
        }
    })
}

/// A file card's download: the attachment's bytes into Downloads.
pub async fn save_attachment(
    pulse: Arc<dyn Pulse>,
    save: SaveDownload,
    attachment: AttachmentId,
    name: String,
    state: AppState,
    s: &'static Strings,
) {
    let (mut files, mut notice) = (state.files, state.notice);
    files.write().insert(attachment, FileState::Working);
    let outcome = match pulse.attachment_content(attachment).await {
        Ok(content) => save(name, content)
            .await
            .map_err(|_| s.error_save.to_owned()),
        Err(error) => Err(error_text(s, &error).headline.to_owned()),
    };
    match outcome {
        Ok(saved) => {
            files.write().insert(attachment, FileState::Saved);
            notice.set(Some((s.saved_to)(&saved)));
        }
        Err(reason) => {
            files.write().insert(attachment, FileState::Failed(reason));
        }
    }
}

/// A file card's *Open*: the attachment's bytes to the app macOS opens
/// them with, unless Pulse was locked meanwhile. A name outside the allow-list is never handed over (the
/// card offers no *Open* for it either).
pub async fn open_attachment(
    pulse: Arc<dyn Pulse>,
    open: OpenFile,
    attachment: AttachmentId,
    name: String,
    state: AppState,
    s: &'static Strings,
) {
    if !opens_safely(&name) {
        return;
    }
    let mut files = state.files;
    files.write().insert(attachment, FileState::Opening);
    let outcome = match pulse.attachment_content(attachment).await {
        Ok(_) if pulse.app_lock().locked => Ok(()),
        Ok(content) => open(name, content)
            .await
            .map_err(|_| s.error_open.to_owned()),
        Err(error) => Err(error_text(s, &error).headline.to_owned()),
    };
    match outcome {
        Ok(()) => {
            files.write().remove(&attachment);
        }
        Err(reason) => {
            files.write().insert(attachment, FileState::Failed(reason));
        }
    }
}

/// A meeting's *Open in calendar*: the file Pulse wrote for the calendar app,
/// never the sender's own (ADR 0035).
pub async fn open_meeting(
    pulse: Arc<dyn Pulse>,
    open: OpenMeeting,
    (message, attachment): (MessageId, AttachmentId),
    state: AppState,
    s: &'static Strings,
) {
    let mut files = state.files;
    files.write().insert(attachment, FileState::Opening);
    let found = pulse.invitations(message).await.and_then(|mut found| {
        found
            .remove(&attachment)
            .ok_or_else(|| CoreError::NotFound("the invitation".into()))
    });
    let outcome = match found {
        Ok(_) if pulse.app_lock().locked => Ok(()),
        Ok(invitation) => open(invitation.file.to_vec())
            .await
            .map_err(|_| s.error_open.to_owned()),
        Err(error) => Err(error_text(s, &error).headline.to_owned()),
    };
    match outcome {
        Ok(()) => {
            files.write().remove(&attachment);
        }
        Err(reason) => {
            files.write().insert(attachment, FileState::Failed(reason));
        }
    }
}

/// The attachment's name, if it is on the page.
pub(super) fn file_name(messages: &[MessageView], attachment: AttachmentId) -> Option<String> {
    messages
        .iter()
        .flat_map(|view| &view.message.attachments)
        .find(|file| file.id == attachment)
        .map(|file| file.meta.file_name.clone())
}
