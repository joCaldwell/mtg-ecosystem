//! Cast-trigger keywords a permanent's static gives to spells: The First
//! Sliver, Imoti, Prismari, Quandrix, Maelstrom Nexus and Wild-Magic
//! Sorcerer from exact current-cut source. An ordinal grant counts every
//! spell its caster cast this turn up to and including this one, including
//! spells cast before the grantor was on the battlefield. A
//! matching spell you cast has the keyword on the stack (CR 113.10, 611.3a),
//! so its own cast trigger fires (CR 601.2i, 702.40a, 702.85a); each grant
//! and the printed instance trigger separately (CR 702.85c). A trigger that
//! has triggered is independent of its grantor (CR 113.7a). Pinned CR
//! 113.7a, 113.10, 202.3e, 601.2i, 611.3a, 702.40a, 702.85a, 702.85c:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::Tiers;
use mtg_core::testkit::*;
use mtg_witness::record as r7;
use mtg_witness::{check, exec, setup};

/// "Cascade. Sliver spells you cast have cascade."
const FIRST_SLIVER: &str = r7!("55e4d4b2-1bd8-4c29-a21a-c014a974b715");
/// "Cascade. Spells you cast with mana value 6 or greater have cascade."
const IMOTI: &str = r7!("eca32dcd-6845-433e-a631-ed1f0ee78f25");
/// "Flying. Ward—Pay 5 life. Instant and sorcery spells you cast have
/// storm."
const PRISMARI: &str = r7!("258f5045-3aa7-4b95-a15f-3172577294a8");
/// "Flying, trample. Cascade. Instant and sorcery spells you cast from your
/// hand have cascade."
const QUANDRIX: &str = r7!("2cbccc46-bdef-4dfb-90a4-0278c5c8488a");
/// "Draw X cards."
const MIND_SPRING: &str = r7!("3428287b-cfd5-45bc-b5f9-1e3f5a425a68");
/// Sliver: "All Sliver creatures get +1/+1."
const MUSCLE_SLIVER: &str = r7!("06e0459f-d691-4470-884a-27c09b6612d2");
/// "The first spell you cast each turn has cascade."
const MAELSTROM_NEXUS: &str = r7!("b1c346a4-fc9b-474a-9d51-cac168e363fa");
/// "The first spell you cast from exile each turn has cascade."
const WILD_MAGIC_SORCERER: &str = r7!("a450ef56-8511-43e0-bdca-0c25f54ba338");
/// "Sacrifice a creature: Add {C}{C}."
const ASHNODS_ALTAR: &str = r7!("4d18bcba-a346-445e-a182-6cc30b7e066d");
/// "Cascade."
const BLOODBRAID_ELF: &str = r7!("3f0c9466-5ab9-4205-a84f-b4b27b5a678e");
/// "Trample. Whenever Yidris deals combat damage to a player, as you cast
/// spells from your hand this turn, they gain cascade."
const YIDRIS: &str = r7!("9efe8aff-9a7d-4397-b5fd-c1a0fad7c15f");
/// "Creatures you control have double strike and lifelink."
const TRUE_CONVICTION: &str = r7!("fc299c1c-50f3-492a-b6b8-a3664bb72ab7");
/// "Gift of Chaos — {3}, {T}: The next noncreature spell you cast this
/// turn has cascade."
const DARK_APOSTLE: &str = r7!("8a446307-d9ff-4854-90e6-9cdff5b77aa6");
/// "Flash. When this creature enters, if you cast it, the next instant or
/// sorcery spell you cast this turn has storm."
const CRACKLING_SPELLSLINGER: &str = r7!("ed7ba558-5341-4c7b-a9c5-b382dee88a13");
/// "Counter target spell."
const COUNTERSPELL: &str = r7!("cc187110-1148-4090-bbb8-e205694a39f5");
/// "The next creature spell you cast this turn can't be countered. Draw a
/// card."
const INSIST: &str = r7!("518684d9-467a-4936-a3d9-17d23db4622c");
/// "The next instant or sorcery spell you cast this turn can't be
/// countered. Draw a card."
const OVERMASTER: &str = r7!("acc842a4-26e8-435a-b717-c1043b581ff8");
/// "... {U}, {T}: The next spell you cast this turn can't be countered."
const MISTRISE_VILLAGE: &str = r7!("339f5334-b65a-445a-a016-20e997e0b4bb");
/// "Counter target spell. Its controller can't cast spells this turn."
const RENDER_SILENT: &str = r7!("3966bd03-a98e-43b6-a0c0-10d4d81c173c");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const MODES: [TraceMode; 4] = [
    TraceMode::Off,
    TraceMode::Compact,
    TraceMode::Stream,
    TraceMode::Detailed,
];

fn replay_modes(modes: &[TraceMode]) -> impl Iterator<Item = (TraceMode, u64)> + '_ {
    modes
        .iter()
        .flat_map(|&mode| [1, u64::MAX].map(|quantum| (mode, quantum)))
}

fn game(board: &str, mode: TraceMode) -> Game {
    let grantors = [
        FIRST_SLIVER,
        IMOTI,
        PRISMARI,
        QUANDRIX,
        MAELSTROM_NEXUS,
        WILD_MAGIC_SORCERER,
        YIDRIS,
        DARK_APOSTLE,
        CRACKLING_SPELLSLINGER,
        INSIST,
        OVERMASTER,
        MISTRISE_VILLAGE,
    ];
    let other_cards = [
        MIND_SPRING,
        MUSCLE_SLIVER,
        ASHNODS_ALTAR,
        BLOODBRAID_ELF,
        TRUE_CONVICTION,
        COUNTERSPELL,
        RENDER_SILENT,
    ];
    for raw in grantors {
        mtg_witness::lower_tiers(raw, Tiers::EXECUTES);
    }
    let records: Vec<_> = grantors.into_iter().chain(other_cards).collect();
    setup(
        &records,
        &format!("any; seed=17; unstarted; trace={mode:?}; {board}; libs Island*12"),
    )
}

/// The triggered abilities on the stack, bottom first: the grantor's card
/// for a granted one, the installing effect's source card for one a
/// resolved effect grants, `None` for a printed one.
fn triggers(g: &Game) -> Vec<Option<CardId>> {
    g.state
        .rules
        .stack
        .iter()
        .filter_map(|e| match &e.kind {
            StackKind::Triggered { ability, .. } => Some(match ability {
                EffectiveTriggerAbility::Granted { grant, .. } => match grant {
                    mtg_core::GrantedAbilityId::Effect {
                        effect: mtg_core::EffectKey::Resolved { id },
                        ..
                    } => Some(
                        g.state
                            .rules
                            .effects
                            .iter()
                            .find(|e| e.id == *id)
                            .expect("a live installing effect")
                            .origin
                            .source
                            .card,
                    ),
                    grant => grant.grantor().map(|g| g.card),
                },
                EffectiveTriggerAbility::Intrinsic { .. } => None,
                other => panic!("unexpected trigger {other:?}"),
            }),
            _ => None,
        })
        .collect()
}

/// Request at `quantum` until priority with the cast triggers on the
/// stack; replay is checked there.
fn at_priority(g: &mut Game, quantum: u64) {
    let mut d = Driver::request(g, quantum);
    if d.reason == Reason::OrderTriggers {
        let order = (0..u32::try_from(d.candidates.len()).unwrap()).collect();
        g.reply(&d, Answer::Order { order });
        d = Driver::request(g, quantum);
    }
    assert_eq!(d.reason, Reason::Priority, "{d:?}");
    g.checked_recoverable();
}

/// Pass until the stack is empty, answering a cascade offer with Decline
/// and a storm copy's new target with seat 2.
fn settle(g: &mut Game, quantum: u64) {
    for _ in 0..64 {
        let d = Driver::request(g, quantum);
        match &d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => {
                g.checked_recoverable();
                return;
            }
            Reason::Priority => Driver::pass(g),
            Reason::OptionalEffect => {
                let a = d
                    .pick_one(&Candidate::Flag {
                        flag: Flag::Decline,
                    })
                    .unwrap();
                g.reply(&d, a);
            }
            Reason::ResolveEntityChoice => {
                let a = d
                    .pick_one(&Candidate::Player { player: P2 })
                    .unwrap_or_else(|e| panic!("{e}: {d:?}"));
                g.reply(&d, a);
            }
            other => panic!("unexpected decision {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

fn bolt(g: &mut Game, card: u32, land: u32) {
    exec(g, &format!("play {card} t=p1 pay={land} prio"));
}

fn mind_spring(g: &mut Game, card: u32, x: i64, lands: &[u32]) {
    g.play_spell(card).quantum(1).x(x).pay(lands).to_priority();
}

// Sliver subtype and first-spell ordinal are separate filters.
#[test]
fn subtype_and_first_spell_cascade_filters() {
    for (board, first, later, expected) in [
        (
            "0B The First Sliver; 0H Muscle Sliver; 0H Grizzly Bears; 0B Forest*4; 0L Lightning Bolt",
            "cast 1; pay 3,4",
            "cast 2; pay 5,6",
            "zone 1=B",
        ),
        (
            "0B Maelstrom Nexus; 0H Grizzly Bears*2; 0B Forest*4; 0L Lightning Bolt",
            "cast 1; pay 3,4",
            "cast 2; pay 5,6",
            "zone 1=B",
        ),
    ] {
        for (mode, quantum) in replay_modes(&MODES) {
            let mut g = game(board, mode);
            exec(&mut g, first);
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), [Some(CardId(0))]);
            settle(&mut g, quantum);
            check(&g, expected);
            assert_ne!(
                g.card_zone(7),
                Some(Zone::Exile),
                "the declined Bolt returns"
            );
            exec(&mut g, later);
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), []);
            settle(&mut g, quantum);
        }
    }
}

/// A grant must apply to both the caster and the spell (CR 702.40a, 702.85a).
#[test]
fn cast_keyword_grants_respect_controller_and_spell_filters() {
    for (grantor, controller, spell) in [
        ("The First Sliver", 1, "Muscle Sliver"),
        ("Prismari, the Inspiration", 0, "Grizzly Bears"),
    ] {
        let mut g = game(
            &format!("{controller}B {grantor}; 0H {spell}; 0B Forest*2"),
            TraceMode::Detailed,
        );
        exec(&mut g, "play 1 pay=2,3 prio");
        at_priority(&mut g, u64::MAX);
        assert_eq!(triggers(&g), [], "{grantor} and {spell}");
    }
}

/// Imoti grants cascade to a spell with mana value 6 or greater, read from
/// the spell on the stack with X announced (CR 202.3e): Mind Spring with
/// X = 4 cascades, with X = 3 it does not. Quandrix also grants cascade to
/// a sorcery cast from hand, so the X = 4 Mind Spring has two triggers,
/// one per grantor (CR 702.85c).
#[test]
fn imoti_reads_the_spells_mana_value_and_two_grantors_trigger_twice() {
    for (mode, quantum) in replay_modes(&MODES) {
        let mut g = game(
            "0B Imoti, Celebrant of Bounty; 0H Mind Spring*2; 0B Quandrix, the Proof; 0B Island*11",
            mode,
        );
        mind_spring(&mut g, 1, 4, &[4, 5, 6, 7, 8, 9]);
        at_priority(&mut g, quantum);
        let mut stacked = triggers(&g);
        stacked.sort();
        assert_eq!(stacked, [Some(CardId(0)), Some(CardId(3))]);
        settle(&mut g, quantum);
        mind_spring(&mut g, 2, 3, &[10, 11, 12, 13, 14]);
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), [Some(CardId(3))], "only Quandrix");
        settle(&mut g, quantum);
    }
}

/// Prismari gives instants storm: the first Lightning Bolt this turn has
/// nothing to copy, the second is copied once and the copy is aimed at
/// seat 2. The copy is not cast, so it neither storms nor is counted (CR
/// 702.40a, 707.10).
#[test]
fn prismari_gives_instants_storm() {
    for (mode, quantum) in replay_modes(&MODES) {
        let mut g = game(
            "0B Prismari, the Inspiration; 0H Lightning Bolt*2; 0B Mountain*2",
            mode,
        );
        let start = [g.life(1), g.life(2)];
        bolt(&mut g, 1, 3);
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), [Some(CardId(0))]);
        settle(&mut g, quantum);
        bolt(&mut g, 2, 4);
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), [Some(CardId(0))]);
        settle(&mut g, quantum);
        let [mut one, mut two] = start;
        one.subtract(&6.into());
        two.subtract(&3.into());
        assert_eq!([g.life(1), g.life(2)], [one, two]);
    }
}

/// The granted cascade is on the stack when Unsummon returns The First
/// Sliver; the trigger still resolves and finds the Bolt (CR 113.7a).
#[test]
fn a_granted_trigger_outlives_its_grantor() {
    let mut g = game(
        "0B The First Sliver; 0H Muscle Sliver; 0H Unsummon; 0B Forest*2; 0B Island; 0L Lightning Bolt",
        TraceMode::Detailed,
    );
    exec(&mut g, "cast 1; pay 3,4");
    at_priority(&mut g, u64::MAX);
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    let sliver = g.obj(0);
    exec(&mut g, "cast 2");
    let d = Driver::request(&mut g, 1);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    g.reply(&d, d.targets(vec![sliver]));
    exec(&mut g, "pay 5");
    for _ in 0..8 {
        if g.card_zone(0).unwrap() == (Zone::Hand { owner: P0 }) {
            break;
        }
        assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
        exec(&mut g, "pass");
    }
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    check(&g, "zone 0=H0");
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    g.checked_recoverable();
    let d = loop {
        let d = Driver::request(&mut g, 1);
        if d.reason != Reason::Priority {
            break d;
        }
        exec(&mut g, "pass");
    };
    assert_eq!(
        (d.player, &d.reason),
        (P0, &Reason::OptionalEffect),
        "{d:?}"
    );
    check(&g, "zone 6=E");
    g.checked_recoverable();
}

/// Pass priority until `holder` has it on an empty stack in `owner`'s
/// `step`, declaring no attackers or blockers.
fn at(g: &mut Game, holder: PlayerId, owner: PlayerId, step: TurnStep) {
    for _ in 0..512 {
        let d = g.req();
        if d.reason == Reason::Priority
            && d.player == holder
            && g.state.rules.turn_owner == owner
            && g.state.rules.turn.step == step
            && g.state.rules.stack.is_empty()
        {
            g.checked_recoverable();
            return;
        }
        let answer = match d.reason {
            Reason::Priority => default_answer(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.reply(&d, answer);
    }
    panic!("never reached {owner:?} {step:?}");
}

/// Pass priority until a cascade offers exactly `card`, then cast it; a
/// Bolt is aimed at seat 1, and the free payment finishes.
fn cascade_into(g: &mut Game, quantum: u64, card: u32) {
    let d = loop {
        let d = Driver::request(g, quantum);
        if d.reason != Reason::Priority {
            break d;
        }
        exec(g, "pass");
    };
    assert_eq!(
        (d.player, &d.reason),
        (P0, &Reason::OptionalEffect),
        "{d:?}"
    );
    g.checked_recoverable();
    let a = d
        .pick_one(&Candidate::Action {
            action: Action::Cast { card: g.obj(card) },
        })
        .unwrap();
    g.reply(&d, a);
    let d = Driver::request(g, quantum);
    if matches!(d.reason, Reason::Targets { .. }) {
        let a = d.entity_targets(vec![TargetEntity::Player { player: P1 }]);
        g.reply(&d, a);
    }
    exec(g, "pay -");
}

/// Maelstrom Nexus's own cast happens before it is on the battlefield and
/// still counts, so Grizzly Bears, cast after it lands, is not the first
/// spell this turn and has no cascade; a count from the Nexus's arrival
/// would give the Bears cascade. A Lightning Bolt cast first adds one more
/// pre-arrival cast and itself has no grantor.
#[test]
fn spells_cast_before_the_nexus_count_toward_its_ordinal() {
    for (bolt_first, mode) in [true, false]
        .into_iter()
        .flat_map(|b| MODES.map(|m| (b, m)))
    {
        for quantum in [1, u64::MAX] {
            let mut g = game(
                "0H Maelstrom Nexus; 0H Lightning Bolt; 0H Grizzly Bears; 0B Plains; 0B Island; 0B Swamp; 0B Mountain; 0B Forest; 0B Mountain; 0B Forest*2",
                mode,
            );
            if bolt_first {
                bolt(&mut g, 1, 8);
                at_priority(&mut g, quantum);
                assert_eq!(triggers(&g), []);
                settle(&mut g, quantum);
            }
            exec(&mut g, "cast 0; pay 3,4,5,6,7");
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), [], "the Nexus is not yet a grantor");
            settle(&mut g, quantum);
            check(&g, "zone 0=B");
            exec(&mut g, "cast 2; pay 9,10");
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), []);
            settle(&mut g, quantum);
        }
    }
}

/// "Each turn": after the first spell of seat 0's own turn cascades, seat
/// 0's Lightning Bolt in seat 1's upkeep is again its first spell that
/// turn and cascades.
#[test]
fn the_nexus_ordinal_restarts_in_an_opponents_turn() {
    for (mode, quantum) in replay_modes(&MODES) {
        let mut g = game(
            "0B Maelstrom Nexus; 0H Grizzly Bears; 0H Lightning Bolt; 0B Forest*2; 0B Mountain",
            mode,
        );
        exec(&mut g, "cast 1; pay 3,4");
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), [Some(CardId(0))]);
        settle(&mut g, quantum);
        at(&mut g, P0, P1, TurnStep::Upkeep);
        bolt(&mut g, 2, 5);
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), [Some(CardId(0))]);
        settle(&mut g, quantum);
    }
}

/// Each printed and granted instance triggers separately (CR 702.85c).
/// The First Sliver on the stack cannot give itself another instance.
#[test]
fn printed_cascade_triggers_with_each_battlefield_grant() {
    for (board, script, expected, resolve) in [
        (
            "0B Maelstrom Nexus*2; 0H Bloodbraid Elf; 0B Mountain*2; 0B Forest*2",
            "play 2 pay=3,4,5,6 prio",
            &[None, Some(CardId(0)), Some(CardId(1))][..],
            true,
        ),
        (
            "0B The First Sliver; 0H The First Sliver; 0B Plains; 0B Island; 0B Swamp; 0B Mountain; 0B Forest",
            "play 1 pay=2,3,4,5,6 prio",
            &[None, Some(CardId(0))][..],
            false,
        ),
    ] {
        let mut g = game(board, TraceMode::Detailed);
        exec(&mut g, script);
        let mut stacked = triggers(&g);
        stacked.sort();
        assert_eq!(stacked, expected);
        if resolve {
            settle(&mut g, u64::MAX);
        }
    }
}

/// 0 Wild-Magic Sorcerer, 1 Bloodbraid Elf in hand, 2-5 lands; Grizzly
/// Bears (6) then Lightning Bolt (7) top the library. The Elf, cast from
/// hand, has only its printed cascade, which casts the Bears from exile:
/// the first spell cast from exile this turn, so it has cascade and casts
/// the Bolt from exile, the second, which has none. The Bolt hits seat 1.
#[test]
fn wild_magic_sorcerer_gives_only_the_first_exile_cast_cascade() {
    for (mode, quantum) in replay_modes(&MODES) {
        let mut g = game(
            "0B Wild-Magic Sorcerer; 0H Bloodbraid Elf; 0B Mountain*2; 0B Forest*2; 0L Grizzly Bears; 0L Lightning Bolt",
            mode,
        );
        let mut expected = g.life(1);
        expected.subtract(&3.into());
        exec(&mut g, "cast 1; pay 2,3,4,5");
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), [None]);
        cascade_into(&mut g, quantum, 6);
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), [Some(CardId(0))]);
        cascade_into(&mut g, quantum, 7);
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), []);
        settle(&mut g, quantum);
        assert_eq!(g.life(1), expected);
        check(&g, "zone 6=B");
    }
}

/// 0 Imoti, 1 Ashnod's Altar, 2 Grizzly Bears, 3 Mind Spring in hand, 4-7
/// Islands. Mind Spring with X = 4 (mana value 6) is paid partly by
/// sacrificing a creature to the Altar. Sacrificing Imoti during payment
/// leaves no grantor when the spell becomes cast (CR 601.2i), so it has no
/// cascade; sacrificing the Bears instead keeps Imoti's grant.
#[test]
fn a_grantor_sacrificed_as_a_cost_grants_nothing() {
    for (victim, expected) in [(0, vec![]), (2, vec![Some(CardId(0))])] {
        for (mode, quantum) in replay_modes(&MODES) {
            let mut g = game(
                "0B Imoti, Celebrant of Bounty; 0B Ashnod's Altar; 0B Grizzly Bears; 0H Mind Spring; 0B Island*4",
                mode,
            );
            exec(&mut g, "cast 3");
            assert_eq!(Driver::request(&mut g, 1).reason, Reason::AnnounceX);
            Driver::answer(&mut g, 1, Answer::Number { value: 4.into() });
            let d = g.req();
            let altar = g.obj(1);
            let source = d
                .index(&Candidate::Action {
                    action: Action::ActivateMana { object: altar },
                })
                .unwrap();
            Driver::answer(
                &mut g,
                u64::MAX,
                Answer::Pay {
                    pay: PayAnswer::Activate { source },
                },
            );
            assert_eq!(
                Driver::request(&mut g, quantum).reason,
                Reason::SacrificeCost
            );
            g.checked_recoverable();
            let sacrificed = g.obj(victim);
            Driver::pick_object(&mut g, sacrificed);
            exec(&mut g, "pay 4,5,6,7");
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), expected);
            assert_eq!(g.card_zone(victim).unwrap(), Zone::Graveyard { owner: P0 });
            settle(&mut g, quantum);
        }
    }
}

/// Attack seat 1 with Yidris (card 0) unblocked and stop at priority with
/// its combat-damage trigger on the stack.
fn yidris_hits(g: &mut Game, quantum: u64) {
    let yidris = g.obj(0);
    for _ in 0..64 {
        let d = Driver::request(g, quantum);
        let answer = match d.reason {
            Reason::Attackers => d.attack(vec![(yidris, P1)]),
            Reason::Blockers => d.block(vec![]),
            Reason::Priority if !g.state.rules.stack.is_empty() => {
                assert_eq!(triggers(g), [None], "Yidris's printed trigger");
                g.checked_recoverable();
                return;
            }
            Reason::Priority => default_answer(&d),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.reply(&d, answer);
    }
    panic!("Yidris never dealt combat damage");
}

/// 0 Yidris, 1 Grizzly Bears and 2 Lightning Bolt in hand, 3-4 Forests, 5
/// Mountain; Lightning Bolt (6) tops the library. After Yidris's trigger
/// resolves, the Bears cast from hand cascades into the library Bolt, which
/// is cast from exile and has none (CR 702.85a). With `respond`, the hand
/// Bolt is cast while the trigger is on the stack, before the effect began,
/// and has no cascade (CR 611.2a). Otherwise it is cast in seat 1's upkeep,
/// after the effect ended (CR 514.2), and has none either.
#[test]
fn yidris_gives_spells_from_hand_cascade_after_its_trigger_this_turn() {
    assert!(
        mtg_witness::lower(YIDRIS)
            .capabilities
            .contains(&Capability::CastTriggerV1)
    );
    for respond in [true, false] {
        for (mode, quantum) in replay_modes(&MODES) {
            let mut g = game(
                "0B Yidris, Maelstrom Wielder; 0H Grizzly Bears; 0H Lightning Bolt; 0B Forest*2; 0B Mountain; 0L Lightning Bolt",
                mode,
            );
            yidris_hits(&mut g, quantum);
            if respond {
                bolt(&mut g, 2, 5);
                at_priority(&mut g, quantum);
                assert_eq!(triggers(&g), [None], "only Yidris's trigger");
            }
            settle(&mut g, quantum);
            at(&mut g, P0, P0, TurnStep::PostcombatMain);
            exec(&mut g, "cast 1; pay 3,4");
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), [Some(CardId(0))]);
            cascade_into(&mut g, quantum, 6);
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), [], "cast from exile");
            settle(&mut g, quantum);
            check(&g, "zone 1=B");
            if !respond {
                at(&mut g, P0, P1, TurnStep::Upkeep);
                assert!(g.state.rules.effects.is_empty(), "the effect ended");
                bolt(&mut g, 2, 5);
                at_priority(&mut g, quantum);
                assert_eq!(triggers(&g), []);
                settle(&mut g, quantum);
            }
        }
    }
}

/// True Conviction gives Yidris double strike, so it deals combat damage
/// in both damage steps and its trigger resolves twice: Grizzly Bears cast
/// from hand then has two cascade triggers (CR 702.85c).
#[test]
fn two_yidris_resolutions_give_two_cascades() {
    for (mode, quantum) in replay_modes(&MODES) {
        let mut g = game(
            "0B Yidris, Maelstrom Wielder; 0B True Conviction; 0H Grizzly Bears; 0B Forest*2",
            mode,
        );
        yidris_hits(&mut g, quantum);
        settle(&mut g, quantum);
        yidris_hits(&mut g, quantum);
        settle(&mut g, quantum);
        at(&mut g, P0, P0, TurnStep::PostcombatMain);
        exec(&mut g, "cast 2; pay 3,4");
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), [Some(CardId(0)), Some(CardId(0))]);
        settle(&mut g, quantum);
    }
}

/// 0 Yidris, 1 Grizzly Bears and 2 Unsummon in hand, 3-4 Forests, 5
/// Island; Lightning Bolt (6) tops the library. Unsummon returns Yidris
/// after its trigger resolved; the effect lasts (CR 611.2a), so the Bears
/// still cascade. The trigger names as its installer the handle Yidris had
/// when its own trigger was announced, which the effect kept, and the
/// Effects tab shows the grant.
#[test]
fn yidris_leaving_keeps_the_grant_and_its_installer() {
    for (mode, quantum) in replay_modes(&MODES) {
        let mut g = game(
            "0B Yidris, Maelstrom Wielder; 0H Grizzly Bears; 0H Unsummon; 0B Forest*2; 0B Island; 0L Lightning Bolt",
            mode,
        );
        yidris_hits(&mut g, quantum);
        let announced = [P0, P1].map(|seat| {
            let o = g.observe_seat(seat.0);
            let triggered = o.view.stack[0].triggered.clone().unwrap();
            triggered.source.unwrap().announced
        });
        settle(&mut g, quantum);
        let yidris = g.obj(0);
        exec(&mut g, "cast 2");
        let d = Driver::request(&mut g, 1);
        assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
        g.reply(&d, d.targets(vec![yidris]));
        exec(&mut g, "pay 5");
        settle(&mut g, quantum);
        check(&g, "zone 0=H0");
        at(&mut g, P0, P0, TurnStep::PostcombatMain);
        exec(&mut g, "cast 1; pay 3,4");
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), [Some(CardId(0))]);
        for (seat, handle) in [P0, P1].into_iter().zip(announced) {
            let o = g.observe_seat(seat.0);
            let triggered = o.view.stack[1].triggered.clone().unwrap();
            assert!(
                matches!(
                    &triggered.ability,
                    VisibleTriggerAbility::Granted {
                        grant: mtg_core::GrantedAbilityId::Effect { change: 0, .. },
                        installer: Some(installer),
                    } if *installer == handle
                ),
                "{:?}",
                triggered.ability
            );
            assert!(
                o.view.effects.iter().any(|e| matches!(
                    e,
                    VisibleEffect::SpellRule {
                        caster: P0,
                        next: false,
                        ..
                    }
                )),
                "{:?}",
                o.view.effects
            );
        }
        cascade_into(&mut g, quantum, 6);
        settle(&mut g, quantum);
    }
}

/// The unspent "next spell" rules seat `seat` sees, by installing card.
fn waiting_rules(g: &Game, seat: PlayerId) -> usize {
    g.observe_seat(seat.0)
        .view
        .effects
        .iter()
        .filter(|e| matches!(e, VisibleEffect::SpellRule { next: true, .. }))
        .count()
}

/// CR 611.2f, 601.2a: a "next spell" rule waits for the first matching
/// spell its caster puts on the stack and gives only that spell its cast
/// trigger. Rows:
/// - Dark Apostle (0, 1; Grizzly Bears 2, Bolts 3-4 in hand, Mountains
///   5-12, Forest 13). A Bolt whose cast is reversed for want of mana
///   leaves the rule waiting (CR 734.1); Grizzly Bears doesn't match
///   "noncreature" and leaves both rules; the next Bolt spends both and
///   has two cascades (CR 702.85c); the Bolt after it has none.
/// - Crackling Spellslinger (0; Bolts 1-2 in hand, Mountains 3-9; seat 1's
///   Counterspell 10 and Islands 11-12). Its rule begins while a Bolt is
///   already on the stack, so that Bolt has no storm; the next Bolt does.
///   Countered, it leaves its storm trigger, which still resolves (CR
///   113.7a) and copies it twice; the copies have none (CR 707.10).
#[test]
fn the_next_spell_rule_waits_for_its_own_spell() {
    for (mode, quantum) in replay_modes(&[TraceMode::Off, TraceMode::Detailed]) {
        let mut g = game(
            "0B Dark Apostle*2; 0H Grizzly Bears; 0H Lightning Bolt*2; 0B Mountain*8; 0B Forest; 0L Lightning Bolt",
            mode,
        );
        exec(&mut g, "use 0 pay=5,6,7 prio");
        settle(&mut g, quantum);
        assert_eq!(waiting_rules(&g, P1), 1);
        exec(&mut g, "cast 3; t p1; pay -");
        assert!(g.state.rules.stack.is_empty(), "the cast was reversed");
        assert_eq!(waiting_rules(&g, P1), 1);
        exec(&mut g, "use 1 pay=8,9,10 prio");
        settle(&mut g, quantum);
        exec(&mut g, "cast 2; pay 11,13");
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), []);
        settle(&mut g, quantum);
        assert_eq!(waiting_rules(&g, P0), 2);
        bolt(&mut g, 3, 12);
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), [Some(CardId(0)), Some(CardId(1))]);
        assert_eq!(waiting_rules(&g, P1), 0);
        settle(&mut g, quantum);
        assert_eq!(waiting_rules(&g, P0), 0);

        let mut g = game(
            "0H Crackling Spellslinger; 0H Lightning Bolt*2; 0B Mountain*7; 1H Counterspell; 1B Island*2",
            mode,
        );
        bolt(&mut g, 1, 3);
        exec(&mut g, "cast 0; pay 4,5,6,7,8");
        settle(&mut g, quantum);
        check(&g, "life 1=37");
        assert_eq!(waiting_rules(&g, P1), 1, "the first Bolt was already cast");
        bolt(&mut g, 2, 9);
        at_priority(&mut g, quantum);
        assert_eq!(triggers(&g), [Some(CardId(0))]);
        assert_eq!(waiting_rules(&g, P1), 0);
        exec(&mut g, "pass; cast 10; t s0; pay 11,12");
        settle(&mut g, quantum);
        check(&g, "zone 2=G0; life 2=34");
    }
}

/// Seat 1 answers the spell on top of the stack with `counter` (card
/// `card`), paying `lands`, and the stack settles.
fn counter_top(g: &mut Game, quantum: u64, card: u32, lands: &str) {
    let index = g.state.rules.stack.len() - 1;
    assert!(
        g.observe_seat(P1.0)
            .view
            .stack
            .last()
            .unwrap()
            .cant_be_countered,
        "every seat sees the protection"
    );
    exec(g, &format!("pass; cast {card}; t s{index}; pay {lands}"));
    settle(g, quantum);
}

/// CR 611.2f, 101.2: a "next spell" rule makes only the first matching
/// spell uncounterable; a counter effect leaves it on the stack and does
/// the rest it can. Rows:
/// - Insist (0; Grizzly Bears 1, Forests 2-4; seat 1's Counterspell 5,
///   Islands 6-7). The Bears resolve under Counterspell.
/// - Overmaster (0; Bolts 1-2, Mountains 3-5; seat 1's Render Silent 6,
///   Plains 7, Islands 8-9). The Bolt resolves under Render Silent, and
///   its caster still can't cast spells this turn.
/// - Mistrise Village (0; Island 1, Bolt 2, Mountain 3; seat 1's
///   Counterspell 4, Islands 5-6). The Bolt resolves under Counterspell.
#[test]
fn the_next_spell_cant_be_countered() {
    for (mode, quantum) in replay_modes(&[TraceMode::Off, TraceMode::Detailed]) {
        for (board, install, protected, counter, pay, expected) in [
            (
                "0H Insist; 0H Grizzly Bears; 0B Forest*3; 1H Counterspell; 1B Island*2",
                "cast 0; pay 2",
                "cast 1; pay 3,4",
                5,
                "6,7",
                "zone 1=B; zone 5=G1",
            ),
            (
                "0H Overmaster; 0H Lightning Bolt*2; 0B Mountain*3; 1H Render Silent; 1B Plains; 1B Island*2",
                "cast 0; pay 3",
                "cast 1; t p1; pay 4",
                6,
                "7,8,9",
                "life 1=37",
            ),
            (
                "0B Mistrise Village; 0B Island; 0H Lightning Bolt; 0B Mountain; 1H Counterspell; 1B Island*2",
                "use 0 pay=1 prio",
                "cast 2; t p1; pay 3",
                4,
                "5,6",
                "life 1=37",
            ),
        ] {
            let mut g = game(board, mode);
            exec(&mut g, install);
            settle(&mut g, quantum);
            assert_eq!(waiting_rules(&g, P1), 1);
            exec(&mut g, protected);
            at_priority(&mut g, quantum);
            assert_eq!(waiting_rules(&g, P1), 0);
            counter_top(&mut g, quantum, counter, pay);
            check(&g, expected);
            if counter == 6 {
                let d = Driver::request(&mut g, quantum);
                assert_eq!((&d.reason, d.player), (&Reason::Priority, P0));
                check(&g, "can_cast 2=n");
            }
        }
    }
}
