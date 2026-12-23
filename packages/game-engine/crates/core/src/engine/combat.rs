use super::*;
use mtg_contracts::kir::PlayerAction;
use mtg_contracts::kir::{CombatRule, CombatScope, DamageAssignment, Declaration};

mod declare;
mod forecast;
mod rules;
pub(crate) use declare::Ruled;
pub use rules::BoundPlayer;
pub(crate) use rules::{Asked, LiveRule, LiveRules, RuleSource, attacked};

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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageOccurrence {
    pub source: ObjectId,
    pub controller: PlayerId,
    pub recipient: DamageRecipient,
    pub amount: Quantity,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageResult {
    pub recipient: DamageRecipient,
    pub previous: Quantity,
    pub current: Quantity,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CreatureLossReason {
    LethalDamage,
    Deathtouch,
    ZeroToughness,
}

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
        token: Option<&tokens::TokenIdentity>,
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

    // CR 101.1, 510.1a: the static rule changes the assignment amount.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    fn combat_damage_amount(&self, source: ObjectId) -> Result<Quantity, String> {
        combat_damage_amount(self, source)
    }

    #[inline]
    pub(super) fn assigns_with_toughness(&self, source: ObjectId) -> Result<bool, String> {
        assigns_with_toughness(self, source)
    }

    #[inline]
    fn recipients(&self, source: ObjectId) -> Vec<ObjectId> {
        recipients(self, source)
    }

    #[inline]
    fn needs_damage_split(&self, source: ObjectId, recipients: usize) -> bool {
        needs_damage_split(self, source, recipients)
    }

    // CR 510.1e, 702.19b: variable damage from separate attackers may
    // jointly satisfy a trample gate when they share a blocker.
    #[inline]
    fn joint_damage_groups(
        &self,
        source: ObjectId,
        candidates: &mut Vec<Candidate<Rules>>,
    ) -> Result<Option<Shape<Rules>>, String> {
        joint_damage_groups(self, source, candidates)
    }

    #[inline]
    pub(super) fn combat_request(&self) -> Result<Option<Decision<Rules>>, String> {
        combat_request(self)
    }

    #[inline]
    fn validate_split(
        &self,
        source: ObjectId,
        assignments: &[(ObjectId, Quantity)],
        defender: Option<(DamageRecipient, &Quantity)>,
    ) -> Result<(), String> {
        validate_split(self, source, assignments, defender)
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

    #[inline]
    pub(crate) fn combat_step(&mut self, frame: Frame) -> Result<(), String> {
        combat_step(self, frame)
    }

    /// CR510.4/702.7b/702.4b: actual first/double strike determines the extra step.
    #[inline]
    pub(super) fn first_strikers(&self) -> Result<BTreeSet<ObjectId>, String> {
        first_strikers(self)
    }

    #[inline]
    fn assigns_in_damage_step(&self, object: ObjectId) -> Result<bool, String> {
        assigns_in_damage_step(self, object)
    }

    #[inline]
    fn combat_defender(&self, attack: &Attacker) -> Option<DamageRecipient> {
        combat_defender(self, attack)
    }

    #[inline]
    fn trample_defender(&self, source: ObjectId) -> Option<DamageRecipient> {
        trample_defender(self, source)
    }

    #[inline]
    pub(crate) fn lethal_requirement(
        &self,
        source: ObjectId,
        blocker: ObjectId,
    ) -> Result<Quantity, String> {
        lethal_requirement(self, source, blocker)
    }

    #[inline]
    fn blocker_damage_remaining(
        &self,
        source: ObjectId,
        blocker: ObjectId,
        include_choices: bool,
    ) -> Result<Quantity, String> {
        blocker_damage_remaining(self, source, blocker, include_choices)
    }

    #[inline]
    fn store_damage_allocation(
        &mut self,
        source: ObjectId,
        allocations: Vec<(&Candidate<Rules>, Quantity)>,
    ) -> Result<(), String> {
        store_damage_allocation(self, source, allocations)
    }

    #[inline]
    fn assign_damage(&mut self) -> Result<(), String> {
        assign_damage(self)
    }

    #[inline]
    fn stabilization_wave(
        &mut self,
        resume: Frame,
        cleanup: bool,
        changed: bool,
    ) -> Result<(), String> {
        stabilization_wave(self, resume, cleanup, changed)
    }

    #[inline]
    pub(crate) fn stabilization_wave_with_legends(
        &mut self,
        resume: Frame,
        cleanup: bool,
        changed: bool,
        kept: Option<Vec<ObjectId>>,
    ) -> Result<(), String> {
        stabilization_wave_with_legends(self, resume, cleanup, changed, kept)
    }

    #[inline]
    pub(super) fn creature_sba_reason(
        &self,
        object: ObjectId,
    ) -> Result<Option<CreatureLossReason>, String> {
        creature_sba_reason(self, object)
    }

    #[inline]
    fn creature_sba_reason_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Option<CreatureLossReason>, String> {
        creature_sba_reason_with_sources(self, object, sources)
    }

    #[inline]
    pub(super) fn consume_checked_deathtouch(
        &mut self,
        checked: &[ObjectId],
    ) -> Result<(), String> {
        consume_checked_deathtouch(self, checked)
    }

    #[inline]
    pub(super) fn finish_if_ended(&mut self) -> Result<bool, String> {
        finish_if_ended(self)
    }

    #[inline]
    pub(super) fn finish_game(&mut self, winner: PlayerId) -> Result<(), String> {
        finish_game(self, winner)
    }

    #[inline]
    pub(super) fn revalidate_combat_departure(&mut self) -> Result<(), String> {
        revalidate_combat_departure(self)
    }

    #[inline]
    pub(super) fn validate_combat_state(&self) -> Result<(), String> {
        validate_combat_state(self)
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
    token: Option<&tokens::TokenIdentity>,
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
        .prospective_entry(entrant, token)?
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
        EntryAttack::Chosen { .. } if defenders.is_empty() => None,
        EntryAttack::Chosen { .. } => {
            let question = kir::EntryQuestion::Attack {
                entrant: entrant.id,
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
fn combat_damage_amount(txn: &RulesTxn, source: ObjectId) -> Result<Quantity, String> {
    if assigns(txn, source, DamageAssignment::Nothing)? {
        return Ok(Quantity::zero());
    }
    let facts = txn.characteristics(source)?;
    let assigned = if txn.assigns_with_toughness(source)? {
        facts.toughness
    } else {
        facts.power
    };
    Ok(assigned
        .ok_or("missing combat damage characteristic")?
        .max(Quantity::zero()))
}
fn assigns_with_toughness(txn: &RulesTxn, source: ObjectId) -> Result<bool, String> {
    assigns(txn, source, DamageAssignment::WithToughness)
}
fn assigns(txn: &RulesTxn, source: ObjectId, wanted: DamageAssignment) -> Result<bool, String> {
    let live = txn.combat_rules(None, Asked::Damage)?;
    let on = txn.combat_rules_on(&live, source, None)?;
    Ok(on
        .iter()
        .flat_map(|live| &live.rules)
        .any(|rule| matches!(rule, CombatRule::Assign { damage } if *damage == wanted)))
}
/// CR 609.4, 510.1a–c: only a blocked attacker assigning damage has this choice,
/// and only while the answer can change what it is dealt to.
fn offers_unblocked(txn: &RulesTxn, attack: &Attacker) -> Result<bool, String> {
    let source = attack.attacker;
    Ok(attack.blocked
        && unblocked_choice(txn, source).is_none()
        && txn.assigns_in_damage_step(source)?
        && assigns(txn, source, DamageAssignment::AsThoughUnblocked)?
        && !assigns_only_to_defender(txn, attack)
        && txn.combat_damage_amount(source)? > Quantity::zero())
}
/// CR 510.1c, 702.19d-e: whether a blocked attacker's damage all goes where it
/// would unblocked: with no blocker left, or blocked by what it attacks alone.
fn assigns_only_to_defender(txn: &RulesTxn, attack: &Attacker) -> bool {
    let defender = txn.combat_defender(attack);
    match (
        attack.blockers.as_slice(),
        txn.trample_defender(attack.attacker),
    ) {
        ([], assigned) => assigned == defender,
        (&[object], None) => defender == Some(DamageRecipient::Permanent { object }),
        _ => false,
    }
}
/// A damage choice may instead be a distribution, including one for a blocker.
fn is_unblocked_offer(txn: &RulesTxn, source: ObjectId) -> Result<bool, String> {
    match txn.state.rules.combat.iter().find(|a| a.attacker == source) {
        Some(attack) => offers_unblocked(txn, attack),
        None => Ok(false),
    }
}
/// The attacker's answer, if already given in this damage step.
fn unblocked_choice(txn: &RulesTxn, source: ObjectId) -> Option<bool> {
    let choices = &txn.state.rules.assign_as_unblocked;
    choices
        .binary_search_by_key(&source, |&(id, _)| id)
        .ok()
        .map(|i| choices[i].1)
}
fn recipients(txn: &RulesTxn, source: ObjectId) -> Vec<ObjectId> {
    let combat = &txn.state.rules.combat;
    if let Some(attack) = combat.iter().find(|a| a.attacker == source) {
        return attack.blockers.clone();
    }
    combat
        .iter()
        .filter(|a| a.blockers.contains(&source))
        .map(|a| a.attacker)
        .collect()
}
fn needs_damage_split(txn: &RulesTxn, source: ObjectId, recipients: usize) -> bool {
    unblocked_choice(txn, source) != Some(true)
        && (recipients > 1 || (recipients == 1 && txn.trample_defender(source).is_some()))
}
fn joint_damage_groups(
    txn: &RulesTxn,
    source: ObjectId,
    candidates: &mut Vec<Candidate<Rules>>,
) -> Result<Option<Shape<Rules>>, String> {
    let attacks = &txn.state.rules.combat;
    let mut variable = Vec::new();
    for attack in attacks {
        if txn.assigns_in_damage_step(attack.attacker)?
            && txn.needs_damage_split(attack.attacker, attack.blockers.len())
        {
            let total = txn.combat_damage_amount(attack.attacker)?;
            if total > Quantity::zero() {
                variable.push((attack, total));
            }
        }
    }
    if !variable.iter().any(|(a, _)| a.attacker == source)
        || !variable.iter().any(|(a, _)| {
            txn.trample_defender(a.attacker).is_some()
                && variable.iter().any(|(b, _)| {
                    let onto = txn.trample_defender(b.attacker);
                    a.attacker != b.attacker
                        && a.blockers.iter().any(|&object| {
                            b.blockers.contains(&object)
                                || onto == Some(DamageRecipient::Permanent { object })
                        })
                })
        })
    {
        return Ok(None);
    }
    let mut groups = Vec::new();
    let mut blocker_buckets = BTreeMap::<ObjectId, (Vec<u32>, Vec<u32>)>::new();
    let mut trample_buckets = Vec::new();
    let mut bucket = 0u32;
    for (attack, total) in variable {
        let source = candidate_index(
            candidates,
            Candidate::Object {
                object: attack.attacker,
            },
        );
        let mut blockers = attack.blockers.clone();
        blockers.sort_by_key(|b| txn.current(*b).ok().and_then(|o| o.keyword_timestamp));
        let deathtouch = txn.has_keyword(attack.attacker, KeywordAbility::Deathtouch)?;
        let mut recipients = Vec::new();
        for blocker in blockers {
            recipients.push(candidate_index(
                candidates,
                Candidate::Object { object: blocker },
            ));
            let (damage, lethal) = blocker_buckets.entry(blocker).or_default();
            damage.push(bucket);
            if deathtouch {
                lethal.push(bucket);
            }
            bucket += 1;
        }
        if let Some(defender) = txn.trample_defender(attack.attacker) {
            let candidate = match defender {
                DamageRecipient::Player { player } => Candidate::Player { player },
                DamageRecipient::Permanent { object } => Candidate::Object { object },
            };
            recipients.push(candidate_index(candidates, candidate));
            if let DamageRecipient::Permanent { object } = defender {
                let (damage, lethal) = blocker_buckets.entry(object).or_default();
                damage.push(bucket);
                if deathtouch {
                    lethal.push(bucket);
                }
            }
            trample_buckets.push((bucket, attack));
            bucket += 1;
        }
        groups.push(CombatDistribution {
            source,
            total,
            recipients,
        });
    }
    let mut lethal = Vec::new();
    for (player_bucket, attack) in trample_buckets {
        for &blocker in &attack.blockers {
            let remaining = txn.blocker_damage_remaining(attack.attacker, blocker, false)?;
            // Keep already-met gates so the default can still find the defender.
            let (damage_buckets, deathtouch_buckets) = blocker_buckets[&blocker].clone();
            lethal.push(CombatLethal {
                player_bucket,
                damage_buckets,
                deathtouch_buckets,
                remaining,
            });
        }
    }
    Ok(Some(Shape::combat_distribution(groups, lethal)))
}
fn combat_request(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    let Some(player) = txn.combat_decision_player() else {
        return Ok(None);
    };
    let mut candidates = vec![];
    Ok(Some(match txn.state.rules.frame {
        Frame::Attackers => declare::request(txn, player, Declaration::Attack)?,
        Frame::Blockers { .. } => declare::request(txn, player, Declaration::Block)?,
        Frame::DamageChoice { source } => {
            if is_unblocked_offer(txn, source)? {
                return Ok(Some(txn.optional_effect_decision(player, Some(source))));
            }
            if let Some(shape) = txn.joint_damage_groups(source, &mut candidates)? {
                return Ok(Some(
                    txn.decision(
                        player,
                        Reason::CombatDamage {
                            source,
                            power: txn
                                .characteristics(source)?
                                .power
                                .ok_or("missing creature power")?
                                .max(Quantity::zero()),
                        },
                        candidates,
                        shape,
                    ),
                ));
            }
            let total = txn.combat_damage_amount(source)?;
            let recipients = txn.recipients(source);
            let mut gates = vec![];
            candidates.extend(
                recipients
                    .iter()
                    .map(|object| Candidate::Object { object: *object }),
            );
            if let Some(defender) = txn.trample_defender(source) {
                let requires = recipients
                    .into_iter()
                    .enumerate()
                    .map(|(i, o)| Ok((i as u32, txn.lethal_requirement(source, o)?)))
                    .collect::<Result<Vec<_>, String>>()?;
                gates.push(Gate {
                    bucket: candidates.len() as u32,
                    requires,
                });
                candidates.push(match defender {
                    DamageRecipient::Player { player } => Candidate::Player { player },
                    DamageRecipient::Permanent { object } => Candidate::Object { object },
                });
            }
            let buckets = (0..candidates.len() as u32)
                .map(|candidate| Bucket {
                    candidate,
                    min: 0.into(),
                    max: total.clone(),
                })
                .collect();
            txn.decision(
                player,
                Reason::CombatDamage {
                    source,
                    power: txn
                        .characteristics(source)?
                        .power
                        .ok_or("missing creature power")?
                        .max(Quantity::zero()),
                },
                candidates,
                Shape::distribution(total, buckets, gates),
            )
        }
        Frame::Discard { count, .. } => {
            txn.pick_objects(player, Reason::Discard, txn.hand(player), count)
        }
        _ => return Ok(None),
    }))
}
fn validate_split(
    txn: &RulesTxn,
    source: ObjectId,
    assignments: &[(ObjectId, Quantity)],
    defender: Option<(DamageRecipient, &Quantity)>,
) -> Result<(), String> {
    let recipients = txn.recipients(source);
    let mut seen = BTreeSet::new();
    let mut sum = Quantity::zero();
    for (o, n) in assignments {
        if !seen.insert(*o) || !recipients.contains(o) || n.is_negative() {
            return Err("invalid damage recipient or quantity".into());
        }
        sum.add(n);
    }
    if let Some((p, amount)) = defender {
        if txn.trample_defender(source) != Some(p) || amount.is_negative() {
            return Err("invalid trample defender or quantity".into());
        }
        sum.add(amount);
        // CR702.19b/702.2c: ignore prevention/replacement; account for
        // marked damage and other assignments in this same step.
        if *amount > Quantity::zero() {
            for (o, n) in assignments {
                if *n < txn.lethal_requirement(source, *o)? {
                    return Err("trample damage to defender before lethal to every blocker".into());
                }
            }
        }
    }
    // CR510.1c/e: no order; validate the entire source distribution.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    if seen.len() != recipients.len() || sum != txn.combat_damage_amount(source)? {
        return Err("incomplete damage distribution".into());
    }
    Ok(())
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
fn combat_step(txn: &mut RulesTxn, frame: Frame) -> Result<(), String> {
    match frame {
        Frame::Attackers | Frame::Blockers { .. } => {
            let input = txn
                .rules_mut()
                .pending
                .take()
                .ok_or("missing combat declaration")?;
            txn.begin_declaration(input)?;
        }
        Frame::DamageChoice { source } => {
            let input = txn
                .rules_mut()
                .pending
                .take()
                .ok_or("missing damage assignment")?;

            if input.decision.reason == Reason::OptionalEffect {
                let choices = &mut txn.rules_mut().assign_as_unblocked;
                let Err(index) = choices.binary_search_by_key(&source, |&(id, _)| id) else {
                    return Err("duplicate damage assignment choice".into());
                };
                choices.insert(index, (source, input.flag(Flag::Accept)?));
            } else if let (Shape::CombatDistribute { groups, .. }, Answer::Distribute { amounts }) =
                (&input.decision.shape, &input.answer)
            {
                let mut amounts = amounts.iter();
                for group in groups {
                    let Candidate::Object { object: source } =
                        input.decision.candidate(group.source)?
                    else {
                        return Err("invalid damage source".into());
                    };
                    let allocations = group
                        .recipients
                        .iter()
                        .map(|&i| {
                            Ok((
                                input.decision.candidate(i)?,
                                amounts.next().ok_or("missing damage allocation")?.clone(),
                            ))
                        })
                        .collect::<Result<Vec<_>, String>>()?;
                    txn.store_damage_allocation(*source, allocations)?;
                }
            } else {
                txn.store_damage_allocation(source, input.allocations()?)?;
            }
            txn.rules_mut().frame = Frame::Damage;
            txn.assign_damage()?;
        }
        Frame::Damage => txn.assign_damage()?,
        Frame::Discard { player, .. } => {
            let input = txn.rules_mut().pending.take().ok_or("missing discard")?;

            let objects = input.objects()?;
            txn.commit_batch(
                BatchCause::Cleanup,
                EventGroup::Simultaneous {
                    occurrences: objects
                        .into_iter()
                        .map(|object| ProposedEvent::DiscardCard { object, player })
                        .collect(),
                },
            )?;
            txn.rules_mut().frame = Frame::CleanupClear;
        }
        Frame::CleanupClear => {
            txn.commit(ProposedEvent::CleanupEffects, BatchCause::Cleanup)?;
            txn.schedule_stabilization(Frame::Transition, true);
        }
        Frame::Stabilize {
            resume,
            cleanup,
            changed,
        } => txn.stabilization_wave(txn.saved_frame(resume)?.clone(), cleanup, changed)?,
        _ => return Err("invalid combat continuation".into()),
    }
    Ok(())
}
fn first_strikers(txn: &RulesTxn) -> Result<BTreeSet<ObjectId>, String> {
    let mut strikers = BTreeSet::new();
    for object in txn
        .state
        .rules
        .combat
        .iter()
        .map(|a| a.attacker)
        .chain(txn.state.rules.blocking_creatures.iter().copied())
    {
        let keywords = txn.current_keywords(object)?;
        if keywords.contains(&KeywordAbility::FirstStrike)
            || keywords.contains(&KeywordAbility::DoubleStrike)
        {
            strikers.insert(object);
        }
    }
    Ok(strikers)
}
fn assigns_in_damage_step(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    Ok(
        if txn.state.rules.turn.step == TurnStep::FirstStrikeDamage {
            txn.state.rules.first_strike_participants.contains(&object)
        } else {
            !txn.state.rules.first_strike_participants.contains(&object)
                || txn.has_keyword(object, KeywordAbility::DoubleStrike)?
        },
    )
}
fn combat_defender(txn: &RulesTxn, attack: &Attacker) -> Option<DamageRecipient> {
    if attack.defender_removed {
        return None;
    }
    if let Some(object) = attack.planeswalker {
        (txn.is_battlefield_planeswalker(object)
            && txn
                .current(object)
                .is_ok_and(|target| target.controller == attack.defender))
        .then_some(DamageRecipient::Permanent { object })
    } else {
        txn.is_live(attack.defender)
            .then_some(DamageRecipient::Player {
                player: attack.defender,
            })
    }
}
/// CR 510.1c, 702.19b: damage on an attacked planeswalker that also blocks is
/// a blocker's, so trample adds no recipient there.
fn trample_defender(txn: &RulesTxn, source: ObjectId) -> Option<DamageRecipient> {
    txn.state
        .rules
        .combat
        .iter()
        .find(|a| a.attacker == source)
        .filter(|a| !a.planeswalker.is_some_and(|pw| a.blockers.contains(&pw)))
        .filter(|_| txn.has_keyword(source, KeywordAbility::Trample) == Ok(true))
        .and_then(|a| txn.combat_defender(a))
}
/// CR 510.1b, 702.19d: all its damage goes to what it attacks: it is unblocked,
/// assigns as though it were, or tramples with no blocker left.
fn damages_defender_only(txn: &RulesTxn, attack: &Attacker) -> bool {
    !attack.blocked
        || unblocked_choice(txn, attack.attacker) == Some(true)
        || (attack.blockers.is_empty() && txn.trample_defender(attack.attacker).is_some())
}
/// CR 702.19b: its one blocker takes all its damage, whatever else is assigned.
fn only_blocker_takes_all(
    txn: &RulesTxn,
    attack: &Attacker,
    amount: &Quantity,
) -> Result<bool, String> {
    let &[blocker] = attack.blockers.as_slice() else {
        return Ok(false);
    };
    Ok(*amount <= txn.lethal_requirement(attack.attacker, blocker)?
        && txn
            .joint_damage_groups(attack.attacker, &mut vec![])?
            .is_none())
}
fn lethal_requirement(
    txn: &RulesTxn,
    source: ObjectId,
    blocker: ObjectId,
) -> Result<Quantity, String> {
    let remaining = txn.blocker_damage_remaining(source, blocker, true)?;
    Ok(if txn.has_keyword(source, KeywordAbility::Deathtouch)? {
        remaining.min(Quantity::from(1))
    } else {
        remaining
    })
}
fn blocker_damage_remaining(
    txn: &RulesTxn,
    source: ObjectId,
    blocker: ObjectId,
    include_choices: bool,
) -> Result<Quantity, String> {
    let mut remaining = txn
        .characteristics(blocker)?
        .toughness
        .ok_or("missing blocker toughness")?;
    remaining.subtract(&txn.current(blocker)?.marked_damage);
    // CR 702.19b: account for other assignments in this damage step.
    // Joint offers leave variable assignments for their combined gates.
    // An attacker may also attack the blocker, a planeswalker.
    let recipient = DamageRecipient::Permanent { object: blocker };
    let combat = &txn.state.rules.combat;
    for a in combat.iter().filter(|a| a.attacker != source) {
        let blocked = a.blockers.contains(&blocker);
        let attacks = txn.combat_defender(a) == Some(recipient);
        if !(blocked || attacks) || !txn.assigns_in_damage_step(a.attacker)? {
            continue;
        }
        let amount = if damages_defender_only(txn, a) {
            if attacks {
                txn.combat_damage_amount(a.attacker)?
            } else {
                Quantity::zero()
            }
        } else if !blocked {
            let choices = &txn.state.rules.defender_damage_choices;
            choices
                .get(&a.attacker)
                .filter(|(to, _)| include_choices && *to == recipient)
                .map(|(_, n)| n.clone())
                .unwrap_or_default()
        } else if include_choices
            && let Some(choice) = txn.state.rules.damage_choices.get(&a.attacker)
        {
            choice
                .iter()
                .find(|(o, _)| *o == blocker)
                .map(|(_, n)| n.clone())
                .unwrap_or_default()
        } else if a.blockers.len() == 1 && txn.trample_defender(a.attacker).is_none() {
            txn.combat_damage_amount(a.attacker)?
        } else {
            Quantity::zero()
        };
        if amount > Quantity::zero() && txn.has_keyword(a.attacker, KeywordAbility::Deathtouch)? {
            return Ok(Quantity::zero());
        }
        remaining.subtract(&amount);
    }
    Ok(remaining.max(Quantity::zero()))
}
fn store_damage_allocation(
    txn: &mut RulesTxn,
    source: ObjectId,
    allocations: Vec<(&Candidate<Rules>, Quantity)>,
) -> Result<(), String> {
    let mut assignments = vec![];
    txn.rules_mut().defender_damage_choices.remove(&source);
    for (candidate, amount) in allocations {
        match candidate {
            Candidate::Player { player } => {
                txn.rules_mut().defender_damage_choices.insert(
                    source,
                    (DamageRecipient::Player { player: *player }, amount),
                );
            }
            Candidate::Object { object }
                if txn.trample_defender(source)
                    == Some(DamageRecipient::Permanent { object: *object }) =>
            {
                txn.rules_mut().defender_damage_choices.insert(
                    source,
                    (DamageRecipient::Permanent { object: *object }, amount),
                );
            }
            Candidate::Object { object } => assignments.push((*object, amount)),
            _ => return Err("invalid damage recipient".into()),
        }
    }
    txn.rules_mut().damage_choices.insert(source, assignments);
    Ok(())
}
fn assign_damage(txn: &mut RulesTxn) -> Result<(), String> {
    // CR 510.1e, 702.19b: settle these choices in attack order before
    // calculating lethal for any split that shares a blocker.
    for attack in &txn.state.rules.combat {
        if offers_unblocked(txn, attack)? {
            txn.rules_mut().frame = Frame::DamageChoice {
                source: attack.attacker,
            };
            return Ok(());
        }
    }
    let mut damage = vec![];
    let mut seen = BTreeSet::new();
    for a in txn.state.rules.combat.clone() {
        let amount = txn.combat_damage_amount(a.attacker)?;
        let controller = txn.current(a.attacker)?.controller;
        if txn.assigns_in_damage_step(a.attacker)? && amount > Quantity::zero() {
            if damages_defender_only(txn, &a) {
                if let Some(recipient) = txn.combat_defender(&a) {
                    damage.push(DamageOccurrence {
                        source: a.attacker,
                        controller,
                        recipient,
                        amount,
                    });
                }
            } else if txn.needs_damage_split(a.attacker, a.blockers.len())
                && !only_blocker_takes_all(txn, &a, &amount)?
            {
                let choice = txn.state.rules.damage_choices.get(&a.attacker).filter(|v| {
                    txn.validate_split(
                        a.attacker,
                        v,
                        txn.state
                            .rules
                            .defender_damage_choices
                            .get(&a.attacker)
                            .map(|(p, n)| (*p, n)),
                    )
                    .is_ok()
                });
                let Some(choice) = choice else {
                    txn.rules_mut().damage_choices.remove(&a.attacker);
                    txn.rules_mut().frame = Frame::DamageChoice { source: a.attacker };
                    return Ok(());
                };
                if let Some((recipient, amount)) =
                    txn.state.rules.defender_damage_choices.get(&a.attacker)
                    && *amount > Quantity::zero()
                {
                    damage.push(DamageOccurrence {
                        source: a.attacker,
                        controller,
                        recipient: *recipient,
                        amount: amount.clone(),
                    });
                }
                for (object, amount) in choice {
                    if *amount > Quantity::zero() {
                        damage.push(DamageOccurrence {
                            source: a.attacker,
                            controller,
                            recipient: DamageRecipient::Permanent { object: *object },
                            amount: amount.clone(),
                        });
                    }
                }
            } else if let Some(object) = a.blockers.first() {
                damage.push(DamageOccurrence {
                    source: a.attacker,
                    controller,
                    recipient: DamageRecipient::Permanent { object: *object },
                    amount,
                });
            }
        }
    }
    // CR 510.1: finish the attacker's assignments before asking any
    // defending player about their blockers' damage.
    let mut blockers: Vec<_> = txn
        .state
        .rules
        .combat
        .iter()
        .flat_map(|a| a.blockers.iter().copied())
        .filter(|blocker| seen.insert(*blocker))
        .collect();
    blockers.sort_by_key(|blocker| {
        txn.current(*blocker).map_or((u8::MAX, None), |object| {
            (txn.apnap_rank(object.controller), object.keyword_timestamp)
        })
    });
    for blocker in blockers {
        if !txn.assigns_in_damage_step(blocker)? {
            continue;
        }
        let amount = txn.combat_damage_amount(blocker)?;
        if amount == Quantity::zero() {
            continue;
        }
        let controller = txn.current(blocker)?.controller;
        let recipients = txn.recipients(blocker);
        let allocation = if let [attacker] = recipients.as_slice() {
            vec![(*attacker, amount)]
        } else if let Some(choice) = txn
            .state
            .rules
            .damage_choices
            .get(&blocker)
            .filter(|choice| txn.validate_split(blocker, choice, None).is_ok())
        {
            choice.clone()
        } else {
            txn.rules_mut().damage_choices.remove(&blocker);
            txn.rules_mut().frame = Frame::DamageChoice { source: blocker };
            return Ok(());
        };
        damage.extend(
            allocation
                .into_iter()
                .filter(|(_, amount)| *amount > Quantity::zero())
                .map(|(object, amount)| DamageOccurrence {
                    source: blocker,
                    controller,
                    recipient: DamageRecipient::Permanent { object },
                    amount,
                }),
        );
    }
    if !damage.is_empty() {
        return txn.prepare_combat_damage(damage);
    }
    txn.clear_damage_choices();
    txn.grant_turn_priority()
}
fn stabilization_wave(
    txn: &mut RulesTxn,
    resume: Frame,
    cleanup: bool,
    changed: bool,
) -> Result<(), String> {
    txn.stabilization_wave_with_legends(resume, cleanup, changed, None)
}
/// What one check of the state-based actions finds (CR 704.3). Finding
/// changes nothing; [`stabilization_wave_with_legends`] settles it.
pub(super) struct StateBasedFindings {
    /// CR 704.5j: each group its controller keeps one of.
    pub(super) legends: Vec<Vec<ObjectId>>,
    /// Every other action, in settlement order, player losses last.
    pub(super) occurrences: Vec<ProposedEvent>,
    /// The deathtouch marks this check consumes.
    checked_deathtouch: Vec<ObjectId>,
    /// CR 704.5b: players who can't lose, whose failed draw this check spends.
    spent_draws: Vec<PlayerId>,
}
/// CR 704.3: everything a check finds now, no legend being chosen yet.
pub(super) fn find_state_based_actions(txn: &RulesTxn) -> Result<StateBasedFindings, String> {
    let battlefield = present_battlefield(txn);
    let legends = txn.legend_groups_on(&battlefield)?;
    state_based_sweep(txn, battlefield, legends, None)
}
fn present_battlefield(txn: &RulesTxn) -> Vec<&Object> {
    let bf_cards = txn.state.rules.battlefield_cards();
    let mut battlefield: Vec<&Object> = Vec::with_capacity(bf_cards.len());
    for card in bf_cards {
        if let Some(o) = txn.state.rules.objects.get(card)
            && o.present_on_battlefield()
        {
            battlefield.push(o);
        }
    }
    battlefield
}
fn stabilization_wave_with_legends(
    txn: &mut RulesTxn,
    resume: Frame,
    cleanup: bool,
    changed: bool,
    kept: Option<Vec<ObjectId>>,
) -> Result<(), String> {
    let battlefield = present_battlefield(txn);
    let groups = txn.legend_groups_on(&battlefield)?;
    if kept.is_none() && !groups.is_empty() {
        let parent = txn.save_frame(resume);
        txn.rules_mut_preserving_layers().frame = Frame::LegendRule {
            resume: txn.save_frame(Frame::Stabilize {
                resume: parent,
                cleanup,
                changed,
            }),
            groups,
            kept: vec![],
        };
        return Ok(());
    }
    let StateBasedFindings {
        occurrences,
        checked_deathtouch,
        spent_draws,
        ..
    } = state_based_sweep(txn, battlefield, groups, kept.as_deref())?;
    for p in spent_draws {
        txn.rules_mut().players[p.0 as usize].failed_draw = false;
    }
    if occurrences.is_empty() {
        txn.consume_checked_deathtouch(&checked_deathtouch)?;
        if !txn.state.rules.commander_returns.is_empty() {
            let parent = txn.save_frame(resume.clone());
            if txn.offer_commander_sba(Frame::Stabilize {
                resume: parent,
                cleanup,
                changed,
            })? {
                return Ok(());
            }
        }
        // CR 603.8: with the state-based actions settled, the game checks its
        // state triggers before any trigger is put on the stack.
        txn.collect_state_triggers()?;
        // CR 725.1c, 725.1f: while an effect ends the turn, triggers wait for
        // the cleanup step and nobody gets priority.
        let ending = txn.state.rules.turn.ending;
        let resume = match resume {
            Frame::Priority if ending => Frame::Transition,
            resume => resume,
        };
        if !ending
            && !txn.state.rules.pending_triggers.is_empty()
            && txn.begin_trigger_placement(resume.clone(), cleanup, changed)?
        {
            return Ok(());
        }
        debug_assert!(
            txn.state
                .rules
                .objects
                .values()
                .all(|o| o.zone != Zone::Battlefield || !o.deathtouch_damage)
        );
        if cleanup && changed {
            let rules = txn.rules_mut_preserving_layers();
            rules.cleanup_repeat = true;
            rules.frame = Frame::Priority;
        } else {
            txn.rules_mut_preserving_layers().frame = resume;
        }
        if cleanup && changed && matches!(txn.state.rules.frame, Frame::Priority) {
            txn.rules_mut_preserving_layers().priority = txn
                .state
                .rules
                .active
                .or_else(|| txn.next_live(txn.state.rules.turn_owner))
                .ok_or("no stabilization priority")?;
        }
        if matches!(txn.state.rules.frame, Frame::Priority)
            && txn.state.rules.pending.is_none()
            && txn.state.rules.pending_concessions.is_empty()
            && txn.all_live_passed()
        {
            txn.begin_resolution()?;
        }
        return Ok(());
    }
    // CR 704.3/704.5: capture the whole wave before removal or winner tests.
    // All constituent changes commit in this single atomic rules unit.
    let parent = txn.save_frame(resume);
    let resume = txn.save_frame(Frame::Stabilize {
        resume: parent,
        cleanup,
        changed: true,
    });
    txn.settle_event_batch(
        BatchCause::StateBased,
        occurrences,
        BatchCompletion::StateBased {
            resume,
            checked: checked_deathtouch,
            kept: kept.unwrap_or_default(),
        },
    )
}
/// The one state-based sweep. `kept` names the legend each group keeps;
/// without it the groups are only reported.
fn state_based_sweep(
    txn: &RulesTxn,
    battlefield: Vec<&Object>,
    legends: Vec<Vec<ObjectId>>,
    kept: Option<&[ObjectId]>,
) -> Result<StateBasedFindings, String> {
    // Freeze the CR 702.2b/704.5h observation window before deciding SBAs.
    // CR 704.3 repeats checks, not old damage. Marks remain until CR 514.2.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    // Nothing changes during this sweep: collect battlefield permanents and
    // index static sources once.
    let sources = txn.static_source_index();
    let summary = txn.static_summary();
    let pt_layer_idle = !summary.unresolved
        && !summary.layer_pt_set
        && !summary.layer_pt_mod
        && txn.state.rules.effects.is_empty();
    let type_layer_empty = txn.global_types()?.is_empty();
    let no_copies = txn.state.rules.copy_effects().is_empty();
    let min_token_id = txn.state.rules.min_token_id();
    let mut checked_deathtouch = Vec::new();
    let mut occurrences = Vec::new();
    let mut planeswalker_moves = Vec::new();
    let mut attachment_candidates = Vec::new();
    let mut annihilation_candidates = Vec::new();
    for o in battlefield {
        if o.deathtouch_damage {
            checked_deathtouch.push(o.id);
        }
        if o.plus_one_counters > Quantity::zero() && !o.counters.is_empty() {
            annihilation_candidates.push(o);
        }
        let fast_def = if type_layer_empty
            && no_copies
            && o.face_down.is_none()
            && o.copy.is_none()
            && o.id.card.0 < min_token_id
            && o.id.face == CardFace::Front
            && o.transforms == 0
        {
            txn.card_definition(o.id.card)
                .ok()
                .filter(|def| def.room.is_none())
        } else {
            None
        };
        let current = match fast_def {
            Some(def) => std::borrow::Cow::Borrowed(&def.characteristics),
            None => txn.structural_characteristics(o.id)?,
        };
        let is_enchantment = current.has_type(CardKind::Enchantment);
        let is_creature = current.has_type(CardKind::Creature);
        let is_artifact = current.has_type(CardKind::Artifact);
        // CR 704.5i: zero loyalty is a graveyard move, independent of
        // destruction, and the one way this permanent leaves in the wave.
        if o.loyalty_counters == Quantity::zero() && current.has_type(CardKind::Planeswalker) {
            planeswalker_moves.push(ProposedEvent::Move {
                object: o.id,
                destination: Zone::Graveyard {
                    owner: txn
                        .card_owner(o.id.card)
                        .ok_or("missing planeswalker owner")?,
                },
            });
        } else if current.is_saga()
            && let Some(sacrifice) = txn.saga_sacrifice(o, Some(sources))?
        {
            occurrences.push(sacrifice);
        } else if is_creature {
            let healthy_fast = pt_layer_idle
                && o.marked_damage == Quantity::zero()
                && !o.deathtouch_damage
                && o.plus_one_counters == Quantity::zero()
                && o.counters.is_empty()
                && current
                    .toughness
                    .as_ref()
                    .is_some_and(|t| *t > Quantity::zero())
                && fast_def
                    .ok_or(())
                    .or_else(|_| txn.copiable_definition(o.id).map_err(|_| ()))
                    .is_ok_and(|def| {
                        !def.static_abilities.iter().any(|a| {
                            matches!(
                                a.effect,
                                mtg_contracts::kir::StaticEffect::DefinePowerToughness { .. }
                            )
                        })
                    });
            if !healthy_fast
                && let Some(reason) = txn.creature_sba_reason_with_sources(o.id, Some(sources))?
            {
                occurrences.push(ProposedEvent::StateBasedGraveyard {
                    object: o.id,
                    reason,
                });
            }
        }
        if o.attached_to.is_some() || is_enchantment || is_artifact {
            attachment_candidates.push((o, current));
        }
    }
    occurrences.extend(planeswalker_moves);
    // CR 704.5j: put the unchosen legends into their owners' graveyards.
    // This is neither destruction nor sacrifice (CR 701.8/701.21).
    for group in legends.iter().filter(|_| kept.is_some()) {
        let keep = kept
            .and_then(|kept| kept.iter().find(|id| group.contains(id)))
            .ok_or("missing legend keep choice")?;
        for object in group.iter().filter(|id| *id != keep) {
            occurrences.push(ProposedEvent::Move {
                object: *object,
                destination: Zone::Graveyard {
                    owner: txn.card_owner(object.card).ok_or("missing legend owner")?,
                },
            });
        }
    }
    for (o, current) in &attachment_candidates {
        txn.attachment_sba_for(o, current, &mut occurrences)?;
    }
    occurrences.extend(
        annihilation_candidates
            .into_iter()
            .filter_map(RulesTxn::annihilation),
    );
    // CR 704.3: one event per permanent and check; the repeated check finds
    // what still applies. Leaving comes first, so it wins.
    let mut settled = BTreeSet::new();
    occurrences.retain(|event| match event {
        ProposedEvent::StateBasedGraveyard { object, .. }
        | ProposedEvent::Move { object, .. }
        | ProposedEvent::Sacrifice { object, .. }
        | ProposedEvent::Attach { object, .. }
        | ProposedEvent::RemoveCounters { object, .. } => settled.insert(*object),
        _ => true,
    });
    // CR 111.7/704.5d-e: the previous movement already collected dies
    // triggers using lookback. Ceasing is its own next SBA wave.
    if !txn.state.rules.tokens.is_empty() {
        occurrences.extend(
            txn.state
                .rules
                .tokens
                .keys()
                .filter_map(|card| txn.state.rules.objects.get(card))
                .filter_map(|o| txn.cessation(o)),
        );
    }
    let may_restrict_loss =
        summary.unresolved || summary.player_restrictions || !txn.state.rules.effects.is_empty();
    let mut spent_draws = vec![];
    for p in txn.live_players() {
        // CR 104.3, 101.2: a player who can't lose the game doesn't, by
        // any state-based action. Life, poison and commander damage persist
        // (CR 104.3b, c, j), so that player loses at the first check after
        // the rule stops applying.
        if may_restrict_loss && txn.player_restricted(p, PlayerAction::LoseGame)? {
            // CR 704.5b: an empty-library draw counts only until the next
            // check, so this check consumes it.
            if txn.state.rules.players[p.0 as usize].failed_draw {
                spent_draws.push(p);
            }
            continue;
        }
        if let Some(reason) = loss_reason(txn, p) {
            occurrences.push(ProposedEvent::Lose { player: p, reason });
        }
    }
    Ok(StateBasedFindings {
        legends,
        occurrences,
        checked_deathtouch,
        spent_draws,
    })
}
/// CR 704.5a-c, 903.10a: why `player` loses unless a rule says it can't.
fn loss_reason(txn: &RulesTxn, player: PlayerId) -> Option<PlayerLossReason> {
    let x = &txn.state.rules.players[player.0 as usize];
    let poison = x.counter_count(mtg_contracts::kir::PlayerCounterKind::Poison);
    if !x.life.is_positive() {
        Some(PlayerLossReason::Life)
    } else if poison >= Quantity::from(10) {
        Some(PlayerLossReason::Poison)
    } else if x.failed_draw {
        Some(PlayerLossReason::FailedDraw)
    } else {
        let lethal = (txn.state.rules.commanders).has_lethal_commander_damage(player);
        lethal.then_some(PlayerLossReason::CommanderDamage)
    }
}
fn creature_sba_reason(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<Option<CreatureLossReason>, String> {
    txn.creature_sba_reason_with_sources(object, None)
}
fn creature_sba_reason_with_sources(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Option<CreatureLossReason>, String> {
    // One derivation decides "battlefield creature" and supplies toughness.
    let Ok(o) = txn.current(object) else {
        return Ok(None);
    };
    if !o.present_on_battlefield() {
        return Ok(None);
    }
    // CR 704.5f-h: the toughness, damage and deathtouch SBAs apply only to creatures.
    if !txn
        .structural_characteristics(object)?
        .has_type(CardKind::Creature)
    {
        return Ok(None);
    }
    let characteristics = txn.characteristics_with_sources(object, sources)?;
    let toughness = characteristics.toughness.ok_or("missing toughness")?;
    let reason = if toughness <= Quantity::zero() {
        Some(CreatureLossReason::ZeroToughness)
    } else if o.marked_damage < toughness && !o.deathtouch_damage {
        None
    } else if txn
        .current_keywords_with_sources(object, sources)?
        .contains(&KeywordAbility::Indestructible)
    {
        // CR 702.12b/704.5g-h: ignore destructive SBAs entirely.
        None
    } else if o.marked_damage >= toughness {
        Some(CreatureLossReason::LethalDamage)
    } else {
        Some(CreatureLossReason::Deathtouch)
    };
    Ok(reason)
}
fn consume_checked_deathtouch(txn: &mut RulesTxn, checked: &[ObjectId]) -> Result<(), String> {
    let objects = checked
        .iter()
        .copied()
        .filter(|id| {
            txn.current(*id)
                .is_ok_and(|o| o.present_on_battlefield() && o.deathtouch_damage)
        })
        .collect::<Vec<_>>();
    if !objects.is_empty() {
        txn.commit(
            ProposedEvent::ClearDamage {
                objects,
                marked: false,
            },
            BatchCause::DeathtouchCheck,
        )?;
    }
    Ok(())
}
fn finish_if_ended(txn: &mut RulesTxn) -> Result<bool, String> {
    let mut live = txn.live_players();
    // CR 104.3a: a player who conceded has lost, though their departure waits.
    let conceding = &txn.state.rules.pending_concessions;
    if !conceding.is_empty() && live.len() <= conceding.len() + 1 {
        let lost = |&player: &PlayerId| (player, PlayerLossReason::Conceded);
        let losses: Vec<_> = conceding.iter().map(lost).collect();
        txn.apply_simultaneous_losses(&losses, None)?;
        live = txn.live_players();
    }
    if live.len() <= 1 {
        txn.undo_declaration_taps()?;
    }
    match live.as_slice() {
        [] => {
            txn.rules_mut().pending = None;
            txn.rules_mut().pending_concessions.clear();
            txn.rules_mut().frame = Frame::Draw;
            txn.record_event(Event::GameDrawn)?;
            Ok(true)
        }
        [winner] => {
            finish_game(txn, *winner)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}
/// CR 104.1, 104.2: the game ends at once with `winner` as its winner.
fn finish_game(txn: &mut RulesTxn, winner: PlayerId) -> Result<(), String> {
    txn.rules_mut().pending = None;
    txn.rules_mut().pending_concessions.clear();
    txn.rules_mut().frame = Frame::Finished { winner };
    txn.rules_mut().priority = winner;
    txn.record_event(Event::GameWon { winner })
}
fn revalidate_combat_departure(txn: &mut RulesTxn) -> Result<(), String> {
    match &txn.state.rules.frame {
        Frame::Attackers if txn.state.rules.active.is_none() => txn.grant_turn_priority()?,
        Frame::Blockers { remaining } => {
            let remaining = remaining
                .iter()
                .copied()
                .filter(|p| txn.is_live(*p))
                .collect::<Vec<_>>();
            if remaining.is_empty() {
                txn.grant_turn_priority()?;
            } else {
                txn.rules_mut().frame = Frame::Blockers { remaining };
            }
        }
        Frame::DamageChoice { source }
            if txn.current(*source).is_err()
                || (!is_unblocked_offer(txn, *source)?
                    && !txn.needs_damage_split(*source, txn.recipients(*source).len())) =>
        {
            txn.rules_mut().pending = None;
            txn.rules_mut().frame = Frame::Damage;
        }
        Frame::Discard { player, .. } if !txn.is_live(*player) => {
            txn.rules_mut().pending = None;
            txn.rules_mut().frame = Frame::CleanupClear;
        }
        _ => {}
    }
    if txn
        .state
        .rules
        .pending
        .as_ref()
        .is_some_and(|p| txn.validate_pending(p).is_err())
    {
        txn.rules_mut().pending = None;
    }
    Ok(())
}
fn validate_combat_state(txn: &RulesTxn) -> Result<(), String> {
    let answers = &txn.state.rules.assign_as_unblocked;
    if answers.windows(2).any(|pair| pair[0].0 >= pair[1].0)
        || answers.iter().any(|(id, _)| {
            !txn.state
                .rules
                .combat
                .iter()
                .any(|a| a.attacker == *id && a.blocked)
        })
    {
        return Err("combat damage choice invariant".into());
    }
    // CR 508.6, 702.121a: this is the historical set of players attacked
    // directly by declared attackers, in seat order. Neither attackers
    // removed later nor tokens created attacking change that set.
    let defenders = &txn.state.rules.combat_defenders;
    if (!defenders.is_empty()
        && (!txn.state.rules.combat_declared || txn.state.rules.turn.step.phase() != Phase::Combat))
        || defenders.windows(2).any(|pair| pair[0] >= pair[1])
        || defenders.iter().any(|p| {
            !txn.state.rules.original_seating.contains(p) || Some(*p) == txn.state.rules.active
        })
    {
        return Err("declared combat defender invariant".into());
    }
    // CR509.1g/506.4: an orphan blocker may have no damage link, but every
    // retained member is the exact creature still in combat. Declaration
    // provenance (including coherent extra members) is proved by replay.
    let mut creatures = BTreeMap::new();
    for object in txn.state.rules.blocking_creatures.iter() {
        creatures.insert(*object, txn.is_battlefield_creature(*object)?);
    }
    if txn.state.rules.blocking_creatures.iter().any(|object| {
        !creatures[object]
            || !txn
                .current(*object)
                .is_ok_and(|o| txn.is_live(o.controller))
            || txn.state.rules.combat.iter().any(|a| a.attacker == *object)
    }) || txn.state.rules.combat.iter().any(|a| {
        a.blockers
            .iter()
            .any(|b| !txn.state.rules.blocking_creatures.contains(b))
    }) || (txn.state.rules.turn.step.phase() != Phase::Combat
        && !txn.state.rules.blocking_creatures.is_empty())
    {
        return Err("blocking creature membership invariant".into());
    }
    for (p, library) in &txn.state.rules.libraries {
        let actual = txn
            .state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == (Zone::Library { owner: *p }))
            .map(|o| o.id.card)
            .collect::<BTreeSet<_>>();
        if library.iter().copied().collect::<BTreeSet<_>>() != actual
            || actual.len() != library.len()
        {
            return Err("library order membership invariant".into());
        }
    }
    if txn
        .state
        .rules
        .objects
        .values()
        .any(|o| o.marked_damage.is_negative())
    {
        return Err("negative damage".into());
    }
    Ok(())
}
