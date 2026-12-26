//! Cast-trigger keywords and "next spell" rules granted by statics/effects.
//! CR 101.2, 113.7a, 113.10, 202.3e, 514.2, 601.2a/i, 611.2a/f, 611.3a, 702.40a, 702.51a, 702.85a/c,
//! 702.126a, 707.10, 734.1.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record as r7, setup};

const FIRST_SLIVER: &str = r7!("55e4d4b2-1bd8-4c29-a21a-c014a974b715");
const IMOTI: &str = r7!("eca32dcd-6845-433e-a631-ed1f0ee78f25");
const PRISMARI: &str = r7!("258f5045-3aa7-4b95-a15f-3172577294a8");
const MIND_SPRING: &str = r7!("3428287b-cfd5-45bc-b5f9-1e3f5a425a68");
const MUSCLE_SLIVER: &str = r7!("06e0459f-d691-4470-884a-27c09b6612d2");
const YIDRIS: &str = r7!("9efe8aff-9a7d-4397-b5fd-c1a0fad7c15f");
const COUNTERSPELL: &str = r7!("cc187110-1148-4090-bbb8-e205694a39f5");
const INSIST: &str = r7!("518684d9-467a-4936-a3d9-17d23db4622c");
const STATUARY: &str = r7!("78b2b68d-6e27-49f3-8373-6e19faf6f679");
const WAND: &str = r7!("3d175a59-c1b4-43b8-8a1f-f7cbcefe130e");
const HOUR: &str = r7!("3bc13640-03f8-4b19-b0a4-7e7cb5271c0c");
const FLING: &str = r7!("24227761-b50e-4b9e-93a2-e82d053b3e3d");

const ALL_RECORDS: &[&str] = &[
    FIRST_SLIVER,
    IMOTI,
    PRISMARI,
    YIDRIS,
    INSIST,
    MIND_SPRING,
    MUSCLE_SLIVER,
    COUNTERSPELL,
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
                        effect: mtg_core::GrantEffect::Resolved { id },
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
                            .unwrap()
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

#[test]
fn static_cast_keyword_grants_filters_and_storm() {
    // Subtype grant (First Sliver) triggers for Slivers, not non-Slivers, and outlives bounced grantor (CR 113.7a).
    let mut g = game(
        "0B The First Sliver; 0H Muscle Sliver; 0H Unsummon; 0B Forest*2; 0B Island; 0L Lightning Bolt",
    );
    exec(&mut g, "cast 1; pay 3,4; req");
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    exec(&mut g, "cast 2; t 0; pay 5; pass 4; req; chk zone 0=H0");
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    exec(
        &mut g,
        "recover; choice; chk reason=0:OptionalEffect; chk zone 6=E",
    );

    // Imoti reads X-inclusive MV >= 6; non-matching X=3 does not trigger.
    let mut g = game("0B Imoti, Celebrant of Bounty; 0H Mind Spring*2; 0B Island*11");
    exec(&mut g, "play 1 x=4 pay=3..=8 prio");
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    settle_decline(&mut g);
    exec(&mut g, "play 2 x=3 pay=9..=13 prio");
    assert_eq!(triggers(&g), []);

    // Prismari gives instants storm; copy redirects to seat 2 and doesn't storm itself.
    let mut g = game("0B Prismari, the Inspiration; 0H Lightning Bolt*2; 0B Mountain*2");
    exec(&mut g, "play 1 t=p1 pay=3 prio");
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    settle_decline(&mut g);
    exec(&mut g, "play 2 t=p1 pay=4 prio");
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    settle_decline(&mut g);
    check(&g, "life 1=34; life 2=37");

    // Demonstrate granted to creature spells gives both players a token (CR 608.3f).
    mtg_witness::run(
        &[r7!("ac230b68-f945-4a1a-bd89-33e6d62e3c36")],
        "0B Silverquill Lecturer; 0H Grizzly Bears; 0B Forest*2",
        "cast 1; pay 2,3; choice; opt y; choice; pickp 1; settle; recover",
        "zone 1=B; tok 0:Grizzly Bears=1; tok 1:Grizzly Bears=1",
    );
    // CR 707.10, 702.140a: a copy of a mutating spell is owned by the player who
    // puts it on the stack, so only that player's creature is a legal target.
    mtg_witness::run(
        &[
            r7!("ac230b68-f945-4a1a-bd89-33e6d62e3c36"),
            r7!("de83b309-ac31-4a57-95e6-ccd3659e6c1f"),
        ],
        "0B Silverquill Lecturer; 0B Grizzly Bears; 0B Forest; 0B Island; 0H Parcelbeast; 1B Grizzly Bears",
        "cast 4; add_cost mutate; t 1; pay 2,3; choice; opt y; choice; t -; choice; pickp 1; choice; t 5; choice; inst 0; choice; inst 0; choice; inst 0; settle; recover",
        "pt 1=2/4; pt 5=2/4",
    );
}

#[test]
fn yidris_effect_grant_and_next_spell_uncounterable() {
    // Yidris combat damage grants cascade to spells cast from hand this turn, even after Yidris leaves.
    let mut g = game(
        "0B Yidris, Maelstrom Wielder; 0H Grizzly Bears; 0H Unsummon; 0B Forest*2; 0B Island; 0L Lightning Bolt",
    );
    exec(&mut g, "atk 0->1; blk -");
    g.pass_until(|g, d| d.reason == Reason::Priority && !g.state.rules.stack.is_empty());
    settle_decline(&mut g);
    exec(&mut g, "cast 2; t 0; pay 5");
    settle_decline(&mut g);
    exec(&mut g, "chk zone 0=H0; to Main2; cast 1; pay 3,4; req");
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    settle_decline(&mut g);
    check(&g, "zone 1=B");

    // Insist makes the next creature spell uncounterable and spends the waiting rule.
    let mut g = game("0H Insist; 0H Grizzly Bears; 0B Forest*3; 1H Counterspell; 1B Island*2");
    exec(&mut g, "cast 0; pay 2");
    settle_decline(&mut g);
    exec(&mut g, "cast 1; pay 3,4; req");
    assert!(
        g.observe_seat(1)
            .view
            .stack
            .last()
            .unwrap()
            .cant_be_countered
    );
    exec(&mut g, "pass; cast 5; t s0; pay 6,7");
    settle_decline(&mut g);
    check(&g, "zone 1=B; zone 5=G1");
}

#[test]
fn granted_convoke_and_improvise_offer_pay_and_spend() {
    // Inspiring Statuary gives Hour of Reckoning improvise beside its convoke.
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
    use {CostPart::Generic, TapPayKind::*};
    assert_eq!(pays(1), Some(vec![(Improvise, Generic)]));
    assert_eq!(pays(6), None);
    assert_eq!(
        pays(7),
        Some(vec![
            (Convoke, CostPart::Color(Color::W)),
            (Convoke, Generic)
        ])
    );
    exec(&mut g, "reserve 1,2,3,4,7,8; finish; settle");
    check(&g, "tap 5=n; zone 7=G0; zone 8=G0; zone 10=G0");
    assert_recoverable((&g).into());

    // CR 601.2h, 702.51c: Wand of the Worldsoul grants convoke to the next spell;
    // one creature can convoke and be sacrificed for Fling.
    let mut g = game("0B Wand of the Worldsoul; 0B Grizzly Bears; 0B Mountain; 0H Fling");
    exec(
        &mut g,
        "act 0; settle; cast 3; t p1; reserve 1; pay 2; pickc 1; req; recover",
    );
    check(
        &g,
        "receipt 0=convoke:Grizzly Bears|sacrifice:Grizzly Bears",
    );
}
