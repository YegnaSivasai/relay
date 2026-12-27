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
