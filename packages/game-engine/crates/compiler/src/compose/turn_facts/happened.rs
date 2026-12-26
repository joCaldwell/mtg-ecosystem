//! What one printed look back says: its act, who and what took part, and when.
//! Every reader of [`ast::Happened`] names the parts it reads through
//! [`only`], so a part no query keeps refuses the whole clause (CR 608.2i).

use mtg_contracts::kir::{HistoryPlayer, HistoryWindow};

use super::one_player;
use crate::ast::{self, Happened, HappenedThing, HappenedWho};

/// A part of a look back the committed record can't answer.
pub(crate) fn refusal(said: &Happened, why: &str) -> String {
    format!("history:{}:{why}", said.act.as_str())
}

/// The parts `said` prints, besides its act and period. The destructure is
/// exhaustive, so a new part must be named here before any query reads it.
fn parts(said: &Happened) -> Vec<&'static str> {
    let Happened {
        act: _,
        during: _,
        scope,
        who,
        what,
        other,
        under,
        from,
        not_from,
        to,
        zone,
        when,
        damage,
        excess,
        counter,
        measure,
        comparison,
        group_constraints,
        ordinal,
        excluding,
        event,
    } = said;
    [
        ("scope", scope.is_some()),
        ("who", who.is_some()),
        ("what", what.is_some()),
        ("other", other.is_some()),
        ("under", under.is_some()),
        ("from", from.is_some()),
        ("not_from", not_from.is_some()),
        ("to", to.is_some()),
        ("zone", zone.is_some()),
        ("when", when.is_some()),
        ("damage", damage.is_some()),
        ("excess", excess.is_some()),
        ("counter", counter.is_some()),
        ("measure", measure.is_some()),
        ("comparison", comparison.is_some()),
        ("group_constraints", group_constraints.is_some()),
        ("ordinal", ordinal.is_some()),
        ("excluding", excluding.is_some()),
        ("event", event.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, printed)| printed.then_some(name))
    .collect()
}

/// Refuses the first part of `said` its reader does not take.
pub(crate) fn only(said: &Happened, read: &[&str]) -> Result<(), &'static str> {
    match parts(said).into_iter().find(|part| !read.contains(part)) {
        Some(unread) => Err(unread),
        None => Ok(()),
    }
}

pub(crate) fn window(said: &Happened) -> Result<HistoryWindow, &'static str> {
    use ast::HappenedPeriod as Period;
    Ok(match said.during.as_deref() {
        Some(Period::ThisTurn) => HistoryWindow::Turn,
        Some(Period::LastTurn) => HistoryWindow::PreviousTurn,
        Some(Period::ThisCombat) => HistoryWindow::Combat,
        Some(Period::ThisGame) => HistoryWindow::Game,
        _ => return Err("window"),
    })
}

/// Whom `who` names, and whether what is said is said of some one of them:
/// "an opponent", where nobody named and "your opponents" are all together.
/// `member` is the player an enclosing description tests.
pub(super) fn player(
    who: Option<&HappenedWho>,
    member: Option<HistoryPlayer>,
) -> Option<(HistoryPlayer, bool)> {
    Some(match who {
        None => (HistoryPlayer::Any, false),
        Some(HappenedWho::Candidate) => (member?, false),
        Some(HappenedWho::PlayerRef(who)) if matches!(**who, ast::PlayerRef::EachOpponent(_)) => {
            (HistoryPlayer::Opponents, false)
        }
        Some(HappenedWho::PlayerRef(who))
            if matches!(
                **who,
                ast::PlayerRef::ThatPlayer(_)
                    | ast::PlayerRef::They(_)
                    | ast::PlayerRef::ThePlayer(_)
            ) =>
        {
            (member?, false)
        }
        Some(HappenedWho::PlayerRef(who)) => (one_player(who)?, true),
    })
}

/// "Your opponents have lost": one total of them all, which only a number is.
pub(super) fn together(said: &Happened) -> bool {
    let all = |who: &ast::PlayerRef| matches!(who, ast::PlayerRef::EachOpponent(_));
    matches!(said.who.as_deref(), Some(HappenedWho::PlayerRef(who)) if all(who))
        || matches!(other(said, ast::HappenedOtherRole::Recipient),
            Some(HappenedThing::Player(to)) if all(&to.who))
}

/// The one thing a clause names, where it names one.
pub(crate) fn named(thing: Option<&HappenedThing>) -> Option<&ast::ObjectRef> {
    match thing? {
        HappenedThing::Object(one) => match one.what.as_ref() {
            ast::HappenedThingObjectWhat::ObjectRef(what) => Some(what),
            ast::HappenedThingObjectWhat::AffectedObject(_) => None,
        },
        _ => None,
    }
}

/// The description of whatever took part.
pub(crate) fn described(thing: Option<&HappenedThing>) -> Option<&ast::ObjectFilter> {
    match thing? {
        HappenedThing::Filter(one) => Some(&one.filter),
        _ => None,
    }
}

pub(crate) fn is_candidate(thing: Option<&HappenedThing>) -> bool {
    matches!(thing, Some(HappenedThing::Candidate(_)))
}

/// What an earlier step of the same resolution did (CR 608.2c), of the act
/// `act` and with no part but `read`: never the whole turn's record.
fn this_way(said: &Happened, act: ast::HappenedAct, read: &[&str]) -> bool {
    said.act == act
        && said.scope == Some(ast::ObjectRelationEventResultScope::ThisWay)
        && said.during.is_none()
        && only(said, read).is_ok()
}

/// CR 701.23a: who "searched their library this way", and which zone.
pub(crate) fn searched(said: &Happened) -> Option<(&HappenedWho, &ast::ZoneRef)> {
    this_way(said, ast::HappenedAct::Search, &["scope", "who", "zone"])
        .then(|| Some((said.who.as_deref()?, said.zone.as_deref()?)))?
}

/// "Dealt damage this way", of the described object.
pub(crate) fn damaged_this_way(said: &Happened) -> bool {
    this_way(said, ast::HappenedAct::DealDamage, &["scope", "other"])
        && is_candidate(other(said, ast::HappenedOtherRole::Recipient))
}

/// "That weren't cast this way", of the described card.
pub(crate) fn uncast_this_way(said: &Happened) -> bool {
    this_way(
        said,
        ast::HappenedAct::Cast,
        &["scope", "what", "comparison"],
    ) && is_candidate(said.what.as_deref())
        && never(said) == Some(true)
}

/// The other participant, in the role the act gives it.
pub(crate) fn other(said: &Happened, role: ast::HappenedOtherRole) -> Option<&HappenedThing> {
    let other = said.other.as_deref()?;
    (other.role == role).then_some(&other.thing)
}

/// "That didn't": no such event at all.
pub(crate) fn never(said: &Happened) -> Option<bool> {
    match said.comparison.as_deref().map(super::fixed_comparison) {
        None => Some(false),
        Some(Some((mtg_contracts::kir::Cmp::Exactly, 0))) => Some(true),
        Some(_) => None,
    }
}
