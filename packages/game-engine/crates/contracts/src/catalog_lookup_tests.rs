use mtg_contracts::*;

#[test]
fn catalog_lookup_matches_linear_reference_without_mutating_catalog() {
    for raw in [
        include_str!("../../../tests/fixtures/expected-ir.json"),
        include_str!("../../../tests/fixtures/expected-match-ir.json"),
    ] {
        let catalog = Catalog::read(raw).unwrap();
        let before = canonical(&catalog).unwrap();
        for query in [String::new(), "~after".into()].into_iter().chain(
            catalog
                .definitions
                .iter()
                .flat_map(|d| [d.oracle_id.clone(), format!("{}\0", d.oracle_id)]),
        ) {
            let expected = catalog.definitions.iter().find(|d| d.oracle_id == query);
            let actual = catalog.definition_by_oracle_id(&query);
            assert_eq!(actual, expected, "{query:?}");
            if let (Some(a), Some(e)) = (actual, expected) {
                assert!(std::ptr::eq(a, e));
            }
        }
        assert_eq!(canonical(&catalog).unwrap(), before);
    }
}
