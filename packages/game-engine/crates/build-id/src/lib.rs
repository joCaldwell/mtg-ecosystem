//! Leaf carrier for the compiled engine build identity.
//!
//! The source-closure hash is computed once, by this crate's build script,
//! rather than by each executable's. The fields are returned from an
//! `#[inline(never)]` function, so their bytes stay out of this crate's
//! `.rmeta` and are compiled into no dependent. An engine edit still rebuilds
//! this crate, and Cargo still reruns rustc for crates that depend on it or on
//! the edited crate (`mtg-server` after an `mtg-compiler` edit, for example).

// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]

#[inline(never)]
pub fn fields() -> (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
) {
    (
        env!("MTG_BUILD_ID"),
        env!("MTG_PROFILE"),
        env!("MTG_OPT_LEVEL"),
        env!("MTG_DEBUG"),
        env!("MTG_DEBUG_ASSERTIONS"),
        env!("MTG_TARGET"),
        env!("MTG_CARGO_ENCODED_RUSTFLAGS"),
        env!("MTG_RUSTC"),
    )
}
