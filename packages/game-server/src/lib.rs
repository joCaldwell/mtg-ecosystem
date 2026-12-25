//! Local hosting boundary for the hosted Commander profiles.
//! Protocol code is not evidence that HTTP hosting/recovery has been completed.
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]
pub mod protocol;
pub mod store;
pub mod views;

pub mod auth;
pub mod autopilot;
pub mod policy;
pub mod practice;
pub mod worker;

pub mod broker;
pub mod ipc;
pub mod network;
pub mod process;

pub mod http;
pub mod printed;
pub mod seat_desk;

pub mod codec;
pub mod registry;
pub mod start;

#[doc(hidden)]
pub mod file_lock;
pub mod recent;
#[doc(hidden)]
pub mod recovery_hashes;
#[doc(hidden)]
pub mod resume_reader;

/// Engine build identity of this executable, computed by the `mtg-build-id`
/// build script from the production engine source closure
/// (`crates/build_identity.rs`). `main`
/// installs it into mtg-core before any engine use; host metadata, admission
/// and recovery bind this value. Tests leave core at `BuildIdentity::TEST` and
/// never compare a core-stamped identity with this one.
pub static ENGINE_BUILD: std::sync::LazyLock<mtg_core::BuildIdentity> =
    std::sync::LazyLock::new(|| {
        let (id, profile, opt_level, debug, debug_assertions, target, rustflags, rustc) =
            mtg_build_id::fields();
        mtg_core::BuildIdentity {
            id,
            profile,
            opt_level,
            debug,
            debug_assertions,
            target,
            rustflags,
            rustc,
        }
    });

/// Host code plus the engine code/toolchain/build identity. Catalogs remain
/// independently pinned by match metadata. Never use the engine-only identity
/// to authorize recovery by a potentially different host implementation.
pub static SERVER_BUILD_ID: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    mtg_contracts::sha256(
        format!(
            "mtg-server-v1\0{}\0{}",
            env!("MTG_SERVER_CODE_ID"),
            crate::ENGINE_BUILD.id
        )
        .as_bytes(),
    )
});

pub mod delivery;

pub mod admission;
pub mod bulk;
pub mod catalog_service;
#[doc(hidden)]
pub mod cli;

pub mod lifecycle;
