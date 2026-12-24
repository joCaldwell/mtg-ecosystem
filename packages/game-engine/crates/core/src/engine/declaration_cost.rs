//! CR 508.1d–k, 509.1c–g, 734.1: price the chosen creatures once, after
//! any declaration taps. Pay in full before they attack or block.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use combat::{Asked, LiveRules, RuleSource, attacked};
use mtg_contracts::ColorHybridSymbol;
use mtg_contracts::kir::{CombatAct, CombatRule, CombatSays, Cost, ManaPrice, StaticEffect};

mod options;

pub type ChosenAttack = (ObjectId, PlayerId, Option<ObjectId>);
type Block = (ObjectId, ObjectId);
/// The player attacked and whether at a planeswalker; None for a block.
pub(super) type Destination = Option<(PlayerId, bool)>;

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

/// CR 508.1h, 509.1d: `total` with one more creature's charge.
fn add(total: &mut ManaPrice, base: &ManaCost, hybrid: &[ColorHybridSymbol]) -> Result<(), String> {
    if total.hybrid.len() + hybrid.len() > ManaCost::MAX_REPEATED_COLORED {
        return Err("declaration symbol resource limit".into());
    }
    total.base.add(base);
    total.hybrid.extend_from_slice(hybrid);
    Ok(())
}

/// CR 508.1, 509.1: the chosen creatures, while their player pays for them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Declaration {
    chosen: LockedDeclaration,
    /// CR 508.1h, 509.1d: read once; no cost when nothing taxes them.
    pub(super) price: Cost,
    /// CR 508.1g: the attackers their controller may exert, and those it does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    offers: Vec<options::AttackOffer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    exerted: Vec<options::AttackOffer>,
}

impl Declaration {
    fn new(chosen: LockedDeclaration, price: ManaPrice) -> Self {
        Self {
            chosen,
            price: Cost {
                mana: (!price.is_free()).then_some(price),
                ..Cost::default()
            },
            offers: vec![],
            exerted: vec![],
        }
    }

    fn taps(&self) -> &[ObjectId] {
        match &self.chosen {
            LockedDeclaration::Attack {
                declaration_taps, ..
            } => declaration_taps,
            LockedDeclaration::Block { .. } => &[],
        }
    }

    /// Whether the declaration taps come before a decision, so that they are
    /// applied ahead of the declaration itself.
    fn waits(&self) -> bool {
        self.price.mana.is_some() || !self.offers.is_empty()
    }

    /// CR 508.1j-k, 509.1f-g: the exerted creatures, then the declaration.
    pub(super) fn events(
        &self,
        txn: &RulesTxn,
        player: PlayerId,
    ) -> Result<Vec<ProposedEvent>, String> {
        let mut events = self.exert_events(txn)?;
        events.push(declaration_event(txn, player, &self.chosen)?);
        Ok(events)
    }

    /// CR 508.1, 734.1: once it is `declared`, or back to the declaration
    /// when it stays unpaid, which is illegal.
    pub(super) fn go_on(&self, txn: &mut RulesTxn, declared: bool) -> Result<(), String> {
        if !declared {
            txn.undo_declaration_taps()?;
        }
        match &self.chosen {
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
}

impl RulesTxn {
    /// CR 508.1d, 509.1c: what declaring `creature` alone at each
    /// destination costs. No requirement can oblige one with a price.
    #[inline]
    pub(super) fn declaration_prices(
        &self,
        creature: ObjectId,
        destinations: &[Destination],
    ) -> Result<Vec<ManaPrice>, String> {
        declaration_prices(self, creature, destinations)
    }

    /// Quote the declaring seat's proposed choices without mutating the game.
    #[inline]
    pub fn quote_declaration_cost(
        &self,
        viewer: PlayerId,
        answer: &Answer,
    ) -> Result<ManaPrice, String> {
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
}

/// The price of `row`'s `charge` in the declaration question.
pub(super) fn charge(price: ManaPrice, row: u32, charge: u32) -> mtg_view::DeclarePrice {
    mtg_view::DeclarePrice {
        row,
        charge,
        mana: price.base,
        hybrid: price.hybrid,
    }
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
) -> Result<ManaPrice, String> {
    let total = read_tapped(txn, Asked::Price, taps, |state, live| {
        let mut total = ManaPrice::default();
        for (creature, destination) in subjects {
            let charge = creature_cost(state, live, creature, destination)?;
            if !charge.is_free() {
                add(&mut total, &charge.base, &charge.hybrid)?;
            }
        }
        Ok(total)
    })?;
    Ok(total.unwrap_or_else(ManaPrice::default))
}

fn declaration_prices(
    txn: &RulesTxn,
    creature: ObjectId,
    destinations: &[Destination],
) -> Result<Vec<ManaPrice>, String> {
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
    Ok(prices.unwrap_or_else(|| vec![ManaPrice::default(); destinations.len()]))
}

fn creature_cost(
    state: &RulesTxn,
    live: &[LiveRules],
    creature: ObjectId,
    destination: Destination,
) -> Result<ManaPrice, String> {
    let mut charge = ManaPrice::default();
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
            add(&mut charge, &each, hybrid_mana)?;
        }
    }
    Ok(charge)
}

/// CR 509.1c–d: one creature blocking several attackers incurs one cost.
fn block_cost(txn: &RulesTxn, blocks: &[Block]) -> Result<ManaPrice, String> {
    let mut seen = BTreeSet::new();
    price(
        txn,
        blocks
            .iter()
            .filter_map(|&(b, _)| seen.insert(b).then_some((b, None))),
        &[],
    )
}

fn lock(txn: &RulesTxn, input: &PendingInput) -> Result<(LockedDeclaration, ManaPrice), String> {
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
) -> Result<ManaPrice, String> {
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
    open_payment(txn).map(|(player, _)| player)
}

fn open_payment(txn: &RulesTxn) -> Option<(PlayerId, &Declaration)> {
    txn.state.rules.all_frames().find_map(|frame| match frame {
        Frame::Paying { payment } => Some((payment.payer, payment.declaration()?)),
        _ => None,
    })
}

/// The defending players still to declare blockers (CR 509.1).
pub(super) fn undeclared_blockers(txn: &RulesTxn) -> &[PlayerId] {
    let mut frames = txn.state.rules.all_frames();
    let found = frames.find_map(|frame| match frame {
        Frame::Blockers { remaining } => Some(remaining),
        Frame::Paying { payment } => match &payment.declaration()?.chosen {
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
    let (player, open) = open_payment(txn).ok_or("no declaration being paid for")?;
    let mut chosen = open.chosen.clone();
    if let LockedDeclaration::Attack {
        declaration_taps, ..
    } = &mut chosen
    {
        declaration_taps.clear();
    }
    declare(copy, player, Declaration::new(chosen, ManaPrice::default()))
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
    let chosen = chosen(txn, &input)?;
    declare(copy, viewer, Declaration::new(chosen, ManaPrice::default()))
}

fn begin_declaration(txn: &mut RulesTxn, input: PendingInput) -> Result<(), String> {
    let (chosen, price) = lock(txn, &input)?;
    let mut declaration = Declaration::new(chosen, price);
    if let LockedDeclaration::Attack {
        attacks,
        declaration_taps,
    } = &declaration.chosen
    {
        declaration.offers = options::offers(txn, attacks, declaration_taps)?;
    }
    if declaration.waits() {
        // Tap now, publish evidence only when the declaration succeeds.
        apply_declaration_taps(txn, declaration.taps())?;
    }
    declare(txn, input.player, declaration)
}

fn declare(txn: &mut RulesTxn, player: PlayerId, declaration: Declaration) -> Result<(), String> {
    payment::paying::begin_own(txn, PayFor::Declaration(Box::new(declaration)), player)
}

/// CR 508.1k, 509.1g: eligibility was checked before the mana window.
/// Tapping for mana doesn't remove a chosen blocker. Leaving play does.
fn declaration_event(
    txn: &RulesTxn,
    player: PlayerId,
    declaration: &LockedDeclaration,
) -> Result<ProposedEvent, String> {
    Ok(match declaration {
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
    let (player, declaration) = settling(txn)?;
    if txn.state.rules.active != Some(player)
        || !matches!(declaration_event(txn, player, &declaration.chosen)?, ProposedEvent::DeclareAttackers { attacks: ref chosen } if chosen == attacks)
    {
        return Err("invalid locked attack declaration".into());
    }
    if !declaration.waits() {
        // Release the frame borrow before applying taps to the same transaction.
        let taps = declaration.taps().to_vec();
        apply_declaration_taps(txn, &taps)?;
    }
    Ok(())
}

/// The declaration whose batch, with all its costs, is being settled.
fn settling(txn: &RulesTxn) -> Result<(PlayerId, &Declaration), String> {
    let paying = txn
        .paying()
        .filter(|paying| paying.stage == PayStage::Order);
    let paying = paying.ok_or("missing locked declaration")?;
    let declaration = paying.declaration().ok_or("missing locked declaration")?;
    Ok((paying.payer, declaration))
}

fn confirm_block_declaration(
    txn: &RulesTxn,
    player: PlayerId,
    blocks: &[Block],
) -> Result<(), String> {
    let (payer, declaration) = settling(txn)?;
    if payer != player
        || !matches!(declaration_event(txn, payer, &declaration.chosen)?, ProposedEvent::DeclareBlockers { blocks: ref chosen, .. } if chosen == blocks)
    {
        return Err("invalid locked block declaration".into());
    }
    Ok(())
}
fn declaration_tap_recorded(txn: &RulesTxn, object: ObjectId) -> bool {
    let declaration = txn.paying().and_then(Paying::declaration);
    declaration.is_some_and(|declaration| declaration.taps().contains(&object))
}
fn undo_declaration_taps(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::Paying { payment } = txn.underlying_mana_frame(&txn.state.rules.frame)? else {
        return Ok(());
    };
    let taps = payment.declaration().map_or(&[][..], Declaration::taps);
    let taps = taps.to_vec();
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

impl Declaration {
    /// Tests only what must hold at this moment, never what a legal play can
    /// change.
    pub(super) fn validate(&self, txn: &RulesTxn, payment: &Paying) -> Result<(), String> {
        let player = payment.payer;
        let symbols = self.price.mana.iter().flat_map(|mana| &mana.hybrid);
        if !txn.is_live(player)
            || !(self.valid_options(payment.stage == PayStage::Options))
            || !self.waits()
            || !symbols.into_iter().all(ColorHybridSymbol::is_phyrexian)
        {
            return Err("declaration payment invariant".into());
        }
        match &self.chosen {
            LockedDeclaration::Attack {
                attacks,
                declaration_taps,
            } => {
                if txn.state.rules.active != Some(player)
                    || txn.state.rules.turn.step != TurnStep::DeclareAttackers
                    || attacks.is_empty()
                {
                    return Err("attack payment invariant".into());
                }
                let mut seen = BTreeSet::new();
                let mut taps = declaration_taps.iter().copied().peekable();
                for &(object, defender, _) in attacks {
                    if !seen.insert(object)
                        || defender == player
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
                    || remaining.first() != Some(&player)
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
                    && txn.paying().is_some()
                    && seats.all(|seat| txn.is_live(*seat))
                {
                    for &(blocker, attacker) in blocks {
                        let controlled = txn
                            .current(blocker)
                            .is_ok_and(|o| o.zone == Zone::Battlefield && o.controller == player);
                        let mut combat = txn.state.rules.combat.iter();
                        if !controlled
                            || !combat.any(|a| a.attacker == attacker && a.defender == player)
                        {
                            return Err("block payment declaration invariant".into());
                        }
                    }
                    if Self::new(self.chosen.clone(), block_cost(txn, blocks)?).price != self.price
                    {
                        return Err("block payment cost invariant".into());
                    }
                }
            }
        }
        Ok(())
    }
}
