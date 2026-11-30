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

    /// Where composition was when it stopped.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(crate) enum Stage {
        /// Before the account: reading the card and its printed lines.
        #[default]
        Read,
        /// Inside the account, at this face and (once a block is read) block.
        Account { face: usize, block: Option<usize> },
        /// After the account proved every block: lowering.
        Lower,
    }

    #[derive(Debug, Default)]
    pub(crate) struct Probe {
        /// Collect every account decline of a block instead of returning
        /// the first one.
        pub(crate) collect: bool,
        pub(crate) declines: Vec<String>,
        pub(crate) stage: Stage,
        /// Read each face without its grammar-failed lines.
        pub(crate) partial_faces: bool,
        /// Skip the printed-line check of faces the probe has edited.
        pub(crate) skip_printed_lines: bool,
    }

    thread_local! {
        static PROBE: RefCell<Probe> = RefCell::new(Probe::default());
    }

    pub(crate) fn with<R>(f: impl FnOnce(&mut Probe) -> R) -> R {
        PROBE.with(|probe| f(&mut probe.borrow_mut()))
    }

    pub(crate) fn at(stage: Stage) {
        with(|probe| probe.stage = stage);
    }

    /// Entering a face or block clears earlier declines, so
    /// `first_collected` only ever sees the current block's.
    pub(crate) fn at_face(face: usize) {
        with(|probe| {
            probe.declines.clear();
            probe.stage = Stage::Account { face, block: None };
        });
    }

    pub(crate) fn at_block(block: usize) {
        with(|probe| {
            probe.declines.clear();
            if let Stage::Account { face, .. } = probe.stage {
                probe.stage = Stage::Account {
                    face,
                    block: Some(block),
                };
            }
        });
    }

    pub(crate) fn proved() {
        at(Stage::Lower);
    }

    /// Whether the probe took `decline`; the account keeps scanning if so.
    pub(crate) fn collect(decline: &str) -> bool {
        with(|probe| {
            if probe.collect {
                probe.declines.push(decline.to_owned());
            }
            probe.collect
        })
    }

    /// The first decline collected from the current block, which is the
    /// decline the account returns.
    pub(crate) fn first_collected() -> Option<String> {
        with(|probe| probe.declines.first().cloned())
    }

    pub(crate) fn partial_faces() -> bool {
        with(|probe| probe.partial_faces)
    }

    pub(crate) fn skip_printed_lines() -> bool {
        with(|probe| probe.skip_printed_lines)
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
