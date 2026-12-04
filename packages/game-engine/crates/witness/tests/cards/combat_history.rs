//! Target filters over committed block pairs (CR 400.7, 506.4, 509.1g–h,
//! 601.2c, 608.2b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const TIME_TO_REFLECT: &str = record!("7ce28a3c-5f93-4434-918e-1e74f9fc71d8");
const YOU_CANNOT_PASS: &str = record!("8e94ccdb-5978-440b-b7cd-11c7ca6b2c98");
const VODALIAN_ZOMBIE: &str = record!("58e4f299-bb32-4727-8498-a364166adc38");
const DREGSCAPE_ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const MIRROR_ENTITY: &str = record!("17e905ca-c0bd-473d-95a7-e180ba5fea43");
const WORD_OF_SEIZING: &str = record!("b80d2841-03b0-42d3-ac9b-51e793b1dc24");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const P1: PlayerId = PlayerId(1);

fn game(definitions: &[&str], cards: &[(&str, u8, bool)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in definitions {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("block relation witness failed to lower: {result:?}");
        };
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut board =
        Board::new(catalog, "committed-block-relationships").step(TurnStep::BeginningCombat);
    for &(name, owner, in_hand) in cards {
        board = board.permanent_or_hand(name, owner, owner, in_hand);
    }
    Game::new(board.libraries("Forest", 8).prepare())
}

fn declare(g: &mut Game, attackers: &[u32], blocks: &[(u32, u32)]) {
    let attackers: Vec<_> = attackers
        .iter()
        .map(|&id| (Driver::object(g, id), P1))
        .collect();
    let blocks: Vec<_> = blocks
        .iter()
        .map(|&(blocker, attacker)| (Driver::object(g, blocker), Driver::object(g, attacker)))
        .collect();
    let mut defended = false;
    for _ in 0..64 {
        let decision = Driver::request(g, 1);
        let answer = match decision.reason {
            Reason::Attackers => decision.attack(attackers.clone()),
            Reason::Blockers if decision.player == P1 => {
                defended = true;
                decision.block(blocks.clone())
            }
            Reason::Priority if defended && g.turn().step == TurnStep::DeclareBlockers => return,
            _ => mtg_witness::temporary::pass(&decision),
        };
        g.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("declaration did not settle");
}

fn announce(
    g: &mut Game,
    card: u32,
    object: ObjectId,
    lands: &[u32],
    candidates: Option<&[ObjectId]>,
) {
    Driver::cast(g, CardId(card));
    let decision = Driver::request(g, 1);
    if let Some(expected) = candidates {
        let mut actual = decision.objects_offered();
        actual.sort_unstable();
        assert_eq!(actual, expected);
        assert_recoverable((&*g).into());
    }
    g.respond(
        decision.player,
        decision.id,
        decision.entity_targets(vec![TargetEntity::Object { object }]),
    )
    .unwrap();
    Driver::pay(g, lands);
}

fn resolve_top(g: &mut Game) {
    let before = g.state.rules.stack.len();
    for _ in 0..g.live_players().len() {
        Driver::pass(g);
    }
    Driver::request(g, 1);
    assert_eq!(g.state.rules.stack.len() + 1, before);
}

/// The real exile filter sees either orientation, including an attacker with
/// several blockers. Turn to Frog removes the recorded Zombie subtype and
/// Mirror Entity grants it to other attackers after declaration.
#[test]
fn time_to_reflect_uses_the_counterparts_subtype_at_blocks() {
    let mut g = game(
        &[
            TIME_TO_REFLECT,
            VODALIAN_ZOMBIE,
            DREGSCAPE_ZOMBIE,
            TURN_TO_FROG,
            MIRROR_ENTITY,
        ],
        &[
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 0, false),
            ("Dregscape Zombie", 0, false),
            ("Vodalian Zombie", 1, false),
            ("Grizzly Bears", 1, false),
            ("Grizzly Bears", 1, false),
            ("Grizzly Bears", 1, false),
            ("Turn to Frog", 0, true),
            ("Mirror Entity", 0, false),
            ("Time to Reflect", 0, true),
            ("Island", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Plains", 0, false),
        ],
    );
    let bear = Driver::object(&g, 0);
    let frog = Driver::object(&g, 3);
    let blocker = Driver::object(&g, 6);
    let entity = Driver::object(&g, 8);
    declare(&mut g, &[0, 1, 2], &[(3, 0), (4, 0), (5, 1), (6, 2)]);
    announce(&mut g, 7, frog, &[10, 11], None);
    resolve_top(&mut g);
    assert!(!g.characteristics(frog).unwrap().has_subtype("Zombie"));
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: entity,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::answer(&mut g, 1, Answer::Number { value: 1.into() });
    Driver::pay(&mut g, &[12]);
    resolve_top(&mut g);
    assert!(g.characteristics(bear).unwrap().has_subtype("Zombie"));
    announce(&mut g, 9, bear, &[13], Some(&[bear, blocker]));
    resolve_top(&mut g);
    assert_eq!(g.current(Driver::object(&g, 0)).unwrap().zone, Zone::Exile);
    assert_recoverable((&g).into());
}

/// The You Cannot Pass! ruling keeps the target eligible after its legendary
/// counterpart leaves. Changing the target's controller removes it from
/// combat under CR 506.4. Blinking the target itself breaks its identity.
/// https://magic.wizards.com/en/news/feature/the-lord-of-the-rings-tales-of-middle-earth-release-notes
#[test]
fn you_cannot_pass_rechecks_the_exact_target_after_combat_changes() {
    for blink_target in [false, true] {
        let mut g = game(
            &[YOU_CANNOT_PASS, WORD_OF_SEIZING, CLOUDSHIFT],
            &[
                ("Isamaru, Hound of Konda", 0, false),
                ("Grizzly Bears", 1, false),
                ("Grizzly Bears", 1, false),
                ("You Cannot Pass!", 0, true),
                ("Word of Seizing", 0, true),
                ("Cloudshift", 0, true),
                ("Plains", 0, false),
                ("Plains", 0, false),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
            ],
        );
        let legend = Driver::object(&g, 0);
        let bear = Driver::object(&g, 1);
        declare(&mut g, &[0], &[(1, 0)]);
        announce(&mut g, 3, bear, &[6], Some(&[bear]));
        announce(&mut g, 4, bear, &[8, 9, 10, 11, 12], None);
        resolve_top(&mut g);
        assert_eq!(g.current(bear).unwrap().controller, PlayerId(0));
        assert!(
            g.state
                .rules
                .combat
                .iter()
                .all(|attack| !attack.blockers.contains(&bear))
        );
        let blinked = if blink_target { bear } else { legend };
        announce(&mut g, 5, blinked, &[7], None);
        resolve_top(&mut g);
        assert!(g.current(blinked).is_err());
        assert_recoverable((&g).into());
        resolve_top(&mut g);
        let bears = g.current(Driver::object(&g, 1)).unwrap();
        assert_eq!(
            bears.zone,
            if blink_target {
                Zone::Battlefield
            } else {
                Zone::Graveyard { owner: P1 }
            }
        );
        assert_recoverable((&g).into());
    }
}
