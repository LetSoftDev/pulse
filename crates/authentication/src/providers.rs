//! The OAuth clients Pulse knows: endpoints, scopes and the build-time
//! client id (ADR 0008).

use std::fmt;

use pulse_core::model::ProviderKind;

/// One provider's OAuth client: where to sign in, what to ask for, and
/// the client id this build was given.
#[derive(Clone)]
pub struct OAuthProvider {
    /// The authorization endpoint (opened in the browser).
    pub auth_url: String,
    /// The token endpoint (called directly).
    pub token_url: String,
    /// The scopes requested.
    pub scopes: Vec<String>,
    /// Extra authorization parameters (offline access, consent prompt).
    pub extra_params: Vec<(String, String)>,
    /// The registered client id; `None` when this build cannot sign in
    /// to the provider (no id, or for Google no secret).
    pub client_id: Option<String>,
    /// Google "Desktop app" clients must send a secret that Google
    /// documents as not confidential (it ships in every copy of the app);
    /// `None` for Microsoft, a public client. Never logged.
    pub client_secret: Option<String>,
}

impl fmt::Debug for OAuthProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthProvider")
            .field("auth_url", &self.auth_url)
            .field("configured", &self.client_id.is_some())
            .finish_non_exhaustive()
    }
}

impl OAuthProvider {
    /// The built-in client for `provider`; `None` for `Generic`.
    #[must_use]
    pub fn built_in(provider: ProviderKind) -> Option<Self> {
        match provider {
            ProviderKind::Gmail => Some(google(
                option_env!("PULSE_GOOGLE_CLIENT_ID"),
                option_env!("PULSE_GOOGLE_CLIENT_SECRET"),
            )),
            ProviderKind::Outlook => Some(microsoft()),
            ProviderKind::Generic => None,
        }
    }

    /// Whether this build can sign in to the provider.
    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.client_id.is_some()
    }
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

/// Gmail: full IMAP/SMTP access is the single scope `https://mail.google.com/`.
/// `access_type=offline` asks for a refresh token; `prompt=consent` makes
/// Google send one again when the user signs in a second time.
///
/// Google's token endpoint refuses a Desktop client without its secret, so
/// a build given only the id has no Gmail OAuth: Gmail accounts then use
/// an app password.
fn google(client_id: Option<&str>, client_secret: Option<&str>) -> OAuthProvider {
    let (client_id, client_secret) = match (client_id, client_secret) {
        (Some(id), Some(secret)) => (Some(id.to_owned()), Some(secret.to_owned())),
        _ => (None, None),
    };
    OAuthProvider {
        auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
        token_url: "https://oauth2.googleapis.com/token".into(),
        scopes: strings(&["https://mail.google.com/"]),
        extra_params: vec![
            ("access_type".into(), "offline".into()),
            ("prompt".into(), "consent".into()),
        ],
        client_id,
        client_secret,
    }
}

/// Outlook and Microsoft 365 (`common`: personal and work accounts).
/// `offline_access` asks for a refresh token.
fn microsoft() -> OAuthProvider {
    OAuthProvider {
        auth_url: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize".into(),
        token_url: "https://login.microsoftonline.com/common/oauth2/v2.0/token".into(),
        scopes: strings(&[
            "https://outlook.office.com/IMAP.AccessAsUser.All",
            "https://outlook.office.com/SMTP.Send",
            "offline_access",
        ]),
        extra_params: Vec::new(),
        client_id: option_env!("PULSE_MICROSOFT_CLIENT_ID").map(str::to_owned),
        client_secret: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_providers_use_https_and_ask_for_offline_access() {
        for kind in [ProviderKind::Gmail, ProviderKind::Outlook] {
            let provider = OAuthProvider::built_in(kind).unwrap();
            assert!(provider.auth_url.starts_with("https://"));
            assert!(provider.token_url.starts_with("https://"));
            let offline = provider
                .scopes
                .iter()
                .any(|scope| scope == "offline_access")
                || provider
                    .extra_params
                    .iter()
                    .any(|(key, value)| key == "access_type" && value == "offline");
            assert!(offline, "{kind:?}");
        }
        assert!(OAuthProvider::built_in(ProviderKind::Generic).is_none());
    }

    #[test]
    fn gmail_needs_both_the_id_and_the_secret() {
        assert!(google(Some("id"), Some("secret")).is_configured());
        for (id, secret) in [(Some("id"), None), (None, Some("secret")), (None, None)] {
            let provider = google(id, secret);
            assert!(!provider.is_configured());
            assert!(provider.client_secret.is_none());
        }
    }

    #[test]
    fn debug_hides_the_client_secret() {
        let mut provider = OAuthProvider::built_in(ProviderKind::Gmail).unwrap();
        provider.client_secret = Some("GOCSPX-not-shown".into());
        assert!(!format!("{provider:?}").contains("GOCSPX"));
    }
}
