//! CAP-9: monarch reads (CR 725) at the static, intervening-if and
//! resolution sites. Thorn of the Black Rose ("When this creature enters,
//! you become the monarch") or an opponent's Grizzly Bears (CR 725.2)
//! moves the designation; a concession hands it on (CR 725.4).
//! Pinned CR 603.4, 611.3a, 725.2, 725.3, 725.4, 800.4a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::vocabulary::until_reason;
use super::*;

const THORN: &str = record!("a7894a81-8c0a-4015-8bc1-2698cf5306d1");
const THRONE_WARDEN: &str = record!("b50c1dd3-0495-427f-b5a9-9ac44a4554d1");
const QUEEN_MARCHESA: &str = record!("d7ac4be1-dcca-49b6-8ddb-d1b0e6cf2dcf");
const DAWNGLADE_REGENT: &str = record!("bb1c6266-5e25-4a5b-b15a-faeda3ce04dc");
const COURT_OF_EMBERETH: &str = record!("87a82441-9dfb-49bd-8b9e-eaab2c552843");
const KNIGHTS_OF_THE_BLACK_ROSE: &str = record!("9dbfa01b-ce7e-4dd1-9257-0c89b831f477");

fn hexproof(g: &Game, object: ObjectId) -> bool {
    g.current_keywords(object)
        .contains(&KeywordAbility::Hexproof)
}

fn counters(g: &Game, object: ObjectId) -> Quantity {
    g.current(object).unwrap().plus_one_counters.clone()
}

/// Permanents `seat` controls.
fn permanents(g: &Game, seat: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && o.controller == PlayerId(seat))
        .count()
}

/// `seat` has priority in its own `step`.
fn at(seat: u8, step: TurnStep) -> impl Fn(&Game) -> bool {
    move |g| {
        g.state.rules.active == Some(PlayerId(seat))
            && g.state.rules.turn.step == step
            && matches!(g.state.rules.frame, Frame::Priority)
    }
}

/// Dawnglade Regent ("As long as you're the monarch, permanents you control
/// have hexproof") and Throne Warden ("At the beginning of your end step, if
/// you're the monarch, put a +1/+1 counter on this creature") read whoever
/// holds the designation now: neither with no monarch, both once seat 0 is,
/// and neither after an opponent's creature takes it in combat.
#[test]
fn regent_and_warden_follow_the_monarch_through_combat() {
    let mut setup = board_with(
        compiled(&[DAWNGLADE_REGENT, THRONE_WARDEN, THORN], false),
        TurnStep::PostcombatMain,
    )
    .permanent_or_hand("Dawnglade Regent", 0, 0, false)
    .permanent_or_hand("Throne Warden", 0, 0, false)
    .permanent_or_hand("Thorn of the Black Rose", 0, 0, true)
    .permanent_or_hand("Grizzly Bears", 1, 1, false);
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Swamp", 0, 0, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let (regent, warden, bears) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 3),
    );
    assert_eq!(g.state.rules.monarch, None);
    assert!(!hexproof(&g, regent));
    drive(&mut g, &[], at(0, TurnStep::PrecombatMain));
    assert_eq!(intervening(&g, warden), [(true, false)]);
    assert_eq!(counters(&g, warden), Quantity::from(0));

    Driver::cast(&mut g, CardId(2));
    Driver::pay(&mut g, &[4, 5, 6, 7]);
    settle(&mut g);
    assert_eq!(g.state.rules.monarch, Some(PlayerId(0)));
    assert!(hexproof(&g, regent) && hexproof(&g, warden));
    assert!(!hexproof(&g, bears));

    drive(&mut g, &[], at(1, TurnStep::BeginningCombat));
    assert_eq!(counters(&g, warden), Quantity::from(1));
    let attack = until_reason(&mut g, Reason::Attackers);
    g.respond(
        attack.player,
        attack.id,
        attack.attack(vec![(bears, PlayerId(0))]),
    )
    .unwrap();
    drive(&mut g, &[], |g| g.state.rules.monarch == Some(PlayerId(1)));
    settle(&mut g);
    assert!(!hexproof(&g, regent) && !hexproof(&g, warden));
    assert_recoverable((&g).into());

    drive(&mut g, &[], |g| intervening(g, warden).len() == 4);
    settle(&mut g);
    assert_eq!(
        intervening(&g, warden),
        [(true, false), (true, true), (false, true), (true, false)]
    );
    assert_eq!(counters(&g, warden), Quantity::from(1));
    assert_recoverable((&g).into());
}

/// Queen Marchesa: "At the beginning of your upkeep, if an opponent is the
/// monarch, create a 1/1 black Assassin creature token with deathtouch and
/// haste." No monarch: no trigger. An opponent monarch: it triggers; and
/// when that opponent concedes with it on the stack, the active player
/// becomes the monarch (CR 725.4) and the CR 603.4 recheck fails.
#[test]
fn marchesa_reads_an_opponent_monarch_and_rechecks_after_a_concession() {
    for concede in [false, true] {
        let mut setup = board_with(compiled(&[QUEEN_MARCHESA, THORN], false), TurnStep::Untap)
            .permanent_or_hand("Queen Marchesa", 0, 0, false)
            .permanent_or_hand("Thorn of the Black Rose", 1, 1, true);
        for _ in 0..4 {
            setup = setup.permanent_or_hand("Swamp", 1, 1, false);
        }
        let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let marchesa = Driver::object(&g, 0);
        drive(&mut g, &[], at(1, TurnStep::PrecombatMain));
        assert_eq!(intervening(&g, marchesa), [(true, false)]);
        Driver::cast(&mut g, CardId(1));
        Driver::pay(&mut g, &[2, 3, 4, 5]);
        settle(&mut g);
        assert_eq!(g.state.rules.monarch, Some(PlayerId(1)));

        drive(&mut g, &[], |g| {
            g.state.rules.active == Some(PlayerId(0)) && triggered(g)
        });
        assert_eq!(intervening(&g, marchesa), [(true, false), (true, true)]);
        let before = permanents(&g, 0);
        checked(&g);
        if concede {
            g.concede(PlayerId(1)).unwrap();
        }
        settle(&mut g);
        let (monarch, created) = if concede { (0, 0) } else { (1, 1) };
        assert_eq!(g.state.rules.monarch, Some(PlayerId(monarch)));
        assert_eq!(permanents(&g, 0), before + created);
        assert_eq!(
            intervening(&g, marchesa),
            [(true, false), (true, true), (false, !concede)]
        );
        assert_recoverable((&g).into());
    }
}

/// CR 725.4: when the active monarch leaves the game, the next player in
/// turn order becomes the monarch, and that player's Throne Warden reads it.
#[test]
fn the_next_player_takes_the_designation_when_the_active_monarch_leaves() {
    let mut setup = board_with(
        compiled(&[THRONE_WARDEN, THORN], false),
        TurnStep::PostcombatMain,
    )
    .permanent_or_hand("Thorn of the Black Rose", 0, 0, true);
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Swamp", 0, 0, false);
    }
    setup = setup.permanent_or_hand("Throne Warden", 1, 1, false);
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let warden = Driver::object(&g, 5);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    settle(&mut g);
    assert_eq!(g.state.rules.monarch, Some(PlayerId(0)));
    g.concede(PlayerId(0)).unwrap();
    drive(&mut g, &[], |g| g.state.rules.monarch != Some(PlayerId(0)));
    assert_eq!(g.state.rules.monarch, Some(PlayerId(1)));
    checked(&g);
    drive(&mut g, &[], |g| intervening(g, warden).len() == 2);
    settle(&mut g);
    assert_eq!(intervening(&g, warden), [(true, true), (false, true)]);
    assert_eq!(counters(&g, warden), Quantity::from(1));
    assert_recoverable((&g).into());
}

/// CR 725.4: when an opponent monarch concedes on seat 0's turn, the active
/// player becomes the monarch with no combat and no resolving effect, and
/// Dawnglade Regent's static read follows the new holder.
#[test]
fn regent_reads_the_monarch_a_concession_hands_to_the_active_player() {
    let mut setup = board_with(compiled(&[DAWNGLADE_REGENT, THORN], false), TurnStep::Untap)
        .permanent_or_hand("Dawnglade Regent", 0, 0, false)
        .permanent_or_hand("Thorn of the Black Rose", 1, 1, true);
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Swamp", 1, 1, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let regent = Driver::object(&g, 0);
    drive(&mut g, &[], at(1, TurnStep::PrecombatMain));
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3, 4, 5]);
    settle(&mut g);
    assert_eq!(g.state.rules.monarch, Some(PlayerId(1)));

    drive(&mut g, &[], at(0, TurnStep::PrecombatMain));
    assert!(!hexproof(&g, regent));
    g.concede(PlayerId(1)).unwrap();
    drive(&mut g, &[], |g| g.state.rules.monarch != Some(PlayerId(1)));
    settle(&mut g);
    assert_eq!(g.state.rules.monarch, Some(PlayerId(0)));
    assert!(hexproof(&g, regent));
    assert_recoverable((&g).into());
}

/// `condition` wrapped in `Not` wherever it appears in `definition`'s
/// triggered abilities: a private negated read of the same card.
fn negated(mut definition: Definition, condition: &kir::Cond) -> Definition {
    let find = serde_json::to_value(condition).unwrap();
    let not = serde_json::to_value(kir::Cond::Not {
        condition: Box::new(condition.clone()),
    })
    .unwrap();
    fn wrap(
        value: &mut serde_json::Value,
        find: &serde_json::Value,
        not: &serde_json::Value,
    ) -> usize {
        if value == find {
            *value = not.clone();
            return 1;
        }
        match value {
            serde_json::Value::Array(items) => items.iter_mut().map(|v| wrap(v, find, not)).sum(),
            serde_json::Value::Object(fields) => {
                fields.values_mut().map(|v| wrap(v, find, not)).sum()
            }
            _ => 0,
        }
    }
    let mut triggered = serde_json::to_value(&definition.triggered).unwrap();
    assert_eq!(wrap(&mut triggered, &find, &not), 1);
    definition.triggered = serde_json::from_value(triggered).unwrap();
    definition.capabilities = definition.requirements();
    definition.validate().unwrap();
    definition
}

/// Court of Embereth: "At the beginning of your upkeep, create a 3/1 red
/// Knight creature token. Then if you're the monarch, this enchantment deals
/// X damage to each opponent, where X is the number of creatures you
/// control", beside Throne Warden. Seat 0 becomes the monarch first when
/// `monarch`; returns the game after the Court resolves at seat 0's next
/// upkeep, with each opponent's (seats 1-3) life before it.
fn court_turn(court: Definition, warden: Definition, monarch: bool) -> (Game, [Quantity; 3]) {
    let thorn = compiled(&[THORN], false).remove(0);
    let mut setup = board_with(vec![court, warden, thorn], TurnStep::PostcombatMain)
        .permanent_or_hand("Court of Embereth", 0, 0, false)
        .permanent_or_hand("Throne Warden", 0, 0, false)
        .permanent_or_hand("Thorn of the Black Rose", 0, 0, true);
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Swamp", 0, 0, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let start = [1, 2, 3].map(|seat| life(&g, seat));
    if monarch {
        Driver::cast(&mut g, CardId(2));
        Driver::pay(&mut g, &[3, 4, 5, 6]);
        settle(&mut g);
        assert_eq!(g.state.rules.monarch, Some(PlayerId(0)));
    }
    let court = Driver::object(&g, 0);
    drive(&mut g, &[], |g| {
        g.state.rules.active == Some(PlayerId(0))
            && g.top().is_ok_and(|entry| entry.source == Some(court))
    });
    settle(&mut g);
    assert_recoverable((&g).into());
    (g, start)
}

/// The Court's resolution read and the Warden's intervening "if", as printed
/// and negated: the Knight always arrives, and the damage (one per creature)
/// and the counter follow the read. The Thorn is a creature when cast.
#[test]
fn court_of_embereth_reads_the_monarch_on_resolution() {
    let [court, warden] =
        <[Definition; 2]>::try_from(compiled(&[COURT_OF_EMBERETH, THRONE_WARDEN], false)).unwrap();
    let you = warden.triggered[0]
        .condition
        .intervening_if()
        .cloned()
        .unwrap();
    assert!(matches!(
        &you,
        kir::Cond::Designated { designation: kir::PlayerDesignation::Monarch, players }
            if players.is_you()
    ));
    let court_reads = |court: &Definition| {
        let mut found = 0;
        for program in court.triggered.iter().flat_map(TriggeredAbility::programs) {
            found += serde_json::to_string(program)
                .unwrap()
                .matches(
                    &serde_json::to_string(&kir::Cond::Designated {
                        designation: kir::PlayerDesignation::Monarch,
                        players: PlayerExpr::you(Context::Triggered),
                    })
                    .unwrap(),
                )
                .count();
        }
        found
    };
    assert_eq!(court_reads(&court), 1);
    let negated_court = negated(court.clone(), &you);
    let negated_warden = negated(warden.clone(), &you);
    for (printed, monarch) in [(true, false), (true, true), (false, false), (false, true)] {
        let (court, warden) = if printed {
            (court.clone(), warden.clone())
        } else {
            (negated_court.clone(), negated_warden.clone())
        };
        let (g, start) = court_turn(court, warden, monarch);
        let read = printed == monarch;
        // Warden, the Knight and, when cast, the Thorn.
        let creatures = 2 + i64::from(monarch);
        let damage = if read { creatures } else { 0 };
        // "Each opponent": every other seat takes it.
        for (seat, before) in [1, 2, 3].into_iter().zip(&start) {
            assert_eq!(
                life(&g, seat),
                plus(before, -damage),
                "{printed} {monarch} {seat}"
            );
        }
        assert_eq!(
            counters(&g, Driver::object(&g, 1)),
            Quantity::from(i64::from(read))
        );
        assert_eq!(permanents(&g, 0), 7 + usize::from(monarch));
    }
}

/// Knights of the Black Rose reads a past holder ("if that player was the
/// monarch"), which the printed grammar does not parse, so the card never
/// reaches lowering. Whoever adds that grammar adds a lowering rejection or
/// a real history read in the same change.
#[test]
fn knights_of_the_black_rose_stops_at_its_grammar() {
    let result = mtg_witness::compile_pinned(KNIGHTS_OF_THE_BLACK_ROSE);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { path, reason }
            if path == "status" && reason == "complete-card parsing is required"),
        "{result:?}"
    );
}
