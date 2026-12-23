//! CR 115.1, 601.2c, 608.2b: whether a thing is one a description names. The
//! place comes first, then each fact there. A reference to a player or an
//! object ("that player", "the enchanted creature") is bound to what it means
//! for this source and event before the reader sees it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::Tri;
use mtg_contracts::kir::{
    AbsentReason, Amount, Atom, EventObjectRole, Place, PlayerExpr, Pred, Ref, Resolved,
    StackPlace, Stat, TargetKind, ZoneExpr,
};
use targets::Targeting;

/// CR 601.2b-c: how a target bound reads X.
#[derive(Clone, Copy, Debug)]
pub(super) enum XBound<'a> {
    /// Before X is announced, every other printed criterion applies.
    Unannounced,
    /// The stack entry's announced X; an entry without X admits no card.
    Entry(Option<&'a Quantity>),
}

/// What a description's references mean: "you", the source ("another"), the
/// spell or ability on the stack with its event, and the player a per-player
/// pick is made for.
#[derive(Clone, Copy)]
pub(super) struct Binder<'a> {
    you: PlayerId,
    source: Option<ObjectId>,
    /// The owner of a spell copy that has no identity yet.
    owner: Option<PlayerId>,
    entry: Option<&'a StackInstance>,
    pick: Option<PlayerId>,
}

impl<'a> Binder<'a> {
    /// A description read outside any spell or ability.
    pub(super) fn you(you: PlayerId) -> Self {
        Self {
            you,
            source: None,
            owner: None,
            entry: None,
            pick: None,
        }
    }

    fn targeting(by: &Targeting<'a>, pick: Option<PlayerId>) -> Self {
        Self {
            you: by.controller,
            source: by.source,
            owner: by.owner,
            entry: by.entry,
            pick,
        }
    }

    /// The triggered ability's frozen event.
    fn event(&self) -> Option<&'a triggers::EventBinding> {
        self.entry?.kind.event_binding().ok()
    }

    /// The one player `player` names here: `Some(None)` when nobody is, and
    /// `None` when the candidate alone answers it.
    fn player(&self, txn: &RulesTxn, player: &PlayerExpr) -> Option<Option<PlayerId>> {
        Some(match player {
            // CR 702.140a: the same owner as the spell.
            PlayerExpr::OwnerOf {
                object: Ref::Source,
            } => self.owner.or_else(|| {
                let card = txn.state.rules.cards.get(&self.source?.card)?;
                Some(card.owner)
            }),
            // CR 603.3d, 608.2b: the player the trigger bound.
            PlayerExpr::Is {
                who: Ref::EventPlayer { role },
            } => self.event().and_then(|event| event.role_player(*role)),
            // CR 601.2c, 800.4a: the player a per-player pick was made for,
            // while that player is in the game.
            PlayerExpr::Is {
                who: Ref::PickPlayer,
            } => self.pick.filter(|player| txn.is_live(*player)),
            _ => return None,
        })
    }

    /// Whether `object` is what `reference` names here; `None` when the
    /// candidate alone answers it.
    fn names(
        &self,
        txn: &RulesTxn,
        reference: &Ref,
        object: ObjectId,
    ) -> Result<Option<Tri>, String> {
        Ok(Some(match reference {
            Ref::Source => (self.source == Some(object)).into(),
            // CR 301.5, 303.4: "enchanted creature".
            Ref::AttachedTo => {
                let host = match (self.entry, self.source) {
                    (Some(entry), _) => txn.source_host(entry)?,
                    (None, Some(source)) => {
                        let source = txn.current_source_facts(source)?;
                        source.attached_to.and_then(AttachmentHost::object)
                    }
                    (None, None) => None,
                };
                (host == Some(object)).into()
            }
            // CR 400.7e, 603.3d, 608.2b: the exact object the trigger's event
            // named, even if it has moved again. With none known, neither
            // "that" nor "other than that" is answered.
            Ref::EventObject { role } => {
                let named = (self.event())
                    .map(|event| event.captured_objects_at_match(*role))
                    .unwrap_or_default();
                if named.is_empty() {
                    Tri::Unknown
                } else {
                    named.contains(&object).into()
                }
            }
            _ => return Ok(None),
        }))
    }

    /// What an atom that reads the source, its event or the game's history
    /// answers for `row`.
    fn answer(&self, txn: &RulesTxn, row: &Object, atom: &Atom) -> Result<Option<Tri>, String> {
        let is = |player: Option<PlayerId>, who| (player == Some(who)).into();
        Ok(match atom {
            Atom::History { query, cmp, value } => {
                let observed = txn.read_history(
                    query,
                    history_query::HistoryContext {
                        candidate: Some(row.id),
                        source: self.source,
                        ..history_query::HistoryContext::for_controller(self.you)
                    },
                )?;
                Some(condition::compare(&observed, *cmp, value).into())
            }
            Atom::ControlledBy { player } => {
                (self.player(txn, player)).map(|player| is(player, row.controller))
            }
            Atom::OwnedBy { player } => match self.player(txn, player) {
                Some(player) => {
                    let card = txn.state.rules.cards.get(&row.id.card);
                    Some(card.map_or(Tri::No, |card| is(player, card.owner)))
                }
                None => None,
            },
            Atom::Is { object } => self.names(txn, object, row.id)?,
            Atom::IsNot { object } => self.names(txn, object, row.id)?.map(Tri::negate),
            _ => None,
        })
    }

    /// CR 109.2, 601.2c, 608.2b: whether `object` is in `kind`'s place and
    /// meets its description, apart from whether it can be targeted.
    pub(super) fn is_kind(
        &self,
        txn: &RulesTxn,
        object: ObjectId,
        kind: &TargetKind,
    ) -> Result<Tri, String> {
        let zone = match &kind.place {
            Place::Battlefield => &ZoneExpr::Battlefield,
            Place::Cards { zone } => zone,
            Place::Stack { .. } | Place::Players { .. } => return Ok(Tri::No),
        };
        let Ok(row) = txn.current(object) else {
            return Ok(Tri::No);
        };
        crate::query::matches_zone_pred_with(
            &txn.object_facts(row),
            self.you,
            zone,
            &kind.is,
            &|atom| self.answer(txn, row, atom),
        )
    }
}

impl RulesTxn {
    /// CR 115.1, 601.2c, 608.2b: whether `object` is a legal target of
    /// `spec`, for a target being chosen and again as the spell or ability
    /// starts to resolve. A missing object is not legal; a failed layer read
    /// is an error.
    pub(super) fn object_target_legal(
        &self,
        by: &Targeting<'_>,
        spec: &TargetSpec,
        object: ObjectId,
        pick: Option<PlayerId>,
    ) -> Result<bool, String> {
        let Some(source) = by.characteristics.as_deref() else {
            return Ok(false);
        };
        let binder = Binder::targeting(by, pick);
        for kind in &spec.things {
            let known;
            let kind = match measured(self, by, source, &kind.is)? {
                Measured::Same => kind,
                Measured::Fixed(is) => {
                    known = TargetKind { is, ..kind.clone() };
                    &known
                }
                Measured::Absent => continue,
            };
            // CR 702.11b, 702.16b, 702.18a: read only of what fits.
            if binder.is_kind(self, object, kind)?.is_yes() {
                return Ok(self.protected_from(object, source) == Ok(false)
                    && (kind.place != Place::Battlefield
                        || self.targetable_by(object, by.controller)?));
            }
        }
        Ok(false)
    }

    /// CR 102.1, 601.2c: whether `player` is one of the players `spec` names.
    pub(super) fn player_target_named(
        &self,
        by: &Targeting<'_>,
        spec: &TargetSpec,
        player: PlayerId,
    ) -> Result<bool, String> {
        for kind in &spec.things {
            if let Place::Players { who } = &kind.place
                && per_player_rank(by.controller, who, player)?.is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// CR 115.1, 601.2c, 605.3b, 608.2b: only a complete spell or ability on
    /// the stack is one `spec` names. Its spell facts narrow spells alone.
    pub(super) fn stack_object_is(
        &self,
        entry: &StackInstance,
        chooser: PlayerId,
        holds: &StackPlace,
        is: &Pred,
    ) -> bool {
        self.stack_entry_complete(entry)
            && entry.kind.is_in(holds)
            && (holds.chosen).is_none_or(|count| entry.targets.count() == count as usize)
            && (is.is_empty() || {
                let matches = |spell: Option<(&Characteristics, &Quantity)>| {
                    crate::query::stack_object_matches_predicate(
                        spell,
                        entry.controller,
                        chooser,
                        is,
                    )
                };
                if !entry.kind.is_spell() {
                    return matches(None);
                }
                self.targeting_characteristics(entry).is_ok_and(|spell| {
                    (self.stack_mana_value(entry))
                        .is_ok_and(|mana_value| matches(Some((&spell, &mana_value))))
                })
            })
    }

    pub(super) fn graveyard_mana_value(&self, object: ObjectId) -> Option<Quantity> {
        (self.card_definition(object.card).ok())
            .map(|d| d.card_characteristics().printed_mana_value())
    }
}

/// A description with its computed numbers read.
enum Measured {
    Same,
    Fixed(Pred),
    /// A number it needs does not exist, so nothing meets it.
    Absent,
}

fn measured(
    txn: &RulesTxn,
    by: &Targeting<'_>,
    source: &Characteristics,
    is: &Pred,
) -> Result<Measured, String> {
    if is.computed_bounds().next().is_none() && !is.reads_source_type() {
        return Ok(Measured::Same);
    }
    let stats = BoundSource {
        facts: source,
        object: by.source,
        entry: by.entry,
    };
    let chosen = (is.reads_source_type())
        .then(|| linked_type(txn, by.source, by.entry))
        .flatten();
    let linked = is.with_source_choice(chosen.as_ref());
    Ok(
        match linked.measured(&mut |value| target_bound(txn, stats, by.x, value))? {
            Resolved::Present(is) => Measured::Fixed(is),
            Resolved::Absent(_) => Measured::Absent,
        },
    )
}

/// CR 113.7a, 607.2d, 608.2b: the creature type the source chose as it
/// entered, read from the source as it is now or, once it has left, as it
/// last existed. `None` when it chose none.
fn linked_type(
    txn: &RulesTxn,
    source_object: Option<ObjectId>,
    entry: Option<&StackInstance>,
) -> Option<mtg_contracts::kir::ChosenValue> {
    match entry {
        Some(entry) => txn.source_facts(entry),
        None => txn.current_source_facts(source_object?),
    }
    .ok()?
    .entry_selection?
    .chosen_type()
}

/// What a target bound is read from: the targeting source's characteristics
/// (last known once it has left) and identity, and the stack entry once
/// there is one.
#[derive(Clone, Copy)]
struct BoundSource<'a> {
    facts: &'a Characteristics,
    object: Option<ObjectId>,
    entry: Option<&'a StackInstance>,
}

/// CR 601.2b-c, 608.2b: a target bound read when the target is chosen and
/// again as the entry starts to resolve: X as announced (`None` before
/// it is), the triggering spell's recorded mana value, or the source's own
/// stat, as it is now or, once it has left, from its last known
/// characteristics (CR 113.7a). A source with no identity (a copy not yet
/// on the stack) reads those too. CR 107.2: an object with no power or
/// toughness has 0.
fn target_bound(
    txn: &RulesTxn,
    source: BoundSource<'_>,
    x: XBound<'_>,
    value: &Amount,
) -> Result<Option<Resolved<Quantity>>, String> {
    if let Some(fixed) = value.as_fixed() {
        return Ok(Some(Resolved::Present(fixed.clone())));
    }
    Ok(Some(Resolved::Present(match value {
        value if value.is_announced_x() => match x {
            XBound::Unannounced => return Ok(None),
            XBound::Entry(None) => return Ok(Some(Resolved::Absent(AbsentReason::NotPerformed))),
            XBound::Entry(Some(x)) => x.clone(),
        },
        Amount::StatOf {
            object: Ref::Source,
            stat,
        } => {
            let current = source
                .object
                .and_then(|id| txn.current_source_facts(id).ok());
            let c = current
                .as_ref()
                .map_or(source.facts, |facts| &facts.characteristics);
            match stat {
                Stat::Power => c.power.clone().unwrap_or_default(),
                Stat::Toughness => c.toughness.clone().unwrap_or_default(),
                Stat::ManaValue => source
                    .object
                    .map_or_else(|| c.printed_mana_value(), |id| txn.mana_value_of(id, c)),
            }
        }
        // CR 202.3e: its X counts even once the spell has left the stack.
        Amount::StatOf {
            object:
                Ref::EventObject {
                    role: EventObjectRole::CastSpell,
                },
            stat: Stat::ManaValue,
        } => source
            .entry
            .ok_or("triggering spell outside its trigger")?
            .kind
            .cast_mana_value()?,
        Amount::Sum { terms } => {
            let mut total = Quantity::zero();
            for term in terms {
                match target_bound(txn, source, x, term)? {
                    Some(Resolved::Present(term)) => total.add(&term),
                    other => return Ok(other),
                }
            }
            total
        }
        Amount::Difference {
            minuend,
            subtrahend,
        } => match (
            target_bound(txn, source, x, minuend)?,
            target_bound(txn, source, x, subtrahend)?,
        ) {
            (Some(Resolved::Present(mut total)), Some(Resolved::Present(less))) => {
                total.subtract(&less);
                total
            }
            (Some(Resolved::Absent(reason)), _) | (_, Some(Resolved::Absent(reason))) => {
                return Ok(Some(Resolved::Absent(reason)));
            }
            _ => return Ok(None),
        },
        // CR 903.4f: read only as an activation's locked life cost.
        Amount::CommanderIdentityColors { .. } => {
            return Err("commander identity colors outside an activation's life cost".into());
        }
        _ => return Err("unaudited target bound".into()),
    })))
}

/// CR 601.2c, 101.4: a per-player pick's place in turn order from
/// `controller`, or `None` for a player outside the pick's set. The
/// admitted sets are each player and the controller's opponents.
pub(in crate::engine) fn per_player_rank(
    controller: PlayerId,
    players: &PlayerExpr,
    player: PlayerId,
) -> Result<Option<u8>, String> {
    let rank = (player.0 + 4 - controller.0 % 4) % 4;
    match players {
        PlayerExpr::EachPlayer => Ok(Some(rank)),
        PlayerExpr::OpponentsOf { player: of } if of.is_you() => Ok((rank != 0).then_some(rank)),
        _ => Err("per-player pick outside the admitted player sets".into()),
    }
}
