//! Token copies with exceptions and referenced originals. CR 707.2, 707.9a-b, 707.9d, 608.2h.
use super::*;

const IRENICUS: &str = record!("a3faf698-1dac-45ef-9c43-c8cead489ffc");
const URZA: &str = record!("6a448862-e8d8-4a08-8e3d-5460afa29b4d");
const JUGGERNAUT: &str = record!("4893a301-29a8-4a0e-845c-8ddb5cb8db25");
const NECRODUALITY: &str = record!("d36acdfe-2b1b-4c19-8b81-0b3127e480fe");
const GRAVECRAWLER: &str = record!("09ff28b1-b6c9-48e6-b12e-2f0e644f709f");
const CLONE_LEGION: &str = record!("690bd111-5b32-4156-b650-9afad3d6ef3d");
const CHAMPION: &str = record!("3fd8ba0c-75ec-43ea-8706-f71e6cf1d236");
const MANTICORE: &str = record!("253bec96-108c-4880-9c04-8bc99ceafa64");

/// CR 707.9a-b: Irenicus's copy has flying and isn't legendary, so it stays
/// beside its legendary original and restores from its recipe. CR 707.9b,
/// 707.9d: Urza's copy is a 1/1 Soldier artifact creature (then +2/+2), of
/// a noncreature artifact or of a creature whose defining ability is not
/// copied. CR 608.2h: Necroduality copies the Zombie that entered. CR
/// 608.2f: Clone Legion copies each of the target player's creatures in
/// one token event. CR 702.128a, 702.129a: embalm and eternalize copies are
/// white or a black 4/4, Zombies, with no mana cost (CR 202.3a).
#[test]
fn token_copy_exceptions_and_referenced_originals() {
    run(
        &[IRENICUS, KRENKO_MOB_BOSS],
        "0B Krenko, Mob Boss; 0H Irenicus's Vile Duplication; 0B Island*4",
        "play 1 t=0 pay=2,3,4,5; settle; restore",
        "tok 0:Krenko, Mob Boss=1; zone 0=B; kw T0=flying; kw 0=-",
    );
    run(
        &[URZA],
        "0B Urza, Prince of Kroog; 0B Sol Ring; 0B Island*6",
        "use 0 t=1 pay=2,3,4,5,6,7; settle; restore",
        "tok 0:Sol Ring=1; subtypes T0=Soldier; has_type T0=Artifact; pt T0=3/3; no_pt 1=y",
    );
    // CR 707.8a: the copy enters with its modified back face up.
    run(
        &[URZA, record!("9b5cf592-8385-4115-b27a-98f42bdf6329")],
        "0B Urza, Prince of Kroog; 0B Thraben Gargoyle; 0B Island*12",
        "use 1 pay=2..=7; settle; use 0 t=1 pay=8..=13; settle; restore",
        "tok 0:Stonewing Antagonizer=1; mv T0=1; pt T0=3/3; subtypes T0=Gargoyle,Horror,Soldier; pt 1=6/4",
    );
    // CR 707.8a: a token copy of Clone has only the copied face and cannot transform.
    let gargoyle = record!("9b5cf592-8385-4115-b27a-98f42bdf6329");
    let cards = [URZA, crate::permanent_copies::CLONE, gargoyle];
    let board = "0B Urza, Prince of Kroog; 0B Thraben Gargoyle; 0H Clone; 0B Island*16";
    // CR 202.3b: Clone copied only the back face.
    run(
        &cards,
        board,
        "use 1 pay=3..=8; settle; play 2 pay=9..=12 prio; choice; pickc 1; settle; restore; use 0 t=2 pay=13..=18; settle; restore",
        "tok 0:Stonewing Antagonizer=1; mv T0=0",
    );
    let g = run(
        &cards,
        board,
        "play 2 pay=3..=6 prio; choice; pickc 1; settle; use 0 t=2 pay=7..=12; settle; use T0 pay=13..=18; settle; restore",
        "tok 0:Thraben Gargoyle=1; pt T0=3/3",
    );
    let view = g.observe_seat(0).view;
    let token = view.objects.iter().find(|o| o.token.is_some()).unwrap();
    assert!(token.faces.is_none());
    let g = run(
        &[URZA, JUGGERNAUT],
        "0B Urza, Prince of Kroog; 0B Darksteel Juggernaut; 0B Island*6",
        "use 0 t=1 pay=2,3,4,5,6,7; settle",
        "tok 0:Darksteel Juggernaut=1; subtypes T0=Juggernaut,Soldier; pt T0=3/3; pt 1=4/4",
    );
    let view = g.observe_seat(0).view;
    let copy = view.objects.iter().find(|o| o.token.is_some()).unwrap();
    let attack = "This creature attacks each combat if able.";
    assert_eq!(copy.statics[0].text, attack);
    run(
        &[NECRODUALITY, GRAVECRAWLER],
        "0B Necroduality; 0H Gravecrawler; 0B Swamp",
        "play 1 pay=2; settle; restore",
        "tok 0:Gravecrawler=1; zone 1=B; subtypes T0=Zombie",
    );
    run(
        &[CHAMPION],
        "0G Champion of Wits; 0B Island*7",
        "act 0; pay 1..=7; restore; to_choice; opt n; settle",
        "zone 0=E; tok 0:Champion of Wits=1; col T0=B; pt T0=4/4; subtypes T0=Snake,Wizard,Zombie; mv T0=0",
    );
    run(
        &[MANTICORE],
        "0G Heart-Piercer Manticore; 0B Mountain*6",
        "act 0; pay 1..=6; settle",
        "tok 0:Heart-Piercer Manticore=1; col T0=W; pt T0=4/3; subtypes T0=Manticore,Zombie; mv T0=0",
    );
    let g = run(
        &[CLONE_LEGION, KRENKO_MOB_BOSS],
        "0H Clone Legion; 0B Island*9; 0B Krenko, Mob Boss; 1B Grizzly Bears; 1B Isamaru, Hound of Konda",
        "play 0 t=p1 pay=1..=9; settle",
        "tok 0=2; tok 0:Grizzly Bears=1; tok 0:Isamaru, Hound of Konda=1; tok 1=0",
    );
    assert!(
        g.trace()
            .records
            .iter()
            .any(|e| matches!(&e.record, EvidenceRecord::Batch { batch }
        if matches!(&batch.group, EventGroup::Simultaneous { occurrences } if occurrences.len() == 2
            && occurrences.iter().all(|o| matches!(o, ProposedEvent::CreateTokens { .. })))))
    );
}

const CALLER: &str = record!("3b6cbd2a-02ba-4afb-a081-0f25d830a8ee");
const HERALD: &str = record!("4371d5bc-1760-477b-822e-6d4999fb0a6b");
const ANGEL: &str = record!("4f57a320-b6b5-49de-af0a-f2e2649758a7");
const LEGION_LOYALTY: &str = record!("24e39d26-6a2b-461e-b194-bda575bcf898");
const TYRANT: &str = record!("9b984236-39cf-4552-827b-e81c26cfb388");

/// CR 508.1d, 508.4, 603.7c, 702.116a, 702.141a: only the actual copies
/// enter attacking or acquire a directed requirement, and leave together.
#[test]
fn copies_for_each_opponent() {
    let mut g = setup(
        &[
            CALLER,
            crate::planeswalker::JACE,
            record!("b1544f21-7e98-461b-aed5-e748b0168c52"),
        ],
        "0B Caller of the Pack; 2B Jace Beleren; 0H Swords to Plowshares; 0B Plains",
    );
    exec(&mut g, "atk 0->1; play 2 t=0 pay=3 prio; to_choice");
    let choice = g.req();
    assert_eq!(
        choice.candidates,
        [2, 3].map(|s| Candidate::Player {
            player: PlayerId(s)
        })
    );
    exec(&mut g, "pickp 2; restore");
    let entry = g.req();
    assert_eq!(entry.candidates.len(), 2);
    exec(&mut g, "pickc 1; settle_stack; leaves");
    check(&g, "tap T0=y; stack=0");
    assert!(
        g.state
            .rules
            .combat
            .iter()
            .any(|a| a.planeswalker == Some(g.obj(1)))
    );
    exec(&mut g, "to PostcombatMain");
    check(&g, "zone T0=gone; zone 0=E");
    run(
        &[HERALD],
        "0B Herald of the Host",
        "atk 0->1; pass; concede 1; to_choice; pickp 2,3; to PostcombatMain",
        "life 2=36; life 3=36; tok 0=0",
    );
    // CR 603.7e: granted myriad's delayed trigger exiles the copies; its
    // Effects row reads the reminder's own sentence (CR 603.7, 207.2).
    let mut g = setup(
        &[LEGION_LOYALTY, GRAVECRAWLER],
        "0B Legion Loyalty; 0B Gravecrawler",
    );
    exec(
        &mut g,
        "atk 1->1; pass; concede 1; to_choice; pickp 2,3; settle",
    );
    assert!(g.visible_effects(PlayerId(0)).unwrap().iter().any(|e| {
        e.kind == VisibleEffectKind::DelayedTrigger
            && e.text == "Exile the tokens at end of combat."
    }));
    exec(&mut g, "to PostcombatMain");
    check(&g, "life 2=38; life 3=38; tok 0=0");
    // CR 113.7: the granted trigger's choice reads its granting line.
    let mut g = run(
        &[LEGION_LOYALTY],
        "0B Legion Loyalty; 0B Isamaru, Hound of Konda",
        "atk 1->1; pass; concede 1; to_choice",
        "instr 0=Creatures you control have myriad. (Whenever this creature attacks, for each opponent other than defending player, you may create a token copy that's tapped and attacking that player or a planeswalker they control. Exile the tokens at end of combat.)",
    );
    exec(&mut g, "pickp 2,3; choice");
    assert!(matches!(g.req().reason, Reason::LegendRule { .. }));
    assert_eq!(
        crate::combat_forecast::told(&g.combat_forecasts()[2]),
        "2: 2 38 0; 3: 2 38 0"
    );
    run(
        &[ANGEL, record!("01546b7d-a233-4176-8843-d732074dc5b6")],
        "0G Angel of Indemnity; 0B Plains*8; 0B Doubling Season",
        "use 0 pay=1..=8 prio; settle_order; concede 2; recover; atk T0->1,T1->1,T4->3,T5->3; to End; settle_stack",
        "zone 0=E; life 1=30; life 3=30; tok 0=0",
    );
    let mut g = setup(
        &[
            TYRANT,
            record!("9dc65ffe-17fc-4280-b4bd-78073ac7e12b"),
            record!("dbb8a3d9-6b1b-4ad1-b8b9-f92ead03d1d9"),
            crate::planeswalker::JACE,
        ],
        "0G Broodmate Tyrant; 0B Swamp*6; 0B Mountain; 0B Forest; 1B Leyline of Anticipation; 1H Coercive Impetus; 1B Swamp*3; 2B Jace Beleren",
    );
    exec(
        &mut g,
        "use 0 pay=1..=8 prio; settle_order; pass; play 10 t=T1 pay=11..=13; to Attackers",
    );
    check(&g, "tok 0:Dragon Token=3; has_kw T1=haste; no_kw T3=haste");
    let d = g.req();
    let [first, second, third] = g.tokens(0, Some("Broodmate Tyrant"))[..] else {
        unreachable!()
    };
    // Goad by seat 1 alone would also permit seat 3. Only seat 2
    // satisfies both that preference and the directed requirement.
    let attack = d.attack(vec![
        (first, PlayerId(1)),
        (second, PlayerId(2)),
        (third, PlayerId(3)),
    ]);
    assert!(d.shape.check(&attack).is_ok());
    let seat = d
        .index(&Candidate::Player {
            player: PlayerId(2),
        })
        .unwrap();
    for other in [
        Candidate::Player {
            player: PlayerId(3),
        },
        Candidate::Object { object: g.obj(14) },
    ] {
        let mut wrong = attack.clone();
        let Answer::Pick { picks } = &mut wrong else {
            unreachable!()
        };
        *picks.iter_mut().flatten().find(|i| **i == seat).unwrap() = d.index(&other).unwrap();
        assert!(d.shape.check(&wrong).is_err());
    }
    exec(&mut g, "atk T0->1,T1->2,T2->3; to End; settle_stack");
    check(&g, "tok 0:Broodmate Tyrant=0; tok 0:Dragon Token=3");
}
