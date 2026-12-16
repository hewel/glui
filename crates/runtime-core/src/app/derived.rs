use super::*;

#[test]
fn retained_roots_skip_inactive_slots_and_share_param_allocations() -> Result<()> {
    let shared = Value::string("shared".repeat(100));
    let limit = shared.retained_bytes(usize::MAX, 10).unwrap();
    let deps = Dependencies {
        candidates: vec![None, None, Some(shared.clone())],
        derived_slots: vec![(0, 0), (1, 1), (2, 2)],
        staged: branch::Staged::new(3),
        derived_limit: Some(limit),
        ..Default::default()
    };
    let mut scene = Scene {
        derived: vec![Some(shared.clone()), None, Some(Value::string("old"))],
        scopes: vec![
            Some(ScopeState::default()),
            None,
            Some(ScopeState {
                params: vec![shared],
                ..Default::default()
            }),
        ],
        ..Default::default()
    };
    deps.check_retained(&scene)?;
    scene.scopes[2]
        .as_mut()
        .unwrap()
        .params
        .push(Value::string("extra"));
    assert!(deps.check_retained(&scene).is_err());
    scene.scopes[2] = None;
    deps.check_retained(&scene)
}
