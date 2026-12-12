//! Public reveals (CR 701.20a-b, 608.2c-d), lowered from typed steps by the
//! shared step lowering.
//!
//! * "Reveal the top N cards of your library", a player's hand, or a card an
//!   earlier inspection of the block showed ("reveal it"): a public
//!   [`Node::Inspect`] whose body the block's inspection fold fills with the
//!   later steps that read it ([`inspect`]). A choice among a revealed
//!   library prefix and "the rest" lower in `selection`.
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

fn plain(sentence: &ast::Sentence) -> bool {
    sentence.condition.is_none()
        && sentence.condition_kind.is_none()
        && sentence.bindings.as_ref().is_none_or(Vec::is_empty)
}

/// "Into your graveyard" / "into your hand".
fn own_zone(to: &ast::ZoneRef, kind: ast::Zone) -> bool {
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

/// "Reveal cards from the top of your library until you reveal N [filter]
/// card(s)": the count of found cards and their filter.
fn reveal_until(step: &ast::Effect) -> Option<(u32, &ast::ObjectFilter)> {
    let ast::Effect::ScanLibrary(scan) = step else {
        return None;
    };
    let ast::EffectScanLibrary {
        optional: None,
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
    (matches!(who.as_ref(), ast::PlayerRef::You(_))
        && matches!(
            library.as_ref(),
            ast::ZoneRef {
                zone: ast::Zone::Library,
                owner: Some(owner),
                depth: None,
                position: None,
            } if **owner == Owner::Your
        ))
    .then_some((count, until.matching.as_ref()))
}

/// "Put that card (those cards) [into your hand | onto the battlefield
/// [tapped]] and the rest on the bottom of your library in a random order":
/// where the found cards go.
/// Where the found cards go: `None` for the hand, or whether they enter
/// the battlefield tapped.
fn found_and_rest(next: &ast::Sentence, count: u32) -> Option<Option<bool>> {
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
    let found = plain_move(found)?;
    let rest = plain_move(rest)?;
    let ast::ObjectRef::That(that) = found.what else {
        return None;
    };
    let that_cards = crate::operands::present_fields(&that.filter) == ["cls"]
        && that.filter.cls == Some(ast::ObjectFilterCls::Card)
        && that.plural.is_some() == (count > 1);
    let rest_bottom = matches!(rest.what, ast::ObjectRef::Rest(r)
            if matches!(r.as_ref(), ast::ObjectRefRest { of: None, exclude: None }))
        && rest.order == Some(ast::EffectMoveZoneOrder::Random)
        && rest.tapped.is_none()
        && rest.controller.is_none()
        && rest.who.is_none()
        && library::zone_is(
            rest.to,
            ast::Zone::Library,
            Some(&Owner::Your),
            Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Bottom),
        );
    if !(plain(next) && that_cards && rest_bottom)
        || found.order.is_some()
        || found.controller.is_some()
        || found.who.is_some()
    {
        return None;
    }
    match found.to {
        to if own_zone(to, ast::Zone::Hand) && found.tapped.is_none() => Some(None),
        ast::ZoneRef {
            zone: ast::Zone::Battlefield,
            owner: None,
            depth: None,
            position: None,
        } => Some(Some(found.tapped == Some(true))),
        _ => None,
    }
}

/// CR 701.20a, 401.4, 608.2c: a reveal "until" ending a sentence and the
/// next sentence's simultaneous put of the found cards and of the rest on
/// the bottom of the library in a random order, or `None` when they are not
/// that pair. The rest moves first: no card it names can be affected by a
/// found card entering the battlefield.
pub(crate) fn until_put(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
    next: &ast::Sentence,
) -> Option<Result<Instruction, Failure>> {
    let (count, filter) = reveal_until(step)?;
    let to = found_and_rest(next, count)?;
    Some((|| {
        let filter = lower_card_filter(filter)?;
        let to = match to {
            None => Destination::OwnerHand,
            Some(tapped) => Destination::Battlefield {
                face_down: false,
                controller: kir::PlayerExpr::you(cx.context),
                tapped,
                counters: vec![],
                attacking: None,
            },
        };
        let revealed = |var, except| SetExpr::Revealed {
            var,
            filter: kir::Pred::default(),
            except,
        };
        // CR 701.20a: the found cards are bound inside the revealed prefix.
        let (shown, found) = (cx.vars.bind(), cx.vars.bind());
        Ok(Instruction::Kernel {
            node: Node::Inspect {
                var: shown.id(),
                viewer: kir::PlayerExpr::you(cx.context),
                source: kir::InspectSource::LibraryTop {
                    player: kir::PlayerExpr::you(cx.context),
                    count,
                    until: Some(kir::RevealUntil {
                        filter,
                        found: found.id(),
                    }),
                },
                visibility: kir::InspectVisibility::Public,
                body: Box::new(Node::Seq(vec![
                    Node::Do(Verb::Move {
                        what: revealed(shown.id(), Some(found.id())),
                        to: Destination::OwnerLibraryBottomRandom,
                    }),
                    Node::Do(Verb::Move {
                        what: revealed(found.id(), None),
                        to,
                    }),
                ])),
            },
            source_block: cx.source_block,
        })
    })())
}

/// CR 701.20a-b, 402.3: a player reveals their hand, or "you" reveal a card
/// an earlier inspection of this block looked at ("reveal it"). Every player
/// sees the cards while the instructions that read them resolve, and they
/// stay where they are; the block folds those instructions into the
/// inspection's body. Any other revealer or revealed set rejects by name.
pub(super) fn inspect(cx: &mut StepCx<'_>, step: &ast::Effect) -> Result<Instruction, Failure> {
    uncounted(cx)?;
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
