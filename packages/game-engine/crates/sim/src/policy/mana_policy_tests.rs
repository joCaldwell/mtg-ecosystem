use super::insert_mana_fixture;
use mtg_compiler::compile_frozen_witness as compile_fixture;
use mtg_contracts::kir::{Amount, SetExpr};
use mtg_contracts::{CardKind, Catalog, Color, ManaCost, ManaProduction};
use mtg_core::mana_advice::{
    FundingQuote, first_announcement, plan_for, plan_quotes, plan_with_reservations,
};
use mtg_core::{Budget, CommanderHistory, Game, MatchConfig, Prepared, QueryResult, QueryValue};
use mtg_core::{ManaAbilityIdentity, ObjectHandle, PermittedView, PlayerId, Zone, query};
use std::collections::BTreeMap;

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
        owner: PlayerId(controller),
        controller: PlayerId(controller),
        zone: Zone::Battlefield,
        tapped: false,
    }
}

fn sacrifice_catalog() -> Catalog {
    let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    for record in [
        include_str!("../../../../tests/fixtures/cards/32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5.json"),
        include_str!("../../../../tests/fixtures/cards/24472823-d33c-4d96-add1-233116f6f4f7.json"),
        include_str!("../../../../tests/fixtures/cards/7c427c3d-ecd8-45ef-bebd-8f10f4a311db.json"),
    ] {
        let mtg_compiler::CompileResult::Lowered { definition } =
            compile_fixture(mtg_compiler::fixtures::CURRENT_HEADER, record)
        else {
            panic!("frozen mana fixture must lower");
        };
        insert_mana_fixture(&mut catalog, *definition);
    }
    catalog
}

#[test]
fn printed_sacrifice_is_tried_after_both_sacrifice_free_quotes() {
    let catalog = sacrifice_catalog();
    let mut view = view();
    view.objects = vec![
        land(&catalog, "Lotus Petal", 3),
        land(&catalog, "Island", 3),
        land(&catalog, "Forest", 3),
    ];
    let reduced = ManaCost {
        generic: 0.into(),
        colored: vec![Color::U],
    };
    let full = ManaCost {
        generic: 1.into(),
        colored: vec![Color::U],
    };
    let reserved = [&view.objects[1].handle];
    let quotes = [
        FundingQuote {
            cost: &reduced,
            reserved: &reserved,
        },
        FundingQuote {
            cost: &full,
            reserved: &[],
        },
    ];
    let plan = plan_quotes(&catalog, &view, None, &[], &quotes, true).unwrap();
    assert_eq!(plan[0].source, view.objects[1].handle);
    assert_eq!(plan[1].source, view.objects[2].handle);

    view.objects[1].tapped = true;
    let plan = plan_for(&catalog, &view, &reduced, None).unwrap();
    assert_eq!(plan[0].source, view.objects[0].handle);
    assert_eq!(
        plan[0].ability,
        Some(ManaAbilityIdentity::Printed { index: 0 })
    );
    assert_eq!(plan[0].color, Some(Color::U));
    assert!(
        plan_with_reservations(
            &catalog,
            &view,
            &reduced,
            None,
            &[],
            &[&view.objects[0].handle],
        )
        .is_none()
    );
    view.objects[0].tapped = true;
    assert!(plan_for(&catalog, &view, &reduced, None).is_none());
}

#[test]
fn mana_template_uses_the_same_tap_and_sickness_checks_as_printed_mana() {
    use mtg_contracts::PredefinedToken;

    let catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let mut view = view();
    let mut token = land(&catalog, "Forest", view.viewer.0);
    token.oracle_id.clear();
    token.names = None;
    token.characteristics = Some(
        PredefinedToken::Treasure
            .definition("token:test".into())
            .characteristics,
    );
    token
        .characteristics
        .as_mut()
        .unwrap()
        .additional_types
        .push(CardKind::Creature);
    token.token = Some(mtg_core::VisibleToken {
        name: "Treasure Token".into(),
        keywords: vec![],
        mana_template: Some(PredefinedToken::Treasure),
        copied_oracle_id: None,
    });
    token.attack_ready = false;
    view.objects.push(token);
    let green = ManaCost {
        generic: 0.into(),
        colored: vec![Color::G],
    };
    assert!(plan_for(&catalog, &view, &green, None).is_none());
    view.objects[0].attack_ready = true;
    let plan = plan_for(&catalog, &view, &green, None).unwrap();
    assert_eq!(plan[0].source, view.objects[0].handle);
    assert_eq!(
        plan[0].ability,
        Some(ManaAbilityIdentity::Printed { index: 0 })
    );
    view.objects[0].tapped = true;
    assert!(plan_for(&catalog, &view, &green, None).is_none());
    view.objects[0].tapped = false;
    view.objects[0].token.as_mut().unwrap().mana_template = None;
    assert!(plan_for(&catalog, &view, &green, None).is_none());
}

#[test]
fn printed_sacrifice_without_tap_leaves_the_battlefield_before_later_counts() {
    let catalog = sacrifice_catalog();
    let mut view = view();
    let mut cantor = land(&catalog, "Wild Cantor", 3);
    cantor.tapped = true;
    cantor.attack_ready = false;
    view.objects = vec![
        cantor,
        land(&catalog, "Gaea's Cradle", 3),
        land(&catalog, "Grizzly Bears", 3),
    ];
    let mut cost = ManaCost {
        generic: 0.into(),
        colored: vec![Color::U, Color::G],
    };
    let plan = plan_for(&catalog, &view, &cost, None).unwrap();
    assert_eq!(plan[0].source, view.objects[0].handle);
    assert_eq!(plan[0].color, Some(Color::U));
    assert_eq!(plan[1].source, view.objects[1].handle);

    // Cradle counts one surviving creature, and Cantor cannot pay twice.
    cost.colored.push(Color::G);
    assert!(plan_for(&catalog, &view, &cost, None).is_none());
    view.objects.push(land(&catalog, "Yoked Ox", 3));
    assert!(plan_for(&catalog, &view, &cost, None).is_some());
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
    let grant = mtg_core::GrantedAbilityId {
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
        copied_oracle_id: None,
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
        copied_oracle_id: None,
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

fn commander(owner: u8, color: Color) -> mtg_core::VisibleCommander {
    mtg_core::VisibleCommander {
        designation: format!("commander-{owner}"),
        oracle_id: String::new(),
        history: CommanderHistory {
            owner: PlayerId(owner),
            color_identity: vec![color],
            command_casts: BTreeMap::new(),
            combat_damage: BTreeMap::new(),
        },
    }
}

/// CR 106.7, 903.4: an opponent's Command Tower could produce its own
/// controller's commander colors, and an opponent's Exotic Orchard
/// could produce what its opponents' lands could, which chains back to
/// the viewer's own Forest. The planner's set matches the engine's
/// least fixed point.
#[test]
fn could_produce_reads_each_land_relative_to_its_controller() {
    let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mut v = view();
    v.commanders = vec![commander(0, Color::B), commander(3, Color::G)];
    v.objects = vec![
        land(&c, "Exotic Orchard", 3),
        land(&c, "Command Tower", 0),
        land(&c, "Exotic Orchard", 1),
    ];
    let quote = |color| ManaCost {
        generic: 0.into(),
        colored: vec![color],
    };
    let plan = plan_for(&c, &v, &quote(Color::B), None).expect("opponent's Tower supplies black");
    assert_eq!(plan[0].source, v.objects[0].handle);
    assert_eq!(plan[0].color, Some(Color::B));
    assert!(plan_for(&c, &v, &quote(Color::G), None).is_none());

    v.objects.push(land(&c, "Forest", 3));
    let plan = plan_with_reservations(&c, &v, &quote(Color::G), None, &[], &[&v.objects[3].handle])
        .expect("opponent's Orchard can produce green because of the viewer's Forest");
    assert_eq!(plan[0].source, v.objects[0].handle);
    assert_eq!(plan[0].color, Some(Color::G));

    v.viewer = PlayerId(0);
    let plan = plan_for(&c, &v, &quote(Color::B), None).expect("Tower reads its controller");
    assert_eq!(plan[0].source, v.objects[1].handle);
    assert_eq!(plan[0].color, Some(Color::B));
}

/// Temple of the False God: "{T}: Add {C}{C}. Activate only if you
/// control five or more lands." The plan names it exactly when the public
/// board proves the condition (CR 602.5).
#[test]
fn temple_of_the_false_god_is_planned_only_with_five_lands() {
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/cfdd5dc6-593e-495a-8cfe-3a56b3c4c7df.json"),
    ) else {
        panic!("frozen Temple of the False God lowers");
    };
    let mut c = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    insert_mana_fixture(&mut c, *definition);
    let generic = |n: i64| ManaCost {
        generic: n.into(),
        colored: vec![],
    };
    for lands in [4usize, 5] {
        let mut v = view();
        v.objects.push(land(&c, "Temple of the False God", 3));
        for i in 1..lands {
            let mut forest = land(&c, "Forest", 3);
            forest.handle = ObjectHandle(format!("Forest-{i}"));
            v.objects.push(forest);
        }
        // Every land, with the Temple's two: lands + 1 mana.
        let all = plan_for(&c, &v, &generic(lands as i64 + 1), None);
        assert_eq!(all.is_some(), lands == 5, "{lands}");
        if let Some(plan) = all {
            assert!(plan.iter().any(|p| p.source == v.objects[0].handle));
        }
        // Without the condition the Forests alone still pay what they can.
        if lands == 4 {
            let forests = plan_for(&c, &v, &generic(3), None).unwrap();
            assert!(forests.iter().all(|p| p.source != v.objects[0].handle));
        }
    }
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
fn a_filter_land_tries_its_other_hybrid_input() {
    let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/42bf259d-4bb9-49c3-b4ec-223dca62f4d6.json"),
    ) else {
        panic!("frozen Fetid Heath must lower")
    };
    insert_mana_fixture(&mut catalog, *definition);
    let mut view = view();
    view.objects.push(land(&catalog, "Fetid Heath", 3));
    view.objects.push(land(&catalog, "Swamp", 3));
    let cost = ManaCost {
        generic: 0.into(),
        colored: vec![Color::W, Color::W],
    };
    let plan = plan_for(&catalog, &view, &cost, None).expect("Swamp feeds the Heath");
    let steps: Vec<_> = plan
        .iter()
        .map(|p| (p.source.clone(), p.hybrid.clone(), p.bundle.clone()))
        .collect();
    assert_eq!(
        steps,
        [
            (view.objects[1].handle.clone(), vec![], None),
            (
                view.objects[0].handle.clone(),
                vec![mtg_contracts::HybridPayment::Mana(Color::B)],
                Some(vec![Color::W, Color::W])
            ),
        ]
    );
}

#[test]
fn a_one_drop_uses_a_forest_before_an_unfundable_cataracts_bundle() {
    let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/d98b4250-3492-4864-9c4c-42db09b3ccd4.json"),
    ) else {
        panic!("frozen Cascading Cataracts must lower")
    };
    insert_mana_fixture(&mut catalog, *definition);
    let mut view = view();
    view.objects.push(land(&catalog, "Cascading Cataracts", 3));
    for index in 0..4 {
        let mut forest = land(&catalog, "Forest", 3);
        forest.handle = ObjectHandle(format!("Forest-{index}"));
        view.objects.push(forest);
    }
    let cost = ManaCost {
        generic: 0.into(),
        colored: vec![Color::G],
    };
    let plan = plan_for(&catalog, &view, &cost, None).expect("a Forest pays for Llanowar Elves");
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].source, view.objects[1].handle);
}

#[test]
fn mana_with_only_a_spend_rider_can_fund_a_generic_cost() {
    let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/36937483-30cb-449a-8028-75017a124922.json"),
    ) else {
        panic!("frozen Boseiju must lower")
    };
    insert_mana_fixture(&mut catalog, *definition);
    let mut view = view();
    view.objects
        .push(land(&catalog, "Boseiju, Who Shelters All", 3));
    let cost = ManaCost {
        generic: 1.into(),
        colored: vec![],
    };
    let plan = plan_for(&catalog, &view, &cost, None).expect("Boseiju can pay a generic cost");
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].source, view.objects[0].handle);
}

#[test]
fn chosen_mana_tap_plans_a_summoning_sick_helper_and_excludes_reserved_objects() {
    let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/e6b77545-de5c-4f4a-b7ea-83498fb33ba8.json"),
    ) else {
        panic!("frozen Holdout Settlement must lower")
    };
    insert_mana_fixture(&mut catalog, *definition);
    let mut view = view();
    view.objects.push(land(&catalog, "Holdout Settlement", 3));
    let cost = ManaCost {
        generic: 0.into(),
        colored: vec![Color::U],
    };
    assert!(plan_for(&catalog, &view, &cost, None).is_none());
    let mut helper = land(&catalog, "Grizzly Bears", 3);
    helper.attack_ready = false;
    view.objects.push(helper);
    let helper = &view.objects[1].handle;
    let plan = plan_for(&catalog, &view, &cost, None).unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].source, view.objects[0].handle);
    assert_eq!(plan[0].tap_other.as_ref(), Some(helper));
    assert_eq!(plan[0].color, Some(Color::U));
    assert!(plan_with_reservations(&catalog, &view, &cost, None, &[], &[helper]).is_none());
    // A missing characteristic layer must decline the same object as
    // the shared permitted-view predicate, even with a visible handle.
    view.objects[1].characteristics = None;
    let source = catalog
        .definitions
        .iter()
        .find(|d| d.name == "Holdout Settlement")
        .unwrap();
    let predicate = &source
        .mana_abilities
        .iter()
        .find_map(|a| a.costs.chosen())
        .unwrap()
        .filter;
    assert_eq!(
        query::matches_battlefield_pred(
            &query::in_view(&view, &view.objects[1]),
            view.viewer,
            predicate
        ),
        query::Tri::Unknown
    );
    assert!(plan_for(&catalog, &view, &cost, None).is_none());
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

#[test]
fn devotion_mana_plan_uses_the_requested_colors_devotion() {
    let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/cfb8cdde-11f6-441a-942b-32d8c191fc90.json"),
    ) else {
        panic!("frozen Nyx Lotus must lower")
    };
    insert_mana_fixture(&mut catalog, *definition);
    let mut view = view();
    view.objects.push(land(&catalog, "Nyx Lotus", 3));
    let first = land(&catalog, "Grizzly Bears", 3);
    let mut second = first.clone();
    second.handle = ObjectHandle("second Bear".into());
    view.objects.extend([first, second]);

    let mut cost = ManaCost {
        generic: 0.into(),
        colored: vec![Color::G, Color::G],
    };
    let plan = plan_for(&catalog, &view, &cost, None).expect("two green devotion funds the cost");
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].color, Some(Color::G));
    cost.colored.push(Color::G);
    assert!(plan_for(&catalog, &view, &cost, None).is_none());
    cost.colored = vec![Color::R];
    assert!(plan_for(&catalog, &view, &cost, None).is_none());
}

#[test]
fn any_color_source_is_planned_in_the_missing_color() {
    let mut catalog = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/f25351e3-539b-4bbc-b92d-6480acf4d722.json"),
    ) else {
        panic!("frozen City of Brass lowers");
    };
    assert_eq!(
        definition.mana_abilities[0].production,
        ManaProduction::AnyColor
    );
    insert_mana_fixture(&mut catalog, *definition);
    let mut view = view();
    view.objects.push(land(&catalog, "City of Brass", 3));
    let cost = ManaCost {
        generic: 0.into(),
        colored: vec![Color::B],
    };
    let plan = plan_for(&catalog, &view, &cost, None).expect("City of Brass supplies black");
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].source, view.objects[0].handle);
    assert_eq!(plan[0].color, Some(Color::B));
}
