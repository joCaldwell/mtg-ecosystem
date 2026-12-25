//! CR 608.2c: the block's discourse, and the one lookup that finds what a
//! back-referring phrase names.
//!
//! The walker records each **mention** in printed order ([`Named`]): the
//! source (CR 201.5), the trigger's subject and other event objects
//! (CR 603.2), targets (CR 115), cost objects (CR 601.2h, 602.2b), what an
//! instruction selected, and the objects an instruction moved, made or
//! looked at (CR 400.7). An **anaphor** ("it", "them", "that creature", a
//! recipient pronoun) is resolved by [`Walker::antecedent`] in stages:
//!
//! 1. **Scope.** Mentions the anaphor cannot see: its own description,
//!    another mode (CR 700.2), what a condition checks (CR 603.4), the
//!    chooser's own selection (CR 701.21a), an object a move hid
//!    (CR 400.2), an instruction's objects before it acts, what the half an
//!    "instead" replaces would have acted on (CR 614.15), cards a later
//!    choice chose among in place (CR 608.2d). After one card is picked from
//!    several, "that card" does not see the several, and the "them" of a
//!    later pick sees only the cards of the library both picks draw from
//!    (CR 608.2c-d).
//! 2. **Agreement.** Sort, number and noun (CR 608.2c): "that card" is not
//!    a permanent (CR 109.2), "it" is one object, "that creature" agrees
//!    with a described type.
//! 3. **Referent.** Every mention maps to its referent. A mention whose
//!    referent this account cannot name yet is a candidate like any other
//!    and rejects when it is the one chosen; a member of an evaluated or a
//!    refined group rejects as soon as the anaphor sees it. A target of the
//!    anaphor's own instruction ranks as named, below what an earlier
//!    instruction acted on.
//! 4. **Coreference.** An instruction's objects and the earlier mention it
//!    acted on are one entity, named as the latest object (CR 400.7); a
//!    permanent's noun after a move off the battlefield reads the
//!    permanent it was (CR 608.2h).
//! 5. **Salience** ([`Tier`]). A singular "it" whose own sentence mentions
//!    exactly one object before it (a leading condition's source, then
//!    earlier instructions) names that object over the tiers. Within a
//!    tier, an instruction's operand names its own sentence's object; any
//!    other tie is ambiguous.
//! 6. **Liveness.** A pick an intervening move leaves unproved (CR 400.7,
//!    608.2h) rejects.
//!
//! Outcomes, the reason family of every reference rejection here:
//! `ref:unbound` (no candidate), `ref:ambiguous` (a tie, a refined group,
//! or an amount whose instruction names another object), `ref:evaluated`
//! (a member of a group a description evaluates, which needs a bound
//! variable),
//! `ref:unrepresented` (a referent with no accounted role yet: a trigger
//! object besides its subject, a grouped event, a delayed trigger's event)
//! and `ref:moved` (liveness). "Other" resolves through [`Walker::other`].
//!
//! A **player anaphor** ("that player", "the player", "they", "their") is
//! resolved by [`Walker::player_antecedent`] once the walk has recorded
//! every player mention ([`Participant`]): the trigger's event player, target
//! players, a target's controller or owner, the defending player and each
//! group's member. "You" is a role, never a mention. In order:
//!
//! 1. **Decision.** The subject of "if [that player / they] does" is the
//!    preceding decision's decider (CR 118.12).
//! 2. **Subject.** "They" or "their" in an instruction's operand names the
//!    instruction's own third-person subject.
//! 3. **Position.** Otherwise the one referent mentioned before it in
//!    printed order (CR 608.2c), in its own mode, outside its own phrase; a
//!    group's member only within its own instruction. A mention or anaphor
//!    the printed evidence does not locate rejects as `ref:unplaced`.
//!
//! - `noun`: demonstrative noun restatement, source/permanent checks, damage-source reads.
//! - `other`: resolving what "other" and "another" exclude.
//! - `players`: player anaphor resolution ("that player", "they", "their").
//! - `position`: instruction and sentence boundaries for discourse ordering.
//! - `referent`: stages 1–3 of object anaphor resolution (scope, agreement, referent mapping).
//! - `salient`: stages 4–6 of object anaphor resolution (coreference, salience, liveness).

mod noun;
mod other;
mod players;
mod position;
mod referent;
mod salient;

use super::*;
pub(super) use position::mode_step;
pub(super) use position::sentence_of;
use position::{instruction, order};
use referent::Agreement;

#[derive(Clone, PartialEq)]
pub(super) enum Named {
    Source,
    Target(i64),
    /// A printed trigger object that does not have an accounted role.
    UnprovedTriggerObject,
    TriggerRole {
        role: EventObjectRole,
        alias: bool,
    },
    Selection,
    /// The objects an instruction moved, made or looked at (CR 400.7), and
    /// what it named.
    Produced {
        moved: Vec<(Named, String)>,
        onto_battlefield: bool,
    },
    /// A player, as an object's sentence may name one too.
    Player(Participant),
    /// CR 301.5, 303.4: the permanent the source is attached to.
    Attached,
    /// CR 601.2h: what the spell's additional cost took, named by what the
    /// cost did ("the sacrificed creature").
    Paid(ResolvedRef),
}

/// A player "that player" may name (CR 603.2, 608.2h).
#[derive(Clone, PartialEq)]
pub(super) enum Candidate {
    /// The trigger's player or a target player.
    Named(ResolvedRef),
    /// The player a named object's description relates to it: "a creature
    /// an opponent controls" names the opponent who controlled it as the
    /// event occurred or as it was targeted, and "target card from an
    /// opponent's graveyard" the opponent who owns it.
    Related(PlayerRelation, ResolvedRef),
}

/// A player mention (CR 608.2c): what it names, or why this account
/// cannot name it yet.
#[derive(Clone, PartialEq)]
pub(super) struct Participant {
    pub(super) who: Result<Candidate, &'static str>,
    pub(super) reach: Reach,
}

/// How far a player mention reaches.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    /// The words after it.
    Text,
    /// A member of a group the mention evaluates ("each opponent"): its own
    /// instruction.
    Member,
    /// CR 400.3: a player no word names, whom an instruction concerns ("its
    /// owner's hand"): "that player", when no other player was named.
    Implied,
}

/// How a player anaphor finds its antecedent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pronoun {
    /// "They", "their": its own instruction's subject first.
    Personal,
    /// "That player", "the player".
    Demonstrative,
}

/// A player anaphor, resolved once the block's mentions are all recorded.
#[derive(Clone)]
pub(super) struct PlayerAnaphor {
    pub(super) path: String,
    pub(super) pronoun: Pronoun,
}

/// An object anaphor and its agreement features.
pub(super) struct Anaphor<'p> {
    pub(super) path: &'p str,
    /// "It" (or an entry's "it"): one object of any description.
    pub(super) it: bool,
    /// The anaphor's number is one object.
    pub(super) one: bool,
    pub(super) cls: Option<ast::ObjectFilterCls>,
    pub(super) types: &'p [String],
    pub(super) described: bool,
}

/// How prominent a mention is as an antecedent, most prominent first.
/// CR 608.2c fixes no order; these tiers rank what the printed text acts on
/// over what it only names, and the source last: an object an earlier
/// instruction acted on, then the trigger's subject, then an object only
/// named (a target that is not acted on, the enchanted permanent), then a
/// cost's object, then the source (CR 201.5: meant only when nothing else
/// is named).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Tier {
    Acted,
    Counted,
    Subject,
    Named,
    Cost,
    Fallback,
}

/// A candidate referent: what it names, or why it cannot be named yet.
#[derive(Clone)]
struct Referent {
    named: Result<ResolvedRef, &'static str>,
    tier: Tier,
    at: String,
    /// The earlier mention an instruction's objects replaced, and whether
    /// they are cards off the battlefield.
    produced_from: Option<(ResolvedRef, bool)>,
    /// The entity is mentioned in the anaphor's own sentence.
    near: bool,
}

/// Candidates are one referent when they name the same object; unnamed
/// ones only when they are the same mention.
impl PartialEq for Referent {
    fn eq(&self, other: &Self) -> bool {
        match (&self.named, &other.named) {
            (Ok(a), Ok(b)) => a == b,
            (a, b) => a == b && self.at == other.at,
        }
    }
}

impl Walker<'_> {
    /// CR 608.2c: what an object anaphor names (module docs).
    pub(super) fn antecedent(&self, anaphor: &Anaphor<'_>) -> Proof<ResolvedRef> {
        self.antecedent_at(anaphor).map(|(entry, _)| entry)
    }

    /// "A creature with toughness greater than its power": inside a
    /// description, power beside toughness is the described thing's own.
    fn own_stat(&self, anaphor: &Anaphor<'_>) -> bool {
        use ast::PropertyConstraintProperty::{BasePower, BaseToughness, Power, Toughness};
        let Some((filter, property)) = (anaphor.path.strip_suffix("/comparison/value/of"))
            .and_then(|at| at.rsplit_once("/properties/"))
        else {
            return false;
        };
        anaphor.it
            && (self.paths.filter(filter))
                .and_then(|filter| {
                    filter
                        .properties
                        .as_ref()?
                        .get(property.parse::<usize>().ok()?)
                })
                .is_some_and(|property| {
                    matches!(&*property.comparison.value, ast::Amount::Attribute(own)
                        if matches!((property.property, own.attribute),
                            (Power | BasePower, Toughness) | (Toughness | BaseToughness, Power)))
                })
    }

    /// [`Self::antecedent`] with the path of the mention it picked, when
    /// one named mention was picked.
    pub(super) fn antecedent_at(
        &self,
        anaphor: &Anaphor<'_>,
    ) -> Proof<(ResolvedRef, Option<String>)> {
        let path = anaphor.path;
        if self.own_stat(anaphor) {
            return Ok((ResolvedRef::Described, None));
        }
        if let Some((entry, at)) = self.dealt_by(anaphor) {
            self.live(path, &entry)?;
            super::super::meanings::note(|| self.meaning(anaphor, &entry, Some(&at), vec![]));
            return Ok((entry, Some(at)));
        }
        // CR 603.7c–e: a delayed body's event is independent of the
        // registering ability. Run the same antecedent proof with its own
        // printed event roles. Its registration header was read separately.
        let local = self.delayed_body(path).and_then(|(at, delayed)| {
            let header = format!("{at}/trigger");
            let roles = trigger_object_mentions(&delayed.trigger, &header);
            (!roles.is_empty() || self.tree.filled(&format!("{header}/what"))).then(|| {
                let named = roles
                    .into_iter()
                    .map(|(at, role)| (Named::TriggerRole { role, alias: false }, at))
                    .collect::<Vec<_>>();
                (&*delayed.trigger, named)
            })
        });
        let (trigger, named) = match &local {
            Some((trigger, named)) if anaphor.one => (Some(*trigger), named.as_slice()),
            Some(_) => return Err(no("ref:unrepresented")),
            None => (self.trigger, self.mentions.as_slice()),
        };
        let grouped = trigger.is_some_and(ast::Trigger::grouped);
        let mut agreement = Agreement::default();
        let mut candidates: Vec<Referent> = vec![];
        // An elided subject names what it named where it was printed, never
        // an object its own sentence has since acted on.
        let elided = self.elided_subject(path);
        for (named, at) in self.before_acting(path, named) {
            if elided
                .as_ref()
                .is_some_and(|subject| sentence_of(at) == sentence_of(path) && !within(subject, at))
                || !self.visible(anaphor, named, at)?
                || !self.agrees(anaphor, named, at, trigger)
            {
                continue;
            }
            let Some(candidate) = self.referent(anaphor, named, at, grouped)? else {
                continue;
            };
            agreement.observe(self, anaphor, named, at, &candidate);
            push(&mut candidates, candidate);
        }
        // CR 608.2h: counting objects and acting on objects are separate
        // mentions. Recency cannot decide between these sets.
        if !anaphor.one && local.is_none() {
            for at in self.counted_groups(path) {
                if candidates
                    .iter()
                    .any(|c| matches!(c.tier, Tier::Acted | Tier::Counted))
                {
                    return Err(no("ref:ambiguous"));
                }
                candidates.push(Referent {
                    named: Ok(ResolvedRef::Past(Past::Group(at.clone()))),
                    tier: Tier::Counted,
                    at,
                    produced_from: None,
                    near: false,
                });
            }
        }
        agreement.filter(&mut candidates);
        if local.is_some() && candidates.is_empty() {
            return Err(no("ref:unrepresented"));
        }
        // What may restate the replaced half's object names only the
        // "instead" half's own mention, never an earlier object in its place.
        let restated = self.restated(anaphor, trigger);
        if local.is_none()
            && restated.is_none()
            && let Some((entry, at)) = self.stack_subject(anaphor, candidates.is_empty())
        {
            self.live(path, &entry)?;
            super::super::meanings::note(|| self.meaning(anaphor, &entry, Some(at), vec![]));
            return Ok((entry, Some(at.to_owned())));
        }
        if restated.is_some() && candidates.is_empty() {
            return Err(no("ref:evaluated"));
        }
        let together = || match anaphor.one || local.is_some() {
            true => None,
            false => self.together(anaphor),
        };
        if candidates.is_empty()
            && let Some(entry) = (self.group_or_earlier_target(anaphor)?).or_else(together)
        {
            self.live(path, &entry)?;
            super::super::meanings::note(|| self.meaning(anaphor, &entry, None, vec![]));
            return Ok((entry, None));
        }
        let places: Vec<String> = candidates.iter().map(|c| c.at.clone()).collect();
        let pick = self.salient(anaphor, candidates, &agreement)?;
        if restated.is_some_and(|base| !within(&format!("{base}/instead"), &pick.at)) {
            return Err(no("ref:evaluated"));
        }
        let mut entry = pick.named.map_err(no)?;
        if !anaphor.one
            && local.is_none()
            && let Some(whole) = self.performed_whole(anaphor, &entry)
        {
            entry = whole;
        }
        if local.is_some() && !matches!(entry, ResolvedRef::EventObject(_)) {
            return Err(no("ref:unrepresented"));
        }
        // CR 400.7, 603.7e: when the enclosing event explicitly names
        // the source, its object is the creating ability's source
        // incarnation. A delayed ability has no enclosing event binding.
        if self.source_event
            && !self.left
            && pick.at == "/trigger/what"
            && matches!(entry, ResolvedRef::EventObject(_))
            && self.delayed.iter().any(|scope| path.starts_with(scope))
        {
            entry = source();
        }
        self.live(path, &entry)?;
        super::super::meanings::note(|| self.meaning(anaphor, &entry, Some(&pick.at), places));
        Ok((entry, Some(pick.at)))
    }

    /// The mentions `path` can name, in printed order. CR 608.2c: a condition
    /// printed after its own instruction ("Exile target creature if its power
    /// is 3 or less") is tested before that instruction acts, so there the
    /// instruction's operands are still the objects it names.
    fn before_acting<'n>(
        &self,
        path: &str,
        named: &'n [(Named, String)],
    ) -> Vec<(&'n Named, &'n String)> {
        let sentence = sentence_of(path);
        let trailing = within(&format!("{sentence}/condition"), path)
            && (self.paths.sentence(&sentence)).is_some_and(|sentence| {
                sentence.condition_position.is_some()
                        // CR 118.12a: "exile target creature unless its
                        // controller pays" asks first.
                        || matches!(sentence.condition.as_deref(), Some(ast::Condition::Pays(_)))
                            && sentence.condition_kind == Some(ast::SentenceConditionKind::Unless)
            });
        named
            .iter()
            .flat_map(|(entry, at)| match entry {
                Named::Produced { moved, .. } if trailing && within(&sentence, at) => {
                    self.before_acting(path, moved)
                }
                _ => vec![(entry, at)],
            })
            .collect()
    }

    /// CR 112.1, 603.2, 702.21a: the spell or ability that did the targeting
    /// ("counter that spell or ability unless its controller pays {2}") or,
    /// with nothing else to name (`alone`), the spell the trigger saw cast
    /// ("if at least four mana was spent to cast it").
    fn stack_subject(
        &self,
        anaphor: &Anaphor<'_>,
        alone: bool,
    ) -> Option<(ResolvedRef, &'static str)> {
        use ast::ObjectFilterCls::Spell;
        let (targeting, at) = match self.trigger? {
            ast::Trigger::Cast(_) if anaphor.it && alone => {
                let entry = event_object(EventObjectRole::CastSpell);
                return Some((entry, "/trigger/what"));
            }
            trigger => targeting(trigger)?,
        };
        let noun = !anaphor.it
            && anaphor.one
            && anaphor.types.is_empty()
            && match anaphor.cls {
                Some(cls) => cls == Spell && targeting.cls == Some(Spell),
                None => anaphor.described && targeting.all_of.is_some(),
            };
        let countered = || {
            let sentence = sentence_of(anaphor.path);
            within(&format!("{sentence}/condition"), anaphor.path)
                && matches!(
                    self.paths.effect(&format!("{sentence}/steps/0")),
                    Some(ast::Effect::Counter(_))
                )
        };
        (noun || anaphor.it && countered()).then(|| {
            let object = Box::new(resolution::vocabulary::ResolvedRefEventStackObject {});
            (ResolvedRef::EventStackObject(object), at)
        })
    }

    /// The dump's line for `anaphor` ([`super::super::meanings`]).
    fn meaning(
        &self,
        anaphor: &Anaphor<'_>,
        entry: &ResolvedRef,
        at: Option<&str>,
        candidates: Vec<String>,
    ) -> super::super::meanings::Meaning {
        let path = anaphor.path;
        let (scope, _) = instruction_scope(path);
        let nearest = (self.mentions.iter())
            .filter(|(named, other)| {
                let (mode, _) = instruction_scope(other);
                order(other) < order(path)
                    && (mode.is_empty() || mode == scope)
                    && !path.starts_with(&format!("{other}/"))
                    && self.agrees(anaphor, named, other, self.trigger)
            })
            .max_by_key(|(_, other)| order(other))
            .map(|(_, other)| other.clone());
        let noun = match (anaphor.cls, anaphor.types) {
            (_, types @ [_, ..]) => types.join(" "),
            (Some(cls), []) => format!("{cls:?}"),
            (None, []) => String::new(),
        };
        let word = match (anaphor.it, anaphor.one) {
            (true, _) => "it".to_owned(),
            (false, true) => format!("that {noun}"),
            (false, false) if anaphor.described => format!("those {noun}"),
            (false, false) => "them".to_owned(),
        };
        super::super::meanings::Meaning {
            face: 0,
            block: None,
            path: path.to_owned(),
            word,
            answer: entry.clone(),
            at: at.map(str::to_owned),
            step: at
                .and_then(mode_step)
                .and_then(|step| self.paths.effect(step))
                .map(crate::operands::variant),
            nearest,
            candidates,
        }
    }

    /// CR 608.2c: the subject an earlier instruction of the sentence
    /// printed, when `path` lies in a later one's elided repeat of it ("each
    /// of its controller's opponents draws a card and gains 2 life").
    fn elided_subject(&self, path: &str) -> Option<String> {
        let first = format!("{}/steps/0", sentence_of(path));
        if mode_step(path)? == first {
            return None;
        }
        let subject = format!("{first}/who");
        let who = self.paths.player(&subject)?;
        std::iter::successors(path.strip_suffix("/of"), |player| {
            player.strip_suffix("/of")
        })
        .any(|player| self.paths.player(player) == Some(who))
        .then_some(subject)
    }

    /// CR 608.2c, 614.15: the self-replacement at whose condition or
    /// "instead" half `path` lies, when `at` lies in its original. The
    /// condition is checked before either half happens and only one half
    /// does, so nothing the original would have selected, found or made is
    /// there to name ("If this spell was kicked, instead search your library
    /// for two basic land cards, put them ..."; "If that token is a
    /// Squirrel, instead create two tokens that are copies of it"). What
    /// another replacement replaces is an event that "it" does name.
    fn replaced_half<'p>(&self, at: &'p str, path: &str) -> Option<&'p str> {
        self.originals(at).find(|base| {
            path.strip_prefix(base)
                .is_some_and(|half| within("/condition", half) || within("/instead", half))
        })
    }

    /// The self-replacements in whose original `at` lies.
    fn originals<'p>(&self, at: &'p str) -> impl Iterator<Item = &'p str> {
        at.match_indices("/original").filter_map(|(end, field)| {
            let (base, rest) = (&at[..end], &at[end + field.len()..]);
            ((rest.is_empty() || rest.starts_with('/'))
                && matches!(
                    self.paths.effect(base),
                    Some(ast::Effect::SelfReplacement(_))
                ))
            .then_some(base)
        })
    }

    /// The self-replacement whose hidden original chose or found an object
    /// the anaphor may restate ("Put a +1/+1 counter on a creature you
    /// control. If ..., put two +1/+1 counters on it instead"; "Look at the
    /// top card of your library. If ..., put that card into your hand
    /// instead"): one it agrees with in noun and number. Outside its own
    /// instruction an "each" set is a group, so "it deals 4 damage ...
    /// instead" does not restate one. A token the original would create is
    /// not there to restate: "instead create two tokens that are copies of
    /// it" names an earlier object.
    fn restated(&self, anaphor: &Anaphor<'_>, trigger: Option<&ast::Trigger>) -> Option<&str> {
        let chosen = self.mentions.iter().find_map(|(named, at)| {
            let base = self.replaced_half(at, anaphor.path)?;
            let one = match self.paths.object(at) {
                Some(ast::ObjectRef::Each(_)) => Some(false),
                object => object.and_then(printed_number),
            };
            (matches!(named, Named::Selection)
                && one.is_none_or(|one| one == anaphor.one)
                && !recipient_as_source(anaphor, at)
                && self.agrees(anaphor, named, at, trigger))
            .then_some(base)
        });
        chosen.or_else(|| {
            let cards = Named::Produced {
                moved: vec![],
                onto_battlefield: false,
            };
            self.paths.nodes().find_map(|(at, node)| {
                matches!(node, ast::AbilityNode::Effect(effect) if steps::effect(effect).finds)
                    .then(|| self.replaced_half(at, anaphor.path))
                    .flatten()
                    .filter(|_| self.agrees(anaphor, &cards, at, trigger))
            })
        })
    }

    /// Whether the instruction at `step` shows cards of a library where
    /// they are (CR 701.20a, e).
    fn library_pool(&self, step: &str) -> bool {
        self.paths
            .effect(step)
            .is_some_and(|effect| library_cards(effect).is_some())
    }

    /// CR 608.2c-d: the objects picked so far from the instruction at
    /// `pool`, read from the references that name it as their pool.
    pub(super) fn picks(&self, pool: &str) -> Vec<&str> {
        self.out
            .iter()
            .filter_map(|entry| match entry {
                RefEntry::Ref(row)
                    if matches!(row.r#ref.as_ref(), ResolvedRef::Past(Past::Step(at)) if at == pool) =>
                {
                    let path = entry_path(entry);
                    path.strip_suffix("/filter/fromAmong")
                        .or_else(|| path.strip_suffix("/source/pool"))
                        .or_else(|| path.strip_suffix("/pool"))
                        .or_else(|| {
                            matches!(self.paths.object(path), Some(ast::ObjectRef::All(_)))
                                .then_some(path)
                        })
                }
                _ => None,
            })
            .collect()
    }

    /// Whether the object at `at` is printed as one object.
    pub(super) fn one_object(&self, at: &str) -> bool {
        self.paths.object(at).and_then(printed_number) == Some(true)
    }

    /// "If it's a permanent card": a condition testing its object as a card.
    fn tests_card(&self, path: &str) -> bool {
        path.strip_suffix("/what")
            .and_then(|condition| self.paths.condition(condition))
            .is_some_and(|condition| {
                matches!(condition, ast::Condition::IsFilter(test)
                    if test.time.is_none() && test.filter.cls == Some(ast::ObjectFilterCls::Card))
            })
    }

    /// The printed number of what the instruction at `step` produced: one
    /// object or several, when the text fixes it.
    fn produced_number(&self, step: &str) -> Option<bool> {
        let count = |amount: &ast::Amount| match amount {
            ast::Amount::Fixed(fixed) => fixed.value == 1,
            _ => false,
        };
        match self.paths.effect(step)? {
            ast::Effect::Draw(draw) if draw.for_each.is_none() => Some(count(&draw.amount)),
            ast::Effect::Mill(mill) if mill.for_each.is_none() => Some(count(&mill.amount)),
            // CR 608.2c: every pass of a loop made its own.
            ast::Effect::ForEach(_) => Some(false),
            ast::Effect::ManifestDread(dread) => Some(dread.times.is_none()),
            ast::Effect::Variant27(manifest) => match manifest.what.as_ref() {
                ast::ObjectRef::LibraryCards(cards) => Some(count(&cards.count)),
                object => printed_number(object),
            },
            ast::Effect::Exile(_) | ast::Effect::MoveZone(_) => {
                match self.paths.object(&format!("{step}/what"))? {
                    ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_) => Some(true),
                    object => printed_number(object),
                }
            }
            // One card of each of several libraries is several cards.
            effect => match library_cards(effect)? {
                (ast::Amount::Fixed(fixed), _) if fixed.value > 1 => Some(false),
                (ast::Amount::Fixed(_), true) => Some(true),
                _ => None,
            },
        }
    }

    /// CR 611.3a, 613.4c: the one a static's change is read for: each of a
    /// described set, or the permanent it names.
    pub(super) fn changed_one(&self, at: &str) -> Option<ResolvedRef> {
        match self.paths.object(at)? {
            ast::ObjectRef::Each(_) | ast::ObjectRef::All(_) => Some(bound_var(at)),
            _ => self.out.iter().find_map(|entry| match entry {
                RefEntry::Ref(row) if row.path == at && row.scope.is_none() => {
                    Some(row.r#ref.as_ref().clone())
                }
                _ => None,
            }),
        }
    }

    /// Whether the mention at `path` names each member of the static
    /// effect's described set at `at`: the block is a static, `at` is the
    /// subject of a `modify` effect, and the mention is in one of its
    /// changes, outside a condition and outside a quoted ability (which
    /// keeps its own account). The set's own filter and the static's
    /// condition are not changes, so they keep `ref:evaluated`.
    pub(super) fn member_of(&self, at: &str, path: &str) -> bool {
        // CR 601.2f: the multiplier of a cost rule can name the spell
        // whose casting cost is being determined.
        if at == "/effect/scope/spells" && path.starts_with("/effect/multiplier/") {
            return self.kind == "static"
                && self.tree.nodes("/effect").any(|node| {
                    matches!(
                        node,
                        ast::AbilityNode::StaticEffect(ast::StaticEffect::CostModification(_))
                    )
                })
                && matches!(
                    self.paths.object(at),
                    Some(ast::ObjectRef::Each(each))
                        if each.filter.cls == Some(ast::ObjectFilterCls::Spell)
                );
        }
        // CR 614.12: "for each mana spent to cast it" asks about each
        // permanent as it enters.
        if at == "/effect/what" && path == "/effect/multiplier/what" {
            return self.kind == "static"
                && self.mana_spent_on(path)
                && matches!(self.paths.object(at), Some(ast::ObjectRef::Each(_)));
        }
        // CR 608.2c, 608.2f: a loop's body names the one it is at.
        if let Some(step) = at.strip_suffix("/each") {
            return matches!(self.paths.effect(step), Some(ast::Effect::ForEach(_)))
                && matches!(self.paths.object(at), Some(ast::ObjectRef::Each(_)))
                && within(&format!("{step}/effects"), path);
        }
        // CR 120.3, 608.2h: an instruction whose damage source is "each"
        // object is dealt by every member, each with its own amount and
        // recipients, so its other operands read the member dealing it.
        if let Some(step) = at.strip_suffix("/source") {
            return matches!(self.paths.object(at), Some(ast::ObjectRef::Each(_)))
                && matches!(self.paths.effect(step), Some(ast::Effect::Damage(_)))
                && path
                    .strip_prefix(step)
                    .is_some_and(|rest| rest.starts_with('/') && !within("/source", rest))
                && !(step.len() + 1..path.len())
                    .filter(|&end| path.as_bytes()[end] == b'/')
                    .any(|end| self.paths.ability(&path[..end]).is_some());
        }
        // CR 608.2f, h: "put a number of +1/+1 counters on each other creature
        // equal to that creature's toughness": each is measured for itself.
        let group = matches!(
            self.paths.object(at),
            Some(ast::ObjectRef::Each(_) | ast::ObjectRef::All(_))
        );
        if let Some((step, to)) = at.rsplit_once('/')
            && group
            && matches!(
                (self.paths.effect(step), to),
                (Some(ast::Effect::PutCounters(_)), "on") | (Some(ast::Effect::Pump(_)), "what")
            )
        {
            return within(step, path) && !within(at, path);
        }
        let Some(effect) = at.strip_suffix("/what") else {
            return false;
        };
        let Some(rest) = path.strip_prefix(effect) else {
            return false;
        };
        self.kind == "static"
            && self.tree.nodes(effect).any(|node| {
                matches!(
                    node,
                    ast::AbilityNode::StaticEffect(ast::StaticEffect::Modify(_))
                )
            })
            && rest.starts_with("/modifiers/")
            && !rest.split('/').any(|segment| segment == "condition")
            && !(effect.len() + 1..path.len())
                .filter(|&end| path.as_bytes()[end] == b'/')
                .any(|end| self.paths.ability(&path[..end]).is_some())
    }

    /// The referent the instruction at `step` acted on, as resolved.
    fn acted_on(&self, step: &str) -> Option<ResolvedRef> {
        let what = format!("{step}/what");
        self.out.iter().rev().find_map(|entry| match entry {
            RefEntry::Ref(row) if entry_path(entry) == what => Some(row.r#ref.as_ref().clone()),
            _ => None,
        })
    }
}

/// "It deals 3 damage to target opponent and 3 damage to …": a recipient,
/// alone or in a list, is not a later instruction's damage source "it";
/// "that creature" restates one ("That creature deals damage equal to its
/// power to this creature").
fn recipient_as_source(anaphor: &Anaphor<'_>, at: &str) -> bool {
    let entry = at.trim_end_matches(|c: char| c.is_ascii_digit());
    anaphor.it
        && anaphor.path.ends_with("/source")
        && (at.ends_with("/to/ref") || (entry != at && entry.ends_with("/to/refs/")))
}

/// One referent per entity, at its most salient mention.
/// `inner` is `outer` or lies within it.
pub(super) fn within(outer: &str, inner: &str) -> bool {
    inner == outer || inner.starts_with(&format!("{outer}/"))
}

fn push(candidates: &mut Vec<Referent>, candidate: Referent) {
    match candidates.iter_mut().find(|c| **c == candidate) {
        Some(existing) => {
            let near = existing.near || candidate.near;
            if candidate.tier < existing.tier {
                *existing = candidate;
            }
            existing.near = near;
        }
        None => candidates.push(candidate),
    }
}

/// CR 701.20a, e: the printed count of the library cards `effect` shows
/// where they are, and whether they are of your one library.
fn library_cards(effect: &ast::Effect) -> Option<(&ast::Amount, bool)> {
    let (count, of, for_each) = match effect {
        ast::Effect::LookAt(look) => match look.what.as_ref() {
            ast::EffectLookAtWhat::LookTop(top) => (&top.top, &top.of, &look.for_each),
            ast::EffectLookAtWhat::ObjectRef(object) => match object.as_ref() {
                ast::ObjectRef::LibraryCards(cards) => (&cards.count, &cards.of, &look.for_each),
                _ => return None,
            },
        },
        ast::Effect::Reveal(reveal) => match reveal.what.as_ref() {
            ast::ObjectRef::LibraryCards(cards) => (&cards.count, &cards.of, &reveal.for_each),
            _ => return None,
        },
        _ => return None,
    };
    let yours = matches!(
        of.owner.as_deref(),
        Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your)
    );
    Some((count, yours && for_each.is_none()))
}

/// CR 608.2c-d: whether `anaphor` is the "them" a pick is drawn from.
fn picks_again(anaphor: &Anaphor<'_>) -> bool {
    !anaphor.one && !anaphor.described && pool(anaphor)
}

/// Whether `anaphor` names what a pick is drawn from.
fn pool(anaphor: &Anaphor<'_>) -> bool {
    anaphor.path.ends_with("/fromAmong") || anaphor.path.ends_with("/pool")
}

/// CR 701.20a: whether a reveal "until" stops at one card; `None` for any
/// other instruction.
fn until_count(step: Option<&ast::Effect>) -> Option<bool> {
    let Some(ast::Effect::ScanLibrary(scan)) = step else {
        return None;
    };
    Some(matches!(scan.until.count.as_ref(), ast::Amount::Fixed(count) if count.value == 1))
}

/// What the spell or ability that did the targeting is, and where the text
/// says it. Of alternatives, each names it and the first stands for all.
fn targeting(trigger: &ast::Trigger) -> Option<(&ast::ObjectFilter, &'static str)> {
    fn of(trigger: &ast::Trigger) -> Option<&ast::ObjectFilter> {
        match trigger {
            ast::Trigger::BecomesTarget(event) => Some(&*event.of),
            ast::Trigger::PlayerBecomesTarget(event) => Some(&*event.of),
            _ => None,
        }
    }
    match trigger {
        ast::Trigger::AnyOf(any) => {
            let mut named = any.events.iter().map(|event| of(event));
            let first = named.next()??;
            named
                .all(|other| other == Some(first))
                .then_some((first, "/trigger/events/0/of"))
        }
        trigger => Some((of(trigger)?, "/trigger/of")),
    }
}
