//! Block-level reference walker (`refs` and `Walker`).
use super::*;
use crate::references::PrintedX;

/// CR 109.5: the player "you" names in the part of the block being walked.
pub(super) type You = ControllerRole;

/// CR 118.12a: who pays the costs being walked, when not the controller.
#[derive(Clone)]
pub(super) enum Payer {
    Ref(ResolvedRef),
    /// The player accounted at a condition's printed `who`, read once the
    /// block's player anaphors are resolved.
    As(String),
    /// Any of several players: no one is named (CR 118.12a).
    Any,
}

/// A row the walk copies from another path's accounted player once the
/// block's player anaphors are resolved: a cost's payer, or a member
/// instruction's player printed as its group's subject.
#[derive(Clone)]
pub(super) struct RowCopy {
    pub(super) to: String,
    pub(super) from: String,
    /// A payer must be one named player (CR 118.12a).
    pub(super) payer: bool,
}

/// CR 201.5: [`crate::ingest::SourceLine::printed_names`].
type PrintedNames = [(std::ops::Range<usize>, String)];

#[derive(Clone)]
pub(super) struct Walker<'a> {
    pub(super) paths: &'a AbilityPaths<'a>,
    pub(super) tree: &'a Tree<'a>,
    pub(super) kind: &'a str,
    /// The trigger, whose discriminant is the role of its event object.
    pub(super) trigger: Option<&'a ast::Trigger>,
    /// False in a quoted grant or a reflexive trigger's own scope.
    pub(super) printed_block: bool,
    /// The trigger matches one or more objects at once.
    pub(super) grouped: bool,
    /// CR 608.2c: each accounted node's printed start (`None` when the
    /// printed evidence does not locate it).
    pub(super) starts: &'a BTreeMap<String, Option<usize>>,
    /// The printed line those starts are places in.
    pub(super) text: &'a str,
    /// The self-names and pronouns that line prints otherwise.
    pub(super) printed_names: &'a PrintedNames,
    /// The block's player anaphors, resolved after the walk, in walk order.
    pub(super) player_anaphors: Vec<PlayerAnaphor>,
    /// Rows copied from another path once the anaphors are resolved.
    pub(super) copies: Vec<RowCopy>,
    /// The instructions of delayed triggers: a derived player there is
    /// unproved (CR 603.7c).
    pub(super) delayed: Vec<String>,
    /// The face's entry choices other blocks make.
    pub(super) linked: &'a [Choice],
    /// Targets and groups earlier paragraphs of this spell named.
    pub(super) earlier: &'a [SpellMention<'a>],
    /// The one object the face's spell additional cost records.
    pub(super) cost_object: Option<&'a CostObject>,
    /// The choices this block's instructions made so far.
    pub(super) choices: Vec<Choice>,
    /// The block's typed choices, chosen-value carriers and `{X}` symbols.
    pub(super) evidence: &'a ScalarEvidence<'a>,
    pub(super) permanent: bool,
    /// The face's type line; `None` for a quoted ability, whose source is
    /// whatever gains it.
    pub(super) line: Option<&'a str>,
    /// The block's X is announced with it.
    pub(super) x_announced: bool,
    /// CR 107.3a, 602.2b: the activation cost "Remove X counters" whose
    /// removed count is the ability's X.
    pub(super) result_x: Option<String>,
    /// The sentence binding that defines X ("where X is ..."), in scope.
    pub(super) bound_x: Option<String>,
    /// CR 107.3: the optional payment (a step path) whose X is the block's
    /// only X, which its "If you do" sentence reads.
    pub(super) priced_x: Option<String>,
    /// Whether that X is how many times the cost is paid (CR 107.3f).
    pub(super) payment_repeats: bool,
    /// A keyword cost's or a condition's payer other than a controller.
    pub(super) payer: Option<Payer>,
    /// The source moves to another zone outside its trigger.
    pub(super) moved: bool,
    /// An instruction, not a cost, moves the source: a later read of it is
    /// unproved until results are mentions (CR 400.7, 608.2h).
    pub(super) instruction_moved: bool,
    /// The trigger is the source leaving the battlefield.
    pub(super) left: bool,
    /// The trigger is an Aura's host leaving the battlefield (CR 603.6e).
    pub(super) host_left: bool,
    /// CR 608.2c: everything the block mentioned, objects and players, each at
    /// its path, in walk order.
    pub(super) mentions: Vec<(Named, String)>,
    pub(super) event_objects: Vec<(String, EventObjectRole)>,
    /// The selections the block's sacrifices, chosen discards and
    /// single-object costs choose, with their event (CR 701.21a, 701.9a,
    /// 118.8).
    pub(super) selections: Vec<(String, ast::ObjectRelationEventResultEvent)>,
    /// The instructions that moved an object they named, in order.
    pub(super) moves: Vec<String>,
    /// The objects instructions moved into a library, and those
    /// instructions (CR 400.2, 608.2h).
    pub(super) hidden: Vec<(ResolvedRef, String)>,
    /// The instructions inside a step that introduced objects, which are
    /// candidates only after their own instruction (CR 608.2c).
    pub(super) introduced: Vec<String>,
    /// A cost moved the source.
    pub(super) source_moved: bool,
    /// Whether the block functions before the game begins.
    pub(super) pregame: Pregame,
    pub(super) mentioned: bool,
    /// CR 603.2: the trigger alternatives (`…/events/N`) that mention an
    /// object (see `context_mentioned`).
    pub(super) alternative_mentions: Vec<String>,
    /// The trigger's subject is the source itself (CR 603.2).
    pub(super) source_event: bool,
    /// Instructions whose objects a later selection was drawn from.
    pub(super) refined: Vec<String>,
    /// CR 608.2c, 608.2d: (pool, choice) where "you choose ... from it"
    /// chose among an instruction's objects in place; after the choice,
    /// "that card" names the chosen cards, not the pool.
    pub(super) chosen: Vec<(String, String)>,
    /// Members walked ahead of a later-ranked sibling that holds an object
    /// ([`Walker::ordered`]): the printed order between them is unproved.
    pub(super) unordered: usize,
    /// The printed subjects of the steps that group the instructions being
    /// walked, innermost last.
    pub(super) subjects: Vec<(String, &'a ast::PlayerRef)>,
    /// Target slots whose description names permanents (CR 109.2).
    pub(super) permanent_targets: Vec<i64>,
    /// Pronouns whose proved antecedent is a target: (pronoun, target path).
    pub(super) target_pronouns: Vec<(String, String)>,
    /// The object of a "kicked" condition or kick count.
    pub(super) kicked: Option<String>,
    /// The accounted references of quoted abilities the block grants.
    pub(super) granted: Vec<RefEntry>,
    pub(super) slots: Vec<String>,
    pub(super) out: Vec<RefEntry>,
}

/// The block's reference account, sorted by path.
#[allow(clippy::too_many_arguments)]
/// CR 107.3a: which of a face's costs announce an X.
#[derive(Clone, Copy, Default)]
pub(super) struct XCosts {
    pub(super) cast: bool,
    pub(super) cycled: bool,
    pub(super) turned_up: bool,
}

pub(super) fn refs(
    paths: &AbilityPaths<'_>,
    tree: &Tree<'_>,
    (starts, text, printed_names): (&BTreeMap<String, Option<usize>>, &str, &PrintedNames),
    permanent: bool,
    line: Option<&str>,
    x_costs: XCosts,
    printed: bool,
    linked: &[Choice],
    earlier: &[SpellMention<'_>],
    cost_object: Option<&CostObject>,
) -> Proof<Vec<RefEntry>> {
    let x_cost = x_costs.cast;
    let typed = paths.ability("").ok_or_else(|| no("block:kind"))?;
    let kind = typed.tag();
    let static_effect = match typed {
        ast::Ability::Static(block) => Some(&*block.effect),
        _ => None,
    };
    let role = match kind {
        "spell" => ControllerRole::SpellController,
        // CR 108.4a, 109.5: a permission to play the card itself works
        // from a zone where it has no controller; "you" is its owner.
        "static"
            if matches!(static_effect, Some(ast::StaticEffect::PlayPermission(_)))
                && matches!(
                    steps::reference(paths, "/effect/permission/what"),
                    Some(steps::Reference::Source)
                ) =>
        {
            ControllerRole::CardOwner
        }
        "static" => ControllerRole::StaticController,
        // CR 614.12a: the permanent's controller-to-be chooses the word.
        // CR 508.1g: the attacking player chooses an optional cost to attack.
        "class-level-bar" | "anchor-words" | "exert-on-attack" => ControllerRole::StaticController,
        // CR 601.2b, 601.2f-h: the player casting the spell announces and
        // pays its additional costs.
        "additional-cost" => ControllerRole::ProspectiveCaster,
        "activated" | "triggered" | "case-solve" | "chapter" | "loyalty" | "keywords" => {
            ControllerRole::AbilityController
        }
        _ => return Err(no("block:kind")),
    };
    let trigger = paths.trigger("/trigger");
    let evidence = ScalarEvidence::new(typed);
    // CR 107.3a, 601.2b, 602.2b: X in a spell's mana cost or an activated
    // ability's cost is announced as the spell or ability is put on the stack.
    // CR 107.3m: an entering permanent's replacement effect or
    // enters-the-battlefield trigger that refers to X uses the X of the spell
    // that became it.
    // CR 107.3a, 107.3e: a cast trigger reads the X announced for the cast
    // spell, its own or one whose printed mana cost contains {X}; CR 608.2h
    // freezes it if the spell has left the stack. CR 107.3j: an ability
    // granted to another object announces no X of its own.
    let self_event = matches!(
        steps::reference(paths, "/trigger/what"),
        Some(steps::Reference::Source)
    );
    let result_x = crate::rules::tap_x(typed);
    let x_announced = match kind {
        "spell" | "additional-cost" => x_cost,
        "loyalty" => matches!(typed, ast::Ability::Loyalty(block)
            if matches!(*block.cost.amount, ast::AbilityLoyaltyCostAmount::X)),
        "activated" => {
            evidence.x_symbols.iter().any(|carrier| {
                carrier
                    .strip_prefix("/costs/")
                    .is_some_and(|cost| cost.parse::<usize>().is_ok())
            }) || matches!(typed, ast::Ability::Activated(block)
                if block.costs.iter().any(super::super::costs::prints_x))
        }
        "static" => permanent && x_cost && static_effect.is_some_and(enters_replacement),
        "triggered" => match trigger {
            Some(ast::Trigger::Enters(_)) => self_event && x_cost && permanent,
            Some(ast::Trigger::Cycle(_)) => self_event && x_costs.cycled,
            Some(ast::Trigger::Variant33(turned))
                if turned.trigger == ast::TriggerVariant33Trigger::TurnedFaceUp =>
            {
                self_event && x_costs.turned_up
            }
            Some(ast::Trigger::Cast(cast)) => {
                (self_event && x_cost)
                    || (printed
                        && matches!(&*cast.what, ast::TriggerCastWhat::ObjectFilter(filter)
                            if filter.mana_cost_contains.as_deref() == Some(&["X".to_owned()][..])))
            }
            _ => false,
        },
        _ => false,
    };
    let repeats = |at: &str| matches!(paths.effect(at), Some(ast::Effect::PayCost(pay)) if pay.times.is_some());
    let priced_x = match typed {
        ast::Ability::Triggered(block) if !x_announced && result_x.is_none() => {
            super::super::control::priced_x(&block.effects, None).and_then(|((index, step), x)| {
                let payment = format!("/effects/{index}/steps/{step}");
                let symbol = (matches!(x, PrintedX::Chosen(_)) && !repeats(&payment))
                    .then(|| format!("{payment}/costs/0"));
                evidence
                    .x_symbols
                    .iter()
                    .eq(symbol.as_ref())
                    .then_some(payment)
            })
        }
        _ => None,
    };
    let event_objects = trigger.map_or_else(Vec::new, |trigger| {
        trigger_object_mentions(trigger, "/trigger")
    });
    // A cast's printed spell filter can be an ObjectFilter rather than
    // an ObjectRef. It still names the cast spell (CR 601.2i).
    let players = match typed {
        ast::Ability::Triggered(block) => {
            trigger_player_mentions(paths, &block.trigger, "/trigger")
        }
        _ => vec![],
    };
    let mentions = event_objects
        .iter()
        .filter(|(path, role)| {
            (*role == EventObjectRole::ZoneChangeSuccessor
                || paths.happened_to(path, *role, |event| {
                    printed_events::of_spell(event) || printed_events::attacks(event)
                }))
                && paths.object(path).is_none()
        })
        .map(|(path, role)| {
            (
                Named::TriggerRole {
                    role: *role,
                    alias: false,
                },
                path.clone(),
            )
        })
        .chain((players.into_iter()).map(|(player, at)| (Named::Player(player), at)))
        .collect();
    let mut walker = Walker {
        paths,
        tree,
        kind,
        trigger,
        printed_block: printed,
        grouped: trigger.is_some_and(ast::Trigger::grouped),
        starts,
        text,
        printed_names,
        player_anaphors: vec![],
        copies: vec![],
        delayed: vec![],
        linked,
        earlier,
        cost_object,
        choices: vec![],
        evidence: &evidence,
        permanent,
        line,
        x_announced,
        result_x,
        bound_x: None,
        payment_repeats: priced_x.as_deref().is_some_and(repeats),
        priced_x,
        payer: None,
        moved: steps::moves_source(paths, true),
        instruction_moved: steps::moves_source(paths, false),
        left: trigger.is_some_and(steps::departure),
        host_left: line.is_some_and(aura) && trigger.is_some_and(steps::host_departure),
        mentions,
        event_objects,
        selections: vec![],
        moves: vec![],
        hidden: vec![],
        introduced: vec![],
        source_moved: false,
        pregame: match typed {
            ast::Ability::Static(block) => match *block.effect {
                ast::StaticEffect::Reveal(_) => Pregame::OpeningHand,
                ast::StaticEffect::CommanderEligibility(_)
                | ast::StaticEffect::DeckCopyLimit(_) => Pregame::DeckConstruction,
                _ => Pregame::No,
            },
            _ => Pregame::No,
        },
        mentioned: false,
        alternative_mentions: Vec::new(),
        source_event: false,
        refined: vec![],
        chosen: vec![],
        unordered: 0,
        subjects: vec![],
        permanent_targets: vec![],
        target_pronouns: vec![],
        kicked: None,
        granted: vec![],
        slots: vec![],
        out: vec![],
    };
    // CR 614.12a: "if you don't" after "if you do" reads what the entrant's
    // controller gave, not the sentence before it.
    let gift = matches!(typed, ast::Ability::Static(block)
        if matches!(&*block.effect, ast::StaticEffect::Replacement(x)
            if crate::rules::entry_gift(&x.replacement).is_some()));
    if !gift && !decisions_linked(paths) {
        return Err(no("decision:unlinked"));
    }
    walker.walk(0, role)?;
    walker.resolve_players()?;
    walker.order_targets()?;
    // CR 113.10: a quoted granted ability's references belong to its own
    // scope (`walker.granted`). A keyword grant's operands ("protection
    // from its own colors") and a cost change's `abilities` scope are not
    // quoted bodies and stay in the block's.
    if walker.out.iter().any(|row| in_quoted(entry_path(row))) {
        return Err(no("scope:granted-ability"));
    }
    walker.out.append(&mut walker.granted);
    let mut out = walker.out;
    out.sort_by(|a, b| entry_path(a).cmp(entry_path(b)));
    Ok(out)
}

impl<'a> Walker<'a> {
    /// CR 107.3: `path` lies in the "If you do" sentence after the payment
    /// whose X is the block's only X.
    pub(super) fn payment_reader(&self, path: &str) -> bool {
        self.priced_x
            .as_deref()
            .and_then(|payment| payment.strip_prefix("/effects/")?.strip_suffix("/steps/0"))
            .and_then(|index| index.parse::<usize>().ok())
            .is_some_and(|index| path.starts_with(&format!("/effects/{}/", index + 1)))
    }

    pub(super) fn refer(&mut self, path: String, reference: ResolvedRef) {
        self.out.push(reference_entry(path, reference));
    }

    pub(super) fn derive(&mut self, path: String, relation: PlayerRelation, of: ResolvedRef) {
        self.out.push(RefEntry::Derived(Box::new(RefEntryDerived {
            path,
            scope: None,
            derived: Box::new(RefEntryDerivedDerived {
                relation,
                of: Box::new(of),
            }),
        })));
    }

    /// A player mention at `at`: what it names, or why this account
    /// cannot name it. The first mention recorded at a path stands.
    pub(super) fn player_mention(&mut self, at: &str, who: Result<Candidate, &'static str>) {
        self.participant(at, who, Reach::Text);
    }

    pub(super) fn participant(
        &mut self,
        at: &str,
        who: Result<Candidate, &'static str>,
        reach: Reach,
    ) {
        if !self.negated(at) && self.player_mentioned(at).is_none() {
            let player = Named::Player(Participant { who, reach });
            self.mentions.push((player, at.to_owned()));
        }
    }

    pub(super) fn players(&self) -> impl Iterator<Item = (&Participant, &str)> {
        (self.mentions.iter()).filter_map(|(named, at)| match named {
            Named::Player(player) => Some((player, at.as_str())),
            _ => None,
        })
    }

    pub(super) fn player_mentioned(&self, path: &str) -> Option<&Participant> {
        (self.players()).find_map(|(player, at)| (at == path).then_some(player))
    }

    /// The member of a group the instruction at `at` evaluates.
    pub(super) fn member_mention(&mut self, at: &str) {
        self.participant(at, Ok(Candidate::Named(bound_var(at))), Reach::Member);
    }

    /// A player inside a negated condition ("if there is no monarch") is
    /// no mention: a negation introduces nothing a later phrase can name.
    fn negated(&self, at: &str) -> bool {
        let mut path = at;
        while let Some((parent, _)) = path.rsplit_once('/') {
            if matches!(self.paths.condition(parent), Some(ast::Condition::Not(_))) {
                return true;
            }
            path = parent;
        }
        false
    }

    pub(super) fn player_anaphor(&mut self, path: &str, pronoun: Pronoun) {
        self.player_anaphors.push(PlayerAnaphor {
            path: path.to_owned(),
            pronoun,
        });
    }

    pub(super) fn pay(&mut self, at: String, payer: &Payer) {
        match payer {
            Payer::Any => {}
            Payer::Ref(payer) => self.refer(at, payer.clone()),
            Payer::As(from) => self.copies.push(RowCopy {
                to: at,
                from: from.clone(),
                payer: true,
            }),
        }
    }

    /// CR 608.2c: resolves the block's player anaphors in walk order, each
    /// seeing those before it, then copies the rows that repeat them.
    pub(super) fn resolve_players(&mut self) -> Proof<()> {
        for index in 0..self.player_anaphors.len() {
            let candidate = self.player_antecedent(&self.player_anaphors[index])?;
            let path = self.player_anaphors[index].path.clone();
            match candidate {
                Candidate::Named(ResolvedRef::EventPlayer(player))
                    if resolution::player_role(&player.role)
                        == Some(mtg_contracts::kir::EventPlayerRole::ControllerOfEventObject)
                        && self.delayed.iter().any(|d| path.starts_with(d.as_str())) =>
                {
                    return Err(no("scope:nested-ability"));
                }
                Candidate::Named(player) => self.refer(path, player),
                // CR 603.7c: a delayed trigger's derived player is unproved.
                Candidate::Related(..)
                    if self.delayed.iter().any(|d| path.starts_with(d.as_str())) =>
                {
                    return Err(no("scope:nested-ability"));
                }
                Candidate::Related(relation, of) => self.derive(path, relation, of),
            }
        }
        self.player_anaphors.clear();
        for copy in std::mem::take(&mut self.copies) {
            let rows: Vec<RefEntry> = self
                .out
                .iter()
                .filter_map(|entry| {
                    let rest = entry_path(entry).strip_prefix(copy.from.as_str())?;
                    if !(rest.is_empty() || rest.starts_with('/')) {
                        return None;
                    }
                    let mut row = entry.clone();
                    *path_and_scope(&mut row).0 = format!("{}{rest}", copy.to);
                    Some(row)
                })
                .collect();
            // CR 118.12a: a payer is one named player.
            if copy.payer && !matches!(rows.as_slice(), [row] if entry_path(row) == copy.to) {
                return Err(no("payer:condition"));
            }
            self.out.extend(rows);
        }
        Ok(())
    }

    pub(super) fn evaluated(&mut self, path: String) {
        self.out
            .push(RefEntry::Evaluated(Box::new(RefEntryEvaluated {
                path,
                scope: None,
                evaluated: LitSelection::Selection,
            })));
    }

    /// "Its controller may search their library, put that card onto the
    /// battlefield, then shuffle": a member instruction's player printed as
    /// its group's subject is that subject's player, accounted as the
    /// group's `who` was.
    fn repeats_subject(&mut self, path: &str, field: Option<&str>) -> bool {
        let Some((subject, who)) = self.subjects.last() else {
            return false;
        };
        let Some(group) = subject.strip_suffix("/who") else {
            return false;
        };
        if !matches!(field, Some("who" | "owner"))
            || self.paths.player(path) != Some(*who)
            || !path.starts_with(&format!("{group}/steps/"))
        {
            return false;
        }
        if self.player_anaphors.iter().any(|a| a.path == *subject) {
            let from = subject.clone();
            self.copies.push(RowCopy {
                to: path.to_owned(),
                from,
                payer: false,
            });
            return true;
        }
        let copies: Vec<_> = self
            .out
            .iter()
            .filter_map(|entry| {
                let rest = entry_path(entry).strip_prefix(subject.as_str())?;
                if !(rest.is_empty() || rest.starts_with('/')) {
                    return None;
                }
                let mut copy = entry.clone();
                *path_and_scope(&mut copy).0 = format!("{path}{rest}");
                Some(copy)
            })
            .collect();
        if copies.is_empty() {
            return false;
        }
        self.out.extend(copies);
        true
    }

    /// CR 601.2c: the operand walk can visit a nested player before its
    /// enclosing object. Number declarations by their printed positions,
    /// preserving the order of tied spans and independently scoped programs.
    fn order_targets(&mut self) -> Proof<()> {
        if self.slots.len() < 2 {
            return Ok(());
        }
        let mut starts = BTreeMap::new();
        for entry in &self.out {
            let at = entry_path(entry);
            if let Some(selection) = self.paths.selection_id(at)
                && let Some(&Some(position)) = self.starts.get(at)
            {
                let first = starts.entry(selection).or_insert(position);
                *first = (*first).min(position);
            }
        }
        if !self.slots.iter().all(|id| starts.contains_key(id.as_str())) {
            return Ok(());
        }
        let mut order: Vec<_> = (0..self.slots.len()).collect();
        order.sort_by_key(|&index| starts[self.slots[index].as_str()]);
        let mut new_slot = vec![0; order.len()];
        for (at, old) in order.into_iter().enumerate() {
            new_slot[old] = at as i64;
        }
        fn relocate(reference: &mut ResolvedRef, order: &[i64]) -> Proof<()> {
            match reference {
                ResolvedRef::Target(target) => {
                    target.slot = *order
                        .get(target.slot as usize)
                        .ok_or_else(|| no("target:slot"))?;
                }
                ResolvedRef::Together(group) => {
                    for part in &mut group.parts {
                        relocate(part, order)?;
                    }
                }
                _ => {}
            }
            Ok(())
        }
        for entry in &mut self.out {
            let reference = match entry {
                RefEntry::Ref(row) => &mut *row.r#ref,
                RefEntry::Derived(row) => &mut *row.derived.of,
                _ => continue,
            };
            relocate(reference, &new_slot)?;
        }
        Ok(())
    }

    pub(super) fn target(&mut self, path: &str) -> Proof<i64> {
        let Some(id) = self.paths.selection_id(path).filter(|id| !id.is_empty()) else {
            return Err(no("target:no-selection"));
        };
        let slot = match self.slots.iter().position(|s| s == id) {
            Some(slot) => slot,
            None => {
                self.slots.push(id.to_owned());
                self.slots.len() - 1
            }
        };
        i64::try_from(slot).map_err(|_| no("target:slot"))
    }

    pub(super) fn walk(&mut self, index: usize, you: You) -> Proof<()> {
        let tree = self.tree;
        let object = &tree.objects[index];
        let (path, field) = (object.path.as_str(), object.field.as_deref());
        let effect = self.paths.effect(path);
        if let Some(ast::Effect::OptionalGroup(group)) = effect {
            self.subjects.push((format!("{path}/who"), &group.who));
            let walked = self.object(index, you);
            self.subjects.pop();
            return walked;
        }
        if self.repeats_subject(path, field) {
            return Ok(());
        }
        if matches!(effect, Some(ast::Effect::CreateReflexiveTrigger(_))) {
            return self.walk_reflexive(index, path, you);
        }
        if let Some(ast::Effect::CreateDelayedTrigger(delayed)) = effect {
            return self.walk_delayed(index, path, delayed, you);
        }
        self.object(index, you)
    }

    /// CR 608.2c: the order the walk reads an object's members in, so that
    /// a reference follows the objects it may name: a sentence's
    /// instructions before its condition ("unless its controller pays"),
    /// an instruction's objects before its duration ("for as long as it
    /// remains tapped"), the counters and objects it counts ("for each
    /// artifact they control") and a prevented damage's source ("dealt to
    /// it by creatures blocking it"). The count is the deferred members
    /// that trail; their printed order against the rest is unproved, so an
    /// "other" set walked ahead of one holding an object declines.
    fn ordered(&self, index: usize) -> (Vec<&'a Member<'a>>, usize) {
        let tree = self.tree;
        let object = &tree.objects[index];
        let sentence = self.paths.sentence(&object.path).is_some();
        let counters = matches!(
            self.paths.effect(&object.path),
            Some(ast::Effect::PutCounters(_))
        );
        // CR 601.2c, 608.2c: "[this spell] costs {N} less ... if it targets",
        // "Enchanted creature gets +1/+2 as long as it's white": the
        // trailing condition's "it" is what the effect printed first.
        let trailing = tree.nodes(&object.path).any(|node| {
            matches!(
                node,
                ast::AbilityNode::StaticEffect(ast::StaticEffect::Conditional(_))
            )
        }) && matches!(
            (
                self.starts.get(&format!("{}/condition", object.path)),
                self.starts.get(&format!("{}/effect", object.path)),
            ),
            (Some(Some(condition)), Some(Some(effect))) if effect < condition
        );
        // CR 608.2c: "deals damage to target spell's controller equal to that
        // spell's mana value": the amount follows the recipient it reads.
        let start = |field: &str| {
            let at = format!("{}/{field}", object.path);
            self.starts.get(&at).copied().flatten()
        };
        let amount_last = matches!(
            self.paths.effect(&object.path),
            Some(ast::Effect::Damage(_))
        ) && matches!((start("to"), start("amount")), (Some(to), Some(amount)) if to < amount);
        // CR 601.2c: "each other creature becomes a copy of target creature":
        // the target was named before the others are found.
        let operand = |field| self.paths.object(&format!("{}/{field}", object.path));
        let copied_target = matches!(
            (operand("what"), operand("spec/copyOf")),
            (
                Some(ast::ObjectRef::Each(_) | ast::ObjectRef::All(_)),
                Some(ast::ObjectRef::Target(_))
            )
        );
        let rank = |member: &Member<'_>| match member {
            Member::Object(child) => {
                let child = &tree.objects[*child];
                match child.field.as_deref() {
                    Some("steps") if sentence => 0,
                    Some("effect") if trailing => 0,
                    // CR 608.2c: the group a selection is made "from among"
                    // exists before the selection drawn from it.
                    Some("fromAmong") => 0,
                    Some("spec") if copied_target => 0,
                    Some("count") if counters => 2,
                    Some("forEach" | "by") => 2,
                    Some("amount") if amount_last => 2,
                    // "For as long as it remains exiled" follows the card
                    // the permission names.
                    Some("duration")
                        if matches!(
                            self.paths.effect(&object.path),
                            Some(
                                ast::Effect::GrantPlayPermission(_)
                                    | ast::Effect::GrantLookPermission(_)
                            )
                        ) =>
                    {
                        2
                    }
                    _ if tree
                        .nodes(&child.path)
                        .any(|node| matches!(node, ast::AbilityNode::Duration(_))) =>
                    {
                        2
                    }
                    _ => 1,
                }
            }
            Member::Word { .. } => 1,
        };
        let mut members: Vec<_> = object.members.iter().collect();
        members.sort_by_key(|member| rank(member));
        let deferred = members.iter().filter(|member| rank(member) == 2).count();
        (members, deferred)
    }

    /// Whether the subtree at `path` prints a reference to an object other
    /// than the source, which would make it context for "other".
    fn mentions(&self, path: &str) -> bool {
        let below = format!("{path}/");
        self.tree.objects.iter().any(|object| {
            (object.path == path || object.path.starts_with(&below))
                && steps::reference(self.paths, &object.path)
                    .is_some_and(|reference| !matches!(reference, steps::Reference::Source))
        })
    }

    pub(super) fn object(&mut self, index: usize, mut you: You) -> Proof<()> {
        use ast::AbilityNode;

        let tree = self.tree;
        let object = &tree.objects[index];
        let (path, field) = (object.path.as_str(), object.field.as_deref());
        if matches!(self.paths.condition(path), Some(ast::Condition::Kicked(_))) {
            self.kicked = Some(format!("{path}/what"));
        }
        let count = |node| matches!(node, AbilityNode::Amount(ast::Amount::KickerCount(_)));
        if tree.nodes(path).any(count) {
            self.kicked = Some(format!("{path}/of"));
        }
        let cost = self.paths.cost(path);
        let effect = self.paths.effect(path);
        // CR 601.2c: targets are chosen before any instruction's "if" is asked.
        if matches!(effect, Some(ast::Effect::DeclareTarget(_)))
            && (self.paths.sentence(&discourse::sentence_of(path)))
                .is_some_and(|s| s.condition.is_some())
        {
            return Err(no("declare-target:condition"));
        }
        if let Some(event) = (cost.map(steps::cost))
            .or_else(|| effect.map(steps::effect))
            .and_then(|row| row.picked_event())
        {
            self.selections.push((format!("{path}/what"), event));
        }
        if !path.is_empty() {
            // CR 113.10: an ability a static grants in quotes is accounted
            // as its own block, scoped to it.
            if field == Some("ability")
                && quoted_at(path)
                && tree.nodes(path).any(|node| ability_node(node).is_some())
            {
                return self.quoted(path);
            }
            if let Some(body) = super::nested::draw_body(self.paths, path) {
                return self.replaced_draw(path, body);
            }
            // CR 113.10: a nested ability has its own scope.
            if tree
                .nodes(path)
                .any(|node| ability_node(node) == Some(true))
            {
                return Err(no("scope:nested-ability"));
            }
        }
        if let Some(category) = self.evidence.made.get(path) {
            self.choices.push(Choice {
                block: 0,
                step: path.to_owned(),
                category: (*category).to_owned(),
            });
        }
        if self.resolve_chosen_value(index, path)? {
            return Ok(());
        }
        // CR 118.9, 202.3: "pay life equal to its mana value rather than pay its
        // mana cost" reads the spell cast, which only the price names.
        if resolution::names_spell_cast(path) && tree.word(index, "ref") == Some("it") {
            return Ok(());
        }
        let static_effect = tree.nodes(path).find_map(|node| match node {
            AbilityNode::StaticEffect(effect) => Some(effect),
            _ => None,
        });
        let rider_entry = tree
            .nodes(path)
            .any(|node| matches!(node, AbilityNode::RiderEntry(_)));
        // CR 109.5, 118.9, 601.2b: "you" of an alternative cost is the
        // player casting the spell; CR 614.12, 707.9: of an entry copy, the
        // player the permanent enters under.
        match static_effect {
            Some(ast::StaticEffect::AlternativeCost(_) | ast::StaticEffect::CastRestriction(_)) => {
                you = ControllerRole::ProspectiveCaster;
            }
            Some(ast::StaticEffect::EntryCopy(_)) => you = ControllerRole::EnteringController,
            _ => {}
        }
        // CR 109.5, 614.12: the permanents a static's entry replacement
        // applies to are filtered from its controller's view; only what
        // happens as one enters is its entering controller's.
        let applies_to = you;
        if static_effect.is_some_and(enters_replacement) || rider_entry {
            you = ControllerRole::EnteringController;
        }
        let holds_static = static_effect.is_some() || rider_entry;
        if tree.nodes(path).any(|node| {
            matches!(node, AbilityNode::Ability(ast::Ability::Activated(block))
                if block.variable_definitions.is_some())
        }) {
            return Err(no("binding:variables"));
        }
        let scope = (self.bound_x.clone(), self.payer.clone());
        self.apply_bindings_and_amounts(index, path, field, &mut you)?;
        // CR 701.20a: the relation names the public reveal, including
        // subsets of a hand and the remainder after a stopped scan.
        if self
            .paths
            .filter(path)
            .and_then(|f| f.relation.as_deref())
            .is_some_and(super::related::reveal_result)
            && let [(at, _)] = self.reveals(path).as_slice()
        {
            let reveal = (*at).to_owned();
            self.refer(
                format!("{path}/relation"),
                ResolvedRef::Past(Past::Step(reveal)),
            );
        }
        // CR 400.7: a moved object is a new object; a source a cost moved
        // is known only by its last known information (CR 608.2h).
        if cost.is_some_and(|cost| steps::cost(cost).moves_source()) {
            self.source_moved = true;
        }
        let in_trigger = event_mention(path);
        let role = self
            .event_objects
            .iter()
            .find(|(at, _)| at == path)
            .map(|(_, role)| *role);
        let printed_ref = tree.word(index, "ref");
        // CR 608.2h: "with lesser power" and "with the same name"
        // have an unprinted object. Resolve it where the comparison occurs.
        if let Some(terms) = self.paths.filter(path).and_then(|f| f.compared.as_ref()) {
            for (i, term) in terms.iter().enumerate() {
                let term = match term {
                    ast::Compared::Not(n) => &*n.of,
                    term => term,
                };
                if matches!(term, ast::Compared::Ranks(_))
                    || matches!(term, ast::Compared::Shares(s) if matches!(*s.with, ast::CharacteristicOperand::Unstated(_)))
                {
                    let at = format!("{path}/compared/{i}");
                    let named = self.antecedent(&Anaphor {
                        path: &at,
                        it: true,
                        one: true,
                        cls: None,
                        types: &[],
                        described: false,
                    })?;
                    self.refer(at, named);
                }
            }
        }
        let reference = steps::reference(self.paths, path);
        // CR 109.2, 603.2: a pronoun for the source names no other object.
        let mut names_source = false;
        if let Some(reference) = reference {
            let outcome = self.object_reference(path, reference, in_trigger, role, printed_ref)?;
            if outcome.done {
                return Ok(());
            }
            names_source = outcome.names_source;
        } else if printed_ref == Some("affected-object")
            && path.starts_with("/effect/multiplier/")
            && self.paths.object("/effect/scope/spells").is_some()
        {
            // CR 601.2f: "for each target" of a cost rule counts the
            // targets of each spell the rule adjusts.
            self.refer(path.to_owned(), bound_var("/effect/scope/spells"));
        } else if printed_ref == Some("affected-object")
            && !discourse::within("/effect/what", path)
            && let Some(changed) = self.each_acted_on("/effect")
        {
            self.refer(path.to_owned(), changed);
        } else if printed_ref == Some("those-counters") {
            // CR 122.8, 603.10a: the ones the event's object had, as "if it
            // had counters on it" says.
            let it = Anaphor {
                path,
                it: true,
                one: true,
                cls: None,
                types: &[],
                described: false,
            };
            match self.antecedent(&it)? {
                holder @ ResolvedRef::EventObject(_) => self.refer(path.to_owned(), holder),
                _ => return Err(no("ref:those-counters")),
            }
        } else if let Some(printed) = printed_ref {
            return Err(Decline(format!("ref:{printed}")));
        } else if let Some(printed) = tree.word(index, "player") {
            if self.player_reference(path, printed, you)? {
                return Ok(());
            }
        } else if field == Some("to")
            && let Some(to) = tree.nodes(path).find_map(|node| match node {
                AbilityNode::DamageTarget(to) => Some(to),
                _ => None,
            })
        {
            self.damage_target(to)?;
        }
        self.cost_and_implicit_refs(index, path, field, cost, effect, you)?;
        let mut owners = vec![];
        let (members, deferred) = self.ordered(index);
        // A member's printed order against each later deferred member is
        // unproved: it is walked while any of them names an object.
        let first_late = members.len() - deferred;
        let last_mention = members[first_late..]
            .iter()
            .rposition(|member| {
                matches!(member, Member::Object(child)
                    if self.mentions(&tree.objects[*child].path))
            })
            .map(|at| first_late + at);
        for (at, member) in members.iter().enumerate() {
            // A decline ends the walk, so the count is restored only on success.
            let unordered = usize::from(last_mention.is_some_and(|last| at < last));
            self.unordered += unordered;
            match member {
                Member::Word {
                    path: at,
                    field: key,
                    value,
                } => {
                    let you = if key == "what" && holds_static {
                        applies_to
                    } else {
                        you
                    };
                    self.word(at.as_str(), key.as_str(), value, you)?;
                    if matches!(relation(key, value, self.pregame), Relation::MovedOwner)
                        && field != Some(key.as_str())
                        && tree.word(index, key) == Some(value)
                    {
                        owners.push(key.as_str());
                    }
                }
                Member::Object(child) => {
                    let you =
                        if tree.objects[*child].field.as_deref() == Some("what") && holds_static {
                            applies_to
                        } else {
                            you
                        };
                    self.walk(*child, you)?;
                }
            }
            self.unordered -= unordered;
        }
        // CR 201.5: "other"/"another", after the object's own members so
        // that every reference it prints counts as context.
        // CR 102.1: "each other player" leaves "you" out.
        let but_you = path.strip_suffix("/filter").is_some_and(|who| {
            matches!(self.paths.player(who), Some(ast::PlayerRef::Filtered(group))
                if matches!(*group.base, ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::APlayer(_)))
        });
        if !but_you && resolution::other_polarity(self.paths, path) == Some(true) {
            self.other(path, &format!("{path}/other"))?;
        }
        // CR 601.2h, 608.2h: "creatures sacrificed this way" that no
        // instruction sacrificed are what the cost took.
        if let Some(filter) = self.paths.filter(path)
            && let Some(ast::ObjectRelation::EventResult(result)) = filter.relation.as_deref()
            && result.period.is_none()
            && result.who.is_none()
            && let Some(paid) = self.paid(path, result.event)
        {
            self.refer(format!("{path}/relation"), paid);
        }
        // CR 608.2c: "each creature chosen this way" is what the choice took.
        if let Some(object) = path.strip_suffix("/filter")
            && let Some(choice) = object_choice::this_way(self.paths, object)
        {
            self.refer(format!("{path}/relation"), choice);
        }
        // CR 400.3: "its owner's hand" names the owner of the moved object;
        // CR 110.2a: so does "under its owner's control".
        for key in owners {
            let what = format!("{path}/what");
            let of = match self
                .out
                .iter()
                .rev()
                .find(|entry| entry_path(entry) == what)
            {
                Some(RefEntry::Ref(row)) => row.r#ref.as_ref().clone(),
                Some(RefEntry::Evaluated(_)) => ResolvedRef::Past(Past::Picked(what)),
                _ => return Err(no(&format!("{key}:owner-of"))),
            };
            self.derive(format!("{path}/{key}"), PlayerRelation::Owner, of);
        }
        // CR 604.2, 608.2c: what a static ability's condition checks ("as
        // long as you control your commander") is not an object its effect
        // acts on, so it is no antecedent for a later "other".
        if reference.is_some() && !names_source && !path.starts_with("/effect/condition/") {
            match alternative(path) {
                Some(branch) => self.alternative_mentions.push(branch.to_owned()),
                None => self.mentioned = true,
            }
        }
        // Later pronouns may name what this instruction introduced, or the
        // new object a moved one became (CR 400.7).
        self.record_produced_objects(path, effect);
        (self.bound_x, self.payer) = scope;
        Ok(())
    }
}
