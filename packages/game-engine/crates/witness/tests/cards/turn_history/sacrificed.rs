//! CR 701.21a, 603.4, 608.2h: "if you sacrificed a Food this turn" reads the
//! controller's sacrifices this turn against each permanent as it last
//! existed on the battlefield. A sacrifice is the sacrificing player's own
//! action: an opponent's edict counts for you, a destroyed Food never counts,
//! and an exile replacing the graveyard leaves the Food sacrificed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir;

// Seat 0 holds cards 0-9; seat 1 holds 10-12 and, when present, 13.
const ELANOR_CARD: u32 = 0;
const NATURE: u32 = 1;
const FORESTS: [u32; 8] = [2, 3, 4, 5, 6, 7, 8, 9];
const TRIBUTE_CARD: u32 = 10;
const THEIR_FORESTS: [u32; 2] = [11, 12];

fn elanor_board(rest_in_peace: bool) -> Game {
    let mut records = vec![ELANOR, TRIBUTE, NATURALIZE];
    if rest_in_peace {
        records.push(super::super::move_replacements::RIP);
    }
    let mut b = board(&records)
        .permanent_or_hand("Elanor Gardner", 0, 0, true)
        .permanent_or_hand("Naturalize", 0, 0, true);
    for _ in FORESTS {
        b = b.permanent_or_hand("Forest", 0, 0, false);
    }
    b = b
        .permanent_or_hand("Tribute to the Wild", 1, 1, true)
        .permanent_or_hand("Forest", 1, 1, false)
        .permanent_or_hand("Forest", 1, 1, false);
    if rest_in_peace {
        b = b.permanent_or_hand("Rest in Peace", 1, 1, false);
    }
    let mut game = Game::new(b.libraries("Forest", 8).prepare());
    // Elanor enters and creates the Food.
    cast(&mut game, ELANOR_CARD, None, &FORESTS[..4]);
    game
}

fn food(game: &Game) -> ObjectId {
    let [food] = game
        .state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && game.state.rules.tokens.contains_key(&o.id.card)
                && game
                    .copiable_definition(o.id)
                    .is_ok_and(|d| d.name == "Food Token")
        })
        .map(|o| o.id)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    food
}

/// "{2}, {T}, Sacrifice this token: You gain 3 life."
fn eat(game: &mut Game, mana: &[u32]) {
    let food = food(game);
    Driver::action(
        game,
        Action::ActivateAbility {
            object: food,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(game, mana);
    settle(game);
}

/// Elanor's intervening condition, as compiled.
fn elanor_query(game: &Game) -> kir::HistoryQuery {
    let definition = game.definition(CardId(ELANOR_CARD)).unwrap();
    definition
        .triggered
        .iter()
        .find_map(|ability| match ability.condition.intervening_if() {
            Some(kir::Cond::Compare {
                left: kir::Amount::History { query },
                ..
            }) => Some((**query).clone()),
            _ => None,
        })
        .expect("Elanor's end-step condition reads turn history")
}

fn sacrificed(game: &Game, seat: u8) -> bool {
    let query = elanor_query(game);
    game.read_controller_history(&query, PlayerId(seat))
        .unwrap()
        != Quantity::zero()
}

/// Seat 1 casts Tribute to the Wild in seat 0's main phase; seat 0 chooses
/// its Food.
fn tribute(game: &mut Game) {
    pass_until(game, |game, decision| {
        decision.reason == Reason::Priority
            && decision.player == PlayerId(1)
            && game.turn().step == TurnStep::PrecombatMain
    });
    let food = food(game);
    Driver::cast(game, CardId(TRIBUTE_CARD));
    Driver::pay(game, &THEIR_FORESTS);
    for _ in 0..40 {
        let decision = Driver::request(game, 1);
        if decision.reason == Reason::Priority {
            if game.state.rules.stack.is_empty() {
                return;
            }
            let pass = mtg_witness::temporary::pass(&decision);
            game.respond(decision.player, decision.id, pass).unwrap();
        } else {
            assert_eq!(decision.player, PlayerId(0), "{decision:?}");
            let pick = decision
                .pick_one(&Candidate::Object { object: food })
                .unwrap();
            game.respond(decision.player, decision.id, pick).unwrap();
        }
    }
    panic!("Tribute to the Wild did not resolve");
}

/// Resolve Elanor's end-step trigger, declining its optional search. The
/// optional decision is offered only if the condition still holds as the
/// ability resolves (CR 603.4).
fn resolve_elanor(game: &mut Game, holds: bool) {
    let mut offered = false;
    for _ in 0..40 {
        let decision = Driver::request(game, 1);
        match decision.reason {
            Reason::Priority if game.state.rules.stack.is_empty() => {
                assert_eq!(offered, holds);
                return;
            }
            Reason::Priority => {
                let pass = mtg_witness::temporary::pass(&decision);
                game.respond(decision.player, decision.id, pass).unwrap();
            }
            Reason::OptionalEffect => {
                assert_eq!(decision.player, PlayerId(0));
                offered = true;
                let decline = decision
                    .pick_one(&Candidate::Flag {
                        flag: Flag::Decline,
                    })
                    .unwrap();
                game.respond(decision.player, decision.id, decline).unwrap();
            }
            ref reason => panic!("unexpected decision {reason:?}"),
        }
    }
    panic!("Elanor's trigger did not resolve");
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    /// No Food left the battlefield.
    Kept,
    /// The Food's own ability, sacrificed as a cost.
    Ability,
    /// An opponent's Tribute to the Wild makes you sacrifice it.
    Edict,
    /// Naturalize destroys it.
    Destroyed,
    /// Its own ability under Rest in Peace, so it is exiled instead.
    Exiled,
}

#[test]
fn elanor_reads_your_food_sacrifice_as_its_trigger_is_collected_and_resolves() {
    use Route::*;
    for route in [Kept, Ability, Edict, Destroyed, Exiled] {
        let mut game = elanor_board(route == Exiled);
        assert!(!sacrificed(&game, 0));
        match route {
            Kept => {}
            Ability | Exiled => eat(&mut game, &FORESTS[4..6]),
            Edict => tribute(&mut game),
            Destroyed => {
                let target = TargetEntity::Object {
                    object: food(&game),
                };
                cast(&mut game, NATURE, Some(target), &FORESTS[4..6]);
            }
        }
        let expected = matches!(route, Ability | Edict | Exiled);
        if route != Kept {
            let gone = game.state.rules.objects.values().all(|o| {
                !game.state.rules.tokens.contains_key(&o.id.card) || o.zone != Zone::Battlefield
            });
            assert!(gone, "{route:?}");
        }
        assert_eq!(sacrificed(&game, 0), expected, "{route:?}");
        // CR 701.21a: the edict's controller sacrificed nothing.
        assert!(!sacrificed(&game, 1), "{route:?}");
        step(&mut game, 1, TurnStep::End);
        checkpoint(&mut game, ELANOR_CARD, expected);
        resolve_elanor(&mut game, expected);
        assert_recoverable((&game).into());
    }
}

/// CR 500.1: "this turn" at your end step is your turn. A Food sacrificed in
/// an opponent's turn counts there and is gone by your next turn.
#[test]
fn elanor_does_not_carry_an_opponents_turn_sacrifice_into_your_end_step() {
    let mut game = elanor_board(false);
    step(&mut game, 2, TurnStep::PrecombatMain);
    pass_until(&mut game, |game, decision| {
        decision.reason == Reason::Priority
            && decision.player == PlayerId(0)
            && game.turn().step == TurnStep::PrecombatMain
    });
    eat(&mut game, &FORESTS[4..6]);
    assert!(sacrificed(&game, 0));
    step(&mut game, 3, TurnStep::Upkeep);
    assert!(!sacrificed(&game, 0));
    step(&mut game, 4, TurnStep::Upkeep);
    step(&mut game, 5, TurnStep::End);
    assert_eq!(game.active_player(), Some(PlayerId(0)));
    checkpoint(&mut game, ELANOR_CARD, false);
    assert_recoverable((&game).into());
}

/// The game with its turn-history rows edited as saved JSON.
fn forged(game: &Game, edit: impl FnOnce(&mut Vec<serde_json::Value>)) -> Game {
    let mut forged = game.fork();
    let saved = serde_json::to_value(&forged.state.rules.history.records).unwrap();
    let mut rows: Vec<serde_json::Value> = serde_json::from_value(saved).unwrap();
    edit(&mut rows);
    forged.state.rules.history.records =
        serde_json::from_value(serde_json::Value::Array(rows)).unwrap();
    forged
}

/// CR 701.21a, 111.7: the sacrificed Food token has ceased to exist, yet its
/// row restores. A row that names another sacrificer, that changes the
/// appearance its departure kept, or that has no departure is refused.
#[test]
fn a_sacrifice_row_restores_only_beside_its_own_departure() {
    let mut game = elanor_board(false);
    let food = food(&game);
    eat(&mut game, &FORESTS[4..6]);
    assert!(game.current(food).is_err());
    let rows: Vec<_> = game
        .state
        .rules
        .history
        .records
        .iter()
        .enumerate()
        .filter(|(_, row)| matches!(row.fact, HistoryFact::Sacrificed { .. }))
        .map(|(i, _)| i)
        .collect();
    let [row] = rows.try_into().unwrap();
    assert_eq!(game.state.rules.history.records[row].player, PlayerId(0));
    game.validate_state().unwrap();
    assert_restorable(&game);
    forged(&game, |_| {}).validate_state().unwrap();

    let other = serde_json::to_value(PlayerId(1)).unwrap();
    assert!(
        forged(&game, |rows| rows[row]["player"] = other)
            .validate_state()
            .is_err()
    );
    assert!(
        forged(&game, |rows| {
            rows[row]["fact"]["appearance"]["object"] = serde_json::Value::Null;
        })
        .validate_state()
        .is_err()
    );
    assert!(
        forged(&game, |rows| {
            let id = rows[row]["id"].clone();
            rows.retain(|r| r["id"] != id || r["fact"]["fact"] == "sacrificed");
        })
        .validate_state()
        .is_err()
    );
}

/// A build before this record wrote a sacrificed Food as a departure alone,
/// which is also how a destroyed Food reads. Its saves carry that build's
/// identity, and restore refuses them by it rather than read "no sacrifice".
/// The same rows under this build are refused too: replaying the inputs
/// records the sacrifice.
#[test]
fn a_save_from_before_sacrifice_records_is_refused_by_its_build() {
    let mut game = elanor_board(false);
    eat(&mut game, &FORESTS[4..6]);
    let prepared = game.prepared.as_ref().clone();
    let saved = game.snapshot().unwrap();
    let earlier_build = |json: &str| json.replace(mtg_core::build_id(), "an-earlier-build");
    assert!(Game::restore(prepared.clone(), &earlier_build(&saved)).is_err());
    let earlier = forged(&game, |rows| {
        rows.retain(|r| r["fact"]["fact"] != "sacrificed")
    });
    assert!(!sacrificed(&earlier, 0));
    let earlier = earlier.snapshot().unwrap();
    assert!(Game::restore(prepared.clone(), &earlier_build(&earlier)).is_err());
    assert!(Game::restore(prepared.clone(), &earlier).is_err());
    let restored = Game::restore(prepared, &saved).unwrap();
    assert!(sacrificed(&restored, 0));
}
