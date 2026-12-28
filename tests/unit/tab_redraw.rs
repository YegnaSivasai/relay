use super::{Duration, Instant, animation_phase, update_hover};

#[test]
fn redraw_tab_hover_ignores_repeated_events_and_stale_exits() {
    let mut target = None;
    assert!(!update_hover(&mut target, 1, false));
    assert!(update_hover(&mut target, 1, true));
    assert!(!update_hover(&mut target, 1, true));
    assert!(update_hover(&mut target, 2, true));
    assert!(!update_hover(&mut target, 1, false));
    assert_eq!(target, Some(2));
    assert!(update_hover(&mut target, 2, false));
    assert_eq!(target, None);
    assert!(!update_hover(&mut target, 2, false));
}

#[test]
fn redraw_tab_effects_stop_at_their_deadline_without_sleeping() {
    let start = Instant::now();
    let ripple = Duration::from_millis(240);
    let reconnect = Duration::from_millis(500);
    assert_eq!(animation_phase(start, ripple, start), Some(0.));
    assert_eq!(
        animation_phase(start, ripple, start + ripple / 2),
        Some(0.5)
    );
    assert_eq!(animation_phase(start, ripple, start + ripple), None);
    assert!(animation_phase(start, reconnect, start + ripple).is_some());
    assert_eq!(animation_phase(start, reconnect, start + reconnect), None);
    assert_eq!(animation_phase(start, ripple, start + reconnect), None);
}

#[test]
fn connected_tab_has_an_open_bottom_and_stable_geometry_when_selected() {
    use gpui_kit::{Styled, px, rgb};
    let surface = rgb(0x202428).into();
    let outline = rgb(0x69717d).into();
    let mut active = super::connected_tab(true, surface, outline);
    let mut inactive = super::connected_tab(false, surface, outline);
    let selected = active.style();
    let idle = inactive.style();
    assert!(selected.background.is_some());
    assert!(idle.background.is_none());
    assert_eq!(super::TAB_RADIUS, px(6.));
    for style in [selected, idle] {
        assert!(style.border_widths.top.is_some());
        assert!(style.border_widths.left.is_some());
        assert!(style.border_widths.right.is_some());
        assert!(style.border_widths.bottom.is_none());
        assert!(style.corner_radii.top_left.is_some());
        assert!(style.corner_radii.top_right.is_some());
        assert!(style.corner_radii.bottom_left.is_none());
        assert!(style.corner_radii.bottom_right.is_none());
    }
}
