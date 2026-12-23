//! CR 115.1, 601.2c, 603.3d: answers to a target question.
use super::{CardKind, Strategy};
use mtg_contracts::Quantity;
use mtg_core::{
    Answer, Candidate, Decision, Game, JointRule, Observation, PermittedView, PlayerTargetEntity,
    Slot, Viewer, VisibleObject, greedy,
};

impl Strategy<'_> {
    /// The announced program's choice. Where the view doesn't identify the
    /// program, any legal targets, opponents' first.
    pub(super) fn targets(
        &self,
        o: &Observation,
        d: &Decision<Viewer>,
        slots: &[Slot],
        rules: &[JointRule],
        game: Option<&Game>,
    ) -> Result<Answer, String> {
        let checked = |answer: Answer| d.check(&answer).map(|()| answer);
        self.program_targets(o, d, slots, rules, game)
            .and_then(checked)
            .or_else(|_| {
                checked(greedy(slots, rules, |i, _| {
                    (hostile_first(&o.view, d, &slots[i].allowed), 1)
                }))
            })
    }
    fn program_targets(
        &self,
        o: &Observation,
        d: &Decision<Viewer>,
        slots: &[Slot],
        rules: &[JointRule],
        game: Option<&Game>,
    ) -> Result<Answer, String> {
        let v = &o.view;
        let (definition, program) = self.target_program(o).ok_or("missing target program")?;
        let mut picks = Vec::<Vec<u32>>::new();
        let mut counted = Vec::new();
        for (ordinal, slot) in slots.iter().enumerate() {
            // Per-player picks hold one slot per player over one spec.
            let mtg_core::SlotRole::Target { spec } = slot.role else {
                return Err("target slot without a spec".into());
            };
            let spec = program
                .targets
                .iter()
                .find(|s| s.slot == spec)
                .ok_or("missing target spec")?;
            let allowed:Vec<_>=slot.allowed.iter().copied().filter(|i|!rules.iter().any(|rule|
                matches!(rule, JointRule::Distinct{slots} if slots.contains(&(ordinal as u32)) && slots.iter().any(|s|picks.get(*s as usize).is_some_and(|p|p.contains(i)))))).collect();
            if allowed.is_empty() && slot.min == 0 {
                picks.push(vec![]);
                continue;
            }
            if matches!(spec.domain, mtg_contracts::TargetDomain::Stack { .. }) {
                let handles = allowed
                    .iter()
                    .map(|&i| match d.candidate(i)? {
                        Candidate::Stack { stack } => Ok(stack.clone()),
                        _ => Err("invalid stack target candidate".to_owned()),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let target = self.stack_target(v, spec, Some(&handles));
                let index = target
                    .and_then(|h| handles.iter().position(|row| *row == h))
                    .and_then(|n| allowed.get(n))
                    .or_else(|| allowed.first());
                picks.push(index.copied().into_iter().collect());
                continue;
            }
            if spec.domain == mtg_contracts::TargetDomain::StackOrBattlefield {
                let mut spells = Vec::new();
                let mut permanents = Vec::new();
                for &index in &allowed {
                    match d.candidate(index)? {
                        Candidate::Stack { stack } => spells.push(stack.clone()),
                        Candidate::Object { object } => permanents.push(object.clone()),
                        _ => return Err("invalid cross-zone target candidate".into()),
                    }
                }
                let spell = self.stack_target(v, spec, Some(&spells));
                let permanent = self.object_target(v, definition, program, spec, Some(&permanents));
                let chosen = spell
                    .map(|stack| Candidate::Stack { stack })
                    .or_else(|| permanent.map(|object| Candidate::Object { object }));
                let index = allowed
                    .iter()
                    .find(|&&index| d.candidate(index).ok() == chosen.as_ref())
                    .or_else(|| allowed.first())
                    .ok_or("empty cross-zone target slot")?;
                picks.push(vec![*index]);
                continue;
            }
            // CR 115.3: a counted group slot names `min` distinct
            // objects; choose them one at a time from the rest. An
            // up-to-X group continues while a desirable object
            // remains; an X of zero announces none (CR 601.2c).
            let mut allowed = allowed;
            let mut chosen_slot = vec![];
            let up_to_x = matches!(
                program.variable_target_count(),
                Some(
                    mtg_contracts::kir::VariableTargetCount::X
                        | mtg_contracts::kir::VariableTargetCount::Computed { .. }
                )
            ) && program.has_optional_targets();
            let count = if up_to_x {
                slot.max
            } else {
                slot.min.max(1).min(slot.max)
            };
            for picked in 0..count {
                if allowed.is_empty() && picked >= slot.min {
                    break;
                }
                let entities: Vec<_> = allowed
                    .iter()
                    .map(|i| match d.candidate(*i)? {
                        Candidate::Player { player } => {
                            Ok(PlayerTargetEntity::Player { player: *player })
                        }
                        Candidate::Object { object } => Ok(PlayerTargetEntity::Object {
                            object: object.clone(),
                        }),
                        _ => Err("invalid target candidate".to_owned()),
                    })
                    .collect::<Result<_, _>>()?;
                let chosen = match spec.domain {
                    mtg_contracts::TargetDomain::AnyDamageTarget
                    | mtg_contracts::TargetDomain::PlayerOrPlaneswalker => {
                        self.damage_target(v, program, &entities)
                    }
                    mtg_contracts::TargetDomain::AnyPlayer
                    | mtg_contracts::TargetDomain::OpponentPlayer => {
                        let players = entities
                            .iter()
                            .filter_map(|e| {
                                if let PlayerTargetEntity::Player { player } = e {
                                    Some(*player)
                                } else {
                                    None
                                }
                            })
                            .collect::<Vec<_>>();
                        self.player_target(
                            v,
                            &players,
                            self.target_beneficial(definition, program, spec.slot),
                        )
                        .map(|player| PlayerTargetEntity::Player { player })
                    }
                    _ => {
                        let objects = entities
                            .iter()
                            .filter_map(|e| {
                                if let PlayerTargetEntity::Object { object } = e {
                                    Some(object.clone())
                                } else {
                                    None
                                }
                            })
                            .collect::<Vec<_>>();
                        self.object_target(v, definition, program, spec, Some(&objects))
                            .map(|object| PlayerTargetEntity::Object { object })
                    }
                };
                if up_to_x && chosen.is_none() && picked >= slot.min {
                    break;
                }
                let n = chosen
                    .and_then(|e| entities.iter().position(|c| *c == e))
                    .unwrap_or(0);
                chosen_slot.push(*allowed.get(n).ok_or("empty target slot")?);
                allowed.remove(n);
            }
            if slot.min < slot.max {
                counted.push((ordinal, slot.min as usize, slot.max as usize, allowed));
            }
            picks.push(chosen_slot);
        }
        if let Some(game) = game {
            self.payable_target_count(v, game, &mut picks, &counted, rules);
        }
        Ok(Answer::Pick { picks })
    }
}

/// Opponents' players (lowest life first) and objects (most valuable first),
/// then the seat's own objects, then itself.
pub fn hostile_first(v: &PermittedView, d: &Decision<Viewer>, allowed: &[u32]) -> Vec<u32> {
    let mut ranked = allowed.to_vec();
    ranked.sort_by_key(|&c| match d.candidates.get(c as usize) {
        Some(Candidate::Player { player }) if *player != v.viewer => (
            0,
            v.players
                .iter()
                .find(|p| p.player == *player)
                .map_or(0, |p| num(&p.life)),
        ),
        Some(Candidate::Object { object }) => {
            match v.objects.iter().find(|o| &o.handle == object) {
                Some(o) if o.controller != v.viewer => (1, -value(o)),
                Some(o) => (2, value(o)),
                None => (2, 0),
            }
        }
        Some(Candidate::Stack { stack }) => {
            let theirs = v
                .stack
                .iter()
                .any(|e| e.handle.as_ref() == Some(stack) && e.controller != v.viewer);
            (if theirs { 1 } else { 2 }, 0)
        }
        _ => (3, 0),
    });
    ranked
}
pub fn num(q: &Quantity) -> i64 {
    q.to_u32().map_or(0, i64::from)
}
pub fn is_land(o: &VisibleObject) -> bool {
    o.characteristics
        .as_ref()
        .is_some_and(|c| c.has_type(CardKind::Land))
}
pub fn mana_value(o: &VisibleObject) -> u64 {
    o.characteristics.as_ref().map_or(0, |c| {
        num(&c.mana_cost.generic).max(0) as u64
            + c.mana_cost.colored.len() as u64
            + c.hybrid_mana.len() as u64
    })
}
/// What losing or gaining the object is worth: tokens least, lands as two.
pub fn value(o: &VisibleObject) -> i64 {
    if o.token.is_some() {
        0
    } else if is_land(o) {
        2
    } else {
        mana_value(o) as i64
    }
}
