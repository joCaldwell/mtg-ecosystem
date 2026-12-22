//! CR 508.1a-d, 509.1a-c, 802.3a, 802.4b: the one reading of the live combat
//! rules, into the question that is answered and checked.
use super::*;
use mtg_contracts::kir::{BlockRestriction, PlayerExpr, StaticRule};
use mtg_view::{Declare, DeclareEnd, DeclareLimit, DeclarePair, DeclareRow};

/// A live static rule about declarations, with the holder its filters read.
pub(crate) type DeclarationRule<'a> = (effects::Holder<'a>, &'a StaticRule);

impl RulesTxn {
    #[inline]
    pub(crate) fn creatures(
        &self,
        player: PlayerId,
        attacking: bool,
    ) -> Result<Vec<ObjectId>, String> {
        creatures(self, player, attacking)
    }

    /// CR 509.1b: static per-pair block restrictions, read at the declaration.
    #[inline]
    pub(in crate::engine) fn block_rules_permit(
        &self,
        rules: &[DeclarationRule],
        blocker: ObjectId,
        attacker: ObjectId,
    ) -> Result<bool, String> {
        block_rules_permit(self, rules, blocker, attacker)
    }
}

fn creatures(txn: &RulesTxn, player: PlayerId, attacking: bool) -> Result<Vec<ObjectId>, String> {
    let eligible = eligible(txn, player, attacking)?;
    Ok(eligible.into_iter().map(|c| c.object).collect())
}

/// A creature its controller could declare, with the rules that apply to it.
struct Eligible {
    object: ObjectId,
    rules: Vec<CombatRequirement<PlayerId>>,
}

fn eligible(txn: &RulesTxn, player: PlayerId, attacking: bool) -> Result<Vec<Eligible>, String> {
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
        let rules: Vec<_> = txn
            .combat_requirements(object.id, None)?
            .map(|(_, rule)| rule)
            .collect();
        if rules.iter().any(|rule| match rule {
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
                        && !rules.contains(&CombatRequirement::AttackAsThoughNoDefender))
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
        creatures.push(Eligible {
            object: object.id,
            rules,
        });
    }
    Ok(creatures)
}

fn block_rules_permit(
    txn: &RulesTxn,
    rules: &[DeclarationRule],
    blocker: ObjectId,
    attacker: ObjectId,
) -> Result<bool, String> {
    for (holder, rule) in rules {
        // CR 509.1b: `Recipient` is the creature the rule affects.
        let permitted = match rule {
            StaticRule::Block {
                affects,
                restriction: BlockRestriction::Blockers { only, filter },
            } => {
                !txn.holder_scope(affects, holder.clone(), attacker)?
                    || txn.holder_matches(filter, holder.clone().affecting(attacker), blocker)?
                        == *only
            }
            StaticRule::Block {
                affects,
                restriction: BlockRestriction::Attackers { only, filter },
            } => {
                !txn.holder_scope(affects, holder.clone(), blocker)?
                    || txn.holder_matches(filter, holder.clone().affecting(blocker), attacker)?
                        == *only
            }
            _ => true,
        };
        if !permitted {
            return Ok(false);
        }
    }
    Ok(true)
}

/// CR 509.1b, 702.111b: the least and greatest number of creatures a
/// nonempty block of `attacker` may use.
fn blocker_count_bounds(
    txn: &RulesTxn,
    rules: &[DeclarationRule],
    attacker: ObjectId,
) -> Result<(u32, Option<u32>), String> {
    let mut least = if txn.has_keyword(attacker, KeywordAbility::Menace)? {
        2
    } else {
        1
    };
    let mut most: Option<u32> = None;
    for (holder, rule) in rules {
        if let StaticRule::Block {
            affects,
            restriction,
        } = rule
            && txn.holder_scope(affects, holder.clone(), attacker)?
        {
            match restriction {
                BlockRestriction::AtLeast { count } => least = least.max(*count),
                BlockRestriction::AtMost { count } => fold(&mut most, *count),
                _ => {}
            }
        }
    }
    Ok((least, most))
}

fn fold(slot: &mut Option<u32>, maximum: u32) {
    *slot = Some(slot.map_or(maximum, |m| m.min(maximum)));
}

/// CR 508.1c, 509.1b, 802.3a, 802.4b: the limits on one player's
/// declaration, folded to the smallest: a total, and for attacks a count
/// of creatures attacking each other living player (not that player's
/// planeswalkers). A limit naming the declaring player counts nothing.
fn limits(
    txn: &RulesTxn,
    rules: &[DeclarationRule],
    player: PlayerId,
    act: Declaration,
    candidates: &[Candidate<Rules>],
) -> Vec<DeclareLimit> {
    let mut total = None;
    let mut attacking = BTreeMap::new();
    for (holder, rule) in rules {
        let StaticRule::DeclarationLimit {
            declaration,
            maximum,
            defender,
        } = rule
        else {
            continue;
        };
        if *declaration != act {
            continue;
        }
        match defender {
            None => fold(&mut total, *maximum),
            Some(who) => {
                for (index, candidate) in (0..).zip(candidates) {
                    if let Candidate::Player { player: defender } = candidate
                        && *defender != player
                        && txn.static_player(who, holder.you(), *defender)
                    {
                        fold(attacking.entry(index).or_default(), *maximum);
                    }
                }
            }
        }
    }
    let limit = |candidates, most| DeclareLimit {
        candidates,
        most,
        wants: 0,
    };
    let total = total.map(|most| limit(None, Some(most)));
    total
        .into_iter()
        .chain(
            attacking
                .into_iter()
                .map(|(index, most)| limit(Some(vec![index]), most)),
        )
        .collect()
}

/// CR 508.1b-c: where one creature can't attack, as (whom, "you", whether
/// that player's planeswalkers count).
struct Bans<'a> {
    statics: Vec<(&'a PlayerExpr, PlayerId, bool)>,
    resolved: Vec<(PlayerId, bool)>,
}

impl<'a> Bans<'a> {
    fn read(
        txn: &RulesTxn,
        rules: &[DeclarationRule<'a>],
        creature: &Eligible,
    ) -> Result<Self, String> {
        let mut statics = vec![];
        for (holder, rule) in rules {
            if let StaticRule::AttackRestriction {
                affects,
                defender,
                planeswalkers,
            } = rule
                && txn.holder_scope(affects, holder.clone(), creature.object)?
            {
                statics.push((defender, holder.you(), *planeswalkers));
            }
        }
        // CR 611.2b: a resolved effect's restriction on this attacker.
        let resolved = creature.rules.iter().filter_map(|rule| match rule {
            CombatRequirement::CantAttackPlayer {
                player,
                planeswalkers,
            } => Some((*player, *planeswalkers)),
            _ => None,
        });
        Ok(Self {
            statics,
            resolved: resolved.collect(),
        })
    }

    fn permit(&self, txn: &RulesTxn, defender: PlayerId, walker: bool) -> bool {
        !self
            .statics
            .iter()
            .any(|(who, you, walkers)| {
                (!walker || *walkers) && txn.static_player(who, *you, defender)
            })
            && !self
                .resolved
                .iter()
                .any(|(who, walkers)| (!walker || *walkers) && *who == defender)
    }
}

/// The declaration question for `player`.
pub(super) fn request(
    txn: &RulesTxn,
    player: PlayerId,
    act: Declaration,
) -> Result<Decision<Rules>, String> {
    let rules = txn.declaration_rules()?;
    let mut candidates = vec![];
    let mut problem = Declare {
        act,
        rows: vec![],
        pairs: vec![],
        ends: vec![],
        limits: vec![],
        default: None,
    };
    let reason = match act {
        Declaration::Attack => {
            attacks(txn, player, &rules, &mut candidates, &mut problem)?;
            Reason::Attackers
        }
        Declaration::Block => {
            blocks(txn, player, &rules, &mut candidates, &mut problem)?;
            Reason::Blockers
        }
    };
    problem.limits = limits(txn, &rules, player, act, &candidates);
    if problem.limits.is_empty() {
        offer_best_attacks(&mut problem);
    }
    let mut decision = txn.decision(player, reason, candidates, Shape::Declare(problem));
    // The default is chosen from the published order, so it shows nothing
    // the order itself hides.
    if let Shape::Declare(problem) = &mut decision.shape
        && mtg_view::declare::wants(problem)
    {
        problem.default = Some(mtg_view::declare::repair(
            problem,
            &vec![vec![]; problem.rows.len()],
        ));
    }
    Ok(decision)
}

fn attacks(
    txn: &RulesTxn,
    player: PlayerId,
    rules: &[DeclarationRule],
    candidates: &mut Vec<Candidate<Rules>>,
    problem: &mut Declare,
) -> Result<(), String> {
    let mut walkers = txn
        .state
        .rules
        .battlefield_cards()
        .iter()
        .filter_map(|card| txn.state.rules.objects.get(card))
        .filter(|o| {
            o.controller != player
                && txn.is_live(o.controller)
                && txn.is_battlefield_planeswalker(o.id)
        })
        .map(|o| Ok((txn.object_handle_id(player, o.id)?, o.id, o.controller)))
        .collect::<Result<Vec<_>, String>>()?;
    walkers.sort_by_key(|(handle, ..)| *handle);
    let defenders: Vec<_> = txn
        .live_players()
        .into_iter()
        .filter(|defender| *defender != player)
        .map(|defender| (Candidate::Player { player: defender }, defender, false))
        .chain(
            walkers
                .into_iter()
                .map(|(_, object, controller)| (Candidate::Object { object }, controller, true)),
        )
        .collect();
    // The first attacker eligible to attack a player sets that player's
    // candidate position. Visit attackers in handle order so those
    // positions are public as well.
    let mut subjects = eligible(txn, player, true)?
        .into_iter()
        .map(|c| Ok((txn.object_handle_id(player, c.object)?, c)))
        .collect::<Result<Vec<_>, String>>()?;
    subjects.sort_by_key(|(handle, _)| *handle);
    for (row, (_, creature)) in (0..).zip(subjects) {
        let object = creature.object;
        let subject = candidate_index(candidates, Candidate::Object { object });
        let bans = Bans::read(txn, rules, &creature)?;
        let open: Vec<_> = defenders
            .iter()
            .filter(|(_, defender, walker)| bans.permit(txn, *defender, *walker))
            .collect();
        let destinations: Vec<_> = open
            .iter()
            .map(|(_, defender, walker)| Some((*defender, *walker)))
            .collect();
        let charged = txn.charged(object, &destinations)?;
        // CR 508.1d, 701.15b-d. Each distinct goader imposes an attack
        // requirement and a separate requirement to attack a different
        // player. A planeswalker satisfies only the former.
        let goaders = txn.object_designations(txn.current(object)?)?.goaders;
        let each_combat = creature
            .rules
            .iter()
            .filter(|rule| **rule == CombatRequirement::AttackEachCombat);
        let wants = (each_combat.count() + goaders.len()) as u32;
        let mut allowed = vec![];
        let mut charge = 0;
        for ((candidate, defender, walker), charged) in open.into_iter().zip(charged) {
            let candidate = candidate_index(candidates, candidate.clone());
            allowed.push(candidate);
            let directed = creature.rules.iter().filter(|rule| {
                matches!(rule, CombatRequirement::AttackPlayer { player } if player == defender)
            });
            let elsewhere = goaders.iter().filter(|goader| *goader != defender);
            let wants = if *walker {
                0
            } else {
                (directed.count() + elsewhere.count()) as u32
            };
            charge += u32::from(charged);
            if wants > 0 || charged {
                problem.pairs.push(DeclarePair {
                    row,
                    candidate,
                    wants,
                    charge: if charged { charge } else { 0 },
                });
            }
        }
        problem.rows.push(DeclareRow {
            subject,
            allowed,
            most: 1,
            wants,
            others: 0,
        });
    }
    Ok(())
}

/// CR 508.1d: when each creature stands alone, one with a free attack is
/// never legal at a defender that obeys fewer requirements.
fn offer_best_attacks(problem: &mut Declare) {
    if problem.act != Declaration::Attack || problem.pairs.iter().all(|p| p.wants == 0) {
        return;
    }
    let mut best = vec![0; problem.rows.len()];
    let weight = |pairs: &[DeclarePair], row: usize, candidate: u32| {
        pairs
            .iter()
            .find(|p| p.row as usize == row && p.candidate == candidate)
            .map_or((0, true), |p| (p.wants, p.charge == 0))
    };
    for (row, (creature, best)) in problem.rows.iter_mut().zip(&mut best).enumerate() {
        let weights = creature
            .allowed
            .iter()
            .map(|c| weight(&problem.pairs, row, *c));
        *best = weights
            .filter(|(_, free)| *free)
            .map(|(wants, _)| wants)
            .max()
            .unwrap_or(0);
        creature
            .allowed
            .retain(|c| weight(&problem.pairs, row, *c).0 >= *best);
    }
    problem.pairs.retain(|p| p.wants >= best[p.row as usize]);
}

fn blocks(
    txn: &RulesTxn,
    player: PlayerId,
    rules: &[DeclarationRule],
    candidates: &mut Vec<Candidate<Rules>>,
    problem: &mut Declare,
) -> Result<(), String> {
    let attackers: Vec<_> = txn
        .state
        .rules
        .combat
        .iter()
        .filter(|attack| attack.defender == player)
        .map(|attack| attack.attacker)
        .collect();
    for (row, creature) in (0..).zip(eligible(txn, player, false)?) {
        let object = creature.object;
        let subject = candidate_index(candidates, Candidate::Object { object });
        let mut allowed = vec![];
        for &attacker in &attackers {
            if txn.can_block(rules, object, attacker)? {
                allowed.push(candidate_index(
                    candidates,
                    Candidate::Object { object: attacker },
                ));
            }
        }
        // CR 509.1c-d: a creature blocking several attackers pays once.
        if txn.charged(object, &[None])? == [true] {
            problem
                .pairs
                .extend(allowed.iter().map(|&candidate| DeclarePair {
                    row,
                    candidate,
                    wants: 0,
                    charge: 1,
                }));
        }
        // CR 509.1a: additional allowances stack, and unlimited capacity
        // overrides the default and every additive allowance.
        let capacity = creature.rules.iter().fold(1u32, |count, rule| match rule {
            CombatRequirement::AdditionalBlocks(extra) => count.saturating_add(*extra),
            CombatRequirement::UnlimitedBlocks => u32::MAX,
            _ => count,
        });
        problem.rows.push(DeclareRow {
            subject,
            most: capacity.min(allowed.len().max(1) as u32),
            allowed,
            wants: 0,
            others: 0,
        });
    }
    // CR 509.1b, 702.111b: a nonempty block of an attacker uses between its
    // least and greatest blocker counts.
    for attacker in attackers {
        let object = Candidate::Object { object: attacker };
        let Some(candidate) = candidates.iter().position(|c| *c == object) else {
            continue;
        };
        let (least, most) = blocker_count_bounds(txn, rules, attacker)?;
        if least > 1 || most.is_some() {
            problem.ends.push(DeclareEnd {
                candidate: candidate as u32,
                least,
                most,
                wants: 0,
                exactly: vec![],
            });
        }
    }
    Ok(())
}
