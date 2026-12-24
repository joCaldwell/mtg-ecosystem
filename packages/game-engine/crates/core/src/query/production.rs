//! CR 601.2g–h, 605.3 and 611.3a. Shared predicates over printed effects
//! for payment plans and the funding proof. No access to hidden game state.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::KeywordList;
use mtg_contracts::kir::{
    ActivationProhibition, Amount, Atom, Change, ChangeOp, Cmp, Cond, EventChange, EventPattern,
    GrantedAbility, HistoryEvent, Lasting, Measure, Open, PlayerAction, PlayerExpr,
    PlayerRestriction, Pred, Ref, ReplacedEvent, Scope, SetExpr, SpellAbilityGrant,
    SpellCostChange, SpellRuleGift, StaticRule, SubtypeFamily, ZoneExpr,
};
use mtg_contracts::{
    ActivationCost, CardKind, CostTerm, CounterPlacementSubject, Definition, FunctioningZone,
    KeywordAbility, ManaAbility, ManaColors, ManaProduction, ObjectCost, StaticEffect,
    TriggeredAbility, spent_mana_read,
};
use mtg_view::ManaText;

/// What the whole battlefield lets a payment change, read once per query.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct BoardReads {
    /// A mana ability the caller asks about may read power or toughness
    /// ([`mana_reads_pt`]); otherwise a P/T change cannot change production.
    pub reads_pt: bool,
    /// Something can put counters on an object during a payment
    /// ([`damage_moves_counters`]) or take them off as a cost
    /// ([`moves_no_counter`]); then `Atom::Counters` is unstable.
    pub counters_move: bool,
    /// CR 302.6: some counted source is a creature that only haste lets
    /// tap. For any other source a haste change cannot change production.
    pub haste_matters: bool,
    /// Some creature may stop being one during the payment
    /// ([`OwnChange::StopsCreature`]).
    pub creatures_stop: bool,
}

/// What the holder of a static does during the payment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Holder {
    /// An emblem (CR 114.4), or a permanent the payment doesn't use.
    Stays,
    /// A source a plan may use. `leaves`: some offered option sacrifices it.
    Source { leaves: bool },
    /// Any permanent, for an upper bound that names no sources.
    Bound,
}

/// Whether a static can change production during payment. The caller
/// supplies its work budget, what the holder does and what the board reads.
/// `may_leave`: whether the payment may remove a permanent that matches a
/// filter, read for the static's controller; when unsure, it may.
pub(crate) fn static_interference(
    effect: &StaticEffect,
    holder: Holder,
    board: BoardReads,
    may_leave: impl Fn(&Pred) -> bool,
    mut charge: impl FnMut(usize) -> Option<()>,
) -> Option<bool> {
    let reads_pt = board.reads_pt;
    let may_change = |condition: &Option<Cond>| {
        !(condition.as_ref()).is_none_or(|c| cond_stable(c, board.counters_move, &may_leave))
    };
    let steady_amount = |amount: &Amount| amount_stable(amount, board.counters_move, &may_leave);
    let own = holder != Holder::Stays;
    Some(match effect {
        StaticEffect::Continuous(Lasting {
            hold: Open {
                scope: affects,
                condition,
            },
            changes,
        }) => {
            charge(changes.len())?;
            let steady = |change: &Change| match change {
                Change::PowerToughness { power, toughness } => {
                    [power, toughness].into_iter().all(steady_amount)
                }
                Change::SetPowerToughness { power, toughness } => {
                    power.iter().chain(toughness).all(steady_amount)
                }
                _ => true,
            };
            // CR 611.3a: a static keeps testing its recipients. A fixed
            // bonus on a group whose membership survives taps is already
            // reflected in the offer. A static that grants a mana-tap trigger
            // interferes; a caller judges each permanent's own trigger apart.
            let reaches_source = match affects {
                Scope::Source => own,
                Scope::Matching { filter, .. } => {
                    charge(filter.0.len())?;
                    may_change(condition) || !tap_stable(filter, board.counters_move)
                }
            };
            // A size on the holder alone moves only with its condition or amount.
            let moves_power = reads_pt
                && match affects {
                    Scope::Source => own && (may_change(condition) || !changes.iter().all(steady)),
                    Scope::Matching { .. } => reaches_source || !changes.iter().all(steady),
                };
            for change in changes {
                let interferes = match change {
                    Change::GrantAbility { ability } => match ability {
                        // CR 613.1f: a tap can change which recipients qualify.
                        GrantedAbility::Triggered(ability) => {
                            triggers_on_mana_tap(ability, &mut charge)?
                        }
                        GrantedAbility::Mana(mana) => {
                            reaches_source || mana.production.reads_colors()
                        }
                        GrantedAbility::Activated(_) => false,
                        // CR 611.3a: a tap can end the holder's own condition.
                        GrantedAbility::Static(given) => {
                            board.haste_matters
                                && given
                                    .held_keywords()
                                    .is_some_and(|(held, _)| held.has(KeywordAbility::Haste))
                        }
                    },
                    // CR 607.2a: no payment changes the linked cards, so only
                    // a changing recipient does; each caller reads the
                    // abilities themselves on their holders.
                    Change::AbilitiesOf { .. } => {
                        reaches_source && matches!(affects, Scope::Matching { .. })
                    }
                    Change::RemoveAllAbilities
                    | Change::Subtypes { .. }
                    | Change::Colors { .. }
                    | Change::AddTypes { .. }
                    | Change::AddSupertype { .. }
                    | Change::RemoveSupertype { .. }
                    | Change::SetCardTypes { .. }
                    | Change::RemoveCardTypes { .. }
                    | Change::AllCreatureTypes
                    | Change::Controller { .. }
                    | Change::Copy { .. } => reaches_source,
                    Change::PowerToughness { .. }
                    | Change::SwitchPowerToughness
                    | Change::SetPowerToughness { .. } => moves_power,
                    // CR 702.16: protection never changes what a tap can do.
                    Change::ColorProtection { .. } | Change::QualityProtection { .. } => false,
                    Change::AddKeywords { .. }
                    | Change::RemoveKeywords { .. }
                    | Change::ForbidKeywords { .. } => {
                        let (count, haste) = match change {
                            Change::AddKeywords { keywords } => {
                                (keywords.len(), keywords.has(KeywordAbility::Haste))
                            }
                            Change::RemoveKeywords { keywords }
                            | Change::ForbidKeywords { keywords } => {
                                (keywords.len(), keywords.contains(&KeywordAbility::Haste))
                            }
                            _ => (0, false),
                        };
                        charge(count)?;
                        // CR 611.3a: a sacrificed holder takes its haste along.
                        (reaches_source || holder == Holder::Source { leaves: true })
                            && board.haste_matters
                            && haste
                    }
                };
                if interferes {
                    return Some(true);
                }
            }
            false
        }
        StaticEffect::Rule { rule, condition } => match rule {
            StaticRule::Replacement { replacement } => match replacement.event {
                ReplacedEvent::ProduceMana => true,
                ReplacedEvent::Move { .. }
                | ReplacedEvent::Destroy { .. }
                | ReplacedEvent::Damage(_)
                | ReplacedEvent::DrawCard { .. }
                | ReplacedEvent::GainLife { .. }
                | ReplacedEvent::LoseLife { .. }
                | ReplacedEvent::Mill { .. }
                | ReplacedEvent::PutCounters { .. }
                | ReplacedEvent::CreateTokens { .. } => false,
            },
            // CR 602.5: each source's ban is published on it
            // (`VisibleObject::activation_ban`); the plan relies on that
            // proof only while the ban's reach can't change as sources tap.
            // A ban whose condition may change could switch on mid-sequence,
            // so it interferes.
            // Only statics are enumerated here: a resolved ban
            // (`ResolvedEffectKind::ActivationProhibition`, CR 701.35a) is
            // fixed to one incarnation and doesn't change as sources tap, so
            // the published `activation_ban` already covers it.
            StaticRule::ActivationProhibition(ActivationProhibition { affects, .. }) => {
                may_change(condition)
                    || match affects {
                        Scope::Source => false,
                        Scope::Matching { filter, .. } => {
                            charge(filter.0.len())?;
                            !tap_stable(filter, board.counters_move)
                        }
                    }
            }
            StaticRule::PlayerRestriction(PlayerRestriction { action, .. }) => match action {
                // CR 101.2, 601.3, 104.2b, 104.3, 119.7: none of these
                // changes what a mana ability can do, whatever its condition.
                PlayerAction::Cast { .. }
                | PlayerAction::GainLife
                | PlayerAction::LoseGame
                | PlayerAction::WinGame => false,
                // CR 119.8: each life payment it forbids is already unoffered,
                // so only its condition can switch it on mid-sequence.
                PlayerAction::LoseLife => may_change(condition),
                // CR 602.5, 109.2, 605.1a: a ban on activating abilities of
                // described permanents reads them as the activation begins,
                // so its description must read only what a tap can't change.
                PlayerAction::Activate { abilities, sources } => {
                    let changes_sources = match sources {
                        None => false,
                        Some(filter) => {
                            charge(filter.0.len())?;
                            !tap_stable(filter, board.counters_move)
                        }
                    };
                    abilities.covers(true) && (may_change(condition) || changes_sources)
                }
            },
            // CR 602.2b, 605.1a: both readers already use the price each mana
            // ability is locked at now, so this rule matters only when it
            // can start, stop or vary during the payment. One that names a
            // keyword never covers a mana ability.
            StaticRule::ActivationCost {
                affects,
                abilities,
                change,
                keyword,
                ..
            } => {
                let changes_recipients = match affects {
                    Scope::Source => false,
                    Scope::Matching { filter, .. } => {
                        charge(filter.0.len())?;
                        !tap_stable(filter, board.counters_move)
                    }
                };
                keyword.is_none()
                    && abilities.covers(true)
                    && (may_change(condition)
                        || changes_recipients
                        || match holder {
                            Holder::Stays => false,
                            Holder::Source { leaves } => leaves,
                            // Losing a reduction only raises prices, which an
                            // upper bound may ignore.
                            Holder::Bound => matches!(change, SpellCostChange::Increase { .. }),
                        })
            }
            StaticRule::CostContribution { .. }
            | StaticRule::Combat { .. }
            | StaticRule::Designate { .. }
            | StaticRule::CantTurnOver { .. }
            | StaticRule::CantBeCountered { .. }
            | StaticRule::RestrictStackActions
            | StaticRule::SpellCost { .. }
            | StaticRule::MaximumHandSize { .. }
            | StaticRule::UnspentMana { .. }
            | StaticRule::SpendMana { .. }
            | StaticRule::AdditionalLandPlays { .. }
            | StaticRule::Skip { .. }
            | StaticRule::AdditionalTriggers { .. }
            | StaticRule::NoTriggers { .. }
            | StaticRule::LookPermission { .. }
            | StaticRule::LinkedExileLook
            | StaticRule::RevealAsDrawn
            | StaticRule::PlayPermission { .. }
            | StaticRule::CastAsThoughFlash { .. }
            | StaticRule::DamageCantBePrevented { .. }
            | StaticRule::PlayerKeywords { .. }
            | StaticRule::SpellAbility(_) => false,
            // CR 502.3: read only as the untap step builds its set, never
            // while a mana sequence is open.
            StaticRule::UntapStep { .. } => false,
        },
        StaticEffect::ChooseOnEntry { .. }
        | StaticEffect::EnterAsCopy { .. }
        | StaticEffect::EntersTapped { .. }
        | StaticEffect::EntersDesignated { .. }
        | StaticEffect::DayOnEntry {}
        | StaticEffect::PayLifeOrEnterTapped { .. }
        | StaticEffect::RevealOrEnterTapped { .. }
        | StaticEffect::GiveToEnter { .. }
        | StaticEffect::EntersWithCounters { .. }
        | StaticEffect::EntersWithAnnouncedXCounters { .. } => false,
        StaticEffect::DefinePowerToughness { power, toughness } => {
            own && reads_pt && !power.iter().chain(toughness).all(steady_amount)
        }
    })
}

/// What a static that changes only its holder can do during a payment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum OwnChange {
    /// The holder stays as it is until it leaves.
    Settled,
    /// Keywords may come and go, which matters only to a holder's own mana.
    Keywords,
    /// The holder may also stop being a creature, but can't become one.
    StopsCreature,
}

/// CR 604.3, 611.3a, 700.5: how a static that changes only its holder may
/// change it during a payment. For an upper bound: a holder that leaves can
/// only lower one. `None` for any other static, and when unsure.
pub(crate) fn own_change(effect: &StaticEffect, counters_move: bool) -> Option<OwnChange> {
    let StaticEffect::Continuous(Lasting {
        hold: Open {
            scope: Scope::Source,
            condition,
        },
        changes,
    }) = effect
    else {
        return None;
    };
    let settled = (condition.as_ref()).is_none_or(|cond| own_cond_stable(cond, counters_move));
    // Costs and riders of mana abilities add no permanent, so devotion only
    // falls: "isn't a creature" may start, and never ends.
    let may_only_start = matches!(
        condition,
        Some(Cond::Compare {
            left: Amount::Devotion { .. },
            cmp: Cmp::AtMost,
            right: Amount::Fixed { .. },
        })
    );
    let mut found = OwnChange::Settled;
    for change in changes {
        match change {
            // A caller reads these on whatever has them.
            Change::GrantAbility {
                ability: GrantedAbility::Mana(_) | GrantedAbility::Triggered(_),
            }
            | Change::AbilitiesOf { .. } => return None,
            _ if settled => {}
            Change::AddKeywords { .. }
            | Change::RemoveKeywords { .. }
            | Change::ForbidKeywords { .. } => found = found.max(OwnChange::Keywords),
            Change::RemoveCardTypes { kinds }
                if may_only_start && kinds[..] == [CardKind::Creature] =>
            {
                found = OwnChange::StopsCreature;
            }
            _ => return None,
        }
    }
    Some(found)
}

/// [`cond_stable`] for a condition on the holder itself, where what it was
/// cast for and, while `counters_move` is false, its counters stay.
fn own_cond_stable(cond: &Cond, counters_move: bool) -> bool {
    match cond {
        Cond::Not { condition } => own_cond_stable(condition, counters_move),
        Cond::All { conditions } => conditions.iter().all(|c| own_cond_stable(c, counters_move)),
        Cond::Compare {
            left:
                Amount::CountersOn {
                    object: Ref::Source,
                    ..
                },
            right: Amount::Fixed { .. },
            ..
        } => !counters_move,
        Cond::Compare {
            left,
            right: Amount::Fixed { .. },
            ..
        } => amount_stable(left, counters_move, &|_: &Pred| true),
        cond => cond_stable(cond, counters_move, &|_: &Pred| true),
    }
}

/// CR 205.1b: whether a permanent that stops being a creature could begin to
/// match.
pub(crate) fn admits_noncreature(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        Atom::NotType { .. } | Atom::NotSubtype { .. } => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(admits_noncreature),
        _ => false,
    })
}

/// CR 611.3a, 613.1: whether this static could raise what a player can make
/// once a permanent that makes no mana stops being a creature: it then takes
/// nothing more from that permanent, or begins to change it.
pub(crate) fn follows_creatures(effect: &StaticEffect) -> bool {
    holds_mana_back(effect)
        || matches!(effect, StaticEffect::Continuous(Lasting {
            hold: Open { scope: Scope::Matching { filter, .. }, .. },
            ..
        }) if admits_noncreature(filter))
}

/// CR 602.5, 611.3a: whether the holder's controller could make more mana
/// once this static has ended with its holder. A change of types, colors or
/// copiable values counts whatever it sets, since a ban, a count or
/// summoning sickness (CR 302.6) may read them; a grant only adds, and the
/// caller trusts no amount that reads power. What changed only its holder
/// ends with nothing left to change.
pub(crate) fn holds_mana_back(effect: &StaticEffect) -> bool {
    match effect {
        StaticEffect::Continuous(Lasting { hold, .. }) if hold.scope == Scope::Source => false,
        StaticEffect::Continuous(Lasting { changes, .. }) => {
            changes.iter().any(|change| match change {
                Change::RemoveAllAbilities
                | Change::Subtypes { .. }
                | Change::Colors { .. }
                | Change::AddTypes { .. }
                | Change::AddSupertype { .. }
                | Change::RemoveSupertype { .. }
                | Change::SetCardTypes { .. }
                | Change::RemoveCardTypes { .. }
                | Change::AllCreatureTypes
                // What goes back can also raise its owner's devotion or
                // come under their statics.
                | Change::Controller { .. }
                | Change::Copy { .. } => true,
                Change::RemoveKeywords { keywords } | Change::ForbidKeywords { keywords } => {
                    keywords.contains(&KeywordAbility::Haste)
                }
                Change::PowerToughness { .. }
                | Change::SwitchPowerToughness
                | Change::SetPowerToughness { .. }
                | Change::GrantAbility { .. }
                | Change::AbilitiesOf { .. }
                | Change::AddKeywords { .. }
                | Change::ColorProtection { .. }
                | Change::QualityProtection { .. } => false,
            })
        }
        StaticEffect::Rule { rule, .. } => match rule {
            StaticRule::ActivationProhibition(ActivationProhibition { affects, abilities }) => {
                let own = |atom: &Atom| match atom {
                    Atom::ControlledBy { player } => !player.is_opponents_of_you(),
                    _ => true,
                };
                abilities.covers(true)
                    && match affects {
                        Scope::Source => false,
                        Scope::Matching { filter, .. } => filter.0.iter().all(own),
                    }
            }
            StaticRule::PlayerRestriction(PlayerRestriction {
                player,
                action: PlayerAction::Activate { abilities, .. },
            }) => abilities.covers(true) && !player.is_opponents_of_you(),
            // [`static_interference`] refuses a rule that replaces mana or
            // raises a mana ability's price; no other rule limits mana.
            _ => false,
        },
        _ => false,
    }
}

/// Whether a filter's tests keep their answers while sources only tap and
/// stay: no permanent leaves, no counter moves. `Some(true)` when one reads
/// power or toughness, which a static that reads what is tapped can still
/// change; `None` when an answer may change, or when unsure.
pub(crate) fn taps_keep(filter: &Pred) -> Option<bool> {
    let mut reads_pt = false;
    for atom in &filter.0 {
        match atom {
            Atom::Power { value, .. } | Atom::Toughness { value, .. }
                if value.as_fixed().is_some() =>
            {
                reads_pt = true;
            }
            Atom::ManaValue { value, .. } if value.as_fixed().is_some() => {}
            // CR 506.4, 509.1h: a tap ends neither an attack nor a block.
            Atom::Attacking { .. } | Atom::Blocking | Atom::Unblocked | Atom::Equipped => {}
            // The colors of the spell being cast.
            atom if atom.shares_source_color() => {}
            Atom::AnyOf { alternatives } => {
                for filter in alternatives {
                    reads_pt |= taps_keep(filter)?;
                }
            }
            atom if atom_stable(atom, false) => {}
            _ => return None,
        }
    }
    Some(reads_pt)
}

/// CR 113.6b, 611.3a: whether this card could let its owner make more mana
/// from the graveyard than from the battlefield, by haste or any other change
/// but to size, protection or other keywords.
pub(crate) fn gives_mana_from_graveyard(definition: &Definition) -> bool {
    let raises = |change: &Change| match change {
        Change::AddKeywords { keywords } => keywords.has(KeywordAbility::Haste),
        Change::PowerToughness { .. }
        | Change::SwitchPowerToughness
        | Change::SetPowerToughness { .. }
        | Change::RemoveKeywords { .. }
        | Change::ForbidKeywords { .. }
        | Change::ColorProtection { .. }
        | Change::QualityProtection { .. } => false,
        _ => true,
    };
    definition.static_abilities.iter().any(|ability| {
        ability.functioning_zone == FunctioningZone::Graveyard
            && matches!(&ability.effect, StaticEffect::Continuous(Lasting { changes, .. })
                if changes.iter().any(raises))
    })
}

/// CR 601.2g–h, 611.3a: these tests keep their answers as sources tap.
/// A changing type, control or colour effect is itself screened above.
/// An atom is unstable when a mana activation these callers take, or its
/// cost, can change its answer; when unsure, unstable.
pub(crate) fn tap_stable(filter: &Pred, counters_move: bool) -> bool {
    (filter.0.iter()).all(|atom| atom_stable(atom, counters_move))
}

fn atom_stable(atom: &Atom, counters_move: bool) -> bool {
    match atom {
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::AnyType { .. }
        | Atom::Subtype { .. }
        | Atom::NotSubtype { .. }
        | Atom::Token
        | Atom::NotToken
        | Atom::Basic
        | Atom::NotBasic
        | Atom::Snow
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::FaceUp
        | Atom::FaceDown
        | Atom::ManaCostX {}
        | Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::Color { .. }
        | Atom::NotColor { .. }
        | Atom::IsNot {
            object: Ref::Source,
        }
        | Atom::Is {
            object: Ref::AttachedTo,
        } => true,
        // CR 122.1: a caller that takes an activation failing
        // [`moves_no_counter`] sets `counters_move`; a mana ability's riders
        // place none (`kir::mana_rider`), and a mana-tap trigger does nothing
        // but add mana before the payment ends (CR 603.3, 605.4a).
        Atom::Counters { .. } => !counters_move,
        // CR 903.3: no payment changes which card is a commander. A filtered
        // player set can read life totals that mana abilities change.
        Atom::ControlledBy { player } | Atom::OwnedBy { player } | Atom::CommanderOf { player } => {
            matches!(player, PlayerExpr::Is { .. } | PlayerExpr::EachPlayer)
                || player.is_opponents_of_you()
        }
        Atom::AnyOf { alternatives } => alternatives
            .iter()
            .all(|filter| tap_stable(filter, counters_move)),
        // Taps, pumps or a sacrificed anthem, Equipment or Aura change these.
        Atom::Tapped
        | Atom::Untapped
        | Atom::Power { .. }
        | Atom::Toughness { .. }
        | Atom::Modified
        | Atom::Equipped => false,
        // A sacrifice changes history and the sets these read; the rest
        // are unaudited here.
        Atom::History { .. }
        | Atom::ManaValue { .. }
        | Atom::SharesValue { .. }
        | Atom::SourceChosenColor {}
        | Atom::SourceChosenCreatureType {}
        | Atom::ChosenValue { .. }
        | Atom::ClassLevel { .. }
        | Atom::Designated { .. }
        | Atom::Attacking { .. }
        | Atom::Blocking
        | Atom::Unblocked
        | Atom::Keyword { .. }
        | Atom::NotKeyword { .. }
        | Atom::Is { .. }
        | Atom::IsNot { .. }
        | Atom::AttachedTo { .. } => false,
    }
}

/// CR 500.1, 601.2g-h, 602.2b: a payment never changes whose turn it is or
/// which phase, so conditions on them keep their answer. So does whether, or how many, permanents
/// match a filter that no tap changes while none of them may leave. Any other
/// condition may read what a mana ability or its cost changes.
fn cond_stable(cond: &Cond, counters_move: bool, may_leave: &impl Fn(&Pred) -> bool) -> bool {
    let stable = |cond: &Cond| cond_stable(cond, counters_move, may_leave);
    match cond {
        Cond::Among { player, players } => {
            *player == PlayerExpr::active() && *players == PlayerExpr::static_controller()
        }
        Cond::Not { condition } => stable(condition),
        Cond::All { conditions } => conditions.iter().all(stable),
        Cond::Exists {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
        }
        | Cond::Compare {
            left:
                Amount::Count {
                    set:
                        SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            filter,
                        },
                },
            right: Amount::Fixed { .. },
            ..
        } => tap_stable(filter, counters_move) && !may_leave(filter),
        Cond::Compare { .. }
        | Cond::Exists { .. }
        | Cond::Satisfies { .. }
        | Cond::AnyPlayer { .. }
        | Cond::Designated { .. }
        | Cond::Measured { .. }
        | Cond::Past { .. }
        | Cond::DeclaredAttackers { .. } => false,
        // CR 605.1a: no mana ability changes the phase, or makes it day or night.
        Cond::CurrentPhase { .. } | Cond::DayNight { .. } => true,
    }
}

/// CR 601.2g-h, 611.3a: whether a payment surely leaves what `amount` counts as
/// it is, as [`cond_stable`] judges it.
fn amount_stable(amount: &Amount, counters_move: bool, may_leave: &impl Fn(&Pred) -> bool) -> bool {
    let stable = |amount: &Amount| amount_stable(amount, counters_move, may_leave);
    match amount {
        Amount::Fixed { .. } => true,
        // Costs and riders of mana abilities move permanents, life and damage.
        Amount::History { query } => matches!(
            query.event,
            HistoryEvent::Cast { .. }
                | HistoryEvent::CombatDeclaration { .. }
                | HistoryEvent::Draw {}
                | HistoryEvent::Discard { .. }
                | HistoryEvent::CreateToken {}
        ),
        Amount::Count {
            set: SetExpr::Matching { zone, filter },
        } => {
            tap_stable(filter, counters_move)
                && match zone {
                    ZoneExpr::Battlefield => !may_leave(filter),
                    // What leaves the battlefield may go there.
                    ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. } | ZoneExpr::Hand { .. } => {
                        !may_leave(&Pred(vec![]))
                    }
                    _ => false,
                }
        }
        Amount::Times { of, .. } => stable(of),
        Amount::Sum { terms } => terms.iter().all(stable),
        _ => false,
    }
}

/// CR 122.1, 602.2b: the cost of this activation puts or removes no
/// counter on an object. The funding proof and Auto's first pass take only
/// such mana activations; the mana ceiling and Auto's last pass take others
/// with `counters_move` set, which keeps the `Atom::Counters` arm of
/// [`tap_stable`] sound.
pub(crate) fn moves_no_counter(costs: &ActivationCost) -> bool {
    costs.0.iter().all(|term| match term {
        CostTerm::RemoveSourceCounters { .. }
        | CostTerm::PlaceCounters { .. }
        | CostTerm::RemoveChosenCounters { .. }
        | CostTerm::Loyalty { .. } => false,
        CostTerm::Mana { .. }
        | CostTerm::TapSource
        | CostTerm::Object { .. }
        | CostTerm::PayLife { .. }
        | CostTerm::RemovePlayerCounters { .. } => true,
    })
}

/// CR 615.5, 614.9: a pain land's damage can be prevented with a
/// follow-up that puts counters, or redirected to a permanent where a
/// wither or infect source puts -1/-1 counters on it.
pub(crate) fn damage_moves_counters(effect: &StaticEffect) -> bool {
    match effect {
        StaticEffect::Rule {
            rule: StaticRule::Replacement { replacement },
            ..
        } => {
            matches!(replacement.event, ReplacedEvent::Damage(_))
                && (replacement.then.is_some()
                    || matches!(replacement.change, EventChange::Redirect { .. }))
        }
        _ => false,
    }
}

/// CR 613.1f, 305.7: which text a static's changes may take away.
pub(crate) enum TextLoss {
    /// Every ability.
    All,
    /// A land's printed abilities, by setting its types.
    Printed,
}

pub(crate) fn text_loss(changes: &[Change]) -> Option<TextLoss> {
    let sets_land_types = |change: &Change| {
        matches!(
            change,
            Change::Subtypes {
                op: ChangeOp::Set,
                family: SubtypeFamily::Land,
                ..
            }
        )
    };
    if (changes.iter()).any(|change| matches!(change, Change::RemoveAllAbilities)) {
        Some(TextLoss::All)
    } else {
        (changes.iter().any(sets_land_types)).then_some(TextLoss::Printed)
    }
}

pub(crate) fn on_cast(ability: &TriggeredAbility) -> bool {
    (ability.condition.event()).is_some_and(EventPattern::observes_cast)
}

/// CR 702.85c: the ability a static gives to spells, which triggers as one is
/// cast.
pub(crate) fn given_to_spells(effect: &StaticEffect) -> Option<&TriggeredAbility> {
    match effect {
        StaticEffect::Rule {
            rule:
                StaticRule::SpellAbility(SpellAbilityGrant {
                    gives: SpellRuleGift::Trigger { ability },
                    ..
                }),
            ..
        } => Some(ability),
        _ => None,
    }
}

/// Whether a static of a permanent's own may start or stop changing it.
pub(crate) fn may_change_itself(effect: &StaticEffect) -> bool {
    matches!(effect, StaticEffect::Continuous(Lasting { hold, .. })
        if hold.scope == Scope::Source && hold.condition.is_some())
}

/// CR 601.2h: whether a rule in `value` asks which mana was spent, and not
/// only how much.
pub(crate) fn spent_mana_matters(value: &impl serde::Serialize) -> bool {
    let (colors, marks) = spent_mana_read(value);
    colors || !marks.is_empty()
}

/// CR 111.3, 605.3b, 611.3a: what a permanent's copiable text may change
/// about the mana a payment makes. Read from the text alone, for any board
/// and any use of the permanent. `merged`: the text of several cards.
pub(crate) fn mana_text(definition: &Definition, merged: bool) -> ManaText {
    let statics = || (definition.static_abilities.iter()).map(|ability| &ability.effect);
    let own_casts = definition
        .triggered
        .iter()
        .filter(|ability| on_cast(ability));
    // A reader of the proof skips this text too, which
    // [`static_interference`] may pass.
    if definition.mana_abilities.iter().any(mana_reads_pt)
        || (definition.triggered.iter())
            .any(|ability| triggers_on_mana_tap(ability, |_| Some(())) != Some(false))
        || (own_casts.chain(statics().filter_map(given_to_spells))).any(spent_mana_matters)
        || statics().any(|effect| {
            damage_moves_counters(effect)
                || matches!(effect, StaticEffect::Continuous(Lasting { changes, .. })
                    if text_loss(changes).is_some())
        })
        // CR 106.7: what it adds may follow the power another land reads.
        || merged
            && (definition.mana_abilities.iter())
                .any(|a| a.production.reads_lands())
    {
        return ManaText::Unproved;
    }
    let interferes = |reads_pt| {
        let board = BoardReads {
            reads_pt,
            counters_move: true,
            haste_matters: true,
            ..BoardReads::default()
        };
        let holder = Holder::Source { leaves: true };
        statics().any(|effect| {
            static_interference(effect, holder, board, |_| true, |_| Some(())) != Some(false)
        })
    };
    if interferes(false) {
        ManaText::Unproved
    } else if interferes(true) {
        ManaText::PowerOnly
    } else {
        ManaText::Quiet
    }
}

/// Whether a mana ability's amount, condition or cost filter may read
/// power or toughness; unknown forms read them.
pub(crate) fn mana_reads_pt(ability: &ManaAbility) -> bool {
    offer_reads_pt(ability) || production_reads_pt(&ability.production)
}

/// Whether power or toughness may say if the ability can be activated.
pub(crate) fn offer_reads_pt(ability: &ManaAbility) -> bool {
    ability.condition.as_ref().is_some_and(cond_reads_pt)
        || ability.costs.0.iter().any(|term| match term {
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } => pred_reads_pt(&cost.filter),
            CostTerm::PlaceCounters {
                subject: CounterPlacementSubject::Chosen { filter },
                ..
            }
            | CostTerm::RemoveChosenCounters { filter, .. } => pred_reads_pt(filter),
            _ => false,
        })
}

pub(crate) fn production_reads_pt(production: &ManaProduction) -> bool {
    production.conditions().any(cond_reads_pt)
        || production.outputs().any(|output| {
            amount_reads_pt(&output.amount)
                || matches!(&output.colors, ManaColors::Among { set } | ManaColors::CouldProduce { lands: set, .. }
                    if set_reads_pt(set))
        })
}

fn amount_reads_pt(amount: &Amount) -> bool {
    match amount {
        Amount::Fixed { .. } | Amount::CountersOn { .. } | Amount::Var { .. } => false,
        Amount::Count { set } => set_reads_pt(set),
        Amount::Times { of, .. } => amount_reads_pt(of),
        Amount::Sum { terms } => terms.iter().any(amount_reads_pt),
        Amount::Devotion { .. } | Amount::History { .. } | Amount::LifeOf { .. } => false,
        _ => true,
    }
}

/// Unknown sets read them.
pub(crate) fn set_reads_pt(set: &SetExpr) -> bool {
    match set {
        SetExpr::Matching { filter, .. } => pred_reads_pt(filter),
        _ => true,
    }
}

/// CR 602.5, 605.1a: whether a mana ability's condition may read power or
/// toughness.
fn cond_reads_pt(cond: &Cond) -> bool {
    match cond {
        Cond::Compare { left, right, .. } => amount_reads_pt(left) || amount_reads_pt(right),
        Cond::Exists { set } => set_reads_pt(set),
        Cond::Satisfies { filter, .. } => pred_reads_pt(filter),
        Cond::Measured { measure, .. } => match measure {
            Measure::SharedName { filter } => pred_reads_pt(filter),
            Measure::LifeAboveStarting {}
            | Measure::LandsPlayed {}
            | Measure::SourceEnteredThisTurn {} => false,
        },
        Cond::Not { condition } => cond_reads_pt(condition),
        Cond::All { conditions } => conditions.iter().any(cond_reads_pt),
        Cond::AnyPlayer {
            players, condition, ..
        } => players_read_pt(players) || cond_reads_pt(condition),
        Cond::Among { player, players } => players_read_pt(player) || players_read_pt(players),
        Cond::Designated { players, .. } => players_read_pt(players),
        Cond::Past { .. }
        | Cond::DeclaredAttackers { .. }
        | Cond::CurrentPhase { .. }
        | Cond::DayNight { .. } => false,
    }
}

/// CR 608.2h: only a filtered player set holds a condition.
fn players_read_pt(players: &PlayerExpr) -> bool {
    match players {
        PlayerExpr::Where {
            players, condition, ..
        } => players_read_pt(players) || cond_reads_pt(condition),
        PlayerExpr::OpponentsOf { player } => players_read_pt(player),
        PlayerExpr::Union { members } => members.iter().any(players_read_pt),
        PlayerExpr::Is { .. }
        | PlayerExpr::ControllerOf { .. }
        | PlayerExpr::OwnerOf { .. }
        | PlayerExpr::EachPlayer => false,
    }
}

pub(crate) fn pred_reads_pt(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        Atom::AnyOf { alternatives } => alternatives.iter().any(pred_reads_pt),
        Atom::Power { .. }
        | Atom::Toughness { .. }
        | Atom::ManaValue { .. }
        | Atom::SharesValue { .. }
        | Atom::History { .. }
        | Atom::Attacking { .. } => true,
        _ => false,
    })
}

/// CR 603.3, 605.1b, 605.4a: a mana tap can trigger immediate production.
/// Ordinary tap and dies triggers wait for priority after payment.
pub(crate) fn triggers_on_mana_tap(
    ability: &TriggeredAbility,
    mut charge: impl FnMut(usize) -> Option<()>,
) -> Option<bool> {
    match ability.condition.event() {
        Some(event) => mana_tap(event, &mut charge),
        None => Some(false),
    }
}

fn mana_tap(event: &EventPattern, charge: &mut impl FnMut(usize) -> Option<()>) -> Option<bool> {
    charge(1)?;
    Some(match event {
        EventPattern::BecomesTapped { activator, .. } => activator.is_some(),
        EventPattern::AnyOf { first, second } => {
            mana_tap(first, charge)? || mana_tap(second, charge)?
        }
        EventPattern::Grouped { pattern, .. } => mana_tap(pattern, charge)?,
        EventPattern::CounterThreshold { .. }
        | EventPattern::CountersPlaced { .. }
        | EventPattern::Enters { .. }
        | EventPattern::Dies { .. }
        | EventPattern::BecomesStatus { .. }
        | EventPattern::Attacks { .. }
        | EventPattern::AttackDeclaration { .. }
        | EventPattern::AttacksAlone { .. }
        | EventPattern::AttacksWithGreaterPower { .. }
        | EventPattern::AttacksUnblocked { .. }
        | EventPattern::Copy { .. }
        | EventPattern::Activates { .. }
        | EventPattern::Cast { .. }
        | EventPattern::ManaSpent { .. }
        | EventPattern::BecomesTarget { .. }
        | EventPattern::Draws { .. }
        | EventPattern::GainsLife { .. }
        | EventPattern::LosesLife { .. }
        | EventPattern::Expends { .. }
        | EventPattern::AttachmentChanges { .. }
        | EventPattern::Sacrifices { .. }
        | EventPattern::Discards { .. }
        | EventPattern::Mills { .. }
        | EventPattern::CoinFlip { .. }
        | EventPattern::LinkedStaticApplied { .. }
        | EventPattern::KeywordAction { .. }
        | EventPattern::LandPlayed { .. }
        | EventPattern::Moves { .. }
        | EventPattern::LeavesBattlefield { .. }
        | EventPattern::Blocks { .. }
        | EventPattern::BecomesBlocked { .. }
        | EventPattern::BlockingPair { .. }
        | EventPattern::IsDealtDamage { .. }
        | EventPattern::DamagePrevented { .. }
        | EventPattern::Spared { .. }
        | EventPattern::StepBegins { .. }
        | EventPattern::DayNightChanged { .. }
        | EventPattern::DealsDamage { .. } => false,
    })
}
