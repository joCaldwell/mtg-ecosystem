//! CR 115.1, 601.2c, 608.2b: whether a thing is one a description names. The
//! place comes first, then each fact there. A reference to a player or an
//! object ("that player", "the enchanted creature") is bound to what it means
//! for this source and event before the reader sees it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::Tri;
use ability_layers::Maker;
use effects::ReadAt;
use mtg_contracts::kir::{
    AbsentReason, Amount, Atom, EventObjectRole, PickedValue, Place, PlayerExpr, Pred, Ref,
    Relation, Resolved, StackPlace, Stat, TargetKind, ZoneExpr,
};
use targets::Targeting;

mod meaning;
mod number;
pub(super) use meaning::Found;
pub(super) use number::Named;

/// CR 601.2b-c: how a target bound reads X.
#[derive(Clone, Copy, Debug)]
pub(super) enum XBound<'a> {
    /// Before X is announced, every other printed criterion applies.
    Unannounced,
    /// The stack entry's announced X; an entry without X admits no card.
    Entry(Option<&'a Quantity>),
}

/// What a mana ability's cost sacrificed, with its characteristics as it left.
pub(super) type Given<'a> = (&'a ObjectBefore, &'a Characteristics);

/// What a description's references mean: "you", the source ("another"), the
/// spell or ability on the stack with its event, and the player a per-player
/// pick is made for.
#[derive(Clone, Copy)]
pub(super) struct Binder<'a> {
    pub(super) you: PlayerId,
    pub(super) source: Option<ObjectId>,
    /// The owner of a spell copy that has no identity yet.
    pub(super) owner: Option<PlayerId>,
    pub(super) entry: Option<&'a StackInstance>,
    pub(super) pick: Option<PlayerId>,
    /// How a target's bound reads X, and the source's characteristics.
    pub(super) x: Option<(XBound<'a>, &'a Characteristics)>,
    /// The resolving instruction, and the step being performed.
    pub(super) frame: Option<&'a Resolving>,
    pub(super) task: Option<&'a kir::Task>,
    /// CR 613: when it reads the board.
    pub(super) at: ReadAt<'a>,
    /// The object that asks, where it is read as it is: a static ability's
    /// source, one with a price, or one about to enter.
    pub(super) holder: Option<Maker<'a>>,
    /// CR 614.12: only what is there before `holder` enters counts.
    pub(super) entering: Option<(&'a Object, Option<&'a StackInstance>)>,
    /// A triggered ability whose "if" is read.
    pub(super) trigger: Option<condition::TriggerRead<'a>>,
    /// CR 611.2c: what an effect is on, or the one an instruction acts on.
    pub(super) recipients: &'a [ObjectId],
    /// CR 611.2b: read for "as long as" a resolved effect lasts.
    pub(super) lasting: bool,
    /// CR 601.2b: the spell being announced.
    pub(super) spell: Option<&'a Characteristics>,
    /// The source as it last was, and the counters its cost removed, for one
    /// that made mana (CR 113.7a, 608.2h).
    pub(super) last: Option<&'a ObjectBefore>,
    pub(super) removed: Option<&'a Quantity>,
    pub(super) given: Option<Given<'a>>,
    /// What the quantifiers around the read name.
    pub(super) vars: &'a [(u32, Named)],
}

impl<'a> Binder<'a> {
    /// A description read outside any spell or ability.
    pub(super) fn you(you: PlayerId) -> Self {
        Self {
            you,
            source: None,
            owner: None,
            entry: None,
            pick: None,
            x: None,
            frame: None,
            task: None,
            at: ReadAt::Now,
            holder: None,
            entering: None,
            trigger: None,
            recipients: &[],
            lasting: false,
            spell: None,
            last: None,
            removed: None,
            given: None,
            vars: &[],
        }
    }

    /// A description read for an ability of `source`.
    pub(super) fn sourced(you: PlayerId, source: Option<ObjectId>) -> Self {
        Self {
            source,
            ..Self::you(you)
        }
    }

    pub(super) fn targeting(
        txn: &'a RulesTxn,
        by: &'a Targeting<'a>,
        pick: Option<PlayerId>,
    ) -> Result<Self, String> {
        let trigger = match by.entry.and_then(|entry| entry.trigger_instance()) {
            Some(instance) => {
                txn.trigger_ctx(&instance, condition::TriggerStage::Resolution)?
                    .trigger
            }
            None => None,
        };
        Ok(Self {
            trigger,
            source: by.source,
            owner: by.owner,
            entry: by.entry,
            pick,
            x: by.characteristics.as_deref().map(|c| (by.x, c)),
            ..Self::you(by.controller)
        })
    }

    /// A description an instruction of `frame` reads as it is performed;
    /// `task` is the step, with what the steps around it bound.
    pub(super) fn resolving(
        txn: &'a RulesTxn,
        frame: &'a Resolving,
        task: Option<&'a kir::Task>,
    ) -> Result<Self, String> {
        let entry = txn.entry(frame.stack_id)?;
        Ok(Self {
            source: entry.source,
            entry: Some(entry),
            frame: Some(frame),
            task,
            ..Self::you(entry.controller)
        })
    }

    /// CR 604.1, 611.3a, 613: a static ability of `source`, at a moment.
    pub(super) fn holding(source: impl Into<Maker<'a>>, at: ReadAt<'a>) -> Self {
        let source = source.into();
        Self {
            holder: Some(source),
            at,
            ..Self::sourced(source.you(), source.id())
        }
    }

    /// CR 614.12: a permanent about to enter.
    pub(super) fn entering(entrant: &'a Object, spell: Option<&'a StackInstance>) -> Self {
        Self {
            entering: Some((entrant, spell)),
            ..Self::holding(entrant, ReadAt::Now)
        }
    }

    /// CR 603.4: a triggered ability's "if".
    pub(super) fn triggered(read: condition::TriggerRead<'a>) -> Self {
        Self {
            trigger: Some(read),
            ..Self::sourced(read.controller, Some(read.source))
        }
    }

    /// CR 611.2b-c, 109.5: "as long as", for `effect`, with the controller and
    /// the recipients it had as it began. One that has changed zones since is
    /// a new object (CR 400.7) and is never looked up.
    pub(super) fn lasting(effect: &'a ResolvedEffect) -> Self {
        Self {
            recipients: match &effect.kind {
                ResolvedEffectKind::Continuous { targets, .. } => targets.as_slice(),
                ResolvedEffectKind::Rule { bound, .. } => bound.object.as_slice(),
                _ => &[],
            },
            lasting: true,
            ..Self::sourced(effect.origin.controller, effect.origin.source)
        }
    }

    /// CR 601.2b: a condition of the spell being announced.
    pub(super) fn announcing(self, spell: Option<&'a Characteristics>) -> Self {
        Self { spell, ..self }
    }

    /// CR 605: mana of a source that may have left, with the counters its
    /// cost removed and the permanent it sacrificed.
    pub(super) fn producing(
        self,
        last: Option<&'a ObjectBefore>,
        removed: Option<&'a Quantity>,
        given: Option<Given<'a>>,
    ) -> Self {
        Self {
            last,
            removed,
            given,
            ..self
        }
    }

    /// The one object an instruction acts on, or a rule is asked about.
    pub(super) fn acting_on(self, recipients: &'a [ObjectId]) -> Self {
        Self { recipients, ..self }
    }

    /// With what the quantifiers around it name.
    pub(super) fn binding(self, vars: &'a [(u32, Named)]) -> Self {
        Self { vars, ..self }
    }

    /// The triggered ability's frozen event.
    pub(super) fn event(&self) -> Option<&'a triggers::EventBinding> {
        if let Some(read) = self.trigger {
            return Some(read.binding);
        }
        self.entry?.kind.event_binding().ok()
    }

    /// Whether `player` is one of those `who` names here.
    fn is_named(&self, txn: &RulesTxn, who: &PlayerExpr, player: PlayerId) -> Result<bool, String> {
        Ok(match self.named(txn, who)? {
            Resolved::Present(named) => named.contains(&player),
            Resolved::Absent(_) => false,
        })
    }

    /// CR 301.5, 303.4: what the source is attached to.
    pub(super) fn host(&self, txn: &RulesTxn) -> Result<Option<ObjectId>, String> {
        // CR 613.1: don't compute the holder's final characteristics
        // to read an attachment while applying a layer.
        if let Some(holder) = self.holder {
            return Ok(holder
                .object()
                .and_then(|row| row.attached_to)
                .and_then(AttachmentHost::object));
        }
        // CR 603.4, 608.2h: a trigger's source may have left before its
        // condition is checked again.
        if let Some(read) = &self.trigger {
            return Ok(condition::trigger_source_facts(txn, read)
                .and_then(|source| source.attached_to)
                .and_then(AttachmentHost::object));
        }
        Ok(match (self.entry, self.source) {
            (Some(entry), _) => txn.source_host(entry)?,
            (None, Some(source)) => {
                let source = txn.current_source_facts(source)?;
                source.attached_to.and_then(AttachmentHost::object)
            }
            (None, None) => None,
        })
    }

    /// CR 109.2, 601.2c, 608.2b: whether `object` is in `kind`'s place and
    /// meets its description, apart from whether it can be targeted.
    pub(super) fn is_kind(
        &self,
        txn: &RulesTxn,
        object: ObjectId,
        kind: &TargetKind,
    ) -> Result<Tri, String> {
        let zone = match &kind.place {
            Place::Battlefield => &ZoneExpr::Battlefield,
            Place::Cards { zone } => zone,
            Place::Stack { .. } | Place::Players { .. } => return Ok(Tri::No),
        };
        let Ok(row) = txn.current(object) else {
            return Ok(Tri::No);
        };
        // CR 406.3a: a face-down exile has no readable face, even
        // under a negated predicate. Check before binding any term.
        if row.zone == Zone::Exile && row.exiled_face_down.is_some() {
            return Ok(Tri::No);
        }
        if kind.place == Place::Battlefield && row.zone != Zone::Battlefield {
            return Ok(Tri::No);
        }
        match self.bind(txn, &kind.is)? {
            Resolved::Present(meaning) => meaning.found(txn, row, zone),
            Resolved::Absent(_) => Ok(Tri::No),
        }
    }

    /// CR 112.1, 113.1c, 605.3b: whether `entry` is a complete spell or ability
    /// of the sorts `holds` names that `is` describes.
    pub(super) fn is_stack_object(
        &self,
        txn: &RulesTxn,
        entry: &StackInstance,
        holds: &StackPlace,
        is: &Pred,
    ) -> Result<bool, String> {
        if !txn.stack_entry_complete(entry)
            || !entry.kind.is_in(holds)
            || (holds.chosen).is_some_and(|count| entry.targets.count() != count as usize)
        {
            return Ok(false);
        }
        let is = match self.values(txn, is)? {
            Resolved::Present(is) => is,
            Resolved::Absent(_) => return Ok(false),
        };
        let facts = if entry.kind.is_spell() && !is.is_empty() {
            Some((
                txn.targeting_characteristics(entry)?,
                txn.stack_mana_value(entry)?,
            ))
        } else {
            None
        };
        crate::query::matches_stack_pred(
            facts
                .as_ref()
                .map(|(spell, mana_value)| (&**spell, mana_value)),
            entry.controller,
            self.you,
            &is,
            &|atom| {
                if let Some(fixed) = txn.controller_bound(entry.controller, atom) {
                    return crate::query::matches_stack_pred(
                        facts.as_ref().map(|(spell, value)| (&**spell, value)),
                        entry.controller,
                        self.you,
                        &Pred(vec![fixed]),
                        &|_| Ok(None),
                    )
                    .map(Some);
                }
                self.stack_answer(txn, entry, atom)
            },
        )
        .map(Tri::is_yes)
    }

    /// What a term about a stack object's targets, source or a bound player
    /// answers for `entry`.
    fn stack_answer(
        &self,
        txn: &RulesTxn,
        entry: &StackInstance,
        atom: &Atom,
    ) -> Result<Option<Tri>, String> {
        Ok(match atom {
            Atom::Targets { things, only } => Some(self.targets(txn, entry, things, *only)?.into()),
            // CR 113.7, 726.2, 727.2: inherent rule triggers have no
            // source. An emblem, by contrast, is a colorless source (114.3).
            Atom::From { .. }
                if matches!(
                    entry.kind,
                    StackKind::Triggered {
                        ability: EffectiveTriggerAbility::Rule { .. },
                        ..
                    }
                ) =>
            {
                Some(Tri::No)
            }
            // CR 113.7a: the source now, or as it last existed.
            Atom::From { source } => {
                let source =
                    source.matches_characteristics(&*txn.targeting_characteristics(entry)?);
                Some(source.map_or(Tri::Unknown, Tri::from))
            }
            Atom::ControlledBy { player } => match self.players(txn, player)? {
                Some(Resolved::Present(named)) => Some(named.contains(&entry.controller).into()),
                Some(Resolved::Absent(_)) => Some(Tri::No),
                None => None,
            },
            _ => None,
        })
    }

    /// CR 115.9b-c: whether `entry` targets one of `things` as it is now, and
    /// with `only`, whether it was chosen alone. A target that left its zone
    /// or the game is ignored.
    fn targets(
        &self,
        txn: &RulesTxn,
        entry: &StackInstance,
        things: &[TargetKind],
        only: bool,
    ) -> Result<bool, String> {
        let chosen = entry.targets.distinct();
        if only && chosen.len() != 1 {
            return Ok(false);
        }
        for target in &chosen {
            for kind in things {
                if self.is_target(txn, target, kind)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn is_target(
        &self,
        txn: &RulesTxn,
        target: &Candidate<Rules>,
        kind: &TargetKind,
    ) -> Result<bool, String> {
        Ok(match (target, &kind.place) {
            (Candidate::Object { object }, _) => self.is_kind(txn, *object, kind)?.is_yes(),
            (Candidate::Player { player }, Place::Players { who }) => {
                txn.is_live(*player) && self.is_named(txn, who, *player)?
            }
            (Candidate::Stack { stack }, Place::Stack { holds }) => {
                match txn
                    .state
                    .rules
                    .stack
                    .iter()
                    .find(|entry| entry.id == *stack)
                {
                    Some(entry) => self.is_stack_object(txn, entry, holds, &kind.is)?,
                    None => false,
                }
            }
            _ => false,
        })
    }
}

impl RulesTxn {
    /// CR 404.2, 608.2b: read the public zone of the candidate's actual
    /// controller. A spell copy need not have a card on the battlefield.
    fn controller_bound(&self, controller: PlayerId, atom: &Atom) -> Option<Atom> {
        let (Atom::Power { value, .. }
        | Atom::Toughness { value, .. }
        | Atom::ManaValue { value, .. }) = atom
        else {
            return None;
        };
        let (Amount::Count { .. }, mut bound) = value.candidate_bound()? else {
            return None;
        };
        bound.add(&Quantity::from_u64(self.graveyard(controller).len() as u64));
        let value = Amount::fixed(bound);
        Some(match *atom {
            Atom::Power { cmp, base, .. } => Atom::Power { cmp, base, value },
            Atom::Toughness { cmp, base, .. } => Atom::Toughness { cmp, base, value },
            Atom::ManaValue { cmp, .. } => Atom::ManaValue { cmp, value },
            _ => return None,
        })
    }

    /// CR 115.1, 601.2c, 608.2b: whether `object` is a legal target of
    /// `spec`, for a target being chosen and again as the spell or ability
    /// starts to resolve. A missing object is not legal; a failed layer read
    /// is an error.
    pub(super) fn object_target_legal(
        &self,
        by: &Targeting<'_>,
        spec: &TargetSpec,
        object: ObjectId,
        pick: Option<PlayerId>,
    ) -> Result<bool, String> {
        let Some(source) = by.characteristics.as_deref() else {
            return Ok(false);
        };
        let binder = Binder::targeting(self, by, pick)?;
        let targeted = effects::TargetedBy {
            spell: by.spell,
            controller: by.controller,
            source,
            // CR 608.2b: an ability's controller need not be the
            // controller of its source at the last moment it existed.
            source_controller: by.source.and_then(|id| {
                self.current(id)
                    .ok()
                    .filter(|o| o.present_on_battlefield())
                    .map(|o| o.controller)
                    .or_else(|| {
                        by.entry?
                            .source_facts
                            .as_ref()
                            .filter(|f| f.object == id && f.zone == Zone::Battlefield)
                            .map(|f| f.controller)
                    })
            }),
        };
        for kind in &spec.things {
            // CR 702.11b,d, 702.16b, 702.18a: read only of what fits.
            if binder.is_kind(self, object, kind)?.is_yes() {
                return Ok(self.target_barred(object, &targeted) == Ok(false)
                    && (kind.place != Place::Battlefield
                        || self.targetable_by(object, by.controller)?));
            }
        }
        Ok(false)
    }

    /// CR 102.1, 601.2c: whether `player` is one of the players `spec` names.
    pub(super) fn player_target_named(
        &self,
        by: &Targeting<'_>,
        spec: &TargetSpec,
        player: PlayerId,
    ) -> Result<bool, String> {
        for kind in &spec.things {
            if let Place::Players { who } = &kind.place
                && Binder::targeting(self, by, None)?.is_named(self, who, player)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// CR 115.1, 601.2c, 608.2b: whether a stack object is one `spec` names.
    pub(super) fn stack_target_named(
        &self,
        by: &Targeting<'_>,
        spec: &TargetSpec,
        entry: &StackInstance,
        pick: Option<PlayerId>,
    ) -> Result<bool, String> {
        if by.characteristics.is_none() {
            return Ok(false);
        }
        let binder = Binder::targeting(self, by, pick)?;
        for kind in &spec.things {
            if let Place::Stack { holds } = &kind.place
                && binder.is_stack_object(self, entry, holds, &kind.is)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn graveyard_mana_value(&self, object: ObjectId) -> Option<Quantity> {
        (self.card_definition(object.card).ok())
            .map(|d| d.card_characteristics().printed_mana_value())
    }
}

impl Binder<'_> {
    /// CR 113.7a, 607.2d: the answers the source of these words keeps, or
    /// last kept; `None` when nothing is known of it.
    fn source_kept(&self, txn: &RulesTxn) -> Option<Vec<KeptChoice>> {
        // CR 607.5a: a borrowed activation did not acquire the lender's
        // as-enters choice, nor can it use an unrelated choice on the holder.
        if self
            .entry
            .is_some_and(|entry| !entry.kind.lenders().is_empty())
        {
            return Some(vec![]);
        }
        if let Some(holder) = self.holder {
            return Some(txn.kept(holder).rows());
        }
        if let Some(read) = self.trigger {
            return match txn.current(read.source) {
                Ok(source) => Some(txn.kept(source).rows()),
                Err(_) => {
                    (read.last_known.object == read.source).then(|| read.last_known.kept().rows())
                }
            };
        }
        match (self.entry, self.source) {
            (Some(entry), _) => txn.source_facts(entry).ok(),
            (None, Some(source)) => {
                (txn.current_source_facts(source).ok()).or_else(|| self.last.cloned())
            }
            (None, None) => None,
        }
        .map(|facts| facts.kept().rows())
    }

    /// The value `of` names: the source's, or an enclosing choice's. The
    /// outer `None` is a source nothing is known of.
    fn answer(&self, txn: &RulesTxn, of: &Ref) -> Option<Option<PickedValue>> {
        match of.answer_link() {
            Some(link) => {
                let kept = self.source_kept(txn)?;
                Some(Kept::all(&kept).value(link).cloned())
            }
            None => Some(self.task.and_then(|task| task.answer(of)).cloned()),
        }
    }

    /// CR 607.2m, 608.2d: whether `word` is the answer `of` names. A player
    /// who left before answering has no word.
    pub(super) fn chose(&self, txn: &RulesTxn, of: &Ref, word: &str) -> Option<bool> {
        self.answer(txn, of).map(
            |answer| matches!(answer, Some(PickedValue::Word { word: chosen }) if chosen == word),
        )
    }
}

/// CR 601.2c, 101.4: a per-player pick's place in turn order from
/// `controller`, or `None` for a player outside the pick's set. The
/// admitted sets are each player and the controller's opponents.
pub(in crate::engine) fn per_player_rank(
    seating: Seating,
    controller: PlayerId,
    players: &PlayerExpr,
    player: PlayerId,
) -> Result<Option<u8>, String> {
    let rank = seating.distance(controller, player) as u8;
    match players {
        PlayerExpr::EachPlayer => Ok(Some(rank)),
        PlayerExpr::OpponentsOf { player: of } if of.is_you() => Ok((rank != 0).then_some(rank)),
        _ => Err("per-player pick outside the admitted player sets".into()),
    }
}
