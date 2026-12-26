//! Whether a restored deed can have happened. Accepted-input replay proves
//! that it did, with its appearances; this rejects what no game records, and
//! the matcher then reads the same frozen facts as when it triggered.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::matching::together;
use super::*;
use crate::query::PlayerView;
use history_query::{HistoryAppearance, HistoryFact};
use mtg_contracts::kir::{EventGroupBy, Happening, Ref};
use tokens::IdentityForm;
use triggers::{Referents, spent_on, type_comparison_sets};

impl RulesTxn {
    /// Whether some game can record `deed`, which is no group.
    pub(in crate::engine) fn possible_deed(&self, deed: &Deed) -> Result<bool, String> {
        possible(self, deed)
    }

    /// CR 603.2: whether an ability with `definition` can have triggered on
    /// `deed`, a possible one, as `event` describes it.
    pub(in crate::engine) fn valid_deed(
        &self,
        referents: Referents<'_>,
        players: PlayerView,
        definition: &TriggeredAbility,
        event: &EventPattern,
        deed: &Deed,
    ) -> Result<bool, String> {
        for one in deed.each() {
            if !possible(self, one)? || !controlled(one, referents, players.you) {
                return Ok(false);
            }
        }
        if let Proof::Cast(cast) = &deed.proof {
            let needed = spell_copy::freezes_announcement(definition);
            if !self.validate_frozen_announcement(deed, cast, needed)? {
                return Ok(false);
            }
        }
        if let EventPattern::ManaSpent { spell } = event {
            // CR 106.6, 603.7e: the unit's own caster controls the trigger;
            // replay proves the unit was spent.
            return Ok(deed.cast().is_some_and(|cast| {
                Some(players.you) == deed.who
                    && cast.comparison_types.len() == type_comparison_sets(spell).count()
                    && spent_on(self, spell, deed, players.you)
            }));
        }
        // CR 500.1: no turn ends while the ability waits or is on the stack,
        // so its window still names the current turn. It reads the turn's
        // owner, not the active player, who may have left since (CR 800.4j).
        let reader = Reader {
            game: self,
            players,
            turn: Some(self.state.rules.turn_owner),
            restored: true,
            // The accepted-input journal authenticates the historical
            // attachment; an observer can move to another creature before its
            // ability resolves, so a host is any object but the source.
            identity: &|of, subject| match of {
                Ref::AttachedTo => (referents.this)
                    .filter(|&id| id != subject)
                    .map(|_| subject),
                of => referents.object(of),
            },
        };
        // A named host or enchanted player is saved exactly when it is read.
        let leaves: Vec<_> = (event.alternatives())
            .filter(|leaf| {
                (leaf.names_enchanted_player() || leaf.names_host_controller())
                    == players.enchanted_player.is_some()
            })
            .filter_map(EventPattern::happening)
            .collect();
        Ok(match &deed.proof {
            Proof::Together(members) => leaves.iter().filter_map(|one| one.together).any(|by| {
                let group: Vec<_> = (leaves.iter())
                    .filter(|leaf| leaf.together == Some(by))
                    .collect();
                one_group(self, deed, members, by)
                    && (members.iter())
                        .all(|member| group.iter().any(|one| reader.sees(one, member)))
            }),
            _ => (leaves.iter())
                .any(|one| one.together.is_none() && kept(one, deed) && reader.sees(one, deed)),
        })
    }
}

/// CR 603.3a, 603.7d-e: a source that is what the event happened to was then
/// its ability's controller's, unless a resolution created the ability.
fn controlled(deed: &Deed, referents: Referents<'_>, you: PlayerId) -> bool {
    use EventAct as Act;
    let own = matches!(
        deed.act,
        Some(
            Act::Attacks
                | Act::AttacksUnblocked
                | Act::BecomesTapped
                | Act::BecomesUntapped
                | Act::TurnedFaceUp
                | Act::Transforms
                | Act::Mutates
                | Act::Enters
                | Act::IsCreated
                | Act::BecomesTarget
        )
    );
    !own || (deed.facts()).is_none_or(|facts| referents.controlled(facts, you))
}

/// Whether only what `one` asks of the event was kept.
fn kept(one: &Happening, deed: &Deed) -> bool {
    match &deed.proof {
        Proof::Counters { ordinal, .. } => {
            ordinal.is_some() == one.counters().is_some_and(|(_, each)| each)
        }
        Proof::Cast(cast) => {
            cast.comparison_types.is_empty()
                && (cast.target_facts.is_empty() || one.thing().reads_targets())
        }
        _ => true,
    }
}

/// CR 603.2c: distinct members of one publication in their order, with their
/// own total and shared recipient or dealer.
fn one_group(txn: &RulesTxn, deed: &Deed, members: &[Deed], by: EventGroupBy) -> bool {
    let Some(first) = members.first() else {
        return false;
    };
    let ids: Option<Vec<_>> = members
        .iter()
        .map(|member| member.member.as_ref())
        .collect();
    let Some(ids) = ids else {
        return false;
    };
    fn parent(id: &EventId) -> Option<&[u32]> {
        id.occurrence.path.split_last().map(|(_, parent)| parent)
    }
    let with_first = |id: &&EventId| {
        id.occurrence == ids[0].occurrence
            || id.occurrence.batch == ids[0].occurrence.batch
                && parent(id).is_some()
                && parent(id) == parent(ids[0])
    };
    let shared = |member: &Deed| match by {
        EventGroupBy::Event => true,
        EventGroupBy::Actor => member.who.is_some() && member.who == first.who,
        EventGroupBy::Recipient => member.whom.is_some() && member.whom == first.whom,
        EventGroupBy::Source => member.what.is_some() && member.what == first.what,
    };
    // CR 731.3: a move names each entrant or part once.
    let mut named = BTreeSet::new();
    let distinct = (members.iter()).all(|member| {
        member.moved.is_none() || member.subject().is_some_and(|id| named.insert(id))
    });
    members.len() <= txn.damage_limit()
        && ids.windows(2).all(|pair| pair[0] < pair[1])
        && ids.iter().all(with_first)
        && distinct
        && (members.iter()).all(|member| member.members().is_empty() && shared(member))
        && together(members.to_vec(), by).as_ref() == Some(deed)
}

/// Whether the facts of one thing can be a card's of this game, of seated
/// players.
fn seated(txn: &RulesTxn, facts: &ObjectBefore) -> Result<bool, String> {
    txn.validate_fact_identity(facts)?;
    Ok(txn.seating().has(facts.controller)
        && txn.seating().has(facts.default_controller)
        && (txn.state.rules.cards.get(&facts.object.card))
            .is_some_and(|card| card.owner == facts.owner))
}

fn known(txn: &RulesTxn, object: ObjectId) -> bool {
    let rules = &txn.state.rules;
    rules.cards.contains_key(&object.card)
        && (rules.objects.get(&object.card))
            .is_none_or(|now| object.incarnation <= now.id.incarnation)
}

fn standing(facts: &ObjectBefore) -> bool {
    facts.zone == Zone::Battlefield
}

/// CR 508.1a, 509.1a: only creatures attack and block.
fn fighting(facts: &ObjectBefore) -> bool {
    standing(facts) && facts.characteristics.has_type(CardKind::Creature)
}

/// Whether some game can record one deed that is no group.
fn possible(txn: &RulesTxn, deed: &Deed) -> Result<bool, String> {
    let Some(act) = deed.act else {
        return Ok(false);
    };
    let row = act.row();
    for thing in [&deed.what, &deed.other].into_iter().flatten() {
        let fine = match thing {
            Thing::Seen(facts) => seated(txn, facts)?,
            Thing::Named { object, .. } => known(txn, *object),
        };
        if !fine {
            return Ok(false);
        }
    }
    let rules = &txn.state.rules;
    let in_combat = !row.in_combat || deed.facts().is_none_or(fighting);
    // CR 701.22a: only a player with an empty library looks at none.
    let amount = (deed.much.as_ref()).is_none_or(|much| {
        much.is_positive() || act == EventAct::Scries && *much == Quantity::zero()
    });
    Ok([deed.who, deed.whom]
        .into_iter()
        .flatten()
        .all(|player| txn.seating().has(player))
        && in_combat
        && amount
        && deed.x.as_ref().is_none_or(|x| !x.is_negative())
        && (deed.member.as_ref()).is_none_or(|id| id.occurrence.batch < rules.next_batch_id)
        && moved(txn, deed, act)?
        && proven(txn, deed, act)?)
}

/// CR 400.7, 603.6: the move an act is, and what of it is told.
fn moved(txn: &RulesTxn, deed: &Deed, act: EventAct) -> Result<bool, String> {
    use EventAct as Act;
    let rules = &txn.state.rules;
    let owner = |card: CardId| rules.cards.get(&card).map(|card| card.owner);
    let Some(moved) = deed.moved.as_deref() else {
        let Some(what) = &deed.what else {
            return Ok(true);
        };
        return Ok(match act {
            // CR 111.1: a created token's entry is no move.
            Act::Enters | Act::IsCreated => match what {
                Thing::Seen(facts) => valid_entry_subject(txn, facts, None)?,
                Thing::Named { object, .. } => {
                    object.incarnation == 0
                        && (rules.tokens.get(&object.card))
                            .is_some_and(|token| token.form() == IdentityForm::Token)
                }
            },
            // CR 800.4a: a departed player's permanents leave the game.
            Act::Leaves | Act::LeavesWithoutDying => {
                owner(what.id().card).is_some_and(|owner| !txn.is_live(owner))
            }
            Act::Dies
            | Act::LeavesGraveyard
            | Act::PutIntoGraveyard
            | Act::PutIntoExile
            | Act::Plays
            | Act::Discards => false,
            _ => true,
        });
    };
    let (change, Some(what), Some(id)) = (&moved.change, &deed.what, &deed.member) else {
        return Ok(false);
    };
    let (previous, successor) = (change.previous, change.successor);
    let named = if act.looks_back() {
        (previous, change.from)
    } else {
        let Some(arrival) = (match moved.part {
            Some(_) => moved.arrival(),
            None => Some(ComponentMove {
                previous,
                successor,
                destination: change.destination,
            }),
        }) else {
            return Err("snapshot trigger names no part of its move".into());
        };
        (arrival.successor, arrival.destination)
    };
    // CR 603.10a: a creature's type is as it last existed on the battlefield,
    // which this event's history row keeps (a transformed or face-down
    // creature included, CR 708.2a).
    let creature = |last: &HistoryAppearance, facts: &ObjectBefore| {
        last.object == Some(facts.object)
            && last.characteristics.has_type(CardKind::Creature)
                == facts.characteristics.has_type(CardKind::Creature)
    };
    let entered = |what: &Thing| match what {
        Thing::Seen(facts) => valid_entry_subject(txn, facts, Some(change)),
        Thing::Named { .. } => Ok(true),
    };
    let hand = |player| change.from == Zone::Hand { owner: player };
    Ok(rules.cards.contains_key(&previous.card)
        && successor.card == previous.card
        && previous.incarnation.checked_add(1) == Some(successor.incarnation)
        && (what.id(), what.zone()) == named
        && match act {
            // CR 614.6, 701.9a: discarded wherever a replacement sent it.
            Act::Discards => deed.who.is_some_and(hand),
            // CR 116.2a, 305.4: a nontoken card, which another player may own.
            Act::Plays => {
                !rules.tokens.contains_key(&previous.card)
                    && deed.who.is_some()
                    && change.from != Zone::Battlefield
                    && change.destination == Zone::Battlefield
                    && entered(what)?
            }
            Act::Enters => moved.acts().any(|is| is == act) && entered(what)?,
            Act::Dies => {
                moved.acts().any(|is| is == act)
                    && (owner(previous.card))
                        .is_some_and(|owner| change.destination == Zone::Graveyard { owner })
                    && what.facts().is_none_or(|facts| {
                        (rules.history.departed_appearance(id))
                            .is_some_and(|last| creature(last, facts))
                    })
            }
            _ => moved.acts().any(|is| is == act),
        })
}

fn proven(txn: &RulesTxn, deed: &Deed, act: EventAct) -> Result<bool, String> {
    use EventAct as Act;
    let rules = &txn.state.rules;
    let seat = |player: PlayerId| txn.seating().has(player);
    let (who, whom, facts) = (deed.who, deed.whom, deed.facts());
    let other = deed.other.as_ref().and_then(Thing::facts);
    let act_fits = match (&deed.proof, act) {
        (Proof::None | Proof::Chose(_), act) if act.is_action() => {
            deed.much.is_some() == (act == Act::Scries) && facts.is_none_or(standing)
        }
        (Proof::None, Act::BecomesTapped | Act::BecomesUntapped) => {
            facts.is_some_and(|facts| facts.tapped == (act == Act::BecomesTapped))
        }
        (Proof::None, Act::TurnedFaceUp) => facts.is_some_and(|facts| facts.face_down.is_none()),
        (Proof::None, Act::Attached | Act::Unattached) => {
            (facts.zip(other)).is_some_and(|(what, host)| {
                what.object != host.object && standing(what) && standing(host)
            })
        }
        // CR 509.1a, 509.1g-h.
        (Proof::None, Act::BlocksCreature | Act::BecomesBlockedByCreature) => (facts.zip(other))
            .is_some_and(|(one, other)| {
                one.object != other.object && one.controller != other.controller && fighting(other)
            }),
        (Proof::None, Act::Sacrifices) => {
            facts.is_some_and(|facts| standing(facts) && Some(facts.controller) == who)
        }
        (Proof::None, Act::Mills) => {
            // CR 701.17a: the player's own card.
            (deed.what.as_ref())
                .is_some_and(|card| rules.cards.get(&card.id().card).map(|row| row.owner) == who)
        }
        (
            Proof::None,
            Act::Draws
            | Act::GainsLife
            | Act::LosesLife
            | Act::Transforms
            | Act::Mutates
            | Act::Enters
            | Act::IsCreated
            | Act::Dies
            | Act::Leaves
            | Act::LeavesWithoutDying
            | Act::LeavesGraveyard
            | Act::PutIntoGraveyard
            | Act::PutIntoExile
            | Act::Plays,
        ) => true,
        (Proof::During(done), Act::Sacrifices) => {
            facts.is_some_and(|facts| standing(facts) && Some(facts.controller) == who)
                && seated(txn, &done.by)?
                && standing(&done.by)
        }
        (Proof::Cast(cast), Act::Casts | Act::Expends) => txn.valid_cast_facts(deed, cast)?,
        (Proof::Copy(id), Act::Copies) => facts.is_some_and(|spell| {
            // CR 707.10: a spell copy on the stack under its copier, made by
            // this copy event; while it is still there, X is its copied X.
            let made = (rules.tokens.get(&spell.object.card)).is_some_and(|token| {
                matches!(token.spec, tokens::TokenTemplate::SpellCopy { stack_id, .. }
                    if stack_id == *id)
            });
            let mut entries = rules.stack.iter().chain(rules.detached.values());
            id.0 < rules.next_stack_id
                && Some(spell.controller) == who
                && spell.zone == Zone::Stack
                && made
                && (entries.find(|entry| entry.id == *id)).is_none_or(|entry| {
                    entry.declaration.x == deed.x && entry.payment.paid.is_none()
                })
        }),
        // CR 605.3b: no history row is kept of one.
        (Proof::Activation(activation), Act::Activates) if activation.mana => {
            activation.stack_id.0 < rules.next_stack_id
                && !activation.loyalty
                && who.is_some()
                && (deed.other.as_ref()).is_some_and(|source| source.zone() == Zone::Battlefield)
        }
        // CR 602.2: from the zone its history row records.
        (Proof::Activation(activation), Act::Activates) => {
            let id = HistoryId::Activation(activation.stack_id);
            let zone = deed.other.as_ref().map(Thing::zone);
            activation.stack_id.0 < rules.next_stack_id
                && rules.history.records.iter().any(|record| {
                    record.id == id
                        && Some(record.player) == who
                        && matches!(record.fact, HistoryFact::Activated { from, .. }
                            if Some(from) == zone)
                })
        }
        (Proof::Target { is_spell, spell }, Act::BecomesTarget) => {
            who.is_some()
                && facts.is_some() != whom.is_some()
                && facts.is_none_or(standing)
                && match spell {
                    Some(spell) => *is_spell && seated(txn, spell)? && spell.zone == Zone::Stack,
                    None => true,
                }
        }
        // CR 106.12a.
        (Proof::Mana(production), Act::TapsForMana) => (facts.zip(deed.member.as_ref()))
            .is_some_and(|(facts, member)| {
                standing(facts)
                    && (facts.tapped || !production.tapped())
                    && facts.object == production.source
                    && production.producer.is_none()
                    && member.member == 0
                    && production.activation.as_ref().is_some_and(|evidence| {
                        Some(evidence.activator) == who
                            && evidence.source == facts.object
                            && evidence.tap.as_ref().is_none_or(|tap| tap < member)
                    })
                    && !production.units.is_empty()
            }),
        (Proof::Payment(paid), Act::BecomesTapped) => match (&deed.member, other, facts) {
            (Some(member), Some(source), Some(tapped)) => {
                tapped.tapped && paid.valid(txn, member, source, tapped)
            }
            _ => false,
        },
        (Proof::Counters { change, ordinal }, Act::CountersPut | Act::CountersRemoved) => {
            facts.is_some_and(|holder| counted(txn, deed, act, change, *ordinal, holder))
        }
        (Proof::Attack { defender, .. }, Act::Attacks | Act::AttacksUnblocked) => facts
            .is_some_and(|attacker| {
                who == Some(attacker.controller)
                    && whom == Some(defender.defending_player())
                    && attackable(txn, defender, attacker)
            }),
        (
            Proof::Declaration {
                attackers,
                per_defender,
                ..
            },
            Act::DeclaresAttack,
        ) => {
            let mut distinct = BTreeSet::new();
            for DeclaredAttacker { attacker, defender } in attackers {
                // CR 508.1k: only the declaring player's actual creatures
                // are members. A per-destination group has one destination.
                if !seated(txn, attacker)?
                    || !fighting(attacker)
                    || Some(attacker.controller) != who
                    || !distinct.insert(attacker.object)
                    || *per_defender && *defender != attackers[0].defender
                    || !attackable(txn, defender, attacker)
                {
                    return Err("snapshot attack declaration member invariant".into());
                }
            }
            !attackers.is_empty()
        }
        (Proof::None | Proof::Opposed(_), Act::Blocks | Act::BecomesBlocked) => {
            if let Proof::Opposed(others) = &deed.proof {
                for other in others {
                    if !seated(txn, other)? || !fighting(other) {
                        return Ok(false);
                    }
                }
            }
            // CR 506.2, 702.130a: the player a blocked creature was attacking.
            (act == Act::Blocks) == whom.is_none()
                && facts.is_some_and(|facts| whom != Some(facts.controller))
        }
        (
            Proof::Hit {
                kind,
                transaction,
                hit,
            },
            Act::DealsDamage,
        ) => {
            txn.validate_fact_identity(&hit.source)?;
            transaction.0 < rules.next_damage_transaction_id
                && deed.much.as_ref() == Some(&hit.amount)
                && facts.is_some_and(|dealer| dealt(txn, *kind, hit, dealer))
                && match hit.recipient {
                    DamageRecipient::Player { player } => {
                        whom == Some(player) && deed.other.is_none()
                    }
                    DamageRecipient::Permanent { object } => {
                        whom.is_none()
                            && known(txn, object)
                            && deed.other.as_ref().is_none_or(|other| {
                                (other.id(), other.zone()) == (object, Zone::Battlefield)
                            })
                    }
                }
        }
        (Proof::Damaged(_), Act::IsDealtDamage) => {
            deed.much.is_some() && facts.is_some_and(standing)
        }
        // CR 615.13: an effect that prevents nothing raises no event.
        (Proof::Prevented(_), Act::DamagePrevented) => deed.much.is_some(),
        (Proof::Discard { cause, .. }, Act::Discards) => cause.is_none_or(seat),
        (Proof::Mark(mark), Act::GainsMark) => {
            mark.formed()
                && who.is_some()
                && facts.is_none_or(|holder| standing(holder) && holder.marks.contains(mark))
        }
        (Proof::Turned(turned), _) => match (turned, act) {
            (Turn::Day | Turn::Night, Act::DayNightChanges) => rules.day_night.is_some(),
            (Turn::Won | Turn::Lost, Act::FlipsCoin) => who.is_some(),
            _ => false,
        },
        (Proof::Step { turn, owner }, Act::StepBegins) => {
            turn.number > 0
                && turn.number <= rules.turn.number
                && seat(*owner)
                && who.is_none_or(|active| active == *owner)
        }
        (Proof::Link(_), Act::StaticApplied) => deed.what.is_some(),
        _ => false,
    };
    Ok(act_fits)
}

/// CR 508.1b, 508.5: the frozen plane's controller and a directly attacked
/// player are both seats. Neither needs a present-day object or player.
/// Replay proves exactly which destination the input chose.
fn attackable(txn: &RulesTxn, defender: &AttackDestination, attacker: &ObjectBefore) -> bool {
    let player = defender.defending_player();
    player != attacker.controller
        && txn.seating().has(player)
        && match defender {
            AttackDestination::Player { marks, .. } => marks.valid(true, |p| txn.seating().has(p)),
            AttackDestination::Planeswalker { object, .. } => {
                object.card != attacker.object.card && known(txn, *object)
            }
        }
}

/// CR 122.6-7: a settled balance and its holder's appearance after it.
fn counted(
    txn: &RulesTxn,
    deed: &Deed,
    act: EventAct,
    change: &CounterChange,
    ordinal: Option<u32>,
    holder: &ObjectBefore,
) -> bool {
    let put = act == EventAct::CountersPut;
    let (larger, smaller) = match put {
        true => (&change.current, &change.previous),
        false => (&change.previous, &change.current),
    };
    let mut much = larger.clone();
    much.subtract(smaller);
    let owned = |controller| {
        controller == holder.owner && holder.controller == holder.owner && change.counter.valid()
    };
    let held = matches!(change.holder, CounterHolder::Object { object, controller }
        if object == holder.object && txn.seating().has(controller)
            && (holder.zone != Zone::Exile || owned(controller))
            && (put || controller == holder.controller));
    matches!(holder.zone, Zone::Battlefield | Zone::Exile)
        && held
        && much.is_positive()
        && !smaller.is_negative()
        && match ordinal {
            Some(unit) => {
                Quantity::from(i64::from(unit)) < much && deed.much == Some(Quantity::from(1))
            }
            None => deed.much == Some(much),
        }
        && put != change.placed_by.is_empty()
        && change.placed_by.is_sorted_by(|left, right| left < right)
        && change.placed_by.iter().all(|player| txn.seating().has(*player))
        // A counter stack's timestamp is an object timestamp, issued by the
        // timestamp clock, not a batch ID.
        && (change.timestamp).is_none_or(|at| txn.state.rules.timestamps.contains(at))
        && change.with_entry.as_ref().is_none_or(|entry| {
            change.previous == Quantity::zero()
                && (deed.member.as_ref()).is_some_and(|member| {
                    entry.occurrence == member.occurrence && entry.member < member.member
                })
        })
}

/// CR 120.2, 510.1: combat damage comes from battlefield creatures; an
/// ability's source may be in any zone (CR 113.7a). A permanent spell deals
/// no damage on the stack (CR 608.3).
fn dealt(txn: &RulesTxn, kind: DamageKind, hit: &ActualDamage, dealer: &ObjectBefore) -> bool {
    let source = &hit.source;
    let is = |kind| source.characteristics.has_type(kind);
    let spell = is(CardKind::Instant) || is(CardKind::Sorcery);
    (hit.id.0 as usize) < txn.damage_limit()
        && dealer.object == source.object
        && dealer.zone == source.zone
        && dealer.owner == source.owner
        && dealer.default_controller == source.default_controller
        && !dealer.marked_damage.is_negative()
        && txn.seating().has(source.controller)
        && txn.seating().has(hit.controller)
        && match kind {
            DamageKind::Combat => fighting(source) && source.controller == hit.controller,
            _ => source.zone != Zone::Stack || spell,
        }
}

/// CR 603.6a: whether `entrant` is a permanent just as it entered, through
/// `movement` or as a created token.
pub(in crate::engine) fn valid_entry_subject(
    txn: &RulesTxn,
    entrant: &ObjectBefore,
    movement: Option<&MoveOutcome>,
) -> Result<bool, String> {
    let token = txn.state.rules.tokens.get(&entrant.object.card);
    let actual_entry = match movement {
        Some(m) => {
            token
                .is_none_or(|t| t.is_copy() && m.from == Zone::Stack && m.previous.incarnation == 0)
                && m.destination == Zone::Battlefield
                && match m.from {
                    Zone::Battlefield => false,
                    Zone::Stack | Zone::Exile => true,
                    Zone::Hand { owner }
                    | Zone::Library { owner }
                    | Zone::Command { owner }
                    | Zone::Graveyard { owner } => owner == entrant.owner,
                }
                && m.successor == entrant.object
                && m.previous.card == m.successor.card
                && m.previous.incarnation.checked_add(1) == Some(m.successor.incarnation)
        }
        None => {
            token.is_some_and(|t| t.form() == IdentityForm::Token)
                && entrant.object.incarnation == 0
                && entrant.default_controller == entrant.owner
        }
    };
    Ok(actual_entry
        && seated(txn, entrant)?
        && entrant.marked_damage == Quantity::zero()
        && !entrant.deathtouch_damage
        && !entrant.attack_ready)
}
