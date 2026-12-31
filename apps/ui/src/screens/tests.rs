//! The screens rendered to HTML.

use dioxus::dioxus_core::Mutations;
use dioxus::prelude::*;
use pulse_core::model::Theme;

use super::*;
use crate::components::menu_tests::click_new;
use crate::i18n::{EN, Language};
use crate::preview::dom;
use crate::preview::gallery::SCREENS;
use crate::test_events;
use crate::view::original::{PicturesNote, RemoteNote};

fn render(body: fn() -> Element) -> String {
    dioxus_ssr::render(&dom(Language::English, Theme::Light, body))
}

pub(super) fn gallery(name: &str) -> String {
    let (_, body) = SCREENS
        .iter()
        .find(|(screen, _)| *screen == name)
        .unwrap_or_else(|| panic!("no screen {name}"));
    render(*body)
}

#[test]
fn start_errors_explain_each_problem() {
    let screens: [fn() -> Element; 7] = [
        || rsx! { StartErrorScreen { problem: StartProblem::AlreadyRunning, onquit: |()| {} } },
        || rsx! { StartErrorScreen { problem: StartProblem::KeychainUnavailable, onquit: |()| {} } },
        || rsx! { StartErrorScreen { problem: StartProblem::MasterKeyMissing, onquit: |()| {} } },
        || rsx! { StartErrorScreen { problem: StartProblem::MasterKeyDamaged, onquit: |()| {} } },
        || rsx! { StartErrorScreen { problem: StartProblem::WrongKey, onquit: |()| {} } },
        || rsx! { StartErrorScreen { problem: StartProblem::DatabaseLost, onquit: |()| {} } },
        || rsx! { StartErrorScreen { problem: StartProblem::Other, onquit: |()| {} } },
    ];
    let titles = [
        EN.start_already_running_title,
        EN.start_keychain_title,
        EN.start_key_missing_title,
        EN.start_key_damaged_title,
        EN.start_wrong_key_title,
        EN.start_lost_title,
        EN.start_other_title,
    ];
    assert_eq!(screens.len(), titles.len());
    for (screen, title) in screens.into_iter().zip(titles) {
        let html = render(screen);
        assert!(html.contains(title), "{title}: {html}");
        assert!(html.contains(">Quit<"), "{html}");
    }
}

#[test]
fn welcome_offers_connect_and_data_info() {
    let closed = gallery("welcome");
    assert!(closed.contains("Connect email"), "{closed}");
    assert!(closed.contains("How your data is stored"), "{closed}");
    assert!(!closed.contains(EN.data_info_text), "{closed}");
    assert!(closed.contains(r#"aria-expanded="false""#), "{closed}");
    let open = gallery("welcome-data");
    assert!(open.contains("There is no Pulse server"));
    assert!(open.contains(r#"aria-expanded="true""#), "{open}");
}

#[test]
fn add_account_shows_field_errors() {
    let html = gallery("add-account-servers");
    assert!(html.contains(EN.error_port), "{html}");
    assert!(html.contains(r#"id="imap-port-error""#), "{html}");
    assert!(html.contains("imap.studio.example"), "{html}");
    assert!(
        html.contains(r#"class="form-error" role="alert""#),
        "the network error is announced: {html}"
    );
}

/// Servers of another company show with a word about whose they are.
#[test]
fn found_servers_of_another_company_are_shown_to_check() {
    let html = gallery("add-account-check");
    assert!(html.contains(EN.check_servers), "{html}");
    assert!(html.contains(r#"value="imap.hosting.example""#), "{html}");
    assert!(!gallery("add-account-form").contains(EN.check_servers));
}

#[test]
fn a_refused_password_is_marked_at_the_field() {
    let html = gallery("add-account-refused");
    assert!(html.contains(r#"id="password-error""#), "{html}");
    assert!(html.contains(EN.error_password_refused), "{html}");
}

/// Closed, the server settings name the servers *Connect* will use.
#[test]
fn the_password_form_names_its_servers() {
    let html = gallery("add-account-form");
    assert!(
        html.contains("imap.studio.example, smtp.studio.example"),
        "{html}"
    );
    assert!(html.contains(r#"aria-expanded="false""#), "{html}");
    assert!(!html.contains(r#"id="imap-host""#), "{html}");
}

#[test]
fn the_provider_step_offers_three_providers() {
    let html = gallery("add-account");
    for provider in ["Gmail", "Outlook", "Other mail"] {
        assert!(html.contains(provider), "{provider}: {html}");
    }
    assert!(html.contains(EN.provider_gmail_hint), "{html}");
    assert!(html.contains(EN.browser_note), "{html}");
}

/// Such a build must not promise a browser sign-in it cannot do.
#[test]
fn without_browser_sign_in_only_password_providers_are_offered() {
    let html = gallery("add-account-no-browser");
    assert!(html.contains(EN.provider_app_password_hint), "{html}");
    assert!(html.contains(EN.password_note), "{html}");
    assert!(!html.contains(EN.provider_gmail_hint), "{html}");
    // Microsoft takes no app passwords, so Outlook cannot be chosen.
    assert!(html.contains(EN.provider_unavailable_hint), "{html}");
    assert_eq!(html.matches("disabled").count(), 1, "{html}");
}

#[test]
fn oauth_step_offers_a_password_instead() {
    let html = gallery("add-account-oauth");
    assert!(html.contains("Continue in browser"), "{html}");
    assert!(html.contains("Use a password instead"), "{html}");
}

#[test]
fn waiting_for_the_browser_can_be_repeated_or_cancelled() {
    let html = gallery("add-account-waiting");
    for text in [EN.finish_in_browser, EN.open_browser_again, EN.cancel] {
        assert!(html.contains(text), "{text}: {html}");
    }
    assert!(!html.contains("<form"), "{html}");
}

#[test]
fn chat_list_shows_rows_banners_and_categories() {
    let html = gallery("chats");
    assert!(
        html.contains(">Anna<") && html.contains(">Irena<"),
        "{html}"
    );
    assert!(html.contains("me@pulse.example: sign in again"), "{html}");
    assert!(html.contains(r#"role="radiogroup""#), "{html}");
    assert!(html.contains("Not sent"), "{html}");
    assert!(html.contains("Choose a chat"), "{html}");
    assert!(html.contains(r#"aria-current="page""#), "{html}");
}

#[test]
fn an_empty_chat_list_says_so() {
    let html = render(|| {
        rsx! {
            ChatListPanel {
                rows: Vec::new(),
                selected: None,
                category: pulse_core::model::Category::Chat,
                search: "",
                searching: false,
                tab: Tab::Chats,
                banners: rsx! {},
                oncategory: |_| {},
                onsearch: |_| {},
                onopen: |_| {},
                onmenu: |_| {},
                onarchive: |_| {},
                ontab: |_| {},
                onnew_chat: |()| {},
            }
        }
    });
    assert!(html.contains("No chats yet"), "{html}");
    assert!(
        html.contains(EN.show_archive),
        "the archive is under the list: {html}"
    );
    let searching = render(|| {
        rsx! {
            ChatListPanel {
                rows: Vec::new(),
                selected: None,
                category: pulse_core::model::Category::Chat,
                search: "zzz",
                searching: true,
                tab: Tab::Chats,
                banners: rsx! {},
                oncategory: |_| {},
                onsearch: |_| {},
                onopen: |_| {},
                onmenu: |_| {},
                onarchive: |_| {},
                ontab: |_| {},
                onnew_chat: |()| {},
            }
        }
    });
    assert!(searching.contains("Nothing found"), "{searching}");
    assert!(
        !searching.contains("radiogroup"),
        "no categories while searching"
    );
    assert!(!searching.contains(EN.show_archive), "{searching}");
}

#[test]
fn the_archive_list_leads_back_to_the_chats() {
    let html = gallery("chats-archive");
    assert!(html.contains(EN.back_to_chats), "{html}");
    assert!(!html.contains(EN.show_archive), "{html}");
}

#[test]
fn the_conversation_header_has_the_chat_menu() {
    let closed = gallery("conversation");
    assert!(closed.contains(r#"aria-label="Chat actions""#), "{closed}");
    assert!(!closed.contains(EN.sort_automatically), "{closed}");
    let open = gallery("conversation-menu");
    for text in [EN.archive, EN.move_to_other, EN.sort_automatically] {
        assert!(open.contains(text), "{text}: {open}");
    }
}

#[test]
fn the_search_inside_a_chat_lists_hits_and_marks_the_chosen_one() {
    let closed = gallery("conversation");
    assert!(
        closed.contains(r#"aria-label="Search in chat""#),
        "{closed}"
    );
    assert!(!closed.contains("chat-search-hits"), "{closed}");
    assert!(!closed.contains("data-highlight"), "{closed}");
    let open = gallery("conversation-search");
    assert!(open.contains(r#"role="search""#), "{open}");
    assert!(open.contains(r#"aria-label="Close search""#), "{open}");
    let hits = open.split("chat-search-hits").nth(1).unwrap_or_default();
    assert_eq!(hits.matches("chat-search-hit\"").count(), 2, "{open}");
    assert_eq!(
        open.matches(r#"data-highlight="true""#).count(),
        1,
        "{open}"
    );
}

#[test]
fn forwarded_messages_show_as_cards_in_both_directions() {
    let html = gallery("conversation-forwarded");
    assert!(
        html.contains(r#"aria-label="Forwarded from Karol Example""#),
        "{html}"
    );
    assert!(html.contains(r#"class="forward on-accent""#), "{html}");
    assert!(html.contains(">Julia<"), "{html}");
    assert!(!html.contains("Forwarded message"), "{html}");
    assert!(!html.contains("Begin forwarded"), "{html}");
}

#[test]
fn deleting_a_message_asks_first() {
    let html = gallery("conversation-delete");
    assert!(html.contains(r#"role="alertdialog""#), "{html}");
    assert!(html.contains(EN.delete_message_text), "{html}");
}

#[test]
fn conversation_renders_days_new_marker_and_problems() {
    let html = gallery("conversation");
    for text in [
        ">Yesterday<",
        ">Today<",
        r#"class="new-marker""#,
        "Not sent",
        "Try again",
        "Status unknown",
        "14:31, sent",
        "Contract.pdf",
        "Reply to Anna",
        "Show earlier messages",
        "Saved to Downloads as Contract.pdf",
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
    let new_at = html.find("new-marker").unwrap_or(0);
    let owner_at = html.find("The owner is free").unwrap_or(0);
    assert!(new_at < owner_at, "New precedes the unread message");
    assert!(
        html.contains(r#"aria-label="Subject: The flat on Linden Street""#),
        "{html}"
    );
}

#[test]
fn settings_shows_accounts_and_choices() {
    let html = gallery("settings");
    assert!(html.contains("work@company.example"), "{html}");
    assert!(html.contains("Needs sign-in"), "{html}");
    assert!(html.contains("Русский"), "{html}");
    assert_eq!(
        html.matches(r#"aria-checked="true""#).count(),
        6,
        "category, mode, both themes, accent and language"
    );
}

#[test]
fn settings_shows_notification_and_storage_choices() {
    let html = gallery("settings");
    for text in [
        EN.notifications,
        EN.notify_content,
        EN.open_at_login,
        EN.open_at_login_about,
        EN.show_contacts,
        EN.show_contacts_about,
        EN.undo_send,
        EN.undo_send_about,
        EN.notify_sender_only,
        EN.notify_chats_about,
        EN.notify_other_about,
        EN.notify_newsletters_about,
        EN.category_newsletters,
        EN.storage,
        EN.cache_limit,
        EN.cache_note,
        "10 GB",
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
    assert_eq!(html.matches(r#"role="switch""#).count(), 6, "{html}");
    let selected: Vec<_> = html
        .split("<option")
        .skip(1)
        .filter(|option| option.contains("selected"))
        .collect();
    assert_eq!(selected.len(), 3, "lock, content and cache: {html}");
    assert!(
        selected.iter().any(|option| option.contains("2 GB")),
        "{html}"
    );
}

#[test]
fn settings_shows_removal_progress_and_the_question() {
    let html = gallery("settings-remove");
    assert!(html.contains("Removing… 120 of 500"), "{html}");
    assert!(
        html.contains(r#"aria-label="Options for me@pulse.example""#),
        "{html}"
    );
    assert!(html.contains(r#"role="alertdialog""#), "{html}");
    assert!(html.contains("Remove work@company.example?"), "{html}");
    assert!(
        html.contains("2 messages may or may not have gone out"),
        "{html}"
    );
}

#[test]
fn settings_offers_export_and_explains_import() {
    let html = gallery("settings");
    for text in [EN.your_data, EN.export_open, EN.import_about] {
        assert!(html.contains(text), "{text}: {html}");
    }
    assert!(html.contains(r#"aria-controls="export-form""#), "{html}");
    assert!(!html.contains(r#"id="export-form""#), "closed: {html}");
    assert!(!html.contains(r#"type="file""#), "no import here (U27)");
}

#[test]
fn the_export_form_asks_for_a_new_passphrase_twice() {
    let html = gallery("settings-export");
    assert_eq!(
        html.matches(r#"autocomplete="new-password""#).count(),
        2,
        "{html}"
    );
    for text in [
        EN.export_note,
        EN.passphrase_hint,
        EN.passphrases_differ,
        EN.export_submit,
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
    assert!(
        html.contains(r#"aria-describedby="export-again-error""#),
        "the problem is the second field's: {html}"
    );
    assert!(html.contains(r#"aria-expanded="true""#), "{html}");
}

#[test]
fn welcome_offers_import_from_a_backup() {
    let closed = gallery("welcome");
    assert!(closed.contains(EN.import_open), "{closed}");
    assert!(!closed.contains(r#"type="file""#), "{closed}");
    let html = gallery("welcome-import");
    for text in [
        r#"type="file""#,
        r#"accept=".pulse""#,
        r#"for="import-file""#,
        r#"autocomplete="current-password""#,
        r#"role="alert""#,
        EN.import_file,
        EN.import_submit,
        EN.export_error_wrong_passphrase,
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
}

/// The original's pane over a document with `remote` images left out.
fn original(remote: u32) -> String {
    let body: fn() -> Element = match remote {
        0 => || {
            rsx! {
                OriginalPane {
                    document: Some("<!doctype html><p>Hi &amp; bye</p>".to_owned()),
                    note: None,
                    remote: None,
                    pictures: None,
                    notice: None,
                    onback: |()| {},
                    onload_images: |()| {},
                    onremember: |_| {},
                    onload_pictures: |()| {},
                    onprint: |()| {}, onsave: |()| {},
                }
            }
        },
        _ => || {
            rsx! {
                OriginalPane {
                    document: Some("<p>Hi</p>".to_owned()),
                    note: None,
                    remote: Some(RemoteNote::Blocked { count: 2, trackers: 0, sender: Some("news@shop.example".into()) }),
                    pictures: None,
                    notice: None,
                    onback: |()| {},
                    onload_images: |()| {},
                    onremember: |_| {},
                    onload_pictures: |()| {},
                    onprint: |()| {}, onsave: |()| {},
                }
            }
        },
    };
    render(body)
}

#[test]
fn the_original_is_in_a_sandboxed_frame() {
    let html = original(0);
    let frame = html
        .split("<iframe")
        .nth(1)
        .and_then(|rest| rest.split('>').next())
        .unwrap_or_else(|| panic!("no frame: {html}"));
    // `sandbox` with an empty value: every restriction on (no scripts,
    // a unique origin, no forms, no top navigation).
    assert!(frame.contains(r#"sandbox="""#), "{frame}");
    assert!(!frame.contains("allow-"), "{frame}");
    assert!(frame.contains(r#"title="Original message""#), "{frame}");
    assert!(frame.contains(r#"class="original-frame""#), "{frame}");
    // The document is an attribute value: escaped, never markup.
    assert!(
        frame.contains("srcdoc=\"&#60;!doctype html&#62;&#60;p&#62;Hi &#38;amp; bye"),
        "{frame}"
    );
    assert!(
        html.contains(EN.back) && html.contains(EN.save_original),
        "{html}"
    );
}

#[test]
fn remote_image_note_shows_the_count() {
    let none = original(0);
    assert!(!none.contains(EN.load_remote_images), "{none}");
    assert!(!none.contains("remote image"), "{none}");
    let two = original(2);
    assert!(two.contains("2 remote images aren’t shown."), "{two}");
    assert!(two.contains(EN.load_remote_images), "{two}");
}

#[test]
fn an_original_that_cannot_be_shown_says_why() {
    let html = render(|| {
        rsx! {
            OriginalPane {
                document: None,
                note: Some(EN.original_too_complex.to_owned()),
                remote: None,
                pictures: None,
                notice: None,
                onback: |()| {},
                onload_images: |()| {},
                onremember: |_| {},
                onload_pictures: |()| {},
                onprint: |()| {}, onsave: |()| {},
            }
        }
    });
    assert!(html.contains(EN.original_too_complex), "{html}");
    assert!(html.contains(EN.save_original), "{html}");
    assert!(!html.contains("<iframe"), "{html}");
}

#[test]
fn the_gallery_shows_html_and_text_originals() {
    let html = gallery("conversation-original");
    assert!(
        html.contains("12 remote images aren’t shown, 3 of them trackers."),
        "{html}"
    );
    assert!(html.contains("Saturday at 9"), "{html}");
    let text = gallery("conversation-original-text");
    assert!(text.contains("&#60;pre style="), "{text}");
    assert!(!text.contains(EN.load_remote_images), "{text}");
}

#[test]
fn new_chat_has_field_hint_people_and_start() {
    let html = gallery("new-chat");
    for text in [
        EN.new_chat,
        EN.new_chat_field,
        EN.new_chat_hint,
        EN.people,
        EN.start_chat,
        EN.cancel,
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
    assert!(html.contains(r#"value="lena@studio.example""#), "{html}");
    assert!(html.contains("daniel@workshop.example"), "{html}");
    assert!(
        !html.contains(EN.from_address),
        "one account: no choice: {html}"
    );
    assert!(
        !html.contains(r#"type="submit" class="btn-primary" disabled"#),
        "an address is typed: {html}"
    );
    let several = gallery("new-chat-accounts");
    assert!(several.contains(EN.from_address), "{several}");
    assert!(several.contains("work@company.example"), "{several}");
    let people = gallery("people");
    assert!(people.contains("marek@zielinski.example"), "{people}");
    assert!(
        people.contains(r#"aria-current="page""#) && people.contains(EN.people),
        "{people}"
    );
    assert!(
        html.contains(&format!(r#"aria-label="{}""#, EN.new_chat)),
        "the header's New chat button: {html}"
    );
}

/// People by letter with the chosen one's card; services have no button.
#[test]
fn people_has_letters_services_and_a_card() {
    let html = gallery("people");
    for text in [
        EN.search_people,
        EN.services,
        EN.services_note,
        EN.write_to_person,
        EN.copy_address,
        EN.files,
        "Contract.pdf",
        "Messages since 11 Mar",
        "orders@shop.example",
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
    let rows = html.matches(r#"class="person-row""#).count();
    let letters = html.matches("people-letter").count();
    assert_eq!((rows, letters), (5, 4), "Marek and Mira share M: {html}");
    let current = r#"class="person-row" aria-current="true""#;
    assert_eq!(html.matches(current).count(), 1, "{html}");
    assert!(!html.contains("data-chosen"), "{html}");
    assert!(gallery("people-card").contains(r#"data-chosen="true""#));
}

#[test]
fn the_button_over_an_original_prints_it() {
    test_events::install();
    let mut dom = VirtualDom::new(|| {
        use_context_provider(|| Signal::new(Language::English));
        let mut said = use_signal(String::new);
        rsx! {
            OriginalPane {
                document: Some("<p>Hi</p>".to_owned()),
                note: None,
                remote: None,
                pictures: None,
                notice: Some(said()),
                onback: |()| {},
                onload_images: |()| {},
                onremember: |_| {},
                onload_pictures: |()| {},
                onprint: move |()| said.set("asked to print".into()),
                onsave: |()| {},
            }
        }
    });
    let mut page = Mutations::default();
    dom.rebuild(&mut page);
    click_new(&dom, &page);
    dom.render_immediate(&mut Mutations::default());
    let html = dioxus_ssr::render(&dom);
    assert!(html.contains("asked to print"), "{html}");
}

/// *Try again* only when the pictures inside the message did not load.
#[test]
fn the_line_about_pictures_offers_a_retry_after_a_failure() {
    let html = render(|| {
        let pictures = PicturesNote {
            text: EN.pictures_failed.to_owned(),
            retry: true,
        };
        rsx! {
            OriginalPane {
                document: Some("<p>Hi</p>".to_owned()),
                note: None,
                remote: None,
                pictures,
                notice: None,
                onback: |()| {},
                onload_images: |()| {},
                onremember: |_| {},
                onload_pictures: |()| {},
                onprint: |()| {}, onsave: |()| {},
            }
        }
    });
    assert!(html.contains(EN.pictures_failed), "{html}");
    assert!(html.contains(EN.try_again), "{html}");
    assert!(html.contains("<iframe"), "{html}");
}

#[test]
fn the_composer_shows_the_sender_and_the_signature() {
    let html = gallery("conversation-sender");
    for text in ["nina@studio.example", "Studio North", EN.send_unsigned] {
        assert!(html.contains(text), "{text}: {html}");
    }
    let plain = gallery("conversation");
    assert!(!plain.contains("composer-sender"), "{plain}");
    assert!(!plain.contains(EN.send_unsigned), "{plain}");
}

#[test]
fn a_connected_account_has_other_addresses_and_a_signature() {
    let html = gallery("settings-account");
    let remove = (EN.remove_address)("nina@studio.example");
    for text in [
        EN.field_other_addresses,
        EN.field_other_addresses_hint,
        EN.field_signature_hint,
        "Studio North",
        &remove,
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
}
