//! The *Files* tab: files by month, newest first.

use jiff::tz::TimeZone;
use pulse_core::model::{Direction, PeopleBook};
use pulse_core::views::{FileItem, FileKind};
use pulse_core::{AttachmentId, ConversationId, MessageId, Timestamp};

use super::files::type_badge;
use super::format::{file_size, local, recent_day};
use crate::i18n::Strings;

/// The choices above the list, in the order of [`kind_names`].
pub const KINDS: [Option<FileKind>; 3] = [None, Some(FileKind::Photos), Some(FileKind::Documents)];

/// What the user reads for each of [`KINDS`].
#[must_use]
pub fn kind_names(s: &Strings) -> Vec<String> {
    [s.files_all, s.files_photos, s.files_documents]
        .map(str::to_owned)
        .to_vec()
}

/// A file's row. No `Debug`: it holds file names and names of people.
#[derive(Clone, PartialEq, Eq)]
pub struct FileRowView {
    /// The attachment, to open or save it.
    pub id: AttachmentId,
    /// Its message and that one's chat, to show it there.
    pub message: (ConversationId, MessageId),
    /// The file name.
    pub name: String,
    /// The type on its tile.
    pub badge: String,
    /// `Anna, 2 Dec, 1.2 MB`.
    pub about: String,
}

/// The files of one month. No `Debug`, like [`FileRowView`].
#[derive(Clone, PartialEq, Eq)]
pub struct FileMonth {
    /// `December`, with the year when it is not this year's.
    pub title: String,
    /// Its files, newest first.
    pub files: Vec<FileRowView>,
}

/// `files`, newest first, by the month of their messages.
#[must_use]
pub fn file_months(
    files: &[FileItem],
    book: &PeopleBook,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> Vec<FileMonth> {
    files
        .chunk_by(|a, b| month(a.file.date, tz) == month(b.file.date, tz))
        .map(|files| FileMonth {
            title: month_title(files[0].file.date, now, tz, s),
            files: files
                .iter()
                .map(|item| row(item, book, now, tz, s))
                .collect(),
        })
        .collect()
}

fn row(
    item: &FileItem,
    book: &PeopleBook,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> FileRowView {
    let meta = &item.file.meta;
    let from = match item.direction {
        Direction::Outgoing => s.you,
        Direction::Incoming => book.display_name(&item.from),
    };
    let day = recent_day(item.file.date, now, tz, s);
    FileRowView {
        id: item.file.id,
        message: (item.conversation_id, item.message_id),
        name: meta.file_name.clone(),
        badge: type_badge(&meta.file_name, s),
        about: format!("{from}, {day}, {}", file_size(meta.size, s)),
    }
}

/// Year and month (from 1).
fn month(at: Timestamp, tz: &TimeZone) -> (i16, i8) {
    let day = local(at, tz).date();
    (day.year(), day.month())
}

fn month_title(at: Timestamp, now: Timestamp, tz: &TimeZone, s: &Strings) -> String {
    let (year, number) = month(at, tz);
    let name = s.months_long[usize::try_from(number - 1).unwrap_or(0)];
    if year == month(now, tz).0 {
        name.to_owned()
    } else {
        format!("{name} {year}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{EN, RU};
    use crate::preview::fixtures::{NOW, at, file_item, zone};

    #[test]
    fn files_are_grouped_by_month() {
        let files = [
            file_item("plan.pdf", "Anna", Direction::Incoming, at(0, 9, 0)),
            file_item("sofa.jpg", "Me", Direction::Outgoing, at(-14, 9, 0)),
            file_item("old.pdf", "", Direction::Incoming, at(-20, 9, 0)),
            file_item("older.pdf", "Anna", Direction::Incoming, at(-385, 9, 0)),
        ];
        let months = file_months(&files, &PeopleBook::default(), NOW, &zone(), &EN);
        let titles: Vec<_> = months.iter().map(|month| month.title.as_str()).collect();
        assert_eq!(titles, ["December", "November", "November 2025"]);
        let about = |month: usize, file: usize| months[month].files[file].about.as_str();
        assert_eq!(about(0, 0), "Anna, Today, 184 KB");
        assert_eq!(about(0, 1), "You, 2 Dec, 184 KB");
        assert_eq!(about(1, 0), "sender@pulse.example, 26 Nov, 184 KB");
        assert_eq!(months[0].files[1].badge, "JPG");
        let russian = file_months(&files, &PeopleBook::default(), NOW, &zone(), &RU);
        assert_eq!(russian[2].title, "Ноябрь 2025");
    }
}
