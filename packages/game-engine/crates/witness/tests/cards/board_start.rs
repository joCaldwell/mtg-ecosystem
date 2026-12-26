//! Starting and exporting Commander games from hand-built boards.
//! Children: `load` (board admission, refusals and state setup), `export` (roundtrip export, drops, copies and linked exile).
use super::permanent_copies::{
    CACKLING_COUNTERPART, CLONE, COPY_ENCHANTMENT, PHANTASMAL_IMAGE, PHYREXIAN_METAMORPH,
};
use mtg_core::testkit::*;
use mtg_witness::{catalog, exec, record, setup};

const REALITY_RIPPLE: &str = record!("504d5c29-7c37-4c31-8549-2a49eeef74c8");
const BLIND_WITH_ANGER: &str = record!("97913c3c-eec0-4510-921a-d70c022f7961");
const SWIFTFOOT_BOOTS: &str = record!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const MOGG_WAR_MARSHAL: &str = record!("7b8f4879-578e-40e4-863a-41d0c32c6bdd");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
const ENSOUL_ARTIFACT: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
const MIND_CONTROL: &str = record!("5912546a-acc2-448c-b042-64bdac5ec129");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const TECTONIC_HAZARD: &str = record!("9097243a-39fa-4e18-8316-c0e57699c783");
const DARK_IMPOSTOR: &str = record!(witness_only "96e25887-e556-423a-8a69-0cd148216f6a");
const OBLIVION_RING: &str = record!("bd9b9772-f5f9-4c6b-913e-7193bea5d0a7");
const BANISHING_LIGHT: &str = record!("f28b21a6-f7ce-437a-8c5b-0423cb55cefb");
const HOSTAGE_TAKER: &str = record!("c5c2d209-e3ef-4b0d-85f5-e7402dcf09eb");
const ISOCHRON_SCEPTER: &str = record!("ddd649f4-dbaf-48ec-8ff7-95581257772d");
const SPIKED_CORRIDOR: &str = record!("e49b902f-a556-4dab-8928-93caf0a3f609");
const FLESH_CARVER: &str = record!("8fcaaf1c-c99b-4f28-bf95-7115a11e803d");
const RAPACIOUS_DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const ESSENCE_WARDEN: &str = record!("6ca2a89e-7032-4864-b4e9-66f3178f90ab");
const THRIVING_GROVE: &str = record!("a8052556-8962-4130-86a8-6fb7b6a324f7");
const VANQUISHERS_BANNER: &str = record!("8cf38025-5821-45a0-9483-266353b7e82d");
const OUTPOST_SIEGE: &str = record!("ebb24fc7-dc71-4712-8c2a-b5920f78e55d");
const CAPTIVE: &str = record!("0272ca81-e727-4f4b-b06e-072d70bb5558");
const PATHWAY: &str = record!("1c633e02-95ef-445e-b4e0-fbfbc5ed9cc9");
const HEMOPHAGE: &str = record!("46bfdcec-7cdc-413e-aa77-ed98b64f147b");
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const GARDENER: &str = record!("15dca6a7-8367-4b86-a86c-e44f10fb3c53");
const BORROWER: &str = record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");
const HERON: &str = record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3");
const CHARLATAN: &str = record!("a9b08567-398a-46ba-b0e8-ade65fec83c6");
const LION: &str = record!("e3c8cdf7-a26a-45eb-9498-99b618cfba99");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
const FIRESINGER: &str = record!("1bf505a7-292e-4642-83b6-8ff41ebe5d51");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const DEMON_BOLT: &str = record!("6e786f0b-e2cb-40ee-96bc-81945a0b35a3");
const DJINN: &str = record!("7dbb540f-ee96-4115-b6ef-28ffc73da8b7");
const TIGER: &str = record!("94c9aea7-564d-4fc8-ae14-7b22cba18b95");
const REALMWALKER: &str = record!("b81eaa2f-0554-41c6-bdf6-d1cb73b8f56f");
const TIDAL_WAVE: &str = record!("c5f5b7e5-af1e-4c8a-8d44-3e2152955d4e");
const RECKLESS_IMPULSE: &str = record!("584cf0fd-112a-4ca6-9c0e-1f3228a7d325");
const DARK_DEPTHS: &str = record!("c9b82110-7dfd-4617-9399-9510be449043");
const OB_NIXILIS: &str = record!("65481ae1-54b2-44d2-91e1-20cd486386da");
const DREGSCAPE_ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
const MASTER_THIEF: &str = record!("a32b8502-7427-48a5-a880-14516ff2fe77");

mod export;
mod load;

/// A builder's cards as a host sends them, each handle the card's own index:
/// ready permanents, 40 life, turn 6 of seat 2.
fn sent(built: Board) -> BoardStart {
    sent_as(&built.config)
}

fn sent_as(config: &ScenarioConfig) -> BoardStart {
    let handle = |id: CardId| BoardHandle(id.0.to_string());
    let seat = |owner: PlayerId| {
        let list = |zone: Zone| {
            let cards = config
                .cards
                .iter()
                .filter(|c| c.owner == owner && c.zone == zone);
            let row = |card: &CardSetup| BoardCard {
                handle: handle(card.id),
                oracle_id: card.oracle_id.clone(),
                counters: vec![],
                exiled: (zone == Zone::Exile).then_some(BoardExile::FaceUp),
                unexplained: vec![],
            };
            cards.map(row).collect::<Vec<_>>()
        };
        let command = list(Zone::Command { owner });
        BoardPlayer {
            life: 40.into(),
            starting_life: 40.into(),
            counters: Default::default(),
            mana: Default::default(),
            marks: Default::default(),
            ring_temptations: 0.into(),
            dungeon: None,
            completed: Default::default(),
            commanders: (command.iter())
                .map(|card| BoardCommander {
                    card: card.handle.clone(),
                    casts: 0.into(),
                    damage: Default::default(),
                })
                .collect(),
            hand: list(Zone::Hand { owner }),
            library: list(Zone::Library { owner }),
            graveyard: list(Zone::Graveyard { owner }),
            exile: list(Zone::Exile),
            command,
            unexplained: vec![],
        }
    };
    let on_battlefield = config.cards.iter().filter(|c| c.zone == Zone::Battlefield);
    let battlefield = on_battlefield.map(|card| BoardPermanent {
        dealt_damage: false,
        handle: handle(card.id),
        kind: BoardPermanentKind::Card {
            oracle_id: card.oracle_id.clone(),
        },
        owner: card.owner,
        controller: card.controller,
        entered_this_turn: false,
        ready: true,
        tapped: false,
        damage: 0.into(),
        counters: vec![],
        attached_to: None,
        marks: Default::default(),
        unknown_marks: vec![],
        back_face: false,
        face_down: None,
        phased_out: false,
        remembered: vec![],
        nothing_chosen: false,
        no_effect_running: false,
        links: vec![],
        nothing_exiled: false,
        merged: vec![],
        unexplained: vec![],
    });
    BoardStart {
        seats: config.seating().seats(seat),
        active: PlayerId(2),
        turn: 6,
        round: 2,
        step: config.initial.turn_step,
        lands_played: 0,
        day_night: None,
        battlefield: battlefield.collect(),
        unexplained: vec![],
    }
}

/// The catalog of `raws`, and a board of what a scenario `places`.
fn on_board(raws: &[&str], places: &str) -> (Catalog, BoardStart) {
    let built = setup(raws, &format!("any; unstarted; {places}"));
    (catalog(raws), sent_as(built.config()))
}

fn player(board: &mut BoardStart, seat: usize) -> &mut BoardPlayer {
    &mut board.seats[seat]
}

fn host(card: &str) -> Option<BoardHost> {
    Some(BoardHost::Permanent(BoardHandle(card.into())))
}

/// Give `board` a creature token like its first permanent, and say its id.
fn add_token(
    board: &mut BoardStart,
    (name, color): (&str, Color),
    size: Option<i64>,
    text: &str,
    makers: &[&str],
) -> u32 {
    let is_token = |p: &&BoardPermanent| matches!(p.kind, BoardPermanentKind::Token(_));
    let nth = board.battlefield.iter().filter(is_token).count();
    let mut token = board.battlefield[0].clone();
    token.handle = BoardHandle(format!("token {nth}"));
    token.kind = BoardPermanentKind::Token(Box::new(BoardToken {
        name: name.into(),
        legendary: false,
        snow: false,
        types: vec![CardKind::Creature],
        subtypes: vec![name.into()],
        colors: vec![color],
        power: size.map(Quantity::from),
        toughness: size.map(Quantity::from),
        keywords: None,
        text: Some(text.into()),
        makers: makers.iter().map(|id| (*id).into()).collect(),
    }));
    board.battlefield.push(token);
    (1 << 31) + u32::try_from(nth).unwrap()
}

/// What a permanent is that copies the card `of`: a token unless it has a `card`.
fn copy_of(of: &str, card: Option<&str>) -> BoardPermanentKind {
    let of = BoardCopyOf::Card {
        oracle_id: of.into(),
    };
    let card = card.map(str::to_owned);
    BoardPermanentKind::Copy { of, card }
}

/// Put the battlefield's last permanent under the one at `top`.
fn cover(board: &mut BoardStart, top: usize) {
    let under = board.battlefield.pop().unwrap();
    board.battlefield[top].merged.push(BoardComponent {
        handle: under.handle,
        kind: under.kind,
        owner: under.owner,
        back_face: under.back_face,
        face_down: under.face_down,
    });
}

/// Admit `board` with the cards of `from` it needs.
fn admit(from: &Catalog, board: &BoardStart) -> Result<Prepared, BoardAdmissionError> {
    let cards = board_catalog(from, board).unwrap();
    Prepared::admit_board(cards, board.clone(), [7; 32], None)
}

#[track_caller]
fn refused(from: &Catalog, board: &BoardStart) -> Vec<(BoardSubject, BoardRefusalCode)> {
    let Err(BoardAdmissionError::Refused { refusals }) = admit(from, board) else {
        panic!("not refused");
    };
    refusals.into_iter().map(|row| (row.at, row.code)).collect()
}

fn card(handle: &str) -> BoardSubject {
    BoardSubject::Card(BoardHandle(handle.into()))
}

#[track_caller]
fn start(from: &Catalog, board: &BoardStart) -> Game {
    let mut game = Game::with_trace(admit(from, board).unwrap(), TraceMode::Detailed);
    let first = game.req();
    assert_eq!(first.reason, Reason::Priority);
    assert_eq!(first.player, board.active);
    game
}

#[track_caller]
fn exported(game: &Game) -> BoardExport {
    export_board(game).unwrap().unwrap()
}

fn dropped(at: BoardSubject, source: Option<&str>, kind: DropKind) -> BoardDrop {
    let source = source.map(str::to_owned);
    BoardDrop { at, source, kind }
}

/// The id of `seat`'s only card called `name`.
#[track_caller]
fn id(game: &Game, cards: &Catalog, seat: u8, name: &str) -> u32 {
    let found = ids(game, cards, seat, name);
    assert_eq!(found.len(), 1, "{name}");
    found[0]
}

/// The ids of `seat`'s cards called `name`, one after the other.
fn ids(game: &Game, cards: &Catalog, seat: u8, name: &str) -> Vec<u32> {
    let wanted = oracle_id(cards, name);
    let mut owned = game.config().cards.clone();
    owned.retain(|c| c.owner == PlayerId(seat) && c.oracle_id == wanted);
    let mut ids: Vec<_> = owned.iter().map(|c| c.id.0).collect();
    ids.sort_unstable();
    ids
}

/// Run `script` with each `[name]` for the id of the only card called that.
#[track_caller]
fn run(game: &mut Game, cards: &Catalog, script: &str) {
    let mut parts = script.split(['[', ']']);
    let mut script = parts.next().unwrap().to_owned();
    while let (Some(name), Some(after)) = (parts.next(), parts.next()) {
        let owned = (0..4).flat_map(|seat| ids(game, cards, seat, name));
        let [id] = owned.collect::<Vec<_>>()[..] else {
            panic!("not one {name}");
        };
        script += &format!("{id}{after}");
    }
    exec(game, &script);
}

/// Start `board` and see that it exports as it was sent.
#[track_caller]
fn loaded_as_sent(cards: &Catalog, board: &BoardStart) -> Game {
    let game = start(cards, board);
    let out = exported(&game);
    assert_eq!((&out.board, out.dropped), (board, vec![]));
    game
}

/// The names `seat` sees of the cards in the one pile, `?` for a hidden one.
fn under(game: &Game, seat: u8) -> Vec<String> {
    let view = game.observe_seat(seat).view;
    let merged = view.objects.iter().filter(|o| !o.merged.is_empty());
    let [pile] = merged.collect::<Vec<_>>()[..] else {
        panic!("not one pile");
    };
    let names = pile.merged.iter().map(|part| part.name.clone());
    names.map(|name| name.unwrap_or("?".into())).collect()
}

/// What `seat` sees of each card outside the libraries, and of each player.
fn seen(game: &Game, seat: u8) -> Vec<String> {
    let view = game.observe_seat(seat).view;
    let objects = view.objects.iter().map(|o| {
        let status = (o.zone, o.owner, o.controller, o.tapped, o.attack_ready);
        let counters = (&o.plus_one_counters, &o.loyalty_counters, &o.counters);
        let facts = (&o.characteristics, &o.keywords, &o.marked_damage);
        format!("{:?}", (&o.names, status, counters, facts))
    });
    let players = view.players.iter().map(|p| {
        format!(
            "{:?}",
            (p.player, &p.life, &p.mana, &p.counters, p.hand_count)
        )
    });
    let mut rows: Vec<_> = objects.chain(players).collect();
    rows.sort();
    rows
}

/// The cards a permanent exiled, by their handles.
fn exiled(handles: &[&str]) -> Vec<BoardLink> {
    let handles = handles.iter().map(|handle| BoardHandle((*handle).into()));
    handles
        .map(|other| BoardLink {
            kind: BoardLinkKind::Exiled,
            other,
        })
        .collect()
}
