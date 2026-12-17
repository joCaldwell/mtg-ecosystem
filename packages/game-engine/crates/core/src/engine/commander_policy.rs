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
