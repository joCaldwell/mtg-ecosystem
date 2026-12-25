//! CR 502.3, 101.2: the active player determines which of their permanents
//! untap. First they name which of those they may choose not to untap stay
//! tapped; the limits count what is left. Each "can't untap more than N" limit wins over the normal untap,
//! so another permanent stays tapped only when untapping it would break a
//! limit.
//! Under one limit the player picks its whole number at once. Under several
//! they pick one at a time until no further pick fits: every limit is "at
//! most N", so any pick that fits still extends to a full set.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// One limit: the candidates it counts and how many of them may untap.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UntapLimit {
    pub members: Vec<ObjectId>,
    pub maximum: Quantity,
}

/// The untap step's saved choice.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UntapChoice {
    pub player: PlayerId,
    pub question: UntapQuestion,
}

/// CR 502.3: what the active player determines, in this order.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum UntapQuestion {
    /// Which of the permanents "you may choose not to untap" stay tapped.
    Stay { optional: Vec<ObjectId> },
    /// Which permanents untap under the limits.
    Limits(LimitedUntap),
}

/// `untaps` untap whatever is chosen; `candidates` are the active player's
/// permanents some limit counts. `stays` stay tapped by choice.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitedUntap {
    pub stays: Vec<ObjectId>,
    pub untaps: Vec<ObjectId>,
    pub candidates: Vec<ObjectId>,
    pub limits: Vec<UntapLimit>,
    pub chosen: Vec<ObjectId>,
}

impl RulesTxn {
    /// CR 502.3: build the step's set, then untap it or ask what untaps.
    #[inline]
    pub(super) fn begin_untap_step(&mut self) -> Result<(), String> {
        begin_untap_step(self)
    }

    #[inline]
    pub(super) fn untap_step_request(&self) -> Result<Option<Decision<Rules>>, String> {
        untap_step_request(self)
    }

    #[inline]
    pub(super) fn untap_step_answer(&mut self, choice: UntapChoice) -> Result<(), String> {
        untap_step_answer(self, choice)
    }

    #[inline]
    pub(super) fn validate_untap_step_state(&self) -> Result<(), String> {
        validate_untap_step_state(self)
    }
}

fn within(limits: &[UntapLimit], untaps: impl Fn(&ObjectId) -> bool) -> bool {
    limits.iter().all(|limit| {
        Quantity::from(limit.members.iter().filter(|m| untaps(m)).count() as i64) <= limit.maximum
    })
}

/// The limits that decide something once `stays` stay tapped. One that
/// can't bind goes, and so does one implied by another still kept, so equal
/// limits leave the first.
fn kept_limits(
    mut limits: Vec<(ObjectId, UntapLimit)>,
    stays: &[ObjectId],
) -> Vec<(ObjectId, UntapLimit)> {
    for (_, limit) in &mut limits {
        limit.members.retain(|m| !stays.contains(m));
    }
    for i in (0..limits.len()).rev() {
        let limit = &limits[i].1;
        let implied = limits.iter().enumerate().any(|(j, (_, other))| {
            j != i
                && other.maximum <= limit.maximum
                && limit.members.iter().all(|m| other.members.contains(m))
        });
        if implied || within(std::slice::from_ref(limit), |_| true) {
            limits.remove(i);
        }
    }
    limits
}

/// The permanent whose rule alone asks the pending question: the one that
/// may stay tapped, or the one whose limit decides. It isn't saved: the
/// board can't change while the choice waits.
pub(super) fn question_source(txn: &RulesTxn, choice: &UntapChoice) -> Option<ObjectId> {
    match &choice.question {
        UntapQuestion::Stay { optional } => match optional.as_slice() {
            [source] => Some(*source),
            _ => None,
        },
        UntapQuestion::Limits(limited) => {
            let limits = txn.untap_step_set().ok()??.limits;
            match kept_limits(limits, &limited.stays).as_slice() {
                [(source, _)] => Some(*source),
                _ => None,
            }
        }
    }
}

impl LimitedUntap {
    /// How many permanents one answer names. Under a single limit that is
    /// all it lets untap: CR 502.3 leaves none tapped by choice.
    fn count(&self) -> Result<usize, String> {
        match self.limits.as_slice() {
            [limit] => limit.maximum.to_usize().ok_or("untap limit count".into()),
            _ => Ok(1),
        }
    }

    /// The candidates not yet chosen that fit with what is chosen.
    fn allowed(&self) -> Vec<ObjectId> {
        self.candidates
            .iter()
            .copied()
            .filter(|c| {
                !self.chosen.contains(c)
                    && within(&self.limits, |o| o == c || self.chosen.contains(o))
            })
            .collect()
    }

    /// Whether these limits, with what is chosen, still ask something.
    fn valid(&self) -> bool {
        let allowed = self.allowed();
        self.chosen.iter().all(|c| self.candidates.contains(c))
            // One limit asks once.
            && (self.limits.len() != 1 || self.chosen.is_empty())
            && self.limits.iter().all(|l| {
                l.members.iter().all(|m| self.candidates.contains(m))
            })
            && self.stays.iter().all(|s| {
                !self.candidates.contains(s) && !self.untaps.contains(s)
            })
            && within(&self.limits, |o| self.chosen.contains(o))
            && !allowed.is_empty()
            && !within(&self.limits, |o| {
                self.chosen.contains(o) || allowed.contains(o)
            })
    }
}

fn begin_untap_step(txn: &mut RulesTxn) -> Result<(), String> {
    let Some(set) = txn.untap_step_set()? else {
        return commit(txn, vec![]);
    };
    if set.optional.is_empty() {
        return ask_limits(txn, set, vec![]);
    }
    txn.rules_mut().frame = Frame::UntapStep {
        choice: UntapChoice {
            player: set.player,
            question: UntapQuestion::Stay {
                optional: set.optional,
            },
        },
    };
    Ok(())
}

/// CR 101.2: the limits count what the player still untaps.
fn ask_limits(
    txn: &mut RulesTxn,
    set: effects::UntapStepSet,
    stays: Vec<ObjectId>,
) -> Result<(), String> {
    let limits: Vec<_> = (kept_limits(set.limits, &stays).into_iter())
        .map(|(_, limit)| limit)
        .collect();
    let (candidates, untaps) = (set.untaps.into_iter())
        .filter(|o| !stays.contains(o))
        .partition(|o| limits.iter().any(|l| l.members.contains(o)));
    settle(
        txn,
        set.player,
        LimitedUntap {
            stays,
            untaps,
            candidates,
            limits,
            chosen: vec![],
        },
    )
}

/// Untap once no question is left; otherwise ask the next one.
fn settle(txn: &mut RulesTxn, player: PlayerId, choice: LimitedUntap) -> Result<(), String> {
    let allowed = choice.allowed();
    if allowed.is_empty()
        || within(&choice.limits, |o| {
            choice.chosen.contains(o) || allowed.contains(o)
        })
    {
        let set = choice
            .untaps
            .iter()
            .chain(&choice.chosen)
            .chain(&allowed)
            .copied()
            .collect();
        // CR 502.3: told once no question is left, since a player leaving at
        // the limit question starts the step again.
        if !choice.stays.is_empty()
            && let Some(events) = &mut txn.table_events
        {
            events.push(publish::table_events::Beat::KeptTapped(
                player,
                choice.stays,
            ));
        }
        return commit(txn, set);
    }
    txn.rules_mut().frame = Frame::UntapStep {
        choice: UntapChoice {
            player,
            question: UntapQuestion::Limits(choice),
        },
    };
    Ok(())
}

fn commit(txn: &mut RulesTxn, set: Vec<ObjectId>) -> Result<(), String> {
    // CR 502.3-4: simultaneous untap, with no priority in this step.
    if !set.is_empty() {
        txn.commit_batch(
            BatchCause::UntapStep,
            EventGroup::Simultaneous {
                occurrences: set
                    .into_iter()
                    .map(|object| ProposedEvent::Untap { object })
                    .collect(),
            },
        )?;
    }
    // CR 502.3, 611.2a: this was its controller's next untap step, read
    // now, whether or not the permanent was tapped.
    let active = txn.state.rules.active;
    // CR 701.43a: and the next one of the player who exerted it.
    let exerted = |o: &Object| active.is_some_and(|p| o.designations.exerted.contains(&p));
    let cards = txn.state.rules.objects.values();
    let cards: Vec<_> = cards.filter(|o| exerted(o)).map(|o| o.id.card).collect();
    for card in cards {
        if let Some(object) = txn.rules_mut().objects.get_mut(&card) {
            object.designations.exerted.retain(|p| Some(*p) != active);
        }
    }
    let spent: BTreeSet<EffectId> = txn
        .state
        .rules
        .effects
        .iter()
        .filter(|effect| match effect.kind {
            ResolvedEffectKind::UntapSkip {
                next: true,
                of: Some(player),
                ..
            } => Some(player) == active,
            ResolvedEffectKind::UntapSkip {
                target, next: true, ..
            } => txn
                .current(target)
                .is_ok_and(|o| Some(o.controller) == active),
            _ => false,
        })
        .map(|effect| effect.id)
        .collect();
    txn.rules_mut()
        .effects
        .retain(|effect| !spent.contains(&effect.id));
    txn.rules_mut().frame = Frame::Transition;
    Ok(())
}

fn untap_step_request(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    let Frame::UntapStep { choice } = &txn.state.rules.frame else {
        return Ok(None);
    };
    Ok(Some(match &choice.question {
        UntapQuestion::Stay { optional } => txn.pick(
            choice.player,
            Reason::StayTapped,
            (optional.iter())
                .map(|&object| Candidate::Object { object })
                .collect(),
            0,
            optional.len() as u32,
        ),
        UntapQuestion::Limits(limited) => txn.pick_objects(
            choice.player,
            Reason::UntapStep {
                previous: limited.chosen.clone(),
            },
            limited.allowed(),
            limited.count()?,
        ),
    }))
}

fn untap_step_answer(txn: &mut RulesTxn, choice: UntapChoice) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing untap choice")?;
    let picks = input.objects()?;
    let mut limited = match choice.question {
        UntapQuestion::Stay { optional } => {
            if picks.iter().any(|pick| !optional.contains(pick)) {
                return Err("untap choice outside the optional permanents".into());
            }
            let set = txn.untap_step_set()?.ok_or("untap choice without a step")?;
            return ask_limits(txn, set, picks);
        }
        UntapQuestion::Limits(limited) => limited,
    };
    let allowed = limited.allowed();
    if picks.len() != limited.count()? || picks.iter().any(|pick| !allowed.contains(pick)) {
        return Err("untap choice outside the allowed permanents".into());
    }
    limited.chosen.extend(picks);
    if !within(&limited.limits, |o| limited.chosen.contains(o)) {
        return Err("untap choice breaks a limit".into());
    }
    settle(txn, choice.player, limited)
}

fn validate_untap_step_state(txn: &RulesTxn) -> Result<(), String> {
    let Frame::UntapStep { choice } = &txn.state.rules.frame else {
        return Ok(());
    };
    let asked = match &choice.question {
        UntapQuestion::Stay { optional } => {
            !optional.is_empty()
                && (txn.untap_step_set()?).is_some_and(|set| set.optional == *optional)
        }
        UntapQuestion::Limits(limited) => limited.valid(),
    };
    if txn.state.rules.turn.step != TurnStep::Untap
        || txn.state.rules.active != Some(choice.player)
        || !asked
    {
        return Err("snapshot untap-step choice invariant".into());
    }
    Ok(())
}
