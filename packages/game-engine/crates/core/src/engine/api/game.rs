//! The game executor, its construction and its read-only accessors.
use crate::engine::*;
use std::sync::atomic::{AtomicU64, Ordering};

pub(in crate::engine) fn next_identity_token() -> u64 {
    use std::cell::Cell;
    const BLOCK: u64 = 65_536;
    static NEXT: AtomicU64 = AtomicU64::new(1);
    thread_local! {
        static LOCAL: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    }
    LOCAL.with(|cell| {
        let (next, end) = cell.get();
        if next < end {
            cell.set((next + 1, end));
            next
        } else {
            let base = NEXT.fetch_add(BLOCK, Ordering::Relaxed);
            cell.set((base + 1, base + BLOCK));
            base
        }
    })
}

/// Full raw snapshot output receipt, returned only after the caller sink flushes.
/// Host metadata only; not a snapshot field, schema or semantic State input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotWriteInfo {
    pub bytes: u64,
    pub snapshot_sha256: String,
    pub state_sha256: String,
}
testkit_fields! {
    pub struct RulesTxn {
        pub(in crate::engine) opening_library_sizes: Seats<u32>,
        // Admitted metadata is immutable for this executor and all staged forks.
        pub(in crate::engine) prepared: Arc<Prepared>,
        // Only the sampled-world builder may install anonymous, public history.
        pub(in crate::engine) sampled_history_origin: Option<u64>,
        // Derived accelerator only, never state: catalog row and owner for
        // each physical card when this executor was built (valid while
        // `state.rules.cards` shares identity with `card_index.cards`).
        pub(in crate::engine) card_index: state::CardIndex,
        pub(in crate::engine) state: State,
        pub(in crate::engine) trace: TraceEvidence,
        pub(in crate::engine) cast_reversals: u32,
        pub(in crate::engine) stream_buffer: Vec<TraceRecord>,
        pub(in crate::engine) executor: u64,
        pub(in crate::engine) state_token: u64,
        // Derived from this committed state's handles and rules. Shared across
        // committed `Game::fork()` calls; reset on any mutation or staged fork.
        pub(in crate::engine) priority_cache: std::sync::OnceLock<Arc<Decision<Rules>>>,
        // Private staging scope: nested event batches share the outer rollback.
        pub(in crate::engine) in_rule_step: bool,
        // Reconstructed from the admitted program and a saved node address.
        // Derived accelerator only, never state: what the last publication read.
        pub(in crate::engine) published: Option<Arc<publish::Published>>,
        // A live host advance opts in. Forks stage only their own events.
        pub(in crate::engine) table_events: Option<Box<publish::table_events::TableEvents>>,
        // Open only while a bounded procedure records what it publishes.
        pub(in crate::engine) actual_journal: Option<Box<ActualJournal>>,
        // Present only on the private CR 614.12 lookahead fork.
        pub(in crate::engine) prospective_entry: Option<battlefield_entry::ProspectiveEntryState>,
        // A proposal is addressed relative to its replayed step. Concessions
        // can commit other batches before that step resumes (CR 800.4a).
        pub(in crate::engine) step_first_batch: Option<u64>,
        // CR 616.1 answers given while a suspended step replays; None
        // otherwise. Every fork of the replaying step reads them.
        pub(in crate::engine) replacement_answers: Option<Arc<[replacement::OrderAnswer]>>,
        // Unanswered request on a failed stage. A fork starts with no request.
        pub(in crate::engine) replacement_request: Option<Box<replacement::OrderRequest>>,
        // Entries whose gift was given, until each applies in the same step.
        pub(in crate::engine) token_payments: crate::engine::tokens::TokenPayments,
        pub(in crate::engine) settled_entries: Vec<events::entry_gift::SettledEntry>,
        // The lineage of the leaf being applied, taken by its occurrence.
        pub(in crate::engine) quantity_log: Vec<replacement::QuantityApplication>,
        // Test-only (debug + testkit): skip the debug complete-projection
        // cross-check on a replaying game whose result is compared against a
        // full state or state digest. Absent from release and non-testkit builds.
        #[cfg(all(debug_assertions, any(test, feature = "testkit")))]
        pub(in crate::engine) skip_projection_check: bool,
    }
}
testkit_fields! {
    pub struct ValidatedResponse {
        pub(in crate::engine) executor: u64,
        pub(in crate::engine) revision: u64,
        pub(in crate::engine) state_token: u64,
        pub(in crate::engine) input: PendingInput,
    }
}
testkit_fields! {
    #[mtg_de::via_value]
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Snapshot {
        pub(in crate::engine) snapshot_version: u32,
        pub(in crate::engine) build_id: String,
        pub(in crate::engine) catalog_digest: String,
        pub(in crate::engine) profile_digest: String,
        pub(in crate::engine) state_sha256: String,
        pub(in crate::engine) state: State,
        pub(in crate::engine) trace: TraceEvidence,
    }
}
#[derive(Serialize)]
pub struct SnapshotRef<'a> {
    pub snapshot_version: u32,
    pub build_id: &'a str,
    pub catalog_digest: &'a str,
    pub profile_digest: &'a str,
    pub state_sha256: &'a str,
    pub state: &'a State,
    pub trace: &'a TraceEvidence,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Advance {
    Draw,
    Finished { winner: PlayerId },
    AwaitingDecision(Decision<Rules>),
    Fault(String),
    Suspended { required_minimum: u64 },
}
impl RulesTxn {
    pub fn new(prepared: Prepared) -> Self {
        Self::new_shared(Arc::new(prepared))
    }

    pub(in crate::engine) fn new_shared(prepared: Arc<Prepared>) -> Self {
        Self::build(prepared).expect("an admitted configuration builds")
    }
    /// The one constructor. A board is admitted by building it, so its
    /// facts can still be wrong here.
    pub(in crate::engine) fn build(prepared: Arc<Prepared>) -> Result<Self, String> {
        let cards: BTreeMap<_, _> = prepared
            .config
            .cards
            .iter()
            .map(|c| {
                (
                    c.id,
                    Card {
                        owner: c.owner,
                        oracle_id: c.oracle_id.clone(),
                    },
                )
            })
            .collect();
        let mut timestamps = TimestampAllocator::default();
        // CR 613.7m: setup timestamps are simultaneous, ordered from seat zero.
        let mut setup_time = None;
        let objects = prepared
            .config
            .cards
            .iter()
            .map(|c| {
                (
                    c.id,
                    Object {
                        choices: vec![],
                        completion_costs: None,
                        exiled_face_down: None,
                        phased_out: None,
                        attached_to: None,
                        attachment_timestamp: None,
                        battlefield_entry_turn: None,
                        battlefield_entry_timestamp: None,
                        // CR 702.30a: setup permanents came under control
                        // before any upkeep.
                        control_upkeeps: (c.zone == Zone::Battlefield).then_some(0),
                        keyword_timestamp: (c.zone == Zone::Battlefield
                            || ability_layers::public_zone(c.zone).is_some()
                                && prepared
                                    .catalog
                                    .definition_by_oracle_id(&c.oracle_id)
                                    .is_some_and(|d| ability_layers::public_grantor(d, c.zone)))
                        .then(|| {
                            *setup_time.get_or_insert_with(|| {
                                timestamps.allocate().expect("initial timestamp")
                            })
                        }),
                        keyword_rank: match c.zone {
                            Zone::Graveyard { owner } => owner.0,
                            _ => c.controller.0,
                        },
                        plus_one_counters: Quantity::zero(),
                        loyalty_counters: if c.zone == Zone::Battlefield {
                            prepared
                                .catalog
                                .definition_by_oracle_id(&c.oracle_id)
                                .and_then(|d| d.characteristics.loyalty.clone())
                                .unwrap_or_default()
                        } else {
                            Quantity::zero()
                        },
                        loyalty_used_turn: None,
                        counters: vec![],
                        marks: Default::default(),
                        suspected_at: None,
                        transforms: 0,
                        exile_permission: None,
                        face_down: None,
                        copy: None,
                        copy_ends: None,
                        merged: Vec::new(),
                        bestowed: false,
                        reconfigured: false,
                        marked_damage: Quantity::zero(),
                        dealt_damage: false,
                        deathtouch_damage: false,
                        entered_with: BTreeSet::new(),
                        attack_ready: c.zone == Zone::Battlefield,
                        id: ObjectId {
                            face: Default::default(),
                            card: c.id,
                            incarnation: 0,
                        },
                        controller: c.controller,
                        default_controller: c.controller,
                        zone: c.zone,
                        tapped: false,
                    },
                )
            })
            .collect();
        let opening_library_sizes = prepared.config.initial_library_sizes();
        let seating = prepared.seating();
        let mut graveyards = seating.seats(|_| Vec::<ObjectId>::new());
        // A scenario's card list supplies the order of its preloaded piles.
        for card in &prepared.config.cards {
            if let Zone::Graveyard { owner } = card.zone {
                graveyards[usize::from(owner.0)].push(ObjectId {
                    card: card.id,
                    incarnation: 0,
                    face: CardFace::Front,
                });
            }
        }
        let state = State {
            rules: RulesState::new(RulesTables {
                retained_auxiliary_charge: 0,
                revision: 0,
                rule_steps: 0,
                room: capacities::ROOMS[0],
                players: (seating.all())
                    .map(|player| Player {
                        marks: Marks::default(),
                        temptations: Quantity::zero(),
                        dungeon: None,
                        completed: Default::default(),
                        counters: BTreeMap::new(),
                        steps: StepCounts::default(),
                        failed_draw: false,
                        speed_rose: None,
                        life: prepared.config.initial_life(player),
                        mana: ManaUnits::new(),
                        status: PlayerStatus::Live,
                        last_known: None,
                    })
                    .collect(),
                objects,
                active: Some(PlayerId(0)),
                turn_owner: PlayerId(0),
                turn: Shared::new(TurnState::new(1, 1, prepared.config.initial_turn_step())),
                history: Shared::default(),
                timestamps,
                priority: PlayerId(0),
                passes: SeatList::new(),
                next_stack_id: 0,
                stack: vec![].into(),
                frames: vec![],
                frame: Frame::Priority,
                pending: None,
                next_batch_id: 0,
                next_event_sequence: 0,
                cold: Shared::new(ColdRules {
                    turn_order: TurnOrder::from_seat(PlayerId(0)),
                    activation_uses: Shared::default(),
                    trigger_uses: Shared::default(),
                    action_uses: Shared::default(),
                    ability_uses: Shared::default(),
                    tokens: Arc::default(),
                    emblems: Vec::new(),
                    typed_fault: None,
                    match_state: prepared
                        .match_start()
                        .map(|(seed, starting_player)| {
                            MatchState::new(
                                seating,
                                seed,
                                starting_player,
                                opening_library_sizes[starting_player.0 as usize],
                            )
                        })
                        .or_else(|| {
                            let seed = prepared.config.initial.seed?;
                            Some(MatchState::scenario(seating, seed))
                        }),
                    effects: vec![].into(),
                    pending_effects: vec![],
                    next_effect_id: 0,
                    next_damage_transaction_id: 0,
                    random_outcomes: vec![],
                    next_random_outcome: 0,
                    votes: vec![],
                    next_vote: 0,
                    pending_triggers: vec![],
                    linked_exile: vec![],
                    linked_returns: vec![],
                    departed_facts: Vec::new(),
                    resolution_triggers: Shared::default(),
                    next_trigger_id: 0,
                    libraries: prepared.config.initial.libraries.clone().into(),
                    graveyards: graveyards.into(),
                    combat: vec![],
                    combat_declared: false,
                    combat_entrants: false,
                    combat_defenders: vec![],
                    assign_as_unblocked: vec![],
                    damage_choices: BTreeMap::new(),
                    defender_damage_choices: BTreeMap::new(),
                    first_strike_participants: BTreeSet::new(),
                    blocking_creatures: BTreeSet::new(),
                    cleanup_repeat: false,
                    simultaneous_losses: false,
                    losing_players: vec![],
                    cards: Arc::new(cards),
                    day_night: None,
                    previous_turn_owner: None,
                    cast_uses: seating.seats(|_| vec![]),
                    commanders: Shared::new(CommanderLedger::new()),
                    commander_returns: BTreeSet::new(),
                    pending_concessions: vec![],
                    detached: BTreeMap::new(),
                    replacement_bodies: vec![],
                    interrupted: vec![],
                }),
            }),
            knowledge: KnowledgeState {
                visibility: seating.seats(|_| visibility::Knowledge::default().into()),
            },
            audit: AuditState {
                external_inputs: Shared::default(),
                journal: Shared::default(),
            },
        };
        let mut game = Self {
            opening_library_sizes,
            card_index: Self::card_index(&prepared, &state.rules.cards),
            prepared,
            sampled_history_origin: None,
            state,
            trace: Self::initial_trace(),
            cast_reversals: 0,
            stream_buffer: Vec::new(),
            executor: next_identity_token(),
            state_token: next_identity_token(),
            priority_cache: std::sync::OnceLock::new(),
            in_rule_step: false,
            table_events: None,
            actual_journal: None,
            prospective_entry: None,
            step_first_batch: None,
            replacement_answers: None,
            replacement_request: None,
            settled_entries: vec![],
            token_payments: Default::default(),
            quantity_log: vec![],
            published: None,
            #[cfg(all(debug_assertions, any(test, feature = "testkit")))]
            skip_projection_check: false,
        };
        if let Some((_, starting)) = game.prepared.match_start() {
            let rules = game.rules_mut();
            rules.active = Some(starting);
            rules.turn_owner = starting;
            rules.turn_order = TurnOrder::from_seat(starting);
            rules.priority = starting;
            rules.frame = Frame::Setup;
        }
        game.initialize_commanders()?;
        if let Some(PreparedMatch::Board(loaded)) = &game.prepared.match_source {
            let loaded = loaded.clone();
            board::load(&mut game, &loaded)?;
            day_night::follow(&mut game)?;
        }
        marks::grant_automatic(&mut game)?;
        game.refresh_visibility()?;
        Ok(game)
    }
    pub fn fork(&self) -> Self {
        Self {
            opening_library_sizes: self.opening_library_sizes,
            prepared: self.prepared.clone(),
            sampled_history_origin: self.sampled_history_origin,
            card_index: self.card_index.clone(),
            state: self.state.clone(),
            trace: self.trace.clone(),
            cast_reversals: self.cast_reversals,
            stream_buffer: Vec::new(),
            executor: next_identity_token(),
            state_token: next_identity_token(),
            priority_cache: std::sync::OnceLock::new(),
            in_rule_step: false,
            published: self.published.clone(),
            table_events: (self.table_events.as_ref())
                .map(|_| Box::new(publish::table_events::TableEvents::new(self.seating()))),
            actual_journal: self.actual_journal.clone(),
            prospective_entry: self.prospective_entry.clone(),
            step_first_batch: self.step_first_batch,
            replacement_answers: self.replacement_answers.clone(),
            replacement_request: None,
            settled_entries: self.settled_entries.clone(),
            token_payments: self.token_payments.clone(),
            quantity_log: vec![],
            #[cfg(all(debug_assertions, any(test, feature = "testkit")))]
            skip_projection_check: self.skip_projection_check,
        }
    }
    /// Trusted host execution boundary; never a player-facing identifier.
    pub fn rule_boundary(&self) -> u64 {
        self.state.rules.rule_steps
    }
    pub fn state_digest(&self) -> Result<String, String> {
        state_digest::state_digest(&self.state)
    }
    pub fn config(&self) -> &ScenarioConfig {
        self.prepared.config()
    }
    /// Borrow the persistent input log without materializing a flat copy.
    /// Use `iter()` for scans and explicitly collect when owned entries are needed.
    pub fn journal(&self) -> &History<AcceptedInput> {
        &self.state.audit.journal
    }
    pub fn object_id(&self, card: CardId) -> Option<ObjectId> {
        self.state.rules.objects.get(&card).map(|o| o.id)
    }
    pub fn zone(&self, object: ObjectId) -> Option<Zone> {
        self.current(object).ok().map(|o| o.zone)
    }
    pub fn mana(&self, player: PlayerId, color: Color) -> Option<Quantity> {
        self.state
            .rules
            .players
            .get(player.0 as usize)
            .map(|p| (p.mana).sum(|kind| kind.rule.is_none() && kind.color == color))
    }
    /// CR 608.2d: whether an instruction of a resolving spell or stack
    /// ability asks the pending question, rather than a mana ability
    /// (CR 605.3b) or a payment.
    pub fn instruction_asks(&self) -> bool {
        matches!(self.state.rules.frame, Frame::Kernel { .. })
    }
    pub fn characteristics(&self, object: ObjectId) -> Result<Characteristics, String> {
        self.characteristics_with_sources(object, None)
    }
    pub(in crate::engine) fn characteristics_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Characteristics, String> {
        if self.current(object)?.exiled_face_down.is_some() {
            return Err("face-down exiled card has no characteristics".into());
        }
        self.derived_characteristics_with_sources(object, sources)
    }
    // Characteristics supply intrinsic behavior; reminder text never supplies
    // runtime code. CR 305.6 / 113.6 / 605.3b, pinned official rules:
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    /// Colors the object's mana ability can produce. In `commander-mana-v1`
    /// this describes production only, not current activatability: a tapped
    /// or summoning-sick source still reports its symbols. Use the mana
    /// window's offered sources to decide what can be activated now.
    pub fn mana_abilities(&self, object: ObjectId) -> Result<Vec<Color>, String> {
        let o = self.current(object)?;
        if !o.present_on_battlefield() {
            return Ok(vec![]);
        }
        let mut colors = self.intrinsic_mana_colors(object)?;
        let mixed = !colors.is_empty();
        if o.zone == Zone::Battlefield {
            for (_, ability) in self.current_mana_abilities(object)? {
                for color in self.mana_colors(o.controller, &ability.production, Some(o.id))? {
                    if !mixed || !colors.contains(&color) {
                        colors.push(color);
                    }
                }
            }
        }
        Ok(colors)
    }
}
#[cfg(any(test, feature = "testkit"))]
impl Game {
    /// Historical scenario drivers now answer the common explicit spending request.
    pub(crate) fn complete_test_mana(&mut self) {
        if let Advance::AwaitingDecision(Decision {
            player,
            id,
            shape:
                Shape::Pay {
                    cost,
                    pool,
                    step: PayStep::Spend { .. },
                    ..
                },
            ..
        }) = self.advance(Budget::unlimited())
        {
            // CR 106.6: mana with a rule pays only what the rest leaves.
            let left = self.payment_pool(player, &cost).ok();
            let mut need = cost;
            let mut funds: Vec<_> = pool.funds().collect();
            let mut tested = vec![Quantity::zero(); funds.len()];
            for (_, fund, amount) in mtg_contracts::mana_spend::pay_parts(&mut need, &mut funds) {
                tested[fund].add(&amount);
            }
            let units = (0u32..)
                .zip(&pool.0)
                .filter_map(|(group, mana)| {
                    let amount = match &left {
                        Some(_) if mana.rule.is_some() => return None,
                        Some(left) => {
                            let mut spent = mana.amount.clone();
                            spent.subtract(&left.get(&mana.color).cloned().unwrap_or_default());
                            spent
                        }
                        None => {
                            let mut spent = tested[group as usize].clone();
                            let rest = &funds[group as usize].amount;
                            spent.add(&spend_toward(&mut need, mana.color, rest));
                            spent
                        }
                    };
                    (amount > Quantity::zero()).then_some(mtg_view::GroupSpend { group, amount })
                })
                .collect();
            let pay = PayAnswer::Spend { units };
            self.respond(player, id, Answer::Pay { pay }).unwrap();
            self.advance(Budget::unlimited());
        }
    }

    /// Finishes the open mana window and pays, first with mana that has a rule
    /// (CR 106.6).
    #[cfg(any(test, feature = "testkit"))]
    pub fn finish_with_ruled_mana(&mut self) {
        for _ in 0..2 {
            let Advance::AwaitingDecision(d) = self.advance(Budget::unlimited()) else {
                panic!("no payment")
            };
            let Shape::Pay {
                cost, pool, step, ..
            } = &d.shape
            else {
                panic!("no payment: {d:?}")
            };
            let pay = match step {
                PayStep::Produce { .. } => PayAnswer::Finish {
                    undo_on_failure: true,
                },
                PayStep::Spend { .. } => pool.spend(cost).expect("enough mana"),
            };
            self.respond(d.player, d.id, Answer::Pay { pay }).unwrap();
        }
        self.advance(Budget::unlimited());
    }
}

/// The part of `have` mana of `color` that `need` still takes, colored
/// symbols first; `need` keeps the rest.
#[cfg(any(test, feature = "testkit"))]
fn spend_toward(need: &mut ManaCost, color: Color, have: &Quantity) -> Quantity {
    let mut used = Quantity::zero();
    while used < *have {
        let Some(i) = need.colored.iter().position(|c| *c == color) else {
            break;
        };
        need.colored.remove(i);
        used.add(&Quantity::from(1));
    }
    let mut generic = have.clone();
    generic.subtract(&used);
    let generic = generic.min(need.generic.clone());
    need.generic.subtract(&generic);
    used.add(&generic);
    used
}
