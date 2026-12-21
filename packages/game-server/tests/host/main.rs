#[allow(unused_imports)]
use mtg_server::{ENGINE_BUILD, SERVER_BUILD_ID, protocol};

/// Load a standalone Draft-07 schema for one root of the tracked protocol snapshot.
pub(crate) fn tracked_root_schema(root: &str) -> serde_json::Value {
    let protocol: serde_json::Value =
        serde_json::from_str(include_str!("../../sdk/schema/protocol.schema.json")).unwrap();
    serde_json::json!({
        "$schema": protocol["$schema"],
        "$defs": protocol["$defs"],
        "$ref": protocol["roots"][root]["$ref"],
    })
}

mod auth_adversarial;
mod protocol_adversarial;
mod recovery_parallel_adversarial;
mod resume_availability;
#[cfg(feature = "schema")]
mod sdk_schema_export;
mod store_adversarial;
mod store_execution_adversarial;
mod unit_tests;
mod worker_identity_adversarial;
