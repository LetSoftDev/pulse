//! Files pasted into the message. Dioxus reports a paste without its files,
//! so a small script of our own (`paste.js`) reads them in the WebView.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use dioxus::prelude::*;
use pulse_ui::app::{Paste, PastedFile, PastedFiles};
use pulse_ui::view::files::MAX_ATTACHMENT_BYTES;

const SCRIPT: &str = include_str!("paste.js");

/// A file as the script sends it: name, size, content in base64.
type Sent = (String, u64, Option<String>);

/// Passes every paste of files on to `pasted` while the window is open.
pub fn use_pasted_files(pasted: Option<PastedFiles>) {
    use_effect(move || {
        let Some(pasted) = pasted.clone() else {
            return;
        };
        spawn(async move {
            let mut script = dioxus_document::eval(SCRIPT);
            if script.send(MAX_ATTACHMENT_BYTES).is_err() {
                return;
            }
            while let Ok((conversation, files)) = script.recv::<(String, Vec<Sent>)>().await {
                let files = files.into_iter().map(pasted_file).collect();
                // Nobody listens while no conversation is open.
                let _ = pasted.send(Arc::new(Paste {
                    conversation,
                    files,
                }));
            }
        });
    });
}

fn pasted_file((name, size, content): Sent) -> PastedFile {
    PastedFile {
        name,
        size,
        content: content.and_then(|text| STANDARD.decode(text).ok()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_is_decoded_and_a_file_that_was_not_read_has_none() {
        let read = pasted_file(("image.png".into(), 3, Some("cG5n".into())));
        assert_eq!(read.content.as_deref(), Some(&b"png"[..]));
        let empty = pasted_file(("empty.txt".into(), 0, Some(String::new())));
        assert_eq!(empty.content.as_deref(), Some(&b""[..]));
        let damaged = pasted_file(("a.txt".into(), 3, Some("data:".into())));
        assert_eq!(damaged.content, None);
        let large = pasted_file(("film.mov".into(), 1 << 40, None));
        assert_eq!((large.size, large.content), (1 << 40, None));
    }
}
