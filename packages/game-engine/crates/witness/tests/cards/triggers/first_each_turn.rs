//! Abilities that trigger the first time something happens each turn, or not
//! that time, one-or-more groups, and events that count only at some time or
//! from some size. CR 120.9, 602.2, 603.2, 603.2c, 603.2e, 603.10a, 605.3b.
use mtg_witness::{record, run_cases};

#[test]
fn an_event_is_counted_within_its_turn() {
    run_cases(&[
        (
            "the first spell to target it each turn adds a counter",
            &[
                record!("49e1e202-37bf-46ed-93d1-1adb13726039"),
                record!("5748ebf1-24e3-499d-ab7c-c2cebd462a24"),
            ],
            "any; 0B Heartfire Hero; 0H Giant Growth*3; 0B Forest*3; libs Island*8",
            "play 1 t=0 prio; restore; settle; play 2 t=0; settle; chk pt 0=8/8; to_turn 1; \
             to_turn 0; to Main; play 3 t=0; settle",
            "pt 0=6/6",
        ),
        (
            "life lost twice in one turn is one first time",
            &[
                record!("be3dd4f6-794d-4bce-b71e-4b3477d5d388"),
                record!("d8fd7a34-8418-4e98-b79b-119c4348c667"),
            ],
            "any; 1B Vengeful Warchief; 0H Incinerate*2; 0B Mountain*4; libs Island*8",
            "play 1 t=p1; settle; play 2 t=p1; settle",
            "ctr 0:+1=1; life 1=34",
        ),
        (
            "a creature that became a target before the ability came is not countered for",
            &[
                record!("60808c8f-5257-451b-a9b6-389ba51598d5"),
                record!("5748ebf1-24e3-499d-ab7c-c2cebd462a24"),
            ],
            "any; 0H Kira, Great Glass-Spinner; 0B Grizzly Bears*2; 0H Giant Growth*3; 0B Forest*6; \
             0B Island*3; libs Island*8",
            "play 3 t=1; settle; play 0; settle; play 4 t=1; settle; play 5 t=2; settle",
            "pt 1=8/8; pt 2=2/2",
        ),
        (
            "the first counters put on it each turn",
            &[
                record!("ce8ec966-ecff-425e-944c-36dc8d4aef23"),
                record!("650bf82e-7f83-470c-bf4a-34281bfe9341"),
            ],
            "any; 0B Axgard Artisan; 0H Battlegrowth*2; 0B Forest*2; libs Island*8",
            "play 1 t=0; settle; play 2 t=0; settle",
            "ctr 0:+1=2; tok 0=1",
        ),
        (
            "its second attack makes no third combat",
            &[record!("0f5a3a09-2f07-4774-9e0f-e99d9a444166")],
            "any; 0B Aurelia, the Warleader; 0B Grizzly Bears; libs Island*8",
            "atk 0->1,1->1; settle; atk 0->1,1->1; settle; to End",
            "life 1=30; turn=1",
        ),
        (
            "cards discarded together are the first time once",
            &[
                record!("6f981e70-5828-49ac-8a72-cf1cc09be991"),
                record!("32e9aa23-fc0a-4b82-82f9-1659c304428c"),
            ],
            "any; 0B Rielle, the Everwise; 0H Careful Study*2; 0H Island*4; 0B Island*2; libs Island*20",
            "play 1 prio; to_choice; pickc 3,4; settle; play 2 prio; to_choice; pickc 5,6; settle",
            "hand 0=6; gy 0=6",
        ),
        (
            "every instant but a player's first",
            &[
                record!("6aba2a04-0117-429e-a5df-6ba4645129d8"),
                record!("d8fd7a34-8418-4e98-b79b-119c4348c667"),
            ],
            "any; 1B Ichneumon Druid; 0H Incinerate*3; 0B Mountain*6; libs Island*8",
            "play 1 t=p1; settle; chk life 0=40; play 2 t=p1; settle; play 3 t=p1; settle",
            "life 0=32",
        ),
        (
            "creatures that die together are one event, and leave none behind",
            &[
                record!("3db40361-5f55-417e-a7cd-7e360cc91b4d"),
                record!("cf58e309-00e8-438e-813e-2e1c1002db23"),
                record!("e4bcd4ea-e7cd-4471-8f3b-18bb51d3d70c"),
            ],
            "any; 0B Chainsaw; 0B Dour Port-Mage; 0B Grizzly Bears*2; 1B Grizzly Bears; \
             0H Pyroclasm; 0B Mountain*2; libs Island*8",
            "play 5; restore; settle",
            "ctr 0:rev=1; hand 0=0; gy 0=3",
        ),
    ]);
}

#[test]
fn an_event_says_when_how_much_and_which_it_counts() {
    const LO_AND_LI: &str = record!("b5018037-cf4e-46d2-86c3-fb8eec6e44d1");
    run_cases(&[
        (
            "lands milled together are the first time once, and a mill of four is one event",
            &[LO_AND_LI, record!("98441834-7da0-4d9f-88a4-a342a9b2a4c3")],
            "any; 0B Lo and Li, Royal Advisors; 0B Crawling Sensation; 0B Island*9; libs Forest*12",
            "act 0; hyb U; t p1; pay 2,3,4; settle; chk tok 0=0; act 0; hyb U; t p0; pay 5,6,7; settle; restore; \
             act 0; hyb U; t p0; pay 8,9,10; settle",
            "tok 0=1; ctr 0:+1=1",
        ),
        (
            "each nonland card milled is an event of its own",
            &[LO_AND_LI, record!("b30eae2a-bc1c-45a3-93ae-e1c30d26797c")],
            "any; 0B Lo and Li, Royal Advisors; 0B Glowing One; 0B Island*3; libs Grizzly Bears*12",
            "act 0; hyb U; t p1; pay 2,3,4; settle_order",
            "life 0=44",
        ),
        (
            "the first draw of an opponent's own draw step is the only one excepted",
            &[record!("4ae972ea-d5d8-4064-9d91-5b2040d7dcbf")],
            "any; 0B Leela, Sevateem Warrior; 0H Sign in Blood; 0B Swamp*2; libs Island*8",
            "play 1 t=p1 pay=2,3; settle; chk ctr 0:+1=2; to_turn 1; to Main; settle",
            "ctr 0:+1=2; hand 1=3",
        ),
        (
            "one alternative counts only during your turn, the other always",
            &[record!("5cbbb3f3-63a4-4983-81ea-8c405b10e63f")],
            "any; 0B Voice of Resurgence; 1H Lightning Bolt*2; 1B Mountain*2; libs Island*8",
            "pass; play 1 t=p2 pay=3; settle; chk tok 0=1; to_turn 1; to Main; play 2 t=0 pay=4; settle",
            "tok 0=2; zone 0=G0",
        ),
        (
            "damage counts from five by one source",
            &[record!("9e51ccf9-d55d-4231-8ff5-ef3ca1485c8d")],
            "any; step=BeginCombat; 0B Dragonborn Champion; 0B Colossal Dreadmaw; 0B Grizzly Bears*3; \
             libs Island*8",
            "atk 1->1,2->1,3->1,4->1; to End",
            "life 1=28; hand 0=1",
        ),
        (
            "a mana ability is an ability of a creature",
            &[record!("3f4d6f91-95ad-4687-8899-5a21a0abb49e")],
            "any; 0B Elrond, Moon-Reader; 0B Llanowar Elves*2; libs Island*8",
            "mana 1; restore; settle; chk hand 0=1; mana 2; settle",
            "hand 0=1",
        ),
        (
            "an exhaust ability is watched from the graveyard too",
            &[
                record!("8e7ac64d-42c3-4e3b-9a20-9f09ee9d8a7a"),
                record!("b4d19e3a-c2f8-4503-bcfa-1b46bde972e5"),
            ],
            "any; 0B Rangers' Refueler; 0G Afterburner Expert; 0B Island*4; libs Island*8",
            "use 0.0 pay=2,3,4,5; settle",
            "hand 0=1; zone 1=B; ctr 0:+1=1",
        ),
        (
            "creatures tapped together are one event",
            &[record!("f91c860e-3feb-4a5a-b7ef-4e7d38d61c75")],
            "any; step=BeginCombat; 0B Rewrite History; 0B Grizzly Bears*2; libs Island*8",
            "atk 1->1,2->1; settle",
            "ctr 0:plan=1",
        ),
    ]);
}
