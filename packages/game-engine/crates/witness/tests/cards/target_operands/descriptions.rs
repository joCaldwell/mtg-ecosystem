//! CAP-271: a target described by alternatives, a comparison with the
//! triggering spell or the source, the chosen type, or as a commander.
//! CR 202.3e, 601.2c, 607.2d, 608.2b, 903.3d.
use mtg_witness::{record, run_cases};

#[test]
fn a_target_answers_its_whole_description() {
    run_cases(&[
        (
            "each alternative keeps its own type and subtype",
            &[
                record!(witness_only "acc9c16a-5e72-43bd-87e1-56a16aa892f5"),
                record!("3f48f6a7-906d-4287-8440-06bfabc93b89"),
                record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba"),
            ],
            "any; 0B Haven of the Spirit Dragon; 0G Dragon Hatchling; 0G Jace Beleren; \
             0G Grizzly Bears; 1G Dragon Hatchling; 0B Forest*2",
            "act 0; chk offer_objs=1; t 1; pay 5,6; settle",
            "zone 1=H0",
        ),
        (
            "noncreature is printed on both sides, so no artifact creature qualifies",
            &[
                record!(witness_only "749d2994-44e7-40d3-8630-7bebed239e9e"),
                record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
                record!("88cf4c1a-5863-45fc-b76d-7ad33b175b2b"),
            ],
            "any; 0B Haywire Mite; 1B Ornithopter; 1B Sol Ring; 1B Burgeoning; 0B Forest",
            "act 0; chk offer_objs=2,3; t 3; pay 4; settle",
            "zone 3=E; zone 0=G0",
        ),
        (
            "the countered spell's mana value keeps its X",
            &[
                record!(witness_only "546a217a-ac24-4fc0-97a8-424cfe1aafc0"),
                record!("0596920f-9946-42f4-a03b-24aab67f9f1b"),
                record!("cc187110-1148-4090-bbb8-e205694a39f5"),
            ],
            "any; 0B Krile Baldesion; 0H Blaze; 0G Grizzly Bears; 0G Llanowar Elves; 1H Counterspell; \
             0B Mountain*2; 1B Island*2",
            "cast 1; x 1; t p1; pay 5,6; choice; chk offer_objs=2; t 2; pass; cast 4; t s0; pay 7,8; \
             pass 4; req; chk zone 1=G0; chk stack=1; recover; to_choice; flag y; settle",
            "zone 2=H0; life 1=40",
        ),
        (
            "a card above the source's lowered power is no longer a legal target",
            &[
                record!(witness_only "84c24e62-26bd-4ca4-b6b9-d31e2065f13b"),
                record!("a636b62a-340b-444d-9161-f6d3367b745c"),
                record!("b5cd9c55-34ad-4e1f-92b2-527c9babc4d4"),
            ],
            "any; 0B Carmen, Cruel Skymarcher; 0G Grizzly Bears; 0G Steel Golem; 0G Forest; 0H Death Wind; \
             0B Swamp*2",
            "atk 0->1; choice; chk offer_objs=1,3; t 1; cast 4; x 1; t 0; pay 5,6; settle_stack",
            "pt 0=1/1; zone 1=G0",
        ),
        (
            "the destroyed source's chosen type still decides",
            &[
                record!(witness_only "f04441b0-755c-4e7b-a9e4-4e03b8175ab6"),
                record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a"),
            ],
            "any; 0H Kindred Boon; 0B Grizzly Bears; 0B Llanowar Elves; 1B Grizzly Bears; 1H Disenchant; \
             0B Plains*6; 1B Plains*2",
            "play 0 pay=5..=8 prio; choice; ctype Bear; settle; act 0; chk offer_objs=1; t 1; pay 9,10; pass; \
             cast 4; t 0; pay 11,12; pass 4; req; chk zone 0=G0; recover; settle",
            "ctr 1:divinity=1",
        ),
        (
            "any player's commander, and no other creature",
            &[
                record!(witness_only "05899372-9784-4bdb-9c28-504c71fed906"),
                record!("3db1ac09-e35a-4f50-97c4-f65dbc28daef"),
            ],
            "any; 0B Witch's Clinic; 1B! Selenia, Dark Angel; 0B Grizzly Bears; 0B Plains*2",
            "act 0; chk offer_objs=1; t 1; pay 3,4; settle",
            "has_kw 1=lifelink",
        ),
        (
            "an opponent or a planeswalker, and neither you nor a creature",
            &[
                record!("50c13b38-9865-4c60-b2df-3fd6e3a9c6a2"),
                record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba"),
            ],
            "any; 0H Inferno Jet; 1B Jace Beleren; 1B Grizzly Bears; 0B Mountain*6",
            "cast 0; req; chk offer_objs=1; chk no_offer=p0; t p1; pay 3..=8; settle",
            "life 1=34",
        ),
        (
            "a land of any color or a creature that isn't black",
            &[
                record!("c573c59a-5a79-4fe1-a6d8-5e0153b5c059"),
                record!("91b46b22-8062-434b-8432-5ed1062ccaf9"),
            ],
            "any; 0H Befoul; 1B Khenra Eternal; 1B Grizzly Bears; 1B Swamp; 1B Sol Ring; 0B Swamp*4",
            "cast 0; req; chk no_offer=1; chk has_offer=2; chk no_offer=4; t 3; pay 5..=8; settle",
            "zone 3=G1",
        ),
        (
            "creatures on the battlefield and creature cards in graveyards are one group",
            &[
                record!("f4ce6078-8c7b-4f68-b324-13130c63a983"),
                record!("3f48f6a7-906d-4287-8440-06bfabc93b89"),
                record!("938b4e2c-88d9-4637-bc00-e228920c9a78"),
            ],
            "any; 0H Angel of Serenity; 1B Grizzly Bears; 1G Dragon Hatchling; 0G Grizzly Bears; 1G Forest; \
             1H Murder; 0B Plains*7; 1B Swamp*3",
            "play 0 pay=6..=12 prio; choice; chk offer_objs=1,2,3; t 1,2,3; req; recover; to_choice; flag y; req; chk zone 2=E; chk zone 3=E; \
             settle_stack; chk zone 1=E; chk zone 2=E; chk zone 3=E; pass; cast 5; t 0; pay 13..=15; settle",
            "zone 1=H1; zone 2=H1; zone 3=H0",
        ),
    ]);
}
