//! Library search/order/partition, selection/value prompts, and movement/route helpers.

use super::{PROMPT_LIMIT, Prompt, both, counted, menu, nouns, offers, replacement, title};
use crate::engine::decision_context::{
    identified_candidate_object, object_candidate_text, player_name,
};
use crate::engine::kir::Task;
use crate::engine::{
    Candidate, Decision, DecisionContext, ObjectId, OrderDirection, PlayerId, Quantity, Reason,
    RulesTxn, Shape, Slot, Space, Viewer, VisiblePickFate, Zone,
};
use mtg_contracts::kir::{
    Atom, ChoiceBy, ChoiceDomain, Destination, Domain, InspectSource, LibraryPlace, Node,
    PlayerExpr, Pred, Ref, SetExpr, Verb, ZoneExpr,
};
use mtg_contracts::{Compared, Together};
use mtg_view::{ChooseValueKind, LibraryPartitionEnd};
use std::borrow::Cow;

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
            Atom::Type { kind } => Some(nouns::kind_word(*kind)),
            _ => None,
        })
        .unwrap_or(fallback)
        .to_owned()
}

pub(super) fn reveal_types(filter: &Pred) -> Option<String> {
    match filter.0.as_slice() {
        [Atom::Type { kind }] => Some(nouns::kind_word(*kind).into()),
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

pub(super) fn destination(to: &Destination) -> &'static str {
    use Destination::*;
    match to {
        OwnerHand => "Put into hand",
        Library { at, .. } => match at {
            LibraryPlace::Top => "Put on top of the library",
            LibraryPlace::Bottom => "Put on the bottom of the library",
            LibraryPlace::Nth { depth: 2 } => "Put second from the top of the library",
            LibraryPlace::Nth { depth: 3 } => "Put third from the top of the library",
            LibraryPlace::Nth { depth: 4 } => "Put fourth from the top of the library",
            LibraryPlace::Nth { depth: 5 } => "Put fifth from the top of the library",
            LibraryPlace::Nth { depth: 6 } => "Put sixth from the top of the library",
            LibraryPlace::Nth { depth: 7 } => "Put seventh from the top of the library",
            LibraryPlace::Nth { .. } => "Put into the library",
            LibraryPlace::Shuffled { .. } => "Shuffle into the library",
        },
        OwnerGraveyard => "Put into the graveyard",
        Command => "Put into the command zone",
        Battlefield { tapped: true, .. } => "Put into play tapped",
        Battlefield { .. } => "Put into play",
        ExileLinkedToSource { face_down: true }
        | Exile {
            face_down: true, ..
        } => "Exile face down",
        Exile { .. } | ExileUntilSourceLeaves | ExileLinkedToSource { .. } => "Exile",
    }
}

/// The move of `object` in full ("Put it into hand", "Exile Hill Giant face
/// down"), without "of the library" when that does not fit `limit`: the card
/// may be in it already.
pub(super) fn moved(to: &Destination, object: &str, limit: usize) -> Option<String> {
    let place = destination(to);
    [place, short_place(to)].into_iter().find_map(|place| {
        let words = match place.split_once(' ') {
            // One of several goes elsewhere, so no object fits between.
            Some(("Put", rest)) if rest.starts_with("one ") => place.into(),
            Some((verb, rest)) => format!("{verb} {object} {rest}"),
            None => format!("{place} {object}"),
        };
        Some(words).filter(|words| words.chars().count() <= limit)
    })
}

/// [`destination`], with a place in the library said alone ("Put on top").
pub(super) fn short_place(to: &Destination) -> &'static str {
    let place = destination(to);
    place.strip_suffix(" of the library").unwrap_or(place)
}

/// Refusing a move.
pub(super) fn unmoved(to: &Destination) -> &'static str {
    use Destination::*;
    match to {
        OwnerHand => "Don't put into hand",
        Library { at, .. } => match at {
            LibraryPlace::Top => "Don't put on top",
            LibraryPlace::Bottom => "Don't put on the bottom",
            LibraryPlace::Nth { .. } => "Don't put into the library",
            LibraryPlace::Shuffled { .. } => "Don't shuffle in",
        },
        OwnerGraveyard => "Don't put into the graveyard",
        Command => "Don't put into the command zone",
        Battlefield { .. } => "Don't put into play",
        Exile { .. } | ExileUntilSourceLeaves | ExileLinkedToSource { .. } => "Don't exile",
    }
}

/// CR 608.2c, 614.1a: where a pick is instructed to go: a verb's own pick, or
/// a choice whose first unconditional step moves exactly the chosen cards,
/// once they are revealed and the rest shuffled. Any other first step (a
/// condition, another object) gives none, so no later step is guessed.
pub(super) fn movement(node: &Node) -> Option<&Destination> {
    if let Node::Choose { var, body, .. } = node {
        let mut body = body.as_ref();
        if let Node::Inspect {
            source: InspectSource::Objects { set },
            body: revealed,
            ..
        } = body
            && moves_chosen(set, *var)
        {
            body = revealed;
        }
        let steps = offers::steps(body);
        let apart = |step: &&Node| {
            matches!(step.verb(), Some(Verb::Shuffle { except: Some(set), .. })
                if moves_chosen(set, *var))
        };
        if let [first, then, ..] = steps[..]
            && apart(&first)
        {
            body = then;
        }
        return match offers::first_step(body) {
            // The chosen cards one at a time (CR 701.40e).
            Node::ForEach {
                var: member,
                over: Domain::Objects { set },
                body,
            } if moves_chosen(set, *var) => match offers::first_step(body).verb()? {
                Verb::Move {
                    what:
                        SetExpr::One {
                            object: Ref::BoundVar { id },
                        },
                    to,
                } if id == member => Some(to),
                _ => None,
            },
            step => match step.verb()? {
                Verb::Move { what, to } if moves_chosen(what, *var) => Some(to),
                _ => None,
            },
        };
    }
    match offers::first_step(node).verb()? {
        Verb::Move { to, .. } => Some(to),
        _ => None,
    }
}

fn moves_chosen(what: &SetExpr, var: u32) -> bool {
    match what {
        what if let Some(shown) = what.shown_cards() => shown.all_of(var),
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

/// "Attach Rancor to": a choice whose one action attaches a card this viewer
/// may name to what is chosen, in place or as it enters (CR 301.5e, 303.4i).
fn attached(txn: &RulesTxn, viewer: PlayerId, node: &Node) -> Option<String> {
    let Node::Choose { var, body, .. } = node else {
        return None;
    };
    let what = match sole_action(body)? {
        Verb::Move {
            what: SetExpr::One { object },
            to:
                Destination::Battlefield {
                    attached: Some(host),
                    ..
                },
        } if moves_chosen(host, *var) => object,
        Verb::Attach {
            what: SetExpr::One { object: what } | SetExpr::Pool { pool: what },
            to: Ref::BoundVar { id },
        } if id == var => what,
        _ => return None,
    };
    let id = txn.active_kernel_task()?.named_object(txn, what)?;
    identified_candidate_object(txn, viewer, id)?;
    let handle = txn.handle_for(viewer, id).ok()?;
    let name = object_candidate_text(txn, viewer, &handle, false);
    Some(format!("Attach {name} to")).filter(|words| words.chars().count() <= PROMPT_LIMIT)
}

/// CR 608.2c-d: what a choice's own action does to exactly the chosen
/// objects or players. Anything less certain gives none.
fn fate(node: &Node) -> Option<VisiblePickFate> {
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

/// CR 608.2c: where the looked-at cards a pick leaves go: in a later step of
/// the pick itself, or in the step after it.
fn left(txn: &RulesTxn, node: &Node) -> Option<String> {
    let Node::Choose {
        var: picked,
        domain: ChoiceDomain::Objects { set, .. },
        body,
        ..
    } = node
    else {
        return None;
    };
    let pool = set.shown_cards()?.var;
    let unpicked = |step: &Node, beside| match step.verb()? {
        Verb::Move { what, to }
            if what.shown_cards().is_some_and(|shown| {
                shown.var == pool && shown.filter.is_empty() && shown.except == beside
            }) =>
        {
            Some(destination(to))
        }
        _ => None,
    };
    let to = (offers::steps(body).into_iter())
        .find_map(|step| unpicked(step, Some(*picked)))
        .or_else(|| unpicked(offers::next_step(txn, txn.active_kernel_task()?)?, None))?;
    Some(format!("The rest: {to}"))
}

/// CR 608.2c: what a keeping choice's instruction does to what is not chosen.
fn rest(node: &Node) -> Option<String> {
    Some(match node.rest_verb()? {
        Verb::Sacrifice { .. } => "The rest are sacrificed".into(),
        Verb::Destroy { .. } => "The rest are destroyed".into(),
        Verb::Move { to, .. } => format!("The rest: {}", destination(to)),
        _ => return None,
    })
}

/// CR 701.68a: "Put 2 −1/−1 counters on a creature": a choice whose one
/// action puts counters on the object it chooses.
pub(super) fn counters_on_chosen(node: &Node) -> Option<String> {
    let Node::Choose {
        var,
        chooser: ChoiceBy::Decision { player, .. },
        domain:
            ChoiceDomain::Objects {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                maximum,
                ..
            },
        body,
        ..
    } = node
    else {
        return None;
    };
    let verb @ Verb::PutCounters { parts } = sole_action(body)? else {
        return None;
    };
    if !player.is_you()
        || maximum.as_fixed().and_then(Quantity::to_u32) != Some(1)
        || !parts.iter().all(|part| moves_chosen(&part.on, *var))
    {
        return None;
    }
    // "You control" goes without saying for the one who pays with their own.
    let kinds = filter
        .0
        .iter()
        .filter(|atom| !matches!(atom, Atom::ControlledBy { player } if player.is_you()));
    let noun = nouns::object_noun(&Pred(kinds.cloned().collect()), "permanent")?;
    let words = menu::counted_words(verb, &[])?;
    Some(format!("{words} on {}", noun.one(false)))
        .filter(|words| words.chars().count() < PROMPT_LIMIT)
}

/// CR 608.2c-d: "Untap up to 3 lands": how many of what your choice's own
/// action takes, when the filter has words and the whole question fits. The
/// words say "you" for the controller, so another player's choice has none.
fn counted_action(node: &Node, min: u32, max: u32) -> Option<String> {
    if let Some(words) = counters_on_chosen(node) {
        return Some(words);
    }
    let Node::Choose {
        var,
        chooser: ChoiceBy::Decision { player, .. },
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
        ..
    } = node
    else {
        return None;
    };
    let (action, what) = match offers::first_step(body).verb()? {
        Verb::Move { what, to } => match to {
            Destination::OwnerHand => ("Return", what),
            Destination::Exile {
                face_down: false, ..
            }
            | Destination::ExileUntilSourceLeaves
            | Destination::ExileLinkedToSource { face_down: false } => ("Exile", what),
            _ => return None,
        },
        Verb::Untap { what } => ("Untap", what),
        Verb::Tap { what } => ("Tap", what),
        Verb::Destroy { what, .. } => ("Destroy", what),
        Verb::Sacrifice { what, .. } => ("Sacrifice", what),
        _ => return None,
    };
    if !player.is_you() || !moves_chosen(what, *var) {
        return None;
    }
    let noun = nouns::object_noun(filter, "permanent")?;
    let place = if action == "Return" { " to hand" } else { "" };
    Some(format!("{action} {}{place}", noun.between(min, max)))
        .filter(|words| words.chars().count() <= PROMPT_LIMIT)
}

/// The one graveyard, hand, exile or command zone every offered card is in, as the player
/// who chooses reads it.
fn one_place(txn: &RulesTxn, d: &Decision<Viewer>) -> Option<String> {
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
        Zone::Command { .. } => return Some("the command zone".into()),
        _ => return None,
    };
    Some(if owner == d.player {
        format!("your {zone}")
    } else {
        format!("{}'s {zone}", player_name(owner))
    })
}

pub(super) fn pick_route<'a, S: Space>(
    node: Option<&'a Node>,
    reason: &Reason<S>,
) -> Option<&'a Destination> {
    use Destination::*;
    let node = node?;
    let chooser = match (reason, node) {
        (Reason::SearchLibrary, _) => None,
        (
            Reason::ChooseInspected | Reason::SeparatePiles,
            Node::Choose {
                chooser: ChoiceBy::Decision { player, .. },
                ..
            },
        ) => Some(player),
        _ => return None,
    };
    let to = movement(node)?;
    let whole = match to {
        OwnerHand
        | OwnerGraveyard
        | Command
        | Exile { .. }
        | ExileUntilSourceLeaves
        | ExileLinkedToSource { .. } => true,
        // A search's entrant is always the searcher's (check/library.rs).
        Battlefield {
            controller,
            counters,
            attacking,
            face,
            attached: None,
            changes,
            ..
        } => {
            changes.is_empty()
                && counters.is_empty()
                && attacking.is_none()
                && face.is_front()
                && chooser.is_none_or(|p| p == controller)
        }
        Battlefield { .. } => false,
        Library { at, .. } => !matches!(at, LibraryPlace::Nth { .. }),
    };
    whole.then_some(to)
}

/// CR 101.4: how many a choice takes of its domain's one card type, if it
/// has one ("a creature", "up to 2 creatures").
fn chosen_kinds(node: Option<&Node>, min: u32, max: u32, fits: impl Fn(&str) -> bool) -> String {
    let (noun, filter) = match node {
        Some(Node::Choose {
            domain:
                ChoiceDomain::Objects {
                    set:
                        SetExpr::Matching {
                            filter,
                            zone:
                                ZoneExpr::Graveyards
                                | ZoneExpr::Graveyard { .. }
                                | ZoneExpr::Hand { .. }
                                | ZoneExpr::Command { .. },
                        },
                    ..
                },
            ..
        }) => ("card", Some(filter)),
        Some(Node::Choose {
            domain:
                ChoiceDomain::Objects {
                    set: SetExpr::Matching { filter, .. },
                    ..
                },
            ..
        }) => ("permanent", Some(filter)),
        _ => ("permanent", None),
    };
    let mut kinds = filter
        .into_iter()
        .flat_map(|filter| &filter.0)
        .filter_map(|atom| match atom {
            Atom::Type { kind } => Some(nouns::kind_word(*kind)),
            _ => None,
        });
    // "A creature or planeswalker": one permanent of either type.
    let either = (filter.into_iter())
        .flat_map(|filter| &filter.0)
        .find_map(|atom| match atom {
            Atom::AnyType { kinds } if kinds.len() == 2 && max <= 1 => Some(format!(
                "{} or {}",
                nouns::kind_word(kinds[0]),
                nouns::kind_word(kinds[1])
            )),
            _ => None,
        });
    let bare = noun;
    let noun = match (kinds.next(), kinds.next()) {
        (Some(kind), None) if noun == "card" => format!("{kind} card"),
        (Some(kind), None) => kind.into(),
        _ => either.unwrap_or_else(|| noun.into()),
    };
    if max <= 1 {
        return format!("{} {noun}", nouns::article(&noun));
    }
    let words = nouns::Noun::plain(&noun).between(min, max);
    if fits(&words) {
        words
    } else {
        nouns::Noun::plain(bare).between(min, max)
    }
}

/// What a search looks for, apart from whose zone it is in.
fn found_by(node: &Node) -> Option<Pred> {
    let Node::Choose {
        domain: ChoiceDomain::Objects { set, .. },
        ..
    } = node
    else {
        return None;
    };
    let quality = |atom: &&Atom| !matches!(atom, Atom::OwnedBy { .. });
    let atoms = set.shown_cards()?.filter.0.iter();
    Some(Pred(atoms.filter(quality).cloned().collect()))
}

/// CR 608.2d: the question of a choice between printed words that is no vote.
fn word_question(
    txn: &RulesTxn,
    viewer: PlayerId,
    ctx: &mut DecisionContext,
    node: Option<&Node>,
) -> String {
    const PLAIN: &str = "Choose one";
    let asking = txn.active_kernel_task().and_then(|task| task.asking());
    let Some(Node::Choose {
        chooser,
        domain: ChoiceDomain::Words { words },
        body,
        ..
    }) = node
    else {
        return PLAIN.into();
    };
    if matches!(&words[..], [top, bottom] if top == "top" && bottom == "bottom")
        && let Some(card) = placed_card(txn, viewer, body)
        && let Ok(handle) = txn.handle_for(viewer, card)
    {
        let name = object_candidate_text(txn, viewer, &handle, false);
        let ends = words.join(" or ");
        let whole = format!("Put {name} on the {ends} of your library");
        ctx.about = Some(handle);
        let short = [
            whole.clone(),
            format!("Put {name} on the {ends}"),
            format!("Put {name} on {ends}"),
            format!("Put it on the {ends}"),
        ];
        let prompt = (short.into_iter()).find(|words| words.chars().count() <= PROMPT_LIMIT);
        let prompt = prompt.unwrap_or_else(|| PLAIN.into());
        if prompt != whole {
            ctx.detail = Some(whole);
        }
        return prompt;
    }
    let verb = match chooser.is_secret() {
        true => "Secretly choose",
        false => "Choose",
    };
    let whom = match asking.map(|asking| asking.for_) {
        Some(player) if player != viewer => format!(" for {}", player_name(player)),
        // One who chooses for everyone chooses for themselves too.
        Some(_)
            if matches!(
                chooser,
                ChoiceBy::Each {
                    decider: Some(_),
                    ..
                }
            ) =>
        {
            " for you".into()
        }
        _ => String::new(),
    };
    let whole = format!("{verb} {}{whom}", words.join(" or "));
    if whole.chars().count() <= PROMPT_LIMIT {
        return whole;
    }
    ctx.detail = Some(whole);
    format!("{verb} one{whom}")
}

/// CR 701.30b: the revealed card of the viewer's own that one word sends to
/// the bottom of their library, and another leaves on top.
fn placed_card(txn: &RulesTxn, viewer: PlayerId, body: &Node) -> Option<ObjectId> {
    let task = txn.active_kernel_task()?;
    let Node::Seq(steps) = body else {
        return None;
    };
    let moved = steps.iter().filter_map(|step| match step {
        Node::If { then, .. } => match then.verb()? {
            Verb::Move {
                what,
                to:
                    Destination::Library {
                        at: LibraryPlace::Bottom,
                        ..
                    },
            } if what.shown_cards().is_some() => txn.control_objects(task, what).ok(),
            _ => None,
        },
        _ => None,
    });
    moved
        .flatten()
        .find(|card| txn.card_owner(card.card) == Some(viewer))
}

/// What ties the cards of a search that asks for them one at a time.
fn found_so_far(txn: &RulesTxn, together: &Together, found: &[ObjectId]) -> Option<String> {
    match together {
        Together::Different { by: Compared::Name } => {
            let names: Vec<_> = (found.iter())
                .filter_map(|&card| txn.object_names(txn.current(card).ok()?).ok())
                .flatten()
                .collect();
            Some(if names.is_empty() {
                "With different names".into()
            } else {
                format!("With a name other than {}", names.join(" or "))
            })
        }
        Together::Same {
            by: Compared::LandType,
            ..
        } => Some("Sharing a land type".into()),
        Together::Each { of: slots } => {
            let task = txn.active_kernel_task()?;
            let open = (0..slots.len()).filter(|&open| {
                // Every card found has a slot of its own without this one.
                let mut others = slots.clone();
                others.remove(open);
                let others = Together::Each { of: others };
                txn.found_fit(task, &others, found).unwrap_or_default()
            });
            let words = open
                .map(|open| Some(nouns::object_noun(&slots[open], "card")?.one(false)))
                .collect::<Option<Vec<_>>>()?;
            (!words.is_empty()).then(|| format!("Still to find: {}", words.join(", ")))
        }
        _ => None,
    }
}

/// The player whose library the cards of an order question go to: a card goes
/// to its owner's (CR 400.3).
fn ordered_library(txn: &RulesTxn, d: &Decision<Viewer>) -> Option<PlayerId> {
    if !matches!(
        d.reason,
        Reason::OrderLibraryTop | Reason::OrderLibraryBottom
    ) {
        return None;
    }
    let Candidate::Object { object } = d.candidates.first()? else {
        return None;
    };
    txn.card_owner(txn.resolve_handle(d.player, object).ok()?.card)
}

fn describe_library(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    ctx: &mut DecisionContext,
    node: Option<&Node>,
    caption: Option<&'static str>,
    (min, n): (u32, u32),
    name: Option<String>,
) -> Prompt {
    use Reason::*;
    let viewer = d.player;
    let commit;
    let mut empty = None;
    let verb = None;
    let mut direction = None;
    let mut place = None;
    // CR 401.4: another player's library is named when an effect tells the
    // viewer to order its cards.
    let owner = ordered_library(txn, d).filter(|owner| *owner != viewer);
    let of = |words: &str| {
        owner.map_or_else(String::new, |owner| {
            format!("{words}{}'s library", player_name(owner))
        })
    };
    let (heading, prompt) = match &d.reason {
        OrderLibraryTop => {
            direction = Some(OrderDirection::TopFirst);
            if let Some(Verb::Move {
                to:
                    Destination::Library {
                        at: LibraryPlace::Nth { depth },
                        ..
                    },
                ..
            }) = node.and_then(Node::verb)
            {
                commit = Some("Set order");
                // CR 401.7: a shorter library takes them at its bottom.
                let held = (txn.state.rules.libraries)
                    .get(&owner.unwrap_or(viewer))
                    .map_or(0, Vec::len);
                let at = u32::try_from(held + 1).map_or(*depth, |end| end.min(*depth));
                place = Some(at).filter(|&place| place > 1);
                let named = crate::engine::effects::display::from_top(at);
                ("Library", format!("Put {named}{} · top first", of(" in ")))
            } else {
                commit = Some("Set order");
                (
                    "Library",
                    format!("Put {n} on top{} · top first", of(" of ")),
                )
            }
        }
        OrderLibraryBottom => {
            direction = Some(OrderDirection::BottomGroupTopFirst);
            commit = Some("Set order");
            let of = of(" of ");
            (
                "Library",
                format!("Order bottom{of} · first above the rest"),
            )
        }
        LibraryPartition { destination } => {
            empty = Some("Keep all");
            match destination {
                LibraryPartitionEnd::Bottom => {
                    commit = Some("Bottom");
                    ("Library", "Pick cards to put on the bottom".into())
                }
                LibraryPartitionEnd::Graveyard => {
                    commit = Some("To graveyard");
                    ("Library", "Pick cards for the graveyard".into())
                }
            }
        }
        SearchLibrary => {
            commit = Some("Find");
            empty = Some("Find nothing");
            let mut full = None;
            let together = node.and_then(Node::found_together);
            let so_far = (txn.active_kernel_task())
                .and_then(Task::found_so_far)
                .filter(|_| together.is_some());
            let find = |noun: &nouns::Noun| match so_far {
                Some((found, most)) => {
                    let one = noun.one(!found.is_empty());
                    format!("Find {one} ({} of {most})", found.len() + 1)
                }
                None => format!("Find {}", noun.between(min, n)),
            };
            let noun = if let Some(filter) = node.and_then(found_by) {
                // CR 107.3a, 701.23a: the limit the search itself uses.
                let measured = (txn.active_kernel_task())
                    .and_then(|task| txn.measured_filter(task, &filter).ok());
                let filter = match &measured {
                    Some(mtg_contracts::kir::Resolved::Present(filter)) => filter,
                    _ => &filter,
                };
                let types = reveal_types(filter);
                let compound = n > 0 && !filter.0.is_empty() && types.is_none();
                let typed = filter.0.iter().any(|a| matches!(a, Atom::Type { .. }));
                full = compound
                    .then(|| nouns::object_noun(filter, "card"))
                    .flatten()
                    .map(|noun| (find(&noun), noun.label()));
                let separate = matches!(together, Some(Together::Each { .. }));
                // A condition without words leaves the printed instruction,
                // as do cards that must each fill a slot of their own.
                let printed = (ctx.instruction.as_ref())
                    .filter(|_| separate || compound && full.is_none())
                    .map(|instruction| instruction.text.clone());
                let long = full.take_if(|(asked, _)| asked.chars().count() > PROMPT_LIMIT);
                let detail = types
                    .filter(|_| n != 1 && !typed)
                    .or(long.map(|(_, label)| label));
                let tied = together
                    .zip(so_far)
                    .and_then(|(together, (found, _))| found_so_far(txn, together, found));
                ctx.detail = match printed {
                    Some(printed) => both(tied, Some(printed)),
                    None => both(both(detail, tied), caption.map(Into::into)),
                };
                noun(filter, "card", n == 1)
            } else {
                "card".into()
            };
            let prompt = match full {
                _ if n == 0 => "No matching cards".into(),
                Some((asked, _)) => asked,
                None if so_far.is_some() => find(&nouns::Noun::plain(&noun)),
                None => counted(if min == n { "Find" } else { "Find up to" }, n, &noun),
            };
            ("Library", prompt)
        }
        _ => unreachable!("non-library reason routed to choices::describe_library"),
    };
    Prompt {
        heading,
        prompt,
        name,
        commit: commit.map(Cow::Borrowed),
        empty,
        verb,
        direction,
        place,
    }
}

#[allow(clippy::too_many_arguments)]
fn describe_selection(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    ctx: &mut DecisionContext,
    node: Option<&Node>,
    caption: Option<&'static str>,
    one: Option<&Slot>,
    (min, n): (u32, u32),
    name: Option<String>,
) -> Prompt {
    use Reason::*;
    let viewer = d.player;
    let commit;
    let empty;
    let (heading, prompt) = match &d.reason {
        // CR 101.4: chosen permanents stay when the rest are acted on.
        ChooseForEach { types, member } => {
            let (verb, none) = if node.is_some_and(Node::keeps_chosen) {
                ("Keep", "Keep none")
            } else {
                ("Choose", "Choose none")
            };
            let who = if *member == viewer {
                "you".to_owned()
            } else {
                player_name(*member)
            };
            // Everyone chooses their own; only a keep for another says for whom.
            let own = verb == "Choose"
                || matches!(
                    node,
                    Some(Node::Choose {
                        chooser: ChoiceBy::Each { .. },
                        ..
                    })
                );
            let question = |what: &str| {
                if *member == d.player && own {
                    format!("{verb} {what}")
                } else {
                    format!("{verb} {what} for {who}")
                }
            };
            let what = match types.as_slice() {
                [kind] => {
                    let name = kind.to_lowercase();
                    let article = if name.starts_with(['a', 'e']) {
                        "an"
                    } else {
                        "a"
                    };
                    format!("{article} {name}")
                }
                [] => chosen_kinds(node, min, n, |what| {
                    question(what).chars().count() <= PROMPT_LIMIT
                }),
                _ => "one of each type".into(),
            };
            let prompt = if ctx.vote.is_some() {
                let (prompt, vote, skip) = offers::selection(node, false, n);
                (commit, empty) = (Some(vote), Some(skip));
                prompt.into()
            } else {
                (commit, empty) = (Some(verb), Some(none));
                question(&what)
            };
            let prompt = match one_place(txn, d) {
                Some(place) => {
                    let full = format!("{prompt} in {place}");
                    if full.chars().count() <= PROMPT_LIMIT {
                        full
                    } else {
                        ctx.detail = Some(format!("In {place}"));
                        prompt
                    }
                }
                None => prompt,
            };
            ctx.detail = both(ctx.detail.take(), node.and_then(rest));
            ("Selection", prompt)
        }
        ResolveObjectChoice | ResolveEntityChoice | ResolveCardChoice | ChooseInspected
        | SeparatePiles => {
            let (mut prompt, mut action, mut none) =
                offers::selection(node, matches!(d.reason, ChooseInspected | SeparatePiles), n);
            let attach = node.and_then(|node| attached(txn, viewer, node));
            if let Some(asked) = &attach {
                (prompt, action, none) = (asked, "Attach to", "Skip attachment");
            }
            if let Some(to) = caption {
                ctx.detail = Some(to.into());
            }
            let rest = node.and_then(|node| rest(node).or_else(|| left(txn, node)));
            ctx.detail = both(ctx.detail.take(), rest);
            let tied = (node.and_then(Node::found_together))
                .zip((txn.active_kernel_task()).and_then(Task::found_so_far))
                .and_then(|(together, (found, _))| found_so_far(txn, together, found));
            ctx.detail = both(tied, ctx.detail.take());
            // CR 608.2c-d: say which of your zones the cards come from.
            let put: Vec<_> = (node.and_then(Node::card_pick))
                .filter(|_| action == "Put into play")
                .and_then(|pick| menu::chosen_cards(&pick, action))
                .into_iter()
                .flatten()
                .flatten()
                .collect();
            let whole = put.iter().find(|p| p.chars().count() <= PROMPT_LIMIT);
            // The button already says where they go, so the zone comes first.
            let from = (whole.is_none() && prompt == offers::PUT_INTO_PLAY)
                .then(|| one_place(txn, d))
                .flatten()
                .and_then(|place| {
                    [
                        format!("Put into play from {place}"),
                        format!("Choose from {place}"),
                    ]
                    .into_iter()
                    .find(|p| p.chars().count() <= PROMPT_LIMIT)
                });
            let prompt = whole.or(from.as_ref()).map_or(prompt, String::as_str);
            if whole.is_none() {
                ctx.detail = both(ctx.detail.take(), put.first().cloned());
            }
            ctx.fate = node.and_then(fate);
            commit = Some(action);
            empty = Some(none);
            let limited = one.is_some_and(|slot| (n as usize) < slot.allowed.len());
            let count = |n: u32| if n == 1 { "one".into() } else { n.to_string() };
            let prompt = if action == "Keep" && limited {
                match min {
                    0 => format!("Choose up to {} to keep", count(n)),
                    _ if min == n => format!("Choose {} to keep", count(n)),
                    _ => format!("Choose {min}–{n} to keep"),
                }
            } else if (limited || n == 1)
                && let Some(counted) = node.and_then(|node| counted_action(node, min, n))
            {
                counted
            } else {
                prompt.into()
            };
            ("Selection", prompt)
        }
        _ => unreachable!("non-selection reason routed to choices::describe_selection"),
    };
    Prompt {
        heading,
        prompt,
        name,
        commit: commit.map(Cow::Borrowed),
        empty,
        verb: None,
        direction: None,
        place: None,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn describe(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    ctx: &mut DecisionContext,
    node: Option<&Node>,
    caption: Option<&'static str>,
    one: Option<&Slot>,
    (min, n): (u32, u32),
    object: Option<ObjectId>,
    pile_choice: bool,
    mut name: Option<String>,
) -> Prompt {
    use Reason::*;
    let viewer = d.player;
    let frame = &txn.state.rules.frame;
    match &d.reason {
        OrderLibraryTop | OrderLibraryBottom | LibraryPartition { .. } | SearchLibrary => {
            describe_library(txn, d, ctx, node, caption, (min, n), name)
        }
        ChooseForEach { .. }
        | ResolveObjectChoice
        | ResolveEntityChoice
        | ResolveCardChoice
        | ChooseInspected
        | SeparatePiles => describe_selection(txn, d, ctx, node, caption, one, (min, n), name),
        OptionalEffect | OptionalResolution { .. } => {
            let (prompt, yes) = offers::optional(txn, d, ctx, node, object);
            name = replacement::entering(txn, viewer, frame).or(name);
            let commit = matches!(d.shape, Shape::Number { .. }).then_some(Cow::Owned(yes));
            Prompt {
                heading: "Choice",
                prompt,
                name,
                commit,
                empty: None,
                verb: None,
                direction: None,
                place: None,
            }
        }
        ChooseValue { kind } => {
            if matches!(kind, ChooseValueKind::Word) {
                for label in &mut ctx.candidates {
                    label.text = title(&label.text);
                }
            }
            let merging = replacement::merging(txn, viewer, frame);
            let mut commit = None;
            let words;
            let prompt = match kind {
                ChooseValueKind::CounterKind => "Choose a counter kind",
                ChooseValueKind::CreatureType => "Choose a creature type",
                ChooseValueKind::LandType => "Choose a land type",
                ChooseValueKind::Number => {
                    commit = Some("Choose");
                    "Choose a number"
                }
                ChooseValueKind::Parity => "Choose odd or even",
                ChooseValueKind::CardName => {
                    commit = Some("Name it");
                    "Name a card"
                }
                ChooseValueKind::CardType => "Choose a card type",
                ChooseValueKind::Colors if n > 1 => {
                    commit = Some("Set colours");
                    "Choose colours"
                }
                ChooseValueKind::Colors => "Choose a colour",
                ChooseValueKind::Instruction if pile_choice && !txn.pile_goes_to_hand() => {
                    commit = Some("Choose");
                    "Choose a pile"
                }
                ChooseValueKind::Instruction if pile_choice => {
                    commit = Some("Put in hand");
                    ctx.detail = Some("The other pile goes to the graveyard.".into());
                    "Choose the pile that goes to hand"
                }
                ChooseValueKind::Instruction => match &merging {
                    Some(prompt) => {
                        commit = Some("Merge");
                        ctx.detail = Some("Merge on top of the creature or under it?".into());
                        prompt
                    }
                    None => "Choose an outcome",
                },
                ChooseValueKind::Dungeon => "Choose a dungeon",
                ChooseValueKind::Room => "Choose the next room",
                ChooseValueKind::Word if ctx.vote.is_some() => "Vote for an outcome",
                ChooseValueKind::Word => {
                    words = word_question(txn, viewer, ctx, node);
                    &words
                }
            };
            Prompt {
                heading: "Choice",
                prompt: prompt.into(),
                name,
                commit: commit.map(Cow::Borrowed),
                empty: None,
                verb: None,
                direction: None,
                place: None,
            }
        }
        _ => unreachable!("non-choice reason routed to choices::describe"),
    }
}
