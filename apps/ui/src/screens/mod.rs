//! Screens: components composed into the screens of the spec (§8),
//! presentational only (props in, events out); `app/` feeds them.

pub mod add_account;
pub mod chat_list;
pub mod conversation;
pub mod import;
pub mod layout;
pub mod original;
pub mod settings;
pub mod start_error;
pub mod welcome;

pub use add_account::{AddAccountScreen, AddStep};
pub use chat_list::{CATEGORIES, ChatListPanel, Tab};
pub use conversation::{ConversationPane, EmptyPane};
pub use import::{ImportInput, ImportPanel};
pub use layout::DesktopLayout;
pub use original::OriginalPane;
pub use settings::{ExportInput, SettingsPane};
pub use start_error::{StartErrorScreen, StartProblem};
pub use welcome::WelcomeScreen;

#[cfg(test)]
mod tests;
