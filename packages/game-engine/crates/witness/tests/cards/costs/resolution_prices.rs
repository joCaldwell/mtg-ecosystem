//! CR 118.5, 118.12a, 605.3a, 608.2b/h: the resolution offer locks
//! the price before the named payer activates mana abilities.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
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

const FORCE_SPIKE: &str = record!("896ea218-3019-47e4-b0a0-2487335872bb");
const IXIDORS_WILL: &str = record!("a84c9507-d054-4770-84f3-5a4b5a01d826");
const OVERRIDE: &str = record!("a2845761-7e43-4a88-8fc2-2d95d471b00c");
const PROTECT_THE_NEGOTIATORS: &str = record!("7ccd666a-0d56-4fe3-b16b-d035bf2ad420");
const SPELL_SYPHON: &str = record!("f30e9371-2c12-496a-80e1-40c3408defed");
const SPELL_STUTTER: &str = record!("f9bf996e-ae14-40a3-a8d8-f5725ddaa270");
const TOWER: &str = record!("1861e642-21d5-4232-89f3-b5557f2946c1");
const ZEPHYR_SPRITE: &str = record!("11f77158-0240-4882-94a4-6bd6b3d94bcc");

fn counter_board(raw: &str, name: &str, caster: u8, setup: &[&str]) -> Board {
    let mut cards = vec![(raw, Some(Tiers::EXECUTES))];
    cards.extend(setup.iter().map(|raw| (*raw, None)));
    board(&cards)
        .seats(4)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand(name, caster, caster, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", caster, caster, false)
        .permanent_or_hand("Island", caster, caster, false)
        .permanent_or_hand("Swamp", 0, 0, false)
}

fn game(board: Board) -> Game {
    // Every seat has three Islands in its library. All comparisons remain in turn 1.
    Game::with_trace(board.libraries("Island", 3).prepare(), TraceMode::Detailed)
}

fn request(game: &mut Game) -> Decision<Rules> {
    let decision = Driver::request(game, u64::MAX);
    assert_eq!(game.state.rules.turn.number, 1);
    decision
}

fn pass_round(game: &mut Game) {
    let first = request(game).player.0;
    for offset in 0..4 {
        let decision = request(game);
        assert_eq!(decision.reason, Reason::Priority);
        assert_eq!(decision.player.0, (first + offset) % 4);
        Driver::pass(game);
    }
}

fn cast_counter(game: &mut Game, card: u32, target: StackId, lands: &[u32]) {
    Driver::cast(game, CardId(card));
    let decision = request(game);
    answer_candidate(game, &decision, Candidate::Stack { stack: target });
    Driver::pay(game, lands);
}

fn offer(game: &mut Game, accept: bool) {
    let decision = request(game);
    assert_eq!(decision.player, PlayerId(0));
    assert_eq!(decision.reason, Reason::OptionalEffect);
    answer_candidate(
        game,
        &decision,
        Candidate::Flag {
            flag: if accept { Flag::Accept } else { Flag::Decline },
        },
    );
}

fn quote(game: &mut Game, generic: i64) -> Decision<Rules> {
    let decision = request(game);
    assert_eq!(decision.player, PlayerId(0));
    let Shape::Pay { cost, .. } = &decision.shape else {
        panic!("expected resolution price: {decision:?}");
    };
    assert_eq!(cost.generic, generic.into());
    assert!(cost.colored.is_empty());
    decision
}

fn activate_mana(game: &mut Game, card: u32) {
    let object = Driver::object(game, card);
    let decision = request(game);
    let source = decision
        .index(&Candidate::Action {
            action: Action::ActivateMana { object },
        })
        .unwrap();
    Driver::answer(
        game,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
}

fn finish(game: &mut Game) {
    Driver::answer(
        game,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
}

fn cast_bears(game: &mut Game) -> StackId {
    Driver::cast(game, CardId(0));
    Driver::pay(game, &[2, 3]);
    game.state.rules.stack.last().unwrap().id
}

fn bears_zone(game: &Game) -> Zone {
    game.zone(Driver::object(game, 0)).unwrap()
}

#[test]
fn spell_syphon_keeps_its_quote_when_the_payer_sacrifices_a_counted_permanent() {
    let mut game = game(
        counter_board(SPELL_SYPHON, "Spell Syphon", 0, &[TOWER])
            .permanent_or_hand("Phyrexian Tower", 0, 0, false)
            .permanent_or_hand("Rhystic Study", 0, 0, false)
            .permanent_or_hand("Storm Crow", 0, 0, false)
            .permanent_or_hand("Azure Mage", 0, 0, false),
    );
    let target = cast_bears(&mut game);
    cast_counter(&mut game, 1, target, &[4, 5]);
    pass_round(&mut game);
    request(&mut game);
    assert_recoverable_pending(&game);
    offer(&mut game, true);
    quote(&mut game, 3);
    for seat in 1..4 {
        assert!(observation(&game, seat).decision.is_none());
    }
    crate::payment_advice::assert_no_advice(&game, PlayerId(0));
    activate_mana(&mut game, 7);
    let choice = request(&mut game);
    answer_candidate(
        &mut game,
        &choice,
        Candidate::ManaAbility {
            ability: ManaAbilityIdentity::Printed { index: 1 },
        },
    );
    let crow = Driver::object(&game, 9);
    Driver::pick_object(&mut game, crow);
    let decision = quote(&mut game, 3);
    assert_eq!(
        game.zone(Driver::object(&game, 9)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    let Shape::Pay { cost, pool, .. } = &decision.shape else {
        unreachable!()
    };
    assert_eq!(pool.available().get(&Color::B), Some(&2.into()));
    assert!(pool.spend(cost).is_none());
    assert_restorable(&game);

    let mut forged: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let price = forged
        .pointer_mut("/state/frame/payment/cost/generic")
        .unwrap();
    assert_eq!(*price, serde_json::to_value(Quantity::from(3)).unwrap());
    *price = serde_json::to_value(Quantity::from(2)).unwrap();
    forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
    let forged = serde_json::to_string(&forged).unwrap();
    let error = Game::restore(game.prepared.as_ref().clone(), &forged)
        .err()
        .unwrap();
    assert!(error.contains("not reachable"), "{error}");

    let mut unpaid = game.fork();
    finish(&mut unpaid);
    assert_eq!(request(&mut unpaid).reason, Reason::Priority);
    assert_eq!(bears_zone(&unpaid), Zone::Graveyard { owner: PlayerId(0) });
    assert_recoverable((&unpaid).into());

    activate_mana(&mut game, 6);
    finish(&mut game);
    let decision = quote(&mut game, 3);
    let Shape::Pay {
        cost,
        pool,
        step: PayStep::Spend,
    } = &decision.shape
    else {
        panic!("expected locked-price spend: {decision:?}");
    };
    assert_restorable(&game);
    Driver::answer(
        &mut game,
        u64::MAX,
        Answer::Pay {
            pay: pool.spend(cost).unwrap(),
        },
    );
    assert_eq!(request(&mut game).reason, Reason::Priority);
    assert_eq!(bears_zone(&game), Zone::Stack);
    pass_round(&mut game);
    assert_eq!(request(&mut game).reason, Reason::Priority);
    assert_eq!(bears_zone(&game), Zone::Battlefield);
    assert_recoverable((&game).into());
}

#[test]
fn spell_stutter_counts_its_casters_faeries_and_charges_the_other_player() {
    let mut game = game(
        counter_board(SPELL_STUTTER, "Spell Stutter", 1, &[ZEPHYR_SPRITE])
            .permanent_or_hand("Zephyr Sprite", 1, 1, false)
            .permanent_or_hand("Zephyr Sprite", 0, 0, false)
            .permanent_or_hand("Zephyr Sprite", 0, 0, false),
    );
    let target = cast_bears(&mut game);
    Driver::pass(&mut game);
    assert_eq!(request(&mut game).player, PlayerId(1));
    cast_counter(&mut game, 1, target, &[4, 5]);
    pass_round(&mut game);
    offer(&mut game, true);
    quote(&mut game, 3);
    Driver::pay(&mut game, &[6]);
    assert_eq!(request(&mut game).reason, Reason::Priority);
    assert_eq!(bears_zone(&game), Zone::Graveyard { owner: PlayerId(0) });
    assert_recoverable((&game).into());
}

#[test]
fn override_counts_noncreature_artifacts_its_caster_controls() {
    let mut game = game(
        counter_board(OVERRIDE, "Override", 1, &[])
            .permanent_or_hand("Darksteel Relic", 1, 1, false)
            .permanent_or_hand("Darksteel Relic", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    let target = cast_bears(&mut game);
    Driver::pass(&mut game);
    cast_counter(&mut game, 1, target, &[4, 5, 9]);
    pass_round(&mut game);
    offer(&mut game, true);
    quote(&mut game, 1);
    Driver::pay(&mut game, &[6]);
    assert_eq!(request(&mut game).reason, Reason::Priority);
    assert_eq!(bears_zone(&game), Zone::Stack);
}

#[test]
fn ixidors_will_charges_two_for_wizards_across_controllers() {
    let mut game = game(
        counter_board(IXIDORS_WILL, "Ixidor's Will", 1, &[])
            .permanent_or_hand("Azure Mage", 0, 0, false)
            .permanent_or_hand("Azure Mage", 2, 2, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    let target = cast_bears(&mut game);
    Driver::pass(&mut game);
    cast_counter(&mut game, 1, target, &[4, 5, 9]);
    pass_round(&mut game);
    offer(&mut game, true);
    quote(&mut game, 4);
    finish(&mut game);
    assert_eq!(request(&mut game).reason, Reason::Priority);
    assert_eq!(bears_zone(&game), Zone::Graveyard { owner: PlayerId(0) });
}

#[test]
fn protect_the_negotiators_counts_the_soldier_created_before_its_offer() {
    for kicked in [false, true] {
        let mut game = game(
            counter_board(PROTECT_THE_NEGOTIATORS, "Protect the Negotiators", 1, &[])
                .permanent_or_hand("Plains", 1, 1, false),
        );
        let target = cast_bears(&mut game);
        Driver::pass(&mut game);
        Driver::cast(&mut game, CardId(1));
        let decision = request(&mut game);
        assert_eq!(decision.reason, Reason::AdditionalCosts);
        assert!(
            matches!(decision.candidates.as_slice(), [Candidate::AdditionalCost { id, .. }] if id == KICKER_COST)
        );
        let picks = if kicked { vec![0] } else { vec![] };
        Driver::answer(&mut game, u64::MAX, Answer::Pick { picks: vec![picks] });
        let decision = request(&mut game);
        answer_candidate(&mut game, &decision, Candidate::Stack { stack: target });
        Driver::pay(&mut game, if kicked { &[4, 5, 7] } else { &[4, 5] });
        pass_round(&mut game);
        offer(&mut game, true);
        quote(&mut game, i64::from(kicked));
        assert_eq!(game.state.rules.tokens.len(), usize::from(kicked));
        finish(&mut game);
        if !kicked {
            game.complete_test_mana();
        }
        assert_eq!(request(&mut game).reason, Reason::Priority);
        assert_eq!(
            bears_zone(&game),
            if kicked {
                Zone::Graveyard { owner: PlayerId(0) }
            } else {
                Zone::Stack
            },
        );
    }
}

#[test]
fn zero_resolution_price_still_requires_acceptance_and_force_spike_stays_fixed() {
    for (raw, name, expected, lands) in [
        (SPELL_SYPHON, "Spell Syphon", 0, &[4, 5][..]),
        (FORCE_SPIKE, "Force Spike", 1, &[4][..]),
    ] {
        let mut initial = game(counter_board(raw, name, 0, &[]));
        let target = cast_bears(&mut initial);
        cast_counter(&mut initial, 1, target, lands);
        pass_round(&mut initial);
        for accept in [true, false] {
            let mut game = initial.fork();
            offer(&mut game, accept);
            if accept {
                quote(&mut game, expected);
                let mana = if expected == 0 { &[][..] } else { &[6][..] };
                Driver::pay(&mut game, mana);
            }
            assert_eq!(request(&mut game).reason, Reason::Priority);
            assert_eq!(
                bears_zone(&game),
                if accept {
                    Zone::Stack
                } else {
                    Zone::Graveyard { owner: PlayerId(0) }
                },
            );
        }
    }
}

#[test]
fn spell_syphon_skips_the_offer_when_its_only_target_has_left_the_stack() {
    let mut game = game(
        counter_board(SPELL_SYPHON, "Spell Syphon", 0, &[FORCE_SPIKE])
            .permanent_or_hand("Force Spike", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let target = cast_bears(&mut game);
    cast_counter(&mut game, 1, target, &[4, 5]);
    cast_counter(&mut game, 7, target, &[8]);
    pass_round(&mut game);
    offer(&mut game, false);
    assert_eq!(request(&mut game).reason, Reason::Priority);
    assert_eq!(bears_zone(&game), Zone::Graveyard { owner: PlayerId(0) });
    pass_round(&mut game);
    assert_eq!(request(&mut game).reason, Reason::Priority);
    assert!(game.state.rules.stack.is_empty());
}
