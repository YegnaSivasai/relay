use super::update_if_changed;
use gpui_kit::px;

#[test]
fn redraw_selection_only_notifies_when_the_visible_range_changes() {
    let mut range = None;
    let mut notifications = 0;
    for next in [None, Some((2, 4)), Some((2, 4)), Some((2, 5)), None, None] {
        update_if_changed(&mut range, next, || notifications += 1);
        assert_eq!(range, next);
    }
    assert_eq!(notifications, 3);
}

#[test]
fn redraw_sftp_resize_skips_repeated_clamped_widths() {
    let mut width = px(245.);
    let mut painted = Vec::new();
    for requested in [200., 225., 300., 300., 640., 680., 700., 320.] {
        let next = px(requested).clamp(px(245.), px(640.));
        update_if_changed(&mut width, next, || painted.push(next));
    }
    assert_eq!(painted, [px(300.), px(640.), px(320.)]);
    assert_eq!(width, px(320.));
}

#[test]
fn redraw_repeated_checkbox_events_are_silent() {
    let mut checked = false;
    let mut notifications = 0;
    for next in [false, true, true, false, false] {
        update_if_changed(&mut checked, next, || notifications += 1);
    }
    assert_eq!(notifications, 2);
    assert!(!checked);
}

#[test]
fn redraw_animation_reselecting_the_same_effect_skips_notification() {
    use crate::appearance::TabAnimation;
    let mut effect = TabAnimation::Wave;
    let mut notifications = 0;
    for next in [
        TabAnimation::Wave,
        TabAnimation::Off,
        TabAnimation::Off,
        TabAnimation::Fire,
    ] {
        update_if_changed(&mut effect, next, || notifications += 1);
    }
    assert_eq!(notifications, 2);
    assert!(effect == TabAnimation::Fire);
}
