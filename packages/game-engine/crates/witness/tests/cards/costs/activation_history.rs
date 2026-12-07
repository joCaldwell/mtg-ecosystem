//! "Activate only if" conditions on turn history, opponents' boards, shared
//! names, graveyard card types and life from current-cut (CR 602.5, 500,
//! 601.2i, 111.2, 102.2-102.3, 201.2, 205.2a, 103.4). One measurement
//! decides whether an activation is offered and may begin; the counts it
//! read stay with the activation and survive a snapshot round trip.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_core::HistoryFact;
use mtg_core::ManaAbilityIdentity;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const IDOL: &str = record!("c232d974-9c65-4bce-b045-e5a7cc0c62e0");
const ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const PRIEST: &str = record!("c6064c08-e4e0-49f4-9f0b-55cdecf443af");
const ATLAS: &str = record!("cb923c4d-1d2e-4039-90bb-72d1981b9738");
const SCEPTRE: &str = record!("ce08aff3-efe6-4186-9557-274e00a7ca38");
const EDGE: &str = record!("4927150d-7ff6-4232-b20e-d2ea245ac710");
const WAYFARER: &str = record!("1093fdb6-bd4f-46a8-92e3-5aa46b52bb4f");
const SPEAKER: &str = record!("e4bacf1b-0a45-4c73-857d-dffadb7e6fa5");
const XEREX: &str = record!("2e150f97-5688-4559-94b8-86c33fda28a0");
const TROVE: &str = record!("d604c75e-9d81-49de-80bc-08f4ef3ee975");
const STALLION: &str = record!("0dc6a90e-c517-445e-9a93-29b3119fb4dc");
const SATCHEL: &str = record!("e4ecfccd-b8b4-4b18-b989-30de79b4971e");

/// The values an activation condition read, in order (CR 602.5).
fn read_values(c: &ConditionEvidence) -> Vec<u32> {
    c.observed
        .iter()
        .filter_map(|o| match o {
            Observed::Value(v) => v.to_u32(),
            Observed::Absent | Observed::Members(_) => None,
        })
        .collect()
}

/// Passing evidence that read `counts`.
fn read_counts(counts: Vec<u32>) -> ConditionEvidence {
    ConditionEvidence {
        passed: true,
        observed: counts
            .into_iter()
            .map(|n| Observed::Value(i64::from(n).into()))
            .collect(),
    }
}

/// The top stack entry's recorded activation-time counts.
fn evidence(g: &Game) -> Option<Vec<u32>> {
    match &g.state.rules.stack.last()?.kind {
        StackKind::Activated { condition, .. } => condition.as_ref().map(read_values),
        _ => None,
    }
}

/// A fork whose top activation carries `counts` instead.
fn forge(g: &Game, counts: Vec<u32>) -> Game {
    let mut f = g.fork();
    let StackKind::Activated { condition, .. } = &mut f.state.rules.stack.last_mut().unwrap().kind
    else {
        panic!("expected an activated stack entry")
    };
    *condition = Some(read_counts(counts));
    f
}

fn may(g: &Game, seat: u8, object: ObjectId, ability: u32) -> bool {
    g.validate_activation(
        PlayerId(seat),
        object,
        ActivatedAbilityIdentity::Printed { index: ability },
    )
    .is_ok()
}

/// Cast the hand card at board index `card` targeting `target` (if any),
/// paying with the board indices `pay`, then resolve it.
fn cast_and_resolve(g: &mut Game, card: u32, target: Option<ObjectId>, pay: &[u32]) {
    let spell = Driver::object(g, card);
    Driver::cast(g, spell.card);
    if let Some(object) = target {
        let d = Driver::request(g, u64::MAX);
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Object { object }).unwrap(),
        )
        .unwrap();
    }
    Driver::pay(g, pay);
    settle(g);
}

/// Idol of Oblivion: "{T}: Draw a card. Activate only if you created a token
/// this turn." Raise the Alarm creates two tokens; the draw then reads both
/// (CR 111.2) and keeps that count. Counts the turn never reached, or that
/// fail the condition, are rejected.
#[test]
fn idol_of_oblivion_draws_after_its_controller_creates_a_token() {
    let prepared = board(&[(IDOL, Some(Tiers::EXECUTES)), (ALARM, None)])
        .permanent_or_hand("Idol of Oblivion", 0, 0, false)
        .permanent_or_hand("Raise the Alarm", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .permanent_or_hand("Raise the Alarm", 1, 1, true)
        .libraries("Forest", 3)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let idol = Driver::object(&g, 0);
    assert!(!actions(&mut g).contains(&activate(idol, 0)));
    assert!(!may(&g, 0, idol, 0));
    cast_and_resolve(&mut g, 1, None, &[2, 3]);
    assert_eq!(
        u32::try_from(
            turn_history(&g, 0)
                .filter(|fact| matches!(fact, HistoryFact::CreatedToken {}))
                .count()
        )
        .unwrap(),
        2
    );
    assert_eq!(
        u32::try_from(
            turn_history(&g, 1)
                .filter(|fact| matches!(fact, HistoryFact::CreatedToken {}))
                .count()
        )
        .unwrap(),
        0
    );
    let hand = hand_size(&g, 0);
    assert!(actions(&mut g).contains(&activate(idol, 0)));
    Driver::action(&mut g, activate(idol, 0));
    Driver::request(&mut g, u64::MAX);
    assert_eq!(evidence(&g), Some(vec![2]));
    checked(&g);
    forge(&g, vec![2]).validate_state().unwrap();
    for counts in [vec![0], vec![3], vec![2, 2]] {
        assert!(
            forge(&g, counts.clone()).validate_state().is_err(),
            "{counts:?}"
        );
    }
    settle(&mut g);
    assert_eq!(hand_size(&g, 0), hand + 1);
    assert_recoverable((&g).into());
}

/// Skirsdag High Priest: "Morbid — {T}, Tap two untapped creatures you
/// control: Create a 5/5 black Demon creature token with flying. Activate
/// only if a creature died this turn." An opponent's creature dying counts.
#[test]
fn skirsdag_high_priest_reads_any_creature_dying() {
    let prepared = board(&[(PRIEST, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Skirsdag High Priest", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let priest = Driver::object(&g, 0);
    let theirs = Driver::object(&g, 3);
    assert!(!may(&g, 0, priest, 0));
    cast_and_resolve(&mut g, 4, Some(theirs), &[5]);
    assert!(may(&g, 0, priest, 0));
    assert!(actions(&mut g).contains(&activate(priest, 0)));
    checked(&g);
    assert_recoverable((&g).into());
}

/// Endless Atlas: "{2}, {T}: Draw a card. Activate only if you control three
/// or more lands with the same name." Sceptre of Eternal Glory's second mana
/// ability has the same condition (CR 201.2, 605.3a). Two Forests and an
/// Island are not three of one name.
#[test]
fn shared_name_conditions_count_one_name() {
    let printed = |index| Candidate::ManaAbility {
        ability: ManaAbilityIdentity::Printed { index },
    };
    for (third, holds) in [("Island", false), ("Forest", true)] {
        let prepared = board(&[
            (ATLAS, Some(Tiers::EXECUTES)),
            (SCEPTRE, Some(Tiers::EXECUTES)),
        ])
        .permanent_or_hand("Endless Atlas", 0, 0, false)
        .permanent_or_hand("Sceptre of Eternal Glory", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand(third, 0, 0, false)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .libraries("Forest", 3)
        .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let [atlas, sceptre] = [0, 1].map(|i| Driver::object(&g, i));
        assert_eq!(actions(&mut g).contains(&activate(atlas, 0)), holds);
        let mut f = g.fork();
        let answer = f.next_test_decision().activate_mana(sceptre);
        Driver::answer(&mut f, u64::MAX, answer);
        let d = Driver::request(&mut f, u64::MAX);
        let expected: Vec<_> = if holds {
            vec![printed(0), printed(1)]
        } else {
            vec![printed(0)]
        };
        assert_eq!(d.candidates, expected, "{d:?}");
        if holds {
            Driver::action(&mut g, activate(atlas, 0));
            Driver::pay(&mut g, &[5]);
            assert_eq!(evidence(&g), Some(vec![3]));
            assert!(forge(&g, vec![2]).validate_state().is_err());
            checked(&g);
            settle(&mut g);
        }
    }
}

/// Tectonic Edge: "Activate only if an opponent controls four or more
/// lands." Weathered Wayfarer: "Activate only if an opponent controls more
/// lands than you." Each reads one opponent's lands, never the sum over
/// opponents (CR 102.2-102.3).
#[test]
fn opponent_land_conditions_read_one_opponent() {
    // (lands of seat 1, lands of seat 2, Edge, Wayfarer)
    for (one, two, edge_ok, wayfarer_ok) in [
        (2, 2, false, false),
        (3, 0, false, true),
        (4, 1, true, true),
    ] {
        let mut b = board(&[
            (EDGE, Some(Tiers::EXECUTES)),
            (WAYFARER, Some(Tiers::EXECUTES)),
        ])
        .permanent_or_hand("Tectonic Edge", 0, 0, false)
        .permanent_or_hand("Weathered Wayfarer", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Command Tower", 1, 1, false);
        for _ in 1..one {
            b = b.permanent_or_hand("Forest", 1, 1, false);
        }
        for _ in 0..two {
            b = b.permanent_or_hand("Forest", 2, 2, false);
        }
        let g = Game::with_trace(b.libraries("Forest", 3).prepare(), TraceMode::Detailed);
        let [edge, wayfarer] = [0, 1].map(|i| Driver::object(&g, i));
        assert_eq!(may(&g, 0, edge, 0), edge_ok, "{one} {two}");
        assert_eq!(may(&g, 0, wayfarer, 0), wayfarer_ok, "{one} {two}");
        checked(&g);
    }
}

/// Speaker of the Heavens: "Activate only if you have at least 7 life more
/// than your starting life total and only as a sorcery." (CR 103.4, 307.5)
#[test]
fn speaker_of_the_heavens_reads_life_above_the_starting_total() {
    for (step, above, holds) in [
        (TurnStep::PrecombatMain, 6, false),
        (TurnStep::PrecombatMain, 7, true),
        (TurnStep::Upkeep, 9, false),
    ] {
        let prepared = board(&[(SPEAKER, Some(Tiers::EXECUTES))])
            .step(step)
            .permanent_or_hand("Speaker of the Heavens", 0, 0, false)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let speaker = Driver::object(&g, 0);
        let life = plus(&g.state.rules.players[0].life, above);
        g.state.rules.players[0].life = life;
        assert_eq!(may(&g, 0, speaker, 0), holds, "{step:?} {above}");
    }
}

/// Xerex Strobe-Knight: "Activate only if you've cast two or more spells
/// this turn." Potioner's Trove: "Activate only if you've cast an instant or
/// sorcery spell this turn." A creature spell counts only for the Knight
/// (CR 601.2i).
#[test]
fn spell_count_conditions_read_this_turns_casts() {
    let prepared = board(&[
        (XEREX, Some(Tiers::EXECUTES)),
        (TROVE, Some(Tiers::EXECUTES)),
    ])
    .permanent_or_hand("Xerex Strobe-Knight", 0, 0, false)
    .permanent_or_hand("Potioner's Trove", 0, 0, false)
    .permanent_or_hand("Grizzly Bears", 0, 0, true)
    .permanent_or_hand("Lightning Bolt", 0, 0, true)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Mountain", 0, 0, false)
    .permanent_or_hand("Grizzly Bears", 1, 1, false)
    .empty_libraries()
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let [xerex, trove] = [0, 1].map(|i| Driver::object(&g, i));
    let theirs = Driver::object(&g, 7);
    assert!(!may(&g, 0, xerex, 0) && !may(&g, 0, trove, 0));
    cast_and_resolve(&mut g, 2, None, &[4, 5]);
    assert!(!may(&g, 0, xerex, 0) && !may(&g, 0, trove, 0));
    cast_and_resolve(&mut g, 3, Some(theirs), &[6]);
    assert!(may(&g, 0, xerex, 0) && may(&g, 0, trove, 0));
    Driver::action(&mut g, activate(xerex, 0));
    Driver::request(&mut g, u64::MAX);
    assert_eq!(evidence(&g), Some(vec![2]));
    assert!(forge(&g, vec![1]).validate_state().is_err());
    checked(&g);
    settle(&mut g);
}

/// Stallion of Ashmouth: "Delirium — Activate only if there are four or
/// more card types among cards in your graveyard." (CR 205.2a)
#[test]
fn stallion_of_ashmouth_counts_card_types_in_its_graveyard() {
    for artifact in [false, true] {
        let grave = Zone::Graveyard { owner: PlayerId(0) };
        let mut b = board(&[(STALLION, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Stallion of Ashmouth", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .card("Forest", 0, 0, grave)
            .card("Lightning Bolt", 0, 0, grave)
            .card("Grizzly Bears", 0, 0, grave)
            // Another player's artifact is not in your graveyard.
            .card("Sol Ring", 1, 1, Zone::Graveyard { owner: PlayerId(1) });
        if artifact {
            b = b.card("Sol Ring", 0, 0, grave);
        }
        let mut g = Game::with_trace(b.empty_libraries().prepare(), TraceMode::Detailed);
        let stallion = Driver::object(&g, 0);
        assert_eq!(actions(&mut g).contains(&activate(stallion, 0)), artifact);
        if artifact {
            Driver::action(&mut g, activate(stallion, 0));
            Driver::pay(&mut g, &[1, 2]);
            assert_eq!(evidence(&g), Some(vec![4]));
            for counts in [vec![3], vec![10]] {
                assert!(forge(&g, counts).validate_state().is_err());
            }
            checked(&g);
            settle(&mut g);
        }
    }
}

const PIT_IMP: &str = record!("3decbc45-3e79-455f-9d62-878ee31b458d");

/// Pit Imp: "{B}: This creature gets +1/+0 until end of turn. Activate no
/// more than twice each turn." Two completed activations use the limit
/// (CR 602.5b); the uses survive a round trip, forged or gapped uses are
/// rejected, and the Imp returned to hand and recast is a new object with
/// a fresh limit (CR 400.7).
#[test]
fn pit_imp_activates_at_most_twice_per_object_each_turn() {
    let prepared = board(&[(PIT_IMP, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Pit Imp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Unsummon", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let imp = Driver::object(&g, 0);
    for swamp in [1, 2] {
        assert!(actions(&mut g).contains(&activate(imp, 0)));
        Driver::action(&mut g, activate(imp, 0));
        Driver::pay(&mut g, &[swamp]);
        settle(&mut g);
    }
    assert_eq!(g.state.rules.activation_uses.len(), 2);
    assert!(!actions(&mut g).contains(&activate(imp, 0)));
    assert!(!may(&g, 0, imp, 0));
    // Pit Imp is 0/1: two resolved pumps.
    assert_eq!(g.characteristics(imp).unwrap().power, Some(2.into()));
    // A third use, or a second use without its first, is rejected.
    let used = *g.state.rules.activation_uses.iter().next().unwrap();
    let mut f = g.fork();
    f.state
        .rules
        .activation_uses
        .insert(stack_costs::ActivationUse { nth: 2, ..used });
    assert!(f.validate_state().is_err());
    let mut f = g.fork();
    f.state.rules.activation_uses.retain(|k| k.nth != 0);
    assert!(f.validate_state().is_err());
    // CR 400.7: bounced and recast, the Imp is a new object.
    cast_and_resolve(&mut g, 5, Some(imp), &[6]);
    assert!(g.state.rules.activation_uses.is_empty());
    let card = imp.card;
    Driver::cast(&mut g, card);
    Driver::pay(&mut g, &[3]);
    settle(&mut g);
    let again = g.object_id(card).unwrap();
    assert_ne!(again, imp);
    assert!(actions(&mut g).contains(&activate(again, 0)));
}

const BEAR: &str = record!("2f6f49a4-f2ea-4147-a6d3-69cf875c302e");
const COMPOUND: &str = record!("99c70f4e-de8a-426d-99aa-17b2f87625ba");
const KEEPER: &str = record!("434e82b5-abd4-41ac-a5b1-2dd01c667374");

/// Dragon-Scarred Bear: "Formidable — {1}{G}: Regenerate this creature.
/// Activate only if creatures you control have total power 8 or greater."
/// Only your creatures count (CR 208.1); 3 + 2 + 2 is seven, and a
/// Colossal Dreadmaw makes it thirteen.
#[test]
fn formidable_reads_the_total_power_you_control() {
    for dreadmaw in [false, true] {
        let mut b = board(&[(BEAR, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Dragon-Scarred Bear", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false);
        if dreadmaw {
            b = b.permanent_or_hand("Colossal Dreadmaw", 0, 0, false);
        }
        let mut g = Game::with_trace(b.empty_libraries().prepare(), TraceMode::Detailed);
        let bear = Driver::object(&g, 0);
        assert_eq!(actions(&mut g).contains(&activate(bear, 0)), dreadmaw);
        if dreadmaw {
            Driver::action(&mut g, activate(bear, 0));
            Driver::pay(&mut g, &[1, 2]);
            assert_eq!(evidence(&g), Some(vec![13]));
            assert!(forge(&g, vec![7]).validate_state().is_err());
            checked(&g);
            settle(&mut g);
        }
    }
}

/// Training Compound: "{T}: Add {R} or {G}. Activate only if this land
/// entered this turn or if you control a basic land." The land played this
/// turn qualifies on its own; one on the battlefield since before needs a
/// basic land (CR 400.7, 605.3a).
#[test]
fn training_compound_reads_its_own_entry_or_a_basic_land() {
    let colored = Candidate::ManaAbility {
        ability: ManaAbilityIdentity::Printed { index: 1 },
    };
    let offered = |g: &Game, land: ObjectId| {
        let mut f = g.fork();
        let answer = f.next_test_decision().activate_mana(land);
        Driver::answer(&mut f, u64::MAX, answer);
        Driver::request(&mut f, u64::MAX)
            .candidates
            .contains(&colored)
    };
    for (in_hand, basic, holds) in [
        (false, false, false),
        (false, true, true),
        (true, false, true),
    ] {
        let mut b = board(&[(COMPOUND, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Training Compound", 0, 0, in_hand)
            .permanent_or_hand("Sol Ring", 0, 0, false);
        if basic {
            b = b.permanent_or_hand("Mountain", 0, 0, false);
        }
        let mut g = Game::with_trace(b.empty_libraries().prepare(), TraceMode::Detailed);
        let mut land = Driver::object(&g, 0);
        if in_hand {
            Driver::action(&mut g, Action::PlayLand { object: land });
            Driver::request(&mut g, u64::MAX);
            land = g.object_id(land.card).unwrap();
        }
        assert_eq!(offered(&g, land), holds, "{in_hand} {basic}");
        checked(&g);
    }
}

/// Bloodline Keeper: "{B}: Transform this creature. Activate only if you
/// control five or more Vampires." The Keeper counts itself.
#[test]
fn bloodline_keeper_counts_five_vampires() {
    for nighthawks in [3usize, 4] {
        let mut b = board(&[(KEEPER, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Bloodline Keeper", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Vampire Nighthawk", 1, 1, false);
        for _ in 0..nighthawks {
            b = b.permanent_or_hand("Vampire Nighthawk", 0, 0, false);
        }
        let g = Game::with_trace(b.empty_libraries().prepare(), TraceMode::Detailed);
        let keeper = Driver::object(&g, 0);
        // Ability 0 makes a Vampire; ability 1 transforms.
        assert_eq!(may(&g, 0, keeper, 1), nighthawks == 4);
    }
}

const RAPACIOUS_DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");

/// Cast Murder on `target`, sacrifice `source` for black mana in its mana
/// window and finish with too little mana, so the cast and every mana
/// activation are reversed (CR 733.1). `during` sees the held receipt.
fn failed_murder(
    g: &mut Game,
    murder: ObjectId,
    target: ObjectId,
    source: ObjectId,
    during: impl Fn(&Game),
) {
    Driver::cast(g, murder.card);
    Driver::pick_object(g, target);
    let d = Driver::request(g, u64::MAX);
    let slot = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: source },
        })
        .unwrap();
    Driver::answer(
        g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Activate { source: slot },
        },
    );
    let d = Driver::request(g, u64::MAX);
    if matches!(d.reason, Reason::ManaColor { .. }) {
        let black = d.pick_one(&Candidate::Color { color: Color::B }).unwrap();
        g.respond(d.player, d.id, black).unwrap();
        Driver::request(g, u64::MAX);
    }
    during(g);
    Driver::answer(
        g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    assert_eq!(Driver::request(g, u64::MAX).reason, Reason::Priority);
    assert_eq!(g.state.rules.stack.len(), 0);
}

/// The ledger rows the held mana receipts of the current payment frame
/// would revert.
fn held_turn_history(g: &Game) -> Vec<mtg_core::HistoryRecord> {
    let (Frame::Mana { cast } | Frame::Payment { cast, .. }) = &g.state.rules.frame else {
        panic!("expected a mana window")
    };
    cast.mana_activations
        .iter()
        .flat_map(|p| p.ledger.records.clone())
        .collect()
}

const WILD_CANTOR: &str = record!("24472823-d33c-4d96-add1-233116f6f4f7");
const LOTUS_PETAL: &str = record!("32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5");
const TIMBERLAND_RUINS: &str = record!("29c7f059-2eeb-40f9-8f50-03eba2d0d5e0");

/// CR 302.6, 605.3b, 700.4, 733.1: a newly entered Cantor can pay its
/// sacrifice cost. Its death triggers once if the cast completes, and
/// reversal of the cast removes the death and pending trigger together.
#[test]
fn wild_cantor_death_survives_only_a_completed_payment() {
    const OVERSEER: &str = record!("c1f085ce-5b52-45b3-aef0-f77f36b3da36");
    for complete in [false, true] {
        let mut g = Game::with_trace(
            board(&[(WILD_CANTOR, None), (OVERSEER, None)])
                .permanent_or_hand("Wild Cantor", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Murder", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Overseer of the Damned", 1, 1, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .libraries("Island", 4)
                .prepare(),
            TraceMode::Detailed,
        );
        Driver::cast(&mut g, CardId(0));
        pick(
            &mut g,
            0,
            Reason::ManaCostChoices,
            &[Candidate::HybridPayment {
                payment: HybridPayment::Mana(Color::G),
            }],
        );
        Driver::pay(&mut g, &[1]);
        settle(&mut g);

        let cantor = Driver::object(&g, 0);
        let observer = Driver::object(&g, 4);
        let history = g.state.rules.history.clone();
        let before = g.current(cantor).unwrap().clone();
        let mana = g.state.rules.players[0].mana.clone();
        let target = Driver::object(&g, 3);
        Driver::cast(&mut g, CardId(2));
        Driver::pick_object(&mut g, target);
        let d = Driver::request(&mut g, u64::MAX);
        g.respond(d.player, d.id, d.activate_mana(cantor)).unwrap();
        let d = Driver::request(&mut g, u64::MAX);
        assert!(matches!(d.reason, Reason::ManaColor { .. }));
        assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: PlayerId(0) }));
        // CR 113.7a, 608.2h: the color choice names the sacrificed Cantor's
        // ability, read from the facts its paid receipt kept.
        let QueryResult::Complete(QueryValue::Observation(seen)) =
            g.observe(PlayerId(0), Budget::unlimited())
        else {
            panic!("observation");
        };
        let source = seen.decision_context.unwrap().source.unwrap();
        assert_eq!(
            (source.kind, source.ability, source.text.as_ref()),
            (
                DecisionSourceKind::ManaAbility,
                Some(0),
                "Sacrifice this creature: Add one mana of any color."
            )
        );
        assert_recoverable((&g).into());
        let black = d.pick_one(&Candidate::Color { color: Color::B }).unwrap();
        g.respond(d.player, d.id, black).unwrap();
        Driver::request(&mut g, u64::MAX);
        assert_eq!(
            g.state
                .rules
                .pending_triggers
                .iter()
                .filter(|t| t.source == Some(observer))
                .count(),
            1
        );
        assert!(matches!(
            held_turn_history(&g).as_slice(),
            [row, sacrificed] if matches!(&row.fact, HistoryFact::Moved { appearance, .. }
                if appearance.object == Some(cantor))
                && matches!(&sacrificed.fact, HistoryFact::Sacrificed { appearance }
                    if appearance.object == Some(cantor))
        ));
        assert_recoverable((&g).into());

        Driver::pay(&mut g, if complete { &[5, 6] } else { &[] });
        settle(&mut g);
        if complete {
            assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: PlayerId(0) }));
            assert_eq!(g.state.rules.tokens.len(), 1);
        } else {
            assert_eq!(g.current(cantor).unwrap(), &before);
            assert_eq!(g.state.rules.players[0].mana, mana);
            assert_eq!(g.state.rules.history, history);
            assert!(g.state.rules.pending_triggers.is_empty());
            assert!(g.state.rules.tokens.is_empty());
        }
        assert_recoverable((&g).into());
    }
}

/// CR 605.3b, 603.6c, 733.1: the Star's own departure queues its draw.
/// Reversing the cast restores the Star and the land that paid for it.
#[test]
fn chromatic_star_draws_only_after_the_cast_completes() {
    const STAR: &str = record!("fedbd40b-e3a5-449c-a8a3-b42e9da191a9");
    for complete in [false, true] {
        let mut g = Game::with_trace(
            board(&[(STAR, None)])
                .permanent_or_hand("Chromatic Star", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Murder", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .libraries("Island", 4)
                .prepare(),
            TraceMode::Detailed,
        );
        let star = Driver::object(&g, 0);
        let island = Driver::object(&g, 1);
        let target = Driver::object(&g, 3);
        let history = g.state.rules.history.clone();
        let star_before = g.current(star).unwrap().clone();
        let land_before = g.current(island).unwrap().clone();
        let mana = g.state.rules.players[0].mana.clone();
        let top = Driver::object(&g, 6);
        Driver::cast(&mut g, CardId(2));
        Driver::pick_object(&mut g, target);
        let d = Driver::request(&mut g, u64::MAX);
        g.respond(d.player, d.id, d.activate_mana(star)).unwrap();
        Driver::pay(&mut g, &[1]);
        let d = Driver::request(&mut g, u64::MAX);
        assert!(matches!(d.reason, Reason::ManaColor { .. }));
        assert_recoverable((&g).into());
        let black = d.pick_one(&Candidate::Color { color: Color::B }).unwrap();
        g.respond(d.player, d.id, black).unwrap();
        Driver::request(&mut g, u64::MAX);
        assert_eq!(
            g.state
                .rules
                .pending_triggers
                .iter()
                .filter(|t| t.source == Some(star))
                .count(),
            1
        );
        assert_recoverable((&g).into());

        Driver::pay(&mut g, if complete { &[4, 5] } else { &[] });
        settle(&mut g);
        let draws = turn_history(&g, 0)
            .filter(|fact| matches!(fact, HistoryFact::Drew { .. }))
            .count();
        assert_eq!(draws, usize::from(complete));
        if complete {
            assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: PlayerId(0) }));
        } else {
            assert_eq!(g.zone(top), Some(Zone::Library { owner: PlayerId(0) }));
            assert_eq!(g.current(star).unwrap(), &star_before);
            assert_eq!(g.current(island).unwrap(), &land_before);
            assert_eq!(g.state.rules.players[0].mana, mana);
            assert_eq!(g.state.rules.history, history);
            assert!(g.state.rules.pending_triggers.is_empty());
        }
    }
}

/// CR 302.6: the written tap on a creature still requires continuous control.
#[test]
fn basal_thrull_cannot_tap_and_sacrifice_on_its_first_turn() {
    const THRULL: &str = record!("9da50130-3f83-4968-983c-7dcba257cf1b");
    let mut g = Game::with_trace(
        board(&[(THRULL, None)])
            .permanent_or_hand("Basal Thrull", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .libraries("Swamp", 4)
            .prepare(),
        TraceMode::Detailed,
    );
    cast_and_resolve(&mut g, 0, None, &[1, 2]);
    let thrull = Driver::object(&g, 0);
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.reason, Reason::Priority);
    assert!(
        d.index(&Candidate::Action {
            action: Action::ActivateMana { object: thrull },
        })
        .is_none()
    );
}

/// CR 614.6, 733.1: a sacrifice redirected to exile can be reversed.
/// A receipt claiming a library destination must fail at the same check.
#[test]
fn lotus_petal_reverses_its_exile_and_rejects_a_library_receipt() {
    let rip = super::super::move_replacements::RIP;
    let mut g = Game::with_trace(
        board(&[(LOTUS_PETAL, None), (rip, None)])
            .permanent_or_hand("Lotus Petal", 0, 0, true)
            .permanent_or_hand("Rest in Peace", 1, 1, false)
            .permanent_or_hand("Murder", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .libraries("Island", 4)
            .prepare(),
        TraceMode::Detailed,
    );
    cast_and_resolve(&mut g, 0, None, &[]);
    let petal = Driver::object(&g, 0);
    let murder = Driver::object(&g, 2);
    let target = Driver::object(&g, 3);
    let history = g.state.rules.history.clone();
    let before = g.current(petal).unwrap().clone();
    failed_murder(&mut g, murder, target, petal, |g| {
        assert_eq!(zone(g, 0), Some(Zone::Exile));
        assert_recoverable(g.into());
        for (forge, error) in [
            (0, "mana receipt ability evidence"),
            (1, "mana receipt source sacrifice evidence"),
            (2, "mana receipt source sacrifice destination"),
        ] {
            let mut bad = g.fork();
            let (Frame::Mana { cast } | Frame::Payment { cast, .. }) = &mut bad.state.rules.frame
            else {
                panic!("expected a mana window");
            };
            let [receipt] = cast.mana_activations.as_mut_slice() else {
                panic!("expected one mana receipt");
            };
            match forge {
                0 => receipt.sacrificed = false,
                1 => receipt.ledger.records.clear(),
                _ => {
                    // CR 701.21a: the departure, then its sacrifice.
                    let [row, _] = receipt.ledger.records.as_mut_slice() else {
                        panic!("expected a moved and a sacrificed fact");
                    };
                    let HistoryFact::Moved { to, .. } = &mut row.fact else {
                        panic!("expected a moved fact");
                    };
                    *to = Some(Zone::Library { owner: PlayerId(0) });
                }
            }
            assert_eq!(
                bad.validate_state().map_err(|e| e.to_string()),
                Err(error.into())
            );
        }
    });
    assert_eq!(g.current(petal).unwrap(), &before);
    assert_eq!(g.state.rules.history, history);
    assert_recoverable((&g).into());
}

/// Both printed abilities survive admission. Only the one that sacrifices
/// the land asks for a color and leaves the battlefield (CR 605.3b, 701.21a).
#[test]
fn timberland_ruins_keeps_both_printed_mana_choices() {
    for index in [0, 1] {
        let mut g = Game::with_trace(
            board(&[(TIMBERLAND_RUINS, None)])
                .permanent_or_hand("Timberland Ruins", 0, 0, false)
                .libraries("Island", 4)
                .prepare(),
            TraceMode::Detailed,
        );
        let source = Driver::object(&g, 0);
        let d = Driver::request(&mut g, u64::MAX);
        g.respond(d.player, d.id, d.activate_mana(source)).unwrap();
        let d = Driver::request(&mut g, u64::MAX);
        let answer = d
            .pick_one(&Candidate::ManaAbility {
                ability: ManaAbilityIdentity::Printed { index },
            })
            .unwrap();
        g.respond(d.player, d.id, answer).unwrap();
        let d = Driver::request(&mut g, u64::MAX);
        if index == 0 {
            assert_eq!(d.reason, Reason::Priority);
            assert!(g.current(source).unwrap().tapped);
            assert_eq!(g.mana(PlayerId(0), Color::G), Some(1.into()));
        } else {
            assert!(matches!(d.reason, Reason::ManaColor { .. }));
            assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: PlayerId(0) }));
            let blue = d.pick_one(&Candidate::Color { color: Color::U }).unwrap();
            g.respond(d.player, d.id, blue).unwrap();
            assert_eq!(Driver::request(&mut g, u64::MAX).reason, Reason::Priority);
            assert_eq!(g.mana(PlayerId(0), Color::U), Some(1.into()));
        }
        assert_recoverable((&g).into());
    }
}

/// Rapacious Dragon's Treasure: "{T}, Sacrifice this artifact: Add one mana
/// of any color." Sacrificed to pay for a Murder that then cannot be paid,
/// the Treasure's departure is reversed with it (CR 733.1), so this turn no
/// longer records a permanent leaving under its controller's control. A
/// departure before the payment is kept.
#[test]
fn reversed_treasure_sacrifice_clears_only_its_own_departure() {
    for earlier in [false, true] {
        let mut b = board(&[(RAPACIOUS_DRAGON, None)])
            .permanent_or_hand("Rapacious Dragon", 0, 0, true)
            .permanent_or_hand("Murder", 0, 0, true);
        for _ in 0..5 {
            b = b.permanent_or_hand("Mountain", 0, 0, false);
        }
        let mut g = Game::with_trace(
            b.permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Unsummon", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .empty_libraries()
                .prepare(),
            TraceMode::Detailed,
        );
        let murder = Driver::object(&g, 1);
        let theirs = Driver::object(&g, 7);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[2, 3, 4, 5, 6]);
        settle(&mut g);
        if earlier {
            // Unsummon my own Bears: a permanent left under my control.
            let target = Driver::object(&g, 10);
            cast_and_resolve(&mut g, 8, Some(target), &[9]);
        }
        assert_eq!(
            turn_history(&g, 0).any(|fact| matches!(
                fact,
                HistoryFact::Moved {
                    from: Some(Zone::Battlefield),
                    ..
                }
            )),
            earlier
        );
        let treasure = g
            .state
            .rules
            .objects
            .values()
            .find(|o| g.state.rules.tokens.contains_key(&o.id.card))
            .unwrap()
            .id;
        failed_murder(&mut g, murder, theirs, treasure, |g| {
            assert!(turn_history(g, 0).any(|fact| matches!(
                fact,
                HistoryFact::Moved {
                    from: Some(Zone::Battlefield),
                    ..
                }
            )));
            let undo = held_turn_history(g);
            // CR 701.21a: the departure and the sacrifice share one member.
            assert_eq!(undo.len(), 2);
            assert!(matches!(undo[1].fact, HistoryFact::Sacrificed { .. }));
            assert_eq!(undo[0].id, undo[1].id);
            checked(g);
            // A receipt claiming a fact the turn no longer records.
            let mut f = g.fork();
            f.state.rules.history.records.retain(|row| **row != undo[0]);
            assert!(f.validate_state().is_err());
        });
        assert_eq!(
            turn_history(&g, 0).any(|fact| matches!(
                fact,
                HistoryFact::Moved {
                    from: Some(Zone::Battlefield),
                    ..
                }
            )),
            earlier
        );
        assert!(!turn_history(&g, 0).any(|fact| matches!(fact, HistoryFact::Sacrificed { .. })));
        assert_eq!(g.current(treasure).map(|o| o.zone), Ok(Zone::Battlefield));
        checked(&g);
        // The kept earlier departure and the reversal replay, restore and
        // fork identically at every quantum and trace mode.
        assert_recoverable((&g).into());
    }
}

/// CR 733.1, 700.4: an animated Treasure (its token definition made a 1/1
/// artifact creature on this private board, standing in for an animation
/// effect) dies paying for a Murder that then fails. Reversed, no creature
/// died this turn, so Skirsdag High Priest is not offered; an opponent's
/// creature's death before the payment still counts. The edited token is not a reachable state,
/// so only the rules outcome is asserted here.
#[test]
fn reversed_mana_sacrifice_does_not_enable_morbid() {
    for earlier in [false, true] {
        let mut b = board(&[(RAPACIOUS_DRAGON, None), (PRIEST, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Rapacious Dragon", 0, 0, true)
            .permanent_or_hand("Skirsdag High Priest", 0, 0, false)
            .permanent_or_hand("Murder", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false);
        for _ in 0..6 {
            b = b.permanent_or_hand("Mountain", 0, 0, false);
        }
        let mut g = Game::with_trace(b.empty_libraries().prepare(), TraceMode::Detailed);
        let [priest, murder, theirs] = [1, 2, 3].map(|i| Driver::object(&g, i));
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[6, 7, 8, 9, 10]);
        settle(&mut g);
        if earlier {
            let target = Driver::object(&g, 5);
            cast_and_resolve(&mut g, 4, Some(target), &[11]);
        }
        let treasure = g
            .state
            .rules
            .objects
            .values()
            .find(|o| g.state.rules.tokens.contains_key(&o.id.card))
            .unwrap()
            .id;
        let animated = &mut std::sync::Arc::make_mut(&mut g.state.rules.tokens)
            .get_mut(&treasure.card)
            .unwrap()
            .definition
            .characteristics;
        animated.kind = CardKind::Creature;
        animated.additional_types = vec![CardKind::Artifact];
        animated.power = Some(1.into());
        animated.toughness = Some(1.into());
        // Controlled since the turn began, so it may pay its own {T}.
        g.state
            .rules
            .objects
            .get_mut(&treasure.card)
            .unwrap()
            .attack_ready = true;
        assert_eq!(may(&g, 0, priest, 0), earlier);
        failed_murder(&mut g, murder, theirs, treasure, |g| {
            assert!(turn_history(g, 0).any(|fact| matches!(fact, HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. } if appearance.characteristics.has_type(CardKind::Creature))));
            let undo = held_turn_history(g);
            assert_eq!(undo.len(), 2);
            assert!(matches!(undo[1].fact, HistoryFact::Sacrificed { .. }));
            assert!(matches!(&undo[0].fact,
                HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. }
                    if appearance.characteristics.has_type(CardKind::Creature)));
            assert_eq!(undo[0].player, PlayerId(0));
        });
        // The Treasure's death is undone; the Bears' death, recorded for
        // its controller, is independent and kept.
        assert!(!turn_history(&g, 0).any(|fact| matches!(fact, HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. } if appearance.characteristics.has_type(CardKind::Creature))));
        assert_eq!(turn_history(&g, 1).any(|fact| matches!(fact, HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. } if appearance.characteristics.has_type(CardKind::Creature))), earlier);
        assert_eq!(g.current(treasure).map(|o| o.zone), Ok(Zone::Battlefield));
        assert_eq!(may(&g, 0, priest, 0), earlier);
    }
}

/// CR 201.2a, 708.2a: face-down permanents have no name, so they share no
/// name. Endless Atlas's shared-name condition is pointed at creatures on
/// this private board: three Grizzly Bears satisfy "three or more creatures
/// with the same name"; turned face down, the same three do not.
#[test]
fn face_down_permanents_share_no_name() {
    use mtg_contracts::kir::{Atom, Cmp, Cond, Measure, Pred};
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(ATLAS)
    else {
        panic!("Endless Atlas did not lower");
    };
    let mut atlas = *definition;
    let restriction = atlas.activated[0].restriction.as_mut().unwrap();
    restriction.condition = Some(Cond::Measured {
        measure: Measure::SharedName {
            filter: Pred(vec![
                Atom::Type {
                    kind: CardKind::Creature,
                },
                Atom::ControlledBy {
                    player: mtg_contracts::kir::PlayerExpr::you(
                        mtg_contracts::kir::Context::Activated,
                    ),
                },
            ]),
        },
        cmp: Cmp::AtLeast,
        value: 3.into(),
    });
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(atlas);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut b = Board::new(catalog, "r5-shared-name-witness")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Endless Atlas", 0, 0, false)
        .permanent_or_hand("Sol Ring", 0, 0, false);
    for _ in 0..3 {
        b = b.permanent_or_hand("Grizzly Bears", 0, 0, false);
    }
    let mut g = Game::with_trace(b.libraries("Forest", 2).prepare(), TraceMode::Detailed);
    let atlas = Driver::object(&g, 0);
    assert!(may(&g, 0, atlas, 0));
    for i in 2..5 {
        let bears = Driver::object(&g, i);
        g.state
            .rules
            .objects
            .get_mut(&bears.card)
            .unwrap()
            .face_down = true;
    }
    assert!(!may(&g, 0, atlas, 0));
}

/// Pit Imp activated twice in a row, both on the stack (CR 602.5b): each
/// paid entry recorded its use, the pair round-trips and replays, and both
/// resolve.
#[test]
fn two_pit_imp_activations_wait_on_the_stack_together() {
    let prepared = board(&[(PIT_IMP, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Pit Imp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let imp = Driver::object(&g, 0);
    for swamp in [1, 2] {
        Driver::action(&mut g, activate(imp, 0));
        Driver::pay(&mut g, &[swamp]);
        Driver::request(&mut g, u64::MAX);
    }
    assert_eq!(g.state.rules.stack.len(), 2);
    let nth: Vec<_> = g
        .state
        .rules
        .activation_uses
        .iter()
        .map(|k| k.nth)
        .collect();
    assert_eq!(nth, [0, 1]);
    assert!(!actions(&mut g).contains(&activate(imp, 0)));
    checked(&g);
    assert_recoverable((&g).into());
    // Dropping the second use while its paid entry waits is rejected.
    let mut f = g.fork();
    f.state.rules.activation_uses.retain(|k| k.nth == 0);
    assert!(f.validate_state().is_err());
    settle(&mut g);
    assert_eq!(g.characteristics(imp).unwrap().power, Some(2.into()));
}

/// A board with Rapacious Dragon cast and resolved, its two Treasures on the
/// battlefield, a Murder in hand, a Grizzly Bears for each seat and an
/// untapped Mountain. Returns the game, Murder, the opposing Bears, my Bears
/// and one Treasure.
fn treasure_board() -> (Game, ObjectId, ObjectId, ObjectId, ObjectId) {
    let mut b = board(&[(RAPACIOUS_DRAGON, None)])
        .permanent_or_hand("Rapacious Dragon", 0, 0, true)
        .permanent_or_hand("Murder", 0, 0, true);
    for _ in 0..6 {
        b = b.permanent_or_hand("Mountain", 0, 0, false);
    }
    let mut g = Game::with_trace(
        b.permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .empty_libraries()
            .prepare(),
        TraceMode::Detailed,
    );
    let [murder, theirs, mine] = [1, 8, 9].map(|i| Driver::object(&g, i));
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[2, 3, 4, 5, 6]);
    settle(&mut g);
    let treasure = g
        .state
        .rules
        .objects
        .values()
        .find(|o| g.state.rules.tokens.contains_key(&o.id.card))
        .unwrap()
        .id;
    (g, murder, theirs, mine, treasure)
}

/// Sacrifice `source` toward a Murder that then cannot be paid, after
/// `edit` changes the board as the payment began; the cast and the
/// activation are reversed (CR 733.1). The source returns as its exact
/// prior row, every other permanent is unchanged, and no trigger or turn
/// fact is created.
fn reverse_with_row(
    g: &mut Game,
    murder: ObjectId,
    target: ObjectId,
    source: ObjectId,
    edit: impl FnOnce(&mut Game),
) {
    assert_eq!(Driver::request(g, u64::MAX).reason, Reason::Priority);
    edit(g);
    let others = |g: &Game| {
        let mut objects = g.state.rules.objects.clone();
        objects.remove(&murder.card);
        objects
    };
    let before = others(g);
    let history = g.state.rules.history.clone();
    let next_trigger = g.state.rules.next_trigger_id;
    failed_murder(g, murder, target, source, |g| {
        let now = &g.state.rules.objects[&source.card];
        assert_ne!(now.id, source);
        assert!(matches!(now.zone, Zone::Graveyard { .. }));
        assert!(g.state.rules.pending_triggers.is_empty());
    });
    assert_eq!(others(g), before);
    assert_eq!(g.state.rules.history, history);
    assert!(g.state.rules.pending_triggers.is_empty());
    assert_eq!(g.state.rules.next_trigger_id, next_trigger);
}

/// CR 733.1, 122.1, 606.3, 301.5, 613.7e: a Treasure (its token
/// definition made an Equipment on this private board) attached to my
/// Grizzly Bears, holding four loyalty counters and this turn's loyalty
/// use, is sacrificed for mana and the payment reversed. It returns with
/// the same loyalty, loyalty use, attachment and attachment timestamp,
/// not as a bare new permanent. The edited token is not a reachable state,
/// so only the rules outcome is asserted here.
#[test]
fn reversed_mana_sacrifice_restores_loyalty_and_attachment() {
    let (mut g, murder, theirs, mine, treasure) = treasure_board();
    reverse_with_row(&mut g, murder, theirs, treasure, |g| {
        std::sync::Arc::make_mut(&mut g.state.rules.tokens)
            .get_mut(&treasure.card)
            .unwrap()
            .definition
            .characteristics
            .subtypes = vec!["Equipment".into()];
        let timestamp = 1;
        let turn = g.state.rules.turn.number;
        let row = g.state.rules.objects.get_mut(&treasure.card).unwrap();
        row.loyalty_counters = 4.into();
        row.loyalty_used_turn = Some(turn);
        row.attached_to = Some(AttachmentHost::Object(mine));
        row.attachment_timestamp = Some(timestamp);
    });
    let row = g.current(treasure).unwrap();
    assert_eq!(row.id, treasure);
    assert_eq!(row.loyalty_counters, 4.into());
    assert_eq!(row.loyalty_used_turn, Some(g.state.rules.turn.number));
    assert_eq!(row.attached_to, Some(AttachmentHost::Object(mine)));
}

/// CR 733.1, 701.27a, 712.18: a Treasure whose token definition is made
/// transforming on this private board, transformed once (its back face, a
/// second Treasure face, up), is sacrificed for mana and the payment
/// reversed: it returns transformed with its back face up. Not a reachable
/// state, so only the rules outcome is asserted here.
#[test]
fn reversed_mana_sacrifice_restores_the_transformed_face() {
    let (mut g, murder, theirs, _, treasure) = treasure_board();
    reverse_with_row(&mut g, murder, theirs, treasure, |g| {
        let definition = &mut std::sync::Arc::make_mut(&mut g.state.rules.tokens)
            .get_mut(&treasure.card)
            .unwrap()
            .definition;
        let mut back = definition.clone();
        back.name = "Treasure Back".into();
        definition.layout = FaceLayout::Transforming;
        definition.back_face = Some(Box::new(back));
        g.state
            .rules
            .objects
            .get_mut(&treasure.card)
            .unwrap()
            .transforms = 1;
        assert_eq!(
            g.copiable_definition(treasure).unwrap().name,
            "Treasure Back"
        );
    });
    let row = g.current(treasure).unwrap();
    assert_eq!((row.id, row.transforms), (treasure, 1));
    assert_eq!(row.face(), CardFace::Back);
    assert_eq!(
        g.copiable_definition(treasure).unwrap().name,
        "Treasure Back"
    );
}

/// CR 733.1: a restored snapshot may not hold a mana receipt whose
/// captured source row could not have activated a battlefield mana ability:
/// off the battlefield, phased out, a hideaway link, an Adventure
/// permission, a loyalty use stamped on turn 0 or a future turn, or a broken
/// attachment pair (one half missing, or a timestamp not yet issued).
/// Forges a captured source row given the game's (turn, next attachment
/// timestamp).
type RowForgery = fn(&mut ObjectBefore, (u64, u64));

#[test]
fn restore_rejects_forged_mana_receipt_source_rows() {
    let (mut g, murder, theirs, _, treasure) = treasure_board();
    failed_murder(&mut g, murder, theirs, treasure, |g| {
        let clock = (
            g.state.rules.turn.number,
            g.state.rules.timestamps.test_next(),
        );
        let forgeries: [RowForgery; 9] = [
            |row, _| row.zone = Zone::Graveyard { owner: row.owner },
            |row, _| {
                row.phased_out = Some(PhaseReturn::Direct {
                    controller_at_phase_out: PlayerId(0),
                })
            },
            |row, _| {
                row.hideaway = Some(
                    serde_json::from_value(serde_json::json!({
                        "card": row.object,
                        "source": row.object,
                        "source_block": 0,
                        "source_handles": ["v0-o1", "v1-o1", "v2-o1", "v3-o1"],
                        "lookers": [true, false, false, false],
                    }))
                    .unwrap(),
                )
            },
            |row, _| row.adventure_player = Some(PlayerId(0)),
            |row, _| row.loyalty_used_turn = Some(0),
            |row, (turn, _)| row.loyalty_used_turn = Some(turn + 1),
            |row, _| row.attachment_timestamp = Some(1),
            |row, _| row.attached_to = Some(AttachmentHost::Object(row.object)),
            |row, (_, next)| {
                row.attached_to = Some(AttachmentHost::Object(row.object));
                row.attachment_timestamp = Some(next);
            },
        ];
        for (i, forge) in forgeries.into_iter().enumerate() {
            let mut f = g.fork();
            let (Frame::Mana { cast } | Frame::Payment { cast, .. }) = &mut f.state.rules.frame
            else {
                panic!("expected a mana window")
            };
            let receipt = cast
                .mana_activations
                .iter_mut()
                .find(|r| r.sacrificed)
                .unwrap();
            forge(&mut receipt.source, clock);
            assert_eq!(
                f.validate_state().map_err(|e| e.to_string()),
                Err("invalid mana receipt permanent facts".into()),
                "forgery {i}"
            );
        }
    });
}

fn clues(g: &Game) -> Vec<ObjectId> {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && g.state.rules.tokens.contains_key(&o.id.card)
                && g.copiable_definition(o.id)
                    .is_ok_and(|d| d.name == "Clue Token")
        })
        .map(|o| o.id)
        .collect()
}

fn sacrifices(g: &Game, seat: usize) -> usize {
    turn_history(g, seat)
        .filter(|fact| matches!(fact, HistoryFact::Sacrificed { .. }))
        .count()
}

/// Detective's Satchel: "When this artifact enters, investigate twice. {T}:
/// Create a 1/1 colorless Thopter artifact creature token with flying.
/// Activate only if you've sacrificed an artifact this turn." Its own Clues
/// are two performances (CR 608.2c); the Thopter is offered only after one
/// is sacrificed (CR 602.5, 701.21a), and the activation restores.
#[test]
fn detectives_satchel_taps_only_after_you_sacrifice_an_artifact() {
    let prepared = board(&[(SATCHEL, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Detective's Satchel", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .libraries("Island", 3)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    cast_and_resolve(&mut g, 0, None, &[1, 2, 3, 4]);
    let satchel = Driver::object(&g, 0);
    let [clue, _] = clues(&g).try_into().unwrap();
    assert!(!may(&g, 0, satchel, 0));
    assert!(!actions(&mut g).contains(&activate(satchel, 0)));
    let hand = hand_size(&g, 0);
    Driver::action(&mut g, activate(clue, 0));
    Driver::pay(&mut g, &[5, 6]);
    settle(&mut g);
    assert_eq!(hand_size(&g, 0), hand + 1);
    assert_eq!(sacrifices(&g, 0), 1);
    assert_eq!(clues(&g).len(), 1);
    assert!(may(&g, 0, satchel, 0));
    assert!(actions(&mut g).contains(&activate(satchel, 0)));
    Driver::action(&mut g, activate(satchel, 0));
    Driver::request(&mut g, u64::MAX);
    checked(&g);
    settle(&mut g);
    let thopters = g
        .state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && g.copiable_definition(o.id)
                    .is_ok_and(|d| d.name == "Thopter Token")
        })
        .count();
    assert_eq!(thopters, 1);
    assert_recoverable((&g).into());
}

/// CR 605.3b, 701.21a, 733.1: a Treasure sacrificed for mana is a sacrifice
/// of an artifact, so Detective's Satchel may tap; reversing that payment
/// removes the sacrifice with the departure, and the Satchel is refused
/// again.
#[test]
fn a_reversed_treasure_sacrifice_no_longer_permits_detectives_satchel() {
    let mut b = board(&[(RAPACIOUS_DRAGON, None), (SATCHEL, Some(Tiers::EXECUTES))])
        .permanent_or_hand("Rapacious Dragon", 0, 0, true)
        .permanent_or_hand("Detective's Satchel", 0, 0, false)
        .permanent_or_hand("Murder", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Lightning Bolt", 0, 0, true);
    for _ in 0..5 {
        b = b.permanent_or_hand("Mountain", 0, 0, false);
    }
    let mut g = Game::with_trace(b.empty_libraries().prepare(), TraceMode::Detailed);
    let [satchel, murder, theirs] = [1, 2, 3].map(|i| Driver::object(&g, i));
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[5, 6, 7, 8, 9]);
    settle(&mut g);
    let treasures: Vec<_> = g
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card))
        .map(|o| o.id)
        .collect();
    let [first, second] = treasures.try_into().unwrap();
    assert!(!may(&g, 0, satchel, 0));
    failed_murder(&mut g, murder, theirs, first, |g| {
        assert_eq!(sacrifices(g, 0), 1);
        checked(g);
    });
    assert_eq!(sacrifices(&g, 0), 0);
    assert!(!may(&g, 0, satchel, 0));

    // The same Treasure paying for a Lightning Bolt that completes.
    Driver::cast(&mut g, CardId(4));
    Driver::pick_object(&mut g, theirs);
    let d = Driver::request(&mut g, u64::MAX);
    let slot = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: second },
        })
        .unwrap();
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Activate { source: slot },
        },
    );
    let d = Driver::request(&mut g, u64::MAX);
    if matches!(d.reason, Reason::ManaColor { .. }) {
        let red = d.pick_one(&Candidate::Color { color: Color::R }).unwrap();
        g.respond(d.player, d.id, red).unwrap();
        Driver::request(&mut g, u64::MAX);
    }
    for pay in [
        PayAnswer::Finish {
            undo_on_failure: true,
        },
        PayAnswer::Spend {
            unrestricted: [(Color::R, Quantity::from(1))].into(),
        },
    ] {
        Driver::answer(&mut g, u64::MAX, Answer::Pay { pay });
    }
    settle(&mut g);
    assert_eq!(sacrifices(&g, 0), 1);
    assert!(may(&g, 0, satchel, 0));
    assert_recoverable((&g).into());
}
