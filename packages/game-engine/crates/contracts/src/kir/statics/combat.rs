use super::*;

/// CR 609.4a, 702.122a: an alternative reading of this permanent's
/// power only for payment of a labelled total-power tap cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostContribution {
    pub abilities: Vec<crate::ActivationKeyword>,
    pub value: ContributionValue,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum ContributionValue {
    PowerPlus { amount: Quantity },
    Toughness,
}

impl CostContribution {
    pub fn valid(&self) -> bool {
        use crate::ActivationKeyword::{Crew, Saddle};
        matches!(self.abilities.as_slice(), [Crew] | [Crew, Saddle])
            && match &self.value {
                ContributionValue::PowerPlus { amount } => *amount > Quantity::zero(),
                ContributionValue::Toughness => true,
            }
    }
}

/// CR 502.3: "effects can keep one or more of a player's permanents from
/// untapping". Read once as the step builds its set, from current control
/// and characteristics.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "untap", rename_all = "snake_case", deny_unknown_fields)]
pub enum UntapStepRule {
    /// The affected permanents don't untap during their controller's untap
    /// step. "Your untap step" on the source is that same step.
    Skip { affects: Scope },
    /// The affected permanents also untap during the untap step of each of
    /// `players`, whoever controls them.
    Join { affects: Scope, players: PlayerExpr },
    /// During the untap step of each of `players`, at most `maximum` of
    /// that player's permanents matching `filter` untap; the player picks
    /// which (CR 101.2: the "can't" wins over the normal untap).
    Limit {
        players: PlayerExpr,
        filter: Pred,
        maximum: Quantity,
    },
}

/// CR 508.1b, 509.1a: only an attack names a defending destination.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CostDeclaration {
    Attack { defender: AttackDefenderTest },
    Block,
}

impl CostDeclaration {
    fn valid(&self) -> bool {
        let Self::Attack { defender } = self else {
            return true;
        };
        (defender.player.is_some() || defender.planeswalker_controller.is_some())
            && defender.player.as_ref().is_none_or(|p| {
                matches!(p, AttackPlayerTest::Player { who } if *who == PlayerExpr::static_controller())
            })
            && defender
                .planeswalker_controller
                .as_ref()
                .is_none_or(|p| *p == PlayerExpr::static_controller())
    }
}

/// The declaration a `StaticRule::DeclarationLimit` counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Declaration {
    Attack,
    Block,
}

/// CR 509.1b: per-pair and per-attacker block restrictions.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "restriction", rename_all = "snake_case", deny_unknown_fields)]
pub enum BlockRestriction {
    /// The affected attacker can't be blocked by creatures matching
    /// `filter` or, with `only`, except by them.
    Blockers { only: bool, filter: Pred },
    /// The affected creature can't block attackers matching `filter` or,
    /// with `only`, can block only them.
    Attackers { only: bool, filter: Pred },
    /// A nonempty block of the affected attacker uses at most `count`
    /// creatures ("can't be blocked by more than one creature").
    AtMost { count: u32 },
    /// A nonempty block of the affected attacker uses at least `count`
    /// creatures ("can't be blocked except by three or more creatures").
    AtLeast { count: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatRequirement<P = Ref> {
    CantAttack,
    CantBlock,
    CantAttackOrBlock,
    CantBeBlocked,
    AttackEachCombat,
    /// CR 508.1d: only an attack on this player meets the requirement.
    AttackPlayer {
        player: P,
    },
    /// CR 508.1c: the creature can't be declared attacking this player or,
    /// with `planeswalkers`, a planeswalker they control. Only a resolving
    /// effect makes one; a static's is [`StaticRule::AttackRestriction`].
    CantAttackPlayer {
        player: P,
        planeswalkers: bool,
    },
    /// CR 701.15d: a continuous designation supplied by the rule controller.
    Designated(ObjectDesignation),
    AssignCombatDamageWithToughness,
    /// CR 609.4, 510.1b: the controller may assign this attacker's damage as unblocked.
    AssignAsThoughUnblocked,
    AdditionalBlocks(u32),
    UnlimitedBlocks,
    /// CR 609.4, 702.3b: the creature can attack as though it didn't have
    /// defender; it lifts no other restriction.
    AttackAsThoughNoDefender,
}

impl CombatRequirement {
    /// Bind a resolving player's operand. Static rules supply no player.
    pub fn resolve<P>(self, player: Option<P>) -> Option<CombatRequirement<P>> {
        use CombatRequirement as R;
        Some(match self {
            R::AttackPlayer { .. } => R::AttackPlayer { player: player? },
            R::CantAttackPlayer { planeswalkers, .. } => R::CantAttackPlayer {
                player: player?,
                planeswalkers,
            },
            R::CantAttack => R::CantAttack,
            R::CantBlock => R::CantBlock,
            R::CantAttackOrBlock => R::CantAttackOrBlock,
            R::CantBeBlocked => R::CantBeBlocked,
            R::AttackEachCombat => R::AttackEachCombat,
            R::Designated(d) => R::Designated(d),
            R::AssignCombatDamageWithToughness => R::AssignCombatDamageWithToughness,
            R::AssignAsThoughUnblocked => R::AssignAsThoughUnblocked,
            R::AdditionalBlocks(n) => R::AdditionalBlocks(n),
            R::UnlimitedBlocks => R::UnlimitedBlocks,
            R::AttackAsThoughNoDefender => R::AttackAsThoughNoDefender,
        })
    }
}

/// CR 509.1b: a block restriction's filter, read at declaration. A power or
/// toughness term may compare with the affected creature's own value (bound
/// as `Recipient`) or the source's, read at the same declaration.
fn block_filter_valid(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::Power {
            value:
                Amount::SignedStatOf {
                    object: Ref::Recipient | Ref::Source,
                    stat: Stat::Power | Stat::Toughness,
                },
            ..
        }
        | Atom::Toughness {
            value:
                Amount::SignedStatOf {
                    object: Ref::Recipient | Ref::Source,
                    stat: Stat::Power | Stat::Toughness,
                },
            ..
        } => true,
        atom => declaration_pred_valid(&Pred(vec![atom.clone()])),
    })
}

pub(super) fn block_restriction_valid(
    restriction: &BlockRestriction,
    linked: impl Fn(&Pred) -> bool,
) -> bool {
    match restriction {
        BlockRestriction::Blockers { filter, .. } | BlockRestriction::Attackers { filter, .. } => {
            block_filter_valid(filter) && linked(filter)
        }
        BlockRestriction::AtMost { count } => *count >= 1,
        BlockRestriction::AtLeast { count } => *count >= 2,
    }
}

pub(super) fn validate_combat_rule(
    rule: &StaticRule,
    condition: Option<&Cond>,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> bool {
    let kind = definition.characteristics.kind;
    match rule {
        StaticRule::CostContribution { contribution } => {
            on_battlefield && condition.is_none() && contribution.valid()
        }
        StaticRule::Combat {
            affects,
            requirement: CombatRequirement::Designated(designation),
        } => {
            *designation == ObjectDesignation::Goaded
                && on_battlefield
                && condition.is_none()
                && declaration_scope_valid(affects, definition, kind)
                && affects.filter().is_none_or(|p| {
                    !super::super::events::any_atom(&p, &|a| matches!(a, Atom::Designated { .. }))
                })
        }
        StaticRule::Combat {
            affects,
            requirement,
        } => {
            on_battlefield
                && requirement.resolve::<()>(None).is_some()
                && declaration_scope_valid(affects, definition, kind)
        }
        StaticRule::Block {
            affects,
            restriction,
        } => {
            on_battlefield
                && declaration_scope_valid(affects, definition, kind)
                && block_restriction_valid(restriction, |f| choice_predicate_linked(f, definition))
        }
        StaticRule::AttackRestriction {
            affects, defender, ..
        } => {
            on_battlefield
                && declaration_scope_valid(affects, definition, kind)
                && *defender == PlayerExpr::static_controller()
        }
        StaticRule::DeclarationLimit {
            declaration,
            maximum,
            defender,
        } => {
            on_battlefield
                && *maximum >= 1
                && match defender {
                    None => true,
                    Some(defender) => {
                        *declaration == Declaration::Attack
                            && *defender == PlayerExpr::static_controller()
                    }
                }
        }
        StaticRule::DeclarationCost {
            affects,
            declaration,
            mana,
            hybrid_mana,
            multiplier,
        } => {
            on_battlefield
                && declaration_scope_valid(affects, definition, kind)
                && declaration.valid()
                && !mana.generic.is_negative()
                && (mana.generic > Quantity::zero()
                    || !mana.colored.is_empty()
                    || !hybrid_mana.is_empty())
                && !mana.colored.contains(&crate::Color::C)
                && hybrid_mana.len() <= crate::ManaCost::MAX_REPEATED_COLORED
                && hybrid_mana
                    .iter()
                    .all(crate::ColorHybridSymbol::is_phyrexian)
                && (hybrid_mana.is_empty() || multiplier.is_none())
                && multiplier.as_ref().is_none_or(|m| {
                    cost_amount(m) && !m.as_fixed().is_some_and(Quantity::is_negative)
                })
        }
        // CR 502.3: read at the step, outside the layers, so a
        // power or keyword term reads the current value; any
        // permanent can be kept tapped.
        StaticRule::UntapStep {
            step: UntapStepRule::Limit {
                players, filter, ..
            },
        } => {
            on_battlefield
                && (*players == PlayerExpr::EachPlayer
                    || *players == PlayerExpr::static_controller())
                && declaration_pred_valid(filter)
        }
        StaticRule::UntapStep {
            step: step @ (UntapStepRule::Skip { affects } | UntapStepRule::Join { affects, .. }),
        } => {
            let players_bound = match step {
                UntapStepRule::Join { players, .. } => players.is_each_other_than_you(),
                _ => true,
            };
            on_battlefield
                && players_bound
                && matches!(
                    affects,
                    Scope::Source
                        | Scope::Matching {
                            zone: ZoneExpr::Battlefield,
                            ..
                        }
                )
                && action_scope_valid(affects, definition)
        }
        _ => unreachable!("non-combat rule passed to validate_combat_rule"),
    }
}
