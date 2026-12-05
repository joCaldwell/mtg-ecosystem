//! CR 301.5a, 303.4b, 603.2, 603.10a, 704.5m: an Aura's or Equipment's
//! trigger whose subject is the object it is attached to. Only the current
//! host's event triggers; a neighbour's identical event does not.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

const P1: PlayerId = PlayerId(1);

fn game(cards: &[(&str, u8, bool)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        // Favor of the Woods, Valor of the Worthy, Viridian Harvest, Lost Jitte.
        include_str!("../../../../tests/fixtures/cards/285ba9af-bdb8-4b31-b0c5-59aa40d4e3e9.json"),
        include_str!("../../../../tests/fixtures/cards/84534792-7834-4a3c-9940-c1eccbe6e9cf.json"),
        include_str!("../../../../tests/fixtures/cards/48dc8f34-8c73-4155-8a3d-b26a35260e6b.json"),
        include_str!("../../../../tests/fixtures/cards/a9d72f78-2ab5-4e2e-ab7b-ef875e0a0609.json"),
    ] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("{result:?}")
        };
        definition.validate().unwrap();
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut board = Board::new(catalog, "host-event-witness")
        .step(TurnStep::PrecombatMain)
        .seats(2);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    Game::new(board.libraries("Forest", 4).prepare())
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

fn life(g: &Game, seat: u8) -> Quantity {
    g.state.rules.players[usize::from(seat)].life.clone()
}

fn plus(base: &Quantity, n: u64) -> Quantity {
    let mut sum = base.clone();
    sum.add(&Quantity::from_u64(n));
    sum
}

/// Cast the Aura in hand onto `host`.
fn enchant(g: &mut Game, aura: u32, host: ObjectId) {
    Driver::cast(g, CardId(aura));
    let r = Driver::request(g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![host])).unwrap();
    mtg_witness::equipped::pay_and_resolve(g, u64::MAX, vec![]);
    assert_eq!(
        g.current(Driver::object(g, aura)).unwrap().attached_to,
        Some(AttachmentHost::Object(host))
    );
    checked(g);
}

/// Cast a one-target spell, then resolve the stack, checking recovery with
/// each triggered ability still waiting to resolve.
fn cast_at(g: &mut Game, spell: u32, target: ObjectId) -> bool {
    Driver::cast(g, CardId(spell));
    mtg_witness::equipped::pay_to_priority(
        g,
        u64::MAX,
        vec![TargetEntity::Object { object: target }],
    );
    let mut triggered = false;
    while !g.state.rules.stack.is_empty() {
        if matches!(g.top().unwrap().kind, StackKind::Triggered { .. }) {
            triggered = true;
            checked(g);
        }
        Driver::answer(
            g,
            u64::MAX,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
        Driver::request(g, u64::MAX);
    }
    checked(g);
    triggered
}

/// Run one combat on seat 0's turn; returns whether a trigger was stacked.
fn fight(
    g: &mut Game,
    attacks: Vec<(ObjectId, PlayerId)>,
    blocks: Vec<(ObjectId, ObjectId)>,
) -> bool {
    let mut triggered = false;
    for _ in 0..96 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.turn.step == TurnStep::PostcombatMain {
            checked(g);
            return triggered;
        }
        let answer = match r.reason {
            Reason::Priority => {
                if g.top()
                    .is_ok_and(|top| matches!(top.kind, StackKind::Triggered { .. }))
                {
                    triggered = true;
                    checked(g);
                }
                mtg_witness::temporary::pass(&r)
            }
            Reason::Attackers => r.attack(attacks.clone()),
            Reason::Blockers => r.block(blocks.clone()),
            _ => panic!("unexpected combat decision {:?}", r.reason),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("combat did not end")
}

/// "Whenever enchanted creature blocks, you gain 3 life." The host is an
/// opponent's creature; the Aura's controller gains only when it blocks.
#[test]
fn favor_of_the_woods_reads_only_its_host_blocking() {
    for host_blocks in [false, true] {
        let mut g = game(&[
            ("Favor of the Woods", 0, true),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 1, false),
            ("Grizzly Bears", 1, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ]);
        let [attacker, host, other] = [1, 2, 3].map(|i| Driver::object(&g, i));
        enchant(&mut g, 0, host);
        let before = [life(&g, 0), life(&g, 1)];
        let blocker = if host_blocks { host } else { other };
        let triggered = fight(&mut g, vec![(attacker, P1)], vec![(blocker, attacker)]);
        assert_eq!(triggered, host_blocks);
        let gained = if host_blocks { 3 } else { 0 };
        assert_eq!(
            [life(&g, 0), life(&g, 1)],
            [plus(&before[0], gained), before[1].clone()]
        );
    }
}

/// "When enchanted creature leaves the battlefield, create a 1/1 white
/// Spirit creature token with flying." The host's departure is looked back
/// on although the Aura itself goes to the graveyard (CR 603.10a, 704.5m).
#[test]
fn valor_of_the_worthy_looks_back_at_its_departed_host() {
    for host_dies in [false, true] {
        let mut g = game(&[
            ("Valor of the Worthy", 0, true),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 0, false),
            ("Lightning Bolt", 0, true),
            ("Plains", 0, false),
            ("Mountain", 0, false),
        ]);
        let [host, other] = [1, 2].map(|i| Driver::object(&g, i));
        enchant(&mut g, 0, host);
        // The resolved Aura is a new object (CR 400.7).
        let aura = Driver::object(&g, 0);
        let triggered = cast_at(&mut g, 3, if host_dies { host } else { other });
        assert_eq!(triggered, host_dies);
        assert_eq!(g.state.rules.tokens.len(), usize::from(host_dies));
        // CR 704.5m: the Aura leaves with its host.
        assert_eq!(
            g.current(aura).is_ok_and(|a| a.zone == Zone::Battlefield),
            !host_dies
        );
    }
}

/// "When enchanted artifact is put into a graveyard, you gain 6 life." The
/// host is a noncreature artifact.
#[test]
fn viridian_harvest_reads_its_artifact_host() {
    for host_destroyed in [false, true] {
        let mut g = game(&[
            ("Viridian Harvest", 0, true),
            ("Sol Ring", 1, false),
            ("Sol Ring", 1, false),
            ("Shatter", 0, true),
            ("Forest", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
        ]);
        let [host, other] = [1, 2].map(|i| Driver::object(&g, i));
        enchant(&mut g, 0, host);
        let before = life(&g, 0);
        let triggered = cast_at(&mut g, 3, if host_destroyed { host } else { other });
        assert_eq!(triggered, host_destroyed);
        assert_eq!(
            life(&g, 0),
            plus(&before, if host_destroyed { 6 } else { 0 })
        );
    }
}

/// "Whenever equipped creature deals combat damage, put a charge counter on
/// Lost Jitte." Damage to a player or to a blocking creature counts; another
/// attacker's damage does not.
#[test]
fn lost_jitte_counts_only_its_hosts_combat_damage() {
    let charge = mtg_contracts::kir::CounterKind::Named {
        name: "charge".into(),
    };
    for (host_attacks, blocked) in [(false, false), (true, false), (true, true)] {
        let mut g = game(&[
            ("Lost Jitte", 0, false),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 1, false),
            ("Forest", 0, false),
        ]);
        let [jitte, host, other, defender] = [0, 1, 2, 3].map(|i| Driver::object(&g, i));
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: jitte,
                // Printed order: the charge-counter ability, then Equip {1}.
                ability: ActivatedAbilityIdentity::Printed { index: 1 },
            },
        );
        let r = Driver::request(&mut g, u64::MAX);
        g.respond(r.player, r.id, r.targets(vec![host])).unwrap();
        mtg_witness::equipped::pay_and_resolve(&mut g, u64::MAX, vec![]);
        assert_eq!(
            g.current(jitte).unwrap().attached_to,
            Some(AttachmentHost::Object(host))
        );
        checked(&g);
        let attacker = if host_attacks { host } else { other };
        let blocks = if blocked {
            vec![(defender, attacker)]
        } else {
            vec![]
        };
        let triggered = fight(&mut g, vec![(attacker, P1)], blocks);
        assert_eq!(triggered, host_attacks);
        assert_eq!(
            g.current(jitte).unwrap().counter_count(&charge),
            Quantity::from_u64(u64::from(host_attacks))
        );
    }
}
