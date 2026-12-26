//! CR 601.2, 602.2b, 707.10: what an invocation on the stack announced, what
//! it owes and paid, and the facts only a cast has. The announcement steps
//! and settlement are the only writers.
use super::*;

/// CR 601.2b, 702.33c-d: an option announced for a spell, and how often.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChosenOption {
    pub option: OptionRef,
    #[serde(default = "once", skip_serializing_if = "is_once")]
    pub times: u32,
    /// CR 601.2b: the objects of a cost whose price they set, picked with
    /// the option ([`CastOption::picks_early`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<EarlyPick>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EarlyPick {
    /// Private to the caster until they are paid; ascending.
    pub(super) objects: Vec<ObjectId>,
    /// CR 601.2f: what they take off the generic mana.
    #[serde(default, skip_serializing_if = "Quantity::is_zero")]
    pub(super) less: Quantity,
}

fn once() -> u32 {
    1
}

fn is_once(times: &u32) -> bool {
    *times == 1
}

/// The option a chosen row or a base price names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionRef {
    /// One the cast face prints.
    Printed(CastOptionKey),
    /// One the cast face prints that names an opponent, and whom it named.
    Choosing {
        key: CastOptionKey,
        opponent: PlayerId,
    },
    /// One a permanent gave the spell (CR 113.10).
    Granted(Box<spell_gifts::GivenOption>),
}

impl OptionRef {
    /// The option itself, of the spell whose `definition` this is.
    pub(super) fn resolve<'d>(&'d self, definition: &'d Definition) -> Option<&'d CastOption> {
        match self {
            Self::Printed(key) | Self::Choosing { key, .. } => definition.cast_option(*key),
            Self::Granted(given) => Some(&given.option),
        }
    }

    /// The option with the one cost this names.
    pub(super) fn priced<'d>(
        &'d self,
        definition: &'d Definition,
    ) -> Option<std::borrow::Cow<'d, CastOption>> {
        match self {
            Self::Printed(key) => definition.priced_option(*key),
            _ => self.resolve(definition).map(std::borrow::Cow::Borrowed),
        }
    }

    /// Whether it is one cost of a required choice.
    pub(super) fn one_of(&self) -> bool {
        self.key().is_some_and(CastOptionKey::one_of)
    }

    pub(super) fn is(&self, key: CastOptionKey) -> bool {
        self.key() == Some(key)
    }

    pub(super) fn key(&self) -> Option<CastOptionKey> {
        match self {
            Self::Printed(key) | Self::Choosing { key, .. } => Some(*key),
            Self::Granted(_) => None,
        }
    }

    /// Whether both are the same option, whomever each names.
    pub(super) fn same(&self, other: &Self) -> bool {
        self == other || self.key().is_some() && self.key() == other.key()
    }

    /// CR 702.174a: the opponent the caster chose with it.
    pub fn opponent(&self) -> Option<PlayerId> {
        match self {
            Self::Choosing { opponent, .. } => Some(*opponent),
            Self::Printed(_) | Self::Granted(_) => None,
        }
    }

    /// The gift, if a permanent gave it.
    pub(super) fn given(&self) -> Option<&spell_gifts::GivenOption> {
        match self {
            Self::Printed(_) | Self::Choosing { .. } => None,
            Self::Granted(given) => Some(given),
        }
    }

    /// Whether it is one of the options a card's own condition names.
    pub(super) fn is_any(&self, keys: &[CastOptionKey]) -> bool {
        self.key().is_some_and(|key| keys.contains(&key))
    }
}

impl ChosenOption {
    /// One row for each option of `announced`, in the order first named.
    pub(super) fn rows(announced: impl IntoIterator<Item = OptionRef>) -> Vec<Self> {
        let mut rows: Vec<Self> = vec![];
        for option in announced {
            match rows.iter_mut().find(|row| row.option == option) {
                Some(row) => row.times += 1,
                None => rows.push(Self::once(option)),
            }
        }
        rows
    }

    pub(super) fn printed(key: CastOptionKey) -> Self {
        Self::once(OptionRef::Printed(key))
    }

    pub(super) fn once(option: OptionRef) -> Self {
        Self {
            option,
            times: 1,
            picked: None,
        }
    }

    /// The choice alone, as a copy or the history of the game keeps it.
    pub(super) fn without_picks(&self) -> Self {
        Self {
            picked: None,
            ..self.clone()
        }
    }
}

/// CR 601.2b-d, 707.10: what the controller announced and what they paid
/// with. A copy of the spell or ability keeps all of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Declaration {
    /// Private program key. Repeat declarations use an ordinal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modes: Option<u8>,
    /// CR 601.2c, 700.2e: the player the controller has choose the next
    /// targets or the modes, until they are chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) named: Option<PlayerId>,
    /// CR 700.2e: the opponent who chose the modes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode_chooser: Option<PlayerId>,
    /// The options announced; none until the question is answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<ChosenOption>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<Quantity>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hybrid: Vec<HybridPayment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) counter_removal: Option<CounterRemoval>,
    /// CR 601.2h: the chosen objects the cost was paid with.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) paid: Vec<chosen_cost::PaidObject>,
    /// CR 702.51c: the creatures that convoked this spell, in payment order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) convoked_by: Vec<PaidPermanent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) bound: Option<Box<publish::StackBound>>,
}

/// CR 601.2b/h, 602.2b: the activation binds its count before targets and
/// retains the positive payment's actual source before-fact at settlement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CounterRemoval {
    pub count: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid: Option<ObjectBefore>,
}

impl Declaration {
    /// CR 601.2b: `options`, one entry for each payment, with an X and the
    /// symbols' payments, before anything else is announced.
    pub fn announcing(
        options: impl IntoIterator<Item = OptionRef>,
        x: Option<&Quantity>,
        hybrid: &[HybridPayment],
    ) -> Self {
        Self {
            options: Some(ChosenOption::rows(options)),
            x: x.cloned(),
            hybrid: hybrid.to_vec(),
            ..Self::default()
        }
    }

    /// The options announced so far.
    pub fn chosen(&self) -> &[ChosenOption] {
        self.options.as_deref().unwrap_or_default()
    }

    pub(super) fn chose(&self, key: CastOptionKey) -> bool {
        self.chosen().iter().any(|row| row.option.is(key))
    }

    /// CR 107.4e-f: the hybrid payments, once they are announced.
    pub(super) fn hybrid_choice(&self) -> Option<&[HybridPayment]> {
        (!self.hybrid.is_empty()).then_some(self.hybrid.as_slice())
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// CR 601.2f-h, 602.2b: what an invocation owes and what paid it. A copy is
/// never paid for (CR 707.10).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<costs::CostLock>,
    pub total: ManaCost,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid: Option<ManaCost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) receipt: Option<Box<StackPaymentReceipt>>,
}

impl Payment {
    /// `total` announced and not yet locked or paid.
    pub(super) fn owed(total: ManaCost) -> Self {
        Self {
            lock: None,
            total,
            paid: None,
            receipt: None,
        }
    }

    /// An ability that costs nothing, as it is created.
    pub(super) fn nothing_owed() -> Self {
        Self {
            paid: Some(zero_mana_cost()),
            ..Self::owed(zero_mana_cost())
        }
    }
}

/// CR 601.2a-b: what only a cast has. A copy was not cast (CR 707.10).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CastFacts {
    /// CR 601.2i: the answers after payment. Copies have no cast facts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) as_cast: Vec<bool>,
    pub from: Zone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) permission: Option<casting::PlayPermissionId>,
    /// CR 400.7h: what that permission says follows, kept for when the
    /// permission is gone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) then: Vec<mtg_contracts::kir::Then>,
    #[serde(default, skip_serializing_if = "BasePrice::is_printed")]
    pub base: BasePrice,
    /// CR 601.2b: the printed condition of its alternative cost, read once
    /// as the cast began; later reads use this record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) option_condition: Option<ConditionEvidence>,
    /// CR 601.2b: the objects picked early for the option that opened its
    /// zone; none may be one of its answers (CR 702.180a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) picked: Option<EarlyPick>,
    /// CR 601.3b: it was begun at a time only its option with a timing of its
    /// own allows, so it must announce that one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) late: bool,
    /// CR 601.3b: this announcement depends on a qualifying target.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) target_timing: bool,
    /// CR 601.3e, 702.103d: only the spell its card is could be cast then, so
    /// no option makes it another.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) as_printed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mana_uncounterable: bool,
    /// CR 106.6, 106.6a: the entry-counter riders of the mana that paid
    /// for this cast spell, read as its permanent enters (CR 614.12).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mana_entry_counters: Vec<ManaEntryCounters>,
}

/// CR 118.9a, 601.2b: the one price a cast pays before additional costs,
/// increases and reductions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BasePrice {
    #[default]
    Printed,
    /// An option that stands in place of the mana cost, of the card's `face`.
    Option { face: CardFace, option: OptionRef },
    /// CR 118.9: the price its permission states.
    Permission,
    /// CR 608.2g: the price the effect casting it states.
    Effect(PlayPrice),
    /// CR 702.37a, c.
    FaceDown,
}

impl BasePrice {
    fn is_printed(&self) -> bool {
        *self == Self::Printed
    }

    /// CR 107.3b, 118.9: whether it is the mana cost or repeats it, with its
    /// X and hybrid symbols.
    pub(super) fn is_mana_cost(
        &self,
        txn: &RulesTxn,
        permission: Option<&casting::PlayPermissionId>,
    ) -> bool {
        match self {
            Self::Printed => true,
            Self::Permission => permission
                .and_then(|id| txn.permission_cost(id))
                .is_some_and(PlayPrice::own_mana),
            Self::Effect(price) => price.own_mana(),
            Self::Option { .. } | Self::FaceDown => false,
        }
    }
}

impl CastFacts {
    pub(super) fn new(
        from: Zone,
        permission: Option<casting::PlayPermissionId>,
        base: BasePrice,
    ) -> Self {
        Self {
            from,
            permission,
            then: vec![],
            base,
            as_cast: vec![],
            option_condition: None,
            picked: None,
            late: false,
            target_timing: false,
            as_printed: false,
            mana_uncounterable: false,
            mana_entry_counters: vec![],
        }
    }
}

impl StackInstance {
    /// CR 601.2b-d: takes back what was announced after the options and modes.
    pub(super) fn unannounce_after_options(&mut self) {
        let declared = &mut self.declaration;
        declared.x = None;
        declared.hybrid.clear();
        self.targets.clear();
        self.target_triggers.clear();
    }

    pub(super) fn declares_nothing(declaration: &Declaration) -> bool {
        declaration.is_default()
    }

    pub(super) fn cast_facts(&self) -> Result<&CastFacts, String> {
        (self.cast.as_ref()).ok_or_else(|| "this invocation was not cast".into())
    }

    /// CR 601.2a: the zone this spell was cast from.
    pub fn cast_zone(&self) -> Option<Zone> {
        self.cast.as_ref().map(|cast| cast.from)
    }

    /// CR 608.2g: what the instruction casting this spell asks for it.
    pub(super) fn effect_price(&self) -> Option<&PlayPrice> {
        match &self.cast.as_ref()?.base {
            BasePrice::Effect(price) => Some(price),
            _ => None,
        }
    }

    pub(super) fn permission(&self) -> Option<&casting::PlayPermissionId> {
        self.cast.as_ref()?.permission.as_ref()
    }
}
