//! "Where X is" bindings: resolution-time GY count (amass), source power LKI (unless pays {X}),
//! colors spent, creatures in GYs, source power animation, and life gained this turn.
//! CR 107.3, 113.7a, 118.12a, 608.2h, 701.47a, 704.5f.
use mtg_contracts::kir::{Amount, Node, Ref, ResolutionCost, Stat};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const INVADE_THE_CITY: &str = record!("583a4744-89fb-4bd6-8d4c-c3d845e2e19c");
pub(super) const ESPER_SENTINEL: &str = record!("5def9f38-0a0b-4e8d-9f9d-29dcb46520b4");
const ESSENCE_PULSE: &str = record!("0d4bd5e0-8346-4025-8694-d2e1897ee0c2");
const PAINFUL_TRUTHS: &str = record!("58a2d15f-1b4b-4303-b524-8cc0d1b3e7d2");
const OBUUN: &str = record!("28fcf855-6372-4d6b-b3fd-76f85247f309");
const BONEHOARD: &str = record!("83c69c05-173d-4c1b-9541-1dde474fef5f");

#[test]
fn where_x_binds_amass_lki_power_and_history_amounts() {
    // Invade the City: counts own GY instants/sorceries (2 -> 2/2 Zombie Army; 0 -> 0/0 Army dies).
    for (extra, survives) in [
        ("; 0G Lightning Bolt; 0G Innocent Blood", true),
        ("", false),
    ] {
        let mut g = setup(
            &[INVADE_THE_CITY],
            &format!(
                "any; seed=37; 0H Invade the City; 0B Island; 0B Mountain; 0B Island; \
                 0G Grizzly Bears; 1G Unsummon{extra}; libs Island*6"
            ),
        );
        exec(&mut g, "play 0 pay=1,2,3 prio; recover; choice");
        assert_eq!(g.req().objects_offered().len(), 1);
        exec(&mut g, "recover; pick 0; settle");
        check(&g, "zone 0=G0");
        assert_eq!(g.state.rules.tokens.len(), 1);
        let armies = g.tokens(0, None);
        if survives {
            let [army] = armies[..] else {
                panic!("expected 1 Army: {armies:?}")
            };
            let c = g.characteristics(army).unwrap();
            assert!(
                c.has_subtype("Zombie")
                    && c.has_subtype("Army")
                    && (c.power, c.toughness) == (Some(2.into()), Some(2.into()))
            );
        } else {
            assert!(armies.is_empty());
        }
    }

    // Esper Sentinel: lowers to StatOf(Source, Power); bounced in response -> LKI power 1 paid by P0.
    let def = mtg_witness::lower(ESPER_SENTINEL);
    assert!(matches!(
        def.triggered[0].program.instructions.as_slice(),
        [mtg_contracts::Instruction::Kernel { node: Node::UnlessPays { payment: ResolutionCost::Mana { cost }, .. }, .. }]
            if cost.generic == Amount::StatOf { object: Ref::Source, stat: Stat::Power } && cost.colored.is_empty()
    ));
    let mut g = setup(
        &[ESPER_SENTINEL],
        "any; seed=37; 1B Esper Sentinel; 0H Lightning Bolt; 0H Unsummon; \
         0B Mountain; 0B Island*2; libs Island*6",
    );
    exec(&mut g, "play 1 t=p1 pay=3 prio");
    check(&g, "stack=2");
    exec(&mut g, "play 2 t=0 pay=4 prio");
    check(&g, "stack=3");
    let d = g.next_choice();
    assert_eq!((d.player, d.reason), (PlayerId(0), Reason::OptionalEffect));
    check(&g, "zone 0=H1");
    let hand1 = g.hand_cards(1).len();
    exec(&mut g, "recover; opt y");
    let pay_d = g.req();
    assert!(
        matches!(&pay_d.shape, Shape::Pay { cost, .. } if cost.generic == 1.into() && cost.colored.is_empty())
    );
    exec(&mut g, "pay 5; settle");
    assert_eq!(g.hand_cards(1).len(), hand1);

    // Painful Truths (2 colors -> draw 2, lose 2), Bonehoard (1 GY creature -> 1/1 Germ),
    // Obuun (power 3 -> 3/3 animated Forest), Essence Pulse (+2 life -> -2/-2 kills Bears & Germ).
    let mut g = setup(
        &[PAINFUL_TRUTHS, BONEHOARD, ESSENCE_PULSE, OBUUN],
        "any; seed=37; life 0=20; 0H Painful Truths; 0H Bonehoard; 0H Essence Pulse; \
         0B Obuun, Mul Daya Ancestor; 0B Forest; 0B Island*2; 0B Swamp*9; \
         1B Grizzly Bears; 1G Grizzly Bears; libs Island*6",
    );
    exec(&mut g, "play 0 pay=7,5,6 check; play 1 pay=8,9,10,11 check");
    check(&g, "hand 0=3; life 0=18; tok 0:Phyrexian Germ Token=1");
    let germ = g.tokens(0, Some("Phyrexian Germ Token"))[0];
    assert_eq!(g.characteristics(germ).unwrap().power, Some(1.into()));
    exec(&mut g, "to_choice; chk step=BeginCombat; t 4; settle");
    check(&g, "pt 4=3/3");
    exec(&mut g, "to Main2; play 2 pay=12,13,14,15 check");
    check(&g, "life 0=20; zone 16=G1; tok 0:Phyrexian Germ Token=0");
}
