//! Replacement, prevention, condition, player-action, and delayed-trigger wording.
use crate::engine::{PlayerId, RulesTxn, replacement};
use mtg_contracts::kir::{
    ActivationBan, Amount, Atom, Cmp, Cond, CounterPick, Deed, Destination, EventChange,
    EventObjectRole, EventPattern, HistoryZone, LibraryPlace, NamedTurn, Node, PlayedFrom,
    PlayerExpr, Ref, ReplacedEvent, ReplacementUses, SetExpr, Targeter, TargeterKind, TokenChange,
    Verb, Waits, ZoneExpr,
};
use mtg_contracts::{Quantity, QuantityModification};
use mtg_view::beginning_step_label;

use super::names::ref_name;
use super::phrases::{
    article, controller_of, controls, from_top, listed, noun_seen, player_name, possessive,
};

pub(super) fn move_event(from: Option<&ZoneExpr>, to: Option<&ZoneExpr>) -> Option<&'static str> {
    let anywhere = ZoneExpr::Anywhere;
    let (from, to) = (from.unwrap_or(&anywhere), to.unwrap_or(&anywhere));
    let graveyard = matches!(
        to,
        ZoneExpr::Graveyards
            | ZoneExpr::Graveyard {
                of: PlayerExpr::OwnerOf { .. }
            }
    );
    if matches!(from, ZoneExpr::Battlefield) && graveyard {
        return Some("die");
    }
    if matches!(from, ZoneExpr::Battlefield) && matches!(to, ZoneExpr::Anywhere) {
        return Some("leave the battlefield");
    }
    if matches!((from, to), (ZoneExpr::Anywhere, ZoneExpr::Battlefield)) {
        return Some("enter without being cast");
    }
    if matches!(from, ZoneExpr::Anywhere) && graveyard {
        return Some("be put into a graveyard");
    }
    None
}

/// What an amount becomes: "×2", "+1".
pub(super) fn changed_amount(change: &QuantityModification) -> String {
    match change {
        QuantityModification::Set { amount } => format!("becomes {amount}"),
        QuantityModification::Add { amount } => format!("+{amount}"),
        QuantityModification::Subtract { amount } => format!("\u{2212}{amount}"),
        QuantityModification::Multiply { factor } => format!("\u{d7}{factor}"),
        QuantityModification::Half { .. } => "halved".into(),
    }
}

/// What replaces a counted event: "Tokens created ×2", "The next card draw
/// is replaced".
pub(super) fn counted_event(
    event: &ReplacedEvent,
    change: &EventChange,
    uses: &ReplacementUses,
) -> Option<String> {
    let (counted, once) = match event {
        ReplacedEvent::DrawCard { .. } => ("Cards drawn", "card draw"),
        ReplacedEvent::GainLife { .. } => ("Life gained", "life gain"),
        ReplacedEvent::LoseLife { .. } => ("Life lost", "life loss"),
        ReplacedEvent::Mill { .. } => ("Cards milled", "mill"),
        ReplacedEvent::PutCounters { .. } => ("Counters put", "counter placement"),
        ReplacedEvent::CreateTokens { .. } => ("Tokens created", "token creation"),
        _ => return None,
    };
    Some(match change {
        EventChange::Amount { change } => format!("{counted} {}", changed_amount(change)),
        EventChange::Tokens {
            change: TokenChange::Multiply { factor },
        } => format!("{counted} \u{d7}{factor}"),
        EventChange::Nothing if *uses == ReplacementUses::Next => {
            format!("The next {once} is replaced")
        }
        EventChange::Nothing => format!("Each {once} is replaced"),
        _ => return None,
    })
}

/// The players an installed replacement of `controller`'s means by `who`.
pub(in crate::engine) fn affected_players(
    txn: &RulesTxn,
    controller: PlayerId,
    bound: &replacement::Bindings,
    who: &PlayerExpr,
) -> Vec<PlayerId> {
    let reader = replacement::Reader::Installed {
        you: controller,
        bound,
    };
    let mut players = txn.live_players();
    players.retain(|player| reader.player_in(txn, who, *player));
    players.sort_unstable();
    players
}

pub(super) fn destination_text(to: &Destination, source: &str) -> Option<String> {
    Some(match to {
        Destination::Exile { .. } => "exile it".into(),
        Destination::ExileUntilSourceLeaves => {
            format!("exile it until {source} leaves the battlefield")
        }
        Destination::OwnerHand => "return it to its owner\u{2019}s hand".into(),
        Destination::Library { at, .. } => match at {
            LibraryPlace::Top => "put it on top of its owner\u{2019}s library".into(),
            LibraryPlace::Bottom => "put it on the bottom of its owner\u{2019}s library".into(),
            LibraryPlace::Nth { depth } => format!(
                "put it into its owner\u{2019}s library {}",
                from_top(*depth)
            ),
            LibraryPlace::Shuffled { .. } => "shuffle it into its owner\u{2019}s library".into(),
        },
        Destination::Command => "put it into the command zone".into(),
        Destination::OwnerGraveyard => "put it into its owner\u{2019}s graveyard".into(),
        _ => return None,
    })
}

/// " from graveyards or libraries".
fn played_from_text(from: &PlayedFrom) -> String {
    let zones: Vec<_> = (from.zones.iter())
        .map(|zone| match zone {
            HistoryZone::Hand => "hands",
            HistoryZone::OwnHand => "their hand",
            HistoryZone::Graveyard => "graveyards",
            HistoryZone::OwnGraveyard => "their graveyard",
            HistoryZone::Library => "libraries",
            HistoryZone::Exile => "exile",
            HistoryZone::Command => "the command zone",
            _ => "anywhere",
        })
        .collect();
    let except = if from.elsewhere {
        "anywhere other than "
    } else {
        ""
    };
    format!(" from {except}{}", zones.join(" or "))
}

/// What a rule says of things that can't do `deed`.
pub(super) fn thing_deed_text(
    deed: &Deed,
    (viewer, controller): (PlayerId, PlayerId),
    players: &[PlayerId],
    plural: bool,
) -> Option<String> {
    Some(match deed {
        Deed::Activate { abilities, .. } => match abilities {
            ActivationBan::All => "activated abilities can\u{2019}t be activated".into(),
            ActivationBan::NonMana => {
                "non-mana activated abilities can\u{2019}t be activated".into()
            }
        },
        Deed::BeCountered => "can\u{2019}t be countered".into(),
        Deed::TurnOver => "can\u{2019}t transform".into(),
        Deed::BeTargeted { by } => {
            let by = (by.iter())
                .map(|by| targeter_text(by, viewer, controller))
                .collect::<Option<Vec<_>>>()?;
            format!("can\u{2019}t be the target of {}", by.join(" or "))
        }
        Deed::UntapInStep { next, .. } => {
            let step = if *next {
                "next untap step"
            } else {
                "untap step"
            };
            let whose = match players {
                [player] => possessive(viewer, *player),
                _ => "its controller\u{2019}s".into(),
            };
            let untap = if plural {
                "don\u{2019}t"
            } else {
                "doesn\u{2019}t"
            };
            format!("{untap} untap during {whose} {step}")
        }
        _ => return None,
    })
}

/// "blue spells your opponents control", "abilities from artifact sources".
fn targeter_text(by: &Targeter, viewer: PlayerId, controller: PlayerId) -> Option<String> {
    let theirs = |who: &Option<PlayerExpr>| match who {
        None => Some(String::new()),
        Some(who) if who.is_opponents_of_you() => Some(format!(
            " {} opponents control",
            possessive(viewer, controller)
        )),
        Some(_) => None,
    };
    let of = theirs(&by.of)?;
    Some(match by.kind {
        TargeterKind::Spell => format!("{}{of}", listed(&by.is, "spell", viewer, controller)?),
        TargeterKind::Ability if by.is.is_empty() && by.source_of.is_none() => {
            format!("abilities{of}")
        }
        TargeterKind::Ability => {
            let sources = listed(&by.is, "source", viewer, controller)?;
            format!("abilities from {sources}{}", theirs(&by.source_of)?)
        }
    })
}

pub(super) fn player_action_text(
    action: &Deed,
    viewer: PlayerId,
    controller: PlayerId,
) -> Option<String> {
    match action {
        Deed::PlayLand { from } => {
            let from = from.as_ref().map(played_from_text);
            Some(format!(
                "can\u{2019}t play lands{}",
                from.unwrap_or_default()
            ))
        }
        Deed::Cast {
            spells,
            from,
            after,
        } => {
            let noun = noun_seen(spells, "spell", viewer, controller)?;
            let from = (from.as_ref().map(played_from_text)).unwrap_or_default();
            Some(match after {
                0 => format!("can\u{2019}t cast {}{from}", noun.plural()),
                1 => format!(
                    "can\u{2019}t cast more than one {}{from} each turn",
                    noun.single()
                ),
                n => format!(
                    "can\u{2019}t cast more than {n} {}{from} each turn",
                    noun.plural()
                ),
            })
        }
        Deed::Activate { abilities, sources } => {
            let except = match abilities {
                ActivationBan::NonMana => " that aren\u{2019}t mana abilities",
                ActivationBan::All => "",
            };
            match sources {
                None => Some(format!("can\u{2019}t activate abilities{except}")),
                Some(filter) => {
                    let noun = listed(filter, "source", viewer, controller)?;
                    Some(format!("can\u{2019}t activate abilities of {noun}{except}"))
                }
            }
        }
        Deed::Draw { after: 0 } => Some("can\u{2019}t draw cards".into()),
        Deed::Draw { after: 1 } => Some("can\u{2019}t draw more than one card each turn".into()),
        Deed::Draw { after } => Some(format!(
            "can\u{2019}t draw more than {after} cards each turn"
        )),
        Deed::GainLife => Some("can\u{2019}t gain life".into()),
        Deed::LoseLife => Some("can\u{2019}t lose life".into()),
        Deed::LoseGame => Some("can\u{2019}t lose the game".into()),
        Deed::WinGame => Some("can\u{2019}t win the game".into()),
        Deed::BeTargeted { .. }
        | Deed::Enter { .. }
        | Deed::BeCountered
        | Deed::TurnOver
        | Deed::UntapInStep { .. } => None,
    }
}

/// What else a prevention does, as sentences after its own.
pub(super) fn prevention_followup(
    after: Option<&Node>,
    source: &str,
    viewer: PlayerId,
    controller: PlayerId,
) -> String {
    let Some(body) = after else {
        return String::new();
    };
    let steps: &[Node] = match body {
        Node::Seq(seq) => seq.as_slice(),
        single => std::slice::from_ref(single),
    };
    let more = || format!(". Then it does what {source} says");
    let mut phrases = Vec::new();
    for step in steps {
        let Node::Do(verb) = step else {
            return more();
        };
        match verb {
            Verb::GainLife { player, amount }
                if matches!(
                    player,
                    PlayerExpr::Is {
                        who: Ref::Controller { .. }
                    }
                ) && matches!(
                    amount,
                    mtg_contracts::kir::Amount::Var {
                        of: Ref::EventAmount { .. }
                    }
                ) =>
            {
                let verb = if controller == viewer {
                    "gain"
                } else {
                    "gains"
                };
                phrases.push(format!(
                    "{} {verb} that much life",
                    player_name(viewer, controller)
                ));
            }
            Verb::PutCounters { parts } if parts.len() == 1 => {
                let p = &parts[0];
                if !matches!(
                    p.on,
                    SetExpr::One {
                        object: Ref::EventObject {
                            role: EventObjectRole::Other
                        }
                    }
                ) || !matches!(
                    p.amount,
                    mtg_contracts::kir::Amount::Var {
                        of: Ref::EventAmount { .. }
                    }
                ) {
                    return more();
                }
                let Some(kind) = p.counter.named() else {
                    return more();
                };
                phrases.push(format!("Put that many {} counters on it", kind.name()));
            }
            _ => return more(),
        }
    }
    format!(". {}", phrases.join(". "))
}

pub(in crate::engine) fn format_condition(
    cond: &Cond,
    viewer: PlayerId,
    controller: PlayerId,
    source: &str,
    recipient: Option<&str>,
) -> Option<String> {
    match cond {
        Cond::Exists { set } => {
            if let SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } = set
                && let [Atom::Is { object }] = filter.0.as_slice()
            {
                let obj = ref_name(object, source, recipient)?;
                return Some(format!("{obj} is on the battlefield"));
            }
            None
        }
        Cond::Compare {
            left:
                Amount::CountersOn {
                    on: SetExpr::One { object },
                    counter: CounterPick::Named(kind),
                },
            cmp: Cmp::AtLeast,
            right: Amount::Fixed { value },
        } if *value == Quantity::from(1) => {
            let obj = ref_name(object, source, recipient)?;
            let counter = format!("{} counter", kind.name());
            Some(format!("{obj} has {} on it", article(&counter)))
        }
        Cond::Satisfies { object, filter } => {
            let obj = ref_name(object, source, recipient)?;
            if filter.0.is_empty() {
                return None;
            }
            let mut states = Vec::new();
            for atom in &filter.0 {
                match atom {
                    Atom::Tapped => states.push("tapped"),
                    Atom::Untapped => states.push("untapped"),
                    Atom::FaceUp => states.push("face-up"),
                    Atom::FaceDown => states.push("face-down"),
                    Atom::Attacking { .. } => states.push("attacking"),
                    Atom::Blocking { attacker: None } => states.push("blocking"),
                    Atom::ControlledBy { player } if filter.0.len() == 1 => {
                        let who = controller_of(player, controller)?;
                        return Some(format!("{} {obj}", controls(viewer, who)));
                    }
                    Atom::Equipped => states.push("equipped"),
                    Atom::Enchanted => states.push("enchanted"),
                    _ => return None,
                }
            }
            Some(format!("{obj} is {}", states.join(" and ")))
        }
        Cond::All { conditions } => {
            if conditions.is_empty() {
                return None;
            }
            let parts: Option<Vec<String>> = conditions
                .iter()
                .map(|c| format_condition(c, viewer, controller, source, recipient))
                .collect();
            Some(parts?.join(" and "))
        }
        Cond::ChoseWord { word, .. } => Some(format!("{word} was chosen")),
        Cond::DayNight { is } => Some(match is {
            mtg_contracts::kir::DayNight::Day => "it\u{2019}s day".into(),
            mtg_contracts::kir::DayNight::Night => "it\u{2019}s night".into(),
        }),
        _ => None,
    }
}

pub(super) fn delayed_event_text(
    (event, waits): (&EventPattern, &Waits),
    viewer: PlayerId,
    controller: PlayerId,
) -> String {
    if let Some((step, active)) =
        (event.happening()).and_then(|one| one.step().zip(one.who.as_ref()))
    {
        let anyone = matches!(active, PlayerExpr::EachPlayer);
        let mine = controller_of(active, controller);
        let whose: Option<String> = if anyone {
            Some(
                match waits.turn {
                    Some(NamedTurn::This) => "this turn\u{2019}s",
                    Some(NamedTurn::Next) => "the next turn\u{2019}s",
                    Some(NamedTurn::That) => "the extra turn\u{2019}s",
                    None => "the next",
                }
                .into(),
            )
        } else if let Some(who) = mine
            && waits.turn.is_none()
        {
            Some(format!("{} next", possessive(viewer, who)))
        } else {
            None
        };
        if let Some(whose) = whose {
            if step == mtg_contracts::BeginningStep::EndOfCombat {
                return format!("At {whose} end of combat");
            }
            let step_str = if step == mtg_contracts::BeginningStep::BeginningOfCombat {
                "combat".into()
            } else {
                beginning_step_label(step)
            };
            return format!("At the beginning of {whose} {step_str}");
        }
    }
    // Its printed line, when the card has one to show, says for what.
    "Waits for something to happen".into()
}
