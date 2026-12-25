//! "Search", "shuffle", "scry" and "surveil" (CR 701.22-701.25).
//!
//! * Search one player's zones: a [`kir::Search`] whose body the block's
//!   inspection fold fills with the later steps that read the found cards. They
//!   can be one filtered set, a printed extraction group, cards with different
//!   names or cards that share a land type.
//! * Shuffle your library alone: `Shuffle`. It leaves out the shown cards a
//!   later step moves (CR 701.24b). Shuffle a source, event card,
//!   announced objects or a graveyard into the owners’ libraries: `Move`.
//! * Scry or surveil a fixed positive number: `PartitionLibraryTop`.
//!
//! Other search arrangements reject under `verb:search:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::compose::vars::ids_in;
use crate::references::Shown;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition as Position;

fn search_error(detail: &str) -> Failure {
    step("search", detail)
}

/// CR 701.22a, 701.25a: "scry N" / "surveil N" by the controller. A bound
/// X ("where X is ...") is read as the step is performed (CR 608.2h); a
/// count of 0 is no event (CR 701.22b, 701.25c).
pub(super) fn look(
    cx: &mut StepCx<'_>,
    amount: &ast::Amount,
    surveil: bool,
) -> Result<Instruction, Failure> {
    let effect = if surveil { "surveil" } else { "scry" };
    let amount = match amount {
        ast::Amount::Fixed(n) if n.value >= 1 && u32::try_from(n.value).is_ok() => {
            Amount::fixed(n.value)
        }
        ast::Amount::Fixed(_) => return Err(step(effect, "amount")),
        ast::Amount::X(_) => match cx.bound_x()? {
            Some(bound) => bound,
            None => return Err(operand("amount", variant(amount))),
        },
        other => return Err(operand("amount", variant(other))),
    };
    let player = PlayerExpr::you(cx.context);
    let destination = if surveil {
        kir::LibraryPartitionDestination::Graveyard
    } else {
        kir::LibraryPartitionDestination::Bottom
    };
    Ok(cx.act(Verb::PartitionLibraryTop {
        player,
        amount,
        destination,
    }))
}

/// CR 701.23a: a player searches zones for cards that only they see. What
/// later steps do with the cards found is theirs to say.
pub(super) fn search(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    searched: &ast::EffectSearch,
) -> Result<Instruction, Failure> {
    reads_only(s, &["who", "zones", "for"])?;
    let player = searcher(cx, &searched.who)?;
    let (of, zones) = searched_zones(cx, &searched.zones, &player)?;
    let some_zones = searched.zones.selection == ast::SearchZonesSelection::OneOrMore;
    if some_zones && of != player {
        return Err(search_error("zones"));
    }
    let announced = cx.x.is_none();
    let Found {
        filter,
        maximum,
        up_to,
        together,
    } = found(cx, &searched.r#for, announced)?;
    // CR 107.3, 608.2h: "up to X ..., where X is ..." reads the sentence's
    // bound X (or the announced X) once, when the search begins.
    let maximum = match maximum {
        Maximum::Printed(printed) => Some(Amount::fixed(printed)),
        // CR 608.2c: "up to that many", what an earlier step really did.
        Maximum::Counted(that_many) if up_to => Some(card_result::counted(cx, that_many)?),
        Maximum::Counted(_) => return Err(search_error("count")),
        Maximum::X => Some(cx.bound_x()?.unwrap_or_else(Amount::announced_x)),
        Maximum::All => None,
    };
    // The search binds its cards around what its number and filter say, so it
    // takes names they don't use.
    let used = ids_in(&(&maximum, &filter, &together, &player, &of));
    let vars = [(); 3].map(|()| cx.vars.bind_around(&used).hold());
    let maximum = maximum.unwrap_or_else(|| Amount::Count {
        set: SetExpr::shown(vars[0], filter.clone()),
    });
    let shown = Shown::new(vars[1], of.clone())
        .seen_by(Some(player.clone()))
        .found_by(&searched.who);
    crate::references::shows(s, "/for", shown.counted(&maximum));
    let search = kir::Search {
        by: player.clone(),
        of,
        zones,
        filter,
        minimum: match up_to {
            true => Amount::fixed(0),
            false => maximum.clone(),
        },
        maximum,
        together,
        reveal: false,
    };
    let node = search.found(vars, |_| kir::Node::Seq(vec![]));
    Ok(Instruction::Kernel {
        node: match some_zones {
            true => choose_zones(cx, player, node),
            false => node,
        },
        source_block: cx.source_block,
    })
}

/// CR 701.23a: whose zones are searched, all one player's or each searcher's
/// own.
fn searched_zones(
    cx: &mut StepCx<'_>,
    zones: &ast::SearchZones,
    player: &PlayerExpr,
) -> Result<(PlayerExpr, Vec<kir::SearchZone>), Failure> {
    let (mut of, mut out) = (None, vec![]);
    if zones.selection == ast::SearchZonesSelection::One {
        return Err(search_error("zones"));
    }
    for zone in &zones.of {
        let ast::ZoneRef {
            zone,
            position: None,
            depth: None,
            owner: Some(owner),
        } = zone
        else {
            return Err(search_error("zones"));
        };
        out.push(match zone {
            ast::Zone::Library => kir::SearchZone::Library,
            ast::Zone::Hand => kir::SearchZone::Hand,
            ast::Zone::Graveyard => kir::SearchZone::Graveyard,
            _ => return Err(search_error("zones")),
        });
        let owner = match &**owner {
            Owner::Your if player.is_you() => player.clone(),
            Owner::Their if !player.is_you() => player.clone(),
            Owner::PlayerRef(owner) => searcher(cx, owner)?,
            Owner::ThatPlayer => {
                moving::whose(cx, Some(owner), crate::references::possessive(Some(owner)))?
                    .ok_or_else(|| search_error("zones"))?
            }
            _ => return Err(search_error("zones")),
        };
        if owner.is_group() && owner != *player
            || of.replace(owner.clone()).is_some_and(|of| of != owner)
        {
            return Err(search_error("zones"));
        }
    }
    Ok((of.ok_or_else(|| search_error("zones"))?, out))
}

/// CR 608.2d, 701.23a: "your graveyard, hand, and/or library": `player` first
/// says whether to leave out their library, which is then not shuffled, or
/// their graveyard, where a card must be found (CR 701.23b). A hand costs
/// nothing to look through.
fn choose_zones(cx: &StepCx<'_>, player: PlayerExpr, all: kir::Node) -> kir::Node {
    use kir::SearchZone::{Graveyard, Library};
    let without = |left_out: &[kir::SearchZone]| {
        let mut others = all.clone();
        let kir::Node::Inspect {
            source: kir::InspectSource::Search { zones, .. },
            ..
        } = &mut others
        else {
            return None;
        };
        let printed = zones.len();
        zones.retain(|zone| !left_out.contains(zone));
        (zones.len() + left_out.len() == printed && !zones.is_empty()).then_some(others)
    };
    let fewer = [&[Library][..], &[Graveyard], &[Library, Graveyard]];
    let mut options: Vec<_> = fewer.into_iter().filter_map(without).collect();
    options.insert(0, all.clone());
    let choice = choices::either(cx, player, options);
    // What reads the found cards goes inside, so its names are others.
    cx.vars.bind().hold();
    choice
}

fn library_of(zone: &ast::ZoneRef, player: &ast::PlayerRef) -> bool {
    matches!(zone, ast::ZoneRef { zone: ast::Zone::Library, position: None, depth: None, owner }
        if matches!(owner.as_deref(), Some(Owner::PlayerRef(of)) if of.as_ref() == player))
}

/// CR 701.24a: a player shuffles their library.
pub(super) fn shuffle(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    library: &ast::ZoneRef,
) -> Result<Instruction, Failure> {
    let own = match who {
        ast::PlayerRef::You(_) => Owner::Your,
        _ => Owner::Their,
    };
    if !(library_of(library, who) || zone_is(library, ast::Zone::Library, Some(&own), None)) {
        return Err(step("shuffle", "library"));
    }
    let player = pilot_player(cx, who)?;
    Ok(cx.act(Verb::shuffle(player)))
}

/// CR 401.1, 404.1, 608.2c, 701.24c-d: shuffle one object, picked cards, or
/// all the cards of a zone into their owners' libraries.
pub(super) fn shuffle_into(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    what: &[ast::ObjectRef],
    library: &ast::ZoneRef,
) -> Result<Instruction, Failure> {
    let reject = || step("shuffle-into-library", "object_or_owner");
    let into = |owner| zone_is(library, ast::Zone::Library, Some(&owner), None);
    if let [one] = what {
        let whose = |cx: &mut StepCx<'_>, owner: &PlayerExpr| {
            Ok::<_, Failure>(match owner.is_you() {
                true => matches!(who, ast::PlayerRef::You(_)) && into(Owner::Your),
                false => into(Owner::Their) && referent::player(cx, who)?.as_ref() == Some(owner),
            })
        };
        if let Some(player) = selection::shuffle_rest(cx, one)? {
            return match whose(cx, &player)? {
                true => Ok(cx.act(Verb::shuffle(player))),
                false => Err(reject()),
            };
        }
        if matches!(who, ast::PlayerRef::You(_)) && into(Owner::Your) {
            if let Some(cards) = chosen_cards(one, &Owner::Your)? {
                let you = PlayerExpr::you(cx.context);
                let to = Destination::shuffled_into(you.clone());
                return Ok(moving::picked(cx, you, cards, to));
            }
        }
        // CR 608.2c, 701.20a: a card you were shown, shuffled by its owner.
        if let Some(shown) = referent::inspection(one) {
            let (what, owner) = (shown.set(), shown.owner);
            if !whose(cx, &owner)? {
                return Err(reject());
            }
            let to = Destination::shuffled_into(owner);
            return Ok(cx.act(Verb::Move { what, to }));
        }
    }
    // CR 701.24d: keep a single optional occurrence as a set. Combining
    // separate operands canonicalizes a lone slot to an individual target.
    let what = match what {
        [one] => shuffle_part(cx, who, one, library)?,
        _ => {
            let parts = what
                .iter()
                .map(|object| shuffle_part(cx, who, object, library))
                .collect::<Result<Vec<_>, _>>()?;
            simultaneous::combine(parts).ok_or_else(reject)?
        }
    };
    let to = moving::shuffled(cx, &what).ok_or_else(reject)?;
    Ok(cx.act(Verb::Move { what, to }))
}

/// CR 400.3, 701.24c–d: prove the printed library for each member of
/// one shuffle, including parts that might supply no cards at resolution.
fn shuffle_part(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    what: &ast::ObjectRef,
    library: &ast::ZoneRef,
) -> Result<SetExpr, Failure> {
    let reject = || step("shuffle-into-library", "object_or_owner");
    let into = |owner| zone_is(library, ast::Zone::Library, Some(&owner), None);
    // CR 400.3, 400.7e: what was put into your graveyard is your card.
    let its_owner = into(Owner::ItsOwner) || into(Owner::Your) && cx.event.your_dead();
    if let ast::PlayerRef::EachPlayer(_) = who {
        return each_shuffled(cx, who, what)
            .filter(|_| into(Owner::Their))
            .ok_or_else(reject);
    }
    Ok(match (who, what) {
        (ast::PlayerRef::You(_), ast::ObjectRef::This(this))
            if cx.context == Context::Spell && this.noun == "spell" && into(Owner::ItsOwner) =>
        {
            SetExpr::source()
        }
        (
            ast::PlayerRef::You(_),
            ast::ObjectRef::This(_)
            | ast::ObjectRef::SelfObject(_)
            | ast::ObjectRef::It(_)
            | ast::ObjectRef::That(_),
        ) if its_owner => {
            // CR 400.7e, 700.7: a death's "this card" can name the
            // successor. Otherwise use the same source proof as move-zone.
            if let Some(object) = referent::successor(cx, what)? {
                SetExpr::One { object }
            } else if cx.event.your_dead() && crate::references::names_source(what) {
                // CR 400.7e: its own name finds the card it became there.
                SetExpr::One {
                    object: Ref::EventObject {
                        role: kir::EventObjectRole::ZoneChangeSuccessor,
                    },
                }
            } else if into(Owner::ItsOwner)
                && cx.context != Context::Spell
                && crate::references::names_source(what)
            {
                SetExpr::source()
            } else {
                return Err(reject());
            }
        }
        (ast::PlayerRef::You(_), ast::ObjectRef::Target(target))
            if into(Owner::Your) && crate::operands::target_zone(&target.filter).is_some() =>
        {
            let slot = graveyard_target(cx, what, true)?;
            if cx.program.targets[slot as usize].number.is_optional() {
                SetExpr::group(slot)
            } else {
                SetExpr::target(slot)
            }
        }
        // CR 601.2c, 701.24d: a target player's cards are targets too.
        (ast::PlayerRef::TargetPlayer(_), ast::ObjectRef::Target(target))
            if into(Owner::Their) && crate::operands::target_zone(&target.filter).is_some() =>
        {
            let player = pilot_player(cx, who)?;
            let slot = graveyard_group(cx, what, false)?;
            if cx.program.targets[slot as usize].owned_by() != Some(player) {
                return Err(reject());
            }
            announced_set(cx, slot)
        }
        // CR 109.2, 301.5f, 303.4m: a target permanent, or the source's host.
        (ast::PlayerRef::You(_), ast::ObjectRef::Target(target))
            if into(Owner::ItsOwner) && crate::operands::target_zone(&target.filter).is_none() =>
        {
            printed_set(cx, what, TargetRequirement::Permanent)?
        }
        (ast::PlayerRef::You(_), _)
            if into(Owner::ItsOwner)
                && let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? =>
        {
            SetExpr::One { object }
        }
        // CR 201.5, 608.2c: "this creature's owner shuffles it".
        (ast::PlayerRef::Owner(owner), ast::ObjectRef::It(_))
            if into(Owner::Their)
                && cx.context != Context::Spell
                && crate::references::names_source(&owner.of)
                && crate::references::names_source(what) =>
        {
            SetExpr::source()
        }
        (ast::PlayerRef::Owner(owner), ast::ObjectRef::It(_)) if into(Owner::Their) => {
            // CR 608.2c: "its owner" and "it" name the same permanent.
            // A separate announcement uses the ordinary antecedent proof.
            let slot = match owner.of.as_ref() {
                target @ ast::ObjectRef::Target(_) => {
                    printed_target(cx, target, TargetRequirement::Permanent)?
                }
                pronoun @ ast::ObjectRef::It(_) => {
                    let Ref::Target { slot, .. } = referent::permanent(cx, pronoun)? else {
                        return Err(reject());
                    };
                    slot
                }
                _ => return Err(reject()),
            };
            if (cx.program.targets.iter()).any(|target| target.number.is_optional()) {
                return Err(reject());
            }
            SetExpr::target(slot)
        }
        // CR 402.1, 701.24d: your whole hand.
        (ast::PlayerRef::You(_), ast::ObjectRef::ZoneCards(cards))
            if cards.zone == ast::ObjectRefZoneCardsZone::Hand
                && matches!(&*cards.owner, ast::PlayerRef::You(_))
                && (into(Owner::Your) || into(Owner::ItsOwner)) =>
        {
            SetExpr::Matching {
                zone: kir::ZoneExpr::Hand {
                    of: PlayerExpr::you(cx.context),
                },
                filter: Pred::default(),
            }
        }
        (_, ast::ObjectRef::ZoneCards(cards))
            if cards.zone == ast::ObjectRefZoneCardsZone::Graveyard =>
        {
            let player = match who {
                ast::PlayerRef::You(_)
                    if matches!(&*cards.owner, ast::PlayerRef::You(_))
                        && (into(Owner::Your) || into(Owner::ItsOwner)) =>
                {
                    PlayerExpr::you(cx.context)
                }
                // CR 108.4a: this card's trigger from its graveyard is its
                // owner's.
                ast::PlayerRef::Owner(owner)
                    if into(Owner::Their)
                        && cx.event.source_card()
                        && crate::references::names_source(&owner.of)
                        && crate::references::player(&cards.owner)
                            .zip(crate::references::player_path(who))
                            .is_some_and(|(owner, who)| owner.names_selection(&who)) =>
                {
                    PlayerExpr::you(cx.context)
                }
                ast::PlayerRef::TargetPlayer(_) if into(Owner::Their) => {
                    let player = pilot_player(cx, who)?;
                    if referent::player(cx, &cards.owner)? != Some(player.clone()) {
                        return Err(reject());
                    }
                    player
                }
                _ => return Err(reject()),
            };
            moving::whole_graveyard(player)
        }
        // CR 404.1: matching cards of your graveyard, or of a target
        // player's into "that player's library".
        (ast::PlayerRef::You(_), ast::ObjectRef::All(_)) => match graveyard_set(cx, what)? {
            Some(set)
                if matches!(&set, SetExpr::Matching {
                    zone: kir::ZoneExpr::Graveyard { of },
                    ..
                } if of.is_you() && into(Owner::Your)
                    || of.is_target() && into(Owner::ThatPlayer)) =>
            {
                set
            }
            _ => return Err(reject()),
        },
        _ => return Err(reject()),
    })
}

/// CR 101.4, 608.2c: each player's own hand, graveyard or permanents: "their"
/// and "they" are each acting player, so together the players shuffle every
/// hand, every graveyard or the whole battlefield.
fn each_shuffled(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    what: &ast::ObjectRef,
) -> Option<SetExpr> {
    let who = crate::references::player_path(who)?;
    let own = |player: &ast::PlayerRef| {
        crate::references::player(player).is_some_and(|owner| owner.names_member(&who))
    };
    match what {
        ast::ObjectRef::ZoneCards(cards) if own(&cards.owner) => Some(match cards.zone {
            ast::ObjectRefZoneCardsZone::Graveyard => {
                moving::whole_graveyard(PlayerExpr::EachPlayer)
            }
            ast::ObjectRefZoneCardsZone::Hand => SetExpr::Matching {
                zone: kir::ZoneExpr::Hand {
                    of: PlayerExpr::EachPlayer,
                },
                filter: Pred::default(),
            },
            _ => return None,
        }),
        ast::ObjectRef::All(set) => {
            // The account finds a mention by its own node, not a copy.
            let owner = set.filter.owned_by.as_deref()?;
            let mut all = set.clone();
            all.filter.owned_by = None;
            let all = ast::ObjectRef::All(all);
            let set = pilot_board_set(cx, &all, None).ok()?;
            let whole = SetExpr::Matching {
                zone: kir::ZoneExpr::Battlefield,
                filter: Pred::default(),
            };
            (own(owner) && set == whole).then_some(set)
        }
        _ => None,
    }
}

/// "You", or "its controller" or "that player": the current or last-known
/// controller of the object the pronoun names (CR 608.2c, 608.2h).
fn searcher(cx: &mut StepCx<'_>, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
    match who {
        ast::PlayerRef::You(_) => Ok(PlayerExpr::you(cx.context)),
        ast::PlayerRef::ThatPlayer(_) if let Some(player) = referent::player(cx, who)? => {
            Ok(player)
        }
        ast::PlayerRef::Controller(controller) => Ok(PlayerExpr::ControllerOf {
            object: pilot_object(cx, &controller.of)?,
        }),
        // CR 115.1, 101.4: a target player or opponent, or each player or
        // opponent, searching their own library.
        ast::PlayerRef::TargetPlayer(_)
        | ast::PlayerRef::TargetOpponent(_)
        | ast::PlayerRef::EachPlayer(_)
        | ast::PlayerRef::EachOpponent(_) => pilot_player(cx, who),
        // CR 608.2d: "each friend searches their library".
        ast::PlayerRef::Filtered(each) if each.filter.friend_or_foe.is_some() => {
            pilot_player(cx, who)
        }
        other => Err(operand("player", variant(other))),
    }
}

/// The found cards: a filter, a fixed positive count and "up to", or a
/// group with its own legality (CR 701.23a-b): "up to N [quality] cards
/// with different names" (CR 201.2b) or separate printed slots ("a white
/// card, a blue card, and a black card"), each found card filling a
/// different slot. A player may fail to find any of them (CR 701.23b), so
/// "and" and "and/or" between the slots find the same groups.
fn found<'f>(
    cx: &mut StepCx<'_>,
    find: &'f ast::ObjectRef,
    announced: bool,
) -> Result<Found<'f>, Failure> {
    // CR 701.23b: "all cards named" lets a hidden card be missed.
    if let ast::ObjectRef::All(all) = find {
        let filter = card_filter(cx, &all.filter, |filter| {
            crate::operands::lower_search_filter(filter, announced)
        })?;
        return Ok(Found {
            filter,
            maximum: Maximum::All,
            up_to: false,
            together: None,
        });
    }
    let found = match find {
        ast::ObjectRef::Filter(found) => found,
        ast::ObjectRef::CardExtractionGroup(group) => return extraction_group(group),
        _ => return Err(search_error("for")),
    };
    let together = match found.group_constraints.as_deref() {
        None => None,
        Some([ast::GroupConstraint::PairwiseDifferent(different)])
            if different.property == ast::GroupConstraintPairwiseDifferentProperty::Name =>
        {
            Some(Together::Different { by: Compared::Name })
        }
        // CR 205.3i: "basic land cards that share a land type".
        Some([ast::GroupConstraint::SharedValue(shared)])
            if shared.characteristic == ast::SharedCharacteristic::LandType =>
        {
            Some(Together::Same {
                by: Compared::LandType,
                with: None,
            })
        }
        Some(_) => return Err(search_error("group")),
    };
    if found.random.is_some() {
        return Err(search_error("for"));
    }
    let mut any_number = false;
    let maximum = match &*found.count {
        ast::Amount::Fixed(n) if n.value >= 1 && u32::try_from(n.value).is_ok() => {
            Maximum::Printed(n.value)
        }
        ast::Amount::X(_) if together.is_none() => Maximum::X,
        // CR 107.1c: "any number of".
        ast::Amount::Chosen(any)
            if any.minimum == 0
                && any.maximum.is_none()
                && found.up_to.is_none()
                && together.is_none() =>
        {
            any_number = true;
            Maximum::All
        }
        that_many @ ast::Amount::ThatMuch(_) if together.is_none() => Maximum::Counted(that_many),
        other => return Err(operand("amount", variant(other))),
    };
    let up_to = match found.up_to {
        None => any_number,
        Some(true) => true,
        Some(false) => return Err(search_error("for")),
    };
    let filter = card_filter(cx, &found.filter, |filter| {
        crate::operands::lower_search_filter(filter, announced)
    })?;
    if together.is_some() && filter.0.is_empty() {
        return Err(search_error("group"));
    }
    Ok(Found {
        filter,
        maximum,
        up_to,
        together,
    })
}

/// CR 701.23a: two to eight slots of the searcher's own library, one card
/// each, every slot with a printed quality.
fn extraction_group(group: &ast::ObjectRefCardExtractionGroup) -> Result<Found<'_>, Failure> {
    let ast::ObjectRefCardExtractionGroup {
        members,
        combine: _,
        allocation: _,
        source: None,
    } = group
    else {
        return Err(search_error("group"));
    };
    if !(2..=8).contains(&members.len()) {
        return Err(search_error("group"));
    }
    let slots = members
        .iter()
        .map(|member| match member {
            ast::CardExtractionSlot {
                filter,
                count,
                up_to: None,
                group_constraints: None,
            } if matches!(&**count, ast::Amount::Fixed(n) if n.value == 1) => {
                let slot = lower_card_filter(filter)?;
                if slot.0.is_empty() {
                    return Err(search_error("group"));
                }
                Ok(slot)
            }
            _ => Err(search_error("group")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Found {
        filter: Pred(vec![Atom::AnyOf {
            alternatives: slots.clone(),
        }]),
        maximum: Maximum::Printed(slots.len() as i64),
        up_to: false,
        together: Some(Together::Each { of: slots }),
    })
}

/// The printed number of cards to find.
enum Maximum<'a> {
    Printed(i64),
    X,
    Counted(&'a ast::Amount),
    All,
}

struct Found<'a> {
    filter: kir::Pred,
    maximum: Maximum<'a>,
    up_to: bool,
    together: Option<Together>,
}

/// An exact printed zone, with no depth or other placement.
pub(super) fn zone_is(
    reference: &ast::ZoneRef,
    kind: ast::Zone,
    owner: Option<&Owner>,
    at: Option<Position>,
) -> bool {
    matches!(reference, ast::ZoneRef { zone, position, depth: None, owner: printed_owner }
        if *zone == kind && *position == at && printed_owner.as_deref() == owner)
}
