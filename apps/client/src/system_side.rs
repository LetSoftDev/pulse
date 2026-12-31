//! Keeps what macOS shows of Pulse up to date: the menu bar, the Dock icon,
//! the words of notifications, the launch agent, and the window when a
//! notification or a `mailto:` link is clicked, and the app lock. All of it goes on while the window is closed.

use std::cell::Cell;
use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_runtime::{NoticeTexts, SharedNoticeTexts};
use pulse_ui::app::{MailLinks, NoticeClicks};
use pulse_ui::i18n::Strings;

use crate::background::{Status, watch};
use crate::blink::blink;
use crate::login_item::LoginItem;
use crate::main_window::{self, on_main};
use crate::{app_lock, menu, tray};

thread_local! {
    /// On the main thread: a wipe has deleted the mail.
    static WIPED: Cell<bool> = const { Cell::new(false) };
}

/// What it needs from the start of Pulse.
#[derive(Clone)]
pub struct SystemSide {
    /// The core, read only.
    pub pulse: Arc<dyn Pulse>,
    /// The system's language, for the `System` setting.
    pub locale: Option<String>,
    /// The words of the next notification.
    pub notice_texts: SharedNoticeTexts,
    /// Clicks on notifications.
    pub notice_clicks: NoticeClicks,
    /// `mailto:` links.
    pub mail_links: MailLinks,
    /// The launch agent, if this Pulse may have one.
    pub login_item: Option<LoginItem>,
}

/// Shows the menu bar icon in the language of `s` and starts the tasks, once
/// the window is there (`dioxus-desktop` loads the page even if it is hidden).
/// `None` when Pulse could not start: then its window is
/// all there is.
pub fn use_system_side(side: Option<SystemSide>, s: &Strings) {
    use_hook(|| {
        let Some(side) = side else { return };
        // Until the core has been read.
        tray::show(s, 0);
        let mut clicks = side.notice_clicks.clone();
        // Tokio's tasks: the UI's own wait for its page.
        tokio::spawn(async move {
            while clicks.changed().await.is_ok() {
                on_main(main_window::show);
            }
        });
        let mut links = side.mail_links.clone();
        tokio::spawn(async move {
            while links.changed().await.is_ok() {
                on_main(main_window::show);
            }
        });
        tokio::spawn(app_lock::watch(side.pulse.clone()));
        tokio::spawn(app_lock::each_time_it_changes(side.pulse.clone(), || {
            on_main(main_window::follow_lock);
        }));
        let (new_mail, wait) = tokio::sync::watch::channel(false);
        tokio::spawn(blink(wait, |frame| on_main(move || tray::show_dot(frame))));
        tokio::spawn(async move {
            let (pulse, locale) = (side.pulse.clone(), side.locale.clone());
            let changed = move |now: Status, before| {
                new_mail.send_replace(now.unread > 0);
                side.apply(now, before);
            };
            watch(pulse, locale, changed).await;
        });
    });
}

impl SystemSide {
    fn apply(&self, now: Status, before: Option<Status>) {
        let s = now.language.strings();
        let new_language = before.is_none_or(|before| before.language != now.language);
        if new_language {
            self.notice_texts.set(notice_texts(s));
        }
        if before.is_none_or(|before| before.open_at_login != now.open_at_login)
            && let Some(item) = &self.login_item
            && let Err(error) = item.set(now.open_at_login)
        {
            tracing::warn!(kind = ?error.kind(), "the launch agent could not be changed");
        }
        on_main(move || {
            // Read before the wipe, shown after it.
            if WIPED.get() {
                return;
            }
            if new_language {
                menu::show(s);
            }
            tray::show(s, now.unread);
            main_window::show_unread(now.unread);
        });
    }
}

/// Takes away what tells of mail that a wipe has deleted. The window alone is
/// left, to say how it went: closing it quits.
pub fn forget_mail() {
    on_main(|| {
        WIPED.set(true);
        tray::hide();
        main_window::show_unread(0);
        main_window::stop_hiding();
    });
}

fn notice_texts(s: &Strings) -> NoticeTexts {
    NoticeTexts {
        new_message: s.notice_new_message.to_owned(),
        new_messages: s.notice_new_messages,
        reminder: s.reminder.to_owned(),
        no_reply: s.no_reply.to_owned(),
        reminders: s.notice_reminders,
        not_sent: s.notice_not_sent.to_owned(),
        maybe_not_sent: s.notice_maybe_not_sent.to_owned(),
        reply: s.reply.to_owned(),
        reply_to_all: s.notice_reply_to_all.to_owned(),
        reply_placeholder: s.message_placeholder.to_owned(),
        send: s.send.to_owned(),
        mark_read: s.notice_mark_read.to_owned(),
        archive: s.archive.to_owned(),
    }
}
