//! CR 301.5a/c, 303.4b, 604.1, 608.2c, 613.4c, 702.3b, 704.5n: enchanted/equipped statics and equipment counts.
use super::*;
use mtg_witness::{check, exec, record as r7, setup};

const PATRIOT: &str = r7!("6c44d62f-52de-446c-9824-6b474534a612");
const ENCHANTMENTIZE: &str = r7!("c1ad6624-ec54-48ce-b874-528a62e593a9");
const PACIFISM: &str = r7!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const SWIFTFOOT_BOOTS: &str = r7!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const NOVICE_KNIGHT: &str = r7!("916d2a0d-1c3e-4102-958d-524b6b4df509");
const BEQUEATHAL: &str = r7!("2a9054ce-7276-4030-901a-cf6aa18f2b62");
const GOLEM_SKIN_GAUNTLETS: &str = r7!("2a956224-8bdb-40d8-8405-2aa29eb228e0");

#[test]
fn equipped_and_enchanted_statics_track_live_attachments() {
    // Patriot: pumps other creatures only while equipped (not Pacifism); Enchantmentize unattaches Boots & drops bonus.
    let mut g = setup(
        &[PATRIOT, ENCHANTMENTIZE, PACIFISM, SWIFTFOOT_BOOTS],
        "0B Patriot, Young Avenger; 0B Grizzly Bears; 0B Swiftfoot Boots; 0H Pacifism; 0H Enchantmentize; 0B Plains*2; 0B Island*4; 0B Plains; libs Forest*6",
    );
    exec(
        &mut g,
        "chk pt 1=2/2; play 3 t=0 pay=5..=6 check; chk attach 3=0; chk pt 1=2/2",
    );
    let own = g.pt(g.obj(0)).0;
    exec(&mut g, "use 2 t=0 check; chk attach 2=0; chk pt 1=3/2");
    assert_eq!(g.pt(g.obj(0)).0, own);
    exec(
        &mut g,
        "play 4 t=0 pay=8..=11 check; chk attach 4=0; chk attach 2=-; chk zone 2=B; chk pt 1=2/2; recover",
    );
    assert!(
        !g.characteristics(g.obj(0))
            .unwrap()
            .has_type(CardKind::Creature)
    );

    // Novice Knight: defender can attack only while enchanted (Bequeathal) or equipped (Boots).
    for (step, can_atk) in [
        ("", false),
        ("play 3 t=0 pay=4 check; chk attach 3=0", true),
        ("use 2 t=0 check; chk attach 2=0", true),
    ] {
        let mut g = setup(
            &[NOVICE_KNIGHT, BEQUEATHAL, SWIFTFOOT_BOOTS],
            "0B Novice Knight; 0B Grizzly Bears; 0B Swiftfoot Boots; 0H Bequeathal; 0B Forest; 0B Plains; libs Forest*6",
        );
        exec(&mut g, step);
        let r = attackers(&mut g);
        g.checked_recoverable();
        let Shape::Pick { slots, .. } = &r.shape else {
            panic!("atk")
        };
        let offered: Vec<_> = slots
            .iter()
            .map(|s| match &r.candidates[s.subject.unwrap() as usize] {
                Candidate::Object { object } => *object,
                o => panic!("{o:?}"),
            })
            .collect();
        assert!(offered.contains(&g.obj(1)) && offered.contains(&g.obj(0)) == can_atk);
    }

    // Golem-Skin Gauntlets: counts Equipment on equipped creature; moving Boots lowers original holder.
    let mut g = setup(
        &[GOLEM_SKIN_GAUNTLETS, SWIFTFOOT_BOOTS],
        "0B Grizzly Bears; 0B Golem-Skin Gauntlets; 0B Swiftfoot Boots; 0B Grizzly Bears; 0B Plains*4; libs Forest*6",
    );
    exec(
        &mut g,
        "use 1 t=0 check; chk pt 0=3/2; use 2 t=0 check; chk pt 0=4/2; use 2 t=3 check; chk attach 2=3; chk pt 0=3/2; chk pt 3=2/2; recover",
    );
    check(&g, "attach 1=0");
}
