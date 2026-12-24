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
