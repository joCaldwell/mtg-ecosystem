//! CR 702.40, 702.101, 702.137 and 707.10.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec, setup};

const SYNDIC: &str = record!("8f5c52d2-0583-4c94-a043-15b2118877fa");
const SKEWER: &str = record!("c43b616e-ef87-4c12-810b-a1a3260168fa");
const CHATTER: &str = record!("7e6c7b57-bd6a-4ac8-bcab-c3a879f479c2");
const GRAPE: &str = record!("ebd2d760-5ad8-4027-b124-171822f3edfe");
const WEATHER: &str = record!("3a091f7b-efc9-4aaa-9da8-157ef8099a36");
const COUNTER: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const BEGGAR: &str = record!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const WAKE_THE_REFLECTIONS: &str = record!("211868ca-662b-4054-bf50-c9e16bb58c49");
const LANTERN: &str = record!("67a025eb-6e65-435c-becb-b51085175292");
const LIGHT_UP_THE_STAGE: &str = record!("8d286376-f386-43ab-a9bd-8478fb9e2497");

fn pass_until(game: &mut Game, reason: Reason<Rules>) -> Decision<Rules> {
    let d = game.next_choice();
    assert_eq!(d.reason, reason, "{d:?}");
    d
}

#[test]
fn extort_offers_either_color_and_counts_each_actual_loss() {
    for (basic, color) in [("Plains", Color::W), ("Swamp", Color::B)] {
        let mut game = setup(
            &[SYNDIC],
            &format!(
                "any; profile=r4-cost-witness; 0B Syndic of Tithes; 0H Lightning Bolt; \
                 0B Mountain; 0B {basic}; libs Island*3"
            ),
        );
        exec(&mut game, "cast 1; t p2; pay 2");
        let d = pass_until(&mut game, Reason::OptionalEffect);
        assert_eq!(d.player, PlayerId(0));
        assert!(game.observe_seat(1).decision.is_none());
        assert_restorable(&game);
        assert_recoverable((&game).into());
        let off_color = HybridPayment::Mana(mtg_contracts::Color::U);
        assert!(
            d.pick_one(&Candidate::HybridPayment { payment: off_color })
                .is_err()
        );
        assert!(
            game.quote_resolution_hybrid_payment(d.player, off_color)
                .is_err()
        );
        let answer = d
            .pick_one(&Candidate::HybridPayment {
                payment: HybridPayment::Mana(color),
            })
            .unwrap();
        assert!(game.respond(PlayerId(1), d.id, answer.clone()).is_err());
        game.reply(&d, answer);
        exec(&mut game, "pay 3; settle");
        check(&game, "life 0=43; life 1=39; life 2=36; life 3=39");
    }
}

/// The spectacle condition is the declaration's data (CR 702.137a), read
/// the same from the hand and from an exile play permission (Light Up the
/// Stage, CR 118.9).
#[test]
fn spectacle_requires_an_opponent_to_have_lost_life() {
    let mut game = setup(
        &[SKEWER, LIGHT_UP_THE_STAGE],
        "any; profile=r4-cost-witness; 0H Skewer the Critics; 0H Lightning Bolt*2; 0B Mountain*3; \
         0H Light Up the Stage; 0B Mountain*3; 0L Skewer the Critics; libs Island*3",
    );
    exec(&mut game, "play 6 pay=7,8,9 check");
    check(&game, "zone 10=E");
    exec(&mut game, "play 1 t=p0 pay=3 check");
    let quote = |game: &Game, zone: Zone| {
        let o = game.observe_seat(0);
        let card = o
            .view
            .objects
            .iter()
            .find(|o| o.oracle_id == "c43b616e-ef87-4c12-810b-a1a3260168fa" && o.zone == zone)
            .unwrap();
        game.quote_alternative_cast_cost(PlayerId(0), &card.handle)
            .unwrap()
    };
    let hand = Zone::Hand { owner: PlayerId(0) };
    assert!(quote(&game, hand).is_none());
    assert!(quote(&game, Zone::Exile).is_none());
    exec(&mut game, "play 2 t=p1 pay=4 check");
    assert_eq!(quote(&game, hand).unwrap().0, "spectacle");
    assert_eq!(quote(&game, Zone::Exile).unwrap().0, "spectacle");
    exec(&mut game, "cast 0");
    let d = game.expect_decision(0, Reason::AdditionalCosts);
    let candidate = d
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::AdditionalCost { id, .. } if id == "spectacle"))
        .unwrap();
    let choice = d.pick_one(candidate).unwrap();
    game.reply(&d, choice);
    exec(&mut game, "t p1; pay 5; settle");
    check(&game, "life 0=37; life 1=34");
    assert_recoverable((&game).into());
}

#[test]
fn storm_copies_the_spell_even_if_the_original_is_countered() {
    let mut game = setup(
        &[CHATTER, COUNTER],
        "any; profile=r4-cost-witness; 1H Lightning Bolt; 0H Chatterstorm; 1H Counterspell; \
         1B Mountain; 0B Forest*2; 1B Island*2; libs Island*3",
    );
    exec(
        &mut game,
        "pass; play 0 t=p0 pay=3 check; cast 1; pay 4,5; pass",
    );
    let id = game
        .state
        .rules
        .stack
        .iter()
        .find(|entry| entry.source.unwrap().card == CardId(1) && entry.kind.is_spell())
        .unwrap()
        .id;
    exec(&mut game, "cast 2");
    let reason = Driver::request(&mut game, 1).reason;
    pick(&mut game, 1, reason, &[Candidate::Stack { stack: id }]);
    exec(&mut game, "pay 6,7; settle");
    check(&game, "tok 0:Squirrel Token=1; zone 1=G0");
}

#[test]
fn disturb_back_enters_transformed_and_replaces_its_battlefield_move() {
    let mut game = setup(
        &[BEGGAR],
        "any; profile=r4-cost-witness; 0G Beloved Beggar; 0B Plains*6; 1H Murder; 1B Swamp*3; libs Island*3",
    );
    exec(&mut game, "cast_back 0; pay 1,2,3,4,5,6; settle");
    let permanent = &game.state.rules.objects[&CardId(0)];
    assert_eq!(
        (permanent.zone, permanent.id.face),
        (Zone::Battlefield, CardFace::Back)
    );
    exec(&mut game, "restore; pass; play 7 t=0 pay=8,9,10 check");
    let exiled = &game.state.rules.objects[&CardId(0)];
    assert_eq!(
        (exiled.zone, exiled.id.face),
        (Zone::Exile, CardFace::Front)
    );
    assert_restorable(&game);
    assert_recoverable((&game).into());
}

#[test]
fn disturb_aura_announces_its_host_and_exiles_when_the_host_leaves() {
    let mut game = setup(
        &[LANTERN],
        "any; profile=r4-cost-witness; 0G Lantern Bearer; 1B Grizzly Bears; 1H Murder; \
         1B Swamp*3; 0B Island*3; libs Island*3",
    );
    exec(&mut game, "cast_back 0; t 1; pay 6,7,8; settle");
    assert_eq!(game.obj(0).face, CardFace::Back);
    check(&game, "zone 0=B; attach 0=1");
    exec(&mut game, "restore; pass; play 2 t=1 pay=3,4,5 check");
    check(&game, "zone 0=E");
    assert_eq!(game.obj(0).face, CardFace::Front);
}

#[test]
fn storm_allows_new_targets_and_does_not_count_its_copies_again() {
    let mut game = setup(
        &[GRAPE, WEATHER],
        "any; profile=r4-cost-witness; 0H Lightning Bolt; 0H Grapeshot; 0H Weather the Storm; \
         0B Mountain*3; 0B Forest*2; 0H Lightning Bolt; 0B Mountain; 2B Grizzly Bears; libs Island*3",
    );
    exec(
        &mut game,
        "play 0 t=p1 pay=3 check; play 8 t=p2 pay=9 check; cast 1; t p1; pay 4,5",
    );
    let d = pass_until(&mut game, Reason::ResolveEntityChoice);
    assert!(
        d.index(&Candidate::Player {
            player: PlayerId(1)
        })
        .is_none()
    );
    assert_restorable(&game);
    assert_recoverable((&game).into());
    let bear = game.obj(10);
    let answer = d.pick_one(&Candidate::Object { object: bear }).unwrap();
    game.reply(&d, answer);
    let d = Driver::request(&mut game, 1);
    assert_eq!(d.reason, Reason::ResolveEntityChoice);
    assert_restorable(&game);
    assert_recoverable((&game).into());
    let answer = d
        .pick_one(&Candidate::Player {
            player: PlayerId(2),
        })
        .unwrap();
    game.reply(&d, answer);
    game.settle_and_recover();
    check(&game, "life 1=36; life 2=36");
    assert_eq!(game.state.rules.objects[&bear.card].marked_damage, 1.into());

    exec(&mut game, "play 2 pay=6,7 prio; settle");
    check(&game, "life 0=52");
}

const DUALCASTER: &str = record!("8eb7c0a5-6190-40de-b473-2d1daa3bbe28");
const CHAIN: &str = record!("ea14c26b-bf2f-48b4-b879-6e63069ded1f");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");

#[test]
fn chain_of_smog_lets_its_target_copy_the_current_invocation() {
    let mut game = setup(
        &[CHAIN],
        "any; profile=r4-cost-witness; 0H Chain of Smog; 0B Swamp*2; libs Island*3",
    );
    exec(&mut game, "cast 0; t p1; pay 1,2");
    let original = game.state.rules.stack.last().unwrap().id;

    for (copier, replacement) in [(1, 0), (0, 1)] {
        let decision = pass_until(&mut game, Reason::OptionalEffect);
        assert_eq!(decision.player, PlayerId(copier));
        assert_restorable(&game);
        answer_candidate(&mut game, &decision, Candidate::Flag { flag: Flag::Accept });

        let decision = Driver::request(&mut game, 1);
        assert_eq!(decision.reason, Reason::ResolveEntityChoice);
        assert_eq!(decision.player, PlayerId(copier));
        assert_restorable(&game);
        assert_recoverable((&game).into());
        answer_candidate(
            &mut game,
            &decision,
            Candidate::Player {
                player: PlayerId(replacement),
            },
        );

        let decision = Driver::request(&mut game, 1);
        assert_eq!(decision.reason, Reason::Priority);
        let copy = game.state.rules.stack.last().unwrap();
        assert!(copy.id > original);
        assert_eq!(copy.controller, PlayerId(copier));
        assert_eq!(copy.player_targets, [PlayerId(replacement)]);
        check(&game, "stack=1");
        assert_restorable(&game);
    }

    let decision = pass_until(&mut game, Reason::OptionalEffect);
    assert_eq!(decision.player, PlayerId(1));
    answer_candidate(
        &mut game,
        &decision,
        Candidate::Flag {
            flag: Flag::Decline,
        },
    );
    game.settle_and_recover();
}

#[test]
fn dualcaster_copies_a_live_target_but_cannot_copy_one_that_left() {
    for countered in [false, true] {
        let mut game = setup(
            &[DUALCASTER, COUNTER],
            "any; profile=r4-cost-witness; 0H Lightning Bolt; 0H Dualcaster Mage; 0H Counterspell; \
             0B Mountain*4; 0B Island*2; libs Island*3",
        );
        exec(&mut game, "cast 0; t p1; pay 3");
        let original = game.state.rules.stack.last().unwrap().id;
        exec(&mut game, "cast 1; pay 4,5,6");

        loop {
            let decision = Driver::request(&mut game, 1);
            if decision.reason == Reason::Priority {
                Driver::pass(&mut game);
            } else {
                assert!(
                    matches!(decision.reason, Reason::Targets { .. }),
                    "{decision:?}"
                );
                answer_candidate(&mut game, &decision, Candidate::Stack { stack: original });
                break;
            }
        }
        if countered {
            exec(&mut game, "cast 2");
            let decision = Driver::request(&mut game, 1);
            answer_candidate(&mut game, &decision, Candidate::Stack { stack: original });
            exec(&mut game, "pay 7,8");
        } else {
            let decision = pass_until(&mut game, Reason::ResolveEntityChoice);
            assert_restorable(&game);
            assert_recoverable((&game).into());
            game.reply(
                &decision,
                Answer::Pick {
                    picks: vec![vec![]],
                },
            );
        }
        game.settle_and_recover();
        assert_eq!(game.life(1), if countered { 40 } else { 34 }.into());
    }
}

fn cast_synthetic_permanent_copier(game: &mut Game, original: StackId) -> ObjectId {
    exec(game, "cast 1");
    let decision = Driver::request(game, 1);
    answer_candidate(game, &decision, Candidate::Stack { stack: original });
    exec(game, "pay 9,10");
    for _ in 0..game.live_players().len() {
        Driver::pass(game);
    }
    assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
    let copy = game.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, original);
    assert!(copy.paid.is_none());
    copy.source.unwrap()
}

fn copy_permanent_spell_board_with(name: &str, raws: &[&str], zone: Zone) -> Board {
    let mut catalog = mtg_witness::catalog(&[raws, &[TWINCAST, COUNTER]].concat());
    let copier = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Twincast")
        .unwrap();
    copier.oracle_id = "c6b478b9-c6e0-4cbc-a21a-0dc774570448".into();
    copier.name = "Synthetic Permanent Spell Copier".into();
    copier.spell.as_mut().unwrap().targets[0].domain = TargetDomain::stack_spells();
    assert_eq!(definition_tiers(copier).unwrap(), Tiers::EXECUTES);
    let mut board = board_with_catalog(&[], catalog)
        .step(TurnStep::PrecombatMain)
        .card(name, 0, 0, zone)
        .hand(0, "Synthetic Permanent Spell Copier")
        .hand(0, "Counterspell");
    board = board.battlefield_n(0, "Plains", 6);
    board = board.battlefield_n(0, "Island", 4);
    board
}

#[test]
fn a_double_faced_permanent_spell_copy_keeps_both_faces_and_its_back_up() {
    // CR 707.10g: the copy of the back-face permanent has both faces and
    // enters with the same face up as the spell it copies.
    // Wake the Reflections ({W} sorcery, "Populate.") is card 13, paid by
    // the Plains that is card 14.
    let mut game = copy_permanent_spell_board_with(
        "Beloved Beggar",
        &[BEGGAR, WAKE_THE_REFLECTIONS],
        Zone::Graveyard { owner: PlayerId(0) },
    )
    .hand(0, "Wake the Reflections")
    .battlefield(0, "Plains")
    .libraries("Island", 3)
    .game(TraceMode::Detailed);
    exec(&mut game, "cast_back 0; pay 3,4,5,6,7,8");
    let original = game.state.rules.stack.last().unwrap().id;
    let copy = cast_synthetic_permanent_copier(&mut game, original);
    assert_eq!(copy.face, CardFace::Back);
    let token = &game.state.rules.tokens[&copy.card];
    assert_eq!(token.definition.name, "Beloved Beggar");
    assert_eq!(
        token.definition.face(CardFace::Back).unwrap().name,
        "Generous Soul",
    );
    assert_restorable(&game);
    assert_recoverable((&game).into());
    let mut countered = game.fork();
    let copy_id = countered.state.rules.stack.last().unwrap().id;
    exec(&mut countered, "cast 2");
    let decision = Driver::request(&mut countered, 1);
    answer_candidate(
        &mut countered,
        &decision,
        Candidate::Stack { stack: copy_id },
    );
    exec(&mut countered, "pay 11,12");
    for _ in 0..countered.live_players().len() {
        Driver::pass(&mut countered);
    }
    for _ in 0..50 {
        if matches!(&countered.state.rules.frame, Frame::Resolve { frame } if frame.cursor == 1) {
            break;
        }
        countered.advance(Budget::new(1));
    }
    let Frame::Resolve { frame } = &countered.state.rules.frame else {
        panic!("counter outcome missing");
    };
    assert!(matches!(
        frame.outcomes.as_slice(),
        [InstructionOutcome::Countered { target, movement: Some(movement) }]
            if *target == copy_id && movement.previous == copy
    ));
    assert_restorable(&countered);
    assert_recoverable((&countered).into());
    countered.settle_and_recover();
    assert_ne!(
        countered
            .state
            .rules
            .objects
            .get(&copy.card)
            .map(|object| object.zone),
        Some(Zone::Battlefield),
    );
    game.settle_and_recover();
    let permanent = &game.state.rules.objects[&copy.card];
    assert_eq!(
        (permanent.zone, permanent.face()),
        (Zone::Battlefield, CardFace::Back)
    );

    // CR 701.36a, 707.8a: populating the back-up token creates a token with
    // both faces that enters with its back face up.
    let original = game.object_id(copy.card).unwrap();
    exec(&mut game, "cast 13; pay 14");
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    let decision = Driver::request(&mut game, 1);
    assert_eq!(decision.reason, Reason::ResolveObjectChoice, "{decision:?}");
    answer_candidate(&mut game, &decision, Candidate::Object { object: original });
    game.settle_and_recover();
    let populated = game
        .state
        .rules
        .tokens
        .keys()
        .copied()
        .find(|card| *card != copy.card)
        .and_then(|card| game.object_id(card))
        .expect("populate created no token");
    assert_eq!(game.zone(populated), Some(Zone::Battlefield));
    assert_eq!((populated.face, populated.incarnation), (CardFace::Back, 0));
    let token = &game.state.rules.tokens[&populated.card];
    assert_eq!(token.definition.name, "Beloved Beggar");
    assert_eq!(
        token.definition.face(CardFace::Back).unwrap().name,
        "Generous Soul",
    );
    assert_eq!(
        game.copiable_definition(populated).unwrap().name,
        "Generous Soul"
    );
    assert_restorable(&game);
    assert_recoverable((&game).into());
}
