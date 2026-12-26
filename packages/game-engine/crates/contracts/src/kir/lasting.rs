//! What a lasting effect changes and how long it lasts (CR 611, 613): one
//! row per [`Change`], which the checker asks, and one per [`Until`], which
//! the engine as it creates an effect and restore ask too.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::statics::{
    Counting, borrowed_abilities_supported, held_trigger_supported, member_mana_value,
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

impl Lasting<Open> {
    /// CR 604.3a: a static that only sets or adds its own source's colors or
    /// subtypes, under no condition, is a characteristic-defining ability.
    /// CR 613.3: it applies before every other effect of its layer.
    pub fn defines(&self) -> bool {
        self.hold.scope == Scope::Source
            && self.hold.condition.is_none()
            && (self.changes.iter())
                .all(|c| matches!(c, Change::Colors { .. } | Change::Subtypes { .. }))
    }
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
                Scope::Source => {
                    printed.characteristics.can_have_creature_types()
                        || condition.is_some_and(|c| animated_by(printed, c))
                }
                Scope::Matching { .. } => scope.filter().is_some_and(|f| f.creature_filter(true)),
            },
            printed_stats: match scope {
                Scope::Source => printed.characteristics.power.is_some(),
                Scope::Matching { .. } => scope.filter().is_some_and(|f| vehicles(&f)),
            },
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

    /// CR 205.3d: a land type is a land's alone; a creature type can be a
    /// Kindred card's.
    fn requires(&self, kind: CardKind) -> bool {
        self.scope.filter().is_some_and(|f| {
            f.0.iter().any(|atom| match atom {
                Atom::Type { kind: stated } => *stated == kind,
                Atom::Subtype { subtype } => {
                    kind == CardKind::Land && subtype_card_type(subtype) == Some(kind)
                }
                _ => false,
            })
        })
    }
}

/// CR 722.2b: whether `condition` starts with the one under which a static of
/// this card makes it a creature.
fn animated_by(printed: &crate::Definition, condition: &Cond) -> bool {
    let first = match condition {
        Cond::All { conditions } => conditions.first(),
        _ => None,
    };
    printed.static_abilities.iter().any(|a| {
        matches!(&a.effect, StaticEffect::Continuous(Lasting {
            hold: Open { scope: Scope::Source, condition: Some(gate) },
            changes,
        }) if (gate == condition || Some(gate) == first)
            && changes.iter().any(|change| matches!(change, Change::AddTypes { kinds }
                if kinds.contains(&CardKind::Creature))))
    })
}

/// CR 301.7a: a Vehicle has a printed power and toughness.
pub(super) fn vehicles(filter: &Pred) -> bool {
    filter
        .0
        .iter()
        .any(|a| matches!(a, Atom::Subtype { subtype } if subtype == "Vehicle"))
}

/// Keywords an effect may give, none twice but those whose numbers add up.
pub(super) fn given_keywords(keywords: &[Keyword]) -> bool {
    !keywords.is_empty()
        && keywords.iter().all(|k| k.name.facts().given)
        && crate::keywords_fit(keywords)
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
        // CR 208.3, 613.6: the same effect can make its holders creatures in
        // layer 4 and set both base values in 7b.
        let becomes = |kind: CardKind| {
            all.iter().any(|c| match c {
                Self::AddTypes { kinds } | Self::SetCardTypes { kinds } => kinds.contains(&kind),
                _ => false,
            })
        };
        let animates = becomes(CardKind::Creature);
        let creatures = to.creature || !by_static || animates;
        // CR 205.3d: they have the card type its subtypes need. A resolving
        // effect gives none to a holder without it.
        let has = |kind: CardKind| !by_static || to.requires(kind) || becomes(kind);
        let sets_base = any(|c| {
            matches!(
                c,
                Self::SetPowerToughness {
                    power: Some(_),
                    toughness: Some(_)
                }
            )
        });
        // CR 608.2d: a chosen subtype is named as the effect is applied.
        let named = |subtypes: &SubtypesValue, fits: fn(&str) -> bool| match subtypes {
            SubtypesValue::Listed { subtypes } => {
                distinct(subtypes) && subtypes.iter().all(|s| fits(s))
            }
            SubtypesValue::Chosen { of } => of.answer_var().is_some() && at(&[H::Captured]),
        };
        let linked = |subtypes: &SubtypesValue, kind| {
            matches!(subtypes, SubtypesValue::Chosen { of }
                if to.printed.is_some_and(|d| Links::of(d).answers(of, kind)))
        };
        match self {
            // CR 613.4c, 613.8a: live opponents and counters on objects are
            // independent of layer-7 results.
            Self::PowerToughness { power, toughness } => match to.holder {
                H::Source | H::Attached | H::Set => {
                    creatures
                        && [power, toughness].into_iter().all(|n| {
                            n.as_fixed().is_some()
                                || Counting::modifying(to.printed, to.scope.member()).supplies(n)
                        })
                }
                H::FromEmblem => self.fixed_amounts(),
                H::Captured => true,
                _ => false,
            },
            Self::SetPowerToughness { power, toughness } => match to.holder {
                H::Source | H::Attached | H::Set => {
                    creatures
                        && (power.is_some() || toughness.is_some())
                        && (power.iter().chain(toughness))
                            .all(|n| n.as_fixed().is_some() || member_mana_value(to.scope, n))
                }
                // CR 611.2d: a value is read once, as the effect begins.
                H::Captured => power.is_some() || toughness.is_some(),
                H::Entering => (power.is_some() || toughness.is_some()) && self.fixed_amounts(),
                _ => false,
            },
            Self::MultiplyPowerToughness { power, toughness } => {
                let printed = |times: &u8| (1..=3).contains(times);
                at(&[H::Captured])
                    && [power, toughness].into_iter().all(printed)
                    && power.max(toughness) > &1
            }
            Self::SwitchPowerToughness => at(&[H::Captured]) && alone,
            Self::AddKeywords { keywords } => match to.holder {
                H::Source | H::Attached | H::Set | H::FromGraveyard | H::FromEmblem => {
                    given_keywords(keywords)
                        && (creatures
                            || keywords
                                .iter()
                                .all(|k| k.name.facts().holder != crate::KeywordHolder::Creature))
                }
                H::Captured => given_keywords(keywords),
                H::Entering => given_keywords(keywords) && !keywords.has(KeywordAbility::Haste),
                // CR 113.6, 702.62a: only markers read in exile.
                H::Exiled => *keywords == [KeywordAbility::Suspend.into()],
                H::Elsewhere | H::Spell => false,
            },
            // CR 702.11d: the one keyword whose variants are all values.
            Self::KeywordsAmong { keyword, .. } => {
                *keyword == KeywordAbility::Hexproof && at(&[H::Captured])
            }
            // CR 702.16a, 903.4f: live protection is read in layer 6.
            Self::ColorProtection { colors } => {
                creatures
                    && !at(&[H::Elsewhere, H::Spell, H::Exiled])
                    && match colors {
                        ColorsValue::Listed { colors } => colors_within(colors, 1, 5),
                        ColorsValue::Chosen { of } => {
                            of.answer_var().is_some() && at(&[H::Captured])
                                || (to.printed)
                                    .is_some_and(|d| Links::of(d).answers(of, ValueKind::Colors))
                        }
                        ColorsValue::OutsideCommanderIdentity {} => by_static,
                    }
            }
            Self::QualityProtection { qualities } => {
                creatures
                    && !at(&[H::Elsewhere, H::Spell, H::Exiled])
                    && Pred::valid_protection(qualities)
                    && match to.printed {
                        Some(d) => qualities
                            .iter()
                            .all(|q| super::statics::answers_linked(q, d)),
                        None => at(&[H::Captured]) || !qualities.iter().any(Pred::reads_answer),
                    }
            }
            Self::PlayerProtection { player } => {
                creatures && to.printed.is_some_and(|d| Links::of(d).names(player))
            }
            // CR 113.10b: losing the name would leave the abilities that
            // came with it, and a name no effect gives is read elsewhere.
            Self::RemoveKeywords { keywords } | Self::ForbidKeywords { keywords } => {
                at(&[H::Attached, H::Set, H::Captured])
                    && creatures
                    && distinct(keywords)
                    && keywords.iter().all(|k| {
                        let facts = k.facts();
                        facts.whole && facts.given || k.is_color_protection()
                    })
            }
            // CR 613.6: the list order is the one rule for which of the same
            // effect's grants stay.
            Self::RemoveAllAbilities => {
                at(&[H::Attached, H::Set, H::Captured])
                    && !(all.iter())
                        .take_while(|c| **c != Self::RemoveAllAbilities)
                        .any(Self::grants)
            }
            Self::GrantAbility { ability } => match ability {
                GrantedAbility::Mana(a) => {
                    at(&[
                        H::Source,
                        H::Attached,
                        H::Set,
                        H::FromGraveyard,
                        H::Captured,
                    ]) && granted_mana_supported(to.scope, to.condition, a)
                }
                GrantedAbility::Activated(a) if to.holder == H::FromGraveyard => {
                    *to.scope == Scope::Source && graveyard_activated_supported(a)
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
                        && granted_triggered_supported(a)
                }
                // CR 613.7a: a layer-6 effect of the holder's own.
                GrantedAbility::Static(a)
                    if let Some((keywords, condition)) = a.held_keywords() =>
                {
                    let own = Self::AddKeywords {
                        keywords: keywords.to_vec(),
                    };
                    let holder = Holders {
                        holder: H::Source,
                        scope: &Scope::Source,
                        condition: Some(condition),
                        ..*to
                    };
                    at(&[H::Attached, H::Set, H::Captured])
                        && super::statics::condition_supported(
                            condition,
                            Moment::Below(Layer::Ability),
                        )
                        && own.admitted(std::slice::from_ref(&own), &holder)
                }
                GrantedAbility::Static(a) => {
                    at(&[H::Attached, H::Set, H::Captured])
                        && super::statics::granted_entry_supported(a)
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
                        // Checked as it is named (`PickedValue::within`).
                        ColorsValue::Chosen { of } if of.answer_var().is_some() => {
                            at(&[H::Captured, H::Spell])
                        }
                        // CR 607.2d, 613.8a: a color the source keeps, which
                        // no layer changes.
                        ColorsValue::Chosen { of } => (to.printed)
                            .is_some_and(|d| Links::of(d).answers(of, ValueKind::Colors)),
                        ColorsValue::OutsideCommanderIdentity {} => false,
                    }
            }
            // CR 205.1b: types added to every other type.
            Self::AddTypes { kinds } => {
                !at(&[H::FromGraveyard, H::FromEmblem, H::Spell, H::Exiled])
                    && distinct(kinds)
                    && kinds.iter().all(|k| match k {
                        CardKind::Artifact | CardKind::Enchantment => true,
                        CardKind::Land => !at(&[H::Elsewhere]),
                        CardKind::Creature => to.creature || sets_base || to.printed_stats,
                        _ => false,
                    })
            }
            // CR 205.4b: apart from every card type and subtype. Restore
            // relies on no effect changing basic or removing legendary.
            Self::AddSupertype { supertype } => match supertype {
                Supertype::Legendary => {
                    at(&[H::Source, H::Attached, H::Set, H::Captured, H::FromEmblem])
                }
                Supertype::Snow => at(&[H::Source, H::Attached, H::Set, H::Captured]),
                Supertype::Basic => false,
            },
            Self::RemoveSupertype { supertype } => {
                *supertype == Supertype::Snow && at(&[H::Attached, H::Set, H::Captured])
            }
            // CR 205.1a-b, 205.3d: only a creature has creature types. The
            // resolver re-reads a scope after every other layer-4 effect
            // (CR 613.8), and an effect's own change never moves its scope.
            Self::Subtypes {
                op,
                family: SubtypeFamily::Creature,
                subtypes,
            } => {
                creatures
                    && (linked(subtypes, ValueKind::CreatureType)
                        || named(subtypes, is_creature_subtype)
                        || *op == ChangeOp::Set
                            && at(&[H::Attached, H::Set, H::Captured])
                            && subtypes.listed().is_some_and(<[String]>::is_empty))
                    && match to.holder {
                        H::Source | H::Attached | H::Set | H::Entering | H::Captured => true,
                        H::Elsewhere => *op == ChangeOp::Add,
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
                let linked = linked(subtypes, ValueKind::LandType);
                has(CardKind::Land)
                    && match op {
                        ChangeOp::Add => {
                            at(&[H::Attached, H::Set, H::Elsewhere, H::Captured])
                                && (linked || named(subtypes, is_land_subtype))
                        }
                        ChangeOp::Set => {
                            at(&[H::Source, H::Attached, H::Set, H::Captured])
                                && (linked
                                    || named(subtypes, is_basic_land_type)
                                    || subtypes.listed().is_some_and(<[String]>::is_empty))
                        }
                    }
            }
            Self::Subtypes {
                family: SubtypeFamily::Artifact,
                subtypes,
                ..
            } => {
                has(CardKind::Artifact)
                    && at(&[H::Source, H::Attached, H::Set, H::Captured])
                    && named(subtypes, |s| {
                        subtype_card_type(s) == Some(CardKind::Artifact)
                    })
            }
            // CR 205.1a: in canonical order. Instants and sorceries keep
            // their type. A creature needs its base power and toughness.
            Self::SetCardTypes { kinds } => {
                at(&[H::Source, H::Attached, H::Set, H::Captured, H::Entering])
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
                    && (!kinds.contains(&CardKind::Creature) || to.creature || sets_base)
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
            // while the holder is a creature.
            Self::AllCreatureTypes => match to.holder {
                H::Captured | H::Attached | H::Set | H::Elsewhere => true,
                H::Source => to
                    .printed
                    .is_some_and(|d| d.characteristics.kind == CardKind::Creature),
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
            // CR 707.9b: a copy's exception alone.
            Self::Name { .. } => false,
        }
    }

    /// CR 113.10, 205.1a: whether this change removes types or abilities, or
    /// forbids some, rather than only adding.
    pub(super) fn takes_away(&self) -> bool {
        matches!(
            self,
            Self::SetCardTypes { .. }
                | Self::RemoveCardTypes { .. }
                | Self::RemoveSupertype { .. }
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
            Self::Controller { .. }
                | Self::PowerToughness { .. }
                | Self::MultiplyPowerToughness { .. }
                | Self::SwitchPowerToughness
        )
    }

    /// CR 113.10a: whether this change gives an ability, keyword or quoted.
    pub(super) fn grants(&self) -> bool {
        self.grants_unquoted() || self.grants_ability()
    }
}

/// What a duration ends: the four kinds of resolving effect that last.
pub enum Lasts<'a> {
    Changes {
        what: &'a SetExpr,
        changes: &'a [Change],
    },
    Combat(CombatHold),
    Rule(&'a InstallableRule),
    Replacement(&'a Replacement),
}

/// Whether combat rules bind one named object, which "for as long as" can
/// ask about, or a class of creatures, perhaps of one player.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CombatHold {
    Named,
    Class { of_player: bool },
}

impl Until {
    /// CR 611.2a-b, 514.2, 800.4m: whether `effect` can last this long. The
    /// checker, the engine as it creates an effect and restore ask this one
    /// rule. Changes and combat rules last any time but what a row says; an
    /// installed rule or replacement lists the durations read so far, and
    /// none is a rule against the others.
    pub fn admits(&self, effect: &Lasts<'_>) -> bool {
        use InstallableRule as R;
        match (self, effect) {
            (until, Lasts::Changes { what, changes }) => {
                let grants = !changes.is_empty() && changes.iter().all(Change::grants);
                // CR 608.2c, 611.2a, 400.7: what an exiled card, or a bound
                // result, was given has no printed duration and stays with it.
                let follows = match what {
                    SetExpr::Past {
                        of: Past::Step { .. },
                        reached: Some(ZoneExpr::Exile),
                        ..
                    } => grants,
                    SetExpr::Pool {
                        pool: Ref::BoundVar { .. },
                    } => !grants,
                    _ => false,
                };
                // A change to characteristics names no player to wait for, and
                // only a permission ends with the next exile.
                !matches!(until, Self::DuringNextTurn | Self::NextLinkedExile)
                    && (!follows || *until == Self::Indefinite)
            }
            // CR 611.2b: each bound names one permanent. The engine reads the
            // player whose turn it is from the class it saved.
            (Self::AsLongAs { .. }, Lasts::Combat(hold)) => *hold == CombatHold::Named,
            (Self::DuringNextTurn, Lasts::Combat(hold)) => {
                *hold == CombatHold::Class { of_player: true }
            }
            (Self::NextLinkedExile, Lasts::Combat(_) | Lasts::Rule(_)) => false,
            (_, Lasts::Combat(_)) => true,
            (Self::EndOfTurn, Lasts::Rule(rule)) => {
                !matches!(rule, R::Activation(_) | R::UntapSkip { .. })
            }
            (Self::ControllerNextTurn, Lasts::Rule(rule)) => matches!(
                rule,
                R::Player(_)
                    | R::PlayerKeywords { .. }
                    | R::MaximumHandSize { .. }
                    | R::Activation(_)
            ),
            (Self::EndOfControllerNextTurn | Self::DuringNextTurn, Lasts::Rule(rule)) => {
                matches!(rule, R::Player(_))
            }
            (Self::AsLongAs { .. }, Lasts::Rule(rule)) => {
                matches!(rule, R::UntapSkip { next: false, .. })
            }
            (Self::Indefinite, Lasts::Rule(rule)) => matches!(
                rule,
                R::Player(_)
                    | R::PlayerKeywords { .. }
                    | R::MaximumHandSize { .. }
                    // It ends at its step or as its permanent leaves.
                    | R::UntapSkip { next: true, .. }
            ),
            (Self::EndOfCombat | Self::ControllerNextStep { .. }, Lasts::Rule(_)) => false,
            // CR 400.7: "if it would leave the battlefield, exile it instead"
            // lasts while that permanent does.
            (until, Lasts::Replacement(replacement)) => match replacement.event {
                ReplacedEvent::Move { .. } => match until {
                    Self::EndOfTurn => true,
                    Self::Indefinite => (replacement.exiled_instead())
                        .is_some_and(|(subject, ..)| subject.named().is_some()),
                    _ => false,
                },
                ReplacedEvent::Damage(_) => matches!(
                    until,
                    Self::EndOfTurn | Self::ControllerNextTurn | Self::AsLongAs { .. }
                ),
                _ => matches!(until, Self::EndOfTurn | Self::ControllerNextTurn),
            },
        }
    }
}
