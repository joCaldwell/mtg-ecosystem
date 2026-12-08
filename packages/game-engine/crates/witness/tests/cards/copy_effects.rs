//! A resolved copy effect (CR 707.2, 613.2a, 611.2c): Mirage Mirror becomes
//! a copy of a permanent until end of turn. The copy uses the copied
//! permanent's abilities and statics, and ends at cleanup (CR 514.2), when
//! the Mirror's own ability works again.
//!
//! Seat 0 controls two Mirrors (cards 0, 1), Grizzly Bears (2) and seven
//! Mountains (3-9), with a Forest (10) in hand; seat 1 controls Levitation
//! (11) and Pegasus Refuge (12).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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

const BEARS: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn game() -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [MIRAGE_MIRROR, LEVITATION, PEGASUS_REFUGE] {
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

/// Seat 0 activates `object`'s printed ability `index` at `target`, paying
/// with `lands` and then discarding `discard`, and it resolves.
fn activate(
    g: &mut Game,
    object: ObjectId,
    target: Option<ObjectId>,
    lands: &[u32],
    discard: Option<ObjectId>,
) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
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
    activate(&mut g, mirror, Some(bears), &[3, 4], None);
    let copy = g.characteristics(mirror).unwrap();
    assert_eq!(
        (copy.power, copy.toughness),
        (Some(2.into()), Some(2.into()))
    );
    row(&g, mirror_oracle, Some(BEARS));
    // The other Mirror makes a token with the copied enchantment's ability.
    activate(&mut g, other, Some(refuge), &[5, 6], None);
    activate(&mut g, other, None, &[7, 8], Some(forest));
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
    activate(&mut g, mirror, Some(levitation), &[3, 4], None);
    let flying = row(&g, BEARS, None)
        .keywords
        .contains(&KeywordAbility::Flying);
    assert!(flying);
    assert_recoverable((&g).into());
}
