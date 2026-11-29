//! The typed lowering mirror of archived AST blocks: complete shapes with
//! unknown fields rejected. Lowerers consume these, never raw strings.
//!
//! The mirror decides no rejection. Steps and triggers stay the typed AST;
//! `StepRead::unread` and `TriggerRead::unread` name the first printed field
//! outside the fields a lowering arm reads, and that arm's single owner (the
//! step or trigger lowerer) rejects at that field. JSON outside the typed AST
//! keeps the decode error.
use super::*;

pub(crate) fn present_ast_field<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

// CR 113.10, 611.2a/c and 613.1f: gained keyword abilities share the
// ordinary captured-target grant operation. The complete program is validated
// by contracts; this decoder must never discard an unreviewed ability or field.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "serde_json::Value")]
pub(crate) struct Sentence {
    pub(crate) condition: Option<serde_json::Value>,
    pub(crate) condition_kind: Option<String>,
    pub(crate) bindings: Vec<serde_json::Value>,
    pub(crate) steps: Vec<ast::Effect>,
    /// CR 107.3: which steps read the sentence's variable X, in step order.
    pub(crate) reads_x: Vec<bool>,
    /// CR 608.2c: the objects each step names that a later pronoun could
    /// mean, in step order.
    pub(crate) introduces: Vec<Introduced>,
}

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

/// Read the facts shared by the legacy sentence decoder and typed composition.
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SentenceFields {
    #[serde(default, deserialize_with = "present_ast_field")]
    condition: Option<serde_json::Value>,
    #[serde(
        default,
        rename = "conditionKind",
        deserialize_with = "present_ast_field"
    )]
    condition_kind: Option<String>,
    #[serde(default)]
    bindings: Vec<serde_json::Value>,
    steps: Vec<ast::Effect>,
}

impl TryFrom<serde_json::Value> for Sentence {
    type Error = serde_json::Error;
    fn try_from(value: serde_json::Value) -> Result<Self, Self::Error> {
        // The generated decoders read an explicit null as an absent
        // optional field; a printed step never spells a term as null.
        if let Some(field) = value
            .get("steps")
            .and_then(|steps| crate::operands::null_field(steps, "steps"))
        {
            return Err(serde::de::Error::custom(format!(
                "explicit null in a step: {field}"
            )));
        }
        let SentenceFields {
            condition,
            condition_kind,
            bindings,
            steps,
        } = serde_json::from_value(value)?;
        let (reads_x, introduces) = steps.iter().map(step_facts).unzip();
        Ok(Self {
            condition,
            condition_kind,
            bindings,
            steps,
            reads_x,
            introduces,
        })
    }
}

/// The archived JSON of one decoded AST value. The generated encoders
/// reproduce every archived row exactly (`typed_blocks_round_trip`).
pub(crate) fn archived(value: &impl serde::Serialize) -> serde_json::Value {
    serde_json::to_value(value).expect("generated AST values encode")
}

/// The first archived key of `value` other than its `tag` that is not in
/// `read`.
fn unread_key(value: serde_json::Value, tag: &str, read: &[&str]) -> Option<String> {
    let serde_json::Value::Object(fields) = value else {
        unreachable!("a tagged AST node encodes as an object");
    };
    fields
        .into_iter()
        .map(|(field, _)| field)
        .find(|field| field != tag && !read.contains(&field.as_str()))
}

/// The readers every trigger lowerer shares over the complete typed trigger.
pub(crate) trait TriggerRead {
    /// The archived `trigger` tag.
    fn name(&self) -> String;
    /// The first printed field outside `read`, by its archived name: a
    /// lowerer that reads only `read` must reject the trigger at that field.
    fn unread(&self, read: &[&str]) -> Option<String>;
}

impl TriggerRead for ast::Trigger {
    fn name(&self) -> String {
        archived(self)["trigger"]
            .as_str()
            .expect("every trigger encodes its tag")
            .to_owned()
    }

    fn unread(&self, read: &[&str]) -> Option<String> {
        unread_key(archived(self), "trigger", read)
    }
}

/// The step readers every lowerer shares over the complete typed step.
pub(crate) trait StepRead {
    /// The archived `effect` tag.
    fn name(&self) -> String;
    /// The first printed field outside `read`, by its archived name: a
    /// lowerer that reads only `read` must reject the step at that field
    /// (CR 608.2c: the whole instruction is followed or none of it).
    fn unread(&self, read: &[&str]) -> Option<String>;
    fn damage(&self) -> Option<&ast::EffectDamage>;
    /// CR 400.3: a "put" step without the modifiers no lowering reads:
    /// its object, destination, order, tapped entry, controller and mover.
    fn plain_move(&self) -> Option<PlainMove<'_>>;
    /// Whether the shared evaluator performs this step's verb, so any amount
    /// it reads may be one the evaluator measures (CR 608.2h).
    fn is_evaluated(&self) -> bool;
}

impl StepRead for ast::Effect {
    fn name(&self) -> String {
        archived(self)["effect"]
            .as_str()
            .expect("every effect encodes its tag")
            .to_owned()
    }

    fn unread(&self, read: &[&str]) -> Option<String> {
        unread_key(archived(self), "effect", read)
    }

    fn damage(&self) -> Option<&ast::EffectDamage> {
        match self {
            ast::Effect::Damage(effect) => Some(effect),
            _ => None,
        }
    }

    fn plain_move(&self) -> Option<PlainMove<'_>> {
        let ast::Effect::MoveZone(movement) = self else {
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

    fn is_evaluated(&self) -> bool {
        matches!(
            self,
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
}

/// The operands of a [`StepRead::plain_move`].
pub(crate) struct PlainMove<'a> {
    pub(crate) what: &'a ast::ObjectRef,
    pub(crate) to: &'a ast::ZoneRef,
    pub(crate) order: Option<ast::EffectMoveZoneOrder>,
    pub(crate) tapped: Option<bool>,
    pub(crate) controller: Option<ast::EffectMoveZoneController>,
    pub(crate) who: Option<&'a ast::PlayerRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "restriction", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum SourceActivationRestriction {
    OnceEachTurn {},
}
