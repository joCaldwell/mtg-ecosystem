//! Play verbs: resolution casts, play permissions and additional land
//! plays (CR 305.2, 608.2g, 611.2a-b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Play;

// CR 702.34a: one conjunct must require instant or sorcery in every branch.
fn spell_types(kinds: &[CardKind]) -> bool {
    !kinds.is_empty()
        && kinds
            .iter()
            .all(|kind| matches!(kind, CardKind::Instant | CardKind::Sorcery))
}

fn requires_instant_or_sorcery(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        Atom::Type { kind } => spell_types(std::slice::from_ref(kind)),
        Atom::AnyType { kinds } => spell_types(kinds),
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

impl VerbDesc for Play {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::GrantPlay { what, .. } => walk.set(what),
            Verb::Play { what, spell, .. } => {
                walk.set(what)?;
                walk.pred(spell)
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
        let Some((signature, operands)) = evaluated else {
            foreign(verb)
        };
        match operands {
            Evaluated::PlayerAmount { player, amount }
                if signature.verb == EvaluatedVerb::AdditionalLandPlays =>
            {
                if *player != PlayerExpr::you(walk.env.context)
                    || !amount.as_fixed().is_some_and(|n| *n > Quantity::zero())
                {
                    return unaudited("additional land-play allowance");
                }
                Ok(Tiers::EXECUTES)
            }
            // CR 611.2a-b, 400.7: the permission names only the exact exiled
            // successors of an earlier step, whoever owns them, and lasts through a stated turn,
            // until a stated step of the controller's, while that card
            // remains exiled, or for as long as a bound on
            // the source or its controller holds.
            Evaluated::GrantPlay {
                what,
                action,
                holder,
                cost,
                spend,
                until,
            } => {
                let exiled = what.exiled_by_step()
                    || matches!(what, SetExpr::Pool { pool: Ref::BoundVar { id } }
                        if walk.card_pool(*id).is_some_and(|pool| pool.exiled));
                let exile = exiled
                    && match until {
                        Until::EndOfTurn | Until::EndOfControllerNextTurn | Until::Indefinite => {
                            true
                        }
                        // CR 500.4: only the steps a card names. A main phase or
                        // combat step raises its own questions (CR 500.5a, extra
                        // combat phases) and waits for a card.
                        Until::ControllerNextStep { step } => {
                            if !matches!(step, BeginningStep::Upkeep | BeginningStep::End) {
                                return unaudited("play permission until a step no card names");
                            }
                            true
                        }
                        Until::AsLongAs { cond } => {
                            walk.audit_play_permission_bound(cond)?;
                            true
                        }
                        _ => false,
                    };
                let graveyard = *until == Until::EndOfTurn
                    && match what {
                        SetExpr::One {
                            object: Ref::Target { slot, .. },
                        } => walk.target(*slot)?.is_own_graveyard(),
                        SetExpr::Matching {
                            zone: ZoneExpr::Graveyard { of },
                            filter,
                        } if of.is_you() => {
                            walk.reads(&ZoneExpr::Graveyards, filter)?;
                            true
                        }
                        _ => false,
                    };
                // CR 118.9: an exiled card is played for its own mana cost or
                // for stated mana, with no rider on how it is spent.
                let stated =
                    exile && cost.is_some_and(|cost| cost.valid() && cost.stated_mana().is_some());
                if holder == PlayHolder::Owner && !(exile && *until == Until::Indefinite) {
                    return unaudited("an owner's play permission");
                }
                if stated && (spend.is_some() || matches!(until, Until::AsLongAs { .. })) {
                    return unaudited("play permission for stated mana");
                }
                if let Some(cost) = cost.filter(|_| !stated) {
                    if !cost.own_mana_flashback() {
                        return unaudited("play permission cost");
                    }
                    if !graveyard || action != PlayAction::Cast {
                        return unaudited("flashback requires a graveyard cast until end of turn");
                    }
                    let eligible = match what {
                        SetExpr::One {
                            object: Ref::Target { slot, .. },
                        } => (walk.target(*slot)?.graveyard())
                            .is_some_and(|(_, is)| requires_instant_or_sorcery(is)),
                        SetExpr::Matching { filter, .. } => requires_instant_or_sorcery(filter),
                        _ => false,
                    };
                    if !eligible {
                        return unaudited("flashback requires instant or sorcery cards");
                    }
                }
                if spend.is_some() && (!exile || matches!(until, Until::AsLongAs { .. })) {
                    return unaudited("play permission spending");
                }
                if !exile && !graveyard {
                    return unaudited("play permission subject or duration");
                }
                Ok(Tiers::EXECUTES)
            }
            // CR 608.2g, 400.7: the cards are the live exiled results of an
            // earlier step, an announced target, the controller's own hand or
            // graveyard, a linked pool, the source's linked exile or every
            // card an enclosing inspection shows; each is read as it is
            // offered. CR 601.3e: the quality is `spell`'s, so a zone or an
            // inspection offers every card.
            // CR 305.1: a land is no spell, so its play can't ask for a quality.
            Evaluated::Play {
                action: PlayAction::Play,
                spell,
                ..
            } if !spell.is_empty() => unaudited("resolution play quality"),
            // CR 118.9: it replaces the mana cost with stated mana.
            Evaluated::Play {
                cost: Some(cost), ..
            } if !cost.valid() || cost.stated_mana().is_none() => unaudited("resolution play cost"),
            Evaluated::Play { what, spell, .. } => {
                let admitted = match what {
                    SetExpr::Past {
                        of: Past::Step { id },
                        reached: None,
                        ..
                    } => {
                        // CR 707.12: the copies an earlier step made.
                        walk.producer(*id).and_then(StepProducer::verb)
                            == Some(EvaluatedVerb::CopyCard)
                    }
                    SetExpr::Past {
                        of: Past::Step { .. },
                        reached,
                        ..
                    } => *reached == Some(ZoneExpr::Exile),
                    SetExpr::One {
                        object: Ref::Target { .. },
                    }
                    | SetExpr::Targets { .. } => true,
                    SetExpr::Matching {
                        zone: ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of },
                        filter,
                    } => of.is_you() && filter.is_empty(),
                    SetExpr::Pool { .. } | SetExpr::One { .. } => true,
                    // CR 607.2a, 406.3a-b: a linked ability plays the cards
                    // its pair exiled, face up or face down.
                    SetExpr::Past {
                        of: Past::Linked { .. },
                        ..
                    } => {
                        matches!(walk.env.context, Context::Triggered | Context::Activated)
                    }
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
                if !admitted {
                    return unaudited("resolution cast subject");
                }
                // CR 701.57a, 702.85a: the pool already asks the quality the
                // exiled card was found by.
                if !matches!(what, SetExpr::Past { of: Past::Step { .. }, filter, .. } if filter == spell)
                {
                    audited_quality(spell)?;
                }
                Ok(Tiers::EXECUTES)
            }
            _ => foreign(verb),
        }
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
            Verb::GrantPlay { what, .. } => {
                out.insert(
                    if matches!(
                        what,
                        SetExpr::Past {
                            of: Past::Step { .. },
                            ..
                        }
                    ) {
                        Capability::ExilePlayPermissionV1
                    } else {
                        Capability::GraveyardPlayPermissionV1
                    },
                );
            }
            Verb::AdditionalLandPlays { .. } => {}
            _ => foreign(verb),
        }
    }
}
