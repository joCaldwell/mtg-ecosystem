//! CR 611.2a-c, 400.7: a resolved characteristic setter with no stated
//! duration lasts while its recipient remains the same object; a play
//! permission may last "for as long as you control" its source; a keyword
//! grant from "as long as" or "until your next turn" applies to whatever
//! permanent it names, not only a creature.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{
    Atom, Change, Cond, Context, KirError, Node, PlayerExpr, Pred, Ref, SetExpr, Until, Verb,
    definition_tiers,
};
use mtg_contracts::{Definition, Instruction, SpellProgram, TargetDomain};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const QUIRION_DRUID: &str = record!("cdc0621a-5a88-46a0-90fa-87ba1e7e1eb2");
const LIGHTNING: &str = record!("e1626880-0fa3-441a-9978-b293fc87c418");
const KARVANISTA: &str = record!("6c370299-9803-4cb5-97ba-c17831797b54");
const AEGIS_ANGEL: &str = record!("5902e074-7154-4fc7-8776-b87e8b1925e7");
const MIND_STONE: &str = record!("c97361b5-af16-4a7b-af85-a429dbaf4ad2");
const AZURE_MAGE: &str = record!("bbf9fd47-10e1-4749-b06f-4fe72200afc7");
const UNSUMMON: &str = record!("837182db-1bf3-4a2c-bd01-1af9d9873561");
const ACT_OF_TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("lasting-setter witness did not lower: {result:?}")
    };
    definition.validate().unwrap();
    definition_tiers(&definition).unwrap();
    *definition
}

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in [
        QUIRION_DRUID,
        LIGHTNING,
        KARVANISTA,
        AEGIS_ANGEL,
        MIND_STONE,
        AZURE_MAGE,
        UNSUMMON,
        ACT_OF_TREASON,
    ]
    .map(lowered)
    {
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    catalog
}

/// Seat 0's precombat main phase. Each entry is (name,
/// controller, in hand); object ids follow the order, then `top` (if any)
/// on top of seat 0's library.
fn game(cards: &[(&str, u8, bool)], top: Option<&str>) -> Game {
    let mut board = Board::new(catalog(), "cap30-lasting-setters").step(TurnStep::PrecombatMain);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    if let Some(name) = top {
        board = board.library_card(name, 0);
    }
    Game::with_trace(
        board.libraries("Island", 8).seed([30; 32]).prepare(),
        TraceMode::Detailed,
    )
}

/// Every step leaves a restorable, recoverable state.
fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Pass priority, answer targets with `targets` and declare `attackers`
/// until `stop` accepts a decision, which is returned unanswered.
fn until(
    g: &mut Game,
    targets: &[ObjectId],
    attackers: &[ObjectId],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    for _ in 0..256 {
        let d = Driver::request(g, u64::MAX);
        if stop(g, &d) {
            return d;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Targets { .. } => d.targets(targets.to_vec()),
            Reason::Attackers => d.attack(attackers.iter().map(|&a| (a, P1)).collect()),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never stopped");
}

/// Until the stack is empty and a player holds priority.
fn settled(g: &mut Game, targets: &[ObjectId]) {
    until(g, targets, &[], |g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty()
    });
    checked(g);
}

/// Until `seat` holds priority on an empty stack in its `step`.
fn at(g: &mut Game, seat: PlayerId, step: TurnStep, attackers: &[ObjectId]) -> Decision<Rules> {
    let d = until(g, &[], attackers, |g, d| {
        d.reason == Reason::Priority
            && d.player == seat
            && g.state.rules.active == Some(seat)
            && g.state.rules.turn.step == step
            && g.state.rules.stack.is_empty()
    });
    checked(g);
    d
}

fn main_phase(g: &mut Game, seat: PlayerId) -> Decision<Rules> {
    at(g, seat, TurnStep::PrecombatMain, &[])
}

/// Cast `card` on `object`, paying with `lands`.
fn cast_on(g: &mut Game, card: u32, object: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    Driver::pick_object(g, object);
    Driver::pay(g, lands);
}

fn is_creature(g: &Game, object: ObjectId) -> bool {
    let c = g.characteristics(object).unwrap();
    c.kind == CardKind::Creature || c.additional_types.contains(&CardKind::Creature)
}

fn indestructible(g: &Game, object: ObjectId) -> bool {
    g.visible_object(P0, g.current(object).unwrap())
        .unwrap()
        .unwrap()
        .keywords
        .contains(&KeywordAbility::Indestructible)
}

fn can(d: &Decision<Rules>, action: Action<Rules>) -> bool {
    d.index(&Candidate::Action { action }).is_some()
}

fn permissions(g: &Game) -> usize {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.kind, ResolvedEffectKind::PlayPermission { .. }))
        .count()
}

/// The top-level verbs of `program`, in order, inside any sequence.
fn verbs(program: &SpellProgram) -> Vec<&Verb> {
    fn walk<'a>(node: &'a Node, out: &mut Vec<&'a Verb>) {
        match node {
            Node::Do(verb) => out.push(verb),
            Node::Seq(nodes) => nodes.iter().for_each(|n| walk(n, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    for instruction in &program.instructions {
        let Instruction::Kernel { node, .. } = instruction;
        walk(node, &mut out);
    }
    out
}

/// Lightning's one play permission.
fn grant_play(definition: &mut Definition) -> &mut Verb {
    fn walk(node: &mut Node) -> Option<&mut Verb> {
        match node {
            Node::Do(verb @ Verb::GrantPlay { .. }) => Some(verb),
            Node::Seq(nodes) => nodes.iter_mut().find_map(walk),
            _ => None,
        }
    }
    definition.triggered[0]
        .program
        .instructions
        .iter_mut()
        .find_map(|Instruction::Kernel { node, .. }| walk(node))
        .unwrap()
}

/// "For as long as you control [this]" (CR 611.2b).
fn you_control_source() -> Until {
    Until::AsLongAs {
        cond: Cond::Satisfies {
            object: Ref::Source,
            filter: Pred(vec![Atom::ControlledBy {
                player: PlayerExpr::you(Context::Triggered),
            }]),
        },
    }
}

/// Quirion Druid's land animation has no stated end; Lightning's permission
/// lasts as long as its controller controls Lightning.
#[test]
fn an_endless_animation_and_a_source_bound_permission_lower() {
    let druid = lowered(QUIRION_DRUID);
    let program = &druid.activated[0].program;
    let [target] = program.targets.as_slice() else {
        panic!("{:?}", program.targets)
    };
    assert_eq!(target.domain, TargetDomain::BattlefieldPermanent);
    assert_eq!(
        target.filter.as_ref().unwrap().types,
        [CardKind::Land],
        "{target:?}"
    );
    let animation = verbs(program)
        .into_iter()
        .find_map(|verb| match verb {
            Verb::Continuous {
                what,
                changes,
                until,
            } => Some((what, changes, until)),
            _ => None,
        })
        .unwrap();
    assert_eq!(animation.0, &SetExpr::target(0));
    assert!(animation.1.contains(&Change::AddTypes {
        kinds: vec![CardKind::Creature]
    }));
    assert_eq!(animation.2, &Until::Indefinite);

    let mut lightning = lowered(LIGHTNING);
    let Verb::GrantPlay { until: grant, .. } = grant_play(&mut lightning) else {
        unreachable!()
    };
    assert_eq!(*grant, you_control_source());
}

/// CR 611.2b, 400.7: a play permission bound that reads anything but its
/// source or its controller (here, the permitted card itself) is refused by
/// name. A synthetic program from Lightning's lowered face.
#[test]
fn a_play_permission_bound_reading_the_permitted_card_is_refused() {
    let mut lightning = lowered(LIGHTNING);
    let Verb::GrantPlay { what, until, .. } = grant_play(&mut lightning) else {
        unreachable!()
    };
    *until = Until::AsLongAs {
        cond: Cond::Exists { set: what.clone() },
    };
    assert_eq!(
        definition_tiers(&lightning),
        Err(KirError::Unaudited("play permission bound".into()))
    );
}

/// CR 611.2a, 400.7: Quirion Druid (card 0) animates a Forest (card 2). It
/// stays a 2/2 creature through seat 1's turn and seat 0's next. Unsummon
/// returns it to hand; played again it is a new object and only a land.
/// Cards: 0 Druid, 1-2 Forests, 3 Unsummon, 4 Island.
#[test]
fn quirion_druids_land_stays_a_creature_until_it_leaves() {
    let cards = [
        ("Quirion Druid", 0, false),
        ("Forest", 0, false),
        ("Forest", 0, false),
        ("Unsummon", 1, true),
        ("Island", 1, false),
    ];
    let mut g = game(&cards, None);
    let (druid, forest) = (Driver::object(&g, 0), Driver::object(&g, 2));
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: druid,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut g, forest);
    Driver::pay(&mut g, &[1]);
    settled(&mut g, &[]);
    assert!(is_creature(&g, forest));
    assert_eq!(g.characteristics(forest).unwrap().power, Some(2.into()));

    main_phase(&mut g, P1);
    assert!(is_creature(&g, forest));
    main_phase(&mut g, P0);
    assert!(is_creature(&g, forest));
    main_phase(&mut g, P1);
    assert!(is_creature(&g, forest));
    cast_on(&mut g, 3, forest, &[4]);
    settled(&mut g, &[]);
    assert_eq!(
        g.zone(Driver::object(&g, 2)),
        Some(Zone::Hand { owner: P0 })
    );

    main_phase(&mut g, P0);
    let card = Driver::object(&g, 2);
    Driver::action(&mut g, Action::PlayLand { object: card });
    settled(&mut g, &[]);
    let replayed = Driver::object(&g, 2);
    assert_eq!(g.zone(replayed), Some(Zone::Battlefield));
    assert!(!is_creature(&g, replayed));
}

/// CR 611.2b: Aegis Angel gives seat 1's Mind Stone, an artifact,
/// indestructible; it lasts through a turn and ends when Act of Treason
/// takes the Angel. Cards: 0 Angel, 1-6 Plains, 7 Mind Stone, 8 Act of
/// Treason, 9-11 Mountains.
#[test]
fn aegis_angels_grant_reaches_a_noncreature_permanent() {
    let mut cards = vec![("Aegis Angel", 0, true)];
    cards.extend([("Plains", 0, false); 6]);
    cards.extend([
        ("Mind Stone", 1, false),
        ("Act of Treason", 1, true),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
    ]);
    let mut g = game(&cards, None);
    let stone = Driver::object(&g, 7);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    settled(&mut g, &[stone]);
    let angel = Driver::object(&g, 0);
    assert!(!is_creature(&g, stone));
    assert!(indestructible(&g, stone));

    main_phase(&mut g, P1);
    assert!(indestructible(&g, stone));
    cast_on(&mut g, 8, angel, &[9, 10, 11]);
    settled(&mut g, &[]);
    assert_eq!(g.current(angel).unwrap().controller, P1);
    assert!(!indestructible(&g, stone));
}

/// CR 611.2a: Lupari Shield (Karvanista's adventure) gives seat 0's
/// Humans indestructible through seats 1, 2 and 3's end steps; it ends as
/// seat 0's next turn begins. Cards: 0 Karvanista, 1-2 Forests, 3 Azure Mage.
#[test]
fn lupari_shield_lasts_until_its_controllers_next_turn() {
    let cards = [
        ("Karvanista, Loyal Lupari", 0, true),
        ("Forest", 0, false),
        ("Forest", 0, false),
        ("Azure Mage", 0, false),
    ];
    let mut g = game(&cards, None);
    let mage = Driver::object(&g, 3);
    let card = Driver::object(&g, 0);
    Driver::action(&mut g, Action::CastBackFace { card });
    Driver::pay(&mut g, &[1, 2]);
    settled(&mut g, &[]);
    assert!(indestructible(&g, mage));
    assert!(
        g.state
            .rules
            .effects
            .iter()
            .any(|e| e.duration.until == Until::ControllerNextTurn)
    );

    for seat in [P1, P2, P3] {
        at(&mut g, seat, TurnStep::End, &[]);
        assert!(indestructible(&g, mage));
    }
    main_phase(&mut g, P0);
    assert!(!indestructible(&g, mage));
}

/// CR 611.2b: Lightning deals combat damage, exiling seat 0's top card
/// (a Forest) playable for as long as seat 0 controls Lightning. Act of
/// Treason takes Lightning in seat 1's turn and the permission ends; it
/// stays ended after Lightning returns. Cards: 0 Lightning, 1 Act of
/// Treason, 2-4 Mountains, 5 Forest (library top).
#[test]
fn lightnings_permission_ends_when_its_controller_loses_lightning() {
    let cards = [
        ("Lightning, Security Sergeant", 0, false),
        ("Act of Treason", 1, true),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
    ];
    let mut g = game(&cards, Some("Forest"));
    let lightning = Driver::object(&g, 0);
    let d = at(&mut g, P0, TurnStep::PostcombatMain, &[lightning]);
    let forest = Driver::object(&g, 5);
    assert_eq!(g.zone(forest), Some(Zone::Exile));
    assert_eq!(permissions(&g), 1);
    assert!(can(&d, Action::PlayLand { object: forest }));

    main_phase(&mut g, P1);
    assert_eq!(permissions(&g), 1);
    cast_on(&mut g, 1, lightning, &[2, 3, 4]);
    settled(&mut g, &[]);
    assert_eq!(g.current(lightning).unwrap().controller, P1);
    assert_eq!(permissions(&g), 0);

    let d = main_phase(&mut g, P0);
    assert_eq!(g.current(lightning).unwrap().controller, P0);
    assert_eq!(g.zone(forest), Some(Zone::Exile));
    assert!(!can(&d, Action::PlayLand { object: forest }));
    assert_eq!(permissions(&g), 0);
}
