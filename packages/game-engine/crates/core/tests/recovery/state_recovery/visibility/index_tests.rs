use super::*;

#[test]
fn indexed_visibility_refresh_keeps_handles_until_visibility_or_incarnation_changes() {
    let prepared = FixtureCatalog::Base.admit(ScenarioConfig::land_return());
    let mut game = Game::new(prepared);
    let before = game.state.clone();
    for viewer in (0..4).map(PlayerId) {
        let knowledge = &game.state.knowledge.visibility[viewer.0 as usize];
        for (handle, object) in knowledge.handles.entries.iter() {
            assert_eq!(
                game.handle_for(viewer, *object).unwrap().0,
                handle.to_string()
            );
        }
    }
    game.refresh_visibility().unwrap();
    assert_eq!(game.state, before);
    // Private visibility-domain fixture: owner still sees their hand; other
    // viewers must lose their old handle when the public object becomes hidden.
    let id = game.object_id(CardId(0)).unwrap();
    let owner = game.state.rules.cards[&id.card].owner;
    let other = PlayerId((owner.0 + 1) % 4);
    let old = game.handle_for(other, id).unwrap();
    game.state.rules.objects.get_mut(&id.card).unwrap().zone = Zone::Hand { owner };
    game.refresh_visibility().unwrap();
    assert!(game.resolve_handle(other, &old).is_err());
    assert!(game.handle_for(other, id).is_err());
    assert!(game.handle_for(owner, id).is_ok());
    game.state.rules.objects.get_mut(&id.card).unwrap().zone = Zone::Battlefield;
    game.refresh_visibility().unwrap();
    let revealed = game.handle_for(other, id).unwrap();
    assert_ne!(revealed, old);
    let next = ObjectId {
        face: Default::default(),
        incarnation: id.incarnation + 1,
        ..id
    };
    game.state.rules.objects.get_mut(&id.card).unwrap().id = next;
    game.refresh_visibility().unwrap();
    assert!(game.resolve_handle(other, &revealed).is_err());
    assert_ne!(game.handle_for(other, next).unwrap(), revealed);
}
