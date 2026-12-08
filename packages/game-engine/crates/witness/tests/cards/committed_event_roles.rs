//! Positive committed damage groups and commander designation on event objects.
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{
    Atom, Context, CounterKind, EventObjectRole, EventPattern, PlayerDesignation, PlayerExpr, Pred,
    Ref, SetExpr, Verb,
};
use mtg_core::testkit::triggers::GroupMember;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const THRULL: &str = record!("0406a534-c69c-40bb-801f-228a662ac1a2");
const PREDATION: &str = record!("120446cc-f55b-40db-915d-2669c1083e56");
const BIRDS: &str = record!("d3a0b660-358c-41bd-9cd2-41fbf3491b1a");
const FOG: &str = record!("27e9db49-7af7-4bef-ad4c-bf5dfb92030d");
const ARMOR: &str = record!("e5fa232a-c8f2-4532-88bf-60d1223181b0");
const ISAMARU: &str = record!("cfb756dd-6fe1-430a-8f04-8b10cac62a86");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let CompileResult::Lowered { definition } = result else {
        panic!("committed event witness failed to lower: {result:?}");
    };
    *definition
}

fn board(definitions: impl IntoIterator<Item = Definition>) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in definitions {
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    Board::new(catalog, "committed-event-roles").step(TurnStep::PrecombatMain)
}

fn game(board: Board) -> Game {
    Game::with_trace(board.libraries("Forest", 8).prepare(), TraceMode::Detailed)
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_recoverable(g.into());
}

fn life(g: &Game, player: PlayerId) -> Quantity {
    g.state.rules.players[usize::from(player.0)].life.clone()
}

fn submit(g: &mut Game, decision: &Decision<Rules>, answer: Answer) {
    g.respond(decision.player, decision.id, answer).unwrap();
}

/// Move through combat, checking the first priority boundary with the damage
/// triggers on the stack. A printed mill target is announced before priority.
fn combat(
    g: &mut Game,
    attackers: &[(ObjectId, PlayerId)],
    blocks: &[(ObjectId, ObjectId)],
    mut placed: impl FnMut(&Game),
) {
    let mut observed = false;
    for _ in 0..96 {
        let d = Driver::request(g, 1);
        let answer = match d.reason {
            Reason::Attackers => d.attack(attackers.to_vec()),
            Reason::Blockers => d.block(if d.player == P1 {
                blocks.to_vec()
            } else {
                vec![]
            }),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            Reason::CombatDamage { ref power, .. } => {
                assert_eq!(d.candidates.len(), 2);
                let mut excess = power.clone();
                excess.subtract(&1.into());
                Answer::Distribute {
                    amounts: vec![1.into(), excess],
                }
            }
            Reason::Targets { .. } => d.player_targets(vec![P2]),
            Reason::Priority if g.state.rules.turn.step == TurnStep::PostcombatMain => {
                checked(g);
                return;
            }
            Reason::Priority => {
                if !observed && !g.state.rules.stack.is_empty() {
                    observed = true;
                    placed(g);
                    checked(g);
                }
                mtg_witness::temporary::pass(&d)
            }
            other => panic!("unexpected combat request {other:?}"),
        };
        submit(g, &d, answer);
    }
    panic!("combat did not finish");
}

fn hit_group(entry: &StackInstance) -> &[GroupMember] {
    let StackKind::Triggered {
        witness: TriggerEventWitness::Grouped { player, members },
        ..
    } = &entry.kind
    else {
        panic!("expected grouped occurrence: {:?}", entry.kind);
    };
    assert_eq!(*player, None);
    members
}

#[derive(Clone, Copy)]
enum Prevention {
    None,
    PlayerPoint,
    All,
}

fn split_damage_board(source: Definition, prevention: Prevention) -> Game {
    let name = source.name.clone();
    let mut b = board([
        source,
        lowered(BIRDS),
        lowered(PREDATION),
        lowered(FOG),
        lowered(ARMOR),
    ])
    .card(&name, 0, 0, Zone::Battlefield)
    .card("Grizzly Bears", 0, 0, Zone::Battlefield)
    .card("Birds of Paradise", 1, 1, Zone::Battlefield)
    .card("Unnatural Predation", 0, 0, Zone::Hand { owner: P0 })
    .card("Forest", 0, 0, Zone::Battlefield)
    .card("Forest", 0, 0, Zone::Battlefield);
    if matches!(prevention, Prevention::PlayerPoint) {
        b = b.card("Urza's Armor", 1, 1, Zone::Battlefield);
    }
    if matches!(prevention, Prevention::All) {
        b = b.card("Fog", 0, 0, Zone::Hand { owner: P0 });
    }
    let mut g = game(b);
    let source = Driver::object(&g, 0);
    mtg_witness::equipped::cast(&mut g, 1, 3, vec![TargetEntity::Object { object: source }]);
    if matches!(prevention, Prevention::All) {
        mtg_witness::equipped::cast(&mut g, 1, 6, vec![]);
    }
    g
}

fn split_combat(g: &mut Game, placed: impl FnMut(&Game)) {
    let source = Driver::object(g, 0);
    let other = Driver::object(g, 1);
    let blocker = Driver::object(g, 2);
    combat(
        g,
        &[(source, P1), (other, P2)],
        &[(blocker, source)],
        placed,
    );
}

/// CR 120.4b, 120.8, 120.9, 510.2, 603.2c, 603.2g and 700.1.
/// See the Hidetsugu Consumes All // Vessel of the All-Consuming entry in
/// https://magic.wizards.com/en/news/feature/kamigawa-neon-dynasty-release-notes-2022-02-09
#[test]
fn mourning_thrull_counts_both_recipients_of_its_own_committed_damage() {
    for (prevention, hits, opponent_loss) in [
        (Prevention::None, 2, 1),
        (Prevention::PlayerPoint, 1, 0),
        (Prevention::All, 0, 0),
    ] {
        let mut g = split_damage_board(lowered(THRULL), prevention);
        let mut triggers = 0;
        split_combat(&mut g, |g| {
            triggers = g.state.rules.stack.len();
            let members = hit_group(g.top().unwrap());
            assert_eq!(members.len(), hits);
            assert!(members.iter().any(|member| matches!(member.witness,
                TriggerEventWitness::DamageDealt { ref damage, .. }
                    if matches!(damage.recipient, DamageRecipient::Permanent { .. }))));
        });
        assert_eq!(triggers, usize::from(hits > 0));
        assert_eq!(life(&g, P0), (40 + i64::try_from(hits).unwrap()).into());
        assert_eq!(life(&g, P1), (40 - opponent_loss).into());
        assert_eq!(life(&g, P2), if hits == 0 { 40.into() } else { 38.into() });
    }
}

// The compiler test checks Keleth's pinned clause and body. Runtime uses
// its checked clause-only program because the independent Partner line rejects.
fn keleth_clause() -> Definition {
    let mut d = lowered(ISAMARU);
    d.oracle_id = "26afa8ba-943d-4624-95ad-7d6976eb50dd".into();
    d.name = "Keleth commander attack clause".into();
    d.source_labels = None;
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions = vec![Instruction::act(
        Verb::put_counters(
            SetExpr::One {
                object: Ref::EventObject {
                    role: EventObjectRole::Attacked,
                },
            },
            CounterKind::PlusOnePlusOne,
            Amount::fixed(1),
        ),
        0,
    )];
    d.triggered = vec![TriggeredAbility {
        chapter: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::on(EventPattern::Attacks {
            attacker: Pred(vec![
                Atom::CommanderOf {
                    player: PlayerExpr::EachPlayer,
                },
                Atom::ControlledBy {
                    player: PlayerExpr::you(Context::Triggered),
                },
            ]),
            defender: None,
        }),
        program,
        modal: None,
    }];
    d.capabilities = d.requirements();
    d.validate().unwrap();
    d
}

/// CR 903.3, 903.3d. The designated card and its current controller are independent facts.
#[test]
fn keleth_observes_a_borrowed_commander_only_for_its_current_controller() {
    let card = keleth_clause();
    let name = card.name.clone();
    let mut g = game(
        board([card, lowered(ISAMARU)])
            .card("Isamaru, Hound of Konda", 1, 0, Zone::Battlefield)
            .commander(CardId(0))
            .card("Grizzly Bears", 0, 0, Zone::Battlefield)
            .card(&name, 0, 0, Zone::Battlefield)
            .card(&name, 1, 1, Zone::Battlefield),
    );
    let designated = Driver::object(&g, 0);
    let ordinary = Driver::object(&g, 1);
    combat(&mut g, &[(designated, P1), (ordinary, P1)], &[], |g| {
        assert_eq!(g.state.rules.stack.len(), 1);
        let entry = g.top().unwrap();
        assert_eq!(entry.controller, P0);
        assert_eq!(entry.source, Some(Driver::object(g, 2)));
    });
    assert_eq!(g.current(designated).unwrap().plus_one_counters, 1.into());
    assert_eq!(g.current(ordinary).unwrap().plus_one_counters, 0.into());
}

// The compiler checks the exact Nakia entry clause and body separately from
// the unsupported target creature-or-Vehicle activated ability.
fn nakia_clause() -> Definition {
    let mut d = lowered(ISAMARU);
    d.oracle_id = "6db99647-1d6e-40ef-a0f9-95f7a2b91204".into();
    d.name = "Nakia commander entry clause".into();
    d.source_labels = None;
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions = vec![Instruction::act(
        Verb::SetDesignation {
            designation: PlayerDesignation::Monarch,
            holder: PlayerExpr::you(Context::Triggered),
        },
        0,
    )];
    d.triggered = vec![TriggeredAbility {
        chapter: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::on(EventPattern::Enters {
            object: Pred(vec![Atom::CommanderOf {
                player: PlayerExpr::you(Context::Triggered),
            }]),
        }),
        program,
        modal: None,
    }];
    d.capabilities = d.requirements();
    d.validate().unwrap();
    d
}

/// CR 903.3d: the card is still its owner's commander when Reanimate
/// brings it back under another player's control (CR 110.2a).
#[test]
fn commander_entry_uses_designation_even_when_an_opponent_controls_it() {
    let nakia = nakia_clause();
    let name = nakia.name.clone();
    let mut g = game(
        board([nakia, lowered(REANIMATE), lowered(ISAMARU)])
            .card(
                "Isamaru, Hound of Konda",
                1,
                1,
                Zone::Graveyard { owner: P1 },
            )
            .commander(CardId(0))
            .card(&name, 0, 0, Zone::Battlefield)
            .card(&name, 1, 1, Zone::Battlefield)
            .card("Reanimate", 0, 0, Zone::Hand { owner: P0 })
            .card("Swamp", 0, 0, Zone::Battlefield),
    );
    let object = Driver::object(&g, 0);
    mtg_witness::equipped::cast(&mut g, 1, 3, vec![TargetEntity::Object { object }]);
    let entered = Driver::object(&g, 0);
    assert_ne!(entered, object);
    assert_eq!(g.current(entered).unwrap().controller, P0);
    assert_eq!(g.state.rules.monarch, Some(P1));
    checked(&g);
}
