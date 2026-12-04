//! current-cut witnesses for cycle and filtered discard events (CR 603.10,
//! 701.9a, 702.29a, 702.29d).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_core::HistoryFact;

const STOIC_CHAMPION: &str = record!("1203a80f-11ac-46ed-aa2a-5a6782b6303d");
const FLOURISHING_FOX: &str = record!("44add927-4e6b-408e-907f-6a665add8b16");
const HORROR: &str = record!("6de20c2c-b8a8-4f12-897b-a2f55d7eed87");
const GREEN_GOBLIN: &str = record!("d1f1e48f-f1f4-497f-9112-79159d2f443b");
const VIZIER: &str = record!("699fc7cf-1ad3-4c32-b3e4-49f9a2da4b26");
const TITANBONES: &str = record!("510bccb1-61cd-49f1-a54a-80352653d1e3");

fn collected(g: &Game, source: ObjectId) -> usize {
    g.trace()
        .diagnostics()
        .filter(|e| matches!(e, Event::TriggerCollected { source: s, .. } if *s == Some(source)))
        .count()
}

/// Flourishing Fox: "Whenever you cycle another card, put a +1/+1 counter
/// on this creature." Stoic Champion: "Whenever a player cycles a card,
/// this creature gets +2/+2 until end of turn." Cycling a second Fox
/// triggers each once, the opponent's Champion included; the cycled Fox's
/// own ability does not function from the graveyard (CR 702.29a, 702.29d).
/// Horror of the Broken Lands' "cycle or discard another card" is an
/// "other" context the block account declines.
#[test]
fn discard_events_cycling_triggers_cycle_observers_once() {
    crate::account_rejects(HORROR, "account:other:context");
    let mut g = Game::with_trace(
        prepare(
            board(&[FLOURISHING_FOX, STOIC_CHAMPION], TurnStep::PrecombatMain)
                .permanent_or_hand("Flourishing Fox", 0, 0, false)
                .permanent_or_hand("Stoic Champion", 1, 1, false)
                .permanent_or_hand("Flourishing Fox", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let (fox, champion, cycled) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
    );
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0]
            .condition
            .pattern(),
        EventPattern::Discards { cycled: true, .. }
    ));
    g.actual_journal = Some(Box::default());
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: cycled,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[3]);
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 3);
    checked(&g);
    settle(&mut g);
    assert_eq!(g.current(fox).unwrap().plus_one_counters, 1.into());
    assert_eq!([fox, champion].map(|o| collected(&g, o)), [1, 1]);
    let journal = g.actual_journal.take().unwrap();
    let actions: Vec<_> = journal
        .actuals
        .iter()
        .filter_map(|member| {
            member
                .facet(FacetKind::ZoneAction)
                .map(|action| (member, action))
        })
        .collect();
    assert!(
        matches!(actions.as_slice(), [(member, Facet::ZoneAction(ZoneAction::Discard {
        player: PlayerId(0), cycled: true
    }))] if member.zone_change().is_some_and(|move_| move_.previous == cycled))
    );
    assert_eq!(
        journal
            .ledger
            .records
            .iter()
            .filter(|row| matches!(row.fact, HistoryFact::Discarded { cycled: true }))
            .count(),
        1
    );
    assert_recoverable((&g).into());
}

/// A cleanup discard of an Island is a discard but not a cycle: the Fox
/// does not trigger. Green Goblin, Nemesis: "Whenever you
/// discard a nonland card, put a +1/+1 counter on target Goblin you
/// control. Whenever you discard a land card, create a tapped Treasure
/// token." Only its land row matches the discarded card, read in the
/// graveyard (CR 603.10, 701.9a). Horror of the Broken Lands rejects at
/// the block account.
#[test]
fn discard_events_filtered_discard_reads_the_discarded_card() {
    crate::account_rejects(HORROR, "account:other:context");
    let mut setup = board(&[FLOURISHING_FOX, GREEN_GOBLIN], TurnStep::End)
        .permanent_or_hand("Flourishing Fox", 0, 0, false)
        .permanent_or_hand("Green Goblin, Nemesis", 0, 0, false);
    for _ in 0..8 {
        setup = setup.permanent_or_hand("Island", 0, 0, true);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let (fox, goblin) = (Driver::object(&g, 0), Driver::object(&g, 1));
    assert!(matches!(
        g.definition(CardId(1)).unwrap().triggered[1].condition.pattern(),
        EventPattern::Discards { card, .. } if card.reads_characteristics()
    ));
    for _ in g.live_players() {
        Driver::pass(&mut g);
    }
    let discard = Driver::request(&mut g, u64::MAX);
    assert_eq!(discard.reason, Reason::Discard);
    let island = Driver::object(&g, 2);
    Driver::pick_object(&mut g, island);
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 1);
    // The pending land trigger retains the discarded card's facts.
    checked(&g);
    settle(&mut g);
    assert_eq!([fox, goblin].map(|o| collected(&g, o)), [0, 1]);
    let treasures = g
        .state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield && o.tapped && g.state.rules.tokens.contains_key(&o.id.card)
        })
        .count();
    assert_eq!(treasures, 1);
    assert_recoverable((&g).into());
}

/// Vizier of Tumbling Sands: "Cycling {1}{U}" and "When you cycle this card,
/// untap target permanent." The ability triggers from the graveyard the
/// cycled card was put into, under its owner's control, and untaps an
/// Island tapped for the cost before the cycling draw (CR 702.29c).
#[test]
fn discard_events_cycled_card_triggers_from_its_graveyard() {
    let mut g = Game::with_trace(
        prepare(
            board(&[VIZIER], TurnStep::PrecombatMain)
                .permanent_or_hand("Vizier of Tumbling Sands", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let (vizier, island) = (Driver::object(&g, 0), Driver::object(&g, 1));
    let definition = g.definition(CardId(0)).unwrap();
    let trigger = definition.triggered.last().unwrap();
    assert_eq!(trigger.functioning_zone, FunctioningZone::Graveyard);
    assert!(trigger.condition.pattern().discards_source());
    let ability = u32::try_from(
        definition
            .activated
            .iter()
            .position(|a| a.functioning_zone == FunctioningZone::Hand)
            .unwrap(),
    )
    .unwrap();
    let before = hand(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: vizier,
            ability: ActivatedAbilityIdentity::Printed { index: ability },
        },
    );
    Driver::pay(&mut g, &[1, 2]);
    assert!(g.current(island).unwrap().tapped);
    // The pending trigger's source is the card in its owner's graveyard.
    checked(&g);
    Driver::pick_object(&mut g, island);
    assert_eq!(g.state.rules.stack.len(), 2);
    checked(&g);
    settle(&mut g);
    assert!(!g.current(island).unwrap().tapped);
    assert_eq!(hand(&g, 0), before);
    assert_eq!(
        g.state
            .rules
            .objects
            .values()
            .filter(|o| o.id.card == CardId(0))
            .map(|o| o.zone)
            .collect::<Vec<_>>(),
        [Zone::Graveyard { owner: PlayerId(0) }]
    );
    assert_recoverable((&g).into());
}

/// Titanbones, Towering Heart: "When you discard this card, you gain 3
/// life." Discarding it and a Vizier of Tumbling Sands to hand size
/// triggers Titanbones from the graveyard; the Vizier was discarded but not
/// cycled, so its cycle trigger does not (CR 702.29a, 702.29c).
#[test]
fn discard_events_discarded_card_triggers_and_a_plain_discard_is_no_cycle() {
    let mut setup = board(&[VIZIER, TITANBONES], TurnStep::End)
        .permanent_or_hand("Titanbones, Towering Heart", 0, 0, true)
        .permanent_or_hand("Vizier of Tumbling Sands", 0, 0, true);
    for _ in 0..7 {
        setup = setup.permanent_or_hand("Island", 0, 0, true);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let cards = [Driver::object(&g, 0), Driver::object(&g, 1)];
    let before = life(&g, 0);
    for _ in g.live_players() {
        Driver::pass(&mut g);
    }
    let discard = Driver::request(&mut g, u64::MAX);
    assert_eq!(discard.reason, Reason::Discard);
    let picks = cards
        .iter()
        .map(|object| {
            discard
                .index(&Candidate::Object { object: *object })
                .unwrap()
        })
        .collect();
    g.respond(
        discard.player,
        discard.id,
        Answer::Pick { picks: vec![picks] },
    )
    .unwrap();
    drive(&mut g, &[], triggered);
    assert_eq!(g.state.rules.stack.len(), 1);
    checked(&g);
    settle(&mut g);
    assert_eq!(life(&g, 0), plus(&before, 3));
    assert_recoverable((&g).into());
}

const VALIANT_RESCUER: &str = record!("c9de9f0b-bf07-4171-b54d-69033424a212");

/// Valiant Rescuer: "Whenever you cycle another card for the first time
/// each turn, create a 1/1 white Human Soldier creature token." Cycling two
/// Flourishing Foxes creates one token; the turn ledger counts both cycles
/// (CR 603.2, 702.29a).
#[test]
fn discard_events_first_cycle_each_turn_triggers_once() {
    let mut g = Game::with_trace(
        prepare(
            board(&[VALIANT_RESCUER, FLOURISHING_FOX], TurnStep::PrecombatMain)
                .permanent_or_hand("Valiant Rescuer", 0, 0, false)
                .permanent_or_hand("Flourishing Fox", 0, 0, true)
                .permanent_or_hand("Flourishing Fox", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let rescuer = Driver::object(&g, 0);
    let condition = &g.definition(CardId(0)).unwrap().triggered[0].condition;
    assert!(matches!(
        condition.pattern(),
        EventPattern::Discards { cycled: true, .. }
    ));
    let expected = mtg_contracts::kir::HistoryQuery::event_prefix(
        condition.pattern(),
        mtg_contracts::kir::HistoryPlayer::EventPlayer,
    )
    .unwrap()
    .compare(mtg_contracts::kir::Cmp::Exactly, 1.into());
    assert_eq!(condition.match_if(), Some(&expected));
    for (card, land) in [(1, 3), (2, 4)] {
        let object = Driver::object(&g, card);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pay(&mut g, &[land]);
        checked(&g);
        settle(&mut g);
    }
    assert_eq!(
        u32::try_from(
            turn_history(&g, 0)
                .filter(|fact| matches!(fact, HistoryFact::Discarded { cycled: true }))
                .count()
        )
        .unwrap(),
        2
    );
    assert_eq!(collected(&g, rescuer), 1);
    let tokens = g
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card))
        .count();
    assert_eq!(tokens, 1);
    assert_recoverable((&g).into());
}

/// Seat 0 cycles a Fox before casting Valiant Rescuer, so its later cycle
/// is the turn's second and does not trigger, across a mid-turn restore;
/// seat 1's own first cycle that turn triggers seat 1's Rescuer, and seat
/// 0's first cycle of the next turn triggers seat 0's (CR 603.2, 702.29a).
#[test]
fn discard_events_first_cycle_counts_per_player_and_turn() {
    let mut setup = board(&[VALIANT_RESCUER, FLOURISHING_FOX], TurnStep::PrecombatMain)
        .permanent_or_hand("Valiant Rescuer", 0, 0, true)
        .permanent_or_hand("Flourishing Fox", 0, 0, true)
        .permanent_or_hand("Flourishing Fox", 0, 0, true)
        .permanent_or_hand("Flourishing Fox", 0, 0, true)
        .permanent_or_hand("Valiant Rescuer", 1, 1, false)
        .permanent_or_hand("Flourishing Fox", 1, 1, true)
        .permanent_or_hand("Plains", 1, 1, false);
    for _ in 0..5 {
        setup = setup.permanent_or_hand("Plains", 0, 0, false);
    }
    let prepared = prepare(setup);
    let mut g = Game::with_trace(prepared.clone(), TraceMode::Detailed);
    let soldiers = |g: &Game, seat: u8| {
        g.state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == Zone::Battlefield
                    && o.controller == PlayerId(seat)
                    && g.state.rules.tokens.contains_key(&o.id.card)
            })
            .count()
    };
    let cycle = |g: &mut Game, card: u32, land: u32| {
        let object = Driver::object(g, card);
        Driver::action(
            g,
            Action::ActivateAbility {
                object,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pay(g, &[land]);
        settle(g);
    };
    cycle(&mut g, 1, 7);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[8, 9]);
    settle(&mut g);
    // A mid-turn restore keeps the turn's cycle count.
    let snapshot = g.snapshot().unwrap();
    let mut g = Game::restore(prepared, &snapshot).unwrap();
    assert_eq!(
        u32::try_from(
            turn_history(&g, 0)
                .filter(|fact| matches!(fact, HistoryFact::Discarded { cycled: true }))
                .count()
        )
        .unwrap(),
        1
    );
    cycle(&mut g, 2, 10);
    assert_eq!(soldiers(&g, 0), 0);
    drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
    cycle(&mut g, 5, 6);
    assert_eq!((soldiers(&g, 0), soldiers(&g, 1)), (0, 1));
    drive(&mut g, &[], |g| {
        g.state.rules.turn.number == 2 && g.state.rules.priority == PlayerId(0)
    });
    assert_eq!(
        u32::try_from(
            turn_history(&g, 0)
                .filter(|fact| matches!(fact, HistoryFact::Discarded { cycled: true }))
                .count()
        )
        .unwrap(),
        0
    );
    cycle(&mut g, 3, 11);
    assert_eq!((soldiers(&g, 0), soldiers(&g, 1)), (1, 1));
    assert_recoverable((&g).into());
}
