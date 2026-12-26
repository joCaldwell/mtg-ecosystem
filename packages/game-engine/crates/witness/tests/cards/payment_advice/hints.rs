//! Priority, X-cost, filter-land, ward and trigger mana-hint witnesses.

use super::{COUNTED_SIZES, GLORIOUS_ANTHEM, read};
use mtg_core::testkit::*;
use mtg_witness::{exec, record, setup};

/// CR 107.4e, 605.3a, 702.21a: a filter needs funding, and ward has its own
/// payment. An offer to pay is marked only when no way to accept it can be paid,
/// and a spell's own price beside another one only when it can't be paid.
#[test]
fn mana_hints_for_filter_lands_ward_and_x() {
    use mtg_core::ManaHint;
    let filter = &[
        record!(witness_only "61b85077-64aa-4bcc-890d-2d88da9543c0"),
        record!(witness_only "20faefbd-059c-4aae-81e3-31683bf9f7bf"),
    ][..];
    let ward = &[record!("b68cf4e6-205e-40b6-b28b-f4b7d8af7017")][..];
    let offers = &[
        ward[0],
        record!("0baabe39-72ae-47bd-a095-cbf7eb8a6361"),
        record!("8f5c52d2-0583-4c94-a043-15b2118877fa"),
        crate::where_x::ESPER_SENTINEL,
    ][..];
    let guard = "any; 0H Unsummon; 0B Island; 1B Tomakul Honor Guard";
    let ziggurat = format!("{guard}; 0B Island; 0B Ancient Ziggurat");
    let extort = "any; 0H Unsummon; 0B Syndic of Tithes; 0B Island*2";
    let alone = "any; 0H Jaddi Offshoot; 0B Wooded Bastion";
    let short = || Some(ManaHint::Insufficient);
    let highest = |x: i64| Some(ManaHint::HighestX { x: x.into() });
    let ballista = &[record!("4b515bb0-f275-4400-8032-3173b799ab40")][..];
    let drain = &[record!("861fa80d-99e0-4332-a2b8-5aa959fd41a4")][..];
    let golem = &[record!("29b925e9-1e98-471c-9b23-e0372ac86485")][..];
    let chord = &[record!("6789a170-f2c5-4fc0-8a45-2b2361e67410")][..];
    let daze = &[record!("70486bee-6ee7-41ea-b834-8caf4699302b")][..];
    let island = "any; 0H Daze; 0H Grizzly Bears; 0B Forest*2; 0B Island";
    let own_price = ManaHint::ShortCasts {
        candidates: vec![],
        none_short: true,
    };
    for (cards, board, steps, hint) in [
        (daze, island, "cast 1; pay 2,3; cast 0", Some(own_price)),
        (filter, alone, "cast 0", short()),
        (
            ballista,
            "0H Walking Ballista; 0B Forest*5",
            "cast 0",
            highest(2),
        ),
        (
            drain,
            "0H Consume Spirit; 0B Swamp*3; 0B Forest",
            "chk can_cast 0=Cast Consume Spirit=-; cast 0",
            highest(2),
        ),
        // CR 702.51a: the Elves tap for mana or for convoke.
        (
            chord,
            "0H Chord of Calling; 0B Forest*5; 0B Llanowar Elves; 0B Grizzly Bears",
            "cast 0",
            highest(4),
        ),
        // CR 107.4h: no source of theirs is snow.
        (
            golem,
            "any; 0H Icehide Golem; 0B Island*2",
            "cast 0",
            short(),
        ),
        (ward, guard, "cast 0; t 2; pay 1; choice; opt y", short()),
        // CR 118.12: the offer says so already, whoever's turn it is.
        (offers, &ziggurat, "cast 0; t 2; pay 1; choice", short()),
        (offers, extort, "cast 0; t 1; pay 2; choice", short()),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, steps);
        let d = read(&mut g, 0).decision.unwrap();
        assert_eq!(d.mana_hint, hint, "{board}");
        assert_recoverable((&g).into());
    }
}

/// CR 106.6, 116.2: priority marks just the casts, activations and
/// special actions, and a cast's cost choice just the alternative, whose
/// payment can't then be made. Haven's coloured mana is only for the Dragon.
#[test]
fn mana_hints_match_the_payment_that_follows() {
    use mtg_core::ManaHint;
    let cards = [
        record!(witness_only "acc9c16a-5e72-43bd-87e1-56a16aa892f5"),
        record!(witness_only "526cd570-046e-402a-986c-f6ece68eec47"),
        record!("bb04f927-0348-4a14-9e74-381f18083f6a"),
        record!("4122720b-cad9-4ebb-b458-be71411c21e3"),
        record!("7a5dae5f-29ab-4996-b236-c754de8769bc"),
        record!("ab9f03b4-eb67-4709-904d-abf4d491f0ee"),
        record!("0baabe39-72ae-47bd-a095-cbf7eb8a6361"),
        record!("d75b9c82-1b49-4c3e-a1b5-aeef57d6644b"),
        record!("24d0f5e7-0d9e-4b76-900e-a7274e80312d"),
        record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3"),
        record!(witness_only "dc36f81e-d1b0-44a4-bf82-4cd276bc0812"),
        record!(witness_only "dba4fd31-8931-42dd-bd86-45479c2abf74"),
        record!("6807167a-e290-4259-940e-3cbbfa75d0a1"),
        record!("2837be10-23ad-49d2-943e-b1e00edbbbd9"),
        record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f"),
        record!(witness_only "7eadffcb-1e15-44c1-b1db-78c71b8ec1ce"),
        record!(witness_only "3adb7681-977f-4a32-9ec8-51481b958268"),
        record!(witness_only "c23e5b80-08d2-4e24-9908-fe2aa4f30f6f"),
        crate::ring::ESCAPE,
        record!("91179937-6f55-4d1b-8f06-2efe1c8fea7a"),
        record!("29062094-594d-4557-9496-11a15d7e3bb0"),
        record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4"),
        record!("68ca91ba-31fb-47e0-9b32-e4f3504cbbca"),
        record!("579cbd92-797f-4cdf-91ed-fca7a523eae5"),
        record!("1b3d7fce-e9fe-4176-9d9a-472415826cdd"),
        record!("69d4ecac-4735-4667-bfc1-c8800b436d08"),
        record!("f1266a1b-bae6-4ded-b4d5-7586a5b6c5d0"),
        record!("1861e642-21d5-4232-89f3-b5557f2946c1"),
        record!("5f2628e3-e29a-4d77-bc27-6e1ce240d192"),
        record!("ee6099b0-fb1f-42f1-b862-7708c6e36d05"),
        record!("eaabd151-2160-4bff-82c0-3fa88659be98"),
        record!("68954295-54e3-4303-a6bc-fc4547a4e3a3"),
        record!("faa0055b-c1d2-4ce7-875f-41b4be8030bd"),
        record!("4eafe717-4ba4-4901-8c67-11757230eb54"),
        record!("4ea488b2-5ba0-4565-b928-570c8e03b926"),
        record!("043f869d-b11c-4c0d-9591-2bf0df7bde55"),
        record!("7e64b1dc-a238-4bff-98ff-2bea44340568"),
        record!("4245ee98-2d4c-49d1-8d07-80760cae2bf9"),
        record!("8d02b297-97c4-4379-9862-0a462400f66f"),
        record!("de6fd93e-16d8-4855-a655-1cc0755c5d15"),
        record!("de75e5dd-8a52-406c-b55c-96d686885500"),
        GLORIOUS_ANTHEM,
        record!("2fda4fe7-8b0c-489c-a000-6d358e614e34"),
        record!("dc974eb4-72b9-4213-887b-8ee684b93420"),
        record!("db623754-e078-4030-ba07-818803c348a8"),
        COUNTED_SIZES[0],
        COUNTED_SIZES[1],
        COUNTED_SIZES[2],
        COUNTED_SIZES[3],
        COUNTED_SIZES[5],
        record!("0230de18-8d15-4cfa-9d42-7ccddd9f9570"),
        record!("9d95d173-5c7f-4e0c-bcdc-9b90fcd7339b"),
        record!(witness_only "3b7d4206-0d88-407b-ace5-d5d28881bf95"),
        record!("15679808-baba-4a11-b111-f313ce24197f"),
        record!(witness_only "5502741a-e3b9-454e-8121-4360a6db6750"),
    ];
    let stolen = "step=Untap; 1L Grizzly Bears; 0B Stolen Strategy; libs Island*6; 0B Mountain";
    let haven = "0B Haven of the Spirit Dragon; 0B Mountain";
    let suns = format!("0H Sweltering Suns; {haven}; 0B Forest*2");
    let turned = format!("0H Ainok Survivalist; 0B Mountain*3; {haven}; 0B Forest");
    let down = "cast_down 0; pay 1..=3; settle_stack";
    let ranks = "0H Endless Ranks of the Dead; 0B Sol Ring";
    let own_ban = format!("{ranks}; 0B Clarion Conqueror");
    let their_ban = format!("{ranks}; 1B Clarion Conqueror; 0B Grizzly Bears");
    let verdict = |land: &str| format!("0H Supreme Verdict; 0B Gilded Lotus; 0B {land}");
    let sphere = |spell: &str| format!("0H {spell}; 0B Glistening Sphere; 0B Glistener Elf*3");
    let corrupted = "atk 2->1,3->1,4->1; to PostcombatMain; chk poison 1=3";
    for (board, steps, take, short) in [
        (&*suns, "", "cast 0", true),
        ("0B Glassworks; 0B Mountain*5", "", "unlock_right 0", false),
        (&turned, down, "face_up 0", false),
        (
            "0H Cyclonic Rift; 0B Island*2; 1B Sol Ring",
            "cast 0",
            "add_cost overload",
            true,
        ),
        (
            "0H Cyclonic Rift; 0B Island*7; 1B Sol Ring",
            "cast 0",
            "add_cost overload",
            false,
        ),
        ("0B Time Bomb", "", "act 0", true),
        // CR 601.2h, 602.2b: each Signet waits for the other's {1}.
        ("0H Think Twice; 0B Izzet Signet*2", "", "cast 0", true),
        (
            "0H Grizzly Bears; 0B Flooded Grove; 0B Twilight Mire",
            "",
            "cast 0",
            true,
        ),
        (
            "0H Mulldrifter; 0B Island*3",
            "",
            "cast 0; add_cost evoke",
            false,
        ),
        // CR 702.140a: mutate isn't offered without a creature to target.
        ("0H Dreamtail Heron; 0B Island*4", "", "cast 0", true),
        ("0G Think Twice; 0B Island*2", "", "cast 0", true),
        (
            "0H Safehold Elite; 0B Mountain*2",
            "",
            "cast 0; hyb W",
            true,
        ),
        // CR 702.180a: what the tapped creature takes off is generic.
        (
            "0G Channeled Dragonfire; 0B Grizzly Bears; 0B Mountain; 0B Forest*4",
            "",
            "cast 0; pick -; t p1",
            true,
        ),
        // CR 702.119a: emerge takes off the mana value of a creature.
        (
            "0H Elder Deep-Fiend; 0B Thunderbreak Regent; 0B Island*3",
            "",
            "cast 0; add_cost emerge; pickc 1",
            false,
        ),
        // CR 609.4b: any color pays for an opponent's exiled card.
        (stolen, "to Main", "cast 0", true),
        (
            "0H Coiling Oracle; 0B Rupture Spire; 0B Rakdos Signet; 0B Reliquary Tower",
            "",
            "cast 0",
            true,
        ),
        // CR 119.4: mana abilities gain the life flashback pays.
        (
            "life 0=2; 0G Deep Analysis; 0B Island; 0B Pristine Talisman*2",
            "",
            "cast 0; t p0",
            false,
        ),
        // CR 611.3a: a size that counts hides no shortage, and power that may
        // still grow no way to pay.
        (
            "0H Grizzly Bears; 0B Selvala, Heart of the Wilds; 0B Maraxus of Keld; 0B Island",
            "",
            "cast 0",
            true,
        ),
        // CR 605.3b, 611.3a: the Tower can sacrifice what bans the Ring.
        (
            &format!("{own_ban}; 0B Phyrexian Tower"),
            "",
            "cast 0; mana 3.1; pickc 2; mana 1; pay -; settle_stack; chk zone 0=B",
            false,
        ),
        // CR 118.3: the Altar takes each creature once.
        (
            "0H Sweltering Suns; 0B Phyrexian Altar; 0B Grizzly Bears; 0B Mountain",
            "",
            "cast 0",
            true,
        ),
        // CR 106.6: what only artifacts take may pay for the Castle's mana, which
        // only creatures take.
        (
            "0H Endless Ranks of the Dead; 0B Battery Bearer; 0B Castle Garenbrig; 0B Swamp*2",
            "",
            "cast 0",
            true,
        ),
        (
            &format!("{their_ban}; 0B Phyrexian Tower"),
            "",
            "cast 0",
            true,
        ),
        // CR 113.6b, 702.10b: Anger gives haste once the Tower has sacrificed it.
        (
            "0H Grizzly Bears; 0H Llanowar Elves; 0B Forest; 0B Anger; 0B Mountain; 0B Phyrexian Tower",
            "cast 1; pay 2; settle_stack",
            "cast 0; mana 5.1; pickc 3; mana 1; pay -; settle_stack; chk zone 0=B",
            false,
        ),
        // CR 601.2f, 605.3a: a creature the Tower takes first lowers the cost
        // that counts creature cards in the graveyard, by that one.
        (
            "0H Ghoultree; 0B Grizzly Bears; 0B Phyrexian Tower; 0B Forest*5",
            "",
            "mana 2; pick 1; pickc 1; cast 0; pay 3..=7; settle_stack; chk zone 0=B",
            false,
        ),
        // CR 602.5, 605.1a: "Activate only as an instant" gives its mana before
        // the cast.
        (
            "0G Think Twice; 0B Lion's Eye Diamond",
            "",
            "mana 1; col U; cast 0",
            false,
        ),
        // CR 611.3a, 700.5, 702.176a: a permanent that only stops being a
        // creature hides no shortage, but may make mana while it is one.
        (
            "0H Grizzly Bears; 0B Forest; 0B Heliod, God of the Sun; 0B Cryptolith Rite; 0B Glorious Anthem*2",
            "",
            "cast 0",
            false,
        ),
        // CR 400.7, 602.5: Mirrex makes a color only the turn it enters, and the
        // Sphere three mana only beside an opponent with three poison counters.
        (
            "0H Coiling Oracle; 0B Mirrex; 0B Glistening Sphere; 0B Mountain",
            "",
            "cast 0",
            true,
        ),
        (
            "0H Coiling Oracle; 0H Mirrex; 0B Glistening Sphere; 0B Mountain",
            "land 1",
            "cast 0",
            false,
        ),
        // CR 107.4a-b: three of one color pays {1}{W}{W}, never {W}{B}{G}.
        (&sphere("Glorious Anthem"), corrupted, "cast 0", false),
        (&sphere("Abzan Ascendancy"), corrupted, "cast 0", true),
        // CR 107.4a: the triple must cover either both white symbols or blue.
        (&verdict("Plains"), "", "cast 0", true),
        (&verdict("Island"), "", "cast 0", false),
        (
            &format!("{}; 0B Plains", sphere("Supreme Verdict")),
            corrupted,
            "cast 0",
            true,
        ),
        // CR 118.9, 608.2g: the resolving trigger's {1}{U}, not {3}{U}{U}.
        (
            "step=Upkeep; 0L Devastation Tide; 0B Island",
            "to_choice; flag accept; to_choice",
            "cast 0",
            true,
        ),
    ] {
        let mut g = setup(&cards, &format!("any; {board}"));
        exec(&mut g, steps);
        let d = read(&mut g, 0).decision.unwrap();
        let card = g.handle_for(d.player, g.obj(0)).unwrap();
        let mut offers = (0u32..).zip(&d.candidates).filter(|(_, c)| match c {
            Candidate::CastOption { .. } => true,
            Candidate::Action {
                action:
                    Action::Cast { card: o }
                    | Action::CastBackFace { card: o }
                    | Action::TurnFaceUp { object: o, .. }
                    | Action::UnlockDoor {
                        permanent: o,
                        half: SplitHalf::Right,
                    },
            } => *o == card,
            Candidate::Action {
                action: Action::ActivateAbility { object, .. },
            } => *object == card && take.starts_with("act"),
            _ => false,
        });
        let marked = offers.all(|(i, _)| {
            matches!(&d.mana_hint, Some(ManaHint::ShortCasts { candidates, .. })
                if candidates.contains(&i))
        });
        assert_eq!(marked, short, "{board}");
        exec(&mut g, take);
        let hint = read(&mut g, 0).decision.unwrap().mana_hint;
        let insufficient = short.then_some(ManaHint::Insufficient);
        assert_eq!(hint, insufficient, "{board}");
        assert_recoverable((&g).into());
    }
}

/// CR 119.7, 605.3a: a mana ability can end what forbids paying life.
#[test]
fn life_a_mana_ability_opens_is_not_marked_short() {
    use mtg_core::ManaHint;
    let mut g = setup(
        &[
            record!("64cf5d59-7bcd-4b0b-a160-c8468d4c0f60"),
            record!("bcd2f70c-36c2-44b2-9d4b-1000e9bb62b6"),
            record!("1861e642-21d5-4232-89f3-b5557f2946c1"),
        ],
        "any; 0H Vault Skirge; 0B Platinum Emperion; 0B Phyrexian Tower; libs Island*6",
    );
    exec(&mut g, "cast 0");
    let hint = read(&mut g, 0).decision.unwrap().mana_hint;
    let (short, announce) = (vec![], None);
    assert!(hint.is_none_or(|hint| hint == ManaHint::CostOutcomes { short, announce }));
    exec(
        &mut g,
        "hyb life; mana 2.1; pickc 1; pay -; settle; chk zone 0=B; chk life 0=38",
    );
}

/// CR 605.1b, 602.5b, 122.1: a mana trigger, a use each turn and counters left
/// bound the mana: the first card is out of reach, the second takes all of it.
/// CR 611.2b: no payment here ends what either Rubinia stole.
#[test]
fn mana_hints_count_triggers_and_sources_that_stay() {
    use mtg_core::ManaHint;
    let cards = [
        record!("706ae742-1807-44b7-a4fa-f2e26f61519a"),
        record!("72e8d67a-41e6-4074-bcbd-b54ead995237"),
        record!(witness_only "7c699180-d18e-4599-acd1-27b951d82136"),
        record!("bb04f927-0348-4a14-9e74-381f18083f6a"),
        record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f"),
        record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0"),
        record!(witness_only "526cd570-046e-402a-986c-f6ece68eec47"),
        record!("bd3eeaba-964b-49ea-bb11-5875a78b8a4c"),
        record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
        record!("33de01e9-ce5a-42d4-afcb-343cd54a6d80"),
    ];
    for (board, stages) in [
        (
            "0H Coiling Oracle; 0H Grizzly Bears; 0B Forest*2; 0B Caves of Koilos; 0B Rubinia Soulsinger; 1B Grizzly Bears",
            &[("use 5 t=6", [true, false])][..],
        ),
        (
            "0H Coiling Oracle; 0H Grizzly Bears; 0B Forest*2; 0B Llanowar Elves; 0B Rubinia Soulsinger; \
             1B Rubinia Soulsinger; 1B Grizzly Bears; libs Forest*6",
            &[
                ("to_main 1; use 6 t=4; to_main 0", [true, false]),
                ("use 5 t=7", [true, false]),
            ][..],
        ),
        (
            "0H Coiling Oracle; 0H Grizzly Bears; 0H Wild Growth; 0B Forest*2",
            &[("cast 2; t 3; pay 4; settle_stack", [true, false])],
        ),
        (
            "0H Sweltering Suns; 0H Grizzly Bears; 0H Mana Bloom; 0B Forest*4",
            &[
                ("cast 2; x 2; pay 3..=5; settle_stack", [true, false]),
                ("mana 2; col R; to PostcombatMain", [true, true]),
            ],
        ),
        (
            "0H Thunderbreak Regent; 0H Sweltering Suns; 0H Pentad Prism; 0B Forest*2; 0B Island",
            &[("cast 2; pay 3,5; settle_stack", [true, false])],
        ),
    ] {
        let mut g = setup(&cards, &format!("any; {board}"));
        for (steps, short) in stages {
            exec(&mut g, steps);
            let d = read(&mut g, 0).decision.unwrap();
            let marked = [0, 1].map(|card| {
                let hand = g.handle_for(d.player, g.obj(card)).unwrap();
                let offer = d.candidates.iter().position(|c| {
                    matches!(c, Candidate::Action { action: Action::Cast { card } } if *card == hand)
                });
                let offer = offer.expect("a cast offer") as u32;
                matches!(&d.mana_hint, Some(ManaHint::ShortCasts { candidates, .. })
                    if candidates.contains(&offer))
            });
            assert_eq!(marked, *short, "{board}: {steps}");
        }
        exec(&mut g, "cast 0");
        let hint = read(&mut g, 0).decision.unwrap().mana_hint;
        assert_eq!(hint, Some(ManaHint::Insufficient), "{board}");
        assert_recoverable((&g).into());
    }
}

/// CR 400.7d, 601.2h: the colors of a hybrid symbol are asked only while a text
/// may read what the spell being cast was paid with.
#[test]
fn colors_are_asked_only_of_a_spell_whose_mana_is_read() {
    use mtg_core::ManaHint;
    let cards = [
        record!("68ca91ba-31fb-47e0-9b32-e4f3504cbbca"), // Safehold Elite
        record!("74fedfc4-3eb7-4845-9d3e-9d5243a0062a"), // Court Hussar
        record!("08aaafc7-5fc0-4c28-a361-2a22536ec080"), // Void Mirror
        record!("52867cdd-8bf2-4cae-bb8d-0f16a18a455b"), // Vibrance
    ];
    for (board, asks) in [
        // Court Hussar reads only its own cast.
        ("0H Safehold Elite; 0B Court Hussar", false),
        // Void Mirror reads the cast of every spell.
        ("0H Safehold Elite; 0B Void Mirror", true),
        // Vibrance reads its own.
        ("0H Vibrance", true),
    ] {
        let mut g = setup(&cards, &format!("any; {board}; 0B Forest*3; 0B Plains"));
        exec(&mut g, "cast 0");
        let hint = read(&mut g, 0).decision.unwrap().mana_hint;
        let announced = matches!(
            hint,
            Some(ManaHint::CostOutcomes {
                announce: Some(_),
                ..
            })
        );
        assert_eq!(announced, !asks, "{board}");
    }
}
