//! Typed step facts and exact operand shapes for lowering.
use super::*;

/// The objects one printed step names besides its own pronouns and the
/// source (CR 201.5, 700.7, 608.2c). A later "it" or "that <noun>" may mean any of
/// them, so the antecedent rule counts them as candidates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Introduced {
    /// The step announces an object target (CR 601.2c).
    pub(crate) object_target: bool,
    /// The step names an untargeted object: a chosen, created, revealed,
    /// attached or set object, or a step result (CR 608.2c, 608.2h).
    pub(crate) other: bool,
    /// The step names the source itself, as "this <type>" or by name
    /// (CR 201.5, 700.7): a later bare "it" may mean it.
    pub(crate) source: bool,
}

impl Introduced {
    pub(crate) fn join(self, other: Self) -> Self {
        Self {
            object_target: self.object_target || other.object_target,
            other: self.other || other.other,
            source: self.source || other.source,
        }
    }
}

/// Read the binding facts for a typed step.
/// CR 107.3: X can occur in a nested amount or an ability parameter.
/// CR 113.10, 700.7: "this" in a quoted ability names its own source.
pub(crate) fn step_facts(step: &ast::Effect) -> (bool, Introduced) {
    use ast::AbilityNode::*;
    let mut introduces = Introduced::default();
    let mut reads_x = false;
    let mut quote: Option<String> = None;
    step.visit_operands(|path, node| {
        if quote.as_ref().is_some_and(|prefix| {
            path != prefix
                && !path
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('/'))
        }) {
            quote = None;
        }
        match node {
            Amount(ast::Amount::X(_))
            | KeywordAmount(ast::KeywordInstanceAmount::X)
            | LoyaltyCostAmount(ast::AbilityLoyaltyCostAmount::X) => reads_x = true,
            GainedAbility(ast::GainedAbility::Quoted(_)) if quote.is_none() => {
                quote = Some(path.to_owned());
            }
            Object(ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_))
            | CastRestrictionObject(_)
            | PregameChoiceObject(_)
            | PaymentRestrictionObject(_)
            | UnanimousChoiceSource(_) => introduces.source |= quote.is_none(),
            Object(
                ast::ObjectRef::It(_)
                | ast::ObjectRef::That(_)
                | ast::ObjectRef::Them(_)
                | ast::ObjectRef::TriggerEventObject(_),
            ) => {}
            Object(ast::ObjectRef::Target(_) | ast::ObjectRef::AnyTarget(_))
            | DamageTarget(ast::DamageTarget::AnyTarget(_)) => introduces.object_target = true,
            // Preserve the antecedent check for every other named reference,
            // including the special operand types outside ObjectRef.
            Object(_)
            | OtherThan(ast::ObjectFilterOtherThan::AffectedObject(_))
            | TargetedBySource(ast::ObjectRefTargetedBySource::AffectedObject(_))
            | TargetCountOf(ast::AmountTargetCountOf::AffectedObject(_))
            | TimesCastWhat(ast::AmountTimesCastWhat::AffectedObject(_))
            | CountersRef(_)
            | CascadeExiledCards(_) => introduces.other = true,
            // The archive check also counted this spelling in a free-text
            // replacement operand. That instruction remains unsupported.
            TextReplacement(replacement) if replacement.to.as_deref() == Some("any-target") => {
                introduces.object_target = true;
            }
            Effect(effect)
                if matches!(
                    effect.tag(),
                    "create-token"
                        | "copy-card"
                        | "copy-stack-object"
                        | "manifest"
                        | "manifest-dread"
                        | "cloak"
                        | "amass"
                        | "incubate"
                        | "create-role"
                        | "discover"
                        | "explore"
                        | "search"
                        | "reveal"
                        | "look-at"
                        | "choose-object"
                        | "draw"
                        | "discard"
                        | "mill"
                        | "surveil"
                        | "connive"
                        | "learn"
                ) =>
            {
                introduces.other = true;
            }
            _ => {}
        }
    });
    (reads_x, introduces)
}

/// CR 400.3: a move with only the operands the shared routes read.
pub(crate) fn plain_move(step: &ast::Effect) -> Option<PlainMove<'_>> {
    let ast::Effect::MoveZone(movement) = step else {
        return None;
    };
    let ast::EffectMoveZone {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        what,
        to,
        from: None,
        tapped,
        controller,
        order,
        who,
        entry: None,
    } = movement.as_ref()
    else {
        return None;
    };
    Some(PlainMove {
        what,
        to,
        order: *order,
        tapped: *tapped,
        controller: *controller,
        who: who.as_deref(),
    })
}

/// Whether the shared evaluator performs the verb and measures its amounts (CR 608.2h).
pub(crate) fn is_evaluated(step: &ast::Effect) -> bool {
    matches!(
        step,
        ast::Effect::Draw(_)
            | ast::Effect::Variant99(_)
            | ast::Effect::Damage(_)
            | ast::Effect::PutCounters(_)
            | ast::Effect::Sacrifice(_)
            | ast::Effect::Discard(_)
            | ast::Effect::Mill(_)
            | ast::Effect::Exile(_)
            | ast::Effect::ExileUntil(_)
            | ast::Effect::ReturnToHand(_)
            | ast::Effect::MoveZone(_)
            | ast::Effect::SetPt(_)
            | ast::Effect::CreateToken(_)
    )
}

/// The operands of a [`plain_move`].
pub(crate) struct PlainMove<'a> {
    pub(crate) what: &'a ast::ObjectRef,
    pub(crate) to: &'a ast::ZoneRef,
    pub(crate) order: Option<ast::EffectMoveZoneOrder>,
    pub(crate) tapped: Option<bool>,
    pub(crate) controller: Option<ast::EffectMoveZoneController>,
    pub(crate) who: Option<&'a ast::PlayerRef>,
}
