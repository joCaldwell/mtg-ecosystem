//! Tree walking, child addressing, and continuation provenance for [`Cond`] and [`Node`].
use crate::kir::{
    Domain, Verb, distributes_object_actions, distributes_player_actions, reads_past,
};

use super::{ChoiceBy, ChoiceDomain, Cond, Edges, Node};

impl Cond {
    /// Calls `visit` on this condition, then on every condition beneath it
    /// in written order, stopping at the first error.
    pub fn try_walk<'a, E>(
        &'a self,
        visit: &mut impl FnMut(&'a Self) -> Result<(), E>,
    ) -> Result<(), E> {
        visit(self)?;
        match self {
            Self::Not { condition } | Self::AnyPlayer { condition, .. } => {
                condition.try_walk(visit)
            }
            Self::All { conditions } => conditions.iter().try_for_each(|c| c.try_walk(visit)),
            Self::Compare { .. }
            | Self::Among { .. }
            | Self::Exists { .. }
            | Self::Satisfies { .. }
            | Self::Designated { .. }
            | Self::Measured { .. }
            | Self::Past { .. }
            | Self::DeclaredAttackers { .. }
            | Self::CurrentPhase { .. }
            | Self::DayNight { .. }
            | Self::ChoseWord { .. } => Ok(()),
        }
    }

    /// Whether this condition or any condition beneath it satisfies
    /// `wanted`.
    pub fn any_cond(&self, wanted: &mut impl FnMut(&Self) -> bool) -> bool {
        self.try_walk(&mut |c| if wanted(c) { Err(()) } else { Ok(()) })
            .is_err()
    }
}

impl Edges {
    /// Every child.
    pub const ALL: Self = Self {
        options: true,
        triggers: true,
    };
    /// What this resolution performs: no trigger program.
    pub const RESOLUTION: Self = Self {
        options: true,
        triggers: false,
    };
    /// Bodies only: no instruction option and no trigger program.
    pub const BODIES: Self = Self {
        options: false,
        triggers: false,
    };
}

/// The one list of a node's children, in written order. Every recursive
/// node walk goes through it, so a new variant names its children here
/// only. `$iter` is `iter` or `iter_mut`, and `$programs` the same for the
/// programs of an ability.
macro_rules! node_children {
    ($node:expr, $edges:expr, $iter:ident, $programs:ident, $visit:expr) => {{
        let mut visit = $visit;
        match $node {
            Node::Do(_) => {}
            Node::Seq(nodes) => {
                for node in nodes.$iter() {
                    visit(node)?;
                }
            }
            Node::If {
                then, otherwise, ..
            } => {
                visit(then)?;
                if let Some(otherwise) = otherwise {
                    visit(otherwise)?;
                }
            }
            Node::Choose { domain, body, .. } => {
                if $edges.options
                    && let ChoiceDomain::Instructions { options } = domain
                {
                    for option in options.$iter() {
                        visit(option)?;
                    }
                }
                visit(body)?;
            }
            Node::Keep { node, .. }
            | Node::Optional { node, .. }
            | Node::Attempt { node, .. }
            | Node::UnlessPays { node, .. }
            | Node::IfPays { node, .. }
            | Node::BindObjects { body: node, .. }
            | Node::ForEach { body: node, .. }
            | Node::Perform { body: node, .. }
            | Node::Inspect { body: node, .. }
            | Node::Repeat { body: node, .. } => visit(node)?,
            Node::Delayed { ability, .. } => {
                if $edges.triggers {
                    for program in ability.$programs() {
                        for crate::Instruction::Kernel { node, .. } in program.instructions.$iter()
                        {
                            visit(node)?;
                        }
                    }
                }
            }
            Node::Reflexive { program, modal, .. } => {
                if $edges.triggers {
                    let modes = modal.$iter().flat_map(|modal| modal.selections.$iter());
                    let modes = modes.flat_map(|(_, program)| program.instructions.$iter());
                    for crate::Instruction::Kernel { node, .. } in
                        program.instructions.$iter().chain(modes)
                    {
                        visit(node)?;
                    }
                }
            }
        }
        Ok(())
    }};
}

impl Node {
    /// The node a [`Self::Keep`] names, or this node.
    pub fn unnamed(&self) -> &Self {
        match self {
            Self::Keep { node, .. } => node,
            node => node,
        }
    }

    /// The entry this node saves ([`Self::Keep`]).
    pub fn kept(&self) -> Option<u32> {
        match self {
            Self::Keep { id, .. } => Some(*id),
            _ => None,
        }
    }

    /// Names this node `id` ([`Self::Keep`]).
    pub fn keep(self, id: u32) -> Self {
        Self::Keep {
            id,
            node: Box::new(self),
        }
    }

    /// Whether any verb of this tree, including the programs of its
    /// delayed and reflexive triggers, satisfies `wanted`.
    pub fn any_verb(&self, wanted: &mut impl FnMut(&Verb) -> bool) -> bool {
        self.any_node(&mut |node| matches!(node, Self::Do(verb) if wanted(verb)))
    }

    /// Whether this node or any node beneath it, including the programs
    /// of its delayed and reflexive triggers, satisfies `wanted`.
    pub fn any_node(&self, wanted: &mut impl FnMut(&Self) -> bool) -> bool {
        self.any_along(Edges::ALL, wanted)
    }

    /// Visits this node and every node beneath it in [`Self::any_node`]'s
    /// order, including the programs of its delayed and reflexive triggers.
    pub fn each_node<'a>(&'a self, visit: &mut impl FnMut(&'a Self)) {
        let Ok(()) = self.try_walk(Edges::ALL, &mut |node| {
            visit(node);
            Ok::<(), std::convert::Infallible>(())
        });
    }

    /// Whether this node or any node beneath it along `edges` satisfies
    /// `wanted`.
    pub fn any_along(&self, edges: Edges, wanted: &mut impl FnMut(&Self) -> bool) -> bool {
        self.try_walk(edges, &mut |node| {
            if wanted(node) { Err(()) } else { Ok(()) }
        })
        .is_err()
    }

    /// Calls `visit` on this node, then on every node beneath it along
    /// `edges`, in written order, stopping at the first error.
    pub fn try_walk<'a, E>(
        &'a self,
        edges: Edges,
        visit: &mut impl FnMut(&'a Self) -> Result<(), E>,
    ) -> Result<(), E> {
        visit(self)?;
        node_children!(self, edges, iter, programs, |child: &'a Self| child
            .try_walk(edges, visit))
    }

    /// Calls `visit` on each child of this node along `edges`, in written
    /// order, stopping at the first error. The caller recurses.
    pub fn try_children_mut<E>(
        &mut self,
        edges: Edges,
        visit: &mut impl FnMut(&mut Self) -> Result<(), E>,
    ) -> Result<(), E> {
        node_children!(self, edges, iter_mut, programs_mut, |child: &mut Self| {
            visit(child)
        })
    }

    /// The kernel's one node address: child `index` of this node. A `Seq`
    /// member is its position; `If` is `then` at 0 and `otherwise` at 1;
    /// option `i` of an instruction choice is at `i + 1` (CR 608.2d), its
    /// (empty) body at 0; every other body is at 0. A name adds no address:
    /// the child is the named node.
    pub fn child(&self, index: u32) -> Option<&Self> {
        self.written_child(index).map(Self::unnamed)
    }

    /// [`Self::child`] as written, with its name.
    pub fn written_child(&self, index: u32) -> Option<&Self> {
        match self.unnamed() {
            Self::Seq(nodes) => nodes.get(index as usize),
            Self::If {
                then, otherwise, ..
            } => match index {
                0 => Some(then.as_ref()),
                1 => otherwise.as_deref(),
                _ => None,
            },
            Self::Choose {
                domain: ChoiceDomain::Instructions { options },
                ..
            } if index > 0 => options.get(index as usize - 1),
            Self::BindObjects { body, .. }
            | Self::ForEach { body, .. }
            | Self::Choose { body, .. }
            | Self::Perform { body, .. }
            | Self::Inspect { body, .. }
            | Self::Optional { node: body, .. }
            | Self::Attempt { node: body, .. }
            | Self::UnlessPays { node: body, .. }
            | Self::IfPays { node: body, .. }
            | Self::Repeat { body, .. }
                if index == 0 =>
            {
                Some(body.as_ref())
            }
            _ => None,
        }
    }

    /// The node at `path` beneath this one, by [`Node::child`].
    pub fn at(&self, path: &[u32]) -> Option<&Self> {
        path.iter()
            .try_fold(self.unnamed(), |node, &index| node.child(index))
    }

    /// The entry the node at `path` saves, when it is named.
    pub fn kept_at(&self, path: &[u32]) -> Option<u32> {
        match path.split_last() {
            None => self.kept(),
            Some((index, above)) => self.at(above)?.written_child(*index)?.kept(),
        }
    }

    /// The step this tree saves as `id`, with its address.
    pub fn find_kept(&self, id: u32) -> Option<(Vec<u32>, &Self)> {
        if self.kept() == Some(id) {
            return Some((vec![], self));
        }
        (0..)
            .map_while(|index| self.written_child(index).map(|child| (index, child)))
            .find_map(|(index, child)| {
                let (mut path, named) = child.find_kept(id)?;
                path.insert(0, index);
                Some((path, named))
            })
    }

    /// The node at `path` when every node above it performs its child at
    /// most once per performance of this root: a `Seq` member, an `If`
    /// branch, or the body of an optional or paid action. The root may
    /// also be a player- or object-distributing `ForEach`, which the kernel
    /// performs as one action across its members (CR 608.2e, 608.2h), or a coin flip's,
    /// die roll's or decided value's body, performed once (CR 705.1, 706.1,
    /// 608.2d), or the tokens or control a choice of exactly one opponent gives
    /// that player, through the choice and its `ForEach` together
    /// (CR 608.2d, 104.2a), or the effect one chosen object is saved in
    /// ([`Self::installs_for_chosen_object`]). Other iterating
    /// and choice bodies (`ForEach`, `Choose`, `Inspect`) bind per member
    /// and are not addressed here. A durable result (a token or a resolved effect)
    /// records this address as its provenance (CR 111.1, 611.2).
    pub fn performed_once_at(&self, path: &[u32]) -> Option<&Self> {
        self.performed_at(path, false)
    }

    /// CR 608.2c, 111.1: [`Self::performed_once_at`], also through a
    /// repeat's passes, when the node there creates tokens from a fixed
    /// recipe ([`Verb::fixed_token_recipe`]): every pass makes the same
    /// tokens, so the address names their recipe.
    pub fn repeated_recipe_at(&self, path: &[u32]) -> Option<&Self> {
        self.performed_at(path, true)
            .filter(|node| node.verb().is_some_and(Verb::fixed_token_recipe))
    }

    fn performed_at(&self, path: &[u32], through_repeat: bool) -> Option<&Self> {
        let root = self.unnamed();
        let mut node = root;
        let mut chosen = false;
        for (depth, &index) in path.iter().enumerate() {
            let choice = std::mem::replace(&mut chosen, node.acts_once_for_chosen_opponent());
            let once = match node {
                Self::Repeat { .. } => through_repeat,
                // CR 608.2d: one chosen opponent; the next node is its `ForEach`.
                Self::Choose { .. } if chosen => true,
                Self::ForEach { .. } if choice || node.creates_after_controller_declines() => true,
                Self::Choose { .. } if depth == 0 && root.distributes_selection() => true,
                // CR 608.2d: one selection of objects performs its body once.
                Self::Choose {
                    domain: ChoiceDomain::Objects { .. },
                    ..
                } => true,
                Self::Seq(_)
                | Self::BindObjects { .. }
                | Self::If { .. }
                | Self::Optional { .. }
                | Self::Attempt { .. }
                | Self::UnlessPays { .. }
                | Self::IfPays { .. }
                | Self::Inspect { .. } => true,
                // CR 705.1, 706.1: one flip or roll performs its body once;
                // CR 608.2d: so does one decided value; `index` names the one
                // option chosen between instructions.
                Self::Choose {
                    chooser: ChoiceBy::Random { .. } | ChoiceBy::Decision { .. },
                    domain: ChoiceDomain::Value { .. } | ChoiceDomain::Instructions { .. },
                    ..
                } => true,
                // CR 701.38a: one vote performs its body once; CR 101.4:
                // so do the choices made for each player.
                Self::Choose {
                    chooser: ChoiceBy::Each { .. },
                    ..
                } => true,
                Self::ForEach {
                    var,
                    over: Domain::Players { .. },
                    body,
                } => {
                    depth == 0 && distributes_player_actions(*var, body)
                        || depth == 1
                            && (matches!(root, Self::Seq(_)) || root.distributes_selection())
                            && node.distributes_tokens()
                }
                Self::ForEach {
                    var,
                    over: Domain::Objects { .. },
                    body,
                } => {
                    depth == 0 && distributes_object_actions(*var, body)
                        || depth == 1
                            && matches!(root, Self::Seq(_))
                            && node.returned_to_owners().is_some()
                }
                _ => false,
            };
            if !once {
                return None;
            }
            node = node.child(index)?;
        }
        Some(node)
    }

    /// The verb of a single-action node, whether or not it is named.
    pub fn verb(&self) -> Option<&Verb> {
        match self.unnamed() {
            Self::Do(verb) => Some(verb),
            _ => None,
        }
    }

    /// Whether the kernel's control task performs this instruction: a
    /// control node, a named action (its entry is recorded there), or an
    /// action that reads an entry.
    pub fn uses_continuation(&self) -> bool {
        match self {
            Self::Seq(_) | Self::Keep { .. } | Self::BindObjects { .. } => true,
            Self::Optional { .. }
            | Self::Attempt { .. }
            | Self::If { .. }
            | Self::ForEach { .. }
            | Self::Choose { .. }
            | Self::Perform { .. }
            | Self::Inspect { .. }
            | Self::UnlessPays { .. }
            | Self::IfPays { .. }
            | Self::Repeat { .. } => true,
            Self::Reflexive { .. } => true,
            Self::Do(_) => reads_past(self),
            Self::Delayed { .. } => false,
        }
    }
}
