//! Combat and stack damage estimates, board-wipe scoring, sacrifice ranking, and damage targets.

use std::collections::BTreeSet;

use crate::policy::{
    CardKind, ObjectHandle, PlayerId, PlayerTargetEntity, Quantity, Strategy, TurnStep,
};
use mtg_contracts::{
    Definition, Instruction as I, SpellProgram, TriggerCondition, announced_x, fixed, kernel,
    kir::{self, SetExpr},
    target_object,
};
use mtg_core::query;
use mtg_core::{PermittedView, VisibleObject, VisibleStackEntry, VisibleStackTarget};

/// CR 613.4c: the kernel set and negative toughness of an end-of-turn set
/// shrink.
fn set_shrink(i: &I) -> Option<(&SetExpr, &Quantity)> {
    let (what, _, toughness, _) = i.pumped()?;
    (matches!(what, SetExpr::Matching { .. }) && toughness.is_negative())
        .then_some((what, toughness))
}

struct SetDamage<'a> {
    sets: Vec<&'a SetExpr>,
    each_player: bool,
    attacked: Option<&'a kir::Ref>,
    selective_players: Option<SelectivePlayers<'a>>,
    amount: &'a kir::Amount,
}

/// The players part of a board-wide clause: a player set, or one player
/// written as a reference.
#[derive(Clone, Copy)]
enum SelectivePlayers<'a> {
    Group(&'a kir::PlayerExpr),
    One(&'a kir::Ref),
}

/// CR 120.2: the damage clauses of a damage instruction, each with its
/// own amount.
pub(super) fn damage_hits(instruction: &I) -> &[kir::DamageHit] {
    match instruction.verb() {
        kernel!(Damage { hits, .. }) => hits,
        _ => &[],
    }
}

/// CR 608.2h: a damage instruction of one board-wide clause.
fn set_damage(instruction: &I) -> Option<SetDamage<'_>> {
    match damage_hits(instruction) {
        [hit] => set_damage_hit(hit),
        _ => None,
    }
}

/// CR 608.2h: damage to every member of board-wide creature sets and,
/// optionally, each player.
fn set_damage_hit(hit: &kir::DamageHit) -> Option<SetDamage<'_>> {
    let mut damage = SetDamage {
        sets: vec![],
        each_player: false,
        attacked: None,
        selective_players: None,
        amount: &hit.amount,
    };
    for part in &hit.to {
        match part {
            kir::DamageTo::Objects {
                set: SetExpr::Targets { .. },
            } => return None,
            kir::DamageTo::Objects { set } => damage.sets.push(set),
            kir::DamageTo::Players {
                players: kir::PlayerExpr::EachPlayer,
            } => damage.each_player = true,
            kir::DamageTo::Players { players } => {
                damage.selective_players = Some(SelectivePlayers::Group(players))
            }
            kir::DamageTo::Ref {
                who: who @ (kir::Ref::Controller { .. } | kir::Ref::EventPlayer { .. }),
            } => damage.selective_players = Some(SelectivePlayers::One(who)),
            kir::DamageTo::Attacked { attacker } => damage.attacked = Some(attacker),
            kir::DamageTo::Ref { .. } => return None,
        }
    }
    Some(damage)
}

/// CR 506.4c: estimate only the live destination visible to this seat.
fn attacked_target(
    v: &PermittedView,
    entry: &VisibleStackEntry,
    attacker: &kir::Ref,
) -> Option<PlayerTargetEntity> {
    let object = match attacker {
        kir::Ref::Source => entry
            .triggered
            .as_ref()?
            .source
            .as_ref()?
            .current
            .as_ref()?,
        kir::Ref::EventObject { role } => {
            let expected_role = mtg_core::event_object_role_display(*role, None).0;
            let mut objects = entry.event_reads.iter().filter_map(|read| match read {
                mtg_core::TriggerEventRead::Object {
                    role: read_role,
                    object,
                    gone: false,
                    ..
                } if read_role.as_str() == expected_role => Some(object),
                _ => None,
            });
            let (Some(one), None) = (objects.next(), objects.next()) else {
                return None;
            };
            one
        }
        _ => return None,
    };
    let row = v
        .combat
        .iter()
        .find(|row| !row.defender_removed && row.attacker == *object)?;
    Some(match &row.planeswalker {
        Some(object) => PlayerTargetEntity::Object {
            object: object.clone(),
        },
        None => PlayerTargetEntity::Player {
            player: row.defender,
        },
    })
}

fn set_damage_hits_player(
    v: &PermittedView,
    damage: &SetDamage<'_>,
    controller: PlayerId,
    event_player: Option<PlayerId>,
    player: PlayerId,
) -> bool {
    v.live_turn_order.contains(&player)
        && (damage.each_player
            || match damage.selective_players {
                Some(SelectivePlayers::Group(group)) if group.is_opponents_of_you() => {
                    player != controller
                }
                Some(SelectivePlayers::One(kir::Ref::Controller { .. })) => player == controller,
                Some(SelectivePlayers::One(kir::Ref::EventPlayer { .. })) => {
                    event_player == Some(player)
                }
                _ => false,
            })
}

fn visible_event_player(
    v: &PermittedView,
    entry: &VisibleStackEntry,
    d: &Definition,
) -> Option<PlayerId> {
    let mtg_core::VisibleTriggerAbility::Intrinsic { index } = &entry.triggered.as_ref()?.ability
    else {
        return None;
    };
    match &d.triggered.get(*index as usize)?.condition {
        TriggerCondition::Event { pattern, .. } => {
            let one = pattern.happening()?;
            match one.act {
                kir::EventAct::StepBegins => v.active,
                // A public stack row does not identify the caster of an
                // arbitrary spell that caused a trigger.
                kir::EventAct::Casts => (one.who.as_ref())
                    .filter(|caster| caster.is_you())
                    .map(|_| entry.controller),
                _ => None,
            }
        }
        // CR 603.8: a state trigger has no event and so no event player.
        TriggerCondition::State { .. } => None,
    }
}

fn entity_matches(visible: &VisibleStackTarget, target: &PlayerTargetEntity) -> bool {
    match (visible, target) {
        (VisibleStackTarget::Player { player: a }, PlayerTargetEntity::Player { player: b }) => {
            a == b
        }
        (visible, PlayerTargetEntity::Object { object }) => {
            visible.current_object() == Some(object)
        }
        _ => false,
    }
}

/// The board-wide destruction or movement this policy weighs, with its set.
///
/// The policy has always weighed ordinary wipes and left three reviewed
/// nonland-destruction programs unweighed: the opponents-only wipe, the wave
/// that forbids regeneration, and the wave that first removes indestructible.
/// Those are the same kernel verb now, so the exclusion is stated here; pod
/// decisions stay exactly what they were. Widen it as a policy change.
pub(super) fn scored_wipe(i: &I) -> Option<&SetExpr> {
    match i.verb() {
        kernel!(Destroy {
            what: what @ SetExpr::Matching { zone, filter },
            regeneration_forbidden: false,
        }) if *zone != kir::ZoneExpr::Battlefield
            || !matches!(
                filter.0.as_slice(),
                [land @ kir::Atom::Not { .. }, kir::Atom::ControlledBy { player }]
                if player.is_opponents_of_you()
                    && land.denied() == Some(&kir::Atom::Type { kind: CardKind::Land })
            ) =>
        {
            Some(what)
        }
        kernel!(Move {
            what: what @ SetExpr::Matching { .. },
            ..
        }) => Some(what),
        _ => None,
    }
}

/// The one target group a set names, whole or by its only member.
pub(super) fn group_slot(set: &SetExpr) -> Option<u32> {
    match set {
        target_object!(slot) => Some(*slot),
        SetExpr::Targets { slots } => match slots.as_slice() {
            [slot] => Some(*slot),
            _ => None,
        },
        _ => None,
    }
}

/// The picks of one target group. The view lists the picks of all groups in
/// order, so it tells whose a pick is only beside groups of exactly one.
pub(super) fn group_picks<'e>(
    p: &SpellProgram,
    entry: &'e VisibleStackEntry,
    slot: u32,
) -> &'e [VisibleStackTarget] {
    let start = slot as usize;
    let one = |group: &mtg_contracts::TargetSpec| group.number.is_one();
    let picks = || {
        let (group, later) = p.targets.get(start..)?.split_first()?;
        if !p.targets[..start].iter().all(one) {
            return None;
        }
        let end = if one(group) {
            start + 1
        } else if later.iter().all(one) {
            entry.targets.len().checked_sub(later.len())?
        } else {
            return None;
        };
        entry.targets.get(start..end)
    };
    picks().unwrap_or_default()
}

/// The target group the instruction destroys or exiles.
fn removal_target(i: &I) -> Option<u32> {
    match i.verb() {
        kernel!(Move {
            what,
            to: kir::Destination::Exile { .. }
        })
        | kernel!(Destroy {
            what: what @ SetExpr::Targets { .. },
            ..
        }) => group_slot(what),
        _ => i.target_destroy().map(|(slot, ..)| slot),
    }
}

impl Strategy<'_> {
    pub(super) fn sacrifice_objects<'a>(
        &self,
        v: &'a PermittedView,
        cost: &mtg_contracts::Things,
        source: Option<&mtg_core::ObjectHandle>,
    ) -> Vec<&'a VisibleObject> {
        v.objects
            .iter()
            .filter(|o| {
                let facts = query::in_view(v, o);
                query::is_controlled_permanent(&facts, v.viewer)
                    && (cost.filters()).any(|f| {
                        let own = source == Some(&o.handle);
                        query::matches_cost_part(&facts, v.viewer, own, f).is_yes()
                    })
            })
            .collect()
    }

    fn sacrifice_rank(&self, v: &PermittedView, o: &VisibleObject) -> (bool, bool, bool, Quantity) {
        (
            !self.about_to_die(v, o),
            self.commander(v, o),
            o.token.is_none(),
            self.value(o),
        )
    }

    fn incoming_damage(&self, v: &PermittedView, target: &PlayerTargetEntity) -> Quantity {
        let mut damage = Quantity::zero();
        // Public targets and current combat only. Do not infer unannounced modes or LKI.
        for s in v.stack.iter().filter(|s| s.cast_complete) {
            let Some((d, p)) = self.entry_program(v, s, None) else {
                continue;
            };
            for hit in p.instructions.iter().flat_map(damage_hits) {
                match (hit.to.as_slice(), &hit.amount) {
                    (
                        [
                            kir::DamageTo::Ref {
                                who:
                                    kir::Ref::Target {
                                        slot: target_slot, ..
                                    },
                            },
                        ],
                        fixed!(amount),
                    ) => {
                        if group_picks(p, s, *target_slot)
                            .iter()
                            .any(|t| entity_matches(t, target))
                        {
                            damage.add(amount);
                        }
                    }
                    (
                        [
                            kir::DamageTo::Objects {
                                set: SetExpr::Targets { slots },
                            },
                        ],
                        fixed!(amount),
                    ) => {
                        if (slots.iter().flat_map(|slot| group_picks(p, s, *slot)))
                            .any(|t| entity_matches(t, target))
                        {
                            damage.add(amount);
                        }
                    }
                    // CR 120.3a: a clause dealing damage to its controller.
                    (
                        [
                            kir::DamageTo::Ref {
                                who: kir::Ref::Controller { .. },
                            },
                        ],
                        fixed!(amount),
                    ) => {
                        if matches!(target, PlayerTargetEntity::Player { player } if *player == s.controller)
                        {
                            damage.add(amount);
                        }
                    }
                    _ if let Some(set_damage) = set_damage_hit(hit) => {
                        let hit = set_damage
                            .attacked
                            .and_then(|attacker| attacked_target(v, s, attacker))
                            .as_ref()
                            == Some(target)
                            || match target {
                                PlayerTargetEntity::Player { player } => set_damage_hits_player(
                                    v,
                                    &set_damage,
                                    s.controller,
                                    visible_event_player(v, s, d),
                                    *player,
                                ),
                                PlayerTargetEntity::Object { object } => {
                                    v.objects.iter().find(|o| &o.handle == object).is_some_and(
                                        |o| {
                                            set_damage
                                                .sets
                                                .iter()
                                                .any(|set| self.in_kernel_set(v, o, set))
                                        },
                                    )
                                }
                            };
                        if hit
                            && let Some(amount) = self.wipe_amount(
                                v,
                                set_damage.amount,
                                &s.x.clone().unwrap_or_default(),
                            )
                        {
                            damage.add(&amount);
                        }
                    }
                    _ => {}
                }
            }
        }
        // Priority after ordinary combat damage is too late to prepare a shield.
        if matches!(
            v.turn.step,
            TurnStep::DeclareAttackers | TurnStep::DeclareBlockers | TurnStep::FirstStrikeDamage
        ) {
            for a in &v.combat {
                let sources: Vec<_> = match target {
                    PlayerTargetEntity::Player { player }
                        if a.defender == *player
                            && a.planeswalker.is_none()
                            && !a.defender_removed
                            && !a.blocked =>
                    {
                        vec![&a.attacker]
                    }
                    PlayerTargetEntity::Object { object } if a.blockers.contains(object) => {
                        vec![&a.attacker]
                    }
                    PlayerTargetEntity::Object { object } if &a.attacker == object => {
                        a.blockers.iter().collect()
                    }
                    _ => vec![],
                };
                for h in sources {
                    if let Some(power) = v
                        .objects
                        .iter()
                        .find(|o| &o.handle == h)
                        .and_then(|o| o.characteristics.as_ref()?.power.as_ref())
                    {
                        damage.add(&power.clone().max(Quantity::zero()));
                    }
                }
            }
        }
        damage
    }

    fn about_to_die(&self, v: &PermittedView, o: &VisibleObject) -> bool {
        let target = PlayerTargetEntity::Object {
            object: o.handle.clone(),
        };
        let mut damage = self.incoming_damage(v, &target);
        damage.add(&o.marked_damage);
        if o.characteristics
            .as_ref()
            .and_then(|c| c.toughness.as_ref())
            .is_some_and(|t| damage >= *t)
        {
            return true;
        }
        v.stack.iter().filter(|s| s.cast_complete).any(|s| {
            self.entry_program(v, s, None).is_some_and(|(_, p)| {
                p.instructions.iter().any(|i| match i {
                    i if let Some(target_slot) = removal_target(i) => {
                        group_picks(p, s, target_slot)
                            .iter()
                            .any(|t| t.current_object() == Some(&o.handle))
                    }
                    i if scored_wipe(i).is_some() => {
                        scored_wipe(i).is_some_and(|what| self.in_kernel_set(v, o, what))
                    }
                    i if set_shrink(i).is_some() => {
                        let (what, toughness) = set_shrink(i).unwrap();
                        self.in_kernel_set(v, o, what)
                            && o.characteristics
                                .as_ref()
                                .and_then(|c| c.toughness.as_ref())
                                .is_some_and(|t| {
                                    let mut remaining = t.clone();
                                    remaining.add(toughness);
                                    remaining <= o.marked_damage
                                })
                    }
                    _ => false,
                })
            })
        })
    }

    pub(super) fn sacrifice_worthwhile(
        &self,
        v: &PermittedView,
        p: &SpellProgram,
        o: &VisibleObject,
    ) -> bool {
        if o.token.is_some() || self.about_to_die(v, o) {
            return true;
        }
        let amount = { self.damage_amount(v, p) };
        v.players.iter().any(|r| {
            r.player != v.viewer && v.live_turn_order.contains(&r.player) && r.life <= amount
        }) || v.objects.iter().any(|t| {
            t.controller != v.viewer
                && crate::policy::in_play(t)
                && self.targetable(v, t)
                && self.value(t) > self.value(o)
                && t.characteristics
                    .as_ref()
                    .and_then(|c| c.toughness.as_ref())
                    .is_some_and(|n| {
                        let mut damage = amount.clone();
                        damage.add(&t.marked_damage);
                        damage >= *n
                    })
        }) || p.instructions.iter().any(|i| match i {
            i if let Some(target_slot) = removal_target(i) => p
                .targets
                .iter()
                .find(|t| t.slot == target_slot)
                .is_some_and(|t| {
                    v.objects.iter().any(|other| {
                        other.controller != v.viewer
                            && self.object_matches(v, other, t, false)
                            && self.value(other) > self.value(o)
                    })
                }),
            _ => false,
        })
    }

    fn commander(&self, v: &PermittedView, o: &VisibleObject) -> bool {
        v.commanders
            .iter()
            .any(|c| c.oracle_id == o.oracle_id && c.history.owner == v.viewer)
    }

    /// The candidates, the one to sacrifice first at the front.
    pub(in super::super) fn sacrifice_choices(
        &self,
        v: &PermittedView,
        candidates: &[ObjectHandle],
    ) -> Result<Vec<ObjectHandle>, String> {
        let mut choices = v
            .objects
            .iter()
            .filter(|o| candidates.contains(&o.handle))
            .collect::<Vec<_>>();
        if choices.len() < candidates.len() {
            return Err("sacrifice candidates missing from view".into());
        }
        let program = self.top_program(v).map(|(_, program)| program);
        choices.sort_by_cached_key(|o| {
            (
                program.is_some_and(|p| !self.sacrifice_worthwhile(v, p, o)),
                self.sacrifice_rank(v, o),
            )
        });
        Ok(choices.into_iter().map(|o| o.handle.clone()).collect())
    }

    pub(super) fn expendable(&self, o: &VisibleObject) -> bool {
        o.token.is_some()
            || o.characteristics.as_ref().is_some_and(|c| {
                c.has_type(CardKind::Creature) && c.power.as_ref().is_some_and(|p| p <= &1.into())
            })
    }

    /// The amount of the clause that names a damage target.
    fn damage_amount(&self, v: &PermittedView, p: &SpellProgram) -> Quantity {
        p.instructions
            .iter()
            .flat_map(damage_hits)
            .filter(|hit| {
                matches!(
                    hit.to.as_slice(),
                    [kir::DamageTo::Ref {
                        who: kir::Ref::Target { .. }
                    } | kir::DamageTo::Objects {
                        set: SetExpr::Targets { .. }
                    }]
                )
            })
            .find_map(|hit| match &hit.amount {
                fixed!(amount) => Some(amount.clone()),
                announced_x!() => v.stack.last()?.x.clone(),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub(in super::super) fn damage_target(
        &self,
        v: &PermittedView,
        p: &SpellProgram,
        candidates: &[PlayerTargetEntity],
    ) -> Option<PlayerTargetEntity> {
        let amount = self.damage_amount(v, p);
        let player = candidates
            .iter()
            .filter_map(|e| {
                if let PlayerTargetEntity::Player { player } = e {
                    Some(*player)
                } else {
                    None
                }
            })
            .filter(|p| *p != v.viewer)
            .min_by_key(|p| {
                v.players
                    .iter()
                    .find(|r| r.player == *p)
                    .map(|r| r.life.clone())
                    .unwrap_or_default()
            });
        if let Some(player) = player
            && v.players
                .iter()
                .any(|r| r.player == player && r.life <= amount)
        {
            return Some(PlayerTargetEntity::Player { player });
        }
        if let Some(o) = v
            .objects
            .iter()
            .filter(|o| {
                o.controller != v.viewer
                    && candidates.contains(&PlayerTargetEntity::Object {
                        object: o.handle.clone(),
                    })
                    && o.characteristics
                        .as_ref()
                        .and_then(|c| c.toughness.as_ref())
                        .is_some_and(|t| {
                            let mut damage = amount.clone();
                            damage.add(&o.marked_damage);
                            damage >= *t
                        })
            })
            .max_by_key(|o| self.value(o))
        {
            return Some(PlayerTargetEntity::Object {
                object: o.handle.clone(),
            });
        }
        player
            .map(|player| PlayerTargetEntity::Player { player })
            .or_else(|| {
                let own = |c: &PlayerTargetEntity| match c {
                    PlayerTargetEntity::Player { player } => *player == v.viewer,
                    PlayerTargetEntity::Object { object } => v
                        .objects
                        .iter()
                        .any(|o| o.handle == *object && o.controller == v.viewer),
                };
                candidates.iter().find(|c| !own(c)).cloned()
            })
    }

    /// CR 608.2h: membership of a kernel set, as far as the view shows it.
    fn in_kernel_set(&self, v: &PermittedView, o: &VisibleObject, what: &SetExpr) -> bool {
        match what {
            SetExpr::Matching { zone, filter } => {
                query::matches_zone_pred(&query::in_view(v, o), v.viewer, zone, filter).is_yes()
            }
            _ => false,
        }
    }

    fn wipe_amount(
        &self,
        v: &PermittedView,
        amount: &kir::Amount,
        x: &Quantity,
    ) -> Option<Quantity> {
        Some(match amount {
            kir::Amount::Fixed { value } => value.clone(),
            kir::Amount::Var {
                of: kir::Ref::AnnouncedX,
            } => x.clone(),
            kir::Amount::Count { set } => Quantity::from(
                v.objects
                    .iter()
                    .filter(|o| self.in_kernel_set(v, o, set))
                    .count() as i64,
            ),
            _ => return None,
        })
    }

    pub(super) fn wipe_score(
        &self,
        v: &PermittedView,
        p: &SpellProgram,
        x: &Quantity,
    ) -> Option<Quantity> {
        let mut found = false;
        let mut lost = BTreeSet::new();
        let mut wins = false;
        for i in &p.instructions {
            let (sets, damage): (Vec<SetExpr>, _) = match i.verb() {
                _ if scored_wipe(i).is_some() => {
                    (scored_wipe(i).into_iter().cloned().collect(), None)
                }
                _ if set_shrink(i).is_some() => {
                    let (what, toughness) = set_shrink(i).unwrap();
                    let mut q = Quantity::zero();
                    q.subtract(toughness);
                    (vec![what.clone()], Some(q))
                }
                _ if let Some(set_damage) = set_damage(i) => {
                    let damage = self.wipe_amount(v, set_damage.amount, x)?;
                    let takes_damage =
                        |player| set_damage_hits_player(v, &set_damage, v.viewer, None, player);
                    if v.players
                        .iter()
                        .any(|r| r.player == v.viewer && takes_damage(r.player) && r.life <= damage)
                    {
                        return Some(Quantity::from(i64::MIN));
                    }
                    let mut opponents = v
                        .players
                        .iter()
                        .filter(|r| r.player != v.viewer && v.live_turn_order.contains(&r.player))
                        .peekable();
                    wins |= opponents.peek().is_some()
                        && opponents.all(|r| takes_damage(r.player) && r.life <= damage);
                    (set_damage.sets.into_iter().cloned().collect(), Some(damage))
                }
                kernel!(Sacrifice {
                    player: kir::PlayerExpr::EachPlayer,
                    count,
                    what: kir::SetExpr::Matching {
                        zone: kir::ZoneExpr::Battlefield,
                        filter
                    },
                    ..
                }) => {
                    found = true;
                    // "Sacrifices all": every matching permanent goes.
                    if count.is_none() {
                        for o in &v.objects {
                            if crate::policy::in_play(o)
                                && v.live_turn_order.contains(&o.controller)
                                && query::matches_battlefield_pred(
                                    &query::in_view(v, o),
                                    v.viewer,
                                    filter,
                                )
                                .is_yes()
                            {
                                lost.insert(o.handle.0.clone());
                            }
                        }
                        continue;
                    }
                    let creatures = kir::Pred::creatures();
                    for player in &v.live_turn_order {
                        if let Some(o) = v
                            .objects
                            .iter()
                            .filter(|o| {
                                o.controller == *player
                                    && query::matches_battlefield_pred(
                                        &query::in_view(v, o),
                                        v.viewer,
                                        &creatures,
                                    )
                                    .is_yes()
                            })
                            .min_by_key(|o| self.value(o))
                        {
                            lost.insert(o.handle.0.clone());
                        }
                    }
                    continue;
                }
                _ => continue,
            };
            found = true;
            for o in &v.objects {
                if sets.iter().any(|s| self.in_kernel_set(v, o, s))
                    && damage.as_ref().is_none_or(|n| {
                        o.characteristics
                            .as_ref()
                            .and_then(|c| c.toughness.as_ref())
                            .is_some_and(|t| {
                                let mut n = n.clone();
                                n.add(&o.marked_damage);
                                n >= *t
                            })
                    })
                {
                    lost.insert(o.handle.0.clone());
                }
            }
        }
        found.then(|| {
            if wins {
                Quantity::from(i64::MAX)
            } else {
                lost.iter()
                    .filter_map(|h| v.objects.iter().find(|o| o.handle.0 == *h))
                    .fold(Quantity::zero(), |mut score, o| {
                        if o.controller == v.viewer {
                            score.subtract(&self.value(o));
                        } else {
                            score.add(&self.value(o));
                        }
                        score
                    })
            }
        })
    }
}
