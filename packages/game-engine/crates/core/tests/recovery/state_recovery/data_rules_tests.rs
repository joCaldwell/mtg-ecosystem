//! Private catalog-domain regressions; no widened public admission is claimed.
use super::*;

#[test]
fn profile_data_is_strict_and_every_default_pod_is_admitted() {
    for profile in MATCH_PROFILES.iter() {
        validate_pod(
            profile.catalog(),
            &MatchConfig::for_profile(&profile.name, [0; 32], PlayerId(0)).unwrap(),
        )
        .unwrap();
        let mut raw = serde_json::to_value(profile).unwrap();
        raw["commander_policy"]["eligibility"] = "any_card".into();
        assert!(strict_read::<MatchProfile>(&raw.to_string()).is_err());
        raw = serde_json::to_value(profile).unwrap();
        raw["commander_policy"]["color_identity"] = "ignore".into();
        assert!(strict_read::<MatchProfile>(&raw.to_string()).is_err());
        raw = serde_json::to_value(profile).unwrap();
        raw["unexpected"] = true.into();
        assert!(strict_read::<MatchProfile>(&raw.to_string()).is_err());
    }
}

#[test]
fn feature_requests_reject_unreviewed_mechanics_and_ignore_profile_names() {
    for p in MATCH_PROFILES.iter() {
        p.validate_requested_features(p.catalog()).unwrap();
        if p.search || p.hosted {
            let mut raw = serde_json::to_value(p).unwrap();
            raw["name"] = "renamed-reviewed-probe".into();
            MatchProfile::load(
                &raw.to_string(),
                &canonical(p.catalog()).unwrap(),
                &p.banned_list_raw,
            )
            .unwrap();
        }
    }
}

#[test]
fn build_profile_loader_rejects_malformed_data_and_out_of_range_layouts() {
    let p = &MATCH_PROFILES[0];
    for (field, value) in [
        (
            "completion",
            serde_json::json!({"rotate": true, "homogeneous_seats": [0, 4]}),
        ),
        ("search", serde_json::json!("yes")),
        ("decks", serde_json::json!([])),
        ("unexpected", serde_json::json!(true)),
    ] {
        let mut raw = serde_json::to_value(p).unwrap();
        raw[field] = value;
        assert!(matches!(
            MatchProfile::load(
                &raw.to_string(),
                &canonical(p.catalog()).unwrap(),
                &p.banned_list_raw
            ),
            Err(ProfileError::InvalidProfile { .. })
        ));
    }
}
