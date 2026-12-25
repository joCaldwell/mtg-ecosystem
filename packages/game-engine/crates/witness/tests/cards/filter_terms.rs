//! CAP-98: one filter-term lowering read at every site.
//! CR 205.3, 603.3d, 607.2d, 608.2b-d, 608.2h, 611.2c, 611.3a, 903.3.
use mtg_witness::{record, run_cases};

const BASTION_PROTECTOR: &str = record!("858f53ef-3fec-4aa0-867d-b7f040614b3c");
const KINDRED_DOMINANCE: &str = record!("ccaa44f2-96be-44e2-884f-c31baa3908d5");
const KINDRED_DISCOVERY: &str = record!("005ee549-1bf5-478f-bc3f-3e791bd7eecf");
const HERALDS_HORN: &str = record!("c02c5547-b9c9-4b2d-9d12-e87bfba8f2d2");
const FELL_THE_MIGHTY: &str = record!("1fbb2a7c-8093-4729-b8fe-cf032d99470f");
const UNLIVING_PSYCHOPATH: &str = record!("038463c8-d2e1-4e7b-829d-67a744ae2660");
pub(crate) const TRYGON_PREDATOR: &str = record!("c744b5f4-fbcf-48b8-9d60-5e9c6ac297e0");
const NOVIJEN: &str = record!("b3b5137d-0225-4dba-9231-d235ab0f137c");
const CHISHIRO: &str = record!("c98a4af3-3e58-4927-9a60-d2664cf0b139");
const BOOTS: &str = record!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const FAITHS_REWARD: &str = record!("2fbb6703-3517-4117-9ca4-45e90a6216ce");
const WAKKA: &str = record!("fbd37284-35ff-4409-b6d5-f813c06c4931");
const BATTLEGROWTH: &str = record!("650bf82e-7f83-470c-bf4a-34281bfe9341");
const SMALLPOX: &str = record!("7bd22c98-0782-447f-a5fa-4281585a3eab");

/// CR 303.4, 400.7, 608.2h: what isn't so, what something is attached to, what
/// a card has printed, and which object is another.
#[test]
fn descriptions_say_what_a_thing_is_not_and_stands_by() {
    const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
    run_cases(&[
        (
            "creatures that aren't enchanted are destroyed",
            &[
                record!(witness_only "a6fd90dc-0ec3-4dce-a77a-4d04f5e254bf"),
                PACIFISM,
            ],
            "any; 0H Winds of Rath; 0H Pacifism; 1B Grizzly Bears*2; 0B Plains*7",
            "play 1 t=2 pay=4,5; cast 0; pay 6..=10; settle",
            "zone 1=B; zone 2=B; zone 3=G1",
        ),
        (
            "only an Aura on a creature is an Aura attached to a creature",
            &[
                record!(witness_only "f57901c2-80c6-49d6-8de3-c96aaeb72bbf"),
                record!("706ae742-1807-44b7-a4fa-f2e26f61519a"),
                PACIFISM,
            ],
            "any; 0B Devout Harpist; 0H Wild Growth; 0H Pacifism; 1B Grizzly Bears; 0B Forest; 0B Plains*2",
            "play 1 t=4 pay=4; play 2 t=3 pay=5,6; act 0; chk offer_objs=2; t 2; settle",
            "zone 1=B; zone 2=G0",
        ),
        (
            "a creature card with infect",
            &[record!(witness_only "8f59e4d9-67ba-4dc6-ae3e-183e63673318")],
            "any; 0H Corpse Cur; 0G Corpse Cur; 0G Grizzly Bears; 0B Island*4",
            "cast 0; pay 3..=6; to_choice; chk offer_objs=1; t 1; to_choice; flag accept; settle",
            "zone 1=H0; zone 2=G0",
        ),
        (
            "CR 400.7: Massacre Girl returned is a creature other than the one that left",
            &[
                record!(witness_only "63e6cb7d-cc27-4200-85fc-ff6472318c1a"),
                record!("6879f5ce-7a1b-4606-bad1-885779b0d456"),
            ],
            "any; 0H Massacre Girl; 0H Cloudshift; 1B Colossal Dreadmaw; 0B Swamp*5; 0B Plains",
            "cast 0; pay 3..=7; pass 4; cast 1; t 0; pay 8; settle",
            "pt 0=3/3; pt 2=4/4",
        ),
        (
            "cards in a hand and in a graveyard are exiled at once",
            &[record!(witness_only "0abe0584-d876-4827-972b-589da53dbe96")],
            "any; 0H Identity Crisis; 0B Plains*2; 0B Swamp*4; 1H Forest; 1G Grizzly Bears; 1B Grizzly Bears; 0G Forest",
            "cast 0; t p1; pay 1..=6; settle",
            "zone 7=E; zone 8=E; zone 9=B; zone 10=G0",
        ),
        (
            "CR 107.1c: any number of cards from a hand on the bottom is none too",
            &[record!(witness_only "e7f735ce-e53b-40c0-b449-1f28fdfb2484")],
            "any; 0H Into the Fire; 0H Forest*3; 0B Mountain*3; libs Forest*20",
            "cast 0; to_choice; mode 1; pay 4..=6; to_choice; order -; settle",
            "hand 0=4",
        ),
        (
            "CR 509.1h: the creatures it's blocking",
            &[record!(witness_only "7d08d128-863c-4cca-837f-847ff44acef5")],
            "any; 0B Grizzly Bears; 1B Wall of Vapor",
            "atk 0->1; blk 1->0; settle; to PostcombatMain",
            "zone 1=B; life 1=40",
        ),
        (
            "CR 614.1a: what entered this turn deals twice that much",
            &[
                record!(witness_only "66290104-ac65-4eb5-bf00-89b944249e07"),
                record!("5e7e1b23-ac4b-4f95-9388-feb099d6779f"),
            ],
            "any; 0B Neriv, Heart of the Storm; 0H Speedway Fanatic; 0B Mountain*2; 0B Grizzly Bears",
            "play 1 pay=2,3; atk 1->1,4->1; to PostcombatMain",
            "life 1=34",
        ),
        (
            "CR 608.2h: a creature sacrificed the turn it entered still had",
            &[
                record!(witness_only "66290104-ac65-4eb5-bf00-89b944249e07"),
                record!(witness_only "7efd5d62-6da2-428a-98e3-5b842f668656"),
            ],
            "any; 0B Neriv, Heart of the Storm; 0H Mogg Fanatic; 0B Mountain*2",
            "play 1 pay=2,3; act 1; t p1; settle",
            "life 1=38; gy 0=1",
        ),
        (
            "CR 406.3a: who owns a card exiled face down is known",
            &[
                record!(witness_only "99d8c5f9-ad8f-450e-9a7c-51a4c0ca5043"),
                record!("6e786f0b-e2cb-40ee-96bc-81945a0b35a3"),
            ],
            "any; 0B Cosmogoyf; 0H Demon Bolt; 0B Mountain*2",
            "exile_hand 1; pay 2,3; settle",
            "pt 0=1/2",
        ),
        (
            "CR 707.8a: a copy of a double-faced artifact isn't one",
            &[
                record!(witness_only "e12b38e5-621b-4b2c-8c04-c15c41d4fc70"),
                record!(witness_only "0b55eac6-a745-4bf4-8926-5ce83bc38d7d"),
                record!("6c85271c-c711-49b0-a72e-9e576c33714d"),
            ],
            "any; 0B Tetzin, Gnome Champion; 0B Treasure Map; 0H Sculpting Steel; 0B Island*3; libs Forest*20",
            "cast 2; pay 3..=5; choice; pickc 1; settle",
            "zone 2=B; lib 0=20; gy 0=0",
        ),
        (
            "CR 702.37c, 708.4: a spell cast face down has no flying",
            &[
                record!(witness_only "24697554-02fa-48ba-b51d-6bba3f85c293"),
                record!(witness_only "0f3fff7a-cc46-4c72-9edc-fdbddd3b51b5"),
            ],
            "any; 0B Errant and Giada; 0L Aven Liberator; 0B Plains*4",
            "",
            "can_cast 1=y; can_cast_down 1=n",
        ),
        (
            "CR 108.3: a spell's owner puts it on the bottom of their library",
            &[
                record!(witness_only "565ba85c-bad8-4cbd-a2ff-b4384b886308"),
                record!("4457ed35-7c10-48c8-9776-456485fdf070"),
            ],
            "any; 0H Lightning Bolt; 0B Mountain; 1H Sudden Setback; 1B Island*4; libs Forest*4",
            "play 0 t=p1 pay=1 prio; pass; cast 2; t s0; pay 3..=6; to_choice; inst 1; settle",
            "zone 0=L0; life 1=40",
        ),
        (
            "damage by a spell, and none by the permanent that says so",
            &[
                record!(witness_only "dbf64afa-ace6-44b9-b47f-750c7e52cc29"),
                record!("4457ed35-7c10-48c8-9776-456485fdf070"),
            ],
            "any; 0B Fire Servant; 0H Lightning Bolt; 0B Mountain; libs Forest*8",
            "play 1 t=p1 pay=2; settle; chk life 1=34; to BeginCombat; atk 0->1; to PostcombatMain",
            "life 1=30",
        ),
        (
            "CR 603.10a: an attacking creature died, and one at home did not",
            &[
                record!(witness_only "8a09d4a2-4796-4a15-ab75-a3a0b717f62d"),
                record!("4457ed35-7c10-48c8-9776-456485fdf070"),
            ],
            "any; 0B Ares, God of War; 0B Grizzly Bears*2; 1B Colossal Dreadmaw; 0H Lightning Bolt; 0B Mountain; libs Forest*8",
            "to BeginCombat; atk 0->1,1->1; blk 3->1; to PostcombatMain; play 4 t=2 pay=5; settle",
            "zone 1=H0; zone 2=G0",
        ),
        (
            "a creature that the source damaged this turn is exiled as it dies",
            &[
                record!(witness_only "f7f8a186-313e-4a29-bf4e-b6a200dfd1ed"),
                record!("4457ed35-7c10-48c8-9776-456485fdf070"),
            ],
            "any; 0B Kumano's Pupils; 1B Grizzly Bears*2; 0H Lightning Bolt; 0B Mountain; libs Forest*8",
            "to BeginCombat; atk 0->1; blk 1->0; to PostcombatMain; play 3 t=2 pay=4; settle",
            "zone 1=E; zone 2=G1",
        ),
        (
            "CR 601.2f: a spell with flying costs less, and so does one cast face down",
            &[
                record!(witness_only "f424b5e9-8f02-4491-a7d8-c7e088611c6a"),
                record!(witness_only "7776c114-c02a-4694-9b9d-00fbfad2d2a2"),
                record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894"),
            ],
            "any; 0B Warden of Evos Isle; 0B Dream Chisel; 0H Warden of Evos Isle; 0H Thelonite Hermit; 0B Island*4",
            "cast 2; pay 4,5; settle; cast_down 3; pay 6,7; settle",
            "zone 2=B; zone 3=B; face_down 3=y",
        ),
        (
            "a creature that would die goes on top of its owner's library",
            &[
                record!(witness_only "d04a836b-7e42-424d-9600-42a40d0dfccd"),
                record!("4457ed35-7c10-48c8-9776-456485fdf070"),
            ],
            "any; 1B Gravebane Zombie; 0H Lightning Bolt; 0B Mountain; libs Forest*8",
            "play 1 t=0 pay=2; settle",
            "zone 0=L1",
        ),
        (
            "CR 608.2b: any number of target players, one of whom has left",
            &[record!(witness_only "df206fb3-2d98-439e-9f1a-161bdbdc47b2")],
            "any; 0H Hunters' Feast; 0B Forest*4",
            "cast 0; t p0,p1,p2; pay 1..=4; concede 2; settle",
            "life 0=46; life 1=46; life 3=40",
        ),
        (
            "CR 726.3: creatures the monarch controls, whoever that now is",
            &[record!(witness_only "b39f228f-d146-49c6-bab4-5304e0f742d8")],
            "any; 0H Azure Fleet Admiral; 1B Azure Fleet Admiral; 1B Grizzly Bears; 0B Grizzly Bears; 0B Island*4; libs Forest*8",
            "play 0 pay=4..=7; settle; chk monarch=0; to_turn 1; to BeginCombat; atk 1->0; refuse 3->1; blk -; to PostcombatMain; chk monarch=1; to_turn 0; to BeginCombat; atk 0->1; refuse 2->0",
            "monarch=1",
        ),
        (
            "CR 506.2: of two players attacked, the one this creature attacks",
            &[record!(witness_only "ce976cb2-2b69-4d00-918c-d4900244ac86")],
            "any; 0B Keeper of Tresserhorn; 0B Grizzly Bears; libs Forest*8",
            "to BeginCombat; atk 0->2,1->1; to PostcombatMain",
            "life 1=38; life 2=38; life 3=40",
        ),
        (
            "enchanted player casts one spell each turn, and others cast more",
            &[record!(witness_only "6659fae5-09d9-4095-8de3-643afd6ad3be")],
            "any; 0H Curse of Exhaustion; 1H Lightning Bolt*2; 0H Lightning Bolt; 0B Plains*4; 0B Mountain; 1B Mountain*2",
            "play 0 t=p1 pay=4..=7; settle; play 3 t=p1 pay=8; settle; pass; play 1 t=p0 pay=9; settle",
            "attach 0=p1; life 0=37; life 1=37; can_cast 2=n",
        ),
    ]);
}

/// CR 107.1b, 208.3, 603.4, 608.2h: a power, toughness, mana value, counter or hand count bounds
/// a set, a condition or an amount as it stands when that instruction applies.
#[test]
fn comparisons_with_values_read_when_they_apply() {
    const PRIMAL_EMPATHY: &str = record!("24645d9e-5e6d-411d-be41-c2bd1659937f");
    const SELVALA: &str = record!("1d725121-e50c-42f0-9128-56802f07c89e");
    run_cases(&[
        (
            "Blast Zone destroys only the mana value its counters last showed",
            &[record!("393a254f-be31-431a-9341-a51286f8cbce")],
            "any; 0H Blast Zone; 0B Island*5; 1B Sol Ring; 1B Grizzly Bears; 1B Royal Assassin; libs Island*8",
            "land 0; req; act 0; x 1; pay 1,2; settle; chk ctr 0:charge=2; to_turn 0; to_main 0; act 0.1; pay 3,4,5; settle",
            "zone 0=G0; zone 6=B; zone 7=G1; zone 8=B",
        ),
        (
            "Nightmare Unmaking spares power equal to the hand",
            &[record!("285fecb7-f872-454d-ac2f-bc5615c70cd8")],
            "any; 0H Nightmare Unmaking; 0H Island*2; 0B Swamp*5; 1B Llanowar Elves; 1B Grizzly Bears; 1B Colossal Dreadmaw",
            "cast 0; mode 0; pay 3,4,5,6,7; settle",
            "zone 8=B; zone 9=B; zone 10=E",
        ),
        (
            "Primal Empathy draws on a tie",
            &[PRIMAL_EMPATHY],
            "any; 0B Primal Empathy; 0B Grizzly Bears; 1B Isamaru, Hound of Konda; libs Island*8",
            "to_turn 0",
            "hand 0=1; ctr 1:+1=0",
        ),
        (
            "Primal Empathy adds a counter when behind",
            &[PRIMAL_EMPATHY],
            "any; 0B Primal Empathy; 0B Grizzly Bears; 1B Colossal Dreadmaw; libs Island*8",
            "to_turn 0",
            "hand 0=0; ctr 1:+1=1",
        ),
        (
            "Selvala: a tied entrant draws nothing, a strictly greater one draws after it dies",
            &[SELVALA],
            "any; 0B Selvala, Heart of the Wilds; 0H Grizzly Bears; 0H Colossal Dreadmaw; 0H Murder; 0B Forest*8; 0B Swamp*3; libs Island*8",
            "play 1 pay=4,5 prio; settle; chk hand 0=2; play 2 pay=6..=11 prio; pass 4; req; chk stack=1; play 3 t=2 pay=12,13,14 prio; pass 4; req; chk zone 2=G0; choice; opt y; settle",
            "hand 0=1",
        ),
        (
            "Selvala adds mana equal to her side's greatest power",
            &[SELVALA],
            "any; profile=mana-production; 0B Selvala, Heart of the Wilds; 0B Colossal Dreadmaw; 0B Forest; 1B Yargle and Multani; libs Island*8",
            "mana 0; pay 2; cols R,R,G,G,U,W; req",
            "mana 0=W:1,U:1,R:2,G:2",
        ),
        (
            "Selvala adds nothing for a negative greatest power",
            &[SELVALA, record!("377c217b-ddad-4e1a-9122-f347113d3dfa")],
            "any; profile=mana-production; 0B Selvala, Heart of the Wilds; 0H Agony Warp; 0B Island; 0B Swamp; 0B Forest; 1B Grizzly Bears; libs Island*8",
            "play 1 t=0,5 pay=2,3 prio; settle; chk pt 0=-1/3; mana 0; pay 4; req",
            "mana 0=-; tap 0=y",
        ),
        (
            "Arbor Adherent reads the other creatures' toughness",
            &[record!("9640225a-8f31-495f-b9de-53ed348ff24b")],
            "any; profile=mana-production; 0B Arbor Adherent; 0B Storm Crow; 1B Colossal Dreadmaw; libs Island*8",
            "mana 0; pick 1; col U; req",
            "mana 0=U:2",
        ),
        (
            "Thickest in the Thicket counts its target's own power",
            &[record!("4d60dae0-7be4-4859-99ac-781a27bcfd93")],
            "any; 0H Thickest in the Thicket; 0B Forest*5; 0B Grizzly Bears; 0B Colossal Dreadmaw; libs Island*8",
            "play 0 pay=1..=5 prio; choice; t 6; settle",
            "ctr 6:+1=2; pt 6=4/4; ctr 7:+1=0",
        ),
    ]);
}

#[test]
fn filter_terms_chosen_type_bounds_modified_and_shared_characteristics() {
    run_cases(&[
        (
            "bastion protector buffs only commander creatures",
            &[BASTION_PROTECTOR],
            "0B! Isamaru, Hound of Konda; 0B Grizzly Bears; 0B Bastion Protector; libs Forest*8",
            "recover",
            "pt 0=4/4; has_kw 0=indestructible; pt 1=2/2; no_kw 1=indestructible",
        ),
        (
            "kindred dominance destroys non-chosen creature types",
            &[KINDRED_DOMINANCE],
            "0H Kindred Dominance; 0B Grizzly Bears; 1B Isamaru, Hound of Konda; 0B Swamp*7; libs Forest*8",
            "play 0 pay=3..=9 prio; choice; ctype Bear; settle; restore; recover",
            "zone 1=B; zone 2=G1",
        ),
        (
            "Kindred Discovery draws for a Bear only",
            &[KINDRED_DISCOVERY],
            "0H Kindred Discovery; 0H Grizzly Bears; 0H Isamaru, Hound of Konda; 0B Island*5; 0B Forest*2; 0B Plains; libs Forest*8",
            "play 0 pay=3..=7 prio; choice; ctype Bear; settle; play 1 pay=8,9 prio; settle; chk hand 0=2; play 2 pay=10 prio; settle",
            "hand 0=1",
        ),
        (
            "Herald's Horn takes a Bear from library top",
            &[HERALDS_HORN],
            "0H Herald's Horn; 0B Island*3; 0L Grizzly Bears; libs Forest*8",
            "play 0 pay=1..=3 prio; choice; ctype Bear; settle; to_choice; opt y; settle",
            "zone 4=H0",
        ),
        (
            "Fell the Mighty compares against target's power",
            &[FELL_THE_MIGHTY],
            "0H Fell the Mighty; 0B Grizzly Bears; 1B Colossal Dreadmaw; 1B Isamaru, Hound of Konda; 0B Plains*5; libs Forest*8",
            "play 0 t=1 pay=4..=8 prio; settle",
            "zone 1=B; zone 2=G1; zone 3=B",
        ),
        (
            "Unliving Psychopath bounds target by source power",
            &[UNLIVING_PSYCHOPATH],
            "0B Unliving Psychopath; 0B Swamp*3; 1B Llanowar Elves; 1B Grizzly Bears; libs Forest*8",
            "act 0; pay 1; settle; act 0; pay 2; settle; act 0.1; chk has_offer=4; chk no_offer=5; t 4; pay 3; settle",
            "pt 0=2/2; zone 4=G1; zone 5=B",
        ),
        (
            "Trygon Predator targets only permanents controlled by damaged player",
            &[TRYGON_PREDATOR],
            "0B Trygon Predator; 1B Sol Ring; 2B Sol Ring; libs Island*8",
            "atk 0->1; to_choice; chk has_offer=1; chk no_offer=2; t 1; to_choice; flag y; settle",
            "zone 1=G1; zone 2=B",
        ),
        (
            "Novijen puts counters only on creatures that entered this turn",
            &[NOVIJEN],
            "0B Novijen, Heart of Progress; 0B Forest*2; 0B Island; 0B Grizzly Bears; 0H Llanowar Elves",
            "cast 5; pay 1; settle; act 0; pay 2,3; settle",
            "pt 5=2/2; pt 4=2/2",
        ),
        (
            "Chishiro counts equipped and counter-modified creatures",
            &[CHISHIRO, BOOTS],
            "profile=attachment-witness; 0B Chishiro, the Shattered Blade; 0B Swiftfoot Boots; 0B Grizzly Bears*2; 0B Forest*2; libs Forest*8",
            "use 1 t=2 check; to End; settle; chk pt 2=3/3; chk pt 3=2/2; to_turn 0; to Main; use 1 t=3 check; to End; settle",
            "pt 2=4/4; pt 3=3/3",
        ),
        (
            "names match across artifact copies only for the target's controller",
            &[
                record!("dc29cb25-57f5-4cac-9764-efa644b41296"),
                record!("dd6601c6-810d-4883-89d2-5d31419fb1cc"),
            ],
            "0H Legions to Ashes; 1B Sol Ring*2; 0H Relm's Sketching; 0B Island*4; 1H Relm's Sketching; 1B Island*4; 0B Plains*2; 0B Swamp; libs Island*6",
            "play 3 t=1 pay=4..=7 check; to_main 1; play 8 t=1 pay=9..=12 check; to_main 0; chk tok 0=1; chk tok 1=1; play 0 t=1 pay=13..=15 prio; restore; settle",
            "zone 1=E; zone 2=B; tok 0=1; tok 1=0",
        ),
        (
            "each attacker counts other attackers sharing a type once",
            &[
                record!("a27445db-33f2-4571-98b5-83206b797484"),
                record!("d50b1d2e-1825-432a-ab73-068fdc356f50"),
            ],
            "any; 0B Shared Animosity; 0B Grizzly Bears*2; 0B Universal Automaton; 0B Llanowar Elves; 0B Grizzly Bears",
            "atk 1->1,2->1,3->1,4->1; order 0,1,2,3; req; restore; settle",
            "pt 1=4/2; pt 2=4/2; pt 3=4/1; pt 4=2/1; pt 5=2/2",
        ),
        (
            "Let the Galaxy Burn spares a creature that entered this turn",
            &[record!("8c70980b-3c38-4624-8f19-5e29d271acf5")],
            "0H Let the Galaxy Burn; 0H Grizzly Bears; 1B Grizzly Bears; 0B Forest*2; 0B Mountain*6; libs Island*8",
            "play 1 pay=3,4 check; play 0 x=0 pay=5..=10 check",
            "zone 1=B; zone 2=G1",
        ),
        (
            "Wakka sees a counter an opponent's effect put on him",
            &[WAKKA, BATTLEGROWTH],
            "any; 0B Wakka, Devoted Guardian; 0B Grizzly Bears; 1H Battlegrowth; 1B Forest; libs Island*8",
            "pass; play 2 t=0 pay=3 check; to End; settle_stack",
            "ctr 0:+1=1; ctr 1:+1=1",
        ),
        (
            "Wakka ignores a counter put on another creature",
            &[WAKKA, BATTLEGROWTH],
            "any; 0B Wakka, Devoted Guardian; 0B Grizzly Bears; 1H Battlegrowth; 1B Forest; libs Island*8",
            "pass; play 2 t=1 pay=3 check; to End; settle_stack",
            "ctr 0:+1=0; ctr 1:+1=1",
        ),
        (
            "Ghalta puts any number of creature cards from hand onto the battlefield",
            &[record!(witness_only "b8f16311-be5a-4648-b024-849a61dff0bc")],
            "any; 0H Ghalta, Stampede Tyrant; 0H Grizzly Bears*3; 0H Sol Ring; 0B Forest*8; libs Forest*8",
            "play 0 pay=5..=12 prio; to_choice; chk no_offer=4; pickc 1,3; settle; restore",
            "zone 1=B; zone 2=H0; zone 3=B; zone 4=H0",
        ),
        (
            "Technomancer returns cards while their total mana value is 6 or less",
            &[
                record!(witness_only "3f97541e-34f3-4f7f-8ac2-7167b2ec9b33"),
                record!("57fe5c94-ee93-45c6-bf7e-89d177d0fe70"),
                record!("f90fe86c-5cca-483b-93c2-6e856fa01c88"),
            ],
            "any; 0H Technomancer; 0G Metrognome; 0G Darksteel Myr*2; 0G Grizzly Bears; 0B Swamp*7; libs Forest*8",
            "play 0 pay=5..=11 prio; to_choice; chk no_offer=4; pickc 2; pickc 3; settle; restore",
            "zone 1=G0; zone 2=B; zone 3=B; zone 4=G0; gy 0=5",
        ),
        (
            "Lullmage's Familiar sees a kicked spell and not one cast without its kicker",
            &[
                record!(witness_only "2a56fe0b-f8a9-499c-bce1-cec6cb3b66f0"),
                record!("a4555bd2-be42-442a-8ead-3398318e91c5"),
            ],
            "any; 0B Lullmage's Familiar; 0H Citanul Woodreaders*2; 0B Forest*9; libs Forest*9",
            "cast 1; add_cost -; pay 3,4,5; settle; chk life 0=40; cast 2; add_cost 0; pay 6..=11; settle; restore",
            "life 0=42",
        ),
        (
            "Keral Keep Disciples sees a Chandra's loyalty ability and no other ability",
            &[
                record!(witness_only "0a865453-ddc8-4403-8f1e-5752e3582458"),
                record!("0c2a9131-f3d7-4f71-8bcc-3c169574b2e3"),
                record!("8ad0d89b-beef-40f7-8ce8-65589e3970be"),
            ],
            "any; 0B Keral Keep Disciples; 0B Chandra, Flamecaller; 0B Walking Bulwark; 0B Mountain*4; libs Forest*9",
            "use 2.0 t=2 pay=3,4; settle; chk life 1=40; act 1.0; settle; restore",
            "life 0=40; life 1=39; life 2=39; life 3=39; tok 0=2",
        ),
        (
            "each player with exactly 13 life loses, then the others gain 1",
            &[record!(witness_only "d5b131c7-29d4-4745-95e3-70bdf9bf54b3")],
            "any; life 0=14; life 2=13; 1B Triskaidekaphobia; libs Forest*8",
            "to_choice; mode 0; settle; restore",
            "live 0=y; live 2=n; life 0=15; life 1=41",
        ),
        (
            "Forbidden Crypt's owner loses in the middle of a draw and the game goes on",
            &[
                record!(witness_only "8b34b211-985b-4934-bb3b-8e6672685ac2"),
                record!("c6207f6a-a624-4754-88f5-dbe700c841ff"),
            ],
            "any; 0B Forbidden Crypt; 0H Sign in Blood; 0B Swamp*2; libs Forest*8",
            "play 1 t=p0 pay=2,3 prio; settle; restore; to_main 1",
            "live 0=n; live 1=y; live 2=y",
        ),
        (
            "Kodama of the West Tree sees the modified creature's damage alone",
            &[
                record!(witness_only "d69b1e68-8d8e-460b-9eb4-6a68be886197"),
                BATTLEGROWTH,
            ],
            "any; 0B Kodama of the West Tree; 0B Grizzly Bears; 0B Llanowar Elves; 0H Battlegrowth; 0B Forest; empty; libs Forest*8",
            "play 3 t=1 pay=4 check; atk 1->1,2->1; blk -; to_choice; pick 0; settle; restore",
            "lib 0=7; shuffles 0=1; life 1=36",
        ),
        (
            "linked name matches the frozen mana producer",
            &[record!("e48f9fc7-72cf-4c3a-b3b3-d237edc01310")],
            "0H Extraplanar Lens; 0B Island*4; 1B Island; 1B Mountain; libs Island*6",
            "play 0 pay=1,2,3 prio; choice; t 4; choice; opt y; settle; restore; to_main 1; mana 5; mana 6; req",
            "zone 4=E; mana 1=U:2,R:1; stack=0",
        ),
        (
            "borrowed nonland returns to its owner; attacking Dragon's defender shrinks",
            &[
                record!("c52cfb41-18f3-4e73-b5e7-d75baf74e578"),
                record!("b26c91d9-87de-45f7-a24c-bbe0cef3a35c"),
                record!("1817acd5-5ed0-47b8-8e56-4715a488867e"),
            ],
            "0H River's Rebuke; 0B Island*6; 2>1B Sol Ring; 1B Forest; 0B Silumgar, the Drifting Death; 0B Sparktongue Dragon; 2B Grizzly Bears",
            "play 0 t=p1 pay=1..=6; atk 10->2; settle",
            "zone 7=H2; zone 8=B; pt 11=1/1",
        ),
    ]);
}

/// CR 400.7, 700.4: "put there from the battlefield this turn" survives sampled search projection.
#[test]
fn put_there_from_the_battlefield_this_turn() {
    use mtg_core::testkit::*;
    let mut live = mtg_witness::run(
        &[FAITHS_REWARD, SMALLPOX],
        "0H Faith's Reward; 0H Smallpox; 0H Grizzly Bears; 0G Grizzly Bears; 0B Grizzly Bears; 0B Swamp*2; 0B Plains*4; libs Forest*92",
        "cast 1; pay 5,6; to_choice; pickc 2; to_choice; pickc 5; settle",
        "zone 4=G0; zone 5=G0",
    );
    let (mut sample, root_map) = super::search_projection::sampled_root(&live);
    let seat = PlayerId(0);
    let cards = [0, 2, 3, 4, 5, 7, 8, 9, 10];
    let mapped = cards.map(|card| {
        let handle = live.handle_for(seat, live.obj(card)).unwrap();
        let local = root_map.object(&handle).unwrap();
        sample.resolve_handle(seat, &local).unwrap().card.0
    });
    for (game, [spell, discard, buried, creature, land, mana @ ..]) in
        [(&mut live, cards), (&mut sample, mapped)]
    {
        Driver::cast(game, CardId(spell));
        Driver::pay(game, &mana);
        game.resolve_with(|_, d| panic!("unexpected decision {d:?}"));
        mtg_witness::check(
            game,
            &format!("zone {creature}=B; zone {land}=B; zone {discard}=G0; zone {buried}=G0"),
        );
    }
    live.checked_recoverable();
}
