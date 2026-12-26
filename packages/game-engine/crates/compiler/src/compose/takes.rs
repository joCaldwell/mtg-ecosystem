//! CR 603.7c: what a created trigger's text takes of the ability creating it
//! ([`kir::Take`]). The text asks for an entry as the block account names it;
//! each entry gets one name, whoever asks.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use mtg_contracts::{Instruction, kir};

use crate::Context;
use crate::operands::EventRoles;
use crate::references;
use crate::rules::{StepCx, copies_linked, library_owner, step_supply};

/// Where an entry comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The creator's instruction at this index.
    Step(usize),
    Event(kir::EventObjectRole),
    /// The creator's target slot.
    Target(kir::TargetUse),
    /// The card the creator's own Aura became.
    Successor,
    /// CR 118.10: what a term of the creator's cost took.
    Cost(Option<u8>),
}

/// What a step of the creator leaves.
#[derive(Clone, Debug)]
pub(crate) struct Left {
    pub(crate) supply: kir::Supply,
    /// Whether the step put or made it there.
    pub(crate) made: bool,
    /// Whether the step copied linked cards.
    pub(crate) linked: bool,
    /// Whether it came from your library.
    pub(crate) yours: bool,
}

/// What an ability offers the trigger it creates.
#[derive(Debug)]
pub(crate) struct Creator {
    /// The instruction each step of the block lowered to.
    steps: HashMap<String, usize>,
    /// Each instruction the trigger's text can name.
    done: Vec<Option<(kir::Node, Option<Left>)>>,
    event: EventRoles,
    /// The slot of each announced selection, and whether it is a permanent.
    targets: BTreeMap<String, (u32, bool)>,
}

impl Creator {
    pub(crate) fn of(cx: &StepCx<'_>) -> Self {
        let instructions = &cx.program.instructions;
        let done = (0..instructions.len()).map(|index| {
            let Instruction::Kernel { node, source_block } = &instructions[index];
            (index >= cx.floor.instructions && *source_block == cx.source_block).then(|| {
                let supply = step_supply(instructions, index);
                (node.clone(), supply.map(|supply| left(node, supply)))
            })
        });
        let targets = (cx.slots.iter())
            .filter(|(_, slot)| **slot as usize >= cx.floor.targets)
            .filter_map(|(selection, &slot)| {
                let permanent = cx.program.targets.get(slot as usize)?.permanent();
                Some((selection.clone(), (slot, permanent.is_some())))
            });
        Self {
            steps: references::lowered_steps(),
            done: done.collect(),
            event: match cx.context {
                Context::Triggered => cx.event,
                _ => EventRoles::default(),
            },
            targets: targets.collect(),
        }
    }
}

/// CR 400.7j, 603.7c: what of `supply` the created trigger takes. The entry
/// itself knows the zone the step put its objects in.
fn left(node: &kir::Node, supply: kir::Supply) -> Left {
    use kir::{Home, ZoneExpr};
    let (home, made) = match supply.home {
        Home::Stay => (Home::Stay, node.unnamed().controller_creation().is_some()),
        Home::Reached(ZoneExpr::Battlefield) => (Home::Stay, true),
        Home::Reached(ZoneExpr::Exile) => (Home::Public, false),
        home => (home, false),
    };
    let one = supply.one;
    Left {
        supply: kir::Supply { one, home },
        made,
        linked: copies_linked(node),
        yours: library_owner(node).is_some_and(mtg_contracts::kir::PlayerExpr::is_you),
    }
}

/// The entries one created trigger takes.
#[derive(Debug, Default)]
pub(crate) struct Takes {
    creator: Option<Rc<Creator>>,
    taken: RefCell<Vec<(u32, Source)>>,
}

impl Takes {
    /// `known`: the entries it is already known to take, named from zero.
    pub(crate) fn new(creator: Option<Rc<Creator>>, known: &[Source]) -> Self {
        Self {
            creator,
            taken: RefCell::new((0..).zip(known.iter().copied()).collect()),
        }
    }

    pub(crate) fn entries(&self) -> Vec<(u32, Source)> {
        self.taken.borrow().clone()
    }

    /// The name of the entry from `source`. One not known before gets a name
    /// no step of the text has.
    pub(crate) fn take(&self, source: Source) -> u32 {
        let mut taken = self.taken.borrow_mut();
        let known = taken.iter().find(|(_, from)| *from == source);
        known.map(|(id, _)| *id).unwrap_or_else(|| {
            let id = u32::MAX - taken.len() as u32;
            taken.push((id, source));
            id
        })
    }

    /// The creator's instruction for the archive path `step`, what it left,
    /// whether it put or made that there, and whether that copies linked cards.
    pub(crate) fn step(&self, step: &str) -> Option<(usize, Left)> {
        let creator = self.creator.as_ref()?;
        let index = *creator.steps.get(step)?;
        Some((index, creator.done.get(index)?.as_ref()?.1.clone()?))
    }

    /// The creator's instruction for the archive path `step`.
    pub(crate) fn done(&self, step: &str) -> Option<(usize, &kir::Node)> {
        let creator = self.creator.as_ref()?;
        let index = *creator.steps.get(step)?;
        Some((index, &creator.done.get(index)?.as_ref()?.0))
    }

    /// CR 400.7f, 603.7c: the card its creator's own Aura became. `None` for
    /// a text no other ability creates.
    pub(crate) fn source_successor(&self) -> Option<u32> {
        (self.creator.as_ref()).map(|_| self.take(Source::Successor))
    }

    /// Whether another ability creates this text (CR 603.7).
    pub(crate) fn created(&self) -> bool {
        self.creator.is_some()
    }

    /// The creator's slot for `selection`, and whether it is a permanent.
    pub(crate) fn target(&self, selection: &str) -> Option<(u32, bool)> {
        self.creator.as_ref()?.targets.get(selection).copied()
    }

    /// CR 400.7e: the role an object of the creator's event has for the
    /// created trigger: the permanent itself, or for one that `departed` the
    /// `card` it became.
    pub(crate) fn event(
        &self,
        role: kir::EventObjectRole,
        departed: bool,
        card: bool,
    ) -> Option<kir::EventObjectRole> {
        let event = self.creator.as_ref()?.event;
        if departed {
            let next = kir::EventObjectRole::ZoneChangeSuccessor;
            return (card && event.supplies_object(next)).then_some(next);
        }
        event.supplies_battlefield_object(role).then_some(role)
    }
}
