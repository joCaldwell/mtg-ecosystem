//! Keyword actions a player or permanent performs (CR 701): who takes part,
//! and the body each one carries out.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl Walk<'_, '_> {
    pub(super) fn perform(
        &mut self,
        actor: u32,
        participant: &Ref,
        action: KeywordAction,
        body: &Node,
    ) -> Result<(), KirError> {
        match action {
            KeywordAction::Tempt => self.tempt(actor, participant, body),
            KeywordAction::ManifestDread => self.manifest_dread(actor, participant, body),
            // CR 701.30d: winning is all there is to do.
            KeywordAction::WinClash => {
                if !matches!(body, Node::Seq(steps) if steps.is_empty()) {
                    return kind("a won clash does nothing itself");
                }
                self.expect(participant, &[RefKind::Player], "keyword action player")
                    .map(drop)
            }
            _ => self.object_action(actor, participant, action, body),
        }
    }

    /// CR 701.44d, 701.50c: a group connives or explores one member at a
    /// time, in an order its controllers pick.
    pub(super) fn one_at_a_time(&mut self, member: u32, body: &Node) -> Result<(), KirError> {
        if !matches!(body, Node::Perform {
            participant: Ref::BoundVar { id },
            action: KeywordAction::Connive | KeywordAction::Explore,
            ..
        } if *id == member)
        {
            return unaudited("a group's keyword action");
        }
        if !self.scan
            && (self.env.context != Context::Spell || self.nested_trigger || self.iterated)
        {
            return scope("a group's keyword action outside its own spell");
        }
        self.bind(member, RefKind::Object)?;
        self.acting_member = Some(member);
        let result = self.nested(body, true);
        self.acting_member = None;
        self.bound.pop();
        result
    }

    fn tempt(&mut self, actor: u32, object: &Ref, body: &Node) -> Result<(), KirError> {
        if self.action.is_some() || !matches!(object, Ref::Controller { .. }) {
            return unaudited("player action participant");
        }
        // CR 701.54a: one mandatory selection, exactly the controlled
        // creatures. Only the selected incarnation can be designated.
        let Node::Choose {
            var,
            chooser: ChoiceBy::Decision { player, .. },
            domain:
                ChoiceDomain::Objects {
                    set,
                    minimum,
                    maximum,
                    together: None,
                },
            body: assign,
            ..
        } = body
        else {
            return kind("mandatory creature choice");
        };
        let eligible = |filter: &Pred| {
            let creature = Atom::Type {
                kind: CardKind::Creature,
            };
            let controlled = Atom::ControlledBy {
                player: player.clone(),
            };
            filter.0.len() == 2 && filter.0.contains(&creature) && filter.0.contains(&controlled)
        };
        if !player.is_you()
            || !matches!(set, SetExpr::Matching { zone: ZoneExpr::Battlefield, filter } if eligible(filter))
            || *minimum != Amount::fixed(1)
            || *maximum != Amount::fixed(1)
            || !matches!(&**assign, Node::Do(Verb::DesignateObjects {
                on:SetExpr::Pool {pool:Ref::BoundVar {id}}, designation:ObjectDesignation::RingBearer
            }) if id == var)
        {
            return kind("invalid designation choice");
        }
        self.expect(object, &[RefKind::Player], "keyword action player")?;
        self.bind(actor, RefKind::Player)?;
        self.action = Some((actor, *object));
        let result = self.nested(body, false);
        self.action = None;
        self.bound.pop();
        result
    }

    fn object_action(
        &mut self,
        actor: u32,
        object: &Ref,
        action: KeywordAction,
        body: &Node,
    ) -> Result<(), KirError> {
        // CR 701.44c, 701.50b: the participant is a permanent the
        // ability names: its source, a permanent target, or the
        // battlefield object its trigger event supplies (CR 510.1:
        // combat damage is dealt by a permanent), or one member of a
        // group acting in turn.
        let participant = match object {
            Ref::Source => true,
            Ref::Target { slot, .. } => self.scan || self.permanent_target(*slot)?,
            Ref::BoundVar { id } => self.scan || self.acting_member.take() == Some(*id),
            Ref::EventObject {
                role:
                    role @ (EventObjectRole::Entered
                    | EventObjectRole::Attacked
                    | EventObjectRole::DealtDamage
                    | EventObjectRole::Subject),
            } => {
                self.scan
                    || self
                        .env
                        .event
                        .is_some_and(|event| event.supplies_battlefield_object(*role))
            }
            _ => false,
        };
        if !action.has_participant() || !participant {
            return unaudited("keyword action participant");
        }
        self.expect(object, &[RefKind::Object], "keyword action object")?;
        if self.action.is_some() {
            return unaudited("nested keyword action");
        }
        self.bind(actor, RefKind::Player)?;
        self.action = Some((actor, *object));
        let result = self.nested(body, false);
        self.action = None;
        self.bound.pop();
        result
    }

    /// CR 701.62a: the bound actor of the enclosing manifest dread.
    pub(super) fn dread_actor(&self, player: &PlayerExpr) -> bool {
        matches!((player, self.dread), (PlayerExpr::Is { who: Ref::BoundVar { id } }, Some(actor)) if *id == actor)
    }

    /// CR 701.62a-b: the acting player privately looks at the top two cards
    /// of their library, chooses exactly one when any can be, puts it onto
    /// the battlefield face down, then puts the rest of those cards still
    /// there into their graveyard. The actor is the controller, or the
    /// controller of the one announced target.
    fn manifest_dread(
        &mut self,
        actor: u32,
        participant: &Ref,
        body: &Node,
    ) -> Result<(), KirError> {
        let kind = match participant {
            Ref::Controller { .. } => RefKind::Player,
            Ref::Target { slot: 0, .. } if self.scan || self.env.targets.len() == 1 => {
                RefKind::Object
            }
            _ => return unaudited("manifest dread participant"),
        };
        if self.action.is_some() {
            return unaudited("nested keyword action");
        }
        let player = PlayerExpr::Is {
            who: Ref::BoundVar { id: actor },
        };
        let Node::Inspect {
            var: pool,
            viewer,
            source:
                InspectSource::LibraryTop {
                    player: library,
                    count,
                    until: None,
                },
            visibility: InspectVisibility::Private,
            body: steps,
        } = body
        else {
            return unaudited("manifest dread inspection");
        };
        if *count != Amount::fixed(2) {
            return unaudited("manifest dread inspection");
        }
        let revealed = |var: u32| SetExpr::shown(var, Pred::default());
        let shape = match steps.as_ref() {
            Node::Seq(nodes) => match nodes.as_slice() {
                [
                    Node::Choose {
                        var: chosen,
                        chooser:
                            ChoiceBy::Decision {
                                player: chooser, ..
                            },
                        domain:
                            ChoiceDomain::Objects {
                                set,
                                minimum,
                                maximum,
                                together: None,
                            },
                        body: entry,
                        ..
                    },
                    Node::Do(Verb::Move {
                        what: rest,
                        to: Destination::OwnerGraveyard,
                    }),
                ] if chooser == &player
                    && *set == revealed(*pool)
                    && *minimum == Amount::fixed(1)
                    && *maximum == Amount::fixed(1)
                    && *rest == revealed(*pool) =>
                {
                    match entry.as_ref() {
                        Node::ForEach {
                            var: member,
                            over: Domain::Objects { set },
                            body: step,
                        } if *set == revealed(*chosen)
                            && matches!(step.as_ref(), Node::Do(Verb::Move {
                                what: SetExpr::One { object: Ref::BoundVar { id } },
                                to: Destination::Battlefield { controller, tapped: false, counters, face: EntryFace::FaceDown(FaceDownEntry { listing: None, ward: false, mana_turn_up: true }), attacking: None, attached: None, changes },
                            }) if id == member && *controller == player && counters.is_empty() && changes.is_empty()) =>
                        {
                            Some(*member)
                        }
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        };
        let Some(member) = shape.filter(|_| *viewer == player && *library == player) else {
            return unaudited("manifest dread body");
        };
        self.expect(participant, &[kind], "keyword action participant")?;
        self.bind(actor, RefKind::Player)?;
        self.action = Some((actor, *participant));
        self.dread = Some(actor);
        self.manifested.push((member, player));
        let result = self.nested(body, false);
        self.manifested.pop();
        self.dread = None;
        self.action = None;
        self.bound.pop();
        result
    }
}
