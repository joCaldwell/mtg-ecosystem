//! Batch 2 of the R7 grammar cut: each newly parsed witness row either lowers
//! whole or stops at a located Rust rejection, never a silent partial lowering.
use mtg_compiler::CompileResult;

macro_rules! frozen {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../tests/fixtures/phase1-r7/27397f31e793801f18cf4354e1a0aca53d75aaa8ffaa7bd9c635b104cb9ab3f8/",
            $id,
            ".json"
        ))
    };
}

/// Each batch 2 production's witness row and the exact place Rust stops.
/// These rows move from read to elaborate; lowering them is lanes 1 and 3.
const REJECTED: [(&str, &str, &str); 8] = [
    // Narset, Parter of Veils: the per-turn draw limit (CR 121.1).
    (
        frozen!("ab26fbe2-e808-48b9-8d0d-3fbb6c3d554f"),
        "static",
        "static:player-rule:draw_limit",
    ),
    // Triumphant Chomp: 2 or the greatest power, whichever is greater.
    (
        frozen!("d417f574-38a4-405c-83bb-49c5cf542648"),
        "account",
        "account:vocabulary:amount=greater-of",
    ),
    // Ulasht, the Hate Seed: one multiplier per entering counter part.
    (
        frozen!("796f1e1f-7fec-429d-82ae-125f541d6cc7"),
        "resolution",
        "ref:controller:entering-controller:static",
    ),
    // Kydele, Chosen of Kruphix: mana scaled by cards drawn this turn.
    (
        frozen!("5fca0ce6-e6ba-4319-b3c4-b4d48901e9b4"),
        "account",
        "account:vocabulary:amount=player-action-count",
    ),
    // Wall of Mourning: a face-down library exile per opponent. The
    // opponent count lowers; face-down exile (CR 406.3) has no machinery.
    (
        frozen!("585c9671-7451-4506-8b21-0d64106c4cd7"),
        "effects.steps",
        "verb:exile:exiled_state",
    ),
    // Reckless Endeavor: roll two d12 and choose one result.
    (
        frozen!("928bf0d9-89be-462d-aeb7-74a65e95535c"),
        "account",
        "account:vocabulary:effect=roll-dice",
    ),
    // Daybreak Coronet: enchant a creature with another Aura attached to it.
    (
        frozen!("0f5ac364-447b-4c43-9aed-6098dc0bab82"),
        "account",
        "account:keyword:enchant:qualified-attachment-predicate",
    ),
    // Iridian Maelstrom: each creature that isn't all colors.
    (
        frozen!("92cc43e5-782f-4540-bc60-3d18f357caf3"),
        "operand",
        "operand:filter:none_of",
    ),
];

#[test]
fn batch_two_rows_reject_at_a_located_rust_boundary() {
    for (raw, at, why) in REJECTED {
        let CompileResult::Unsupported { path, reason } = mtg_witness::compile_pinned(raw) else {
            panic!("{why}: a batch 2 row must reject until Rust lowers it whole");
        };
        assert_eq!((path.as_str(), reason.as_str()), (at, why));
    }
}

/// Unchanged rows of the new cut still lower whole under its header.
#[test]
fn unchanged_rows_lower_under_the_batch_two_header() {
    let raw = frozen!("32fbb638-ab14-4e8b-a07a-d4c44e3496f2");
    let CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw) else {
        panic!("Urza's Tower must lower under the batch 2 header");
    };
    assert_eq!(definition.name, "Urza's Tower");
}
