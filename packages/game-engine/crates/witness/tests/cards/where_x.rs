//! CR 107.3, 608.2h: "where X is" binds the sentence's X, read once by the
//! step or payment that prints it, with that step's context. Amass reads it
//! as its counter count (CR 701.47a); "unless that player pays {X}" reads it
//! as the payment's generic mana (CR 118.12a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{Amount, Node, Ref, ResolutionCost, Stat};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const INVADE_THE_CITY: &str = record!("583a4744-89fb-4bd6-8d4c-c3d845e2e19c");
const ESPER_SENTINEL: &str = record!("5def9f38-0a0b-4e8d-9f9d-29dcb46520b4");
const THE_MOUTH_OF_SAURON: &str = record!("49e3396a-a125-4cca-b02a-4a96102bcb16");
const COMMENCE_THE_ENDGAME: &str = record!("fedb1947-9fa5-4655-8d02-b370fa63dd16");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let CompileResult::Lowered { definition } = result else {
        panic!("frozen where-X witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

fn board(cards: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog
        .definitions
        .extend(cards.iter().map(|raw| lowered(raw)));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    Board::new(catalog, "where-x-witness")
        .step(TurnStep::PrecombatMain)
        .seats(2)
}

fn game(b: Board) -> Game {
    Game::with_trace(
        b.libraries("Island", 6).seed([37; 32]).prepare(),
        TraceMode::Detailed,
    )
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Pass priority until a decision other than priority, or an empty stack.
fn next_choice(g: &mut Game) -> Option<Decision<Rules>> {
    for _ in 0..32 {
        let d = Driver::request(g, u64::MAX);
        if d.reason != Reason::Priority {
            return Some(d);
        }
        if g.state.rules.stack.is_empty() {
            return None;
        }
        Driver::pass(g);
    }
    panic!("no decision within 32 passes");
}

/// Resolve the stack, choosing the one Army amass offers (CR 701.47a).
fn resolve(g: &mut Game) {
    while let Some(d) = next_choice(g) {
        assert_eq!(d.reason, Reason::ResolveObjectChoice, "{d:?}");
        let offered = d.objects_offered();
        assert_eq!(offered.len(), 1, "one Army is offered");
        checked(g);
        let answer = d.pick_object(offered[0]);
        g.respond(d.player, d.id, answer).unwrap();
    }
    checked(g);
}

/// The generic mana the pending payment asks for.
fn offered_generic(g: &mut Game) -> Quantity {
    let d = Driver::request(g, u64::MAX);
    let Shape::Pay { cost, .. } = &d.shape else {
        panic!("a payment: {d:?}");
    };
    assert!(cost.colored.is_empty(), "{cost:?}");
    cost.generic.clone()
}

fn hand_size(g: &Game, player: PlayerId) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: player })
        .count()
}

fn zone(g: &Game, id: u32) -> Zone {
    g.state.rules.objects[&CardId(id)].zone
}

/// The Army tokens on the battlefield, by object.
fn armies(g: &Game) -> Vec<ObjectId> {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card))
        .map(|o| o.id)
        .filter(|id| g.characteristics(*id).unwrap().has_subtype("Army"))
        .collect()
}

/// Invade the City counts the instant and sorcery cards in its caster's
/// graveyard as it resolves: the creature card and the opponent's instant
/// are not counted, and the spell itself is still on the stack (CR 608.2h).
/// With no such card, amass 0 still creates the Army, which then dies as a
/// 0/0 (CR 701.47a, 704.5f).
#[test]
fn amass_x_counts_the_graveyard_once_as_it_resolves() {
    for counted in [true, false] {
        let graveyard = |owner| Zone::Graveyard {
            owner: PlayerId(owner),
        };
        let mut b = board(&[INVADE_THE_CITY])
            .permanent_or_hand("Invade the City", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .card("Grizzly Bears", 0, 0, graveyard(0))
            .card("Unsummon", 1, 1, graveyard(1));
        if counted {
            b = b.card("Lightning Bolt", 0, 0, graveyard(0)).card(
                "Innocent Blood",
                0,
                0,
                graveyard(0),
            );
        }
        let mut g = game(b);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        checked(&g);
        resolve(&mut g);
        assert_eq!(zone(&g, 0), graveyard(0));
        assert_eq!(g.state.rules.tokens.len(), 1, "amass created one Army");
        let armies = armies(&g);
        if counted {
            let [army] = armies[..] else {
                panic!("one Army survives: {armies:?}");
            };
            let army = g.characteristics(army).unwrap();
            assert!(army.has_subtype("Zombie") && army.has_subtype("Army"));
            assert_eq!(
                (army.power, army.toughness),
                (Some(2.into()), Some(2.into()))
            );
        } else {
            assert!(armies.is_empty(), "the 0/0 Army died: {armies:?}");
        }
    }
}

/// The Mouth of Sauron's target player mills three cards, then amass counts
/// the instant and sorcery cards in that player's graveyard, including the
/// two just milled, and not those in its controller's graveyard.
#[test]
fn amass_x_counts_the_target_players_graveyard_after_the_mill() {
    let graveyard = |owner| Zone::Graveyard {
        owner: PlayerId(owner),
    };
    let mut g = game(
        board(&[THE_MOUTH_OF_SAURON])
            .permanent_or_hand("The Mouth of Sauron", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .library_card("Lightning Bolt", 1)
            .library_card("Grizzly Bears", 1)
            .library_card("Unsummon", 1)
            .card("Innocent Blood", 1, 1, graveyard(1))
            .card("Disfigure", 0, 0, graveyard(0))
            .card("Sign in Blood", 0, 0, graveyard(0)),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    let d = next_choice(&mut g).expect("the enters trigger targets a player");
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let answer = d.pick_one(&Candidate::Player { player: P1 }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    resolve(&mut g);
    for milled in [6, 7, 8] {
        assert_eq!(zone(&g, milled), graveyard(1));
    }
    let armies = armies(&g);
    let [army] = armies[..] else {
        panic!("one Army: {armies:?}");
    };
    let army = g.characteristics(army).unwrap();
    assert!(army.has_subtype("Orc") && army.has_subtype("Army"));
    assert_eq!(army.power, Some(3.into()));
}

/// Commence the Endgame draws two cards, then amass counts its caster's
/// hand at that point (CR 608.2c, 608.2h): the two other cards held plus the
/// two drawn, not the hand as it was cast, and not the opponent's hand.
#[test]
fn amass_x_counts_the_hand_after_the_earlier_draw() {
    let mut b = board(&[COMMENCE_THE_ENDGAME])
        .permanent_or_hand("Commence the Endgame", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Unsummon", 1, 1, true);
    for land in ["Island", "Island", "Island", "Island", "Island", "Island"] {
        b = b.permanent_or_hand(land, 0, 0, false);
    }
    let mut g = game(b);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[4, 5, 6, 7, 8, 9]);
    assert_eq!(hand_size(&g, P0), 2, "the spell has left the hand");
    checked(&g);
    resolve(&mut g);
    assert_eq!(hand_size(&g, P0), 4, "two cards were drawn");
    let armies = armies(&g);
    let [army] = armies[..] else {
        panic!("one Army: {armies:?}");
    };
    let army = g.characteristics(army).unwrap();
    assert!(army.has_subtype("Zombie") && army.has_subtype("Army"));
    assert_eq!(
        (army.power, army.toughness),
        (Some(4.into()), Some(4.into()))
    );
}

/// "Unless that player pays {X}, where X is this creature's power" lowers
/// to an offer whose generic mana is the source's power.
#[test]
fn esper_sentinel_pays_the_sources_power() {
    let definition = lowered(ESPER_SENTINEL);
    let [triggered] = &definition.triggered[..] else {
        panic!("one trigger");
    };
    let [instruction] = &triggered.program.instructions[..] else {
        panic!("one instruction");
    };
    let mtg_contracts::Instruction::Kernel {
        node: Node::UnlessPays { payment, .. },
        ..
    } = instruction
    else {
        panic!("an unless-pays offer: {instruction:?}");
    };
    let ResolutionCost::Mana { cost } = payment else {
        panic!("a mana payment: {payment:?}");
    };
    assert_eq!(
        cost.generic,
        Amount::StatOf {
            object: Ref::Source,
            stat: Stat::Power,
        }
    );
    assert!(cost.colored.is_empty());
}

/// Esper Sentinel's controller (P1) faces P0's first noncreature spell of
/// the turn. P1 pumps the Sentinel in response, so the offer reads its
/// power as the trigger resolves: P0 pays {4} or P1 draws (CR 608.2h).
#[test]
fn esper_sentinel_reads_its_power_as_the_trigger_resolves() {
    for pay in [false, true] {
        let mut g = game(
            board(&[ESPER_SENTINEL])
                .permanent_or_hand("Esper Sentinel", 1, 1, false)
                .permanent_or_hand("Giant Growth", 1, 1, true)
                .permanent_or_hand("Forest", 1, 1, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false),
        );
        let sentinel = Driver::object(&g, 0);
        Driver::cast(&mut g, CardId(3));
        let d = Driver::request(&mut g, u64::MAX);
        let answer = d.pick_one(&Candidate::Player { player: P1 }).unwrap();
        g.respond(d.player, d.id, answer).unwrap();
        Driver::pay(&mut g, &[4]);
        assert_eq!(g.state.rules.stack.len(), 2, "the trigger is above Bolt");
        // P0 passes; P1 pumps the Sentinel.
        Driver::pass(&mut g);
        assert_eq!(Driver::request(&mut g, u64::MAX).player, P1);
        Driver::cast(&mut g, CardId(1));
        Driver::pick_object(&mut g, sentinel);
        Driver::pay(&mut g, &[2]);
        let hand = hand_size(&g, P1);
        let d = next_choice(&mut g).expect("the trigger offers its payment");
        assert_eq!(
            (d.player, &d.reason),
            (P0, &Reason::OptionalEffect),
            "{d:?}"
        );
        assert_eq!(g.characteristics(sentinel).unwrap().power, Some(4.into()));
        checked(&g);
        let flag = if pay { Flag::Accept } else { Flag::Decline };
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag { flag }).unwrap(),
        )
        .unwrap();
        if pay {
            assert_eq!(offered_generic(&mut g), Quantity::from(4));
            Driver::pay(&mut g, &[5, 6, 7, 8]);
        }
        assert!(next_choice(&mut g).is_none());
        checked(&g);
        assert_eq!(hand_size(&g, P1), hand + usize::from(!pay));
    }
}

/// Esper Sentinel returns to its owner's hand in response to its trigger:
/// the offer reads its last-known power, so P0 pays {1} (CR 608.2h, 113.7a).
#[test]
fn esper_sentinel_reads_last_known_power_after_it_leaves() {
    let mut g = game(
        board(&[ESPER_SENTINEL])
            .permanent_or_hand("Esper Sentinel", 1, 1, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let sentinel = Driver::object(&g, 0);
    Driver::cast(&mut g, CardId(1));
    let d = Driver::request(&mut g, u64::MAX);
    let answer = d.pick_one(&Candidate::Player { player: P1 }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(&mut g, &[3]);
    assert_eq!(g.state.rules.stack.len(), 2);
    // P0 holds priority: a second noncreature spell does not trigger.
    Driver::cast(&mut g, CardId(2));
    Driver::pick_object(&mut g, sentinel);
    Driver::pay(&mut g, &[4]);
    assert_eq!(g.state.rules.stack.len(), 3);
    let d = next_choice(&mut g).expect("the trigger offers its payment");
    assert_eq!(
        (d.player, &d.reason),
        (P0, &Reason::OptionalEffect),
        "{d:?}"
    );
    assert_eq!(zone(&g, 0), Zone::Hand { owner: P1 });
    let hand = hand_size(&g, P1);
    checked(&g);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
    )
    .unwrap();
    assert_eq!(offered_generic(&mut g), Quantity::from(1));
    Driver::pay(&mut g, &[5]);
    assert!(next_choice(&mut g).is_none());
    checked(&g);
    assert_eq!(hand_size(&g, P1), hand, "P0 paid, so P1 does not draw");
}

/// X neighbours outside this reader stay rejected where they are located:
/// a prevention shield of the next X damage and X mana production.
#[test]
fn x_prevention_and_x_mana_stay_rejected() {
    for (raw, path, reason) in [
        (
            record!("2fcca686-03c8-4407-9f9f-2b7462470044"),
            "effects.steps",
            "verb:prevent-damage:shield:x_budget",
        ),
        (
            record!("755153b5-81b8-4ebc-b6f8-9296654fcaa4"),
            "effects.steps",
            "mana:x_amount",
        ),
    ] {
        let result = mtg_witness::compile_pinned(raw);
        assert!(
            matches!(&result, CompileResult::Unsupported { path: p, reason: r }
                if p.contains(path) && r == reason),
            "{result:?}"
        );
    }
}
