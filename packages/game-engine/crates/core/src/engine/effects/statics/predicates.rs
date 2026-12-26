//! The one reader of descriptions in static abilities and the rules they make:
//! what an object is at a moment ([`Facts`]), for whom it is asked
//! ([`Holder`]), and the scopes built on both.
use std::borrow::Cow;

use mtg_contracts::kir::{
    Amount, Atom, Layer, MarkForm, MarkIs, MarkName, Needs, Pred, Ref, Relation, Resolved, Scope,
    TargetMeasure,
};
use mtg_contracts::{Characteristics, KeywordAbility, KeywordList, Quantity};

use crate::engine::ability_layers::Maker;
use crate::engine::events::{BaseStats, ObjectBefore};
use crate::engine::layers::types::Layer4;
use crate::engine::object_facts::{self, unsupplied};
use crate::engine::{
    AttachmentHost, Binder, CardId, Kept, Object, ObjectId, PlayerId, RulesTxn, Zone, history_query,
};

use super::enters_apart;

/// CR 613: when an object is read. The card check allows a description only
/// what its moment has settled (`kir::Moment`).
#[derive(Clone, Copy)]
pub(in crate::engine) enum ReadAt<'a> {
    /// CR 613.8: among the type changes, after those applied so far.
    InLayer4(&'a Layer4<'a>),
    /// Before a layer begins, with every earlier one done.
    Below(Layer),
    /// All layers done.
    Now,
}

/// One object as it is at one moment. Only the constructors here say which
/// moment that is, so a value can't be taken for a later one.
pub(in crate::engine) struct Facts<'a> {
    object: Cow<'a, Object>,
    controller: PlayerId,
    characteristics: Cow<'a, Characteristics>,
    /// The last layer the values include.
    settled: Layer,
    keywords: Option<Cow<'a, [KeywordAbility]>>,
    /// CR 208.4b: base power and toughness, when `characteristics` has
    /// others.
    base: Option<BaseStats>,
    /// CR 506.4, 608.2h: what it was then, when that is past.
    before: Option<&'a ObjectBefore>,
}

impl<'a> Facts<'a> {
    fn new(object: Cow<'a, Object>, characteristics: Cow<'a, Characteristics>) -> Self {
        Self {
            controller: object.controller,
            object,
            characteristics,
            settled: Layer::Type,
            keywords: None,
            base: None,
            before: None,
        }
    }

    /// CR 601.2f, 601.3e, 614.12: a spell being cast or a permanent about to
    /// enter, with the values it would have through layer `settled`. Its
    /// keywords aren't known.
    pub(in crate::engine) fn draft(
        object: &'a Object,
        characteristics: &'a Characteristics,
        settled: Layer,
    ) -> Self {
        Self {
            settled,
            ..Self::new(Cow::Borrowed(object), Cow::Borrowed(characteristics))
        }
    }

    /// CR 601.2f, 601.3e: a spell with these values, and the keywords its
    /// definition gives it, as it is proposed or on the stack.
    pub(in crate::engine) fn spell(
        object: &'a Object,
        characteristics: &'a Characteristics,
        definition: &mtg_contracts::Definition,
    ) -> Self {
        let printed = definition.keywords.iter().map(|k| k.name);
        Self {
            keywords: Some(Cow::Owned(printed.collect())),
            ..Self::draft(object, characteristics, Layer::PowerToughnessModify)
        }
    }

    /// CR 603.10a, 608.2h: an object as it was just before an event, or as
    /// it last existed.
    pub(in crate::engine) fn was(before: &'a ObjectBefore) -> Self {
        Self {
            settled: Layer::PowerToughnessModify,
            keywords: Some(Cow::Owned(before.keyword_names())),
            base: Some(BaseStats::of(&before.base_characteristics())),
            before: Some(before),
            ..Self::new(
                Cow::Owned(before.restored_object()),
                Cow::Borrowed(&before.characteristics),
            )
        }
    }

    /// The same values under another controller.
    pub(in crate::engine) fn under(self, controller: PlayerId) -> Self {
        Self { controller, ..self }
    }

    /// The same values with these keywords.
    pub(in crate::engine) fn having(self, keywords: Vec<KeywordAbility>) -> Self {
        Self {
            keywords: Some(Cow::Owned(keywords)),
            ..self
        }
    }

    pub(in crate::engine) fn into_characteristics(self) -> Cow<'a, Characteristics> {
        self.characteristics
    }

    fn through(&self, layer: Layer) -> Option<Cow<'_, Characteristics>> {
        if self.settled < layer {
            return unsupplied(None);
        }
        Some(Cow::Borrowed(self.characteristics.as_ref()))
    }
}

fn facts_at<'a>(
    txn: &'a RulesTxn,
    at: ReadAt<'a>,
    object: &'a Object,
    needs: Needs,
    sources: Option<&[CardId]>,
) -> Result<Facts<'a>, String> {
    let id = object.id;
    let done = match at {
        ReadAt::InLayer4(state) => {
            return Ok(Facts::new(
                Cow::Borrowed(object),
                txn.layer4_facts(state, id)?,
            ));
        }
        ReadAt::Below(layer) => layer,
        ReadAt::Now => Layer::PowerToughnessModify,
    };
    let now = matches!(at, ReadAt::Now);
    // CR 613.1: a value no later layer changes is read where it settles.
    let reads = |layer| needs.waits_for(layer) && (now || done > layer);
    let keywords = reads(Layer::Ability)
        .then(|| txn.current_keywords_with_sources(id, sources))
        .transpose()?
        .map(Cow::Owned);
    let mut base = None;
    let (characteristics, settled) = if reads(Layer::PowerToughnessModify) {
        let (all, unmodified) = txn.characteristics_and_base(id, sources)?;
        base = Some(unmodified);
        (Cow::Owned(all), Layer::PowerToughnessModify)
    } else if reads(Layer::PowerToughnessSet) {
        let values = txn.base_characteristics(id, sources)?;
        (Cow::Owned(values), Layer::PowerToughnessSet)
    } else if reads(Layer::Color) {
        (txn.color_layer_with_sources(id, sources)?, Layer::Color)
    } else {
        (txn.structural_characteristics(id)?, Layer::Type)
    };
    Ok(Facts {
        settled,
        keywords,
        base,
        ..Facts::new(Cow::Borrowed(object), characteristics)
    })
}

impl RulesTxn {
    /// `object` as it is at `at`, with the values `needs` asks for.
    #[inline]
    pub(in crate::engine) fn facts_at<'a>(
        &'a self,
        at: ReadAt<'a>,
        object: &'a Object,
        needs: Needs,
        sources: Option<&[CardId]>,
    ) -> Result<Facts<'a>, String> {
        facts_at(self, at, object, needs, sources)
    }

    /// `object` as it is now, with every value.
    #[inline]
    pub(in crate::engine) fn facts_now<'a>(
        &'a self,
        object: &'a Object,
        sources: Option<&[CardId]>,
    ) -> Result<Facts<'a>, String> {
        facts_at(self, ReadAt::Now, object, Needs::ALL, sources)
    }

    /// Whether `filter` describes `object` as it is at `at`.
    #[inline]
    pub(in crate::engine) fn described_at(
        &self,
        filter: &Pred,
        holder: Holder,
        object: &Object,
        at: ReadAt<'_>,
        sources: Option<&[CardId]>,
    ) -> Result<bool, String> {
        described_at(self, filter, holder, object, at, sources)
    }

    #[inline]
    pub(in crate::engine) fn static_predicate(
        &self,
        filter: &Pred,
        holder: Holder,
        facts: &Facts,
    ) -> Result<bool, String> {
        static_predicate(self, filter, holder, facts)
    }

    /// CR 509.1b, 613.11: a combat restriction's filter against the current
    /// object at a declaration, after every layer, including its keywords
    /// and power. "You" is the restriction source's controller.
    #[inline]
    pub(in crate::engine) fn declaration_matches(
        &self,
        filter: &Pred,
        source: Maker<'_>,
        target: ObjectId,
    ) -> Result<bool, String> {
        declaration_matches(self, filter, source, target)
    }

    /// `declaration_matches` for a rule held by `holder`, a permanent or a
    /// command-zone grant (CR 114.4).
    #[inline]
    pub(in crate::engine) fn holder_matches(
        &self,
        filter: &Pred,
        holder: Holder,
        target: ObjectId,
    ) -> Result<bool, String> {
        holder_matches(self, filter, holder, target)
    }

    /// CR 509.1b, 601.2f, 602.2b: whether a rule read at an action takes
    /// the object `facts` describes.
    #[inline]
    pub(in crate::engine) fn action_scope_matches(
        &self,
        scope: &Scope,
        source: Maker<'_>,
        facts: &Facts,
        spell_x: Option<&Quantity>,
    ) -> Result<bool, String> {
        action_scope_matches(self, scope, source, facts, spell_x)
    }

    /// The objects a combat restriction affects, read like its filters.
    #[inline]
    pub(in crate::engine) fn declaration_scope(
        &self,
        scope: &Scope,
        source: Maker<'_>,
        target: ObjectId,
    ) -> Result<bool, String> {
        declaration_scope(self, scope, source, target)
    }

    #[inline]
    pub(in crate::engine) fn static_matches(
        &self,
        scope: &Scope,
        source: Maker<'_>,
        facts: &Facts,
    ) -> Result<bool, String> {
        static_matches(self, scope, source, facts)
    }

    /// CR 301.5f, 303.4m: whether an attachment static reaches `target`, the
    /// object its source is attached to. `rest` is the scope's filter after
    /// the host ([`Scope::attachment`]): its type noun is no test, while any
    /// other quality is.
    #[inline]
    pub(in crate::engine) fn attachment_matches(
        &self,
        rest: &[Atom],
        source: Maker<'_>,
        facts: &Facts,
    ) -> Result<bool, String> {
        attachment_matches(self, rest, source, facts)
    }

    /// CR 115.3, 601.2c: count occurrences or qualifying identities, using
    /// only picks whose actual zone and incarnation are known.
    pub(in crate::engine) fn target_measure(
        &self,
        measure: &TargetMeasure,
        source: Maker<'_>,
        count: u32,
        chosen: &[ObjectId],
    ) -> Result<u32, String> {
        if let TargetMeasure::Occurrences { beyond } = measure {
            return Ok(count.saturating_sub(*beyond));
        }
        let scope = measure.scope().ok_or("missing target scope")?;
        let mut matches = std::collections::BTreeSet::new();
        for id in chosen {
            let Ok(object) = self.current(*id) else {
                continue;
            };
            let reached = match scope {
                Scope::Matching { zone, filter, .. } if !zone.is_battlefield() => {
                    let there = match zone {
                        mtg_contracts::kir::ZoneExpr::Graveyards => {
                            matches!(object.zone, Zone::Graveyard { .. })
                        }
                        zone => crate::engine::layers::types::zone_reaches(zone, object),
                    };
                    there
                        && self.static_predicate(
                            filter,
                            Holder::of(self, source),
                            &self.facts_now(object, None)?,
                        )?
                }
                _ => {
                    object.present_on_battlefield() && declaration_scope(self, scope, source, *id)?
                }
            };
            if reached {
                if matches!(measure, TargetMeasure::Any(_)) {
                    return Ok(1);
                }
                matches.insert(*id);
            }
        }
        u32::try_from(matches.len()).map_err(|_| "target count".into())
    }
}

fn attachment_matches(
    txn: &RulesTxn,
    rest: &[Atom],
    source: Maker<'_>,
    facts: &Facts,
) -> Result<bool, String> {
    let qualities = rest.iter().filter(|a| !matches!(a, Atom::Type { .. }));
    Ok(!enters_apart(txn, source, &facts.object)
        && txn.static_predicate(
            &Pred(qualities.cloned().collect()),
            Holder::of(txn, source),
            facts,
        )?)
}

/// CR 109.5, 601.2e: the source facts a filter reads. A cast permission
/// binds these at proposal. A resolved effect only binds “you”.
#[derive(Clone)]
pub(crate) struct Holder<'a> {
    you: PlayerId,
    source: Option<ObjectId>,
    kept: Kept<'a>,
    attached_to: Option<ObjectId>,
    enchanted_player: Option<PlayerId>,
    /// CR 509.1b: the creature a declaration rule affects (`Ref::Recipient`).
    recipient: Option<ObjectId>,
    /// CR 202.3e: the X announced for the spell the filter reads.
    spell_x: Option<&'a Quantity>,
}

impl<'a> Holder<'a> {
    pub(in crate::engine) fn of(txn: &RulesTxn, maker: Maker<'a>) -> Self {
        let Some(source) = maker.object() else {
            return Self::resolved(maker.you());
        };
        Self {
            enchanted_player: source.attached_to.and_then(AttachmentHost::player),
            attached_to: source.attached_to.and_then(AttachmentHost::object),
            ..Self::permission(maker.you(), Some(source.id), txn.kept(maker))
        }
    }

    pub(in crate::engine) fn permission(
        you: PlayerId,
        source: Option<ObjectId>,
        kept: Kept<'a>,
    ) -> Self {
        Self {
            you,
            source,
            kept,
            enchanted_player: None,
            attached_to: None,
            recipient: None,
            spell_x: None,
        }
    }

    pub(in crate::engine) fn resolved(you: PlayerId) -> Self {
        Self {
            you,
            source: None,
            kept: Kept::default(),
            enchanted_player: None,
            attached_to: None,
            recipient: None,
            spell_x: None,
        }
    }

    /// CR 202.3e: a spell's mana value counts its announced X.
    pub(in crate::engine) fn with_spell_x(self, spell_x: Option<&'a Quantity>) -> Self {
        Self { spell_x, ..self }
    }

    pub(in crate::engine) fn affecting(self, recipient: ObjectId) -> Self {
        Self {
            recipient: Some(recipient),
            ..self
        }
    }
}

/// An object at a moment, asked for a holder.
struct StaticObject<'a> {
    txn: &'a RulesTxn,
    holder: &'a Holder<'a>,
    facts: &'a Facts<'a>,
    target: &'a Object,
}

impl StaticObject<'_> {
    fn live(&self) -> object_facts::DerivedObject<'_> {
        self.txn.object_facts(self.target)
    }
}

impl crate::query::ObjectFacts for StaticObject<'_> {
    fn zone(&self) -> Zone {
        self.target.zone
    }
    fn owner(&self) -> Option<PlayerId> {
        self.live().owner()
    }
    fn commander_owner(&self) -> Option<Option<PlayerId>> {
        self.live().commander_owner()
    }
    fn controller(&self) -> PlayerId {
        self.facts.controller
    }
    fn phased_out(&self) -> bool {
        self.target.phased_out.is_some()
    }
    fn face_down(&self) -> crate::query::Tri {
        self.target.face_down.is_some().into()
    }
    fn dealt_damage(&self) -> crate::query::Tri {
        self.target.dealt_damage.into()
    }
    fn tapped(&self) -> crate::query::Tri {
        self.target.tapped.into()
    }
    fn is_token(&self) -> crate::query::Tri {
        self.live().is_token()
    }
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        self.facts.through(Layer::Copy)
    }
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        self.facts.through(Layer::Type)
    }
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        self.facts.through(Layer::Color)
    }
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        self.facts.through(Layer::PowerToughnessModify)
    }
    fn has_keyword(&self, keyword: KeywordAbility) -> crate::query::Tri {
        match &self.facts.keywords {
            Some(keywords) => keywords.has_any(keyword).into(),
            None => unsupplied(crate::query::Tri::Unknown),
        }
    }
    fn unsupplied(&self) {
        unsupplied(());
    }
    fn controller_is_live(&self) -> crate::query::Tri {
        self.txn.is_live(self.facts.controller).into()
    }
    fn player_is_live(&self, player: PlayerId) -> crate::query::Tri {
        self.txn.is_live(player).into()
    }
    fn player_has(&self, player: PlayerId, name: MarkName) -> crate::query::Tri {
        self.txn.holds_mark(player, name).into()
    }
    fn attacked(&self) -> Option<Option<crate::query::Attacked>> {
        match self.facts.before {
            Some(before) => Some(before.combat.attacked),
            None => self.live().attacked(),
        }
    }
    fn unblocked(&self) -> crate::query::Tri {
        match self.facts.before {
            Some(before) => before.combat.unblocked.into(),
            None => self.live().unblocked(),
        }
    }
    fn blocked(&self) -> crate::query::Tri {
        match self.facts.before {
            Some(before) => before.combat.blocked.into(),
            None => self.live().blocked(),
        }
    }
    fn blocking(&self) -> crate::query::Tri {
        match self.facts.before {
            Some(before) => before.combat.blocking.into(),
            None => self.live().blocking(),
        }
    }
    fn counters(&self, kind: Option<&mtg_contracts::kir::CounterKind>) -> Option<Quantity> {
        Some(self.target.counters_of(kind))
    }
    fn mana_value(&self) -> Option<Quantity> {
        Some(
            self.facts
                .characteristics
                .stack_mana_value(self.holder.spell_x),
        )
    }
    fn answer(&self, of: &Ref) -> Option<Option<mtg_contracts::kir::PickedValue>> {
        Some(self.holder.kept.value(of.answer_link()?).cloned())
    }
    fn matches_identity(&self, reference: &Ref) -> crate::query::Tri {
        use crate::query::Tri;
        match reference {
            Ref::Source => self
                .holder
                .source
                .map_or(Tri::Unknown, |source| (source == self.target.id).into()),
            // CR 301.5, 303.4: the object the source is attached to.
            Ref::AttachedTo => self
                .holder
                .attached_to
                .map_or(Tri::Unknown, |host| (host == self.target.id).into()),
            _ => Tri::Unknown,
        }
    }
    fn related(&self, how: Relation, other: &Ref) -> crate::query::Tri {
        use crate::query::Tri;
        if how != Relation::Attached && self.facts.before.is_some() {
            return unsupplied(Tri::Unknown);
        }
        // CR 301.5, 303.4: the rule's source, or what that is attached to.
        let other = match other {
            Ref::Source => self.holder.source.ok_or(Tri::Unknown),
            Ref::AttachedTo => self.holder.attached_to.ok_or(Tri::No),
            _ => Err(Tri::Unknown),
        };
        other.map_or_else(
            |none| none,
            |other| self.txn.is_related(self.target, how, other).into(),
        )
    }
    fn transformed(&self) -> crate::query::Tri {
        self.live().transformed()
    }
    fn printed_as(&self, layout: mtg_contracts::FaceLayout) -> crate::query::Tri {
        self.live().printed_as(layout)
    }
    fn base(&self) -> Option<Cow<'_, Characteristics>> {
        match &self.facts.base {
            Some(base) => Some(Cow::Owned(base.within(&self.facts.characteristics))),
            None if self.facts.settled == Layer::PowerToughnessSet => {
                Some(Cow::Borrowed(&self.facts.characteristics))
            }
            None => unsupplied(None),
        }
    }
}

impl crate::query::TryObjectFacts for StaticObject<'_> {
    type Error = String;
    type Facts = Self;

    fn facts(&self) -> &Self {
        self
    }
    fn try_names(&self) -> Result<Option<Vec<&str>>, String> {
        // CR 201.2, 613.1a: names are copiable values, settled in layer 1.
        self.txn.object_names(self.target).map(Some)
    }
    fn try_marked(&self, name: MarkName, is: Option<&MarkIs>) -> Result<crate::query::Tri, String> {
        // Only a static ability's mark needs the others' abilities.
        let own = self.target.marks.passes(name, is);
        Ok(match name.form() {
            MarkForm::Giver => own || self.txn.effective_marks(self.target)?.passes(name, is),
            _ if self.target.present_on_battlefield() => own,
            _ => self.txn.effective_marks(self.target)?.passes(name, is),
        }
        .into())
    }
    fn try_modified(&self) -> Result<crate::query::Tri, String> {
        self.txn
            .is_modified(self.target, self.facts.controller)
            .map(Into::into)
    }
    fn try_has(
        &self,
        ability: mtg_contracts::kir::AbilityTest,
    ) -> Result<crate::query::Tri, String> {
        match self.facts.before {
            Some(_) => unsupplied(Ok(crate::query::Tri::Unknown)),
            None => (self.txn)
                .has_ability(self.target.id, ability)
                .map(Into::into),
        }
    }
    fn try_bears(&self, attachment: &str) -> Result<crate::query::Tri, String> {
        match self.facts.before {
            Some(before) => Ok(before.bore(attachment).into()),
            None => self.txn.bears(self.target, attachment).map(Into::into),
        }
    }
    fn try_history(
        &self,
        query: &mtg_contracts::kir::HistoryQuery,
    ) -> Result<Option<Quantity>, String> {
        let context = history_query::HistoryContext {
            candidate: Some(self.target.id),
            candidate_controller: Some(self.facts.controller),
            candidate_before: self.facts.before,
            source: self.holder.source,
            ..history_query::HistoryContext::for_controller(self.holder.you)
        };
        self.txn.read_history(query, context).map(Some)
    }
    fn try_stat_bound(&self, value: &Amount) -> Result<Option<Quantity>, String> {
        // CR 509.1b: a relative term reads the affected creature, or the
        // source, now.
        if let Some(value) = value.as_fixed() {
            return Ok(Some(value.clone()));
        }
        let recipient = self.holder.recipient;
        let binder =
            Binder::sourced(self.holder.you, self.holder.source).acting_on(recipient.as_slice());
        Ok(match binder.number(self.txn, value)? {
            Resolved::Present(value) => Some(value),
            Resolved::Absent(_) => None,
        })
    }
}

fn described_at(
    txn: &RulesTxn,
    filter: &Pred,
    holder: Holder,
    object: &Object,
    at: ReadAt<'_>,
    sources: Option<&[CardId]>,
) -> Result<bool, String> {
    let facts = txn.facts_at(at, object, filter.needs(), sources)?;
    txn.static_predicate(filter, holder, &facts)
}

fn static_predicate(
    txn: &RulesTxn,
    filter: &Pred,
    holder: Holder,
    facts: &Facts,
) -> Result<bool, String> {
    let asked = StaticObject {
        txn,
        holder: &holder,
        facts,
        target: &facts.object,
    };
    let view = crate::query::PlayerView {
        you: holder.you,
        enchanted_player: holder.enchanted_player,
        chosen: holder.kept.players(),
    };
    crate::query::try_matches_pred(&asked, view, filter).map(crate::query::Tri::is_yes)
}

fn declaration_matches(
    txn: &RulesTxn,
    filter: &Pred,
    source: Maker<'_>,
    target: ObjectId,
) -> Result<bool, String> {
    holder_matches(txn, filter, Holder::of(txn, source), target)
}

fn holder_matches(
    txn: &RulesTxn,
    filter: &Pred,
    holder: Holder,
    target: ObjectId,
) -> Result<bool, String> {
    let Ok(object) = txn.current(target) else {
        return Ok(false);
    };
    if !object.present_on_battlefield() {
        return Ok(false);
    }
    txn.described_at(filter, holder, object, ReadAt::Now, None)
}

fn action_scope_matches(
    txn: &RulesTxn,
    scope: &Scope,
    source: Maker<'_>,
    facts: &Facts,
    spell_x: Option<&Quantity>,
) -> Result<bool, String> {
    match scope {
        Scope::Source => Ok(source.is(facts.object.id)),
        Scope::Matching { filter, .. } => {
            txn.static_predicate(filter, Holder::of(txn, source).with_spell_x(spell_x), facts)
        }
    }
}

fn declaration_scope(
    txn: &RulesTxn,
    scope: &Scope,
    source: Maker<'_>,
    target: ObjectId,
) -> Result<bool, String> {
    match scope {
        Scope::Source => Ok(source.is(target) && txn.current(target).is_ok()),
        Scope::Matching { filter, .. } => {
            txn.holder_matches(filter, Holder::of(txn, source), target)
        }
    }
}

/// CR 613.6, 614.12: whether a static ability of `source` reaches the object
/// `facts` describes.
fn static_matches(
    txn: &RulesTxn,
    scope: &Scope,
    source: Maker<'_>,
    facts: &Facts,
) -> Result<bool, String> {
    Ok(!enters_apart(txn, source, &facts.object)
        && action_scope_matches(txn, scope, source, facts, None)?)
}
