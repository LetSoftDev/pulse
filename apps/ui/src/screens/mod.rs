//! Screens: components composed into the screens of the spec (§8),
//! presentational only (props in, events out); `app/` feeds them.

mod account_fields;
pub mod add_account;
pub mod chat_list;
pub mod conversation;
pub mod edit_account;
pub mod files;
pub mod forward;
pub mod import;
pub mod join;
mod key_check;
pub mod layout;
mod locked;
pub mod new_chat;
pub mod original;
mod other_addresses;
pub mod people;
pub mod settings;
pub mod start_error;
pub mod templates;
pub mod unsubscribe;
pub mod welcome;
pub mod when;

pub use add_account::{AddAccountScreen, AddStep, BrowserSignIn};
pub use chat_list::{CATEGORIES, ChatListPanel, Tab};
pub use conversation::{ConversationPane, EmptyPane};
pub use edit_account::{AddressChange, EditAccountPane};
pub use files::FilesPane;
pub use forward::ForwardPane;
pub use import::ImportInput;
pub use join::JoinDialog;
pub use key_check::KeyCheckDialog;
pub use layout::DesktopLayout;
pub use locked::LockedScreen;
pub use new_chat::NewChatPane;
pub use original::OriginalPane;
pub use people::PeoplePane;
pub use settings::{ExportInput, OwnAccentDialog, SettingsPane};
pub use start_error::{StartErrorScreen, StartProblem};
pub use templates::{TemplateDialog, TemplatePicker, TemplateText};
pub use unsubscribe::UnsubscribeDialog;
pub use welcome::WelcomeScreen;
pub use when::WhenDialog;

#[cfg(test)]
mod appearance_tests;
#[cfg(test)]
mod templates_tests;
#[cfg(test)]
mod tests;
