//! Constructors for the IR structs that lowerers assemble most often.
//!
//! A struct literal names every field, so adding a field to `PermanentFilter`,
//! `TargetSpec` or `SpellProgram` touches every literal. These constructors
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

impl PermanentFilter {
    /// CR 115.1, 601.2c: no restriction; an empty type set means any permanent.
    pub fn any() -> Self {
        Self {
            types: vec![],
            non_types: vec![],
            non_colors: vec![],
            opponent: false,
            tapped: false,
            power: None,
            predicate: None,
        }
    }
    /// Adds alternative card types; a permanent of any listed type passes.
    pub fn with_types(mut self, types: impl IntoIterator<Item = CardKind>) -> Self {
        self.types.extend(types);
        self
    }
    /// Adds excluded card types ("nonland", "noncreature").
    pub fn with_non_types(mut self, non_types: impl IntoIterator<Item = CardKind>) -> Self {
        self.non_types.extend(non_types);
        self
    }
    /// Adds excluded colors ("nonblack").
    pub fn with_non_colors(mut self, non_colors: impl IntoIterator<Item = Color>) -> Self {
        self.non_colors.extend(non_colors);
        self
    }
    /// Requires an opponent to control the permanent.
    pub fn opponent(mut self) -> Self {
        self.opponent = true;
        self
    }
    /// Requires the current battlefield incarnation to be tapped (CR 110.5).
    pub fn tapped(mut self) -> Self {
        self.tapped = true;
        self
    }
    /// Requires derived creature power to satisfy `power` (CR 208.1, 608.2b).
    pub fn with_power(mut self, power: CreaturePowerFilter) -> Self {
        self.power = Some(power);
        self
    }
}

impl TargetSpec {
    /// The target filter's power, toughness and mana value bounds that
    /// are measured when the target is chosen and rechecked.
    pub fn computed_bounds(&self) -> impl Iterator<Item = &kir::Amount> {
        self.filter
            .iter()
            .filter_map(|filter| filter.predicate.as_ref())
            .flat_map(kir::Pred::computed_bounds)
    }

    pub(crate) fn has_announced_x_bound(&self) -> bool {
        self.computed_bounds().any(kir::bound_reads_announced_x)
    }

    /// CR 601.2b-c: how a graveyard target's mana value compares with X,
    /// when it needs an X of at least that mana value. Its cards supply a
    /// minimum for choosing X before announcing targets.
    pub fn announced_x_mana_value(&self) -> Option<kir::Cmp> {
        let graveyard = matches!(
            self.domain,
            TargetDomain::OwnGraveyardCard
                | TargetDomain::OwnGraveyardCreatureCard
                | TargetDomain::GraveyardCard { .. }
        );
        let predicate = self.filter.as_ref().filter(|_| graveyard)?;
        predicate
            .predicate
            .iter()
            .flat_map(|p| &p.0)
            .find_map(|atom| match atom {
                kir::Atom::ManaValue { cmp, value }
                    if *cmp != kir::Cmp::AtLeast && value.is_announced_x() =>
                {
                    Some(*cmp)
                }
                _ => None,
            })
    }

    /// CR 601.2c, 115.1: the controller announces one target for `slot` as the
    /// spell or ability is put on the stack, with no filter beyond `domain`.
    pub fn new(slot: u32, selection_id: impl Into<String>, domain: TargetDomain) -> Self {
        Self {
            slot,
            mode: None,
            selection_id: selection_id.into(),
            chooser: Chooser::Controller,
            stage: EvaluationStage::Announcement,
            domain,
            number: crate::TargetNumber::default(),
            distinct_from: vec![],
            together: None,
            filter: None,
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
    pub fn with_filter(mut self, filter: PermanentFilter) -> Self {
        self.filter = Some(filter);
        self
    }
}
