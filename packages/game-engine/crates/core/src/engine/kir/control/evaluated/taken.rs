//! CR 603.7c: the entries a created trigger takes with it
//! ([`mtg_contracts::kir::Take`]), read by its body as an earlier step's.
//! `resolution_triggers::taken` takes them and proves where they came from.
use super::*;

/// One entry a created trigger took from its creator, under its own name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct Taken {
    id: u32,
    /// CR 603.7c: the zone the creator moved the objects to, the only one the
    /// trigger looks for them in. None when it moved nothing, or when each is
    /// looked for wherever it was put (CR 701.17c).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reached: Option<Zone>,
    result: StepResult,
    /// CR 202.3e, 608.2h: the mana value of a target on the stack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mana_value: Option<Quantity>,
}

/// CR 400.7, 702.26b, 712.15: a taken object while it is the same object in
/// the zone it was put in. Changing zones makes a new object; transforming
/// keeps the incarnation.
fn still_there(txn: &RulesTxn, id: ObjectId, reached: Option<Zone>) -> Option<ObjectId> {
    let object = txn.state.rules.objects.get(&id.card)?;
    let there = object.id.incarnation == id.incarnation
        && reached.is_none_or(|zone| object.zone == zone)
        && (object.zone != Zone::Battlefield || object.present_on_battlefield());
    there.then_some(object.id)
}

impl Taken {
    /// The objects a creator made, acted on or saw, each with its controller
    /// then.
    pub(in crate::engine) fn objects(
        id: u32,
        objects: impl IntoIterator<Item = (ObjectId, PlayerId)>,
    ) -> Self {
        let result = StepResult::acted_on(objects);
        Self {
            id,
            reached: None,
            result,
            mana_value: None,
        }
    }

    /// CR 608.2h: the facts of each member that was already gone.
    pub(in crate::engine) fn remember<'a>(
        mut self,
        gone: impl Fn(ObjectId) -> Option<&'a ObjectBefore>,
    ) -> Self {
        for member in &mut self.result.objects {
            member.last_known = gone(member.prior).cloned().map(Box::new);
        }
        self
    }

    /// CR 603.12a: of what a step did, only the members `these` name.
    pub(in crate::engine) fn keep_only(&mut self, these: &[ObjectId]) {
        self.result.objects.retain(|member| {
            these.contains(&member.prior)
                || member
                    .arrivals()
                    .any(|part| these.contains(&part.successor))
        });
        self.result.amount = Some(Quantity::from(self.result.objects.len() as i64));
    }

    /// Whether this is `whole` with only some of its members.
    pub(in crate::engine) fn some_of(&self, whole: &Self) -> bool {
        let mut members = whole.result.objects.iter();
        let mut rest = Self {
            result: StepResult {
                objects: self.result.objects.clone(),
                amount: self.result.amount.clone(),
                ..whole.result.clone()
            },
            ..whole.clone()
        };
        rest.id = self.id;
        rest == *self
            && self.result.amount == Some(Quantity::from(self.result.objects.len() as i64))
            && (self.result.objects.iter()).all(|member| members.any(|other| other == member))
    }

    /// CR 608.2h: a number of the step, for a reader that is no step.
    pub(in crate::engine) fn number(
        &self,
        txn: &RulesTxn,
        role: kir::StepRole,
    ) -> Option<Quantity> {
        match role {
            kir::StepRole::Excess => {
                Some(txn.state.rules.history.excess_damage(&self.result.events))
            }
            _ => self.result.amount.clone(),
        }
    }

    /// Whether this was `source` when it was taken. A member of `source` may
    /// have left since; its facts are then in the ledger (`last_known`).
    pub(in crate::engine) fn was(&self, mut source: Self) -> bool {
        for (now, then) in source.result.objects.iter_mut().zip(&self.result.objects) {
            if then.last_known.is_none() {
                now.last_known = None;
            }
        }
        *self == source
    }

    /// CR 608.2h: a target on the stack, of which only its controller and its
    /// mana value are read.
    pub(in crate::engine) fn stacked(id: u32, facts: &removal::TargetFacts) -> Self {
        let mut taken = Self::objects(id, []);
        taken.result.players.push(facts.controller());
        taken.mana_value = Some(facts.mana_value().clone());
        taken
    }

    pub(in crate::engine) fn mana_value(&self) -> Option<&Quantity> {
        self.mana_value.as_ref()
    }

    /// CR 400.7a: what a resolving spell became.
    pub(in crate::engine) fn became(id: u32, movement: &MoveOutcome, player: PlayerId) -> Self {
        let mut taken = Self::objects(id, []);
        taken.reached = Some(movement.destination);
        taken.result.record_move(player, movement, None, None);
        taken
    }

    /// What the step `of` of the creator's `frame` did; `None` when it was
    /// not performed.
    pub(in crate::engine) fn step(
        id: u32,
        of: u32,
        reached: Option<Zone>,
        frame: &Resolving,
    ) -> Option<Self> {
        let result = frame.kept_result(&[], of)?.into_owned();
        Some(Self {
            id,
            reached,
            result,
            mana_value: None,
        })
    }

    pub(in crate::engine) fn id(&self) -> u32 {
        self.id
    }

    pub(in crate::engine) fn reached(&self) -> Option<Zone> {
        self.reached
    }

    pub(in crate::engine) fn players(&self) -> &[PlayerId] {
        &self.result.players
    }

    pub(super) fn result(&self) -> &StepResult {
        &self.result
    }

    /// CR 614.6: the objects taken; one the creator's move put into another
    /// zone than the one it is looked for in is not among them.
    pub(in crate::engine) fn members(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.placed().map(|(id, _)| id)
    }

    /// Those objects, each with the zone the creator put it into.
    fn placed(&self) -> impl Iterator<Item = (ObjectId, Option<Zone>)> + '_ {
        self.result.objects.iter().flat_map(|member| {
            let stayed = self.reached.is_none() && member.destination.is_none();
            let moved = (member.arrivals())
                .filter(|part| self.reached.is_none_or(|zone| part.destination == zone))
                .map(|part| (part.successor, Some(part.destination)));
            stayed
                .then_some((member.prior, None))
                .into_iter()
                .chain(moved)
        })
    }

    /// CR 608.2h: whether the trigger can still be asked about `object`.
    pub(in crate::engine) fn names(&self, object: ObjectId) -> bool {
        (self.result.objects.iter()).any(|member| member.prior == object)
            || self.members().any(|member| member == object)
    }

    /// The members the trigger still finds, as they are now.
    pub(in crate::engine) fn live<'a>(
        &'a self,
        txn: &'a RulesTxn,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.placed()
            .filter(|(_, put)| {
                self.reached.is_some() || put.is_none_or(|zone| !hidden::hidden_zone(zone))
            })
            .filter_map(|(id, put)| still_there(txn, id, put))
    }

    /// The entry is one that a step before `next_batch` could have left, one
    /// that performs `verb` when the creator's step is known, and each member
    /// is that object, a later one of its card, or gone.
    pub(in crate::engine) fn validate(
        &self,
        txn: &RulesTxn,
        next_batch: u64,
        verb: Option<EvaluatedVerb>,
    ) -> Result<(), String> {
        let verb = verb.unwrap_or(match self.reached {
            Some(_) => EvaluatedVerb::Move,
            None => EvaluatedVerb::CreateTokens,
        });
        txn.validate_result(&self.result, &(0..next_batch), verb)?;
        for facts in (self.result.objects.iter()).filter_map(|member| member.last_known.as_ref()) {
            txn.validate_fact_identity(facts)?;
        }
        for id in self.members() {
            let current = txn.state.rules.objects.get(&id.card);
            if !resolution_triggers::valid_capture_incarnation(txn, id)
                || current.is_some_and(|object| {
                    object.id.incarnation == id.incarnation
                        && self.reached.is_some_and(|zone| object.zone != zone)
                })
            {
                return Err("taken object incarnation invariant".into());
            }
        }
        Ok(())
    }
}

impl RulesTxn {
    /// CR 603.7c: the entry `id` that `entry`, a created trigger, took.
    #[inline]
    pub(in crate::engine) fn taken_by(
        &self,
        entry: &StackInstance,
        id: u32,
    ) -> Result<Option<&Taken>, String> {
        let taken = taken(self, entry)?;
        Ok(taken.iter().find(|taken| taken.id == id))
    }

    /// CR 603.7c: the entry `id` when `frame` performs a trigger that took it.
    #[inline]
    pub(in crate::engine) fn taken_entry(
        &self,
        frame: &Resolving,
        id: u32,
    ) -> Result<Option<&Taken>, String> {
        taken_entry(self, frame, id)
    }

    /// CR 603.7c: what the resolving trigger still finds of all it took.
    #[inline]
    pub(super) fn taken_members(&self) -> Result<Vec<ObjectId>, String> {
        taken_members(self)
    }
}

#[inline]
fn taken_entry<'txn>(
    txn: &'txn RulesTxn,
    frame: &Resolving,
    id: u32,
) -> Result<Option<&'txn Taken>, String> {
    txn.taken_by(txn.entry(frame.stack_id)?, id)
}
#[inline]
fn taken_members(txn: &RulesTxn) -> Result<Vec<ObjectId>, String> {
    let taken = taken(txn, txn.entry(txn.kernel_root()?.stack_id)?)?;
    Ok(taken.iter().flat_map(|taken| taken.live(txn)).collect())
}

/// CR 603.7c: every entry `entry`, a created trigger, took; none for any other
/// invocation.
fn taken<'a>(txn: &'a RulesTxn, entry: &StackInstance) -> Result<&'a [Taken], String> {
    let StackKind::Triggered { ability, .. } = entry.kind else {
        return Ok(&[]);
    };
    let Some(key) = ability.followup() else {
        return Ok(&[]);
    };
    let row = txn.resolution_trigger_row(key);
    Ok(row.ok_or("missing resolution trigger")?.taken())
}
