//! CR 601.2b–c, 602.2b, 603.3c, 700.2a–d: a stack occurrence owns its
//! selected modes before targets or costs. Decisions check legal targets
//! and any chosen-object surcharge. A spell or activated ability chooses in
//! `Frame::ChooseModes`; a triggered ability chooses while it is placed, in
//! its `Frame::TriggerTargets`, and with no offerable selection it is
//! removed from the stack (CR 603.3c, 700.2b).
//! Distinct selections use bitmasks as internal program keys. A declaration
//! that chooses three modes and permits repeats uses keys from the sorted
//! lists of printed mode indices. Each occurrence has its own targets and
//! antecedent scope, and resolves in printed order (CR 700.2d, 608.2c).
//! The public stack exposes the full index list and its union mask.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use chosen_cost::{ChosenFunding, FundingVerdict};
use mtg_contracts::{ModalSpell, Picker, Things};

/// The announced mode indexes in printed order and each mode's printed line.
pub(super) type AnnouncedModes = (Vec<u8>, Vec<String>);

impl RulesTxn {
    #[inline]
    pub(super) fn modal_has_selection(
        &self,
        modal: &ModalSpell,
        player: PlayerId,
        source: &Characteristics,
        source_object: Option<ObjectId>,
        selected: &[ChosenOption],
        entry: Option<&StackInstance>,
    ) -> Result<bool, String> {
        modal_has_selection(
            self,
            modal,
            player,
            source,
            (source_object, entry.map_or(&[][..], |e| e.kind.lenders())),
            selected,
            entry,
        )
    }

    /// The printed mode declaration of this stack occurrence's spell or
    /// ability, if it is modal.
    #[inline]
    pub(super) fn modal_declaration(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<&ModalSpell>, String> {
        modal_declaration(self, entry)
    }

    /// A modal occurrence whose modes are not yet chosen.
    #[inline]
    pub(super) fn unbound_modes(&self, entry: &StackInstance) -> Result<bool, String> {
        unbound_modes(self, entry)
    }

    #[inline]
    pub(super) fn mode_decision(&self) -> Result<Option<Decision<Rules>>, String> {
        mode_decision(self)
    }

    /// The announced modes in printed order, each repeat included, with
    /// each mode's printed line.
    #[inline]
    pub(super) fn announced_modes(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<AnnouncedModes>, String> {
        announced_modes(self, entry)
    }

    /// Binds the answered or uniquely legal selection to the top occurrence.
    #[inline]
    fn bind_mode_answer(&mut self, stack_id: StackId) -> Result<bool, String> {
        bind_mode_answer(self, stack_id)
    }

    #[inline]
    pub(super) fn bind_modes(&mut self, cast: Casting) -> Result<(), String> {
        bind_modes(self, cast)
    }

    /// CR 603.3c: the trigger keeps its placement frame; a selection with a
    /// target asks for it next. With no chosen mode, remove the trigger (CR 700.2b).
    #[inline]
    pub(super) fn bind_trigger_modes(
        &mut self,
        placement: TriggerPlacement,
        stack_id: StackId,
    ) -> Result<(), String> {
        bind_trigger_modes(self, placement, stack_id)
    }

    /// Saved state: a mask exists only for a modal occurrence, names one of
    /// its admitted selections, and is absent exactly while its modes are
    /// being chosen (or the game stopped during that announcement).
    #[inline]
    pub(super) fn validate_modes(&self, entry: &StackInstance) -> Result<(), String> {
        validate_modes(self, entry)
    }

    #[inline]
    pub(super) fn mode_payment_objects(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<(Things, Vec<ObjectId>)>, String> {
        mode_payment_objects(self, entry)
    }

    #[inline]
    pub(super) fn modal_allows_optional_cost(
        &self,
        entry: &StackInstance,
        key: &cast::OptionRef,
    ) -> Result<bool, String> {
        modal_allows_optional_cost(self, entry, key)
    }
}

fn modal_allows_optional_cost(
    txn: &RulesTxn,
    entry: &StackInstance,
    key: &cast::OptionRef,
) -> Result<bool, String> {
    let Some(modal) = txn.modal_declaration(entry)? else {
        return Ok(true);
    };
    let source = txn.targeting_characteristics(entry)?;
    let evidence = mode_condition(
        txn,
        modal,
        entry.controller,
        &[ChosenOption::once(key.clone())],
    )?;
    legal_selections(
        txn,
        modal,
        evidence.as_ref(),
        entry.controller,
        &source,
        (entry.source, entry.kind.lenders()),
        Some(entry),
        true,
    )
    .next()
    .transpose()
    .map(|choice| choice.is_some())
}

pub(super) fn modal_has_selection(
    txn: &RulesTxn,
    modal: &ModalSpell,
    player: PlayerId,
    source: &Characteristics,
    source_object: (Option<ObjectId>, &[ability_layers::GrantKey]),
    selected: &[ChosenOption],
    entry: Option<&StackInstance>,
) -> Result<bool, String> {
    let evidence = mode_condition(txn, modal, player, selected)?;
    legal_selections(
        txn,
        modal,
        evidence.as_ref(),
        player,
        source,
        source_object,
        entry,
        false,
    )
    .next()
    .transpose()
    .map(|first| first.is_some())
}

/// Whether the board still equals the one `entry`'s announcement read.
/// Mana activations and player departures (CR 800.4a) can change the
/// board after a condition was read. A child mana procedure can also
/// have paid before it supplies its parent's receipt. In those cases the
/// stored receipt, not a replay, authenticates the historical read.
pub(super) fn announcement_unchanged(txn: &RulesTxn, entry: &StackInstance) -> bool {
    let before_mana = match &txn.state.rules.frame {
        Frame::AnnounceX { cast }
        | Frame::AnnounceCounterRemoval { cast }
        | Frame::HybridCost { cast }
        | Frame::Divide { cast }
        | Frame::Targets { cast }
        | Frame::Mana { cast }
        | Frame::SpendMana { cast } => {
            cast.stack_id == entry.id && cast.mana_activations.is_empty()
        }
        _ => false,
    };
    before_mana
        && !txn
            .state
            .rules
            .players
            .iter()
            .any(|p| p.status == PlayerStatus::Left)
}
/// `spell`: the values the spell being announced has.
pub(super) fn announcement_context(
    player: PlayerId,
    spell: Option<&Characteristics>,
) -> Binder<'_> {
    Binder::sourced(player, None).announcing(spell)
}

fn mode_condition(
    txn: &RulesTxn,
    modal: &ModalSpell,
    player: PlayerId,
    selected: &[ChosenOption],
) -> Result<Option<ConditionEvidence>, String> {
    modal
        .conditional_count
        .as_ref()
        .map(|range| match &range.condition {
            mtg_contracts::ModalCountCondition::Board(condition) => {
                txn.condition_evidence(&announcement_context(player, None), condition)
            }
            mtg_contracts::ModalCountCondition::ChosenOption { chosen_options } => {
                Ok(ConditionEvidence {
                    passed: selected.iter().any(|row| row.option.is_any(chosen_options)),
                    observed: vec![],
                })
            }
        })
        .transpose()
}

/// CR 107.3f, 700.2: whether `entry` paid for as many modes as `key` has,
/// where its count is the X it paid.
fn announced_count(
    txn: &RulesTxn,
    modal: &ModalSpell,
    entry: Option<&StackInstance>,
    key: u8,
) -> Result<bool, String> {
    if !modal.up_to_x {
        return Ok(true);
    }
    let entry = entry.ok_or("a mode count without its payment")?;
    let paid = txn
        .announced_x(entry)?
        .ok_or("a mode count without its X")?;
    Ok(Quantity::from(i64::from(key.count_ones())) <= paid)
}

/// CR 607.2d: the modal abilities of `definition` that choose each mode only
/// once, with the rule each keeps them under.
pub(super) fn limited_modals(
    definition: &Definition,
) -> impl Iterator<Item = (&ModalSpell, Unchosen)> {
    (definition.activated.iter().map(|a| &a.modal))
        .chain(definition.triggered.iter().map(|a| &a.modal))
        .filter_map(|modal| modal.as_ref().and_then(|m| Some((m, m.unchosen?))))
}

/// CR 607.2d: the modes the ability being announced can't choose again, in
/// words.
pub(super) fn used_words(txn: &RulesTxn) -> Option<String> {
    let entry = txn.top().ok()?;
    let modal = txn.modal_declaration(entry).ok()??;
    let used = used_modes(txn, modal, entry.source, entry.kind.lenders()).ok()?;
    let lines: Vec<_> = (0..)
        .zip(&modal.labels)
        .filter(|(mode, _)| used & (1 << mode) != 0)
        .map(|(_, line)| line.trim_end_matches('.'))
        .collect();
    let when = match modal.unchosen?.this_turn {
        true => "Already chosen this turn",
        false => "Already chosen",
    };
    (!lines.is_empty()).then(|| format!("{when}: {}", lines.join(" · ")))
}

/// CR 607.2d: as bits, the modes of `modal` that `source` can't choose again.
/// Those of an entry still on the stack count though `source` may be gone.
fn used_modes(
    txn: &RulesTxn,
    modal: &ModalSpell,
    source: Option<ObjectId>,
    lenders: &[ability_layers::GrantKey],
) -> Result<u8, String> {
    let (Some(rule), Some(source)) = (modal.unchosen, source) else {
        return Ok(0);
    };
    let mut used = txn.kept_modes(source, rule, lenders);
    for entry in &txn.state.rules.stack {
        if entry.source == Some(source)
            && entry.kind.lenders() == lenders
            && entry.copy_of.is_none()
            && let Some(chosen) = entry.declaration.modes
            && (txn.modal_declaration(entry)?).is_some_and(|other| other.unchosen == Some(rule))
        {
            used |= chosen;
        }
    }
    Ok(used)
}

/// The selections with legal targets, and with a payable mode cost for
/// `entry` when `payable`.
fn legal_selections<'a>(
    txn: &'a RulesTxn,
    modal: &'a ModalSpell,
    evidence: Option<&ConditionEvidence>,
    player: PlayerId,
    source: &'a Characteristics,
    (source_object, lenders): (Option<ObjectId>, &[ability_layers::GrantKey]),
    entry: Option<&'a StackInstance>,
    payable: bool,
) -> impl Iterator<Item = Result<u8, String>> + 'a {
    let condition_holds = evidence.is_some_and(|e| e.passed);
    let used = used_modes(txn, modal, source_object, lenders);
    // A cast not yet on the stack names no source.
    let spell = entry.map_or(source_object.is_none(), |entry| entry.kind.is_spell());
    modal.selections.iter().filter_map(move |(&key, program)| {
        if !modal.allows_selection(key, condition_holds) {
            return None;
        }
        match &used {
            Ok(used) if modal.unchosen.is_none() || key & used == 0 => {}
            Ok(_) => return None,
            Err(reason) => return Some(Err(reason.clone())),
        }
        match announced_count(txn, modal, entry, key) {
            Ok(true) => {}
            Ok(false) => return None,
            Err(reason) => return Some(Err(reason)),
        }
        let legal = txn
            .has_required_targets(
                program,
                &targets::Targeting::proposed(player, spell, source, source_object, entry),
            )
            .and_then(|has_targets| match entry {
                Some(entry) if payable && has_targets => can_pay_mode(txn, entry, key),
                _ => Ok(has_targets),
            });
        match legal {
            Ok(true) => Some(Ok(key)),
            Ok(false) => None,
            Err(error) => Some(Err(error)),
        }
    })
}

fn mode_payment_objects(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<(Things, Vec<ObjectId>)>, String> {
    payment_objects_for_mode(txn, entry, entry.declaration.modes)
}

fn payment_objects_for_mode(
    txn: &RulesTxn,
    entry: &StackInstance,
    mask: Option<u8>,
) -> Result<Option<(Things, Vec<ObjectId>)>, String> {
    let (true, Some(mask)) = (entry.kind.is_spell(), mask) else {
        return Ok(None);
    };
    let modal = txn
        .modal_declaration(entry)?
        .ok_or("missing spell mode declaration")?;
    let cost = modal
        .selected_cost(mask, txn.is_spell_copy(entry))?
        .terms
        .0
        .into_iter()
        .find_map(|term| match term {
            CostTerm::Things(cost) => Some(cost),
            _ => None,
        });
    let Some(cost) = cost else {
        return Ok(None);
    };
    let eligible = txn.eligible_cost_objects(entry.controller, entry.source_id()?, &cost, false)?;
    Ok(Some((cost, eligible)))
}

fn can_pay_mode(txn: &RulesTxn, entry: &StackInstance, mask: u8) -> Result<bool, String> {
    let Some((cost, eligible)) = payment_objects_for_mode(txn, entry, Some(mask))? else {
        return Ok(true);
    };
    if eligible.len() < cost.least_count() {
        return Ok(false);
    }
    // These announcements can still change the mana due. Their own payment
    // window checks the locked cost once those choices are available.
    if costs::entry_symbols(txn, entry)?.x > 0
        || payments::open_tap_keywords(txn, entry)?.any()
        || !txn.entry_hybrid_symbols(entry)?.is_empty()
        || !txn.optional_cost_declarations(entry)?.is_empty()
    {
        return Ok(true);
    }
    let source = entry.source_id()?;
    // CR 601.2c, 601.2f: a reduction counting targets not yet announced
    // leaves this quote a bound, not the cost; the payment window checks.
    let cast = entry.cast_facts()?;
    if txn.open_target_cut(source, entry.controller, cast.from)? != costs::OpenCut::None {
        return Ok(true);
    }
    let lock = txn.cost_lock_inputs(
        source,
        entry.controller,
        (cast.from, entry.permission()),
        0,
        &[],
        (None, entry.declaration.chosen()),
    )?;
    let declared = cast::Declaration {
        modes: Some(mask),
        ..Default::default()
    };
    let mana = txn.construct_spell_cost(source, cast, &declared, &lock)?;
    txn.chosen_cost_funding(
        &mana,
        ChosenFunding {
            player: entry.controller,
            use_on: txn.announced_mana_use(entry)?,
            cost: &cost,
            eligible: &eligible,
            reserved_tap: None,
        },
    )
    .map(FundingVerdict::allows_offer)
}

fn modal_declaration<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Result<Option<&'txn ModalSpell>, String> {
    if matches!(
        entry.kind,
        StackKind::Triggered {
            // An emblem's trigger is never modal (`kir::given::emblem_trigger`).
            ability: EffectiveTriggerAbility::Rule { .. } | EffectiveTriggerAbility::Emblem { .. },
            ..
        }
    ) {
        return Ok(None);
    }
    if let StackKind::Triggered {
        ability: EffectiveTriggerAbility::Followup { creator, cursor },
        ..
    } = entry.kind
    {
        return Ok(txn
            .resolution_trigger_text(ResolutionTriggerKey { creator, cursor })?
            .1);
    }
    // CR 113.7a: an ability keeps the face it came from.
    let definition = txn.stack_definition(entry)?;
    Ok(match &entry.kind {
        StackKind::Spell => definition.modal_spell.as_ref(),
        StackKind::Body { .. } => None,
        StackKind::Activated { .. } => txn.entry_activated(entry)?.modal.as_ref(),
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::FaceDown { origin, index },
            ..
        } => origin.trigger(txn, *index)?.modal.as_ref(),
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Intrinsic { index },
            ..
        } => definition
            .triggered
            .get(*index as usize)
            .ok_or("missing triggered ability")?
            .modal
            .as_ref(),
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Gained { gained: origin },
            ..
        } => origin.triggered(txn)?.modal.as_ref(),
        // CR 113.7a: read from the grantor face the identity names.
        StackKind::Triggered {
            ability: ability @ EffectiveTriggerAbility::Granted { grant, .. },
            ..
        } => ability_layers::granted_triggered(
            txn.face_definition(
                ability
                    .grantor_key()
                    .ok_or("granted trigger without its grantor")?,
            )?,
            *grant,
        )?
        .modal
        .as_ref(),
        StackKind::Triggered {
            ability:
                EffectiveTriggerAbility::Followup { .. }
                | EffectiveTriggerAbility::Rule { .. }
                | EffectiveTriggerAbility::Emblem { .. },
            ..
        } => None,
    })
}
fn unbound_modes(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    Ok(entry.declaration.modes.is_none() && txn.modal_declaration(entry)?.is_some())
}
struct ModeOffer {
    evidence: Option<ConditionEvidence>,
    legal: BTreeMap<Vec<u8>, u8>,
}

fn mode_offer(
    txn: &RulesTxn,
    entry: &StackInstance,
    modal: &ModalSpell,
) -> Result<ModeOffer, String> {
    let source = txn.targeting_characteristics(entry)?;
    let choices = modal.announced_choices();
    let evidence = mode_condition(txn, modal, entry.controller, entry.declaration.chosen())?;
    let mut legal = BTreeMap::new();
    for key in legal_selections(
        txn,
        modal,
        evidence.as_ref(),
        entry.controller,
        &source,
        (entry.source, entry.kind.lenders()),
        Some(entry),
        true,
    ) {
        let key = key?;
        let indices = choices[&key].iter().map(|&i| i as u8).collect();
        if legal.insert(indices, key).is_some() {
            return Err("ambiguous mode declaration".into());
        }
    }
    if legal.is_empty() {
        return Err("no offerable mode selection at the mode decision".into());
    }
    Ok(ModeOffer { evidence, legal })
}

// CR 700.2a: per-index availability and a funded upper bound can
// overstate coupled choices. Compare the entire shape to the legal set.
fn exact_mode_pick(
    txn: &RulesTxn,
    player: PlayerId,
    modal: &ModalSpell,
    offer: &ModeOffer,
) -> Option<Decision<Rules>> {
    let count = modal.labels.len() as u32;
    let all: Vec<_> = (0..count as u8).collect();
    let entwine = matches!(modal.mode_cost, Some(mtg_contracts::ModeCost::All { .. }))
        && offer.legal.contains_key(&all);
    let ordinary = || offer.legal.keys().filter(|m| !entwine || **m != all);
    let allowed: BTreeSet<_> = ordinary().flatten().map(|&i| u32::from(i)).collect();
    let min = modal
        .conditional_count
        .as_ref()
        .filter(|_| offer.evidence.as_ref().is_some_and(|e| e.passed))
        .map_or(modal.min, |range| range.min);
    let mut slots = vec![Slot {
        role: SlotRole::Choice,
        subject: None,
        allowed: allowed.into_iter().collect(),
        min: if entwine { 0 } else { min },
        max: ordinary().map(|m| m.len() as u32).max()?,
        repeat: modal.repeat,
    }];
    let mut candidates: Vec<_> = all
        .iter()
        .map(|&i| Candidate::Modes {
            chosen_modes: vec![i],
        })
        .collect();
    let mut rules = vec![];
    if entwine {
        candidates.push(Candidate::Modes { chosen_modes: all });
        slots.push(Slot {
            role: SlotRole::Choice,
            subject: None,
            allowed: vec![count],
            min: 0,
            max: 1,
            repeat: false,
        });
        rules.push(JointRule::Filled {
            slots: vec![0, 1],
            min: 1,
            max: 1,
        });
    }
    let decision = txn.decision(
        player,
        Reason::ChooseModes,
        candidates,
        Shape::Pick { slots, rules },
    );
    decision
        .mode_answers()
        .keys()
        .eq(offer.legal.keys())
        .then_some(decision)
}

fn opponents(txn: &RulesTxn, entry: &StackInstance) -> Vec<PlayerId> {
    (txn.apnap_players().into_iter())
        .filter(|player| *player != entry.controller)
        .collect()
}

/// CR 700.2e: who chooses the modes of `entry`; none while its controller has
/// several opponents to pick from.
fn mode_chooser(txn: &RulesTxn, entry: &StackInstance, modal: &ModalSpell) -> Option<PlayerId> {
    if modal.picker != Picker::Opponent {
        return Some(entry.controller);
    }
    let named = (entry.declaration.named).filter(|player| txn.is_live(*player));
    named.or_else(|| match opponents(txn, entry)[..] {
        [only] => Some(only),
        _ => None,
    })
}

fn mode_decision(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    let entry = txn.top()?;
    let modal = txn
        .modal_declaration(entry)?
        .ok_or("missing modal declaration")?;
    let offer = mode_offer(txn, entry, modal)?;
    if offer.legal.len() == 1 || modal.picker == Picker::Chance {
        return Ok(None);
    }
    let Some(chooser) = mode_chooser(txn, entry, modal) else {
        let players = (opponents(txn, entry).into_iter())
            .map(|player| Candidate::Player { player })
            .collect();
        return Ok(Some(txn.pick(
            entry.controller,
            Reason::ChooseModes,
            players,
            1,
            1,
        )));
    };
    Ok(Some(
        exact_mode_pick(txn, chooser, modal, &offer).unwrap_or_else(|| {
            let candidates = offer
                .legal
                .into_keys()
                .map(|chosen_modes| Candidate::Modes { chosen_modes })
                .collect();
            txn.pick(chooser, Reason::ChooseModes, candidates, 1, 1)
        }),
    ))
}
fn announced_modes(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<AnnouncedModes>, String> {
    let Some(key) = entry.declaration.modes else {
        return Ok(None);
    };
    let modal = txn
        .modal_declaration(entry)?
        .ok_or("missing modal declaration")?;
    labelled_modes(modal, key).map(Some)
}
/// The modes the selection `key` of `modal` names, as [`RulesTxn::announced_modes`]
/// gives them.
pub(super) fn labelled_modes(modal: &ModalSpell, key: u8) -> Result<AnnouncedModes, String> {
    let indices = modal
        .announced_choices()
        .remove(&key)
        .ok_or("missing announced mode selection")?;
    let labels = indices
        .iter()
        .map(|&index| modal.labels[index].clone())
        .collect();
    Ok((
        indices.into_iter().map(|index| index as u8).collect(),
        labels,
    ))
}
/// Whether the modes are chosen now, not only who chooses them.
fn bind_mode_answer(txn: &mut RulesTxn, stack_id: StackId) -> Result<bool, String> {
    let input = txn.rules_mut().pending.take();
    let entry = txn.top()?;
    let modal = txn
        .modal_declaration(entry)?
        .ok_or("missing modal declaration")?;
    if let Some(input) = &input
        && let Some(player) = input.decision.picked_player(&input.answer)
    {
        let entry = (txn.rules_mut().stack.last_mut()).ok_or("missing modal occurrence")?;
        entry.declaration.named = Some(player);
        return Ok(false);
    }
    let ModeOffer { evidence, legal } = mode_offer(txn, entry, modal)?;
    let unchosen = modal.unchosen;
    let opponent = modal.picker == Picker::Opponent;
    let mut answered = None;
    let activated = matches!(entry.kind, StackKind::Activated { .. });
    let random = (modal.picker == Picker::Chance && legal.len() > 1)
        .then_some((entry.controller, legal.len() as u32));
    let mask = if let Some((player, count)) = random {
        // CR 700.2b: the game picks among the modes that can be chosen.
        let mut sampling = None;
        let at = loop {
            if let Some(at) = txn.advance_die_roll(player, count, &mut sampling)? {
                break at as usize - 1;
            }
        };
        *legal.values().nth(at).ok_or("missing random mode")?
    } else if let Some(input) = input {
        let indices = input.decision.selected_modes(&input.answer)?;
        answered = Some(input.decision.player);
        *legal.get(&indices).ok_or("illegal mode selection")?
    } else if legal.len() == 1 {
        *legal.values().next().ok_or("missing mode selection")?
    } else {
        return Err("missing mode answer".into());
    };
    let entry = txn.top()?;
    if entry.id != stack_id || entry.declaration.modes.is_some() || entry.mode_condition.is_some() {
        return Err("modal announcement binding invariant".into());
    }
    let entry = txn
        .rules_mut()
        .stack
        .last_mut()
        .ok_or("missing modal occurrence")?;
    entry.declaration.modes = Some(mask);
    // The one named may have left before answering, and nobody been asked.
    entry.declaration.named = None;
    if opponent {
        entry.declaration.mode_chooser = answered;
    }
    entry.mode_condition = evidence;
    let source = entry.source;
    // CR 603.3c: a trigger is on the stack now. An activation can still be
    // taken back, and keeps its modes once it is paid for.
    if !activated && let (Some(rule), Some(source)) = (unchosen, source) {
        txn.keep_modes(source, rule, mask, vec![]);
    }
    Ok(true)
}

/// CR 602.2b, 607.2d: the source of a paid activation keeps its modes.
pub(super) fn keep_activated_modes(txn: &mut RulesTxn) -> Result<(), String> {
    let entry = txn.top()?;
    let modal = txn.modal_declaration(entry)?;
    if let (Some(rule), Some(source), Some(chosen)) = (
        modal.and_then(|modal| modal.unchosen),
        entry.source,
        entry.declaration.modes,
    ) {
        let lenders = entry.kind.lenders().to_vec();
        txn.keep_modes(source, rule, chosen, lenders);
    }
    Ok(())
}
fn bind_modes(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    if !txn.bind_mode_answer(cast.stack_id)? {
        return Ok(());
    }
    if cast.origin.is_spell() {
        txn.rules_mut().frame = txn.spell_announcement_frame(cast)?;
        return Ok(());
    }
    // CR 602.2b, 601.2c: the selection's target, then its costs.
    let program = txn.program()?;
    if program.targets.is_empty() {
        txn.continue_activation_after_targets(cast)
    } else {
        txn.rules_mut().frame = stack_costs::target_frame(txn, cast)?;
        Ok(())
    }
}
fn bind_trigger_modes(
    txn: &mut RulesTxn,
    placement: TriggerPlacement,
    stack_id: StackId,
) -> Result<(), String> {
    if !txn.bind_mode_answer(stack_id)? {
        return Ok(());
    }
    if txn.top()?.declaration.modes == Some(0) {
        return txn.reject_trigger_placement(
            placement,
            stack_id,
            TriggerPlacementFailure::NoModesChosen,
        );
    }
    if !txn.program()?.targets.is_empty() {
        return txn.begin_trigger_targets(placement, stack_id);
    }
    let top = txn
        .rules_mut()
        .stack
        .last_mut()
        .ok_or("missing modal trigger")?;
    let StackKind::Triggered { trigger_id, .. } = top.kind else {
        return Err("modal trigger kind invariant".into());
    };
    top.payment.paid = Some(top.payment.total.clone());
    let player = top.controller;
    txn.record_event(Event::TriggerPlaced {
        trigger_id,
        stack_id,
        player,
    })?;
    txn.rules_mut().frame = Frame::TriggerOrder { placement };
    Ok(())
}
fn validate_modes(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    if matches!(entry.kind, StackKind::Triggered { .. }) && entry.declaration.modes == Some(0) {
        return Err("zero-mode trigger remained on the stack".into());
    }
    let modal = txn.modal_declaration(entry)?;
    let frame = txn.underlying_mana_frame(&txn.state.rules.frame)?;
    let top = txn
        .state
        .rules
        .stack
        .last()
        .is_some_and(|t| t.id == entry.id);
    let choosing = top
        && match frame {
            Frame::ChooseModes { cast } => cast.stack_id == entry.id,
            Frame::AdditionalCosts { cast } => {
                cast.stack_id == entry.id
                    && modal
                        .and_then(|modal| modal.conditional_count.as_ref())
                        .is_some_and(|range| {
                            matches!(
                                range.condition,
                                mtg_contracts::ModalCountCondition::ChosenOption { .. }
                            )
                        })
            }
            Frame::TriggerTargets { stack_id, .. } => *stack_id == entry.id,
            _ => false,
        };
    // A spell or activation locks its cost after its modes.
    let stopped = matches!(frame, Frame::Finished { .. } | Frame::Fault { .. })
        && entry.payment.paid.is_none()
        && entry.payment.lock.is_none();
    let announcing = matches!(frame, Frame::ChooseModes { cast } if cast.stack_id == entry.id);
    // A placed trigger's bound selection is still in its placement frame
    // only while that selection's target is chosen.
    let placing = matches!(frame, Frame::TriggerTargets { stack_id, .. } if *stack_id == entry.id);
    if placing
        && let (Some(modal), Some(mask)) = (modal, entry.declaration.modes)
        && modal
            .selections
            .get(&mask)
            .is_none_or(|program| program.targets.is_empty())
    {
        return Err("modal trigger placement binding invariant".into());
    }
    if entry.declaration.mode_chooser.is_some()
        && (entry.declaration.modes.is_none()
            || modal.is_none_or(|modal| modal.picker != Picker::Opponent))
    {
        return Err("a chooser of modes nobody else chooses".into());
    }
    match (modal, entry.declaration.modes) {
        (None, None) if !announcing => {}
        (Some(_), None) if choosing || stopped => {}
        (Some(modal), Some(mask))
            if modal.selections.contains_key(&mask)
                && !announcing
                && announced_count(txn, modal, Some(entry), mask)? => {}
        _ => return Err("modal announcement binding invariant".into()),
    }
    let conditional = modal
        .zip(entry.declaration.modes)
        .and_then(|(modal, mask)| {
            modal
                .conditional_count
                .as_ref()
                .map(|range| (modal, mask, range))
        })
        // CR 700.2g: a copy of a spell or trigger keeps its modes and chose none.
        .filter(|_| match entry.kind {
            StackKind::Triggered { .. } => entry.copy_of.is_none(),
            _ => entry.kind.is_spell() && !txn.is_spell_copy(entry),
        });
    match (conditional, entry.mode_condition.as_ref()) {
        (None, None) => Ok(()),
        (Some((modal, mask, range)), Some(evidence)) => {
            if !modal.allows_selection(mask, evidence.passed) {
                return Err("mode selection outside its announced condition range".into());
            }
            let mtg_contracts::ModalCountCondition::Board(condition) = &range.condition else {
                let selected = entry
                    .declaration
                    .options
                    .as_ref()
                    .ok_or("missing optional cost announcement before modes")?;
                return if mode_condition(txn, modal, entry.controller, selected)?.as_ref()
                    == Some(evidence)
                {
                    Ok(())
                } else {
                    Err("mode condition differs from the announced optional cost".into())
                };
            };
            let context = announcement_context(entry.controller, None);
            txn.validate_condition_evidence(&context, condition, evidence)?;
            if announcement_unchanged(txn, entry)
                && txn.condition_evidence(&context, condition)? != *evidence
            {
                return Err("mode condition differs from the announcement board".into());
            }
            Ok(())
        }
        _ => Err("mode condition receipt presence invariant".into()),
    }
}
