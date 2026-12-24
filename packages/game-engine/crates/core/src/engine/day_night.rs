//! CR 732: day and night. The rules that set the one designation the whole
//! game has (the untap step's check, daybound, nightbound and effects), and
//! the turning of daybound and nightbound permanents that follows it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use history_query::HistoryFact;
use mtg_contracts::{KeywordAbility, kir::DayNight};

/// CR 702.145: whether `object` has daybound or nightbound now. Only
/// copiable values give either, so a game whose cards print neither has none.
pub(super) fn bound(txn: &RulesTxn, object: ObjectId) -> Result<Option<KeywordAbility>, String> {
    if !txn.card_index.data.has_day_night {
        return Ok(None);
    }
    let printed = &txn.copiable_definition(object)?.keywords;
    for keyword in [KeywordAbility::Daybound, KeywordAbility::Nightbound] {
        if printed.has(keyword) && txn.has_keyword(object, keyword)? {
            return Ok(Some(keyword));
        }
    }
    Ok(None)
}

/// CR 702.145b: whether `card` would enter transformed because it is night. A
/// token isn't a card: a copy enters as it is and turns at once (CR 702.145c).
pub(super) fn enters_turned(txn: &RulesTxn, card: CardId) -> Result<bool, String> {
    Ok(txn.card_index.data.has_day_night
        && txn.state.rules.day_night == Some(DayNight::Night)
        && !txn.state.rules.tokens.contains_key(&card)
        && may_enter_turned(txn.physical_definition(card)?))
}

/// Whether `card` enters with its back face up at night, although it was cast
/// as its front.
pub(super) fn may_enter_turned(card: &Definition) -> bool {
    card.keywords.has(KeywordAbility::Daybound)
}

/// CR 732.1: it becomes day or night. Nothing happens if it already is.
pub(super) fn set(txn: &mut RulesTxn, to: DayNight, cause: BatchCause) -> Result<(), String> {
    if txn.state.rules.day_night != Some(to) {
        let proposed = ProposedEvent::SetDayNight { to };
        txn.commit_batch(cause, EventGroup::Occurrence { proposed })?;
    }
    Ok(())
}

/// CR 614.1c, 732.1: "as this enters, if it's neither day nor night, it
/// becomes day". From neither nothing changes that a trigger could see.
pub(super) fn settle_entry(txn: &mut RulesTxn, id: ObjectId) -> Result<(), String> {
    use mtg_contracts::kir::StaticEffect;
    if txn.state.rules.day_night.is_some()
        || !(txn.copiable_definition(id)?.static_abilities.iter())
            .any(|ability| matches!(ability.effect, StaticEffect::DayOnEntry {}))
        || txn.printed_abilities_lost(id)?
    {
        return Ok(());
    }
    txn.rules_mut().day_night = Some(DayNight::Day);
    if let Some(events) = &mut txn.table_events {
        events.push(publish::table_events::Beat::DayNight(DayNight::Day));
    }
    Ok(())
}

/// CR 502.2, 732.2: the untap step's second turn-based action reads what the
/// previous turn's active player cast in that turn, even if they have left.
pub(super) fn check_previous_turn(txn: &mut RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let (Some(now), Some(player)) = (rules.day_night, rules.previous_turn_owner) else {
        return Ok(());
    };
    let turn = rules.turn.number.saturating_sub(1);
    let casts = (rules.history.records.iter())
        .filter(|row| row.turn == turn && row.player == player)
        .filter(|row| matches!(row.fact, HistoryFact::Cast { .. }))
        .count();
    match (now, casts) {
        (DayNight::Day, 0) => set(txn, DayNight::Night, BatchCause::DayNight),
        (DayNight::Night, 2..) => set(txn, DayNight::Day, BatchCause::DayNight),
        _ => Ok(()),
    }
}

/// CR 702.145c-d, f-g: what daybound and nightbound do "any time" it applies,
/// between two rule steps and never as a state-based action. Whether anything
/// happened. Each wave turns permanents towards the designation, which stays,
/// so no permanent turns twice and the waves end.
pub(super) fn follow(txn: &mut RulesTxn) -> Result<bool, String> {
    if !txn.card_index.data.has_day_night
        || matches!(
            txn.state.rules.frame,
            Frame::Finished { .. } | Frame::Draw | Frame::Fault { .. }
        )
    {
        return Ok(false);
    }
    let mut acted = false;
    loop {
        let mut found = vec![];
        for permanent in txn.state.rules.objects.values() {
            if permanent.present_on_battlefield()
                && let Some(keyword) = bound(txn, permanent.id)?
            {
                found.push((permanent, keyword));
            }
        }
        let Some(now) = txn.state.rules.day_night else {
            if found.is_empty() {
                return Ok(acted);
            }
            let day = (found.iter()).any(|(_, keyword)| *keyword == KeywordAbility::Daybound);
            let to = if day { DayNight::Day } else { DayNight::Night };
            set(txn, to, BatchCause::DayNight)?;
            acted = true;
            continue;
        };
        let (keyword, face) = match now {
            DayNight::Day => (KeywordAbility::Nightbound, CardFace::Back),
            DayNight::Night => (KeywordAbility::Daybound, CardFace::Front),
        };
        let mut occurrences = vec![];
        for (permanent, has) in found {
            if has == keyword
                && permanent.face() == face
                && faces::turned(txn, permanent)?.is_some()
                && !faces::held_by_rule(txn, permanent.id)?
            {
                occurrences.push(ProposedEvent::ChangeFace {
                    object: permanent.id,
                    change: FaceChange::OtherPrintedFace,
                    x: None,
                });
            }
        }
        if occurrences.is_empty() {
            return Ok(acted);
        }
        txn.commit_batch(
            BatchCause::DayNight,
            EventGroup::Simultaneous { occurrences },
        )?;
        acted = true;
    }
}
