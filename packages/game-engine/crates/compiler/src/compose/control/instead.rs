use super::*;

/// CR 614.15: "twice that much ... instead" scales the original
/// instruction before damage. Its source, target selection and every
/// other qualifier must be identical.
pub(crate) fn doubled_damage(replacement: &ast::EffectSelfReplacement) -> Option<&ast::Effect> {
    let sides = sides(replacement, "").ok()?;
    let ([(_, original @ ast::Effect::Damage(first))], [(_, ast::Effect::Damage(second))]) = (
        sides.original.steps.as_slice(),
        sides.alternative.steps.as_slice(),
    ) else {
        return None;
    };
    if sides.choice
        || by_cost(replacement)
        || sides.original.sentence.is_some()
        || sides.alternative.sentence.is_some()
        || !matches!(second.amount.as_ref(), ast::Amount::Twice(n)
        if matches!(n.of.as_ref(), ast::Amount::ThatMuch(_)))
    {
        return None;
    }
    let mut retained = (**second).clone();
    retained.amount = first.amount.clone();
    (retained == **first).then_some(*original)
}

/// One printed side of a self-replacement: its steps, each with its path in
/// the printed AST, and the sentence that conditions or defines an X for them.
pub(super) struct Side<'e> {
    pub(super) steps: Vec<(String, &'e ast::Effect)>,
    pub(super) sentence: Option<(String, &'e ast::Sentence)>,
}

impl<'e> Side<'e> {
    /// The side as the sentences `sequence` states at `path`: one, or the
    /// several of a whole ability that state nothing but instructions.
    fn whole(path: &str, sequence: &'e [ast::Sentence]) -> Result<Self, Failure> {
        let [sentence] = sequence else {
            let mut steps = vec![];
            for (index, sentence) in sequence.iter().enumerate() {
                let ast::Sentence {
                    condition: None,
                    condition_kind: None,
                    condition_position: None,
                    otherwise: None,
                    bindings: None,
                    after_conditional: _,
                    steps: said,
                } = sentence
                else {
                    return reject("self_replacement_shape");
                };
                let at = format!("{path}/sequence/{index}/steps");
                steps
                    .extend((said.iter().enumerate()).map(|(j, step)| (format!("{at}/{j}"), step)));
            }
            return Ok(Self {
                steps,
                sentence: None,
            });
        };
        if sentence.otherwise.is_some() || sentence.after_conditional.is_some() {
            return reject("self_replacement_shape");
        }
        let path = format!("{path}/sequence/0");
        let steps = (sentence.steps.iter().enumerate())
            .map(|(j, step)| (format!("{path}/steps/{j}"), step))
            .collect();
        Ok(Self {
            steps,
            sentence: Some((path, sentence)),
        })
    }

    /// The sentence that defines an X for this side only.
    fn defines(&self) -> Option<&'e ast::Sentence> {
        let (_, sentence) = self.sentence.as_ref()?;
        let bindings = sentence.bindings.as_ref()?;
        (!bindings.is_empty()).then_some(*sentence)
    }
}

/// A self-replacement's printed sides, and whether its controller chooses
/// the alternative ("you may [Y] instead").
pub(super) struct Instead<'e> {
    pub(super) original: Side<'e>,
    pub(super) alternative: Side<'e>,
    /// CR 608.2c-d: "you may [Y] instead"; declining performs the original.
    pub(super) choice: bool,
    /// CR 608.2d: the original is itself a "you may".
    pub(super) offered: bool,
}

/// CR 601.2c: whether the alternative of an optional cost announces its own
/// targets in place of the original's.
pub(in super::super) fn by_cost(replacement: &ast::EffectSelfReplacement) -> bool {
    use ast::EffectSelfReplacementTargetPolicy as Policy;
    match replacement.target_policy {
        Policy::RetainOriginal => false,
        Policy::AlternativeByKicker | Policy::AlternativeByCost => true,
    }
}

/// The two printed sides of the self-replacement at `path`, whatever
/// targets they announce.
///
/// CR 614.15, 601.2b-d: whether the alternative names only what the original
/// binds is decided on their kernel nodes ([`Site::node`]).
///
/// CR 608.2c-d: "you may [Y] instead" is the controller's choice of Y in
/// place of a mandatory original. Another chooser rejects by name.
pub(super) fn sides<'e>(
    replacement: &'e ast::EffectSelfReplacement,
    path: &str,
) -> Result<Instead<'e>, Failure> {
    let at = format!("{path}/original");
    let original = match &*replacement.original {
        ast::EffectSelfReplacementOriginal::Effect(original) => Side {
            steps: vec![(at, original)],
            sentence: None,
        },
        ast::EffectSelfReplacementOriginal::InstructionSequence(sequence) => {
            Side::whole(&at, &sequence.sequence)?
        }
    };
    if (original.steps.iter()).any(|(_, step)| matches!(step, ast::Effect::AddMana(_))) {
        return Err(unsupported(
            "compose.mana-replacement",
            "conditional production requires a checked mana evaluator",
        ));
    }
    let ast::EffectSelfReplacement {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        original: _,
        condition: _,
        instead,
        target_policy: _,
        replacement_choice,
        // CR 207.2c: an ability word has no rules meaning.
        ability_word: _,
    } = replacement
    else {
        return reject("self_replacement_shape");
    };
    let at = format!("{path}/instead");
    let alternative = match &**instead {
        ast::EffectSelfReplacementInstead::Array(steps) => Side {
            steps: (steps.iter().enumerate())
                .map(|(j, step)| (format!("{at}/{j}"), step))
                .collect(),
            sentence: None,
        },
        ast::EffectSelfReplacementInstead::InstructionSequence(sequence) => {
            Side::whole(&at, &sequence.sequence)?
        }
    };
    if original.steps.is_empty() || alternative.steps.is_empty() {
        return reject("self_replacement_shape");
    }
    let choice = match replacement_choice.as_deref() {
        None => false,
        Some(choice) if matches!(&*choice.who, ast::PlayerRef::You(_)) => true,
        Some(_) => return reject("instead_chooser"),
    };
    // The parser folds "you may [Y] instead" into the choice, so a printed
    // optional alternative is a shape no wording produces.
    if (alternative.steps.iter()).any(|(_, step)| step.modifiers().optional) {
        return reject("self_replacement_shape");
    }
    // CR 608.2c, 614.15: "You may X. If C, you may Y instead" is one offer,
    // of the act that applies.
    let offered = (original.steps.iter()).any(|(_, step)| step.modifiers().optional);
    if offered
        && (!choice
            || original.steps.len() > 1
            || (original.steps.iter()).any(|(_, step)| step.modifiers().decided_by.is_some()))
    {
        return reject("instead_offer");
    }
    Ok(Instead {
        original,
        alternative,
        choice,
        offered,
    })
}

/// CR 107.3: the sentence inside one side of a replacement among `steps`
/// that says what X is. The other side must read no X, which would be
/// another one.
pub(super) fn defined_inside(
    steps: &[ast::Effect],
    branch: Option<super::super::branched::Branch>,
) -> Result<Option<&ast::Sentence>, Failure> {
    let mut found = None;
    for step in steps {
        let ast::Effect::SelfReplacement(replacement) = step else {
            continue;
        };
        let sides = sides(replacement, "")?;
        let chosen = (branch.filter(|_| by_cost(replacement)))
            .and_then(|branch| branch.decides(&replacement.condition));
        for (side, other, holds) in [
            (&sides.original, &sides.alternative, false),
            (&sides.alternative, &sides.original, true),
        ] {
            if chosen.is_some_and(|chosen| chosen != holds) {
                continue;
            }
            if let Some(sentence) = side.defines() {
                let read = chosen.is_none()
                    && (other.steps.iter()).any(|(_, step)| crate::step_shape::reads_x(step));
                if read || found.replace(sentence).is_some() {
                    return reject("self_replacement_x");
                }
            }
        }
    }
    if found.is_some() && steps.len() > 1 {
        return reject("self_replacement_x");
    }
    Ok(found)
}

/// The referent an account row answers with.
pub(super) fn referent(entry: &RefEntry) -> Option<&ResolvedRef> {
    match entry {
        RefEntry::Ref(row) => Some(&row.r#ref),
        RefEntry::Derived(row) => Some(&row.derived.of),
        RefEntry::Evaluated(_) => None,
    }
}

/// CR 608.2c, 614.15: whether a row whose path `from` accepts names the
/// result of a step inside `half`.
pub(super) fn names_result_of(refs: &[RefEntry], half: &str, from: impl Fn(&str) -> bool) -> bool {
    refs.iter().any(|entry| {
        from(resolution::entry_path(entry))
            && matches!(referent(entry), Some(ResolvedRef::Past(past))
                if past.own() && past.path().is_some_and(|at| at.starts_with(half)))
    })
}

/// CR 601.2c, 608.2c, 614.15: whether every referent the account answers
/// for the alternatives of the self-replacement at `base` is one the
/// original names too, so the alternative announces and binds nothing new.
/// The source, a controller, an attached host and the trigger event's
/// object or player are fixed by the block. A target, step result, bound
/// value, linked result or announced X must be the original's own, except a
/// value the alternative itself binds ("each opponent and each creature they
/// control"). No alternative names a result of the original or the
/// condition: only one branch happens. It may name its own ("search ..., put
/// them onto the battlefield") when it `reads_itself` only. An evaluated
/// selection is chosen as the alternative resolves.
pub(super) fn names_only_the_originals(refs: &[RefEntry], base: &str, reads_itself: bool) -> bool {
    let named = |prefix: String| {
        refs.iter()
            .filter(move |entry| resolution::entry_path(entry).starts_with(&prefix))
            .filter_map(referent)
    };
    let original: Vec<&ResolvedRef> = named(format!("{base}/original/")).collect();
    let (inside, own) = (format!("{base}/"), format!("{base}/instead/"));
    named(own.clone()).all(|referent| match referent {
        ResolvedRef::Source(_)
        | ResolvedRef::Controller(_)
        | ResolvedRef::AttachedTo(_)
        | ResolvedRef::Described
        | ResolvedRef::EventObject(_)
        | ResolvedRef::EventStackObject(_)
        | ResolvedRef::Past(Past::Event { .. } | Past::Next)
        | ResolvedRef::EventPlayer(_) => true,
        ResolvedRef::Past(past)
            if past.own() && past.path().is_some_and(|at| at.starts_with(&inside)) =>
        {
            reads_itself && past.path().is_some_and(|at| at.starts_with(&own))
        }
        ResolvedRef::BoundVar(var) if var.id.starts_with(&own) => true,
        ResolvedRef::Target(_)
        | ResolvedRef::SpellTarget(_)
        | ResolvedRef::Past(_)
        | ResolvedRef::BoundVar(_)
        | ResolvedRef::Together(_)
        | ResolvedRef::AnnouncedX(_) => original.contains(&referent),
    })
}
