//! Which code may use the network, and which servers it may name
//! (docs/ENGINEERING.md §2, spec AC-02): Pulse talks to the user's mail
//! servers, to their sign-in pages, and to a newsletter's unsubscribe
//! address when the user asks for it; never to Letsoft.
//!
//! A new entry in these lists is a decision about the data boundary:
//! explain it in the pull request and in `docs/threat-model.md`. What the
//! running client connects to is watched in `on_demand.rs`.

#![allow(clippy::unwrap_used, missing_docs)]

use std::path::{Path, PathBuf};

/// What opens connections or listens for them: the sockets of `std` and
/// `tokio`, and the libraries that open their own.
const NETWORK: &[&str] = &[
    "TcpStream::connect",
    "TcpListener::bind",
    "TcpSocket",
    "UdpSocket",
    "UnixStream",
    "UnixListener",
    "reqwest::",
    "SmtpClientBuilder",
    "NSURLSession",
    "NSURLConnection",
];

/// The files that may use it.
const NETWORK_FILES: &[&str] = &[
    // OAuth: the token endpoint, and the sign-in page's answer on 127.0.0.1.
    "crates/authentication/src/http.rs",
    "crates/authentication/src/loopback.rs",
    "crates/authentication/src/oauth.rs",
    // The settings a mail service publishes for its domain.
    "crates/email-engine/src/discovery/fetch.rs",
    // The account's own servers.
    "crates/email-engine/src/imap/connect.rs",
    "crates/email-engine/src/smtp/connect.rs",
    // The host a newsletter names for unsubscribing, once the user agreed.
    "crates/email-engine/src/unsubscribe.rs",
];

/// The files that may start another program, which could use the network.
/// The browser, for the provider's sign-in page, is one of them.
const PROGRAM_FILES: &[&str] = &[
    // `open` for a saved file, `xattr` to mark it as downloaded.
    "apps/client/src/platform.rs",
    "apps/client/src/quarantine.rs",
    "crates/authentication/src/browser.rs",
];

/// The files that may name a web address or a mail server.
const ADDRESS_FILES: &[&str] = &[
    // Google and Microsoft sign-in; `browser.rs` checks for `https://`.
    "crates/authentication/src/browser.rs",
    "crates/authentication/src/loopback.rs",
    "crates/authentication/src/oauth.rs",
    "crates/authentication/src/providers.rs",
    // The user's mail provider: large services, and a domain's own
    // published settings.
    "crates/core/src/model/presets.rs",
    "crates/core/src/rules/known_servers.rs",
    "crates/email-engine/src/discovery/fetch.rs",
];

/// The code that ships: Rust, scripts, pages and styles of the client's
/// crates, without tests, fakes and comments.
fn shipped_code() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for top in ["apps", "crates"] {
        for package in std::fs::read_dir(root.join(top)).unwrap() {
            let package = package.unwrap().path();
            for part in ["src", "assets", "build.rs"] {
                collect(&package.join(part), &mut files);
            }
        }
    }
    files
        .into_iter()
        .map(|path| {
            let name = path.strip_prefix(&root).unwrap().display().to_string();
            let text = std::fs::read_to_string(&path).unwrap();
            (name, without_tests_and_comments(&text))
        })
        .collect()
}

fn collect(path: &Path, found: &mut Vec<PathBuf>) {
    if path.is_dir() {
        for entry in std::fs::read_dir(path).unwrap() {
            collect(&entry.unwrap().path(), found);
        }
        return;
    }
    let name = path.display().to_string();
    let code = ["rs", "js", "html", "css"];
    // `preview`: synthetic screens for `cargo xtask preview`.
    let ships = ![
        "tests.rs",
        "/testing/",
        "/test_servers.rs",
        "_hostile.rs",
        "/preview/",
    ]
    .iter()
    .any(|part| name.contains(part));
    if path.is_file()
        && ships
        && path
            .extension()
            .is_some_and(|e| code.iter().any(|c| e == *c))
    {
        found.push(path.to_owned());
    }
}

/// `text` up to its test module, without lines that are comments and
/// without the ends of lines after ` //`.
fn without_tests_and_comments(text: &str) -> String {
    let code = text.split("#[cfg(test)]\nmod ").next().unwrap_or(text);
    code.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .map(|line| line.split(" //").next().unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
}

fn files_with(words: &[&str]) -> Vec<String> {
    let mut files: Vec<String> = shipped_code()
        .into_iter()
        .filter(|(_, code)| words.iter().any(|word| code.contains(word)))
        .map(|(name, _)| name)
        .collect();
    files.sort();
    files
}

#[test]
fn only_listed_files_use_the_network() {
    assert_eq!(files_with(NETWORK), NETWORK_FILES);
}

#[test]
fn only_listed_files_start_programs() {
    assert_eq!(files_with(&["Command::new", "webbrowser::"]), PROGRAM_FILES);
}

#[test]
fn only_listed_files_name_a_server() {
    let found = files_with(&["http://", "https://", "ws://", "wss://"]);
    let unlisted: Vec<&String> = found
        .iter()
        .filter(|file| !ADDRESS_FILES.contains(&file.as_str()))
        .collect();
    assert!(unlisted.is_empty(), "{unlisted:?}");
}

/// The bundle identifier is the only place the company's name may appear.
#[test]
fn no_code_names_a_letsoft_server() {
    for (file, code) in shipped_code() {
        let rest = code.to_lowercase().replace("com.letsoft.pulse", "");
        assert!(!rest.contains("letsoft"), "{file}");
    }
}

#[test]
fn the_checker_sees_shipped_code_only() {
    let text = "// https://a.example\nlet a = 1; // b\n/// c\n#[cfg(test)]\nmod tests { d }";
    assert_eq!(without_tests_and_comments(text), "let a = 1;");
    assert!(shipped_code().len() > 200, "the client's crates are found");
}
