//! Composable game queries, action drivers, and turn/combat stepping for white-box tests.
use super::*;
use mtg_contracts::kir::CounterKind;
use std::collections::BTreeMap;

/// Return `base` offset by `delta` without mutating `base`.
pub fn plus(base: &Quantity, delta: i64) -> Quantity {
    let mut value = base.clone();
    value.add(&Quantity::from(delta));
    value
}

/// Answer routine priority, combat, trigger-ordering, and discard decisions with defaults.
pub fn default_answer(decision: &Decision<Rules>) -> Answer {
    match decision.reason {
        Reason::Priority => decision.pass(),
        Reason::Attackers => decision.attack(vec![]),
        Reason::Blockers => decision.block(vec![]),
        Reason::OrderTriggers => Answer::Order {
            order: (0..u32::try_from(decision.candidates.len()).unwrap()).collect(),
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
    /// Non-zero unrestricted mana currently in `seat`'s mana pool.
    pub fn mana_pool(&self, seat: u8) -> BTreeMap<Color, Quantity> {
        let pool = &self.state.rules.players[usize::from(seat)].mana;
        pool.iter()
            .filter_map(|(c, n)| (*n > Quantity::zero()).then_some((*c, n.clone())))
            .collect()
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
    /// Assert state validity, exact snapshot restoration, and full journal replay recovery.
    #[track_caller]
    pub fn checked_recoverable(&self) {
        assert_restorable(self);
        assert_recoverable(self.into());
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
    /// Request the next decision, assert `(seat, reason)`, and verify restorability.
    #[track_caller]
    pub fn expect_decision(&mut self, seat: u8, reason: Reason<Rules>) -> Decision<Rules> {
        let d = self.req();
        assert_eq!((d.player, &d.reason), (PlayerId(seat), &reason), "{d:?}");
        assert_restorable(self);
        d
    }
    /// Actions offered at the pending `Reason::Priority` decision.
    #[track_caller]
    pub fn priority_actions(&mut self) -> Vec<Action<Rules>> {
        let d = self.req();
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        let pick = |c| match c {
            Candidate::Action { action } => Some(action),
            _ => None,
        };
        d.candidates.into_iter().filter_map(pick).collect()
    }
    /// Answer the pending `Reason::OptionalEffect` decision with Accept or Decline.
    #[track_caller]
    pub fn answer_optional(&mut self, accept: bool) {
        let d = self.req();
        assert_eq!(d.reason, Reason::OptionalEffect, "{d:?}");
        let flag = if accept { Flag::Accept } else { Flag::Decline };
        self.reply(&d, d.pick_one(&Candidate::Flag { flag }).unwrap());
    }
    /// Activate printed ability `index` on `CardId(card)` at priority.
    #[track_caller]
    pub fn activate(&mut self, card: u32, index: u32) {
        let object = self.obj(card);
        let ability = ActivatedAbilityIdentity::Printed { index };
        Driver::action(self, Action::ActivateAbility { object, ability });
    }
    /// Start a fluent cast-and-payment driver for `CardId(card)`.
    pub fn play_spell(&mut self, card: u32) -> ActionDriver<'_> {
        ActionDriver::new(self, Some((card, None)))
    }
    /// Start a fluent activation-and-payment driver for printed ability `index` on `CardId(card)`.
    pub fn play_ability(&mut self, card: u32, index: u32) -> ActionDriver<'_> {
        ActionDriver::new(self, Some((card, Some(index))))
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
    /// Pass priority only (quantum 1) until stack and pending triggers empty, then check restore.
    #[track_caller]
    pub fn settle_stack(&mut self) {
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
    /// Pass priority and empty attacks until the first decision of the next turn.
    #[track_caller]
    pub fn next_turn(&mut self) -> Decision<Rules> {
        let turn = self.state.rules.turn.number;
        for _ in 0..100 {
            let d = self.req();
            if self.state.rules.turn.number > turn {
                return d;
            }
            let answer = match d.reason {
                Reason::Priority => d.pass(),
                Reason::Attackers => d.attack(vec![]),
                ref reason => panic!("unexpected turn boundary {reason:?}"),
            };
            self.reply(&d, answer);
        }
        panic!("next_turn did not reach the next turn within 100 decisions")
    }
    /// Advance to `Reason::Attackers`, submit `attacks`, and advance to `Reason::Blockers`.
    #[track_caller]
    pub fn to_blockers(&mut self, attacks: &[(ObjectId, PlayerId)]) -> Decision<Rules> {
        let d = self.pass_until(|_, d| d.reason == Reason::Attackers);
        self.reply(&d, d.attack(attacks.to_vec()));
        self.pass_until(|_, d| d.reason == Reason::Blockers)
    }
}

/// Composable CR 601.2 / 602.2 cast and activation announcement, payment, and resolution driver.
pub struct ActionDriver<'a> {
    game: &'a mut Game,
    start: Option<(u32, Option<u32>)>,
    x: Option<i64>,
    targets: Vec<TargetEntity>,
    lands: Option<&'a [u32]>,
    quantum: u64,
}

impl<'a> ActionDriver<'a> {
    fn new(game: &'a mut Game, start: Option<(u32, Option<u32>)>) -> Self {
        Self {
            game,
            start,
            x: None,
            targets: Vec::new(),
            lands: None,
            quantum: u64::MAX,
        }
    }
    /// Announce `value` when prompted for `Reason::AnnounceX`.
    pub fn x(mut self, value: i64) -> Self {
        self.x = Some(value);
        self
    }
    /// Submit `targets` when prompted for `Reason::Targets`.
    pub fn targets(mut self, targets: Vec<TargetEntity>) -> Self {
        self.targets = targets;
        self
    }
    /// Target a single permanent/object `object`.
    pub fn target_obj(mut self, object: ObjectId) -> Self {
        self.targets.push(TargetEntity::Object { object });
        self
    }
    /// Target a single player `seat`.
    pub fn target_player(mut self, seat: u8) -> Self {
        self.targets.push(TargetEntity::Player {
            player: PlayerId(seat),
        });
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
        if let Some((card, ability)) = self.start.take() {
            let d = Driver::request(self.game, self.quantum);
            let answer = match ability {
                None => d.cast(CardId(card)),
                Some(index) => d
                    .pick_one(&Candidate::Action {
                        action: Action::ActivateAbility {
                            object: self.game.obj(card),
                            ability: ActivatedAbilityIdentity::Printed { index },
                        },
                    })
                    .unwrap(),
            };
            self.game.reply(&d, answer);
        }
        let (mut paid, mut saw_mana, mut targeted) = (0usize, false, false);
        for _ in 0..64 {
            let r = Driver::request(self.game, self.quantum);
            let response = match (&r.reason, &r.shape) {
                (Reason::Priority, _) => {
                    assert!(self.x.is_none(), "configured .x(...) was never requested");
                    assert!(self.targets.is_empty() || targeted, "targets not requested");
                    assert!(
                        self.lands.is_none_or(|l| saw_mana && paid == l.len()),
                        "unpaid"
                    );
                    return;
                }
                (Reason::AnnounceX, _) => Answer::Number {
                    value: self.x.take().expect("AnnounceX without .x(...)").into(),
                },
                (Reason::Targets { .. }, _) => {
                    targeted = true;
                    r.entity_targets(self.targets.clone())
                }
                (Reason::Mana { .. }, Shape::Pay { cost, .. }) => {
                    saw_mana = true;
                    self.mana_step(&r, cost, &mut paid)
                }
                (Reason::SpendMana { .. }, Shape::Pay { cost, pool, .. }) => {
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
                (Reason::OrderTriggers, _) => {
                    assert_restorable(self.game);
                    default_answer(&r)
                }
                _ => panic!("unexpected decision in ActionDriver: {r:?}"),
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
            return match lands.get(*paid) {
                Some(&id) => {
                    *paid += 1;
                    r.activate_mana(self.game.obj(id))
                }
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
