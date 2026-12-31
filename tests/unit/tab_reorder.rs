use super::{SavedTab, active_after_move, clean_tab_title};

#[test]
fn tab_reorder_preserves_active_identity_in_both_directions() {
    // Compare the constant-time index adjustment with an actual remove and insert.
    for count in 1..=12 {
        for source in 0..count {
            for destination in 0..count {
                let mut order: Vec<usize> = (0..count).collect();
                let tab = order.remove(source);
                order.insert(destination, tab);
                for active in 0..count {
                    let next = active_after_move(active, source, destination);
                    assert_eq!(
                        order[next], active,
                        "count={count}, move={source}->{destination}, active={active}"
                    );
                }
            }
        }
    }
}

#[test]
fn old_layout_tabs_default_to_unpinned_profile_names() {
    let old = r#"{"profile":"cmd","dock":null}"#;
    let tab: SavedTab = serde_json::from_str(old).unwrap();
    assert!(!tab.organization.pinned);
    assert!(tab.organization.title.is_none());
    assert_eq!(serde_json::to_string(&tab).unwrap(), r#"{"profile":"cmd"}"#);

    let edited = r#"{"profile":"cmd","pinned":true,"title":"Daily shell"}"#;
    let tab: SavedTab = serde_json::from_str(edited).unwrap();
    assert!(tab.organization.pinned);
    assert_eq!(tab.organization.title.as_deref(), Some("Daily shell"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(edited).unwrap(),
        serde_json::to_value(&tab).unwrap()
    );
    assert_eq!(
        clean_tab_title("  Build shell  ").as_deref(),
        Some("Build shell")
    );
    assert_eq!(clean_tab_title("  "), None);
    assert_eq!(clean_tab_title("Build\nShell"), None);
}
