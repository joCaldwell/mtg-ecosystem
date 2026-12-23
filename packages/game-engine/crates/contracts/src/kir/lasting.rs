//! What a lasting effect changes and how long it lasts (CR 611, 613): one
//! row per [`Change`] and one per [`Until`]. The checker, the engine as it
//! creates an effect and restore all ask these rows.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::statics::{
    borrowed_abilities_supported, entry_choice, held_trigger_supported, member_read,
    modifier_member,
};
use super::*;

/// CR 611.1: one continuous effect. Each change applies in its own layer,
/// in printed order where one layer holds several.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lasting<H> {
    pub hold: H,
    pub changes: Vec<Change>,
}

/// CR 611.3a: a static ability's effect is never locked in. It applies to
/// whatever its scope takes while its condition holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Open {
    pub scope: Scope,
    #[serde(default, rename = "while", skip_serializing_if = "Option::is_none")]
    pub condition: Option<Cond>,
}

/// CR 611.2a, 611.2c: a resolving effect holds the objects it captured as
/// it began, for the stated duration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fixed {
    pub what: SetExpr,
    pub until: Until,
}

/// What has a change (CR 611.2c, 611.3a): the reach of a static, by its
/// scope and the zone its source works from, or the objects a resolving
/// effect captured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holder {
    /// The static's own source.
    Source,
    /// What the static's source is attached to (CR 301.5, 303.4).
    Attached,
    /// Every permanent a static's filter takes.
    Set,
    /// Spells, or cards off the battlefield (CR 109.2a-b).
    Elsewhere,
    /// Permanents a card in a graveyard reaches (CR 113.6b).
    FromGraveyard,
    /// Permanents an emblem reaches (CR 114.4).
    FromEmblem,
    /// Permanents a resolving effect captured.
    Captured,
    /// A spell a resolving effect captured (CR 400.7a).
    Spell,
    /// A card a resolving effect captured in exile.
    Exiled,
    /// A permanent as it enters (CR 611.2e).
    Entering,
}

/// The holders of one effect, with what a change may ask about them.
pub(super) struct Holders<'a> {
    pub holder: Holder,
    pub scope: &'a Scope,
    /// The condition a static has, and the card that prints it.
    pub condition: Option<&'a Cond>,
    pub printed: Option<&'a crate::Definition>,
    /// CR 208.3a, 308.2: they are creatures or kindred.
    pub creature: bool,
    /// CR 208.3, 301.7b: they have a power and toughness to use when they
    /// become creatures.
    pub printed_stats: bool,
}

impl<'a> Holders<'a> {
    pub fn of_static(
        zone: crate::FunctioningZone,
        scope: &'a Scope,
        condition: Option<&'a Cond>,
        printed: &'a crate::Definition,
    ) -> Self {
        Self {
            holder: match scope {
                _ if zone == crate::FunctioningZone::Graveyard => Holder::FromGraveyard,
                Scope::Source => Holder::Source,
                _ if scope.attachment().is_some() => Holder::Attached,
                Scope::Matching { zone, .. } if zone.is_battlefield() => Holder::Set,
                Scope::Matching { .. } => Holder::Elsewhere,
            },
            scope,
            condition,
            printed: Some(printed),
            creature: match scope {
                Scope::Source => printed.characteristics.can_have_creature_types(),
                Scope::Matching { .. } => scope.filter().is_some_and(|f| f.creature_filter(true)),
            },
            printed_stats: false,
        }
    }

    pub fn resolved(holder: Holder) -> Self {
        Self {
            holder,
            scope: &Scope::Source,
            condition: None,
            printed: None,
            creature: false,
            printed_stats: false,
        }
    }

    fn requires(&self, kind: CardKind) -> bool {
        self.scope
            .filter()
            .is_some_and(|f| f.0.contains(&Atom::Type { kind }))
    }
}

fn distinct<T: PartialEq>(items: &[T]) -> bool {
    !items.is_empty()
        && items
            .iter()
            .enumerate()
            .all(|(i, item)| !items[..i].contains(item))
}

impl Change {
    /// The one rule for where this change is allowed: which holders it can
    /// have, which values it takes, and what it needs from `all`, the list
    /// it is in, or from the holders themselves. `needs` name rules; a row
    /// marked "not yet" is a pair no reader has been checked with. The list
    /// order is the printed order.
    pub(super) fn admitted(&self, all: &[Change], to: &Holders<'_>) -> bool {
        use Holder as H;
        let at = |holders: &[Holder]| holders.contains(&to.holder);
        let by_static = to.printed.is_some();
        let alone = all.len() == 1;
        let any = |test: fn(&Change) -> bool| all.iter().any(test);
        // CR 208.3a: a change to power, toughness or creature keywords waits
        // until its holder is a creature. A static names creatures.
        let creatures = to.creature || !by_static;
        // CR 208.3, 613.6: the same effect makes its holders creatures in
        // layer 4 and sets both base values in 7b.
        let animates = any(|c| match c {
            Self::AddTypes { kinds } | Self::SetCardTypes { kinds } => {
                kinds.contains(&CardKind::Creature)
            }
            _ => false,
        });
        let sets_base = any(|c| {
            matches!(
                c,
                Self::SetPowerToughness {
                    power: Some(_),
                    toughness: Some(_)
                }
            )
        });
        // Not yet: a static that adds types and also sets some.
        let adds_only = !by_static
            || !all
                .iter()
                .any(|c| c.takes_away() && c.layer() == Layer::Type);
        // Not yet: a resolving loss beside a grant.
        let loss_apart = by_static || !any(|c| c.grants_unquoted() || c.grants_ability());
        match self {
            // CR 613.4c, 613.8a: live opponents and counters on objects are
            // independent of layer-7 results. Not yet beside other changes
            // of a resolving effect.
            Self::PowerToughness { power, toughness } => match to.holder {
                H::Source | H::Attached | H::Set => {
                    creatures
                        && [power, toughness].into_iter().all(|n| {
                            n.as_fixed().is_some()
                                || pt_modifier_amount(n)
                                || modifier_member(to.scope, n)
                        })
                }
                H::FromEmblem => self.fixed_amounts(),
                H::Captured => alone,
                _ => false,
            },
            Self::SetPowerToughness { power, toughness } => match to.holder {
                // Not yet: one side alone.
                H::Source | H::Attached | H::Set => {
                    (creatures || animates)
                        && [power, toughness].into_iter().all(|n| {
                            n.as_ref()
                                .is_some_and(|n| n.as_fixed().is_some() || member_read(to.scope, n))
                        })
                }
                // CR 611.2d: one value read once for both stats.
                H::Captured | H::Entering => {
                    (power.is_some() || toughness.is_some())
                        && (self.fixed_amounts()
                            || at(&[H::Captured]) && power.is_some() && power == toughness)
                }
                _ => false,
            },
            Self::SwitchPowerToughness => at(&[H::Captured]) && alone,
            // CR 702.147a: "decayed" alone would leave out its trigger.
            Self::AddKeywords { keywords }
                if (keywords.iter())
                    .any(|k| k.is_color_protection() || *k == KeywordAbility::Decayed) =>
            {
                false
            }
            Self::AddKeywords { keywords } => match to.holder {
                H::Source | H::Attached | H::Set | H::FromGraveyard => {
                    !keywords.is_empty()
                        && keywords.iter().all(|k| match k {
                            // CR 702.11, 702.12, 702.18: these work on
                            // noncreature permanents as well.
                            KeywordAbility::Ascend
                            | KeywordAbility::Hexproof
                            | KeywordAbility::Indestructible
                            | KeywordAbility::Shroud => true,
                            KeywordAbility::Flash
                            | KeywordAbility::ProtectionFromEverything
                            | KeywordAbility::Flanking => false,
                            _ => creatures,
                        })
                }
                H::FromEmblem => !keywords.is_empty(),
                H::Captured => crate::supported_temporary_keywords(keywords),
                H::Entering => {
                    crate::supported_temporary_keywords(keywords)
                        && !keywords.contains(&KeywordAbility::Haste)
                }
                // CR 113.6, 702.62a: only markers read in exile.
                H::Exiled => *keywords == [KeywordAbility::Suspend],
                H::Elsewhere | H::Spell => false,
            },
            // CR 702.16a, 903.4f: live protection is read in layer 6.
            Self::ColorProtection { colors } => {
                creatures
                    && !at(&[H::Elsewhere, H::Spell, H::Exiled])
                    && match colors {
                        ColorsValue::Listed { colors } => colors_within(colors, 1, 5),
                        ColorsValue::Chosen { .. } => at(&[H::Captured]),
                        ColorsValue::OutsideCommanderIdentity {} => by_static,
                        ColorsValue::SourceChosen {} => false,
                    }
            }
            Self::QualityProtection { qualities } => {
                creatures
                    && !at(&[H::Elsewhere, H::Spell, H::Exiled])
                    && Pred::valid_protection(qualities)
            }
            // CR 113.10b: flash never functions on the battlefield and
            // printed protection from everything is read from the card.
            Self::RemoveKeywords { keywords } | Self::ForbidKeywords { keywords } => {
                at(&[H::Attached, H::Set, H::Captured])
                    && creatures
                    && loss_apart
                    && distinct(keywords)
                    && !keywords.iter().any(|k| {
                        matches!(
                            k,
                            KeywordAbility::Flash
                                | KeywordAbility::ProtectionFromEverything
                                | KeywordAbility::Decayed
                                | KeywordAbility::Flanking
                        )
                    })
            }
            // CR 613.6: the list order is the one rule for which of the same
            // effect's grants stay.
            Self::RemoveAllAbilities => {
                at(&[H::Attached, H::Set, H::Captured])
                    && loss_apart
                    && !(all.iter())
                        .take_while(|c| **c != Self::RemoveAllAbilities)
                        .any(Self::grants)
            }
            Self::GrantAbility { ability } => match ability {
                GrantedAbility::Mana(a) => {
                    at(&[H::Source, H::Attached, H::Set, H::FromGraveyard])
                        && granted_mana_supported(to.scope, to.condition, a)
                }
                GrantedAbility::Activated(a) => {
                    at(&[H::Source, H::Attached, H::Set, H::Captured])
                        && granted_activated_supported(to.scope, a)
                }
                GrantedAbility::Triggered(a) if to.holder == H::Exiled => {
                    held_trigger_supported(a, crate::FunctioningZone::Exile)
                }
                GrantedAbility::Triggered(a) => {
                    at(&[H::Source, H::Attached, H::Set, H::Captured])
                        && granted_triggered_supported(to.condition, a)
                }
            },
            Self::AbilitiesOf { of } => {
                at(&[H::Source, H::Attached, H::Set])
                    && to.condition.is_none()
                    && to
                        .printed
                        .is_some_and(|d| borrowed_abilities_supported(to.scope, of, d))
            }
            Self::Colors { colors, .. } => {
                !at(&[H::FromGraveyard, H::FromEmblem, H::Exiled])
                    && match colors {
                        // CR 105.4: distinct colors, never colorless.
                        ColorsValue::Listed { colors } => colors_within(colors, 0, 5),
                        // Checked as it is named (`ChosenValue::within`).
                        ColorsValue::Chosen { .. } => at(&[H::Captured, H::Spell]),
                        // CR 607.2d, 613.8a: the source's linked entry
                        // color, which no layer changes.
                        ColorsValue::SourceChosen {} => {
                            to.printed.is_some_and(|d| entry_choice(d, true))
                        }
                        ColorsValue::OutsideCommanderIdentity {} => false,
                    }
            }
            // CR 205.1b: types added to every other type.
            Self::AddTypes { kinds } => {
                !at(&[
                    H::FromGraveyard,
                    H::FromEmblem,
                    H::Spell,
                    H::Exiled,
                    H::Entering,
                ]) && adds_only
                    && distinct(kinds)
                    && kinds.iter().all(|k| match k {
                        CardKind::Artifact => true,
                        CardKind::Enchantment => by_static,
                        CardKind::Creature => {
                            sets_base
                                || to.printed_stats
                                    && kinds.contains(&CardKind::Artifact)
                                    && !any(|c| {
                                        matches!(
                                            c,
                                            Self::Subtypes { .. } | Self::SetPowerToughness { .. }
                                        )
                                    })
                        }
                        _ => false,
                    })
            }
            Self::AddSupertype { supertype } => {
                at(&[H::FromEmblem]) && *supertype == Supertype::Legendary
            }
            // CR 205.1a-b, 205.3d: only a creature has creature types.
            Self::Subtypes {
                op,
                family: SubtypeFamily::Creature,
                subtypes,
            } => {
                let listed = distinct(subtypes) && subtypes.iter().all(|s| is_creature_subtype(s));
                (to.creature || animates)
                    && match (to.holder, op) {
                        (H::Source | H::Attached | H::Set | H::Elsewhere, ChangeOp::Add) => {
                            // CR 613.8: a scope its own change can't alter.
                            // Not yet beside another type change.
                            listed
                                && adds_only
                                && to
                                    .scope
                                    .filter()
                                    .is_none_or(|f| super::statics::only_stable_creature_filter(&f))
                                && all.iter().filter(|c| c.layer() == Layer::Type).count() == 1
                        }
                        (H::Source | H::Attached | H::Entering, ChangeOp::Set)
                        | (H::Entering | H::Captured, ChangeOp::Add) => listed,
                        (H::Captured, ChangeOp::Set) => listed || subtypes.is_empty(),
                        _ => false,
                    }
            }
            // CR 205.1b, 205.3d, 305.6-7: a basic land type brings its
            // intrinsic mana ability; setting one drops the land's others.
            Self::Subtypes {
                op,
                family: SubtypeFamily::Land,
                subtypes,
            } => {
                let sets_land = any(
                    |c| matches!(c, Self::SetCardTypes { kinds } if kinds.contains(&CardKind::Land)),
                );
                distinct(subtypes)
                    && match op {
                        ChangeOp::Add => {
                            at(&[H::Attached, H::Set, H::Elsewhere])
                                && adds_only
                                && to.requires(CardKind::Land)
                                && subtypes.iter().all(|s| is_land_subtype(s))
                        }
                        ChangeOp::Set => {
                            at(&[H::Source, H::Attached, H::Set])
                                && (to.requires(CardKind::Land) || sets_land)
                                && subtypes.iter().all(|s| is_basic_land_type(s))
                        }
                    }
            }
            // CR 205.1a: in canonical order. Instants and sorceries keep
            // their type. A creature needs its base power and toughness.
            Self::SetCardTypes { kinds } => {
                at(&[H::Source, H::Attached])
                    && distinct(kinds)
                    && kinds.is_sorted()
                    && kinds.iter().all(|k| {
                        matches!(
                            k,
                            CardKind::Land
                                | CardKind::Creature
                                | CardKind::Artifact
                                | CardKind::Enchantment
                        )
                    })
                    && (!kinds.contains(&CardKind::Creature)
                        || to.requires(CardKind::Creature)
                        || sets_base)
            }
            Self::RemoveCardTypes { kinds } => {
                at(&[H::Source])
                    && alone
                    && *kinds == [CardKind::Creature]
                    && to
                        .printed
                        .is_some_and(|d| d.characteristics.kind == CardKind::Creature)
            }
            // CR 205.3d, 205.3m, 613.8a: every creature type counts only
            // while the holder is a creature, so a static's scope reads
            // nothing layer 4 changes beyond card types. Not yet beside
            // another change of a static.
            Self::AllCreatureTypes => match to.holder {
                H::Captured => true,
                H::Source => {
                    alone
                        && to
                            .printed
                            .is_some_and(|d| d.characteristics.kind == CardKind::Creature)
                }
                H::Attached | H::Set | H::Elsewhere => {
                    alone && to.scope.attachment().is_none_or(<[Atom]>::is_empty)
                }
                _ => false,
            },
            // CR 303.4m, 613.1b: "You control enchanted …" is an Aura's whole
            // layer-2 effect. "You" is its controller as layer 2 orders it
            // (CR 613.8a).
            Self::Controller { player } => {
                alone
                    && match to.holder {
                        H::Attached => {
                            to.condition.is_none() && *player == PlayerExpr::static_controller()
                        }
                        H::Captured => true,
                        _ => false,
                    }
            }
            Self::Copy { .. } => at(&[H::Captured]) && alone,
        }
    }

    /// CR 113.10, 205.1a: whether this change removes types or abilities, or
    /// forbids some, rather than only adding.
    pub(super) fn takes_away(&self) -> bool {
        matches!(
            self,
            Self::SetCardTypes { .. }
                | Self::RemoveCardTypes { .. }
                | Self::Subtypes {
                    op: ChangeOp::Set,
                    ..
                }
                | Self::RemoveAllAbilities
                | Self::RemoveKeywords { .. }
                | Self::ForbidKeywords { .. }
        )
    }

    /// CR 613.1b, 613.4c-d: control, a signed change or a switch.
    pub(super) fn moves_or_modifies(&self) -> bool {
        matches!(
            self,
            Self::Controller { .. } | Self::PowerToughness { .. } | Self::SwitchPowerToughness
        )
    }

    /// CR 113.10a: whether this change gives an ability, keyword or quoted.
    pub(super) fn grants(&self) -> bool {
        self.grants_unquoted() || self.grants_ability()
    }
}

/// What a duration ends: the three kinds of resolving effect that last.
pub enum Lasts<'a> {
    Changes {
        what: &'a SetExpr,
        changes: &'a [Change],
    },
    Combat(CombatHold),
    Rule(&'a InstallableRule),
}

/// Whether combat rules bind one named object, which "for as long as" can
/// ask about, or a class of creatures.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CombatHold {
    Named,
    Class,
}

impl Until {
    /// CR 611.2a-b, 514.2, 800.4m: whether `effect` can last this long: one
    /// row per duration. The checker, the engine as it creates an effect and
    /// restore ask this one rule. A row that lists what it takes lists the
    /// pairs read so far; none is a rule against the others.
    pub fn admits(&self, effect: &Lasts<'_>) -> bool {
        use InstallableRule as R;
        let list = match effect {
            Lasts::Changes { changes, .. } => *changes,
            _ => &[],
        };
        let has = |test: fn(&Change) -> bool| list.iter().any(test);
        let control = has(|c| matches!(c, Change::Controller { .. }));
        let switch = has(|c| matches!(c, Change::SwitchPowerToughness));
        let pump = switch || has(|c| matches!(c, Change::PowerToughness { .. }));
        let grants = !list.is_empty() && list.iter().all(Change::grants);
        // CR 608.2c, 611.2a, 400.7: an effect with no printed duration stays
        // with the exiled card, or the bound result, it was put on.
        let follows = match effect {
            Lasts::Changes { what, .. } => match what {
                SetExpr::LiveResult {
                    zone: ResultZone::Exile,
                    ..
                } => grants,
                SetExpr::Pool {
                    pool: Ref::BoundVar { .. },
                } => !grants,
                _ => false,
            },
            _ => false,
        };
        if follows {
            return *self == Self::Indefinite;
        }
        match (self, effect) {
            (Self::EndOfTurn, Lasts::Changes { .. } | Lasts::Combat(_)) => true,
            (Self::EndOfTurn, Lasts::Rule(rule)) => {
                !matches!(rule, R::Activation(_) | R::UntapSkip { .. })
            }
            // CR 500.5a, 511.2: "until end of combat" (Murk Dwellers).
            (Self::EndOfCombat, Lasts::Changes { .. }) => !control && !switch && !grants,
            (Self::EndOfCombat, Lasts::Combat(_)) => true,
            (Self::EndOfCombat, Lasts::Rule(_)) => false,
            (Self::ControllerNextTurn, Lasts::Changes { .. }) => !control && !switch,
            (Self::ControllerNextTurn, Lasts::Combat(_)) => true,
            (Self::ControllerNextTurn, Lasts::Rule(rule)) => matches!(
                rule,
                R::Player(_)
                    | R::PlayerKeywords { .. }
                    | R::MaximumHandSize { .. }
                    | R::Activation(_)
            ),
            (Self::EndOfControllerNextTurn, Lasts::Changes { .. }) => control || grants,
            (Self::EndOfControllerNextTurn, Lasts::Rule(rule)) => matches!(rule, R::Player(_)),
            (Self::EndOfControllerNextTurn, Lasts::Combat(_)) => false,
            (Self::ControllerNextStep { .. }, _) => false,
            // CR 611.2b: the checker reads the bound (`CondSite::Duration`).
            (Self::AsLongAs { .. }, Lasts::Changes { .. }) => !pump,
            (Self::AsLongAs { cond }, Lasts::Combat(hold)) => {
                *hold == CombatHold::Named && cond.reads_recipient_counters()
            }
            (Self::AsLongAs { .. }, Lasts::Rule(rule)) => {
                matches!(rule, R::UntapSkip { next: false, .. })
            }
            // CR 611.2a, 400.7: with no stated duration a change lasts while
            // its holder remains the same object. Pumps, creature types
            // alone, losses and most grants are always printed with one.
            (Self::Indefinite, Lasts::Changes { what, .. }) => {
                if grants {
                    list.len() == 1
                        && list[0].grants_unquoted()
                        && matches!(
                            what,
                            SetExpr::LiveResult {
                                zone: ResultZone::Battlefield,
                                ..
                            } | SetExpr::Pool {
                                pool: Ref::StepResult {
                                    role: StepRole::Objects,
                                    ..
                                },
                            }
                        )
                } else {
                    !pump
                        && !has(|c| c.takes_away() && c.layer() == Layer::Ability)
                        && !list.iter().all(|c| {
                            matches!(c, Change::Subtypes { .. } | Change::AllCreatureTypes)
                        })
                }
            }
            (Self::Indefinite, Lasts::Combat(_)) => false,
            (Self::Indefinite, Lasts::Rule(rule)) => matches!(
                rule,
                R::Player(_)
                    | R::PlayerKeywords { .. }
                    | R::MaximumHandSize { .. }
                    // It ends at its step or as its permanent leaves.
                    | R::UntapSkip { next: true, .. }
            ),
        }
    }
}
