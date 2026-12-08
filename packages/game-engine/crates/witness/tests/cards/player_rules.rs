//! CR 101.2: static rules that forbid players an action. Gaining life,
//! losing or paying life (CR 119.7, 119.8) and losing or winning the game
//! (CR 104.2, 104.3).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{PlayerAction, Tiers, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::equipped::cast;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// The rule sources and the effects they stop, each executable.
const RULES: [&str; 7] = [
    record!("bcd2f70c-36c2-44b2-9d4b-1000e9bb62b6"), // Platinum Emperion
    record!("1cfc7b12-a595-492d-81ee-bd100ba7de6a"), // Erebos, God of the Dead
    record!("3e5ca524-8dd1-4f7f-a467-5210d768b8a1"), // Rampaging Ferocidon
    record!("b148578c-c0bf-4785-b97c-4b6f83028008"), // Platinum Angel
    record!("7282f643-191b-41be-9f6f-82360c915d6d"), // Abyssal Persecutor
    record!("5ae3cbb9-9f0c-4077-ae7c-fba660d7fb4b"), // Felidar Sovereign
    record!("b919cca5-88c0-4104-b54e-49644fbf78a5"), // Door to Nothingness
];

/// Neighbours outside the witness catalog.
const OTHERS: [&str; 1] = [
    record!("b1544f21-7e98-461b-aed5-e748b0168c52"), // Swords to Plowshares
];

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for (raw, rule) in RULES
        .iter()
        .map(|raw| (raw, true))
        .chain(OTHERS.iter().map(|raw| (raw, false)))
    {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("player-rule witness did not lower: {result:?}")
        };
        definition.validate().unwrap();
        if rule {
            assert_eq!(
                definition_tiers(&definition).unwrap(),
                Tiers::EXECUTES,
                "{}",
                definition.name
            );
        }
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    // A test-only "{T}: this deals 1 damage to any target" on the lifelinker.
    let nighthawk = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Vampire Nighthawk")
        .unwrap();
    Driver::add_damage_activation(nighthawk, 1.into());
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

/// Seat 0's main phase in a four-seat witness game, so one loss doesn't
/// end it.
/// Each entry is (name, controller, in hand); object ids follow the order.
fn board(cards: &[(&str, u8, bool)]) -> Board {
    let mut board = Board::new(catalog(), "player-rules").step(TurnStep::PrecombatMain);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    board
}

fn game(board: Board) -> Game {
    let mut g = Game::with_trace(board.empty_libraries().prepare(), TraceMode::Detailed);
    Driver::request(&mut g, u64::MAX);
    checked(&g);
    g
}

/// Every step leaves a restorable, recoverable state.
fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable_pending(g);
}

/// Cast object `id` from seat 0's hand with lands, resolve it, and reach
/// the next priority, after state-based actions.
fn resolve(g: &mut Game, id: u32, targets: Vec<TargetEntity>) {
    cast(g, u64::MAX, id, targets);
    checked(g);
}

fn player(player: PlayerId) -> TargetEntity {
    TargetEntity::Player { player }
}

fn object(g: &Game, id: u32) -> TargetEntity {
    TargetEntity::Object {
        object: Driver::object(g, id),
    }
}

fn life(g: &Game, seat: PlayerId) -> Quantity {
    g.state.rules.players[usize::from(seat.0)].life.clone()
}

fn live(g: &Game, seat: PlayerId) -> bool {
    g.state.rules.players[usize::from(seat.0)].status == PlayerStatus::Live
}

fn plus(life: &Quantity, n: i64) -> Quantity {
    let mut out = life.clone();
    out.add(&Quantity::from(n));
    out
}

fn observe(g: &Game, seat: PlayerId) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(o)) = g.observe(seat, Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    o
}

/// The restrictions seat 0's view shows for each seat.
fn restrictions(g: &Game) -> Vec<Vec<PlayerAction>> {
    observe(g, P0)
        .view
        .players
        .iter()
        .map(|p| p.restrictions.clone())
        .collect()
}

fn hand(g: &Game, seat: PlayerId) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: seat })
        .count()
}

/// The next decision that isn't priority, passing priority until then.
fn next_choice(g: &mut Game) -> Option<Decision<Rules>> {
    for _ in 0..16 {
        let d = Driver::request(g, 1);
        if d.reason != Reason::Priority {
            return Some(d);
        }
        if g.state.rules.stack.is_empty() {
            return None;
        }
        let pass = d
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        g.respond(d.player, d.id, pass).unwrap();
    }
    panic!("no decision");
}

/// Platinum Emperion: "Your life total can't change." Lightning Bolt and
/// Sign in Blood leave seat 0's life alone, the Bolt's damage still dealt;
/// Swords to Plowshares and a lifelink ping gain nothing. Each changes
/// life without the Emperion.
#[test]
fn platinum_emperion_keeps_its_controllers_life_total() {
    for emperion in [false, true] {
        let mut cards = vec![
            ("Mountain", 0, false),
            ("Plains", 0, false),
            ("Swamp", 0, false),
            ("Swamp", 0, false),
            ("Lightning Bolt", 0, true),
            ("Swords to Plowshares", 0, true),
            ("Sign in Blood", 0, true),
            ("Grizzly Bears", 0, false),
            ("Vampire Nighthawk", 0, false),
        ];
        if emperion {
            cards.push(("Platinum Emperion", 0, false));
        }
        let mut g = game(board(&cards).libraries("Island", 4));
        assert_eq!(
            restrictions(&g),
            [
                if emperion {
                    vec![PlayerAction::GainLife, PlayerAction::LoseLife]
                } else {
                    vec![]
                },
                vec![],
                vec![],
                vec![],
            ]
        );
        let changed = |delta: i64| if emperion { 0 } else { delta };
        let start = life(&g, P0);

        resolve(&mut g, 4, vec![player(P0)]);
        assert_eq!(life(&g, P0), plus(&start, changed(-3)));
        let start = life(&g, P0);
        let target = object(&g, 7);
        resolve(&mut g, 5, vec![target]);
        assert_eq!(life(&g, P0), plus(&start, changed(2)));
        let (start, cards) = (life(&g, P0), hand(&g, P0));
        resolve(&mut g, 6, vec![player(P0)]);
        assert_eq!(life(&g, P0), plus(&start, changed(-2)));
        assert_eq!(hand(&g, P0), cards + 1, "drew two, cast one");

        // CR 702.15b: lifelink damage gains life for its controller.
        let (start, other) = (life(&g, P0), life(&g, P1));
        let nighthawk = Driver::object(&g, 8);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: nighthawk,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        let r = Driver::request(&mut g, u64::MAX);
        g.respond(r.player, r.id, r.entity_targets(vec![player(P1)]))
            .unwrap();
        assert!(next_choice(&mut g).is_none());
        checked(&g);
        assert_eq!(life(&g, P1), plus(&other, -1));
        assert_eq!(life(&g, P0), plus(&start, changed(1)));
    }
}

/// Erebos, God of the Dead: "Your opponents can't gain life." Swords to
/// Plowshares on an opponent's creature gains that opponent nothing; on
/// seat 0's own creature, seat 0 gains.
#[test]
fn erebos_stops_only_opponents_gaining_life() {
    for erebos in [false, true] {
        let mut cards = vec![
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Swords to Plowshares", 0, true),
            ("Swords to Plowshares", 0, true),
            ("Grizzly Bears", 1, false),
            ("Grizzly Bears", 0, false),
        ];
        if erebos {
            cards.push(("Erebos, God of the Dead", 0, false));
        }
        let mut g = game(board(&cards).libraries("Island", 4));
        let blocked = if erebos {
            vec![PlayerAction::GainLife]
        } else {
            vec![]
        };
        assert_eq!(
            restrictions(&g),
            [vec![], blocked.clone(), blocked.clone(), blocked]
        );
        let (mine, theirs) = (life(&g, P0), life(&g, P1));
        let target = object(&g, 4);
        resolve(&mut g, 2, vec![target]);
        assert_eq!(life(&g, P1), plus(&theirs, if erebos { 0 } else { 2 }));
        let target = object(&g, 5);
        resolve(&mut g, 3, vec![target]);
        assert_eq!(life(&g, P0), plus(&mine, 2));
    }
}

/// Platinum Angel: "You can't lose the game and your opponents can't win
/// the game." At -1 life seat 0 stays in the game; the life total persists,
/// so seat 0 loses at the first check after Murder removes the Angel
/// (CR 104.3b, 704.5a). Without the Angel the Bolt alone loses.
#[test]
fn platinum_angel_holds_off_a_life_loss_until_it_leaves() {
    for angel in [false, true] {
        let mut cards = vec![
            ("Mountain", 0, false),
            ("Swamp", 0, false),
            ("Swamp", 0, false),
            ("Swamp", 0, false),
            ("Lightning Bolt", 0, true),
            ("Murder", 0, true),
        ];
        if angel {
            cards.push(("Platinum Angel", 0, false));
        }
        let mut g = game(board(&cards).libraries("Island", 4).life(P0, 2.into()));
        if angel {
            assert_eq!(
                restrictions(&g),
                [
                    vec![PlayerAction::LoseGame],
                    vec![PlayerAction::WinGame],
                    vec![PlayerAction::WinGame],
                    vec![PlayerAction::WinGame]
                ]
            );
        }
        resolve(&mut g, 4, vec![player(P0)]);
        assert_eq!(life(&g, P0), Quantity::from(-1));
        assert_eq!(live(&g, P0), angel);
        if angel {
            let target = object(&g, 6);
            resolve(&mut g, 5, vec![target]);
            assert!(!live(&g, P0));
            assert!(live(&g, P1) && live(&g, P2));
        }
    }
}

/// Pass, attack and block with nothing until the game ends (its winner) or
/// `stop` holds at a priority.
fn pass_until(g: &mut Game, stop: impl Fn(&Game) -> bool) -> Option<PlayerId> {
    for _ in 0..400 {
        let d = match Driver::settle(g, u64::MAX) {
            Advance::Finished { winner } => return Some(winner),
            Advance::AwaitingDecision(d) => d,
            other => panic!("unexpected advance {other:?}"),
        };
        if d.reason == Reason::Priority && stop(g) {
            return None;
        }
        let a = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, a).unwrap();
    }
    panic!("the stop condition never held");
}

/// Door to Nothingness (object 0) and seat 0's ten lands paying for it.
fn door_board(extra: &[(&str, u8, bool)]) -> Board {
    let mut cards = vec![("Door to Nothingness", 0, false)];
    for land in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        cards.extend([(land, 0, false), (land, 0, false)]);
    }
    cards.extend_from_slice(extra);
    board(&cards).libraries("Island", 4)
}

/// Seat 0 activates the Door at `target`, with priority back.
fn open_door(g: &mut Game, target: PlayerId) {
    let object = Driver::object(g, 0);
    Driver::action(
        g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    mtg_witness::equipped::pay_to_priority(g, u64::MAX, vec![player(target)]);
    checked(g);
}

/// Felidar Sovereign: "At the beginning of your upkeep, if you have 40 or
/// more life, you win the game." Door to Nothingness: "{W}{W}{U}{U}{B}{B}
/// {R}{R}{G}{G}, {T}, Sacrifice this artifact: Target player loses the
/// game." CR 104.2b: the win ends the game at once with the opponents still
/// in it. CR 104.3e, 800.4a: the loss removes that player, their spells
/// leave the stack, and the rest of the stack resolves; the last player
/// left wins (CR 104.2a). Platinum Angel's "can't win" and "can't lose"
/// stop each (CR 101.2).
#[test]
fn an_effect_wins_or_loses_the_game() {
    let seat_1_drew =
        |g: &Game| g.state.rules.active == Some(P1) && g.state.rules.turn.step == TurnStep::Draw;
    for angel in [false, true] {
        let mut cards = vec![("Felidar Sovereign", 1, false)];
        if angel {
            cards.push(("Platinum Angel", 2, false));
        }
        let mut g = game(board(&cards).libraries("Island", 4).life(P1, 40.into()));
        let winner = pass_until(&mut g, seat_1_drew);
        checked(&g);
        assert_eq!(winner, (!angel).then_some(P1));
        // The opponents are still in the finished game; the trigger stays.
        assert!([P0, P1, P2, P3].iter().all(|&p| live(&g, p)));
        assert_eq!(g.state.rules.stack.len(), usize::from(!angel));
    }

    let settled = |g: &Game| g.state.rules.stack.is_empty();
    // Seat 1 loses; behind its own Platinum Angel it doesn't.
    for angel in [false, true] {
        let extra = if angel {
            vec![("Platinum Angel", 1, false)]
        } else {
            vec![]
        };
        let mut g = game(door_board(&extra));
        open_door(&mut g, P1);
        assert_eq!(pass_until(&mut g, settled), None);
        checked(&g);
        assert_eq!(live(&g, P1), angel);
        assert!(live(&g, P0) && live(&g, P2) && live(&g, P3));
        assert_eq!(
            g.zone(Driver::object(&g, 0)),
            Some(Zone::Graveyard { owner: P0 })
        );
    }

    // Seat 0 opens the Door at itself above seat 1's Lightning Bolt at seat
    // 2: seat 0 leaves mid-resolution and the Bolt still resolves.
    let mut g = game(door_board(&[
        ("Mountain", 1, false),
        ("Lightning Bolt", 1, true),
    ]));
    let before = life(&g, P2);
    Driver::pass(&mut g);
    Driver::cast(&mut g, CardId(12));
    mtg_witness::equipped::pay_to_priority(&mut g, u64::MAX, vec![player(P2)]);
    pass_until(&mut g, |g| g.next_test_decision().player == P0);
    open_door(&mut g, P0);
    assert_eq!(g.state.rules.stack.len(), 2);
    assert_eq!(pass_until(&mut g, settled), None);
    checked(&g);
    assert!(!live(&g, P0) && live(&g, P1) && live(&g, P2) && live(&g, P3));
    assert_eq!(life(&g, P2), plus(&before, -3));

    // With seats 2 and 3 gone, seat 1's loss leaves seat 0 the winner.
    let mut g = game(door_board(&[]));
    g.concede(P2).unwrap();
    g.concede(P3).unwrap();
    open_door(&mut g, P1);
    assert_eq!(pass_until(&mut g, settled), Some(P0));
    checked(&g);
    assert!(!live(&g, P1));
}
