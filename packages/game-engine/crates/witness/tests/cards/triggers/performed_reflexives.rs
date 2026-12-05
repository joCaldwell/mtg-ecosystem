//! "When you do" after the controller's own action (CR 603.12, 603.12a):
//! the trigger fires once when that action was performed. An instructed
//! mill mills as many cards as it can (CR 701.17b); a sacrifice or mill
//! that a replacement sends elsewhere was still performed (CR 614.6,
//! 701.17c, 701.21a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::resolution_triggers::{deliveries, no_reflexive_trigger};
use super::*;
use crate::move_replacements::RIP;

const EASTFARTHING_FARMER: &str = record!("4b1603f3-a246-449b-a109-99adb49e5ea4");
const PRIMAL_WITCHSTALKER: &str = record!("c21fafaf-4510-4752-a501-606ae68e6699");
const VILLAINOUS_SYNDICATION: &str = record!("4777fa96-12a5-42d5-840f-ddd85f4a4b68");
const DOOMBOT_HARBINGER: &str = record!("37042a3e-c377-4282-80f9-068e4955f8a1");

/// Pass priority until the reflexive trigger asks for its target as it is
/// put on the stack (CR 603.3d).
fn until_targets(g: &mut Game) -> Decision<Rules> {
    for _ in 0..24 {
        let d = Driver::request(g, u64::MAX);
        if matches!(d.reason, Reason::Targets { .. }) {
            return d;
        }
        assert_eq!(d.reason, Reason::Priority);
        Driver::pass(g);
    }
    panic!("missing reflexive target");
}

fn zone(g: &Game, card: u32) -> Zone {
    g.current(Driver::object(g, card)).unwrap().zone
}

/// Eastfarthing Farmer: "When this creature enters, create a Food token.
/// When you do, target creature you control gets +1/+1 until end of turn
/// for each Food you control." The created token is the performed action
/// (CR 111.1).
#[test]
fn when_you_do_follows_a_token_creation() {
    let mut g = Game::with_trace(
        prepare(
            board(&[EASTFARTHING_FARMER], TurnStep::PrecombatMain)
                .permanent_or_hand("Eastfarthing Farmer", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    let target = until_targets(&mut g);
    let farmer = Driver::object(&g, 0);
    assert_eq!(target.objects_offered(), [farmer]);
    checked(&g);
    assert_recoverable((&g).into());
    g.respond(target.player, target.id, target.pick_object(farmer))
        .unwrap();
    settle(&mut g);
    assert_eq!(deliveries(&g), 1);
    assert_eq!(g.characteristics(farmer).unwrap().power, Some(3.into()));
    assert_recoverable((&g).into());
}

/// Primal Witchstalker over a library of `library` Forests, under Rest in
/// Peace when `rip`.
fn witchstalker(library: usize, rip: bool) -> Game {
    let raws: &[&str] = if rip {
        &[PRIMAL_WITCHSTALKER, RIP]
    } else {
        &[PRIMAL_WITCHSTALKER]
    };
    let mut setup = board(raws, TurnStep::PrecombatMain)
        .permanent_or_hand("Primal Witchstalker", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false);
    if rip {
        setup = setup.permanent_or_hand("Rest in Peace", 1, 1, false);
    }
    let mut g = Game::with_trace(
        setup.libraries("Forest", library).prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    g
}

/// "When this creature enters, mill four cards. When you do, return target
/// land card from your graveyard to the battlefield tapped." Two cards are
/// as many as possible (CR 701.17b): one trigger, which returns one of them.
#[test]
fn when_you_do_follows_a_partial_mill_once() {
    let mut g = witchstalker(2, false);
    let target = until_targets(&mut g);
    let milled = [Driver::object(&g, 4), Driver::object(&g, 5)];
    assert_eq!(zone(&g, 4), Zone::Graveyard { owner: PlayerId(0) });
    assert_eq!(zone(&g, 5), Zone::Graveyard { owner: PlayerId(0) });
    assert_eq!(target.objects_offered(), milled);
    checked(&g);
    assert_recoverable((&g).into());
    g.respond(target.player, target.id, target.pick_object(milled[0]))
        .unwrap();
    settle(&mut g);
    assert_eq!(deliveries(&g), 1);
    let returned = g.current(Driver::object(&g, 4)).unwrap();
    assert_eq!((returned.zone, returned.tapped), (Zone::Battlefield, true));
    assert_recoverable((&g).into());
}

/// An empty library mills no card: nothing was performed, so nothing
/// triggers (CR 603.12a, 701.17b).
#[test]
fn when_you_do_does_not_follow_a_mill_of_no_cards() {
    let mut g = witchstalker(0, false);
    no_reflexive_trigger(&mut g);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
}

/// Under Rest in Peace the milled cards are exiled instead. They were still
/// milled (CR 614.6, 701.17c), so the trigger fires, then leaves the stack
/// without a land card in the graveyard to target (CR 603.3d).
#[test]
fn when_you_do_follows_a_mill_replaced_into_exile() {
    let mut g = witchstalker(2, true);
    settle(&mut g);
    assert_eq!(zone(&g, 5), Zone::Exile);
    assert_eq!(zone(&g, 6), Zone::Exile);
    assert_eq!(deliveries(&g), 1);
    assert_recoverable((&g).into());
}

/// Villainous Syndication beside four Villains (Doombot Harbinger), with a
/// creature card in its controller's graveyard, under Rest in Peace when
/// `rip`. Four activations, each tapping a Villain, put the fourth plan
/// counter on it and return the game at the reflexive target.
fn syndication(rip: bool) -> (Game, Decision<Rules>) {
    let raws: &[&str] = if rip {
        &[VILLAINOUS_SYNDICATION, DOOMBOT_HARBINGER, RIP]
    } else {
        &[VILLAINOUS_SYNDICATION, DOOMBOT_HARBINGER]
    };
    let mut setup = board(raws, TurnStep::PrecombatMain).permanent_or_hand(
        "Villainous Syndication",
        0,
        0,
        false,
    );
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Doombot Harbinger", 0, 0, false);
    }
    setup = setup.card(
        "Grizzly Bears",
        0,
        0,
        Zone::Graveyard { owner: PlayerId(0) },
    );
    if rip {
        setup = setup.permanent_or_hand("Rest in Peace", 1, 1, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let syndication = Driver::object(&g, 0);
    for villain in 1..=4 {
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: syndication,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        let cost = Driver::request(&mut g, u64::MAX);
        let villain = Driver::object(&g, villain);
        g.respond(cost.player, cost.id, cost.pick_object(villain))
            .unwrap();
        if villain != Driver::object(&g, 4) {
            settle(&mut g);
        }
    }
    let target = until_targets(&mut g);
    (g, target)
}

/// "When the fourth plan counter is put on this enchantment, sacrifice it.
/// When you do, return target creature card from your graveyard to the
/// battlefield." Under Rest in Peace the Syndication is exiled instead; it
/// was still sacrificed (CR 614.6, 701.21a), so the trigger fires.
#[test]
fn when_you_do_follows_a_sacrifice_of_its_source_replaced_into_exile() {
    for rip in [false, true] {
        let (mut g, target) = syndication(rip);
        let bears = Driver::object(&g, 5);
        assert_eq!(target.objects_offered(), [bears]);
        assert_eq!(
            zone(&g, 0),
            if rip {
                Zone::Exile
            } else {
                Zone::Graveyard { owner: PlayerId(0) }
            }
        );
        checked(&g);
        assert_recoverable((&g).into());
        g.respond(target.player, target.id, target.pick_object(bears))
            .unwrap();
        settle(&mut g);
        assert_eq!(deliveries(&g), 1);
        assert_eq!(zone(&g, 5), Zone::Battlefield);
        assert_recoverable((&g).into());
    }
}

/// Doombot Harbinger: "When this creature dies, you may exile this card.
/// When you do, return target creature card from your graveyard to your
/// hand." Murdered, then exiled or left in the graveyard as its controller
/// chooses; the trigger follows only the exile (CR 603.12, 608.2c).
fn doombot(accept: bool) -> Game {
    let mut g = Game::with_trace(
        prepare(
            board_with(
                compiled(&[DOOMBOT_HARBINGER], false),
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Doombot Harbinger", 0, 0, false)
            .permanent_or_hand("Murder", 0, 0, true)
            .card(
                "Grizzly Bears",
                0,
                0,
                Zone::Graveyard { owner: PlayerId(0) },
            )
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let doombot = Driver::object(&g, 0);
    Driver::cast(&mut g, CardId(1));
    let d = Driver::request(&mut g, 1);
    Driver::answer(&mut g, 1, d.pick_object(doombot));
    Driver::pay(&mut g, &[3, 4, 5]);
    let choice = vocabulary::until_reason(&mut g, Reason::OptionalEffect);
    let flag = if accept { Flag::Accept } else { Flag::Decline };
    let answer = choice.pick_one(&Candidate::Flag { flag }).unwrap();
    g.respond(choice.player, choice.id, answer).unwrap();
    g
}

#[test]
fn when_you_do_follows_only_an_accepted_exile_of_the_dead_villain() {
    let mut g = doombot(true);
    let target = until_targets(&mut g);
    let bears = Driver::object(&g, 2);
    assert_eq!(target.objects_offered(), [bears]);
    assert_eq!(zone(&g, 0), Zone::Exile);
    assert_recoverable((&g).into());
    g.respond(target.player, target.id, target.pick_object(bears))
        .unwrap();
    settle(&mut g);
    assert_eq!(deliveries(&g), 1);
    assert_eq!(zone(&g, 2), Zone::Hand { owner: PlayerId(0) });
    assert_recoverable((&g).into());

    let mut g = doombot(false);
    no_reflexive_trigger(&mut g);
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: PlayerId(0) });
    assert_eq!(zone(&g, 2), Zone::Graveyard { owner: PlayerId(0) });
}

/// `game` restores after `edit` to its one pending resolution trigger row.
fn restores_with(game: &Game, edit: &dyn Fn(&mut serde_json::Value)) -> bool {
    let valid = game.snapshot().unwrap();
    let mut forged: serde_json::Value = mtg_contracts::strict_read(&valid).unwrap();
    let rows = forged["state"]["resolution_triggers"]
        .as_object_mut()
        .unwrap();
    assert_eq!(rows.len(), 1);
    edit(rows.values_mut().next().unwrap());
    let mut forged: mtg_core::Snapshot =
        mtg_contracts::strict_read(&serde_json::to_string(&forged).unwrap()).unwrap();
    forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
    Game::restore(
        game.prepared.as_ref().clone(),
        &serde_json::to_string(&forged).unwrap(),
    )
    .is_ok()
}

/// The pending trigger's evidence is its producer's first occurrence,
/// committed in the batch just before the trigger's, and carries a
/// movement exactly when the producer is a move (`Verb::Move`): another
/// batch, a mill with a movement or a move without one is refused.
#[test]
fn when_you_do_restore_refuses_forged_performed_evidence() {
    let mut mill = witchstalker(2, false);
    let _ = until_targets(&mut mill);
    let mut exile = doombot(true);
    let _ = until_targets(&mut exile);
    let movement = {
        let snapshot: serde_json::Value =
            mtg_contracts::strict_read(&exile.snapshot().unwrap()).unwrap();
        let row = snapshot["state"]["resolution_triggers"]
            .as_object()
            .unwrap()
            .values()
            .next()
            .unwrap()
            .clone();
        row["firing"]["witness"]["movement"].clone()
    };
    assert!(movement.is_object(), "{movement}");
    for game in [&mill, &exile] {
        assert!(restores_with(game, &|_| {}));
        assert!(!restores_with(game, &|row| {
            let batch = row["firing"]["occurrence"]["batch"].as_u64().unwrap();
            row["firing"]["occurrence"]["batch"] = (batch - 1).into();
        }));
    }
    assert!(!restores_with(&mill, &|row| {
        row["firing"]["witness"]["movement"] = movement.clone();
    }));
    assert!(!restores_with(&exile, &|row| {
        row["firing"]["witness"]["movement"] = serde_json::Value::Null;
    }));
}

const RIOT_CONTROL: &str = record!("a189e20f-1072-4608-9e50-da2a9d7a7ee3");

/// No lowered card has a damage producer yet: Elektra, Femme Fatale ("you
/// may have her deal 2 damage to you. When you do, ...") names its damage
/// source through the entering object and rejects as
/// `verb:create-reflexive-trigger:actor`. This derives the same producer,
/// "you may have this creature deal 2 damage to you", from the frozen
/// Primal Witchstalker by replacing its mill step, keeping its reflexive
/// body.
fn self_damaging_witchstalker() -> Definition {
    use mtg_contracts::kir::{Amount, Context, DamageTo, Node, PlayerExpr, Ref, Verb};
    let you = || PlayerExpr::you(Context::Triggered);
    let [mut definition] = compiled(&[PRIMAL_WITCHSTALKER], false).try_into().unwrap();
    let mill = serde_json::to_value(Node::Do(Verb::Mill {
        player: you(),
        amount: Amount::fixed(4),
    }))
    .unwrap();
    let damage = serde_json::to_value(Node::Optional {
        chooser: you(),
        node: Box::new(Node::Do(Verb::Damage {
            source: Ref::Source,
            to: DamageTo::Players { players: you() },
            amount: Amount::fixed(2),
        })),
    })
    .unwrap();
    fn replace(
        value: &mut serde_json::Value,
        from: &serde_json::Value,
        to: &serde_json::Value,
    ) -> usize {
        if value == from {
            *value = to.clone();
            return 1;
        }
        match value {
            serde_json::Value::Array(items) => items.iter_mut().map(|v| replace(v, from, to)).sum(),
            serde_json::Value::Object(map) => map.values_mut().map(|v| replace(v, from, to)).sum(),
            _ => 0,
        }
    }
    let mut value = serde_json::to_value(&definition).unwrap();
    assert_eq!(replace(&mut value, &mill, &damage), 1);
    definition = serde_json::from_value(value).unwrap();
    definition.source_labels = None;
    definition.capabilities = definition.requirements();
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    definition
}

/// The derived Witchstalker cast after Riot Control ("Prevent all damage
/// that would be dealt to you this turn") when `prevented`; its controller
/// accepts the damage when `accept`.
fn self_damage(prevented: bool, accept: bool) -> Game {
    let mut definitions = compiled(&[RIOT_CONTROL], false);
    definitions.push(self_damaging_witchstalker());
    let mut g = Game::with_trace(
        prepare(
            board_with(definitions, TurnStep::PrecombatMain)
                .permanent_or_hand("Primal Witchstalker", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Riot Control", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    if prevented {
        Driver::cast(&mut g, CardId(4));
        Driver::pay(&mut g, &[5, 6, 7]);
        settle(&mut g);
    }
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    let choice = vocabulary::until_reason(&mut g, Reason::OptionalEffect);
    let flag = if accept { Flag::Accept } else { Flag::Decline };
    let answer = choice.pick_one(&Candidate::Flag { flag }).unwrap();
    g.respond(choice.player, choice.id, answer).unwrap();
    g
}

/// Damage is performed when it is dealt (CR 120.4b): taken, the trigger
/// fires (and leaves the stack with no land card to target, CR 603.3d);
/// declined, or fully prevented (CR 615), nothing was dealt and nothing
/// triggers.
#[test]
fn when_you_do_follows_damage_only_when_it_is_dealt() {
    let mut g = self_damage(false, true);
    settle(&mut g);
    assert_eq!(life(&g, 0), 38.into());
    assert_eq!(deliveries(&g), 1);
    assert_recoverable((&g).into());
    for (prevented, accept) in [(false, false), (true, true)] {
        let mut g = self_damage(prevented, accept);
        no_reflexive_trigger(&mut g);
        assert_eq!(life(&g, 0), 40.into());
    }
}
