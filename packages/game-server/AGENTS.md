# Local Rust host

Kind: Agent rules.

Read the [hosting contract](../../docs/game-engine-server.md) and [SDK manual](sdk/AGENTS.md) before editing.

Enforce `0700` registry/worker directories and `0600` ledgers/credentials regardless of umask. Verification children use process-local `0022`, driver `0077`. Never change global umask.

For binary changes run both through `sh scripts/engine-env.sh`

```sh
cargo check --locked -p mtg-server --bin mtg-server
cargo test --locked -p mtg-server FILTER
```
