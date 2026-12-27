use super::{HashSet, set_cluster_selected};

#[test]
fn redraw_cluster_selection_only_changes_for_new_membership() {
    let mut selected = HashSet::from(["hidden".to_owned()]);
    assert!(!set_cluster_selected(&mut selected, "dev", false));
    assert!(set_cluster_selected(&mut selected, "dev", true));
    assert!(!set_cluster_selected(&mut selected, "dev", true));
    assert!(set_cluster_selected(&mut selected, "dev", false));
    assert!(!set_cluster_selected(&mut selected, "dev", false));
    assert_eq!(selected, HashSet::from(["hidden".to_owned()]));
}
