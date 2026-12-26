//! Accounts as Settings and the chat-list banners show them (plan U18,
//! U19).

use pulse_core::AccountId;
use pulse_core::model::{AccountActivity, AuthMethod, SendingState};
use pulse_core::views::AccountView;

use super::chat_rows::{AvatarTone, initial, tone_for};
use crate::i18n::Strings;

/// An account in Settings. No `Debug`: it holds the address.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountRowView {
    /// The account.
    pub id: AccountId,
    /// Its address.
    pub address: String,
    /// What it is doing, in a word.
    pub state: &'static str,
    /// How the state reads.
    pub tone: StateTone,
    /// The avatar's letter.
    pub initial: String,
    /// The avatar's colour.
    pub avatar: AvatarTone,
    /// That some of its messages could not be read.
    pub unreadable: Option<String>,
}

/// How an account's state reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateTone {
    /// All is well: a green dot.
    Good,
    /// Neither: connecting, updating, offline.
    Neutral,
    /// It needs the user.
    Attention,
}

/// How an account signs in again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInAgain {
    /// In the browser.
    OAuth,
    /// With a new password.
    Password,
}

/// A banner above the chat list about one account. No `Debug`: it holds
/// the address.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountBanner {
    /// The account.
    pub account: AccountId,
    /// The sentence.
    pub text: String,
    /// Whether the user must act (red) or it is information.
    pub danger: bool,
    /// The way to sign in again, when that is what it needs.
    pub sign_in: Option<SignInAgain>,
}

/// The Settings row of `view`.
#[must_use]
pub fn account_row(view: &AccountView, s: &Strings) -> AccountRowView {
    let state = match view.activity {
        _ if cannot_only_send(view) => s.cannot_send,
        AccountActivity::Stopped => s.activity_stopped,
        AccountActivity::Connecting => s.activity_connecting,
        AccountActivity::Syncing => s.activity_syncing,
        AccountActivity::Idle => s.activity_idle,
        AccountActivity::Offline => s.activity_offline,
        AccountActivity::NeedsSignIn => s.activity_needs_sign_in,
        AccountActivity::Failed => s.activity_failed,
    };
    let tone = match view.activity {
        _ if cannot_only_send(view) => StateTone::Attention,
        AccountActivity::NeedsSignIn | AccountActivity::Failed => StateTone::Attention,
        AccountActivity::Idle => StateTone::Good,
        AccountActivity::Stopped
        | AccountActivity::Connecting
        | AccountActivity::Syncing
        | AccountActivity::Offline => StateTone::Neutral,
    };
    let address = view.account.address.as_str();
    AccountRowView {
        id: view.account.id,
        address: address.to_owned(),
        state,
        tone,
        initial: initial(address),
        avatar: tone_for(address),
        unreadable: (view.unreadable > 0).then(|| (s.unreadable_messages)(view.unreadable)),
    }
}

/// Whether mail comes in but does not go out. While the account cannot
/// sync either, that says enough.
fn cannot_only_send(view: &AccountView) -> bool {
    let receives = matches!(
        view.activity,
        AccountActivity::Connecting | AccountActivity::Syncing | AccountActivity::Idle
    );
    receives && view.sending != SendingState::Ready
}

/// The banner for `view`, if its state needs one.
#[must_use]
pub fn account_banner(view: &AccountView, s: &Strings) -> Option<AccountBanner> {
    let address = view.account.address.as_str();
    let (text, danger, sign_in) = match view.activity {
        AccountActivity::Offline => ((s.account_offline)(address), false, None),
        AccountActivity::NeedsSignIn => (
            (s.account_needs_sign_in)(address),
            true,
            Some(sign_in_again(view)),
        ),
        AccountActivity::Failed => ((s.account_failed)(address), true, None),
        AccountActivity::Stopped
        | AccountActivity::Connecting
        | AccountActivity::Syncing
        | AccountActivity::Idle => match view.sending {
            _ if !cannot_only_send(view) => return None,
            SendingState::Ready => return None,
            SendingState::Offline => ((s.sending_offline)(address), false, None),
            SendingState::NeedsSignIn => (
                (s.sending_refused)(address),
                true,
                Some(sign_in_again(view)),
            ),
            SendingState::Failed => ((s.sending_failed)(address), true, None),
        },
    };
    Some(AccountBanner {
        account: view.account.id,
        text,
        danger,
        sign_in,
    })
}

const fn sign_in_again(view: &AccountView) -> SignInAgain {
    match view.account.auth {
        AuthMethod::OAuth2(_) => SignInAgain::OAuth,
        AuthMethod::Password(_) => SignInAgain::Password,
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::model::SecretRef;
    use pulse_core::testing::fixtures::account;

    use super::*;
    use crate::i18n::EN;

    fn view(activity: AccountActivity) -> AccountView {
        AccountView {
            account: account(),
            activity,
            sending: SendingState::Ready,
            unreadable: 0,
            encryption_key: None,
        }
    }

    #[test]
    fn unreadable_mail_is_counted_in_the_row() {
        let mut idle = view(AccountActivity::Idle);
        assert_eq!(account_row(&idle, &EN).unreadable, None);
        idle.unreadable = 2;
        let text = account_row(&idle, &EN).unreadable.unwrap();
        assert!(text.starts_with("2 messages"), "{text}");
    }

    #[test]
    fn an_account_that_reads_but_cannot_send_says_so() {
        let mut idle = view(AccountActivity::Idle);
        for (sending, danger, sign_in) in [
            (SendingState::Offline, false, None),
            (SendingState::NeedsSignIn, true, Some(SignInAgain::Password)),
            (SendingState::Failed, true, None),
        ] {
            idle.sending = sending;
            let row = account_row(&idle, &EN);
            assert_eq!(
                (row.state, row.tone),
                (EN.cannot_send, StateTone::Attention)
            );
            let banner = account_banner(&idle, &EN).unwrap();
            assert_eq!((banner.danger, banner.sign_in), (danger, sign_in));
        }
        // Offline says it all already.
        let mut offline = view(AccountActivity::Offline);
        offline.sending = SendingState::Offline;
        assert_eq!(account_row(&offline, &EN).state, EN.activity_offline);
        let text = account_banner(&offline, &EN).map(|b| b.text);
        assert_eq!(text, Some((EN.account_offline)("me@pulse.example")));
    }

    #[test]
    fn rows_name_the_state() {
        let row = account_row(&view(AccountActivity::Idle), &EN);
        assert_eq!(
            (row.address.as_str(), row.state),
            ("me@pulse.example", "Up to date")
        );
        assert_eq!((row.tone, row.initial.as_str()), (StateTone::Good, "M"));
        let tone = |activity| account_row(&view(activity), &EN).tone;
        assert_eq!(tone(AccountActivity::NeedsSignIn), StateTone::Attention);
        assert_eq!(tone(AccountActivity::Offline), StateTone::Neutral);
    }

    #[test]
    fn only_offline_failing_and_signed_out_accounts_have_banners() {
        for quiet in [
            AccountActivity::Stopped,
            AccountActivity::Connecting,
            AccountActivity::Syncing,
            AccountActivity::Idle,
        ] {
            assert!(account_banner(&view(quiet), &EN).is_none(), "{quiet:?}");
        }
        let offline = account_banner(&view(AccountActivity::Offline), &EN);
        assert!(offline.is_some_and(|b| !b.danger && b.sign_in.is_none()));
        let failed = account_banner(&view(AccountActivity::Failed), &EN);
        assert!(failed.is_some_and(|b| b.danger && b.sign_in.is_none()));
    }

    #[test]
    fn signing_in_again_follows_the_auth_method() {
        let password = account_banner(&view(AccountActivity::NeedsSignIn), &EN);
        assert_eq!(
            password.and_then(|b| b.sign_in),
            Some(SignInAgain::Password)
        );
        let mut oauth = view(AccountActivity::NeedsSignIn);
        oauth.account.auth = AuthMethod::OAuth2(SecretRef::for_account(oauth.account.id));
        let banner = account_banner(&oauth, &EN);
        assert_eq!(
            banner.as_ref().and_then(|b| b.sign_in),
            Some(SignInAgain::OAuth)
        );
        assert_eq!(
            banner.map(|b| b.text),
            Some("me@pulse.example: sign in again".to_owned())
        );
    }
}
