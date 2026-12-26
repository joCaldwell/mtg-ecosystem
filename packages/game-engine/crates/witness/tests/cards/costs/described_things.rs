//! CR 118.3, 201.5a, 303.4, 601.2h, 707.10: what a cost takes, described as a
//! target is: by its name, by what it is attached to, or as the card that
//! grants the ability.
use mtg_witness::{record, run_cases};

const CROWBAR: &str = record!("64c7e03d-ba38-4979-8889-9bf0e7b8c66e");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");

#[test]
fn described_things() {
    run_cases(&[
        (
            "another card with its name, from the hand alone",
            &[record!("b6021700-992a-4faa-8f83-a9af03dc7296")],
            "any; 0B Baru, Fist of Krosa; 0H Grizzly Bears; 0H Baru, Fist of Krosa; 0B Forest*3",
            "act 0; req; chk offer_objs=2; restore; pick 0; restore; settle",
            "zone 0=B; zone 1=H0; zone 2=G0; pt T0=3/3",
        ),
        (
            "a legendary card named as a permanent that then leaves",
            &[
                record!("76c036df-44f5-4021-b7fc-656147351341"),
                record!("b6021700-992a-4faa-8f83-a9af03dc7296"),
            ],
            "any; 0B Key to the Side-Door; 0B Baru, Fist of Krosa; 0H Baru, Fist of Krosa; 0H Grizzly Bears; 1H Murder; 1B Swamp*3; 0B Forest; libs Forest*9",
            "act 0.1; pay 8; req; chk offer_objs=2; pick 0; pass; cast 4; t 1; pay 5,6,7; pass 4; req; chk zone 1=G0; restore; settle",
            "hand 0=3; zone 2=G0",
        ),
        (
            "an Aura attached to it, not one elsewhere",
            &[
                record!("b707c131-de13-4d4d-839d-b9f47d62f090"),
                record!("77849657-c872-4d54-9149-a08bbe90f787"),
            ],
            "any; 0H Faunsbane Troll; 0B Grizzly Bears; 0H Betrothed of Fire; 1B Llanowar Elves; 0B Swamp*5; 0B Forest*4; 0B Mountain*3",
            "cast 0; pay 4,5,6,9; settle_stack; cast 2; t 1; pay 13,14; settle_stack; act 0; t 3; pay 8; req; chk offer_objs=T0; restore; pick 0; restore; settle",
            "zone 2=B; zone 3=E; tok 0=0",
        ),
        (
            "the enchanted creature, asked of nobody, and a copy of that",
            &[
                record!("77849657-c872-4d54-9149-a08bbe90f787"),
                record!("10777360-c046-43e3-ab44-9d0b926fbbf8"),
                ORNITHOPTER,
            ],
            "any; 0H Betrothed of Fire; 0B Ornithopter; 0B Grizzly Bears; 0H Peter Parker's Camera; 0B Mountain*9",
            "cast 0; t 1; pay 5,6; settle_stack; cast 3; pay 7; settle_stack; act 0.1; req; chk zone 1=G0; restore; act 3; t s0; pay 8,9; pass 4; restore; settle",
            "zone 0=G0; pt 2=6/2",
        ),
        (
            "a card from another player's graveyard",
            &[
                record!("c673b7b0-c1e7-4bcd-8fe0-66d83f22ecb9"),
                record!("6c4247d0-6dc8-4139-bbf5-c83dfdc7be1f"),
            ],
            "any; 0B Thelon of Havenwood; 1G Deathcap Marionette; 0G Grizzly Bears; 0B Swamp; 0B Forest",
            "act 0; pay 3,4; req; chk offer_objs=1; restore; pick 0; restore; settle",
            "zone 1=E; ctr 0:spore=0",
        ),
        (
            "the card that grants it, its controller's alone to sacrifice",
            &[CROWBAR, record!("9d08af23-9f4a-4097-9abc-3b17475ab744")],
            "any; 0B Citizen's Crowbar; 0B Grizzly Bears; 1B Sol Ring; 0B Plains*3; 1H Act of Treason; 1B Mountain*3; libs Forest*9",
            "act 0; t 1; pay 3,4; settle; chk can_act_grant 1=y; to_main 1; cast 6; t 1; pay 7,8,9; settle_stack; chk ctrl 1=1; chk can_act_grant 1=n; to_main 0; act_grant 1; t 2; pay 5; req; chk zone 0=G0; restore; settle",
            "zone 2=G1; zone 1=B; tap 1=y",
        ),
    ]);
}
