# Local Rust host and generated clients

Kind: Agent rules.

Read [engine architecture](../../docs/game-engine-architecture.md),
[hosting contract](../../docs/game-engine-server.md),
[client contracts](../../docs/game-client.md) and
[focused checks](../../docs/game-engine-development.md#choose-focused-checks).
Rust DTOs and public core types own the protocol; generated schemas and the SDK
follow them with no handwritten replacements.

- Derive viewer identity only from verified seat authorization; product sign-in
  grants no seat. Capabilities, exact catalogs/pods, `ENGINE_BUILD` (installed
  into core by `main`) and `SERVER_BUILD_ID` fence admission and recovery.
- Keep the [hosting contract](../../docs/game-engine-server.md) and
  [hosting boundary](../../docs/game-engine-architecture.md#runtime-invariants);
  test crash, retry, reconnect and seat isolation when touching those paths.
- Enforce `0700` on registry/worker directories and `0600` on ledgers/credentials
  regardless of umask. Verification children use process-local `0022` for
  permission fixtures; the driver stays `0077`. Never change the global umask.
- Preserve original executables, data and evidence for exact recovery. Protocol
  scaffolding grants no deployment, lobby or new profile admission.

Use pinned tools and the worktree Cargo lock ([development](../../docs/game-engine-development.md)).
The default engine check covers the server library; for binary changes run
`cargo check --locked -p mtg-server --bin mtg-server`, then affected
`cargo test --locked -p mtg-server FILTER`, production Clippy and isolated SDK
checks (confirm selectors ran). SDK generation never starts Cargo; see
[SDK manual](sdk/AGENTS.md).
