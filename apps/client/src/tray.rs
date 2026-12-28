//! Pulse in the right half of the menu bar: a dot on the icon while there are
//! new messages; the menu says how many, opens the window and quits.

use std::cell::RefCell;

use anyhow::Result;
use dioxus_desktop::icon_from_memory;
use dioxus_desktop::muda::{Menu, MenuItem, PredefinedMenuItem as System};
use dioxus_desktop::trayicon::{TrayIcon, TrayIconBuilder};
use pulse_ui::i18n::Strings;

use crate::menu::QUIT;

/// The id macOS reports *Open Pulse* with.
pub const OPEN: &str = "open-pulse";

const NOTHING_NEW: &[u8] = include_bytes!("../assets/icon/tray.png");
const NEW: &[u8] = include_bytes!("../assets/icon/tray-unread.png");

thread_local! {
    static SHOWN: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

struct Tray {
    icon: TrayIcon,
    /// How many messages are new. Not a command.
    status: MenuItem,
    open: MenuItem,
    quit: MenuItem,
}

/// Shows the icon with `unread` new messages, in the language of `s`. Only
/// on the main thread, once the window is there.
pub fn show(s: &Strings, unread: u32) {
    SHOWN.with_borrow_mut(|shown| {
        let result = match shown {
            Some(tray) => tray.update(s, unread),
            None => Tray::new(s, unread).map(|tray| *shown = Some(tray)),
        };
        if let Err(error) = result {
            tracing::warn!(%error, "the menu bar icon is not up to date");
        }
    });
}

/// Takes the icon away. Only on the main thread.
pub fn hide() {
    SHOWN.take();
}

impl Tray {
    fn new(s: &Strings, unread: u32) -> Result<Self> {
        let status = MenuItem::new("", false, None);
        let open = MenuItem::with_id(OPEN, s.menu_open, true, None);
        let quit = MenuItem::with_id(QUIT, s.menu_quit, true, None);
        let menu = Menu::with_items(&[
            &status,
            &System::separator(),
            &open,
            &System::separator(),
            &quit,
        ])?;
        let tray = Self {
            icon: TrayIconBuilder::new().with_menu(Box::new(menu)).build()?,
            status,
            open,
            quit,
        };
        tray.update(s, unread)?;
        Ok(tray)
    }

    fn update(&self, s: &Strings, unread: u32) -> Result<()> {
        let status = status(s, unread);
        self.status.set_text(&status);
        self.open.set_text(s.menu_open);
        self.quit.set_text(s.menu_quit);
        self.icon.set_tooltip(Some(&status))?;
        let icon = icon_from_memory(if unread > 0 { NEW } else { NOTHING_NEW })
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        // A template: macOS gives it the colour of the menu bar.
        self.icon.set_icon_with_as_template(Some(icon), true)?;
        Ok(())
    }
}

fn status(s: &Strings, unread: u32) -> String {
    if unread == 0 {
        s.no_new_messages.to_owned()
    } else {
        (s.notice_new_messages)(unread)
    }
}

#[cfg(test)]
mod tests {
    use dioxus_desktop::trayicon::Icon;
    use pulse_ui::i18n::{EN, RU};

    use super::*;

    #[test]
    fn the_status_says_how_many_messages_are_new() {
        assert_eq!(status(&EN, 0), "No new messages");
        assert_eq!(status(&EN, 1), "1 new message");
        assert_eq!(status(&RU, 3), "3 новых сообщения");
    }

    #[test]
    fn both_icons_can_be_read() {
        for png in [NOTHING_NEW, NEW] {
            assert!(icon_from_memory::<Icon>(png).is_ok());
        }
    }
}
