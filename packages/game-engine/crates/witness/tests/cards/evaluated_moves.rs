//! current-cut zone changes performed by the shared evaluator.
//! CR 110.2a, 400.3, 400.7, 401.4, 603.2, 608.2b-c, 608.2h, 701.24a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir;
use mtg_contracts::{Definition, Instruction};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const BOOMERANG: &str = record!("dc4a4996-108a-4aac-850f-2d9f76403446");
const SWORDS: &str = record!("b1544f21-7e98-461b-aed5-e748b0168c52");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const EXCLUSION_MAGE: &str = record!("fd28fe55-36cd-4242-8dd4-edb58fbb9895");
const RUN_AGROUND: &str = record!("6ef9bf18-6b09-4398-a502-6867d999ab0c");
const NATURAL_OBSOLESCENCE: &str = record!("fbafbe3a-3980-4457-a77b-3f72df7b3329");
const OBLATION: &str = record!("860e744d-899c-43c7-84bb-d52c69d2f45a");
const MALANTHROPE: &str = record!("0f99e921-61e7-4fc8-8115-4162712b4737");
/// "When this creature enters, put target card from an opponent's
/// graveyard on the bottom of their library." (pinned Oracle text)
const LANDSCAPER_COLOS: &str = record!("144bef8b-3583-4e98-9285-a1965e7e17f8");
/// "This creature enters with three +1/+1 counters on it."
const FAITHFUL_WATCHDOG: &str = record!("139fb542-89fd-4b9e-87e6-ec925bcca93a");
/// "If one or more +1/+1 counters would be put on a creature you control,
/// that many plus one +1/+1 counters are put on it instead."
const HARDENED_SCALES: &str = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const FLICKER: &str = record!("19ea326f-45ff-4bc0-a957-7d3f22dd8c6f");
const GHOSTLY_FLICKER: &str = record!("ad0070db-6454-41cb-861f-8f5b8fc2a3b8");
const RESTORATION_ANGEL: &str = record!("dfbd3afc-9905-4cff-a4f4-df08a4d0a7fa");
const MIRACULOUS_RECOVERY: &str = record!("cea73a4b-e10a-4517-a92b-24a08321009f");
const HOARD_SMELTER: &str = record!("cf9db2be-3c95-45a2-ab85-694e3bd3bf1d");
const SUBDUE: &str = record!("81bac4b8-277b-415a-9064-a80a68fd7051");
const BRAMBLEGUARD_CAPTAIN: &str = record!("104baa4e-a3f3-45dc-979d-4c58b659ba1a");
const RUIN_GHOST: &str = record!("169705c3-32c1-4628-b108-c37ca5f27e24");
const DISPLACE: &str = record!("334e2147-5944-4558-b2bc-2f2bfb96dfa5");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const SILHANA_LEDGEWALKER: &str = record!("5b15dcac-38dc-4957-bc01-40153ea07559");
const HALLOWED_FOUNTAIN: &str = record!("f1750962-a87c-49f6-b731-02ae971ac6ea");
/// "Return all enchantment cards from your graveyard to the battlefield.
/// (Auras with nothing to enchant remain in your graveyard.)"
const REPLENISH: &str = record!("523ae937-5535-490d-96ea-07f331b5e5ad");
const HOLY_STRENGTH: &str = record!("9357de36-f8be-4f49-b2c8-9fe9eaf82b07");
const ZOETIC_CAVERN: &str = record!("3763de30-28e1-4689-a71c-07d2fea3a466");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen evaluated move witness failed: {result:?}");
    };
    *definition
}

/// Each frozen card compiles and every one of its moves occupies the
/// evaluated cell or one of the two reviewed higher-tier labels.
fn board(cards: &[&str]) -> Board {
    let moves = cards.iter().map(|raw| lowered(raw)).collect();
    board_of(moves, &[])
}

/// `moves` carry a move; `others` are frozen cards without one.
fn board_of(moves: Vec<Definition>, others: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in moves {
        catalog.definitions.push(definition);
    }
    catalog
        .definitions
        .extend(others.iter().map(|raw| lowered(raw)));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "r5-evaluated-moves")
        .step(TurnStep::PrecombatMain)
        .seed([41; 32])
}

fn checked(g: &Game) {
    assert_restorable(g);
}

fn observation(g: &Game, seat: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(o)) =
        g.observe(PlayerId(seat), Budget::unlimited())
    else {
        panic!("missing observation for seat {seat}");
    };
    o
}

/// Pass priority until the stack is empty, recovering at the end.
fn settle(g: &mut Game) {
    settle_at(g, 1);
}

fn settle_at(g: &mut Game, quantum: u64) {
    for _ in 0..32 {
        let d = Driver::request(g, quantum);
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

/// Pass priority until a non-priority decision.
fn next_choice(g: &mut Game) -> Decision<Rules> {
    next_choice_at(g, 1)
}

fn next_choice_at(g: &mut Game, quantum: u64) -> Decision<Rules> {
    for _ in 0..32 {
        let d = Driver::request(g, quantum);
        if d.reason != Reason::Priority {
            checked(g);
            return d;
        }
        Driver::pass(g);
    }
    panic!("no resolution choice");
}

fn cast_at(g: &mut Game, card: u32, target: u32, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    Driver::pick_object(g, Driver::object(g, target));
    Driver::pay(g, lands);
}

fn library(g: &Game, seat: u8) -> Vec<CardId> {
    g.state.rules.libraries[&PlayerId(seat)].clone()
}

fn known_library(g: &Game, viewer: u8) -> Vec<String> {
    observation(g, viewer)
        .view
        .objects
        .iter()
        .filter(|o| matches!(o.zone, Zone::Library { .. }))
        .map(|o| o.oracle_id.clone())
        .collect()
}

#[test]
fn actual_movement_result_reenters_under_the_printed_controller() {
    for (raw, spell, controller, mana) in [
        (CLOUDSHIFT, "Cloudshift", PlayerId(0), &[2][..]),
        (FLICKER, "Flicker", PlayerId(1), &[2, 3][..]),
    ] {
        let mut game = Game::new(
            board(&[raw])
                .permanent_or_hand(spell, 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .empty_libraries()
                .prepare(),
        );
        let prior = Driver::object(&game, 1);
        cast_at(&mut game, 0, 1, mana);
        settle(&mut game);
        let returned = Driver::object(&game, 1);
        assert_eq!(returned.incarnation, prior.incarnation + 2);
        assert_eq!(game.zone(returned), Some(Zone::Battlefield));
        assert_eq!(
            game.state.rules.objects[&returned.card].controller,
            controller
        );
    }
}

/// CR 303.4f, 400.7, 702.11b: an exiled Aura can choose a legal host
/// with hexproof as it returns.
#[test]
fn flickered_aura_chooses_a_new_host() {
    let mut game = Game::new(
        board_of(vec![lowered(FLICKER)], &[PACIFISM, SILHANA_LEDGEWALKER])
            .permanent_or_hand("Flicker", 0, 0, true)
            .permanent_or_hand("Pacifism", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Silhana Ledgewalker", 1, 1, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let first_host = Driver::object(&game, 2);
    let next_host = Driver::object(&game, 3);
    assert!(!game.targetable_by(next_host, PlayerId(0)));
    cast_at(&mut game, 1, 2, &[4, 5]);
    settle(&mut game);
    let aura = Driver::object(&game, 1);
    assert_eq!(
        game.current(aura).unwrap().attached_to,
        Some(AttachmentHost::Object(first_host))
    );

    cast_at(&mut game, 0, 1, &[6, 7]);
    let choice = next_choice(&mut game);
    assert_eq!(
        (choice.player, choice.reason),
        (PlayerId(0), Reason::EntryAttachment)
    );
    assert_eq!(game.zone(Driver::object(&game, 1)), Some(Zone::Exile));
    assert_recoverable((&game).into());
    Driver::pick_object(&mut game, next_host);
    settle(&mut game);
    let returned = Driver::object(&game, 1);
    assert_eq!(returned.incarnation, aura.incarnation + 2);
    assert_eq!(game.zone(returned), Some(Zone::Battlefield));
    assert_eq!(
        game.current(returned).unwrap().attached_to,
        Some(AttachmentHost::Object(next_host))
    );
    assert_recoverable((&game).into());
}

/// CR 110.2a, 614.12: the incoming controller chooses whether to pay life.
#[test]
fn incoming_controller_pays_for_a_land_owned_by_another_player() {
    let mut game = Game::new(
        board_of(vec![lowered(RUIN_GHOST)], &[HALLOWED_FOUNTAIN])
            .permanent_or_hand("Ruin Ghost", 0, 0, false)
            .permanent_or_hand("Hallowed Fountain", 1, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let ghost = Driver::object(&game, 0);
    let land = Driver::object(&game, 1);
    let mut controller_life = game.state.rules.players[0].life.clone();
    let owner_life = game.state.rules.players[1].life.clone();
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: ghost,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut game, land);
    Driver::pay(&mut game, &[2]);
    let choice = next_choice(&mut game);
    assert_eq!(
        (choice.player, &choice.reason),
        (PlayerId(0), &Reason::OptionalEffect)
    );
    assert_recoverable((&game).into());
    let pay = choice
        .pick_one(&Candidate::Flag { flag: Flag::Accept })
        .unwrap();
    game.respond(choice.player, choice.id, pay).unwrap();
    settle(&mut game);
    let returned = Driver::object(&game, 1);
    assert_eq!(returned.incarnation, land.incarnation + 2);
    let current = game.current(returned).unwrap();
    assert_eq!(current.zone, Zone::Battlefield);
    assert_eq!(game.state.rules.cards[&returned.card].owner, PlayerId(1));
    assert_eq!(current.controller, PlayerId(0));
    assert!(!current.tapped);
    controller_life.subtract(&Quantity::from(2));
    assert_eq!(game.state.rules.players[0].life, controller_life);
    assert_eq!(game.state.rules.players[1].life, owner_life);
}

#[test]
fn multiple_move_results_with_individual_owners_are_rejected_at_the_return() {
    let outcome = mtg_witness::compile_pinned(DISPLACE);
    let mtg_compiler::CompileResult::Unsupported { path, reason } = outcome else {
        panic!("expected a located Displace rejection, got {outcome:?}");
    };
    assert_eq!(path, "operand");
    assert_eq!(reason, "operand:result:owner_requires_single_target");
}

#[test]
fn declining_restoration_angel_does_not_perform_either_move() {
    let mut game = Game::new(
        board(&[RESTORATION_ANGEL])
            .permanent_or_hand("Restoration Angel", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let prior = Driver::object(&game, 1);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[2, 3, 4, 5]);
    assert!(matches!(
        next_choice(&mut game).reason,
        Reason::Targets { .. }
    ));
    Driver::pick_object(&mut game, prior);
    let ask = next_choice(&mut game);
    assert_eq!(ask.reason, Reason::OptionalEffect);
    assert_recoverable((&game).into());
    let mut accepted = restore_snapshot(&game, &game.snapshot().unwrap());
    for (game, flag) in [(&mut game, Flag::Decline), (&mut accepted, Flag::Accept)] {
        game.respond(
            ask.player,
            ask.id,
            ask.pick_one(&Candidate::Flag { flag }).unwrap(),
        )
        .unwrap();
        settle(game);
    }
    assert_eq!(Driver::object(&game, 1), prior);
    assert_eq!(
        Driver::object(&accepted, 1).incarnation,
        prior.incarnation + 2
    );
}

#[test]
fn the_plural_result_tracks_both_successors() {
    let mut game = Game::new(
        board(&[GHOSTLY_FLICKER])
            .permanent_or_hand("Ghostly Flicker", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let prior = [Driver::object(&game, 1), Driver::object(&game, 2)];
    Driver::cast(&mut game, CardId(0));
    let ask = Driver::request(&mut game, 1);
    let picks = prior
        .iter()
        .map(|&object| ask.index(&Candidate::Object { object }).unwrap())
        .collect();
    game.respond(ask.player, ask.id, Answer::Pick { picks: vec![picks] })
        .unwrap();
    Driver::pay(&mut game, &[3, 4, 5]);
    settle(&mut game);
    for old in prior {
        let next = game.object_id(old.card).unwrap();
        assert_eq!(next.incarnation, old.incarnation + 2);
        assert_eq!(game.zone(next), Some(Zone::Battlefield));
    }
}

#[test]
fn a_later_pump_measures_the_destroyed_targets_mana_value() {
    let mut game = Game::new(
        board_of(vec![], &[HOARD_SMELTER])
            .permanent_or_hand("Hoard-Smelter Dragon", 0, 0, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let source = Driver::object(&game, 0);
    let target = Driver::object(&game, 1);
    let mut expected = game.characteristics(source).unwrap().power.unwrap();
    expected.add(&game.characteristics(target).unwrap().printed_mana_value());
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[2, 3, 4, 5]);
    settle(&mut game);
    let destroyed = Driver::object(&game, 1);
    assert_eq!(
        game.zone(destroyed),
        Some(Zone::Graveyard { owner: PlayerId(1) })
    );
    assert_eq!(game.characteristics(source).unwrap().power, Some(expected));
}

#[test]
fn subdue_measures_its_creature_target_as_the_spell_resolves() {
    for returned_in_response in [false, true] {
        let mut g = Game::new(
            board(&[SUBDUE])
                .permanent_or_hand("Subdue", 0, 0, true)
                .permanent_or_hand("Unsummon", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .empty_libraries()
                .prepare(),
        );
        let bears = Driver::object(&g, 2);
        let forest = Driver::object(&g, 3);
        let mut expected = g.characteristics(bears).unwrap().toughness.unwrap();
        expected.add(&g.characteristics(bears).unwrap().printed_mana_value());
        Driver::cast(&mut g, CardId(0));
        let targets = Driver::request(&mut g, u64::MAX);
        assert!(
            matches!(targets.reason, Reason::Targets { .. }),
            "{targets:?}"
        );
        assert!(
            targets
                .pick_one(&Candidate::Object { object: forest })
                .is_err()
        );
        Driver::pick_object(&mut g, bears);
        Driver::pay(&mut g, &[3, 4]);
        if returned_in_response {
            cast_at(&mut g, 1, 2, &[5]);
        }
        settle(&mut g);
        if returned_in_response {
            let returned = Driver::object(&g, 2);
            assert_ne!(returned, bears);
            assert_eq!(g.zone(returned), Some(Zone::Hand { owner: PlayerId(1) }));
        } else {
            assert_eq!(g.characteristics(bears).unwrap().toughness, Some(expected));
        }
    }
}

/// CR 608.2h: the combat trigger reads its source's last battlefield power.
#[test]
fn counted_pump_uses_last_known_source_power() {
    let mut game = Game::new(
        board_of(vec![], &[BRAMBLEGUARD_CAPTAIN])
            .permanent_or_hand("Brambleguard Captain", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Giant Growth", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let source = Driver::object(&game, 0);
    let target = Driver::object(&game, 1);
    let before = game.characteristics(target).unwrap();
    let choice = next_choice(&mut game);
    assert!(
        matches!(choice.reason, Reason::Targets { .. }),
        "{choice:?}"
    );
    Driver::pick_object(&mut game, target);
    cast_at(&mut game, 4, 0, &[5]);
    for _ in 0..4 {
        Driver::pass(&mut game);
    }
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    assert_eq!(game.state.rules.stack.len(), 1);
    let last_power = game.characteristics(source).unwrap().power.unwrap();
    assert_eq!(last_power, Quantity::from(5));
    cast_at(&mut game, 2, 0, &[3]);
    settle(&mut game);
    assert_eq!(
        game.zone(Driver::object(&game, 0)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    let after = game.characteristics(target).unwrap();
    let mut expected_power = before.power.unwrap();
    expected_power.add(&last_power);
    assert_eq!(after.power, Some(expected_power));
    assert_eq!(after.toughness, before.toughness);
}

#[test]
fn counters_act_on_the_entered_incarnation() {
    let mut game = Game::new(
        board(&[MIRACULOUS_RECOVERY])
            .permanent_or_hand("Miraculous Recovery", 0, 0, true)
            .card(
                "Grizzly Bears",
                0,
                0,
                Zone::Graveyard { owner: PlayerId(0) },
            )
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let prior = Driver::object(&game, 1);
    cast_at(&mut game, 0, 1, &[2, 3, 4, 5, 6]);
    settle(&mut game);
    let entered = Driver::object(&game, 1);
    assert_eq!(entered.incarnation, prior.incarnation + 1);
    assert_eq!(game.zone(entered), Some(Zone::Battlefield));
    assert_eq!(
        game.state.rules.objects[&entered.card].plus_one_counters,
        1.into()
    );
}

/// CR 608.2b, 400.7: Unsummon's target left before it resolved, so the
/// spell does nothing; the card that left is not returned a second time.
#[test]
fn unsummon_skips_a_target_that_left_before_it_resolves() {
    let mut g = Game::new(
        board(&[BOOMERANG])
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Boomerang", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let bears = Driver::object(&g, 2);
    cast_at(&mut g, 0, 2, &[3]);
    // CR 117.3c: the caster receives priority and responds.
    cast_at(&mut g, 1, 2, &[4, 5]);
    checked(&g);
    settle(&mut g);
    let hand = Zone::Hand { owner: PlayerId(1) };
    let returned = Driver::object(&g, 2);
    assert_ne!(returned, bears);
    assert_eq!(g.zone(returned), Some(hand));
    assert_eq!(
        g.zone(Driver::object(&g, 0)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    // One movement of the bears: Boomerang's.
    let moves = g
        .trace()
        .occurrences()
        .filter(|e| {
            matches!(e, OccurrenceResult { actual: EventFacts { movement: Some(movement), .. }, .. }
            if movement.previous.card == CardId(2))
        })
        .count();
    assert_eq!(moves, 1);
}

/// CR 400.3, 608.2h: exiling a creature another player owns puts it in
/// exile; its last-known controller gains life equal to its last-known
/// power after it has left the battlefield.
#[test]
fn swords_reads_the_exiled_creatures_last_known_controller_and_power() {
    let mut g = Game::new(
        board(&[SWORDS])
            .permanent_or_hand("Swords to Plowshares", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let life = |g: &Game, seat: usize| g.state.rules.players[seat].life.clone();
    let before = (life(&g, 0), life(&g, 1));
    cast_at(&mut g, 0, 1, &[2]);
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile));
    let mut gained = before.0.clone();
    gained.add(&Quantity::from(2));
    assert_eq!((life(&g, 0), life(&g, 1)), (gained, before.1));
}

/// CR 110.2a, 603.2, 400.3: Reanimate puts an opponent's creature card
/// onto the battlefield under its caster's control, whose entry trigger
/// is that player's. Returning it later sends it to its owner's hand.
#[test]
fn reanimated_creature_triggers_for_its_controller_and_returns_to_its_owner() {
    let mut g = Game::new(
        board(&[REANIMATE, EXCLUSION_MAGE])
            .permanent_or_hand("Reanimate", 0, 0, true)
            .card(
                "Exclusion Mage",
                1,
                1,
                Zone::Graveyard { owner: PlayerId(1) },
            )
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let life = g.state.rules.players[0].life.clone();
    cast_at(&mut g, 0, 1, &[3]);
    let trigger = next_choice(&mut g);
    // The entry trigger's controller chooses its target: the opponent's
    // creature (CR 603.3d).
    assert_eq!(trigger.player, PlayerId(0));
    let bears = Driver::object(&g, 2);
    Driver::pick_object(&mut g, bears);
    settle(&mut g);
    let mage = Driver::object(&g, 1);
    assert_eq!(g.zone(mage), Some(Zone::Battlefield));
    assert_eq!(g.state.rules.objects[&mage.card].controller, PlayerId(0));
    assert_eq!(
        g.zone(Driver::object(&g, 2)),
        Some(Zone::Hand { owner: PlayerId(1) })
    );
    let mut lost = life;
    lost.subtract(&Quantity::from(3));
    assert_eq!(g.state.rules.players[0].life, lost);
    // CR 400.3: the stolen permanent goes to its owner's hand.
    cast_at(&mut g, 4, 1, &[5]);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 1)),
        Some(Zone::Hand { owner: PlayerId(1) })
    );
}

/// CR 401.4: a permanent goes on top of or under its owner's library. No
/// seat receives a library position the others lack, and the same seed
/// plays the same way. Oblation's "shuffles it into their library" binds
/// "it" to its target, but "then draws two cards" names the owner as an
/// unprinted recipient the block account declines.
#[test]
fn library_moves_place_on_top_or_bottom_deterministically() {
    crate::account_rejects(OBLATION, "account:printed:recipient:/effects/0/steps/1");
    let run = || {
        let mut setup = board(&[RUN_AGROUND, NATURAL_OBSOLESCENCE])
            .permanent_or_hand("Run Aground", 0, 0, true)
            .permanent_or_hand("Natural Obsolescence", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Sol Ring", 1, 1, false);
        for land in ["Island", "Island", "Island", "Island", "Forest", "Forest"] {
            setup = setup.permanent_or_hand(land, 0, 0, false);
        }
        let mut g = Game::new(
            setup
                .libraries("Island", 3)
                .libraries("Forest", 3)
                .prepare(),
        );
        let bears_id = oracle_id(FixtureCatalog::Witness.get(), "Grizzly Bears").to_owned();
        cast_at(&mut g, 0, 2, &[4, 5, 6, 7]);
        settle(&mut g);
        assert_eq!(library(&g, 1).first(), Some(&CardId(2)));
        for viewer in 0..2 {
            assert!(
                !known_library(&g, viewer).contains(&bears_id),
                "viewer {viewer}"
            );
        }
        cast_at(&mut g, 1, 3, &[8, 9]);
        settle(&mut g);
        assert_eq!(library(&g, 1).last(), Some(&CardId(3)));
        library(&g, 1)
    };
    assert_eq!(run(), run());
}

/// CR 400.2, 401.2, 402.3: in a four-player game a move from the battlefield
/// to a library tells every seat the same thing, and worlds that differ
/// only in another player's hand stay indistinguishable to the others.
#[test]
fn four_seat_moves_reveal_nothing_about_other_hidden_cards() {
    let world = |hidden: &str| {
        let mut g = Game::new(
            board(&[RUN_AGROUND])
                .permanent_or_hand("Run Aground", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .libraries("Forest", 2)
                .card(hidden, 2, 2, Zone::Hand { owner: PlayerId(2) })
                .prepare(),
        );
        cast_at(&mut g, 0, 1, &[2, 3, 4, 5]);
        settle(&mut g);
        assert_eq!(library(&g, 1).first(), Some(&CardId(1)));
        g
    };
    let (island, swamp) = (world("Island"), world("Swamp"));
    for viewer in [0, 1, 3] {
        assert_eq!(
            observation(&island, viewer),
            observation(&swamp, viewer),
            "viewer {viewer}"
        );
    }
    assert_ne!(observation(&island, 2), observation(&swamp, 2));
}

/// CR 608.2c, 608.2h, 406.2: "for each creature card exiled this way" reads
/// the cards the earlier step actually exiled, by their characteristics in
/// exile, once the whole graveyard has moved. A land card does not count.
#[test]
fn malanthrope_counts_the_creature_cards_exiled_this_way() {
    let graveyard = Zone::Graveyard { owner: PlayerId(1) };
    let mut g = Game::new(
        board(&[MALANTHROPE])
            .permanent_or_hand("Malanthrope", 0, 0, true)
            .card("Grizzly Bears", 1, 1, graveyard)
            .card("Grizzly Bears", 1, 1, graveyard)
            .card("Forest", 1, 1, graveyard)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[4, 5, 6]);
    let target = next_choice(&mut g);
    assert_eq!(target.player, PlayerId(0));
    let opponent = target
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Player { player } if *player == PlayerId(1)))
        .cloned()
        .expect("opponent target");
    let answer = target.pick_one(&opponent).unwrap();
    g.respond(target.player, target.id, answer).unwrap();
    settle(&mut g);
    for card in 1..4 {
        assert_eq!(g.zone(Driver::object(&g, card)), Some(Zone::Exile));
    }
    let malanthrope = Driver::object(&g, 0);
    assert_eq!(
        g.state.rules.objects[&malanthrope.card].plus_one_counters,
        Quantity::from(2)
    );
}

/// CR 400.7, 608.2c, 608.2h: a filtered "returned this way" read of a
/// permanent that went to its owner's hand tests the permanent's last-known
/// characteristics; the card now in that hand is not read. Nurturing Pixie's
/// shape ("return ... to its owner's hand. If a permanent was returned this
/// way, put a +1/+1 counter on this creature") does not
/// lower yet, so frozen Exclusion Mage's return trigger is followed by frozen
/// Malanthrope's "put a +1/+1 counter on this creature for each creature card
/// [moved] this way" step, which reads step 0 with a creature filter.
#[test]
fn a_returned_creature_counts_by_its_last_known_characteristics() {
    let mut mage = lowered(EXCLUSION_MAGE);
    let malanthrope = lowered(MALANTHROPE);
    let [
        Instruction::Kernel {
            node: kir::Node::Seq(steps),
            ..
        },
    ] = malanthrope.triggered[0].program.instructions.as_slice()
    else {
        panic!("Malanthrope's two-step trigger");
    };
    let program = &mut mage.triggered[0].program;
    let [Instruction::Kernel { node, .. }] = program.instructions.as_mut_slice() else {
        panic!("Exclusion Mage's one-step trigger");
    };
    *node = kir::Node::Seq(vec![node.clone(), steps[1].clone()]);
    mage.source_labels = None;
    mage.capabilities = mage.requirements();
    let mut g = Game::new(
        board_of(vec![mage], &[])
            .permanent_or_hand("Exclusion Mage", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[2, 3, 4]);
    let trigger = next_choice(&mut g);
    assert_eq!(trigger.player, PlayerId(0));
    let target = Driver::object(&g, 1);
    Driver::pick_object(&mut g, target);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 1)),
        Some(Zone::Hand { owner: PlayerId(1) })
    );
    let mage = Driver::object(&g, 0);
    assert_eq!(
        g.state.rules.objects[&mage.card].plus_one_counters,
        Quantity::from(1)
    );
}

/// CR 608.2c: Landscaper Colos's "on the bottom of their library" is the
/// library of the target card's owner. A card from seat 2's graveyard goes to
/// the bottom of seat 2's library; every other library keeps its size.
#[test]
fn landscaper_colos_puts_the_card_on_the_bottom_of_its_owners_library() {
    for quantum in [1, u64::MAX] {
        let mut board = board(&[LANDSCAPER_COLOS])
            .permanent_or_hand("Landscaper Colos", 0, 0, true)
            .card(
                "Grizzly Bears",
                2,
                2,
                Zone::Graveyard { owner: PlayerId(2) },
            );
        for _ in 0..6 {
            board = board.permanent_or_hand("Plains", 0, 0, false);
        }
        let mut g = Game::new(board.libraries("Island", 2).prepare());
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[2, 3, 4, 5, 6, 7]);
        let trigger = next_choice_at(&mut g, quantum);
        assert_eq!(trigger.player, PlayerId(0));
        let target = Driver::object(&g, 1);
        Driver::pick_object(&mut g, target);
        settle_at(&mut g, quantum);
        let libraries = &g.state.rules.libraries;
        assert_eq!(libraries[&PlayerId(2)].last(), Some(&CardId(1)));
        assert_eq!(libraries[&PlayerId(2)].len(), 3);
        assert_eq!(libraries[&PlayerId(0)].len(), 2);
        assert_eq!(libraries[&PlayerId(1)].len(), 2);
        assert_eq!(libraries[&PlayerId(3)].len(), 2);
    }
}

/// CR 122.6, 614.1c, 614.12: a creature card returned from a graveyard to
/// the battlefield enters with its printed counters as replaced by Hardened
/// Scales: Faithful Watchdog enters with 3 + 1.
#[test]
fn a_reanimated_creature_enters_with_replaced_counters() {
    let mut g = Game::new(
        board_of(
            vec![lowered(REANIMATE)],
            &[FAITHFUL_WATCHDOG, HARDENED_SCALES],
        )
        .permanent_or_hand("Reanimate", 0, 0, true)
        .card(
            "Faithful Watchdog",
            0,
            0,
            Zone::Graveyard { owner: PlayerId(0) },
        )
        .permanent_or_hand("Hardened Scales", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .empty_libraries()
        .prepare(),
    );
    let life = g.state.rules.players[0].life.clone();
    cast_at(&mut g, 0, 1, &[3]);
    settle(&mut g);
    let watchdog = Driver::object(&g, 1);
    assert_eq!(g.zone(watchdog), Some(Zone::Battlefield));
    assert_eq!(
        g.state.rules.objects[&watchdog.card].plus_one_counters,
        Quantity::from(4)
    );
    let mut lost = life;
    lost.subtract(&Quantity::from(2));
    assert_eq!(g.state.rules.players[0].life, lost);
}

/// Pass priority until `stop` accepts a decision, which is returned
/// unanswered; every turn on the way is checked as it begins.
fn pass_until(g: &mut Game, stop: impl Fn(&Game, &Decision<Rules>) -> bool) -> Decision<Rules> {
    let mut turn = g.state.rules.turn.clone();
    for _ in 0..256 {
        let d = Driver::request(g, u64::MAX);
        if g.state.rules.turn.number != turn.number {
            turn = g.state.rules.turn.clone();
            checked(g);
        }
        if stop(g, &d) {
            return d;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never stopped");
}

/// Until `seat` holds priority on an empty stack in its main phase.
fn main_of(g: &mut Game, seat: u8) {
    pass_until(g, |g, d| {
        d.reason == Reason::Priority
            && g.state.rules.active == Some(PlayerId(seat))
            && g.state.rules.turn.step == TurnStep::PrecombatMain
            && g.state.rules.stack.is_empty()
    });
    checked(g);
}

/// The Aura an entry-attachment question asks about.
fn asked_aura(d: &Decision<Rules>) -> ObjectId {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    match slots[0].subject.map(|i| &d.candidates[i as usize]) {
        Some(Candidate::Object { object }) => *object,
        other => panic!("{other:?}"),
    }
}

/// Whether any change the catalog can apply adds the creature type, which
/// would let a departed noncreature host have been a creature.
fn adds_creature_type(catalog: &Catalog) -> bool {
    let probe = serde_json::to_value(kir::Change::AddTypes {
        kinds: vec![CardKind::Creature],
    })
    .unwrap();
    fn walk(value: &serde_json::Value, probe: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(fields) => {
                let tagged = probe
                    .as_object()
                    .unwrap()
                    .iter()
                    .all(|(key, want)| key == "kinds" || fields.get(key) == Some(want));
                (tagged
                    && fields["kinds"]
                        .as_array()
                        .is_some_and(|kinds| kinds.contains(&"creature".into())))
                    || fields.values().any(|v| walk(v, probe))
            }
            serde_json::Value::Array(items) => items.iter().any(|v| walk(v, probe)),
            _ => false,
        }
    }
    walk(&serde_json::to_value(catalog).unwrap(), &probe)
}

/// CR 303.4f-g, 708.2, 800.4a: seat 1 casts Zoetic Cavern face down (a 2/2
/// creature) in its turn. In seat 0's next turn Replenish returns Pacifism
/// and Holy Strength; Pacifism is answered onto the face-down Cavern (or,
/// as the neighbour, onto seat 1's face-up Grizzly Bears), and seat 1
/// concedes while Holy Strength's host question is still open. The host
/// that left with its owner was legal when chosen, so the state validates
/// and restores without reading any face of it: Pacifism stays in the
/// graveyard, Holy Strength enters on its chosen host, and seats 2 and 3
/// play on with their life unchanged.
#[test]
fn replenish_keeps_an_aura_whose_face_down_host_left_with_its_owner() {
    replenish_after_the_host_leaves(true);
}

/// The neighbour of the test above: Pacifism's host is a face-up Grizzly
/// Bears, a creature whatever is read of it.
#[test]
fn replenish_keeps_an_aura_whose_face_up_host_left_with_its_owner() {
    replenish_after_the_host_leaves(false);
}

fn replenish_after_the_host_leaves(face_down: bool) {
    let seat_one = if face_down {
        "Zoetic Cavern"
    } else {
        "Grizzly Bears"
    };
    let prepared = board_of(
        vec![lowered(REPLENISH)],
        &[PACIFISM, HOLY_STRENGTH, ZOETIC_CAVERN],
    )
    .permanent_or_hand("Replenish", 0, 0, true)
    .permanent_or_hand("Plains", 0, 0, false)
    .permanent_or_hand("Plains", 0, 0, false)
    .permanent_or_hand("Plains", 0, 0, false)
    .permanent_or_hand("Plains", 0, 0, false)
    .card("Pacifism", 0, 0, Zone::Graveyard { owner: PlayerId(0) })
    .card(
        "Holy Strength",
        0,
        0,
        Zone::Graveyard { owner: PlayerId(0) },
    )
    .permanent_or_hand("Grizzly Bears", 0, 0, false)
    .permanent_or_hand(seat_one, 1, 1, face_down)
    .permanent_or_hand("Island", 1, 1, false)
    .permanent_or_hand("Island", 1, 1, false)
    .permanent_or_hand("Island", 1, 1, false)
    .libraries("Plains", 4)
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    assert!(!adds_creature_type(&g.prepared.catalog));
    let lives = [2, 3].map(|seat| g.state.rules.players[seat].life.clone());
    if face_down {
        main_of(&mut g, 1);
        let card = Driver::object(&g, 8);
        Driver::action(&mut g, Action::CastFaceDown { card });
        Driver::pay(&mut g, &[9, 10, 11]);
        settle(&mut g);
    } else {
        main_of(&mut g, 1);
    }
    let host = Driver::object(&g, 8);
    assert!(
        g.characteristics(host)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    main_of(&mut g, 0);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    let (pacifism, strength, bears) = (5, 6, 7);
    let d = pass_until(&mut g, |_, d| d.reason == Reason::EntryAttachment);
    assert_eq!(asked_aura(&d).card, CardId(pacifism));
    checked(&g);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Object { object: host }).unwrap(),
    )
    .unwrap();
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.reason, Reason::EntryAttachment);
    assert_eq!(asked_aura(&d).card, CardId(strength));
    checked(&g);
    g.concede(PlayerId(1)).unwrap();
    for _ in 0..64 {
        if !g.is_live(PlayerId(1)) {
            break;
        }
        if let Advance::Fault(fault) = g.advance(Budget::new(1)) {
            panic!("{fault}");
        }
    }
    assert!(!g.is_live(PlayerId(1)));
    assert!(g.state.rules.objects.get(&host.card).is_none());
    checked(&g);
    assert_recoverable((&g).into());
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.reason, Reason::EntryAttachment);
    let bears = Driver::object(&g, bears);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Object { object: bears }).unwrap(),
    )
    .unwrap();
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, pacifism)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    let strength = Driver::object(&g, strength);
    assert_eq!(
        g.current(strength).unwrap().attached_to,
        Some(AttachmentHost::Object(bears))
    );
    for (seat, life) in [2, 3].into_iter().zip(lives) {
        assert!(g.is_live(PlayerId(seat)));
        assert_eq!(g.state.rules.players[seat as usize].life, life);
    }
}
