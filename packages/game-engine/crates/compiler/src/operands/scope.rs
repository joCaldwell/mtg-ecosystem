use super::*;
use crate::resolution::vocabulary::Past as Left;
use mtg_contracts::kir::{EventAct, Past};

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
    members: u32,
    /// The one act each alternative describes.
    act: Option<EventAct>,
    /// CR 603.10a: the objects that are gone.
    departed: u32,
    spell: bool,
    /// CR 603.12: the event is the payment a created trigger is for.
    paid: bool,
    damaged: bool,
    defender: bool,
    /// CR 400.3: every permanent the event sees die is a card you own.
    your_dead: bool,
    source_card: bool,
    /// CR 607.2d: the answer whose color the event's mana has.
    chosen_mana: Option<Ref>,
    amount: bool,
    incoming: bool,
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
        let mut members = 0;
        let mut departed = 0;
        for role in kir::EventObjectRole::ALL {
            let bit = 1 << role as u32;
            if pattern.supplies_members(role) {
                members |= bit;
            }
            if pattern.departs(role) {
                departed |= bit;
            }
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
            members,
            act: (pattern.happenings().next())
                .map(|first| first.act)
                .filter(|act| pattern.all(|one| one.act == *act)),
            departed,
            spell: pattern.names_spell(kir::EventObjectRole::Subject),
            paid: false,
            damaged: pattern.names_damaged(),
            defender: pattern.names_defender(),
            your_dead: pattern.all(|one| {
                let yours = kir::Atom::OwnedBy {
                    player: PlayerExpr::you(Context::Triggered),
                };
                one.act == EventAct::Dies
                    && one.together.is_none()
                    && one.thing().0.contains(&yours)
            }),
            source_card: pattern.puts_source_card(),
            chosen_mana: pattern.produces_chosen(),
            amount: pattern.supplies_amount(kir::EventAmountRole::Occurrence),
            incoming: pattern.supplies_amount(kir::EventAmountRole::Incoming),
        }
    }

    pub(crate) fn supplies_amount(self, role: kir::EventAmountRole) -> bool {
        match role {
            kir::EventAmountRole::Occurrence => self.amount,
            kir::EventAmountRole::Incoming => self.incoming,
        }
    }

    pub(crate) fn supplies_object(self, role: kir::EventObjectRole) -> bool {
        self.objects & (1 << role as u32) != 0
    }

    pub(crate) fn of_payment(self) -> Self {
        Self { paid: true, ..self }
    }

    /// Whether what the account names `label` is an object of this event, and
    /// not of the event of the ability that created this one.
    pub(crate) fn owns(self, label: &str) -> bool {
        let own = !self.paid || label == crate::resolution::PAID;
        own && crate::resolution::object_role(label).is_some_and(|role| self.supplies_object(role))
    }

    /// Whether each alternative is this act.
    pub(crate) fn is(self, act: EventAct) -> bool {
        self.act == Some(act)
    }

    /// CR 603.10a: whether the object is gone from the battlefield.
    pub(crate) fn departs(self, role: kir::EventObjectRole) -> bool {
        self.departed & (1 << role as u32) != 0
    }

    /// CR 601.2, 707.10: whether the object is a spell.
    pub(crate) fn names_spell(self, role: kir::EventObjectRole) -> bool {
        self.spell && role == kir::EventObjectRole::Subject
    }

    /// CR 603.6a: whether the object entered the battlefield.
    pub(crate) fn enters(self) -> bool {
        self.is(EventAct::Enters) || self.is(EventAct::IsCreated)
    }

    /// CR 120.3: the player dealt damage.
    pub(crate) fn damaged_player(self) -> Option<PlayerExpr> {
        (self.damaged).then(|| PlayerExpr::event(kir::EventPlayerRole::Other))
    }

    /// CR 508.5: whether the other player is the defending one.
    pub(crate) fn names_defender(self) -> bool {
        self.defender
    }

    /// CR 120.1: what dealt the damage, and the permanent dealt it.
    pub(crate) fn damage_roles(
        self,
    ) -> (Option<kir::EventObjectRole>, Option<kir::EventObjectRole>) {
        use kir::EventObjectRole::{Other, Subject};
        match self.act {
            Some(EventAct::DealsDamage | EventAct::DamagePrevented) => (Some(Subject), Some(Other)),
            Some(EventAct::IsDealtDamage) => (None, Some(Subject)),
            _ => (None, None),
        }
    }

    /// The one object the event is about, for "with lesser power". What deals
    /// damage is evidence for explicit references only.
    pub(crate) fn subject(self) -> Option<kir::EventObjectRole> {
        let role = kir::EventObjectRole::Subject;
        (self.supplies_object(role) && !self.is(EventAct::DealsDamage)).then_some(role)
    }

    pub(crate) fn supplies_members(self, role: kir::EventObjectRole) -> bool {
        self.members & (1 << role as u32) != 0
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

    pub(crate) fn chosen_mana(self) -> Option<Ref> {
        self.chosen_mana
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

/// What a choice's answer gives the words after it.
#[derive(Clone, PartialEq)]
pub(crate) enum Named {
    /// CR 607.2d, 608.2c-d: one value, read by "the chosen type" or "the
    /// chosen color".
    Value(kir::ValueKind),
    /// CR 706.2: a rolled die's result, read by "the result".
    Die,
    /// CR 701.38a-b: a finished vote between these words, read by "for each
    /// <word> vote" and "if <word> gets more votes".
    Votes(Vec<String>),
    /// CR 608.2c-d: objects chosen or picked at random.
    Objects(ChosenObjects),
    /// CR 607.2d: one player.
    Player,
    /// CR 608.2d: one of these words, read by "each friend".
    Word(Vec<String>),
}

impl Named {
    /// What one answer from `domain` gives.
    fn answer_of(domain: &kir::ChoiceDomain) -> Option<Self> {
        match domain.answer()? {
            kir::RefKind::Value(kind) => Some(Self::Value(kind)),
            kir::RefKind::Player => Some(Self::Player),
            kir::RefKind::Word => Some(Self::Word(domain.words()?.to_vec())),
            _ => None,
        }
    }
}

/// What the steps after a choice of objects can name.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct ChosenObjects {
    /// The objects the choice was made among: "the rest" is this set without
    /// the chosen ones. `None` when no such set is named.
    pub(crate) rest: Option<SetExpr>,
    /// Exactly one object is chosen, or none, so one mention names it.
    pub(crate) single: bool,
    /// CR 700.3: the chosen objects are one of two piles.
    pub(crate) pile: bool,
    /// Whose permanents the pool is, when not every player had a choice.
    pub(crate) whose: Option<PlayerExpr>,
    /// The archive path of the choice, by which the block account names
    /// the chosen objects ("those creatures", "that card").
    pub(crate) step: Option<String>,
    /// The name of the step of the choice's body that put counters on the
    /// chosen objects, read by "that had counters put on it this way".
    pub(crate) placed: Option<u32>,
}

impl ChosenObjects {
    /// Whether the choice, or the objects it prints, is at `path`.
    fn at(&self, path: &str) -> bool {
        self.step.as_deref() == Some(path.strip_suffix("/what").unwrap_or(path))
    }
}

struct OpenChoice {
    of: kir::Answered,
    named: Named,
    /// CR 101.4: each player answered, so words read the answer of one.
    each: bool,
    read: bool,
}

thread_local! {
    /// CR 607.2d, 608.2c-d: the choices whose answers the words being lowered
    /// can read, the nearest last: first what the card's own permanent keeps,
    /// then each choice of the resolution around those words.
    static OPEN_CHOICES: std::cell::RefCell<Vec<OpenChoice>> = const { std::cell::RefCell::new(vec![]) };
    /// The player whose own instruction is being lowered ("the type they chose").
    static MEMBER: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// Lowers words of the instruction that `member` of a player group performs.
pub(crate) fn as_member<T>(member: u32, lower: impl FnOnce() -> T) -> T {
    let outer = MEMBER.replace(Some(member));
    let result = lower();
    MEMBER.set(outer);
    result
}

/// Closes the choices opened with it when their readers end.
pub(crate) struct ChoiceScope {
    from: usize,
}

impl ChoiceScope {
    fn open(choices: impl IntoIterator<Item = (kir::Answered, Named)>, each: bool) -> Self {
        OPEN_CHOICES.with_borrow_mut(|open| {
            let from = open.len();
            open.extend(choices.into_iter().map(|(of, named)| OpenChoice {
                of,
                named,
                each,
                read: false,
            }));
            Self { from }
        })
    }

    /// Some words read an answer of the choices opened with it.
    pub(crate) fn read(&self) -> bool {
        OPEN_CHOICES.with_borrow(|open| open[self.from..].iter().any(|choice| choice.read))
    }
}

impl Drop for ChoiceScope {
    fn drop(&mut self) {
        OPEN_CHOICES.with_borrow_mut(|open| open.truncate(self.from));
    }
}

/// Offers what a resolution choice binds as `var` to the steps lowered while
/// the returned scope lives.
pub(crate) fn open_choice(var: u32, named: Named, each: bool) -> ChoiceScope {
    ChoiceScope::open([(kir::Answered::Var { id: var }, named)], each)
}

/// Offers the value `node` binds to the conditions of the steps after it,
/// which are lowered after them all.
pub(crate) fn open_value(node: &kir::Node) -> Option<ChoiceScope> {
    let kir::Node::Choose {
        var,
        chooser,
        domain,
        body,
        keep: None,
    } = node
    else {
        return None;
    };
    let named = Named::answer_of(domain).filter(|named| matches!(named, Named::Value(_)))?;
    let each = matches!(chooser, kir::ChoiceBy::Each { .. });
    (**body == kir::Node::Seq(vec![])).then(|| open_choice(*var, named, each))
}

/// CR 607.2d: offers the answers a card's permanent keeps, one for each of
/// `domains`, to the card's own abilities. Its place there is its link.
pub(crate) fn open_kept(domains: &[kir::ChoiceDomain]) -> ChoiceScope {
    ChoiceScope::open(
        (0..)
            .zip(domains.iter().filter_map(Named::answer_of))
            .map(|(link, named)| (kir::Answered::Kept { link }, named)),
        false,
    )
}

/// The link of the one kept choice whose answer is of the kind `domain` gives;
/// none when two could be meant.
pub(crate) fn kept_link(domain: &kir::ChoiceDomain) -> Option<u32> {
    let named = Named::answer_of(domain)?;
    OPEN_CHOICES.with_borrow(|open| {
        let mut links = (open.iter())
            .filter(|choice| choice.named == named)
            .filter_map(|choice| match choice.of {
                kir::Answered::Kept { link } => Some(link),
                kir::Answered::Var { .. } => None,
            });
        links.next().filter(|_| links.next().is_none())
    })
}

/// What a permanent of the card keeps, by link.
pub(crate) fn kept_links() -> kir::Links {
    OPEN_CHOICES.with_borrow(|open| {
        kir::Links::listed(
            (open.iter()).filter_map(|choice| match (choice.of, &choice.named) {
                (kir::Answered::Kept { .. }, Named::Value(kind)) => {
                    Some(kir::RefKind::Value(*kind))
                }
                (kir::Answered::Kept { .. }, Named::Player) => Some(kir::RefKind::Player),
                (kir::Answered::Kept { .. }, Named::Word(_)) => Some(kir::RefKind::Word),
                _ => None,
            }),
        )
    })
}

/// The link of the one player the permanent keeps, whom a cost reveals.
pub(crate) fn kept_player_link() -> Option<u32> {
    kept_link(&kir::ChoiceDomain::player(PlayerExpr::EachPlayer))
}

/// The link after those of every kept choice whose answer words can name.
pub(crate) fn next_link() -> u32 {
    let kept = |choice: &&OpenChoice| matches!(choice.of, kir::Answered::Kept { .. });
    let count = OPEN_CHOICES.with_borrow(|open| open.iter().filter(kept).count());
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// The nearest open choice that names what `wanted` accepts, marked read.
fn read_choice(wanted: impl Fn(&kir::Answered, &Named) -> bool) -> Option<(Ref, Named)> {
    OPEN_CHOICES.with_borrow_mut(|open| {
        let choice = (open.iter_mut().rev()).find(|choice| wanted(&choice.of, &choice.named))?;
        let by = match choice.each {
            true => Some(kir::By::Var { id: MEMBER.get()? }),
            false => None,
        };
        choice.read = true;
        let of = choice.of;
        Some((Ref::Answer { of, by }, choice.named.clone()))
    })
}

fn read_objects() -> Option<(u32, ChosenObjects)> {
    match read_choice(|_, named| matches!(named, Named::Objects(_)))? {
        (of, Named::Objects(objects)) => Some((of.answer_var()?, objects)),
        _ => None,
    }
}

/// The nearest open choice of objects, unread.
fn open_objects<T>(ask: impl Fn(&ChosenObjects) -> T) -> Option<T> {
    OPEN_CHOICES.with_borrow(|open| {
        (open.iter().rev()).find_map(|choice| match &choice.named {
            Named::Objects(objects) => Some(ask(objects)),
            _ => None,
        })
    })
}

fn any_type(kind: kir::ValueKind) -> bool {
    use kir::ValueKind as Kind;
    matches!(kind, Kind::CreatureType | Kind::LandType | Kind::CardType)
}

/// CR 607.2d, 608.2c-d: the answer that is of a kind `wanted` accepts: the
/// resolution choice's around these words, or else the one the source keeps.
/// Words that are read once the resolution has ended (`lasting`) can name only
/// what is kept, and nothing while a resolution's own answer could be meant.
fn read_value(
    lasting: bool,
    wanted: impl Fn(kir::ValueKind) -> bool,
) -> Option<(Ref, kir::ValueKind)> {
    if lasting && resolution_names_value() {
        return None;
    }
    let (of, named) = read_choice(|_, named| matches!(named, &Named::Value(kind) if wanted(kind)))?;
    let Named::Value(kind) = named else {
        return None;
    };
    // CR 113.10: a quoted ability can't read a choice its giver kept.
    if crate::references::in_quoted() && of.answer_var().is_none() {
        return None;
    }
    Some((of, kind))
}

/// CR 205.3, 607.2d, 608.2c-d: what `filter` says of a chosen value ("of the
/// chosen type", "that isn't of the chosen type", "of the color of your
/// choice", "with mana value of the chosen quality"), read as [`read_value`]
/// does, and "with odd power".
pub(crate) fn chosen_terms(
    filter: &ast::ObjectFilter,
    lasting: bool,
) -> Result<Vec<Atom>, Failure> {
    use ast::ObjectFilterValueOfChoiceCategory as Category;
    let read = |field: &str, negated, wanted: &dyn Fn(kir::ValueKind) -> bool| {
        read_value(lasting, wanted)
            .map(|(of, what)| Atom::Chosen { what, of, negated })
            .ok_or_else(|| operand("describe", field))
    };
    let color = |value| value == kir::ValueKind::Colors;
    let mut atoms = vec![];
    let (is, isnt) = (&filter.chosen_type, &filter.not_chosen_type);
    for (field, given, negated) in [
        (
            "chosen_type",
            is.as_ref().map(|chosen| chosen.kind.is_some()),
            false,
        ),
        (
            "not_chosen_type",
            isnt.as_ref().map(|chosen| chosen.kind.is_some()),
            true,
        ),
    ] {
        match given {
            None => {}
            Some(true) => return Err(operand("describe", format!("{field}:kind"))),
            Some(false) => atoms.push(read(field, negated, &any_type)?),
        }
    }
    if filter.chosen_color.is_some() {
        atoms.push(read("chosen_color", false, &color)?);
    }
    if filter.chosen_name.is_some() {
        let name = |value| value == kir::ValueKind::CardName;
        atoms.push(read("chosen_name", false, &name)?);
    }
    if let Some(choice) = &filter.value_of_choice {
        atoms.push(match choice.category {
            Category::Color => read("value_of_choice", false, &color)?,
            Category::CreatureType => read("value_of_choice", false, &|value| {
                value == kir::ValueKind::CreatureType
            })?,
        });
    }
    if let Some(parity) = &filter.parity {
        let is = match &*parity.parity {
            ast::ObjectFilterParityParity::Odd => kir::Parity::Odd,
            ast::ObjectFilterParityParity::Even => kir::Parity::Even,
            ast::ObjectFilterParityParity::Choice(_) => kir::Parity::Chosen {
                of: (read_value(lasting, |value| value == kir::ValueKind::Parity))
                    .ok_or_else(|| operand("describe", "parity"))?
                    .0,
            },
        };
        let stat = match parity.property {
            ast::ObjectFilterParityProperty::Power => kir::Stat::Power,
            ast::ObjectFilterParityProperty::ManaValue => kir::Stat::ManaValue,
        };
        atoms.push(Atom::Parity { stat, is });
    }
    Ok(atoms)
}

/// CR 107.1, 607.2d, 608.2c-d: "the chosen number", read as [`read_value`]
/// does.
pub(crate) fn chosen_number(lasting: bool) -> Option<Amount> {
    let (of, _) = read_value(lasting, |kind| kind == kir::ValueKind::Number)?;
    Some(Amount::Var { of })
}

/// CR 105.4, 607.2d, 608.2c-d: the answer "the chosen color" names, read as
/// [`read_value`] does.
pub(crate) fn chosen_color(lasting: bool) -> Option<Ref> {
    read_value(lasting, |kind| kind == kir::ValueKind::Colors).map(|(of, _)| of)
}

/// CR 205.1a, 607.2d, 608.2c-d: the creature or land type "the chosen type"
/// names, read as [`read_value`] does.
pub(crate) fn chosen_subtype(lasting: bool) -> Option<(Ref, kir::ValueKind)> {
    use kir::ValueKind::{CreatureType, LandType};
    read_value(lasting, |kind| matches!(kind, CreatureType | LandType))
}

/// CR 205.2a, 607.2d, 608.2c-d: "the card type of your choice" or "the
/// chosen card type", as the quality it names.
pub(crate) fn chosen_card_type(lasting: bool) -> Option<kir::Pred> {
    let (of, what) = read_value(lasting, |kind| kind == kir::ValueKind::CardType)?;
    Some(kir::Pred(vec![Atom::Chosen {
        what,
        of,
        negated: false,
    }]))
}

/// CR 607.2d: the player whom "the chosen player" names. Words that are read
/// once the resolution has ended (`lasting`) can name only the player the
/// source keeps.
pub(crate) fn chosen_player(who: &ast::PlayerRef, lasting: bool) -> Option<PlayerExpr> {
    matches!(who, ast::PlayerRef::ChosenPlayer(_)).then(|| the_chosen_player(lasting))?
}

/// [`chosen_player`] by words that are no player reference.
pub(crate) fn the_chosen_player(lasting: bool) -> Option<PlayerExpr> {
    let (of, _) = read_choice(|of, named| {
        *named == Named::Player && !(lasting && matches!(of, kir::Answered::Var { .. }))
    })?;
    Some(PlayerExpr::Is { who: of })
}

/// CR 607.2d: that `word` is what the card's one choice of a word got.
pub(crate) fn kept_word(word: &str) -> Option<kir::Cond> {
    let (of, _) = read_choice(|of, named| {
        matches!(named, Named::Word(_)) && matches!(of, kir::Answered::Kept { .. })
    })?;
    let word = word.to_owned();
    Some(kir::Cond::ChoseWord { of, word })
}

/// CR 608.2d: that the player bound to `member` was given `word`.
pub(crate) fn given_word(member: u32, word: &str) -> Option<kir::Cond> {
    // Only a word that was offered: another could never be true.
    let offered =
        |named: &Named| matches!(named, Named::Word(words) if words.iter().any(|w| w == word));
    let (of, _) = as_member(member, || read_choice(|_, named| offered(named)))?;
    let word = word.to_owned();
    Some(kir::Cond::ChoseWord { of, word })
}

/// Whether a resolution choice around these words names a type or a color.
fn resolution_names_value() -> bool {
    OPEN_CHOICES.with_borrow(|open| {
        open.iter().any(|choice| {
            matches!(choice.of, kir::Answered::Var { .. })
                && matches!(choice.named, Named::Value(_))
        })
    })
}

/// CR 706.2: "the result" of the die an enclosing roll binds.
pub(crate) fn read_die_result(result: &ast::AmountDiceResult) -> Result<Amount, Failure> {
    if result.measure != ast::AmountDiceResultMeasure::Result {
        return Err(operand(
            "amount",
            format!("dice-result:{}", result.measure.as_str()),
        ));
    }
    let Some(var) =
        read_choice(|_, named| matches!(named, Named::Die)).and_then(|(of, _)| of.answer_var())
    else {
        return Err(operand("amount", "dice-result:unbound"));
    };
    Ok(Amount::Var {
        of: Ref::BoundVar { id: var },
    })
}

/// CR 701.38a-b: the votes for `word` in the enclosing vote, marked read.
pub(crate) fn read_vote_count(word: &str) -> Result<Amount, Failure> {
    let Some((
        Ref::Answer {
            of: kir::Answered::Var { id: var },
            ..
        },
        Named::Votes(words),
    )) = read_choice(|_, named| matches!(named, Named::Votes(_)))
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
    let (var, _) = read_objects()?;
    without_chosen(SetExpr::battlefield(pool), var)
}

fn without_chosen(mut set: SetExpr, var: u32) -> Option<SetExpr> {
    match &mut set {
        SetExpr::Matching { filter, .. } => filter.0.push(Atom::IsNot {
            object: Ref::BoundVar { id: var },
        }),
        SetExpr::Past {
            of: Past::Shown { .. },
            ..
        } => set = set.without([SetExpr::shown(var, Pred::default())]),
        _ => return None,
    }
    Some(set)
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
    let (var, chosen) = read_objects()?;
    let mut pool = chosen.rest?;
    if let Some(player) = chosen.whose.filter(|_| !sacrificed)
        && let SetExpr::Matching { zone, filter } = &mut pool
    {
        filter.0.push(match zone {
            kir::ZoneExpr::Battlefield => Atom::ControlledBy { player },
            _ => Atom::OwnedBy { player },
        });
    }
    without_chosen(pool, var)
}

/// CR 608.2c: the objects the enclosing choice chose, when the block account
/// resolved `what` ("those creatures", "that card") to that choice.
pub(crate) fn chosen_objects(what: &ast::ObjectRef) -> Option<SetExpr> {
    if !names_chosen(what) {
        return None;
    }
    let (var, chosen) = read_objects()?;
    if (chosen.rest.as_ref()).is_some_and(|rest| rest.shown_cards().is_some()) {
        return Some(SetExpr::shown(var, Pred::default()));
    }
    Some(SetExpr::Pool {
        pool: Ref::BoundVar { id: var },
    })
}

/// Whether `what` names the open choice's pile.
pub(crate) fn is_pile(what: &ast::ObjectRef) -> bool {
    pile(what) && names_chosen(what)
}

/// The cards `what` names of a choice among revealed or graveyard cards, or
/// the pile (CR 700.3) it names, with the set the choice was made from.
pub(crate) fn chosen_cards_of(what: &ast::ObjectRef) -> Option<(SetExpr, SetExpr)> {
    let of = open_objects(|chosen| {
        let board = matches!(
            chosen.rest,
            Some(SetExpr::Matching {
                zone: kir::ZoneExpr::Battlefield,
                ..
            })
        );
        chosen.rest.clone().filter(|_| chosen.pile || !board)
    })??;
    let named = picked_rest(what, false).or_else(|| chosen_objects(what))?;
    Some((named, of))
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

/// CR 700.3: "that pile", or everything in it: "all creatures in the pile of
/// that player's choice" when only creatures were separated.
fn pile(what: &ast::ObjectRef) -> bool {
    match what {
        ast::ObjectRef::Variant(_) => true,
        ast::ObjectRef::All(all) => {
            matches!(
                all.filter.from_among.as_deref(),
                Some(ast::ObjectRef::Variant(_))
            ) && present_fields(&all.filter).len() == 2
        }
        _ => false,
    }
}

pub(crate) fn names_chosen(what: &ast::ObjectRef) -> bool {
    if pile(what) {
        return open_objects(|chosen| chosen.pile) == Some(true);
    }
    // CR 701.38b: the enclosing vote's "each [object] with the most votes".
    if let ast::ObjectRef::VoteLeaders(_) = what {
        return open_objects(|_| ()).is_some();
    }
    if let Some(choice) = group_filter(what).and_then(crate::references::chosen_this_way) {
        return (choice.objects())
            .is_some_and(|at| open_objects(|chosen| chosen.at(at)) == Some(true));
    }
    let what = each_of(what).unwrap_or(what);
    matches!(
        what,
        ast::ObjectRef::It(_)
            | ast::ObjectRef::That(_)
            | ast::ObjectRef::Them(_)
            | ast::ObjectRef::ChoiceResult(_)
            | ast::ObjectRef::Extremum(_)
    ) && crate::references::step_result(what).is_some_and(|result| {
        (result.objects()).is_some_and(|at| open_objects(|chosen| chosen.at(at)) == Some(true))
    })
}

/// CR 608.2d: the open choice is the one that breaks a tie for `step`.
pub(crate) fn tie_broken(step: &ast::Effect) -> bool {
    crate::references::step_path(step)
        .is_some_and(|at| open_objects(|chosen| chosen.at(&at)) == Some(true))
}

/// CR 608.2c: the open choice's own object, when the block account resolved a
/// mention of one object to that choice's step.
pub(crate) fn chosen_one(result: &Left) -> Option<Ref> {
    chosen_result(result, true)
}

/// The players whose own objects the open choice was made among.
pub(crate) fn choosers() -> Option<PlayerExpr> {
    open_objects(|chosen| chosen.whose.clone()).flatten()
}

/// The set the open choice of objects was made from.
pub(crate) fn chosen_from() -> Option<SetExpr> {
    open_objects(|chosen| chosen.rest.clone()).flatten()
}

/// CR 608.2c: what "other" leaves out after a choice: every chosen object.
pub(crate) fn chosen_result(result: &Left, single: bool) -> Option<Ref> {
    let named = result.objects().is_some_and(|at| {
        open_objects(|chosen| (chosen.single || !single) && chosen.at(at)) == Some(true)
    });
    let (id, _) = named.then(read_objects)??;
    Some(Ref::BoundVar { id })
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
        ast::ObjectRelationCountersPutCounter::CounterSpec(_)
    ) {
        return None;
    }
    let reject = || Some(Err(operand("filter", "relation:counters-put")));
    // The body's placement is on creatures, as the checker proves.
    if relation.period.is_some()
        || relation.who.is_some()
        || !matches!(
            &*relation.counter,
            ast::ObjectRelationCountersPutCounter::Any
        )
        || present_fields(filter) != ["types", "relation"]
        || filter.types.as_deref() != Some(&["creature".to_owned()])
    {
        return reject();
    }
    if open_objects(|chosen| chosen.placed.is_some()) != Some(true) {
        return reject();
    }
    let Some(id) = read_objects().and_then(|(_, chosen)| chosen.placed) else {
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
                && open_objects(|chosen| chosen.placed.is_some()) == Some(true))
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
        && open_objects(|chosen| chosen.rest.is_some()) == Some(true)
}
