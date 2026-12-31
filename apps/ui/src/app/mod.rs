//! The containers: they call the facade and feed the screens (plan
//! decision 4). One per area; the event loop refreshes them.

pub mod accounts;
pub mod add_account;
mod address_book;
mod addressing;
mod app_lock;
pub mod attach;
pub mod blocked;
pub mod chat_actions;
pub mod chat_search;
pub mod chats;
pub mod composer;
pub mod conversation;
pub mod copy_code;
pub mod data;
mod default_mail;
pub mod drafts;
pub mod edit_account;
pub mod encryption;
pub mod env;
pub mod events;
mod file_list;
pub mod files;
pub mod forward;
pub mod join;
pub mod key_check;
pub mod lock;
mod mail_links;
pub mod menu_commands;
pub mod namesakes;
mod neighbours;
pub mod new_chat;
pub mod notice_clicks;
pub mod original;
mod pages;
pub mod people;
mod photos;
mod previews;
mod print;
mod reactions;
pub mod remind;
pub mod removal;
pub mod root;
pub mod row_menu;
pub mod search;
pub mod send_later;
pub mod settings;
pub mod state;
pub mod take_back;
pub mod templates;
pub mod unread;
pub mod unsubscribe;
pub mod welcome;
pub mod wipe;

pub use drafts::DraftKeeper;
pub use env::{
    AppEnv, CopyText, DefaultMail, Launch, MailLinks, MenuCommand, MenuCommands, NoticeClicks,
    OpenFile, OpenMeeting, Paste, PastedFile, PastedFiles, Platform, Print, Quit, SaveDownload,
    Wipe, WipeOutcome,
};
pub use root::App;
pub use state::{AppState, Pane};

#[cfg(test)]
mod attach_tests;
#[cfg(test)]
mod blocked_tests;
#[cfg(test)]
mod chat_actions_tests;
#[cfg(test)]
mod chat_keys_tests;
#[cfg(test)]
mod chat_search_tests;
#[cfg(test)]
mod copy_code_tests;
#[cfg(test)]
mod data_tests;
#[cfg(test)]
mod encryption_tests;
#[cfg(test)]
mod file_list_tests;
#[cfg(test)]
mod files_tests;
#[cfg(test)]
mod forward_tests;
#[cfg(test)]
mod harness;
#[cfg(test)]
mod join_tests;
#[cfg(test)]
mod key_check_tests;
#[cfg(test)]
mod lock_tests;
#[cfg(test)]
mod mail_links_tests;
#[cfg(test)]
mod menu_commands_tests;
#[cfg(test)]
mod namesakes_tests;
#[cfg(test)]
mod notice_clicks_tests;
#[cfg(test)]
mod original_tests;
#[cfg(test)]
mod pending_tests;
#[cfg(test)]
mod people_tests;
#[cfg(test)]
mod photos_tests;
#[cfg(test)]
mod previews_tests;
#[cfg(test)]
mod print_tests;
#[cfg(test)]
mod reactions_tests;
#[cfg(test)]
mod remind_tests;
#[cfg(test)]
mod removal_tests;
#[cfg(test)]
mod reply_tests;
#[cfg(test)]
mod row_menu_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod send_later_tests;
#[cfg(test)]
mod sender_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod templates_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod thread_tests;
#[cfg(test)]
mod unsubscribe_tests;
#[cfg(test)]
mod uploads_tests;
#[cfg(test)]
mod wipe_tests;
