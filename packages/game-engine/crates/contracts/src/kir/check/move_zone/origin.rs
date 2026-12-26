//! Where the cards a move names are, and what the checker knows of them.

use super::super::{KirError, RefKind, Walk, unaudited};
use crate::kir::{
    Context, EventAct, EventObjectRole, EventPattern, Happening, Next, Past, Place, PlayerExpr,
    Pred, Ref, SetExpr, StackPlace, ZoneExpr,
};
use crate::{FunctioningZone, TargetRoute};

/// How a move names its cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Named {
    /// CR 608.2n: the resolving spell itself.
    Spell,
    Source,
    /// CR 301.5f, 303.4m: the source's host as it is now.
    Host,
    /// CR 400.7f, 702.167a: the card an Aura source, or one its own cost
    /// exiled, became.
    AuraCard,
    /// CR 400.7e: the card the event's object became.
    Became,
    Event,
    Target,
    Targets,
    /// CR 603.7c: what the created trigger took.
    Taken,
    /// What an earlier step left, or the source's linked cards.
    Earlier,
    /// One member of an owner return's set.
    Member,
    /// CR 701.40a: one card of an unshown prefix.
    Manifested,
    /// What an enclosing choice took.
    Pick,
    /// Cards an enclosing inspection shows, or a choice among them.
    Shown,
    Filter,
    Other,
}

/// The zone the named cards are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum At {
    Stack,
    /// An ability there, or a spell with more than its class stated.
    StackObject,
    /// CR 109.2b: one spell or one permanent.
    StackOrBattlefield,
    Battlefield,
    /// CR 109.2: permanents and cards in graveyards, named together.
    BattlefieldOrGraveyard,
    BattlefieldOrExile,
    Graveyard,
    Hand,
    /// A library, or a hand an inspection shows.
    Hidden,
    Exile,
    Command,
    /// A graveyard, or exile when a replacement sent them there.
    Public,
    Unproven,
}

/// Whose zone it is, or who controls the permanents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Whose {
    You,
    /// CR 115.1: any player, announced.
    AnyTarget,
    /// One other named player.
    Player,
    Everyone,
    /// The one object's owner, or nobody the checker can name.
    Unsaid,
}

/// The facts [`Walk::accepts`] judges a move by.
#[derive(Debug)]
pub(super) struct Origin<'a> {
    pub(super) named: Named,
    pub(super) at: At,
    pub(super) whose: Whose,
    /// The one object, when a reference names it.
    pub(super) object: Option<&'a Ref>,
    /// At most one object.
    pub(super) one: bool,
    /// Every card of the zone.
    pub(super) whole: bool,
    /// Only creatures or creature cards.
    pub(super) creature: bool,
    /// Only you have seen the cards (CR 406.3).
    pub(super) looked: bool,
    /// CR 110.2a: the one player who chose the cards.
    pub(super) taker: Option<PlayerExpr>,
    /// CR 108.3: whose zone chosen or inspected cards came from.
    pub(super) owner: Option<PlayerExpr>,
    /// The one player an inspection shows the cards to.
    pub(super) viewer: Option<PlayerExpr>,
    /// Why the set itself can't be read, whatever the destination.
    pub(super) refusal: Option<KirError>,
}

impl<'a> Origin<'a> {
    fn new(named: Named, at: At) -> Self {
        Self {
            named,
            at,
            whose: Whose::Unsaid,
            object: None,
            one: false,
            whole: false,
            creature: false,
            looked: false,
            taker: None,
            owner: None,
            viewer: None,
            refusal: None,
        }
    }

    fn one(named: Named, at: At, object: &'a Ref) -> Self {
        Self {
            object: Some(object),
            one: true,
            ..Self::new(named, at)
        }
    }

    fn of(self, whose: Whose) -> Self {
        Self { whose, ..self }
    }
}

impl Walk<'_, '_> {
    pub(super) fn origin<'a>(&self, what: &'a SetExpr) -> Result<Origin<'a>, KirError> {
        Ok(match what {
            SetExpr::One { object } => self.origin_of_one(object)?,
            SetExpr::Targets { slots } => {
                let parts = (slots.iter().map(|slot| self.announced(*slot)))
                    .collect::<Result<Vec<_>, _>>()?;
                let all = |test: &dyn Fn(&Announced) -> bool| parts.iter().all(test);
                let within = |part: &Announced, at| match at {
                    At::BattlefieldOrExile => {
                        matches!(part.at, At::Exile | At::Battlefield) || part.at == at
                    }
                    At::BattlefieldOrGraveyard => {
                        matches!(part.at, At::Graveyard | At::Battlefield) || part.at == at
                    }
                    at => part.at == at,
                };
                let at = [
                    At::Graveyard,
                    At::Exile,
                    At::Battlefield,
                    At::BattlefieldOrGraveyard,
                    At::BattlefieldOrExile,
                ]
                .into_iter()
                .find(|at| all(&|part| within(part, *at)));
                Origin {
                    owner: (parts.first())
                        .and_then(|first| first.owner.clone())
                        .filter(|owner| all(&|part| part.owner.as_ref() == Some(owner))),
                    whose: if all(&|part| part.whose == Whose::You) {
                        Whose::You
                    } else {
                        Whose::Unsaid
                    },
                    creature: all(&|part| part.creature),
                    refusal: at.is_none().then(|| {
                        KirError::Unaudited("simultaneous battlefield target domain".into())
                    }),
                    ..Origin::new(Named::Targets, at.unwrap_or(At::Unproven))
                }
            }
            SetExpr::Matching { zone, filter } => self.origin_of_filter(zone, filter)?,
            SetExpr::Past {
                of:
                    Past::Step { .. }
                    | Past::Linked { .. }
                    | Past::Event {
                        role: EventObjectRole::ZoneChangeSuccessor,
                    },
                ..
            } => {
                let at = if self.earlier_permanents(what) {
                    At::Battlefield
                } else if self.earlier_cards(what) {
                    At::Public
                } else {
                    At::Unproven
                };
                let named = match at {
                    _ if self.takes(what) => Named::Taken,
                    At::Unproven => Named::Other,
                    _ => Named::Earlier,
                };
                Origin {
                    one: matches!(what, SetExpr::Past { of: Past::Step { id }, .. }
                        if self.kept_one(*id)),
                    ..Origin::new(named, at)
                }
            }
            SetExpr::Pool {
                pool: Ref::BoundVar { id },
            } if (self.bound.iter()).any(|(var, kind)| var == id && *kind == RefKind::Pool) => {
                let pool = self.card_pool(*id);
                let at = match pool {
                    Some(pool) if pool.hand => At::Hand,
                    Some(pool) if pool.command => At::Command,
                    Some(pool) if pool.exiled => At::Exile,
                    Some(_) => At::Public,
                    None => At::Unproven,
                };
                Origin {
                    one: self.single_vars.contains(id),
                    taker: pool.and_then(|pool| pool.taker.clone()),
                    owner: pool.and_then(|pool| pool.owner.clone()),
                    creature: pool.is_some_and(|pool| pool.creature),
                    ..Origin::new(Named::Pick, at)
                }
            }
            SetExpr::Past {
                of: Past::Shown { var },
                ..
            } => {
                let shown = self.inspected_zone(*var);
                let hand = shown.is_some_and(|zone| zone.hand);
                Origin {
                    looked: self.looked.contains(var),
                    owner: shown.map(|zone| zone.player.clone()),
                    viewer: shown.and_then(|zone| zone.viewer.clone()),
                    ..Origin::new(Named::Shown, if hand { At::Hand } else { At::Hidden }).of(
                        if shown.is_some_and(|zone| zone.player.is_you()) {
                            Whose::You
                        } else {
                            Whose::Unsaid
                        },
                    )
                }
            }
            SetExpr::Without { from, .. } => self.origin(from)?,
            SetExpr::Pool { .. }
            | SetExpr::Past { .. }
            | SetExpr::TappedFor { .. }
            | SetExpr::DamageSources { .. }
            | SetExpr::Union { .. } => Origin::new(Named::Other, At::Unproven),
        })
    }

    fn origin_of_one<'a>(&self, object: &'a Ref) -> Result<Origin<'a>, KirError> {
        Ok(match object {
            Ref::Source if self.env.context == Context::Spell => {
                Origin::one(Named::Spell, At::Stack, object)
            }
            Ref::Source => Origin::one(
                Named::Source,
                match self.env.source_zone {
                    // CR 113.6k: the card in the graveyard it was put into.
                    _ if self.env.event.is_some_and(EventPattern::puts_source_card) => {
                        At::Graveyard
                    }
                    FunctioningZone::Battlefield => At::Battlefield,
                    FunctioningZone::Graveyard => At::Graveyard,
                    FunctioningZone::Hand => At::Hand,
                    FunctioningZone::Exile => At::Exile,
                    _ => At::Stack,
                },
                object,
            ),
            Ref::AttachedTo => Origin::one(Named::Host, At::Battlefield, object),
            Ref::Past {
                of: Past::Next { of: Next::Source },
                ..
            } => Origin::one(Named::AuraCard, At::Graveyard, object),
            Ref::EventObject {
                role: EventObjectRole::ZoneChangeSuccessor,
            } => Origin::one(Named::Became, At::Public, object),
            Ref::EventObject { role } => {
                let live =
                    (self.env.event).is_some_and(|event| event.supplies_battlefield_object(*role));
                let damaged = self.damaged(*role) && self.env.context == Context::Triggered;
                Origin::one(
                    Named::Event,
                    if live || damaged {
                        At::Battlefield
                    } else {
                        At::Unproven
                    },
                    object,
                )
            }
            Ref::Target { slot, .. } => {
                let part = self.announced(*slot)?;
                Origin {
                    creature: part.creature,
                    owner: part.owner,
                    ..Origin::one(Named::Target, part.at, object).of(part.whose)
                }
            }
            Ref::BoundVar { id } if self.returned_member == Some(*id) => {
                Origin::one(Named::Member, At::Public, object)
            }
            Ref::BoundVar { id } if (self.manifested.iter()).any(|(member, _)| member == id) => {
                Origin::one(Named::Manifested, At::Hidden, object)
            }
            object if self.chosen_permanent(object) => {
                Origin::one(Named::Earlier, At::Battlefield, object)
            }
            _ => Origin::one(Named::Other, At::Unproven, object),
        })
    }

    fn origin_of_filter<'a>(&self, zone: &ZoneExpr, filter: &Pred) -> Result<Origin<'a>, KirError> {
        let origin = |at| Origin {
            whole: filter.is_empty(),
            creature: filter.only_creatures(),
            ..Origin::new(Named::Filter, at)
        };
        Ok(match zone {
            ZoneExpr::Battlefield => Origin {
                refusal: self.reads(zone, filter).err(),
                ..origin(At::Battlefield).of(Whose::Everyone)
            },
            ZoneExpr::Graveyard { of } => Origin {
                refusal: self.reads(zone, filter).err(),
                ..origin(At::Graveyard).of(if of.is_you() {
                    Whose::You
                } else if *of == PlayerExpr::EachPlayer {
                    Whose::Everyone
                } else if self.any_player_target(of)? {
                    Whose::AnyTarget
                } else if self.player_target(of)?.is_some()
                    || self.supplies_event_player(of)
                    || self.target_relation_player(of)?
                {
                    Whose::Player
                } else {
                    Whose::Unsaid
                })
            },
            ZoneExpr::Graveyards => Origin {
                refusal: self.reads(zone, filter).err(),
                ..origin(At::Graveyard).of(Whose::Everyone)
            },
            ZoneExpr::Hand { of } | ZoneExpr::Library { of } => Origin {
                refusal: self.names(of).err(),
                ..origin(match zone {
                    ZoneExpr::Hand { .. } => At::Hand,
                    _ => At::Hidden,
                })
                .of(if of.is_you() {
                    Whose::You
                } else if *of == PlayerExpr::EachPlayer {
                    Whose::Everyone
                } else if of.names_one() {
                    Whose::Player
                } else {
                    Whose::Unsaid
                })
            },
            ZoneExpr::Command { of } => Origin {
                refusal: Self::commanders_of(of, filter).err(),
                ..origin(At::Command)
            },
            ZoneExpr::Exile => origin(At::Exile),
            ZoneExpr::Stack => origin(At::Stack),
            ZoneExpr::Anywhere | ZoneExpr::NotBattlefield => origin(At::Unproven),
        })
    }

    /// The one place a move reads what a target can be.
    fn announced(&self, slot: u32) -> Result<Announced, KirError> {
        let target = self.target(slot)?;
        let holds = |sorts: StackPlace| {
            (target.things.iter()).all(|kind| match &kind.place {
                Place::Stack { holds } => *holds == sorts,
                _ => true,
            })
        };
        let at = match target.route() {
            Some(TargetRoute::Object) => match target
                .object_zones()
                .map(|z| (z.battlefield, z.graveyard, z.exile))
            {
                Some((true, false, false)) => At::Battlefield,
                Some((false, true, false)) => At::Graveyard,
                Some((false, false, true)) => At::Exile,
                Some((true, true, false)) => At::BattlefieldOrGraveyard,
                Some((true, false, true)) => At::BattlefieldOrExile,
                _ => return unaudited("mixed target movement"),
            },
            Some(TargetRoute::Stack) if !holds(StackPlace::SPELLS) => At::StackObject,
            Some(TargetRoute::Stack) => At::Stack,
            Some(TargetRoute::StackOrBattlefield) if holds(StackPlace::SPELLS) => {
                At::StackOrBattlefield
            }
            _ => At::Unproven,
        };
        Ok(Announced {
            at,
            whose: if target.is_own_graveyard() {
                Whose::You
            } else {
                Whose::Unsaid
            },
            creature: target.things.iter().all(|kind| kind.is.only_creatures()),
            owner: target.owned_by(),
        })
    }

    /// CR 108.3, 608.2h: the owner of a target that may be a permanent, or the
    /// controller of a target whose frame records it, names one player.
    fn target_relation_player(&self, of: &PlayerExpr) -> Result<bool, KirError> {
        Ok(match of {
            PlayerExpr::ControllerOf {
                object: Ref::Target { slot, .. },
            } => self.target_records_controller(*slot),
            PlayerExpr::OwnerOf {
                object: Ref::Target { slot, .. },
            } => !matches!(self.announced(*slot)?.at, At::StackObject),
            _ => false,
        })
    }

    /// Whether every alternative of the trigger event fits `test`.
    pub(super) fn event_is(&self, test: impl Fn(&Happening) -> bool) -> bool {
        self.env.event.is_some_and(|event| event.all(test))
    }

    /// CR 120.3: whether `role` is the permanent dealt damage.
    pub(super) fn damaged(&self, role: EventObjectRole) -> bool {
        self.event_is(|event| match event.act {
            EventAct::IsDealtDamage => role == EventObjectRole::Subject,
            EventAct::DealsDamage | EventAct::DamagePrevented => role == EventObjectRole::Other,
            _ => false,
        })
    }
}

pub(super) const CROSS_ZONE: &str = "cross-zone move requires a hand or library";

/// What an announced slot can hold.
struct Announced {
    at: At,
    whose: Whose,
    creature: bool,
    owner: Option<PlayerExpr>,
}
