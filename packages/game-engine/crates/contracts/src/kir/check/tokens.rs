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
            self.copied_token(original)?;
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

    /// CR 111.1, 707.2: the original is proved a token on the battlefield:
    /// the object an enclosing choice of tokens named, or an announced
    /// token target. A token's definition is its whole set of copiable
    /// values; a nontoken original (double-faced, face-down or itself
    /// copying) is not admitted.
    fn copied_token(&self, original: &Ref) -> Result<(), KirError> {
        let proved = match original {
            Ref::BoundVar { id } => self.token_choices.contains(id),
            Ref::Target { slot } => {
                *self.domain(*slot)? == TargetDomain::ControlledBattlefieldPermanent
                    && self
                        .env
                        .targets
                        .get(*slot as usize)
                        .and_then(|target| target.filter.as_ref())
                        .and_then(|filter| filter.predicate.as_ref())
                        .is_some_and(|predicate| predicate.0.contains(&Atom::Token))
            }
            _ => false,
        };
        if proved {
            Ok(())
        } else {
            unaudited("token copy of an object not proved a token")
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
        // CR 701.36a, 707.2: populate's capability names every token copy.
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
