//! Ward, and what a keyword asks of the object that has it (CR 113.10, 702.21).
use super::*;

/// CR 702.21a: "Ward [cost]" means "Whenever this permanent becomes the
/// target of a spell or ability an opponent controls, counter that spell or
/// ability unless that player pays [cost]."
pub(super) fn ward(i: &Instance<'_>) -> Result<Vec<Piece>, Failure> {
    let term = |term| control::payment(term, None);
    let payment = match (i.keyword.cost.as_deref(), i.line) {
        (Some([ast::Cost::Mana(_)]), _) => term(CostTerm::Mana { cost: i.mana()? })?,
        (Some(_), Some(line)) => {
            let [one] = costs::keyword(i.keyword, line)?
                .try_into()
                .map_err(|_| i.refuse("cost"))?;
            term(one)?
        }
        // A grant has no keyword line with recorded object spans.
        (Some(costs @ [ast::Cost::PayLife(_)]), None) => {
            let payment = control::sentence_payment(costs, None)?;
            (payment.life().and_then(kir::Amount::as_fixed)).ok_or_else(|| i.refuse("cost"))?;
            payment
        }
        _ => return Err(i.refuse("cost")),
    };
    Ok(vec![Piece::Triggered(TriggeredAbility::ward(
        payment, i.block,
    ))])
}

/// What a keyword's lowering asks of the permanent that has the ability
/// (CR 113.10): the printed card's own kinds, or what a static's scope
/// says of every recipient. A recipient on the battlefield is a permanent,
/// so "this permanent" holds of it (CR 110.1); "this creature" holds only
/// when the scope also names creatures or creature types alone, and of a
/// Vehicle (CR 301.7). A scope over spells or cards off the battlefield
/// names no permanent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Holder {
    pub creature: bool,
    pub permanent: bool,
}

impl Holder {
    pub(in crate::compose) fn of(card: &Card<'_>) -> Self {
        Self {
            creature: card.has_type(CardKind::Creature)
                || card.subtypes.iter().any(|s| s == "Vehicle"),
            permanent: !matches!(card.kind, CardKind::Instant | CardKind::Sorcery),
        }
    }

    /// The recipients of a static whose source is `card`.
    pub(in crate::compose) fn recipients(scope: &kir::Scope, card: &Card<'_>) -> Self {
        match scope {
            kir::Scope::Source => Self::of(card),
            kir::Scope::Matching { zone, .. } => {
                let permanent = zone.is_battlefield();
                Self {
                    creature: permanent && scope.filter().is_some_and(|f| f.names_creatures()),
                    permanent,
                }
            }
        }
    }
}
