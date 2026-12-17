//! Library search, shuffle, scry, surveil, private prefix selection, and entry attachment.
//! CR 101.4, 101.4a, 303.4f, 401.2, 401.4, 608.2c-d/h/n, 614.1c, 614.12, 701.20b/e, 701.22-25, 704.5b, 800.4a, 903.9b.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, run_cases, setup};
use serde_json::{Value, json};

mod grouped_search;
mod hand_choices;
mod prefix_choices;
mod revealed_prefix;

const UGINS_INSIGHT: &str = record!("ad7b9db0-e061-4360-9b81-0408d18d971d");
const CAVALIER: &str = record!("08e2fead-53e9-445b-8fd1-c108bb09d81c");
const ELIXIR: &str = record!("204b71fc-4d5f-40dd-903d-56c733171d84");
const WAND: &str = record!("dbf7d799-98c9-4dc6-a58c-258bd9c19425");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");
const DISPERSE: &str = record!("9d8fe3f8-5027-4f9e-999e-e277caa96478");
const RAMPANT_GROWTH: &str = record!("8539f295-5d58-4436-a73a-b9277c4c7795");
const DEMONIC_TUTOR: &str = record!("82004860-e589-4e38-8d61-8c0210e4ea39");
const FLOODED_STRAND: &str = record!("f3c7af78-a77d-4134-82a2-a5ce84285a84");
const PATH_TO_EXILE: &str = record!("d683d985-9888-4d21-8b5f-69e69ce4a03b");
const OPT: &str = record!("713332c1-5bd8-400f-bfff-c1ca0697a043");
const PREORDAIN: &str = record!("ac641490-ca14-48d7-8cc4-b69ce984befa");
const CONSIDER: &str = record!("4c9bcba6-87b5-4fb3-97ee-6fe5b739337d");
const CULTIVATE: &str = record!("8b755881-a72d-4e21-a369-d2924eb4585a");
const BEACON_OF_DESTRUCTION: &str = record!("15feb59b-bbbe-462a-8d38-d20735bbc2f3");
const IMPULSE: &str = record!("f6bd2902-7f8b-419e-bbc7-bcab0c1b7e01");
const FARSEEK: &str = record!("495e52e6-4c2b-4574-9474-eadbdcc8b4ac");
const FERTILID: &str = record!("21f1c6d7-8289-44b2-b88f-c09e202be200");
const VETERAN_EXPLORER: &str = record!("fa9677d2-1535-4c57-baa8-c0408e15da47");
const HALLOWED_FOUNTAIN: &str = record!("f1750962-a87c-49f6-b731-02ae971ac6ea");
const ZUR_THE_ENCHANTER: &str = record!("d7950018-d744-48a8-81aa-0d8384703f48");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const STOCK_UP: &str = record!("2251e34e-4ce8-4452-9dc6-d8cce8583996");
const LEY_WEAVER: &str = record!("24f1f0e9-8c9b-4f32-95ec-7af883bbeef4");
const LORE_WEAVER: &str = record!("040f6f11-7fbe-4635-b935-442e41f1e704");
const ICH_TEKIK: &str = record!("fcbada94-54fe-4330-8303-c46162420228");
const RIVETEERS_OVERLOOK: &str = record!("5548ff43-e5f6-4a63-8562-a2b1de06d6f5");
const SNAREMASTER_SPRITE: &str = record!("b0632f1b-14e5-4534-b2c5-af9d557fdcc0");

fn identity(name: &str) -> String {
    oracle_id(FixtureCatalog::Witness.get(), name).to_owned()
}
fn library(g: &Game, seat: u8) -> Vec<CardId> {
    g.state.rules.libraries[&PlayerId(seat)].clone()
}
fn objects(g: &Game, ids: &[u32]) -> Vec<ObjectId> {
    ids.iter().map(|id| g.obj(*id)).collect()
}
fn reject_forged_search_found(g: &Game, ids: &[u32]) {
    let found = json!(objects(g, ids));
    reject_forged(
        g,
        |state: &mut Value| {
            let search = &mut state["frame"]["task"]["stage"]["search"];
            assert_eq!(search["phase"]["phase"], "pick");
            search["phase"]["found"] = found;
        },
        "snapshot search continuation invariant",
    );
}
fn inspect_private_prefix(
    g: &mut Game,
    size: usize,
    eligible: usize,
    min: u32,
    max: u32,
) -> Vec<Observation> {
    g.next_choice();
    check(
        g,
        &format!(
            "reason=0:ChooseInspected; offer_count={eligible}; offer_slot 0={min}..{max}; private 0={size}"
        ),
    );
    assert_recoverable((&*g).into());
    (1..4)
        .map(|seat| {
            let o = g.observe_seat(seat);
            assert!(o.view.revealed_library_cards.is_empty());
            o
        })
        .collect()
}

#[test]
fn library_search_scry_surveil_and_shuffle_scenarios() {
    run_cases(&[
        (
            "a search finds only cards with mana value at most the announced X",
            &[
                record!("152b91c9-cc07-4ca8-944f-9bc2242a2283"),
                record!("64cf5d59-7bcd-4b0b-a160-c8468d4c0f60"),
            ],
            "profile=r4-library-witness; unstarted; empty; 0H Whir of Invention; 0B Island*4; 0L Sol Ring; 0L Vault Skirge; 1L Forest",
            "cast 0; x 1; pay 1..=4; choice; chk offer_objs=5; pickc 5; settle",
            "zone 5=B; zone 6=L0",
        ),
        // CR 400.7e, 603.6c, 701.24c: shuffle the successor into its
        // owner's library before the trigger's controller scries.
        (
            "death shuffles a stolen creature before its controller scries",
            &[CAVALIER, MURDER],
            "any; 1>0B Cavalier of Gales; 0H Murder; 0B Swamp*3; libs Island*4",
            "play 1 t=0 pay=2..=4 prio; choice; chk shuffles 1=1; chk zone 0=L1; chk reason=0:LibraryPartitionBottom; chk private 0=2; recover; pickc -; choice; order 0,1; settle",
            "lib 1=5; shuffles 0=0; stack=0",
        ),
        (
            "a missing successor still shuffles and scries",
            &[CAVALIER, MURDER, CREMATE],
            "any; 0B Cavalier of Gales; 0H Murder; 0H Cremate; 0B Swamp*4; libs Island*4",
            "play 1 t=0 pay=3..=5 prio; pass 4; req; chk zone 0=G0; cast 2; t 0; pay 6; choice; chk shuffles 0=1; chk private 0=2; pickc -; choice; order 0,1; settle",
            "zone 0=E; lib 0=3; stack=0",
        ),
        (
            "a stolen artifact and the controller's graveyard shuffle into two libraries",
            &[ELIXIR],
            "1>0B Elixir of Immortality; 0B Island*2; 0G Swamp*2; 1G Forest; libs Island*4",
            "use 0 pay=1,2",
            "life 0=45; zone 0=L1; zone 3=L0; zone 4=L0; zone 5=G1; shuffles 0=1; shuffles 1=1",
        ),
        (
            "absent source and empty graveyard name one library",
            &[ELIXIR, DISPERSE],
            "any; 0B Elixir of Immortality; 0B Island*2; 1H Disperse; 1B Island*2; libs Island*4",
            "use 0 pay=1,2 prio; pass; play 3 t=0 pay=4,5",
            "life 0=45; zone 0=H0; shuffles 0=1; shuffles 1=0",
        ),
        (
            "choosing no graveyard targets still shuffles the controller's library",
            &[WAND],
            "1>0B Wand of Vertebrae; 0B Island*2; 0G Swamp; libs Island*4",
            "act 0.1; t -; pay 1,2; settle",
            "zone 0=E; zone 3=G0; shuffles 0=1; shuffles 1=0",
        ),
        (
            "each player may search: yes or no in APNAP order, then the yes-sayers search; a departed searcher finds nothing",
            &[VETERAN_EXPLORER, MURDER],
            "any; unstarted; empty; 0B Veteran Explorer; 0H Murder; 0B Swamp*3; 0L Forest; 0L Plains; 0L Grizzly Bears; 1L Grizzly Bears; 2L Island; 3L Mountain",
            "play 1 t=0 pay=2..=4 prio; choice; chk reason=0:OptionalEffect; flag y; choice; chk reason=1:OptionalEffect; flag y; choice; chk reason=2:OptionalEffect; flag y; choice; chk reason=3:OptionalEffect; flag n; choice; chk reason=0:SearchLibrary; chk private 0=3; pickc 5,6; choice; chk reason=1:SearchLibrary; chk private 1=1; pickc -; choice; chk reason=2:SearchLibrary; concede 2; recover; settle",
            "zone 5=B; ctrl 5=0; zone 6=B; zone 7=L0; zone 8=L1; zone 10=L3; live 2=n; shuffles 0=1; shuffles 1=1; shuffles 3=0",
        ),
        (
            "a target player searches their own library and controls the land",
            &[FERTILID],
            "profile=r4-library-witness; unstarted; empty; 0H Fertilid; 0B Forest*5; 1L Plains; 1L Grizzly Bears",
            "play 0 pay=1,2,3; use 0 t=p1 pay=4,5 prio; pass; choice; chk reason=1:SearchLibrary; chk private 1=2; pickc 6; settle",
            "zone 6=B; ctrl 6=1; tap 6=y; ctr 0:+1=1; shuffles 0=0; shuffles 1=1",
        ),
        (
            "flooded strand untapped island for 1 life",
            &[FLOODED_STRAND],
            "profile=r4-library-witness; unstarted; empty; 0B Flooded Strand; 0L Swamp; 0L Island; 0L Mountain; 1L Forest",
            "act 0; choice; chk reason=0:SearchLibrary; chk offer_count=1; pickc 2; settle",
            "zone 0=G0; zone 2=B; tap 2=n; life 0=39; shuffles 0=1",
        ),
        (
            "path to exile decline search",
            &[PATH_TO_EXILE],
            "profile=r4-library-witness; unstarted; empty; 0H Path to Exile; 0B Plains; 1B Grizzly Bears; 0L Forest; 1L Grizzly Bears; 1L Swamp",
            "cast 0; t 2; pay 1; choice; chk reason=1:OptionalEffect; recover; opt n; settle",
            "zone 2=E; zone 5=L1; shuffles 1=0; shuffles 0=0",
        ),
        (
            "path to exile concede during optional",
            &[PATH_TO_EXILE],
            "profile=r4-library-witness; empty; 0H Path to Exile; 0B Plains; 1B Grizzly Bears; 1L Swamp; 2L Forest",
            "cast 0; t 2; pay 1; choice; chk reason=1:OptionalEffect; concede 1; settle",
            "live 1=n; shuffles 1=0",
        ),
        (
            "path to exile concede during search",
            &[PATH_TO_EXILE],
            "profile=r4-library-witness; empty; 0H Path to Exile; 0B Plains; 1B Grizzly Bears; 1L Swamp; 2L Forest",
            "cast 0; t 2; pay 1; choice; opt y; choice; chk reason=1:SearchLibrary; concede 1; settle",
            "live 1=n; shuffles 1=0",
        ),
        (
            "opt scry bottom then draw",
            &[OPT],
            "profile=r4-library-witness; unstarted; empty; 0H Opt; 0B Island; 0L Grizzly Bears; 0L Island; 0L Swamp; 1L Forest",
            "cast 0; pay 1; choice; chk reason=0:LibraryPartitionBottom; chk offer_count=1; chk private 0=1; pickc 2; settle",
            "zone 3=H0; lib_order 0=4,2",
        ),
        (
            "opt scry keep top then draw",
            &[OPT],
            "profile=r4-library-witness; unstarted; empty; 0H Opt; 0B Island; 0L Grizzly Bears; 0L Island; 0L Swamp; 1L Forest",
            "cast 0; pay 1; choice; chk reason=0:LibraryPartitionBottom; chk offer_count=1; chk private 0=1; pickc -; settle",
            "zone 2=H0; lib_order 0=3,4",
        ),
        (
            "preordain scry 2 keep both and order top",
            &[PREORDAIN],
            "profile=r4-library-witness; empty; 0H Preordain; 0B Island; 0L Grizzly Bears; 0L Lightning Bolt; 0L Swamp; 1L Forest",
            "cast 0; pay 1; choice; chk reason=0:LibraryPartitionBottom; chk offer_count=2; pickc -; choice; chk reason=0:OrderLibraryTop; chk private 0=2; recover; orderc 3,2; settle",
            "zone 3=H0; lib_order 0=2,4",
        ),
        (
            "preordain scry 2 bottom both and order bottom",
            &[PREORDAIN],
            "profile=r4-library-witness; empty; 0H Preordain; 0B Island; 0L Grizzly Bears; 0L Lightning Bolt; 0L Swamp; 1L Forest",
            "cast 0; pay 1; choice; chk reason=0:LibraryPartitionBottom; pickc 3,2; choice; chk reason=0:OrderLibraryBottom; chk private 0=2; recover; orderc 2,3; settle",
            "zone 4=H0; lib_order 0=2,3",
        ),
        (
            "preordain scry 2 split skips order",
            &[PREORDAIN],
            "profile=r4-library-witness; empty; 0H Preordain; 0B Island; 0L Grizzly Bears; 0L Lightning Bolt; 0L Swamp; 1L Forest",
            "cast 0; pay 1; choice; chk reason=0:LibraryPartitionBottom; pickc 2; settle",
            "zone 3=H0; lib_order 0=4,2",
        ),
        (
            // CR 608.2h, 701.22a: X is measured as the scry is performed.
            "Ugin's Insight scries the greatest mana value it controls",
            &[UGINS_INSIGHT],
            "profile=r4-library-witness; empty; 0H Ugin's Insight; 0B Island*5; 0B Grizzly Bears; 0L Lightning Bolt; 0L Swamp; 0L Forest; 0L Mountain; 0L Plains; 1L Forest",
            "cast 0; pay 1..=5; choice; chk reason=0:LibraryPartitionBottom; chk offer_count=2; pickc 7; settle",
            "zone 8=H0; zone 9=H0; zone 10=H0; lib_order 0=11,7",
        ),
        (
            "consider surveil to graveyard then draw",
            &[CONSIDER],
            "profile=r4-library-witness; unstarted; empty; 0H Consider; 0B Island; 0L Grizzly Bears; 0L Swamp; 1L Forest",
            "cast 0; pay 1; choice; chk reason=0:LibraryPartitionGraveyard; pickc 2; settle",
            "zone 2=G0; zone 3=H0",
        ),
        (
            "consider surveil keep on top then draw",
            &[CONSIDER],
            "profile=r4-library-witness; unstarted; empty; 0H Consider; 0B Island; 0L Grizzly Bears; 0L Swamp; 1L Forest",
            "cast 0; pay 1; choice; chk reason=0:LibraryPartitionGraveyard; pickc -; settle",
            "zone 2=H0",
        ),
        (
            "beacon of destruction deals damage and shuffles into library",
            &[BEACON_OF_DESTRUCTION],
            "profile=r4-library-witness; unstarted; empty; 0H Beacon of Destruction; 0B Mountain*5; 0L Forest; 0L Island; 1L Plains",
            "play 0 t=p1 pay=1..=5 check",
            "zone 0=L0; life 1=35; shuffles 0=1; shuffles 1=0",
        ),
        (
            "demonic tutor commander return to command zone",
            &[DEMONIC_TUTOR],
            "profile=r4-library-witness; unstarted; empty; 0H Demonic Tutor; 0B Swamp*2; 0L! Isamaru, Hound of Konda; 0L Grizzly Bears; 1L Forest",
            "cast 0; pay 1,2; choice; chk reason=0:SearchLibrary; chk offer_submit=yes; pickc 3; choice; chk reason=0:CommanderReturn; recover; flag cmd; settle",
            "zone 3=C0; lib_order 0=4; shuffles 0=1",
        ),
        (
            "demonic tutor commander return to hand",
            &[DEMONIC_TUTOR],
            "profile=r4-library-witness; unstarted; empty; 0H Demonic Tutor; 0B Swamp*2; 0L! Isamaru, Hound of Konda; 0L Grizzly Bears; 1L Forest",
            "cast 0; pay 1,2; choice; pickc 3; choice; chk reason=0:CommanderReturn; recover; flag dest; settle",
            "zone 3=H0; lib_order 0=4; shuffles 0=1",
        ),
        (
            "farseek shockland pays 2 life and still enters tapped",
            &[FARSEEK, HALLOWED_FOUNTAIN],
            "profile=r4-library-witness; unstarted; empty; 0H Farseek; 0B Forest*2; 0L Hallowed Fountain; 1L Forest",
            "cast 0; pay 1,2; choice; chk reason=0:SearchLibrary; pickc 3; choice; chk reason=0:OptionalEffect; recover; opt y; settle",
            "zone 3=B; tap 3=y; life 0=38; shuffles 0=1",
        ),
        (
            "farseek shockland declines 2 life and enters tapped",
            &[FARSEEK, HALLOWED_FOUNTAIN],
            "profile=r4-library-witness; unstarted; empty; 0H Farseek; 0B Forest*2; 0L Hallowed Fountain; 1L Forest",
            "cast 0; pay 1,2; choice; pickc 3; choice; chk reason=0:OptionalEffect; opt n; settle",
            "zone 3=B; tap 3=y; life 0=40; shuffles 0=1",
        ),
        // CR 701.23b: a search with nothing to find still commits.
        (
            "farseek finds no matching land",
            &[FARSEEK],
            "profile=r4-library-witness; unstarted; empty; 0H Farseek; 0B Forest*2; 0L Forest",
            "cast 0; pay 1,2; choice; chk reason=0:SearchLibrary; chk offer_slot 0=0..0; chk offer_submit=yes; pick; settle",
            "zone 3=L0; shuffles 0=1",
        ),
        // CR 702.124j, 701.23b: Partner with's enter trigger; declining
        // searches and shuffles nothing.
        (
            "partner with finds its partner for an opponent",
            &[LEY_WEAVER, LORE_WEAVER],
            "profile=r4-library-witness; unstarted; empty; 0H Ley Weaver; 0B Forest*4; 1L Lore Weaver; 1L Island",
            "cast 0; pay 1..=4; to_choice; t p1; choice; chk reason=1:OptionalEffect; opt y; choice; chk reason=1:SearchLibrary; chk private 1=2; pickc 5; settle",
            "zone 5=H1; zone 6=L1; shuffles 1=1; shuffles 0=0; known 0=1/; known 2=1/",
        ),
        (
            "partner with declined",
            &[LEY_WEAVER, LORE_WEAVER],
            "profile=r4-library-witness; unstarted; empty; 0H Ley Weaver; 0B Forest*4; 0L Lore Weaver; 0L Island",
            "cast 0; pay 1..=4; to_choice; t p0; choice; chk reason=0:OptionalEffect; opt n; settle",
            "zone 0=B; zone 5=L0; shuffles 0=0",
        ),
        // CR 702.124a: partner has no game effect.
        (
            "partner alone does nothing in play",
            &[ICH_TEKIK],
            "profile=r4-library-witness; unstarted; empty; 0H Ich-Tekik, Salvage Splicer; 0B Forest*5",
            "cast 0; pay 1..=5; settle",
            "zone 0=B; tok 0=1; stack=0",
        ),
        // CR 603.12: a performed body of several instructions, reading
        // its own search result.
        (
            "tri-land sacrifice fetches a tapped basic and gains 1 life",
            &[RIVETEERS_OVERLOOK],
            "profile=r4-library-witness; unstarted; empty; 0H Riveteers Overlook; 0L Swamp; 0L Island; 0L Mountain; 1L Forest",
            "land 0; choice; chk reason=0:SearchLibrary; chk offer_count=2; recover; pickc 3; settle",
            "zone 0=G0; zone 3=B; tap 3=y; life 0=41; shuffles 0=1",
        ),
        // CR 603.12, 608.2c: "it" names the body's own target.
        (
            "paid reflexive taps and stuns its own target",
            &[SNAREMASTER_SPRITE],
            "empty; 0H Snaremaster Sprite; 0B Island*3; 1B Grizzly Bears",
            "cast 0; pay 1; to_choice; opt y; pay 2..=3; t 4; settle",
            "zone 0=B; tap 4=y; ctr 4:stun=1",
        ),
    ]);
}

#[test]
fn rampant_growth_offers_basic_lands_and_always_shuffles() {
    for find in [true, false] {
        let mut g = setup(
            &[RAMPANT_GROWTH],
            "profile=r4-library-witness; unstarted; empty; 0H Rampant Growth; 0B Forest*2; 0L Grizzly Bears; 0L Island; 0L Grizzly Bears; 0L Plains; 1L Forest",
        );
        exec(
            &mut g,
            "play 0 pay=1,2 prio; choice; chk reason=0:SearchLibrary; chk offer_objs=4,6; chk offer_slot 0=0..1; chk offer_submit=yes; chk private 0=4",
        );
        let rows: Vec<_> = g
            .observe_seat(0)
            .view
            .objects
            .into_iter()
            .filter(|o| matches!(o.zone, Zone::Library { .. }))
            .map(|o| o.handle.0)
            .collect();
        assert!(rows.len() == 4 && rows.windows(2).all(|w| w[0] < w[1]));
        let island_before = g.obj(4);
        exec(
            &mut g,
            if find {
                "pickc 4; settle"
            } else {
                "pickc -; settle"
            },
        );
        check(&g, "shuffles 0=1; shuffles 1=0");
        if find {
            check(&g, "zone 4=B; tap 4=y; ctrl 4=0");
            let island = g.current(g.obj(4)).unwrap().id;
            assert!(g.trace().occurrences().any(|r| {
                matches!(&r.proposed, ProposedEvent::Move { object, destination: Zone::Battlefield } if *object == island_before)
                    && r.actual.movement.as_ref().is_some_and(|m| m.successor == island && m.destination == Zone::Battlefield)
            }));
        } else {
            check(&g, "zone 4=L0");
        }
        let mut rem = library(&g, 0);
        rem.sort();
        assert_eq!(
            rem,
            [3, 4, 5, 6]
                .into_iter()
                .filter(|id| !find || *id != 4)
                .map(CardId)
                .collect::<Vec<_>>()
        );
        assert!((0..2).all(|s| {
            g.observe_seat(s)
                .view
                .objects
                .iter()
                .all(|o| !matches!(o.zone, Zone::Library { .. }))
        }));
    }
}

#[test]
fn search_forged_continuations_and_hidden_tutor_contracts() {
    let mut g = setup(
        &[DEMONIC_TUTOR],
        "profile=r4-library-witness; unstarted; empty; 0H Demonic Tutor; 0B Swamp*2; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 1L Forest",
    );
    exec(
        &mut g,
        "cast 0; pay 1,2; choice; chk reason=0:SearchLibrary; chk offer_count=3; chk offer_slot 0=1..1; chk private 0=3; chk offer_to=hand",
    );
    reject_forged_search_found(&g, &[5]);
    exec(&mut g, "pickc 5; settle");
    check(&g, "zone 5=H0; shuffles 0=1");
    assert!(g.observe_seat(1).view.known_searched_hand.is_empty());

    let mut g = setup(
        &[PATH_TO_EXILE],
        "profile=r4-library-witness; unstarted; empty; 0H Path to Exile; 0B Plains; 1B Grizzly Bears; 0L Forest; 1L Grizzly Bears; 1L Swamp",
    );
    exec(
        &mut g,
        "cast 0; t 2; pay 1; choice; opt y; choice; chk reason=1:SearchLibrary; chk private 1=2",
    );
    reject_forged(
        &g,
        |state| {
            let task = &mut state["frame"]["task"];
            assert_eq!(task["stage"]["progress"], "search");
            task["path"] = json!([255]);
        },
        "invalid kernel continuation address",
    );
    exec(&mut g, "pickc 5; settle");
    check(
        &g,
        "zone 2=E; zone 5=B; tap 5=y; ctrl 5=1; shuffles 1=1; shuffles 0=0",
    );
}

#[test]
fn opt_with_an_empty_library_commits_one_failed_draw_loss() {
    let mut g = setup(
        &[OPT],
        "profile=r4-library-witness; unstarted; empty; 0H Opt; 0B Island; 1L Forest; 2L Forest; 3L Forest",
    );
    exec(&mut g, "play 0 pay=1 prio; settle");
    let losses: Vec<_> = g
        .trace()
        .batches()
        .filter(|b| b.player_losses().next().is_some())
        .collect();
    assert_eq!(losses.len(), 1);
    assert_eq!(losses[0].cause, BatchCause::StateBased);
    assert!(
        losses[0]
            .player_losses()
            .eq([(PlayerId(0), PlayerLossReason::FailedDraw)])
    );
    assert_eq!(g.live_players(), [PlayerId(1), PlayerId(2), PlayerId(3)]);
}

#[test]
fn cultivate_split_basic_land_search_reveals_both_and_taps_battlefield_land() {
    for both in [true, false] {
        let mut g = setup(
            &[CULTIVATE],
            "unstarted; empty; 0H Cultivate; 0B Forest*3; 0L Island; 0L Grizzly Bears; 0L Plains; 0L Forest; 1L Forest",
        );
        exec(
            &mut g,
            "play 0 pay=1..=3 prio; choice; chk reason=0:SearchLibrary; chk offer_slot 0=0..2; chk private 0=4; chk offer_to=one_tapped_rest_hand; recover",
        );
        exec(
            &mut g,
            if both {
                "pickc 4,6; recover"
            } else {
                "pickc 4; recover"
            },
        );
        let (bf, hand) = if both {
            exec(
                &mut g,
                "choice; chk reason=0:SearchSplitBattlefield; chk offer_objs=4,6; chk offer_submit=yes; chk offer_to=battlefield+tapped/hand",
            );
            let o = g.observe_seat(1);
            let mut want = vec![
                (PlayerId(0), identity("Island")),
                (PlayerId(0), identity("Plains")),
            ];
            want.sort();
            assert_eq!(o.view.revealed_library_cards, want);
            assert!(
                o.view
                    .objects
                    .iter()
                    .all(|o| !matches!(o.zone, Zone::Library { .. }))
            );
            exec(&mut g, "pickc 6; recover");
            (6, Some(4))
        } else {
            (4, None)
        };
        exec(&mut g, "settle");
        check(
            &g,
            &format!("zone {bf}=B; tap {bf}=y; ctrl {bf}=0; shuffles 0=1; shuffles 1=0"),
        );
        if let Some(h) = hand {
            check(&g, &format!("zone {h}=H0"));
        }
        let mut rem = library(&g, 0);
        rem.sort();
        assert_eq!(
            rem,
            [4, 5, 6, 7]
                .into_iter()
                .filter(|id| *id != bf && Some(*id) != hand)
                .map(CardId)
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn private_top_selection_hides_bottom_order_and_multi_take_complement() {
    let mut worlds = Vec::new();
    for (order, expected) in [("orderc 3,5,6", "7,3,5,6"), ("orderc 6,5,3", "7,6,5,3")] {
        let mut g = setup(
            &[IMPULSE],
            "profile=r4-library-witness; empty; 0H Impulse; 0B Island*2; 0L Island; 0L Grizzly Bears; 0L Forest; 0L Lightning Bolt; 0L Plains; 1L Forest",
        );
        exec(&mut g, "cast 0; pay 1,2");
        inspect_private_prefix(&mut g, 4, 4, 1, 1);
        exec(
            &mut g,
            "pickc 4; choice; chk reason=0:OrderLibraryBottom; chk zone 4=H0; chk private 0=3; recover",
        );
        let pending = g.observe_seat(1);
        exec(&mut g, &format!("{order}; settle"));
        check(
            &g,
            &format!("zone 4=H0; lib_order 0={expected}; shuffles 0=0"),
        );
        assert!(g.observe_seat(1).view.known_searched_hand.is_empty());
        exec(&mut g, "pass; req");
        let o = g.observe_seat(1);
        let cat = mtg_observe::catalog::ObservationCatalog::new(g.prepared.catalog.clone());
        let mtg_observe::action::Step::Choose(choices) =
            mtg_observe::action::Composer::compose(o.decision.as_ref().unwrap(), &[], None)
                .unwrap()
        else {
            panic!("seat 1 choice")
        };
        let row = mtg_observe::encode(&cat, &o, 0, &choices, false).unwrap();
        worlds.push((pending, serde_json::to_string(&o.view).unwrap(), row));
    }
    assert!(worlds[0] == worlds[1], "private bottom order leaked");

    let mut stock = vec![];
    for hidden in ["Forest", "Plains"] {
        let mut g = setup(
            &[STOCK_UP],
            &format!(
                "profile=r4-library-witness; empty; 0H Stock Up; 0B Island*3; 0L {hidden}*5; 0L Island"
            ),
        );
        exec(&mut g, "cast 0; pay 1..=3");
        let pending = inspect_private_prefix(&mut g, 5, 5, 2, 2);
        exec(
            &mut g,
            "pickc 5,4; choice; chk reason=0:OrderLibraryBottom; recover; orderc 8,7,6; settle",
        );
        check(&g, "zone 4=H0; zone 5=H0; lib_order 0=9,8,7,6");
        stock.push((
            pending,
            (1..4).map(|s| g.observe_seat(s)).collect::<Vec<_>>(),
        ));
    }
    assert_eq!(stock[0], stock[1], "Stock Up private subset leaked");
}

#[test]
fn zur_puts_pacifism_onto_a_chosen_creature() {
    let mut g = setup(
        &[ZUR_THE_ENCHANTER, PACIFISM],
        "profile=r4-library-witness; empty; 0B Zur the Enchanter; 1H Murder; 1B Swamp*3; 0L Pacifism; 0L Grizzly Bears; 1L Forest; 1B Grizzly Bears",
    );
    exec(
        &mut g,
        "atk 0->1; to_choice; opt y; choice; chk reason=0:SearchLibrary; pickc 5; choice; chk reason=0:EntryAttachment",
    );
    let d = g.next_test_decision();
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    assert_eq!(
        slots[0].subject.map(|i| d.candidates[i as usize].clone()),
        Some(Candidate::Object { object: g.obj(5) })
    );
    let hosts: std::collections::BTreeSet<_> = slots[0]
        .allowed
        .iter()
        .map(|i| match &d.candidates[*i as usize] {
            Candidate::Object { object } => *object,
            o => panic!("{o:?}"),
        })
        .collect();
    assert_eq!(
        hosts,
        std::collections::BTreeSet::from([g.obj(0), g.obj(8)])
    );
    assert!(
        g.observe_seat(1)
            .view
            .objects
            .iter()
            .all(|o| !matches!(o.zone, Zone::Library { .. }))
    );
    exec(&mut g, "recover; pickc 8; to Main2; recover");
    check(&g, "zone 5=B; ctrl 5=0; attach 5=8; shuffles 0=1");
}

/// CR 400.7j, 608.2c, 611.2c, 614.6: only actual arrivals and creations.
#[test]
fn battlefield_results() {
    const PASSAGE: &str = record!("0c85b8f7-0bd0-4680-9ec5-d4b110460a54");
    const GROWTH: &str = record!("acd81d2c-e438-44db-86eb-32fc9cb3fd8f");
    const BOND: &str = record!("62cca25f-3bf7-4b67-97d5-280bf2544722");
    const PORTAL: &str = record!("0214805d-d207-42da-a25f-2a8e1990904e");
    const APPRENTICE: &str = record!("7f268b15-ac92-4e98-821b-78d15d9285d9");
    const PROCESSION: &str = record!("7246d45b-2185-4cdd-981b-5419b7d52bce");
    run_cases(&[
        (
            "the fourth land counts itself after shuffle",
            &[PASSAGE],
            "empty; 0B Fabled Passage; 0B Forest*3; 0L Swamp; 0L Grizzly Bears",
            "mana 1; act 0; choice; chk private 0=2; recover; pickc 4; settle",
            "zone 4=B; tap 4=n; tap 1=y; shuffles 0=1",
        ),
        (
            "no recipient after failing to find",
            &[PASSAGE],
            "empty; 0B Fabled Passage; 0B Forest*4; 0L Forest",
            "mana 1; act 0; choice; pickc -; settle",
            "tap 1=y; zone 5=L0; shuffles 0=1",
        ),
        (
            "animate the found land and keep its land types",
            &[GROWTH],
            "empty; 0H Rampaging Growth; 0B Forest*4; 0L Swamp",
            "play 0 pay=1..=4 prio; choice; pickc 5; settle; restore",
            "pt 5=4/3; has_type 5=Land; has_type 5=Creature; subtypes 5=Swamp,Insect; has_kw 5=reach; has_kw 5=haste; no_pt 1=y",
        ),
        (
            "the reanimated creature keeps haste after entry history rotates",
            &[BOND],
            "0H Bond of Revival; 0G Grizzly Bears; 0B Swamp*5; libs Forest*5",
            "play 0 t=1 pay=2..=6; chk has_kw 1=haste; to_main 2; restore",
            "zone 1=B; has_kw 1=haste",
        ),
        (
            "exile and return replace the incarnation and its earlier grant",
            &[BOND, PORTAL],
            "0H Bond of Revival; 0G Grizzly Bears; 0B Swamp*5; 0H Justiciar's Portal; 0B Plains*2; 0B Grizzly Bears; libs Forest*5",
            "play 0 t=1 pay=2..=6; play 7 t=1 pay=8,9; restore",
            "zone 1=B; inc 1=3; kw 1=first strike; kw 10=-",
        ),
        (
            "both replacement-created tokens gain haste separately from flying",
            &[APPRENTICE, PROCESSION],
            "0B Loyal Apprentice; 0B! Isamaru, Hound of Konda; 0B Anointed Procession; 0H Lightning Bolt; 0B Mountain; libs Forest*5",
            "to BeginCombat; settle; chk tok 0=2; chk has_kw T0=haste; chk has_kw T1=haste; restore; play 3 t=T0 pay=4; restore; chk has_kw T1=haste; next_turn",
            "tok 0=1; kw T1=flying",
        ),
        (
            "losing the commander before resolution stops the grant and creation",
            &[APPRENTICE],
            "0B Loyal Apprentice; 0B! Isamaru, Hound of Konda; 0H Lightning Bolt; 0B Mountain; libs Forest*5",
            "to BeginCombat; chk stack=1; play 2 t=1 pay=3 prio; choice; flag dest; settle",
            "zone 1=G0; tok 0=0",
        ),
    ]);
}
