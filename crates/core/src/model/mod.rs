//! Domain entities (spec §3). Plain data plus the behaviour that keeps them
//! consistent; the rules that decide *where* a message goes live in
//! [`crate::rules`].

mod account;
mod activity;
mod address_book;
mod app_lock;
mod archive;
mod attachment;
mod clean_html;
mod contact;
mod conversation;
mod conversation_blocked;
mod conversation_joined;
mod conversation_refile;
mod credentials;
mod deletion;
mod draft;
mod embedded_images;
mod encryption;
mod folder;
mod image_sender;
mod incoming;
mod ingest;
mod invitation;
mod joined_address;
mod mail_servers;
mod mark;
mod message;
mod notice;
mod outbox;
mod outbox_schedule;
mod outbox_state;
mod outgoing;
mod own_messages;
mod peer_key;
mod photo;
mod presets;
mod protected;
mod reaction;
mod reminder;
mod remote;
mod rgb;
mod settings;
mod sync_state;
mod template;
mod unreadable;
mod unsubscribe;

pub use account::{Account, AuthMethod, Endpoint, ProviderKind, SecretRef, Security};
pub use activity::{AccountActivity, SendingState};
pub use address_book::{BookAccess, BookPerson, BookPhoto, PeopleBook};
pub use app_lock::{AppLock, AutoLock, OwnerAnswer};
pub use archive::{
    Archive, ArchivedAccount, ArchivedContact, ArchivedConversation, ArchivedDraft, ArchivedFile,
    PendingChoice, SignInKind,
};
pub use attachment::{Attachment, AttachmentMeta, DownloadedBlob};
pub use clean_html::{CleanHtml, RemoteImages};
pub use contact::Contact;
pub(crate) use contact::holds;
pub use conversation::{
    Category, CategorySource, Conversation, ConversationKey, ConversationStats,
};
pub use conversation_refile::Counted;
pub use credentials::{Credentials, OAuthGrant, TokenResponse};
pub use deletion::{ConversationDeletion, DeletionStep};
pub use draft::{Draft, DraftAttachment};
pub use embedded_images::{EmbeddedImage, EmbeddedImages, ImageFormat};
pub use encryption::{
    ContentDigest, Encryption, Fingerprint, KeyPair, Lock, OwnKey, PublicKey, SentKey,
};
pub use folder::{Folder, FolderRole};
pub use image_sender::ImageSender;
pub use incoming::{HeaderFacts, IncomingMessage};
pub use ingest::{FiledMessage, IngestBatch, IngestOutcome};
pub use invitation::{Invitation, MAX_INVITATION_BYTES, MeetingTime, Repeats};
pub use joined_address::JoinedAddress;
pub use mail_servers::{FoundServers, MailServers};
pub use mark::{Mark, ServerMark};
pub use message::{
    Direction, Message, MessageContent, MessageKind, MessageLocation, MessageStatus,
};
pub use notice::{Notice, SendProblem};
pub use outbox::{InvalidTransition, OutboxJob, SendOutcome, retry_delay};
pub use outbox_state::OutboxState;
pub use outgoing::{
    Composition, OriginalMessage, OutgoingAttachment, OutgoingMessage, OutgoingReaction,
};
pub use own_messages::OwnMessages;
pub use peer_key::{FoundKey, KeyDecision, KeyState, PeerKey};
pub use photo::{MAX_PHOTO_BYTES, PhotoPreview};
pub use presets::ServerPreset;
pub use protected::{DecryptedContent, ProtectedHeader, ShownHeader};
pub use reaction::Reaction;
pub use reminder::Reminder;
pub use remote::{
    Envelope, FetchLimits, FetchedBatch, FetchedContent, FetchedMessage, Flag, FlagBatch,
    FlagChange, FolderStatus, IdleBaseline, IdleOutcome, MessageFlags, PartialMessage, RemotePart,
    UidSearch,
};
pub use rgb::Rgb;
pub use settings::{
    Accent, DarkTheme, LanguageSetting, LightTheme, NotificationContent, NotificationSettings,
    Settings, SkinTone, Theme,
};
pub use sync_state::FolderCursor;
pub use template::Template;
pub use unreadable::{
    UNAVAILABLE_RETRY_FIRST, UNAVAILABLE_RETRY_MAX, UNREADABLE_RETRY_GAPS, UnreadableMessage,
    UnreadableReason, unavailable_gap,
};
pub use unsubscribe::{UnsubscribeHeaders, UnsubscribeLink};

#[cfg(test)]
mod tests {
    use super::*;

    /// The strings are a storage format: this test pins them.
    #[test]
    fn string_enum_storage_forms_are_stable() {
        macro_rules! check {
            ($ty:ty, $( $variant:expr => $text:literal ),+ $(,)?) => {
                $(
                    assert_eq!($variant.as_str(), $text);
                    assert_eq!(<$ty>::parse($text), Some($variant));
                )+
                assert_eq!(<$ty>::parse("no-such-value"), None);
            };
        }
        check!(ProviderKind, ProviderKind::Gmail => "gmail", ProviderKind::Outlook => "outlook", ProviderKind::Generic => "generic");
        check!(Security, Security::Tls => "tls", Security::StartTls => "starttls");
        check!(Category, Category::Chat => "chat", Category::OtherMail => "other_mail", Category::Newsletter => "newsletter");
        check!(CategorySource, CategorySource::Auto => "auto", CategorySource::Manual => "manual");
        check!(SignInKind, SignInKind::Password => "password", SignInKind::OAuth => "oauth2");
        check!(
            FolderRole,
            FolderRole::Inbox => "inbox",
            FolderRole::Sent => "sent",
            FolderRole::All => "all",
            FolderRole::Drafts => "drafts",
            FolderRole::Archive => "archive",
            FolderRole::Trash => "trash",
            FolderRole::Junk => "junk",
        );
        check!(
            UnreadableReason,
            UnreadableReason::RefusedByServer => "refused_by_server",
            UnreadableReason::NotParseable => "not_parseable",
            UnreadableReason::Unavailable => "unavailable",
        );
        check!(Direction, Direction::Incoming => "in", Direction::Outgoing => "out");
        check!(MessageKind, MessageKind::Direct => "direct", MessageKind::Multi => "multi", MessageKind::Bulk => "bulk");
        check!(
            MessageStatus,
            MessageStatus::Received => "received",
            MessageStatus::Sending => "sending",
            MessageStatus::Sent => "sent",
            MessageStatus::Failed => "failed",
            MessageStatus::Uncertain => "uncertain",
        );
        check!(
            Encryption,
            Encryption::NoKey => "no_key",
            Encryption::NotLoaded => "not_loaded",
            Encryption::Damaged => "damaged",
            Encryption::Unsigned => "unsigned",
            Encryption::Signed => "signed",
            Encryption::UnknownSigner => "unknown_signer",
            Encryption::BadSignature => "bad_signature",
        );
    }
}
