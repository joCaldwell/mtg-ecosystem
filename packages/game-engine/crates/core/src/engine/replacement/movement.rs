//! CR 400.6, 614.5–6, 616: settle a zone proposal and retain only applied rules.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::{battlefield_entry, events::MoveContext, tokens::TokenIdentity};
use mtg_contracts::kir::{
    Destination, EventChange, EventPattern, LibraryPlace, MoveCause, Pred, ReplacedEvent,
    ReplacedKind, Replacement, Rule, Scope, ZoneExpr,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveOffer {
    address: Option<MoveAddress>,
    pub member: u32,
    pub original: Zone,
    pub proposed: Zone,
    pub applied: Vec<ReplacementKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    printed: Option<StaticOrigin>,
    pub commander_declined: bool,
    pub commander_consent: bool,
    /// CR 903.9c: the merged permanent's component the consent is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<ObjectId>,
    pub candidates: Vec<MoveCandidate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveAddress {
    batch_offset: u64,
    path: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveCandidate {
    pub key: ReplacementKey,
    pub destination: Zone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    printed: Option<StaticOrigin>,
    #[serde(default, skip_serializing_if = "MoveExtra::is_none")]
    extra: MoveExtra,
}

/// CR 614.6, 616.1e: what a move effect brings besides the destination. No
/// other effect gives the same outcome as one that brings something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MoveExtra {
    #[default]
    None,
    /// Further instructions, a reveal, or how the object arrives.
    More,
    /// The player may play the card from there, at once or later.
    Play,
    Shuffle,
}

impl MoveExtra {
    fn is_none(&self) -> bool {
        *self == Self::None
    }

    fn of(replacement: &Replacement) -> Self {
        let plain = Destination::exile();
        match &replacement.change {
            EventChange::Destination { to, reveal: false }
                if replacement.then.is_none()
                    && (*to == plain
                        || matches!(
                            to,
                            Destination::OwnerHand
                                | Destination::Library {
                                    at: LibraryPlace::Top,
                                    ..
                                }
                        )) =>
            {
                Self::None
            }
            _ => Self::More,
        }
    }
}

impl MoveOffer {
    /// The effect that `choice`, one of the offer's options, stands for.
    pub(in crate::engine) fn chosen(
        &self,
        choice: &ReplacementOption<Rules>,
    ) -> Option<&MoveCandidate> {
        (self.candidates.iter()).find(|candidate| candidate.option() == *choice)
    }

    fn new(address: Option<MoveAddress>, member: u32, original: Zone) -> Self {
        Self {
            address,
            member,
            original,
            proposed: original,
            applied: vec![],
            printed: None,
            commander_declined: false,
            commander_consent: false,
            component: None,
            candidates: vec![],
        }
    }

    pub(super) fn valid(&self) -> bool {
        let ordered = self
            .candidates
            .windows(2)
            .all(|pair| pair[0].order() < pair[1].order());
        let unique = self.applied.iter().collect::<BTreeSet<_>>().len() == self.applied.len();
        ordered
            && unique
            && if self.commander_consent {
                matches!(
                    self.candidates.as_slice(),
                    [MoveCandidate { key: COMMANDER, .. }]
                )
            } else {
                self.candidates.len() > 1
            }
            && self.candidates.iter().all(|candidate| {
                candidate.destination != self.proposed
                    && !self.applied.contains(&candidate.key)
                    && !(self.commander_declined && candidate.key == COMMANDER)
            })
    }
}

/// CR 903.9b: the owner's optional move to the command zone.
pub(super) const COMMANDER: ReplacementKey = ReplacementKey::Rule {
    rule: MoveRule::Commander,
};
const FINALITY: ReplacementKey = ReplacementKey::Rule {
    rule: MoveRule::Finality,
};

impl MoveCandidate {
    /// The offer's order: what lets the player play the card, then static
    /// abilities by source and printed ability, then installed effects by
    /// age, then the game rules.
    fn order(
        &self,
    ) -> (
        bool,
        u8,
        Option<StaticSource>,
        Option<StaticOrigin>,
        ReplacementKey,
    ) {
        let source = self.key.as_static().map(|key| key.source);
        let group = match self.key {
            ReplacementKey::Effect { .. } => u8::from(source.is_none()),
            ReplacementKey::Rule { .. } => 2,
        };
        let plays = self.extra == MoveExtra::Play;
        (!plays, group, source, self.printed, self.key)
    }

    pub(super) fn option(self) -> ReplacementOption<Rules> {
        ReplacementOption::Move {
            destination: self.destination,
            grants_play: self.extra == MoveExtra::Play,
            shuffles: self.extra == MoveExtra::Shuffle,
            effect: match self.key {
                ReplacementKey::Effect { effect } => Some(effect),
                ReplacementKey::Rule { .. } => None,
            },
        }
    }

    /// CR 616.1e: whether choosing either gives the same outcome.
    fn same_outcome(&self, other: &Self) -> bool {
        self.extra.is_none() && other.extra.is_none() && self.destination == other.destination
    }
}

pub(in crate::engine) fn settle_move(
    txn: &RulesTxn,
    object: ObjectId,
    original: Zone,
    context: MoveContext<'_>,
    entrant: Option<&Object>,
) -> Result<Option<ZoneRedirect>, RuleError> {
    settle_subject(txn, txn.current(object)?, original, context, entrant)
}

/// `subject` is the row that moves, or a merged permanent's without some of
/// its components.
pub(super) fn settle_subject(
    txn: &RulesTxn,
    subject: &Object,
    original: Zone,
    context: MoveContext<'_>,
    entrant: Option<&Object>,
) -> Result<Option<ZoneRedirect>, RuleError> {
    let owner = txn.state.rules.cards[&subject.id.card].owner;
    let controller = if matches!(subject.zone, Zone::Stack | Zone::Battlefield) {
        subject.controller
    } else {
        owner
    };
    settle_proposal(
        MoveOffer::new(address(txn, context)?, context.member, original),
        owner,
        controller,
        entrant,
        |proposed, entrant| move_candidates(txn, subject, owner, proposed, entrant, context),
        |chooser, offer| txn.replacement_answer(request(txn, chooser, subject, offer)),
        body::lineage(txn),
    )
}

fn address(txn: &RulesTxn, context: MoveContext<'_>) -> Result<Option<MoveAddress>, String> {
    let Some((batch, path)) = context.occurrence else {
        return Ok(None);
    };
    Ok(Some(MoveAddress {
        batch_offset: batch
            .checked_sub(txn.step_first_batch.unwrap_or(batch))
            .ok_or("move proposal predates its rule step")?,
        path: path.to_vec(),
    }))
}

/// CR 903.9b-c: whether `component`'s owner puts that commander, one of the
/// objects `permanent` was, into the command zone instead of `proposed`.
pub(super) fn commander_consent(
    txn: &RulesTxn,
    permanent: &Object,
    component: ObjectId,
    (original, proposed): (Zone, Zone),
    context: MoveContext<'_>,
) -> Result<bool, RuleError> {
    let owner = txn.state.rules.cards[&component.card].owner;
    let mut offer = MoveOffer::new(address(txn, context)?, context.member, original);
    offer.proposed = proposed;
    offer.component = Some(component);
    offer.commander_consent = true;
    offer.candidates = vec![MoveCandidate {
        key: COMMANDER,
        destination: Zone::Command { owner },
        printed: None,
        extra: MoveExtra::None,
    }];
    match txn.replacement_answer(request(txn, owner, permanent, offer))? {
        ReplacementAnswer::Move { key } => Ok(key.is_some()),
        _ => Err("expected a commander replacement answer".into()),
    }
}

/// CR 614.1d, 614.12: another permanent's "enters with an additional
/// counter", a replacement effect of its own.
pub(in crate::engine) struct EntryGiver {
    pub key: ReplacementKey,
    pub kind: CounterKind,
    pub amount: Quantity,
}

#[derive(Default)]
pub(in crate::engine) struct EntryRules {
    pub tapped: bool,
    pub givers: Vec<EntryGiver>,
    /// CR 723.3a: settled once the entrant is live (`tokens::settle_entry`).
    pub marks: Vec<Mark>,
}

/// CR 614.12, 616.1c, 707.5: cards and tokens share one lookahead,
/// after the destination and the entrant's copiable values have settled.
/// `cast` is the spell whose resolution makes it enter (CR 400.7d).
pub(in crate::engine) fn entry_rules(
    txn: &RulesTxn,
    draft: &Object,
    token: Option<&TokenIdentity>,
    own: &Definition,
    cast: Option<StackId>,
) -> Result<EntryRules, String> {
    let mut rules = EntryRules::default();
    // CR 614.12: the entrant's own rule must affect only itself.
    // Other rules must already function in the common prior, even
    // when this event brings several permanents in simultaneously.
    let own = (0..)
        .zip(&own.static_abilities)
        .map(|(index, ability)| HeldStatic {
            key: StaticKey::printed(draft.id, index),
            maker: draft.into(),
            time: 0,
            ability,
        });
    let external = txn.statics_where(None, |held| {
        matches!(
            held.effect(),
            StaticEffect::EntersTapped { .. }
                | StaticEffect::EntersWithCounters { .. }
                | StaticEffect::EntersMarked { .. }
        ) && held.maker.id().is_none_or(|id| id.card != draft.id.card)
    })?;
    let mut lookahead = None;
    {
        for held in own.chain(external) {
            let (source, ability) = (held.maker, held.ability);
            let self_entry = source.is(draft.id);
            let affects = match &ability.effect {
                StaticEffect::EntersTapped { affects, .. } if !draft.tapped && !rules.tapped => {
                    affects
                }
                StaticEffect::EntersWithCounters { affects, .. } => affects,
                StaticEffect::EntersMarked { .. } => &Scope::Source,
                _ => continue,
            };
            if self_entry != matches!(affects, Scope::Source) {
                continue;
            }
            let (preview, characteristics, controller) = match &mut lookahead {
                Some(view) => view,
                None => {
                    let preview = battlefield_entry::entry_preview(txn, draft, token)?;
                    let characteristics = preview.color_layer(draft.id)?.into_owned();
                    let controller = preview
                        .derived_controllers()?
                        .get(&draft.id)
                        .copied()
                        .ok_or("entry proposal has no controller")?;
                    lookahead.insert((preview, characteristics, controller))
                }
            };
            // CR 614.12: as the permanent would be on the battlefield.
            let entering =
                effects::Facts::draft(draft, characteristics, mtg_contracts::kir::Layer::Color)
                    .under(*controller);
            if !preview.static_matches(affects, source, &entering)?
                || match (held.key.at, source.id()) {
                    (StaticAt::Printed { .. }, Some(id)) => preview.printed_abilities_lost(id)?,
                    _ => false,
                }
            {
                continue;
            }
            match &ability.effect {
                StaticEffect::EntersTapped { condition, .. } => {
                    rules.tapped = match condition {
                        Some(condition) => txn.entry_condition(draft, condition)?,
                        None => true,
                    };
                }
                StaticEffect::EntersWithCounters {
                    kind,
                    amount,
                    condition,
                    ..
                } => {
                    // Own amounts and recipient filters must agree on "you".
                    if *controller != draft.controller {
                        return Err("entry counter controller differs from the proposal".into());
                    }
                    if !self_entry {
                        // CR 614.12: the giver asks of itself, as it stands.
                        let now = effects::ReadAt::Now;
                        if let Some(condition) = condition
                            && !txn.static_condition(source, condition, now)?
                        {
                            continue;
                        }
                        let count = match amount {
                            mtg_contracts::kir::Amount::History { query }
                                if query.cast_number() =>
                            {
                                txn.read_history(
                                    query,
                                    history_query::HistoryContext {
                                        cast,
                                        entrant: Some(draft),
                                        ..history_query::HistoryContext::for_controller(
                                            draft.controller,
                                        )
                                    },
                                )?
                            }
                            amount => Binder::holding(source, now).amount(txn, amount)?,
                        };
                        if count <= Quantity::zero() {
                            continue;
                        }
                        rules.givers.push(EntryGiver {
                            key: ReplacementKey::static_ability(held.key),
                            kind: kind.clone(),
                            amount: count,
                        });
                    }
                }
                StaticEffect::EntersMarked { name } => {
                    // CR 723.3c: the exile copy's controller is the
                    // entrant's, settled at insertion.
                    if *controller != draft.controller {
                        return Err("entry mark controller differs from the proposal".into());
                    }
                    rules.marks.push(Mark::flag(*name));
                }
                _ => unreachable!(),
            }
        }
    }
    Ok(rules)
}

fn settle_proposal(
    mut offer: MoveOffer,
    owner: PlayerId,
    controller: PlayerId,
    entry: Option<&Object>,
    mut applicable: impl FnMut(Zone, Option<&Object>) -> Result<Vec<MoveCandidate>, String>,
    mut answer: impl FnMut(PlayerId, MoveOffer) -> Result<ReplacementAnswer, RuleError>,
    lineage: &[ReplacementKey],
) -> Result<Option<ZoneRedirect>, RuleError> {
    loop {
        // CR 614.12: a battlefield proposal reads the incoming draft, not
        // the card in its current zone.
        let entrant = entry.filter(|_| offer.proposed == Zone::Battlefield);
        let mut candidates = applicable(offer.proposed, entrant)?;
        if candidates
            .iter()
            .any(|candidate| candidate.destination == offer.proposed)
        {
            return Err("move replacement leaves its proposal unchanged".into());
        }
        candidates.retain(|candidate| {
            if candidate.key == COMMANDER {
                !offer.commander_declined
            } else {
                !offer.applied.contains(&candidate.key) && !lineage.contains(&candidate.key)
            }
        });
        candidates.sort_by_key(MoveCandidate::order);
        // CR 616.1e: these are ordinary destination alternatives. Group
        // identical outcomes before offering a choice. Each alternative
        // in a group has the same applicability after the rewrite.
        let mut options = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            if !options
                .iter()
                .any(|other: &MoveCandidate| other.same_outcome(&candidate))
            {
                options.push(candidate);
            }
        }
        let [first, rest @ ..] = options.as_slice() else {
            break;
        };
        let chosen = if rest.is_empty() {
            *first
        } else {
            let mut question = offer.clone();
            question.candidates = options.clone();
            let ReplacementAnswer::Move { key: Some(key) } = answer(controller, question)? else {
                return Err("expected a move replacement selection".into());
            };
            *options
                .iter()
                .find(|candidate| candidate.key == key)
                .ok_or("move replacement selection outside its offer")?
        };
        // CR 903.9b: offer the owner an optional replacement. If the
        // owner already chose command from multiple outcomes, that choice
        // supplied consent. Decline is kept only for this proposal state.
        if chosen.key == COMMANDER && (rest.is_empty() || controller != owner) {
            let mut question = offer.clone();
            question.commander_consent = true;
            question.candidates = vec![chosen];
            match answer(owner, question)? {
                ReplacementAnswer::Move { key: None } => {
                    offer.commander_declined = true;
                    continue;
                }
                ReplacementAnswer::Move {
                    key: Some(COMMANDER),
                } => {}
                _ => return Err("expected a commander replacement answer".into()),
            }
        }
        offer.proposed = chosen.destination;
        offer.applied.push(chosen.key);
        offer.printed = offer.printed.or(chosen.printed);
        offer.commander_declined = false;
    }
    Ok(if offer.applied.is_empty() {
        None
    } else {
        Some(ZoneRedirect {
            proposed_destination: offer.original,
            destination: offer.proposed,
            applied: offer.applied,
            printed: offer.printed,
        })
    })
}

fn request(txn: &RulesTxn, chooser: PlayerId, subject: &Object, offer: MoveOffer) -> OrderRequest {
    OrderRequest {
        chooser,
        holder: TargetEntity::Object { object: subject.id },
        shown: txn
            .handle_for(chooser, subject.id)
            .is_ok()
            .then_some(subject.id),
        choice: ReplacementChoice::Move { offer },
    }
}

fn move_candidates(
    txn: &RulesTxn,
    subject: &Object,
    owner: PlayerId,
    destination: Zone,
    entrant: Option<&Object>,
    context: MoveContext<'_>,
) -> Result<Vec<MoveCandidate>, String> {
    let mut rules = vec![];
    let mut add = |rule, destination| {
        rules.push(MoveCandidate {
            key: ReplacementKey::Rule { rule },
            destination,
            printed: None,
            // CR 702.88a, 716.3d: these exile the card to be cast again.
            extra: match rule {
                MoveRule::Inset {
                    finish: mtg_contracts::Finish::ExileAndPlayFront,
                    ..
                } if txn.state.rules.tokens.contains_key(&subject.id.card) => MoveExtra::None,
                MoveRule::Inset {
                    finish: mtg_contracts::Finish::ExileAndPlayFront,
                    ..
                }
                | MoveRule::Rebound { .. } => MoveExtra::Play,
                MoveRule::Inset {
                    finish: mtg_contracts::Finish::ShuffleOwner,
                    ..
                } => MoveExtra::Shuffle,
                MoveRule::StackDeparture { .. }
                | MoveRule::Buyback { .. }
                | MoveRule::Finality
                | MoveRule::Commander => MoveExtra::None,
            },
        });
    };
    let to_graveyard = matches!(destination, Zone::Graveyard { .. });
    if subject.zone == Zone::Stack
        && let Some(entry) = txn
            .state
            .rules
            .stack
            .iter()
            .chain(txn.state.rules.detached.values())
            .find(|entry| entry.kind.is_spell() && entry.source == Some(subject.id))
    {
        if destination != Zone::Exile
            && match entry.departure {
                StackDeparture::Unchanged => false,
                StackDeparture::ExileInsteadOfGraveyard => to_graveyard,
                StackDeparture::ExileOnLeaveStack => true,
            }
        {
            add(MoveRule::StackDeparture { stack: entry.id }, Zone::Exile);
        }
        if to_graveyard && context.completing_spell == Some(entry.id) {
            if let Some(finish) = txn.inset_finish(entry)? {
                let destination = match finish {
                    mtg_contracts::Finish::ExileAndPlayFront => Zone::Exile,
                    mtg_contracts::Finish::ShuffleOwner => Zone::Library { owner },
                };
                add(
                    MoveRule::Inset {
                        stack: entry.id,
                        finish,
                    },
                    destination,
                );
            }
            // CR 702.88a, 707.10: only a card cast from its controller's hand
            // rebounds; a copy was never cast.
            if entry.cast_zone()
                == Some(Zone::Hand {
                    owner: entry.controller,
                })
                && txn.has_keyword(subject.id, KeywordAbility::Rebound)?
            {
                add(MoveRule::Rebound { stack: entry.id }, Zone::Exile);
            }
            if entry.payment.paid.is_some()
                && !txn.is_spell_copy(entry)
                && let Some(paid) = &entry.declaration.options
                && let definition = txn.stack_definition(entry)?
                && paid.iter().any(|row| {
                    (row.option.resolve(definition))
                        .is_some_and(|option| option.then == Some(CastDeparture::OwnerHand))
                })
            {
                add(MoveRule::Buyback { stack: entry.id }, Zone::Hand { owner });
            }
        }
    }
    // CR 122.1h: one or more finality counters create a single effect.
    if subject.zone == Zone::Battlefield
        && to_graveyard
        && subject.counter_count(&CounterKind::Finality) > Quantity::zero()
    {
        add(MoveRule::Finality, Zone::Exile);
    }
    // CR 903.9c: a merged permanent's commander is asked about on its own.
    if subject.merged.is_empty()
        && txn
            .state
            .rules
            .commanders
            .history(subject.id.card)
            .is_some()
        && matches!(destination, Zone::Hand { owner: p } | Zone::Library { owner: p } if p == owner)
    {
        add(MoveRule::Commander, Zone::Command { owner });
    }
    let mover = Mover::live(txn, subject, owner, context, entrant);
    for (effect, replacement, bound) in installed_replacements(txn) {
        let key = EffectKey::Resolved { id: effect.id };
        if mover.meets_installed(effect, replacement, bound, destination)? {
            rules.push(MoveCandidate {
                key: ReplacementKey::Effect { effect: key },
                destination: instead(replacement, owner)?,
                printed: None,
                extra: MoveExtra::of(replacement),
            });
        }
    }
    printed_moves(&mover, subject, destination, entrant, &mut rules)?;
    Ok(rules)
}

/// CR 113.6, 614.1a: the static abilities that replace the move, the
/// object's own first: those may function in any zone.
fn printed_moves(
    mover: &Mover<'_>,
    subject: &Object,
    destination: Zone,
    entrant: Option<&Object>,
    rules: &mut Vec<MoveCandidate>,
) -> Result<(), String> {
    // The checker admits only a static that replaces a move to a graveyard,
    // an entry or a permanent leaving.
    if subject.zone != Zone::Battlefield
        && !matches!(destination, Zone::Graveyard { .. } | Zone::Battlefield)
    {
        return Ok(());
    }
    let txn = mover.txn;
    let mut add = |key: StaticKey, replacement: &Replacement, extra: MoveExtra| {
        rules.push(MoveCandidate {
            key: ReplacementKey::static_ability(key),
            destination: instead(replacement, mover.owner)?,
            printed: Some(txn.static_origin(key)?),
            extra,
        });
        Ok::<_, String>(())
    };
    // CR 614.12, 708.3: the entrant's own rules are those it would have on
    // the battlefield; a face-down draft has none.
    let own = match entrant {
        Some(draft) => battlefield_entry::entry_definition(txn, draft, None)?,
        None => txn.copiable_definition(subject.id)?,
    };
    for (index, ability) in (0u32..).zip(&own.static_abilities) {
        let StaticEffect::Rule {
            rule: Rule::Replacement { replacement },
            condition: None,
        } = &ability.effect
        else {
            continue;
        };
        let watched = mover.proposed(replacement, Some(subject.controller), destination);
        if matches!(watched, Some((Scope::Source, _)))
            && !match entrant {
                Some(draft) => battlefield_entry::entry_preview(txn, draft, None)?
                    .printed_abilities_lost(draft.id)?,
                None => txn.printed_abilities_lost(subject.id)?,
            }
        {
            // CR 607.2a, 702.35a: the card's linked ability, which triggers
            // only if this static moved it, offers to cast it.
            let linked = own.triggered.iter().any(|trigger| {
                matches!(trigger.condition.event(),
                    Some(EventPattern::LinkedStaticApplied { ability }) if *ability == index)
            });
            let extra = if linked {
                MoveExtra::Play
            } else {
                MoveExtra::of(replacement)
            };
            add(StaticKey::printed(subject.id, index), replacement, extra)?;
        }
    }
    for live in live_replacements(txn, &[ReplacedKind::Move])? {
        let own = matches!(&live.replacement.event, ReplacedEvent::Move { object, .. } if *object == Scope::Source);
        if !own && mover.meets_static(live.replacement, Some(live.maker), destination)? {
            let extra = MoveExtra::of(live.replacement);
            add(live.ability, live.replacement, extra)?;
        }
    }
    Ok(())
}

/// Where a move effect puts the object of `owner`.
fn instead(replacement: &Replacement, owner: PlayerId) -> Result<Zone, String> {
    let EventChange::Destination { to, .. } = &replacement.change else {
        return Err("a move replacement changes the destination".into());
    };
    Ok(match to {
        Destination::Exile { .. } => Zone::Exile,
        Destination::OwnerHand => Zone::Hand { owner },
        Destination::Library {
            at: LibraryPlace::Top,
            ..
        } => Zone::Library { owner },
        Destination::Battlefield { .. } => Zone::Battlefield,
        _ => return Err("unchecked move replacement destination".into()),
    })
}

/// The object whose move is proposed, live or as a paid cost froze it.
struct Mover<'a> {
    txn: &'a RulesTxn,
    object: ObjectId,
    zone: Zone,
    owner: PlayerId,
    discard: bool,
    /// CR 609.1: whose spell or ability moves it as an effect, not a cost.
    effect_of: Option<PlayerId>,
    /// CR 614.12: the permanent it would be, while it would enter.
    entrant: Option<&'a Object>,
    facts: MoveSubjectFacts<'a>,
    /// CR 611.2c, 614.6: the permanent immediately before the move, read
    /// once an effect asks.
    before: std::cell::OnceCell<ObjectBefore>,
}

impl<'a> Mover<'a> {
    fn live(
        txn: &'a RulesTxn,
        subject: &'a Object,
        owner: PlayerId,
        context: MoveContext<'_>,
        entrant: Option<&'a Object>,
    ) -> Self {
        Self {
            txn,
            object: subject.id,
            zone: subject.zone,
            owner,
            discard: context.discard,
            effect_of: context.effect_of,
            entrant,
            facts: MoveSubjectFacts::live(txn, subject),
            before: std::cell::OnceCell::new(),
        }
    }

    fn paid(txn: &'a RulesTxn, before: &'a ObjectBefore, discard: bool) -> Self {
        let token = txn.is_token_card(before.components());
        Self {
            txn,
            object: before.object,
            zone: before.zone,
            owner: before.owner,
            discard,
            effect_of: None,
            entrant: None,
            facts: MoveSubjectFacts::Before { before, token },
            before: std::cell::OnceCell::new(),
        }
    }

    /// CR 603.10a: whether the permanent fit `filter` as it last existed.
    /// CR 731.3e reaches a permanent's cards only through "a card". A paid
    /// move met it as the effect applied; its players may have left since.
    fn last_existed(&self, filter: &Pred, holder: effects::Holder<'_>) -> Result<bool, String> {
        let before = match &self.facts {
            MoveSubjectFacts::Before { .. } => return Ok(true),
            MoveSubjectFacts::Live { .. } => match self.before.get() {
                Some(before) => before,
                None => {
                    let before = self.txn.object_before(self.object)?;
                    self.before.get_or_init(|| before)
                }
            },
        };
        self.txn
            .static_predicate(filter, holder, &effects::Facts::was(before))
    }

    /// CR 614.1a: the objects a move effect watches and where from, if its
    /// zones and cause fit a move to `to`. `you`: its controller, none for a
    /// paid move: what it says about players was settled as it applied, and
    /// they may have left since (CR 800.4a).
    fn proposed<'r>(
        &self,
        replacement: &'r Replacement,
        you: Option<PlayerId>,
        to: Zone,
    ) -> Option<(&'r Scope, Option<&'r ZoneExpr>)> {
        let ReplacedEvent::Move {
            object,
            from,
            to: watched,
            cause,
        } = &replacement.event
        else {
            return None;
        };
        // CR 702.35a: a discard-caused rule functions in hand and replaces
        // only a discard.
        let caused = match cause {
            None => true,
            Some(MoveCause::Discard { by }) => {
                self.discard
                    && matches!(self.zone, Zone::Hand { .. })
                    && by.as_ref().is_none_or(|by| {
                        (self.effect_of).is_some_and(|of| {
                            you.is_none_or(|you| self.txn.static_player(by, you, of))
                        })
                    })
            }
            // CR 608.3, 707.10: only a resolving spell enters from the stack,
            // and a copy of a spell was never cast.
            Some(MoveCause::NotCast) => {
                self.zone != Zone::Stack
                    || (self.txn.state.rules.tokens).contains_key(&self.object.card)
            }
        };
        let fits = |zone, expr: &ZoneExpr| match (zone, expr) {
            (Zone::Battlefield, ZoneExpr::Battlefield)
            | (Zone::Exile, ZoneExpr::Exile)
            | (Zone::Graveyard { .. }, ZoneExpr::Graveyards)
            | (Zone::Stack, ZoneExpr::Stack) => true,
            (Zone::Graveyard { owner }, ZoneExpr::Graveyard { of }) => {
                you.is_none_or(|you| self.txn.static_player(of, you, owner))
            }
            _ => false,
        };
        let from = from.as_ref();
        let arrives = match watched {
            Some(watched) => fits(to, watched),
            // CR 702.84a, 616.2: "anywhere else", wherever another effect
            // already sends it.
            None => !matches!(to, Zone::Battlefield | Zone::Exile),
        };
        (caused && from.is_none_or(|from| fits(self.zone, from)) && arrives)
            .then_some((object, from))
    }

    /// Whether another permanent's static ability replaces the move to `to`.
    /// `holder`: that permanent, none for a paid move, since it may have left
    /// or changed controller (CR 113.7a). What the ability says about a
    /// permanent as it last existed is then taken as read.
    fn meets_static(
        &self,
        replacement: &Replacement,
        holder: Option<Maker<'_>>,
        to: Zone,
    ) -> Result<bool, String> {
        let you = holder.map(Maker::you);
        let Some((
            Scope::Matching {
                filter,
                member: None,
                zone: ZoneExpr::Battlefield,
            },
            from,
        )) = self.proposed(replacement, you, to)
        else {
            return Ok(false);
        };
        match (from, holder) {
            (Some(ZoneExpr::Battlefield), None) => Ok(true),
            (Some(ZoneExpr::Battlefield), Some(holder)) => {
                self.last_existed(filter, effects::Holder::of(self.txn, holder))
            }
            _ => self.fits(filter),
        }
    }

    /// CR 400.6, 614.12: whether the card or token fits `filter`: where it
    /// is, or as it would be on the battlefield if it would enter.
    fn fits(&self, filter: &Pred) -> Result<bool, String> {
        let Some(entrant) = self.entrant else {
            return Ok(self.facts.card_or_token() && matches_subject(filter, &self.facts)?);
        };
        let preview = battlefield_entry::entry_preview(self.txn, entrant, None)?;
        matches_subject(filter, &MoveSubjectFacts::live(&preview, entrant))
    }

    /// CR 611.2c: whether an installed effect replaces the move to `to`: of
    /// the objects its instruction named, then the rest of what it says
    /// about them.
    fn meets_installed(
        &self,
        effect: &effects::ResolvedEffect,
        replacement: &Replacement,
        bound: &Bindings,
        to: Zone,
    ) -> Result<bool, String> {
        let you = effect.origin.controller;
        let live = matches!(self.facts, MoveSubjectFacts::Live { .. });
        let Some((object, from)) = self.proposed(replacement, live.then_some(you), to) else {
            return Ok(false);
        };
        let filter = match object.named() {
            Some((of, _)) if !bound.names(of, self.object) => return Ok(false),
            Some((_, rest)) => std::borrow::Cow::Owned(Pred(rest.to_vec())),
            None => object.filter().ok_or("unbound move replacement")?,
        };
        if from.is_none() {
            return self.fits(&filter);
        }
        self.last_existed(&filter, effects::Holder::resolved(you))
    }
}

/// CR 614.6, 701.9: the chosen cost retains its settled move. An external
/// rule may have left the battlefield since then, so read its printed rule
/// and the paid object's frozen facts instead of enumerating live rules.
pub(in crate::engine) fn paid_move_destination(
    txn: &RulesTxn,
    before: &ObjectBefore,
    movement: &MoveOutcome,
    proposed: Zone,
) -> Result<bool, String> {
    let Some(redirect) = &movement.redirect else {
        return Ok(movement.destination == proposed);
    };
    if redirect.proposed_destination != proposed || redirect.destination != movement.destination {
        return Ok(false);
    }
    // CR 701.9a: every paid move from hand to a graveyard is a discard.
    let discard =
        matches!(before.zone, Zone::Hand { .. }) && matches!(proposed, Zone::Graveyard { .. });
    let mover = Mover::paid(txn, before, discard);
    // CR 616.1f: each effect replaced the move the ones before it left.
    let mut at = proposed;
    for key in &redirect.applied {
        match paid_step(&mover, before, redirect, key, at)? {
            Some(next) if next != at => at = next,
            _ => return Ok(false),
        }
    }
    Ok(at != proposed && at == redirect.destination)
}

/// Where `key`, one of the effects that changed a paid move, puts an object
/// that was going to `at`; none if it doesn't replace that move.
fn paid_step(
    mover: &Mover<'_>,
    before: &ObjectBefore,
    redirect: &ZoneRedirect,
    key: &ReplacementKey,
    at: Zone,
) -> Result<Option<Zone>, String> {
    let txn = mover.txn;
    let owner = mover.owner;
    let left = before.zone == Zone::Battlefield;
    let replacement =
        match key {
            &COMMANDER => {
                let commander = txn.state.rules.commanders.history(before.object.card);
                return Ok((commander.is_some()
                    && [Zone::Hand { owner }, Zone::Library { owner }].contains(&at))
                .then_some(Zone::Command { owner }));
            }
            &FINALITY => {
                let finality = before.counters.iter().any(|stack| {
                    stack.kind == CounterKind::Finality && stack.count > Quantity::zero()
                });
                return Ok((left && finality && matches!(at, Zone::Graveyard { .. }))
                    .then_some(Zone::Exile));
            }
            ReplacementKey::Effect {
                effect: EffectKey::Resolved { id },
            } => match installed_replacements(txn).find(|(effect, ..)| effect.id == *id) {
                Some((effect, replacement, bound))
                    if mover.meets_installed(effect, replacement, bound, at)? =>
                {
                    replacement
                }
                _ => return Ok(None),
            },
            ReplacementKey::Effect {
                effect: EffectKey::StaticAbility { ability },
            } => {
                // CR 113.7a, 707.2: the static ability of the values the source
                // had as it applied, a copied one's included.
                let Some(origin) = &redirect.printed else {
                    return Ok(None);
                };
                let StaticEffect::Rule {
                    rule: Rule::Replacement { replacement },
                    ..
                } = &txn.static_text(origin)?.effect
                else {
                    return Ok(None);
                };
                let own = matches!(
                    mover.proposed(replacement, None, at),
                    Some((Scope::Source, _))
                );
                let met = if own {
                    ability.source.object() == Some(before.object)
                } else {
                    mover.meets_static(replacement, None, at)?
                };
                if !met {
                    return Ok(None);
                }
                replacement
            }
            _ => return Ok(None),
        };
    instead(replacement, owner).map(Some)
}

enum MoveSubjectFacts<'a> {
    Live {
        txn: &'a RulesTxn,
        subject: &'a Object,
        token: bool,
    },
    Before {
        before: &'a ObjectBefore,
        token: bool,
    },
}

impl<'a> MoveSubjectFacts<'a> {
    fn live(txn: &'a RulesTxn, subject: &'a Object) -> Self {
        let token = if subject.zone == Zone::Battlefield {
            txn.is_token_card(subject.components())
        } else {
            let row = txn.state.rules.tokens.get(&subject.id.card);
            row.is_some_and(|token| token.is_token(subject))
        };
        Self::Live {
            txn,
            subject,
            token,
        }
    }

    /// CR 707.10a: a copy of a spell is neither.
    fn card_or_token(&self) -> bool {
        match self {
            Self::Live {
                txn,
                subject,
                token,
            } => {
                *token
                    || subject.zone == Zone::Battlefield
                    || !txn.state.rules.tokens.contains_key(&subject.id.card)
            }
            Self::Before { .. } => true,
        }
    }
}

impl crate::query::ObjectFacts for MoveSubjectFacts<'_> {
    fn zone(&self) -> Zone {
        match self {
            Self::Live { subject, .. } => subject.zone,
            Self::Before { before, .. } => before.zone,
        }
    }
    fn controller(&self) -> PlayerId {
        match self {
            Self::Live { subject, .. } => subject.controller,
            Self::Before { before, .. } => before.controller,
        }
    }
    fn is_token(&self) -> crate::query::Tri {
        match self {
            Self::Live { token, .. } | Self::Before { token, .. } => (*token).into(),
        }
    }
}

impl crate::query::TryObjectFacts for MoveSubjectFacts<'_> {
    type Error = String;
    type Facts = Self;

    fn facts(&self) -> &Self {
        self
    }
    fn try_structural(&self) -> Result<Option<std::borrow::Cow<'_, Characteristics>>, String> {
        Ok(match self {
            Self::Live { txn, subject, .. } => {
                if subject.exiled_face_down.is_some() {
                    return Ok(None);
                }
                Some(std::borrow::Cow::Owned(txn.characteristics(subject.id)?))
            }
            Self::Before { before, .. } => {
                Some(std::borrow::Cow::Borrowed(&before.characteristics))
            }
        })
    }
}

/// The checker admits no filter that reads "you" here.
fn matches_subject(filter: &Pred, subject: &MoveSubjectFacts<'_>) -> Result<bool, String> {
    use crate::query::{ObjectFacts, Tri};
    let you = subject.controller();
    match crate::query::try_matches_pred(subject, you.into(), filter)? {
        Tri::Yes => Ok(true),
        Tri::No => Ok(false),
        Tri::Unknown => match subject {
            MoveSubjectFacts::Live { subject, .. } if subject.exiled_face_down.is_some() => {
                Ok(false)
            }
            _ => Err("unaudited move replacement filter".into()),
        },
    }
}
