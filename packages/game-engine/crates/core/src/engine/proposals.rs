//! CR 601.2a-b, 601.3, 118.9a: every way a player may cast a card now, and
//! what each costs. The legal cast list, the question of how a spell is cast,
//! the price shown before the cast and the check when a player leaves all
//! read it here.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use cast::OptionRef;
use casting::{PlayAs, PlayPermissionId, SpellAnnouncement};
use chosen_cost::SpellPayer;
use mtg_contracts::SpendOnly;
use mtg_view::Under;
use optional_costs::{KeyedOption, printed};

/// The permission a cast action names.
#[derive(Clone, Copy)]
pub(crate) enum Grant {
    /// The card's own route, or the one a permission without a price opens.
    Ordinary,
    /// The one of this name; none if it needs none.
    Named(Option<Under<ObjectId>>),
}

/// One cast a player may name at priority.
#[derive(Clone, Copy)]
pub(crate) struct CastAction {
    pub card: CardId,
    pub face: CardFace,
    /// CR 702.37c: cast face down using its morph ability.
    pub face_down: bool,
    pub grant: Grant,
}

impl CastAction {
    pub(crate) fn ordinary(card: CardId, face: CardFace) -> Self {
        Self {
            card,
            face,
            face_down: false,
            grant: Grant::Ordinary,
        }
    }

    pub(super) fn face_down(card: CardId, under: Option<Under<ObjectId>>) -> Self {
        Self {
            face_down: true,
            grant: Grant::Named(under),
            ..Self::ordinary(card, CardFace::Front)
        }
    }

    pub(super) fn granted(card: CardId, face: CardFace, under: Option<Under<ObjectId>>) -> Self {
        Self {
            grant: Grant::Named(under),
            ..Self::ordinary(card, face)
        }
    }

    /// The cast `action` names, or none for any other action.
    pub(super) fn of<S: mtg_view::Space>(
        action: &Action<S>,
        object: impl Fn(&S::Object) -> Result<ObjectId, String>,
    ) -> Result<Option<Self>, String> {
        let named = |under: &Option<Under<S::Object>>| {
            let named = under.as_ref().map(|under| under.try_map(&object));
            named.transpose()
        };
        Ok(Some(match action {
            Action::Cast { card } => Self::ordinary(object(card)?.card, CardFace::Front),
            Action::CastBackFace { card } => Self::ordinary(object(card)?.card, CardFace::Back),
            Action::CastFused { card } => Self::ordinary(object(card)?.card, CardFace::Fused),
            Action::CastFaceDown { card, under } => {
                Self::face_down(object(card)?.card, named(under)?)
            }
            Action::CastGranted { card, face, under } => {
                Self::granted(object(card)?.card, (*face).into(), named(under)?)
            }
            _ => return Ok(None),
        }))
    }
}

/// One way to cast a card: the cast and an option it announces. It holds only
/// while the game it was read from is unchanged.
#[derive(Clone)]
pub struct Proposal {
    pub(super) cast: SpellAnnouncement,
    /// The option paid in place of the price the cast itself has (CR 118.9),
    /// or the extra without which it has no legal targets (CR 601.2c).
    pub needs: Option<OptionRef>,
    /// What the cast may announce, in the order its question lists them.
    options: Vec<OptionRef>,
}

impl Proposal {
    /// The name the question of how to cast the spell gives this option.
    pub fn option_id(&self, key: &OptionRef) -> Option<u32> {
        (0..)
            .zip(&self.options)
            .find_map(|(id, option)| (option == key).then_some(id))
    }

    /// CR 702.103b: whether it casts the spell as an Aura its card isn't.
    pub(super) fn makes_aura(&self, definition: &Definition) -> bool {
        (self.needs.as_ref())
            .and_then(|option| option.resolve(definition))
            .is_some_and(CastOption::makes_aura)
    }
}

/// How many of a cast's prices a reader needs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Prices {
    /// Only its own: an instruction casts it (CR 608.2g).
    Own,
    /// Its own, else the first other one it can be cast for.
    First,
    All,
}

/// A cast and the prices it may begin at: [`legal_prices`].
pub(super) type Ways = (SpellAnnouncement, Vec<Option<OptionRef>>);

impl RulesTxn {
    /// CR 601.2a-b, 601.3: the ways to take this cast action now, the one for
    /// the cast's own price first. Empty when it isn't a legal cast.
    #[inline]
    pub fn proposals(
        &self,
        viewer: PlayerId,
        action: &Action<Viewer>,
    ) -> Result<Vec<Proposal>, String> {
        proposals(self, viewer, action)
    }

    /// CR 601.2b, 601.2f: what `proposal` costs as `declared`, with the
    /// commander tax, increases and reductions that would lock with it. Costs
    /// that read the identities of targets not yet chosen are left out.
    #[inline]
    pub fn quote(&self, proposal: &Proposal, declared: &Declaration) -> Result<ManaCost, String> {
        quote(self, proposal, declared)
    }

    /// CR 118.8, 601.2b: the costs a required choice of this cast can pay
    /// with the caster's objects and life; the mana isn't judged.
    #[inline]
    pub fn payable_choices(&self, proposal: &Proposal) -> Result<Vec<CastOptionKey>, String> {
        payable_choices(self, proposal)
    }

    #[inline]
    pub(super) fn can_propose(
        &self,
        player: PlayerId,
        action: CastAction,
    ) -> Result<bool, RuleError> {
        can_propose(self, player, action)
    }

    #[inline]
    pub(super) fn granted_cast_choices(
        &self,
        player: PlayerId,
        object: &Object,
        face: CardFace,
    ) -> Result<Vec<Option<Under<ObjectId>>>, String> {
        granted_cast_choices(self, player, object, face)
    }

    #[inline]
    pub(crate) fn announce_cast(
        &mut self,
        player: PlayerId,
        action: CastAction,
    ) -> Result<(), String> {
        announce_cast(self, player, action)
    }

    // Priority and resolution permissions differ on timing and origin. Once
    // those are established, target and mandatory sacrifice availability are
    // properties of the same proposed spell.
    #[inline]
    pub(super) fn spell_proposal_obstacle(
        &self,
        program: &SpellProgram,
        player: PlayerId,
        source: &Characteristics,
        spell: ObjectId,
    ) -> Result<Option<&'static str>, String> {
        spell_proposal_obstacle(self, program, player, source, spell)
    }
}

/// What a cast's options depend on besides its card.
pub(super) struct CastPlace<'a> {
    pub player: PlayerId,
    pub from: Zone,
    pub permission: Option<&'a PlayPermissionId>,
    /// [`SpellAnnouncement::late`].
    pub late: bool,
    /// [`SpellAnnouncement::as_printed`].
    pub as_printed: bool,
}

/// CR 118.8-9, 601.2b: the options a cast of this face from `place` may
/// announce: its optional additional costs, then the alternatives usable
/// there whose printed condition `holds`. An option that opens a zone is its
/// own cast there, never an answer.
pub(super) fn options_for<'d>(
    txn: &RulesTxn,
    definition: &'d Definition,
    place: &CastPlace<'_>,
    holds: impl Fn(&mtg_contracts::kir::Cond) -> Result<bool, String>,
) -> Result<Vec<KeyedOption<'d>>, String> {
    let turn = &txn.state.rules;
    // CR 702.190a: the declare blockers step of the caster's own turn.
    let blocks = turn.turn.step == TurnStep::DeclareBlockers && turn.active == Some(place.player);
    let now = |option: &CastOption| match option.timing {
        None => true,
        // CR 118.9: an alternative cost is there in time too.
        Some(CastTiming::Flash) => place.late || option.alternative(),
        Some(CastTiming::DeclareBlockers) => blocks,
    };
    let mut options: Vec<_> = (definition.keyed_cast_options())
        .filter(|(_, option)| option.announced_extra() && now(option))
        .flat_map(|option| optional_costs::offers(txn.seating(), option, place.player))
        .chain(optional_costs::choices_of_cost(definition))
        .collect();
    if let Some((key, option)) =
        optional_costs::alternative_cost_in_zone(txn, definition, place.from, place.permission)
        && now(option)
        && !(place.as_printed && option.makes_aura())
        && (option.when.as_ref()).map_or(Ok(true), holds)?
    {
        options.push(printed((key, option)));
    }
    Ok(options)
}

/// CR 601.3b, e: the option with a timing of its own, or the one that makes
/// the spell an Aura, which a cast its card alone doesn't allow must announce.
pub(super) fn timed_option(definition: &Definition) -> Option<optional_costs::PrintedOption<'_>> {
    definition
        .keyed_cast_options()
        .find(|(_, option)| allows_late(option))
}

/// CR 601.3b, e: whether a spell can be cast out of time by announcing it.
pub(super) fn allows_late(option: &CastOption) -> bool {
    option.timing.is_some() || option.makes_aura()
}

/// What a cast may begin as (CR 601.3).
#[derive(Default)]
struct Start {
    /// [`SpellAnnouncement::late`].
    late: bool,
    target_timing: bool,
    /// [`SpellAnnouncement::as_printed`].
    as_printed: bool,
}

/// CR 601.3, 601.3e, 702.103d: whether a rule, the time and the permission let
/// `player` begin this cast, read for the spell its card is and, apart from
/// that, for the Aura an option makes it.
fn start(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: (CardFace, bool),
    definition: &Definition,
    permission: Option<&PlayPermissionId>,
) -> Result<Start, RuleError> {
    let begins = |form: &Object| {
        casting::begin_cast_values(txn, player, form, face, definition)?;
        Ok(casting::in_time(txn, player, form, face, definition)?)
    };
    let Some(aura) = attachments::as_bestowed(object, definition) else {
        let outside = !begins(object)?;
        let target_timing = outside && !face.1 && timing_test(definition).is_some();
        let late = outside && !target_timing;
        return match late && timed_option(definition).is_none() && !spell_gifts::any_timed(txn)? {
            true => Err(RuleError::illegal(casting::OUT_OF_TIME)),
            false => Ok(Start {
                late,
                target_timing,
                as_printed: false,
            }),
        };
    };
    // `None` for a form a rule or its permission forbids, whatever the time.
    let allowed = |form: &Object| -> Result<Option<bool>, RuleError> {
        if let Some(id) = permission {
            let held = txn.routes(player, form, face.0, false)?;
            if !held.iter().any(|held| held.id == *id) {
                return Ok(None);
            }
        }
        match begins(form) {
            Err(RuleError::Illegal(_)) => Ok(None),
            in_time => in_time.map(Some),
        }
    };
    let (card, aura) = (allowed(object)?, allowed(&aura)?);
    let (late, as_printed) = (card != Some(true), aura != Some(true));
    // CR 101.2, 118.9a: a timed gift is an alternative cost, which only the
    // spell its card is can have.
    let gifted = card.is_some() && spell_gifts::any_timed(txn)?;
    match late && as_printed && !gifted {
        true => Err(RuleError::illegal("this spell can't be cast now")),
        false => Ok(Start {
            late,
            as_printed,
            target_timing: false,
        }),
    }
}

/// CR 702.103b, d: whether an announced spell, `current` on the stack, is read
/// as the bestowed Aura: it is one, or it still has to become one.
pub(super) fn read_as_aura(
    txn: &RulesTxn,
    entry: &StackInstance,
    current: &Object,
) -> Result<bool, String> {
    let waits = entry.declaration.options.is_none()
        && entry.cast.as_ref().is_some_and(|cast| cast.late)
        && txn.stack_definition(entry)?.bestows();
    Ok(waits || attachments::bestowed(txn, current))
}

/// [`options_for`] a cast not yet begun: its conditions are read now.
fn live_options<'d>(
    txn: &RulesTxn,
    cast: &SpellAnnouncement,
    definition: &'d Definition,
) -> Result<Vec<KeyedOption<'d>>, String> {
    let permission = cast.play_permission.as_ref();
    let place = CastPlace {
        player: cast.player,
        from: cast.cast_from,
        permission,
        late: cast.late,
        as_printed: cast.as_printed,
    };
    let mut options = options_for(txn, definition, &place, |condition| {
        let values = cast_values(txn, cast, definition, false)?;
        let context = modal::announcement_context(cast.player, Some(&*values));
        txn.evaluate_condition(&context, condition)
    })?;
    // CR 118.9a: an instruction's own price is the one alternative.
    options.retain(|(_, option)| cast.price.is_none() || !option.alternative());
    if spell_gifts::any(txn) {
        let (source, from) = (cast.source(), cast.cast_from);
        let reads = |aura| {
            Ok(Some(spell_gifts::SpellCast {
                caster: cast.player,
                from,
                object: std::borrow::Cow::Owned(Object {
                    id: source,
                    face_down: FaceDown::cast(txn, source.card, cast.face_down)?,
                    ..txn.current(cast.original_object)?.clone()
                }),
                characteristics: cast_values(txn, cast, definition, aura)?,
                entry: None,
            }))
        };
        // CR 118.9a: beside no other alternative.
        let instead = !cast.face_down
            && costs::base_price(txn, source, from, permission, cast.price.as_ref(), &[])?
                == cast::BasePrice::Printed;
        let forms = spell_gifts::Forms::open(definition, cast.late, &options);
        let given = spell_gifts::GivenOptions::read(txn, definition, forms, instead, reads)?;
        options.extend(given.either());
    }
    Ok(options)
}

fn proposals(
    txn: &RulesTxn,
    viewer: PlayerId,
    action: &Action<Viewer>,
) -> Result<Vec<Proposal>, String> {
    let action = CastAction::of(action, |handle| txn.resolve_handle(viewer, handle))?
        .ok_or("not a cast action")?;
    match propose(txn, viewer, action, Prices::All) {
        Ok(ways) => ways_of(txn, ways),
        Err(RuleError::Illegal(_)) => Ok(vec![]),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn ways_of(txn: &RulesTxn, (cast, prices): Ways) -> Result<Vec<Proposal>, String> {
    let definition = txn.proposal_definition(cast.source(), cast.face_down)?;
    let options: Vec<_> = (live_options(txn, &cast, definition)?.into_iter())
        .map(|(key, _)| key)
        .collect();
    Ok(prices
        .into_iter()
        .map(|needs| Proposal {
            cast: cast.clone(),
            needs,
            options: options.clone(),
        })
        .collect())
}

fn quote(txn: &RulesTxn, proposal: &Proposal, declared: &Declaration) -> Result<ManaCost, String> {
    let cast = &proposal.cast;
    let source = cast.source();
    let mut declared = std::borrow::Cow::Borrowed(declared);
    let timed = (cast.late)
        .then(|| timed_option(txn.proposal_definition(source, cast.face_down).ok()?))
        .flatten()
        .filter(|(key, option)| {
            let other = (proposal.needs.as_ref())
                .and_then(|needs| needs.resolve(txn.proposal_definition(source, false).ok()?));
            option.announced_extra() && !declared.chose(*key) && !other.is_some_and(allows_late)
        })
        .map(|(key, _)| OptionRef::Printed(key));
    for option in proposal.needs.iter().cloned().chain(timed) {
        (declared.to_mut().options.get_or_insert_default()).push(ChosenOption::once(option));
    }
    // CR 700.2h: a mode is chosen, and the cheapest one costs this much.
    if declared.modes.is_none() && !cast.face_down {
        let definition = txn.proposal_definition(source, false)?;
        let modal = definition.modal_spell.as_ref();
        if let Some(mode) = modal.and_then(mtg_contracts::ModalSpell::cheapest_mode) {
            declared.to_mut().modes = Some(mode);
        }
    }
    // CR 702.103b: priced as the spell the option makes it.
    let definition = txn.proposal_definition(source, cast.face_down)?;
    let bestowed = proposal.makes_aura(definition);
    // CR 115.3, 601.2c, 601.2f: a prospective discount is not enough
    // to fund a spell. Count only occurrences the program requires,
    // leaving optional picks and targets of unchosen modes out.
    let program = proposal
        .needs
        .as_ref()
        .and_then(|key| key.resolve(definition))
        .and_then(CastOption::program)
        .or(definition.spell.as_ref());
    let targets = program
        .into_iter()
        .flat_map(|p| &p.targets)
        .filter_map(|t| t.number.form_bounds(declared.x.as_ref()))
        .fold(0u32, |n, (min, _)| n.saturating_add(min));
    let price = |txn: &RulesTxn| {
        let permission = cast.play_permission.as_ref();
        let (player, from) = (cast.player, cast.cast_from);
        costs::price_cast(
            txn,
            source,
            player,
            from,
            permission,
            cast.price.as_ref(),
            (&declared, targets),
        )
    };
    let (_, total) = if cast.face_down || bestowed {
        // CR 702.37c, 708.4: price the characteristics the spell will have.
        let mut fork = txn.fork();
        let object =
            (fork.rules_mut().objects.get_mut(&source.card)).ok_or("missing quote card")?;
        object.face_down = FaceDown::cast(txn, source.card, cast.face_down)?;
        object.bestowed = bestowed;
        price(&fork)?
    } else {
        price(txn)?
    };
    if !casting::route_life_payable(txn, cast, total != zero_mana_cost())? {
        return Err("insufficient life for this cast".into());
    }
    Ok(total)
}

/// CR 601.2f: a cast's cost before its X is announced.
pub(super) struct OpenPrice {
    /// How many {X} it has.
    pub x: u8,
    pub mana: ManaCost,
    /// What reductions take off the X: what `mana` has no generic left for, or
    /// all of it where only some mana may pay the X.
    pub less: Option<Quantity>,
}

/// CR 601.2f, 903.8: whether anything changes what `cast` costs.
pub(super) fn price_changes(txn: &RulesTxn, cast: &SpellAnnouncement) -> Result<bool, String> {
    let zero = Quantity::zero();
    let lock = txn.cost_lock_inputs(
        cast.source(),
        cast.player,
        (cast.cast_from, cast.play_permission.as_ref()),
        0,
        &[],
        (Some(&zero), &[]),
    )?;
    let (tax, changes) = lock.reasons();
    Ok(!tax.is_zero() || !changes.is_empty())
}

/// CR 107.3a, 601.2f: what `way` costs with its {X} left open. None for a
/// price with hybrid symbols, or one whose changes read the X (its mana value).
pub(super) fn open_price(txn: &RulesTxn, way: &Proposal) -> Result<Option<OpenPrice>, String> {
    let (cast, source) = (&way.cast, way.cast.source());
    let definition = txn.proposal_definition(source, cast.face_down)?;
    let Some(x) = with_symbols(txn, way, |symbols| {
        let required = definition.cast_options.iter().filter(|o| o.required());
        let x = required.fold(symbols.x, |x, o| x.saturating_add(o.cost().xs()));
        Ok(symbols.hybrid.is_empty().then_some(x))
    })?
    else {
        return Ok(None);
    };
    if x == 0 {
        let mana = quote(txn, way, &Declaration::default())?;
        return Ok(Some(OpenPrice {
            x,
            mana,
            less: None,
        }));
    }
    // A change that reads the mana value: this X is compared, never priced.
    let (none, far) = (Quantity::zero(), Quantity::from(1_000_000_000));
    let from = (cast.cast_from, cast.play_permission.as_ref());
    let changes = |x| txn.cost_lock_inputs(source, cast.player, from, 0, &[], (Some(x), &[]));
    let lock = changes(&none)?;
    if lock != changes(&far)? {
        return Ok(None);
    }
    // The least X the reductions can't use up: what is not X is the rest of
    // the price, and what is missing from X is what they still take off.
    let mut announced = lock.most_off();
    announced.add(&1.into());
    let mut paid = announced.clone();
    paid.multiply(&Quantity::from(i64::from(x)));
    let declared = Declaration {
        x: Some(announced),
        ..Declaration::default()
    };
    let mut mana = quote(txn, way, &declared)?;
    let less = SpendOnly::take_x(definition.spend_only.as_ref(), &mut mana, paid);
    Ok(Some(OpenPrice {
        x,
        mana,
        less: Some(less).filter(Quantity::is_positive),
    }))
}

/// The symbols of the base price `way` pays.
fn with_symbols<T>(
    txn: &RulesTxn,
    way: &Proposal,
    read: impl FnOnce(costs::PriceSymbols<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let (cast, source) = (&way.cast, way.cast.source());
    let permission = cast.play_permission.as_ref();
    let definition = txn.proposal_definition(source, cast.face_down)?;
    let needs: Vec<_> = (way.needs.iter().cloned())
        .map(ChosenOption::once)
        .collect();
    let (from, price) = (cast.cast_from, &cast.price);
    let base = costs::base_price(txn, source, from, permission, price.as_ref(), &needs)?;
    read(costs::base_symbols(
        txn, source, definition, &base, permission,
    )?)
}

/// CR 107.4e-f, 601.2b: every way to pay the hybrid and Phyrexian symbols this
/// price brings, with the life each takes.
pub(super) fn symbol_ways(
    txn: &RulesTxn,
    way: &Proposal,
) -> Result<Vec<mtg_contracts::HybridOutcome>, String> {
    with_symbols(txn, way, |symbols| {
        mtg_contracts::hybrid_outcomes(if way.cast.face_down {
            &[]
        } else {
            symbols.hybrid
        })
    })
}

fn can_propose(txn: &RulesTxn, player: PlayerId, action: CastAction) -> Result<bool, RuleError> {
    match propose(txn, player, action, Prices::First) {
        Ok(_) => Ok(true),
        Err(RuleError::Illegal(_)) => Ok(false),
        Err(error) => Err(error),
    }
}

fn announce_cast(txn: &mut RulesTxn, player: PlayerId, action: CastAction) -> Result<(), String> {
    let (cast, _) = propose(txn, player, action, Prices::First)?;
    txn.begin_spell_announcement(cast, None)
}

/// CR 601.2a-c, 601.3: the cast `action` names, with the prices it may begin
/// at. An ordinary cast from a zone the card doesn't open itself takes the
/// unnamed permission.
pub(super) fn propose(
    txn: &RulesTxn,
    player: PlayerId,
    action: CastAction,
    prices: Prices,
) -> Result<Ways, RuleError> {
    let proposal = propose_by(txn, player, action, prices);
    match (&proposal, action.grant) {
        (Err(RuleError::Illegal(_)), Grant::Ordinary) if !action.face_down => {
            let unnamed = CastAction {
                grant: Grant::Named(None),
                ..action
            };
            propose_by(txn, player, unnamed, prices).or(proposal)
        }
        _ => proposal,
    }
}

/// [`propose`] for a cast the open play step of `task` offers (CR 608.2g).
pub(super) fn propose_offered(
    txn: &RulesTxn,
    task: &kir::Task,
    action: CastAction,
) -> Result<Ways, RuleError> {
    let card = (txn.state.rules.objects.get(&action.card)).ok_or("invalid cast")?;
    let cast = (txn.offered_cast(task, (card.id, action.face))?)
        .ok_or_else(|| RuleError::illegal("the instruction doesn't offer this cast"))?;
    let definition = txn.proposal_definition(cast.source(), cast.face_down)?;
    let values = cast_values(txn, &cast, definition, false)?;
    let prices = legal_prices(txn, &cast, definition, &values, Prices::All)?;
    Ok((cast, prices))
}

/// [`propose`] by exactly the permission `action` names.
fn propose_by(
    txn: &RulesTxn,
    player: PlayerId,
    action: CastAction,
    prices: Prices,
) -> Result<Ways, RuleError> {
    if !matches!(txn.state.rules.frame, Frame::Priority) || txn.state.rules.priority != player {
        return Err(RuleError::illegal(
            "spell proposal requires its ordinary priority owner",
        ));
    }
    txn.validate_cast_permission(player)
        .map_err(RuleError::illegal)?;
    let object = (txn.state.rules.objects.get(&action.card)).ok_or("invalid cast")?;
    let (play_permission, definition) = if action.face_down {
        face_down_route(txn, player, object, action.grant)?
    } else {
        face_up_route(txn, player, object, action)?
    };
    let face = (action.face, action.face_down);
    let permission = play_permission.as_ref();
    let start = start(txn, player, object, face, definition, permission)?;
    let printed = &definition.characteristics;
    let values = casting::proposal_values(txn, object, face.0, face.1, player, printed)?;
    let cast = SpellAnnouncement {
        then: casting::permission_then(txn, play_permission.as_ref()),
        player,
        original_object: object.id,
        cast_from: object.zone,
        face: action.face,
        face_down: action.face_down,
        play_permission,
        price: None,
        late: start.late,
        target_timing: start.target_timing,
        as_printed: start.as_printed,
    };
    let prices = legal_prices(txn, &cast, definition, &values, prices)?;
    Ok((cast, prices))
}

/// CR 601.2b-c, 601.2h, 700.2: the prices the spell may begin at with legal
/// targets, modes and objects to pay with: `None` for the cast's own, or the
/// extra it needs, then each alternative. An error says what the cast's own
/// price lacks.
pub(super) fn legal_prices(
    txn: &RulesTxn,
    cast: &SpellAnnouncement,
    definition: &Definition,
    values: &Characteristics,
    prices: Prices,
) -> Result<Vec<Option<OptionRef>>, RuleError> {
    let (player, spell) = (cast.player, cast.original_object);
    let payer = SpellPayer::proposed(txn, cast, definition);
    let life = cast.price.as_ref().map_or(Ok(true), |price| {
        casting::route_life_payable(txn, cast, !price.cost().base_mana().is_zero())
    })?;
    let unpayable = !life || !payer.pays_owed(txn)? || !pays_a_choice(txn, &payer, definition)?;
    let obstacle = |program: &SpellProgram, values: &Characteristics| {
        if unpayable {
            return Ok(Some("no payable additional cost"));
        }
        if cast.target_timing {
            let test = timing_test(definition).ok_or("missing timing rule")?;
            let source = casting::proposal_object(
                txn,
                txn.current(spell)?,
                cast.face,
                cast.face_down,
                player,
            )?;
            let by = targets::Targeting::proposed(player, true, values, None, None);
            let [spec] = program.targets.as_slice() else {
                return Ok(Some(casting::OUT_OF_TIME));
            };
            for candidate in txn.legal_targets(&by, spec, None)? {
                if timing_candidate(txn, &source, test, &candidate)? {
                    return Ok(None);
                }
            }
            return Ok(Some(casting::OUT_OF_TIME));
        }
        txn.spell_proposal_obstacle(program, player, values, spell)
    };
    let own = obstacle(
        definition.spell.as_ref().ok_or("missing cast program")?,
        values,
    )?;
    // CR 601.3b: out of time, a price needs the option that allows it now.
    let timed = !cast.late
        || match timed_option(definition).filter(|(_, option)| option.announced_extra()) {
            Some((_, option)) => payer.pays(txn, option, true)?,
            None => false,
        };
    let by = casting::permission_keyword(txn, cast.play_permission.as_ref());
    // CR 118.6a, 118.9a: first choose the route. A card without a mana
    // cost may use an alternative, including a resolving free cast.
    let permission = cast.play_permission.as_ref();
    let needs_alternative = !cast.face_down
        && definition.characteristics.payable_cost().is_none()
        && costs::base_price(
            txn,
            cast.source(),
            cast.cast_from,
            permission,
            cast.price.as_ref(),
            &[],
        )?
        .is_mana_cost(txn, permission);
    let mut legal = vec![];
    if by.is_some() || needs_alternative {
        // Only an alternative can supply the price.
    } else if timed && own.is_none() {
        legal.push(None);
    } else if let Some((key, program)) = optional_costs::other_program(definition)
        && timed
        && let Some((name, _)) =
            (live_options(txn, cast, definition)?.into_iter()).find(|(name, option)| {
                name.is(key)
                    && option.announced_extra()
                    && name.opponent().is_none_or(|player| txn.is_live(player))
            })
        && obstacle(program, values)?.is_none()
        && let Some(option) = definition.cast_option(key)
        && payer.pays(txn, option, true)?
    {
        legal.push(Some(name));
    }
    if prices == Prices::All || legal.is_empty() && prices == Prices::First {
        // An extra that gives the spell its targets goes with any of these.
        let unaimed = own.is_some() && legal.is_empty() || by.is_some() && own.is_some();
        for (key, option) in live_options(txn, cast, definition)? {
            // CR 601.3e: another program has its own targets.
            let blocked = match option.program() {
                Some(program) => {
                    let values = cast_values(txn, cast, definition, option.makes_aura())?;
                    obstacle(program, &values)?.is_some()
                }
                None => unaimed,
            };
            if option.alternative()
                && (by.is_none() || option.keyword == by)
                && (timed || allows_late(&option))
                && !blocked
                && payer.pays(txn, &option, true)?
            {
                legal.push(Some(key));
            }
        }
    }
    if legal.is_empty() {
        return Err(RuleError::illegal(own.unwrap_or(casting::OUT_OF_TIME)));
    }
    if let Some(modal) = &definition.modal_spell {
        let source = &definition.characteristics;
        let selection = |chosen: &[ChosenOption]| {
            txn.modal_has_selection(modal, player, source, None, chosen, None)
        };
        let mut offered = selection(&[])?;
        // CR 700.2, 702.33d: paying the option may change how many modes the
        // spell needs.
        if !offered
            && prices != Prices::Own
            && let Some(key) = optional_costs::mode_count_option(modal)
            && let Some(option) = definition.cast_option(key)
        {
            offered = payer.pays(txn, option, true)? && selection(&[ChosenOption::printed(key)])?;
        }
        if !offered {
            return Err(RuleError::illegal(
                "no legal mode selection for this proposal",
            ));
        }
    }
    Ok(legal)
}

/// The values the spell would have, cast as its card or as the `aura` an option
/// makes it.
fn cast_values<'d>(
    txn: &RulesTxn,
    cast: &SpellAnnouncement,
    definition: &'d Definition,
    aura: bool,
) -> Result<std::borrow::Cow<'d, Characteristics>, String> {
    let object = txn.current(cast.original_object)?;
    let aura = aura
        .then(|| attachments::as_bestowed(object, definition))
        .flatten();
    let printed = &definition.characteristics;
    let (face, face_down) = (cast.face, cast.face_down);
    let object = aura.as_ref().unwrap_or(object);
    casting::proposal_values(txn, object, face, face_down, cast.player, printed)
}

/// CR 118.8: whether a required choice between costs leaves one to pay.
fn pays_a_choice(
    txn: &RulesTxn,
    payer: &SpellPayer,
    definition: &Definition,
) -> Result<bool, String> {
    let mut costs = definition.choices_of_cost().peekable();
    if costs.peek().is_none() {
        return Ok(true);
    }
    for (_, cost) in costs {
        if payer.pays(txn, &cost, true)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn payable_choices(txn: &RulesTxn, way: &Proposal) -> Result<Vec<CastOptionKey>, String> {
    let cast = &way.cast;
    let definition = txn.proposal_definition(cast.source(), cast.face_down)?;
    let payer = SpellPayer::proposed(txn, cast, definition);
    let mut payable = vec![];
    for (key, cost) in definition.choices_of_cost() {
        if payer.pays(txn, &cost, true)? {
            payable.push(key);
        }
    }
    Ok(payable)
}

fn spell_proposal_obstacle(
    txn: &RulesTxn,
    program: &SpellProgram,
    player: PlayerId,
    source: &Characteristics,
    spell: ObjectId,
) -> Result<Option<&'static str>, String> {
    // A spell names no battlefield source, so no target excludes one; only
    // a merge reads its own spell (CR 702.140a).
    let spell = (program.resolution == SpellResolution::Merge).then_some(spell);
    let by = targets::Targeting::proposed(player, true, source, spell, None);
    if !txn.has_required_targets(program, &by)? {
        return Ok(Some("no legal target for this proposal"));
    }
    Ok(None)
}

/// CR 601.2a, 601.3: the permission a face-up cast uses and the face it casts.
fn face_up_route<'t>(
    txn: &'t RulesTxn,
    player: PlayerId,
    object: &Object,
    action: CastAction,
) -> Result<(Option<PlayPermissionId>, &'t Definition), RuleError> {
    let (card, face) = (object.id.card, action.face);
    let root = txn.card_definition(card)?;
    let offered = match (face, action.grant) {
        (CardFace::Front, _) => true,
        (CardFace::Back, _) => root.faces().any(|candidate| candidate == face),
        // CR 702.102a: a fused split spell only by the ordinary cast from hand.
        (CardFace::Fused, Grant::Ordinary) => root.fused.is_some(),
        (CardFace::Fused, _) => false,
    };
    if !offered {
        return Err(RuleError::illegal("card cannot be cast as that face"));
    }
    let play_permission = match action.grant {
        // `granted_cast_choices` offers the others.
        Grant::Ordinary if object.zone == Zone::Exile => {
            casting::ordinary_exile_permission(txn, player, object, face)?
        }
        Grant::Ordinary => None,
        Grant::Named(under) => casting::grant_routes(txn, player, object, face, PlayAs::Spell)?
            .into_iter()
            .find_map(|way| (way.under == under).then_some(Some(way.id)))
            .ok_or_else(|| RuleError::illegal("missing or used play permission"))?,
    };
    let ordinary_graveyard =
        matches!(object.zone, Zone::Graveyard { .. }) && play_permission.is_some();
    let transformed_cast = face == CardFace::Back && root.transformed_cast().is_some();
    let definition = root.face(face).ok_or("missing cast face")?;
    // CR 702.34a, 702.81a, 702.133a, 702.138a: a printed graveyard
    // route permits the owner to cast the card from their graveyard.
    // CR 716.3d, 611.2a-b: an exiled card may be cast with an
    // Adventure's (not as an Adventure) or a resolved effect's permission.
    let printed_graveyard_route =
        object.zone == (Zone::Graveyard { owner: player }) && !ordinary_graveyard;
    // CR 108.3, 601.3: without a permission a player casts only their own
    // cards; a permission says whose and where (`casting::routes`).
    let unaided = match object.zone {
        Zone::Hand { owner } => owner == player,
        Zone::Command { owner } => {
            owner == player && txn.state.rules.commanders.history(card).is_some()
        }
        Zone::Graveyard { owner } => {
            owner == player
                && (casting::opens_graveyard(txn, player, object.id, definition)?
                    || transformed_cast)
        }
        _ => false,
    };
    if !casting::allows_cast_origin(face, definition, object.zone)
        || (transformed_cast && !printed_graveyard_route)
        || !(unaided || play_permission.is_some())
        || definition.spell.is_none()
        || !casting::permission_mana_payable(txn, play_permission.as_ref(), definition)
    {
        return Err(RuleError::illegal("invalid or unsupported cast"));
    }
    Ok((play_permission, definition))
}

/// CR 702.37a-d, 702.168b, 708.4: a card with morph or disguise may be cast
/// face down, as the 2/2 creature spell, from any zone it may be cast from for
/// its mana cost.
fn face_down_route<'t>(
    txn: &'t RulesTxn,
    player: PlayerId,
    object: &Object,
    grant: Grant,
) -> Result<(Option<PlayPermissionId>, &'t Definition), RuleError> {
    let card = object.id.card;
    let refused = || RuleError::illegal("invalid or unsupported face-down cast");
    if txn.card_definition(card)?.face_down.is_none() || txn.state.rules.tokens.contains_key(&card)
    {
        return Err(refused());
    }
    let unaided = object.zone == (Zone::Hand { owner: player })
        || (object.zone == (Zone::Command { owner: player })
            && txn.state.rules.commanders.history(card).is_some());
    let permission = match grant {
        Grant::Ordinary | Grant::Named(None) if unaided => {
            casting::casts_face_down(txn, object, None).then_some(None)
        }
        Grant::Named(under) if !unaided => {
            casting::grant_routes(txn, player, object, CardFace::Front, PlayAs::FaceDown)?
                .into_iter()
                .find_map(|way| (way.under == under).then_some(Some(way.id)))
        }
        _ => None,
    };
    let definition = txn.proposal_definition(object.id, true)?;
    Ok((permission.ok_or_else(refused)?, definition))
}

fn granted_cast_choices(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Vec<Option<Under<ObjectId>>>, String> {
    let mut choices = Vec::new();
    let mut ways = casting::grant_routes(txn, player, object, face, PlayAs::Spell)?;
    // The ordinary cast from exile already takes one of them.
    if object.zone == Zone::Exile {
        let taken = casting::ordinary_exile_permission(txn, player, object, face)?;
        ways.retain(|way| Some(&way.id) != taken.as_ref());
    }
    let card = object.id.card;
    let legal = |action| propose_by(txn, player, action, Prices::First).is_ok();
    for casting::GrantRoute { under, .. } in ways {
        // Without a printed cast, the ordinary cast action already offers
        // the unnamed grant.
        if under.is_none() && !legal(CastAction::ordinary(card, face)) {
            continue;
        }
        if legal(CastAction::granted(card, face, under)) {
            choices.push(under);
        }
    }
    Ok(choices)
}

/// CR 702.103b: the values of the Aura bestow makes the announced spell.
pub(super) fn aura_values(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Characteristics, String> {
    let aura = Object {
        bestowed: true,
        ..txn.current(entry.source_id()?)?.clone()
    };
    let printed = &txn.stack_definition(entry)?.characteristics;
    Ok(txn.proposal_characteristics(&aura, printed)?.into_owned())
}

/// CR 601.3b: the target test belongs to the spell's own timing permission.
pub(super) fn timing_test(definition: &Definition) -> Option<&mtg_contracts::kir::TargetMeasure> {
    use mtg_contracts::kir::{Rule, SpellRuleGift, StaticEffect};
    definition.static_abilities.iter().find_map(|a| {
        if let StaticEffect::Rule {
            rule: Rule::SpellAbility(grant),
            ..
        } = &a.effect
            && let SpellRuleGift::AsThoughFlash { targets } = &grant.gives
        {
            return targets.as_ref();
        }
        None
    })
}

pub(super) fn timing_candidate(
    txn: &RulesTxn,
    source: &Object,
    test: &mtg_contracts::kir::TargetMeasure,
    candidate: &Candidate<Rules>,
) -> Result<bool, String> {
    let Candidate::Object { object } = candidate else {
        return Ok(false);
    };
    Ok(txn.target_measure(test, source.into(), 1, &[*object])? != 0)
}

/// CR 601.2e: the target must qualify when the proposal becomes legal.
/// A later retargeting or a change at resolution does not revisit timing.
pub(super) fn timing_stands(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    if !entry.cast.as_ref().is_some_and(|cast| cast.target_timing) || entry.payment.lock.is_some() {
        return Ok(true);
    }
    let Some(test) = timing_test(txn.stack_definition(entry)?) else {
        return Ok(false);
    };
    if !txn.targets_announced(entry)? {
        return Ok(true);
    }
    Ok(txn.target_measure(
        test,
        txn.current(entry.source_id()?)?.into(),
        1,
        &entry.targets.priced(txn),
    )? != 0)
}

/// CR 601.2e, 601.6, 800.4a: whether the spell being announced is still one
/// its caster may cast, read again as a player leaves.
pub(super) fn still_castable(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    let source = entry.source_id()?;
    let live = txn.current(source)?;
    // CR 611.3a: the spell's values on the stack.
    let values = match read_as_aura(txn, entry, live)? && !attachments::bestowed(txn, live) {
        true => std::borrow::Cow::Owned(aura_values(txn, entry)?),
        false => txn.color_layer(source)?,
    };
    let from = (entry.cast.as_ref()).ok_or("missing cast facts")?.from;
    Ok(txn.validate_cast_permission(entry.controller).is_ok()
        // CR 601.2e: a permission still held, until the total cost is locked.
        && (entry.permission().is_none() || txn.valid_stack_play_permission(entry)?)
        && !txn.cast_prohibited((entry.controller, from), &txn.object_names(live)?, &values)?
        && play_window::allows_cast(txn, entry.controller, &values, txn.stack_definition(entry)?)?
        && timing_stands(txn, entry)? && gifts_stand(txn, entry)?)
}

/// CR 601.2e, 611.3a: whether the permanents that gave the spell its options
/// still do; once the total cost is locked it no longer matters.
fn gifts_stand(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    let mut given = (entry.declaration.chosen().iter())
        .filter(|row| matches!(row.option, OptionRef::Granted(_)))
        .peekable();
    if entry.payment.lock.is_some() || given.peek().is_none() {
        return Ok(true);
    }
    let Some(reads) = spell_gifts::SpellCast::of(txn, entry)? else {
        return Ok(true);
    };
    let definition = txn.stack_definition(entry)?;
    let now = spell_gifts::given_options(txn, &reads, definition, true)?;
    Ok(given.all(|row| {
        now.iter().any(|(option, cost)| {
            // One of several equal alternatives stands for them all.
            *option == row.option
                || cost.alternative()
                    && matches!(&row.option, OptionRef::Granted(given)
                        if given.option == **cost && !given.is_limited(txn))
        })
    }))
}
