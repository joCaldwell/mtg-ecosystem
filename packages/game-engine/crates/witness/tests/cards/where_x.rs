//! CR 107.3, 608.2h: "where X is" binds the sentence's X, read once by the
//! step or payment that prints it, with that step's context. Amass reads it
//! as its counter count (CR 701.47a); "unless that player pays {X}" reads it
//! as the payment's generic mana (CR 118.12a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Amount, Node, Ref, ResolutionCost, Stat};
use mtg_core::testkit::*;
use mtg_witness::record;

const INVADE_THE_CITY: &str = record!("583a4744-89fb-4bd6-8d4c-c3d845e2e19c");
const ESPER_SENTINEL: &str = record!("5def9f38-0a0b-4e8d-9f9d-29dcb46520b4");
const ESSENCE_PULSE: &str = record!("0d4bd5e0-8346-4025-8694-d2e1897ee0c2");
const PAINFUL_TRUTHS: &str = record!("58a2d15f-1b4b-4303-b524-8cc0d1b3e7d2");
const OBUUN: &str = record!("28fcf855-6372-4d6b-b3fd-76f85247f309");
const BONEHOARD: &str = record!("83c69c05-173d-4c1b-9541-1dde474fef5f");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

/// Resolve the stack, choosing the one Army amass offers (CR 701.47a).
fn resolve(g: &mut Game) {
    g.resolve_with(|g, d| {
        assert_eq!(d.reason, Reason::ResolveObjectChoice, "{d:?}");
        let offered = d.objects_offered();
        assert_eq!(offered.len(), 1, "one Army is offered");
        g.checked_recoverable();
        d.pick_object(offered[0])
    });
    g.checked_recoverable();
}

/// The generic mana the pending payment asks for.
fn offered_generic(g: &mut Game) -> Quantity {
    let d = g.req();
    let Shape::Pay { cost, .. } = &d.shape else {
        panic!("a payment: {d:?}");
    };
    assert!(cost.colored.is_empty(), "{cost:?}");
    cost.generic.clone()
}

/// The tokens of `subtype` on the battlefield, by object.
fn tokens(g: &Game, subtype: &str) -> Vec<ObjectId> {
    (0..4)
        .flat_map(|seat| g.tokens(seat, None))
        .filter(|id| g.characteristics(*id).unwrap().has_subtype(subtype))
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
        let mut b = mtg_witness::board(&[INVADE_THE_CITY])
            .hand(0, "Invade the City")
            .battlefield(0, "Island")
            .battlefield(0, "Mountain")
            .battlefield(0, "Island")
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
        let mut g = (b)
            .libraries("Island", 6)
            .seed([37; 32])
            .game(TraceMode::Detailed);
        g.play_spell(0).pay(&[1, 2, 3]).to_priority();
        g.checked_recoverable();
        resolve(&mut g);
        assert_eq!(g.card_zone(0).unwrap(), graveyard(0));
        assert_eq!(g.state.rules.tokens.len(), 1, "amass created one Army");
        let armies = tokens(&g, "Army");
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
    let definition = mtg_witness::lower(ESPER_SENTINEL);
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
    let mut g = mtg_witness::board(&[ESPER_SENTINEL])
        .battlefield(1, "Esper Sentinel")
        .hand(0, "Lightning Bolt")
        .hand(0, "Unsummon")
        .battlefield(0, "Mountain")
        .battlefield(0, "Island")
        .battlefield(0, "Island")
        .libraries("Island", 6)
        .seed([37; 32])
        .game(TraceMode::Detailed);
    let sentinel = g.obj(0);
    Driver::cast(&mut g, CardId(1));
    let d = g.req();
    let answer = d.pick_one(&Candidate::Player { player: P1 }).unwrap();
    g.reply(&d, answer);
    Driver::pay(&mut g, &[3]);
    assert_eq!(g.state.rules.stack.len(), 2);
    // P0 holds priority: a second noncreature spell does not trigger.
    g.play_spell(2).target_obj(sentinel).pay(&[4]).to_priority();
    assert_eq!(g.state.rules.stack.len(), 3);
    let d = g.next_choice();
    assert_eq!(
        (d.player, &d.reason),
        (P0, &Reason::OptionalEffect),
        "{d:?}"
    );
    assert_eq!(g.card_zone(0).unwrap(), Zone::Hand { owner: P1 });
    let hand = g.hand_cards(P1.0).len();
    g.checked_recoverable();
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
    )
    .unwrap();
    assert_eq!(offered_generic(&mut g), Quantity::from(1));
    Driver::pay(&mut g, &[5]);
    let after = g.pass_until(|g, d| d.reason != Reason::Priority || g.state.rules.stack.is_empty());
    assert_eq!(after.reason, Reason::Priority, "{after:?}");
    g.checked_recoverable();
    assert_eq!(
        g.hand_cards(P1.0).len(),
        hand,
        "P0 paid, so P1 does not draw"
    );
}

/// Pass (targeting `target`) until the stack settles in `step`.
fn settle_in(g: &mut Game, target: ObjectId, step: TurnStep) {
    loop {
        let d = g.req();
        let rules = &g.state.rules;
        if d.reason == Reason::Priority
            && rules.turn.step == step
            && rules.stack.is_empty()
            && rules.pending_triggers.is_empty()
        {
            return g.checked_recoverable();
        }
        let answer = match d.reason {
            Reason::Targets { .. } => {
                d.entity_targets(vec![TargetEntity::Object { object: target }])
            }
            _ => default_answer(&d),
        };
        g.reply(&d, answer);
    }
}

/// X from colours spent (Painful Truths), creature cards in graveyards
/// (Bonehoard), the source's power (Obuun) and life gained (Essence Pulse).
#[test]
fn x_binds_history_and_source_amounts() {
    let b = mtg_witness::board(&[PAINFUL_TRUTHS, BONEHOARD, ESSENCE_PULSE, OBUUN])
        .life(P0, 20.into())
        .hand(0, "Painful Truths")
        .hand(0, "Bonehoard")
        .hand(0, "Essence Pulse")
        .battlefield(0, "Obuun, Mul Daya Ancestor")
        .battlefield(0, "Forest")
        .battlefield(0, "Island")
        .battlefield(0, "Island");
    let b = (7..16).fold(b, |b, _| b.battlefield(0, "Swamp"));
    let b = b.battlefield(1, "Grizzly Bears");
    let mut g = (b.card("Grizzly Bears", 1, 1, Zone::Graveyard { owner: P1 }))
        .libraries("Island", 6)
        .seed([37; 32])
        .game(TraceMode::Detailed);
    let forest = g.obj(4);
    for (card, lands, step) in [
        (0, &[7, 5, 6][..], TurnStep::PrecombatMain),
        (1, &[8, 9, 10, 11], TurnStep::PrecombatMain),
    ] {
        g.play_spell(card).pay(lands).to_priority();
        settle_in(&mut g, forest, step);
    }
    assert_eq!(g.hand_cards(P0.0).len(), 3);
    assert_eq!(g.state.rules.players[0].life, Quantity::from(18));
    let [germ] = tokens(&g, "Germ")[..] else {
        panic!("one Germ")
    };
    assert_eq!(g.characteristics(germ).unwrap().power, Some(1.into()));
    settle_in(&mut g, forest, TurnStep::BeginningCombat);
    assert_eq!(g.characteristics(forest).unwrap().power, Some(3.into()));
    settle_in(&mut g, forest, TurnStep::PostcombatMain);
    g.play_spell(2).pay(&[12, 13, 14, 15]).to_priority();
    settle_in(&mut g, forest, TurnStep::PostcombatMain);
    assert_eq!(g.state.rules.players[0].life, Quantity::from(20));
    assert_eq!(g.card_zone(16).unwrap(), Zone::Graveyard { owner: P1 });
    assert!(tokens(&g, "Germ").is_empty());
}
