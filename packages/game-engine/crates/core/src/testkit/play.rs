//! Composable game queries, action drivers, and turn/combat stepping for white-box tests.
use super::*;
use mtg_contracts::kir::CounterKind;

/// `(from, to, previous is set, successor is set, oracle_id)` of a `Moved`.
pub type Move = (Zone, Zone, bool, bool, Option<String>);
/// One published `Revealed` table event: `(player, from, cards, source, looked)`.
pub type Reveal = (PlayerId, Zone, Vec<String>, Option<ObjectHandle>, bool);

/// Return `base` offset by `delta` without mutating `base`.
pub fn plus(base: &Quantity, delta: i64) -> Quantity {
    let mut value = base.clone();
    value.add(&Quantity::from(delta));
    value
}

/// Answer routine priority, combat, discard and trigger-order decisions with defaults.
pub fn default_answer(decision: &Decision<Rules>) -> Answer {
    match decision.reason {
        Reason::Priority => decision.pass(),
        Reason::Attackers => decision.attack(vec![]),
        Reason::Blockers => decision.block(vec![]),
        Reason::OrderTriggers => Answer::Order {
            order: (0..decision.candidates.len() as u32).collect(),
        },
        Reason::Discard => {
            let n = decision.required_count();
            decision.pick_objects(decision.objects_offered().into_iter().take(n).collect())
        }
        _ => panic!("unexpected decision {decision:?}"),
    }
}

impl Game {
    /// Current `ObjectId` for `CardId(card)`.
    #[track_caller]
    pub fn obj(&self, card: u32) -> ObjectId {
        Driver::object(self, card)
    }
    /// Current zone of `CardId(card)`.
    pub fn card_zone(&self, card: u32) -> Option<Zone> {
        self.zone(self.obj(card))
    }
    /// Current life total of `seat`.
    pub fn life(&self, seat: u8) -> Quantity {
        self.state.rules.players[usize::from(seat)].life.clone()
    }
    /// Sorted `ObjectId`s currently in `seat`'s hand.
    pub fn hand_cards(&self, seat: u8) -> Vec<ObjectId> {
        let want = Zone::Hand {
            owner: PlayerId(seat),
        };
        let objs = &self.state.rules.objects;
        let mut ids: Vec<_> = objs
            .values()
            .filter(|o| o.zone == want)
            .map(|o| o.id)
            .collect();
        ids.sort();
        ids
    }
    /// Derived `(power, toughness)` of `object`.
    #[track_caller]
    pub fn pt(&self, object: ObjectId) -> (Quantity, Quantity) {
        let c = self.characteristics(object).unwrap();
        (c.power.unwrap(), c.toughness.unwrap())
    }
    /// Current count of `kind` counters on `object`.
    #[track_caller]
    pub fn counters(&self, object: ObjectId, kind: CounterKind) -> Quantity {
        self.current(object).unwrap().counter_count(&kind)
    }
    /// Sorted battlefield token `ObjectId`s controlled by `seat`, optionally filtered by name.
    pub fn tokens(&self, seat: u8, name: Option<&str>) -> Vec<ObjectId> {
        let r = &self.state.rules;
        let keep = |o: &&Object| {
            o.zone == Zone::Battlefield
                && o.controller == PlayerId(seat)
                && r.tokens.contains_key(&o.id.card)
                && name.is_none_or(|w| self.copiable_definition(o.id).is_ok_and(|d| d.name == w))
        };
        let mut ids: Vec<_> = r.objects.values().filter(keep).map(|o| o.id).collect();
        ids.sort();
        ids
    }
    /// Permitted `Observation` for `seat` with unlimited query budget.
    #[track_caller]
    pub fn observe_seat(&self, seat: u8) -> Observation {
        match self.observe(PlayerId(seat), Budget::unlimited()) {
            QueryResult::Complete(QueryValue::Observation(seen)) => seen,
            _ => panic!("missing observation for seat {seat}"),
        }
    }
    /// Assert state validity and exact snapshot restoration (`assert_restorable`),
    /// proving that the recorded inputs rebuild the exact state and trace and
    /// re-encode to the same bytes. Under `MTG_RECOVERY=full`
    /// (`npm run check:engine:slow`), also runs `assert_recoverable` (the full
    /// trace-mode and step-budget matrix); per PR, the `recovery` corpus owns
    /// trace-mode and step-budget invariance.
    #[track_caller]
    pub fn checked_recoverable(&self) {
        assert_restorable(self);
        if driver::full_recovery() {
            assert_recoverable(self.into());
        }
    }
    /// Advance to the next pending decision with unlimited budget.
    #[track_caller]
    pub fn req(&mut self) -> Decision<Rules> {
        Driver::request(self, u64::MAX)
    }
    /// Submit `answer` to `decision` and unwrap acceptance.
    #[track_caller]
    pub fn reply(&mut self, decision: &Decision<Rules>, answer: Answer) {
        self.respond(decision.player, decision.id, answer).unwrap();
    }
    /// Advance to the next decision, keeping each seat's published `Revealed`
    /// table events as `(player, from, cards, source, looked)`.
    pub fn advance_reveals(&mut self) -> [Vec<Reveal>; 4] {
        let (_, events) = self.advance_with_table_events(Budget::unlimited());
        events.map(|seat| {
            seat.into_iter()
                .filter_map(|event| match event {
                    VisibleTableEvent::Revealed {
                        player,
                        from,
                        cards,
                        source,
                        looked,
                    } => Some((player, from, cards, source, looked)),
                    _ => None,
                })
                .collect()
        })
    }
    /// Each seat's published `Moved` table events from `script`.
    pub fn capture_moves(&mut self, script: impl FnOnce(&mut Self)) -> [Vec<Move>; 4] {
        self.capture_table_events(script).map(|seat| {
            seat.into_iter()
                .filter_map(|event| match event {
                    VisibleTableEvent::Moved {
                        from,
                        to,
                        previous,
                        successor,
                        oracle_id,
                        ..
                    } => Some((from, to, previous.is_some(), successor.is_some(), oracle_id)),
                    _ => None,
                })
                .collect()
        })
    }
    /// Request the next decision, assert `(seat, reason)`, and verify restorability.
    #[track_caller]
    pub fn expect_decision(&mut self, seat: u8, reason: Reason<Rules>) -> Decision<Rules> {
        let d = self.req();
        assert_eq!((d.player, &d.reason), (PlayerId(seat), &reason), "{d:?}");
        assert_restorable(self);
        d
    }
    /// Answer the pending `Reason::OptionalEffect` decision with Accept or Decline.
    #[track_caller]
    pub fn answer_optional(&mut self, accept: bool) {
        let d = self.req();
        assert_eq!(d.reason, Reason::OptionalEffect, "{d:?}");
        let flag = if accept { Flag::Accept } else { Flag::Decline };
        self.reply(&d, d.pick_one(&Candidate::Flag { flag }).unwrap());
    }
    /// Start a fluent cast-and-payment driver for `CardId(card)`.
    pub fn play_spell(&mut self, card: u32) -> ActionDriver<'_> {
        ActionDriver::new(self, Some(card))
    }
    /// Finish targets, mana payment, and optional resolution for an already-announced action.
    pub fn finish_pay(&mut self) -> ActionDriver<'_> {
        ActionDriver::new(self, None)
    }
    /// Answer routine decisions with defaults until `stop(game, decision)` returns true.
    #[track_caller]
    pub fn pass_until(
        &mut self,
        mut stop: impl FnMut(&Game, &Decision<Rules>) -> bool,
    ) -> Decision<Rules> {
        for _ in 0..256 {
            let d = self.req();
            if stop(self, &d) {
                return d;
            }
            self.reply(&d, default_answer(&d));
        }
        panic!("pass_until did not reach stop condition within 256 decisions")
    }
    /// Pass priority with a one-unit advance budget until the next non-priority decision.
    #[track_caller]
    pub fn next_choice(&mut self) -> Decision<Rules> {
        for _ in 0..64 {
            let d = Driver::request(self, 1);
            if d.reason != Reason::Priority {
                return d;
            }
            self.reply(&d, d.pass());
        }
        panic!("no non-priority decision within 64 priority passes")
    }
    #[track_caller]
    fn resolve_quantum(&mut self, q: u64, mut f: impl FnMut(&Game, &Decision<Rules>) -> Answer) {
        for _ in 0..64 {
            let d = Driver::request(self, q);
            let r = &self.state.rules;
            if d.reason == Reason::Priority && r.stack.is_empty() && r.pending_triggers.is_empty() {
                return;
            }
            let reply = if d.reason == Reason::Priority {
                d.pass()
            } else {
                assert_restorable(self);
                f(self, &d)
            };
            self.reply(&d, reply);
        }
        panic!("stack did not resolve within 64 decisions")
    }
    #[track_caller]
    fn settle_stack(&mut self) {
        self.resolve_quantum(1, |_, d| panic!("expected Priority, got {d:?}"));
        assert_restorable(self);
    }
    /// Settle priority-only stack and prove journal replay recovery.
    #[track_caller]
    pub fn settle_and_recover(&mut self) {
        self.settle_stack();
        assert_recoverable((&*self).into());
    }
    /// Resolve the stack, passing priority and answering non-priority decisions via `answer`.
    #[track_caller]
    pub fn resolve_with(&mut self, answer: impl FnMut(&Game, &Decision<Rules>) -> Answer) {
        self.resolve_quantum(u64::MAX, answer);
    }
}

/// Composable CR 601.2 / 602.2 cast and activation announcement, payment, and resolution driver.
pub struct ActionDriver<'a> {
    game: &'a mut Game,
    start: Option<u32>,
    targets: Vec<TargetEntity>,
    lands: Option<&'a [u32]>,
    quantum: u64,
}

impl<'a> ActionDriver<'a> {
    fn new(game: &'a mut Game, start: Option<u32>) -> Self {
        Self {
            game,
            start,
            targets: Vec::new(),
            lands: None,
            quantum: u64::MAX,
        }
    }
    /// Submit `targets` when prompted for `Reason::Targets`.
    pub fn targets(mut self, targets: Vec<TargetEntity>) -> Self {
        self.targets = targets;
        self
    }
    /// Pay mana by activating these exact land `CardId`s instead of auto-tapping.
    pub fn pay(mut self, lands: &'a [u32]) -> Self {
        self.lands = Some(lands);
        self
    }
    /// Override the advance budget quantum used at each step.
    pub fn quantum(mut self, quantum: u64) -> Self {
        self.quantum = quantum;
        self
    }
    /// Drive announcement, targeting, and mana payment until `Reason::Priority`.
    #[track_caller]
    pub fn to_priority(mut self) {
        self.drive_to_priority();
    }
    /// Drive announcement, payment, and priority-only passes until the stack is empty.
    #[track_caller]
    pub fn resolve(mut self) {
        self.drive_to_priority();
        self.game
            .resolve_quantum(self.quantum, |_, d| panic!("expected Priority, got {d:?}"));
    }
    /// Resolve to an empty stack and check snapshot restorability and replay recovery.
    #[track_caller]
    pub fn resolve_checked(mut self) {
        self.drive_to_priority();
        self.game
            .resolve_quantum(self.quantum, |_, d| panic!("expected Priority, got {d:?}"));
        self.game.checked_recoverable();
    }

    #[track_caller]
    fn drive_to_priority(&mut self) {
        if let Some(card) = self.start.take() {
            let d = Driver::request(self.game, self.quantum);
            let answer = d.cast(CardId(card));
            self.game.reply(&d, answer);
        }
        let (mut stage, mut paid, mut targeted) = (0u8, 0usize, false);
        for _ in 0..64 {
            let r = Driver::request(self.game, self.quantum);
            let response = match (&r.reason, &r.shape) {
                (Reason::Priority, _) => {
                    assert!(self.targets.is_empty() || targeted, "targets not requested");
                    // A {0} cost has no mana window to finish.
                    assert!(
                        self.lands
                            .is_none_or(|l| paid == l.len() + 1 || paid + l.len() == 0),
                        "unpaid"
                    );
                    return;
                }
                (Reason::Targets { .. }, _) if stage <= 1 => {
                    stage = 2;
                    targeted = true;
                    r.entity_targets(self.targets.clone())
                }
                (Reason::Mana { .. }, Shape::Pay { cost, .. }) if stage <= 3 => {
                    assert!(self.targets.is_empty() || targeted, "Mana before targets");
                    stage = 3;
                    self.mana_step(&r, cost, &mut paid)
                }
                (Reason::SpendMana { .. }, Shape::Pay { cost, pool, .. }) if stage <= 4 => {
                    stage = 4;
                    let rem = self.game.payment_pool(r.player, cost).unwrap();
                    let spend = |(c, a): (&Color, &Quantity)| {
                        let mut s = a.clone();
                        s.subtract(&rem.get(c).cloned().unwrap_or_default());
                        (s > Quantity::zero()).then_some((*c, s))
                    };
                    let unrestricted = pool.unrestricted.iter().filter_map(spend).collect();
                    Answer::Pay {
                        pay: PayAnswer::Spend { unrestricted },
                    }
                }
                (Reason::OrderTriggers, _) if stage <= 5 => {
                    stage = 5;
                    assert_restorable(self.game);
                    Answer::Order {
                        order: (0..u32::try_from(r.candidates.len()).unwrap()).collect(),
                    }
                }
                _ => panic!("unexpected decision in ActionDriver (stage {stage}): {r:?}"),
            };
            self.game.reply(&r, response);
        }
        panic!("ActionDriver did not reach priority within 64 decisions")
    }

    fn mana_step(&self, r: &Decision<Rules>, cost: &ManaCost, paid: &mut usize) -> Answer {
        let finish = |u| Answer::Pay {
            pay: PayAnswer::Finish { undo_on_failure: u },
        };
        if let Some(lands) = self.lands {
            let step = *paid;
            *paid += 1;
            return match lands.get(step) {
                Some(&id) => r.activate_mana(self.game.obj(id)),
                None => finish(true),
            };
        }
        if self.game.payment_pool(r.player, cost).is_ok() {
            return finish(false);
        }
        let is_land = |o| {
            self.game
                .characteristics(o)
                .is_ok_and(|c| c.kind == CardKind::Land)
        };
        let land = r
            .candidates
            .iter()
            .filter_map(|c| match c {
                Candidate::Action {
                    action: Action::ActivateMana { object },
                } if is_land(*object) => Some(*object),
                _ => None,
            })
            .min_by_key(|id| id.card)
            .expect("no untapped land available to auto-pay");
        r.activate_mana(land)
    }
}
