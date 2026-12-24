use super::*;

/// What an ability's resolving instructions may refer back to besides their
/// own steps: the trigger's event roles (CR 603.2, 608.2h) and whether the
/// event object is the source itself (CR 201.5, 700.7).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Scope {
    pub(crate) event: EventRoles,
    pub(crate) event_is_source: bool,
    /// CR 603.7d: a delayed trigger created by a spell has that spell as its source.
    pub(crate) spell_source: bool,
    pub(crate) floor: Floor,
    /// CR 113.6m: the ability functions from its card's graveyard or hand.
    pub(crate) own_zone_source: bool,
    /// CR 107.3a, 602.2b: the activation's X is the number of counters its
    /// "Remove X counters" cost removed.
    pub(crate) counter_x: bool,
}

/// CR 603.2: the roles a trigger's lowered event pattern supplies to its
/// resolving instructions, in the kernel's vocabulary. They name what the
/// event carries, never what a pronoun names: the block account decides
/// that "that player" is the event's player, or the controller of its
/// object, and a lowerer reads the role here only to spell the account's
/// answer in KIR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct EventRoles {
    players: u32,
    objects: u32,
    battlefield_objects: u32,
    source_objects: u32,
    /// CR 400.3: every permanent the event sees die is a card you own.
    your_dead: bool,
    source_card: bool,
    /// CR 607.2d: the event's mana is of the color the source chose.
    source_chosen_mana: bool,
    amount: Option<kir::EventAmountRole>,
}

impl EventRoles {
    pub(crate) fn of(pattern: &kir::EventPattern) -> Self {
        let players = kir::EventPlayerRole::ALL
            .into_iter()
            .filter(|&role| pattern.supplies_player(role))
            .fold(0, |bits, role| bits | (1 << role as u32));
        let mut objects = 0;
        let mut battlefield_objects = 0;
        let mut source_objects = 0;
        for role in kir::EventObjectRole::ALL {
            let bit = 1 << role as u32;
            if pattern.supplies_battlefield_object(role) {
                battlefield_objects |= bit;
            }
            if pattern.supplies_object(role) {
                objects |= bit;
                if pattern
                    .alternatives()
                    .all(|leaf| leaf.object_role_predicate(role) == Some(&Pred::source()))
                {
                    source_objects |= bit;
                }
            }
        }
        Self {
            players,
            objects,
            battlefield_objects,
            source_objects,
            your_dead: pattern.alternatives().all(|leaf| {
                leaf.object_role_predicate(kir::EventObjectRole::Died)
                    .is_some_and(|object| {
                        object.0.contains(&kir::Atom::OwnedBy {
                            player: PlayerExpr::you(Context::Triggered),
                        })
                    })
            }),
            source_card: pattern.puts_source_card(),
            source_chosen_mana: pattern.produces_source_chosen(),
            amount: pattern
                .supplies_amount(kir::EventAmountRole::Occurrence)
                .then_some(kir::EventAmountRole::Occurrence),
        }
    }

    pub(crate) fn supplies_amount(self, role: kir::EventAmountRole) -> bool {
        self.amount == Some(role)
    }

    pub(crate) fn supplies_object(self, role: kir::EventObjectRole) -> bool {
        self.objects & (1 << role as u32) != 0
    }

    /// The one object the event is about, for "with lesser power".
    pub(crate) fn subject(self) -> Option<kir::EventObjectRole> {
        use kir::EventObjectRole as Role;
        [
            Role::Entered,
            Role::Died,
            Role::Sacrificed,
            Role::Attacked,
            Role::DealtDamage,
            Role::CastSpell,
        ]
        .into_iter()
        .find(|&role| self.supplies_object(role))
    }

    pub(crate) fn supplies_battlefield_object(self, role: kir::EventObjectRole) -> bool {
        self.battlefield_objects & (1 << role as u32) != 0
    }

    pub(crate) fn source_object(self, role: kir::EventObjectRole) -> bool {
        self.source_objects & (1 << role as u32) != 0
    }

    /// CR 113.6k: the event put the source card into the zone the ability
    /// triggers from.
    pub(crate) fn source_card(self) -> bool {
        self.source_card
    }

    pub(crate) fn your_dead(self) -> bool {
        self.your_dead
    }

    pub(crate) fn source_chosen_mana(self) -> bool {
        self.source_chosen_mana
    }

    pub(crate) fn has_source_object(self) -> bool {
        self.source_objects != 0
    }

    /// These roles and the players of `creator`, whom a trigger it creates
    /// may still mean.
    pub(crate) fn with_players_of(self, creator: Self) -> Self {
        Self {
            players: self.players | creator.players,
            ..self
        }
    }

    pub(crate) fn supplies(self, role: kir::EventPlayerRole) -> bool {
        self.players & (1 << role as u32) != 0
    }
}

/// CR 700.2, 700.2c: where one chosen mode's own targets and instructions
/// begin in a program that several chosen modes share. A pronoun in the
/// mode refers only to that mode's text, never an earlier mode's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Floor {
    pub(crate) targets: usize,
    pub(crate) instructions: usize,
}

/// What a resolution choice binds for the steps lowered after it.
#[derive(Clone)]
pub(crate) enum Chosen {
    /// CR 608.2c-d: a chosen type, read by "the chosen type".
    Type,
    /// CR 105.4, 608.2d: one chosen colour, read by "the chosen color".
    Color,
    /// CR 706.2: a rolled die's result, read by "the result".
    Die,
    /// CR 701.38a-b: a finished vote between these words, read by "for each
    /// <word> vote" and "if <word> gets more votes".
    Vote(Vec<String>),
    /// CR 608.2c-d: objects chosen or picked at random.
    Objects(ChosenObjects),
}

/// What the steps after a choice of objects can name.
#[derive(Clone, Default)]
pub(crate) struct ChosenObjects {
    /// The battlefield objects the choice was made among: "the rest" is
    /// this pool without the chosen ones. `None` when no such set is named.
    pub(crate) rest: Option<Pred>,
    /// Whose permanents the pool is, when not every player had a choice.
    pub(crate) whose: Option<PlayerExpr>,
    /// The archive path of the choice, by which the block account names
    /// the chosen objects ("those creatures", "that card").
    pub(crate) step: Option<String>,
    /// The name of the step of the choice's body that put counters on the
    /// chosen objects, read by "that had counters put on it this way".
    pub(crate) placed: Option<u32>,
}

thread_local! {
    /// CR 608.2c-d: the variable a resolution choice binds while the steps
    /// after it lower, what it binds, and whether one of them read it.
    static CHOSEN: std::cell::RefCell<Option<(u32, Chosen, bool)>> = const { std::cell::RefCell::new(None) };
}

/// Restores the enclosing chosen value when the choice's steps end.
pub(crate) struct ChosenValueScope {
    previous: Option<(u32, Chosen, bool)>,
}

impl ChosenValueScope {
    /// One of the choice's steps read the chosen value.
    pub(crate) fn read(&self) -> bool {
        CHOSEN.with_borrow(|chosen| chosen.as_ref().is_some_and(|(_, _, read)| *read))
    }
}

impl Drop for ChosenValueScope {
    fn drop(&mut self) {
        CHOSEN.set(self.previous.take());
    }
}

/// Offer `var`, what a resolution choice binds, to the steps lowered while
/// the returned scope lives.
pub(crate) fn bind_chosen(var: u32, chosen: Chosen) -> ChosenValueScope {
    ChosenValueScope {
        previous: CHOSEN.replace(Some((var, chosen, false))),
    }
}

/// The variable of the enclosing choice when it binds what `wanted`
/// accepts, marked read.
fn read_chosen(wanted: impl Fn(&Chosen) -> bool) -> Option<(u32, Chosen)> {
    CHOSEN.with_borrow_mut(|chosen| {
        let (var, kind, read) = chosen.as_mut().filter(|(_, kind, _)| wanted(kind))?;
        *read = true;
        Some((*var, kind.clone()))
    })
}

/// CR 608.2c-d: "the chosen type" names the value an enclosing resolution
/// choice binds; reading it marks it read.
pub(crate) fn read_chosen_value(chosen: &ast::ObjectFilterChosenType) -> Result<Atom, Failure> {
    chosen_type_atom(chosen.kind.is_some(), false, false)
}

/// CR 205.3, 607.2d, 608.2c-d: "of the chosen type" (or, `negated`, "that
/// isn't of the chosen type"). A resolution choice in scope binds it;
/// otherwise, at a site that reads its source's linked choice, it is that
/// choice, which a continuous effect reads while it applies.
pub(super) fn chosen_type_atom(
    kind: bool,
    negated: bool,
    source_choice: bool,
) -> Result<Atom, Failure> {
    let field = if negated {
        "not_chosen_type"
    } else {
        "chosen_type"
    };
    if kind {
        return Err(operand("filter", format!("{field}:kind")));
    }
    if source_choice {
        // A resolution's choice is gone once that resolution ends.
        if chosen_value_bound() {
            return Err(operand("filter", "chosen_type:resolution"));
        }
        if negated {
            return Err(operand("filter", field));
        }
        return Ok(Atom::SourceChosenCreatureType {});
    }
    let (var, _) =
        read_chosen(|kind| matches!(kind, Chosen::Type)).ok_or_else(|| operand("filter", field))?;
    Ok(Atom::ChosenValue { var, negated })
}

/// A resolution choice's type or colour is in scope, so "the chosen" one
/// is never its source's entry choice.
pub(crate) fn chosen_value_bound() -> bool {
    CHOSEN.with_borrow(|chosen| matches!(chosen, Some((_, Chosen::Type | Chosen::Color, _))))
}

/// CR 608.2d: the variable of the enclosing colour choice, marked read.
pub(crate) fn read_chosen_color() -> Option<u32> {
    read_chosen(|kind| matches!(kind, Chosen::Color)).map(|(var, _)| var)
}

/// CR 706.2: "the result" of the die an enclosing roll binds.
pub(crate) fn read_die_result(result: &ast::AmountDiceResult) -> Result<Amount, Failure> {
    if result.measure != ast::AmountDiceResultMeasure::Result {
        return Err(operand(
            "amount",
            format!("dice-result:{}", result.measure.as_str()),
        ));
    }
    let (var, _) = read_chosen(|kind| matches!(kind, Chosen::Die))
        .ok_or_else(|| operand("amount", "dice-result:unbound"))?;
    Ok(Amount::Var {
        of: Ref::BoundVar { id: var },
    })
}

/// CR 701.38a-b: the votes for `word` in the enclosing vote, marked read.
pub(crate) fn read_vote_count(word: &str) -> Result<Amount, Failure> {
    let Some((var, Chosen::Vote(words))) = read_chosen(|kind| matches!(kind, Chosen::Vote(_)))
    else {
        return Err(operand("amount", "vote-count:unbound"));
    };
    let word = words
        .iter()
        .position(|named| named == word)
        .ok_or_else(|| unsupported("effects.steps", "verb:vote:unknown_word"))?;
    Ok(Amount::Votes {
        var,
        word: u32::try_from(word).map_err(|_| operand("amount", "vote-count:word"))?,
    })
}

/// CR 608.2c: "all other [pool]" after a kept set ("sacrifices all other
/// nonland permanents they control", "sacrifices the rest" of a per-type
/// choice): `pool` without the kept objects. None when no pick is in scope.
pub(crate) fn kept_rest(pool: Pred) -> Option<SetExpr> {
    let (var, _) = read_chosen(|kind| matches!(kind, Chosen::Objects(_)))?;
    Some(without_chosen(pool, var))
}

fn without_chosen(mut pool: Pred, var: u32) -> SetExpr {
    pool.0.push(Atom::IsNot {
        object: Ref::BoundVar { id: var },
    });
    SetExpr::battlefield(pool)
}

/// CR 608.2c: "the rest" after a random pick or a choice of objects: the
/// battlefield objects its pool matches, without the picked ones. None when
/// no pick is in scope or `what` names another rest. A choice only some
/// players had is among their permanents, which `sacrificed` leaves to the
/// sacrificing player (CR 701.21a).
pub(crate) fn picked_rest(what: &ast::ObjectRef, sacrificed: bool) -> Option<SetExpr> {
    if !rest_of_pick(what) {
        return None;
    }
    let (var, Chosen::Objects(chosen)) = read_chosen(|kind| matches!(kind, Chosen::Objects(_)))?
    else {
        return None;
    };
    let mut pool = chosen.rest?;
    if let Some(player) = chosen.whose.filter(|_| !sacrificed) {
        pool.0.push(Atom::ControlledBy { player });
    }
    Some(without_chosen(pool, var))
}

/// CR 608.2c: the objects the enclosing choice chose, when the block account
/// resolved `what` ("those creatures", "that card") to that choice.
pub(crate) fn chosen_objects(what: &ast::ObjectRef) -> Option<SetExpr> {
    if !names_chosen(what) {
        return None;
    }
    let (var, _) = read_chosen(|kind| matches!(kind, Chosen::Objects(_)))?;
    Some(SetExpr::Pool {
        pool: Ref::BoundVar { id: var },
    })
}

/// CR 608.2c: "each of those creatures" names "those creatures", one by one.
pub(crate) fn each_of(what: &ast::ObjectRef) -> Option<&ast::ObjectRef> {
    match what {
        ast::ObjectRef::Each(each) if present_fields(&each.filter) == ["from_among"] => {
            each.filter.from_among.as_deref()
        }
        _ => None,
    }
}

pub(crate) fn names_chosen(what: &ast::ObjectRef) -> bool {
    use crate::resolution::vocabulary::StepResultRole;

    let what = each_of(what).unwrap_or(what);
    matches!(
        what,
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) | ast::ObjectRef::Them(_)
    ) && CHOSEN.with_borrow(|chosen| {
        let Some((
            _,
            Chosen::Objects(ChosenObjects {
                step: Some(step), ..
            }),
            _,
        )) = chosen
        else {
            return false;
        };
        crate::references::step_result(what)
            .is_some_and(|result| result.role == StepResultRole::Selection && result.step == *step)
    })
}

/// CR 608.2c: "each creature that had counters put on it this way": the
/// chosen objects that got a counter from the enclosing choice's own step.
/// `Err` when the choice has no such step.
pub(crate) fn counters_put_set(what: &ast::ObjectRef) -> Option<Result<SetExpr, Failure>> {
    let filter = match what {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        _ => return None,
    };
    let Some(ast::ObjectRelation::CountersPut(relation)) = filter.relation.as_deref() else {
        return None;
    };
    // A named kind belongs to a step before the choice, if any.
    if matches!(
        &*relation.counter,
        ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(_)
    ) {
        return None;
    }
    let reject = || Some(Err(operand("filter", "relation:counters-put")));
    // The body's placement is on creatures, as the checker proves.
    if relation.period.is_some()
        || relation.who.is_some()
        || !matches!(
            &*relation.counter,
            ast::ObjectFilterCounterConstraintsItemCounter::Any
        )
        || present_fields(filter) != ["types", "relation"]
        || filter.types.as_deref() != Some(&["creature".to_owned()])
    {
        return reject();
    }
    let Some((
        _,
        Chosen::Objects(ChosenObjects {
            placed: Some(id), ..
        }),
    )) = read_chosen(|kind| matches!(kind, Chosen::Objects(chosen) if chosen.placed.is_some()))
    else {
        return reject();
    };
    Some(Ok(SetExpr::kept(id)))
}

/// Whether `what` names what the enclosing choice of objects binds: the
/// chosen objects, the rest, or those its own step put counters on.
pub(crate) fn reads_chosen(what: &ast::ObjectRef) -> bool {
    names_chosen(what)
        || rest_of_pick(what)
        || matches!(what, ast::ObjectRef::Each(set)
            if matches!(set.filter.relation.as_deref(), Some(ast::ObjectRelation::CountersPut(_)))
                && CHOSEN.with_borrow(|chosen| matches!(chosen, Some((_, Chosen::Objects(chosen), _))
                    if chosen.placed.is_some())))
}

/// An "all"/"each" set operand, or one an enclosing choice binds.
pub(crate) fn is_set(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::All(_) | ast::ObjectRef::Each(_))
        || rest_of_pick(what)
        || names_chosen(what)
}

/// "The rest" while an enclosing choice or random pick binds its pool.
fn rest_of_pick(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::Rest(rest)
        if matches!(rest.as_ref(), ast::ObjectRefRest { of: None, exclude: None }))
        && CHOSEN.with_borrow(|chosen| {
            matches!(chosen, Some((_, Chosen::Objects(chosen), _)) if chosen.rest.is_some())
        })
}
