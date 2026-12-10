use super::*;

#[test]
fn indexed_visibility_refresh_keeps_handles_until_visibility_or_incarnation_changes() {
    let mut g = Game::new(land_return());
    let before = g.state.clone();
    for v in (0..4).map(PlayerId) {
        let ents = &g.state.knowledge.visibility[v.0 as usize].handles.entries;
        for (h, o) in ents.iter() {
            assert_eq!(g.handle_for(v, *o).unwrap().0, h.to_string());
        }
    }
    g.refresh_visibility().unwrap();
    assert_eq!(g.state, before);
    let id = g.obj(0);
    let owner = g.state.rules.cards[&id.card].owner;
    let other = PlayerId((owner.0 + 1) % 4);
    let old = g.handle_for(other, id).unwrap();
    g.state.rules.objects.get_mut(&id.card).unwrap().zone = Zone::Hand { owner };
    g.refresh_visibility().unwrap();
    let ok = g.resolve_handle(other, &old).is_err() && g.handle_for(other, id).is_err();
    assert!(ok && g.handle_for(owner, id).is_ok());
    g.state.rules.objects.get_mut(&id.card).unwrap().zone = Zone::Battlefield;
    g.refresh_visibility().unwrap();
    let rev = g.handle_for(other, id).unwrap();
    assert_ne!(rev, old);
    let next = ObjectId {
        face: Default::default(),
        incarnation: id.incarnation + 1,
        ..id
    };
    g.state.rules.objects.get_mut(&id.card).unwrap().id = next;
    g.refresh_visibility().unwrap();
    assert!(g.resolve_handle(other, &rev).is_err());
    assert_ne!(g.handle_for(other, next).unwrap(), rev);
}
