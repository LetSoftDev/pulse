//! The platform services the UI asks the client for: saving to
//! Downloads (plan decision 10) and opening a file in another app (plan
//! U33, U48), both tagging what they write as downloaded; the clipboard;
//! the words of system notifications and of the menu bar in the app's
//! language (U44), the clicks on notifications, and the number on the Dock
//! icon.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use dioxus_desktop::tao::platform::macos::WindowExtMacOS as _;
use futures_util::FutureExt as _;
use pulse_core::ports::Clock;
use pulse_runtime::{NoticeTexts, OnNoticeClick, SharedNoticeTexts};
use pulse_ui::app::{CopyText, NoticeClicks, OpenFile, SaveDownload, SetSystemTexts, ShowUnread};
use tokio::sync::watch;

use crate::files::save_and_tag;
use crate::menu;
use crate::open_files::OpenFiles;
use crate::paths;
use crate::quarantine;

/// Writes into `~/Downloads` on the blocking pool, tagged as downloaded.
pub fn save_download(home: Option<PathBuf>, clock: Arc<dyn Clock>) -> SaveDownload {
    let downloads = paths::downloads_dir(home);
    Arc::new(move |name, bytes| {
        let dir = downloads
            .as_ref()
            .map(Clone::clone)
            .map_err(|error| io::Error::other(error.to_string()));
        let clock = clock.clone();
        async move {
            let dir = dir?;
            tokio::task::spawn_blocking(move || {
                save_and_tag(&dir, &name, &bytes, |path| {
                    quarantine::tag(unix_seconds(&*clock), path)
                })
            })
            .await
            .map_err(io::Error::other)?
        }
        .boxed()
    })
}

/// Writes into the private folder, tags and opens with `/usr/bin/open`,
/// all on the blocking pool. Without a folder (no home) opening fails.
pub fn open_file(files: Option<Arc<OpenFiles>>, clock: Arc<dyn Clock>) -> OpenFile {
    Arc::new(move |name, bytes| {
        let files = files.clone();
        let clock = clock.clone();
        async move {
            let files = files.ok_or_else(|| io::Error::other("the home folder is unknown"))?;
            tokio::task::spawn_blocking(move || {
                files.open_with(
                    &name,
                    &bytes,
                    |path| quarantine::tag(unix_seconds(&*clock), path),
                    launch,
                )
            })
            .await
            .map_err(io::Error::other)?
        }
        .boxed()
    })
}

/// Puts text on the clipboard with macOS's `pbcopy`.
pub fn copy_text() -> CopyText {
    Arc::new(|text| {
        async move {
            tokio::task::spawn_blocking(move || pipe_into("/usr/bin/pbcopy", &text))
                .await
                .map_err(io::Error::other)?
        }
        .boxed()
    })
}

/// Runs `program` with `text` as its input: not as an argument, which
/// other programs could read in the process list.
fn pipe_into(program: &str, text: &str) -> io::Result<()> {
    let mut child = Command::new(program)
        // The app has no locale of its own: read the input as UTF-8.
        .env("LC_CTYPE", "UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let written = child
        .stdin
        .take()
        .map_or(Ok(()), |mut input| input.write_all(text.as_bytes()));
    let status = child.wait()?;
    written?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("the program failed"))
    }
}

/// Copies the notice words of the app's language into the notifier's
/// shared table (the next notice uses them) and shows the menu bar in that
/// language.
pub fn system_texts(shared: SharedNoticeTexts) -> SetSystemTexts {
    Arc::new(move |strings| {
        shared.set(NoticeTexts {
            new_message: strings.notice_new_message.to_owned(),
            new_messages: strings.notice_new_messages,
            reminder: strings.notice_reminder.to_owned(),
            no_reply: strings.notice_no_reply.to_owned(),
            reminders: strings.notice_reminders,
            not_sent: strings.notice_not_sent.to_owned(),
            maybe_not_sent: strings.notice_maybe_not_sent.to_owned(),
        });
        menu::show(strings);
    })
}

/// Puts the number on the Dock icon.
pub fn show_unread() -> ShowUnread {
    Arc::new(|count| {
        let label = (count > 0).then(|| count.to_string());
        dioxus_desktop::window().window.set_badge_label(label);
    })
}

/// Where the notifier reports clicks, and where the UI reads them. The
/// channel keeps the last click until the window is there to read it, so
/// the click that started Pulse is not lost.
pub fn notice_clicks() -> (OnNoticeClick, NoticeClicks) {
    let (clicked, clicks) = watch::channel(None);
    let on_click = Arc::new(move |conversation| {
        clicked.send_replace(conversation);
    });
    (on_click, clicks)
}

/// `open <path>`: the app macOS chooses for the file. No shell; the path
/// is absolute, so it is never read as an option.
fn launch(path: &Path) -> io::Result<()> {
    let status = Command::new("/usr/bin/open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("open could not open the file"))
    }
}

/// The clock's "now" in whole seconds since 1970 (0 before it).
fn unix_seconds(clock: &dyn Clock) -> u64 {
    u64::try_from(clock.now().as_millis() / 1_000).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_goes_to_the_program_and_its_failure_comes_back() {
        assert!(pipe_into("/bin/cat", "anna@pulse.example").is_ok());
        assert!(pipe_into("/usr/bin/false", "").is_err());
        assert!(pipe_into("/nowhere/pbcopy", "").is_err());
    }
}
