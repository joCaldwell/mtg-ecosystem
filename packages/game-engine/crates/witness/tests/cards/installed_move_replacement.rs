//! CR 400.7, 514.2, 614.4–6, 616.1, 700.4 and 903.9a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_witness::record;

const LAVA_COIL: &str = record!("fa71db44-5181-4c51-8b24-7fbedf36e3ca");
const MAGMA_SPRAY: &str = record!("fe16f1ab-58b4-4452-abe4-cbd9addd348f");
const DRAGONFIRE: &str = record!("d14f313c-fea6-49c4-8197-5b74ee584a6b");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const FLICKER: &str = record!("ad0070db-6454-41cb-861f-8f5b8fc2a3b8");
const ISAMARU: &str = record!("cfb756dd-6fe1-430a-8f04-8b10cac62a86");
const LIFES_LEGACY: &str = record!("cb7baa46-7963-4d45-9a6e-e3c34db3c0e6");
const MAYHEM_DEVIL: &str = record!("4709f11c-aef8-45ac-b2bf-e640c568dfac");
const BLOOD_ARTIST: &str = record!("310f141c-7f37-4729-aed6-dd9c09db448d");
const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const Q: u64 = u64::MAX;

fn board(records: &[&str]) -> Board {
    let mut all = vec![LAVA_COIL, MAGMA_SPRAY, DRAGONFIRE, JACE];
    all.extend_from_slice(records);
    mtg_witness::board(&all)
}

fn game(board: Board) -> Game {
    board.libraries("Island", 10).start()
}

fn replacement(g: &Game, viewer: PlayerId) -> VisibleEffect {
    let effects = g.observe_seat(viewer.0).view.effects;
    let mut rows = effects
        .into_iter()
        .filter(|row| matches!(row, VisibleEffect::MoveReplacement { .. }));
    let row = rows.next().expect("installed move replacement");
    assert!(rows.next().is_none());
    row
}

fn target(g: &Game, id: u32) -> TargetEntity {
    TargetEntity::Object { object: g.obj(id) }
}

fn checkpoint(g: &Game) {
    g.checked_recoverable();
}

#[test]
fn installed_move_replacement_exiles_lethal_creatures_and_zero_loyalty_planeswalkers() {
    for (spell, name) in [
        ("Lava Coil", "Grizzly Bears"),
        ("Scorching Dragonfire", "Jace Beleren"),
    ] {
        let mut g = game(
            board(&[])
                .permanent_or_hand(spell, 0, 0, true)
                .permanent_or_hand(name, 1, 1, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false),
        );
        let TargetEntity::Object { object } = target(&g, 1) else {
            unreachable!()
        };
        let before = g.observe_seat(P0.0);
        let announced = before
            .view
            .objects
            .iter()
            .find(|row| {
                row.names
                    .as_ref()
                    .is_some_and(|names| names.iter().any(|candidate| candidate == name))
            })
            .expect("visible target")
            .handle
            .clone();
        g.play_spell(0).quantum(Q).target_obj(object).resolve();
        assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile));
        let VisibleEffect::MoveReplacement { target, origin, .. } = replacement(&g, P0) else {
            unreachable!()
        };
        assert_eq!(target.announced, announced);
        assert_eq!(target.current, None);
        assert_eq!(origin.source.current, None);
        checkpoint(&g);
    }
}

#[test]
fn installed_move_replacement_commander_choice_follows_exile() {
    let mut g = game(
        board(&[ISAMARU])
            .permanent_or_hand("Lava Coil", 0, 0, true)
            .permanent_or_hand("Isamaru, Hound of Konda", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .commander(CardId(1)),
    );
    let selected = target(&g, 1);
    Driver::cast(&mut g, CardId(0));
    g.finish_pay()
        .quantum(Q)
        .targets(vec![selected])
        .to_priority();
    let decision = g.next_choice();
    assert_eq!(decision.player, P1);
    assert!(matches!(
        decision.reason,
        Reason::CommanderReturn {
            destination: Zone::Exile,
            ..
        }
    ));
    assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile));
    checkpoint(&g);
    let answer = decision
        .pick_one(&Candidate::Flag {
            flag: Flag::CommandZone,
        })
        .unwrap();
    g.respond(decision.player, decision.id, answer).unwrap();
    Driver::request(&mut g, Q);
    assert_eq!(
        g.zone(Driver::object(&g, 1)),
        Some(Zone::Command { owner: P1 })
    );
    checkpoint(&g);
}

#[test]
fn installed_move_replacement_stays_with_the_original_incarnation_after_blink() {
    let mut g = game(
        board(&[FLICKER])
            .permanent_or_hand("Magma Spray", 0, 0, true)
            .permanent_or_hand("Ghostly Flicker", 0, 0, true)
            .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let old = target(&g, 2);
    g.play_spell(0).quantum(Q).targets(vec![old]).resolve();
    let VisibleEffect::MoveReplacement { target: live, .. } = replacement(&g, P0) else {
        unreachable!()
    };
    Driver::cast(&mut g, CardId(1));
    let ask = Driver::request(&mut g, Q);
    let picks = [2, 3].map(|id| {
        ask.index(&Candidate::Object {
            object: Driver::object(&g, id),
        })
        .unwrap()
    });
    g.respond(
        ask.player,
        ask.id,
        Answer::Pick {
            picks: vec![picks.to_vec()],
        },
    )
    .unwrap();
    Driver::pay(&mut g, &[5, 6, 7]);
    g.settle_stack();
    assert_ne!(target(&g, 2), old);
    let VisibleEffect::MoveReplacement {
        target: retired, ..
    } = replacement(&g, P0)
    else {
        unreachable!()
    };
    assert_eq!(retired.announced, live.announced);
    assert_eq!(retired.current, None);
    assert_eq!(g.zone(Driver::object(&g, 2)), Some(Zone::Battlefield));
    checkpoint(&g);
}

#[test]
fn installed_move_replacement_redirects_sacrifice_cost_without_a_death_trigger() {
    let mut g = game(
        board(&[LIFES_LEGACY, MAYHEM_DEVIL, BLOOD_ARTIST])
            .hand(0, "Magma Spray")
            .hand(0, "Life's Legacy")
            .battlefield(0, "Colossal Dreadmaw")
            .battlefield(0, "Mayhem Devil")
            .battlefield(0, "Blood Artist")
            .battlefield(0, "Mountain")
            .battlefield_n(0, "Forest", 2),
    );
    let dreadmaw = g.obj(2);
    g.play_spell(0).quantum(Q).target_obj(dreadmaw).resolve();
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[6, 7]);
    let sacrifice = Driver::request(&mut g, Q);
    assert_eq!(sacrifice.reason, Reason::SacrificeCost);
    checkpoint(&g);
    g.respond(P0, sacrifice.id, sacrifice.pick_objects(vec![dreadmaw]))
        .unwrap();
    let damage = Driver::request(&mut g, Q);
    assert!(
        matches!(damage.reason, Reason::Targets { .. }),
        "{damage:?}"
    );
    assert_eq!(g.zone(Driver::object(&g, 2)), Some(Zone::Exile));
    checkpoint(&g);
    let answer = damage.entity_targets(vec![TargetEntity::Player { player: P1 }]);
    g.respond(P0, damage.id, answer).unwrap();
    g.settle_stack();
    let collected: Vec<_> = g
        .trace()
        .diagnostics()
        .filter_map(|event| match event {
            Event::TriggerCollected { source, .. } => *source,
            _ => None,
        })
        .collect();
    assert_eq!(collected, [Driver::object(&g, 3)]);
    assert!(
        matches!(replacement(&g, P0), VisibleEffect::MoveReplacement { target, .. } if target.current.is_none())
    );
    checkpoint(&g);
}
