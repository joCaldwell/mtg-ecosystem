//! CR 508.1d–k, 509.1c–g, 734.1: price the chosen creatures once, after
//! any declaration taps. Pay in full before they attack or block.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use combat::{Asked, LiveRules, RuleSource, attacked};
use mtg_contracts::kir::{CombatAct, CombatRule, CombatSays, StaticEffect};
use mtg_contracts::{ColorHybridSymbol, HybridPayment};

mod options;

pub type ChosenAttack = (ObjectId, PlayerId, Option<ObjectId>);
type Block = (ObjectId, ObjectId);
/// The player attacked and whether at a planeswalker; None for a block.
pub(super) type Destination = Option<(PlayerId, bool)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeclarationPaymentStage {
    /// CR 508.1g.
    Options,
    Hybrid,
    Mana,
    Spend,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum LockedDeclaration {
    Attack {
        attacks: Vec<ChosenAttack>,
        declaration_taps: Vec<ObjectId>,
    },
    Block {
        blocks: Vec<Block>,
        remaining: Vec<PlayerId>,
    },
}

/// CR 508.1h, 509.1d: a quote precedes the choice of how to pay each symbol.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclarationQuote {
    pub mana: ManaCost,
    pub hybrid_mana: Vec<ColorHybridSymbol>,
}

impl DeclarationQuote {
    fn free() -> Self {
        Self {
            mana: ManaCost::default(),
            hybrid_mana: vec![],
        }
    }

    fn add(&mut self, mana: ManaCost, symbols: &[ColorHybridSymbol]) -> Result<(), String> {
        if self.hybrid_mana.len() + symbols.len() > ManaCost::MAX_REPEATED_COLORED {
            return Err("declaration symbol resource limit".into());
        }
        self.mana.add(&mana);
        self.hybrid_mana.extend_from_slice(symbols);
        Ok(())
    }

    /// The price of `row`'s `charge` in the declaration question.
    pub(super) fn charge(self, row: u32, charge: u32) -> mtg_view::DeclarePrice {
        mtg_view::DeclarePrice {
            row,
            charge,
            mana: self.mana,
            hybrid: self.hybrid_mana,
        }
    }

    pub fn is_free(&self) -> bool {
        self.mana.is_zero() && self.hybrid_mana.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclarationPayment {
    pub player: PlayerId,
    declaration: LockedDeclaration,
    cost: DeclarationQuote,
    /// CR 508.1g: the attackers their controller may exert, and those it does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    offers: Vec<options::AttackOffer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    exerted: Vec<options::AttackOffer>,
    pub stage: DeclarationPaymentStage,
    hybrid: Vec<HybridPayment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) receipts: Vec<ManaActivationReceipt>,
}

impl DeclarationPayment {
    pub(super) fn due(&self) -> ManaCost {
        let mut due = self.cost.mana.clone();
        for choice in &self.hybrid {
            choice.add_to(&mut due);
        }
        due
    }

    pub(super) fn life(&self) -> Quantity {
        payments::phyrexian_life(&self.hybrid)
    }

    pub(super) fn payable(&self, txn: &RulesTxn) -> Result<bool, String> {
        Ok(options::exertable(txn, self)
            && txn.can_pay_for(self.player, &self.due(), declaration_use(txn, self.player)?)?
            && txn.can_pay_life(self.player, &self.life())?)
    }

    fn taps(&self) -> &[ObjectId] {
        match &self.declaration {
            LockedDeclaration::Attack {
                declaration_taps, ..
            } => declaration_taps,
            LockedDeclaration::Block { .. } => &[],
        }
    }

    /// Whether the declaration taps come before a decision, so that they are
    /// applied ahead of the declaration itself.
    fn waits(&self) -> bool {
        !self.cost.is_free() || !self.offers.is_empty()
    }

    /// The stage once every optional cost is chosen (CR 508.1h).
    fn priced_stage(&self) -> DeclarationPaymentStage {
        if self.cost.is_free() {
            DeclarationPaymentStage::Spend
        } else if self.cost.hybrid_mana.is_empty() {
            DeclarationPaymentStage::Mana
        } else {
            DeclarationPaymentStage::Hybrid
        }
    }
}

// CR 106.6: neither declaration is a spell or an ability. The locked total
// keeps no symbols, so mana spendable only on {X} costs is refused here even
// for a tax printed as {X} (CR 107.3).
pub(super) fn declaration_use(
    txn: &RulesTxn,
    player: PlayerId,
) -> Result<payments::ManaUse, String> {
    payments::ManaUse::other(txn, player, payments::CostMarks::default())
}

impl RulesTxn {
    /// CR 508.1d, 509.1c: what declaring `creature` alone at each
    /// destination costs. No requirement can oblige one with a price.
    #[inline]
    pub(super) fn declaration_prices(
        &self,
        creature: ObjectId,
        destinations: &[Destination],
    ) -> Result<Vec<DeclarationQuote>, String> {
        declaration_prices(self, creature, destinations)
    }

    /// Quote the declaring seat's proposed choices without mutating the game.
    #[inline]
    pub fn quote_declaration_cost(
        &self,
        viewer: PlayerId,
        answer: &Answer,
    ) -> Result<DeclarationQuote, String> {
        quote_declaration_cost(self, viewer, answer)
    }

    #[inline]
    pub(super) fn begin_declaration(&mut self, input: PendingInput) -> Result<(), String> {
        begin_declaration(self, input)
    }

    #[inline]
    pub(super) fn confirm_attack_declaration(
        &mut self,
        attacks: &[ChosenAttack],
    ) -> Result<(), String> {
        confirm_attack_declaration(self, attacks)
    }

    #[inline]
    pub(super) fn confirm_block_declaration(
        &self,
        player: PlayerId,
        blocks: &[Block],
    ) -> Result<(), String> {
        confirm_block_declaration(self, player, blocks)
    }

    #[inline]
    pub(super) fn declaration_tap_recorded(&self, object: ObjectId) -> bool {
        declaration_tap_recorded(self, object)
    }

    /// CR 734.1: an abandoned declaration undoes its own taps without
    /// creating untap occurrences. Retained mana has its own undo authority.
    #[inline]
    pub(super) fn undo_declaration_taps(&mut self) -> Result<(), String> {
        undo_declaration_taps(self)
    }

    #[inline]
    pub(super) fn declaration_options_moot(&self, payment: &DeclarationPayment) -> bool {
        declaration_options_moot(self, payment)
    }

    #[inline]
    pub(super) fn declaration_payment_request(
        &self,
        payment: &DeclarationPayment,
    ) -> Result<Decision<Rules>, String> {
        declaration_payment_request(self, payment)
    }

    /// CR 508.1, 734.1: an unpaid declaration is illegal; the game returns
    /// to the declaration. Mana activations are reversed where they can be
    /// when `undo` asks for it.
    #[inline]
    pub(super) fn abandon_declaration_payment(
        &mut self,
        payment: &DeclarationPayment,
        undo: bool,
    ) -> Result<(), String> {
        abandon_declaration_payment(self, payment, undo)
    }

    #[inline]
    pub(super) fn declaration_payment_step(
        &mut self,
        payment: DeclarationPayment,
    ) -> Result<(), String> {
        declaration_payment_step(self, payment)
    }

    /// Snapshot invariant: the payment is the declaring player's locked-in
    /// cost for a nonempty declaration.
    #[inline]
    pub(crate) fn validate_declaration_payment(
        &self,
        payment: &DeclarationPayment,
    ) -> Result<(), String> {
        validate_declaration_payment(self, payment)
    }

    /// A departure of the declaring player during the payment (a
    /// concession) abandons the declaration (CR 800.4a).
    #[inline]
    pub(super) fn revalidate_declaration_payment_departure(&mut self) -> Result<(), String> {
        revalidate_declaration_payment_departure(self)
    }
}

#[inline]
fn declaration_options_moot(txn: &RulesTxn, payment: &DeclarationPayment) -> bool {
    options::moot(txn, payment)
}

fn declaration_taps(
    txn: &RulesTxn,
    attackers: impl IntoIterator<Item = ObjectId>,
) -> Result<Vec<ObjectId>, String> {
    let mut taps = Vec::new();
    for object in attackers {
        if !txn.has_keyword(object, KeywordAbility::Vigilance)? {
            taps.push(object);
        }
    }
    Ok(taps)
}
fn apply_declaration_taps(txn: &mut RulesTxn, taps: &[ObjectId]) -> Result<(), String> {
    for &object in taps {
        txn.apply_occurrence(&ProposedEvent::Tap { object })?;
    }
    Ok(())
}

/// CR 508.1g-h, 509.1d: conditions, affected sets and multipliers are
/// read from one board. Only the attack side projects declaration taps.
/// None when nothing on the board says what is `asked`.
fn read_tapped<T>(
    txn: &RulesTxn,
    asked: Asked,
    taps: &[ObjectId],
    read: impl FnOnce(&RulesTxn, &[LiveRules]) -> Result<T, String>,
) -> Result<Option<T>, String> {
    let summary = txn.static_summary();
    // A tap can turn on a condition or reveal a suppressed ability.
    let wanted = asked.wanted();
    let printed = || {
        (summary.unresolved || summary.combat_rules)
            && txn.indexed_battlefield_statics(None).any(
                |(_, _, effect)| matches!(effect, StaticEffect::Rule { rule, .. } if wanted(rule)),
            )
    };
    let set = |effect: &ResolvedEffect| {
        matches!(&effect.kind, ResolvedEffectKind::Combat { rules, .. }
            if rules.iter().any(|rule| asked.wants(rule)))
    };
    if !txn.state.rules.effects.iter().any(set) && !printed() {
        return Ok(None);
    }
    let mut projected;
    let state = if taps.is_empty() {
        txn
    } else {
        projected = txn.fork();
        apply_declaration_taps(&mut projected, taps)?;
        &projected
    };
    let live = state.combat_rules(None, asked)?;
    read(state, &live).map(Some)
}

fn price(
    txn: &RulesTxn,
    subjects: impl IntoIterator<Item = (ObjectId, Destination)>,
    taps: &[ObjectId],
) -> Result<DeclarationQuote, String> {
    let total = read_tapped(txn, Asked::Price, taps, |state, live| {
        let mut total = DeclarationQuote::free();
        for (creature, destination) in subjects {
            let charge = creature_cost(state, live, creature, destination)?;
            if !charge.is_free() {
                total.add(charge.mana, &charge.hybrid_mana)?;
            }
        }
        Ok(total)
    })?;
    Ok(total.unwrap_or_else(DeclarationQuote::free))
}

fn declaration_prices(
    txn: &RulesTxn,
    creature: ObjectId,
    destinations: &[Destination],
) -> Result<Vec<DeclarationQuote>, String> {
    let taps = match destinations {
        [Some(_), ..] => declaration_taps(txn, [creature])?,
        _ => vec![],
    };
    let prices = read_tapped(txn, Asked::Price, &taps, |state, live| {
        destinations
            .iter()
            .map(|to| creature_cost(state, live, creature, *to))
            .collect()
    })?;
    Ok(prices.unwrap_or_else(|| vec![DeclarationQuote::free(); destinations.len()]))
}

fn creature_cost(
    state: &RulesTxn,
    live: &[LiveRules],
    creature: ObjectId,
    destination: Destination,
) -> Result<DeclarationQuote, String> {
    let mut charge = DeclarationQuote::free();
    let applies = |act, other: &_| match destination {
        None => act == CombatAct::Block,
        Some((player, walker)) => act == CombatAct::Attack && attacked(other, player, walker),
    };
    let asked = live.iter().filter(|live| {
        live.rules.iter().any(
            |rule| matches!(rule, CombatRule::Declare { act, other, .. } if applies(*act, other)),
        )
    });
    for live in state.combat_rules_on(asked, creature, None)? {
        for rule in &live.rules {
            let CombatRule::Declare {
                act,
                other,
                says:
                    CombatSays::Price {
                        mana,
                        hybrid_mana,
                        multiplier,
                    },
            } = rule
            else {
                continue;
            };
            if !applies(*act, other) {
                continue;
            }
            let each = if let Some(amount) = multiplier {
                let RuleSource::Static(source) = live.source else {
                    return Err("declaration cost multiplier without a source".into());
                };
                let n = state
                    .cost_amount(state.current(source)?, amount)?
                    .ok_or("invalid declaration cost multiplier")?;
                mana.times(&n)?
            } else {
                mana.clone()
            };
            charge.add(each, hybrid_mana)?;
        }
    }
    Ok(charge)
}

/// CR 509.1c–d: one creature blocking several attackers incurs one cost.
fn block_cost(txn: &RulesTxn, blocks: &[Block]) -> Result<DeclarationQuote, String> {
    let mut seen = BTreeSet::new();
    price(
        txn,
        blocks
            .iter()
            .filter_map(|&(b, _)| seen.insert(b).then_some((b, None))),
        &[],
    )
}

fn lock(
    txn: &RulesTxn,
    input: &PendingInput,
) -> Result<(LockedDeclaration, DeclarationQuote), String> {
    if txn.combat_decision_player() != Some(input.player) || !txn.is_live(input.player) {
        return Err("invalid combat chooser".into());
    }
    input.decision.check(&input.answer)?;
    let declaration = chosen(txn, input)?;
    let cost = match &declaration {
        LockedDeclaration::Attack {
            attacks,
            declaration_taps,
        } => price(
            txn,
            attacks
                .iter()
                .map(|&(a, d, pw)| (a, Some((d, pw.is_some())))),
            declaration_taps,
        )?,
        LockedDeclaration::Block { blocks, .. } => block_cost(txn, blocks)?,
    };
    Ok((declaration, cost))
}

/// The creatures picked and what each attacks or blocks, legal or not.
fn chosen(txn: &RulesTxn, input: &PendingInput) -> Result<LockedDeclaration, String> {
    let pairs = input.declarations()?;
    match &txn.state.rules.frame {
        Frame::Attackers => {
            let attacks = pairs
                .into_iter()
                .map(|(subject, target)| match target {
                    Candidate::Player { player } => Ok((subject, *player, None)),
                    Candidate::Object { object } => {
                        Ok((subject, txn.current(*object)?.controller, Some(*object)))
                    }
                    _ => Err("invalid combat target".to_owned()),
                })
                .collect::<Result<Vec<_>, _>>()?;
            let declaration_taps = declaration_taps(txn, attacks.iter().map(|a| a.0))?;
            Ok(LockedDeclaration::Attack {
                attacks,
                declaration_taps,
            })
        }
        Frame::Blockers { remaining } => {
            let blocks = pairs
                .into_iter()
                .map(|(subject, target)| match target {
                    Candidate::Object { object } => Ok((subject, *object)),
                    _ => Err("invalid combat target"),
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(LockedDeclaration::Block {
                blocks,
                remaining: remaining.clone(),
            })
        }
        _ => Err("missing combat declaration".into()),
    }
}

fn quote_declaration_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    answer: &Answer,
) -> Result<DeclarationQuote, String> {
    if txn.combat_decision_player() != Some(viewer) {
        return Err("no declaration to quote".into());
    }
    Ok(lock(txn, &proposed(txn, viewer, answer.clone())?)?.1)
}

fn proposed(txn: &RulesTxn, viewer: PlayerId, answer: Answer) -> Result<PendingInput, String> {
    let decision = txn.combat_request()?.ok_or("no declaration to quote")?;
    Ok(PendingInput {
        input: AcceptedInput {
            decision_id: decision.id,
            player: viewer,
            answer,
        },
        decision,
    })
}

/// The seat whose declaration waits for its costs, if any.
pub(super) fn paying_declaration(txn: &RulesTxn) -> Option<PlayerId> {
    open_payment(txn).map(|payment| payment.player)
}

fn open_payment(txn: &RulesTxn) -> Option<&DeclarationPayment> {
    txn.state.rules.all_frames().find_map(|frame| match frame {
        Frame::DeclarationPayment { payment } => Some(payment),
        _ => None,
    })
}

/// The defending players still to declare blockers (CR 509.1).
pub(super) fn undeclared_blockers(txn: &RulesTxn) -> &[PlayerId] {
    let mut frames = txn.state.rules.all_frames();
    let found = frames.find_map(|frame| match frame {
        Frame::Blockers { remaining } => Some(remaining),
        Frame::DeclarationPayment { payment } => match &payment.declaration {
            LockedDeclaration::Block { remaining, .. } => Some(remaining),
            LockedDeclaration::Attack { .. } => None,
        },
        _ => None,
    });
    found.map_or(&[], Vec::as_slice)
}

/// Make the declaration being paid for on `copy`, without its costs. Its
/// creatures are tapped already.
pub(super) fn declare_open_payment(txn: &RulesTxn, copy: &mut RulesTxn) -> Result<(), String> {
    let payment = open_payment(txn).ok_or("no declaration being paid for")?;
    let mut declaration = payment.declaration.clone();
    if let LockedDeclaration::Attack {
        declaration_taps, ..
    } = &mut declaration
    {
        declaration_taps.clear();
    }
    declare_free(copy, payment.player, declaration)
}

/// Make the declaration `picks` describe on `copy`. A draft may still break
/// a requirement or a restriction, but names only what each creature may.
pub(super) fn declare_draft(
    txn: &RulesTxn,
    copy: &mut RulesTxn,
    viewer: PlayerId,
    picks: &[Vec<u32>],
) -> Result<(), String> {
    if txn.combat_decision_player() != Some(viewer) || !txn.is_live(viewer) {
        return Err("no declaration to draft".into());
    }
    let answer = Answer::Pick {
        picks: picks.to_vec(),
    };
    let input = proposed(txn, viewer, answer)?;
    let Shape::Declare(problem) = &input.decision.shape else {
        return Err("no declaration to draft".into());
    };
    let named = |(row, picked): (&DeclareRow, &Vec<u32>)| {
        picked.len() <= row.most as usize
            && picked.iter().collect::<BTreeSet<_>>().len() == picked.len()
            && picked.iter().all(|index| row.allowed.contains(index))
    };
    if picks.len() != problem.rows.len() || !problem.rows.iter().zip(picks).all(named) {
        return Err("invalid declaration draft".into());
    }
    declare_free(copy, viewer, chosen(txn, &input)?)
}

fn declare_free(
    copy: &mut RulesTxn,
    player: PlayerId,
    declaration: LockedDeclaration,
) -> Result<(), String> {
    let payment = DeclarationPayment {
        player,
        declaration,
        cost: DeclarationQuote::free(),
        offers: vec![],
        exerted: vec![],
        stage: DeclarationPaymentStage::Spend,
        hybrid: vec![],
        receipts: vec![],
    };
    finish_declaration(copy, payment, vec![])
}

fn begin_declaration(txn: &mut RulesTxn, input: PendingInput) -> Result<(), String> {
    let (declaration, cost) = lock(txn, &input)?;
    let offers = match &declaration {
        LockedDeclaration::Attack {
            attacks,
            declaration_taps,
        } => options::offers(txn, attacks, declaration_taps)?,
        LockedDeclaration::Block { .. } => vec![],
    };
    let mut payment = DeclarationPayment {
        player: input.player,
        declaration,
        cost,
        offers,
        exerted: vec![],
        stage: DeclarationPaymentStage::Options,
        hybrid: vec![],
        receipts: vec![],
    };
    if payment.offers.is_empty() {
        payment.stage = payment.priced_stage();
    }
    if !payment.waits() {
        return finish_declaration(txn, payment, vec![]);
    }
    // Tap now, publish evidence only when the declaration succeeds.
    apply_declaration_taps(txn, payment.taps())?;
    txn.rules_mut().frame = Frame::DeclarationPayment { payment };
    Ok(())
}

/// CR 508.1j-k, 509.1f-g: `paid`, then the exerted creatures, then the
/// declaration itself, as one ordered batch.
fn finish_declaration(
    txn: &mut RulesTxn,
    payment: DeclarationPayment,
    mut paid: Vec<EventGroup>,
) -> Result<(), String> {
    let proposed = declaration_event(txn, &payment)?;
    paid.extend(options::exert_events(txn, &payment)?);
    txn.rules_mut().frame = Frame::DeclarationPayment {
        payment: payment.clone(),
    };
    if paid.is_empty() {
        txn.commit(proposed, BatchCause::Combat)?;
    } else {
        paid.push(EventGroup::Occurrence { proposed });
        txn.commit_batch(BatchCause::Combat, EventGroup::Ordered { children: paid })?;
    }
    resume_declaration(txn, &payment, true)
}

/// CR 508.1k, 509.1g: eligibility was checked before the mana window.
/// Tapping for mana doesn't remove a chosen blocker. Leaving play does.
fn declaration_event(
    txn: &RulesTxn,
    payment: &DeclarationPayment,
) -> Result<ProposedEvent, String> {
    let player = payment.player;
    Ok(match &payment.declaration {
        LockedDeclaration::Attack { attacks, .. } => {
            let mut surviving = vec![];
            for &attack in attacks {
                if txn.is_battlefield_creature(attack.0)?
                    && txn.current(attack.0)?.controller == player
                {
                    surviving.push(attack);
                }
            }
            ProposedEvent::DeclareAttackers { attacks: surviving }
        }
        LockedDeclaration::Block { blocks, .. } => {
            let mut surviving = vec![];
            for &(b, a) in blocks {
                if txn.is_battlefield_creature(b)?
                    && txn.current(b)?.controller == player
                    && txn
                        .state
                        .rules
                        .combat
                        .iter()
                        .any(|attack| attack.attacker == a && attack.defender == player)
                {
                    surviving.push((b, a));
                }
            }
            ProposedEvent::DeclareBlockers {
                player,
                blocks: surviving,
            }
        }
    })
}

fn confirm_attack_declaration(txn: &mut RulesTxn, attacks: &[ChosenAttack]) -> Result<(), String> {
    let Frame::DeclarationPayment { payment } = &txn.state.rules.frame else {
        return Err("missing locked attack declaration".into());
    };
    if payment.stage != DeclarationPaymentStage::Spend
        || txn.state.rules.active != Some(payment.player)
        || !matches!(declaration_event(txn, payment)?, ProposedEvent::DeclareAttackers { attacks: ref chosen } if chosen == attacks)
    {
        return Err("invalid locked attack declaration".into());
    }
    if !payment.waits() {
        // Release the frame borrow before applying taps to the same transaction.
        let taps = payment.taps().to_vec();
        apply_declaration_taps(txn, &taps)?;
    }
    Ok(())
}

fn confirm_block_declaration(
    txn: &RulesTxn,
    player: PlayerId,
    blocks: &[Block],
) -> Result<(), String> {
    let Frame::DeclarationPayment { payment } = &txn.state.rules.frame else {
        return Err("missing locked block declaration".into());
    };
    if payment.stage != DeclarationPaymentStage::Spend
        || payment.player != player
        || !matches!(declaration_event(txn, payment)?, ProposedEvent::DeclareBlockers { blocks: ref chosen, .. } if chosen == blocks)
    {
        return Err("invalid locked block declaration".into());
    }
    Ok(())
}
fn declaration_tap_recorded(txn: &RulesTxn, object: ObjectId) -> bool {
    matches!(&txn.state.rules.frame, Frame::DeclarationPayment { payment }
            if payment.taps().contains(&object))
}
fn undo_declaration_taps(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::DeclarationPayment { payment } =
        txn.underlying_mana_frame(&txn.state.rules.frame)?
    else {
        return Ok(());
    };
    let taps = payment.taps().to_vec();
    for id in taps {
        if let Some(object) = txn.rules_mut().objects.get_mut(&id.card)
            && object.id == id
            && object.zone == Zone::Battlefield
        {
            object.tapped = false;
        }
    }
    Ok(())
}

fn declaration_payment_request(
    txn: &RulesTxn,
    payment: &DeclarationPayment,
) -> Result<Decision<Rules>, String> {
    if payment.stage == DeclarationPaymentStage::Options {
        return Ok(options::request(txn, payment));
    }
    if payment.stage == DeclarationPaymentStage::Hybrid {
        return txn.hybrid_pick(payment.player, &payment.cost.hybrid_mana);
    }
    txn.payment_decision(
        payment.player,
        Some(PaymentAnchor::Declaration),
        payment.due(),
        Some(payment.life()),
        None,
        payment.stage == DeclarationPaymentStage::Mana,
    )
}

fn resume_declaration(
    txn: &mut RulesTxn,
    payment: &DeclarationPayment,
    declared: bool,
) -> Result<(), String> {
    match &payment.declaration {
        LockedDeclaration::Attack { .. } if declared => return txn.grant_turn_priority(),
        LockedDeclaration::Attack { .. } => txn.rules_mut().frame = Frame::Attackers,
        LockedDeclaration::Block { remaining, .. } => {
            txn.rules_mut().frame = Frame::Blockers {
                remaining: remaining[usize::from(declared)..].to_vec(),
            };
        }
    }
    txn.revalidate_combat_departure()
}

fn abandon_declaration_payment(
    txn: &mut RulesTxn,
    payment: &DeclarationPayment,
    undo: bool,
) -> Result<(), String> {
    if undo && txn.is_live(payment.player) {
        txn.undo_mana_receipts(payment.player, &payment.receipts)?;
    }
    txn.undo_declaration_taps()?;
    resume_declaration(txn, payment, false)
}

/// CR 508.1g-h: lock the optional costs `picked`, then the total cost.
fn choose_options(
    txn: &mut RulesTxn,
    mut payment: DeclarationPayment,
    picked: &[ObjectId],
) -> Result<(), String> {
    let exerted = payment.offers.iter().copied();
    payment.exerted = exerted.filter(|o| picked.contains(&o.object)).collect();
    payment.stage = payment.priced_stage();
    if payment.cost.is_free() {
        return finish_declaration(txn, payment, vec![]);
    }
    txn.rules_mut().frame = Frame::DeclarationPayment { payment };
    Ok(())
}

fn declaration_payment_step(
    txn: &mut RulesTxn,
    mut payment: DeclarationPayment,
) -> Result<(), String> {
    use DeclarationPaymentStage as Stage;
    if options::moot(txn, &payment) {
        return choose_options(txn, payment, &[]);
    }
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing declaration payment input")?;
    let player = payment.player;
    if input.player != player {
        return Err("declaration payment input from another player".into());
    }
    match (&input.answer, payment.stage) {
        (_, Stage::Options) => return choose_options(txn, payment, &input.objects()?),
        (_, Stage::Hybrid) => {
            payment.hybrid = input.hybrid_colors(&payment.cost.hybrid_mana)?;
            stack_costs::validate_hybrid_choice(&payment.cost.hybrid_mana, &payment.hybrid)?;
            // CR 508.1i, 509.1e: mana abilities come before the payment.
            let asks_mana = payment.due() != zero_mana_cost();
            if !chosen_cost::life_in_reach(txn, player, &payment.life(), asks_mana)? {
                return txn.abandon_declaration_payment(&payment, true);
            }
            payment.stage = Stage::Mana;
        }
        (
            Answer::Pay {
                pay: PayAnswer::Activate { source, .. },
            },
            Stage::Mana,
        ) => {
            let object = input.mana_source(*source)?;
            return txn.begin_payment_mana(&input, object, Frame::DeclarationPayment { payment });
        }
        (
            Answer::Pay {
                pay: PayAnswer::Finish { undo_on_failure },
            },
            Stage::Mana,
        ) => {
            if !payment.payable(txn)? {
                return txn.abandon_declaration_payment(&payment, *undo_on_failure);
            }
            payment.stage = Stage::Spend;
        }
        (Answer::Pay { pay }, Stage::Spend) => {
            let use_on = declaration_use(txn, player)?;
            let spending = txn.selected_mana(player, &use_on, pay)?;
            let cost = use_on.due(&payment.due());
            let life = payment.life();
            // CR 800.4a: an exerted creature may have left with its owner.
            if !payment.payable(txn)? {
                return txn.abandon_declaration_payment(&payment, true);
            }
            txn.validate_spending(player, &cost, &use_on, &spending)?;
            let mut children = vec![EventGroup::Occurrence {
                proposed: ProposedEvent::PayManaSelected {
                    player,
                    cost,
                    spending,
                },
            }];
            if life > Quantity::zero() {
                children.push(EventGroup::Occurrence {
                    proposed: activation_payment::life_cost_event(player, life),
                });
            }
            return finish_declaration(txn, payment, children);
        }
        _ => return Err("declaration payment input invariant".into()),
    }
    txn.rules_mut().frame = Frame::DeclarationPayment { payment };
    Ok(())
}

/// Tests only what must hold at this moment, never what a legal play can change.
fn validate_declaration_payment(
    txn: &RulesTxn,
    payment: &DeclarationPayment,
) -> Result<(), String> {
    use DeclarationPaymentStage as Stage;
    let symbols = &payment.cost.hybrid_mana;
    let announced = match payment.stage {
        Stage::Options => payment.hybrid.is_empty() && payment.receipts.is_empty(),
        Stage::Hybrid => {
            payment.hybrid.is_empty() && payment.receipts.is_empty() && !symbols.is_empty()
        }
        _ if symbols.is_empty() => payment.hybrid.is_empty(),
        _ => stack_costs::validate_hybrid_choice(symbols, &payment.hybrid).is_ok(),
    };
    if payment.player.0 >= 4
        || !txn.is_live(payment.player)
        || !announced
        || (payment.cost.is_free() && payment.stage != Stage::Options)
        || !options::valid(payment)
        || payment.cost.mana.generic.is_negative()
        || symbols.len() > ManaCost::MAX_REPEATED_COLORED
        || !symbols.iter().all(ColorHybridSymbol::is_phyrexian)
        || payment.receipts.iter().any(|r| r.player != payment.player)
        || (payment.stage == Stage::Spend
            && !txn.can_pay_for(
                payment.player,
                &payment.due(),
                declaration_use(txn, payment.player)?,
            )?)
    {
        return Err("declaration payment invariant".into());
    }
    match &payment.declaration {
        LockedDeclaration::Attack {
            attacks,
            declaration_taps,
        } => {
            if txn.state.rules.active != Some(payment.player)
                || txn.state.rules.turn.step != TurnStep::DeclareAttackers
                || attacks.is_empty()
            {
                return Err("attack payment invariant".into());
            }
            let mut seen = BTreeSet::new();
            let mut taps = declaration_taps.iter().copied().peekable();
            for &(object, defender, _) in attacks {
                if !seen.insert(object)
                    || defender == payment.player
                    || !txn.state.rules.original_seating.contains(&defender)
                {
                    return Err("attack payment declaration invariant".into());
                }
                if taps.next_if_eq(&object).is_some()
                    && txn
                        .current(object)
                        .is_ok_and(|o| o.zone != Zone::Battlefield || !o.tapped)
                {
                    return Err("attack payment declaration taps invariant".into());
                }
            }
            if taps.next().is_some() {
                return Err("attack payment declaration taps invariant".into());
            }
        }
        LockedDeclaration::Block { blocks, remaining } => {
            if txn.state.rules.turn.step != TurnStep::DeclareBlockers
                || remaining.first() != Some(&payment.player)
                || remaining.iter().copied().collect::<BTreeSet<_>>().len() != remaining.len()
                || remaining
                    .iter()
                    .any(|p| !txn.state.rules.original_seating.contains(p))
                || blocks.is_empty()
            {
                return Err("block payment seat invariant".into());
            }
            let mut seen = BTreeSet::new();
            if !blocks.iter().all(|pair| seen.insert(pair)) {
                return Err("block payment declaration invariant".into());
            }
            // CR 506.4, 509.1d-g, 800.4a: a mana ability, even an unfinished
            // one, or a departure can take creatures out of the declaration.
            // The price stays locked, and `declaration_event` drops the pairs
            // that are gone. Accepted-input replay authenticates both.
            let mut seats = txn.state.rules.original_seating.iter();
            if payment.receipts.is_empty()
                && matches!(txn.state.rules.frame, Frame::DeclarationPayment { .. })
                && seats.all(|seat| txn.is_live(*seat))
            {
                for &(blocker, attacker) in blocks {
                    let controlled = txn.current(blocker).is_ok_and(|o| {
                        o.zone == Zone::Battlefield && o.controller == payment.player
                    });
                    let mut combat = txn.state.rules.combat.iter();
                    if !controlled
                        || !combat.any(|a| a.attacker == attacker && a.defender == payment.player)
                    {
                        return Err("block payment declaration invariant".into());
                    }
                }
                if block_cost(txn, blocks)? != payment.cost {
                    return Err("block payment cost invariant".into());
                }
            }
        }
    }
    txn.validate_mana_receipt_conditions(&payment.receipts)
}

fn revalidate_declaration_payment_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::DeclarationPayment { payment } = &txn.state.rules.frame else {
        return Ok(());
    };
    if txn.is_live(payment.player) && txn.state.rules.active.is_some() {
        return Ok(());
    }
    let payment = payment.clone();
    txn.rules_mut().pending = None;
    txn.abandon_declaration_payment(&payment, false)
}
