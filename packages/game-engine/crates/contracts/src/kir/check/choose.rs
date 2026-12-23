//! Resolution choices (CR 608.2d): who chooses, from what, and what the
//! enclosing body may read of the result.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl Walk<'_, '_> {
    /// CR 608.2d, 608.2h: one measured controller or the very set
    /// proved by chosen_opponent_action, never an arbitrary player set.
    pub(super) fn at_most_one_member(&self, over: &Domain) -> bool {
        match over {
            Domain::Players {
                players:
                    PlayerExpr::Is {
                        who: Ref::BoundVar { id },
                    },
            } => self.chosen_opponent.is_some_and(|(set, _)| set == *id),
            _ => over.event_controller(),
        }
    }

    pub(super) fn you_or_chosen_opponent(&self, player: &PlayerExpr) -> bool {
        player.is_you()
            || matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } }
            if self.chosen_opponent.is_some_and(|(_, member)| member == *id))
    }

    /// One `Node::Choose`, as [`Walk::node`] checks it.
    pub(super) fn choose(&mut self, node: &Node, in_control: bool) -> Result<(), KirError> {
        match node {
            // CR 705.1-705.2, 706.1a, 608.2d: a random outcome asks nobody.
            // The controller flips a coin, rolls a die (CAP-10 slices
            // 5.5-5.6), or picks objects at random from a public set. A
            // flip or roll reads as a number, never as a value an object
            // has; a pick binds the objects it took.
            Node::Choose {
                var,
                chooser: ChoiceBy::Random { player },
                domain,
                body,
            } => {
                self.control_player(player, true)?;
                let bound = match domain {
                    ChoiceDomain::Value {
                        kind: ValueDomain::Coin { .. },
                    } => RefKind::Number,
                    ChoiceDomain::Value {
                        kind: ValueDomain::Die { sides, modifier },
                    } => {
                        if let Some(amount) = modifier {
                            if !matches!(amount, Amount::Count {set: SetExpr::Pool {pool: Ref::BoundVar { id }}} if Some(*id) == self.counted_pool)
                            {
                                return unaudited("die modifier must count its bound set");
                            }
                            self.amount(amount)?;
                        }
                        if *sides < 2 {
                            return kind("a die has two or more sides");
                        }
                        RefKind::Number
                    }
                    ChoiceDomain::Objects {
                        set,
                        minimum,
                        maximum,
                    } => {
                        self.set(set)?;
                        self.nonnegative_control_amount(minimum)?;
                        self.nonnegative_control_amount(maximum)?;
                        if !self.scan {
                            self.audit_random_pick(set, minimum, maximum)?;
                        }
                        RefKind::Pool
                    }
                    _ => return unaudited("random choice domain"),
                };
                if !player.is_you() {
                    return unaudited("random outcome needs its controller");
                }
                let graveyard = matches!(
                    domain,
                    ChoiceDomain::Objects {
                        set: SetExpr::Matching {
                            zone: ZoneExpr::Graveyard { .. },
                            ..
                        },
                        ..
                    }
                );
                self.bind(*var, bound)?;
                if graveyard {
                    self.graveyard_pools.push(*var);
                }
                // CR 705.1, 706.1: one flip or roll performs its body once.
                let result = if matches!(domain, ChoiceDomain::Value { .. }) {
                    let outer = std::mem::replace(&mut self.random_value, true);
                    let result = self.nested_with(body, true, false);
                    self.random_value = outer;
                    result
                } else {
                    self.nested(body, true)
                };
                if graveyard {
                    self.graveyard_pools.pop();
                }
                self.bound.pop();
                result
            }
            // CR 701.38a-b: each player still in the game votes for one of
            // two named words, in turn order from the controller (every
            // admitted "starting with" text says "you"). The tally is bound
            // for the body, which is performed once and reads it only
            // through `Amount::Votes`.
            Node::Choose {
                var,
                chooser: ChoiceBy::Vote { starting },
                domain: ChoiceDomain::Words { words },
                body,
            } => {
                self.control_player(starting, true)?;
                if !self.scan {
                    if !starting.is_you() {
                        return unaudited("a vote starts with its controller");
                    }
                    let distinct: BTreeSet<_> = words.iter().collect();
                    if words.len() != VOTE_WORDS as usize
                        || distinct.len() != words.len()
                        || words.iter().any(String::is_empty)
                    {
                        return kind("a vote is between two distinct named words");
                    }
                }
                self.bind(*var, RefKind::Votes)?;
                let outer = std::mem::replace(&mut self.random_value, true);
                let result = self.nested_with(body, true, false);
                self.random_value = outer;
                self.bound.pop();
                result
            }
            // CR 101.4, 608.2d, 608.2f: "each player may [act]". Each live
            // member says yes or no in APNAP order; the members who said
            // yes are bound together as `var` for a body performed once.
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Each {
                        member,
                        players,
                        decider: None,
                    },
                domain:
                    ChoiceDomain::Players {
                        players:
                            PlayerExpr::Is {
                                who: Ref::BoundVar { id },
                            },
                        minimum,
                        maximum,
                    },
                body,
            } if id == member
                && minimum.as_fixed() == Some(&Quantity::zero())
                && maximum.as_fixed() == Some(&Quantity::from(1)) =>
            {
                // CR 608.2d: core asks only a member who can act, so each
                // step's possibility must be readable for one member.
                let steps = match body.as_ref() {
                    Node::Seq(steps) => steps.as_slice(),
                    step => std::slice::from_ref(step),
                };
                if !self.scan
                    && !steps.iter().all(|step| {
                        matches!(step, Node::Do(Verb::CreateTokens { .. }))
                            || super::super::optional_feasible(step)
                    })
                {
                    return unaudited("optional action feasibility");
                }
                self.control_player(players, false)?;
                self.bind(*var, RefKind::Players)?;
                // The body is performed once (`Node::performed_once_at`).
                let result = self.nested_with(body, true, false);
                self.bound.pop();
                result
            }
            // CR 101.4, 101.4b: one public choice of objects for each
            // player, in APNAP order, bound together for a body performed
            // once. A member's choice reads that member as `member`; the
            // body never does. With no `decider`, each member is the one who
            // puts the counters the body puts on what they chose (CR 122.6).
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Each {
                        member,
                        players,
                        decider,
                    },
                domain,
                body,
            } => {
                self.control_player(players, false)?;
                if let Some(decider) = decider {
                    self.control_player(decider, true)?;
                }
                if !self.scan && decider.as_ref().is_some_and(|decider| !decider.is_you()) {
                    return unaudited("one chooser for each player needs its controller");
                }
                self.bind(*member, RefKind::Player)?;
                let set = match domain {
                    ChoiceDomain::Objects {
                        set,
                        minimum,
                        maximum,
                    } => {
                        let result = self
                            .nonnegative_control_amount(minimum)
                            .and_then(|()| self.nonnegative_control_amount(maximum));
                        if let Err(error) = result {
                            self.bound.pop();
                            return Err(error);
                        }
                        set
                    }
                    // CR 110.4: each listed type once, each a permanent type.
                    ChoiceDomain::PerType { set, types } => {
                        if types.is_empty()
                            || types.iter().collect::<BTreeSet<_>>().len() != types.len()
                            || types.iter().any(|t| !CardTypeName::PERMANENT.contains(t))
                        {
                            self.bound.pop();
                            return kind("a per-type choice needs distinct permanent types");
                        }
                        set
                    }
                    _ => {
                        self.bound.pop();
                        return unaudited("choice for each player domain");
                    }
                };
                let mut graveyard = false;
                let result = match set {
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    } if filter.0.iter().any(|atom| matches!(atom, Atom::ControlledBy { player: PlayerExpr::Is { who: Ref::BoundVar { id } } } if id == member)) => {
                        // CR 608.2d: each member's choice is among the
                        // permanents that member controls, read as it is made.
                        self.set(set).and_then(|()| {
                            if self.scan {
                                Ok(())
                            } else {
                                self.resolving_board_filter(filter, true, &self.bound)
                            }
                        })
                    }
                    // CR 404.1, 608.2d: or among the cards in that member's
                    // graveyard, one public set for each.
                    SetExpr::Matching {
                        zone: ZoneExpr::Graveyards,
                        filter,
                    } if matches!(domain, ChoiceDomain::Objects { .. })
                        && filter.0.iter().any(|atom| matches!(atom, Atom::OwnedBy { player: PlayerExpr::Is { who: Ref::BoundVar { id } } } if id == member)) =>
                    {
                        graveyard = true;
                        self.set(set).and_then(|()| {
                            let rest = filter.0.iter().filter(|atom| !matches!(atom, Atom::OwnedBy { .. }));
                            Self::graveyard_card_filter(&Pred(rest.cloned().collect()))
                        })
                    }
                    _ => Err(KirError::Unaudited("a choice for each player is among that player's own objects".into())),
                };
                self.bound.pop();
                result?;
                if !self.scan {
                    self.out
                        .capabilities
                        .insert(Capability::ResolutionObjectChoiceV1);
                }
                self.bind(*var, RefKind::Pool)?;
                if graveyard {
                    self.graveyard_pools.push(*var);
                } else {
                    self.permanent_choices.push((*var, set.clone(), false));
                }
                // The body is performed once (`Node::performed_once_at`),
                // but an effect in it may read the choice.
                let outer = std::mem::replace(&mut self.random_value, true);
                let result = self.nested_with(body, true, false);
                self.random_value = outer;
                if graveyard {
                    self.graveyard_pools.pop();
                } else {
                    self.permanent_choices.pop();
                }
                self.bound.pop();
                result
            }
            Node::Choose {
                domain: ChoiceDomain::PerType { .. },
                ..
            } => kind("a per-type choice is made for each player"),
            Node::Choose {
                chooser: ChoiceBy::Vote { .. },
                ..
            }
            | Node::Choose {
                domain: ChoiceDomain::Words { .. },
                ..
            } => kind("only a vote casts ballots over named words"),
            Node::Choose {
                domain:
                    ChoiceDomain::Value {
                        kind: ValueDomain::Coin { .. } | ValueDomain::Die { .. },
                    },
                ..
            } => kind("a coin is flipped and a die rolled, not chosen"),
            Node::Choose {
                var,
                chooser: ChoiceBy::Decision { player: chooser },
                domain: ChoiceDomain::Value { kind: value },
                body,
            } => {
                self.control_player(chooser, true)?;
                // CR 608.2d: the controller names the value; another
                // chooser waits for its consumer (CAP-10 slice 5).
                if !chooser.is_you() {
                    return unaudited("value choice needs its controller");
                }
                if let ValueDomain::CardType { among } = value
                    && (among.is_empty()
                        || among
                            .iter()
                            .collect::<std::collections::BTreeSet<_>>()
                            .len()
                            != among.len())
                {
                    return kind("card type choice needs distinct types");
                }
                // CR 105.4: one to five distinct colors.
                if let &ValueDomain::Colors { minimum, maximum } = value
                    && !(1 <= minimum && minimum <= maximum && maximum <= 5)
                {
                    return kind("color choice needs one to five colors");
                }
                if matches!(value, ValueDomain::CounterKind)
                    && !matches!(body.as_ref(),Node::Do(Verb::TransferCounters {counter:CounterSelection::Chosen{var:read},..}) if read==var)
                {
                    return unaudited("counter kind needs one transfer");
                }
                let bound = match value {
                    ValueDomain::CounterKind => RefKind::CounterKind,
                    ValueDomain::Colors { .. } => RefKind::ChosenColors,
                    _ => RefKind::ChosenValue,
                };
                self.bind(*var, bound)?;
                // CR 608.2d: one decision performs its body once.
                let outer = self.value_choice.replace((*var, value.kind()));
                let result = self.nested_with(body, true, false);
                self.value_choice = outer;
                self.bound.pop();
                result
            }
            Node::Choose {
                chooser: ChoiceBy::Decision { player: chooser },
                domain: ChoiceDomain::Instructions { options },
                body,
                ..
            } => {
                self.control_player(chooser, true)?;
                // Every option is walked, so a scan sees each option's
                // targets and step reads.
                for option in options {
                    // CR 608.2d: the one chosen is performed once, at an
                    // address that names it.
                    self.nested_with(option, true, false)?;
                }
                if self.scan {
                    return Ok(());
                }
                if options.len() < 2 || options.len() > usize::from(u8::MAX) {
                    return kind("instruction choice needs two to 255 options");
                }
                // The choice binds nothing a body could read.
                if !matches!(&**body, Node::Seq(nodes) if nodes.is_empty()) {
                    return kind("instruction choice has no body");
                }
                // CR 700.3d: either pile may be empty. Both options move
                // exactly the same set of cards, in complementary groups.
                if let Some(pair) = node.pile_pair()
                    && self.partition == Some(pair)
                    && self.you_or_chosen_opponent(chooser)
                {
                    return Ok(());
                }
                if !chooser.is_you() {
                    return unaudited("instruction choice needs its controller");
                }
                // CR 608.2d: an option that is impossible now cannot be
                // chosen, so each option is a verb whose possibility the
                // resolving evaluator reads (`optional_feasible`).
                if !options.iter().all(|option| {
                    matches!(option, Node::Do(verb) if verb.is_evaluated()
                        || matches!(verb, Verb::Continuous(_)
                            | Verb::RemoveCounters { from: SetExpr::One { .. }, counter: Some(_), amount: Some(_) }))
                        && super::optional_feasible(option)
                }) {
                    return unaudited("instruction choice option without evaluated feasibility");
                }
                Ok(())
            }
            Node::Choose {
                var,
                chooser: ChoiceBy::Decision { player: chooser },
                domain:
                    ChoiceDomain::Objects {
                        set: from,
                        minimum,
                        maximum,
                    },
                body,
            } => {
                let attachment = node.attachment_operands();
                if let Some((what, to)) = attachment {
                    self.attachment_choice(*var, chooser, from, what, to)?;
                } else {
                    self.control_player(chooser, true)?;
                }
                // CR 608.2c: an earlier step's live result is read as the
                // choice is offered (core `live_result`); a spell's own
                // steps have no source permanent to act for. CR 701.17c: a
                // mill's public cards need none, in a spell too.
                if let SetExpr::DamageSources { filter } = from {
                    // CR 609.7a: "a source of your choice".
                    self.pred(filter)?;
                    if !self.scan
                        && (!chooser.is_you()
                            || !damage_source_pred_valid(filter)
                            || names_object(filter))
                    {
                        return unaudited("damage source choice");
                    }
                } else if let SetExpr::LiveResult { step, zone, .. } = from {
                    self.set(from)?;
                    // CR 701.17c: only the milling player picks among the
                    // cards their mill moved.
                    if !self.scan
                        && *zone == ResultZone::MillDestination
                        && self.steps[*step as usize]
                            .as_ref()
                            .and_then(|producer| producer.miller.as_ref())
                            != Some(chooser)
                    {
                        return unaudited("mill result chooser");
                    }
                    if !self.scan
                        && *zone != ResultZone::MillDestination
                        && (*zone != ResultZone::Battlefield || self.env.context == Context::Spell)
                    {
                        return unaudited("live result choice");
                    }
                } else if let SetExpr::Union { parts } = from {
                    // CR 701.56a, 406.3: one selection across different
                    // public zones. Only its own size supplies the bound.
                    self.set(from)?;
                    if !self.scan {
                        for part in parts {
                            match part {
                                SetExpr::Matching {
                                    zone: ZoneExpr::Battlefield,
                                    ..
                                } => self.audit_control_set(part)?,
                                SetExpr::Matching {
                                    zone: zone @ ZoneExpr::Exile,
                                    filter,
                                } => Self::audited_filter(zone, filter)?,
                                _ => return unaudited("choice union needs public object sets"),
                            }
                        }
                    }
                } else if let SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } = from
                    && !self.scan
                    && (chooser.is_target() || self.supplies_event_player(chooser))
                    && filter.0.iter().any(
                        |atom| matches!(atom, Atom::ControlledBy { player } if player == chooser),
                    )
                {
                    // CR 608.2d: the named player chooses among permanents
                    // they control, read in the same frame as the choice.
                    self.set(from)?;
                    self.resolving_board_filter(filter, false, &self.bound)?;
                } else {
                    self.control_set(from)?;
                }
                self.nonnegative_control_amount(minimum)?;
                if matches!(from, SetExpr::Union { .. })
                    && matches!(maximum, Amount::Count { set } if set == from)
                {
                    self.amount(maximum)?;
                } else {
                    self.nonnegative_control_amount(maximum)?;
                }
                let revealed = matches!(from, SetExpr::Revealed { .. });
                let partition = node.pile_partition();
                if !self.scan {
                    if let Some((pool, _)) = partition {
                        if !self.you_or_chosen_opponent(chooser)
                            || !self.public_prefix.is_some_and(|(prefix, count)| {
                                prefix == pool && *maximum == Amount::fixed(i64::from(count))
                            })
                        {
                            return unaudited("pile choice needs the full public prefix");
                        }
                    } else if revealed && !chooser.is_you() && !self.dread_actor(chooser) {
                        return unaudited("revealed library choice needs its controller");
                    }
                    Self::audit_choice(from, minimum, maximum)?;
                    if !revealed {
                        self.out
                            .capabilities
                            .insert(Capability::ResolutionObjectChoiceV1);
                    }
                }
                self.bind(
                    *var,
                    if revealed {
                        RefKind::Inspected
                    } else {
                        RefKind::Pool
                    },
                )?;
                let permanents = matches!(
                    from,
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    }
                );
                if permanents {
                    let single =
                        minimum == maximum && minimum.as_fixed() == Some(&Quantity::from(1));
                    self.permanent_choices.push((*var, from.clone(), single));
                }
                // `audit_control_set` admits graveyard cards alone.
                let graveyard = matches!(from, SetExpr::Targets { .. });
                if graveyard {
                    self.graveyard_pools.push(*var);
                }
                let binding_attachment = attachment.is_some();
                if binding_attachment {
                    self.attachment_choices.push(*var);
                }
                let own = matches!(from, SetExpr::Revealed { var: pool, .. }
                    if self.own_library.contains(pool));
                if own {
                    self.own_library.push(*var);
                }
                let looked = matches!(from, SetExpr::Revealed { var: pool, .. }
                    if self.looked.contains(pool));
                if looked {
                    self.looked.push(*var);
                }
                // A single attachment choice only binds an operand of
                // this action. Its host can read the enclosing token step.
                let outer = std::mem::replace(&mut self.partition, partition);
                let result = if binding_attachment {
                    self.control_body(body, true)
                } else {
                    let once = node.installs_for_chosen_object();
                    self.nested_with(body, true, !once)
                };
                self.partition = outer;
                if own {
                    self.own_library.pop();
                }
                if looked {
                    self.looked.pop();
                }
                if binding_attachment {
                    self.attachment_choices.pop();
                }
                if permanents {
                    self.permanent_choices.pop();
                }
                if graveyard {
                    self.graveyard_pools.pop();
                }
                self.bound.pop();
                result
            }
            // CR 608.2d: players chosen together as the instruction
            // resolves, bound as one set the body reads by `var`.
            Node::Choose {
                var,
                chooser: ChoiceBy::Decision { player: chooser },
                domain:
                    ChoiceDomain::Players {
                        players,
                        minimum,
                        maximum,
                    },
                body,
            } => {
                self.control_player(chooser, true)?;
                self.control_player(players, false)?;
                self.nonnegative_control_amount(minimum)?;
                // The maximum is the audited domain's count (below).
                self.amount(maximum)?;
                if !self.scan {
                    // CR 608.2d: the controller chooses; another chooser
                    // waits for its consumer.
                    if !chooser.is_you() {
                        return unaudited("player choice needs its controller");
                    }
                    // CR 800.4a: a player who leaves is no longer offered,
                    // so only "any number" stays satisfiable, or exactly one
                    // opponent, since one remains while the game continues (CR 104.2a).
                    let one_opponent = players.is_opponents_of_you()
                        && minimum.as_fixed() == Some(&Quantity::from(1))
                        && maximum.as_fixed() == Some(&Quantity::from(1));
                    if !one_opponent
                        && (minimum.as_fixed() != Some(&Quantity::zero())
                            || !matches!(maximum, Amount::CountPlayers { players: counted } if counted == players))
                    {
                        return unaudited("player choice needs any number");
                    }
                }
                self.bind(*var, RefKind::Players)?;
                let outer = self.chosen_opponent;
                if let Some((member, _)) = node.chosen_opponent_action() {
                    self.chosen_opponent = Some((*var, member));
                }
                let result = if !in_control && node.distributes_selection() {
                    self.node(body, false)
                } else {
                    self.nested_with(body, true, !node.acts_once_for_chosen_opponent())
                };
                self.chosen_opponent = outer;
                self.bound.pop();
                result
            }
            // CR 608.2d: the controller divides a total among any number of
            // the matching permanents as the instruction resolves; the body
            // puts (or moves, CR 122.5) each chosen member's share.
            Node::Choose {
                var,
                chooser: ChoiceBy::Decision { player: chooser },
                domain: ChoiceDomain::Division { among, total, .. },
                body,
            } => {
                self.control_player(chooser, true)?;
                self.control_set(among)?;
                self.amount(total)?;
                let pool = SetExpr::Pool {
                    pool: Ref::BoundVar { id: *var },
                };
                let share = Amount::Share { var: *var };
                let places = match body.as_ref() {
                    Node::Do(Verb::PutCounters { parts }) => {
                        matches!(parts.as_slice(), [part] if part.on == pool && part.amount == share)
                    }
                    Node::Do(Verb::TransferCounters {
                        to,
                        amount,
                        counter: CounterSelection::Named(_),
                        ..
                    }) => *to == pool && *amount == share,
                    _ => false,
                };
                if !places {
                    return kind("a division places each chosen member's share");
                }
                if !self.scan {
                    if !chooser.is_you() {
                        return unaudited("division needs its controller");
                    }
                    if !matches!(
                        among,
                        SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            ..
                        }
                    ) {
                        return unaudited("division among permanents");
                    }
                    if total.as_fixed().is_some_and(Quantity::is_negative) {
                        return kind("negative division total");
                    }
                    self.audit_verb_amount(total)?;
                }
                self.bind(*var, RefKind::Pool)?;
                self.permanent_choices.push((*var, among.clone(), false));
                let outer = self.division.replace(*var);
                let result = self.nested(body, true);
                self.division = outer;
                self.permanent_choices.pop();
                self.bound.pop();
                result
            }
            _ => unaudited("not a resolution choice"),
        }
    }
}

impl Domain {
    // CR 109.4, 608.2h: use the event appearance, never the successor
    // card, which can be in a graveyard or exile and have no controller.
    pub(super) fn event_controller(&self) -> bool {
        matches!(self, Self::Players {
            players: PlayerExpr::ControllerOf { object: Ref::EventObject { role } }
        } if *role != EventObjectRole::ZoneChangeSuccessor)
    }
}

impl Node {
    /// CR 118.12a, 608.2h: the single payer decides whether the fixed
    /// recipes are created. No recipe needs the binding after resolution.
    pub(in crate::kir) fn creates_after_controller_declines(&self) -> bool {
        matches!(self, Self::ForEach { var, over, body } if over.event_controller()
            && matches!(body.as_ref(), Self::UnlessPays {
                payer: PlayerExpr::Is { who: Ref::BoundVar { id } }, node, ..
            } if id == var && node.creates_chosen_recipes()))
    }

    /// CR 608.2d: the bound member and its action, for exactly one opponent.
    fn chosen_opponent_action(&self) -> Option<(u32, &Node)> {
        let Node::Choose {
            var,
            domain:
                ChoiceDomain::Players {
                    players,
                    minimum,
                    maximum,
                },
            body,
            ..
        } = self
        else {
            return None;
        };
        let Node::ForEach {
            var: member,
            over:
                Domain::Players {
                    players:
                        PlayerExpr::Is {
                            who: Ref::BoundVar { id },
                        },
                },
            body,
        } = body.as_ref()
        else {
            return None;
        };
        (var == id
            && players.is_opponents_of_you()
            && *minimum == Amount::fixed(1)
            && minimum == maximum)
            .then_some((*member, body))
    }

    /// CR 608.2d, 104.2a: a choice of exactly one opponent performs its body
    /// once. A body that only creates tokens from recipes the choice doesn't
    /// change ([`Self::creates_chosen_recipes`]), or only gives that player
    /// control (CR 611.2c: the saved effect names the player), has one
    /// durable address ([`Self::performed_once_at`]).
    pub(in crate::kir) fn acts_once_for_chosen_opponent(&self) -> bool {
        self.chosen_opponent_action()
            .is_some_and(|(member, action)| action.durable_for(member))
    }

    /// [`Self::acts_once_for_chosen_opponent`]: what is done for `member`.
    pub(super) fn durable_for(&self, member: u32) -> bool {
        self.creates_chosen_recipes()
            || matches!(self, Node::Do(Verb::Continuous(effect))
                if matches!(effect.changes.as_slice(),
                    [Change::Controller { player: PlayerExpr::Is { who: Ref::BoundVar { id } } }]
                        if *id == member))
    }

    /// CR 111.1, 608.2h: one token creation, or a sequence of only those,
    /// whose counts and characteristics read nothing but printed numbers and
    /// the announced X (CR 107.3). A player bound around it is read only as
    /// who creates the tokens. The fields are listed in full, so a new one
    /// that could read that player must be considered here.
    pub(super) fn creates_chosen_recipes(&self) -> bool {
        let unbound = |amount: &Amount| amount.as_fixed().is_some() || amount.is_announced_x();
        let recipe = |part: &TokenPart| {
            let TokenPart { count, token } = part;
            let TokenSpec::Recipe(TokenRecipe {
                name: _,
                legendary: _,
                snow: _,
                kind: _,
                additional_types: _,
                subtypes: _,
                all_creature_types: _,
                colors: _,
                power,
                toughness,
                abilities: _,
                labels: _,
                // Its characteristics are fixed (`TokenRecipe::validate`).
                back: _,
            }) = token
            else {
                return false;
            };
            unbound(count) && [power, toughness].into_iter().flatten().all(unbound)
        };
        match self {
            Node::Do(Verb::CreateTokens {
                controller: _,
                parts,
                tapped: _,
                attacking: None,
                counters,
            }) => parts.iter().all(recipe) && counters.iter().all(|entry| unbound(&entry.amount)),
            Node::Seq(steps) => {
                !steps.is_empty()
                    && steps
                        .iter()
                        .all(|step| matches!(step, Node::Do(_)) && step.creates_chosen_recipes())
            }
            _ => false,
        }
    }

    /// The pool to be divided, including when its separator is a chosen opponent.
    pub fn pile_source(&self) -> Option<u32> {
        let action = self
            .chosen_opponent_action()
            .map_or(self, |(_, action)| action);
        action.pile_partition().map(|(pool, _)| pool)
    }

    /// CR 700.3a,c,d: the entire revealed set and the subset chosen in place.
    pub fn pile_partition(&self) -> Option<(u32, u32)> {
        let Node::Choose {
            var,
            domain:
                ChoiceDomain::Objects {
                    set:
                        SetExpr::Revealed {
                            var: pool,
                            filter,
                            except: None,
                        },
                    minimum,
                    ..
                },
            body,
            ..
        } = self
        else {
            return None;
        };
        let disposition = body
            .chosen_opponent_action()
            .map_or(&**body, |(_, action)| action);
        let pair = (*pool, *var);
        (filter.is_empty() && *minimum == Amount::fixed(0) && disposition.pile_pair() == Some(pair))
            .then_some(pair)
    }

    /// CR 700.3a: exchange which group goes to hand, always moving the
    /// complement to the graveyard second (CR 608.2c,f).
    pub fn pile_pair(&self) -> Option<(u32, u32)> {
        let Node::Choose {
            domain: ChoiceDomain::Instructions { options },
            ..
        } = self
        else {
            return None;
        };
        let [Node::Seq(first), Node::Seq(second)] = options.as_slice() else {
            return None;
        };
        let group = |node: &Node, destination| {
            let Verb::Move {
                what:
                    SetExpr::Revealed {
                        var,
                        filter,
                        except,
                    },
                to,
            } = node.verb()?
            else {
                return None;
            };
            (filter.is_empty() && *to == destination).then_some((*var, *except))
        };
        let moves = |steps: &[Node]| {
            let [hand, grave] = steps else { return None };
            Some((
                group(hand, Destination::OwnerHand)?,
                group(grave, Destination::OwnerGraveyard)?,
            ))
        };
        let (a @ (subset, None), b @ (pool, Some(except))) = moves(first)? else {
            return None;
        };
        (subset == except && moves(second)? == (b, a)).then_some((pool, subset))
    }
}

impl Walk<'_, '_> {
    fn audit_choice(from: &SetExpr, minimum: &Amount, maximum: &Amount) -> Result<(), KirError> {
        if let (Some(min), Some(max)) = (minimum.as_fixed(), maximum.as_fixed())
            && min > max
        {
            return kind("reversed choice bounds");
        }
        // CR 608.2d, 609.3, 800.4a: one pick of exactly or up to N.
        // Core caps both bounds at the available candidates.
        if matches!(
            from,
            SetExpr::Revealed { .. }
                | SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    ..
                }
                | SetExpr::LiveResult {
                    zone: ResultZone::MillDestination,
                    ..
                }
        ) && let (Some(min), Some(_)) = (minimum.as_fixed(), maximum.as_fixed())
            && (*min == Quantity::zero() || minimum == maximum)
        {
            return Ok(());
        }
        if !matches!(
            from,
            SetExpr::Matching { .. }
                | SetExpr::LiveResult { .. }
                | SetExpr::Union { .. }
                | SetExpr::DamageSources { .. }
                | SetExpr::Targets { .. }
        ) {
            return unaudited("choice needs a current public object set");
        }
        // CR 608.2d: choose one member, or as many as remain if none do.
        if matches!(
            from,
            SetExpr::LiveResult {
                zone: ResultZone::Battlefield,
                ..
            } | SetExpr::DamageSources { .. }
        ) && minimum == maximum
            && minimum.as_fixed() == Some(&Quantity::from(1))
        {
            return Ok(());
        }
        // CR 608.2d, 701.56a, 800.4a: "any number" stays satisfiable as members leave.
        if matches!(
            from,
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            } | SetExpr::Union { .. }
                | SetExpr::Targets { .. }
        ) && minimum.as_fixed() == Some(&Quantity::zero())
            && matches!(maximum, Amount::Count { set } if set == from)
        {
            return Ok(());
        }
        // CR 800.4a/g: an interactive choice stores candidates and a chooser
        // across concessions. Core cannot replace a departed chooser or
        // refresh candidates. These bounds force the empty or entire set.
        if minimum == maximum
            && (minimum.as_fixed() == Some(&Quantity::zero())
                || matches!(minimum, Amount::Count { set } if set == from))
        {
            return Ok(());
        }
        unaudited("choice can suspend with stale candidates")
    }

    /// CR 608.2d, 400.2: a random pick takes a fixed number of objects,
    /// as many as possible, from a public set: the battlefield or the
    /// controller's graveyard. Nothing publishes which objects a pick
    /// took, so a pick from a hidden zone is rejected rather than left
    /// unpublished.
    fn audit_random_pick(
        &self,
        set: &SetExpr,
        minimum: &Amount,
        maximum: &Amount,
    ) -> Result<(), KirError> {
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.bound_filter(
                &ZoneExpr::Battlefield,
                &self.without_source_exclusion(filter)?,
            )?,
            SetExpr::Matching {
                zone: zone @ ZoneExpr::Graveyard { of },
                filter,
            } if of.is_you() => self.bound_filter(zone, filter)?,
            SetExpr::Matching {
                zone: ZoneExpr::Hand { .. } | ZoneExpr::Library { .. } | ZoneExpr::Exile,
                ..
            } => return unaudited("random pick from a hidden zone"),
            _ => return unaudited("random pick set"),
        }
        if minimum != maximum
            || !minimum
                .as_fixed()
                .is_some_and(|count| *count >= Quantity::from(1))
        {
            return unaudited("random pick needs a fixed count");
        }
        Ok(())
    }
}
