//! Small presentational components (docs/ENGINEERING.md §8): plain props
//! in, events out; they never call the facade.

mod app_root;
pub mod avatar;
pub mod banner;
mod blocked_line;
pub mod bubble;
mod bubble_files;
pub mod buttons;
pub mod chat_menu;
pub mod chat_row;
pub mod chat_search;
pub mod composer;
mod copy_code;
pub mod day_separator;
pub mod dialog;
mod emoji_grid;
mod emoji_picker;
pub mod fields;
pub mod file_card;
pub mod icon;
pub(crate) mod into_sight;
pub mod logo;
mod meeting_card;
pub mod menu;
mod message_actions;
mod new_address_line;
mod nothing_found;
pub mod person_row;
mod photo_grid;
mod radio_group;
mod reactions;
pub mod search_filters;
pub mod segmented;
pub mod select;
mod sender;
pub mod setting_row;
mod star;
pub mod switch;
pub(crate) mod typed;
mod undo_pill;

pub use app_root::AppRoot;
pub use avatar::{Avatar, AvatarSize};
pub use banner::{Banner, BannerTone};
pub use blocked_line::BlockedLine;
pub use bubble::{Bubble, Quote};
pub use buttons::{BackButton, IconButton, PrimaryButton, SoftButton, TextButton};
pub use chat_menu::{ChatContextMenu, ChatMenu};
pub use chat_row::ChatRow;
pub use chat_search::ChatSearchPanel;
pub use composer::{Composer, ComposerFile};
pub use day_separator::{AddressLine, DaySeparator, NewMarker, SubjectLine};
pub use dialog::{ConfirmDialog, InfoDialog};
pub use emoji_picker::{EmojiPicker, PickerPlace};
pub use fields::{FieldKind, SearchField, TextArea, TextField};
pub use file_card::{FileAction, FileCard, FileRequest, FileState};
pub use icon::{Icon, IconName};
pub use logo::Logo;
pub use meeting_card::MeetingCard;
pub use menu::{ContextMenu, Menu, MenuItem, MenuPoint};
pub use new_address_line::NewAddressLine;
pub use nothing_found::NothingFound;
pub use person_row::{NoPeople, PeopleList, PersonRow};
pub use radio_group::{RadioGroup, RadioOption};
pub use search_filters::SearchFilterBar;
pub use segmented::Segmented;
pub use select::{PillSelect, Select};
pub use setting_row::{SettingRow, SettingsGroup};
pub use star::StarredToggle;
pub use switch::Switch;
pub use undo_pill::UndoPill;

#[cfg(test)]
mod arrow_keys_tests;
#[cfg(test)]
mod control_tests;
#[cfg(test)]
mod file_card_tests;
#[cfg(test)]
pub(crate) mod menu_tests;
#[cfg(test)]
mod reactions_tests;
#[cfg(test)]
mod tests;
