//! Resolution-time free casts (hand, split, X=0, graveyard with exile rider, libraries) and
//! card copies cast from exile that cease when uncast.
//! CR 107.3b, 108.3, 110.2, 118.9, 406.3, 601.3e, 608.2g, 614.1a, 704.5e, 707.12, 709.3a.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const RISHKARS_EXPERTISE: &str = record!("97407cd0-2bd2-4074-94d3-4ec3d243fa78");
const GOBLIN_DARK_DWELLERS: &str = record!("bab0ab8d-74d2-49a3-b258-b93d19925d99");
const ETALI_PRIMAL_STORM: &str = record!("078def07-ae5d-4591-8db6-d156834aab97");
const MIND_SPRING: &str = record!("3428287b-cfd5-45bc-b5f9-1e3f5a425a68");
const ISOCHRON_SCEPTER: &str = record!("ddd649f4-dbaf-48ec-8ff7-95581257772d");
const MNEMONIC_DELUGE: &str = record!("56de4cdc-4db0-48ec-8a16-f66086507233");
const ASSAULT_BATTERY: &str = record!("fcdeb83f-531c-4087-9254-7f19eb065f00");

fn casts(d: &Decision<Rules>) -> Vec<ObjectId> {
    d.candidates
        .iter()
        .filter_map(|c| match c {
            Candidate::Action {
                action: Action::Cast { card },
            } => Some(*card),
            _ => None,
        })
        .collect()
}

fn offer(g: &mut Game, offered: &[u32]) -> Decision<Rules> {
    let d = g.next_choice();
    assert_restorable(g);
    assert!(
        d.player == PlayerId(0)
            && d.reason == Reason::OptionalEffect
            && d.candidates.contains(&Candidate::Flag {
                flag: Flag::Decline
            })
    );
    assert_eq!(
        casts(&d),
        offered.iter().map(|&c| g.obj(c)).collect::<Vec<_>>()
    );
    d
}

fn free(g: &mut Game) {
    let d = g.req();
    let Shape::Pay { cost, .. } = &d.shape else {
        panic!("{d:?}")
    };
    assert!(
        d.reason == Reason::Mana { source: None }
            && cost.generic == Quantity::zero()
            && cost.colored.is_empty()
    );
    exec(g, "pay -");
}

fn cast_obj(g: &mut Game, d: &Decision<Rules>, card: ObjectId) {
    g.reply(
        d,
        d.pick_one(&Candidate::Action {
            action: Action::Cast { card },
        })
        .unwrap(),
    );
}

fn cast_card(g: &mut Game, d: &Decision<Rules>, card: u32) {
    let obj = g.obj(card);
    cast_obj(g, d, obj);
}

fn exiled(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Exile)
        .count()
}

/// CR 107.3b, 118.9, 608.2g, 614.1a, 704.5e, 707.12, 709.3a: Rishkar's Expertise (hand filter,
/// split halves, X=0), Dark-Dwellers (GY + exile rider), Etali, Isochron Scepter, and Mnemonic Deluge.
#[test]
fn resolution_free_casts_and_exile_card_copies() {
    let mut g = setup(
        &[RISHKARS_EXPERTISE],
        "seed=13; 0H Rishkar's Expertise; 0B Forest*6; 0B Grizzly Bears; 0H Lightning Bolt; 0H Colossal Dreadmaw; libs Island*4",
    );
    exec(&mut g, "play 0 pay=1,2,3,4,5,6 prio");
    let d = offer(&mut g, &[8]);
    check(&g, "hand 0=4");
    cast_card(&mut g, &d, 8);
    exec(&mut g, "choice; t p1");
    free(&mut g);
    assert_eq!(g.req().reason, Reason::Priority);
    check(&g, "stack=1; zone 0=G0");
    exec(&mut g, "settle");
    check(&g, "life 1=37; zone 8=G0; zone 9=H0");

    let mut g = setup(
        &[RISHKARS_EXPERTISE, ASSAULT_BATTERY],
        "any; seed=13; 0H Rishkar's Expertise; 0B Forest*6; 0B Grizzly Bears; 0H Assault; libs Island*4",
    );
    exec(&mut g, "play 0 pay=1,2,3,4,5,6 prio");
    let d = offer(&mut g, &[8]);
    let back = Candidate::Action {
        action: Action::CastBackFace { card: g.obj(8) },
    };
    g.reply(&d, d.pick_one(&back).unwrap());
    free(&mut g);
    exec(&mut g, "settle");
    check(&g, "zone 8=G0; tok 0=1");

    let mut g = setup(
        &[RISHKARS_EXPERTISE, MIND_SPRING],
        "seed=13; 0H Rishkar's Expertise; 0B Forest*6; 0B Grizzly Bears; 0H Mind Spring; libs Island*4",
    );
    exec(&mut g, "play 0 pay=1,2,3,4,5,6 prio");
    let d = offer(&mut g, &[8]);
    cast_card(&mut g, &d, 8);
    free(&mut g);
    exec(&mut g, "settle");
    check(&g, "zone 8=G0; hand 0=2");

    let mut g = setup(
        &[GOBLIN_DARK_DWELLERS],
        "seed=13; 0H Goblin Dark-Dwellers; 0B Mountain*5; 0G Lightning Bolt; 0G Murder; 0G Grizzly Bears; 1B Grizzly Bears; libs Island*4",
    );
    exec(&mut g, "play 0 pay=1,2,3,4,5 prio");
    assert_eq!(g.next_choice().objects_offered(), [g.obj(6), g.obj(7)]);
    exec(&mut g, "t 6");
    let d = offer(&mut g, &[6]);
    cast_card(&mut g, &d, 6);
    exec(&mut g, "choice; t p1");
    free(&mut g);
    exec(&mut g, "settle");
    check(&g, "life 1=37; zone 6=E; zone 7=G0");

    let mut g = setup(
        &[ETALI_PRIMAL_STORM],
        "seed=13; step=BeginCombat; 0B Etali, Primal Storm; 1B Grizzly Bears; 0L Lightning Bolt; 1L Grizzly Bears; libs Island*4",
    );
    exec(&mut g, "atk 0->1");
    let d = offer(&mut g, &[2, 3]);
    check(&g, "zone 2=E; zone 3=E");
    cast_card(&mut g, &d, 3);
    free(&mut g);
    let d = offer(&mut g, &[2]);
    cast_card(&mut g, &d, 2);
    exec(&mut g, "choice; t p1");
    free(&mut g);
    exec(&mut g, "settle");
    check(&g, "life 1=37; zone 2=G0; zone 3=B; ctrl 3=0");

    // Isochron Scepter & Mnemonic Deluge: uncast card copies cease to exist in exile.
    let mut g = setup(
        &[ISOCHRON_SCEPTER],
        "seed=13; 0H Isochron Scepter; 0H Lightning Bolt; 0B Island*4; libs Island*4",
    );
    exec(
        &mut g,
        "play 0 pay=2,3 prio; choice; pickc 1; settle; use 0 pay=4,5 prio; choice; flag accept",
    );
    let d = g.next_choice();
    let [copy] = casts(&d)[..] else { panic!() };
    assert!(exiled(&g) == 2 && copy.card != CardId(1));
    exec(&mut g, "flag decline; settle");
    assert!(!g.state.rules.objects.contains_key(&copy.card) && exiled(&g) == 1);
    check(&g, "zone 1=E");

    let mut g = setup(
        &[MNEMONIC_DELUGE],
        "seed=13; 0H Mnemonic Deluge; 0B Island*9; 1G Lightning Bolt; libs Island*4",
    );
    exec(&mut g, "play 0 t=10 pay=1,2,3,4,5,6,7,8,9 prio");
    let d = g.next_choice();
    let copies = casts(&d);
    assert!(d.reason == Reason::OptionalEffect && copies.len() == 3);
    check(&g, "zone 10=E");
    cast_obj(&mut g, &d, copies[0]);
    exec(&mut g, "choice; t p1");
    free(&mut g);
    assert_eq!(casts(&g.next_choice()), copies[1..]);
    exec(&mut g, "flag decline; settle");
    assert!(
        copies
            .iter()
            .all(|c| !g.state.rules.objects.contains_key(&c.card))
            && exiled(&g) == 2
    );
    check(&g, "life 1=37; zone 0=E; zone 10=E");
}
