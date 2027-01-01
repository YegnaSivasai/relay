use super::{Destination, Entry, SwitcherAction, ranked_matches};
use gpui_kit::component::{Icon, IconName};

#[test]
fn switcher_ranks_names_before_metadata_and_preserves_order_for_ties() {
    let entry = |title: &str, detail: &str| {
        Entry::new(
            Destination::Action(SwitcherAction::SaveWorkspace),
            title.to_owned(),
            detail.to_owned(),
            "",
            Icon::new(IconName::Search),
        )
    };
    let entries = [
        entry("Gateway", "Production · ops@relay.example"),
        entry("Relay toolbox", "Tab 2"),
        entry("Open Relay", "Action"),
        entry("Relay", "Tab 4"),
        entry("Relay", "Tab 5"),
    ];
    assert_eq!(ranked_matches(&entries, " RELAY "), [3, 4, 1, 2, 0]);
    assert_eq!(ranked_matches(&entries, "relay production"), [0]);
    assert_eq!(ranked_matches(&entries, "open relay"), [2]);
    assert_eq!(ranked_matches(&entries, "  "), [0, 1, 2, 3, 4]);
    assert!(ranked_matches(&entries, "missing").is_empty());
}
