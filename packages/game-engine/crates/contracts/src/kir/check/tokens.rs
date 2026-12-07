//! Token recipe and count (CR 111).
use super::*;

impl Walk<'_, '_> {
    /// CR 111.1-111.4, 111.10: the ability's controller, the event's player,
    /// or the current or last-known controller of an announced permanent
    /// target or of the event's object (CR 608.2h) creates tokens of one
    /// exact recipe. CR 107.3, 608.2h: the count is a positive fixed
    /// number or a quantity the shared evaluator reads once as the step is
    /// performed (`audit_evaluated` has checked it); zero creates nothing.
    /// A positive fixed number of plain creature tokens for "you" keeps its
    /// Hosting review.
    pub(super) fn audit_evaluated_tokens(
        &self,
        controller: &PlayerExpr,
        count: &Amount,
        token: &TokenSpec,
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

            player if self.supplies_event_player(player) => {}
            PlayerExpr::ControllerOf {
                object: Ref::Target { slot },
            } if self.target_has_facts(*slot) => {}
            PlayerExpr::ControllerOf {
                object: Ref::EventObject { .. },
            } => {}
            player if player.is_group() => self.audit_evaluated_player(player)?,
            _ => return unaudited("token controller"),
        }
        if let TokenSpec::Copy { original } = token {
            self.copied_original(original)?;
            if !you {
                return unaudited("token copy controller");
            }
        }
        if let TokenSpec::Predefined { kind } = token {
            super::super::tiers::activation_surfaces(&kind.definition(String::new()))
                .map_err(KirError::Unaudited)?;
        }
        if count.as_fixed().is_some() {
            Self::fixed_at_least(count, 1, "token count")?;
            if count.as_fixed().and_then(Quantity::to_u32).is_none() {
                return kind("token count above the supported range");
            }
            if you
                && matches!(token, TokenSpec::Creature { spec } if spec.additional_types.is_empty())
            {
                return Ok(Tiers::HOSTING);
            }
        }
        Ok(Tiers::EXECUTES)
    }

    /// CR 111.1, 707.2, 608.2b: the original is a battlefield permanent the
    /// step reads as it is performed: an announced battlefield-permanent
    /// target, the object an enclosing battlefield choice named, or the
    /// source of an activated or triggered ability that functions on the
    /// battlefield (CR 113.6), read as it last existed once it has left (CR
    /// 608.2h). Which capability it needs is [`copy_original`]'s answer.
    fn copied_original(&self, original: &Ref) -> Result<CopyOriginal, KirError> {
        let proof = match original {
            Ref::BoundVar { id } => self
                .permanent_choices
                .iter()
                .rev()
                .find(|(var, _)| var == id)
                .and_then(|(_, set)| copy_original(OriginalDomain::Chosen(set))),
            Ref::Target { slot } => {
                self.domain(*slot)?;
                self.env
                    .targets
                    .get(*slot as usize)
                    .and_then(|target| copy_original(OriginalDomain::Target(target)))
            }
            // CR 603.10a: a trigger on an object leaving the battlefield
            // looks back, so its source may already be gone as it
            // triggers; no reviewed card copies its source that way yet.
            Ref::Source
                if self
                    .env
                    .event
                    .is_some_and(|event| looks_back(event.pattern())) =>
            {
                return unaudited("token copy of a source read by look-back");
            }
            Ref::Source
                if matches!(self.env.context, Context::Activated | Context::Triggered)
                    && self.env.source_zone == FunctioningZone::Battlefield =>
            {
                copy_original(OriginalDomain::Source)
            }
            _ => None,
        };
        proof.map_or_else(
            || unaudited("token copy of an object not proved a permanent"),
            Ok,
        )
    }
}

/// CR 603.10a: an event matched on the battlefield immediately before its
/// object left it.
fn looks_back(pattern: &EventPattern) -> bool {
    pattern.alternatives().any(|event| match event {
        EventPattern::Dies { .. }
        | EventPattern::Sacrifices { .. }
        | EventPattern::LeavesBattlefield { .. } => true,
        EventPattern::Grouped { pattern, .. } => looks_back(pattern),
        _ => false,
    })
}

/// Where a token copy's original comes from.
#[derive(Clone, Copy)]
pub(crate) enum OriginalDomain<'a> {
    /// An announced target.
    Target(&'a TargetSpec),
    /// The set an enclosing object choice binds from.
    Chosen(&'a SetExpr),
    /// The ability's own battlefield source (CR 113.7a, 608.2h).
    Source,
}

/// What a token copy's original is proved to be (CR 707.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CopyOriginal {
    /// A token its creator controls (populate, "target token you control"),
    /// whose definition is its whole set of copiable values.
    Token,
    /// Any battlefield permanent: double-faced, face down or a nontoken
    /// (CR 707.8a, 708.2), or an ability's source as it last existed.
    Permanent,
}

/// CR 111.1, 707.2: the one classifier of a token copy's original. The
/// checker admits a copy only when it answers, and requirements derive
/// `PopulateV1` alone for [`CopyOriginal::Token`] and also
/// `PermanentCopyTokensV1` for [`CopyOriginal::Permanent`], so a build
/// that only copies tokens refuses a wider original.
pub(crate) fn copy_original(domain: OriginalDomain<'_>) -> Option<CopyOriginal> {
    let tokens = |predicate: Option<&Pred>| predicate.is_some_and(|p| p.0.contains(&Atom::Token));
    match domain {
        OriginalDomain::Target(target) if target.domain.is_battlefield_permanent() => Some(
            if target.domain == TargetDomain::ControlledBattlefieldPermanent
                && tokens(
                    target
                        .filter
                        .as_ref()
                        .and_then(|filter| filter.predicate.as_ref()),
                )
            {
                CopyOriginal::Token
            } else {
                CopyOriginal::Permanent
            },
        ),
        OriginalDomain::Chosen(SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter,
        }) => Some(if tokens(Some(filter)) {
            CopyOriginal::Token
        } else {
            CopyOriginal::Permanent
        }),
        OriginalDomain::Source => Some(CopyOriginal::Permanent),
        _ => None,
    }
}

/// The capabilities of the token copies `node` makes from `targets` and
/// its own object choices (requirements' side of [`copy_original`]).
pub(crate) fn copy_capabilities(
    targets: &[TargetSpec],
    node: &Node,
    out: &mut BTreeSet<Capability>,
) {
    visit_verbs(node, &mut |verb| {
        let Verb::CreateTokens {
            token: TokenSpec::Copy { original },
            ..
        } = verb
        else {
            return;
        };
        let domain = match original {
            Ref::Target { slot } => targets.get(*slot as usize).map(OriginalDomain::Target),
            Ref::BoundVar { id } => {
                // Sibling scopes may reuse a binder id, so every choice that
                // binds it is classified: the requirement may over-state the
                // checker's nearest-binder reading, never under-state it.
                let mut sets = Vec::new();
                node.any_node(&mut |node| {
                    if let Node::Choose {
                        var,
                        domain: ChoiceDomain::Objects { set: from, .. },
                        ..
                    } = node
                        && var == id
                    {
                        sets.push(from.clone());
                    }
                    false
                });
                for set in &sets {
                    insert(Some(OriginalDomain::Chosen(set)), out);
                }
                return;
            }
            Ref::Source => Some(OriginalDomain::Source),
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

/// CR 111.10: predefined artifact tokens; CR 111.3-111.4: creature tokens,
/// with the reviewed multi-type and hexproof/shroud surfaces.
pub(super) fn capabilities(token: &TokenSpec, out: &mut BTreeSet<Capability>) {
    match token {
        TokenSpec::Predefined { .. } => {
            out.insert(Capability::PredefinedArtifactTokensV1);
        }
        // CR 701.36a, 707.2: populate's capability names every token copy;
        // a copy of a permanent not proved a token also needs
        // `PermanentCopyTokensV1` (`copy_capabilities`).
        TokenSpec::Copy { .. } => {
            out.insert(Capability::PopulateV1);
        }
        TokenSpec::Creature { spec } => {
            out.insert(Capability::CreatureTokensV1);
            if !spec.additional_types.is_empty() {
                out.insert(Capability::MultiTypeCreatureTokensV1);
            }
            if spec
                .keywords
                .iter()
                .any(|k| matches!(k, KeywordAbility::Hexproof | KeywordAbility::Shroud))
            {
                out.insert(Capability::AttachmentsV1);
            }
        }
    }
}
