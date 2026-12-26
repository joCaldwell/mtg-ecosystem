//! Triggered casts: rebound's next-upkeep free cast, madness's discard
//! exile cast and miracle's first-draw reveal cast.
//! CR 400.7, 603.7, 603.11, 607.2a, 616.1, 702.35a, 702.88a, 702.94a.
use mtg_witness::{record, run_cases};

const TERRAMORPH: &str = record!("17a34f8d-a80f-4331-8be5-06cbb9d10d7b");
const FIERY_TEMPER: &str = record!("f07bd49d-8e71-4d56-be2a-638514011318");
const NEONATE: &str = record!("a9a1d92d-150b-48e1-b41b-dd746b7c1626");
const RIP: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
const LEYLINE: &str = record!("f4e32fc1-1b8d-441e-8e76-71f19f98e925");
const ANGELS: &str = record!("b349f018-c20b-48b0-9e65-d5fd56b24b88");
const OSCORP: &str = record!("f432eb6a-f1bf-4ce7-b915-1488dccb4bb9");
const TIDE: &str = record!("4245ee98-2d4c-49d1-8d07-80760cae2bf9");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");

#[test]
fn triggered_cast_scenarios() {
    run_cases(&[
        (
            "CR 702.88a: the spell has rebound on the stack and casts again only once",
            &[record!(witness_only "0a911cb2-caae-4378-bf09-1c5b0751dd35")],
            "any; 0H Lightning Bolt; 0B Cast Through Time; 0B Mountain; libs Island*8",
            "play 0 t=p1 pay=2; chk zone 0=E; restore; to_choice; pick 1; to_choice; t p1; settle",
            "zone 0=G0; life 1=34",
        ),
        (
            "rebound exiles a hand cast and casts it free at the next upkeep",
            &[TERRAMORPH],
            "0H Terramorph; 0B Forest*4; libs Forest*8",
            "cast 0; pay 1..=4; to_choice; chk reason=0:SearchLibrary; pick 0; settle_order; chk zone 0=E; to_choice; chk reason=0:OptionalEffect; chk step=Upkeep; chk turn=5; pick 1; to_choice; chk reason=0:SearchLibrary; pick 0; settle_order",
            "zone 0=G0",
        ),
        (
            "rebound beside Rest in Peace is its controller's choice, first the exile that casts it again",
            &[TERRAMORPH, RIP],
            "0H Terramorph*2; 0B Forest*8; 1B Rest in Peace; libs Forest*8",
            "cast 0; pay 2..=5; to_choice; pick 0; req; chk reason=0:Replacement; recover; pick 0; settle_order; chk zone 0=E; cast 1; pay 6..=9; to_choice; pick 0; req; chk reason=0:Replacement; pick 1; settle_order; chk zone 1=E; to_choice; chk step=Upkeep; chk turn=5; chk reason=0:OptionalEffect; pick 1; to_choice; chk reason=0:SearchLibrary; pick 0; settle_order",
            "zone 0=E; zone 1=E; stack=0",
        ),
        (
            "madness is offered beside an older effect that exiles the card",
            &[FIERY_TEMPER, NEONATE, LEYLINE],
            "1B Leyline of the Void; 0B Insolent Neonate; 0H Fiery Temper; 0B Mountain; libs Forest*8",
            "act 1; pickc 2; pick 0; req; chk reason=0:Replacement; recover; pick 0; pass; chk zone 2=E; to_choice; chk reason=0:OptionalEffect; pick 1; t p1; pay 3; settle",
            "life 1=37; zone 2=E",
        ),
        (
            "madness exiles a cost discard and casts it for its madness cost",
            &[FIERY_TEMPER, NEONATE],
            "0B Insolent Neonate; 0H Fiery Temper; 0B Mountain; libs Forest*8",
            "act 0; pickc 1; pick 0; pass; chk zone 1=E; to_choice; chk reason=0:OptionalEffect; pick 1; t p1; pay 2; settle",
            "life 1=37; zone 1=G0",
        ),
        (
            "a declined madness cast puts the exiled card into its owner's graveyard",
            &[FIERY_TEMPER, NEONATE],
            "0B Insolent Neonate; 0H Fiery Temper; 0B Mountain; libs Forest*8",
            "act 0; pickc 1; pick 0; pass; to_choice; chk reason=0:OptionalEffect; pick 0; settle",
            "life 1=40; zone 1=G0",
        ),
        (
            "a land with mayhem is played from the graveyard on the turn it was discarded",
            &[OSCORP, NEONATE],
            "any; 0B Insolent Neonate; 0H Oscorp Industries; 0G Oscorp Industries; libs Forest*8",
            "act 0; pickc 1; pick 0; settle; chk can_land 2=n; land 1; settle",
            "zone 1=B; life 0=38",
        ),
        (
            "miracle reveals the first draw privately and casts it for its miracle cost",
            &[TIDE, NEONATE],
            "step=Upkeep; 0L Devastation Tide; 0B Island*2; 1B Insolent Neonate",
            "to_choice; chk step=Draw; chk reason=0:OptionalEffect; chk private 0=0; chk choosing 1=-; recover; flag accept; to_choice; chk reason=0:OptionalEffect; chk choosing 1=0,0,0; pick 1; pay 1,2; settle",
            "zone 3=H1; zone 0=G0",
        ),
        (
            "a miracle's own {X} is chosen as it is cast",
            &[ANGELS],
            "step=Upkeep; 0L Entreat the Angels; 0B Plains*4",
            "to_choice; flag accept; to_choice; pick 1; x 2; pay 1..=4; settle",
            "tok 0=2; zone 0=G0",
        ),
        (
            "a miracle offered by a resolving draw ends its player's draws and resumes the rest",
            &[TIDE, JACE],
            "0L Devastation Tide; 0L Island; 0B Jace Beleren; libs Island*4",
            "act 2.0; to_choice; chk reason=0:OptionalEffect; chk hand 0=1; chk hand 1=0; recover; flag decline; settle",
            "hand 0=1; hand 1=1; hand 2=1; hand 3=1",
        ),
    ]);
}
