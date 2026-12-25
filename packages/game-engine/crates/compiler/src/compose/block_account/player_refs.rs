//! Player-reference resolution inside the block walker.
use super::*;

impl Walker<'_> {
    /// The one "any target" accounted so far (CR 115.4).
    fn any_target(&self) -> Option<i64> {
        let mut slots = self.out.iter().filter_map(|entry| match entry {
            RefEntry::Ref(row) => match row.r#ref.as_ref() {
                ResolvedRef::Target(target)
                    if matches!(
                        entry_path(entry).strip_suffix("/to").and_then(|at| self.paths.effect(at)),
                        Some(ast::Effect::Damage(damage))
                            if matches!(*damage.to, ast::DamageTarget::AnyTarget(_))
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
        use ast::{AbilityNode, ObjectRef, PlayerRef as P};

        let tree = self.tree;
        // CR 102.1: everyone but the one player compared with them.
        if printed == "each-other-player" {
            self.evaluated(path.to_owned());
            return Ok(true);
        }
        // "Each opponent secretly chooses ...": those who choose.
        if path
            .strip_suffix("/who")
            .is_some_and(|step| matches!(self.paths.effect(step), Some(ast::SecretChoice(_))))
        {
            self.evaluated(path.to_owned());
            self.member_row(path);
            return Ok(true);
        }
        let Some(player) = self.paths.player(path) else {
            return Err(Decline(format!("player:{printed}")));
        };
        let in_trigger = event_mention(path);
        match player {
            P::You(_) => {
                let you = controller(you);
                self.refer(path.to_owned(), you);
            }
            P::TargetPlayer(_) | P::TargetOpponent(_) => {
                let slot = self.target(path)?;
                self.refer(path.to_owned(), target_ref(slot));
                self.named.push((Named::Player, path.to_owned()));
                self.player_row(path, Ok(Candidate::Named(target_ref(slot))));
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
                self.player_row(path, Ok(Candidate::Related(relation, target_ref(slot))));
            }
            // CR 608.2c-d: "choose an opponent" binds the player that the
            // following instructions name.
            P::AnOpponent(_)
                if path.strip_suffix("/what").is_some_and(|step| {
                    self.paths
                        .effect(step)
                        .is_some_and(admission::opponent_choice)
                }) =>
            {
                self.evaluated(path.to_owned());
                self.player_row(path, Ok(Candidate::Named(bound_var(path))));
            }
            // CR 400.3: a permanent is returned to its owner's hand.
            P::APlayer(_)
                if path == "/trigger/to/owner"
                    && matches!(self.paths.trigger("/trigger"),
                        Some(ast::Trigger::PutIntoZone(put))
                            if super::super::events::leave_destination(put).is_some()) =>
            {
                self.evaluated(path.to_owned());
                self.player_row(
                    path,
                    Ok(Candidate::Related(
                        PlayerRelation::Owner,
                        event_object(EventObjectRole::LeftBattlefield),
                    )),
                );
            }
            // CR 608.2c: a player chosen or evaluated as the
            // instruction resolves needs a bound variable; a trigger's
            // player other than its event's has no accounted role.
            P::APlayer(_) | P::AnOpponent(_) | P::Controller(_) | P::Owner(_) => {
                self.evaluated(path.to_owned());
                let code = if in_trigger {
                    "ref:unrepresented"
                } else {
                    "ref:evaluated"
                };
                self.player_row(path, Err(code));
            }
            // A member of the group an instruction evaluates is in
            // scope only within that instruction.
            P::EachOpponent(_) | P::EachPlayer(_) => {
                self.evaluated(path.to_owned());
                if !path.strip_suffix("/base").is_some_and(|set| {
                    self.player_rows
                        .iter()
                        .any(|row| row.member && row.at == set)
                }) {
                    self.member_row(path);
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
                    self.player_row(path, Err("ref:evaluated"));
                    return Ok(true);
                }
            }
            P::EachOpponentOf(_) => {
                self.evaluated(path.to_owned());
                self.member_row(path);
            }
            P::Group(group) if listed_player_group(group) => {
                self.evaluated(path.to_owned());
                self.member_row(path);
            }
            // CR 502.3: "each other player's untap step" is every player
            // but the static's controller, fixed by the typed untap
            // static; its "you" is the static's controller.
            P::Filtered(filtered)
                if filtered.random.is_none()
                    && matches!(*filtered.base, P::EachPlayer(_))
                    && crate::operands::player_filter_fields(&filtered.filter) == ["otherThan"]
                    && matches!(filtered.filter.other_than.as_deref(), Some(P::You(_)))
                    && path.strip_suffix("/step/owner").is_some_and(|effect| {
                        tree.nodes(effect).any(|node| {
                            matches!(
                                node,
                                AbilityNode::StaticEffect(ast::StaticEffect::UntapDuringStep(_))
                            )
                        })
                    }) =>
            {
                self.evaluated(path.to_owned());
                self.evaluated(format!("{path}/base"));
                self.refer(format!("{path}/filter/otherThan"), controller(you));
                return Ok(true);
            }
            // Its base and filter are the phrase itself: each player,
            // less the controller.
            player if each_other_player(player) => {
                self.evaluated(path.to_owned());
                self.evaluated(format!("{path}/base"));
                self.member_row(path);
                return Ok(true);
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
                    ) if !self.grouped => {
                        Candidate::Named(kernel_player_ref(Role::DefendingPlayer))
                    }
                    ("triggered", Some(ast::Trigger::PlayerAttacks(attack)))
                        if attack.per == ast::TriggerPlayerAttacksPer::Attacker =>
                    {
                        Candidate::Named(kernel_player_ref(Role::DefendingPlayer))
                    }
                    ("static", _) => Candidate::Related(PlayerRelation::Defending, source()),
                    _ => return Err(no("player:defending-player")),
                };
                match &candidate {
                    Candidate::Named(player) => self.refer(path.to_owned(), player.clone()),
                    Candidate::Related(relation, of) => {
                        self.derive(path.to_owned(), *relation, of.clone());
                    }
                }
                self.player_row(path, Ok(candidate));
            }
            P::AttackingPlayer(_) if !in_trigger => {
                let player =
                    kernel_player_ref(mtg_contracts::kir::EventPlayerRole::AttackingPlayer);
                if !self.player_rows.iter().any(|row| {
                    event_mention(&row.at) && row.named == Ok(Candidate::Named(player.clone()))
                }) {
                    return Err(no("player:attacking-player"));
                }
                self.refer(path.to_owned(), player);
            }
            // CR 508.3: these complete player filters are read by the
            // defender matcher, independently of a body player's scope.
            // CR 607.2d: the lowerers name it by the choice that is open.
            P::ChosenPlayer(_) => match self.declared_player(path) {
                Some(target) => self.refer(path.to_owned(), target),
                None => self.evaluated(path.to_owned()),
            },
            P::EnchantedPlayer(_)
                if in_trigger
                    || (self.kind == "static" && path.ends_with("/filter/controlledBy")) =>
            {
                self.evaluated(path.to_owned())
            }
            P::Filtered(_)
                if matches!(
                    self.trigger,
                    Some(ast::Trigger::Attacks(_) | ast::Trigger::PlayerAttacks(_))
                ) && (path == "/trigger/whom" || path.starts_with("/trigger/whom/"))
                    && super::super::events::attack_player(player).is_some() =>
            {
                self.evaluated(path.to_owned());
            }
            // CR 508.3d, 102.2-102.3: "another player attacks": the base
            // and filter are the phrase itself, as is "another of your
            // opponents" beside the one whose life it is compared with.
            P::Filtered(_)
                if path == "/trigger/who"
                    && matches!(self.trigger, Some(ast::Trigger::PlayerAttacks(_)))
                    && super::super::events::another_player(player) =>
            {
                self.evaluated(path.to_owned());
                self.evaluated(format!("{path}/base"));
                self.refer(format!("{path}/filter/otherThan"), controller(you));
                return Ok(true);
            }
            P::Filtered(_)
                if path == "/condition/comparison/value/of"
                    && super::super::condition::another_opponent(player).is_some() =>
            {
                self.evaluated(path.to_owned());
                self.evaluated(format!("{path}/base"));
                self.player_anaphor(&format!("{path}/filter/otherThan"), Pronoun::Demonstrative);
                return Ok(true);
            }
            P::Filtered(filtered)
                if let Some(read) = crate::rules::card_result::player_result_read(filtered) =>
            {
                let prior = self.player_result_antecedent(path, filtered, read)?;
                self.refer(
                    path.to_owned(),
                    ResolvedRef::Past(Past::Player(prior.into())),
                );
            }
            // CR 102.2-102.3, 608.2h: the players a count reads, each by
            // its own measure; the base and filter are walked as members.
            P::Filtered(_)
                if path.strip_suffix("/of").is_some_and(|count| {
                    tree.nodes(count).any(|node| {
                        matches!(node, AbilityNode::Amount(ast::Amount::PlayerCount(_)))
                    })
                }) =>
            {
                self.evaluated(path.to_owned());
            }
            // CR 608.2c/h: the subject or damage recipient binds one
            // member. Walk its filter too, including any target slot.
            P::Filtered(group)
                if !in_trigger
                    && path.starts_with("/effects/")
                    && (path
                        .strip_suffix("/who")
                        .or_else(|| {
                            // "Each friend" acts, chooses and shuffles.
                            (group.filter.friend_or_foe)?;
                            (path.strip_suffix("/chosenBy"))
                                .or_else(|| path.strip_suffix("/library/owner"))
                        })
                        .is_some_and(|p| self.paths.effect(p).is_some())
                        || path.strip_suffix("/to/ref").is_some_and(|p| {
                            matches!(self.paths.effect(p), Some(ast::Effect::Damage(_)))
                        })) =>
            {
                if group.random.is_some() {
                    return Err(no("player:random"));
                }
                let fields = crate::operands::player_filter_fields(&group.filter);
                if !matches!(group.base.as_ref(), P::EachPlayer(_) | P::EachOpponent(_)) {
                    return Err(no("player:filtered:base"));
                }
                match fields.as_slice() {
                    [
                        "controls" | "friendOrFoe" | "handSize" | "counterConstraints"
                        | "otherThan",
                    ] => {}
                    ["other"]
                        if matches!(group.base.as_ref(), P::EachOpponent(_))
                            && matches!(self.trigger, Some(ast::Trigger::DealsDamage(d)) if super::super::events::damage_to_opponent(d)) =>
                        {}
                    _ if super::super::reads_player_history(&group.filter) => {}
                    _ => return Err(Decline(format!("player:filtered:{}", fields.join("+")))),
                }
                self.evaluated(path.to_owned());
                self.member_row(path);
            }
            P::ReplacementEventPlayer(player)
                if let Some(affected) = self
                    .paths
                    .ability("")
                    .and_then(|block| affected_player(self.paths, block, player, path)) =>
            {
                self.refer(path.to_owned(), affected);
            }
            // CR 615.5: the player the prevented damage would have been
            // dealt to.
            P::PreventionEventPlayer(_) if path.contains("/prevention/after/") => {
                self.refer(
                    path.to_owned(),
                    kernel_player_ref(mtg_contracts::kir::EventPlayerRole::DamagedPlayer),
                );
            }
            // Located boundaries, each with its owner: other filtered
            // groups, "those players" and "a player" groups
            // (CAP-5 PRs 3 and 5); "any one of" and
            // "a player of choice" (S2); the enchanted player (S4); the
            // attacking player (S3); an event's player in a replacement
            // or prevention (S5); the monarch and the initiative
            // (designations); "your team" (CR 102.3-102.4); the
            // active player and a definite player (no accounted role).
            P::Filtered(_)
            | P::ThosePlayers(_)
            | P::Group(_)
            | P::AnyOneOf(_)
            | P::PlayerOfChoice(_)
            | P::EnchantedPlayer(_)
            | P::AttackingPlayer(_)
            | P::ReplacementEventPlayer(_)
            | P::PreventionEventPlayer(_)
            | P::TheMonarch(_)
            | P::TheInitiativeHolder(_)
            | P::YourTeam(_)
            | P::ActivePlayer(_)
            | P::InDirection(_) => return Err(Decline(format!("player:{printed}"))),
            // A definite player whose tie a player breaks by choice.
            P::Definite(definite) if definite.tie_chooser.is_some() => {
                return Err(no("extremum:tie-choice"));
            }
            P::Definite(_) => return Err(Decline(format!("player:{printed}"))),
        }
        Ok(false)
    }

    /// CR 115.1, 608.2c: whom "the chosen player" names after "choose target
    /// opponent": the one player an earlier step declared.
    fn declared_player(&self, path: &str) -> Option<ResolvedRef> {
        let mut declared = self.player_rows.iter().filter_map(|row| {
            let step = row.at.strip_suffix("/what")?;
            if !matches!(self.paths.effect(step), Some(ast::Effect::DeclareTarget(_)))
                || self.before(&row.at, path) != Some(true)
            {
                return None;
            }
            match &row.named {
                Ok(Candidate::Named(player)) => Some(player.clone()),
                _ => None,
            }
        });
        declared.next().filter(|_| declared.next().is_none())
    }
}
