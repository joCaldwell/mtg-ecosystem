//! CR 122.1, 122.1i, 604.3, 701.34a, 729.1: counters on players and what reads them.
use mtg_witness::{record, run_cases};

const CONTENTIOUS_PLAN: &str = record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c");
const PROLOGUE: &str = record!("3f661b58-e8ca-412c-bdac-af151162de12");
const CARESS: &str = record!("8253fcac-0c07-41e8-afa4-34021f9ef6f4");
const FATE: &str = record!("09a688c1-21f6-4c7d-a6bd-aedc0d76a671");
const RADGULL: &str = record!("2b632e67-ff80-4d52-9f44-3bc4bf083ab1");
const BRUVAC: &str = record!("274b999f-f193-48fd-9a4a-0fdaf535e6c3");

#[test]
fn player_counters_are_counted() {
    run_cases(&[
        (
            "Kalemne grows with your experience, by a trigger and by proliferating",
            &[
                record!("e100f9fc-b6fb-42ab-b9b3-796bede6804d"),
                CONTENTIOUS_PLAN,
            ],
            "any; 0B Kalemne, Disciple of Iroas; 0H Colossal Dreadmaw; 0H Contentious Plan; 0B Forest*6; 0B Island*2; libs Forest*5",
            "cast 1; pay 3..=8; pass 4; req; chk stack=1; chk pt 0=4/4; settle_stack; cast 2; pay 9,10; choice; pickp 0; settle_stack; restore",
            "experience 0=2; experience 1=0; pt 0=5/5",
        ),
        (
            "Swarmlord and Fiend add up the poison of three opponents",
            &[
                record!("4fc2755c-ae7b-4147-a573-b33679a461e8"),
                record!("e7c4bc25-806c-4a75-85bf-a0e66308d5d8"),
                PROLOGUE,
                CARESS,
            ],
            "any; 0B Phyrexian Swarmlord; 0B Mycosynth Fiend; 0H Prologue to Phyresis; 0H Caress of Phyrexia; 0B Island*2; 0B Swamp*5; libs Forest*9",
            "play 2 pay=4,5; play 3 t=p1 pay=6..=10; settle_stack; chk pt 1=8/8; to_turn 0; settle_stack",
            "poison 1=4; poison 2=1; tok 0=6",
        ),
        (
            "Glistening Sphere waits for one opponent to have three",
            &[
                record!("15679808-baba-4a11-b111-f313ce24197f"),
                PROLOGUE,
                CARESS,
            ],
            "any; 0B Glistening Sphere*2; 0H Prologue to Phyresis; 0H Caress of Phyrexia; 0B Island*2; 0B Swamp*5; libs Forest*9",
            "play 2 pay=4,5; settle_stack; mana 0; req; chk offer_count=1; pick 0; col G; req; play 3 t=p1 pay=6..=10; settle_stack; mana 1; req; chk offer_count=2; pick 1; col U; req",
            "poison 1=4; mana 0=G:1,U:3",
        ),
        (
            "Daxos's Spirit is as large as your experience",
            &[
                record!("8a9e8f60-eb13-4ae8-82df-d4c46da74451"),
                record!("355603d1-f62d-407a-8fa9-74e7dca8ecf9"),
            ],
            "any; 0B Daxos the Returned; 0H Era of Innovation*2; 0B Island*4; 0B Plains*2; 0B Swamp",
            "play 1 pay=3,4; settle_stack; act 0; pay 7..=9; settle_stack; chk pt T0=1/1; play 2 pay=5,6; settle_stack",
            "pt T0=2/2",
        ),
        (
            "Vexing Radgull gives rad once, then proliferates",
            &[RADGULL],
            "any; 0B Vexing Radgull; libs Forest*20",
            "atk 0->1; settle_stack; to_main 1; chk rad 1=2; to_main 0; atk 0->1; blk -; choice; pickp 1; settle_stack",
            "rad 1=3; rad 2=0",
        ),
        (
            "Nightkin Ambusher can't be blocked by a player with several rad counters",
            &[record!("2808d652-907d-4071-b386-814507a1549e")],
            "any; 0H Nightkin Ambusher; 0B Island*2; 0B Swamp*2; 1B Grizzly Bears; libs Forest*20",
            "cast 0; pay 1..=4; pass 4; t p1; settle_stack; to_turn 1; to_turn 0; to Attackers; atk 0->1; pass 4; chk blocks 5=!0",
            "rad 1=4",
        ),
    ]);
}

#[test]
fn rad_counters_mill_and_cost_life() {
    run_cases(&[
        (
            "each player mills their rad and loses life and rad for the nonland cards",
            &[FATE],
            "any; 0H Megaton's Fate; 0B Mountain*6; 1L Grizzly Bears*9; 2L Forest; 2L Grizzly Bears*2; 2L Forest*9; libs Forest*9",
            "cast 0; pay 1..=6; settle_stack; chk rad 0=4; to_main 1; chk stack=1; chk gy 1=0; restore; settle_stack; chk gy 1=4; chk life 1=36; chk rad 1=0; to_main 2; settle_stack; chk gy 2=4; chk life 2=38; chk rad 2=2; to_main 3; settle_stack; chk life 3=40; chk rad 3=4; to_main 1",
            "stack=0; gy 1=4; life 1=36",
        ),
        (
            "a doubled mill counts every card it milled",
            &[RADGULL, BRUVAC],
            "any; 0B Vexing Radgull; 0B Bruvac the Grandiloquent; 1L Forest*2; 1L Grizzly Bears; 1L Forest*9; libs Forest*20",
            "atk 0->1; settle_stack; to_main 1; chk rad 1=2; chk life 1=39; settle_stack",
            "gy 1=4; life 1=38; rad 1=1",
        ),
    ]);
}
