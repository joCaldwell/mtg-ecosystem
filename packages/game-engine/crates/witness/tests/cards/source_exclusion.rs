//! "Other" in a permanent's own ability excludes that exact source
//! (CR 109.1, 201.5): board sets read at resolution (CR 608.2h), a choice
//! among "another creature you control" (CR 608.2d), and "for each other
//! [creature]" counts. The pronoun "it" of a pump names the source or the
//! trigger's event object (CR 608.2c, 603.10). Every positive case lowers
//! from current-cut source; spell "other", an "other" pump subject and
//! unproved exclusions reject by name. Targeted abilities enforce the same
//! source identity at announcement and resolution (CR 601.2c, 608.2b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const MOGG: &str = record!("088a63d4-22d2-4061-8aef-2aa3fc348639");
const NOVABLAST: &str = record!("c3aa2554-1cea-45e7-8fc7-1c09bd82fadb");
const EARTHSHAKER: &str = record!("cd6250ae-9079-4a62-8a70-0d94fbac21bc");
const VONDAM: &str = record!("28225bae-2d96-4352-b256-0c2ff4ef65e9");
const WAVECRASHER: &str = record!("30868d69-2ba3-4373-9d47-4bc8978f35d1");
const SKAAB: &str = record!("8fda6c20-04dc-4b60-9313-896a032ee5cb");
const PILEDRIVER: &str = record!("4d74d12b-1ffb-482f-8bac-635a8d4d32e9");
const MAULER: &str = record!("6ffbcaba-5437-4fb6-a2d6-e94b1e6dc1d2");
const FERVENT: &str = record!("6226db2b-d1a8-4c41-b802-67d3f65d2ca3");
const DEACON: &str = record!("123147b4-57d0-44cd-bdd5-a449ac86c1cb");
const SIGIL: &str = record!("87b5d197-4400-47ff-89a7-9aeeb7c9a0b4");
const IGNITION: &str = record!("f61680da-606e-4d16-b0a0-361aa5210901");
const AETHERJACKET: &str = record!("062c8e40-dea7-4df7-bcaa-f1d696fe61c3");
const TORCH_COURIER: &str = record!("34e2d6eb-aad4-4776-872e-cebab3938aa0");
const IMPERIAL_AEROSAUR: &str = record!("6889a555-6fde-4728-9cf2-715f0730efb7");
const MANIFOLD_KEY: &str = record!("370c37f7-2484-40e8-8fd9-c10cf6f5d5f2");
const GRAVITY_NEGATOR: &str = record!("18dcf3db-d6c6-4780-a931-546e71a3ae3f");
const MIRACULOUS_RECOVERY: &str = record!("cea73a4b-e10a-4517-a92b-24a08321009f");
const TOILS: &str = record!("a50be01d-821f-4fdc-b12a-4a1a76432a21");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");

/// A two-seat main-phase board whose catalog adds `cards`, each lowered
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

/// CR 601.2c, 602.2b, 608.2b: Aetherjacket excludes itself before it is
/// sacrificed. Returning its card before resolution creates a different
/// permanent (CR 400.7). The chosen noncreature artifact is still legal.
#[test]
fn aetherjacket_keeps_the_announced_source_identity_after_sacrifice() {
    let board = board(&[AETHERJACKET, MIRACULOUS_RECOVERY])
        .permanent_or_hand("Aetherjacket", 0, 0, false)
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Miraculous Recovery", 0, 0, true);
    let mut g = Game::new(lands(board, "Plains", 7).empty_libraries().prepare());
    let source = object(&g, 0);
    let ring = object(&g, 1);
    let targets = activate_first(&mut g, source);
    assert!(
        targets
            .index(&Candidate::Object { object: source })
            .is_none()
    );
    checked(&g);
    Driver::pick_object(&mut g, ring);
    Driver::pay(&mut g, &[3, 4]);
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: PlayerId(0) });
    let activation = g.state.rules.stack.last().unwrap().clone();
    assert_eq!(activation.source, Some(source));
    assert!(g.object_target_legal(&activation, 0, ring));
    checked(&g);

    Driver::cast(&mut g, CardId(2));
    let in_graveyard = object(&g, 0);
    Driver::pick_object(&mut g, in_graveyard);
    Driver::pay(&mut g, &[5, 6, 7, 8, 9]);
    for _ in 0..g.live_players().len() {
        Driver::pass(&mut g);
    }
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    assert_eq!(g.state.rules.stack.len(), 1);
    let returned = object(&g, 0);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_ne!(returned, source);
    assert!(g.object_target_legal(&activation, 0, returned));
    assert!(g.object_target_legal(&activation, 0, ring));
    checked(&g);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 1), Zone::Graveyard { owner: PlayerId(1) });
    checked(&g);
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

/// CR 603.3d: the one announced target gets both changes. The entering
/// creature is excluded even though its own trigger controls the choice.
#[test]
fn imperial_aerosaur_pumps_and_grants_flying_to_one_other_creature() {
    let board = board(&[IMPERIAL_AEROSAUR])
        .permanent_or_hand("Imperial Aerosaur", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    let mut g = Game::new(lands(board, "Plains", 4).empty_libraries().prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4, 5, 6]);
    let targets = settle(&mut g);
    assert!(
        matches!(targets.reason, Reason::Targets { .. }),
        "{targets:?}"
    );
    assert_eq!(targets.objects_offered(), [object(&g, 1)]);
    let bears = object(&g, 1);
    Driver::pick_object(&mut g, bears);
    settle(&mut g);
    assert_eq!(pt(&g, 1), (3.into(), 3.into()));
    assert_eq!(pt(&g, 2), (2.into(), 2.into()));
    assert!(g.current_keywords(bears).contains(&KeywordAbility::Flying));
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

/// CR 603.3d, 608.2b: missing or illegal sole targets prevent a payment choice.
#[test]
fn gravity_negator_never_offers_payment_without_a_legal_target() {
    let mut empty = Game::new(negator_board().empty_libraries().prepare());
    declare_negator_attack(&mut empty);
    assert_eq!(Driver::request(&mut empty, 1).reason, Reason::Priority);
    assert!(empty.state.rules.stack.is_empty());
    assert!(!tapped(&empty, 1));
    checked(&empty);

    let mut g = Game::new(
        negator_board()
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Unsummon", 1, 1, true)
            .permanent_or_hand("Island", 1, 1, false)
            .empty_libraries()
            .prepare(),
    );
    let bears = object(&g, 2);
    declare_negator_attack(&mut g);
    Driver::pick_object(&mut g, bears);
    let choice = Driver::request(&mut g, 1);
    assert_eq!(choice.reason, Reason::Priority);
    if choice.player == PlayerId(0) {
        Driver::pass(&mut g);
    }
    Driver::cast(&mut g, CardId(3));
    Driver::pick_object(&mut g, bears);
    Driver::pay(&mut g, &[4]);
    let choice = settle(&mut g);
    assert_eq!(choice.reason, Reason::Priority);
    assert!(g.state.rules.stack.is_empty());
    assert!(!tapped(&g, 1));
    assert_eq!(zone(&g, 2), Zone::Hand { owner: PlayerId(1) });
    checked(&g);
}

/// CR 115.3, 115.7d, 707.10c: the copy keeps the exclusion between Toils's
/// two occurrences. One original target may stay unchanged after leaving.
#[test]
fn toils_copy_rejects_duplicate_targets_and_keeps_an_illegal_original_slot() {
    let board = board(&[TOILS, TWINCAST])
        .permanent_or_hand("Toils of Night and Day", 0, 0, true)
        .permanent_or_hand("Unsummon", 0, 0, true)
        .permanent_or_hand("Twincast", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Forest", 1, 1, false);
    let mut g = Game::new(lands(board, "Island", 6).empty_libraries().prepare());
    let bears = object(&g, 3);
    let ring = object(&g, 4);
    let forest = object(&g, 5);
    Driver::cast(&mut g, CardId(0));
    let decision = Driver::request(&mut g, 1);
    g.respond(
        decision.player,
        decision.id,
        decision.entity_targets(
            [bears, ring]
                .into_iter()
                .map(|object| TargetEntity::Object { object })
                .collect(),
        ),
    )
    .unwrap();
    Driver::pay(&mut g, &[6, 7, 8]);
    let original = g.state.rules.stack.last().unwrap().id;

    Driver::cast(&mut g, CardId(1));
    Driver::pick_object(&mut g, bears);
    Driver::pay(&mut g, &[9]);
    for _ in 0..g.live_players().len() {
        Driver::pass(&mut g);
    }
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    assert_eq!(zone(&g, 3), Zone::Hand { owner: PlayerId(1) });

    Driver::cast(&mut g, CardId(2));
    let decision = Driver::request(&mut g, 1);
    let answer = decision
        .pick_one(&Candidate::Stack { stack: original })
        .unwrap();
    g.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(&mut g, &[10, 11]);
    let decision = settle(&mut g);
    assert_eq!(decision.reason, Reason::ResolveEntityChoice);
    let retarget = |first, second| {
        decision.entity_targets(
            [first, second]
                .into_iter()
                .map(|object| TargetEntity::Object { object })
                .collect(),
        )
    };
    let duplicate = retarget(ring, ring);
    assert!(g.respond(decision.player, decision.id, duplicate).is_err());
    checked(&g);
    // The old Bears incarnation is no longer projectable. An empty pick
    // keeps it without making it a candidate for a new target.
    assert!(
        !decision
            .candidates
            .contains(&Candidate::Object { object: bears })
    );
    let forest_pick = decision.test_index(Candidate::Object { object: forest });
    g.respond(
        decision.player,
        decision.id,
        Answer::Pick {
            picks: vec![vec![], vec![forest_pick]],
        },
    )
    .unwrap();
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    let copy = g.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, original);
    assert_eq!(copy.targets, [bears, forest]);
    assert!(!g.object_target_legal(copy, 0, bears));
    assert!(g.object_target_legal(copy, 1, forest));
    checked(&g);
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

/// Novablast Wurm: "Whenever this creature attacks, destroy all other
/// creatures." The attacking Wurm survives its own wipe.
#[test]
fn novablast_wurm_destroys_every_other_creature() {
    let mut g = Game::new(
        board(&[NOVABLAST])
            .permanent_or_hand("Novablast Wurm", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .empty_libraries()
            .prepare(),
    );
    attack(&mut g, &[0], no_choice);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 1), Zone::Graveyard { owner: PlayerId(0) });
    assert_eq!(zone(&g, 2), Zone::Graveyard { owner: PlayerId(1) });
    checked(&g);
}

/// Earthshaker Giant's and Syr Vondam's "other creatures you control get
/// ... and gain ..." pump and grant over one "other" subject, a context the
/// block account declines, so both reject whole.
#[test]
fn other_creature_pump_and_grant_rejects_its_other_context() {
    for raw in [EARTHSHAKER, VONDAM] {
        crate::account_rejects(raw, "account:other:context");
    }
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

/// Havengul Skaab: "Whenever this creature attacks, return another creature
/// you control to its owner's hand." Alone, it returns nothing (not
/// itself); beside another creature, that creature returns.
#[test]
fn havengul_skaab_never_returns_itself() {
    let alone = board(&[SKAAB])
        .permanent_or_hand("Havengul Skaab", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    let mut g = Game::new(alone.empty_libraries().prepare());
    attack(&mut g, &[0], no_choice);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 1), Zone::Battlefield);
    checked(&g);

    let paired = board(&[SKAAB])
        .permanent_or_hand("Havengul Skaab", 0, 0, false)
        .permanent_or_hand("Llanowar Elves", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    let mut g = Game::new(paired.empty_libraries().prepare());
    let elves = object(&g, 1);
    attack(&mut g, &[0], |g, d| {
        assert_eq!(d.candidates, vec![Candidate::Object { object: elves }]);
        g.respond(
            d.player,
            d.id,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        )
        .unwrap();
    });
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 1), Zone::Hand { owner: PlayerId(0) });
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

/// Kavu Mauler: "it gets +1/+1 until end of turn for each other attacking
/// Kavu." A non-attacking Mauler is not counted.
#[test]
fn kavu_mauler_counts_only_other_attacking_kavu() {
    let mut g = Game::new(
        board(&[MAULER])
            .permanent_or_hand("Kavu Mauler", 0, 0, false)
            .permanent_or_hand("Kavu Mauler", 0, 0, false)
            .permanent_or_hand("Kavu Mauler", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    attack(&mut g, &[0, 1], no_choice);
    assert_eq!(pt(&g, 0), (5.into(), 5.into()));
    assert_eq!(pt(&g, 1), (5.into(), 5.into()));
    assert_eq!(pt(&g, 2), (4.into(), 4.into()));
    checked(&g);
}

/// Fervent Charge: "Whenever a creature you control attacks, it gets +2/+2
/// until end of turn." "It" is each attack's own creature, not the
/// enchantment and not a creature that stayed home.
#[test]
fn fervent_charge_pumps_each_attacking_creature_it_names() {
    let mut g = Game::new(
        board(&[FERVENT])
            .permanent_or_hand("Fervent Charge", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    attack(&mut g, &[1, 2], no_choice);
    assert_eq!(pt(&g, 1), (3.into(), 3.into()));
    assert_eq!(pt(&g, 2), (4.into(), 4.into()));
    assert_eq!(pt(&g, 3), (2.into(), 2.into()));
    checked(&g);
}

/// Vile Deacon: "it gets +X/+X until end of turn, where X is the number of
/// Clerics on the battlefield." X counts every Cleric, itself included.
#[test]
fn vile_deacon_pumps_itself_by_every_cleric() {
    let mut g = Game::new(
        board(&[DEACON])
            .permanent_or_hand("Vile Deacon", 0, 0, false)
            .permanent_or_hand("Soul's Attendant", 0, 0, false)
            .permanent_or_hand("Soul's Attendant", 1, 1, false)
            .empty_libraries()
            .prepare(),
    );
    attack(&mut g, &[0], no_choice);
    assert_eq!(pt(&g, 0), (5.into(), 5.into()));
    assert_eq!(pt(&g, 1), (1.into(), 1.into()));
    checked(&g);
}

/// A spell's "other" names its announced target, which no board set
/// excludes: the block account declines Sigil Blessing's "other" context
/// and Chandra's Ignition's "each other creature", whose "other" has no
/// board set to exclude its target from.
#[test]
fn spell_other_rejects_by_name() {
    crate::account_rejects(SIGIL, "account:other:context");
    crate::account_rejects(IGNITION, "account:other:context");
}
