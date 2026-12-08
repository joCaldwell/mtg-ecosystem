//! Track 3A wave W5 control: archived "you may", "unless [player] pays" and
//! "you may pay ... If you do" triggered abilities resolving in private
//! configurations, driven only by accepted decisions, with state validation
//! and an exact snapshot round trip at every choice.
//! Pinned CR 118.12, 118.12a, 603.3, 608.2c-d:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const LIFE: i64 = 20;

/// Cards are numbered in order: `(name, controller, in hand)`.
fn prepared(cards: &[(&str, u8, bool)]) -> Prepared {
    let mut board = Board::new(
        FixtureCatalog::Witness.get().clone(),
        "w5-control-private-witness",
    )
    .step(TurnStep::PrecombatMain);
    for seat in 0..2 {
        board = board.life(PlayerId(seat), LIFE.into());
    }
    for (name, seat, hand) in cards {
        board = board.permanent_or_hand(name, *seat, *seat, *hand);
    }
    board.libraries("Forest", 4).prepare()
}

/// State validation and an exact snapshot round trip at a boundary.
fn checked(g: &Game) {
    assert_restorable(g);
}

fn hand(g: &Game, seat: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone
                == (Zone::Hand {
                    owner: PlayerId(seat),
                })
        })
        .count()
}

fn life(g: &Game, seat: u8) -> Quantity {
    g.state.rules.players[usize::from(seat)].life.clone()
}

/// Pass priority until the next decision that is not priority.
fn next_choice(g: &mut Game) -> Decision<Rules> {
    for _ in 0..16 {
        let d = Driver::request(g, u64::MAX);
        if d.reason != Reason::Priority {
            return d;
        }
        let pass = d
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        g.respond(d.player, d.id, pass).unwrap();
    }
    panic!("no choice within 16 priority passes")
}

/// The pending decision is `player`'s optional effect; answer it.
fn choose(g: &mut Game, player: u8, accept: bool) {
    let d = next_choice(g);
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(player), &Reason::OptionalEffect),
        "{d:?}"
    );
    checked(g);
    let flag = if accept { Flag::Accept } else { Flag::Decline };
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Flag { flag }).unwrap(),
    )
    .unwrap();
}

/// Seat 0 casts Grizzly Bears (card 0) with its two Forests (cards 1-2).
fn cast_bears(g: &mut Game) {
    Driver::cast(g, CardId(0));
    Driver::pay(g, &[1, 2]);
}

/// Resolve the stack to an empty main phase, passing every priority.
fn settle(g: &mut Game) {
    while !g.state.rules.stack.is_empty() {
        let d = Driver::request(g, u64::MAX);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        let pass = d
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        g.respond(d.player, d.id, pass).unwrap();
    }
    checked(g);
}

/// Rhystic Study: "Whenever an opponent casts a spell, you may draw a card
/// unless that player pays {1}." The caster decides the payment first; only
/// unpaid does the controller choose to draw (CR 118.12a, 608.2d).
#[test]
fn rhystic_study_offers_the_caster_payment_then_the_controller_draw() {
    for (pay, draw) in [(false, true), (false, false), (true, false)] {
        let mut g = Game::new(prepared(&[
            ("Grizzly Bears", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Rhystic Study", 1, false),
            ("Forest", 0, false),
        ]));
        cast_bears(&mut g);
        let before = hand(&g, 1);
        let offer = next_choice(&mut g);
        assert_eq!(
            (offer.player, offer.reason),
            (PlayerId(0), Reason::OptionalEffect)
        );
        assert_recoverable((&g).into());
        choose(&mut g, 0, pay);
        if pay {
            Driver::pay(&mut g, &[4]);
        } else {
            choose(&mut g, 1, draw);
        }
        settle(&mut g);
        assert_eq!(hand(&g, 1), before + usize::from(draw));
        assert_recoverable((&g).into());
    }
}

/// Soul's Attendant: "Whenever another creature enters, you may gain 1 life."
#[test]
fn souls_attendant_gains_life_only_when_accepted() {
    for accept in [true, false] {
        let mut g = Game::new(prepared(&[
            ("Grizzly Bears", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Soul's Attendant", 1, false),
        ]));
        cast_bears(&mut g);
        choose(&mut g, 1, accept);
        settle(&mut g);
        assert_eq!(life(&g, 1), Quantity::from(LIFE + i64::from(accept)));
    }
}

/// Wooden Sphere: "Whenever a player casts a green spell, you may pay {1}.
/// If you do, you gain 1 life." Declining pays nothing and gains nothing
/// (CR 118.12, 608.2c).
#[test]
fn wooden_sphere_gains_life_only_after_its_controller_pays() {
    let mut g = Game::new(prepared(&[
        ("Grizzly Bears", 0, true),
        ("Forest", 0, false),
        ("Forest", 0, false),
        ("Wooden Sphere", 1, false),
        ("Forest", 1, false),
    ]));
    cast_bears(&mut g);
    choose(&mut g, 1, false);
    settle(&mut g);
    assert_eq!(life(&g, 1), Quantity::from(LIFE));
    assert!(!g.current(Driver::object(&g, 4)).unwrap().tapped);
}

#[test]
fn thirst_for_knowledge_offers_artifact_or_two_unrestricted_discards() {
    for pay in [true, false] {
        let mut g = Game::new(prepared(&[
            ("Thirst for Knowledge", 0, true),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Darksteel Relic", 0, true),
        ]));
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        let offer = next_choice(&mut g);
        assert_eq!(
            (offer.player, &offer.reason),
            (PlayerId(0), &Reason::OptionalEffect)
        );
        assert_recoverable((&g).into());
        let choice = if pay {
            Candidate::Object {
                object: Driver::object(&g, 4),
            }
        } else {
            Candidate::Flag {
                flag: Flag::Decline,
            }
        };
        g.respond(offer.player, offer.id, offer.pick_one(&choice).unwrap())
            .unwrap();
        if !pay {
            let discard = next_choice(&mut g);
            checked(&g);
            let picks = discard
                .candidates
                .iter()
                .filter_map(|candidate| {
                    if let Candidate::Object { object } = candidate
                        && object.card != CardId(4)
                    {
                        return discard.index(candidate);
                    }
                    None
                })
                .take(2)
                .collect();
            g.respond(
                discard.player,
                discard.id,
                Answer::Pick { picks: vec![picks] },
            )
            .unwrap();
        }
        settle(&mut g);
        assert_eq!(hand(&g, 0), if pay { 3 } else { 2 });
        assert_recoverable((&g).into());
    }
}

#[test]
fn dega_sanctuary_replaces_the_original_life_gain() {
    // CR 608.2c, 614.15: the outer if requires one controlled color. The
    // replacement requires both controlled colors and applies once.
    for (black, red, gain) in [(false, false, 0), (true, false, 2), (true, true, 4)] {
        let mut board = Board::new(
            FixtureCatalog::Witness.get().clone(),
            "dega-sanctuary-upkeep",
        )
        .life(PlayerId(0), LIFE.into())
        .step(TurnStep::Untap)
        .permanent_or_hand("Dega Sanctuary", 0, 0, false)
        .permanent_or_hand("Kamahl, Pit Fighter", 1, 1, false);
        if black {
            board = board.permanent_or_hand("Royal Assassin", 0, 0, false);
        }
        if red {
            board = board.permanent_or_hand("Kamahl, Pit Fighter", 0, 0, false);
        }
        let mut g = Game::new(board.libraries("Forest", 4).prepare());
        for _ in 0..=g.live_players().len() {
            let decision = Driver::request(&mut g, u64::MAX);
            assert_eq!(decision.reason, Reason::Priority);
            if g.state.rules.turn.step == TurnStep::Upkeep {
                break;
            }
            assert_eq!(g.state.rules.turn.step, TurnStep::Untap);
            Driver::pass(&mut g);
        }
        assert_eq!(g.state.rules.turn.step, TurnStep::Upkeep);
        assert_eq!(g.state.rules.stack.len(), usize::from(black));
        assert_recoverable((&g).into());
        settle(&mut g);
        assert_eq!(life(&g, 0), (LIFE + gain).into());
        assert_recoverable((&g).into());
    }
}
