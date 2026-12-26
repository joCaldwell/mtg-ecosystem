//! Resolution selection prompts and optional/yes-no/payment offer wording.

use super::{
    CounterKind, PROMPT_LIMIT, casting, choices, counter_name, decline, menu, nouns, payment,
    replacement, source_name, targets,
};
use crate::engine::decision_context::{
    identified_candidate_object, object_candidate_text, reminders,
};
use crate::engine::display::capital;
use crate::engine::{
    Action, Candidate, CardKind, Decision, DecisionContext, Flag, Frame, HybridPayment,
    ObjectHandle, ObjectId, PlayerId, Quantity, RulesTxn, Shape, TargetUse, Viewer, Zone,
    battlefield_entry, frame, kir, replacement::ReplacementChoice,
};
use mtg_contracts::kir::{CounterPick, Rule, Subject};
use mtg_contracts::{
    Keyword,
    kir::{
        Amount, Atom, AttackEntry, ChoiceBy, ChoiceDomain, CombatAct, CombatOther, CombatRule,
        CombatSays, CostN, Destination, EntryFace, FaceDownEntry, FaceTurn, KeywordAction,
        LibraryPlace, MarkName, Node, Past, Pay, PlayerExpr, Ref, SetExpr, TokenSpec, Verb,
        ZoneExpr,
    },
};

// KIR wraps a sequence around compound instructions and even some single actions.
// Only its unconditional first step describes the immediate decision.
pub(super) fn first_step(mut node: &Node) -> &Node {
    while let Node::Seq(steps) = node {
        let Some(first) = steps.first() else { break };
        node = first;
    }
    node.unnamed()
}

/// The step after the one `task` is at, in the same sequence.
pub(super) fn next_step<'a>(txn: &'a RulesTxn, task: &kir::Task) -> Option<&'a Node> {
    let (root, _) = txn.resolving_node(txn.kernel_root().ok()?).ok()?;
    let (&index, parent) = task.path().split_last()?;
    match root.at(parent)? {
        Node::Seq(steps) => steps.get(index as usize + 1),
        _ => None,
    }
}

/// The choice's domain holds only permanents on the battlefield.
fn from_battlefield(node: Option<&Node>) -> bool {
    matches!(
        node,
        Some(Node::Choose {
            domain: ChoiceDomain::Objects {
                set: SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    ..
                },
                ..
            },
            ..
        })
    )
}

/// The choice takes its cards only from graveyards.
fn from_graveyard(node: Option<&Node>) -> bool {
    matches!(
        node,
        Some(Node::Choose {
            domain: ChoiceDomain::Objects {
                set: SetExpr::Matching {
                    zone: ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. },
                    ..
                },
                ..
            },
            ..
        })
    )
}

/// Asked until the zone of the offered cards says more (`one_place`).
pub(super) const PUT_INTO_PLAY: &str = "Choose what to put into play";

type Selection = (&'static str, &'static str, &'static str);
pub(super) fn selection(node: Option<&Node>, inspected: bool, max: u32) -> Selection {
    use Destination::*;
    let effect = match node {
        // CR 701.44d, 701.50c: several permanents act one at a time.
        Some(Node::ForEach { body, .. })
            if let Node::Perform { action, .. } = body.unnamed()
                && let Some(prompt) = match action {
                    KeywordAction::Connive => Some("Choose the next creature to connive"),
                    KeywordAction::Explore => Some("Choose the next creature to explore"),
                    _ => None,
                } =>
        {
            return (prompt, "Choose", "Choose none");
        }
        Some(split) if split.separates() => {
            let permanents = matches!(
                split.separated(),
                Some(SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    ..
                })
            );
            return (
                match permanents {
                    true => "Choose permanents for the first pile",
                    false => "Choose cards for the first pile",
                },
                "Make pile",
                "Leave pile empty",
            );
        }
        Some(Node::Choose {
            domain: ChoiceDomain::Players { players, .. },
            body,
            ..
        }) => {
            if matches!(
                first_step(body).verb(),
                Some(Verb::AddExistingCounters {
                    proliferate: true,
                    ..
                })
            ) {
                return ("Choose players to proliferate", "Proliferate", "No players");
            }
            // CR 700.3: who separates the cards, or picks one of the piles.
            let action = match body.as_ref() {
                Node::ForEach { body, .. } => Some(body),
                _ => Some(body),
            };
            // CR 702.116a: a token copy for each chosen player, attacking them.
            if let Some(Verb::CreateTokens {
                attacking: Some(AttackEntry::Chosen { player: Some(_) }),
                parts,
                ..
            }) = action.and_then(|node| node.verb())
                && (parts.iter()).all(|part| matches!(part.token, TokenSpec::Copy { .. }))
            {
                let prompt = if max == 1 {
                    "A token copy attacks which player?"
                } else {
                    "Token copies attack which players?"
                };
                return (prompt, "Create", "Create none");
            }
            let prompt = if action.is_some_and(|node| node.separates()) {
                "Choose an opponent to make the piles"
            } else if action.is_some_and(|node| node.pile_first().is_some()) {
                "Choose an opponent to pick a pile"
            } else if matches!(players, PlayerExpr::OpponentsOf { .. }) {
                "Choose an opponent"
            } else {
                "Choose a player"
            };
            return (prompt, "Choose", "No players");
        }
        Some(Node::Choose {
            domain:
                ChoiceDomain::Objects {
                    set: SetExpr::DamageSources { .. },
                    ..
                },
            ..
        }) => return ("Choose a source of damage", "Choose", "Choose none"),
        // CR 701.38b: a vote for one of several objects.
        Some(Node::Choose {
            chooser: ChoiceBy::Each { vote: true, .. },
            domain: ChoiceDomain::Objects { .. },
            ..
        }) => {
            let prompt = match from_battlefield(node) {
                true => "Vote for a permanent",
                false => "Vote for a card",
            };
            return (prompt, "Vote", "No vote");
        }
        // CR 608.2c: what is chosen stays; the rest are acted on.
        Some(Node::Choose {
            chooser: ChoiceBy::Decision { .. },
            ..
        }) if node.is_some_and(Node::keeps_chosen) => {
            return ("Choose what to keep", "Keep", "Keep none");
        }
        Some(Node::Choose { body, .. } | Node::Perform { body, .. }) => {
            let first = first_step(body);
            if let Node::Choose { body, .. } = first
                && matches!(
                    first_step(body).verb(),
                    Some(Verb::AddExistingCounters {
                        proliferate: true,
                        ..
                    })
                )
            {
                return (
                    "Choose what to proliferate",
                    "Proliferate",
                    "Proliferate none",
                );
            }
            Some(first)
        }
        _ => node,
    };
    let to = match node {
        Some(choice @ Node::Choose { .. }) => choices::movement(choice),
        _ => effect.and_then(choices::movement),
    };
    match to {
        Some(OwnerHand) if inspected => (
            if max == 1 {
                "Take a card into hand"
            } else {
                "Take cards into hand"
            },
            "Take",
            "Take none",
        ),
        // A permanent is returned to its owner's hand; cards from other
        // zones are put there.
        Some(OwnerHand) if from_battlefield(node) => (
            if max == 1 {
                "Return a permanent to hand"
            } else {
                "Return permanents to hand"
            },
            "Return",
            "Return none",
        ),
        // CR 400.7: every card the instruction offers comes from a graveyard.
        Some(OwnerHand) if from_graveyard(node) || from_graveyard(effect) => (
            if max == 1 {
                "Return a card from graveyard to hand"
            } else {
                "Return cards from graveyard to hand"
            },
            "Return",
            "Return none",
        ),
        Some(OwnerHand) => (
            if max == 1 {
                "Put a card into hand"
            } else {
                "Put cards into hand"
            },
            "Put",
            "Put none",
        ),
        // CR 701.40a, 701.58a: a listing instead says what the card becomes
        // (CR 708.2), which is neither action.
        Some(Battlefield {
            face:
                EntryFace::FaceDown(FaceDownEntry {
                    ward,
                    mana_turn_up: true,
                    listing: None,
                }),
            ..
        }) => match (ward, max == 1) {
            (false, true) => (
                "Put a card into play face down",
                "Manifest",
                "Manifest none",
            ),
            (false, false) => ("Put cards into play face down", "Manifest", "Manifest none"),
            (true, true) => ("Put a card into play face down", "Cloak", "Cloak none"),
            (true, false) => ("Put cards into play face down", "Cloak", "Cloak none"),
        },
        Some(Battlefield { .. }) => {
            let land = max == 1
                && (node.and_then(Node::card_pick)).is_some_and(|pick| {
                    (pick.filter.0).contains(&Atom::Type {
                        kind: CardKind::Land,
                    })
                });
            (
                if land {
                    "Put a land into play"
                } else {
                    PUT_INTO_PLAY
                },
                "Put into play",
                "Put none into play",
            )
        }
        Some(Exile {
            face_down: true, ..
        }) => (
            "Choose what to exile face down",
            "Exile face down",
            "Exile none",
        ),
        Some(Exile { .. } | ExileUntilSourceLeaves) => {
            // CR 608.2d: the instructed player acts on their own objects,
            // even while another player's spell or ability is resolving.
            let other = matches!(node, Some(Node::Choose {
                    chooser: ChoiceBy::Decision { player, .. },
                    domain: ChoiceDomain::Objects { .. },
                    ..
                }) if player.is_target() || player.is_event_player());
            let cards = node.and_then(Node::card_pick);
            let prompt = match (cards.map(|pick| pick.hidden()), max) {
                (Some(false), 1) => "Exile a card from your graveyard",
                (Some(false), _) => "Exile cards from your graveyard",
                (Some(true), 1) if other => "Exile a card from your hand",
                (Some(true), _) if other => "Exile cards from your hand",
                (None, 1) if other => "Exile one of your permanents",
                (None, 2) if other => "Exile 2 of your permanents",
                (None, _) if other => "Exile permanents you control",
                _ => "Choose what to exile",
            };
            (prompt, "Exile", "Exile none")
        }
        Some(to) => (choices::destination(to), "Move", "Move none"),
        _ => match effect.and_then(Node::verb) {
            Some(Verb::Discard { .. }) => (
                if max == 1 {
                    "Choose a card to discard"
                } else {
                    "Choose cards to discard"
                },
                "Discard",
                "Discard none",
            ),
            Some(Verb::Attach { .. }) => {
                ("Choose what to attach to", "Attach to", "Skip attachment")
            }
            Some(Verb::Sacrifice { .. }) => {
                ("Choose what to sacrifice", "Sacrifice", "Sacrifice none")
            }
            Some(Verb::Destroy { .. }) => ("Choose what to destroy", "Destroy", "Destroy none"),
            Some(Verb::Tap { .. }) => ("Choose what to tap", "Tap", "Tap none"),
            Some(Verb::Untap { .. }) => ("Choose what to untap", "Untap", "Untap none"),
            Some(Verb::PutCounters { .. }) => {
                ("Choose where to put counters", "Put counters", "Put none")
            }
            Some(Verb::CreateTokens { .. }) => ("Choose a token to copy", "Copy", "Copy none"),
            // CR 701.54a: the choice is who becomes the Ring-bearer.
            Some(Verb::Mark {
                name: MarkName::RingBearer,
                ..
            }) => ("Choose your Ring-bearer", "Choose", "Choose none"),
            Some(Verb::Mark { .. }) => ("Choose a creature", "Choose", "Choose none"),
            _ => ("Choose cards", "Choose", "Choose none"),
        },
    }
}

pub(super) type Offer = (String, String, String);
pub(super) fn offer(prompt: &str, yes: &str, no: &str) -> Offer {
    (prompt.into(), yes.into(), no.into())
}

/// CR 608.2d: what an offered step acts on, in the filter's own words.
fn named_step(verb: &Verb) -> Option<String> {
    if let Some(amount) = accepted_damage(verb) {
        return Some(format!("Take {} damage?", amount.as_fixed()?));
    }
    let noun = |what: &SetExpr| match what {
        SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter,
        } => nouns::object_noun(filter, "permanent"),
        _ => None,
    };
    let all = |action, what| Some(format!("{action} {}", noun(what)?.plural()));
    let words = match verb {
        Verb::Sacrifice {
            count: Some(count),
            up_to,
            what,
            ..
        } => {
            let count = count.as_fixed().and_then(Quantity::to_u32)?;
            let least = if *up_to { 0 } else { count };
            format!("Sacrifice {}", noun(what)?.between(least, count))
        }
        Verb::Sacrifice { what, .. } => all("Sacrifice", what)?,
        Verb::Destroy { what, .. } => all("Destroy", what)?,
        Verb::Tap { what } => all("Tap", what)?,
        Verb::Untap { what } => all("Untap", what)?,
        Verb::Move { what, to } => match what {
            SetExpr::One { .. } => choices::moved(to, "the card", PROMPT_LIMIT - 1)?,
            SetExpr::Targets { slots } if slots.len() == 1 => {
                choices::moved(to, "the card", PROMPT_LIMIT - 1)?
            }
            _ => choices::moved(to, &noun(what)?.plural(), PROMPT_LIMIT - 1)?,
        },
        _ => return None,
    };
    Some(words + "?").filter(|words| words.chars().count() <= PROMPT_LIMIT)
}

/// CR 608.2d: the damage dealt to each player who agreed to it.
fn accepted_damage(verb: &Verb) -> Option<&mtg_contracts::kir::Amount> {
    use mtg_contracts::kir::{DamageHit, DamageTo};
    let Verb::Damage { hits, .. } = verb else {
        return None;
    };
    let [DamageHit { to, amount }] = hits.as_slice() else {
        return None;
    };
    matches!(
        to.as_slice(),
        [DamageTo::Players {
            players: PlayerExpr::Is {
                who: Ref::BoundVar { .. }
            }
        }]
    )
    .then_some(amount)
}

/// The specific words for a step's action, or `None` when it has none.
pub(super) fn action_words(step: &Node) -> Option<(String, &'static str, &'static str)> {
    let (prompt, yes, no) = plain_words(step)?;
    let named = step.verb().and_then(named_step);
    let named = named.or_else(|| Some(choices::counters_on_chosen(step)? + "?"));
    Some((named.unwrap_or_else(|| prompt.into()), yes, no))
}

/// The same, with no filter's words.
fn plain_words(step: &Node) -> Option<Selection> {
    use Verb::*;
    // Choosing the kind is part of the same move or removal.
    let step = match step {
        Node::Choose {
            domain:
                ChoiceDomain::Value {
                    kind: mtg_contracts::kir::ValueDomain::CounterKind { .. },
                },
            body,
            ..
        } if matches!(
            body.verb(),
            Some(TransferCounters { .. } | RemoveCounters { .. })
        ) =>
        {
            body.as_ref()
        }
        _ => step,
    };
    let move_words = |to: &Destination| {
        let prompt = match to {
            Destination::Exile { .. } | Destination::ExileUntilSourceLeaves => "Exile?",
            Destination::OwnerHand => "Put into hand?",
            Destination::OwnerGraveyard => "Put into the graveyard?",
            Destination::Battlefield { .. } => "Put into play?",
            Destination::Library { at, .. } => match at {
                LibraryPlace::Shuffled { .. } => "Shuffle into the library?",
                LibraryPlace::Top => "Put on top?",
                LibraryPlace::Bottom => "Put on the bottom?",
                LibraryPlace::Nth { .. } => "Put into the library?",
            },
            Destination::Command => "Put into the command zone?",
        };
        (prompt, choices::destination(to), choices::unmoved(to))
    };
    if step.searches() {
        return Some(("Search your library?", "Search", "Skip search"));
    }
    Some(match step.verb() {
        Some(Draw { amount, .. }) if amount.as_fixed() == Some(&Quantity::from(1i64)) => {
            ("Draw a card?", "Draw", "Skip draw")
        }
        Some(Draw { .. }) => ("Draw cards?", "Draw", "Skip draw"),
        Some(Discard { .. }) => ("Discard?", "Discard", "Skip discard"),
        Some(Sacrifice {
            what: SetExpr::One { .. },
            ..
        }) => ("Sacrifice it?", "Sacrifice", "Skip sacrifice"),
        Some(Sacrifice { .. }) => ("Sacrifice a permanent?", "Sacrifice", "Skip sacrifice"),
        Some(Untap { .. }) => ("Untap?", "Untap", "Leave tapped"),
        // CR 509.1c, 702.39a: the target must block the source if able.
        Some(InstallRule {
            rule: Rule::Combat { rules, .. },
            ..
        }) if matches!(
            rules.as_slice(),
            [CombatRule::Declare {
                act: CombatAct::Block,
                other: CombatOther::Creature {
                    object: Ref::Source
                },
                says: CombatSays::Must { .. },
            }]
        ) =>
        {
            ("Make it block?", "Force block", "Skip block")
        }
        Some(Tap { .. }) => ("Tap?", "Tap", "Skip tapping"),
        Some(GainLife { .. }) => ("Gain life?", "Gain life", "Skip life gain"),
        Some(LoseLife { .. }) => ("Have them lose life?", "Lose life", "Skip life loss"),
        Some(SetLife { .. }) => ("Change life total?", "Change life total", "Keep life total"),
        Some(CreateTokens { parts, .. }) if matches!(parts.as_slice(), [part] if part.count.as_fixed() == Some(&Quantity::from(1))) => {
            ("Create a token?", "Create token", "Skip token")
        }
        Some(CreateTokens { .. }) => ("Create tokens?", "Create tokens", "Skip tokens"),
        Some(Destroy { .. }) => ("Destroy it?", "Destroy", "Leave in play"),
        Some(Move { to, .. }) => move_words(to),
        Some(Shuffle { .. }) => ("Shuffle the library?", "Shuffle", "Keep order"),
        Some(verb @ Damage { .. }) if accepted_damage(verb).is_some() => {
            ("Take damage?", "Take damage", "Refuse")
        }
        Some(Damage { .. }) => ("Deal damage?", "Deal damage", "Skip damage"),
        Some(Attach { .. }) => ("Attach it?", "Attach", "Skip attachment"),
        Some(TransferCounters { amount, .. }) if amount.as_fixed() == Some(&Quantity::from(1)) => {
            ("Move a counter?", "Move a counter", "Keep it here")
        }
        Some(TransferCounters { .. }) => ("Move counters?", "Move counters", "Keep them here"),
        Some(verb @ PutCounters { .. })
            if verb.sole_counter_part().is_some_and(|part| {
                matches!(part.on, SetExpr::One { .. })
                    && part.amount.as_fixed() == Some(&Quantity::from(1))
            }) =>
        {
            ("Put a counter on it?", "Put a counter", "Skip counters")
        }
        Some(PutCounters { .. }) => ("Put counters on it?", "Put counters", "Skip counters"),
        Some(Mill { .. }) => ("Mill cards?", "Mill", "Skip milling"),
        Some(Counter { .. }) => ("Counter it?", "Counter", "Skip counter"),
        Some(CopyCard { .. } | CopyStackObject { .. }) => ("Make a copy?", "Copy", "Don't copy"),
        Some(ChangeFace { to, .. }) => match to {
            FaceTurn::Other => ("Transform it?", "Transform", "Keep this face"),
            FaceTurn::Up => ("Turn it face up?", "Turn face up", "Leave face down"),
            FaceTurn::Down(_) => ("Turn it face down?", "Turn face down", "Leave face up"),
        },
        _ if step.proliferate_choice() => ("Proliferate?", "Proliferate", "Skip proliferate"),
        _ if choices::counters_on_chosen(step).is_some() => {
            ("Put counters on it?", "Put counters", "Skip counters")
        }
        _ if matches!(
            step,
            Node::Choose {
                domain: ChoiceDomain::Instructions { .. },
                ..
            }
        ) =>
        {
            ("Choose an outcome?", "Choose", "Skip choice")
        }
        _ => return None,
    })
}

/// The generic offer names the source this player may identify, and leaves
/// what it does to the printed line in `detail`.
fn use_source(txn: &RulesTxn, viewer: PlayerId, ctx: &DecisionContext) -> Offer {
    let prompt = source_name(txn, viewer, ctx)
        .map(|name| format!("Use {name}?"))
        .filter(|prompt| prompt.chars().count() <= 36);
    offer(
        prompt.as_deref().unwrap_or("Use this effect?"),
        "Use",
        "Skip",
    )
}

/// CR 118.12a, 608.2c: declining performs the first step. Only describe
/// a personal consequence when the instruction names the payer directly.
fn unless_decline(payer: &PlayerExpr, body: &Node) -> Option<(&'static str, String)> {
    use mtg_contracts::kir::DamageTo;
    let step = first_step(body);
    let draw = || ("Pay to stop the draw?", "Allow draw".into());
    if let Node::Optional { node, .. } = step {
        return matches!(first_step(node).verb(), Some(Verb::Draw { .. })).then(draw);
    }
    if let Some(words) = choices::counters_on_chosen(step).filter(|_| payer.is_you()) {
        return Some(("Pay this cost?", words));
    }
    let words = match step.verb()? {
        Verb::Draw { .. } => return Some(draw()),
        Verb::Sacrifice {
            player,
            what: SetExpr::One {
                object: Ref::Source,
            },
            ..
        } if player == payer => "Sacrifice it".into(),
        Verb::Discard {
            player,
            amount,
            up_to: false,
            what: None,
            random,
        } if player == payer => match amount {
            None if !random => "Discard your hand".into(),
            Some(n) => format!(
                "Discard {}{}",
                n.as_fixed()?,
                if *random { " at random" } else { "" }
            ),
            _ => return None,
        },
        Verb::Sacrifice {
            player,
            count: Some(count),
            up_to: false,
            what: SetExpr::Matching { filter, .. },
        } if player == payer => {
            payment::sacrifice(count.as_fixed()?.to_u32()?, Some(filter), false)
        }
        Verb::LoseLife { player, amount } if player == payer => amount
            .as_fixed()
            .map_or_else(|| "Lose life".into(), |n| format!("Lose {n} life")),
        Verb::Damage { hits, .. }
            if let [hit] = hits.as_slice()
                && match (hit.to.as_slice(), payer) {
                    ([DamageTo::Attacked { .. }], _) => false,
                    ([DamageTo::Players { players }], _) => players == payer,
                    ([DamageTo::Ref { who }], PlayerExpr::Is { who: player }) => who == player,
                    _ => false,
                } =>
        {
            hit.amount
                .as_fixed()
                .map_or_else(|| "Take damage".into(), |n| format!("Take {n} damage"))
        }
        _ => return None,
    };
    Some(("Pay this cost?", words))
}

/// CR 109.5: whether `chooser` is the player who performs `step`.
pub(super) fn performed_by(chooser: &PlayerExpr, step: &Node) -> bool {
    use Verb::*;
    let verb = match step {
        Node::Do(verb) => verb,
        Node::Choose {
            chooser: ChoiceBy::Decision { player, .. },
            ..
        } => return player == chooser,
        Node::Inspect { viewer, .. } if step.searches() => return viewer == chooser,
        _ => return false,
    };
    match verb {
        Draw { player, .. }
        | Discard { player, .. }
        | GainLife { player, .. }
        | LoseLife { player, .. }
        | SetLife { player, .. }
        | Mill { player, .. }
        | Sacrifice { player, .. }
        | Shuffle { player, .. }
        | CreateTokens {
            controller: player, ..
        }
        | CopyStackObject { copier: player, .. } => player == chooser,
        _ => chooser.is_you(),
    }
}

/// CR 109.5, 118.12: name a single alternative the chooser would perform.
/// An opponent's decline may instead give the controller the effect.
fn decline_action(choice: &Node, step: &Node) -> Option<String> {
    use Verb::*;
    let Node::Optional { chooser, .. } = choice else {
        return None;
    };
    if !chooser.is_you() {
        return None;
    }
    let verb = step.verb()?;
    if !performed_by(chooser, step) {
        return None;
    }
    if let CreateTokens { parts, .. } = verb
        && let [part] = parts.as_slice()
        && let mtg_contracts::kir::TokenSpec::Recipe(recipe) = &part.token
        && let [subtype] = recipe.subtypes.as_slice()
        && let Some(n) = part.count.as_fixed().and_then(Quantity::to_u32)
    {
        return Some(payment::object_prompt("Create", n, subtype, false));
    }
    action_words(step).map(|(_, action, _)| action.to_owned())
}

/// CR 608.2d: only printed instructions supply public answer words.
/// A decline can have its own action even without a named acceptance.
pub(in crate::engine) fn answer_words(
    task: &kir::Task,
    node: &Node,
    txn: &RulesTxn,
    accepted: bool,
    number: Option<&Quantity>,
) -> Option<String> {
    match (node, number) {
        (
            Node::Choose {
                domain: ChoiceDomain::Division { .. },
                ..
            },
            Some(total),
        ) => return Some(targets::divided_total(node, total)),
        (Node::Optional { up_to: true, .. }, Some(count)) if accepted => {
            return Some(if *count == Quantity::from(1) {
                "Draw a card".into()
            } else {
                format!("Draw {count} cards")
            });
        }
        (node, Some(x)) if node.payer_chooses_x() => return Some(format!("X = {x}")),
        _ => {}
    }
    let rules = &txn.state.rules;
    if let Frame::Paying { payment } = frame::retained_effect_frame(&rules.frames, &rules.frame)
        && payment.for_.resume().is_some()
    {
        let bought = txn.bought_at(task).ok()?;
        let (_, yes, no) = payment_offer(txn, payment.cost(), node, bought);
        return Some(if accepted { yes } else { no });
    }
    let (words, no) = optional_words(txn, task, node);
    if accepted {
        words.map(|(_, yes)| yes)
    } else {
        no
    }
}

/// The words an optional effect is offered with.
struct StepWords {
    prompt: String,
    yes: String,
    no: &'static str,
    /// `no` declines more than the first step.
    several: bool,
}

/// The steps of `node` in order, whatever sequences they are nested in.
pub(super) fn steps(node: &Node) -> Vec<&Node> {
    match node {
        Node::Seq(nested) => nested.iter().flat_map(steps).collect(),
        _ => vec![node.unnamed()],
    }
}

/// The steps to name: the shuffle that ends a search is part of it.
pub(super) fn printed_steps<'a>(steps: impl IntoIterator<Item = &'a Node>) -> Vec<&'a Node> {
    let mut steps: Vec<_> = steps.into_iter().collect();
    steps.dedup_by(|next, prior| {
        prior.searches() && matches!(next.verb(), Some(Verb::Shuffle { .. }))
    });
    steps
}

/// CR 608.2c-d: the words of an optional effect. Two steps that both have
/// words are named together; more than two only say that declining skips them
/// all. A step another player performs is never named as the chooser's.
fn step_words(node: &Node) -> Option<StepWords> {
    let (prompt, yes, no) = optional_step(node).and_then(action_words)?;
    let alone = |no, several| {
        Some(StepWords {
            prompt: prompt.clone(),
            yes: yes.into(),
            no,
            several,
        })
    };
    let Node::Optional {
        chooser,
        node: body,
        ..
    } = node
    else {
        return alone(no, false);
    };
    let single = moves_one(body);
    let steps = printed_steps(steps(body));
    let words: Vec<_> = steps.iter().filter_map(|step| action_words(step)).collect();
    match words.as_slice() {
        [_, _, _, ..] => alone("Skip all", true),
        [_, (then, and, _)] if steps.len() == 2 => {
            // "Have them lose life?" always speaks of another player.
            let own = |step: &&Node| {
                performed_by(chooser, step) && !matches!(step.verb(), Some(Verb::LoseLife { .. }))
            };
            if !steps.iter().all(own) {
                return alone("Skip both", true);
            }
            // Where the one card ends up is on the button, and declining
            // leaves it where it is.
            if single
                && steps
                    .iter()
                    .all(|s| matches!(s.verb(), Some(Verb::Move { .. })))
            {
                return Some(StepWords {
                    yes: joined(yes, and),
                    ..alone(no, true)?
                });
            }
            Some(StepWords {
                prompt: joined(prompt.trim_end_matches('?'), then.trim_end_matches('?')) + "?",
                yes: joined(yes, and),
                no: "Skip both",
                several: true,
            })
        }
        _ => alone(no, false),
    }
}

/// "Draw a card and proliferate"; two steps with the same words say them once.
fn joined(first: &str, then: &str) -> String {
    if first == then {
        return first.into();
    }
    format!("{first} and {}", uncapitalized(then))
}

pub(super) fn uncapitalized(words: &str) -> String {
    let (initial, rest) = words.split_at(1);
    initial.to_lowercase() + rest
}

fn optional_words(
    txn: &RulesTxn,
    task: &kir::Task,
    node: &Node,
) -> (Option<(String, String)>, Option<String>) {
    let words = match node {
        Node::Optional { chooser, up_to, .. } if chooser.is_group() || *up_to => Some(StepWords {
            prompt: if *up_to {
                "Draw how many?".into()
            } else {
                "Draw a card?".into()
            },
            yes: "Draw".into(),
            no: "Skip draw",
            several: false,
        }),
        _ => step_words(node).map(|words| StepWords {
            prompt: drawn_now(txn, task, node, &words.prompt).unwrap_or(words.prompt),
            ..words
        }),
    };
    let decline = task.on_answer(txn, false);
    let several = words.as_ref().is_some_and(|words| words.several);
    let no = match (optional_step(node).and_then(Node::verb), decline) {
        (_, None) if several => None,
        (Some(Verb::Move { what, .. }), None) => {
            decline::unmoved(txn, task, what).map(str::to_owned)
        }
        (Some(Verb::Move { what, .. }), Some(Node::Do(Verb::Move { what: other, .. })))
            if what != other =>
        {
            None
        }
        _ => decline.and_then(|step| decline_action(node, step)),
    }
    .or_else(|| words.as_ref().map(|words| words.no.to_owned()));
    (words.map(|words| (words.prompt, words.yes)), no)
}

/// CR 608.2h: the draw `prompt` asks for with the number its text works out.
fn drawn_now(txn: &RulesTxn, task: &kir::Task, node: &Node, prompt: &str) -> Option<String> {
    let Some(Verb::Draw { amount, .. }) = optional_step(node)?.verb() else {
        return None;
    };
    let mtg_contracts::kir::Resolved::Present(count) = txn.number(task, amount).ok()? else {
        return None;
    };
    (prompt == "Draw cards?").then(|| {
        format!(
            "Draw {}?",
            nouns::Noun::plain("card").counted(count.to_u32(), false)
        )
    })
}

fn optional_step(node: &Node) -> Option<&Node> {
    optional_body(node).map(first_step)
}

fn optional_body(node: &Node) -> Option<&Node> {
    match node {
        Node::Optional { node, .. }
        | Node::Choose {
            chooser: ChoiceBy::Each { .. },
            domain: ChoiceDomain::Players { .. },
            body: node,
            ..
        } => Some(node),
        _ => None,
    }
}

/// CR 608.2c-d: what saying yes itself gives up, even when several
/// instructions share one answer. A nested offer has its own decision.
fn gives_up(step: &Node, chooser: Option<&PlayerExpr>) -> bool {
    use Verb::*;
    match step.unnamed() {
        Node::Seq(steps) => steps.iter().any(|step| gives_up(step, chooser)),
        Node::Choose { body, .. } => {
            (from_battlefield(Some(step))
                && matches!(choices::movement(step), Some(Destination::OwnerHand)))
                || gives_up(body, chooser)
        }
        Node::Inspect {
            visibility: mtg_contracts::kir::InspectVisibility::Public,
            ..
        } => true,
        Node::Pay(pay) => pay.must,
        Node::Do(verb) => match verb {
            // Each-player offers bind the players who said yes as a group.
            Discard { player, .. }
            | Sacrifice { player, .. }
            | Mill { player, .. }
            | LoseLife { player, .. }
            | LoseMana { player }
            | ExileLibraryTop { player, .. } => chooser.is_none_or(|who| who == player),
            Tap { .. } | RemoveCounters { .. } => true,
            Move {
                to: Destination::Exile { .. } | Destination::ExileUntilSourceLeaves,
                ..
            } => true,
            Move {
                what: SetExpr::One {
                    object: Ref::Source,
                },
                to: Destination::OwnerHand,
            } => true,
            PutCounters { parts } => parts
                .iter()
                .any(|p| p.counter.named() == Some(&CounterKind::MinusOneMinusOne)),
            Damage { .. } => accepted_damage(verb).is_some(),
            _ => false,
        },
        _ => false,
    }
}

/// The question with its one object named, or `None` to keep it as it is.
fn named_prompt(
    txn: &RulesTxn,
    viewer: PlayerId,
    task: &kir::Task,
    node: &Node,
    prompt: &str,
) -> Option<String> {
    use mtg_contracts::kir::DamageTo;
    let step = optional_step(node)?;
    // Two joined steps may each mean another object.
    let verb = step.verb().filter(|verb| {
        is_combat_rule(verb) || action_words(step).is_some_and(|words| words.0 == prompt)
    })?;
    if let Verb::Move { what, to } = verb {
        // Two joined moves can share these words.
        if matches!(node, Node::Optional { node, .. } if !moves_one(node)) {
            return None;
        }
        let id = match what {
            SetExpr::Past {
                of: Past::Shown { var },
                filter,
                ..
            } if filter.is_empty() => task.sole_inspected(*var)?,
            SetExpr::One {
                object: object @ (Ref::Target { .. } | Ref::Source | Ref::EventObject { .. }),
            } => task.named_object(txn, object)?,
            _ => return None,
        };
        // CR 400.2, 701.20a, 701.20e: only a player who may see the card reads
        // its name.
        identified_candidate_object(txn, viewer, id)?;
        let handle = txn.handle_for(viewer, id).ok()?;
        let name = object_candidate_text(txn, viewer, &handle, false);
        return Some(choices::moved(to, &name, PROMPT_LIMIT - 1)? + "?");
    }
    // CR 115.1, 400.7: the pronoun names the verb's own announced
    // operand, never a host or another target of the same instruction.
    let (stem, rest) = match verb {
        // They name no object by themselves.
        Verb::Tap { .. } | Verb::Untap { .. } => (prompt.strip_suffix('?')?, "?"),
        Verb::Damage { .. } if prompt == "Deal damage?" => ("Deal damage to", "?"),
        _ => prompt.split_once(" it")?,
    };
    if !rest.starts_with([' ', '?']) {
        return None;
    }
    let target_slot = |set: &SetExpr| match set {
        SetExpr::One {
            object: Ref::Target { slot, member },
        } => Some(TargetUse::of(slot, member)),
        SetExpr::Targets { slots } if slots.len() == 1 => Some(TargetUse {
            slot: slots[0],
            member: None,
        }),
        _ => None,
    };
    let at = match verb {
        Verb::Destroy { what, .. }
        | Verb::Tap { what }
        | Verb::Untap { what }
        | Verb::Sacrifice { what, .. }
        | Verb::ChangeFace { what, .. } => target_slot(what)?,
        Verb::Counter {
            what: Ref::Target { slot, member },
            ..
        } => TargetUse::of(slot, member),
        Verb::Damage { hits, .. } => match hits.as_slice() {
            [hit] => match hit.to.as_slice() {
                [
                    DamageTo::Ref {
                        who: Ref::Target { slot, member },
                    },
                ] => TargetUse::of(slot, member),
                _ => return None,
            },
            _ => return None,
        },
        Verb::InstallRule {
            rule:
                Rule::Combat {
                    affects: Subject::Held { what },
                    ..
                },
            ..
        } => target_slot(what)?,
        Verb::PutCounters { .. } => target_slot(&verb.sole_counter_part()?.on)?,
        Verb::Attach {
            what: SetExpr::One {
                object: Ref::Target { slot, member },
            },
            ..
        } => TargetUse::of(slot, member),
        _ => return None,
    };
    let frame = txn.kernel_root().ok()?;
    let entry = txn.entry(frame.stack_id).ok()?;
    if at.member.is_none() && entry.targets.group(at.slot).len() != 1 {
        return None;
    }
    // CR 112.1: a spell is named by its card, an ability has no name.
    let spell = || {
        let stack = entry.targets.stack(at).filter(|_| frame.legal(at))?;
        let target = txn.entry(stack).ok()?;
        target.source.filter(|_| target.kind.is_spell())
    };
    let id = frame.legal_object(entry, at).or_else(spell)?;
    if !matches!(
        identified_candidate_object(txn, viewer, id)?.zone,
        Zone::Battlefield | Zone::Stack
    ) {
        return None;
    }
    let handle = txn.handle_for(viewer, id).ok()?;
    let name = object_candidate_text(txn, viewer, &handle, false);
    let named = format!("{stem} {name}{rest}");
    // What else the step does stays on the button when the name leaves no room.
    let short = rest
        .split_once(" and ")
        .map(|(first, _)| format!("{stem} {name}{first}?"));
    [Some(named), short]
        .into_iter()
        .flatten()
        .find(|words| words.chars().count() <= PROMPT_LIMIT)
}

/// Whether every move in `node` is of one card: a later move may only take
/// what the first one moved ("exile it, then return it").
fn moves_one(node: &Node) -> bool {
    let steps = steps(node);
    let is_move = |step: &&&Node| step.searches() || matches!(step.verb(), Some(Verb::Move { .. }));
    let again = |step: &&Node| {
        matches!(
            step.verb(),
            Some(Verb::Move {
                what: SetExpr::Past {
                    of: Past::Step { .. },
                    ..
                },
                ..
            })
        )
    };
    steps.iter().filter(is_move).skip(1).all(again)
}

fn prompt_with_name(stem: &str, name: String) -> Option<String> {
    let named = format!("{stem} {name}?");
    (named.chars().count() <= 36).then_some(named)
}

fn question_subject(
    txn: &RulesTxn,
    viewer: PlayerId,
    task: &kir::Task,
    node: &Node,
) -> Option<ObjectHandle> {
    let player = match node {
        Node::Optional { chooser, .. } => chooser,
        Node::Pay(pay) => &pay.who,
        _ => return None,
    };
    let id = task.decision_object(txn, player)?;
    let current = txn.current(id).ok()?;
    if current.zone != Zone::Battlefield || !txn.visible_to(viewer, current) {
        return None;
    }
    txn.handle_for(viewer, id).ok()
}

/// What the payer of `cost` at `node` is asked, and what the step after it
/// does about the answer ([`Node::bought`]).
fn payment_offer(
    txn: &RulesTxn,
    cost: &mtg_contracts::kir::LockedCost,
    node: &Node,
    bought: Option<(&mtg_contracts::kir::Pay, bool, &Node)>,
) -> Offer {
    if node.payer_chooses_x() {
        return offer("Pay X?", "Choose X", "Don't pay");
    }
    let object = (cost.terms.things()).filter(|_| cost.terms.len() == 1 && cost.mana.is_none());
    let (action, verb, skip) = if let Some(cost) = object {
        let (verb, skip) = payment::object_action(cost.act);
        (Some(payment::object_cost_name(cost)), verb, skip)
    } else if !cost.terms.is_empty() {
        (Some(payment::cost_words(cost)), "Pay", "Pay nothing")
    } else {
        (None, "Pay", "Don't pay")
    };
    let alternative = if let Some((pay, false, node)) = bought {
        // CR 702.21a, 118.12a: keep the consequence even when the full
        // payment only fits in the instruction detail.
        if matches!(first_step(node).verb(), Some(Verb::Counter { .. })) {
            let prompt = action
                .map(|cost| format!("{cost} to avoid the counter?"))
                .filter(|s| s.chars().count() <= 36)
                .unwrap_or_else(|| format!("{verb} to avoid the counter?"));
            return offer(&prompt, verb, "Allow counter");
        }
        unless_decline(&pay.who, node)
    } else {
        None
    };
    let (prompt, decline) = alternative.unwrap_or_else(|| ("Pay this cost?", skip.into()));
    let each = paid_per_counter(txn, node);
    let Some(cost) = action else {
        let prompt = each.unwrap_or_else(|| prompt.into());
        return (prompt, verb.into(), decline);
    };
    let prompt = each.unwrap_or_else(|| format!("{cost}?"));
    let commit = if object.is_some() { verb.into() } else { cost };
    (prompt, commit, decline)
}

/// CR 702.24a: "Pay for 3 age counters?" when the cost is paid once each.
fn paid_per_counter(txn: &RulesTxn, node: &Node) -> Option<String> {
    let Node::Pay(Pay {
        times:
            Some(CostN::Is(
                times @ Amount::CountersOn {
                    counter: CounterPick::Named(counter),
                    ..
                },
            )),
        ..
    }) = node
    else {
        return None;
    };
    let count = crate::engine::Binder::resolving(txn, txn.kernel_root().ok()?, None)
        .and_then(|binder| binder.amount(txn, times))
        .ok()?;
    let noun = format!("{} counter", counter_name(counter));
    let words = nouns::Noun::plain(&noun).counted(count.to_u32(), false);
    Some(format!("Pay for {words}?")).filter(|words| words.chars().count() <= PROMPT_LIMIT)
}

/// Whether this resolution has performed a step before `task`'s.
fn follows_a_step(txn: &RulesTxn, task: &kir::Task) -> bool {
    txn.kernel_root().is_ok_and(|root| root.cursor > 0) || task.path().iter().any(|&at| at > 0)
}

/// CR 608.2c-d: the printed line from its first later "may" sentence on, when
/// no sentence before that one offers anything.
fn from_may(line: &str) -> Option<String> {
    let start = line.match_indices(". ").find_map(|(at, stop)| {
        let rest = &line[at + stop.len()..];
        let sentence = rest.split(". ").next()?.to_lowercase();
        (sentence.starts_with("you may ") || sentence.starts_with("then you may "))
            .then_some(at + stop.len())
    })?;
    if line[..start].to_lowercase().contains("may ") {
        return None;
    }
    let rest = &line[start..];
    Some(capital(rest.strip_prefix("Then ").unwrap_or(rest)))
}

/// CR 107.3b: a card cast without paying its mana cost has X 0.
fn say_x_is_zero(txn: &RulesTxn, d: &Decision<Viewer>, ctx: &mut DecisionContext) {
    for (candidate, label) in d.candidates.iter().zip(&mut ctx.candidates) {
        if let Candidate::Action {
            action: Action::Cast { card },
        } = candidate
            && let Ok(id) = txn.resolve_handle(d.player, card)
            && identified_candidate_object(txn, d.player, id).is_some()
            && txn
                .proposal_definition(id, false)
                .is_ok_and(|definition| definition.announces_x())
        {
            label.text.push_str(" with X = 0");
        }
    }
}

/// CR 702.98a, 702.136a: the keyword that offers the counter, and which of
/// several this one is. Only riot and unleash offer one.
fn entry_keyword(
    txn: &RulesTxn,
    viewer: PlayerId,
    entrant: ObjectId,
    otherwise: &[Keyword],
    instance: u32,
) -> String {
    let keyword = if otherwise.is_empty() {
        "Unleash"
    } else {
        "Riot"
    };
    let line = reminders::with_reminder(keyword.into());
    let asks = battlefield_entry::entry_counter_asks(txn, entrant, viewer).unwrap_or_default();
    match asks.iter().position(|&asked| asked == instance) {
        Some(at) if asks.len() > 1 => format!("{} of {} · {line}", at + 1, asks.len()),
        _ => line.into_owned(),
    }
}

pub(super) fn optional(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    ctx: &mut DecisionContext,
    node: Option<&Node>,
    object: Option<ObjectId>,
) -> (String, String) {
    let frame = &txn.state.rules.frame;
    let mut mana = None;
    let mut show_instruction = false;
    let mut priced = false;
    let (prompt, yes, no) = if matches!(frame, Frame::DamageChoice { .. }) {
        offer(
            "Assign damage as if unblocked?",
            "As unblocked",
            "As blocked",
        )
    } else if let Some((choice, forced)) =
        object.and_then(|o| battlefield_entry::entry_offer(txn, d.player, o))
    {
        let tapped = forced
            || matches!(
                node.and_then(choices::movement),
                Some(Destination::Battlefield { tapped: true, .. })
            );
        priced = true;
        replacement::entry(choice, tapped, d, ctx)
    } else {
        match frame {
            Frame::RevealAsDrawn { .. } => {
                priced = true;
                offer("Reveal for miracle?", "Reveal", "Keep private")
            }
            Frame::Paying { payment } => {
                priced = true;
                show_instruction = true;
                if let Ok(task) = payment.task(txn)
                    && let Some(node) = node
                {
                    mana = (payment.cost().mana.is_some()
                        && payment.cost().terms.is_empty()
                        && !node.payer_chooses_x())
                    .then(|| payment.due());
                    ctx.about = question_subject(txn, d.player, task, node);
                    let bought = txn.bought_at(task).ok().flatten();
                    payment_offer(txn, payment.cost(), node, bought)
                } else {
                    offer("Pay this cost?", "Pay", "Don't pay")
                }
            }
            Frame::Kernel { task } if let Some(node) = node => {
                ctx.about = question_subject(txn, d.player, task, node);
                show_instruction = task.candidate(node).is_none();
                if let Some(Verb::Play { permit }) = node.verb() {
                    let cost = &permit.price;
                    mana = (cost.as_ref())
                        .filter(|cost| cost.replaces() && cost.cost().terms.is_empty())
                        .map(|cost| cost.cost().base_mana())
                        .filter(|mana| !mana.is_zero());
                    if cost.is_some() {
                        say_x_is_zero(txn, d, ctx);
                    }
                    let (prompt, yes, no) = casting::play_offer(
                        txn,
                        task,
                        d,
                        ctx,
                        permit.action,
                        permit.uses.is_none(),
                    );
                    // What happens to the card it would have cast (CR 701.57a).
                    let no = match next_step(txn, task).and_then(Node::verb) {
                        Some(Verb::Move {
                            what:
                                kept @ SetExpr::Past {
                                    of: Past::Step { .. },
                                    ..
                                },
                            to: Destination::OwnerHand,
                        }) if node.verb().is_some_and(
                            |verb| matches!(verb, Verb::Play { permit } if permit.cards == *kept),
                        ) =>
                        {
                            "Put into hand".into()
                        }
                        _ => no,
                    };
                    (prompt, yes, no)
                } else {
                    if let Some(body) = optional_body(node) {
                        let chooser = match node {
                            Node::Optional { chooser, .. } => Some(chooser),
                            _ => None,
                        };
                        priced = gives_up(body, chooser)
                            || task
                                .on_answer(txn, true)
                                .is_some_and(|step| gives_up(step, chooser));
                    }
                    let (words, decline) = optional_words(txn, task, node);
                    if let (Some((prompt, yes)), Some(no)) = (words, &decline) {
                        let prompt = if prompt.chars().count() > 36 {
                            use_source(txn, d.player, ctx).0
                        } else {
                            named_prompt(txn, d.player, task, node, &prompt).unwrap_or(prompt)
                        };
                        (prompt, yes, no.clone())
                    } else {
                        let (prompt, yes, no) = use_source(txn, d.player, ctx);
                        (prompt, yes, decline.unwrap_or(no))
                    }
                }
            }
            _ => match replacement::request(frame) {
                Some(ReplacementChoice::EntryQuestion {
                    question: kir::EntryQuestion::Pay { .. },
                }) => {
                    priced = true;
                    offer("Pay life as the token enters?", "Pay life", "Don't pay")
                }
                Some(ReplacementChoice::EntryQuestion {
                    question: kir::EntryQuestion::Give { cost, .. },
                }) => {
                    let (verb, skip) = payment::object_action(cost.act);
                    offer(&format!("{}?", payment::object_cost_name(cost)), verb, skip)
                }
                // CR 702.98a, 702.136a.
                Some(ReplacementChoice::EntryQuestion {
                    question:
                        kir::EntryQuestion::Counters {
                            entrant,
                            counter,
                            count,
                            otherwise,
                            instance,
                        },
                }) => {
                    priced = *counter == CounterKind::MinusOneMinusOne;
                    ctx.detail = Some(entry_keyword(txn, d.player, *entrant, otherwise, *instance));
                    let counters = match count.to_u32() {
                        Some(1) => format!("a {} counter", counter_name(counter)),
                        _ => format!("{count} {} counters", counter_name(counter)),
                    };
                    let words: Vec<_> = otherwise.iter().filter_map(Keyword::words).collect();
                    let no = match words.is_empty() {
                        true => "No counter".into(),
                        false => capital(&words.join(", ")),
                    };
                    offer(
                        &format!("Enter with {counters}?"),
                        counters.trim_start_matches("a "),
                        &no,
                    )
                }
                _ => offer("Reveal a qualifying card?", "Reveal", "Keep private"),
            },
        }
    };
    let mut prompt = prompt;
    if let Frame::Kernel { task } = frame
        && let Some(node @ Node::Optional {
            chooser, node: step, ..
        }) = node
        // Another player's "may" is not the line's "you may".
        && chooser.is_you()
        && follows_a_step(txn, task)
        && let Some(open) = (ctx.instruction.as_ref()).and_then(|line| from_may(&line.text))
    {
        ctx.detail = Some(open);
        // The source's name says less than what is left to do.
        if prompt == use_source(txn, d.player, ctx).0
            && optional_step(node).is_some()
            && let Some(words) = menu::action_words(first_step(step), &[], PROMPT_LIMIT - 1)
        {
            prompt = words + "?";
        }
    }
    let prompt = if prompt == "Pay this cost?"
        && let Some(handle) = &ctx.about
    {
        // CR 708.2: the attacker is face down even to a payer who
        // may look at its card (CR 708.5).
        let name = if txn
            .resolve_handle(d.player, handle)
            .is_ok_and(|id| txn.is_face_down(id))
        {
            "Face-down permanent".into()
        } else {
            object_candidate_text(txn, d.player, handle, false)
        };
        prompt_with_name("Pay for", name).unwrap_or(prompt)
    } else {
        prompt
    };
    if show_instruction && ctx.detail.is_none() {
        ctx.detail = ctx.instruction.as_ref().map(|i| i.text.clone());
    }
    for (i, (c, l)) in d.candidates.iter().zip(&mut ctx.candidates).enumerate() {
        match c {
            Candidate::Flag { flag: Flag::Accept } => {
                l.priced = priced;
                l.text = yes.clone();
                l.mana = mana.clone();
            }
            Candidate::Flag {
                flag: Flag::Decline,
            } => l.text = no.clone(),
            Candidate::Action { .. } => l.mana = mana.clone(),
            Candidate::Object { .. } if matches!(&d.shape,Shape::Pick{slots,..} if slots.first().is_some_and(|s|s.allowed.contains(&(i as u32)))) => {
                l.verb = Some(yes.clone())
            }
            Candidate::CostOutcome { cost, .. } => {
                if let [color] = cost.colored.as_slice()
                    && let Ok(cost) =
                        txn.quote_resolution_hybrid_payment(d.player, HybridPayment::Mana(*color))
                {
                    l.text = "Pay".into();
                    l.mana = Some(cost);
                }
            }
            _ => {}
        }
    }
    (prompt, yes)
}

/// Whether the words of `verb` leave out whom its rule binds.
pub(super) fn is_combat_rule(verb: &Verb) -> bool {
    matches!(
        verb,
        Verb::InstallRule {
            rule: Rule::Combat { .. },
            ..
        }
    )
}
