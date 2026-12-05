//! Exiling from the top of a library until a card is found, from frozen
//! R7-2 source. Cascade (CR 702.85a-c): when you cast the spell, exile
//! cards one at a time until a nonland card with lesser mana value than the
//! spell is exiled (CR 202.3e); you may cast it without paying its mana cost
//! while the trigger resolves (CR 608.2g, 118.9); every card still exiled
//! then goes beneath your library in a random order (CR 401.4). Discover N
//! (CR 701.57a) finds a nonland card with mana value N or less and puts it
//! into your hand if you don't cast it. Every finished resolution replays in
//! all trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;
use std::collections::BTreeSet;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const BLOODBRAID_ELF: &str = r7!("3f0c9466-5ab9-4205-a84f-b4b27b5a678e");
const BITUMINOUS_BLAST: &str = r7!("d291d8f7-bb67-470c-8794-cd553c91e5cc");
const ETALI_PRIMAL_STORM: &str = r7!("078def07-ae5d-4591-8db6-d156834aab97");
const DARING_DISCOVERY: &str = r7!("a9564593-b5a6-4a83-be1e-2af8caf647d7");
const PRIMORDIAL_GNAWER: &str = r7!("80ca6596-9763-4310-b30b-7153ade9f567");
const HIDDEN_NURSERY: &str = r7!("1a26e2d6-6bfc-4cdc-9bd6-8b37a9be2961");
const BRAZEN_BORROWER: &str =
    include_str!("../../../../tests/fixtures/cards/c7b044c3-3cfa-407e-bf20-2875e8e04b7b.json");
const ASSAULT_BATTERY: &str =
    include_str!("../../../../tests/fixtures/cards/fcdeb83f-531c-4087-9254-7f19eb065f00.json");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn board() -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        BLOODBRAID_ELF,
        BITUMINOUS_BLAST,
        ETALI_PRIMAL_STORM,
        DARING_DISCOVERY,
        PRIMORDIAL_GNAWER,
        HIDDEN_NURSERY,
    ] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("cascade witness failed to lower: {result:?}");
        };
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog.definitions.push(*definition);
    }
    for raw in [BRAZEN_BORROWER, ASSAULT_BATTERY] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("two-face witness failed to lower: {result:?}");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "cascade")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([17; 32])
}

fn bolt_player(g: &mut Game) {
    let d = next_choice(g);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let answer = d.entity_targets(vec![TargetEntity::Player { player: P1 }]);
    g.respond(d.player, d.id, answer).unwrap();
}

/// State validation and an exact snapshot round trip.
fn checked(g: &Game) {
    assert_restorable(g);
}

/// Pass priority until a choice other than priority is asked.
fn next_choice(g: &mut Game) -> Decision<Rules> {
    for _ in 0..24 {
        let d = Driver::request(g, 1);
        if d.reason != Reason::Priority {
            checked(g);
            return d;
        }
        assert!(
            !g.state.rules.stack.is_empty(),
            "stack emptied before a choice"
        );
        Driver::pass(g);
    }
    panic!("no resolution choice");
}

/// Resolve to an empty stack, then prove replay from the journal.
fn settle(g: &mut Game) {
    for _ in 0..32 {
        let d = Driver::request(g, 1);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            checked(g);
            assert_recoverable((&*g).into());
            return;
        }
        Driver::pass(g);
    }
    panic!("no empty-stack priority");
}

fn objects(d: &Decision<Rules>) -> Vec<ObjectId> {
    d.candidates
        .iter()
        .filter_map(|candidate| match candidate {
            Candidate::Action {
                action: Action::Cast { card },
            } => Some(*card),
            _ => None,
        })
        .collect()
}

fn zone(g: &Game, card: u32) -> Zone {
    g.zone(Driver::object(g, card)).unwrap()
}

fn life_after(g: &Game, player: PlayerId, damage: i64) -> Quantity {
    let mut expected = g.state.rules.players[player.0 as usize].life.clone();
    expected.subtract(&damage.into());
    expected
}

fn library(g: &Game, player: PlayerId) -> Vec<u32> {
    g.state.rules.libraries[&player]
        .iter()
        .map(|card| card.0)
        .collect()
}

/// The free-cast offer: Decline plus exactly `offered`.
fn offer(g: &mut Game, offered: &[u32]) -> Decision<Rules> {
    let d = next_choice(g);
    assert_eq!(
        (d.player, &d.reason),
        (P0, &Reason::OptionalEffect),
        "{d:?}"
    );
    assert!(d.candidates.contains(&Candidate::Flag {
        flag: Flag::Decline
    }));
    let expected: Vec<_> = offered
        .iter()
        .map(|&card| Driver::object(g, card))
        .collect();
    assert_eq!(objects(&d), expected);
    d
}

fn pick(g: &mut Game, d: &Decision<Rules>, card: u32) {
    let object = Driver::object(g, card);
    let answer = d
        .pick_one(&Candidate::Action {
            action: Action::Cast { card: object },
        })
        .unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

fn decline(g: &mut Game, d: &Decision<Rules>) {
    let answer = d
        .pick_one(&Candidate::Flag {
            flag: Flag::Decline,
        })
        .unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

fn target(g: &mut Game, entity: TargetEntity) {
    let d = next_choice(g);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let answer = d.entity_targets(vec![entity]);
    g.respond(d.player, d.id, answer).unwrap();
}

/// CR 601.2g-h: the payment step still opens, for a total cost of zero.
fn free(g: &mut Game) {
    let d = Driver::request(g, 1);
    assert_eq!(d.reason, Reason::Mana { source: None }, "{d:?}");
    let Shape::Pay { cost, .. } = &d.shape else {
        panic!("{d:?}");
    };
    assert!(
        cost.generic == Quantity::zero() && cost.colored.is_empty(),
        "{cost:?}"
    );
    Driver::pay(g, &[]);
}

/// Card 0 Bloodbraid Elf in hand, 1-2 Mountain, 3-4 Forest, then `top`
/// from card 5 above two Islands in each library. The Elf is cast.
fn elf(top: &[&str]) -> Game {
    let mut b = board()
        .permanent_or_hand("Bloodbraid Elf", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false);
    for name in top {
        b = b.library_card(name, 0);
    }
    let mut g = Game::new(b.libraries("Island", 2).prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    g
}

#[test]
fn cascade_publishes_the_same_prefix_when_only_the_unseen_suffix_differs() {
    let mut left = elf(&["Island", "Grizzly Bears", "Forest", "Lightning Bolt"]);
    let mut right = elf(&["Island", "Grizzly Bears", "Lightning Bolt", "Forest"]);
    let a = offer(&mut left, &[6]);
    let b = offer(&mut right, &[6]);
    let observe = |game: &Game, seat| {
        let QueryResult::Complete(QueryValue::Observation(view)) =
            game.observe(seat, Budget::unlimited())
        else {
            panic!("cascade observation");
        };
        view
    };
    for seat in [P0, P1] {
        assert_eq!(observe(&left, seat), observe(&right, seat));
    }
    for (game, request) in [(&mut left, a), (&mut right, b)] {
        let revealed = game
            .trace()
            .occurrences()
            .filter_map(|row| {
                row.actual
                    .movement
                    .as_ref()
                    .filter(|movement| movement.destination == Zone::Exile)
                    .map(|movement| movement.previous.card)
            })
            .collect::<Vec<_>>();
        assert_eq!(revealed, [CardId(5), CardId(6)]);
        decline(game, &request);
        settle(game);
    }
    for seat in [P0, P1] {
        assert_eq!(observe(&left, seat), observe(&right, seat));
    }
}

/// Bloodbraid Elf (mana value 4) exiles the Island, Colossal Dreadmaw
/// (6) and a second Elf (4, not less), then stops at Grizzly Bears (2),
/// which is the only card offered. Lightning Bolt below it is never
/// exiled. The Bears are cast free above the Elf, and the three passed
/// cards go beneath the two Islands in a random order.
#[test]
fn bloodbraid_elf_cascades_past_lands_and_equal_or_greater_mana_values() {
    let mut g = elf(&[
        "Island",
        "Colossal Dreadmaw",
        "Bloodbraid Elf",
        "Grizzly Bears",
        "Lightning Bolt",
    ]);
    let d = offer(&mut g, &[8]);
    for card in [5, 6, 7, 8] {
        assert_eq!(zone(&g, card), Zone::Exile);
    }
    assert_eq!(library(&g, P0), [9, 10, 11]);
    pick(&mut g, &d, 8);
    free(&mut g);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 8), Zone::Battlefield);
    let library = library(&g, P0);
    assert_eq!(library[..3], [9, 10, 11]);
    assert_eq!(
        library[3..].iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([5, 6, 7])
    );
}

/// With no nonland card of lesser mana value, the whole library is exiled
/// one card at a time, nothing is offered, and every card goes back
/// beneath in a random order.
#[test]
fn cascade_finding_nothing_returns_the_whole_library() {
    let mut g = elf(&["Colossal Dreadmaw"]);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(
        library(&g, P0).into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([5, 6, 7])
    );
}

/// Bloodbraid Elf (4) finds Brazen Borrower (3). Its Adventure, Petty
/// Theft (2), is offered beside the creature, since cascade lets you cast
/// either face whose resulting spell has lesser mana value (CR 702.85a,
/// 715.3). Petty Theft returns the opponent's Bears, and the Borrower goes
/// on an adventure in exile (CR 715.4).
#[test]
fn cascade_offers_each_face_of_an_adventurer() {
    let mut g = Game::new(
        board()
            .permanent_or_hand("Bloodbraid Elf", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .library_card("Brazen Borrower", 0)
            .libraries("Island", 2)
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    let d = offer(&mut g, &[6]);
    let card = Driver::object(&g, 6);
    assert!(d.candidates.contains(&Candidate::Action {
        action: Action::CastBackFace { card }
    }));
    let answer = d
        .pick_one(&Candidate::Action {
            action: Action::CastBackFace { card },
        })
        .unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    let bears = Driver::object(&g, 5);
    target(&mut g, TargetEntity::Object { object: bears });
    free(&mut g);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 5), Zone::Hand { owner: P1 });
    assert_eq!(zone(&g, 6), Zone::Exile);
}

/// Card 0 Bituminous Blast in hand, 1 Swamp, 2-5 Mountain, 6 the
/// opponent's Grizzly Bears, then `top` from card 7 above two Islands in
/// each library. The Blast is cast targeting the Bears.
fn blast(top: &[&str]) -> Game {
    let mut b = board()
        .permanent_or_hand("Bituminous Blast", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false);
    for _ in 0..4 {
        b = b.permanent_or_hand("Mountain", 0, 0, false);
    }
    b = b.permanent_or_hand("Grizzly Bears", 1, 1, false);
    for name in top {
        b = b.library_card(name, 0);
    }
    let mut g = Game::new(b.libraries("Island", 2).prepare());
    Driver::cast(&mut g, CardId(0));
    let bears = Driver::object(&g, 6);
    target(&mut g, TargetEntity::Object { object: bears });
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    g
}

/// Declining the found card bottoms it with every other exiled card; the
/// Blast still resolves and its 4 damage destroys the Bears.
#[test]
fn bituminous_blast_may_decline_and_bottoms_the_found_card() {
    let mut g = blast(&["Island", "Lightning Bolt"]);
    let d = offer(&mut g, &[8]);
    decline(&mut g, &d);
    settle(&mut g);
    assert_eq!(zone(&g, 6), Zone::Graveyard { owner: P1 });
    let library = library(&g, P0);
    assert_eq!(library[..2], [9, 10]);
    assert_eq!(
        library[2..].iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([7, 8])
    );
}

/// A split card's mana value outside the stack is the total of both
/// halves (CR 709.4), so Bituminous Blast (5) passes Assault // Battery
/// (1 + 4) and finds Lightning Bolt.
#[test]
fn cascade_passes_a_split_card_by_its_combined_mana_value() {
    let mut g = blast(&["Assault", "Lightning Bolt"]);
    let d = offer(&mut g, &[8]);
    assert_eq!(zone(&g, 7), Zone::Exile);
    decline(&mut g, &d);
    settle(&mut g);
}

/// Bituminous Blast (5) cascades into Bloodbraid Elf (4); casting the Elf
/// triggers its own cascade, which waits until the Blast's trigger has
/// finished, then finds Lightning Bolt (1) below the Island. Each spell
/// resolves in turn: Bolt, Elf, Blast (CR 603.3, 608.2g).
#[test]
fn a_cascaded_spell_cascades_again() {
    let mut g = blast(&["Bloodbraid Elf", "Island", "Lightning Bolt"]);
    let expected = life_after(&g, P1, 3);
    let d = offer(&mut g, &[7]);
    pick(&mut g, &d, 7);
    free(&mut g);
    assert_eq!(library(&g, P0), [8, 9, 10, 11]);
    let d = offer(&mut g, &[9]);
    assert_eq!(zone(&g, 8), Zone::Exile);
    pick(&mut g, &d, 9);
    let d = next_choice(&mut g);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let answer = d.entity_targets(vec![TargetEntity::Player { player: P1 }]);
    g.respond(d.player, d.id, answer).unwrap();
    free(&mut g);
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, expected);
    assert_eq!(zone(&g, 6), Zone::Graveyard { owner: P1 });
    assert_eq!(zone(&g, 7), Zone::Battlefield);
    assert_eq!(zone(&g, 9), Zone::Graveyard { owner: P0 });
    assert_eq!(library(&g, P0), [10, 11, 8]);
}

/// Etali exiles the top of each library, and you cast the opponent's
/// Bloodbraid Elf: the cascade trigger is yours (CR 603.3a), so it exiles
/// from your library and finds your Lightning Bolt, while the opponent's
/// library loses only the Elf.
#[test]
fn a_cascade_spell_cast_from_another_players_library_cascades_for_its_caster() {
    let b = board()
        .step(TurnStep::BeginningCombat)
        .permanent_or_hand("Etali, Primal Storm", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .library_card("Island", 0)
        .library_card("Bloodbraid Elf", 1)
        .library_card("Lightning Bolt", 0)
        .libraries("Island", 2);
    let mut g = Game::new(b.prepare());
    let etali = Driver::object(&g, 0);
    loop {
        let d = Driver::request(&mut g, 1);
        match d.reason {
            Reason::Attackers => {
                let answer = d.attack(vec![(etali, P1)]);
                g.respond(d.player, d.id, answer).unwrap();
                break;
            }
            Reason::Priority => Driver::pass(&mut g),
            reason => panic!("unexpected decision {reason:?}"),
        }
    }
    let opponent_library = library(&g, P1)[1..].to_vec();
    let expected = life_after(&g, P1, 3);
    let d = offer(&mut g, &[3]);
    pick(&mut g, &d, 3);
    free(&mut g);
    let d = offer(&mut g, &[4]);
    pick(&mut g, &d, 4);
    let d = next_choice(&mut g);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let answer = d.entity_targets(vec![TargetEntity::Player { player: P1 }]);
    g.respond(d.player, d.id, answer).unwrap();
    free(&mut g);
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, expected);
    assert_eq!(zone(&g, 3), Zone::Battlefield);
    assert_eq!(g.current(Driver::object(&g, 3)).unwrap().controller, P0);
    assert_eq!(zone(&g, 4), Zone::Graveyard { owner: P0 });
    assert_eq!(library(&g, P1), opponent_library);
}

/// CR 800.4a and 608.2g: the opponent's Bolt leaves the game as the
/// opponent concedes, and Etali continues to offer the caster's own card.
#[test]
fn resolution_cast_continues_when_the_selected_cards_owner_leaves() {
    enum Departure {
        AfterSelection,
        DuringAnnouncement,
        AfterPayment,
    }
    for when in [
        Departure::AfterSelection,
        Departure::DuringAnnouncement,
        Departure::AfterPayment,
    ] {
        let mut g = Game::new(
            board()
                .seats(3)
                .step(TurnStep::BeginningCombat)
                .permanent_or_hand("Etali, Primal Storm", 0, 0, false)
                .library_card("Grizzly Bears", 0)
                .library_card("Lightning Bolt", 1)
                .libraries("Island", 2)
                .prepare(),
        );
        let etali = Driver::object(&g, 0);
        loop {
            let d = Driver::request(&mut g, 1);
            match d.reason {
                Reason::Attackers => {
                    g.respond(d.player, d.id, d.attack(vec![(etali, PlayerId(2))]))
                        .unwrap();
                    break;
                }
                Reason::Priority => Driver::pass(&mut g),
                reason => panic!("unexpected decision {reason:?}"),
            }
        }
        let d = offer(&mut g, &[1, 2]);
        pick(&mut g, &d, 2);
        if !matches!(when, Departure::AfterSelection) {
            let d = next_choice(&mut g);
            assert!(matches!(d.reason, Reason::Targets { .. }));
            if matches!(when, Departure::AfterPayment) {
                let answer = d.entity_targets(vec![TargetEntity::Player {
                    player: PlayerId(2),
                }]);
                g.respond(d.player, d.id, answer).unwrap();
                free(&mut g);
                offer(&mut g, &[1]);
            }
        }
        g.concede(P1).unwrap();
        let d = offer(&mut g, &[1]);
        assert!(g.object_id(CardId(2)).is_none());
        pick(&mut g, &d, 1);
        free(&mut g);
        settle(&mut g);
        assert_eq!(zone(&g, 1), Zone::Battlefield);
    }
}

/// Card 0 Daring Discovery in hand, 1 Mountain, 2-5 Swamp, 6 the
/// opponent's Grizzly Bears, then `top` from card 7 above two Islands in
/// each library. The spell is cast targeting the Bears.
fn daring(top: &[&str]) -> Game {
    let mut b = board()
        .permanent_or_hand("Daring Discovery", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false);
    for _ in 0..4 {
        b = b.permanent_or_hand("Swamp", 0, 0, false);
    }
    b = b.permanent_or_hand("Grizzly Bears", 1, 1, false);
    for name in top {
        b = b.library_card(name, 0);
    }
    let mut g = Game::new(b.libraries("Island", 2).prepare());
    Driver::cast(&mut g, CardId(0));
    let bears = Driver::object(&g, 6);
    target(&mut g, TargetEntity::Object { object: bears });
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    g
}

/// Discover 4 passes Colossal Dreadmaw (6) and the Island, finds Grizzly
/// Bears (2) and offers only it. Declined, the Bears go to your hand,
/// not beneath the library with the two passed cards (CR 701.57a).
#[test]
fn daring_discovery_puts_an_uncast_discovered_card_into_your_hand() {
    let mut g = daring(&[
        "Colossal Dreadmaw",
        "Island",
        "Grizzly Bears",
        "Lightning Bolt",
    ]);
    let d = offer(&mut g, &[9]);
    decline(&mut g, &d);
    settle(&mut g);
    assert_eq!(zone(&g, 9), Zone::Hand { owner: P0 });
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
    let library = library(&g, P0);
    assert_eq!(library[..3], [10, 11, 12]);
    assert_eq!(
        library[3..].iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([7, 8])
    );
}

/// Discover 4 accepts mana value exactly 4: Bloodbraid Elf is found and
/// cast, and its own cascade then finds Lightning Bolt below the Island.
/// The cast Elf never reaches the hand or the library bottom.
#[test]
fn a_discovered_cascade_spell_cascades() {
    let mut g = daring(&["Bloodbraid Elf", "Island", "Lightning Bolt"]);
    let expected = life_after(&g, P1, 3);
    let d = offer(&mut g, &[7]);
    pick(&mut g, &d, 7);
    free(&mut g);
    let d = offer(&mut g, &[9]);
    pick(&mut g, &d, 9);
    bolt_player(&mut g);
    free(&mut g);
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, expected);
    assert_eq!(zone(&g, 7), Zone::Battlefield);
    assert_eq!(zone(&g, 9), Zone::Graveyard { owner: P0 });
    assert_eq!(library(&g, P0), [10, 11, 8]);
    assert!(hand(&g, P0).is_empty());
}

fn hand(g: &Game, player: PlayerId) -> Vec<u32> {
    g.state
        .rules
        .objects
        .iter()
        .filter(|(_, object)| object.zone == Zone::Hand { owner: player })
        .map(|(id, _)| id.0)
        .collect()
}

/// Primordial Gnawer's death trigger discovers 3 and passes Bloodbraid Elf
/// (4); Lightning Bolt is cast from exile at the opponent.
#[test]
fn primordial_gnawer_discovers_when_it_dies() {
    let b = board()
        .permanent_or_hand("Primordial Gnawer", 0, 0, false)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .library_card("Bloodbraid Elf", 0)
        .library_card("Lightning Bolt", 0)
        .libraries("Island", 2);
    let mut g = Game::new(b.prepare());
    let expected = life_after(&g, P1, 3);
    Driver::cast(&mut g, CardId(1));
    let gnawer = Driver::object(&g, 0);
    target(&mut g, TargetEntity::Object { object: gnawer });
    Driver::pay(&mut g, &[2]);
    let d = offer(&mut g, &[4]);
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
    pick(&mut g, &d, 4);
    bolt_player(&mut g);
    free(&mut g);
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, expected);
    assert_eq!(library(&g, P0), [5, 6, 3]);
}

/// Hidden Nursery: {4}{G}, {T}, sacrifice it at sorcery speed to discover 4.
/// An all-land library finds nothing: no offer, nothing to hand, and the
/// whole library returns beneath in a random order.
#[test]
fn hidden_nursery_discovering_nothing_returns_the_library() {
    let mut b = board().permanent_or_hand("Hidden Nursery", 0, 0, false);
    for _ in 0..5 {
        b = b.permanent_or_hand("Forest", 0, 0, false);
    }
    let mut g = Game::new(b.libraries("Island", 3).prepare());
    let nursery = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: nursery,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
    assert!(hand(&g, P0).is_empty());
    assert_eq!(
        library(&g, P0).into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([6, 7, 8])
    );
}
