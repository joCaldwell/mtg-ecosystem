//! CR 113.10, 118.9, 601.2b, 601.2f-i, 702.78: costs, prices and timing that a permanent or a resolved effect gives the spells you cast.
use super::*;
use mtg_witness::run_cases;

const WORT: &str = record!("d6b67c7e-3b24-4f60-8e3a-c6ca45229d7f");
const FIST: &str = record!("6fd5e591-fae8-4128-a4d3-a848c8a8ffda");
const KAZA: &str = record!("0b8517c0-0441-4fd9-99ec-2274e57c3cb6");
const DJINN: &str = record!("d7dcf1be-2779-419d-8c90-03800f9e7ea2");
const ANHELO: &str = record!("d3c3f293-6790-4dce-900a-8af0464c2572");
const REFUGE: &str = record!("357ed28b-899f-404b-94ff-6fb2ef81d87b");
const ZAFFAI: &str = record!("3f8a8650-0e38-4926-8f48-526351e6a863");
const BREATH: &str = record!("1954994f-17bf-4ea5-af72-60f9bfcb6569");
const FLAME_JAB: &str = record!("05eccdee-84f8-42d5-b79c-36d081656915");
const INSIGHT: &str = record!("a2cb30d7-c0a9-4f79-bc19-fc88c4986725");
const FLING: &str = record!("24227761-b50e-4b9e-93a2-e82d053b3e3d");
const STATUARY: &str = record!("78b2b68d-6e27-49f3-8373-6e19faf6f679");
const SALVE: &str = record!("8da8644c-75a1-4fe9-8e94-900d948d631c");
const PIKER: &str = record!("50608184-90d3-43d2-a221-deb186c78323");
const ASCENDANCY: &str = record!("d1438681-241b-4d53-9470-4d04a7797ea8");
const PARAGON: &str = record!("ecd8d7f4-7b11-4097-afc0-ef3c81edd90c");
const TOSHIRO: &str = record!("11838086-db2f-4588-ae18-4129c9e2b67d");
const GOLEM: &str = record!("aaed2f39-6d5d-4880-a7c4-5a045399dab3");
const MUSIC_BOX: &str = record!("8110f15d-82db-4299-a959-09c22475daec");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const FLAMES: &str = record!("37a18736-5fe2-4897-809b-013497bdd890");
const MIND_EATER: &str = record!("dfea918b-5702-4c12-ba36-e6aa4ace09c7");
const ALUREN: &str = record!("44e02e70-07ab-4795-8037-55185bd11d54");
const HULK: &str = record!("8c4da760-8913-46ca-b00c-bba6d877d482");
const JOY: &str = record!("3b3ecaf2-7e95-4b62-9bc0-a61985508808");
const AUGURY: &str = record!("c9160997-0305-47f5-9a2f-77588d167da0");
const AMULET: &str = record!("f3d4f5ab-0ff4-48e1-8cf0-163b290804a5");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const RELAY: &str = record!("973c684c-a396-4e40-8aaa-365bc64a6f9a");
const PARTITION: &str = record!("2cfd5c18-47d0-4549-aacc-2428db21df2f");
const YENNETT: &str = record!("4eec6838-3565-407f-8941-ce9421402f0b");
const EDGAR: &str = record!("75348d55-99cd-4dab-97be-1f818c43a69d");
const BOLT: &str = record!("4457ed35-7c10-48c8-9776-456485fdf070");
const PLANETARIUM: &str = record!("f89d093d-c815-4df7-a348-2005aa227586");
const OPT: &str = record!("713332c1-5bd8-400f-bfff-c1ca0697a043");
const FRENZY: &str = record!("3715e8b8-31df-499b-8a91-1bcd1199d6eb");

#[test]
fn a_spell_is_cast_with_what_a_permanent_gives_it() {
    run_cases(&[
        (
            "a kicked spell with conspire unpaid isn't copied",
            &[WORT, BREATH, PIKER],
            "any; 0H Breath of Darigaaz; 0B Wort, the Raidmother; 0B Goblin Piker*2; 0B Mountain*4",
            "cast 0; chk offer_count=2; add_cost 0; pay 4..=7; settle",
            "life 1=36; zone 1=G0",
        ),
        (
            "tapping two creatures of its color copies it, kicked as it is",
            &[WORT, BREATH, PIKER],
            "any; 0H Breath of Darigaaz; 0B Wort, the Raidmother; 0B Goblin Piker*2; 0B Mountain*4; 0B Grizzly Bears",
            "cast 0; add_cost 0,1; pay 4..=7; chk reason=0:Things; chk offer_objs=1,2,3; pickc 2,3; settle",
            "life 1=32",
        ),
        (
            "a retraced spell discards a land and is conspired",
            &[WORT, FLAME_JAB, PIKER],
            "any; 0G Flame Jab; 0B Wort, the Raidmother; 0B Goblin Piker*2; 0B Mountain; 0H Forest",
            "cast 0; add_cost 0; t p1; pay 4; pickc 2,3; pickc 5; pass 4; pick -; settle",
            "life 1=38; zone 5=G0; tap 2=y",
        ),
        (
            "the giver's owner leaves during payment: the cast stands, uncopied",
            &[WORT, FLAME_JAB, PIKER],
            "any; 0H Flame Jab; 1>0B Wort, the Raidmother; 0B Goblin Piker*2; 0B Mountain",
            "cast 0; leaves; add_cost 0; t p2; pay 4; concede 1; req; pickc 2,3; settle",
            "life 2=39; tap 2=y; zone 0=G0",
        ),
        (
            "five colors replace a commander's mana cost, never its tax",
            &[FIST, FLAME_JAB, PIKER],
            "any; 0C! Goblin Piker; 0H Flame Jab; 0B Fist of Suns; 0B Mountain*4; 0B Plains; 0B Island; 0B Swamp; 0B Forest*3",
            "cast 0; add_cost -; pay 3,4; settle_stack; cast 1; add_cost -; t 0; pay 5; pass 4; flag cmd; settle; chk zone 0=C0; cast 0; add_cost 0; req; chk cost=2+W,U,B,R,G; pay 6..=12; settle",
            "zone 0=B",
        ),
        (
            "replicate for the spell's own mana cost, paid twice",
            &[DJINN, FLAME_JAB],
            "any; 0H Flame Jab; 0B Djinn Illuminatus; 0B Mountain*3",
            "cast 0; add_cost 0,0; t p1; pay 2..=4; pass 4; pick -; pick -; settle",
            "life 1=37",
        ),
        (
            "only the first spell of the turn has casualty",
            &[ANHELO, FLAME_JAB, PIKER],
            "any; 0H Flame Jab*2; 0B Anhelo, the Painter; 0B Goblin Piker; 0B Mountain*2",
            "cast 0; add_cost 0; t p1; pay 4; pickc 3; pass 4; req; recover; pick -; settle; cast 1; t p1; pay 5; settle",
            "life 1=37; zone 3=G0",
        ),
        (
            "an artifact taps for mana beside two sacrifices",
            &[ANHELO, FLING, STATUARY, PIKER],
            "any; 0H Fling; 0B Anhelo, the Painter; 0B Inspiring Statuary; 0B Goblin Piker; 0B Grizzly Bears; 0B Mountain; 0B Darksteel Relic",
            "cast 0; add_cost 0; t p1; reserve 6; pay 5; pickc 4; pickc 3; req; recover; pass 4; pick -; settle",
            "life 1=36; tap 6=y; zone 3=G0; zone 4=G0",
        ),
        (
            "one spell each turn is free",
            &[ZAFFAI, INSIGHT],
            "any; 0H Chemister's Insight*2; 0B Zaffai and the Tempests; libs Forest*8",
            "cast 0; add_cost 0; settle; chk hand 0=3; cast 1; chk reason=0:Pay",
            "zone 0=G0",
        ),
        (
            "a free modal spell names its mode first",
            &[ZAFFAI, SALVE],
            "any; 0H Healing Salve; 0B Zaffai and the Tempests",
            "cast 0; req; recover; mode 0; req; add_cost 0; t p0; settle",
            "life 0=43",
        ),
    ]);
}

#[test]
fn a_resolved_effect_changes_the_next_spells() {
    run_cases(&[
        (
            "the next spell costs less, and a reversed cast keeps the discount",
            &[KAZA, BREATH],
            "any; 0H Breath of Darigaaz*2; 0B Kaza, Roil Chaser; 0B Mountain*4",
            "act 2; settle_stack; cast 0; req; leaves; add_cost -; chk cost=0+R; cancel; cast 0; add_cost -; chk cost=0+R; pay 3; settle; cast 1; add_cost -; chk cost=1+R; pay 4,5; settle",
            "life 1=38",
        ),
        (
            "a sorcery is cast on another player's turn",
            &[REFUGE, BREATH],
            "any; 0H Breath of Darigaaz; 0B Alchemist's Refuge; 0B Mountain*2; 0B Forest; 0B Island",
            "to_turn 1; pass 3; chk can_cast 0=n; act 1; pay 4,5; settle_stack; pass 3; chk can_cast 0=y; cast 0; add_cost -; pay 2,3; settle",
            "life 1=39",
        ),
        (
            "the next matching spell is free, and only that one",
            &[HULK, PIKER],
            "any; 0H World War Hulk; 0H Goblin Piker*2; 0B Forest*5; 0B Mountain*2",
            "cast 0; pay 3..=7; settle; cast 1; add_cost 0; settle; chk zone 1=B; cast 2; chk reason=0:Pay; pay 8,9; settle",
            "zone 2=B",
        ),
        (
            "an opponent casts for free at instant speed, on another's turn only so",
            &[ALUREN, PIKER],
            "any; 0B Aluren; 1H Goblin Piker; 1B Mountain*2",
            "pass; cast 1; add_cost 0; settle",
            "zone 1=B; tap 2=n",
        ),
        (
            "a free price is no way around a rule against the creature a bestow card is",
            &[
                ALUREN,
                record!("b5cd9c55-34ad-4e1f-92b2-527c9babc4d4"),
                record!("57b3f7fc-1812-4134-a645-6cef48a8aa71"),
            ],
            "any; 0B Aluren; 0B Steel Golem; 0H Nighthowler; 1H Nighthowler; 0B Swamp*5",
            "chk can_cast 2=y; pass; chk can_cast 3=y; to_main 1; pass 3; chk can_cast 2=n",
            "",
        ),
    ]);
}

/// CR 601.2b, 601.2f, 601.2i, 608.2g, 611.3: a use is spent as the cast
/// completes; what the permission gives stays with that spell or land.
#[test]
fn permissions_with_a_limit_a_price_or_a_consequence() {
    run_cases(&[
        (
            "one enchantment spell a turn costs life equal to its mana value",
            &[
                record!("53716e0b-4d4e-40b0-8370-38e11f73d195"),
                record!("087f9ad7-e74f-40e2-8102-1ed2925d0418"),
            ],
            "any; 0B Demon of Fate's Design; 0H Rest in Peace*2; libs Island*4",
            "cast 1; add_cost 0; settle; cast 2; chk reason=0:Pay",
            "zone 1=B; life 0=38",
        ),
        (
            "an artifact from your hand or graveyard for life",
            &[record!("32476743-c9d4-49ca-bec2-0669c215841b"), STATUARY],
            "any; 0B Anrakyr the Traveller; 0H Inspiring Statuary; 0G Inspiring Statuary; libs Island*4",
            "atk 0->1; pass 4; pick 2; settle",
            "zone 1=H0; zone 2=B; life 0=37",
        ),
        (
            "CR 702.138a: granted escape costs this spell's mana cost plus three other cards",
            &[record!(witness_only "27e0948b-9916-473b-8d8c-a51bdfbc7457")],
            "any; 0G Grizzly Bears; 0B Underworld Breach; 0G Forest*3; 0B Forest*2; libs Forest*6",
            "cast 0; pay 5,6; chk no_offer=0; restore; pickc 2,3,4; settle",
            "zone 0=B; exile=3",
        ),
        (
            "CR 611.3a, 702.81a: retrace is a static's for cards that come later too, each time for a land",
            &[record!("4b8d82fe-571d-4fd6-8d0c-77b7e5ef3e23"), BOLT, PIKER],
            "any; 0B Deeproot Historian; 0B Llanowar Elves; 0G Goblin Piker; 0H Lightning Bolt; 0H Forest; 0H Lightning Bolt; 0B Mountain*3; 0B Forest*2; libs Forest*6",
            "chk can_cast 2=n; cast 3; t 1; pay 6; settle; cast 1; pay 9; chk no_offer=5; restore; pickc 4; settle",
            "zone 1=B; zone 4=G0",
        ),
        (
            "CR 611.2c, 702.133a: jump-start is one card's until end of turn, and the spell is exiled",
            &[record!("5d93b4a9-0d51-45bd-a0e7-90737d019822"), BOLT, PIKER],
            "any; 0H Filigree Racer; 0B Goblin Piker; 0G Lightning Bolt*2; 0H Forest; 0B Mountain*5; libs Forest*8",
            "cast 0; pay 5..=8; settle; to_main 0; act 0; pickc 1; settle; atk 0->1; to_choice; flag accept; choice; t 2; settle_stack; chk can_cast 3=n; cast 2; t p1; pay 5; pickc 4; settle_stack",
            "life 1=37; zone 2=E; zone 4=G0",
        ),
        (
            "CR 702.41a: a spell given affinity counts the caster's artifacts",
            &[record!(witness_only "c4175a34-70bb-47e5-8406-efdc4d2cd079")],
            "any; 0H Grizzly Bears; 0B Sami, Wildcat Captain; 0B Sol Ring; 0B Forest; libs Island*6",
            "play 0 pay=3",
            "zone 0=B; tap 2=n",
        ),
        (
            "one graveyard cast a turn by sacrificing a creature, then exiled",
            &[ASCENDANCY, PIKER],
            "any; 0G Lightning Bolt*2; 0B Maestros Ascendancy; 0B Goblin Piker*2; 0B Mountain*2",
            "chk can_cast_grant 0@2=Cast Lightning Bolt from your graveyard=0+R=Sacrifice a creature@Maestros Ascendancy; cast_grant 0@2; t p1; cancel; cast_grant 0@2; t p1; pay 5; pickc 3; settle; chk can_cast_grant 1@2=n",
            "life 1=37; zone 0=E; zone 3=G0; zone 4=B",
        ),
        (
            "the spell's own X counts toward the mana value a permission allows",
            &[PARAGON, record!("4b515bb0-f275-4400-8032-3173b799ab40")],
            "any; 0G Walking Ballista; 0B Serra Paragon; 0B Mountain*4",
            "cast_grant 0@1; chk x_max=1; x 1; pay 2,3; settle",
            "zone 0=B; ctr 0:+1/+1=1",
        ),
        (
            "a land uses up the cast",
            &[PARAGON, PIKER],
            "any; 0G Forest; 0G Goblin Piker; 0B Serra Paragon; 0B Mountain*2",
            "chk can_cast_grant 1@2=y; chk can_land 0=Play Forest from your graveyard=-@Serra Paragon; land 0; req; chk can_cast_grant 1@2=n",
            "zone 0=B",
        ),
        (
            "a land names which of two permissions that differ it is played under",
            &[
                PARAGON,
                PIKER,
                record!("33c722cf-b4bf-431f-aefd-ee96241a7fbf"),
            ],
            "any; 0G Forest; 0G Goblin Piker; 0B Serra Paragon; 0B Crucible of Worlds; 0B Mountain*2",
            "chk can_land 0=Play Forest from your graveyard=-@Crucible of Worlds; chk can_land 0@2=Play Forest from your graveyard=-@Serra Paragon; land 0@2; req; recover; chk can_cast_grant 1@2=n",
            "zone 0=B",
        ),
        (
            "what the permanent gained outlasts the giver",
            &[PARAGON, PIKER, BREATH],
            "any; 0G Goblin Piker; 0G Forest; 0B Serra Paragon; 0B Mountain*5; 0H Unsummon; 0H Lightning Bolt; 0B Island",
            "cast_grant 0@2; pay 3,4; settle; chk can_land 1=n; cast 8; t 2; pay 10; settle; cast 9; t 0; pay 5; settle",
            "zone 0=E; life 0=42; zone 2=H0",
        ),
        (
            "a resolving trigger's cast is paid for and exiled",
            &[TOSHIRO, PIKER],
            "any; 0H Lightning Bolt; 0G Lightning Bolt; 0B Toshiro Umezawa; 1B Goblin Piker; 0B Mountain*2",
            "cast 0; t 3; pay 4; choice; t 1; choice; cast 1; t p1; pay 5; settle",
            "life 1=37; zone 1=E; zone 0=G0",
        ),
        (
            "the same cast declined",
            &[TOSHIRO, PIKER],
            "any; 0H Lightning Bolt; 0G Lightning Bolt; 0B Toshiro Umezawa; 1B Goblin Piker; 0B Mountain*2",
            "cast 0; t 3; pay 4; choice; t 1; choice; flag decline; settle",
            "life 1=40; zone 1=G0; tap 5=n",
        ),
    ]);
}

/// CR 400.2, 406.3, 601.3, 607.2a, 611.2c, 903.8: which cards a permission
/// opens, who sees them, and how long.
#[test]
fn the_cards_a_permission_opens() {
    run_cases(&[
        (
            "a free commander still costs its tax",
            &[GOLEM, PIKER],
            "any; 0C! Goblin Piker; 0B Geode Golem; 0H Lightning Bolt; 0B Mountain*5",
            "cast 0; pay 3,4; settle_stack; cast 2; t 0; pay 5; pass 4; flag cmd; settle; atk 1->1; blk -; choice; cast 0; req; chk reason=0:Pay; chk cost=2; pay 6,7; settle",
            "zone 0=B; life 1=35",
        ),
        (
            "cards exiled with a permanent may still be played once it left",
            &[MUSIC_BOX, NATURALIZE, PIKER],
            "any; 0L Goblin Piker; 0B Kayla's Music Box; 0H Naturalize; 0B Plains; 0B Mountain*2; 0B Forest*2; 0L Forest*3",
            "act 1.0; pay 3; settle; chk sees 0:0=y; chk sees 1:0=n; to_main 0; act 1.1; settle; cast 2; t 1; pay 6,7; settle; cast 0; pay 4,5; settle",
            "zone 0=B; zone 1=G0",
        ),
        (
            "flashback is given to the cards there then",
            &[FLAMES],
            "any; 0H Past in Flames; 0G Lightning Bolt; 0H Lightning Bolt; 0B Mountain*6",
            "cast 0; pay 3..=6; settle; cast 2; t p1; pay 7; settle; chk can_cast 2=n; cast 1; t p1; pay 8; settle",
            "life 1=34; zone 1=E; zone 2=G0",
        ),
        (
            "only its new holder sees a card exiled face down",
            &[MIND_EATER, PIKER],
            "any; 0B Kheru Mind-Eater; 1H Goblin Piker; 0B Mountain*2",
            "atk 0->1; blk -; to PostcombatMain; chk face_down 1=y; chk sees 0:1=y; chk sees 2:1=n; cast 1; pay 2,3; settle",
            "ctrl 1=0; face_down 1=n",
        ),
        (
            "the top of the library stays open while the hand is closed",
            &[FRENZY, PIKER],
            "any; 0H Forest; 0H Goblin Piker; 0L Forest; 0B Experimental Frenzy; 0B Mountain*2",
            "chk can_land 0=n; chk can_cast 1=n; land 2; settle",
            "zone 2=B; hand 0=2",
        ),
        (
            "one free spell of each type, whichever type an artifact creature turns out to use",
            &[AUGURY, ORNITHOPTER, PIKER],
            "any; 0H Aminatou's Augury; 0L Ornithopter; 0L Goblin Piker*2; 0L Forest*8; 0B Island*8",
            "cast 0; pay 12..=19; to_choice; pick 0; settle; cast 1; settle; chk can_cast 3=y; cast 2; settle; chk can_cast 3=n",
            "zone 1=B; zone 2=B; zone 3=E",
        ),
        (
            "two of three exiled cards, a land among them, and no more",
            &[JOY, PIKER],
            "any; 0H March of Reckless Joy; 0L Mountain; 0L Goblin Piker*2; 0L Forest*4; 0B Mountain*8",
            "cast 0; add_cost -; x 3; pay 8..=11; settle; chk can_cast 3=y; land 1; cast 2; pay 12,13; settle; chk can_cast 3=n",
            "zone 1=B; zone 2=B; zone 3=E",
        ),
        (
            "the next exile ends the play, though not of a spell already cast",
            &[AMULET, PIKER],
            "any; 0H Unstable Amulet*2; 0L Goblin Piker; 0L Forest*8; 0B Mountain*6",
            "cast 0; pay 11,12; settle; cast 1; pay 13,14; settle; act 0; settle; to_main 0; cast 2; pay 11,12; order 0,1; act 0; pass 5; chk zone 4=E; chk zone 2=S; restore; settle",
            "zone 2=B; life 1=38; can_land 4=y",
        ),
        (
            "an exiled land waits for its player's next turn",
            &[RELAY],
            "any; 0H Galvanic Relay; 0L Forest*8; 0B Mountain*3",
            "cast 0; pay 9..=11; settle; chk zone 1=E; chk can_land 1=n; restore; to_main 0; land 1; settle",
            "zone 1=B",
        ),
        (
            "a card not cast is one declined or one that was never offered",
            &[YENNETT, BOLT, PIKER],
            "any; 0B Yennett, Cryptic Sovereign; 0L Lightning Bolt; 0L Forest; 0L Goblin Piker; 0L Forest*8",
            "atk 0->1; to_choice; chk reason=0:OptionalEffect; pick 0; settle; chk zone 1=H0; to_main 0; atk 0->1; settle",
            "zone 3=H0; hand 0=3",
        ),
        (
            "an artifact cast from the graveyard enters tapped",
            &[EDGAR, ORNITHOPTER],
            "any; 0B Edgar, Master Machinist; 0G Ornithopter",
            "cast_grant 1@0; settle",
            "zone 1=B; tap 1=y",
        ),
        (
            "an opponent pays {2} more for the card exiled",
            &[PARTITION, PIKER],
            "any; 0H Soul Partition; 1B Goblin Piker; 0B Plains*2; 1B Mountain*4",
            "cast 0; t 1; pay 2,3; settle; to_main 1; cast 1; pay 4..=7; settle",
            "zone 1=B; tap 7=y",
        ),
        (
            "one free cast each turn, spent by a cast and not by a refusal",
            &[PLANETARIUM, OPT, ORNITHOPTER],
            "any; 0B Planetarium of Wan Shi Tong; 0H Opt*3; 0L Ornithopter*6; 0B Island*3",
            "cast 1; pay 10; to_choice; pick -; to_choice; chk reason=0:OptionalEffect; pick 0; settle; cast 2; pay 11; to_choice; pick -; to_choice; pick 1; settle; cast 3; pay 12; to_choice; pick -; settle",
            "hand 0=3",
        ),
    ]);
}
