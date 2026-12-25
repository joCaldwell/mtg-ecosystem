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
        when,
        spell: _,
        by,
        price,
        spend: _,
        uses,
        then,
    } = permit;
    if price.as_ref().is_some_and(|price| !price.valid()) {
        return unaudited("play permission price");
    }
    // CR 107.3a: a card announces an X for its own price ("Miracle {X}{R}").
    if price.as_ref().is_some_and(|price| price.cost().xs() > 0) && *cards != SetExpr::source() {
        return unaudited("play permission price with X");
    }
    // CR 118.9a: a way of its own has its own cost.
    if by.is_some() && (price.is_some() || permit.action != PlayAction::Cast) {
        return unaudited("play permission by a cost of the card's own");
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
        // CR 611.2a: a use counts for as long as the permission lasts.
        Stands::Lasting(_) => {
            uses.whole_limit().is_some()
                && matches!(&permit.who, PermitHolder::Is(player) if player.names_one())
        }
    });
    if !used {
        return unaudited("play permission uses");
    }
    if then.iter().filter(|then| then.program().is_some()).count() > 1
        || !then.iter().all(|then| then_admitted(then, stands))
    {
        return unaudited("what a play permission does to its card");
    }
    // A static has its own condition; an instruction stands under an "if".
    if when.is_some() && !matches!(stands, Stands::Lasting(_)) {
        return unaudited("play permission condition");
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
    let you = PlayerExpr::static_controller();
    let holder = match &permit.who {
        PermitHolder::Is(player) => {
            *player == you || *player == PlayerExpr::EachPlayer || player.is_opponents_of_you()
        }
        PermitHolder::Owner => false,
    };
    if !holder {
        return unaudited("play permission holder");
    }
    let told = |zone: &ZoneExpr, filter: &Pred| {
        let site = Site {
            links: Links::of(of),
            ..Site::permanents(Moment::Now)
        };
        site.within(zone).answers(filter)
    };
    let reaches = match &permit.cards {
        // CR 118.9, 702.34a: a card's own permission functions where the
        // card is.
        cards if *cards == SetExpr::source() => {
            // CR 702.187c: a land card is played.
            let land = of.characteristics.kind == CardKind::Land;
            permit.uses.is_none()
                && (permit.action == PlayAction::Play) == land
                && permit.who == PermitHolder::Is(you)
                && matches!(zone, FunctioningZone::Graveyard | FunctioningZone::Exile)
        }
        _ => {
            zone == FunctioningZone::Battlefield
                && !matches!(
                    of.characteristics.kind,
                    CardKind::Instant | CardKind::Sorcery
                )
                && opens(permit, told)
        }
    };
    match reaches && spell_told(&permit.spell, of) {
        true => Ok(()),
        false => unaudited("play permission scope"),
    }
}

/// CR 400.2, 401.5, 601.3: cards read at each offer, in a zone whose cards
/// their player may see: a public one, or the top of their own library.
/// Your own hand needs no permission.
fn opens(permit: &Permit, told: impl Fn(&ZoneExpr, &Pred) -> bool) -> bool {
    match &permit.cards {
        SetExpr::Matching { zone, filter } => {
            (match zone {
                ZoneExpr::Graveyards | ZoneExpr::Exile => true,
                ZoneExpr::Graveyard { of } => of.is_you() || of.is_opponents_of_you(),
                ZoneExpr::Library { of } => {
                    of.is_you() && permit.who == PermitHolder::Is(of.clone())
                }
                _ => false,
            }) && told(zone, filter)
        }
        SetExpr::Past {
            of: Past::Linked { .. },
            reached: None,
            filter,
        } => told(&ZoneExpr::Exile, filter),
        _ => false,
    }
}

fn then_admitted(then: &Then, stands: Stands<'_>) -> bool {
    Acting::Spell.reads(&then.spell)
        && match &then.does {
            Follows::ExiledInstead => true,
            Follows::Enters { tapped, counters } => {
                !matches!(stands, Stands::Resolving)
                    && (*tapped || !counters.is_empty())
                    && counters.iter().all(|given| {
                        given.counter.valid()
                            && given.only.is_none()
                            && given.amount.as_fixed().is_some_and(Quantity::is_positive)
                    })
            }
            // CR 601.2f: priced by the saved permission it was cast under.
            Follows::Costs { change, .. } => {
                matches!(stands, Stands::Lasting(_))
                    && then.spell.is_empty()
                    && matches!(
                        change,
                        ManaChange::Increase { .. }
                            | ManaChange::Reduce {
                                floor: false,
                                colored_only: false,
                                ..
                            }
                    )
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
                ability: ability @ GrantedAbility::Triggered(_),
            } => super::super::given::given(ability, &super::super::lasting::Holders::resolved(super::super::lasting::Holder::Captured)).is_ok(),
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

impl Walk<'_, '_> {
    /// CR 601.3: who a resolving permit names: players told as it resolves,
    /// one if they play now, or each card's owner.
    fn permit_holder(&self, who: &PermitHolder, now: bool) -> Result<(), KirError> {
        match who {
            PermitHolder::Is(player) if player.names_one() || (!now && everyone(player)) => Ok(()),
            PermitHolder::Owner if !now => Ok(()),
            _ => unaudited("play permission holder"),
        }
    }

    /// CR 611.2a-b, 400.7: exact cards an earlier step left where everybody,
    /// or their player, can see them, an announced one, or a live set.
    fn lasting_cards(&self, given: &Permit, until: &Until) -> Result<(), KirError> {
        let bounds = [&given.when].into_iter().flatten();
        let until_bound = match until {
            Until::AsLongAs { cond } => Some(cond),
            _ => None,
        };
        for cond in bounds.chain(until_bound) {
            self.audit_play_permission_bound(cond)?;
        }
        if !Acting::Spell.reads(&given.spell) {
            return unaudited("play permission spell");
        }
        let admitted = match &given.cards {
            // CR 404.2: "you may cast it from your graveyard".
            set if set.one_in().is_some() => {
                matches!(set.one_in(), Some((ZoneExpr::Graveyard { .. }, _)))
            }
            // CR 611.2c: flashback names its cards once; anything else asks
            // the spell as each is played.
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } if !given.stays_live() => {
                self.reads(&ZoneExpr::Graveyards, filter)?;
                of.is_you()
            }
            SetExpr::Matching { filter, .. } if given.names_zone_owner().is_some() => {
                filter.is_empty()
            }
            SetExpr::Matching { .. }
            | SetExpr::Past {
                of: Past::Linked { .. },
                ..
            } => opens(given, |zone, filter| {
                let site = Site::permanents(Moment::Now).within(zone);
                // CR 611.2: "you" is whoever the permission is given to.
                let yours =
                    |atom: &&Atom| matches!(atom, Atom::OwnedBy { player } if player.is_you());
                site.answers(&Pred(
                    filter.0.iter().filter(|a| !yours(a)).cloned().collect(),
                ))
            }),
            SetExpr::One {
                object: Ref::Target { slot, .. },
            } => self.target(*slot)?.graveyard().is_some(),
            SetExpr::One {
                object: Ref::Source | Ref::EventObject { .. },
            } => true,
            SetExpr::Pool {
                pool: Ref::BoundVar { id },
            } => self.card_pool(*id).is_some_and(|pool| pool.exiled),
            SetExpr::Past {
                of: Past::Step { id },
                reached: None,
                ..
            } => self.left_public(*id),
            SetExpr::Past {
                of: Past::Step { .. },
                reached: Some(ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. }),
                ..
            } => true,
            cards => cards.exiled_by_step(),
        };
        // CR 611.2a: "during that player's next turn" is one player's.
        let lasts = match until {
            Until::EndOfCombat => false,
            Until::DuringNextTurn => {
                matches!(&given.who, PermitHolder::Is(player) if player.names_one())
            }
            _ => true,
        };
        match admitted && lasts {
            true => Ok(()),
            false => unaudited("play permission subject or duration"),
        }
    }

    /// CR 608.2g, 400.7: what an earlier step left or showed, an announced
    /// target, cards of the player's own hand, of a graveyard, or their
    /// commander, or the source's linked exile; each is read as it is
    /// offered.
    fn resolving_cards(&self, given: &Permit) -> Result<(), KirError> {
        if !self.offers(given, &given.cards)? {
            return unaudited("resolution cast subject");
        }
        // CR 701.57a, 702.85a: the pool already asks the quality the exiled
        // card was found by.
        if matches!(&given.cards, SetExpr::Past { of: Past::Step { .. }, filter, .. } if *filter == given.spell)
        {
            return Ok(());
        }
        // CR 107.3a, 601.3e, 608.2h: the spell each would be, asked with
        // numbers read once as the instruction is performed.
        let asked = given.spell.measured(&mut |bound| {
            self.counts(Read::Step, bound)?;
            Ok(Some(Resolved::Present(Quantity::zero())))
        })?;
        match asked {
            Resolved::Present(asked) => self.reads_cards(&asked),
            Resolved::Absent(_) => unaudited("resolution cast quality"),
        }
    }

    /// Whether `cards` can be offered as an instruction resolves.
    fn offers(&self, given: &Permit, cards: &SetExpr) -> Result<bool, KirError> {
        Ok(match cards {
            SetExpr::Past {
                of: Past::Step { id },
                reached: None,
                ..
            } => {
                // CR 707.12: the copies an earlier step made.
                self.producer(*id).and_then(StepProducer::verb) == Some(EvaluatedVerb::CopyCard)
                    || self.left_public(*id)
            }
            SetExpr::Past {
                of: Past::Step { .. },
                reached: Some(zone),
                ..
            } => matches!(
                zone,
                ZoneExpr::Exile | ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. }
            ),
            set if set.one_in().is_some() => {
                matches!(set.one_in(), Some((ZoneExpr::Graveyard { .. }, _)))
            }
            SetExpr::Matching { zone, filter } => {
                self.reads(zone, filter)?;
                match zone {
                    // CR 400.2: a hidden zone only its own player sees.
                    ZoneExpr::Hand { of } => {
                        given.who == PermitHolder::Is(of.clone()) && filter.is_empty()
                    }
                    ZoneExpr::Graveyards
                    | ZoneExpr::Graveyard { .. }
                    | ZoneExpr::Command { .. } => true,
                    _ => false,
                }
            }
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
            SetExpr::Past { .. }
            | SetExpr::Without { .. }
            | SetExpr::DamageSources { .. }
            | SetExpr::TappedFor { .. } => false,
            // "From your hand or graveyard."
            SetExpr::Union { parts } => {
                for part in parts {
                    if !matches!(part, SetExpr::Matching { .. }) || !self.offers(given, part)? {
                        return Ok(false);
                    }
                }
                true
            }
        })
    }
}

impl VerbDesc for Play {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::Permit { permit, .. } | Verb::Play { permit } => {
                match permit.cards.one_in() {
                    Some((zone, object)) => {
                        if let ZoneExpr::Graveyard { of } = zone {
                            walk.player(of)?;
                        }
                        walk.expect(object, &[RefKind::Object], "played card")?;
                    }
                    None => walk.set(&permit.cards)?,
                }
                if let PermitHolder::Is(player) = &permit.who {
                    walk.player(player)?;
                }
                walk.pred(&permit.spell)
            }
            Verb::LetLook { what, who } => {
                walk.set(what)?;
                walk.player(who)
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
                walk.permit_holder(&given.who, false)?;
                walk.lasting_cards(given, until)?;
            }
            // CR 406.3: only a card in exile can be face down there.
            Verb::LetLook { what, who } => {
                if !what.exiled_by_step() || !(who.names_one() || everyone(who)) {
                    return unaudited("look at exiled cards");
                }
            }
            Verb::Play { permit: given } => {
                permit(given, Stands::Resolving)?;
                walk.permit_holder(&given.who, true)?;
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
            Verb::LetLook { .. } | Verb::AdditionalLandPlays { .. } => {}
            _ => foreign(verb),
        }
    }
}
