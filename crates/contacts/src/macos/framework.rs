//! The part of Apple's Contacts framework that Pulse uses.
//!
//! **One of the three files in the workspace with `unsafe`** (ADR 0037,
//! ENGINEERING §5; `crates/notifications/tests/unsafe_stays_here.rs` checks
//! it): the framework is Objective-C, and the compiler cannot check that the
//! classes and methods below are declared as Apple declares them. Keep the file
//! to these declarations and the few calls of them; no method that changes a
//! contact belongs here.

use std::panic::AssertUnwindSafe;
use std::sync::{Mutex, PoisonError};

use block2::{DynBlock, RcBlock};
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{AnyThread, extern_class, extern_methods};
use objc2_foundation::{NSArray, NSBundle, NSData, NSEnumerator, NSError, NSString};
use tokio::sync::oneshot;

/// `CNEntityTypeContacts`: the only kind there is.
const CONTACTS: isize = 0;
/// `CNContactFormatterStyleFullName`.
const FULL_NAME: isize = 0;
/// What is read besides the name: the values of `CNContactEmailAddressesKey`
/// and `CNContactThumbnailImageDataKey`, which are named as the properties.
const KEYS: [&str; 2] = ["emailAddresses", "thumbnailImageData"];

extern_class!(
    // SAFETY: a direct subclass of `NSObject`.
    #[unsafe(super(NSObject))]
    #[name = "CNContactStore"]
    struct Store;
);

impl Store {
    extern_methods!(
        // SAFETY: `NSObject`'s `new`; Apple documents it as the way to make one.
        #[unsafe(method(new))]
        fn new() -> Retained<Self>;

        // SAFETY: takes and returns an `NSInteger`.
        #[unsafe(method(authorizationStatusForEntityType:))]
        fn status(entity: isize) -> isize;

        // SAFETY: the block has the declared type. macOS calls it on a queue of
        // its own, so what it holds must be `Send`: see `ask`, the only caller.
        #[unsafe(method(requestAccessForEntityType:completionHandler:))]
        fn request_access(&self, entity: isize, done: &DynBlock<dyn Fn(Bool, *mut NSError)>);

        // SAFETY: the declared types; `nil` means there is an error.
        #[unsafe(method(enumeratorForContactFetchRequest:error:_))]
        fn fetch(&self, request: &Request) -> Result<Retained<Fetched>, Retained<NSError>>;
    );
}

extern_class!(
    // SAFETY: a direct subclass of `NSObject`, as far as it is used here.
    #[unsafe(super(NSObject))]
    #[name = "CNContactFetchRequest"]
    struct Request;
);

impl Request {
    extern_methods!(
        // SAFETY: the class's initializer; the array holds key descriptors,
        // which strings are too.
        #[unsafe(method(initWithKeysToFetch:))]
        #[unsafe(method_family = init)]
        fn init(this: Allocated<Self>, keys: &NSArray<AnyObject>) -> Retained<Self>;
    );
}

extern_class!(
    // SAFETY: a direct subclass of `NSObject`.
    #[unsafe(super(NSObject))]
    #[name = "CNFetchResult"]
    struct Fetched;
);

impl Fetched {
    extern_methods!(
        // SAFETY: that of `Store::fetch`, the only way to get one here, is an
        // enumerator of contacts.
        #[unsafe(method(value))]
        fn contacts(&self) -> Retained<NSEnumerator<Contact>>;
    );
}

extern_class!(
    // SAFETY: a direct subclass of `NSObject`.
    #[unsafe(super(NSObject))]
    #[name = "CNContact"]
    struct Contact;
);

// Reading what was not asked for raises an exception: every property here is
// among `KEYS`.
impl Contact {
    extern_methods!(
        // SAFETY: a property of this type.
        #[unsafe(method(emailAddresses))]
        fn emails(&self) -> Retained<NSArray<Labeled>>;

        // SAFETY: a nullable property of this type.
        #[unsafe(method(thumbnailImageData))]
        fn thumbnail(&self) -> Option<Retained<NSData>>;
    );
}

extern_class!(
    // SAFETY: a direct subclass of `NSObject`.
    #[unsafe(super(NSObject))]
    #[name = "CNLabeledValue"]
    struct Labeled;
);

impl Labeled {
    extern_methods!(
        // SAFETY: the value of an email address is a string; there are no
        // others here.
        #[unsafe(method(value))]
        fn value(&self) -> Retained<NSString>;
    );
}

extern_class!(
    // SAFETY: inherits from `NSObject` (through `NSFormatter`).
    #[unsafe(super(NSObject))]
    #[name = "CNContactFormatter"]
    struct Formatter;
);

impl Formatter {
    extern_methods!(
        // SAFETY: the declared types; the result is nullable.
        #[unsafe(method(stringFromContact:style:))]
        fn name(contact: &Contact, style: isize) -> Option<Retained<NSString>>;

        // SAFETY: returns an object that is a key descriptor.
        #[unsafe(method(descriptorForRequiredKeysForStyle:))]
        fn keys(style: isize) -> Retained<AnyObject>;
    );
}

/// What the user said about their contacts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    /// Nothing yet.
    NotAsked,
    /// Pulse may read them.
    Allowed,
    /// It may not: the user or whoever manages the Mac said so.
    Refused,
}

/// What a card holds. No `Debug`: it is a person.
pub(super) struct Card {
    /// The whole name, in the order of its language; a company's for a card
    /// without one.
    pub name: Option<String>,
    /// The email addresses, as typed.
    pub emails: Vec<String>,
    /// The small copy of the photo that macOS keeps.
    pub photo: Option<Vec<u8>>,
}

/// Why there are no cards. macOS's own words are left out: they may quote one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failed {
    /// The code macOS gave.
    Code(isize),
    /// It gave up in the middle.
    Exception,
}

/// Whether this program says why it wants the contacts. macOS ends one that
/// asks and does not.
pub(super) fn may_ask() -> bool {
    let key = NSString::from_str("NSContactsUsageDescription");
    let reason = NSBundle::mainBundle().objectForInfoDictionaryKey(&key);
    reason.is_some()
}

/// What the user said so far.
pub(super) fn access() -> Access {
    access_of(Store::status(CONTACTS))
}

fn access_of(status: isize) -> Access {
    match status {
        0 => Access::NotAsked,
        // `CNAuthorizationStatusAuthorized`.
        3 => Access::Allowed,
        _ => Access::Refused,
    }
}

/// Has macOS ask the user, and gives `answer` what they say. Only if
/// [`may_ask`].
pub(super) fn ask(answer: oneshot::Sender<bool>) {
    let store = Store::new();
    let answer = Mutex::new(Some(answer));
    let kept = store.clone();
    // Called on another thread. The sender is `Send`, and a store may be used
    // and released on any thread.
    let done = RcBlock::new(move |allowed: Bool, _: *mut NSError| {
        // The question needs its store until now.
        let _ = &kept;
        let answer = answer.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(answer) = answer {
            // Nobody waits any more: Pulse is quitting.
            let _ = answer.send(allowed.as_bool());
        }
    });
    store.request_access(CONTACTS, &done);
}

/// Every card. Takes a while with many.
///
/// Going through them, macOS reports an error by an Objective-C exception,
/// which would end Pulse if nobody caught it.
pub(super) fn cards() -> Result<Vec<Card>, Failed> {
    autoreleasepool(|_| {
        let read = objc2::exception::catch(AssertUnwindSafe(read_cards));
        read.unwrap_or(Err(Failed::Exception))
    })
}

fn read_cards() -> Result<Vec<Card>, Failed> {
    let mut keys = vec![Formatter::keys(FULL_NAME)];
    keys.extend(KEYS.map(|key| {
        let key = NSString::from_str(key);
        Retained::into_super(Retained::into_super(key))
    }));
    let request = Request::init(Request::alloc(), &NSArray::from_retained_slice(&keys));
    // Kept until the last card is read.
    let store = Store::new();
    let found = store.fetch(&request);
    let contacts = found
        .map_err(|error| Failed::Code(error.code()))?
        .contacts();
    // A pool for each: what a card leaves behind does not pile up.
    let next = || autoreleasepool(|_| contacts.nextObject().map(|contact| card(&contact)));
    let cards = std::iter::from_fn(next).collect();
    drop(store);
    Ok(cards)
}

fn card(contact: &Contact) -> Card {
    let emails = contact.emails().to_vec();
    Card {
        name: Formatter::name(contact, FULL_NAME).map(|name| name.to_string()),
        emails: emails
            .iter()
            .map(|email| email.value().to_string())
            .collect(),
        photo: contact.thumbnail().map(|photo| photo.to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Contacts made up here, in memory; the user's own are never touched.
    extern_class!(
        // SAFETY: its superclasses.
        #[unsafe(super(Contact, NSObject))]
        #[name = "CNMutableContact"]
        struct MadeUp;
    );

    impl MadeUp {
        extern_methods!(
            // SAFETY: `NSObject`'s `new`.
            #[unsafe(method(new))]
            fn new() -> Retained<Self>;

            // SAFETY: a property of this type, like the next ones.
            #[unsafe(method(setGivenName:))]
            fn set_given_name(&self, name: &NSString);

            // SAFETY: as above.
            #[unsafe(method(setFamilyName:))]
            fn set_family_name(&self, name: &NSString);

            // SAFETY: as above.
            #[unsafe(method(setOrganizationName:))]
            fn set_company(&self, name: &NSString);

            // SAFETY: as above.
            #[unsafe(method(setEmailAddresses:))]
            fn set_emails(&self, emails: &NSArray<Labeled>);

            // SAFETY: takes the name of a property.
            #[unsafe(method(isKeyAvailable:))]
            fn has(&self, key: &NSString) -> bool;
        );
    }

    impl Labeled {
        extern_methods!(
            // SAFETY: the declared types; the value may be a string.
            #[unsafe(method(labeledValueWithLabel:value:))]
            fn with(label: Option<&NSString>, value: &NSString) -> Retained<Self>;
        );
    }

    #[test]
    fn a_card_has_the_whole_name_and_every_address() {
        let anna = MadeUp::new();
        anna.set_given_name(&NSString::from_str("Anna"));
        anna.set_family_name(&NSString::from_str("Weber"));
        let emails = ["anna@home.example", "anna@work.example"];
        let labeled = emails.map(|email| Labeled::with(None, &NSString::from_str(email)));
        anna.set_emails(&NSArray::from_retained_slice(&labeled));
        let read = card(&anna);
        assert_eq!(read.name.as_deref(), Some("Anna Weber"));
        assert_eq!(read.emails, emails);
        assert!(read.photo.is_none());
    }

    #[test]
    fn a_company_has_its_name_and_an_empty_card_has_none() {
        let shop = MadeUp::new();
        assert!(card(&shop).name.is_none());
        shop.set_company(&NSString::from_str("Pulse Shop"));
        assert_eq!(card(&shop).name.as_deref(), Some("Pulse Shop"));
    }

    /// Asking for a key macOS does not know raises an exception.
    #[test]
    fn the_keys_that_are_read_exist() {
        let made_up = MadeUp::new();
        for key in KEYS {
            assert!(made_up.has(&NSString::from_str(key)), "{key}");
        }
    }

    #[test]
    fn only_a_yes_is_a_yes() {
        let known = [0, 1, 2, 3, 99].map(access_of);
        let (no, yes) = (Access::Refused, Access::Allowed);
        assert_eq!(known, [Access::NotAsked, no, no, yes, no]);
    }
}
