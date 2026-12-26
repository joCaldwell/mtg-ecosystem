//! Player-reference resolution inside the block walker.
use super::*;

impl Walker<'_> {
    /// The one "any target" accounted so far (CR 115.4).
    fn any_target(&self) -> Option<i64> {
        let mut slots = self.out.iter().filter_map(|entry| match entry {
            RefEntry::Ref(row) => match row.r#ref.as_ref() {
                ResolvedRef::Target(target)
                    if matches!(
                        entry_path(entry).strip_suffix("/to/ref").and_then(|at| self.paths.effect(at)),
                        Some(ast::Effect::Damage(damage))
                            if matches!(damage.to.as_ref(), ast::DamageTarget::Object(to)
                                if matches!(to.r#ref.as_ref(), ast::ObjectRef::AnyTarget(t) if t.count.is_none()))
                    ) =>
                {
                    Some(target.slot)
                }
                _ => None,
            },
            _ => None,
        });
        slots.next().filter(|_| slots.next().is_none())
    }

    /// Account a player reference at `path`. Returns `Ok(true)` when the
    /// caller should return early without walking the player node's children.
    pub(super) fn player_reference(&mut self, path: &str, printed: &str, you: You) -> Proof<bool> {
        use ast::{ObjectRef, PlayerRef as P};

        // CR 102.1: everyone but the one player compared with them.
        if printed == "each-other-player" {
            self.evaluated(path.to_owned());
            return Ok(true);
        }
        // "Each opponent secretly chooses ...": those who choose.
        if path.strip_suffix("/who").is_some_and(|step| {
            matches!(self.paths.effect(step), Some(ast::Effect::ChooseOption(_)))
        }) {
            self.evaluated(path.to_owned());
            self.member_mention(path);
            return Ok(true);
        }
        let Some(player) = self.paths.player(path) else {
            return Err(Decline(format!("player:{printed}")));
        };
        let in_trigger = event_mention(path);
        match player {
            // CR 102.4: nobody shares a team.
            P::You(_) | P::YourTeam(_) => {
                let you = controller(you);
                self.refer(path.to_owned(), you);
            }
            P::TargetPlayer(_) | P::TargetOpponent(_) => {
                let slot = self.target(path)?;
                self.refer(path.to_owned(), target_ref(slot));
                match several(player) {
                    // CR 608.2c: each of them in turn is "they".
                    true => self.member_mention(path),
                    false => self.player_mention(path, Ok(Candidate::Named(target_ref(slot)))),
                }
            }
            // CR 608.2c: "the owner of target permanent" is one player
            // a later "that player" or "they" may name.
            P::Controller(_) | P::Owner(_)
                if !in_trigger
                    && matches!(
                        self.paths.object(&format!("{path}/of")),
                        Some(ObjectRef::Target(_))
                    ) =>
            {
                self.evaluated(path.to_owned());
                let relation = if matches!(player, P::Owner(_)) {
                    PlayerRelation::Owner
                } else {
                    PlayerRelation::Controller
                };
                let slot = self.target(&format!("{path}/of"))?;
                self.player_mention(path, Ok(Candidate::Related(relation, target_ref(slot))));
            }
            // CR 608.2c-d: "choose an opponent" binds the player that the
            // following instructions name.
            P::AnOpponent(_) | P::APlayer(_)
                if path.strip_suffix("/what").is_some_and(|step| {
                    self.paths
                        .effect(step)
                        .and_then(admission::player_choice)
                        .is_some()
                }) =>
            {
                self.evaluated(path.to_owned());
                self.player_mention(path, Ok(Candidate::Named(bound_var(path))));
            }
            // CR 400.3: a permanent is returned to its owner's hand.
            P::APlayer(_)
                if path == "/trigger/to/owner"
                    && matches!(self.paths.trigger("/trigger"),
                        Some(ast::Trigger::PutIntoZone(put))
                            if super::super::events::leave_destination(put).is_some()) =>
            {
                self.evaluated(path.to_owned());
                self.player_mention(
                    path,
                    Ok(Candidate::Related(
                        PlayerRelation::Owner,
                        event_object(EventObjectRole::Subject),
                    )),
                );
            }
            // CR 614.6: "that player" in what happens instead names the
            // player of the replaced event; its description names nobody.
            P::APlayer(_) if path.starts_with("/effect/replacement/event/") => {
                self.evaluated(path.to_owned());
            }
            // CR 608.2c: a player chosen or evaluated as the
            // instruction resolves needs a bound variable; a trigger's
            // player other than its event's has no accounted role.
            P::PlayerOfChoice(_)
            | P::APlayer(_)
            | P::AnOpponent(_)
            | P::Controller(_)
            | P::Owner(_) => {
                self.evaluated(path.to_owned());
                if path.ends_with("/base") {
                    return Ok(false);
                }
                let code = if in_trigger {
                    "ref:unrepresented"
                } else {
                    "ref:evaluated"
                };
                self.player_mention(path, Err(code));
            }
            // A member of the group an instruction evaluates is in
            // scope only within that instruction.
            P::EachOpponent(_) | P::EachPlayer(_) => {
                self.evaluated(path.to_owned());
                if !path.ends_with("/base") {
                    self.member_mention(path);
                }
            }
            // CR 118.12: "any opponent may": each of them decides.
            P::AnyOneOf(_)
                if ["/who", "/chosenBy", "/decidedBy"]
                    .iter()
                    .any(|at| path.ends_with(at)) =>
            {
                self.evaluated(path.to_owned());
            }
            // CR 608.2h: one target read both ways; its own mention names it.
            // CR 115.4: after "any target" that is the target itself.
            P::ThatPlayerOrController(_) => {
                self.evaluated(path.to_owned());
                if let Some(slot) = self.any_target() {
                    self.refer(format!("{path}/of"), target_ref(slot));
                    self.player_mention(path, Err("ref:evaluated"));
                    return Ok(true);
                }
            }
            P::EachOpponentOf(_) => {
                self.evaluated(path.to_owned());
                self.member_mention(path);
            }
            P::Group(_) => {
                self.evaluated(path.to_owned());
                self.member_mention(path);
            }
            // "Target creature of an opponent's choice they control": the
            // one who chooses it.
            P::They(_)
                if let Some((target, _)) = path.split_once("/filter/")
                    && matches!(self.paths.object(target),
                        Some(ObjectRef::Target(target)) if target.chosen_by.is_some()) =>
            {
                self.refer(path.to_owned(), bound_var(&format!("{target}/chosenBy")));
            }
            // CR 608.2c: resolved once every mention is recorded.
            P::They(_) => self.player_anaphor(path, Pronoun::Personal),
            // CR 608.2c: "that player" in the pool of a choice `for`
            // each player is the member it is made for.
            P::ThatPlayer(_)
                if let Some(step) = discourse::mode_step(path)
                    && matches!(self.paths.effect(step),
                        Some(ast::Effect::ChooseObject(choice)) if choice.r#for.is_some()) =>
            {
                self.refer(path.to_owned(), bound_var(&format!("{step}/for")));
            }
            P::ThatPlayer(_)
                if self.left
                    && self.source_event
                    && path == "/effects/0/steps/0/who"
                    && let [choice] = self
                        .linked
                        .iter()
                        .filter(|c| c.category == "affected-player")
                        .collect::<Vec<_>>()
                        .as_slice() =>
            {
                self.refer(
                    path.to_owned(),
                    ResolvedRef::Past(Past::Linked {
                        block: choice.block,
                        of: Box::new(Past::Player(choice.step.clone())),
                    }),
                );
            }
            P::ThatPlayer(_) | P::ThePlayer(_) => {
                self.player_anaphor(path, Pronoun::Demonstrative);
            }
            // CR 506.2, 508.5: this explicit role belongs to the
            // creature in the attack event, or a static's own source.
            P::DefendingPlayer(_) => {
                use mtg_contracts::kir::EventPlayerRole as Role;
                let candidate = match (self.kind, self.trigger) {
                    (
                        "triggered",
                        Some(
                            ast::Trigger::Attacks(_)
                            | ast::Trigger::AttacksAndIsntBlocked(_)
                            | ast::Trigger::BecomesBlocked(_),
                        ),
                    ) if !self.grouped => Candidate::Named(kernel_player_ref(Role::Other)),
                    ("triggered", Some(ast::Trigger::PlayerAttacks(attack)))
                        if attack.per == ast::TriggerPlayerAttacksPer::Attacker =>
                    {
                        Candidate::Named(kernel_player_ref(Role::Other))
                    }
                    ("static", _) => Candidate::Related(PlayerRelation::Defending, source()),
                    _ => {
                        self.evaluated(path.to_owned());
                        self.player_mention(path, Err("ref:evaluated"));
                        return Ok(false);
                    }
                };
                match &candidate {
                    Candidate::Named(player) => self.refer(path.to_owned(), player.clone()),
                    Candidate::Related(relation, of) => {
                        self.derive(path.to_owned(), *relation, of.clone());
                    }
                }
                self.player_mention(path, Ok(candidate));
            }
            P::AttackingPlayer(_) if !in_trigger => {
                let player = kernel_player_ref(mtg_contracts::kir::EventPlayerRole::Actor);
                let attacked = matches!(
                    self.trigger,
                    Some(
                        ast::Trigger::PlayerAttacks(_)
                            | ast::Trigger::Attacks(_)
                            | ast::Trigger::AttacksAndIsntBlocked(_)
                    )
                );
                if attacked
                    && self.players().any(|(named, at)| {
                        event_mention(at) && named.who == Ok(Candidate::Named(player.clone()))
                    })
                {
                    self.refer(path.to_owned(), player);
                } else {
                    self.evaluated(path.to_owned());
                }
            }
            // CR 607.2d: the lowerers name it by the choice that is open.
            P::ChosenPlayer(_) => match self.chosen_target(path, true)? {
                Some(target) => self.refer(path.to_owned(), target),
                None => self.evaluated(path.to_owned()),
            },
            // CR 303.4m, 506.2, 726.3: a place that reads it says who that is.
            P::EnchantedPlayer(_)
            | P::AttackingPlayer(_)
            | P::TheInitiativeHolder(_)
            | P::TheMonarch(_)
            | P::ActivePlayer(_) => {
                self.evaluated(path.to_owned());
                if !in_trigger {
                    self.player_mention(path, Err("ref:evaluated"));
                }
            }
            P::Filtered(filtered)
                if let Some(read) = crate::rules::card_result::player_result_read(filtered) =>
            {
                let prior = self.player_result_antecedent(path, filtered, read)?;
                self.refer(path.to_owned(), ResolvedRef::Past(Past::Player(prior)));
                self.member_mention(path);
            }
            // CR 608.2c/h: the members an instruction evaluates, or whom a
            // description, a count or an event asks about. The base and the
            // filter are walked too.
            P::Filtered(group) => {
                self.evaluated(path.to_owned());
                if !in_trigger && matches!(*group.base, P::EachPlayer(_) | P::EachOpponent(_)) {
                    self.member_mention(path);
                }
            }
            P::ReplacementEventPlayer(player)
                if let Some(affected) = self
                    .paths
                    .ability("")
                    .and_then(|block| affected_player(self.paths, block, player, path)) =>
            {
                self.refer(path.to_owned(), affected.clone());
                self.player_mention(path, Ok(Candidate::Named(affected)));
            }
            // CR 615.5: the player the prevented damage would have been
            // dealt to.
            P::PreventionEventPlayer(_) if path.contains("/prevention/after/") => {
                self.refer(
                    path.to_owned(),
                    kernel_player_ref(mtg_contracts::kir::EventPlayerRole::Other),
                );
            }
            // Nothing says yet who these are.
            P::ThosePlayers(_)
            | P::AnyOneOf(_)
            | P::ReplacementEventPlayer(_)
            | P::PreventionEventPlayer(_)
            | P::InDirection(_) => return Err(Decline(format!("player:{printed}"))),
            // A definite player whose tie a player breaks by choice.
            P::Definite(definite) if definite.tie_chooser.is_some() => {
                return Err(no("extremum:tie-choice"));
            }
            P::Definite(_) => return Err(Decline(format!("player:{printed}"))),
        }
        Ok(false)
    }

    /// CR 115.1, 608.2c: the target "the chosen" thing at `path` is, of
    /// those declared before it. Its noun tells several apart, and a plural
    /// names them all.
    pub(super) fn chosen_target(&self, path: &str, player: bool) -> Proof<Option<ResolvedRef>> {
        let mut declared: Vec<(&str, &ResolvedRef)> = (self.out.iter())
            .filter_map(|entry| {
                let RefEntry::Ref(row) = entry else {
                    return None;
                };
                (self.declares(&row.path)
                    && self.paths.player(&row.path).is_some() == player
                    && !self.untaken(&row.path, path, player)
                    && self.before(&row.path, path) == Some(true)
                    && matches!(*row.r#ref, ResolvedRef::Target(_)))
                .then_some((&*row.path, &*row.r#ref))
            })
            .collect();
        if declared.len() > 1 {
            let all = matches!(self.paths.object(path), Some(ast::ObjectRef::ChoiceResult(all))
                if all.number == ast::ObjectRefCopyResultNumber::Plural);
            declared.retain(|(at, _)| self.restates(path, at) == Some(true));
            if all && declared.len() > 1 {
                let parts = declared.into_iter().map(|(_, of)| of.clone()).collect();
                return Ok(Some(ResolvedRef::Together(Box::new(ResolvedRefTogether {
                    parts,
                }))));
            }
        }
        match declared.as_slice() {
            [] => Ok(None),
            [(_, one)] => Ok(Some((*one).clone())),
            _ => Err(no("ref:ambiguous")),
        }
    }

    /// Whether a "choose target ..." prints the target at `at`.
    pub(super) fn declares(&self, at: &str) -> bool {
        at.strip_suffix("/what").is_some_and(|step| {
            matches!(self.paths.effect(step), Some(ast::Effect::DeclareTarget(_)))
        })
    }
}

/// CR 601.2c: whether a target group can hold more than one player.
fn several(who: &ast::PlayerRef) -> bool {
    use ast::Amount;
    let count = match who {
        ast::PlayerRef::TargetPlayer(target) => target.count.as_deref(),
        ast::PlayerRef::TargetOpponent(target) => target.count.as_deref(),
        _ => None,
    };
    count.is_some_and(|count| !matches!(count, Amount::Fixed(n) if n.value == 1))
}
