//! Ward lowering, permanent holder descriptor and granted keyword dispatch (CR 113.10, 702.21).
use super::*;

/// CR 702.21a: "Ward [cost]" means "Whenever this permanent becomes the
/// target of a spell or ability an opponent controls, counter that spell or
/// ability unless that player pays [cost]."
pub(in crate::compose) fn ward(
    holder: Holder,
    payment: kir::ResolutionCost,
    block: u32,
) -> Result<TriggeredAbility, Failure> {
    use kir::{Node, PlayerExpr, Pred, Ref, TargetingKind, Verb};
    if !holder.permanent {
        return Err(unsupported("keyword", "keyword:ward:source"));
    }
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(kernel(
        Node::UnlessPays {
            payer: PlayerExpr::ControllerOf {
                object: Ref::EventStackObject,
            },
            payment,
            node: Box::new(Node::Do(Verb::Counter {
                what: Ref::EventStackObject,
            })),
        },
        block,
    ));
    Ok(trigger_on(
        EventPattern::BecomesTarget {
            object: Pred::source(),
            by: PlayerExpr::opponents(Context::Triggered),
            kind: TargetingKind::SpellOrAbility,
        },
        program,
    ))
}

/// Braced costs can occur in a list or a granted ability (CR 702.21a).
fn ward_mana(keyword: &ast::KeywordInstance) -> Result<(kir::ResolutionCost, String), Failure> {
    let reject = || unsupported("keyword", "keyword:ward:cost");
    if parameters(keyword) != ["cost"] {
        return Err(reject());
    }
    let spelling = format!("Ward {}", single_mana(keyword).ok_or_else(reject)?);
    let cost = keyword_mana(keyword, "Ward", &spelling)?;
    Ok((control::payment(CostTerm::Mana { cost }, None)?, spelling))
}

/// A dash cost occupies its own recorded line. In a comma-separated
/// list each `None` in `names` is one braced ward instance (CR 702.1).
pub(in crate::compose) fn ward_printed(
    names: &[Option<String>],
    wards: &[ast::KeywordInstance],
    line: &SourceLine,
) -> Result<Vec<kir::ResolutionCost>, Failure> {
    let reject = || unsupported("keyword", "keyword:ward:printed");
    let text = line.text.as_str();
    if let ([None], [keyword]) = (names, wards)
        && single_mana(keyword).is_none()
    {
        let [term] = costs::keyword(keyword, line)?
            .try_into()
            .map_err(|_| reject())?;
        return Ok(vec![control::payment(term, None)?]);
    }
    let mut payments = Vec::new();
    let mut wards = wards.iter();
    let mut expected = String::new();
    for (index, name) in names.iter().enumerate() {
        let item = match name {
            Some(name) => name.clone(),
            None => {
                let (payment, spelling) = ward_mana(wards.next().ok_or_else(reject)?)?;
                payments.push(payment);
                spelling
            }
        };
        if index > 0 {
            expected.push_str(", ");
        }
        expected.push_str(&item);
    }
    if wards.next().is_some() {
        return Err(reject());
    }
    let body = text.strip_suffix('.').unwrap_or(text);
    let mut chars = expected.chars();
    let expected: String = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => return Err(reject()),
    };
    if body.to_lowercase() != expected.to_lowercase()
        || body.chars().next() != expected.chars().next()
    {
        return Err(reject());
    }
    Ok(payments)
}

/// What a keyword's lowering asks of the permanent that has the ability
/// (CR 113.10): the printed card's own kinds, or what a static's scope
/// says of every recipient. A recipient on the battlefield is a permanent,
/// so "this permanent" holds of it (CR 110.1); "this creature" holds only
/// when the scope also names creatures alone. A scope over spells or cards
/// off the battlefield names no permanent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Holder {
    pub creature: bool,
    pub permanent: bool,
}

impl Holder {
    pub(in crate::compose) fn of(card: &Card<'_>) -> Self {
        Self {
            creature: card.has_type(CardKind::Creature),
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
                    creature: permanent && scope.filter().is_some_and(|f| f.only_creatures()),
                    permanent,
                }
            }
        }
    }
}

/// CR 113.10, 702.1: the triggered or activated ability a keyword of a
/// permanent is, and the keyword's spelling, for a static that grants it:
/// the same lowering a printed instance uses (ward CR 702.21a, equip
/// 702.6a, outlast 702.107a, crew 702.122a). `None` when the keyword is no
/// such ability.
pub(in crate::compose) fn granted(
    holder: Holder,
    keyword: &ast::KeywordInstance,
    block: u32,
) -> Result<Option<(kir::GrantedAbility, String)>, Failure> {
    use kir::GrantedAbility::{Activated, Triggered};
    let lowered = match keyword.keyword.as_str() {
        "ward" => {
            // A grant has no standalone keyword line with recorded object spans.
            let (payment, spelling) = match keyword.cost.as_deref() {
                Some(costs @ [ast::Cost::PayLife(_)]) if parameters(keyword) == ["cost"] => {
                    let payment = control::sentence_payment(costs, None)?;
                    let amount = payment
                        .life()
                        .and_then(kir::Amount::as_fixed)
                        .ok_or_else(|| unsupported("keyword", "keyword:ward:cost"))?;
                    let spelling = format!("Ward—pay {amount} life");
                    (payment, spelling)
                }
                _ => ward_mana(keyword)?,
            };
            (Triggered(ward(holder, payment, block)?), spelling)
        }
        "crew" => {
            let spelling = format!("Crew {}", amount(keyword).unwrap_or_default());
            (Activated(crew(keyword, block, &spelling)?), spelling)
        }
        "equip" => {
            let (spelling, filter) = equip_spelling(keyword)?;
            let cost = costs::lower(keyword.cost.as_deref().unwrap_or_default())?;
            (Activated(equip_ability(block, filter, cost)), spelling)
        }
        "outlast" => {
            let spelling = format!("Outlast {}", single_mana(keyword).unwrap_or_default());
            (
                Activated(counter_activation(holder, keyword, block, &spelling)?),
                spelling,
            )
        }
        // Only printed instances lower, never a grant.
        "level up" | "persist" | "undying" | "graft" | "fabricate" | "modular" => {
            return Err(unsupported(
                "keyword",
                format!("keyword:{}:granted", keyword.keyword),
            ));
        }
        _ if is_triggered(keyword) => {
            let spelling = match amount(keyword) {
                Some(n) => format!("{} {n}", keyword.keyword),
                None => keyword.keyword.clone(),
            };
            (Triggered(triggered(holder, keyword, block)?), spelling)
        }
        _ => return Ok(None),
    };
    Ok(Some(lowered))
}
