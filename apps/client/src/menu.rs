//! The menu bar, in the app's language. Its commands reach the UI through
//! [`MenuCommands`]; the other items are macOS's own.

use std::cell::RefCell;

use dioxus_desktop::muda::accelerator::{Accelerator, Code, Modifiers};
use dioxus_desktop::muda::{
    Menu, MenuItem, MenuItemKind, PredefinedMenuItem as System, Result, Submenu,
};
use dioxus_desktop::use_muda_event_handler;
use pulse_ui::app::{MenuCommand, MenuCommands};
use pulse_ui::i18n::Strings;

/// The id macOS reports *Quit Pulse* with, here and in the menu of the menu
/// bar icon. Not macOS's own item: that one ends Pulse with the page still
/// there, and WebKit could write to its folders after they were deleted.
pub const QUIT: &str = "quit-pulse";

/// The commands for the UI, by the ids macOS reports them with.
const COMMANDS: [(&str, MenuCommand); 3] = [
    ("new-chat", MenuCommand::NewChat),
    ("search", MenuCommand::Search),
    ("search-all", MenuCommand::SearchAll),
];

thread_local! {
    /// The menu bar shown last: macOS does not keep its items alive.
    static SHOWN: RefCell<Option<Menu>> = const { RefCell::new(None) };
}

/// Replaces the menu bar with one in the language of `s`. Only on the main
/// thread, once the window is there.
pub fn show(s: &Strings) {
    match menu_bar(s) {
        Ok(menu) => {
            menu.init_for_nsapp();
            // macOS adds its own window items to the last one.
            if let Some(MenuItemKind::Submenu(window)) = menu.items().last() {
                window.set_as_windows_menu_for_nsapp();
            }
            SHOWN.replace(Some(menu));
        }
        Err(error) => tracing::warn!(%error, "the menu bar keeps its language"),
    }
}

/// Passes the commands chosen in the menu bar on to the UI.
pub fn use_menu_commands(commands: Option<MenuCommands>) {
    use_muda_event_handler(move |event| {
        if let (Some(commands), Some(command)) = (&commands, command_of(event.id().as_ref())) {
            // Nobody listens until there is an account.
            let _ = commands.send(command);
        }
    });
}

fn command_of(id: &str) -> Option<MenuCommand> {
    COMMANDS
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, command)| *command)
}

/// The menu bar in the language of `s`. macOS names the first menu after
/// the app.
fn menu_bar(s: &Strings) -> Result<Menu> {
    let app = Submenu::with_items(
        "Pulse",
        true,
        &[
            &System::hide(Some(s.menu_hide)),
            &System::hide_others(Some(s.menu_hide_others)),
            &System::show_all(Some(s.menu_show_all)),
            &System::separator(),
            &item(QUIT, s.menu_quit, Modifiers::SUPER, Code::KeyQ),
        ],
    )?;
    let file = Submenu::with_items(
        s.menu_file,
        true,
        &[
            &item("new-chat", s.new_chat, Modifiers::SUPER, Code::KeyN),
            &System::separator(),
            &System::close_window(Some(s.menu_close_window)),
        ],
    )?;
    let everywhere = Modifiers::SUPER | Modifiers::SHIFT;
    let edit = Submenu::with_items(
        s.menu_edit,
        true,
        &[
            &System::undo(Some(s.menu_undo)),
            &System::redo(Some(s.menu_redo)),
            &System::separator(),
            &System::cut(Some(s.menu_cut)),
            &System::copy(Some(s.menu_copy)),
            &System::paste(Some(s.menu_paste)),
            &System::select_all(Some(s.menu_select_all)),
            &System::separator(),
            &item("search", s.search, Modifiers::SUPER, Code::KeyF),
            &item("search-all", s.menu_search_all, everywhere, Code::KeyF),
        ],
    )?;
    let window = Submenu::with_items(
        s.menu_window,
        true,
        &[
            &System::minimize(Some(s.menu_minimize)),
            &System::maximize(Some(s.menu_zoom)),
            &System::fullscreen(Some(s.menu_fullscreen)),
        ],
    )?;
    Menu::with_items(&[&app, &file, &edit, &window])
}

fn item(id: &str, text: &str, keys: Modifiers, key: Code) -> MenuItem {
    MenuItem::with_id(id, text, true, Some(Accelerator::new(Some(keys), key)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_items_are_commands() {
        assert_eq!(command_of("new-chat"), Some(MenuCommand::NewChat));
        assert_eq!(command_of("search"), Some(MenuCommand::Search));
        assert_eq!(command_of("search-all"), Some(MenuCommand::SearchAll));
        assert_eq!(command_of(QUIT), None);
        assert_eq!(command_of("1003"), None);
    }
}
