//! Plural forms.

/// Which form a Russian count takes: 1, 21, 31… `One`; 2–4, 22–24…
/// `Few`; everything else (0, 5–20, 11–14, 25…) `Many`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RussianPlural {
    /// один файл
    One,
    /// два файла
    Few,
    /// пять файлов
    Many,
}

/// The Russian plural form of `n`.
#[must_use]
pub const fn russian_plural(n: u32) -> RussianPlural {
    let (last, last_two) = (n % 10, n % 100);
    if last == 1 && last_two != 11 {
        RussianPlural::One
    } else if last >= 2 && last <= 4 && !(last_two >= 12 && last_two <= 14) {
        RussianPlural::Few
    } else {
        RussianPlural::Many
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_plural_forms() {
        use RussianPlural::{Few, Many, One};
        for (n, form) in [
            (0, Many),
            (1, One),
            (2, Few),
            (4, Few),
            (5, Many),
            (11, Many),
            (12, Many),
            (14, Many),
            (20, Many),
            (21, One),
            (22, Few),
            (101, One),
            (111, Many),
            (112, Many),
            (114, Many),
            (122, Few),
        ] {
            assert_eq!(russian_plural(n), form, "{n}");
        }
    }
}
