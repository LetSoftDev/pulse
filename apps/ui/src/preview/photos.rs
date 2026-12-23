//! Photos and files on bubbles (P13): drawn rooms, no photo of anyone's.

use pulse_core::model::{Attachment, AttachmentMeta, OutboxState};

use super::fixtures::{NOW, at, message, with_job, zone};
use crate::components::ComposerFile;
use crate::i18n::Strings;
use crate::view::photos::{PhotoState, PhotoView};
use crate::view::timeline::{TimelineItem, build};
use crate::view::uploads::{self, Sent, Uploads};

/// The living room of the design, in named colours.
const LIVING_ROOM: &str = "<rect width='240' height='150' fill='lavender'/>\
    <rect x='14' y='20' width='64' height='56' fill='lightsteelblue'/>\
    <rect x='140' y='28' width='26' height='32' fill='royalblue'/>\
    <rect y='112' width='240' height='38' fill='silver'/>\
    <rect x='112' y='78' width='128' height='44' rx='8' fill='darkslateblue'/>";

/// Its kitchen.
const KITCHEN: &str = "<rect width='240' height='150' fill='aliceblue'/>\
    <rect x='0' y='14' width='90' height='36' fill='darkslateblue'/>\
    <rect x='150' width='3' height='26' fill='black'/>\
    <circle cx='151' cy='34' r='12' fill='royalblue'/>\
    <rect y='78' width='240' height='7' fill='black'/>\
    <rect y='85' width='240' height='44' fill='white'/>\
    <rect y='129' width='240' height='21' fill='lightsteelblue'/>";

/// A file's name, type and size.
type SampleFile = (&'static str, &'static str, u64);

/// How much of the last message is sent.
const SENT: Sent = Sent {
    sent: 58,
    total: 100,
};

fn drawing(shapes: &str) -> PhotoState {
    let svg = format!(
        "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 240 150'>{shapes}</svg>"
    );
    PhotoState::Ready(PhotoView {
        src: svg.replace('<', "%3C").replace('>', "%3E").into(),
        width: 240,
        height: 150,
    })
}

/// Messages with two photos, one, photos among papers, one photo that is
/// still awaited, and a paper on its way (58%).
pub(super) fn files_timeline(s: &Strings) -> Vec<TimelineItem> {
    let rows: [(&str, bool, &[SampleFile]); 5] = [
        (
            "Living room and kitchen",
            false,
            &[
                ("Living room.jpg", "image/jpeg", 655_360),
                ("Kitchen.jpg", "image/jpeg", 1_887_436),
            ],
        ),
        (
            "The sofa stays",
            true,
            &[("Living room.jpg", "image/jpeg", 655_360)],
        ),
        (
            "Everything from the owner",
            false,
            &[
                ("Contract.pdf", "application/pdf", 1_153_433),
                ("Living room.jpg", "image/jpeg", 655_360),
                ("House rules.docx", "application/octet-stream", 8_598_323),
            ],
        ),
        ("", false, &[("Balcony.jpg", "image/jpeg", 655_360)]),
        ("", true, &[("Signed.pdf", "application/pdf", 3_400_000)]),
    ];
    let mut messages = Vec::new();
    for (minute, (text, outgoing, files)) in (2..).zip(rows) {
        let id = format!("p{minute}@pulse.example");
        let mut view = message(&id, text, at(0, 14, minute), outgoing);
        view.message.attachments = files
            .iter()
            .map(|(name, mime_type, size)| {
                let meta = AttachmentMeta {
                    part_path: "2".into(),
                    file_name: (*name).into(),
                    mime_type: (*mime_type).into(),
                    size: *size,
                };
                Attachment::from_meta(meta, view.message.id)
            })
            .collect();
        messages.push(view);
    }
    let mut uploads = Uploads::new();
    if let Some(last) = messages.pop() {
        let sending = with_job(last, OutboxState::Sending);
        let job = sending.outbox.as_ref().map(|job| job.id);
        uploads.extend(job.map(|job| (job, SENT)));
        messages.push(sending);
    }
    let mut items = build(&messages, None, NOW, &zone(), s);
    uploads::fill(&mut items, &messages, &uploads, s);
    for item in &mut items {
        let TimelineItem::Message(bubble) = item else {
            continue;
        };
        for file in &mut bubble.files {
            match file.name.as_str() {
                "Living room.jpg" => file.photo = drawing(LIVING_ROOM),
                "Kitchen.jpg" => file.photo = drawing(KITCHEN),
                _ => {}
            }
        }
    }
    items
}

/// The composer's files: a photo and a table.
pub(super) fn draft_files() -> Vec<ComposerFile> {
    vec![
        ComposerFile {
            name: "Kitchen.jpg".into(),
            size: "1.8 MB".into(),
            badge: "JPG".into(),
            photo: drawing(KITCHEN),
        },
        table(),
    ]
}

/// The table alone.
pub(super) fn table() -> ComposerFile {
    ComposerFile {
        name: "Inventory.xlsx".into(),
        size: "212 KB".into(),
        badge: "XLSX".into(),
        photo: PhotoState::None,
    }
}
