use pulse_core::testing::mail_servers;

use super::*;
use crate::view::account_form::Input;

fn form() -> AccountForm {
    let mut form = AccountForm::for_provider(ProviderKind::Generic);
    form.set(Input::Address, "anna@pulse.example".into());
    form
}

fn found(host: &str) -> Option<FoundServers> {
    let mut servers = mail_servers(host);
    servers.login = Some("anna".into());
    Some(FoundServers {
        servers,
        confirm: true,
    })
}

fn servers(form: &AccountForm) -> [&str; 5] {
    [
        &form.imap_host,
        &form.imap_port,
        &form.smtp_host,
        &form.smtp_port,
        &form.login,
    ]
}

#[test]
fn found_servers_replace_the_usual_names() {
    let mut form = form();
    form.suggest_servers();
    assert!(form.wants_search());
    assert!(form.apply_search(found("host.example")));
    let expected = [
        "imap.host.example",
        "143",
        "smtp.host.example",
        "587",
        "anna",
    ];
    assert_eq!(servers(&form), expected);
    assert_eq!(form.imap_security, Security::StartTls);
    assert!(!form.wants_search(), "once per address");
}

#[test]
fn a_new_address_starts_over() {
    let mut form = form();
    form.apply_search(found("host.example"));
    form.set(Input::Address, "anna@studio.example".into());
    assert_eq!(servers(&form), ["", "993", "", "465", ""]);
    assert_eq!(form.imap_security, Security::Tls);
    assert!(form.wants_search());
}

/// Neither before the search nor while it runs.
#[test]
fn typed_servers_are_never_replaced() {
    for (input, value) in [
        (Input::ImapHost, "mx.pulse.example"),
        (Input::SmtpPort, "2525"),
        (Input::ImapSecurity, "starttls"),
    ] {
        let mut form = form();
        form.set(input, value.into());
        assert!(!form.wants_search(), "{input:?}");
        let before = form.clone();
        assert!(!form.apply_search(found("host.example")));
        assert_eq!(servers(&form), servers(&before), "{input:?}");
    }
}

/// A host the user typed outlives the address, also after *Server
/// settings* filled in the other one.
#[test]
fn a_typed_host_survives_a_new_address() {
    let mut form = form();
    form.set(Input::ImapHost, "mx.pulse.example".into());
    form.suggest_servers();
    form.set(Input::Address, "anna@studio.example".into());
    assert_eq!(form.imap_host, "mx.pulse.example");
    assert_eq!(form.smtp_host, "");
}

#[test]
fn finding_nothing_keeps_the_usual_names() {
    let mut form = form();
    assert!(!form.apply_search(None));
    form.suggest_servers();
    assert_eq!(form.imap_host, "imap.pulse.example");
    assert!(form.wants_search(), "the network may have been down");
}

#[test]
fn only_a_whole_address_at_another_server_is_looked_up() {
    let mut form = form();
    form.set(Input::Address, "anna".into());
    assert!(!form.wants_search());
    let mut gmail = AccountForm::for_provider(ProviderKind::Gmail);
    gmail.set(Input::Address, "anna@pulse.example".into());
    assert!(!gmail.wants_search());
}

/// The usual names, once found to answer, are no longer a guess.
#[test]
fn found_usual_names_are_not_looked_for_again() {
    let mut form = form();
    let servers = form.usual_servers().unwrap();
    form.apply_search(Some(FoundServers {
        servers,
        confirm: false,
    }));
    assert!(!form.wants_search());
}
