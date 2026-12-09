//! Hooks for the blocker probe (`blocker_probe.rs`), which lists
//! every blocker of a card rather than the first one. The hooks have no
//! effect outside test builds: there, every function below is a constant
//! no-op, so product acceptance and output do not depend on them.
//!
//! The probe can ask for three things:
//! - where the account was reading when it declined (a face and a block);
//! - every decline the account finds in a block, not only the first;
//! - a read of each face without its grammar-failed lines, which skips the
//!   printed-line check for faces the probe has edited.

#[cfg(test)]
pub(crate) use state::*;

#[cfg(test)]
mod state {
    use std::cell::RefCell;

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(crate) enum Stage {
        #[default]
        Read,
        Account {
            face: usize,
            block: Option<usize>,
        },
        Lower,
    }

    #[derive(Debug, Default)]
    pub(crate) struct Probe {
        pub(crate) collect: bool,
        pub(crate) declines: Vec<String>,
        pub(crate) stage: Stage,
        pub(crate) partial_faces: bool,
        pub(crate) skip_printed_lines: bool,
    }

    thread_local! { static PROBE: RefCell<Probe> = RefCell::new(Probe::default()); }

    pub(crate) fn with<R>(f: impl FnOnce(&mut Probe) -> R) -> R {
        PROBE.with(|p| f(&mut p.borrow_mut()))
    }
    pub(crate) fn at(stage: Stage) {
        with(|p| p.stage = stage);
    }
    pub(crate) fn at_face(face: usize) {
        with(|p| {
            p.declines.clear();
            p.stage = Stage::Account { face, block: None };
        });
    }
    pub(crate) fn at_block(block: usize) {
        with(|p| {
            p.declines.clear();
            if let Stage::Account { face, .. } = p.stage {
                p.stage = Stage::Account {
                    face,
                    block: Some(block),
                };
            }
        });
    }
    pub(crate) fn proved() {
        at(Stage::Lower);
    }
    pub(crate) fn collect(decline: &str) -> bool {
        with(|p| {
            if p.collect {
                p.declines.push(decline.to_owned());
            }
            p.collect
        })
    }
    pub(crate) fn first_collected() -> Option<String> {
        with(|p| p.declines.first().cloned())
    }
    pub(crate) fn partial_faces() -> bool {
        with(|p| p.partial_faces)
    }
    pub(crate) fn skip_printed_lines() -> bool {
        with(|p| p.skip_printed_lines)
    }
}

#[cfg(not(test))]
mod off {
    #[inline(always)]
    pub(crate) fn at_face(_: usize) {}
    #[inline(always)]
    pub(crate) fn at_block(_: usize) {}
    #[inline(always)]
    pub(crate) fn proved() {}
    #[inline(always)]
    pub(crate) fn collect(_: &str) -> bool {
        false
    }
    #[inline(always)]
    pub(crate) fn first_collected() -> Option<String> {
        None
    }
    #[inline(always)]
    pub(crate) fn partial_faces() -> bool {
        false
    }
    #[inline(always)]
    pub(crate) fn skip_printed_lines() -> bool {
        false
    }
}

#[cfg(not(test))]
pub(crate) use off::*;
