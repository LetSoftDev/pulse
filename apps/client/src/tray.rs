//! Pulse in the right half of the menu bar: a dot on the icon that blinks softly
//! while there are new messages; the menu says how many, opens the window and quits.

use std::cell::RefCell;

use anyhow::{Context as _, Result};
use dioxus_desktop::icon_from_memory;
use dioxus_desktop::muda::{Menu, MenuItem, PredefinedMenuItem as System};
use dioxus_desktop::trayicon::{Icon, TrayIcon, TrayIconBuilder};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSStatusBarButton, NSWorkspace};
use pulse_ui::i18n::Strings;

use crate::blink::frames;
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
    /// The icon while nothing is new.
    nothing_new: Retained<NSImage>,
    /// The icon with its dot, from full to faintest ([`frames`]). Made once:
    /// `tray-icon` would make a PNG file of each frame every time.
    new: Vec<Retained<NSImage>>,
    has_new: bool,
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

/// Shows the dot as in this frame of [`frames`], if there is one. It stays full
/// where the user asked macOS for less motion. Only on the main thread.
pub fn show_dot(frame: usize) {
    SHOWN.with_borrow(|shown| {
        let Some(tray) = shown.as_ref().filter(|tray| tray.has_new) else {
            return;
        };
        let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        tray.show_image(tray.new.get(if still { 0 } else { frame }));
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
        let icon = TrayIconBuilder::new().with_menu(Box::new(menu)).build()?;
        let new = frames(NOTHING_NEW, NEW)?;
        let nothing_new =
            icon_from_memory(NOTHING_NEW).map_err(|error| anyhow::anyhow!("{error}"))?;
        let mut tray = Self {
            new: new
                .into_iter()
                .map(|frame| image(&icon, frame))
                .collect::<Result<_>>()?,
            // The last one made is the one macOS shows.
            nothing_new: image(&icon, nothing_new)?,
            has_new: false,
            icon,
            status,
            open,
            quit,
        };
        tray.update(s, unread)?;
        Ok(tray)
    }

    fn update(&mut self, s: &Strings, unread: u32) -> Result<()> {
        let status = status(s, unread);
        self.status.set_text(&status);
        self.open.set_text(s.menu_open);
        self.quit.set_text(s.menu_quit);
        self.icon.set_tooltip(Some(&status))?;
        // One more message does not disturb the blinking.
        if self.has_new != (unread > 0) {
            self.has_new = unread > 0;
            self.show_image(if self.has_new {
                self.new.first()
            } else {
                Some(&self.nothing_new)
            });
        }
        Ok(())
    }

    fn show_image(&self, image: Option<&Retained<NSImage>>) {
        if let (Some(button), Some(image)) = (button(&self.icon), image) {
            button.setImage(Some(image));
        }
    }
}

/// What macOS shows of `tray`.
fn button(tray: &TrayIcon) -> Option<Retained<NSStatusBarButton>> {
    tray.ns_status_item()?.button(MainThreadMarker::new()?)
}

/// `icon` as macOS wants it, which is what `tray` shows from now on.
fn image(tray: &TrayIcon, icon: Icon) -> Result<Retained<NSImage>> {
    // A template: macOS gives it the colour of the menu bar.
    tray.set_icon_with_as_template(Some(icon), true)?;
    button(tray)
        .and_then(|button| button.image())
        .context("the icon has no image")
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
    use pulse_ui::i18n::{EN, RU};

    use super::*;

    #[test]
    fn the_status_says_how_many_messages_are_new() {
        assert_eq!(status(&EN, 0), "No new messages");
        assert_eq!(status(&EN, 1), "1 new message");
        assert_eq!(status(&RU, 3), "3 новых сообщения");
    }

    #[test]
    fn the_icons_can_be_read() {
        assert!(icon_from_memory::<Icon>(NOTHING_NEW).is_ok());
        assert!(frames(NOTHING_NEW, NEW).is_ok());
    }
}
