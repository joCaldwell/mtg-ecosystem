//! Cast-trigger keywords and "next spell" rules granted by statics/effects.
//! CR 101.2, 113.7a, 113.10, 202.3e, 514.2, 601.2a/i, 611.2a/f, 611.3a, 702.40a, 702.51a, 702.85a/c,
//! 702.126a, 707.10, 734.1.
use mtg_contracts::kir::{TapKeyword, Tiers};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record as r7, setup};

const FIRST_SLIVER: &str = r7!("55e4d4b2-1bd8-4c29-a21a-c014a974b715");
const IMOTI: &str = r7!("eca32dcd-6845-433e-a631-ed1f0ee78f25");
const PRISMARI: &str = r7!("258f5045-3aa7-4b95-a15f-3172577294a8");
const QUANDRIX: &str = r7!("2cbccc46-bdef-4dfb-90a4-0278c5c8488a");
const MIND_SPRING: &str = r7!("3428287b-cfd5-45bc-b5f9-1e3f5a425a68");
const MUSCLE_SLIVER: &str = r7!("06e0459f-d691-4470-884a-27c09b6612d2");
const MAELSTROM_NEXUS: &str = r7!("b1c346a4-fc9b-474a-9d51-cac168e363fa");
const WILD_MAGIC_SORCERER: &str = r7!("a450ef56-8511-43e0-bdca-0c25f54ba338");
const ASHNODS_ALTAR: &str = r7!("4d18bcba-a346-445e-a182-6cc30b7e066d");
const BLOODBRAID_ELF: &str = r7!("3f0c9466-5ab9-4205-a84f-b4b27b5a678e");
const YIDRIS: &str = r7!("9efe8aff-9a7d-4397-b5fd-c1a0fad7c15f");
const TRUE_CONVICTION: &str = r7!("fc299c1c-50f3-492a-b6b8-a3664bb72ab7");
const DARK_APOSTLE: &str = r7!("8a446307-d9ff-4854-90e6-9cdff5b77aa6");
const CRACKLING_SPELLSLINGER: &str = r7!("ed7ba558-5341-4c7b-a9c5-b382dee88a13");
const COUNTERSPELL: &str = r7!("cc187110-1148-4090-bbb8-e205694a39f5");
const INSIST: &str = r7!("518684d9-467a-4936-a3d9-17d23db4622c");
const OVERMASTER: &str = r7!("acc842a4-26e8-435a-b717-c1043b581ff8");
const MISTRISE_VILLAGE: &str = r7!("339f5334-b65a-445a-a016-20e997e0b4bb");
const RENDER_SILENT: &str = r7!("3966bd03-a98e-43b6-a0c0-10d4d81c173c");
const STATUARY: &str = r7!("78b2b68d-6e27-49f3-8373-6e19faf6f679");
const WAND: &str = r7!("3d175a59-c1b4-43b8-8a1f-f7cbcefe130e");
const HOUR: &str = r7!("3bc13640-03f8-4b19-b0a4-7e7cb5271c0c");
const FLING: &str = r7!("24227761-b50e-4b9e-93a2-e82d053b3e3d");
const BLOOM_TENDER: &str = r7!(witness_only "0c23fefe-9891-4dd8-9bb1-eebdb3274e31");
const ARCANE_SIGNET: &str = r7!("0bc7f093-bef0-4f1a-852c-4b75ebf54838");
const EZURI: &str = r7!("6734497c-16f0-4c4b-ba24-337333511fc6");
const COURSER: &str = r7!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e");
const ALPHA_MYR: &str = r7!("4caa8e68-e599-416f-b839-3d009569ff29");
const WILD_CANTOR: &str = r7!("24472823-d33c-4d96-add1-233116f6f4f7");
const CRYPTOLITH_RITE: &str = r7!("043f869d-b11c-4c0d-9591-2bf0df7bde55");

const GRANTORS: &[&str] = &[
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
    STATUARY,
    WAND,
];
const ALL_RECORDS: &[&str] = &[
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
    MIND_SPRING,
    MUSCLE_SLIVER,
    ASHNODS_ALTAR,
    BLOODBRAID_ELF,
    TRUE_CONVICTION,
    COUNTERSPELL,
    RENDER_SILENT,
    STATUARY,
    WAND,
    HOUR,
    FLING,
];

fn game(board: &str) -> Game {
    setup(
        ALL_RECORDS,
        &format!("any; seed=17; unstarted; {board}; libs Island*12"),
    )
}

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
                            .unwrap()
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

fn at_prio(g: &mut Game) {
    let mut d = g.req();
    if d.reason == Reason::OrderTriggers {
        g.reply(
            &d,
            Answer::Order {
                order: (0..d.candidates.len() as u32).collect(),
            },
        );
        d = g.req();
    }
    assert_eq!(d.reason, Reason::Priority, "{d:?}");
    g.checked_recoverable();
}

fn settle_decline(g: &mut Game) {
    g.resolve_with(|_, d| match &d.reason {
        Reason::OptionalEffect => d
            .pick_one(&Candidate::Flag {
                flag: Flag::Decline,
            })
            .unwrap(),
        Reason::ResolveEntityChoice => d
            .pick_one(&Candidate::Player {
                player: PlayerId(2),
            })
            .unwrap(),
        Reason::OrderTriggers => Answer::Order {
            order: (0..d.candidates.len() as u32).collect(),
        },
        other => panic!("unexpected {other:?}"),
    });
    g.checked_recoverable();
}

fn cascade_into(g: &mut Game, card: u32) {
    let d = g.next_choice();
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::OptionalEffect)
    );
    g.checked_recoverable();
    let ans = d
        .pick_one(&Candidate::Action {
            action: Action::Cast { card: g.obj(card) },
        })
        .unwrap();
    g.reply(&d, ans);
    if matches!(g.req().reason, Reason::Targets { .. }) {
        exec(g, "t p1");
    }
}

fn waiting_rules(g: &Game, seat: u8) -> usize {
    g.observe_seat(seat)
        .view
        .effects
        .iter()
        .filter(|e| matches!(e, VisibleEffect::SpellRule { next: true, .. }))
        .count()
}

#[test]
fn static_cast_keyword_grants_filters_ordinals_and_stacking() {
    for raw in GRANTORS {
        mtg_witness::lower_tiers(raw, Tiers::EXECUTES);
    }
    // Subtype (First Sliver) and first-spell ordinal (Maelstrom Nexus) trigger once on match, not on second/non-match.
    for board in [
        "0B The First Sliver; 0H Muscle Sliver; 0H Grizzly Bears; 0B Forest*4; 0L Lightning Bolt",
        "0B Maelstrom Nexus; 0H Grizzly Bears*2; 0B Forest*4; 0L Lightning Bolt",
    ] {
        let mut g = game(board);
        exec(&mut g, "cast 1; pay 3,4");
        at_prio(&mut g);
        assert_eq!(triggers(&g), [Some(CardId(0))]);
        settle_decline(&mut g);
        check(&g, "zone 1=B");
        assert_ne!(g.card_zone(7), Some(Zone::Exile));
        exec(&mut g, "cast 2; pay 5,6");
        at_prio(&mut g);
        assert_eq!(triggers(&g), []);
        settle_decline(&mut g);
    }
    // Controller & spell-type filters reject non-matches.
    for (board, spell_pay) in [
        (
            "1B The First Sliver; 0H Muscle Sliver; 0B Forest*2",
            "play 1 pay=2,3 prio",
        ),
        (
            "0B Prismari, the Inspiration; 0H Grizzly Bears; 0B Forest*2",
            "play 1 pay=2,3 prio",
        ),
    ] {
        let mut g = game(board);
        exec(&mut g, spell_pay);
        assert_eq!(triggers(&g), []);
    }
    // Imoti reads X-inclusive MV >= 6; Quandrix also grants to sorceries from hand -> 2 triggers, then 1.
    let mut g = game(
        "0B Imoti, Celebrant of Bounty; 0H Mind Spring*2; 0B Quandrix, the Proof; 0B Island*11",
    );
    exec(&mut g, "play 1 x=4 pay=4..=9 prio");
    at_prio(&mut g);
    let mut t = triggers(&g);
    t.sort();
    assert_eq!(t, [Some(CardId(0)), Some(CardId(3))]);
    settle_decline(&mut g);
    exec(&mut g, "play 2 x=3 pay=10..=14 prio");
    at_prio(&mut g);
    assert_eq!(triggers(&g), [Some(CardId(3))]);
    settle_decline(&mut g);

    // Prismari gives instants storm; copy redirects to seat 2 and doesn't storm itself.
    let mut g = game("0B Prismari, the Inspiration; 0H Lightning Bolt*2; 0B Mountain*2");
    exec(&mut g, "play 1 t=p1 pay=3 prio");
    at_prio(&mut g);
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    settle_decline(&mut g);
    exec(&mut g, "play 2 t=p1 pay=4 prio");
    at_prio(&mut g);
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    settle_decline(&mut g);
    check(&g, "life 1=34; life 2=37");

    // Printed cascade triggers alongside each battlefield grant; First Sliver on stack does not grant to itself.
    for (board, pay, want, resolve) in [
        (
            "0B Maelstrom Nexus*2; 0H Bloodbraid Elf; 0B Mountain*2; 0B Forest*2; 0L Forest; 0L Grizzly Bears",
            "play 2 pay=3..=6 prio",
            &[None, Some(CardId(0)), Some(CardId(1))][..],
            true,
        ),
        (
            "0B The First Sliver; 0H The First Sliver; 0B Plains; 0B Island; 0B Swamp; 0B Mountain; 0B Forest",
            "play 1 pay=2..=6 prio",
            &[None, Some(CardId(0))][..],
            false,
        ),
    ] {
        let mut g = game(board);
        exec(&mut g, pay);
        let mut t = triggers(&g);
        t.sort();
        assert_eq!(t, want);
        if resolve {
            settle_decline(&mut g);
            // CR 401.4: cards cascaded together go to the bottom in an unseen order.
            check(&g, "zone 7=L0; zone 8=L0; known 0=0/; known 1=0/");
        }
    }
}

#[test]
fn grant_independence_nexus_ordinals_wild_magic_and_sacrifice_cost() {
    // Trigger outlives bounced grantor (CR 113.7a).
    let mut g = game(
        "0B The First Sliver; 0H Muscle Sliver; 0H Unsummon; 0B Forest*2; 0B Island; 0L Lightning Bolt",
    );
    exec(&mut g, "cast 1; pay 3,4");
    at_prio(&mut g);
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    exec(&mut g, "cast 2; t 0; pay 5; pass 4; req; chk zone 0=H0");
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    exec(
        &mut g,
        "recover; choice; chk reason=0:OptionalEffect; chk zone 6=E; recover",
    );

    // Pre-arrival casts count toward Nexus's ordinal; opponent's turn restarts ordinal.
    for bolt_first in [true, false] {
        let mut g = game(
            "0H Maelstrom Nexus; 0H Lightning Bolt; 0H Grizzly Bears; 0B Plains; 0B Island; 0B Swamp; 0B Mountain; 0B Forest; 0B Mountain; 0B Forest*2",
        );
        if bolt_first {
            exec(&mut g, "play 1 t=p1 pay=8 prio");
            assert_eq!(triggers(&g), []);
            settle_decline(&mut g);
        }
        exec(&mut g, "cast 0; pay 3..=7");
        assert_eq!(triggers(&g), []);
        settle_decline(&mut g);
        exec(&mut g, "chk zone 0=B; cast 2; pay 9,10");
        assert_eq!(triggers(&g), []);
        settle_decline(&mut g);
    }
    let mut g =
        game("0B Maelstrom Nexus; 0H Grizzly Bears; 0H Lightning Bolt; 0B Forest*2; 0B Mountain");
    exec(&mut g, "cast 1; pay 3,4");
    at_prio(&mut g);
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    settle_decline(&mut g);
    g.pass_until(|g, d| {
        d.reason == Reason::Priority
            && d.player == PlayerId(0)
            && g.state.rules.turn_owner == PlayerId(1)
            && g.state.rules.turn.step == TurnStep::Upkeep
    });
    exec(&mut g, "play 2 t=p1 pay=5 prio");
    at_prio(&mut g);
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    settle_decline(&mut g);

    // Wild-Magic Sorcerer grants cascade only to first spell cast from exile.
    let mut g = game(
        "0B Wild-Magic Sorcerer; 0H Bloodbraid Elf; 0B Mountain*2; 0B Forest*2; 0L Grizzly Bears; 0L Lightning Bolt",
    );
    exec(&mut g, "cast 1; pay 2..=5");
    at_prio(&mut g);
    assert_eq!(triggers(&g), [None]);
    cascade_into(&mut g, 6);
    at_prio(&mut g);
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    cascade_into(&mut g, 7);
    at_prio(&mut g);
    assert_eq!(triggers(&g), []);
    settle_decline(&mut g);
    check(&g, "life 1=37; zone 6=B");

    // Sacrificing Imoti to Ashnod's Altar during payment removes the grant before cast completes (CR 601.2i).
    for (victim, want) in [(0, vec![]), (2, vec![Some(CardId(0))])] {
        let mut g = game(
            "0B Imoti, Celebrant of Bounty; 0B Ashnod's Altar; 0B Grizzly Bears; 0H Mind Spring; 0B Island*4",
        );
        exec(
            &mut g,
            &format!(
                "cast 3; chk reason=AnnounceX; x 4; mana 1; chk reason=SacrificeCost; recover; pickc {victim}; pay 4..=7"
            ),
        );
        at_prio(&mut g);
        assert_eq!(triggers(&g), want);
        check(&g, &format!("zone {victim}=G0"));
        settle_decline(&mut g);
    }
}

#[test]
fn yidris_combat_damage_effect_duration_stacking_and_installer_handle() {
    assert!(
        mtg_witness::lower(YIDRIS)
            .capabilities
            .contains(&Capability::CastTriggerV1)
    );
    // Respond before trigger (no cascade) vs after trigger (hand cascades, exile doesn't, ends next turn).
    for respond in [true, false] {
        let mut g = game(
            "0B Yidris, Maelstrom Wielder; 0H Grizzly Bears; 0H Lightning Bolt; 0B Forest*2; 0B Mountain; 0L Lightning Bolt",
        );
        exec(&mut g, "atk 0->1; blk -");
        g.pass_until(|g, d| d.reason == Reason::Priority && !g.state.rules.stack.is_empty());
        assert_eq!(triggers(&g), [None]);
        if respond {
            exec(&mut g, "play 2 t=p1 pay=5 prio");
            assert_eq!(triggers(&g), [None]);
        }
        settle_decline(&mut g);
        exec(&mut g, "to Main2; cast 1; pay 3,4");
        at_prio(&mut g);
        assert_eq!(triggers(&g), [Some(CardId(0))]);
        cascade_into(&mut g, 6);
        at_prio(&mut g);
        assert_eq!(triggers(&g), []);
        settle_decline(&mut g);
        check(&g, "zone 1=B");
        if !respond {
            g.pass_until(|g, d| {
                d.reason == Reason::Priority
                    && d.player == PlayerId(0)
                    && g.state.rules.turn_owner == PlayerId(1)
                    && g.state.rules.turn.step == TurnStep::Upkeep
            });
            assert!(g.state.rules.effects.is_empty());
            exec(&mut g, "play 2 t=p1 pay=5 prio");
            assert_eq!(triggers(&g), []);
        }
    }
    // Double strike resolves Yidris's trigger twice -> 2 cascade triggers.
    let mut g =
        game("0B Yidris, Maelstrom Wielder; 0B True Conviction; 0H Grizzly Bears; 0B Forest*2");
    exec(&mut g, "atk 0->1; blk -");
    g.pass_until(|g, d| d.reason == Reason::Priority && !g.state.rules.stack.is_empty());
    settle_decline(&mut g);
    g.pass_until(|g, d| d.reason == Reason::Priority && !g.state.rules.stack.is_empty());
    settle_decline(&mut g);
    exec(&mut g, "to Main2; cast 2; pay 3,4");
    at_prio(&mut g);
    assert_eq!(triggers(&g), [Some(CardId(0)), Some(CardId(0))]);
    settle_decline(&mut g);

    // Yidris leaving after trigger resolves keeps grant, installer handle, and VisibleEffect::SpellRule.
    let mut g = game(
        "0B Yidris, Maelstrom Wielder; 0H Grizzly Bears; 0H Unsummon; 0B Forest*2; 0B Island; 0L Lightning Bolt",
    );
    exec(&mut g, "atk 0->1; blk -");
    g.pass_until(|g, d| d.reason == Reason::Priority && !g.state.rules.stack.is_empty());
    let announced = [0u8, 1].map(|s| {
        g.observe_seat(s).view.stack[0]
            .triggered
            .clone()
            .unwrap()
            .source
            .unwrap()
            .announced
    });
    settle_decline(&mut g);
    exec(&mut g, "cast 2; t 0; pay 5");
    settle_decline(&mut g);
    exec(&mut g, "chk zone 0=H0; to Main2; cast 1; pay 3,4");
    at_prio(&mut g);
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    for (s, handle) in [0u8, 1].into_iter().zip(announced) {
        let o = g.observe_seat(s);
        let trig = o.view.stack[1].triggered.clone().unwrap();
        assert!(
            matches!(&trig.ability, VisibleTriggerAbility::Granted { grant: mtg_core::GrantedAbilityId::Effect { change: 0, .. }, installer: Some(i) } if *i == handle)
        );
        assert!(o.view.effects.iter().any(|e| matches!(
            e,
            VisibleEffect::SpellRule {
                caster: PlayerId(0),
                next: false,
                ..
            }
        )));
    }
    cascade_into(&mut g, 6);
    settle_decline(&mut g);
}

#[test]
fn next_spell_rules_cascade_storm_and_uncounterable() {
    // Dark Apostle: reversed cast & creature don't spend rule; next Bolt spends both; following Bolt has none.
    let mut g = game(
        "0B Dark Apostle*2; 0H Grizzly Bears; 0H Lightning Bolt*2; 0B Mountain*8; 0B Forest; 0L Lightning Bolt",
    );
    exec(&mut g, "use 0 pay=5..=7 prio");
    settle_decline(&mut g);
    assert_eq!(waiting_rules(&g, 1), 1);
    exec(&mut g, "cast 3; t p1; pay -; chk stack=0");
    assert_eq!(waiting_rules(&g, 1), 1);
    exec(&mut g, "use 1 pay=8..=10 prio");
    settle_decline(&mut g);
    exec(&mut g, "cast 2; pay 11,13");
    assert_eq!(triggers(&g), []);
    settle_decline(&mut g);
    assert_eq!(waiting_rules(&g, 0), 2);
    exec(&mut g, "play 3 t=p1 pay=12 prio");
    at_prio(&mut g);
    assert_eq!(triggers(&g), [Some(CardId(0)), Some(CardId(1))]);
    assert_eq!(waiting_rules(&g, 1), 0);
    settle_decline(&mut g);

    // Crackling Spellslinger: skips already-stacked Bolt; next Bolt's storm resolves even when countered.
    let mut g = game(
        "0H Crackling Spellslinger; 0H Lightning Bolt*2; 0B Mountain*7; 1H Counterspell; 1B Island*2",
    );
    exec(&mut g, "play 1 t=p1 pay=3 prio; cast 0; pay 4..=8");
    settle_decline(&mut g);
    check(&g, "life 1=37");
    assert_eq!(waiting_rules(&g, 1), 1);
    exec(&mut g, "play 2 t=p1 pay=9 prio");
    at_prio(&mut g);
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    assert_eq!(waiting_rules(&g, 1), 0);
    exec(&mut g, "pass; cast 10; t s0; pay 11,12");
    settle_decline(&mut g);
    check(&g, "zone 2=G0; life 2=34");

    // Next-spell uncounterable: Insist (creature), Overmaster + Render Silent (still bans casts), Mistrise Village (activated).
    for (board, install, spell, counter, pay, expected, ban_check) in [
        (
            "0H Insist; 0H Grizzly Bears; 0B Forest*3; 1H Counterspell; 1B Island*2",
            "cast 0; pay 2",
            "cast 1; pay 3,4",
            5,
            "6,7",
            "zone 1=B; zone 5=G1",
            false,
        ),
        (
            "0H Overmaster; 0H Lightning Bolt*2; 0B Mountain*3; 1H Render Silent; 1B Plains; 1B Island*2",
            "cast 0; pay 3",
            "cast 1; t p1; pay 4",
            6,
            "7..=9",
            "life 1=37",
            true,
        ),
        (
            "0B Mistrise Village; 0B Island; 0H Lightning Bolt; 0B Mountain; 1H Counterspell; 1B Island*2",
            "use 0 pay=1 prio",
            "cast 2; t p1; pay 3",
            4,
            "5,6",
            "life 1=37",
            false,
        ),
    ] {
        let mut g = game(board);
        exec(&mut g, install);
        settle_decline(&mut g);
        assert_eq!(waiting_rules(&g, 1), 1);
        exec(&mut g, spell);
        at_prio(&mut g);
        assert_eq!(waiting_rules(&g, 1), 0);
        assert!(
            g.observe_seat(1)
                .view
                .stack
                .last()
                .unwrap()
                .cant_be_countered
        );
        let idx = g.state.rules.stack.len() - 1;
        exec(
            &mut g,
            &format!("pass; cast {counter}; t s{idx}; pay {pay}"),
        );
        settle_decline(&mut g);
        check(&g, expected);
        if ban_check {
            check(&g, "reason=0:Priority; can_cast 2=n");
        }
    }
}

/// Hand Bears the priority hint marks short of mana.
fn short_casts(g: &mut Game) -> usize {
    g.req();
    match g.observe_seat(0).decision.unwrap().mana_hint {
        Some(ManaHint::ShortCasts { candidates }) => candidates.len(),
        _ => 0,
    }
}

/// CR 106.1, 601.2h, 605.3a, 903.8: the bound counts a commander's-colour
/// Signet, a priced Signet, a pain land, a permanent that taps and then
/// sacrifices itself, and the tax. A spell one mana short is marked; its
/// payable twin isn't.
#[test]
fn short_casts_count_every_source_that_could_pay() {
    let cards = [
        ARCANE_SIGNET,
        BLOOM_TENDER,
        EZURI,
        COURSER,
        ALPHA_MYR,
        WILD_CANTOR,
        CRYPTOLITH_RITE,
    ];
    let ezuri = "0C! Ezuri, Renegade Leader";
    for (board, taxed, marked) in [
        // Centaur Courser and Ezuri ({1}{G}{G}) are short; Bears isn't.
        (
            &*format!("{ezuri}; 0B Arcane Signet; 0B Forest; 0H Grizzly Bears; 0H Centaur Courser"),
            false,
            2,
        ),
        (
            "0B Izzet Signet; 0B Forest; 0H Alpha Myr; 0H Centaur Courser",
            false,
            1,
        ),
        (
            "0B Yavimaya Coast; 0B Forest; 0H Grizzly Bears; 0H Centaur Courser",
            false,
            1,
        ),
        (
            "0B Cryptolith Rite; 0B Wild Cantor; 0H Grizzly Bears; 0H Centaur Courser",
            false,
            1,
        ),
        // Bloom Tender adds {W}{G}: Courser is payable.
        (
            "0B Bloom Tender; 0B Leonin Snarecaster; 0B Forest; 0H Centaur Courser",
            false,
            0,
        ),
        (&*format!("{ezuri}; 0B Forest*4"), true, 1),
        (&*format!("{ezuri}; 0B Forest*5"), true, 0),
    ] {
        let mut g = setup(&cards, &format!("any; {board}"));
        if taxed {
            let owner = PlayerId(0);
            let ledger = &mut g.state.rules.commanders;
            ledger
                .record_cast(CardId(0), owner, Zone::Command { owner })
                .unwrap();
        }
        assert_eq!(short_casts(&mut g), marked, "{board}");
    }
    // Wild Cantor taps for the Rite's mana, then sacrifices itself.
    let mut g = setup(
        &cards,
        "any; 0B Cryptolith Rite; 0B Wild Cantor; 0H Grizzly Bears",
    );
    exec(&mut g, "cast 2; mana 1.1=4; mana 1.0=3; finish; settle");
    check(&g, "zone 2=B; zone 1=G0");
}

#[test]
fn granted_convoke_and_improvise_offer_pay_and_spend() {
    // Inspiring Statuary gives Hour of Reckoning improvise beside its convoke:
    // own artifacts pay {1}, creatures {W} or {1}, the opponent's never.
    let mut g = game(
        "0B Inspiring Statuary; 0B Darksteel Relic*5; 1B Darksteel Relic; \
         0B Leonin Snarecaster*2; 0B Plains; 0H Hour of Reckoning",
    );
    exec(&mut g, "cast 10; mana 9");
    let d = g.req();
    let Shape::Pay {
        step: PayStep::Produce { tap_payers, .. },
        ..
    } = &d.shape
    else {
        panic!("{d:?}")
    };
    let pays = |c: u32| {
        let at = d.index(&Candidate::Object { object: g.obj(c) });
        let payer = tap_payers.iter().find(|p| Some(p.candidate) == at);
        payer.map(|p| p.pays.iter().map(|p| (p.via, p.symbol)).collect::<Vec<_>>())
    };
    use {TapKeyword::*, TapSymbol::Generic};
    assert_eq!(pays(1), Some(vec![(Improvise, Generic)]));
    assert_eq!(pays(6), None);
    let white = TapSymbol::Color(Color::W);
    assert_eq!(pays(7), Some(vec![(Convoke, white), (Convoke, Generic)]));
    exec(&mut g, "reserve 1,2,3,4,7,8; finish");
    let view = g.observe_seat(0).view;
    let paid = view.stack[0].paid_costs.as_ref().unwrap();
    let convoked: Vec<_> = paid.convoked_by.iter().map(|p| p.handle.clone()).collect();
    let snarecasters = [7, 8].map(|c| g.handle_for(PlayerId(0), g.obj(c)).unwrap());
    assert_eq!(convoked, snarecasters);
    exec(&mut g, "settle");
    check(&g, "tap 5=n; zone 7=G0; zone 8=G0; zone 10=G0");
    assert_recoverable((&g).into());

    // Wand of the Worldsoul: only the next spell has convoke (CR 611.2f).
    let mut g = game("0B Wand of the Worldsoul; 0B Grizzly Bears*4; 0H Grizzly Bears*2");
    assert_eq!(short_casts(&mut g), 2);
    exec(&mut g, "act 0; settle");
    assert_eq!(short_casts(&mut g), 0);
    exec(&mut g, "cast 5; reserve 1,2; finish; settle");
    check(&g, "zone 5=B; tap 1=y; tap 2=y; tap 3=n");
    assert_eq!(short_casts(&mut g), 1);

    // CR 601.2h, 702.51c: one creature convokes a spell and is sacrificed
    // for it; the spell still names it as convoking.
    let mut g = game("0B Wand of the Worldsoul; 0B Grizzly Bears; 0B Mountain; 0H Fling");
    exec(
        &mut g,
        "act 0; settle; cast 3; t p1; reserve 1; pay 2; pickc 1; req; recover",
    );
    let view = g.observe_seat(0).view;
    let paid = view.stack[0].paid_costs.as_ref().unwrap();
    assert_eq!(paid.convoked_by.len(), 1);
    assert_eq!(paid.convoked_by, paid.sacrificed);
}
