//! CR 110.4, 205.2a, 205.3, 301.7, 608.2c–d, 701.21a: resolution value choices (permanent type & card type).
use mtg_contracts::kir::{CardTypeName, ValueKind};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record as r7, setup};

const CREEPING_RENAISSANCE: &str = r7!("e2375f13-fd45-4087-abd1-c884acc6c736");
const WORLD_QUELLER: &str = r7!("2ac27b74-aa44-412d-8099-ace5009628f0");
const SMUGGLERS_COPTER: &str = r7!("49136bdc-bc50-49a2-999a-1ef9c16ea130");

fn next_choice(g: &mut Game, q: u64) -> Option<Decision<Rules>> {
    for _ in 0..16 {
        let d = Driver::request(g, q);
        if d.reason != Reason::Priority {
            return Some(d);
        }
        if g.state.rules.stack.is_empty() {
            g.checked_recoverable();
            return None;
        }
        g.reply(
            &d,
            d.pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap(),
        );
    }
    panic!("no boundary within 16 passes")
}

fn pick_type(g: &mut Game, d: &Decision<Rules>, want_all: &[CardTypeName], kind: CardTypeName) {
    assert_eq!(
        (d.player, &d.reason),
        (
            PlayerId(0),
            &Reason::ChooseValue {
                kind: ValueKind::CardType
            }
        )
    );
    let offered: Vec<_> = d
        .candidates
        .iter()
        .map(|c| match c {
            Candidate::CardType { kind } => *kind,
            o => panic!("{o:?}"),
        })
        .collect();
    assert_eq!(offered, want_all);
    g.checked_recoverable();
    g.reply(d, d.pick_one(&Candidate::CardType { kind }).unwrap());
}

#[test]
fn creeping_renaissance_and_world_queller_card_type_choices() {
    for q in [1, u64::MAX] {
        // Creeping Renaissance: offers PERMANENT types only; returns uncrewed Vehicle + artifact creature for Artifact, or Land only.
        for (kind, ret) in [
            (CardTypeName::Artifact, &[8u32, 9][..]),
            (CardTypeName::Land, &[11][..]),
        ] {
            let mut g = setup(
                &[CREEPING_RENAISSANCE, WORLD_QUELLER, SMUGGLERS_COPTER],
                "0H Creeping Renaissance; 0B Forest*7; 0G Smuggler's Copter; 0G Darksteel Myr; 0G Grizzly Bears; 0G Island; 0G Murder; 1G Sol Ring; libs Island*4",
            );
            exec(&mut g, "cast 0; pay 1..=5");
            let d = next_choice(&mut g, q).unwrap();
            pick_type(&mut g, &d, &CardTypeName::PERMANENT, kind);
            assert!(next_choice(&mut g, q).is_none());
            for c in 8..=12 {
                assert_eq!(
                    g.card_zone(c),
                    Some(if ret.contains(&c) {
                        Zone::Hand { owner: PlayerId(0) }
                    } else {
                        Zone::Graveyard { owner: PlayerId(0) }
                    })
                );
            }
            check(&g, "zone 13=G1; zone 0=G0");
        }

        // World Queller: optional may + ALL card types; choosing Artifact makes P0 sacrifice Copter and P1 choose between Sol Ring & Darksteel Myr.
        let mut g = setup(
            &[CREEPING_RENAISSANCE, WORLD_QUELLER, SMUGGLERS_COPTER],
            "step=Untap; unstarted; 0B World Queller; 0B Smuggler's Copter; 1B Sol Ring; 1B Darksteel Myr; 1B Grizzly Bears; libs Island*4",
        );
        exec(&mut g, "to Upkeep; chk stack=1");
        let may = next_choice(&mut g, q).unwrap();
        assert_eq!(
            (may.player, &may.reason),
            (PlayerId(0), &Reason::OptionalEffect)
        );
        g.checked_recoverable();
        g.reply(
            &may,
            may.pick_one(&Candidate::Flag { flag: Flag::Accept })
                .unwrap(),
        );
        let d = next_choice(&mut g, q).unwrap();
        pick_type(&mut g, &d, &CardTypeName::ALL, CardTypeName::Artifact);
        let (copter, ring, myr) = (g.obj(1), g.obj(2), g.obj(3));
        let mut chose = vec![];
        while let Some(d) = next_choice(&mut g, q) {
            g.checked_recoverable();
            let off = d.objects_offered();
            chose.push((d.player, off.clone()));
            Driver::pick_object(&mut g, off[0]);
        }
        assert!(chose.iter().any(|(p, _)| *p == PlayerId(1)));
        let (p0_want, p1_want) = ([copter], [ring, myr]);
        for (p, off) in &chose {
            assert_eq!(
                off,
                if *p == PlayerId(0) {
                    &p0_want[..]
                } else {
                    &p1_want[..]
                }
            );
        }
        check(&g, "zone 1=G0; zone 2=G1; zone 0=B; zone 3=B; zone 4=B");
    }
}
