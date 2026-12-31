//! Printing a message (ADR 0014, "Printing"): a web view of its own, out of
//! sight in the window, that runs no scripts and keeps nothing on disk.
//! macOS's print sheet prints it or saves it as a PDF.

use std::cell::{Cell, RefCell};
use std::io;
use std::sync::Arc;
use std::time::Duration;

use dioxus_desktop::DesktopContext;
use futures_util::FutureExt as _;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use pulse_ui::app::Print;
use tokio::sync::{mpsc, oneshot};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{
    PageLoadEvent, PrintMargin, PrintOptions, Rect, WebView, WebViewBuilder, WebViewExtMacOS as _,
};

use crate::main_window;

/// How long a page may load: a picture whose server does not answer is
/// left out.
const LOAD_LIMIT: Duration = Duration::from_secs(10);

/// The margins of the paper in points, 15 mm.
const MARGIN: f32 = 42.0;

/// Where the view is, left of everything the window shows. It is hidden, too:
/// neither VoiceOver nor the Tab key finds the message there.
const OUT_OF_SIGHT: LogicalPosition<f64> = LogicalPosition::new(-5000.0, 0.0);

/// The size of the view. The paper decides how the page is laid out.
const SIZE: LogicalSize<f64> = LogicalSize::new(800.0, 1000.0);

/// How many pages are kept. macOS prints on after the sheet has closed and
/// does not say when it is done, so the page before stays for one more.
const KEPT: usize = 2;

/// A document in a view of its own.
struct Page {
    number: u64,
    view: WebView,
}

thread_local! {
    /// The pages printed last, the newest at the end.
    static PAGES: RefCell<Vec<Page>> = const { RefCell::new(Vec::new()) };
    /// The number of the newest page.
    static NEWEST: Cell<u64> = const { Cell::new(0) };
}

/// Shows the print sheet for a document. It does nothing while the window has
/// a sheet, for printing or for choosing files, is closed or locked; a document asked
/// for while another still loads takes its place.
pub fn print() -> Print {
    Arc::new(|document| {
        async move {
            let (loaded, mut page) = mpsc::unbounded_channel();
            let Some(number) = on_main(move || load(document, loaded)).await? else {
                return Ok(());
            };
            // Past the limit it is printed as far as it is there.
            let _ = tokio::time::timeout(LOAD_LIMIT, page.recv()).await;
            on_main(move || show_sheet(number)).await
        }
        .boxed()
    })
}

/// Lets go of the pages, before WebKit's folders are deleted. Only on the main
/// thread.
pub fn forget_pages() {
    PAGES.take();
}

/// Runs `work` on the main thread and waits for what it returns.
async fn on_main<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    let (done, outcome) = oneshot::channel();
    main_window::on_main(move || {
        let _ = done.send(work());
    });
    outcome.await.map_err(io::Error::other)?
}

/// Loads `document` into a view of its own; `loaded` hears when it is there.
/// Its number, or `None` where no sheet can be shown.
fn load(document: String, loaded: mpsc::UnboundedSender<()>) -> io::Result<Option<u64>> {
    if !may_show_a_sheet() {
        return Ok(None);
    }
    let window = window()?;
    let view = WebViewBuilder::new()
        .with_javascript_disabled()
        // Its pictures and their servers' cookies stay in memory.
        .with_incognito(true)
        .with_visible(false)
        .with_bounds(Rect {
            position: OUT_OF_SIGHT.into(),
            size: SIZE.into(),
        })
        // Only the document itself, which is loaded without an address.
        .with_navigation_handler(|url| url == "about:blank")
        .with_download_started_handler(|_, _| false)
        .with_on_page_load_handler(move |event, _| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = loaded.send(());
            }
        })
        .with_html(document)
        .build_as_child(&window.window)
        .map_err(io::Error::other)?;
    let number = NEWEST.get() + 1;
    NEWEST.set(number);
    PAGES.with_borrow_mut(|pages| {
        while pages.len() >= KEPT {
            pages.remove(0);
        }
        pages.push(Page { number, view });
    });
    Ok(Some(number))
}

fn show_sheet(number: u64) -> io::Result<()> {
    // Another document took its place, or the user closed the window, or locked it.
    if number != NEWEST.get() || !may_show_a_sheet() {
        return Ok(());
    }
    // `wry` needs the window the view is in.
    window()?;
    let margins = PrintMargin {
        top: MARGIN,
        right: MARGIN,
        bottom: MARGIN,
        left: MARGIN,
    };
    PAGES.with_borrow(|pages| {
        let page = pages.last().filter(|page| page.number == number);
        let page = page.ok_or(io::ErrorKind::NotFound)?;
        page.view
            .print_with_options(&PrintOptions { margins })
            .map_err(io::Error::other)
    })
}

fn window() -> io::Result<DesktopContext> {
    main_window::window().ok_or_else(|| io::Error::other("the window is gone"))
}

/// A sheet on a closed window would wait unseen, and one on a locked Pulse shows
/// mail.
fn may_show_a_sheet() -> bool {
    main_window::is_visible() && !main_window::is_locked() && !a_sheet_is_open()
}

/// Whether a window of Pulse has a sheet, as printing and choosing files do.
fn a_sheet_is_open() -> bool {
    MainThreadMarker::new().is_some_and(|main_thread| {
        let windows = NSApplication::sharedApplication(main_thread).windows();
        windows
            .iter()
            .any(|window| window.attachedSheet().is_some())
    })
}
