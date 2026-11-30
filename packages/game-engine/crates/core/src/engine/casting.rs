use super::*;
use mtg_contracts::kir::{PlayAction, PlayZone, Pred, Scope, SetExpr, StaticRule, TurnUseLimit};

/// Identity of the permission used for a cast (CR 601.2a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::engine) enum PlayPermissionId {
    Resolved(EffectId),
    Static(ObjectId),
    Adventure,
    /// CR 608.2g: the resolving instruction of this stack entry.
    Resolution(StackId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct PlayPermissionUse {
    pub permission: PlayPermissionId,
    pub count: u32,
}

enum PlayScope<'a> {
    Exact(&'a [ObjectId]),
    Filter(&'a Pred),
    /// Exact cards, each cast only as a spell the filter admits: the chosen
    /// face's characteristics decide (CR 601.3e, 709.3a, 715.3a), as in
    /// cascade's and discover's "if the resulting spell's mana value"
    /// (CR 702.85a, 701.57a).
    ExactSpell(&'a [ObjectId], &'a Pred),
}

/// Where a permission's cards are (CR 400.1). A resolving instruction names
/// its exact cards wherever it found them (CR 608.2g): the caster's own
/// hidden or graveyard cards, or exiled cards of any owner (CR 108.3).
#[derive(Clone, Copy)]
enum PlayOrigin {
    Zone(PlayZone),
    Instruction,
}

struct PlayPermission<'a> {
    id: PlayPermissionId,
    origin: PlayOrigin,
    action: PlayAction,
    scope: PlayScope<'a>,
    use_limit: Option<TurnUseLimit>,
}

#[derive(Clone, Copy)]
enum GrantChoice {
    Printed,
    Unlimited,
    Limited(ObjectId),
}

pub(super) struct SpellAnnouncement {
    player: PlayerId,
    original_object: ObjectId,
    cast_from: Zone,
    face: CardFace,
    /// CR 702.37c: cast face down using its morph ability.
    face_down: bool,
    play_permission: Option<PlayPermissionId>,
}

impl SpellAnnouncement {
    fn ordinary_graveyard(&self) -> bool {
        matches!(self.cast_from, Zone::Graveyard { .. }) && self.play_permission.is_some()
    }
}

/// CR 608.2g: a spell an effect casts while `owner` resolves. It returns to
/// the suspended resolution at `resume`; no player receives priority.
pub(super) struct ResolutionCast {
    pub owner: StackId,
    pub resume: FrameLink,
    pub without_mana_cost: bool,
    pub graveyard_exile: bool,
}

impl RulesTxn {
    pub(super) fn announcement_mana_frame(&mut self, cast: Casting) -> Result<Frame, String> {
        self.lock_spell_cost()?;
        Ok(Frame::Mana { cast })
    }

    fn priority_spell_announcement(
        &self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
        face_down: bool,
    ) -> Result<SpellAnnouncement, RuleError> {
        let proposal =
            self.priority_spell_with_grant(player, card, face, face_down, GrantChoice::Printed);
        match proposal {
            Err(RuleError::Illegal(_)) if !face_down => self
                .priority_spell_with_grant(player, card, face, false, GrantChoice::Unlimited)
                .or(proposal),
            _ => proposal,
        }
    }

    fn priority_spell_with_grant(
        &self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
        face_down: bool,
        grant: GrantChoice,
    ) -> Result<SpellAnnouncement, RuleError> {
        if !matches!(self.state.rules.frame, Frame::Priority) || self.state.rules.priority != player
        {
            return Err(RuleError::illegal(
                "spell proposal requires its ordinary priority owner",
            ));
        }
        self.validate_cast_permission(player)
            .map_err(RuleError::illegal)?;
        let object = self.state.rules.objects.get(&card).ok_or("invalid cast")?;
        if face_down {
            return self.face_down_announcement(player, object);
        }
        let root = self.definition(card)?;
        if face == CardFace::Back && !root.faces().any(|candidate| candidate == face) {
            return Err(RuleError::illegal("card cannot be cast as that face"));
        }
        let play_permission = match grant {
            GrantChoice::Printed if object.zone == Zone::Exile => self
                .play_permissions(player, object, face, false)?
                .into_iter()
                .find(|(_, limit)| limit.is_none())
                .map(|(id, _)| id),
            GrantChoice::Printed => None,
            choice => Some(
                self.play_permissions(player, object, face, false)?
                    .into_iter()
                    .find_map(|(id, limit)| match (choice, id, limit) {
                        (GrantChoice::Unlimited, _, None) => Some(id),
                        (
                            GrantChoice::Limited(wanted),
                            PlayPermissionId::Static(source),
                            Some(_),
                        ) if source == wanted => Some(id),
                        _ => None,
                    })
                    .ok_or_else(|| RuleError::illegal("missing or used play permission"))?,
            ),
        };
        let ordinary_graveyard =
            matches!(object.zone, Zone::Graveyard { .. }) && play_permission.is_some();
        let transformed_cast = face == CardFace::Back && root.transformed_cast_cost().is_some();
        let definition = root.face(face).ok_or("missing cast face")?;
        // CR 702.34a, 702.81a, 702.133a, 702.138a: a printed graveyard
        // route permits the owner to cast the card from their graveyard.
        // CR 715.3d, 611.2a-b: an exiled card may be cast with an
        // Adventure's (not as an Adventure) or a resolved effect's permission.
        let printed_graveyard_route =
            object.zone == (Zone::Graveyard { owner: player }) && !ordinary_graveyard;
        if (transformed_cast && !printed_graveyard_route)
            || !(object.zone == (Zone::Hand { owner: player })
                || (object.zone == (Zone::Command { owner: player })
                    && self.state.rules.commanders.history(card).is_some())
                || (object.zone == (Zone::Graveyard { owner: player })
                    && (ordinary_graveyard
                        || definition.can_cast_from_graveyard()
                        || transformed_cast))
                || (object.zone == Zone::Exile && play_permission.is_some()))
            || self.state.rules.cards[&card].owner != player
            || definition.spell.is_none()
        {
            return Err(RuleError::illegal("invalid or unsupported cast"));
        }
        let program = definition.spell.as_ref().ok_or("missing cast program")?;
        // CR 601.2/702.8a: only the permission authority supplies timing/zone
        // access. Global prohibitions still apply to every eventual authority.
        // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
        if program.timing == SpellTiming::MainPhase
            && !self.main_phase_action(player)
            && !self.has_flash_permission(object, face, false, player)?
        {
            return Err(RuleError::illegal(
                "main-phase spell casting requires active-player main-phase priority and empty stack",
            ));
        }
        if let Some(reason) =
            self.spell_proposal_obstacle(program, player, &definition.characteristics)?
        {
            match &definition.alternative_spell {
                Some(alternate)
                    if self
                        .alternative_cost_offer(definition, object.zone, player, ordinary_graveyard)
                        .is_some()
                        && self
                            .spell_proposal_obstacle(
                                alternate,
                                player,
                                &definition.characteristics,
                            )?
                            .is_none() => {}
                _ => return Err(RuleError::illegal(reason)),
            }
        }
        // CR 702.81a, 601.2b: a retrace cast needs a land card to discard.
        if definition.retrace
            && printed_graveyard_route
            && !self.state.rules.objects.values().any(|o| {
                o.zone == (Zone::Hand { owner: player })
                    && !self.state.rules.tokens.contains_key(&o.id.card)
                    && self
                        .characteristics(o.id)
                        .is_ok_and(|c| c.has_type(CardKind::Land))
            })
        {
            return Err(RuleError::illegal(
                "retrace requires a land card to discard",
            ));
        }
        if printed_graveyard_route {
            use mtg_contracts::GraveyardPayment;
            match &definition.graveyard_payment {
                Some(GraveyardPayment::DiscardCard)
                    if !self.state.rules.objects.values().any(|o| {
                        o.zone == (Zone::Hand { owner: player })
                            && !self.state.rules.tokens.contains_key(&o.id.card)
                    }) =>
                {
                    return Err(RuleError::illegal(
                        "graveyard cast requires a card to discard",
                    ));
                }
                Some(GraveyardPayment::Sacrifice { filter, count })
                    if self.sacrifice_candidates(player, filter).len() < *count as usize =>
                {
                    return Err(RuleError::illegal(
                        "graveyard cast requires permanents to sacrifice",
                    ));
                }
                _ => {}
            }
        }
        // CR 702.138a, 601.2b: an escape cast needs enough other cards to exile.
        if let Some(escape) = &definition.escape
            && printed_graveyard_route
            && self
                .state
                .rules
                .objects
                .values()
                .filter(|o| {
                    o.zone == (Zone::Graveyard { owner: player })
                        && o.id.card != card
                        && !self.state.rules.tokens.contains_key(&o.id.card)
                })
                .count()
                < escape.exile_other as usize
        {
            return Err(RuleError::illegal(
                "escape requires other graveyard cards to exile",
            ));
        }
        if let Some(modal) = &definition.modal_spell
            && !self.modal_has_selection(modal, player, &definition.characteristics, None)?
        {
            return Err(RuleError::illegal(
                "no legal mode selection for this proposal",
            ));
        }
        Ok(SpellAnnouncement {
            player,
            original_object: object.id,
            cast_from: object.zone,
            face,
            face_down: false,
            play_permission,
        })
    }

    /// CR 702.37a-d, 708.4: a card with morph may be cast face down from any
    /// zone it could normally be cast from (here its owner's hand, or the
    /// command zone for a commander). Timing, prohibitions and targets are
    /// those of the face-down 2/2 creature spell, not the printed card.
    fn face_down_announcement(
        &self,
        player: PlayerId,
        object: &Object,
    ) -> Result<SpellAnnouncement, RuleError> {
        let card = object.id.card;
        let printed = self.face_definition(card, CardFace::Front)?;
        if printed.face_down.is_none()
            || self.state.rules.tokens.contains_key(&card)
            || self.state.rules.cards[&card].owner != player
            || !(object.zone == (Zone::Hand { owner: player })
                || (object.zone == (Zone::Command { owner: player })
                    && self.state.rules.commanders.history(card).is_some()))
        {
            return Err(RuleError::illegal("invalid or unsupported face-down cast"));
        }
        // CR 708.5, 903.10a: commander combat damage is tracked publicly by
        // physical card, so a commander cast face down from a hand would be
        // identified by its tally. From the command zone it is already
        // public which card left.
        if object.zone == (Zone::Hand { owner: player })
            && self.state.rules.commanders.history(card).is_some()
        {
            return Err(RuleError::illegal(
                "unsupported face-down cast of a commander from a hand",
            ));
        }
        let face_down = face_down::face_down_definition();
        let program = face_down
            .spell
            .as_ref()
            .ok_or("missing face-down program")?;
        if program.timing == SpellTiming::MainPhase
            && !self.main_phase_action(player)
            && !self.has_flash_permission(object, CardFace::Front, true, player)?
        {
            return Err(RuleError::illegal(
                "main-phase spell casting requires active-player main-phase priority and empty stack",
            ));
        }
        if let Some(reason) =
            self.spell_proposal_obstacle(program, player, &face_down.characteristics)?
        {
            return Err(RuleError::illegal(reason));
        }
        Ok(SpellAnnouncement {
            player,
            original_object: object.id,
            cast_from: object.zone,
            face: CardFace::Front,
            face_down: true,
            play_permission: None,
        })
    }
    // Priority and resolution permissions differ on timing and origin. Once
    // those are established, target and mandatory sacrifice availability are
    // properties of the same proposed spell.
    pub(super) fn spell_proposal_obstacle(
        &self,
        program: &SpellProgram,
        player: PlayerId,
        source: &Characteristics,
    ) -> Result<Option<&'static str>, String> {
        if program
            .additional_sacrifice
            .as_ref()
            .is_some_and(|filter| self.sacrifice_candidates(player, filter).is_empty())
        {
            return Ok(Some("no payable sacrifice cost"));
        }
        // A spell names no battlefield source, so no target excludes one.
        if !self.has_target_domain(program, player, source, None)? {
            return Ok(Some("no legal target for this proposal"));
        }
        Ok(None)
    }

    /// Quote an ordinary front-face cast for its priority holder using the
    /// same cost construction that will lock at CR 601.2f, including the
    /// mana cost on the announced graveyard route (CR 702.34a, 702.81a,
    /// 702.133a, 702.138a). Optional and hybrid costs are left to their
    /// respective announcement choices.
    pub fn quote_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        x: Option<&Quantity>,
    ) -> Result<ManaCost, String> {
        self.quote_face_cast_cost(viewer, card, CardFace::Front, x)
    }

    /// CR 709.3a: quote a permitted half at its own locked spell cost.
    pub fn quote_face_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        face: CardFace,
        x: Option<&Quantity>,
    ) -> Result<ManaCost, String> {
        let object = self.resolve_handle(viewer, card)?;
        let proposal = self.priority_spell_announcement(viewer, object.card, face, false)?;
        let source = ObjectId {
            face: proposal.face,
            ..proposal.original_object
        };
        let definition = self.copiable_definition(source)?;
        self.validate_ordinary_cast_quote(definition, viewer)?;
        if !proposal.ordinary_graveyard()
            && matches!(proposal.cast_from, Zone::Graveyard { .. })
            && let Some(mtg_contracts::GraveyardPayment::Life { amount }) =
                &definition.graveyard_payment
            && !self.state.rules.players[viewer.0 as usize].can_pay_life(amount)
        {
            return Err("insufficient life for graveyard cast".into());
        }
        self.casting_cost(
            source,
            viewer,
            proposal.cast_from,
            x,
            false,
            proposal.ordinary_graveyard(),
        )
    }

    fn validate_ordinary_cast_quote(
        &self,
        definition: &Definition,
        viewer: PlayerId,
    ) -> Result<(), String> {
        if definition.alternative_spell.is_some()
            && let Some(base) = &definition.spell
            && let Some(reason) =
                self.spell_proposal_obstacle(base, viewer, &definition.characteristics)?
        {
            return Err(reason.into());
        }
        Ok(())
    }

    /// CR 601.2b/f, 702.33c: quote a cast with its declared optional
    /// additional costs, including repeated selections. Hybrid choices and
    /// printed alternative costs use their respective quote methods.
    pub fn quote_optional_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        face: CardFace,
        x: Option<&Quantity>,
        selected: &[String],
    ) -> Result<ManaCost, String> {
        let object = self.resolve_handle(viewer, card)?;
        let proposal = self.priority_spell_announcement(viewer, object.card, face, false)?;
        let source = ObjectId {
            face: proposal.face,
            ..proposal.original_object
        };
        let definition = self.copiable_definition(source)?;
        self.validate_ordinary_cast_quote(definition, viewer)?;
        let program = definition
            .spell
            .as_ref()
            .ok_or("missing spell cost program")?;
        if !definition.characteristics.hybrid_mana.is_empty()
            || x.is_some() != definition.x_mana_cost
            || x.is_some_and(Quantity::is_negative)
        {
            return Err("optional cost quote requires a complete nonhybrid announcement".into());
        }
        optional_costs::validate_cost_selections(&program.optional_additional_costs, selected)?;
        let lock = self.cost_lock_inputs(source, viewer, proposal.cast_from)?;
        self.construct_spell_cost(
            source,
            proposal.cast_from,
            x,
            costs::SpellCostChoices {
                optional: selected,
                ordinary_graveyard: proposal.ordinary_graveyard(),
                ..Default::default()
            },
            None,
            &lock,
        )
    }

    /// CR 107.4e-f, 601.2f: the same quote with one announced alternative
    /// per hybrid symbol, which the lock adds before increases and
    /// reductions apply.
    pub fn quote_hybrid_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        x: Option<&Quantity>,
        hybrid: &[HybridPayment],
    ) -> Result<ManaCost, String> {
        self.quote_hybrid_face_cast_cost(viewer, card, CardFace::Front, x, hybrid)
    }

    /// CR 709.3a: quote the complete announcement for a specified half.
    pub fn quote_hybrid_face_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        face: CardFace,
        x: Option<&Quantity>,
        hybrid: &[HybridPayment],
    ) -> Result<ManaCost, String> {
        let object = self.resolve_handle(viewer, card)?;
        let proposal = self.priority_spell_announcement(viewer, object.card, face, false)?;
        let source = ObjectId {
            face: proposal.face,
            ..proposal.original_object
        };
        // CR 601.2b: the quote prices one complete announcement, one
        // alternative per printed symbol.
        let symbols = &self
            .copiable_definition(source)?
            .characteristics
            .hybrid_mana;
        if symbols.is_empty() != hybrid.is_empty() {
            return Err("hybrid quote requires one choice per printed symbol".into());
        }
        let lock = self.cost_lock_inputs(source, viewer, proposal.cast_from)?;
        self.construct_spell_cost(
            source,
            proposal.cast_from,
            x,
            costs::SpellCostChoices {
                ordinary_graveyard: proposal.ordinary_graveyard(),
                ..Default::default()
            },
            (!hybrid.is_empty()).then_some(hybrid),
            &lock,
        )
    }

    /// CR 118.9, 601.2f: quote the printed alternative cost of the
    /// front-face proposal, with the commander tax, increases and
    /// reductions that would lock with it. Graveyard routes (flashback,
    /// retrace, escape) are the proposal's own cost: see `quote_cast_cost`.
    pub fn quote_alternative_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
    ) -> Result<Option<(String, ManaCost)>, String> {
        self.quote_face_alternative_cast_cost(viewer, card, CardFace::Front)
    }

    /// CR 709.3a: quote the alternative cost of the permitted face.
    pub fn quote_face_alternative_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        face: CardFace,
    ) -> Result<Option<(String, ManaCost)>, String> {
        let object = self.resolve_handle(viewer, card)?;
        let proposal = self.priority_spell_announcement(viewer, object.card, face, false)?;
        let source = ObjectId {
            face: proposal.face,
            ..proposal.original_object
        };
        let definition = self.copiable_definition(source)?;
        let Some(alternative) = self.alternative_cost_offer(
            definition,
            proposal.cast_from,
            viewer,
            proposal.ordinary_graveyard(),
        ) else {
            return Ok(None);
        };
        let lock = self.cost_lock_inputs(source, viewer, proposal.cast_from)?;
        let cost = self.construct_spell_cost(
            source,
            proposal.cast_from,
            None,
            costs::SpellCostChoices {
                optional: std::slice::from_ref(&alternative.identity),
                ordinary_graveyard: proposal.ordinary_graveyard(),
                ..Default::default()
            },
            None,
            &lock,
        )?;
        Ok(Some((alternative.identity.clone(), cost)))
    }

    /// CR 702.37c, 708.4, 601.2f: quote a face-down cast of `card`: {3} as
    /// the alternative cost of the face-down creature spell, with the
    /// commander tax, increases and reductions that would lock with it.
    pub fn quote_face_down_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
    ) -> Result<ManaCost, String> {
        let object = self.resolve_handle(viewer, card)?;
        let proposal =
            self.priority_spell_announcement(viewer, object.card, CardFace::Front, true)?;
        // Price the face-down characteristics the spell will have, on a fork.
        let mut fork = self.fork();
        fork.rules_mut()
            .objects
            .get_mut(&object.card)
            .ok_or("missing face-down quote card")?
            .face_down = true;
        fork.casting_cost(
            proposal.original_object,
            viewer,
            proposal.cast_from,
            None,
            false,
            false,
        )
    }

    pub(super) fn can_propose_priority_spell(
        &self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
        face_down: bool,
    ) -> Result<bool, RuleError> {
        match self.priority_spell_announcement(player, card, face, face_down) {
            Ok(_) => Ok(true),
            Err(RuleError::Illegal(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn announce_face_down_spell(
        &mut self,
        player: PlayerId,
        card: CardId,
    ) -> Result<(), String> {
        let announcement = self.priority_spell_announcement(player, card, CardFace::Front, true)?;
        self.begin_spell_announcement(announcement, None)
    }

    pub(crate) fn announce_priority_spell(
        &mut self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
    ) -> Result<(), String> {
        let announcement = self.priority_spell_announcement(player, card, face, false)?;
        self.begin_spell_announcement(announcement, None)
    }

    /// CR 608.2g, 601.2a: whether the instruction resolving as `owner` may
    /// have `player` cast this exact card now, one of the cards it named
    /// (`scope`). The instruction is the permission, so timing does not
    /// apply (CR 608.2g); prohibitions, a castable spell face, legal targets
    /// and a legal mode selection still do (CR 601.2c, 700.2). A filtered
    /// instruction tests the face being cast (CR 601.3e).
    pub(super) fn resolution_spell_announcement(
        &self,
        player: PlayerId,
        (object, face): (ObjectId, CardFace),
        owner: StackId,
        scope: &[ObjectId],
        spell: Option<&Pred>,
    ) -> Result<Option<SpellAnnouncement>, String> {
        let Ok(current) = self.current(object) else {
            return Ok(None);
        };
        let permission = PlayPermission {
            id: PlayPermissionId::Resolution(owner),
            origin: PlayOrigin::Instruction,
            action: PlayAction::Cast,
            scope: spell.map_or(PlayScope::Exact(scope), |spell| {
                PlayScope::ExactSpell(scope, spell)
            }),
            use_limit: None,
        };
        let root = self.definition(object.card)?;
        // CR 709.3, 712.11b, 715.3: the caster chooses a split half, a modal
        // face or the Adventure. A transforming card is cast front face up
        // unless a rule casts it transformed (CR 712.11, 712.11a).
        let castable = face.is_front()
            || (matches!(
                root.layout,
                FaceLayout::ModalDoubleFaced | FaceLayout::Adventurer | FaceLayout::Split
            ) && root.back_face.is_some());
        if !castable
            || self.validate_cast_permission(player).is_err()
            || current.face_down
            || !self.play_permission_matches(&permission, player, current, face, false)
        {
            return Ok(None);
        }
        let definition = root.face(face).ok_or("missing cast face")?;
        let Some(program) = definition.spell.as_ref() else {
            return Ok(None);
        };
        if self
            .spell_proposal_obstacle(program, player, &definition.characteristics)?
            .is_some()
        {
            return Ok(None);
        }
        if let Some(modal) = &definition.modal_spell
            && !self.modal_has_selection(modal, player, &definition.characteristics, None)?
        {
            return Ok(None);
        }
        Ok(Some(SpellAnnouncement {
            player,
            original_object: current.id,
            cast_from: current.zone,
            face,
            face_down: false,
            play_permission: Some(permission.id),
        }))
    }

    /// CR 608.2g: begin casting `object` during the resolution of `owner`.
    pub(super) fn announce_resolution_spell(
        &mut self,
        player: PlayerId,
        (object, face): (ObjectId, CardFace),
        spell: Option<&Pred>,
        resolution: ResolutionCast,
    ) -> Result<(), String> {
        let announcement = self
            .resolution_spell_announcement(
                player,
                (object, face),
                resolution.owner,
                std::slice::from_ref(&object),
                spell,
            )?
            .ok_or("resolution cast is not offered")?;
        self.begin_spell_announcement(announcement, Some(resolution))
    }

    // CR 601.2a-i: one proposal constructor owns the move, fresh stack identity
    // and unfinished payment marker. No cast occurrence is emitted here.
    fn begin_spell_announcement(
        &mut self,
        announcement: SpellAnnouncement,
        resolution: Option<ResolutionCast>,
    ) -> Result<(), String> {
        let without_mana_cost = resolution.as_ref().is_some_and(|r| r.without_mana_cost);
        let ordinary_graveyard = announcement.ordinary_graveyard();
        let SpellAnnouncement {
            player,
            original_object,
            cast_from,
            face,
            face_down,
            play_permission,
        } = announcement;
        let card = original_object.card;
        self.check_stack_capacity(1)?;
        // CR 702.37c, 708.4: a face-down spell's cost is priced from its
        // face-down characteristics once it is on the stack.
        let printed_cost = if face_down {
            None
        } else {
            Some(self.casting_cost(
                ObjectId {
                    face,
                    ..original_object
                },
                player,
                cast_from,
                None,
                without_mana_cost,
                ordinary_graveyard,
            )?)
        };
        let id = StackId(self.state.rules.next_stack_id);
        self.rules_mut().next_stack_id = self
            .state
            .rules
            .next_stack_id
            .checked_add(1)
            .ok_or("stack ID resource limit")?;
        self.record_event(Event::SpellProposed { card, stack_id: id })?;
        let known_before = self.known_hand_count(original_object.card);
        let source = self
            .move_object_for(
                original_object,
                Zone::Stack,
                BatchCause::Casting {
                    stack_id: id,
                    player,
                    source: original_object,
                    face,
                    face_down,
                },
            )?
            .successor;
        let total_cost = match printed_cost {
            Some(cost) => cost,
            None => self.casting_cost(
                source,
                player,
                cast_from,
                None,
                without_mana_cost,
                ordinary_graveyard,
            )?,
        };
        // CR 400.2, 708.4: a face-down departure could have been any hand
        // card, so it consumed one copy of every known identity; a reversal
        // restores none of them rather than naming this card.
        let revealed_hand_consumed =
            !face_down && self.known_hand_count(original_object.card) < known_before;
        let effect_source_handles = self.capture_trigger_source_handles(source)?;
        let source_facts = self.object_before(source)?;
        let mut entry = StackInstance {
            target_triggers: vec![],
            mode_mask: None,
            hybrid_colors: vec![],
            cost_lock: None,
            selected_additional_costs: None,
            x: None,
            death_controller: None,
            sacrificed: None,
            sacrificed_set: vec![],
            chosen_payment: vec![],
            effect_source_handles,
            source_facts: Some(source_facts),
            entity_targets: vec![],
            announced_entity_targets: vec![],
            stack_targets: vec![],
            announced_stack_targets: vec![],
            kind: StackKind::Spell,
            source_face: CardFace::Front,
            source_transforms: 0,
            player_targets: vec![],
            id,
            source: Some(source),
            controller: player,
            targets: vec![],
            announced_targets: vec![vec![]; 4],
            paid: None,
            mana_uncounterable: false,
            without_mana_cost,
            cast_children: vec![],
            departure: StackDeparture::Unchanged,
            total_cost,
            cast_from,
            play_permission,
        };
        entry.departure = if resolution.as_ref().is_some_and(|r| r.graveyard_exile) {
            StackDeparture::ExileInsteadOfGraveyard
        } else {
            self.printed_departure(&entry)
        };
        self.rules_mut().stack.push(entry);
        // CR 608.2g: the new spell is topmost, above the resolving owner.
        if let Some(resolution) = &resolution {
            let rules = self.rules_mut();
            rules
                .stack
                .iter_mut()
                .chain(rules.detached.values_mut())
                .find(|entry| entry.id == resolution.owner)
                .ok_or("missing resolving cast owner")?
                .cast_children
                .push(id);
        }
        let cast = Casting {
            sacrifices: vec![],
            origin: AnnouncementOrigin::Spell,
            spending: None,
            delve: None,
            tap_payment: None,
            spending_restricted: vec![],
            stack_id: id,
            original_object,
            prior_passes: self.state.rules.passes.clone(),
            mana_activations: vec![],
            undo_mana: false,
            revealed_hand_consumed,
            resume: resolution.map(|r| r.resume),
        };
        self.rules_mut().frame = self.spell_announcement_frame(cast)?;
        self.rules_mut().passes.clear();
        Ok(())
    }

    // All supported spells share modes/X/target routing. This selects a stage,
    // never grants a casting permission or changes a target filter's meaning.
    pub(super) fn spell_announcement_frame(&mut self, cast: Casting) -> Result<Frame, String> {
        let stack = self.top()?;
        if stack.id != cast.stack_id || !stack.kind.is_spell() || !cast.origin.is_spell() {
            return Err("spell announcement binding invariant".into());
        }
        let definition = self.stack_definition(stack)?;
        if definition.modal_spell.is_some() && stack.mode_mask.is_none() {
            return Ok(Frame::ChooseModes { cast });
        }
        definition.spell.as_ref().ok_or("missing spell")?;
        if !self.optional_cost_declarations(stack)?.is_empty()
            && stack.selected_additional_costs.is_none()
        {
            return Ok(Frame::AdditionalCosts { cast });
        }
        if !definition.characteristics.hybrid_mana.is_empty() && stack.hybrid_colors.is_empty() {
            return Ok(Frame::HybridCost { cast });
        }
        if definition.x_mana_cost && stack.x.is_none() {
            if !stack.without_mana_cost {
                return Ok(Frame::AnnounceX { cast });
            }
            // CR 107.3b: paying neither the mana cost nor an alternative
            // cost that includes X, the only legal choice for X is 0.
            self.rules_mut()
                .stack
                .last_mut()
                .ok_or("missing announced spell")?
                .x = Some(Quantity::zero());
            return self.spell_announcement_frame(cast);
        }
        let program = self.program_for(stack)?;
        Ok(match program.targets.first().map(|target| target.domain) {
            None => self.announcement_mana_frame(cast)?,
            Some(
                TargetDomain::StackSpell
                | TargetDomain::ControlledCreatureSpell
                | TargetDomain::StackActivatedOrTriggeredAbility,
            ) => Frame::StackTargets { cast },

            Some(TargetDomain::PlayerGraveyardCards { .. }) => {
                return Err("dependent targets need their player".into());
            }
            Some(TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker) => {
                Frame::EntityTargets { cast }
            }
            Some(TargetDomain::OpponentPlayer | TargetDomain::AnyPlayer) => {
                Frame::PlayerTargets { cast }
            }
            Some(
                TargetDomain::ControlledBattlefieldCreature
                | TargetDomain::ControlledBattlefieldPermanent
                | TargetDomain::BattlefieldPermanent
                | TargetDomain::BattlefieldCreature
                | TargetDomain::CreatureOrPlaneswalker
                | TargetDomain::BlockingBattlefieldCreature
                | TargetDomain::OwnGraveyardCreatureCard
                | TargetDomain::GraveyardCard { .. }
                | TargetDomain::OwnGraveyardCard,
            ) => Frame::Targets { cast },
        })
    }
    fn play_origin(zone: PlayZone, player: PlayerId) -> Zone {
        match zone {
            PlayZone::Exile => Zone::Exile,
            PlayZone::OwnGraveyard => Zone::Graveyard { owner: player },
        }
    }

    /// CR 611.2c, 400.7: exact scopes name the original incarnation;
    /// filters read the characteristics of the proposed face (CR 712.11c).
    fn play_permission_matches(
        &self,
        permission: &PlayPermission,
        player: PlayerId,
        object: &Object,
        face: CardFace,
        land: bool,
    ) -> bool {
        let Some(owner) = self.state.rules.cards.get(&object.id.card).map(|c| c.owner) else {
            return false;
        };
        let origin = match permission.origin {
            PlayOrigin::Zone(zone) => {
                object.zone == Self::play_origin(zone, player) && owner == player
            }
            // CR 608.2g: the resolving instruction named these exact cards,
            // wherever it found them, in any player's zone.
            PlayOrigin::Instruction => matches!(
                object.zone,
                Zone::Hand { .. } | Zone::Graveyard { .. } | Zone::Library { .. } | Zone::Exile
            ),
        };
        if !origin
            || self.state.rules.tokens.contains_key(&object.id.card)
            || (land && permission.action != PlayAction::Play)
            || (permission.id == PlayPermissionId::Adventure && face != CardFace::Front)
            || permission
                .use_limit
                .is_some_and(|limit| limit.only_your_turn && self.state.rules.turn_owner != player)
        {
            return false;
        }
        let exact = |objects: &[ObjectId]| {
            objects
                .iter()
                .any(|id| id.card == object.id.card && id.incarnation == object.id.incarnation)
        };
        let admits = |filter| {
            self.face_definition(object.id.card, face).is_ok_and(|def| {
                crate::query::matches_pred(&self.proposed_face_facts(object, def), player, filter)
                    .is_yes()
            })
        };
        match permission.scope {
            PlayScope::Exact(objects) => exact(objects),
            PlayScope::Filter(filter) => admits(filter),
            PlayScope::ExactSpell(objects, filter) => exact(objects) && admits(filter),
        }
    }

    fn resolved_permission(effect: &ResolvedEffect) -> Option<PlayPermission<'_>> {
        let ResolvedEffectKind::PlayPermission {
            zone,
            objects,
            filter,
            action,
            ..
        } = &effect.kind
        else {
            return None;
        };
        Some(PlayPermission {
            id: PlayPermissionId::Resolved(effect.id),
            origin: PlayOrigin::Zone(*zone),
            action: *action,
            scope: filter
                .as_ref()
                .map_or(PlayScope::Exact(objects), PlayScope::Filter),
            use_limit: None,
        })
    }

    fn static_play_permission<'a>(
        source: &'a ObjectId,
        rule: &'a StaticRule,
    ) -> Option<PlayPermission<'a>> {
        let StaticRule::PlayPermission {
            zone,
            affects,
            action,
            use_limit,
        } = rule
        else {
            return None;
        };
        let scope = match affects {
            Scope::Source => PlayScope::Exact(std::slice::from_ref(source)),
            Scope::Matching { filter } => PlayScope::Filter(filter),
            Scope::Attachment { .. } => return None,
        };
        Some(PlayPermission {
            id: PlayPermissionId::Static(*source),
            origin: PlayOrigin::Zone(*zone),
            action: *action,
            scope,
            use_limit: *use_limit,
        })
    }

    fn adventure_permission(object: &Object) -> PlayPermission<'_> {
        PlayPermission {
            id: PlayPermissionId::Adventure,
            origin: PlayOrigin::Zone(PlayZone::Exile),
            action: PlayAction::Play,
            scope: PlayScope::Exact(std::slice::from_ref(&object.id)),
            use_limit: None,
        }
    }

    fn play_permissions(
        &self,
        player: PlayerId,
        object: &Object,
        face: CardFace,
        land: bool,
    ) -> Result<Vec<(PlayPermissionId, Option<TurnUseLimit>)>, String> {
        let mut matches = Vec::new();
        if (object.zone != (Zone::Graveyard { owner: player }) && object.zone != Zone::Exile)
            || self
                .state
                .rules
                .cards
                .get(&object.id.card)
                .is_none_or(|card| card.owner != player)
        {
            return Ok(matches);
        }
        let mut add = |permission: PlayPermission| {
            if self.play_permission_matches(&permission, player, object, face, land)
                && permission
                    .use_limit
                    .is_none_or(|limit| self.permission_uses(player, permission.id) < limit.maximum)
            {
                matches.push((permission.id, permission.use_limit));
            }
        };
        if object.adventure_player == Some(player) {
            add(Self::adventure_permission(object));
        }
        for effect in &self.state.rules.effects {
            if effect.origin.controller == player
                && let Some(permission) = Self::resolved_permission(effect)
            {
                add(permission);
            }
        }
        if matches!(object.zone, Zone::Graveyard { .. }) && !land {
            let local = self
                .static_abilities_in(object, FunctioningZone::Graveyard)
                .map(|effect| (object, effect));
            for (source, effect) in local.chain(self.battlefield_statics(None)?) {
                if source.controller == player
                    && let StaticEffect::Rule { rule, condition } = effect
                    && let Some(permission) = Self::static_play_permission(&source.id, rule)
                    && self.condition_holds(source, condition.as_ref())?
                {
                    add(permission);
                }
            }
        }
        Ok(matches)
    }

    pub(super) fn may_play_land_with_permission(
        &self,
        player: PlayerId,
        object: &Object,
        face: CardFace,
    ) -> Result<bool, String> {
        Ok(!self
            .play_permissions(player, object, face, true)?
            .is_empty())
    }

    fn permission_uses(&self, player: PlayerId, permission: PlayPermissionId) -> u32 {
        self.state.rules.cast_history[player.0 as usize]
            .play_permission_uses
            .iter()
            .find(|used| used.permission == permission)
            .map_or(0, |used| used.count)
    }

    fn static_permission_rule(&self, source: ObjectId) -> Option<&StaticRule> {
        self.face_definition(source.card, source.face)
            .ok()?
            .static_abilities
            .iter()
            .find_map(|ability| match &ability.effect {
                StaticEffect::Rule {
                    rule: rule @ StaticRule::PlayPermission { .. },
                    ..
                } => Some(rule),
                _ => None,
            })
    }

    pub(super) fn play_permission_limit(
        &self,
        permission: PlayPermissionId,
    ) -> Option<TurnUseLimit> {
        match permission {
            PlayPermissionId::Static(source) => {
                Self::static_play_permission(&source, self.static_permission_rule(source)?)?
                    .use_limit
            }
            _ => None,
        }
    }

    pub(super) fn consume_play_permission(&mut self, entry: &StackInstance) -> Result<(), String> {
        let Some(permission) = entry.play_permission else {
            return Ok(());
        };
        let Some(limit) = self.play_permission_limit(permission) else {
            return Ok(());
        };
        let used = self.permission_uses(entry.controller, permission);
        if used >= limit.maximum {
            return Err("cast permission use limit reached".into());
        }
        let uses =
            &mut self.rules_mut().cast_history[entry.controller.0 as usize].play_permission_uses;
        match uses.binary_search_by_key(&permission, |used| used.permission) {
            Ok(index) => uses[index].count = used + 1,
            Err(index) => uses.insert(
                index,
                PlayPermissionUse {
                    permission,
                    count: 1,
                },
            ),
        }
        Ok(())
    }

    pub(super) fn valid_play_scope(
        &self,
        what: &SetExpr,
        player: PlayerId,
        zone: PlayZone,
        objects: &[ObjectId],
        filter: Option<&Pred>,
        live: bool,
    ) -> bool {
        let exact = match what {
            SetExpr::LiveResult { .. } => zone == PlayZone::Exile && !objects.is_empty(),
            SetExpr::One { .. } => zone == PlayZone::OwnGraveyard && objects.len() == 1,
            SetExpr::Matching {
                filter: printed, ..
            } => {
                return zone == PlayZone::OwnGraveyard
                    && filter == Some(printed)
                    && objects.is_empty();
            }
            _ => false,
        };
        exact
            && filter.is_none()
            && objects.windows(2).all(|pair| pair[0] < pair[1])
            && objects.iter().all(|id| {
                (!live
                    || self
                        .current(*id)
                        .is_ok_and(|object| object.zone == Self::play_origin(zone, player)))
                    && !self.state.rules.tokens.contains_key(&id.card)
                    && self
                        .state
                        .rules
                        .cards
                        .get(&id.card)
                        .is_some_and(|card| card.owner == player)
            })
    }

    /// CR 400.7, 601.2a: validate the authority that named the card's
    /// pre-announcement object. Replay authenticates conditions at the cast.
    pub(super) fn valid_stack_play_permission(&self, entry: &StackInstance) -> bool {
        let (Some(source), Some(id)) = (entry.source, entry.play_permission) else {
            return false;
        };
        let (Ok(current), Some(incarnation)) =
            (self.current(source), source.incarnation.checked_sub(1))
        else {
            return false;
        };
        let prior = Object {
            id: ObjectId {
                incarnation,
                ..source
            },
            zone: entry.cast_from,
            ..current.clone()
        };
        if !entry.kind.is_spell() || self.is_spell_copy(entry) || prior.face_down {
            return false;
        }
        let permission = match id {
            PlayPermissionId::Resolved(id) => self
                .state
                .rules
                .effects
                .iter()
                .find(|effect| effect.id == id && effect.origin.controller == entry.controller)
                .and_then(Self::resolved_permission),
            PlayPermissionId::Static(ref source) => self
                .static_permission_rule(*source)
                .and_then(|rule| Self::static_play_permission(source, rule)),
            PlayPermissionId::Adventure => self
                .definition(source.card)
                .ok()
                .filter(|def| def.layout == FaceLayout::Adventurer)
                .map(|_| Self::adventure_permission(&prior)),
            // CR 608.2g: an earlier stack entry cast this while resolving.
            // While that entry remains it records the cast its offer named
            // exactly; once it has resolved, only the finished cast remains.
            PlayPermissionId::Resolution(owner) => {
                let rules = &self.state.rules;
                let recorded = match rules
                    .stack
                    .iter()
                    .chain(rules.detached.values())
                    .find(|o| o.id == owner)
                {
                    Some(o) => o.cast_children.contains(&entry.id),
                    None => owner.0 < entry.id.0 && self.stack_entry_complete(entry),
                };
                recorded.then(|| PlayPermission {
                    id,
                    origin: PlayOrigin::Instruction,
                    action: PlayAction::Cast,
                    scope: PlayScope::Exact(std::slice::from_ref(&prior.id)),
                    use_limit: None,
                })
            }
        };
        permission.is_some_and(|permission| {
            self.play_permission_matches(&permission, entry.controller, &prior, source.face, false)
                && permission.use_limit.is_none_or(|limit| {
                    let uses = self.permission_uses(entry.controller, id);
                    if self.stack_entry_complete(entry) {
                        uses > 0 && uses <= limit.maximum
                    } else {
                        uses < limit.maximum
                    }
                })
        })
    }

    pub(super) fn graveyard_cast_choices(
        &self,
        player: PlayerId,
        object: &Object,
        face: CardFace,
    ) -> Result<Vec<Option<ObjectId>>, String> {
        let mut choices = Vec::new();
        if self
            .priority_spell_with_grant(player, object.id.card, face, false, GrantChoice::Printed)
            .is_ok()
            && self
                .priority_spell_with_grant(
                    player,
                    object.id.card,
                    face,
                    false,
                    GrantChoice::Unlimited,
                )
                .is_ok()
        {
            choices.push(None);
        }
        for (id, limit) in self.play_permissions(player, object, face, false)? {
            let (PlayPermissionId::Static(source), Some(_)) = (id, limit) else {
                continue;
            };
            if self
                .priority_spell_with_grant(
                    player,
                    object.id.card,
                    face,
                    false,
                    GrantChoice::Limited(source),
                )
                .is_ok()
            {
                choices.push(Some(source));
            }
        }
        Ok(choices)
    }

    pub(super) fn announce_granted_spell(
        &mut self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
        source: Option<ObjectId>,
    ) -> Result<(), String> {
        let choice = source.map_or(GrantChoice::Unlimited, GrantChoice::Limited);
        let proposal = self.priority_spell_with_grant(player, card, face, false, choice)?;
        self.begin_spell_announcement(proposal, None)
    }

    /// Quote exactly the graveyard authority named by a priority action.
    pub fn quote_granted_cast_cost(
        &self,
        player: PlayerId,
        card: &ObjectHandle,
        face: CardFace,
        source: Option<&ObjectHandle>,
    ) -> Result<ManaCost, String> {
        let card = self.resolve_handle(player, card)?.card;
        let source = source
            .map(|id| self.resolve_handle(player, id))
            .transpose()?;
        let choice = source.map_or(GrantChoice::Unlimited, GrantChoice::Limited);
        let proposal = self.priority_spell_with_grant(player, card, face, false, choice)?;
        let spell = ObjectId {
            face,
            ..proposal.original_object
        };
        self.validate_ordinary_cast_quote(self.copiable_definition(spell)?, player)?;
        self.casting_cost(spell, player, proposal.cast_from, None, false, true)
    }

    /// CR 715.3b: the spell is on the stack as an Adventure.
    /// A copy is never a card and is not exiled (CR 707.10, 715.3c-d).
    pub(super) fn cast_as_adventure(&self, entry: &StackInstance) -> Result<bool, String> {
        Ok(entry.kind.is_spell()
            && !self.is_spell_copy(entry)
            && entry.source_id()?.face == CardFace::Back
            && self.definition(entry.source_id()?.card)?.layout == FaceLayout::Adventurer)
    }
    /// CR 614.1a: the departure fixed as the spell was cast.
    pub(super) fn stack_departure(&self, entry: &StackInstance, destination: Zone) -> Zone {
        match entry.departure {
            StackDeparture::Unchanged => destination,
            StackDeparture::ExileInsteadOfGraveyard
                if !matches!(destination, Zone::Graveyard { .. }) =>
            {
                destination
            }
            StackDeparture::ExileInsteadOfGraveyard | StackDeparture::ExileOnLeaveStack => {
                Zone::Exile
            }
        }
    }
    /// CR 702.34a, 702.133a: a card cast from its owner's graveyard through
    /// flashback or jump-start is exiled when it would leave the stack.
    /// Retrace has no departure replacement.
    pub(super) fn printed_departure(&self, entry: &StackInstance) -> StackDeparture {
        if entry.kind.is_spell()
            && !self.is_spell_copy(entry)
            && entry.uses_printed_graveyard_route()
            && self.stack_definition(entry).is_ok_and(|d| {
                d.flashback.is_some()
                    || d.graveyard_payment == Some(mtg_contracts::GraveyardPayment::DiscardCard)
            })
        {
            StackDeparture::ExileOnLeaveStack
        } else {
            StackDeparture::Unchanged
        }
    }
    /// CR 800.4a, 702.61a: casting prohibitions apply to every permission.
    pub(crate) fn validate_cast_permission(&self, player: PlayerId) -> Result<(), String> {
        if !self.is_live(player) {
            return Err("departed player cannot cast spells".into());
        }
        if self.stack_restricts_actions() {
            return Err("a spell on the stack prohibits casting".into());
        }
        Ok(())
    }
    pub(crate) fn validate_mana_activation(
        &self,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<(), String> {
        if self.is_permanent_mana(object)? {
            return self.validate_permanent_mana_activation(player, object);
        }
        if self.reserved_mana_source(object)? {
            return Err("mana source is already announcing".into());
        }
        self.intrinsic_choice_colors(player, object)?;
        Ok(())
    }

    // CR 601.2g / 605.3a-b: intrinsic mana abilities resolve immediately,
    // including in the casting mana window. No player receives priority here.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    pub(super) fn activate_selected_intrinsic_mana(
        &mut self,
        input: &AcceptedInput,
        object: ObjectId,
        color: Color,
    ) -> Result<ManaActivationUndo, String> {
        self.validate_intrinsic_choice(input.player, object, color)?;
        self.commit_unrestricted_tap_mana(input, object, color)
    }

    /// Called only after binding a concrete intrinsic ability.
    fn commit_unrestricted_tap_mana(
        &mut self,
        input: &AcceptedInput,
        object: ObjectId,
        color: Color,
    ) -> Result<ManaActivationUndo, String> {
        let receipt = ManaActivationUndo {
            permanent: None,
            object,
            player: input.player,
            color,
            amount: Quantity::from(1),
            mana_was_absent: !self.state.rules.players[input.player.0 as usize]
                .mana
                .contains_key(&color),
        };
        self.commit_batch(
            BatchCause::ManaActivation {
                decision_id: input.decision_id,
                player: input.player,
                source: object,
            },
            EventGroup::Ordered {
                children: vec![
                    EventGroup::Occurrence {
                        proposed: ProposedEvent::Tap { object },
                    },
                    EventGroup::Occurrence {
                        proposed: ProposedEvent::AddMana {
                            restriction: None,
                            player: input.player,
                            color,
                            amount: receipt.amount.clone(),
                            source: object,
                        },
                    },
                ],
            },
        )?;
        Ok(receipt)
    }

    // CR 733.1-2: undo only this attempted cast. Legal mana abilities may be
    // kept; this bounded profile offers keep-all or undo-all. External player
    // departures and mana floated before the attempt cannot be reversed.
    pub(super) fn reverse_cast(
        &mut self,
        cast: Casting,
        reason: &str,
        undo_mana: bool,
    ) -> Result<(), String> {
        let stack = self.top()?.clone();
        if stack.id != cast.stack_id || !self.is_live(stack.controller) {
            return Err("casting reversal source/player invariant".into());
        }
        // CR 733.1: a kept activation (life paid, riders) keeps the whole set.
        let undo_mana = undo_mana && mana_permanents::reversible_receipts(&cast.mana_activations);
        if undo_mana && !cast.mana_activations.is_empty() {
            let mut children = vec![];
            for receipt in cast.mana_activations.iter().rev() {
                if let Some(permanent) = &receipt.permanent {
                    children.push(EventGroup::Occurrence {
                        proposed: ProposedEvent::ReversePermanentMana {
                            receipt: permanent.clone(),
                        },
                    });
                    continue;
                }
                let source = match self.current(receipt.object) {
                    Ok(o) if o.present_on_battlefield() && o.tapped => Some(o.id),
                    Ok(_) => return Err("casting reversal source changed unexpectedly".into()),
                    Err(_) if !self.is_live(self.state.rules.cards[&receipt.object.card].owner) => {
                        None
                    }
                    Err(_) => return Err("casting reversal lost surviving mana source".into()),
                };
                children.push(EventGroup::Occurrence {
                    proposed: ProposedEvent::ReverseMana {
                        player: receipt.player,
                        color: receipt.color,
                        amount: receipt.amount.clone(),
                        source,
                        remove_zero: receipt.mana_was_absent,
                    },
                });
            }
            self.commit_batch(
                BatchCause::CastReversal {
                    stack_id: cast.stack_id,
                    player: stack.controller,
                },
                EventGroup::Ordered { children },
            )?;
        }
        self.rules_mut().stack.pop();
        if cast.origin.is_spell() {
            let owner = self.state.rules.cards[&cast.original_object.card].owner;
            let o = self
                .rules_mut()
                .objects
                .get_mut(&cast.original_object.card)
                .ok_or("missing reversal object")?;
            o.id = cast.original_object;
            o.zone = stack.cast_from;
            // CR 733.1: the card returns as it was, face up and unrevealed.
            o.face_down = false;
            o.controller = owner;
            o.default_controller = owner;
            o.tapped = false;
            // The card returns publicly to the hand it was announced from.
            if cast.revealed_hand_consumed {
                if !matches!(stack.cast_from, Zone::Hand { owner: p } if p == owner) {
                    return Err("known hand reversal outside its owner's hand".into());
                }
                self.restore_known_hand_copy(cast.original_object.card);
            }
        }
        self.rules_mut().pending = None;
        // CR 608.2g, 733.1: an illegal cast during resolution rewinds; the
        // resolution continues as if it had not been cast.
        if let Some(resume) = cast.resume {
            let rules = self.rules_mut();
            let owner = rules
                .stack
                .iter_mut()
                .chain(rules.detached.values_mut())
                .find(|entry| entry.cast_children.last() == Some(&cast.stack_id))
                .ok_or("missing resolving cast owner")?;
            owner.cast_children.pop();
            self.record_event(Event::CastReversed {
                stack_id: cast.stack_id,
                reason: reason.into(),
            })?;
            return self.resume_resolution_cast(resume, None);
        }
        self.rules_mut().priority = stack.controller;
        // CR 117.4: keeping a legal mana activation interrupts the old pass
        // round. Undoing all activations restores the pre-attempt live passes.
        let live = self.live_players();
        self.rules_mut().passes = if undo_mana || cast.mana_activations.is_empty() {
            cast.prior_passes
                .into_iter()
                .filter(|p| live.contains(p))
                .collect()
        } else {
            vec![]
        };
        self.rules_mut().frame = Frame::Priority;
        self.record_event(Event::CastReversed {
            stack_id: cast.stack_id,
            reason: reason.into(),
        })?;
        Ok(())
    }
}
