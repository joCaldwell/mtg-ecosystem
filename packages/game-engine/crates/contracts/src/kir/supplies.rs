//! CR 400.7j, 608.2c, 608.2h: what each step leaves for a later part of the
//! same effect to read. One row per verb; the compiler, the checker and core
//! ask this table and hold no rule of their own.
use super::*;

/// Where the objects of a step are found after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Home {
    /// The step left them what and where they were, or created them there
    /// (CR 111.1).
    Stay,
    /// The new objects a move, a cast or a creation put in that one zone.
    Reached(ZoneExpr),
    /// CR 400.7j, 614.6: the new objects in whichever public zone the action
    /// took them to: a graveyard, or exile when a replacement sent them there.
    Public,
    /// CR 400.7j: new objects in a hidden zone, which nothing later finds.
    Hidden,
}

/// The objects of a step, as a later part of the effect finds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Supply {
    /// At most one object, however the step goes (CR 614.1 aside).
    pub one: bool,
    pub home: Home,
}

impl Supply {
    /// CR 608.2c: whether the step left battlefield permanents, or whatever
    /// objects it acted on, for an action on permanents to find.
    pub fn permanents(&self) -> bool {
        self.home == Home::Stay || self.enters()
    }

    /// The set of live objects a later action takes from the entry `id`;
    /// `None` when nothing later finds them.
    pub fn live(&self, id: u32) -> Option<SetExpr> {
        let reached = match &self.home {
            Home::Stay | Home::Public => None,
            Home::Reached(zone) => Some(zone.clone()),
            Home::Hidden => return None,
        };
        Some(SetExpr::Past {
            of: Past::Step { id },
            reached,
            filter: Pred::default(),
        })
    }

    /// Whether the step put its objects onto the battlefield.
    pub fn enters(&self) -> bool {
        self.home == Home::Reached(ZoneExpr::Battlefield)
    }
}

/// The step that supplies the objects of an entry: the verb, and the address
/// it acts at below the named node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Producer<'a> {
    pub verb: &'a Verb,
    pub below: Vec<u32>,
    /// What each variable around the verb is bound to, outermost first.
    bound: Vec<Bound<'a>>,
    /// CR 608.2c: whether the verb is performed for each of several players
    /// or passes. The entry gathers what all of them did.
    pub repeats: bool,
    /// The sets it is performed for each member of.
    loops: Vec<&'a SetExpr>,
}

/// The objects bound to a variable around a step.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Bound<'a> {
    var: u32,
    /// The set they are picked from or are the members of; `None` for
    /// cards looked at.
    set: Option<&'a SetExpr>,
    one: bool,
}

/// The one action `node` performs: a direct one, or one guarded by a
/// question, a payment, a condition or the pick of what it acts on, done on
/// cards looked at, or repeated by a loop.
pub fn step_producer_verb(node: &Node) -> Option<Producer<'_>> {
    let mut bound = vec![];
    let mut repeats = false;
    let mut loops = vec![];
    let mut below = vec![];
    let mut node = node;
    let one = |amount: &Amount| amount.as_fixed() == Some(&Quantity::from(1));
    let verb = loop {
        node = match node.unnamed() {
            Node::Do(verb) => break verb,
            Node::Choose {
                var,
                domain: ChoiceDomain::Objects { set, maximum, .. },
                body,
                ..
            } => {
                bound.push(Bound {
                    var: *var,
                    set: Some(set),
                    one: one(maximum),
                });
                body
            }
            Node::Inspect {
                var, source, body, ..
            } => {
                bound.push(Bound {
                    var: *var,
                    set: None,
                    one: matches!(source, InspectSource::LibraryTop { player, count, until: None }
                        if !player.is_group() && one(count)),
                });
                body
            }
            Node::ForEach {
                var,
                over: Domain::Objects { set },
                body,
            } => {
                bound.push(Bound {
                    var: *var,
                    set: Some(set),
                    one: true,
                });
                loops.push(set);
                body
            }
            Node::ForEach { body, .. } | Node::Repeat { body, .. } => {
                repeats = true;
                body
            }
            // CR 701.62a: "that creature" is the card manifested, not the
            // one put into the graveyard.
            Node::Perform {
                action: KeywordAction::ManifestDread,
                body,
                ..
            } => {
                below.push(0);
                let Node::Inspect { var, body, .. } = body.unnamed() else {
                    return None;
                };
                bound.push(Bound {
                    var: *var,
                    set: None,
                    one: false,
                });
                below.push(0);
                body.child(0)?
            }
            Node::Optional { node, .. }
            | Node::Attempt { node, .. }
            | Node::If {
                then: node,
                otherwise: None,
                ..
            } => node,
            // CR 701.20a: "reveal it and put it into your hand" is one
            // action, the reveal only showing what the other moves.
            Node::Seq(members) => {
                let (last, shown) = members.split_last()?;
                if !shown.iter().all(only_shows) {
                    return None;
                }
                below.push(shown.len() as u32);
                node = last;
                continue;
            }
            _ => return None,
        };
        below.push(0);
    };
    Some(Producer {
        verb,
        below,
        bound,
        repeats,
        loops,
    })
}

/// Whether `node` only reveals cards.
fn only_shows(node: &Node) -> bool {
    matches!(node, Node::Inspect { visibility: InspectVisibility::Public, body, .. }
        if matches!(&**body, Node::Seq(members) if members.is_empty()))
}

/// What is known where a step stands: which earlier entries, and which
/// variables around it, hold at most one object.
#[derive(Clone, Copy)]
pub struct Singles<'a> {
    pub kept: &'a dyn Fn(u32) -> bool,
    pub var: &'a dyn Fn(u32) -> bool,
}

impl Singles<'_> {
    /// Nothing is known.
    pub const NONE: Singles<'static> = Singles {
        kept: &|_| false,
        var: &|_| false,
    };
}

impl Producer<'_> {
    /// CR 608.2c: the one set the step acts on, when it names one.
    pub fn on(&self) -> Option<&SetExpr> {
        match self.verb {
            Verb::Move { what, .. }
            | Verb::Destroy { what, .. }
            | Verb::CopyCard { what, .. }
            | Verb::Continuous(Lasting {
                hold: Fixed { what, .. },
                ..
            })
            | Verb::DesignateObjects { on: what, .. }
            | Verb::RemoveCounters { from: what, .. } => Some(what),
            verb => verb.acted_set(),
        }
    }

    /// [`Self::on`], or the set it was picked from.
    pub fn out_of(&self) -> Option<&SetExpr> {
        let on = self.on()?;
        let picked = match on {
            SetExpr::Pool {
                pool: Ref::BoundVar { id },
            }
            | SetExpr::One {
                object: Ref::BoundVar { id },
            } => self.bound.iter().find(|bound| bound.var == *id),
            _ => None,
        };
        Some(picked.and_then(|bound| bound.set).unwrap_or(on))
    }

    /// CR 400.7j, 608.2h: what the step supplies. `None` for a verb whose
    /// step records no objects.
    pub fn supply(&self, singles: Singles<'_>) -> Option<Supply> {
        let var = |id: u32| {
            let bound = self.bound.iter().find(|bound| bound.var == id);
            bound.map_or_else(|| (singles.var)(id), |bound| bound.one)
        };
        let singles = Singles {
            var: &var,
            ..singles
        };
        let mut supply = supply(self.verb, singles)?;
        // CR 608.2c: a loop over at most one object has one pass.
        supply.one &= !self.repeats && self.loops.iter().all(|set| holds_one(set, singles));
        Some(supply)
    }
}

/// CR 608.2h: the inspected variable whose cards the step moved, which stay
/// unknown in a hidden zone unless they were shown.
pub(crate) fn moved_from_view(verb: &Verb) -> Option<u32> {
    match verb {
        Verb::Move { what, .. } => what.shown_cards().map(|shown| shown.var),
        _ => None,
    }
}

/// [`Producer::supply`] of the step `node`.
pub fn supplies(node: &Node, singles: Singles<'_>) -> Option<Supply> {
    step_producer_verb(node)?.supply(singles)
}

/// Whether `set` is of at most one object.
fn holds_one(set: &SetExpr, singles: Singles<'_>) -> bool {
    match set {
        SetExpr::One { .. } => true,
        SetExpr::Past {
            of: Past::Step { id },
            ..
        } => (singles.kept)(*id),
        SetExpr::Pool {
            pool: Ref::BoundVar { id },
        }
        | SetExpr::Past {
            of: Past::Shown { var: id },
            ..
        } => (singles.var)(*id),
        _ => false,
    }
}

fn supply(verb: &Verb, singles: Singles<'_>) -> Option<Supply> {
    let one = |set: &SetExpr| holds_one(set, singles);
    let fixed_one = |amount: &Amount| amount.as_fixed() == Some(&Quantity::from(1));
    let stay = |set: &SetExpr| Supply {
        one: one(set),
        home: Home::Stay,
    };
    let graveyard = |one: bool| Supply {
        one,
        home: Home::Public,
    };
    Some(match verb {
        Verb::Move { what, to } => Supply {
            one: one(what),
            home: match to {
                // CR 608.2c: one step, two destinations.
                Destination::OneTappedRestOwnerHand => return None,
                Destination::OwnerGraveyard => Home::Public,
                to => move_result_zone(to).map_or(Home::Hidden, Home::Reached),
            },
        },
        Verb::Destroy { what, .. } => graveyard(one(what)),
        Verb::Sacrifice {
            player,
            count,
            what,
            ..
        } => graveyard(!player.is_group() && count.as_ref().map_or_else(|| one(what), fixed_one)),
        Verb::Discard {
            player,
            amount,
            what,
            ..
        } => graveyard(
            !player.is_group()
                && match (amount, what) {
                    (Some(amount), _) => fixed_one(amount),
                    (None, Some(what)) => one(what),
                    (None, None) => false,
                },
        ),
        Verb::Mill { player, amount, .. } => graveyard(!player.is_group() && fixed_one(amount)),
        Verb::ExileLibraryTop {
            player,
            amount,
            until,
            linked: _,
        } => Supply {
            one: until.is_none() && !player.is_group() && fixed_one(amount),
            home: Home::Reached(ZoneExpr::Exile),
        },
        Verb::Search { player, search } if let Some(zone) = search.result_zone() => Supply {
            one: !player.is_group() && fixed_one(&search.maximum),
            home: Home::Reached(zone),
        },
        // CR 111.1: a singular word needs exactly one printed token.
        Verb::CreateTokens { parts, .. } => Supply {
            one: single_token(parts),
            home: Home::Stay,
        },
        // CR 707.12: a card copy is made in its card's zone, which the
        // checker keeps to exile.
        // The linked ability exiled the one card its text names (CR 607.2a).
        Verb::CopyCard { what, count } => Supply {
            one: (one(what)
                || matches!(
                    what,
                    SetExpr::Past {
                        of: Past::Linked { .. },
                        ..
                    }
                ))
                && fixed_one(count),
            home: Home::Reached(ZoneExpr::Exile),
        },
        // CR 400.7h, 608.2g: the spell one resolution cast put on the stack.
        Verb::Play {
            any_number, what, ..
        } => Supply {
            one: !any_number,
            home: if *any_number && !one(what) {
                Home::Hidden
            } else {
                Home::Reached(ZoneExpr::Stack)
            },
        },
        Verb::Continuous(Lasting {
            hold: Fixed { what, .. },
            ..
        })
        | Verb::Tap { what }
        | Verb::Untap { what }
        | Verb::DesignateObjects { on: what, .. }
        | Verb::RemoveCounters { from: what, .. } => stay(what),
        Verb::PutCounters { parts } => match parts.as_slice() {
            [part] => stay(&part.on),
            [first, rest @ ..] if rest.iter().all(|part| part.on == first.on) => stay(&first.on),
            _ => Supply {
                one: false,
                home: Home::Stay,
            },
        },
        // CR 115.4: a damaged player is no object of the step.
        Verb::Damage { hits, .. } => match hits.as_slice() {
            [DamageHit { to, .. }] => match to.as_slice() {
                [DamageTo::Objects { set }] => stay(set),
                [DamageTo::Ref { .. }] => Supply {
                    one: true,
                    home: Home::Stay,
                },
                _ => Supply {
                    one: false,
                    home: Home::Stay,
                },
            },
            _ => Supply {
                one: false,
                home: Home::Stay,
            },
        },
        _ => return None,
    })
}

/// CR 400.7j, 614.6: the public zone a plain move puts its objects in.
pub fn move_result_zone(to: &Destination) -> Option<ZoneExpr> {
    match to {
        Destination::Exile { .. }
        | Destination::ExileUntilSourceLeaves
        | Destination::ExileLinkedToSource { .. } => Some(ZoneExpr::Exile),
        Destination::Battlefield { .. } => Some(ZoneExpr::Battlefield),
        _ => None,
    }
}

/// CR 111.1: a singular reference needs exactly one printed token.
pub fn single_token(parts: &[TokenPart]) -> bool {
    matches!(parts, [part] if part.count.as_fixed() == Some(&Quantity::from(1)))
}
