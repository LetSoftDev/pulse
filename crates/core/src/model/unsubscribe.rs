//! How a newsletter lets its reader unsubscribe (RFC 2369, RFC 8058;
//! ADR 0020).

use std::fmt;

/// The `List-Unsubscribe` headers of a message, as its sender wrote them:
/// nothing here is checked beyond the headers' own format.
///
/// `Debug` shows how many links there are, never the links: they carry a
/// code that stands for the reader.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct UnsubscribeHeaders {
    /// The `https` addresses, in the sender's order of preference. Empty
    /// when there are only others (`mailto`) or the header is malformed.
    pub links: Vec<String>,
    /// The sender takes the request without a page (`List-Unsubscribe-Post`).
    pub one_click: bool,
}

impl fmt::Debug for UnsubscribeHeaders {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnsubscribeHeaders")
            .field("links", &self.links.len())
            .field("one_click", &self.one_click)
            .finish()
    }
}

/// An address to unsubscribe at that Pulse agreed to contact
/// ([`Unsubscriber::check`](crate::ports::Unsubscriber::check)).
///
/// `Debug` shows neither field: the address carries a code that stands for
/// the reader, the host says what they read.
#[derive(Clone, PartialEq, Eq)]
pub struct UnsubscribeLink {
    /// The whole address, `https` always.
    pub url: String,
    /// Its host in ASCII, so that look-alike letters show as `xn--…`.
    pub host: String,
}

impl fmt::Debug for UnsubscribeLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("UnsubscribeLink([redacted])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_the_links() {
        let url = "https://news.shop.example/u?code=17".to_owned();
        let headers = UnsubscribeHeaders {
            links: vec![url.clone()],
            one_click: true,
        };
        let link = UnsubscribeLink {
            url,
            host: "news.shop.example".into(),
        };
        assert_eq!(
            format!("{headers:?}"),
            "UnsubscribeHeaders { links: 1, one_click: true }"
        );
        assert_eq!(format!("{link:?}"), "UnsubscribeLink([redacted])");
    }
}
