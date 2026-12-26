//! What one printed event says, as the event it lowers to (CR 603.2). Each
//! act takes out the fields it reads; the first field left over refuses the
//! event, and [`kir::check_event`] refuses what the act's row doesn't have.

use mtg_contracts::kir::{
    self, AbilitySort, AttackDetail, Cond, Detail, EventAct, EventCause, EventGroupBy, Happening,
    MarkIs, MarkName, Much, SplitHalf,
};

use super::subject;
use crate::ast::{self, HappenedAct as Act, HappenedDetail as Said, HappenedThing};
use crate::compose::{
    Atom, Card, CardKind, Context, Failure, KeywordAbility, PlayerExpr, Pred, Ref, control,
    planeswalker_controller, present_fields, trigger_field,
};
use crate::operands::{Printed, Thing, event_player, one_filter};
use crate::rules::cast_origin;
use ast::ZoneRefOwner as Owner;

/// The act the rules core tells, where one act is one of its own.
pub(crate) fn act(printed: Act) -> Option<EventAct> {
    Some(match printed {
        Act::Attacks => EventAct::Attacks,
        Act::DeclaresAttack => EventAct::DeclaresAttack,
        Act::AttacksUnblocked => EventAct::AttacksUnblocked,
        Act::Blocks => EventAct::Blocks,
        Act::BecomesBlocked => EventAct::BecomesBlocked,
        Act::DealsDamage => EventAct::DealsDamage,
        Act::IsDealtDamage => EventAct::IsDealtDamage,
        Act::DamagePrevented => EventAct::DamagePrevented,
        Act::GainsLife => EventAct::GainsLife,
        Act::LosesLife => EventAct::LosesLife,
        Act::Enters => EventAct::Enters,
        Act::Dies => EventAct::Dies,
        Act::Leaves => EventAct::Leaves,
        Act::LeavesWithoutDying => EventAct::LeavesWithoutDying,
        Act::IsCreated => EventAct::IsCreated,
        Act::Draws => EventAct::Draws,
        Act::Discards => EventAct::Discards,
        Act::Mills => EventAct::Mills,
        Act::Sacrifices | Act::Exploits => EventAct::Sacrifices,
        Act::Casts => EventAct::Casts,
        Act::Copies => EventAct::Copies,
        Act::Plays => EventAct::Plays,
        Act::Activates => EventAct::Activates,
        Act::BecomesTarget => EventAct::BecomesTarget,
        Act::Expends => EventAct::Expends,
        Act::CommitsCrime => EventAct::CommitsCrime,
        Act::BecomesTapped => EventAct::BecomesTapped,
        Act::BecomesUntapped => EventAct::BecomesUntapped,
        Act::TapsForMana => EventAct::TapsForMana,
        Act::Exerts => EventAct::Exerts,
        Act::CountersPut => EventAct::CountersPut,
        Act::CountersRemoved => EventAct::CountersRemoved,
        Act::GainsMark => EventAct::GainsMark,
        Act::Attached => EventAct::Attached,
        Act::Unattached => EventAct::Unattached,
        Act::TurnedFaceUp => EventAct::TurnedFaceUp,
        Act::Transforms => EventAct::Transforms,
        Act::Mutates => EventAct::Mutates,
        Act::Explores => EventAct::Explores,
        Act::Connives => EventAct::Connives,
        Act::Scries => EventAct::Scries,
        Act::Surveils => EventAct::Surveils,
        Act::Searches => EventAct::Searches,
        Act::Shuffles => EventAct::Shuffles,
        Act::Proliferates => EventAct::Proliferates,
        Act::Tempts | Act::ChoosesRingBearer => EventAct::Tempts,
        Act::CompletesDungeon => EventAct::CompletesDungeon,
        Act::WinsClash => EventAct::WinsClash,
        Act::FlipsCoin => EventAct::FlipsCoin,
        Act::DayNightChanges => EventAct::DayNightChanges,
        // Told by where the card comes from and goes to ([`Event::moves`]).
        Act::Moves => EventAct::Moves,
        Act::PaysLife
        | Act::IsCountered
        | Act::Cranks
        | Act::BecomesCrewed
        | Act::PhasesIn
        | Act::PhasesOut
        | Act::GainsControl
        | Act::LosesControl
        | Act::Fights
        | Act::Evolves
        | Act::Trains
        | Act::Enlists
        | Act::Mentors
        | Act::Investigates
        | Act::Forages
        | Act::CollectsEvidence
        | Act::Foretells
        | Act::Discovers
        | Act::ManifestsDread
        | Act::Waterbends
        | Act::OpensAttraction
        | Act::VisitsAttraction
        | Act::GivesGift
        | Act::SolvesCase
        | Act::PutsSticker
        | Act::PaysUpkeep
        | Act::FinalChapter
        | Act::Clashes
        | Act::RollsDice
        | Act::FinishesVote
        | Act::LosesGame
        | Act::StaticApplied => return None,
    })
}

fn you() -> PlayerExpr {
    PlayerExpr::you(Context::Triggered)
}

fn creature() -> Atom {
    Atom::Type {
        kind: CardKind::Creature,
    }
}

/// One printed event, or one of the things it says it of: what is left to
/// read of it.
struct Event<'a> {
    card: &'a Card<'a>,
    act: Act,
    left: ast::HappenedFields<'a>,
}

type Read<T> = Result<T, Failure>;

/// The events `of` says, one for each kind of thing it may happen to. `what`
/// and `other` are the one of a printed list this reads. `each`: "one or
/// more" is read of each (CR 603.2c).
pub(super) fn happening<'a>(
    card: &'a Card<'a>,
    of: &'a ast::Happened,
    [what, other]: [Option<&'a HappenedThing>; 2],
    each: bool,
) -> Read<Vec<Happening>> {
    let mut left = of.fields();
    left.what = what;
    if each {
        left.together = None;
    }
    // CR 603.2: read apart from the event, by [`super::asked`].
    (left.while_true, left.ordinal, left.not_ordinal) = (None, None, None);
    let mut event = Event {
        card,
        act: of.act,
        left,
    };
    let when = (event.left.when.take())
        .map(|when| during(when).ok_or_else(|| event.no("when")))
        .transpose()?;
    let mut events = event.lower(act(of.act).ok_or_else(|| event.no("unlowered"))?, other)?;
    if let Some(field) = event.left.left().next() {
        return Err(event.no(field));
    }
    for one in &mut events {
        one.when.clone_from(&when);
    }
    Ok(events)
}

/// CR 102.1, 500.1, 505.1, 506.1: "during your turn", "during combat", "during
/// your main phase". "Their turn" is that of the player who acts.
fn during(when: &ast::HappenedWhen) -> Option<Box<Cond>> {
    use ast::{HappenedWhenWhose as Whose, PhaseName, TurnOwner as Of};
    let whose = match when.whose.as_deref() {
        None => None,
        Some(Whose::TurnOwner(Of::Your)) => Some(you()),
        Some(Whose::TurnOwner(Of::Opponent | Of::EachOpponent)) => {
            Some(PlayerExpr::opponents(Context::Triggered))
        }
        Some(Whose::TurnOwner(Of::EventPlayer)) => Some(PlayerExpr::Is {
            who: Ref::EventPlayer {
                role: kir::EventPlayerRole::Actor,
            },
        }),
        Some(_) => return None,
    };
    let phase = |phase| Cond::CurrentPhase {
        phase,
        ordinal: None,
    };
    let phase = match when.phase {
        PhaseName::Turn => None,
        PhaseName::Main => Some(phase(kir::PhaseKind::Main)),
        PhaseName::Combat => Some(phase(kir::PhaseKind::Combat)),
        _ => return None,
    };
    Some(Box::new(match (phase, whose.map(Happening::turn_of)) {
        (None, None) => return None,
        (Some(one), None) | (None, Some(one)) => one,
        (Some(phase), Some(turn)) => Cond::All {
            conditions: vec![turn, phase],
        },
    }))
}

impl<'a> Event<'a> {
    fn no(&self, field: &str) -> Failure {
        trigger_field(self.act.as_str(), field)
    }

    /// The participant who did it, if one is printed.
    fn actor(&mut self) -> Read<Option<PlayerExpr>> {
        (self.left.who.take())
            .map(|who| match who {
                ast::HappenedWho::PlayerRef(who) => event_player(who),
                ast::HappenedWho::Candidate => None,
            })
            .map(|who| who.ok_or_else(|| self.no("who")))
            .transpose()
    }

    fn who(&mut self) -> Read<PlayerExpr> {
        self.actor()?.ok_or_else(|| self.no("who"))
    }

    fn only_you(&mut self) -> Read<PlayerExpr> {
        (Some(self.who()?).filter(PlayerExpr::is_you)).ok_or_else(|| self.no("who"))
    }

    fn thing(&mut self) -> Read<&'a HappenedThing> {
        self.left.what.take().ok_or_else(|| self.no("what"))
    }

    /// The permanent it happened to.
    fn permanent(&mut self) -> Read<Pred> {
        let what = self.thing()?;
        self.is(what, "what")
    }

    fn is(&self, thing: &'a HappenedThing, field: &str) -> Read<Pred> {
        match (object(thing), thing) {
            (Some(what), _) => subject(self.card, what),
            (None, HappenedThing::Filter(any)) => {
                Printed::event().describe(&any.filter, Thing::Permanent)
            }
            _ => Err(self.no(field)),
        }
    }

    /// The filter of a card, printed as a card.
    fn moved_card(&mut self) -> Read<Pred> {
        let what = self.thing()?;
        let is_card = |one: &ast::ObjectFilter| one.cls == Some(ast::ObjectFilterCls::Card);
        let card = filter(what).filter(|one| {
            is_card(one)
                || one
                    .any_of
                    .as_ref()
                    .is_some_and(|any| any.iter().all(is_card))
        });
        Printed::event().describe(card.ok_or_else(|| self.no("what"))?, Thing::Card(None))
    }

    /// CR 108.2, 111.6-8, 704.5d-e: a token or copy can reach a graveyard
    /// before state-based actions, and is no card.
    fn real_card(&mut self) -> Read<Pred> {
        let mut card = self.moved_card()?;
        card.0.push(Atom::isnt(Atom::Token));
        Ok(card)
    }

    fn other(&mut self, other: Option<&'a HappenedThing>) -> Read<Option<&'a HappenedThing>> {
        match self.left.other {
            None => Ok(None),
            Some(printed) if printed.together.is_none() && printed.comparison.is_none() => {
                self.left.other = None;
                Ok(other)
            }
            Some(_) => Err(self.no("other")),
        }
    }

    /// "Your" zones are the ability controller's, whoever acts.
    fn origin(&mut self, field: &str) -> Read<Option<kir::HistoryZone>> {
        use ast::ObjectRelationZoneChangeFrom as From;
        let zone = match field {
            "not_from" => self.left.not_from.take(),
            _ => match self.left.from.take() {
                Some(From::Anywhere) => return Err(self.no(field)),
                Some(From::ZoneRef(zone)) => Some(&**zone),
                None => None,
            },
        };
        let origin = |zone: &ast::ZoneRef| match (zone.zone, zone.owner.as_deref()) {
            _ if zone.position.is_some() || zone.depth.is_some() => None,
            (ast::Zone::Library, Some(Owner::Your)) => Some(kir::HistoryZone::OwnLibrary),
            // CR 109.5: of the player who acts.
            (ast::Zone::Hand, Some(Owner::Their)) if field == "not_from" => {
                Some(kir::HistoryZone::TheirHand)
            }
            _ => cast_origin(zone),
        };
        zone.map(|zone| origin(zone).ok_or_else(|| self.no(field)))
            .transpose()
    }

    /// Of an entry itself (CR 110.5b, 603.6a), so a later tap changes nothing.
    fn entering(&mut self) -> Read<Option<Atom>> {
        use ast::HappenedDetailEnteringAs as As;
        let Some(Said::Entering(entering)) = self.left.detail else {
            return Ok(None);
        };
        self.left.detail = None;
        match entering.r#as {
            As::Tapped => Ok(Some(Atom::Tapped)),
            As::Untapped => Ok(Some(Atom::Untapped)),
            As::Transformed => Err(self.no("transformed")),
        }
    }

    fn damage(&mut self) -> kir::DamageKindFilter {
        match self.left.damage.take() {
            None => kir::DamageKindFilter::All,
            Some(ast::HappenedDamage::Combat) => kir::DamageKindFilter::Combat,
            Some(ast::HappenedDamage::Noncombat) => kir::DamageKindFilter::Noncombat,
        }
    }

    /// CR 603.2c: "one or more" is one occurrence for each simultaneous event.
    fn together(&mut self, event: Happening) -> Happening {
        match self.left.together.take() {
            Some(_) => event.together(EventGroupBy::Event),
            None => event,
        }
    }

    fn lower(&mut self, act: EventAct, other: Option<&'a HappenedThing>) -> Read<Vec<Happening>> {
        let event = match self.act {
            Act::Moves => return self.moves(),
            Act::Plays => return self.plays(),
            Act::Attacks => self.attacks()?,
            Act::DeclaresAttack => self.declares()?,
            Act::AttacksUnblocked => self.unblocked()?,
            Act::Blocks => self.blocks([act, EventAct::BlocksCreature], other)?,
            Act::BecomesBlocked => self.blocks([act, EventAct::BecomesBlockedByCreature], other)?,
            Act::DealsDamage => return self.deals_damage(other),
            Act::IsDealtDamage => self.dealt_damage()?,
            Act::DamagePrevented => match self.thing()? {
                HappenedThing::Player(to) => act
                    .happens()
                    .to_player(event_player(&to.who).ok_or_else(|| self.no("what"))?),
                _ => return Err(self.no("what")),
            },
            Act::Enters => {
                let status = self.entering()?;
                let (from, not_from) = (self.origin("from")?, self.origin("not_from")?);
                let mut object = self.permanent()?;
                object.0.extend(status);
                let object = self.under(object)?;
                self.together(act.of(object).from(from).not_from(not_from))
            }
            Act::Dies | Act::Leaves | Act::LeavesWithoutDying => {
                let object = self.permanent()?;
                let object = self.under(object)?;
                self.together(act.of(object))
            }
            Act::IsCreated => {
                // CR 111.2, 111.13, 701.7a: the creator owns each token it
                // creates; a resolving spell copy isn't created.
                let player = self.only_you()?;
                let mut object = self.permanent()?;
                if !object.0.contains(&Atom::Token) {
                    object.0.push(Atom::Token);
                }
                object.0.push(Atom::OwnedBy { player });
                self.together(act.of(object))
            }
            Act::Discards => self.discards()?,
            Act::Mills => {
                // CR 603.2c: "you mill one or more" are that player's, "one or
                // more are milled" whoever milled them.
                let who = self.actor()?;
                let event = act.of(self.moved_card()?);
                let by = match &who {
                    Some(_) => EventGroupBy::Actor,
                    None => EventGroupBy::Event,
                };
                let event = event.who(who.unwrap_or(PlayerExpr::EachPlayer));
                match self.left.together.take() {
                    Some(_) => event.together(by),
                    None => event,
                }
            }
            Act::Exploits => {
                // CR 702.110b: the sacrifice its controller makes.
                let by = self.permanent()?;
                let sacrificed = self.other(other)?.ok_or_else(|| self.no("other"))?;
                (act.of(self.is(sacrificed, "other")?))
                    .who(PlayerExpr::EachPlayer)
                    .because(EventCause::During {
                        act: EventAct::Exploits,
                        by,
                    })
            }
            Act::Exerts => {
                // CR 701.43a, c: only its controller exerts a permanent.
                let player = self.only_you()?;
                let mut object = self.permanent()?;
                object.0.push(Atom::ControlledBy { player });
                act.of(object)
            }
            Act::Casts | Act::Copies => {
                let who = self.who()?;
                let spell = self.spell(&who)?;
                let (from, not_from) = (self.origin("from")?, self.origin("not_from")?);
                act.of(spell).who(who).from(from).not_from(not_from)
            }
            Act::Activates => self.activates()?,
            Act::BecomesTarget => {
                // CR 115.1: who controls what targets it.
                let by = self.left.by.take().and_then(|by| targeting(by).transpose());
                let (who, kind, spell) = by.ok_or_else(|| self.no("by"))??;
                let event = match self.thing()? {
                    HappenedThing::Player(to) => act
                        .happens()
                        .to_player(event_player(&to.who).ok_or_else(|| self.no("what"))?),
                    what => act.of(self.is(what, "what")?),
                };
                event
                    .who(who)
                    .because(EventCause::Targeting { kind, spell })
            }
            Act::BecomesTapped => {
                let event = act.of(self.permanent()?);
                match self.left.detail.take() {
                    None => self.together(event),
                    // CR 702.122b, 702.171c: tapped to crew or saddle that.
                    Some(Said::Keyword(paid)) => {
                        let paid = match paid.keyword {
                            ast::HappenedDetailKeywordKeyword::Crew => KeywordAbility::Crew,
                            ast::HappenedDetailKeywordKeyword::Saddle => KeywordAbility::Saddle,
                            _ => return Err(self.no("detail")),
                        };
                        let source = self.other(other)?.ok_or_else(|| self.no("other"))?;
                        event.other(self.is(source, "other")?).detail(Detail::Tap {
                            produced: None,
                            any_ability: false,
                            paid: Some(paid),
                        })
                    }
                    Some(_) => return Err(self.no("detail")),
                }
            }
            Act::TapsForMana => {
                let who = self.actor()?.unwrap_or(PlayerExpr::EachPlayer);
                let event = act.of(self.permanent()?).who(who);
                match self.left.detail.take() {
                    None => event,
                    Some(Said::Mana(mana)) => event.detail(Detail::Tap {
                        produced: (mana.produced.as_deref())
                            .map(|produced| self.produced(produced))
                            .transpose()?,
                        any_ability: mana.any_ability.is_some(),
                        paid: None,
                    }),
                    Some(_) => return Err(self.no("detail")),
                }
            }
            Act::CountersPut | Act::CountersRemoved => self.counters(act)?,
            Act::GainsMark => self.mark()?,
            Act::Attached | Act::Unattached => {
                let host = self.other(other)?.ok_or_else(|| self.no("other"))?;
                act.of(self.permanent()?).other(self.is(host, "other")?)
            }
            Act::Transforms => {
                // CR 701.27f: tested right after it turned over, so the face an
                // ability names as its own is up whenever it can trigger.
                let mut object = self.permanent()?;
                match self.left.detail.take() {
                    None => {}
                    Some(Said::Into(into)) => match &*into.into {
                        ast::HappenedDetailIntoInto::ObjectFilter(into) => object
                            .0
                            .extend(Printed::event().describe(into, Thing::Permanent)?.0),
                        ast::HappenedDetailIntoInto::SourceFace if object == Pred::source() => {}
                        _ => return Err(self.no("detail")),
                    },
                    Some(_) => return Err(self.no("detail")),
                }
                act.of(object)
            }
            // CR 700.14.
            Act::Expends => {
                let count = self.reaches()?.ok_or_else(|| self.no("reaches"))?;
                act.by(self.who()?).much(Much::Reaches { count })
            }
            // CR 705.2: who called the flip is its sole winner or loser. CR
            // 732.1a: "night becomes day".
            Act::FlipsCoin | Act::DayNightChanges => {
                use ast::HappenedDetailTurnedTo as To;
                let Some(Said::Turned(turned)) = self.left.detail.take() else {
                    return Err(self.no("detail"));
                };
                let to = match turned.to {
                    To::Won => kir::Turned::Won,
                    To::Lost => kir::Turned::Lost,
                    To::Day => kir::Turned::Day,
                    To::Night => kir::Turned::Night,
                };
                Happening {
                    who: self.actor()?,
                    ..act.happens().detail(Detail::Turned { to })
                }
            }
            // CR 701.54a: each player's own Ring tempts them.
            Act::Tempts | Act::ChoosesRingBearer => act.by(self.only_you()?),
            // One thing it happened to, one player who did it, or both.
            _ => {
                let mut event = act.happens();
                event.who = self.actor()?;
                if self.left.what.is_some() {
                    event = event.what(self.permanent()?);
                }
                self.together(event)
            }
        };
        Ok(vec![event])
    }

    /// CR 603.6a, 603.10a: "under your control" is whose it is as it is matched.
    fn under(&mut self, mut object: Pred) -> Read<Pred> {
        match self.left.under.take() {
            None => {}
            Some(ast::HappenedWho::PlayerRef(who)) => {
                let player = event_player(who).ok_or_else(|| self.no("under"))?;
                object.0.push(Atom::ControlledBy { player });
            }
            Some(ast::HappenedWho::Candidate) => return Err(self.no("under")),
        }
        Ok(object)
    }

    /// CR 601.2i, 707.10: the spell, on the stack.
    fn spell(&mut self, who: &PlayerExpr) -> Read<Pred> {
        let what = self.thing()?;
        if let Some(spell) = filter(what) {
            return Printed::event().describe(spell, Thing::Spell);
        }
        // CR 113.6k: this source's own cast, from the stack. CR 903.3,
        // 702.124e: either commander, with two.
        match object(what) {
            Some(own) if who.is_you() => subject(self.card, own),
            _ => Err(self.no("what")),
        }
    }

    /// CR 603.6c, 603.10a, 700.4: which event a move is, by where the card
    /// comes from and goes to. Text that says neither "from anywhere" nor
    /// where it was speaks of a permanent.
    fn moves(&mut self) -> Read<Vec<Happening>> {
        use ast::ObjectRelationZoneChangeFrom as From;
        use kir::HistoryZone;
        let Some(to) = self.left.to else {
            let from = self.origin("from")?.filter(|from| from.is_graveyard());
            let from = from.ok_or_else(|| self.no("from"))?;
            let event = EventAct::LeavesGraveyard.of(self.real_card()?);
            return Ok(vec![self.together(event.from(Some(from)))]);
        };
        if let Some(to) = leaves_to(&self.left) {
            (self.left.to, self.left.from) = (None, None);
            let object = self.permanent()?;
            return Ok(vec![self.together(EventAct::Leaves.of(object).to(to))]);
        }
        self.left.to = None;
        if to.zone == ast::Zone::Graveyard && battlefield(&self.left) {
            self.left.from = None;
            let whose = to.owner.as_deref().filter(|whose| **whose != Owner::Any);
            let whose = whose.map(|whose| owner(whose).ok_or_else(|| self.no("to")));
            let mut object = self.permanent()?;
            object.0.extend(whose.transpose()?);
            return Ok(vec![self.together(EventAct::Dies.of(object))]);
        }
        // CR 400.3: a card's library and its graveyard have one owner.
        let origin = |zone: &ast::ZoneRef| -> Option<(HistoryZone, Option<Atom>)> {
            if zone.position.is_some() || zone.depth.is_some() {
                return None;
            }
            Some(match (zone.zone, zone.owner.as_deref()) {
                (ast::Zone::Battlefield, None) => (HistoryZone::Battlefield, None),
                (ast::Zone::Library, None | Some(Owner::Any)) => (HistoryZone::Library, None),
                (ast::Zone::Library, Some(whose)) => (HistoryZone::Library, Some(owner(whose)?)),
                _ => (cast_origin(zone)?, None),
            })
        };
        let from = match (self.left.from.take(), self.left.from_any_of.take()) {
            (None | Some(From::Anywhere), None) => vec![None],
            (Some(From::ZoneRef(from)), None) => vec![Some(&**from)],
            (None, Some(zones)) => zones.iter().map(Some).collect(),
            _ => return Err(self.no("from")),
        };
        let from = from.into_iter().map(|zone| match zone {
            None => Ok((None, None)),
            Some(zone) => (origin(zone).map(|(from, whose)| (Some(from), whose)))
                .ok_or_else(|| self.no("from")),
        });
        let from = from.collect::<Read<Vec<_>>>()?;
        let grouped = self.left.together.take().is_some();
        let events = match to.zone {
            // CR 406.1, 603.2c: this is no departure: it doesn't look back.
            ast::Zone::Exile if cast_origin(to).is_some() => {
                let card = self.real_card()?;
                let exiled = |(from, whose): (Option<HistoryZone>, Option<Atom>)| {
                    let mut card = card.clone();
                    card.0.extend(whose);
                    EventAct::PutIntoExile.of(card).from(from)
                };
                from.into_iter().map(exiled).collect()
            }
            // CR 603.6c: "from anywhere" uses the destination even when the
            // card came from the battlefield. An explicit exclusion narrows it.
            ast::Zone::Graveyard => {
                let not_from = match self.left.not_from.take() {
                    None => None,
                    Some(zone) => match origin(zone) {
                        Some((HistoryZone::Battlefield, None)) if !grouped => {
                            Some(HistoryZone::Battlefield)
                        }
                        _ => return Err(self.no("not_from")),
                    },
                };
                let [(from, whose)] = from.as_slice() else {
                    return Err(self.no("from"));
                };
                let own = (self.left.what.and_then(object)).is_some_and(names_own_card);
                let mut card = match own && !grouped {
                    true => {
                        self.left.what = None;
                        Pred::source()
                    }
                    false => self.real_card()?,
                };
                let named = to.owner.as_deref().and_then(owner);
                // The card's own trigger is its owner's already (CR 603.3a).
                if let Some(whose) = whose
                    && !own
                    && named.as_ref() != Some(whose)
                {
                    if to.owner.is_some() {
                        return Err(self.no("from"));
                    }
                    card.0.push(whose.clone());
                }
                // "Your graveyard" is a zone the move itself names.
                let to = match to.owner.as_deref() {
                    Some(Owner::AnOpponent) if to.position.is_none() && to.depth.is_none() => {
                        card.0.extend(named);
                        Some(HistoryZone::Graveyard)
                    }
                    _ => cast_origin(to),
                };
                let to = to.ok_or_else(|| self.no("to"))?;
                let event = EventAct::PutIntoGraveyard.of(card).from(*from);
                vec![event.not_from(not_from).to(to)]
            }
            _ => return Err(self.no("to")),
        };
        Ok(match grouped {
            false => events,
            true => (events.into_iter())
                .map(|one| one.together(EventGroupBy::Event))
                .collect(),
        })
    }

    /// CR 116.2a, 305.4: a land is matched as the permanent it became, "your"
    /// zones are the ability controller's. Glossary "Play" 2: playing "a
    /// card" is playing it as a land or casting it; a copy of a card that is
    /// cast is a spell and not a card (CR 108.2, 707.12).
    fn plays(&mut self) -> Read<Vec<Happening>> {
        let who = self.who()?;
        let what = self.thing()?;
        let what = filter(what).ok_or_else(|| self.no("what"))?;
        let (from, not_from) = (self.origin("from")?, self.origin("not_from")?);
        let event = |act: EventAct, what| {
            (act.of(what).who(who.clone()))
                .from(from)
                .not_from(not_from)
        };
        match what.cls {
            None => Ok(vec![event(
                EventAct::Plays,
                Printed::event().describe(what, Thing::Card(None))?,
            )]),
            Some(ast::ObjectFilterCls::Card) if present_fields(what) == ["cls"] => {
                let card = Pred(vec![Atom::isnt(Atom::Token)]);
                Ok(vec![
                    event(EventAct::Plays, Pred::default()),
                    event(EventAct::Casts, card),
                ])
            }
            Some(_) => Err(self.no("what")),
        }
    }

    /// CR 701.9a, 702.29a: one event per card, matched where it was put (CR
    /// 603.10). "This card" functions from there (CR 702.29c).
    fn discards(&mut self) -> Read<Happening> {
        let who = self.who()?;
        let what = self.left.what.ok_or_else(|| self.no("what"))?;
        let card = match object(what) {
            Some(own) if who.is_you() && names_own_card(own) => {
                self.left.what = None;
                Pred::source()
            }
            _ => {
                // CR 113.10: an exclusion in a grant needs the holder's scope.
                if filter(what).is_some_and(|card| card.other.is_some())
                    && crate::references::in_quoted()
                {
                    return Err(self.no("quoted_other"));
                }
                self.moved_card()?
            }
        };
        let mut event = EventAct::Discards.of(card).who(who);
        if let Some(by) = self.left.by.take() {
            let Some((by, kir::TargetingKind::SpellOrAbility, _)) = targeting(by)? else {
                return Err(self.no("by"));
            };
            event = event.because(EventCause::Controlled { by });
        }
        match self.left.detail.take() {
            None => {}
            Some(Said::Keyword(paid))
                if paid.keyword == ast::HappenedDetailKeywordKeyword::Cycling =>
            {
                let sort = AbilitySort::Keyword(KeywordAbility::Cycling);
                event = event.detail(Detail::Ability { sort });
            }
            Some(_) => return Err(self.no("detail")),
        }
        Ok(self.together(event))
    }

    /// CR 508.3a, 508.3e: one attacker, or the declaration that holds it and
    /// others.
    fn attacks(&mut self) -> Read<Happening> {
        let defender = self.defender()?;
        let grouped = self.left.together.take().is_some();
        match self.left.detail.take() {
            None => {}
            Some(Said::Alone(_)) if !grouped => {
                let event = EventAct::Attacks.of(self.permanent()?).attacking(defender);
                return Ok(event.detail(Detail::Attack(AttackDetail {
                    alone: true,
                    ..AttackDetail::default()
                })));
            }
            // "[This] and at least two Zombies": it is none of the two.
            Some(Said::Alongside(others))
                if !grouped && self.permanent()? == Pred::source() && defender.is_none() =>
            {
                let mut attackers = Printed::event().describe(&others.filter, Thing::Permanent)?;
                let this = Atom::IsNot {
                    object: Ref::Source,
                };
                if !attackers.0.contains(&this) {
                    attackers.0.push(this);
                }
                let much = self.at_least(&others.count)?;
                let asked = AttackDetail {
                    including: Some(Pred::source()),
                    ..AttackDetail::default()
                };
                return Ok(declaration(attackers, much, None, asked));
            }
            Some(_) => return Err(self.no("detail")),
        }
        let mut attackers = self.permanent()?;
        if grouped {
            // CR 508.1m, 603.2c: one declaration across all destinations.
            let much = match self.left.comparison.take() {
                Some(size) => self.at_least(size)?,
                None => Much::at_least(1),
            };
            let asked = AttackDetail {
                per_defender: defender.is_some(),
                ..AttackDetail::default()
            };
            return Ok(declaration(attackers, much, defender, asked));
        }
        if let Some(player) = self.actor()?
            && player != PlayerExpr::EachPlayer
        {
            attackers.0.push(Atom::ControlledBy { player });
        }
        Ok(EventAct::Attacks.of(attackers).attacking(defender))
    }

    /// CR 508.3b, d-e: how many matching creatures one player declared, or
    /// how a player was attacked.
    fn declares(&mut self) -> Read<Happening> {
        let split = (self.left.other).is_some_and(|other| other.together.is_none());
        let defender = self.defender()?;
        let who = self.actor()?;
        if who.is_none() && defender.is_none() {
            return Err(self.no("who"));
        }
        let attackers = match self.left.what {
            Some(_) => self.permanent()?,
            None => Pred::default(),
        };
        let much = match self.left.comparison.take() {
            None => Much::at_least(1),
            Some(size) => {
                let (cmp, value) = control::compare_fixed(size)?;
                let count = value.to_u32().filter(|n| *n > 0 && cmp != kir::Cmp::AtMost);
                let count = count.ok_or_else(|| self.no("comparison"))?;
                Much::Is { cmp, count }
            }
        };
        let asked = AttackDetail {
            per_defender: split && defender.is_some(),
            ..AttackDetail::default()
        };
        let event = declaration(attackers, much, defender, asked);
        Ok(event.who(who.unwrap_or(PlayerExpr::EachPlayer)))
    }

    /// CR 509.3g. CR 603.2c, 802.4: together, one event for each player or
    /// planeswalker attacked.
    fn unblocked(&mut self) -> Read<Happening> {
        let defender = self.defender()?;
        let attackers = self.permanent()?;
        if self.left.together.take().is_none() {
            return Ok(EventAct::AttacksUnblocked.of(attackers).attacking(defender));
        }
        let asked = AttackDetail {
            per_defender: defender.is_some(),
            unblocked: true,
            ..AttackDetail::default()
        };
        Ok(declaration(attackers, Much::at_least(1), defender, asked))
    }

    /// CR 508.1b, 508.3a-e: who or what was attacked, each side named once.
    fn defender(&mut self) -> Read<Option<kir::AttackDefenderTest>> {
        let Some(other) = self.left.other.take() else {
            return Ok(None);
        };
        if other.comparison.is_some() || other.role != ast::HappenedOtherRole::Defender {
            return Err(self.no("other"));
        }
        let mut test = kir::AttackDefenderTest::default();
        for one in things(Some(&other.thing)).into_iter().flatten() {
            match one {
                HappenedThing::Player(whom) if test.player.is_none() => {
                    test.player = Some(attack_player(&whom.who).ok_or_else(|| self.no("other"))?);
                }
                one if test.planeswalker_controller.is_none() => {
                    let player = match &test.player {
                        Some(kir::AttackPlayerTest::Player { who }) => Some(who),
                        _ => None,
                    };
                    test.planeswalker_controller = Some(planeswalker_controller(
                        filter(one),
                        &you(),
                        player,
                        |suffix| self.no(&format!("other{suffix}")),
                    )?);
                }
                _ => return Err(self.no("other")),
            }
        }
        Ok(Some(test))
    }

    /// A printed minimum: "two or more", "at least one other".
    fn at_least(&self, size: &ast::Comparison) -> Read<Much> {
        let (cmp, value) = control::compare_fixed(size)?;
        (value.to_u32())
            .filter(|n| *n > 0 && cmp == kir::Cmp::AtLeast)
            .map(Much::at_least)
            .ok_or_else(|| self.no("comparison"))
    }

    /// CR 509.3a-f: one side of a block: alone, once for each creature it
    /// meets as it was declared, or once for "one or more" of a kind.
    fn blocks(
        &mut self,
        [once, each]: [EventAct; 2],
        other: Option<&'a HappenedThing>,
    ) -> Read<Happening> {
        let object = self.permanent()?;
        let (Some(printed), Some(other)) = (self.left.other.take(), other) else {
            return Ok(self.together(once.of(object)));
        };
        let mut other = self.is(other, "other")?;
        // CR 509.1a: only creatures block or attack.
        if other != Pred::source() && !other.0.contains(&creature()) {
            other.0.push(creature());
        }
        let size = printed.comparison.as_deref();
        match printed.together {
            None if size.is_none() => Ok(each.of(object).other(other)),
            None => Err(self.no("other")),
            Some(_) => {
                let much = size.map_or(Ok(Much::at_least(1)), |size| self.at_least(size))?;
                Ok(once.of(object).other(other).much(much))
            }
        }
    }

    /// CR 120.1, 603.2c: once for each damaged one; "one or more" sources
    /// are one for each recipient, one or more recipients one for all of
    /// them, and a source with no printed recipient one for all it dealt.
    fn deals_damage(&mut self, other: Option<&'a HappenedThing>) -> Read<Vec<Happening>> {
        let kind = self.damage();
        let (dealer, source) = self.dealer()?;
        let much = self.dealt()?;
        let hit = Happening {
            much,
            ..(EventAct::DealsDamage.of(source)).damage(kind, dealer)
        };
        let sources = self.left.together.take().is_some();
        let (Some(to), Some(other)) = (self.left.other.take(), other) else {
            return Ok(vec![hit.together(EventGroupBy::Source)]);
        };
        if to.comparison.is_some() {
            return Err(self.no("other"));
        }
        let to_many = to.together.is_some();
        let by = match (sources, to_many) {
            (_, true) => Some(EventGroupBy::Event),
            (true, _) => Some(EventGroupBy::Recipient),
            _ => None,
        };
        let hit = match other {
            HappenedThing::Player(to) => {
                hit.to_player(event_player(&to.who).ok_or_else(|| self.no("other"))?)
            }
            // One source and all it hits at once.
            to if to_many
                && !sources
                && let Some(any) = filter(to) =>
            {
                hit.other(Printed::event().describe(any, Thing::Permanent)?)
            }
            _ if by.is_some() => return Err(self.no("grouped_permanent_recipient")),
            // CR 120.3, 603.2c: "a player or planeswalker" is either
            // recipient; each damaged one is its own occurrence.
            to if let Some(any) = filter(to) => {
                let to = crate::operands::recipients(any, &mut Printed::event())?;
                let players = to.players.map(|who| hit.clone().to_player(who));
                let permanents = match to.permanents {
                    Some(kir::Scope::Matching { filter, .. }) => Some(hit.other(filter)),
                    _ => None,
                };
                return Ok(players.into_iter().chain(permanents).collect());
            }
            to => hit.other(self.is(to, "other")?),
        };
        Ok(vec![Happening {
            together: by,
            ..hit
        }])
    }

    /// CR 109.2, 120.2, 609.7: what deals the damage. "A source" is any object.
    fn dealer(&mut self) -> Read<(kir::DamageDealer, Pred)> {
        use ast::ObjectFilterCls::{Permanent, Source, Spell};
        let what = self.thing()?;
        let Some(printed) = filter(what) else {
            return Ok((kir::DamageDealer::Permanent, self.is(what, "what")?));
        };
        let dealer = match printed.cls {
            Some(Source) => kir::DamageDealer::Source,
            Some(Spell) => kir::DamageDealer::Spell,
            _ => kir::DamageDealer::Permanent,
        };
        let mut plain = printed.clone();
        if matches!(plain.cls, Some(Permanent | Source | Spell)) {
            plain.cls = None;
        }
        Ok((dealer, Printed::event().describe(&plain, Thing::Permanent)?))
    }

    /// CR 120.3: this object is dealt damage. CR 120.3a, 603.2c: a player,
    /// once for all of it at once; "one or more" players are one event.
    fn dealt_damage(&mut self) -> Read<Happening> {
        let kind = self.damage();
        let much = self.dealt()?;
        let what = self.thing()?;
        let HappenedThing::Player(to) = what else {
            let hit = EventAct::IsDealtDamage.of(self.is(what, "what")?);
            let hit = hit.damage(kind, kir::DamageDealer::Permanent);
            return Ok(Happening { much, ..hit });
        };
        let together = match (self.left.detail.take(), self.left.together.take()) {
            // "By a single source": each hit of its own.
            (Some(Said::SingleSource(_)), None) => None,
            (Some(_), _) => return Err(self.no("detail")),
            (None, Some(_)) => Some(EventGroupBy::Event),
            (None, None) => Some(EventGroupBy::Recipient),
        };
        let to = event_player(&to.who).ok_or_else(|| self.no("what"))?;
        Ok(Happening {
            much,
            together,
            ..(EventAct::DealsDamage.of(Pred::default()))
                .damage(kind, kir::DamageDealer::Source)
                .to_player(to)
        })
    }

    /// CR 120.9: "3 or more damage".
    fn dealt(&mut self) -> Read<Option<Much>> {
        let Some(size) = self.left.comparison.take() else {
            return Ok(None);
        };
        match self.left.measure.take() {
            Some(ast::HappenedMeasure::Amount) => self.at_least(size).map(Some),
            _ => Err(self.no("measure")),
        }
    }

    fn reaches(&mut self) -> Read<Option<u32>> {
        (self.left.reaches.take())
            .map(|count| u32::try_from(*count).map_err(|_| self.no("reaches")))
            .transpose()
    }

    /// CR 122.6-7. "The last counter" leaves none.
    fn counters(&mut self, act: EventAct) -> Read<Happening> {
        let counter = self.left.counter.take().ok_or_else(|| self.no("counter"))?;
        let which = match counter {
            ast::HappenedCounter::Any => kir::CounterPick::Any,
            ast::HappenedCounter::CounterSpec(counter) => kir::CounterPick::Named(
                crate::operands::object_counter_kind(&counter.r#type)
                    .map_err(|_| self.no("counter"))?,
            ),
        };
        let reaches = match (self.reaches()?, act) {
            (None, _) => None,
            (Some(0), EventAct::CountersRemoved) => Some(1),
            (Some(count @ 1..), EventAct::CountersPut) => Some(count),
            _ => return Err(self.no("reaches")),
        };
        // CR 603.2c: "a counter" is each of them, "one or more" all.
        let many = match self.left.comparison.take() {
            Some(size) if self.at_least(size)? == Much::at_least(1) => true,
            Some(_) => return Err(self.no("comparison")),
            None => false,
        };
        let who = self.actor()?;
        if who == Some(PlayerExpr::EachPlayer) {
            return Err(self.no("who"));
        }
        let event = Happening {
            who,
            much: reaches.map(|count| Much::Reaches { count }),
            ..act.of(self.permanent()?)
        };
        let each = !many && reaches.is_none();
        Ok(self.together(event.detail(Detail::Counter { which, each })))
    }

    /// CR 603.2, 701.37b, 709.5h-j, 717.2a, 726.1: what a trigger says
    /// something or someone became.
    fn mark(&mut self) -> Read<Happening> {
        use ast::HappenedDetailMarkMark as M;
        let gains = EventAct::GainsMark;
        let Some(Said::Mark(said)) = self.left.detail.take() else {
            return Err(self.no("detail"));
        };
        let half = |half| Atom::Marked {
            name: MarkName::Unlocked,
            is: Some(MarkIs::Half(half)),
        };
        let (event, name, is) = match said.mark {
            M::Monarch => (gains.by(self.who()?), MarkName::Monarch, None),
            M::Monstrous => (gains.of(self.permanent()?), MarkName::Monstrous, None),
            M::Renowned => (gains.of(self.permanent()?), MarkName::Renowned, None),
            M::Saddled => (gains.of(self.permanent()?), MarkName::Saddled, None),
            M::Level => {
                let level = said.level.ok_or_else(|| self.no("level"))?;
                let object = self.permanent()?;
                if object != Pred::source() {
                    return Err(self.no("what"));
                }
                let is = MarkIs::Number {
                    cmp: kir::Cmp::Exactly,
                    number: crate::compose::gated::level(level)?.into(),
                };
                (gains.of(object), MarkName::Level, Some(is))
            }
            // "When you unlock this door": this half, as the Room enters or
            // later.
            M::Unlocked => {
                let door = self.card.door.ok_or_else(|| self.no("door"))?;
                let event = gains.of(Pred::source()).who(self.who()?);
                (event, MarkName::Unlocked, Some(MarkIs::Half(door)))
            }
            // CR 709.5i: the door just unlocked was its last locked one.
            M::FullyUnlocked => {
                let mut room = self.permanent()?;
                room.0.extend([SplitHalf::Left, SplitHalf::Right].map(half));
                (gains.of(room).who(self.who()?), MarkName::Unlocked, None)
            }
            M::Plotted => return Err(self.no("plotted")),
        };
        Ok(event.detail(Detail::Mark { name, is }))
    }

    /// CR 106.12a, 607.2d: "for {C}", "mana of the chosen color".
    fn produced(&self, produced: &ast::HappenedDetailManaProduced) -> Read<kir::ProducedType> {
        use ast::HappenedDetailManaProduced as Of;
        let symbol = match produced {
            Of::Choice(chosen) if chosen.which == ast::ObjectFilterChosenColorWhich::Chosen => {
                return crate::operands::chosen_color(true)
                    .map(|of| kir::ProducedType::Chosen { of })
                    .ok_or_else(|| self.no("chosen_color"));
            }
            Of::Choice(_) => return Err(self.no("chosen_color")),
            Of::W => "W",
            Of::U => "U",
            Of::B => "B",
            Of::R => "R",
            Of::G => "G",
            Of::C => "C",
        };
        let color = crate::rules::activations::mana_symbol(symbol)?;
        Ok(kir::ProducedType::Is { color })
    }

    /// CR 602.2, 605.1a: a source "on the battlefield", a permanent (CR
    /// 110.1) or a typed source with no zone and no "card" or "source" (CR
    /// 109.2) is matched there; otherwise every zone matches.
    fn activates(&mut self) -> Read<Happening> {
        const READ: &[&str] = &[
            "cls",
            "ability_source",
            "mana_ability",
            "loyalty_ability",
            "ability_keyword",
        ];
        let event = EventAct::Activates.by(self.who()?);
        let what = self.thing()?;
        let what = filter(what)
            .filter(|what| what.cls == Some(ast::ObjectFilterCls::Ability))
            .filter(|what| {
                present_fields(what)
                    .iter()
                    .all(|field| READ.contains(field))
            })
            .ok_or_else(|| self.no("what"))?;
        let sort = match (
            what.mana_ability,
            what.loyalty_ability,
            what.ability_keyword.as_deref(),
        ) {
            (None, None, None) => None,
            (Some(false), None, None) => Some(AbilitySort::NotMana),
            (None, Some(true), None) => Some(AbilitySort::Loyalty),
            (None, None, Some(name)) => Some(AbilitySort::Keyword(match name {
                "boast" => KeywordAbility::Boast,
                "exhaust" => KeywordAbility::Exhaust,
                "outlast" => KeywordAbility::Outlast,
                "power-up" => KeywordAbility::PowerUp,
                _ => return Err(self.no("sort")),
            })),
            _ => return Err(self.no("sort")),
        };
        let event = match sort {
            Some(sort) => event.detail(Detail::Ability { sort }),
            None => event,
        };
        let source = match what.ability_source.as_deref() {
            None => return Ok(event),
            Some(own) if names_own_card(own) => {
                let from = Some(kir::HistoryZone::Battlefield);
                return Ok(event.other(subject(self.card, own)?).from(from));
            }
            Some(source) => one_filter(source),
        };
        let mut source = source.ok_or_else(|| self.no("source"))?.clone();
        let from = match source.zone.take().as_deref() {
            None if !names_permanent(&source) => None,
            None => Some(kir::HistoryZone::Battlefield),
            Some(zone) if plain_battlefield(zone) => Some(kir::HistoryZone::Battlefield),
            Some(zone) if zone.zone == ast::Zone::Graveyard => {
                Some(cast_origin(zone).ok_or_else(|| self.no("source_zone"))?)
            }
            Some(_) => return Err(self.no("source_zone")),
        };
        let thing = match from {
            Some(kir::HistoryZone::Battlefield) => Thing::Permanent,
            _ => Thing::Source,
        };
        Ok(event
            .other(Printed::event().describe(&source, thing)?)
            .from(from))
    }
}

/// A plain declaration has nothing to ask of its defenders.
fn declaration(
    attackers: Pred,
    much: Much,
    defender: Option<kir::AttackDefenderTest>,
    asked: AttackDetail,
) -> Happening {
    let event = (EventAct::DeclaresAttack.of(attackers))
        .who(PlayerExpr::EachPlayer)
        .much(much)
        .attacking(defender);
    match asked == AttackDetail::default() {
        true => event,
        false => event.detail(Detail::Attack(asked)),
    }
}

/// CR 508.3a–e: the player test for a directly attacked seat.
pub(in crate::compose) fn attack_player(whom: &ast::PlayerRef) -> Option<kir::AttackPlayerTest> {
    use ast::PlayerRef as P;
    if let P::Filtered(who) = whom
        && who.random.is_none()
        && matches!(*who.base, P::APlayer(_))
        && crate::operands::player_filter_fields(&who.filter) == ["lifeTotal"]
        && let Some(ast::Comparison {
            op: ast::ComparisonOp::Eq,
            value,
        }) = who.filter.life_total.as_deref()
        && let ast::Amount::LifeTotalExtremum(most) = value.as_ref()
        && most.extremum == ast::ComparedExtremumExtremum::Maximum
        && matches!(*most.among, P::EachPlayer(_))
    {
        return Some(kir::AttackPlayerTest::MostLife);
    }
    event_player(whom).map(|who| kir::AttackPlayerTest::Player { who })
}

/// CR 115.1: what targets something, or makes someone discard: whose spell or
/// ability, which of the two, and what the text asks of a spell.
fn targeting(of: &ast::ObjectFilter) -> Read<Option<(PlayerExpr, kir::TargetingKind, Pred)>> {
    use ast::ObjectFilterCls::{Ability, Spell};
    use kir::TargetingKind;
    let mut of = of.clone();
    let by = match of.control.take() {
        None => PlayerExpr::EachPlayer,
        Some(ast::ObjectFilterControl::You) => you(),
        Some(ast::ObjectFilterControl::Opponent) => PlayerExpr::opponents(Context::Triggered),
        _ => return Ok(None),
    };
    // A filter printing exactly one class.
    let class = |filter: &ast::ObjectFilter| {
        (present_fields(filter) == ["cls"])
            .then_some(filter.cls)
            .flatten()
    };
    let kind = match (class(&of), of.all_of.as_deref()) {
        (Some(Spell), _) => TargetingKind::Spell,
        (Some(Ability), _) => TargetingKind::Ability,
        (None, Some([either]))
            if present_fields(&of) == ["all_of"]
                && present_fields(either) == ["any_of"]
                && either.any_of.as_deref().is_some_and(|any| {
                    matches!(any, [a, b]
                        if class(a) == Some(Spell) && class(b) == Some(Ability))
                }) =>
        {
            TargetingKind::SpellOrAbility
        }
        _ if of.cls == Some(Spell) => {
            let spell = Printed::event().describe(&of, Thing::Spell)?;
            return Ok(Some((by, TargetingKind::Spell, spell)));
        }
        _ => return Ok(None),
    };
    Ok(Some((by, kind, Pred::default())))
}

/// CR 109.2: a source description names a permanent when it names one
/// ("permanent", "token") or a card type or subtype anywhere in its tree,
/// and no part of it says "card", "spell", "source" or "ability".
fn names_permanent(filter: &ast::ObjectFilter) -> bool {
    use ast::ObjectFilterCls::{Permanent, Token};
    fn nodes<'a>(filter: &'a ast::ObjectFilter, out: &mut Vec<&'a ast::ObjectFilter>) {
        out.push(filter);
        for child in filter.all_of.iter().chain(&filter.any_of).flatten() {
            nodes(child, out);
        }
    }
    let mut all = vec![];
    nodes(filter, &mut all);
    all.iter()
        .all(|f| matches!(f.cls, None | Some(Permanent | Token)))
        && all
            .iter()
            .any(|f| f.cls.is_some() || f.types.is_some() || f.subtypes.is_some())
}

pub(super) fn names_own_card(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::SelfObject(_)) || crate::references::names_source(what)
}

fn plain_battlefield(zone: &ast::ZoneRef) -> bool {
    zone.zone == ast::Zone::Battlefield
        && zone.owner.is_none()
        && zone.position.is_none()
        && zone.depth.is_none()
}

/// CR 400.3: "your graveyard" or "an opponent's graveyard" is the card's
/// owner's, whoever controlled the permanent.
fn owner(whose: &Owner) -> Option<Atom> {
    let player = match whose {
        Owner::Your => you(),
        Owner::AnOpponent => PlayerExpr::opponents(Context::Triggered),
        _ => return None,
    };
    Some(Atom::OwnedBy { player })
}

/// CR 603.6c, 109.2: whether a move is of a permanent from the battlefield.
/// Without "from", its subject must be a permanent: no "card" class and no
/// zone in its filter.
fn battlefield(said: &ast::HappenedFields<'_>) -> bool {
    use ast::ObjectRelationZoneChangeFrom as From;
    if said.not_from.is_some() || said.from_any_of.is_some() {
        return false;
    }
    match said.from {
        Some(From::ZoneRef(zone)) => plain_battlefield(zone),
        Some(From::Anywhere) => false,
        None => said.what.and_then(filter).is_none_or(|what| {
            matches!(what.cls, None | Some(ast::ObjectFilterCls::Permanent)) && what.zone.is_none()
        }),
    }
}

/// CR 603.6c: where a permanent goes in "is put into exile" and "is returned
/// to a hand", its departure. A graveyard is a death.
pub(crate) fn leaves_to(said: &ast::HappenedFields<'_>) -> Option<kir::HistoryZone> {
    let to = said.to.filter(|_| battlefield(said))?;
    // CR 400.3: whoever's hand it is, its owner's.
    if to.zone == ast::Zone::Hand {
        return match to.owner.as_deref() {
            Some(Owner::Your) => Some(kir::HistoryZone::OwnHand),
            Some(Owner::AnOpponent) => None,
            _ => Some(kir::HistoryZone::Hand),
        };
    }
    cast_origin(to).filter(|zone| *zone == kir::HistoryZone::Exile)
}

/// CR 700.4: whether a move is a permanent's death.
pub(crate) fn dies(said: &ast::HappenedFields<'_>) -> bool {
    said.to.is_some_and(|to| to.zone == ast::Zone::Graveyard) && battlefield(said)
}

/// Each of a printed list, or the one thing there is.
pub(crate) fn things(printed: Option<&HappenedThing>) -> Vec<Option<&HappenedThing>> {
    match printed {
        Some(HappenedThing::AnyOf(any)) => (any.things.iter())
            .flat_map(|one| things(Some(one)))
            .collect(),
        one => vec![one],
    }
}

/// The reference a participant is named by.
pub(crate) fn object(thing: &HappenedThing) -> Option<&ast::ObjectRef> {
    crate::compose::turn_facts::happened::named(Some(thing))
}

/// The description of one thing.
pub(crate) fn filter(thing: &HappenedThing) -> Option<&ast::ObjectFilter> {
    match thing {
        HappenedThing::Filter(any) => Some(&any.filter),
        thing => object(thing).and_then(one_filter),
    }
}
