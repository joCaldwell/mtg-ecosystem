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
//!   card(s)": the same, and it binds the cards it stops at too ([`until`]).
//!
//! Unlike a look (CR 701.20e), every player sees the revealed cards while
//! they stay where they are (CR 701.20a-b). Any other library, count, consumer sequence, destination or rider rejects under
//! `verb:reveal:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::references::Shown;
use ast::ZoneRefOwner as Owner;
use kir::Node;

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
    if *position != ast::ZoneRefPosition::Top {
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
        (ast::PlayerRef::You(_), Some(Owner::PlayerRef(of))) => cx.doer(of)?,
        (who, Some(Owner::Their)) => {
            use crate::resolution::{Past, RefEntry, ResolvedRef};
            // The possessive names the player evaluated at this reveal's
            // "who", by its path, or the same player the account resolved.
            let same = references::library_owner(&reveal.what)
                .zip(references::player_path(who))
                .is_some_and(|(owner, path)| {
                    matches!(owner.entry, RefEntry::Ref(row)
                    if matches!(row.r#ref.as_ref(), ResolvedRef::Past(Past::Picked(at)) if *at == path))
                });
            let player = cx.doer(who)?;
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

/// CR 401.1, 406.2, 701.20a: cards from the top of a library are revealed or
/// exiled one at a time until the printed number of a description are among
/// them. A library without enough is revealed or exiled whole. Later steps
/// name the cards it stopped at, the others and all of them.
pub(super) fn until(cx: &mut StepCx<'_>, step: &ast::Effect) -> Result<Instruction, Failure> {
    let refused = |detail| super::step("scan-library", detail);
    let ast::Effect::ScanLibrary(scan) = step else {
        return Err(refused("operation"));
    };
    reads_only(step, &["who", "operation", "library", "until"])?;
    let player = cx.doer(&scan.who)?;
    let owner = match scan.library.owner.as_deref() {
        Some(Owner::Your) => player.is_you(),
        Some(Owner::Their) => !player.is_you(),
        Some(Owner::ThatPlayer) => {
            let named = references::possessive(scan.library.owner.as_deref());
            match named {
                Some(named) => referent::answer(cx, &named)? == player,
                None => false,
            }
        }
        _ => false,
    };
    if !owner
        || scan.library.zone != ast::Zone::Library
        || scan.library.position.is_some()
        || scan.library.depth.is_some()
    {
        return Err(refused("library"));
    }
    let count = look::prefix_count(cx, &scan.until.count)?;
    let filter = cx.cards(&scan.until.matching)?;
    if scan.operation == ast::EffectScanLibraryOperation::Exile {
        return Ok(cx.act(Verb::ExileLibraryTop {
            player,
            amount: count,
            until: Some(filter),
            linked: false,
        }));
    }
    // CR 701.20a: the cards it stops at are among those shown.
    let [var, found] = [(); 2].map(|()| cx.vars.bind().hold());
    let shown = Shown::new(var, player.clone());
    let stopped = shown.pick(found).counted(&count);
    references::shows(step, "", shown);
    references::shows(step, "/until", stopped);
    Ok(Instruction::Kernel {
        node: Node::Inspect {
            var,
            viewer: PlayerExpr::you(cx.context),
            source: kir::InspectSource::LibraryTop {
                player,
                count,
                until: Some(kir::RevealUntil { filter, found }),
            },
            visibility: kir::InspectVisibility::Public,
            body: Box::new(Node::Seq(vec![])),
        },
        source_block: cx.source_block,
    })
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
    } else if let Some(shown) = referent::inspection(&revealed.what) {
        // CR 101.4a: what several players found stays hidden until it moves.
        let looker = shown.looker.clone();
        let revealer = cx.doer(&revealed.who)?;
        if looker.is_some_and(|looker| looker != revealer) || revealer.is_group() {
            return Err(reject("revealer"));
        }
        let set = shown.set();
        (revealer, kir::InspectSource::Objects { set }, shown.owner)
    } else if let ast::ObjectRef::Filter(picked) = revealed.what.as_ref()
        && (picked.filter.zone.as_deref()).is_some_and(|zone| zone.zone == ast::Zone::Hand)
    {
        return hand_cards(cx, step, revealed, picked);
    } else if revealers_hand(&revealed.what) {
        let player = cx.doer(&revealed.who)?;
        let source = kir::InspectSource::Hand {
            player: player.clone(),
        };
        (player.clone(), source, player)
    } else {
        return Err(reject("unlowered"));
    };
    let var = cx.vars.bind().hold();
    let mut shown = Shown::new(var, owner).hand(matches!(source, kir::InspectSource::Hand { .. }));
    if let kir::InspectSource::LibraryTop { count, .. } = &source {
        shown = shown.counted(count);
    }
    references::shows(step, "", shown);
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

/// CR 402.3, 701.9b, 701.20a: a player reveals some cards of their hand: they
/// or chance pick them, unseen by anyone else, and then every player sees them.
fn hand_cards(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
    revealed: &ast::EffectReveal,
    picked: &ast::ObjectRefFilter,
) -> Result<Instruction, Failure> {
    let player = cx.doer(&revealed.who)?;
    if player.is_group() || !referent::mover_matches(cx, &revealed.who, &player, &revealed.what)? {
        return Err(reject("random"));
    }
    let Some((chooser, domain)) = moving::from_hand(cx, player.clone(), picked, false)? else {
        return Err(reject("unlowered"));
    };
    let [pick, var] = [(); 2].map(|()| cx.vars.bind().hold());
    references::shows(step, "", Shown::new(var, player.clone()));
    let node = moving::choice(pick, chooser, domain, |set| Node::Inspect {
        var,
        viewer: player,
        source: kir::InspectSource::Objects { set },
        visibility: kir::InspectVisibility::Public,
        body: Box::new(Node::Seq(vec![])),
    });
    Ok(Instruction::Kernel {
        node,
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

/// CR 400.11, 701.20: fold the printed offer into the bounds of the private pick.
pub(super) fn outside(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
    group: &ast::EffectOptionalGroup,
) -> Result<Instruction, Failure> {
    reads_only(step, &["who", "steps"])?;
    let [
        first @ ast::Effect::Reveal(reveal),
        last @ ast::Effect::MoveZone(movement),
    ] = group.steps.as_slice()
    else {
        return Err(reject("outside_steps"));
    };
    reads_only(first, &["who", "what"])?;
    reads_only(last, &["what", "to"])?;
    let ast::ObjectRef::Filter(pick) = &*reveal.what else {
        return Err(reject("outside_pick"));
    };
    let mut filter = (*pick.filter).clone();
    if !matches!(&*group.who, ast::PlayerRef::You(_))
        || group.who != reveal.who
        || filter.outside_game.take().is_none()
        || filter.own.take() != Some(ast::ObjectFilterOwn::You)
        || filter.cls != Some(ast::ObjectFilterCls::Card)
        || !matches!(&*pick.count, ast::Amount::Fixed(n) if n.value == 1)
        || pick.random.is_some()
        || pick.up_to.is_some()
        || pick.group_constraints.is_some()
        || !matches!(&*movement.what, ast::ObjectRef::It(_))
        || movement.to.zone != ast::Zone::Hand
        || movement.to.position.is_some()
        || movement.to.depth.is_some()
        || movement.to.owner.as_deref() != Some(&Owner::Your)
    {
        return Err(reject("outside_shape"));
    }
    let path = references::step_path(first).ok_or_else(|| reject("outside_step"))?;
    let past = references::step_result(&movement.what).ok_or_else(|| reject("outside_result"))?;
    if !past
        .objects()
        .is_some_and(|at| at == path || at.strip_suffix("/what") == Some(&path))
    {
        return Err(reject("outside_binding"));
    }
    let filter = cx.cards(&filter)?;
    Ok(cx.act_node(outside_pick(cx, filter)))
}

fn outside_pick(cx: &StepCx<'_>, filter: Pred) -> Node {
    let [pool, pick, shown] = [(); 3].map(|()| cx.vars.bind().hold());
    let you = PlayerExpr::you(cx.context);
    let selected = SetExpr::shown(pick, Pred::default());
    let reveal = Node::Inspect {
        var: shown,
        viewer: you.clone(),
        source: kir::InspectSource::Objects {
            set: selected.clone(),
        },
        visibility: kir::InspectVisibility::Public,
        body: Box::new(Node::Do(Verb::Move {
            what: selected,
            to: Destination::OwnerHand,
        })),
    };
    let choice = Node::Choose {
        var: pick,
        chooser: kir::ChoiceBy::decision(you.clone()),
        domain: kir::ChoiceDomain::Objects {
            set: SetExpr::shown(pool, filter),
            minimum: Amount::fixed(0),
            maximum: Amount::fixed(1),
            together: None,
        },
        body: Box::new(reveal),
        keep: None,
    };
    Node::Inspect {
        var: pool,
        viewer: you.clone(),
        source: kir::InspectSource::Outside { owner: you },
        visibility: kir::InspectVisibility::Private,
        body: Box::new(choice),
    }
}

/// CR 701.48a, 118.12: the discard is an optional cost. Its acceptance
/// controls the draw even when a replacement changes the discard.
pub(super) fn learn(cx: &StepCx<'_>) -> Instruction {
    let you = PlayerExpr::you(cx.context);
    let cost = kir::CostTerm::Things(kir::Things::new(kir::Act::Discard, Pred::default(), 1));
    let pay = kir::Pay::may(you.clone(), cost);
    let draw = Node::Do(Verb::Draw {
        player: you,
        amount: Amount::fixed(1),
    });
    let mut steps = Node::paying(cx.vars.names.next(), pay, true, draw);
    let Node::If { otherwise, .. } = &mut steps[1] else {
        unreachable!()
    };
    *otherwise = Some(Box::new(outside_pick(
        cx,
        Pred(vec![Atom::Subtype {
            subtype: "Lesson".into(),
        }]),
    )));
    cx.act_node(Node::Seq(steps.into()))
}
