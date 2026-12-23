//! Library verbs: search, shuffle, scry and surveil (CR 701.22-701.25),
//! mill and exile from the top.
//!
//! A library is a hidden zone (CR 401.2). Only the player who searches,
//! scries or surveils looks at its cards. Each player names its own library: "you", or the
//! last-known controller of one announced target (CR 608.2h), the
//! player Path to Exile-style text calls "its controller".
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Library;

impl VerbDesc for Library {
    fn step(&self, verb: &Verb) -> StepFacts {
        StepFacts {
            result_zone: match verb {
                Verb::ExileLibraryTop { .. } => Some(ResultZone::Exile),
                Verb::Mill { .. } => Some(ResultZone::MillDestination),
                Verb::Search { search, .. } => search.result_zone(),
                _ => None,
            },
            ..StepFacts::default()
        }
    }

    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            // CR 701.57a, 702.85a: the found cards are counted.
            Verb::ExileLibraryTop {
                player,
                amount,
                until: Some(until),
            } => {
                walk.player(player)?;
                walk.amount(amount)?;
                if until.is_empty() || amount.as_fixed() != Some(&Quantity::from(1)) {
                    return unaudited("library exile until");
                }
                walk.pred(until)
            }
            Verb::Mill { player, amount }
            | Verb::ExileLibraryTop {
                player,
                amount,
                until: None,
            }
            | Verb::PartitionLibraryTop { player, amount, .. } => {
                walk.player(player)?;
                walk.amount(amount)
            }
            Verb::Search { player, search } => {
                walk.player(player)?;
                walk.pred(&search.filter)?;
                walk.amount(&search.maximum)?;
                walk.search_destination(search)
            }
            Verb::Shuffle { player } => walk.player(player),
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
            Evaluated::PlayerAmount { player, amount } => {
                walk.audit_player_amount(signature.verb, player, amount)
            }
            Evaluated::Shuffle { player } => {
                walk.audit_shuffle(player)?;
                Ok(Tiers::EXECUTES)
            }
            Evaluated::Search { player, search } => {
                walk.audit_search(player, search)?;
                Ok(Tiers::EXECUTES)
            }
            Evaluated::PartitionLibrary { player, amount, .. } => {
                walk.audit_look(player, amount)?;
                Ok(Tiers::EXECUTES)
            }
            _ => foreign(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::ExileLibraryTop { until, .. } => {
                out.insert(Capability::ExilePlayPermissionV1);
                if until.is_some() {
                    out.insert(Capability::LibraryExileUntilV1);
                }
            }
            Verb::Mill { amount, .. } => {
                out.insert(if amount.is_announced_x() {
                    Capability::AnnouncedXEffectsV1
                } else {
                    Capability::FixedMillProgramV1
                });
            }
            Verb::Search { search, .. } if search.from != SelectionZone::Library => {
                out.insert(Capability::ResolutionCardChoiceV1);
            }
            Verb::Search { search, .. } if search.to == Destination::OwnerLibraryTop => {
                out.insert(Capability::SearchLibraryTopV1);
            }
            Verb::Search { search, .. } if search.to == Destination::OneTappedRestOwnerHand => {
                out.insert(Capability::SearchSplitBasicLandsV1);
            }
            Verb::Search { .. } | Verb::PartitionLibraryTop { .. } | Verb::Shuffle { .. } => {}
            _ => foreign(verb),
        }
    }
}

impl Walk<'_, '_> {
    /// A library operation acts on the controller's library, a target
    /// player's (CR 115.1), each player's own (CR 101.4), or the
    /// last-known controller's of a target whose controller the frame
    /// records (CR 608.2h). Returns true for a targeted player or target
    /// controller.
    pub(super) fn library_player(&self, player: &PlayerExpr) -> Result<bool, KirError> {
        match player {
            PlayerExpr::Is {
                who: Ref::Controller { .. },
            } => Ok(false),
            PlayerExpr::ControllerOf {
                object: Ref::Target { slot },
            } if self.target_records_controller(*slot) => Ok(true),
            PlayerExpr::Is {
                who: Ref::Target { slot },
            } if self.target_player(*slot) => Ok(true),
            // CR 101.4: each player, or each of your opponents, acts on
            // their own library.
            PlayerExpr::EachPlayer => Ok(false),
            PlayerExpr::OpponentsOf { player } if player.is_you() => Ok(false),
            // CR 608.2c: the members of such a group that meet a condition.
            PlayerExpr::Where { players, .. } if players.is_group() => self.library_player(players),
            _ => unaudited("library player"),
        }
    }

    /// CR 608.2h: the last-known controller of a target, the
    /// chooser Path to Exile-style text calls "its controller".
    pub(super) fn target_controller_chooser(&self, chooser: &PlayerExpr) -> bool {
        match chooser {
            PlayerExpr::ControllerOf {
                object: Ref::Target { slot },
            } => self.target_records_controller(*slot),
            // CR 603.7c, 608.2h: a departed target's captured controller.
            PlayerExpr::ControllerOf {
                object: Ref::Captured,
            } => self.captured_facts == Some(true),
            _ => false,
        }
    }

    /// CR 115.1: `slot` targets a player, whose library the player searches
    /// and shuffles; an illegal target at resolution does nothing (608.2b).
    pub(super) fn target_player(&self, slot: u32) -> bool {
        self.env.targets.get(slot as usize).is_some_and(|target| {
            matches!(
                target.domain,
                TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer
            )
        })
    }

    /// Every verb of `node` searches or shuffles `player`'s own library.
    pub(super) fn own_library(node: &Node, player: &PlayerExpr) -> bool {
        match node {
            Node::Seq(nodes) => nodes.iter().all(|node| Self::own_library(node, player)),
            Node::Do(Verb::Search { player: p, .. } | Verb::Shuffle { player: p }) => p == player,
            _ => false,
        }
    }

    /// CR 701.23a-e: a player searches their own library for up to
    /// `maximum` cards with the stated qualities, may reveal them, and puts
    /// them into one destination. CR 701.23b, d: with no stated quality
    /// ("a card") the player must find as many as possible; with one they
    /// may find fewer. A counted maximum ("up to X basic land cards, where X
    /// is ...") is read once when the search begins (CR 608.2h); it is
    /// admitted for one ungrouped search for a stated quality, so finding
    /// fewer stays the searcher's choice. The shuffle that follows is its
    /// own verb.
    fn audit_search(&self, player: &PlayerExpr, search: &SearchSpec) -> Result<(), KirError> {
        // CR 122.6: no search route gives its entrants counters.
        if !search.to.entry_counters().is_empty() {
            return unaudited("entry counters on a search");
        }
        if search.from != SelectionZone::Library {
            return self.audit_selection(player, search);
        }
        if search.optional {
            return unaudited("optional library search");
        }
        let target_controller = self.library_player(player)?;
        // Only the search's main filter is measured. Separate slots and
        // other card choices still require printed, fixed comparisons.
        search
            .filter
            .0
            .iter()
            .try_for_each(|atom| Self::library_card_atom(atom, true))?;
        if search.maximum.as_fixed().is_some() {
            Self::fixed_at_least(&search.maximum, 1, "search maximum")?;
        } else if search.group.is_some() || search.filter.0.is_empty() {
            return unaudited("computed search maximum");
        }
        if search
            .maximum
            .as_fixed()
            .is_some_and(|max| max.to_u32().is_none())
        {
            return kind("search maximum exceeds the card bound");
        }
        if let Some(group) = &search.group {
            if !matches!(
                search.to,
                Destination::Battlefield { .. }
                    | Destination::OwnerHand
                    | Destination::OwnerGraveyard
            ) {
                return unaudited("grouped search destination");
            }
            match group {
                SearchGroup::DifferentNames | SearchGroup::SharedLandType
                    if !search.filter.0.is_empty() => {}
                SearchGroup::Separate { slots }
                    if (2..=8).contains(&slots.len())
                        && search.filter.0.is_empty()
                        && search.maximum.as_fixed()
                            == Some(&Quantity::from(slots.len() as i64))
                        && slots.iter().all(|slot| !slot.0.is_empty()) =>
                {
                    slots.iter().try_for_each(Self::library_card_filter)?;
                }
                _ => return unaudited("grouped search selection"),
            }
        }
        match &search.to {
            // CR 110.2: the searching player puts the card onto the
            // battlefield, under their own control.
            Destination::Battlefield { controller, .. } if controller == player => {}
            Destination::OwnerHand | Destination::OwnerGraveyard => {}
            Destination::OneTappedRestOwnerHand
                if !target_controller
                    && matches!(self.env.context, Context::Spell | Context::Activated)
                    && search.maximum.as_fixed() == Some(&Quantity::from(2))
                    && search.reveal
                    && matches!(
                        &search.filter.0[..],
                        [
                            Atom::Basic,
                            Atom::Type {
                                kind: CardKind::Land
                            }
                        ] | [
                            Atom::Type {
                                kind: CardKind::Land
                            },
                            Atom::Basic
                        ]
                    ) =>
            {
                return Ok(());
            }
            // CR 701.24b: this search includes the shuffle of everything
            // except its one found card, followed by positioning that card.
            Destination::OwnerLibraryTop
                if !target_controller && search.maximum.as_fixed() == Some(&Quantity::from(1)) =>
            {
                return Ok(());
            }
            _ => return unaudited("search destination"),
        }
        Ok(())
    }

    /// CR 608.2c-d, 400.7: the acting player chooses up to `maximum` cards of
    /// their own hand or graveyard while resolving and moves them together.
    /// Nothing is revealed. Only a "may" or "up to" choice can take fewer
    /// cards than it can move.
    fn audit_selection(&self, player: &PlayerExpr, search: &SearchSpec) -> Result<(), KirError> {
        // CR 406.2-3: only a single announced or event player chooses
        // graveyard cards to exile face up.
        // CR 607.2a: a face-up linked exile is admitted as a plain one.
        let to = self.linked_as_plain(&search.to);
        let to = to.as_ref().unwrap_or(&search.to);
        let exile = *to == Destination::exile()
            && search.from == SelectionZone::Graveyard
            && !search.optional;
        let admitted = if exile {
            player
                .target_slot()
                .is_some_and(|slot| self.target_player(slot))
                || self.supplies_event_player(player)
        } else if search.returns_from_graveyard() {
            self.you_or_chosen_opponent(player)
        } else {
            // A group acts only on libraries (CR 101.4).
            !player.is_group() && !self.library_player(player)?
        };
        if !admitted || search.reveal || search.group.is_some() {
            return unaudited("resolution card choice player");
        }
        Self::library_card_filter(&search.filter)?;
        Self::fixed_at_least(&search.maximum, 1, "card choice maximum")?;
        // CR 401.4, 609.3: the hand itself bounds a required ordered
        // choice, even when the printed number exceeds its size.
        if search.from == SelectionZone::Hand && search.to == Destination::OwnerLibraryTop {
            if search.optional
                || !search.filter.is_empty()
                || search
                    .maximum
                    .as_fixed()
                    .and_then(Quantity::to_u32)
                    .is_none()
            {
                return unaudited("ordered hand selection");
            }
            return Ok(());
        }
        if search
            .maximum
            .as_fixed()
            .is_none_or(|max| max.to_u32().is_none_or(|max| max > 7))
        {
            return kind("card choice maximum exceeds its bound");
        }
        match (search.from, &search.to) {
            (
                SelectionZone::Hand | SelectionZone::Graveyard,
                Destination::Battlefield { controller, .. },
            ) if controller == player => Ok(()),
            _ if exile => Ok(()),
            // CR 406.3: the card a player gives up from their hand is exiled
            // face up, for a later instruction to name.
            (SelectionZone::Hand, to) if *to == Destination::exile() => Ok(()),
            (SelectionZone::Graveyard, Destination::OwnerHand) => Ok(()),
            // CR 607.2a: an ability exiles a chosen card from its
            // controller's hand, linked to its source.
            (SelectionZone::Hand, Destination::ExileLinkedToSource { face_down: false })
                if matches!(self.env.context, Context::Triggered | Context::Activated) =>
            {
                Ok(())
            }
            _ => unaudited("resolution card choice destination"),
        }
    }

    /// CR 701.24a: a player shuffles their own library.
    fn audit_shuffle(&self, player: &PlayerExpr) -> Result<(), KirError> {
        match player {
            // CR 108.3, 701.24a: an object put into its owner's library has
            // that library shuffled, whoever controlled the object.
            PlayerExpr::OwnerOf {
                object: Ref::Source,
            } => self.audit_evaluated_player(player),
            _ => self.library_player(player).map(drop),
        }
    }

    /// CR 701.20e, 701.22a, 701.25a: the controller privately looks at a
    /// fixed positive number, or a number the step measures (CR 608.2h; 0
    /// is no event, CR 701.22b, 701.25c), for an audited library procedure.
    fn audit_look(&self, player: &PlayerExpr, amount: &Amount) -> Result<(), KirError> {
        if self.library_player(player)? {
            return unaudited("look player");
        }
        if amount.as_fixed().is_some() {
            Self::fixed_at_least(amount, 1, "look amount")?;
        }
        if amount.as_fixed().is_some_and(|n| n.to_u32().is_none()) {
            return kind("look amount exceeds the card bound");
        }
        Ok(())
    }

    /// The printed characteristics of a library card the core evaluates:
    /// card types, supertypes, subtypes, colors, fixed power, toughness or
    /// mana value comparisons, and alternatives of these (CR 205, 208,
    /// 202.3). Status, control, ownership and keyword atoms reject.
    pub(in crate::kir) fn library_card_filter(filter: &Pred) -> Result<(), KirError> {
        filter
            .0
            .iter()
            .try_for_each(|atom| Self::library_card_atom(atom, false))
    }

    /// The cards a public reveal "until" stops at: a library card's printed
    /// characteristics, and at most one shared with an object the trigger
    /// event supplies, measured once before the reveal (CR 608.2h).
    pub(super) fn until_filter(&mut self, filter: &Pred) -> Result<(), KirError> {
        let mut printed = filter.clone();
        let shared = printed
            .0
            .iter()
            .position(|atom| matches!(atom, Atom::SharesValue { .. }))
            .map(|at| printed.0.remove(at));
        if let Some(Atom::SharesValue { set, .. }) = &shared {
            let SetExpr::One {
                object: object @ Ref::EventObject { .. },
            } = set
            else {
                return unaudited("revealed card comparison");
            };
            self.expect(object, &[RefKind::Object], "shared characteristic")?;
        }
        Self::library_card_filter(&printed)
    }

    /// A graveyard card's printed characteristics (as a library card's),
    /// or its own departure from the battlefield this turn (CR 400.7).
    pub(super) fn graveyard_card_filter(filter: &Pred) -> Result<(), KirError> {
        filter.0.iter().try_for_each(|atom| {
            if super::candidate_move(atom, CandidateRoute::Departure) {
                super::candidate_move_check(atom)
            } else {
                Self::library_card_atom(atom, false)
            }
        })
    }

    pub(super) fn library_card_atom(atom: &Atom, search: bool) -> Result<(), KirError> {
        match atom {
            Atom::Type { .. }
            | Atom::NotType { .. }
            | Atom::AnyType { .. }
            | Atom::Subtype { .. }
            | Atom::NotSubtype { .. }
            | Atom::Legendary
            | Atom::NotLegendary
            | Atom::Basic
            | Atom::NotBasic
            | Atom::ManaCostX {}
            | Atom::Color { .. }
            | Atom::NotColor { .. } => {}
            // CR 201.2: a card's names are printed characteristics.
            Atom::Named { .. } | Atom::NotNamed { .. } => {}
            // CR 205.2a, 205.3, 608.2c-d: the bound value reads as the one
            // type atom it names before the core reads the filter.
            Atom::ChosenValue { .. } => {}
            Atom::Power { value, .. }
            | Atom::Toughness { value, .. }
            | Atom::ManaValue { value, .. } => {
                if value.as_fixed().is_none()
                    && !(search && target_bound(value, BoundReads::default()))
                {
                    return unaudited("computed library comparison");
                }
            }
            Atom::AnyOf { alternatives } => {
                alternatives
                    .iter()
                    .flat_map(|pred| &pred.0)
                    .try_for_each(|atom| Self::library_card_atom(atom, search))?;
            }
            Atom::ClassLevel { .. }
            | Atom::Designated { .. }
            | Atom::Tapped
            | Atom::Untapped
            | Atom::FaceUp
            | Atom::FaceDown
            | Atom::Attacking { .. }
            | Atom::Unblocked
            | Atom::Blocking
            | Atom::Token
            | Atom::NotToken
            | Atom::Keyword { .. }
            | Atom::NotKeyword { .. }
            | Atom::ControlledBy { .. }
            | Atom::OwnedBy { .. }
            | Atom::CommanderOf { .. }
            | Atom::SharesValue { .. }
            | Atom::IsNot { .. }
            | Atom::Is { .. }
            | Atom::Counters { .. }
            | Atom::Equipped
            | Atom::Modified
            | Atom::SourceChosenColor {}
            | Atom::SourceChosenCreatureType {}
            | Atom::AttachedTo { .. }
            | Atom::History { .. } => {
                return unaudited("library card filter atom");
            }
        }
        Ok(())
    }
}

/// Whether `body` begins by moving every card the inspection `var` showed to
/// `to`, and never reads those cards again. With several libraries shown,
/// "that card" and "the rest" would each be one per player, which no binding
/// holds; what follows may read only the move's result.
pub(super) fn moves_every_revealed_card(var: u32, body: &Node, to: &Destination) -> bool {
    match body {
        Node::Seq(steps) => steps.split_first().is_some_and(|(first, rest)| {
            moves_every_revealed_card(var, first, to)
                && rest
                    .iter()
                    .all(|step| bound_reads(step).is_some_and(|reads| !reads.contains(&var)))
        }),
        Node::Do(Verb::Move {
            what:
                SetExpr::Revealed {
                    var: moved,
                    filter,
                    except: None,
                },
            to: destination,
        }) => *moved == var && filter.is_empty() && destination == to,
        _ => false,
    }
}
