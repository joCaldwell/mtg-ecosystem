//! current-cut card movement, discard and private library procedures.
//! CR 101.4, 102.2, 400.2, 400.7, 601.2c, 608.2b-d, 701.9, 701.20, 701.23, 701.24b, 806.1, 903.2:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::{check, exec, record, run_cases, setup};

const BURGLAR_RAT: &str = record!("2f807301-37df-4724-871a-08e3512b07b3");
const CALAMITYS_WAKE: &str = record!("a6436330-f35a-4d31-9230-03e0c62f9e7e");
const CAREFUL_STUDY: &str = record!("32e9aa23-fc0a-4b82-82f9-1659c304428c");
const ETERNAL_WITNESS: &str = record!("30b24e8e-3b0e-4d8e-90f3-f66eb7c1858c");
const FLOOD_OF_RECOLLECTION: &str = record!("02393093-e970-40a0-848b-9cd758450cbb");
const GORGING_VULTURE: &str = record!("67330f45-d08c-4fe2-8ae3-8d18939c512a");
const HYMN: &str = record!("992d9a72-d34d-47d7-96fb-37f0efb515ef");
const SMALLPOX: &str = record!("7bd22c98-0782-447f-a5fa-4281585a3eab");
const TREASURED_FIND: &str = record!("e99d6c5c-b029-4cd1-bd7a-6f8ea91eb4a7");

fn next_choice(g: &mut Game) -> Decision<Rules> {
    for _ in 0..24 {
        let d = Driver::request(g, 1);
        if d.reason != Reason::Priority {
            assert_restorable(g);
            return d;
        }
        assert!(
            !g.state.rules.stack.is_empty(),
            "resolution finished before a choice"
        );
        Driver::pass(g);
    }
    panic!("no resolution choice");
}

fn assert_hidden(g: &Game, viewer: u8, zone: Zone) {
    let observed = g.observe_seat(viewer);
    assert!(observed.decision.is_none());
    assert!(!observed.view.objects.iter().any(|row| row.zone == zone));
}

#[test]
fn careful_study_draws_before_the_controller_discards() {
    let you = PlayerId(0);
    let hand = Zone::Hand { owner: you };
    let mut g = setup(
        &[CAREFUL_STUDY],
        "any; profile=r4-card-movement; seed=29; 0H Careful Study; 0B Island; 0L Forest; 0L Swamp; empty",
    );
    exec(&mut g, "cast 0; pay 1");
    let d = next_choice(&mut g);
    assert_eq!((d.player, &d.reason), (you, &Reason::ResolveDiscard));
    assert_eq!(d.objects_offered(), [g.obj(2), g.obj(3)]);
    assert_hidden(&g, 1, hand);
    assert_recoverable((&g).into());
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut g, "pick 0,1; settle");
    check(&g, "zone 2=G0; zone 3=G0");
}

#[test]
fn burglar_rat_keeps_apnap_discard_choices_private_until_the_group_moves() {
    let hand = |seat| Zone::Hand {
        owner: PlayerId(seat),
    };
    let mut first = setup(
        &[BURGLAR_RAT],
        "any; profile=r4-card-movement; seed=29; 0H Burglar Rat; 0B Swamp*2; 1H Forest; 1H Plains; 2H Island; empty",
    );
    exec(&mut first, "cast 0; pay 1,2");
    let choice = next_choice(&mut first);
    assert_eq!(
        (choice.player, &choice.reason),
        (PlayerId(1), &Reason::ResolveDiscard)
    );
    let mut second = first.fork();
    let forest = first.obj(3);
    let plains = second.obj(4);
    Driver::pick_object(&mut first, forest);
    Driver::pick_object(&mut second, plains);
    let left = next_choice(&mut first);
    let right = next_choice(&mut second);
    assert_eq!(
        (left.player, &left.reason),
        (PlayerId(2), &Reason::ResolveDiscard)
    );
    assert_eq!(
        (right.player, &right.reason),
        (PlayerId(2), &Reason::ResolveDiscard)
    );
    for seat in [0, 2, 3] {
        assert_eq!(first.observe_seat(seat), second.observe_seat(seat));
    }
    assert_eq!(first.zone(forest), Some(hand(1)));
    assert_eq!(second.zone(plains), Some(hand(1)));
    assert_hidden(&first, 3, hand(1));
    for game in [&mut first, &mut second] {
        assert_recoverable((&*game).into());
        let island = game.obj(5);
        Driver::pick_object(game, island);
        // Seat 3 has an empty hand. It receives no choice and the other picks
        // still commit simultaneously.
        game.settle_and_recover();
        check(&game, "zone 5=G2");
    }
    check(&first, "zone 3=G1");
    check(&second, "zone 4=G1");
}

/// CR 101.4 and 608.2e–f: complete each round of choices before
/// committing that action across the table and starting the next one.
#[test]
fn smallpox_finishes_each_group_action_before_the_next_one() {
    let mut g = setup(
        &[SMALLPOX],
        "any; profile=r4-card-movement; seed=29; empty; 0H Smallpox; 0B Swamp*2; \
         0H Forest; 0B Grizzly Bears; 0B Island; 1H Forest; 1B Grizzly Bears; 1B Island; \
         2H Forest; 2B Grizzly Bears; 2B Island; 3H Forest; 3B Grizzly Bears; 3B Island",
    );
    exec(&mut g, "cast 0; pay 1,2");

    for action in 0..3 {
        for seat in 0..4 {
            let choice = next_choice(&mut g);
            assert_eq!(choice.player, PlayerId(seat));
            match (action, &choice.reason) {
                (0, Reason::ResolveDiscard) => {}
                (1 | 2, Reason::ForcedSacrifice { previous }) => {
                    assert_eq!(previous.len(), seat as usize);
                }
                _ => panic!("unexpected choice {choice:?} for action {action}"),
            }
            for checked_seat in 0..4 {
                let discard = 3 + checked_seat * 3;
                let creature = discard + 1;
                let discard_zone = if action == 0 { 'H' } else { 'G' };
                let creature_zone = if action < 2 {
                    "B".into()
                } else {
                    format!("G{checked_seat}")
                };
                check(
                    &g,
                    &format!(
                        "zone {discard}={discard_zone}{checked_seat}; zone {creature}={creature_zone}"
                    ),
                );
            }
            assert_recoverable_pending(&g);
            let pick = g.obj(3 + u32::from(seat) * 3 + action);
            Driver::pick_object(&mut g, pick);
        }
    }
    g.settle_and_recover();
    check(&g, "zone 5=G0; zone 8=G1; zone 11=G2; zone 14=G3");
}

#[test]
fn hymn_discards_two_random_distinct_cards_and_replays() {
    let opponent = PlayerId(1);
    let hand = Zone::Hand { owner: opponent };
    let graveyard = Zone::Graveyard { owner: opponent };
    let mut g = setup(
        &[HYMN],
        "any; profile=r4-card-movement; seed=29; 0H Hymn to Tourach; 0B Swamp*2; 1H Forest; 1H Island; 1H Plains; empty",
    );
    exec(&mut g, "cast 0; t p1; pay 1,2");
    let mut duplicate = g.fork();
    duplicate.settle_and_recover();
    g.settle_and_recover();
    let zones: Vec<_> = (3..6).map(|id| g.card_zone(id)).collect();
    assert_eq!(zones.iter().filter(|z| **z == Some(graveyard)).count(), 2);
    assert_eq!(zones.iter().filter(|z| **z == Some(hand)).count(), 1);
    assert_eq!(
        zones,
        (3..6).map(|id| duplicate.card_zone(id)).collect::<Vec<_>>()
    );
}

#[test]
fn gorging_vulture_counts_creatures_actually_milled_from_a_short_library() {
    let graveyard = Zone::Graveyard { owner: PlayerId(0) };
    let mut g = setup(
        &[GORGING_VULTURE],
        "any; profile=r4-card-movement; seed=29; unstarted; 0H Gorging Vulture; 0B Swamp*3; 0L Forest; \
     0L Grizzly Bears; empty",
    );
    let life = g.state.rules.players[0].life.clone();
    g.actual_journal = Some(Box::default());
    exec(&mut g, "play 0 pay=1,2,3 prio; settle");
    assert_eq!(g.card_zone(4), Some(graveyard));
    assert_eq!(g.card_zone(5), Some(graveyard));
    let mut expected = life.clone();
    expected.add(&1.into());
    assert_eq!(g.state.rules.players[0].life, expected);
    let journal = g.actual_journal.take().unwrap();
    let (member, _) = journal
        .actuals
        .iter()
        .find_map(|member| match member.facet(FacetKind::Mill) {
            Some(Facet::Mill {
                player: PlayerId(0),
                count: 2,
            }) => Some((member, ())),
            _ => None,
        })
        .expect("one successful mill action");
    assert_eq!(
        journal
            .actuals
            .iter()
            .filter(|other| { other.group == member.group && other.zone_change().is_some() })
            .count(),
        2
    );
    assert!(journal.actuals.iter().any(|member| {
        matches!(member.facet(FacetKind::Life),
            Some(Facet::Life(change)) if change.player == PlayerId(0)
                && change.previous == life && change.current == expected)
    }));
    assert_recoverable((&g).into());
}

#[test]
fn eternal_witness_announces_one_target_then_offers_the_return() {
    let you = PlayerId(0);
    let graveyard = Zone::Graveyard { owner: you };
    let hand = Zone::Hand { owner: you };
    for flag in [Flag::Decline, Flag::Accept] {
        let mut g = setup(
            &[ETERNAL_WITNESS],
            "any; profile=r4-card-movement; seed=29; 0H Eternal Witness; 0B Forest*3; 0G Grizzly Bears; 1G Island; empty",
        );
        exec(&mut g, "cast 0; pay 1,2,3");
        let targets = next_choice(&mut g);
        let target = g.obj(4);
        assert!(matches!(targets.reason, Reason::Targets { .. }));
        assert_eq!(targets.objects_offered(), [target]);
        Driver::pick_object(&mut g, target);
        let d = next_choice(&mut g);
        assert_eq!((d.player, &d.reason), (you, &Reason::OptionalEffect));
        let answer = d.pick_one(&Candidate::Flag { flag }).unwrap();
        g.reply(&d, answer);
        g.settle_and_recover();
        let current = g.obj(4);
        if flag == Flag::Accept {
            assert_ne!(current, target);
            assert_eq!(g.zone(current), Some(hand));
        } else {
            assert_eq!(current, target);
            assert_eq!(g.zone(current), Some(graveyard));
        }
    }
}

/// CR 608.2n: "Exile [this spell]" as a spell's last instruction puts the
/// resolving spell in exile instead of its owner's graveyard. A spell whose
/// only target became illegal does not resolve, so it goes to the graveyard
/// (CR 608.2b): Calamity's Wake, cast in response, exiles Treasured Find's
/// target.
#[test]
fn a_resolving_spell_exiles_itself_as_its_last_instruction() {
    let cards = &[TREASURED_FIND, CALAMITYS_WAKE, FLOOD_OF_RECOLLECTION];
    let board = "any; profile=r4-card-movement; seed=29; empty; 0H Treasured Find; 0B Swamp; 0B Forest; \
                 0H Calamity's Wake; 0B Plains*2; 0H Flood of Recollection; 0B Island*2; 0G Lightning Bolt; 1G Grizzly Bears";
    run_cases(&[
        (
            "Treasured Find",
            cards,
            board,
            "play 0 t=9 pay=1,2 check",
            "zone 0=E; zone 9=H0",
        ),
        (
            "Flood of Recollection",
            cards,
            board,
            "play 6 t=9 pay=7,8 check",
            "zone 6=E; zone 9=H0",
        ),
        (
            "Calamity's Wake",
            cards,
            board,
            "play 3 pay=4,5 check",
            "zone 3=E; zone 9=E; zone 10=E",
        ),
        (
            "target exiled in response",
            cards,
            board,
            "play 0 t=9 pay=1,2 prio; play 3 pay=4,5 check",
            "zone 3=E; zone 9=E; zone 0=G0",
        ),
    ]);
}

/// CR 401.4, 701.20e: Ponder's owner orders the three cards it looked at
/// back on top, unseen by the other seat; declining the shuffle draws the
/// card put first.
#[test]
fn ponder_orders_its_top_cards_before_the_optional_shuffle() {
    let ponder = record!("02090581-61aa-4348-ad57-451be8ee91c2");
    let mut g = setup(
        &[ponder],
        "any; profile=r4-card-movement; seed=29; unstarted; 0H Ponder; 0B Island; 0L Plains; 0L Forest; \
     0L Swamp; 0L Island; 1L Forest; empty",
    );
    exec(&mut g, "cast 0; pay 1");
    let decision = next_choice(&mut g);
    assert_eq!(decision.reason, Reason::OrderLibraryTop);
    assert_hidden(&g, 1, Zone::Library { owner: PlayerId(0) });
    assert_recoverable((&g).into());
    exec(&mut g, "order 2,0,1");
    assert_eq!(next_choice(&mut g).reason, Reason::OptionalEffect);
    exec(&mut g, "opt n; settle");
    check(&g, "zone 4=H0");
}
