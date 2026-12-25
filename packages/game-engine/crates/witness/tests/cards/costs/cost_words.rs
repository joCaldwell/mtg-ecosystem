//! Costs with a name of their own: {Q} (CR 107.6), behold (701.4), exert
//! (701.43), collect evidence (701.59), mill (701.17), bargain (702.166) and
//! teamwork.
use mtg_witness::{record, run_cases};

#[test]
fn named_costs() {
    run_cases(&[
        (
            "a graveyard too small for the evidence counters the spell, a larger one pays",
            &[record!("35b3ae1c-4116-49b0-89a9-7332fe9bbff0")],
            "any; 1B Axebane Ferox; 0H Lightning Bolt*3; 0B Mountain*3; 0G Grizzly Bears; libs Forest*9",
            "play 1 t=0 pay=4; settle_stack; chk zone 1=G0; play 2 t=0 pay=5; settle_stack; chk zone 2=G0; play 3 t=0 pay=6 prio; to_choice; recover; opt y; pickc 7,1,2; settle_stack",
            "zone 7=E; zone 1=E; zone 2=E; dmg 0=3",
        ),
        (
            "the Dragon was beheld, wherever it is now",
            &[
                record!("8d84a706-080c-4fb2-b1b9-3dbb3294fb7b"),
                record!("3f48f6a7-906d-4287-8440-06bfabc93b89"),
            ],
            "any; 0B Dragon Hatchling; 0H Osseous Exhale; 0H Unsummon; 0B Plains*2; 0B Island; 0B Grizzly Bears; libs Forest*9",
            "to Attackers; atk 6->1; cast 1; add_cost 0; t 6; pay 3,4; pickc 0; recover; play 2 t=0 pay=5; settle_stack",
            "zone 0=H0; zone 6=G0; life 0=42",
        ),
        (
            "a copy of a bargained spell is bargained",
            &[
                record!("9588a7fd-bbe5-4a81-9a7e-d8e8f6c0537d"),
                record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb"),
                record!("980e1721-3717-4425-95a4-938dbf2ac661"),
            ],
            "any; 0H Candy Grapple; 0H Twincast; 0B Swamp*2; 0B Island*2; 0B Sol Ring; 1B Yargle and Multani; libs Forest*9",
            "cast 0; add_cost 0; t 7; pay 2,3; pickc 6; cast 1; t s0; pay 4,5; pass 4; req; chk zone 1=G0; pass 4; req",
            "zone 6=G0; pt 7=13/1; stack=1",
        ),
        (
            "an ability that mills as a cost uses the stack, and needs a card to mill",
            &[record!("9e1b0034-bd2c-4412-8d81-db3306c8814f")],
            "any; 0B Deranged Assistant*2; 0L Forest",
            "chk can_mana 0=n; act 0; req; chk stack=1; chk zone 2=G0; chk mana 0=-; chk can_act 1=n; settle_stack",
            "mana 0=C:1",
        ),
        (
            "teamwork is offered only when both modes can be chosen",
            &[record!("5f97d49c-d0fa-4776-9455-93c1a172cd83")],
            "any; 0H HULK SMASH!*2; 0B Mountain*4; 0B Grizzly Bears*2; 1B Sol Ring; 1B Grizzly Bears; libs Forest*9",
            "cast 0; add_cost 0; t 8,6,9; pay 2,3; pickc 6,7; settle_stack; chk zone 8=G1; chk zone 9=G1; chk tap 6=y; chk can_cast 1=n",
            "zone 1=H0",
        ),
        (
            "only a tapped creature pays {Q}",
            &[record!("ad97333e-733c-402f-8ca3-e836c96b843c")],
            "any; 0B Pili-Pala; 0B Forest*2; libs Forest*9",
            "chk can_mana 0=n; to Attackers; atk 0->1; mana 0; pay 1,2; col R; req",
            "tap 0=n; mana 0=R:1",
        ),
        (
            "an exerted creature stays tapped through its next untap step",
            &[record!("6f377da9-7d7b-4407-8846-75a12b4dd72d")],
            "any; 0B Hope Tender; 0B Forest*3; libs Forest*9",
            "act 0.1; t 2,3; pay 1; settle_stack; to_main 1; to_main 0",
            "tap 0=y; tap 1=n",
        ),
    ]);
}

#[test]
fn several_things_in_one_cost() {
    run_cases(&[
        (
            "one creature of all three colors is only one of the three to sacrifice",
            &[
                record!("9e4db334-4698-4986-820f-1daf1bffda83"),
                record!("3a105959-dfce-4202-b37f-ae635dfcb30b"),
            ],
            "any; 0B Angel's Herald; 0B Empyrial Archangel; 0H Grizzly Bears; 0B Plains*3; 0B Forest*2; libs Forest*9",
            "chk can_act 0=n; play 2 pay=6,7; settle_stack; act 0; pay 3,4,5; pickc 2; pickc 0; pickc 1; pick 0; req; recover",
            "zone 0=G0; zone 1=G0; zone 2=G0",
        ),
        (
            "another creature or an artifact",
            &[record!("fad0118b-d046-4ee7-87d9-e6799f70a7a8")],
            "any; 0B Elite Headhunter; 0B Mountain*6; 0B Sol Ring; 1B Grizzly Bears; libs Forest*9",
            "act 0; hyb R,R,R; t 8; pay 1,2,3; pickc 7; settle_stack; chk can_act 0=n",
            "zone 0=B; zone 7=G0; zone 8=G1",
        ),
        (
            "turned face up by returning two Islands",
            &[record!("ee042d57-dfca-4639-aa3f-7c7c9336ff57")],
            "any; 0H Fathom Seer; 0B Island*3; 0B Forest; libs Forest*9",
            "cast_down 0; pay 1,2,3; settle_stack; face_up 0; pickc 1,2; settle_stack",
            "zone 1=H0; zone 2=H0; zone 3=B; pt 0=1/3; hand 0=4",
        ),
        (
            "kicked with the second of its two kickers only",
            &[record!("e96e68b4-cb32-4b75-a885-e1781f4b74ab")],
            "any; 0H Nightscape Battlemage; 0B Swamp*3; 0B Mountain*3; 1B Forest; 1B Grizzly Bears; libs Forest*9",
            "cast 0; add_cost 1; pay 1..=6; to_choice; t 7; settle_stack",
            "zone 7=G1; zone 8=B",
        ),
        (
            "either of two costs of one ability is paid",
            &[record!("db81c783-a622-41e1-9dd6-47fab1d76967")],
            "any; 0B Granite Shard*2; 0B Forest*3; 0B Mountain; libs Forest*9",
            "act 0.0; t p1; pay 2,3,4; settle_stack; act 1.1; t p1; pay 5; settle_stack",
            "life 1=38",
        ),
        (
            "the top cards of the library are exiled once, and must be there",
            &[record!("0987b5e9-0012-4189-8745-45f10e9557f3")],
            "any; 0B Whirling Catapult; 0B Forest*4; 0L Island*3; 1L Forest*9",
            "act 0; pay 1,2; settle_stack; chk exile 0=2; chk can_act 0=n",
            "life 0=39; life 1=39; lib 0=1",
        ),
        (
            "a counter of any kind on the creature itself pays",
            &[record!("ce009bd4-5ffb-46a4-a9dd-b9c060926467")],
            "any; 0H Moonlit Lamenter; 0B Plains*5; libs Forest*9",
            "play 0 pay=1,2,3; settle_stack; chk can_act 0=y; act 0; pay 4,5; settle_stack; chk can_act 0=n",
            "ctr 0:-1=0; hand 0=1",
        ),
    ]);
}

/// CR 107.3a: X announced in any part of a cost is one number everywhere.
#[test]
fn x_in_any_cost() {
    run_cases(&[
        (
            "cycling pays X, and the trigger reads it",
            &[record!("8c0520fa-276b-4d21-b4a9-dce1fce59f6b")],
            "any; 0H Shark Typhoon; 0B Island*5; libs Forest*9",
            "act 0; x 2; pay 1,2,3,4; settle_stack",
            "zone 0=G0; hand 0=1",
        ),
        (
            "turned face up for X, and the trigger reads it",
            &[record!("c99e4768-192c-49bf-8f51-c204a2248326")],
            "any; 0H Bane of the Living; 0B Swamp*7; 1B Grizzly Bears; libs Forest*9",
            "cast_down 0; pay 1,2,3; settle_stack; face_up 0; x 2; pay 4,5,6,7; settle_stack",
            "pt 0=2/1; zone 8=G1",
        ),
        (
            "a loyalty ability removes X counters of those there are",
            &[record!("0c2a9131-f3d7-4f71-8bcc-3c169574b2e3")],
            "any; 0B Chandra, Flamecaller; 1B Grizzly Bears; libs Forest*9",
            "act 0.2; x 3; settle_stack",
            "ctr 0:loyalty=1; zone 1=G1",
        ),
        (
            "X energy, which may be none before it is announced",
            &[
                record!("9b8f6c6a-49a1-4061-a2c4-5be612e138fa"),
                record!("30870ee5-6ad7-48a9-983e-d3b018f2344f"),
            ],
            "any; 0B Sphinx of the Revelation; 0H Sacred Nectar; 0B Plains*3; 0B Island*2; libs Forest*9",
            "play 1 pay=2,3; act 0; x 3; pay 4,5,6; settle_stack",
            "energy 0=1; hand 0=3",
        ),
        (
            "all the counters go, and nothing asks how many",
            &[record!("b3998d9c-56b1-486c-818c-a6882e999d54")],
            "any; 0B Relic Amulet; 0H Lightning Bolt*2; 0B Mountain*4; 1B Grizzly Bears; libs Forest*9",
            "play 1 t=p1 pay=3; settle_stack; play 2 t=p1 pay=4; settle_stack; act 0; t 7; pay 5,6; settle_stack",
            "ctr 0:charge=0; zone 7=G1",
        ),
        (
            "an X with no matching target reverses the activation before costs",
            &[record!("2496424b-2312-40d9-acbf-e22272d90bad")],
            "any; 0B Hearth Kami; 0B Mountain*2; 1B Sol Ring; libs Forest*9",
            "act 0; x 2; req",
            "reason=0:Priority; stack=0; zone 0=B; tap 1=n; tap 2=n; zone 3=B; can_act 0=y",
        ),
        (
            "a target with mana value X, as announced",
            &[
                record!("2496424b-2312-40d9-acbf-e22272d90bad"),
                record!("b3998d9c-56b1-486c-818c-a6882e999d54"),
            ],
            "any; 0B Hearth Kami; 0B Mountain*3; 1B Sol Ring; 1B Relic Amulet; libs Forest*9",
            "act 0; x 2; chk offer_objs=5; t 5; pay 1,2; settle_stack",
            "zone 0=G0; zone 5=G1; zone 4=B",
        ),
    ]);
}

/// CR 601.2f, 602.2b: what is chosen first decides the price.
#[test]
fn changed_prices() {
    run_cases(&[
        (
            "the power of the creature it targets comes off the equip cost",
            &[
                record!("eb70939f-c4ce-4224-ab74-acc24771d7f0"),
                record!("08c7db90-c0cf-4482-b7ee-bb033e5996d2"),
            ],
            "any; 0B Belt of Giant Strength; 0B Colossal Dreadmaw; 0B Grizzly Bears; 0B Forest*5; libs Forest*9",
            "act 0; t 1; pay 3,4,5,6; settle_stack; chk pt 1=10/10; act 0; t 1; settle_stack",
            "attach 0=1; tap 7=n",
        ),
        (
            "a spell that targets a blue spell",
            &[
                record!("48390b8d-db41-48a5-9bac-316660ab7252"),
                record!("837182db-1bf3-4a2c-bd01-1af9d9873561"),
            ],
            "any; 0H Mystical Dispute; 0H Unsummon; 0B Island*2; 0B Grizzly Bears; libs Forest*9",
            "cast 1; t 4; pay 3; cast 0; t s0; pay 2; to_choice; opt n; settle_stack",
            "zone 1=G0; zone 4=B",
        ),
        (
            "an increase leaves mana abilities alone",
            &[
                record!("63439f19-01e5-4ae1-9841-90493d62d0c8"),
                record!("29b3cb3e-aeb1-43eb-8095-9f7881aa34bd"),
                record!("68954295-54e3-4303-a6bc-fc4547a4e3a3"),
            ],
            "any; 1B Suppression Field; 0B Prodigal Pyromancer; 0B Llanowar Elves; 0B Forest; libs Forest*9",
            "act 1; t p1; pay 2,3; settle_stack",
            "life 1=39; tap 2=y; tap 3=y",
        ),
        (
            "a morph cost with X costs more",
            &[
                record!("7a4c2d47-3489-4e56-b38b-de2dddd942ad"),
                record!("c99e4768-192c-49bf-8f51-c204a2248326"),
            ],
            "any; 1B Exiled Doomsayer; 0H Bane of the Living; 0B Swamp*8; libs Forest*9",
            "cast_down 1; pay 2,3,4; settle_stack; face_up 1; x 1; pay 5,6,7,8,9; settle_stack",
            "pt 1=3/2",
        ),
        (
            "bargained, it costs less",
            &[record!("c7b235e1-746e-4467-be54-4e11e2bf6362")],
            "any; 0H Johann's Stopgap; 0B Sol Ring; 0B Island*2; 1B Grizzly Bears; libs Forest*9",
            "cast 0; add_cost 0; t 4; pay 2,3; pickc 1; settle_stack",
            "zone 4=H1; zone 1=G0; hand 0=1",
        ),
        (
            "evidence of any size takes the amount off once",
            &[
                record!("ff387264-31da-4f6b-88c6-2843f56acbda"),
                record!("08c7db90-c0cf-4482-b7ee-bb033e5996d2"),
            ],
            "any; 0H Bite Down on Crime; 0B Forest*2; 0G Grizzly Bears*3; 0B Grizzly Bears; 1B Colossal Dreadmaw; libs Forest*9",
            "cast 0; add_cost 0; t 6|7; pay 1,2; pickc 3,4,5; settle_stack",
            "zone 3=E; zone 5=E; dmg 7=4",
        ),
        (
            "a timing restriction prevents a discard during payment",
            &[
                record!("ee6099b0-fb1f-42f1-b862-7708c6e36d05"),
                record!("22a33139-a730-4792-9dd5-2c0f99f96855"),
            ],
            "any; 0B Lion's Eye Diamond; 0H Vitu-Ghazi Inspector; 0H Forest; 0B Forest*2",
            "cast 1; req; chk reason=Mana; pay 3,4; settle_stack",
            "zone 1=B; hand 0=1",
        ),
        (
            "whether evidence is asked for tells nothing of a hand that could be discarded",
            &[
                record!("ba95f24d-42da-48ce-bcf1-1b7c4b3c45b5"),
                record!("22a33139-a730-4792-9dd5-2c0f99f96855"),
            ],
            "any; 0B Skirge Familiar; 0H Vitu-Ghazi Inspector; 0H Forest; 0B Forest*4; libs Forest*9",
            "cast 1; req; chk reason=AdditionalCosts; add_cost -; pay 3..=6; settle_stack",
            "zone 1=B; hand 0=1",
        ),
        (
            "a spell that targets the creature costs more",
            &[
                record!("68a2e371-ccf0-4c2a-aeef-c66852811e1a"),
                record!("837182db-1bf3-4a2c-bd01-1af9d9873561"),
            ],
            "any; 1B Boreal Elemental; 0H Unsummon; 0B Island*3; libs Forest*9",
            "cast 1; t 0; pay 2,3,4; settle_stack",
            "zone 0=H1; tap 4=y",
        ),
    ]);
}

#[test]
fn evidence_leaves_escape_payable() {
    use mtg_core::testkit::{PlayerId, Zone};
    use mtg_witness::{board_defs, exec, lower};
    // Combine the Inspector's optional cost with Sentinel's Eyes' escape route.
    let mut spell = lower(record!("22a33139-a730-4792-9dd5-2c0f99f96855"));
    spell
        .cast_options
        .extend(lower(record!("0a7d6489-b239-4ce8-aea3-7b5d0e436f70")).cast_options);
    spell.capabilities = spell.requirements();
    let yard = Zone::Graveyard { owner: PlayerId(0) };
    let mut g = board_defs([
        spell,
        lower(record!("08c7db90-c0cf-4482-b7ee-bb033e5996d2")),
    ])
    .card("Vitu-Ghazi Inspector", 0, 0, yard)
    .card("Colossal Dreadmaw", 0, 0, yard)
    .card("Forest", 0, 0, yard)
    .card("Forest", 0, 0, yard)
    .battlefield(0, "Plains")
    .libraries("Forest", 4)
    .start();
    exec(
        &mut g,
        "cast 0; add_cost 0; pay 4; chk offer_slot 0=1..1; pickc 1; pickc 2,3; req; chk zone 3=E; chk zone 1=E",
    );
}
