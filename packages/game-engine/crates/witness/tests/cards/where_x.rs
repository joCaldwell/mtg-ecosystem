//! CR 107.3, 608.2h: "where X is" binds the sentence's X, read once by the
//! step or payment that prints it, with that step's context. Amass reads it
//! as its counter count (CR 701.47a); "unless that player pays {X}" reads it
//! as the payment's generic mana (CR 118.12a). X may read committed history
//! (life gained this turn, CR 119.3; colours of mana spent, CR 105.1,
//! 601.2h) or the source's power; a static's X is read again whenever the
//! effect applies (CR 611.3a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{Amount, Node, Ref, ResolutionCost, Stat};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const INVADE_THE_CITY: &str = record!("583a4744-89fb-4bd6-8d4c-c3d845e2e19c");
const ESPER_SENTINEL: &str = record!("5def9f38-0a0b-4e8d-9f9d-29dcb46520b4");
const HOPE_ESTHEIM: &str = record!("187a110c-032a-42e1-be2d-3cfaaa9495f8");
const ESSENCE_PULSE: &str = record!("0d4bd5e0-8346-4025-8694-d2e1897ee0c2");
const PAINFUL_TRUTHS: &str = record!("58a2d15f-1b4b-4303-b524-8cc0d1b3e7d2");
const RADIANT_FLAMES: &str = record!("cfc8372f-13b6-4628-84c7-066881b287f5");
const OBUUN: &str = record!("28fcf855-6372-4d6b-b3fd-76f85247f309");
const BONEHOARD: &str = record!("83c69c05-173d-4c1b-9541-1dde474fef5f");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let CompileResult::Lowered { definition } = result else {
        panic!("frozen where-X witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

fn board(cards: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog
        .definitions
        .extend(cards.iter().map(|raw| lowered(raw)));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    Board::new(catalog, "where-x-witness").step(TurnStep::PrecombatMain)
}

fn game(b: Board) -> Game {
    Game::with_trace(
        b.libraries("Island", 6).seed([37; 32]).prepare(),
        TraceMode::Detailed,
    )
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Pass priority until a decision other than priority, or an empty stack.
fn next_choice(g: &mut Game) -> Option<Decision<Rules>> {
    for _ in 0..32 {
        let d = Driver::request(g, u64::MAX);
        if d.reason != Reason::Priority {
            return Some(d);
        }
        if g.state.rules.stack.is_empty() {
            return None;
        }
        Driver::pass(g);
    }
    panic!("no decision within 32 passes");
}

/// Resolve the stack, choosing the one Army amass offers (CR 701.47a).
fn resolve(g: &mut Game) {
    while let Some(d) = next_choice(g) {
        assert_eq!(d.reason, Reason::ResolveObjectChoice, "{d:?}");
        let offered = d.objects_offered();
        assert_eq!(offered.len(), 1, "one Army is offered");
        checked(g);
        let answer = d.pick_object(offered[0]);
        g.respond(d.player, d.id, answer).unwrap();
    }
    checked(g);
}

/// The generic mana the pending payment asks for.
fn offered_generic(g: &mut Game) -> Quantity {
    let d = Driver::request(g, u64::MAX);
    let Shape::Pay { cost, .. } = &d.shape else {
        panic!("a payment: {d:?}");
    };
    assert!(cost.colored.is_empty(), "{cost:?}");
    cost.generic.clone()
}

fn hand_size(g: &Game, player: PlayerId) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: player })
        .count()
}

fn zone(g: &Game, id: u32) -> Zone {
    g.state.rules.objects[&CardId(id)].zone
}

/// The Army tokens on the battlefield, by object.
fn armies(g: &Game) -> Vec<ObjectId> {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card))
        .map(|o| o.id)
        .filter(|id| g.characteristics(*id).unwrap().has_subtype("Army"))
        .collect()
}

/// Invade the City counts the instant and sorcery cards in its caster's
/// graveyard as it resolves: the creature card and the opponent's instant
/// are not counted, and the spell itself is still on the stack (CR 608.2h).
/// With no such card, amass 0 still creates the Army, which then dies as a
/// 0/0 (CR 701.47a, 704.5f).
#[test]
fn amass_x_counts_the_graveyard_once_as_it_resolves() {
    for counted in [true, false] {
        let graveyard = |owner| Zone::Graveyard {
            owner: PlayerId(owner),
        };
        let mut b = board(&[INVADE_THE_CITY])
            .permanent_or_hand("Invade the City", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .card("Grizzly Bears", 0, 0, graveyard(0))
            .card("Unsummon", 1, 1, graveyard(1));
        if counted {
            b = b.card("Lightning Bolt", 0, 0, graveyard(0)).card(
                "Innocent Blood",
                0,
                0,
                graveyard(0),
            );
        }
        let mut g = game(b);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        checked(&g);
        resolve(&mut g);
        assert_eq!(zone(&g, 0), graveyard(0));
        assert_eq!(g.state.rules.tokens.len(), 1, "amass created one Army");
        let armies = armies(&g);
        if counted {
            let [army] = armies[..] else {
                panic!("one Army survives: {armies:?}");
            };
            let army = g.characteristics(army).unwrap();
            assert!(army.has_subtype("Zombie") && army.has_subtype("Army"));
            assert_eq!(
                (army.power, army.toughness),
                (Some(2.into()), Some(2.into()))
            );
        } else {
            assert!(armies.is_empty(), "the 0/0 Army died: {armies:?}");
        }
    }
}

/// "Unless that player pays {X}, where X is this creature's power" lowers
/// to an offer whose generic mana is the source's power.
#[test]
fn esper_sentinel_pays_the_sources_power() {
    let definition = lowered(ESPER_SENTINEL);
    let [triggered] = &definition.triggered[..] else {
        panic!("one trigger");
    };
    let [instruction] = &triggered.program.instructions[..] else {
        panic!("one instruction");
    };
    let mtg_contracts::Instruction::Kernel {
        node: Node::UnlessPays { payment, .. },
        ..
    } = instruction
    else {
        panic!("an unless-pays offer: {instruction:?}");
    };
    let ResolutionCost::Mana { cost } = payment else {
        panic!("a mana payment: {payment:?}");
    };
    assert_eq!(
        cost.generic,
        Amount::StatOf {
            object: Ref::Source,
            stat: Stat::Power,
        }
    );
    assert!(cost.colored.is_empty());
}

/// Esper Sentinel returns to its owner's hand in response to its trigger:
/// the offer reads its last-known power, so P0 pays {1} (CR 608.2h, 113.7a).
#[test]
fn esper_sentinel_reads_last_known_power_after_it_leaves() {
    let mut g = game(
        board(&[ESPER_SENTINEL])
            .permanent_or_hand("Esper Sentinel", 1, 1, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let sentinel = Driver::object(&g, 0);
    Driver::cast(&mut g, CardId(1));
    let d = Driver::request(&mut g, u64::MAX);
    let answer = d.pick_one(&Candidate::Player { player: P1 }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(&mut g, &[3]);
    assert_eq!(g.state.rules.stack.len(), 2);
    // P0 holds priority: a second noncreature spell does not trigger.
    Driver::cast(&mut g, CardId(2));
    Driver::pick_object(&mut g, sentinel);
    Driver::pay(&mut g, &[4]);
    assert_eq!(g.state.rules.stack.len(), 3);
    let d = next_choice(&mut g).expect("the trigger offers its payment");
    assert_eq!(
        (d.player, &d.reason),
        (P0, &Reason::OptionalEffect),
        "{d:?}"
    );
    assert_eq!(zone(&g, 0), Zone::Hand { owner: P1 });
    let hand = hand_size(&g, P1);
    checked(&g);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
    )
    .unwrap();
    assert_eq!(offered_generic(&mut g), Quantity::from(1));
    Driver::pay(&mut g, &[5]);
    assert!(next_choice(&mut g).is_none());
    checked(&g);
    assert_eq!(hand_size(&g, P1), hand, "P0 paid, so P1 does not draw");
}

/// Pass priority and declare no attackers, targeting `target` when
/// asked, until `done`.
fn drive(g: &mut Game, target: Option<ObjectId>, done: impl Fn(&Game) -> bool) {
    for _ in 0..256 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == Reason::Priority && done(g) {
            checked(g);
            return;
        }
        let answer = match &d.reason {
            Reason::Targets { .. } => d.entity_targets(vec![TargetEntity::Object {
                object: target.expect("a target"),
            }]),
            // Priority passes and no creature attacks.
            _ => mtg_witness::temporary::pass(&d),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never done");
}

fn settled(g: &Game) -> bool {
    g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty()
}

fn life(g: &Game, player: PlayerId) -> Quantity {
    g.state.rules.players[usize::from(player.0)].life.clone()
}

fn stats(g: &Game, id: u32) -> (Option<Quantity>, Option<Quantity>) {
    let object = g.characteristics(Driver::object(g, id)).unwrap();
    (object.power, object.toughness)
}

fn graveyard(g: &Game, owner: PlayerId) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Graveyard { owner })
        .count()
}

/// Each row binds X to another number and reads it where the step is
/// performed: life you gained this turn, counting the spell's own gain
/// (Essence Pulse) and a gain from paying mana (Hope Estheim); the colours
/// of mana spent to cast the spell, not the amount (Painful Truths,
/// Radiant Flames); the source's power (Obuun); and, for a static, the
/// creature cards in all graveyards as they change (Bonehoard).
#[test]
fn x_binds_history_and_source_amounts() {
    let dead = |g: &Game, id| zone(g, id) == Zone::Graveyard { owner: P1 };
    // Hope Estheim: at P0's end step P1 mills the life P0 gained this turn,
    // one from Pristine Talisman paying for Storm Crow, or none.
    for gained in [1, 0] {
        let mut g = game(
            board(&[HOPE_ESTHEIM])
                .permanent_or_hand("Hope Estheim", 0, 0, false)
                .permanent_or_hand("Pristine Talisman", 0, 0, false)
                .permanent_or_hand("Storm Crow", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false),
        );
        if gained == 1 {
            Driver::cast(&mut g, CardId(2));
            Driver::pay(&mut g, &[3, 1]);
        }
        drive(&mut g, None, |g| {
            g.state.rules.turn.step == TurnStep::End && settled(g)
        });
        assert_eq!(graveyard(&g, P1), gained, "P1 milled {gained}");
    }
    // Essence Pulse: X is 3, the Talisman's 1 and its own 2, so Vampire
    // Nighthawk (2/3) dies and Colossal Dreadmaw is 3/3.
    let mut g = game(
        board(&[ESSENCE_PULSE])
            .life(P0, 20.into())
            .permanent_or_hand("Essence Pulse", 0, 0, true)
            .permanent_or_hand("Pristine Talisman", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Vampire Nighthawk", 1, 1, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    drive(&mut g, None, settled);
    assert_eq!(life(&g, P0), Quantity::from(23));
    assert!(dead(&g, 5));
    assert_eq!(stats(&g, 6), (Some(3.into()), Some(3.into())));
    // Painful Truths paid with {B}{U}{U}: two colours, so P0 draws two and
    // loses two.
    let mut g = game(
        board(&[PAINFUL_TRUTHS])
            .life(P0, 20.into())
            .permanent_or_hand("Painful Truths", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    drive(&mut g, None, settled);
    assert_eq!((hand_size(&g, P0), life(&g, P0)), (2, Quantity::from(18)));
    // Radiant Flames paid with {R}{G}{B}: three damage kills Vampire
    // Nighthawk, not Colossal Dreadmaw.
    let mut g = game(
        board(&[RADIANT_FLAMES])
            .permanent_or_hand("Radiant Flames", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Vampire Nighthawk", 1, 1, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    drive(&mut g, None, settled);
    assert!(dead(&g, 4) && !dead(&g, 5));
    // Obuun: at the beginning of combat the targeted Forest becomes a 3/3
    // creature, one X for both stats (CR 611.2d).
    let mut g = game(
        board(&[OBUUN])
            .permanent_or_hand("Obuun, Mul Daya Ancestor", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false),
    );
    let forest = Driver::object(&g, 1);
    drive(&mut g, Some(forest), |g| {
        g.state.rules.turn.step == TurnStep::BeginningCombat && settled(g)
    });
    assert_eq!(stats(&g, 1), (Some(3.into()), Some(3.into())));
    // Bonehoard: its Germ is 2/2 with two creature cards in graveyards and
    // 3/3 once Lightning Bolt kills Llanowar Elves.
    let mut g = game(
        board(&[BONEHOARD])
            .permanent_or_hand("Bonehoard", 0, 0, true)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 1, 1, false)
            .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
            .card("Storm Crow", 1, 1, Zone::Graveyard { owner: P1 }),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[2, 3, 4, 5]);
    drive(&mut g, None, settled);
    let germ = |g: &Game| {
        let [germ] = g
            .state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card)
            })
            .map(|o| o.id)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one Germ");
        };
        let germ = g.characteristics(germ).unwrap();
        (germ.power, germ.toughness)
    };
    assert_eq!(germ(&g), (Some(2.into()), Some(2.into())));
    let elves = Driver::object(&g, 7);
    Driver::cast(&mut g, CardId(1));
    Driver::pick_object(&mut g, elves);
    Driver::pay(&mut g, &[6]);
    drive(&mut g, None, settled);
    assert!(dead(&g, 7));
    assert_eq!(germ(&g), (Some(3.into()), Some(3.into())));
}
