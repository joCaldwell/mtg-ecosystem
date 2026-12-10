//! Commander policy is selected by each profile's dated data reference.
use super::match_profile;
pub fn policy_digest(profile: &str) -> Result<String, String> {
    if profile == super::HOSTED_DYNAMIC_PROFILE {
        return super::dynamic_admission::policy().map(|p| p.digest.clone());
    }
    match_profile(profile)
        .map(|p| p.policy_digest())
        .ok_or_else(|| "unknown match profile".into())
}
#[cfg(test)]
mod tests {
    use crate::engine::match_admission::BANNED_LISTS;
    use mtg_contracts::sha256;

    #[test]
    fn all_named_ban_ids_are_bound_to_complete_authentic_source_records() {
        #[derive(serde::Deserialize)]
        struct Raw {
            source: Box<serde_json::value::RawValue>,
        }
        for raw in BANNED_LISTS {
            let p: serde_json::Value = mtg_contracts::strict_read(raw).unwrap();
            assert!(
                p["html_sha256"].as_str().unwrap().len() == 64
                    && p["url"].as_str().unwrap().starts_with("https://")
            );
            let bans = p["named_bans"].as_array().unwrap();
            assert!(!bans.is_empty() && p["categories"]["lutri"] == "companion_only");
            for it in bans {
                let (id, name, rj) = (
                    it["oracle_id"].as_str().unwrap(),
                    it["name"].as_str().unwrap(),
                    it["record_json"].as_str().unwrap(),
                );
                assert_eq!(sha256(rj.as_bytes()), it["record_sha256"]);
                let rec: serde_json::Value = mtg_contracts::strict_read(rj).unwrap();
                let src: Raw = serde_json::from_str(rj).unwrap();
                assert!(
                    sha256(src.source.get().as_bytes()) == it["source_sha256"]
                        && rec["oracleIdentity"] == id
                );
                assert!(
                    rec["sourceSha256"] == it["source_sha256"]
                        && rec["sourceIndex"] == it["source_index"]
                );
                assert!(
                    rec["source"]["name"] == name
                        || rec["source"]["card_faces"]
                            .as_array()
                            .is_some_and(|fs| fs.iter().any(|f| f["name"] == name))
                );
            }
        }
    }
}
