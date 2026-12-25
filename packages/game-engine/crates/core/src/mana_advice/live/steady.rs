//! Board-wide interference and steady production checks across a payment.
use super::Offer;
use super::taps::{ManaTaps, mana_factor};
use crate::mana_advice::{AbilityRows, Work, definition_faces, no_mana_text, object_rows};
use crate::query::production::{
    BoardReads, Holder, damage_moves_counters, mana_reads_pt, may_change_itself,
    static_interference, triggers_on_mana_tap,
};
use mtg_contracts::kir::{Lasting, Open, Pred, StaticEffect, Verb};
use mtg_contracts::{CardKind, Catalog, FunctioningZone};
use mtg_view::{ManaText, PermittedView, VisibleEffectKind, VisibleObject, Zone};
use std::collections::BTreeSet;

/// Offered options, each by its source's handle and its index there.
pub(super) type Options<'a> = BTreeSet<(&'a String, u32)>;

/// Whether a static of the permanent's own may start or stop changing it.
pub(super) fn changes_itself(catalog: &Catalog, object: &VisibleObject) -> bool {
    // CR 731.2a: a proof about a merged permanent's text, or its copy's,
    // allows such a static.
    let recipe = object.token.is_some() && object.copied_oracle_id.is_none();
    let skips = object.face_down || object.merged.is_empty() && recipe && no_mana_text(object);
    !skips
        && object_rows(catalog, object).is_none_or(|rows| {
            let mut statics = rows.possible().flat_map(|rows| rows.statics);
            statics.any(|row| may_change_itself(&row.effect))
        })
}

/// CR 114.3-114.4: the abilities each emblem may have: those of every emblem
/// its creator's faces make. The Ring's never touch mana. `None` when the
/// creator is unknown.
pub(super) fn emblem_rows<'a>(
    catalog: &'a Catalog,
    view: &PermittedView,
    work: &mut Work,
) -> Option<Vec<AbilityRows<'a>>> {
    let mut rows = vec![];
    for creator in view.emblems.iter().filter_map(|e| e.creator.as_deref()) {
        let root = catalog.definition_by_oracle_id(creator)?;
        let known = rows.len();
        for face in definition_faces(std::slice::from_ref(root)) {
            for (_, step) in face.grant_steps() {
                work.charge(1)?;
                if let Verb::CreateEmblem {
                    triggered, statics, ..
                } = step
                {
                    rows.push(AbilityRows {
                        mana: &[],
                        statics,
                        triggered,
                    });
                }
            }
        }
        if rows.len() == known {
            return None;
        }
    }
    Some(rows)
}

/// The offered options whose mana may change before the payment ends because
/// power may, those that read it, or because haste may, all of a source that
/// needs it. `None` when any other source's may, or a power may that a cost
/// still due (`owes_size`) reads.
/// CR 605.3b, 608.2h, 611.3a: each mana ability reads the board as it resolves.
pub(super) fn unsteady_sources<'a>(
    taps_for_mana: &ManaTaps<'a>,
    offers: &[Offer<'a>],
    counters: bool,
    owes_size: bool,
    work: &mut Work,
) -> Option<Options<'a>> {
    let ManaTaps { catalog, view, .. } = *taps_for_mana;
    let emblems = emblem_rows(catalog, view, work)?;
    let offered = taps_for_mana.leaving(offers);
    let mut readers = taps_for_mana.power_readers(offers, work)?;
    let mut board = board_reads(catalog, view, &emblems, work)?;
    // CR 122.1: a counter may be a source's cost.
    board.counters_move |= counters;
    // CR 302.6: a creature that isn't offered can only become a source.
    let hasty = |object: &VisibleObject| {
        !object.attack_ready
            && (object.characteristics.as_ref()).is_none_or(|c| c.has_type(CardKind::Creature))
    };
    board.haste_matters = offers.iter().any(|(_, object, _)| hasty(object));
    let mut haste_moves = false;
    let mut power_moves = view
        .objects
        .iter()
        .any(|object| object.mana_text == Some(ManaText::PowerOnly) && !object.phased_out);
    let mut judge = |rows: &AbilityRows<'_>, object: Option<&_>, holder, work: &mut Work| {
        let steady = BoardReads {
            haste_matters: false,
            ..board
        };
        if rows_interfere(taps_for_mana, rows, object, holder, board, work)? {
            if !board.haste_matters
                || rows_interfere(taps_for_mana, rows, object, holder, steady, work)?
            {
                return None;
            }
            haste_moves = true;
        }
        if (owes_size || !readers.is_empty()) && !power_moves {
            let board = BoardReads {
                reads_pt: true,
                ..steady
            };
            // CR 611.3a: a permanent's own power may move though no plan uses
            // it. Defined power functions in every zone (CR 604.3), where it
            // moves no permanent's.
            let holder = match object {
                Some(VisibleObject {
                    zone: Zone::Battlefield,
                    ..
                }) if holder == Holder::Stays => Holder::Source { leaves: false },
                _ => holder,
            };
            power_moves = rows_interfere(taps_for_mana, rows, object, holder, board, work)?;
        }
        Some(())
    };
    for rows in &emblems {
        judge(rows, None, Holder::Stays, work)?;
    }
    for object in &view.objects {
        work.charge(1)?;
        if !relevant_zone(&object.zone)
            || object.phased_out
            || !view.live_turn_order.contains(&object.controller)
        {
            continue;
        }
        if !no_mana_text(object) {
            let holder = match offered.get(&object.handle.0) {
                Some(&leaves) => Holder::Source { leaves },
                None => Holder::Stays,
            };
            for rows in object_rows(catalog, object)?.possible() {
                judge(&rows, Some(object), holder, work)?;
            }
        }
        for grant in &object.granted_abilities {
            work.charge(1)?;
            if grant.mana_tap_trigger && object.zone != Zone::Battlefield {
                return None;
            }
        }
    }
    for effect in &view.effects {
        work.charge(1)?;
        if effect.tap_unstable_ban {
            return None;
        }
    }
    if !power_moves {
        readers.clear();
    } else if owes_size {
        return None;
    }
    if haste_moves {
        let hasty = offers.iter().filter(|(_, object, _)| hasty(object));
        for (_, object, offer) in hasty {
            readers.extend((0..offer.options.len() as u32).map(|at| (&object.handle.0, at)));
        }
    }
    Some(readers)
}

/// Whether an ability of one holder can change production mid-payment. An
/// emblem, whose every ability functions (CR 114.4), is no `object`, and any
/// permanent its condition reads may leave. What a permanent does as another
/// is tapped for mana is [`ManaTaps`]' to judge.
fn rows_interfere(
    taps_for_mana: &ManaTaps<'_>,
    rows: &AbilityRows<'_>,
    object: Option<&VisibleObject>,
    holder: Holder,
    board: BoardReads,
    work: &mut Work,
) -> Option<bool> {
    let zone = object.map(|object| &object.zone);
    let functions = |functioning| zone.is_none_or(|zone| functions_in(functioning, zone));
    let permanent = zone == Some(&Zone::Battlefield);
    let may_leave = |filter: &Pred| {
        object.is_none_or(|o| taps_for_mana.may_leave(Some(filter), o.controller, None))
    };
    for ability in rows.statics {
        work.charge(1)?;
        if let StaticEffect::Continuous(Lasting {
            hold: Open { condition, .. },
            ..
        })
        | StaticEffect::Rule { condition, .. } = &ability.effect
            && condition.is_some()
        {
            work.charge(taps_for_mana.departing.len())?;
        }
        if functions(ability.functioning_zone)
            && !(permanent && mana_factor(&ability.effect).is_some())
            && static_interference(&ability.effect, holder, board, may_leave, |steps| {
                work.charge(steps)
            })?
        {
            return Some(true);
        }
    }
    for ability in rows.triggered {
        work.charge(1)?;
        if !permanent
            && functions(ability.functioning_zone)
            && triggers_on_mana_tap(ability, |steps| work.charge(steps))?
        {
            return Some(true);
        }
    }
    Some(false)
}

/// Whether a mana ability of the object, printed or granted, may read power
/// or toughness. Text that can't be read may. No ability a copy gains is a
/// mana ability.
pub(super) fn reads_power(catalog: &Catalog, object: &VisibleObject) -> bool {
    (object.granted_abilities.iter()).any(|grant| grant.mana_reads_pt)
        || !no_mana_text(object)
            && object_rows(catalog, object).is_none_or(|rows| {
                (rows.possible()).any(|rows| rows.mana.iter().any(mana_reads_pt))
            })
}

/// What the seat's view lets a payment change: whether anything can put
/// counters. Which sources read power is [`ManaTaps::power_readers`]' to say.
pub(super) fn board_reads(
    catalog: &Catalog,
    view: &PermittedView,
    emblems: &[AbilityRows<'_>],
    work: &mut Work,
) -> Option<BoardReads> {
    let mut board = BoardReads::default();
    for rows in emblems {
        rows_read(rows, &mut board, work)?;
    }
    let present = |o: &&VisibleObject| relevant_zone(&o.zone) && !o.phased_out;
    for object in view.objects.iter().filter(present) {
        work.charge(1)?;
        if !no_mana_text(object) {
            for rows in object_rows(catalog, object)?.possible() {
                rows_read(&rows, &mut board, work)?;
            }
        }
    }
    // CR 615.5: the view doesn't say whether a shield's follow-up puts
    // counters, so any shield may.
    board.counters_move |= view
        .effects
        .iter()
        .any(|effect| effect.kind == VisibleEffectKind::PreventDamage);
    Some(board)
}

/// Adds whether one holder's abilities can put counters.
fn rows_read(rows: &AbilityRows<'_>, board: &mut BoardReads, work: &mut Work) -> Option<()> {
    for ability in rows.statics {
        work.charge(1)?;
        board.counters_move |= damage_moves_counters(&ability.effect);
    }
    Some(())
}

pub(super) fn relevant_zone(zone: &Zone) -> bool {
    match zone {
        Zone::Battlefield | Zone::Graveyard { .. } | Zone::Stack | Zone::Command { .. } => true,
        Zone::Hand { .. } | Zone::Library { .. } | Zone::Exile => false,
    }
}

pub(super) fn functions_in(functioning: FunctioningZone, zone: &Zone) -> bool {
    match functioning {
        FunctioningZone::Battlefield => *zone == Zone::Battlefield,
        FunctioningZone::Graveyard => matches!(zone, Zone::Graveyard { .. }),
        FunctioningZone::Stack => *zone == Zone::Stack,
        FunctioningZone::Hand => matches!(zone, Zone::Hand { .. }),
        FunctioningZone::Exile => *zone == Zone::Exile,
        FunctioningZone::Any => true,
        // CR 114.4: only an emblem's abilities, never an object's.
        FunctioningZone::Command => false,
    }
}
