//! Where the WebView may navigate (plan decision 3, ADR 0014).
//!
//! `dioxus-desktop` 0.7.10 (`webview.rs`, `with_navigation_handler`)
//! decides two cases before it asks us: the first load of its own
//! `dioxus://index.html/` page is allowed and every later navigation to
//! it refused, and every `http:`, `https:` or `mailto:` navigation
//! (a link clicked in an original) is opened in the system browser or
//! mail app and cancelled. Everything else comes here.

/// Whether the WebView may load `url`: only the documents of an
/// original's `iframe` — its `srcdoc` (`about:srcdoc`) and the empty
/// frame before it (`about:blank`). Any other scheme (`file:`, custom app
/// schemes such as `zoommtg:`, `javascript:`) is refused.
pub fn allow_navigation(url: &str) -> bool {
    matches!(url, "about:srcdoc" | "about:blank")
}

#[cfg(test)]
mod tests {
    use super::allow_navigation;

    #[test]
    fn navigation_policy_allows_only_the_frame() {
        assert!(allow_navigation("about:srcdoc"));
        assert!(allow_navigation("about:blank"));
        for refused in [
            // dioxus-desktop allows its own first load before calling us;
            // anything later that reaches us is refused.
            "dioxus://index.html/",
            "file:///etc/passwd",
            "zoommtg://x",
            "javascript:alert(1)",
            "data:text/html,<p>x</p>",
            "about:srcdoc#x",
            "ABOUT:SRCDOC",
            "",
        ] {
            assert!(!allow_navigation(refused), "{refused}");
        }
    }
}
