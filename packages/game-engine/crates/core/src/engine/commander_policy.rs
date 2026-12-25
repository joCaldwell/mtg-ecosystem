//! The digest of what a match is admitted under: a reviewed profile's dated ban
//! list, or for the dynamic profile its format's row and execution tier.
use super::match_profile;
use mtg_contracts::format::FormatId;
pub fn policy_digest(profile: &str, format: FormatId) -> Result<String, String> {
    if profile == super::HOSTED_DYNAMIC_PROFILE {
        return super::dynamic_admission::dynamic_policy_digest(format);
    }
    match_profile(profile)
        .map(|p| p.policy_digest())
        .ok_or_else(|| "unknown match profile".into())
}
