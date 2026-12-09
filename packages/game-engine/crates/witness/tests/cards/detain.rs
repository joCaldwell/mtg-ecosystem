//! CR 701.35a: detain is two rule changes on one announced permanent until
//! its controller's next turn: it can't attack or block (CR 508.1a, 509.1a)
//! and its activated abilities can't be activated (CR 602.5), mana and
//! loyalty abilities included (CR 605.1a, 606.2). Both follow the
//! battlefield incarnation the target names (CR 400.7), whoever controls it,
//! and end as the detaining player's next turn begins, or would have begun
//! once they have left the game (CR 800.4m).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{ActivationBan, CombatProhibitionScope, CombatRequirement, Until};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

/// The detain producers and their neighbours, each executable.
const CARDS: [&str; 4] = [
    record!("3f2a27a1-f9cf-4dac-a248-5c6af4de3722"), // Azorius Arrester
    record!("191ec087-7817-4c56-b2d5-66de5c663536"), // Lyev Skyknight
    record!("9d08af23-9f4a-4097-9abc-3b17475ab744"), // Act of Treason
    record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba"), // Jace Beleren
];

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

/// The stored detain halves: (combat-restricted objects, banned objects).
fn detained(g: &Game) -> (Vec<ObjectId>, Vec<ObjectId>) {
    let mut combat = vec![];
    let mut banned = vec![];
    for e in &g.state.rules.effects {
        match &e.kind {
            ResolvedEffectKind::CombatProhibition {
                affects: CombatProhibitionScope::Target { target },
                restriction: CombatRequirement::CantAttackOrBlock,
            } => {
                assert_eq!(e.duration.until, Until::ControllerNextTurn);
                combat.push(*target);
            }
            ResolvedEffectKind::ActivationProhibition {
                target,
                abilities: ActivationBan::All,
            } => {
                assert_eq!(e.duration.until, Until::ControllerNextTurn);
                banned.push(*target);
            }
            _ => {}
        }
    }
    (combat, banned)
}

/// Both halves on exactly `objects`.
fn assert_detained(g: &Game, objects: &[ObjectId]) {
    assert_eq!(detained(g), (objects.to_vec(), objects.to_vec()));
}

fn mana(object: ObjectId) -> Action<Rules> {
    Action::ActivateMana { object }
}

fn ability(object: ObjectId, index: u32) -> Action<Rules> {
    Action::ActivateAbility {
        object,
        ability: ActivatedAbilityIdentity::Printed { index },
    }
}

/// For `seat`: the published ban on each battlefield `name`, and how many
/// visible detain bans until a turn name one of them now.
fn published(g: &Game, seat: PlayerId, name: &str) -> (Vec<Option<ActivationBan>>, usize) {
    let o = g.observe_seat(seat.0);
    let objects: Vec<_> = o
        .view
        .objects
        .iter()
        .filter(|object| {
            object.zone == Zone::Battlefield
                && object
                    .names
                    .as_ref()
                    .is_some_and(|names| names.iter().any(|n| n == name))
        })
        .collect();
    let effects = o
        .view
        .effects
        .iter()
        .filter(|e| {
            matches!(e, VisibleEffect::ActivationProhibition {
                target,
                abilities: ActivationBan::All,
                duration: VisibleDuration::UntilTurnOf { .. },
                ..
            } if objects.iter().any(|object| target.current.as_ref() == Some(&object.handle)))
        })
        .count();
    (objects.iter().map(|o| o.activation_ban).collect(), effects)
}

/// Whether `object` has an attacker slot in an attackers decision.
fn may_attack(d: &Decision<Rules>, object: ObjectId) -> bool {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("expected an attackers pick, got {:?}", d.shape);
    };
    let subject = d.index(&Candidate::Object { object });
    subject.is_some() && slots.iter().any(|slot| slot.subject == subject)
}

/// Seat `seat`'s attackers decision: none of `banned` may attack, each of
/// `free` may, and no attack is declared.
fn declare(g: &mut Game, seat: PlayerId, banned: &[ObjectId], free: &[ObjectId]) {
    assert_eq!(g.state.rules.active, Some(seat));
    exec(g, "to Attackers");
    let d = g.req();
    assert_eq!(d.reason, Reason::Attackers);
    g.checked_recoverable();
    for &object in banned {
        assert!(
            !may_attack(&d, object),
            "{object:?} may attack while detained"
        );
    }
    for &object in free {
        assert!(may_attack(&d, object), "{object:?} may not attack");
    }
    g.reply(&d, d.attack(vec![]));
}

fn printed(index: u32) -> ActivatedAbilityIdentity<ObjectId, mtg_core::EffectKey> {
    ActivatedAbilityIdentity::Printed { index }
}

/// W1. Azorius Arrester detains seat 1's Seeker of Skybreak. Seat 0 then
/// takes it with Act of Treason (CR 701.35a, "that permanent"): it has
/// haste yet can't attack, and its ability is neither offered nor
/// accepted. Through seat 1's turn it still can't attack or activate while
/// Llanowar Elves can; both halves stand at seats 1, 2 and 3's end steps
/// and are gone as seat 0's next turn begins. Cards: 0 Arrester, 1 Act of Treason, 2-3
/// Plains, 4-6 Mountains, 7 seat 0's Bears, 8 Seeker, 9 Elves.
#[test]
fn azorius_arrester_detains_until_its_controllers_next_turn_under_any_controller() {
    let mut g = setup(
        &CARDS,
        "seed=35; unstarted; 0H Azorius Arrester; 0H Act of Treason; 0B Plains*2; 0B Mountain*3; 0B Grizzly Bears; 1B Seeker of Skybreak; 1B Llanowar Elves; libs Island*8",
    );
    let [bears, seeker, elves] = [7, 8, 9].map(|id| g.obj(id));
    exec(&mut g, "cast 0; pay 2,3; choice; t 8; settle");
    assert_detained(&g, &[seeker]);
    for seat in [P0, P1] {
        assert_eq!(
            published(&g, seat, "Seeker of Skybreak"),
            (vec![Some(ActivationBan::All)], 1)
        );
        assert_eq!(published(&g, seat, "Llanowar Elves"), (vec![None], 0));
    }

    exec(&mut g, "play 1 t=8 pay=4,5,6 check");
    check(&g, "ctrl 8=0");
    assert_detained(&g, &[seeker]);
    assert!(!g.priority_actions().contains(&ability(seeker, 0)));
    assert!(g.validate_activation(P0, seeker, printed(0)).is_err());
    declare(&mut g, P0, &[seeker], &[bears]);

    exec(&mut g, "to_main 1; recover");
    check(&g, "ctrl 8=1");
    let offered = g.priority_actions();
    assert!(!offered.contains(&ability(seeker, 0)));
    assert!(offered.contains(&mana(elves)));
    assert!(g.validate_activation(P1, seeker, printed(0)).is_err());
    declare(&mut g, P1, &[seeker], &[elves]);
    for script in ["to End", "to_turn 2; to End", "to_turn 3; to End"] {
        exec(&mut g, script);
        g.checked_recoverable();
        assert_detained(&g, &[seeker]);
    }

    exec(&mut g, "to_turn 0; recover");
    assert_detained(&g, &[]);
    assert_eq!(published(&g, P1, "Seeker of Skybreak"), (vec![None], 0));
    assert!(g.validate_activation(P1, seeker, printed(0)).is_ok());
}

/// W4. Seat 0's Arrester detains seat 1's Seeker; seat 0 concedes in seat
/// 1's turn. The detain is not a control effect (CR 800.4a), so both halves
/// stand through seats 1, 2 and 3's end steps and
/// end where seat 0's next turn would have begun (CR 800.4m): as seat 1's
/// next turn begins. Cards: 0 Arrester, 1-2 Plains, 3 Seeker, 4 seat 1's
/// Bears.
#[test]
fn a_detain_ends_where_its_departed_controllers_turn_would_have_begun() {
    let mut g = setup(
        &CARDS,
        "seed=35; unstarted; 0H Azorius Arrester; 0B Plains*2; 1B Seeker of Skybreak; 1B Grizzly Bears; libs Island*8",
    );
    let [seeker, bears] = [3, 4].map(|id| g.obj(id));
    exec(&mut g, "cast 0; pay 1,2; choice; t 3; settle");
    assert_detained(&g, &[seeker]);
    exec(&mut g, "to_main 1; recover; concede 0; recover");
    assert_detained(&g, &[seeker]);
    declare(&mut g, P1, &[seeker], &[bears]);
    check(&g, "live 0=n");
    for script in ["to End", "to_turn 2; to End", "to_turn 3; to End"] {
        exec(&mut g, script);
        g.checked_recoverable();
        assert_detained(&g, &[seeker]);
    }
    exec(&mut g, "to_main 1; recover");
    assert_detained(&g, &[]);
    assert!(g.validate_activation(P1, seeker, printed(0)).is_ok());
}

/// W7. Lyev Skyknight detains seat 1's Jace Beleren: in seat 1's main
/// phase no loyalty ability is offered or accepted (CR 606.2, 602.5).
/// Cards: 0 Skyknight, 1 Plains, 2-3 Islands, 4 Jace.
#[test]
fn a_detained_planeswalker_offers_no_loyalty_ability() {
    let mut g = setup(
        &CARDS,
        "seed=35; unstarted; 0H Lyev Skyknight; 0B Plains; 0B Island*2; 1B Jace Beleren; libs Island*8",
    );
    let jace = g.obj(4);
    exec(&mut g, "cast 0; pay 1,2,3; choice; t 4; settle");
    assert_detained(&g, &[jace]);
    exec(&mut g, "to_main 1; recover");
    let offered = g.priority_actions();
    for index in 0..3 {
        assert!(!offered.contains(&ability(jace, index)), "loyalty {index}");
    }
    assert!(g.validate_activation(P1, jace, printed(0)).is_err());
    exec(&mut g, "to_main 0; recover");
    assert_detained(&g, &[]);
}
