//! Player verbs: draw, life, discard, game results, designations and added
//! phases (CR 104, 119, 121, 500.8, 701.9, 726).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Player;

impl VerbDesc for Player {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::Mark {
                on: MarkHolder::Player(holder),
                ..
            } => walk.player(holder),
            Verb::Discard {
                player,
                amount,
                up_to,
                random,
                what,
            } => {
                walk.player(player)?;
                if *up_to && (*random || what.is_some()) {
                    return kind("up to a number of named or random cards");
                }
                if let Some(amount) = amount {
                    walk.amount(amount)?;
                }
                let Some(what) = what else {
                    return Ok(());
                };
                // CR 701.9a-b: named cards are discarded without a count or
                // a random selection; a choice among them is its own node.
                if *random {
                    return kind("discard of named cards is not random");
                }
                if amount.is_some() {
                    return kind("discard of named cards takes no count");
                }
                walk.set(what)
            }
            Verb::Draw { player, amount }
            | Verb::GainLife { player, amount }
            | Verb::LoseLife { player, amount }
            | Verb::SetLife { player, amount } => {
                walk.player(player)?;
                walk.amount(amount)
            }
            Verb::ExchangeLife { player, object, .. } => {
                walk.single_player(player)?;
                walk.expect(object, &[RefKind::Object], "exchanged creature")
                    .map(|_| ())
            }
            // CR 104.2b: a game has one winner, so "wins the game" names one player.
            Verb::GameResult {
                player,
                result: PlayerResult::Wins,
            } => walk.single_player(player),
            Verb::GameResult { player, .. }
            | Verb::AddTurns { player, .. }
            | Verb::Venture { player, .. }
            | Verb::LoseMana { player }
            | Verb::Skip { player, .. } => walk.player(player),
            // CR 114.4: each ability functions in the command zone.
            Verb::CreateEmblem {
                player,
                triggered,
                statics,
            } => {
                walk.player(player)?;
                if triggered.is_empty() && statics.is_empty() {
                    return kind("emblem with no ability");
                }
                if !triggered
                    .iter()
                    .all(crate::kir::statics::emblem_triggered_supported)
                {
                    return kind("emblem triggered ability");
                }
                // CR 114.5: no card source or card program key exists
                // for an emblem. Token origins require the latter.
                for ability in triggered {
                    let env = scan_env();
                    let mut scan = Walk::scan(&env, None);
                    scan.program(&ability.program)?;
                    if scan.reads.contains(&Ref::Source) || scan.reads.contains(&Ref::Grantor) {
                        return kind("emblem trigger reads card source");
                    }
                    if scan.reads_declaration {
                        return kind("emblem trigger reads its declaration");
                    }
                    // CR 114.3: only effects whose execution needs no source
                    // characteristics or card identity can resolve from the
                    // command zone.
                    if ability.program.instructions.iter().any(
                        |Instruction::Kernel { node, .. }| {
                            node.any_verb(&mut |verb| {
                                !matches!(
                                    verb,
                                    Verb::Draw { .. }
                                        | Verb::GainLife { .. }
                                        | Verb::LoseLife { .. }
                                        | Verb::SetLife { .. }
                                        | Verb::GameResult { .. }
                                        | Verb::Discard { .. }
                                        | Verb::Sacrifice { .. }
                                        | Verb::Move { .. }
                                        | Verb::Shuffle { .. }
                                        | Verb::Mark {
                                            on: MarkHolder::Player(_),
                                            ..
                                        }
                                        | Verb::AddPhases { .. }
                                        | Verb::AddTurns { .. }
                                        | Verb::LoseMana { .. }
                                        | Verb::Skip { .. }
                                ) || verb.exiles_for_source()
                            })
                        },
                    ) {
                        return kind("emblem trigger requires card instruction source");
                    }
                }
                if !statics
                    .iter()
                    .all(crate::kir::statics::emblem_static_supported)
                {
                    return kind("emblem static ability");
                }
                Ok(())
            }
            Verb::AddPhases { .. } | Verb::EndTurn {} | Verb::SetDayNight { .. } => Ok(()),
            _ => foreign(verb),
        }
    }

    fn audit(
        &self,
        walk: &Walk<'_, '_>,
        verb: &Verb,
        evaluated: Option<(&'static VerbSignature, Evaluated<'_>)>,
    ) -> Result<Tiers, KirError> {
        match evaluated {
            Some((signature, Evaluated::PlayerAmount { player, amount })) => {
                walk.audit_player_amount(signature.verb, player, amount)
            }
            Some((
                _,
                Evaluated::Discard {
                    player,
                    amount,
                    random,
                    what,
                    ..
                },
            )) => {
                walk.names(player)?;
                if random && amount.is_none() && what.is_none() {
                    return kind("random discard requires a count");
                }
                // CR 701.9b: only cards an inspection or choice of this
                // resolution bound are discarded by name.
                if let Some(what) = what {
                    if random {
                        return kind("discard of named cards is not random");
                    }
                    if amount.is_some() {
                        return kind("discard of named cards takes no count");
                    }
                    let chosen = matches!(
                        what,
                        SetExpr::Pool {
                            pool: Ref::BoundVar { .. }
                        }
                    );
                    if !chosen && what.shown_cards().is_none() {
                        return unaudited("discarded set");
                    }
                }
                Ok(Tiers::SEARCH_HOSTING)
            }
            Some(_) => foreign(verb),
            None => {
                match verb {
                    // CR 702.131a, 726.2: only an instruction to one player.
                    Verb::Mark {
                        on: MarkHolder::Player(holder),
                        name: MarkName::Monarch | MarkName::Initiative | MarkName::CitysBlessing,
                        change: MarkChange::Give,
                    } if !holder.is_group() => walk.names(holder),
                    // CR 702.179d.
                    Verb::Mark {
                        on: MarkHolder::Player(holder),
                        name: MarkName::Speed,
                        change: MarkChange::Raise(1..),
                    } if !holder.is_group() => walk.names(holder),
                    Verb::Mark { .. } => unaudited("a player's mark"),
                    // CR 104.2b, 104.3e: any denoted player; the core reads "can't
                    // win" and "can't lose" where the result lands.
                    Verb::GameResult { .. }
                    | Verb::CreateEmblem { .. }
                    | Verb::EndTurn {}
                    | Verb::SetDayNight { .. } => Ok(()),
                    // CR 208.3, 701.12g: the source's own power or toughness.
                    Verb::ExchangeLife {
                        player,
                        object: Ref::Source,
                        stat: Stat::Power | Stat::Toughness,
                    } if walk.env.context != Context::Spell => walk.names(player),
                    Verb::ExchangeLife { .. } => unaudited("exchanged value"),
                    // CR 500.8: one or more whole combat or main phases.
                    Verb::AddPhases { phases } if !phases.is_empty() => Ok(()),
                    Verb::AddPhases { .. } => kind("no phase added"),
                    Verb::AddTurns { player, count } if *count > 0 => walk.names(player),
                    Verb::AddTurns { .. } => kind("no turn added"),
                    Verb::Venture { player, .. } if !player.is_group() => walk.names(player),
                    Verb::Venture { .. } => unaudited("venture by a group"),
                    Verb::LoseMana { player } => walk.names(player),
                    Verb::Skip {
                        player,
                        what,
                        times,
                        during,
                    } if what.skipped_by_effect(*times, *during) => walk.names(player),
                    Verb::Skip { .. } => kind("skipped part"),
                    _ => foreign(verb),
                }?;
                Ok(Tiers::EXECUTES)
            }
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::Venture { .. } | Verb::Mark { .. } => {
                out.insert(Capability::PlayerDesignationV1);
            }
            Verb::GainLife { player, .. } => life_capabilities(true, player, out),
            Verb::LoseLife { player, .. } => life_capabilities(false, player, out),
            // CR 119.5: the difference is gained or lost.
            Verb::SetLife { player, .. } | Verb::ExchangeLife { player, .. } => {
                life_capabilities(true, player, out);
                life_capabilities(false, player, out);
            }
            Verb::Draw { player, amount } => draw_capabilities(player, amount, out),
            // CR 701.9b: discarding the cards a choice named asks nothing more.
            Verb::Discard { what: Some(_), .. } => {
                out.insert(Capability::KernelControlV1);
            }
            Verb::Discard {
                player,
                amount,
                random,
                what: None,
                ..
            } => {
                if *random {
                    out.insert(Capability::RandomPlayerDiscardV1);
                }
                match player {
                    player if player.is_group() => {}
                    PlayerExpr::Is {
                        who: Ref::Target { .. },
                    } if !random => {
                        out.insert(Capability::TargetPlayerDiscardV1);
                    }
                    PlayerExpr::Is {
                        who: Ref::EventPlayer { .. },
                    } if !random => {
                        out.insert(Capability::EventPlayerDiscardV1);
                    }
                    // Only the existing controller's fixed choice earned review.
                    _ if !random
                        && (!player.is_you()
                            || !amount.as_ref().is_some_and(|a| a.as_fixed().is_some())) =>
                    {
                        out.insert(Capability::KernelControlV1);
                    }
                    _ => {}
                }
            }
            Verb::GameResult { .. }
            | Verb::AddPhases { .. }
            | Verb::AddTurns { .. }
            | Verb::LoseMana { .. }
            | Verb::Skip { .. }
            | Verb::EndTurn {} => {}
            Verb::SetDayNight { .. } => {
                out.insert(Capability::DayNightV1);
            }
            Verb::CreateEmblem { .. } => {
                out.insert(Capability::EmblemsV1);
            }
            _ => foreign(verb),
        }
    }
}

/// CR 119.3.
fn life_capabilities(gain: bool, player: &PlayerExpr, out: &mut BTreeSet<Capability>) {
    out.insert(if gain {
        Capability::LifeGainV1
    } else {
        Capability::LifeLossV1
    });
    if player.is_event_player() {
        out.insert(Capability::EventPlayerRecipientV1);
    }
    // The each-opponent life executor shares the reviewed group surface
    // that sacrifice admission gates.
    if player.is_opponents_of_you() {
        out.insert(Capability::SacrificeV1);
    }
}

/// CR 121.
fn draw_capabilities(player: &PlayerExpr, amount: &Amount, out: &mut BTreeSet<Capability>) {
    if player.is_event_player() {
        out.insert(Capability::EventPlayerRecipientV1);
    }
    if amount.is_announced_x() {
        out.insert(Capability::AnnouncedXDrawV1);
    }
}
