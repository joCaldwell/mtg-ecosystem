//! Live continuous effects and rule changes (CR 604, 611.3, 613).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::BeginningStep;
use std::borrow::Cow;

mod amounts;
mod combat;
mod continuous;
mod damage;
mod entry;
mod grants;
mod replacement;
mod scopes;
mod spells;

pub use amounts::{cda_amount, pt_modifier_amount};
pub(super) use amounts::{condition_amount, condition_set};
use amounts::{condition_supported, layered_predicate, predicate_in_layer, pt_operand};
pub use combat::{
    BlockRestriction, CombatRequirement, ContributionValue, CostContribution, CostDeclaration,
    Declaration, UntapStepRule,
};
use combat::{block_restriction_valid, validate_combat_rule};
use continuous::{layer4_scope, validate_continuous, validate_define_power_toughness};
use damage::validate_damage_rule;
pub use damage::{
    DamageEvent, DamageKindFilter, DamageModification, DamageRecipients, PreventionAmount,
    PreventionShield, PreventionSources, ResolvedPrevention, damage_recipient_types_proved,
    damage_source_pred_valid, prevention_follow_up_valid,
};
pub(crate) use entry::entry_choice;
pub(super) use entry::entry_pred;
pub use entry::{
    AnchorOption, EntryChoiceSpec, EntryCopyCounter, entry_counter_kind, entry_tap_filter,
};
use entry::{choice_predicate_linked, validate_entry};
use grants::{borrowed_abilities_supported, graveyard_grant};
pub use grants::{
    borrowed_activated_supported, borrowed_mana_supported, emblem_static_supported,
    emblem_triggered_supported, granted_activated_supported, granted_creator_refused,
    granted_mana_supported, granted_program_creates_trigger, granted_triggered_supported,
};
pub(super) use grants::{held_trigger_supported, reads_linked};
use replacement::validate_replacement_rule;
pub use replacement::{
    CounterRecipients, QuantityEvent, ReplacementOrigin, TokenAugmentCount, TokenChange,
};
pub(crate) use scopes::declaration_pred_valid;
pub(super) use scopes::enchants_player;
use scopes::{action_scope_valid, declaration_scope_valid, host_bound, scope_valid};
use spells::validate_spell_or_player_rule;
pub use spells::{
    ActivationBan, ActivationProhibition, Allowance, CastOrigin, HandSizeChange, LookAudience,
    PlayerAction, PlayerRestriction, SpellAbilityGrant, SpellCostChange, SpellRule, SpellRuleGift,
    TapKeyword, activation_cost_change_supported, cast_spell_filter_admitted,
    cast_trigger_admitted, program_grants_ability,
};
pub(crate) use spells::{cost_amount, counts_all_counter_kinds};

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum Scope {
    /// The source itself in the zone named by the rule.
    Source,
    Matching {
        filter: Pred,
        /// CR 611.3a, 613.1: the variable bound to each object a static
        /// continuous effect applies to while its changes are read
        /// (`Ref::BoundVar`), as in "its mana value". Only a static
        /// `Continuous` effect's `affects` binds one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        member: Option<u32>,
        /// CR 109.2, 109.2a-b, 611.3a: the zone whose objects a static
        /// continuous effect reaches. Only a `Continuous` effect names a zone
        /// other than the battlefield (`Stack` for "spells", `NotBattlefield`
        /// for "cards that aren't on the battlefield").
        #[serde(
            default = "ZoneExpr::battlefield",
            skip_serializing_if = "ZoneExpr::is_battlefield"
        )]
        zone: ZoneExpr,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum StaticEffect {
    ChooseOnEntry {
        choice: EntryChoiceSpec,
    },
    /// CR 707.5, 614.1c: as this permanent enters, its controller has it
    /// enter as a copy of a permanent matching `choices` on the battlefield
    /// as it was before the entry; with `optional`, they may decline.
    /// `exceptions` modify the copied values (CR 707.9b). When a copy is
    /// chosen it enters `tapped` and with `counters` (CR 707.9e), and with a
    /// `duration` the copy ends then (CR 611.2a, 514.2); none of these is
    /// copiable.
    EnterAsCopy {
        choices: Pred,
        optional: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exceptions: Vec<CopyException>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counters: Vec<EntryCopyCounter>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        tapped: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<crate::Duration>,
    },
    /// CR 614.1d, 614.12: the entrant matching this scope enters tapped.
    /// A self-entry condition reads the common prior battlefield.
    EntersTapped {
        affects: Scope,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<Cond>,
    },
    /// CR 614.1c, 723.3a: the source enters with `designation`. Only the
    /// prepared designation is admitted; the mark needs a prepare spell.
    EntersDesignated {
        designation: ObjectDesignation,
    },
    PayLifeOrEnterTapped {
        amount: Quantity,
    },
    /// CR 614.12, 701.20a: the entering controller may reveal one card
    /// matching `filter` from their hand; otherwise it enters tapped.
    RevealOrEnterTapped {
        filter: Pred,
    },
    /// CR 122.6, 614.1c–d, 614.12: the source's own entry or a group
    /// of entrants matched by an existing permanent. One placement per kind.
    EntersWithCounters {
        affects: Scope,
        kind: CounterKind,
        amount: Amount,
        /// CR 400.7d, 614.12: the cast of the incoming permanent spell.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<Cond>,
    },
    /// CR 107.3m, 122.6: X comes from the resolving permanent spell.
    EntersWithAnnouncedXCounters {
        kind: CounterKind,
    },
    Continuous {
        affects: Scope,
        changes: Vec<Change>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<Cond>,
    },
    Rule {
        rule: StaticRule,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<Cond>,
    },
    /// CR 604.3, 613.4a, 208.2a: a characteristic-defining ability that
    /// sets the source's power and/or toughness in layer 7a. It functions
    /// in every zone (`FunctioningZone::Any`) and is read whenever the value
    /// is looked at, never locked in. An absent stat keeps its printed value.
    DefinePowerToughness {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        power: Option<Amount>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        toughness: Option<Amount>,
    },
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "rule", rename_all = "snake_case", deny_unknown_fields)]
pub enum StaticRule {
    CostContribution {
        contribution: CostContribution,
    },
    Combat {
        affects: Scope,
        requirement: CombatRequirement,
    },
    CantBeCountered {
        affects: Scope,
    },
    RestrictStackActions,
    Replacement {
        effect: ReplacementRule,
    },
    SpellCost {
        affects: Scope,
        caster: PlayerExpr,
        change: SpellCostChange,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        multiplier: Option<Amount>,
        /// CR 601.2c, 601.2f: the change applies only when some object
        /// target the spell announced is in this scope.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        targets: Option<Scope>,
        /// CR 601.2a, 601.2f: the change applies only to a spell cast from
        /// (or not from) this zone, read from where the cast began.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cast_from: Option<CastOrigin>,
        /// CR 601.2f: "the Nth [spell] you cast each turn": the caster's
        /// earlier casts this turn the affects filter matches number N-1.
        /// The cast being made is recorded only once it is paid for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cast_if: Option<Cond>,
    },
    MaximumHandSize {
        player: PlayerExpr,
        change: HandSizeChange,
    },
    AdditionalLandPlays {
        player: PlayerExpr,
        allowance: Allowance,
    },
    /// CR 603.2d: when `cause` causes a triggered ability of a permanent
    /// in `affects` to trigger, that ability triggers `count` additional
    /// times. `cause` is read as a trigger's event is, with "you" this
    /// static's controller.
    AdditionalTriggers {
        affects: Scope,
        cause: EventPattern,
        count: u32,
    },
    /// CR 401.5: look at or reveal the top card of each named player's library.
    LookPermission {
        player: PlayerExpr,
        audience: LookAudience,
    },
    /// CR 702.94a: its owner may reveal this card as they draw it, if it is
    /// the first card they drew this turn. It functions in hand.
    RevealAsDrawn,
    /// CR 406.3, 607.2a: this permanent's controller may look at the cards
    /// exiled face down with it ("You may look at cards exiled with ~";
    /// hideaway's grant, CR 702.75a). A player allowed once keeps looking
    /// while the card stays in exile.
    LinkedExileLook,
    /// CR 113.6m, 611.3: permit playing cards in the stated zone.
    PlayPermission {
        zone: PlayZone,
        affects: Scope,
        action: PlayAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        use_limit: Option<TurnUseLimit>,
        /// CR 118.9, 601.2f-h: what a graveyard cast under it pays.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost: Option<PermissionCost>,
    },
    CastAsThoughFlash {
        affects: Scope,
        caster: PlayerExpr,
    },
    /// CR 509.1b, 613.11: a block restriction on the affected creatures,
    /// read from current characteristics (including keywords and power) of
    /// the affected creature and its counterpart at each declaration.
    Block {
        affects: Scope,
        restriction: BlockRestriction,
    },
    /// CR 508.1b-c: the affected creatures can't attack `defender` or,
    /// when printed, planeswalkers that player controls.
    AttackRestriction {
        #[serde(default, skip_serializing_if = "crate::is_false")]
        planeswalkers: bool,
        affects: Scope,
        defender: PlayerExpr,
    },
    /// CR 508.1c, 509.1b: no more than `maximum` creatures can be declared
    /// attacking or blocking in each player's declaration. With `defender`
    /// (attacks only), it counts only creatures attacking that player, not
    /// that player's planeswalkers (CR 802.3a). CR 802.4b: a block limit
    /// counts one defending player's blockers, each creature once.
    DeclarationLimit {
        declaration: Declaration,
        maximum: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        defender: Option<PlayerExpr>,
    },
    /// CR 508.1h–j, 509.1d–f: lock one cost for each affected creature,
    /// even if it blocks several attackers. Read the multiplier at lock.
    DeclarationCost {
        declaration: CostDeclaration,
        affects: Scope,
        mana: crate::ManaCost,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hybrid_mana: Vec<crate::ColorHybridSymbol>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        multiplier: Option<Amount>,
    },
    /// CR 615.1, 615.10: a static prevention effect applied to each matching
    /// damage event once, under the affected recipient's choice (CR 616.1).
    PreventDamage {
        event: DamageEvent,
        prevent: PreventionAmount,
        /// CR 615.5: what this prevention does after it prevents damage.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<Box<Node>>,
    },
    /// CR 614.9: redirect the whole event to the source or its attached host.
    RedirectDamage {
        event: DamageEvent,
        to: Ref,
    },
    /// CR 614.1a, 120.8: "deals double/that much plus N damage instead" for
    /// each matching nonzero damage event, ordered with prevention under
    /// CR 616.1.
    ModifyDamage {
        event: DamageEvent,
        change: DamageModification,
    },
    /// CR 614.1a, 614.16: "If [an effect] would create one or more tokens
    /// / put one or more counters ..., [it creates/puts] [changed] that many
    /// instead." Each instance applies once to each event (CR 614.5); the
    /// affected player or controller orders several (CR 616.1).
    ModifyQuantity {
        event: QuantityEvent,
        change: crate::QuantityModification,
    },
    /// CR 111.1, 614.1a, 614.16: "If one or more [`tokens`] tokens would be
    /// created under your control, [change] instead." `tokens` admits only
    /// `Type`/`Subtype` atoms, read on the proposed token's copiable values;
    /// empty matches every token. Each instance applies once to each
    /// creation (CR 614.5); the creator orders instances that don't commute
    /// (CR 616.1).
    ModifyTokens {
        origin: ReplacementOrigin,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tokens: Vec<Atom>,
        change: TokenChange,
    },
    /// CR 615.12: matching damage can't be prevented. No admitted
    /// prevention effect has an additional effect, so none applies and no
    /// prevention shield is reduced.
    DamageCantBePrevented {
        event: DamageEvent,
    },
    /// CR 602.5, 101.2: activated abilities of the affected permanents
    /// can't be activated.
    ActivationProhibition(ActivationProhibition<Scope>),
    /// CR 601.2f, 602.2b, 605.1a: activated abilities of the affected
    /// permanents (`abilities` says whether mana abilities are in) cost
    /// `change` less when `activator` activates them. The change joins the
    /// ability's own changes in its cost lock. A `keyword` rule ("equip
    /// abilities you activate") reaches only abilities of that keyword, and
    /// its scope may name no permanent (`Anywhere`, empty filter), reaching
    /// the ability wherever it functions. A `targets` rule ("that target
    /// this creature") applies only when the activation targets an object
    /// in that scope, read as its total locks after targets.
    ActivationCost {
        affects: Scope,
        abilities: ActivationBan,
        activator: PlayerExpr,
        change: SpellCostChange,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyword: Option<crate::ActivationKeyword>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        targets: Option<Scope>,
    },
    /// CR 101.2: the affected players can't take an action.
    PlayerRestriction(PlayerRestriction),
    /// CR 702.11c, 702.18a: the affected players have hexproof or shroud.
    PlayerKeywords {
        player: PlayerExpr,
        keywords: Vec<KeywordAbility>,
    },
    /// CR 113.10, 601.2i: matching spells have a cast-trigger ability.
    SpellAbility(SpellAbilityGrant),
    /// CR 502.3: a rule the untap step reads as the active player
    /// determines which of their permanents untap. Only the untap step reads
    /// it; an untap by an effect or a cost does not.
    UntapStep {
        step: UntapStepRule,
    },
    /// CR 614.10, 500.11: each of these players' turns proceeds past `step`
    /// as though it didn't exist. Read only as a turn would proceed into the
    /// step, so a step that has begun is never skipped.
    SkipStep {
        player: PlayerExpr,
        step: BeginningStep,
    },
}

/// The member variable of [`PlayerExpr::each_other_than`].
const EACH_OTHER_VAR: u32 = 0;

impl PlayerExpr {
    /// CR 102.2-102.3: "each other player" than `player`: every player but
    /// them, a teammate included, so it is never read as opponents.
    pub fn each_other_than(player: Self) -> Self {
        Self::Where {
            players: Box::new(Self::EachPlayer),
            var: EACH_OTHER_VAR,
            condition: Box::new(Cond::Not {
                condition: Box::new(Cond::Among {
                    player: Self::Is {
                        who: Ref::BoundVar { id: EACH_OTHER_VAR },
                    },
                    players: player,
                }),
            }),
        }
    }

    /// Whether this is [`Self::each_other_than`] the static's controller.
    pub fn is_each_other_than_you(&self) -> bool {
        *self == Self::each_other_than(Self::static_controller())
    }

    /// CR 109.5: the controller of a live static source.
    pub fn static_controller() -> Self {
        Self::Is {
            who: Ref::Controller {
                role: ControllerRole::StaticController,
            },
        }
    }
}

impl Scope {
    /// The objects matching `filter`, binding no member.
    pub fn matching(filter: Pred) -> Self {
        Self::Matching {
            filter,
            member: None,
            zone: ZoneExpr::Battlefield,
        }
    }

    /// The zone a matching scope reaches; the source's own zone otherwise.
    pub fn zone(&self) -> Option<&ZoneExpr> {
        match self {
            Self::Matching { zone, .. } => Some(zone),
            Self::Source => None,
        }
    }

    /// CR 301.5, 303.4: the object the source is attached to, when it
    /// matches `filter` ("enchanted creature", "equipped creature"). The
    /// host atom comes first; [`Self::attachment`] reads only that spelling.
    pub fn attached(filter: Pred) -> Self {
        let mut atoms = Vec::with_capacity(filter.0.len() + 1);
        atoms.push(Atom::Is {
            object: Ref::AttachedTo,
        });
        atoms.extend(filter.0);
        Self::matching(Pred(atoms))
    }

    /// The rest of an attachment scope's filter ([`Self::attached`]): a
    /// `Matching` scope binding no member whose first atom is the host.
    pub fn attachment(&self) -> Option<&[Atom]> {
        match self {
            Self::Matching {
                filter,
                member: None,
                zone: ZoneExpr::Battlefield,
            } => match filter.0.split_first() {
                Some((
                    Atom::Is {
                        object: Ref::AttachedTo,
                    },
                    rest,
                )) => Some(rest),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether this scope is every object matching its filter: neither the
    /// source nor the object it is attached to.
    pub fn is_set(&self) -> bool {
        matches!(self, Self::Matching { .. }) && self.attachment().is_none()
    }

    /// The facts each member must have: an attachment scope's filter
    /// without its host atom, which the checker reads separately.
    pub fn filter(&self) -> Option<Cow<'_, Pred>> {
        match self {
            Self::Source => None,
            Self::Matching { filter, .. } => Some(match self.attachment() {
                Some(rest) => Cow::Owned(Pred(rest.to_vec())),
                None => Cow::Borrowed(filter),
            }),
        }
    }

    /// The variable this scope binds to each affected object.
    pub fn member(&self) -> Option<u32> {
        match self {
            Self::Matching { member, .. } => *member,
            Self::Source => None,
        }
    }
}

impl StaticRule {
    /// Every scope the rule names. A rule binds no member (CR 611.3a reads
    /// a member only while a continuous effect's changes apply), so the
    /// checker rejects one here; this match is exhaustive so a new scope
    /// holder can't escape that check.
    fn scopes(&self) -> Vec<&Scope> {
        match self {
            Self::Combat { affects, .. }
            | Self::CantBeCountered { affects }
            | Self::PlayPermission { affects, .. }
            | Self::CastAsThoughFlash { affects, .. }
            | Self::Block { affects, .. }
            | Self::AttackRestriction { affects, .. }
            | Self::DeclarationCost { affects, .. }
            | Self::ActivationProhibition(ActivationProhibition { affects, .. })
            | Self::UntapStep {
                step: UntapStepRule::Skip { affects } | UntapStepRule::Join { affects, .. },
            } => vec![affects],
            Self::UntapStep {
                step: UntapStepRule::Limit { .. },
            }
            | Self::DeclarationLimit { .. } => vec![],
            Self::ActivationCost {
                affects, targets, ..
            }
            | Self::SpellCost {
                affects, targets, ..
            } => std::iter::once(affects).chain(targets).collect(),
            Self::AdditionalTriggers { affects, .. } => vec![affects],
            Self::Replacement { effect } => match effect {
                ReplacementRule::Move { affects, .. }
                | ReplacementRule::Destroyed { affects, .. } => vec![affects],
                ReplacementRule::Damage { .. } | ReplacementRule::Destruction { .. } => vec![],
            },
            Self::PreventDamage { event, .. }
            | Self::RedirectDamage { event, .. }
            | Self::ModifyDamage { event, .. }
            | Self::DamageCantBePrevented { event } => event.scopes().collect(),
            Self::RestrictStackActions
            | Self::CostContribution { .. }
            | Self::MaximumHandSize { .. }
            | Self::LookPermission { .. }
            | Self::RevealAsDrawn
            | Self::LinkedExileLook
            | Self::AdditionalLandPlays { .. }
            | Self::SkipStep { .. }
            | Self::ModifyQuantity { .. }
            | Self::ModifyTokens { .. }
            | Self::PlayerRestriction(_)
            | Self::PlayerKeywords { .. }
            | Self::SpellAbility(_) => vec![],
        }
    }
}

impl StaticEffect {
    pub fn rule(rule: StaticRule) -> Self {
        Self::Rule {
            rule,
            condition: None,
        }
    }

    pub fn continuous(affects: Scope, changes: Vec<Change>) -> Self {
        Self::Continuous {
            affects,
            changes,
            condition: None,
        }
    }

    /// CR 614.1c–d, 614.12: only replaces the source's own entry. A scope
    /// matching a class of entrants can still apply after the source enters.
    pub fn replaces_only_own_entry(&self) -> bool {
        match self {
            Self::ChooseOnEntry { .. }
            | Self::EnterAsCopy { .. }
            | Self::EntersDesignated { .. }
            | Self::PayLifeOrEnterTapped { .. }
            | Self::RevealOrEnterTapped { .. }
            | Self::EntersWithAnnouncedXCounters { .. } => true,
            Self::EntersTapped { affects, .. } | Self::EntersWithCounters { affects, .. } => {
                matches!(affects, Scope::Source)
            }
            Self::Rule { rule, .. } => matches!(
                rule,
                StaticRule::Replacement {
                    effect: ReplacementRule::Move {
                        affects: Scope::Source,
                        to: ZoneExpr::Battlefield,
                        ..
                    }
                }
            ),
            Self::Continuous { .. } | Self::DefinePowerToughness { .. } => false,
        }
    }

    pub(crate) fn capability(&self, kind: CardKind) -> Capability {
        match self {
            Self::EntersTapped {
                condition: Some(_), ..
            } => Capability::ConditionalEntryTappedV1,
            Self::PayLifeOrEnterTapped { .. } => Capability::EntryLifePaymentV1,
            Self::RevealOrEnterTapped { .. } => Capability::EntryRevealV1,
            Self::EntersTapped {
                condition: None, ..
            } => Capability::EntersTappedV1,
            Self::ChooseOnEntry { .. } => Capability::EntryChoiceV1,
            Self::EnterAsCopy { .. } => Capability::EnterAsCopyV1,
            Self::EntersDesignated { .. } => Capability::PreparationV1,
            Self::EntersWithCounters { .. } | Self::EntersWithAnnouncedXCounters { .. } => {
                Capability::EntryCountersV1
            }
            Self::Rule {
                rule:
                    StaticRule::CantBeCountered {
                        affects: Scope::Source,
                    },
                condition: None,
            } => Capability::SelfSpellProtectionV1,
            Self::Rule {
                rule:
                    StaticRule::PlayPermission {
                        zone: PlayZone::OwnGraveyard,
                        ..
                    },
                ..
            } => Capability::GraveyardPlayPermissionV1,
            Self::Rule {
                rule:
                    StaticRule::LookPermission { .. }
                    | StaticRule::PlayPermission {
                        zone: PlayZone::OwnLibraryTop,
                        ..
                    },
                ..
            } => Capability::LibraryTopPermissionV1,
            Self::Rule {
                rule: StaticRule::LinkedExileLook,
                ..
            } => Capability::LinkedZoneReturnV1,
            Self::Rule {
                rule: StaticRule::RestrictStackActions,
                condition: None,
            } => Capability::StackActionRestrictionV1,
            Self::Rule {
                rule:
                    StaticRule::Combat {
                        affects: Scope::Source,
                        requirement: CombatRequirement::CantBlock,
                    },
                condition: None,
            } if kind == CardKind::Creature => Capability::SacrificeV1,
            Self::Continuous { changes, .. }
                if changes.iter().any(|c| {
                    matches!(
                        c,
                        Change::AbilitiesOf { .. }
                            | Change::GrantAbility {
                                ability: GrantedAbility::Activated(_)
                            }
                    )
                }) =>
            {
                Capability::GrantedActivatedAbilitiesV1
            }
            Self::Continuous { changes, .. }
                if changes
                    .iter()
                    .any(|c| matches!(c, Change::GrantAbility { .. })) =>
            {
                Capability::GrantedManaAbilitiesV1
            }
            Self::Continuous {
                affects:
                    Scope::Matching {
                        filter,
                        member: None,
                        zone: ZoneExpr::Battlefield,
                    },
                changes,
                condition: None,
            } if matches!(kind, CardKind::Creature | CardKind::Enchantment)
                && *filter == controlled_creatures() =>
            {
                if matches!(changes.as_slice(), [Change::PowerToughness { power, toughness }]
                    if power == toughness && power.as_fixed().is_some_and(|p| *p > Quantity::zero()))
                {
                    Capability::CreatureAnthemV1
                } else if changes.iter().all(|change| match change {
                    Change::PowerToughness { power, toughness } => [power, toughness]
                        .iter()
                        .all(|n| n.as_fixed().is_some_and(|n| !n.is_negative())),
                    Change::QualityProtection { .. } => true,
                    change if change.grants_keywords() => change
                        .possible_keywords()
                        .iter()
                        .all(|k| *k != KeywordAbility::Indestructible),
                    _ => false,
                }) {
                    Capability::AttachmentsV1
                } else {
                    Capability::ContinuousStaticsV1
                }
            }
            Self::Continuous { .. } => Capability::ContinuousStaticsV1,
            Self::Rule {
                rule: StaticRule::PreventDamage { .. },
                ..
            } => Capability::DamagePreventionV1,
            Self::Rule {
                rule: StaticRule::ModifyDamage { .. } | StaticRule::RedirectDamage { .. },
                ..
            } => Capability::StaticDamageReplacementV1,
            Self::Rule {
                rule: StaticRule::DamageCantBePrevented { .. },
                ..
            } => Capability::UnpreventableDamageV1,
            Self::Rule {
                rule: StaticRule::ActivationProhibition(_),
                ..
            } => Capability::ActivationProhibitionV1,
            Self::Rule {
                rule: StaticRule::PlayerRestriction(_),
                ..
            } => Capability::PlayerRestrictionV1,
            Self::Rule {
                rule: StaticRule::PlayerKeywords { .. },
                ..
            } => Capability::PlayerKeywordsV1,
            Self::Rule {
                rule: StaticRule::ModifyQuantity { .. } | StaticRule::ModifyTokens { .. },
                ..
            } => Capability::QuantityReplacementV1,
            Self::Rule {
                rule:
                    StaticRule::Replacement {
                        effect: ReplacementRule::Destroyed { .. },
                    },
                ..
            } => Capability::StaticDestructionReplacementV1,
            Self::Rule { .. } => Capability::RuleStaticsV1,
            Self::DefinePowerToughness { .. } => Capability::CharacteristicPowerToughnessV1,
        }
    }
}

fn controlled_creatures() -> Pred {
    Pred(vec![
        Atom::Type {
            kind: CardKind::Creature,
        },
        Atom::ControlledBy {
            player: PlayerExpr::static_controller(),
        },
    ])
}

pub(super) fn player_is_bound(player: &PlayerExpr) -> bool {
    *player == PlayerExpr::static_controller()
        || *player == PlayerExpr::opponents_of(PlayerExpr::static_controller())
        || matches!(player, PlayerExpr::EachPlayer)
}

impl crate::StaticAbility {
    pub(crate) fn validate_static(&self, definition: &crate::Definition) -> Result<(), String> {
        let kind = definition.characteristics.kind;
        let permanent = !matches!(kind, CardKind::Instant | CardKind::Sorcery);
        let on_battlefield =
            permanent && self.functioning_zone == crate::FunctioningZone::Battlefield;
        match &self.effect {
            StaticEffect::ChooseOnEntry { .. }
            | StaticEffect::EnterAsCopy { .. }
            | StaticEffect::EntersTapped { .. }
            | StaticEffect::EntersDesignated { .. }
            | StaticEffect::PayLifeOrEnterTapped { .. }
            | StaticEffect::RevealOrEnterTapped { .. }
            | StaticEffect::EntersWithAnnouncedXCounters { .. }
            | StaticEffect::EntersWithCounters { .. } => {
                validate_entry(&self.effect, definition, on_battlefield)
            }
            StaticEffect::Continuous {
                affects,
                changes,
                condition,
            } => validate_continuous(
                self.functioning_zone,
                affects,
                changes,
                condition.as_ref(),
                definition,
                on_battlefield,
            ),
            StaticEffect::DefinePowerToughness { power, toughness } => {
                validate_define_power_toughness(self.functioning_zone, power, toughness, definition)
            }
            StaticEffect::Rule { rule, condition } => validate_rule(
                self.functioning_zone,
                rule,
                condition.as_ref(),
                definition,
                on_battlefield,
            ),
        }
    }
}

fn validate_rule(
    functioning_zone: crate::FunctioningZone,
    rule: &StaticRule,
    condition: Option<&Cond>,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> Result<(), String> {
    let invalid = |reason| Err(format!("cell:static:{reason}"));
    let multiplier = match rule {
        StaticRule::SpellCost { multiplier, .. } => multiplier.as_ref(),
        _ => None,
    };
    if counts_all_counter_kinds(multiplier, condition) {
        return invalid("all-kinds-counter-count");
    }
    if let StaticRule::SpellCost {
        affects,
        caster,
        cast_if: Some(cast_if),
        ..
    } = rule
        && !spells::ordinal_cast_if(cast_if, affects, caster)
    {
        return invalid("spell-cost:cast-if");
    }
    // CR 604.1, 611.3a: read as the rule applies, over the
    // current game; a battlefield static reads its permanent.
    let site = CondSite::Rule {
        source: functioning_zone == crate::FunctioningZone::Battlefield,
    };
    if condition.is_some_and(|c| check_cond(site, c).is_err()) {
        return invalid("rule-condition");
    }
    // A member is bound only by a continuous effect's `affects`.
    // The kernel rejects every resolving move replacement
    // (`check::audit`, "resolving move replacement"), so a rule is
    // the only other place a `Scope` can carry one.
    if rule.scopes().iter().any(|s| s.member().is_some()) {
        return invalid("rule:member-unconsumed");
    }
    let supported = match rule {
        StaticRule::CostContribution { .. }
        | StaticRule::Combat { .. }
        | StaticRule::Block { .. }
        | StaticRule::AttackRestriction { .. }
        | StaticRule::DeclarationLimit { .. }
        | StaticRule::DeclarationCost { .. }
        | StaticRule::UntapStep { .. } => {
            validate_combat_rule(rule, condition, definition, on_battlefield)
        }
        StaticRule::RedirectDamage { .. }
        | StaticRule::PreventDamage { .. }
        | StaticRule::ModifyDamage { .. }
        | StaticRule::DamageCantBePrevented { .. } => {
            validate_damage_rule(rule, definition, on_battlefield)?
        }
        StaticRule::Replacement { .. }
        | StaticRule::ModifyQuantity { .. }
        | StaticRule::ModifyTokens { .. } => validate_replacement_rule(
            rule,
            functioning_zone,
            condition,
            definition,
            on_battlefield,
        )?,
        StaticRule::CantBeCountered { .. }
        | StaticRule::RestrictStackActions
        | StaticRule::SpellCost { .. }
        | StaticRule::MaximumHandSize { .. }
        | StaticRule::AdditionalLandPlays { .. }
        | StaticRule::SkipStep { .. }
        | StaticRule::AdditionalTriggers { .. }
        | StaticRule::RevealAsDrawn
        | StaticRule::LinkedExileLook
        | StaticRule::LookPermission { .. }
        | StaticRule::PlayPermission { .. }
        | StaticRule::CastAsThoughFlash { .. }
        | StaticRule::ActivationProhibition(_)
        | StaticRule::ActivationCost { .. }
        | StaticRule::PlayerRestriction(_)
        | StaticRule::PlayerKeywords { .. }
        | StaticRule::SpellAbility(_) => validate_spell_or_player_rule(
            rule,
            functioning_zone,
            condition,
            definition,
            on_battlefield,
        ),
    };
    if supported {
        Ok(())
    } else {
        invalid("rule-scope")
    }
}
