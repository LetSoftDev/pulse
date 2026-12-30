//! The words that decide whether a number is a sign-in code. In some lists a
//! word only has to begin like that; in those of [`Word::is_one_of`] an
//! English one may be a plural, and a Russian one has any ending.
//!
//! [`Word::is_one_of`]: super::text::Word::is_one_of

/// The code itself.
pub(super) const CODE: &[&str] = &[
    "code",
    "passcode",
    "otp",
    "pin",
    "pin-code",
    "код",
    "кода",
    "коду",
    "кодом",
    "коде",
    "пин",
    "пин-код",
    "пинкод",
    "код-пароль",
];

/// A code too, if it is for once.
pub(super) const PASSWORD: &[&str] = &["password", "пароль", "пароля", "паролем"];

/// How words begin that make a password one for once.
pub(super) const ONCE: &[&str] = &[
    "one-time",
    "single-use",
    "temporary",
    "одноразов",
    "временн",
];

/// The same in two words.
pub(super) const ONCE_PAIRS: &[(&str, &str)] = &[("one", "time"), ("single", "use")];

/// How words begin that say what the code is for.
pub(super) const SIGN_IN: &[&str] = &[
    "2fa",
    "activat",
    "authenticat",
    "log-in",
    "login",
    "logon",
    "one-time",
    "otp",
    "passcode",
    "password",
    "security",
    "sign-in",
    "sign-on",
    "sign-up",
    "signin",
    "signup",
    "single-use",
    "two-factor",
    "verif",
    "авториз",
    "активац",
    "безопасн",
    "верифик",
    "войти",
    "вход",
    "двухфактор",
    "одноразов",
    "парол",
    "провероч",
    "проверк",
    "сброс",
    "reset",
    "регистрац",
];

/// Of this only bookings and payments speak as well.
pub(super) const CONFIRM: &[&str] = &["confirm", "подтвер"];

/// The same in two words: *sign in*, *logging on*.
pub(super) const SIGN: &[&str] = &["sign", "signed", "signing", "log", "logged", "logging"];
/// The second of them.
pub(super) const IN: &[&str] = &["in", "on", "up"];

/// What may stand right before the code's word besides what it is for and
/// the name of a site. Any other word may say that it is another code: *exit
/// code*, *dress code*.
pub(super) const BEFORE_CODE: &[&str] = &[
    "a",
    "access",
    "an",
    "enter",
    "following",
    "id",
    "is",
    "my",
    "numeric",
    "reset",
    "secret",
    "temporary",
    "the",
    "this",
    "unique",
    "use",
    "using",
    "with",
    "your",
];

/// How the word after *код* may begin, for the same reason: *код домофона*.
pub(super) const AFTER_CODE: &[&str] = &[
    "в",
    "доступа",
    "для",
    "действ",
    "из",
    "на",
    "ниже",
    "от",
    "по",
    "чтобы",
    "вручную",
];

/// Words that make every number near them something else.
pub(super) const SOMETHING_ELSE: &[&str] = &[
    "appointment",
    "area",
    "backup",
    "barcode",
    "booking",
    "branch",
    "build",
    "checkout",
    "counter",
    "country",
    "coupon",
    "courier",
    "deliver",
    "delivery",
    "discount",
    "door",
    "error",
    "exit",
    "exited",
    "failed",
    "fault",
    "flight",
    "gate",
    "gift",
    "http",
    "invite",
    "invitation",
    "invoice",
    "itinerary",
    "licence",
    "license",
    "locker",
    "offer",
    "order",
    "parcel",
    "parking",
    "pickup",
    "postal",
    "product",
    "promo",
    "qr",
    "receipt",
    "redeem",
    "redemption",
    "referral",
    "reservation",
    "sale",
    "shipment",
    "sku",
    "sort",
    "source",
    "status",
    "student",
    "swift",
    "table",
    "tax",
    "ticket",
    "tracking",
    "vote",
    "voucher",
    "zip",
    "акци",
    "билет",
    "клиентск",
    "выполнен",
    "брон",
    "вручени",
    "выдач",
    "дверь",
    "домофон",
    "достав",
    "заказ",
    "индекс",
    "касс",
    "корзин",
    "купон",
    "курьер",
    "накладн",
    "замок",
    "оплат",
    "отправлени",
    "ошибк",
    "подар",
    "покаж",
    "подраздел",
    "подъезд",
    "получени",
    "посылк",
    "почтов",
    "промо",
    "резервн",
    "рейс",
    "скид",
    "товар",
    "трек",
];

/// A word right before a number that is no code: whose number it is, where
/// something went, or a price.
pub(super) const LABELS: &[&str] = &[
    "account",
    "acct",
    "address",
    "card",
    "case",
    "client",
    "customer",
    "device",
    "ending",
    "id",
    "ip",
    "member",
    "number",
    "order",
    "phone",
    "port",
    "ref",
    "reference",
    "request",
    "support",
    "ticket",
    "адрес",
    "аккаунт",
    "договор",
    "заказ",
    "заявк",
    "индекс",
    "карт",
    "клиент",
    "номер",
    "обращени",
    "поддержк",
    "счет",
    "счёт",
    "телефон",
    "устройств",
];

/// The same, whole words.
pub(super) const LABEL_WORDS: &[&str] = &[
    "#", "№", "no", "nr", "at", "by", "from", "of", "on", "to", "until", "в", "до", "к", "на",
    "от", "с", "$", "€", "£", "₽", "₴", "₸", "₹", "eur", "gbp", "rub", "usd", "byn", "pln", "chf",
    "uah", "kzt",
];

/// A word right after a number that counts something.
pub(super) const UNITS: &[&str] = &[
    "$",
    "€",
    "£",
    "₽",
    "₴",
    "₸",
    "₹",
    "%",
    "eur",
    "gbp",
    "rub",
    "usd",
    "byn",
    "pln",
    "chf",
    "uah",
    "kzt",
    "р",
    "грн",
    "тенге",
    "тг",
    "point",
    "hour",
    "minute",
    "second",
    "day",
    "line",
    "character",
];

/// How such a word begins in Russian.
pub(super) const UNITS_BEGIN: &[&str] = &["балл", "бонус", "дней", "минут", "руб", "секунд", "час"];

/// Words that ask to type what follows.
pub(super) const TYPE_IN: &[&str] = &[
    "enter",
    "type",
    "use",
    "введи",
    "введите",
    "используй",
    "используйте",
    "укажите",
];

/// Whose code it is, or which: `482913 is your code`.
pub(super) const YOUR: &[&str] = &["your", "the", "a", "an", "ваш", "твой", "это"];

/// After one of [`ELSEWHERE`]: it did come with this mail.
pub(super) const THIS_MAIL: &[&str] = &["this", "этого", "письма"];

/// The code came another way, not with this mail.
pub(super) const ELSEWHERE: &[&str] = &[
    "from",
    "via",
    "by",
    "sent",
    "sms",
    "text",
    "texted",
    "above",
    "из",
    "смс",
    "sms-код",
    "отправили",
    "отправлен",
    "выслали",
    "прислали",
    "придёт",
    "придет",
    "выше",
];

/// What may stand between the word for the code and the number without
/// leading to it: *код для входа 482913*.
pub(super) const FOR: &[&str] = &["для"];

/// Ways to say that a code is to be kept secret, which says what it is for.
pub(super) const NOT: &[&str] = &["don't", "don’t", "never", "not"];
/// The word after them.
pub(super) const SHARE: &[&str] = &["share"];
/// The same in one word.
pub(super) const NOBODY: &[&str] = &["никому"];

/// The user is to send the number somewhere.
pub(super) const SEND: &[&str] = &["text", "send", "отправьте"];

/// Kinds of code that are not for signing in, if right before that word.
pub(super) const OTHER_CODES: &[&str] = &["customer", "member", "recovery", "support"];

/// After a number to be typed: it is a name, or not all there is.
pub(super) const AS_WELL: &[&str] = &["and", "и"];

/// Words that lead to the next line.
pub(super) const HERE: &[&str] = &[
    "below",
    "following",
    "here",
    "here's",
    "here’s",
    "ниже",
    "вот",
];
