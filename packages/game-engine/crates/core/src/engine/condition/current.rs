//! The binder each site builds, and the measure readers.
use super::{CondCtx, Walk, flag};
use crate::engine::{Binder, Object, Quantity};
use crate::query::{self, Tri};
use mtg_contracts::kir::{Measure, Pred};
use std::collections::BTreeMap;

impl Walk<'_, '_, '_> {
    /// The reader of what the site asks, with the facts the site has.
    pub(super) fn asked(&self) -> Result<Binder<'_>, String> {
        Ok(match self.ctx {
            CondCtx::Static { source, at } => Binder::holding(source, *at),
            CondCtx::Trigger(read) => Binder::triggered(read),
            CondCtx::Resolution { task } => {
                Binder::resolving(self.txn, self.txn.kernel_root()?, Some(task))?
            }
            CondCtx::Activation {
                player,
                source,
                spell,
            } => Binder::sourced(*player, *source).announcing(*spell),
            CondCtx::Rule { controller, source } => Binder::sourced(*controller, *source),
            CondCtx::Entry { entrant } => Binder::entering(entrant),
            CondCtx::Effect {
                source,
                controller,
                recipients,
            } => Binder::lasting(*controller, *source, recipients),
        }
        .binding(&self.vars))
    }

    /// The activation measures (CR 602.5), one of them also read by a
    /// resolving "if" (CR 608.2c) and a static's "as long as" (CR 604.2).
    pub(super) fn measured(&self, measure: &Measure) -> Result<Option<Quantity>, String> {
        let txn = self.txn;
        let (player, source) = match self.ctx {
            CondCtx::Activation { player, source, .. }
            | CondCtx::Rule {
                controller: player,
                source,
            } => (*player, *source),
            CondCtx::Resolution { .. } | CondCtx::Static { .. }
                if matches!(measure, Measure::LifeAboveStarting {}) =>
            {
                (self.ctx.you(txn)?, None)
            }
            _ => return Err("measure has no reader at this site".into()),
        };
        let count = |n: usize| {
            i64::try_from(n)
                .map(Quantity::from)
                .map_err(|_| "condition count limit".to_string())
        };
        let matching = |o: &Object, filter: &Pred| {
            query::matches_battlefield_pred(&txn.object_facts(o), player, filter) == Tri::Yes
        };
        Ok(Some(match measure {
            // CR 201.2a: the most matching permanents with one name in
            // common. An object with no name (CR 708.2a) shares none.
            Measure::SharedName { filter } => {
                let mut names: BTreeMap<&str, usize> = BTreeMap::new();
                for o in txn.state.rules.objects.values() {
                    if matching(o, filter) {
                        for name in txn.object_names(o)? {
                            *names.entry(name).or_default() += 1;
                        }
                    }
                }
                count(names.into_values().max().unwrap_or(0))?
            }
            // CR 103.4: the life total against the configured starting one,
            // never below zero.
            Measure::LifeAboveStarting {} => {
                let mut above = txn.state.rules.players[player.0 as usize].life.clone();
                above.subtract(&txn.prepared.config.initial_life(player));
                above.max(Quantity::zero())
            }
            // CR 305.3: only the active player can play a land.
            Measure::LandsPlayed {} => {
                let rules = &txn.state.rules;
                match rules.active == Some(player) {
                    true => count(rules.turn.lands_played as usize)?,
                    false => Quantity::zero(),
                }
            }
            // CR 400.7: this incarnation's own battlefield entry.
            Measure::SourceEnteredThisTurn {} => {
                flag(txn.entered_this_turn(source.ok_or("measure reads no source")?)?)
            }
        }))
    }
}
