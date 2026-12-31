//! View logic: plain functions from the facade's DTOs to what the
//! components show, tested without a renderer.

pub mod account_form;
mod account_servers;
pub mod accounts;
pub mod address_choice;
pub mod addresses;
pub mod authors;
pub mod blocked;
pub mod chat_menu;
pub mod chat_rows;
pub mod chat_search;
pub mod codes;
pub mod colour_picker;
pub mod composer;
pub mod encryption;
pub mod export;
pub mod file_list;
pub mod files;
pub mod format;
pub mod forward;
pub mod history;
pub mod hsv;
pub mod image_senders;
pub mod join;
pub mod key_check;
pub mod keys;
mod linear;
pub mod lock;
pub mod meetings;
pub mod names;
pub mod neighbour;
pub mod original;
pub mod other_addresses;
pub mod own_picker;
pub mod pages;
pub mod people;
pub mod photos;
pub mod picked;
pub mod read_marks;
pub mod recipients;
pub mod refresh;
pub mod remind;
pub mod removal;
pub mod scrolling;
pub mod search;
pub mod search_filters;
pub mod send_later;
pub mod settings;
pub mod shades;
pub mod subjects;
pub mod timeline;
pub mod unsubscribe;
pub mod uploads;
pub mod when;

#[cfg(test)]
pub(crate) mod test_support;
