//! CR 120.4b, 120.8–9, 510.2, 603.2c/g, 903.3d: committed damage groups and commander event roles.
use mtg_contracts::kir::{
    Atom, Context, CounterKind, EventObjectRole, EventPattern, PlayerExpr, Pred,
    Ref, SetExpr, Verb,
};
use mtg_core::testkit::triggers::GroupMember;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record};

const THRULL: &str = record!("0406a534-c69c-40bb-801f-228a662ac1a2");
const PREDATION: &str = record!("120446cc-f55b-40db-915d-2669c1083e56");
const BIRDS: &str = record!("d3a0b660-358c-41bd-9cd2-41fbf3491b1a");
const FOG: &str = record!("27e9db49-7af7-4bef-ad4c-bf5dfb92030d");
const ARMOR: &str = record!("e5fa232a-c8f2-4532-88bf-60d1223181b0");
const ISAMARU: &str = record!("cfb756dd-6fe1-430a-8f04-8b10cac62a86");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");

fn combat(
    g: &mut Game,
    attackers: &[(ObjectId, PlayerId)],
    blocks: &[(ObjectId, ObjectId)],
    mut placed: impl FnMut(&Game),
) {
    let mut seen = false;
    for _ in 0..96 {
        let d = Driver::request(g, 1);
        let ans = match d.reason {
            Reason::Attackers => d.attack(attackers.to_vec()),
            Reason::Blockers => d.block(if d.player == PlayerId(1) {
                blocks.to_vec()
            } else {
                vec![]
            }),
            Reason::OrderTriggers => Answer::Order {
                order: (0..d.candidates.len() as u32).collect(),
            },
            Reason::CombatDamage { ref power, .. } => {
                assert_eq!(d.candidates.len(), 2);
                let mut excess = power.clone();
                excess.subtract(&1.into());
                Answer::Distribute {
                    amounts: vec![1.into(), excess],
                }
            }
            Reason::Targets { .. } => d.player_targets(vec![PlayerId(2)]),
            Reason::Priority if g.state.rules.turn.step == TurnStep::PostcombatMain => {
                g.validate_state().unwrap();
                exec(g, "recover");
                return;
            }
            Reason::Priority => {
                if !seen && !g.state.rules.stack.is_empty() {
                    seen = true;
                    placed(g);
                    g.validate_state().unwrap();
                    exec(g, "recover");
                }
                default_answer(&d)
            }
            o => panic!("unexpected {o:?}"),
        };
        g.reply(&d, ans);
    }
    panic!("combat did not finish");
}

fn clause_def(oracle_id: &str, name: &str, event: EventPattern, verb: Verb) -> Definition {
    let mut d = mtg_witness::lower(ISAMARU);
    (d.oracle_id, d.name, d.source_labels) = (oracle_id.into(), name.into(), None);
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions = vec![Instruction::act(verb, 0)];
    d.triggered = vec![TriggeredAbility {
        chapter: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::on(event),
        program,
        modal: None,
    }];
    d.capabilities = d.requirements();
    d.validate().unwrap();
    d
}

#[test]
fn mourning_thrull_committed_damage_groups_and_prevention() {
    for (mode, hits, opp_loss) in [(0u8, 2, 1), (1, 1, 0), (2, 0, 0)] {
        let defs = [THRULL, BIRDS, PREDATION, FOG, ARMOR].map(mtg_witness::lower);
        let mut b = Board::from_catalog(mtg_witness::catalog_defs(defs), "committed-event-roles")
            .battlefield(0, "Mourning Thrull")
            .battlefield(0, "Grizzly Bears")
            .battlefield(1, "Birds of Paradise")
            .hand(0, "Unnatural Predation")
            .battlefield_n(0, "Forest", 2);
        if mode == 1 {
            b = b.battlefield(1, "Urza's Armor");
        }
        if mode == 2 {
            b = b.hand(0, "Fog");
        }
        let mut g = b.libraries("Forest", 8).game(TraceMode::Detailed);
        exec(&mut g, "play 3 t=0");
        if mode == 2 {
            exec(&mut g, "play 6");
        }
        let (src, other, blk) = (g.obj(0), g.obj(1), g.obj(2));
        let mut triggers = 0;
        combat(
            &mut g,
            &[(src, PlayerId(1)), (other, PlayerId(2))],
            &[(blk, src)],
            |g| {
                triggers = g.state.rules.stack.len();
                let StackKind::Triggered {
                    witness:
                        TriggerEventWitness::Grouped {
                            player: None,
                            members,
                        },
                    ..
                } = &g.top().unwrap().kind
                else {
                    panic!("grouped")
                };
                assert_eq!(members.len(), hits);
                assert!(members.iter().any(|m: &GroupMember| matches!(m.witness, TriggerEventWitness::DamageDealt { ref damage, .. } if matches!(damage.recipient, DamageRecipient::Permanent { .. }))));
            },
        );
        assert_eq!(triggers, usize::from(hits > 0));
        check(
            &g,
            &format!(
                "life 0={}; life 1={}; life 2={}",
                40 + hits as i64,
                40 - opp_loss,
                if hits == 0 { 40 } else { 38 }
            ),
        );
    }
}

#[test]
fn commander_designation_on_attack_and_reanimate_entry_events() {
    // Keleth clause: borrowed commander attacks -> current controller's trigger only.
    let keleth = clause_def(
        "26afa8ba-943d-4624-95ad-7d6976eb50dd",
        "Keleth commander attack clause",
        EventPattern::Attacks {
            attacker: Pred(vec![
                Atom::CommanderOf {
                    player: PlayerExpr::EachPlayer,
                },
                Atom::ControlledBy {
                    player: PlayerExpr::you(Context::Triggered),
                },
            ]),
            defender: None,
        },
        Verb::put_counters(
            SetExpr::One {
                object: Ref::EventObject {
                    role: EventObjectRole::Attacked,
                },
            },
            CounterKind::PlusOnePlusOne,
            Amount::fixed(1),
        ),
    );
    let mut g = Board::from_catalog(
        mtg_witness::catalog_defs([keleth, mtg_witness::lower(ISAMARU)]),
        "committed-event-roles",
    )
    .card("Isamaru, Hound of Konda", 1, 0, Zone::Battlefield)
    .commander(CardId(0))
    .battlefield(0, "Grizzly Bears")
    .battlefield(0, "Keleth commander attack clause")
    .battlefield(1, "Keleth commander attack clause")
    .libraries("Forest", 8)
    .game(TraceMode::Detailed);
    let (cmdr, bears, p0_watch) = (g.obj(0), g.obj(1), g.obj(2));
    combat(
        &mut g,
        &[(cmdr, PlayerId(1)), (bears, PlayerId(1))],
        &[],
        |g| {
            check(g, "stack=1");
            assert_eq!(
                (g.top().unwrap().controller, g.top().unwrap().source),
                (PlayerId(0), Some(p0_watch))
            );
        },
    );
    check(&g, "ctr 0:+1=1; ctr 1:+1=0");

    // Nakia clause: opponent's commander reanimated under seat 0 still triggers seat 1's commander-entry trigger.
    let nakia = clause_def(
        "6db99647-1d6e-40ef-a0f9-95f7a2b91204",
        "Nakia commander entry clause",
        EventPattern::Enters {
            object: Pred(vec![Atom::CommanderOf {
                player: PlayerExpr::you(Context::Triggered),
            }]),
            from: None,
            created: false,
        },
        Verb::Mark {
            on: kir::MarkHolder::Player(PlayerExpr::you(Context::Triggered)),
            name: MarkName::Monarch,
            change: kir::MarkChange::Give,
        },
    );
    let mut g = Board::from_catalog(
        mtg_witness::catalog_defs([
            nakia,
            mtg_witness::lower(REANIMATE),
            mtg_witness::lower(ISAMARU),
        ]),
        "committed-event-roles",
    )
    .card(
        "Isamaru, Hound of Konda",
        1,
        1,
        Zone::Graveyard { owner: PlayerId(1) },
    )
    .commander(CardId(0))
    .battlefield(0, "Nakia commander entry clause")
    .battlefield(1, "Nakia commander entry clause")
    .hand(0, "Reanimate")
    .battlefield(0, "Swamp")
    .libraries("Forest", 8)
    .game(TraceMode::Detailed);
    let old = g.obj(0);
    exec(&mut g, "play 3 t=0; recover");
    g.validate_state().unwrap();
    assert_ne!(g.obj(0), old);
    assert_eq!(
        (
            g.current(g.obj(0)).unwrap().controller,
            mtg_witness::player_with(&g, MarkName::Monarch)
        ),
        (PlayerId(0), Some(PlayerId(1)))
    );
}
