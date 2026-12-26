//! CR 608.2c: stages 4–6 of object anaphor resolution (coreference, salience, and liveness).

use super::position::{instruction, mode_step, order, sentence_of};
use super::referent::Agreement;
use super::{Anaphor, Named, Referent, Tier, within};
use crate::ast;
use crate::compose::block_account::{
    Past, Proof, RefEntry, ResolvedRef, Walker, acts_on, after, antecedents, bound_var, entry_path,
    in_scope, mode_split, no, operand, printed_number, source, steps, target_ref,
};
use crate::resolution::{self, printed_events};

impl Walker<'_> {
    /// Recency within a noun class: of `Acted` candidates printed in
    /// different sentences of one mode, the one in the latest sentence. It
    /// is not applied to a later instruction's elided repeat of its
    /// sentence's subject, which names what that subject named; nor when
    /// the latest candidate's sentence holds only under a state condition
    /// (its object may not exist), a typed noun's candidate is not
    /// described with that type, or a plural names one chosen object.
    fn most_recent<'r>(
        &self,
        anaphor: &Anaphor<'_>,
        ranked: &'r [Referent],
        tier: Tier,
    ) -> Option<&'r Referent> {
        if tier != Tier::Acted || self.declared_apart(ranked) {
            return None;
        }
        let index = |c: &Referent| {
            let sentence = sentence_of(&c.at);
            let (mode, local) = mode_split(&sentence);
            let n = local.strip_prefix("/effects/")?.parse::<usize>().ok()?;
            Some((mode.to_owned(), n))
        };
        let placed: Vec<(String, usize)> = ranked.iter().map(index).collect::<Option<_>>()?;
        let mut sentences: Vec<usize> = placed.iter().map(|(_, n)| *n).collect();
        sentences.sort_unstable();
        sentences.dedup();
        if sentences.len() != ranked.len() || placed.iter().any(|(mode, _)| *mode != placed[0].0) {
            return None;
        }
        let latest = sentences.last()?;
        let (pick, _) = ranked.iter().zip(&placed).find(|(_, (_, n))| n == latest)?;

        if self.elided_subject(anaphor.path).is_some() {
            return None;
        }
        let sentence = self.paths.sentence(&sentence_of(&pick.at))?;
        if !matches!(
            sentence.condition.as_deref(),
            None | Some(
                ast::Condition::YouDo(_) | ast::Condition::YouDont(_) | ast::Condition::Pays(_)
            )
        ) {
            return None;
        }
        if !anaphor.types.is_empty() {
            let described = self
                .paths
                .filter(&format!("{}/filter", pick.at))
                .or_else(|| self.paths.filter(&format!("{}/what/filter", pick.at)))
                .and_then(|filter| filter.types.as_deref())?;
            if !anaphor.types.iter().all(|t| described.contains(t)) {
                return None;
            }
        }
        if self.one_object(&pick.at) && !anaphor.one {
            return None;
        }
        Some(pick)
    }

    /// CR 608.2c: whether `candidates` hold two targets that "choose target
    /// ..." declared. Neither is nearer than the other: only words tell them
    /// apart.
    fn declared_apart<'r>(&self, candidates: impl IntoIterator<Item = &'r Referent>) -> bool {
        let declared = |c: &&Referent| matches!(&c.named, Ok(ResolvedRef::Target(target)) if self.declared(target.slot));
        candidates.into_iter().filter(declared).count() > 1
    }

    /// Whether "choose target ..." declared the target `slot`.
    fn declared(&self, slot: i64) -> bool {
        (self.mentions.iter()).any(|(named, at)| *named == Named::Target(slot) && self.declares(at))
    }

    /// CR 608.2c: the one object an instruction's "it" has its own sentence
    /// mention before it, in printed order: a leading condition's source
    /// ("If this spell was kicked, it ..."; the AST marks a trailing one),
    /// then each object the sentence's earlier instructions refer to.
    /// `true` when the mention is the leading condition's. Players are not
    /// objects; a condition's other reference, an object an earlier
    /// instruction introduces, or two objects leave salience to the tiers.
    /// Between two declared targets, a leading condition's object counts
    /// whatever it is, and a trailing condition's "it" is what its sentence's
    /// instructions name.
    fn sentence_mention(&self, anaphor: &Anaphor<'_>) -> Option<(ResolvedRef, bool)> {
        let path = anaphor.path;
        let sentence = sentence_of(path);
        let instructions = format!("{sentence}/steps/");
        let condition = format!("{sentence}/condition");
        let printed = self.paths.sentence(&sentence)?;
        let two = (self.mentions.iter())
            .filter(|(named, at)| matches!(named, Named::Target(_)) && self.declares(at))
            .nth(1)
            .is_some();
        let trailing = two && printed.condition_position.is_some() && within(&condition, path);
        if !anaphor.it || !trailing && !path.starts_with(&instructions) {
            return None;
        }
        let mut mentions: Vec<(ResolvedRef, bool)> = vec![];
        if printed.condition.is_some() && printed.condition_position.is_none() {
            for object in &self.tree.objects {
                let within = object
                    .path
                    .strip_prefix(&condition)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
                if !within {
                    continue;
                }
                match steps::reference(self.paths, &object.path) {
                    // CR 201.5: "this spell"; a trigger about its source
                    // names it as the event's object instead.
                    Some(steps::Reference::Source) if !self.source_event => {
                        mentions.push((source(), true));
                    }
                    Some(steps::Reference::Object(named)) if two => {
                        let of = Anaphor::printed(&object.path, named)?;
                        mentions.push((self.antecedent(&of).ok()?, true));
                    }
                    Some(_) => return None,
                    None => {}
                }
            }
        }
        // An earlier instruction of the sentence; the anaphor's own
        // instruction's subject is not its antecedent ("this enchantment
        // deals 2 damage to it").
        let index = |p: &str| {
            p.strip_prefix(&instructions)
                .and_then(|rest| rest.split('/').next())
                .and_then(|i| i.parse::<usize>().ok())
        };
        let own = if trailing { usize::MAX } else { index(path)? };
        let earlier = |p: &str| index(p).is_some_and(|i| i < own);
        // An object an earlier instruction introduces ("search for a
        // card", "create a token") is a mention no reference records.
        let referenced = |at: &str| {
            self.out
                .iter()
                .any(|entry| matches!(entry, RefEntry::Ref(_)) && entry_path(entry) == at)
        };
        if self
            .mentions
            .iter()
            .any(|(named, at)| !matches!(named, Named::Player(_)) && earlier(at) && !referenced(at))
        {
            return None;
        }
        for entry in &self.out {
            let RefEntry::Ref(row) = entry else { continue };
            let at = entry_path(entry);
            if !earlier(at) {
                continue;
            }
            let object = match row.r#ref.as_ref() {
                ResolvedRef::Controller(_)
                | ResolvedRef::EventPlayer(_)
                | ResolvedRef::AnnouncedX(_) => false,
                ResolvedRef::Target(target) => self
                    .mentions
                    .iter()
                    .any(|(named, _)| *named == Named::Target(target.slot)),
                _ => true,
            };
            if object && !mentions.iter().any(|(m, _)| m == row.r#ref.as_ref()) {
                mentions.push((row.r#ref.as_ref().clone(), false));
            }
        }
        match mentions.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        }
    }

    /// What the instruction the anaphor stands in can act on, as things are
    /// when it does.
    fn usable(&self, anaphor: &Anaphor<'_>, candidates: &mut Vec<Referent>) {
        // CR 400.7, 608.2c: what left the battlefield can't be put a counter
        // on, so the words name something still there.
        let gone = |c: &Referent| {
            self.departed(c)
                || matches!(&c.named, Ok(named) if named.past().is_some_and(Past::own))
                    && mode_step(&c.at).is_some_and(|step| self.left_play(step))
        };
        if self.acts_in_play(anaphor) && candidates.iter().any(|c| !gone(c)) {
            candidates.retain(|c| !gone(c));
        }
        // CR 614.15: the half that is performed comes before what the other
        // would have found ("instead search for three ..., put them ...").
        if let Some((half, _)) = anaphor.path.rsplit_once("/instead/")
            && let half = format!("{half}/instead")
            && candidates.iter().any(|c| within(&half, &c.at))
        {
            candidates.retain(|c| !self.other_half(&c.at, anaphor.path));
        }
        // CR 701.3a: what is attached is not what it is attached to.
        if let Some(step) = anaphor.path.strip_suffix("/to")
            && matches!(self.paths.effect(step), Some(ast::Effect::Attach(_)))
            && let Some(attached) = self.acted_on(step)
            && candidates.len() > 1
        {
            candidates.retain(|c| c.named.as_ref() != Ok(&attached));
        }
    }

    /// CR 608.2c: in the instructions of "for each creature token you
    /// control", "it" is the token they are being done for, whatever an
    /// earlier sentence made.
    fn inner_circle(&self, candidates: &mut Vec<Referent>) {
        let each = candidates
            .iter()
            .filter(|c| matches!(c.named, Ok(ResolvedRef::BoundVar(_))))
            .filter_map(|c| c.at.strip_suffix("/each"))
            .max_by_key(|step| step.len())
            .map(str::to_owned);
        if let Some(step) = each {
            candidates.retain(|c| within(&step, &c.at));
        }
    }

    /// Stage 4: several mentions of one thing are one mention.
    fn same_thing(&self, anaphor: &Anaphor<'_>, candidates: &mut Vec<Referent>) {
        // CR 111.1, 608.2c: "those tokens", and "them" after a loop, are what
        // it made, not the group it was performed for.
        if anaphor.types.is_empty() {
            let made: Vec<_> = (candidates.iter())
                .filter(|c| matches!(self.paths.effect(&c.at), Some(ast::Effect::ForEach(_))))
                .map(|c| format!("{}/each", c.at))
                .collect();
            candidates.retain(|c| !made.contains(&c.at));
        }
        // CR 201.5: an event about the source and the source are one object.
        if candidates.len() > 1 && candidates.iter().all(|c| self.prints_source(&c.at)) {
            let event = candidates
                .iter()
                .position(|c| self.left && matches!(c.named, Ok(ResolvedRef::EventObject(_))));
            let kept = candidates.swap_remove(event.unwrap_or(candidates.len() - 1));
            *candidates = vec![kept];
        }
        // "Creatures you control get +1/+1 and gain lifelink": the later
        // instructions of a sentence repeat its one printed subject.
        if let [first, rest @ ..] = candidates.as_slice()
            && !rest.is_empty()
            && let Some(subject @ ast::ObjectRef::All(_)) = self.paths.object(&first.at)
            && rest.iter().all(|c| {
                sentence_of(&c.at) == sentence_of(&first.at)
                    && self.paths.object(&c.at) == Some(subject)
            })
        {
            candidates.truncate(1);
        }
        // CR 400.7, 608.2h: "exile target creature, then return that card":
        // what an instruction acted on and what it became are one entity,
        // named as the latest object. A permanent's noun after a move off the
        // battlefield ("create a token that's a copy of that creature") reads
        // the permanent it was.
        let permanent = !anaphor.types.is_empty()
            && anaphor.cls.is_none()
            && !operand(mode_split(anaphor.path).1);
        let before = |from: &ResolvedRef| {
            let past = from.past().filter(|past| past.own())?;
            let at = past.path()?;
            let next = self.acted_on(at)?;
            let earlier = |next: &str| order(next) < order(at);
            (next.past().and_then(Past::path))
                .is_none_or(earlier)
                .then_some(next)
        };
        let replaced: Vec<usize> = (candidates.iter().enumerate())
            .filter_map(|(later, c)| {
                let (from, card) = c.produced_from.as_ref()?;
                let earlier = std::iter::successors(Some(from.clone()), before)
                    .find_map(|from| {
                        (candidates.iter()).position(|e| e.named.as_ref() == Ok(&from))
                    })
                    .filter(|earlier| *earlier != later)?;
                Some(if *card && permanent { later } else { earlier })
            })
            .collect();
        let mut index = 0..;
        candidates.retain(|_| !index.next().is_some_and(|at| replaced.contains(&at)));
    }

    /// Stage 5: the one most salient candidate.
    pub(super) fn salient(
        &self,
        anaphor: &Anaphor<'_>,
        mut candidates: Vec<Referent>,
        agreement: &Agreement,
    ) -> Proof<Referent> {
        let path = anaphor.path;
        // CR 608.2c: "If this spell was kicked, it deals damage ...", "put a
        // +1/+1 counter on that creature and it gains haste": "it" names the
        // one object its own sentence mentioned before it, or what an
        // instruction made of that object (stage 4), over objects only an
        // earlier sentence names.
        if agreement.found.is_empty()
            && let Some((mention, condition)) = self.sentence_mention(anaphor)
        {
            let same = |c: &Referent| {
                c.named.as_ref() == Ok(&mention)
                    || c.produced_from
                        .as_ref()
                        .is_some_and(|(from, _)| from == &mention)
            };
            if candidates.iter().any(same) {
                candidates.retain(same);
            } else if condition {
                // The leading condition's mention is accounted after the
                // instructions it governs.
                candidates = vec![Referent {
                    named: Ok(mention),
                    tier: Tier::Fallback,
                    at: format!("{}/condition", sentence_of(path)),
                    produced_from: None,
                    near: true,
                }];
            }
        }
        // "Put a number of counters equal to its power on target creature": a
        // pronoun names something printed before it.
        let start = |at: &str| self.starts.get(at).copied().flatten();
        let later = |c: &Referent| {
            mode_step(&c.at) == mode_step(anaphor.path)
                && (start(anaphor.path).zip(start(&c.at))).is_some_and(|(word, at)| word < at)
        };
        if anaphor.it && candidates.iter().any(|c| !later(c)) {
            candidates.retain(|c| !later(c));
        }
        // "This creature deals 2 damage to itself": its own clause's subject.
        let printed = start(path).and_then(|at| self.text.get(at..));
        if let Some(step) = path.strip_suffix("/to/ref")
            && printed.is_some_and(|words| words.starts_with("itself"))
            && let source = format!("{step}/source")
            && candidates.iter().any(|c| c.at == source)
        {
            candidates.retain(|c| c.at == source);
        }
        if candidates.iter().any(|c| c.tier != Tier::Fallback) {
            candidates.retain(|c| c.tier != Tier::Fallback);
        }
        self.usable(anaphor, &mut candidates);
        self.inner_circle(&mut candidates);
        // CR 701.23a: "search their library for a card, put that card (it)
        // onto the battlefield": the pronoun names the card the sentence's
        // search found, over objects an earlier sentence named; an object a
        // later instruction of the sentence made (CR 400.7) may be meant.
        // CR 701.20a: "reveal cards ... until you reveal a creature card. Put
        // that card onto the battlefield" names the card the reveal found.
        if let [card] = agreement.found.as_slice()
            && candidates.len() > 1
            && !agreement.near
        {
            candidates.retain(|c| c.named.as_ref() == Ok(card));
        }
        self.same_thing(anaphor, &mut candidates);
        // CR 701.14a: a creature fights another one.
        if let Some(step) = path.strip_suffix("/b")
            && candidates.len() > 1
            && let Some(first) = self.out.iter().find_map(|entry| match entry {
                RefEntry::Ref(row) if row.path == format!("{step}/a") => Some(&*row.r#ref),
                _ => None,
            })
        {
            candidates.retain(|c| c.named.as_ref() != Ok(first));
        }
        let Some(best) = candidates.iter().map(|c| c.tier).min() else {
            return Err(no("ref:unbound"));
        };
        let ranked: Vec<Referent> = candidates
            .iter()
            .filter(|c| c.tier == best)
            .cloned()
            .collect();
        // CR 608.2c fixes no order within a tier. An instruction's operand
        // names what its own sentence acted on ("search ... for four land
        // cards, put them onto the battlefield", "look at the top four cards
        // ..., then put them back") over an earlier sentence's object; any
        // other tie is ambiguous, except that among objects earlier
        // instructions acted on, each in its own sentence, the anaphor names
        // the most recent one (recency within a noun class).
        let (_, path_local) = mode_split(path);
        let pick = match ranked.as_slice() {
            [one] => one.clone(),
            _ => {
                let near: Vec<&Referent> = ranked.iter().filter(|c| c.near).collect();
                match near.as_slice() {
                    [one] if operand(path_local) && best != Tier::Fallback => (*one).clone(),
                    _ => match self.most_recent(anaphor, &ranked, best) {
                        Some(latest) => latest.clone(),
                        // CR 614.15: which half happened is not yet known.
                        None if ranked.iter().any(|c| self.in_half(&c.at, path)) => {
                            return Err(no("ref:evaluated"));
                        }
                        None => (self.words_and_use(anaphor, &ranked))
                            .ok_or_else(|| no("ref:ambiguous"))?
                            .clone(),
                    },
                }
            }
        };
        // "This creature deals damage equal to its power": an amount may
        // read the object its own instruction names; "it deals damage equal
        // to its power" reads the damage source both pronouns name.
        // "Each creature deals damage to itself equal to its power" reads
        // the member dealing it (CR 608.2h).
        let step = mode_step(path);
        let source = step.map(|step| format!("{step}/source"));
        let member = source.as_deref().map(bound_var);
        let subject = source.as_deref().and_then(|source| {
            self.out
                .iter()
                .find(|entry| entry_path(entry) == source)
                .and_then(|entry| match entry {
                    RefEntry::Ref(row) => Some(row.r#ref.as_ref()),
                    _ => member.as_ref(),
                })
        });
        if path.contains("/amount")
            && subject != pick.named.as_ref().ok()
            && self.mentions.iter().any(|(named, at)| {
                // CR 109.1: a player is no object, nor is what the pick names
                // another one.
                !matches!(named, Named::Player(_))
                    && pick.named.as_ref() != Ok(&bound_var(at))
                    && !matches!(named, Named::Target(slot)
                        if pick.named.as_ref() == Ok(&target_ref(*slot)))
                    // CR 201.5: the source names itself "this creature", so
                    // "that creature" never competes with it ("this
                    // creature deals damage equal to that creature's power").
                    && (anaphor.it || !matches!(named, Named::Source))
                    && step.is_some()
                    && mode_step(at) == step
                    // "That spell" is none of the creatures it names.
                    && (anaphor.it || self.agrees(anaphor, named, at, self.trigger))
            })
        {
            return Err(no("ref:ambiguous"));
        }
        Ok(pick)
    }

    /// CR 608.2c: of candidates neither prominence nor recency tells apart,
    /// the one that fits the words and what the instruction does with it. Each
    /// step only narrows: one that would leave nothing says nothing.
    fn words_and_use<'r>(
        &self,
        anaphor: &Anaphor<'_>,
        ranked: &'r [Referent],
    ) -> Option<&'r Referent> {
        let mut left: Vec<&Referent> = ranked.iter().collect();
        let mut narrow = |fits: &dyn Fn(&Referent) -> bool| {
            if left.iter().any(|c| fits(c)) {
                left.retain(|c| fits(c));
            }
            left.len() == 1
        };
        // "The blocking creature": the event says which side each one is on.
        let side = |c: &Referent| {
            let status = (self.paths.object(anaphor.path))
                .and_then(|object| match object {
                    ast::ObjectRef::That(that) => that.filter.status.as_deref(),
                    _ => None,
                })
                .unwrap_or_default();
            self.combat_side(&c.at)
                .is_none_or(|side| status.is_empty() || status.iter().any(|word| word == side))
        };
        // A union's text names only what every one of its events has.
        let shared = |c: &Referent| c.named.is_ok() || !c.at.starts_with("/trigger/events/");
        let number = |c: &Referent| {
            !anaphor.one
                || !matches!(
                    self.paths.object(&c.at),
                    Some(ast::ObjectRef::Each(_) | ast::ObjectRef::All(_))
                )
        };
        // "That creature" is one the text introduced, not one it calls
        // "enchanted creature" or by its own name.
        let introduced = |c: &Referent| {
            !matches!(self.paths.object(&c.at), Some(ast::ObjectRef::Variant28(_)))
                && !self.prints_source(&c.at)
        };
        // CR 400.7: what an instruction put elsewhere is not in play.
        let in_play = self.acts_in_play(anaphor);
        let there = |c: &Referent| !in_play || !self.left_play(&c.at);
        // The last sentence's subject, then the latest sentence.
        let latest = ranked.iter().map(|c| order(&sentence_of(&c.at))).max();
        let last = |c: &Referent| Some(order(&sentence_of(&c.at))) == latest;
        let subject = |c: &Referent| last(c) && self.dealer(&c.at);
        // "When you discard a nonland card this way, ... that card": the step
        // that did what the clause asks about.
        let asked = self.asked_event(anaphor.path);
        let done = |c: &Referent| {
            asked.is_some()
                && (instruction(&c.at).and_then(|step| self.paths.effect(step)))
                    .and_then(|effect| steps::effect(effect).done)
                    == asked
        };
        // What a sentence made only "if ..." may not be there.
        let sure = |c: &Referent| {
            let sentence = sentence_of(&c.at);
            sentence == sentence_of(anaphor.path)
                || (self.paths.sentence(&sentence)).is_none_or(|sentence| {
                    matches!(
                        sentence.condition.as_deref(),
                        None | Some(
                            ast::Condition::YouDo(_)
                                | ast::Condition::YouDont(_)
                                | ast::Condition::Pays(_)
                        )
                    )
                })
        };
        // Then the one an earlier instruction acted on last.
        let nearest = (ranked.iter())
            .filter(|c| c.tier == Tier::Acted && order(&c.at) < order(anaphor.path))
            .map(|c| order(&c.at))
            .max();
        let apart = self.declared_apart(ranked);
        let near = |c: &Referent| !apart && Some(order(&c.at)) == nearest;
        let that = anaphor.described && !anaphor.it;
        let introduced = |c: &Referent| !that || introduced(c);
        let steps: [&dyn Fn(&Referent) -> bool; 9] = [
            &side,
            &shared,
            &number,
            &there,
            &done,
            &introduced,
            &sure,
            &subject,
            &near,
        ];
        for step in steps {
            if narrow(step) {
                return left.first().copied();
            }
        }
        None
    }

    /// Whether `at` lies in one half of a self-replacement `path` is not in.
    fn in_half(&self, at: &str, path: &str) -> bool {
        ["/original", "/instead"].iter().any(|half| {
            at.match_indices(half).any(|(end, _)| {
                matches!(
                    self.paths.effect(&at[..end]),
                    Some(ast::Effect::SelfReplacement(_))
                ) && !within(&at[..end], path)
            })
        })
    }

    /// What the clause `path` belongs to asks was done "this way": its own
    /// sentence's "if", or the "when" of the reflexive trigger it is in.
    fn asked_event(&self, path: &str) -> Option<ast::ObjectRelationEventResultEvent> {
        let reflexive = (self.paths.reflexive_body(path)).map(|at| format!("{at}/event"));
        let asks = reflexive.unwrap_or_else(|| format!("{}/condition", sentence_of(path)));
        self.paths.nodes().find_map(|(at, node)| {
            let ast::AbilityNode::Filter(filter) = node else {
                return None;
            };
            match filter.relation.as_deref()? {
                ast::ObjectRelation::EventResult(result)
                    if result.period.is_none() && within(&asks, at) =>
                {
                    Some(result.event)
                }
                _ => None,
            }
        })
    }

    /// Whether `at` names what an instruction's damage is dealt by, its
    /// printed subject.
    fn dealer(&self, at: &str) -> bool {
        at.strip_suffix("/source")
            .is_some_and(|step| matches!(self.paths.effect(step), Some(ast::Effect::Damage(_))))
    }

    /// The side of a block the event object at `at` is on.
    fn combat_side(&self, at: &str) -> Option<&'static str> {
        let (event, field) = at.rsplit_once('/')?;
        match (self.paths.trigger(event)?, field) {
            (ast::Trigger::Blocks(_), "what") | (ast::Trigger::BecomesBlocked(_), "by") => {
                Some("blocking")
            }
            (ast::Trigger::Blocks(_), "blocking")
            | (ast::Trigger::BecomesBlocked(_) | ast::Trigger::Attacks(_), "what") => {
                Some("attacking")
            }
            _ => None,
        }
    }

    /// CR 109.2: whether the anaphor names what its instruction acts on
    /// where it is, on the battlefield.
    fn acts_in_play(&self, anaphor: &Anaphor<'_>) -> bool {
        use ast::Effect as E;
        anaphor.cls != Some(ast::ObjectFilterCls::Card)
            && acts_on(anaphor.path)
            && mode_step(anaphor.path)
                .and_then(|step| self.paths.effect(step))
                .is_some_and(|effect| {
                    matches!(
                        effect,
                        E::PutCounters(_)
                            | E::Pump(_)
                            | E::BecomeStatus(_)
                            | E::GainAbilities(_)
                            | E::Attach(_)
                            | E::Destroy(_)
                            | E::Goad(_)
                            | E::Variant31(_)
                            | E::Sacrifice(_)
                    )
                })
    }

    /// Whether the instruction at `step` takes its objects off the
    /// battlefield or leaves them off it.
    fn left_play(&self, step: &str) -> bool {
        (self.paths.effect(step)).is_some_and(|effect| steps::effect(effect).leaves_play())
    }

    /// Stage 6: CR 400.7, 608.2h: whether an intervening move leaves the
    /// pick unproved. A new object changes no other object's identity; it
    /// is a candidate (stage 1) instead.
    pub(super) fn live(&self, path: &str, entry: &ResolvedRef) -> Proof<()> {
        // An object an instruction selected or found after the last move
        // ("sacrifice a land. If you do, search ... put them onto the
        // battlefield", "shuffles it ..., then reveals the top card") is
        // not an object that move could have named.
        // CR 608.2c: only an earlier instruction moves or introduces
        // anything before `path` is read. A sentence's or step's own
        // condition is checked before its instructions are performed
        // ("If it's an Ally, scry 2"), and an instruction's own operands
        // are fixed as it is performed.
        let reaches = |at: &&String| {
            in_scope(at, path)
                && !self.undone(at, path)
                && after(at, path)
                && path != at.as_str()
                && !path.starts_with(&format!("{at}/"))
        };
        let moved_it = self.moves.iter().filter(reaches).any(|moved| {
            let selected_after_move = (entry.past().and_then(Past::objects))
                .is_some_and(|at| after(moved, at) && mode_step(at) != Some(moved.as_str()));
            // CR 608.2c: "the rest" leaves out what an earlier pick from the
            // same cards took.
            let picked = matches!(entry, ResolvedRef::Past(Past::Step(at))
            if self.moves_the_rest(moved)
            && matches!(
                self.paths.object(&format!("{at}/what")),
                Some(ast::ObjectRef::FromPool(_))
            ));
            !selected_after_move && !picked && self.may_have_moved(moved, entry)
        });
        // CR 608.2h: a read of an object the move took ("draw cards equal
        // to that creature's power") uses its current information while it
        // is where it was expected, else its last-known information; only
        // an instruction acting on it would need the object it became.
        if moved_it && acts_on(path) {
            return Err(no("ref:moved"));
        }
        // CR 400.7j, 608.2h: a source a cost moved is read by its last
        // known information; an instruction acting on it means the object
        // it became.
        if self.source_moved && matches!(entry, ResolvedRef::Source(_)) && acts_on(path) {
            return Err(no("ref:moved"));
        }
        Ok(())
    }

    /// Whether `path`'s sentence is performed only if the sentence before
    /// it, which holds the move at `at`, was not performed ("If you don't, ...",
    /// "If you don't put the card onto the battlefield, ...").
    pub(super) fn undone(&self, at: &str, path: &str) -> bool {
        let own = sentence_of(path);
        let condition = (self.paths.sentence(&own)).and_then(|own| own.condition.as_deref());
        antecedents::prior_sentence(&own).is_some_and(|prior| within(&prior, at))
            && match condition {
                Some(ast::Condition::YouDont(_)) => true,
                Some(ast::Condition::Not(not)) => matches!(&*not.of,
                    ast::Condition::Happened(put)
                        if put.of.scope == Some(ast::ObjectRelationEventResultScope::Contextual)),
                _ => false,
            }
    }

    /// Whether the move at `moved` may have moved what `entry` names.
    ///
    /// CR 400.7: a move of one named object (this permanent, a target, the
    /// event's object) or of one object its player chooses ("sacrifice a
    /// Forest") moves only that object. An action on another referent keeps
    /// it, since core object ids carry their incarnation: were the two the
    /// same object, the stale id finds nothing and the action does nothing,
    /// as CR 400.7 requires. A move of a group (several or all objects, or
    /// one each of several players) may have moved any referent.
    fn may_have_moved(&self, moved: &str, entry: &ResolvedRef) -> bool {
        let row = self.paths.effect(moved).map(steps::effect);
        // CR 400.7j: what it moved itself is named where it went.
        if entry
            .past()
            .is_some_and(|past| past.own() && past.path().and_then(mode_step) == Some(moved))
        {
            return !row.is_some_and(|row| row.finds_again());
        }
        // Cards of a hand are nothing the text named before.
        if row.is_some_and(|row| matches!(row.on, steps::On::HandCards)) {
            return false;
        }
        if matches!(
            self.paths.player(&format!("{moved}/who")),
            Some(ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::EachOpponent(_))
        ) {
            return true;
        }
        let what = format!("{moved}/what");
        match self.paths.object(&what) {
            Some(object @ ast::ObjectRef::Filter(_)) => printed_number(object) != Some(true),
            Some(_) => match self.out.iter().rev().find(|row| entry_path(row) == what) {
                Some(RefEntry::Ref(row)) => match row.r#ref.as_ref() {
                    single @ (ResolvedRef::Source(_)
                    | ResolvedRef::Target(_)
                    | ResolvedRef::EventObject(_)) => single == entry,
                    _ => true,
                },
                _ => true,
            },
            None => true,
        }
    }

    /// CR 603.10a: an event's object that is no longer on the battlefield. A
    /// payment that is a created trigger's event is a sacrifice.
    fn departed(&self, candidate: &Referent) -> bool {
        matches!(&candidate.named, Ok(ResolvedRef::EventObject(event))
        if event.role == resolution::PAID
            || resolution::object_role(&event.role).is_some_and(|role| {
                self.paths.happened_to(&candidate.at, role, printed_events::departs)
            }))
    }
}
