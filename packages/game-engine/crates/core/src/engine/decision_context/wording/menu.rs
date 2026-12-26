//! CR 602.1a: what an activated ability does, in a menu's few words. These
//! are menu labels only; an optional question keeps its own words.

use super::{PROMPT_LIMIT, choices, colour, counter_name, nouns, offers, title};
use crate::engine::{CreatureRestriction, Quantity, TargetSpec};
use mtg_contracts::kir::{
    Amount, Atom, CardPick, Change, ChoiceDomain, ClearedStatus, Cmp, CombatAct, CombatObstacle,
    CombatOther, CombatRule, CombatSays, Cond, CostChange, CounterKind, CounterPick, DayNight,
    Deed, Domain, EventChange, Fixed, InspectSource, InspectVisibility, KeywordAction, Lasting,
    LibraryPartitionDestination, ManaChange, MarkChange, MarkHolder, MarkName, Node, PlayAction,
    PlayerCounterKind, PlayerExpr, PlayerResult, Ref, ReplacedEvent, Rule, SearchZone, SetExpr,
    SpellRuleGift, Subject, SubtypeFamily, SubtypesValue, TokenPart, TokenSpec, TurnPart,
    ValueDomain, Verb, Whom, ZoneExpr,
};
use mtg_view::{keyword_name, keyword_text};

/// CR 606.4: a loyalty cost as printed: "+1", "0", "-3".
pub(super) fn loyalty(change: &Quantity) -> String {
    if *change > Quantity::zero() {
        format!("+{change}")
    } else {
        change.to_string()
    }
}

pub(super) fn and_list(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// CR 107.3, 613.4c: "+2/+0", "-X/-X" for an announced X, or "+X/+X" for
/// one other number on both sides whose sign is known.
fn size_change(power: &Amount, toughness: &Amount) -> Option<String> {
    let announced = |amount: &Amount| {
        matches!(
            amount,
            Amount::Var {
                of: Ref::AnnouncedX
            }
        )
    };
    let side = |amount: &Amount| match amount {
        x if announced(x) => Some("+X".to_owned()),
        Amount::Times { factor, of } if *factor == Quantity::from(-1) && announced(of) => {
            Some("-X".to_owned())
        }
        _ => Some(format!("{:+}", amount.as_fixed()?)),
    };
    if let (Some(power), Some(toughness)) = (side(power), side(toughness)) {
        return Some(format!("{power}/{toughness}"));
    }
    let (sign, number) = match power {
        Amount::Times { factor, of } if factor.is_negative() => ("-X", &**of),
        Amount::Times { of, .. } => ("+X", &**of),
        _ => ("+X", power),
    };
    let either_sign = matches!(
        number,
        Amount::StatOf { .. }
            | Amount::Sum { .. }
            | Amount::Difference { .. }
            | Amount::Fraction { .. }
            | Amount::Times { .. }
    );
    (power == toughness && !either_sign).then(|| format!("{sign}/{sign}"))
}

/// CR 613.1f: what a grant gives, every keyword named; a chosen colour or
/// a quality reads "protection".
fn given(change: &Change) -> Option<Vec<String>> {
    Some(match change {
        Change::PowerToughness { power, toughness } => vec![size_change(power, toughness)?],
        Change::AddKeywords { keywords } => keywords.iter().map(keyword_text).collect(),
        Change::KeywordsAmong { keyword, .. } => vec![keyword_name(*keyword)],
        Change::Protection {
            from: mtg_contracts::kir::ProtectionFrom::Qualities(_),
            ..
        } if change.grants_keywords() => change
            .possible_keywords()
            .into_iter()
            .map(keyword_name)
            .collect(),
        Change::Protection { .. } => {
            vec!["protection".into()]
        }
        _ => return None,
    })
}

fn continuous(changes: &[Change]) -> Option<String> {
    let mut gives = Vec::new();
    for change in changes {
        gives.extend(given(change)?);
    }
    (!gives.is_empty()).then(|| format!("Give {}", and_list(&gives)))
}

/// CR 613.1d-e, 613.4b: the size `changes` sets the one target, or the source
/// itself, to, and the creature types it then has: "Become a 3/3 Elk". Only new
/// types and colors may come before the size.
fn set_size(
    what: &SetExpr,
    changes: &[Change],
    targets: &[TargetSpec],
    fits: impl Fn(&String) -> bool,
) -> Option<String> {
    let mut becomes = String::new();
    for change in changes {
        match change {
            Change::SetPowerToughness {
                power: Some(power),
                toughness: Some(toughness),
            } => {
                let size = format!("{}/{}", power.as_fixed()?, toughness.as_fixed()?);
                becomes.insert_str(0, &size);
                break;
            }
            Change::Subtypes {
                family: SubtypeFamily::Creature,
                subtypes: SubtypesValue::Listed { subtypes },
                ..
            } => subtypes.iter().for_each(|name| {
                becomes.push(' ');
                becomes.push_str(name);
            }),
            Change::SetCardTypes { .. } | Change::Colors { .. } => {}
            _ => return None,
        }
    }
    if !becomes.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    if becomes.contains(' ') {
        becomes = format!("{} {becomes}", nouns::article(&becomes));
    }
    match what {
        SetExpr::One {
            object: Ref::Source,
        } => Some(format!("Become {becomes}")).filter(fits),
        SetExpr::One {
            object: Ref::Target { slot, .. },
        } => {
            let named = nouns::target_noun(targets.get(*slot as usize)?)
                .map(|noun| title(&format!("{} becomes {becomes}", noun.target())));
            let short = format!("Make it {becomes}");
            named.into_iter().chain([short]).find(fits)
        }
        _ => None,
    }
}

/// The first change alone, for a mix with no single "Give" reading.
fn first_change(changes: &[Change]) -> Option<String> {
    let change = changes.first()?;
    Some(
        match change {
            Change::PowerToughness { .. } => "Change power and toughness",
            Change::SetPowerToughness { .. } => "Set power and toughness",
            Change::MultiplyPowerToughness { .. } => "Multiply power and toughness",
            Change::SwitchPowerToughness => "Switch power and toughness",
            Change::Controller { .. } => "Change control",
            _ if change.grants_unquoted() || change.grants_ability() => "Grant ability",
            Change::RemoveAllAbilities
            | Change::RemoveKeywords { .. }
            | Change::ForbidKeywords { .. } => "Remove abilities",
            Change::Copy { .. } => "Copy",
            Change::Colors { .. } => "Change color",
            _ => "Change types",
        }
        .into(),
    )
}

/// CR 109.5, 115.1: keep the imperative for “you”. A reference whose
/// participant or restriction we cannot name has no short subject.
fn player_action(
    player: &PlayerExpr,
    targets: &[TargetSpec],
    imperative: &str,
    verb: &str,
) -> Option<String> {
    let subject = match player {
        p if p.is_you() => return Some(imperative.into()),
        PlayerExpr::EachPlayer => "Each player",
        p if p.is_opponents_of_you() => "Each opponent",
        PlayerExpr::Is {
            who: Ref::ActivePlayer,
        } => "Active player",
        PlayerExpr::Is {
            who: Ref::AttachedPlayer,
        } => "Enchanted player",
        PlayerExpr::Targets { .. } => "Each target player",
        PlayerExpr::Is {
            who: Ref::Target { slot, .. },
        } => {
            let target = targets.get(*slot as usize)?;
            if !target.number.is_one() || !target.is_player() {
                return None;
            }
            let noun = nouns::target_noun(target)?;
            return Some(title(&format!("{} {verb}", noun.target())));
        }
        _ => return None,
    };
    Some(format!("{subject} {verb}"))
}

/// CR 608.2c-d: "Put a land card from your hand into play": the cards you
/// choose from your own hand or graveyard, then without "card" after a type.
pub(super) fn chosen_cards(pick: &CardPick<'_>, to: &str) -> Option<[Option<String>; 2]> {
    let to = to.strip_prefix("Put ")?;
    let from = if pick.hidden() { "hand" } else { "graveyard" };
    let max = pick.maximum.as_fixed()?.to_u32()?;
    if !pick.player.is_you() || !pick.of.is_you() {
        return None;
    }
    let min = if max > 1 {
        pick.minimum.as_fixed()?.to_u32()?
    } else {
        max
    };
    let words = |base| {
        let noun = nouns::object_noun(pick.filter, base)?;
        Some(format!(
            "Put {} from your {from} {to}",
            noun.between(min, max)
        ))
    };
    let typed =
        (pick.filter.0.iter()).any(|atom| matches!(atom, Atom::Type { .. } | Atom::AnyType { .. }));
    Some([words("card"), typed.then(|| words("permanent")).flatten()])
}

/// The menu words for a step that is one action: an instruction, or a pick of
/// cards that then move.
pub(super) fn action_words(step: &Node, targets: &[TargetSpec], limit: usize) -> Option<String> {
    if let Some(verb) = step.verb() {
        return verb_words(verb, targets, limit);
    }
    if let Some(zones) = step.searched_zones() {
        return Some(search_words(zones));
    }
    let pick = step.card_pick()?;
    let to = choices::destination(pick.to?);
    let words = chosen_cards(&pick, to).into_iter().flatten().flatten();
    Some(
        words
            .into_iter()
            .find(|words| words.chars().count() <= limit)
            .unwrap_or_else(|| to.into()),
    )
}

/// CR 701.23a: a search names every zone it looks through, as two that differ
/// only there may be offered side by side.
fn search_words(zones: &[SearchZone]) -> String {
    let names = [
        (SearchZone::Graveyard, "graveyard"),
        (SearchZone::Hand, "hand"),
        (SearchZone::Library, "library"),
    ];
    let named: Vec<_> = (names.iter())
        .filter(|(zone, _)| zones.contains(zone))
        .map(|(_, name)| *name)
        .collect();
    match named.split_last() {
        Some((last, [])) => format!("Search {last}"),
        Some((last, first)) => format!("Search {} and {last}", first.join(", ")),
        None => "Search".into(),
    }
}

/// The menu words for one instruction, or `None` when no short words are
/// true of it (the menu then reads "Use effect").
pub(super) fn verb_words(verb: &Verb, targets: &[TargetSpec], limit: usize) -> Option<String> {
    // A move says where to after what it moves.
    let (moves, tail) = match verb {
        Verb::Move { to, .. } => {
            let to = choices::destination(to);
            to.split_at(to.find(' ').unwrap_or(to.len()))
        }
        _ => ("", ""),
    };
    // Use only this verb's operand, and leave room for the activation cost.
    let fits = |words: &String| words.chars().count() + tail.chars().count() <= limit;
    let target = |action: &str, slot: u32| {
        let spec = targets.get(slot as usize)?;
        [nouns::target_noun, nouns::target_short, nouns::target_type]
            .into_iter()
            .filter_map(|noun| Some(format!("{action} {}", noun(spec)?.target())))
            .find(fits)
    };
    let named = |action: &str, what: &SetExpr| match what {
        SetExpr::One {
            object: Ref::Target { slot, .. },
        } => target(action, *slot),
        SetExpr::Targets { slots } if slots.len() == 1 => target(action, slots[0]),
        SetExpr::Matching { zone, filter } => {
            let base = match zone {
                ZoneExpr::Battlefield => "permanent",
                ZoneExpr::Stack | ZoneExpr::Anywhere => return None,
                _ => "card",
            };
            let words = |noun: nouns::Noun| format!("{action} {}", noun.plural());
            nouns::object_noun(filter, base)
                .map(words)
                .filter(fits)
                .or_else(|| {
                    let kind = choices::noun(filter, base, false);
                    Some(words(nouns::Noun::plain(&kind))).filter(fits)
                })
        }
        _ => None,
    };
    let objects =
        |action: &str, what: &SetExpr| named(action, what).unwrap_or_else(|| action.to_owned());
    let one = |amount: &Amount| amount.as_fixed() == Some(&Quantity::from(1));
    Some(match verb {
        Verb::CopyStackObject { .. } | Verb::CopyCard { .. } => "Copy".into(),
        Verb::RetargetStackObject { .. } => "Change targets".into(),
        Verb::ReturnFromLinkedExile => "Return from exile".into(),
        Verb::Draw { player, amount } => {
            let words = if one(amount) {
                "Draw a card"
            } else {
                "Draw cards"
            };
            player_action(player, targets, words, "draws")?
        }
        Verb::GainLife { player, .. } => player_action(player, targets, "Gain life", "gains life")?,
        // A fixed amount is always said, even past `limit`.
        Verb::LoseLife { player, amount } => {
            let loses = match amount.as_fixed() {
                Some(n) => format!("loses {n} life"),
                None => "loses life".into(),
            };
            player_action(player, targets, "Lose life", &loses)
                .unwrap_or_else(|| "Make a player lose life".into())
        }
        Verb::SetLife { .. } => "Set a life total".into(),
        Verb::ExchangeLife { .. } => "Exchange life total".into(),
        Verb::ExchangeControl { .. } => "Exchange control".into(),
        Verb::GameResult {
            player,
            result: PlayerResult::Wins,
        } if player.is_you() => "Win the game".into(),
        Verb::GameResult {
            player,
            result: PlayerResult::Loses,
        } if !player.is_you() => "Make a player lose".into(),
        Verb::CreateEmblem { .. } => "Create emblem".into(),
        Verb::AddPhases { .. } => "Add phases".into(),
        Verb::EndTurn {} => "End the turn".into(),
        Verb::Venture { into, .. } => format!(
            "Venture into {}",
            into.map_or("the dungeon", |name| name.title())
        ),
        Verb::SetDayNight { to } => match to {
            DayNight::Day => "Make it day".into(),
            DayNight::Night => "Make it night".into(),
        },
        Verb::AddTurns { player, count } => match (player.is_you(), count) {
            (true, 1) => "Take an extra turn".into(),
            (true, _) => "Take extra turns".into(),
            (false, 1) => "Give an extra turn".into(),
            (false, _) => "Give extra turns".into(),
        },
        Verb::LoseMana { player } if player.is_you() => "Lose all unspent mana".into(),
        Verb::LoseMana { .. } => "Make them lose all unspent mana".into(),
        Verb::Skip { player, what, .. } => {
            let part = match what {
                TurnPart::Turn | TurnPart::ExtraTurn => "turn",
                TurnPart::Combat => "combat phase",
                TurnPart::Untap => "untap step",
                TurnPart::Upkeep => "upkeep step",
                TurnPart::Draw => "draw step",
            };
            if player.is_you() {
                format!("Skip your {part}")
            } else {
                format!("Make a player skip a {part}")
            }
        }
        Verb::Fight { .. } => "Fight".into(),
        Verb::Damage { .. } => "Deal damage".into(),
        Verb::Destroy { what, .. } => objects("Destroy", what),
        Verb::Move { what, .. } => {
            let this = match what {
                SetExpr::One {
                    object: Ref::Source,
                } => Some(format!("{moves} this")).filter(fits),
                // One card of several goes elsewhere, so no noun fits between.
                _ if tail.contains(" one ") => None,
                _ => named(moves, what),
            };
            format!("{}{tail}", this.unwrap_or_else(|| moves.into()))
        }
        Verb::Tap { what } => objects("Tap", what),
        Verb::Untap { what } => objects("Untap", what),
        Verb::PhaseOut { what } => objects("Phase out", what),
        Verb::ClearStatus { what, status } => match status {
            ClearedStatus::Attachment => objects("Unattach", what),
            ClearedStatus::Damage => objects("Remove damage from", what),
            ClearedStatus::Combat => format!("{} from combat", objects("Remove", what)),
        },
        Verb::GiveCounters { counter, .. } => match counter {
            PlayerCounterKind::Energy => "Give energy".into(),
            _ => format!("Give {} counters", counter.name()),
        },
        Verb::RemovePlayerCounters { counter, .. } => {
            format!("Remove {} counters", counter.name())
        }
        Verb::PutCounters { parts } => match parts.as_slice() {
            [part] => match (part.counter.named(), one(&part.amount)) {
                (Some(kind), true) => format!("Put a {} counter", counter_name(kind)),
                (Some(kind), false) => format!("Put {} counters", counter_name(kind)),
                (None, true) => "Put a counter".into(),
                (None, false) => "Put counters".into(),
            },
            _ => "Put counters".into(),
        },
        Verb::AddExistingCounters { .. } => "Add counters".into(),
        Verb::TransferCounters { amount, .. } if one(amount) => "Move a counter".into(),
        Verb::TransferCounters { .. } => "Move counters".into(),
        Verb::RemoveCounters { .. } => "Remove counters".into(),
        Verb::CreateTokens { parts, .. } if matches!(parts.as_slice(), [part] if one(&part.count)) => {
            "Create token".into()
        }
        Verb::CreateTokens { .. } => "Create tokens".into(),
        Verb::Mill { player, .. } => player_action(player, targets, "Mill", "mills")?,
        Verb::ExileLibraryTop { .. } => "Exile from library".into(),
        Verb::LetLook { .. } => "Look at the exiled cards".into(),
        Verb::Permit { permit, .. } | Verb::Play { permit } => match permit.action {
            PlayAction::Play => "Play",
            PlayAction::Cast => "Cast",
        }
        .into(),
        Verb::Discard { player, .. } => player_action(player, targets, "Discard", "discards")?,
        Verb::Sacrifice { player, .. } => player_action(player, targets, "Sacrifice", "sacrifices")
            .unwrap_or_else(|| "Make a player sacrifice".into()),
        Verb::AddMana { .. } => "Add mana".into(),
        Verb::Counter { what, .. } => match what {
            Ref::Target { slot, .. } => target("Counter", *slot),
            _ => None,
        }
        .unwrap_or_else(|| "Counter".into()),
        Verb::Attach { what, to } => match (what, to) {
            (
                SetExpr::One {
                    object: Ref::Target { slot, .. },
                },
                _,
            ) => target("Attach", *slot),
            (_, Ref::Target { slot, .. }) => target("Attach to", *slot),
            _ => None,
        }
        .unwrap_or_else(|| "Attach".into()),
        Verb::Continuous(Lasting {
            hold: Fixed { what, .. },
            changes,
        }) => {
            // CR 707.2: the source itself takes the copied values.
            if let (
                SetExpr::One {
                    object: Ref::Source,
                },
                Some(Change::Copy { of, .. }),
            ) = (what, changes.first())
            {
                let copied = match of {
                    Ref::Target { slot, .. } => target("Become a copy of", *slot),
                    _ => None,
                };
                return Some(copied.unwrap_or_else(|| "Become a copy".into()));
            }
            return set_size(what, changes, targets, fits).or_else(|| {
                let gives = continuous(changes).or_else(|| first_change(changes))?;
                let to = format!("{gives} to");
                let named = match what {
                    _ if !(gives.starts_with("Give ") || gives.starts_with("Grant ")) => None,
                    // A set loses its owner with its other words: say all or none.
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    } => nouns::object_noun(filter, "permanent")
                        .map(|noun| format!("{to} {}", noun.plural()))
                        .filter(fits),
                    SetExpr::Matching { .. } => None,
                    _ => named(&to, what),
                };
                Some(named.unwrap_or(gives))
            });
        }
        Verb::InstallRule {
            rule: Rule::Combat { rules, .. },
            ..
        } => match CombatRule::restrictions(rules).next() {
            Some(CreatureRestriction::CantAttack) => "Can't attack",
            Some(CreatureRestriction::CantBlock) => "Can't block",
            Some(CreatureRestriction::CantAttackOrBlock) => "Can't attack or block",
            Some(CreatureRestriction::CantBeBlocked) => "Can't be blocked",
            None => match rules.first()? {
                CombatRule::Declare {
                    act: CombatAct::Attack,
                    other: CombatOther::Any,
                    says: CombatSays::Must { .. },
                } => "Must attack",
                CombatRule::Declare {
                    act: CombatAct::Block,
                    other: CombatOther::Any,
                    says: CombatSays::Must { .. },
                } => "Must block",
                CombatRule::Declare {
                    act: CombatAct::BeBlocked,
                    other: CombatOther::Any,
                    says: CombatSays::Must { .. },
                } => "Must be blocked",
                CombatRule::Declare {
                    act: CombatAct::Attack,
                    other:
                        CombatOther::Defender {
                            player:
                                Some(PlayerExpr::Is {
                                    who: Ref::Controller { .. },
                                }),
                            ..
                        },
                    says,
                } => match says {
                    CombatSays::Cant => "Can't attack you",
                    CombatSays::Must { .. } => "Must attack you",
                    _ => return None,
                },
                CombatRule::Declare {
                    act: CombatAct::Attack,
                    other: CombatOther::Any,
                    says:
                        CombatSays::Despite {
                            obstacle: CombatObstacle::Defender,
                        },
                } => "Attack despite defender",
                CombatRule::Declare {
                    act: CombatAct::Block,
                    other: CombatOther::Any,
                    says: CombatSays::More { .. },
                } => "Block more creatures",
                CombatRule::Declare {
                    act: CombatAct::Block,
                    other:
                        CombatOther::Creature {
                            object: Ref::Source,
                        },
                    says,
                } => match says {
                    CombatSays::Cant => "Can't block this",
                    CombatSays::Must { .. } => "Must block this",
                    _ => return None,
                },
                CombatRule::Declare {
                    act: CombatAct::BeBlocked,
                    other: CombatOther::Creatures { .. },
                    says: CombatSays::Cant,
                } => "Can't be blocked by some creatures",
                _ => return None,
            },
        }
        .into(),
        Verb::InstallReplacement { replacement, .. } => match replacement.change {
            EventChange::Prevent { .. } => "Prevent damage",
            EventChange::Redirect { .. } => "Redirect damage",
            EventChange::Nothing
                if matches!(
                    replacement.event,
                    ReplacedEvent::Destroy {
                        regeneration: true,
                        ..
                    }
                ) =>
            {
                "Regenerate"
            }
            _ => return None,
        }
        .into(),
        Verb::ChangeFace { what, to } => match to {
            mtg_contracts::kir::FaceTurn::Other => objects("Transform", what),
            mtg_contracts::kir::FaceTurn::Up => objects("Turn face up", what),
            mtg_contracts::kir::FaceTurn::Down(_) => objects("Turn face down", what),
        },
        Verb::Mark {
            name: MarkName::Level,
            change: MarkChange::Set(level),
            ..
        } => format!("Level {level}"),
        Verb::Shuffle { .. } => "Shuffle".into(),
        Verb::PartitionLibraryTop {
            player,
            amount,
            destination,
        } if player.is_you() => {
            let action = match destination {
                LibraryPartitionDestination::Bottom => "Scry",
                LibraryPartitionDestination::Graveyard => "Surveil",
            };
            match amount.as_fixed() {
                Some(n) => format!("{action} {n}"),
                None => action.into(),
            }
        }
        Verb::Mark {
            on: MarkHolder::Player(player),
            name: MarkName::Initiative,
            ..
        } if player.is_you() => "Take the initiative".into(),
        Verb::Mark {
            on: MarkHolder::Player(player),
            name: MarkName::Monarch,
            ..
        } if player.is_you() => "Become the monarch".into(),
        Verb::Mark {
            on: MarkHolder::Objects(on),
            name,
            ..
        } => match (name, on) {
            (MarkName::Goaded, _) => objects("Goad", on),
            (
                MarkName::Prepared,
                SetExpr::One {
                    object: Ref::Source,
                },
            ) => "Become prepared".into(),
            (MarkName::Prepared, _) => objects("Prepare", on),
            _ => return None,
        },
        Verb::InstallRule { rule, .. } => match rule {
            Rule::AdditionalLandPlays { .. } => "Play extra lands".into(),
            Rule::Cant {
                who:
                    Whom::Things {
                        things: Subject::Held { what: affects },
                    },
                deed: Deed::UntapInStep { next: true, .. },
            } => named("Skip the next untap of", affects)
                .unwrap_or_else(|| "Skip the next untap".into()),
            Rule::SpellAbility(rule) if rule.caster.is_you() => match &rule.gives {
                SpellRuleGift::AsThoughFlash { .. } => "Cast as though with flash",
                SpellRuleGift::CantBeCountered => "Next spell can't be countered",
                SpellRuleGift::Cost(CostChange {
                    by: ManaChange::Reduce { .. },
                    ..
                }) => "Reduce spell costs",
                _ => return None,
            }
            .into(),
            _ => return None,
        },
        // No short words are true of these yet.
        Verb::Mark { .. }
        | Verb::MarkExiled { .. }
        | Verb::GameResult { .. }
        | Verb::PartitionLibraryTop { .. } => return None,
    })
}

/// CR 118.12a: "[A] unless [a player pays]", when `first` is that payment.
pub(super) fn unless_words(
    first: &Node,
    next: &Node,
    targets: &[TargetSpec],
    limit: usize,
) -> Option<String> {
    let (pay, false, body) = first.bought(next)? else {
        return None;
    };
    let unless = if pay.who.is_you() {
        " unless you pay"
    } else {
        " unless they pay"
    };
    let step = offers::first_step(body);
    let limit = limit.saturating_sub(unless.len());
    let words = action_words(step, targets, limit)
        .or_else(|| (step.verb().is_none()).then(|| compound_words(step, targets, limit))?)?;
    Some(words + unless)
}

/// The menu words for a first step that is no single instruction: what it
/// shows, chooses or decides first, else what it leads to. A condition or an
/// offer to pay has no short words that are true whichever way it goes.
pub(super) fn compound_words(node: &Node, targets: &[TargetSpec], limit: usize) -> Option<String> {
    let inner = |node: &Node, limit| {
        let step = offers::first_step(node);
        action_words(step, targets, limit).or_else(|| match step.verb() {
            Some(_) => None,
            None => compound_words(step, targets, limit),
        })
    };
    Some(match node {
        // CR 732.1: whichever it is, it becomes the other.
        Node::If {
            then,
            otherwise: Some(otherwise),
            ..
        } if [then, otherwise]
            .iter()
            .all(|node| matches!(node.verb(), Some(Verb::SetDayNight { .. }))) =>
        {
            "Change day or night".into()
        }
        // CR 701.46a: adapt, "if this permanent has no +1/+1 counters".
        Node::If {
            condition:
                Cond::Compare {
                    left:
                        Amount::CountersOn {
                            on:
                                SetExpr::One {
                                    object: Ref::Source,
                                },
                            counter: CounterPick::Named(CounterKind::PlusOnePlusOne),
                        },
                    cmp: Cmp::AtMost,
                    right,
                },
            then,
            otherwise: None,
        } if right.as_fixed() == Some(&Quantity::from(0i64))
            && let Some(Verb::PutCounters { parts }) = then.verb()
            && let [part] = parts.as_slice()
            && part.counter.named() == Some(&CounterKind::PlusOnePlusOne) =>
        {
            format!("Adapt {}", part.amount.as_fixed()?)
        }
        // CR 707.2: one token copy of each of them.
        Node::ForEach {
            var,
            over:
                Domain::Objects {
                    set:
                        SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            filter,
                        },
                },
            body,
        } if matches!(body.verb(), Some(Verb::CreateTokens { parts, .. })
            if matches!(parts.as_slice(), [part] if part.count.as_fixed() == Some(&Quantity::from(1i64))
                && matches!(&part.token, TokenSpec::Copy { original: Ref::BoundVar { id }, .. } if id == var))) =>
        {
            let noun = nouns::object_noun(filter, "permanent")?.label();
            format!("Copy each {}", offers::uncapitalized(&noun))
        }
        Node::Choose { domain, body, .. } => match domain {
            ChoiceDomain::Value { kind } => match kind {
                ValueDomain::Coin { .. } => "Flip a coin".into(),
                ValueDomain::Die { .. } => "Roll a die".into(),
                ValueDomain::CreatureType { .. } => "Choose a creature type".into(),
                ValueDomain::LandType { .. } => "Choose a land type".into(),
                ValueDomain::Number { .. } => "Choose a number".into(),
                ValueDomain::Parity => "Choose odd or even".into(),
                ValueDomain::CardName { .. } => "Name a card".into(),
                _ => inner(body, limit)?,
            },
            ChoiceDomain::Instructions { options, .. } if options.len() == 2 => {
                let [one, other] = [0, 1].map(|index| option_words(options, targets, index));
                format!("{} or {}", one?, offers::uncapitalized(&other?))
            }
            ChoiceDomain::Objects { .. } => inner(body, limit)?,
            _ => return None,
        },
        Node::Inspect {
            viewer,
            source,
            visibility,
            ..
        } => {
            let action = match visibility {
                InspectVisibility::Public => "Reveal",
                InspectVisibility::Private if viewer.is_you() => "Look at",
                _ => return None,
            };
            match source {
                InspectSource::Hand { .. } => format!("{action} a hand"),
                InspectSource::LibraryTop {
                    count, until: None, ..
                } => match count {
                    Amount::Var {
                        of: Ref::AnnouncedX,
                    } => format!("{action} the top X cards"),
                    _ => match count.as_fixed().and_then(Quantity::to_u32) {
                        Some(1) => format!("{action} the top card"),
                        Some(n) => format!("{action} the top {n} cards"),
                        None => format!("{action} top cards"),
                    },
                },
                InspectSource::LibraryTop { .. } => format!("{action} cards from library"),
                InspectSource::Outside { .. }
                | InspectSource::Objects { .. }
                | InspectSource::Search { .. } => return None,
            }
        }
        Node::Perform { action, body, .. } => match action {
            KeywordAction::Connive => "Connive".into(),
            KeywordAction::Explore => "Explore".into(),
            KeywordAction::Venture => "Venture into the dungeon".into(),
            KeywordAction::CompleteDungeon => "Complete a dungeon".into(),
            KeywordAction::Tempt => "The Ring tempts you".into(),
            KeywordAction::ManifestDread => "Manifest dread".into(),
            KeywordAction::Surveil
            | KeywordAction::Exert
            | KeywordAction::Exploit
            | KeywordAction::Behold
            | KeywordAction::Scry
            | KeywordAction::Shuffle
            | KeywordAction::Search
            | KeywordAction::Proliferate
            | KeywordAction::CommitCrime
            | KeywordAction::WinClash => inner(body, limit)?,
        },
        Node::Optional { chooser, node, .. } if chooser.is_you() => inner(node, limit)?,
        Node::BindObjects { body, .. } | Node::ForEach { body, .. } => inner(body, limit)?,
        _ => return None,
    })
}

/// CR 111.1, 111.4: "a 1/1 white Soldier token", "2 Treasure tokens".
fn token_words(part: &TokenPart, tapped: bool) -> Option<String> {
    let TokenSpec::Recipe(token) = &part.token else {
        return None;
    };
    let name = token.token_name();
    let size = (token.power.as_ref().zip(token.toughness.as_ref()))
        .and_then(|(p, t)| Some(format!("{}/{}", p.as_fixed()?, t.as_fixed()?)));
    let colours: Vec<_> = (token.colors.iter())
        .map(|color| colour(color).to_lowercase())
        .collect();
    let words = [
        tapped.then(|| "tapped".into()),
        size,
        (!colours.is_empty()).then(|| and_list(&colours)),
        Some(name.strip_suffix("Token").unwrap_or(&name).trim().into()),
        // CR 111.10j: "a Royal Role token".
        (token.subtypes.iter().any(|s| s == "Role")).then(|| "Role".into()),
        Some("token".into()),
    ];
    let noun = (words.into_iter().flatten())
        .filter(|word: &String| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let count = part.count.as_fixed()?.to_u32()?;
    Some(nouns::Noun::plain(&noun).counted(Some(count), false))
}

/// What an instruction makes, gives or takes, with its number; `None` when
/// the number or a part of it has no words.
pub(super) fn counted_words(verb: &Verb, targets: &[TargetSpec]) -> Option<String> {
    let number = |amount: &Amount| amount.as_fixed()?.to_u32();
    let counted = |noun: &str, n: u32| nouns::Noun::plain(noun).counted(Some(n), false);
    let counters = |kind: &str, n: u32| counted(&format!("{kind} counter"), n);
    let does = |player: &PlayerExpr, you: &str, other: &str, what: String| {
        let [you, other] = [you, other].map(|verb| format!("{verb} {what}"));
        player_action(player, targets, &you, &other)
    };
    match verb {
        Verb::CreateTokens {
            controller,
            parts,
            tapped,
            ..
        } => {
            let tokens = parts.iter().map(|part| token_words(part, *tapped));
            let tokens = and_list(&tokens.collect::<Option<Vec<_>>>()?);
            does(controller, "Create", "creates", tokens)
        }
        Verb::PutCounters { parts } => {
            let kinds = parts.iter().map(|part| {
                Some(counters(
                    &counter_name(part.counter.named()?),
                    number(&part.amount)?,
                ))
            });
            let kinds = kinds.collect::<Option<Vec<_>>>()?;
            Some(format!("Put {}", and_list(&kinds)))
        }
        Verb::RemoveCounters {
            counter: CounterPick::Named(kind),
            amount,
            ..
        } => {
            let kind = counter_name(kind);
            Some(match amount {
                Some(n) => format!("Remove {}", counters(&kind, number(n)?)),
                None => format!("Remove all {kind} counters"),
            })
        }
        Verb::GiveCounters {
            player,
            counter,
            amount,
        } => {
            let what = counters(counter.name(), number(amount)?);
            does(player, "Get", "gets", what)
        }
        Verb::Draw { player, amount } => {
            does(player, "Draw", "draws", counted("card", number(amount)?))
        }
        Verb::Mill { player, amount } => {
            does(player, "Mill", "mills", counted("card", number(amount)?))
        }
        Verb::Discard {
            player,
            amount: Some(amount),
            up_to: false,
            random: false,
            what: None,
        } => {
            let cards = counted("card", number(amount)?);
            does(player, "Discard", "discards", cards)
        }
        Verb::GainLife { player, amount } => {
            let life = format!("{} life", amount.as_fixed()?);
            does(player, "Gain", "gains", life)
        }
        Verb::LoseLife { player, amount } => {
            let life = format!("{} life", amount.as_fixed()?);
            does(player, "Lose", "loses", life)
        }
        Verb::Damage { hits, .. } => match hits.as_slice() {
            [hit] => Some(format!("Deal {} damage", hit.amount.as_fixed()?)),
            _ => None,
        },
        Verb::AddMana {
            player, production, ..
        } => {
            let mana = production
                .symbols()?
                .iter()
                .map(|color| format!("{{{color:?}}}"));
            does(player, "Add", "adds", mana.collect())
        }
        _ => None,
    }
}

/// CR 608.2d: one option of a choice between instructions, `None` when it
/// has no words. What an option acts on is named only when two would
/// otherwise read the same.
pub(in crate::engine) fn option_words(
    options: &[Node],
    targets: &[TargetSpec],
    index: usize,
) -> Option<String> {
    let words = |option: &Node, limit| {
        (option.verb().and_then(|verb| counted_words(verb, targets)))
            .or_else(|| action_words(option, targets, limit))
            .or_else(|| offers::action_words(option).map(|words| words.1.into()))
    };
    let short = words(options.get(index)?, 0)?;
    let same = |option| words(option, 0).as_ref() == Some(&short);
    if options.iter().filter(|option| same(option)).count() > 1 {
        return words(&options[index], PROMPT_LIMIT);
    }
    Some(short)
}
