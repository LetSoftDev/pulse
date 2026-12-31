//! The *Files* tab over the facade: the files of every chat, a hundred at
//! a time, read again as the choice above them or the chats change.

use dioxus::prelude::*;
use pulse_core::views::FileQuery;

use super::env::AppEnv;
use super::files;
use super::search;
use super::state::AppState;
use crate::context::use_strings;
use crate::i18n::error_text;
use crate::screens::FilesPane;
use crate::view::file_list::{KINDS, file_months};

/// How many files are listed at first, and how many *Show more* adds.
const PAGE: usize = 100;

/// The files pane.
#[component]
pub fn FilesContainer() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut field = use_signal(String::new);
    let mut kind = use_signal(|| 0_usize);
    let mut shown = use_signal(|| PAGE);
    let text = search::use_query(move || field.cloned());
    let pulse = env.pulse.clone();
    let found = use_resource(move || {
        let _ = (state.chats)();
        let limit = shown();
        let query = FileQuery {
            text: text.read().clone().unwrap_or_default(),
            kind: KINDS.get(kind()).copied().flatten(),
            // One more tells whether there are more.
            limit: u32::try_from(limit + 1).unwrap_or(u32::MAX),
        };
        let pulse = pulse.clone();
        async move { (limit, pulse.files(query).await) }
    });
    let (files, more, error) = match &*found.read() {
        Some((limit, Ok(files))) => {
            let shown = files.iter().take(*limit).cloned().collect::<Vec<_>>();
            (Some(shown), files.len() > *limit, None)
        }
        Some((_, Err(error))) => (None, false, Some(error_text(s, error).headline.to_owned())),
        None => (None, false, None),
    };
    let names: Vec<_> = files
        .iter()
        .flatten()
        .map(|item| (item.file.id, item.file.meta.file_name.clone()))
        .collect();
    let name_of = move |id| {
        let known = names.iter().find(|(file, _)| *file == id);
        known.map(|(_, name)| name.clone())
    };
    rsx! {
        FilesPane {
            search: field(),
            kind: kind(),
            months: files.map(|files| file_months(&files, &state.book.read(), env.clock.now(), &env.time_zone, s)),
            file_states: (state.files)(),
            notice: error.or_else(|| (state.notice)()),
            onsearch: move |text| {
                shown.set(PAGE);
                field.set(text);
            },
            onkind: move |index| {
                shown.set(PAGE);
                kind.set(index);
            },
            onfile: files::handler(&env, state, name_of, s),
            onshow: move |(chat, message)| search::open(state, chat, message),
            onmore: more.then(|| EventHandler::new(move |()| *shown.write() += PAGE)),
        }
    }
}
