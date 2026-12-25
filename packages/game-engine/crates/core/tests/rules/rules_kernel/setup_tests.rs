use super::*;
use crate::support::pick_flag;

fn prepared() -> Prepared {
    let cfg = MatchConfig::for_profile("commander-foundations-v1", [0; 32], p(2)).unwrap();
    Prepared::admit_pod(FixtureCatalog::Match.get().clone(), cfg).unwrap()
}

/// CR 103.5, 103.5c, 103.8a, 103.8c, 800.6: what a game's size changes about its opening. Three who
/// began stay a multiplayer game when one leaves during the mulligans.
#[test]
fn two_players_pay_for_the_first_mulligan_and_skip_the_first_draw() {
    for (players, bottom, hand) in [(2, 1, 6), (3, 0, 8)] {
        let mut cfg = MatchConfig::for_profile("commander-foundations-v1", [0; 32], p(1)).unwrap();
        cfg.decks = Seats::from_vec(cfg.decks[..players].to_vec()).unwrap();
        let prepared = Prepared::admit_pod(FixtureCatalog::Match.get().clone(), cfg).unwrap();
        let mut g = Game::new(prepared);
        let offered = Reason::OpeningHand {
            mulligans_taken: 0,
            bottom_if_mulligan: bottom,
        };
        assert_eq!(g.req().reason, offered);
        pick_flag(&mut g, Flag::Mulligan);
        if players == 3 {
            g.concede(p(2)).unwrap();
        }
        pick_flag(&mut g, Flag::Keep);
        if bottom > 0 {
            let r = g.req();
            assert_eq!((r.player, r.required_count()), (p(1), 1));
            let first = r.objects_offered()[0];
            g.reply(&r, r.order_objects(vec![first]));
        }
        pick_flag(&mut g, Flag::Keep);
        let main = |g: &mut Game, seat| {
            g.pass_until(|g, _| {
                g.state.rules.active == Some(p(seat))
                    && g.state.rules.turn.step == TurnStep::PrecombatMain
            });
            g.hand_cards(seat).len()
        };
        assert_eq!(main(&mut g, 1), hand, "{players} players");
        assert_eq!(main(&mut g, 0), 8, "{players} players");
        g.checked_recoverable();
    }
}

#[test]
fn chacha_substreams_restart_at_zero_and_reject_legacy_or_overflow() {
    let mut rng = MatchRandom::new([0; 32], Seating::of(4).unwrap());
    let s = 1 << 56;
    assert!(rng.word(0).is_err());
    let first = rng.word(s).unwrap();
    assert_eq!(first, 0x7bba9cde);
    let mut copy: MatchRandom = strict_read(&canonical(&rng).unwrap()).unwrap();
    assert_eq!(rng.word(s).unwrap(), copy.word(s).unwrap());
    assert_eq!(rng.word(s | (3 << 48) | 17).unwrap(), 0xc30a88a5);
    assert_eq!(rng.word(2 << 56).unwrap(), 0x374dc6c2);
    assert!(rng.word((3 << 56) | (1 << 48)).is_err() && rng.word(s).unwrap() == first);
    rng.open = Some(OpenStream {
        stream: s,
        word: u32::MAX,
    });
    let before = rng.clone();
    assert!(rng.word(s).is_err() && rng == before);
    assert!(sample_shuffle_word(u32::MAX, 3).is_none());
    assert_eq!(sample_shuffle_word(u32::MAX - 1, 3), Some(2));
    assert_eq!(sample_shuffle_word(u32::MAX, 2), Some(1));
}

#[test]
fn full_mulligan_puts_ordered_bottoms_under_the_library_and_ends_setup() {
    let mut g = Game::new(prepared());
    g.req();
    let old_libs = g.state.rules.libraries.clone();
    let old_rng = g.state.rules.match_state.as_ref().unwrap().random.clone();
    let orig_hand = g.hand_cards(2);
    pick_flag(&mut g, Flag::Mulligan);
    let next = g.req();
    assert_eq!(g.state.rules.libraries, old_libs);
    assert_eq!(g.state.rules.match_state.as_ref().unwrap().random, old_rng);
    assert!(g.hand_cards(2) == orig_hand && next.player == p(3));
    (0..3).for_each(|_| pick_flag(&mut g, Flag::Mulligan));
    let m1 = matches!(
        g.req().reason,
        Reason::OpeningHand {
            mulligans_taken: 1,
            bottom_if_mulligan: 1,
            ..
        }
    );
    assert!(m1);
    (0..4).for_each(|_| pick_flag(&mut g, Flag::Mulligan));
    for taken in 2..=8 {
        for _ in 0..4 {
            let r = g.req();
            assert!(r.reason == Reason::BottomOpening && r.required_count() == taken - 1);
            let mut objs = r.objects_offered();
            objs.reverse();
            objs.truncate(taken - 1);
            let seat = r.player;
            g.reply(&r, r.order_objects(objs.clone()));
            let _ = g.advance(Budget::new(1));
            let lib = &g.state.rules.libraries[&seat];
            let cards: Vec<_> = objs.iter().map(|o| o.card).collect();
            assert_eq!(&lib[lib.len() - objs.len()..], cards.as_slice());
            assert_eq!(g.hand_cards(seat.0).len(), 8 - taken);
        }
        if taken < 8 {
            for _ in 0..4 {
                assert!(matches!(g.req().reason, Reason::OpeningHand { .. }));
                pick_flag(&mut g, Flag::Mulligan);
            }
        }
    }
    g.pass_until(|_, d| d.reason == Reason::Priority);
    assert!(g.state.rules.match_state.as_ref().unwrap().setup.is_none());
    assert!(
        (0..4).all(|s| g.hand_cards(s).is_empty() && g.state.rules.libraries[&p(s)].len() == 99)
    );
}

#[test]
fn setup_atomic_events_reject_wrong_phase_and_rehashed_rng_queue_order_forgeries() {
    let prep = prepared();
    let mut g = Game::new(prep.clone());
    let action = SetupAction::ShuffleWord {
        player: p(0),
        index: 98,
    };
    assert_commit_err(&mut g, |g| {
        g.commit(ProposedEvent::Setup { action }, BatchCause::Setup)
    });
    let _ = g.advance(Budget::new(3));
    let json = g.snapshot().unwrap();
    for forged in [(1u64 << 56) | (2 << 48) | 1, (2u64 << 56) | (2 << 48)] {
        let mut raw: serde_json::Value = serde_json::from_str(&json).unwrap();
        raw["state"]["match_state"]["random"]["open"]["stream"] = forged.into();
        raw["state_sha256"] = digest(&raw["state"]).unwrap().into();
        let err = Game::read_snapshot(prep.clone(), &canonical(&raw).unwrap()).err();
        assert_eq!(err.as_deref(), Some("snapshot random identity"));
    }
    let muts: [fn(&mut serde_json::Value); 4] = [
        |r| r["state"]["match_state"]["random"]["open"]["word"] = 4.into(),
        |r| r["state"]["match_state"]["setup"]["phase"]["index"] = 94.into(),
        |r| {
            r["state"]["match_state"]["setup"]["phase"]["players"] = serde_json::json!([3, 2, 0, 1])
        },
        |r| r["state"]["match_state"]["setup"]["players"][0]["mulligans_taken"] = 1.into(),
    ];
    reject_forged_json(&g, &muts);
}

#[test]
fn the_round_goes_up_as_the_turn_passes_the_first_players_empty_place() {
    let mut g = Game::new(prepared());
    for (number, round) in (1..).zip([1, 1, 1, 1, 2, 2, 2, 3]) {
        g.pass_until(|g, d| d.reason == Reason::Priority && g.turn().number == number);
        let rounds = [0, 1, 2, 3].map(|seat| g.observe_seat(seat).view.turn.round);
        assert_eq!(rounds, [round; 4], "turn {number}");
        match number {
            2 => g.concede(p(2)).unwrap(),
            4 => g.checked_recoverable(),
            _ => {}
        }
    }
}
