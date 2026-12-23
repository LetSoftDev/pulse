use super::*;

fn filled() -> AccountForm {
    let mut form = AccountForm::for_provider(ProviderKind::Generic);
    form.address = " anna@mail.pulse.example ".into();
    form.password = "app-password".into();
    form.suggest_servers();
    form
}

#[test]
fn generic_servers_are_suggested_from_the_domain() {
    let form = filled();
    assert_eq!(form.imap_host, "imap.mail.pulse.example");
    assert_eq!(form.smtp_host, "smtp.mail.pulse.example");
    assert_eq!(
        (form.imap_port.as_str(), form.smtp_port.as_str()),
        ("993", "465")
    );
}

#[test]
fn presets_fill_gmail_and_outlook() {
    let gmail = AccountForm::for_provider(ProviderKind::Gmail);
    assert_eq!(gmail.imap_host, "imap.gmail.com");
    let outlook = AccountForm::for_provider(ProviderKind::Outlook);
    assert_eq!(outlook.smtp_port, "587");
    assert_eq!(outlook.smtp_security, Security::StartTls);
    let mut typed = AccountForm::for_provider(ProviderKind::Gmail);
    typed.address = "anna@pulse.example".into();
    typed.suggest_servers();
    assert_eq!(
        typed.imap_host, "imap.gmail.com",
        "presets are not replaced"
    );
}

#[test]
fn typed_hosts_are_kept() {
    let mut form = AccountForm::for_provider(ProviderKind::Generic);
    form.address = "anna@pulse.example".into();
    form.imap_host = "mx.pulse.example".into();
    form.suggest_servers();
    assert_eq!(form.imap_host, "mx.pulse.example");
    assert_eq!(form.smtp_host, "smtp.pulse.example");
}

#[test]
fn each_field_reports_its_error() {
    let errors = |change: fn(&mut AccountForm)| {
        let mut form = filled();
        change(&mut form);
        form.validate().err().unwrap_or_default()
    };
    let one = |field, error| FieldErrors::from([(field, error)]);
    assert_eq!(
        errors(|f| f.address.clear()),
        one(Field::Address, FieldError::Required)
    );
    assert_eq!(
        errors(|f| f.address = "anna".into()),
        one(Field::Address, FieldError::BadAddress)
    );
    assert_eq!(
        errors(|f| f.password.clear()),
        one(Field::Password, FieldError::Required)
    );
    assert_eq!(
        errors(|f| f.imap_host = " ".into()),
        one(Field::ImapHost, FieldError::Required)
    );
    assert_eq!(
        errors(|f| f.smtp_host = "smtp pulse.example".into()),
        one(Field::SmtpHost, FieldError::BadHost)
    );
    assert_eq!(
        errors(|f| f.imap_host = "a/b".into()),
        one(Field::ImapHost, FieldError::BadHost)
    );
    assert_eq!(
        errors(|f| f.imap_host = "a".repeat(254)),
        one(Field::ImapHost, FieldError::BadHost)
    );
    assert_eq!(
        errors(|f| f.imap_port = "0".into()),
        one(Field::ImapPort, FieldError::BadPort)
    );
    assert_eq!(
        errors(|f| f.smtp_port = "65536".into()),
        one(Field::SmtpPort, FieldError::BadPort)
    );
    assert_eq!(
        errors(|f| f.smtp_port.clear()),
        one(Field::SmtpPort, FieldError::Required)
    );
}

#[test]
fn a_valid_form_becomes_a_new_account() {
    let mut form = filled();
    form.name = "  Anna  ".into();
    form.login = " ".into();
    let account = form.validate().unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(account.address, "anna@mail.pulse.example");
    assert_eq!(account.display_name.as_deref(), Some("Anna"));
    assert_eq!(account.login, None);
    assert_eq!(account.provider, ProviderKind::Generic);
    assert_eq!(
        account.imap,
        Some(Endpoint {
            host: "imap.mail.pulse.example".into(),
            port: 993,
            security: Security::Tls
        })
    );
    assert_eq!(account.history_days, Some(Account::DEFAULT_HISTORY_DAYS));
    let SignIn::Password(password) = account.sign_in else {
        panic!("a password account");
    };
    assert_eq!(password.expose(), b"app-password");
}

#[test]
fn oauth_needs_only_a_valid_address() {
    let mut form = AccountForm::for_provider(ProviderKind::Gmail);
    form.address = "anna@pulse.example".into();
    form.set(Input::History, "3".into());
    let account = oauth_account(&form).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(account.history_days, None, "all of it");
    assert!(matches!(account.sign_in, SignIn::OAuth));
    assert_eq!((account.imap, account.smtp), (None, None));
    form.address = "nope".into();
    assert_eq!(
        oauth_account(&form).err(),
        Some(FieldErrors::from([(
            Field::Address,
            FieldError::BadAddress
        )]))
    );
}

/// Opened and saved untouched, the form changes nothing.
#[test]
fn a_connected_accounts_form_changes_only_what_was_typed() {
    let mut account = pulse_core::testing::fixtures::account();
    account.display_name = Some("Anna".into());
    account.login = Some("anna-login".into());
    account.history_days = Some(365);
    let mut form = AccountForm::for_account(&account);
    let same = form.change(account.id).unwrap();
    assert_eq!(same.display_name, account.display_name);
    assert_eq!((&same.imap, &same.smtp), (&account.imap, &account.smtp));
    assert_eq!(same.login, account.login);
    assert_eq!(same.history_days, account.history_days);
    assert!(same.password.is_none());

    form.set(Input::Name, " ".into());
    form.set(Input::Password, "new".into());
    form.set(Input::ImapPort, "143".into());
    let changed = form.change(account.id).unwrap();
    assert_eq!(changed.display_name, None);
    assert_eq!(changed.imap.port, 143);
    assert_eq!(changed.password.unwrap().expose(), b"new");
    form.set(Input::SmtpHost, String::new());
    assert_eq!(
        form.change(account.id).err(),
        Some(FieldErrors::from([(Field::SmtpHost, FieldError::Required)]))
    );
}

#[test]
fn form_debug_hides_address_and_password() {
    let text = format!("{:?}", filled());
    assert!(!text.contains("anna"), "{text}");
    assert!(!text.contains("app-password"), "{text}");
    assert!(!text.contains("pulse.example"), "{text}");
    assert!(text.contains("Generic"), "{text}");
}

#[test]
fn typed_values_land_in_their_fields() {
    let mut form = AccountForm::for_provider(ProviderKind::Generic);
    form.set(Input::SmtpPort, "587".into());
    form.set(Input::SmtpSecurity, "starttls".into());
    form.set(Input::ImapSecurity, "nonsense".into());
    form.set(Input::Login, "anna".into());
    assert_eq!(form.smtp_port, "587");
    assert_eq!(form.smtp_security, Security::StartTls);
    assert_eq!(
        form.imap_security,
        Security::Tls,
        "unknown values are ignored"
    );
    assert_eq!(form.login, "anna");
}

#[test]
fn suggested_servers_follow_the_address_and_typed_ones_stay() {
    let mut form = AccountForm::for_provider(ProviderKind::Generic);
    assert_eq!(form.servers(), None);
    form.set(Input::Address, "anna@pulse.example".into());
    let hosts = |imap: &str, smtp: &str| Some((imap.to_owned(), smtp.to_owned()));
    assert_eq!(
        form.servers(),
        hosts("imap.pulse.example", "smtp.pulse.example")
    );
    assert_eq!(form.imap_host, "", "only shown, not filled in yet");

    form.suggest_servers();
    form.set(Input::SmtpHost, "mx.pulse.example".into());
    form.set(Input::Address, "anna@studio.example".into());

    assert_eq!(
        form.servers(),
        hosts("imap.studio.example", "mx.pulse.example")
    );
}
