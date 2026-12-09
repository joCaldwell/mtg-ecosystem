//! Lane COUNTERS: counter kinds beyond +1/+1 from exact current-cut source on
//! private boards: -1/-1 counters and their state-based death and
//! annihilation, proliferate across kinds, and removal costs after
//! annihilation, keyword counters in layer 6. Every decision is checked for state validity and an exact
//! snapshot round trip; every finished resolution replays from its journal.
//! Pinned CR 107.3, 122.1a-b, 122.3, 613.1f, 613.7c, 602.2b, 701.34a, 704.5f, 704.5q:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::HybridPayment;
use mtg_contracts::kir::{CounterKind, Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const BLACK_SUNS_ZENITH: &str = record!("038c0165-32b6-4e81-8180-604b49905207");
const SCAR: &str = record!("4eafe158-abff-43e9-aeae-596430c5ce21");
const SPIKE_FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
const SPONTANEOUS_FLIGHT: &str = record!("04da8c46-9703-47f2-974b-c144464ec380");
// The must-attack form reads as the attack-requirement combat rule from
// grammar batch R7-1; earlier cuts' rows carry the retired variant.
const DARING_FIENDBONDER: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/cards/0a746c49-cc44-467a-85b7-3c498559aea7.json"
));

/// A main-phase board whose catalog adds `cards`, each compiled
/// from frozen source and checked against its expected execution tiers, if given.
fn board(cards: &[(&str, Option<Tiers>)]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for &(raw, expected_tiers) in cards {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen counter witness failed: {result:?}");
        };
        if let Some(expected_tiers) = expected_tiers {
            assert_eq!(
                definition_tiers(&definition).unwrap(),
                expected_tiers,
                "{}",
                definition.name
            );
        }
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "counter-kinds")
        .step(TurnStep::PrecombatMain)
        .seed([7; 32])
}

/// State validation and an exact snapshot round trip.
fn checked(g: &Game) {
    assert_restorable(g);
}

/// The next decision, which must be `seat`'s `reason`, after a check.
fn expect(g: &mut Game, seat: u8, reason: &Reason<Rules>) -> Decision<Rules> {
    for _ in 0..24 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == *reason {
            assert_eq!(d.player, PlayerId(seat), "{d:?}");
            checked(g);
            return d;
        }
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        Driver::pass(g);
    }
    panic!("expected {reason:?}");
}

fn targets(g: &mut Game, seat: u8) -> Decision<Rules> {
    for _ in 0..24 {
        let d = Driver::request(g, u64::MAX);
        if matches!(d.reason, Reason::Targets { .. }) {
            assert_eq!(d.player, PlayerId(seat), "{d:?}");
            checked(g);
            return d;
        }
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        Driver::pass(g);
    }
    panic!("expected a target decision");
}

fn answer(g: &mut Game, d: &Decision<Rules>, candidates: &[Candidate<Rules>]) {
    let picks = candidates.iter().map(|c| d.index(c).unwrap()).collect();
    g.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
        .unwrap();
}

/// Resolve to an empty stack, then prove replay from the journal.
fn settle(g: &mut Game) {
    for _ in 0..24 {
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

fn minus(g: &Game, card: u32) -> Quantity {
    g.current(Driver::object(g, card))
        .unwrap()
        .counter_count(&CounterKind::MinusOneMinusOne)
}

fn zone(g: &Game, card: u32) -> Zone {
    g.zone(Driver::object(g, card)).unwrap()
}

fn toughness(g: &Game, card: u32) -> Quantity {
    let object = Driver::object(g, card);
    let QueryResult::Complete(QueryValue::Observation(o)) =
        g.observe(PlayerId(1), Budget::unlimited())
    else {
        panic!("missing observation");
    };
    let handle = o
        .view
        .objects
        .iter()
        .find(|v| {
            v.oracle_id == g.state.rules.cards[&object.card].oracle_id
                && v.zone == Zone::Battlefield
        })
        .unwrap();
    handle
        .characteristics
        .as_ref()
        .unwrap()
        .toughness
        .clone()
        .unwrap()
}

/// Black Sun's Zenith: "Put X -1/-1 counters on each creature. Shuffle
/// Black Sun's Zenith into its owner's library." The announced X is placed
/// on every creature in one event; a 2/2 dies as a state-based action, a
/// 6/6 survives as a 4/4 whose public view shows the counters (CR 107.3,
/// 122.1a, 704.5f).
#[test]
fn black_suns_zenith_puts_x_minus_one_counters_on_each_creature() {
    let prepared = board(&[(BLACK_SUNS_ZENITH, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Black Sun's Zenith", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
        .libraries("Island", 2)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    let d = expect(&mut g, 0, &Reason::AnnounceX);
    g.respond(d.player, d.id, Answer::Number { value: 2.into() })
        .unwrap();
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    settle(&mut g);
    assert_eq!(zone(&g, 5), Zone::Graveyard { owner: PlayerId(0) });
    assert_eq!(zone(&g, 6), Zone::Battlefield);
    assert_eq!(minus(&g, 6), Quantity::from(2));
    assert_eq!(toughness(&g, 6), Quantity::from(4));
    assert_eq!(zone(&g, 0), Zone::Library { owner: PlayerId(0) });
    let QueryResult::Complete(QueryValue::Observation(o)) =
        g.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("missing observation");
    };
    assert!(o.view.objects.iter().any(|v| v.counters
        == vec![VisibleCounter {
            kind: CounterKind::MinusOneMinusOne,
            count: 2.into(),
        }]));
    // CR 122.1: a -1/-1 counter row must be positive and on the battlefield.
    let mut forged = g.fork();
    let dreadmaw = Driver::object(&g, 6).card;
    forged
        .state
        .rules
        .objects
        .get_mut(&dreadmaw)
        .unwrap()
        .counters[0]
        .count = 0.into();
    assert!(
        forged
            .validate_state()
            .unwrap_err()
            .contains("counter invariant")
    );
}

/// Scar on Spike Feeder (entered with two +1/+1 counters): the -1/-1 and
/// one +1/+1 counter annihilate as a state-based action, leaving a 1/1 whose
/// "Remove a +1/+1 counter" cost is payable exactly once; paying it leaves
/// a 0/0 that dies (CR 122.3, 602.2b, 704.5f, 704.5q).
#[test]
fn scar_annihilates_with_plus_one_counters_and_bounds_their_removal_cost() {
    let prepared = board(&[(SCAR, Some(Tiers::EXECUTES)), (SPIKE_FEEDER, None)])
        .permanent_or_hand("Spike Feeder", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Scar", 1, 1, true)
        .permanent_or_hand("Swamp", 1, 1, false)
        .libraries("Island", 2)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    settle(&mut g);
    let feeder = Driver::object(&g, 0);
    assert_eq!(
        g.current(feeder).unwrap().plus_one_counters,
        Quantity::from(2)
    );
    // Seat 1 casts Scar at instant speed in response to nothing.
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.player, PlayerId(0));
    Driver::pass(&mut g);
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!((d.player, &d.reason), (PlayerId(1), &Reason::Priority));
    Driver::cast(&mut g, CardId(4));
    let d = expect(&mut g, 1, &Reason::ManaCostChoices);
    answer(
        &mut g,
        &d,
        &[Candidate::HybridPayment {
            payment: HybridPayment::Mana(Color::B),
        }],
    );
    let d = targets(&mut g, 1);
    answer(&mut g, &d, &[Candidate::Object { object: feeder }]);
    Driver::pay(&mut g, &[5]);
    settle(&mut g);
    let o = g.current(feeder).unwrap();
    assert_eq!(o.plus_one_counters, Quantity::from(1));
    assert!(o.counters.is_empty(), "{:?}", o.counters);
    assert_eq!(toughness(&g, 0), Quantity::from(1));
    let gain = Action::ActivateAbility {
        object: feeder,
        ability: ActivatedAbilityIdentity::Printed { index: 1 },
    };
    let d = Driver::request(&mut g, u64::MAX);
    if d.player != PlayerId(0) {
        Driver::pass(&mut g);
    }
    Driver::action(&mut g, gain);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: PlayerId(0) });
}

fn next_turn(g: &mut Game) {
    let turn = g.state.rules.turn.number;
    for _ in 0..100 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.turn.number > turn {
            checked(g);
            return;
        }
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![]),
            ref reason => panic!("unexpected turn boundary {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("cleanup did not finish");
}

/// Daring Fiendbonder: "{1}{B}, Exile this card from your graveyard: Put an
/// indestructible counter on target creature. Activate only as a sorcery."
/// The counter makes the creature survive Murder (CR 122.1b, 702.12b).
#[test]
fn daring_fiendbonder_indestructible_counter_survives_destruction() {
    let prepared = board(&[(DARING_FIENDBONDER, Some(Tiers::EXECUTES))])
        .card(
            "Daring Fiendbonder",
            0,
            0,
            Zone::Graveyard { owner: PlayerId(0) },
        )
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Murder", 1, 1, true)
        .permanent_or_hand("Swamp", 1, 1, false)
        .permanent_or_hand("Swamp", 1, 1, false)
        .permanent_or_hand("Swamp", 1, 1, false)
        .libraries("Island", 4)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let bears = Driver::object(&g, 3);
    let fiendbonder = Driver::object(&g, 0);
    let activate = Action::ActivateAbility {
        object: fiendbonder,
        ability: ActivatedAbilityIdentity::Printed { index: 0 },
    };
    let d = Driver::request(&mut g, u64::MAX);
    assert!(
        d.candidates.contains(&Candidate::Action {
            action: activate.clone()
        }),
        "{d:?}"
    );
    Driver::action(&mut g, activate);
    let d = targets(&mut g, 0);
    answer(&mut g, &d, &[Candidate::Object { object: bears }]);
    Driver::pay(&mut g, &[1, 2]);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Exile);
    assert!(
        g.current_keywords(bears)
            .contains(&KeywordAbility::Indestructible)
    );
    Driver::pass(&mut g);
    Driver::cast(&mut g, CardId(4));
    let d = targets(&mut g, 1);
    answer(&mut g, &d, &[Candidate::Object { object: bears }]);
    Driver::pay(&mut g, &[5, 6, 7]);
    settle(&mut g);
    assert_eq!(zone(&g, 3), Zone::Battlefield);
    assert_eq!(zone(&g, 4), Zone::Graveyard { owner: PlayerId(1) });
}

const TRANQUILIZE: &str = record!("1133633a-b717-42cb-b477-4e18584d876f");

/// Tranquilize: "Tap target creature an opponent controls and put three
/// stun counters on it." Each would-be untap, from its controller's untap
/// step or Seeker of Skybreak's "Untap target creature", removes one stun
/// counter instead; with none left it untaps (CR 122.1d, 502.3, 614.1a).
#[test]
fn tranquilize_stun_counters_replace_each_untap() {
    let prepared = board(&[(TRANQUILIZE, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Tranquilize", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Seeker of Skybreak", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .libraries("Island", 8)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let bears = Driver::object(&g, 4);
    let stun = |g: &Game| g.current(bears).unwrap().counter_count(&CounterKind::Stun);
    Driver::cast(&mut g, CardId(0));
    let d = targets(&mut g, 0);
    answer(&mut g, &d, &[Candidate::Object { object: bears }]);
    Driver::pay(&mut g, &[1, 2]);
    settle(&mut g);
    assert!(g.current(bears).unwrap().tapped);
    assert_eq!(stun(&g), Quantity::from(3));
    // An untap effect is replaced too.
    let seeker = Driver::object(&g, 3);
    g.actual_journal = Some(Box::default());
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: seeker,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let d = targets(&mut g, 0);
    answer(&mut g, &d, &[Candidate::Object { object: bears }]);
    settle(&mut g);
    assert!(g.current(bears).unwrap().tapped);
    assert_eq!(stun(&g), Quantity::from(2));
    // Seat 1's next two untap steps each remove one; the third untaps.
    let seat_one_turn = |g: &mut Game| loop {
        next_turn(g);
        if g.state.rules.active == Some(PlayerId(1)) {
            break;
        }
    };
    for expected in [1, 0] {
        seat_one_turn(&mut g);
        assert!(g.current(bears).unwrap().tapped);
        assert_eq!(stun(&g), Quantity::from(expected));
    }
    seat_one_turn(&mut g);
    assert!(!g.current(bears).unwrap().tapped);
    assert!(g.current(bears).unwrap().counters.is_empty());
    let journal = g.actual_journal.take().unwrap();
    let untaps = journal.actuals.iter().filter(|member| {
        matches!(member.facet(FacetKind::TapStatus),
            Some(Facet::TapStatus { object, tapped: false, .. }) if *object == bears)
    });
    assert_eq!(untaps.count(), 1);
    assert_recoverable((&g).into());
}

const ASSEMBLE_THE_LEGION: &str = record!("6f81bef3-6ca0-4cf4-aa99-7b2813eeef04");

/// Advance to seat 0's next turn, accepting every optional effect seat 0 is
/// offered on the way.
fn next_own_turn(g: &mut Game) {
    let turn = g.state.rules.turn.number;
    for _ in 0..400 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.turn.number > turn
            && g.state.rules.active == Some(PlayerId(0))
            && r.reason == Reason::Priority
            && g.state.rules.stack.is_empty()
            && g.state.rules.turn.step != TurnStep::Untap
            && g.state.rules.turn.step != TurnStep::Upkeep
        {
            checked(g);
            return;
        }
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![]),
            Reason::OptionalEffect => {
                checked(g);
                r.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap()
            }
            ref reason => panic!("unexpected turn boundary {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("seat 0's next turn did not arrive");
}

fn tokens(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card))
        .count()
}

/// Assemble the Legion: "At the beginning of your upkeep, put a muster
/// counter on this enchantment. Then create a 1/1 ... token ... for each
/// muster counter on this enchantment." The count is read after this
/// upkeep's placement: one token, then two more (CR 122.1, 608.2h).
#[test]
fn assemble_the_legion_counts_its_own_muster_counters() {
    let prepared = board(&[(ASSEMBLE_THE_LEGION, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Assemble the Legion", 0, 0, false)
        .libraries("Island", 12)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let legion = Driver::object(&g, 0);
    let muster = CounterKind::Named {
        name: "muster".into(),
    };
    next_own_turn(&mut g);
    assert_eq!(
        g.current(legion).unwrap().counter_count(&muster),
        Quantity::from(1)
    );
    assert_eq!(tokens(&g), 1);
    next_own_turn(&mut g);
    assert_eq!(
        g.current(legion).unwrap().counter_count(&muster),
        Quantity::from(2)
    );
    assert_eq!(tokens(&g), 3);
    assert_recoverable((&g).into());
}

const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");

/// CR 613.1f, 613.7a, 613.7c: a flying counter placed before Humility's
/// "All creatures lose all abilities" is overridden by the later static; a
/// second flying counter after it gives every flying counter the later
/// timestamp, so the creature flies again.
#[test]
fn keyword_counter_timestamps_order_against_ability_loss() {
    let mut scenario = board(&[
        (SPONTANEOUS_FLIGHT, Some(Tiers::EXECUTES)),
        (HUMILITY, None),
    ])
    .permanent_or_hand("Spontaneous Flight", 0, 0, true)
    .permanent_or_hand("Humility", 0, 0, true)
    .permanent_or_hand("Spontaneous Flight", 0, 0, true)
    .permanent_or_hand("Grizzly Bears", 0, 0, false);
    for _ in 0..10 {
        scenario = scenario.permanent_or_hand("Plains", 0, 0, false);
    }
    let mut g = Game::with_trace(
        scenario.libraries("Island", 4).prepare(),
        TraceMode::Detailed,
    );
    let bears = Driver::object(&g, 3);
    let flying = |g: &Game| g.current_keywords(bears).contains(&KeywordAbility::Flying);
    let flight = |g: &mut Game, card: u32, lands: &[u32]| {
        Driver::cast(g, CardId(card));
        let d = targets(g, 0);
        answer(g, &d, &[Candidate::Object { object: bears }]);
        Driver::pay(g, lands);
        settle(g);
    };
    flight(&mut g, 0, &[4, 5, 6]);
    assert!(flying(&g));
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[7, 8, 9, 10]);
    settle(&mut g);
    assert!(
        !flying(&g),
        "an earlier keyword counter loses to the later loss"
    );
    flight(&mut g, 2, &[11, 12, 13]);
    assert!(flying(&g), "the refreshed timestamp follows the loss");
    let flying_counter = CounterKind::Keyword {
        keyword: KeywordAbility::Flying,
    };
    assert_eq!(
        g.current(bears).unwrap().counter_count(&flying_counter),
        Quantity::from(2)
    );
}

const EVIL_REAWAKENED: &str = record!("264f944b-386b-4378-9764-4a8bde246809");
const UNBREAKABLE_BOND: &str = record!("36cfdbd6-f971-4ee5-aa1b-fa3ddad5b4b1");
/// "This creature enters with a +1/+1 counter on it for each Zombie card in
/// your graveyard."
const DIREGRAF_COLOSSUS: &str = record!("fd62ad01-601f-4250-bc2a-8ef3982e45c4");

/// Evil Reawakened: "Return target creature card from your graveyard to the
/// battlefield with two additional +1/+1 counters on it." Unbreakable Bond:
/// "... with a lifelink counter on it." The effect's counters are placed as
/// the creature enters (CR 122.6, 614.1c), in one sum with a counter the
/// creature gives itself; Diregraf Colossus entering from its graveyard
/// counts itself as a Zombie card there.
#[test]
fn a_returned_creature_enters_with_the_effects_counters() {
    let lifelink = CounterKind::Keyword {
        keyword: KeywordAbility::Lifelink,
    };
    for (spell, name, creature, kind, count) in [
        (
            "Evil Reawakened",
            "Grizzly Bears",
            None,
            CounterKind::PlusOnePlusOne,
            2,
        ),
        (
            "Evil Reawakened",
            "Diregraf Colossus",
            Some(DIREGRAF_COLOSSUS),
            CounterKind::PlusOnePlusOne,
            3,
        ),
        ("Unbreakable Bond", "Grizzly Bears", None, lifelink, 1),
    ] {
        let raw = if spell == "Evil Reawakened" {
            EVIL_REAWAKENED
        } else {
            UNBREAKABLE_BOND
        };
        let mut cards = vec![(raw, Some(Tiers::EXECUTES))];
        cards.extend(creature.map(|raw| (raw, None)));
        let mut scenario = board(&cards)
            .card(name, 0, 0, Zone::Graveyard { owner: PlayerId(0) })
            .permanent_or_hand(spell, 0, 0, true);
        for _ in 0..5 {
            scenario = scenario.permanent_or_hand("Swamp", 0, 0, false);
        }
        let mut g = Game::with_trace(
            scenario.libraries("Island", 4).prepare(),
            TraceMode::Detailed,
        );
        let object = Driver::object(&g, 0);
        Driver::cast(&mut g, CardId(1));
        let d = targets(&mut g, 0);
        answer(&mut g, &d, &[Candidate::Object { object }]);
        Driver::pay(&mut g, &[2, 3, 4, 5, 6]);
        settle(&mut g);
        assert_eq!(zone(&g, 0), Zone::Battlefield, "{spell} on {name}");
        assert_eq!(
            g.current(Driver::object(&g, 0))
                .unwrap()
                .counter_count(&kind),
            Quantity::from(count),
            "{spell} on {name}"
        );
    }
}

#[path = "counter_placements.rs"]
mod counter_placements;

#[path = "wither_infect.rs"]
mod wither_infect;
