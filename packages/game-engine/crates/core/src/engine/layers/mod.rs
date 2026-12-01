//! The layered derivation (CR 613): one CR 613.8 dependency sorter shared
//! by every layer that orders its effects by dependency, and the CR 613.7m
//! check that refuses a state one controller's simultaneous timestamps
//! would decide. Layer 2 (control) and layer 4 (types) each own a module;
//! layers 5-7 stay with their readers until a consumer needs them here.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
pub(in crate::engine) mod control;
pub(in crate::engine) mod types;

use super::ability_layers::StaticKey;
use super::*;
use mtg_contracts::kir::{Change, Layer};

/// CR 613.8b-c: apply `effects`, given in timestamp order, so that each
/// applies only after every remaining effect it depends on, outside its own
/// dependency loop; re-evaluate after each application. A loop applies in
/// timestamp order. Effect `i` depends on effect `j` (CR 613.8a) when
/// applying `j` changes what `i` applies to or does, read as its
/// `application` in the working state; an inert effect (empty application)
/// changes nothing. `order_matters` reports a CR 613.7m tie between two
/// ready effects; the result is whether any was found.
pub(in crate::engine) fn apply_in_dependency_order<E, S: Clone, A: PartialEq>(
    mut effects: Vec<E>,
    state: &mut S,
    application: impl Fn(&E, &S) -> Result<A, String>,
    inert: impl Fn(&A) -> bool,
    apply: impl Fn(&E, &A, &mut S) -> Result<(), String>,
    order_matters: impl Fn(&[E], usize, usize, &[A], &S) -> Result<bool, String>,
) -> Result<bool, String> {
    let mut ambiguous = false;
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
        // Transitive closure; i is ready when everything it reaches
        // reaches it back (its loop is a sink).
        let mut reach = depends.clone();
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
        let ready: Vec<usize> = (0..n)
            .filter(|&i| (0..n).all(|j| !reach[i][j] || reach[j][i]))
            .collect();
        let pick = *ready.first().ok_or("dependency order is empty")?;
        for &other in &ready[1..] {
            if order_matters(&effects, pick, other, &apps, state)? {
                ambiguous = true;
            }
        }
        let effect = effects.remove(pick);
        apply(&effect, &apps[pick], state)?;
    }
    Ok(ambiguous)
}

impl RulesTxn {
    /// CR 613.7m: the relative timestamps of one controller's simultaneous
    /// objects are that player's choice. The engine asks no such choice, so a
    /// state where that order would decide a layer-4 or layer-6 result is
    /// rejected; objects of different controllers go in APNAP order.
    pub(in crate::engine) fn reject_simultaneous_timestamp_order(&self) -> Result<(), String> {
        const REJECT: &str = "simultaneous timestamps of one controller would decide a continuous effect (CR 613.7m)";
        if self.global_types()?.ambiguous || self.alive_removals_ordered(None)?.1 {
            return Err(REJECT.into());
        }
        let alive = self.alive_removals(None)?;
        if alive.is_empty()
            && !self.any_static_change(None, |c| matches!(c, Change::RemoveKeywords { .. }))
        {
            return Ok(());
        }
        // CR 613.7m: one rank at one timestamp is one controller's tie.
        let rank = |key: StaticKey| self.current(key.source).map(|o| o.keyword_rank).ok();
        for object in self
            .state
            .rules
            .objects
            .values()
            .filter(|o| o.present_on_battlefield())
        {
            let rows = self.static_changes_keyed(object.id, Layer::Ability, None)?;
            for (time, removing, removal) in &rows {
                let removed: Option<&[KeywordAbility]> = match removal {
                    Change::RemoveAllAbilities { .. } => None,
                    Change::RemoveKeywords { keywords } => Some(keywords),
                    _ => continue,
                };
                for (other, granting, grant) in &rows {
                    let overlaps = match (grant, removed) {
                        (Change::AddKeywords { .. } | Change::AddManaAbilities { .. }, None) => {
                            true
                        }
                        (Change::AddKeywords { keywords }, Some(removed)) => {
                            keywords.iter().any(|k| removed.contains(k))
                        }
                        _ => false,
                    };
                    if overlaps
                        && other == time
                        && granting.source != removing.source
                        && rank(*granting) == rank(*removing)
                    {
                        return Err(REJECT.into());
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mtg_contracts::kir::Scope;

    /// CR 613.7m: a simultaneous same-controller color conflict cannot
    /// yield either a guessed ability or a missing static modifier.
    #[test]
    fn pre_e2_layer_read_returns_order_failure() {
        use crate::testkit::{Board, Driver, FixtureCatalog, assert_recoverable};
        use mtg_contracts::kir::{CombatRequirement, Pred, StaticRule};
        let mut catalog = FixtureCatalog::Witness.get().clone();
        let base = catalog
            .definitions
            .iter()
            .find(|d| d.name == "Darksteel Relic")
            .unwrap()
            .clone();
        for (id, name, change) in [
            (
                1,
                "Red layer fixture",
                Change::SetColors {
                    colors: vec![Color::R],
                },
            ),
            (
                2,
                "Blue layer fixture",
                Change::SetColors {
                    colors: vec![Color::U],
                },
            ),
            (
                3,
                "Removal layer fixture",
                Change::RemoveAllAbilities {
                    except_own_grants: false,
                },
            ),
        ] {
            let mut definition = base.clone();
            definition.oracle_id = format!("00000000-0000-4000-8000-00000000000{id}");
            definition.name = name.into();
            definition.source_labels = None;
            definition.static_abilities.push(StaticAbility {
                functioning_zone: FunctioningZone::Battlefield,
                effect: StaticEffect::continuous(
                    Scope::Matching {
                        filter: Pred::creatures(),
                    },
                    vec![change],
                ),
            });
            if id == 1 {
                definition.static_abilities.push(StaticAbility {
                    functioning_zone: FunctioningZone::Battlefield,
                    effect: StaticEffect::Rule {
                        rule: StaticRule::Combat {
                            affects: Scope::Matching {
                                filter: Pred::creatures(),
                            },
                            requirement: CombatRequirement::CantAttack,
                        },
                        condition: None,
                    },
                });
            }
            definition.capabilities = definition.requirements();
            catalog.definitions.push(definition);
        }
        catalog
            .definitions
            .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        let prepared = Board::new(catalog, "layer-read-order-failure")
            .permanent_or_hand("Red layer fixture", 0, 0, false)
            .permanent_or_hand("Blue layer fixture", 0, 0, false)
            .permanent_or_hand("Removal layer fixture", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .libraries("Forest", 2)
            .prepare();
        for mode in [
            TraceMode::Off,
            TraceMode::Compact,
            TraceMode::Stream,
            TraceMode::Detailed,
        ] {
            for quantum in [1, u64::MAX] {
                let mut game = Game::with_trace(prepared.clone(), mode);
                Driver::request(&mut game, quantum);
                assert_recoverable((&game).into());
                let object = Driver::object(&game, 3);
                let mut stage = RulesTxn::fork(&game);
                let before = game.state_digest().unwrap();
                let timestamp = stage.allocate_timestamp(None).unwrap();
                let entrant = stage.new_zone_object(
                    object,
                    PlayerId(0),
                    Zone::Battlefield,
                    false,
                    Some(timestamp),
                    &Default::default(),
                );
                let entrant_id = entrant.id;
                stage.rules_mut().objects.insert(object.card, entrant);
                let expected = "simultaneous continuous setters require timestamp order";
                assert_eq!(stage.printed_abilities_lost(object).unwrap_err(), expected);
                assert_eq!(
                    stage.combat_statics(entrant_id, None).unwrap_err(),
                    expected
                );
                assert_eq!(
                    stage
                        .static_changes_keyed(object, Layer::Ability, None)
                        .unwrap_err(),
                    expected
                );
                assert_eq!(
                    game.move_object(object, Zone::Battlefield).unwrap_err(),
                    expected
                );
                assert_eq!(game.state_digest().unwrap(), before);
            }
        }
    }
}
