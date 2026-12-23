//! Strategy over public IR and permitted observations. These are deliberately
//! coarse value estimates; only core decides legality and executes rules.
use super::*;
use crate::announced::{ability_program, spell_program};
use mtg_contracts::{
    CardFace, CastOption, CastRole, CastZone, ChosenObjectCost, Definition, FaceLayout,
    FunctioningZone, Instruction as I, KeywordAbility, SpellProgram, SpellResolution, SpellTiming,
    StaticEffect, TargetDomain, TargetSpec, TriggerCondition, announced_x, fixed, kernel,
    kir::{self, SetExpr},
    source_object, target_object, target_player,
};
use mtg_core::query::{self, Tri};
use mtg_core::{ActivatedAbilityIdentity, Declaration, OptionRef, Proposal, VisibleTriggerAbility};
use std::collections::BTreeSet;

/// CR 613.4c: the kernel set and negative toughness of an end-of-turn set
/// shrink.
fn set_shrink(i: &I) -> Option<(&SetExpr, &Quantity)> {
    let (what, _, toughness, _) = i.pumped()?;
    (matches!(what, SetExpr::Matching { .. }) && toughness.is_negative())
        .then_some((what, toughness))
}

/// CR 601.2f: what this cast costs for its own price, with nothing announced.
fn own_price(game: &mtg_core::Game, viewer: PlayerId, action: &Action<Viewer>) -> Option<ManaCost> {
    let ways = game.proposals(viewer, action).ok()?;
    let way = ways.iter().find(|way| way.needs.is_none())?;
    game.quote(way, &Declaration::default()).ok()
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
fn damage_hits(instruction: &I) -> &[kir::DamageHit] {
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
            let expected_role = mtg_core::event_object_role_display(*role).0;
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
        TriggerCondition::Event {
            pattern: kir::EventPattern::StepBegins { .. },
            ..
        } => v.active,
        TriggerCondition::Event {
            pattern: kir::EventPattern::Cast { caster, .. },
            ..
        } if caster.is_you() => Some(entry.controller),
        // CR 603.8: a state trigger has no event and so no event player.
        TriggerCondition::State { .. } => None,
        // A public stack row does not identify the caster of an arbitrary
        // spell that caused a trigger.
        _ => None,
    }
}
use mtg_core::{PermittedView, StackHandle, VisibleEntityTarget, VisibleObject, VisibleStackEntry};

fn announced_x(instruction: &I) -> bool {
    damage_hits(instruction)
        .iter()
        .any(|hit| matches!(hit.amount, announced_x!()))
        || matches!(
            instruction.verb(),
            kernel!(Draw {
                player: kir::PlayerExpr::Is { .. },
                amount: announced_x!()
            }) | kernel!(Mill {
                player: target_player!(_),
                amount: announced_x!()
            }) | kernel!(GainLife {
                amount: mtg_contracts::announced_x!(),
                ..
            }) | kernel!(LoseLife {
                amount: mtg_contracts::announced_x!(),
                ..
            })
        )
}

fn entity_matches(visible: &VisibleEntityTarget, target: &PlayerTargetEntity) -> bool {
    match (visible, target) {
        (VisibleEntityTarget::Player { player: a }, PlayerTargetEntity::Player { player: b }) => {
            a == b
        }
        (VisibleEntityTarget::Object { object: a }, PlayerTargetEntity::Object { object: b }) => {
            a.current.as_ref() == Some(b)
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
fn scored_wipe(i: &I) -> Option<&SetExpr> {
    match i.verb() {
        kernel!(Destroy {
            what: what @ SetExpr::Matching { zone, filter },
            regeneration_forbidden: false,
        }) if *zone != kir::ZoneExpr::Battlefield
            || !matches!(
                filter.0.as_slice(),
                [
                    kir::Atom::NotType {
                        kind: CardKind::Land
                    },
                    kir::Atom::ControlledBy {
                        player
                    },
                ]
                if player.is_opponents_of_you()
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
/// The slot of one announced target the instruction destroys or exiles.
fn removal_target(i: &I) -> Option<u32> {
    match i.verb() {
        kernel!(Move {
            what: target_object!(slot),
            to: kir::Destination::Exile { .. }
        }) => Some(*slot),
        _ => i.target_destroy().map(|(slot, ..)| slot),
    }
}
fn reactive_program(p: &SpellProgram) -> bool {
    p.instructions.iter().any(|i| {
        matches!(scored_wipe(i), Some(SetExpr::Matching {
            zone: kir::ZoneExpr::Battlefield,
            filter,
        }) if matches!(filter.0.as_slice(), [
            kir::Atom::Type { kind: CardKind::Creature },
            kir::Atom::Attacking { defender: None },
        ]))
    })
}
/// A program worth holding for a reactive window, or the card's own spell
/// when casting it takes more than mana.
fn reactive_spell(d: &Definition, p: &SpellProgram) -> bool {
    has_required_cost(d) && d.spell.as_ref() == Some(p) || reactive_program(p)
}
/// CR 601.2h: what the card's own spell sacrifices; an activated program's
/// cost is its ability's.
fn spell_sacrifice<'a>(d: &'a Definition, p: &SpellProgram) -> Option<&'a ChosenObjectCost> {
    d.printed_sacrifice()
        .filter(|_| d.spell.as_ref() == Some(p))
}
fn has_required_cost(d: &Definition) -> bool {
    d.cast_options
        .iter()
        .any(|option| option.required() || option.branch())
}
// A sole ordinary destruction has no other mandatory benefit to preserve.
fn sole_target_destruction(p: &SpellProgram, slot: u32) -> bool {
    p.targets.len() == 1
        && matches!(p.instructions.as_slice(),
        [i] if i.target_destroy().is_some_and(|(target_slot, ..)| target_slot == slot))
}
fn tapped_destroy_program(d: &Definition, p: &SpellProgram) -> bool {
    matches!(
        d.characteristics.kind,
        CardKind::Instant | CardKind::Sorcery
    ) && d.spell.as_ref() == Some(p)
        && p.resolution == SpellResolution::Instructions
        && !has_required_cost(d)
        && !p.targets.is_empty()
        && p.targets.iter().all(|t| {
            t.domain == TargetDomain::BattlefieldPermanent
                && t.filter.as_ref().is_some_and(|f| f.tapped)
        })
        && !p.instructions.is_empty()
        && p.instructions.iter().all(|i| {
            matches!(i.verb(), kernel!(Destroy { what: target_object!(target_slot), regeneration_forbidden: _ })
                if p.targets.iter().any(|t| t.slot == *target_slot))
        })
}
fn tapped_destroy_spell(d: &Definition, p: &SpellProgram) -> bool {
    d.characteristics.kind == CardKind::Instant
        && p.timing == SpellTiming::Instant
        && tapped_destroy_program(d, p)
}
fn defensive_untap_spell(d: &Definition, p: &SpellProgram) -> bool {
    d.characteristics.kind == CardKind::Instant
        && d.spell.as_ref() == Some(p)
        && p.timing == SpellTiming::Instant
        && p.resolution == SpellResolution::Instructions
        && !has_required_cost(d)
        && matches!(
            p.instructions.as_slice(),
            [i] if matches!(i.verb(), kernel!(Untap { what: target_object!(0) }))
        )
        && p.targets.len() == 1
        && p.targets[0].domain == TargetDomain::BattlefieldPermanent
        && p.targets[0].filter.as_ref().is_some_and(|f| {
            f.types.is_empty()
                && f.non_types.is_empty()
                && f.non_colors.is_empty()
                && !f.opponent
                && !f.tapped
        })
}
// Match the complete strict public IR contract, without card/profile identity.
fn tap_source_creature_untap(d: &Definition, p: &SpellProgram) -> bool {
    use mtg_contracts::{Chooser, EvaluationStage, FunctioningZone};
    d.characteristics.kind == CardKind::Creature
        && p.timing == SpellTiming::Instant
        && p.functioning_zone == FunctioningZone::Stack
        && p.resolution == SpellResolution::Instructions
        && matches!(
            p.instructions.as_slice(),
            [i] if matches!(i.verb(), kernel!(Untap { what: target_object!(0) }))
        )
        && matches!(p.targets.as_slice(), [t] if t.slot == 0
            && !t.selection_id.is_empty() && t.chooser == Chooser::Controller
            && t.stage == EvaluationStage::Announcement
            && t.domain == TargetDomain::BattlefieldPermanent
            && t.filter.as_ref().is_some_and(|f| f.types == [CardKind::Creature]
                && f.non_types.is_empty() && f.non_colors.is_empty() && !f.opponent && !f.tapped))
        && d.activated.iter().any(|a| {
            a.program == *p
                && a.functioning_zone == FunctioningZone::Battlefield
                && a.cost.0.as_slice() == [mtg_contracts::CostTerm::TapSource]
        })
}
// Recognize only a complete ordinary pure creature keyword spell. Additional
// benefits, modal/activated programs and other grants retain their own policy.

// A distinct complete compound contract: the pump must not disappear into the
// pure keyword recognizer. CR 608.2c, 611.2a, 613.4c and 702.12:
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

fn contains_untap(p: &SpellProgram) -> bool {
    p.instructions.iter().any(|i| {
        matches!(
            i.verb(),
            kernel!(Untap {
                what: target_object!(_)
            })
        )
    })
}
fn activated_permanent_tap_program(d: &Definition, p: &SpellProgram) -> bool {
    d.characteristics.kind == CardKind::Artifact
        && p.timing == SpellTiming::Instant
        && p.resolution == SpellResolution::Instructions
        && p.targets.len() == 1
        && p.targets[0].domain == TargetDomain::BattlefieldPermanent
        && matches!(
            p.instructions.as_slice(),
            [i] if matches!(i.verb(), kernel!(Tap { what: target_object!(0) }))
        )
        && d.activated.iter().any(|a| {
            &a.program == p
                && a.cost.taps_source()
                && !a
                    .cost
                    .has_source_object_cost(mtg_contracts::ChosenCostAction::Sacrifice)
                && a.cost.chosen().is_none()
                && a.cost.mana().is_some()
        })
}
fn in_viewers_hand(view: &PermittedView, object: &VisibleObject) -> bool {
    object.zone == (Zone::Hand { owner: view.viewer })
}

/// The most times a turn a seat uses one ability of one object, which
/// another permanent can make free.
const MAX_USES: usize = 16;

/// CR 712.6c-e: the face of `o`, a card printed as `d`, that is up.
fn face_up<'a>(o: &VisibleObject, d: &'a Definition) -> &'a Definition {
    let up = o.faces.as_ref().and_then(|faces| faces.active_face);
    up.and_then(|face| d.face(face.into())).unwrap_or(d)
}

impl Strategy<'_> {
    pub(super) fn reserve_reactive_tap(&self, o: &VisibleObject) -> bool {
        self.def(o.values_oracle_id()).is_ok_and(|d| {
            d.activated.iter().any(|a| {
                a.cost.taps_source()
                    && a.cost.chosen().is_none()
                    && !a.cost.tap_life_sacrifice()
                    && a.program.timing == SpellTiming::Instant
                    && reactive_program(&a.program)
            })
        })
    }
    fn entry_program<'a>(
        &'a self,
        v: &'a PermittedView,
        s: &VisibleStackEntry,
        announced_grantor: Option<&str>,
    ) -> Option<(&'a Definition, &'a SpellProgram)> {
        let visible = |handle: &ObjectHandle| v.objects.iter().find(|o| &o.handle == handle);
        let face = |o: &VisibleObject| {
            let d = self.def(o.values_oracle_id()).ok()?;
            match &o.faces {
                Some(faces) => d.face(faces.active_face?.into()),
                None => Some(d),
            }
        };
        // The face an ability of card `id` is printed on: the one its source
        // has up, else the front.
        let source_face = |id: &str, source: Option<&ObjectHandle>| {
            let d = self.def(id).ok()?;
            let source = source.and_then(visible);
            let source = source.filter(|o| o.values_oracle_id() == id);
            Some(source.map_or(d, |o| face_up(o, d)))
        };
        let (d, p) = if let Some(t) = &s.triggered {
            match &t.ability {
                VisibleTriggerAbility::Intrinsic { index } => {
                    let source = t.source.as_ref().and_then(|s| s.current.as_ref());
                    let d = source_face(t.oracle_id.as_deref()?, source)?;
                    let a = d.triggered.get(*index as usize)?;
                    (d, ability_program(s, &a.program, a.modal.as_ref())?)
                }
                VisibleTriggerAbility::Granted { grant, installer } => {
                    // CR 113.7: the recipient is the ability's source, even
                    // when we need the grantor to recover its program.
                    let recipient = t.source.as_ref().and_then(|s| visible(s.current.as_ref()?));
                    let source = recipient
                        .and_then(face)
                        .or_else(|| self.def(t.oracle_id.as_deref()?).ok());
                    // CR 611.2c: the published grant carries the exact program
                    // even if a resolving spell has since left the stack.
                    let live =
                        recipient.and_then(|o| o.granted_abilities.iter().find(|a| a.id == *grant));
                    if let Some(mtg_core::query::GrantedRef::Triggered(a)) =
                        live.and_then(|g| super::mana_policy::granted_ability(self.catalog, g))
                        && let Some(d) = source
                    {
                        let program = ability_program(s, &a.program, a.modal.as_ref())?;
                        return Some((d, program));
                    }
                    // CR 113.7a: the grant can outlive either object. A departed
                    // grantor's Oracle ID alone does not identify a face. Use
                    // the indexed grant only if its program is unambiguous.
                    let lookup = |d: &'a Definition| {
                        mtg_core::granted_triggered(d, grant.clone())
                            .ok()
                            .and_then(|a| ability_program(s, &a.program, a.modal.as_ref()))
                            .map(|program| (d, program))
                    };
                    let (grantor, program) = match grant
                        .grantor()
                        .or(installer.as_ref())
                        .and_then(visible)
                        .and_then(face)
                    {
                        Some(d) => lookup(d)?,
                        None => {
                            let root = self.def(announced_grantor?).ok()?;
                            let mut matches = std::iter::once(root)
                                .chain(root.back_face.as_deref())
                                .filter_map(lookup);
                            let first = matches.next()?;
                            if matches.any(|(_, program)| program != first.1) {
                                return None;
                            }
                            first
                        }
                    };
                    // A token recipient need not have a catalog identity.
                    (source.unwrap_or(grantor), program)
                }
                // An emblem's public label does not identify a card program.
                VisibleTriggerAbility::Gained { .. }
                | VisibleTriggerAbility::Emblem { .. }
                | VisibleTriggerAbility::Followup { .. }
                | VisibleTriggerAbility::Rule { .. } => return None,
            }
        } else if let Some(a) = &s.ability {
            let d = source_face(&a.oracle_id, a.source.current.as_ref())?;
            let ActivatedAbilityIdentity::Printed { index } = a.ability else {
                return None;
            };
            let a = d.activated.get(index as usize)?;
            (d, ability_program(s, &a.program, a.modal.as_ref())?)
        } else {
            let d = face(visible(s.spell.as_ref()?)?)?;
            (d, spell_program(s, d)?)
        };
        Some((d, p))
    }
    /// CR 603.3d: only the top entry owns this target decision's source.
    pub(super) fn target_program<'a>(
        &'a self,
        observation: &'a Observation,
    ) -> Option<(&'a Definition, &'a SpellProgram)> {
        let v = &observation.view;
        let grantor = observation
            .decision_context
            .as_ref()
            .and_then(|context| context.source.as_ref())
            .filter(|source| source.kind == mtg_core::DecisionSourceKind::Triggered)
            .map(|source| source.oracle_id.as_str());
        self.entry_program(v, v.stack.last()?, grantor)
    }
    pub(super) fn top_program<'a>(
        &'a self,
        v: &'a PermittedView,
    ) -> Option<(&'a Definition, &'a SpellProgram)> {
        self.entry_program(v, v.stack.last()?, None)
    }
    /// CR 601.2c, 601.2f: a spell's total can count its targets. When the
    /// chosen targets leave the total the spell would lock at unfunded, try
    /// the other counts each counted slot allows (fewer first, then more),
    /// pricing each with the engine, and keep the first a plan funds.
    pub(super) fn payable_target_count(
        &self,
        v: &PermittedView,
        game: &mtg_core::Game,
        picks: &mut [Vec<u32>],
        counted: &[(usize, usize, usize, Vec<u32>)],
        rules: &[JointRule],
    ) {
        if counted.is_empty() {
            return;
        }
        let quote = |adding: usize| {
            let adding = u32::try_from(adding).ok()?;
            game.quote_announced_targets_cost(v.viewer, adding).ok()
        };
        let total = |picks: &[Vec<u32>]| picks.iter().map(Vec::len).sum::<usize>();
        let funded = |cost: &ManaCost| {
            mana_policy::plan_quotes(
                self.catalog,
                v,
                None,
                &[],
                &[mana_policy::FundingQuote {
                    reserved_energy: None,
                    cost,
                    reserved: &[],
                }],
                true,
            )
            .is_some()
        };
        let chosen = total(picks);
        let Some(cost) = quote(chosen) else { return };
        if funded(&cost) {
            return;
        }
        // A total no count changes was priced as the cast was offered.
        if [0, chosen + 1]
            .into_iter()
            .all(|n| quote(n).as_ref() == Some(&cost))
        {
            return;
        }
        for (ordinal, min, max, rest) in counted {
            let kept = picks[*ordinal].clone();
            // CR 115.3: a further target must not repeat one a joined slot names.
            let rest: Vec<u32> = rest
                .iter()
                .copied()
                .filter(|i| {
                    !rules.iter().any(|rule| {
                        matches!(rule, JointRule::Distinct { slots }
                            if slots.contains(&(*ordinal as u32))
                                && slots.iter().any(|s| *s as usize != *ordinal
                                    && picks.get(*s as usize).is_some_and(|p| p.contains(i))))
                    })
                })
                .collect();
            let most = (*max).min(kept.len() + rest.len());
            let counts = (*min..kept.len())
                .rev()
                .chain(kept.len() + 1..=most)
                .take(64);
            for count in counts {
                picks[*ordinal] = kept.iter().chain(&rest).take(count).copied().collect();
                if quote(total(picks)).is_some_and(|cost| funded(&cost)) {
                    return;
                }
            }
            picks[*ordinal] = kept;
        }
    }
    fn targetable(&self, v: &PermittedView, o: &VisibleObject) -> bool {
        !o.has_keyword_ability(KeywordAbility::Shroud)
            && (o.controller == v.viewer || !o.has_keyword_ability(KeywordAbility::Hexproof))
    }
    fn value(&self, o: &VisibleObject) -> Quantity {
        let Some(c) = &o.characteristics else {
            return Quantity::zero();
        };
        let mut n = c.printed_mana_value();
        n.add(&c.power.clone().unwrap_or_default().max(Quantity::zero()));
        n.add(&1.into());
        n
    }

    fn harmful_attachment(&self, d: &Definition) -> bool {
        use mtg_contracts::kir::{Change, CombatRule, StaticRule};
        d.static_abilities.iter().any(|ability| match &ability.effect {
            StaticEffect::Continuous(kir::Lasting { hold: kir::Open { scope: affects, .. }, changes }) if affects.attachment().is_some() => changes.iter().any(|change| {
                matches!(change, Change::PowerToughness { power, toughness }
                    if [power, toughness].into_iter().filter_map(|n| n.as_fixed()).any(Quantity::is_negative))
            }),
            StaticEffect::Rule { rule: StaticRule::Combat { affects, rules }, .. } => {
                affects.attachment().is_some()
                    && CombatRule::restrictions(rules)
                        .any(|ban| ban == mtg_contracts::CreatureRestriction::CantAttackOrBlock)
            }
            _ => false,
        })
    }
    pub(super) fn target_beneficial(&self, d: &Definition, p: &SpellProgram, slot: u32) -> bool {
        if d.becomes_aura() {
            return !self.harmful_attachment(d);
        }
        p.instructions.iter().any(|i| match i.verb() {
            // CR 122.1a: a -1/-1 counter shrinks its recipient.
            kernel!(PutCounters { parts }) => parts.iter().any(|part| {
                matches!(part.on, target_object!(target_slot) if target_slot == slot)
                    && !matches!(
                        part.counter,
                        kir::CounterKind::MinusOneMinusOne | kir::CounterKind::Stun
                    )
            }),
            kernel!(InstallReplacement {
                replacement: kir::Replacement {
                    event: kir::ReplacedEvent::Destroy { object, .. },
                    ..
                },
                ..
            }) => object.named().iter().any(
                |(what, _)| matches!(what, kir::Ref::Target { slot: target } if *target == slot),
            ),
            verb if let Some((
                target_object!(target_slot),
                kir::Change::PowerToughness {
                    power: fixed!(power),
                    toughness: fixed!(toughness),
                },
            )) = verb.and_then(kir::Verb::temporary_modification) =>
            {
                *target_slot == slot && !power.is_negative() && !toughness.is_negative()
            }
            kernel!(GainLife {
                player: target_player!(target_slot),
                ..
            })
            | kernel!(Draw {
                player: target_player!(target_slot),
                amount: fixed!(_)
            })
            | kernel!(Draw {
                player: target_player!(target_slot),
                amount: announced_x!()
            }) => *target_slot == slot,
            _ => false,
        })
    }
    // Core decides legality; this ranks only objects that inhabit the domain
    // and satisfy the filter under the shared evaluators. An unknown answer is
    // settled by core's own candidate list, never by a guess.
    fn object_matches(
        &self,
        v: &PermittedView,
        o: &VisibleObject,
        t: &TargetSpec,
        authoritative_candidate: bool,
    ) -> bool {
        // Graveyard-group cards are chosen with their owner, never ranked here.
        if o.characteristics.is_none()
            || matches!(t.domain, TargetDomain::PlayerGraveyardCards { .. })
        {
            return false;
        }
        let facts = query::in_view(v, o);
        let settled = |answer: Tri| match answer {
            Tri::Yes => true,
            Tri::No => false,
            Tri::Unknown => authoritative_candidate,
        };
        let domain = match &t.domain {
            TargetDomain::StackOrBattlefield => &TargetDomain::BattlefieldPermanent,
            pure => pure,
        };
        if !settled(query::matches_target_domain(&facts, v.viewer, domain)) {
            return false;
        }
        if matches!(
            t.domain,
            TargetDomain::GraveyardCard { .. }
                | TargetDomain::OwnGraveyardCard
                | TargetDomain::OwnGraveyardCreatureCard
        ) {
            return true;
        }
        self.targetable(v, o)
            && t.filter
                .as_ref()
                .is_none_or(|f| settled(query::matches_permanent_filter(&facts, v.viewer, f)))
    }
    pub(super) fn object_target(
        &self,
        v: &PermittedView,
        d: &Definition,
        p: &SpellProgram,
        t: &TargetSpec,
        candidates: Option<&[ObjectHandle]>,
    ) -> Option<ObjectHandle> {
        if p.instructions.iter().any(|i| {
            matches!(
                i.verb(),
                kernel!(Untap {
                    what: target_object!(_)
                })
            )
        }) {
            if tap_source_creature_untap(d, p) {
                return v.objects.iter().filter(|o| {
                    o.controller == v.viewer && o.tapped
                        && o.characteristics.as_ref().is_some_and(|c| c.has_type(CardKind::Creature))
                        && candidates.is_none_or(|cs| cs.contains(&o.handle))
                        && self.object_matches(v, o, t, candidates.is_some())
                        // Conservatively exclude every visible catalog untapper,
                        // including self, so autonomous activations cannot cycle.
                        && self.def(o.values_oracle_id()).is_ok_and(|target|
                            !target.activated.iter().any(|a| contains_untap(&a.program)))
                }).max_by_key(|o| (self.value(o), &o.handle)).map(|o| o.handle.clone());
            }
            return self.defensive_untap_target(v, d, p, t, candidates);
        }
        self.desirable_objects(v, d, p, t, candidates)
            .max_by_key(|o| (self.value(o), &o.handle))
            .map(|o| o.handle.clone())
    }
    /// The objects `object_target` ranks for an ordinary target slot.
    fn desirable_objects<'v>(
        &'v self,
        v: &'v PermittedView,
        d: &Definition,
        p: &SpellProgram,
        t: &'v TargetSpec,
        candidates: Option<&'v [ObjectHandle]>,
    ) -> impl Iterator<Item = &'v VisibleObject> {
        let own = self.target_beneficial(d, p, t.slot)
            || t.domain == TargetDomain::OwnGraveyardCreatureCard;
        // A paid source-tap activation should change its target's status.
        // Ordinary tap spells may still gain value from their draw follow-up.
        let needs_untapped = activated_permanent_tap_program(d, p);
        let indestructible_useless = sole_target_destruction(p, t.slot);
        v.objects.iter().filter(move |o| {
            candidates.is_none_or(|cs| cs.contains(&o.handle))
                && (!needs_untapped || !o.tapped)
                && (!indestructible_useless
                    || !o.has_keyword_ability(KeywordAbility::Indestructible))
                && self.object_matches(v, o, t, candidates.is_some())
                && (o.controller == v.viewer) == own
        })
    }
    // Priority in DeclareAttackers follows the actual attack and precedes the
    // blocker decision (CR 508.2, 509.1h, 702.9). Never infer that flight removes
    // existing blocks. Deliberately omit speculative precombat/defensive uses.

    // Deliberately narrow: inspect the next completed public invocation, or
    // unambiguous one-on-one combat with no intervening stack. No hidden facts,
    // speculative future targets, multi-block allocation or outcome search.

    fn defensive_untap_target(
        &self,
        v: &PermittedView,
        d: &Definition,
        p: &SpellProgram,
        t: &TargetSpec,
        candidates: Option<&[ObjectHandle]>,
    ) -> Option<ObjectHandle> {
        if !defensive_untap_spell(d, p) {
            return None;
        }
        let mut entries = v.stack.iter().rev();
        let mut threat = entries.next()?;
        // Target selection exposes our newly proposed spell above the threat.
        // Skip exactly that incomplete ordinary untap spell, never an unrelated
        // entry or a completed spell that may have changed the useful response.
        if !threat.cast_complete
            && threat.controller == v.viewer
            && threat.ability.is_none()
            && threat.triggered.is_none()
            && self
                .entry_program(v, threat, None)
                .is_some_and(|(top, program)| {
                    top.oracle_id == d.oracle_id && defensive_untap_spell(top, program)
                })
        {
            threat = entries.next()?;
        }
        if !threat.cast_complete
            || threat.controller == v.viewer
            || threat.ability.is_some()
            || threat.triggered.is_some()
        {
            return None;
        }
        let (source, incoming) = self.entry_program(v, threat, None)?;
        if !tapped_destroy_program(source, incoming) {
            return None;
        }
        incoming
            .instructions
            .iter()
            .filter_map(|i| {
                let (target_slot, ..) = i.target_destroy()?;
                let target_slot = &target_slot;
                let handle = threat
                    .targets
                    .get(*target_slot as usize)?
                    .current
                    .as_ref()?;
                let spec = incoming.targets.get(*target_slot as usize)?;
                let filter = spec.filter.as_ref()?;
                v.objects.iter().find(|o| {
                    &o.handle == handle
                    && o.controller == v.viewer && o.tapped
                    && candidates.is_none_or(|cs| cs.contains(handle))
                    && self.object_matches(v, o, t, candidates.is_some())
                    // The incoming spell must still be a threat for its own
                    // caster. Hexproof can already protect our permanent.
                    && !o.has_keyword_ability(KeywordAbility::Shroud)
                    && (o.controller == threat.controller
                        || !o.has_keyword_ability(KeywordAbility::Hexproof))
                    // The incoming filter is relative to its own controller.
                    && query::matches_permanent_filter(
                        &query::in_view(v, o),
                        threat.controller,
                        filter,
                    )
                    .is_yes()
                })
            })
            .max_by_key(|o| (self.value(o), &o.handle))
            .map(|o| o.handle.clone())
    }
    pub(super) fn player_target(
        &self,
        v: &PermittedView,
        candidates: &[PlayerId],
        own: bool,
    ) -> Option<PlayerId> {
        candidates
            .iter()
            .copied()
            .filter(|p| (*p == v.viewer) == own)
            .min_by_key(|p| {
                (
                    v.players
                        .iter()
                        .find(|r| r.player == *p)
                        .map(|r| r.life.clone())
                        .unwrap_or_default(),
                    *p,
                )
            })
            .or_else(|| candidates.first().copied())
    }
    pub(super) fn stack_target(
        &self,
        v: &PermittedView,
        t: &TargetSpec,
        candidates: Option<&[StackHandle]>,
    ) -> Option<StackHandle> {
        v.stack
            .iter()
            .filter(|s| {
                s.cast_complete
                    && s.handle
                        .as_ref()
                        .is_some_and(|h| candidates.is_none_or(|cs| cs.contains(h)))
            })
            .filter(|s| {
                use mtg_contracts::StackTargetClass;
                let (classes, predicate, target_count) = match &t.domain {
                    TargetDomain::Stack {
                        classes,
                        predicate,
                        target_count,
                    } => (classes.as_slice(), predicate.as_ref(), *target_count),
                    TargetDomain::StackOrBattlefield => {
                        (&[StackTargetClass::Spell][..], None, None)
                    }
                    _ => return false,
                };
                if target_count.is_some_and(|count| {
                    s.targets.len()
                        + s.player_targets.len()
                        + s.entity_targets.len()
                        + s.stack_targets.len()
                        != count as usize
                }) {
                    return false;
                }
                if s.controller == v.viewer && !predicate.is_some_and(|p| p.names_you()) {
                    return false;
                }
                if s.spell.is_some() {
                    classes.contains(&StackTargetClass::Spell)
                        && predicate.is_none_or(|predicate| {
                            self.entry_program(v, s, None).is_some_and(|(d, _)| {
                                // CR 611.2c: the published spell carries
                                // changes to its characteristics.
                                let characteristics = v
                                    .objects
                                    .iter()
                                    .find(|o| Some(&o.handle) == s.spell.as_ref())
                                    .and_then(|o| o.characteristics.as_ref())
                                    .map(|c| std::borrow::Cow::Owned(c.to_characteristics()))
                                    .unwrap_or_else(|| {
                                        std::borrow::Cow::Borrowed(&d.characteristics)
                                    });
                                let mana_value = s
                                    .mana_value
                                    .clone()
                                    .unwrap_or_else(|| d.characteristics.printed_mana_value());
                                query::stack_object_matches_predicate(
                                    Some((characteristics.as_ref(), &mana_value)),
                                    s.controller,
                                    v.viewer,
                                    predicate,
                                )
                            })
                        })
                } else {
                    (s.ability.is_some() && classes.contains(&StackTargetClass::ActivatedAbility)
                        || s.triggered.is_some()
                            && classes.contains(&StackTargetClass::TriggeredAbility))
                        && predicate.is_none_or(|predicate| {
                            query::stack_object_matches_predicate(
                                None,
                                s.controller,
                                v.viewer,
                                predicate,
                            )
                        })
                }
            })
            .max_by_key(|s| {
                (
                    s.mana_value
                        .clone()
                        .or_else(|| {
                            self.entry_program(v, s, None)
                                .map(|(d, _)| d.characteristics.printed_mana_value())
                        })
                        .unwrap_or_default(),
                    s.handle.clone(),
                )
            })
            .and_then(|s| s.handle.clone())
    }
    fn sacrifice_objects<'a>(
        &self,
        v: &'a PermittedView,
        f: &mtg_contracts::kir::Pred,
    ) -> Vec<&'a VisibleObject> {
        v.objects
            .iter()
            .filter(|o| {
                let facts = query::in_view(v, o);
                query::is_controlled_permanent(&facts, v.viewer)
                    && query::matches_battlefield_pred(&facts, v.viewer, f).is_yes()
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
                                who: kir::Ref::Target { slot: target_slot },
                            },
                        ],
                        fixed!(amount),
                    ) => {
                        if s.entity_targets
                            .get(*target_slot as usize)
                            .is_some_and(|t| entity_matches(t, target))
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
                    i if let Some(target_slot) = removal_target(i) => s
                        .targets
                        .get(target_slot as usize)
                        .is_some_and(|t| t.current.as_ref() == Some(&o.handle)),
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
    fn sacrifice_worthwhile(&self, v: &PermittedView, p: &SpellProgram, o: &VisibleObject) -> bool {
        if o.token.is_some() || self.about_to_die(v, o) {
            return true;
        }
        let amount = { self.damage_amount(v, p) };
        v.players.iter().any(|r| {
            r.player != v.viewer && v.live_turn_order.contains(&r.player) && r.life <= amount
        }) || v.objects.iter().any(|t| {
            t.controller != v.viewer
                && super::in_play(t)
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
    pub(super) fn sacrifice_choices(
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
    fn expendable(&self, o: &VisibleObject) -> bool {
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
    pub(super) fn damage_target(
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
    fn wipe_score(&self, v: &PermittedView, p: &SpellProgram, x: &Quantity) -> Option<Quantity> {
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
                            if super::in_play(o)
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
    /// `base` is the option that replaces the mana cost. `quote` is the
    /// engine's way to cast it (game, proposal, X); with it, each hybrid
    /// announcement is quoted in the lock order (CR 601.2f).
    fn casting_mana_plan(
        &self,
        view: &PermittedView,
        definition: &Definition,
        card: Option<&ObjectHandle>,
        base: Option<&CastOption>,
        cost: ManaCost,
        quote: Option<(&mtg_core::Game, &Proposal, &Declaration)>,
    ) -> Option<(
        Vec<mtg_contracts::HybridPayment>,
        std::collections::VecDeque<mana_policy::PlannedMana>,
    )> {
        let symbols = base.map_or(&definition.characteristics.hybrid_mana, |o| &o.hybrid);
        let quote = quote.filter(|_| !symbols.is_empty());
        let tap_kind = if definition.convoke {
            Some(CardKind::Creature)
        } else if definition.improvise {
            Some(CardKind::Artifact)
        } else {
            None
        };
        // CR 601.2f-h: each announcement's total is quoted in lock order
        // (announcements before reductions), then delve, convoke or
        // improvise may pay part of that total.
        mana_policy::first_funded_announcement(view, symbols, |choices, allow_sacrifice| {
            let total = match quote {
                Some((game, way, declared)) => {
                    let mut declared = declared.clone();
                    declared.hybrid = choices.to_vec();
                    game.quote(way, &declared).ok()?
                }
                None => {
                    let mut total = cost.clone();
                    for choice in choices {
                        choice.add_to(&mut total);
                    }
                    total
                }
            };
            let total = if definition.delve {
                super::delve_mana_due(total, view, card)
            } else {
                total
            };
            let modified = tap_kind.map(|kind| super::tap_payment_plan(view, &total, kind));
            let mut quotes = Vec::with_capacity(2);
            if let Some((due, reserved)) = &modified {
                quotes.push(mana_policy::FundingQuote {
                    reserved_energy: None,
                    cost: due,
                    reserved,
                });
            }
            quotes.push(mana_policy::FundingQuote {
                reserved_energy: None,
                cost: &total,
                reserved: &[],
            });
            mana_policy::plan_quotes(self.catalog, view, None, &[], &quotes, allow_sacrifice)
        })
    }

    /// A public upper estimate of the mana the viewer can make, from
    /// production symbols and floating mana; no deck-size bound or
    /// catalog fingerprint is involved.
    pub(super) fn mana_upper(&self, v: &PermittedView) -> usize {
        v.objects
            .iter()
            .filter(|o| super::in_play(o) && o.controller == v.viewer && !o.tapped)
            .map(|o| {
                self.def(o.values_oracle_id())
                    .ok()
                    .map(|d| {
                        d.mana_abilities
                            .iter()
                            .chain(
                                super::mana_policy::granted_mana(self.catalog, o).map(|(_, a)| a),
                            )
                            .map(|a| {
                                match super::mana_policy::active_production(
                                    v,
                                    o.controller,
                                    Some(o),
                                    &a.production,
                                )
                                .as_ref()
                                {
                                    mtg_contracts::ManaProduction::Fixed { symbols } => {
                                        symbols.len()
                                    }
                                    mtg_contracts::ManaProduction::ChooseDevotion {} => {
                                        [Color::W, Color::U, Color::B, Color::R, Color::G]
                                            .into_iter()
                                            .filter_map(|color| {
                                                super::mana_policy::devotion(v, v.viewer, color)
                                                    .to_u32()
                                            })
                                            .max()
                                            .unwrap_or_default()
                                            as usize
                                    }
                                    mtg_contracts::ManaProduction::Combination {
                                        count, ..
                                    } => super::mana_policy::repeated_amount(
                                        count,
                                        Some(o),
                                        |_, _| v.objects.len(),
                                    )
                                    .to_u32()
                                    .unwrap_or_default()
                                        as usize,
                                    mtg_contracts::ManaProduction::Repeated { symbols, count } => {
                                        let quantity = super::mana_policy::repeated_amount(
                                            count,
                                            Some(o),
                                            |_, _| v.objects.len(),
                                        );
                                        symbols.len().saturating_mul(
                                            quantity.to_u32().unwrap_or_default() as usize,
                                        )
                                    }
                                    mtg_contracts::ManaProduction::Bundles { options } => {
                                        options.iter().map(Vec::len).max().unwrap_or_default()
                                    }
                                    mtg_contracts::ManaProduction::Choose { amount, .. } => amount
                                        .as_fixed()
                                        .and_then(|n| n.to_u32())
                                        .map_or(0, |n| n as usize),
                                    _ => 1,
                                }
                            })
                            .max()
                            .unwrap_or(usize::from(
                                d.characteristics.kind == CardKind::Land && d.characteristics.basic,
                            ))
                    })
                    .unwrap_or(0)
            })
            .sum::<usize>()
            + v.players
                .iter()
                .find(|r| r.player == v.viewer)
                .map(|r| {
                    r.mana
                        .values()
                        .map(|n| n.to_string().parse::<usize>().unwrap_or(0))
                        .sum::<usize>()
                })
                .unwrap_or(0)
    }

    pub(super) fn choose_x(
        &self,
        v: &PermittedView,
        d: &Definition,
        p: &SpellProgram,
        card: Option<&ObjectHandle>,
        base: Option<&CastOption>,
        quote: Option<(&mtg_core::Game, &Proposal)>,
    ) -> Option<Quantity> {
        let mana_upper = self.mana_upper(v);
        // CR 107.3a, 119.4, 704.5a: an X paid in life is bounded by life,
        // and never spends all of it. An X of sacrifices is bounded by the
        // permanents (CR 601.2b).
        let upper = if d.announces_x() || !d.required_terms_announce_x() {
            mana_upper
        } else if let Some(cost) = spell_sacrifice(d, p).filter(|cost| cost.announces_x()) {
            self.sacrifice_objects(v, &cost.filter).len()
        } else {
            v.players
                .iter()
                .find(|r| r.player == v.viewer)
                .and_then(|r| r.life.to_usize())
                .map_or(0, |life| life.saturating_sub(1))
        };
        // CR 601.2b-c: an exact- or up-to-X group names at most the
        // targets this policy would choose, opponents among them for "any
        // target" (CR 115.4), and a "mana value X or less"
        // card needs X of at least its printed mana value (exactly it for
        // "mana value X").
        let counted = matches!(p.variable_target_count(), Some(kir::VariableTargetCount::X));
        let wanted = p.targets.first().filter(|_| counted).map(|t| {
            let opponents = if t.domain == TargetDomain::AnyDamageTarget {
                v.players.iter().filter(|r| r.player != v.viewer).count()
            } else {
                0
            };
            opponents + self.desirable_objects(v, d, p, t, None).count()
        });
        let x_filtered = p
            .targets
            .first()
            .and_then(|t| Some((t, t.announced_x_mana_value()?)));
        let filtered_cards: Vec<(Quantity, Quantity)> = x_filtered
            .map(|(t, _)| {
                self.desirable_objects(v, d, p, t, None)
                    .filter_map(|o| {
                        let card = o.characteristics.as_ref()?;
                        Some((card.printed_mana_value(), self.value(o)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut best = Quantity::zero();
        let mut chosen = None;
        // This is a bounded policy search, including on views with extended mana production.
        for n in usize::from(x_filtered.is_none())..=upper.min(64) {
            if wanted.is_some_and(|wanted| n > wanted) {
                break;
            }
            let x = Quantity::from(n as i64);
            let cost = match quote {
                Some((game, way)) => game
                    .quote(way, &Declaration::announcing([], Some(&x), &[]))
                    .ok()?,
                None => {
                    let mut cost = d.characteristics.mana_cost.clone();
                    cost.generic.add(&mtg_contracts::x_part(
                        d.characteristics.mana_cost_x,
                        Some(&x),
                    ));
                    cost
                }
            };
            let declared = Declaration::announcing([], Some(&x), &[]);
            let quote = quote.map(|(game, way)| (game, way, &declared));
            if self
                .casting_mana_plan(v, d, card, base, cost, quote)
                .is_none()
            {
                break;
            }
            // The best card the announced X admits; the smallest such X wins.
            let filtered_score = x_filtered.map(|(_, cmp)| {
                filtered_cards
                    .iter()
                    .filter(|(value, _)| match cmp {
                        kir::Cmp::Exactly => *value == x,
                        _ => *value <= x,
                    })
                    .map(|(_, score)| score.clone().max(Quantity::from(1)))
                    .max()
                    .unwrap_or_default()
            });
            let score = filtered_score
                .or_else(|| self.wipe_score(v, p, &x))
                .unwrap_or_else(|| {
                    let caps_draw = p.instructions.iter().any(|instruction| {
                        matches!(
                            instruction.verb(),
                            kernel!(Draw {
                                player: kir::PlayerExpr::Is { .. },
                                amount: announced_x!()
                            })
                        )
                    });
                    if caps_draw
                        && v.players
                            .iter()
                            .find(|player| player.player == v.viewer)
                            .is_none_or(|player| n >= player.library_count as usize)
                    {
                        Quantity::zero()
                    } else if counted || p.instructions.iter().any(announced_x) {
                        x.clone()
                    } else {
                        Quantity::zero()
                    }
                });
            if score > best {
                best = score;
                chosen = Some(x);
            }
        }
        chosen
    }
    fn program_ready(&self, v: &PermittedView, d: &Definition, p: &SpellProgram) -> bool {
        self.program_ready_with_x(v, d, p, None)
    }
    /// `x` is an activation's planned X; a spell's X is chosen from its own
    /// cast quote.
    fn program_ready_with_x(
        &self,
        v: &PermittedView,
        d: &Definition,
        p: &SpellProgram,
        x: Option<&Quantity>,
    ) -> bool {
        if p.instructions.iter().any(|i| {
            matches!(
                i.verb(),
                kernel!(Untap {
                    what: target_object!(_)
                })
            )
        }) && !defensive_untap_spell(d, p)
            && !tap_source_creature_untap(d, p)
        {
            return false;
        }
        // CR 107.3a: an X of sacrifices may be 0.
        if let Some(cost) = spell_sacrifice(d, p)
            && !cost.announces_x()
            && !self
                .sacrifice_objects(v, &cost.filter)
                .iter()
                .any(|o| self.sacrifice_worthwhile(v, p, o))
        {
            return false;
        }
        let x = if let Some(x) = x {
            x.clone()
        } else if p.instructions.iter().any(announced_x) {
            let Some(x) = self.choose_x(v, d, p, None, None, None) else {
                return false;
            };
            x
        } else {
            Quantity::zero()
        };
        if self
            .wipe_score(v, p, &x)
            .is_some_and(|score| score <= Quantity::zero())
        {
            return false;
        }
        p.targets.iter().all(|t| match t.domain {
            TargetDomain::PlayerGraveyardCards { .. } => true, // The owning player is mandatory, cards are optional.
            TargetDomain::Stack { .. } => self.stack_target(v, t, None).is_some(),
            TargetDomain::StackOrBattlefield => {
                self.stack_target(v, t, None).is_some()
                    || self.object_target(v, d, p, t, None).is_some()
            }
            TargetDomain::PlayerOrPlaneswalker => !v.live_turn_order.is_empty(),
            TargetDomain::AnyPlayer
            | TargetDomain::OpponentPlayer
            | TargetDomain::AnyDamageTarget => v.live_turn_order.iter().any(|p| *p != v.viewer),
            _ => self.object_target(v, d, p, t, None).is_some(),
        })
    }
    pub(super) fn definition_ready(&self, v: &PermittedView, d: &Definition) -> bool {
        // The worth of a whole hand or board given up isn't weighed here.
        !d.required_objects().any(ChosenObjectCost::takes_all)
            && d.spell.as_ref().is_none_or(|p| self.program_ready(v, d, p))
    }

    fn reactive_ready(&self, v: &PermittedView, d: &Definition, p: &SpellProgram) -> bool {
        // Only the ordinary spell is recognized here. An activated program
        // does not acquire this policy.
        self.program_ready(v, d, p)
            && (reactive_spell(d, p) || tapped_destroy_spell(d, p) || defensive_untap_spell(d, p))
    }

    fn cast(
        &mut self,
        v: &PermittedView,
        o: &VisibleObject,
        d: &Definition,
        game: Option<&mtg_core::Game>,
    ) -> Option<Action<Viewer>> {
        // Split candidates use the engine's per-half decisions below.
        if d.layout == FaceLayout::Split {
            return None;
        }
        self.cast_face(v, o, d, CardFace::Front, game)
    }

    fn cast_face(
        &mut self,
        v: &PermittedView,
        o: &VisibleObject,
        d: &Definition,
        face: CardFace,
        game: Option<&mtg_core::Game>,
    ) -> Option<Action<Viewer>> {
        if self.memory.payment.failed[usize::from(v.viewer.0)]
            .iter()
            .any(|failed| {
                matches!(failed, PaymentAction::Cast(id, zone, failed_face)
                if id == &d.oracle_id && *zone == o.zone && *failed_face == face)
            })
        {
            return None;
        }
        if !self.definition_ready(v, d)
            && (game.is_none()
                || (d.keyed_cast_options()).all(|(_, option)| option.program().is_none()))
        {
            return None;
        }
        // Keep reactive modes available for their priority window rather than
        // spending the card on its unconditional mode during development.
        if let Some(p) = &d.spell
            && p.timing == SpellTiming::Instant
            && reactive_spell(d, p)
            && !self.reactive_ready(v, d, p)
        {
            return None;
        }
        let graveyard = o.zone == (Zone::Graveyard { owner: v.viewer });
        // CR 709.3a: d is the chosen face. An observation alone can
        // price its printed graveyard route only.
        if game.is_none() && graveyard && !d.can_cast_from_graveyard() {
            return None;
        }
        // CR 118.9: the graveyard route may replace the mana cost. The quote
        // checks what it takes besides.
        let route = (d.opening(CastZone::Graveyard))
            .filter(|_| graveyard)
            .map(|(_, option)| option);
        let base = route.filter(|option| option.role == CastRole::Instead);
        let route_mana = base.map(CastOption::mana_paid);
        // CR 601.2a-b: the ways the engine lets it be cast now.
        let ways = game.map(|game| {
            let action = Action::cast(o.handle.clone(), face);
            game.proposals(v.viewer, &action).unwrap_or_default()
        });
        let own = (ways.iter().flatten()).find(|way| way.needs.is_none());
        let quote = game.zip(own);
        // CR 601.2c, 601.2f: when a reduction counts the targets still to be
        // announced, this quote is only the highest the total can lock at;
        // it never withholds the cast. Target choice prices the real total.
        // Read only when no plan is found.
        let bounded = || {
            game.is_some_and(|game| {
                game.cast_cost_reduced_by_targets(v.viewer, &o.handle, face)
                    .unwrap_or(false)
            })
        };
        let x = if let Some(p) = &d.spell
            && (base.map_or(d.announces_x(), |option| option.x > 0) || d.required_mana_x())
        {
            let castable = game.is_none() || own.is_some();
            match castable
                .then(|| self.choose_x(v, d, p, Some(&o.handle), base, quote))
                .flatten()
            {
                Some(x) => Some(x),
                // CR 107.3: zero is the least X; the lock prices the rest.
                None if bounded() => Some(Quantity::zero()),
                None => return None,
            }
        } else {
            None
        };
        // CR 118.8: the cost it pays of a required choice, mana before
        // anything it would give up.
        let mut branch = None;
        if d.cast_options.iter().any(CastOption::branch) {
            let (game, way) = quote?;
            let mut payable = game.payable_branches(way).ok()?;
            payable.sort_by_key(|key| d.cast_option(*key).is_none_or(|o| o.mana.is_none()));
            let branched = payable.into_iter().find(|key| {
                let declared = Declaration::announcing([OptionRef::Printed(*key)], x.as_ref(), &[]);
                game.quote(way, &declared).is_ok_and(|cost| {
                    let quote = Some((game, way, &declared));
                    self.casting_mana_plan(v, d, Some(&o.handle), base, cost, quote)
                        .is_some()
                })
            })?;
            branch = Some(OptionRef::Printed(branched));
        }
        let declared = Declaration::announcing(branch.clone(), x.as_ref(), &[]);
        let ordinary_cost = match game {
            Some(game) => own.and_then(|way| game.quote(way, &declared).ok()),
            // CR 601.2f: use an engine quote for a graveyard cast with
            // nonmana payments, which the engine checks along with the mana.
            None if route.is_some_and(|option| !option.terms.is_empty()) => return None,
            None if d.static_abilities.iter().any(|a| {
                matches!(
                    &a.effect,
                    StaticEffect::Rule {
                        rule: kir::StaticRule::SpellCost {
                            multiplier: Some(kir::Amount::CountPlayers { .. }),
                            ..
                        },
                        ..
                    }
                )
            }) =>
            {
                return None;
            }
            None => {
                let mut cost = route_mana.unwrap_or_else(|| d.characteristics.mana_cost.clone());
                let printed = base.map_or(d.characteristics.mana_cost_x, |option| option.x);
                cost.generic
                    .add(&mtg_contracts::x_part(printed, x.as_ref()));
                if o.zone == (Zone::Command { owner: v.viewer })
                    && let Some(c) = v
                        .commanders
                        .iter()
                        .find(|c| c.oracle_id == o.oracle_id && c.history.owner == v.viewer)
                {
                    cost.generic.add(&c.next_tax);
                }
                Some(cost)
            }
        };
        let symbols = base.map_or(&d.characteristics.hybrid_mana, |option| &option.hybrid);
        let unchanged_cost = symbols.is_empty() && !has_required_cost(d);
        let mut selected_cost = own.zip(branch).and_then(|(way, key)| way.option_id(&key));
        let (mut cost, choices, mut plan) = match ordinary_cost.clone().and_then(|cost| {
            let (choices, plan) = self.casting_mana_plan(
                v,
                d,
                Some(&o.handle),
                base,
                cost.clone(),
                quote.map(|(game, way)| (game, way, &declared)),
            )?;
            Some((cost, choices, plan))
        }) {
            Some(plan) => plan,
            // The payment step plans from the total that locks.
            None if bounded()
                && let Some(cost) = ordinary_cost =>
            {
                (cost, vec![], std::collections::VecDeque::new())
            }
            // CR 118.9: try the printed alternative if the ordinary cast
            // has no legal, funded plan.
            None => {
                if x.is_some() {
                    return None;
                }
                // Only the engine quote includes the tax, increases and
                // reductions that lock with the alternative (CR 601.2f); an
                // observation alone never plans one.
                let (way, option) = (ways.iter().flatten()).find_map(|way| {
                    let option = match way.needs.as_ref()? {
                        OptionRef::Printed(key) => d.cast_option(*key)?,
                        _ => return None,
                    };
                    (option.x == 0).then_some((way, option))
                })?;
                let alt = game?.quote(way, &Declaration::default()).ok()?;
                let (choices, plan) =
                    self.casting_mana_plan(v, d, Some(&o.handle), Some(option), alt.clone(), None)?;
                selected_cost = way.option_id(way.needs.as_ref()?);
                (alt, choices, plan)
            }
        };
        // CR 702.33c: Develop buys one repeatable payment when the locked
        // total can be funded. A quote prices it before any reductions, and
        // prices no chosen object, so a payment that takes one is never free.
        if selected_cost.is_none()
            && unchanged_cost
            && let Some((game, way)) = quote
            && let Some((key, _)) = d
                .keyed_cast_options()
                .find(|(_, option)| option.repeats() && option.chosen_object().is_none())
                .map(|(key, option)| (OptionRef::Printed(key), option))
            && let Ok(with_additional) = game.quote(
                way,
                &Declaration::announcing([key.clone()], x.as_ref(), &[]),
            )
            && let Some((_, funded)) =
                self.casting_mana_plan(v, d, Some(&o.handle), base, with_additional.clone(), None)
        {
            cost = with_additional;
            plan = funded;
            selected_cost = way.option_id(&key);
        }
        self.memory.payment.announced_cost = unchanged_cost.then_some(cost);
        self.memory.hybrid_choices = choices;
        self.memory.selected_cast_cost = selected_cost;
        self.memory.planned_x = x;
        self.memory.mana_plan = plan;
        self.memory.payment.action = Some(PaymentAction::Cast(d.oracle_id.clone(), o.zone, face));
        Some(Action::cast(o.handle.clone(), face))
    }
    fn granted_cast(
        &mut self,
        observation: &Observation,
        object: &VisibleObject,
        game: &mtg_core::Game,
    ) -> Option<Action<Viewer>> {
        let view = &observation.view;
        let root = self.def(object.values_oracle_id()).ok()?;
        for candidate in &observation.decision.as_ref()?.candidates {
            let Candidate::Action {
                action: action @ Action::CastGranted { card, face, .. },
            } = candidate
            else {
                continue;
            };
            if *card != object.handle {
                continue;
            }
            let face = CardFace::from(*face);
            let definition = root.face(face)?;
            let attempt = PaymentAction::Cast(definition.oracle_id.clone(), object.zone, face);
            if definition.announces_x()
                || definition.required_mana_x()
                || !definition.characteristics.hybrid_mana.is_empty()
                || !self.definition_ready(view, definition)
                || self.memory.payment.failed[usize::from(view.viewer.0)].contains(&attempt)
            {
                continue;
            }
            let Some(cost) = own_price(game, view.viewer, action) else {
                continue;
            };
            let Some((choices, plan)) = self
                .casting_mana_plan(view, definition, Some(card), None, cost.clone(), None)
                .or_else(|| {
                    // CR 601.2c, 601.2f: a bound, not the locked total.
                    game.cast_cost_reduced_by_targets(view.viewer, card, face)
                        .unwrap_or(false)
                        .then(|| (vec![], std::collections::VecDeque::new()))
                })
            else {
                continue;
            };
            self.memory.payment.announced_cost = Some(cost);
            self.memory.hybrid_choices = choices;
            self.memory.mana_plan = plan;
            self.memory.payment.action = Some(attempt);
            return Some(action.clone());
        }
        None
    }

    /// Whether the pending priority decision offers this exact action.
    fn offered(observation: &Observation, action: &Action<Viewer>) -> bool {
        observation.decision.as_ref().is_some_and(|d| {
            d.candidates
                .iter()
                .any(|c| matches!(c, Candidate::Action { action: offered } if offered == action))
        })
    }

    /// CR 702.37e, 701.40b: turn a face-down permanent this player controls
    /// face up when the visible mana can pay a permission's cost. The
    /// controller sees the card it controls (CR 708.5).
    fn turn_face_up(&mut self, observation: &Observation) -> Option<Action<Viewer>> {
        let v = &observation.view;
        let face_down = v
            .objects
            .iter()
            .filter(|o| o.zone == Zone::Battlefield && o.controller == v.viewer && o.face_down);
        for (o, route) in face_down
            .flat_map(|o| [FaceUpRoute::Morph, FaceUpRoute::ManaCost].map(|route| (o, route)))
        {
            let action = Action::TurnFaceUp {
                object: o.handle.clone(),
                route,
            };
            let failed = PaymentAction::TurnFaceUp(o.handle.clone(), route);
            if !Self::offered(observation, &action)
                || self.memory.payment.failed[usize::from(v.viewer.0)].contains(&failed)
            {
                continue;
            }
            let Ok(d) = self.def(o.values_oracle_id()) else {
                continue;
            };
            let (cost, symbols) = match (route, d.face_down.as_ref()) {
                (FaceUpRoute::Morph, Some(f)) => (f.cost.clone(), &[][..]),
                (FaceUpRoute::Morph, None) => continue,
                (FaceUpRoute::ManaCost, _) => (
                    d.characteristics.mana_cost.clone(),
                    &d.characteristics.hybrid_mana[..],
                ),
            };
            // CR 107.4e–f, 119.4: a hybrid or Phyrexian cost is planned with
            // its announcement, which the hybrid question then answers.
            let (choices, plan) = if symbols.is_empty() {
                let Some(plan) = mana_policy::plan_for(self.catalog, v, &cost, None) else {
                    continue;
                };
                (vec![], plan)
            } else {
                let Some(planned) =
                    mana_policy::hybrid_plan(self.catalog, v, cost.clone(), symbols)
                else {
                    continue;
                };
                planned
            };
            let mut due = cost;
            for choice in &choices {
                choice.add_to(&mut due);
            }
            self.memory.hybrid_choices = choices;
            self.memory.payment.announced_cost = Some(due);
            self.memory.mana_plan = plan;
            self.memory.payment.action = Some(failed);
            return Some(action);
        }
        None
    }

    /// CR 702.37a: cast a morph card from hand face down when its printed
    /// cast was not chosen. Only the rules quote prices it (CR 601.2f: {3}
    /// plus tax and increases such as Sphere of Resistance, less
    /// reductions), so an observation alone plans no face-down cast.
    fn cast_face_down(
        &mut self,
        observation: &Observation,
        game: Option<&mtg_core::Game>,
    ) -> Option<Action<Viewer>> {
        let v = &observation.view;
        for o in v.objects.iter().filter(|o| in_viewers_hand(v, o)) {
            let action = Action::CastFaceDown {
                card: o.handle.clone(),
            };
            let failed = PaymentAction::CastFaceDown(o.handle.clone());
            if !Self::offered(observation, &action)
                || self.memory.payment.failed[usize::from(v.viewer.0)].contains(&failed)
            {
                continue;
            }
            let Some(cost) = game.and_then(|game| own_price(game, v.viewer, &action)) else {
                continue;
            };
            let Some(plan) = mana_policy::plan_for(self.catalog, v, &cost, None) else {
                continue;
            };
            self.memory.payment.announced_cost = Some(cost);
            self.memory.mana_plan = plan;
            self.memory.payment.action = Some(failed);
            return Some(action);
        }
        None
    }

    fn reactive_spells_with_game(
        &mut self,
        v: &PermittedView,
        game: Option<&mtg_core::Game>,
    ) -> Result<Option<Action<Viewer>>, String> {
        for o in v.objects.iter().filter(|o| in_viewers_hand(v, o)) {
            let d = self.def(o.values_oracle_id())?;
            let Some(p) = &d.spell else { continue };
            if p.timing == SpellTiming::Instant
                && self.reactive_ready(v, d, p)
                && let Some(r) = self.cast(v, o, d, game)
            {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }
    /// Whether a land played from the viewer's hand now would enter tapped
    /// under this policy (CR 614.12): printed tapped entry; an entry life
    /// payment, which this policy always declines (no stack, so
    /// `optional_effect` is false), so a shockland counts as tapped; or an
    /// entry reveal with no other matching hand card. Conditional entry
    /// counts as untapped for this estimate.
    fn land_enters_tapped(&self, v: &PermittedView, land: &VisibleObject) -> bool {
        use mtg_core::query::{in_view, matches_pred};
        let Ok(d) = self.def(land.values_oracle_id()) else {
            return true;
        };
        d.static_abilities.iter().any(|a| match &a.effect {
            kir::StaticEffect::EntersTapped {
                affects: kir::Scope::Source,
                condition: None,
            }
            | kir::StaticEffect::PayLifeOrEnterTapped { .. } => true,
            kir::StaticEffect::RevealOrEnterTapped { filter } => !v.objects.iter().any(|o| {
                o.handle != land.handle
                    && in_viewers_hand(v, o)
                    && matches_pred(&in_view(v, o), v.viewer, filter).is_yes()
            }),
            _ => false,
        })
    }
    pub(super) fn optional_effect(&self, v: &PermittedView, block: Option<u32>) -> bool {
        fn group_draw_amount(node: &kir::Node) -> Option<u32> {
            match node {
                kir::Node::Seq(nodes) => nodes.iter().find_map(group_draw_amount),
                kir::Node::Optional { chooser, node, .. }
                    if matches!(chooser, kir::PlayerExpr::EachPlayer)
                        || chooser.is_opponents_of_you() =>
                {
                    match node.verb()? {
                        kir::Verb::Draw { player, amount } if player == chooser => {
                            amount.as_fixed()?.to_u32()
                        }
                        _ => None,
                    }
                }
                _ => None,
            }
        }

        let Some(s) = v.stack.last() else {
            return false;
        };
        let Some((d, p)) = self.top_program(v) else {
            return false;
        };

        // CR 702.21a: an opponent's ward would counter our spell or ability.
        // Pay its generic mana when this view can fund it, and its life only
        // while at least twice that much life remains.
        if s.controller != v.viewer
            && p.instructions.iter().any(|instruction| {
                let I::Kernel { node, source_block } = instruction;
                let kir::Node::UnlessPays { payment, node, .. } = node else {
                    return false;
                };
                if block.is_some_and(|expected| expected != *source_block)
                    || **node
                        != kir::Node::Do(kir::Verb::Counter {
                            what: kir::Ref::EventStackObject,
                        })
                {
                    return false;
                }
                match payment {
                    kir::ResolutionCost::Mana { cost } => cost.fixed_cost().is_some_and(|mana| {
                        mana_policy::plan_for(self.catalog, v, &mana, None).is_some()
                    }),
                    kir::ResolutionCost::PayLife {
                        amount: kir::Amount::Fixed { value },
                    } => v.players.iter().any(|r| {
                        let mut doubled = value.clone();
                        doubled.add(value);
                        r.player == v.viewer && r.life >= doubled
                    }),
                    _ => false,
                }
            })
        {
            return true;
        }

        // CR 121.2c, 104.3c: each chooser may take the draw when their own
        // library can supply it, regardless of who controls the source.
        if let Some(amount) = p.instructions.iter().find_map(|instruction| {
            let I::Kernel { node, source_block } = instruction;
            block
                .is_none_or(|expected| expected == *source_block)
                .then(|| group_draw_amount(node))
                .flatten()
        }) {
            return amount as usize <= self.library_count(v);
        }

        // The mana window already plans and spends the exact colored cost.
        // Open it only when it funds our conditional benefit or avoids an
        // opponent's effect.
        if p.instructions.iter().any(|instruction| {
            let I::Kernel { node, source_block } = instruction;
            if block.is_some_and(|expected| expected != *source_block) {
                return false;
            }
            let cost = match node {
                kir::Node::IfPays {
                    payment: kir::ResolutionCost::Mana { cost },
                    ..
                } if s.controller == v.viewer => cost,
                kir::Node::UnlessPays {
                    payment: kir::ResolutionCost::Mana { cost },
                    ..
                } if s.controller != v.viewer => cost,
                _ => return false,
            };
            !cost.colored.is_empty()
                && cost.fixed_cost().is_some_and(|mana| {
                    mana_policy::plan_for(self.catalog, v, &mana, None).is_some()
                })
        }) {
            return true;
        }

        if s.controller == v.viewer
            && p.instructions.iter().any(|instruction| {
                let I::Kernel { node, source_block } = instruction;
                let node = match node {
                    kir::Node::ForEach { body, .. } => body.as_ref(),
                    node => node,
                };
                block == Some(*source_block)
                    && matches!(node, kir::Node::Optional { node, .. } if matches!(
                        node.as_ref(),
                        kir::Node::Do(kir::Verb::CreateTokens { .. })
                    ) || matches!(
                        node.as_ref(),
                        kir::Node::Do(kir::Verb::PutCounters { parts }) if parts.iter().any(|part| matches!(
                            part.on,
                            kir::SetExpr::Matching { zone: kir::ZoneExpr::Battlefield, .. }
                        ))
                    ))
            })
        {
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
            .filter_map(|(slot, t)| Some((slot, t.current.as_ref()?)))
            .any(|(slot, h)| {
                v.objects.iter().any(|o| {
                    &o.handle == h
                        && (o.controller == v.viewer) == self.target_beneficial(d, p, slot as u32)
                })
            })
    }
    fn activation(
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
            FunctioningZone::Battlefield => super::in_play(o),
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
            || used.iter().filter(|used| **used == action).count() >= MAX_USES
            || self
                .memory
                .offered_activations
                .as_ref()
                .is_some_and(|actions| !actions.contains(&offered))
            || self.memory.payment.failed[usize::from(v.viewer.0)].contains(&action)
            // An X ability's readiness is judged at the X it announces.
            || (a.x_mana == 0 && !self.program_ready(v, d, &a.program))
        {
            return None;
        }
        use mtg_contracts::ChosenCostAction::{Discard, Sacrifice};
        let terms = &a.cost;
        let tap = terms.taps_source();
        let sac = terms.has_source_object_cost(Sacrifice);
        if terms.tap_life_sacrifice()
            || terms
                .removed_counters()
                .is_some_and(|cost| !o.can_remove_counters(cost))
            || terms.life().is_some_and(|amount| {
                // CR 119.4: keep a margin above the payment; a commander
                // color count is at most 5.
                v.players
                    .iter()
                    .find(|r| r.player == v.viewer)
                    .is_none_or(|r| match amount {
                        kir::Amount::Fixed { value } => r.life <= *value,
                        kir::Amount::Fraction { round_up, .. } => {
                            r.life <= r.life.divided(2, *round_up)
                        }
                        // CR 105.1: at most five colors.
                        kir::Amount::CommanderIdentityColors { .. } => {
                            r.life <= mtg_contracts::Quantity::from(5)
                        }
                        // Not an admitted activation life cost.
                        _ => true,
                    })
            })
            || (terms.has_source_object_cost(Discard)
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
        if let Some(cost) = terms.chosen()
            && (cost.action != Sacrifice
                || cost.fixed_count() != Some(1)
                || !self
                    .sacrifice_objects(v, &cost.filter)
                    .iter()
                    .filter(|t| !cost.another || t.handle != o.handle)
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
            mana_policy::first_funded_announcement(v, &a.hybrid_mana, |choices, allow_sacrifice| {
                mana_policy::plan_quotes(
                    self.catalog,
                    v,
                    exclude,
                    &[],
                    &[mana_policy::FundingQuote {
                        reserved_energy: terms.energy(),
                        cost: &a.announced_cost(choices, x),
                        reserved: &[],
                    }],
                    allow_sacrifice,
                )
            })
        };
        let (hybrid, x, plan) = if a.x_mana > 0 {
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
        let cost = a.announced_cost(&hybrid, x.as_ref());
        // Nothing runs out when an ability costs nothing: once a turn is enough.
        // A symbol paid with life (CR 107.4f) leaves no mana but isn't free.
        if hybrid.is_empty()
            && cost.colored.is_empty()
            && cost.generic == Quantity::zero()
            && (terms.0.iter()).all(|term| matches!(term, mtg_contracts::CostTerm::Mana { .. }))
        {
            self.memory.payment.failed[usize::from(v.viewer.0)].push(action.clone());
        }
        self.memory.mana_plan = plan;
        self.memory.hybrid_choices = hybrid;
        self.memory.planned_x = x;
        self.memory.payment.reserved_energy = terms.energy().cloned();
        self.memory.payment.exclude = (tap || sac).then(|| o.handle.clone());
        self.memory.payment.announced_cost = Some(cost);
        self.memory.payment.used[usize::from(v.viewer.0)].push(action.clone());
        self.memory.payment.action = Some(action);
        Some(Action::ActivateAbility {
            object: o.handle.clone(),
            ability: ActivatedAbilityIdentity::Printed {
                index: ability as u32,
            },
        })
    }
    pub(super) fn priority_with_game(
        &mut self,
        observation: &Observation,
        game: Option<&mtg_core::Game>,
    ) -> Result<Action<Viewer>, String> {
        let v = &observation.view;
        if self.policy == Policy::DrawOnly {
            return Ok(Action::Pass);
        }
        self.memory.payment.next_priority(v);
        self.memory.offered_activations = observation.decision.as_ref().map(|d| {
            d.candidates
                .iter()
                .filter_map(|c| match c {
                    Candidate::Action {
                        action: action @ Action::ActivateAbility { .. },
                    } => Some(action.clone()),
                    _ => None,
                })
                .collect()
        });
        self.memory.mana_plan.clear();
        self.memory.mana_ability = None;
        self.memory.mana_color = None;
        self.memory.mana_bundle = None;
        self.memory.hybrid_choices.clear();
        self.memory.selected_cast_cost = None;
        self.memory.planned_x = None;
        // Crew only from engine-offered actions. Wait until the attacking
        // turn's beginning of combat to avoid tapping creatures prematurely.
        if v.active == Some(v.viewer)
            && v.turn.step == TurnStep::BeginningCombat
            && v.stack.is_empty()
            && let Some(offered) = &self.memory.offered_activations
            && let Some(action) = offered.iter().find(|action| {
                let Action::ActivateAbility {
                    object,
                    ability: ActivatedAbilityIdentity::Printed { index: ability },
                } = action
                else {
                    return false;
                };
                let mut own = v.objects.iter().filter(|o| o.merged.is_empty());
                let Some(vehicle) = own.find(|o| o.handle == *object) else {
                    return false;
                };
                if (!vehicle.attack_ready && !vehicle.has_keyword_ability(KeywordAbility::Haste))
                    || vehicle.tapped
                    || vehicle.phased_out
                    || vehicle
                        .characteristics
                        .as_ref()
                        .is_none_or(|c| c.has_type(CardKind::Creature))
                {
                    return false;
                }
                let active_face: CardFace = vehicle
                    .faces
                    .as_ref()
                    .and_then(|faces| faces.active_face)
                    .unwrap_or_default()
                    .into();
                self.def(vehicle.values_oracle_id())
                    .ok()
                    .and_then(|d| d.face(active_face))
                    .is_some_and(|d| {
                        d.activated
                            .get(*ability as usize)
                            .and_then(|a| a.cost.chosen())
                            .is_some_and(|cost| cost.minimum_power.is_some())
                    })
            })
        {
            return Ok(action.clone());
        }
        if let Some(r) = self.reactive_spells_with_game(v, game)? {
            return Ok(r);
        }
        // CR 702.8: develop flash permanents in an opponent's end step.
        // Core retains all timing, target and payment authority.
        if v.active != Some(v.viewer) && v.turn.step == TurnStep::End && v.stack.is_empty() {
            for o in v.objects.iter().filter(|o| in_viewers_hand(v, o)) {
                let d = self.def(o.values_oracle_id())?;
                if d.keywords.contains(&KeywordAbility::Flash)
                    && let Some(r) = self.cast(v, o, d, game)
                {
                    return Ok(r);
                }
            }
        }
        if v.active != Some(v.viewer)
            || !v.stack.is_empty()
            || !matches!(
                v.turn.step,
                TurnStep::PrecombatMain | TurnStep::PostcombatMain
            )
        {
            for o in v
                .objects
                .iter()
                .filter(|o| o.zone == Zone::Battlefield && o.controller == v.viewer)
            {
                // Tokens in the current public contract have no catalog abilities.
                let Ok(d) = self.def(o.values_oracle_id()) else {
                    continue;
                };
                for (ability, a) in d.activated.iter().enumerate() {
                    if a.program.timing == SpellTiming::Instant
                        && (self.reactive_ready(v, d, &a.program)
                            || a.cost
                                .has_source_object_cost(mtg_contracts::ChosenCostAction::Sacrifice)
                            || a.cost.chosen().is_some_and(|cost| {
                                cost.action == mtg_contracts::ChosenCostAction::Sacrifice
                            }))
                        && let Some(r) = self.activation(v, o, d, ability)
                    {
                        return Ok(r);
                    }
                }
            }
            return Ok(Action::Pass);
        }
        let land_allowance = v
            .effects
            .iter()
            .fold(Quantity::from(1), |mut allowance, effect| {
                if let (Some(count), mtg_core::VisibleDuration::EndOfTurn { turn }) =
                    (&effect.additional_land_plays, &effect.duration)
                    && effect.origin.controller == v.viewer
                    && *turn == v.turn.number
                {
                    allowance.add(count);
                }
                allowance
            });
        // CR 614.12: play a land that enters untapped under this policy
        // before one that enters tapped, keeping hand order otherwise.
        if Quantity::from(i64::from(v.turn.lands_played)) < land_allowance
            && let Some(o) = v
                .objects
                .iter()
                .filter(|o| {
                    in_viewers_hand(v, o)
                        && self
                            .def(o.values_oracle_id())
                            .is_ok_and(|d| d.characteristics.kind == CardKind::Land)
                })
                .min_by_key(|o| self.land_enters_tapped(v, o))
        {
            return Ok(Action::PlayLand {
                object: o.handle.clone(),
            });
        }
        if let Some(r) = self.turn_face_up(observation) {
            return Ok(r);
        }
        // Develop mana and death/sacrifice engines before repeatedly sinking
        // mana into commander tax. This uses IR features, never deck membership.
        let engine_card = |d: &Definition| {
            !d.mana_abilities.is_empty()
                || d.triggered.iter().any(|t| {
                    // A creature dying, other than the host of an Aura
                    // or Equipment.
                    matches!(t.condition.event(), Some(kir::EventPattern::Dies { object })
                        if !object.is_ref(kir::Ref::AttachedTo))
                })
        };
        for stage in 0..5 {
            for o in &v.objects {
                let command = o.zone == (Zone::Command { owner: v.viewer });
                let graveyard = o.zone == (Zone::Graveyard { owner: v.viewer });
                if !command && !graveyard && !in_viewers_hand(v, o) {
                    continue;
                }
                let d = self.def(o.values_oracle_id())?;
                let transformed_cast = graveyard && d.transformed_cast().is_some();
                let Some(p) = &d.spell else { continue };
                let taxed = command
                    && v.commanders.iter().any(|c| {
                        c.oracle_id == o.oracle_id
                            && c.history
                                .command_casts
                                .get(&v.viewer)
                                .is_some_and(|n| *n > Quantity::zero())
                    });
                let rank = if graveyard {
                    4
                } else if !command && engine_card(d) {
                    0
                } else if command && !taxed {
                    1
                } else if !command && p.resolution == SpellResolution::Permanent {
                    2
                } else if command {
                    3
                } else {
                    4
                };
                if rank != stage {
                    continue;
                }
                if d.layout == FaceLayout::Split || transformed_cast {
                    // CR 702.146a, 709.3a: price the chosen face only if the
                    // engine offers this exact cast; both halves fused first
                    // (CR 702.102a).
                    let fused = d.fused.is_some().then_some(CardFace::Fused);
                    for face in fused.into_iter().chain(d.faces()) {
                        let action = Action::cast(o.handle.clone(), face);
                        if Self::offered(observation, &action)
                            && let Some(half) = d.face(face)
                            && let Some(action) = self.cast_face(v, o, half, face, game)
                        {
                            return Ok(action);
                        }
                    }
                } else if let Some(action) = self.cast(v, o, d, game) {
                    return Ok(action);
                }
                if graveyard
                    && let Some(game) = game
                    && let Some(action) = self.granted_cast(observation, o, game)
                {
                    return Ok(action);
                }
            }
        }
        if let Some(r) = self.cast_face_down(observation, game) {
            return Ok(r);
        }
        for o in v.objects.iter().filter(|o| {
            (o.zone == Zone::Battlefield && o.controller == v.viewer)
                || o.zone == (Zone::Hand { owner: v.viewer })
        }) {
            let Ok(d) = self.def(o.values_oracle_id()) else {
                continue;
            };
            let d = face_up(o, d);
            for ability in 0..d.activated.len() {
                if let Some(r) = self.activation(v, o, d, ability) {
                    return Ok(r);
                }
            }
        }
        Ok(Action::Pass)
    }

    fn library_count(&self, v: &PermittedView) -> usize {
        v.players
            .iter()
            .find(|p| p.player == v.viewer)
            .map_or(0, |p| p.library_count as usize)
    }
}
