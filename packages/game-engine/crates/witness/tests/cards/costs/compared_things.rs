//! CR 118.3, 601.2h: things a cost takes that are compared with each other.
use mtg_witness::{record, run_cases};

const NIGHT_SOIL: &str = record!("3165fe8f-52d7-40f7-bb14-8f4300a564e6");
const ORMOS: &str = record!("06d60b71-a9f9-4a7f-ad69-15d760b6e5c3");

#[test]
fn compared_things() {
    run_cases(&[
        (
            "a card in each of two graveyards isn't two from a single one",
            &[NIGHT_SOIL],
            "any; 0B Night Soil; 0B Forest; 0G Grizzly Bears; 1G Grizzly Bears; libs Forest*9",
            "chk can_act 0=n",
            "zone 2=G0",
        ),
        (
            "two cards of one graveyard, whoever owns it",
            &[NIGHT_SOIL],
            "any; 0B Night Soil; 0B Forest; 0G Grizzly Bears; 1G Grizzly Bears*2; libs Forest*9",
            "act 0; pay 1; restore; pickc 3,4; settle_stack; recover",
            "tok 0=1; zone 2=G0; zone 3=E; zone 4=E",
        ),
        (
            "two of three cards have one name",
            &[ORMOS],
            "any; 0B Ormos, Archive Keeper; 0B Island*3; 0H Grizzly Bears*2; 0H Sol Ring; libs Forest*9",
            "chk can_act 0=n",
            "hand 0=3",
        ),
        (
            "three cards with different names among four",
            &[ORMOS],
            "any; 0B Ormos, Archive Keeper; 0B Island*3; 0H Grizzly Bears*2; 0H Sol Ring; 0H Lightning Bolt; libs Forest*9",
            "act 0; pay 1,2,3; restore; pickc 5,6,7; settle_stack",
            "hand 0=6; zone 4=H0; zone 5=G0; zone 6=G0; zone 7=G0",
        ),
        (
            "colorless cards share no color",
            &[record!("0440f85f-8128-4399-9a3d-51f39e196c96")],
            "any; 0B Illuminated Folio; 0B Forest; 0H Sol Ring*2; 0H Grizzly Bears; libs Forest*9",
            "chk can_act 0=n",
            "hand 0=3",
        ),
    ]);
}
