//! "You look at": a private inspection of the top cards of a library or of
//! a player's hand (CR 401.2, 402.3, 701.20e). The cards are shown to the
//! looker alone while the instructions that read them resolve; the block's
//! inspection fold gives it those instructions (`compose::inspection`). A
//! choice among the looked-at cards is its own step: `choose_object` for a
//! hand and `selection` for a library's top cards. The number of cards can
//! be printed, the announced X or an X the sentence defines (CR 107.3a,
//! 107.3c). Any other looker or zone rejects under `verb:look-at:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;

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

/// CR 107.1, 107.3a, 107.3c, 608.2h: how many cards of `player`'s library a
/// look or a reveal shows, counted once as the inspection begins. Only your
/// own library is shown to a number that is not printed.
pub(super) fn prefix_count(
    cx: &mut StepCx<'_>,
    player: &PlayerExpr,
    amount: &ast::Amount,
) -> Result<kir::Amount, Failure> {
    if !player.is_you() || matches!(amount, ast::Amount::Fixed(_)) {
        return Ok(kir::Amount::fixed(i64::from(count(amount)?)));
    }
    pilot_amount(cx, amount)
}

/// CR 701.20e, 401.2, 402.3: "you" look at the top cards of a library or at
/// a player's hand. The cards are shown to you alone while the instructions
/// that read them resolve; the block folds those into the inspection's body.
/// Another looker, a whole library and any other shape reject by name.
pub(super) fn inspect(cx: &mut StepCx<'_>, step: &ast::Effect) -> Result<Instruction, Failure> {
    let ast::Effect::LookAt(looked) = step else {
        return Err(reject("unlowered"));
    };
    reads_only(step, &["who", "what"])?;
    if !matches!(looked.who.as_ref(), ast::PlayerRef::You(_)) {
        return Err(reject("viewer"));
    }
    let source = match looked.what.as_ref() {
        ast::EffectLookAtWhat::LookTop(top) => {
            let ast::ZoneRef {
                zone: ast::Zone::Library,
                position: None,
                depth: None,
                owner,
            } = top.of.as_ref()
            else {
                return Err(reject("library_zone"));
            };
            let player = match owner.as_deref() {
                Some(Owner::Your) => PlayerExpr::you(cx.context),
                Some(Owner::PlayerRef(player)) => pilot_player(cx, player)?,
                Some(Owner::EachPlayer | Owner::AllPlayers) => PlayerExpr::EachPlayer,
                Some(Owner::ThatPlayer | Owner::Their)
                    if let Some(player) =
                        crate::references::possessive(top.of.owner.as_deref()) =>
                {
                    referent::answer(cx, &player)?
                }
                _ => return Err(reject("library_owner")),
            };
            let count = prefix_count(cx, &player, &top.top)?;
            kir::InspectSource::LibraryTop {
                player,
                count,
                until: None,
            }
        }
        ast::EffectLookAtWhat::ObjectRef(object) => match object.as_ref() {
            ast::ObjectRef::ZoneCards(cards) if cards.zone == ast::ObjectRefZoneCardsZone::Hand => {
                let player = pilot_player(cx, &cards.owner)?;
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
                    let count = prefix_count(cx, &player, amount)?;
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
        kir::InspectSource::Objects { .. } => return Err(reject("object")),
    };
    // CR 608.2d: a choice among the looked-at cards is its own step inside
    // this inspection: `choose_object` for a hand, `selection` for a
    // library's top cards.
    let hand = matches!(source, kir::InspectSource::Hand { .. });
    let var = cx.vars.bind().hold();
    crate::references::inspected(step, var, owner, hand);
    if let kir::InspectSource::LibraryTop { count, .. } = &source {
        crate::references::inspected_prefix(var, count);
    }
    Ok(Instruction::Kernel {
        node: kir::Node::Inspect {
            var,
            viewer: PlayerExpr::you(cx.context),
            source,
            visibility: kir::InspectVisibility::Private,
            body: Box::new(kir::Node::Seq(vec![])),
        },
        source_block: cx.source_block,
    })
}
