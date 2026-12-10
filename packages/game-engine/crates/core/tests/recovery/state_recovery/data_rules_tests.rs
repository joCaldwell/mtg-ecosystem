//! Private catalog-domain regressions for match profiles.
use super::*;

#[test]
fn profile_data_features_and_default_pods_are_strict() {
    for p in MATCH_PROFILES.iter() {
        let cat = p.catalog();
        let cfg = MatchConfig::for_profile(&p.name, [0; 32], PlayerId(0)).unwrap();
        validate_pod(cat, &cfg).unwrap();
        p.validate_requested_features(cat).unwrap();
        let base = serde_json::to_value(p).unwrap();
        let (mut r1, mut r2) = (base.clone(), base.clone());
        r1["commander_policy"]["color_identity"] = "ignore".into();
        r2["unexpected"] = true.into();
        assert!(strict_read::<MatchProfile>(&r1.to_string()).is_err());
        assert!(strict_read::<MatchProfile>(&r2.to_string()).is_err());
        if p.search || p.hosted {
            let mut ren = base;
            ren["name"] = "renamed-reviewed-probe".into();
            let raw_cat = canonical(cat).unwrap();
            MatchProfile::load(&ren.to_string(), &raw_cat, &p.banned_list_raw).unwrap();
        }
    }
}

#[test]
fn build_profile_loader_rejects_malformed_data_and_out_of_range_layouts() {
    let p = &MATCH_PROFILES[0];
    let cat = canonical(p.catalog()).unwrap();
    let cases = serde_json::json!([
        ["completion", {"rotate": true, "homogeneous_seats": [0, 4]}],
        ["search", "yes"], ["decks", []], ["unexpected", true]
    ]);
    for row in cases.as_array().unwrap() {
        let mut raw = serde_json::to_value(p).unwrap();
        raw[row[0].as_str().unwrap()] = row[1].clone();
        let res = MatchProfile::load(&raw.to_string(), &cat, &p.banned_list_raw);
        assert!(matches!(res, Err(ProfileError::InvalidProfile { .. })));
    }
}
