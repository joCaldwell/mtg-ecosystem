use super::*;
use mtg_contracts::kir::{
    ActivationBan, ActivationProhibition, CastOrigin, Lasting, Open, PlayerAction,
    PlayerRestriction, TurnPart, UntapStepRule,
};

impl RulesTxn {
    /// CR 613.7m: the APNAP rank a static source's timestamp was given.
    #[inline]
    pub(in crate::engine) fn source_rank(&self, source: ability_layers::StaticSource) -> u8 {
        source_rank(self, source)
    }

    /// CR 611.2c, 400.7: each change of a resolved continuous effect on
    /// `object`, with the effect's timestamp, while `object` is the captured
    /// incarnation on the battlefield.
    #[inline]
    pub(in crate::engine) fn resolved_changes(
        &self,
        object: ObjectId,
    ) -> impl Iterator<Item = (u64, &ResolvedChange)> {
        resolved_changes(self, object)
    }

    /// `resolved_changes` with each change's effect and its position in
    /// the effect's changes.
    #[inline]
    pub(in crate::engine) fn resolved_effect_changes(
        &self,
        object: ObjectId,
    ) -> impl Iterator<Item = (&ResolvedEffect, u32, &ResolvedChange)> {
        resolved_effect_changes(self, object)
    }

    #[inline]
    pub(in crate::engine) fn static_player(
        &self,
        expr: &PlayerExpr,
        controller: PlayerId,
        player: PlayerId,
    ) -> bool {
        static_player(self, expr, controller, player)
    }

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

    /// CR 601.2a, 601.2f, 208.2a: `object` as the spell `caster` casts or
    /// has cast: on the stack under its caster, with `base`'s types and
    /// colours and the power and toughness `definition`'s
    /// characteristic-defining ability sets. A face-down spell's definition
    /// has none (CR 708.2). The mana cost keeps its X; a rule reads the
    /// announced X through its holder (CR 107.3, 202.3e). Every spell rule
    /// reads these values.
    #[inline]
    pub(in crate::engine) fn spell_values(
        &self,
        object: &Object,
        caster: PlayerId,
        definition: &Definition,
        base: Characteristics,
    ) -> Result<(Object, Characteristics), String> {
        spell_values(self, object, caster, definition, base)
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

    /// CR 502.3: the permanents the active player untaps in this untap
    /// step, read once from current control and characteristics.
    #[inline]
    pub(in crate::engine) fn untap_step_set(&self) -> Result<Option<UntapStepSet>, String> {
        untap_step_set(self)
    }

    /// CR 604.1, 611.3a: the battlefield static rules `wanted` takes whose
    /// conditions hold, reusing a prebuilt static-source index when given.
    #[inline]
    pub(in crate::engine) fn static_declaration_rules_with_sources<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
        wanted: fn(&StaticRule) -> bool,
    ) -> Result<Vec<(&'a Object, &'a StaticRule)>, String> {
        live_battlefield_rules(self, sources, wanted)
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

    /// CR 614.12: counts read the prior zone occupancy. In particular the
    /// entrant does not yet add its mana symbols to devotion (THB Release Notes).
    /// https://magic.wizards.com/en/news/feature/theros-beyond-death-release-notes-2020-01-10
    #[inline]
    pub(super) fn objects_for_static_counts(&self) -> impl Iterator<Item = &Object> {
        objects_for_static_counts(self)
    }

    /// A failed layer read is an error, never a smaller count.
    /// `types` is the in-progress layer-4 state a layer-4 gate reads (CR
    /// 613.8a); `None` reads each object's layer-4 result.
    #[inline]
    pub(in crate::engine) fn static_count(
        &self,
        source: &Object,
        set: &SetExpr,
        types: Option<&Layer4<'_>>,
    ) -> Result<usize, String> {
        static_count(self, source, set, types)
    }

    #[inline]
    pub(in crate::engine) fn static_amount(
        &self,
        source: &Object,
        amount: &Amount,
        types: Option<&Layer4<'_>>,
    ) -> Result<Option<Quantity>, String> {
        static_amount(self, source, amount, types)
    }

    /// CR 601.2f, 614.12: an amount read once, as a total cost is determined
    /// or a permanent enters: a static count, a history read once, the
    /// greatest or total power or toughness among public permanents by their
    /// current characteristics, or a total mana value. A negative total
    /// counts as zero (CR 107.1b).
    #[inline]
    pub(in crate::engine) fn cost_amount(
        &self,
        source: &Object,
        amount: &Amount,
    ) -> Result<Option<Quantity>, String> {
        cost_amount(self, source, amount)
    }

    /// CR 700.5, 700.5a: the mana symbols of `colors` among the mana costs
    /// of the permanents `player` controls; a hybrid symbol contributes at
    /// most one.
    #[inline]
    pub(in crate::engine) fn devotion(
        &self,
        player: PlayerId,
        colors: &[Color],
    ) -> Result<Quantity, String> {
        devotion(self, player, colors)
    }

    /// CR 614.12: whether an entry condition holds against the battlefield
    /// before `entrant` enters.
    #[inline]
    pub(in crate::engine) fn entry_condition(
        &self,
        entrant: &Object,
        condition: &Cond,
    ) -> Result<bool, String> {
        entry_condition(self, entrant, condition)
    }

    /// CR 614.12: the permanents matching a battlefield set before
    /// `entrant` enters; its own card is not yet among them.
    #[inline]
    pub(in crate::engine) fn entry_count(
        &self,
        entrant: &Object,
        set: &SetExpr,
    ) -> Result<usize, String> {
        entry_count(self, entrant, set)
    }

    /// CR 707.5, 614.12: the permanents matching `filter` on the
    /// battlefield before `entrant` enters, which it may enter as a copy of.
    #[inline]
    pub(in crate::engine) fn entry_candidates(
        &self,
        entrant: &Object,
        filter: &Pred,
    ) -> Result<Vec<ObjectId>, String> {
        entry_candidates(self, entrant, filter)
    }

    /// CR 614.12, 102.3: an entry condition's battlefield count or the
    /// number of the entering controller's opponents.
    #[inline]
    pub(in crate::engine) fn entry_amount(
        &self,
        entrant: &Object,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        entry_amount(self, entrant, amount)
    }

    /// CR 604.1, 611.3a: whether a static ability's condition holds now.
    #[inline]
    pub(in crate::engine) fn static_condition(
        &self,
        source: &Object,
        condition: &Cond,
    ) -> Result<bool, String> {
        static_condition(self, source, condition)
    }

    /// The battlefield statics that exist after ability removal (CR 305.7,
    /// 613.6, 613.8a); a rule or a layer-7 effect needs its source's
    /// abilities after layer 6.
    #[inline]
    pub(in crate::engine) fn battlefield_statics<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<(&'a Object, &'a StaticEffect)>, String> {
        battlefield_statics(self, sources)
    }

    /// [`Self::battlefield_statics`] naming each static ability.
    #[inline]
    pub(in crate::engine) fn battlefield_statics_keyed<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<(&'a Object, ability_layers::StaticKey, &'a StaticEffect)>, String> {
        battlefield_statics_keyed(self, sources)
    }

    #[inline]
    pub(in crate::engine) fn static_abilities_in<'a>(
        &'a self,
        source: &'a Object,
        zone: FunctioningZone,
    ) -> Result<impl Iterator<Item = &'a StaticEffect> + 'a, String> {
        static_abilities_in(self, source, zone)
    }

    #[inline]
    pub(in crate::engine) fn unpack_static_rule<'a>(
        &self,
        source: &Object,
        effect: &'a StaticEffect,
        wanted: fn(&StaticRule) -> bool,
    ) -> Result<Option<&'a StaticRule>, String> {
        unpack_static_rule(self, source, effect, wanted)
    }

    /// CR 604.1, 611.3a: a static rule with no condition, or whose
    /// condition holds on the current game as the rule applies.
    #[inline]
    pub(in crate::engine) fn rule_holds(
        &self,
        source: &Object,
        condition: Option<&Cond>,
    ) -> Result<bool, String> {
        rule_holds(self, source, condition)
    }

    /// CR 604.1: a static with no condition, or whose condition holds now.
    #[inline]
    pub(in crate::engine) fn condition_holds(
        &self,
        source: &Object,
        condition: Option<&Cond>,
    ) -> Result<bool, String> {
        condition_holds(self, source, condition)
    }

    /// The live rules of `statics`, keeping their order. Only a rule
    /// `wanted` admits has its condition read.
    #[inline]
    pub(in crate::engine) fn live_static_rules<'a>(
        &self,
        statics: impl IntoIterator<Item = (&'a Object, &'a StaticEffect)>,
        wanted: fn(&StaticRule) -> bool,
    ) -> Result<Vec<(&'a Object, &'a StaticRule)>, String> {
        live_static_rules(self, statics, wanted)
    }

    /// The layer's applicable static changes with the object whose static
    /// ability generates each, in timestamp order (CR 613.7a).
    #[inline]
    pub(in crate::engine) fn static_changes_by_source<'a>(
        &'a self,
        target: ObjectId,
        layer: Layer,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<StaticChange<'a, ability_layers::StaticSource>>, String> {
        static_changes_by_source(self, target, layer, sources)
    }

    /// [`Self::static_changes_by_source`] naming each generating ability
    /// and the change's index among that ability's changes.
    #[inline]
    pub(in crate::engine) fn static_changes_keyed<'a>(
        &'a self,
        target: ObjectId,
        layer: Layer,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<(u64, ability_layers::StaticKey, u32, &'a Change)>, String> {
        static_changes_keyed(self, target, layer, sources)
    }

    /// Each matching change with the variable its static binds to the
    /// recipient while the change is read (CR 611.3a, `Scope::member`).
    #[inline]
    pub(super) fn static_changes_bound<'a>(
        &'a self,
        target: ObjectId,
        layer: Layer,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<StaticChange<'a, (ability_layers::StaticKey, u32)>>, String> {
        static_changes_bound(self, target, layer, sources)
    }

    #[inline]
    pub(in crate::engine) fn static_land_allowance(
        &self,
        player: PlayerId,
        total: &mut Quantity,
    ) -> Result<bool, String> {
        static_land_allowance(self, player, total)
    }

    #[inline]
    pub(in crate::engine) fn static_hand_size(
        &self,
        player: PlayerId,
    ) -> Result<Option<Quantity>, String> {
        static_hand_size(self, player)
    }

    /// CR 614.10: the first permanent, in table order, that makes `player`
    /// skip this if it would begin for them now.
    #[inline]
    pub(in crate::engine) fn static_skip(
        &self,
        player: PlayerId,
        what: TurnPart,
    ) -> Result<Option<ObjectId>, String> {
        static_skip(self, player, what)
    }

    /// The battlefield's static rules plus `target`'s own stack statics,
    /// read from `definition`: the spell's values at the moment the caller
    /// asks about (a live spell, or a proposal's face or face-down values).
    #[inline]
    pub(super) fn spell_static_rules<'a>(
        &'a self,
        target: &'a Object,
        definition: &'a Definition,
        wanted: fn(&StaticRule) -> bool,
    ) -> Result<impl Iterator<Item = (&'a Object, &'a StaticRule)> + 'a, String> {
        spell_static_rules(self, target, definition, wanted)
    }

    /// CR 602.5, 101.2: the widest activation ban on `object` now, for the
    /// one player who can activate its abilities: the object rule's ban and
    /// the ban its controller's player rules put on it. Published per object
    /// (`VisibleObject::activation_ban`), so it holds only while no ability
    /// of a battlefield permanent can be activated by another player (CR
    /// 602.2): the compiler rejects an activation `permission` ("any player
    /// may activate"), and every activation check requires the controller.
    /// Admitting that permission first publishes this ban per activator.
    /// An object off the battlefield, such as a card in hand or a graveyard,
    /// has none. `sources` limits the statics read as in the other
    /// `*_with_sources` queries.
    #[inline]
    pub(in crate::engine) fn activation_ban_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Option<ActivationBan>, String> {
        activation_ban(self, object, sources)
    }

    /// CR 602.5, 101.2: whether `player` can't begin to activate an
    /// ability of `object` now: the object rule's ban on `object` or a ban
    /// `player`'s player rules put on it. "Can't" beats any permission to
    /// activate. Every place an activation can begin reads this.
    #[inline]
    pub(in crate::engine) fn activation_forbidden(
        &self,
        player: PlayerId,
        object: ObjectId,
        mana_ability: bool,
    ) -> Result<bool, String> {
        activation_forbidden(self, player, object, mana_ability)
    }

    /// CR 101.2: the actions `player` can't take now, each once, in
    /// `PlayerAction` order. "Can't" beats any permission or instruction
    /// to take the action. `sources` limits the statics read as in the
    /// other `*_with_sources` queries.
    #[inline]
    pub(crate) fn player_restrictions_with_sources(
        &self,
        player: PlayerId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<PlayerAction>, String> {
        player_restrictions(self, player, sources)
    }

    /// CR 702.11c, 702.18a: the keywords statics give `player` now.
    #[inline]
    pub(in crate::engine) fn player_keywords(
        &self,
        player: PlayerId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<KeywordAbility>, String> {
        player_keywords(self, player, sources)
    }

    /// CR 101.2: whether `player` can't take `action` now. Every place the
    /// action would happen reads this.
    #[inline]
    pub(in crate::engine) fn player_restricted(
        &self,
        player: PlayerId,
        action: PlayerAction,
    ) -> Result<bool, String> {
        player_restricted(self, player, action)
    }

    /// CR 101.2, 205.4e, 601.3, 601.3e, 708.4: whether a rule says `player`
    /// can't cast a spell with `spell`, the characteristics of the proposal's
    /// chosen face or its face-down characteristics. Read where a cast
    /// begins, where a resolution casts, and when a departure rechecks a
    /// proposal (CR 800.4a); never after payment (CR 601.2e).
    ///
    /// (D) A choice that changes a read value is read for each answer as the
    /// cast begins, and the cast then keeps to the legal ones (bestow, CR
    /// 702.103b: `proposals::start`). Prototype (CR 719.3b) needs the same.
    #[inline]
    pub(in crate::engine) fn cast_prohibited(
        &self,
        player: PlayerId,
        spell: &Characteristics,
    ) -> Result<bool, String> {
        cast_prohibited(self, player, spell)
    }

    /// CR 702.61a–c: a completed spell restricts actions anywhere on the
    /// stack, even when a triggered ability is above it.
    #[inline]
    pub(in crate::engine) fn stack_restricts_actions(&self) -> Result<bool, String> {
        stack_restricts_actions(self)
    }

    #[inline]
    pub(in crate::engine) fn has_uncounterable_static(
        &self,
        target: ObjectId,
        caster: PlayerId,
    ) -> Result<bool, String> {
        has_uncounterable_static(self, target, caster)
    }

    /// CR 601.2f: the static changes to `proposed`'s total cost, cast
    /// from `from` (CR 601.2a: where the cast began, never the stack),
    /// with `targets` announced target instances (zero before 601.2c) and
    /// X `x` (CR 601.2b), and whether a reduction among them reads that count.
    #[inline]
    pub(in crate::engine) fn static_cost_changes(
        &self,
        proposed: ObjectId,
        caster: PlayerId,
        from: Zone,
        targets: u32,
        chosen: &[ObjectId],
        x: Option<&Quantity>,
    ) -> Result<(Vec<costs::LockedChange>, bool), String> {
        static_cost_changes(self, proposed, caster, from, targets, chosen, x)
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

    /// CR 601.2f, 602.2b, 605.1a: the changes battlefield statics make to
    /// what `activator` pays to activate an ability of `source` that targets
    /// `targets`, and whether a reduction waits on the targets it chooses.
    #[inline]
    pub(in crate::engine) fn static_activation_changes(
        &self,
        source: ObjectId,
        activator: PlayerId,
        mana_ability: bool,
        keyword: Option<mtg_contracts::ActivationKeyword>,
        targets: &[ObjectId],
    ) -> Result<(Vec<costs::LockedChange>, bool), String> {
        static_activation_changes(self, source, activator, mana_ability, keyword, targets)
    }

    #[inline]
    pub(in crate::engine) fn has_flash_permission(
        &self,
        object: &Object,
        face: CardFace,
        face_down: bool,
        caster: PlayerId,
    ) -> Result<bool, String> {
        has_flash_permission(self, object, face, face_down, caster)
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

fn resolved_changes(
    txn: &RulesTxn,
    object: ObjectId,
) -> impl Iterator<Item = (u64, &ResolvedChange)> {
    resolved_effect_changes(txn, object).map(|(effect, _, change)| (effect.timestamp, change))
}

fn source_rank(txn: &RulesTxn, source: ability_layers::StaticSource) -> u8 {
    // An emblem's timestamp is its own (CR 613.7a), so it ties nothing.
    source
        .object()
        .ok()
        .and_then(|source| txn.current(source).ok())
        .map_or(0, |o| o.keyword_rank)
}

fn resolved_effect_changes(
    txn: &RulesTxn,
    object: ObjectId,
) -> impl Iterator<Item = (&ResolvedEffect, u32, &ResolvedChange)> {
    // CR 611.2c, 400.7a: a resolved change reaches a spell it named.
    let present = txn.current(object).is_ok_and(|o| {
        o.present_on_battlefield()
            || o.zone == Zone::Stack
            || (o.zone == Zone::Exile && o.exiled_face_down.is_none())
    });
    txn.state
        .rules
        .effects
        .iter()
        .filter_map(move |effect| match &effect.kind {
            ResolvedEffectKind::Continuous {
                targets, changes, ..
            } if present && targets.contains(&object) => Some((effect, changes)),
            _ => None,
        })
        .flat_map(|(effect, changes)| {
            (0u32..)
                .zip(changes)
                .map(move |(index, change)| (effect, index, change))
        })
}

fn static_player(
    txn: &RulesTxn,
    expr: &PlayerExpr,
    controller: PlayerId,
    player: PlayerId,
) -> bool {
    match expr {
        PlayerExpr::EachPlayer => txn.is_live(player),
        // CR 102.2-102.3: with no teams, each other player is each opponent.
        expr if expr.is_opponents_of_you() || expr.is_each_other_than_you() => {
            player != controller && txn.is_live(player)
        }
        _ => *expr == PlayerExpr::static_controller() && player == controller,
    }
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
        self.keywords.map_or(crate::query::Tri::Unknown, |kw| {
            kw.contains(&keyword).into()
        })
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

fn spell_values(
    txn: &RulesTxn,
    object: &Object,
    caster: PlayerId,
    definition: &Definition,
    base: Characteristics,
) -> Result<(Object, Characteristics), String> {
    let spell = Object {
        entry_selection: None,
        completion_costs: None,
        controller: caster,
        zone: Zone::Stack,
        ..object.clone()
    };
    let mut characteristics = base;
    txn.defined_power_toughness(&spell, definition, &mut characteristics)?;
    Ok((spell, characteristics))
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

/// What the active player's untap step untaps (CR 502.3).
pub(in crate::engine) struct UntapStepSet {
    pub player: PlayerId,
    pub untaps: Vec<ObjectId>,
    /// Those of `untaps` the player may choose not to untap.
    pub optional: Vec<ObjectId>,
    /// Each limit over `untaps` with its source.
    pub limits: Vec<(ObjectId, UntapLimit)>,
}

fn untap_step_set(txn: &RulesTxn) -> Result<Option<UntapStepSet>, String> {
    let Some(active) = txn.state.rules.active else {
        return Ok(None);
    };
    let tapped = || {
        txn.state
            .rules
            .objects
            .values()
            .filter(|o| o.present_on_battlefield() && o.tapped)
    };
    if tapped().next().is_none() {
        return Ok(Some(UntapStepSet {
            player: active,
            untaps: vec![],
            optional: vec![],
            limits: vec![],
        }));
    }
    let rules = txn.live_static_rules(txn.battlefield_statics(None)?, |r| {
        matches!(r, StaticRule::UntapStep { .. })
    })?;
    // CR 502.3, 611.2a: a resolved skip names the incarnation it bound.
    let skipped = |object: ObjectId| {
        txn.state.rules.effects.iter().any(|effect| {
            matches!(effect.kind, ResolvedEffectKind::UntapSkip { target, of, .. }
                if target == object && of.is_none_or(|player| player == active))
        })
    };
    let mut set = Vec::new();
    // CR 502.3: a Skip names the controller's own untap step, and every
    // permanent here is the active player's.
    'base: for object in tapped().filter(|o| o.controller == active) {
        // CR 701.43a: "your next untap step" is the exerting player's.
        if skipped(object.id) || object.designations.exerted.contains(&active) {
            continue;
        }
        for (source, rule) in &rules {
            if let StaticRule::UntapStep {
                step: UntapStepRule::Skip { affects },
            } = rule
                && txn.declaration_scope(affects, source, object.id)?
            {
                continue 'base;
            }
        }
        set.push(object.id);
    }
    // CR 502.3: "your untap step" is the active player's, and `set` holds
    // only what they control.
    let optional = set
        .iter()
        .copied()
        .filter(|object| {
            rules.iter().any(|(source, rule)| {
                let StaticRule::UntapStep { step } = rule else {
                    return false;
                };
                source.id == *object && *step == UntapStepRule::Optional
            })
        })
        .collect();
    // CR 502.3, 101.2: a limit counts the active player's own permanents
    // left after Skip; a Join addition below is outside every limit.
    let mut limits = vec![];
    for (source, rule) in &rules {
        if let StaticRule::UntapStep {
            step:
                UntapStepRule::Limit {
                    players,
                    filter,
                    maximum,
                },
        } = rule
            && txn.static_player(players, source.controller, active)
        {
            let mut members = vec![];
            for object in &set {
                if txn.declaration_matches(filter, source, *object)? {
                    members.push(*object);
                }
            }
            let maximum = maximum.clone();
            limits.push((source.id, UntapLimit { members, maximum }));
        }
    }
    // CR 502.3: a Join untaps its permanents in the active player's step
    // too, whoever controls them; that step is not their controller's, so
    // no Skip applies.
    let joins = rules
        .iter()
        .filter_map(|(source, rule)| match rule {
            StaticRule::UntapStep {
                step: UntapStepRule::Join { affects, players },
            } if txn.static_player(players, source.controller, active) => Some((source, affects)),
            _ => None,
        })
        .collect::<Vec<_>>();
    for object in tapped().filter(|o| o.controller != active) {
        for (source, affects) in &joins {
            if txn.declaration_scope(affects, source, object.id)? {
                set.push(object.id);
                break;
            }
        }
    }
    Ok(Some(UntapStepSet {
        player: active,
        untaps: set,
        optional,
        limits,
    }))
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
fn reads_keyword(pred: &Pred) -> bool {
    pred.0.iter().any(|atom| match atom {
        Atom::Keyword { .. } | Atom::NotKeyword { .. } => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(reads_keyword),
        _ => false,
    })
}

/// CR 614.12: the entrant's own statics can affect the entrant during
/// lookahead; they are not yet in effect for other objects.
fn enters_apart(txn: &RulesTxn, source: &Object, target: &Object) -> bool {
    (txn.prospective_entry.as_ref()).is_some_and(|entry| entry.entrant == source.id)
        && source.id != target.id
}

/// [`static_matches`], reading `keywords` (the recipient's settled layer-6
/// keywords) for a filter's keyword atoms.
fn scope_matches(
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

fn objects_for_static_counts(txn: &RulesTxn) -> impl Iterator<Item = &Object> {
    let entry = txn.prospective_entry.as_ref();
    txn.state
        .rules
        .objects
        .values()
        .filter(move |object| entry.is_none_or(|entry| entry.entrant != object.id))
        .chain(entry.and_then(|entry| entry.previous.as_ref()))
}

fn static_count(
    txn: &RulesTxn,
    source: &Object,
    set: &SetExpr,
    types: Option<&Layer4<'_>>,
) -> Result<usize, String> {
    Ok(match set {
        SetExpr::One {
            object: Ref::Source,
        } => 1,
        // CR 402.3: only the unfiltered hand size is read.
        SetExpr::Matching {
            zone: ZoneExpr::Hand { of },
            filter,
        } if filter.0.is_empty() => txn
            .objects_for_static_counts()
            .filter(|target| {
                matches!(target.zone, Zone::Hand { owner }
                    if txn.static_player(of, source.controller, owner))
            })
            .count(),
        SetExpr::Matching { zone, filter } => {
            let mut count = 0usize;
            static_members(txn, source, zone, filter, types, |_| count += 1)?;
            count
        }
        _ => 0,
    })
}

/// Visits the characteristics of each public object in `zone` that `filter`
/// matches, read through the same layer as the count (`types`, else each
/// object's layer-4 result). Tokens in a graveyard are not cards (CR 111.7).
fn static_members<'t>(
    txn: &'t RulesTxn,
    source: &Object,
    zone: &ZoneExpr,
    filter: &Pred,
    types: Option<&'t Layer4<'_>>,
    mut visit: impl FnMut(std::borrow::Cow<'t, Characteristics>),
) -> Result<(), String> {
    for target in txn.objects_for_static_counts() {
        let present = match zone {
            ZoneExpr::Battlefield => target.present_on_battlefield(),
            ZoneExpr::Graveyards => matches!(target.zone, Zone::Graveyard { .. }),
            ZoneExpr::Graveyard { of } => {
                matches!(target.zone, Zone::Graveyard { owner }
                if txn.static_player(of, source.controller, owner))
            }
            _ => false,
        };
        if present
            && (!matches!(target.zone, Zone::Graveyard { .. })
                || !txn.state.rules.tokens.contains_key(&target.id.card))
        {
            let characteristics = match types {
                Some(state) => txn.layer4_facts(state, target.id)?,
                None => txn.structural_characteristics(target.id)?,
            };
            if txn.static_predicate(
                filter,
                Holder::of(source),
                target,
                &characteristics,
                target.controller,
            )? {
                visit(characteristics);
            }
        }
    }
    Ok(())
}

fn static_amount(
    txn: &RulesTxn,
    source: &Object,
    amount: &Amount,
    types: Option<&Layer4<'_>>,
) -> Result<Option<Quantity>, String> {
    Ok(match amount {
        Amount::Fixed { value } => Some(value.clone()),
        Amount::CostPayments { options } => {
            Some(history_query::payments(txn, source, options, None)?)
        }
        // CR 607.2i: what the spell that became the source paid.
        Amount::History { query } if let Some(PaidOptions::Own(options)) = query.paid_options() => {
            Some(history_query::payments(txn, source, options, None)?)
        }
        Amount::History { query } if query.static_read() => Some(txn.read_history(
            query,
            history_query::HistoryContext::for_controller(source.controller),
        )?),
        Amount::Count { set } => Some((txn.static_count(source, set, types)? as i64).into()),
        Amount::Times { factor, of } => txn.static_amount(source, of, types)?.map(|mut value| {
            value.multiply(factor);
            value
        }),
        // CR 122.1: counters of one kind on the source; a count of all
        // kinds is rejected at validation (`kir::statics`).
        Amount::CountersOn {
            object: Ref::Source,
            counter: Some(counter),
        } => Some(source.counter_count(counter)),
        Amount::PlayerCounters { player, counter } => {
            Some(txn.static_player_counters(player, source.controller, *counter))
        }
        // CR 700.5: statics admit only their controller's devotion
        // (`kir::statics`).
        Amount::Devotion { player, colors } => {
            if *player != PlayerExpr::static_controller() {
                return Ok(None);
            }
            Some(txn.devotion(source.controller, colors)?)
        }
        // CR 205.2a, 404.2: the card types among the static controller's
        // graveyard cards (`kir::statics`), each type counted once.
        Amount::Distinct {
            set: SetExpr::Matching { zone, filter },
            characteristic: characteristic @ mtg_contracts::kir::DistinctCharacteristic::CardType,
        } if matches!(zone, ZoneExpr::Graveyard { .. }) => {
            let mut members = Vec::new();
            static_members(txn, source, zone, filter, types, |c| members.push(c))?;
            Some(effects::distinct_values(
                *characteristic,
                members.iter().map(AsRef::as_ref),
            )?)
        }
        _ => None,
    })
}

fn cost_amount(
    txn: &RulesTxn,
    source: &Object,
    amount: &Amount,
) -> Result<Option<Quantity>, String> {
    use mtg_contracts::kir::Stat;
    let (set, stat) = match amount {
        // CR 601.2f, 602.2b: use current colors when locking the cost.
        Amount::Distinct {
            set,
            characteristic: characteristic @ mtg_contracts::kir::DistinctCharacteristic::Color,
        } => {
            let members = txn.characteristic_set(source, set)?;
            return effects::distinct_values(*characteristic, members.iter().map(|(_, c)| c))
                .map(Some);
        }
        Amount::CountPlayers { players } if players.is_opponents_of_you() => {
            return Ok(Some(Quantity::from(
                txn.opponents(source.controller).len() as i64
            )));
        }
        greatest @ Amount::Greatest { .. }
            if let Some((set, stat @ (Stat::Power | Stat::Toughness))) =
                greatest.greatest_stat() =>
        {
            (set, stat)
        }
        // CR 400.7: "another" excludes the reader's own incarnation.
        Amount::History { query } if query.read_once() => {
            let context = history_query::HistoryContext {
                source: Some(source.id),
                ..history_query::HistoryContext::for_controller(source.controller)
            };
            return txn.read_history(query, context).map(Some);
        }
        // CR 202.3b, 202.3e: a permanent's or a card's X is zero.
        Amount::Total {
            set,
            stat: Stat::ManaValue,
        } => {
            let mut total = Quantity::zero();
            for (_, c) in txn.characteristic_set(source, set)? {
                total.add(&c.printed_mana_value());
            }
            return Ok(Some(total));
        }
        Amount::Total {
            set,
            stat: stat @ (Stat::Power | Stat::Toughness),
        } => {
            let members = txn.characteristic_set(source, set)?;
            let total = txn.total_stat(members.into_iter().map(|(id, _)| id), *stat)?;
            return Ok(Some(total.max(Quantity::zero())));
        }
        _ => return txn.static_amount(source, amount, None),
    };
    let mut result = Quantity::zero();
    for (id, _) in txn.characteristic_set(source, set)? {
        let current = txn.characteristics(id)?;
        let value = if stat == Stat::Power {
            current.power
        } else {
            current.toughness
        }
        .unwrap_or_else(Quantity::zero);
        result = result.max(value);
    }
    Ok(Some(result.max(Quantity::zero())))
}

fn devotion(txn: &RulesTxn, player: PlayerId, colors: &[Color]) -> Result<Quantity, String> {
    let mut count = Quantity::zero();
    for permanent in txn
        .objects_for_static_counts()
        .filter(|p| p.present_on_battlefield() && p.controller == player)
    {
        let c = &txn.copiable_definition(permanent.id)?.characteristics;
        count.add(&(c.devotion_symbols(colors) as i64).into());
    }
    Ok(count)
}

fn entry_condition(txn: &RulesTxn, entrant: &Object, condition: &Cond) -> Result<bool, String> {
    txn.evaluate_condition(&CondCtx::Entry { entrant }, condition)
}

fn entry_count(txn: &RulesTxn, entrant: &Object, set: &SetExpr) -> Result<usize, String> {
    let SetExpr::Matching {
        zone: ZoneExpr::Battlefield,
        filter,
    } = set
    else {
        return Err("entry condition set has no pre-entry reader".into());
    };
    let mut count = 0;
    for target in txn
        .battlefield_static_sources(None)
        .filter(|target| target.id.card != entrant.id.card)
    {
        let characteristics = txn.structural_characteristics(target.id)?;
        if txn.static_predicate(
            filter,
            Holder::of(entrant),
            target,
            &characteristics,
            target.controller,
        )? {
            count += 1;
        }
    }
    Ok(count)
}

fn entry_candidates(
    txn: &RulesTxn,
    entrant: &Object,
    filter: &Pred,
) -> Result<Vec<ObjectId>, String> {
    let mut candidates = vec![];
    for target in txn
        .battlefield_static_sources(None)
        .filter(|target| target.id.card != entrant.id.card)
    {
        let characteristics = txn.structural_characteristics(target.id)?;
        if txn.static_predicate(
            filter,
            Holder::of(entrant),
            target,
            &characteristics,
            target.controller,
        )? {
            candidates.push(target.id);
        }
    }
    Ok(candidates)
}

fn entry_amount(txn: &RulesTxn, entrant: &Object, amount: &Amount) -> Result<Quantity, String> {
    let count = |n: usize| {
        i64::try_from(n)
            .map(Quantity::from)
            .map_err(|_| "condition count limit".to_string())
    };
    match amount {
        Amount::Fixed { value } => Ok(value.clone()),
        Amount::Count { set } => count(txn.entry_count(entrant, set)?),
        Amount::CountPlayers { players } if players.is_opponents_of_you() => count(
            txn.live_players()
                .into_iter()
                .filter(|p| *p != entrant.controller)
                .count(),
        ),
        // CR 903.4f: read only as an activation's locked life cost.
        Amount::CommanderIdentityColors { .. } => {
            Err("commander identity colors outside an activation's life cost".into())
        }
        _ => Err("entry condition amount has no pre-entry reader".into()),
    }
}

fn static_condition(txn: &RulesTxn, source: &Object, condition: &Cond) -> Result<bool, String> {
    txn.evaluate_condition(
        &CondCtx::Static {
            source,
            types: None,
        },
        condition,
    )
}

fn battlefield_statics<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<(&'a Object, &'a StaticEffect)>, String> {
    Ok(battlefield_statics_keyed(txn, sources)?
        .into_iter()
        .map(|(source, _, effect)| (source, effect))
        .collect())
}

fn battlefield_statics_keyed<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<(&'a Object, ability_layers::StaticKey, &'a StaticEffect)>, String> {
    let setters = txn.land_type_setters(sources);
    let alive = txn.alive_removals(sources)?;
    let screen = setters || !alive.is_empty();
    let mut statics = Vec::new();
    for (source, key, effect) in txn.indexed_battlefield_statics(sources) {
        if screen {
            let first = match effect {
                StaticEffect::Continuous(Lasting { changes, .. }) => {
                    changes.iter().map(Change::layer).min()
                }
                _ => None,
            };
            if !txn.static_exists(source, key, first, &alive, setters)? {
                continue;
            }
        }
        statics.push((source, key, effect));
    }
    Ok(statics)
}

fn static_abilities_in<'a>(
    txn: &'a RulesTxn,
    source: &'a Object,
    zone: FunctioningZone,
) -> Result<impl Iterator<Item = &'a StaticEffect> + 'a, String> {
    Ok(txn
        .copiable_definition(source.id)?
        .static_abilities
        .iter()
        .filter(move |ability| ability.functioning_zone == zone)
        .map(|ability| &ability.effect))
}

fn unpack_static_rule<'a>(
    txn: &RulesTxn,
    source: &Object,
    effect: &'a StaticEffect,
    wanted: fn(&StaticRule) -> bool,
) -> Result<Option<&'a StaticRule>, String> {
    Ok(match effect {
        StaticEffect::Rule { rule, condition }
            if wanted(rule) && txn.rule_holds(source, condition.as_ref())? =>
        {
            Some(rule)
        }
        _ => None,
    })
}

pub(in crate::engine) fn live_battlefield_rules<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
    wanted: fn(&StaticRule) -> bool,
) -> Result<Vec<(&'a Object, &'a StaticRule)>, String> {
    if !txn
        .indexed_battlefield_statics(sources)
        .any(|(_, _, effect)| matches!(effect, StaticEffect::Rule { rule, .. } if wanted(rule)))
    {
        return Ok(Vec::new());
    }
    txn.live_static_rules(txn.battlefield_statics(sources)?, wanted)
}

fn rule_holds(txn: &RulesTxn, source: &Object, condition: Option<&Cond>) -> Result<bool, String> {
    let Some(condition) = condition else {
        return Ok(true);
    };
    txn.evaluate_condition(
        &CondCtx::Rule {
            controller: source.controller,
            source: (source.zone == Zone::Battlefield).then_some(source.id),
        },
        condition,
    )
}

fn condition_holds(
    txn: &RulesTxn,
    source: &Object,
    condition: Option<&Cond>,
) -> Result<bool, String> {
    condition.map_or(Ok(true), |c| txn.static_condition(source, c))
}

fn live_static_rules<'a>(
    txn: &RulesTxn,
    statics: impl IntoIterator<Item = (&'a Object, &'a StaticEffect)>,
    wanted: fn(&StaticRule) -> bool,
) -> Result<Vec<(&'a Object, &'a StaticRule)>, String> {
    let mut rules = vec![];
    for (source, effect) in statics {
        if let Some(rule) = txn.unpack_static_rule(source, effect, wanted)? {
            rules.push((source, rule));
        }
    }
    Ok(rules)
}

fn static_changes_by_source<'a>(
    txn: &'a RulesTxn,
    target: ObjectId,
    layer: Layer,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<StaticChange<'a, ability_layers::StaticSource>>, String> {
    Ok(txn
        .static_changes_bound(target, layer, sources)?
        .into_iter()
        .map(|(time, (key, _), change, member)| (time, key.source, change, member))
        .collect())
}

fn static_changes_keyed<'a>(
    txn: &'a RulesTxn,
    target: ObjectId,
    layer: Layer,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<(u64, ability_layers::StaticKey, u32, &'a Change)>, String> {
    Ok(txn
        .static_changes_bound(target, layer, sources)?
        .into_iter()
        .map(|(time, (key, index), change, _)| (time, key, index, change))
        .collect())
}

fn static_changes_bound<'a>(
    txn: &'a RulesTxn,
    target: ObjectId,
    layer: Layer,
    sources: Option<&'a [CardId]>,
) -> Result<Vec<StaticChange<'a, (ability_layers::StaticKey, u32)>>, String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    if !summary.unresolved {
        let has_layer = match layer {
            Layer::Control => summary.layer_control,
            Layer::Type => summary.layer_type,
            Layer::Color => summary.layer_color,
            Layer::Ability => summary.layer_ability,
            Layer::PowerToughnessSet => summary.layer_pt_set,
            Layer::PowerToughnessModify => summary.layer_pt_mod,
            Layer::Copy | Layer::Text => true,
        };
        if !has_layer {
            return Ok(Vec::new());
        }
    }
    let Ok(target) = txn.current(target) else {
        return Ok(Vec::new());
    };
    // CR 611.3a: off the battlefield only a static whose scope names the
    // object's zone reaches it (`Scope::zone`).
    if !target.present_on_battlefield() && !txn.global_types()?.zoned {
        return Ok(Vec::new());
    }
    let setters = txn.land_type_setters(sources);
    let alive = if layer >= Layer::Ability {
        txn.alive_removals(sources)?
    } else {
        vec![]
    };
    let mut type_layer = None;
    let mut matching = Vec::new();
    for (source, key, effect) in txn.indexed_statics(sources, layer == Layer::Ability) {
        let StaticEffect::Continuous(lasting) = effect else {
            continue;
        };
        let Lasting {
            hold: Open {
                scope: affects,
                condition,
            },
            changes,
        } = lasting;
        if !changes.iter().any(|c| c.layer() == layer)
            || !affects
                .zone()
                .is_none_or(|zone| crate::engine::layers::types::zone_reaches(zone, target))
            || affects.zone().is_none() && !target.present_on_battlefield()
        {
            continue;
        }
        // CR 613.6: the first layer fixes membership across the effect.
        let first = changes
            .iter()
            .map(Change::layer)
            .min()
            .expect("checked static changes");
        let member = match first {
            // Layer 2 is derived by `derived_controllers`; KIR admits a
            // control change only as a static's sole change.
            Layer::Control => return Err("layer-2 static change read by layer".into()),
            // CR 613.8: layer 4 orders its effects by dependency.
            Layer::Type => {
                if type_layer.is_none() {
                    type_layer = Some(txn.type_layer(target.id)?);
                }
                type_layer
                    .as_ref()
                    .is_some_and(|t| t.applied.contains(&key))
            }
            _ => {
                let facts = match first {
                    Layer::Color => txn.structural_characteristics(target.id),
                    _ => txn.color_layer_with_sources(target.id, sources),
                };
                // CR 613.1f-g, 613.4c: a P/T effect's keyword filter reads
                // the keywords layer 6 settled, over the same sources.
                let keywords = match affects.filter() {
                    Some(filter) if first > Layer::Ability && reads_keyword(&filter) => {
                        Some(txn.current_keywords_with_sources(target.id, sources)?)
                    }
                    _ => None,
                };
                scope_matches(
                    txn,
                    affects,
                    source,
                    target,
                    facts?.as_ref(),
                    target.controller,
                    keywords.as_deref(),
                )? && txn.condition_holds(source, condition.as_ref())?
                    && txn.static_exists(source, key, Some(first), &alive, setters)?
            }
        };
        if member {
            // CR 613.3: a characteristic-defining ability applies first.
            let timestamp = match lasting.defines() {
                true => 0,
                false => source
                    .keyword_timestamp
                    .ok_or("missing continuous source timestamp")?,
            };
            matching.extend(
                (0u32..)
                    .zip(changes)
                    .filter(|(_, c)| c.layer() == layer)
                    .map(|(index, change)| (timestamp, (key, index), change, affects.member())),
            );
        }
    }
    // CR 114.4: an emblem's static applies to battlefield permanents with
    // no condition, and nothing removes it (`kir::emblem_static_supported`).
    for (emblem, key, effect) in txn.emblem_statics()? {
        // Player rules are read by player_keywords, outside the layers.
        if matches!(effect, StaticEffect::Rule { .. }) {
            continue;
        }
        let StaticEffect::Continuous(Lasting {
            hold:
                Open {
                    scope:
                        affects @ Scope::Matching {
                            filter,
                            zone: ZoneExpr::Battlefield,
                            ..
                        },
                    condition: None,
                },
            changes,
        }) = effect
        else {
            return Err("emblem static outside its admitted form".into());
        };
        // The layer-4 application was settled with the other type changes.
        if changes.iter().all(|c| c.layer() == Layer::Type) {
            continue;
        }
        // Remaining membership is read on layers 1-5 (CR 613.6).
        if changes.iter().any(|c| c.layer() < Layer::Ability) {
            return Err("emblem static outside its admitted form".into());
        }
        if !target.present_on_battlefield() || !changes.iter().any(|c| c.layer() == layer) {
            continue;
        }
        let facts = txn.color_layer_with_sources(target.id, sources)?;
        if txn.static_predicate(
            filter,
            Holder::resolved(emblem.owner),
            target,
            facts.as_ref(),
            target.controller,
        )? {
            matching.extend(
                (0u32..)
                    .zip(changes)
                    .filter(|(_, c)| c.layer() == layer)
                    .map(|(index, change)| {
                        (emblem.timestamp, (key, index), change, affects.member())
                    }),
            );
        }
    }
    matching.sort_by_key(|(timestamp, (key, _), _, _)| (*timestamp, txn.source_rank(key.source)));
    Ok(matching)
}

fn activation_forbidden(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    mana_ability: bool,
) -> Result<bool, String> {
    let ban = object_activation_ban(txn, object, None)?
        .max(player_activation_ban(txn, player, object, None)?);
    Ok(ban.is_some_and(|ban| ban.covers(mana_ability)))
}

fn activation_ban(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Option<ActivationBan>, String> {
    let Ok(target) = txn.current(object) else {
        return Ok(None);
    };
    if !target.present_on_battlefield() {
        return Ok(None);
    }
    let controller = target.controller;
    Ok(object_activation_ban(txn, object, sources)?
        .max(player_activation_ban(txn, controller, object, sources)?))
}

/// CR 602.5, 109.2: the widest ban `player`'s player rules put on
/// activating `object`'s abilities. A rule with no source description
/// covers every zone; one with a description covers a battlefield
/// permanent whose current characteristics it matches.
fn player_activation_ban(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Option<ActivationBan>, String> {
    let mut widest = None;
    for action in player_restrictions(txn, player, sources)? {
        let PlayerAction::Activate {
            abilities,
            sources: described,
        } = action
        else {
            continue;
        };
        let applies = match &described {
            None => true,
            Some(filter) => {
                txn.current(object)?.present_on_battlefield()
                    && filter
                        .matches_characteristics(&*txn.color_layer_with_sources(object, sources)?)
                        .ok_or("unread activation prohibition filter")?
            }
        };
        if applies {
            widest = widest.max(Some(abilities));
        }
    }
    Ok(widest)
}

/// CR 602.5, 101.2: the widest ban the object rule puts on `object`.
fn object_activation_ban(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Option<ActivationBan>, String> {
    let Ok(target) = txn.current(object) else {
        return Ok(None);
    };
    if !target.present_on_battlefield() {
        return Ok(None);
    }
    // CR 611.2c, 701.35a, 400.7: a resolved ban stays on the incarnation it
    // was installed on, whoever controls it. It is not a static ability, so
    // `sources` (which limits the statics read) does not filter it.
    let resolved = txn
        .state
        .rules
        .effects
        .iter()
        .filter_map(|effect| match effect.kind {
            ResolvedEffectKind::ActivationProhibition { target, abilities } if target == object => {
                Some(abilities)
            }
            _ => None,
        })
        .max();
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.activation_prohibitions {
        return Ok(resolved);
    }
    let mut rules = live_battlefield_rules(txn, sources, |r| {
        matches!(r, StaticRule::ActivationProhibition(_))
    })?
    .into_iter()
    .filter_map(|(source, rule)| match rule {
        StaticRule::ActivationProhibition(ActivationProhibition { affects, abilities }) => {
            Some((source, affects, *abilities))
        }
        _ => None,
    })
    .peekable();
    if rules.peek().is_none() {
        return Ok(resolved);
    }
    // CR 602.5: read as an activation begins, on the object's values then.
    let facts = txn.derived_characteristics_with_sources(target.id, sources)?;
    let keywords = txn.current_keywords_with_sources(target.id, sources)?;
    let mut ban = resolved;
    for (source, affects, abilities) in rules {
        if txn.action_scope_matches(affects, source, target, &facts, &keywords, None)? {
            ban = ban.max(Some(abilities));
        }
    }
    Ok(ban)
}

fn player_restrictions(
    txn: &RulesTxn,
    player: PlayerId,
    sources: Option<&[CardId]>,
) -> Result<Vec<PlayerAction>, String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    let mut actions: Vec<_> = if summary.unresolved || summary.player_restrictions {
        live_battlefield_rules(txn, sources, |r| {
            matches!(r, StaticRule::PlayerRestriction(_))
        })?
        .into_iter()
        .filter_map(|(source, rule)| match rule {
            StaticRule::PlayerRestriction(PlayerRestriction {
                player: who,
                action,
            }) if txn.static_player(who, source.controller, player) => Some(action.clone()),
            _ => None,
        })
        .collect()
    } else {
        Vec::new()
    };
    // CR 608.2h: an installed rule names the players read as it resolved.
    actions.extend(
        txn.state
            .rules
            .effects
            .iter()
            .filter_map(|effect| match &effect.kind {
                ResolvedEffectKind::PlayerRestriction { players, action }
                    if players.contains(&player) =>
                {
                    Some(action.clone())
                }
                _ => None,
            }),
    );
    actions.sort_unstable();
    actions.dedup();
    Ok(actions)
}

fn player_keywords(
    txn: &RulesTxn,
    player: PlayerId,
    sources: Option<&[CardId]>,
) -> Result<Vec<KeywordAbility>, String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    let mut abilities = Vec::new();
    for effect in txn.state.rules.effects.iter() {
        if let ResolvedEffectKind::PlayerKeywords { players, keywords } = &effect.kind
            && players.contains(&player)
        {
            abilities.extend_from_slice(keywords);
        }
    }
    if summary.unresolved || summary.player_keywords {
        let objects = live_battlefield_rules(txn, sources, |r| {
            matches!(r, StaticRule::PlayerKeywords { .. })
        })?
        .into_iter()
        .map(|(source, rule)| (source.controller, rule));
        // CR 114.4: an emblem's rule applies with no condition
        // (`kir::emblem_static_supported`); its owner is "you".
        let emblems = txn
            .emblem_statics()?
            .into_iter()
            .filter_map(|(emblem, _, effect)| match effect {
                StaticEffect::Rule { rule, .. } => Some((emblem.owner, rule)),
                _ => None,
            });
        for (you, rule) in objects.chain(emblems) {
            if let StaticRule::PlayerKeywords {
                player: who,
                keywords,
            } = rule
                && txn.static_player(who, you, player)
            {
                abilities.extend_from_slice(keywords);
            }
        }
    }
    abilities.sort_unstable();
    abilities.dedup();
    Ok(abilities)
}

fn player_restricted(
    txn: &RulesTxn,
    player: PlayerId,
    action: PlayerAction,
) -> Result<bool, String> {
    Ok(player_restrictions(txn, player, None)?.contains(&action))
}

fn cast_prohibited(
    txn: &RulesTxn,
    player: PlayerId,
    spell: &Characteristics,
) -> Result<bool, String> {
    if spell.legendary
        && (spell.has_type(CardKind::Instant) || spell.has_type(CardKind::Sorcery))
        && !controls_legend_to_cast(txn, player)?
    {
        return Ok(true);
    }
    for action in player_restrictions(txn, player, None)? {
        if let PlayerAction::Cast { spells, after } = action
            && spells
                .matches_characteristics(spell)
                .ok_or("unread cast prohibition filter")?
            && (after == 0 || casts_this_turn(txn, player, spells)? >= i64::from(after).into())
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// CR 601.2i: how many spells `spells` matches `player` has cast this turn. A
/// spell still being cast isn't one of them.
fn casts_this_turn(txn: &RulesTxn, player: PlayerId, spells: Pred) -> Result<Quantity, String> {
    use history_query::HistoryContext;
    use mtg_contracts::kir::{HistoryCast, HistoryPlayer, HistoryQuery, HistoryWindow};
    let filter = HistoryCast {
        spell: spells,
        ..HistoryCast::default()
    };
    let query = HistoryQuery::casts(HistoryWindow::Turn, HistoryPlayer::Controller, filter);
    txn.read_history(&query, HistoryContext::for_controller(player))
}

/// CR 205.4e: a legendary instant or sorcery needs a legendary creature or
/// planeswalker under the caster's control, read after layer 4.
fn controls_legend_to_cast(txn: &RulesTxn, player: PlayerId) -> Result<bool, String> {
    for o in txn.state.rules.objects.values() {
        if !o.present_on_battlefield() || o.controller != player {
            continue;
        }
        let c = txn.structural_characteristics(o.id)?;
        if c.legendary && (c.has_type(CardKind::Creature) || c.has_type(CardKind::Planeswalker)) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn static_land_allowance(
    txn: &RulesTxn,
    player: PlayerId,
    total: &mut Quantity,
) -> Result<bool, String> {
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.additional_land_plays {
        return Ok(false);
    }
    for (source, effect) in txn.battlefield_statics(None)? {
        if let Some(StaticRule::AdditionalLandPlays {
            player: who,
            allowance,
        }) = txn.unpack_static_rule(source, effect, |r| {
            matches!(r, StaticRule::AdditionalLandPlays { .. })
        })? && txn.static_player(who, source.controller, player)
        {
            match allowance {
                Allowance::Unlimited => return Ok(true),
                Allowance::Additional { count } => total.add(count),
            }
        }
    }
    Ok(false)
}

fn static_skip(
    txn: &RulesTxn,
    player: PlayerId,
    what: TurnPart,
) -> Result<Option<ObjectId>, String> {
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.skips {
        return Ok(None);
    }
    let rules = txn.live_static_rules(txn.battlefield_statics(None)?, |r| {
        matches!(r, StaticRule::Skip { .. })
    })?;
    let mut found = rules.into_iter().filter(|(source, rule)| {
        matches!(rule, StaticRule::Skip { player: who, what: skipped }
            if *skipped == what && txn.static_player(who, source.controller, player))
    });
    Ok(found.next().map(|(source, _)| source.id))
}

fn static_hand_size(txn: &RulesTxn, player: PlayerId) -> Result<Option<Quantity>, String> {
    let mut changes: Vec<_> = txn
        .live_static_rules(txn.battlefield_statics(None)?, |r| {
            matches!(r, StaticRule::MaximumHandSize { .. })
        })?
        .into_iter()
        .filter_map(|(source, rule)| {
            let StaticRule::MaximumHandSize {
                player: who,
                change,
            } = rule
            else {
                return None;
            };
            txn.static_player(who, source.controller, player)
                .then_some((
                    (source.keyword_timestamp.unwrap_or(0), source.keyword_rank),
                    change,
                ))
        })
        .collect();
    for effect in txn.state.rules.effects.iter() {
        if let ResolvedEffectKind::MaximumHandSize { players, change } = &effect.kind
            && players.contains(&player)
        {
            changes.push(((effect.timestamp, 0), change));
        }
    }
    // CR 613.7m: one controller's ties stay in object-table order, as in the
    // layers.
    changes.sort_by_key(|(timestamp, _)| *timestamp);
    let mut size = Some(Quantity::from(7));
    for (_, change) in changes {
        match change {
            HandSizeChange::Unlimited => size = None,
            HandSizeChange::Set { size: new } => size = Some(new.clone()),
            HandSizeChange::Adjust { delta } => {
                if let Some(size) = &mut size {
                    size.add(delta);
                }
            }
        }
    }
    Ok(size.map(|size| size.max(Quantity::zero())))
}

fn spell_static_rules<'a>(
    txn: &'a RulesTxn,
    target: &'a Object,
    definition: &'a Definition,
    wanted: fn(&StaticRule) -> bool,
) -> Result<impl Iterator<Item = (&'a Object, &'a StaticRule)> + 'a, String> {
    // CR 601.2f, 708.4: a spell's own statics are those of the values it
    // has, so a face-down proposal has none of its printed face's.
    let own = definition
        .static_abilities
        .iter()
        .filter(|ability| ability.functioning_zone == FunctioningZone::Stack)
        .map(move |ability| (target, &ability.effect));
    Ok(txn
        .live_static_rules(
            txn.battlefield_statics(None)?.into_iter().chain(own),
            wanted,
        )?
        .into_iter())
}

fn stack_restricts_actions(txn: &RulesTxn) -> Result<bool, String> {
    for entry in &txn.state.rules.stack {
        let Some(source) = entry.source.and_then(|source| txn.current(source).ok()) else {
            continue;
        };
        if entry.kind.is_spell()
            && txn.stack_entry_complete(entry)
            && txn
                .static_abilities_in(source, FunctioningZone::Stack)?
                .any(|effect| {
                    matches!(
                        effect,
                        StaticEffect::Rule {
                            rule: StaticRule::RestrictStackActions,
                            condition: None,
                        }
                    )
                })
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn has_uncounterable_static(
    txn: &RulesTxn,
    target: ObjectId,
    caster: PlayerId,
) -> Result<bool, String> {
    let definition = txn.copiable_definition(target)?;
    // CR 611.3a: the spell's values on the stack.
    let (object, characteristics) = txn.spell_values(
        txn.current(target)?,
        caster,
        definition,
        txn.color_layer(target)?.into_owned(),
    )?;
    let x = txn.spell_x_on_stack(target);
    for (source, rule) in txn.spell_static_rules(&object, definition, |r| {
        matches!(r, StaticRule::CantBeCountered { .. })
    })? {
        if let StaticRule::CantBeCountered { affects } = rule
            && txn.action_scope_matches(affects, source, &object, &characteristics, &[], x)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn static_cost_changes(
    txn: &RulesTxn,
    proposed: ObjectId,
    caster: PlayerId,
    from: Zone,
    targets: u32,
    chosen: &[ObjectId],
    x: Option<&Quantity>,
) -> Result<(Vec<costs::LockedChange>, bool), String> {
    let object = txn
        .state
        .rules
        .objects
        .get(&proposed.card)
        .ok_or("missing spell object")?;
    let face_down = txn.is_face_down(proposed);
    let object = Object {
        id: proposed,
        controller: caster,
        face_down: FaceDown::cast(txn, object.id.card, face_down)?,
        ..object.clone()
    };
    let definition = txn.proposal_definition(proposed, face_down)?;
    // CR 601.2f, 601.3e: the spell's values as it is cast.
    let (object, characteristics) = txn.spell_values(
        &object,
        caster,
        definition,
        txn.proposal_characteristics(&object, &definition.characteristics)?
            .into_owned(),
    )?;
    let mut changes = Vec::new();
    let mut reduced_by_targets = false;
    for (source, rule) in txn.spell_static_rules(&object, definition, |r| {
        matches!(r, StaticRule::SpellCost { .. })
    })? {
        let StaticRule::SpellCost {
            affects,
            caster: who,
            change,
            multiplier,
            targets: wanted,
            cast_from,
            cast_if,
        } = rule
        else {
            continue;
        };
        if txn.static_player(who, source.controller, caster)
            && txn.action_scope_matches(affects, source, &object, &characteristics, &[], x)?
            // CR 601.2a: the zone the cast began in, "your" zones the
            // static controller's.
            && cast_from.is_none_or(|origin| {
                let (zone, not) = match origin {
                    CastOrigin::From { zone } => (Some(zone), None),
                    CastOrigin::NotFrom { zone } => (None, Some(zone)),
                };
                triggers::cast_zone_holds(zone, not, from, source.controller)
            })
            // CR 601.2f: the Nth such spell this turn; this cast is not
            // yet in the turn's history.
            && txn.condition_holds(source, cast_if.as_ref())?
        {
            // CR 601.2c, 601.2f: "if it targets [a permanent]" reads the
            // targets announced; before them the quote is a bound.
            if let Some(wanted) = wanted {
                reduced_by_targets |= matches!(change, SpellCostChange::Reduce { .. });
                if !txn.chosen_target_in(wanted, source, chosen)? {
                    continue;
                }
            }
            let mut change = change.clone();
            if let Some(amount) = multiplier {
                let multiplier = match amount {
                    // CR 601.2c, 601.2f, 115.3: the spell being cast's
                    // announced target instances, beyond the first few.
                    Amount::SpellTargets { beyond } => {
                        reduced_by_targets |= matches!(change, SpellCostChange::Reduce { .. });
                        Quantity::from(i64::from(targets.saturating_sub(*beyond)))
                    }
                    _ => txn
                        .cost_amount(source, amount)?
                        .ok_or("invalid static cost multiplier")?,
                };
                let mana = change.mana_mut();
                *mana = mana.times(&multiplier)?;
            }
            changes.push(costs::LockedChange::capture(txn, source.id, change));
        }
    }
    // CR 601.2f, 611.2f: and the changes resolved rules make to it.
    let cast = spell_gifts::SpellCast {
        caster,
        from,
        characteristics: std::borrow::Cow::Borrowed(&characteristics),
        entry: (txn.state.rules.stack.iter())
            .find(|entry| entry.kind.is_spell() && entry.source == Some(proposed))
            .map(|entry| entry.id),
    };
    for (effect, gives) in cast.rules(txn) {
        if let SpellGift::Cost { change, times } = gives {
            let mut change = change.clone();
            if let Some(times) = times {
                let mana = change.mana_mut();
                *mana = mana.times(times)?;
            }
            changes.push(costs::LockedChange::installed(&effect.origin, change));
        }
    }
    Ok((changes, reduced_by_targets))
}

fn static_activation_changes(
    txn: &RulesTxn,
    source: ObjectId,
    activator: PlayerId,
    mana_ability: bool,
    keyword: Option<mtg_contracts::ActivationKeyword>,
    targets: &[ObjectId],
) -> Result<(Vec<costs::LockedChange>, bool), String> {
    let target = txn.current(source)?;
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.activation_costs {
        return Ok((vec![], false));
    }
    let mut rules = txn
        .live_static_rules(txn.battlefield_statics(None)?, |r| {
            matches!(r, StaticRule::ActivationCost { .. })
        })?
        .into_iter()
        .filter_map(|(static_source, rule)| match rule {
            StaticRule::ActivationCost {
                affects,
                abilities,
                activator: who,
                change,
                keyword: named,
                targets: chosen,
            } if abilities.covers(mana_ability)
                && named.is_none_or(|named| keyword == Some(named))
                && txn.static_player(who, static_source.controller, activator)
                // `Anywhere` (KIR admits it only with a keyword and no
                // filter): the ability wherever it functions.
                && affects.zone().is_none_or(|zone| {
                    *zone == ZoneExpr::Anywhere
                        || crate::engine::layers::types::zone_reaches(zone, target)
                }) =>
            {
                Some((static_source, affects, change, chosen))
            }
            _ => None,
        })
        .peekable();
    if rules.peek().is_none() {
        return Ok((vec![], false));
    }
    // CR 601.2f, 602.2b: read as the cost is determined, on the source's
    // values then, in whatever zone the ability functions.
    let facts = txn.derived_characteristics_with_sources(target.id, None)?;
    let keywords = txn.current_keywords(target.id)?;
    let mut changes = Vec::new();
    let mut reduced_by_targets = false;
    for (static_source, affects, change, chosen) in rules {
        if !txn.action_scope_matches(affects, static_source, target, &facts, &keywords, None)? {
            continue;
        }
        if let Some(chosen) = chosen {
            // CR 115.1, 601.2c: "that target [this]": some chosen target is
            // in the scope.
            reduced_by_targets |= matches!(change, SpellCostChange::Reduce { .. });
            if !txn.chosen_target_in(chosen, static_source, targets)? {
                continue;
            }
        }
        changes.push(costs::LockedChange::capture(
            txn,
            static_source.id,
            change.clone(),
        ));
    }
    Ok((changes, reduced_by_targets))
}

fn has_flash_permission(
    txn: &RulesTxn,
    object: &Object,
    face: CardFace,
    face_down: bool,
    caster: PlayerId,
) -> Result<bool, String> {
    let from = object.zone;
    let object = Object {
        id: ObjectId { face, ..object.id },
        controller: caster,
        face_down: FaceDown::cast(txn, object.id.card, face_down)?,
        ..object.clone()
    };
    // CR 708.4: a face-down cast reads the face-down spell's values, its
    // statics included.
    let definition = txn.proposal_definition(object.id, face_down)?;
    let (object, characteristics) = txn.spell_values(
        &object,
        caster,
        definition,
        txn.proposal_characteristics(&object, &definition.characteristics)?
            .into_owned(),
    )?;
    for (source, rule) in txn.spell_static_rules(&object, definition, |r| {
        matches!(r, StaticRule::CastAsThoughFlash { .. })
    })? {
        if let StaticRule::CastAsThoughFlash {
            affects,
            caster: who,
        } = rule
            && txn.static_player(who, source.controller, caster)
            && txn.action_scope_matches(affects, source, &object, &characteristics, &[], None)?
        {
            return Ok(true);
        }
    }
    let cast = spell_gifts::SpellCast {
        caster,
        from,
        characteristics: std::borrow::Cow::Borrowed(&characteristics),
        entry: None,
    };
    let flash = |(_, gives): (_, &SpellGift)| matches!(gives, SpellGift::AsThoughFlash);
    Ok(cast.rules(txn).any(flash))
}
