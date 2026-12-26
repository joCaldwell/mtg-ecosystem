//! What a resolving choice gives the seat that makes it and what it costs that
//! seat, read from the program the choice stands in (CR 608.2c-d). What the
//! reading can't tell counts as a cost.

use std::collections::BTreeMap;

use crate::policy::{Candidate, Decision, Shape, Strategy, Viewer, Zone, in_play};
use mtg_contracts::{
    Instruction as I, SpellProgram,
    kir::{
        Atom, ChoiceBy, ChoiceDomain, Cond, CounterKind, Destination, Domain, Edges, InspectSource,
        Node, Past, PlayerCounterKind, PlayerExpr, Ref, SetExpr, StepDecision, Verb, ZoneExpr,
        past_reads, visit_verbs,
    },
};
use mtg_core::{PermittedView, TriggerEventRead, VisibleObject, VisibleStackEntry};

#[derive(Default)]
struct Reading {
    gives: bool,
    costs: bool,
    draws: usize,
}

/// Where the objects of a set are, and whether they are all the seat's: its
/// own cards, or permanents it controls.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Field { own: bool },
    Off { own: bool },
}

/// The resolving program as one seat reads it.
struct Reader<'a> {
    view: &'a PermittedView,
    entry: &'a VisibleStackEntry,
    program: &'a SpellProgram,
    block: Option<u32>,
    /// What binds each variable; none for a number that two nodes bind.
    binders: BTreeMap<u32, Option<&'a Node>>,
}

/// One yes-or-no question: who is asked, the variables that stand for them
/// once they say yes, and what they then do.
struct Question<'a> {
    chooser: Option<&'a PlayerExpr>,
    chosen: Vec<u32>,
    node: &'a Node,
    body: &'a Node,
    up_to: bool,
}

/// CR 122.1: a counter that is worth having on one's own permanent.
fn helps(counter: &CounterKind) -> bool {
    if let Some((power, toughness)) = counter.adds() {
        return power >= 0 && toughness >= 0;
    }
    matches!(
        counter,
        CounterKind::Loyalty
            | CounterKind::Keyword { .. }
            | CounterKind::Level
            | CounterKind::Shield
            | CounterKind::Named { .. }
    )
}

fn walk<'a>(node: &'a Node, visit: &mut impl FnMut(&'a Node)) {
    let done: Result<(), ()> = node.try_walk(Edges::RESOLUTION, &mut |node| {
        visit(node);
        Ok(())
    });
    debug_assert!(done.is_ok());
}

impl<'a> Reader<'a> {
    fn new(
        view: &'a PermittedView,
        entry: &'a VisibleStackEntry,
        program: &'a SpellProgram,
        block: Option<u32>,
    ) -> Self {
        let mut binders = BTreeMap::new();
        for I::Kernel { node, .. } in &program.instructions {
            walk(node, &mut |node| {
                if let Node::Choose { var, .. } | Node::Inspect { var, .. } = node {
                    (binders.entry(*var))
                        .and_modify(|bound| *bound = None)
                        .or_insert(Some(node));
                }
            });
        }
        Self {
            view,
            entry,
            program,
            block,
            binders,
        }
    }

    /// The nodes of the instruction that asks.
    fn asking(&self, mut visit: impl FnMut(&'a Node)) {
        for I::Kernel { node, source_block } in &self.program.instructions {
            if self.block.is_none_or(|block| block == *source_block) {
                walk(node, &mut visit);
            }
        }
    }

    fn object(&self, object: &Ref) -> Option<&'a VisibleObject> {
        let entry = self.entry;
        let handle = match object {
            Ref::Source => match (&entry.spell, &entry.ability, &entry.triggered) {
                (Some(spell), ..) => Some(spell),
                (_, Some(ability), _) => ability.source.current.as_ref(),
                (.., Some(trigger)) => trigger.source.as_ref()?.current.as_ref(),
                _ => None,
            },
            Ref::Target { slot, member } => super::scoring::group_picks(self.program, entry, *slot)
                .get(member.unwrap_or(0) as usize)?
                .current_object(),
            Ref::EventObject { role } => {
                let (key, ..) = mtg_core::event_object_role_display(*role, None);
                let mut named = entry.event_reads.iter().filter_map(|read| match read {
                    TriggerEventRead::Object { role, object, .. } if *role == key => Some(object),
                    _ => None,
                });
                named.next().filter(|_| named.next().is_none())
            }
            _ => None,
        }?;
        self.view.objects.iter().find(|o| o.handle == *handle)
    }

    /// Whether `player` is this seat; none when the view doesn't tell.
    fn seat(&self, player: &PlayerExpr) -> Option<bool> {
        let viewer = self.view.viewer;
        if player.is_you() {
            return Some(self.entry.controller == viewer);
        }
        match player {
            PlayerExpr::OpponentsOf { player } if player.is_you() => {
                Some(self.entry.controller != viewer)
            }
            PlayerExpr::ControllerOf { object } => {
                Some(self.object(object).filter(|o| in_play(o))?.controller == viewer)
            }
            PlayerExpr::OwnerOf { object } => Some(self.object(object)?.owner == viewer),
            PlayerExpr::Is {
                who: Ref::EventPlayer { role },
            } => {
                let (key, _) = mtg_core::event_player_role_display(*role, None);
                self.entry.event_reads.iter().find_map(|read| match read {
                    TriggerEventRead::Player { role, player, .. } if *role == key => {
                        Some(*player == viewer)
                    }
                    _ => None,
                })
            }
            _ => None,
        }
    }

    fn place(&self, set: &SetExpr) -> Option<Place> {
        let own = |player| self.seat(player) == Some(true);
        let of = |object: &VisibleObject| match object.zone {
            Zone::Battlefield => Some(Place::Field {
                own: in_play(object) && object.controller == self.view.viewer,
            }),
            Zone::Stack => None,
            _ => Some(Place::Off {
                own: object.owner == self.view.viewer,
            }),
        };
        let bound = |var: &u32| match self.binders.get(var).copied().flatten()? {
            Node::Choose {
                domain: ChoiceDomain::Objects { set, .. },
                ..
            }
            | Node::Inspect {
                source: InspectSource::Objects { set },
                ..
            } => self.place(set),
            Node::Inspect {
                source: InspectSource::LibraryTop { player, .. } | InspectSource::Hand { player },
                ..
            } => Some(Place::Off { own: own(player) }),
            // A search asks whoever makes it, each about their own cards.
            Node::Inspect {
                source: InspectSource::Search { of, .. },
                ..
            } => Some(Place::Off {
                own: self.seat(of) != Some(false),
            }),
            _ => None,
        };
        match set {
            SetExpr::One { object } => of(self.object(object)?),
            SetExpr::Matching { zone, filter } => match zone {
                ZoneExpr::Battlefield => Some(Place::Field {
                    own: filter
                        .0
                        .iter()
                        .any(|atom| matches!(atom, Atom::ControlledBy { player } if own(player))),
                }),
                ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of } | ZoneExpr::Library { of } => {
                    Some(Place::Off { own: own(of) })
                }
                ZoneExpr::Graveyards | ZoneExpr::Exile => Some(Place::Off { own: false }),
                _ => None,
            },
            SetExpr::Pool {
                pool: Ref::BoundVar { id },
            } => bound(id),
            SetExpr::Past {
                of: Past::Shown { var },
                ..
            } => bound(var),
            SetExpr::Past {
                of: Past::Linked { .. },
                ..
            } => Some(Place::Off { own: false }),
            _ => None,
        }
    }

    /// The yes-or-no questions that this seat may be the one to answer; none
    /// when what is asked may be a payment (CR 118.12).
    fn questions(&self) -> Option<Vec<Question<'a>>> {
        let (mut found, mut payment) = (vec![], false);
        self.asking(|node| match node {
            Node::Optional {
                chooser,
                up_to,
                node: body,
            } if self.seat(chooser) != Some(false) => found.push(Question {
                chooser: Some(chooser),
                chosen: vec![],
                node,
                body,
                up_to: *up_to,
            }),
            // CR 101.4, 608.2d: each player says whether they do it.
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Each {
                        member,
                        decider: None,
                        ..
                    },
                domain: ChoiceDomain::Players { .. },
                body,
                ..
            } => found.push(Question {
                chooser: None,
                chosen: vec![*member, *var],
                node,
                body,
                up_to: false,
            }),
            Node::Pay(pay) => {
                payment |= self.seat(&pay.who) != Some(false);
            }
            _ => {}
        });
        (!payment).then_some(found)
    }

    fn read(&self, question: &Question<'a>) -> Reading {
        let mut reading = Reading::default();
        self.node(question, question.body, &mut reading);
        self.follow(question, &mut reading);
        reading
    }

    /// CR 608.2c: what later instructions do because the seat said yes.
    fn follow(&self, question: &Question<'a>, reading: &mut Reading) {
        let mut name = None;
        let mut later = vec![];
        for I::Kernel { node, .. } in &self.program.instructions {
            walk(node, &mut |node| match node {
                Node::Keep {
                    id: Some(id), node, ..
                } if std::ptr::eq(node.unnamed(), question.node) => {
                    name = Some(*id);
                }
                Node::If { .. } | Node::Reflexive { .. } => later.push(node),
                _ => {}
            });
        }
        let Some(id) = name else {
            return;
        };
        for node in later {
            let reads = past_reads(node);
            if reads.is_some_and(|reads| !reads.contains(&Past::Step { id })) {
                continue;
            }
            match node {
                // "If you don't": what a no does.
                Node::If {
                    condition:
                        Cond::Not { .. }
                        | Cond::Past {
                            is: StepDecision::Declined | StepDecision::Unable,
                            ..
                        },
                    ..
                } => {}
                Node::If { then, .. } => self.node(question, then, reading),
                _ => reading.costs = true,
            }
        }
    }

    fn node(&self, question: &Question<'a>, node: &'a Node, reading: &mut Reading) {
        match node.unnamed() {
            Node::Do(verb) => self.verb(question, verb, reading),
            Node::Seq(nodes) => {
                for node in nodes {
                    self.node(question, node, reading);
                }
            }
            Node::BindObjects { body, .. }
            | Node::Perform { body, .. }
            | Node::Inspect { body, .. }
            | Node::Attempt { node: body, .. } => self.node(question, body, reading),
            Node::If {
                then, otherwise, ..
            } => {
                self.node(question, then, reading);
                if let Some(otherwise) = otherwise {
                    self.node(question, otherwise, reading);
                }
            }
            Node::Optional { chooser, node, .. } if self.is_own(question, chooser) => {
                self.node(question, node, reading);
            }
            Node::Choose {
                chooser: ChoiceBy::Decision { player, .. },
                domain: ChoiceDomain::Objects { .. },
                body,
                ..
            } if self.is_own(question, player) => self.node(question, body, reading),
            Node::Choose {
                chooser: ChoiceBy::Each { players, .. },
                domain: ChoiceDomain::Objects { .. },
                body,
                ..
            } if self.is_own(question, players) => self.node(question, body, reading),
            // CR 110.2a: each of them enters under its owner's control.
            Node::ForEach {
                var,
                over: Domain::Objects { set },
                body,
            } if self.place(set) == Some(Place::Off { own: true })
                && matches!(body.verb(), Some(Verb::Move {
                    what: SetExpr::One { object },
                    to: Destination::Battlefield { controller: PlayerExpr::OwnerOf { object: of }, .. },
                }) if object == of && *object == Ref::BoundVar { id: *var }) =>
            {
                reading.gives = true;
            }
            _ => reading.costs = true,
        }
    }

    fn is_own(&self, question: &Question<'a>, player: &PlayerExpr) -> bool {
        let chosen = |player: &PlayerExpr| {
            matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } }
                if question.chosen.contains(id))
        };
        Some(player) == question.chooser
            || chosen(player)
            || matches!(player, PlayerExpr::Where { var, condition, .. }
                if matches!(&**condition, Cond::Among { player, players }
                    if matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } } if id == var)
                        && chosen(players)))
            || self.seat(player) == Some(true)
    }

    fn verb(&self, question: &Question<'a>, verb: &Verb, reading: &mut Reading) {
        let own = |player: &PlayerExpr| self.is_own(question, player);
        let me = (self.view.players.iter()).find(|p| p.player == self.view.viewer);
        reading.gives |= match verb {
            Verb::Draw { player, amount } if own(player) => {
                if question.up_to {
                    true
                } else if let Some(cards) = amount.as_fixed().and_then(|n| n.to_usize()) {
                    reading.draws += cards;
                    true
                } else {
                    reading.costs = true;
                    false
                }
            }
            Verb::GainLife { player, .. }
            | Verb::InstallRule {
                rule: mtg_contracts::kir::Rule::AdditionalLandPlays { player, .. },
                ..
            }
            | Verb::GiveCounters {
                player,
                counter: PlayerCounterKind::Energy | PlayerCounterKind::Experience,
                ..
            }
            | Verb::CreateTokens {
                controller: player,
                attached: None,
                ..
            } if own(player) => true,
            Verb::PutCounters { parts }
                if parts.iter().all(|part| {
                    part.counter.named().is_some_and(helps)
                        && self.place(&part.on) == Some(Place::Field { own: true })
                }) =>
            {
                true
            }
            Verb::Untap { what } if self.place(what) == Some(Place::Field { own: true }) => true,
            Verb::Move {
                what,
                to: Destination::Battlefield { controller, .. },
            } if own(controller) && matches!(self.place(what), Some(Place::Off { .. })) => true,
            Verb::Move {
                what,
                to: Destination::OwnerHand,
            } if self.place(what) == Some(Place::Off { own: true }) => true,
            Verb::Shuffle { player, .. } if own(player) => false,
            // CR 701.9: a whole hand of no cards.
            Verb::Discard {
                player,
                amount: None,
                what: None,
                ..
            } if own(player) && me.is_some_and(|me| me.hand_count == 0) => false,
            _ => {
                reading.costs = true;
                false
            }
        };
    }

    /// Whether `verb` is good for each object of the choice bound as `var`
    /// that the seat picks among its own: it gives that object something, or
    /// takes only what wasn't chosen.
    fn favours(&self, verb: &Verb, var: u32) -> bool {
        let picked = |set: &SetExpr| {
            *set == SetExpr::Pool {
                pool: Ref::BoundVar { id: var },
            }
        };
        match verb {
            Verb::PutCounters { parts } => (parts.iter())
                .all(|part| part.counter.named().is_some_and(helps) && picked(&part.on)),
            Verb::Untap { what } => picked(what),
            Verb::Destroy { what, .. }
            | Verb::Sacrifice { what, .. }
            | Verb::Move {
                what,
                to:
                    Destination::Exile { .. }
                    | Destination::OwnerHand
                    | Destination::OwnerGraveyard
                    | Destination::Library { .. },
            } => matches!(what, SetExpr::Matching { zone: ZoneExpr::Battlefield, filter }
                if filter.0.contains(&Atom::IsNot { object: Ref::BoundVar { id: var } })),
            _ => false,
        }
    }

    /// Whether the seat's own permanents are what to name in the pending
    /// choice of objects, and if so, whether that untaps them.
    fn names_own(&self) -> Option<bool> {
        let (mut answers, mut untaps) = (vec![], false);
        self.asking(|node| {
            if let Node::Choose {
                var,
                chooser: ChoiceBy::Decision { player, .. },
                domain: ChoiceDomain::Objects { .. },
                body,
                ..
            } = node
                && self.seat(player) != Some(false)
            {
                let mut favours = vec![];
                visit_verbs(body, &mut |verb| {
                    untaps |= matches!(verb, Verb::Untap { .. });
                    favours.push(self.favours(verb, *var));
                });
                answers.push(!favours.is_empty() && favours.iter().all(|good| *good));
            }
        });
        (!answers.is_empty() && answers.iter().all(|good| *good)).then_some(untaps)
    }
}

impl Strategy<'_> {
    /// Whether saying yes gives the seat something, costs it nothing and
    /// leaves it a card to draw next turn (CR 104.3c).
    pub(super) fn free(
        &self,
        view: &PermittedView,
        entry: &VisibleStackEntry,
        program: &SpellProgram,
        block: Option<u32>,
        question: &Decision<Viewer>,
    ) -> bool {
        // CR 614.12a, 702.94a: what an entering or drawn card asks meanwhile
        // has that card as its subject, or no instruction of this program.
        let subject = matches!(&question.shape, Shape::Pick { slots, .. }
            if slots.iter().any(|slot| slot.subject.is_some()));
        if subject || block.is_none() {
            return false;
        }
        let reader = Reader::new(view, entry, program, block);
        reader.questions().is_some_and(|questions| {
            !questions.is_empty()
                && questions.iter().all(|question| {
                    let reading = reader.read(question);
                    reading.gives
                        && !reading.costs
                        && (reading.draws == 0 || reading.draws < self.library_count(view))
                })
        })
    }

    /// The seat's own permanents that it is good to name in the pending
    /// choice, the most valuable first.
    pub(in super::super) fn worth_naming(
        &self,
        view: &PermittedView,
        block: Option<u32>,
        decision: &Decision<Viewer>,
    ) -> Vec<u32> {
        let (Some(entry), Some((_, program))) = (view.stack.last(), self.top_program(view)) else {
            return vec![];
        };
        let Some(untaps) = Reader::new(view, entry, program, block).names_own() else {
            return vec![];
        };
        let mut own: Vec<_> = (0..)
            .zip(&decision.candidates)
            .filter_map(|(index, candidate)| {
                let Candidate::Object { object } = candidate else {
                    return None;
                };
                let object = view.objects.iter().find(|o| o.handle == *object)?;
                (in_play(object) && object.controller == view.viewer && (object.tapped || !untaps))
                    .then(|| (index, self.value(object)))
            })
            .collect();
        own.sort_by(|a, b| b.1.cmp(&a.1));
        own.into_iter().map(|(index, _)| index).collect()
    }

    /// CR 700.3: every other card of the offered ones, the most valuable
    /// first, so the piles differ little in number and in worth.
    pub(in super::super) fn even_pile(
        &self,
        view: &PermittedView,
        decision: &Decision<Viewer>,
        offered: &[u32],
    ) -> Vec<u32> {
        let worth = |index: &u32| match decision.candidate(*index) {
            Ok(Candidate::Object { object }) => (view.objects.iter())
                .find(|o| o.handle == *object)
                .map(|o| self.value(o)),
            _ => None,
        };
        let mut cards = offered.to_vec();
        cards.sort_by_key(|index| std::cmp::Reverse(worth(index)));
        cards.into_iter().step_by(2).collect()
    }
}
