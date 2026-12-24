//! Live continuous effects and rule changes (CR 604, 611.3, 613).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::{ManaPurchase, ManaTest};
use std::borrow::Cow;

mod amounts;
mod combat;
mod continuous;
mod damage;
mod entry;
mod grants;
mod play;
mod replacement;
mod scopes;
mod spells;

pub(super) use amounts::condition_amount;
pub use amounts::{cda_amount, pt_modifier_amount};
use amounts::{condition_supported, pt_operand};
use combat::validate_combat_rule;
pub use combat::{
    CombatAct, CombatObstacle, CombatOther, CombatRule, CombatSays, CombatWanted,
    ContributionValue, CostContribution, DamageAssignment, Declaration, UntapStepRule,
};
pub(super) use continuous::{member_read, modifier_member};
use continuous::{validate_continuous, validate_define_power_toughness};
use damage::damage_event_valid;
pub use damage::{
    DamageDealer, DamageEvent, DamageKindFilter, EventRecipients, PreventionAmount,
    damage_source_pred_valid,
};
use entry::validate_entry;
pub use entry::{EntryCopyCounter, entry_counter_kind, entry_tap_filter};
pub(super) use entry::{answers_linked, words_linked};
pub(super) use entry::{entry_pred, granted_entry_supported};
pub(super) use grants::borrowed_abilities_supported;
use grants::graveyard_grant;
pub use grants::{
    borrowed_activated_supported, borrowed_mana_supported, emblem_static_supported,
    emblem_triggered_supported, granted_activated_supported, granted_creator_refused,
    granted_mana_supported, granted_program_creates_trigger, granted_triggered_supported,
};
pub(super) use grants::{change_reads_linked, held_trigger_supported, reads_linked};
pub use play::PermissionRider;
use play::play_permission_admitted;
use replacement::validate_replacement;
pub use replacement::{ReplacementOrigin, TokenAugmentCount, TokenChange};
pub(in crate::kir) use replacement::{counted_change, move_subject, uncast_entrant};
pub(crate) use scopes::declaration_pred_valid;
pub(super) use scopes::enchants_player;
use scopes::{action_scope_valid, declaration_scope_valid, host_bound, scope_answered, scope_told};
use spells::validate_spell_or_player_rule;
pub use spells::{
    ActivationBan, ActivationProhibition, Allowance, CastOrigin, HandSizeChange, LookAudience,
    PlayerAction, PlayerRestriction, SpellAbilityGrant, SpellCostChange, SpellOptionGift,
    SpellRule, SpellRuleGift, TapKeyword, activation_cost_change_supported,
    cast_spell_filter_admitted, cast_trigger_admitted, program_grants_ability,
};
pub(crate) use spells::{cost_amount, counts_all_counter_kinds};

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum StaticEffect {
    ChooseOnEntry {
        choice: EntryChoice,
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
    /// CR 614.1c, 732.1: as the source enters, it becomes day if the game
    /// has no designation.
    DayOnEntry {},
    PayLifeOrEnterTapped {
        amount: Quantity,
    },
    /// CR 614.12, 701.20a: the entering controller may reveal one card
    /// matching `filter` from their hand; otherwise it enters tapped.
    RevealOrEnterTapped {
        filter: Pred,
    },
    /// CR 614.1c, 614.12a, 614.13: as the source would enter, its controller
    /// sacrifices or discards what `cost` names, or may when `optional`.
    /// Unless they do, it is put into its owner's graveyard instead. With
    /// `each`, any number may be given and it enters with these counters for
    /// each one.
    GiveToEnter {
        cost: crate::ChosenObjectCost,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        optional: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        each: Option<EntryCounter>,
    },
    /// CR 122.6, 614.1c–d, 614.12: the source's own entry or a group
    /// of entrants matched by an existing permanent. One placement per kind.
    EntersWithCounters {
        affects: Scope,
        kind: CounterKind,
        amount: Amount,
        /// CR 400.7d, 614.12: the cast of the incoming permanent spell, or
        /// damage dealt to opponents this turn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<Cond>,
        /// CR 614.12a: the entering controller may have it enter without
        /// them. It then has these keywords for as long as it stays.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        otherwise: Option<Vec<Keyword>>,
    },
    /// CR 107.3m, 122.6: X comes from the resolving permanent spell.
    EntersWithAnnouncedXCounters {
        kind: CounterKind,
    },
    Continuous(Lasting<Open>),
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

impl StaticEffect {
    /// CR 614.12c, 607.2m: the anchor word that marks this ability, and the
    /// choice it is an answer to.
    pub fn anchor(&self) -> Option<(u32, &String)> {
        let (Self::Continuous(Lasting {
            hold: Open { condition, .. },
            ..
        })
        | Self::Rule { condition, .. }
        | Self::EntersWithCounters { condition, .. }) = self
        else {
            return None;
        };
        let first = match condition.as_ref()? {
            Cond::All { conditions } => conditions.first()?,
            condition => condition,
        };
        match first {
            Cond::ChoseWord { of, word } => Some((of.answer_link()?, word)),
            _ => None,
        }
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "rule", rename_all = "snake_case", deny_unknown_fields)]
pub enum StaticRule {
    CostContribution {
        contribution: CostContribution,
    },
    /// CR 508-510, 613.11: what the affected creatures can, can't and must
    /// do in combat, read from current characteristics (including keywords
    /// and power) at each declaration and damage assignment.
    Combat {
        affects: Scope,
        rules: Vec<CombatRule>,
    },
    /// CR 701.15d: a designation the affected permanents have for as long
    /// as the rule applies, given by its controller.
    Designate {
        affects: Scope,
        designation: ObjectDesignation,
    },
    CantBeCountered {
        affects: Scope,
    },
    RestrictStackActions,
    /// CR 614.1, 615.1: each instance applies once to each event (CR 614.5);
    /// the affected player or controller orders several (CR 616.1).
    Replacement {
        replacement: Replacement,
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
    /// CR 106.4, 500.5: unspent mana of these players that passes the test
    /// isn't lost as steps and phases end or, with a color, becomes that
    /// type instead whenever they would lose it.
    UnspentMana {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "ManaTest::is_any")]
        mana: ManaTest,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        becomes: Option<Color>,
    },
    /// CR 609.4b: these players may spend any mana as though it were of
    /// another kind, on these purchases or, with none named, on anything.
    SpendMana {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        on: Vec<ManaPurchase>,
        spend: SpendAs,
    },
    AdditionalLandPlays {
        player: PlayerExpr,
        allowance: Allowance,
    },
    /// CR 603.2d: when a triggered ability of a permanent in `affects`
    /// triggers, because of `cause` if there is one, that ability triggers
    /// `count` additional times. `cause` is read as a trigger's event is,
    /// with "you" this static's controller.
    AdditionalTriggers {
        affects: Scope,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause: Option<EventPattern>,
        count: u32,
    },
    /// CR 603.2: "[cause] doesn't cause abilities to trigger": none does, or
    /// only those of permanents in `affects` don't.
    NoTriggers {
        cause: EventPattern,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        affects: Option<Scope>,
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
        /// CR 118.9, 601.2f-h: what a cast under it pays.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost: Option<PermissionCost>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        riders: Vec<PermissionRider>,
    },
    CastAsThoughFlash {
        affects: Scope,
        caster: PlayerExpr,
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
        keyword: Option<KeywordAbility>,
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
    /// CR 701.27a, 101.2: the affected permanents can't turn their other
    /// printed face up; an effect that would do it skips them.
    CantTurnOver {
        affects: Scope,
    },
    /// CR 614.10, 500.11: the game goes past `what` of each of these players
    /// as though it didn't exist. Read only as it would begin, so nothing
    /// that has begun is skipped.
    Skip {
        player: PlayerExpr,
        what: TurnPart,
    },
}

/// What a player can skip (CR 614.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TurnPart {
    /// CR 500.7: a turn an effect added.
    ExtraTurn,
    /// Any turn, an added one too.
    Turn,
    /// CR 506.
    Combat,
    /// CR 502.
    Untap,
    /// CR 503.
    Upkeep,
    /// CR 504.
    Draw,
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

    /// The player this names and, for [`Self::each_other_than`] them,
    /// whether it means everyone else.
    pub fn all_but(&self) -> (&Self, bool) {
        if let Self::Where { condition, .. } = self
            && let Cond::Not { condition } = &**condition
            && let Cond::Among { players, .. } = &**condition
            && *self == Self::each_other_than(players.clone())
        {
            return (players, true);
        }
        (self, false)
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

    /// CR 400.7, 611.2c: one object or captured set an instruction names.
    pub fn one(object: Ref) -> Self {
        Self::matching(Pred(vec![Atom::Is { object }]))
    }

    /// The reference this scope's first atom names ([`Self::one`],
    /// [`Self::attached`]), and the facts a member of it must also have.
    pub fn named(&self) -> Option<(&Ref, &[Atom])> {
        match self.predicate()?.0.split_first() {
            Some((Atom::Is { object }, rest)) => Some((object, rest)),
            _ => None,
        }
    }

    /// CR 608.2h: whose permanents the scope reads, other than those of the
    /// effect's own controller: "permanents that player controls".
    pub fn controllers(&self) -> impl Iterator<Item = &Ref> {
        let atoms = self.predicate().map_or(&[][..], |filter| &filter.0);
        atoms.iter().filter_map(Atom::named_controller)
    }

    fn predicate(&self) -> Option<&Pred> {
        match self {
            Self::Matching { filter, .. } => Some(filter),
            Self::Source => None,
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
    /// CR 611.3: "once each turn", counted by the rule's own place.
    pub fn per_turn_uses(&self) -> bool {
        match self {
            Self::PlayPermission { use_limit, .. } => use_limit.is_some(),
            Self::SpellAbility(grant) => {
                matches!(&grant.gives, SpellRuleGift::Option(gift) if gift.limit.is_some())
            }
            _ => false,
        }
    }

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
            | Self::Designate { affects, .. }
            | Self::CantTurnOver { affects }
            | Self::ActivationProhibition(ActivationProhibition { affects, .. })
            | Self::UntapStep {
                step: UntapStepRule::Skip { affects } | UntapStepRule::Join { affects, .. },
            } => vec![affects],
            Self::UntapStep {
                step: UntapStepRule::Limit { .. } | UntapStepRule::Optional,
            } => vec![],
            Self::ActivationCost {
                affects, targets, ..
            }
            | Self::SpellCost {
                affects, targets, ..
            } => std::iter::once(affects).chain(targets).collect(),
            Self::AdditionalTriggers { affects, .. } => vec![affects],
            Self::NoTriggers { affects, .. } => affects.iter().collect(),
            Self::Replacement { replacement } => replacement.event.scopes(),
            Self::DamageCantBePrevented { event } => event.scopes().collect(),
            Self::RestrictStackActions
            | Self::CostContribution { .. }
            | Self::MaximumHandSize { .. }
            | Self::UnspentMana { .. }
            | Self::SpendMana { .. }
            | Self::LookPermission { .. }
            | Self::RevealAsDrawn
            | Self::LinkedExileLook
            | Self::AdditionalLandPlays { .. }
            | Self::Skip { .. }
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
        Self::Continuous(Lasting {
            hold: Open {
                scope: affects,
                condition: None,
            },
            changes,
        })
    }

    /// CR 614.1c–d, 614.12: only replaces the source's own entry. A scope
    /// matching a class of entrants can still apply after the source enters.
    pub fn replaces_only_own_entry(&self) -> bool {
        match self {
            Self::ChooseOnEntry { .. }
            | Self::EnterAsCopy { .. }
            | Self::EntersDesignated { .. }
            | Self::DayOnEntry {}
            | Self::PayLifeOrEnterTapped { .. }
            | Self::RevealOrEnterTapped { .. }
            | Self::GiveToEnter { .. }
            | Self::EntersWithAnnouncedXCounters { .. } => true,
            Self::EntersTapped { affects, .. } | Self::EntersWithCounters { affects, .. } => {
                matches!(affects, Scope::Source)
            }
            Self::Rule { rule, .. } => matches!(
                rule,
                StaticRule::Replacement {
                    replacement: Replacement {
                        event: ReplacedEvent::Move {
                            object: Scope::Source,
                            to: Some(ZoneExpr::Battlefield),
                            ..
                        },
                        ..
                    }
                }
            ),
            Self::Continuous(_) | Self::DefinePowerToughness { .. } => false,
        }
    }

    pub(crate) fn capability(&self, kind: CardKind) -> Capability {
        match self {
            Self::EntersTapped {
                condition: Some(_), ..
            } => Capability::ConditionalEntryTappedV1,
            Self::PayLifeOrEnterTapped { .. } => Capability::EntryLifePaymentV1,
            Self::RevealOrEnterTapped { .. } => Capability::EntryRevealV1,
            Self::GiveToEnter { .. } => Capability::EntryGiftV1,
            Self::EntersTapped {
                condition: None, ..
            } => Capability::EntersTappedV1,
            Self::ChooseOnEntry { .. } => Capability::EntryChoiceV1,
            Self::EnterAsCopy { .. } => Capability::EnterAsCopyV1,
            Self::EntersDesignated { .. } => Capability::PreparationV1,
            Self::DayOnEntry {} => Capability::DayNightV1,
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
                    StaticRule::PlayPermission {
                        zone: PlayZone::Exile,
                        ..
                    },
                ..
            } => Capability::ExilePlayPermissionV1,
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
                        rules,
                    },
                condition: None,
            } if kind == CardKind::Creature && *rules == [CombatRule::cant(CombatAct::Block)] => {
                Capability::SacrificeV1
            }
            Self::Continuous(Lasting { changes, .. })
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
            Self::Continuous(Lasting { changes, .. })
                if changes
                    .iter()
                    .any(|c| matches!(c, Change::GrantAbility { .. })) =>
            {
                Capability::GrantedManaAbilitiesV1
            }
            Self::Continuous(Lasting {
                hold:
                    Open {
                        scope:
                            Scope::Matching {
                                filter,
                                member: None,
                                zone: ZoneExpr::Battlefield,
                            },
                        condition: None,
                    },
                changes,
            }) if matches!(kind, CardKind::Creature | CardKind::Enchantment)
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
                    Change::QualityProtection { .. } | Change::PlayerProtection { .. } => true,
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
            Self::Continuous(_) => Capability::ContinuousStaticsV1,
            Self::Rule {
                rule: StaticRule::Replacement { replacement },
                ..
            } => match (&replacement.event, &replacement.change) {
                (ReplacedEvent::Damage(_), EventChange::Prevent { .. }) => {
                    Capability::DamagePreventionV1
                }
                (ReplacedEvent::Damage(_), _) => Capability::StaticDamageReplacementV1,
                (ReplacedEvent::Destroy { .. }, _) => Capability::StaticDestructionReplacementV1,
                (ReplacedEvent::Move { .. }, _) => Capability::RuleStaticsV1,
                (
                    ReplacedEvent::DrawCard { .. }
                    | ReplacedEvent::GainLife { .. }
                    | ReplacedEvent::LoseLife { .. }
                    | ReplacedEvent::Mill { .. }
                    | ReplacedEvent::PutCounters { .. }
                    | ReplacedEvent::ProduceMana
                    | ReplacedEvent::CreateTokens { .. },
                    _,
                ) => Capability::QuantityReplacementV1,
            },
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

/// CR 109.5, 607.2d: a player a static ability can name. An answer the source
/// doesn't keep names nobody.
pub(super) fn player_is_bound(player: &PlayerExpr) -> bool {
    player.answer_link().is_some()
        || *player == PlayerExpr::static_controller()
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
            | StaticEffect::DayOnEntry {}
            | StaticEffect::PayLifeOrEnterTapped { .. }
            | StaticEffect::RevealOrEnterTapped { .. }
            | StaticEffect::GiveToEnter { .. }
            | StaticEffect::EntersWithAnnouncedXCounters { .. }
            | StaticEffect::EntersWithCounters { .. } => {
                validate_entry(&self.effect, definition, on_battlefield)
            }
            StaticEffect::Continuous(Lasting {
                hold:
                    Open {
                        scope: affects,
                        condition,
                    },
                changes,
            }) => validate_continuous(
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
        | StaticRule::Designate { .. }
        | StaticRule::CantTurnOver { .. }
        | StaticRule::UntapStep { .. } => {
            validate_combat_rule(rule, condition, definition, on_battlefield)
        }
        StaticRule::DamageCantBePrevented { event } => {
            on_battlefield
                && !event.each_source
                && !event.each_recipient
                && damage_event_valid(event, definition)
        }
        StaticRule::Replacement { replacement } => validate_replacement(
            replacement,
            functioning_zone,
            condition,
            definition,
            on_battlefield,
        )?,
        StaticRule::CantBeCountered { .. }
        | StaticRule::RestrictStackActions
        | StaticRule::SpellCost { .. }
        | StaticRule::MaximumHandSize { .. }
        | StaticRule::UnspentMana { .. }
        | StaticRule::SpendMana { .. }
        | StaticRule::AdditionalLandPlays { .. }
        | StaticRule::Skip { .. }
        | StaticRule::AdditionalTriggers { .. }
        | StaticRule::NoTriggers { .. }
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
