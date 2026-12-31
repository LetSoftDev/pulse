//! What the open conversation shows of its files without being asked: photo
//! previews (ADR 0017) and invitations (ADR 0035).

use std::collections::HashSet;
use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::views::MessageView;
use pulse_core::{AttachmentId, CoreError, CoreResult, MessageId};

use crate::view::meetings::Invitations;
use crate::view::photos::{PhotoView, Photos};

/// What was found in the files so far.
#[derive(Clone, Copy)]
pub(super) struct Previews {
    pub(super) photos: Signal<Photos>,
    pub(super) invitations: Signal<Invitations>,
}

/// The previews of the files in `messages`. A message is asked for once; if
/// its files could not be had now (Pulse is offline), they show as files and
/// are asked for again when the conversation next changes.
pub(super) fn use_previews(pulse: Arc<dyn Pulse>, messages: Signal<Vec<MessageView>>) -> Previews {
    let previews = Previews {
        photos: use_signal(Photos::new),
        invitations: use_signal(Invitations::new),
    };
    let mut asked = use_hook(|| CopyValue::new(HashSet::<MessageId>::new()));
    use_effect(move || {
        let wanted: Vec<Wanted> = messages
            .read()
            .iter()
            .rev()
            .filter_map(Wanted::of)
            .filter(|wanted| asked.write().insert(wanted.message))
            .collect();
        if wanted.is_empty() {
            return;
        }
        spawn(load(pulse.clone(), wanted, previews, asked));
    });
    previews
}

/// The files of one message that show as more than files.
struct Wanted {
    message: MessageId,
    photos: Vec<AttachmentId>,
    /// The photos are downloaded: the server is not needed for them.
    photos_here: bool,
    /// Whether it has a calendar file.
    calendar: bool,
    /// The same as `photos_here`, for the calendar files.
    calendar_here: bool,
}

impl Wanted {
    /// `None` for a message without such files.
    fn of(view: &MessageView) -> Option<Self> {
        let files = || view.message.attachments.iter();
        let photos = || files().filter(|file| file.meta.is_photo());
        let calendars = || files().filter(|file| file.meta.is_invitation());
        let wanted = Self {
            message: view.message.id,
            photos: photos().map(|file| file.id).collect(),
            photos_here: photos().all(|file| file.blob.is_some()),
            calendar: calendars().next().is_some(),
            calendar_here: calendars().all(|file| file.blob.is_some()),
        };
        (wanted.calendar || !wanted.photos.is_empty()).then_some(wanted)
    }
}

/// Asks for one message after another: they share one connection anyway.
/// Once the server is out of reach or refuses the sign-in it is left alone:
/// every further message would try to sign in again, and many refused
/// sign-ins can get the account locked.
async fn load(
    pulse: Arc<dyn Pulse>,
    wanted: Vec<Wanted>,
    previews: Previews,
    mut asked: CopyValue<HashSet<MessageId>>,
) {
    let (mut photos, mut invitations) = (previews.photos, previews.invitations);
    let mut server_down = false;
    for wanted in wanted {
        let id = wanted.message;
        let mut complete = true;
        if wanted.calendar {
            let found = if server_down && !wanted.calendar_here {
                None
            } else {
                answer(pulse.invitations(id).await, &mut server_down)
            };
            complete &= found.is_some();
            if let Some(found) = found.filter(|found| !found.is_empty()) {
                invitations.write().extend(found);
            }
        }
        if !wanted.photos.is_empty() {
            let found = if server_down && !wanted.photos_here {
                None
            } else {
                answer(pulse.photo_previews(id).await, &mut server_down)
            };
            complete &= found.is_some();
            let mut found = found.unwrap_or_default();
            let mut photos = photos.write();
            for photo in wanted.photos {
                let preview = found.remove(&photo);
                photos.insert(photo, preview.as_ref().map(PhotoView::from));
            }
        }
        if !complete {
            asked.write().remove(&id);
        }
    }
}

/// What came, or `None`; and whether the server is worth asking further.
fn answer<T>(result: CoreResult<T>, server_down: &mut bool) -> Option<T> {
    match result {
        Ok(found) => Some(found),
        Err(error) => {
            *server_down |= matches!(error, CoreError::Network(_) | CoreError::Auth(_));
            None
        }
    }
}
