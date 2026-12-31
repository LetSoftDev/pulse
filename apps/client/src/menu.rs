//! The menu bar, in the app's language. Its commands reach the UI through
//! [`MenuCommands`]; the other items are macOS's own.

use std::cell::RefCell;
use std::sync::Arc;

use dioxus_desktop::muda::accelerator::{Accelerator, Code, Modifiers};
use dioxus_desktop::muda::{
    Menu, MenuItem, MenuItemKind, PredefinedMenuItem as System, Result, Submenu,
};
use dioxus_desktop::use_muda_event_handler;
use pulse_core::facade::Pulse;
use pulse_ui::app::{MenuCommand, MenuCommands};
use pulse_ui::i18n::Strings;
use pulse_ui::view::neighbour::Step;

use crate::{app_lock, main_window};

/// The id macOS reports *Quit Pulse* with, here and in the menu of the menu
/// bar icon. Not macOS's own item: that one ends Pulse with the page still
/// there, and WebKit could write to its folders after they were deleted.
pub const QUIT: &str = "quit-pulse";

/// The id macOS reports *Lock Pulse* with. Not one of the commands for the UI,
/// which hears of nothing while the window is closed.
const LOCK: &str = "lock-pulse";

/// The commands for the UI.
const COMMANDS: [MenuCommand; 11] = [
    MenuCommand::NewChat,
    MenuCommand::Search,
    MenuCommand::SearchAll,
    MenuCommand::OpenNeighbour(Step::Next),
    MenuCommand::OpenNeighbour(Step::Previous),
    MenuCommand::Reply,
    MenuCommand::InsertTemplate,
    MenuCommand::Archive,
    MenuCommand::MarkRead,
    MenuCommand::Print,
    MenuCommand::Settings,
];

/// The id macOS reports `command` with.
const fn id_of(command: MenuCommand) -> &'static str {
    match command {
        MenuCommand::NewChat => "new-chat",
        MenuCommand::Search => "search",
        MenuCommand::SearchAll => "search-all",
        MenuCommand::OpenNeighbour(Step::Next) => "next-chat",
        MenuCommand::OpenNeighbour(Step::Previous) => "previous-chat",
        MenuCommand::Reply => "reply",
        MenuCommand::InsertTemplate => "insert-template",
        MenuCommand::Archive => "archive",
        MenuCommand::MarkRead => "mark-read",
        MenuCommand::Print => "print",
        MenuCommand::Settings => "settings",
    }
}

/// Whether `command` is for the open chat, which must then be seen.
const fn is_for_open_chat(command: MenuCommand) -> bool {
    match command {
        MenuCommand::OpenNeighbour(_)
        | MenuCommand::Reply
        | MenuCommand::InsertTemplate
        | MenuCommand::Archive
        | MenuCommand::MarkRead
        | MenuCommand::Print => true,
        MenuCommand::NewChat
        | MenuCommand::Search
        | MenuCommand::SearchAll
        | MenuCommand::Settings => false,
    }
}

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

/// Passes the commands chosen in the menu bar on to the UI. A closed window
/// comes back for them, but not for those that change a chat nobody sees.
/// *Lock Pulse* locks `pulse`; without a lock it shows where to turn one on.
pub fn use_menu_commands(commands: Option<MenuCommands>, pulse: Option<Arc<dyn Pulse>>) {
    use_muda_event_handler(move |event| {
        let (Some(commands), Some(pulse)) = (&commands, &pulse) else {
            return;
        };
        let command = match event.id().as_ref() {
            LOCK if app_lock::lock_now(pulse.clone()) => return,
            LOCK => MenuCommand::Settings,
            id => match command_of(id) {
                Some(command) => command,
                None => return,
            },
        };
        // Held down, a key would open chat after chat, and mark them read.
        if main_window::key_repeats() {
            return;
        }
        if !main_window::is_visible() {
            if is_for_open_chat(command) {
                return;
            }
            // Later: the event loop is still busy with this event.
            main_window::on_main(main_window::show);
        }
        // Nobody listens until there is an account.
        let _ = commands.send(command);
    });
}

fn command_of(id: &str) -> Option<MenuCommand> {
    COMMANDS.into_iter().find(|command| id_of(*command) == id)
}

/// The menu bar in the language of `s`. macOS names the first menu after
/// the app.
fn menu_bar(s: &Strings) -> Result<Menu> {
    let app = Submenu::with_items(
        "Pulse",
        true,
        &[
            &item(
                id_of(MenuCommand::Settings),
                s.menu_settings,
                Modifiers::SUPER,
                Code::Comma,
            ),
            &System::separator(),
            &item(LOCK, s.menu_lock, Modifiers::SUPER, Code::KeyL),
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
            &item(
                id_of(MenuCommand::NewChat),
                s.new_chat,
                Modifiers::SUPER,
                Code::KeyN,
            ),
            &System::separator(),
            &System::close_window(Some(s.menu_close_window)),
            &System::separator(),
            &item(
                id_of(MenuCommand::Print),
                s.print,
                Modifiers::SUPER,
                Code::KeyP,
            ),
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
            &item(
                id_of(MenuCommand::Search),
                s.search,
                Modifiers::SUPER,
                Code::KeyF,
            ),
            &item(
                id_of(MenuCommand::SearchAll),
                s.menu_search_all,
                everywhere,
                Code::KeyF,
            ),
        ],
    )?;
    let chat = chat_menu(s)?;
    let window = Submenu::with_items(
        s.menu_window,
        true,
        &[
            &System::minimize(Some(s.menu_minimize)),
            &System::maximize(Some(s.menu_zoom)),
            &System::fullscreen(Some(s.menu_fullscreen)),
        ],
    )?;
    Menu::with_items(&[&app, &file, &edit, &chat, &window])
}

/// What can be done with the open chat. ⌘↓ and ⌥↓ alone move the cursor in
/// a text, so the way through the list takes both; the other keys are those
/// of Apple's Mail.
fn chat_menu(s: &Strings) -> Result<Submenu> {
    let list = Modifiers::SUPER | Modifiers::ALT;
    let archive = Modifiers::SUPER | Modifiers::CONTROL;
    let mark = Modifiers::SUPER | Modifiers::SHIFT;
    Submenu::with_items(
        s.menu_chat,
        true,
        &[
            &item(
                id_of(MenuCommand::OpenNeighbour(Step::Next)),
                s.menu_next_chat,
                list,
                Code::ArrowDown,
            ),
            &item(
                id_of(MenuCommand::OpenNeighbour(Step::Previous)),
                s.menu_previous_chat,
                list,
                Code::ArrowUp,
            ),
            &System::separator(),
            &item(
                id_of(MenuCommand::Reply),
                s.reply,
                Modifiers::SUPER,
                Code::KeyR,
            ),
            // No key of its own: a slash in the empty message does the same.
            &MenuItem::with_id(
                id_of(MenuCommand::InsertTemplate),
                s.menu_insert_template,
                true,
                None,
            ),
            &item(
                id_of(MenuCommand::Archive),
                s.menu_archive,
                archive,
                Code::KeyA,
            ),
            &item(
                id_of(MenuCommand::MarkRead),
                s.menu_mark_read,
                mark,
                Code::KeyU,
            ),
        ],
    )
}

fn item(id: &str, text: &str, keys: Modifiers, key: Code) -> MenuItem {
    MenuItem::with_id(id, text, true, Some(Accelerator::new(Some(keys), key)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_items_are_commands() {
        for command in COMMANDS {
            assert_eq!(command_of(id_of(command)), Some(command));
        }
        assert_eq!(command_of(QUIT), None);
        assert_eq!(command_of(LOCK), None);
        assert_eq!(command_of("1003"), None);
    }
}
