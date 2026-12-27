//! Shared application components composed from GPUI Kit primitives.

mod controls;
pub(crate) mod tokens;
mod typography;

pub(crate) use controls::*;
pub(crate) use tokens::{Density, density, space};
pub(crate) use typography::RelayStyle;

use gpui_kit::{
    Anchor, Animation, AnimationExt, AnyElement, App, ElementId, IntoElement, Styled, Window,
    component::{
        WindowExt,
        notification::{Notification, NotificationType},
    },
};

pub(crate) fn toast(window: &mut Window, cx: &mut App, kind: NotificationType, message: &str) {
    window.push_notification(
        Notification::from(message)
            .with_type(kind)
            .placement(Anchor::BottomRight),
        cx,
    );
}

pub(crate) fn fade_in(
    element: impl IntoElement + Styled + 'static,
    id: impl Into<ElementId>,
    cx: &App,
) -> AnyElement {
    if cx.reduce_motion() {
        element.into_any_element()
    } else {
        element
            .with_animation(
                id,
                Animation::new(std::time::Duration::from_millis(150)),
                |element, progress| element.opacity(1. - (1. - progress).powi(3)),
            )
            .into_any_element()
    }
}

/// Reuse the ASCII buffer across rows while preserving Unicode lowercasing.
pub(crate) fn matches_filter(name: &str, lowercase_query: &str, folded: &mut String) -> bool {
    if lowercase_query.is_empty() {
        return true;
    }
    if name.is_ascii() {
        folded.clear();
        folded.push_str(name);
        folded.make_ascii_lowercase();
        folded.contains(lowercase_query)
    } else {
        name.to_lowercase().contains(lowercase_query)
    }
}

/// Notify the view only when an event actually changes its displayed value.
pub(crate) fn update_if_changed<T: PartialEq>(current: &mut T, next: T, notify: impl FnOnce()) {
    if *current != next {
        *current = next;
        notify();
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/redraw.rs"]
mod redraw_tests;
