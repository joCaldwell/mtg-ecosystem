//! CR 608.2c: what a printed "other" or "another" excludes, when the forms
//! [`Walker::other`] proves one by one do not decide it.
//!
//! "Another land" is other than a land already named. The candidates are the
//! source and every object printed before the word; each is rated against
//! the noun by its own printed description, and the word means the one that
//! fits best. Two that fit equally well reject.

use super::discourse::{mode_step, within};
use super::tree::step_of;
use super::*;

/// How well an object's printed description agrees with the noun.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    No,
    /// Nothing printed decides it ("target permanent ... another creature").
    Possible,
    Certain,
}

/// Whose an object is, as printed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    You,
    Opponent,
    /// A player the text names whose side it does not settle.
    Someone,
    Unsaid,
}

/// What the text says an object is.
struct Described<'a> {
    /// Card types and subtypes, in the archive's spellings.
    words: Vec<&'a str>,
    /// `words` are the object's whole type line.
    whole: bool,
    spell: bool,
    side: Side,
}

impl<'a> Described<'a> {
    fn of(filter: &'a ast::ObjectFilter) -> Self {
        fn collect<'a>(filter: &'a ast::ObjectFilter, words: &mut Vec<&'a str>) {
            words.extend(filter.types.iter().flatten().map(String::as_str));
            words.extend(filter.subtypes.iter().flatten().map(String::as_str));
            for part in filter.all_of.iter().chain(&filter.any_of).flatten() {
                collect(part, words);
            }
        }
        let mut words = vec![];
        collect(filter, &mut words);
        Self {
            words,
            whole: false,
            spell: filter.cls == Some(ast::ObjectFilterCls::Spell),
            side: side(filter),
        }
    }

    fn says(&self, word: &str) -> bool {
        self.words
            .iter()
            .any(|said| said.eq_ignore_ascii_case(word))
    }

    fn typed(&self) -> bool {
        CARD_TYPES.iter().any(|kind| self.says(kind))
    }

    /// Whether the object is of the noun's types; where it is, and who
    /// controls it, are the caller's.
    fn fits(&self, noun: &ast::ObjectFilter) -> Fit {
        let unsaid = |known: bool| if known { Fit::No } else { Fit::Possible };
        let word = |word: &String, known: bool| {
            if self.says(word) {
                Fit::Certain
            } else {
                unsaid(known)
            }
        };
        let mut fit = Fit::Certain;
        for kind in noun.types.iter().flatten() {
            fit = fit.min(word(kind, self.whole || self.typed()));
        }
        for subtype in noun.subtypes.iter().flatten() {
            fit = fit.min(word(subtype, self.whole));
        }
        for kind in noun.non_types.iter().flatten() {
            if self.says(kind) {
                return Fit::No;
            }
        }
        for part in noun.all_of.iter().flatten() {
            fit = fit.min(self.fits(part));
        }
        if let Some(parts) = &noun.any_of {
            fit = fit.min(parts.iter().map(|p| self.fits(p)).max().unwrap_or(Fit::No));
        }
        fit
    }
}

const CARD_TYPES: [&str; 8] = [
    "artifact",
    "battle",
    "creature",
    "enchantment",
    "instant",
    "land",
    "planeswalker",
    "sorcery",
];

fn side(filter: &ast::ObjectFilter) -> Side {
    match (&filter.control, filter.controlled_by.as_deref()) {
        (Some(ast::ObjectFilterControl::You), _) => Side::You,
        (Some(ast::ObjectFilterControl::Opponent | ast::ObjectFilterControl::NotYou), _) => {
            Side::Opponent
        }
        (None, Some(who)) => player_side(who),
        _ => Side::Unsaid,
    }
}

fn player_side(who: &ast::PlayerRef) -> Side {
    match who {
        ast::PlayerRef::You(_) => Side::You,
        ast::PlayerRef::AnOpponent(_)
        | ast::PlayerRef::EachOpponent(_)
        | ast::PlayerRef::TargetOpponent(_) => Side::Opponent,
        _ => Side::Someone,
    }
}

impl Walker<'_> {
    /// CR 603.2, 608.2c: the event's object besides the attached permanent
    /// it is about, when `path` prints "the other creature" of the two.
    pub(super) fn host_opponent(&self, path: &str) -> Option<EventObjectRole> {
        let Some(ast::ObjectRef::That(that)) = self.paths.object(path) else {
            return None;
        };
        if that.filter.other != Some(true)
            || that.plural.is_some()
            || self.kind != "triggered"
            || !path.starts_with("/effects/")
        {
            return None;
        }
        let hosted = |at: &str| matches!(self.paths.object(at), Some(ast::ObjectRef::Variant29(_)));
        let subjects = match self.paths.trigger("/trigger")? {
            ast::Trigger::AnyOf(any) => (0..any.events.len())
                .map(|at| format!("/trigger/events/{at}/what"))
                .collect(),
            _ => vec!["/trigger/what".to_owned()],
        };
        if !subjects.iter().all(|at| hosted(at)) {
            return None;
        }
        let mut roles: Vec<_> = (self.event_objects.iter())
            .filter(|(at, _)| !hosted(at))
            .map(|(_, role)| *role)
            .collect();
        roles.dedup();
        match roles.as_slice() {
            [role] => Some(*role),
            _ => None,
        }
    }

    /// The object the "other" printed in `parent` (at `path`) excludes.
    pub(super) fn excluded(&self, parent: &str, path: &str) -> Proof<ResolvedRef> {
        if let Some(ast::ObjectRef::AnyTarget(_)) = self.paths.object(parent) {
            return self.other_recipient(parent, path);
        }
        let noun = self
            .paths
            .filter(parent)
            .ok_or_else(|| no("other:context"))?;
        // CR 601.2h, 602.2b, 702.138a: what a cost calls "another" is other
        // than the spell or the source of the ability it pays for.
        if path.starts_with("/costs/")
            || path.starts_with("/keywords/") && path.contains("/cost/")
            || path.contains("/costDefinition/")
        {
            return Ok(source());
        }
        // "Other creatures that share a creature type with it", "all other
        // cards with the same name as that card": the object compared with.
        for index in 0..noun.characteristic_relations.iter().flatten().count() {
            let with = format!("{parent}/characteristicRelations/{index}/with/what");
            let compared = self.out.iter().find_map(|entry| match entry {
                RefEntry::Ref(row) if row.path == with => Some(row.r#ref.as_ref().clone()),
                _ => None,
            });
            if let Some(object) = compared {
                return Ok(object);
            }
        }
        // "Each other creature becomes a copy of target nonlegendary creature."
        if let Some(step) = step_of(path)
            && within(&format!("{step}/what"), path)
        {
            let copied = format!("{step}/spec/copyOf");
            let target = self.out.iter().find_map(|entry| match entry {
                RefEntry::Ref(row) if row.path == copied => match row.r#ref.as_ref() {
                    ResolvedRef::Target(target) => Some(target.slot),
                    _ => None,
                },
                _ => None,
            });
            if let Some(slot) = target {
                return Ok(target_ref(slot));
            }
        }
        if self.per_member(path) {
            return Err(no("other:member"));
        }
        self.best_fit(noun, parent, path)
    }

    /// CR 115.4: "any other target" is other than the ability's one earlier
    /// target, or else than the object that deals the damage.
    fn other_recipient(&self, parent: &str, path: &str) -> Proof<ResolvedRef> {
        let mut earlier: Vec<i64> = self
            .out
            .iter()
            .filter_map(|entry| match entry {
                RefEntry::Ref(row) => match row.r#ref.as_ref() {
                    ResolvedRef::Target(target)
                        if !within(parent, &row.path)
                            && in_scope(&row.path, path)
                            && !row.path.contains("/source") =>
                    {
                        Some(target.slot)
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect();
        earlier.sort_unstable();
        earlier.dedup();
        let dealer = step_of(path)
            .map(|step| format!("{step}/source"))
            .and_then(|dealer| {
                self.out.iter().find_map(|entry| match entry {
                    RefEntry::Ref(row) if row.path == dealer => Some(row.r#ref.as_ref().clone()),
                    _ => None,
                })
            });
        match (earlier.as_slice(), dealer) {
            ([_, ..], _) => self
                .last_distinct(&earlier)
                .map(target_ref)
                .ok_or_else(|| no("other:target")),
            ([], Some(dealer)) if self.permanent || !matches!(dealer, ResolvedRef::Source(_)) => {
                Ok(dealer)
            }
            _ => Err(no("other:target")),
        }
    }

    /// CR 115.3: the last of `slots`, when each after the first is itself
    /// "another target" than those before it: a further "another" is other
    /// than all of them.
    fn last_distinct(&self, slots: &[i64]) -> Option<i64> {
        let distinct = |at: &str| {
            self.out.iter().any(|entry| {
                matches!(entry, RefEntry::Ref(row)
                    if row.path.strip_suffix("/other").is_some_and(|noun| {
                        noun.strip_suffix("/filter").unwrap_or(noun) == at
                    }) && matches!(*row.r#ref, ResolvedRef::Target(_)))
            })
        };
        let (last, _) = slots.split_last()?;
        slots[1..]
            .iter()
            .all(|slot| {
                self.mentions
                    .iter()
                    .any(|(named, at)| *named == Named::Target(*slot) && distinct(at))
            })
            .then_some(*last)
    }

    /// "Skeletons you control get +X/+0, where X is the number of other
    /// Skeletons": the word excludes each member in turn, which no single
    /// reference names.
    fn per_member(&self, path: &str) -> bool {
        let step = match step_of(path) {
            Some(step) => step,
            None if path.starts_with("/effect/modifiers/")
                || path.starts_with("/effect/bindings/") =>
            {
                "/effect"
            }
            None => return false,
        };
        let what = format!("{step}/what");
        !within(&what, path)
            && !path.starts_with(&format!("{step}/condition/"))
            && matches!(
                self.paths.object(&what),
                Some(ast::ObjectRef::All(_) | ast::ObjectRef::Each(_))
            )
    }

    fn best_fit(&self, noun: &ast::ObjectFilter, parent: &str, path: &str) -> Proof<ResolvedRef> {
        let graveyard = noun
            .zone
            .as_deref()
            .is_some_and(|zone| zone.zone == ast::Zone::Graveyard);
        let asked = self.noun_side(noun, parent);
        // One target phrase that several instructions share is printed once.
        let selection = |at: &str| match self.paths.object(at) {
            Some(ast::ObjectRef::Target(target)) => target.selection_id.as_deref(),
            _ => None,
        };
        let own = selection(parent.strip_suffix("/filter").unwrap_or(parent));
        let mut rated = vec![(self.source_fit(noun, graveyard, asked), source())];
        let mut rate = |described: &Described<'_>, named: ResolvedRef| {
            let mut fit = described.fits(noun);
            if noun.cls == Some(ast::ObjectFilterCls::Spell) && !described.spell {
                fit = Fit::No;
            }
            match (asked, described.side) {
                (Side::You, Side::Opponent) | (Side::Opponent, Side::You) => fit = Fit::No,
                _ => {}
            }
            match rated.iter_mut().find(|(_, known)| *known == named) {
                Some((known, _)) => *known = (*known).max(fit),
                None => rated.push((fit, named)),
            }
        };
        // CR 603.2: the event's objects. A trigger's own description can
        // mean only the source or its host.
        for (at, role) in &self.event_objects {
            let died = matches!(
                role,
                EventObjectRole::Died | EventObjectRole::LeftBattlefield
            );
            if graveyard {
                // CR 400.7e: in the graveyard the event's object is the card
                // it became.
                if died && self.source_event_role().is_none_or(|own| own == *role) {
                    let card = event_object(EventObjectRole::ZoneChangeSuccessor);
                    match self.paths.object(at).and_then(filter_of) {
                        Some(filter) => rate(&Described::of(filter), card),
                        None => rate(&self.printed_line(), card),
                    }
                }
                continue;
            }
            if path.starts_with("/trigger/") && event_mention(path) || self.prints_source(at) {
                continue;
            }
            match self.paths.object(at) {
                Some(ast::ObjectRef::Variant29(host)) => {
                    rate(&hosted(&host.noun), event_object(*role));
                }
                object => {
                    let filter = object.and_then(filter_of).or_else(|| self.paths.filter(at));
                    // "Another creature" is itself other than the source, so
                    // a later "other creatures" shares that antecedent.
                    if let Some(filter) = filter.filter(|filter| filter.other != Some(true)) {
                        rate(&Described::of(filter), event_object(*role));
                    }
                }
            }
        }
        let hosted_event = self
            .event_objects
            .iter()
            .any(|(at, _)| matches!(self.paths.object(at), Some(ast::ObjectRef::Variant29(_))));
        for (named, at) in &self.mentions {
            if within(parent, at) || !in_scope(at, path) || own.is_some() && selection(at) == own {
                continue;
            }
            match named {
                Named::Target(slot) if !graveyard || self.card_target(at) => {
                    match self.paths.object(at) {
                        Some(ast::ObjectRef::Target(target)) => {
                            rate(&Described::of(&target.filter), target_ref(*slot));
                        }
                        Some(ast::ObjectRef::AnyTarget(_)) => {
                            rate(&unsaid(), target_ref(*slot));
                        }
                        _ => {}
                    }
                }
                Named::Attached if !graveyard && !(hosted_event && !event_mention(path)) => {
                    if let Some(ast::ObjectRef::Variant29(host)) = self.paths.object(at) {
                        rate(
                            &hosted(&host.noun),
                            ResolvedRef::AttachedTo(Box::new(ResolvedRefAttachedTo {})),
                        );
                    }
                }
                _ => {}
            }
        }
        // What an earlier instruction of a spell chose or moved. An
        // ability's sentences keep meaning its source.
        if !self.permanent || rated[0].0 == Fit::No {
            let earlier = self.mentions.iter().any(|(named, at)| {
                // "Choose a token": the step itself names what it chose.
                let chosen = match self.paths.effect(at) {
                    Some(ast::Effect::ChooseObject(_)) => Some(format!("{at}/what")),
                    _ => None,
                };
                (chosen.is_some() || matches!(named, Named::Selection))
                    && mode_step(at).is_some_and(|step| after(step, path) && in_scope(at, path))
                    && Some(at.as_str()) != parent.strip_suffix("/filter")
                    && (self.paths.object(chosen.as_deref().unwrap_or(at)))
                        .and_then(filter_of)
                        .is_some_and(|filter| Described::of(filter).fits(noun) != Fit::No)
            });
            if earlier && rated.iter().all(|(fit, _)| *fit == Fit::No) {
                let named = [false, true].into_iter().find_map(|one| {
                    self.antecedent(&Anaphor {
                        path,
                        it: false,
                        one,
                        cls: noun.cls,
                        types: &[],
                        described: false,
                    })
                    .ok()
                });
                if let Some(result) = named.filter(|named| named.past().is_some_and(Past::own)) {
                    return Ok(result);
                }
            }
        }
        let best = rated.iter().map(|(fit, _)| *fit).max().unwrap_or(Fit::No);
        if best == Fit::No {
            return Err(no("other:context"));
        }
        rated.retain(|(fit, _)| *fit == best);
        let mut slots: Vec<i64> = rated
            .iter()
            .filter_map(|(_, object)| match object {
                ResolvedRef::Target(target) => Some(target.slot),
                _ => None,
            })
            .collect();
        slots.sort_unstable();
        // CR 115.3: "another target" is other than the targets before it.
        if !slots.is_empty() && (own.is_some() || slots.len() == rated.len()) {
            return self
                .last_distinct(&slots)
                .map(target_ref)
                .ok_or_else(|| no("other:context"));
        }
        match rated.pop() {
            Some((_, object)) if rated.is_empty() => Ok(object),
            _ => Err(no("other:context")),
        }
    }

    /// Who controls what the noun counts: its own words, or the player whose
    /// permanents a condition counts.
    fn noun_side(&self, noun: &ast::ObjectFilter, parent: &str) -> Side {
        match side(noun) {
            Side::Unsaid => {}
            said => return said,
        }
        match parent
            .strip_suffix("/value/of")
            .and_then(|at| self.paths.condition(at))
        {
            Some(ast::Condition::Compare(compare))
                if let ast::Amount::Count(count) = &*compare.value
                    && let Some(who) = &count.who =>
            {
                player_side(who)
            }
            _ => Side::Unsaid,
        }
    }

    /// The source's own type line.
    fn printed_line(&self) -> Described<'_> {
        Described {
            words: self.line.unwrap_or_default().split_whitespace().collect(),
            whole: self.line.is_some(),
            spell: !self.permanent,
            side: Side::You,
        }
    }

    fn source_fit(&self, noun: &ast::ObjectFilter, graveyard: bool, asked: Side) -> Fit {
        let printed = self.printed_line();
        // CR 111.1: a printed card is no token.
        if noun.cls == Some(ast::ObjectFilterCls::Token) {
            return Fit::No;
        }
        if noun.cls == Some(ast::ObjectFilterCls::Spell) {
            // CR 111.1, 601.2i: the spell this is, or was as it was cast.
            return if printed.spell { Fit::Certain } else { Fit::No };
        }
        // CR 113.6: an ability that says "this card" works off the
        // battlefield, from the graveyard unless its cost discards it.
        let card = self.paths.nodes().any(|(_, node)| {
            matches!(node, ast::AbilityNode::Object(ast::ObjectRef::This(this)) if this.noun == "card")
        }) && !self.left;
        if printed.spell || card != graveyard {
            return Fit::No;
        }
        match asked {
            Side::Opponent => Fit::No,
            // "That player controls": the source only if it is you.
            Side::Someone => printed.fits(noun).min(Fit::Possible),
            Side::You | Side::Unsaid => printed.fits(noun),
        }
    }

    /// Whether the target at `at` is a card in a graveyard.
    fn card_target(&self, at: &str) -> bool {
        matches!(self.paths.object(at), Some(ast::ObjectRef::Target(target))
            if target.filter.cls == Some(ast::ObjectFilterCls::Card))
    }
}

fn filter_of(object: &ast::ObjectRef) -> Option<&ast::ObjectFilter> {
    match object {
        ast::ObjectRef::Filter(set) => Some(&set.filter),
        ast::ObjectRef::Target(set) => Some(&set.filter),
        ast::ObjectRef::All(set) => Some(&set.filter),
        ast::ObjectRef::Each(set) => Some(&set.filter),
        _ => None,
    }
}

fn hosted(noun: &str) -> Described<'_> {
    Described {
        words: vec![noun],
        ..unsaid()
    }
}

fn unsaid<'a>() -> Described<'a> {
    Described {
        words: vec![],
        whole: false,
        spell: false,
        side: Side::Unsaid,
    }
}
