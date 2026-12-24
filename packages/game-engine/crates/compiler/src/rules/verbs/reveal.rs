//! Public reveals (CR 701.20a-b, 608.2c-d), lowered from typed steps by the
//! shared step lowering.
//!
//! * "Reveal the top N cards of your library", a player's hand, a card at
//!   random from it, or a card an earlier inspection of the block showed
//!   ("reveal it"), by you or another player: a public
//!   [`Node::Inspect`] whose body the block's inspection fold fills with the
//!   later steps that read it ([`inspect`]). A choice among a revealed
//!   library prefix and "the rest" lower in `selection`.
//!
//! * "Reveal cards from the top of your library until you reveal N [filter]
//!   card(s)" with every move printed after it, in its sentence or the next
//!   ones: one public library-top [`Node::Inspect`] over those moves
//!   ([`until_put`]).
//!
//! Unlike a look (CR 701.20e), every player sees the revealed cards while
//! they stay where they are (CR 701.20a-b). Any other library, count, consumer sequence, destination or rider rejects under
//! `verb:reveal:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
use kir::{Destination, Node, SetExpr};

fn reject(detail: &str) -> Failure {
    step("reveal", detail)
}

/// CR 401.1, 608.2c, 608.2h: the top N or X cards of the library of the
/// player who reveals them, or of one whose cards you reveal. "Their" library
/// is resolved through the account even after a shuffle.
fn library_prefix(
    cx: &mut StepCx<'_>,
    reveal: &ast::EffectReveal,
) -> Result<(PlayerExpr, kir::Amount), Failure> {
    let ast::ObjectRef::LibraryCards(prefix) = reveal.what.as_ref() else {
        return Err(reject("library_prefix"));
    };
    let ast::ObjectRefLibraryCards {
        position,
        count,
        of,
    } = prefix.as_ref();
    if *position != ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top {
        return Err(reject("library_prefix"));
    }
    let ast::ZoneRef {
        zone: ast::Zone::Library,
        owner,
        depth: None,
        position: None,
    } = of.as_ref()
    else {
        return Err(reject("library_owner"));
    };
    let player = match (reveal.who.as_ref(), owner.as_deref()) {
        (ast::PlayerRef::You(_), Some(Owner::Your)) => PlayerExpr::you(cx.context),
        (ast::PlayerRef::You(_), Some(Owner::PlayerRef(of))) => pilot_player(cx, of)?,
        (who, Some(Owner::Their)) => {
            use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};
            // The possessive names the player evaluated at this reveal's
            // "who", by its path, or the same player the account resolved.
            let same = references::library_owner(&reveal.what)
                .zip(references::player_path(who))
                .is_some_and(|(owner, path)| {
                    matches!(owner.entry, RefEntry::Ref(row)
                    if matches!(row.r#ref.as_ref(), ResolvedRef::StepResult(result)
                        if result.role == StepResultRole::Selection && result.step == path))
                });
            let player = pilot_player(cx, who)?;
            if !same && !referent::mover_matches(cx, who, &player, &reveal.what)? {
                return Err(reject("library_owner"));
            }
            player
        }
        _ => return Err(reject("library_owner")),
    };
    if player.is_group() {
        return Err(reject("library_owner"));
    }
    let count = look::prefix_count(cx, count)?;
    Ok((player, count))
}

pub(super) fn plain(sentence: &ast::Sentence) -> bool {
    sentence.condition_position.is_none()
        && sentence.otherwise.is_none()
        && sentence.after_conditional.is_none()
        && sentence.condition.is_none()
        && sentence.condition_kind.is_none()
        && sentence.bindings.as_ref().is_none_or(Vec::is_empty)
}

/// "Into your graveyard" / "into your hand".
pub(super) fn own_zone(to: &ast::ZoneRef, kind: ast::Zone) -> bool {
    matches!(
        to,
        ast::ZoneRef {
            zone,
            owner: Some(owner),
            depth: None,
            position: None,
        } if *zone == kind && **owner == Owner::Your
    )
}

/// Who reveals cards "until": you, each opponent at once, or one other
/// player.
#[derive(Clone, Copy, PartialEq)]
enum Revealer<'a> {
    You,
    Opponents,
    Player(&'a ast::PlayerRef),
}

/// "[You may] reveal cards from the top of your library until you reveal N
/// [filter] card(s)", or another player or each opponent "reveals cards from
/// the top of their library until they reveal" them.
struct RevealUntil<'a> {
    may: bool,
    who: Revealer<'a>,
    count: u32,
    filter: &'a ast::ObjectFilter,
}

fn reveal_until(step: &ast::Effect) -> Option<RevealUntil<'_>> {
    let ast::Effect::ScanLibrary(scan) = step else {
        return None;
    };
    let ast::EffectScanLibrary {
        optional,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        who,
        operation: ast::EffectScanLibraryOperation::Reveal,
        library,
        until,
    } = scan.as_ref()
    else {
        return None;
    };
    let ast::Amount::Fixed(count) = until.count.as_ref() else {
        return None;
    };
    let count = u32::try_from(count.value).ok().filter(|n| *n > 0)?;
    let who = match who.as_ref() {
        ast::PlayerRef::You(_) => Revealer::You,
        _ if optional.is_some() => return None,
        ast::PlayerRef::EachOpponent(_) => Revealer::Opponents,
        who @ (ast::PlayerRef::TargetPlayer(_)
        | ast::PlayerRef::TargetOpponent(_)
        | ast::PlayerRef::ThatPlayer(_)
        | ast::PlayerRef::DefendingPlayer(_)
        | ast::PlayerRef::Controller(_)
        | ast::PlayerRef::Owner(_)) => Revealer::Player(who),
        _ => return None,
    };
    library::zone_is(library, ast::Zone::Library, Some(owner_word(who)), None).then_some(
        RevealUntil {
            may: optional.is_some(),
            who,
            count,
            filter: until.matching.as_ref(),
        },
    )
}

/// "Your", or another player's "their".
fn owner_word(who: Revealer<'_>) -> &'static Owner {
    match who {
        Revealer::You => &Owner::Your,
        _ => &Owner::Their,
    }
}

/// The zone of their owner where several revealed cards go (CR 400.3).
#[derive(Clone, Copy, PartialEq)]
enum Pile {
    Hand,
    Graveyard,
    /// On the bottom of the library in a random order.
    Bottom,
}

/// One printed move of the cards a reveal "until" showed (CR 608.2c).
#[derive(Clone, Copy, PartialEq)]
enum Put<'a> {
    /// The found cards, into your hand.
    FoundHand,
    /// Exile the single found card, then offer it after the other moves.
    FoundExile,
    CastExiled,
    /// The found cards, onto the battlefield under your control.
    FoundEnters {
        may: bool,
        how: &'a ast::EffectMoveZone,
    },
    /// Every revealed card.
    All(Pile),
    /// Every revealed card but the found ones.
    Rest(Pile),
}

/// The moves printed after a reveal "until", in the order they are performed
/// (CR 608.2c), and how many of the `next` sentences print them: `rest` are
/// the steps after it in its own sentence. `None` for any other words.
fn puts<'a>(
    reveal: &RevealUntil<'_>,
    rest: &'a [ast::Effect],
    next: &[&'a ast::Sentence],
) -> Option<(Vec<Put<'a>>, usize)> {
    match (rest, next) {
        ([all], _) => every_card(all, reveal).map(|put| (vec![put], 0)),
        ([], [all, ..])
            if plain(all)
                && let [all] = all.steps.as_slice()
                && let Some(put) = every_card(all, reveal) =>
        {
            Some((vec![put], 1))
        }
        // With several libraries revealed, "that card" is one per player.
        _ if reveal.who == Revealer::Opponents => None,
        // "Exile that card and put the rest ... You may cast the exiled card".
        ([], [both, cast])
            if reveal.count == 1
                && reveal.who == Revealer::You
                && !reveal.may
                && plain(both)
                && matches!(both.steps.first(), Some(ast::Effect::Exile(_))) =>
        {
            let [exile @ ast::Effect::Exile(hit), rest] = both.steps.as_slice() else {
                return None;
            };
            (exile.first_unread_field(&["what"]).is_none()
                && found_card(&hit.what, reveal)
                && rest_put(rest, reveal) == Some(Pile::Bottom)
                && exile::casts_hit(cast))
            .then(|| {
                let puts = vec![Put::FoundExile, Put::Rest(Pile::Bottom), Put::CastExiled];
                (puts, 2)
            })
        }
        // "Put that card [somewhere] and the rest on the bottom": one
        // instruction. The rest moves first: no card it names can be affected
        // by a found card entering the battlefield.
        ([], [both, ..]) if matches!(both.steps.as_slice(), [ast::Effect::Simultaneous(_)]) => {
            let (found, rest) = found_and_rest(both, reveal)?;
            Some((vec![Put::Rest(rest), found], 1))
        }
        // "Put that card [somewhere], then put the rest [somewhere]", in
        // either order.
        ([], [both, ..])
            if plain(both)
                && let [first, second] = both.steps.as_slice() =>
        {
            let puts = match (found_put(first, reveal), rest_put(second, reveal)) {
                (Some(found), Some(rest)) => vec![found, Put::Rest(rest)],
                _ => vec![
                    Put::Rest(rest_put(first, reveal)?),
                    found_put(second, reveal)?,
                ],
            };
            Some((puts, 1))
        }
        // "You may put that card onto the battlefield. If you don't, put it
        // into your hand. Put the rest on the bottom".
        ([], [may, fallback, rest, ..]) if reveal.count == 1 && plain(may) && plain(rest) => {
            let ([ast::Effect::MoveZone(enters)], [hand], [rest]) = (
                may.steps.as_slice(),
                fallback.steps.as_slice(),
                rest.steps.as_slice(),
            ) else {
                return None;
            };
            enters.optional?;
            let declined = matches!(
                fallback.condition.as_deref(),
                Some(ast::Condition::YouDont(_))
            ) && fallback.condition_kind == Some(ast::SentenceConditionKind::If)
                && fallback.bindings.as_ref().is_none_or(Vec::is_empty);
            (declined
                && enters_found(enters, reveal)
                && found_put(hand, reveal) == Some(Put::FoundHand)
                && rest_put(rest, reveal) == Some(Pile::Bottom))
            .then(|| {
                let enters = Put::FoundEnters {
                    may: true,
                    how: enters,
                };
                (vec![enters, Put::FoundHand, Put::Rest(Pile::Bottom)], 3)
            })
        }
        _ => None,
    }
}

/// "It", "that card" or "those cards", matching the printed number, or the
/// words it was found by ("the creature card").
fn found_card(what: &ast::ObjectRef, reveal: &RevealUntil<'_>) -> bool {
    match what {
        ast::ObjectRef::It(_) => reveal.count == 1,
        ast::ObjectRef::That(that) => {
            (super::card_result::bare_card_filter(&that.filter) || *that.filter == *reveal.filter)
                && that.plural.is_some() == (reveal.count > 1)
        }
        _ => false,
    }
}

/// Whether a move puts the found cards onto the battlefield under your
/// control (CR 110.2a): printed so when another player revealed them.
fn enters_found(movement: &ast::EffectMoveZone, reveal: &RevealUntil<'_>) -> bool {
    let ast::EffectMoveZone {
        optional: _,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        what,
        to,
        from: None,
        tapped: None | Some(true),
        controller,
        order: None,
        who,
        entry: _,
    } = movement
    else {
        return false;
    };
    found_card(what, reveal)
        && matches!(who.as_deref(), None | Some(ast::PlayerRef::You(_)))
        && library::zone_is(to, ast::Zone::Battlefield, None, None)
        && match controller {
            Some(ast::EffectMoveZoneController::You) => true,
            None => reveal.who == Revealer::You,
            Some(_) => false,
        }
}

/// "Put that card (those cards, it) into your hand (onto the battlefield
/// [tapped])".
fn found_put<'a>(step: &'a ast::Effect, reveal: &RevealUntil<'_>) -> Option<Put<'a>> {
    let ast::Effect::MoveZone(movement) = step else {
        return None;
    };
    if movement.optional.is_none() && enters_found(movement, reveal) {
        return Some(Put::FoundEnters {
            may: false,
            how: movement,
        });
    }
    matches!(plain_move(step)?, PlainMove {
        what,
        to,
        order: None,
        tapped: None,
        controller: None,
        who: None,
    } if found_card(what, reveal) && own_zone(to, ast::Zone::Hand))
    .then_some(Put::FoundHand)
}

/// Where a move of several revealed cards puts them. Whoever moves them, a
/// card goes to its owner's zone (CR 400.3).
fn pile<'a>(step: &'a ast::Effect, reveal: &RevealUntil<'_>) -> Option<(&'a ast::ObjectRef, Pile)> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Bottom;
    let PlainMove {
        what,
        to,
        order,
        tapped: None,
        controller: None,
        who,
    } = plain_move(step)?
    else {
        return None;
    };
    let word = Some(owner_word(reveal.who));
    let into = |zone, at| library::zone_is(to, zone, word, at);
    let pile = match order {
        None if into(ast::Zone::Hand, None) => Pile::Hand,
        None if into(ast::Zone::Graveyard, None) => Pile::Graveyard,
        Some(ast::EffectMoveZoneOrder::Random) if into(ast::Zone::Library, Some(Bottom)) => {
            Pile::Bottom
        }
        _ => return None,
    };
    let mover = match (reveal.who, who) {
        (_, None) => reveal.who != Revealer::Opponents,
        (Revealer::You, Some(_)) => false,
        (Revealer::Opponents, Some(who)) => matches!(who, ast::PlayerRef::EachOpponent(_)),
        (Revealer::Player(revealer), Some(who)) => {
            who == revealer
                || matches!(who, ast::PlayerRef::ThatPlayer(_) | ast::PlayerRef::They(_))
        }
    };
    mover.then_some((what, pile))
}

/// "Put the rest on the bottom of your library in a random order", or "all
/// noncreature cards revealed this way" after "until they reveal a creature
/// card".
fn rest_put(step: &ast::Effect, reveal: &RevealUntil<'_>) -> Option<Pile> {
    let (what, pile) = pile(step, reveal)?;
    let rest = match what {
        ast::ObjectRef::Rest(rest) => {
            matches!(
                rest.as_ref(),
                ast::ObjectRefRest {
                    of: None,
                    exclude: None
                }
            )
        }
        ast::ObjectRef::All(all) => {
            let mut unlike = (*all.filter).clone();
            let mut found = reveal.filter.clone();
            let other = unlike.non_types.take();
            other.is_some() && other == found.types.take() && {
                let same = unlike.relation.take();
                unlike == found && {
                    let mut named = found;
                    named.relation = same;
                    revealed_this_way(&named)
                }
            }
        }
        _ => false,
    };
    rest.then_some(pile)
}

/// "Put all cards revealed this way (those cards) into your hand", or other
/// players put "those cards" into their graveyard. After "until you reveal a
/// card", only the revealed cards are several, so "those cards" are all of
/// them; after "until you reveal two cards" the words could mean the found
/// ones.
fn every_card(step: &ast::Effect, reveal: &RevealUntil<'_>) -> Option<Put<'static>> {
    let (what, pile) = pile(step, reveal)?;
    let all = match what {
        ast::ObjectRef::All(all) => revealed_this_way(&all.filter),
        ast::ObjectRef::That(that) => {
            reveal.count == 1
                && that.plural.is_some()
                && super::card_result::bare_card_filter(&that.filter)
        }
        _ => false,
    };
    all.then_some(Put::All(pile))
}

/// "Cards revealed this way", nothing else printed.
fn revealed_this_way(filter: &ast::ObjectFilter) -> bool {
    crate::operands::present_fields(filter) == ["cls", "relation"]
        && filter.cls == Some(ast::ObjectFilterCls::Card)
        && matches!(filter.relation.as_deref(), Some(ast::ObjectRelation::EventResult(result))
            if result.event == ast::ObjectRelationEventResultEvent::Reveal
                && result.scope == ast::ObjectRelationEventResultScope::ThisWay
                && result.who.is_none()
                && result.period.is_none())
}

/// "Put that card (those cards) [into your hand | onto the battlefield
/// [tapped]] and the rest on the bottom of your library in a random order":
/// where the found cards and the rest go.
fn found_and_rest<'a>(
    next: &'a ast::Sentence,
    reveal: &RevealUntil<'_>,
) -> Option<(Put<'a>, Pile)> {
    let [ast::Effect::Simultaneous(group)] = next.steps.as_slice() else {
        return None;
    };
    let ast::EffectSimultaneous {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        steps,
    } = group.as_ref()
    else {
        return None;
    };
    let [found, rest] = steps.as_slice() else {
        return None;
    };
    let rest = rest_put(rest, reveal)?;
    plain(next).then_some((found_put(found, reveal)?, rest))
}

/// CR 608.2c-d: whether a decision printed after a library scan is about
/// the found card, so it is read with the reveal and not peeled off first.
pub(crate) fn until_asks(effects: &[ast::Sentence]) -> bool {
    effects.iter().enumerate().any(|(at, sentence)| {
        if matches!(sentence.steps.as_slice(), [ast::Effect::ScanLibrary(scan)]
            if scan.operation == ast::EffectScanLibraryOperation::Exile)
            && effects.get(at + 1).is_some_and(exile::casts_hit)
        {
            return true;
        }
        let next: Vec<_> = effects[at + 1..].iter().collect();
        sentence
            .steps
            .last()
            .and_then(reveal_until)
            .and_then(|reveal| puts(&reveal, &[], &next))
            .is_some_and(|(puts, _)| {
                puts.iter()
                    .any(|put| matches!(put, Put::FoundEnters { may: true, .. } | Put::CastExiled))
            })
    })
}

/// CR 701.20a, 401.4, 608.2c: a reveal "until", the moves the words after it
/// print ([`puts`]), and how many of the `next` sentences they take; `None`
/// when the words are no such moves. A library without enough matching cards
/// is revealed whole and the moves are still performed.
pub(crate) fn until_put(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
    rest: &[ast::Effect],
    next: &[&ast::Sentence],
) -> Option<Result<(Instruction, usize), Failure>> {
    if let ast::Effect::ScanLibrary(scan) = step
        && scan.operation == ast::EffectScanLibraryOperation::Exile
    {
        return Some((|| {
            if !rest.is_empty() {
                return Err(super::step("scan-library", "followup"));
            }
            Ok((exile::printed_until(cx, step, next)?, next.len()))
        })());
    }
    let reveal = reveal_until(step)?;
    let (puts, sentences) = puts(&reveal, rest, next)?;
    Some((|| {
        let filter = until_filter(cx, reveal.filter)?;
        let you = kir::PlayerExpr::you(cx.context);
        // CR 701.20a: the found cards are bound inside the revealed prefix.
        let (shown, found) = (cx.vars.bind(), cx.vars.bind());
        let put = |var, except, to| {
            Node::Do(Verb::Move {
                what: SetExpr::Revealed {
                    var,
                    filter: kir::Pred::default(),
                    except,
                },
                to,
            })
        };
        // CR 608.2e: every opponent reveals, then all the cards move at once.
        let player = match reveal.who {
            Revealer::You => you.clone(),
            Revealer::Opponents => kir::PlayerExpr::opponents(cx.context),
            Revealer::Player(who) => pilot_player(cx, who)?,
        };
        let place = |pile| match pile {
            Pile::Hand => Destination::OwnerHand,
            Pile::Graveyard => Destination::OwnerGraveyard,
            Pile::Bottom => Destination::bottom_at_random(),
        };
        let cast = puts.iter().any(|put| matches!(put, Put::CastExiled));
        let exiled = cx.free_name();
        let steps = puts.into_iter().map(|part| {
            Ok(match part {
                // CR 400.7, 608.2c: after a declined or impossible entry the
                // found card is still in the library; one that left it isn't.
                Put::FoundHand => put(found.id(), None, Destination::OwnerHand),
                Put::FoundEnters { may, how } => {
                    let (tapped, entry) = (how.tapped == Some(true), how.entry.as_deref());
                    let to = moving::arrival(cx, you.clone(), tapped, entry)?;
                    let enters = put(found.id(), None, to);
                    if may {
                        crate::compose::control::optional(you.clone(), Box::new(enters))?
                    } else {
                        enters
                    }
                }
                Put::FoundExile => {
                    let exile = put(found.id(), None, Destination::exile());
                    if cast { exile.keep(exiled) } else { exile }
                }
                Put::CastExiled => exile::cast_exiled(exiled, kir::Pred::default()),
                Put::All(pile) => put(shown.id(), None, place(pile)),
                Put::Rest(pile) => put(shown.id(), Some(found.id()), place(pile)),
            })
        });
        let node = Node::Inspect {
            var: shown.id(),
            viewer: you.clone(),
            source: kir::InspectSource::LibraryTop {
                player,
                count: kir::Amount::fixed(i64::from(reveal.count)),
                until: Some(kir::RevealUntil {
                    filter,
                    found: found.id(),
                }),
            },
            visibility: kir::InspectVisibility::Public,
            body: Box::new(Node::Seq(steps.collect::<Result<_, Failure>>()?)),
        };
        // CR 603.5, 608.2d: a declined reveal shows nothing.
        let node = if reveal.may {
            crate::compose::control::optional(you, Box::new(node))?
        } else {
            node
        };
        let source_block = cx.source_block;
        Ok((Instruction::Kernel { node, source_block }, sentences))
    })())
}

/// The filter a reveal "until" tests: a library card's printed
/// characteristics, and one it shares with an object named before the reveal
/// (CR 205.3m, 608.2h).
fn until_filter(cx: &mut StepCx<'_>, printed: &ast::ObjectFilter) -> Result<kir::Pred, Failure> {
    let mut plain = printed.clone();
    let shared = crate::operands::shared_value(printed, &mut plain, |what| {
        let object = referent::resolve(cx, what)?;
        Ok(SetExpr::One { object })
    })?;
    if shared.is_none() {
        return lower_card_filter(printed);
    }
    let mut filter = lower_card_filter(&plain)?;
    filter.0.extend(shared);
    Ok(filter)
}

/// CR 701.20a-b, 402.3: a player reveals their hand or cards at random from
/// it, or "you" reveal a card
/// an earlier inspection of this block looked at ("reveal it"). Every player
/// sees the cards while the instructions that read them resolve, and they
/// stay where they are; the block folds those instructions into the
/// inspection's body. Any other revealer or revealed set rejects by name.
pub(super) fn inspect(cx: &mut StepCx<'_>, step: &ast::Effect) -> Result<Instruction, Failure> {
    let ast::Effect::Reveal(revealed) = step else {
        return Err(reject("unlowered"));
    };
    reads_only(step, &["who", "what"])?;
    let (viewer, source, owner) = if let ast::ObjectRef::LibraryCards(_) = revealed.what.as_ref() {
        // CR 401.2, 701.20a: a library prefix, shown to every
        // player while they stay on top of it.
        let (player, count) = library_prefix(cx, revealed)?;
        let source = kir::InspectSource::LibraryTop {
            player: player.clone(),
            count,
            until: None,
        };
        (player.clone(), source, player)
    } else if let Some((set, owner)) = referent::inspection(&revealed.what) {
        if !matches!(revealed.who.as_ref(), ast::PlayerRef::You(_)) {
            return Err(reject("revealer"));
        }
        (
            PlayerExpr::you(cx.context),
            kir::InspectSource::Objects { set },
            owner,
        )
    } else if let ast::ObjectRef::Filter(picked) = revealed.what.as_ref()
        && picked.random.is_some()
    {
        return random_hand_cards(cx, step, revealed, picked);
    } else if revealers_hand(&revealed.what) {
        let player = pilot_player(cx, &revealed.who)?;
        let source = kir::InspectSource::Hand {
            player: player.clone(),
        };
        (player.clone(), source, player)
    } else {
        return Err(reject("unlowered"));
    };
    let hand = matches!(source, kir::InspectSource::Hand { .. });
    let var = cx.vars.bind().hold();
    crate::references::inspected(step, var, owner, hand);
    if let kir::InspectSource::LibraryTop { count, .. } = &source {
        crate::references::inspected_prefix(var, count);
    }
    Ok(Instruction::Kernel {
        node: Node::Inspect {
            var,
            viewer,
            source,
            visibility: kir::InspectVisibility::Public,
            body: Box::new(Node::Seq(vec![])),
        },
        source_block: cx.source_block,
    })
}

/// CR 701.9b, 701.20a: a player reveals cards at random from their hand:
/// chance picks them, unseen by anyone, and then every player sees them.
fn random_hand_cards(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
    revealed: &ast::EffectReveal,
    picked: &ast::ObjectRefFilter,
) -> Result<Instruction, Failure> {
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to: None,
        group_constraints: None,
        random: Some(_),
    } = picked
    else {
        return Err(reject("random"));
    };
    let player = pilot_player(cx, &revealed.who)?;
    let whole = crate::operands::present_fields(filter) == ["cls", "zone"]
        && filter.cls == Some(ast::ObjectFilterCls::Card)
        && (filter.zone.as_deref()).is_some_and(|zone| zone.zone == ast::Zone::Hand);
    if !whole
        || player.is_group()
        || !referent::mover_matches(cx, &revealed.who, &player, &revealed.what)?
    {
        return Err(reject("random"));
    }
    let count = kir::Amount::fixed(i64::from(look::count(count)?));
    let (pick, var) = (cx.vars.bind().hold(), cx.vars.bind().hold());
    references::inspected(step, var, player.clone(), true);
    Ok(Instruction::Kernel {
        node: Node::Choose {
            var: pick,
            chooser: kir::ChoiceBy::Random {
                player: PlayerExpr::you(cx.context),
            },
            domain: kir::ChoiceDomain::Objects {
                set: SetExpr::Matching {
                    zone: kir::ZoneExpr::Hand { of: player.clone() },
                    filter: kir::Pred::default(),
                },
                minimum: count.clone(),
                maximum: count,
            },
            body: Box::new(Node::Inspect {
                var,
                viewer: player,
                source: kir::InspectSource::Objects {
                    set: SetExpr::Pool {
                        pool: Ref::BoundVar { id: pick },
                    },
                },
                visibility: kir::InspectVisibility::Public,
                body: Box::new(Node::Seq(vec![])),
            }),
        },
        source_block: cx.source_block,
    })
}

/// "Their hand": every card in the revealing player's hand, and nothing
/// else printed.
fn revealers_hand(what: &ast::ObjectRef) -> bool {
    let ast::ObjectRef::All(all) = what else {
        return false;
    };
    let filter = &all.filter;
    crate::operands::present_fields(filter) == ["cls", "zone"]
        && filter.cls == Some(ast::ObjectFilterCls::Card)
        && filter.zone.as_ref().is_some_and(|zone| {
            matches!(
                &**zone,
                ast::ZoneRef {
                    zone: ast::Zone::Hand,
                    position: None,
                    depth: None,
                    owner: Some(owner),
                } if **owner == Owner::Their
            )
        })
}
