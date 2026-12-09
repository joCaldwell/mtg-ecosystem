//! "Other" in a permanent's own ability excludes that exact source
//! (CR 109.1, 201.5): board sets read at resolution (CR 608.2h), a choice
//! among "another creature you control" (CR 608.2d), and "for each other
//! [creature]" counts. The pronoun "it" of a pump names the source or the
//! trigger's event object (CR 608.2c, 603.10). Every positive case lowers
//! from current-cut source; spell "other", an "other" pump subject and
//! unproved exclusions reject by name. Targeted abilities enforce the same
//! source identity at announcement and resolution (CR 601.2c, 608.2b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const MOGG: &str = record!("088a63d4-22d2-4061-8aef-2aa3fc348639");
const WAVECRASHER: &str = record!("30868d69-2ba3-4373-9d47-4bc8978f35d1");
const PILEDRIVER: &str = record!("4d74d12b-1ffb-482f-8bac-635a8d4d32e9");
const TORCH_COURIER: &str = record!("34e2d6eb-aad4-4776-872e-cebab3938aa0");
const MANIFOLD_KEY: &str = record!("370c37f7-2484-40e8-8fd9-c10cf6f5d5f2");
const GRAVITY_NEGATOR: &str = record!("18dcf3db-d6c6-4780-a931-546e71a3ae3f");

/// A main-phase board whose catalog adds `cards`, each lowered
/// from frozen source with `Executes` qualification.
fn board(cards: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for &raw in cards {
        let result = mtg_witness::compile_pinned(raw);
        let CompileResult::Lowered { definition } = result else {
            panic!("source exclusion witness rejected: {result:?}");
        };
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "source-exclusion").step(TurnStep::PrecombatMain)
}

fn lands(mut board: Board, name: &str, count: usize) -> Board {
    for _ in 0..count {
        board = board.permanent_or_hand(name, 0, 0, false);
    }
    board
}

fn object(g: &Game, card: u32) -> ObjectId {
    Driver::object(g, card)
}

fn zone(g: &Game, card: u32) -> Zone {
    g.state.rules.objects[&CardId(card)].zone
}

fn tapped(g: &Game, card: u32) -> bool {
    g.current(object(g, card)).unwrap().tapped
}

fn pt(g: &Game, card: u32) -> (Quantity, Quantity) {
    let c = g.characteristics(object(g, card)).unwrap();
    (c.power.unwrap(), c.toughness.unwrap())
}

/// State validation, an exact snapshot round trip and journal recovery at
/// both quanta in every trace mode.
fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Pass priority until the stack is empty (or a non-priority decision).
fn settle(g: &mut Game) -> Decision<Rules> {
    for _ in 0..32 {
        let d = Driver::request(g, 1);
        if d.reason != Reason::Priority || g.state.rules.stack.is_empty() {
            return d;
        }
        Driver::pass(g);
    }
    panic!("the stack did not settle");
}

fn activate_first(g: &mut Game, source: ObjectId) -> Decision<Rules> {
    Driver::action(
        g,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let decision = Driver::request(g, 1);
    assert!(matches!(decision.reason, Reason::Targets { .. }));
    decision
}

#[test]
fn torch_courier_excludes_itself_and_grants_haste_to_its_target() {
    let mut g = Game::new(
        board(&[TORCH_COURIER])
            .permanent_or_hand("Torch Courier", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let source = object(&g, 0);
    let bears = object(&g, 1);
    let targets = activate_first(&mut g, source);
    assert!(
        targets
            .index(&Candidate::Object { object: source })
            .is_none()
    );
    Driver::pick_object(&mut g, bears);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: PlayerId(0) });
    assert!(g.current_keywords(bears).contains(&KeywordAbility::Haste));
    checked(&g);
}

#[test]
fn manifold_key_excludes_the_noncreature_source_and_untaps_another_artifact() {
    let mut g = Game::new(
        board(&[MANIFOLD_KEY])
            .permanent_or_hand("Manifold Key", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let key = object(&g, 0);
    let ring = object(&g, 1);
    let targets = activate_first(&mut g, key);
    assert_eq!(targets.objects_offered(), [ring]);
    Driver::pick_object(&mut g, ring);
    Driver::pay(&mut g, &[1]);
    assert!(tapped(&g, 1));
    settle(&mut g);
    assert!(tapped(&g, 0));
    assert!(!tapped(&g, 1));
    checked(&g);
}

fn negator_board() -> Board {
    board(&[GRAVITY_NEGATOR])
        .step(TurnStep::BeginningCombat)
        .permanent_or_hand("Gravity Negator", 0, 0, false)
        .permanent_or_hand("Sol Ring", 0, 0, false)
}

fn declare_negator_attack(g: &mut Game) {
    for _ in 0..8 {
        let choice = Driver::request(g, 1);
        match choice.reason {
            Reason::Priority => Driver::pass(g),
            Reason::Attackers => {
                let attack = choice.attack(vec![(object(g, 0), PlayerId(1))]);
                g.respond(choice.player, choice.id, attack).unwrap();
                return;
            }
            reason => panic!("unexpected decision before declaring attackers: {reason:?}"),
        }
    }
    panic!("did not reach the declaration of attackers");
}

/// CR 603.3d, 118.12: the target is announced before the resolution payment.
/// Only paying grants flying, and the source and a noncreature cannot be chosen.
#[test]
fn gravity_negator_announces_the_other_creature_before_optional_payment() {
    for (flag, paid) in [(Flag::Accept, true), (Flag::Decline, false)] {
        let mut g = Game::new(
            negator_board()
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .empty_libraries()
                .prepare(),
        );
        let bears = object(&g, 2);
        declare_negator_attack(&mut g);
        let choice = Driver::request(&mut g, 1);
        assert!(matches!(choice.reason, Reason::Targets { .. }));
        assert_eq!(choice.objects_offered(), [bears]);
        assert!(!tapped(&g, 1));
        checked(&g);
        Driver::pick_object(&mut g, bears);

        let choice = settle(&mut g);
        assert_eq!(choice.reason, Reason::OptionalEffect);
        assert_eq!(choice.player, PlayerId(0));
        assert!(!g.current_keywords(bears).contains(&KeywordAbility::Flying));
        checked(&g);
        let answer = choice.pick_one(&Candidate::Flag { flag }).unwrap();
        g.respond(choice.player, choice.id, answer).unwrap();
        if paid {
            checked(&g);
            Driver::pay(&mut g, &[1]);
        }
        assert_eq!(settle(&mut g).reason, Reason::Priority);
        assert_eq!(tapped(&g, 1), paid);
        assert_eq!(
            g.current_keywords(bears).contains(&KeywordAbility::Flying),
            paid
        );
        checked(&g);
    }
}

/// Declare `attackers` against seat 1 and stop once every attack trigger
/// has resolved in the declare attackers step, answering any object choice
/// with `pick`.
fn attack(g: &mut Game, attackers: &[u32], mut pick: impl FnMut(&mut Game, &Decision<Rules>)) {
    let attackers: Vec<_> = attackers.iter().map(|card| object(g, *card)).collect();
    let mut declared = false;
    for _ in 0..64 {
        let d = Driver::request(g, u64::MAX);
        match &d.reason {
            Reason::Attackers => {
                let answer = d.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect());
                g.respond(d.player, d.id, answer).unwrap();
                declared = true;
            }
            Reason::Priority if declared && g.state.rules.stack.is_empty() => {
                assert_eq!(g.state.rules.turn.step, TurnStep::DeclareAttackers);
                return;
            }
            Reason::Priority => Driver::pass(g),
            Reason::OrderTriggers => {
                let order = (0..u32::try_from(d.candidates.len()).unwrap()).collect();
                g.respond(d.player, d.id, Answer::Order { order }).unwrap();
            }
            Reason::ResolveObjectChoice => pick(g, &d),
            other => panic!("unexpected decision {other:?}"),
        }
    }
    panic!("attack triggers did not resolve");
}

fn no_choice(_: &mut Game, d: &Decision<Rules>) {
    panic!("unexpected object choice {d:?}");
}

/// Shrieking Mogg: "When this creature enters, tap all other creatures."
/// Every creature but the entering Mogg is tapped, on both sides.
#[test]
fn shrieking_mogg_taps_every_creature_but_itself() {
    let board = board(&[MOGG])
        .permanent_or_hand("Shrieking Mogg", 0, 0, true)
        .permanent_or_hand("Llanowar Elves", 0, 0, false)
        .permanent_or_hand("Colossal Dreadmaw", 1, 1, false);
    let mut g = Game::new(lands(board, "Mountain", 2).empty_libraries().prepare());
    g.actual_journal = Some(Box::default());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4]);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert!(!tapped(&g, 0));
    assert!(tapped(&g, 1));
    assert!(tapped(&g, 2));
    let [elf, dreadmaw] = [object(&g, 1), object(&g, 2)];
    let journal = g.actual_journal.take().unwrap();
    let changes: Vec<_> = journal
        .actuals
        .iter()
        .filter_map(|member| match member.facet(FacetKind::TapStatus) {
            Some(Facet::TapStatus {
                object,
                tapped: true,
                ..
            }) if *object == elf || *object == dreadmaw => member.group.as_ref(),
            _ => None,
        })
        .collect();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0], changes[1]);
    checked(&g);
}

/// Yarok's Wavecrasher: "return another creature you control to its owner's
/// hand." Only the controller's other creatures are offered.
#[test]
fn yaroks_wavecrasher_offers_only_another_creature_you_control() {
    let board = board(&[WAVECRASHER])
        .permanent_or_hand("Yarok's Wavecrasher", 0, 0, true)
        .permanent_or_hand("Llanowar Elves", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Colossal Dreadmaw", 1, 1, false);
    let mut g = Game::new(lands(board, "Island", 4).empty_libraries().prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[4, 5, 6, 7]);
    let d = settle(&mut g);
    assert_eq!(d.reason, Reason::ResolveObjectChoice);
    let offered: Vec<_> = d
        .candidates
        .iter()
        .filter_map(|c| match c {
            Candidate::Object { object } => Some(*object),
            _ => None,
        })
        .collect();
    assert_eq!(offered.len(), 2, "{offered:?}");
    assert!(offered.contains(&object(&g, 1)) && offered.contains(&object(&g, 2)));
    let pick = d
        .index(&Candidate::Object {
            object: object(&g, 1),
        })
        .unwrap();
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![pick]],
        },
    )
    .unwrap();
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 1), Zone::Hand { owner: PlayerId(0) });
    assert_eq!(zone(&g, 2), Zone::Battlefield);
    checked(&g);
}

/// Goblin Piledriver: "it gets +2/+0 until end of turn for each other
/// attacking Goblin." Two attack together: each counts only the other.
#[test]
fn goblin_piledriver_counts_only_other_attacking_goblins() {
    let cards = [PILEDRIVER];
    let mut g = Game::new(
        board(&cards)
            .permanent_or_hand("Goblin Piledriver", 0, 0, false)
            .permanent_or_hand("Goblin Piledriver", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    attack(&mut g, &[0, 1], no_choice);
    assert_eq!(pt(&g, 0), (3.into(), 2.into()));
    assert_eq!(pt(&g, 1), (3.into(), 2.into()));
    checked(&g);

    let mut alone = Game::new(
        board(&cards)
            .permanent_or_hand("Goblin Piledriver", 0, 0, false)
            .permanent_or_hand("Goblin Piledriver", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    attack(&mut alone, &[0], no_choice);
    assert_eq!(pt(&alone, 0), (1.into(), 2.into()));
    checked(&alone);
}
