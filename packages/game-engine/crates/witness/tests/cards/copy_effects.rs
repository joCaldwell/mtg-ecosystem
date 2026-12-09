//! A resolved copy effect (CR 707.2, 613.2a, 611.2c): Mirage Mirror becomes
//! a copy of a permanent until end of turn. The copy uses the copied
//! permanent's abilities and statics, and ends at cleanup (CR 514.2), when
//! the Mirror's own ability works again.
//!
//! Seat 0 controls two Mirrors (cards 0, 1), Grizzly Bears (2) and seven
//! Mountains (3-9), with a Forest (10) in hand; seat 1 controls Levitation
//! (11) and Pegasus Refuge (12). Seat 0 also controls Thespian's Stage
//! (13) and four Islands (14-17), with Relm's Sketching (18) in hand.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::Definition;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "{2}: This artifact becomes a copy of target artifact, creature,
/// enchantment, or land until end of turn."
const MIRAGE_MIRROR: &str = record!("6a84eda1-7e72-4b5a-849f-b6e177565aeb");
/// "Creatures you control have flying."
const LEVITATION: &str = record!("94b703c4-5584-4913-8365-7e9f2f535c2d");
/// "{2}, Discard a card: Create a 1/1 white Pegasus creature token with
/// flying."
const PEGASUS_REFUGE: &str = record!("07462467-e4a3-409e-bcef-9cc92ca4c299");
/// "{T}: Add {C}. {2}, {T}: This land becomes a copy of target land, except
/// it has this ability."
const THESPIANS_STAGE: &str = record!("b01e698b-608a-4fc7-8073-b01d044743ec");
/// "Create a token that's a copy of target artifact, creature, or land."
const RELMS_SKETCHING: &str = record!("dd6601c6-810d-4883-89d2-5d31419fb1cc");

const PRINTED: ActivatedAbilityIdentity<ObjectId, EffectKey> =
    ActivatedAbilityIdentity::Printed { index: 0 };
const GAINED: ActivatedAbilityIdentity<ObjectId, EffectKey> =
    ActivatedAbilityIdentity::Gained { index: 0 };
const BEARS: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn game() -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        MIRAGE_MIRROR,
        LEVITATION,
        PEGASUS_REFUGE,
        THESPIANS_STAGE,
        RELMS_SKETCHING,
    ] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("copy effect witness card did not lower: {result:?}");
        };
        let definition: Definition = *definition;
        if !catalog
            .definitions
            .iter()
            .any(|d| d.oracle_id == definition.oracle_id)
        {
            catalog.definitions.push(definition);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "copy-effects").step(TurnStep::PrecombatMain);
    for name in ["Mirage Mirror", "Mirage Mirror", "Grizzly Bears"] {
        board = board.permanent_or_hand(name, 0, 0, false);
    }
    for _ in 0..7 {
        board = board.permanent_or_hand("Mountain", 0, 0, false);
    }
    board = board.permanent_or_hand("Forest", 0, 0, true);
    for name in ["Levitation", "Pegasus Refuge"] {
        board = board.permanent_or_hand(name, 1, 1, false);
    }
    board = board.permanent_or_hand("Thespian's Stage", 0, 0, false);
    for _ in 0..4 {
        board = board.permanent_or_hand("Island", 0, 0, false);
    }
    board = board.permanent_or_hand("Relm's Sketching", 0, 0, true);
    Game::with_trace(board.libraries("Forest", 20).prepare(), TraceMode::Detailed)
}

/// Pass priority, answer targets with `targets` and declare `attackers`
/// until `stop` accepts a decision, which is returned unanswered.
fn until(
    g: &mut Game,
    targets: &[ObjectId],
    attackers: &[(ObjectId, PlayerId)],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    for _ in 0..512 {
        let d = Driver::request(g, u64::MAX);
        if stop(g, &d) {
            return d;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Targets { .. } => d.targets(targets.to_vec()),
            Reason::Attackers if d.player == P0 => d.attack(attackers.to_vec()),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never stopped");
}

/// Until the stack is empty and seat 0 holds priority in `step`.
fn settled(g: &mut Game, targets: &[ObjectId], step: TurnStep) {
    until(g, targets, &[], |g, d| {
        d.reason == Reason::Priority
            && d.player == P0
            && g.state.rules.active == Some(P0)
            && g.state.rules.turn.step == step
            && g.state.rules.stack.is_empty()
    });
    g.validate_state().unwrap();
    assert_restorable(g);
}

/// Seat 0 activates `object`'s `ability` at `target`, paying with `lands`
/// and then discarding `discard`, and it resolves.
fn activate(
    g: &mut Game,
    object: ObjectId,
    ability: ActivatedAbilityIdentity<ObjectId, EffectKey>,
    target: Option<ObjectId>,
    lands: &[u32],
    discard: Option<ObjectId>,
) {
    Driver::action(g, Action::ActivateAbility { object, ability });
    if let Some(target) = target {
        Driver::pick_object(g, target);
    }
    Driver::pay(g, lands);
    if let Some(discard) = discard {
        Driver::pick_object(g, discard);
    }
    settled(g, &[], TurnStep::PrecombatMain);
}

/// Seat 0's published row for the permanent printed as `oracle_id`.
fn row(g: &Game, oracle_id: &str, copied: Option<&str>) -> VisibleObject {
    let QueryResult::Complete(QueryValue::Observation(view)) = g.observe(P0, Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    view.view
        .objects
        .into_iter()
        .find(|o| {
            o.controller == P0
                && o.zone == Zone::Battlefield
                && o.oracle_id == oracle_id
                && o.copied_oracle_id.as_deref() == copied
        })
        .unwrap_or_else(|| panic!("no row for {oracle_id} as {copied:?}"))
}

#[test]
fn mirage_mirror_becomes_a_copy_until_end_of_turn() {
    let mut g = game();
    let [mirror, other, bears, forest, levitation, refuge] =
        [0, 1, 2, 10, 11, 12].map(|card| Driver::object(&g, card));
    let mirror_oracle = "6a84eda1-7e72-4b5a-849f-b6e177565aeb";
    settled(&mut g, &[], TurnStep::PrecombatMain);

    // The copy is a 2/2 Bears, published as one, and attacks.
    activate(&mut g, mirror, PRINTED, Some(bears), &[3, 4], None);
    let copy = g.characteristics(mirror).unwrap();
    assert_eq!(
        (copy.power, copy.toughness),
        (Some(2.into()), Some(2.into()))
    );
    row(&g, mirror_oracle, Some(BEARS));
    // The other Mirror makes a token with the copied enchantment's ability.
    activate(&mut g, other, PRINTED, Some(refuge), &[5, 6], None);
    activate(&mut g, other, PRINTED, None, &[7, 8], Some(forest));
    let tokens: Vec<_> = g
        .state
        .rules
        .tokens
        .values()
        .map(|t| &t.definition.name)
        .collect();
    assert_eq!(tokens, ["Pegasus Token"]);
    until(&mut g, &[], &[(mirror, P1)], |g, _| {
        g.state.rules.turn.step == TurnStep::PostcombatMain
    });
    assert_eq!(g.state.rules.players[1].life, 38.into());

    // Cleanup ends both copies; next turn the Mirror's own ability copies
    // Levitation, and seat 0's Bears is published with flying.
    until(&mut g, &[], &[], |g, _| g.state.rules.active == Some(P1));
    assert!(g.characteristics(mirror).unwrap().power.is_none());
    settled(&mut g, &[], TurnStep::PrecombatMain);
    row(&g, mirror_oracle, None);
    assert!(
        !row(&g, BEARS, None)
            .keywords
            .contains(&KeywordAbility::Flying)
    );
    activate(&mut g, mirror, PRINTED, Some(levitation), &[3, 4], None);
    let flying = row(&g, BEARS, None)
        .keywords
        .contains(&KeywordAbility::Flying);
    assert!(flying);
    assert_recoverable((&g).into());
}

/// Thespian's Stage becomes a copy of a Mountain except it has its copy
/// ability (CR 707.9a): it is a Mountain with that one gained ability. A
/// Mirror copying the Stage copies the exception too (CR 707.3), and its
/// gained ability resolves as the Stage's, making the Mirror an Island that
/// keeps it. Relm's Sketching's token copy of the Stage keeps it as well, and
/// taps for the Mountain's red, not the Stage's colourless.
#[test]
fn thespians_stage_becomes_a_copy_except_it_has_this_ability() {
    let mut g = game();
    let [mirror, mountain, stage, island] = [0, 3, 13, 14].map(|card| Driver::object(&g, card));
    let oracle = |name: &str| {
        g.prepared
            .catalog
            .definitions
            .iter()
            .find(|d| d.name == name)
            .unwrap()
            .oracle_id
            .clone()
    };
    let [stage_oracle, mirror_oracle, mountain_oracle, island_oracle] =
        ["Thespian's Stage", "Mirage Mirror", "Mountain", "Island"].map(oracle);
    let gained = vec![VisibleGainedAbility {
        oracle_id: stage_oracle.clone(),
        face: CardFace::Front,
        index: 0,
    }];
    settled(&mut g, &[], TurnStep::PrecombatMain);

    activate(&mut g, stage, PRINTED, Some(mountain), &[4, 5], None);
    let copy = row(&g, &stage_oracle, Some(&mountain_oracle));
    assert_eq!(copy.gained_abilities, gained);
    activate(&mut g, mirror, PRINTED, Some(stage), &[6, 7], None);
    let copy = row(&g, &mirror_oracle, Some(&mountain_oracle));
    assert_eq!(copy.gained_abilities, gained);
    activate(&mut g, mirror, GAINED, Some(island), &[8, 9], None);
    let copy = row(&g, &mirror_oracle, Some(&island_oracle));
    assert_eq!(copy.gained_abilities, gained);

    Driver::cast(&mut g, CardId(18));
    Driver::pick_object(&mut g, stage);
    Driver::pay(&mut g, &[14, 15, 16, 17]);
    settled(&mut g, &[], TurnStep::PrecombatMain);
    let QueryResult::Complete(QueryValue::Observation(view)) = g.observe(P0, Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    let token = view
        .view
        .objects
        .iter()
        .find(|o| o.token.is_some())
        .unwrap();
    assert_eq!(
        (token.copied_oracle_id.as_deref(), &token.gained_abilities),
        (Some(mountain_oracle.as_str()), &gained)
    );
    let token = g.state.rules.tokens.keys().next().unwrap();
    let token = g.state.rules.objects[token].id;
    Driver::action(&mut g, Action::ActivateMana { object: token });
    Driver::request(&mut g, u64::MAX);
    let pool: Vec<_> = g.state.rules.players[0]
        .mana
        .iter()
        .filter(|(_, n)| **n > Quantity::zero())
        .map(|(c, n)| (*c, n.clone()))
        .collect();
    assert_eq!(pool, [(Color::R, Quantity::from_u64(1))]);
    assert_recoverable((&g).into());
}
