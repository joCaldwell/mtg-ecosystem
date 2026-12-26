//! Trusted match driver. Only an acting player's Observation crosses into the encoder.
use mtg_contracts::{Catalog, bulk_catalog::BulkArtifact, format::FormatId};
use mtg_core::*;
use mtg_observe::{
    Row,
    action::{Composer, Step},
};
use mtg_sim::{
    play,
    pods::{QUANTUM, bulk_input},
    policy::{Policy, PolicyMemory},
};
use std::path::Path;

pub struct Source {
    pub observer: mtg_observe::catalog::ObservationCatalog,
    decks: DeckSource,
}
enum DeckSource {
    Profile(&'static MatchProfile, Vec<Seats<Decklist>>),
    Bulk(Box<BulkArtifact>, Vec<Seats<Vec<DynamicDeckEntry>>>),
}
impl Source {
    pub fn load(name: &str, pods: &[String], pin: Option<&str>) -> Result<Self, String> {
        mtg_sim::install_catalog_provider();
        if let Some(p) = match_profile(name) {
            let decks: Vec<Seats<Decklist>> = pods
                .iter()
                .map(|path| {
                    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
                })
                .collect::<Result<_, _>>()?;
            admit_players(p.decks.seating())?;
            for pod in &decks {
                admit_players(pod.seating())?;
            }
            return Ok(Self {
                observer: mtg_observe::catalog::ObservationCatalog::new(p.catalog_arc()),
                decks: DeckSource::Profile(p, decks),
            });
        }
        let artifact = bulk_input::load(
            *build_identity(),
            Path::new(name),
            pin.ok_or("bulk catalog requires manifest_sha256")?,
        )?;
        if pods.is_empty() {
            return Err("bulk catalog requires pod deck files".into());
        }
        let decks = pods
            .iter()
            .map(|p| {
                let pod = bulk_input::read_pod_decks(Path::new(p))?;
                admit_players(pod.decks.seating())?;
                if pod.format != FormatId::of_fixed_profiles() {
                    return Err(format!("the environment does not play {}", pod.format.name));
                }
                Ok(pod.decks)
            })
            .collect::<Result<_, String>>()?;
        Ok(Self {
            observer: mtg_observe::catalog::ObservationCatalog::new(
                artifact.catalog().shared_catalog(),
            ),
            decks: DeckSource::Bulk(Box::new(artifact), decks),
        })
    }
    pub fn catalog(&self) -> &Catalog {
        &self.observer
    }
    fn prepare(&self, seed: u64, index: usize, episode: u64) -> Result<Prepared, String> {
        let seed = play::seed_for(&format!("mtg-env-v1/{seed}/{index}/{episode}"), 0);
        let start = Seating::of(mtg_observe::ROW_PLAYERS)?.nth(usize::from(seed[0]));
        match &self.decks {
            DeckSource::Profile(p, pods) => {
                let mut config =
                    MatchConfig::for_profile(&p.name, seed, start).map_err(|e| e.to_string())?;
                if !pods.is_empty() {
                    config.decks = pods[index % pods.len()].clone();
                }
                Prepared::admit_profile(p, config).map_err(|e| e.to_string())
            }
            DeckSource::Bulk(a, pods) => admit_dynamic_pod(
                a,
                &DynamicMatchConfig {
                    format: FormatId::of_fixed_profiles(),
                    decks: pods[index % pods.len()].clone(),
                    starting_player: start,
                    seed,
                },
            )
            .map(|p| p.prepared)
            .map_err(|e| e.to_string()),
        }
    }
}
/// The row layout has a fixed number of players.
fn admit_players(seating: Seating) -> Result<(), String> {
    let (count, room) = (seating.len(), mtg_observe::ROW_PLAYERS);
    if count == room {
        Ok(())
    } else {
        Err(format!(
            "the environment takes pods of {room} players, not {count}"
        ))
    }
}

#[derive(Clone, Copy)]
pub struct Config {
    pub auto_pay: bool,
    pub baseline: bool,
    pub mask_unfundable: bool,
}

pub(crate) fn auto_payment(
    decision: &Decision<Viewer>,
    mana_window: bool,
    counter_quote: impl FnOnce() -> Result<Option<mtg_contracts::Quantity>, String>,
) -> Result<bool, String> {
    if matches!(decision.reason, Reason::CounterRemovalCost { .. }) {
        return Ok(counter_quote()?.is_some());
    }
    Ok(matches!(decision.shape, Shape::Pay { .. })
        || mana_window
            && matches!(
                decision.reason,
                Reason::ManaAbility { .. } | Reason::ManaColor { .. }
            ))
}
impl Default for Config {
    fn default() -> Self {
        Self {
            auto_pay: true,
            baseline: false,
            mask_unfundable: true,
        }
    }
}

/// Episode outcome classification published in info column 2.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CensorClass {
    /// Natural win/draw, or a still-live episode.
    None = 0,
    /// Pod host work, turn or decision limit.
    WorkLimit = 1,
    /// A typed resource fault from the rules engine.
    EngineCapacity = 2,
    /// A permitted frame cannot fit every row in the tensor layout.
    TensorCapacity = 3,
}
enum Boundary {
    Decision(Box<Row>),
    Terminal {
        reward: [i32; mtg_observe::ROW_PLAYERS],
        censor: CensorClass,
    },
}

pub struct Lane {
    pub game: Game,
    pub observation: Option<Observation>,
    prefix: Vec<usize>,
    memory: PolicyMemory,
    seed: u64,
    index: usize,
    episode: u64,
    work: usize,
    queries: usize,
    decisions: i32,
    pub illegal: i32,
}
impl Lane {
    pub fn new(source: &Source, seed: u64, index: usize, episode: u64) -> Result<Self, String> {
        let game = Game::with_trace(source.prepare(seed, index, episode)?, TraceMode::Off);
        Ok(Self {
            game,
            seed,
            index,
            episode,
            prefix: vec![],
            observation: None,
            memory: Default::default(),
            work: 0,
            queries: 0,
            decisions: 0,
            illegal: 0,
        })
    }
    fn submit(&mut self, o: &Observation, answer: Answer) -> Result<(), String> {
        let d = o.decision.as_ref().ok_or("missing decision")?;
        let query = play::complete(
            &self.game,
            || {
                self.game.check_player_response(
                    d.player,
                    d.id.clone(),
                    answer,
                    Budget::new(QUANTUM),
                )
            },
            QUANTUM,
            &mut self.work,
            &mut self.queries,
        )?;
        let QueryValue::Validated(receipt) = query else {
            return Err("wrong validation receipt".into());
        };
        self.game.submit(receipt)?;
        self.decisions += 1;
        Ok(())
    }
    pub fn run(
        &mut self,
        source: &Source,
        config: Config,
        action: Option<usize>,
    ) -> Result<Row, String> {
        if let Some(a) = action {
            self.prefix.push(a);
        }
        match self.until_decision(&source.observer, config)? {
            Boundary::Decision(row) => Ok(*row),
            Boundary::Terminal { reward, censor } => {
                let mut info = [0; 8];
                info[..4].copy_from_slice(&[
                    self.illegal,
                    self.game.cast_reversals().min(i32::MAX as u32) as i32,
                    censor as i32,
                    self.decisions,
                ]);
                *self = Self::new(
                    source,
                    self.seed,
                    self.index,
                    self.episode.checked_add(1).ok_or("episode overflow")?,
                )?;
                let Boundary::Decision(mut row) = self.until_decision(&source.observer, config)?
                else {
                    return Err("reset terminated before yielding a decision".into());
                };
                row.done = 1;
                row.reward = reward;
                row.info = info;
                Ok(*row)
            }
        }
    }
    fn until_decision(
        &mut self,
        c: &mtg_observe::catalog::ObservationCatalog,
        config: Config,
    ) -> Result<Boundary, String> {
        loop {
            if let Some(o) = self.observation.take() {
                let d = o.decision.as_ref().ok_or("missing decision")?;
                if !mtg_observe::fits_layout(&o.view, d) {
                    return Ok(Boundary::Terminal {
                        reward: [0; mtg_observe::ROW_PLAYERS],
                        censor: CensorClass::TensorCapacity,
                    });
                }
                let auto = (config.baseline && d.player.0 != 0)
                    || (config.auto_pay
                        && auto_payment(
                            d,
                            !o.view.stack.is_empty() && !self.game.instruction_asks(),
                            || self.game.quote_mana_counter_removal(d.player),
                        )?);
                let answer = if auto {
                    self.memory
                        .choose_with_game(c, Policy::Develop, &o, &self.game)?
                } else {
                    match Composer::compose(
                        d,
                        &self.prefix,
                        mtg_observe::number_bound(c, &o).as_ref(),
                    )? {
                        Step::Choose(choices) => {
                            let mut row = mtg_observe::encode(
                                c,
                                &o,
                                self.prefix.len(),
                                &choices,
                                config.mask_unfundable,
                            )?;
                            row.info[..4].copy_from_slice(&[
                                self.illegal,
                                self.game.cast_reversals().min(i32::MAX as u32) as i32,
                                0,
                                self.decisions,
                            ]);
                            self.observation = Some(o);
                            return Ok(Boundary::Decision(Box::new(row)));
                        }
                        Step::Answer(a) => a,
                    }
                };
                if !auto && matches!(d.reason, Reason::Priority) {
                    self.memory.external_priority(&o.view);
                }
                self.submit(&o, answer)?;
                self.prefix.clear();
            }
            self.work += 1;
            let next = self.game.advance(Budget::new(QUANTUM));
            let mut reward = [0; mtg_observe::ROW_PLAYERS];
            let censor = match next {
                Advance::AwaitingDecision(ref d)
                    if self.work < play::WORK_LIMIT
                        && self.decisions < play::DECISION_LIMIT as i32
                        && self.game.turn().number <= play::TURN_LIMIT =>
                {
                    self.observation = Some(play::observe(
                        &self.game,
                        d.player,
                        QUANTUM,
                        &mut self.work,
                        &mut self.queries,
                    )?);
                    continue;
                }
                Advance::AwaitingDecision(_) => CensorClass::WorkLimit,
                Advance::Suspended { .. } if self.work < play::WORK_LIMIT => continue,
                Advance::Suspended { .. } => CensorClass::WorkLimit,
                Advance::Finished { winner } => {
                    reward.fill(-1);
                    reward[winner.0 as usize] = 1;
                    CensorClass::None
                }
                Advance::Draw => CensorClass::None,
                Advance::Fault(_) if self.game.typed_fault().is_some() => {
                    CensorClass::EngineCapacity
                }
                Advance::Fault(e) => return Err(e),
            };
            return Ok(Boundary::Terminal { reward, censor });
        }
    }
}
