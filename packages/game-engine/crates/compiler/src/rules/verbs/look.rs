//! "[A player] looks at": a private inspection of the top cards of a library
//! or of a player's hand (CR 401.2, 402.3, 701.20e). The cards are shown to the
//! looker alone while the instructions that read them resolve; the block's
//! inspection fold gives it those instructions (`compose::inspection`). A
//! choice among the looked-at cards is its own step: `choose_object` for a
//! hand and `selection` for a library's top cards. The number of cards can
//! be printed, the announced X or an X the sentence defines (CR 107.3a,
//! 107.3c). Any other zone rejects under `verb:look-at:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::references::Shown;
use ast::ZoneRefOwner as Owner;

fn reject(detail: &str) -> Failure {
    step("look-at", detail)
}

/// CR 107.1: the fixed positive count of a selection or a manifest.
pub(super) fn count(amount: &ast::Amount) -> Result<u32, Failure> {
    match amount {
        ast::Amount::Fixed(n) => u32::try_from(n.value)
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| reject("fixed_positive_count")),
        _ => Err(reject("fixed_positive_count")),
    }
}

/// CR 107.1, 107.3a, 107.3c, 608.2h: how many cards of a library a look or
/// a reveal shows, counted once as the inspection begins.
pub(super) fn prefix_count(
    cx: &mut StepCx<'_>,
    amount: &ast::Amount,
) -> Result<kir::Amount, Failure> {
    if matches!(amount, ast::Amount::Fixed(_)) {
        return Ok(kir::Amount::fixed(i64::from(count(amount)?)));
    }
    cx.number(amount)
}

/// CR 401.1, 701.20a,e: each library supplies its own prefix. A
/// possessive must refer to the actor of this reveal or an accounted player.
pub(super) fn top(
    cx: &mut StepCx<'_>,
    zone: &ast::ZoneRef,
    count: &ast::Amount,
    reveal: Option<&ast::EffectReveal>,
) -> Result<kir::InspectSource, Failure> {
    let ast::ZoneRef {
        zone: ast::Zone::Library,
        position: None,
        depth: None,
        owner,
    } = zone
    else {
        return Err(reject("library_zone"));
    };
    let actor = reveal.map(|r| &*r.who);
    let player = match (actor, owner.as_deref()) {
        (None | Some(ast::PlayerRef::You(_)), Some(Owner::Your)) => PlayerExpr::you(cx.context),
        (None | Some(ast::PlayerRef::You(_)), Some(Owner::PlayerRef(player))) => cx.doer(player)?,
        (None, Some(Owner::EachPlayer | Owner::AllPlayers)) => PlayerExpr::EachPlayer,
        (None, Some(Owner::ThatPlayer | Owner::Their)) => {
            let answer =
                references::possessive(owner.as_deref()).ok_or_else(|| reject("library_owner"))?;
            referent::answer(cx, &answer)?
        }
        (Some(who), Some(Owner::Their)) => {
            use crate::resolution::{Past, RefEntry, ResolvedRef};
            let what = &reveal.expect("a reveal actor").what;
            let same = references::library_owner(what)
                .zip(references::player_path(who))
                .is_some_and(|(owner, path)| {
                    matches!(owner.entry, RefEntry::Ref(row)
                    if match row.r#ref.as_ref() {
                        ResolvedRef::Past(Past::Picked(at)) => *at == path,
                        ResolvedRef::BoundVar(bound) => bound.id == path,
                        _ => false,
                    })
                });
            let player = cx.doer(who)?;
            if !same && (player.is_group() || !referent::mover_matches(cx, who, &player, what)?) {
                return Err(reject("library_owner"));
            }
            player
        }
        _ => return Err(reject("library_owner")),
    };
    Ok(kir::InspectSource::LibraryTop {
        player,
        count: prefix_count(cx, count)?,
        until: None,
    })
}

/// CR 701.20e, 401.2, 402.3: one player looks at the top cards of a library
/// or at a player's hand. The cards are shown to them alone while the
/// instructions that read them resolve; the block folds those into the
/// inspection's body. A whole library and any other shape reject by name.
pub(super) fn inspect(cx: &mut StepCx<'_>, step: &ast::Effect) -> Result<Instruction, Failure> {
    let ast::Effect::LookAt(looked) = step else {
        return Err(reject("unlowered"));
    };
    reads_only(step, &["who", "what"])?;
    let viewer = cx.doer(&looked.who)?;
    if viewer.is_group() {
        return Err(reject("viewer"));
    }
    let source = match looked.what.as_ref() {
        ast::EffectLookAtWhat::LookTop(prefix) => top(cx, &prefix.of, &prefix.top, None)?,
        ast::EffectLookAtWhat::ObjectRef(object) => match object.as_ref() {
            ast::ObjectRef::ZoneCards(cards) if cards.zone == ast::ObjectRefZoneCardsZone::Hand => {
                let player = cx.doer(&cards.owner)?;
                kir::InspectSource::Hand { player }
            }
            ast::ObjectRef::ZoneCards(cards)
                if cards.zone == ast::ObjectRefZoneCardsZone::Library =>
            {
                return Err(reject("whole_library"));
            }
            // "Look at that many cards from the top of your library".
            object => match exile::library_prefix(object)? {
                Some((Some(Owner::Your), amount)) => {
                    let player = PlayerExpr::you(cx.context);
                    let count = prefix_count(cx, amount)?;
                    kir::InspectSource::LibraryTop {
                        player,
                        count,
                        until: None,
                    }
                }
                _ => return Err(reject("object")),
            },
        },
    };
    let owner = match &source {
        kir::InspectSource::LibraryTop { player, .. } | kir::InspectSource::Hand { player } => {
            player.clone()
        }
        kir::InspectSource::Outside { .. }
        | kir::InspectSource::Objects { .. }
        | kir::InspectSource::Search { .. } => {
            return Err(reject("object"));
        }
    };
    // CR 608.2d: a choice among the looked-at cards is its own step inside
    // this inspection: `choose_object` for a hand, `selection` for a
    // library's top cards.
    let var = cx.vars.bind().hold();
    let mut shown = Shown::new(var, owner).seen_by(Some(viewer.clone()));
    match &source {
        kir::InspectSource::LibraryTop { count, .. } => shown = shown.counted(count),
        _ => shown = shown.hand(true),
    }
    crate::references::shows(step, "", shown);
    Ok(Instruction::Kernel {
        node: kir::Node::Inspect {
            var,
            viewer,
            source,
            visibility: kir::InspectVisibility::Private,
            body: Box::new(kir::Node::Seq(vec![])),
        },
        source_block: cx.source_block,
    })
}
