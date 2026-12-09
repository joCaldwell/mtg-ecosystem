use super::insert_mana_fixture;
use mtg_compiler::compile_frozen_witness as compile_fixture;
use mtg_contracts::kir::{Amount, SetExpr};
use mtg_contracts::{CardKind, Catalog, Color, ManaCost, ManaProduction};
use mtg_core::mana_advice::{first_announcement, plan_for, plan_with_reservations};
use mtg_core::{Budget, Game, MatchConfig, Prepared, QueryResult, QueryValue};
use mtg_core::{ManaAbilityIdentity, ObjectHandle, PermittedView, PlayerId, Zone};

/// A public view of a Foundations pod with its board cleared; the viewer
/// is seat 3.
fn view() -> PermittedView {
    let p = Prepared::admit_pod(
        mtg_compiler::catalog::embedded_catalog("match").unwrap(),
        MatchConfig::for_profile("commander-foundations-v1", [3; 32], PlayerId(3)).unwrap(),
    )
    .unwrap();
    let mut g = Game::new(p);
    g.advance(Budget::unlimited());
    let QueryResult::Complete(QueryValue::Observation(o)) =
        g.observe(PlayerId(3), Budget::unlimited())
    else {
        panic!("view")
    };
    let mut v = o.view;
    v.objects.clear();
    v.stack.clear();
    v.commanders.clear();
    v
}

fn land(c: &Catalog, name: &str, controller: u8) -> mtg_core::VisibleObject {
    let d = c.definitions.iter().find(|d| d.name == name).unwrap();
    assert!(c.definition_by_oracle_id(&d.oracle_id).is_some());
    mtg_core::VisibleObject {
        entry_selection: None,
        faces: None,
        face_down: false,
        exiled_by: None,
        phased_out: false,
        entered_this_turn: false,
        mana_ability_used: None,
        attached_to: None,
        attached_player: None,
        attachments: vec![],
        keywords: vec![],
        granted_abilities: vec![],
        gained_abilities: vec![],
        copy_exceptions: vec![],
        restrictions: vec![],
        activation_ban: None,
        token: None,
        loyalty_counters: 0.into(),
        loyalty_used_this_turn: false,
        plus_one_counters: 0.into(),
        counters: vec![],
        characteristics: Some(d.characteristics.clone()),
        names: Some(vec![d.name.clone()]),
        marked_damage: 0.into(),
        attack_ready: true,
        handle: ObjectHandle(format!("{name}-{controller}")),
        oracle_id: d.oracle_id.clone(),
        copied_oracle_id: None,
        owner: PlayerId(controller),
        controller: PlayerId(controller),
        zone: Zone::Battlefield,
        tapped: false,
    }
}

/// Cryptolith Rite (CR 113.10a, 613.1f): its catalog definition and the
/// grant id of the mana ability its first static gives.
fn cryptolith_rite(c: &mut Catalog) -> (u32, u32, mtg_contracts::kir::GrantedAbility) {
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/043f869d-b11c-4c0d-9591-2bf0df7bde55.json"),
    ) else {
        panic!("frozen Cryptolith Rite lowers");
    };
    let grant = definition
        .static_abilities
        .iter()
        .enumerate()
        .find_map(|(s, a)| match &a.effect {
            mtg_contracts::StaticEffect::Continuous { changes, .. } => changes
                .iter()
                .enumerate()
                .find_map(|(i, change)| match change {
                    mtg_contracts::kir::Change::GrantAbility { ability } => {
                        Some((s as u32, i as u32, ability.clone()))
                    }
                    _ => None,
                }),
            _ => None,
        })
        .expect("Cryptolith Rite grants a mana ability");
    insert_mana_fixture(c, *definition);
    grant
}

/// CR 113.10a, 106.7: a Forest that has a granted any-color ability is
/// planned through that ability for blue, and its controller's other
/// "could produce" reads see blue too. The view names the grant and
/// carries the granted ability.
#[test]
fn granted_any_color_land_is_planned_by_its_granted_identity() {
    let mut c = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let (static_ability, change, ability) = cryptolith_rite(&mut c);
    let mut v = view();
    let rite = land(&c, "Cryptolith Rite", 3);
    let grant = mtg_core::GrantedAbilityId::Static {
        grantor: rite.handle.clone(),
        static_ability,
        change,
    };
    let mut forest = land(&c, "Forest", 3);
    forest.granted_abilities = vec![mtg_core::VisibleGrantedAbility {
        id: grant.clone(),
        ability,
    }];
    v.objects.push(forest);
    v.objects.push(rite);
    let cost = ManaCost {
        generic: 0.into(),
        colored: vec![Color::U],
    };
    let plan = plan_for(&c, &v, &cost, None).expect("granted blue");
    assert_eq!(plan.len(), 1);
    assert_eq!(
        plan[0].ability,
        Some(ManaAbilityIdentity::Granted {
            grant: grant.clone()
        })
    );
    // An opponent's Orchard can also read that granted blue production.
    let orchard_catalog = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mut opponent_view = v.clone();
    opponent_view.viewer = PlayerId(0);
    opponent_view
        .objects
        .push(land(&orchard_catalog, "Exotic Orchard", 0));
    let plan = plan_for(&orchard_catalog, &opponent_view, &cost, None)
        .expect("Orchard reads granted blue");
    assert_eq!(plan[0].source, opponent_view.objects[2].handle);
    assert_eq!(plan[0].color, Some(Color::U));
    let granted = v.objects[0].granted_abilities.clone();
    v.objects[0].granted_abilities.clear();
    assert!(plan_for(&c, &v, &cost, None).is_none());

    // A grantor with no catalog Oracle ID (a token copy, CR 707.2)
    // still grants: the view carries the ability.
    v.objects[0].granted_abilities = granted.clone();
    v.objects[1].oracle_id.clear();
    v.objects[1].token = Some(mtg_core::VisibleToken {
        mana_template: None,
        name: "Cryptolith Rite".into(),
        keywords: vec![],
    });
    assert!(plan_for(&c, &v, &cost, None).is_some());
    v.objects[0].granted_abilities.clear();

    // A token with no catalog definition (a creature token under
    // Cryptolith Rite) plans only its granted ability.
    let token = &mut v.objects[0];
    token.oracle_id.clear();
    token.token = Some(mtg_core::VisibleToken {
        mana_template: None,
        name: "Saproling".into(),
        keywords: vec![],
    });
    let green = ManaCost {
        generic: 0.into(),
        colored: vec![Color::G],
    };
    assert!(plan_for(&c, &v, &green, None).is_none());
    v.objects[0].granted_abilities = granted;
    let plan = plan_for(&c, &v, &cost, None).expect("granted token blue");
    assert_eq!(
        plan[0].ability,
        Some(ManaAbilityIdentity::Granted { grant })
    );
}

/// CR 107.4e, 605.3a: with an empty pool, Fetid Heath cannot pay its
/// white {W/B} input, but a Swamp pays the black one, which then filters
/// into {W}{W}.
/// Announcements are tried lazily in candidate order, the last symbol
/// varying fastest, and stop at the first one `fund` accepts; one
/// needing more life than the viewer has is never offered to `fund`.
#[test]
fn hybrid_announcements_are_searched_lazily_in_candidate_order() {
    use mtg_contracts::{ColorHybridSymbol, HybridPayment::*};
    let mut v = view();
    let pair = ColorHybridSymbol {
        colors: [Mana(Color::W), Mana(Color::U)],
    };
    let mut tried = vec![];
    let found = first_announcement(&v, &[pair; 3], |choices| {
        tried.push(choices.to_vec());
        (choices[0] == Mana(Color::W) && choices[2] == Mana(Color::U)).then_some(())
    });
    assert_eq!(
        found.unwrap().0,
        [Mana(Color::W), Mana(Color::W), Mana(Color::U)]
    );
    assert_eq!(tried.len(), 2);
    let phyrexian = ColorHybridSymbol {
        colors: [Mana(Color::G), PayTwoLife],
    };
    let viewer = v.viewer;
    v.players
        .iter_mut()
        .find(|p| p.player == viewer)
        .unwrap()
        .life = 3.into();
    let mut tried = vec![];
    let found = first_announcement(&v, &[phyrexian; 2], |choices| {
        tried.push(choices.to_vec());
        None::<()>
    });
    assert!(found.is_none());
    assert_eq!(
        tried,
        [
            vec![Mana(Color::G), Mana(Color::G)],
            vec![Mana(Color::G), PayTwoLife],
            vec![PayTwoLife, Mana(Color::G)],
        ]
    );
}

#[test]
fn counted_mana_plan_reads_taps_in_payment_order() {
    let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let mtg_compiler::CompileResult::Lowered { mut definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/7c427c3d-ecd8-45ef-bebd-8f10f4a311db.json"),
    ) else {
        panic!("frozen Cradle must lower")
    };
    let ManaProduction::Repeated { count, .. } = &mut definition.mana_abilities[0].production
    else {
        panic!("expected repeated production")
    };
    let Amount::Count {
        set: SetExpr::Matching { filter, .. },
    } = count.as_mut()
    else {
        panic!("expected a board count")
    };
    filter.0.push(mtg_contracts::kir::Atom::Untapped);
    insert_mana_fixture(&mut catalog, *definition);

    let mut empty_board = view();
    empty_board.objects.push(land(&catalog, "Gaea's Cradle", 3));
    empty_board.objects.push(land(&catalog, "Forest", 3));
    let generic = ManaCost {
        generic: 1.into(),
        colored: vec![],
    };
    let plan = plan_for(&catalog, &empty_board, &generic, None).expect("Forest pays");
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].source, empty_board.objects[1].handle);

    let mut view = view();
    view.objects.push(land(&catalog, "Gaea's Cradle", 3));
    let mut island = land(&catalog, "Island", 3);
    island
        .characteristics
        .as_mut()
        .unwrap()
        .additional_types
        .push(CardKind::Creature);
    view.objects.push(island);
    let mut creature = land(&catalog, "Forest", 3);
    let facts = creature.characteristics.as_mut().unwrap();
    facts.kind = CardKind::Creature;
    facts.subtypes.clear();
    view.objects.push(creature);

    let mut cost = ManaCost {
        generic: 0.into(),
        colored: vec![Color::U, Color::G],
    };
    let plan = plan_for(&catalog, &view, &cost, None).expect("Island and one untapped creature");
    assert_eq!(plan[0].source, view.objects[1].handle);
    assert_eq!(plan[1].source, view.objects[0].handle);
    cost.colored.push(Color::G);
    assert!(plan_for(&catalog, &view, &cost, None).is_none());

    cost.colored = vec![Color::G];
    let reserved = [&view.objects[1].handle, &view.objects[2].handle];
    assert!(plan_with_reservations(&catalog, &view, &cost, None, &[], &reserved).is_none());

    view.objects[2].tapped = true;
    let reserved = [&view.objects[1].handle];
    assert!(plan_with_reservations(&catalog, &view, &cost, None, &[], &reserved).is_none());
}

#[test]
fn conditional_mana_plan_quotes_only_the_current_branch() {
    let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/5f2be3c2-060a-43e1-b63b-9cd3c78ffcb0.json"),
    ) else {
        panic!("frozen Ilysian Caryatid must lower")
    };
    insert_mana_fixture(&mut catalog, *definition);
    let mut view = view();
    view.objects.push(land(&catalog, "Ilysian Caryatid", 3));
    let mut creature = land(&catalog, "Grizzly Bears", 2);
    creature.characteristics.as_mut().unwrap().power = Some(4.into());
    view.objects.push(creature);
    let mut cost = ManaCost {
        generic: 0.into(),
        colored: vec![Color::U, Color::U],
    };
    assert!(plan_for(&catalog, &view, &cost, None).is_none());
    view.objects[1].controller = PlayerId(3);
    let plan = plan_for(&catalog, &view, &cost, None).expect("two mana of one color");
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].source, view.objects[0].handle);
    assert_eq!(plan[0].color, Some(Color::U));
    cost.colored[1] = Color::B;
    assert!(plan_for(&catalog, &view, &cost, None).is_none());
}
