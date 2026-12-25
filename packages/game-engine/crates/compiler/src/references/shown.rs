//! CR 701.20a, 701.20e: the cards the steps of the block lowering now show,
//! and the picks among them.

use mtg_contracts::kir::{Amount, PlayerExpr, Pred, Ref, SetExpr};

use super::queries::object;
use super::{BLOCK, step_path};
use crate::ast;
use crate::resolution::vocabulary::{Past, RefEntry, ResolvedRef};

/// Cards a step shows or picks, which later steps read.
#[derive(Clone)]
pub(crate) struct Shown {
    /// What binds them.
    pub(crate) var: u32,
    /// Whose cards they are.
    pub(crate) owner: PlayerExpr,
    /// CR 701.20e: the one player who sees them; `None` once revealed.
    pub(crate) looker: Option<PlayerExpr>,
    /// The words that name who looked, which later steps repeat.
    pub(crate) who: Option<ast::PlayerRef>,
    /// CR 402.3: whether they are a whole hand.
    pub(crate) hand: bool,
    /// How many there are at most, when that number is fixed.
    pub(crate) count: Option<u32>,
    /// The cards they were picked from.
    pub(crate) from: Option<u32>,
    /// Whether a player chose them, not only where a reveal stopped.
    pub(crate) chosen: bool,
    /// Whether the step that picked them is sure to take them away.
    pub(crate) gone: bool,
}

impl Shown {
    /// The cards of `owner` revealed under `var`.
    pub(crate) fn new(var: u32, owner: PlayerExpr) -> Self {
        Self {
            var,
            owner,
            looker: None,
            who: None,
            hand: false,
            count: None,
            from: None,
            chosen: false,
            gone: false,
        }
    }

    /// Shown to `looker` alone.
    pub(crate) fn seen_by(self, looker: Option<PlayerExpr>) -> Self {
        Self { looker, ..self }
    }

    pub(crate) fn found_by(self, who: &ast::PlayerRef) -> Self {
        Self {
            who: Some(who.clone()),
            ..self
        }
    }

    pub(crate) fn hand(self, hand: bool) -> Self {
        Self { hand, ..self }
    }

    pub(crate) fn counted(self, count: &Amount) -> Self {
        let count = count.as_fixed().and_then(mtg_contracts::Quantity::to_u32);
        Self { count, ..self }
    }

    /// CR 107.1c: at most how many "any number" of them are.
    pub(crate) fn total(&self) -> Amount {
        match self.count {
            Some(count) => Amount::fixed(i64::from(count)),
            None => Amount::Count { set: self.set() },
        }
    }

    /// Every one of them, where it was shown. What a group picked is each
    /// one's own cards (CR 701.23i).
    pub(crate) fn set(&self) -> SetExpr {
        match self.looker.as_ref().is_some_and(PlayerExpr::is_group) {
            true => SetExpr::Pool {
                pool: Ref::BoundVar { id: self.var },
            },
            false => SetExpr::shown(self.var, Pred::default()),
        }
    }

    /// A pick bound to `var` among these.
    pub(crate) fn pick(&self, var: u32) -> Self {
        Self {
            from: Some(self.var),
            ..Self::new(var, self.owner.clone()).seen_by(self.looker.clone())
        }
    }
}

fn record(path: Option<String>, shown: Shown) {
    BLOCK.with(|block| {
        if let Some(table) = block.borrow_mut().as_mut() {
            // What has no place in the text is still among the picks.
            let path = path.unwrap_or_else(|| format!("#{}", shown.var));
            table.shown.insert(path, shown);
        }
    });
}

/// `step`, lowered now, shows these cards, or, at a field of it, those it
/// stops at or finds.
pub(crate) fn shows(step: &ast::Effect, field: &str, shown: Shown) {
    record(step_path(step).map(|path| path + field), shown);
}

/// CR 608.2c-d: `shown` binds the cards the selection printed at `what`
/// picked, which the account names as its result ("put it into your hand"
/// after "reveal a card from among them").
pub(crate) fn picks(what: &ast::ObjectRef, shown: Shown) {
    record(super::path(what), shown);
}

/// CR 608.2c, 701.20a: the shown cards the account resolved `what` to.
pub(crate) fn shown(what: &ast::ObjectRef) -> Option<Shown> {
    let past = super::step_result(what)?;
    shown_at(past.objects()?)
}

/// The shown cards the account's answer names.
pub(crate) fn shown_past(answer: &super::Resolved) -> Option<Shown> {
    shown_at(answer.past()?.objects()?)
}

fn shown_at(at: &str) -> Option<Shown> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let shown = &block.as_ref()?.shown;
        // The cards a step picks at random are its operand's own.
        (shown
            .get(at)
            .or_else(|| shown.get(at.strip_suffix("/what")?)))
        .cloned()
    })
}

/// The cards bound to `var`.
pub(crate) fn shown_as(var: u32) -> Option<Shown> {
    find(|shown| shown.var == var).pop()
}

/// The picks among the cards bound to `pool` so far, in order.
pub(crate) fn picked_from(pool: u32) -> Vec<Shown> {
    find(|shown| shown.from == Some(pool))
}

/// CR 701.20a: the cards of "revealed this way", those the block's one
/// public reveal shows.
pub(crate) fn revealed_this_way() -> Option<Shown> {
    let mut revealed = find(|shown| shown.looker.is_none() && shown.from.is_none());
    revealed.pop().filter(|_| revealed.is_empty())
}

/// The block's last inspection of `player`'s hand.
pub(crate) fn shown_hand(player: &PlayerExpr) -> Option<u32> {
    let hand = find(|shown| shown.hand && shown.owner == *player).pop()?;
    Some(hand.var)
}

fn find(of: impl Fn(&Shown) -> bool) -> Vec<Shown> {
    BLOCK.with(|block| {
        let block = block.borrow();
        let all = block.as_ref().map(|table| table.shown.values());
        let mut found: Vec<_> = all
            .into_iter()
            .flatten()
            .filter(|shown| of(shown))
            .cloned()
            .collect();
        found.sort_by_key(|shown| shown.var);
        // A step and its selection may both name one pick.
        found.dedup_by_key(|shown| shown.var);
        found
    })
}

/// Run `lower` over a prefix of the block again. It shows and picks anew,
/// and leaves what the block's first lowering did as it was.
pub(crate) fn lowered_again<T>(lower: impl FnOnce() -> T) -> T {
    let swap = |shown| {
        BLOCK.with(|block| match block.borrow_mut().as_mut() {
            Some(table) => std::mem::replace(&mut table.shown, shown),
            None => Default::default(),
        })
    };
    let first = swap(Default::default());
    let again = lower();
    swap(first);
    again
}

/// CR 107.3i: whether more than one step reads the X of the sentence that
/// begins with `first`, by its `readers` or, where only the start of it is
/// lowered again, by those it had at first.
pub(crate) fn reads_again(first: &ast::Effect, readers: usize) -> bool {
    let Some(path) = step_path(first).filter(|_| readers > 0) else {
        return readers > 1;
    };
    BLOCK.with(|block| match block.borrow_mut().as_mut() {
        Some(table) if readers > 1 => {
            table.rereads.insert(path);
            true
        }
        Some(table) => table.rereads.contains(&path),
        None => readers > 1,
    })
}

/// CR 608.2c: the group `what`, when the account resolved it to "the rest",
/// is the rest of.
pub(crate) fn rest_of(what: &ast::ObjectRef) -> Option<String> {
    let RefEntry::Ref(entry) = object(what)?.entry else {
        return None;
    };
    match *entry.r#ref {
        ResolvedRef::Past(Past::Rest(of)) => Some(of),
        _ => None,
    }
}

/// The shown cards `what` is the rest of.
pub(crate) fn shown_rest(what: &ast::ObjectRef) -> Option<Shown> {
    shown_at(&rest_of(what)?)
}
