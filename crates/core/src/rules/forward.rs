//! How an inline forward is recognized in a message's text. Shared by
//! `pulse-mime` (a forward is never split as a quote) and the client
//! (a forward is shown as a card).

/// The line that starts an inline forward, lowercase and without the
/// dashes around it: Gmail, Thunderbird and Apple Mail, in English,
/// Russian, German and French, and Yandex.
pub const FORWARD_MARKERS: &[&str] = &[
    "forwarded message",
    "begin forwarded message:",
    "пересланное сообщение",
    "пересылаемое сообщение",
    "начало переадресованного сообщения:",
    "weitergeleitete nachricht",
    "message transféré",
];
