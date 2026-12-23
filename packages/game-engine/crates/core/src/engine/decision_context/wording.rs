//! Immediate tasks for the deciding seat. Only the projected shape can authorize an answer.
use super::*;
use mtg_contracts::kir::{
    Atom, ChoiceBy, ChoiceDomain, CombatAct, CombatOther, CombatRule, CombatSays, CounterKind,
    Declaration, Destination, Node, Pred, SetExpr, Verb, ZoneExpr,
};
use mtg_view::{ChooseValueKind, Declare, DeclareRow, LibraryPartitionEnd};
mod declaration;
mod decline;
mod events;
mod menu;
mod nouns;
mod offers;
use declaration::declaration_labels;
pub use declaration::refusal_reason;
pub(in crate::engine) use menu::option_words;
pub(super) use offers::{
    activation, anchor_source, anchor_word, arranged_card, cast_route, mode, offered_terms,
    payment_order,
};
pub(in crate::engine) use offers::{answer_words, cost_name, option_offer, plain_mana};

/// CR 608.2c, 614.1a: where a pending search or inspected pick is
/// instructed to go, never the result after replacements (CR 903.9b's
/// commander choice stays its own decision). A partial route (entry
/// counters or effects, attacking, face down, another controller) is absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickRoute<'a> {
    To(&'a Destination),
    /// CR 701.23a: the split's chosen land enters tapped, the other goes to hand.
    TappedRestHand,
}

impl RulesTxn {
    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn pick_route<S: Space>(&self, reason: &Reason<S>) -> Option<PickRoute<'_>> {
        pick_route_impl(self, reason)
    }
}

#[cfg(feature = "testkit")]
fn pick_route_impl<'txn, S: Space>(
    txn: &'txn RulesTxn,
    reason: &Reason<S>,
) -> Option<PickRoute<'txn>> {
    pick_route(pending_node(txn), reason)
}

fn pending_node(txn: &RulesTxn) -> Option<&Node> {
    match &txn.state.rules.frame {
        Frame::Kernel { task } => txn.node_at(task).ok().map(|(n, _)| n),
        Frame::ResolutionChoice { frame, .. } => txn.resolving_node(frame).ok().map(|(n, _)| n),
        _ => None,
    }
}

fn pick_route<'a, S: Space>(node: Option<&'a Node>, reason: &Reason<S>) -> Option<PickRoute<'a>> {
    use Destination::*;
    let node = node?;
    let chooser = match (reason, node) {
        (Reason::SearchLibrary, _) => None,
        (Reason::SearchSplitBattlefield, _) => {
            let split = offers::movement(node)? == &OneTappedRestOwnerHand;
            return split.then_some(PickRoute::TappedRestHand);
        }
        (
            Reason::ChooseInspected | Reason::SeparatePiles,
            Node::Choose {
                chooser: ChoiceBy::Decision { player },
                ..
            },
        ) => Some(player),
        _ => return None,
    };
    let to = offers::movement(node)?;
    let whole = match to {
        OwnerHand
        | OwnerGraveyard
        | OwnerLibraryTop
        | OwnerLibraryBottom
        | OwnerLibraryBottomRandom
        | OwnerLibraryShuffled
        | OneTappedRestOwnerHand
        | Exile { .. }
        | ExileUntilSourceLeaves
        | ExileLinkedToSource { .. } => true,
        // A search's entrant is always the searcher's (check/library.rs).
        Battlefield {
            controller,
            counters,
            attacking,
            face,
            ..
        } => {
            counters.is_empty()
                && attacking.is_none()
                && face.is_front()
                && chooser.is_none_or(|p| p == controller)
        }
        BattlefieldWithEffects { .. } | OwnerLibraryNth { .. } => false,
    };
    whole.then_some(PickRoute::To(to))
}

fn route_text(route: Option<PickRoute>) -> Option<&'static str> {
    match route? {
        PickRoute::To(to) => Some(offers::destination(to)),
        PickRoute::TappedRestHand => Some("Put the other land into your hand."),
    }
}

fn counted(verb: &str, n: u32, noun: &str) -> String {
    let plural = if n == 1 { "" } else { "s" };
    format!("{verb} {n} {noun}{plural}")
}

fn title(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn kind_name(kind: &CardKind) -> &'static str {
    match kind {
        CardKind::Land => "land",
        CardKind::Creature => "creature",
        CardKind::Instant => "instant",
        CardKind::Sorcery => "sorcery",
        CardKind::Enchantment => "enchantment",
        CardKind::Artifact => "artifact",
        CardKind::Planeswalker => "planeswalker",
        CardKind::Kindred => "kindred",
    }
}

/// CR 101.4: how many a choice takes of its domain's one card type, if it
/// has one ("a creature", "up to 2 creatures").
fn chosen_kinds(node: Option<&Node>, min: u32, max: u32, fits: impl Fn(&str) -> bool) -> String {
    let (noun, filter) = match node {
        Some(Node::Choose {
            domain:
                ChoiceDomain::Objects {
                    set: SetExpr::Matching { filter, zone },
                    ..
                },
            ..
        }) if *zone == ZoneExpr::Graveyards => ("card", Some(filter)),
        Some(Node::Choose {
            domain:
                ChoiceDomain::Objects {
                    set: SetExpr::Matching { filter, .. },
                    ..
                },
            ..
        }) => ("permanent", Some(filter)),
        _ => ("permanent", None),
    };
    let mut kinds = filter
        .into_iter()
        .flat_map(|filter| &filter.0)
        .filter_map(|atom| match atom {
            Atom::Type { kind } => Some(kind_name(kind)),
            _ => None,
        });
    let bare = noun;
    let noun = match (kinds.next(), kinds.next()) {
        (Some(kind), None) if noun == "card" => format!("{kind} card"),
        (Some(kind), None) => kind.into(),
        _ => noun.into(),
    };
    if max <= 1 {
        return format!("{} {noun}", nouns::article(&noun));
    }
    let words = nouns::Noun::plain(&noun).between(min, max);
    if fits(&words) {
        words
    } else {
        nouns::Noun::plain(bare).between(min, max)
    }
}

/// Two sentences for one detail line, or the one there is.
fn both(first: Option<String>, then: Option<String>) -> Option<String> {
    match (first, then) {
        (Some(first), Some(then)) => Some(format!("{first} · {then}")),
        (first, then) => first.or(then),
    }
}

fn counter_name(counter: &CounterKind) -> String {
    match counter {
        CounterKind::Named { name } => name.clone(),
        CounterKind::Keyword { keyword } => keyword_name(keyword),
        CounterKind::PlusOnePlusOne => "+1/+1".into(),
        CounterKind::MinusOneMinusOne => "−1/−1".into(),
        _ => format!("{counter:?}").to_lowercase(),
    }
}

/// CR 702: a keyword as printed in rules text ("first strike", "protection from red").
pub(super) fn keyword_name(keyword: &KeywordAbility) -> String {
    use KeywordAbility::*;
    let protection = |color| format!("protection from {color}");
    match keyword {
        FirstStrike => "first strike".into(),
        DoubleStrike => "double strike".into(),
        ProtectionFromWhite => protection("white"),
        ProtectionFromBlue => protection("blue"),
        ProtectionFromBlack => protection("black"),
        ProtectionFromRed => protection("red"),
        ProtectionFromGreen => protection("green"),
        ProtectionFromEverything => protection("everything"),
        // Every other keyword is one word.
        _ => format!("{keyword:?}").to_lowercase(),
    }
}

pub(super) fn colour(color: &Color) -> &'static str {
    match color {
        Color::W => "White",
        Color::U => "Blue",
        Color::B => "Black",
        Color::R => "Red",
        Color::G => "Green",
        Color::C => "Colourless",
    }
}

/// CR 115.1: the target's whole description in at most 36 characters, or
/// the domain's words when it has no further condition; "Target" when a
/// condition has no words or the whole description is longer.
fn target_name(spec: &TargetSpec) -> String {
    use TargetDomain::*;
    if let Some(label) = nouns::target_noun(spec)
        .map(|noun| noun.label())
        .filter(|label| label.chars().count() <= 36)
    {
        return label;
    }
    if spec.filter.as_ref().is_some_and(|f| f.predicate.is_some())
        || matches!(
            &spec.domain,
            Stack {
                predicate: Some(_),
                ..
            }
        )
    {
        return "Target".into();
    }
    let mut role = match &spec.domain {
        OpponentPlayer => "Opponent",
        AnyPlayer => "Player",
        PlayerOrPlaneswalker => "Player or planeswalker",
        AnyDamageTarget => "Any target",
        StackOrBattlefield => "Spell or permanent",
        PlayerGraveyardCards { .. } => "Cards in one graveyard",
        OwnGraveyardCard => "Card in your graveyard",
        OwnGraveyardCreatureCard => "Creature card in your graveyard",
        GraveyardCard {
            opponents_only: true,
        } => "Card in an opponent's graveyard",
        GraveyardCard { .. } => "Card in a graveyard",
        Stack { classes, .. } if classes == &[StackTargetClass::Spell] => "Spell",
        Stack { classes, .. } if classes.contains(&StackTargetClass::Spell) => "Spell or ability",
        Stack { .. } => "Ability",
        BattlefieldPermanent | ControlledBattlefieldPermanent => "Permanent",
    }
    .to_owned();
    if let Some(filter) = &spec.filter {
        if !filter.types.is_empty() {
            role = title(
                &filter
                    .types
                    .iter()
                    .map(kind_name)
                    .collect::<Vec<_>>()
                    .join(" or "),
            );
        }
        for excluded in filter
            .non_types
            .iter()
            .map(kind_name)
            .chain(filter.non_colors.iter().map(colour))
        {
            role = format!("Non{} {}", excluded.to_lowercase(), role.to_lowercase());
        }
        if filter.tapped {
            role = format!("Tapped {}", role.to_lowercase());
        }
        if filter.opponent {
            role.push_str(" an opponent controls");
        }
        if let Some(power) = &filter.power {
            role.push_str(&match power {
                CreaturePowerFilter::AtLeast { value } => format!(" with power ≥{value}"),
                CreaturePowerFilter::AtMost { value } => format!(" with power ≤{value}"),
            });
        }
    }
    if spec.domain == ControlledBattlefieldPermanent {
        role.push_str(" you control");
    }
    role
}

fn slot_labels(
    d: &Decision<Viewer>,
    rules: Option<&Decision<Rules>>,
    slots: &[Slot],
    labels: &[CandidateLabel],
) -> Vec<SlotLabel> {
    let mut names = Vec::new();
    for (i, slot) in slots.iter().enumerate() {
        let subject = slot.subject.map(|index| &labels[index as usize].text);
        let name = match slot.role {
            SlotRole::Target { spec } => {
                let role = match rules.map(|r| &r.reason) {
                    Some(Reason::Targets { specs }) => {
                        specs.iter().find(|s| s.slot == spec).map(target_name)
                    }
                    _ => None,
                }
                .unwrap_or_else(|| format!("Target {}", i + 1));
                match subject {
                    Some(seat) => format!("{seat} · {role}"),
                    None => role,
                }
            }
            SlotRole::Choice if matches!(d.reason, Reason::ChooseModes) => {
                if i == 0 { "Modes" } else { "Entwine" }.into()
            }
            SlotRole::Choice if matches!(d.reason, Reason::AdditionalCosts) => {
                if slot.min > 0 { "Required" } else { "Optional" }.into()
            }
            SlotRole::Choice if matches!(d.reason, Reason::ChosenObjectCost { .. }) => {
                subject.cloned().unwrap_or_else(|| "Generic".into())
            }
            SlotRole::Choice => match &d.reason {
                Reason::ChooseForEach { types, .. } => types.get(i).cloned(),
                _ => None,
            }
            .unwrap_or_else(|| format!("Choice {}", i + 1)),
        };
        let empty = (slot.min == 0).then(|| {
            match d.reason {
                Reason::AdditionalCosts => "No extras",
                Reason::Targets { .. } => "No target",
                Reason::ChosenObjectCost { .. } => "Pay normally",
                _ => "Choose none",
            }
            .into()
        });
        names.push(SlotLabel {
            name,
            empty,
            original: None,
            mode: None,
            requirement: None,
        });
    }
    names
}

/// CR 111.4: a token source keeps the name its stack row shows, which
/// `entry_context` read. CR 113.7a: any other source that has left (it keeps
/// no handle) is named by the printed card its published oracle id already
/// shows this viewer.
fn source_name(txn: &RulesTxn, viewer: PlayerId, context: &DecisionContext) -> Option<String> {
    if !context.name.is_empty() {
        return Some(context.name.clone());
    }
    let source = context.source.as_ref()?;
    let Some(handle) = source.object.as_ref() else {
        let card = txn
            .prepared
            .catalog
            .definition_by_oracle_id(&source.oracle_id)?;
        return Some(card.name.clone());
    };
    let id = txn.resolve_handle(viewer, handle).ok()?;
    identified_candidate_object(txn, viewer, id)?;
    Some(object_candidate_text(txn, viewer, handle, false))
}

// Group only unordered, permitted library choices. A group expands to the original indices.
// Equal names elsewhere still need distinct badges, including combat recipients and triggers.
fn distinguish(txn: &RulesTxn, d: &Decision<Viewer>, labels: &mut [CandidateLabel]) {
    let mut ties = BTreeMap::new();
    for (i, label) in labels.iter().enumerate() {
        // Priority menus are local to each card.
        let menu = match &d.candidates[i] {
            Candidate::Action {
                action: Action::ActivateAbility { object, .. },
            } => Some(object),
            _ if matches!(d.reason, Reason::Priority | Reason::Mana { .. }) => continue,
            _ => None,
        };
        ties.entry((menu, label.text.clone()))
            .or_insert_with(Vec::new)
            .push(i);
    }
    for indices in ties.values().filter(|indices| indices.len() > 1) {
        let identity = |i: usize| {
            let Candidate::Object { object } = &d.candidates[i] else {
                return None;
            };
            let id = txn.resolve_handle(d.player, object).ok()?;
            let o = identified_candidate_object(txn, d.player, id)?;
            (o.zone == Zone::Library { owner: d.player }
                && !txn.state.rules.commanders.records.contains_key(&id.card))
            .then(|| {
                txn.state
                    .rules
                    .cards
                    .get(&id.card)
                    .map(|c| (&c.oracle_id, id.face))
            })?
        };
        let grouped = matches!(d.reason, Reason::SearchLibrary)
            && identity(indices[0])
                .is_some_and(|first| indices.iter().all(|&i| identity(i) == Some(first)));
        for (n, &i) in indices.iter().enumerate() {
            labels[i].ordinal = Some(n as u32 + 1);
            if grouped {
                labels[i].group = Some(ChoiceGroup {
                    first: indices[0] as u32,
                    count: indices.len() as u32,
                });
            }
        }
    }
}

/// Payment publishes its own funding-dependent actions. Direct picks submit
/// on click; picks among cards off the table stage in a panel and always commit.
fn needs_commit(shape: &Shape, pairing: bool, library: bool) -> bool {
    match shape {
        Shape::Pick { slots, .. } => {
            pairing
                || library
                || slots.len() > 1
                || slots.iter().any(|s| s.max != 1 || s.min < s.max)
        }
        Shape::Declare(problem) => !problem.rows.is_empty(),
        Shape::Pay { .. } => false,
        Shape::Number { .. }
        | Shape::Order { .. }
        | Shape::Distribute { .. }
        | Shape::CombatDistribute { .. } => true,
    }
}

/// The longest question asked in full; a longer one moves to the detail.
const PROMPT_LIMIT: usize = 36;

/// What a payment pays for, in the words its action was offered with. A mana
/// ability used inside a payment keeps the outer action's title; the other
/// payments (an attack, a block, a resolution) have none.
fn payment_title(txn: &RulesTxn, viewer: PlayerId, frame: &Frame) -> Option<String> {
    let root = txn.underlying_mana_frame(frame).ok()?;
    let action = if let Frame::SpecialAction { payment } = root {
        use face_down::SpecialActionKind;
        let object = txn.handle_for(viewer, payment.object).ok()?;
        match payment.kind {
            SpecialActionKind::TurnFaceUp { route } => Action::TurnFaceUp { object, route },
            SpecialActionKind::ExileFromHand => Action::ExileFromHand { card: object },
            SpecialActionKind::Unlock { half } => Action::UnlockDoor {
                permanent: object,
                half: half.into(),
            },
        }
    } else {
        let entry = txn.entry(root.announcement()?.stack_id).ok()?;
        if !entry.kind.is_spell() {
            let ability = txn.entry_activated(entry).ok()?;
            let context = entry_context(txn, viewer, entry);
            let holder = || source_name(txn, viewer, &context);
            return Some(activation(ability, holder, context.source.as_ref()));
        }
        let spell = entry.source?;
        let card = txn.handle_for(viewer, spell).ok()?;
        if txn.is_face_down(spell) {
            Action::CastFaceDown { card }
        } else {
            Action::Cast { card }
        }
    };
    let offer = Candidate::Action { action };
    Some(txn.candidate_label(viewer, &offer, None).text)
}

pub(super) fn describe(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    rules: Option<&Decision<Rules>>,
    ctx: &mut DecisionContext,
) {
    use Reason::*;
    let viewer = d.player;
    let frame = &txn.state.rules.frame;
    let node = pending_node(txn);
    let caption = route_text(pick_route(node, &d.reason));
    let slots: &[Slot] = match &d.shape {
        Shape::Pick { slots, .. } => slots,
        _ => &[],
    };
    let one = slots.first();
    let (min, n) = match &d.shape {
        Shape::Order { min, max, .. } => (*min, *max),
        _ => one.map_or((0, 0), |s| (s.min, s.max)),
    };
    let subject = one
        .and_then(|s| s.subject)
        .filter(|_| slots.len() == 1 && matches!(one.map(|s| s.role), Some(SlotRole::Choice)));
    let object = subject.and_then(|i| match &d.candidates[i as usize] {
        Candidate::Object { object } => txn
            .resolve_handle(viewer, object)
            .ok()
            .filter(|&id| identified_candidate_object(txn, viewer, id).is_some()),
        _ => None,
    });
    let mut name = object
        .and_then(|_| subject.map(|i| ctx.candidates[i as usize].text.clone()))
        .or_else(|| source_name(txn, viewer, ctx));
    let optional_yes;
    let pile_choice = matches!(
        d.reason,
        ChooseValue {
            kind: ChooseValueKind::Instruction
        }
    ) && node.is_some_and(|n| n.pile_pair().is_some());
    let mut commit = None;
    let mut empty = None;
    let mut verb = None;
    let mut direction = None;
    let mut place = None;
    let (heading, prompt) = match &d.reason {
        Priority => ("Your priority", "Act or pass priority".into()),
        OpeningHand {
            bottom_if_mulligan, ..
        } => {
            // Setup finishes Bottom before the next Declare. This hand
            // already excludes the cards put back for previous mulligans.
            let count = txn.action_hand(viewer).len();
            for (c, l) in d.candidates.iter().zip(&mut ctx.candidates) {
                l.text = match c {
                    Candidate::Flag { flag: Flag::Keep } => format!("Keep {count}"),
                    _ if *bottom_if_mulligan == 0 => "Mulligan free".into(),
                    _ => format!("Mulligan −{bottom_if_mulligan}"),
                }
            }
            ctx.detail = Some(format!(
                "After a mulligan, put {bottom_if_mulligan} on the bottom."
            ));
            ("Opening hand", "Keep this hand?".into())
        }
        BottomOpening => {
            direction = Some(OrderDirection::BottomGroupTopFirst);
            commit = Some("Bottom");
            ("Opening hand", format!("Bottom {n} · first above the rest"))
        }
        OpeningHandAction => {
            commit = Some("Use action");
            empty = Some("Finish actions");
            for (c, l) in d.candidates.iter().zip(&mut ctx.candidates) {
                if let Candidate::Object { object } = c
                    && let Ok(id) = txn.resolve_handle(viewer, object)
                    && let Ok(def) = txn.card_definition(id.card)
                    && let Some(action) = &def.opening_hand_action
                {
                    l.verb = Some(
                        match action {
                            mtg_contracts::OpeningHandAction::Reveal { .. } => "Reveal",
                            mtg_contracts::OpeningHandAction::BeginOnBattlefield => "Put into play",
                        }
                        .into(),
                    );
                }
            }
            ("Opening hand", "Use an opening hand action?".into())
        }
        CommanderReturn { destination, .. } => {
            // CR 903.3, 731.3: the card, which may leave as part of a pile.
            name = rules.and_then(|d| match d.reason {
                CommanderReturn { designation, .. } => {
                    Some(txn.physical_definition(designation).ok()?.name.clone())
                }
                _ => None,
            });
            for (c, l) in d.candidates.iter().zip(&mut ctx.candidates) {
                if matches!(
                    c,
                    Candidate::Flag {
                        flag: Flag::Destination
                    }
                ) {
                    l.text = offers::zone(*destination).into();
                }
            }
            ("Commander", "Where should your commander go?".into())
        }
        OptionalAttackCosts => {
            verb = Some("Exert");
            commit = Some("Attack");
            empty = Some("Attack without exerting");
            ctx.detail =
                Some("An exerted creature won't untap during your next untap step.".into());
            ("Attack", "Exert any of your attackers?".into())
        }
        LegendRule { .. } => {
            name = ctx.candidates.first().map(|l| l.text.clone());
            verb = Some("Keep");
            // CR 704.5j: the card's name takes the heading's place.
            ("Legend rule", "Legend rule: choose one to keep".into())
        }
        StayTapped => {
            verb = Some("Keep tapped");
            commit = verb;
            empty = Some(if n > 1 { "Untap all" } else { "Untap" });
            let prompt = match ctx.candidates.as_slice() {
                [one] => format!("Keep {} tapped?", one.text),
                _ => "Which of these stay tapped?".into(),
            };
            ("Untap step", prompt)
        }
        UntapStep { .. } => {
            verb = Some("Untap");
            commit = verb;
            let limits = match frame {
                Frame::UntapStep { choice } => match &choice.question {
                    UntapQuestion::Limits(limited) => limited.limits.as_slice(),
                    UntapQuestion::Stay { .. } => &[],
                },
                _ => &[],
            };
            if limits.len() > 1 {
                ctx.detail = Some(
                    limits
                        .iter()
                        .map(|limit| {
                            let names = limit
                                .members
                                .iter()
                                .filter_map(|&id| {
                                    let handle = txn.handle_for(viewer, id).ok()?;
                                    Some(object_candidate_text(txn, viewer, &handle, false))
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                            format!("Up to {} among {names}", limit.maximum)
                        })
                        .collect::<Vec<_>>()
                        .join(" · "),
                );
            }
            let prompt = if limits.len() == 1 {
                counted("Untap", n, "permanent")
            } else {
                "Choose the next untap".into()
            };
            ("Untap step", prompt)
        }
        Attackers => {
            commit = Some("Attack");
            empty = Some("No attacks");
            ("Attacks", "Choose creatures to attack with".into())
        }
        Blockers => {
            commit = Some("Block");
            empty = Some("No blocks");
            ("Blocks", "Choose creatures to block with".into())
        }
        AttackDestination => {
            verb = Some("Attack");
            (
                "Entering attacker",
                if object.is_some() {
                    "Choose what it attacks"
                } else {
                    "Choose what the token attacks"
                }
                .into(),
            )
        }
        CombatDamage { source, .. } => {
            commit = Some("Assign");
            let prompt = match &d.shape {
                Shape::Distribute { total, gates, .. } => {
                    name = Some(object_candidate_text(txn, viewer, source, false));
                    let kind = if gates.is_empty() {
                        "combat"
                    } else {
                        "trample"
                    };
                    format!("Assign {total} {kind} damage")
                }
                _ => "Assign combat damage by source".into(),
            };
            ("Combat", prompt)
        }
        Discard | ResolveDiscard => {
            commit = Some("Discard");
            if matches!(d.reason, Discard) {
                let hand = txn.action_hand(viewer).len();
                name = Some(format!(
                    "Hand {hand} · Discard to {}",
                    hand.saturating_sub(n as usize)
                ));
            } else if let Frame::Kernel { task } = frame
                // A player action (e.g. Tempt) has no object binding.
                && let Some(binding) = task.action_parent(txn).ok().flatten()
                && binding.action == mtg_contracts::kir::KeywordAction::Connive
            {
                let id = binding.participant.object;
                if txn.current(id).is_err() {
                    name = Some(departed_label(txn, &binding.participant).text);
                } else if let Ok(handle) = txn.handle_for(viewer, id) {
                    name = Some(object_candidate_text(txn, viewer, &handle, false));
                    ctx.about = Some(handle);
                }
            }
            ("Discard", counted("Discard", n, "card"))
        }
        OrderTriggers => {
            commit = Some("Stack");
            direction = Some(OrderDirection::ResolvesLastFirst);
            ("Triggers", "Choose the order triggers resolve".into())
        }
        OrderCosts => {
            direction = Some(OrderDirection::PaidFirst);
            ("Costs", "Choose payment order".into())
        }
        OrderLibraryTop => {
            direction = Some(OrderDirection::TopFirst);
            if let Some(Verb::Move {
                to: Destination::OwnerLibraryNth { depth },
                ..
            }) = node.and_then(Node::verb)
            {
                commit = Some("Set order");
                // CR 401.7: a shorter library takes them at its bottom.
                let held = txn.state.rules.libraries.get(&viewer).map_or(0, Vec::len);
                let at = u32::try_from(held + 1).map_or(*depth, |end| end.min(*depth));
                place = Some(at).filter(|&place| place > 1);
                let named = crate::engine::effects::display::from_top(at);
                ("Library", format!("Put {named} · top first"))
            } else {
                commit = Some("Set order");
                ("Library", format!("Put {n} on top · top first"))
            }
        }
        OrderLibraryBottom => {
            direction = Some(OrderDirection::BottomGroupTopFirst);
            commit = Some("Set order");
            ("Library", "Order bottom · first above the rest".into())
        }
        LibraryPartition { destination } => {
            empty = Some("Keep all");
            match destination {
                LibraryPartitionEnd::Bottom => {
                    commit = Some("Bottom");
                    ("Library", "Pick cards to put on the bottom".into())
                }
                LibraryPartitionEnd::Graveyard => {
                    commit = Some("To graveyard");
                    ("Library", "Pick cards for the graveyard".into())
                }
            }
        }
        SearchLibrary => {
            commit = Some("Find");
            empty = Some("Find nothing");
            let mut full = None;
            let noun = if let Some(Verb::Search { search, .. }) = node.and_then(Node::verb) {
                // CR 107.3a, 701.23a: the limit the search itself uses.
                let measured = (txn.active_kernel_task())
                    .and_then(|task| txn.measured_filter(task, &search.filter).ok());
                let filter = match &measured {
                    Some(mtg_contracts::kir::Resolved::Present(filter)) => filter,
                    _ => &search.filter,
                };
                let types = offers::reveal_types(filter);
                let compound = n > 0 && !filter.0.is_empty() && types.is_none();
                let typed = filter.0.iter().any(|a| matches!(a, Atom::Type { .. }));
                full = compound
                    .then(|| nouns::object_noun(filter, "card"))
                    .flatten()
                    .map(|noun| (format!("Find {}", noun.between(min, n)), noun.label()));
                // A condition without words leaves the printed instruction.
                let printed = (ctx.instruction.as_ref())
                    .filter(|_| compound && full.is_none())
                    .map(|instruction| instruction.text.clone());
                let long = full.take_if(|(asked, _)| asked.chars().count() > PROMPT_LIMIT);
                let detail = types
                    .filter(|_| n != 1 && !typed)
                    .or(long.map(|(_, label)| label));
                ctx.detail = printed.or_else(|| both(detail, caption.map(Into::into)));
                offers::noun(filter, "card", n == 1)
            } else {
                "card".into()
            };
            let prompt = match full {
                _ if n == 0 => "No matching cards".into(),
                Some((asked, _)) => asked,
                None => counted(if min == n { "Find" } else { "Find up to" }, n, &noun),
            };
            ("Library", prompt)
        }
        SearchSplitBattlefield => {
            verb = Some("Put into play");
            commit = verb;
            ctx.detail = caption.map(Into::into);
            ("Library", "Which land enters tapped?".into())
        }
        Targets { .. } => {
            let specs: &[TargetSpec] = match rules.map(|r| &r.reason) {
                Some(Reason::Targets { specs }) => specs,
                _ => &[],
            };
            empty = Some("No targets");
            commit = Some("Set targets");
            verb = Some("Target");
            let prompt = if one.is_some_and(|s| s.subject.is_some()) {
                if matches!(
                    txn.program().ok().and_then(|p| p.per_player_targets()),
                    Some(mtg_contracts::kir::PlayerExpr::OpponentsOf { .. })
                ) {
                    "Up to 1 per opponent"
                } else {
                    "Up to 1 per player"
                }
                .into()
            } else if slots.len() > 1 {
                "Choose targets".into()
            } else if min == 0 {
                counted("Choose up to", n, "target")
            } else if min != n {
                format!("Choose {min} to {n} targets")
            } else if n == 1
                && specs
                    .first()
                    .is_some_and(|s| s.domain == TargetDomain::OpponentPlayer)
            {
                "Choose an opponent".into()
            } else if n == 1 {
                // CR 115.1: the whole description, else its type with the
                // whole in the detail, or none; never a candidate.
                let choose = |noun: nouns::Noun| {
                    Some(format!("Choose {}", noun.one(false)))
                        .filter(|prompt| prompt.chars().count() <= PROMPT_LIMIT)
                };
                let spec = specs.first();
                let whole = spec.and_then(nouns::target_noun);
                let label = whole.as_ref().map(nouns::Noun::label);
                whole
                    .and_then(choose)
                    .or_else(|| {
                        let label = label?;
                        let kind = spec.and_then(nouns::target_type).and_then(choose)?;
                        ctx.detail = Some(label);
                        Some(kind)
                    })
                    .unwrap_or_else(|| "Choose a target".into())
            } else {
                counted("Choose", n, "target")
            };
            ("Targets", prompt)
        }
        EntryAttachment => {
            verb = Some("Attach to");
            let spec = object
                .and_then(|id| txn.copiable_definition(id).ok())
                .and_then(|def| def.spell.as_ref())
                .and_then(|s| s.targets.first());
            let prompt = match spec {
                Some(s) if s.domain == TargetDomain::AnyPlayer => "Attach to a player",
                Some(s)
                    if s.filter
                        .as_ref()
                        .is_some_and(PermanentFilter::requires_creature) =>
                {
                    "Attach to a creature"
                }
                _ => "Choose what to attach to",
            };
            ("Aura", prompt.into())
        }
        OptionalEffect | OptionalResolution { .. } => {
            let (prompt, yes) = offers::optional(txn, d, ctx, node, object);
            name = offers::entering(txn, viewer, frame).or(name);
            if matches!(d.shape, Shape::Number { .. }) {
                optional_yes = yes;
                commit = Some(optional_yes.as_str());
            }
            ("Choice", prompt)
        }
        Sacrifice | ForcedSacrifice | SacrificeCost => {
            let asked = match frame {
                Frame::ChosenObjectCost { .. } | Frame::AdditionalCosts { .. } => {
                    txn.asked_term().ok()
                }
                _ => None,
            };
            let cost = match (frame, node) {
                (Frame::ChosenObjectCost { .. } | Frame::AdditionalCosts { .. }, _) => {
                    asked.as_ref().and_then(CostTerm::chosen_object)
                }
                (Frame::ManaAbility { activation }, _) => activation.ability.costs.chosen(),
                (Frame::ReplacementOrder { .. }, _) => offers::entry_gift(frame),
                (_, Some(Node::IfPays { payment, .. } | Node::UnlessPays { payment, .. })) => {
                    payment.chosen_object()
                }
                _ => None,
            };
            let (filter, another) = if let Some(cost) = cost {
                (Some(&cost.filter), cost.another)
            } else if let Some(Node::Do(Verb::Sacrifice {
                what: SetExpr::Matching { filter, .. },
                ..
            })) = node
            {
                (Some(filter), false)
            } else {
                (None, false)
            };
            commit = Some("Sacrifice");
            name = offers::entering(txn, viewer, frame).or(name);
            let asked = match cost {
                Some(cost) if cost.picked_count() => offers::object_cost_words(cost, None),
                _ => offers::sacrifice(n, filter, another),
            };
            ("Sacrifice", asked)
        }
        ResolveEntityChoice if matches!(frame, Frame::ResolutionChoice { .. }) => {
            commit = Some("Set targets");
            verb = Some("Retarget");
            empty = Some("Keep target");
            let change = matches!(
                node,
                Some(Node::Do(Verb::RetargetStackObject {
                    mode: mtg_contracts::kir::RetargetMode::ChangeAll,
                    ..
                }))
            );
            (
                "Targets",
                if change {
                    "Change the target"
                } else if slots.len() == 1 {
                    "Choose a new target"
                } else {
                    "Choose new targets"
                }
                .into(),
            )
        }
        // CR 101.4: chosen permanents stay when the rest are acted on.
        ChooseForEach { types, member } => {
            let (verb, none) = if node.is_some_and(Node::keeps_chosen) {
                ("Keep", "Keep none")
            } else {
                ("Choose", "Choose none")
            };
            commit = Some(verb);
            empty = Some(none);
            let who = if *member == viewer {
                "you".to_owned()
            } else {
                player_name(*member)
            };
            // Everyone chooses their own; only a keep says for whom.
            let question = |what: &str| {
                if *member == d.player && verb == "Choose" {
                    format!("{verb} {what}")
                } else {
                    format!("{verb} {what} for {who}")
                }
            };
            let what = match types.as_slice() {
                [kind] => {
                    let name = kind.to_lowercase();
                    let article = if name.starts_with(['a', 'e']) {
                        "an"
                    } else {
                        "a"
                    };
                    format!("{article} {name}")
                }
                [] => chosen_kinds(node, min, n, |what| {
                    question(what).chars().count() <= PROMPT_LIMIT
                }),
                _ => "one of each type".into(),
            };
            let prompt = question(&what);
            let prompt = match offers::one_place(txn, d) {
                Some(place) => {
                    let full = format!("{prompt} in {place}");
                    if full.chars().count() <= PROMPT_LIMIT {
                        full
                    } else {
                        ctx.detail = Some(format!("In {place}"));
                        prompt
                    }
                }
                None => prompt,
            };
            ctx.detail = both(ctx.detail.take(), node.and_then(offers::rest));
            ("Selection", prompt)
        }
        ResolveObjectChoice | ResolveEntityChoice | ResolveCardChoice | ChooseInspected
        | SeparatePiles => {
            let (prompt, action, none) =
                offers::selection(node, matches!(d.reason, ChooseInspected | SeparatePiles), n);
            if let Some(to) = caption {
                ctx.detail = Some(to.into());
            }
            ctx.detail = both(ctx.detail.take(), node.and_then(offers::rest));
            // CR 608.2c-d: say which of your zones the cards come from.
            let put: Vec<_> = match node.and_then(Node::verb) {
                Some(Verb::Search { player, search }) if action == "Put into play" => {
                    menu::chosen_cards(player, search, action)
                }
                _ => None,
            }
            .into_iter()
            .flatten()
            .flatten()
            .collect();
            let whole = put.iter().find(|p| p.chars().count() <= PROMPT_LIMIT);
            // The button already says where they go, so the zone comes first.
            let from = (whole.is_none() && prompt == offers::PUT_INTO_PLAY)
                .then(|| offers::one_place(txn, d))
                .flatten()
                .and_then(|place| {
                    [
                        format!("Put into play from {place}"),
                        format!("Choose from {place}"),
                    ]
                    .into_iter()
                    .find(|p| p.chars().count() <= PROMPT_LIMIT)
                });
            let prompt = whole.or(from.as_ref()).map_or(prompt, String::as_str);
            if whole.is_none() {
                ctx.detail = both(ctx.detail.take(), put.first().cloned());
            }
            ctx.fate = node.and_then(offers::fate);
            commit = Some(action);
            empty = Some(none);
            let limited = one.is_some_and(|slot| (n as usize) < slot.allowed.len());
            let count = |n: u32| if n == 1 { "one".into() } else { n.to_string() };
            let prompt = if action == "Keep" && limited {
                match min {
                    0 => format!("Choose up to {} to keep", count(n)),
                    _ if min == n => format!("Choose {} to keep", count(n)),
                    _ => format!("Choose {min}–{n} to keep"),
                }
            } else if limited
                && let Some(counted) = node.and_then(|node| offers::counted_action(node, min, n))
            {
                counted
            } else {
                prompt.into()
            };
            ("Selection", prompt)
        }
        ChooseValue { kind } => {
            if matches!(kind, ChooseValueKind::Vote) {
                for label in &mut ctx.candidates {
                    label.text = title(&label.text);
                }
            }
            let merging = offers::merging(txn, viewer, frame);
            let prompt = match kind {
                ChooseValueKind::CounterKind => "Choose a counter kind",
                ChooseValueKind::CreatureType => "Choose a creature type",
                ChooseValueKind::BasicLandType => "Choose a basic land type",
                ChooseValueKind::CardType => "Choose a card type",
                ChooseValueKind::Colors if n > 1 => {
                    commit = Some("Set colours");
                    "Choose colours"
                }
                ChooseValueKind::Colors => "Choose a colour",
                ChooseValueKind::Instruction if pile_choice => {
                    commit = Some("Put in hand");
                    ctx.detail = Some("The other pile goes to the graveyard.".into());
                    "Choose the pile that goes to hand"
                }
                ChooseValueKind::Instruction => match &merging {
                    Some(prompt) => {
                        commit = Some("Merge");
                        ctx.detail = Some("Merge on top of the creature or under it?".into());
                        prompt
                    }
                    None => "Choose an outcome",
                },
                ChooseValueKind::Vote => "Vote for an outcome",
            };
            ("Choice", prompt.into())
        }
        Replacement { affected } => {
            let (mut prompt, action) = offers::replacement(frame);
            for (candidate, label) in d.candidates.iter().zip(&mut ctx.candidates) {
                if let Candidate::Flag {
                    flag: Flag::Decline,
                } = candidate
                {
                    label.text = "Don't replace it".into();
                }
            }
            if let Some(recipient) = affected
                && let Some(hit) = events::damage(txn, viewer, recipient, &mut ctx.candidates)
            {
                prompt = hit;
            }
            if let Some(title) = offers::arranging(txn, viewer, frame)
                .or_else(|| offers::entering(txn, viewer, frame))
            {
                name = Some(title);
            }
            commit = Some(action);
            empty = Some("Don't copy");
            ("Replacement", prompt.into())
        }
        AdditionalCosts => {
            let alternate = txn
                .top()
                .ok()
                .is_some_and(|entry| txn.offers_alternative(entry) == Ok(true));
            commit = Some("Set costs");
            empty = Some(if alternate {
                "Cast normally"
            } else {
                "No extras"
            });
            (
                "Costs",
                if alternate {
                    "How will you cast it?"
                } else {
                    "Choose additional costs"
                }
                .into(),
            )
        }
        ChooseModes => {
            commit = Some("Choose modes");
            empty = Some("No modes");
            ctx.detail = offers::escalate(txn);
            let entwine = slots.len() == 2;
            let min = if entwine { 1 } else { min };
            // A fallback slot counts complete combinations, not modes.
            let combinations = !entwine && d.candidates.iter().any(|row|
                matches!(row, Candidate::Modes { chosen_modes } if !matches!(chosen_modes.as_slice(), [_])));
            let mut prompt = if combinations {
                "Choose modes".into()
            } else if min == n {
                counted("Choose", n, "mode")
            } else {
                format!("Choose {min}–{n} modes")
            };
            if entwine {
                prompt.push_str(" or entwine");
            } else if one.is_some_and(|s| s.repeat) {
                prompt.push_str(" (repeats allowed)");
            }
            ("Modes", prompt)
        }
        // CR 608.2d: a resolving division is among candidates, not targets,
        // and "any number" first names its total.
        Divide if matches!(frame, Frame::Kernel { .. }) => {
            if matches!(d.shape, Shape::Number { .. }) {
                commit = Some("Set amount");
                ("Choice", "Choose how many to divide".into())
            } else {
                commit = Some("Divide");
                (
                    "Choice",
                    offers::divided(node, &d.shape)
                        .unwrap_or_else(|| "Divide among any number".into()),
                )
            }
        }
        Divide => {
            commit = Some("Divide");
            let nodes = txn.program().into_iter().flat_map(|program| {
                program.instructions.iter().map(|step| {
                    let Instruction::Kernel { node, .. } = step;
                    node
                })
            });
            (
                "Targets",
                offers::divided(nodes, &d.shape).unwrap_or_else(|| "Divide among targets".into()),
            )
        }
        AnnounceX => {
            commit = Some("Set X");
            ("Cost", "Choose X".into())
        }
        CounterRemovalCost { counter, .. } => {
            commit = Some("Set amount");
            let label = match rules.map(|r| &r.reason) {
                Some(Reason::CounterRemovalCost { counter, .. }) => counter_name(counter),
                _ => counter.clone(),
            };
            ("Cost", format!("Remove {label} counters"))
        }
        ChosenObjectCost { action } => {
            verb = match action {
                CostChoiceAction::Tap => Some("Tap"),
                CostChoiceAction::Exile { .. } => Some("Exile"),
                _ => None,
            };
            let (prompt, action, none) = match rules.map(|r| &r.reason) {
                Some(Reason::ChosenObjectCost { action }) => {
                    offers::chosen(txn, action, counter_name)
                }
                _ => offers::chosen(txn, action, |s| s.clone()),
            };
            commit = Some(action);
            empty = none;
            ("Cost", prompt)
        }
        ManaCostChoices => {
            commit = Some("Set cost");
            ("Cost", "Choose how to pay".into())
        }
        ManaAbility { .. } => {
            offers::mana_abilities(txn, d, ctx);
            ("Mana", "Choose a mana ability".into())
        }
        ManaColor { .. } => match &d.shape {
            Shape::Distribute { total, .. } => {
                commit = Some("Add mana");
                ("Mana", format!("Split {total} mana"))
            }
            _ => ("Mana", "Choose mana to add".into()),
        },
        Mana { .. } => {
            if let Shape::Pay {
                step: PayStep::Produce { tap_payers, .. },
                ..
            } = &d.shape
                && !tap_payers.is_empty()
            {
                verb = Some(offers::tap_payment(txn));
                if txn.quote_finish_spell_mana(viewer).unwrap_or(false) {
                    commit = verb;
                }
            } else if d.mana_hint == Some(ManaHint::Delve) {
                commit = Some("Delve");
            }
            let prompt = match frame {
                Frame::DeclarationPayment { payment } => {
                    // Only the committed pool and life count for Finish, never
                    // the client's staged activation (CR 508.1i–j, 509.1e–f).
                    ctx.production =
                        payment
                            .payable(txn)
                            .ok()
                            .map(|funded| DeclarationProduction {
                                activate: "Activate".into(),
                                finish: if funded { "Choose spend" } else { "Redeclare" }.into(),
                                exit: !funded,
                            });
                    if txn.state.rules.active == Some(viewer) {
                        "Pay the attack cost"
                    } else {
                        "Pay the block cost"
                    }
                }
                Frame::SpecialAction { .. } => "Fund this special action",
                Frame::ResolutionPayment { .. } => "Pay the resolution cost",
                Frame::Mana { cast } if cast.origin.is_spell() => "Produce mana for this spell",
                _ => "Fund this ability",
            };
            name = payment_title(txn, viewer, frame).or(name);
            ("Payment", prompt.into())
        }
        SpendMana { .. } => {
            commit = Some("Pay");
            name = payment_title(txn, viewer, frame).or(name);
            ("Payment", "Choose mana to spend".into())
        }
    };

    if let Some(limit) = offers::outer_payment_limit(txn, frame, &d.shape) {
        ctx.detail = Some(limit);
    }
    let prompt = match frame {
        Frame::AdditionalCosts { .. } => offers::with_less(txn, prompt),
        _ => prompt,
    };
    ctx.name = name.unwrap_or_else(|| heading.into());
    ctx.prompt = if prompt.chars().count() <= PROMPT_LIMIT {
        prompt
    } else {
        let rest = ctx
            .detail
            .take()
            .filter(|_| matches!(d.reason, ChooseForEach { .. }));
        ctx.detail = both(Some(prompt), rest);
        match &d.reason {
            CounterRemovalCost { .. } => "How many counters to remove?",
            CombatDamage { .. } => "Assign combat damage",
            UntapStep { .. } => "Choose the next untap",
            StayTapped => "Keep it tapped?",
            ChosenObjectCost { .. } => "Choose what pays the cost",
            OptionalEffect => "Use this effect?",
            _ => "Choose cards",
        }
        .into()
    };
    debug_assert!(!ctx.prompt.is_empty() && ctx.prompt.chars().count() <= PROMPT_LIMIT);
    ctx.direction = direction;
    ctx.depth = place;
    if d.cancel {
        let root = txn.underlying_mana_frame(frame).ok();
        ctx.cancel = Some(
            match (root, root.and_then(Frame::announcement)) {
                (_, Some(cast)) if cast.origin.is_spell() => "Cancel cast",
                (_, Some(_)) => "Cancel ability",
                (Some(Frame::SpecialAction { .. }), _) => "Cancel action",
                (Some(Frame::ResolutionPayment { .. }), _) => "Don't pay",
                // CR 508.1, 509.1: the active player attacks; others block.
                (Some(Frame::DeclarationPayment { .. }), _)
                    if txn.state.rules.active == Some(viewer) =>
                {
                    "Cancel attack"
                }
                (Some(Frame::DeclarationPayment { .. }), _) => "Cancel block",
                _ => "Cancel mana",
            }
            .into(),
        );
    }
    let empty_answer = match &d.shape {
        Shape::Pick { .. } if empty.is_some() => Some(Answer::Pick {
            picks: vec![vec![]; slots.len()],
        }),
        Shape::Declare(problem) if empty.is_some() => Some(Answer::Pick {
            picks: vec![vec![]; problem.rows.len()],
        }),
        Shape::Order { min: 0, .. } => {
            empty = Some("Keep order");
            Some(Answer::Order { order: vec![] })
        }
        _ => None,
    };
    if empty_answer.is_some_and(|answer| d.check(&answer).is_ok()) {
        ctx.empty = empty.map(String::from);
    }
    if let Some(action) = verb.or(commit) {
        for (i, (c, label)) in d.candidates.iter().zip(&mut ctx.candidates).enumerate() {
            if Some(i as u32) != subject
                && label.verb.is_none()
                && matches!(
                    c,
                    Candidate::Object { .. } | Candidate::Player { .. } | Candidate::Stack { .. }
                )
            {
                let declared = match &d.shape {
                    Shape::Declare(problem) => (problem.rows.iter())
                        .any(|row| row.subject == i as u32)
                        .then_some(problem.act),
                    _ => None,
                };
                label.verb = Some(
                    match declared {
                        Some(Declaration::Attack) => "Attack with",
                        Some(Declaration::Block) => "Block with",
                        None => action,
                    }
                    .into(),
                );
            }
        }
    }
    // One target per player is a pairing even with one subject left.
    // A choice about a card is still direct.
    let pairing = one.is_some_and(|s| s.subject.is_some())
        && !subject.is_some_and(|i| matches!(d.candidates[i as usize], Candidate::Object { .. }));
    // A pick among cards off the viewer's table (a library, another player's
    // hand, or cards looked at, CR 701.20e) is staged in a panel, so its
    // commit word is published.
    let library = pile_choice
        || matches!(d.reason, ChooseInspected | SeparatePiles)
        || (!d.candidates.is_empty()
            && d.candidates.iter().all(|c| {
                matches!(c, Candidate::Object { object } if txn
                .resolve_handle(viewer, object)
                .ok()
                .and_then(|id| identified_candidate_object(txn, viewer, id))
                .is_some_and(|o| match o.zone {
                    Zone::Library { .. } => true,
                    Zone::Hand { owner } => owner != viewer,
                    _ => false,
                }))
            }));
    if needs_commit(&d.shape, pairing, library) {
        // A question that lacks its word is a gap to fix here, never a reason
        // to refuse the view: without one the seat cannot play on.
        let word = commit.filter(|word| !word.trim().is_empty());
        debug_assert!(word.is_some(), "no commit word for {:?}", d.reason);
        ctx.submit = Some(word.or(verb).unwrap_or("Confirm").into());
    } else if matches!(d.shape, Shape::Pay { .. }) {
        ctx.submit = commit.map(String::from);
    }
    debug_assert!(ctx.candidates.iter().all(|c| !c.text.is_empty()));
    distinguish(txn, d, &mut ctx.candidates);
    let retarget =
        matches!(d.reason, ResolveEntityChoice) && matches!(frame, Frame::ResolutionChoice { .. });
    let shown = retarget
        || slots.len() > 1
        || one.is_some_and(|s| {
            matches!(s.role, SlotRole::Target { .. })
                || s.subject.is_some() && matches!(d.reason, ChosenObjectCost { .. })
        });
    if let Shape::Declare(problem) = &d.shape {
        let labels = declaration_labels(txn, d, problem, &ctx.candidates);
        if labels.len() > 1 || labels.iter().any(|label| label.requirement.is_some()) {
            ctx.slots = labels;
        }
    } else if shown {
        ctx.slots = slot_labels(d, rules, slots, &ctx.candidates);
        if retarget {
            events::originals(txn, d, slots, ctx);
        }
    }
}
