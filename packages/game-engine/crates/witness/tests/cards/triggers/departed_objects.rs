//! A trigger object that has left the battlefield: a move acts on the card
//! it became, found by the trigger (CR 400.7, 400.7e), and a resolving
//! ability reads the object as it is now while that incarnation exists, or
//! from last known information once it has left (CR 603.10a, 608.2h).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const MICHELANGELO: &str = record!("e0e3feb8-2add-41c9-839c-587af6ca8f93");
const DEMONIC_VIGOR: &str = record!("00cb93a8-5d33-4c6a-9e2a-4b3560f76f3f");
const SURRAKAR_SPELLBLADE: &str = record!("e87813a3-893d-4416-9263-2ea2e3140490");
const FUNGAL_FORTITUDE: &str = record!("cf73d2e7-584f-41d0-8fc7-50d886dcf9fe");
const FOOLS_DEMISE: &str = record!("d719b761-a35d-4cec-b3fe-f0fc64278677");
const ACT_OF_TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");
const RAISE_THE_ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const UNHOLY_INDENTURE: &str = record!("df8fe368-00eb-42fa-89d6-794fc61f8f8c");
const SAFEHOLD_ELITE: &str = record!("68ca91ba-31fb-47e0-9b32-e4f3504cbbca");
const YOUNG_WOLF: &str = record!("8b492764-10b6-4506-be11-22daa9220a91");

fn counters(g: &Game, object: ObjectId) -> Quantity {
    let mut total = Quantity::from(0);
    for stack in &g.current(object).unwrap().counters {
        total.add(&stack.count);
    }
    total
}

fn library(g: &Game, seat: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone
                == Zone::Library {
                    owner: PlayerId(seat),
                }
        })
        .count()
}

/// Michelangelo dies to Murder; its trigger returns the card to its
/// owner's hand.
#[test]
fn a_dead_creature_returns_its_own_card() {
    let mut g = mtg_witness::board_executes(&[MICHELANGELO])
        .battlefield(0, "Michelangelo, On the Scene")
        .hand(0, "Murder")
        .battlefield_n(0, "Swamp", 2)
        .battlefield(0, "Swamp")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let michelangelo = g.obj(0);
    g.play_spell(1)
        .target_obj(michelangelo)
        .pay(&[2, 3, 4])
        .to_priority();
    drive(&mut g, &[], triggered);
    assert_eq!(
        g.card_zone(0).unwrap(),
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_restorable(&g);
    settle(&mut g);
    assert_eq!(g.card_zone(0).unwrap(), Zone::Hand { owner: PlayerId(0) });
    assert_recoverable((&g).into());
}

/// Demonic Vigor enchants the opponent's Grizzly Bears, which Lightning
/// Bolt kills: the Aura's controller's trigger returns the Bears card to
/// its owner's hand.
#[test]
fn an_aura_returns_its_dead_hosts_card_to_its_owner() {
    let mut g = mtg_witness::board_executes(&[DEMONIC_VIGOR])
        .hand(0, "Demonic Vigor")
        .battlefield(1, "Grizzly Bears")
        .hand(0, "Lightning Bolt")
        .battlefield(0, "Swamp")
        .battlefield(0, "Mountain")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let bears = g.obj(1);
    g.play_spell(0).target_obj(bears).pay(&[3]).to_priority();
    settle(&mut g);
    g.play_spell(2).target_obj(bears).pay(&[4]).to_priority();
    drive(&mut g, &[], triggered);
    assert_restorable(&g);
    settle(&mut g);
    assert_eq!(g.card_zone(1).unwrap(), Zone::Hand { owner: PlayerId(1) });
    assert_eq!(
        g.card_zone(0).unwrap(),
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_recoverable((&g).into());
}

/// Demonic Vigor on Michelangelo: both triggers name the one card. The
/// first returns it to hand; the second finds that card has become a new
/// object again and does nothing (CR 400.7).
#[test]
fn two_triggers_move_one_card_once() {
    let mut g = mtg_witness::board_executes(&[MICHELANGELO, DEMONIC_VIGOR])
        .battlefield(0, "Michelangelo, On the Scene")
        .hand(0, "Demonic Vigor")
        .hand(0, "Murder")
        .battlefield_n(0, "Swamp", 3)
        .battlefield(0, "Swamp")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let michelangelo = g.obj(0);
    g.play_spell(1)
        .target_obj(michelangelo)
        .pay(&[3])
        .to_priority();
    settle(&mut g);
    g.play_spell(2)
        .target_obj(michelangelo)
        .pay(&[4, 5, 6])
        .to_priority();
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 2);
    assert_restorable(&g);
    let hand_before = g.hand_cards(0).len();
    settle(&mut g);
    assert_eq!(g.card_zone(0).unwrap(), Zone::Hand { owner: PlayerId(0) });
    assert_eq!(g.hand_cards(0).len(), hand_before + 1);
    assert_recoverable((&g).into());
}

/// The cases of a dies trigger that returns the card to the battlefield.
#[derive(Clone, Copy, Debug)]
enum Return {
    /// Seat 0 steals seat 1's Bears, then enchants it with Fungal Fortitude.
    StolenToOwner,
    /// Seat 0's Fool's Demise is on seat 1's Bears.
    OpponentsToYou,
    /// Fool's Demise is on seat 0's own Soldier token.
    Token,
    /// Fungal Fortitude is on seat 1's commander, Isamaru.
    Commander,
    /// Fool's Demise is on seat 1's Bears, and seat 1 concedes while the
    /// trigger waits.
    OwnerConcedes,
}

/// Resolve to an empty stack. Seat 1 puts its commander into the command
/// zone (CR 903.9a).
fn settle_to_command_zone(g: &mut Game) {
    for _ in 0..256 {
        let d = g.req();
        if g.state.rules.stack.is_empty()
            && g.state.rules.pending_triggers.is_empty()
            && matches!(g.state.rules.frame, Frame::Priority)
        {
            return assert_restorable(g);
        }
        let answer = match &d.reason {
            Reason::Priority => default_answer(&d),
            Reason::CommanderReturn { .. } => d
                .pick_one(&Candidate::Flag {
                    flag: Flag::CommandZone,
                })
                .unwrap(),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.reply(&d, answer);
    }
    panic!("the board never settled");
}

/// CR 400.7e, 603.6c, 110.2a: the trigger returns the card that died from
/// the graveyard it went to, under its owner or the trigger's controller as
/// printed, and tapped as printed. A token (CR 111.8), a commander moved to
/// the command zone (CR 903.9a) and a card whose owner left the game (CR
/// 800.4a) are not returned, and nothing faults.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[test]
fn a_dead_creature_returns_to_the_battlefield() {
    for row in [
        Return::StolenToOwner,
        Return::OpponentsToYou,
        Return::Token,
        Return::Commander,
        Return::OwnerConcedes,
    ] {
        let mut records = compiled(&[FUNGAL_FORTITUDE, FOOLS_DEMISE], true);
        records.extend(compiled(&[ACT_OF_TREASON, RAISE_THE_ALARM], false));
        let lands = |b: Board| {
            ["Mountain", "Mountain", "Mountain", "Forest", "Swamp"]
                .into_iter()
                .chain(["Island"; 5])
                .chain(["Plains", "Plains", "Mountain"])
                .fold(b, |b, land| b.battlefield(0, land))
        };
        // Cards 0-4 are in seat 0's hand, 5-17 are its lands, 18 is the host.
        let hand = mtg_witness::board_defs(records)
            .step(TurnStep::PrecombatMain)
            .hand(0, "Act of Treason")
            .hand(0, "Fungal Fortitude")
            .hand(0, "Fool's Demise")
            .hand(0, "Raise the Alarm")
            .hand(0, "Lightning Bolt");
        let host = match row {
            Return::Commander => lands(hand)
                .battlefield(1, "Isamaru, Hound of Konda")
                .commander(CardId(18)),
            Return::Token => lands(hand),
            _ => lands(hand).battlefield(1, "Grizzly Bears"),
        };
        let mut g = host.libraries("Island", 6).game(TraceMode::Detailed);
        let mut host = 18;
        if let Return::Token = row {
            g.play_spell(3).pay(&[15, 16]).to_priority();
            settle(&mut g);
            host = g.state.rules.tokens.keys().next().unwrap().0;
        }
        let before = g.obj(host);
        if let Return::StolenToOwner = row {
            g.play_spell(0)
                .target_obj(before)
                .pay(&[5, 6, 7])
                .to_priority();
            settle(&mut g);
            assert_eq!(
                g.current(before).unwrap().controller,
                PlayerId(0),
                "{row:?}"
            );
        }
        match row {
            Return::StolenToOwner | Return::Commander => g
                .play_spell(1)
                .target_obj(before)
                .pay(&[8, 9])
                .to_priority(),
            _ => g
                .play_spell(2)
                .target_obj(before)
                .pay(&[10, 11, 12, 13, 14])
                .to_priority(),
        }
        settle(&mut g);
        g.play_spell(4).target_obj(before).pay(&[17]).to_priority();
        if let Return::Commander = row {
            settle_to_command_zone(&mut g);
        } else {
            drive(&mut g, &[], triggered);
            assert_restorable(&g);
            if let Return::OwnerConcedes = row {
                g.concede(PlayerId(1)).unwrap();
            }
            settle(&mut g);
        }
        let now = g.state.rules.objects.get(&CardId(host));
        match row {
            Return::StolenToOwner | Return::OpponentsToYou => {
                let now = now.unwrap();
                let (controller, tapped) = match row {
                    Return::StolenToOwner => (PlayerId(1), true),
                    _ => (PlayerId(0), false),
                };
                assert_eq!(now.zone, Zone::Battlefield, "{row:?}");
                assert_ne!(now.id, before, "{row:?}");
                assert_eq!(now.controller, controller, "{row:?}");
                assert_eq!(now.tapped, tapped, "{row:?}");
            }
            Return::Commander => {
                assert!(matches!(now.unwrap().zone, Zone::Command { .. }), "{row:?}");
            }
            Return::Token | Return::OwnerConcedes => {
                assert!(now.is_none_or(|o| o.zone != Zone::Battlefield), "{row:?}");
            }
        }
        assert_recoverable((&g).into());
    }
}

/// The negative neighbour: the opponent returns Surrakar to hand in
/// response. The trigger reads its last known information: one card.
#[test]
fn a_departed_event_object_is_read_from_last_known_information() {
    let mut g = surrakar_board(true);
    let surrakar = g.obj(0);
    charge_and_connect(&mut g, surrakar);
    drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
    g.play_spell(6).target_obj(surrakar).pay(&[7]).to_priority();
    assert_restorable(&g);
    let cards = library(&g, 0);
    settle(&mut g);
    assert_eq!(g.card_zone(0).unwrap(), Zone::Hand { owner: PlayerId(0) });
    assert_eq!(library(&g, 0), cards - 1);
    assert_recoverable((&g).into());
}

fn surrakar_board(opponent_unsummon: bool) -> Game {
    let mut board = mtg_witness::board_executes(&[SURRAKAR_SPELLBLADE])
        .battlefield(0, "Surrakar Spellblade")
        .hand(0, "Giant Growth")
        .battlefield(0, "Forest")
        .hand(0, "Unsummon")
        .battlefield(0, "Island")
        .battlefield(0, "Grizzly Bears");
    if opponent_unsummon {
        board = board.hand(1, "Unsummon").battlefield(1, "Island");
    }
    board.libraries("Island", 6).game(TraceMode::Detailed)
}

/// Giant Growth on Surrakar adds a charge counter; it then attacks
/// unblocked and its combat damage trigger waits on the stack.
fn charge_and_connect(g: &mut Game, surrakar: ObjectId) {
    g.play_spell(1).target_obj(surrakar).pay(&[2]).to_priority();
    settle(g);
    assert_eq!(counters(g, surrakar), 1.into());
    drive(g, &[surrakar], |g| {
        g.state.rules.turn.step == TurnStep::CombatDamage && triggered(g)
    });
}

/// CR 702.79a, 702.93a, 122.6: persist and undying return the card that
/// died with their counter, and a creature that dies again with that
/// counter stays in the graveyard (CR 603.4, 603.10a). Unholy Indenture:
/// "When enchanted creature dies, return that card to the battlefield
/// under your control with a +1/+1 counter on it." It takes the opponent's
/// Grizzly Bears (CR 400.7e, 110.2a).
#[test]
fn a_dead_creature_returns_with_a_counter() {
    use mtg_contracts::kir::CounterKind;
    for (name, kind, seat) in [
        ("Safehold Elite", CounterKind::MinusOneMinusOne, 0),
        ("Young Wolf", CounterKind::PlusOnePlusOne, 0),
        ("Grizzly Bears", CounterKind::PlusOnePlusOne, 1),
    ] {
        let records = compiled(&[UNHOLY_INDENTURE, SAFEHOLD_ELITE, YOUNG_WOLF], true);
        // Card 0 is the creature, 1-2 are Bolts, 3 is the Aura, 4-8 are lands.
        let mut board = mtg_witness::board_defs(records)
            .step(TurnStep::PrecombatMain)
            .battlefield(seat, name)
            .hand(0, "Lightning Bolt")
            .hand(0, "Lightning Bolt")
            .hand(0, "Unholy Indenture");
        for land in ["Mountain", "Mountain", "Swamp", "Swamp", "Swamp"] {
            board = board.battlefield(0, land);
        }
        let mut g = board.libraries("Island", 6).game(TraceMode::Detailed);
        let first = g.obj(0);
        if seat == 1 {
            g.play_spell(3)
                .target_obj(first)
                .pay(&[6, 7, 8])
                .to_priority();
            settle(&mut g);
        }
        g.play_spell(1).target_obj(first).pay(&[4]).to_priority();
        drive(&mut g, &[], triggered);
        assert_restorable(&g);
        settle(&mut g);
        let second = g.obj(0);
        let returned = g.current(second).unwrap();
        assert_ne!(second, first, "{name}");
        assert_eq!(returned.zone, Zone::Battlefield, "{name}");
        assert_eq!(returned.controller, PlayerId(0), "{name}");
        assert_eq!(returned.counter_count(&kind), Quantity::from(1), "{name}");
        if seat == 0 {
            g.play_spell(2).target_obj(second).pay(&[5]).to_priority();
            settle(&mut g);
            assert_eq!(
                g.card_zone(0).unwrap(),
                Zone::Graveyard { owner: PlayerId(0) },
                "{name}"
            );
        }
        assert_recoverable((&g).into());
    }
}
