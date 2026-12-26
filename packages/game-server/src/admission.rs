//! Read-only, exact-build admission bridge for the product coordinator.
//! This command creates no registry, seed, seat, credential or consumer.
use crate::start::{MAX_BOARD_REQUEST_BYTES, MAX_REQUEST_BYTES, bounded};
use mtg_contracts::{bulk_catalog::BulkArtifact, format::FormatId};
use mtg_core::{
    BoardRefusal, BoardStart, DeckEntry, DeckInspection, Decklist, Feature, HOSTED_DYNAMIC_PROFILE,
    MatchConfig, PlayerId, inspect_board, inspect_dynamic_deck, match_profile, validate_pod,
};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdmissionRequest {
    pub version: u32,
    pub operation: String,
    pub profile: String,
    pub engine_build_id: String,
    pub server_build_id: String,
    pub catalog_sha256: String,
    /// The rules the decks are built and played by.
    pub format: FormatId,
    /// The pod's decks, seat 0 (the human's) first.
    pub decks: mtg_core::Seats<SeatDeck>,
}
/// `fill`: a bot's deck, whose unplayable cards and excess copies become basics
/// (`bulk::fill`); the dynamic profile only. `sideboard` is checked with the
/// deck and handed back; nothing else on this host is told of it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatDeck {
    pub commanders: Vec<String>,
    pub cards: Vec<DeckEntry>,
    #[serde(default)]
    pub sideboard: Vec<DeckEntry>,
    pub fill: bool,
}
/// Under the 1 MiB a caller reads.
const MAX_REFUSAL_BYTES: usize = 960 * 1024;
/// Asks whether a board set up by hand can start a game.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckBoardRequest {
    pub version: u32,
    pub operation: String,
    pub profile: String,
    pub engine_build_id: String,
    pub server_build_id: String,
    pub catalog_sha256: String,
    /// A `BoardStart`; one that isn't is answered, not an invalid request.
    pub board: serde_json::Value,
}
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AdmissionResponse {
    /// Every seat's verdict; an admitted seat echoes its normalized deck.
    Answered {
        version: u32,
        profile: String,
        engine_build_id: String,
        server_build_id: String,
        catalog_sha256: String,
        seats: Vec<SeatAnswer>,
    },
    /// Everything that keeps the board from starting; empty: it can.
    Checked {
        version: u32,
        profile: String,
        engine_build_id: String,
        server_build_id: String,
        catalog_sha256: String,
        refusals: Vec<BoardRefusal>,
    },
    Rejected {
        version: u32,
        reason: &'static str,
        detail: &'static str,
    },
}
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SeatAnswer {
    Admitted {
        deck: Decklist,
        sideboard: Vec<DeckEntry>,
    },
    Rejected {
        detail: &'static str,
        /// A dynamic profile's deck-level and per-card failures.
        #[serde(skip_serializing_if = "Option::is_none")]
        inspection: Option<DeckInspection>,
    },
}
fn rejected(reason: &'static str, detail: &'static str) -> AdmissionResponse {
    AdmissionResponse::Rejected {
        version: 1,
        reason,
        detail,
    }
}
fn seat_rejected(detail: &'static str) -> SeatAnswer {
    SeatAnswer::Rejected {
        detail,
        inspection: None,
    }
}
/// Unique rows, no more than a player's cards, and distinct commanders among
/// them. How many of each is the format's to say.
fn unique_rows(deck: &Decklist) -> bool {
    let unique = deck
        .cards
        .iter()
        .map(|row| &row.oracle_id)
        .collect::<std::collections::BTreeSet<_>>();
    let commanders = deck
        .commanders
        .iter()
        .collect::<std::collections::BTreeSet<_>>();
    deck.cards.len() <= mtg_core::OWNED_LIMIT
        && unique.len() == deck.cards.len()
        && commanders.len() == deck.commanders.len()
        && commanders.is_subset(&unique)
}
fn answered(request: AdmissionRequest, seats: Vec<SeatAnswer>) -> AdmissionResponse {
    AdmissionResponse::Answered {
        version: 1,
        profile: request.profile,
        engine_build_id: request.engine_build_id,
        server_build_id: request.server_build_id,
        catalog_sha256: request.catalog_sha256,
        seats,
    }
}
pub fn admit(request: AdmissionRequest) -> AdmissionResponse {
    admit_with_artifact(request, None)
}
pub fn admit_with_artifact(
    request: AdmissionRequest,
    preloaded: Option<&BulkArtifact>,
) -> AdmissionResponse {
    if request.version != 1 || request.operation != "admit" {
        return rejected("identity", "unsupported admission protocol");
    }
    if request.profile == HOSTED_DYNAMIC_PROFILE {
        return admit_dynamic(request, preloaded);
    }
    if request.format != FormatId::of_fixed_profiles() {
        return rejected("profile", "profile has no decks of this format");
    }
    let Some(profile) = match_profile(&request.profile) else {
        return rejected("profile", "unknown profile");
    };
    if request.engine_build_id != crate::ENGINE_BUILD.id
        || request.server_build_id != *crate::SERVER_BUILD_ID
        || request.catalog_sha256 != profile.catalog_sha256
    {
        return rejected("identity", "producer or catalog identity differs");
    }
    if profile
        .require_feature(profile.catalog(), Feature::Hosting)
        .is_err()
    {
        return rejected("profile", "profile is not reviewed for hosting");
    }
    // Each seat is checked in seat 0 of the profile's pod. Zero is only a
    // deterministic validation witness: it never provisions a game, and no
    // resulting private pod digest is exported.
    let seats = request
        .decks
        .iter()
        .map(|seat| {
            let deck = Decklist {
                commanders: seat.commanders.clone(),
                cards: seat.cards.clone(),
            };
            if seat.fill {
                return seat_rejected("only the dynamic profile fills a deck");
            }
            if !seat.sideboard.is_empty() {
                return seat_rejected("only the dynamic profile takes a sideboard");
            }
            if !unique_rows(&deck) {
                return seat_rejected(
                    "deck entries must use unique Oracle IDs and hold their commanders",
                );
            }
            let mut config = MatchConfig::for_profile(&request.profile, [0; 32], PlayerId(0))
                .expect("looked-up profile");
            config.decks[0] = deck;
            match validate_pod(profile.catalog(), &config) {
                Ok(pod) => SeatAnswer::Admitted {
                    deck: pod.normalized_config().decks[0].clone(),
                    sideboard: Vec::new(),
                },
                Err(_) => seat_rejected("deck is not admitted by the exact hosted profile"),
            }
        })
        .collect();
    answered(request, seats)
}
/// The bulk catalog shipped with this server, when the request names it and
/// this build (`[engine, server, catalog]`). An operational failure is
/// `unavailable`, never a verdict on a deck or board.
fn bulk_catalog<'a>(
    identity: [&str; 3],
    preloaded: Option<&'a BulkArtifact>,
) -> Result<Loaded<'a>, Box<AdmissionResponse>> {
    let refuse = |reason, detail| Err(Box::new(rejected(reason, detail)));
    let Some((directory, catalog_sha256)) = crate::bulk::directory()
        .and_then(|d| Ok((crate::bulk::manifest_sha256(&d)?, d)))
        .map(|(sha256, d)| (d, sha256))
        .ok()
    else {
        return refuse("unavailable", "bulk catalog unavailable");
    };
    if identity
        != [
            crate::ENGINE_BUILD.id,
            &crate::SERVER_BUILD_ID,
            &catalog_sha256,
        ]
    {
        return refuse("identity", "producer or catalog identity differs");
    }
    match preloaded {
        Some(artifact) if artifact.manifest_sha256() == catalog_sha256 => {
            Ok(Loaded::Resident(artifact))
        }
        Some(_) => refuse("unavailable", "bulk catalog is invalid or changed"),
        None => match crate::bulk::load(&directory, Some(&catalog_sha256)) {
            Ok(artifact) => Ok(Loaded::Now(Box::new(artifact))),
            Err(_) => refuse("unavailable", "bulk catalog is invalid or changed"),
        },
    }
}
enum Loaded<'a> {
    Resident(&'a BulkArtifact),
    Now(Box<BulkArtifact>),
}
impl std::ops::Deref for Loaded<'_> {
    type Target = BulkArtifact;
    fn deref(&self) -> &BulkArtifact {
        match self {
            Self::Resident(artifact) => artifact,
            Self::Now(artifact) => artifact,
        }
    }
}
/// Every reason a board can't start a game on this server.
pub fn check_board(
    request: CheckBoardRequest,
    preloaded: Option<&BulkArtifact>,
) -> AdmissionResponse {
    if request.version != 1 || request.operation != "check_board" {
        return rejected("identity", "unsupported admission protocol");
    }
    if request.profile != HOSTED_DYNAMIC_PROFILE {
        return rejected("profile", "only the dynamic profile starts from a board");
    }
    // Rejections never repeat the board: it holds hidden cards.
    let Ok(board) = serde_json::from_value::<BoardStart>(request.board) else {
        return rejected("board", "not a board");
    };
    if !bounded(&board) {
        return rejected("board", "board exceeds bound");
    }
    let identity = [
        &*request.engine_build_id,
        &request.server_build_id,
        &request.catalog_sha256,
    ];
    let artifact = match bulk_catalog(identity, preloaded) {
        Ok(loaded) => loaded,
        Err(rejection) => return *rejection,
    };
    let Ok(refusals) = inspect_board(&artifact, &board, Some(crate::bulk::card_names)) else {
        return rejected("unavailable", "board inspection failed");
    };
    // A reply past the caller's own bound would cost it this process.
    if !serde_json::to_vec(&refusals).is_ok_and(|bytes| bytes.len() <= MAX_REFUSAL_BYTES) {
        return rejected("board", "too many refusals");
    }
    AdmissionResponse::Checked {
        version: 1,
        profile: request.profile,
        engine_build_id: request.engine_build_id,
        server_build_id: request.server_build_id,
        catalog_sha256: request.catalog_sha256,
        refusals,
    }
}
/// Answers one `admit` or `check_board` line; `Err` for anything else.
pub(crate) fn answer(
    operation: &str,
    line: &str,
    preloaded: Option<&BulkArtifact>,
) -> Result<AdmissionResponse, String> {
    match operation {
        "admit" if line.len() <= MAX_REQUEST_BYTES => {
            crate::codec::exact(line).map(|request| admit_with_artifact(request, preloaded))
        }
        "check_board" => crate::codec::exact(line).map(|request| check_board(request, preloaded)),
        _ => Err("invalid admission request".into()),
    }
}
/// Any deck of the request's format whose every card executes, checked against
/// the bulk catalog shipped with this server; a rejection lists every failing card.
fn admit_dynamic(request: AdmissionRequest, preloaded: Option<&BulkArtifact>) -> AdmissionResponse {
    let identity = [
        &*request.engine_build_id,
        &request.server_build_id,
        &request.catalog_sha256,
    ];
    let loaded = match bulk_catalog(identity, preloaded) {
        Ok(loaded) => loaded,
        Err(rejection) => return *rejection,
    };
    let artifact = &*loaded;
    let format = request.format;
    if !format.players.seats(request.decks.len()) {
        return rejected("format", "the format is not for this many players");
    }
    let mut piles: Vec<_> = request
        .decks
        .iter()
        .map(|seat| {
            (
                Decklist {
                    commanders: seat.commanders.clone(),
                    cards: seat.cards.clone(),
                },
                seat.sideboard.clone(),
            )
        })
        .collect();
    let conflicts = |piles: &[(Decklist, Vec<DeckEntry>)]| {
        let rows: Vec<_> = piles
            .iter()
            .flat_map(|(deck, side)| crate::bulk::rows(deck, side))
            .collect();
        mtg_core::outside_with_sideboard(artifact, rows.iter())
    };
    // Never fill away a registration conflict. The same table-wide issue
    // goes to everyone, without identifying a seat, a card or a pile.
    let mut conflict = conflicts(&piles);
    if !conflict {
        for (seat, (deck, side)) in request.decks.iter().zip(&mut piles) {
            if seat.fill
                && unique_rows(deck)
                && crate::bulk::fill(artifact, format, deck, side).is_err()
            {
                return rejected("unavailable", "basic lands unavailable");
            }
        }
        conflict = conflicts(&piles);
    }
    let mut seats = Vec::new();
    for (mut deck, mut sideboard) in piles {
        if conflict {
            seats.push(SeatAnswer::Rejected {
                detail: "outside cards require empty sideboards",
                inspection: Some(DeckInspection {
                    deck_issues: vec![mtg_core::DeckGapCode::OutsideWithSideboard],
                    ..Default::default()
                }),
            });
            continue;
        }
        if !unique_rows(&deck) {
            seats.push(seat_rejected(
                "deck entries must use unique Oracle IDs and hold their commanders",
            ));
            continue;
        }
        let inspection =
            inspect_dynamic_deck(artifact, format, &crate::bulk::rows(&deck, &sideboard));
        seats.push(if inspection.admissible() {
            for pile in [&mut deck.cards, &mut sideboard] {
                pile.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
            }
            SeatAnswer::Admitted { deck, sideboard }
        } else {
            SeatAnswer::Rejected {
                detail: "deck has cards or rules the engine cannot play yet",
                inspection: Some(inspection),
            }
        });
    }
    answered(request, seats)
}
/// The Oracle IDs whose cards execute, for the site. It knows which are legal where.
pub fn playable() -> Result<(), Box<dyn std::error::Error>> {
    let directory = crate::bulk::directory()?;
    let catalog_sha256 = crate::bulk::manifest_sha256(&directory)?;
    let artifact = crate::bulk::load(&directory, Some(&catalog_sha256))?;
    println!(
        "{}",
        serde_json::json!({
            "profile": HOSTED_DYNAMIC_PROFILE,
            "catalog_sha256": catalog_sha256,
            "oracle_ids": mtg_core::playable_oracle_ids(&artifact),
        })
    );
    Ok(())
}
#[derive(Deserialize)]
pub(crate) struct OpPeek {
    pub operation: String,
}
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(MAX_BOARD_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BOARD_REQUEST_BYTES {
        return Err("admission input exceeds bound".into());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| "invalid admission encoding")?;
    // Duplicate-aware and strict, including nested fields/count spellings.
    let response = serde_json::from_str::<OpPeek>(text)
        .map_err(|_| String::new())
        .and_then(|peek| answer(&peek.operation, text, None))
        .map_err(|_| "invalid admission request")?;
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(&serde_json::to_vec(&response)?)?;
    stdout.write_all(b"\n")?;
    Ok(())
}
