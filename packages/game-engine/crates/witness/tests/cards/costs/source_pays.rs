//! CR 118.10, 601.2h, 602.2b: a source that is part of its ability's cost,
//! beside the other things the cost takes.
use mtg_witness::{record, run_cases};

const NIGHTMARE: &str = record!("c7a360f5-725e-4864-93cc-87f96f95975e");

#[test]
fn source_pays() {
    run_cases(&[
        (
            "energy beside exiling itself",
            &[
                record!("69428825-3c40-486d-b051-14e97a598ce6"),
                record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
            ],
            "any; players=2; 0B Gonti's Aether Heart; 0H Ornithopter*4; libs Forest*9",
            "cast 1; settle_stack; cast 2; settle_stack; cast 3; settle_stack; chk can_act 0=n; cast 4; settle_stack; act 0; restore; req; recover; settle_stack; to_turn 0",
            "energy 0=0; zone 0=E; turn=2",
        ),
        (
            "X of its own counters beside exiling itself",
            &[record!("bf89bd6d-aa6c-4fd8-9278-151529ab0e62")],
            "any; players=2; 0B Hourglass of the Lost; 0G Llanowar Elves; 0G Grizzly Bears; libs Forest*9",
            "mana 0; to_turn 1; to_main 0; act 0; x 1; restore; settle_stack",
            "zone 0=E; zone 1=B; zone 2=G0",
        ),
        (
            "X energy, another creature and itself",
            &[NIGHTMARE],
            "any; 0H Chthonian Nightmare; 0B Swamp*2; 0B Llanowar Elves; 0G Grizzly Bears; libs Forest*9",
            "cast 0; pay 1,2; settle_stack; act 0; chk x_max=3; x 2; t 4; pick 0; settle_stack",
            "energy 0=1; zone 0=H0; zone 3=G0; zone 4=B",
        ),
        (
            "a source that returns itself isn't the creature sacrificed",
            &[
                record!("a6708b11-1bcd-4208-a967-fe91f2e3313c"),
                record!("59489b46-9d02-4f3c-bcd0-884e7605e9a5"),
                record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
            ],
            "any; 0B Recurring Nightmare; 0B Opalescence; 0H Ornithopter; 0G Grizzly Bears; libs Forest*9",
            "chk can_act 0=n; cast 2; settle_stack; act 0; t 3; pick 0; settle_stack",
            "zone 0=H0; zone 2=G0; zone 3=B",
        ),
    ]);
}
