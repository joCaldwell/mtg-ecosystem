# Multiverse product application

Kind: Agent rules.

Read [ARCHITECTURE.md](web/ARCHITECTURE.md) and [DESIGN.md](web/DESIGN.md) before editing browser code.

No user-facing copy says the app is built with AI; that disclosure lives in the root README only.

## Native admission configuration

Opt-in native admission requires all five variables: `MULTIVERSE_NATIVE_EXECUTABLE`, `MULTIVERSE_NATIVE_CATALOG_SHA256`, `MULTIVERSE_NATIVE_PROFILE`, `MULTIVERSE_NATIVE_ENGINE_BUILD_ID` and `MULTIVERSE_NATIVE_SERVER_BUILD_ID`. The lifecycle bridge also requires `MULTIVERSE_NATIVE_LIFECYCLE_DIRECTORY` and `MULTIVERSE_NATIVE_HUMAN_ORIGIN`. Partial configuration refuses startup; absent configuration reports unavailable.

## Verification

Run from repo root with pinned Node (`sh scripts/engine-env.sh`):

```sh
sh scripts/engine-env.sh npm --prefix packages/multiverse run check --workspaces=false
sh scripts/engine-env.sh npm --prefix packages/multiverse run build:web --workspaces=false
sh scripts/engine-env.sh node packages/multiverse/scripts/check-public-bundle.mjs
```

Initial public JS must stay under 113,500 gzip bytes.
