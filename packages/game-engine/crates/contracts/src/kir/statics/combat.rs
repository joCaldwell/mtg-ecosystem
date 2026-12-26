use super::*;

/// CR 609.4a, 702.122a: an alternative reading of this permanent's
/// power only for payment of a labelled total-power tap cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostContribution {
    pub abilities: Vec<KeywordAbility>,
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
        use KeywordAbility::{Crew, Saddle};
        matches!(self.abilities.as_slice(), [Crew] | [Crew, Saddle])
            && match &self.value {
                ContributionValue::PowerPlus { amount } => *amount > Quantity::zero(),
                ContributionValue::Toughness => true,
            }
    }
}

/// CR 502.3: what else the untap step reads as the active player
/// determines which permanents untap; [`Deed::UntapInStep`] keeps some from
/// it. An untap by an effect or a cost does not read it. Read once as the step builds its set, from current control
/// and characteristics.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "untap", rename_all = "snake_case", deny_unknown_fields)]
pub enum UntapStepRule {
    /// The source's controller may choose not to untap the source during
    /// their own untap step.
    Optional,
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

/// CR 508, 509: which creatures a player is declaring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Declaration {
    Attack,
    Block,
}

/// CR 508.1c-j, 509.1b-g, 510.1a-c: one thing a printed rule or a resolved
/// effect says about the creatures it affects in combat. `P` names a player
/// and `O` a permanent: a [`PlayerExpr`] and a [`Ref`] as printed, a bound
/// player and an exact object once the rule is read in play.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "combat", rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatRule<P = PlayerExpr, O = Ref> {
    /// What an affected creature does with `other` as creatures are declared.
    Declare {
        act: CombatAct,
        other: CombatOther<P, O>,
        says: CombatSays,
    },
    /// How an affected creature assigns its combat damage.
    Assign { damage: DamageAssignment },
}

/// What the affected creature does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CombatAct {
    Attack,
    Block,
    BeBlocked,
}

/// Whom the affected creature attacks, blocks or is blocked by.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatOther<P = PlayerExpr, O = Ref> {
    Any,
    /// CR 508.1b: the player attacked is one of `player`, or the
    /// planeswalker attacked is controlled by one of `walkers_of`. CR 508.5,
    /// 509.1a: of a block, the defending player, who controls the blocker, is
    /// one of `player`.
    Defender {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<P>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        walkers_of: Option<P>,
    },
    /// CR 509.1b: the creatures matching `filter` or, with `except`, all
    /// others. The filter reads the affected creature as `Recipient`.
    Creatures {
        filter: Pred,
        except: bool,
    },
    /// CR 509.1b-c: the creature blocked or blocking is this one.
    Creature {
        object: O,
    },
}

/// How many creatures a requirement asks for.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "wanted", rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatWanted {
    /// CR 508.1d, 509.1c: the affected creature does so if able; for being
    /// blocked, at least one creature blocks it.
    One,
    /// CR 509.1c: each creature able to block it does so, one requirement
    /// for each of them.
    Every,
    /// CR 509.1c: exactly this many creatures block it.
    Exactly {
        creatures: u32,
    },
    AtLeast {
        creatures: u32,
    },
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "says", rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatSays {
    /// CR 508.1c, 509.1b.
    Cant,
    /// CR 508.1d, 509.1c: it does so if able.
    Must { wanted: CombatWanted },
    /// CR 508.1c, 509.1b: it does so only if at least `others` other
    /// creatures are declared with it.
    Company { others: u32 },
    /// CR 509.1b: a nonempty block of the affected attacker uses at least
    /// `least` and at most `most` creatures.
    Count {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        least: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        most: Option<u32>,
    },
    /// CR 509.1a: it can block this many additional creatures, or any number.
    More {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        creatures: Option<u32>,
    },
    /// CR 609.4: it can do so as though `obstacle` were absent. No other
    /// restriction is lifted.
    Despite { obstacle: CombatObstacle },
    /// CR 508.1c-d, 509.1b-c, 802.3a, 802.4b: a limit on, or a requirement
    /// of, one player's declaration as a whole, each affected creature
    /// counted once: at most `most` of them do so; with `wanted`, at least
    /// one does so if able.
    Together {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        most: Option<u32>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        wanted: bool,
    },
    /// CR 508.1h-j, 509.1d-f: its controller pays this once for each
    /// affected creature that does so. A static ability's multiplier is read
    /// as the cost is locked in, an instruction's as it resolves (CR 608.2h).
    Price {
        mana: crate::ManaCost,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hybrid_mana: Vec<crate::ColorHybridSymbol>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        multiplier: Option<Amount>,
    },
    /// CR 508.1g: as it is declared, its controller may choose to do this to
    /// it as an optional cost.
    Optional { cost: KeywordAction },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CombatObstacle {
    /// CR 702.3b.
    Defender,
    /// CR 302.6: it hasn't been under its controller's control since their
    /// turn began.
    SummoningSickness,
    /// CR 509.1a, 609.4, 702.14, 702.17, 702.28.
    Tapped,
    Reach,
    Shadow,
    Landwalk {
        keyword: crate::KeywordAbility,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DamageAssignment {
    /// CR 510.1a: equal to its toughness rather than its power.
    WithToughness,
    /// CR 609.4, 510.1b: its controller may assign it as though unblocked.
    AsThoughUnblocked,
    /// CR 510.1a: none, as if its power were 0.
    Nothing,
}

impl<P, O> CombatOther<P, O> {
    pub fn player(player: P) -> Self {
        Self::Defender {
            player: Some(player),
            walkers_of: None,
        }
    }

    fn bind<Q, N, E>(
        &self,
        mut player: impl FnMut(&P) -> Result<Q, E>,
        mut object: impl FnMut(&O) -> Result<N, E>,
    ) -> Result<CombatOther<Q, N>, E> {
        Ok(match self {
            Self::Any => CombatOther::Any,
            Self::Defender {
                player: who,
                walkers_of,
            } => CombatOther::Defender {
                player: who.as_ref().map(&mut player).transpose()?,
                walkers_of: walkers_of.as_ref().map(&mut player).transpose()?,
            },
            Self::Creatures { filter, except } => CombatOther::Creatures {
                filter: filter.clone(),
                except: *except,
            },
            Self::Creature { object: creature } => CombatOther::Creature {
                object: object(creature)?,
            },
        })
    }
}

impl<P, O> CombatRule<P, O> {
    /// A rule about the act whoever else takes part in it.
    pub fn any(act: CombatAct, says: CombatSays) -> Self {
        Self::Declare {
            act,
            other: CombatOther::Any,
            says,
        }
    }

    pub fn cant(act: CombatAct) -> Self {
        Self::any(act, CombatSays::Cant)
    }

    /// CR 508.1d, 509.1c: an affected creature does so if able.
    pub fn must(act: CombatAct, other: CombatOther<P, O>) -> Self {
        Self::Declare {
            act,
            other,
            says: CombatSays::Must {
                wanted: CombatWanted::One,
            },
        }
    }

    /// The same rule with each player and object it names bound.
    pub fn bind<Q, N, E>(
        &self,
        player: impl FnMut(&P) -> Result<Q, E>,
        object: impl FnMut(&O) -> Result<N, E>,
    ) -> Result<CombatRule<Q, N>, E> {
        Ok(match self {
            Self::Declare { act, other, says } => CombatRule::Declare {
                act: *act,
                other: other.bind(player, object)?,
                says: says.clone(),
            },
            Self::Assign { damage } => CombatRule::Assign { damage: *damage },
        })
    }

    /// The players the rule names.
    pub fn players(&self) -> impl Iterator<Item = &P> {
        let named = match self {
            Self::Declare {
                other: CombatOther::Defender { player, walkers_of },
                ..
            } => [player.as_ref(), walkers_of.as_ref()],
            _ => [None, None],
        };
        named.into_iter().flatten()
    }

    /// Whether the rule speaks of one player's declaration as a whole.
    pub fn together(&self) -> bool {
        matches!(
            self,
            Self::Declare {
                says: CombatSays::Together { .. },
                ..
            }
        )
    }

    /// The other creature the rule names.
    pub fn object(&self) -> Option<&O> {
        match self {
            Self::Declare {
                other: CombatOther::Creature { object },
                ..
            } => Some(object),
            _ => None,
        }
    }

    /// What the price the rule names is multiplied by.
    pub fn multiplier(&self) -> Option<&Amount> {
        match self {
            Self::Declare {
                says: CombatSays::Price { multiplier, .. },
                ..
            } => multiplier.as_ref(),
            _ => None,
        }
    }

    /// CR 508.1g: whether the rule offers an optional cost.
    pub fn optional(&self) -> bool {
        matches!(
            self,
            Self::Declare {
                says: CombatSays::Optional { .. },
                ..
            }
        )
    }

    /// The act the rule forbids outright, whoever else takes part in it.
    pub fn banned(&self) -> Option<CombatAct> {
        match self {
            Self::Declare {
                act,
                other: CombatOther::Any,
                says: CombatSays::Cant,
            } => Some(*act),
            _ => None,
        }
    }

    /// CR 508.1c, 509.1b: what one static ability or effect forbids
    /// outright. "Can't attack or block" is one restriction.
    pub fn restrictions(rules: &[Self]) -> impl Iterator<Item = crate::CreatureRestriction> {
        use crate::CreatureRestriction as R;
        let bans = |act| rules.iter().any(|rule| rule.banned() == Some(act));
        let declared = match (bans(CombatAct::Attack), bans(CombatAct::Block)) {
            (true, true) => Some(R::CantAttackOrBlock),
            (true, false) => Some(R::CantAttack),
            (false, true) => Some(R::CantBlock),
            (false, false) => None,
        };
        let blocked = bans(CombatAct::BeBlocked).then_some(R::CantBeBlocked);
        declared.into_iter().chain(blocked)
    }
}

impl CombatRule {
    /// CR 508.5, 509.1b: the players a ban names by a condition on each. It
    /// is a ban for each of them, read as creatures are declared.
    pub fn tells_apart(&self) -> Option<&PlayerExpr> {
        let mut named = self.players();
        let who = named.next()?;
        let Self::Declare {
            says: CombatSays::Cant,
            ..
        } = self
        else {
            return None;
        };
        (matches!(who, PlayerExpr::Where { .. })
            && !who.is_each_other_than_you()
            && named.all(|other| other == who))
        .then_some(who)
    }

    /// The combinations play reads, for printed rules and resolving effects
    /// alike. `player` and `object` say whether the reader binds a player or
    /// a permanent, `linked` whether it binds a filter's operands, and
    /// `amount` whether it reads what a price is multiplied by.
    pub(in crate::kir) fn valid(
        &self,
        player: impl Fn(&PlayerExpr) -> bool,
        object: impl Fn(&Ref) -> bool,
        linked: impl Fn(&Pred) -> bool,
        amount: impl Fn(&Amount) -> bool,
    ) -> bool {
        use CombatAct::{Attack, BeBlocked, Block};
        use CombatOther::{Any, Creature, Creatures, Defender};
        let Self::Declare { act, other, says } = self else {
            return true;
        };
        let other_valid = match other {
            Any => true,
            Defender {
                player: None,
                walkers_of: None,
            } => false,
            Defender { walkers_of, .. } => {
                (*act == Attack || walkers_of.is_none() && *says == CombatSays::Cant)
                    && self.players().all(player)
            }
            Creatures { filter, .. } => {
                *act != Attack && Acting::Block.reads(filter) && linked(filter)
            }
            Creature { object: creature } => *act != Attack && object(creature),
        };
        let to_player = matches!(
            other,
            Any | Defender {
                player: Some(_),
                walkers_of: None
            }
        );
        other_valid
            && match says {
                CombatSays::Cant => true,
                // CR 509.1c: one named attacker, never one of a class: a
                // blocker's own count is met by any of its pairs.
                CombatSays::Must {
                    wanted: CombatWanted::One,
                } => match act {
                    Attack => to_player,
                    Block => matches!(other, Any | Creature { .. }),
                    BeBlocked => matches!(other, Any | Creatures { except: false, .. }),
                },
                CombatSays::Must {
                    wanted: CombatWanted::Every,
                } => *act == BeBlocked && matches!(other, Any | Creatures { .. }),
                CombatSays::Must {
                    wanted:
                        CombatWanted::Exactly { creatures } | CombatWanted::AtLeast { creatures },
                } => *act == BeBlocked && *other == Any && *creatures >= 1,
                CombatSays::Company { others } => {
                    *act != BeBlocked && *other == Any && *others >= 1
                }
                CombatSays::Count { least, most } => {
                    *act == BeBlocked
                        && *other == Any
                        && (least.is_some() || most.is_some())
                        && least.is_none_or(|n| n >= 2)
                        && most.is_none_or(|n| n >= 1)
                }
                CombatSays::More { creatures } => {
                    *act == Block && *other == Any && *creatures != Some(0)
                }
                CombatSays::Despite { obstacle } => match obstacle {
                    CombatObstacle::Defender => *act == Attack && *other == Any,
                    CombatObstacle::SummoningSickness => *act == Attack,
                    CombatObstacle::Tapped => *act == Block && *other == Any,
                    CombatObstacle::Reach | CombatObstacle::Shadow => {
                        *act == Block && matches!(other, Any | Creatures { except: false, .. })
                    }
                    CombatObstacle::Landwalk { keyword } => {
                        *act == BeBlocked
                            && *other == Any
                            && keyword.counts_as(crate::KeywordAbility::Landwalk)
                    }
                },
                CombatSays::Together { most, wanted } => {
                    *act != BeBlocked
                        && matches!(other, Any | Defender { .. })
                        && (most.is_some() || *wanted)
                        && most.is_none_or(|n| n >= 1)
                }
                CombatSays::Price {
                    mana,
                    hybrid_mana,
                    multiplier,
                } => {
                    matches!((act, other), (Attack, Any | Defender { .. }) | (Block, Any))
                        && price_valid(mana, hybrid_mana)
                        && multiplier
                            .as_ref()
                            .is_none_or(|by| hybrid_mana.is_empty() && amount(by))
                }
                // CR 701.43d.
                CombatSays::Optional { cost } => {
                    *act == Attack && *other == Any && *cost == KeywordAction::Exert
                }
            }
    }
}

fn price_valid(mana: &crate::ManaCost, hybrid_mana: &[crate::ColorHybridSymbol]) -> bool {
    !mana.generic.is_negative()
        && mana.parts.is_empty()
        && (mana.generic > Quantity::zero() || !mana.colored.is_empty() || !hybrid_mana.is_empty())
        && !mana.colored.contains(&crate::Color::C)
        && hybrid_mana.len() <= crate::ManaCost::MAX_REPEATED_COLORED
        && hybrid_mana
            .iter()
            .all(crate::ColorHybridSymbol::is_phyrexian)
}

impl Scope {
    /// CR 508.1a, 509.1a: every creature that could be declared.
    pub fn every_creature() -> Self {
        Self::Matching {
            filter: Pred::creature(),
            zone: ZoneExpr::Battlefield,
            member: None,
        }
    }

    /// CR 508.1a, 509.1a: whether the scope takes in either every creature
    /// a player could declare or none of them.
    pub(in crate::kir) fn whole_declaration(&self) -> bool {
        matches!(self, Self::Matching { filter, zone: ZoneExpr::Battlefield, member: None }
            if filter.whole_declaration())
    }
}

impl Pred {
    /// "A creature", with no other quality.
    pub fn creature() -> Self {
        Self(vec![Atom::Type {
            kind: CardKind::Creature,
        }])
    }

    pub(in crate::kir) fn whole_declaration(&self) -> bool {
        self.only_creatures()
            && self.0.iter().all(|atom| {
                matches!(
                    atom,
                    Atom::Type {
                        kind: CardKind::Creature
                    } | Atom::ControlledBy { .. }
                )
            })
    }
}

pub(super) fn validate_combat_rule(
    rule: &Rule,
    condition: Option<&Cond>,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> bool {
    let kind = definition.characteristics.kind;
    match rule {
        Rule::CostContribution { contribution } => {
            on_battlefield && condition.is_none() && contribution.valid()
        }
        Rule::Mark { affects, name } => {
            *name == MarkName::Goaded
                && on_battlefield
                && condition.is_none()
                && declaration_scope_valid(affects, definition, kind)
                && affects
                    .filter()
                    .is_none_or(|p| !p.has(&|a| matches!(a, Atom::Marked { .. })))
        }
        Rule::Combat { affects, rules } => {
            let Some(affects) = affects.printed() else {
                return false;
            };
            on_battlefield
                && (declaration_scope_valid(affects, definition, kind)
                    // CR 508.1a, 509.1a: an animated permanent can carry
                    // a declaration rule before it becomes a creature.
                    || permanents_valid(affects, definition)
                        && rules.iter().all(|rule| matches!(rule, CombatRule::Declare {
                            says, ..
                        } if !matches!(says, CombatSays::Price { .. } | CombatSays::Optional { .. }))))
                && !rules.is_empty()
                && rules.iter().all(|rule| {
                    rule.valid(
                        |player| {
                            *player.all_but().0 == PlayerExpr::static_controller()
                                || rule.tells_apart() == Some(player)
                                    && condition_supported(
                                        &Cond::is_any(player.clone()),
                                        Moment::Now,
                                    )
                        },
                        |_| false,
                        |filter| answers_linked(filter, definition),
                        |by| {
                            Counting::cost().supplies(by)
                                && !by.as_fixed().is_some_and(Quantity::is_negative)
                        },
                    ) && (!rule.together() || affects.whole_declaration())
                        && (!rule.optional() || *affects == Scope::Source)
                })
        }
        // CR 502.3: read at the step, outside the layers, so a
        // power or keyword term reads the current value; any
        // permanent can be kept tapped.
        Rule::UntapStep {
            step: UntapStepRule::Limit {
                players, filter, ..
            },
        } => {
            on_battlefield
                && [
                    PlayerExpr::EachPlayer,
                    PlayerExpr::static_controller(),
                    PlayerExpr::opponents_of(PlayerExpr::static_controller()),
                ]
                .contains(players)
                && Acting::Permanent.reads(filter)
        }
        Rule::UntapStep {
            step: UntapStepRule::Optional,
        } => on_battlefield,
        Rule::UntapStep {
            step: UntapStepRule::Join { affects, players },
        } => {
            on_battlefield
                && players.is_each_other_than_you()
                && permanents_valid(affects, definition)
        }
        _ => unreachable!("non-combat rule passed to validate_combat_rule"),
    }
}

pub(super) fn permanents_valid(affects: &Scope, definition: &crate::Definition) -> bool {
    matches!(
        affects,
        Scope::Source
            | Scope::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            }
    ) && action_scope_valid(affects, definition)
}
