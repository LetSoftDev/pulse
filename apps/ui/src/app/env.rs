//! What the client gives the UI: the facade, the clock, the time zone,
//! the system language and the few platform services the UI may not do
//! itself (ENGINEERING §1: no file system, no system clock in the UI).

use std::io;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use pulse_core::ConversationId;
use pulse_core::facade::Pulse;
use pulse_core::ports::Clock;
use pulse_core::rules::MailtoLink;
use tokio::sync::{broadcast, watch};

use super::drafts::DraftKeeper;
use crate::screens::StartProblem;
use crate::view::neighbour::Step;

/// Saves a file to the user's Downloads under the given name (or a
/// numbered one, never overwriting) and returns the name it got.
pub type SaveDownload =
    Arc<dyn Fn(String, Vec<u8>) -> BoxFuture<'static, io::Result<String>> + Send + Sync>;

/// Hands a file to the app macOS opens it with (plan U33, U48): the
/// client writes it, quarantine-tagged, into a private folder first. Only
/// for names [`opens_safely`](crate::view::files::opens_safely) accepts.
pub type OpenFile =
    Arc<dyn Fn(String, Vec<u8>) -> BoxFuture<'static, io::Result<()>> + Send + Sync>;

/// Hands a meeting, a calendar file Pulse wrote itself (ADR 0035), to the
/// user's calendar app.
pub type OpenMeeting = Arc<dyn Fn(Vec<u8>) -> BoxFuture<'static, io::Result<()>> + Send + Sync>;

/// Puts text on the clipboard.
pub type CopyText = Arc<dyn Fn(String) -> BoxFuture<'static, io::Result<()>> + Send + Sync>;

/// Prints an HTML document: macOS shows its print sheet, which also saves a
/// PDF. Ready once the sheet is there. The document may come from mail, so
/// it must run no scripts.
pub type Print = Arc<dyn Fn(String) -> BoxFuture<'static, io::Result<()>> + Send + Sync>;

/// Closes the app.
pub type Quit = Arc<dyn Fn() + Send + Sync>;

/// Deletes all of Pulse's data on this Mac (plan U34): Pulse stops, its
/// keychain entries, data files, opened files and logs are deleted. Afterwards
/// the core is gone, so the app must quit. The outcome says what was left;
/// an error means the wipe could not run.
pub type Wipe = Arc<dyn Fn() -> BoxFuture<'static, io::Result<WipeOutcome>> + Send + Sync>;

/// The conversation of the system notification clicked last; `None` for a
/// notice about several conversations, and until the first click. Every
/// click counts as a change, also a second one on the same conversation.
pub type NoticeClicks = watch::Receiver<Option<ConversationId>>;

/// The `mailto:` link opened last, in any program, once Pulse is the default
/// mail app; `None` until the first. Every link counts as a change.
pub type MailLinks = watch::Receiver<Option<MailtoLink>>;

/// Whether macOS opens `mailto:` links with Pulse, and making it so.
#[derive(Clone)]
pub struct DefaultMail {
    /// Whether it is Pulse now.
    pub is_pulse: Arc<dyn Fn() -> BoxFuture<'static, bool> + Send + Sync>,
    /// Asks macOS for it and waits for the answer. macOS may ask the user.
    pub make_pulse: Arc<dyn Fn() -> BoxFuture<'static, io::Result<()>> + Send + Sync>,
}

/// A file pasted into the message. No `Debug`: its name and content are
/// the user's.
#[derive(Clone, PartialEq, Eq)]
pub struct PastedFile {
    /// Its name; a screenshot gets one from the WebView.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    /// Its bytes; `None` if it is over the limit or could not be read.
    pub content: Option<Vec<u8>>,
}

/// Files pasted into the message at once. No `Debug`, like its files.
#[derive(Clone, PartialEq, Eq)]
pub struct Paste {
    /// The conversation they were pasted into, as the page names it
    /// (`data-conversation`): another one may be open once a large file is
    /// read.
    pub conversation: String,
    /// The files.
    pub files: Vec<PastedFile>,
}

/// Pastes of files. The open composer subscribes; without one a paste is
/// dropped, and nothing keeps it.
pub type PastedFiles = broadcast::Sender<Arc<Paste>>;

/// What the user chose in the menu bar, or by its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuCommand {
    /// Start a new chat.
    NewChat,
    /// Search in the open chat, or in all of them if none is open.
    Search,
    /// Search in all chats.
    SearchAll,
    /// Open the chat next to the open one in the list.
    OpenNeighbour(Step),
    /// Write in the open chat.
    Reply,
    /// Insert a template into the message written in the open chat.
    InsertTemplate,
    /// Archive the open chat, or bring it back.
    Archive,
    /// Mark the open chat read, or unread.
    MarkRead,
    /// Print the original that is shown.
    Print,
    /// Open the settings.
    Settings,
}

/// Commands from the menu bar. The chat list subscribes; without it (no
/// account yet) a command does nothing.
pub type MenuCommands = broadcast::Sender<MenuCommand>;

/// What a finished wipe left behind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WipeOutcome {
    /// Keychain entries that could not be deleted; the user removes them
    /// in Keychain Access.
    pub keychain_left: u32,
    /// Some of Pulse's data files could not be deleted.
    pub files_left: bool,
}

/// Platform services.
#[derive(Clone)]
pub struct Platform {
    /// Saving a file to Downloads (plan decision 10).
    pub save_download: SaveDownload,
    /// Opening a file in another app.
    pub open_file: OpenFile,
    /// Opening a meeting in the calendar app.
    pub open_meeting: OpenMeeting,
    /// Copying an address or a sign-in code.
    pub copy_text: CopyText,
    /// Printing a message.
    pub print: Print,
    /// Deleting all local data.
    pub wipe: Wipe,
    /// Quitting Pulse (after a wipe).
    pub quit: Quit,
    /// Clicks on system notifications.
    pub notice_clicks: NoticeClicks,
    /// `mailto:` links to follow.
    pub mail_links: MailLinks,
    /// Being the default mail app; `None` if this Pulse cannot be (it is not
    /// an installed app).
    pub default_mail: Option<DefaultMail>,
    /// Files pasted into the message.
    pub pasted_files: PastedFiles,
    /// Commands chosen in the menu bar.
    pub menu_commands: MenuCommands,
}

/// Everything a running UI needs.
#[derive(Clone)]
pub struct AppEnv {
    /// The core.
    pub pulse: Arc<dyn Pulse>,
    /// The time ("now" for dates and drafts).
    pub clock: Arc<dyn Clock>,
    /// The local time zone.
    pub time_zone: TimeZone,
    /// The system language tag (`ru-RU`), for the `System` setting.
    pub system_locale: Option<String>,
    /// Platform services.
    pub platform: Platform,
    /// The composer's draft lock and unsaved draft, which the client
    /// saves when Pulse quits.
    pub drafts: DraftKeeper,
}

/// How the app starts: running, or with the reason it cannot.
#[derive(Clone)]
pub enum Launch {
    /// Pulse started.
    Running(Box<AppEnv>),
    /// Pulse cannot start; the window explains why.
    Failed {
        /// Why.
        problem: StartProblem,
        /// The system language, for the explanation.
        system_locale: Option<String>,
        /// Closing the app.
        quit: Quit,
    },
}
