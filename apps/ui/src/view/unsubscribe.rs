//! What the dialog about leaving a newsletter says, step by step (ADR
//! 0020).

use jiff::tz::TimeZone;
use pulse_core::Timestamp;
use pulse_core::address::without_hidden;
use pulse_core::model::UnsubscribeLink;
use pulse_core::views::{UnsubscribeOffer, UnsubscribeWay};

use super::format::date;
use crate::i18n::Strings;

/// The most characters shown of what the sender wrote.
const QUOTED_MAX: usize = 80;

/// Where leaving a newsletter is. The derived `Debug` is safe to log: the
/// offer and the link redact themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnsubscribeStep {
    /// The user's mail server is asked how.
    Asking,
    /// The question.
    Offered(UnsubscribeOffer),
    /// The request is on its way; the question waits.
    Sending(UnsubscribeOffer),
    /// The sender took the request.
    Accepted,
    /// The sender refused it, or (`unanswered`) said nothing.
    Failed {
        /// Where it went; it opens as a page too.
        link: UnsubscribeLink,
        /// Nobody answered: it may have arrived.
        unanswered: bool,
    },
}

/// The dialog's words. No `Debug`: it holds the chat's title, a subject and
/// the address.
#[derive(Clone, PartialEq, Eq)]
pub struct UnsubscribeView {
    /// The title.
    pub title: String,
    /// What happens on `confirm`; the host stands here.
    pub text: String,
    /// Where the host comes from. A line of its own under `text`: the
    /// subject in it is the sender's and must not pass for Pulse's words.
    pub source: Option<String>,
    /// What the sender learns.
    pub warning: Option<&'static str>,
    /// The button that goes on; `None` while there is nothing to agree to.
    pub confirm: Option<&'static str>,
    /// The page `confirm` opens in the browser.
    pub page: Option<String>,
    /// The button that closes the dialog.
    pub cancel: &'static str,
    /// The request runs.
    pub busy: bool,
}

/// The dialog at `step`, for the chat called `chat`.
#[must_use]
pub fn unsubscribe_view(
    chat: &str,
    step: &UnsubscribeStep,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> UnsubscribeView {
    let plain = UnsubscribeView {
        title: (s.unsubscribe_from)(&quoted(chat)),
        text: String::new(),
        source: None,
        warning: None,
        confirm: None,
        page: None,
        cancel: s.cancel,
        busy: false,
    };
    match step {
        UnsubscribeStep::Asking => UnsubscribeView {
            title: s.unsubscribe.to_owned(),
            text: s.unsubscribe_asking.to_owned(),
            ..plain
        },
        UnsubscribeStep::Offered(offer) => question(offer, plain, now, tz, s),
        UnsubscribeStep::Sending(offer) => UnsubscribeView {
            busy: true,
            ..question(offer, plain, now, tz, s)
        },
        UnsubscribeStep::Accepted => UnsubscribeView {
            title: s.unsubscribe_accepted_title.to_owned(),
            text: s.unsubscribe_accepted_text.to_owned(),
            confirm: Some(s.delete_chat),
            cancel: s.done,
            ..plain
        },
        UnsubscribeStep::Failed { link, unanswered } => {
            let text = if *unanswered {
                s.unsubscribe_unanswered
            } else {
                s.unsubscribe_refused
            };
            UnsubscribeView {
                title: s.unsubscribe_failed_title.to_owned(),
                text: text(&link.host),
                confirm: Some(s.open_page),
                page: Some(link.url.clone()),
                ..plain
            }
        }
    }
}

/// The question for what the newsletter offers.
fn question(
    offer: &UnsubscribeOffer,
    plain: UnsubscribeView,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> UnsubscribeView {
    let asked = UnsubscribeView {
        warning: Some(s.unsubscribe_warning),
        ..plain
    };
    match &offer.way {
        UnsubscribeWay::OneClick(link) => {
            let subject = quoted(offer.subject.as_deref().unwrap_or_default());
            let subject = if subject.is_empty() {
                s.no_subject
            } else {
                &subject
            };
            let day = date(offer.date, now, tz, s);
            UnsubscribeView {
                text: (s.unsubscribe_one_click)(&link.host),
                source: Some((s.unsubscribe_source)(subject, &day)),
                confirm: Some(s.unsubscribe),
                ..asked
            }
        }
        UnsubscribeWay::Page(link) => UnsubscribeView {
            text: (s.unsubscribe_on_page)(&link.host),
            confirm: Some(s.open_page),
            page: Some(link.url.clone()),
            ..asked
        },
        UnsubscribeWay::NotOffered => UnsubscribeView {
            text: s.unsubscribe_not_offered.to_owned(),
            confirm: Some(s.show_original),
            ..asked
        },
    }
}

/// What the sender wrote, cut short and without the characters that are
/// not shown: it must neither turn the host around nor push it away.
fn quoted(text: &str) -> String {
    let shown = without_hidden(text);
    let shown = shown.trim();
    match shown.char_indices().nth(QUOTED_MAX) {
        Some((end, _)) => format!("{}…", shown[..end].trim_end()),
        None => shown.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::MessageId;

    use super::*;
    use crate::i18n::{EN, RU};

    /// 20 December 2026, noon UTC.
    const SENT: Timestamp = Timestamp::from_millis(1_797_768_000_000);

    fn link() -> UnsubscribeLink {
        UnsubscribeLink {
            url: "https://news.shop.example/u?code=17".into(),
            host: "news.shop.example".into(),
        }
    }

    fn view(way: UnsubscribeWay, subject: Option<&str>, s: &Strings) -> UnsubscribeView {
        let step = UnsubscribeStep::Offered(UnsubscribeOffer {
            message: MessageId::new(),
            subject: subject.map(str::to_owned),
            date: SENT,
            way,
        });
        unsubscribe_view("Shop", &step, SENT, &TimeZone::UTC, s)
    }

    #[test]
    fn the_question_names_the_chat_the_message_and_the_host() {
        let shown = view(UnsubscribeWay::OneClick(link()), Some("Скидки"), &RU);
        assert_eq!(shown.title, "Отписаться от «Shop»?");
        assert_eq!(shown.text, "Запрос уйдёт на news.shop.example.");
        let source = "Адрес взят из письма от 20 дек. «Скидки».";
        assert_eq!(shown.source.as_deref(), Some(source));
        assert_eq!(shown.confirm, Some(RU.unsubscribe));
        assert_eq!(shown.warning, Some(RU.unsubscribe_warning));
        assert_eq!(shown.page, None, "nothing opens in the browser");
        let blank = view(UnsubscribeWay::OneClick(link()), Some(" "), &EN);
        assert!(blank.source.unwrap().contains(EN.no_subject));
    }

    /// The sender chose the subject and the chat's title: they can neither
    /// turn the host around nor push it out of the window.
    #[test]
    fn the_senders_words_cannot_hide_the_host() {
        let subject = format!("\u{202E}Sale {}", "x".repeat(5_000));
        let shown = view(UnsubscribeWay::OneClick(link()), Some(&subject), &EN);
        assert_eq!(shown.text, (EN.unsubscribe_one_click)("news.shop.example"));
        let source = shown.source.unwrap();
        assert!(source.contains("Sale xxx") && source.contains("x…”"));
        assert!(!source.contains('\u{202E}'));
        assert!(source.chars().count() < 2 * QUOTED_MAX, "{source}");
        assert!(quoted(&"й".repeat(5_000)).chars().count() <= QUOTED_MAX + 1);
    }

    #[test]
    fn a_page_opens_in_the_browser() {
        let shown = view(UnsubscribeWay::Page(link()), None, &EN);
        assert!(shown.text.contains("news.shop.example"), "{}", shown.text);
        assert_eq!(shown.confirm, Some(EN.open_page));
        assert_eq!(shown.page, Some(link().url));
    }

    #[test]
    fn without_an_offer_the_original_may_help() {
        let shown = view(UnsubscribeWay::NotOffered, None, &EN);
        assert_eq!(shown.text, EN.unsubscribe_not_offered);
        assert_eq!(shown.confirm, Some(EN.show_original));
        assert_eq!(shown.page, None);
    }

    /// What nobody answered may have worked: the two must read differently.
    #[test]
    fn a_failure_says_which_and_offers_the_page() {
        let failed = |unanswered| {
            let link = link();
            let step = UnsubscribeStep::Failed { link, unanswered };
            unsubscribe_view("Shop", &step, SENT, &TimeZone::UTC, &EN)
        };
        assert_ne!(failed(true).text, failed(false).text);
        for view in [failed(true), failed(false)] {
            assert!(view.text.contains("news.shop.example"), "{}", view.text);
            assert_eq!(view.page, Some(link().url));
        }
    }
}
