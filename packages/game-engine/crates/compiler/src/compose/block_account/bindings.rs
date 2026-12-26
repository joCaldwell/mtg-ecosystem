//! Choice values, X bindings, costs, implicit players and post-walk object production.
use super::*;

impl Walker<'_> {
    /// CR 607.2d: "the chosen" value is the one choice of its kind this
    /// block made, else the one its entry ability made.
    pub(super) fn resolve_chosen_value(&mut self, index: usize, path: &str) -> Proof<bool> {
        let tree = self.tree;
        let object = &tree.objects[index];
        let Some(&chosen) = self.evidence.named.get(path) else {
            return Ok(false);
        };
        if !object.members.iter().all(|member| {
            matches!(member, Member::Word { field, .. }
                if matches!(field.as_str(), "choice" | "category" | "which"))
        }) || !tree
            .word(index, "which")
            .is_none_or(|which| matches!(which, "chosen" | "last-chosen"))
        {
            return Ok(false);
        }
        let own: Vec<_> = self
            .choices
            .iter()
            .filter(|c| names_choice(chosen, &c.category))
            .collect();
        let entry = match own.as_slice() {
            [choice] => ResolvedRef::Past(Past::Answer(choice.step.clone())),
            [] => match self
                .linked
                .iter()
                .filter(|c| names_choice(chosen, &c.category))
                .collect::<Vec<_>>()
                .as_slice()
            {
                [choice] => ResolvedRef::Past(Past::Linked {
                    block: choice.block,
                    of: Box::new(Past::Answer(choice.step.clone())),
                }),
                [] => return Err(no("choice:unmade")),
                _ => return Err(no("choice:ambiguous")),
            },
            _ => return Err(no("choice:ambiguous")),
        };
        self.refer(path.to_owned(), entry);
        Ok(true)
    }

    /// CR 107.3i, 608.2c: the last sentence before this one, in its own
    /// sequence, that says what X is. Its X is the same number here.
    fn defining_sentence(&self, path: &str) -> Option<String> {
        let (list, rest) = path.rsplit_once("/effects/")?;
        let index: usize = rest.split('/').next()?.parse().ok()?;
        (0..index)
            .rev()
            .map(|index| format!("{list}/effects/{index}"))
            .find(|at| {
                (self.paths.sentence(at)).is_some_and(|sentence| sentence.bindings.is_some())
            })
    }

    /// Account sentence bindings, `ThatMuch`, `Amount::X`, `{X}` mana symbols
    /// and keyword-cost controller roles.
    pub(super) fn apply_bindings_and_amounts(
        &mut self,
        index: usize,
        path: &str,
        field: Option<&str>,
        you: &mut You,
    ) -> Proof<()> {
        use ast::AbilityNode;

        let tree = self.tree;
        let object = &tree.objects[index];
        // CR 107.3: "where X is ..." defines X for its own sentence.
        let bindings: Vec<_> = object
            .members
            .iter()
            .filter_map(|member| match member {
                Member::Object(child) => Some(*child),
                Member::Word { .. } => None,
            })
            .filter(|child| tree.objects[*child].field.as_deref() == Some("bindings"))
            .collect();
        let bound_words = object
            .members
            .iter()
            .any(|member| matches!(member, Member::Word { field, .. } if field == "bindings"));
        if bound_words {
            return Err(no("binding:shape"));
        }
        if !bindings.is_empty() {
            match bindings.as_slice() {
                [binding]
                    if tree.word(*binding, "variable") == Some("x") && self.bound_x.is_none() =>
                {
                    self.bound_x = Some(format!("{path}/bindings/0"));
                }
                _ => return Err(no("binding:shape")),
            }
        }
        let amount = tree.nodes(path).find_map(|node| match node {
            AbilityNode::Amount(amount) => Some(amount),
            _ => None,
        });
        if matches!(amount, Some(ast::Amount::ThatMuch(_))) {
            if let Some(at) = path.strip_suffix("/instead/0/amount/of")
                && let Some(ast::Effect::SelfReplacement(replacement)) = self.paths.effect(at)
                && super::super::control::doubled_damage(replacement).is_some()
            {
                // CR 614.15: the original amount, before any damage is dealt.
                self.evaluated(path.to_owned());
            } else if self.payment_repeats && self.payment_reader(path) {
                // CR 107.3f, 603.12: how many times the cost was paid.
                self.refer(
                    path.to_owned(),
                    bound_var(self.priced_x.as_deref().unwrap_or_default()),
                );
            } else {
                let producer = self.settled_number(path)?;
                self.refer(path.to_owned(), ResolvedRef::Past(Past::Number(producer)));
            }
        }
        // CR 603.2, 608.2h: "the damage dealt this way" is a step's, "the
        // amount of life you gained" the trigger's own event.
        if let Some(ast::Amount::Variant(quantity)) = amount
            && let Some(producer) = self.measured_event(path, quantity)?
        {
            self.refer(path.to_owned(), ResolvedRef::Past(Past::Number(producer)));
        }
        // CR 702.54b, 702.77a: bloodthirst defines its own X, and reinforce's
        // cost announces it.
        let defined = tree.nodes(path).any(|node| {
            matches!(node, AbilityNode::Keyword(keyword)
                if matches!(keyword.keyword.as_str(), "bloodthirst" | "reinforce"))
        });
        let amount_x = matches!(amount, Some(ast::Amount::X(_)))
            || !defined
                && tree.nodes(&format!("{path}/amount")).any(|node| {
                    matches!(
                        node,
                        AbilityNode::KeywordAmount(ast::KeywordInstanceAmount::X)
                            | AbilityNode::LoyaltyCostAmount(ast::AbilityLoyaltyCostAmount::X)
                    )
                });
        if amount_x {
            if self
                .bound_x
                .as_ref()
                .is_some_and(|binding| path.starts_with(binding))
            {
                return Err(no("binding:cycle"));
            }
            let entry = match (&self.bound_x, self.x_announced, &self.result_x) {
                (Some(id), false, None) => bound_var(id),
                (None, true, None) => announced_x(),
                (None, false, Some(step)) => ResolvedRef::Past(Past::Number(step.clone())),
                // CR 107.3f, 608.2h: what the payment came to.
                (None, false, None) if self.payment_reader(path) => {
                    ResolvedRef::Past(Past::Number(self.priced_x.clone().unwrap_or_default()))
                }
                (None, false, None) => {
                    let at = (self.accepted_sentence(path))
                        .or_else(|| self.defining_sentence(path))
                        .ok_or_else(|| no("binding:x-unannounced"))?;
                    let producer = self
                        .paths
                        .sentence(&at)
                        .ok_or_else(|| no("binding:x-unannounced"))?;
                    let [definition] = producer.bindings.as_deref().unwrap_or_default() else {
                        return Err(no("binding:x-unannounced"));
                    };
                    if definition.as_of.is_some()
                        || producer.steps.len() != 1
                        || producer.condition.is_some()
                        || !crate::step_shape::reads_x(&producer.steps[0])
                    {
                        return Err(no("binding:x-scope"));
                    }
                    bound_var(&format!("{at}/bindings/0"))
                }
                _ => return Err(no("binding:x-unannounced")),
            };
            self.refer(path.to_owned(), entry);
        }
        if self.evidence.x_symbols.contains(path) {
            // CR 107.3a, 107.3m: an activation cost's or a required
            // additional cost's X is announced with it; another {X} is the value its sentence's "where X is"
            // defines.
            let entry = match (
                &self.bound_x,
                field == Some("costs")
                    && (self.kind == "activated"
                        || self.kind == "additional-cost" && self.x_announced),
            ) {
                (None, true) => announced_x(),
                (Some(id), false) => bound_var(id),
                (None, false) if path.strip_suffix("/costs/0") == self.priced_x.as_deref() => {
                    bound_var(self.priced_x.as_deref().unwrap_or_default())
                }
                // CR 107.3a: "unless its controller pays {X}".
                (None, false) if self.x_announced => announced_x(),
                _ => return Err(no("binding:x-symbol")),
            };
            for member in &object.members {
                if let Member::Word { path, field, value } = member
                    && field == "symbols"
                    && *value == "X"
                {
                    self.refer(path.clone(), entry.clone());
                }
            }
        }
        if field == Some("keywords")
            && let Some(keyword) = tree.nodes(path).find_map(|node| match node {
                AbilityNode::Keyword(keyword) => Some(keyword),
                _ => None,
            })
        {
            let class = keyword_cost(&keyword.keyword);
            if keyword.cost_modifications.is_some() && keyword.keyword != "equip" {
                return Err(no("keyword:cost-modification"));
            }
            if class == KeywordCost::Static && keyword.cost.is_some() {
                return Err(no(
                    keywords::missing_machinery(&keyword.keyword).unwrap_or("keyword:static-cost")
                ));
            }
            *you = match class {
                KeywordCost::Ward => {
                    self.payer = Some(Payer::Ref(event_player_ref("becomes-target")));
                    ControllerRole::AbilityController
                }
                KeywordCost::Payer(role) => role,
                KeywordCost::Ability => ControllerRole::AbilityController,
                KeywordCost::Static => ControllerRole::StaticController,
            };
        }
        Ok(())
    }

    pub(super) fn damage_target(&self, to: &ast::DamageTarget) -> Proof<()> {
        match to {
            ast::DamageTarget::Attacked(to) => {
                use ast::DamageTargetAttackedKindsItem::*;
                if to.kinds.contains(&Battle) {
                    return Err(no("to:attacked:battle"));
                }
                if to.kinds != [Player, Planeswalker] {
                    return Err(no("to:attacked:kinds"));
                }
            }
            ast::DamageTarget::Object(_)
            | ast::DamageTarget::Player(_)
            | ast::DamageTarget::Each(_) => {}
            // CR 601.2d: the targets a divided amount is dealt among are
            // the counted occurrence its `among` operand announces.
            ast::DamageTarget::Divided(to) if to.evenly.is_none() => {}
            ast::DamageTarget::Divided(_) => {
                return Err(Decline("to:divided:evenly".into()));
            }
        }
        Ok(())
    }

    /// CR 118.12: the costs under `path` are paid by its printed `who`.
    fn names_payer(&mut self, path: &str, who: &ast::PlayerRef) {
        use ast::PlayerRef as P;
        self.payer = match who {
            P::You(_) => None,
            // "Unless its controller pays": the controller the condition
            // evaluates is the payer.
            P::Controller(_) => Some(Payer::Ref(ResolvedRef::Past(Past::Picked(format!(
                "{path}/who"
            ))))),
            P::APlayer(_) | P::AnOpponent(_) | P::AnyOneOf(_) | P::EachPlayer(_) => {
                Some(Payer::Any)
            }
            // Any other payer is the one player accounted there, once its
            // anaphors resolve.
            _ => Some(Payer::As(format!("{path}/who"))),
        };
    }

    /// Account condition payers, cost payers/sources, and implicit controller
    /// operands (`YouAttack`, `your_turn`, unprinted `who`).
    pub(super) fn cost_and_implicit_refs(
        &mut self,
        index: usize,
        path: &str,
        field: Option<&str>,
        cost: Option<&ast::Cost>,
        effect: Option<&ast::Effect>,
        you: You,
    ) -> Proof<()> {
        use ast::AbilityNode;

        let tree = self.tree;
        // CR 118.12a: a cost in a condition is paid by the condition's
        // player.
        if field == Some("condition") {
            match self.paths.condition(path) {
                Some(ast::Condition::Pays(pays)) => self.names_payer(path, &pays.who),
                Some(ast::Condition::Variant18(_)) => {
                    return Err(no("payer:condition"));
                }
                _ => {}
            }
        }
        if let Some(ast::Effect::PayCost(pay)) = effect {
            self.names_payer(path, &pay.who);
        }
        // Effects whose unprinted creator or recipient is the controller.
        // CR 118.8, 118.12b: each of several costs names its own payer.
        let chosen_from = matches!(cost, Some(ast::Cost::Choice(_)));
        // A price change names the cost it changes, and pays none.
        let scope = tree.word(index, "action").is_some();
        if tree.word(index, "cost").is_some() && !chosen_from && !scope {
            let payer = match &self.payer {
                Some(payer) => payer.clone(),
                None => Payer::Ref(controller(you)),
            };
            self.pay(format!("{path}/payer"), &payer);
            let zone = match cost {
                Some(ast::Cost::Mill(_) | ast::Cost::CollectEvidence(_)) => true,
                Some(ast::Cost::Discard(discard)) => {
                    matches!(*discard.what, ast::CostDiscardWhat::Hand)
                }
                _ => false,
            };
            if zone {
                self.pay(format!("{path}/zone-owner"), &payer);
            }
            // CR 107.5, 107.6: {T} and {Q} are this object's own.
            if matches!(cost, Some(ast::Cost::TapSelf(_) | ast::Cost::UntapSelf(_))) {
                self.refer(format!("{path}/source"), source());
            }
        }
        // CR 508.1: "whenever you attack" is its controller declaring
        // attackers.
        if tree
            .nodes(path)
            .any(|node| matches!(node, AbilityNode::Trigger(ast::Trigger::YouAttack(_))))
        {
            let you = controller(you);
            self.refer(format!("{path}/who"), you);
        }
        let your_turn = tree.nodes(path).any(|node| {
            use ast::{Duration, EffectGrantPlayPermissionDuration as Permission};
            matches!(
                node,
                AbilityNode::Duration(
                    Duration::YourNextTurn(_)
                        | Duration::EndOfYourNextTurn(_)
                        | Duration::YourNextEndStep(_)
                        | Duration::YourNextUpkeep(_)
                ) | AbilityNode::PermissionDuration(
                    Permission::YourNextTurn(_)
                        | Permission::EndOfYourNextTurn(_)
                        | Permission::YourNextEndStep(_)
                        | Permission::YourNextUpkeep(_)
                )
            )
        });
        if your_turn {
            let you = controller(you);
            self.refer(format!("{path}/whose"), you);
        }
        let implicit_who = match effect {
            Some(ast::Effect::CreateToken(step)) => step.who.is_none(),
            Some(ast::Effect::MoveZone(step)) => step.who.is_none(),
            Some(ast::Effect::PutCounters(step)) => step.who.is_none(),
            _ => false,
        };
        if implicit_who {
            let you = controller(you);
            self.refer(format!("{path}/who"), you);
        }
        Ok(())
    }

    /// Record objects introduced, moved or hidden by an instruction after
    /// walking its operands (CR 400.2, 400.7, 608.2c).
    pub(super) fn record_produced_objects(&mut self, path: &str, effect: Option<&ast::Effect>) {
        if let Some(ast::Effect::ReturnToHand(back)) = effect
            && back.to == ast::EffectReturnToHandTo::Owner
        {
            let what = format!("{path}/what");
            let returned = self.mentions.iter().find_map(|(named, at)| match named {
                Named::Target(slot) if *at == what => Some(*slot),
                _ => None,
            });
            if let Some(slot) = returned.filter(|_| self.one_object(&what)) {
                let owner = Candidate::Related(PlayerRelation::Owner, target_ref(slot));
                self.participant(&what, Ok(owner), Reach::Implied);
            }
            // "For each Spirit, return it to its owner's hand unless that
            // player pays {3}".
            let member = self.out.iter().find_map(|entry| match entry {
                RefEntry::Ref(row) if row.path == what => match &*row.r#ref {
                    of @ ResolvedRef::BoundVar(_) => Some(of.clone()),
                    _ => None,
                },
                _ => None,
            });
            if let Some(member) = member {
                let owner = Candidate::Related(PlayerRelation::Owner, member);
                self.participant(&what, Ok(owner), Reach::Implied);
            }
        }
        let (_, local) = instruction_scope(path);
        if !local.is_empty()
            && step_of(local) == Some(local)
            && let Some(produced) = effect.and_then(|effect| steps::effect(effect).makes)
        {
            // The instruction's objects replace what it named, which stays
            // known by its last known information (CR 608.2h).
            let inside = format!("{path}/");
            let (moved, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.mentions)
                .into_iter()
                .partition(|(named, at)| {
                    // "Cards equal to the mana value of target permanent"
                    // moves the cards, not the permanent it measures.
                    // CR 303.4i: creating an attached token likewise
                    // leaves its host in place, distinct from the token.
                    !matches!(named, Named::Player(_) | Named::Paid(_))
                        && at.starts_with(&inside)
                        && !(matches!(named, Named::Target(_))
                            && (at[inside.len()..].starts_with("amount/")
                                || &at[inside.len()..] == "attachedTo"))
                });
            self.mentions = kept;
            // CR 608.2c: the group a loop runs over is still there after it.
            let (over, moved): (Vec<_>, Vec<_>) = match effect {
                Some(ast::Effect::ForEach(_)) => {
                    let each = format!("{path}/each");
                    (moved.into_iter())
                        .filter(|(named, _)| !matches!(named, Named::Produced { .. }))
                        .partition(|(_, at)| *at == each)
                }
                _ => (vec![], moved),
            };
            self.mentions.extend(over);
            // CR 701.20a, 608.2d: cards revealed or chosen in place are the
            // instruction's objects, not an earlier object it moved.
            let moved = if matches!(produced, steps::Produced::InPlace | steps::Produced::Hand) {
                vec![]
            } else {
                moved
            };
            // CR 400.7: a card put onto the battlefield is known afterwards
            // only as the new permanent.
            let onto_battlefield = produced == steps::Produced::Battlefield;
            self.mentions.push((
                Named::Produced {
                    moved,
                    onto_battlefield,
                },
                path.to_owned(),
            ));
            // CR 701.20a, 608.2c: revealing cards "until" some are found
            // selects those cards from the group the step produced: "that
            // card" names the found card and "the rest" the others.
            if let Some(ast::Effect::ScanLibrary(_)) = effect {
                self.refined.push(path.to_owned());
                self.mentions
                    .push((Named::Selection, format!("{path}/until")));
            }
        } else if let Some(row) = effect.map(steps::effect) {
            if row.introduces {
                // CR 400.7 changes no other object's identity here: an
                // instruction a step performs ("Otherwise, create a token")
                // makes objects a later pronoun may mean, ranked with the
                // rest (CR 608.2c).
                self.introduced.push(path.to_owned());
                self.mentions.push((
                    Named::Produced {
                        moved: vec![],
                        onto_battlefield: false,
                    },
                    path.to_owned(),
                ));
            }
            if row.moves() {
                self.moves.push(path.to_owned());
            }
            // CR 400.2, 608.2h: an object an instruction moved into a
            // library is known afterwards only by its last known
            // information, not as a card a later instruction can act on.
            if row.hides() {
                let what = format!("{path}/what");
                for entry in &self.out {
                    let at = entry_path(entry);
                    if let RefEntry::Ref(row) = entry
                        && (at == what || at.starts_with(&format!("{what}/")))
                    {
                        self.hidden
                            .push((row.r#ref.as_ref().clone(), path.to_owned()));
                    }
                }
            }
        }
    }
}
