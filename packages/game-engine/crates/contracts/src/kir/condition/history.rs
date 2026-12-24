//! Turn-history and committed-cast condition admission.
use crate::Quantity;
use crate::kir::{
    Amount, Cmp, EventPattern, HistoryAggregate, HistoryEvent, HistoryField, HistoryPlayer,
    HistoryQuery, HistoryReader, HistoryWindow, HistoryZone, KirError,
};

use super::{Checker, CondSite, require, unread};

impl Checker<'_> {
    /// CR 500, 601.2i: turn history the site's reader measures.
    pub(super) fn history(&self, query: &HistoryQuery) -> Result<(), KirError> {
        if matches!(query.player, HistoryPlayer::BoundVar { .. })
            && !matches!(self.site, CondSite::Resolution { .. })
        {
            return Err(unread("history:bound_player"));
        }
        if *query == HistoryQuery::temptations()
            && matches!(
                self.site,
                CondSite::Trigger { .. } | CondSite::Resolution { .. } | CondSite::Rule { .. }
            )
        {
            return Ok(());
        }
        match self.site {
            // CR 400.7d, 601.2h, 603.4, 608.2h: a trigger on a cast, or on its
            // source entering, reads what that spell's cast recorded.
            CondSite::Trigger { pattern } if query.cast_number() => {
                require(
                    query.named_cast().is_none()
                        && (*pattern == EventPattern::self_enters()
                            || matches!(pattern, EventPattern::Cast { .. })),
                    "committed_cast",
                )?;
                query.check_at(super::HistoryReader::Trigger)
            }
            // CR 611.3a: the controller's own history, read continuously.
            CondSite::Static { .. } => require(query.static_read(), "history"),
            // CR 903.8: casts from the command zone, or a turn window.
            CondSite::Rule { .. } if query.command_zone_casts() => Ok(()),
            // CR 608.2i, 800.4i: damage already dealt to one opponent
            // still counts if they left the game before resolution.
            CondSite::Resolution { .. } => {
                require(
                    query.window == HistoryWindow::Turn
                        && query.event.sampled()
                        && match query.player {
                            HistoryPlayer::Controller | HistoryPlayer::BoundVar { .. } => true,
                            HistoryPlayer::Opponents => {
                                matches!(query.event, HistoryEvent::Damage { .. })
                                    && matches!(
                                        query.aggregate,
                                        HistoryAggregate::Exists {}
                                            | HistoryAggregate::MaxPerPlayer {
                                                field: Some(HistoryField::Amount {})
                                            }
                                    )
                            }
                            HistoryPlayer::Any
                            | HistoryPlayer::EventPlayer
                            | HistoryPlayer::CandidateController => false,
                        },
                    "history",
                )?;
                self.turn_history(query, HistoryReader::Shared)
            }
            CondSite::Entry | CondSite::Duration { .. } => Err(unread("history")),
            CondSite::Trigger { .. } => self.turn_history(query, HistoryReader::Trigger),
            CondSite::Activation { .. } | CondSite::SpellAnnouncement | CondSite::Rule { .. } => {
                require(
                    !matches!(query.aggregate, HistoryAggregate::DistinctDefenders {}),
                    "history",
                )?;
                let names_source = matches!(&query.event,
                    HistoryEvent::Discard { card, .. } if !card.is_empty());
                require(
                    !names_source || matches!(self.site, CondSite::Activation { source: true }),
                    "history",
                )?;
                let reader = match self.site {
                    CondSite::SpellAnnouncement => HistoryReader::Announcement,
                    _ => HistoryReader::Activation,
                };
                self.turn_history(query, reader)
            }
        }
    }

    /// CR 500: a turn-relative window over the controller's seats.
    fn turn_history(&self, query: &HistoryQuery, reader: HistoryReader) -> Result<(), KirError> {
        require(
            matches!(
                query.window,
                HistoryWindow::Turn | HistoryWindow::PreviousTurn | HistoryWindow::Combat
            ) && match query.player {
                HistoryPlayer::CandidateController | HistoryPlayer::EventPlayer => false,
                HistoryPlayer::BoundVar { .. } => reader == HistoryReader::Shared,
                HistoryPlayer::Any | HistoryPlayer::Controller | HistoryPlayer::Opponents => true,
            },
            "history",
        )?;
        query.check_at(reader)
    }

    /// CR 400.7d, 601.2, 603.4, 707.10: a cast trigger reads its event's
    /// cast. Self-entry reads the completing spell for a positive paid
    /// cost test and the cast for origin or mana.
    pub(super) fn committed_cast(
        &self,
        query: &HistoryQuery,
        value: &Quantity,
        negated: bool,
    ) -> Result<(), KirError> {
        let paid = !negated
            && query
                .paid_options()
                .is_some_and(|paid| *query == HistoryQuery::paid_cost(paid.clone()));
        let pattern = match self.site {
            CondSite::Trigger { pattern } => pattern,
            // CR 400.7d, 607.2i: a permanent's own static reads what the
            // spell that became it paid.
            CondSite::Static { .. } if paid && *value == Quantity::from(1) => return Ok(()),
            _ => return Err(unread("committed_cast")),
        };
        let own_entry = *pattern == EventPattern::self_enters()
            && (*query == HistoryQuery::own_cast()
                || (!negated && *query == HistoryQuery::own_cast_from(HistoryZone::OwnHand)));
        let own_paid = paid
            && (pattern.reads_own_payment() || matches!(pattern, EventPattern::StepBegins { .. }));
        let event_paid = matches!(pattern, EventPattern::Cast { .. }) && paid;
        require(
            *value == Quantity::from(1) && (own_entry || own_paid || event_paid),
            "committed_cast",
        )?;
        query.check_at(HistoryReader::Trigger)
    }
}

/// A committed-cast comparison: at least a number of casts.
pub(super) fn committed_cast<'a>(
    left: &'a Amount,
    cmp: Cmp,
    right: &'a Amount,
) -> Option<(&'a HistoryQuery, &'a Quantity)> {
    match (left, right) {
        (Amount::History { query }, Amount::Fixed { value })
            if query.window == HistoryWindow::CommittedCast && cmp == Cmp::AtLeast =>
        {
            Some((query, value))
        }
        (Amount::History { query }, _) | (_, Amount::History { query })
            if query.window == HistoryWindow::CommittedCast =>
        {
            // Any other shape is rejected by `history`.
            None
        }
        _ => None,
    }
}
