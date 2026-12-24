//! Static-effect and declaration filter matching (`Holder`, `StaticObject`, `static_predicate`, and scope helpers).
use mtg_contracts::KeywordList;
use mtg_contracts::kir::{Amount, Atom, Cmp, Pred, Ref, Scope};
use mtg_contracts::{Characteristics, Color, KeywordAbility, Quantity};

use crate::engine::object_facts;
use crate::engine::{
    AttachmentHost, EntrySelection, ExilePermission, Object, ObjectId, PlayerId, RulesTxn, Zone,
};

use super::enters_apart;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn static_predicate(
        &self,
        filter: &Pred,
        holder: Holder,
        target: &Object,
        characteristics: &Characteristics,
        controller: PlayerId,
    ) -> Result<bool, String> {
        static_predicate(self, filter, holder, target, characteristics, controller)
    }

    /// CR 509.1b, 613.11: a combat restriction's filter against the current
    /// object at a declaration, after every layer, including its keywords
    /// and power. "You" is the restriction source's controller.
    #[inline]
    pub(in crate::engine) fn declaration_matches(
        &self,
        filter: &Pred,
        source: &Object,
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

    /// CR 509.1b, 611.2c: a combat filter against `target`'s values and
    /// keywords as they are now. "You" is `holder`'s player (CR 109.5).
    #[inline]
    pub(in crate::engine) fn declaration_predicate(
        &self,
        filter: &Pred,
        holder: Holder,
        target: &Object,
        characteristics: &Characteristics,
        keywords: &[KeywordAbility],
    ) -> Result<bool, String> {
        declaration_predicate(self, filter, holder, target, characteristics, keywords)
    }

    /// CR 509.1b, 601.2f, 602.2b: whether a rule read at an action takes
    /// `target` with these values and keywords. A spell passes no keywords;
    /// the checker admits none in a spell scope.
    #[inline]
    pub(in crate::engine) fn action_scope_matches(
        &self,
        scope: &Scope,
        source: &Object,
        target: &Object,
        characteristics: &Characteristics,
        keywords: &[KeywordAbility],
        spell_x: Option<&Quantity>,
    ) -> Result<bool, String> {
        action_scope_matches(
            self,
            scope,
            source,
            target,
            characteristics,
            keywords,
            spell_x,
        )
    }

    /// The objects a combat restriction affects, read like its filters.
    #[inline]
    pub(in crate::engine) fn declaration_scope(
        &self,
        scope: &Scope,
        source: &Object,
        target: ObjectId,
    ) -> Result<bool, String> {
        declaration_scope(self, scope, source, target)
    }

    #[inline]
    pub(in crate::engine) fn static_matches(
        &self,
        scope: &Scope,
        source: &Object,
        target: &Object,
        characteristics: &Characteristics,
        controller: PlayerId,
    ) -> Result<bool, String> {
        static_matches(self, scope, source, target, characteristics, controller)
    }

    /// CR 301.5f, 303.4m: whether an attachment static reaches `target`, the
    /// object its source is attached to. `rest` is the scope's filter after
    /// the host ([`Scope::attachment`]): its type noun is no test, while any
    /// other quality is.
    #[inline]
    pub(in crate::engine) fn attachment_matches(
        &self,
        rest: &[Atom],
        source: &Object,
        target: &Object,
        characteristics: &Characteristics,
    ) -> Result<bool, String> {
        attachment_matches(self, rest, source, target, characteristics)
    }

    /// CR 115.1, 601.2c: some chosen object target is a permanent in `scope`.
    #[inline]
    pub(in crate::engine) fn chosen_target_in(
        &self,
        scope: &Scope,
        source: &Object,
        chosen: &[ObjectId],
    ) -> Result<bool, String> {
        chosen_target_in(self, scope, source, chosen)
    }
}

fn attachment_matches(
    txn: &RulesTxn,
    rest: &[Atom],
    source: &Object,
    target: &Object,
    characteristics: &Characteristics,
) -> Result<bool, String> {
    let qualities = rest.iter().filter(|a| !matches!(a, Atom::Type { .. }));
    Ok(!enters_apart(txn, source, target)
        && txn.static_predicate(
            &Pred(qualities.cloned().collect()),
            Holder::of(source),
            target,
            characteristics,
            target.controller,
        )?)
}

/// CR 109.5, 601.2e: the source facts a filter reads. A cast permission
/// binds these at proposal. A resolved effect only binds “you”.
#[derive(Clone)]
pub(crate) struct Holder<'a> {
    you: PlayerId,
    source: Option<ObjectId>,
    selection: Option<EntrySelection>,
    attached_to: Option<ObjectId>,
    enchanted_player: Option<PlayerId>,
    /// CR 509.1b: the creature a declaration rule affects (`Ref::Recipient`).
    recipient: Option<ObjectId>,
    /// CR 202.3e: the X announced for the spell the filter reads.
    spell_x: Option<&'a Quantity>,
}

impl<'a> Holder<'a> {
    pub(in crate::engine) fn of(source: &Object) -> Self {
        Self {
            enchanted_player: source.attached_to.and_then(AttachmentHost::player),
            attached_to: source.attached_to.and_then(AttachmentHost::object),
            // CR 108.4a, 109.5: a graveyard card has no controller.
            ..Self::permission(
                match source.zone {
                    Zone::Graveyard { owner } => owner,
                    _ => source.controller,
                },
                source.id,
                source.entry_selection.clone(),
            )
        }
    }

    pub(in crate::engine) fn permission(
        you: PlayerId,
        source: ObjectId,
        selection: Option<EntrySelection>,
    ) -> Self {
        Self {
            you,
            source: Some(source),
            selection,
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
            selection: None,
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

    pub(in crate::engine) fn you(&self) -> PlayerId {
        self.you
    }

    pub(in crate::engine) fn affecting(self, recipient: ObjectId) -> Self {
        Self {
            recipient: Some(recipient),
            ..self
        }
    }
}

/// `ObjectFacts` / `TryObjectFacts` view for static-effect and declaration
/// filters over caller-supplied layer characteristics and optional settled
/// layer-6 keywords.
struct StaticObject<'a> {
    txn: &'a RulesTxn,
    holder: &'a Holder<'a>,
    target: &'a Object,
    characteristics: &'a Characteristics,
    controller: PlayerId,
    keywords: Option<&'a [KeywordAbility]>,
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
        self.controller
    }
    fn phased_out(&self) -> bool {
        self.target.phased_out.is_some()
    }
    fn level_matches(&self, cmp: Cmp, level: u8) -> crate::query::Tri {
        self.target.designations.level_matches(cmp, level).into()
    }
    fn face_down(&self) -> crate::query::Tri {
        self.target.face_down.is_some().into()
    }
    fn tapped(&self) -> crate::query::Tri {
        self.target.tapped.into()
    }
    fn is_token(&self) -> crate::query::Tri {
        self.live().is_token()
    }
    fn copiable(&self) -> Option<std::borrow::Cow<'_, Characteristics>> {
        Some(std::borrow::Cow::Borrowed(self.characteristics))
    }
    fn structural(&self) -> Option<std::borrow::Cow<'_, Characteristics>> {
        Some(std::borrow::Cow::Borrowed(self.characteristics))
    }
    fn current(&self) -> Option<std::borrow::Cow<'_, Characteristics>> {
        Some(std::borrow::Cow::Borrowed(self.characteristics))
    }
    fn derived(&self) -> Option<std::borrow::Cow<'_, Characteristics>> {
        self.keywords
            .map(|_| std::borrow::Cow::Borrowed(self.characteristics))
    }
    fn has_keyword(&self, keyword: KeywordAbility) -> crate::query::Tri {
        self.keywords
            .map_or(crate::query::Tri::Unknown, |kw| kw.has_any(keyword).into())
    }
    fn controller_is_live(&self) -> crate::query::Tri {
        self.txn.is_live(self.controller).into()
    }
    fn player_is_live(&self, player: PlayerId) -> crate::query::Tri {
        self.txn.is_live(player).into()
    }
    fn attacked(&self) -> Option<Option<crate::query::Attacked>> {
        self.live().attacked()
    }
    fn unblocked(&self) -> crate::query::Tri {
        self.live().unblocked()
    }
    fn blocking(&self) -> crate::query::Tri {
        self.live().blocking()
    }
    fn counters(&self, kind: Option<&mtg_contracts::kir::CounterKind>) -> Option<Quantity> {
        Some(self.target.counters_of(kind))
    }
    fn mana_value(&self) -> Option<Quantity> {
        Some(self.characteristics.stack_mana_value(self.holder.spell_x))
    }
    fn source_chosen_color(&self) -> Option<Option<Color>> {
        Some(match self.holder.selection {
            Some(EntrySelection::Color { color }) => Some(color),
            _ => None,
        })
    }
    fn source_chosen_creature_type(&self) -> Option<Option<mtg_contracts::kir::CreatureType>> {
        Some(match self.holder.selection {
            Some(EntrySelection::CreatureType { kind }) => Some(kind),
            _ => None,
        })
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
    fn attached_to_ref(&self, host: &Ref) -> crate::query::Tri {
        use crate::query::Tri;
        match host {
            // CR 301.5a, 303.4b: a permanent attached to the source.
            Ref::Source => self.holder.source.map_or(Tri::Unknown, |source| {
                self.target.is_attached_to(source).into()
            }),
            // CR 301.5, 303.4: a permanent attached to the source's host.
            Ref::AttachedTo => self
                .holder
                .attached_to
                .map_or(Tri::No, |host| self.target.is_attached_to(host).into()),
            _ => Tri::Unknown,
        }
    }
}

impl crate::query::TryObjectFacts for StaticObject<'_> {
    type Error = String;
    type Facts = Self;

    fn base(&self) -> &Self {
        self
    }
    fn try_names(&self) -> Result<Option<Vec<&str>>, String> {
        // CR 201.2, 613.1a: names are copiable values, settled in layer 1.
        self.txn.object_names(self.target).map(Some)
    }
    fn try_designated(
        &self,
        designation: mtg_contracts::kir::ObjectDesignation,
    ) -> Result<crate::query::Tri, String> {
        use mtg_contracts::kir::ObjectDesignation::*;
        Ok(match designation {
            Monstrous | Prepared | Unlocked { .. } => self.target.designations.has(designation),
            RingBearer => self.target.ring_bearer(),
            Goaded => self.txn.object_designations(self.target)?.has(designation),
            Exiled { designation } => {
                ExilePermission::has(self.target.exile_permission, designation)
            }
        }
        .into())
    }
    fn try_modified(&self) -> Result<crate::query::Tri, String> {
        self.txn
            .is_modified(self.target, self.controller)
            .map(Into::into)
    }
    fn try_equipped(&self) -> Result<crate::query::Tri, String> {
        self.txn.is_equipped(self.target).map(Into::into)
    }
    fn try_stat_bound(&self, value: &Amount) -> Result<Option<Quantity>, String> {
        // CR 509.1b: a relative term reads the affected creature, or the
        // source, now.
        Ok(match value {
            Amount::SignedStatOf {
                object: object @ (Ref::Recipient | Ref::Source),
                stat,
            } => match match object {
                Ref::Source => self.holder.source,
                _ => self.holder.recipient,
            } {
                Some(object) if self.txn.current(object).is_ok() => {
                    let values = self.txn.characteristics(object)?;
                    match stat {
                        mtg_contracts::kir::Stat::Power => values.power,
                        mtg_contracts::kir::Stat::Toughness => values.toughness,
                        _ => return Err("unbound relative stat".into()),
                    }
                }
                _ => return Err("unbound relative stat".into()),
            },
            value => value.as_fixed().cloned(),
        })
    }
}

fn eval_static_predicate(
    txn: &RulesTxn,
    filter: &Pred,
    holder: Holder,
    target: &Object,
    characteristics: &Characteristics,
    controller: PlayerId,
    keywords: Option<&[KeywordAbility]>,
) -> Result<bool, String> {
    let facts = StaticObject {
        txn,
        holder: &holder,
        target,
        characteristics,
        controller,
        keywords,
    };
    let view = crate::query::PlayerView {
        you: holder.you,
        enchanted_player: holder.enchanted_player,
    };
    crate::query::try_matches_pred(&facts, view, filter).map(crate::query::Tri::is_yes)
}

fn static_predicate(
    txn: &RulesTxn,
    filter: &Pred,
    holder: Holder,
    target: &Object,
    characteristics: &Characteristics,
    controller: PlayerId,
) -> Result<bool, String> {
    eval_static_predicate(
        txn,
        filter,
        holder,
        target,
        characteristics,
        controller,
        None,
    )
}

fn declaration_matches(
    txn: &RulesTxn,
    filter: &Pred,
    source: &Object,
    target: ObjectId,
) -> Result<bool, String> {
    holder_matches(txn, filter, Holder::of(source), target)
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
    let characteristics = txn.characteristics(target)?;
    let keywords = txn.current_keywords(target)?;
    txn.declaration_predicate(filter, holder, object, &characteristics, &keywords)
}

fn declaration_predicate(
    txn: &RulesTxn,
    filter: &Pred,
    holder: Holder,
    target: &Object,
    characteristics: &Characteristics,
    keywords: &[KeywordAbility],
) -> Result<bool, String> {
    eval_static_predicate(
        txn,
        filter,
        holder,
        target,
        characteristics,
        target.controller,
        Some(keywords),
    )
}

fn action_scope_matches(
    txn: &RulesTxn,
    scope: &Scope,
    source: &Object,
    target: &Object,
    characteristics: &Characteristics,
    keywords: &[KeywordAbility],
    spell_x: Option<&Quantity>,
) -> Result<bool, String> {
    match scope {
        Scope::Source => Ok(source.id == target.id),
        Scope::Matching { filter, .. } => txn.declaration_predicate(
            filter,
            Holder::of(source).with_spell_x(spell_x),
            target,
            characteristics,
            keywords,
        ),
    }
}

fn declaration_scope(
    txn: &RulesTxn,
    scope: &Scope,
    source: &Object,
    target: ObjectId,
) -> Result<bool, String> {
    match scope {
        Scope::Source => Ok(source.id == target && txn.current(target).is_ok()),
        Scope::Matching { filter, .. } => txn.holder_matches(filter, Holder::of(source), target),
    }
}

/// A missing or off-battlefield target never matches ([`holder_matches`]);
/// a matching one is read on its final values (CR 613.1, 708.2a).
fn chosen_target_in(
    txn: &RulesTxn,
    scope: &Scope,
    source: &Object,
    chosen: &[ObjectId],
) -> Result<bool, String> {
    for id in chosen {
        if declaration_scope(txn, scope, source, *id)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn static_matches(
    txn: &RulesTxn,
    scope: &Scope,
    source: &Object,
    target: &Object,
    characteristics: &Characteristics,
    controller: PlayerId,
) -> Result<bool, String> {
    scope_matches(
        txn,
        scope,
        source,
        target,
        characteristics,
        controller,
        None,
    )
}

/// CR 613.1f-g, 613.4c: whether `pred` reads a keyword, which only a P/T
/// effect may do once layer 6 has settled it.
pub(super) fn reads_keyword(pred: &Pred) -> bool {
    pred.0.iter().any(|atom| match atom {
        Atom::Keyword { .. } | Atom::NotKeyword { .. } => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(reads_keyword),
        _ => false,
    })
}

/// [`static_matches`], reading `keywords` (the recipient's settled layer-6
/// keywords) for a filter's keyword atoms.
pub(super) fn scope_matches(
    txn: &RulesTxn,
    scope: &Scope,
    source: &Object,
    target: &Object,
    characteristics: &Characteristics,
    controller: PlayerId,
    keywords: Option<&[KeywordAbility]>,
) -> Result<bool, String> {
    if enters_apart(txn, source, target) {
        return Ok(false);
    }
    match scope {
        Scope::Source => Ok(source.id == target.id),
        Scope::Matching { filter, .. } => match keywords {
            Some(keywords) => txn.declaration_predicate(
                filter,
                Holder::of(source),
                target,
                characteristics,
                keywords,
            ),
            None => txn.static_predicate(
                filter,
                Holder::of(source),
                target,
                characteristics,
                controller,
            ),
        },
    }
}
