//! CR 508.1a-d, 509.1a-c, 802.3a, 802.4b: the one reading of the live combat
//! rules, into the question that is answered and checked.
use super::*;
use mtg_contracts::kir::{CombatAct, CombatObstacle, CombatOther, CombatSays};
use mtg_view::{Declare, DeclareEnd, DeclareLimit, DeclarePair, DeclareRow};

impl RulesTxn {
    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn creatures(
        &self,
        player: PlayerId,
        attacking: bool,
    ) -> Result<Vec<ObjectId>, String> {
        creatures(self, player, attacking)
    }

    /// CR 509.1b: per-pair block restrictions, read at the declaration.
    #[inline]
    pub(crate) fn block_rules_permit(
        &self,
        blocker: &Ruled,
        attacker: &Ruled,
    ) -> Result<bool, String> {
        block_rules_permit(self, blocker, attacker)
    }
}

#[cfg(feature = "testkit")]
fn creatures(txn: &RulesTxn, player: PlayerId, attacking: bool) -> Result<Vec<ObjectId>, String> {
    let live = txn.combat_rules(None, Asked::Declaration)?;
    let eligible = eligible(txn, &live, player, attacking)?;
    Ok(eligible.into_iter().map(|c| c.object).collect())
}

/// A creature with the live declaration rules that affect it.
pub(crate) struct Ruled<'r, 'a> {
    pub object: ObjectId,
    rules: Vec<&'r LiveRules<'a>>,
}

type Said<'r, 'a> = (
    &'r LiveRules<'a>,
    CombatAct,
    &'r CombatOther<BoundPlayer>,
    &'r CombatSays,
);

/// What each of `live` says of a declaration.
fn said<'r, 'a: 'r>(
    live: impl IntoIterator<Item = &'r LiveRules<'a>>,
) -> impl Iterator<Item = Said<'r, 'a>> {
    live.into_iter().flat_map(|live| {
        live.rules.iter().filter_map(move |rule| match rule {
            CombatRule::Declare { act, other, says } => Some((live, *act, other, says)),
            CombatRule::Assign { .. } => None,
        })
    })
}

impl<'r, 'a> Ruled<'r, 'a> {
    pub fn read(
        txn: &RulesTxn,
        live: &'r [LiveRules<'a>],
        object: ObjectId,
    ) -> Result<Self, String> {
        let rules = txn.combat_rules_on(live, object, None)?;
        Ok(Self { object, rules })
    }

    /// What the rules on this creature say of it doing `act`.
    fn said(&self, act: CombatAct) -> impl Iterator<Item = Said<'r, 'a>> {
        said(self.rules.iter().copied()).filter(move |(_, of, ..)| *of == act)
    }

    fn banned(&self, act: CombatAct) -> bool {
        let rules = self.rules.iter().flat_map(|live| &live.rules);
        rules.into_iter().any(|rule| rule.banned() == Some(act))
    }
}

fn eligible<'r, 'a>(
    txn: &RulesTxn,
    live: &'r [LiveRules<'a>],
    player: PlayerId,
    attacking: bool,
) -> Result<Vec<Ruled<'r, 'a>>, String> {
    let act = if attacking {
        CombatAct::Attack
    } else {
        CombatAct::Block
    };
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
        let creature = Ruled::read(txn, live, object.id)?;
        if creature.banned(act) {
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
                        && !creature.said(act).any(|(.., says)| {
                            *says == CombatSays::Despite {
                                obstacle: CombatObstacle::Defender,
                            }
                        }))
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
        creatures.push(creature);
    }
    Ok(creatures)
}

fn block_rules_permit(txn: &RulesTxn, blocker: &Ruled, attacker: &Ruled) -> Result<bool, String> {
    for (affected, act, counterpart) in [
        (attacker, CombatAct::BeBlocked, blocker.object),
        (blocker, CombatAct::Block, attacker.object),
    ] {
        for (live, _, other, says) in affected.said(act) {
            if *says != CombatSays::Cant {
                continue;
            }
            let forbidden = match other {
                CombatOther::Creatures { filter, except } => {
                    // CR 509.1b: `Recipient` is the creature the rule affects.
                    let holder = live.holder.clone().affecting(affected.object);
                    txn.holder_matches(filter, holder, counterpart)? != *except
                }
                CombatOther::Any => true,
                CombatOther::Defender { .. } => false,
            };
            if forbidden {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// CR 509.1b, 702.111b: the least and greatest number of creatures a
/// nonempty block of `attacker` may use.
fn blocker_count_bounds(txn: &RulesTxn, attacker: &Ruled) -> Result<(u32, Option<u32>), String> {
    let mut fewest = if txn.has_keyword(attacker.object, KeywordAbility::Menace)? {
        2
    } else {
        1
    };
    let mut greatest = None;
    for (.., says) in attacker.said(CombatAct::BeBlocked) {
        if let CombatSays::Count { least, most } = says {
            fewest = fewest.max(least.unwrap_or(1));
            if let Some(most) = most {
                fold(&mut greatest, *most);
            }
        }
    }
    Ok((fewest, greatest))
}

fn fold(slot: &mut Option<u32>, maximum: u32) {
    *slot = Some(slot.map_or(maximum, |m| m.min(maximum)));
}

/// CR 508.1c, 509.1b, 802.3a, 802.4b: the limits on one player's
/// declaration, folded to the smallest: a total, and for attacks a count
/// of creatures attacking each other living player (not that player's
/// planeswalkers). A limit naming the declaring player counts nothing. Each
/// affects every creature (`kir::validate_combat_rule`).
fn limits(
    live: &[LiveRules],
    player: PlayerId,
    act: CombatAct,
    candidates: &[Candidate<Rules>],
) -> Vec<DeclareLimit> {
    let mut total = None;
    let mut attacking = BTreeMap::new();
    for (_, of, other, says) in said(live) {
        let CombatSays::Together { most } = says else {
            continue;
        };
        if of != act {
            continue;
        }
        if *other == CombatOther::Any {
            fold(&mut total, *most);
            continue;
        }
        for (index, candidate) in (0..).zip(candidates) {
            if let Candidate::Player { player: defender } = candidate
                && *defender != player
                && attacked(other, *defender, false)
            {
                fold(attacking.entry(index).or_default(), *most);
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

/// The declaration question for `player`.
pub(super) fn request(
    txn: &RulesTxn,
    player: PlayerId,
    act: Declaration,
) -> Result<Decision<Rules>, String> {
    let live = txn.combat_rules(None, Asked::Declaration)?;
    let mut candidates = vec![];
    let mut problem = Declare {
        act,
        rows: vec![],
        pairs: vec![],
        ends: vec![],
        limits: vec![],
        default: None,
    };
    let (reason, act) = match act {
        Declaration::Attack => {
            attacks(txn, player, &live, &mut candidates, &mut problem)?;
            (Reason::Attackers, CombatAct::Attack)
        }
        Declaration::Block => {
            blocks(txn, player, &live, &mut candidates, &mut problem)?;
            (Reason::Blockers, CombatAct::Block)
        }
    };
    problem.limits = limits(&live, player, act, &candidates);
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
    live: &[LiveRules],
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
    let mut subjects = eligible(txn, live, player, true)?
        .into_iter()
        .map(|c| Ok((txn.object_handle_id(player, c.object)?, c)))
        .collect::<Result<Vec<_>, String>>()?;
    subjects.sort_by_key(|(handle, _)| *handle);
    for (row, (_, creature)) in (0..).zip(subjects) {
        let object = creature.object;
        let subject = candidate_index(candidates, Candidate::Object { object });
        let said: Vec<_> = creature.said(CombatAct::Attack).collect();
        let open: Vec<_> = defenders
            .iter()
            .filter(|(_, defender, walker)| {
                !said.iter().any(|(_, _, other, says)| {
                    **says == CombatSays::Cant && attacked(other, *defender, *walker)
                })
            })
            .collect();
        let destinations: Vec<_> = open
            .iter()
            .map(|(_, defender, walker)| Some((*defender, *walker)))
            .collect();
        let charged = txn.charged(object, &destinations)?;
        // CR 508.1d, 701.15b-d: what the creature must attack. Each distinct
        // goader imposes an attack requirement and a separate requirement to
        // attack a different player. A planeswalker satisfies only the former.
        let goaders = txn.object_designations(txn.current(object)?)?.goaders;
        let goads = goaders.into_iter().flat_map(|goader| {
            let elsewhere = CombatOther::player(BoundPlayer::AllBut(goader));
            [CombatOther::Any, elsewhere]
        });
        let (anyone, directed): (Vec<_>, Vec<_>) = said
            .iter()
            .filter(|(.., says)| **says == CombatSays::Must)
            .map(|(_, _, other, _)| (*other).clone())
            .chain(goads)
            .partition(|other| *other == CombatOther::Any);
        let wants = anyone.len() as u32;
        let mut allowed = vec![];
        let mut charge = 0;
        for ((candidate, defender, walker), charged) in open.into_iter().zip(charged) {
            let candidate = candidate_index(candidates, candidate.clone());
            allowed.push(candidate);
            let met = directed
                .iter()
                .filter(|other| attacked(other, *defender, *walker));
            let wants = met.count() as u32;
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
    live: &[LiveRules],
    candidates: &mut Vec<Candidate<Rules>>,
    problem: &mut Declare,
) -> Result<(), String> {
    let attackers: Vec<_> = txn
        .state
        .rules
        .combat
        .iter()
        .filter(|attack| attack.defender == player)
        .map(|attack| Ruled::read(txn, live, attack.attacker))
        .collect::<Result<_, _>>()?;
    for (row, creature) in (0..).zip(eligible(txn, live, player, false)?) {
        let object = creature.object;
        let subject = candidate_index(candidates, Candidate::Object { object });
        let mut allowed = vec![];
        for attacker in &attackers {
            if txn.can_block(&creature, attacker)? {
                allowed.push(candidate_index(
                    candidates,
                    Candidate::Object {
                        object: attacker.object,
                    },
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
        let extra = creature
            .said(CombatAct::Block)
            .map(|(.., says)| match says {
                CombatSays::More { creatures } => creatures.unwrap_or(u32::MAX),
                _ => 0,
            });
        let capacity = extra.fold(1u32, u32::saturating_add);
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
        let object = Candidate::Object {
            object: attacker.object,
        };
        let Some(candidate) = candidates.iter().position(|c| *c == object) else {
            continue;
        };
        let (least, most) = blocker_count_bounds(txn, &attacker)?;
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
