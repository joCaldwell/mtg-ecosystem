use crate::pay_split::give_part;
use crate::{
    AnyMana, CostPart, ManaPool, PayStep, Shape, Slot, SlotRole, Space, TapPay, TapPayKind,
    TapPayer, TapPick,
};
use mtg_contracts::mana_spend::past_parts;
use mtg_contracts::{Color, ManaCost, Quantity};
use std::collections::{BTreeMap, BTreeSet};

/// Find a legal assignment for mana-payment slots. Each object can cover one
/// slot, even when its colors make it a candidate in several.
pub fn distinct_payment_choices(
    slots: &[Slot],
    minimum: u32,
    desired: u32,
) -> Option<Vec<Vec<u32>>> {
    fn augment(
        index: usize,
        slots: &[Slot],
        owners: &mut BTreeMap<u32, usize>,
        seen: &mut BTreeSet<usize>,
    ) -> bool {
        seen.insert(index)
            && slots[index].allowed.iter().any(|&candidate| {
                if owners
                    .get(&candidate)
                    .copied()
                    .is_none_or(|other| augment(other, slots, owners, seen))
                {
                    owners.insert(candidate, index);
                    true
                } else {
                    false
                }
            })
    }

    let mut owners = BTreeMap::new();
    for (index, slot) in slots.iter().enumerate() {
        for _ in 0..slot.min {
            if !augment(index, slots, &mut owners, &mut BTreeSet::new()) {
                return None;
            }
        }
    }
    for (index, slot) in slots.iter().enumerate() {
        for _ in slot.min..slot.max {
            if owners.len() >= desired as usize
                || !augment(index, slots, &mut owners, &mut BTreeSet::new())
            {
                break;
            }
        }
    }
    if owners.len() < minimum as usize {
        return None;
    }
    let mut picks = vec![vec![]; slots.len()];
    for (object, slot) in owners {
        picks[slot].push(object);
    }
    Some(picks)
}

/// What taps can still pay: the mana due, and how much of its generic can be
/// paid under waterbend (CR 701.67b).
#[derive(Clone)]
struct Due {
    cost: ManaCost,
    waterbend: u32,
}

impl Due {
    /// What was due before the staged taps.
    fn before(cost: &ManaCost, waterbend: Option<u32>, tapped: &[TapPick]) -> Result<Self, String> {
        let mut due = Self {
            cost: cost.clone(),
            waterbend: waterbend.unwrap_or(0),
        };
        for pick in tapped {
            let pay = pick.pay.ok_or("unassigned staged tap")?;
            give_part(&mut due.cost, pay.symbol);
            if pay.via == TapPayKind::Waterbend {
                due.waterbend = due.waterbend.saturating_add(1);
            }
        }
        Ok(due)
    }

    fn take(&mut self, pay: &TapPay) -> Result<(), String> {
        if pay.via == TapPayKind::Waterbend {
            self.waterbend = (self.waterbend.checked_sub(1)).ok_or("no waterbend mana left")?;
        }
        pay.symbol.deduct(&mut self.cost)
    }
}

/// By color, the mana of `pool` that no part of `cost` with a test takes; none
/// when it can't pay those, which no tap does.
fn past_tests(cost: &ManaCost, pool: &ManaPool) -> Option<BTreeMap<Color, Quantity>> {
    let (left, mana) = past_parts(cost.clone(), pool.funds());
    left.parts.is_empty().then_some(mana)
}

/// The pool, and under `any_mana` (CR 609.4b) the only colors that mana of
/// that color must still pay.
type Funds<'a> = (&'a BTreeMap<Color, Quantity>, Option<&'a [Color]>);

// Without a pool every payer must fit. With a pool, taps must cover each
// colour's shortfall and enough units in total; surplus mana pays generic.
// Bound the generic slot by payer count, even for an arbitrarily large X.
fn tap_coverage(due: &Due, payers: &[&TapPayer], pool: Option<Funds<'_>>) -> Option<Vec<Vec<u32>>> {
    let count = payers.len() as u32;
    let minimum = if let Some((pool, _)) = pool {
        let mut missing = due.cost.generic.clone();
        missing.add(&(due.cost.colored.len() as i64).into());
        for n in pool.values() {
            missing.subtract(n);
        }
        if missing > i64::from(count).into() {
            return None;
        }
        missing.to_u32().unwrap_or(0)
    } else {
        count
    };
    let slots = tap_slots(due, payers, pool);
    distinct_payment_choices(&slots, minimum, minimum)
}

/// One slot per color due, in color order, then the generic mana: first what
/// waterbend can pay, then the rest.
fn tap_slots(due: &Due, payers: &[&TapPayer], pool: Option<Funds<'_>>) -> Vec<Slot> {
    let count = payers.len() as u32;
    let slot = |fits: &dyn Fn(&TapPay) -> bool, min, max| Slot {
        role: SlotRole::Choice,
        subject: None,
        repeat: false,
        min,
        max,
        allowed: payers
            .iter()
            .filter(|p| p.pays.iter().any(fits))
            .map(|p| p.candidate)
            .collect(),
    };
    let mut colors = BTreeMap::new();
    for &color in &due.cost.colored {
        *colors.entry(color).or_insert(0u32) += 1;
    }
    let mut slots = Vec::new();
    for (color, max) in colors {
        let min = pool.map_or(0, |(mana, strict)| {
            if strict.is_some_and(|colors| !colors.contains(&color)) {
                return 0;
            }
            max.saturating_sub(
                mana.get(&color)
                    .map_or(0, |n| n.to_u32().unwrap_or(u32::MAX)),
            )
        });
        slots.push(slot(&|pay| pay.symbol == CostPart::Color(color), min, max));
    }
    let generic = due.cost.generic.to_u32().unwrap_or(count).min(count);
    let waterbend = due.waterbend.min(generic);
    if waterbend > 0 {
        let any = |pay: &TapPay| pay.symbol == CostPart::Generic;
        slots.push(slot(&any, 0, waterbend));
    }
    if generic > waterbend {
        let other =
            |pay: &TapPay| pay.symbol == CostPart::Generic && pay.via != TapPayKind::Waterbend;
        slots.push(slot(&other, 0, generic - waterbend));
    }
    slots
}

impl TapPayer {
    /// Retain precisely the edges compatible with the staged set, reopening
    /// every staged symbol. A staged payer replaces its own edge.
    pub fn retain_payable(
        payers: &mut [Self],
        cost: &ManaCost,
        waterbend: Option<u32>,
        tapped: &[TapPick],
    ) -> Result<(), String> {
        let full = Due::before(cost, waterbend, tapped)?;
        let staged = tapped
            .iter()
            .map(|pick| {
                payers
                    .iter()
                    .find(|p| p.candidate == pick.candidate)
                    .cloned()
                    .ok_or("missing staged tap payer")
            })
            .collect::<Result<Vec<_>, _>>()?;
        for payer in payers {
            let others: Vec<_> = staged
                .iter()
                .filter(|p| p.candidate != payer.candidate)
                .collect();
            payer.pays.retain(|pay| {
                let mut due = full.clone();
                due.take(pay).is_ok()
                    && (others.is_empty() || tap_coverage(&due, &others, None).is_some())
            });
        }
        Ok(())
    }
}

impl<S: Space> Shape<S> {
    /// Complete the remaining cost from the pool and the fewest additional
    /// payers. Preserve staged taps and leave new symbols to assign_taps.
    pub fn funding_taps(&self) -> Option<Vec<TapPick>> {
        let Self::Pay {
            cost,
            any_mana,
            pool,
            step:
                PayStep::Produce {
                    tap_payers,
                    tapped,
                    waterbend,
                    ..
                },
            ..
        } = self
        else {
            return None;
        };
        let available: Vec<_> = tap_payers
            .iter()
            .filter(|p| !tapped.iter().any(|t| t.candidate == p.candidate))
            .collect();
        let strict = any_mana.as_ref().map(|_| cost.colored.as_slice());
        let owed = any_mana.as_ref().map_or(cost, |any| &any.owed);
        let payment = tap_coverage(
            &Due::before(owed, *waterbend, &[]).ok()?,
            &available,
            Some((&past_tests(cost, pool)?, strict)),
        )?;
        let mut picks = tapped.clone();
        picks.extend(payment.into_iter().flatten().map(|candidate| TapPick {
            candidate,
            pay: None,
        }));
        (picks.len() > tapped.len()).then_some(picks)
    }

    /// CR 609.4b, 702.51a: with `any_mana`, the most further taps that fit it
    /// together, cards for delve aside. Each then takes one generic off `cost`, whatever it pays.
    pub fn joint_taps(&self) -> Option<Vec<TapPick>> {
        let Self::Pay {
            any_mana: Some(AnyMana { owed, .. }),
            step:
                PayStep::Produce {
                    tap_payers,
                    tapped,
                    waterbend,
                    ..
                },
            ..
        } = self
        else {
            return None;
        };
        let open: Vec<_> = tap_payers
            .iter()
            .filter(|p| !tapped.iter().any(|t| t.candidate == p.candidate))
            .filter(|p| p.pays.iter().all(|pay| pay.via != TapPayKind::Delve))
            .collect();
        let slots = tap_slots(&Due::before(owed, *waterbend, &[]).ok()?, &open, None);
        let picks = distinct_payment_choices(&slots, 0, open.len() as u32)?;
        let colors: BTreeSet<_> = owed.colored.iter().copied().collect();
        let symbols = (colors.into_iter().map(CostPart::Color)).chain([CostPart::Generic; 2]);
        let mut taps = vec![];
        for (symbol, candidates) in symbols.zip(picks) {
            for candidate in candidates {
                let payer = open.iter().find(|p| p.candidate == candidate)?;
                // Waterbend is listed last, so another way to pay goes first.
                let pay = payer.pays.iter().find(|pay| pay.symbol == symbol)?;
                taps.push(TapPick {
                    candidate,
                    pay: Some(*pay),
                });
            }
        }
        Some(taps)
    }

    /// CR 701.67a-b, 702.51a, 702.126a. Fix explicit taps first, then prefer
    /// a complete payment and break ties in answer order by each payer's listed symbols.
    pub fn assign_taps(&self, picks: &[TapPick]) -> Result<Vec<TapPay>, String> {
        let Self::Pay {
            cost,
            any_mana,
            pool,
            step:
                PayStep::Produce {
                    tap_payers,
                    tapped,
                    waterbend,
                    ..
                },
            ..
        } = self
        else {
            return Err("tap payment not offered".into());
        };
        if tap_payers.is_empty() {
            return Err("tap payment not offered".into());
        }
        let owed = any_mana.as_ref().map_or(cost, |any| &any.owed);
        let mut due = Due::before(owed, *waterbend, tapped)?;
        let mut available: BTreeMap<_, _> = tap_payers.iter().map(|p| (p.candidate, p)).collect();
        let mut open = vec![];
        for pick in picks {
            let payer = available
                .remove(&pick.candidate)
                .ok_or("tap payer unavailable or duplicated")?;
            if let Some(pay) = pick.pay {
                if !payer.pays.contains(&pay) {
                    return Err("tap payment symbol not offered".into());
                }
                due.take(&pay)?;
            } else {
                open.push(payer);
            }
        }
        let mana = past_tests(cost, pool);
        let strict = any_mana.as_ref().map(|_| cost.colored.as_slice());
        let funds = mana.as_ref().map(|mana| (mana, strict));
        let mandatory = open.len();
        // Prefer finishing with the chosen payers and pool alone. For a
        // partial selection keep an extension to the other payers possible.
        let complete = if mandatory == 0 || funds.is_none() {
            false
        } else if tap_coverage(&due, &open, funds).is_some() {
            true
        } else {
            open.extend(available.into_values());
            tap_coverage(&due, &open, funds).is_some()
        };
        let mut next = 0;
        picks
            .iter()
            .map(|pick| {
                if let Some(pay) = pick.pay {
                    return Ok(pay);
                }
                let payer = open[next];
                next += 1;
                for &pay in &payer.pays {
                    let mut rest = due.clone();
                    if rest.take(&pay).is_ok()
                        && tap_coverage(&rest, &open[next..mandatory], None).is_some()
                        && (!complete || tap_coverage(&rest, &open[next..], funds).is_some())
                    {
                        due = rest;
                        return Ok(pay);
                    }
                }
                Err("no matching tap payment".into())
            })
            .collect()
    }
}
