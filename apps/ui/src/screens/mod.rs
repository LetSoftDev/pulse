//! Screens: components composed into the screens of the spec (§8),
//! presentational only (props in, events out); `app/` feeds them.

mod account_fields;
pub mod add_account;
pub mod chat_list;
pub mod conversation;
pub mod edit_account;
pub mod forward;
pub mod import;
pub mod layout;
pub mod new_chat;
pub mod original;
pub mod people;
pub mod remind;
pub mod settings;
pub mod start_error;
pub mod unsubscribe;
pub mod welcome;

pub use add_account::{AddAccountScreen, AddStep, BrowserSignIn};
pub use chat_list::{CATEGORIES, ChatListPanel, Tab};
pub use conversation::{ConversationPane, EmptyPane};
pub use edit_account::EditAccountPane;
pub use forward::ForwardPane;
pub use import::ImportInput;
pub use layout::DesktopLayout;
pub use new_chat::NewChatPane;
pub use original::OriginalPane;
pub use people::PeoplePane;
pub use remind::RemindDialog;
pub use settings::{ExportInput, SettingsPane};
pub use start_error::{StartErrorScreen, StartProblem};
pub use unsubscribe::UnsubscribeDialog;
pub use welcome::WelcomeScreen;

#[cfg(test)]
mod tests;
