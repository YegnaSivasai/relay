use super::{Profiles, order_recent_profiles};

#[test]
fn recent_profile_order_keeps_first_rank_and_stable_unranked_entries() {
    let base = Profiles::default().default_profile().clone();
    let profiles: Vec<_> = ["a", "b", "c", "d"]
        .into_iter()
        .map(|id| {
            let mut profile = base.clone();
            profile.id = id.into();
            profile
        })
        .collect();
    let mut ordered: Vec<_> = profiles.iter().map(|profile| (false, profile)).collect();
    order_recent_profiles(
        &mut ordered,
        &["c".into(), "a".into(), "c".into(), "missing".into()],
    );
    assert_eq!(
        ordered
            .iter()
            .map(|(_, p)| p.id.as_str())
            .collect::<Vec<_>>(),
        ["c", "a", "b", "d"]
    );
    order_recent_profiles(&mut ordered, &[]);
    assert_eq!(
        ordered
            .iter()
            .map(|(_, p)| p.id.as_str())
            .collect::<Vec<_>>(),
        ["c", "a", "b", "d"]
    );
}
