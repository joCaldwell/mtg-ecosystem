//! Object-reference resolution inside the block walker.
use super::related::{described, revealed_cards, revealed_this_way};
use super::*;

pub(super) struct ObjectRefOutcome {
    pub(super) names_source: bool,
    pub(super) done: bool,
}

impl Walker<'_> {
    pub(super) fn object_reference(
        &mut self,
        path: &str,
        reference: steps::Reference<'_>,
        in_trigger: bool,
        role: Option<EventObjectRole>,
        printed_ref: Option<&str>,
    ) -> Proof<ObjectRefOutcome> {
        use ast::{AbilityNode, ObjectRef};
        use steps::Reference;

        let tree = self.tree;
        let mut names_source = false;
        match reference {
            Reference::Source => {
                names_source = true;
                self.source_event |= path == "/trigger/what";
                // CR 603.2, 603.6c: the event names the source; the
                // source a trigger mentions otherwise is still the source.
                // In a union the event's object may be another.
                let named = match role {
                    // A condition gates this one printed subject, which
                    // remains the explicit source (CR 201.5, 603.4).
                    Some(_) if path == "/trigger/event/what" => Named::Source,
                    Some(role) => Named::TriggerRole {
                        role,
                        alias: path == "/trigger/what",
                    },
                    None => Named::Source,
                };
                self.mentions.push((named, path.to_owned()));
                // CR 113.7a, 608.2h, 603.10a: a source that left through
                // its own trigger event is read by its last known
                // information, and can still deal damage. An instruction
                // acting on it acts on the object it became, which the
                // trigger finds as its event's object (CR 400.7, 400.7e);
                // the acting lowerer decides whether it can.
                if self.left
                    && !in_trigger
                    && (acts_on(path) || operand(path)
                            && matches!(self.paths.object(path),
                                Some(ObjectRef::This(this)) if this.noun == "card"))
                    && let Some(role) = self.source_event_role()
                {
                    self.refer(path.to_owned(), event_object(role));
                } else if self.host_left && !in_trigger && tree::operand(path) && !path.ends_with("/source") {
                    // CR 400.7f, 603.6e, 704.5m: an Aura whose host left
                    // is put into its owner's graveyard; its trigger acts
                    // on the card it became there.
                    self.refer(
                        path.to_owned(),
                        ResolvedRef::Past(Past::Next),
                    );
                } else {
                    self.refer(path.to_owned(), source());
                }
            }
            // CR 601.2i, 603.7, 707.10f: the cast event names the spell
            // on the stack, including a permanent spell. A delayed
            // trigger's body has its own event.
            Reference::Object(ObjectRef::TriggerEventObject(object))
                if object.event == ast::ObjectRefTriggerEventObjectEvent::Cast
                    && self.printed_block
                    && self.cast_subject(path) =>
            {
                self.refer(path.to_owned(), event_object(EventObjectRole::CastSpell));
            }
            // CR 115.4: "any target" is a target.
            Reference::Object(object @ (ObjectRef::Target(_) | ObjectRef::AnyTarget(_))) => {
                let slot = self.target(path)?;
                // CR 109.2: a description without "card" or a zone
                // names a permanent on the battlefield.
                if matches!(
                    object,
                    ObjectRef::Target(target)
                        if matches!(target.filter.cls, None | Some(ast::ObjectFilterCls::Permanent))
                            && target.filter.zone.is_none()
                ) && !self.permanent_targets.contains(&slot)
                {
                    self.permanent_targets.push(slot);
                }
                if let ObjectRef::Target(target) = object
                    && !in_trigger
                    && let Some(relation) = target_relation(target)
                {
                    self.player_mention(path, Ok(Candidate::Related(relation, target_ref(slot))));
                }
                self.refer(path.to_owned(), target_ref(slot));
                let named = if in_trigger {
                    Named::UnprovedTriggerObject
                } else {
                    Named::Target(slot)
                };
                self.mentions.push((named, path.to_owned()));
            }
            // CR 301.5f, 303.4m: what the source is attached to. A
            // source that its trigger event or a cost moved names its
            // last-known host (CR 113.7a, 608.2h); one an instruction
            // moves is unproved.
            Reference::Object(ObjectRef::Variant28(_) | ObjectRef::Fortified(_)) => {
                if self.instruction_moved && !in_trigger {
                    return Err(no("attached:source-moved"));
                }
                self.refer(
                    path.to_owned(),
                    ResolvedRef::AttachedTo(Box::new(ResolvedRefAttachedTo {})),
                );
                let named = match role {
                    Some(role) => Named::TriggerRole {
                        role,
                        alias: path == "/trigger/what",
                    },
                    // A trigger's host subject with no event-object
                    // role is unproved for a later pronoun: "it" is the
                    // object that acted (CR 603.2), while the words
                    // "enchanted/equipped" read the current host (CR
                    // 301.5f, 303.4m), another object once the Aura or
                    // Equipment is attached elsewhere (CR 701.3a).
                    // "The upkeep of enchanted creature's controller" is no
                    // event of that creature.
                    // Nor is what a description compares the event's object with.
                    None if in_trigger
                        && !discourse::within("/trigger/whose", path)
                        && !path.contains("/filter/") =>
                    {
                        Named::UnprovedTriggerObject
                    }
                    // An explicitly attached host names that host even
                    // when the pattern supplies no event-object role.
                    None => Named::Attached,
                };
                self.mentions.push((named, path.to_owned()));
            }
            // CR 608.2c, 701.20a: "all land cards revealed this way" are
            // those of the cards an earlier instruction revealed.
            Reference::Object(ObjectRef::All(all))
                if revealed_this_way(&all.filter) && self.reveals_library(path) =>
            {
                let reveal = self.library_reveal(path)?;
                if described(&all.filter) {
                    self.refine(reveal.clone());
                }
                self.refer(
                    path.to_owned(),
                    ResolvedRef::Past(Past::Step(reveal)),
                );
                self.mentions.push((Named::Selection, path.to_owned()));
            }
            // CR 601.2c, 601.2f: "the creature it targets" is read as the
            // price is determined.
            Reference::Object(ObjectRef::TargetedBy(_)) if path.contains("/costModifications/") => {
                self.evaluated(path.to_owned());
            }
            Reference::Object(object) if steps::evaluated(object) => {
                self.evaluated(path.to_owned());
                let named = match role {
                    Some(role) => Named::TriggerRole { role, alias: false },
                    None if in_trigger => Named::UnprovedTriggerObject,
                    None => Named::Selection,
                };
                self.mentions.push((named, path.to_owned()));
            }
            // CR 509.1b: the source measured by this blocker's power
            // comparison is the only singular antecedent of "it".
            Reference::Object(ObjectRef::It(_))
                if path == "/effect/rule/attackers"
                    && tree.nodes("/effect").any(|node| {
                        matches!(node,
                            AbilityNode::StaticEffect(ast::StaticEffect::CombatRule(effect))
                                if crate::rules::source_blocker_power(&effect.what, &effect.rule).is_some())
                    }) =>
            {
                self.refer(path.to_owned(), source());
                names_source = true;
            }
            // CR 702.33c-d: "if it was kicked" and "the number of times it
            // was kicked" ask of the source, the permanent the kicked spell
            // became.
            Reference::Object(ObjectRef::It(_))
                if self.source_event && self.kicked.as_deref() == Some(path) =>
            {
                self.refer(path.to_owned(), source());
                names_source = true;
            }
            // CR 101.4, 608.2c: "those creatures", "that card" or "the rest"
            // ("all other [pool]") of the choice just made.
            Reference::Object(
                ObjectRef::It(_) | ObjectRef::That(_) | ObjectRef::Them(_) | ObjectRef::Rest(_),
            ) if let Some(choice) = object_choice::choice_read(self.paths, path) => {
                self.refer(path.to_owned(), choice);
            }
            // CR 603.2: "whenever enchanted creature blocks a creature, ...
            // the other creature".
            Reference::Object(ObjectRef::That(_)) if let Some(role) = self.host_opponent(path) => {
                self.refer(path.to_owned(), event_object(role));
            }
            Reference::Object(ObjectRef::It(_) | ObjectRef::That(_) | ObjectRef::Them(_)) => {
                let (it, one, description) = match reference {
                    Reference::Object(ObjectRef::That(that)) => {
                        (false, that.plural.is_none(), Some(that.filter.as_ref()))
                    }
                    Reference::Object(ObjectRef::Them(_)) => (false, false, None),
                    _ => (true, true, None),
                };
                let cls = description.and_then(|filter| filter.cls);
                let types = description
                    .and_then(|filter| filter.types.as_deref())
                    .unwrap_or_default();
                let named = match self.cast_spell(path) {
                    Some(cast) => ResolvedRef::Past(Past::Step(cast)),
                    None => {
                        let found = self.antecedent_at(&Anaphor {
                            path,
                            it,
                            one,
                            cls,
                            types,
                            described: description.is_some_and(|filter| {
                                cls.is_some()
                                    || !types.is_empty()
                                    || filter
                                        .all_of
                                        .as_ref()
                                        .is_some_and(|group| !group.is_empty())
                                    || filter
                                        .any_of
                                        .as_ref()
                                        .is_some_and(|group| !group.is_empty())
                            }),
                        });
                        let (named, at) = match found {
                            Ok(found) => found,
                            // CR 608.2c: nothing but the choice just made.
                            Err(unknown) => {
                                let choice = object_choice::just_chosen(self.paths, path).ok_or(unknown)?;
                                (choice, None)
                            }
                        };
                        if let (ResolvedRef::Target(_), Some(at)) = (&named, at) {
                            self.target_pronouns.push((path.to_owned(), at));
                        }
                        named
                    }
                };
                // CR 608.2c: "reveal a card from among them" ("put one
                // of them") selects one of the instruction's objects,
                // or of the cards a search found (CR 701.23a).
                if (path.ends_with("/fromAmong") || path.ends_with("/pool"))
                    && let Some(pool) = match &named {
                        ResolvedRef::Past(Past::Step(at)) => Some(at.clone()),
                        ResolvedRef::Past(Past::Picked(at)) => {
                            at.ends_with("/for").then(|| at.clone())
                        }
                        _ => None,
                    }
                {
                    self.refine(pool.clone());
                    if let Some(choice) = discourse::mode_step(path)
                        && matches!(
                            self.paths.effect(choice),
                            Some(ast::Effect::ChooseObject(_))
                        )
                    {
                        self.chosen.push((pool, choice.to_owned()));
                    }
                }
                names_source = matches!(named, ResolvedRef::Source(_))
                    || matches!(&named, ResolvedRef::EventObject(event) if self.is_event_source(event));
                self.refer(path.to_owned(), named);
            }
            // CR 700.3: the two operands name complementary groups of
            // the same split. Neither reference denotes a new object.
            Reference::Object(ObjectRef::Variant(_) | ObjectRef::Rest(_))
                if let Some(pile) = admission::pile_operand(self.paths, path) =>
            {
                self.refer(path.to_owned(), pile);
            }
            // CR 608.2c: "the rest" are the objects of the one group a
            // selection was drawn from that the selection left, as the
            // remainder of the instruction that moves them.
            Reference::Object(ObjectRef::Rest(rest))
                if rest.exclude.is_none()
                    && rest.of.as_deref().is_none_or(revealed_cards) =>
            {
                // CR 608.2c-d: after "choose N ... at random", the
                // objects of its pool the pick left.
                let step = discourse::mode_step(path).ok_or_else(|| no("rest:step"))?;
                let pick = previous_step(step).filter(|pick| {
                    matches!(self.paths.effect(pick), Some(ast::Effect::ChooseRandom(_)))
                });
                // "The rest of the revealed cards" are those of the one group.
                if rest.of.is_some()
                    && (pick.is_some() || self.refined != [self.library_reveal(path)?])
                {
                    return Err(no("rest:group"));
                }
                let group = match pick {
                    Some(pick) => pick,
                    None => {
                        let [group] = self.refined.as_slice() else {
                            return Err(no("rest:group"));
                        };
                        group.clone()
                    }
                };
                self.refer(
                    path.to_owned(),
                    ResolvedRef::Past(Past::Rest(group)),
                );
            }
            Reference::Object(ObjectRef::Related(related)) => {
                self.related(path, related, printed_ref)?;
            }
            // CR 608.2c: "the chosen creature" of an earlier instruction.
            Reference::Object(ObjectRef::ChoiceResult(choice))
                if choice.which == ast::ObjectFilterChosenColorWhich::Chosen
                    && let Some(step) = object_choice::chosen(
                        self.paths,
                        path,
                        choice.number == ast::ObjectRefCopyResultNumber::Plural,
                    ) =>
            {
                self.refer(path.to_owned(), ResolvedRef::Past(Past::Picked(step)));
            }
            // CR 701.38b: "each [object] with the most votes".
            Reference::Object(ObjectRef::VoteLeaders(_))
                if let Some(vote) = object_choice::vote(self.paths, path) =>
            {
                self.refer(path.to_owned(), ResolvedRef::Past(Past::Picked(vote)));
            }
            // CR 115.1d, 608.2c: "Choose two target creature cards ...
            // return the chosen cards": the one target group the block
            // declared, which the target proof ties to its occurrence.
            Reference::Object(ObjectRef::ChoiceResult(choice))
                if choice.which == ast::ObjectFilterChosenColorWhich::Chosen =>
            {
                let declared = self.declaration(path, false)?.ok_or_else(|| no("ref:choice-result"))?;
                self.refer(path.to_owned(), declared);
            }
            // "They gain haste": a recipient pronoun is "them".
            Reference::Recipient => {
                let named = self.antecedent(&Anaphor {
                    path,
                    it: false,
                    one: false,
                    cls: None,
                    types: &[],
                    described: false,
                })?;
                self.refer(path.to_owned(), named);
                return Ok(ObjectRefOutcome {
                    names_source: false,
                    done: true,
                });
            }
            // CR 614.1a: this static replacement's affected object is
            // the object named in the replaced move.
            // CR 614.9: a damage role is local to the redirection's
            // destination. Only an object recipient has a controller.
            Reference::Object(ObjectRef::ReplacementEventObject(object))
                if let Some(parent) = path.strip_suffix("/redirection/redirectTo/of")
                    .or_else(|| path.strip_suffix("/redirection/redirectTo"))
                && let Some(r) = tree.nodes(parent).find_map(|node| match node {
                    AbilityNode::StaticEffect(ast::StaticEffect::RedirectDamage(x)) => Some(&x.redirection),
                    AbilityNode::Effect(ast::Effect::RedirectDamage(x)) => Some(&x.redirection),
                    _ => None,
                }) => {
                    use ast::ObjectRefReplacementEventObjectRole as Part;
                    let role = match object.role {
                        Part::Source => EventObjectRole::DealtDamage,
                        Part::Recipient if matches!(r.to.as_deref(), Some([ast::ConditionTargetsTarget::ObjectRef(_)])) => EventObjectRole::Damaged,
                        _ => return Err(no("ref:damage-role")),
                    };
                    self.refer(path.to_owned(), event_object(role));
                }
            Reference::Object(ObjectRef::ReplacementEventObject(object))
                if let Some(affected) = self
                    .paths
                    .ability("")
                    .and_then(|block| affected_move(block, object, path)) =>
            {
                self.refer(path.to_owned(), affected);
            }
            // CR 614.1a: the folded "exile it instead" exiles the spell
            // the preceding resolution cast made.
            Reference::Object(ObjectRef::ReplacementEventObject(_))
                if let Some(step) =
                    path.strip_suffix("/replacement/replace/effects/0/steps/0/what")
                    && let Some(cast) =
                        self.cast_spell(&format!("{step}/replacement/event/what")) =>
            {
                self.refer(path.to_owned(), ResolvedRef::Past(Past::Step(cast)));
            }
            Reference::Object(ObjectRef::ReplacementEventObject(_))
                if let Some(affected) = self.installed_move_target(path) =>
            {
                self.refer(path.to_owned(), affected);
            }
            // CR 707.12: "the copy" / "the copies" are the objects of
            // the one earlier copy-card step of this mode.
            Reference::Object(ObjectRef::CopyResult(_)) => {
                let copy = self.earlier_step(path, "ref:copy-result", |effect| {
                    matches!(effect, ast::Effect::CopyCard(_))
                })?;
                self.refer(path.to_owned(), ResolvedRef::Past(Past::Step(copy)));
            }
            // CR 701.47c: the Army the one earlier amass chose.
            Reference::Object(ObjectRef::AmassedArmy(_)) => {
                let amass = self.earlier_step(path, "ref:amassed-army", |effect| {
                    matches!(effect, ast::Effect::Amass(_))
                })?;
                self.refer(path.to_owned(), ResolvedRef::Past(Past::Step(amass)));
            }
            // CR 608.2d: "if two or more are tied, you choose one of them":
            // the instruction's own choice names the one it acts on
            // (`rules::verbs::choices::tied`).
            Reference::Object(ObjectRef::Extremum(one))
                if matches!(one.tie_chooser.as_deref(), Some(ast::PlayerRef::You(_)))
                    && step_of(path).is_some() =>
            {
                let step = step_of(path).unwrap_or(path);
                self.refer(path.to_owned(), ResolvedRef::Past(Past::Picked(step.into())));
            }
            Reference::Object(ObjectRef::Extremum(_)) => return Err(no("extremum:tie-choice")),
            // CR 615.5: a prevention's follow-up names the object that would
            // have dealt the prevented damage, or been dealt it.
            Reference::Object(ObjectRef::PreventionEventObject(event))
                if path.contains("/prevention/after/") =>
            {
                use ast::ObjectRefPreventionEventObjectRole as Role;
                let role = match event.role {
                    Role::Source => EventObjectRole::DealtDamage,
                    Role::Recipient => EventObjectRole::Damaged,
                };
                self.refer(path.to_owned(), event_object(role));
            }
            _ => return Err(Decline(format!("ref:{}", printed_ref.unwrap_or("object")))),
        }
        Ok(ObjectRefOutcome {
            names_source,
            done: false,
        })
    }
}
