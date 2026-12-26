//! CR 611.2, 611.3, 613.11: the one record of a rule of the game, whoever
//! says it: a static ability while it is held and its condition is true
//! (`StaticEffect::Rule`), or a resolving instruction until its duration
//! ends (`Verb::InstallRule`). Neither changes a characteristic.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::{ManaPurchase, ManaTest};

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "rule", rename_all = "snake_case", deny_unknown_fields)]
pub enum Rule {
    CostContribution {
        contribution: CostContribution,
    },
    /// CR 508-510, 613.11: what the affected creatures can, can't and must
    /// do in combat, read from current characteristics (including keywords
    /// and power) at each declaration and damage assignment.
    Combat {
        affects: Subject,
        rules: Vec<CombatRule>,
    },
    /// CR 701.15d: a mark the affected permanents have for as long as the
    /// rule applies, given by its controller.
    Mark {
        affects: Scope,
        name: MarkName,
    },
    /// CR 101.2: none of them can do it, or have it done to them. "Can't"
    /// beats whatever allows or orders it.
    Cant {
        who: Whom,
        deed: Deed,
    },
    /// CR 614.17, 615.12: a rule or a kind of effect that doesn't apply.
    Off {
        what: GameRule,
    },
    RestrictStackActions,
    /// CR 614.1, 615.1: each instance applies once to each event (CR 614.5);
    /// the affected player or controller orders several (CR 616.1).
    Replacement {
        replacement: Replacement,
    },
    /// CR 118.7, 601.2f, 602.2b: what `of` names costs more or less.
    CostChange {
        of: Priced,
        change: CostChange,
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
    /// CR 113.6m, 611.3: leave to play cards.
    Permit(Permit),
    /// CR 702.11c, 702.16j, 702.18a: the affected players have these.
    PlayerKeywords {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        protection: Option<ProtectionFrom>,
        keywords: Vec<KeywordAbility>,
    },
    /// CR 113.10, 601.2-3, 611.2f: what matching spells are given as they
    /// are cast.
    SpellAbility(SpellRule),
    /// CR 502.3: a rule the untap step reads as the active player
    /// determines which of their permanents untap. Only the untap step reads
    /// it; an untap by an effect or a cost does not.
    UntapStep {
        step: UntapStepRule,
    },
    /// CR 614.10, 500.11: the game goes past `what` of each of these players
    /// as though it didn't exist. Read only as it would begin, so nothing
    /// that has begun is skipped.
    Skip {
        player: PlayerExpr,
        what: TurnPart,
    },
}

/// CR 611.2c: whom a rule speaks of. A rule changes no characteristic, so
/// what it only describes stays live.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "who", rename_all = "snake_case", deny_unknown_fields)]
pub enum Whom {
    /// A step reads them once, as it resolves (CR 608.2h). The compiler
    /// gives it only sets no event can grow.
    Players {
        player: PlayerExpr,
    },
    Things {
        things: Subject,
    },
}

impl From<Scope> for Whom {
    fn from(scope: Scope) -> Self {
        Self::Things {
            things: scope.into(),
        }
    }
}

/// The objects a rule speaks of.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "subject", rename_all = "snake_case", deny_unknown_fields)]
pub enum Subject {
    /// CR 109.5, 611.2c, 611.3a: whatever `scope` takes in as the rule is
    /// read, "you" being the player whose ability or instruction it is. A
    /// step's may also name whose they are, `of`, and the one they are not.
    Live {
        scope: Scope,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<PlayerExpr>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        except: Option<Ref>,
    },
    /// CR 400.7, 608.2b-c: the incarnations a step names, each held by an
    /// effect of its own.
    Held { what: SetExpr },
}

impl From<Scope> for Subject {
    fn from(scope: Scope) -> Self {
        Self::Live {
            scope,
            of: None,
            except: None,
        }
    }
}

impl Subject {
    pub fn held(object: Ref) -> Self {
        Self::Held {
            what: SetExpr::One { object },
        }
    }

    pub fn scope(&self) -> Option<&Scope> {
        match self {
            Self::Live { scope, .. } => Some(scope),
            Self::Held { .. } => None,
        }
    }

    /// The scope, if a static ability can say this.
    pub(super) fn printed(&self) -> Option<&Scope> {
        match self {
            Self::Live {
                scope,
                of: None,
                except: None,
            } => Some(scope),
            _ => None,
        }
    }

    /// CR 508.1a, 509.1a: whether it takes in either every creature a player
    /// could declare or none of them.
    pub(super) fn whole_declaration(&self) -> bool {
        matches!(self, Self::Live { scope, except: None, .. } if scope.whole_declaration())
    }
}

/// CR 614.17, 615.12: what [`Rule::Off`] switches off.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "off", rename_all = "snake_case", deny_unknown_fields)]
pub enum GameRule {
    /// CR 615.12: matching damage can't be prevented. No admitted
    /// prevention effect has an additional effect, so none applies and no
    /// prevention shield is reduced.
    Prevention { event: DamageEvent },
    /// CR 704.5j: the "legend rule" doesn't apply to these.
    LegendRule { affects: Subject },
    /// CR 614.17, 701.19c: no effect that watches exactly this event
    /// applies: a regenerated destruction for "can't be regenerated".
    Replacement { event: ReplacedEvent },
}

/// CR 101.2: what [`Rule::Cant`] forbids. Each is enforced where it would
/// happen, whoever says so.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Deed {
    /// CR 119.7: the life gain doesn't happen and isn't an event.
    GainLife,
    /// CR 119.8: no life loss, and no life payment other than 0.
    LoseLife,
    /// CR 104.3: the player doesn't lose the game, except by conceding.
    LoseGame,
    /// CR 104.2b: the player doesn't win the game by an effect. The only
    /// verb that makes a player win, `Verb::GameResult`, reads this rule
    /// where it lands in the core, as its loss arm reads `LoseGame`; a new
    /// win must read it there too. CR 104.2a's last-player win overrides
    /// this rule.
    WinGame,
    /// CR 101.2, 601.3: the player can't begin to cast a spell `spells`
    /// matches, by any permission; an empty filter is every spell. The
    /// filter reads only what [`Pred::matches_characteristics`] reads.
    /// `after`: only once the player has cast that many such spells this
    /// turn, any cast before the rule began included (CR 611.3).
    Cast {
        spells: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<PlayedFrom>,
        #[serde(default, skip_serializing_if = "crate::is_zero_u8")]
        after: u8,
    },
    /// CR 101.2, 305.1: the player can't play a land, by any permission. An
    /// effect may still put one onto the battlefield (CR 305.4).
    PlayLand {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<PlayedFrom>,
    },
    /// CR 602.5, 101.2: the player can't begin to activate an activated
    /// ability `abilities` covers (a mana ability is one, CR 605.1a).
    /// `sources: None` describes no source, so it covers every activated
    /// ability the player could begin to activate, in every zone (Abeyance:
    /// "can't activate abilities that aren't mana abilities"). `Some`
    /// describes the source by type with no zone, so it means a permanent
    /// on the battlefield (CR 109.2) whose current characteristics
    /// [`Pred::matches_card`] admits (Grand Abolisher: "abilities of
    /// artifacts, creatures, or enchantments"); "sources with the chosen
    /// name" are in any zone. Triggered abilities and
    /// special actions are not activated (CR 603.2, 116.1). Of things it is
    /// their own abilities, whoever would activate them, given ones alike:
    /// CR 101.2a exempts only adding or removing abilities.
    Activate {
        abilities: ActivationBan,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sources: Option<Pred>,
    },
    /// CR 121.2b, 121.3, 614.17: the player draws no card, or none `after`
    /// that many this turn, any drawn before the rule began included. Each
    /// draw asks, before anything could replace it.
    Draw {
        #[serde(default, skip_serializing_if = "crate::is_zero_u8")]
        after: u8,
    },
    /// CR 115.4, 601.2c, 608.2b: be chosen as a target, or stay a legal one,
    /// of what one of `by` describes.
    BeTargeted { by: Vec<Targeter> },
    /// CR 614.17d: a card doesn't enter the battlefield from one of the zones.
    /// What it is about is what the permanent would be, by the player who
    /// would control it. Asked before anything could replace the move.
    Enter { from: Vec<HistoryZone> },
    /// CR 701.6a: a counter effect leaves the spell on the stack.
    BeCountered,
    /// CR 701.27a: turn its other printed face up; an effect that would do
    /// it skips it.
    TurnOver,
    /// CR 502.3: untap during its controller's untap step, or during that of
    /// `of`, whoever controls it then ("during your next untap step"); only
    /// the `next` one if it says so. An untap by an effect or a cost isn't in
    /// it.
    UntapInStep {
        #[serde(default, skip_serializing_if = "is_false")]
        next: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<PlayerExpr>,
    },
}

/// CR 109.5, 113.7-8: the spells, or the abilities by their sources, a rule
/// means.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Targeter {
    pub kind: TargeterKind,
    /// The spell, or the ability's source, by its characteristics.
    #[serde(default, skip_serializing_if = "Pred::is_empty")]
    pub is: Pred,
    /// Who controls the spell or ability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<PlayerExpr>,
    /// Who controls the ability's source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_of: Option<PlayerExpr>,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TargeterKind {
    Spell,
    Ability,
}

impl Targeter {
    fn admitted(&self) -> bool {
        let read = |who: &Option<PlayerExpr>| (who.as_ref()).is_none_or(player_is_bound);
        self.is.characteristics_only()
            && read(&self.of)
            && read(&self.source_of)
            && (self.kind == TargeterKind::Ability || self.source_of.is_none())
    }
}

// CR 601.3, 601.3e, 708.4, 109.2: a player rule's filter is read by
// [`Pred::matches_characteristics`]: for a cast, the characteristics of
// the proposal's chosen face (the half, face or Adventure) or its face-down characteristics; for an
// activation, the source permanent's current characteristics as the player
// begins to activate.
//
// (D) No later proposal choice (X, a mode, a cost) changes a value the
// filter reads, apart from two: bestow (an Aura enchantment, not a
// creature, CR 702.103b), read once for each answer as the cast begins,
// and prototype (its colour, CR 719.3b), which is refused. A split spell is its cast half
// (CR 709.3b); a fused split spell's chosen face is the fused definition,
// which has both halves' combined characteristics (CR 702.102b).
impl Deed {
    /// Whether every operand of the action is one its reader reads.
    pub fn admitted(&self) -> bool {
        match self {
            Self::Cast { spells, .. } => spells.characteristics_only(),
            Self::Activate { sources, .. } => {
                sources.as_ref().is_none_or(Pred::characteristics_only)
            }
            Self::BeTargeted { by } => !by.is_empty() && by.iter().all(Targeter::admitted),
            Self::Enter { from } => !from.is_empty(),
            Self::PlayLand { .. }
            | Self::Draw { .. }
            | Self::GainLife
            | Self::LoseLife
            | Self::LoseGame
            | Self::WinGame
            | Self::BeCountered
            | Self::TurnOver
            | Self::UntapInStep { .. } => true,
        }
    }

    /// Whether `who` can be said not to do this.
    pub(super) fn fits(&self, who: &Whom) -> bool {
        let things = matches!(who, Whom::Things { .. });
        match self {
            Self::Activate { sources, .. } => !things || sources.is_none(),
            Self::BeTargeted { .. }
            | Self::Enter { .. }
            | Self::BeCountered
            | Self::TurnOver
            | Self::UntapInStep { .. } => things,
            _ => !things,
        }
    }

    /// CR 607.2d: the action with the answers the source keeps read in.
    pub fn with_kept(&self, kept: &impl Fn(u32) -> Option<PickedValue>) -> Self {
        let mut told = self.clone();
        if let Self::Cast { spells: read, .. }
        | Self::Activate {
            sources: Some(read),
            ..
        } = &mut told
        {
            *read = read.with_kept(kept);
        }
        told
    }

    /// Whether a permanent whose card is `d` may say this of players.
    pub(super) fn static_admitted(&self, d: &crate::Definition) -> bool {
        match self {
            // The history of casts keeps no names.
            Self::Cast { spells, after, .. } => {
                answers_linked(spells, d)
                    && spells.told_card()
                    && (*after == 0 || !spells.reads_name())
            }
            Self::Activate {
                sources: Some(sources),
                ..
            } => answers_linked(sources, d) && sources.told_card(),
            _ => self.admitted(),
        }
    }
}

impl Rule {
    /// The players it speaks of, or whose permanents: a step reads them once,
    /// as it resolves (CR 608.2h).
    pub fn player(&self) -> Option<&PlayerExpr> {
        match self {
            Self::Cant {
                who: Whom::Players { player },
                ..
            }
            | Self::MaximumHandSize { player, .. }
            | Self::UnspentMana { player, .. }
            | Self::SpendMana { player, .. }
            | Self::AdditionalLandPlays { player, .. }
            | Self::LookPermission { player, .. }
            | Self::PlayerKeywords { player, .. }
            | Self::Skip { player, .. }
            | Self::SpellAbility(SpellRule { caster: player, .. })
            | Self::Cant {
                deed: Deed::UntapInStep {
                    of: Some(player), ..
                },
                ..
            } => Some(player),
            _ => match self.subject()? {
                Subject::Live { of, .. } => of.as_ref(),
                Subject::Held { .. } => None,
            },
        }
    }

    /// The things it speaks of.
    pub fn subject(&self) -> Option<&Subject> {
        match self {
            Self::Combat { affects, .. }
            | Self::Off {
                what: GameRule::LegendRule { affects },
            }
            | Self::Cant {
                who: Whom::Things { things: affects },
                ..
            } => Some(affects),
            _ => None,
        }
    }

    pub fn subject_mut(&mut self) -> Option<&mut Subject> {
        match self {
            Self::Combat { affects, .. }
            | Self::Off {
                what: GameRule::LegendRule { affects },
            }
            | Self::Cant {
                who: Whom::Things { things: affects },
                ..
            } => Some(affects),
            _ => None,
        }
    }

    /// What its live class takes in.
    pub fn scope_mut(&mut self) -> Option<&mut Scope> {
        match self.subject_mut()? {
            Subject::Live { scope, .. } => Some(scope),
            Subject::Held { .. } => None,
        }
    }

    /// CR 611.2a-b, 514.2, 800.4m: the one table of the rules a step can
    /// say and how long each lasts. The checker, the engine as it makes the
    /// effect and restore ask it; [`crate::StaticAbility`] has its own check
    /// of what a permanent can say. A duration not listed has no reader yet.
    pub fn admits(&self, until: &Until) -> bool {
        use Until as U;
        // CR 611.2b: each bound names one permanent. The engine reads the
        // player whose turn it is from the one player the effect saved.
        let timed = match until {
            U::NextLinkedExile => false,
            U::AsLongAs { .. } => matches!(self.subject(), Some(Subject::Held { .. })),
            U::DuringNextTurn => {
                matches!(self, Self::Combat { .. } | Self::Cant { .. }) && self.player().is_some()
            }
            _ => true,
        };
        timed
            && match self {
                Self::Combat { .. } => true,
                Self::Cant { who, deed } => {
                    deed.fits(who)
                        && deed.admitted()
                        && match deed {
                            // Read where a card would enter, by a static.
                            Deed::Enter { .. } => false,
                            // It ends at its step or as its permanent leaves.
                            Deed::UntapInStep { next, of } => {
                                *next == (*until == U::Indefinite)
                                    && (of.is_some()
                                        || matches!(self.subject(), Some(Subject::Held { .. })))
                                    && matches!(until, U::Indefinite | U::AsLongAs { .. })
                            }
                            _ => !matches!(until, U::EndOfCombat | U::ControllerNextStep { .. }),
                        }
                }
                Self::PlayerKeywords {
                    keywords,
                    protection,
                    ..
                } => {
                    (!keywords.is_empty() || protection.is_some())
                        && keywords.windows(2).all(|pair| pair[0] < pair[1])
                        && keywords
                            .iter()
                            .all(|k| matches!(k, KeywordAbility::Hexproof | KeywordAbility::Shroud))
                        && match protection {
                            None | Some(ProtectionFrom::Everything) => true,
                            Some(ProtectionFrom::ChosenColors(of)) => of.answer_var().is_some(),
                            Some(ProtectionFrom::Qualities(q)) => {
                                Pred::valid_protection(q) && !q.iter().any(Pred::reads_answer)
                            }
                            _ => false,
                        }
                        && matches!(until, U::EndOfTurn | U::ControllerNextTurn | U::Indefinite)
                }
                Self::MaximumHandSize { change, .. } => {
                    !matches!(change, HandSizeChange::Set { size } if size.is_negative())
                        && matches!(until, U::EndOfTurn | U::ControllerNextTurn | U::Indefinite)
                }
                Self::AdditionalLandPlays { player, allowance } => {
                    *until == U::EndOfTurn
                        && player.is_you()
                        && matches!(allowance, Allowance::Additional { count }
                            if *count > Quantity::zero())
                }
                // CR 611.2f: the caster is read as the rule is made.
                Self::SpellAbility(rule) => {
                    matches!(until, U::EndOfTurn | U::ControllerNextTurn) && rule.admitted()
                }
                Self::Off { what } => {
                    *until == U::EndOfTurn
                        && match what {
                            GameRule::LegendRule { .. } => true,
                            GameRule::Prevention { event } => {
                                *event == DamageEvent::new(event.kind)
                            }
                            GameRule::Replacement { event } => {
                                matches!(
                                    event,
                                    ReplacedEvent::Destroy {
                                        regeneration: true,
                                        ..
                                    }
                                )
                            }
                        }
                }
                // One maker each, a static ability.
                Self::CostContribution { .. }
                | Self::Mark { .. }
                | Self::RestrictStackActions
                | Self::Replacement { .. }
                | Self::CostChange { .. }
                | Self::UnspentMana { .. }
                | Self::SpendMana { .. }
                | Self::AdditionalTriggers { .. }
                | Self::NoTriggers { .. }
                | Self::LookPermission { .. }
                | Self::RevealAsDrawn
                | Self::LinkedExileLook
                | Self::Permit(_)
                | Self::UntapStep { .. }
                | Self::Skip { .. } => false,
            }
    }

    /// What the engine needs to read it, whoever says it.
    pub(super) fn capability(&self) -> Capability {
        match self {
            Self::Cant {
                deed: Deed::Activate { .. },
                who: Whom::Things { .. },
            } => Capability::ActivationProhibitionV1,
            Self::Cant {
                who: Whom::Players { .. },
                ..
            } => Capability::PlayerRestrictionV1,
            Self::Off {
                what: GameRule::Prevention { .. },
            } => Capability::UnpreventableDamageV1,
            Self::Off {
                what: GameRule::Replacement { .. },
            } => Capability::RegenerationShieldV1,
            Self::PlayerKeywords { .. } => Capability::PlayerKeywordsV1,
            _ => Capability::RuleStaticsV1,
        }
    }

    /// CR 611.3: "once each turn", counted by the rule's own place.
    pub fn per_turn_uses(&self) -> bool {
        match self {
            Self::Permit(permit) => permit.uses.as_ref().is_some_and(Uses::each_turn),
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
    pub(super) fn scopes(&self) -> Vec<&Scope> {
        match self {
            Self::Combat { .. }
            | Self::Cant { .. }
            | Self::Off {
                what: GameRule::LegendRule { .. },
            } => (self.subject().and_then(Subject::scope).into_iter()).collect(),
            Self::Mark { affects, .. }
            | Self::UntapStep {
                step: UntapStepRule::Join { affects, .. },
            } => vec![affects],
            Self::UntapStep {
                step: UntapStepRule::Limit { .. } | UntapStepRule::Optional,
            } => vec![],
            Self::CostChange { of, change } => of
                .affects()
                .into_iter()
                .chain(change.targets.iter().filter_map(TargetMeasure::scope))
                .collect(),
            Self::AdditionalTriggers { affects, .. } => vec![affects],
            Self::NoTriggers { affects, .. } => affects.iter().collect(),
            Self::Replacement { replacement } => replacement.event.scopes(),
            Self::Off {
                what: GameRule::Prevention { event },
            } => event.scopes().collect(),
            Self::Off {
                what: GameRule::Replacement { event },
            } => event.scopes(),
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
            | Self::PlayerKeywords { .. }
            | Self::Permit(_)
            | Self::SpellAbility(_) => vec![],
        }
    }
}
