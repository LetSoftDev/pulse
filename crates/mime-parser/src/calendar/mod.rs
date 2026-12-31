//! Calendar files (iCalendar, RFC 5545) as invitations (ADR 0035).

mod copy;
mod invitation;
mod lines;
mod time;
mod zone;

pub use invitation::read_invitation;
