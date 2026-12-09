//! "Other" in a permanent's own ability excludes that exact source
//! (CR 109.1, 201.5): board sets read at resolution (CR 608.2h), a choice
//! among "another creature you control" (CR 608.2d), and "for each other
//! [creature]" counts. The pronoun "it" of a pump names the source or the
//! trigger's event object (CR 608.2c, 603.10). Every positive case lowers
//! from current-cut source; spell "other", an "other" pump subject and
//! unproved exclusions reject by name. Targeted abilities enforce the same
//! source identity at announcement and resolution (CR 601.2c, 608.2b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::record;

const MOGG: &str = record!("088a63d4-22d2-4061-8aef-2aa3fc348639");
const WAVECRASHER: &str = record!("30868d69-2ba3-4373-9d47-4bc8978f35d1");
const PILEDRIVER: &str = record!("4d74d12b-1ffb-482f-8bac-635a8d4d32e9");
const TORCH_COURIER: &str = record!("34e2d6eb-aad4-4776-872e-cebab3938aa0");
const MANIFOLD_KEY: &str = record!("370c37f7-2484-40e8-8fd9-c10cf6f5d5f2");
const GRAVITY_NEGATOR: &str = record!("18dcf3db-d6c6-4780-a931-546e71a3ae3f");

/// A main-phase board whose catalog adds `cards`, each lowered
/// from frozen source with `Executes` qualification.
fn board(cards: &[&str]) -> Board {
    let catalog = mtg_witness::catalog_executes(cards);
    Board::from_catalog(catalog, "source-exclusion")
}

fn lands(mut board: Board, name: &str, count: usize) -> Board {
    board = board.battlefield_n(0, name, count);
    board
}

fn tapped(g: &Game, card: u32) -> bool {
    g.current(g.obj(card)).unwrap().tapped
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
            .battlefield(0, "Torch Courier")
            .battlefield(0, "Grizzly Bears")
            .empty_libraries()
            .prepare(),
    );
    let source = g.obj(0);
    let bears = g.obj(1);
    let targets = activate_first(&mut g, source);
    assert!(
        targets
            .index(&Candidate::Object { object: source })
            .is_none()
    );
    Driver::pick_object(&mut g, bears);
    settle(&mut g);
    assert_eq!(
        g.card_zone(0).unwrap(),
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert!(g.current_keywords(bears).contains(&KeywordAbility::Haste));
    g.checked_recoverable();
}

#[test]
fn manifold_key_excludes_the_noncreature_source_and_untaps_another_artifact() {
    let mut g = Game::new(
        board(&[MANIFOLD_KEY])
            .battlefield(0, "Manifold Key")
            .battlefield(0, "Sol Ring")
            .empty_libraries()
            .prepare(),
    );
    let key = g.obj(0);
    let ring = g.obj(1);
    let targets = activate_first(&mut g, key);
    assert_eq!(targets.objects_offered(), [ring]);
    Driver::pick_object(&mut g, ring);
    Driver::pay(&mut g, &[1]);
    assert!(tapped(&g, 1));
    settle(&mut g);
    assert!(tapped(&g, 0));
    assert!(!tapped(&g, 1));
    g.checked_recoverable();
}

fn negator_board() -> Board {
    board(&[GRAVITY_NEGATOR])
        .step(TurnStep::BeginningCombat)
        .battlefield(0, "Gravity Negator")
        .battlefield(0, "Sol Ring")
}

fn declare_negator_attack(g: &mut Game) {
    for _ in 0..8 {
        let choice = Driver::request(g, 1);
        match choice.reason {
            Reason::Priority => Driver::pass(g),
            Reason::Attackers => {
                let attack = choice.attack(vec![(g.obj(0), PlayerId(1))]);
                g.reply(&choice, attack);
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
                .battlefield(1, "Grizzly Bears")
                .empty_libraries()
                .prepare(),
        );
        let bears = g.obj(2);
        declare_negator_attack(&mut g);
        let choice = Driver::request(&mut g, 1);
        assert!(matches!(choice.reason, Reason::Targets { .. }));
        assert_eq!(choice.objects_offered(), [bears]);
        assert!(!tapped(&g, 1));
        g.checked_recoverable();
        Driver::pick_object(&mut g, bears);

        let choice = settle(&mut g);
        assert_eq!(choice.reason, Reason::OptionalEffect);
        assert_eq!(choice.player, PlayerId(0));
        assert!(!g.current_keywords(bears).contains(&KeywordAbility::Flying));
        g.checked_recoverable();
        let answer = choice.pick_one(&Candidate::Flag { flag }).unwrap();
        g.reply(&choice, answer);
        if paid {
            g.checked_recoverable();
            Driver::pay(&mut g, &[1]);
        }
        assert_eq!(settle(&mut g).reason, Reason::Priority);
        assert_eq!(tapped(&g, 1), paid);
        assert_eq!(
            g.current_keywords(bears).contains(&KeywordAbility::Flying),
            paid
        );
        g.checked_recoverable();
    }
}

/// Declare `attackers` against seat 1 and stop once every attack trigger
/// has resolved in the declare attackers step, answering any object choice
/// with `pick`.
fn attack(g: &mut Game, attackers: &[u32], mut pick: impl FnMut(&mut Game, &Decision<Rules>)) {
    let attackers: Vec<_> = attackers.iter().map(|card| g.obj(*card)).collect();
    let mut declared = false;
    for _ in 0..64 {
        let d = g.req();
        match &d.reason {
            Reason::Attackers => {
                let answer = d.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect());
                g.reply(&d, answer);
                declared = true;
            }
            Reason::Priority if declared && g.state.rules.stack.is_empty() => {
                assert_eq!(g.state.rules.turn.step, TurnStep::DeclareAttackers);
                return;
            }
            Reason::Priority => Driver::pass(g),
            Reason::OrderTriggers => {
                let order = (0..u32::try_from(d.candidates.len()).unwrap()).collect();
                g.reply(&d, Answer::Order { order });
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
        .hand(0, "Shrieking Mogg")
        .battlefield(0, "Llanowar Elves")
        .battlefield(1, "Colossal Dreadmaw");
    let mut g = Game::new(lands(board, "Mountain", 2).empty_libraries().prepare());
    g.actual_journal = Some(Box::default());
    g.play_spell(0).pay(&[3, 4]).to_priority();
    settle(&mut g);
    assert_eq!(g.card_zone(0).unwrap(), Zone::Battlefield);
    assert!(!tapped(&g, 0));
    assert!(tapped(&g, 1));
    assert!(tapped(&g, 2));
    let [elf, dreadmaw] = [g.obj(1), g.obj(2)];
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
    g.checked_recoverable();
}

/// Yarok's Wavecrasher: "return another creature you control to its owner's
/// hand." Only the controller's other creatures are offered.
#[test]
fn yaroks_wavecrasher_offers_only_another_creature_you_control() {
    let board = board(&[WAVECRASHER])
        .hand(0, "Yarok's Wavecrasher")
        .battlefield(0, "Llanowar Elves")
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Colossal Dreadmaw");
    let mut g = Game::new(lands(board, "Island", 4).empty_libraries().prepare());
    g.play_spell(0).pay(&[4, 5, 6, 7]).to_priority();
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
    assert!(offered.contains(&g.obj(1)) && offered.contains(&g.obj(2)));
    let pick = d.index(&Candidate::Object { object: g.obj(1) }).unwrap();
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![pick]],
        },
    )
    .unwrap();
    settle(&mut g);
    assert_eq!(g.card_zone(0).unwrap(), Zone::Battlefield);
    assert_eq!(g.card_zone(1).unwrap(), Zone::Hand { owner: PlayerId(0) });
    assert_eq!(g.card_zone(2).unwrap(), Zone::Battlefield);
    g.checked_recoverable();
}

/// Goblin Piledriver: "it gets +2/+0 until end of turn for each other
/// attacking Goblin." Two attack together: each counts only the other.
#[test]
fn goblin_piledriver_counts_only_other_attacking_goblins() {
    let cards = [PILEDRIVER];
    let mut g = Game::new(
        board(&cards)
            .battlefield_n(0, "Goblin Piledriver", 2)
            .empty_libraries()
            .prepare(),
    );
    attack(&mut g, &[0, 1], no_choice);
    assert_eq!(g.pt(g.obj(0)), (3.into(), 2.into()));
    assert_eq!(g.pt(g.obj(1)), (3.into(), 2.into()));
    g.checked_recoverable();

    let mut alone = Game::new(
        board(&cards)
            .battlefield_n(0, "Goblin Piledriver", 2)
            .empty_libraries()
            .prepare(),
    );
    attack(&mut alone, &[0], no_choice);
    assert_eq!(alone.pt(alone.obj(0)), (1.into(), 2.into()));
    alone.checked_recoverable();
}
