//! Decisions whose outcome depends on the offered terms or the current instruction.
use super::nouns::{Noun, article, object_noun};
use super::*;
use mtg_contracts::{
    CastKeyword, CastOption, CostCardZone, CostTerm,
    kir::{
        Amount, ChoiceBy, CounterSelection, EntryChoiceSpec, EntryFace, FaceDownEntry,
        KeywordAction, PlayAction, PlayCost, PlayerExpr, Ref, SelectionZone, ZoneExpr,
    },
};
use replacement::{ReplacementAnswer, ReplacementChoice};

pub(super) fn zone(zone: Zone) -> &'static str {
    match zone {
        Zone::Hand { .. } => "Hand",
        Zone::Library { .. } => "Library",
        Zone::Graveyard { .. } => "Graveyard",
        Zone::Exile => "Exile",
        Zone::Command { .. } => "Command zone",
        Zone::Battlefield => "Battlefield",
        Zone::Stack => "Stack",
    }
}

/// Keep the existing primary type for compound filters and plural counts.
/// A subtype or union is safe only as a complete, singular description.
pub(super) fn noun(filter: &Pred, fallback: &str, single: bool) -> String {
    if single && let Some(types) = reveal_types(filter) {
        return types;
    }
    filter
        .0
        .iter()
        .find_map(|atom| match atom {
            Atom::Type { kind } => Some(kind_name(kind)),
            _ => None,
        })
        .unwrap_or(fallback)
        .to_owned()
}

pub(super) fn destination(to: &Destination) -> &'static str {
    use Destination::*;
    match to {
        OwnerHand => "Put into hand",
        OwnerLibraryTop => "Put on top of the library",
        OwnerLibraryBottom | OwnerLibraryBottomRandom => "Put on the bottom of the library",
        OwnerLibraryNth { depth: 2 } => "Put second from the top of the library",
        OwnerLibraryNth { depth: 3 } => "Put third from the top of the library",
        OwnerLibraryNth { depth: 4 } => "Put fourth from the top of the library",
        OwnerLibraryNth { depth: 5 } => "Put fifth from the top of the library",
        OwnerLibraryNth { depth: 6 } => "Put sixth from the top of the library",
        OwnerLibraryNth { depth: 7 } => "Put seventh from the top of the library",
        OwnerLibraryNth { .. } => "Put into the library",
        OwnerLibraryShuffled => "Shuffle into the library",
        OwnerGraveyard => "Put into the graveyard",
        OneTappedRestOwnerHand => "Put one into play tapped and the rest into hand",
        Battlefield { tapped: true, .. } => "Put into play tapped",
        Battlefield { .. } | BattlefieldWithEffects { .. } => "Put into play",
        ExileLinkedToSource { face_down: true } => "Exile face down",
        Exile { .. } | ExileUntilSourceLeaves | ExileLinkedToSource { .. } => "Exile",
    }
}

// KIR wraps a sequence around compound instructions and even some single actions.
// Only its unconditional first step describes the immediate decision.
fn first_step(mut node: &Node) -> &Node {
    while let Node::Seq(steps) = node {
        let Some(first) = steps.first() else { break };
        node = first;
    }
    node.unnamed()
}

/// CR 608.2c, 614.1a: where a pick is instructed to go: a search's own
/// destination, a verb's own pick, or a choice whose first unconditional
/// step moves exactly the chosen cards. Any other first step (a reveal, a
/// condition, another object) gives none, so no later step is guessed.
pub(super) fn movement(node: &Node) -> Option<&Destination> {
    if let Node::Choose { var, body, .. } = node {
        return match first_step(body).verb()? {
            Verb::Move { what, to } if moves_chosen(what, *var) => Some(to),
            _ => None,
        };
    }
    match first_step(node).verb()? {
        Verb::Search { search, .. } => Some(&search.to),
        Verb::Move { to, .. } => Some(to),
        _ => None,
    }
}

fn moves_chosen(what: &SetExpr, var: u32) -> bool {
    match what {
        SetExpr::Revealed {
            var: v,
            filter,
            except: None,
        } => *v == var && filter.0.is_empty(),
        SetExpr::Pool {
            pool: Ref::BoundVar { id },
        } => *id == var,
        _ => false,
    }
}

/// The body's one action; none when it has several steps, a condition or an option.
fn sole_action(mut node: &Node) -> Option<&Verb> {
    while let Node::Seq(steps) = node {
        let [only] = steps.as_slice() else {
            return None;
        };
        node = only;
    }
    node.verb()
}

/// CR 608.2c-d: what a choice's own action does to exactly the chosen
/// objects or players. Anything less certain gives none.
pub(super) fn fate(node: &Node) -> Option<VisiblePickFate> {
    let Node::Choose {
        var,
        chooser: ChoiceBy::Decision { .. },
        body,
        ..
    } = node
    else {
        return None;
    };
    if node.proliferate_choice() {
        return Some(VisiblePickFate::Proliferated);
    }
    if node.keeps_chosen() {
        return Some(VisiblePickFate::Kept);
    }
    let (what, fate) = match sole_action(body)? {
        // CR 701.34a: the players question nested in a proliferate.
        Verb::AddExistingCounters {
            players: Some(PlayerExpr::Is {
                who: Ref::BoundVar { id },
            }),
            ..
        } if id == var => return Some(VisiblePickFate::Proliferated),
        Verb::Untap { what } => (what, VisiblePickFate::Untapped),
        Verb::Tap { what } => (what, VisiblePickFate::Tapped),
        Verb::Destroy { what, .. } => (what, VisiblePickFate::Destroyed),
        _ => return None,
    };
    moves_chosen(what, *var).then_some(fate)
}

/// CR 608.2c: what a keeping choice's instruction does to what is not chosen.
pub(super) fn rest(node: &Node) -> Option<String> {
    Some(match node.rest_verb()? {
        Verb::Sacrifice { .. } => "The rest are sacrificed".into(),
        Verb::Destroy { .. } => "The rest are destroyed".into(),
        Verb::Move { to, .. } => format!("The rest: {}", destination(to)),
        _ => return None,
    })
}

/// CR 608.2c-d: "Untap up to 3 lands": how many of what your choice's own
/// action takes, when the filter has words and the whole question fits. The
/// words say "you" for the controller, so another player's choice has none.
pub(super) fn counted_action(node: &Node, min: u32, max: u32) -> Option<String> {
    let Node::Choose {
        var,
        chooser: ChoiceBy::Decision { player },
        domain:
            ChoiceDomain::Objects {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                ..
            },
        body,
    } = node
    else {
        return None;
    };
    let (action, what) = match first_step(body).verb()? {
        Verb::Untap { what } => ("Untap", what),
        Verb::Tap { what } => ("Tap", what),
        Verb::Destroy { what, .. } => ("Destroy", what),
        Verb::Sacrifice { what, .. } => ("Sacrifice", what),
        _ => return None,
    };
    if !player.is_you() || !moves_chosen(what, *var) {
        return None;
    }
    let noun = object_noun(filter, "permanent")?;
    Some(format!("{action} {}", noun.between(min, max)))
        .filter(|words| words.chars().count() <= PROMPT_LIMIT)
}

/// CR 601.2d, 608.2d: "Divide 4 damage", "Divide 4 +1/+1 counters": the total
/// and the one thing every share in `nodes` is.
pub(super) fn divided<'a>(
    nodes: impl IntoIterator<Item = &'a Node>,
    shape: &Shape<Viewer>,
) -> Option<String> {
    let Shape::Distribute { total, .. } = shape else {
        return None;
    };
    let shared = |amount: &Amount| {
        matches!(
            amount,
            Amount::Share { .. }
                | Amount::Var {
                    of: Ref::DividedShare { .. }
                }
        )
    };
    let mut kinds = vec![];
    for node in nodes {
        mtg_contracts::kir::visit_verbs(node, &mut |verb| match verb {
            Verb::Damage { hits, .. } if hits.iter().any(|hit| shared(&hit.amount)) => {
                kinds.push(Some("damage".to_owned()));
            }
            Verb::PutCounters { parts } => kinds.extend(
                (parts.iter().filter(|part| shared(&part.amount)))
                    .map(|part| Some(counter_name(&part.counter))),
            ),
            Verb::TransferCounters {
                counter, amount, ..
            } if shared(amount) => kinds.push(match counter {
                CounterSelection::Named(counter) => Some(counter_name(counter)),
                CounterSelection::Chosen { .. } => None,
            }),
            _ => {}
        });
    }
    kinds.dedup();
    let [Some(kind)] = kinds.as_slice() else {
        return None;
    };
    let plural = if *total == Quantity::from(1) { "" } else { "s" };
    Some(match kind.as_str() {
        "damage" => format!("Divide {total} damage"),
        kind => format!("Divide {total} {kind} counter{plural}"),
    })
    .filter(|words| words.chars().count() <= PROMPT_LIMIT)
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

/// The instruction takes its cards only from graveyards.
fn from_graveyard(node: Option<&Node>) -> bool {
    match node {
        Some(Node::Choose {
            domain:
                ChoiceDomain::Objects {
                    set: SetExpr::Matching { zone, .. },
                    ..
                },
            ..
        }) => matches!(zone, ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. }),
        Some(node) => matches!(
            node.verb(),
            Some(Verb::Search { search, .. }) if search.from == SelectionZone::Graveyard
        ),
        None => false,
    }
}

/// CR 601.2g-h: how many of a mana ability's picks may be objects the outer
/// payment still needs, where that limits them.
pub(super) fn outer_payment_limit(txn: &RulesTxn, frame: &Frame, shape: &Shape) -> Option<String> {
    let Shape::Pick { rules, .. } = shape else {
        return None;
    };
    let (Frame::ManaAbility { .. }, [JointRule::WeightAtLeast { min, .. }]) =
        (frame, rules.as_slice())
    else {
        return None;
    };
    let mut most = Quantity::zero();
    most.subtract(min);
    let cast = txn.underlying_mana_frame(frame).ok()?.announcement()?;
    let outer = if cast.origin.is_spell() {
        "spell"
    } else {
        "ability"
    };
    let one = if most == 1.into() { "one" } else { "ones" };
    Some(format!(
        "At most {most} may be {one} the {outer} still needs"
    ))
}

/// The one graveyard, hand or exile every offered card is in, as the player
/// who chooses reads it.
pub(super) fn one_place(txn: &RulesTxn, d: &Decision<Viewer>) -> Option<String> {
    let mut zones = d.candidates.iter().map(|row| {
        let Candidate::Object { object } = row else {
            return None;
        };
        let id = txn.resolve_handle(d.player, object).ok()?;
        Some(txn.current(id).ok()?.zone)
    });
    let first = zones.next()??;
    if !zones.all(|zone| zone == Some(first)) {
        return None;
    }
    let (owner, zone) = match first {
        Zone::Graveyard { owner } => (owner, "graveyard"),
        Zone::Hand { owner } => (owner, "hand"),
        Zone::Exile => return Some("exile".into()),
        _ => return None,
    };
    Some(if owner == d.player {
        format!("your {zone}")
    } else {
        format!("{}'s {zone}", player_name(owner))
    })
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
        Some(split) if split.pile_partition().is_some() => {
            return (
                "Choose cards for the first pile",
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
                Some(Verb::AddExistingCounters { .. })
            ) {
                return ("Choose players to proliferate", "Proliferate", "No players");
            }
            let prompt = if matches!(players, PlayerExpr::OpponentsOf { .. }) {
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
                    Some(Verb::AddExistingCounters { .. })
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
        Some(choice @ Node::Choose { .. }) => movement(choice),
        _ => effect.and_then(movement),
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
        Some(OwnerHand) if from_graveyard(effect) => (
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
                    listing: None,
                }),
            ..
        }) => match (ward, max == 1) {
            (false, true) => ("Choose a card to manifest", "Manifest", "Manifest none"),
            (false, false) => ("Choose cards to manifest", "Manifest", "Manifest none"),
            (true, true) => ("Choose a card to cloak", "Cloak", "Cloak none"),
            (true, false) => ("Choose cards to cloak", "Cloak", "Cloak none"),
        },
        Some(Battlefield { .. } | BattlefieldWithEffects { .. }) => {
            let land = max == 1
                && matches!(effect.and_then(Node::verb),Some(Verb::Search {search,..}) if search.filter.0.contains(&Atom::Type{kind:CardKind::Land}));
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
        Some(ExileLinkedToSource { face_down: true }) => (
            "Choose what to exile face down",
            "Exile face down",
            "Exile none",
        ),
        Some(Exile { .. } | ExileUntilSourceLeaves | ExileLinkedToSource { .. }) => {
            // CR 608.2d: the instructed player acts on their own objects,
            // even while another player's spell or ability is resolving.
            let prompt = match node {
                Some(Node::Choose {
                    chooser: ChoiceBy::Decision { player },
                    domain: ChoiceDomain::Objects { .. },
                    ..
                }) if player.is_target() || player.is_event_player() => match max {
                    1 => "Exile one of your permanents",
                    2 => "Exile 2 of your permanents",
                    _ => "Exile permanents you control",
                },
                _ => match effect.and_then(Node::verb) {
                    Some(Verb::Search { search, .. })
                        if search.from == SelectionZone::Graveyard =>
                    {
                        if max == 1 {
                            "Exile a card from your graveyard"
                        } else {
                            "Exile cards from your graveyard"
                        }
                    }
                    _ => "Choose what to exile",
                },
            };
            (prompt, "Exile", "Exile none")
        }
        Some(to) => (destination(to), "Move", "Move none"),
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
            Some(Verb::DesignateObjects { .. }) => ("Choose a creature", "Choose", "Choose none"),
            _ => ("Choose cards", "Choose", "Choose none"),
        },
    }
}

pub(super) fn tap_payment(txn: &RulesTxn) -> &'static str {
    let keywords = txn
        .top()
        .ok()
        .and_then(|e| payments::entry_tap_keywords(txn, e).ok())
        .unwrap_or_default();
    match (keywords.convoke, keywords.improvise, keywords.waterbend > 0) {
        (true, false, false) => "Convoke",
        (false, true, false) => "Improvise",
        (false, false, true) => "Waterbend",
        _ => "Tap",
    }
}

pub(super) fn chosen<C: PartialEq>(
    txn: &RulesTxn,
    action: &CostChoiceAction<C>,
    format_counter: impl Fn(&C) -> String,
) -> (String, &'static str, Option<&'static str>) {
    use CostChoiceAction::*;
    use mtg_view::CostZone;
    let frame = &txn.state.rules.frame;
    let spending = matches!(frame, Frame::SpendMana { .. });
    let cost = match frame {
        Frame::ChosenObjectCost { .. } | Frame::AdditionalCosts { .. } => {
            (txn.asked_term().ok()).and_then(|term| term.chosen_object().cloned())
        }
        Frame::ManaAbility { activation } => activation.ability.costs.chosen().cloned(),
        Frame::Kernel { .. } => match pending_node(txn) {
            Some(Node::IfPays { payment, .. } | Node::UnlessPays { payment, .. }) => {
                payment.chosen_object().cloned()
            }
            _ => None,
        },
        _ => None,
    };
    if let Some(cost) = cost.filter(|c| CostChoiceAction::<C>::from(c.action) == *action) {
        if cost.minimum_power.is_some() {
            let program = txn.top().ok().and_then(|e| txn.entry_activated(e).ok());
            if program.is_some_and(|p| p.keyword == Some(ActivationKeyword::Crew)) {
                return ("Tap creatures to crew".into(), "Crew", None);
            }
            return (object_cost_name(&cost), "Tap", None);
        }
        let count = match frame {
            Frame::ChosenObjectCost { .. } | Frame::ManaAbility { .. } => cost.fixed_count(),
            Frame::AdditionalCosts { .. } => None,
            _ => Some(1),
        };
        let (verb, _, _) = object_terms(&cost, count == Some(1));
        let mut prompt = object_cost_words(&cost, count);
        prompt.push_str(match action {
            ReturnToHand => " to hand",
            Exile {
                from: CostZone::Hand,
            } => " from hand",
            Exile {
                from: CostZone::Graveyard,
            } => " from graveyard",
            _ => "",
        });
        return (prompt, verb, None);
    }
    let (prompt, action) = match action {
        Tap => ("Tap a permanent", "Tap"),
        Discard => ("Discard a card", "Discard"),
        Exile { .. } if spending => ("Exile cards for delve", "Delve"),
        Exile {
            from: CostZone::Hand,
        } => ("Exile from hand", "Exile"),
        Exile {
            from: CostZone::Graveyard,
        } => ("Exile from graveyard", "Exile"),
        Exile {
            from: CostZone::Battlefield,
        } => ("Exile a permanent", "Exile"),
        Reveal => ("Reveal a card", "Reveal"),
        ReturnToHand => ("Return a permanent to hand", "Return"),
        Sacrifice => ("Sacrifice a permanent", "Sacrifice"),
        PlaceCounters { counter, amount } => {
            return (
                format!("Place {amount} {} counters", format_counter(counter)),
                "Place counters",
                Some("Place none"),
            );
        }
        RemoveCounters { counter, amount } => {
            let kind = counter
                .as_ref()
                .map_or(String::new(), |c| format!("{} ", format_counter(c)));
            return (
                if *amount == Quantity::from(1) {
                    format!("Remove {} {kind}counter", article(&kind))
                } else {
                    format!("Remove {amount} {kind}counters")
                },
                "Remove counters",
                Some("Remove none"),
            );
        }
    };
    (prompt.into(), action, spending.then_some("Use mana"))
}

fn request(frame: &Frame) -> Option<&ReplacementChoice> {
    let Frame::ReplacementOrder { order } = frame else {
        return None;
    };
    Some(&order.request.as_ref()?.choice)
}

/// CR 614.12c: an anchor-word option is labelled with its printed word.
pub(in crate::engine::decision_context) fn anchor_word(frame: &Frame, index: u8) -> Option<String> {
    if matches!(
        frame,
        Frame::ResolutionChoice {
            choice: ResolutionChoice::MergePlace,
            ..
        }
    ) {
        return merge::PLACES
            .get(usize::from(index))
            .map(|place| (*place).into());
    }
    let Some(ReplacementChoice::Entry {
        spec: EntryChoiceSpec::Anchor { options },
    }) = request(frame)
    else {
        return None;
    };
    options
        .get(usize::from(index))
        .map(|option| option.word.clone())
}

/// CR 614.12c: the printed line an anchor word marks, read from the card the
/// entrant enters as: its own, or the one it copies (CR 707.5). It names no
/// object, so the option stays a word and not a card.
pub(in crate::engine::decision_context) fn anchor_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    index: u8,
) -> Option<DecisionSource> {
    let frame = &txn.state.rules.frame;
    let Frame::ReplacementOrder { order } = frame else {
        return None;
    };
    let request = order.request.as_ref()?;
    let ReplacementChoice::Entry {
        spec: spec @ EntryChoiceSpec::Anchor { options },
    } = &request.choice
    else {
        return None;
    };
    entering(txn, viewer, frame)?;
    let holder = request.object()?;
    let copied = (order.answers.iter().rev())
        .filter(|answer| answer.request.object() == Some(holder))
        .find_map(|answer| match answer.chosen {
            ReplacementAnswer::EntryCopy { original } => original,
            _ => None,
        });
    let (card, definition) = match copied {
        Some(id) => {
            identified_candidate_object(txn, viewer, id)?;
            (id, txn.copiable_definition(id).ok()?)
        }
        None => (holder, txn.proposal_definition(holder, false).ok()?),
    };
    if definition.entry_choice() != Some(spec) {
        return None;
    }
    let ability = *options.get(usize::from(index))?.triggered.first()?;
    let kind = DecisionSourceKind::Triggered;
    let source = txn.described_face_source(viewer, card, Some(definition), kind, Some(ability))?;
    Some(DecisionSource {
        object: None,
        ..source
    })
}

/// CR 731.3b: the card a merged permanent's order lists at `index`. A
/// face-down one is unnamed but to the player who may look at it (CR 708.5).
pub(in crate::engine::decision_context) fn arranged_card(
    txn: &RulesTxn,
    viewer: PlayerId,
    index: u8,
) -> Option<String> {
    let Frame::ReplacementOrder { order } = &txn.state.rules.frame else {
        return None;
    };
    let request = order.request.as_ref()?;
    let ReplacementChoice::Arrange { cards, .. } = &request.choice else {
        return None;
    };
    let id = *cards.get(usize::from(index))?;
    let permanent = txn.current(request.object()?).ok()?;
    if permanent.face_down_component() == Some(id) && !txn.component_visible(viewer, permanent) {
        return Some("The face-down card".into());
    }
    Some(txn.physical_definition(id.card).ok()?.name.clone())
}

/// CR 731.3a-b: what a merged permanent's order is headed by: the spell or
/// ability moving it as `viewer` sees it, else where its cards go.
pub(super) fn arranging(txn: &RulesTxn, viewer: PlayerId, frame: &Frame) -> Option<String> {
    let Frame::ReplacementOrder { order } = frame else {
        return None;
    };
    let ReplacementChoice::Arrange { zone: to, .. } = &order.request.as_ref()?.choice else {
        return None;
    };
    let mover = || {
        let mut frame = txn.saved_frame(order.resume).ok()?;
        loop {
            let stack_id = match frame {
                Frame::ManaAbility { activation } => {
                    let source = txn.handle_for(viewer, activation.source).ok()?;
                    return Some(object_candidate_text(txn, viewer, &source, false));
                }
                Frame::Resolve { frame }
                | Frame::ResolutionPayment { frame, .. }
                | Frame::ResolutionChoice { frame, .. } => Some(frame.stack_id),
                _ => frame.announcement().map(|cast| cast.stack_id),
            };
            if let Some(id) = stack_id {
                let entry = txn.entry(id).ok()?;
                return source_name(txn, viewer, &entry_context(txn, viewer, entry));
            }
            frame = txn.saved_frame(frame.parent()?).ok()?;
        }
    };
    Some(mover().unwrap_or_else(|| zone(*to).into()))
}

/// CR 614.12, 707.5: what an entry question is headed by: the entering card
/// where it still is, only when it is face up and `viewer` may identify it.
pub(super) fn entering(txn: &RulesTxn, viewer: PlayerId, frame: &Frame) -> Option<String> {
    let Frame::ReplacementOrder { order } = frame else {
        return None;
    };
    let request = order.request.as_ref()?;
    let (ReplacementChoice::EntryCopy { .. }
    | ReplacementChoice::Entry { .. }
    | ReplacementChoice::EntryQuestion {
        question: kir::EntryQuestion::Give { .. },
    }) = &request.choice
    else {
        return None;
    };
    let id = request.object()?;
    let entrant = identified_candidate_object(txn, viewer, id)?;
    if entrant.face_down.is_some() || entrant.exiled_face_down.is_some() {
        return None;
    }
    let handle = txn.handle_for(viewer, id).ok()?;
    Some(object_candidate_text(txn, viewer, &handle, false))
}

/// CR 614.12a: what is given for the entry the question is about.
pub(super) fn entry_gift(frame: &Frame) -> Option<&ChosenObjectCost> {
    match request(frame)? {
        ReplacementChoice::EntryQuestion {
            question: kir::EntryQuestion::Give { cost, .. },
        } => Some(cost),
        _ => None,
    }
}

/// CR 702.140c: the question where the resolving spell merges, naming the
/// creature as `viewer` sees it.
pub(super) fn merging(txn: &RulesTxn, viewer: PlayerId, frame: &Frame) -> Option<String> {
    let Frame::ResolutionChoice {
        frame,
        choice: ResolutionChoice::MergePlace,
    } = frame
    else {
        return None;
    };
    let host = merge::merging(txn, frame).ok().flatten();
    let name = host
        .filter(|(_, host)| identified_candidate_object(txn, viewer, *host).is_some())
        .and_then(|(_, host)| txn.handle_for(viewer, host).ok())
        .map(|host| object_candidate_text(txn, viewer, &host, false));
    let asked = name.and_then(|name| {
        let short = name.split(',').next().unwrap_or_default();
        [name.as_str(), short]
            .map(|name| format!("Merge with {name}?"))
            .into_iter()
            .find(|prompt| prompt.chars().count() <= PROMPT_LIMIT)
    });
    Some(asked.unwrap_or_else(|| "Merge with this creature?".into()))
}

pub(super) fn replacement(frame: &Frame) -> (&'static str, &'static str) {
    use ReplacementChoice::*;
    match request(frame) {
        Some(Move { .. }) => ("Where should it go?", "Move"),
        Some(Entry { spec }) => (
            match spec {
                EntryChoiceSpec::Color { .. } => "Choose a colour",
                EntryChoiceSpec::CreatureType => "Choose a creature type",
                EntryChoiceSpec::Player { opponent: true } => "Choose an opponent",
                EntryChoiceSpec::Player { .. } => "Choose a player",
                EntryChoiceSpec::Anchor { .. } => "Choose one",
            },
            "Choose",
        ),
        // CR 731.3b: elsewhere the order is one of timestamps, with no top.
        Some(Arrange { zone, .. }) => (
            match zone {
                Zone::Library { .. } | Zone::Graveyard { .. } => "Order them, top card first",
                _ => "Order them",
            },
            "Set order",
        ),
        Some(EntryCopy { .. }) => ("Choose what to copy", "Copy"),
        // CR 616.1: regeneration or a shield counter replaces the destroy.
        Some(Destroy { .. }) => ("Which effect replaces the destroy?", "Apply"),
        // CR 614.1a: each of them is a "you may".
        Some(Order { optional: true, .. }) => ("Replace this event?", "Apply"),
        _ => ("Which effect applies first?", "Apply"),
    }
}

/// The printed keyword that opens the zone of a cast offer.
pub(in crate::engine::decision_context) fn cast_route(
    offer: &casting::CastOfferRoute<'_>,
) -> Option<&'static str> {
    if offer.aftermath {
        return Some("Aftermath");
    }
    // CR 702.143a: foretelling is the hand action; the later cast is an
    // ordinary cast for the foretell cost.
    (offer.keyword)
        .filter(|keyword| *keyword != CastKeyword::Foretell)
        .map(|keyword| keyword.label(false))
}

/// What a cast offer says it takes beside mana. Retrace and escape name it by
/// their own word.
pub(in crate::engine::decision_context) fn offered_terms(
    offer: &casting::CastOfferRoute<'_>,
) -> Vec<String> {
    use CastKeyword::{Escape, Retrace};
    if matches!(offer.keyword, Some(Retrace | Escape)) {
        return vec![];
    }
    term_words(&offer.terms).unwrap_or_default()
}

/// CR 601.2b: the mana shows beside the label, so name what else it takes.
pub(in crate::engine) fn cost_name(option: &CastOption) -> Option<String> {
    let mut words = term_words(&option.fixed_terms())?;
    let symbols = announced_symbols(option).map_or_else(String::new, |mana| format!(" {mana}"));
    if !option.label.is_empty() {
        return Some(if words.is_empty() {
            format!("{}{symbols}", option.label)
        } else {
            format!("{}{symbols} — {}", option.label, words.join(", "))
        });
    }
    if words.is_empty() && option.mana_only().is_some() {
        return Some(format!("Pay{symbols}"));
    }
    if !symbols.is_empty() {
        words.insert(0, format!("Pay{symbols}"));
    }
    let (_, rest) = words.split_first_mut()?;
    for word in rest {
        word.get_mut(..1)?.make_ascii_lowercase();
    }
    Some(words.join(", "))
}

/// The whole mana of an option with an X or a hybrid symbol, as printed. Any
/// other shows its [`plain_mana`] beside its name.
fn announced_symbols(option: &CastOption) -> Option<String> {
    let mana = option.mana.as_ref().filter(|_| option.announces_mana())?;
    let generic = ManaCost {
        generic: mana.generic.clone(),
        colored: vec![],
    };
    let colored = ManaCost {
        generic: Quantity::zero(),
        colored: mana.colored.clone(),
    };
    let x = "{X}".repeat(usize::from(option.x));
    let hybrid = hybrid_symbols(&option.hybrid);
    Some(x + &mana_symbols(&generic) + &hybrid + &mana_symbols(&colored))
}

/// The mana of an option that says all of it.
pub(in crate::engine) fn plain_mana(option: &CastOption) -> Option<ManaCost> {
    option.mana.clone().filter(|_| !option.announces_mana())
}

/// CR 601.2b, 601.2f: `cost_name`, with what the option takes off the price.
pub(in crate::engine) fn option_offer(option: &CastOption) -> Option<String> {
    let name = cost_name(option)?;
    Some(match option.less.map(less_words) {
        Some(less) => format!("{name} ({less})"),
        None => name,
    })
}

/// `prompt`, with what the objects it asks for take off the price.
pub(super) fn with_less(txn: &RulesTxn, prompt: String) -> String {
    let less = || {
        let slot = optional_costs::open_pick(txn, txn.top().ok()?).ok()??;
        slot.option.less.map(less_words)
    };
    match less() {
        Some(less) => format!("{prompt} ({less})"),
        None => prompt,
    }
}

fn less_words(less: mtg_contracts::PaidReduction) -> String {
    use mtg_contracts::PaidReduction;
    match less {
        PaidReduction::Each(amount) => format!("{{{amount}}} less for each"),
        PaidReduction::ManaValue => "less its mana value".into(),
        PaidReduction::Power => "less its power".into(),
    }
}

/// CR 601.2f: nonmana terms in payment text order, each usable as a separate label.
pub(in crate::engine::decision_context) fn term_words(terms: &[CostTerm]) -> Option<Vec<String>> {
    use mtg_contracts::ObjectCost;
    let mut words = Vec::new();
    for term in terms {
        words.push(match term {
            CostTerm::Mana { .. } => continue,
            CostTerm::PayLife { amount } => format!("Pay {amount} life"),
            CostTerm::PlaceCounters {
                counter: CounterKind::MinusOneMinusOne,
                amount,
                ..
            } => format!("Blight {amount}"),
            CostTerm::PlaceCounters {
                counter, amount, ..
            } => format!("Place {amount} {} counters", counter_name(counter)),
            CostTerm::Object {
                cost: ObjectCost::Chosen(chosen),
            } => object_cost_name(chosen),
            // Never show a partial cost for an unsupported activation term.
            _ => return None,
        });
    }
    Some(words)
}

/// CR 400.2, 601.2h: describe the actual payment subjects only as this seat sees them.
pub(in crate::engine::decision_context) fn payment_order(
    txn: &RulesTxn,
    viewer: PlayerId,
    order: &[u8],
) -> Option<String> {
    let terms = activation_payment::payment_terms(txn)?;
    let name = |id| {
        txn.handle_for(viewer, id)
            .map(|handle| object_candidate_text(txn, viewer, &handle, false))
            .unwrap_or_else(|_| "a card".into())
    };
    let counters = |amount: &Quantity, kind: &CounterKind| {
        let plural = if *amount == Quantity::from(1) {
            ""
        } else {
            "s"
        };
        format!("{amount} {} counter{plural}", counter_name(kind))
    };
    let mut labels = Vec::new();
    for &index in order {
        let bound = terms.get(usize::from(index))?;
        let source = || name(bound.source);
        // Equal names share a count, in first-seen order. Only a token's name
        // takes a plural.
        let chosen = || {
            let mut groups: Vec<(String, ObjectId, usize)> = vec![];
            for &id in &bound.selected {
                let name = name(id);
                match groups.iter_mut().find(|group| group.0 == name) {
                    Some(group) => group.2 += 1,
                    None => groups.push((name, id, 1)),
                }
            }
            let words = groups.into_iter().map(|(name, id, count)| {
                if count == 1 {
                    name
                } else if identified_candidate_object(txn, viewer, id).is_none() {
                    format!("{count} cards")
                } else if name.ends_with(" Token") {
                    format!("{count} {name}s")
                } else {
                    format!("{count} {name}")
                }
            });
            super::menu::and_list(&words.collect::<Vec<_>>())
        };
        let mut label = match &bound.term {
            CostTerm::Mana { .. } => return None,
            CostTerm::TapSource => format!("Tap {}", source()),
            CostTerm::Object { cost } => {
                let (action, objects) = match cost {
                    ObjectCost::Source { action } => (*action, source()),
                    ObjectCost::Chosen(cost) => (cost.action, chosen()),
                };
                format!("{} {objects}", object_action(action).0)
            }
            CostTerm::RemovePlayerCounters { amount, .. } => format!("Pay {amount} energy"),
            CostTerm::PayLife { amount } => format!("Pay {amount} life"),
            CostTerm::RemoveSourceCounters { cost } => format!(
                "Remove {} from {}",
                counters(cost.amount.fixed()?, &cost.kind),
                source()
            ),
            CostTerm::RemoveChosenCounters {
                counter, amount, ..
            } => format!(
                "Remove {} from {}",
                counters(amount, counter.as_ref().or(bound.counter.as_ref())?),
                chosen()
            ),
            CostTerm::PlaceCounters {
                subject,
                counter,
                amount,
            } => {
                let object = match subject {
                    CounterPlacementSubject::Source => source(),
                    CounterPlacementSubject::Chosen { .. } => chosen(),
                };
                format!("Put {} on {object}", counters(amount, counter))
            }
            CostTerm::Loyalty { change } => {
                format!(
                    "Change loyalty on {} by {}",
                    source(),
                    super::menu::loyalty(change)
                )
            }
        };
        if !labels.is_empty() {
            label.get_mut(..1)?.make_ascii_lowercase();
        }
        labels.push(label);
    }
    Some(labels.join(", then "))
}

/// CR 701.21a: "Sacrifice another permanent", "Sacrifice 2 other creatures".
/// "Another" is the caller's, or the filter's own exclusion of its source.
pub(super) fn sacrifice(n: u32, filter: Option<&Pred>, another: bool) -> String {
    let noun = filter.map_or_else(
        || Noun::plain("permanent"),
        |p| {
            object_noun(p, "permanent")
                .unwrap_or_else(|| Noun::plain(&noun(p, "permanent", n == 1)))
        },
    );
    format!("Sacrifice {}", noun.counted(Some(n), another))
}

fn object_prompt(verb: &str, n: u32, item: &str, another: bool) -> String {
    if n == 1 {
        return format!("{verb} {}", Noun::plain(item).one(another));
    }
    let other = if another { "other " } else { "" };
    counted(verb, n, &format!("{other}{item}"))
}

/// CR 601.2h: a chosen cost's verb and objects with every condition
/// ("Exile a blue card"), or its plain noun when a condition has no words.
/// A count is `None` until X is announced (CR 107.3a).
pub(super) fn object_cost_words(cost: &ChosenObjectCost, count: Option<u32>) -> String {
    let words = Detail::ALL.map(|detail| object_cost_detail(cost, count, detail));
    let fits = |words: &&String| words.chars().count() <= PROMPT_LIMIT;
    words.iter().find(fits).unwrap_or(&words[0]).clone()
}

/// How much a tap cost says of what may pay it, longest first; every other
/// cost says the same in each.
#[derive(Clone, Copy, PartialEq)]
enum Detail {
    Controlled,
    Untapped,
    Bare,
}

impl Detail {
    const ALL: [Self; 3] = [Self::Controlled, Self::Untapped, Self::Bare];
}

fn object_cost_detail(cost: &ChosenObjectCost, count: Option<u32>, detail: Detail) -> String {
    let (verb, _, item) = object_terms(cost, count == Some(1));
    let base = if cost.action.takes_permanents() {
        "permanent"
    } else {
        "card"
    };
    let words = |filter: &Pred, item: &str| {
        let noun = object_noun(filter, base).unwrap_or_else(|| Noun::plain(item));
        let what = match count {
            None if cost.picked_count() => match cost.count {
                CostQuantity::UpTo(most) => noun.between(0, most),
                _ => {
                    let other = if cost.another { "other " } else { "" };
                    format!("any number of {other}{}", noun.plural())
                }
            },
            _ => noun.counted(count, cost.another),
        };
        let at_random = if cost.random { " at random" } else { "" };
        format!("{verb} {what}{at_random}")
    };
    if cost.action != ChosenCostAction::Tap || detail == Detail::Bare {
        return words(&cost.filter, &item);
    }
    // CR 107.5, 701.26a: only an untapped permanent its payer controls.
    let mut filter = cost.filter.clone();
    filter.0.insert(0, Atom::Untapped);
    let untapped = words(&filter, &format!("untapped {item}"));
    match detail {
        Detail::Controlled => format!("{untapped} you control"),
        _ => untapped,
    }
}

fn object_cost_name(cost: &ChosenObjectCost) -> String {
    if let Some(power) = cost.minimum_power {
        let other = if cost.another { "other " } else { "" };
        return format!("Tap {other}creatures with total power {power} or greater");
    }
    object_cost_words(cost, cost.fixed_count())
}

pub(in crate::engine::decision_context) fn mode(txn: &RulesTxn, indices: &[u8]) -> CandidateLabel {
    let label = |text| CandidateLabel {
        text,
        ..Default::default()
    };
    let Ok(entry) = txn.top() else {
        return label("Mode".into());
    };
    let Ok(Some(declaration)) = txn.modal_declaration(entry) else {
        return label("Mode".into());
    };
    if indices.is_empty() {
        return label("No modes".into());
    }
    if indices.len() == declaration.labels.len()
        && let Some(mtg_contracts::ModeCost::All { terms }) = &declaration.mode_cost
    {
        let mut row = label("Entwine".into());
        match terms.as_slice() {
            [CostTerm::Mana { cost }] => row.mana = Some(cost.clone()),
            [term] if let Some(cost) = term.chosen_object() => {
                row.text = format!("Entwine — {}", object_cost_name(cost));
            }
            _ => {}
        }
        return row;
    }
    label(
        indices
            .iter()
            .map(|&i| declaration.labels[i as usize].as_str())
            .collect::<Vec<_>>()
            .join(" + "),
    )
}

pub(super) fn escalate(txn: &RulesTxn) -> Option<String> {
    let modal = txn.modal_declaration(txn.top().ok()?).ok()??;
    let mtg_contracts::ModeCost::EachBeyondFirst { terms } = modal.mode_cost.as_ref()? else {
        return None;
    };
    let fee = match terms.as_slice() {
        [CostTerm::Mana { cost }] => {
            let mut symbols = String::new();
            if cost.generic != Quantity::zero() || cost.colored.is_empty() {
                symbols.push_str(&format!("{{{}}}", cost.generic));
            }
            for symbol in &cost.colored {
                symbols.push_str(&format!("{{{symbol:?}}}"));
            }
            format!("Pay {symbols}")
        }
        [term] => object_cost_name(term.chosen_object()?),
        _ => return None,
    };
    Some(format!("Escalate — {fee} for each mode beyond the first."))
}

fn object_action(action: ChosenCostAction) -> (&'static str, &'static str) {
    match action {
        ChosenCostAction::Discard => ("Discard", "Skip discard"),
        ChosenCostAction::Sacrifice => ("Sacrifice", "Skip sacrifice"),
        ChosenCostAction::Exile { .. } => ("Exile", "Skip exile"),
        ChosenCostAction::Reveal => ("Reveal", "Keep private"),
        ChosenCostAction::ReturnToHand => ("Return", "Leave in play"),
        ChosenCostAction::Tap => ("Tap", "Skip tapping"),
    }
}

fn object_terms(cost: &ChosenObjectCost, single: bool) -> (&'static str, &'static str, String) {
    let (verb, skip) = object_action(cost.action);
    let item = noun(
        &cost.filter,
        if cost.action.takes_permanents() {
            "permanent"
        } else {
            "card"
        },
        single,
    );
    (verb, skip, item)
}

pub(super) fn reveal_types(filter: &Pred) -> Option<String> {
    match filter.0.as_slice() {
        [Atom::Type { kind }] => Some(kind_name(kind).into()),
        [Atom::Subtype { subtype }] => Some(subtype.clone()),
        [Atom::AnyOf { alternatives }] if !alternatives.is_empty() => Some(
            alternatives
                .iter()
                .map(reveal_types)
                .collect::<Option<Vec<_>>>()?
                .join(" or "),
        ),
        _ => None,
    }
}

type Offer = (String, String, String);
fn offer(prompt: &str, yes: &str, no: &str) -> Offer {
    (prompt.into(), yes.into(), no.into())
}

fn entry(
    choice: battlefield_entry::EntryChoice,
    tapped: bool,
    d: &Decision<Viewer>,
    ctx: &mut DecisionContext,
) -> Offer {
    use battlefield_entry::EntryChoice::*;
    match choice {
        Life(n) if tapped => offer(
            "Still enters tapped",
            &format!("Pay {n} life"),
            "Pay nothing",
        ),
        Life(n) => offer(
            &format!("Pay {n} life to enter untapped?"),
            &format!("Pay {n} life"),
            "Enter tapped",
        ),
        Reveal(_) if matches!(&d.shape,Shape::Pick{slots,..} if slots.first().is_some_and(|s|s.allowed.len()==1)) => {
            offer("No card to reveal", "Reveal", "Enter tapped")
        }
        Reveal(_) if tapped => offer("Still enters tapped", "Reveal", "Keep private"),
        Reveal(filter) => {
            let types = reveal_types(&filter).unwrap_or_else(|| "a qualifying card".into());
            ctx.detail = Some(format!("Reveal {types} from your hand to enter untapped."));
            let prompt = format!("Reveal {types} → untapped");
            offer(
                if prompt.chars().count() <= 36 {
                    &prompt
                } else {
                    "Reveal → enter untapped"
                },
                "Reveal",
                "Enter tapped",
            )
        }
    }
}

/// The specific words for a step's action, or `None` when it has none.
pub(super) fn action_words(step: &Node) -> Option<Selection> {
    use Verb::*;
    // Choosing which kind to move is part of the same transfer.
    let step = match step {
        Node::Choose {
            domain:
                ChoiceDomain::Value {
                    kind: mtg_contracts::kir::ValueDomain::CounterKind,
                },
            body,
            ..
        } if matches!(body.verb(), Some(TransferCounters { .. })) => body.as_ref(),
        _ => step,
    };
    let move_words = |to| ("Move the card?", destination(to), "Skip move");
    Some(match step.verb() {
        Some(Draw { amount, .. }) if amount.as_fixed() == Some(&Quantity::from(1i64)) => {
            ("Draw a card?", "Draw", "Skip draw")
        }
        Some(Draw { .. }) => ("Draw cards?", "Draw", "Skip draw"),
        Some(Search { search, .. }) if search.from.is_library() => {
            ("Search your library?", "Search", "Skip search")
        }
        Some(Search { search, .. }) => move_words(&search.to),
        Some(Discard { .. }) => ("Discard?", "Discard", "Skip discard"),
        Some(Sacrifice {
            what: SetExpr::One { .. },
            ..
        }) => ("Sacrifice it?", "Sacrifice", "Skip sacrifice"),
        Some(Sacrifice { .. }) => ("Sacrifice a permanent?", "Sacrifice", "Skip sacrifice"),
        Some(Untap { .. }) => ("Untap?", "Untap", "Leave tapped"),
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
        Some(ChangeFace { .. }) => ("Change faces?", "Change face", "Keep this face"),
        _ if step.proliferate_choice() => ("Proliferate?", "Proliferate", "Skip proliferate"),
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

fn play_offer(
    txn: &RulesTxn,
    task: &kir::Task,
    d: &Decision<Viewer>,
    ctx: &mut DecisionContext,
    action: PlayAction,
    any_number: bool,
) -> Offer {
    // CR 305.1: a mixed offer is a choice of plays, and an offer of spells
    // alone a choice of casts. With nothing to offer, the step names it.
    let actions: Vec<_> = d
        .candidates
        .iter()
        .zip(&ctx.candidates)
        .filter_map(|(row, label)| {
            let Candidate::Action { action } = row else {
                return None;
            };
            Some((action, &label.text))
        })
        .collect();
    let cast = if actions.is_empty() {
        action == PlayAction::Cast
    } else {
        actions.iter().all(|(action, _)| {
            matches!(
                action,
                Action::Cast { .. } | Action::CastBackFace { .. } | Action::CastFused { .. }
            )
        })
    };
    let (verb, decline) = match (cast, any_number) {
        (false, true) => ("Play", "Stop playing"),
        (false, false) => ("Play", "Don't play"),
        (true, true) => ("Cast", "Stop casting"),
        (true, false) => ("Cast", "Don't cast"),
    };
    let prompt = match actions.as_slice() {
        [(_, text)] => format!("{text}?"),
        [] if let Some(handle) = task
            .sole_play_card()
            // With nothing to offer, only a face-down card is worth naming.
            .filter(|id| txn.current(*id).is_ok_and(|o| o.exiled_face_down.is_some()))
            .and_then(|id| txn.handle_for(d.player, id).ok()) =>
        {
            format!(
                "{verb} {}?",
                object_candidate_text(txn, d.player, &handle, false)
            )
        }
        _ => format!("{verb} a card?"),
    };
    if prompt.chars().count() > 36 {
        // Keep the named question in preference to the printed instruction.
        ctx.detail = Some(prompt);
        let short = match actions.as_slice() {
            [
                (
                    Action::Cast { card }
                    | Action::CastBackFace { card }
                    | Action::CastFused { card }
                    | Action::PlayLand { object: card }
                    | Action::PlayLandBackFace { object: card },
                    text,
                ),
            ] if offered_owner(txn, d.player, card).is_some() => {
                // The verb and possessive (Seat N, a u8) fit whole in the
                // first 34 characters. Only the card name loses its tail.
                format!("{text:.34}…?")
            }
            _ => format!("{verb} this card?"),
        };
        return offer(&short, verb, decline);
    }
    offer(&prompt, verb, decline)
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
    let words = match step.verb()? {
        Verb::Draw { .. } => return Some(draw()),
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
        } if player == payer => sacrifice(count.as_fixed()?.to_u32()?, Some(filter), false),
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
fn performed_by(chooser: &PlayerExpr, step: &Node) -> bool {
    use Verb::*;
    let verb = match step {
        Node::Do(verb) => verb,
        Node::Choose {
            chooser: ChoiceBy::Decision { player },
            ..
        } => return player == chooser,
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
        | Search { player, .. }
        | Shuffle { player }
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
        return Some(object_prompt("Create", n, subtype, false));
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
) -> Option<String> {
    if let Some((_, yes, no)) = payment_offer(task, node) {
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
fn steps(node: &Node) -> Vec<&Node> {
    match node {
        Node::Seq(nested) => nested.iter().flat_map(steps).collect(),
        _ => vec![node.unnamed()],
    }
}

/// The steps to name: the shuffle that ends a search is part of it.
fn printed_steps<'a>(steps: impl IntoIterator<Item = &'a Node>) -> Vec<&'a Node> {
    let mut steps: Vec<_> = steps.into_iter().collect();
    steps.dedup_by(|next, prior| {
        matches!(prior.verb(), Some(Verb::Search { .. }))
            && matches!(next.verb(), Some(Verb::Shuffle { .. }))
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
            prompt: prompt.into(),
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

fn uncapitalized(words: &str) -> String {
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
        _ => step_words(node),
    };
    let decline = task.on_decline(txn);
    let several = words.as_ref().is_some_and(|words| words.several);
    let no = match (optional_step(node).and_then(Node::verb), decline) {
        (_, None) if several => None,
        (Some(Verb::Move { what, .. }), None) => {
            super::decline::unmoved(txn, task, what).map(str::to_owned)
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

fn optional_step(node: &Node) -> Option<&Node> {
    match node {
        Node::Optional { node, .. }
        | Node::Choose {
            chooser: ChoiceBy::Each { .. },
            domain: ChoiceDomain::Players { .. },
            body: node,
            ..
        } => Some(first_step(node)),
        _ => None,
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
    let step = optional_step(node)?;
    // Two joined steps may each mean another object.
    let verb = step
        .verb()
        .filter(|_| action_words(step).is_some_and(|words| words.0 == prompt))?;
    if let Verb::Move { what, .. } = verb {
        // Two joined moves can share these words.
        if matches!(node, Node::Optional { node, .. } if !moves_one(node)) {
            return None;
        }
        let id = match what {
            SetExpr::Revealed {
                var,
                filter,
                except: None,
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
        return prompt_with_name("Move", object_candidate_text(txn, viewer, &handle, false));
    }
    // CR 115.1, 400.7: the pronoun names the verb's own announced
    // operand, never a host or another target of the same instruction.
    let stem = prompt.strip_suffix(" it?")?;
    let target_slot = |set: &SetExpr| match set {
        SetExpr::One {
            object: Ref::Target { slot },
        } => Some(*slot),
        SetExpr::Targets { slots } if slots.len() == 1 => Some(slots[0]),
        _ => None,
    };
    let slot = match verb {
        Verb::Destroy { what, .. } => target_slot(what)?,
        Verb::PutCounters { .. } => target_slot(&verb.sole_counter_part()?.on)?,
        Verb::Attach {
            what: Ref::Target { slot },
            ..
        } => *slot,
        _ => return None,
    } as usize;
    let frame = txn.kernel_root().ok()?;
    let entry = txn.entry(frame.stack_id).ok()?;
    if frame.legal_targets.get(slot) != Some(&true)
        || (txn
            .program_for(entry)
            .ok()?
            .variable_target_count()
            .is_some()
            && entry.targets.len() != 1)
    {
        return None;
    }
    let id = *txn.bound_object_target(entry, slot)?;
    if entry.source == Some(id)
        || identified_candidate_object(txn, viewer, id)?.zone != Zone::Battlefield
    {
        return None;
    }
    let handle = txn.handle_for(viewer, id).ok()?;
    prompt_with_name(stem, object_candidate_text(txn, viewer, &handle, false))
}

/// Whether every move in `node` is of one card: a later move may only take
/// what the first one moved ("exile it, then return it").
fn moves_one(node: &Node) -> bool {
    let steps = steps(node);
    let is_move =
        |step: &&&Node| matches!(step.verb(), Some(Verb::Move { .. } | Verb::Search { .. }));
    let again = |step: &&Node| {
        matches!(
            step.verb(),
            Some(Verb::Move {
                what: SetExpr::Past { .. },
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
        Node::UnlessPays { payer, .. } | Node::IfPays { payer, .. } => payer,
        _ => return None,
    };
    let id = task.decision_object(txn, player)?;
    let current = txn.current(id).ok()?;
    if current.zone != Zone::Battlefield || !txn.visible_to(viewer, current) {
        return None;
    }
    txn.handle_for(viewer, id).ok()
}

fn payment_offer(task: &kir::Task, node: &Node) -> Option<Offer> {
    let payment = match node {
        node if node.payer_chooses_x() => {
            return Some(offer("Pay X?", "Choose X", "Don't pay"));
        }
        Node::IfPays { payment, .. } | Node::UnlessPays { payment, .. } => payment,
        _ => return None,
    };
    let object = payment.chosen_object();
    let (action, verb, skip) = if let Some(cost) = object {
        let (verb, skip) = object_action(cost.action);
        (Some(object_cost_name(cost)), verb, skip)
    } else if let Some(n) = task.scalar_payment() {
        let action = match payment {
            CostTerm::RemovePlayerCounters { counter, .. } => {
                format!("Pay {n} {}", format!("{counter:?}").to_lowercase())
            }
            _ => format!("Pay {n} life"),
        };
        (Some(action), "Pay", "Pay nothing")
    } else {
        (None, "Pay", "Don't pay")
    };
    let alternative = if let Node::UnlessPays { payer, node, .. } = node {
        // CR 702.21a, 118.12a: keep the consequence even when the full
        // payment only fits in the instruction detail.
        if matches!(first_step(node).verb(), Some(Verb::Counter { .. })) {
            let prompt = action
                .map(|cost| format!("{cost} to avoid the counter?"))
                .filter(|s| s.chars().count() <= 36)
                .unwrap_or_else(|| format!("{verb} to avoid the counter?"));
            return Some(offer(&prompt, verb, "Allow counter"));
        }
        unless_decline(payer, node)
    } else {
        None
    };
    let (prompt, decline) = alternative.unwrap_or_else(|| ("Pay this cost?", skip.into()));
    let Some(cost) = action else {
        return Some((prompt.into(), verb.into(), decline));
    };
    let prompt = format!("{cost}?");
    let commit = if object.is_some() { verb.into() } else { cost };
    Some((prompt, commit, decline))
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
                node.and_then(movement),
                Some(
                    Destination::Battlefield { tapped: true, .. }
                        | Destination::OneTappedRestOwnerHand
                )
            );
        entry(choice, tapped, d, ctx)
    } else {
        match frame {
            Frame::RevealAsDrawn { .. } => offer("Reveal for miracle?", "Reveal", "Keep private"),
            Frame::ResolutionPayment { payment, .. } => {
                show_instruction = true;
                mana = Some(payment.cost.clone());
                if let Ok(Frame::Kernel { task }) = txn.saved_frame(payment.resume)
                    && let Ok((node, _)) = txn.node_at(task)
                    && let Some(offer) = payment_offer(task, node)
                {
                    if node.payer_chooses_x() {
                        mana = None;
                    }
                    ctx.about = question_subject(txn, d.player, task, node);
                    offer
                } else {
                    offer("Pay this cost?", "Pay", "Don't pay")
                }
            }
            Frame::Kernel { task } if let Some(node) = node => {
                ctx.about = question_subject(txn, d.player, task, node);
                show_instruction = task.candidate(node).is_none();
                if let Some(Verb::Play {
                    action,
                    cost,
                    any_number,
                    ..
                }) = node.verb()
                {
                    if let PlayCost::Alternative { mana: cost } = cost {
                        mana = Some(cost.clone());
                    }
                    play_offer(txn, task, d, ctx, *action, *any_number)
                } else {
                    let (words, decline) = optional_words(txn, task, node);
                    if let (Some((prompt, yes)), Some(no)) = (words, &decline) {
                        let prompt = if prompt.chars().count() > 36 {
                            use_source(txn, d.player, ctx).0
                        } else {
                            named_prompt(txn, d.player, task, node, &prompt).unwrap_or(prompt)
                        };
                        (prompt, yes, no.clone())
                    } else {
                        let (prompt, yes, no) = payment_offer(task, node)
                            .unwrap_or_else(|| use_source(txn, d.player, ctx));
                        (prompt, yes, decline.unwrap_or(no))
                    }
                }
            }
            _ => match request(frame) {
                Some(ReplacementChoice::EntryQuestion {
                    question: kir::EntryQuestion::Pay { .. },
                }) => offer("Pay life as the token enters?", "Pay life", "Don't pay"),
                Some(ReplacementChoice::EntryQuestion {
                    question: kir::EntryQuestion::Give { cost, .. },
                }) => {
                    let (verb, skip) = object_action(cost.action);
                    offer(&format!("{}?", object_cost_name(cost)), verb, skip)
                }
                _ => offer("Reveal a qualifying card?", "Reveal", "Keep private"),
            },
        }
    };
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

/// The same ordered choices and output quotes as the mana window, including costs and riders.
pub(super) fn mana_abilities(txn: &RulesTxn, d: &Decision<Viewer>, ctx: &mut DecisionContext) {
    let Frame::ManaSourceChoice { source, .. } = txn.state.rules.frame else {
        return;
    };
    let choices = txn.mana_options(d.player, source, None);
    if choices.len() != d.candidates.len() {
        return;
    }
    let identities = txn
        .mana_option_identities(d.player, source)
        .unwrap_or_default();
    for (((candidate, label), option), identity) in d
        .candidates
        .iter()
        .zip(&mut ctx.candidates)
        .zip(choices)
        .zip(
            identities
                .into_iter()
                .map(Some)
                .chain(std::iter::repeat(None)),
        )
    {
        let slot = match identity {
            Some(ManaAbilityIdentity::Printed { index }) => {
                Some(crate::engine::mana_permanents::ManaSlot::Printed(index))
            }
            Some(ManaAbilityIdentity::Granted { grant }) => {
                Some(crate::engine::mana_permanents::ManaSlot::Granted(grant))
            }
            Some(ManaAbilityIdentity::Intrinsic { .. }) | None => None,
        };
        let extras = slot
            .and_then(|slot| txn.mana_ability_at(source, slot).ok())
            .map(|ability| mana_ability_extras(&ability))
            .unwrap_or_default();
        let symbols = option
            .outputs
            .iter()
            .map(|colors| {
                colors
                    .iter()
                    .map(|c| format!("{{{c:?}}}"))
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        // CR 605.2: a quoted empty bundle produces nothing. No quote
        // at all can instead mean a choice still has to be made.
        let mut parts = vec![match symbols.as_slice() {
            [] => "Choose mana".into(),
            bundles if bundles.iter().all(String::is_empty) => "Adds no mana".into(),
            bundles => format!("Add {}", bundles.join(" or ")),
        }];
        if let Some(cost) = option.cost {
            label.mana = Some(cost);
            parts.push("Pay".into());
        }
        if !option.hybrid.is_empty() {
            parts.push(format!("Pay {}", hybrid_symbols(&option.hybrid)));
        }
        let mut extras = Some(extras);
        for effect in option.effects {
            if matches!(
                effect,
                ManaEffect::RemoveCounters | ManaEffect::Energy { .. } | ManaEffect::Other
            ) {
                // Every other cost and rider, said once.
                parts.extend(extras.take().into_iter().flatten());
                continue;
            }
            parts.push(match effect {
                ManaEffect::Damage { amount: Some(n) } => format!("Take {n} damage"),
                ManaEffect::Damage { .. } => "Take damage".into(),
                ManaEffect::Life { amount: Some(n) } => format!("Lose {n} life"),
                ManaEffect::Life { .. } => "Lose life".into(),
                ManaEffect::Sacrifice { source: true } => "Sacrifice this".into(),
                ManaEffect::Sacrifice { .. } => "Sacrifice another".into(),
                ManaEffect::TapOther => "Tap another".into(),
                ManaEffect::RemoveCounters | ManaEffect::Energy { .. } | ManaEffect::Other => {
                    unreachable!("said above")
                }
            });
        }
        if option.restricted {
            parts.push("Restricted".into())
        }
        if matches!(
            candidate,
            Candidate::ManaAbility {
                ability: ManaAbilityIdentity::Granted { .. }
            }
        ) {
            parts.push(label.text.clone())
        }
        label.text = parts.join(" · ");
    }
}

/// CR 602.1a: the full printed cost, before choices, modifiers or payment subjects.
fn activation_cost(ability: &mtg_contracts::ActivatedAbility, tap: Detail) -> String {
    let mut mana = "{X}".repeat(usize::from(ability.x_mana));
    let mut words = Vec::new();
    for term in &ability.cost.0 {
        match term {
            CostTerm::Mana { cost } => {
                mana.push_str(&mana_symbols(cost));
                if mana.is_empty() && ability.hybrid_mana.is_empty() {
                    mana.push_str("{0}");
                }
            }
            CostTerm::PayLife { amount } => words.push(match amount {
                Amount::Fixed { value } => format!("Pay {value} life"),
                Amount::Fraction { round_up, .. } => format!(
                    "Pay half your life, rounded {}",
                    if *round_up { "up" } else { "down" }
                ),
                Amount::CommanderIdentityColors { .. } => {
                    "Pay life equal to the number of colors in your commanders' color identity"
                        .into()
                }
                // Not an admitted activation life cost.
                _ => "Pay life".into(),
            }),
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } if cost.action == ChosenCostAction::Tap && cost.minimum_power.is_none() => {
                words.push(object_cost_detail(cost, cost.fixed_count(), tap));
            }
            term => words.extend(cost_term_words(term)),
        }
    }
    mana.push_str(&hybrid_symbols(&ability.hybrid_mana));
    if ability.tap_generic {
        mana.insert_str(0, "Waterbend ");
    }
    if !mana.is_empty() {
        words.insert(0, mana);
    }
    for word in words.iter_mut().skip(1) {
        if let Some(initial) = word.get_mut(..1) {
            initial.make_ascii_lowercase();
        }
    }
    words.join(", ")
}

/// CR 107.4e: hybrid symbols as printed, "{W/B}".
fn hybrid_symbols(symbols: &[mtg_contracts::ColorHybridSymbol]) -> String {
    use mtg_contracts::HybridPayment;
    symbols
        .iter()
        .map(|symbol| {
            let [left, right] = symbol.colors.map(|payment| match payment {
                HybridPayment::Mana(color) => format!("{color:?}"),
                HybridPayment::PayTwoGeneric => "2".into(),
                HybridPayment::PayTwoLife => "P".into(),
            });
            format!("{{{left}/{right}}}")
        })
        .collect()
}

/// CR 602.1a: one cost term's words; `None` for mana and life, which each
/// caller says its own way.
fn cost_term_words<A>(term: &CostTerm<mtg_contracts::ManaCost, A>) -> Option<String> {
    use mtg_contracts::{CounterCostAmount, kir::PlayerCounterKind};
    let counters = |amount: &Quantity, counter: Option<&CounterKind>| {
        let kind = counter.map_or(String::new(), |c| format!("{} ", counter_name(c)));
        if *amount == Quantity::from(1) {
            format!("{} {kind}counter", article(&kind))
        } else {
            format!("{amount} {kind}counters")
        }
    };
    let permanent = |filter| {
        object_noun(filter, "permanent")
            .unwrap_or_else(|| Noun::plain(&noun(filter, "permanent", true)))
            .one(false)
    };
    Some(match term {
        CostTerm::Mana { .. } | CostTerm::PayLife { .. } => return None,
        CostTerm::TapSource => "{T}".into(),
        CostTerm::Object {
            cost: ObjectCost::Source { action },
        } => format!("{} this", object_action(*action).0),
        CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        } => {
            let mut name = object_cost_name(cost);
            match cost.action {
                ChosenCostAction::EXILE_FROM_GRAVEYARD => name.push_str(" from your graveyard"),
                ChosenCostAction::Exile {
                    from: CostCardZone::Hand,
                } => name.push_str(" from your hand"),
                _ => {}
            }
            name
        }
        CostTerm::RemovePlayerCounters { counter, amount } => match counter {
            PlayerCounterKind::Energy => format!("Pay {amount} energy"),
            _ => format!("Remove {amount} {}", counter.name()),
        },
        CostTerm::RemoveSourceCounters { cost } => match &cost.amount {
            CounterCostAmount::Fixed(n) => format!("Remove {}", counters(n, Some(&cost.kind))),
            CounterCostAmount::Chosen { minimum } => {
                let count = if *minimum == Quantity::zero() {
                    "any number of".into()
                } else if *minimum == Quantity::from(1) {
                    "one or more".into()
                } else {
                    format!("{minimum} or more")
                };
                format!("Remove {count} {} counters", counter_name(&cost.kind))
            }
        },
        CostTerm::RemoveChosenCounters {
            filter,
            counter,
            amount,
        } => format!(
            "Remove {} from {}",
            counters(amount, counter.as_ref()),
            permanent(filter)
        ),
        CostTerm::PlaceCounters {
            subject,
            counter,
            amount,
        } => {
            let on = match subject {
                CounterPlacementSubject::Source => "this".into(),
                CounterPlacementSubject::Chosen { filter } => permanent(filter),
            };
            format!("Put {} on {on}", counters(amount, Some(counter)))
        }
        CostTerm::Loyalty { change } => super::menu::loyalty(change),
    })
}

/// CR 605.3a: what a mana ability costs and does beyond its mana, hybrid
/// mana, life, tap and sacrifice, which the menu says apart.
fn mana_ability_extras(ability: &mtg_contracts::ManaAbility) -> Vec<String> {
    let mut words = Vec::new();
    for term in &ability.costs.0 {
        match term {
            CostTerm::TapSource
            | CostTerm::Object {
                cost:
                    ObjectCost::Source {
                        action: ChosenCostAction::Sacrifice,
                    },
            } => {}
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } if matches!(
                cost.action,
                ChosenCostAction::Sacrifice | ChosenCostAction::Tap
            ) => {}
            term => words.extend(cost_term_words(term)),
        }
    }
    for rider in &ability.riders {
        // Damage reads "Take N damage" already.
        if crate::engine::mana_permanents::rider_effect(rider) != ManaEffect::Other {
            continue;
        }
        words.push(
            first_step(rider)
                .verb()
                .and_then(|verb| super::menu::verb_words(verb, &[], 36))
                .unwrap_or_else(|| "Use effect".into()),
        );
    }
    words
}

/// A named ability reads as its `holder`'s. Keep other short printed
/// activations intact. For longer lines shorten only the effect.
pub(in crate::engine::decision_context) fn activation(
    ability: &mtg_contracts::ActivatedAbility,
    holder: impl FnOnce() -> Option<String>,
    source: Option<&DecisionSource>,
) -> String {
    const ACTIVATION_LABEL_LIMIT: usize = 56;

    if let Some(name) = &ability.name {
        return holder().map_or_else(|| name.clone(), |holder| format!("{holder}: {name}"));
    }
    if let Some(text) = source.map(|s| s.text.trim_end_matches('.'))
        && !text.is_empty()
        && text.chars().count() <= ACTIVATION_LABEL_LIMIT
    {
        return text.into();
    }
    // The cost never takes the room for what the ability does.
    let [bare, longer @ ..] = [Detail::Bare, Detail::Controlled, Detail::Untapped].map(|tap| {
        activation_words(
            ability,
            activation_cost(ability, tap),
            ACTIVATION_LABEL_LIMIT,
        )
    });
    let (cost, effect) = longer
        .into_iter()
        .find(|(cost, effect)| {
            *effect == bare.1
                && cost.chars().count() + effect.chars().count() + 2 <= ACTIVATION_LABEL_LIMIT
        })
        .unwrap_or(bare);
    if cost.is_empty() {
        effect
    } else {
        format!("{cost}: {effect}")
    }
}

/// An activation's cost, and its effect in the words the cost leaves room for.
fn activation_words(
    ability: &mtg_contracts::ActivatedAbility,
    cost: String,
    most: usize,
) -> (String, String) {
    let limit = if cost.is_empty() {
        most
    } else {
        most.saturating_sub(cost.chars().count() + 2)
    };
    let effect = if ability.modal.is_some() {
        "Choose modes".into()
    } else {
        effect_words(&ability.program, limit)
    };
    (cost, effect)
}

/// CR 608.2c: both steps of an effect that has two, when both have words and
/// fit within `limit`; otherwise the first step alone.
fn effect_words(program: &SpellProgram, limit: usize) -> String {
    let words = |step: &Node, limit| match step.verb() {
        Some(verb) => super::menu::verb_words(verb, &program.targets, limit),
        None => action_words(step).map(|words| words.1.into()),
    };
    let steps = printed_steps(program.instructions.iter().flat_map(|instruction| {
        let Instruction::Kernel { node, .. } = instruction;
        steps(node)
    }));
    let Some(first) = steps.first() else {
        return "Activate ability".into();
    };
    let Some(says) = words(first, limit) else {
        return "Use effect".into();
    };
    // A combat rule's words leave out whom it binds, so nothing follows them.
    let bare = |step: &Node| matches!(step.verb(), Some(Verb::SetCombatRules { .. }));
    let [_, then] = steps[..] else {
        return says;
    };
    if bare(first) || bare(then) {
        return says;
    }
    let you = PlayerExpr::Is {
        who: Ref::Controller {
            role: mtg_contracts::kir::ControllerRole::AbilityController,
        },
    };
    // CR 109.5: after another subject, "you" says who does the second step.
    let other = !performed_by(&you, first) || says.contains(" becomes ");
    let link = if other && performed_by(&you, then) {
        " and you "
    } else {
        " and "
    };
    let room = limit.saturating_sub(says.chars().count() + link.len());
    words(then, room)
        .filter(|then| *then != says)
        .map(|then| format!("{says}{link}{}", uncapitalized(&then)))
        .filter(|both| both.chars().count() <= limit)
        .unwrap_or(says)
}
