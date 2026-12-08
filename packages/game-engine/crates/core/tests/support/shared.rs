use mtg_contracts::Catalog;
use std::sync::OnceLock;

pub fn catalog() -> &'static Catalog {
    static MATCH: OnceLock<Catalog> = OnceLock::new();
    MATCH.get_or_init(|| {
        Catalog::read(include_str!(
            "../../../../tests/fixtures/expected-match-ir.json"
        ))
        .unwrap()
    })
}
