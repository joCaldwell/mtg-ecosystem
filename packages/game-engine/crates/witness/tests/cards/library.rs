//! Library search, shuffle, scry, surveil, private prefix selection, and entry attachment.
//! CR 101.4, 303.4f, 401.2, 401.4, 608.2c-d/h, 614.1c, 614.12, 701.20b/e, 701.22-25, 800.4a, 903.9b.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, run_cases, setup};
use serde_json::{Value, json};
use std::collections::BTreeSet;

mod grouped_search;
mod hand_choices;
mod prefix_choices;
mod revealed_prefix;

const CAVALIER: &str = record!("08e2fead-53e9-445b-8fd1-c108bb09d81c");
const ELIXIR: &str = record!("204b71fc-4d5f-40dd-903d-56c733171d84");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
const DEMONIC_TUTOR: &str = record!("82004860-e589-4e38-8d61-8c0210e4ea39");
const FLOODED_STRAND: &str = record!("f3c7af78-a77d-4134-82a2-a5ce84285a84");
const PATH_TO_EXILE: &str = record!("d683d985-9888-4d21-8b5f-69e69ce4a03b");
const OPT: &str = record!("713332c1-5bd8-400f-bfff-c1ca0697a043");
const PREORDAIN: &str = record!("ac641490-ca14-48d7-8cc4-b69ce984befa");
const CONSIDER: &str = record!("4c9bcba6-87b5-4fb3-97ee-6fe5b739337d");
const CULTIVATE: &str = record!("8b755881-a72d-4e21-a369-d2924eb4585a");
const FARSEEK: &str = record!("495e52e6-4c2b-4574-9474-eadbdcc8b4ac");
const VETERAN_EXPLORER: &str = record!("fa9677d2-1535-4c57-baa8-c0408e15da47");
const HALLOWED_FOUNTAIN: &str = record!("f1750962-a87c-49f6-b731-02ae971ac6ea");
const ZUR_THE_ENCHANTER: &str = record!("d7950018-d744-48a8-81aa-0d8384703f48");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const RIVETEERS_OVERLOOK: &str = record!("5548ff43-e5f6-4a63-8562-a2b1de06d6f5");
const STOCK_UP: &str = record!("2251e34e-4ce8-4452-9dc6-d8cce8583996");

fn objects(g: &Game, ids: &[u32]) -> Vec<ObjectId> {
    ids.iter().map(|id| g.obj(*id)).collect()
}

fn identity(name: &str) -> String {
    oracle_id(FixtureCatalog::Witness.get(), name).to_owned()
}
fn library(g: &Game, seat: u8) -> Vec<CardId> {
    g.state.rules.libraries[&PlayerId(seat)].clone()
}
fn reject_forged_search_found(g: &Game, ids: &[u32]) {
    let found = json!(ids.iter().map(|id| g.obj(*id)).collect::<Vec<_>>());
    reject_forged(
        g,
        |state: &mut Value| {
            state["frame"]["task"]["stage"]["picked"] = found;
        },
        "invalid search progress",
    );
}

#[test]
fn library_search_scry_surveil_and_shuffle_scenarios() {
    run_cases(&[
        (
            "only the searcher knows the card a hidden tutor puts on top",
            &[record!("ededbdae-d9dc-4206-9335-d7158f2d7700")],
            "empty; 0H Vampiric Tutor; 0B Swamp; 0L Forest; 0L Island; 0L Plains",
            "cast 0; pay 1; choice; pickc 3; settle",
            "known 0=0/0:1; known 1=0/; known 2=0/; life 0=38",
        ),
        (
            "another player's library is seen by the searcher alone, and its card arrives under the searcher's control",
            &[record!(witness_only "6d194882-ca37-49bb-ac9f-a751c53850a8")],
            "empty; 0H Bribery; 0B Island*5; 0L Island; 1L Grizzly Bears; 1L Forest",
            "cast 0; t p1; pay 1..=5; choice; chk reason=0:SearchLibrary; chk private 0=2; chk offer_objs=7; recover; pickc 7; settle",
            "zone 7=B; ctrl 7=0; lib 1=1; shuffles 0=0; shuffles 1=1",
        ),
        (
            "CR 109.5: the searcher can cast the hidden card at flash timing targeting their own permanent",
            &[
                record!(witness_only "6d56aeb1-0a50-46b6-abdb-cd6575a98dc3"),
                record!("a92ae7b0-cbbb-44a8-bfd8-2a68f4c1ce1a"),
            ],
            "empty; 0H Praetor's Grasp; 0B Swamp*3; 0B Island*4; 1L Flash Photography; 1L Forest",
            "cast 0; t p1; pay 1..=3; choice; pickc 8; settle; to BeginCombat",
            "zone 8=E; face_down 8=y; seen 0,E=1; seen 1,E=0; can_cast 8=y; shuffles 1=1",
        ),
        (
            "a card in the graveyard must be found when the library may be said to hold none",
            &[record!(witness_only "55e897e9-5c70-4e32-8f24-3e0fefa319cd")],
            "empty; 0H Nissa's Encouragement; 0B Swamp*4; 0B Forest; 0G Forest; 0L Forest; 0L Island",
            "cast 0; pay 1..=5; choice; chk offer_objs=6,7; chk offer_slot 0=1..1; pickc 6; choice; pickc -; settle",
            "zone 6=H0; zone 7=L0; shuffles 0=1",
        ),
        (
            "a library left out of a search of any of several zones is not shuffled",
            &[record!(witness_only "5a682ec5-78e6-4238-b5c2-e94b7a8f8066")],
            "empty; 0B Gate to the Afterlife; 0B Swamp*2; 0G Grizzly Bears*6; 0L Island",
            "act 0; pay 1,2; choice; inst 1; settle",
            "lib 0=1; shuffles 0=0",
        ),
        (
            "a found card can be the one discarded at random before the library is shuffled",
            &[record!(witness_only "a54f0869-94c8-42af-9080-166efb9486a4")],
            "empty; 0H Gamble; 0B Mountain; 0L Island; 0L Forest",
            "cast 0; pay 1; choice; pickc 2; settle",
            "zone 2=G0; hand 0=0; shuffles 0=1",
        ),
        (
            "only the players who searched shuffle, and their lands enter together",
            &[record!(witness_only "71362163-2ac3-4f8b-86b9-34fe083e2095")],
            "empty; 0H New Frontiers; 0B Forest*2; libs Forest*2",
            "cast 0; x 1; pay 1,2; choice; opt y; choice; opt y; choice; opt n; choice; opt y; choice; chk private 0=2; pickc 3; choice; chk private 1=2; chk zone 3=L0; pickc 5; choice; pickc 9; settle",
            "zone 3=B; zone 5=B; ctrl 5=1; zone 9=B; tap 9=y; shuffles 0=1; shuffles 1=1; shuffles 2=0; shuffles 3=1",
        ),
        (
            "a player who searches for each land they lost shuffles once",
            &[
                record!(witness_only "3e229329-65e4-4240-959a-b97b26908c0e"),
                record!("08b13e1f-27ca-40a8-b5ed-88ac933d24bf"),
            ],
            "empty; 0H From the Ashes; 0B Mountain*4; 1B Command Tower*2; 1L Forest*2; 2L Forest; 0B Archivist of Oghma; 0L Island",
            "cast 0; pay 1..=4; choice; opt y; choice; pickc 7; choice; opt y; choice; pickc 8; settle",
            "zone 7=B; ctrl 7=1; zone 8=B; shuffles 1=1; shuffles 2=0; life 0=41; hand 0=1",
        ),
        (
            "CR 701.23b: a hidden card with the name can't stand in for the one in the graveyard",
            &[
                record!(witness_only "90f01e9f-68f1-4e41-97dc-8de990a91504"),
                record!(witness_only "7432fbe1-dce6-4b3c-a6b4-764f4612a6b6"),
            ],
            "empty; 0H Splinter; 0B Forest*4; 0B Myr Landshaper; 1B Swamp; 1G Swamp; 1L Swamp",
            "use 5 t=6; cast 0; t 6; pay 1..=4; choice; recover; pickc -; settle",
            "zone 6=E; zone 7=E; zone 8=L1; shuffles 1=1",
        ),
        (
            "CR 800.4a: the searched player leaves while the search is asked",
            &[
                record!(witness_only "90f01e9f-68f1-4e41-97dc-8de990a91504"),
                record!(witness_only "7432fbe1-dce6-4b3c-a6b4-764f4612a6b6"),
            ],
            "empty; 0H Splinter; 0B Forest*4; 0B Myr Landshaper; 1B Swamp; 1G Swamp; 1L Swamp",
            "use 5 t=6; cast 0; t 6; pay 1..=4; choice; concede 1; recover; pickc -; settle_stack",
            "zone 0=G0",
        ),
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
        (
            "death shuffles a stolen creature before its controller scries",
            &[CAVALIER, MURDER],
            "any; 1>0B Cavalier of Gales; 0H Murder; 0B Swamp*3; libs Island*4",
            "play 1 t=0 pay=2..=4 prio; choice; chk shuffles 1=1; chk zone 0=L1; chk reason=0:LibraryPartitionBottom; chk private 0=2; recover; pickc -; choice; order 0,1; settle",
            "lib 1=5; shuffles 0=0; stack=0",
        ),
        (
            "a stolen artifact and the controller's graveyard shuffle into two libraries",
            &[ELIXIR],
            "1>0B Elixir of Immortality; 0B Island*2; 0G Swamp*2; 1G Forest; libs Island*4",
            "use 0 pay=1,2",
            "life 0=45; zone 0=L1; zone 3=L0; zone 4=L0; zone 5=G1; shuffles 0=1; shuffles 1=1",
        ),
        (
            "the twelfth hour shuffles a hand, its commander and a graveyard away, unseen",
            &[record!("c68faebc-b2cd-461b-b93e-e1fcd4816810")],
            "0B Midnight Clock; 0H Forest*2; 0H! Isamaru, Hound of Konda; 0G Swamp*2; libs Island*8",
            "to_turn 0; to_turn 0; next_turn; next_turn; next_turn; next_turn; choice; chk reason=0:CommanderReturn; chk seen 1,0=0; recover; flag cmd; settle",
            "zone 0=E; zone 3=C0; hand 0=7; gy 0=0; lib 0=5; shuffles 0=1",
        ),
        (
            "every player shuffles, even with an empty graveyard",
            &[record!("0b1f2522-960c-405f-9622-4cadbc7ba545")],
            "0G Struggle; 0G Swamp; 1G Forest*2; 3G Plains; 0B Forest*2; libs Island*4",
            "cast_back 0; pay 5,6; settle",
            "zone 0=E; lib 0=5; lib 1=6; lib 2=4; lib 3=5; shuffles 0=1; shuffles 1=1; shuffles 2=1; shuffles 3=1",
        ),
        (
            "each player shuffles hand and graveyard together once; the spell stays out",
            &[record!("c823e687-6311-4c99-974b-fd77d204141a")],
            "0H Timetwister; 0H Forest; 0G Swamp; 1H Grizzly Bears*2; 1G Swamp; 0B Island*3; libs Island*8",
            "play 0 pay=6,7,8",
            "zone 0=G0; hand 0=7; hand 1=7; hand 2=7; gy 0=1; gy 1=0; lib 0=3; lib 1=4; lib 2=1; shuffles 0=1; shuffles 1=1; shuffles 2=1; shuffles 3=1",
        ),
        (
            "a graveyard without creature cards still shuffles its owner's library",
            &[record!("3a225d39-c1f8-4ab0-98ec-dad63bf268db")],
            "0H Repopulate; 0G Grizzly Bears; 1G Swamp; 0B Forest*2; libs Island*4",
            "play 0 t=p1 pay=3,4",
            "zone 1=G0; zone 2=G1; lib 1=4; shuffles 0=0; shuffles 1=1",
        ),
        (
            "the owner of two lands orders them on top, and only they know the order",
            &[record!("23b36aef-961f-4a78-9652-8594ad73102e")],
            "empty; 0H Plow Under; 0B Forest*5; 1B Swamp; 1B Island; 1L Grizzly Bears",
            "cast 0; t 6,7; pay 1..=5; choice; chk reason=1:OrderLibraryTop; recover; orderc 7,6; settle; chk known 0=0/",
            "lib_order 1=7,6,8",
        ),
        (
            "third from the top of a shorter library is its bottom",
            &[record!("4a3f1110-919c-4fd0-8154-9c9441a7d770")],
            "empty; 0H Lost Hours; 0B Swamp*2; 1H Grizzly Bears; 1H Forest; 1L Island",
            "play 0 t=p1 pay=1,2 prio; choice; chk offer_objs=3; pickc 3; settle",
            "lib_order 1=5,3; hand 1=1",
        ),
        (
            "the owner, not the controller, shuffles and draws",
            &[record!("860e744d-899c-43c7-84bb-d52c69d2f45a")],
            "0>1B Grizzly Bears; 0H Oblation; 0B Plains*3; libs Island*4",
            "play 1 t=0 pay=2..=4",
            "hand 0=2; hand 1=0; lib 0=3; lib 1=4; shuffles 0=1; shuffles 1=0",
        ),
        (
            "a source leaves with its opponents' permanents, on the life total at resolution",
            &[record!("c3974ec7-7af0-4b65-baf6-4c1c4fe8a5c4"), ELIXIR],
            "0B Ajani, Strength of the Pride; 0B Elixir of Immortality*3; 0B Grizzly Bears; 0B Island*6; 1B Grizzly Bears; 2B Sol Ring; 1B Forest; libs Island*4",
            "use 1 pay=5,6; use 2 pay=7,8; use 0.2 prio; use 3 pay=9,10",
            "life 0=55; zone 0=E; zone 11=E; zone 12=E; zone 4=B; zone 13=B",
        ),
        (
            "each opponent of a dead creature's controller draws and gains",
            &[record!("e40c66cf-0a4a-4833-98bf-c685d35b9309"), MURDER],
            "any; 0B Bounty Board; 0H Murder; 0B Swamp*4; 1B Grizzly Bears; libs Island*4",
            "use 0 t=6 pay=2; play 1 t=6 pay=3..=5",
            "hand 0=1; hand 1=0; hand 2=1; hand 3=1; life 0=42; life 1=40; life 2=42; life 3=42",
        ),
        (
            "each player may search in APNAP order; a departed searcher finds nothing",
            &[VETERAN_EXPLORER, MURDER],
            "any; unstarted; empty; 0B Veteran Explorer; 0H Murder; 0B Swamp*3; 0L Forest; 0L Plains; 0L Grizzly Bears; 1L Grizzly Bears; 2L Island; 3L Mountain",
            "play 1 t=0 pay=2..=4 prio; choice; chk reason=0:OptionalEffect; flag y; choice; chk reason=1:OptionalEffect; flag y; choice; chk reason=2:OptionalEffect; flag y; choice; chk reason=3:OptionalEffect; flag n; choice; chk reason=0:SearchLibrary; chk private 0=3; pickc 5,6; choice; chk reason=1:SearchLibrary; chk private 1=1; pickc -; choice; chk reason=2:SearchLibrary; concede 2; recover; settle",
            "zone 5=B; ctrl 5=0; zone 6=B; zone 7=L0; zone 8=L1; zone 10=L3; live 2=n; shuffles 0=1; shuffles 1=1; shuffles 3=0",
        ),
        (
            "flooded strand untapped island for 1 life",
            &[FLOODED_STRAND],
            "profile=r4-library-witness; unstarted; empty; 0B Flooded Strand; 0L Swamp; 0L Island; 0L Mountain; 1L Forest",
            "act 0; choice; chk reason=0:SearchLibrary; chk offer_count=1; pickc 2; settle",
            "zone 0=G0; zone 2=B; tap 2=n; life 0=39; shuffles 0=1",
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
            "consider surveil to graveyard then draw",
            &[CONSIDER],
            "profile=r4-library-witness; unstarted; empty; 0H Consider; 0B Island; 0L Grizzly Bears; 0L Swamp; 1L Forest",
            "cast 0; pay 1; choice; chk reason=0:LibraryPartitionGraveyard; pickc 2; settle",
            "zone 2=G0; zone 3=H0",
        ),
        (
            "demonic tutor commander return to command zone",
            &[DEMONIC_TUTOR],
            "profile=r4-library-witness; unstarted; empty; 0H Demonic Tutor; 0B Swamp*2; 0L! Isamaru, Hound of Konda; 0L Grizzly Bears; 1L Forest",
            "cast 0; pay 1,2; choice; chk reason=0:SearchLibrary; chk offer_submit=yes; pickc 3; choice; chk reason=0:CommanderReturn; recover; flag cmd; settle",
            "zone 3=C0; lib_order 0=4; shuffles 0=1",
        ),
        (
            "farseek shockland pays 2 life and still enters tapped",
            &[FARSEEK, HALLOWED_FOUNTAIN],
            "profile=r4-library-witness; unstarted; empty; 0H Farseek; 0B Forest*2; 0L Hallowed Fountain; 1L Forest",
            "cast 0; pay 1,2; choice; chk reason=0:SearchLibrary; pickc 3; choice; chk reason=0:OptionalEffect; recover; opt y; settle",
            "zone 3=B; tap 3=y; life 0=38; shuffles 0=1",
        ),
        (
            "tri-land sacrifice fetches a tapped basic and gains 1 life",
            &[RIVETEERS_OVERLOOK],
            "profile=r4-library-witness; unstarted; empty; 0H Riveteers Overlook; 0L Swamp; 0L Island; 0L Mountain; 1L Forest",
            "land 0; choice; chk reason=0:SearchLibrary; chk offer_count=2; recover; pickc 3; settle",
            "zone 0=G0; zone 3=B; tap 3=y; life 0=41; shuffles 0=1",
        ),
        (
            "fabled passage fourth land untaps itself after shuffle",
            &[record!("0c85b8f7-0bd0-4680-9ec5-d4b110460a54")],
            "empty; 0B Fabled Passage; 0B Forest*3; 0L Swamp; 0L Grizzly Bears",
            "mana 1; act 0; choice; chk private 0=2; recover; pickc 4; settle",
            "zone 4=B; tap 4=n; tap 1=y; shuffles 0=1",
        ),
        (
            "rampaging growth animates the found land and keeps its land types",
            &[record!("acd81d2c-e438-44db-86eb-32fc9cb3fd8f")],
            "empty; 0H Rampaging Growth; 0B Forest*4; 0L Swamp",
            "play 0 pay=1..=4 prio; choice; pickc 5; settle; restore; atk 5->1; blk -; to Main2; recover",
            "life 1=36; pt 5=4/3; has_type 5=Land; has_type 5=Creature; subtypes 5=Swamp,Insect; has_kw 5=reach; has_kw 5=haste; no_pt 1=y",
        ),
        (
            "loyal apprentice grants haste to both replacement-created tokens",
            &[
                record!("7f268b15-ac92-4e98-821b-78d15d9285d9"),
                record!("7246d45b-2185-4cdd-981b-5419b7d52bce"),
            ],
            "0B Loyal Apprentice; 0B! Isamaru, Hound of Konda; 0B Anointed Procession; 0H Lightning Bolt; 0B Mountain; libs Forest*5",
            "to BeginCombat; settle; chk tok 0=2; chk has_kw T0=haste; chk has_kw T1=haste; restore; play 3 t=T0 pay=4; restore; chk has_kw T1=haste; next_turn",
            "tok 0=1; kw T1=flying",
        ),
    ]);
}

#[test]
fn search_forged_continuations_cultivate_split_and_entry_attachment() {
    let mut g = setup(
        &[DEMONIC_TUTOR],
        "profile=r4-library-witness; unstarted; empty; 0H Demonic Tutor; 0B Swamp*2; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 1L Forest",
    );
    exec(
        &mut g,
        "cast 0; pay 1,2; choice; chk reason=0:SearchLibrary; chk offer_count=3; chk offer_slot 0=1..1; chk private 0=3; chk offer_to=hand",
    );
    reject_forged_search_found(&g, &[5]);
    exec(&mut g, "pickc 5; settle; chk zone 5=H0; chk shuffles 0=1");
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
            task["path"] = json!([255]);
        },
        "invalid kernel continuation address",
    );
    exec(
        &mut g,
        "pickc 5; settle; chk zone 2=E; chk zone 5=B; chk tap 5=y; chk ctrl 5=1; chk shuffles 1=1",
    );

    // Cultivate split search reveals both chosen lands and puts one tapped on battlefield.
    let mut g = setup(
        &[CULTIVATE],
        "unstarted; empty; 0H Cultivate; 0B Forest*3; 0L Island; 0L Grizzly Bears; 0L Plains; 0L Forest; 1L Forest",
    );
    exec(
        &mut g,
        "play 0 pay=1..=3 prio; choice; chk reason=0:SearchLibrary; chk offer_slot 0=0..2; chk private 0=4; recover; pickc 4,6; choice; chk offer_objs=4,6",
    );
    for seat in 0..4 {
        let view = g.observe_seat(seat).view;
        let found = view
            .objects
            .iter()
            .filter(|o| o.zone == Zone::Library { owner: PlayerId(0) });
        let names: BTreeSet<_> = found.flat_map(|o| o.names.clone().unwrap()).collect();
        assert!(names.contains("Island") && names.contains("Plains"));
        assert_eq!(names.len(), if seat == 0 { 4 } else { 2 });
    }
    exec(
        &mut g,
        "pickc 6; settle; chk zone 6=B; chk tap 6=y; chk zone 4=H0; chk shuffles 0=1",
    );

    // Zur searches for Pacifism and attaches it via EntryAttachment.
    let mut g = setup(
        &[ZUR_THE_ENCHANTER, PACIFISM],
        "profile=r4-library-witness; empty; 0B Zur the Enchanter; 1H Murder; 1B Swamp*3; 0L Pacifism; 0L Grizzly Bears; 1L Forest; 1B Grizzly Bears",
    );
    exec(
        &mut g,
        "atk 0->1; to_choice; opt y; choice; chk reason=0:SearchLibrary; pickc 5; choice; chk reason=0:EntryAttachment; recover; pickc 8; to Main2; recover",
    );
    check(&g, "zone 5=B; ctrl 5=0; attach 5=8; shuffles 0=1");
}
