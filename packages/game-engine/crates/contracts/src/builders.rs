//! Constructors for the IR structs that lowerers assemble most often.
//!
//! A struct literal names every field, so adding a field to `TargetSpec`
//! or `SpellProgram` touches every literal. These constructors
//! start from the value that imposes nothing beyond what the caller names; a
//! new field gets its neutral value here once. They are plain field setters:
//! serde shape, validation and runtime meaning stay with the types in `lib.rs`.
//!
//! - `spell`: `SpellProgram`, delayed `kir::Node`, and `PermanentCompletion` builders.
//! - `keywords`: keyword-expanded triggered, static, activated, and continuous-change builders.
//! - `zone_moves`: off-battlefield self-moving ability checks (CR 113.6m).
use super::*;

mod keywords;
mod spell;
mod zone_moves;

impl TargetSpec {
    /// The target filter's power, toughness and mana value bounds that
    /// are measured when the target is chosen and rechecked.
    pub fn computed_bounds(&self) -> impl Iterator<Item = &kir::Amount> {
        self.things
            .iter()
            .flat_map(|kind| kind.is.computed_bounds())
    }

    pub(crate) fn has_announced_x_bound(&self) -> bool {
        self.computed_bounds().any(kir::bound_reads_announced_x)
    }

    /// CR 601.2b-c: how a graveyard target's mana value compares with X,
    /// when it needs an X of at least that mana value. Its cards supply a
    /// minimum for choosing X before announcing targets.
    pub fn announced_x_mana_value(&self) -> Option<kir::Cmp> {
        let (_, is) = self.graveyard()?;
        is.0.iter().find_map(|atom| match atom {
            kir::Atom::ManaValue { cmp, value }
                if *cmp != kir::Cmp::AtLeast && value.is_announced_x() =>
            {
                Some(*cmp)
            }
            _ => None,
        })
    }

    /// CR 601.2c, 115.1: the controller announces one target for `slot` as the
    /// spell or ability is put on the stack, a thing of one of the kinds in `things`.
    pub fn new(slot: u32, selection_id: impl Into<String>, things: Vec<kir::TargetKind>) -> Self {
        Self {
            slot,
            mode: None,
            selection_id: selection_id.into(),
            chooser: Chooser::Controller,
            stage: EvaluationStage::Announcement,
            things,
            number: crate::TargetNumber::default(),
            distinct_from: vec![],
            together: None,
        }
    }
    pub fn with_number(mut self, number: crate::TargetNumber) -> Self {
        self.number = number;
        self
    }
    pub fn with_chooser(mut self, chooser: Chooser) -> Self {
        self.chooser = chooser;
        self
    }
    pub fn with_stage(mut self, stage: EvaluationStage) -> Self {
        self.stage = stage;
        self
    }
}
