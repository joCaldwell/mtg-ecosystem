//! Whether every way to pay a mana cost from the offered sources is the
//! same payment: no color trade-off, no side effect, no restricted mana.
use crate::{ManaPool, ManaSource};
use mtg_contracts::{Color, ManaCost, SourceMarks};
use std::collections::{BTreeMap, BTreeSet};

/// What tells one source from another.
type Signature = (BTreeSet<Color>, SourceMarks);

/// Most count vectors searched before giving up (answering false).
const MAX_VECTORS: usize = 4096;
/// Most mana in a cost the search considers.
const MAX_MANA: usize = 64;

/// True when the pool is empty, the cost has no alternative payment
/// (`alternatives`: convoke, improvise or delve), every option is
/// reversible, costless (no hybrid symbol either), unrestricted, without
/// effects and adds exactly one mana, and exactly one multiset of source
/// signatures (the colors a source can add, and what it is where that is
/// asked) pays the cost.
pub fn equivalent_payments(
    cost: &ManaCost,
    pool: &ManaPool,
    sources: &[ManaSource],
    alternatives: bool,
) -> bool {
    if alternatives || !pool.0.is_empty() || !cost.parts.is_empty() {
        return false;
    }
    let mut classes = BTreeMap::<Signature, usize>::new();
    for source in sources {
        if source.options.is_empty() {
            return false;
        }
        let mut colors = BTreeSet::new();
        let mut marks = SourceMarks::NONE;
        for option in &source.options {
            if !option.reversible
                || option.restricted
                || option.cost.is_some()
                || !option.hybrid.is_empty()
                || !option.effects.is_empty()
                || option.outputs.is_empty()
                || option.outputs.iter().any(|output| output.len() != 1)
            {
                return false;
            }
            colors.extend(option.outputs.iter().flatten().copied());
            marks = marks.union(option.marks.iter().copied().collect());
        }
        *classes.entry((colors, marks)).or_default() += 1;
    }
    let Some(generic) = cost.generic.to_usize() else {
        return false;
    };
    let total = generic + cost.colored.len();
    if total > MAX_MANA {
        return false;
    }
    let classes: Vec<(Signature, usize)> = classes.into_iter().collect();
    let mut used = vec![0; classes.len()];
    let mut paying = 0;
    let mut searched = 0;
    search(
        &classes,
        &cost.colored,
        total,
        0,
        &mut used,
        &mut paying,
        &mut searched,
    );
    searched <= MAX_VECTORS && paying == 1
}

/// Counts, up to two, the vectors `used` of sources per class summing to
/// `left` that cover `colored`, stopping once `searched` passes the cap.
fn search(
    classes: &[(Signature, usize)],
    colored: &[Color],
    left: usize,
    class: usize,
    used: &mut Vec<usize>,
    paying: &mut usize,
    searched: &mut usize,
) {
    if *paying > 1 || *searched > MAX_VECTORS {
        return;
    }
    if class == classes.len() {
        *searched += 1;
        if left == 0 && covers(classes, used, colored) {
            *paying += 1;
        }
        return;
    }
    for n in 0..=classes[class].1.min(left) {
        used[class] = n;
        search(
            classes,
            colored,
            left - n,
            class + 1,
            used,
            paying,
            searched,
        );
    }
    used[class] = 0;
}

/// CR 601.2h: each colored symbol takes a distinct used source that can add
/// its color (bipartite matching by augmenting paths).
fn covers(classes: &[(Signature, usize)], used: &[usize], colored: &[Color]) -> bool {
    let slots: Vec<&BTreeSet<Color>> = classes
        .iter()
        .zip(used)
        .flat_map(|(((colors, _), _), n)| std::iter::repeat_n(colors, *n))
        .collect();
    let mut owner: Vec<Option<usize>> = vec![None; slots.len()];
    fn augment(
        symbol: usize,
        colored: &[Color],
        slots: &[&BTreeSet<Color>],
        owner: &mut [Option<usize>],
        seen: &mut [bool],
    ) -> bool {
        for slot in 0..slots.len() {
            if seen[slot] || !slots[slot].contains(&colored[symbol]) {
                continue;
            }
            seen[slot] = true;
            if owner[slot].is_none_or(|other| augment(other, colored, slots, owner, seen)) {
                owner[slot] = Some(symbol);
                return true;
            }
        }
        false
    }
    (0..colored.len()).all(|symbol| {
        augment(
            symbol,
            colored,
            &slots,
            &mut owner,
            &mut vec![false; slots.len()],
        )
    })
}
