use super::*;
use mtg_contracts::kir::PlayerAction;
use mtg_contracts::kir::{
    BlockRestriction, CombatProhibitionScope, CombatRequirement, Declaration, StaticRule,
};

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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerLossReason {
    Poison,
    CommanderDamage,
    Life,
    FailedDraw,
    /// CR 104.3e: an effect states that the player loses the game.
    Effect,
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
    pub(crate) fn creatures(
        &self,
        player: PlayerId,
        attacking: bool,
    ) -> Result<Vec<ObjectId>, String> {
        creatures(self, player, attacking)
    }

    #[inline]
    pub(super) fn combat_requirements(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<impl Iterator<Item = (RequirementSource, CombatRequirement<PlayerId>)>, String>
    {
        combat_requirements(self, object, sources)
    }

    // CR 509.1a: additional allowances stack, and unlimited capacity
    // overrides the default and every additive allowance.
    #[inline]
    fn block_capacity(&self, blocker: ObjectId) -> Result<u32, String> {
        block_capacity(self, blocker)
    }

    /// CR 509.1b: static per-pair block restrictions, read at the declaration.
    #[inline]
    pub(super) fn block_rules_permit(
        &self,
        blocker: ObjectId,
        attacker: ObjectId,
    ) -> Result<bool, String> {
        block_rules_permit(self, blocker, attacker)
    }

    /// CR 509.1b, 702.111b: the least and greatest number of creatures a
    /// nonempty block of `attacker` may use.
    #[inline]
    fn blocker_count_bounds(&self, attacker: ObjectId) -> Result<(u32, Option<u32>), String> {
        blocker_count_bounds(self, attacker)
    }

    /// CR 508.1b-c: whether a static restriction forbids attacking `defender`.
    #[inline]
    fn attack_defender_permitted(
        &self,
        attacker: ObjectId,
        defender: PlayerId,
        planeswalker: bool,
    ) -> Result<bool, String> {
        attack_defender_permitted(self, attacker, defender, planeswalker)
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
    pub(super) fn validate_attacks(
        &self,
        player: PlayerId,
        attacks: &[(ObjectId, PlayerId, Option<ObjectId>)],
    ) -> Result<(), String> {
        validate_attacks(self, player, attacks)
    }

    #[inline]
    pub(super) fn validate_blocks(
        &self,
        player: PlayerId,
        blocks: &[(ObjectId, ObjectId)],
    ) -> Result<(), String> {
        validate_blocks(self, player, blocks)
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
fn creatures(txn: &RulesTxn, player: PlayerId, attacking: bool) -> Result<Vec<ObjectId>, String> {
    let mut creatures = Vec::new();
    for card in txn.state.rules.battlefield_cards() {
        let Some(object) = txn.state.rules.objects.get(card) else {
            continue;
        };
        // CR 508.1a, 509.1a: only untapped creatures can be declared as attackers or blockers.
        if object.controller != player
            || object.tapped
            || !object.present_on_battlefield()
            || !txn
                .structural_characteristics(object.id)?
                .has_type(CardKind::Creature)
        {
            continue;
        }
        let requirements: Vec<_> = txn
            .combat_requirements(object.id, None)?
            .map(|(_, rule)| rule)
            .collect();
        if requirements.iter().any(|rule| match rule {
            CombatRequirement::CantAttackOrBlock => true,
            CombatRequirement::CantAttack => attacking,
            CombatRequirement::CantBlock => !attacking,
            _ => false,
        }) {
            continue;
        }
        if attacking {
            // CR 508.4: a creature put onto the battlefield attacking is
            // already attacking.
            if txn
                .state
                .rules
                .combat
                .iter()
                .any(|a| a.attacker == object.id)
            {
                continue;
            }
            let keywords = txn.current_keywords(object.id)?;
            if !(object.attack_ready || keywords.contains(&KeywordAbility::Haste))
                || (keywords.contains(&KeywordAbility::Defender)
                        // CR 609.4, 702.3b.
                        && !requirements.contains(&CombatRequirement::AttackAsThoughNoDefender))
            {
                continue;
            }
        } else if txn
            .current_keywords(object.id)?
            .contains(&KeywordAbility::Decayed)
        {
            // CR 702.147a: decayed forbids declaring this creature as a blocker.
            continue;
        }
        creatures.push(object.id);
    }
    Ok(creatures)
}
/// Who imposes a combat requirement: a static ability's source, or the
/// resolved effect's source and the face whose program created it.
#[derive(Clone, Copy)]
pub(super) enum RequirementSource {
    Static(ObjectId),
    Effect(ObjectId, copiable_identity::ValuesKey),
}
fn combat_requirements(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<impl Iterator<Item = (RequirementSource, CombatRequirement<PlayerId>)>, String> {
    use CombatProhibitionScope as S;
    let mut requirements: Vec<_> = txn
        .combat_statics(object, sources)?
        .into_iter()
        .map(|(source, rule)| (RequirementSource::Static(source), rule))
        .collect();
    let mut creature = None;
    let mut values = None;
    for effect in &txn.state.rules.effects {
        let ResolvedEffectKind::CombatProhibition {
            affects,
            restriction,
        } = &effect.kind
        else {
            continue;
        };
        // CR 611.2c, 613.11: these change combat rules. Read characteristics
        // after the layers, at declaration, including creatures that arrived later.
        let is_creature = match creature {
            Some(value) => value,
            None => {
                let value = txn
                    .current(object)
                    .is_ok_and(Object::present_on_battlefield)
                    && txn
                        .structural_characteristics(object)?
                        .has_type(CardKind::Creature);
                creature = Some(value);
                value
            }
        };
        if is_creature
            && match affects {
                S::Target { target } => *target == object,
                // CR 611.2c, 109.5: the class is read now, "you" being the
                // player who controlled the spell or ability.
                S::Matching { filter } => {
                    if values.is_none() {
                        values = Some((
                            txn.derived_characteristics_with_sources(object, sources)?,
                            txn.current_keywords_with_sources(object, sources)?,
                        ));
                    }
                    let Some((characteristics, keywords)) = values.as_ref() else {
                        return Err("class values unread".into());
                    };
                    txn.declaration_predicate(
                        filter,
                        effects::Holder::resolved(effect.origin.controller),
                        txn.current(object)?,
                        characteristics,
                        keywords,
                    )?
                }
            }
        {
            requirements.push((
                RequirementSource::Effect(effect.origin.source, effect.origin.source_key),
                *restriction,
            ));
        }
    }
    Ok(requirements.into_iter())
}
fn block_capacity(txn: &RulesTxn, blocker: ObjectId) -> Result<u32, String> {
    Ok(txn
        .combat_statics(blocker, None)?
        .into_iter()
        .fold(1u32, |count, (_, rule)| match rule {
            CombatRequirement::AdditionalBlocks(extra) => count.saturating_add(extra),
            CombatRequirement::UnlimitedBlocks => u32::MAX,
            _ => count,
        }))
}
fn block_rules_permit(
    txn: &RulesTxn,
    blocker: ObjectId,
    attacker: ObjectId,
) -> Result<bool, String> {
    for (holder, rule) in txn.block_rules()? {
        // CR 509.1b: `Recipient` is the creature the rule affects.
        let permitted = match rule {
            StaticRule::Block {
                affects,
                restriction: BlockRestriction::Blockers { only, filter },
            } => {
                !txn.holder_scope(affects, holder.clone(), attacker)?
                    || txn.holder_matches(filter, holder.affecting(attacker), blocker)? == *only
            }
            StaticRule::Block {
                affects,
                restriction: BlockRestriction::Attackers { only, filter },
            } => {
                !txn.holder_scope(affects, holder.clone(), blocker)?
                    || txn.holder_matches(filter, holder.affecting(blocker), attacker)? == *only
            }
            _ => true,
        };
        if !permitted {
            return Ok(false);
        }
    }
    Ok(true)
}
fn blocker_count_bounds(txn: &RulesTxn, attacker: ObjectId) -> Result<(u32, Option<u32>), String> {
    let mut least = if txn.has_keyword(attacker, KeywordAbility::Menace)? {
        2
    } else {
        1
    };
    let mut most: Option<u32> = None;
    for (holder, rule) in txn.block_rules()? {
        if let StaticRule::Block {
            affects,
            restriction,
        } = rule
            && txn.holder_scope(affects, holder, attacker)?
        {
            match restriction {
                BlockRestriction::AtLeast { count } => least = least.max(*count),
                BlockRestriction::AtMost { count } => {
                    most = Some(most.map_or(*count, |m| m.min(*count)));
                }
                _ => {}
            }
        }
    }
    Ok((least, most))
}
fn attack_defender_permitted(
    txn: &RulesTxn,
    attacker: ObjectId,
    defender: PlayerId,
    planeswalker: bool,
) -> Result<bool, String> {
    for (source, rule) in
        txn.static_declaration_rules(|r| matches!(r, StaticRule::AttackRestriction { .. }))?
    {
        if let StaticRule::AttackRestriction {
            affects,
            defender: who,
            planeswalkers,
        } = rule
            && txn.declaration_scope(affects, source, attacker)?
            && (!planeswalker || *planeswalkers)
            && txn.static_player(who, source.controller, defender)
        {
            return Ok(false);
        }
    }
    // CR 508.1c, 611.2b: a resolved effect's restriction on this attacker.
    let forbids = |rule: &CombatRequirement<PlayerId>| {
        matches!(rule, CombatRequirement::CantAttackPlayer { player, planeswalkers }
            if *player == defender && (!planeswalker || *planeswalkers))
    };
    let stored = txn.state.rules.effects.iter().any(|effect| {
        matches!(&effect.kind, ResolvedEffectKind::CombatProhibition { restriction, .. }
            if forbids(restriction))
    });
    Ok(!stored
        || !txn
            .combat_requirements(attacker, None)?
            .any(|(_, rule)| forbids(&rule)))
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
/// CR 508.1d: static and resolved "attacks each combat/this turn if able";
/// each is its own requirement.
fn attack_requirements(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<(u32, BTreeMap<PlayerId, u32>), String> {
    let mut ordinary = 0;
    let mut directed = BTreeMap::new();
    for (_, requirement) in txn.combat_requirements(object, None)? {
        match requirement {
            CombatRequirement::AttackEachCombat => ordinary += 1,
            // CR 508.1d, 800.4a: a departed seat has no candidate edge.
            CombatRequirement::AttackPlayer { player } => *directed.entry(player).or_default() += 1,
            _ => {}
        }
    }
    Ok((ordinary, directed))
}
/// CR 508.1c, 509.1b, 802.3a, 802.4b: the limits on one player's
/// declaration, folded to the smallest: a total, and for attacks a count
/// of creatures attacking each other living player (not that player's
/// planeswalkers). A limit naming the declaring player counts nothing.
#[derive(Default)]
struct DeclarationLimits {
    total: Option<u32>,
    attacking: BTreeMap<PlayerId, u32>,
}
impl DeclarationLimits {
    fn apply(&self) -> bool {
        self.total.is_some() || !self.attacking.is_empty()
    }
    fn admits_total(&self, count: usize) -> bool {
        self.total.is_none_or(|max| count <= max as usize)
    }
}
fn declaration_limits(
    txn: &RulesTxn,
    player: PlayerId,
    declaration: Declaration,
) -> Result<DeclarationLimits, String> {
    let fold = |slot: &mut Option<u32>, maximum: u32| {
        *slot = Some(slot.map_or(maximum, |m| m.min(maximum)));
    };
    let mut limits = DeclarationLimits::default();
    for (source, rule) in
        txn.static_declaration_rules(|r| matches!(r, StaticRule::DeclarationLimit { .. }))?
    {
        let StaticRule::DeclarationLimit {
            declaration: counted,
            maximum,
            defender,
        } = rule
        else {
            continue;
        };
        if *counted != declaration {
            continue;
        }
        match defender {
            None => fold(&mut limits.total, *maximum),
            Some(who) => {
                for defender in txn.live_players() {
                    if defender != player && txn.static_player(who, source.controller, defender) {
                        let mut cap = limits.attacking.get(&defender).copied();
                        fold(&mut cap, *maximum);
                        limits.attacking.extend(cap.map(|cap| (defender, cap)));
                    }
                }
            }
        }
    }
    Ok(limits)
}
/// CR 508.1d, 701.15b–d. Each distinct goader imposes an attack
/// requirement and a separate requirement to attack a different player.
/// A planeswalker satisfies only the former.
fn attack_edges(
    txn: &RulesTxn,
    object: ObjectId,
    slot: u32,
    allowed: &[u32],
    candidates: &[Candidate<Rules>],
) -> Result<Vec<WeightedPick>, String> {
    let (ordinary, directed) = attack_requirements(txn, object)?;
    let goaders = txn.object_designations(txn.current(object)?)?.goaders;
    let base = ordinary + goaders.len() as u32;
    allowed
        .iter()
        .map(|&candidate| {
            let (defender, walker) = match candidates[candidate as usize] {
                Candidate::Player { player } => (player, false),
                Candidate::Object { object: target } => (txn.current(target)?.controller, true),
                _ => return Err("invalid attack candidate".into()),
            };
            let bonus = if walker {
                0
            } else {
                goaders.iter().filter(|p| **p != defender).count() as u32
                    + directed.get(&defender).copied().unwrap_or_default()
            };
            Ok(WeightedPick {
                slot,
                candidate,
                weight: base + bonus,
                free: txn.attack_is_free(object, defender, walker)?,
            })
        })
        .collect()
}

/// Keep a simple count when every defender has the same weight for
/// each creature and voluntary payments cannot raise the optimum.
fn require_best_attacks(slots: &mut [Slot], rules: &mut Vec<JointRule>, edges: Vec<WeightedPick>) {
    if edges.iter().all(|e| e.weight == 0) {
        return;
    }
    let empty = vec![vec![]; slots.len()];
    let uniform = edges
        .windows(2)
        .all(|pair| pair[0].slot != pair[1].slot || pair[0].weight == pair[1].weight);
    let (least, default_picks) = mtg_view::free_assignment(&edges, rules, slots.len());
    if !uniform
        || edges.iter().any(|e| !e.free)
            && mtg_view::maximum_weight(edges.iter(), rules, &empty) > least
    {
        rules.push(JointRule::Maximize {
            edges,
            default_picks,
        });
    } else if least > 0 {
        let mut weights = vec![0; slots.len()];
        for e in edges {
            weights[e.slot as usize] = e.weight;
        }
        let every = weights.iter().copied().map(i64::from).sum::<i64>() == least;
        // A weight above one also keeps the count of requirements beside
        // `slot.min`, for the shortfall a rejected draft reports.
        if !every || weights.iter().any(|w| *w > 1) {
            rules.push(JointRule::Filled {
                slots: weights
                    .iter()
                    .enumerate()
                    .flat_map(|(i, w)| std::iter::repeat_n(i as u32, *w as usize))
                    .collect(),
                min: least as u32,
                max: u32::MAX,
            });
        }
        if every {
            for (slot, weight) in slots.iter_mut().zip(weights) {
                slot.min = u32::from(weight > 0);
            }
        }
    }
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
    Ok(txn
        .combat_statics(source, None)?
        .iter()
        .any(|(_, rule)| *rule == CombatRequirement::AssignCombatDamageWithToughness))
}
/// CR 609.4, 510.1a–c: only a blocked attacker assigning damage has this choice.
fn offers_unblocked(txn: &RulesTxn, attack: &Attacker) -> Result<bool, String> {
    let source = attack.attacker;
    Ok(attack.blocked
        && unblocked_choice(txn, source).is_none()
        && txn.assigns_in_damage_step(source)?
        && txn
            .combat_statics(source, None)?
            .iter()
            .any(|(_, rule)| *rule == CombatRequirement::AssignAsThoughUnblocked)
        && txn.combat_damage_amount(source)? > Quantity::zero())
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
                    a.attacker != b.attacker && a.blockers.iter().any(|o| b.blockers.contains(o))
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
        Frame::Attackers | Frame::Blockers { .. } => {
            let attacking = matches!(txn.state.rules.frame, Frame::Attackers);
            let mut subjects = txn.creatures(player, attacking)?;
            let walkers = if attacking {
                let mut walkers = txn
                    .state
                    .rules
                    .battlefield_cards()
                    .iter()
                    .filter_map(|card| txn.state.rules.objects.get(card))
                    .filter(|o| o.controller != player && txn.is_battlefield_planeswalker(o.id))
                    .map(|o| {
                        Ok((
                            txn.object_handle_id(player, o.id)?.clone(),
                            o.id,
                            o.controller,
                        ))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                walkers.sort_by(|a, b| a.0.cmp(&b.0));
                // The first attacker eligible to attack a player sets
                // that player's candidate position. Visit attackers in
                // handle order so those positions are public as well.
                let mut keyed = subjects
                    .iter()
                    .map(|&object| Ok((txn.object_handle_id(player, object)?, object)))
                    .collect::<Result<Vec<_>, String>>()?;
                keyed.sort_by_key(|(handle, _)| *handle);
                subjects = keyed.into_iter().map(|(_, object)| object).collect();
                walkers
            } else {
                vec![]
            };
            let mut slots = vec![];
            let mut rules = vec![];
            let declaration = if attacking {
                Declaration::Attack
            } else {
                Declaration::Block
            };
            let limits = declaration_limits(txn, player, declaration)?;
            let mut edges = vec![];
            for subject in subjects {
                let subject_index =
                    candidate_index(&mut candidates, Candidate::Object { object: subject });
                let mut allowed = Vec::new();
                let mut min = 0;
                if attacking {
                    for defender in txn.live_players() {
                        if defender != player
                            && txn.attack_defender_permitted(subject, defender, false)?
                        {
                            allowed.push(candidate_index(
                                &mut candidates,
                                Candidate::Player { player: defender },
                            ));
                        }
                    }
                    for &(_, object, defender) in &walkers {
                        if txn.is_live(defender)
                            && txn.attack_defender_permitted(subject, defender, true)?
                        {
                            allowed.push(candidate_index(
                                &mut candidates,
                                Candidate::Object { object },
                            ));
                        }
                    }
                } else {
                    for attack in &txn.state.rules.combat {
                        if attack.defender == player && txn.can_block(subject, attack.attacker)? {
                            allowed.push(candidate_index(
                                &mut candidates,
                                Candidate::Object {
                                    object: attack.attacker,
                                },
                            ));
                        }
                    }
                }
                if attacking {
                    let row =
                        attack_edges(txn, subject, slots.len() as u32, &allowed, &candidates)?;
                    if limits.apply() {
                        edges.extend(row);
                    } else {
                        // CR 508.1d: a paid option competes with the best
                        // free attack only if this creature actually elects it.
                        let best = row
                            .iter()
                            .filter(|e| e.free)
                            .map(|e| e.weight)
                            .max()
                            .unwrap_or(0);
                        min = u32::from(best > 0);
                        // As in `require_best_attacks`: the slot's weight.
                        if best > 1 {
                            rules.push(JointRule::Filled {
                                slots: vec![slots.len() as u32; best as usize],
                                min: best,
                                max: u32::MAX,
                            });
                        }
                        allowed = row
                            .into_iter()
                            .filter(|e| e.weight >= best)
                            .map(|e| e.candidate)
                            .collect();
                    }
                }
                slots.push(Slot {
                    role: if attacking {
                        SlotRole::AttackWith
                    } else {
                        SlotRole::BlockWith
                    },
                    subject: Some(subject_index),
                    min,
                    max: if attacking {
                        1
                    } else {
                        txn.block_capacity(subject)?
                            .min(allowed.len().max(1) as u32)
                    },
                    allowed,
                    repeat: false,
                });
            }
            if attacking && limits.apply() {
                // CR 508.1c, 802.3a: each slot attacks at most once, so a
                // limit counts picks, of the defending player's candidate.
                if let Some(total) = limits.total {
                    rules.push(JointRule::Total { min: 0, max: total });
                }
                for (&defender, &count) in &limits.attacking {
                    if let Some(index) = candidates
                        .iter()
                        .position(|c| c == &Candidate::Player { player: defender })
                    {
                        rules.push(JointRule::PickedAtMost {
                            candidates: vec![index as u32],
                            count,
                        });
                    }
                }
                require_best_attacks(&mut slots, &mut rules, edges);
            }
            // CR 509.1b, 802.4b: a block limit counts this player's blockers.
            if let (false, Some(max)) = (attacking, limits.total) {
                rules.push(JointRule::Filled {
                    slots: (0..slots.len() as u32).collect(),
                    min: 0,
                    max,
                });
            }
            if !attacking {
                // CR 509.1b, 702.111b: nonempty blocks of an attacker
                // use between its least and greatest blocker counts.
                let mut least = BTreeMap::<u32, Vec<u32>>::new();
                let mut most = BTreeMap::<u32, Vec<u32>>::new();
                for a in txn
                    .state
                    .rules
                    .combat
                    .iter()
                    .filter(|a| a.defender == player)
                {
                    let Some(index) = candidates
                        .iter()
                        .position(|c| c == &Candidate::Object { object: a.attacker })
                    else {
                        continue;
                    };
                    let (min, max) = txn.blocker_count_bounds(a.attacker)?;
                    if min > 1 {
                        least.entry(min).or_default().push(index as u32);
                    }
                    if let Some(max) = max {
                        most.entry(max).or_default().push(index as u32);
                    }
                }
                rules.extend(
                    least
                        .into_iter()
                        .map(|(count, candidates)| JointRule::PickedAtLeast { candidates, count }),
                );
                rules.extend(
                    most.into_iter()
                        .map(|(count, candidates)| JointRule::PickedAtMost { candidates, count }),
                );
            }
            txn.decision(
                player,
                if attacking {
                    Reason::Attackers
                } else {
                    Reason::Blockers
                },
                candidates,
                Shape::Pick { slots, rules },
            )
        }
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
fn validate_attacks(
    txn: &RulesTxn,
    player: PlayerId,
    attacks: &[(ObjectId, PlayerId, Option<ObjectId>)],
) -> Result<(), String> {
    if !matches!(txn.state.rules.frame, Frame::Attackers)
        || txn.combat_decision_player() != Some(player)
        || !txn.is_live(player)
    {
        return Err("invalid combat chooser".into());
    }
    let eligible = txn.creatures(player, true)?;
    let mut seen = BTreeSet::new();
    for &(object, defender, planeswalker) in attacks {
        if !seen.insert(object)
            || !eligible.contains(&object)
            || defender == player
            || !txn.is_live(defender)
            || !txn.attack_defender_permitted(object, defender, planeswalker.is_some())?
            || planeswalker.is_some_and(|target| {
                !txn.is_battlefield_planeswalker(target)
                    || txn
                        .current(target)
                        .is_ok_and(|target| target.controller != defender)
            })
        {
            return Err("invalid complete attack declaration".into());
        }
    }
    // CR 508.1c, 802.3a: each limit counts the whole declaration.
    let limits = declaration_limits(txn, player, Declaration::Attack)?;
    if !limits.admits_total(attacks.len())
        || limits.attacking.iter().any(|(defender, max)| {
            attacks
                .iter()
                .filter(|a| a.1 == *defender && a.2.is_none())
                .count()
                > *max as usize
        })
    {
        return Err("attack declaration exceeds a declaration limit".into());
    }
    Ok(())
}
fn validate_blocks(
    txn: &RulesTxn,
    player: PlayerId,
    blocks: &[(ObjectId, ObjectId)],
) -> Result<(), String> {
    if !matches!(txn.state.rules.frame, Frame::Blockers { .. })
        || txn.combat_decision_player() != Some(player)
        || !txn.is_live(player)
    {
        return Err("invalid combat chooser".into());
    }
    let eligible = txn.creatures(player, false)?;
    let mut seen = BTreeSet::new();
    let mut uses = BTreeMap::<ObjectId, u32>::new();
    for &(blocker, attacker) in blocks {
        if !seen.insert((blocker, attacker))
            || !eligible.contains(&blocker)
            || !txn.can_block(blocker, attacker)?
            || !txn
                .state
                .rules
                .combat
                .iter()
                .any(|a| a.attacker == attacker && a.defender == player)
        {
            return Err("invalid complete block declaration".into());
        }
        let count = uses.entry(blocker).or_default();
        *count += 1;
        if *count > txn.block_capacity(blocker)? {
            return Err("blocker exceeds blocking capacity".into());
        }
    }
    // CR 509.1b, 802.4b: a block limit counts this player's blockers, each once.
    if !declaration_limits(txn, player, Declaration::Block)?.admits_total(uses.len()) {
        return Err("block declaration exceeds a declaration limit".into());
    }
    // CR509.1b/702.111b: restrictions apply to the whole declaration.
    for a in txn
        .state
        .rules
        .combat
        .iter()
        .filter(|a| a.defender == player)
    {
        let (least, most) = txn.blocker_count_bounds(a.attacker)?;
        let count = blocks.iter().filter(|(_, x)| *x == a.attacker).count();
        if count > 0 && (count < least as usize || most.is_some_and(|m| count > m as usize)) {
            return Err("blocker count outside the attacker's restriction".into());
        }
    }
    Ok(())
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
fn trample_defender(txn: &RulesTxn, source: ObjectId) -> Option<DamageRecipient> {
    txn.state
        .rules
        .combat
        .iter()
        .find(|a| a.attacker == source)
        .filter(|_| txn.has_keyword(source, KeywordAbility::Trample) == Ok(true))
        .and_then(|a| txn.combat_defender(a))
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
    for a in txn
        .state
        .rules
        .combat
        .iter()
        .filter(|a| a.attacker != source && a.blockers.contains(&blocker))
    {
        if unblocked_choice(txn, a.attacker) == Some(true)
            || !txn.assigns_in_damage_step(a.attacker)?
        {
            continue;
        }
        let amount = if include_choices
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
            if !a.blocked
                || unblocked_choice(txn, a.attacker) == Some(true)
                || (a.blockers.is_empty() && txn.trample_defender(a.attacker).is_some())
            {
                if let Some(recipient) = txn.combat_defender(&a) {
                    damage.push(DamageOccurrence {
                        source: a.attacker,
                        controller,
                        recipient,
                        amount,
                    });
                }
            } else if txn.needs_damage_split(a.attacker, a.blockers.len()) {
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
        if !txn.state.rules.pending_triggers.is_empty()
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
        if current.is_saga()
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
        // CR 704.5i: zero loyalty is a graveyard move, independent of destruction.
        if o.loyalty_counters == Quantity::zero() && current.has_type(CardKind::Planeswalker) {
            planeswalker_moves.push(ProposedEvent::Move {
                object: o.id,
                destination: Zone::Graveyard {
                    owner: txn
                        .card_owner(o.id.card)
                        .ok_or("missing planeswalker owner")?,
                },
            });
        }
        if o.attached_to.is_some() || is_enchantment || is_artifact {
            attachment_candidates.push((o, current));
        }
    }
    occurrences.extend(planeswalker_moves);
    for (o, current) in &attachment_candidates {
        txn.attachment_sba_for(o, current, &mut occurrences)?;
    }
    // CR 613.7m: before anything reads a continuous result, reject one
    // controller's simultaneous timestamps whose order would decide it.
    txn.reject_simultaneous_timestamp_order()?;
    // CR 704.5j: put the unchosen legends into their owners' graveyards.
    // This is neither destruction nor sacrifice (CR 701.8/701.21).
    for group in legends.iter().filter(|_| kept.is_some()) {
        let keep = kept
            .and_then(|kept| kept.iter().find(|id| group.contains(id)))
            .ok_or("missing legend keep choice")?;
        for object in group.iter().filter(|id| *id != keep) {
            if !occurrences.iter().any(|e| {
                matches!(e,
                    ProposedEvent::StateBasedGraveyard { object: id, .. }
                    | ProposedEvent::Move { object: id, .. }
                    | ProposedEvent::Sacrifice { object: id, .. } if id == object)
            }) {
                occurrences.push(ProposedEvent::Move {
                    object: *object,
                    destination: Zone::Graveyard {
                        owner: txn.card_owner(object.card).ok_or("missing legend owner")?,
                    },
                });
            }
        }
    }
    // CR 704.3, 704.5q: annihilation is part of the same wave; a
    // permanent leaving in it loses its counters anyway (CR 122.2).
    if !annihilation_candidates.is_empty() {
        let leaving: BTreeSet<_> = occurrences
            .iter()
            .filter_map(|e| match e {
                ProposedEvent::StateBasedGraveyard { object, .. }
                | ProposedEvent::Move { object, .. }
                | ProposedEvent::Sacrifice { object, .. } => Some(*object),
                _ => None,
            })
            .collect();
        occurrences.extend(
            annihilation_candidates
                .into_iter()
                .filter(|o| !leaving.contains(&o.id))
                .filter_map(RulesTxn::annihilation),
        );
    }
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
        let x = &txn.state.rules.players[p.0 as usize];
        let reason = if !x.life.is_positive() {
            PlayerLossReason::Life
        } else if x.poison_counters >= Quantity::from(10) {
            PlayerLossReason::Poison
        } else if x.failed_draw {
            PlayerLossReason::FailedDraw
        } else if txn.state.rules.commanders.has_lethal_commander_damage(p) {
            PlayerLossReason::CommanderDamage
        } else {
            continue;
        };
        occurrences.push(ProposedEvent::Lose { player: p, reason });
    }
    Ok(StateBasedFindings {
        legends,
        occurrences,
        checked_deathtouch,
        spent_draws,
    })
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
    let live = txn.live_players();
    if live.len() <= 1 {
        txn.undo_declaration_taps()?;
    }
    match live.as_slice() {
        [] => {
            txn.rules_mut().pending = None;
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
