//! The SDK builds from a tracked copy of this binary's schema exports
//! (`packages/game-server/sdk/schema/`), so a change that moves either export
//! must refresh that copy and the SDK pins in the same commit.

use std::path::Path;
use std::process::Command;

fn exported(operation: &str) -> Vec<u8> {
    let output = Command::new(env!("CARGO_BIN_EXE_mtg-server"))
        .arg(operation)
        .output()
        .expect("run mtg-server");
    assert!(output.status.success(), "mtg-server {operation} failed");
    output.stdout
}

#[test]
fn tracked_sdk_schema_is_the_server_export() {
    let schema = Path::new(env!("CARGO_MANIFEST_DIR")).join("sdk/schema");
    for (operation, file) in [
        ("schema", "protocol.schema.json"),
        ("bootstrap-schema", "bootstrap.schema.json"),
    ] {
        let tracked = std::fs::read(schema.join(file)).expect("read tracked SDK schema");
        assert!(
            tracked == exported(operation),
            "packages/game-server/sdk/schema/{file} differs from `mtg-server {operation}`. \
             Refresh it with `node packages/game-server/sdk/scripts/refresh-schema.mjs`, \
             then re-pin the SDK (packages/game-server/sdk/AGENTS.md)"
        );
    }
}
