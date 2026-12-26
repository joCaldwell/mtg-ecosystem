//! CR 118.12: prices a resolving spell or ability asks for.
use mtg_witness::{record, run_cases};

const KILLER: &str = record!("0f30f32f-3c4c-4f73-8b2a-82045a40bda9");
const TITHE: &str = record!("153376c9-dffd-458c-8ce3-a4c8269bc4e9");
const PACT: &str = record!("f3e213a4-ba5a-468a-93b3-c0a34e1bd725");
const PRISON: &str = record!("d4e2cc1a-4212-4284-9ebe-d3c40931de50");

#[test]
fn resolving_prices() {
    run_cases(&[
        (
            "the one Treasure can't be both the mana and the sacrificed token",
            &[KILLER, TITHE],
            "any; 0B Killer Service; 0B Smothering Tithe; 0B Forest; 2B Island*2; 3B Island*2; libs Forest*9",
            "to_choice; opt n; req; chk tok 0=1; to_choice; opt y; pay 3,4; to_choice; opt y; pay 5,6; to_choice; opt y; mana 2; mana T0; col G; pay; req",
            "tok 0=1; tap 2=n",
        ),
        (
            "two mana and a token buy the Rhino",
            &[KILLER, TITHE],
            "any; 0B Killer Service; 0B Smothering Tithe; 0B Forest*2; 2B Island*2; 3B Island*2; libs Forest*9",
            "to_choice; opt n; to_choice; opt y; pay 4,5; to_choice; opt y; pay 6,7; to_choice; opt y; pay 2,3; recover; pick 0; settle_stack",
            "tok 0=1; pt T-1=4/4",
        ),
        (
            "a trigger that counters the spell it targets unless its controller pays",
            &[
                record!("34d90f98-7af5-4c67-8fb3-620237d94d14"),
                record!("837182db-1bf3-4a2c-bd01-1af9d9873561"),
            ],
            "any; 0H Silumgar Spell-Eater; 0H Unsummon; 0B Island*9; 0B Grizzly Bears; libs Forest*9",
            "cast_down 0; pay 2,3,4; settle_stack; cast 1; t 11; pay 5; face_up 0; pay 6,7,8,9,10; t s0; to_choice; opt n; settle_stack",
            "zone 1=G0; zone 11=B",
        ),
        (
            "each opponent chooses a price it can pay, or loses life",
            &[record!("a3643f66-dfa2-4275-a093-23e162496354")],
            "any; 0B Perforating Artist; 1B Grizzly Bears; 1H Island; 2H Forest*2; libs Forest*9",
            "to Attackers; atk 0->1; settle; to_choice; leaves; chk offer_count=3; pick 1; recover; pick 0; chk offer_count=3; pick 0; req",
            "life 1=37; life 2=37; life 3=37; zone 2=G1",
        ),
        (
            "the first of any players to pay is enough",
            &[PRISON],
            "any; 0H Icy Prison; 0B Island*3; 1B Grizzly Bears; 2B Island*3; 1B Island*3; libs Forest*9",
            "cast 0; pay 1..=3; pass 4; pick 0; settle_stack; to_turn 3; to_choice; opt n; recover; opt y; pay 8..=10; req; chk reason=Priority; settle_stack",
            "zone 0=B; zone 4=E",
        ),
        (
            "any opponent may: all are asked, and one leaves while asked",
            &[record!("ef75be00-1a88-47a1-a1ae-fe2c9881a798")],
            "any; 0B Desecration Demon; 1B Grizzly Bears*2; 2B Grizzly Bears; 3B Grizzly Bears; libs Forest*9",
            "to_choice; pick 1; chk offer_count=2; concede 2; pick 1; req",
            "tap 0=y; ctr 0:+1/+1=1; zone 1=G1; zone 4=G3",
        ),
        (
            "a player who doesn't pay for the Pact loses, and the game goes on",
            &[PACT],
            "any; 0H Pact of Negation; 0H Grizzly Bears; 0B Forest*2; 0B Island*5; libs Forest*9",
            "cast 1; pay 2,3; cast 0; t s0; settle_stack; chk zone 1=G0; to_turn 3; to_choice; recover; opt n; req",
            "live 0=n; live 1=y",
        ),
        (
            "mana already in the pool must pay for the Pact, and only mana not yet made may be kept",
            &[PACT],
            "any; 0H Pact of Negation; 0H Grizzly Bears; 0B Forest*2; 0B Island*5; libs Forest*9",
            "cast 1; pay 2,3; cast 0; t s0; settle_stack; chk zone 1=G0; to_turn 3; to_choice; opt y; mana 2; mana 4; mana 5; mana 6; chk cancel=y; mana 7; recover; chk cancel=n; pay; req",
            "live 0=y; tap 7=y",
        ),
        (
            "a price nobody can pay is \"if you can't\"",
            &[record!("c63a17b8-d183-48c7-bb04-edbfffba1e03")],
            "any; 0H Greenbelt Rampager; 0B Forest*2; libs Forest*9",
            "play 0 pay=1; settle_stack",
            "zone 0=H0; energy 0=1",
        ),
        (
            "a card discarded at random is the price, and its discard may ask what replaces it",
            &[
                record!("fd2a94d3-901d-4b46-aa9b-a30ed6dea6bd"),
                record!("f07bd49d-8e71-4d56-be2a-638514011318"),
                record!("f4e32fc1-1b8d-441e-8e76-71f19f98e925"),
            ],
            "any; 0H Balduvian Horde; 0H Fiery Temper*3; 0B Mountain*4; 1B Leyline of the Void; libs Forest*9",
            "cast 0; pay 4..=7; to_choice; chk offer_count=2; opt y; req; chk reason=0:Replacement; restore; recover; pick 0; to_choice; pick 0; settle_stack",
            "zone 0=B; hand 0=2; exile 0=1",
        ),
        (
            "the spell's own X is the price",
            &[record!("56aec5bd-a8e8-403f-b339-0fc817426428")],
            "any; 0H Clash of Wills; 0B Island*4; 0H Grizzly Bears; 0B Forest*4; libs Forest*9",
            "cast 5; pay 6,7; cast 0; x 2; t s0; pay 1..=4; pass 4; opt y; pay 8,9; settle_stack",
            "zone 5=B",
        ),
        (
            "a counter on the source is the price, or the source is sacrificed",
            &[record!("044be66d-9334-4d4b-b420-b97a18698e95")],
            "any; players=2; 0H Junk Golem; 0B Mountain*4; libs Forest*30",
            "cast 0; pay 1..=4; settle_stack; to_choice; opt y; settle_stack; chk ctr 0:+1/+1=2; to_turn 1; to_choice; opt n; settle_stack",
            "zone 0=G0",
        ),
        (
            "a counter can be the price on a permanent its payer no longer controls",
            &[
                record!("044be66d-9334-4d4b-b420-b97a18698e95"),
                record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c"),
            ],
            "any; players=2; 0H Junk Golem; 0B Mountain*4; 1H Act of Aggression; 1B Mountain*5; libs Forest*30",
            "cast 0; pay 1..=4; settle_stack; to_main 1; to Upkeep; pass; cast 5; hyb R,R; t 0; pay 6..=10; to_choice; opt y; settle_stack",
            "ctrl 0=1; ctr 0:+1/+1=2",
        ),
        (
            "\"all\" of nothing is a price that can be paid",
            &[record!("904f9e0c-cb7f-4611-8bf7-2e408e8ab237")],
            "any; 0H Perplex; 0H Grizzly Bears; 0B Forest*2; 0B Swamp; 0B Island*2; libs Forest*9",
            "cast 1; pay 2,3; cast 0; t s0; pay 4..=6; pass 4; opt y; settle_stack",
            "zone 0=G0; zone 1=B",
        ),
        (
            "the permanent the text names is the price",
            &[record!("1f0548f8-5dec-44b5-b5a9-e55fa4366e08")],
            "any; 0B Enchanter's Bane; libs Forest*9",
            "to_choice; t 0; to_choice; opt y; settle_stack",
            "zone 0=G0; life 0=40",
        ),
        (
            "what follows an \"if\" is done though its condition didn't hold",
            &[record!("a354b7f3-bfd0-47c6-bb16-1a5f8e26467d")],
            "any; players=2; 0B Lost in the Woods; 1B Grizzly Bears; 0L Mountain; 0L Forest*9; 1L Forest*9",
            "to_turn 1; to Attackers; atk 1->0; settle; to_main 0; chk hand 0=1",
            "life 0=38; zone 2=L0",
        ),
    ]);
}

#[test]
fn prices_of_any_amount() {
    const DRAGON: &str = record!("711eea87-0fa3-46e0-a42b-fa5a86455f04");
    const LIGHTNING: &str = record!("d8dd7e7f-0053-44bb-bac0-1a08843d4c49");
    run_cases(&[
        (
            "any amount of energy is one question, up to what its payer has",
            &[LIGHTNING, DRAGON],
            "any; 0H Harnessed Lightning; 0B Mountain*2; 1B Shivan Dragon; libs Forest*9",
            "cast 0; t 3; pay 1,2; to_choice; chk reason=0:AnnounceX; chk x_max=3; recover; x 2; settle_stack",
            "energy 0=1; dmg 3=2",
        ),
        (
            "none of it is not paying",
            &[LIGHTNING, DRAGON],
            "any; 0H Harnessed Lightning; 0B Mountain*2; 1B Shivan Dragon; libs Forest*9",
            "cast 0; t 3; pay 1,2; to_choice; x 0; settle_stack",
            "energy 0=3; dmg 3=0; zone 0=G0",
        ),
        (
            "any amount of life, then as many cards",
            &[record!("a10b3e35-8cc4-450e-9e30-0fce8df0fea4")],
            "any; 0B Necrodominance; libs Forest*9",
            "to_choice; chk reason=0:AnnounceX; chk x_max=40; x 3; settle_stack",
            "life 0=37; hand 0=3",
        ),
        (
            "life equal to a power below zero is none, and is paid",
            &[
                record!("73413bd5-8c40-4d45-8f05-c20c39ee4017"),
                record!("758aeca5-6ef3-4463-a65a-66b39289cc86"),
            ],
            "any; 0B Madame Null, Power Broker; 0H Char-Rumbler; 0B Mountain*4; libs Forest*9",
            "cast 1; pay 2..=5; to_choice; opt y; settle_stack",
            "life 0=40; ctr 1:+1/+1=0",
        ),
        (
            "energy equal to a mana value is offered only to one who has it all",
            &[record!("c246cdb4-2fd8-487e-944e-3e52fbd1bbaa"), DRAGON],
            "any; 0H Confiscation Coup*2; 0B Island*10; 1B Shivan Dragon; 1B Grizzly Bears; libs Forest*9",
            "cast 0; t 12; pay 2..=6; settle_stack; chk energy 0=4; cast 1; t 13; pay 7..=11; to_choice; opt y; settle_stack",
            "energy 0=6; ctrl 12=1; ctrl 13=0",
        ),
    ]);
}
