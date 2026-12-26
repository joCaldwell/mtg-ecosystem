//! Resolution-time free casts (hand, graveyard with exile rider, libraries), exile card copies,
//! suspend, and time travel.
//! CR 107.3b, 108.3, 110.2, 118.9, 402.3, 406.3, 601.3e, 608.2g, 614.1a, 701.56a, 702.62, 704.5e, 707.12.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const RISHKARS_EXPERTISE: &str = record!("97407cd0-2bd2-4074-94d3-4ec3d243fa78");
const GOBLIN_DARK_DWELLERS: &str = record!("bab0ab8d-74d2-49a3-b258-b93d19925d99");
const ETALI_PRIMAL_STORM: &str = record!("078def07-ae5d-4591-8db6-d156834aab97");
const MNEMONIC_DELUGE: &str = record!("56de4cdc-4db0-48ec-8a16-f66086507233");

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
    assert_eq!(
        casts(&d),
        offered.iter().map(|&c| g.obj(c)).collect::<Vec<_>>()
    );
    d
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

#[test]
fn resolution_free_casts_exile_copies_suspend_and_time_travel() {
    // Rishkar's Expertise free hand cast filtered by MV <= 5.
    let mut g = setup(
        &[RISHKARS_EXPERTISE],
        "seed=13; 0H Rishkar's Expertise; 0B Forest*6; 0B Grizzly Bears; 0H Lightning Bolt; 0H Colossal Dreadmaw; libs Island*4",
    );
    exec(&mut g, "play 0 pay=1..=6 prio");
    let d = offer(&mut g, &[8]);
    cast_card(&mut g, &d, 8);
    exec(&mut g, "choice; t p1; settle");
    check(&g, "life 1=37; zone 8=G0; zone 9=H0");

    // CR 402.3: seat 0 is asked whatever it holds, so nobody learns whether it could cast.
    crate::assert_pool_hidden(
        &[RISHKARS_EXPERTISE],
        [("Colossal Dreadmaw", 1), ("Lightning Bolt", 2)].map(|(held, offers)| {
            (format!("any; empty; 0H Rishkar's Expertise; 0B Forest*6; 0B Grizzly Bears; 0H {held}; 0H Forest; 0L Island*4"), offers)
        }),
        "play 0 pay=1..=6 prio; choice",
        "hand 0=4; zone 8=H0; zone 0=G0",
    );

    // Goblin Dark-Dwellers casts from graveyard with exile rider.
    let mut g = setup(
        &[GOBLIN_DARK_DWELLERS],
        "seed=13; 0H Goblin Dark-Dwellers; 0B Mountain*5; 0G Lightning Bolt; 0G Murder; 0G Grizzly Bears; 1B Grizzly Bears; libs Island*4",
    );
    exec(&mut g, "play 0 pay=1..=5 prio");
    assert_eq!(g.next_choice().objects_offered(), [g.obj(6), g.obj(7)]);
    exec(&mut g, "t 6");
    let d = offer(&mut g, &[6]);
    cast_card(&mut g, &d, 6);
    exec(&mut g, "choice; t p1; settle");
    check(&g, "life 1=37; zone 6=E; zone 7=G0");

    // Etali exiles top of each library and casts both free.
    let mut g = setup(
        &[ETALI_PRIMAL_STORM],
        "seed=13; step=BeginCombat; 0B Etali, Primal Storm; 1B Grizzly Bears; 0L Lightning Bolt; 1L Grizzly Bears; libs Island*4",
    );
    exec(&mut g, "atk 0->1");
    let d = offer(&mut g, &[2, 3]);
    cast_card(&mut g, &d, 3);
    let d = offer(&mut g, &[2]);
    cast_card(&mut g, &d, 2);
    exec(&mut g, "choice; t p1; settle");
    check(&g, "life 1=37; zone 2=G0; zone 3=B; ctrl 3=0");

    // Mnemonic Deluge: uncast card copies cease to exist in exile.
    let mut g = setup(
        &[MNEMONIC_DELUGE],
        "seed=13; 0H Mnemonic Deluge; 0B Island*9; 1G Lightning Bolt; libs Island*4",
    );
    exec(&mut g, "play 0 t=10 pay=1..=9 prio");
    let d = g.next_choice();
    let copies = casts(&d);
    assert_eq!(copies.len(), 3);
    cast_obj(&mut g, &d, copies[0]);
    exec(&mut g, "choice; leaves; t p1");
    assert_eq!(casts(&g.next_choice()), copies[1..]);
    exec(&mut g, "flag decline; settle");
    assert!(
        copies
            .iter()
            .all(|c| !g.state.rules.objects.contains_key(&c.card))
    );
    check(&g, "life 1=37; zone 0=E; zone 10=E");

    run_cases(&[
        (
            "CR 118.6: a printed zero can be paid while an absent cost needs suspend",
            &[
                record!("04cf02dc-f053-414e-87d8-1537f25bcbf4"),
                record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
            ],
            "any; 0H Lotus Bloom; 0H Ornithopter; libs Island*6",
            "req; chk can_cast 0=n; chk can_cast 1=y; exile_hand 0; pay -; req",
            "zone 0=E; ctr 0:time=3",
        ),
        (
            "CR 118.6, 702.62a: a suspended mass return resolves from exile",
            &[record!("3939fbe0-3be4-41ef-828d-c93f2cb33b4f")],
            "any; 0H Living End; 0B Swamp*4; 1G Grizzly Bears; 0B Llanowar Elves; libs Island*7",
            "req; chk can_cast 0=n; exile_hand 0; pay 1..=4; to_turn 0; to_turn 0; to_choice; cast 0; settle",
            "zone 0=G0; zone 5=B; ctrl 5=1; zone 6=G0",
        ),
        (
            "CR 118.6a, 702.62a: a tax applies to the free cast after suspend",
            &[
                record!("9728dec9-d482-4c7a-8cdc-44d010dc878d"),
                record!("09c96077-3804-4f12-a613-5bebc5e0413f"),
            ],
            "any; 0H Ancestral Vision; 0B Island; 0B Sphere of Resistance; libs Island*9",
            "req; chk can_cast 0=n; exile_hand 0; pay 1; to_turn 0; to_turn 0; to_turn 0; to_choice; recover; cast 0; t p1; pay 1; settle",
            "zone 0=G0; lib 1=2; tap 1=y",
        ),
    ]);

    // Suspend from hand (Search for Tomorrow) & on death (Epochrasite).
    for (card, board, exile, upkeeps, outcome) in [
        (
            record!("9cdc9f99-c6fa-40cd-90b0-e47d43a8cc3c"),
            "any; 0H Search for Tomorrow; 0B Forest; libs Island*7",
            "req; exile_hand 0; pay 1",
            "chk ctr 0:time=2; to_turn 0; chk ctr 0:time=1; recover",
            "chk zone 0=S",
        ),
        (
            record!("54e2d2ff-51d2-48a5-ab2e-7d9de8c78b7e"),
            "any; 0H Epochrasite; 0B Island*2; 0H Lightning Bolt; 0B Mountain; libs Island*7",
            "play 0 pay=1,2 check; play 3 t=0 pay=4 check",
            "chk ctr 0:time=3; chk has_kw 0=suspend; recover; to_turn 0; to_turn 0",
            "settle_stack; chk ctr 0:+1=3; chk has_kw 0=haste; chk no_kw 0=suspend",
        ),
    ] {
        let mut g = setup(&[card], board);
        exec(&mut g, exile);
        exec(&mut g, "req; chk zone 0=E");
        exec(&mut g, upkeeps);
        exec(&mut g, "to_choice; chk step=Upkeep; chk ctr 0:time=0");
        let d = offer(&mut g, &[0]);
        cast_card(&mut g, &d, 0);
        exec(&mut g, "req");
        exec(&mut g, outcome);
    }

    // Time travel removes/adds time counters then draws before last-counter trigger stacks.
    const SEARCH: &str = record!("9cdc9f99-c6fa-40cd-90b0-e47d43a8cc3c");
    const WIBBLY: &str = record!("5207621d-aecf-40ae-8108-2bd571e3a427");
    const BOMB: &str = record!("29062094-594d-4557-9496-11a15d7e3bb0");
    run_cases(&[(
        "time travel then draw",
        &[WIBBLY, SEARCH, BOMB],
        "any; 0H Search for Tomorrow; 0B Forest; 0H Wibbly-wobbly, Timey-wimey*2; 0B Island*4; 0B Time Bomb; 1B Time Bomb; libs Island*8",
        "req; exile_hand 0; pay 1; to_main 0; play 2 pay=4,5 prio; choice; pick -; req; chk hand 0=3; chk ctr 0:time=1; play 3 pay=6,7 prio; choice; chk offer_slot 0=0..2; pickc 0,8; choice; inst 1; choice; inst 0; req",
        "hand 0=3; ctr 0:time=0; ctr 8:time=2; ctr 9:time=1; stack=1; zone 3=G0",
    )]);
}

/// CR 107.3b, 118.9, 601.3e, 608.2g, 734.1: the quality is read as the ability resolves and tested on
/// the spell cast; a cast that isn't paid puts the card back where it was.
#[test]
fn casts_from_among_exiled_and_looked_at_cards() {
    run_cases(&[
        (
            "epic experiment casts two and buries the rest",
            &[
                record!("08bc10fd-8901-4836-ad4d-a867e1bcba77"),
                record!("0bbcb563-09b3-499d-a9cc-3a6d7501dd81"),
            ],
            "any; 0H Epic Experiment; 0B Island*2; 0B Mountain*3; 0L Lightning Bolt; 0L Collected Company; 0L Lightning Bolt; 0L Forest",
            "play 0 x=3 pay=1..=5 prio; choice; chk offer_count=3; chk can_cast 7=n; cast 6; t p1; choice; recover; chk offer_count=2; cast 8; t p1; req",
            "zone 7=G0; stack=2; zone 6=S; zone 8=S; lib_order 0=9",
        ),
        (
            "velomachus reads its power as the trigger resolves and an unpaid cast is offered again",
            &[
                record!("43832745-5d7d-4957-8e30-2072ad012564"),
                record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b"),
                record!("09c96077-3804-4f12-a613-5bebc5e0413f"),
                RISHKARS_EXPERTISE,
            ],
            "any; step=BeginCombat; 0B Velomachus Lorehold; 0B Sphere of Resistance; 0B Forest*3; 0H Giant Growth; 1B Grizzly Bears; 0L Lightning Bolt; 0L Brazen Borrower; 0L Rishkar's Expertise; 0L Storm Crow; 0L Island*4",
            "atk 0->1; cast 5; t 0; pay 2,3; choice; chk private 0=7; chk offer_count=4; chk can_cast 9=y; chk can_cast 8=n; chk can_cast_back 8=y; cast 7; t p1; chk reason=Pay; recover; finish; chk private 0=7; chk offer_count=4; chk lib_order 0=7,8,9,10,11,12,13,14; recover; cast 7; t p1; pay 4; settle",
            "life 1=37; zone 7=G0; lib 0=7",
        ),
        (
            // CR 301.7: a Vehicle need not be a creature to be a "Vehicle or artifact creature spell".
            "sanwell offers a noncreature Vehicle and an artifact creature, no other artifact or creature",
            &[
                record!("4884ad6c-2290-44fc-ab9e-6e6b75b2d69a"),
                record!("49136bdc-bc50-49a2-999a-1ef9c16ea130"),
                record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
            ],
            "any; step=BeginCombat; 0B Sanwell, Avenger Ace; 0B Island*2; 0L Smuggler's Copter; 0L Ornithopter; 0L Sol Ring; 0L Grizzly Bears; 0L Forest*4",
            "atk 0->1; choice; chk offer_count=3; chk can_cast 3=y; chk can_cast 4=y; cast 3; pay 1,2; settle; recover",
            "zone 3=B; lib 0=7; exile=0",
        ),
        (
            "a cast from sanwell's offer is cancelled, offered again and declined",
            &[
                record!("4884ad6c-2290-44fc-ab9e-6e6b75b2d69a"),
                record!("49136bdc-bc50-49a2-999a-1ef9c16ea130"),
            ],
            "any; step=BeginCombat; 0B Sanwell, Avenger Ace; 0B Island; 0L Smuggler's Copter; 0L Grizzly Bears*5; 0L Forest*4",
            "atk 0->1; choice; cast 2; mana 1; cancel; recover; chk tap 1=n; chk offer_count=2; chk can_cast 2=y; flag decline; to_main 1",
            "lib 0=10; exile=0",
        ),
    ]);
}

/// CR 400.3, 508.5, 601.2c, 608.2g, 614.1a: only cards in the named player's graveyard are offered,
/// and the spell goes to its owner's graveyard unless a rider exiles it.
#[test]
fn casts_a_target_from_a_named_players_graveyard() {
    run_cases(&[
        (
            "an opponent's graveyard, no rider",
            &[record!("36b67014-0507-4976-ad52-a2a36676197d")],
            "any; 0H Memory Plunder; 0B Swamp*4; 0G Lightning Bolt; 1G Lightning Bolt; 1G Grizzly Bears; 2G Lightning Bolt; libs Island*4",
            "cast 0; hyb B,B,B,B; chk offer_objs=6,8; t 6; pay 1..=4; choice; recover; restore; cast 6; t p1; settle",
            "life 1=37; zone 6=G1; zone 0=G0",
        ),
        (
            "the damaged player's graveyard, then exile",
            &[record!("fd36cc16-d3d9-4c9d-9d28-bbe7e5459d75")],
            "any; step=BeginCombat; 0B Wrexial, the Risen Deep; 0G Lightning Bolt; 1G Lightning Bolt; 2G Lightning Bolt; 2G Grizzly Bears; libs Island*4",
            "atk 0->2; to_choice; chk offer_objs=3; t 3; choice; recover; restore; cast 3; t p1; settle",
            "life 1=37; life 2=35; zone 3=E; zone 2=G1",
        ),
    ]);
}
