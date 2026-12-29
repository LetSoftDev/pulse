//! The buttons of notices, as macOS wants them: named sets ("categories")
//! that a notice refers to.

use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSSet, NSString};
use objc2_user_notifications::{
    UNNotificationAction, UNNotificationActionOptions, UNNotificationCategory,
    UNNotificationCategoryOptions, UNTextInputNotificationAction, UNUserNotificationCenter,
};

use crate::NoticeTexts;
use crate::responses::{ARCHIVE, Buttons, MARK_READ, REPLY};

/// Tells `center` every set of buttons, worded with `texts`. It replaces the
/// sets of before, also on notices already shown.
pub(super) fn register(center: &UNUserNotificationCenter, texts: &NoticeTexts) {
    center.setNotificationCategories(&NSSet::from_retained_slice(&[
        category(Buttons::WithReply, texts),
        category(Buttons::WithReplyToAll, texts),
        category(Buttons::WithoutReply, texts),
    ]));
}

fn category(buttons: Buttons, texts: &NoticeTexts) -> Retained<UNNotificationCategory> {
    let mut actions = vec![
        action(MARK_READ, &texts.mark_read),
        action(ARCHIVE, &texts.archive),
    ];
    match buttons {
        Buttons::WithReply => actions.insert(0, reply(&texts.reply, texts)),
        Buttons::WithReplyToAll => actions.insert(0, reply(&texts.reply_to_all, texts)),
        Buttons::WithoutReply => {}
    }
    UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
        &NSString::from_str(buttons.category()),
        &NSArray::from_retained_slice(&actions),
        &NSArray::new(),
        UNNotificationCategoryOptions::empty(),
    )
}

/// On a locked screen macOS asks to unlock the Mac first: whoever walks by
/// must not answer or put mail away.
const OPTIONS: UNNotificationActionOptions = UNNotificationActionOptions::AuthenticationRequired;

fn action(identifier: &str, title: &str) -> Retained<UNNotificationAction> {
    UNNotificationAction::actionWithIdentifier_title_options(
        &NSString::from_str(identifier),
        &NSString::from_str(title),
        OPTIONS,
    )
}

fn reply(title: &str, texts: &NoticeTexts) -> Retained<UNNotificationAction> {
    UNTextInputNotificationAction::actionWithIdentifier_title_options_textInputButtonTitle_textInputPlaceholder(
        &NSString::from_str(REPLY),
        &NSString::from_str(title),
        OPTIONS,
        &NSString::from_str(&texts.send),
        &NSString::from_str(&texts.reply_placeholder),
    )
    .into_super()
}

#[cfg(test)]
mod tests {
    use objc2::rc::autoreleasepool;

    use super::*;

    #[test]
    fn a_reply_needs_the_text_and_every_button_an_unlocked_mac() {
        autoreleasepool(|_| {
            let texts = NoticeTexts::english();
            let shown = |buttons| {
                let actions = category(buttons, &texts).actions().to_vec();
                assert!(actions.iter().all(|action| action.options() == OPTIONS));
                let pairs = actions
                    .iter()
                    .map(|action| (action.identifier().to_string(), action.title().to_string()));
                pairs.collect::<Vec<_>>()
            };
            let pair = |id: &str, title: &str| (id.to_owned(), title.to_owned());
            let quick = [pair(MARK_READ, "Mark as read"), pair(ARCHIVE, "Archive")];
            assert_eq!(shown(Buttons::WithoutReply), quick);
            let with_reply = shown(Buttons::WithReply);
            assert_eq!(with_reply[0], pair(REPLY, "Reply"));
            assert_eq!(with_reply[1..], quick);
            let to_all = shown(Buttons::WithReplyToAll);
            assert_eq!(to_all[0], pair(REPLY, "Reply to all"));
        });
    }
}
