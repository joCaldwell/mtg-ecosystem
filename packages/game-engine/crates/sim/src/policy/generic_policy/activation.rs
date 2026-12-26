//! Activated ability selection and optional resolution-effect choices.

use std::collections::BTreeSet;

use crate::policy::{
    Action, Decision, PaymentAction, Quantity, Strategy, TurnStep, Viewer, Zone, available_tap,
    mana_policy,
};
use mtg_contracts::{
    Definition, FunctioningZone, Instruction as I, fixed, kernel, kir, source_object,
};
use mtg_core::{
    ActivatedAbilityIdentity, PermittedView, VisibleObject, VisibleStackEntry, VisibleStackTarget,
};

/// The most times a turn a seat uses one ability of one object, which
/// another permanent can make free.
const MAX_USES: usize = 16;

/// The most times a turn a seat says yes to one ability's choice, which can
/// make itself come back for nothing (CR 733.2a).
const MAX_YES: usize = 50;

impl Strategy<'_> {
    /// [`Self::wants_effect`], until the same ability asked too often.
    pub(in super::super) fn optional_effect(
        &mut self,
        v: &PermittedView,
        block: Option<u32>,
        question: &Decision<Viewer>,
    ) -> bool {
        let wanted = self.wants_effect(v, block, question);
        let Some((d, _)) = self.top_program(v).filter(|_| wanted) else {
            return false;
        };
        let asked = (v.turn.number, v.viewer, d.oracle_id.clone(), block);
        let said = &mut self.memory.said_yes;
        said.retain(|(turn, ..)| *turn == v.turn.number);
        let again = said.iter().filter(|earlier| **earlier == asked).count() < MAX_YES;
        if again {
            said.push(asked);
        }
        again
    }

    fn wants_effect(
        &self,
        v: &PermittedView,
        block: Option<u32>,
        question: &Decision<Viewer>,
    ) -> bool {
        let Some(s) = v.stack.last() else {
            return false;
        };
        let Some((d, p)) = self.top_program(v) else {
            return false;
        };

        // CR 118.12a, 702.21a: an opponent's ward or "counter target spell
        // unless its controller pays" would counter our spell or ability.
        // Pay its generic mana when this view can fund it, and its life only
        // while at least twice that much life remains.
        if s.controller != v.viewer
            && bought(p, block).any(|(pay, paid, node)| {
                let ours = match node {
                    kir::Node::Do(kir::Verb::Counter { what, .. }) => match what {
                        kir::Ref::EventStackObject => true,
                        kir::Ref::Target { slot, .. } => aims_at_ours(v, s, *slot),
                        _ => false,
                    },
                    _ => false,
                };
                if paid || !ours {
                    return false;
                }
                if let Some(mana) = pay.price.fixed_mana() {
                    return mana_policy::plan_for(self.catalog, v, mana, None).is_some();
                }
                match pay.price.sole_term() {
                    Some(kir::CostTerm::Life(n)) if let Some(value) = n.fixed() => {
                        v.players.iter().any(|r| {
                            let mut doubled = value.clone();
                            doubled.add(value);
                            r.player == v.viewer && r.life >= doubled
                        })
                    }
                    _ => false,
                }
            })
        {
            return true;
        }

        if self.free(v, s, p, block, question) {
            return true;
        }

        // The mana window already plans and spends the exact colored cost.
        // Open it only when it funds our conditional benefit or avoids an
        // opponent's effect.
        if bought(p, block).any(|(pay, paid, _)| {
            paid == (s.controller == v.viewer)
                && pay.price.fixed_mana().is_some_and(|mana| {
                    !mana.colored.is_empty()
                        && mana_policy::plan_for(self.catalog, v, mana, None).is_some()
                })
        }) {
            return true;
        }

        let optional_slots = p
            .instructions
            .iter()
            .filter(|i| block.is_none_or(|b| i.source_block() == b))
            .filter_map(|i| i.target_destroy())
            .filter_map(|(slot, optional, _, _)| optional.then_some(slot))
            .collect::<BTreeSet<_>>();
        s.targets
            .iter()
            .enumerate()
            .filter(|(slot, _)| optional_slots.contains(&(*slot as u32)))
            .filter_map(|(slot, t)| Some((slot, t.current_object()?)))
            .any(|(slot, h)| {
                v.objects.iter().any(|o| {
                    &o.handle == h
                        && (o.controller == v.viewer) == self.target_beneficial(d, p, slot as u32)
                })
            })
    }

    pub(super) fn activation(
        &mut self,
        v: &PermittedView,
        o: &VisibleObject,
        d: &Definition,
        ability: usize,
    ) -> Option<Action<Viewer>> {
        // CR 702.140e: a merged permanent's abilities have no one card's index.
        if !o.merged.is_empty() {
            return None;
        }
        let a = &d.activated[ability];
        let in_zone = match a.functioning_zone {
            FunctioningZone::Battlefield => crate::policy::in_play(o),
            FunctioningZone::Hand => o.zone == (Zone::Hand { owner: v.viewer }),
            FunctioningZone::Graveyard => o.zone == (Zone::Graveyard { owner: v.viewer }),
            _ => false,
        };
        let offered = Action::ActivateAbility {
            object: o.handle.clone(),
            ability: ActivatedAbilityIdentity::Printed {
                index: ability as u32,
            },
        };
        let action = PaymentAction::Activate(o.handle.clone(), ability);
        let used = &self.memory.payment.used[usize::from(v.viewer.0)];
        if !in_zone
            || used.iter().filter(|(used, _)| *used == action).count() >= MAX_USES
            || self
                .memory
                .offered_activations
                .as_ref()
                .is_some_and(|actions| !actions.contains(&offered))
            || self.memory.payment.failed[usize::from(v.viewer.0)].contains(&action)
            || self.memory.payment.changed_nothing(v, &action)
            // An X ability's readiness is judged at the X it announces.
            || (a.cost().xs() == 0 && !self.program_ready(v, d, &a.program))
        {
            return None;
        }
        use mtg_contracts::Act::{Discard, Sacrifice};
        let terms = &a.cost().terms;
        let tap = terms.taps_source();
        let sac = terms.source_act(Sacrifice);
        if a.cost().tap_life_sacrifice()
            || terms
                .removed_counters()
                .is_some_and(|(kind, n)| !o.can_remove_counters(kind, n))
            || terms.life().is_some_and(|n| {
                // CR 119.4: keep a margin above the payment; a commander
                // color count is at most 5.
                v.players
                    .iter()
                    .find(|r| r.player == v.viewer)
                    .is_none_or(|r| match n.amount() {
                        Some(kir::Amount::Fixed { value }) => r.life <= *value,
                        Some(kir::Amount::Fraction { round_up, .. }) => {
                            r.life <= r.life.divided(2, *round_up)
                        }
                        // CR 105.1: at most five colors.
                        Some(kir::Amount::CommanderIdentityColors { .. }) => {
                            r.life <= mtg_contracts::Quantity::from(5)
                        }
                        // Not an admitted activation life cost.
                        _ => true,
                    })
            })
            || (terms.source_act(Discard)
                && (self.library_count(v) < 2
                    || !a.program.instructions.iter().any(|i| {
                        matches!(
                            i.verb(),
                            kernel!(Draw {
                                player: kir::PlayerExpr::Is { .. },
                                amount: fixed!(_)
                            })
                        )
                    })))
        {
            return None;
        }
        if let Some(cost) = terms.things()
            && (cost.act != Sacrifice
                || cost.count() != Some(1)
                || !self
                    .sacrifice_objects(v, cost)
                    .iter()
                    .filter(|t| !cost.excludes_source() || t.handle != o.handle)
                    .any(|t| self.sacrifice_worthwhile(v, &a.program, t)))
        {
            return None;
        }
        if tap && !available_tap(o) {
            return None;
        }
        let draw = a.program.instructions.iter().any(|instruction| matches!(
            instruction.verb(),
            Some(mtg_contracts::kir::Verb::Draw { player: player @ mtg_contracts::kir::PlayerExpr::Is { .. }, amount })
                if amount.as_fixed().is_some_and(|count| *count > Quantity::zero() && (!player.is_you() || *count <= Quantity::from(2)))
        ));
        if draw
            && v.players
                .iter()
                .find(|r| r.player == v.viewer)
                .is_none_or(|r| r.library_count < 2)
        {
            return None;
        }
        if sac
            && !self.sacrifice_worthwhile(v, &a.program, o)
            && !self.expendable(o)
            && v.turn.number < 20
        {
            return None;
        }
        if a.program.instructions.iter().any(|i| {
            matches!(
                i.verb().and_then(kir::Verb::temporary_modification),
                Some((source_object!(), kir::Change::PowerToughness { .. }))
            )
        }) && !(v.active == Some(v.viewer)
            && v.turn.step == TurnStep::PrecombatMain
            && o.attack_ready)
            && !v
                .combat
                .iter()
                .any(|a| a.attacker == o.handle || a.blockers.contains(&o.handle))
        {
            return None;
        }

        let exclude = (tap || sac).then_some(&o.handle);
        // CR 107.3a, 107.4e-f, 602.2b: hybrid symbols, then X, are announced
        // as the ability is activated. The total is the engine's own cost
        // construction over those announcements.
        let announce = |x: Option<&Quantity>| {
            mana_policy::first_funded_announcement(
                v,
                a.cost().hybrid(),
                |choices, allow_sacrifice| {
                    mana_policy::plan_quotes(
                        self.catalog,
                        v,
                        exclude,
                        &[],
                        &[mana_policy::FundingQuote {
                            reserved_energy: terms.energy(),
                            cost: &a.cost().announced_mana(choices, x),
                            reserved: &[],
                        }],
                        allow_sacrifice,
                    )
                },
            )
        };
        let (hybrid, x, plan) = if a.cost().xs() > 0 {
            // Each X this view funds (an X of 0 does nothing) is paired with
            // its first fundable hybrid announcement; the best-scoring ready
            // X wins: a wipe's smallest best X, else the largest.
            let mut best: Option<(Quantity, Quantity, Vec<mtg_contracts::HybridPayment>, _)> = None;
            for n in 1..=64i64 {
                let n = Quantity::from(n);
                let Some((hybrid, plan)) = announce(Some(&n)) else {
                    break;
                };
                if !self.program_ready_with_x(v, d, &a.program, Some(&n)) {
                    continue;
                }
                let score = self
                    .wipe_score(v, &a.program, &n)
                    .unwrap_or_else(|| n.clone());
                if best.as_ref().is_none_or(|(_, b, _, _)| score > *b) {
                    best = Some((n, score, hybrid, plan));
                }
            }
            let (n, _, hybrid, plan) = best?;
            (hybrid, Some(n), plan)
        } else {
            let (hybrid, plan) = announce(None)?;
            (hybrid, None, plan)
        };
        let cost = a.cost().announced_mana(&hybrid, x.as_ref());
        // Nothing runs out when an ability costs nothing: once a turn is enough.
        // A symbol paid with life (CR 107.4f) leaves no mana but isn't free.
        if hybrid.is_empty() && cost.is_zero() && terms.is_empty() {
            self.memory.payment.failed[usize::from(v.viewer.0)].push(action.clone());
        }
        self.memory.mana_plan = plan;
        self.memory.hybrid_choices = hybrid;
        self.memory.planned_x = x;
        self.memory.payment.reserved_energy = terms.energy().cloned();
        self.memory.payment.exclude = (tap || sac).then(|| o.handle.clone());
        self.memory.payment.announced_cost = Some(cost);
        self.memory.payment.used[usize::from(v.viewer.0)].push((action.clone(), v.clone()));
        self.memory.payment.action = Some(action);
        Some(Action::ActivateAbility {
            object: o.handle.clone(),
            ability: ActivatedAbilityIdentity::Printed {
                index: ability as u32,
            },
        })
    }
}

/// Whether target `slot` of `entry` is a spell or ability the viewer controls.
fn aims_at_ours(v: &PermittedView, entry: &VisibleStackEntry, slot: u32) -> bool {
    let Some(VisibleStackTarget::Stack {
        current: Some(target),
        ..
    }) = entry.targets.get(slot as usize)
    else {
        return false;
    };
    (v.stack.iter()).any(|row| row.handle.as_ref() == Some(target) && row.controller == v.viewer)
}

/// CR 118.12: the payments of `program`, in `block` when it is given, each
/// with whether paying it buys or prevents the step after it, and that step.
fn bought(
    program: &mtg_contracts::SpellProgram,
    block: Option<u32>,
) -> impl Iterator<Item = (&kir::Pay, bool, &kir::Node)> {
    (program.instructions.windows(2)).filter_map(move |steps| {
        let [
            I::Kernel { node, source_block },
            I::Kernel { node: next, .. },
        ] = steps
        else {
            return None;
        };
        (block.is_none_or(|block| block == *source_block)).then(|| node.bought(next))?
    })
}
