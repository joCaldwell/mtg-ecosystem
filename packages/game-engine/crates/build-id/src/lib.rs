//! Leaf carrier for the compiled engine build identity.
//!
//! Returning the fields through a `#[inline(never)]` function keeps the build
//! hash out of this crate's `.rmeta`, so changing engine source never forces
//! downstream crates (e.g. `mtg-server` after a `mtg-compiler` edit) to
//! recompile or re-run Clippy.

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
