//! Static membership, devotion and pre-entry readers (`static_members`).
use mtg_contracts::kir::{Atom, Cond, PlayerExpr, Pred, Ref, SetExpr, ZoneExpr};
use mtg_contracts::{Color, Quantity};

use crate::engine::ability_layers::Maker;
use crate::engine::described::Named;
use crate::engine::triggers::SharedValues;
use crate::engine::{AttachmentHost, Binder, Object, ObjectId, PlayerId, RulesTxn, Zone};
use crate::query::CharacteristicsFacts;

use super::{Holder, ReadAt};

/// What the quantifiers around a read name.
pub(in crate::engine) type Bound<'a> = &'a [(u32, Named)];

impl RulesTxn {
    /// CR 614.12: counts read the prior zone occupancy. In particular the
    /// entrant does not yet add its mana symbols to devotion (THB Release Notes).
    /// https://magic.wizards.com/en/news/feature/theros-beyond-death-release-notes-2020-01-10
    #[inline]
    pub(in crate::engine::effects) fn objects_for_static_counts(
        &self,
    ) -> impl Iterator<Item = &Object> {
        objects_for_static_counts(self)
    }

    /// The public objects of `set` as a static ability of `source` counts
    /// them at `at`. A failed layer read is an error, never a smaller count.
    #[inline]
    pub(in crate::engine) fn static_members<'a>(
        &'a self,
        source: Maker<'a>,
        set: &SetExpr,
        at: ReadAt<'a>,
        bound: Bound<'_>,
    ) -> Result<Vec<&'a Object>, String> {
        static_members(self, source, set, at, bound)
    }

    /// CR 607.2a: those of the exiled `cards` that `filter` describes, as
    /// [`Self::static_members`] reads them.
    pub(in crate::engine) fn static_linked<'a>(
        &'a self,
        source: Maker<'a>,
        cards: &[ObjectId],
        filter: &Pred,
        at: ReadAt<'a>,
        bound: Bound<'_>,
    ) -> Result<Vec<&'a Object>, String> {
        if cards.is_empty() {
            return Ok(vec![]);
        }
        let set = SetExpr::Matching {
            zone: ZoneExpr::Exile,
            filter: filter.clone(),
        };
        let mut members = static_members(self, source, &set, at, bound)?;
        members.retain(|row| cards.contains(&row.id));
        Ok(members)
    }

    /// CR 700.5, 700.5a: the mana symbols of `colors` among the mana costs
    /// of the permanents `player` controls; a hybrid symbol contributes at
    /// most one.
    #[inline]
    pub(in crate::engine) fn devotion(
        &self,
        player: PlayerId,
        colors: &[Color],
    ) -> Result<Quantity, String> {
        devotion(self, player, colors)
    }

    /// CR 614.12: whether an entry condition holds against the battlefield
    /// before `entrant` enters.
    #[inline]
    pub(in crate::engine) fn entry_condition(
        &self,
        entrant: &Object,
        condition: &Cond,
    ) -> Result<bool, String> {
        entry_condition(self, entrant, condition)
    }

    /// CR 707.5, 614.12: the permanents matching `filter` on the
    /// battlefield before `entrant` enters, which it may enter as a copy of.
    #[inline]
    pub(in crate::engine) fn entry_candidates(
        &self,
        entrant: &Object,
        filter: &Pred,
    ) -> Result<Vec<ObjectId>, String> {
        entry_candidates(self, entrant, filter)
    }

    /// CR 604.1, 611.3a: whether a static ability's condition holds at `at`.
    #[inline]
    pub(in crate::engine) fn static_condition(
        &self,
        source: Maker<'_>,
        condition: &Cond,
        at: ReadAt<'_>,
    ) -> Result<bool, String> {
        static_condition(self, source, condition, at)
    }
}

fn objects_for_static_counts(txn: &RulesTxn) -> impl Iterator<Item = &Object> {
    let entry = txn.prospective_entry.as_ref();
    txn.state
        .rules
        .objects
        .values()
        .filter(move |object| entry.is_none_or(|entry| entry.entrant != object.id))
        .chain(entry.and_then(|entry| entry.previous.as_ref()))
}

fn static_members<'a>(
    txn: &'a RulesTxn,
    source: Maker<'a>,
    set: &SetExpr,
    at: ReadAt<'a>,
    bound: Bound<'_>,
) -> Result<Vec<&'a Object>, String> {
    let (zone, filter) = match set {
        SetExpr::One {
            object: Ref::Source,
        } => return Ok(source.object().into_iter().collect()),
        SetExpr::Matching { zone, filter } => (zone, filter),
        _ => return Err("static ability's set has no reader".into()),
    };
    let named = |player: &PlayerExpr| match player {
        PlayerExpr::Is {
            who: Ref::BoundVar { id },
        } => bound.iter().rev().find_map(|(var, named)| match named {
            Named::Player(player) if var == id => Some(*player),
            _ => None,
        }),
        _ => None,
    };
    let is = |of: &PlayerExpr, player: PlayerId| match named(of) {
        Some(one) => one == player,
        None => txn.static_player(of, txn.seats(source), player),
    };
    // CR 611.3a: the permanent a change is read for, or the host.
    let thing = |object: &Ref| match object {
        Ref::Source => source.id(),
        Ref::AttachedTo => source
            .object()?
            .attached_to
            .and_then(AttachmentHost::object),
        Ref::BoundVar { id } => bound.iter().rev().find_map(|(var, named)| match named {
            Named::Object(object) if var == id => Some(*object),
            _ => None,
        }),
        _ => None,
    };
    // "An opponent controls": each opponent is asked in turn.
    let (mut controllers, mut others, mut shared) = (vec![], vec![], vec![]);
    let attached = filter.0.iter().find_map(|a| match a {
        Atom::Attached { to } => Some(to),
        _ => None,
    });
    let mut filter = std::borrow::Cow::Borrowed(filter);
    if attached.is_some() {
        filter
            .to_mut()
            .0
            .retain(|a| !matches!(a, Atom::Attached { .. }));
    }
    let reads_bound = |atom: &Atom| match atom {
        Atom::ControlledBy { player } => named(player).is_some(),
        Atom::IsNot { object }
        | Atom::SharesValue {
            set: SetExpr::One { object },
            ..
        } => thing(object).is_some(),
        _ => false,
    };
    if filter.0.iter().any(reads_bound) {
        for atom in &filter.0 {
            match atom {
                Atom::ControlledBy { player } => controllers.extend(named(player)),
                Atom::IsNot { object } => others.extend(thing(object)),
                Atom::SharesValue {
                    characteristic,
                    set: SetExpr::One { object },
                } if let Some(one) = thing(object) => {
                    let facts =
                        txn.facts_at(at, txn.current(one)?, characteristic.needs(), None)?;
                    let values = facts.into_characteristics();
                    shared.push((
                        *characteristic,
                        SharedValues::of_characteristics(
                            *characteristic,
                            std::iter::once(&*values),
                        ),
                    ));
                }
                _ => {}
            }
        }
        filter.to_mut().0.retain(|atom| !reads_bound(atom));
    }
    let mut members = vec![];
    for target in txn.objects_for_static_counts() {
        let there = match (zone, target.zone) {
            (ZoneExpr::Battlefield, _) => target.present_on_battlefield(),
            (ZoneExpr::Graveyards, Zone::Graveyard { .. }) => true,
            // CR 406.3a: only its owner is known of a card exiled face down.
            (ZoneExpr::Exile, Zone::Exile) => {
                target.exiled_face_down.is_none() || shared.is_empty() && filter.asks_public()
            }
            (ZoneExpr::Graveyard { of }, Zone::Graveyard { owner })
            | (ZoneExpr::Hand { of }, Zone::Hand { owner }) => is(of, owner),
            _ => false,
        };
        // CR 108.2, 111.7: a token is no card.
        if !there
            || target.zone != Zone::Battlefield
                && txn.state.rules.tokens.contains_key(&target.id.card)
            || controllers.iter().any(|one| *one != target.controller)
            || others.contains(&target.id)
        {
            continue;
        }
        // CR 303.4: test the actual object host at the same layer as
        // the count. A player or an absent host fails the object test.
        if let Some(to) = attached {
            let Some(id) = target.attached_to.and_then(AttachmentHost::object) else {
                continue;
            };
            let Ok(host) = txn.current(id) else { continue };
            if !txn.described_at(to, Holder::of(txn, source), host, at, None)? {
                continue;
            }
        }
        if filter.is_empty()
            || txn.described_at(&filter, Holder::of(txn, source), target, at, None)?
        {
            let mut alike = true;
            for (what, values) in &shared {
                let facts = txn.facts_at(at, target, what.needs(), None)?;
                let own = facts.into_characteristics();
                alike &= values.shared_by(&CharacteristicsFacts(&own));
            }
            if alike {
                members.push(target);
            }
        }
    }
    Ok(members)
}

fn devotion(txn: &RulesTxn, player: PlayerId, colors: &[Color]) -> Result<Quantity, String> {
    let mut count = Quantity::zero();
    for permanent in txn
        .objects_for_static_counts()
        .filter(|p| p.present_on_battlefield() && p.controller == player)
    {
        let c = &txn.copiable_definition(permanent.id)?.characteristics;
        count.add(&(c.devotion_symbols(colors) as i64).into());
    }
    Ok(count)
}

fn entry_condition(txn: &RulesTxn, entrant: &Object, condition: &Cond) -> Result<bool, String> {
    txn.evaluate_condition(&Binder::entering(entrant, None), condition)
}

fn entry_candidates(
    txn: &RulesTxn,
    entrant: &Object,
    filter: &Pred,
) -> Result<Vec<ObjectId>, String> {
    let mut candidates = vec![];
    for target in txn
        .state
        .rules
        .objects
        .values()
        .filter(|target| target.present_on_battlefield() && target.id.card != entrant.id.card)
    {
        let at = ReadAt::Now;
        if txn.described_at(filter, Holder::of(txn, entrant.into()), target, at, None)? {
            candidates.push(target.id);
        }
    }
    Ok(candidates)
}

fn static_condition(
    txn: &RulesTxn,
    source: Maker<'_>,
    condition: &Cond,
    at: ReadAt<'_>,
) -> Result<bool, String> {
    txn.evaluate_condition(&Binder::holding(source, at), condition)
}
