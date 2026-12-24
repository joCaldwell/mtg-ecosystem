//! Alternative-cost & graveyard keywords: evoke, unearth, retrace, dash, prowl, surge, freerunning, blitz, sneak, mayhem, graveyard abilities/triggers.
//! CR 113.6m, 118.9, 400.7, 601.2b/f-h, 603.4, 603.7, 614.1a, 702.74a, 702.81a, 702.84a, 702.109a, 702.117a, 702.152a, 702.173a, 702.187b, 702.190a, 903.9b.
use super::*;
use mtg_witness::run_cases;

const MULLDRIFTER: &str = record!("24d0f5e7-0d9e-4b76-900e-a7274e80312d");
const DREGSCAPE_ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
const FLAME_JAB: &str = record!("05eccdee-84f8-42d5-b79c-36d081656915");
const MARDU_SCOUT: &str = record!("c18ab011-c5e0-4174-b623-d89e4d745ce6");
const BLOODGHAST: &str = record!("e97f9c2b-b41e-4f36-9245-77c0ac125647");
const SCOURGE: &str = record!("32972d7a-c7c6-437c-8e7c-6c7d56b130e4");
const LIER: &str = record!("f224db3d-cdd2-43f2-b625-4b861efa6449");
const HERON: &str = record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3");
const NOTE: &str = record!("49c0aac5-d650-4ada-a194-3bf77f104bc1");
const HEMOPHAGE: &str = record!("46bfdcec-7cdc-413e-aa77-ed98b64f147b");
const CLONE: &str = record!("42226b87-0746-4ebf-9fd0-108d508462af");
const YOUNG_WOLF: &str = record!("8b492764-10b6-4506-be11-22daa9220a91");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
const DEMONIC_EMBRACE: &str = record!("d185c829-ef12-403a-a071-7520a0293d4a");
const SOLITUDE: &str = record!("dcb9c2a7-ae54-4ddc-a567-640bf4bf4366");
const THIEF: &str = record!("d39a1e12-bb6b-4e7a-96a4-5dab98084716");
const CUTTHROAT: &str = record!("76b003e0-15af-4f22-bdf2-1ade5430964a");
const DETECTION: &str = record!("e16c5516-f73c-40c4-9ffa-39c6b2e92ab7");
const CRUSH: &str = record!("4ede153c-89cb-4121-bf23-a1d213d6f238");
const GUARDIAN: &str = record!("fd55d686-510e-4b6c-b8eb-458ee7c19fff");
const LEONARDO: &str = record!("348c7e22-2179-41b8-a5d2-8dd488e7e66d");
const ELECTRO: &str = record!("e9222f89-e495-4502-bb0c-f5e802686b01");
const COOKBOOK: &str = record!("37d5c720-d090-44bc-91df-0a7bab79a03e");

#[test]
fn alternative_cost_and_graveyard_scenarios() {
    run_cases(&[
        (
            "evoke pays reduced cost, draws, and sacrifices on entry",
            &[MULLDRIFTER],
            "0H Mulldrifter; 0B Island*3",
            "cast 0; chk offer_cost=evoke=2+U; add_cost evoke; req; restore; chk cost=2+U; pay 1..=3; settle_order",
            "hand 0=2; zone 0=G0",
        ),
        (
            "a commander mutates twice into one permanent and leaves as three cards",
            &[HERON, HEMOPHAGE],
            "any; 0H Dreamtail Heron; 0H Insatiable Hemophage; 0H Unsummon; 0B! Isamaru, Hound of Konda; 0B Island*5; 0B Swamp*3; libs Island*5",
            "cast 0; add_cost mutate; t 3; pay 4..=7; choice; leaves; restore; inst 0; settle_order; \
             chk pt 3=3/4; chk kw 3=Flying,Mutate; chk hand 0=3; \
             cast 1; add_cost mutate; t 3; pay 9..=11; choice; inst 1; settle_order; \
             chk pt 3=3/4; chk kw 3=Deathtouch,Flying,Mutate; chk hand 0=3; chk life 0=42; chk life 1=38; chk life 2=38; chk life 3=38; \
             cast 2; t 3; pay 8; choice; restore; flag cmd; settle",
            "zone 3=C0; zone 0=H0; zone 1=H0; hand 0=4",
        ),
        (
            "a mutating spell whose target left enters as a creature",
            &[HERON],
            "any; 0H Dreamtail Heron; 0B Grizzly Bears; 0B Island*4; 1H Unsummon; 1B Island; libs Island*4",
            "cast 0; add_cost mutate; t 1; pay 2..=5; pass; cast 6; t 1; pay 7; settle_order",
            "zone 1=H0; zone 0=B; pt 0=3/4; kw 0=Flying,Mutate; hand 0=1",
        ),
        (
            // CR 702.140e, 731.2e: covered by a face-up card, a cloaked creature keeps its ward.
            "mutate over a cloaked creature keeps its ward",
            &[NOTE, HERON],
            "any; 0B Ransom Note; 0L Grizzly Bears; 0H Dreamtail Heron; 0B Island*6; 1H Unsummon; 1B Island; libs Island*4",
            "act 0; mode 0; pay 3,4; settle; chk face_down 1=y; cast 2; add_cost mutate; t 1; pay 5..=8; choice; inst 0; settle_order; pass; cast 9; t 1; pay 10; req; chk stack=2; choice; restore; opt n; settle",
            "zone 9=G1; zone 1=B; face_down 1=n; pt 1=3/4; kw 1=Flying,Mutate,Ward",
        ),
        (
            // CR 702.140e: each of two components with the same values has its own trigger.
            "a card mutating onto a copy of itself triggers twice",
            &[CLONE, HERON],
            "any; 0B Dreamtail Heron; 0H Clone; 0H Unsummon; 0B Island*9; libs Island*5",
            "cast 1; pay 3..=6; to_choice; pickc 0; settle; cast 2; t 0; pay 7; settle; \
             cast 0; add_cost mutate; t 1; pay 8..=11; choice; inst 0; to_pending; chk triggers=2; restore; settle_order",
            "hand 0=2; pt 1=3/4; triggers=0",
        ),
        (
            // CR 731.3c, 702.93a: undying returns every card, each with its counter.
            "undying returns both cards of a merged permanent",
            &[YOUNG_WOLF, HERON, MURDER],
            "any; 0B Young Wolf; 0H Dreamtail Heron; 0H Murder; 0B Island*4; 0B Swamp*3; libs Island*5",
            "cast 1; add_cost mutate; t 0; pay 3..=6; choice; inst 0; settle_order; \
             cast 2; t 0; pay 7..=9; choice; restore; order 0,1; settle",
            "zone 0=B; zone 1=B; ctr 0:+1/+1=1; ctr 1:+1/+1=1; pt 0=2/2; pt 1=4/5",
        ),
        (
            "evoke decline reverses when short on mana",
            &[MULLDRIFTER],
            "0H Mulldrifter; 0B Island*3",
            "cast 0; chk reason=0:AdditionalCosts; add_cost -; req; restore; chk cost=4+U; pay 1..=3; chk reason=0:Priority",
            "stack=0; zone 0=H0",
        ),
        (
            "unearth haste attack and end-step exile",
            &[DREGSCAPE_ZOMBIE],
            "0G Dregscape Zombie; 0B Swamp; 0H Dregscape Zombie",
            "chk can_act 0=y; chk can_act 2=n; act 0; restore; pay 1; chk zone 0=G0; settle_order; chk zone 0=B; to Attackers; chk has_offer=0; atk 0->1; to End; settle_order",
            "zone 0=E; life 1=38",
        ),
        (
            // CR 608.2h, 702.97a: the power it last had there, not counting itself or later arrivals.
            "scavenge counts the exiled card's last power in the graveyard, as a sorcery",
            &[record!("f852adf6-3e54-4a1d-92e1-7dbc6d2228ce")], // Boneyard Mycodrax
            "step=Upkeep; 0G Boneyard Mycodrax; 0G Grizzly Bears; 0G Storm Crow; 0B Swamp*5; 0B Isamaru, Hound of Konda; 0B Grizzly Bears; 0H Lightning Bolt; 0B Mountain",
            "chk can_act 0=n; to_main 0; act 0; t 8; pay 3..=7; restore; chk zone 0=E; cast 10; t 9; pay 11; settle",
            "zone 9=G0; ctr 8:+1=2",
        ),
        (
            "unearth exile replacement redirects death to exile",
            &[DREGSCAPE_ZOMBIE],
            "any; 0G Dregscape Zombie; 0B Swamp; 0H Lightning Bolt; 0B Mountain",
            "act 0; pay 1; settle_order; chk zone 0=B; cast 2; t 0; pay 3; settle_order; recover",
            "zone 0=E",
        ),
        (
            "graveyard permission alternative cost sacrifices instead of the mana cost",
            &[SCOURGE],
            "0G Scourge of Nel Toth; 0B Grizzly Bears*2; 0B Swamp*2",
            "cast 0; req; chk reason=Pay; pay 3,4; req; chk reason=0:SacrificeCost; pickc 2,1; settle",
            "zone 0=B; zone 1=G0; zone 2=G0",
        ),
        (
            "Past in Flames grants flashback only to cards already in the graveyard",
            &[
                record!("37a18736-5fe2-4897-809b-013497bdd890"), // Past in Flames
                record!("9d08af23-9f4a-4097-9abc-3b17475ab744"), // Act of Treason
                record!("83101ba8-a569-4827-8c53-9ca0dfcd59a7"), // Thought Scour
            ],
            "0H Past in Flames; 0G Act of Treason; 0H Thought Scour; 0B Mountain*7; 0B Island; 1B Grizzly Bears; 0L Act of Treason*3",
            "play 0 pay=3..=6; play 2 t=p0 pay=10; chk zone 13=G0; chk can_cast 13=n; chk can_cast 1=Flashback Act of Treason=2+R@Past in Flames; leaves; cast 1; t 11; chk cost=2+R; pay 7..=9; recover; chk stack_cast 1=flashback@Past in Flames; settle",
            "zone 1=E; ctrl 11=0",
        ),
        (
            "printed and granted flashback show the chosen cost and grantor",
            &[LIER, THINK_TWICE],
            "0B Lier, Disciple of the Drowned; 0G Lightning Bolt; 0B Mountain; 0G Think Twice",
            "chk can_cast 3=Flashback Think Twice=2+U@-; chk can_cast_grant 3=Flashback Think Twice=1+U@Lier, Disciple of the Drowned; cast 1; t p1; pay 2; recover; chk stack_cast 1=flashback@Lier, Disciple of the Drowned; settle",
            "zone 1=E; life 1=37",
        ),
        (
            "graveyard permission added cost pays life and discards",
            &[DEMONIC_EMBRACE],
            "0G Demonic Embrace; 0B Grizzly Bears; 0B Swamp*3; 0H Island",
            "chk can_cast 0=Cast Demonic Embrace from your graveyard=1+B,B=Pay 3 life|Discard a card@Demonic Embrace; cast 0; t 1; pay 2,3,4; req; pickc 5; settle",
            "zone 0=B; zone 5=G0; life 0=37",
        ),
        (
            "bloodghast landfall graveyard trigger",
            &[BLOODGHAST],
            "0G Bloodghast; 0B Bloodghast; 0H Swamp; libs Island*8",
            "land 2; req; chk stack=1; to_choice; chk reason=0:OptionalEffect; opt y; settle_order",
            "zone 0=B; inc 0=1",
        ),
        (
            "flame jab retrace discards only land and returns to graveyard",
            &[FLAME_JAB],
            "0G Flame Jab; 0B Mountain; 0H Lightning Bolt; 0H Forest",
            "chk can_cast 0=y; cast 0; t p1; pay 1; chk reason=0:ChosenObjectCost; chk offer_objs=3; pickc 3; settle_order",
            "zone 0=G0; zone 2=H0; zone 3=G0; life 1=39",
        ),
        (
            "dash replaces cost grants haste and bounces at end step",
            &[MARDU_SCOUT],
            "0H Mardu Scout; 0B Mountain; 0B Forest",
            "cast 0; chk reason=0:AdditionalCosts; chk offer_cost=dash=1+R; add_cost dash; req; restore; pay 1,2; settle_order; to Attackers; chk has_offer=0; atk 0->1; to End; settle_order",
            "zone 0=H0; life 1=37",
        ),
        (
            "evoke by exiling a white card",
            &[SOLITUDE],
            "any; 0H Solitude; 0H Isamaru, Hound of Konda; 1B Grizzly Bears",
            "cast 0; add_cost evoke; pickc 1; choice; order 0,1; t 2; settle",
            "zone 0=G0; zone 1=E; zone 2=E; life 1=42",
        ),
        (
            "prowl once a Rogue you controlled dealt combat damage",
            &[THIEF, CUTTHROAT],
            "any; 0H Enigma Thief; 0B Zulaport Cutthroat; 0B Island*4; 1B Grizzly Bears; 2B Grizzly Bears; 3B Grizzly Bears",
            "cast 0; req; chk cost=5+U,U; cancel; atk 1->1; to PostcombatMain; cast 0; add_cost prowl; pay 2..=5; to_choice; t 6,7,8; settle",
            "zone 0=B; life 1=39; zone 8=H3",
        ),
        (
            "freerunning for a commander's combat damage returns a creature",
            &[DETECTION],
            "any; 0H Escape Detection; 0B! Isamaru, Hound of Konda; 0B Storm Crow; 1B Grizzly Bears",
            "atk 1->1; to PostcombatMain; cast 0; add_cost freerunning; t 3; pickc 2; settle",
            "zone 2=H0; zone 3=H1",
        ),
        (
            "a spell whose surge cost was paid makes its Octopus",
            &[CRUSH],
            "any; 0H Crush of Tentacles; 0H Lightning Bolt; 0B Island*5; 0B Mountain",
            "cast 0; req; chk cost=4+U,U; cancel; play 1 t=p1 pay=7; cast 0; add_cost surge; pay 2..=6; settle",
            "tok 0:Octopus Token=1",
        ),
        (
            "blitz gives haste, sacrifices at the end step and draws",
            &[GUARDIAN],
            "any; 0H Caldaia Guardian; 0B Forest*3",
            "cast 0; add_cost blitz; pay 1..=3; settle; atk 0->1; to End; settle_order",
            "zone 0=G0; life 1=36; hand 0=1; tok 0:Citizen Token=2",
        ),
        (
            "sneak returns an unblocked attacker and enters attacking",
            &[LEONARDO],
            "any; 0H Leonardo, Leader in Blue; 0B Grizzly Bears; 0B Plains*5",
            "atk 1->1; chk can_cast 0=n; blk -; cast 0; pay 2..=6; pickc 1; settle; chk tap 0=y; to PostcombatMain",
            "zone 1=H0; life 1=36",
        ),
        (
            "mayhem casts a card discarded this turn, once",
            &[ELECTRO, COOKBOOK],
            "any; 0H Electro's Bolt; 0G Electro's Bolt; 0B The Underworld Cookbook; 0B Mountain*2; 1B Grizzly Bears",
            "act 2; pickc 0; settle; chk can_cast 1=n; cast 0; t 5; pay 3,4; settle",
            "zone 5=G1; zone 0=G0; can_cast 0=n",
        ),
    ]);
}
