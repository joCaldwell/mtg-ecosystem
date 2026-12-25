//! Combat types, membership, and turn-priority helpers.
//!
//! - `damage`: combat damage assignment rules, trample/joint distributions, lethal checks, and allocation.
//! - `declare`: attack and block declaration questions and legality checks.
//! - `forecast`: combat-damage outcome forecasts run on a copy.
//! - `rules`: live combat rules (printed and resolved effects).
//! - `sba`: state-based action sweeps, stabilization waves, creature/player loss checks, and game end.
//! - `steps`: combat decision requests, step dispatch, departure revalidation, and state invariants.

use super::*;
use mtg_contracts::kir::{CombatRule, CombatScope, Declaration};

mod damage;
mod declare;
mod forecast;
mod rules;
mod sba;
mod steps;

pub(crate) use declare::Ruled;
pub use rules::BoundPlayer;
pub(in crate::engine) use rules::RuleSource;
pub(crate) use rules::{Asked, LiveRule, LiveRules, attacked};
pub(super) use sba::find_state_based_actions;
use sba::{loss_reason, present_battlefield};

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attacker {
    pub attacker: ObjectId,
    pub defender: PlayerId,
    pub planeswalker: Option<ObjectId>,
    pub defender_removed: bool,
    pub blocked: bool,
    pub blockers: Vec<ObjectId>,
}
impl Attacker {
    pub(super) fn destination(&self) -> Option<DamageRecipient> {
        use crate::query::Attacked;
        match self.attacked() {
            Attacked::Nothing => None,
            Attacked::Player(player) => Some(DamageRecipient::Player { player }),
            Attacked::Planeswalker(_) => self
                .planeswalker
                .map(|object| DamageRecipient::Permanent { object }),
        }
    }

    /// CR 506.2, 506.4c, 508.4: whom this row attacks, declared or entered.
    pub(crate) fn attacked(&self) -> crate::query::Attacked {
        use crate::query::Attacked;
        match self.planeswalker {
            _ if self.defender_removed => Attacked::Nothing,
            Some(_) => Attacked::Planeswalker(self.defender),
            None => Attacked::Player(self.defender),
        }
    }
}
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "recipient", rename_all = "snake_case", deny_unknown_fields)]
pub enum DamageRecipient {
    Player { player: PlayerId },
    Permanent { object: ObjectId },
}

impl DamageRecipient {
    /// CR 120.3b,d: the result kind is fixed by the final recipient.
    pub(super) fn damage_counter(self) -> mtg_contracts::kir::CounterKind {
        use mtg_contracts::kir::CounterKind;
        match self {
            Self::Player { .. } => CounterKind::Named {
                name: "poison".into(),
            },
            Self::Permanent { .. } => CounterKind::MinusOneMinusOne,
        }
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageOccurrence {
    pub source: ObjectId,
    pub controller: PlayerId,
    pub recipient: DamageRecipient,
    pub amount: Quantity,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageResult {
    pub recipient: DamageRecipient,
    pub previous: Quantity,
    pub current: Quantity,
}
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CreatureLossReason {
    LethalDamage,
    Deathtouch,
    ZeroToughness,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommanderDamageResult {
    pub commander: CardId,
    pub recipient: PlayerId,
    pub amount: Quantity,
    pub previous: Quantity,
    pub current: Quantity,
}

impl RulesTxn {
    #[inline]
    pub(super) fn combat_decision_player(&self) -> Option<PlayerId> {
        combat_decision_player(self)
    }

    #[inline]
    pub(super) fn is_battlefield_planeswalker(&self, object: ObjectId) -> bool {
        is_battlefield_planeswalker(self, object)
    }

    /// CR 506.3, 508.4: the defender an entrant put onto the battlefield
    /// attacking attacks, asked of its controller as it enters when the
    /// effect doesn't specify one; `None` when it enters but never attacks.
    #[inline]
    pub(super) fn settle_entry_attack(
        &self,
        entrant: &Object,
        token: Option<(&tokens::TokenIdentity, mtg_view::TokenOf)>,
        attack: EntryAttack,
    ) -> Result<Option<AttackDefender>, RuleError> {
        settle_entry_attack(self, entrant, token, attack)
    }

    /// CR 509.1h: `object` names an attacking creature no creature was
    /// declared to block, from the declare blockers step until combat ends.
    #[inline]
    pub(super) fn unblocked_attacker(&self, object: impl Fn(ObjectId) -> bool) -> bool {
        unblocked_attacker(self, object)
    }

    /// CR 508.4, 508.8: the entrant is an attacking creature this combat.
    #[inline]
    pub(super) fn enter_attacking(&mut self, attacker: ObjectId, defender: AttackDefender) {
        enter_attacking(self, attacker, defender)
    }

    // CR 120.1a: damage can be dealt only to a battle, creature or planeswalker.
    #[inline]
    pub(super) fn is_permanent_damage_recipient(&self, object: ObjectId) -> Result<bool, String> {
        is_permanent_damage_recipient(self, object)
    }

    /// CR 120.1: the card types a permanent that can be dealt damage has.
    /// The one type test for both the live recipient and kept facts.
    #[inline]
    pub(super) fn damageable_permanent_type(characteristics: &Characteristics) -> bool {
        damageable_permanent_type(characteristics)
    }

    #[inline]
    fn hand(&self, player: PlayerId) -> Vec<ObjectId> {
        hand(self, player)
    }

    // CR 506.4: leaving or changing controller ends every combat role.
    #[inline]
    pub(super) fn remove_from_combat(&mut self, object: ObjectId) {
        remove_from_combat(self, object)
    }

    /// CR 510.4: each damage step has its own assignment choices.
    #[inline]
    pub(super) fn clear_damage_choices(&mut self) {
        clear_damage_choices(self)
    }

    #[inline]
    pub(super) fn clear_combat(&mut self) {
        clear_combat(self)
    }

    #[inline]
    pub(super) fn grant_turn_priority(&mut self) -> Result<(), String> {
        grant_turn_priority(self)
    }

    #[inline]
    pub(super) fn schedule_stabilization(&mut self, resume: Frame, cleanup: bool) {
        schedule_stabilization(self, resume, cleanup)
    }
}

fn combat_decision_player(txn: &RulesTxn) -> Option<PlayerId> {
    match &txn.state.rules.frame {
        Frame::Attackers => txn.state.rules.active,
        Frame::Blockers { remaining } => remaining.first().copied(),
        Frame::DamageChoice { source } => txn.current(*source).ok().map(|o| o.controller),
        Frame::Discard { player, .. } => Some(*player),
        _ => None,
    }
}
fn is_battlefield_planeswalker(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.current(object)
        .is_ok_and(Object::present_on_battlefield)
        && txn
            .characteristics(object)
            .is_ok_and(|c| c.has_type(CardKind::Planeswalker))
}
fn settle_entry_attack(
    txn: &RulesTxn,
    entrant: &Object,
    token: Option<(&tokens::TokenIdentity, mtg_view::TokenOf)>,
    attack: EntryAttack,
) -> Result<Option<AttackDefender>, RuleError> {
    let controller = entrant.controller;
    // CR 506.2, 506.3b: only the attacking player's creatures attack, and
    // only during the combat phase.
    if txn.state.rules.turn.step.phase() != Phase::Combat
        || txn.state.rules.active != Some(controller)
        || !txn.is_live(controller)
    {
        return Ok(None);
    }
    // CR 506.3a: a noncreature entrant never attacks. CR 506.3f: no battle
    // reaches the battlefield (`damageable_permanent_type`).
    if !txn
        .prospective_entry(entrant, token.map(|(identity, _)| identity))?
        .characteristics
        .has_type(CardKind::Creature)
    {
        return Ok(None);
    }
    // CR 508.4, 802.2: each opponent is a defending player; CR 508.4c: no
    // declaration restriction applies.
    let opponent = |player: PlayerId| {
        player != controller
            && txn.is_live(player)
            && !matches!(attack, EntryAttack::Chosen { player: Some(seat) } if seat != player)
    };
    let mut defenders: Vec<_> = txn
        .live_players()
        .into_iter()
        .filter(|player| opponent(*player))
        .map(|player| AttackDefender {
            player,
            planeswalker: None,
        })
        .collect();
    defenders.extend(
        txn.state
            .rules
            .objects
            .values()
            .filter(|o| opponent(o.controller) && txn.is_battlefield_planeswalker(o.id))
            .map(|o| AttackDefender {
                player: o.controller,
                planeswalker: Some(o.id),
            }),
    );
    Ok(match attack {
        // CR 508.4a, 506.3c: a specified defender that left the game or
        // battlefield, or stopped being a defending player's planeswalker.
        EntryAttack::Defender { defender } => defenders.contains(&defender).then_some(defender),
        // One defender to choose from is no choice.
        EntryAttack::Chosen { .. } if defenders.len() < 2 => defenders.pop(),
        EntryAttack::Chosen { .. } => {
            let question = kir::EntryQuestion::Attack {
                entrant: entrant.id,
                token: token
                    .map(|(identity, place)| {
                        Ok::<_, String>(kir::AttackingToken {
                            name: identity.shown_name()?,
                            place,
                        })
                    })
                    .transpose()?,
                defenders,
            };
            let kir::EntryAnswer::Attack { defender } =
                txn.token_entry_answer(entrant.id, controller, question)?
            else {
                return Err("expected an attack destination".into());
            };
            Some(defender)
        }
    })
}
fn unblocked_attacker(txn: &RulesTxn, object: impl Fn(ObjectId) -> bool) -> bool {
    matches!(
        txn.state.rules.turn.step,
        TurnStep::DeclareBlockers
            | TurnStep::FirstStrikeDamage
            | TurnStep::CombatDamage
            | TurnStep::EndCombat
    ) && txn
        .state
        .rules
        .combat
        .iter()
        .any(|attack| !attack.blocked && object(attack.attacker))
}
/// CR 508.4: an entrant is attacking but never "attacked", so no
/// declaration is recorded. CR 508.4d, 506.3d: one entering after blockers
/// are declared stays unblocked.
fn enter_attacking(txn: &mut RulesTxn, attacker: ObjectId, defender: AttackDefender) {
    let rules = txn.rules_mut();
    rules.combat.push(Attacker {
        attacker,
        defender: defender.player,
        planeswalker: defender.planeswalker,
        defender_removed: false,
        blocked: false,
        blockers: vec![],
    });
    rules.combat_entrants = true;
}
/// CR 120.1a, 120.3h: a battle can also be dealt damage. It is not checked
/// here because battle cards are rejected at admission (`Atom::permanent_card`
/// in contracts kir/pred.rs; contracts kir/nodes.rs maps the battle type to
/// `None`), so no battle reaches the battlefield.
fn damageable_permanent_type(characteristics: &Characteristics) -> bool {
    characteristics.has_type(CardKind::Creature) || characteristics.has_type(CardKind::Planeswalker)
}
fn is_permanent_damage_recipient(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    if !txn.is_battlefield_object(object) {
        return Ok(false);
    }
    let types = txn.structural_characteristics(object)?;
    Ok(damageable_permanent_type(&types))
}
fn hand(txn: &RulesTxn, player: PlayerId) -> Vec<ObjectId> {
    txn.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == (Zone::Hand { owner: player }))
        .map(|o| o.id)
        .collect()
}
/// CR 506.4: attacking, blocking, or a planeswalker being attacked.
pub(super) fn in_combat(txn: &RulesTxn, object: ObjectId) -> bool {
    let rules = &txn.state.rules;
    rules.blocking_creatures.contains(&object)
        || rules
            .combat
            .iter()
            .any(|a| a.attacker == object || a.planeswalker == Some(object) && !a.defender_removed)
}
fn remove_from_combat(txn: &mut RulesTxn, object: ObjectId) {
    remove_creature_from_combat(txn, object);
    for attack in &mut txn.rules_mut().combat {
        attack.defender_removed |= attack.planeswalker == Some(object);
    }
}

/// CR 506.4d: losing creature status alone leaves a planeswalker under attack.
pub(super) fn remove_creature_from_combat(txn: &mut RulesTxn, object: ObjectId) {
    // CR 509.1g/506.4: removing an attacker does not remove its blockers.
    // The links below determine damage recipients (510.1d), not status.
    txn.rules_mut().blocking_creatures.remove(&object);
    txn.rules_mut().combat.retain(|a| a.attacker != object);
    for a in &mut txn.rules_mut().combat {
        a.blockers.retain(|b| *b != object);
    }
    txn.rules_mut()
        .assign_as_unblocked
        .retain(|&(id, _)| id != object);
    txn.rules_mut().damage_choices.remove(&object);
    txn.rules_mut().defender_damage_choices.remove(&object);
}
fn clear_damage_choices(txn: &mut RulesTxn) {
    let rules = txn.rules_mut();
    rules.assign_as_unblocked.clear();
    rules.damage_choices.clear();
    rules.defender_damage_choices.clear();
}
fn clear_combat(txn: &mut RulesTxn) {
    txn.rules_mut().combat.clear();
    txn.rules_mut().blocking_creatures.clear();
    txn.rules_mut().first_strike_participants.clear();
    txn.clear_damage_choices();
    txn.rules_mut().combat_defenders.clear();
}
fn grant_turn_priority(txn: &mut RulesTxn) -> Result<(), String> {
    if matches!(txn.state.rules.frame, Frame::Finished { .. } | Frame::Draw) {
        return Ok(());
    }
    txn.rules_mut().priority = txn
        .state
        .rules
        .active
        .or_else(|| txn.next_live(txn.state.rules.turn_owner))
        .ok_or("no priority recipient")?;
    txn.rules_mut().frame = Frame::Priority;
    Ok(txn.stabilize()?)
}
fn schedule_stabilization(txn: &mut RulesTxn, resume: Frame, cleanup: bool) {
    txn.rules_mut().frame = Frame::Stabilize {
        resume: txn.save_frame(resume),
        cleanup,
        changed: false,
    };
}
