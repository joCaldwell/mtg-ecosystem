use super::*;

/// CR 614.15: "twice that much ... instead" scales the original
/// instruction before damage. Its source, target selection and every
/// other qualifier must be identical.
pub(crate) fn doubled_damage(replacement: &ast::EffectSelfReplacement) -> Option<&ast::Effect> {
    let sides = instead(replacement).ok()?;
    let ([original @ ast::Effect::Damage(first)], [ast::Effect::Damage(second)]) =
        (sides.original.as_slice(), sides.alternatives.as_slice())
    else {
        return None;
    };
    if sides.choice
        || !matches!(second.amount.as_ref(), ast::Amount::Twice(n)
        if matches!(n.of.as_ref(), ast::Amount::ThatMuch(_)))
    {
        return None;
    }
    let mut retained = (**second).clone();
    retained.amount = first.amount.clone();
    (retained == **first).then_some(*original)
}

/// A self-replacement's printed sides, and whether its controller chooses
/// the alternative ("you may [Y] instead").
pub(super) struct Instead<'e> {
    pub(super) original: Vec<&'e ast::Effect>,
    pub(super) alternatives: Vec<&'e ast::Effect>,
    /// CR 608.2c-d: "you may [Y] instead"; declining performs the original.
    pub(super) choice: bool,
    /// CR 608.2d: the original is itself a "you may".
    pub(super) offered: bool,
}

/// CR 614.15, 601.2b-d: a printed alternative to one instruction (one step,
/// or one sentence's steps) keeps its announcement: no new targets (the
/// parser's retained-original policy). Whether the alternative names only
/// what the original binds is decided on their kernel nodes
/// ([`Site::node`]).
///
/// CR 608.2c-d: "you may [Y] instead" is the controller's choice of Y in
/// place of a mandatory original. Another chooser rejects by name, and so
/// does a printed "you may [X]" original (Emeria Shepherd), whose decline
/// reading no slice admits yet.
pub(super) fn instead(replacement: &ast::EffectSelfReplacement) -> Result<Instead<'_>, Failure> {
    if by_cost(replacement) {
        return reject("self_replacement_shape");
    }
    sides(replacement)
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

/// The two printed sides, whatever targets they announce.
pub(super) fn sides(replacement: &ast::EffectSelfReplacement) -> Result<Instead<'_>, Failure> {
    let original: Vec<&ast::Effect> = match &*replacement.original {
        ast::EffectSelfReplacementOriginal::Effect(original) => vec![&**original],
        ast::EffectSelfReplacementOriginal::InstructionSequence(sequence) => {
            let [
                ast::Sentence {
                    condition: None,
                    condition_kind: None,
                    condition_position: None,
                    otherwise: None,
                    bindings: None,
                    after_conditional: None,
                    steps,
                },
            ] = sequence.sequence.as_slice()
            else {
                return reject("self_replacement_shape");
            };
            steps.iter().collect()
        }
    };
    if original.is_empty() {
        return reject("self_replacement_shape");
    }
    if original
        .iter()
        .any(|step| matches!(step, ast::Effect::AddMana(_)))
    {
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
    let ast::EffectSelfReplacementInstead::Array(alternatives) = &**instead else {
        return reject("self_replacement_shape");
    };
    let alternatives: Vec<&ast::Effect> = alternatives.iter().collect();
    if alternatives.is_empty() {
        return reject("self_replacement_shape");
    }
    let choice = match replacement_choice.as_deref() {
        None => false,
        Some(choice) if matches!(&*choice.who, ast::PlayerRef::You(_)) => true,
        Some(_) => return reject("instead_chooser"),
    };
    // The parser folds "you may [Y] instead" into the choice, so a printed
    // optional alternative is a shape no wording produces.
    if (alternatives.iter()).any(|step| step.modifiers().optional) {
        return reject("self_replacement_shape");
    }
    // CR 608.2c, 614.15: "You may X. If C, you may Y instead" is one offer,
    // of the act that applies.
    let offered = original.iter().any(|step| step.modifiers().optional);
    if offered
        && (!choice
            || original.len() > 1
            || original
                .iter()
                .any(|step| step.modifiers().decided_by.is_some()))
    {
        return reject("instead_offer");
    }
    Ok(Instead {
        original,
        alternatives,
        choice,
        offered,
    })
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
/// them onto the battlefield") when `reads_no_step`: none of its lowered
/// instructions still reads a step by index, which a branch numbers for
/// itself (`wrap_renumbers_reads`). An evaluated selection is chosen as the
/// alternative resolves.
pub(super) fn names_only_the_originals(refs: &[RefEntry], base: &str, reads_no_step: bool) -> bool {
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
            reads_no_step && past.path().is_some_and(|at| at.starts_with(&own))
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
