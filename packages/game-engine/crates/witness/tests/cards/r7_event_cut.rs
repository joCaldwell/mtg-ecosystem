//! Committed event alternatives and grouped events from the R7-4 cut.
//! CR 509.3a, 509.3d, 603.2c, 603.6a, 122.6.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{EventGroupBy, EventPattern};

macro_rules! frozen {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../tests/fixtures/phase1-r7/1e77a2cb5ce30388f5497b3c179642728ef0c75a2e6baaf48ee83b99686b9e42/",
            $id,
            ".json"
        ))
    };
}

fn lowered(name: &str, raw: &str) -> Box<mtg_contracts::Definition> {
    let result = mtg_witness::compile_pinned(raw);
    let CompileResult::Lowered { definition } = result else {
        panic!("{name} must lower: {result:?}");
    };
    assert_eq!(definition.name, name);
    definition
}

#[test]
fn grouped_events_lower_from_unrelated_printed_sources() {
    for (name, raw) in [
        (
            "Thopter Spy Network",
            frozen!("49be65fd-3755-410d-b0dc-2e5861ea2552"),
        ),
        (
            "Keeper of Fables",
            frozen!("c8ca3116-e0f0-4e27-aa0f-99ed85927040"),
        ),
        (
            "Professional Face-Breaker",
            frozen!("04152e7a-969c-4858-841b-0a569a9fc1bf"),
        ),
    ] {
        assert!(lowered(name, raw).triggered.iter().any(|ability| matches!(
            ability.condition.pattern(),
            EventPattern::Grouped { pattern, by: EventGroupBy::Recipient }
                if matches!(**pattern, EventPattern::DealsDamage { combat: true, .. })
        )));
    }
    let calgar = lowered(
        "Marneus Calgar",
        frozen!("f6479f7e-01f4-49f1-a444-04bf38934f6b"),
    );
    assert!(calgar.triggered.iter().any(|ability| matches!(
        ability.condition.pattern(),
        EventPattern::Grouped { pattern, by: EventGroupBy::Event }
            if matches!(**pattern, EventPattern::Enters { .. })
    )));
}

#[test]
fn printed_blocking_alternatives_stop_at_an_ambiguous_body_referent() {
    let result = mtg_witness::compile_pinned(frozen!("d40fd63b-f55d-49f6-b4e5-a8d00f22e8e1"));
    assert!(
        matches!(&result, CompileResult::Unsupported { path, reason }
            if path == "account" && reason == "account:ref:ambiguous"),
        "Ashmouth Hound should stop at its body referent: {result:?}"
    );
}

#[test]
fn counter_threshold_card_stops_at_its_unimplemented_body() {
    let result = mtg_witness::compile_pinned(frozen!("c68faebc-b2cd-461b-b93e-e1fcd4816810"));
    assert!(
        matches!(&result, CompileResult::Unsupported { path, reason }
            if path == "account" && reason == "account:printed:recipient:/effects/0/steps/1"),
        "Midnight Clock should stop at its shuffle body: {result:?}"
    );
}
