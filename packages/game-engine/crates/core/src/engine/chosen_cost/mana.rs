//! CR 118.3, 601.2g-h, 602.2b: preflight the mana and chosen taps together.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::payments::ManaUse;
use crate::query::production::{
    BoardReads, OwnChange, follows_creatures, gives_mana_from_graveyard, holds_mana_back,
    moves_no_counter,
};
use mana_permanents::ManaReader;
use mtg_contracts::MAX_MANA_BUNDLES;
use mtg_contracts::kir::Lasting;

pub(in crate::engine) struct ChosenFunding<'a> {
    pub player: PlayerId,
    pub use_on: ManaUse,
    pub cost: &'a ChosenObjectCost,
    pub eligible: &'a [ObjectId],
    pub reserved_tap: Option<ObjectId>,
}

// A large set of alternative allocations can exhaust the proof. An
// unfinished search cannot establish a rules prohibition.
const MAX_FUNDING_STATES: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::engine) enum FundingVerdict {
    Funded,
    Shortfall,
    Unproven,
}

impl FundingVerdict {
    pub(in crate::engine) fn allows_offer(self) -> bool {
        self != Self::Shortfall
    }
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct ManaShortfall {
    total: Quantity,
    colored: [Quantity; 6],
}

struct FundingOption {
    units: Vec<(Color, Quantity)>,
    sacrifices_source: bool,
    taps_source: bool,
}

impl ManaShortfall {
    fn new(cost: &ManaCost, pool: &BTreeMap<Color, Quantity>) -> Self {
        let one = Quantity::from(1);
        let mut shortfall = Self {
            total: cost.generic.clone(),
            colored: std::array::from_fn(|_| Quantity::zero()),
        };
        for &color in &cost.colored {
            shortfall.total.add(&one);
            shortfall.colored[color as usize].add(&one);
        }
        for (&color, amount) in pool {
            shortfall.credit(color, amount);
        }
        shortfall
    }

    fn credit(&mut self, color: Color, amount: &Quantity) {
        let colored = &mut self.colored[color as usize];
        self.total
            .subtract(&std::cmp::min(self.total.clone(), amount.clone()));
        colored.subtract(&std::cmp::min(colored.clone(), amount.clone()));
    }

    fn paid(&self) -> bool {
        self.total == Quantity::zero() && self.colored.iter().all(|n| *n == Quantity::zero())
    }
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn chosen_cost_funding(
        &self,
        mana: &ManaCost,
        funding: ChosenFunding<'_>,
    ) -> Result<FundingVerdict, String> {
        chosen_cost_funding(self, mana, funding)
    }
}

fn chosen_cost_funding(
    txn: &RulesTxn,
    mana: &ManaCost,
    funding: ChosenFunding<'_>,
) -> Result<FundingVerdict, String> {
    search_chosen_funding(txn, mana, funding, MAX_FUNDING_STATES)
}

fn search_chosen_funding(
    txn: &RulesTxn,
    mana: &ManaCost,
    funding: ChosenFunding<'_>,
    max_states: usize,
) -> Result<FundingVerdict, String> {
    let ChosenFunding {
        player,
        use_on,
        cost,
        eligible,
        reserved_tap,
    } = funding;
    let Some(can_spend) = eligible.len().checked_sub(cost.least_count()) else {
        return Ok(FundingVerdict::Shortfall);
    };
    let mana = &use_on.due(mana);
    // The proof counts mana by color alone.
    if !mana.parts.is_empty() {
        return Ok(FundingVerdict::Unproven);
    }
    let initial = ManaShortfall::new(mana, &txn.mana_payment_pool(player, &use_on)?.available());
    if initial.paid() {
        return Ok(FundingVerdict::Funded);
    }
    let Some(board) = board_interference(txn, player, true, false)? else {
        return Ok(FundingVerdict::Unproven);
    };
    // Optimistic pool for the first priced activation. Include mana of every
    // color already floating, even if restricted, and every option from an
    // independent producer. These units need not be simultaneously usable.
    let account = &txn.state.rules.players[usize::from(player.0)];
    let mut upper_pool = account.mana.by_color();

    let mut priced = Vec::new();
    let mut plans = BTreeMap::from([(initial, 0usize)]);
    for object in txn.state.rules.objects.values() {
        if !object.present_on_battlefield() || object.controller != player {
            continue;
        }
        let Some(production) =
            chosen_funding_options(txn, player, object.id, reserved_tap, &mut priced)?
        else {
            return Ok(FundingVerdict::Unproven);
        };
        for output in &production {
            for (color, amount) in &output.units {
                upper_pool.entry(*color).or_default().add(amount);
            }
        }
        let is_candidate = eligible.binary_search(&object.id).is_ok();
        if production.is_empty() {
            continue;
        }
        // The plans read every other producer as it is now, so one whose
        // sacrifice lets the others make more ends the proof.
        if production.iter().any(|output| output.sacrifices_source)
            && leaving_frees_mana(txn, object, &board.holding)?
        {
            return Ok(FundingVerdict::Unproven);
        }
        let mut next = plans.clone();
        for (shortfall, spent) in plans {
            // This permanent can supply one of its mana abilities.
            // Identical shortfalls keep the plan using fewer cost candidates.
            for output in &production {
                let spent = spent
                    + usize::from(
                        is_candidate
                            && match cost.action {
                                Tap => true,
                                // A tapped permanent can still be returned.
                                Sacrifice | ReturnToHand => output.sacrifices_source,
                                Discard | Exile { .. } | Reveal => false,
                            },
                    );
                if spent > can_spend {
                    continue;
                }
                let mut remaining = shortfall.clone();
                for (color, amount) in &output.units {
                    remaining.credit(*color, amount);
                }
                if remaining.paid() {
                    return Ok(FundingVerdict::Funded);
                }
                next.entry(remaining)
                    .and_modify(|n| *n = (*n).min(spent))
                    .or_insert(spent);
                if next.len() > max_states {
                    return Ok(FundingVerdict::Unproven);
                }
            }
        }
        plans = next;
    }
    // CR 605.3a: a chain of priced activations needs a first activation
    // funded without any of the priced outputs. If any price could be
    // funded from the optimistic pool, leave the actual chain to payment.
    let could_start = priced
        .iter()
        .any(|(price, ability): &(ManaCost, ManaAbility)| {
            (!price.parts.is_empty()
                || mtg_contracts::mana_spend::payment(price, &upper_pool).is_some())
                && ability.hybrid_mana.iter().all(|symbol| {
                    symbol
                        .colors
                        .iter()
                        .filter_map(|payment| payment.color())
                        .any(|color| {
                            upper_pool
                                .get(&color)
                                .is_some_and(|amount| *amount > Quantity::zero())
                        })
                })
        });
    Ok(if could_start {
        FundingVerdict::Unproven
    } else {
        FundingVerdict::Shortfall
    })
}

/// What the ceiling reads of the whole board.
pub(super) struct BoardProduction<'a> {
    pub reads: BoardReads,
    /// CR 106.7: what a land could produce may follow power or toughness.
    pub lands_read_pt: bool,
    /// CR 605.1b: each permanent's trigger that adds mana to a tap for mana.
    pub triggers: Vec<(&'a Object, &'a TriggeredAbility)>,
    /// Each of the payer's permanents that keeps a resolved effect going
    /// that may hold their mana back ([`leaving_frees_mana`]).
    pub holding: Vec<&'a Object>,
    /// CR 615.5: replaced damage can put counters on a permanent.
    pub places_counters: bool,
}

/// CR 601.2g-h, 605.3, 611.3a: what the board lets `payer`'s payment change, or
/// `None` when an effect can change production mid-payment. `proof` also
/// refuses what the funding proof reads exactly but the ceiling bounds:
/// a move replacement, a mana trigger, power that mana follows, and
/// battlefield-read productions next to costs that change the facts they
/// count. `counters_move` says a source the caller counts has a cost that
/// moves counters (CR 122.1, 602.2b).
pub(super) fn board_interference(
    txn: &RulesTxn,
    payer: PlayerId,
    proof: bool,
    counters_move: bool,
) -> Result<Option<BoardProduction<'_>>, String> {
    use crate::query::production::{
        Holder, damage_moves_counters, mana_reads_pt, production_reads_pt, static_interference,
    };
    use mtg_contracts::kir::{Change, GrantedAbility, StaticEffect};

    let static_reads = |effect: &StaticEffect, board: &mut BoardReads| {
        board.counters_move |= damage_moves_counters(effect);
        if let StaticEffect::Continuous(Lasting { changes, .. }) = effect {
            board.reads_pt |= changes.iter().any(|change| {
                matches!(change, Change::GrantAbility { ability: GrantedAbility::Mana(mana) }
                    if mana_reads_pt(mana))
            });
        }
    };
    let mut board = BoardReads {
        haste_matters: true,
        ..BoardReads::default()
    };
    // CR 611.2c: resolved characteristic and control changes already
    // have fixed recipients, but a condition can end the effect mid-payment.
    // That is judged once the battlefield says what production reads.
    let Some(may_end) = scan_resolved_effects(txn, proof, &mut board) else {
        return Ok(None);
    };
    // Read the rules-visible battlefield once. In particular a face-down object
    // has its copiable face-down definition, including for its controller.
    // One pass collects what the board reads, the next what may change it.
    let mut lands_read_pt = false;
    let mut battlefield: Vec<(&Object, &Definition, Vec<&ManaAbility>)> = Vec::new();
    for card in txn.state.rules.battlefield_cards() {
        let Some(object) = txn.state.rules.objects.get(card) else {
            continue;
        };
        if !object.present_on_battlefield() {
            continue;
        }
        let definition = txn.copiable_definition(object.id)?;
        // CR 607.2a: borrowed abilities are read where they are now, since
        // their static doesn't name them.
        let mut abilities: Vec<&ManaAbility> = definition.mana_abilities.iter().collect();
        let granted = txn.granted_mana_abilities(object.id)?;
        if !proof && !lands_read_pt {
            lands_read_pt = (abilities
                .iter()
                .chain(granted.iter().map(|(_, ability)| ability)))
            .any(|ability| production_reads_pt(&ability.production))
                && txn.characteristics(object.id)?.has_type(CardKind::Land);
        }
        for (grant, ability) in granted {
            if matches!(grant, ability_layers::GrantKey::Borrowed { .. }) {
                abilities.push(ability);
            }
        }
        board.reads_pt |= abilities.iter().any(|ability| mana_reads_pt(ability));
        for effect in txn.static_abilities_in(object, FunctioningZone::Battlefield)? {
            static_reads(effect, &mut board);
        }
        battlefield.push((object, definition, abilities));
    }
    // CR 114.4: an emblem's abilities function in the command zone. The
    // Ring's (CR 701.54c) never touch mana.
    let emblems = (txn.state.rules.emblems.iter())
        .filter(|emblem| emblem.source.face().is_some())
        .map(|emblem| txn.emblem_abilities(emblem))
        .collect::<Result<Vec<_>, _>>()?;
    for ability in emblems.iter().flat_map(|(_, statics)| *statics) {
        static_reads(&ability.effect, &mut board);
    }
    // The ceiling counts an ability whatever its condition, and trusts no
    // amount that reads power, so power may move.
    board.reads_pt &= proof;
    let places_counters = board.counters_move;
    board.counters_move |= counters_move;
    let mut keeping = vec![];
    for (effect, changes) in may_end {
        if !(changes.iter()).any(|change| ending_interferes(change, proof, board)) {
            continue;
        }
        match effect_end(txn, payer, effect, board.counters_move) {
            EffectEnd::Never => {}
            EffectEnd::WithSource(source) => keeping.push(source),
            EffectEnd::Unsure => return Ok(None),
        }
    }
    if emblems.iter().any(|(triggered, statics)| {
        (triggered.iter()).any(|ability| ability.immediate_mana_output().is_some())
            || statics.iter().any(|ability| {
                static_interference(
                    &ability.effect,
                    Holder::Stays,
                    board,
                    |_| true,
                    |_| Some(()),
                )
                .unwrap_or(true)
            })
    }) {
        return Ok(None);
    }
    let follows = (emblems.iter().flat_map(|(_, statics)| *statics))
        .any(|ability| follows_creatures(&ability.effect));
    let mut production = check_battlefield_interference(
        txn,
        proof,
        board,
        lands_read_pt,
        places_counters,
        follows,
        battlefield,
    )?;
    if let Some(production) = &mut production {
        production.holding = keeping;
    }
    Ok(production)
}

/// Resolved effects a condition may end, each with its changes.
type MayEnd<'a> = Vec<(
    &'a effects::ResolvedEffect,
    &'a [crate::engine::ResolvedChange],
)>;

fn scan_resolved_effects<'a>(
    txn: &'a RulesTxn,
    proof: bool,
    board: &mut BoardReads,
) -> Option<MayEnd<'a>> {
    use crate::engine::ResolvedChange;
    use effects::ResolvedEffectKind;
    use mtg_contracts::kir::Until;

    let mut may_end: MayEnd = vec![];
    for effect in txn
        .state
        .rules
        .effects
        .iter()
        .chain(&txn.state.rules.pending_effects)
    {
        match &effect.kind {
            ResolvedEffectKind::Continuous {
                targets, changes, ..
            } => {
                if matches!(effect.duration.until, Until::AsLongAs { .. })
                    && targets
                        .iter()
                        .any(|&target| txn.is_battlefield_object(target))
                {
                    may_end.push((effect, changes));
                }
                // A resolved grant is opaque here: it may read P/T.
                board.reads_pt |= changes
                    .iter()
                    .any(|change| matches!(change, ResolvedChange::GrantAbility { .. }));
            }
            ResolvedEffectKind::Replacement { replacement, .. } => {
                if proof
                    && matches!(
                        replacement.event,
                        mtg_contracts::kir::ReplacedEvent::Move { .. }
                    )
                {
                    return None;
                }
                // CR 615.5: a replacement's follow-up can put counters.
                board.counters_move |= replacement.then.is_some();
            }
            _ => {}
        }
    }
    Some(may_end)
}

fn check_battlefield_interference<'a>(
    txn: &'a RulesTxn,
    proof: bool,
    mut board: BoardReads,
    lands_read_pt: bool,
    places_counters: bool,
    mut follows: bool,
    battlefield: Vec<(&'a Object, &'a Definition, Vec<&'a ManaAbility>)>,
) -> Result<Option<BoardProduction<'a>>, String> {
    use crate::query::production::{Holder, own_change, static_interference};
    use mtg_contracts::kir::StaticEffect;

    let mut reads_battlefield = false;
    let mut changes_counted_facts = false;
    let mut triggers = vec![];
    for (object, definition, abilities) in battlefield {
        let held = triggers.len();
        triggers.extend(
            (definition.triggered.iter())
                .filter(|ability| ability.immediate_mana_output().is_some())
                .map(|ability| (object, ability)),
        );
        if proof && triggers.len() > held {
            return Ok(None);
        }
        for effect in txn.static_abilities_in(object, FunctioningZone::Battlefield)? {
            follows |= follows_creatures(effect);
            // Every source may be a producer in the unbounded ceiling.
            if static_interference(effect, Holder::Bound, board, |_| true, |_| Some(()))
                .unwrap_or(true)
            {
                let own = (own_change(effect, board.counters_move)).filter(|_| !proof);
                match own {
                    Some(OwnChange::Settled) => {}
                    Some(own) if makes_no_mana(txn, object, &abilities)? => {
                        board.creatures_stop |= own == OwnChange::StopsCreature
                            && txn.characteristics(object.id)?.has_type(CardKind::Creature);
                    }
                    _ => return Ok(None),
                }
            }
        }
        // Costs can remove a color or change a replacement's count.
        // Only combine independent offers when those reads stay valid.
        reads_battlefield |= abilities.iter().any(|ability| {
            let production = &ability.production;
            production.reads_colors()
                || (production.conditions())
                    .any(|condition| *condition != mtg_contracts::kir::Cond::lands_played())
        });
        changes_counted_facts |= abilities
            .iter()
            .any(|ability| ability.costs.has_source_object_cost(Sacrifice))
            || definition
                .static_abilities
                .iter()
                .any(|ability| matches!(ability.effect, StaticEffect::DefinePowerToughness { .. }));
    }
    if board.creatures_stop && follows {
        return Ok(None);
    }
    Ok(
        (!(proof && reads_battlefield && changes_counted_facts)).then_some(BoardProduction {
            reads: board,
            lands_read_pt,
            triggers,
            holding: vec![],
            places_counters,
        }),
    )
}

/// CR 113.6b, 611.2b, 611.3a: whether this permanent's controller could make
/// more mana from other sources once a payment has taken it: it is one of
/// those `keeping` a resolved effect going, a static of its own ends, or one
/// of its cards begins to work from the graveyard.
pub(super) fn leaving_frees_mana(
    txn: &RulesTxn,
    object: &Object,
    keeping: &[&Object],
) -> Result<bool, String> {
    if keeping.iter().any(|kept| kept.id == object.id) {
        return Ok(true);
    }
    if (txn.static_abilities_in(object, FunctioningZone::Battlefield)?).any(holds_mana_back) {
        return Ok(true);
    }
    for card in object.components() {
        if gives_mana_from_graveyard(txn.physical_definition(card.card)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// CR 305.6, 605.1a: whether this permanent, with these printed or borrowed
/// mana abilities, makes no mana whether it is a creature or not.
fn makes_no_mana(
    txn: &RulesTxn,
    object: &Object,
    abilities: &[&ManaAbility],
) -> Result<bool, String> {
    Ok(abilities.is_empty()
        && txn.granted_mana_abilities(object.id)?.is_empty()
        && !txn.characteristics(object.id)?.has_type(CardKind::Land))
}

/// How a payment could end an "as long as" effect (CR 611.2b).
pub(super) enum EffectEnd<'a> {
    Never,
    /// Only by taking this permanent off the battlefield.
    WithSource(&'a Object),
    Unsure,
}

/// CR 602.2b, 605.1a, 701.21a: a mana ability taps, moves and sacrifices only
/// permanents of the player who activates it and untaps none, so while no
/// effect ends, another player's keep their place, controller and taps.
pub(super) fn effect_end<'a>(
    txn: &'a RulesTxn,
    payer: PlayerId,
    effect: &effects::ResolvedEffect,
    counters_move: bool,
) -> EffectEnd<'a> {
    use mtg_contracts::kir::{Atom, Cond, Pred, Ref, SetExpr, Until, ZoneExpr};
    let Until::AsLongAs { cond } = &effect.duration.until else {
        return EffectEnd::Never;
    };
    let Ok(source) = txn.current(effect.origin.source) else {
        return EffectEnd::Unsure;
    };
    let keeps_place = |filter: &Pred| {
        (filter.0.iter()).all(|atom| {
            matches!(
                atom,
                Atom::Tapped
                    | Atom::ControlledBy { .. }
                    | Atom::Is {
                        object: Ref::Source
                    }
            )
        })
    };
    let conditions = match cond {
        Cond::All { conditions } => conditions.as_slice(),
        cond => std::slice::from_ref(cond),
    };
    let mut reads_source = false;
    for cond in conditions {
        match cond {
            Cond::Satisfies {
                object: Ref::Source,
                filter,
            } if keeps_place(filter) => reads_source = true,
            Cond::Exists {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
            } if keeps_place(filter)
                && filter.0.contains(&Atom::Is {
                    object: Ref::Source,
                }) =>
            {
                reads_source = true;
            }
            // A recipient that leaves takes nothing but its own changes along.
            Cond::Satisfies {
                object: Ref::Recipient,
                filter,
            } if !counters_move
                && (filter.0.iter()).all(|atom| matches!(atom, Atom::Counters { .. })) => {}
            _ => return EffectEnd::Unsure,
        }
    }
    if reads_source && source.controller == payer {
        EffectEnd::WithSource(source)
    } else {
        EffectEnd::Never
    }
}

/// CR 611.2b: whether production can change when this change to a
/// permanent ends during a payment, as `static_interference` judges a
/// printed one. Losing haste can only lower a ceiling, so only a `proof`
/// minds.
fn ending_interferes(
    change: &crate::engine::ResolvedChange,
    proof: bool,
    board: BoardReads,
) -> bool {
    use crate::engine::ResolvedChange;
    match change {
        ResolvedChange::PowerToughness { .. }
        | ResolvedChange::SetPowerToughness { .. }
        | ResolvedChange::SwitchPowerToughness => board.reads_pt,
        ResolvedChange::AddKeywords { keywords } => {
            proof && board.haste_matters && keywords.has(KeywordAbility::Haste)
        }
        ResolvedChange::RemoveKeywords { keywords }
        | ResolvedChange::ForbidKeywords { keywords } => {
            board.haste_matters && keywords.contains(&KeywordAbility::Haste)
        }
        // CR 702.16: protection never changes what a tap can do.
        ResolvedChange::QualityProtection { .. } => false,
        ResolvedChange::RemoveAllAbilities
        | ResolvedChange::GrantAbility { .. }
        | ResolvedChange::Colors { .. }
        | ResolvedChange::Types { .. }
        | ResolvedChange::Controller { .. }
        | ResolvedChange::Owners
        | ResolvedChange::Exchange { .. } => true,
    }
}

fn chosen_funding_options(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    reserved_tap: Option<ObjectId>,
    priced: &mut Vec<(ManaCost, ManaAbility)>,
) -> Result<Option<Vec<FundingOption>>, String> {
    let one = Quantity::from(1);
    let reserved = reserved_tap == Some(source);
    let mut options = vec![];
    if !reserved {
        options.extend(
            txn.intrinsic_choice_colors(player, source)
                .unwrap_or_default()
                .into_iter()
                .map(|color| FundingOption {
                    units: vec![(color, one.clone())],
                    sacrifices_source: false,
                    taps_source: true,
                }),
        );
    }
    for (slot, ability) in txn.current_mana_abilities(source)? {
        let sacrifices_source = ability.costs.has_source_object_cost(Sacrifice);
        let taps_source = ability.taps_source();
        let consumes_source = taps_source || sacrifices_source;
        if reserved && consumes_source {
            continue;
        }

        // Test non-mana source terms before rejecting the proof for this
        // producer. An inactive independent source cannot become available
        // during this query. Chosen-object validation may reenter funding.
        if txn
            .check_activation_source_terms(player, source, &ability.costs)
            .is_err()
        {
            continue;
        }
        if !consumes_source
            || !moves_no_counter(&ability.costs)
            || ability.condition.is_some()
            || ability.limit.is_some()
            || ability.window.is_some()
            || ability.timing.is_some()
            || ability.spend_restriction.is_some()
            || ability.then.is_some()
            || ability.costs.0.iter().any(|term| {
                !matches!(
                    term,
                    CostTerm::Mana { .. }
                        | CostTerm::TapSource
                        | CostTerm::Object {
                            cost: ObjectCost::Source { action: Sacrifice }
                        }
                )
            })
        {
            return Ok(None);
        }
        if txn
            .validate_permanent_mana_costs(player, source, slot)
            .is_err()
        {
            continue;
        }
        if ability.costs.mana().is_some() || !ability.hybrid_mana.is_empty() {
            // CR 609.4b: other mana than its symbols name may pay it.
            if txn.activation_mana_use(player, source)?.spend().is_some() {
                return Ok(None);
            }
            let price = txn
                .mana_ability_quote(player, source, &ability)?
                .unwrap_or_else(|| ability.costs.fixed_mana());
            priced.push((price, ability));
            continue;
        }

        let reader = ManaReader::of(player, Some(source));
        let active = txn.active_mana_production(reader, &ability.production)?;
        let printed =
            active.options.iter().flatten().all(|output| {
                output.amount.as_fixed().is_some() && output.colors.listed().is_some()
            });
        let ways = match printed {
            true => txn.mana_made(reader, active)?.ways(MAX_MANA_BUNDLES),
            false => None,
        };
        let Some(ways) = ways else {
            return Ok(None);
        };
        options.extend(ways.into_iter().map(|units| FundingOption {
            units,
            sacrifices_source,
            taps_source,
        }));
    }
    // CR 605.3a: a permanent can tap for one ability, then sacrifice
    // itself for another that doesn't tap it.
    let both: Vec<_> = options
        .iter()
        .filter(|tap| tap.taps_source && !tap.sacrifices_source)
        .flat_map(|tap| {
            options
                .iter()
                .filter(|sac| !sac.taps_source)
                .map(|sac| FundingOption {
                    units: tap.units.iter().chain(&sac.units).cloned().collect(),
                    sacrifices_source: true,
                    taps_source: true,
                })
        })
        .collect();
    options.extend(both);
    Ok(Some(options))
}
