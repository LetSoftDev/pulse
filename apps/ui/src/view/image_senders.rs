//! The senders whose remote images load, as Settings lists them.

use pulse_core::model::ImageSender;
use pulse_core::views::AccountView;

/// One sender in the list. No `Debug`: it holds addresses.
#[derive(Clone, PartialEq, Eq)]
pub struct ImageSenderRow {
    /// Whom *Remove* forgets.
    pub sender: ImageSender,
    /// The account the choice is for, when there are several.
    pub account: Option<String>,
}

/// The rows for `senders`, in their order.
#[must_use]
pub fn image_sender_rows(senders: &[ImageSender], accounts: &[AccountView]) -> Vec<ImageSenderRow> {
    let account_of = |sender: &ImageSender| {
        let view = accounts
            .iter()
            .find(|view| view.account.id == sender.account_id)?;
        (accounts.len() > 1).then(|| view.account.address.as_str().to_owned())
    };
    senders
        .iter()
        .map(|sender| ImageSenderRow {
            sender: sender.clone(),
            account: account_of(sender),
        })
        .collect()
}
