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
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
use kir::{Node, SetExpr};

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
            use crate::resolution::{Past, RefEntry, ResolvedRef};
            // The possessive names the player evaluated at this reveal's
            // "who", by its path, or the same player the account resolved.
            let same = references::library_owner(&reveal.what)
                .zip(references::player_path(who))
                .is_some_and(|(owner, path)| {
                    matches!(owner.entry, RefEntry::Ref(row)
                    if matches!(row.r#ref.as_ref(), ResolvedRef::Past(Past::Picked(at)) if *at == path))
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
    let player = pilot_player(cx, &scan.who)?;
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
    let count = kir::Amount::fixed(i64::from(look::count(&scan.until.count)?));
    let filter = card_filter(cx, &scan.until.matching, lower_card_filter)?;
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
        let revealer = pilot_player(cx, &revealed.who)?;
        if looker.is_some_and(|looker| looker != revealer) || revealer.is_group() {
            return Err(reject("revealer"));
        }
        let set = shown.set();
        (revealer, kir::InspectSource::Objects { set }, shown.owner)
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
    references::shows(step, "", Shown::new(var, player.clone()).hand(true));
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
                together: None,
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
            keep: None,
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
