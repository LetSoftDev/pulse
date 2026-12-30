//! Made-up mail with codes, and with numbers that only look like one.

use super::*;

#[track_caller]
fn finds(code: &str, subject: &str, text: &str) {
    let found = sign_in_code(Some(subject), text);
    assert_eq!(found.as_deref(), Some(code), "{subject:?} / {text:?}");
}

#[track_caller]
fn finds_none(subject: &str, text: &str) {
    let found = sign_in_code(Some(subject), text);
    assert_eq!(found, None, "{subject:?} / {text:?}");
}

#[test]
fn a_code_next_to_the_word_for_it() {
    finds("482913", "Sign in", "Your code is 482913.");
    finds("482913", "Sign in", "482913 is your Example code");
    finds("4821", "Login", "Use code \"4821\" to log in to Example.");
    finds("482913", "", "Your one-time password: 482913");
    finds("482913", "", "Verification code:482913");
    finds("482913", "Example", "Ваш код подтверждения: 482913");
    finds("482913", "Вход", "Код 482913. Никому его не сообщайте.");
    finds("48291357", "", "Одноразовый пароль — 48291357");
    finds("482913", "", "In order to sign in, enter the code 482913.");
}

#[test]
fn a_code_alone_on_its_line() {
    let text = "Hello Anna,\n\nEnter this in the app:\n\n482913\n\nIt expires in 10 minutes.";
    finds("482913", "Your verification code", text);
    finds(
        "482913",
        "Код для входа",
        "Здравствуйте!\n*482913*\nС уважением",
    );
    finds("482913", "", "482913\nis your sign-in code");
}

#[test]
fn a_code_in_the_subject() {
    finds(
        "482913",
        "482913 is your verification code",
        "Welcome back.",
    );
    let text = "Your code is 482913. It expires in 1440 minutes.";
    finds("482913", "482913 is your verification code", text);
}

#[test]
fn a_code_in_groups_is_typed_without_the_gaps() {
    finds("482913", "", "Your verification code: 482 913");
    finds("482913", "", "Your verification code: 482\u{A0}913.");
    finds("482913", "", "Your verification code: 482-913");
    finds("48291357", "", "Your verification code: 4829 1357");
    finds("482913", "Verification code", "4 8 2 9 1 3");
    finds("482913", "", "Your verification code: 482\u{200B}913");
    finds(
        "482913",
        "",
        "Your one\u{2011}time password: 482\u{2011}913",
    );
}

#[test]
fn a_code_of_letters_and_digits_alone_on_its_line() {
    finds("X7K-29Q", "", "Your sign-in code:\nX7K-29Q\nExample");
    finds_none("", "Your sign-in code is X7K-29Q");
    finds_none("", "Your sign-in code:\nEXAMPLE\n");
    finds_none("Log in and save", "Use this code:\nSAVE20\n");
    let flight = "Your confirmation code:\nX7K29Q\nFlight to Oslo, log in to check in.";
    finds_none("", flight);
}

#[test]
fn a_footer_does_not_hide_the_code() {
    let text = "Your sign-in code:\n\n482913\n\n© 2026 Example Inc.\n\
                1 Sample Street, Springfield 94104\nCall +1 555 010 0199";
    finds("482913", "", text);
}

#[test]
fn a_number_of_something_else_is_no_code() {
    finds_none("Your order", "Order 482913 is confirmed.");
    finds_none("Verify", "Your order code is 482913");
    finds_none("Подтверждение", "Код заказа: 482913");
    finds_none("Подтверждение", "Номер заказа\n482913\nКод придёт позже");
    finds_none("Log in to save", "Promo code: 482913");
    finds_none("Log in to save", "Your discount code:\n\n482913");
    finds_none("Login", "Error code 482913");
    finds_none("Password changed", "ZIP code 94104");
    finds_none("Вход", "Почтовый код 101000");
    finds_none("Sign in", "We sent a code to the phone ending in 4821.");
    finds_none("Ticket #482913", "Your login code did not work?");
}

#[test]
fn a_date_a_price_or_a_phone_number_is_no_code() {
    finds_none("Login", "The code was sent on 30.12.2026 at 14:30.");
    finds_none("Login", "The code of 2026");
    finds_none("Login", "Code of conduct 2025-2026");
    finds_none("Login", "The code costs $1200, or 1200 USD, or EUR 1200");
    finds_none("Вход", "Код на 150 000 руб.");
    finds_none("Login", "Your code will come from +49 301 234");
    finds_none("Login", "Your code will come from 900 123 45 67");
    finds_none("Login", "The code expires in 1440 minutes.");
    finds_none("Login", "See https://pulse.example/?code=482913");
    finds_none("Login", "The code runs at localhost:8080");
}

#[test]
fn two_numbers_that_could_be_it_are_none() {
    finds_none("Login", "Your code is 482913, the code is 551207.");
    finds_none("Login", "Your codes. The code 482913, the code 551207.");
    finds("482913", "Login", "Code 482913. Again: the code is 482913.");
    finds(
        "482913",
        "Login",
        "Your code is 482913 for the account 77281934.",
    );
}

#[test]
fn mail_that_is_not_about_signing_in_has_none() {
    finds_none("Hello", "The new code has 48213 lines.");
    finds_none("Sign in", "We have 48213 readers.");
    finds_none("", "");
    assert_eq!(
        sign_in_code(None, "Login code 482913").as_deref(),
        Some("482913")
    );
}

#[test]
fn an_answer_does_not_repeat_the_code_of_the_subject() {
    finds_none("Re: 482913 is your verification code", "Thanks!");
    finds_none("Fwd: 482913 is your verification code", "Yours?");
    finds_none("FW: Hello", "Your verification code is 482913.");
}

#[test]
fn a_quoted_code_is_not_offered() {
    let text = "Hi,\n\n> Your sign-in code is 482913.\n\nIt does not work.";
    finds_none("Re: Login help", text);
}

#[test]
fn only_the_beginning_is_read() {
    let text = format!("{}\nYour sign-in code is 482913", "word ".repeat(1000));
    finds_none("", &text);
}

/// Half of a code would look like a whole one.
#[test]
fn a_code_cut_off_is_none() {
    for before in 2960..3010 {
        let text = format!("{}\nYour sign-in code is 48291357", "w".repeat(before));
        let found = sign_in_code(None, &text);
        assert!(found.is_none_or(|code| code == "48291357"), "{before}");
    }
}

/// Every mail of `mails.txt`: what is offered, the subject, the lines.
/// Some with a code have `-`: a miss that is accepted, as no button is better
/// than a wrong one.
#[test]
fn made_up_mail_gets_the_right_code_or_none() {
    let mut wrong = String::new();
    for mail in include_str!("sign_in_code/mails.txt").lines() {
        let mut parts = mail.splitn(3, " | ");
        let mut part = || parts.next().unwrap_or_default();
        let (expected, subject, text) = (part(), part(), part().replace(" / ", "\n"));
        let found = sign_in_code(Some(subject), &text);
        let found = found.as_deref().unwrap_or("-");
        if found != expected {
            wrong += &format!("{found} for {mail}\n");
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}
