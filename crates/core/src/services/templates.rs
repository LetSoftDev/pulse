//! The texts the user keeps to insert into messages.

use crate::CoreResult;
use crate::model::Template;
use crate::ports::Store;

/// See [`Pulse::templates`](crate::facade::Pulse::templates).
pub(crate) async fn templates(store: &dyn Store) -> CoreResult<Vec<Template>> {
    let mut templates = store.templates().await?;
    templates.sort_by_cached_key(|template| (template.name.to_lowercase(), template.id));
    Ok(templates)
}

/// See [`Pulse::save_template`](crate::facade::Pulse::save_template).
pub(crate) async fn save_template(store: &dyn Store, template: Template) -> CoreResult<()> {
    store.save_template(&template.checked()?).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::InMemoryStore;
    use crate::{CoreError, TemplateId};

    fn template(name: &str, text: &str) -> Template {
        Template {
            id: TemplateId::new(),
            name: name.into(),
            text: text.into(),
        }
    }

    #[tokio::test]
    async fn templates_come_by_name_whatever_the_case() {
        let store = InMemoryStore::default();
        for name in ["спасибо", "Адрес", "thanks", " Bank"] {
            save_template(&store, template(name, "text")).await.unwrap();
        }
        let names: Vec<_> = templates(&store).await.unwrap();
        let names: Vec<_> = names.iter().map(|template| &*template.name).collect();
        assert_eq!(names, ["Bank", "thanks", "Адрес", "спасибо"]);
    }

    #[tokio::test]
    async fn one_without_a_text_is_not_stored() {
        let store = InMemoryStore::default();
        let refused = save_template(&store, template("Thanks", " ")).await;
        assert!(matches!(refused, Err(CoreError::Validation(_))));
        assert!(templates(&store).await.unwrap().is_empty());
    }
}
