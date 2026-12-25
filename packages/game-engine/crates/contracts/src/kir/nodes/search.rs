//! CR 701.23a: a search is a look at every card of some zones, a pick among
//! them and what is done with the pick.
use super::{ChoiceBy, ChoiceDomain, InspectSource, InspectVisibility, Node, SearchZone};
use crate::Together;
use crate::kir::{Amount, Atom, Destination, PlayerExpr, Pred, Ref, SetExpr, Verb};

/// The parts of a printed search. A group of searchers each search their own
/// zones at once (CR 701.23i).
pub struct Search {
    pub by: PlayerExpr,
    pub of: PlayerExpr,
    pub zones: Vec<SearchZone>,
    pub filter: Pred,
    /// As printed. The game works out how many must be found (CR 701.23b, d).
    pub minimum: Amount,
    pub maximum: Amount,
    pub together: Option<Together>,
    pub reveal: bool,
}

impl Search {
    /// `player` searches their own library for one card of `filter`.
    pub fn library(player: PlayerExpr, filter: Pred) -> Self {
        Self {
            by: player.clone(),
            of: player,
            zones: vec![SearchZone::Library],
            filter,
            minimum: Amount::fixed(1),
            maximum: Amount::fixed(1),
            together: None,
            reveal: false,
        }
    }

    pub fn revealed(self) -> Self {
        Self {
            reveal: true,
            ..self
        }
    }

    /// The found cards all go `to` one place.
    pub fn put(self, vars: [u32; 3], to: Destination) -> Node {
        self.found(vars, |what| Node::Do(Verb::Move { what, to }))
    }

    /// `done` with the found cards. `vars` name the cards searched, the ones
    /// found, and the revealed ones or the member of a group who searches.
    pub fn found(self, vars: [u32; 3], done: impl FnOnce(SetExpr) -> Node) -> Node {
        let [shown, found, third] = vars;
        let group = self.by.is_group();
        let mut filter = self.filter;
        if group {
            filter.0.push(Atom::OwnedBy {
                player: PlayerExpr::Is {
                    who: Ref::BoundVar { id: third },
                },
            });
        }
        let picked = match group {
            true => SetExpr::Pool {
                pool: Ref::BoundVar { id: found },
            },
            false => SetExpr::shown(found, Pred::default()),
        };
        let mut body = done(picked.clone());
        if self.reveal {
            body = Node::Inspect {
                var: third,
                viewer: self.by.clone(),
                source: InspectSource::Objects { set: picked },
                visibility: InspectVisibility::Public,
                body: Box::new(body),
            };
        }
        Node::Inspect {
            var: shown,
            viewer: self.by.clone(),
            source: InspectSource::Search {
                of: self.of,
                zones: self.zones,
            },
            visibility: InspectVisibility::Private,
            body: Box::new(Node::Choose {
                var: found,
                chooser: match group {
                    true => ChoiceBy::Each {
                        member: third,
                        players: self.by,
                        decider: None,
                        start: None,
                        vote: false,
                        secret: false,
                    },
                    false => ChoiceBy::Decision {
                        player: self.by,
                        secret: false,
                    },
                },
                domain: ChoiceDomain::Objects {
                    set: SetExpr::shown(shown, filter),
                    minimum: self.minimum,
                    maximum: self.maximum,
                    together: self.together,
                },
                body: Box::new(body),
                keep: None,
            }),
        }
    }
}
