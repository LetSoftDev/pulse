//! The user's templates over `FakeCore`: into a message, and in Settings.

use dioxus::prelude::*;
use pulse_core::TemplateId;
use pulse_core::facade::Pulse;
use pulse_core::model::Template;
use pulse_core::testing::FakeCore;

use super::composer::Owner;
use super::env::MenuCommand;
use super::harness::Harness;
use super::state::{AppState, Pane};
use super::tests::{open_with_composer, two_chats, type_text};
use super::{chats, menu_commands, templates};
use crate::i18n::EN;

async fn stored(fake: &FakeCore) -> Vec<Template> {
    let templates = fake.core.templates().await;
    templates.unwrap_or_else(|error| panic!("{error:?}"))
}

/// A template of that name; Anna's chat is open.
async fn with_template(fake: &FakeCore) -> (Harness, Owner, Template) {
    let template = Template {
        id: TemplateId::new(),
        name: "Thanks".into(),
        text: "Thank you!\nSee you".into(),
    };
    let saved = fake.core.save_template(template.clone()).await;
    saved.unwrap_or_else(|error| panic!("{error:?}"));
    let (owner, _) = two_chats(fake).await;
    let mut app = Harness::running(fake, true);
    open_with_composer(&mut app, owner.0).await;
    (app, owner, template)
}

fn search(state: AppState, text: &str) {
    let mut open = state.picking_template;
    if let Some(pick) = open.write().as_mut() {
        pick.search(text.into());
    }
}

fn fill(state: AppState, name: &str, text: &str) {
    let mut editing = state.editing_template;
    if let Some(form) = editing.write().as_mut() {
        form.name(name.into());
        form.text(text.into());
    }
}

fn written(app: &Harness) -> String {
    app.act(|state| state.composer.peek().text.clone())
}

async fn opened(app: &mut Harness) {
    app.until("the list", |html| {
        html.contains(EN.template_search) && html.contains("Thank you!")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_template_goes_into_the_message_and_is_not_sent() {
    let fake = FakeCore::new().await;
    let (mut app, owner, template) = with_template(&fake).await;
    let env = app.env();
    let all = Some(Ok(vec![template.clone()]));
    assert!(app.act(|state| templates::slash(&env, owner, state, &all)));
    opened(&mut app).await;
    assert!(app.act(menu_commands::asks_something), "keys must wait");
    let focus = app.act(|state| *state.composer_focus.peek());
    app.act(|state| templates::choose(&env, owner, state, &template, &EN));
    app.until("the message alone", |html| {
        !html.contains(EN.template_search)
    })
    .await;
    assert_eq!(written(&app), "Thank you!\nSee you");
    assert_eq!(app.act(|state| *state.composer_focus.peek()), focus + 1);
    let page = fake.core.conversation_page(owner.0, None, 9).await;
    let page = page.unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(page.len(), 1, "only Anna's");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slash_without_a_template_stays_in_the_message() {
    let fake = FakeCore::new().await;
    let (mut app, owner, template) = with_template(&fake).await;
    let env = app.env();
    let all = Some(Ok(vec![template]));
    let slash = |app: &Harness| app.act(|state| templates::slash(&env, owner, state, &all));
    assert!(slash(&app));
    app.act(|state| {
        // The focus was not in the search yet.
        templates::typed_beside(state, "u");
        search(state, "sr/bin");
    });
    type_text(&app, owner, "u");
    app.until("no template", |html| html.contains(EN.search_no_results))
        .await;
    app.act(|state| templates::cancel(&env, owner, state, &EN));
    assert_eq!(written(&app), "/usr/bin");
    assert!(!slash(&app), "only in an empty message");
}

/// What comes into the message under the open list stays there.
#[tokio::test(flavor = "multi_thread")]
async fn a_text_that_comes_under_the_list_is_kept() {
    let fake = FakeCore::new().await;
    let (app, owner, template) = with_template(&fake).await;
    let env = app.env();
    let all = Some(Ok(vec![template.clone()]));
    app.act(|state| templates::slash(&env, owner, state, &all));
    app.act(|state| search(state, "th"));
    type_text(&app, owner, "A reply not sent");
    app.act(|state| templates::cancel(&env, owner, state, &EN));
    assert_eq!(written(&app), "A reply not sent\n/th");
}

/// While a message is being sent nothing goes into it: the list does not
/// open, and one that is open says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_being_sent_takes_no_template() {
    let fake = FakeCore::new().await;
    let (mut app, owner, template) = with_template(&fake).await;
    let env = app.env();
    let all = Some(Ok(vec![template.clone()]));
    let slash = |app: &Harness| app.act(|state| templates::slash(&env, owner, state, &all));
    let sending = |app: &Harness, on| {
        app.act(|state| {
            let mut composer = state.composer;
            composer.write().sending = on;
        });
    };
    sending(&app, true);
    assert!(!slash(&app));
    sending(&app, false);
    assert!(slash(&app));
    sending(&app, true);
    app.act(|state| templates::choose(&env, owner, state, &template, &EN));
    app.until("why not", |html| html.contains(EN.template_not_inserted))
        .await;
    assert_eq!(written(&app), "");
}

/// Without a template the menu bar says where to add them, over a slash too.
#[tokio::test(flavor = "multi_thread")]
async fn without_templates_the_menu_says_so_and_a_slash_is_typed() {
    let fake = FakeCore::new().await;
    let (owner, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, owner.0).await;
    let env = app.env();
    let slash = app.act(|state| templates::slash(&env, owner, state, &Some(Ok(Vec::new()))));
    assert!(!slash);
    assert!(
        env.platform
            .menu_commands
            .send(MenuCommand::InsertTemplate)
            .is_ok()
    );
    app.until("the hint in a dialog", |html| {
        html.contains(EN.templates_none) && html.contains(r#"role="alertdialog""#)
    })
    .await;
}

/// From the menu bar it goes after what is written; another chat closes it.
#[tokio::test(flavor = "multi_thread")]
async fn the_menu_bar_opens_the_list_in_a_chat_only() {
    let fake = FakeCore::new().await;
    let (mut app, owner, template) = with_template(&fake).await;
    let env = app.env();
    let choose = |app: &Harness| {
        let commands = app.env().platform.menu_commands;
        assert!(commands.send(MenuCommand::InsertTemplate).is_ok());
    };
    type_text(&app, owner, "Hi Anna");
    choose(&app);
    opened(&mut app).await;
    app.act(|state| templates::choose(&env, owner, state, &template, &EN));
    assert_eq!(written(&app), "Hi Anna\nThank you!\nSee you");

    choose(&app);
    opened(&mut app).await;
    app.act(|state| chats::open(state, owner.0));
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.until_state("the list closed", |state: AppState| {
        state.picking_template.peek().is_none()
    })
    .await;
    choose(&app);
    app.until("Settings", |html| html.contains(EN.templates_note))
        .await;
    assert!(!app.act(menu_commands::asks_something), "nowhere to insert");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_template_is_made_changed_and_deleted_in_settings() {
    let fake = FakeCore::new().await;
    two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    let core = fake.core.clone();
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.until("the group", |html| html.contains(EN.templates_note))
        .await;
    app.act(|state| templates::edit(state, None));
    app.until("the form", |html| html.contains(r#"id="template-text""#))
        .await;
    assert!(app.act(menu_commands::asks_something), "keys must wait");
    let save = |app: &Harness| {
        let core = core.clone();
        app.act(|state| templates::save(core, state, &EN));
    };

    app.act(|state| fill(state, &"n".repeat(500), "Thank you!"));
    save(&app);
    app.until("why not", |html| html.contains(EN.template_too_long))
        .await;
    assert!(stored(&fake).await.is_empty());

    app.act(|state| fill(state, "Thanks", "Thank you!"));
    save(&app);
    app.until("the row", |html| {
        html.contains("Edit Thanks") && !html.contains(r#"id="template-text""#)
    })
    .await;
    let first = stored(&fake).await.remove(0);

    app.act(|state| templates::edit(state, Some(&first)));
    app.act(|state| fill(state, "Many thanks", "Thank you!"));
    save(&app);
    app.until("the new name", |html| html.contains("Edit Many thanks"))
        .await;
    let changed = stored(&fake).await;
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].id, first.id);

    app.act(|state| {
        templates::edit(state, changed.first());
        let mut editing = state.editing_template;
        if let Some(form) = editing.write().as_mut() {
            form.deleting = true;
        }
    });
    app.until("the question", |html| html.contains("Delete Many thanks?"))
        .await;
    app.act(|state| templates::delete(core.clone(), state, &EN));
    app.until("no row", |html| !html.contains("Many thanks"))
        .await;
    assert!(stored(&fake).await.is_empty());
}

/// A save that takes long ends after the user left the form: the one open by
/// then keeps its text, and an error is still told.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_save_leaves_the_next_form_alone() {
    let fake = FakeCore::new().await;
    let (mut app, _, _) = with_template(&fake).await;
    let core = fake.core.clone();
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.until("the group", |html| html.contains(EN.templates_note))
        .await;
    let save_and_go_on = |app: &Harness, name: &str| {
        app.act(|state| {
            templates::edit(state, None);
            fill(state, name, "Thank you!");
            templates::save(core.clone(), state, &EN);
            templates::edit(state, None);
            fill(state, "Next", "Not saved yet");
        });
    };
    save_and_go_on(&app, "First");
    app.until("the first one", |html| html.contains("Edit First"))
        .await;
    save_and_go_on(&app, &"n".repeat(500));
    app.until("the error, not in the form", |html| {
        html.contains(EN.template_too_long)
    })
    .await;
    let next = app.act(|state| state.editing_template.peek().clone());
    let next = next.unwrap_or_default();
    assert_eq!((&*next.name, &*next.text), ("Next", "Not saved yet"));
    assert!(next.error.is_none() && !next.busy);
}
