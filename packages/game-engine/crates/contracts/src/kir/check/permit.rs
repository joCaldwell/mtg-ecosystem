//! Leave to play cards (CR 601.3, 608.2g, 611.2a-b) and additional land
//! plays (CR 305.2). One check for a static's permit, a lasting one and one
//! used while an instruction resolves; each place only says what a rule
//! forbids there.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Play;

/// Where a permit stands.
#[derive(Clone, Copy)]
pub(in crate::kir) enum Stands<'a> {
    /// CR 611.3a: in a static ability that functions in this zone.
    Static {
        zone: FunctioningZone,
        of: &'a crate::Definition,
    },
    /// CR 611.2a: in a resolved effect that lasts until this.
    Lasting(&'a Until),
    /// CR 608.2g: only while the instruction resolves.
    Resolving,
}

/// What a permit says that means nothing in its place.
pub(in crate::kir) fn permit(permit: &Permit, stands: Stands<'_>) -> Result<(), KirError> {
    let Permit {
        cards,
        who: _,
        action: _,
        spell: _,
        price,
        spend: _,
        uses,
        then,
    } = permit;
    if price.as_ref().is_some_and(|price| !price.valid()) {
        return unaudited("play permission price");
    }
    // CR 702.34a: flashback is only on instant and sorcery cards.
    if price.as_ref().is_some_and(PlayPrice::exiles)
        && !(requires_instant_or_sorcery(&permit.spell)
            || cards.filter().is_some_and(requires_instant_or_sorcery))
    {
        return unaudited("flashback requires instant or sorcery cards");
    }
    let used = uses.as_ref().is_none_or(|uses| match stands {
        // CR 608.2g: an instruction is over before the turn is.
        Stands::Resolving => !uses.each_turn() && *uses == Uses::once(),
        Stands::Static { .. } => uses.turn_limit().is_some(),
        Stands::Lasting(_) => false,
    });
    if !used {
        return unaudited("play permission uses");
    }
    if then.iter().filter(|then| then.program().is_some()).count() > 1
        || !then.iter().all(|then| then_admitted(then, stands))
    {
        return unaudited("what a play permission does to its card");
    }
    if let Stands::Lasting(Until::ControllerNextStep { step }) = stands
        // CR 500.4: only the steps a card names. A main phase or combat step
        // raises its own questions (CR 500.5a, extra combat phases).
        && !matches!(step, BeginningStep::Upkeep | BeginningStep::End)
    {
        return unaudited("play permission until a step no card names");
    }
    if let Stands::Static { zone, of } = stands {
        return static_permit(permit, zone, of);
    }
    Ok(())
}

/// CR 113.6m, 116.2a, 611.3a: a static's own card where it is, or the cards
/// a permanent's rule reaches.
fn static_permit(
    permit: &Permit,
    zone: FunctioningZone,
    of: &crate::Definition,
) -> Result<(), KirError> {
    if permit.who != PermitHolder::Is(PlayerExpr::static_controller()) {
        return unaudited("play permission holder");
    }
    let reaches = match &permit.cards {
        // CR 118.9, 702.34a: a card's own permission functions where the
        // card is.
        cards if *cards == SetExpr::source() => {
            permit.uses.is_none()
                && permit.action == PlayAction::Cast
                && matches!(zone, FunctioningZone::Graveyard | FunctioningZone::Exile)
        }
        SetExpr::Matching {
            zone: ZoneExpr::Graveyard { of: owner } | ZoneExpr::Library { of: owner },
            filter,
        } => {
            zone == FunctioningZone::Battlefield
                && !matches!(
                    of.characteristics.kind,
                    CardKind::Instant | CardKind::Sorcery
                )
                && *owner == PlayerExpr::static_controller()
                && filter.is_empty()
        }
        _ => false,
    };
    match reaches && spell_told(&permit.spell, of) {
        true => Ok(()),
        false => unaudited("play permission scope"),
    }
}

fn then_admitted(then: &Then, stands: Stands<'_>) -> bool {
    cast_spell_filter_admitted(&then.spell)
        && match &then.does {
            Follows::ExiledInstead => true,
            Follows::Enters { counters } => {
                matches!(stands, Stands::Static { .. })
                    && !counters.is_empty()
                    && counters.iter().all(|given| {
                        given.counter.admitted()
                            && given.only.is_none()
                            && given.amount.as_fixed().is_some_and(Quantity::is_positive)
                    })
            }
            Follows::Gains { program } => {
                matches!(stands, Stands::Static { .. }) && then.spell.is_empty() && gain(program)
            }
        }
}

/// CR 113.10a: a quoted trigger is checked as a resolving grant's is.
fn gain(program: &crate::SpellProgram) -> bool {
    let [
        crate::Instruction::Kernel {
            node:
                node @ Node::Do(Verb::Continuous(Lasting {
                    hold:
                        Fixed {
                            what:
                                SetExpr::Past {
                                    of: Past::Step { id: 0 },
                                    reached: None,
                                    ..
                                },
                            until: Until::EndOfTurn | Until::Indefinite,
                        },
                    changes,
                })),
            source_block,
        },
    ] = program.instructions.as_slice()
    else {
        return false;
    };
    *program == crate::SpellProgram::body(node.clone(), *source_block)
        && matches!(changes.as_slice(), [change] if match change {
            Change::AddKeywords { keywords } => *keywords == [KeywordAbility::Haste.into()],
            Change::GrantAbility {
                ability: GrantedAbility::Triggered(ability),
            } => granted_triggered_supported(ability),
            _ => false,
        })
}

// CR 702.34a: one conjunct must require instant or sorcery in every branch.
fn requires_instant_or_sorcery(filter: &Pred) -> bool {
    let spell = |kinds: &[CardKind]| {
        !kinds.is_empty()
            && kinds
                .iter()
                .all(|kind| matches!(kind, CardKind::Instant | CardKind::Sorcery))
    };
    filter.0.iter().any(|atom| match atom {
        Atom::Type { kind } => spell(std::slice::from_ref(kind)),
        Atom::AnyType { kinds } => spell(kinds),
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(requires_instant_or_sorcery)
        }
        _ => false,
    })
}

/// CR 107.3a, 601.3e, 608.2h: the quality of the spell cast reads its
/// characteristics; a bound may be the X announced for the resolving object
/// or a characteristic of its source.
fn audited_quality(spell: &Pred) -> Result<(), KirError> {
    let fixed = spell.measured(&mut |bound| match bound {
        Amount::StatOf {
            object: Ref::Source,
            ..
        } => Ok(Some(Resolved::Present(Quantity::zero()))),
        bound if bound.is_announced_x() => Ok(Some(Resolved::Present(Quantity::zero()))),
        _ => unaudited("resolution cast quality"),
    })?;
    match fixed {
        Resolved::Present(fixed) => described(&Plain::CARD, &fixed),
        Resolved::Absent(_) => unaudited("resolution cast quality"),
    }
}

impl Walk<'_, '_> {
    /// CR 601.3: the player a resolving permit names is its controller, or
    /// each card's owner.
    fn permit_holder(&self, who: &PermitHolder) -> Result<(), KirError> {
        match who {
            PermitHolder::Is(player) if *player == PlayerExpr::you(self.env.context) => Ok(()),
            PermitHolder::Is(_) => unaudited("play permission holder"),
            PermitHolder::Owner => Ok(()),
        }
    }

    /// CR 611.2a-b, 400.7: the cards an earlier step exiled, whoever owns
    /// them, or cards of the holder's own graveyard.
    fn lasting_cards(&self, given: &Permit, until: &Until) -> Result<(), KirError> {
        if let Until::AsLongAs { cond } = until {
            self.audit_play_permission_bound(cond)?;
        }
        if !cast_spell_filter_admitted(&given.spell) {
            return unaudited("play permission spell");
        }
        let exiled = given.cards.exiled_by_step()
            || matches!(given.cards, SetExpr::Pool { pool: Ref::BoundVar { id } }
                if self.card_pool(id).is_some_and(|pool| pool.exiled));
        let graveyard = match &given.cards {
            SetExpr::One {
                object: Ref::Target { slot, .. },
            } => self.target(*slot)?.is_own_graveyard(),
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } if of.is_you() => {
                self.reads(&ZoneExpr::Graveyards, filter)?;
                // CR 611.2c: flashback names its cards once; anything else
                // asks the spell as each is played.
                filter.is_empty() || !given.stays_live()
            }
            _ => false,
        };
        match until {
            _ if given.who == PermitHolder::Owner && !exiled => {
                unaudited("an owner's play permission")
            }
            Until::EndOfTurn if exiled || graveyard => Ok(()),
            Until::EndOfControllerNextTurn
            | Until::Indefinite
            | Until::ControllerNextStep { .. }
            | Until::AsLongAs { .. }
                if exiled =>
            {
                Ok(())
            }
            _ => unaudited("play permission subject or duration"),
        }
    }

    /// CR 608.2g, 400.7: the live exiled results of an earlier step, an
    /// announced target, the holder's own hand or graveyard, a linked pool,
    /// the source's linked exile or every card an enclosing inspection shows;
    /// each is read as it is offered.
    fn resolving_cards(&self, given: &Permit) -> Result<(), KirError> {
        let admitted = match &given.cards {
            SetExpr::Past {
                of: Past::Step { id },
                reached: None,
                ..
            } => {
                // CR 707.12: the copies an earlier step made.
                self.producer(*id).and_then(StepProducer::verb) == Some(EvaluatedVerb::CopyCard)
            }
            SetExpr::Past {
                of: Past::Step { .. },
                reached,
                ..
            } => *reached == Some(ZoneExpr::Exile),
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of },
                filter,
            } => of.is_you() && filter.is_empty(),
            SetExpr::Pool { .. } | SetExpr::One { .. } | SetExpr::Targets { .. } => true,
            // CR 607.2a, 406.3a-b: a linked ability plays the cards its pair
            // exiled, face up or face down.
            SetExpr::Past {
                of: Past::Linked { .. },
                ..
            } => matches!(self.env.context, Context::Triggered | Context::Activated),
            SetExpr::Past {
                of: Past::Shown { .. },
                filter,
                ..
            } => filter.is_empty(),
            SetExpr::Matching { .. }
            | SetExpr::Past { .. }
            | SetExpr::Without { .. }
            | SetExpr::DamageSources { .. }
            | SetExpr::TappedFor { .. }
            | SetExpr::Union { .. } => false,
        };
        if !admitted || given.who == PermitHolder::Owner {
            return unaudited("resolution cast subject");
        }
        // CR 701.57a, 702.85a: the pool already asks the quality the exiled
        // card was found by.
        if matches!(&given.cards, SetExpr::Past { of: Past::Step { .. }, filter, .. } if *filter == given.spell)
        {
            return Ok(());
        }
        audited_quality(&given.spell)
    }
}

impl VerbDesc for Play {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::Permit { permit, .. } | Verb::Play { permit } => {
                walk.set(&permit.cards)?;
                if let PermitHolder::Is(player) = &permit.who {
                    walk.player(player)?;
                }
                walk.pred(&permit.spell)
            }
            Verb::AdditionalLandPlays { player, amount } => {
                walk.player(player)?;
                walk.amount(amount)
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
        match verb {
            Verb::Permit {
                permit: given,
                until,
            } => {
                permit(given, Stands::Lasting(until))?;
                walk.permit_holder(&given.who)?;
                walk.lasting_cards(given, until)?;
            }
            Verb::Play { permit: given } => {
                permit(given, Stands::Resolving)?;
                walk.permit_holder(&given.who)?;
                walk.resolving_cards(given)?;
            }
            _ => match evaluated {
                Some((signature, Evaluated::PlayerAmount { player, amount }))
                    if signature.verb == EvaluatedVerb::AdditionalLandPlays =>
                {
                    if *player != PlayerExpr::you(walk.env.context)
                        || !amount.as_fixed().is_some_and(|n| *n > Quantity::zero())
                    {
                        return unaudited("additional land-play allowance");
                    }
                }
                _ => foreign(verb),
            },
        }
        Ok(Tiers::EXECUTES)
    }

    fn nested(&self, walk: &Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::AdditionalLandPlays { .. } => walk.nested_durable(verb),
            _ => nested_default(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::Play { .. } => {
                out.insert(Capability::ResolutionCastV1);
            }
            Verb::Permit { permit, .. } => {
                out.insert(match permit.cards {
                    SetExpr::Past { .. } => Capability::ExilePlayPermissionV1,
                    _ => Capability::GraveyardPlayPermissionV1,
                });
            }
            Verb::AdditionalLandPlays { .. } => {}
            _ => foreign(verb),
        }
    }
}
