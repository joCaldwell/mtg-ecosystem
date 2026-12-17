//! Public reveals (CR 701.20a-b, 608.2c-d), lowered from typed steps by the
//! shared step lowering.
//!
//! * "Reveal the top N cards of your library", a player's hand, or a card an
//!   earlier inspection of the block showed ("reveal it"): a public
//!   [`Node::Inspect`] whose body the block's inspection fold fills with the
//!   later steps that read it ([`inspect`]). A choice among a revealed
//!   library prefix and "the rest" lower in `selection`.
//!
//! * "Reveal cards from the top of your library until you reveal N [filter]
//!   card(s)" with every move printed after it, in its sentence or the next
//!   ones: one public library-top [`Node::Inspect`] over those moves
//!   ([`until_put`]).
//!
//! * "[player] reveals the top card of their library. If it's a [filter]
//!   card, [they] put it onto the battlefield": the last step of a sentence
//!   and the whole next sentence, a public library-top [`Node::Inspect`] of one card over a
//!   move of the revealed card matching the filter onto the battlefield
//!   under the revealing player's control (CR 110.2). A card that does not
//!   match stays revealed on top of the library. The revealing player is
//!   "you", or the owner or controller of an announced target, whom the
//!   block account proves "they" names (CR 608.2c); earlier steps of the
//!   sentence lower first ("The owner of target permanent shuffles it into
//!   their library, then reveals the top card of their library", whose
//!   shuffled target is known only by last known information, CR 608.2h).
//!   [`top_card_pair`] keeps the condition with its reveal.
//!
//! Unlike a look (CR 701.20e), every player sees the revealed cards while
//! they stay where they are (CR 701.20a-b). Any other player, library,
//! count, consumer sequence, destination or rider rejects under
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

/// "The top N cards of your library", N fixed and positive.
fn your_prefix(reveal: &ast::EffectReveal) -> Result<u32, Failure> {
    let ast::ObjectRef::LibraryCards(prefix) = reveal.what.as_ref() else {
        return Err(reject("library_prefix"));
    };
    let ast::ObjectRefLibraryCards {
        position,
        count,
        of,
    } = prefix.as_ref();
    let (ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top, ast::Amount::Fixed(count)) =
        (position, count.as_ref())
    else {
        return Err(reject("library_prefix"));
    };
    let ast::ZoneRef {
        zone: ast::Zone::Library,
        owner,
        depth: None,
        position: None,
    } = of.as_ref()
    else {
        return Err(reject("library_owner"));
    };
    if !matches!(reveal.who.as_ref(), ast::PlayerRef::You(_))
        || owner.as_deref() != Some(&Owner::Your)
    {
        return Err(reject("library_owner"));
    }
    u32::try_from(count.value)
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| reject("count"))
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

/// The owner word of the library a one-card reveal names.
fn revealed_library_owner(reveal: &ast::EffectReveal) -> Owner {
    match reveal.who.as_ref() {
        ast::PlayerRef::You(_) => Owner::Your,
        _ => Owner::Their,
    }
}

/// "[player] reveals the top card of their library": one card of the
/// revealing player's own library.
fn top_card(step: &ast::Effect) -> Option<&ast::EffectReveal> {
    let ast::Effect::Reveal(reveal) = step else {
        return None;
    };
    let ast::ObjectRef::LibraryCards(prefix) = reveal.what.as_ref() else {
        return None;
    };
    let own = revealed_library_owner(reveal);
    (step.first_unread_field(&["who", "what"]).is_none()
        && prefix.position == ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top
        && matches!(prefix.count.as_ref(), ast::Amount::Fixed(n) if n.value == 1)
        && matches!(
            prefix.of.as_ref(),
            ast::ZoneRef {
                zone: ast::Zone::Library,
                owner: Some(owner),
                depth: None,
                position: None,
            } if **owner == own
        ))
    .then_some(reveal.as_ref())
}

/// "If it's a [filter] card, [they] put it onto the battlefield (into
/// [their] hand)", with an optional "Otherwise, put that card into [their]
/// hand (graveyard)".
struct ConditionalPut<'a> {
    filter: &'a ast::ObjectFilter,
    /// The player who puts it; `None` for the imperative, which the
    /// ability's controller performs (CR 608.2c).
    putter: Option<&'a ast::PlayerRef>,
    /// `None` onto the battlefield, or the owner word of the printed hand.
    hand: Option<Owner>,
    /// The zone and owner word the card otherwise goes to.
    otherwise: Option<(ast::Zone, Owner)>,
}

fn put_if_card(next: &ast::Sentence) -> Option<ConditionalPut<'_>> {
    let ast::Sentence {
        condition: Some(condition),
        condition_kind: Some(ast::SentenceConditionKind::If),
        condition_position: None,
        otherwise,
        after_conditional: None,
        bindings,
        steps,
    } = next
    else {
        return None;
    };
    let otherwise = match otherwise.as_deref() {
        None => None,
        Some(otherwise) => Some(otherwise_to_hand(otherwise)?),
    };
    let ast::Condition::IsFilter(test) = condition.as_ref() else {
        return None;
    };
    let [movement] = steps.as_slice() else {
        return None;
    };
    let PlainMove {
        what: ast::ObjectRef::It(_),
        to:
            ast::ZoneRef {
                zone: zone @ (ast::Zone::Battlefield | ast::Zone::Hand),
                owner,
                depth: None,
                position: None,
            },
        order: None,
        tapped: None,
        controller: None,
        who,
    } = plain_move(movement)?
    else {
        return None;
    };
    let hand = match (zone, owner) {
        (ast::Zone::Battlefield, None) => None,
        (ast::Zone::Hand, Some(owner)) if who.is_none() => Some((**owner).clone()),
        _ => return None,
    };
    (bindings.as_ref().is_none_or(Vec::is_empty)
        && test.time.is_none()
        && matches!(test.what.as_ref(), ast::ObjectRef::It(_))
        && test.filter.cls == Some(ast::ObjectFilterCls::Card))
    .then_some(ConditionalPut {
        filter: test.filter.as_ref(),
        putter: who,
        hand,
        otherwise,
    })
}

/// CR 608.2c: "Otherwise, put that card into [your/their] hand (graveyard)",
/// read when the test is false: the one revealed card, still in the library,
/// goes to its owner's hand or graveyard. The printed zone and its owner
/// word.
fn otherwise_to_hand(otherwise: &ast::SentenceOtherwise) -> Option<(ast::Zone, Owner)> {
    let [movement] = otherwise.steps.as_slice() else {
        return None;
    };
    let PlainMove {
        what,
        to:
            ast::ZoneRef {
                zone: zone @ (ast::Zone::Hand | ast::Zone::Graveyard),
                owner: Some(owner),
                depth: None,
                position: None,
            },
        order: None,
        tapped: None,
        controller: None,
        who: None,
    } = plain_move(movement)?
    else {
        return None;
    };
    let card = match what {
        ast::ObjectRef::It(_) => true,
        ast::ObjectRef::That(that) => {
            that.plural.is_none() && super::card_result::bare_card_filter(&that.filter)
        }
        _ => false,
    };
    (otherwise.on == ast::SentenceOtherwiseOn::ConditionFalse && card)
        .then(|| (*zone, (**owner).clone()))
}

/// CR 608.2c: a sentence ending in a one-card reveal and the conditional
/// put that tests that card are lowered together, so control leaves the
/// condition with them.
pub(crate) fn top_card_pair(effects: &[ast::Sentence]) -> bool {
    effects
        .windows(2)
        .any(|pair| tests_revealed(&pair[0], &pair[1]))
}

/// `next` is the conditional put of the card `sentence` ends by revealing.
pub(crate) fn tests_revealed(sentence: &ast::Sentence, next: &ast::Sentence) -> bool {
    sentence.steps.last().and_then(top_card).is_some() && put_if_card(next).is_some()
}

/// Lower a one-card reveal and the next sentence's conditional put
/// ([`top_card_pair`]), or `None` when they are not that pair.
pub(crate) fn top_card_put(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
    next: &ast::Sentence,
) -> Option<Result<Instruction, Failure>> {
    let reveal = top_card(step)?;
    let ConditionalPut {
        filter,
        putter,
        hand,
        otherwise,
    } = put_if_card(next)?;
    Some((|| {
        // CR 608.2c: "they" is the revealing player the account proved it
        // names: the owner or controller of an announced target.
        let named = match (reveal.who.as_ref(), putter) {
            (ast::PlayerRef::You(_), None | Some(ast::PlayerRef::You(_))) => true,
            (
                ast::PlayerRef::Owner(relation),
                Some(ast::PlayerRef::They(_) | ast::PlayerRef::ThatPlayer(_)),
            ) => {
                matches!(relation.of.as_ref(), ast::ObjectRef::Target(_))
            }
            (
                ast::PlayerRef::Controller(relation),
                Some(ast::PlayerRef::They(_) | ast::PlayerRef::ThatPlayer(_)),
            ) => matches!(relation.of.as_ref(), ast::ObjectRef::Target(_)),
            _ => false,
        };
        if !named {
            return Err(reject("top_card_player"));
        }
        let player = pilot_player(cx, &reveal.who)?;
        let filter = lower_card_filter(filter)?;
        let own = revealed_library_owner(reveal);
        let to = match hand {
            None => Destination::Battlefield {
                face_down: false,
                controller: player.clone(),
                tapped: false,
                counters: vec![],
                attacking: None,
            },
            Some(hand) if hand == own => Destination::OwnerHand,
            Some(_) => return Err(reject("top_card_put_owner")),
        };
        let shown = cx.vars.bind();
        let put = Node::Do(Verb::Move {
            what: SetExpr::Revealed {
                var: shown.id(),
                filter,
                except: None,
            },
            to,
        });
        // CR 608.2c: otherwise the card, still in the library because the
        // put found no match, goes to the revealing player's own hand or
        // graveyard.
        let body = match otherwise {
            None => put,
            Some((zone, owner)) if owner == own => {
                let to = match zone {
                    ast::Zone::Hand => Destination::OwnerHand,
                    _ => Destination::OwnerGraveyard,
                };
                let rest = SetExpr::Revealed {
                    var: shown.id(),
                    filter: kir::Pred::default(),
                    except: None,
                };
                Node::Seq(vec![put, Node::Do(Verb::Move { what: rest, to })])
            }
            Some(_) => return Err(reject("top_card_otherwise_owner")),
        };
        Ok(Instruction::Kernel {
            node: Node::Inspect {
                var: shown.id(),
                viewer: player.clone(),
                source: kir::InspectSource::LibraryTop {
                    player,
                    count: 1,
                    until: None,
                },
                visibility: kir::InspectVisibility::Public,
                body: Box::new(body),
            },
            source_block: cx.source_block,
        })
    })())
}

/// "[You may] reveal cards from the top of your library until you reveal N
/// [filter] card(s)", or "each opponent reveals cards from the top of their
/// library until they reveal" them.
struct RevealUntil<'a> {
    may: bool,
    opponents: bool,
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
    let opponents = match who.as_ref() {
        ast::PlayerRef::You(_) => false,
        ast::PlayerRef::EachOpponent(_) if optional.is_none() => true,
        _ => return None,
    };
    library::zone_is(
        library,
        ast::Zone::Library,
        Some(owner_word(opponents)),
        None,
    )
    .then_some(RevealUntil {
        may: optional.is_some(),
        opponents,
        count,
        filter: until.matching.as_ref(),
    })
}

/// "Your", or the "their" of each opponent.
fn owner_word(opponents: bool) -> &'static Owner {
    if opponents {
        &Owner::Their
    } else {
        &Owner::Your
    }
}

/// One printed move of the cards a reveal "until" showed (CR 608.2c).
#[derive(Clone, Copy, PartialEq)]
enum Put {
    /// The found cards, into your hand.
    FoundHand,
    /// Exile the single found card, then offer it after the other moves.
    FoundExile,
    CastExiled,
    /// The found cards, onto the battlefield.
    FoundEnters {
        may: bool,
        tapped: bool,
    },
    /// Every revealed card, into your hand.
    AllHand,
    /// Every revealed card, into its owner's graveyard.
    AllGraveyard,
    /// Every revealed card but the found ones, on the bottom of the library
    /// in a random order.
    Rest,
}

/// The moves printed after a reveal "until", in the order they are performed
/// (CR 608.2c), and how many of the `next` sentences print them: `rest` are
/// the steps after it in its own sentence. `None` for any other words.
fn puts(
    reveal: &RevealUntil<'_>,
    rest: &[ast::Effect],
    next: &[&ast::Sentence],
) -> Option<(Vec<Put>, usize)> {
    match (rest, next) {
        ([all], _) => every_card(all, reveal).map(|put| (vec![put], 0)),
        // With several libraries revealed, "that card" is one per player.
        _ if reveal.opponents => None,
        // "Exile that card and put the rest ... You may cast the exiled card".
        ([], [both, cast])
            if reveal.count == 1
                && !reveal.may
                && plain(both)
                && matches!(both.steps.first(), Some(ast::Effect::Exile(_))) =>
        {
            let [exile @ ast::Effect::Exile(hit), rest] = both.steps.as_slice() else {
                return None;
            };
            (exile.first_unread_field(&["what"]).is_none()
                && exile::found_card(&hit.what)
                && rest_bottom(rest)
                && exile::casts_hit(cast))
            .then(|| (vec![Put::FoundExile, Put::Rest, Put::CastExiled], 2))
        }
        // "Put that card [somewhere] and the rest on the bottom": one
        // instruction. The rest moves first: no card it names can be affected
        // by a found card entering the battlefield.
        ([], [both, ..]) if matches!(both.steps.as_slice(), [ast::Effect::Simultaneous(_)]) => {
            Some((vec![Put::Rest, found_and_rest(both, reveal.count)?], 1))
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
            let mut enters = enters.clone();
            enters.optional.take()?;
            let Some(Put::FoundEnters { may: false, tapped }) =
                found_put(&ast::Effect::MoveZone(enters), 1)
            else {
                return None;
            };
            let declined = matches!(
                fallback.condition.as_deref(),
                Some(ast::Condition::YouDont(_))
            ) && fallback.condition_kind == Some(ast::SentenceConditionKind::If)
                && fallback.bindings.as_ref().is_none_or(Vec::is_empty);
            (declined && found_put(hand, 1) == Some(Put::FoundHand) && rest_bottom(rest)).then(
                || {
                    let enters = Put::FoundEnters { may: true, tapped };
                    (vec![enters, Put::FoundHand, Put::Rest], 3)
                },
            )
        }
        _ => None,
    }
}

/// "Put that card (those cards, it) into your hand (onto the battlefield
/// [tapped])", of the `count` found cards.
fn found_put(step: &ast::Effect, count: u32) -> Option<Put> {
    let PlainMove {
        what,
        to,
        order: None,
        tapped,
        controller: None,
        who: None,
    } = plain_move(step)?
    else {
        return None;
    };
    let found = match what {
        ast::ObjectRef::It(_) => count == 1,
        ast::ObjectRef::That(that) => {
            super::card_result::bare_card_filter(&that.filter)
                && that.plural.is_some() == (count > 1)
        }
        _ => false,
    };
    let battlefield = library::zone_is(to, ast::Zone::Battlefield, None, None);
    match tapped {
        _ if !found => None,
        None if own_zone(to, ast::Zone::Hand) => Some(Put::FoundHand),
        tapped if battlefield => Some(Put::FoundEnters {
            may: false,
            tapped: tapped == Some(true),
        }),
        _ => None,
    }
}

/// "Put the rest on the bottom of your library in a random order".
fn rest_bottom(step: &ast::Effect) -> bool {
    matches!(
        plain_move(step),
        Some(PlainMove {
            what: ast::ObjectRef::Rest(rest),
            to,
            order: Some(ast::EffectMoveZoneOrder::Random),
            tapped: None,
            controller: None,
            who: None,
        }) if matches!(rest.as_ref(), ast::ObjectRefRest { of: None, exclude: None })
            && library::zone_is(
                to,
                ast::Zone::Library,
                Some(&Owner::Your),
                Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Bottom),
            )
    )
}

/// "Put all cards revealed this way (those cards) into your hand", or each
/// opponent "puts those cards into their graveyard". After
/// "until you reveal a card", only the revealed cards are several, so "those
/// cards" are all of them; after "until you reveal two cards" the words could
/// mean the found ones.
fn every_card(step: &ast::Effect, reveal: &RevealUntil<'_>) -> Option<Put> {
    let PlainMove {
        what,
        to,
        order: None,
        tapped: None,
        controller: None,
        who,
    } = plain_move(step)?
    else {
        return None;
    };
    let all = match what {
        ast::ObjectRef::All(all) => revealed_this_way(&all.filter),
        ast::ObjectRef::That(that) => {
            reveal.count == 1
                && that.plural.is_some()
                && super::card_result::bare_card_filter(&that.filter)
        }
        _ => false,
    };
    let into = |zone| library::zone_is(to, zone, Some(owner_word(reveal.opponents)), None);
    match who {
        _ if !all => None,
        None if !reveal.opponents && into(ast::Zone::Hand) => Some(Put::AllHand),
        Some(ast::PlayerRef::EachOpponent(_)) if reveal.opponents && into(ast::Zone::Graveyard) => {
            Some(Put::AllGraveyard)
        }
        _ => None,
    }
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
/// where the found cards go.
fn found_and_rest(next: &ast::Sentence, count: u32) -> Option<Put> {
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
    (plain(next) && rest_bottom(rest))
        .then(|| found_put(found, count))
        .flatten()
}

/// CR 608.2c-d: whether a decision printed after a reveal "until" is about
/// the found card, so it is read with the reveal and not peeled off first.
pub(crate) fn until_asks(effects: &[ast::Sentence]) -> bool {
    effects.iter().enumerate().any(|(at, sentence)| {
        if matches!(sentence.steps.as_slice(), [ast::Effect::ScanLibrary(scan)]
            if scan.operation == ast::EffectScanLibraryOperation::Exile)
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
            reads_only(step, &["who", "operation", "library", "until"])?;
            if !rest.is_empty() {
                return Err(super::step("scan-library", "followup"));
            }
            Ok((exile::printed_until(cx, scan, next)?, next.len()))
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
        let player = if reveal.opponents {
            kir::PlayerExpr::OpponentsOf {
                player: Box::new(you.clone()),
            }
        } else {
            you.clone()
        };
        let steps = puts.into_iter().map(|part| {
            Ok(match part {
                // CR 400.7, 608.2c: after a declined or impossible entry the
                // found card is still in the library; one that left it isn't.
                Put::FoundExile => put(found.id(), None, Destination::Exile { counters: vec![] }),
                Put::CastExiled => exile::cast_exiled(kir::Pred::default()),
                Put::FoundHand => put(found.id(), None, Destination::OwnerHand),
                Put::FoundEnters { may, tapped } => {
                    let to = Destination::Battlefield {
                        face_down: false,
                        controller: you.clone(),
                        tapped,
                        counters: vec![],
                        attacking: None,
                    };
                    let enters = put(found.id(), None, to);
                    if may {
                        crate::compose::control::optional(you.clone(), Box::new(enters))?
                    } else {
                        enters
                    }
                }
                Put::AllHand => put(shown.id(), None, Destination::OwnerHand),
                Put::AllGraveyard => put(shown.id(), None, Destination::OwnerGraveyard),
                Put::Rest => put(
                    shown.id(),
                    Some(found.id()),
                    Destination::OwnerLibraryBottomRandom,
                ),
            })
        });
        let node = Node::Inspect {
            var: shown.id(),
            viewer: you.clone(),
            source: kir::InspectSource::LibraryTop {
                player,
                count: reveal.count,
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
fn until_filter(cx: &StepCx<'_>, printed: &ast::ObjectFilter) -> Result<kir::Pred, Failure> {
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

/// CR 701.20a-b, 402.3: a player reveals their hand, or "you" reveal a card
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
        // CR 401.2, 701.20a: the top cards of your library, shown to every
        // player while they stay on top of it.
        let count = your_prefix(revealed)?;
        let you = PlayerExpr::you(cx.context);
        let source = kir::InspectSource::LibraryTop {
            player: you.clone(),
            count,
            until: None,
        };
        (you.clone(), source, you)
    } else if let Some((set, owner)) = referent::inspection(&revealed.what) {
        if !matches!(revealed.who.as_ref(), ast::PlayerRef::You(_)) {
            return Err(reject("revealer"));
        }
        (
            PlayerExpr::you(cx.context),
            kir::InspectSource::Objects { set },
            owner,
        )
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
    let prefix = matches!(source, kir::InspectSource::LibraryTop { .. });
    let var = cx.vars.bind().hold();
    crate::references::inspected(step, var, owner, hand);
    if prefix {
        crate::references::inspected_prefix(var);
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
