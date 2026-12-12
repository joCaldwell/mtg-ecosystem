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

/// CR 400.7a, 406.3, 603.4, 702.62: public exile, owner's upkeeps,
/// optional free cast, haste on the permanent and a spell exiling itself.
#[test]
fn suspend_from_hand_and_resolving_spell() {
    for (card, board, exile, upkeeps, outcome) in [
        (
            record!("9cdc9f99-c6fa-40cd-90b0-e47d43a8cc3c"),
            "any; 0H Search for Tomorrow; 0B Forest; libs Island*7",
            "req; exile_hand 0; pay 1",
            "chk ctr 0:time=2; to_turn 0; chk ctr 0:time=1; recover",
            "chk zone 0=S",
        ),
        (
            record!("1732cd31-1393-426f-a2fe-9b6b3f27136b"),
            "any; 0H Durkwood Baloth; 0B Forest; 0H Reality Ripple; 0B Island*2; libs Island*7",
            "req; exile_hand 0; pay 1",
            "to_turn 0; to_turn 0; to_turn 0; to_turn 0",
            "chk has_kw 0=haste; settle_stack; chk zone 0=B; chk has_kw 0=haste; \
             play 2 t=0 pay=3,4 check; chk phased 0=y; to_turn 0; chk phased 0=n; chk no_kw 0=haste",
        ),
        (
            record!("54e2d2ff-51d2-48a5-ab2e-7d9de8c78b7e"),
            "any; 0H Epochrasite; 0B Island*2; 0H Lightning Bolt; 0B Mountain; libs Island*7",
            "play 0 pay=1,2 check; chk ctr 0:+1=0; play 3 t=0 pay=4 check",
            "chk ctr 0:time=3; chk has_kw 0=suspend; recover; to_turn 0; to_turn 0",
            "settle_stack; chk ctr 0:+1=3; chk has_kw 0=haste; chk no_kw 0=suspend",
        ),
        (
            record!("1773c4e8-dc08-482a-9f26-30ef96c5b200"),
            "any; 0H Inspiring Refrain; 0B Island*3; libs Island*7",
            "req; exile_hand 0; pay 1,2,3",
            "to_turn 0; to_turn 0",
            "settle_stack; chk zone 0=E; chk ctr 0:time=3",
        ),
    ] {
        let mut g = setup(
            &[card, record!("504d5c29-7c37-4c31-8549-2a49eeef74c8")],
            board,
        );
        exec(&mut g, exile);
        exec(&mut g, "req; chk zone 0=E");
        assert!(
            g.observe_seat(1)
                .view
                .objects
                .iter()
                .any(|o| o.zone == Zone::Exile
                    && o.oracle_id == g.state.rules.cards[&CardId(0)].oracle_id
                    && !o.face_down)
        );
        exec(&mut g, upkeeps);
        exec(&mut g, "to_choice; chk step=Upkeep; chk ctr 0:time=0");
        let d = offer(&mut g, &[0]);
        cast_card(&mut g, &d, 0);
        free(&mut g);
        exec(&mut g, "req");
        exec(&mut g, outcome);
    }
}

/// CR 614.12, 400.7d: the incoming controller cast this card from their hand.
#[test]
fn cast_from_own_hand_entry() {
    mtg_witness::run(
        &[record!("0b7e950a-89e1-4ec4-94af-5af2f1252b12")],
        "any; 0H Patched Plaything; 0B Plains*3; libs Island*4",
        "play 0 pay=1,2,3 check",
        "ctr 0:-1=2",
    );
}

/// CR 701.56a, 603.3, 608.2c: an empty selection still draws, and
/// drawing finishes before a last-counter trigger goes on the stack.
#[test]
fn time_travel() {
    const SEARCH: &str = record!("9cdc9f99-c6fa-40cd-90b0-e47d43a8cc3c");
    const WIBBLY: &str = record!("5207621d-aecf-40ae-8108-2bd571e3a427");
    const BEETLE: &str = record!("247a0c13-c611-4c00-bedf-ecf7ea6bb956");
    const BOMB: &str = record!("29062094-594d-4557-9496-11a15d7e3bb0");
    mtg_witness::run_cases(&[
        (
            "owner concedes during the counter decision",
            &[WIBBLY, BOMB],
            "any; 1>0B Time Bomb; 0H Wibbly-wobbly, Timey-wimey; 0B Island*2; libs Island*8",
            "to_main 0; play 1 pay=2,3 prio; choice; pickc 0; choice; chk offer_count=2; concede 1; req",
            "zone 1=G0; hand 0=2; stack=0",
        ),
        (
            "time travel then draw",
            &[WIBBLY, SEARCH, BOMB],
            "any; 0H Search for Tomorrow; 0B Forest; 0H Wibbly-wobbly, Timey-wimey*2; 0B Island*4; 0B Time Bomb; 1B Time Bomb; libs Island*8",
            "req; exile_hand 0; pay 1; to_main 0; play 2 pay=4,5 prio; choice; pick -; req; chk hand 0=3; chk ctr 0:time=1; play 3 pay=6,7 prio; choice; chk offer_slot 0=0..2; pickc 0,8; choice; inst 1; choice; inst 0; req",
            "hand 0=3; ctr 0:time=0; ctr 8:time=2; ctr 9:time=1; stack=1; zone 3=G0",
        ),
        (
            "combat damage",
            &[BEETLE, SEARCH],
            "any; 0H Search for Tomorrow; 0B Forest; 0B Time Beetle; libs Island*8",
            "req; exile_hand 0; pay 1; to_turn 0; to Attackers; atk 2->1; to_choice; pickc 0; choice; inst 1; to_choice; cast 0; pay -; req",
            "zone 0=S; stack=1",
        ),
    ]);
}
