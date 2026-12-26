//! Token and card-copy verbs: token recipe and count (CR 111), copies of
//! exiled cards (CR 707.12).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Tokens;

impl VerbDesc for Tokens {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::CopyCard { what, count } => {
                walk.set(what)?;
                walk.amount(count)
            }
            Verb::CreateTokens {
                controller,
                parts,
                attacking,
                counters,
                attached,
                ..
            } => {
                walk.attack_entry(attacking.as_ref())?;
                attached.iter().try_for_each(|host| walk.set(host))?;
                // CR 107.2: as for a stat, an unavailable number is zero.
                for entry in counters {
                    walk.partial_operand(|part| part.amount(&entry.amount))?;
                    walk.amount(&entry.amount)?;
                }
                if parts.is_empty()
                    || (parts.len() > 1
                        && parts
                            .iter()
                            .any(|part| matches!(part.token, TokenSpec::Copy { .. })))
                {
                    return Err(KirError::Type(
                        "token creation needs recipes or a sole copy".into(),
                    ));
                }
                if !walk.linked_owners(controller) {
                    walk.player(controller)?;
                }
                for TokenPart { count, token } in parts {
                    walk.amount(count)?;
                    match token {
                        TokenSpec::Recipe(recipe) => {
                            recipe.validate().map_err(KirError::Type)?;
                            if recipe.enchant.is_some() != attached.is_some() {
                                return Err(KirError::Type("an Aura token's host".into()));
                            }
                            for stat in recipe.power.iter().chain(&recipe.toughness) {
                                // CR 107.2: an unavailable stat can be zero
                                // without preventing creation of the token.
                                walk.partial_operand(|part| part.amount(stat))?;
                                walk.amount(stat)?;
                            }
                        }
                        TokenSpec::Copy {
                            original,
                            exceptions,
                        } => {
                            walk.expect(
                                original,
                                &[RefKind::Object, RefKind::Pool],
                                "copy original",
                            )?;
                            copied(exceptions)?;
                        }
                    }
                }
                Ok(())
            }
            _ => foreign(verb),
        }
    }

    fn audit(
        &self,
        walk: &Walk<'_, '_>,
        verb: &Verb,
        evaluated: Option<(&'static VerbSignature, Evaluated<'_>)>,
    ) -> Result<Tiers, KirError> {
        let Some((_, operands)) = evaluated else {
            foreign(verb)
        };
        match operands {
            Evaluated::Tokens {
                controller,
                parts,
                attacking,
                counters,
                attached,
                ..
            } => {
                walk.audit_attack_entry(attacking)?;
                attached.map_or(Ok(()), |host| walk.named_host(host))?;
                for entry in counters {
                    // CR 122.1, 306.5b: loyalty comes from the printed value.
                    if !entry.counter.valid() || walk.player_group.is_some() {
                        return unaudited("token entry counters");
                    }
                    walk.counts(Read::Step, &entry.amount)?;
                }
                parts.iter().try_fold(Tiers::ALL, |tiers, part| {
                    walk.counts(Read::Step, &part.count)?;
                    Ok(tiers.meet(walk.audit_evaluated_tokens(
                        controller,
                        &part.count,
                        &part.token,
                        attacking.is_none() && counters.is_empty(),
                    )?))
                })
            }
            // CR 707.12: the cards an earlier exile of this instruction
            // moved, or the source's linked exile, a fixed number of times.
            Evaluated::CopyCard { what, count } => {
                let exiled = match what {
                    SetExpr::Past {
                        of: Past::Step { .. },
                        reached,
                        ..
                    } => *reached == Some(ZoneExpr::Exile),
                    SetExpr::Past {
                        of: Past::Linked { .. },
                        ..
                    } => true,
                    _ => false,
                };
                if !exiled || count.as_fixed().is_none() {
                    return unaudited("card copy subject or count");
                }
                Ok(Tiers::EXECUTES)
            }
            _ => foreign(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::CreateTokens {
                parts, counters, ..
            } => {
                for entry in counters {
                    super::counters::capabilities(&entry.counter, &entry.amount, out);
                }
                for part in parts {
                    capabilities(&part.token, out);
                }
            }
            Verb::CopyCard { .. } => {}
            _ => foreign(verb),
        }
    }
}

impl Walk<'_, '_> {
    /// CR 108.3, 111.2, 608.2f: the owners of the linked exiled cards an
    /// enclosing [`Node::BindObjects`] holds, each creating once. Only a
    /// creation names them, so no reader of one player meets the group.
    fn linked_owners(&self, player: &PlayerExpr) -> bool {
        matches!(player, PlayerExpr::OwnerOf { object: Ref::BoundVar { id } }
            if self.linked_pool == Some(*id))
    }

    /// CR 508.4: a named defender is a player; "the same as" names an
    /// object whose attack is read.
    pub(super) fn attack_entry(&mut self, attacking: Option<&AttackEntry>) -> Result<(), KirError> {
        match attacking {
            None | Some(AttackEntry::Chosen { player: None }) => Ok(()),
            Some(
                AttackEntry::Chosen {
                    player: Some(player),
                }
                | AttackEntry::Player { player },
            ) => self
                .expect(player, &[RefKind::Player], "attack defender")
                .map(drop),
            Some(AttackEntry::SameAs { object }) => self
                .expect(object, &[RefKind::Object], "attack like")
                .map(drop),
        }
    }

    /// CR 508.4, 506.3: the entrant's controller chooses its defender as it
    /// enters, or the effect names a player its executor reads as the step
    /// is performed, or the cost-moved object whose paid attack it attacks
    /// like (CR 702.49c, 506.4c); with none, it doesn't attack.
    pub(super) fn audit_attack_entry(
        &self,
        attacking: Option<&AttackEntry>,
    ) -> Result<(), KirError> {
        match attacking {
            None
            | Some(AttackEntry::Chosen { player: None })
            | Some(AttackEntry::SameAs {
                object:
                    Ref::Past {
                        of: Past::Cost { .. },
                        role: StepRole::Objects,
                        side: None,
                    },
            }) => Ok(()),
            Some(AttackEntry::SameAs { .. }) => unaudited("attack like"),
            Some(
                AttackEntry::Chosen {
                    player: Some(player),
                }
                | AttackEntry::Player { player },
            ) => {
                let fixed = matches!(attacking, Some(AttackEntry::Player { .. }));
                match player {
                    Ref::BoundVar { id } if self.player_group == Some(*id) => Ok(()),
                    Ref::Target { .. } if fixed => Ok(()),
                    Ref::EventPlayer { role }
                        if (fixed || self.env.event.is_some_and(EventPattern::names_defender))
                            && self.supplies_event_player(&PlayerExpr::Is { who: *player }) =>
                    {
                        Ok(())
                    }
                    _ => unaudited("attack defender"),
                }
            }
        }
    }

    /// CR 111.1-111.4, 111.10: the ability's controller, the event's player,
    /// an announced player target (CR 111.2: its owner and controller; an
    /// illegal target creates nothing, CR 608.2b), or the current or
    /// last-known controller of an announced permanent target or of the
    /// event's object (CR 608.2h) creates this part's tokens.
    /// CR 107.3, 608.2h: the count is a positive fixed number or a quantity
    /// the shared evaluator reads once as the step is performed
    /// and zero creates nothing. A computed
    /// power or toughness audits as the same kind of quantity.
    /// CR 111.3, 602.2, 603.1, 605.3: a recipe's mana, activated and
    /// triggered abilities check as the same abilities printed on a
    /// permanent would. A positive fixed number of creature tokens for "you"
    /// with none of them keeps its Hosting review.
    fn audit_evaluated_tokens(
        &self,
        controller: &PlayerExpr,
        count: &Amount,
        token: &TokenSpec,
        settled: bool,
    ) -> Result<Tiers, KirError> {
        let you = matches!(
            controller,
            PlayerExpr::Is {
                who: Ref::Controller { .. },
            }
        );
        match controller {
            _ if you => {}
            PlayerExpr::Is {
                who: Ref::BoundVar { id },
            } if self.player_group == Some(*id) => {}

            player if self.linked_owners(player) => {}
            player if self.supplies_event_player(player) => {}
            // The type check has proved the slot a player target.
            PlayerExpr::Is {
                who: Ref::Target { .. } | Ref::ChosenOpponent,
            } => {}
            PlayerExpr::ControllerOf {
                object: Ref::Target { slot, .. },
            } if self.target_records_controller(*slot) => {}
            PlayerExpr::ControllerOf {
                object: Ref::EventObject { .. },
            } => {}
            player if player.is_group() || player.target_or_controller_slot().is_some() => {
                self.names(player)?
            }
            _ => return unaudited("token controller"),
        }
        if let TokenSpec::Copy { original, .. } = token {
            self.copied_original(original)?;
            if !you {
                return unaudited("token copy controller");
            }
        }
        let plain = match token {
            TokenSpec::Recipe(recipe) => {
                // CR 608.2h: a computed power or toughness is read once, as
                // the tokens are created, for every creator alike; a
                // per-member read would differ between creators.
                for stat in recipe.power.iter().chain(&recipe.toughness) {
                    if stat.as_fixed().is_none() {
                        if self.player_group.is_some() {
                            return unaudited("token stat read per member");
                        }
                        self.counts(Read::Step, stat)?;
                    }
                }
                let abilities = &recipe.abilities;
                let plain = abilities.mana_abilities.is_empty()
                    && abilities.activated.is_empty()
                    && abilities.triggered.is_empty()
                    && abilities.static_abilities.is_empty();
                if !plain {
                    super::super::tiers::token_ability_tiers(&recipe.definition(String::new()))?;
                }
                plain
                    && recipe.evaluated()
                    && recipe.kind == CardKind::Creature
                    && recipe.additional_types.is_empty()
                    && !recipe.legendary
            }
            TokenSpec::Copy { .. } => false,
        };
        if count.as_fixed().is_some() {
            Self::fixed_at_least(count, 1, "token count")?;
            if count.as_fixed().and_then(Quantity::to_u32).is_none() {
                return kind("token count above the supported range");
            }
            if you && plain && settled {
                return Ok(Tiers::HOSTING);
            }
        }
        Ok(Tiers::EXECUTES)
    }

    /// CR 111.1, 707.2, 608.2b: the original is a permanent or a card the
    /// step reads as it is performed: an announced permanent or graveyard
    /// card, the object an enclosing battlefield choice named, the one object
    /// an earlier step or the paid cost acted on (CR 608.2c), or an object a
    /// reference of an activated or triggered ability that functions on the
    /// battlefield (CR 113.6) names: its source, the permanent it is attached
    /// to (CR 301.5, 303.4), or its event's object (CR 603.2). An original
    /// that left the battlefield is read as it last existed there (CR 400.7,
    /// 608.2h, 603.10a). Which capability it needs is [`copy_original`]'s
    /// answer.
    pub(super) fn copied_original(&self, original: &Ref) -> Result<CopyOriginal, KirError> {
        let proof = match original {
            // CR 607.2a: a card exiled with the source.
            Ref::BoundVar { id } if self.linked_pool == Some(*id) => {
                copy_original(OriginalDomain::Reference)
            }
            Ref::BoundVar { id } => self
                .permanent_choices
                .iter()
                .rev()
                .find(|(var, _, single)| var == id && *single)
                .and_then(|(_, set, _)| copy_original(OriginalDomain::Chosen(set))),
            Ref::Target { slot, .. } => {
                self.target(*slot)?;
                self.env
                    .targets
                    .get(*slot as usize)
                    .and_then(|target| copy_original(OriginalDomain::Target(target)))
            }
            Ref::Source
                if self.env.context == Context::Activated
                    && self.env.source_zone == FunctioningZone::Graveyard
                    && self.env.exiles_source =>
            {
                copy_original(OriginalDomain::Reference)
            }
            Ref::Source | Ref::AttachedTo
                if matches!(self.env.context, Context::Activated | Context::Triggered)
                    && self.env.source_zone == FunctioningZone::Battlefield =>
            {
                copy_original(OriginalDomain::Reference)
            }
            Ref::EventObject { role }
                if self.env.context == Context::Triggered
                    && self.env.source_zone == FunctioningZone::Battlefield
                    && self.env.event.is_some_and(|event| {
                        // CR 400.7d: or the card it became where it went.
                        event.supplies_battlefield_object(*role)
                            || (event.departs(*role)
                                || *role == EventObjectRole::ZoneChangeSuccessor)
                                && event.supplies_object(*role)
                    }) =>
            {
                copy_original(OriginalDomain::Reference)
            }
            Ref::Past {
                of: Past::Cost { .. },
                role: StepRole::Objects,
                ..
            } => copy_original(OriginalDomain::Reference),
            Ref::Past {
                of: Past::Step { id },
                role: StepRole::Objects,
                side,
            } if (self.producer(*id)).is_some_and(|step| step.copied(*side)) => {
                copy_original(OriginalDomain::Reference)
            }
            _ => None,
        };
        proof.map_or_else(
            || unaudited("copy of an object not proved a permanent or a card"),
            Ok,
        )
    }
}

/// Where a token copy's original comes from.
#[derive(Clone, Copy)]
pub(crate) enum OriginalDomain<'a> {
    /// An announced target.
    Target(&'a TargetSpec),
    /// The set an enclosing object choice binds from.
    Chosen(&'a SetExpr),
    /// An object a reference names: an ability's source, host or event object
    /// (CR 113.7a, 608.2h), or that of an earlier step or the cost.
    Reference,
}

/// What a token copy's original is proved to be (CR 707.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CopyOriginal {
    /// A token its creator controls (populate, "target token you control"),
    /// whose definition is its whole set of copiable values.
    Token,
    /// Any other permanent or card: double-faced, face down or a nontoken
    /// (CR 707.8a, 708.2), or a referenced object as it last existed.
    Permanent,
}

/// CR 111.1, 707.2: the one classifier of a token copy's original. The
/// checker admits a copy only when it answers, and requirements derive
/// `PopulateV1` alone for [`CopyOriginal::Token`] and also
/// `PermanentCopyTokensV1` for [`CopyOriginal::Permanent`], so a build
/// that only copies tokens refuses a wider original.
pub(crate) fn copy_original(domain: OriginalDomain<'_>) -> Option<CopyOriginal> {
    let tokens = |filter: &Pred| filter.0.contains(&Atom::Token);
    match domain {
        // CR 707.2: a permanent, or a card in a graveyard; the engine makes
        // no token of an instant or sorcery card (CR 111.5).
        OriginalDomain::Target(target) => match target.route()? {
            TargetRoute::Object => Some(match target.permanent() {
                Some(is) if is.names_you() && tokens(is) => CopyOriginal::Token,
                _ => CopyOriginal::Permanent,
            }),
            _ => None,
        },
        OriginalDomain::Chosen(SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter,
        }) => Some(if tokens(filter) {
            CopyOriginal::Token
        } else {
            CopyOriginal::Permanent
        }),
        // "For each of those creatures, create a copy of that creature".
        OriginalDomain::Chosen(SetExpr::Targets { .. } | SetExpr::Past { .. })
        | OriginalDomain::Reference => Some(CopyOriginal::Permanent),
        _ => None,
    }
}

/// The capabilities of the token copies `node` makes from `targets` and
/// its own object choices (requirements' side of [`copy_original`]).
#[doc(hidden)]
pub fn copy_capabilities(targets: &[TargetSpec], node: &Node, out: &mut BTreeSet<Capability>) {
    visit_verbs(node, &mut |verb| {
        let Verb::CreateTokens { parts, .. } = verb else {
            return;
        };
        let Some(TokenSpec::Copy { original, .. }) = TokenPart::sole_copy(parts) else {
            return;
        };
        let domain = match original {
            Ref::Target { slot, .. } => targets.get(*slot as usize).map(OriginalDomain::Target),
            Ref::BoundVar { id } => {
                // Sibling scopes may reuse a binder id, so every choice or
                // object for-each (CR 608.2f) that binds it is classified:
                // the requirement may over-state the checker's
                // nearest-binder reading, never under-state it.
                let mut sets = Vec::new();
                node.any_node(&mut |node| {
                    let from = match node {
                        Node::Choose {
                            var,
                            domain: ChoiceDomain::Objects { set, .. },
                            ..
                        }
                        | Node::ForEach {
                            var,
                            over: Domain::Objects { set },
                            ..
                        } if var == id => set,
                        _ => return false,
                    };
                    sets.push(from.clone());
                    false
                });
                for set in &sets {
                    insert(Some(OriginalDomain::Chosen(set)), out);
                }
                return;
            }
            Ref::Source | Ref::AttachedTo | Ref::EventObject { .. } | Ref::Past { .. } => {
                Some(OriginalDomain::Reference)
            }
            _ => None,
        };
        insert(domain, out);
    });
    fn insert(domain: Option<OriginalDomain<'_>>, out: &mut BTreeSet<Capability>) {
        if domain.and_then(copy_original) == Some(CopyOriginal::Permanent) {
            out.insert(Capability::PermanentCopyTokensV1);
        }
    }
}

/// CR 111.10: noncreature (predefined) tokens; CR 111.3-111.4: creature
/// tokens, with the reviewed multi-type, hexproof/shroud, indestructible
/// (CR 702.12) and fixed-colour protection (CR 702.16) surfaces.
fn capabilities(token: &TokenSpec, out: &mut BTreeSet<Capability>) {
    if let TokenSpec::Recipe(TokenRecipe {
        back: Some(back), ..
    }) = token
    {
        capabilities(&TokenSpec::Recipe(back.as_ref().clone()), out);
    }
    match token {
        TokenSpec::Recipe(spec) if !spec.is_creature() => {
            out.insert(Capability::PredefinedArtifactTokensV1);
            out.extend(indestructible(spec));
        }
        // CR 701.36a, 707.2: populate's capability names every token copy;
        // a copy of a permanent not proved a token also needs
        // `PermanentCopyTokensV1` (`copy_capabilities`).
        TokenSpec::Copy { .. } => {
            out.insert(Capability::PopulateV1);
        }
        TokenSpec::Recipe(spec) => {
            out.insert(Capability::CreatureTokensV1);
            if !spec.additional_types.is_empty() {
                out.insert(Capability::MultiTypeCreatureTokensV1);
            }
            out.extend(indestructible(spec));
            let keywords = &spec.abilities.keywords;
            if keywords
                .iter()
                .any(|k| matches!(k.name, KeywordAbility::Hexproof | KeywordAbility::Shroud))
            {
                out.insert(Capability::AttachmentsV1);
            }
            out.extend(
                keywords
                    .iter()
                    .filter(|k| k.name.is_color_protection())
                    .filter_map(|k| k.name.facts().capability),
            );
        }
    }
}

fn indestructible(recipe: &TokenRecipe) -> Option<Capability> {
    recipe
        .abilities
        .keywords
        .has(KeywordAbility::Indestructible)
        .then_some(Capability::IndestructibleV1)
}

/// CR 707.9a-d: the exceptions of a token copy or a copy on the stack. "This
/// ability" (CR 707.9a) is a permanent's that becomes a copy alone.
pub(super) fn copied(exceptions: &[CopyChange]) -> Result<(), KirError> {
    (exceptions.iter())
        .try_for_each(|change| change.admitted(false))
        .map_err(|refused| KirError::Type(format!("copy exception: {refused}")))
}
