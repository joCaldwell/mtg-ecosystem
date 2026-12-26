//! Spell total cost counting announced targets and variable target bounds.
//! CR 115.3, 115.6, 601.2b/c/f, 608.2b/d.
use super::*;
use mtg_witness::{exec, run_cases, setup};

const KIORAS_DISMISSAL: &str = record!("6f866b14-dcdd-4c7d-b935-6db431d83b86");
const CONSIGN_TO_DUST: &str = record!("8ac493f2-9519-44d7-b6ac-8c020ad2cede");
const SPHERE_OF_RESISTANCE: &str = record!("09c96077-3804-4f12-a613-5bebc5e0413f");
const HINATA_DAWN_CROWNED: &str = record!("aee473c7-c659-421c-96b5-05f57ca2ed97");
const AGONY_WARP: &str = record!("377c217b-ddad-4e1a-9122-f347113d3dfa");
const SWAY_OF_ILLUSION: &str = record!("9a7e2298-8855-43a7-8cb1-4b31e4058c3f");
const PHALANX_FORMATION: &str = record!("799e7bb4-b03c-4568-b321-7810868bdcd7");
const DWARVEN_SONG: &str = record!("29b7a220-cfcf-4b44-a5fb-737fd47d46cb");
const WAVE_OF_INDIFFERENCE: &str = record!("932a47fa-9b78-4c7b-8df8-65e0309d663c");
const PRICE_OF_FAME: &str = record!("45d5cd4c-7285-4507-8cbf-eace7a734f41");
const METEOR_BLAST: &str = record!("0ba1837b-67a1-40d1-b617-8c94834d02ba");
const COMET_STORM: &str = record!("9c2b262b-53c0-41a1-8f1a-0c336453d4bf");
const RAFT_SECURITY_OFFICER: &str = record!("60754d4b-2add-4928-8d30-8ce9c0f54f91");

#[test]
fn target_count_cost_locking_hinata_and_variable_targets() {
    run_cases(&[
        (
            "consign to dust locks 4GG and paid stays unchanged if a target dies in response",
            &[CONSIGN_TO_DUST],
            "any; 0H Consign to Dust; 0B Forest*6; 1B Sol Ring; 2B Glorious Anthem; 1H Shatter; 1B Mountain*2; libs Island*2",
            "cast 0; t 7,8; req; chk cost=4+G,G; pay 1..=6; pass; cast 9; t 7; pay 10,11; settle",
            "zone 7=G1; zone 8=G2; zone 0=G0",
        ),
        (
            "sway of illusion zero targets resolves; partial bounce skips departed member; sole target fizzles",
            &[SWAY_OF_ILLUSION],
            "any; 0H Sway of Illusion; 0B Island*5; 0B Grizzly Bears; 1B Llanowar Elves; 2B Storm Crow; 3B Grizzly Bears; 1H Unsummon; 1B Island; libs Island*2",
            "cast 0; t 6,7,8; pay 1,2; pass; cast 10; t 7; pay 11; choice; col W; settle",
            "hand 0=1; zone 0=G0; zone 7=H1; col 6=W; col 8=W; col 9=G",
        ),
        (
            "sway of illusion fizzles when sole target leaves and draws nothing",
            &[SWAY_OF_ILLUSION],
            "any; 0H Sway of Illusion; 0B Island*5; 0B Grizzly Bears; 1B Llanowar Elves; 1H Unsummon; 1B Island; libs Island*2",
            "cast 0; t 7; pay 1,2; pass; cast 8; t 7; pay 9; settle",
            "hand 0=0; zone 0=G0; zone 7=H1; col 6=G",
        ),
        (
            "phalanx formation strive grants double strike to chosen subset",
            &[PHALANX_FORMATION],
            "any; 0H Phalanx Formation; 0B Plains*5; 0B Grizzly Bears; 1B Llanowar Elves; 2B Storm Crow; libs Island*2",
            "cast 0; t 6,8; req; chk cost=3+W,W; pay 1..=5; settle",
            "zone 0=G0; has_kw 6=double strike; no_kw 7=double strike; has_kw 8=double strike",
        ),
        (
            "kiora's dismissal strive with sphere of resistance locks 1UUU for 3 targets",
            &[KIORAS_DISMISSAL, SPHERE_OF_RESISTANCE],
            "any; 0H Kiora's Dismissal; 0B Island*4; 1B Glorious Anthem; 2B Dega Sanctuary; 3B Glorious Anthem; 1B Sphere of Resistance; libs Island*2",
            "cast 0; t 5,6,7; req; chk cost=1+U,U,U; recover; pay 1..=4; settle",
            "zone 5=H1; zone 6=H2; zone 7=H3; zone 0=G0",
        ),
        (
            "hinata reduces own spells and taxes opponent spells per target",
            &[HINATA_DAWN_CROWNED, CONSIGN_TO_DUST, AGONY_WARP],
            "any; 0H Consign to Dust; 1H Agony Warp; 0B Hinata, Dawn-Crowned; 2B Grizzly Bears; 2B Sol Ring; 2B Glorious Anthem; libs Island*2",
            "cast 0; t 4,5; req; chk cost=2+G,G; pay -; pass; cast 1; t 3 | 3; req; chk cost=2+U,B",
            "reason=Pay",
        ),
        (
            "price of fame and raft security officer reduce cost once targeting a match, and the payment goes back to the targets",
            &[PRICE_OF_FAME, RAFT_SECURITY_OFFICER],
            "any; 0H Price of Fame; 0B Swamp*2; 1B Kamahl, Pit Fighter; 0B Raft Security Officer; 0B Plains; 1B Grizzly Bears; libs Island*4",
            "cast 0; chk target_prices=3:1+B 4:3+B! 6:3+B!; t 6; chk back=targets; back; chk reason=Targets; restore; t 3; req; chk cost=1+B; pay 1,2; to_choice; pick -; order 0,1; settle; act 4; chk target_prices=4:1 6:1; t 6; back; t 6; req; chk cost=1; pay 5; settle",
            "zone 3=G1; tap 6=y; tap 5=y",
        ),
        (
            "dwarven song uncastable without creatures",
            &[DWARVEN_SONG],
            "any; 0H Dwarven Song; 0B Mountain*2; libs Island*2",
            "",
            "can_cast 0=n",
        ),
        (
            "meteor blast damages a player and a creature as one event",
            &[METEOR_BLAST],
            "any; 0H Meteor Blast; 0B Mountain*5; 1B Vampire Nighthawk; libs Island*2",
            "cast 0; x 2; t p1,6; pay 1..=5; settle; recover",
            "life 1=36; zone 6=G1; zone 0=G0",
        ),
        (
            "CR 608.2b: meteor blast still damages the player when the creature is gone",
            &[METEOR_BLAST],
            "any; 0H Meteor Blast; 0B Mountain*5; 1B Vampire Nighthawk; 1H Unsummon; 1B Island; libs Island*2",
            "cast 0; x 2; t 6,p2; pay 1..=5; pass; cast 7; t 6; pay 8; settle",
            "life 2=36; zone 6=H1; zone 0=G0",
        ),
        (
            "comet storm kicked twice deals X to exactly three different targets",
            &[COMET_STORM],
            "any; 0H Comet Storm; 0B Mountain*6; 1B Grizzly Bears; libs Island*2",
            "cast 0; add_cost kicker,kicker; x 2; chk offer_slot 0=3..3; restore; t p1,7,p3; restore; pay 1..=6; recover; settle",
            "life 1=38; life 2=40; life 3=38; zone 7=G1",
        ),
    ]);

    // CR 601.2b-c: X is at most the targets there are, players included.
    let mut g = setup(
        &[METEOR_BLAST],
        "0H Meteor Blast; 0B Mountain*9; 1B Vampire Nighthawk",
    );
    exec(&mut g, "cast 0");
    let most = Some(Quantity::from(5));
    assert!(matches!(g.next_test_decision().shape, Shape::Number { max, .. } if max == most));

    // Wave of Indifference: X creatures can't block this turn.
    let mut g = setup(
        &[WAVE_OF_INDIFFERENCE],
        "any; 0H Wave of Indifference; 0B Mountain*4; 0B Grizzly Bears; 1B Grizzly Bears; 1B Storm Crow; libs Island*2",
    );
    exec(
        &mut g,
        "cast 0; x 2; t 6,7; pay 1..=3; settle_stack; restore",
    );
    let d = crate::evasion::attack(&mut g, &[5]);
    assert!(
        crate::evasion::offered(&g, &d)
            .into_iter()
            .all(|(_, a)| a.is_empty())
    );
}

#[test]
fn live_proposal_prices() {
    run_cases(&[
        (
            "CR 601.3b: outside main phase only the commander opens the Aura's timing",
            &[record!("8e589dca-d31e-4d2f-81b1-18e5f9198795")],
            "any; 0H Timely Ward; 0B! Isamaru, Hound of Konda; 0B Grizzly Bears; 0B Plains*3; libs Island*6",
            "to BeginCombat; cast 0; req; restore; chk offer_objs=1; t 1; pay 3..=5; settle; recover",
            "attach 0=1",
        ),
        (
            "CR 115.3: two target instances on one creature give one discount",
            &[
                record!("70d2f5f7-f727-48e1-9532-8d365b1c1ae5"),
                AGONY_WARP,
                SPHERE_OF_RESISTANCE,
            ],
            "any; 0B Battlefield Thaumaturge; 0H Agony Warp; 1B Grizzly Bears; 0B Sphere of Resistance*2; 0B Island*2; 0B Swamp; libs Forest*5",
            "cast 1; t 2 | 2; req; restore",
            "cost=1+U,B",
        ),
        (
            "CR 601.2f: the caster locks a reduction equal to the holder's power",
            &[
                record!("a9ab17ce-ba07-4ce8-99f9-9c4c633957f7"),
                record!("62879f3d-ed6d-4004-8196-f3fd7f614695"),
            ],
            "any; 0B Vadrik, Astral Archmage; 0H Cone of Flame; 0B Mountain*4; libs Island*5",
            "cast 1; t p1,p2,p3; req; recover",
            "cost=2+R,R",
        ),
        (
            "CR 602.2b: a loyalty cost is distinct from other activations",
            &[
                record!("15d38195-b661-42c1-82c9-1af2a3ba2ea5"),
                record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba"),
            ],
            "any; 1B Eidolon of Obstruction; 0B Jace Beleren; 0B Island; libs Island*6",
            "act 1.0; req",
            "cost=1",
        ),
        (
            "CR 601.2b, 601.2i: the first kicked spell reads the proposal and the next reads its payment",
            &[
                record!("a9596b05-e0bb-4e70-82fe-5db60f87bf3d"),
                record!("eb44b65d-6b56-4f20-a4fb-c5dd147a54c4"),
            ],
            "any; 0B Vine Gecko; 0H Skyclave Relic*2; 0B Forest*11; libs Forest*8",
            "cast 1; add_cost kicker; req; chk cost=5; pay 3..=7; settle; cast 2; add_cost kicker; req; restore",
            "cost=6",
        ),
    ]);
}
