//! Templates: cases of the [`Store`] contract.

use super::joined_addresses::delete_account;
use super::setup;
use crate::TemplateId;
use crate::model::Template;
use crate::ports::Store;

/// Added, changed and deleted by id; they stay when the accounts go.
pub async fn templates_are_kept_without_an_account(store: &dyn Store) {
    let account = setup(store).await;
    assert!(store.templates().await.unwrap().is_empty());
    let mut thanks = Template {
        id: TemplateId::new(),
        name: "Thanks".into(),
        text: "Thank you!\n\nSee you".into(),
    };
    let other = Template {
        id: TemplateId::new(),
        name: "Thanks".into(),
        text: "Спасибо 🙏".into(),
    };
    store.save_template(&thanks).await.unwrap();
    store.save_template(&other).await.unwrap();
    "Thanks a lot".clone_into(&mut thanks.name);
    store.save_template(&thanks).await.unwrap();
    delete_account(store, &account).await;
    let mut stored = store.templates().await.unwrap();
    stored.sort_by_key(|template| template.name.clone());
    assert_eq!(stored, [other.clone(), thanks.clone()]);

    for _ in 0..2 {
        store.delete_template(thanks.id).await.unwrap();
    }
    assert_eq!(store.templates().await.unwrap(), [other]);
}
