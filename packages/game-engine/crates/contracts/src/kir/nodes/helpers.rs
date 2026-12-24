//! Helper methods and pattern queries on control nodes and choice types.
use crate::kir::{
    Amount, Atom, Cmp, CounterKind, CounterPart, DamageTo, Destination, Domain, Edges,
    LibraryPlace, Past, PlayerExpr, Pred, Ref, RefKind, SetExpr, StepRole, TargetUse, TokenPart,
    Verb, ZoneExpr, distributes_object_actions, distributes_player_actions, target_slots,
    target_uses,
};
use crate::{CardKind, Color, HybridPayment, ManaCost, Quantity, SpellProgram};

use super::{
    CardTypeName, ChoiceBy, ChoiceDomain, Cond, ManaRequirement, Node, PaidX, PaidXValue,
    PickedValue, ReflexiveWhen, ResolutionCost, Take, TakeFrom, ValueDomain, ValueKind,
};

impl ManaRequirement {
    pub fn fixed_cost(&self) -> Option<ManaCost> {
        if !self.hybrid_mana.is_empty() {
            return None;
        }
        Some(self.of(self.generic.as_fixed()?.clone()))
    }

    /// The cost, with `generic` as its generic mana.
    pub fn of(&self, generic: Quantity) -> ManaCost {
        ManaCost {
            generic,
            colored: self.colored.clone(),
            parts: self.parts.clone(),
        }
    }

    /// CR 107.4e: the admitted hybrid has two distinct colors.
    pub fn hybrid_choices(&self) -> Option<&[HybridPayment]> {
        let [symbol] = self.hybrid_mana.as_slice() else {
            return None;
        };
        let [HybridPayment::Mana(a), HybridPayment::Mana(b)] = symbol.colors[..] else {
            return None;
        };
        (a != b && a != Color::C && b != Color::C).then_some(&symbol.colors[..])
    }
}

impl From<ManaCost> for ManaRequirement {
    fn from(cost: ManaCost) -> Self {
        Self {
            generic: Amount::Fixed {
                value: cost.generic,
            },
            colored: cost.colored,
            parts: cost.parts,
            hybrid_mana: vec![],
            contains_x: false,
        }
    }
}

impl ResolutionCost {
    pub fn mana(cost: impl Into<ManaRequirement>) -> Self {
        Self::Mana { cost: cost.into() }
    }
}

impl ChoiceBy {
    pub fn decision(player: PlayerExpr) -> Self {
        Self::Decision {
            player,
            secret: false,
        }
    }

    /// The same choice, made in secret.
    pub fn secretly(mut self) -> Self {
        if let Self::Decision { secret, .. } | Self::Each { secret, .. } = &mut self {
            *secret = true;
        }
        self
    }

    pub fn is_secret(&self) -> bool {
        matches!(
            self,
            Self::Decision { secret: true, .. } | Self::Each { secret: true, .. }
        )
    }

    /// One question for each of `players`, answered by that player.
    pub fn each(member: u32, players: PlayerExpr) -> Self {
        Self::Each {
            member,
            players,
            decider: None,
            start: None,
            vote: false,
            secret: false,
        }
    }

    /// The one deciding player; a random outcome and a choice for each
    /// player have none.
    pub fn decider(&self) -> Option<&PlayerExpr> {
        match self {
            Self::Decision { player, .. } => Some(player),
            Self::Random { .. } | Self::Each { .. } => None,
        }
    }
}

impl ValueDomain {
    /// The kind a player names; a coin or a die is never named.
    pub fn kind(&self) -> Option<ValueKind> {
        match self {
            Self::CounterKind => Some(ValueKind::CounterKind),
            Self::CreatureType { .. } => Some(ValueKind::CreatureType),
            Self::LandType { .. } => Some(ValueKind::LandType),
            Self::Number { .. } => Some(ValueKind::Number),
            Self::Parity => Some(ValueKind::Parity),
            Self::CardType { .. } => Some(ValueKind::CardType),
            Self::Colors { .. } => Some(ValueKind::Colors),
            Self::CardName { .. } => Some(ValueKind::CardName),
            Self::Coin { .. } | Self::Die { .. } => None,
        }
    }
}

impl ValueDomain {
    pub fn any_creature_type() -> Self {
        Self::CreatureType {
            among: vec![],
            except: vec![],
        }
    }

    /// CR 305.6: one basic land type.
    pub fn basic_land_type() -> Self {
        Self::LandType {
            among: super::LandType::basic().collect(),
        }
    }

    /// Whether it lists each answer once and leaves one to name.
    pub fn offers(&self) -> bool {
        fn distinct<T: Ord>(list: &[T]) -> bool {
            list.iter().collect::<std::collections::BTreeSet<_>>().len() == list.len()
        }
        match self {
            Self::CreatureType { among, except } => {
                distinct(among)
                    && distinct(except)
                    && (among.is_empty() || except.is_empty() && among.len() > 1)
            }
            Self::LandType { among } => among.len() > 1 && distinct(among),
            Self::CardType { among } => among.len() > 1 && distinct(among),
            Self::Number { minimum, maximum } => maximum.is_none_or(|maximum| maximum > *minimum),
            // CR 105.4: one to five distinct colors.
            Self::Colors {
                minimum,
                maximum,
                except,
            } => {
                (1..=*maximum).contains(minimum)
                    && *maximum as usize + except.len() <= 5
                    && colors_within(except, 0, 4)
            }
            Self::CounterKind | Self::Parity | Self::CardName { .. } => true,
            Self::Coin { .. } | Self::Die { .. } => false,
        }
    }
}

impl CardTypeName {
    /// CR 205.2a: the card types a Commander object can have, in that
    /// rule's alphabetical order.
    pub const ALL: [Self; 9] = [
        Self::Artifact,
        Self::Battle,
        Self::Creature,
        Self::Enchantment,
        Self::Instant,
        Self::Kindred,
        Self::Land,
        Self::Planeswalker,
        Self::Sorcery,
    ];
    /// CR 110.4: the permanent types.
    pub const PERMANENT: [Self; 6] = [
        Self::Artifact,
        Self::Battle,
        Self::Creature,
        Self::Enchantment,
        Self::Land,
        Self::Planeswalker,
    ];

    /// The represented card type, if any admitted object can have it.
    pub fn card_kind(self) -> Option<CardKind> {
        Some(match self {
            Self::Artifact => CardKind::Artifact,
            Self::Creature => CardKind::Creature,
            Self::Enchantment => CardKind::Enchantment,
            Self::Instant => CardKind::Instant,
            Self::Land => CardKind::Land,
            Self::Planeswalker => CardKind::Planeswalker,
            Self::Sorcery => CardKind::Sorcery,
            Self::Kindred => CardKind::Kindred,
            Self::Battle => return None,
        })
    }

    pub fn index(self) -> u8 {
        self as u8
    }

    /// The printed name (CR 205.2a).
    pub fn name(self) -> &'static str {
        match self {
            Self::Artifact => "Artifact",
            Self::Battle => "Battle",
            Self::Creature => "Creature",
            Self::Enchantment => "Enchantment",
            Self::Instant => "Instant",
            Self::Kindred => "Kindred",
            Self::Land => "Land",
            Self::Planeswalker => "Planeswalker",
            Self::Sorcery => "Sorcery",
        }
    }
}

impl PickedValue {
    /// CR 205.2a, 205.3: the one predicate an object "of the chosen type"
    /// satisfies, whichever carrier holds the answer. A type no admitted
    /// object has matches nothing; several colors, a kind of counter or a
    /// word are no quality of an object. `negated` is the one predicate an
    /// object "that isn't of the chosen type" satisfies.
    pub fn atom(&self, negated: bool) -> Option<Atom> {
        if let Some(subtype) = self.subtype().map(str::to_owned) {
            return Some(if negated {
                Atom::NotSubtype { subtype }
            } else {
                Atom::Subtype { subtype }
            });
        }
        Some(match (self, negated) {
            (Self::Colors { colors }, _) if colors.len() == 1 => match negated {
                false => Atom::Color { color: colors[0] },
                true => Atom::NotColor { color: colors[0] },
            },
            (Self::CardName { name }, false) => Atom::Named { name: name.clone() },
            (Self::CardName { name }, true) => Atom::NotNamed { name: name.clone() },
            (Self::CardType { kind }, _) => match (kind.card_kind(), negated) {
                (Some(kind), false) => Atom::Type { kind },
                (Some(kind), true) => Atom::NotType { kind },
                (None, false) => Atom::AnyType { kinds: vec![] },
                // Nothing has a type no object can have, so every object
                // is not of it.
                (None, true) => Atom::AnyOf {
                    alternatives: vec![Pred::default()],
                },
            },
            _ => return None,
        })
    }

    /// CR 205.3: the subtype this names.
    pub fn subtype(&self) -> Option<&'static str> {
        match self {
            Self::CreatureType { kind } => Some(kind.name()),
            Self::LandType { kind } => Some(kind.name()),
            _ => None,
        }
    }

    /// What a reader of the answer finds.
    pub fn kind(&self) -> RefKind {
        RefKind::Value(match self {
            Self::CounterKind { .. } => ValueKind::CounterKind,
            Self::CreatureType { .. } => ValueKind::CreatureType,
            Self::LandType { .. } => ValueKind::LandType,
            Self::Number { .. } => ValueKind::Number,
            Self::Parity { .. } => ValueKind::Parity,
            Self::CardType { .. } => ValueKind::CardType,
            Self::Colors { .. } => ValueKind::Colors,
            Self::CardName { .. } => ValueKind::CardName,
            Self::Word { .. } => return RefKind::Word,
        })
    }

    /// CR 105.4: the one color this names.
    pub fn color(&self) -> Option<Color> {
        match self {
            Self::Colors { colors } => match colors[..] {
                [color] => Some(color),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether the answer is in `domain`.
    pub fn within(&self, domain: &ValueDomain) -> bool {
        match (self, domain) {
            (Self::CounterKind { counter }, ValueDomain::CounterKind) => {
                counter.admitted() || *counter == CounterKind::Loyalty
            }
            (Self::CreatureType { kind }, ValueDomain::CreatureType { among, except }) => {
                (among.is_empty() || among.contains(kind)) && !except.contains(kind)
            }
            (Self::Parity { .. }, ValueDomain::Parity) => true,
            // The game holds the names (`RulesTxn::may_name`).
            (Self::CardName { name }, ValueDomain::CardName { .. }) => !name.is_empty(),
            (Self::LandType { kind }, ValueDomain::LandType { among }) => among.contains(kind),
            (Self::Number { number }, ValueDomain::Number { minimum, maximum }) => {
                *number >= Quantity::from(i64::from(*minimum))
                    && maximum.is_none_or(|maximum| *number <= Quantity::from(i64::from(maximum)))
            }
            (Self::CardType { kind }, ValueDomain::CardType { among }) => among.contains(kind),
            (
                Self::Colors { colors },
                ValueDomain::Colors {
                    minimum,
                    maximum,
                    except,
                },
            ) => {
                colors_within(colors, *minimum, *maximum)
                    && !colors.iter().any(|color| except.contains(color))
            }
            _ => false,
        }
    }
}

/// CR 105.4: `colors` are between `minimum` and `maximum` distinct colors,
/// none of them colorless.
pub fn colors_within(colors: &[Color], minimum: u32, maximum: u32) -> bool {
    let count = colors.len() as u32;
    (minimum..=maximum).contains(&count)
        && colors
            .iter()
            .enumerate()
            .all(|(i, c)| *c != Color::C && !colors[..i].contains(c))
}

impl Take {
    /// The entry, and the creator's name of the step that saved it.
    pub fn kept(&self) -> Option<(u32, u32)> {
        match self.from {
            TakeFrom::Past { of } => Some((self.id, of.kept_id()?)),
            _ => None,
        }
    }
}

/// What [`Node::card_pick`] reads.
pub struct CardPick<'a> {
    pub player: &'a PlayerExpr,
    pub zone: &'a ZoneExpr,
    /// Whose hand, graveyard or part of the command zone it is.
    pub of: &'a PlayerExpr,
    pub filter: &'a Pred,
    pub minimum: &'a Amount,
    pub maximum: &'a Amount,
    /// Where the whole body moves the cards.
    pub to: Option<&'a Destination>,
}

impl CardPick<'_> {
    pub fn hidden(&self) -> bool {
        matches!(self.zone, ZoneExpr::Hand { .. })
    }

    /// CR 401.4: the player who picks also orders the cards, in one answer:
    /// the first card picked is the highest of them. The owner of another
    /// player's cards orders them once they are picked.
    pub fn ordered(&self) -> bool {
        self.of == self.player && self.to.is_some_and(Destination::orders)
    }

    /// Whether the cards go to the bottom of a library.
    pub fn beneath(&self) -> bool {
        matches!(
            self.to,
            Some(Destination::Library {
                at: LibraryPlace::Bottom,
                ..
            })
        )
    }
}

impl Node {
    /// CR 603.7c: what the trigger this node creates takes.
    pub fn takes(&self) -> &[Take] {
        match self {
            Self::Delayed { take, .. } | Self::Reflexive { take, .. } => take,
            _ => &[],
        }
    }

    /// CR 608.2c: whether a choice's instruction acts on what was not chosen
    /// ("the rest"), so that what was chosen is kept.
    pub fn keeps_chosen(&self) -> bool {
        self.rest_verb().is_some()
    }

    /// CR 608.2c: the verb of a choice's instruction that acts on the rest.
    pub fn rest_verb(&self) -> Option<&Verb> {
        let Self::Choose { var, body, .. } = self else {
            return None;
        };
        let unchosen = Atom::IsNot {
            object: Ref::BoundVar { id: *var },
        };
        body.try_walk(Edges::ALL, &mut |node| match node {
            Self::Do(
                verb @ (Verb::Destroy {
                    what: SetExpr::Matching { filter, .. },
                    ..
                }
                | Verb::Sacrifice {
                    what: SetExpr::Matching { filter, .. },
                    ..
                }
                | Verb::Move {
                    what: SetExpr::Matching { filter, .. },
                    ..
                }),
            ) if filter.0.contains(&unchosen) => Err(verb),
            _ => Ok(()),
        })
        .err()
    }

    /// CR 705.2: a called flip with no branches produces a numeric win indicator.
    pub fn called_choice(&self) -> bool {
        matches!(self.unnamed(), Self::Choose {
            chooser: ChoiceBy::Random { .. },
            domain: ChoiceDomain::Value { kind: ValueDomain::Coin { called: true } },
            body, ..
        } if matches!(body.as_ref(), Self::Seq(steps) if steps.is_empty()))
    }

    /// CR 608.2c, 705.2: each continuing pass consumed one independent win.
    /// Its zero-based terminal iteration is exactly the number of wins.
    pub fn repeated_flipper(&self) -> Option<&PlayerExpr> {
        let Self::Repeat {
            more: None,
            body,
            again:
                Cond::Compare {
                    left:
                        Amount::Var {
                            of:
                                Ref::Past {
                                    of: Past::Kept { id: read },
                                    role: StepRole::Amount,
                                    side: None,
                                },
                        },
                    cmp: Cmp::Exactly,
                    right,
                },
        } = self.unnamed()
        else {
            return None;
        };
        let Self::Seq(steps) = body.as_ref() else {
            return None;
        };
        let [Self::Keep { id, node: choice }] = steps.as_slice() else {
            return None;
        };
        match choice.as_ref() {
            Self::Choose {
                chooser: ChoiceBy::Random { player },
                ..
            } if id == read
                && right.as_fixed() == Some(&Quantity::from(1))
                && choice.called_choice() =>
            {
                Some(player)
            }
            _ => None,
        }
    }

    /// CR 608.2c, 608.2d: "each player may [act]" exposes only the players
    /// who said yes to later siblings ("for each player who does").
    pub fn projects_players(&self) -> bool {
        matches!(
            self.unnamed(),
            Self::Choose {
                chooser: ChoiceBy::Each { .. },
                domain: ChoiceDomain::Players { .. },
                ..
            }
        ) || self.done_by().is_some()
    }

    /// CR 608.2c, 701.30d: the address below this node of the player action
    /// it ends with, whose player "if you win" reads.
    pub fn done_by(&self) -> Option<Vec<u32>> {
        let mut below = vec![];
        let mut node = self;
        loop {
            node = match node.unnamed() {
                Self::Perform {
                    action: crate::kir::KeywordAction::WinClash,
                    ..
                } => return Some(below),
                Self::Choose {
                    domain: ChoiceDomain::Players { .. },
                    body,
                    ..
                }
                | Self::Inspect { body, .. }
                | Self::Optional { node: body, .. }
                | Self::If {
                    then: body,
                    otherwise: None,
                    ..
                } => {
                    below.push(0);
                    body
                }
                Self::Seq(steps) => {
                    below.push(u32::try_from(steps.len().checked_sub(1)?).ok()?);
                    steps.last()?
                }
                _ => return None,
            };
        }
    }

    /// CR 608.2c: these control steps expose only a number to later siblings.
    pub fn projects_number(&self) -> bool {
        self.called_choice() || self.repeated_flipper().is_some() || self.pays_any()
    }

    /// CR 107.3f, 608.2c: "may pay any amount of mana": a payment of nothing
    /// but the X its payer chooses, which only its number says anything
    /// about, or each player's in turn, whose number is their total.
    pub fn pays_any(&self) -> bool {
        match self.unnamed() {
            Self::IfPays {
                payment: ResolutionCost::Mana { cost },
                required: false,
                x:
                    Some(PaidX {
                        var,
                        value: PaidXValue::Chosen { maximum: None },
                    }),
                node,
                ..
            } => {
                cost.colored.is_empty()
                    && cost.parts.is_empty()
                    && cost.hybrid_mana.is_empty()
                    && cost.generic
                        == Amount::Var {
                            of: Ref::BoundVar { id: *var },
                        }
                    && matches!(&**node, Self::Seq(steps) if steps.is_empty())
            }
            Self::ForEach {
                var,
                over: Domain::Players { .. },
                body,
            } => {
                body.pays_any()
                    && matches!(&**body, Self::IfPays { payer: PlayerExpr::Is {
                        who: Ref::BoundVar { id },
                    }, .. } if id == var)
            }
            _ => false,
        }
    }

    /// CR 111.1, 603.7c: the unique creation by the controller in this
    /// action, including a single batch distributed over a player set.
    pub fn controller_creation(&self) -> Option<(&[u32], &[TokenPart])> {
        let path: &[u32] = match self.unnamed() {
            Self::Do(_) => &[],
            _ if self.distributes_selection() => &[0, 0],
            Self::ForEach {
                over: Domain::Players { .. },
                body,
                ..
            } if matches!(**body, Self::Seq(_)) => &[0, 0],
            Self::ForEach {
                var,
                over: Domain::Objects { .. },
                body,
            } if distributes_object_actions(*var, body) => &[0],
            _ if self.distributes_tokens() => &[0],
            Self::If {
                then: node,
                otherwise: None,
                ..
            }
            | Self::IfPays { node, .. }
            | Self::Optional { node, .. }
                if matches!(**node, Self::Do(_)) =>
            {
                &[0]
            }
            _ => return None,
        };
        match self.performed_once_at(path)?.verb()? {
            Verb::CreateTokens {
                controller, parts, ..
            } if controller.is_you() => Some((path, parts)),
            _ => None,
        }
    }

    /// CR 110.2a, 608.2f: the owner return, which moves every member of its
    /// set onto the battlefield in one event, each under its owner's
    /// control: its member variable and set. The one object-distributed
    /// action that may also be a step of a direct sequence (CR 608.2c).
    pub fn returned_to_owners(&self) -> Option<(u32, &SetExpr)> {
        match self.unnamed() {
            Self::ForEach {
                var,
                over: Domain::Objects { set },
                body,
            } if matches!(body.unnamed(), Self::Do(Verb::Move { .. }))
                && distributes_object_actions(*var, body) =>
            {
                Some((*var, set))
            }
            _ => None,
        }
    }

    /// The final action may create one independent resolution trigger.
    pub fn resolution_followup(&self) -> Option<&Self> {
        match self {
            Self::Delayed { .. } | Self::Reflexive { .. } => Some(self),
            Self::Seq(nodes) => nodes.last()?.resolution_followup(),
            Self::IfPays { .. } if let Some((_, _, trigger)) = self.reflexive_payment() => {
                trigger.resolution_followup()
            }
            _ => self.guarded_delay()?.resolution_followup(),
        }
    }

    /// CR 603.7, 603.12, 700.2: each text the trigger this node creates can
    /// have, one for every choice of its modes.
    pub fn created_programs(&self) -> impl Iterator<Item = &SpellProgram> {
        let text = match self {
            Self::Delayed { ability, .. } => Some((&ability.program, ability.modal.as_ref())),
            Self::Reflexive { program, modal, .. } => Some((&**program, modal.as_deref())),
            _ => None,
        };
        text.into_iter()
            .flat_map(|(program, modal)| crate::spell::modal_programs(program, modal))
    }

    /// CR 603.7a: the delayed trigger that is all a condition or payment
    /// guards ("If it was kicked, sacrifice it at the beginning of ...").
    pub fn guarded_delay(&self) -> Option<&Self> {
        match self.unnamed() {
            Self::If {
                then: node,
                otherwise: None,
                ..
            }
            | Self::IfPays { node, .. }
                if matches!(**node, Self::Delayed { .. }) =>
            {
                Some(node)
            }
            _ => None,
        }
    }

    /// CR 603.12: the final `IfPays` whose body is its reflexive trigger
    /// ("you may [pay]. When you do, ..."): its payer, payment and trigger.
    pub fn reflexive_payment(&self) -> Option<(&PlayerExpr, &ResolutionCost, &Self)> {
        match self {
            Self::IfPays {
                payer,
                payment,
                node,
                ..
            } if matches!(
                node.as_ref(),
                Self::Reflexive {
                    when: ReflexiveWhen::Paid,
                    ..
                }
            ) =>
            {
                Some((payer, payment, node))
            }
            Self::Seq(nodes) => nodes.last()?.reflexive_payment(),
            _ => None,
        }
    }

    /// CR 107.3f: a payment whose payer chooses its X as they start to pay.
    pub fn payer_chooses_x(&self) -> bool {
        matches!(
            self.unnamed(),
            Self::IfPays {
                x: Some(PaidX {
                    value: PaidXValue::Chosen { .. },
                    ..
                }),
                ..
            }
        )
    }

    /// CR 107.3f: a payment that asks for its number alone, where zero is
    /// not to pay.
    pub fn asks_amount(&self) -> bool {
        self.pays_any() || self.pays_times()
    }

    /// CR 107.3f: a payment made as many times as its payer chooses.
    pub fn pays_times(&self) -> bool {
        matches!(self.unnamed(), Self::IfPays { times: Some(_), .. })
    }

    /// CR 608.2e-f: a single token batch can follow another action in
    /// a sequence. Each player's quantity reads the same settled results.
    pub fn distributes_tokens(&self) -> bool {
        matches!(self.unnamed(), Self::ForEach { var, over: Domain::Players { .. }, body }
            if matches!(body.unnamed(), Self::Do(Verb::CreateTokens { .. }))
                && distributes_player_actions(*var, body))
    }

    /// CR 608.2d-f: a single choice binds the entire set distributed by its child.
    pub fn distributes_selection(&self) -> bool {
        matches!(self.unnamed(), Self::Choose { var, domain: ChoiceDomain::Players { .. }, body, .. }
            if body.distributes_tokens() && matches!(body.unnamed(), Self::ForEach {
                over: Domain::Players { players: PlayerExpr::Is { who: Ref::BoundVar { id } }, .. }, ..
            } if id == var))
    }

    /// This action on one target, said of pick `member` of the target's group.
    pub fn of_member(&self, target: u32, member: u32) -> Self {
        self.renamed(&|value| {
            let named = value.get("ref").is_some_and(|name| name == "target")
                && value.get("slot").is_some_and(|slot| *slot == target);
            if named {
                value["member"] = member.into();
            }
        })
    }

    /// This action on one target, done once to every pick of the target's
    /// group. `None` when it also reads that one target for itself.
    pub fn over_group(&self, target: u32) -> Option<Self> {
        let json = |value| serde_json::to_value(value).expect("an operand serializes");
        let one = Ref::Target {
            slot: target,
            member: Some(0),
        };
        let own = json(SetExpr::One { object: one });
        let dealt = serde_json::to_value(DamageTo::Ref { who: one }).ok()?;
        let group = json(SetExpr::group(target));
        let dealt_group = serde_json::to_value(DamageTo::Objects {
            set: SetExpr::group(target),
        })
        .ok()?;
        // CR 701.24c: each owner of the picks shuffles.
        let shuffled = |object| {
            serde_json::to_value(LibraryPlace::Shuffled {
                whose: PlayerExpr::OwnerOf { object },
            })
        };
        let library = shuffled(one).ok()?;
        let libraries = shuffled(Ref::target(target)).ok()?;
        let whole = self.of_member(target, 0).renamed(&|value| {
            if *value == own {
                value.clone_from(&group);
            } else if *value == library {
                value.clone_from(&libraries);
            } else if *value == dealt {
                value.clone_from(&dealt_group);
            }
        });
        let uses = target_uses(&whole);
        let read = |member| {
            uses.contains(&TargetUse {
                slot: target,
                member,
            })
        };
        (read(None) && !read(Some(0))).then_some(whole)
    }

    /// The node with each of its operands passed through `rename`.
    fn renamed(&self, rename: &dyn Fn(&mut serde_json::Value)) -> Self {
        fn walk(value: &mut serde_json::Value, rename: &dyn Fn(&mut serde_json::Value)) {
            rename(value);
            match value {
                serde_json::Value::Object(fields) => {
                    fields.values_mut().for_each(|value| walk(value, rename));
                }
                serde_json::Value::Array(items) => {
                    items.iter_mut().for_each(|value| walk(value, rename));
                }
                _ => {}
            }
        }
        let mut value = serde_json::to_value(self).expect("a node serializes");
        walk(&mut value, rename);
        serde_json::from_value(value).expect("a node with renamed operands parses")
    }

    /// CR 115.3, 608.2b: the node acts once on every pick of the target
    /// groups it names, as one set. A value chosen once for the whole set (CR
    /// 608.2d: "the color of your choice") may lead a uniform continuous
    /// effect over it, and a choice among the whole set may lead the move of
    /// the chosen members.
    pub fn batches_targets(&self) -> bool {
        match self.unnamed() {
            Self::Do(verb) => verb.batches_targets(),
            Self::Choose {
                domain: ChoiceDomain::Value { .. },
                body,
                ..
            } => matches!(body.unnamed(), Self::Do(verb)
                if verb.uniform_continuous().is_some() && verb.batches_targets()),
            Self::Choose {
                var,
                domain:
                    ChoiceDomain::Objects {
                        set: SetExpr::Targets { .. },
                        ..
                    },
                body,
                ..
            } => {
                matches!(body.verb(), Some(Verb::Move {
                        what: SetExpr::Pool { pool: Ref::BoundVar { id } },
                        to: Destination::Battlefield { .. },
                    }) if id == var)
            }
            _ => false,
        }
    }

    /// CR 608.2b-c: the one step of a sequence that reads an announced
    /// target, whose siblings act without one. `None` when several do.
    pub fn sole_target_reader(steps: &[Self]) -> Option<&Self> {
        let mut readers = steps.iter().filter(|step| !target_slots(step).is_empty());
        readers.next().filter(|_| readers.next().is_none())
    }

    /// CR 608.2b-c: one damage event or counter placement of several parts,
    /// each naming `target` only as what it acts on, in an amount that does
    /// not read it. Without that target those parts have no recipient and the
    /// others still act, so the instruction is not skipped.
    pub fn acts_without_target(&self, target: TargetUse) -> bool {
        let reads = |verb: Verb| target_uses(&Node::Do(verb)).contains(&target);
        let on = |set: &SetExpr| match set {
            SetExpr::Targets { slots } => target.member.is_none() && *slots == [target.slot],
            set => *set == target.set(),
        };
        match self.verb() {
            Some(Verb::PutCounters { parts }) => {
                parts.len() > 1
                    && parts.iter().all(|part| {
                        let elsewhere = CounterPart {
                            on: SetExpr::source(),
                            ..part.clone()
                        };
                        let alone =
                            |part: CounterPart| reads(Verb::PutCounters { parts: vec![part] });
                        !alone(part.clone()) || on(&part.on) && !alone(elsewhere)
                    })
            }
            Some(Verb::Damage { source, hits }) => {
                let one = |to: DamageTo, amount: &Amount| {
                    reads(Verb::damage(*source, to, amount.clone()))
                };
                hits.iter().map(|hit| hit.to.len()).sum::<usize>() > 1
                    && hits.iter().all(|hit| {
                        !one(DamageTo::Ref { who: Ref::Source }, &hit.amount)
                            && hit.to.iter().all(|to| {
                                !one(to.clone(), &Amount::fixed(1))
                                    || match to {
                                        DamageTo::Ref { who } => *who == target.reference(),
                                        DamageTo::Objects { set } => on(set),
                                        _ => false,
                                    }
                            })
                    })
            }
            _ => false,
        }
    }

    /// This offer or iteration around nothing.
    pub(crate) fn bare(&self) -> Self {
        let mut bare = self.unnamed().clone();
        if let Self::IfPays { node, .. }
        | Self::ForEach { body: node, .. }
        | Self::Choose { body: node, .. } = &mut bare
        {
            **node = Self::Seq(vec![]);
        }
        bare
    }

    /// CR 107.1c, 608.2d: one pick of any number, tapping just that pool.
    pub fn tap_choice(&self) -> Option<&PlayerExpr> {
        let Self::Choose {
            var,
            chooser: ChoiceBy::Decision { player, .. },
            domain:
                ChoiceDomain::Objects {
                    set,
                    minimum,
                    maximum: Amount::Count { set: counted },
                },
            body,
            ..
        } = self.unnamed()
        else {
            return None;
        };
        (minimum.as_fixed() == Some(&Quantity::zero()) && set == counted &&
            matches!(body.verb(), Some(Verb::Tap { what: SetExpr::Pool { pool: Ref::BoundVar { id } } }) if id == var)).then_some(player)
    }

    /// CR 118.12, 608.2d: one player's pick of objects, which was made if
    /// anything was picked, and what they pick from. A pick of two or more
    /// could be made in part, so it has no single answer.
    pub fn decided_choice(&self) -> Option<(&PlayerExpr, &SetExpr)> {
        match self.unnamed() {
            Self::Choose {
                chooser: ChoiceBy::Decision { player, .. },
                domain: ChoiceDomain::Objects { set, minimum, .. },
                ..
            } if !player.is_group()
                && minimum.as_fixed().is_some_and(|n| *n <= Quantity::from(1)) =>
            {
                Some((player, set))
            }
            _ => None,
        }
    }

    /// CR 400.1, 608.2c-d: one player's pick of cards from one player's hand
    /// or graveyard, and where its body then moves them. A hand hides whether
    /// it holds such a card (CR 402.3).
    pub fn card_pick(&self) -> Option<CardPick<'_>> {
        let Self::Choose {
            var,
            chooser: ChoiceBy::Decision { player, .. },
            domain:
                ChoiceDomain::Objects {
                    set: SetExpr::Matching { zone, filter },
                    minimum,
                    maximum,
                },
            body,
            ..
        } = self.unnamed()
        else {
            return None;
        };
        let (ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of } | ZoneExpr::Command { of }) = zone
        else {
            return None;
        };
        let to = match body.verb() {
            Some(Verb::Move {
                what:
                    SetExpr::Pool {
                        pool: Ref::BoundVar { id },
                    },
                to,
            }) if id == var => Some(to),
            _ => None,
        };
        Some(CardPick {
            player,
            zone,
            of,
            filter,
            minimum,
            maximum,
            to,
        })
    }

    /// CR 101.4a, 402.3: a choice of cards from a hand, whoever makes it.
    pub fn picks_from_hand(&self) -> bool {
        matches!(
            self.unnamed(),
            Self::Choose {
                domain: ChoiceDomain::Objects {
                    set: SetExpr::Matching {
                        zone: ZoneExpr::Hand { .. },
                        ..
                    },
                    ..
                },
                ..
            }
        )
    }

    /// CR 608.2d, 609.3: a single public selection of exactly or up to
    /// a fixed number of battlefield objects, before capping to availability.
    pub fn fixed_battlefield_choice(&self) -> Option<(&SetExpr, &Quantity, &Quantity)> {
        let Self::Choose {
            chooser: ChoiceBy::Decision { .. },
            domain:
                ChoiceDomain::Objects {
                    set:
                        set @ SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            ..
                        },
                    minimum,
                    maximum,
                },
            ..
        } = self.unnamed()
        else {
            return None;
        };
        Some((set, minimum.as_fixed()?, maximum.as_fixed()?))
    }

    /// CR 701.34a, 608.2d: proliferate's pick of any number of permanents,
    /// then any number of players, then their counters. Choosing none is
    /// legal, so it can always be done.
    pub fn proliferate_choice(&self) -> bool {
        let Self::Choose {
            var: objects,
            chooser: ChoiceBy::Decision { .. },
            domain: ChoiceDomain::Objects { minimum, .. },
            body,
            ..
        } = self.unnamed()
        else {
            return false;
        };
        let Self::Choose {
            var: players,
            chooser: ChoiceBy::Decision { .. },
            domain: ChoiceDomain::Players { minimum: least, .. },
            body,
            ..
        } = body.as_ref()
        else {
            return false;
        };
        let zero = Some(&Quantity::zero());
        minimum.as_fixed() == zero
            && least.as_fixed() == zero
            && matches!(body.verb(), Some(Verb::AddExistingCounters {
                on: SetExpr::Pool { pool: Ref::BoundVar { id: on } },
                players: Some(PlayerExpr::Is { who: Ref::BoundVar { id: who } }),
                ..
            }) if on == objects && who == players)
    }

    /// CR 608.2d, 701.3: the two objects of an attachment, possibly
    /// under singleton choices binding either side of that very action.
    pub fn attachment_operands(&self) -> Option<(Ref, Ref)> {
        match self.unnamed() {
            Self::Do(Verb::Attach { what, to }) => Some((*what, *to)),
            Self::Choose {
                var,
                chooser: ChoiceBy::Decision { .. },
                domain:
                    ChoiceDomain::Objects {
                        minimum, maximum, ..
                    },
                body,
                ..
            } if minimum == maximum && minimum.as_fixed() == Some(&Quantity::from(1)) => {
                let pair = body.attachment_operands()?;
                let bound = Ref::BoundVar { id: *var };
                ((pair.0 == bound) ^ (pair.1 == bound)).then_some(pair)
            }
            _ => None,
        }
    }
}
