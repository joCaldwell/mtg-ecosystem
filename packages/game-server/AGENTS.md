# Local Rust host

Kind: Agent rules.

Read [game-engine-server.md](../../docs/game-engine-server.md) and [SDK manual](sdk/AGENTS.md) before editing.

- Derive seat identity solely from verified authorization.
- Enforce `0700` on registry/worker directories and `0600` on ledgers/credentials regardless of umask. Verification children use process-local `0022`; the test driver stays `0077`. Never change the global umask.
- For binary changes, run `cargo check --locked -p mtg-server --bin mtg-server` and affected `cargo test --locked -p mtg-server FILTER` via `sh scripts/engine-env.sh`.
