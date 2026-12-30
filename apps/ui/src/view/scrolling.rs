//! How far to scroll.

use std::ops::Range;

/// How far a list that shows the heights `shown` has to scroll until all of
/// `row` is seen: down if positive, not at all if it is seen already.
#[must_use]
pub fn out_of_sight(row: Range<f64>, shown: Range<f64>) -> f64 {
    if row.start < shown.start {
        row.start - shown.start
    } else {
        (row.end - shown.end).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_in_sight_stays_where_it_is() {
        assert_eq!(out_of_sight(100.0..170.0, 100.0..500.0), 0.0);
        assert_eq!(out_of_sight(430.0..500.0, 100.0..500.0), 0.0);
        assert_eq!(out_of_sight(480.0..550.0, 100.0..500.0), 50.0);
        assert_eq!(out_of_sight(60.0..130.0, 100.0..500.0), -40.0);
    }
}
