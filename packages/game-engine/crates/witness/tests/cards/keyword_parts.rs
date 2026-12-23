//! Keywords as a name with an amount, a cost or a quality, printed or given.
//! CR 113.10, 301.5a, 702.90, 702.93a, 702.164.
use mtg_witness::{record, run_cases};

const SYPHONER: &str = record!(witness_only "1b27303b-756e-45b9-956f-6bbbd83d31ab");
const COMMUNION: &str = record!(witness_only "ff58459a-0015-4012-86c0-580da4e02676");
const ASCENT: &str = record!(witness_only "ed9c488a-9d44-4d2d-bcf8-81352193b8c2");
const TAINTED: &str = record!("95a53dd7-76dc-46f1-8833-fafd02ba49c4");
const SINGER: &str = record!(witness_only "1c832491-6b78-49c6-baf2-63f17847f5f5");
const UNDYING_EVIL: &str = record!(witness_only "3ceaeb1b-8b25-453d-ac09-e466cfdd9c77");
const MABEL: &str = record!(witness_only "4b11e435-5888-4e3b-a255-db817392163f");

const TOXIC: &str = "any; unstarted; 0B Pestilent Syphoner; 0H Necrogen Communion; 0H Aspirant's Ascent; 0H Tainted Strike; 0B Swamp*3; 0B Island; libs Forest*3";

#[test]
fn given_amounts_and_names() {
    run_cases(&[
        (
            "CR 702.164b: printed, Aura and spell toxic add up beside the damage",
            &[SYPHONER, COMMUNION, ASCENT, TAINTED],
            TOXIC,
            "play 1 t=0 pay=4,5; play 2 t=0 pay=7; restore; atk 0->1; blk -; to Main2",
            "life 1=38; poison 1=4",
        ),
        (
            "CR 702.90b, 702.164c: infect's poison is the damage, toxic's its own",
            &[SYPHONER, COMMUNION, ASCENT, TAINTED],
            TOXIC,
            "play 1 t=0 pay=4,5; play 2 t=0 pay=7; play 3 t=0 pay=6; atk 0->1; blk -; to Main2",
            "life 1=40; poison 1=7",
        ),
        (
            "another creature with toxic, printed or given",
            &[SINGER, SYPHONER, ASCENT],
            "any; unstarted; 0B Slaughter Singer; 0B Pestilent Syphoner; 0B Grizzly Bears; 0B Colossal Dreadmaw; 0H Aspirant's Ascent; 0B Island; libs Forest*3",
            "play 4 t=2 pay=5; atk 0->1,1->1,2->1,3->1; settle_order; settle_stack",
            "pt 0=2/2; pt 1=2/2; pt 2=4/6; pt 3=6/6",
        ),
        (
            "CR 702.93a: a given undying returns the card once",
            &[UNDYING_EVIL],
            "any; 0B Grizzly Bears; 0H Undying Evil; 0H Murder*2; 0B Swamp*7; libs Forest*3",
            "play 1 t=0 pay=4; play 2 t=0 pay=5..=7; chk zone 0=B; chk ctr 0:+1=1; play 3 t=0 pay=8..=10",
            "zone 0=G0",
        ),
        (
            "a token's own equip and what it gives",
            &[MABEL],
            "any; 0H Mabel, Heir to Cragflame; 0B Grizzly Bears; 0B Mountain*3; 0B Plains*2; libs Forest*3",
            "play 0 pay=2,3,5; settle; use T0 t=1 pay=4,6; recover",
            "attach T0=1; pt 1=3/3; kw 1=haste,trample,vigilance",
        ),
    ]);
}
