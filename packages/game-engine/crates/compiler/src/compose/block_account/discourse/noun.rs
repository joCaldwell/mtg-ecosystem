//! CR 608.2c: how a mention's own description fits a back-referring noun.
use super::*;

impl Walker<'_> {
    /// The description a demonstrative prints ("that source", "the creature
    /// an opponent controls").
    fn demonstrative(&self, path: &str) -> Option<&ast::ObjectFilter> {
        match self.paths.object(path)? {
            ast::ObjectRef::That(that) => Some(&that.filter),
            ast::ObjectRef::ChoiceResult(chosen) => Some(&chosen.filter),
            _ => None,
        }
    }

    /// Whether the description at `at` says every word of the anaphor's noun
    /// ("a Sliver deals damage to a creature, destroy that creature"). `None`
    /// when either prints no noun to compare.
    pub(in super::super) fn restates(&self, path: &str, at: &str) -> Option<bool> {
        use ast::ObjectFilterCls::{Card, Permanent};
        let noun = self.demonstrative(path)?;
        let kind = |filter: &ast::ObjectFilter| {
            (filter.cls).filter(|cls| !matches!(cls, Card | Permanent))
        };
        let types = noun.types.as_deref().unwrap_or_default();
        let subtypes = noun.subtypes.as_deref().unwrap_or_default();
        if types.is_empty() && subtypes.is_empty() && kind(noun).is_none() && noun.control.is_none()
        {
            return None;
        }
        let holds = |all: &[String], of: Option<&[String]>| {
            all.iter()
                .all(|word| of.is_some_and(|of| of.contains(word)))
        };
        if let Some(ast::Effect::CreateToken(create)) = self.paths.effect(at) {
            let ast::TokenSpec::SpecifiedTokenSpec(token) = create.token.as_ref() else {
                return None;
            };
            return Some(
                holds(types, Some(&token.types))
                    && holds(subtypes, Some(&token.subtypes))
                    && kind(noun).is_none_or(|cls| cls == ast::ObjectFilterCls::Token),
            );
        }
        let described = self.paths.filter(&format!("{at}/filter"))?;
        // "For each of those creatures": the noun is the group's.
        let described = match described.from_among.as_deref() {
            Some(ast::ObjectRef::That(group)) => &group.filter,
            _ => described,
        };
        if described.any_of.is_some() || described.all_of.is_some() && !types.is_empty() {
            return None;
        }
        Some(
            holds(types, described.types.as_deref())
                && holds(subtypes, described.subtypes.as_deref())
                && kind(noun).is_none_or(|cls| described.cls == Some(cls))
                && noun
                    .control
                    .as_ref()
                    .is_none_or(|control| described.control.as_ref() == Some(control)),
        )
    }

    /// CR 201.5: whether `at` prints the source, by "this <type>" or by name.
    pub(in super::super) fn prints_source(&self, at: &str) -> bool {
        matches!(
            self.paths.object(at),
            Some(ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_))
        )
    }

    /// CR 201.5: whether the pronoun at `path` is printed "he", "she", "him",
    /// "her" or "his". The parser rewrites one to "it" only where it proves
    /// the word means the card itself (`oracle-parser/src/source-pronouns.ts`).
    /// A name's edit is a "~".
    pub(super) fn personal(&self, path: &str) -> bool {
        let Some(Some(start)) = self.starts.get(path) else {
            return false;
        };
        (self.printed_names.iter())
            .any(|(word, _)| word.start == *start && !self.text[word.clone()].starts_with('~'))
    }

    /// Whether the mention `named` at `at` is the card itself, or what an
    /// instruction made of it (CR 400.7).
    pub(super) fn is_the_card(&self, named: &Named, at: &str) -> bool {
        let printed = |at: &str| {
            self.personal(at)
                || matches!(
                    steps::reference(self.paths, at),
                    Some(steps::Reference::Source)
                )
        };
        match named {
            Named::Source => true,
            Named::Produced { moved, .. } => {
                (moved.iter()).any(|(named, at)| self.is_the_card(named, at))
                    || printed(&format!("{at}/what"))
            }
            _ => printed(at),
        }
    }

    /// CR 109.2: whether `at` is a described permanent its instruction leaves
    /// on the battlefield, so that no later "card" can be it.
    pub(super) fn permanent_in_place(&self, at: &str) -> bool {
        let Some((step, "what" | "on")) = at.rsplit_once('/') else {
            return false;
        };
        let permanent = self.paths.filter(&format!("{at}/filter")).is_some_and(|f| {
            f.zone.is_none()
                && f.from_among.is_none()
                && !matches!(f.cls, Some(cls) if cls != ast::ObjectFilterCls::Permanent)
        });
        permanent
            && self.paths.effect(step).is_some_and(|effect| {
                let row = steps::effect(effect);
                !row.may_move() && row.makes.is_none()
            })
    }

    /// CR 400.7, 701.21a: whether `path` is what an instruction pumps or
    /// gives abilities to, and the instruction at `step` took its objects off
    /// the battlefield: an object that is gone gains nothing, so the words
    /// name another one.
    pub(super) fn gone_from_play(&self, step: &str, path: &str) -> bool {
        path.strip_suffix("/what").is_some_and(|reader| {
            matches!(
                self.paths.effect(reader),
                Some(ast::Effect::Pump(_) | ast::Effect::GainAbilities(_))
            )
        }) && matches!(
            self.paths.effect(step),
            Some(ast::Effect::Sacrifice(_) | ast::Effect::ReturnToHand(_))
        )
    }

    /// CR 608.2c, 614.9: "If a Dragon is dealt damage this way, destroy it"
    /// names what the damage was dealt to.
    pub(super) fn dealt_to(&self, anaphor: &Anaphor<'_>) -> Option<(ResolvedRef, String)> {
        let sentence = sentence_of(anaphor.path);
        let asks = format!("{sentence}/condition");
        let hit = |(at, node): (&str, ast::AbilityNode<'_>)| {
            within(&asks, at)
                && matches!(node, ast::AbilityNode::Filter(filter)
                    if crate::rules::dealt_this_way(filter).is_some())
        };
        if !anaphor.it || within(&asks, anaphor.path) || !self.paths.nodes().any(hit) {
            return None;
        }
        let dealt = (self.paths.nodes())
            .filter(|(at, _)| {
                matches!(self.paths.effect(at), Some(ast::Effect::Damage(_)))
                    && mode_split(at).0 == mode_split(&sentence).0
                    && order(at) < order(&sentence)
            })
            .max_by_key(|(at, _)| order(at))?;
        let step = dealt.0.to_owned();
        Some((ResolvedRef::Past(Past::Step(step.clone())), step))
    }

    /// CR 608.2h: the damage source, for "its" in the amount its own
    /// instruction prints before the recipient ("This creature deals damage
    /// equal to its power to that creature").
    pub(super) fn dealt_by(&self, anaphor: &Anaphor<'_>) -> Option<(ResolvedRef, String)> {
        let step = instruction(anaphor.path)?;
        let amount = format!("{step}/amount");
        if !anaphor.it
            || !within(&amount, anaphor.path)
            || !matches!(self.paths.effect(step), Some(ast::Effect::Damage(_)))
        {
            return None;
        }
        let start = |at: String| self.starts.get(&at).copied().flatten();
        // One phrase "each deal damage equal to their power to ..." is printed
        // once for every step it makes.
        let shared = step.rsplit_once("/steps/").is_some_and(|(whole, _)| {
            matches!(self.paths.effect(whole), Some(ast::Effect::Simultaneous(_)))
        });
        match (start(amount), start(format!("{step}/to"))) {
            (Some(amount), Some(to)) if amount <= to => {}
            (None, _) | (_, None) if shared => {}
            _ => return None,
        }
        let source = format!("{step}/source");
        let entry = self.out.iter().find(|entry| entry_path(entry) == source)?;
        let named = match entry {
            RefEntry::Ref(row) => (*row.r#ref).clone(),
            _ if matches!(self.paths.object(&source), Some(ast::ObjectRef::Each(_))) => {
                super::super::bound_var(&source)
            }
            _ => return None,
        };
        Some((named, source))
    }
}
