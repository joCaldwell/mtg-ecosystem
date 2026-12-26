//! What a printed trigger's events are, and where the text says who and what
//! took part. The account names an event's object only by its place in the
//! event ([`kir::EventObjectRole`]); words such as "that spell" also ask what
//! happened to it.
use mtg_contracts::kir;

use super::AbilityPaths;
use crate::ast::{self, HappenedAct as Act, HappenedThing, Trigger as T};
use crate::compose::events;

/// Where a trigger's one subject is printed, a reference or a description.
const SUBJECT: [&str; 2] = [OBJECT, "/trigger/of/what"];
pub(crate) const OBJECT: &str = "/trigger/of/what/what";

/// Whether `path` is the whole trigger's one subject.
pub(crate) fn is_subject(path: &str) -> bool {
    SUBJECT.contains(&path)
}

/// Whether an event of `trigger` is of one or more things at once.
pub(crate) fn grouped(trigger: &ast::Trigger) -> bool {
    happened(trigger)
        .iter()
        .any(|(_, one)| one.together.is_some())
}

/// Whether `path` is in one of several things or events a trigger lists.
pub(crate) fn is_listed(path: &str) -> bool {
    ["events/", "of/what/things/", "of/other/thing/things/"]
        .iter()
        .any(|list| (path.strip_prefix("/trigger/")).is_some_and(|at| at.starts_with(list)))
}

/// Each event `trigger` names and its path.
pub(crate) fn happened(trigger: &ast::Trigger) -> Vec<(String, &ast::Happened)> {
    match trigger {
        T::AnyOf(any) => (any.events.iter().enumerate())
            .flat_map(|(index, event)| {
                (happened(event).into_iter())
                    .map(move |(at, one)| (format!("/events/{index}{at}"), one))
            })
            .collect(),
        T::Event(event) => vec![("/of".into(), &event.of)],
        T::State(_) | T::Phase(_) => vec![],
    }
}

/// Whether each alternative of `trigger` is an event, not a step or a state.
pub(crate) fn only_events(trigger: &ast::Trigger) -> bool {
    every(trigger, |_| true)
}

/// The one event `trigger` names.
pub(crate) fn one(trigger: Option<&ast::Trigger>) -> Option<&ast::Happened> {
    match trigger? {
        T::Event(event) => Some(&event.of),
        _ => None,
    }
}

/// One thing that may happen: an event, and one each of the things a list of
/// it names (CR 603.2c).
pub(crate) struct Branch<'a> {
    pub at: String,
    pub of: &'a ast::Happened,
    pub what: Option<(String, &'a HappenedThing)>,
    pub other: Option<(String, &'a HappenedThing)>,
}

impl Branch<'_> {
    fn named(thing: Option<&(String, &HappenedThing)>) -> bool {
        thing.is_some_and(|(_, thing)| {
            matches!(
                events::object(thing),
                Some(ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_))
            )
        })
    }
    /// CR 201.5: the printed words name the ability's own source.
    pub(crate) fn of_source(&self) -> bool {
        Self::named(self.what.as_ref())
    }
    pub(crate) fn beside_source(&self) -> bool {
        Self::named(self.other.as_ref())
    }
}

pub(crate) fn branches<'a>(trigger: &'a ast::Trigger, at: &str) -> Vec<Branch<'a>> {
    let mut branches = vec![];
    for (path, of) in happened(trigger) {
        let at = format!("{at}{path}");
        let others = match of.other.as_deref() {
            Some(other) => things(&other.thing, format!("{at}/other/thing")),
            None => vec![],
        };
        let whats = match of.what.as_deref() {
            Some(what) => things(what, format!("{at}/what")),
            None => vec![],
        };
        // Whom a creature attacks is one answer, first said of a player.
        let defended = (of.other.as_deref())
            .is_some_and(|other| other.role == ast::HappenedOtherRole::Defender);
        let others = &others[..others.len().min(if defended { 1 } else { usize::MAX })];
        for what in 0..whats.len().max(1) {
            for other in 0..others.len().max(1) {
                branches.push(Branch {
                    at: at.clone(),
                    of,
                    what: whats.get(what).cloned(),
                    other: others.get(other).cloned(),
                });
            }
        }
    }
    branches
}

/// The mentions of the roles every branch names, each once: one of them
/// occurred, so a role only some name is no mention (CR 603.2c).
pub(crate) fn shared<T: Copy + PartialEq>(branches: &[Vec<(String, T)>]) -> Vec<(String, T)> {
    let mut mentions: Vec<(String, T)> = vec![];
    for mention in branches.iter().flatten() {
        let every =
            (branches.iter()).all(|branch| branch.iter().any(|(_, role)| *role == mention.1));
        if every && !mentions.contains(mention) {
            mentions.push(mention.clone());
        }
    }
    mentions
}

/// Each of a list, with the path of the object, filter's holder or player it
/// names.
fn things(thing: &HappenedThing, at: String) -> Vec<(String, &HappenedThing)> {
    match thing {
        HappenedThing::AnyOf(any) => (any.things.iter().enumerate())
            .flat_map(|(index, one)| things(one, format!("{at}/things/{index}")))
            .collect(),
        HappenedThing::Object(_) => vec![(format!("{at}/what"), thing)],
        HappenedThing::Player(_) => vec![(format!("{at}/who"), thing)],
        _ => vec![(at, thing)],
    }
}

/// Whether each event `trigger` names is so (CR 603.2c).
fn every(trigger: &ast::Trigger, so: fn(&ast::Happened) -> bool) -> bool {
    match trigger {
        T::AnyOf(any) => any.events.iter().all(|event| every(event, so)),
        T::Event(event) => so(&event.of),
        T::State(_) | T::Phase(_) => false,
    }
}

/// CR 601.2, 707.10: a spell is put onto the stack.
pub(crate) fn of_spell(trigger: &ast::Trigger) -> bool {
    every(trigger, |one| matches!(one.act, Act::Casts | Act::Copies))
}

pub(crate) fn enters(trigger: &ast::Trigger) -> bool {
    every(trigger, |one| one.act == Act::Enters)
}

/// CR 702.29c: a card is cycled.
pub(crate) fn cycles(one: &ast::Happened) -> bool {
    one.act == Act::Discards
        && matches!(one.detail.as_deref(), Some(ast::HappenedDetail::Keyword(by))
            if by.keyword == ast::HappenedDetailKeywordKeyword::Cycling)
}

/// CR 700.4.
fn died(one: &ast::Happened) -> bool {
    one.act == Act::Dies || one.act == Act::Moves && events::dies(&one.fields())
}

pub(crate) fn dies(trigger: &ast::Trigger) -> bool {
    every(trigger, died)
}

/// CR 603.6c: a permanent leaves the battlefield, by dying or otherwise.
pub(crate) fn left(one: &ast::Happened) -> bool {
    matches!(one.act, Act::Leaves | Act::LeavesWithoutDying)
        || one.act == Act::Moves && events::leaves_to(&one.fields()).is_some()
        || died(one)
}

pub(crate) fn leaves(trigger: &ast::Trigger) -> bool {
    every(trigger, left)
}

/// CR 603.10a: the permanent is gone, sacrificed ones too.
pub(crate) fn departs(trigger: &ast::Trigger) -> bool {
    every(trigger, |one| {
        matches!(one.act, Act::Sacrifices | Act::Exploits) || left(one)
    })
}

/// CR 508.1m, 509.3c, 509.3g: a creature attacks, blocked or not.
pub(crate) fn attacks(trigger: &ast::Trigger) -> bool {
    every(trigger, |one| {
        matches!(
            one.act,
            Act::Attacks | Act::DeclaresAttack | Act::BecomesBlocked | Act::AttacksUnblocked
        )
    })
}

/// CR 509.3b, 509.3d: one creature and another it blocks or is blocked by.
pub(crate) fn meets(trigger: &ast::Trigger) -> bool {
    every(trigger, |one| {
        matches!(one.act, Act::Blocks | Act::BecomesBlocked)
    })
}

impl<'a> AbilityPaths<'a> {
    /// The trigger whose text the node at `path` is in: the innermost one.
    pub(crate) fn event_of(&self, path: &str) -> Option<&'a ast::Trigger> {
        let mut around = path;
        while let Some((outer, _)) = around.rsplit_once('/') {
            if let Some(trigger) = self.trigger(&format!("{outer}/trigger")) {
                return Some(trigger);
            }
            around = outer;
        }
        None
    }

    /// The event whose text the node at `path` is in.
    pub(crate) fn happening_at(&self, path: &str) -> Option<&'a ast::Happened> {
        let mut end = path.len();
        while let Some(at) = path[..end].rfind("/of/") {
            if let Some(trigger) = self.trigger(&path[..at]) {
                return one(Some(trigger));
            }
            end = at;
        }
        None
    }

    /// Whether `role` at `path` is the thing an event of this sort happened to.
    pub(crate) fn happened_to(
        &self,
        path: &str,
        role: kir::EventObjectRole,
        sort: fn(&ast::Trigger) -> bool,
    ) -> bool {
        role == kir::EventObjectRole::Subject && self.event_of(path).is_some_and(sort)
    }
}
