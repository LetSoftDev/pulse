//! Events of the page for tests that run without one: what the user does,
//! and elements that count how often they are given the keyboard focus.

use std::any::Any;
use std::cell::Cell;
use std::future::{Future, ready};
use std::pin::Pin;
use std::rc::Rc;

use dioxus::dioxus_core::{ElementId, NoOpMutations};
use dioxus::html::{HtmlEventConverter, MountedResult, RenderedElementBacking};
use dioxus::prelude::*;
use dioxus_html::{PlatformEventData, SerializedHtmlEventConverter, set_event_converter};

/// More elements than any page under test has.
const ELEMENTS: usize = 5_000;

/// Lets components take events that hold Dioxus' serialized data.
pub(crate) fn install() {
    set_event_converter(Box::new(Converter));
}

/// An event with `data`, as the page sends it.
pub(crate) fn event(data: impl Any, bubbles: bool) -> Event<dyn Any> {
    let data: Rc<dyn Any> = Rc::new(PlatformEventData::new(Box::new(data)));
    Event::new(data, bubbles)
}

/// Tells the elements of `dom` that they are on the page; the counter says
/// how often one of them was given the focus.
pub(crate) fn mount(dom: &VirtualDom) -> Rc<Cell<u32>> {
    install();
    let focused = Rc::new(Cell::new(0));
    for id in 1..ELEMENTS {
        let element = event(CountsFocus(focused.clone()), false);
        dom.runtime()
            .handle_event("mounted", element, ElementId(id));
    }
    focused
}

/// Lets a change be drawn, then its effects run, then their tasks.
pub(crate) fn settle(dom: &mut VirtualDom) {
    for _ in 0..3 {
        dom.process_events();
        dom.render_immediate(&mut NoOpMutations);
    }
}

/// An element that counts how often it is given the focus.
#[derive(Clone)]
pub(crate) struct CountsFocus(pub Rc<Cell<u32>>);

impl RenderedElementBacking for CountsFocus {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_focus(&self, _: bool) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        self.0.set(self.0.get() + 1);
        Box::pin(ready(Ok(())))
    }
}

/// Dioxus' converter of serialized events, which has none for mounted
/// elements. It is one for the whole process, so all tests share this one.
struct Converter;

macro_rules! as_serialized {
    ($($convert:ident: $data:ty,)*) => {
        $(fn $convert(&self, event: &PlatformEventData) -> $data {
            SerializedHtmlEventConverter.$convert(event)
        })*
    };
}

impl HtmlEventConverter for Converter {
    fn convert_mounted_data(&self, event: &PlatformEventData) -> MountedData {
        match event.downcast::<CountsFocus>() {
            Some(element) => MountedData::new(element.clone()),
            None => MountedData::from(()),
        }
    }

    as_serialized! {
        convert_animation_data: AnimationData,
        convert_cancel_data: CancelData,
        convert_clipboard_data: ClipboardData,
        convert_composition_data: CompositionData,
        convert_drag_data: DragData,
        convert_focus_data: FocusData,
        convert_form_data: FormData,
        convert_image_data: ImageData,
        convert_keyboard_data: KeyboardData,
        convert_media_data: MediaData,
        convert_mouse_data: MouseData,
        convert_pointer_data: PointerData,
        convert_resize_data: ResizeData,
        convert_scroll_data: ScrollData,
        convert_selection_data: SelectionData,
        convert_toggle_data: ToggleData,
        convert_touch_data: TouchData,
        convert_transition_data: TransitionData,
        convert_visible_data: VisibleData,
        convert_wheel_data: WheelData,
    }
}
