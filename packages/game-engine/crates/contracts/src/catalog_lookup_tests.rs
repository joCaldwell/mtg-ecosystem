//! Catalog lookup must preserve the reviewed linear lookup's identity and bytes.
use super::*;

fn catalogs() -> impl Iterator<Item = Catalog> {
    [
        include_str!("../../../tests/fixtures/expected-ir.json"),
        include_str!("../../../tests/fixtures/expected-action-ir.json"),
        include_str!("../../../tests/fixtures/expected-match-ir.json"),
    ]
    .into_iter()
    .map(|raw| Catalog::read(raw).unwrap())
}

#[test]
fn catalog_lookup_matches_linear_reference_without_mutating_catalog() {
    for catalog in catalogs() {
        let before = canonical(&catalog).unwrap();
        let mut queries = vec![String::new(), "~after-all-oracle-ids".into()];
        for definition in &catalog.definitions {
            queries.push(definition.oracle_id.clone());
            // Probe the insertion position just after each existing identity.
            queries.push(format!("{}\0", definition.oracle_id));
        }
        for query in queries {
            let expected = catalog
                .definitions
                .iter()
                .find(|definition| definition.oracle_id == query);
            let actual = catalog.definition_by_oracle_id(&query);
            assert_eq!(actual, expected, "Oracle identity {query:?}");
            if let (Some(actual), Some(expected)) = (actual, expected) {
                assert!(std::ptr::eq(actual, expected));
            }
        }
        assert_eq!(canonical(&catalog).unwrap(), before);
    }
}
