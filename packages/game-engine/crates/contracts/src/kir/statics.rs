//! Live continuous effects and rule changes (CR 604, 611.3, 613).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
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

pub(in crate::kir) use amounts::condition_supported;
use amounts::entry_condition;
pub use amounts::size_reads;
pub(super) use amounts::{Counting, Read, member_mana_value};
use combat::validate_combat_rule;
pub use combat::{
    CombatAct, CombatObstacle, CombatOther, CombatRule, CombatSays, CombatWanted,
    ContributionValue, CostContribution, DamageAssignment, Declaration, UntapStepRule,
};
use continuous::{validate_continuous, validate_define_power_toughness};
use damage::damage_event_valid;
pub use damage::{DamageDealer, DamageEvent, DamageKindFilter, EventRecipients, PreventionAmount};
use entry::validate_entry;
pub(super) use entry::{answers_linked, entry_keywords, words_linked};
pub(super) use grants::{
    change_reads_linked, creates_trigger, granted_creator_refused, reads_linked,
};
use replacement::validate_replacement;
pub use replacement::{ReplacementOrigin, TokenAugmentCount, TokenChange};
pub(in crate::kir) use replacement::{counted_change, uncast_entrant};
pub(super) use scopes::enchants_player;
use scopes::{
    action_scope_valid, declaration_scope_valid, host_bound, scope_answered, scope_read, scope_told,
};
use spells::all_hands;

pub(in crate::kir) use spells::spell_told;
use spells::validate_spell_or_player_rule;
pub use spells::{
    ActivationBan, Allowance, CastOrigin, CostChange, HandSizeChange, LookAudience, ManaChange,
    PlayedFrom, Priced, PricedAction, SpellCasts, SpellOptionGift, SpellRule, SpellRuleGift,
    TapKeyword, cast_trigger_admitted, program_grants_ability,
};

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
        /// Permanents, or cards in graveyards.
        choices: SetExpr,
        optional: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exceptions: Vec<CopyChange>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counters: Vec<EntryCounter>,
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
    /// CR 614.1c, 723.3a: the source enters with the mark.
    EntersMarked {
        name: MarkName,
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
        cost: super::Things,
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
        /// CR 107.3m: for the source itself, X is that of the resolving
        /// permanent spell.
        amount: Amount,
        /// CR 400.7d, 614.12: the cast of the incoming permanent spell, or
        /// damage dealt to opponents this turn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<Cond>,
        /// CR 614.1c: the keywords the source also enters with, for as long
        /// as it stays, whatever it becomes.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        keywords: Vec<Keyword>,
        /// CR 614.12a: the entering controller may have it enter without
        /// the counters, and then with those keywords.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        instead: bool,
    },
    /// CR 614.1e, 708.11: the source turns face up with these counters.
    TurnsUpWithCounters {
        kind: CounterKind,
        amount: Amount,
    },
    Continuous(Lasting<Open>),
    Rule {
        rule: Rule,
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

impl StaticEffect {
    pub fn rule(rule: Rule) -> Self {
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
            | Self::EntersMarked { .. }
            | Self::DayOnEntry {}
            | Self::TurnsUpWithCounters { .. }
            | Self::PayLifeOrEnterTapped { .. }
            | Self::RevealOrEnterTapped { .. }
            | Self::GiveToEnter { .. } => true,
            Self::EntersTapped { affects, .. } | Self::EntersWithCounters { affects, .. } => {
                matches!(affects, Scope::Source)
            }
            Self::Rule { rule, .. } => matches!(
                rule,
                Rule::Replacement {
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

    pub(crate) fn capability(
        &self,
        kind: CardKind,
        functioning: crate::FunctioningZone,
    ) -> Capability {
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
            Self::EntersMarked { .. } => Capability::PreparationV1,
            Self::DayOnEntry {} => Capability::DayNightV1,
            Self::EntersWithCounters { .. } | Self::TurnsUpWithCounters { .. } => {
                Capability::EntryCountersV1
            }
            Self::Rule {
                rule:
                    Rule::Cant {
                        who: Whom::Things { things },
                        deed: Deed::BeCountered,
                    },
                condition: None,
            } if things.printed() == Some(&Scope::Source) => Capability::SelfSpellProtectionV1,
            Self::Rule {
                rule: Rule::Permit(permit),
                ..
            } => match permit.live_zone() {
                Some(ZoneExpr::Library { .. }) => Capability::LibraryTopPermissionV1,
                Some(ZoneExpr::Graveyard { .. }) => Capability::GraveyardPlayPermissionV1,
                _ => match functioning {
                    crate::FunctioningZone::Graveyard => Capability::GraveyardPlayPermissionV1,
                    _ => Capability::ExilePlayPermissionV1,
                },
            },
            Self::Rule {
                rule: Rule::LookPermission { .. },
                ..
            } => Capability::LibraryTopPermissionV1,
            Self::Rule {
                rule: Rule::LinkedExileLook,
                ..
            } => Capability::LinkedZoneReturnV1,
            Self::Rule {
                rule: Rule::RestrictStackActions,
                condition: None,
            } => Capability::StackActionRestrictionV1,
            Self::Rule {
                rule: Rule::Combat { affects, rules },
                condition: None,
            } if kind == CardKind::Creature
                && affects.printed() == Some(&Scope::Source)
                && *rules == [CombatRule::cant(CombatAct::Block)] =>
            {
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
                    Change::Protection { .. } => true,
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
                rule: Rule::Replacement { replacement },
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
            Self::Rule { rule, .. } => rule.capability(),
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

/// CR 303.4b: or the player the ability's Aura enchants.
fn player_is_affected(player: &PlayerExpr, definition: &crate::Definition) -> bool {
    player_is_bound(player)
        || (*player
            == (PlayerExpr::Is {
                who: Ref::AttachedPlayer,
            })
            && enchants_player(definition))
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
            | StaticEffect::EntersMarked { .. }
            | StaticEffect::DayOnEntry {}
            | StaticEffect::PayLifeOrEnterTapped { .. }
            | StaticEffect::RevealOrEnterTapped { .. }
            | StaticEffect::GiveToEnter { .. }
            | StaticEffect::TurnsUpWithCounters { .. }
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
            StaticEffect::Rule { rule, condition } => {
                validate_rule(self, rule, condition.as_ref(), definition, on_battlefield)
            }
        }
    }
}

fn validate_rule(
    ability: &crate::StaticAbility,
    rule: &Rule,
    condition: Option<&Cond>,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> Result<(), String> {
    let functioning_zone = ability.functioning_zone;
    let invalid = |reason| Err(format!("cell:static:{reason}"));
    if let Rule::CostChange {
        of:
            Priced::Spells {
                affects,
                caster,
                cast_if: Some(cast_if),
                ..
            },
        ..
    } = rule
        && !spells::ordinal_cast_if(cast_if, affects, caster)
    {
        return invalid("spell-cost:cast-if");
    }
    // CR 604.1, 611.3a: read as the rule applies, over the
    // current game; a battlefield static reads its permanent.
    let asker = match functioning_zone {
        crate::FunctioningZone::Battlefield => Asker::PERMANENT,
        crate::FunctioningZone::Graveyard => Asker::CARD,
        _ => Asker::GAME,
    };
    if condition.is_some_and(|c| asker.check(c).is_err()) {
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
        Rule::CostContribution { .. }
        | Rule::Combat { .. }
        | Rule::Mark { .. }
        | Rule::UntapStep { .. } => {
            validate_combat_rule(rule, condition, definition, on_battlefield)
        }
        // CR 614.17: only a step has said that a replacement doesn't apply.
        Rule::Off {
            what: GameRule::Replacement { .. },
        } => false,
        Rule::Off {
            what: GameRule::LegendRule { affects },
        } => {
            on_battlefield
                && (affects.printed())
                    .is_some_and(|affects| combat::permanents_valid(affects, definition))
        }
        Rule::Off {
            what: GameRule::Prevention { event },
        } => {
            on_battlefield
                && !event.each_source
                && !event.each_recipient
                && damage_event_valid(event, definition)
        }
        Rule::Replacement { replacement } => {
            validate_replacement(replacement, ability, condition, definition, on_battlefield)?
        }
        Rule::Cant { .. }
        | Rule::RestrictStackActions
        | Rule::CostChange { .. }
        | Rule::MaximumHandSize { .. }
        | Rule::UnspentMana { .. }
        | Rule::SpendMana { .. }
        | Rule::AdditionalLandPlays { .. }
        | Rule::Skip { .. }
        | Rule::AdditionalTriggers { .. }
        | Rule::NoTriggers { .. }
        | Rule::RevealAsDrawn
        | Rule::LinkedExileLook
        | Rule::LookPermission { .. }
        | Rule::Permit(_)
        | Rule::PlayerKeywords { .. }
        | Rule::SpellAbility(_) => validate_spell_or_player_rule(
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

impl Scope {
    /// CR 702.99c: the same object, even once it stops being a creature.
    pub fn encoded_host() -> Self {
        Self::matching(Pred(vec![Atom::Related {
            kind: LinkKind::Encoded,
            ends: Ends::Other,
            source: Some(Ref::Source),
        }]))
    }
}

impl crate::StaticAbility {
    /// An exile grant belongs to this exact printed instant or sorcery.
    pub fn grants_from_exile(
        &self,
        definition: &crate::Definition,
        program: &crate::SpellProgram,
    ) -> bool {
        if self.functioning_zone != crate::FunctioningZone::Exile
            || !matches!(
                definition.characteristics.kind,
                CardKind::Instant | CardKind::Sorcery
            )
        {
            return false;
        }
        matches!(&self.effect,StaticEffect::Continuous(e) if e.hold.scope==Scope::encoded_host() &&
            matches!(e.changes.as_slice(),[Change::GrantAbility{ability:GrantedAbility::Triggered(a)}] if std::ptr::eq(&a.program,program)))
    }
}

/// CR 702.99a. The grant is not the printed keyword line.
pub const ENCODED_TRIGGER: &str = "Whenever this creature deals combat damage to a player, you may copy the encoded card and you may cast the copy without paying its mana cost.";
