//! Policies choose a response from the acting seat's permitted observation.
use mtg_contracts::{CardKind, Catalog, Color, ManaCost, Quantity};
use mtg_core::{
    Action, Answer, Candidate, Decision, FaceUpRoute, Flag, JointRule, ObjectHandle, Observation,
    PayAnswer, PayStep, PlayerId, PlayerTargetEntity, Reason, ReplacementOption, Shape, TurnStep,
    Viewer, Zone,
};
use serde::{Deserialize, Serialize};
mod entry_choice;
mod generic_policy;
use crate::mana_spend::payment;
pub(crate) use mana_policy::available_tap;
use mtg_core::mana_advice as mana_policy;

/// CR 702.26b: a phased-out permanent is treated as though it doesn't
/// exist, so only a battlefield object that is phased in is in play.
pub(crate) fn in_play(object: &mtg_core::VisibleObject) -> bool {
    object.zone == Zone::Battlefield && !object.phased_out
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    Develop,
    DrawOnly,
}
pub fn can_fund(
    catalog: &Catalog,
    view: &mtg_core::PermittedView,
    cost: ManaCost,
    symbols: &[mtg_contracts::ColorHybridSymbol],
) -> bool {
    mana_policy::hybrid_plan(catalog, view, cost, symbols).is_some()
}

// Reserve every possible convoker while planning real mana. A land creature
// may otherwise be planned both as a mana source and as a convoker.
fn tap_payment_plan<'a>(
    view: &'a mtg_core::PermittedView,
    cost: &ManaCost,
    kind: CardKind,
) -> (ManaCost, Vec<&'a ObjectHandle>) {
    let permanents: Vec<_> = view
        .objects
        .iter()
        .filter(|object| {
            in_play(object)
                && object.controller == view.viewer
                && !object.tapped
                && object
                    .characteristics
                    .as_ref()
                    .is_some_and(|c| c.has_type(kind))
        })
        .collect();
    let mut due = cost.clone();
    if permanents.is_empty() {
        return (due, vec![]);
    }
    let colors: std::collections::BTreeSet<_> = cost
        .colored
        .iter()
        .copied()
        .filter(|&c| kind == CardKind::Creature && c != Color::C)
        .collect();
    let mut slots: Vec<_> = colors
        .iter()
        .map(|color| {
            let allowed: Vec<_> = permanents
                .iter()
                .enumerate()
                .filter(|(_, o)| {
                    o.characteristics
                        .as_ref()
                        .is_some_and(|c| c.colors.contains(color))
                })
                .map(|(i, _)| i as u32)
                .collect();
            mtg_core::Slot {
                role: mtg_core::SlotRole::Choice,
                subject: None,
                min: 0,
                max: (cost.colored.iter().filter(|c| *c == color).count() as u32)
                    .min(allowed.len() as u32),
                allowed,
                repeat: false,
            }
        })
        .collect();
    slots.push(mtg_core::Slot {
        role: mtg_core::SlotRole::Choice,
        subject: None,
        min: 0,
        max: (permanents.len() as u32).min(cost.generic.to_u32().unwrap_or(u32::MAX)),
        allowed: (0..permanents.len() as u32).collect(),
        repeat: false,
    });
    let mut picked = mtg_core::distinct_payment_choices(&slots, 0, permanents.len() as u32)
        .expect("convoke planning permits no picks");
    let generic = picked.pop().unwrap_or_default().len();
    due.generic.subtract(&Quantity::from(generic as i64));
    for (color, picks) in colors.into_iter().zip(picked) {
        for _ in picks {
            let index = due
                .colored
                .iter()
                .position(|symbol| *symbol == color)
                .expect("convoke slot is capped by printed symbols");
            due.colored.remove(index);
        }
    }
    (
        due,
        permanents
            .into_iter()
            .map(|object| &object.handle)
            .collect(),
    )
}

/// How many mana symbols a cost holds, generic included.
fn symbols(cost: &ManaCost) -> Quantity {
    let mut count = cost.generic.clone();
    count.add(&(cost.colored.len() as i64).into());
    count
}

fn delve_mana_due(
    mut cost: ManaCost,
    view: &mtg_core::PermittedView,
    casting_card: Option<&ObjectHandle>,
) -> ManaCost {
    let graveyard = Quantity::from(
        view.objects
            .iter()
            .filter(|object| {
                object.zone == Zone::Graveyard { owner: view.viewer }
                    && casting_card != Some(&object.handle)
            })
            .count() as i64,
    );
    cost.generic.subtract(&cost.generic.clone().min(graveyard));
    cost
}

fn definition<'a>(catalog: &'a Catalog, id: &str) -> Result<&'a mtg_contracts::Definition, String> {
    if id.is_empty() {
        return Err("public definition missing ".into());
    }
    let found = catalog.definition_by_oracle_id(id);
    // Policy tests deliberately exercise catalogs with permuted definitions.
    #[cfg(test)]
    let found = found.or_else(|| catalog.definitions.iter().find(|d| d.oracle_id == id));
    found.ok_or_else(|| format!("public definition missing {id}"))
}
// One distinct card per color. Reassign flexible cards when a later slot
// has no other candidate. The search depth is bounded by the five colors.

#[derive(Default)]
struct FnvHasher(u64);
impl std::hash::Hasher for FnvHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100000001b3);
        }
        self.0 = h;
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}
#[derive(Default, Clone, Copy)]
struct FnvBuildHasher;
impl std::hash::BuildHasher for FnvBuildHasher {
    type Hasher = FnvHasher;
    #[inline]
    fn build_hasher(&self) -> FnvHasher {
        FnvHasher(0xcbf29ce484222325)
    }
}

pub struct Strategy<'a> {
    catalog: &'a Catalog,
    oracle_index:
        Option<std::collections::HashMap<&'a str, &'a mtg_contracts::Definition, FnvBuildHasher>>,
    policy: Policy,
    memory: PolicyMemory,
}
/// Payment choices spanning multiple published decisions in one game.
#[derive(Default)]
pub struct PolicyMemory {
    mulligans: [u8; 4],
    mana_plan: std::collections::VecDeque<mana_policy::PlannedMana>,
    mana_color: Option<Color>,
    mana_bundle: Option<Vec<Color>>,
    mana_ability: Option<mtg_core::ManaAbilityIdentity>,
    mana_tap_other: Option<ObjectHandle>,
    payment: PaymentAttempt,
    planned_x: Option<Quantity>,
    hybrid_choices: Vec<mtg_contracts::HybridPayment>,
    /// CR 601.2b: the optional cost the planned cast announces.
    selected_cast_cost: Option<String>,
    /// The activations the pending priority decision offers, when one is
    /// published; Develop never selects an activation outside them.
    offered_activations: Option<Vec<Action<Viewer>>>,
    /// CR 508.1h, 509.1d: retry a failed declaration without offering to
    /// pay again. Extra combats and the other declaration remain independent.
    taxed_declaration: Option<(u64, usize, TurnStep, PlayerId)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum PaymentAction {
    Cast(String, Zone, mtg_contracts::CardFace),
    /// CR 702.37a: a face-down cast of this card.
    CastFaceDown(ObjectHandle),
    /// CR 702.37e, 701.40b: turning this permanent face up by a permission.
    TurnFaceUp(ObjectHandle, FaceUpRoute),
    Activate(ObjectHandle, usize),
}

#[derive(Default)]
struct PaymentAttempt {
    reserved_energy: Option<Quantity>,
    action: Option<PaymentAction>,
    exclude: Option<ObjectHandle>,
    announced_cost: Option<ManaCost>,
    turn: u64,
    failed: [Vec<PaymentAction>; 4],
    /// CR 734.1: casts chosen from a resolving instruction this turn. The
    /// same one is offered again only once it was reversed.
    resolution_casts: Vec<Action<Viewer>>,
}
impl PaymentAttempt {
    fn next_priority(&mut self, view: &mtg_core::PermittedView) {
        self.action = None;
        self.exclude = None;
        self.reserved_energy = None;
        self.announced_cost = None;
        if self.turn != view.turn.number {
            self.turn = view.turn.number;
            self.failed.iter_mut().for_each(Vec::clear);
            self.resolution_casts.clear();
        }
    }

    /// Whether a resolving instruction's cast has not been tried this turn.
    fn untried(&self, candidate: &Candidate<Viewer>) -> bool {
        !matches!(candidate, Candidate::Action { action } if self.resolution_casts.contains(action))
    }

    fn abandoned(&mut self, player: PlayerId) {
        if let Some(action) = self.action.take() {
            self.failed[usize::from(player.0)].push(action);
        }
    }
}

impl<'a> Strategy<'a> {
    pub fn new(catalog: &'a Catalog, policy: Policy, mulligans: [u8; 4]) -> Self {
        let mut map = std::collections::HashMap::with_capacity_and_hasher(
            catalog.definitions.len(),
            FnvBuildHasher,
        );
        for d in &catalog.definitions {
            map.insert(d.oracle_id.as_str(), d);
        }
        let oracle_index = Some(map);
        Self {
            catalog,
            oracle_index,
            policy,
            memory: PolicyMemory {
                mulligans,
                ..Default::default()
            },
        }
    }

    #[inline]
    pub(super) fn def(&self, id: &str) -> Result<&'a mtg_contracts::Definition, String> {
        if id.is_empty() {
            return Err("public definition missing ".into());
        }
        if let Some(index) = &self.oracle_index {
            return index
                .get(id)
                .copied()
                .ok_or_else(|| format!("public definition missing {id}"));
        }
        definition(self.catalog, id)
    }
}
impl PolicyMemory {
    /// An external agent selected the priority action. Discard plans and
    /// exclusions associated with the previous announcement.
    pub fn external_priority(&mut self, view: &mtg_core::PermittedView) {
        self.payment.next_priority(view);
        self.mana_plan.clear();
        self.mana_color = None;
        self.mana_bundle = None;
        self.mana_ability = None;
        self.mana_tap_other = None;
        self.hybrid_choices.clear();
        self.selected_cast_cost = None;
        self.planned_x = None;
    }

    pub fn choose(
        &mut self,
        catalog: &Catalog,
        policy: Policy,
        observation: &Observation,
    ) -> Result<Answer, String> {
        self.choose_inner(catalog, policy, observation, None)
    }

    pub fn choose_with_game(
        &mut self,
        catalog: &Catalog,
        policy: Policy,
        observation: &Observation,
        game: &mtg_core::Game,
    ) -> Result<Answer, String> {
        self.choose_inner(catalog, policy, observation, Some(game))
    }

    fn choose_inner(
        &mut self,
        catalog: &Catalog,
        policy: Policy,
        observation: &Observation,
        game: Option<&mtg_core::Game>,
    ) -> Result<Answer, String> {
        let mut strategy = Strategy {
            catalog,
            oracle_index: None,
            policy,
            memory: std::mem::take(self),
        };
        let answer = strategy.choose_inner(observation, game);
        *self = strategy.memory;
        answer
    }
}
/// CR 508.1c-d: declare attackers slot by slot, required slots (a minimum
/// or a `Filled` listing) first, keeping every prefix completable to an
/// answer the joint rules admit. A wanted or required slot takes the first
/// defender `keep` accepts; a required slot that can't stay empty takes the
/// first completable defender even if `keep` refused it.
pub(crate) fn plan_attacks(
    slots: &[mtg_core::Slot],
    rules: &[JointRule],
    wants: impl Fn(usize) -> bool,
    defenders: impl Fn(usize) -> Vec<u32>,
    mut keep: impl FnMut(&[Vec<u32>]) -> bool,
) -> Vec<Vec<u32>> {
    let required = |n: usize| {
        slots[n].min > 0
            || rules.iter().any(
                |r| matches!(r, JointRule::Filled { slots, .. } if slots.contains(&(n as u32)))
                    || matches!(r,JointRule::Maximize{edges,..} if edges.iter().any(|e| e.slot as usize==n && e.weight>0)),
            )
    };
    let mut picks = vec![vec![]; slots.len()];
    // A decided slot is closed to the completion search.
    let mut open = slots.to_vec();
    let mut order: Vec<_> = (0..slots.len()).collect();
    order.sort_by_key(|n| !required(*n));
    for n in order {
        let (min, max) = (open[n].min, open[n].max);
        let mut fallback = None;
        if required(n) || wants(n) {
            for defender in defenders(n) {
                if !mtg_core::pick_permits(rules, &open[n], &picks, n, defender) {
                    continue;
                }
                picks[n] = vec![defender];
                (open[n].min, open[n].max) = (1, 1);
                if mtg_core::pick_feasible(&open, rules, &mut picks, 0) {
                    fallback.get_or_insert(defender);
                    if keep(&picks) {
                        break;
                    }
                }
                picks[n].clear();
                (open[n].min, open[n].max) = (min, max);
            }
        }
        if picks[n].is_empty() {
            (open[n].min, open[n].max) = (0, 0);
            if !mtg_core::pick_feasible(&open, rules, &mut picks, 0)
                && let Some(defender) = fallback
            {
                picks[n] = vec![defender];
                (open[n].min, open[n].max) = (1, 1);
            }
        }
    }
    picks
}
pub(crate) fn payment_source(d: &Decision<Viewer>, object: ObjectHandle) -> Result<Answer, String> {
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object },
        })
        .ok_or("payment source not offered")?;
    Ok(Answer::Pay {
        pay: PayAnswer::activate(source),
    })
}
pub(crate) fn flag(d: &Decision<Viewer>, flag: Flag) -> Result<Answer, String> {
    d.pick_one(&Candidate::Flag { flag })
}

impl Strategy<'_> {
    pub fn choose(&mut self, o: &Observation) -> Result<Answer, String> {
        self.choose_inner(o, None)
    }

    pub fn choose_with_game(
        &mut self,
        o: &Observation,
        game: &mtg_core::Game,
    ) -> Result<Answer, String> {
        self.choose_inner(o, Some(game))
    }

    fn choose_inner(
        &mut self,
        o: &Observation,
        game: Option<&mtg_core::Game>,
    ) -> Result<Answer, String> {
        let v = &o.view;
        let d = o.decision.as_ref().ok_or("missing match decision")?;
        // An acting seat knows its original deck roster.
        let own_deck = || {
            game.into_iter()
                .flat_map(|game| &game.config().cards)
                .filter(|card| card.owner == v.viewer)
                .map(|card| card.oracle_id.as_str())
        };
        let object = |i: u32| match d.candidate(i)? {
            Candidate::Object { object } => Ok(object.clone()),
            _ => Err("expected object".to_owned()),
        };
        let declaration = (
            v.turn.number,
            v.turn.schedule.combats(),
            v.turn.step,
            v.viewer,
        );
        let retry = self.memory.taxed_declaration == Some(declaration);
        let fund_declaration =
            |game: &mtg_core::Game, answer: &Answer, reserved: &[&ObjectHandle]| {
                let quote = game.quote_declaration_cost(v.viewer, answer).ok()?;
                if quote.is_free() {
                    return Some(None);
                }
                if retry {
                    return None;
                }
                // A repeated symbol can appear once per creature. Fund
                // colored choices incrementally instead of enumerating all
                // subsets of a large declaration.
                let fund = |cost: &ManaCost| {
                    mana_policy::plan_with_reservations(self.catalog, v, cost, None, &[], reserved)
                };
                let mut cost = quote.mana;
                let mut plan = fund(&cost)?;
                let mut choices = Vec::new();
                let mut life = Quantity::zero();
                for symbol in quote.hybrid_mana {
                    let (choice, (due, paid)) =
                        mana_policy::first_announcement(v, &[symbol], |choice| {
                            let mut due = cost.clone();
                            choice[0].add_to(&mut due);
                            let paid = fund(&due)?;
                            Some((due, paid))
                        })?;
                    if choice[0] == mtg_contracts::HybridPayment::PayTwoLife {
                        life.add(&2.into());
                        if life > v.players.iter().find(|p| p.player == v.viewer)?.life {
                            return None;
                        }
                    }
                    choices.push(choice[0]);
                    cost = due;
                    plan = paid;
                }
                Some(Some((choices, cost, plan)))
            };
        let mut declaration_plan = None;
        let answer = match (&d.reason, &d.shape) {
            (Reason::Priority, _) => d.pick_one(&Candidate::Action {
                action: self.priority_with_game(o, game)?,
            })?,
            (
                Reason::OpeningHand {
                    mulligans_taken, ..
                },
                _,
            ) => {
                let take = *mulligans_taken < self.memory.mulligans[usize::from(v.viewer.0)]
                    && d.index(&Candidate::Flag {
                        flag: Flag::Mulligan,
                    })
                    .is_some();
                flag(d, if take { Flag::Mulligan } else { Flag::Keep })?
            }
            (Reason::CommanderReturn { .. }, _) => flag(d, Flag::CommandZone)?,
            // Reveal at entry, choose an offered resolution payment object,
            // or cast a card the resolving instruction offers (CR 608.2g).
            // A filtered discard can avoid the larger default discard.
            (Reason::OptionalEffect, Shape::Pick { slots, .. })
                if slots.first().is_some_and(|slot| {
                    slot.allowed.iter().any(|i| {
                        d.candidate(*i).is_ok_and(|candidate| {
                            optional_object(candidate) && self.memory.payment.untried(candidate)
                        })
                    })
                }) =>
            {
                let index = slots[0]
                    .allowed
                    .iter()
                    .copied()
                    .find(|i| {
                        d.candidate(*i).is_ok_and(|candidate| {
                            optional_object(candidate) && self.memory.payment.untried(candidate)
                        })
                    })
                    .ok_or("missing optional object")?;
                let chosen = d.candidate(index)?;
                if let Candidate::Action { action } = chosen {
                    self.memory.payment.resolution_casts.push(action.clone());
                }
                d.pick_one(chosen)?
            }
            (Reason::OptionalEffect, _)
                if d.candidates
                    .iter()
                    .any(|c| matches!(c, Candidate::CostOutcome { .. })) =>
            {
                let payable = game.and_then(|game| {
                    [false, true].into_iter().find_map(|allow_sacrifice| {
                        d.candidates.iter().find_map(|candidate| {
                            let Candidate::CostOutcome { cost, .. } = candidate else {
                                return None;
                            };
                            let [color] = cost.colored[..] else {
                                return None;
                            };
                            let payment = mtg_contracts::HybridPayment::Mana(color);
                            let cost = game
                                .quote_resolution_hybrid_payment(v.viewer, payment)
                                .ok()?;
                            mana_policy::plan_quotes(
                                self.catalog,
                                v,
                                None,
                                &[],
                                &[mana_policy::FundingQuote {
                                    reserved_energy: None,
                                    cost: &cost,
                                    reserved: &[],
                                }],
                                allow_sacrifice,
                            )
                            .map(|plan| (candidate, plan))
                        })
                    })
                });
                if let Some((candidate, plan)) = payable {
                    self.memory.mana_plan = plan;
                    d.pick_one(candidate)?
                } else {
                    flag(d, Flag::Decline)?
                }
            }
            // A reveal with no matching hand card offers Decline alone.
            (Reason::OptionalEffect, _)
                if d.index(&Candidate::Flag { flag: Flag::Accept }).is_none() =>
            {
                flag(d, Flag::Decline)?
            }
            // CR 107.1c: an "up to N" draw takes all or none.
            (Reason::OptionalResolution { .. }, Shape::Number { min, max }) => Answer::Number {
                value: match max {
                    Some(max)
                        if self.optional_effect(
                            v,
                            o.decision_context
                                .as_ref()
                                .and_then(|c| c.instruction.as_ref())
                                .map(|i| i.source_block),
                        ) =>
                    {
                        max.clone()
                    }
                    _ => min.clone(),
                },
            },
            (Reason::OptionalEffect | Reason::OptionalResolution { .. }, _) => flag(
                d,
                if self.optional_effect(
                    v,
                    o.decision_context
                        .as_ref()
                        .and_then(|c| c.instruction.as_ref())
                        .map(|i| i.source_block),
                ) {
                    Flag::Accept
                } else {
                    Flag::Decline
                },
            )?,
            (
                Reason::ChooseValue {
                    kind: mtg_core::ChooseValueKind::CreatureType,
                },
                Shape::Pick { slots, .. },
            ) => {
                let slot = slots.first().ok_or("missing creature type slot")?;
                let pick = entry_choice::pick(self.catalog, v, d, slot, own_deck())
                    .ok_or("no creature type offered")?;
                d.pick_one(d.candidate(pick)?)?
            }
            // CR 105.4: the fewest colours allowed (one), ranked as a
            // linked colour choice is.
            (
                Reason::ChooseValue {
                    kind: mtg_core::ChooseValueKind::Colors,
                },
                Shape::Pick { slots, .. },
            ) => {
                let slot = slots.first().ok_or("missing color slot")?;
                if slot.min != 1 {
                    return Err("color pick of other than at least one".into());
                }
                let pick = entry_choice::pick(self.catalog, v, d, slot, own_deck())
                    .ok_or("no color offered")?;
                d.pick_one(d.candidate(pick)?)?
            }
            // A card type, instruction option (CR 608.2d) or vote (CR
            // 701.38a) the policy cannot yet weigh against the effect: the
            // first offered, so play stays deterministic.
            (
                Reason::ChooseValue {
                    kind:
                        mtg_core::ChooseValueKind::CounterKind
                        | mtg_core::ChooseValueKind::CardType
                        | mtg_core::ChooseValueKind::Instruction
                        | mtg_core::ChooseValueKind::Vote,
                },
                Shape::Pick { .. },
            ) => d.pick_one(d.candidates.first().ok_or("no value offered")?)?,
            (Reason::AttackDestination, _) => {
                let defender = d
                    .candidates
                    .iter()
                    .find(|candidate| matches!(candidate, Candidate::Object { .. }))
                    .or_else(|| d.candidates.first())
                    .ok_or("missing attack destination")?;
                d.pick_one(defender)?
            }
            // CR 616.1: on its own permanent, adding before multiplying
            // gives the most counters; otherwise the first offered applies.
            (Reason::Replacement { .. } | Reason::OrderCosts, Shape::Pick { slots, .. }) => {
                let adds = |index: &u32| {
                    let Ok(Candidate::Replacement {
                        choice: ReplacementOption::Source { object },
                    }) = d.candidate(*index)
                    else {
                        return false;
                    };
                    v.objects
                        .iter()
                        .find(|o| &o.handle == object)
                        .and_then(|o| self.def(o.values_oracle_id()).ok())
                        .is_some_and(|definition| {
                            definition.static_abilities.iter().any(|a| {
                                matches!(
                                    &a.effect,
                                    mtg_contracts::kir::StaticEffect::Rule {
                                        rule: mtg_contracts::kir::StaticRule::Replacement {
                                            replacement: mtg_contracts::kir::Replacement {
                                                change: mtg_contracts::kir::EventChange::Amount {
                                                    change: mtg_contracts::QuantityModification::Add { .. },
                                                },
                                                event: mtg_contracts::kir::ReplacedEvent::DrawCard { .. }
                                                    | mtg_contracts::kir::ReplacedEvent::GainLife { .. }
                                                    | mtg_contracts::kir::ReplacedEvent::PutCounters { .. }
                                                    | mtg_contracts::kir::ReplacedEvent::ProduceMana,
                                                ..
                                            },
                                        },
                                        ..
                                    }
                                )
                            })
                        })
                };
                let slot = slots.first().ok_or("missing replacement order slot")?;
                let pick = entry_choice::pick(self.catalog, v, d, slot, own_deck())
                    .or_else(|| slot.allowed.iter().copied().find(adds))
                    .or_else(|| slot.allowed.first().copied())
                    .ok_or("empty replacement order")?;
                Answer::Pick {
                    picks: vec![vec![pick]],
                }
            }
            // CR 601.2b-c: the announced X stays within the rules bounds
            // that the spell's targets impose.
            // CR 107.3f, 118.12: a resolution payment's X is the most the
            // viewer's mana can pay beyond the rest of its price.
            (Reason::AnnounceX, Shape::Number { min, max }) => {
                let resolution = game
                    .map(|game| game.quote_resolution_x(v.viewer))
                    .transpose()?
                    .flatten();
                let planned = match resolution {
                    Some(base) => Quantity::from(
                        self.mana_upper(v).saturating_sub(
                            base.generic
                                .to_usize()
                                .map_or(usize::MAX, |generic| generic + base.colored.len()),
                        ) as i64,
                    ),
                    None => self
                        .memory
                        .planned_x
                        .take()
                        .or_else(|| {
                            self.top_program(v)
                                .and_then(|(d, p)| self.choose_x(v, d, p, None))
                        })
                        .unwrap_or_default(),
                };
                let capped = max
                    .as_ref()
                    .map_or(planned.clone(), |max| planned.min(max.clone()));
                Answer::Number {
                    value: capped.max(min.clone()),
                }
            }
            (Reason::CounterRemovalCost { .. }, Shape::Number { min, max }) => {
                let quoted = game
                    .map(|game| game.quote_mana_counter_removal(v.viewer))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                let value = quoted.max(min.clone());
                Answer::Number {
                    value: max
                        .as_ref()
                        .map_or(value.clone(), |max| value.min(max.clone())),
                }
            }
            (Reason::BottomOpening, Shape::Order { items, min, .. }) => Answer::Order {
                order: items.iter().rev().take(*min as usize).copied().collect(),
            },
            (_, Shape::Order { items, min, .. }) => Answer::Order {
                order: items.iter().take(*min as usize).copied().collect(),
            },
            // CR 106.1a: a combination split goes wholly to the planned color.
            (
                Reason::ManaColor { .. },
                Shape::Distribute {
                    total,
                    default_amounts,
                    ..
                },
            ) => {
                let preferred = self.memory.mana_color.take();
                let index = d.candidates.iter().position(
                    |c| matches!(c, Candidate::Color { color } if Some(*color) == preferred),
                );
                Answer::Distribute {
                    amounts: match index {
                        Some(index) => (0..default_amounts.len())
                            .map(|i| {
                                if i == index {
                                    total.clone()
                                } else {
                                    Quantity::zero()
                                }
                            })
                            .collect(),
                        None => default_amounts.clone(),
                    },
                }
            }
            (
                _,
                Shape::Distribute {
                    default_amounts, ..
                }
                | Shape::CombatDistribute {
                    default_amounts, ..
                },
            ) => Answer::Distribute {
                amounts: default_amounts.clone(),
            },
            (
                Reason::Mana {
                    source: mana_ability_source,
                },
                Shape::Pay {
                    cost,
                    any_mana,
                    step:
                        PayStep::Produce {
                            tap_payers, tapped, ..
                        },
                    pool,
                    ..
                },
            ) => {
                let outer = mana_ability_source.is_none();
                let available = pool.available();
                let spell = outer
                    .then(|| self.top_program(v))
                    .flatten()
                    .map(|(definition, _)| definition);
                // Produce already deducted staged taps. They cannot fund the
                // remaining cost again as either tap payers or mana sources.
                let staged: Vec<_> = tapped
                    .iter()
                    .filter_map(|pick| match d.candidates.get(pick.candidate as usize) {
                        Some(Candidate::Object { object }) => Some(object),
                        _ => None,
                    })
                    .collect();
                let owed = any_mana.as_ref().map_or(cost, |any| &any.owed);
                let (due, reserved) = if !staged.is_empty() {
                    (owed.clone(), staged.clone())
                } else if spell.is_some_and(|d| d.convoke) {
                    tap_payment_plan(v, owed, CardKind::Creature)
                } else if spell.is_some_and(|d| d.improvise) {
                    tap_payment_plan(v, owed, CardKind::Artifact)
                } else if spell.is_some_and(|d| d.delve) {
                    (delve_mana_due(owed.clone(), v, None), vec![])
                } else {
                    (owed.clone(), vec![])
                };
                // CR 609.4b: taps and delve pay the owed symbols; mana pays
                // `cost`, which is as large.
                let due = if any_mana.is_some() {
                    let mut left = cost.clone();
                    left.generic.subtract(&symbols(owed));
                    left.generic.add(&symbols(&due));
                    left
                } else {
                    due
                };
                let payable = if spell.is_some_and(|d| d.convoke || d.delve || d.improvise)
                    && let Some(game) = game
                {
                    game.quote_finish_spell_mana(v.viewer)?
                } else {
                    payment(cost, &available).is_some()
                        || (spell.is_some_and(|d| d.delve) && payment(&due, &available).is_some())
                };
                if !payable
                    && !tap_payers.is_empty()
                    && let Some(picks) = d.shape.funding_taps()
                {
                    return Ok(Answer::Pay {
                        pay: PayAnswer::Tap { picks },
                    });
                }
                if outer && self.memory.payment.announced_cost.as_ref() != Some(cost) {
                    // Modes, X, tax and additional costs can change the final
                    // price. Nested activations consume the outer plan in order.
                    if !payable {
                        self.memory.mana_plan = mana_policy::plan_quotes(
                            self.catalog,
                            v,
                            self.memory.payment.exclude.as_ref(),
                            &pool.restricted,
                            &[
                                mana_policy::FundingQuote {
                                    reserved_energy: self.memory.payment.reserved_energy.as_ref(),
                                    cost: &due,
                                    reserved: &reserved,
                                },
                                mana_policy::FundingQuote {
                                    reserved_energy: self.memory.payment.reserved_energy.as_ref(),
                                    cost,
                                    reserved: &staged,
                                },
                            ],
                            true,
                        )
                        .unwrap_or_default();
                    }
                    self.memory.payment.announced_cost = Some(cost.clone());
                }
                if payable {
                    Answer::Pay {
                        pay: PayAnswer::Finish {
                            undo_on_failure: true,
                        },
                    }
                } else if let Some(next) = self.memory.mana_plan.pop_front() {
                    self.memory.mana_color = next.color;
                    self.memory.mana_bundle = next.bundle;
                    self.memory.mana_ability = next.ability;
                    self.memory.mana_tap_other = next.tap_other;
                    if !next.hybrid.is_empty() {
                        self.memory.hybrid_choices = next.hybrid;
                    }
                    payment_source(d, next.source)?
                } else {
                    if outer {
                        self.memory.payment.abandoned(v.viewer);
                    }
                    Answer::Pay {
                        pay: PayAnswer::Finish {
                            undo_on_failure: true,
                        },
                    }
                }
            }
            (
                _,
                Shape::Pay {
                    cost,
                    pool,
                    step: PayStep::Spend { .. },
                    ..
                },
            ) => crate::mana_spend::pool_spend_answer(cost, pool)
                .ok_or("cannot spend announced cost")?,
            (Reason::Targets { .. }, Shape::Pick { slots, rules }) => {
                let (definition, program) =
                    self.target_program(o).ok_or("missing target program")?;
                let mut picks = Vec::<Vec<u32>>::new();
                let mut counted = Vec::new();
                for (ordinal, slot) in slots.iter().enumerate() {
                    // Per-player picks hold one slot per player over one spec.
                    let mtg_core::SlotRole::Target { spec } = slot.role else {
                        return Err("target slot without a spec".into());
                    };
                    let spec = program
                        .targets
                        .iter()
                        .find(|s| s.slot == spec)
                        .ok_or("missing target spec")?;
                    let allowed:Vec<_>=slot.allowed.iter().copied().filter(|i|!rules.iter().any(|rule|
                        matches!(rule, JointRule::Distinct{slots} if slots.contains(&(ordinal as u32)) && slots.iter().any(|s|picks.get(*s as usize).is_some_and(|p|p.contains(i)))))).collect();
                    if allowed.is_empty() && slot.min == 0 {
                        picks.push(vec![]);
                        continue;
                    }
                    if matches!(spec.domain, mtg_contracts::TargetDomain::Stack { .. }) {
                        let handles = allowed
                            .iter()
                            .map(|&i| match d.candidate(i)? {
                                Candidate::Stack { stack } => Ok(stack.clone()),
                                _ => Err("invalid stack target candidate".to_owned()),
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        let target = self.stack_target(v, spec, Some(&handles));
                        let index = target
                            .and_then(|h| handles.iter().position(|row| *row == h))
                            .and_then(|n| allowed.get(n))
                            .or_else(|| allowed.first());
                        picks.push(index.copied().into_iter().collect());
                        continue;
                    }
                    if spec.domain == mtg_contracts::TargetDomain::StackOrBattlefield {
                        let mut spells = Vec::new();
                        let mut permanents = Vec::new();
                        for &index in &allowed {
                            match d.candidate(index)? {
                                Candidate::Stack { stack } => spells.push(stack.clone()),
                                Candidate::Object { object } => permanents.push(object.clone()),
                                _ => return Err("invalid cross-zone target candidate".into()),
                            }
                        }
                        let spell = self.stack_target(v, spec, Some(&spells));
                        let permanent =
                            self.object_target(v, definition, program, spec, Some(&permanents));
                        let chosen = spell
                            .map(|stack| Candidate::Stack { stack })
                            .or_else(|| permanent.map(|object| Candidate::Object { object }));
                        let index = allowed
                            .iter()
                            .find(|&&index| d.candidate(index).ok() == chosen.as_ref())
                            .or_else(|| allowed.first())
                            .ok_or("empty cross-zone target slot")?;
                        picks.push(vec![*index]);
                        continue;
                    }
                    // CR 115.3: a counted group slot names `min` distinct
                    // objects; choose them one at a time from the rest. An
                    // up-to-X group continues while a desirable object
                    // remains; an X of zero announces none (CR 601.2c).
                    let mut allowed = allowed;
                    let mut chosen_slot = vec![];
                    let up_to_x = matches!(
                        program.variable_target_count(),
                        Some(
                            mtg_contracts::kir::VariableTargetCount::X
                                | mtg_contracts::kir::VariableTargetCount::Computed { .. }
                        )
                    ) && program.has_optional_targets();
                    let count = if up_to_x {
                        slot.max
                    } else {
                        slot.min.max(1).min(slot.max)
                    };
                    for picked in 0..count {
                        if allowed.is_empty() && picked >= slot.min {
                            break;
                        }
                        let entities: Vec<_> = allowed
                            .iter()
                            .map(|i| match d.candidate(*i)? {
                                Candidate::Player { player } => {
                                    Ok(PlayerTargetEntity::Player { player: *player })
                                }
                                Candidate::Object { object } => Ok(PlayerTargetEntity::Object {
                                    object: object.clone(),
                                }),
                                _ => Err("invalid target candidate".to_owned()),
                            })
                            .collect::<Result<_, _>>()?;
                        let chosen = match spec.domain {
                            mtg_contracts::TargetDomain::AnyDamageTarget
                            | mtg_contracts::TargetDomain::PlayerOrPlaneswalker => {
                                self.damage_target(v, program, &entities)
                            }
                            mtg_contracts::TargetDomain::AnyPlayer
                            | mtg_contracts::TargetDomain::OpponentPlayer => {
                                let players = entities
                                    .iter()
                                    .filter_map(|e| {
                                        if let PlayerTargetEntity::Player { player } = e {
                                            Some(*player)
                                        } else {
                                            None
                                        }
                                    })
                                    .collect::<Vec<_>>();
                                self.player_target(
                                    v,
                                    &players,
                                    self.target_beneficial(definition, program, spec.slot),
                                )
                                .map(|player| PlayerTargetEntity::Player { player })
                            }
                            _ => {
                                let objects = entities
                                    .iter()
                                    .filter_map(|e| {
                                        if let PlayerTargetEntity::Object { object } = e {
                                            Some(object.clone())
                                        } else {
                                            None
                                        }
                                    })
                                    .collect::<Vec<_>>();
                                self.object_target(v, definition, program, spec, Some(&objects))
                                    .map(|object| PlayerTargetEntity::Object { object })
                            }
                        };
                        if up_to_x && chosen.is_none() && picked >= slot.min {
                            break;
                        }
                        let n = chosen
                            .and_then(|e| entities.iter().position(|c| *c == e))
                            .unwrap_or(0);
                        chosen_slot.push(*allowed.get(n).ok_or("empty target slot")?);
                        allowed.remove(n);
                    }
                    if slot.min < slot.max {
                        counted.push((ordinal, slot.min as usize, slot.max as usize, allowed));
                    }
                    picks.push(chosen_slot);
                }
                if let Some(game) = game {
                    self.payable_target_count(v, game, &mut picks, &counted, rules);
                }
                Answer::Pick { picks }
            }
            (Reason::Attackers, Shape::Pick { slots, rules }) => {
                let wants = |n: usize| {
                    let Some(subject) = slots[n].subject.and_then(|i| object(i).ok()) else {
                        return false;
                    };
                    self.policy == Policy::Develop
                        && v.objects.iter().any(|o| {
                            o.handle == subject
                                && !self.reserve_reactive_tap(o)
                                && o.characteristics
                                    .as_ref()
                                    .and_then(|c| c.power.as_ref())
                                    .is_some_and(|p| p > &Quantity::zero())
                        })
                };
                let defenders = |n: usize| {
                    let mut defenders = slots[n].allowed.clone();
                    defenders.sort_by_key(|i| match &d.candidates[*i as usize] {
                        Candidate::Object { .. } => 0,
                        Candidate::Player { player } => 1 + (player.0 + 4 - v.viewer.0) % 4,
                        _ => u8::MAX,
                    });
                    defenders
                };
                let picks = plan_attacks(slots, rules, wants, defenders, |picks| {
                    let Some(game) = game else { return true };
                    // CR 508.1h: the engine quotes the declaration's total
                    // cost to attack. Keep the attack when the total is
                    // free, or when a plan that taps no chosen attacker
                    // pays it (and this turn's earlier one was not unpaid).
                    let answer = Answer::Pick {
                        picks: picks.to_vec(),
                    };
                    let attackers = picks
                        .iter()
                        .zip(slots)
                        .filter(|(pick, _)| !pick.is_empty())
                        .filter_map(|(_, slot)| object(slot.subject?).ok())
                        .collect::<Vec<_>>();
                    let reserved = attackers.iter().collect::<Vec<_>>();
                    let Some(plan) = fund_declaration(game, &answer, &reserved) else {
                        return false;
                    };
                    declaration_plan = plan;
                    true
                });
                Answer::Pick { picks }
            }
            (Reason::Blockers, Shape::Pick { slots, rules }) => {
                let legal_attackers = slots
                    .iter()
                    .map(|slot| {
                        Ok((
                            object(slot.subject.ok_or("missing blocker")?)?,
                            slot.allowed
                                .iter()
                                .copied()
                                .map(object)
                                .collect::<Result<Vec<_>, _>>()?,
                        ))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                // CR 509.1b, 702.111b: (least, greatest) blockers of each
                // attacker named by a count rule.
                let mut counted: Vec<(_, usize, Option<usize>)> = vec![];
                for r in rules {
                    let (candidates, least, most) = match r {
                        JointRule::PickedAtLeast { candidates, count } => {
                            (candidates, *count as usize, None)
                        }
                        JointRule::PickedAtMost { candidates, count } => {
                            (candidates, 1, Some(*count as usize))
                        }
                        _ => continue,
                    };
                    for c in candidates {
                        let attacker = object(*c)?;
                        match counted.iter_mut().find(|(a, _, _)| *a == attacker) {
                            Some((_, l, m)) => {
                                *l = (*l).max(least);
                                *m = match (*m, most) {
                                    (Some(a), Some(b)) => Some(a.min(b)),
                                    (a, b) => a.or(b),
                                };
                            }
                            None => counted.push((attacker, least, most)),
                        }
                    }
                }
                // CR 509.1b: a block limit caps the creatures that block;
                // this policy blocks with each creature at most once.
                let cap = rules
                    .iter()
                    .filter_map(|r| match r {
                        JointRule::Filled { max, .. } => Some(*max as usize),
                        _ => None,
                    })
                    .min()
                    .unwrap_or(usize::MAX);
                let mut blocks = vec![];
                let mut blocked = Vec::new();
                if self.policy == Policy::Develop {
                    for (blocker_handle, attackers) in &legal_attackers {
                        if blocks.len() >= cap {
                            break;
                        }
                        let blocker = v
                            .objects
                            .iter()
                            .find(|o| &o.handle == blocker_handle)
                            .ok_or("missing public blocker")?;
                        let bd = self.def(blocker.values_oracle_id()).ok();
                        let toughness = blocker
                            .characteristics
                            .as_ref()
                            .and_then(|c| c.toughness.as_ref())
                            .or_else(|| bd.and_then(|d| d.characteristics.toughness.as_ref()))
                            .ok_or("missing blocker toughness")?;
                        for attacker in attackers {
                            if blocked.contains(attacker) {
                                continue;
                            }
                            let a = v
                                .objects
                                .iter()
                                .find(|o| &o.handle == attacker)
                                .ok_or("missing public attacker")?;
                            let ad = self.def(a.values_oracle_id()).ok();
                            let power = a
                                .characteristics
                                .as_ref()
                                .and_then(|c| c.power.clone())
                                .or_else(|| ad.and_then(|d| d.characteristics.power.clone()))
                                .unwrap_or_default()
                                .max(Quantity::zero());
                            let mut marked = blocker.marked_damage.clone();
                            marked.add(&power);
                            let survives = marked < *toughness
                                && (power == Quantity::zero()
                                    || !a.has_keyword_ability(
                                        mtg_contracts::KeywordAbility::Deathtouch,
                                    ));
                            if survives
                                || blocker
                                    .has_keyword_ability(mtg_contracts::KeywordAbility::Deathtouch)
                            {
                                blocks.push((blocker_handle.clone(), attacker.clone()));
                                blocked.push(attacker.clone());
                                break;
                            }
                        }
                    }
                }
                // CR 509.1b, 702.111b: complete a counted block with remaining
                // legal blockers, or withdraw it. Observation/catalog only.
                for (attacker, least, most) in &counted {
                    let n = blocks.iter().filter(|(_, a)| a == attacker).count();
                    if n == 0 {
                        continue;
                    }
                    let mut added = vec![];
                    while n + added.len() < *least && blocks.len() + added.len() < cap {
                        let Some((blocker_handle, _)) =
                            legal_attackers.iter().find(|(blocker, allowed)| {
                                allowed.contains(attacker)
                                    && !blocks.iter().any(|(b, _)| b == blocker)
                                    && !added.contains(blocker)
                            })
                        else {
                            break;
                        };
                        added.push(blocker_handle.clone());
                    }
                    // CR 509.1b: least above most leaves no legal block.
                    let total = n + added.len();
                    if total < *least || most.is_some_and(|m| total > m) {
                        blocks.retain(|(_, a)| a != attacker);
                    } else {
                        blocks.extend(added.into_iter().map(|b| (b, attacker.clone())));
                    }
                }

                let answer = Answer::Pick {
                    picks: legal_attackers
                        .iter()
                        .map(|(blocker_handle, _)| {
                            blocks
                                .iter()
                                .find(|(b, _)| b == blocker_handle)
                                .and_then(|(_, a)| {
                                    d.index(&Candidate::Object { object: a.clone() })
                                })
                                .into_iter()
                                .collect()
                        })
                        .collect(),
                };
                // CR 509.1c–e: no payment is compulsory. A chosen blocker
                // may tap for mana once the declaration has been locked.
                if let Some(game) = game {
                    let Some(plan) = fund_declaration(game, &answer, &[]) else {
                        return Ok(Answer::Pick {
                            picks: vec![vec![]; slots.len()],
                        });
                    };
                    declaration_plan = plan;
                }
                answer
            }
            (
                Reason::Sacrifice | Reason::SacrificeCost | Reason::ForcedSacrifice,
                Shape::Pick { slots, .. },
            ) => {
                let candidates = slots[0]
                    .allowed
                    .iter()
                    .copied()
                    .map(object)
                    .collect::<Result<Vec<_>, _>>()?;
                let picks = self
                    .sacrifice_choices(v, &candidates, slots[0].min as usize)?
                    .into_iter()
                    .map(|object| {
                        d.index(&Candidate::Object { object })
                            .ok_or("sacrifice candidate missing")
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Answer::Pick { picks: vec![picks] }
            }
            (Reason::ManaCostChoices, Shape::Pick { slots, .. }) => {
                let mut choices = std::mem::take(&mut self.memory.hybrid_choices);
                let slot = slots.first().ok_or("missing hybrid slot")?;
                if choices.is_empty() && v.stack.is_empty() {
                    // A resumed declaration may have no remembered quote.
                    // The first outcome pays each symbol's first (mana)
                    // half; the following Pay decision provides the
                    // complete locked mana amount.
                    self.memory.taxed_declaration = Some(declaration);
                    let first = slot.allowed.first().ok_or("missing hybrid outcome")?;
                    return Ok(Answer::Pick {
                        picks: vec![vec![*first]],
                    });
                }
                if choices.is_empty() {
                    let (definition, _) = self.top_program(v).ok_or("missing public spell")?;

                    let printed = &definition.characteristics.mana_cost;
                    let hybrid = &definition.characteristics.hybrid_mana;
                    // CR 601.2f: a reduction that counts targets lowers only
                    // generic mana, so when the printed cost is only a bound
                    // the coloured part is the least the total can lock at.
                    let bounded = || {
                        let Some(card) = v.stack.last().and_then(|s| s.spell.as_ref()) else {
                            return false;
                        };
                        let face = v
                            .objects
                            .iter()
                            .find(|o| &o.handle == card)
                            .and_then(|o| o.faces.as_ref()?.active_face)
                            .map(mtg_contracts::CardFace::from)
                            .unwrap_or(mtg_contracts::CardFace::Front);
                        game.is_some_and(|game| {
                            game.cast_cost_reduced_by_targets(v.viewer, card, face)
                                .unwrap_or(false)
                        })
                    };
                    let (planned, plan) =
                        mana_policy::hybrid_plan(self.catalog, v, printed.clone(), hybrid)
                            .or_else(|| {
                                let colored = ManaCost {
                                    generic: Quantity::zero(),
                                    colored: printed.colored.clone(),
                                };
                                bounded()
                                    .then(|| {
                                        mana_policy::hybrid_plan(self.catalog, v, colored, hybrid)
                                    })
                                    .flatten()
                            })
                            .ok_or("no affordable hybrid announcement")?;
                    choices = planned;
                    self.memory.mana_plan = plan;
                }
                let outcome = mtg_contracts::HybridOutcome::of(choices);
                let pick = slot
                    .allowed
                    .iter()
                    .copied()
                    .find(|i| {
                        matches!(&d.candidates[*i as usize],
                            Candidate::CostOutcome { cost, life } if outcome.announces(cost, life))
                    })
                    .ok_or("missing hybrid outcome")?;
                Answer::Pick {
                    picks: vec![vec![pick]],
                }
            }
            (Reason::ManaAbility { .. }, Shape::Pick { slots, .. }) => {
                let preferred = self.memory.mana_ability.take();
                let allowed = &slots[0].allowed;
                let n=allowed.iter().find(|i|matches!(&d.candidates[**i as usize],Candidate::ManaAbility{ability} if Some(ability)==preferred.as_ref()))
                    .or_else(||allowed.iter().find(|i|matches!(d.candidates[**i as usize],Candidate::ManaAbility{ability:mtg_core::ManaAbilityIdentity::Intrinsic{color}} if Some(color)==self.memory.mana_color))).or(allowed.first()).ok_or("empty mana ability slot")?;
                if matches!(
                    d.candidates[*n as usize],
                    Candidate::ManaAbility {
                        ability: mtg_core::ManaAbilityIdentity::Intrinsic { .. }
                    }
                ) {
                    self.memory.mana_color = None;
                }
                Answer::Pick {
                    picks: vec![vec![*n]],
                }
            }
            (Reason::ManaColor { .. }, Shape::Pick { slots, .. }) => {
                let preferred = self.memory.mana_color.take();
                let bundle = self.memory.mana_bundle.take();
                let allowed = &slots[0].allowed;
                let n = allowed
                    .iter()
                    .find(|i| match &d.candidates[**i as usize] {
                        Candidate::Color { color } => Some(*color) == preferred,
                        Candidate::ManaBundle { symbols } => Some(symbols) == bundle.as_ref(),
                        _ => false,
                    })
                    .or(allowed.first())
                    .ok_or("empty mana production slot")?;
                Answer::Pick {
                    picks: vec![vec![*n]],
                }
            }
            // CR 103.6: take every opening-hand action, first offered card
            // first.
            (Reason::OpeningHandAction, Shape::Pick { slots, .. }) => Answer::Pick {
                picks: slots
                    .iter()
                    .map(|s| s.allowed.iter().take(1).copied().collect())
                    .collect(),
            },
            (Reason::LegendRule { .. } | Reason::UntapStep { .. }, Shape::Pick { slots, .. }) => {
                Answer::Pick {
                    picks: vec![vec![*slots[0].allowed.last().ok_or("empty legend slot")?]],
                }
            }
            // CR 303.4f: enchant the first offered host.
            (Reason::EntryAttachment | Reason::ResolveObjectChoice, Shape::Pick { slots, .. }) => {
                Answer::Pick {
                    picks: slots
                        .iter()
                        .map(|s| s.allowed.iter().take(1).copied().collect())
                        .collect(),
                }
            }
            // CR 701.23a, 608.2d: find or choose as many of the offered
            // cards as allowed, in the offered order; CR 101.4: keep as many
            // permanents as a choice for each player allows.
            (
                Reason::SearchLibrary
                | Reason::SearchSplitBattlefield
                | Reason::ChooseInspected
                | Reason::SeparatePiles
                | Reason::ResolveCardChoice
                | Reason::ChooseForEach { .. },
                Shape::Pick { slots, .. },
            ) => Answer::Pick {
                picks: slots
                    .iter()
                    .map(|s| s.allowed.iter().take(s.max as usize).copied().collect())
                    .collect(),
            },
            // CR 601.2b: announce only the optional cost the cast planned
            // from an engine quote.
            (Reason::AdditionalCosts, Shape::Pick { slots, .. }) => {
                let planned = self.memory.selected_cast_cost.take();
                Answer::Pick {
                    picks: slots
                        .iter()
                        .map(|s| {
                            if s.min > 0 && s.allowed.len() == 1 {
                                return s.allowed.clone();
                            }
                            s.allowed
                                .iter()
                                .copied()
                                .filter(|i| {
                                    matches!(&d.candidates[*i as usize],
                                        Candidate::AdditionalCost { id, .. } if planned.as_ref() == Some(id))
                                })
                                .take(1)
                                .collect()
                        })
                        .collect(),
                }
            }
            (
                Reason::ChosenObjectCost {
                    action: mtg_core::CostChoiceAction::Tap,
                },
                Shape::Pick { slots, .. },
            ) if o
                .decision_context
                .as_ref()
                .and_then(|context| context.source.as_ref())
                .is_some_and(|source| source.kind == mtg_core::DecisionSourceKind::ManaAbility) =>
            {
                let preferred = self.memory.mana_tap_other.take();
                let allowed = &slots[0].allowed;
                let pick = allowed
                    .iter()
                    .find(|i| {
                        matches!(&d.candidates[**i as usize], Candidate::Object { object }
                        if preferred.as_ref() == Some(object))
                    })
                    .or_else(|| allowed.first())
                    .ok_or("empty mana tap choice")?;
                Answer::Pick {
                    picks: vec![vec![*pick]],
                }
            }
            // CR 601.2f: the two admitted fees (entwine and escalate)
            // are both avoided by a minimum-size legal selection.
            (Reason::ChooseModes, Shape::Pick { .. }) => {
                d.mode_answers()
                    .into_iter()
                    .min_by_key(|(modes, _)| modes.len())
                    .ok_or("no legal mode selection")?
                    .1
            }
            // CR 701.22a, 701.25a: keep every looked-at card on top.
            (
                Reason::Discard
                | Reason::ChosenObjectCost { .. }
                | Reason::ResolveDiscard
                | Reason::LibraryPartition { .. }
                | Reason::ResolveEntityChoice,
                Shape::Pick { slots, rules },
            ) => {
                let mut picks = vec![vec![]; slots.len()];
                for i in 0..slots.len() {
                    if !mtg_core::first_legal_pick(slots, rules, &mut picks, i) {
                        return Err("no legal choice".into());
                    }
                }
                Answer::Pick { picks }
            }
            _ => return Err("unrecognized policy decision".into()),
        };
        if let Some((choices, cost, plan)) = declaration_plan {
            self.memory.taxed_declaration = Some(declaration);
            self.memory.hybrid_choices = choices;
            self.memory.mana_plan = plan;
            self.memory.payment.announced_cost = Some(cost);
        }
        Ok(answer)
    }
}

/// An optional effect's object, or a spell a resolving instruction lets the
/// player cast (CR 608.2g).
fn optional_object(candidate: &Candidate<Viewer>) -> bool {
    matches!(
        candidate,
        Candidate::Object { .. }
            | Candidate::Action {
                action: Action::Cast { .. }
                    | Action::CastBackFace { .. }
                    | Action::CastFused { .. },
            }
    )
}
