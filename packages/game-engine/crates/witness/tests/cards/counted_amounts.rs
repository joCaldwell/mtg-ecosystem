//! CR 107.1a, 122.6, 608.2h, 613.4c, 614.12: dynamic static counts, evaluated token counts, halves, and entry counters.
use mtg_contracts::kir::Verb;
use mtg_core::testkit::*;
use mtg_witness::{exec, record, run, run_cases, setup};

const WIGHT: &str = record!("6397c046-4c59-4f0b-9b44-2a804eb95edf");
const HONOR_GUARD: &str = record!("0595b074-8f25-469d-9e82-ed60c4a7a2cd");
const DEATH_BARON: &str = record!("99024aa8-5687-4d38-8a4b-feef42d6c1ff");
const STORM_HERD: &str = record!("30aa362b-7ab1-486e-9802-1171e0dc2416");
const GISA: &str = record!("0dd894cb-1968-471c-af08-ea7ec5ce8428");
const ENDLESS_RANKS: &str = record!("69d4ecac-4735-4667-bfc1-c8800b436d08");
const INFERNAL_CONTRACT: &str = record!("4372205f-45e6-49c7-b1fd-13a41e20d4de");
const DIREGRAF: &str = record!("fd62ad01-601f-4250-bc2a-8ef3982e45c4");
const GARGOYLE: &str = record!("a175de44-3a7e-4165-8f9a-8173c0df13d6");
pub(super) const GRUMGULLY: &str = record!("fa4afcf7-9cf7-4f67-95b9-1f7fe66bf332");
const OATH: &str = record!("ea168acc-22a1-4ba5-affd-fb813b93535a");
const CUSTODI: &str = record!("c7a8daff-9913-4970-8765-52ba9d9d01db");
const ZEGANA: &str = record!("311e9368-696a-47e7-aa2f-3ef1b1a92e2b");
const SPECTRAL_DELUGE: &str = record!("bb9bb65e-504f-4edd-8d47-d0efa03e7d17");
const GUILDGATE: &str = record!("ad1712d8-809f-410c-8b91-ffe6fb8a69a1");
const MERCURIAL_CHEMISTER: &str = record!("4243baf6-9ac2-4f87-988d-3ebf5e177f3b");
const DISASTER_RADIUS: &str = record!("3322c865-bb2a-4201-9115-979883cd7894");

fn eval_tokens(d: &Definition) -> bool {
    crate::has_verb(
        d,
        |v| matches!(v, Verb::CreateTokens { parts, .. } if parts.iter().any(|p| p.count.as_fixed().is_none())),
    )
}

#[test]
fn dynamic_counts_evaluated_tokens_halves_and_entry_counters() {
    let mut g = setup(
        &[WIGHT, HONOR_GUARD],
        "any; 0B Wight of Precinct Six; 0B Benalish Honor Guard; 0B Isamaru, Hound of Konda; 1B Isamaru, Hound of Konda; 1B Grizzly Bears; 0H Lightning Bolt; 0B Mountain; 1G Grizzly Bears; 1G Lightning Bolt; 0G Grizzly Bears",
    );
    exec(
        &mut g,
        "chk pt 0=2/2; chk pt 1=3/2; play 5 t=4 pay=6 check; chk zone 4=G1; chk pt 0=3/3; chk pt 1=3/2",
    );

    assert!(eval_tokens(&mtg_witness::lower(STORM_HERD)));
    let g = run(
        &[STORM_HERD],
        "any; life 0=6; 0H Storm Herd; 0B Plains*10",
        "play 0 pay=1..=10 check",
        "zone 0=G0; tok 0:Pegasus Token=6",
    );
    assert!(g.has_keyword(
        g.tokens(0, Some("Pegasus Token"))[0],
        KeywordAbility::Flying
    ));

    let mut g = setup(
        &[GISA],
        "any; 0B Ghoulcaller Gisa; 0B Colossal Dreadmaw; 0B Swamp",
    );
    assert!(eval_tokens(g.copiable_definition(g.obj(0)).unwrap()));
    exec(
        &mut g,
        "act 0; pay 2; req; chk reason=0:SacrificeCost; chk offer_objs=1; pickc 1; settle_order; chk zone 1=G0; chk tok 0:Zombie Token=6",
    );

    // CR 608.2h, 701.9a: Chemister binds the discarded card and its mana value.
    let mut g = setup(
        &[
            MERCURIAL_CHEMISTER,
            record!("19a11c33-269a-45d3-86c7-827965053f26"),
        ],
        "0B Mercurial Chemister; 0B Erratic Cyclops; 0H Colossal Dreadmaw; 0H Murder; 0B Swamp*3; 0B Mountain; 1B Colossal Dreadmaw; 1B Grizzly Bears",
    );
    exec(&mut g, "act 0.1; t 8; pay 7; pickc 2; req");
    let view = g.observe_seat(1).view;
    let bound = view.stack[0].bound.as_ref().unwrap();
    let dreadmaw = g.handle_for(PlayerId(1), g.obj(2)).unwrap();
    assert!(
        matches!(bound.objects.as_slice(), [o] if o.announced == dreadmaw && o.current.as_ref() == Some(&dreadmaw))
    );
    assert_eq!(bound.amount, Some(6.into()));
    g.checked_recoverable();
    // CR 701.20a, 608.2h: Disaster Radius shows the revealed Dreadmaw's mana value.
    let mut radius = setup(
        &[DISASTER_RADIUS],
        "empty; 0H Disaster Radius; 0H Colossal Dreadmaw; 1B Grizzly Bears; 1B Colossal Dreadmaw; 0B Mountain*7",
    );
    exec(&mut radius, "cast 0; pay 4,5,6,7,8,9,10; pickc 1; req");
    let view = radius.observe_seat(1).view;
    assert_eq!(view.stack[0].bound.as_ref().unwrap().amount, Some(6.into()));
    exec(
        &mut g,
        "settle; play 3 t=9 pay=4..=6 check; chk zone 2=G0; chk zone 8=G1; chk zone 9=G1; chk pt 1=3/8",
    );

    run_cases(&[
        (
            "Endless Ranks makes half as many Zombies, rounded down",
            &[
                ENDLESS_RANKS,
                record!("c26887e1-27f4-4550-921b-53460e43c079"),
            ], // Undead Augur
            "1B Endless Ranks of the Dead; 1B Undead Augur*3; libs Forest*4",
            "next_turn; settle",
            "tok 1=1",
        ),
        (
            "Door counts its charge counters for friendly Bears",
            &[record!("9b6d3dcf-aa5a-4516-bd48-a0723e86bfd1")],
            "0H Door of Destinies; 0B Grizzly Bears; 0B Llanowar Elves; 0H Grizzly Bears; 0B Forest*6",
            "play 0 pay=4..=7 prio; choice; ctype Bear; settle; chk pt 1=2/2; play 3 pay=8,9 check",
            "ctr 0:charge=1; pt 1=3/3; pt 3=3/3; pt 2=1/1",
        ),
        (
            "Clamavus counts each friendly creature's own counters",
            &[
                record!("d772b16b-31db-48aa-8bb6-da32f45eebe4"),
                super::entry_x::WALKING_BALLISTA,
            ],
            "0B Clamavus; 0H Walking Ballista; 1H Walking Ballista; 0B Island*4; 1B Island*4",
            "play 1 x=2 pay=3..=6; to_main 1; play 2 x=2 pay=7..=10",
            "pt 0=3/3; ctr 1:+1=2; pt 1=4/4; ctr 2:+1=2; pt 2=2/2",
        ),
        (
            "Sunsteel recounts opponents after a concession",
            &[record!("46c77100-ab2e-43eb-b1cb-c22ed114213e")],
            "0B Blazing Sunsteel; 0B Grizzly Bears; 0B Island*4",
            "use 0 t=1 pay=2..=5; chk pt 1=5/2; concede 3; req",
            "pt 1=4/2",
        ),
        (
            "Gatekeeper Gargoyle counts only its controller's Gates",
            &[GARGOYLE, GUILDGATE],
            "0H Gatekeeper Gargoyle; 0B Azorius Guildgate*2; 1B Azorius Guildgate; 0B Island*6",
            "play 0 pay=4..=9 check",
            "ctr 0:+1=2",
        ),
        (
            // CR 105.1, 601.2h: three colours among four mana.
            "Crystalline Crawler counts the colours spent to cast it",
            &[record!("5ea3e672-ae14-49a4-badb-f713497dd126")],
            "0H Crystalline Crawler; 0B Island; 0B Mountain; 0B Forest*2",
            "play 0 pay=1..=4 check",
            "ctr 0:+1=3",
        ),
        (
            // CR 903.8: this cast from the command zone is the first.
            "The Swarmlord counts its own command-zone cast",
            &[record!("ead75ea4-025f-443a-824f-26fef9e424db")],
            "0C! The Swarmlord; 0B Island; 0B Mountain; 0B Forest*4",
            "play 0 pay=1..=6 check",
            "ctr 0:+1=2",
        ),
        (
            // CR 608.2h: X counts only your Islands as the return is performed.
            "Spectral Deluge compares toughness with its controller's Islands",
            &[SPECTRAL_DELUGE],
            "0H Spectral Deluge; 0B Island*2; 0B Swamp*4; 1B Island*3; 1B Grizzly Bears; 1B Vampire Nighthawk",
            "cast 0; pay 1..=6; settle",
            "zone 10=H1; zone 11=B",
        ),
        (
            "Grumgully cannot grant itself a counter",
            &[GRUMGULLY],
            "0H Grumgully, the Generous; 0B Mountain; 0B Forest*2",
            "play 0 pay=1..=3 check",
            "zone 0=B; ctr 0:+1=0",
        ),
        (
            "Human Soulbinders counts Grumgully and an opponent's bear without a bonus",
            &[GRUMGULLY, CUSTODI],
            "0B Grumgully, the Generous; 1B Grizzly Bears; 0H Custodi Soulbinders; 0B Plains*4",
            "play 2 pay=3..=6 check",
            "ctr 2:+1=2; pt 2=2/2",
        ),
        (
            "Grumgully keeps a non-Human Ballista alive at X zero",
            &[GRUMGULLY, super::entry_x::WALKING_BALLISTA],
            "0B Grumgully, the Generous; 0H Walking Ballista",
            "play 1 x=0 check",
            "zone 1=B; ctr 1:+1=1; pt 1=1/1",
        ),
        (
            "Oath adds to starting loyalty",
            &[OATH, super::planeswalker::JACE],
            "0B Oath of Gideon; 0H Jace Beleren; 0B Island*3",
            "play 1 pay=2..=4 check",
            "ctr 1:loyalty=4",
        ),
        (
            "Zegana uses greatest friendly power then draws for her own power",
            &[ZEGANA],
            "0H Prime Speaker Zegana; 0B Forest*3; 0B Island*3; 0B Grizzly Bears; 1B Colossal Dreadmaw; libs Island*6",
            "play 0 pay=1..=6 check",
            "ctr 0:+1=2; pt 0=3/3; hand 0=3",
        ),
        (
            "Infernal Contract rounds half of 7 up",
            &[INFERNAL_CONTRACT],
            "any; life 0=7; 0H Infernal Contract; 0B Swamp*3",
            "play 0 pay=1..=3 check",
            "life 0=3",
        ),
        (
            // CR 205.2a, 608.2h, 611.3a: card types among your graveyard cards, read by a static and a resolving spell.
            "Gnarlwood Dryad and Descend upon the Sinful count card types in your graveyard",
            &[
                record!("e823639f-1308-47f6-9b51-8fd9a682489a"),
                record!("9cbf95f4-3510-420b-9355-645450f4493d"),
            ],
            "any; 0B Gnarlwood Dryad; 0B Grizzly Bears; 0G Forest; 0G Sol Ring; 0G Lightning Bolt; 1G Glorious Anthem; 0H Murder; 0H Descend upon the Sinful; 0B Swamp*3; 0B Plains*6",
            "chk pt 0=1/1; play 6 t=1 pay=8..=10 check; chk pt 0=3/3; play 7 pay=11..=16 check",
            "zone 0=E; zone 7=G0; tok 0:Angel Token=1",
        ),
        (
            "Diregraf Colossus counts own graveyard Zombies",
            &[DIREGRAF, DEATH_BARON],
            "any; 0H Diregraf Colossus; 0B Swamp*3; 0G Death Baron; 0G Diregraf Colossus; 0G Grizzly Bears; 1G Death Baron",
            "play 0 pay=1..=3 check",
            "zone 0=B; ctr 0:+1=2; pt 0=4/4",
        ),
        (
            // CR 402.3: hand sizes are public.
            "Entry counters count the land cards in every graveyard, and the cards in all players' hands",
            &[
                record!("90629e9c-83c0-4eca-b4ed-d0494ded6704"), // Centaur Vinecrasher
                record!("ccb66cdc-909a-42c1-a10f-3886e9ed1936"), // Realm Seekers
            ],
            "any; 0H Centaur Vinecrasher; 0H Realm Seekers; 0B Forest*10; 0H Forest*2; 1H Forest*3; 3H Forest; 0G Forest; 0G Lightning Bolt; 1G Forest*2",
            "play 0 pay=2..=5 check; play 1 pay=6..=11 check",
            "ctr 0:+1=3; ctr 1:+1=6",
        ),
        (
            // CR 700.4: both players' creatures died; the next turn counts afresh.
            "Sautekh Immortal counts every creature that died this turn",
            &[
                record!("7388a797-d40d-4783-a281-d17bc159b856"),
                record!("e4bcd4ea-e7cd-4471-8f3b-18bb51d3d70c"), // Pyroclasm
            ],
            "any; 0H Sautekh Immortal*2; 0H Pyroclasm; 0B Grizzly Bears; 1B Grizzly Bears; 0B Mountain*2; 0B Swamp*6",
            "play 2 pay=5,6; play 0 pay=7..=9 check; chk ctr 0:+1=2; to_turn 1; pass 3; play 1 pay=10..=12 check",
            "ctr 1:+1=0; zone 1=B",
        ),
        (
            // CR 400.7d, 202.3: Murder is 3, and creature cards count nothing.
            "Entry counters add up the mana spent on the cast, none if there was no cast, or your instants' mana values",
            &[
                record!("ab9cba15-4393-4cc5-8324-dae98a9e7642"), // The Spike Cactus
                record!("36d641d4-d3f5-4394-81d7-3209955a1628"), // Inferno Project
                record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0"), // Reanimate
            ],
            "any; 0G The Spike Cactus; 0H The Spike Cactus; 0G Inferno Project; 0H Reanimate*2; 0B Swamp*2; 0B Forest*3; 0G Murder; 0G Lightning Bolt; 0G Grizzly Bears; 1G Murder",
            "play 3 t=2 pay=5 check; play 4 t=0 pay=6 check; chk zone 0=G0; play 1 pay=7..=9 check",
            "ctr 1:+1=3; ctr 2:+1=4",
        ),
    ]);
}

/// CR 107.1, 201.2b, 700.8a-c, 202.3, 105.2.
#[test]
fn parties_and_counts_of_different_values() {
    run_cases(&[
        (
            // The changeling and the Adventurer have all four types, and each
            // fills one role; the second Cleric fills none.
            "A creature fills one party role, whichever makes the most",
            &[
                record!(witness_only "3a3cb6fe-24ef-4c09-8ff8-f303fc472a8b"), // Malakir Blood-Priest
                record!(witness_only "ea3401a9-76db-4f38-b973-2b7754087b97"), // Veteran Adventurer
                record!("338f0ab6-f744-4e5a-a358-05e71b93758d"),              // Woodland Changeling
            ],
            "any; 0H Malakir Blood-Priest; 0B Malakir Blood-Priest; 0B Veteran Adventurer; 0B Woodland Changeling; 1B Woodland Changeling; 0B Swamp*2",
            "play 0 pay=5,6 check",
            "life 0=43; life 1=37",
        ),
        (
            "Prophet of the Scarab draws for the greater of two counts",
            &[
                record!(witness_only "eefe2d53-4856-465d-a900-77836ef9ae07"),
                DIREGRAF,
                DEATH_BARON,
            ],
            "0H Prophet of the Scarab; 0G Diregraf Colossus; 0G Death Baron; 0G Grizzly Bears; 1B Death Baron; 0B Island*5; libs Island*6",
            "play 0 pay=5..=9 check",
            "hand 0=2",
        ),
        (
            "All-Fates Scroll counts the names of its controller's lands",
            &[record!(witness_only "cef5361a-a189-4e05-a8b8-fc764aed73b9")],
            "0B All-Fates Scroll; 0B Forest*6; 0B Island; 1B Swamp; libs Island*6",
            "act 0; pay 1..=7; settle",
            "zone 0=G0; hand 0=2",
        ),
        (
            "Snooping Newsie counts a land's mana value of 0, and each value once",
            &[record!(witness_only "347a5faa-5656-4a36-af44-ab5a3ed267f4")],
            "0B Snooping Newsie; 1B Snooping Newsie; 0G Forest; 0G Lightning Bolt; 0G Grizzly Bears; 0G Murder; 0G Colossal Dreadmaw; 1G Lightning Bolt*2; 1G Grizzly Bears; 1G Murder; 1G Colossal Dreadmaw",
            "",
            "pt 0=3/3; pt 1=2/2",
        ),
        (
            "Halam Djinn is small while red is the most common color, ties included",
            &[record!(witness_only "fb85d8d1-6938-48bf-9a6d-d4616b05b4f6")],
            "0B Halam Djinn; 1B Grizzly Bears; 0H Llanowar Elves; 0B Forest",
            "chk pt 0=4/3; play 2 pay=3 check",
            "pt 0=6/5",
        ),
    ]);
}

/// CR 400.7d,j, 608.2h, 701.17. Resolve only the actual mill, keep
/// the search private, and read the cast that produced the entrant.
#[test]
fn measured_descriptions() {
    let reclaimer = record!("bb956492-e3ed-483a-9169-5b795a8e619e");
    run_cases(&[
        (
            "short mill deals the total of the two cards",
            &[record!("3494a575-f68e-4e78-9f6b-142cd8a0edea"), reclaimer],
            "any; 0H Combustible Gearhulk; 0B Mountain*6; 0L Grizzly Bears; 0L Astelli Reclaimer",
            "play 0 pay=1..=6 prio; choice; t p1; choice; opt n; settle",
            "gy 0=2; life 1=33",
        ),
        (
            "the searcher sees only affordable mana values",
            &[record!("1caa7fa2-a881-4a65-a87e-12a974520c83")],
            "any; 0H Grim Servant; 0B Swamp*4; 0L Sol Ring; 0L Grizzly Bears",
            "play 0 pay=1..=4 prio; choice; chk offer_objs=5; recover; pickc 5; settle",
            "zone 5=H0; zone 6=L0; life 0=37",
        ),
        (
            "an entry trigger with no target within its cast X leaves no choice",
            &[record!("b32649cb-bf5c-45fa-86f0-8bf4e8555f06")],
            "any; 0H Dune Drifter; 0B Plains*2; 0B Swamp; 0G Grizzly Bears; libs Island*4",
            "cast 0; x 1; pay 1,2,3; settle_stack; recover",
            "zone 0=B; zone 4=G0",
        ),
        (
            "the entry trigger uses mana spent on this permanent",
            &[reclaimer],
            "any; 0H Astelli Reclaimer; 0B Plains*5; 0G Sol Ring; 0G Grizzly Bears",
            "cast 0; add_cost -; pay 1..=5; choice; chk no_offer=7; t 6; recover; settle",
            "zone 6=B; zone 7=G0",
        ),
    ]);
}

/// CR 122.1: counters over a set of permanents, added up wherever a number
/// is read.
#[test]
fn counters_are_counted_over_many_permanents() {
    const BALLISTA: &str = super::entry_x::WALKING_BALLISTA;
    run_cases(&[
        (
            "Ferrafor adds up every kind on one player's creatures",
            &[
                record!("a46f9136-b904-403e-b263-e99c9a2fe2ec"),
                record!("04da8c46-9703-47f2-974b-c144464ec380"),
                BALLISTA,
            ],
            "any; 0H Ferrafor, Young Yew; 0H Walking Ballista*2; 0H Spontaneous Flight; 0B Plains*14; 0B Forest*4",
            "play 1 x=2 pay=4..=7 check; play 2 x=1 pay=8,9 check; play 3 t=1 pay=10..=12 check; cast 0; pay 13..=17,18,19; pass 4; t p0; settle_stack",
            "tok 0=4",
        ),
        (
            "Deepwood Denizen's price counts +1/+1 counters on your creatures alone",
            &[record!("4a6887e3-7a65-4f24-be71-183b00a0ad56"), BALLISTA],
            "any; 0B Deepwood Denizen; 0H Walking Ballista; 1H Walking Ballista; 0B Forest*8; 1B Forest*2; libs Forest*9",
            "play 1 x=2 pay=3..=6 check; act 0; req; chk cost=3+G; cancel",
            "ctr 1:+1=2",
        ),
        (
            "Gleam of Authority leaves out the enchanted creature's own counters",
            &[record!("68a91b87-1845-419b-aae7-ee1237554946"), BALLISTA],
            "any; 0H Gleam of Authority; 0H Walking Ballista*2; 0B Plains*8",
            "play 1 x=2 pay=3..=6 check; play 2 x=1 pay=7,8 check; play 0 t=1 pay=9,10 check",
            "pt 1=3/3; pt 2=1/1",
        ),
        (
            "Ascendant Acolyte enters with a counter for each one there",
            &[record!("8b9918c3-1135-4c63-991f-f0a38340a33b"), BALLISTA],
            "any; 0H Ascendant Acolyte; 0H Walking Ballista*2; 0B Forest*11; libs Forest*9",
            "play 1 x=2 pay=3..=6 check; play 2 x=1 pay=7,8 check; play 0 pay=9..=13 check; chk ctr 0:+1=3; to_turn 1; to_turn 0; settle_stack",
            "ctr 0:+1=6",
        ),
    ]);
}
