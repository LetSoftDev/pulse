//! The JSON inside an export file, versions 1 and 2 (ADR 0013, U25). They
//! differ in one thing: version 2 holds the key of an encrypted account, so
//! that a Pulse that knows nothing of keys refuses the file instead of losing
//! one without a word.
//!
//! These DTOs are the file format, kept apart from the domain types so a
//! change to `pulse-core` never changes what old files mean. Enums are
//! their stable `as_str` strings; conversation keys are their kind and
//! value as stored; draft file contents are base64 (standard alphabet,
//! padded), since `serde_json` would write bytes as a number array.
//!
//! They hold the user's addresses, names, text and files, so none derives
//! `Debug` (`docs/ENGINEERING.md` §2).

use pulse_core::model::{
    Accent, Archive, ArchivedAccount, ArchivedContact, ArchivedConversation, ArchivedDraft,
    ArchivedFile, Category, ConversationKey, DarkTheme, Endpoint, JoinedAddress, LanguageSetting,
    LightTheme, Lock, NotificationContent, NotificationSettings, OwnMessages, ProviderKind,
    Reminder, Rgb, Security, Settings, SignInKind, SkinTone, Template, Theme,
};
use pulse_core::ports::ExportFileError;
use pulse_core::{EmailAddress, Mailbox, Secret, Timestamp};
use serde::{Deserialize, Serialize};

/// The `format` field of every export file.
pub(super) const FORMAT: &str = "pulse-export";
/// The versions this build reads. It writes the first, or the second if
/// there is a key to keep.
pub(super) const VERSIONS: std::ops::RangeInclusive<u64> = 1..=2;

/// The fields every version keeps, read first to tell a file this build
/// cannot read from a damaged one.
#[derive(Deserialize)]
pub(super) struct Header {
    pub(super) format: String,
    pub(super) version: u64,
}

/// A whole file.
#[derive(Serialize, Deserialize)]
pub(super) struct ExportFileV1 {
    format: String,
    version: u64,
    settings: SettingsV1,
    accounts: Vec<AccountV1>,
    contacts: Vec<ContactV1>,
    conversations: Vec<ConversationV1>,
    drafts: Vec<DraftV1>,
    /// Pinned, muted and locked chats without a category of their own. Apart from
    /// `conversations`, where a Pulse without this list requires one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    marked: Vec<MarkedV1>,
    /// The blocked senders. A Pulse without this list leaves them unblocked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    blocked: Vec<String>,
    /// The confirmed senders. A Pulse without this list warns of them again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    confirmed: Vec<String>,
    /// The user's templates. A Pulse without this list leaves them out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    templates: Vec<TemplateV1>,
    /// The joined addresses. A Pulse without this list keeps a chat for each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    joined: Vec<JoinedV1>,
}

#[derive(Serialize, Deserialize)]
struct TemplateV1 {
    id: String,
    name: String,
    text: String,
}

#[derive(Serialize, Deserialize)]
struct JoinedV1 {
    address: String,
    main: String,
}

#[derive(Serialize, Deserialize)]
struct SettingsV1 {
    notification_content: String,
    notify_chats: bool,
    notify_other_mail: bool,
    notify_newsletters: bool,
    attachment_cache_bytes: u64,
    /// Missing in files of a Pulse that did not have it: its default.
    #[serde(default = "undo_send_default")]
    undo_send: bool,
    theme: String,
    /// Missing in files of a Pulse that did not have these three: their
    /// defaults.
    #[serde(default)]
    light_theme: Option<String>,
    #[serde(default)]
    dark_theme: Option<String>,
    #[serde(default)]
    accent: Option<String>,
    #[serde(default)]
    own_accent: Option<String>,
    #[serde(default)]
    own_messages: Option<String>,
    language: String,
    #[serde(default = "open_at_login_default")]
    open_at_login: bool,
    #[serde(default)]
    skin_tone: Option<String>,
}

fn undo_send_default() -> bool {
    Settings::default().undo_send
}

fn open_at_login_default() -> bool {
    Settings::default().open_at_login
}

#[derive(Serialize, Deserialize)]
struct AccountV1 {
    address: String,
    display_name: Option<String>,
    provider: String,
    imap: EndpointV1,
    smtp: EndpointV1,
    login: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
    sign_in: String,
    history_days: Option<u32>,
    /// The secret half of the encryption key.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "base64_secret"
    )]
    encryption_key: Option<Secret>,
}

#[derive(Serialize, Deserialize)]
struct EndpointV1 {
    host: String,
    port: u16,
    security: String,
}

#[derive(Serialize, Deserialize)]
struct ContactV1 {
    address: String,
    name: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct KeyV1 {
    kind: String,
    value: String,
}

#[derive(Serialize, Deserialize)]
struct ConversationV1 {
    account: String,
    key: KeyV1,
    category: String,
    /// The rest is missing in files of a Pulse that did not have them.
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    muted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reminder: Option<ReminderV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lock: Option<String>,
}

/// Unix milliseconds.
#[derive(Serialize, Deserialize)]
struct ReminderV1 {
    at: i64,
    set_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    came_at: Option<i64>,
}

impl From<Reminder> for ReminderV1 {
    fn from(reminder: Reminder) -> Self {
        Self {
            at: reminder.at.as_millis(),
            set_at: reminder.set_at.as_millis(),
            came_at: reminder.came_at.map(Timestamp::as_millis),
        }
    }
}

impl From<ReminderV1> for Reminder {
    fn from(reminder: ReminderV1) -> Self {
        Self {
            at: Timestamp::from_millis(reminder.at),
            set_at: Timestamp::from_millis(reminder.set_at),
            came_at: reminder.came_at.map(Timestamp::from_millis),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct MarkedV1 {
    account: String,
    key: KeyV1,
    pinned: bool,
    muted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reminder: Option<ReminderV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lock: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct DraftV1 {
    account: String,
    key: KeyV1,
    title: Option<String>,
    body_text: String,
    bcc: Vec<ContactV1>,
    files: Vec<FileV1>,
}

#[derive(Serialize, Deserialize)]
struct FileV1 {
    file_name: String,
    mime_type: String,
    #[serde(with = "base64_bytes")]
    content: Vec<u8>,
}

impl ExportFileV1 {
    /// The file for `archive`; moves its text and bytes, copies nothing.
    pub(super) fn from_archive(archive: Archive) -> Self {
        let (conversations, marked) = conversations_to_file(archive.conversations);
        let mut accounts = archive.accounts.iter();
        let has_key = accounts.any(|account| account.encryption_key.is_some());
        let version = if has_key {
            VERSIONS.end()
        } else {
            VERSIONS.start()
        };
        Self {
            format: FORMAT.to_owned(),
            version: *version,
            settings: SettingsV1::from(archive.settings),
            accounts: archive.accounts.into_iter().map(AccountV1::from).collect(),
            contacts: archive
                .contacts
                .into_iter()
                .map(|contact| ContactV1 {
                    address: contact.address.as_str().to_owned(),
                    name: contact.name,
                })
                .collect(),
            conversations,
            drafts: archive.drafts.into_iter().map(DraftV1::from).collect(),
            marked,
            blocked: archive.blocked.iter().map(ToString::to_string).collect(),
            confirmed: archive.confirmed.iter().map(ToString::to_string).collect(),
            templates: archive
                .templates
                .into_iter()
                .map(|template| TemplateV1 {
                    id: template.id.to_string(),
                    name: template.name,
                    text: template.text,
                })
                .collect(),
            joined: archive
                .joined
                .iter()
                .map(|joined| JoinedV1 {
                    address: joined.address.to_string(),
                    main: joined.main.to_string(),
                })
                .collect(),
        }
    }

    /// The archive in the file; [`ExportFileError::Damaged`] for a bad
    /// address, key or enum value.
    pub(super) fn into_archive(self) -> Result<Archive, ExportFileError> {
        Ok(Archive {
            settings: self.settings.try_into()?,
            accounts: collect(self.accounts, AccountV1::try_into)?,
            contacts: collect(self.contacts, |contact| {
                Ok(ArchivedContact {
                    address: address(&contact.address)?,
                    name: contact.name,
                })
            })?,
            conversations: conversations_from_file(self.conversations, self.marked)?,
            drafts: collect(self.drafts, DraftV1::try_into)?,
            blocked: collect(self.blocked, |blocked| address(&blocked))?,
            confirmed: collect(self.confirmed, |confirmed| address(&confirmed))?,
            templates: collect(self.templates, |template| {
                Ok(Template {
                    id: template.id.parse().map_err(|_| ExportFileError::Damaged)?,
                    name: template.name,
                    text: template.text,
                })
            })?,
            joined: collect(self.joined, |joined| {
                Ok(JoinedAddress {
                    address: address(&joined.address)?,
                    main: address(&joined.main)?,
                })
            })?,
        })
    }
}

fn conversations_to_file(
    conversations: Vec<ArchivedConversation>,
) -> (Vec<ConversationV1>, Vec<MarkedV1>) {
    let (mut sorted, mut marked) = (Vec::new(), Vec::new());
    for conversation in conversations {
        let account = conversation.account.as_str().to_owned();
        let key = KeyV1::from(&conversation.key);
        let (pinned, muted) = (conversation.pinned, conversation.muted);
        let reminder = conversation.reminder.map(ReminderV1::from);
        let lock = conversation.lock.map(|lock| lock.as_str().to_owned());
        match conversation.category {
            Some(category) => sorted.push(ConversationV1 {
                account,
                key,
                category: category.as_str().to_owned(),
                pinned,
                muted,
                reminder,
                lock,
            }),
            None => marked.push(MarkedV1 {
                account,
                key,
                pinned,
                muted,
                reminder,
                lock,
            }),
        }
    }
    (sorted, marked)
}

fn conversations_from_file(
    sorted: Vec<ConversationV1>,
    marked: Vec<MarkedV1>,
) -> Result<Vec<ArchivedConversation>, ExportFileError> {
    let mut conversations = collect(sorted, |conversation| {
        Ok(ArchivedConversation {
            account: address(&conversation.account)?,
            key: conversation.key.try_into()?,
            category: Some(parsed(Category::parse(&conversation.category))?),
            pinned: conversation.pinned,
            muted: conversation.muted,
            reminder: conversation.reminder.map(Reminder::from),
            lock: lock(conversation.lock)?,
        })
    })?;
    conversations.extend(collect(marked, |conversation| {
        Ok(ArchivedConversation {
            account: address(&conversation.account)?,
            key: conversation.key.try_into()?,
            category: None,
            pinned: conversation.pinned,
            muted: conversation.muted,
            reminder: conversation.reminder.map(Reminder::from),
            lock: lock(conversation.lock)?,
        })
    })?);
    Ok(conversations)
}

fn lock(value: Option<String>) -> Result<Option<Lock>, ExportFileError> {
    value.map(|value| parsed(Lock::parse(&value))).transpose()
}

impl From<Settings> for SettingsV1 {
    fn from(settings: Settings) -> Self {
        Self {
            notification_content: settings.notifications.content.as_str().to_owned(),
            notify_chats: settings.notifications.chats,
            notify_other_mail: settings.notifications.other_mail,
            notify_newsletters: settings.notifications.newsletters,
            attachment_cache_bytes: settings.attachment_cache_bytes,
            undo_send: settings.undo_send,
            theme: settings.theme.as_str().to_owned(),
            light_theme: Some(settings.light_theme.as_str().to_owned()),
            dark_theme: Some(settings.dark_theme.as_str().to_owned()),
            accent: Some(settings.accent.as_str().to_owned()),
            own_accent: Some(settings.own_accent.to_string()),
            own_messages: Some(settings.own_messages.to_string()),
            language: settings.language.as_str().to_owned(),
            open_at_login: settings.open_at_login,
            skin_tone: Some(settings.skin_tone.as_str().to_owned()),
        }
    }
}

impl TryFrom<SettingsV1> for Settings {
    type Error = ExportFileError;

    fn try_from(settings: SettingsV1) -> Result<Self, Self::Error> {
        let default = Self::default();
        Ok(Self {
            notifications: NotificationSettings {
                content: parsed(NotificationContent::parse(&settings.notification_content))?,
                chats: settings.notify_chats,
                other_mail: settings.notify_other_mail,
                newsletters: settings.notify_newsletters,
            },
            attachment_cache_bytes: settings.attachment_cache_bytes,
            undo_send: settings.undo_send,
            theme: parsed(Theme::parse(&settings.theme))?,
            light_theme: later(settings.light_theme, LightTheme::parse, default.light_theme)?,
            dark_theme: later(settings.dark_theme, DarkTheme::parse, default.dark_theme)?,
            accent: later(settings.accent, Accent::parse, default.accent)?,
            own_accent: later(settings.own_accent, Rgb::parse, default.own_accent)?,
            own_messages: later(
                settings.own_messages,
                OwnMessages::parse,
                default.own_messages,
            )?,
            language: parsed(LanguageSetting::parse(&settings.language))?,
            open_at_login: settings.open_at_login,
            skin_tone: later(settings.skin_tone, SkinTone::parse, default.skin_tone)?,
            // Not in the file: the permission belongs to a Mac, and only the
            // switch may have macOS ask for it (ADR 0037).
            show_contacts: default.show_contacts,
        })
    }
}

impl From<ArchivedAccount> for AccountV1 {
    fn from(account: ArchivedAccount) -> Self {
        Self {
            address: account.address.as_str().to_owned(),
            display_name: account.display_name,
            provider: account.provider.as_str().to_owned(),
            imap: EndpointV1::from(account.imap),
            smtp: EndpointV1::from(account.smtp),
            login: account.login,
            aliases: account.aliases.iter().map(ToString::to_string).collect(),
            signature: account.signature,
            sign_in: account.sign_in.as_str().to_owned(),
            history_days: account.history_days,
            encryption_key: account.encryption_key,
        }
    }
}

impl TryFrom<AccountV1> for ArchivedAccount {
    type Error = ExportFileError;

    fn try_from(account: AccountV1) -> Result<Self, Self::Error> {
        Ok(Self {
            address: address(&account.address)?,
            display_name: account.display_name,
            provider: parsed(ProviderKind::parse(&account.provider))?,
            imap: account.imap.try_into()?,
            smtp: account.smtp.try_into()?,
            login: account.login,
            aliases: account
                .aliases
                .iter()
                .map(|alias| address(alias))
                .collect::<Result<_, _>>()?,
            signature: account.signature,
            sign_in: parsed(SignInKind::parse(&account.sign_in))?,
            history_days: account.history_days,
            encryption_key: account.encryption_key,
        })
    }
}

impl From<Endpoint> for EndpointV1 {
    fn from(endpoint: Endpoint) -> Self {
        Self {
            host: endpoint.host,
            port: endpoint.port,
            security: endpoint.security.as_str().to_owned(),
        }
    }
}

impl TryFrom<EndpointV1> for Endpoint {
    type Error = ExportFileError;

    fn try_from(endpoint: EndpointV1) -> Result<Self, Self::Error> {
        Ok(Self {
            host: endpoint.host,
            port: endpoint.port,
            security: parsed(Security::parse(&endpoint.security))?,
        })
    }
}

impl From<&ConversationKey> for KeyV1 {
    fn from(key: &ConversationKey) -> Self {
        Self {
            kind: key.kind_str().to_owned(),
            value: key.value().to_owned(),
        }
    }
}

impl TryFrom<KeyV1> for ConversationKey {
    type Error = ExportFileError;

    fn try_from(key: KeyV1) -> Result<Self, Self::Error> {
        parsed(Self::from_parts(&key.kind, &key.value))
    }
}

impl From<ArchivedDraft> for DraftV1 {
    fn from(draft: ArchivedDraft) -> Self {
        Self {
            account: draft.account.as_str().to_owned(),
            key: KeyV1::from(&draft.key),
            title: draft.title,
            body_text: draft.body_text,
            bcc: draft
                .bcc
                .into_iter()
                .map(|mailbox| ContactV1 {
                    address: mailbox.address.as_str().to_owned(),
                    name: mailbox.name,
                })
                .collect(),
            files: draft
                .files
                .into_iter()
                .map(|file| FileV1 {
                    file_name: file.file_name,
                    mime_type: file.mime_type,
                    content: file.content,
                })
                .collect(),
        }
    }
}

impl TryFrom<DraftV1> for ArchivedDraft {
    type Error = ExportFileError;

    fn try_from(draft: DraftV1) -> Result<Self, Self::Error> {
        Ok(Self {
            account: address(&draft.account)?,
            key: draft.key.try_into()?,
            title: draft.title,
            body_text: draft.body_text,
            bcc: collect(draft.bcc, |mailbox| {
                Ok(Mailbox::new(address(&mailbox.address)?, mailbox.name))
            })?,
            files: draft
                .files
                .into_iter()
                .map(|file| ArchivedFile {
                    file_name: file.file_name,
                    mime_type: file.mime_type,
                    content: file.content,
                })
                .collect(),
        })
    }
}

fn collect<T, U>(
    items: Vec<T>,
    convert: impl Fn(T) -> Result<U, ExportFileError>,
) -> Result<Vec<U>, ExportFileError> {
    items.into_iter().map(convert).collect()
}

fn address(text: &str) -> Result<EmailAddress, ExportFileError> {
    EmailAddress::parse(text).map_err(|_| ExportFileError::Damaged)
}

fn parsed<T>(value: Option<T>) -> Result<T, ExportFileError> {
    value.ok_or(ExportFileError::Damaged)
}

/// A value the first files did not have: `default` for them.
fn later<T>(
    value: Option<String>,
    parse: fn(&str) -> Option<T>,
    default: T,
) -> Result<T, ExportFileError> {
    value.map_or(Ok(default), |value| parsed(parse(&value)))
}

/// Bytes as one base64 string. Writing streams the encoding into the
/// output, so no second plaintext copy of a file is made.
mod base64_bytes {
    use base64::Engine as _;
    use base64::display::Base64Display;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&Base64Display::new(bytes, &STANDARD))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        STANDARD
            .decode(text)
            .map_err(|_| serde::de::Error::custom("bad base64"))
    }
}

/// A secret as one base64 string. The text read from a file is wiped, as
/// the decrypted file around it is.
mod base64_secret {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use pulse_core::Secret;
    use serde::{Deserialize, Deserializer, Serializer};
    use zeroize::Zeroizing;

    pub(super) fn serialize<S: Serializer>(
        secret: &Option<Secret>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match secret {
            Some(secret) => super::base64_bytes::serialize(secret.expose(), serializer),
            None => serializer.serialize_none(),
        }
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Secret>, D::Error> {
        let text = Option::<String>::deserialize(deserializer)?.map(Zeroizing::new);
        text.map(|text| STANDARD.decode(text.as_bytes()).map(Secret::new))
            .transpose()
            .map_err(|_| serde::de::Error::custom("bad base64"))
    }
}
