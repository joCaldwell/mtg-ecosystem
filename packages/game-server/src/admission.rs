//! Read-only, exact-build admission bridge for the product coordinator.
//! This command creates no registry, seed, seat, credential or consumer.
use mtg_core::{
    DeckEntry, DeckInspection, Decklist, Feature, HOSTED_DYNAMIC_PROFILE, MatchConfig, PlayerId,
    inspect_dynamic_deck, match_profile, validate_pod,
};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

pub const MAX_ADMISSION_BYTES: usize = 65_536;
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdmissionRequest {
    pub version: u32,
    pub operation: String,
    pub profile: String,
    pub engine_build_id: String,
    pub server_build_id: String,
    pub catalog_sha256: String,
    /// The pod's decks, seat 0 (the human's) first.
    pub decks: [SeatDeck; 4],
}
/// `fill`: a bot's precon, whose unplayable cards become basic lands
/// (`bulk::fill`); the dynamic profile only.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatDeck {
    pub commanders: Vec<String>,
    pub cards: Vec<DeckEntry>,
    pub fill: bool,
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
/// Unique rows, and one or two distinct commanders each among them.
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
    deck.cards.len() <= 100
        && unique.len() == deck.cards.len()
        && (1..=2).contains(&deck.commanders.len())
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
    preloaded: Option<&mtg_contracts::bulk_catalog::BulkArtifact>,
) -> AdmissionResponse {
    if request.version != 1 || request.operation != "admit" {
        return rejected("identity", "unsupported admission protocol");
    }
    if request.profile == HOSTED_DYNAMIC_PROFILE {
        return admit_dynamic(request, preloaded);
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
                },
                Err(_) => seat_rejected("deck is not admitted by the exact hosted profile"),
            }
        })
        .collect();
    answered(request, seats)
}
/// Any Commander deck whose every card executes, checked against the bulk
/// catalog shipped with this server; a rejection lists every failing card.
fn admit_dynamic(
    request: AdmissionRequest,
    preloaded: Option<&mtg_contracts::bulk_catalog::BulkArtifact>,
) -> AdmissionResponse {
    // An operational failure is `unavailable`, never a verdict on a deck.
    let Ok(directory) = crate::bulk::directory() else {
        return rejected("unavailable", "bulk catalog unavailable");
    };
    let Ok(catalog_sha256) = crate::bulk::manifest_sha256(&directory) else {
        return rejected("unavailable", "bulk catalog unavailable");
    };
    if request.engine_build_id != crate::ENGINE_BUILD.id
        || request.server_build_id != *crate::SERVER_BUILD_ID
        || request.catalog_sha256 != catalog_sha256
    {
        return rejected("identity", "producer or catalog identity differs");
    }
    let loaded;
    let artifact = match preloaded {
        Some(artifact) if artifact.manifest_sha256() == catalog_sha256 => artifact,
        Some(_) => return rejected("unavailable", "bulk catalog is invalid or changed"),
        None => {
            let Ok(a) = crate::bulk::load(&directory, Some(&catalog_sha256)) else {
                return rejected("unavailable", "bulk catalog is invalid or changed");
            };
            loaded = a;
            &loaded
        }
    };
    let mut seats = Vec::new();
    for seat in &request.decks {
        let mut deck = Decklist {
            commanders: seat.commanders.clone(),
            cards: seat.cards.clone(),
        };
        if !unique_rows(&deck) {
            seats.push(seat_rejected(
                "deck entries must use unique Oracle IDs and hold their commanders",
            ));
            continue;
        }
        if seat.fill && crate::bulk::fill(artifact, &mut deck).is_err() {
            return rejected(
                "unavailable",
                "Commander ban policy or basic lands unavailable",
            );
        }
        let Ok(inspection) = inspect_dynamic_deck(artifact, &crate::bulk::rows(&deck)) else {
            return rejected("unavailable", "Commander ban policy is invalid");
        };
        seats.push(if inspection.admissible() {
            deck.cards.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
            SeatAnswer::Admitted { deck }
        } else {
            SeatAnswer::Rejected {
                detail: "deck has cards or rules the engine cannot play yet",
                inspection: Some(inspection),
            }
        });
    }
    answered(request, seats)
}
/// The Oracle IDs a deck may hold under the dynamic profile, for the site.
pub fn playable() -> Result<(), Box<dyn std::error::Error>> {
    let directory = crate::bulk::directory()?;
    let catalog_sha256 = crate::bulk::manifest_sha256(&directory)?;
    let artifact = crate::bulk::load(&directory, Some(&catalog_sha256))?;
    println!(
        "{}",
        serde_json::json!({
            "profile": HOSTED_DYNAMIC_PROFILE,
            "catalog_sha256": catalog_sha256,
            "oracle_ids": mtg_core::playable_oracle_ids(&artifact)?,
        })
    );
    Ok(())
}
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(MAX_ADMISSION_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_ADMISSION_BYTES {
        return Err("admission input exceeds bound".into());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| "invalid admission encoding")?;
    // Duplicate-aware and strict, including nested fields/count spellings.
    let request: AdmissionRequest =
        crate::codec::exact(text).map_err(|_| "invalid admission request")?;
    let response = serde_json::to_vec(&admit(request))?;
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(&response)?;
    stdout.write_all(b"\n")?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn request(profile: &str) -> AdmissionRequest {
        let p = match_profile(profile).unwrap();
        AdmissionRequest {
            version: 1,
            operation: "admit".into(),
            profile: profile.into(),
            engine_build_id: crate::ENGINE_BUILD.id.into(),
            server_build_id: crate::SERVER_BUILD_ID.clone(),
            catalog_sha256: p.catalog_sha256.clone(),
            decks: p.decks.clone().map(|deck| SeatDeck {
                commanders: deck.commanders,
                cards: deck.cards,
                fill: false,
            }),
        }
    }
    fn verdicts(response: AdmissionResponse) -> Option<Vec<bool>> {
        match response {
            AdmissionResponse::Answered { seats, .. } => Some(
                seats
                    .iter()
                    .map(|seat| matches!(seat, SeatAnswer::Admitted { .. }))
                    .collect(),
            ),
            AdmissionResponse::Rejected { .. } => None,
        }
    }
    #[test]
    fn exact_hosted_decks_and_identity_fences() {
        let profile = "commander-foundations-v1";
        assert_eq!(verdicts(admit(request(profile))), Some(vec![true; 4]));
        let mut changed = request(profile);
        changed.engine_build_id.push('0');
        assert_eq!(verdicts(admit(changed)), None);
        let mut changed = request(profile);
        changed.decks[1].cards[0].count = 0;
        changed.decks[2].commanders = vec!["unknown".into()];
        assert_eq!(
            verdicts(admit(changed)),
            Some(vec![true, false, false, true])
        );
    }
}
