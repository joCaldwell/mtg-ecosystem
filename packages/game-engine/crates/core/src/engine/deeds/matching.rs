//! Whether a description of an event sees what happened: the one matcher, for
//! triggers as they are found, for the causes of an additional trigger
//! (CR 603.2d) and for a restored trigger.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::{self, PlayerView, Tri, player_in};
use mtg_contracts::kir::{
    AbilitySort, Atom, AttackDefenderTest, AttackPlayerTest, Cmp, CounterPick, DamageDealer,
    Detail, EventCause, EventGroupBy, Happening, HistoryZone, Much, Place, Pred, Ref, TargetKind,
};
use mtg_view::Candidate;
use triggers::{Frozen, cast_as_holds, cast_facts, holds, names, spell_facts_hold};

/// Who reads an event, and from when.
pub(in crate::engine) struct Reader<'a> {
    /// The game whose abilities see it, just before or just after it.
    pub(in crate::engine) game: &'a RulesTxn,
    pub(in crate::engine) players: PlayerView,
    /// Whose turn it is.
    pub(in crate::engine) turn: Option<PlayerId>,
    /// CR 800.4a: read again later. The frozen facts are the object's at the
    /// event, when its controller was in the game; what else a description
    /// compares them with can have changed since.
    pub(in crate::engine) restored: bool,
    /// The object a reference names, for a thing being matched.
    pub(in crate::engine) identity: &'a dyn Fn(&Ref, ObjectId) -> Option<ObjectId>,
}

impl Reader<'_> {
    /// CR 603.2: whether `one` describes `deed`.
    pub(in crate::engine) fn sees(&self, one: &Happening, deed: &Deed) -> bool {
        deed.is(one.act)
            && self.in_turn(one)
            && self.who(one, deed)
            && self.whom(one, deed)
            && self.zones(one, deed)
            && self.much(one, deed)
            && self.detail(one, deed)
            && self.by(one, deed)
            && self.what(one, deed)
            && self.other(one, deed)
    }

    /// [`Self::sees`], with only what `one` asked of it kept.
    pub(in crate::engine) fn pick(
        &self,
        one: &Happening,
        deed: &Deed,
    ) -> Result<Option<Deed>, String> {
        if !self.sees(one, deed) {
            return Ok(None);
        }
        let mut kept = deed.clone();
        let asks_other = one.other.thing.is_some();
        match &mut kept.proof {
            Proof::Opposed(_) if !asks_other => kept.proof = Proof::None,
            Proof::Hit { .. } if !asks_other => kept.other = None,
            Proof::Counters { ordinal, .. } if one.counters().is_some_and(|(_, each)| each) => {
                *ordinal = Some(0);
                kept.much = Some(1.into());
            }
            Proof::Cast(cast) if one.thing().reads_targets() => {
                let facts = self.game.present_targets(cast);
                let facts = facts.map(|object| self.game.object_before(object.id));
                let facts = facts.collect::<Result<_, _>>()?;
                cast.target_facts = facts;
            }
            Proof::Target { spell, .. }
                if !matches!(&one.by, Some(EventCause::Targeting { spell: asked, .. })
                    if !asked.is_empty()) =>
            {
                *spell = None;
            }
            _ => {}
        }
        Ok(Some(kept))
    }

    /// CR 102.1, 500.1: "during your turn", or an opponent's. With no active
    /// player (CR 800.4j) neither holds: one who has left is no one's
    /// opponent.
    fn in_turn(&self, one: &Happening) -> bool {
        one.in_turn_of().is_none_or(|who| {
            self.turn
                .is_some_and(|turn| player_in(who, Some(turn), self.players))
        })
    }

    fn who(&self, one: &Happening, deed: &Deed) -> bool {
        let Some(who) = &one.who else {
            return true;
        };
        match &deed.proof {
            // CR 122.6: who puts them, one or several.
            Proof::Counters { change, .. } => {
                (change.placed_by.iter()).any(|player| player_in(who, Some(*player), self.players))
            }
            _ => player_in(who, deed.who, self.players),
        }
    }

    fn whom(&self, one: &Happening, deed: &Deed) -> bool {
        let whom = one.other.player.as_ref();
        let both = match one.act {
            EventAct::BecomesTarget | EventAct::DamagePrevented => {
                whom.is_some() == deed.whom.is_some()
            }
            EventAct::GainsMark => one.what.is_some() == deed.what.is_some(),
            _ => true,
        };
        both && whom.is_none_or(|who| {
            deed.whom
                .is_some_and(|player| player_in(who, Some(player), self.players))
        }) && match (&one.other.attacked, &deed.proof) {
            (Some(test), Proof::Attack { defender, .. }) => self.attacked(test, defender),
            _ => true,
        }
    }

    fn attacked(&self, test: &AttackDefenderTest, defender: &AttackDestination) -> bool {
        match defender {
            AttackDestination::Player {
                player,
                most_life,
                marks,
            } => match &test.player {
                Some(AttackPlayerTest::Player { who }) => who.marked().map_or_else(
                    || player_in(who, Some(*player), self.players),
                    |name| marks.has(name),
                ),
                Some(AttackPlayerTest::MostLife) => *most_life,
                None => false,
            },
            AttackDestination::Planeswalker { controller, .. } => {
                (test.planeswalker_controller.as_ref())
                    .is_some_and(|who| player_in(who, Some(*controller), self.players))
            }
        }
    }

    /// CR 400.7, 603.6a: the move's own origin and destination, even for a
    /// face-down entry from exile. A permanent cast from a graveyard enters
    /// from the stack. What leaves the game goes to no zone (CR 800.4a).
    fn zones(&self, one: &Happening, deed: &Deed) -> bool {
        let is = |zone, at: Option<Zone>| match (zone, deed.who) {
            (HistoryZone::TheirHand, Some(who)) => at == Some(Zone::Hand { owner: who }),
            _ => history_query::zone_matches(zone, at, self.players.you),
        };
        let from = || match &deed.proof {
            Proof::Cast(cast) => Some(cast.cast_from),
            // CR 602.2b: as it was announced.
            Proof::Activation(_) => deed.other.as_ref().map(Thing::zone),
            _ => deed.change().map(|change| change.from),
        };
        (one.from
            .is_none_or(|zone| from().is_some() && is(zone, from())))
            && (one.not_from).is_none_or(|zone| from().is_some() && !is(zone, from()))
            && one.to.is_none_or(|zone| {
                deed.change()
                    .is_some_and(|change| is(zone, Some(change.destination)))
            })
    }

    fn much(&self, one: &Happening, deed: &Deed) -> bool {
        match (one.much, &deed.proof) {
            (Some(Much::Reaches { count }), Proof::Counters { change, .. }) => {
                change.crosses(count, one.act == EventAct::CountersPut)
            }
            // CR 700.14.
            (Some(Much::Reaches { count }), Proof::Cast(cast)) => {
                (self.game.state.rules.history).expended(cast.stack_id, count)
            }
            // CR 120.9: that much at once, of a group in all.
            (Some(Much::Is { cmp, count }), Proof::Hit { .. } | Proof::Damaged(_)) => {
                one.together.is_some() || comes_to(deed, cmp, count)
            }
            // Read with the creatures it counts.
            _ => true,
        }
    }

    fn detail(&self, one: &Happening, deed: &Deed) -> bool {
        match (&deed.proof, &one.detail) {
            // CR 506.5, 506.6, 702.149a.
            (
                Proof::Attack {
                    alone,
                    alone_there,
                    outpowered,
                    ..
                },
                _,
            ) => {
                let asked = one.attack();
                let alone = match one.other.attacked {
                    Some(_) => *alone_there,
                    None => *alone,
                };
                (!asked.alone || alone) && (!asked.outranked || *outpowered)
            }
            // CR 106.12a: a settled production includes the type the event
            // names, whatever its amount.
            (Proof::Mana(production), _) => {
                let (produced, any_ability) = one.production();
                (any_ability || production.tapped())
                    && produced.is_none_or(|kind| {
                        kind.among(production.units.iter().map(|unit| unit.kind.color))
                    })
            }
            (Proof::Hit { kind, .. }, _) => {
                let zone = deed.what.as_ref().map(Thing::zone);
                one.damage_kind().admits(*kind == DamageKind::Combat)
                    && match one.dealer() {
                        DamageDealer::Permanent => zone == Some(Zone::Battlefield),
                        DamageDealer::Spell => zone == Some(Zone::Stack),
                        DamageDealer::Source => true,
                    }
            }
            (Proof::Damaged(kind), _) => one.damage_kind().admits(*kind == DamageKind::Combat),
            (Proof::Counters { change, .. }, Some(Detail::Counter { which, .. })) => {
                which.named().is_none_or(|kind| change.counter == *kind)
            }
            (Proof::Discard { cycled, .. }, _) => *cycled || !one.cycled(),
            (Proof::Activation(activation), Some(Detail::Ability { sort })) => match sort {
                AbilitySort::NotMana => !activation.mana,
                AbilitySort::Loyalty => activation.loyalty,
                AbilitySort::Keyword(family) => {
                    (activation.keyword).is_some_and(|keyword| keyword.counts_as(*family))
                }
            },
            (Proof::Mark(mark), Some(Detail::Mark { name, is })) => mark.gained(*name, is.as_ref()),
            (Proof::Step { turn, .. }, Some(Detail::Step { step })) => {
                triggers::step_begins(*step, turn)
            }
            (Proof::Turned(turned), Some(Detail::Turned { to })) => turned == to,
            // CR 603.11, 607.2a: only the object the static applied to.
            (Proof::Link(applied), Some(Detail::Link { ability })) => {
                applied == ability
                    && (deed.subject())
                        .is_some_and(|id| (self.identity)(&Ref::Source, id) == Some(id))
            }
            // CR 702.122b: the paid ability; its source is the other thing.
            (
                proof,
                Some(Detail::Tap {
                    paid: Some(paid), ..
                }),
            ) => {
                matches!(proof, Proof::Payment(payment) if payment.keyword == *paid)
            }
            // Read with the creatures it counts.
            (Proof::Declaration { .. }, _) => true,
            (_, detail) => detail.is_none(),
        }
    }

    fn by(&self, one: &Happening, deed: &Deed) -> bool {
        match (&one.by, &deed.proof) {
            (None, _) => true,
            (Some(EventCause::Controlled { by }), Proof::Discard { cause, .. }) => {
                player_in(by, *cause, self.players)
            }
            // The spell's filter names no object.
            (
                Some(EventCause::Targeting { kind, spell: asked }),
                Proof::Target { is_spell, spell },
            ) => {
                kind.matches(*is_spell)
                    && (asked.is_empty()
                        || (spell.as_deref())
                            .is_some_and(|spell| self.facts_hold(asked, spell, &|_, _| None)))
            }
            (Some(EventCause::During { act, by }), Proof::During(done)) => {
                done.action == *act && self.holds(by, &done.by)
            }
            _ => false,
        }
    }

    fn what(&self, one: &Happening, deed: &Deed) -> bool {
        let pred = one.thing();
        match (&deed.proof, &deed.what) {
            (Proof::Cast(cast), Some(Thing::Seen(spell))) if one.act == EventAct::Casts => {
                self.casts(pred, deed, cast, spell)
            }
            // CR 603.2c, 707.10: on its characteristics as it was put onto the
            // stack, its mana value counting the copied X (CR 202.3e).
            (Proof::Copy(_), Some(Thing::Seen(spell))) => {
                let value = spell.characteristics.stack_mana_value(deed.x.as_ref());
                spell_facts_hold(
                    pred,
                    cast_facts(self.game, spell, true, self.live(spell)),
                    Some(&value),
                    self.players,
                    &|of: &Ref| (self.identity)(of, spell.object),
                    &|_| None,
                )
            }
            (Proof::Declaration { .. }, _) => self.counted(one, deed).is_some(),
            // CR 109.2, 702.62a: a permanent filter never sees an exiled card.
            // A threshold on the source observes its own incarnation.
            (Proof::Counters { .. }, Some(holder)) => {
                (holder.zone() == Zone::Battlefield
                    || one.reaches().is_some() && *pred == Pred::source())
                    && self.thing(pred, holder)
            }
            (_, Some(what)) => {
                // CR 702.26b: a phased-out permanent is treated as though it
                // doesn't exist.
                (what.facts()).is_none_or(|facts| facts.phased_out.is_none())
                    && (!one.act.row().stands
                        || what.zone() == Zone::Battlefield
                        // What dealt damage is where its description says.
                        || one.act == EventAct::DealsDamage)
                    && self.thing(pred, what)
            }
            (_, None) => pred.is_empty(),
        }
    }

    fn other(&self, one: &Happening, deed: &Deed) -> bool {
        let Some(pred) = &one.other.thing else {
            return true;
        };
        match (&deed.proof, one.much) {
            // CR 509.3e.
            (Proof::Opposed(others), Some(Much::Is { count, .. })) => {
                let matching = others.iter().filter(|other| self.holds(pred, other));
                matching.count() >= count as usize
            }
            _ => (deed.other.as_ref()).is_some_and(|other| self.thing(pred, other)),
        }
    }

    fn live(&self, facts: &ObjectBefore) -> bool {
        self.restored || self.game.is_live(facts.controller)
    }

    fn thing(&self, pred: &Pred, thing: &Thing) -> bool {
        match thing {
            Thing::Seen(facts) => self.holds(pred, facts),
            Thing::Named { object, .. } => {
                let identity = |of: &Ref| (self.identity)(of, *object);
                // CR 109.3, 406.3a: a card exiled face down still has an
                // owner, and is a card.
                let hidden = (self.game.current(*object).ok())
                    .filter(|row| row.exiled_face_down.is_some())
                    .map(|row| self.game.object_facts(row));
                let found = query::match_pred(pred, &|atom| {
                    Ok::<_, std::convert::Infallible>(
                        names(atom, Some(*object), &identity).unwrap_or_else(|| match &hidden {
                            Some(facts) => query::matches_atom(facts, self.players, atom),
                            None => Tri::Unknown,
                        }),
                    )
                });
                found.is_ok_and(|found| found.is_yes() || self.restored && found != Tri::No)
            }
        }
    }

    fn holds(&self, pred: &Pred, facts: &ObjectBefore) -> bool {
        self.facts_hold(pred, facts, self.identity)
    }

    fn facts_hold(
        &self,
        pred: &Pred,
        facts: &ObjectBefore,
        identity: &dyn Fn(&Ref, ObjectId) -> Option<ObjectId>,
    ) -> bool {
        let frozen = Frozen {
            live: self.live(facts),
            ..self.game.frozen_event_fact(facts)
        };
        let identity = |of: &Ref| identity(of, facts.object);
        if !self.restored {
            return holds(pred, Some(&frozen), self.players, facts.object, &identity);
        }
        let found = query::match_pred(pred, &|atom| {
            Ok::<_, std::convert::Infallible>(match atom {
                Atom::SharesValue { .. } | Atom::History { .. } => Tri::Unknown,
                _ => names(atom, Some(facts.object), &identity)
                    .unwrap_or_else(|| query::matches_atom(&frozen, self.players, atom)),
            })
        });
        found.is_ok_and(|found| found != Tri::No)
    }

    /// CR 601.2i, 202.3e, 708.2: the spell's frozen appearance and the mana
    /// value of the committed cast, including announced X.
    fn casts(&self, pred: &Pred, deed: &Deed, cast: &CastOccurrence, spell: &ObjectBefore) -> bool {
        let live = self.restored || deed.who.is_some_and(|who| self.game.is_live(who));
        cast_as_holds(
            self.game,
            pred,
            cast.stack_id,
            spell,
            self.players,
            live,
            &|of: &Ref| (self.identity)(of, spell.object),
            &|atom| match atom {
                Atom::Targets { things, only } => Some(
                    (!only || cast.targets.len() == 1)
                        && (cast.targets.iter()).any(|target| self.targets(things, cast, target)),
                ),
                Atom::History { query, cmp, value } => query.paid_options().map(|paid| {
                    let paid = i64::from(self.game.cast_paid(cast.stack_id, paid));
                    condition::compare(&Quantity::from(paid), *cmp, value)
                }),
                _ => None,
            },
        )
    }

    /// CR 115.9b-c, 601.2c: whether a spell's target is one of `things` as it
    /// becomes cast. A card in another zone, or a target that left while costs
    /// were paid, is none.
    fn targets(
        &self,
        things: &[TargetKind],
        cast: &CastOccurrence,
        target: &Candidate<Rules>,
    ) -> bool {
        things.iter().any(|kind| match (target, &kind.place) {
            (Candidate::Player { player }, Place::Players { who }) => {
                player_in(who, Some(*player), self.players)
            }
            (Candidate::Object { object }, Place::Battlefield) => {
                if let Some(facts) = cast.target_facts.iter().find(|f| f.object == *object) {
                    return self.holds(&kind.is, facts);
                }
                let there = (self.game.current(*object)).is_ok_and(Object::present_on_battlefield);
                there
                    && (self.game.object_before(*object))
                        .is_ok_and(|facts| self.holds(&kind.is, &facts))
            }
            _ => false,
        })
    }

    /// CR 508.3a, c-d, 603.2c: the attackers `one` counts of a declaration
    /// that it describes, however many of them also cause attack triggers.
    pub(in crate::engine) fn counted(&self, one: &Happening, deed: &Deed) -> Option<Vec<ObjectId>> {
        let Proof::Declaration {
            attackers,
            per_defender,
            unblocked,
        } = &deed.proof
        else {
            return None;
        };
        let asked = one.attack();
        if asked.per_defender != *per_defender || asked.unblocked != *unblocked {
            return None;
        }
        if let Some(required) = &asked.including
            && !attackers
                .iter()
                .any(|row| self.holds(required, &row.attacker))
        {
            return None;
        }
        let counted: Vec<_> = (attackers.iter())
            .filter(|row| {
                (one.other.attacked.as_ref()).is_none_or(|test| self.attacked(test, &row.defender))
                    && self.holds(one.thing(), &row.attacker)
            })
            .map(|row| row.attacker.object)
            .collect();
        let found = counted.len();
        let enough = match one.much {
            Some(Much::Is { cmp, count }) => match cmp {
                Cmp::AtLeast => found >= count as usize,
                Cmp::Exactly => found == count as usize,
                Cmp::AtMost => false,
            },
            _ => found > 0,
        };
        enough.then_some(counted)
    }

    /// CR 603.2d, 508.3a, 508.3d: whether `deed` is what a cause describes.
    /// Attacking creatures cause "whenever you attack" too.
    pub(in crate::engine) fn causes(&self, cause: &Happening, deed: &Deed) -> bool {
        match &deed.proof {
            Proof::Declaration {
                attackers,
                unblocked: false,
                ..
            } if cause.act == EventAct::Attacks => {
                (attackers.iter()).any(|row| self.holds(cause.thing(), &row.attacker))
            }
            _ => self.sees(cause, deed),
        }
    }

    /// CR 603.2c, 603.2g, 700.1: the group of matching members that `this` is
    /// the first of, after prevention and replacement, with each member's
    /// other names. Its boundary comes from settlement, so ordered siblings
    /// are independent.
    ///
    /// CR 120.9, 510.2: one occurrence per source, even when its simultaneous
    /// damage hits multiple players or permanents. See Hidetsugu Consumes All:
    /// https://magic.wizards.com/en/news/feature/kamigawa-neon-dynasty-release-notes-2022-02-09
    pub(in crate::engine) fn group<'b>(
        &self,
        leaves: &[&Happening],
        by: EventGroupBy,
        this: &'b Bundle,
        all: &'b [Bundle],
    ) -> Result<Option<(Deed, Vec<&'b Bundle>)>, String> {
        let find = |bundle: &Bundle| -> Result<Option<Deed>, String> {
            for one in leaves {
                for deed in &bundle.deeds {
                    if let Some(kept) = self.pick(one, deed)? {
                        return Ok(Some(kept));
                    }
                }
            }
            Ok(None)
        };
        let Some(first) = find(this)? else {
            return Ok(None);
        };
        let id = first.member.clone().ok_or("missing grouped event member")?;
        if by == EventGroupBy::Recipient && first.whom.is_none() {
            return Ok(None);
        }
        let mut found: BTreeMap<EventId, (Deed, &Bundle)> = BTreeMap::new();
        for bundle in all {
            let Some(other) = bundle.first().and_then(|deed| deed.member.as_ref()) else {
                continue;
            };
            let same = match &this.group {
                Some(group) => bundle.group.as_ref() == Some(group),
                None => bundle.group.is_none() && other.occurrence == id.occurrence,
            };
            if !same || found.contains_key(other) {
                continue;
            }
            let Some(deed) = find(bundle)? else {
                continue;
            };
            let apart = match by {
                EventGroupBy::Event => false,
                EventGroupBy::Actor => deed.who != first.who,
                EventGroupBy::Recipient => deed.whom != first.whom,
                EventGroupBy::Source => deed.subject() != first.subject(),
            };
            if apart {
                continue;
            }
            // Only its first matching member is the group's own.
            if *other < id || *other == id && !std::ptr::eq(bundle, this) {
                return Ok(None);
            }
            found.insert(other.clone(), (deed, bundle));
        }
        // CR 603.2c, 608.2h: the group's single dealer has one appearance.
        if by == EventGroupBy::Source && found.values().any(|(deed, _)| deed.what != first.what) {
            return Err("inconsistent grouped damage source facts".into());
        }
        let (members, bundles): (Vec<_>, Vec<_>) = found.into_values().unzip();
        let group = together(members, by).ok_or("an event group has no members")?;
        let enough = match leaves[0].much {
            Some(Much::Is { cmp, count }) => comes_to(&group, cmp, count),
            _ => true,
        };
        Ok(enough.then_some((group, bundles)))
    }
}

/// CR 107.1a: whether its number is what a description asks.
fn comes_to(deed: &Deed, cmp: Cmp, count: u32) -> bool {
    (deed.much.as_ref()).is_some_and(|much| condition::compare(much, cmp, &i64::from(count).into()))
}

/// CR 603.2c: the one occurrence `members` are, with what they share.
pub(super) fn together(members: Vec<Deed>, by: EventGroupBy) -> Option<Deed> {
    // CR 120.9: a group of damage is its total; any other is counted.
    let mut much = Quantity::zero();
    for member in &members {
        match (member.hit(), &member.much) {
            (Some(_), Some(amount)) => much.add(amount),
            _ => much.add(&1.into()),
        }
    }
    let first = members.first()?;
    Some(Deed {
        who: (first.who).filter(|_| by == EventGroupBy::Actor),
        whom: (first.whom).filter(|_| by == EventGroupBy::Recipient),
        what: (first.what.clone()).filter(|_| by == EventGroupBy::Source),
        much: Some(much),
        ..Deed::of(first.act?)
    })
    .map(|deed| Deed {
        proof: Proof::Together(members),
        ..deed
    })
}

/// CR 122.6, 603.2c: "one or more counters" of any kind is one occurrence per
/// holder: whether an earlier change of `this` occurrence already was it.
pub(in crate::engine) fn repeats_placement(
    reader: &Reader<'_>,
    one: &Happening,
    this: &Bundle,
    all: &[Bundle],
) -> bool {
    if one.much.is_some() || !matches!(one.counters(), Some((CounterPick::Any, false))) {
        return false;
    }
    let Some(deed) = this.first() else {
        return false;
    };
    let same = |earlier: &&Deed| {
        earlier.subject() == deed.subject()
            && (earlier.member.as_ref().zip(deed.member.as_ref()))
                .is_some_and(|(a, b)| a.occurrence == b.occurrence && a < b)
    };
    (all.iter().filter_map(Bundle::first))
        .filter(same)
        .any(|earlier| reader.sees(one, earlier))
}
