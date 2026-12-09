//! Independent array-oracle serialization checks for PermittedHistory.
use super::*;
use serde_json::json;

#[test]
fn permitted_history_array_oracle_and_strict_decoder() {
    let rich = rich_view();
    for n in [0, 1, 75] {
        let mut old = vec![rich.clone(); n];
        for (i, v) in old.iter_mut().enumerate() {
            (v.viewer, v.turn.number) = (PlayerId((i % 4) as u8), i as u64 + 1);
            if i % 3 == 0 {
                v.objects.push(v.objects[0].clone());
            } else if i % 3 == 1 {
                v.objects.reverse();
            }
        }
        let h = PermittedHistory::from_views(old.clone());
        assert_eq!((h.len(), h.is_empty()), (old.len(), old.is_empty()));
        let (s1, s2) = (
            serde_json::to_string(&h).unwrap(),
            serde_json::to_string(&old).unwrap(),
        );
        let (c1, c2) = (canonical(&h).unwrap(), canonical(&old).unwrap());
        assert_eq!((s1, c1), (s2, c2.clone()));
        assert_eq!(h.iter().collect::<Vec<_>>(), old);
        let rev: Vec<_> = old.iter().rev().cloned().collect();
        assert_eq!(h.iter().rev().collect::<Vec<_>>(), rev);
        assert!(h.get(n).is_none());
        let cold: PermittedHistory = strict_read(&c2).unwrap();
        assert_eq!((&cold, format!("{cold:?}")), (&h, format!("{h:?}")));
        let clone = h.clone();
        if let Some(mut ret) = h.get(0) {
            ret.objects[0].oracle_id.push_str("independent edit");
            ret.objects.clear();
            assert_eq!((h.get(0).unwrap(), &clone), (old[0].clone(), &h));
        }
    }

    let old = vec![rich];
    let good = canonical(&old).unwrap();
    let (mut b1, mut b2): (serde_json::Value, serde_json::Value) = (j(&good), j(&good));
    (b1[0]["cache"], b2[0]["objects"][0]["alias"]) = (true.into(), 1.into());
    let bads = [
        b1.to_string(),
        b2.to_string(),
        format!("{{\"history\":{good}}}"),
        format!("{good} null"),
        good.replacen("\"viewer\":0", "\"viewer\":0,\"viewer\":0", 1),
    ];
    for bad in bads {
        assert!(strict_read::<PermittedHistory>(&bad).is_err(), "{bad}");
    }
    let base = PermittedHistory::from_views(old);
    let alts = json!([
        ["setup", null],
        ["effects", []],
        ["combat", []],
        ["active", 1],
        ["priority", 1],
        ["commanders", []],
        ["stack", []]
    ]);
    for row in alts.as_array().unwrap() {
        let f = row[0].as_str().unwrap();
        let mut ch: serde_json::Value = j(&good);
        assert_ne!(ch[0][f], row[1]);
        ch[0][f] = row[1].clone();
        assert_ne!(
            strict_read::<PermittedHistory>(&ch.to_string()).unwrap(),
            base,
            "{f}"
        );
    }
}
