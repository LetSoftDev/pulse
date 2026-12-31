//! Scrolling a list to a row that is out of sight.

use std::rc::Rc;

use dioxus::html::ScrollBehavior;
use dioxus::html::geometry::PixelsVector2D;
use dioxus::prelude::*;

use crate::view::scrolling::out_of_sight;

/// Scrolls `list` only so far that `row` is seen. Measured here, since Dioxus
/// 0.7 loses the option of `scrollIntoView` that leaves a row in sight alone.
pub(crate) async fn scroll_into_sight(row: Rc<MountedData>, list: Rc<MountedData>) {
    // Best effort: a renderer that cannot measure leaves the list.
    let (Ok(row), Ok(shown), Ok(offset)) = (
        row.get_client_rect().await,
        list.get_client_rect().await,
        list.get_scroll_offset().await,
    ) else {
        return;
    };
    let missing = out_of_sight(row.y_range(), shown.y_range());
    if missing != 0.0 {
        let to = PixelsVector2D::new(offset.x, offset.y + missing);
        let _ = list.scroll(to, ScrollBehavior::Instant).await;
    }
}
