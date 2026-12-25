//! Host-only capability material. Persist verifier hashes; plaintext is returned
//! once to the operator and is never a Debug value or a public manifest field.
use mtg_contracts::{canonical, sha256};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialHashes {
    pub match_id: String,
    pub seats: mtg_core::Seats<Option<[u8; 32]>>,
    pub operator: [u8; 32],
}
#[derive(Serialize)]
pub struct IssuedCapabilities {
    pub seats: mtg_core::Seats<String>,
    pub operator: String,
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn valid_secret(secret: &str) -> bool {
    secret.len() == 64
        && secret
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn verifier(match_id: &str, purpose: &str, secret: &str) -> [u8; 32] {
    let hex = sha256(
        canonical(&("capability-v1", match_id, purpose, secret))
            .expect("fixed string tuple")
            .as_bytes(),
    );
    std::array::from_fn(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).expect("SHA256 hex"))
}
/// The bearer of a person who came back to `seat` for the `grant`th time. Only
/// the match's operator secret leads to it, never a bearer the seat had before.
pub(crate) fn granted(
    match_id: &str,
    operator: &str,
    seat: u8,
    grant: u32,
) -> Result<String, String> {
    let named = canonical(&("seat-grant-v1", match_id, operator, seat, grant))?;
    Ok(sha256(named.as_bytes()))
}
fn secret() -> Result<String, String> {
    // OS randomness belongs in hosting, never the deterministic rules core.
    // https://docs.rs/getrandom/0.4.3/getrandom/fn.fill.html
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "capability randomness unavailable")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
impl CredentialHashes {
    /// Capabilities for each seat of one match and for its operator.
    pub fn issue(
        match_id: &str,
        seating: mtg_core::Seating,
    ) -> Result<(Self, IssuedCapabilities), String> {
        if !valid_id(match_id) {
            return Err("invalid match identifier".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut issued = IssuedCapabilities {
            seats: seating.seats(|_| String::new()),
            operator: String::new(),
        };
        for slot in issued
            .seats
            .iter_mut()
            .chain(std::iter::once(&mut issued.operator))
        {
            for _ in 0..16 {
                let candidate = secret()?;
                if seen.insert(candidate.clone()) {
                    *slot = candidate;
                    break;
                }
            }
            if slot.is_empty() {
                return Err("capability uniqueness unavailable".into());
            }
        }
        let hashes = Self {
            match_id: match_id.into(),
            seats: issued
                .seats
                .map_ref(|seat| Some(verifier(match_id, "seat", seat))),
            operator: verifier(match_id, "operator", &issued.operator),
        };
        Ok((hashes, issued))
    }
    pub fn authenticate_seat(&self, bearer: &str) -> Option<u8> {
        if !valid_secret(bearer) {
            return None;
        }
        let candidate = verifier(&self.match_id, "seat", bearer);
        let mut found = None;
        for (seat, stored) in self.seats.iter().enumerate() {
            let matches = bool::from(candidate.ct_eq(&stored.unwrap_or([0; 32])));
            if matches && stored.is_some() {
                if found.is_some() {
                    return None;
                }
                found = Some(seat as u8);
            }
        }
        found
    }
    /// Makes `bearer` the one bearer of `seat`.
    pub(crate) fn admit(&mut self, seat: u8, bearer: &str) -> Result<(), String> {
        let next = verifier(&self.match_id, "seat", bearer);
        *(self.seats.get_mut(usize::from(seat))).ok_or("invalid seat")? = Some(next);
        Ok(())
    }
    pub fn authenticate_operator(&self, bearer: &str) -> bool {
        valid_secret(bearer)
            && bool::from(verifier(&self.match_id, "operator", bearer).ct_eq(&self.operator))
    }
    pub fn revoke(&mut self, seat: u8) -> Result<(), String> {
        let slot = self
            .seats
            .get_mut(usize::from(seat))
            .ok_or("invalid seat")?;
        *slot = None;
        Ok(())
    }
    pub fn rotate(&self, seat: u8) -> Result<(Self, String), String> {
        self.rotate_with(seat, secret)
    }
    fn rotate_with(
        &self,
        seat: u8,
        mut draw: impl FnMut() -> Result<String, String>,
    ) -> Result<(Self, String), String> {
        if usize::from(seat) >= self.seats.len() {
            return Err("invalid seat".into());
        }
        for _ in 0..16 {
            let token = draw()?;
            if !valid_secret(&token) {
                return Err("invalid capability material".into());
            }
            let candidate = verifier(&self.match_id, "seat", &token);
            let occupied = self
                .seats
                .iter()
                .flatten()
                .any(|hash| bool::from(candidate.ct_eq(hash)))
                || self.authenticate_operator(&token);
            if occupied {
                continue;
            }
            let mut next = self.clone();
            next.seats[usize::from(seat)] = Some(candidate);
            return Ok((next, token));
        }
        Err("capability uniqueness unavailable".into())
    }
}
