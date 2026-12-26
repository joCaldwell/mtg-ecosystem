//! CR 508.1a-d, 509.1a-c, 802.3a, 802.4b: the one reading of the live combat
//! rules, into the question that is answered and checked.
use super::*;
use mtg_contracts::kir::{CombatAct, CombatObstacle, CombatOther, CombatSays, CombatWanted};
use mtg_view::{Declare, DeclareEnd, DeclareExactly, DeclareLimit, DeclarePair, DeclareRow};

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
    /// CR 302.6: it attacks only those a rule lets it attack anyway.
    sick: bool,
    rules: Vec<&'r LiveRules<'a>>,
}

type Said<'r, 'a> = (
    &'r LiveRules<'a>,
    CombatAct,
    &'r CombatOther<BoundPlayer, ObjectId>,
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
        txn: &'a RulesTxn,
        live: &'r [LiveRules<'a>],
        object: ObjectId,
    ) -> Result<Self, String> {
        let rules = txn.combat_rules_on(live, object, None)?;
        Ok(Self {
            object,
            sick: false,
            rules,
        })
    }

    /// What the rules on this creature say of it doing `act`.
    fn said(&self, act: CombatAct) -> impl Iterator<Item = Said<'r, 'a>> {
        said(self.rules.iter().copied()).filter(move |(_, of, ..)| *of == act)
    }

    /// CR 508.1c, 509.1b: how many others must be declared with it.
    fn company(&self, act: CombatAct) -> u32 {
        let others = self.said(act).map(|(.., says)| match says {
            CombatSays::Company { others } => *others,
            _ => 0,
        });
        others.max().unwrap_or(0)
    }

    /// CR 609.4: whether a rule lets it attack whom `whom` takes as though
    /// `without` were absent.
    fn despite(
        &self,
        without: CombatObstacle,
        whom: impl Fn(&CombatOther<BoundPlayer, ObjectId>) -> bool,
    ) -> bool {
        self.said(CombatAct::Attack).any(|(_, _, other, says)| {
            matches!(says, CombatSays::Despite { obstacle } if *obstacle == without) && whom(other)
        })
    }

    /// CR 609.4: only the stated evasion ability is disregarded for this pair.
    pub(crate) fn can_ignore(
        &self,
        txn: &RulesTxn,
        obstacle: CombatObstacle,
        attacker: ObjectId,
    ) -> Result<bool, String> {
        for (live, _, other, says) in self.said(CombatAct::Block) {
            if *says == (CombatSays::Despite { obstacle })
                && involves(txn, live, (self.object, CombatAct::Block), other, attacker)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn ignores_walk(&self, walk: KeywordAbility) -> bool {
        self.said(CombatAct::BeBlocked).any(|(_,_,_,says)| {
            matches!(says, CombatSays::Despite {obstacle:CombatObstacle::Landwalk{keyword}} if walk.counts_as(*keyword))
        })
    }

    fn banned(&self, act: CombatAct) -> bool {
        let rules = self.rules.iter().flat_map(|live| &live.rules);
        rules.into_iter().any(|rule| rule.banned() == Some(act))
    }
}

fn eligible<'r, 'a>(
    txn: &'a RulesTxn,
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
            || attacking && object.tapped
            || !object.present_on_battlefield()
            || !txn
                .structural_characteristics(object.id)?
                .has_type(CardKind::Creature)
        {
            continue;
        }
        let mut creature = Ruled::read(txn, live, object.id)?;
        if creature.banned(act)
            || object.tapped && !creature.can_ignore(txn, CombatObstacle::Tapped, object.id)?
        {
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
            // CR 302.6, 609.4, 702.3b, 702.10b.
            let sick = !object.attack_ready && !keywords.contains(&KeywordAbility::Haste);
            if sick && !creature.despite(CombatObstacle::SummoningSickness, |_| true)
                || keywords.contains(&KeywordAbility::Defender)
                    && !creature.despite(CombatObstacle::Defender, |_| true)
            {
                continue;
            }
            creature.sick = sick;
        } else if txn
            .current_keywords(object.id)?
            .contains(&KeywordAbility::Decayed)
        {
            // CR 702.147a: decayed forbids declaring this creature as a blocker.
            continue;
        } else if ability_layers::suspected_cant_block(txn, object.id)? {
            continue;
        }
        creatures.push(creature);
    }
    Ok(creatures)
}

/// CR 509.1b-c: whether a rule on `affected` speaks of the pair it makes with
/// the creature `counterpart`.
fn involves(
    txn: &RulesTxn,
    live: &LiveRules,
    (affected, act): (ObjectId, CombatAct),
    other: &CombatOther<BoundPlayer, ObjectId>,
    counterpart: ObjectId,
) -> Result<bool, String> {
    Ok(match other {
        CombatOther::Any => true,
        // CR 509.1b: `Recipient` is the creature the rule affects.
        CombatOther::Creatures { filter, except } => {
            let holder = live.holder.clone().affecting(affected);
            txn.holder_matches(filter, holder, counterpart)? != *except
        }
        CombatOther::Creature { object } => *object == counterpart,
        // CR 509.1a: the defending player controls the blocker.
        CombatOther::Defender { .. } => {
            let mut players = vec![];
            for object in [affected, counterpart] {
                players.push(txn.current(object)?.controller);
            }
            attacked(
                other,
                players[usize::from(act == CombatAct::BeBlocked)],
                false,
            )
        }
    })
}

fn block_rules_permit(txn: &RulesTxn, blocker: &Ruled, attacker: &Ruled) -> Result<bool, String> {
    for (affected, act, counterpart) in [
        (attacker, CombatAct::BeBlocked, blocker.object),
        (blocker, CombatAct::Block, attacker.object),
    ] {
        for (live, _, other, says) in affected.said(act) {
            if *says == CombatSays::Cant
                && involves(txn, live, (affected.object, act), other, counterpart)?
            {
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

/// CR 508.1c-d, 509.1b, 802.3a, 802.4b: the limits on one player's
/// declaration and the requirements of it as a whole, those on the same
/// candidates as one. Attacks at each other living player the rule names,
/// and at the planeswalkers it names of theirs, are counted apart. A rule
/// naming the declaring player counts nothing. `said` is of any creature
/// the player could declare, as each affects all or none of them
/// (`kir::validate_combat_rule`).
fn limits<'r, 'a: 'r>(
    txn: &RulesTxn,
    said: impl Iterator<Item = Said<'r, 'a>>,
    player: PlayerId,
    candidates: &[Candidate<Rules>],
) -> Result<Vec<DeclareLimit>, String> {
    let mut limits = BTreeMap::<Option<Vec<u32>>, (Option<u32>, u32)>::new();
    for (_, _, other, says) in said {
        let CombatSays::Together { most, wanted } = says else {
            continue;
        };
        let mut counted = vec![];
        if *other == CombatOther::Any {
            counted.push(None);
        } else {
            let mut each = BTreeMap::<PlayerId, Vec<u32>>::new();
            for (index, candidate) in (0..).zip(candidates) {
                // A creature able to attack is a candidate as well.
                let (defender, walker) = match candidate {
                    Candidate::Player { player } => (*player, false),
                    Candidate::Object { object } => (txn.current(*object)?.controller, true),
                    _ => continue,
                };
                if defender != player && attacked(other, defender, walker) {
                    each.entry(defender).or_default().push(index);
                }
            }
            counted.extend(each.into_values().map(Some));
        }
        for at in counted {
            let (greatest, wants) = limits.entry(at).or_default();
            if let Some(most) = most {
                fold(greatest, *most);
            }
            *wants += u32::from(*wanted);
        }
    }
    let limits = limits.into_iter();
    Ok(limits
        .map(|(candidates, (most, wants))| DeclareLimit {
            subjects: vec![],
            candidates,
            most,
            wants,
        })
        .collect())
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
        prices: vec![],
        ends: vec![],
        limits: vec![],
        default: None,
    };
    let reason = match act {
        Declaration::Attack => {
            attacks(txn, player, &live, &mut candidates, &mut problem)?;
            Reason::Attackers
        }
        Declaration::Block => {
            blocks(txn, player, &live, &mut candidates, &mut problem)?;
            Reason::Blockers
        }
    };
    offer_best_attacks(&mut problem);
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
    for (row, (_, creature)) in (0..).zip(&subjects) {
        let object = creature.object;
        let subject = candidate_index(candidates, Candidate::Object { object });
        let said: Vec<_> = creature.said(CombatAct::Attack).collect();
        let open: Vec<_> = defenders
            .iter()
            .filter(|(_, defender, walker)| {
                let at = |other: &_| attacked(other, *defender, *walker);
                !said
                    .iter()
                    .any(|(_, _, other, says)| **says == CombatSays::Cant && at(other))
                    && (!creature.sick || creature.despite(CombatObstacle::SummoningSickness, at))
            })
            .collect();
        let destinations: Vec<_> = open
            .iter()
            .map(|(_, defender, walker)| Some((*defender, *walker)))
            .collect();
        let prices = txn.declaration_prices(object, &destinations)?;
        // CR 508.1d, 701.15b-d: what the creature must attack. Each distinct
        // goader imposes an attack requirement and a separate requirement to
        // attack a different player. A planeswalker satisfies only the former.
        let marks = txn.effective_marks(txn.current(object)?)?;
        let goads = marks.givers(MarkName::Goaded).flat_map(|goader| {
            let elsewhere = CombatOther::player(BoundPlayer::AllBut(goader));
            [CombatOther::Any, elsewhere]
        });
        let (anyone, directed): (Vec<_>, Vec<_>) = said
            .iter()
            .filter(|(.., says)| matches!(says, CombatSays::Must { .. }))
            .map(|(_, _, other, _)| (*other).clone())
            .chain(goads)
            .partition(|other| *other == CombatOther::Any);
        let wants = anyone.len() as u32;
        let mut allowed = vec![];
        let mut charge = 0;
        for ((candidate, defender, walker), price) in open.into_iter().zip(prices) {
            let candidate = candidate_index(candidates, candidate.clone());
            allowed.push(candidate);
            let met = directed
                .iter()
                .filter(|other| attacked(other, *defender, *walker));
            let wants = met.count() as u32;
            let charged = !price.is_free();
            if charged {
                charge += 1;
                problem
                    .prices
                    .push(declaration_cost::charge(price, row, charge));
            }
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
            others: creature.company(CombatAct::Attack),
        });
    }
    if let Some((_, creature)) = subjects.first() {
        problem.limits = limits(txn, creature.said(CombatAct::Attack), player, candidates)?;
    }
    Ok(())
}

/// CR 508.1d: when each creature stands alone, one with a free attack is
/// never legal at a defender that obeys fewer requirements.
fn offer_best_attacks(problem: &mut Declare) {
    let joint = !problem.limits.is_empty() || problem.rows.iter().any(|r| r.others > 0);
    if joint || problem.act != Declaration::Attack || problem.pairs.iter().all(|p| p.wants == 0) {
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
    let blockers = eligible(txn, live, player, false)?;
    for (row, creature) in (0..).zip(&blockers) {
        let object = creature.object;
        let subject = candidate_index(candidates, Candidate::Object { object });
        let mut allowed = vec![];
        // CR 509.1c-d: a creature blocking several attackers pays once.
        let price = txn.declaration_prices(object, &[None])?.pop();
        let price = price.filter(|price| !price.is_free());
        let charge = u32::from(price.is_some());
        for attacker in &attackers {
            if !txn.can_block(creature, attacker)? {
                continue;
            }
            let candidate = candidate_index(
                candidates,
                Candidate::Object {
                    object: attacker.object,
                },
            );
            allowed.push(candidate);
            let wants = pair_wants(txn, creature, attacker)?;
            if wants > 0 || charge > 0 {
                problem.pairs.push(DeclarePair {
                    row,
                    candidate,
                    wants,
                    charge,
                });
            }
        }
        problem.prices.extend(
            price
                .filter(|_| !allowed.is_empty())
                .map(|price| declaration_cost::charge(price, row, charge)),
        );
        // CR 509.1a: additional allowances stack, and unlimited capacity
        // overrides the default and every additive allowance.
        let extra = creature
            .said(CombatAct::Block)
            .map(|(.., says)| match says {
                CombatSays::More { creatures } => creatures.unwrap_or(u32::MAX),
                _ => 0,
            });
        let capacity = extra.fold(1u32, u32::saturating_add);
        // CR 509.1c: "blocks if able" is obeyed by any block.
        let wants = creature
            .said(CombatAct::Block)
            .filter(|(_, _, other, says)| {
                matches!(says, CombatSays::Must { .. }) && **other == CombatOther::Any
            })
            .count() as u32;
        problem.rows.push(DeclareRow {
            subject,
            most: capacity.min(allowed.len().max(1) as u32),
            allowed,
            wants,
            others: creature.company(CombatAct::Block),
        });
    }
    if let Some(creature) = blockers.first() {
        problem.limits = limits(txn, creature.said(CombatAct::Block), player, candidates)?;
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
        // CR 509.1c: "must be blocked if able", and by exactly so many.
        let mut wants = 0;
        let mut exactly = BTreeMap::<u32, u32>::new();
        for (live, _, other, says) in attacker.said(CombatAct::BeBlocked) {
            match says {
                CombatSays::Must {
                    wanted: CombatWanted::One,
                } if *other == CombatOther::Any => wants += 1,
                CombatSays::Must {
                    wanted: CombatWanted::One,
                } => {
                    let mut subjects = vec![];
                    for (row, blocker) in problem.rows.iter().zip(&blockers) {
                        if row.allowed.contains(&(candidate as u32))
                            && involves(
                                txn,
                                live,
                                (attacker.object, CombatAct::BeBlocked),
                                other,
                                blocker.object,
                            )?
                        {
                            subjects.push(row.subject);
                        }
                    }
                    if !subjects.is_empty() {
                        problem.limits.push(DeclareLimit {
                            subjects,
                            candidates: Some(vec![candidate as u32]),
                            most: None,
                            wants: 1,
                        });
                    }
                }
                CombatSays::Must {
                    wanted: CombatWanted::AtLeast { creatures },
                } => {
                    for count in *creatures..=blockers.len() as u32 {
                        *exactly.entry(count).or_default() += 1;
                    }
                }
                CombatSays::Must {
                    wanted: CombatWanted::Exactly { creatures },
                } => *exactly.entry(*creatures).or_default() += 1,
                _ => {}
            }
        }
        if least > 1 || most.is_some() || wants > 0 || !exactly.is_empty() {
            problem.ends.push(DeclareEnd {
                candidate: candidate as u32,
                least,
                most,
                wants,
                exactly: exactly
                    .into_iter()
                    .map(|(count, wants)| DeclareExactly { count, wants })
                    .collect(),
            });
        }
    }
    Ok(())
}

/// CR 509.1c: how many requirements `blocker` obeys by blocking `attacker`:
/// its own to block that creature, and the attacker's that each creature
/// able to block it does.
fn pair_wants(txn: &RulesTxn, blocker: &Ruled, attacker: &Ruled) -> Result<u32, String> {
    let mut wants = 0;
    for (.., other, says) in blocker.said(CombatAct::Block) {
        let named = matches!(other, CombatOther::Creature { object } if *object == attacker.object);
        wants += u32::from(named && matches!(says, CombatSays::Must { .. }));
    }
    let every = CombatSays::Must {
        wanted: CombatWanted::Every,
    };
    for (live, _, other, says) in attacker.said(CombatAct::BeBlocked) {
        if *says == every
            && involves(
                txn,
                live,
                (attacker.object, CombatAct::BeBlocked),
                other,
                blocker.object,
            )?
        {
            wants += 1;
        }
    }
    Ok(wants)
}
