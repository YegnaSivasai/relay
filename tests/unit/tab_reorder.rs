use super::active_after_move;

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
