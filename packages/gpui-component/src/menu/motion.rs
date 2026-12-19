//! GXboard menu motion. The positioner measures the final surface, including
//! when it flips to the other side of the trigger at a window edge.
use gpui::{
    Anchor, AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, Point, Window, point, px,
};
use gpui_base::{Transition, motion::Presence};
use std::time::Duration;

pub(super) fn transition(ms: u64, window: &Window) -> Transition {
    let duration = if window.last_input_was_keyboard() {
        Duration::ZERO
    } else {
        Duration::from_millis(ms)
    };
    Transition::new(duration).ease(|t| 1. - (1. - t).powi(4))
}

pub(super) fn visibility(closing: bool, window: &mut Window, cx: &mut App) -> f32 {
    Presence::new("menu-surface", !closing)
        .transition(transition(if closing { 100 } else { 160 }, window))
        .sample(window, cx)
        .progress
}

pub(super) struct Slide {
    pub child: AnyElement,
    pub origin: Point<Pixels>,
    pub horizontal: bool,
    pub visibility: f32,
}

impl Element for Slide {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let shift = px((4. * (1. - self.visibility)).round());
        let offset = if self.horizontal {
            point(
                if bounds.center().x > self.origin.x {
                    -shift
                } else {
                    shift
                },
                px(0.),
            )
        } else {
            point(
                px(0.),
                if bounds.center().y > self.origin.y {
                    -shift
                } else {
                    shift
                },
            )
        };
        window.with_element_offset(offset, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

pub(super) fn placement(
    anchor: Anchor,
    height: Pixels,
    above: Pixels,
    below: Pixels,
) -> (Anchor, Option<Pixels>) {
    use Anchor::*;
    let (down, up) = match anchor {
        TopLeft | BottomLeft => (TopLeft, BottomLeft),
        TopRight | BottomRight => (TopRight, BottomRight),
        TopCenter | BottomCenter => (TopCenter, BottomCenter),
        _ => return (anchor, None),
    };
    let upward = if anchor == up {
        height <= above || above >= below
    } else {
        height > below && above > below
    };
    if upward {
        (up, Some(above))
    } else {
        (down, Some(below))
    }
}
