//! The layered derivation (CR 613): one CR 613.8 dependency sorter shared
//! by every layer that orders its effects by dependency. Layer 2 (control)
//! and layer 4 (types) each own a module; layers 5-7 stay with their readers
//! until a consumer needs them here.
//!
//! CR 613.7m lets a player order their own simultaneous objects. The engine
//! asks no such choice: every layer takes them in object-table order.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(in crate::engine) mod control;
pub mod types;

/// CR 613.8b-c: apply `effects`, given in timestamp order, so that each
/// applies only after every remaining effect it depends on, outside its own
/// dependency loop; re-evaluate after each application. A loop applies in
/// timestamp order. Effect `i` depends on effect `j` (CR 613.8a) when
/// applying `j` changes what `i` applies to or does, read as its
/// `application` in the working state; an inert effect (empty application)
/// changes nothing.
pub(in crate::engine) fn apply_in_dependency_order<E, S: Clone, A: PartialEq>(
    mut effects: Vec<E>,
    state: &mut S,
    application: impl Fn(&E, &S) -> Result<A, String>,
    inert: impl Fn(&A) -> bool,
    apply: impl Fn(&E, &A, &mut S) -> Result<(), String>,
) -> Result<(), String> {
    while !effects.is_empty() {
        let apps = effects
            .iter()
            .map(|e| application(e, state))
            .collect::<Result<Vec<_>, _>>()?;
        let n = effects.len();
        let mut depends = vec![vec![false; n]; n];
        for j in 0..n {
            if inert(&apps[j]) {
                continue;
            }
            let mut after = state.clone();
            apply(&effects[j], &apps[j], &mut after)?;
            for i in (0..n).filter(|i| *i != j) {
                depends[i][j] = application(&effects[i], &after)? != apps[i];
            }
        }
        let pick = next_effect(depends)?;
        let effect = effects.remove(pick);
        apply(&effect, &apps[pick], state)?;
    }
    Ok(())
}

/// CR 613.8b: first ready effect in timestamp order, ignoring dependencies within a loop.
pub(in crate::engine) fn next_effect(mut reach: Vec<Vec<bool>>) -> Result<usize, String> {
    // Transitive closure; i is ready when everything it reaches
    // reaches it back (its loop is a sink).
    let n = reach.len();
    for k in 0..n {
        let via = reach[k].clone();
        for row in &mut reach {
            if row[k] {
                for (cell, through) in row.iter_mut().zip(&via) {
                    *cell |= *through;
                }
            }
        }
    }
    (0..n)
        .find(|&i| (0..n).all(|j| !reach[i][j] || reach[j][i]))
        .ok_or("dependency order is empty".into())
}
