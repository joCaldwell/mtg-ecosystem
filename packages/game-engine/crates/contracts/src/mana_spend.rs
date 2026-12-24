//! CR 106.6: the production rule remains with a mana unit until spent or lost.
//! Purchase predicates cover spells, activated abilities and special actions
//! (CR 116.2, 601.2h, 602.2b); static "as though" rules name the same
//! purchases (CR 609.4b). They share the KIR characteristic
//! atoms and linked creature-type choice (CR 205, 607.2d). A spend effect
//! can prohibit countering the paid spell (CR 101.2, 701.6), or carry the
//! delayed trigger its mana ability created (CR 106.6, 603.7a, 603.7e), or
//! make the permanent the paid spell becomes enter with additional counters
//! (CR 106.6, 614.1c).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::kir::{
    Amount, Atom, Cmp, CounterKind, CreatureType, HistoryQuery, HistoryZone, PlayerExpr, Pred, Ref,
    SpendAs,
};
use std::collections::BTreeMap;

/// CR 106.6: a purchase needs one row of `permit`, unless there is none, and
/// no row of `forbid`. A spend effect applies to the paid spell only when
/// this exact unit pays part of its cost.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaUnitRule {
    /// "Spend this mana only to ..."; empty for anything.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permit: Vec<ManaPurchase>,
    /// "This mana can't be spent to ..."
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forbid: Vec<ManaPurchase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_spend: Option<ManaSpendEffect>,
}

/// CR 106.6, 601.2h, 602.2b: a kind of purchase that a rule about spending
/// mana names.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "purchase", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaPurchase {
    Spell {
        filter: Pred,
        /// CR 601.2a: where its cast began.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<HistoryZone>,
        /// "A spell with [keyword]": an option its card has.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        has: Option<CastKeyword>,
        /// "A kicked spell", "a [keyword] cost": an option this cast pays.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paid: Option<CastKeyword>,
    },
    Activation {
        source: Pred,
        battlefield: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyword: Option<KeywordAbility>,
    },
    /// CR 116.2b: turning such a permanent face up.
    TurnFaceUp { permanent: Pred },
    /// CR 116.2h: foretelling a card.
    Foretell {},
    /// CR 116.2m: unlocking a door.
    UnlockDoor {},
    /// CR 107.3, 107.4c: any cost with this symbol in it, whatever it pays
    /// for.
    CostContains { symbol: CostMark },
}

/// The symbols a rule about spending mana looks for in a cost.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CostMark {
    X,
    Colorless,
}

impl ManaPurchase {
    /// Casting a spell that matches, by any route.
    pub fn spell(filter: Pred) -> Self {
        Self::Spell {
            filter,
            from: None,
            has: None,
            paid: None,
        }
    }

    /// Activating any ability of such a source.
    pub fn activation(source: Pred, battlefield: bool) -> Self {
        Self::Activation {
            source,
            battlefield,
            keyword: None,
        }
    }

    /// The one order and form of a list of purchases.
    pub fn sorted(mut purchases: Vec<Self>) -> Vec<Self> {
        (purchases.iter_mut().filter_map(Self::filter_mut)).for_each(normalize);
        purchases.sort_unstable();
        purchases.dedup();
        purchases
    }

    fn filter(&self) -> Option<&Pred> {
        match self {
            Self::Spell { filter: pred, .. }
            | Self::Activation { source: pred, .. }
            | Self::TurnFaceUp { permanent: pred } => Some(pred),
            Self::Foretell {} | Self::UnlockDoor {} | Self::CostContains { .. } => None,
        }
    }

    fn filter_mut(&mut self) -> Option<&mut Pred> {
        match self {
            Self::Spell { filter: pred, .. }
            | Self::Activation { source: pred, .. }
            | Self::TurnFaceUp { permanent: pred } => Some(pred),
            Self::Foretell {} | Self::UnlockDoor {} | Self::CostContains { .. } => None,
        }
    }

    /// Whether `paying` is such a purchase. `own`: what it is for is the
    /// object whose rule asks.
    pub fn is(&self, paying: &Paying, own: bool) -> bool {
        match (self, &paying.what) {
            (Self::CostContains { symbol }, _) => match symbol {
                CostMark::X => paying.x_cost,
                CostMark::Colorless => paying.colorless_cost,
            },
            (
                Self::Spell {
                    filter,
                    from,
                    has,
                    paid,
                },
                PayingFor::Spell(spell),
            ) => {
                let begun = |zone: HistoryZone| {
                    Some(zone) == spell.from
                        || zone == HistoryZone::Graveyard
                            && spell.from == Some(HistoryZone::OwnGraveyard)
                };
                from.is_none_or(begun)
                    && has.is_none_or(|keyword| spell.has.contains(&keyword))
                    && paid.is_none_or(|keyword| spell.paid.contains(&keyword))
                    && matches(filter, &spell.object, own)
            }
            (
                Self::Activation {
                    source,
                    battlefield,
                    keyword,
                },
                PayingFor::Activation {
                    source: object,
                    battlefield: present,
                    keyword: named,
                },
            ) => {
                (!battlefield || *present)
                    && keyword.is_none_or(|keyword| *named == Some(keyword))
                    && (source.is_empty()
                        || (object.as_ref()).is_some_and(|object| matches(source, object, own)))
            }
            (Self::TurnFaceUp { permanent }, PayingFor::TurnFaceUp(object)) => {
                matches(permanent, object, own)
            }
            (Self::Foretell {}, PayingFor::Foretell)
            | (Self::UnlockDoor {}, PayingFor::UnlockDoor) => true,
            _ => false,
        }
    }
}

/// CR 601.2h, 602.2b, 608.2d: one payment, as a rule about mana reads it.
#[derive(Clone, Debug)]
pub struct Paying {
    pub what: PayingFor,
    pub x_cost: bool,
    pub colorless_cost: bool,
}

#[derive(Clone, Debug)]
pub enum PayingFor {
    Spell(Box<PaidSpell>),
    Activation {
        source: Option<Box<PaidObject>>,
        battlefield: bool,
        keyword: Option<KeywordAbility>,
    },
    TurnFaceUp(Box<PaidObject>),
    Foretell,
    UnlockDoor,
    /// A payment as something resolves, or to attack or block.
    Other,
}

#[derive(Clone, Debug)]
pub struct PaidSpell {
    pub object: PaidObject,
    /// The caster's own graveyard is [`HistoryZone::OwnGraveyard`].
    pub from: Option<HistoryZone>,
    pub has: Vec<CastKeyword>,
    /// Those announced and, before the announcement ends, those it still may.
    pub paid: Vec<CastKeyword>,
}

/// The object a payment is about; "you" is the payer.
#[derive(Clone, Debug)]
pub struct PaidObject {
    pub values: Characteristics,
    /// None while an X in its mana cost is still to be announced.
    pub mana_value: Option<Quantity>,
    pub own: bool,
    pub controlled: bool,
    /// CR 903.3d: it is a commander its payer owns.
    pub commander: bool,
    pub face_down: bool,
}

/// CR 106.6, 101.2: an effect on the spell the unit was spent to cast.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "effect", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaSpendEffect {
    CannotBeCountered {
        spell: Pred,
    },
    /// CR 106.6, 603.7a: the one-unit mana ability created a delayed
    /// triggered ability, "when that mana is spent …". `ability` indexes the
    /// producing face's triggered abilities; that ability's
    /// [`crate::kir::EventPattern::ManaSpent`] states the purchase. `origin` is the
    /// producing object, bound as the mana is added: the trigger's source
    /// (CR 603.7e).
    Trigger {
        ability: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<ManaOrigin>,
    },
    /// CR 106.6, 614.1c, 614.12: the permanent the paid spell becomes enters
    /// with `amount` additional counters of `kind`, once per unit spent
    /// (CR 106.6a). `amount` stays unevaluated until that permanent enters
    /// and is read with it as Source; see [`ManaUnitRule::entry_amount`].
    /// `spell` alone may name "your commander" (`CommanderOf`, CR 903.3d),
    /// tested on the spell's card.
    EntryCounters {
        spell: Pred,
        kind: CounterKind,
        amount: Amount,
    },
}

/// CR 603.7e: the object whose mana ability produced a unit.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct ManaOrigin {
    pub card: u32,
    pub incarnation: u32,
    #[serde(default, skip_serializing_if = "CardFace::is_front")]
    pub face: CardFace,
}

impl ManaUnitRule {
    pub fn new(permit: Vec<ManaPurchase>, on_spend: Option<ManaSpendEffect>) -> Self {
        Self {
            permit,
            forbid: vec![],
            on_spend,
        }
        .normal()
    }

    pub fn forbidding(forbid: Vec<ManaPurchase>, on_spend: Option<ManaSpendEffect>) -> Self {
        Self {
            permit: vec![],
            forbid,
            on_spend,
        }
        .normal()
    }

    fn normal(mut self) -> Self {
        self.permit = ManaPurchase::sorted(self.permit);
        self.forbid = ManaPurchase::sorted(self.forbid);
        if let Some(spell) = self.on_spend.as_mut().and_then(ManaSpendEffect::spell_mut) {
            normalize(spell);
        }
        self
    }

    pub fn valid_production(&self) -> bool {
        self.valid(true)
    }

    pub fn valid_bucket(&self) -> bool {
        self.valid(false)
    }

    fn valid(&self, linked: bool) -> bool {
        // A compiled rule names no producer; a pooled unit names its own.
        let origin = match &self.on_spend {
            Some(ManaSpendEffect::Trigger { origin, .. }) => origin.is_some() != linked,
            _ => true,
        };
        let entry = match &self.on_spend {
            Some(ManaSpendEffect::EntryCounters { amount, .. }) => Self::entry_amount(amount),
            _ => true,
        };
        let sorted = |purchases: &[ManaPurchase]| purchases.windows(2).all(|p| p[0] < p[1]);
        origin
            && entry
            && !(self.unlimited() && self.on_spend.is_none())
            && sorted(&self.permit)
            && sorted(&self.forbid)
            && self.predicates().all(|pred| {
                valid_predicate(
                    pred,
                    PredicateUse {
                        linked,
                        ..PredicateUse::default()
                    },
                )
            })
    }

    /// CR 106.6, 903.8: the amounts an entry-counter rider carries: a fixed
    /// positive count, or how many times the entering permanent's card has
    /// been cast from the command zone this game.
    pub fn entry_amount(amount: &Amount) -> bool {
        match amount {
            Amount::Fixed { value } => *value > Quantity::zero(),
            Amount::History { query } => **query == HistoryQuery::source_command_casts(),
            _ => false,
        }
    }

    /// CR 106.6, 106.6a, 903.3d: the counters this unit adds to the spell it
    /// pays for.
    pub fn entry_counters(&self, spell: &PaidObject) -> Option<(&CounterKind, &Amount)> {
        match &self.on_spend {
            Some(ManaSpendEffect::EntryCounters {
                spell: filter,
                kind,
                amount,
            }) if matches(filter, spell, false) => Some((kind, amount)),
            _ => None,
        }
    }

    fn predicates(&self) -> impl Iterator<Item = &Pred> {
        (self.permit.iter().chain(&self.forbid))
            .filter_map(ManaPurchase::filter)
            .chain(self.on_spend.iter().filter_map(ManaSpendEffect::spell))
    }

    fn predicates_mut(&mut self) -> impl Iterator<Item = &mut Pred> {
        (self.permit.iter_mut().chain(&mut self.forbid))
            .filter_map(ManaPurchase::filter_mut)
            .chain((self.on_spend.iter_mut()).filter_map(ManaSpendEffect::spell_mut))
    }

    pub fn reads_creature_type_choice(&self) -> bool {
        self.predicates().any(reads_choice)
    }

    /// CR 607.2d, 106.6: the producing source's choice travels with the mana.
    pub fn bind_creature_type(mut self, kind: Option<CreatureType>) -> Self {
        if !self.reads_creature_type_choice() {
            return self;
        }
        (self.predicates_mut()).for_each(|pred| bind_choice(pred, kind));
        self.normal()
    }

    /// CR 603.7e: the unit's delayed trigger names the object that added it.
    pub fn bind_origin(mut self, producer: ManaOrigin) -> Self {
        if let Some(ManaSpendEffect::Trigger { origin, .. }) = &mut self.on_spend {
            *origin = Some(producer);
        }
        self
    }

    /// CR 603.7a: the delayed trigger each spent unit of this rule carries.
    pub fn spend_trigger(&self) -> Option<(u32, ManaOrigin)> {
        match &self.on_spend {
            Some(ManaSpendEffect::Trigger {
                ability,
                origin: Some(origin),
            }) => Some((*ability, *origin)),
            _ => None,
        }
    }

    /// Whether the mana may be spent on anything at all.
    pub fn unlimited(&self) -> bool {
        self.permit.is_empty() && self.forbid.is_empty()
    }

    pub fn permits(&self, paying: &Paying) -> bool {
        let any = |rows: &[ManaPurchase]| rows.iter().any(|row| row.is(paying, false));
        (self.permit.is_empty() || any(&self.permit)) && !any(&self.forbid)
    }

    pub fn prevents_countering(&self, spell: &PaidObject) -> bool {
        matches!(&self.on_spend,
            Some(ManaSpendEffect::CannotBeCountered { spell: filter })
                if matches(filter, spell, false))
    }
}

impl ManaSpendEffect {
    fn spell(&self) -> Option<&Pred> {
        match self {
            Self::CannotBeCountered { spell } | Self::EntryCounters { spell, .. } => Some(spell),
            Self::Trigger { .. } => None,
        }
    }

    fn spell_mut(&mut self) -> Option<&mut Pred> {
        match self {
            Self::CannotBeCountered { spell } | Self::EntryCounters { spell, .. } => Some(spell),
            Self::Trigger { .. } => None,
        }
    }
}

/// CR 609.4b: whether a static ability can name these purchases.
pub fn valid_static_purchases(purchases: &[ManaPurchase]) -> bool {
    let site = PredicateUse {
        source: true,
        ..PredicateUse::default()
    };
    purchases.windows(2).all(|pair| pair[0] < pair[1])
        && (purchases.iter().filter_map(ManaPurchase::filter))
            .all(|pred| valid_predicate(pred, site))
}

/// The one reader of a purchase's filter; [`valid_predicate`] admits the
/// atoms it answers.
fn matches(pred: &Pred, object: &PaidObject, own: bool) -> bool {
    pred.0.iter().all(|atom| match atom {
        Atom::AnyOf { alternatives } => alternatives.iter().any(|pred| matches(pred, object, own)),
        Atom::CommanderOf { player } => player.is_you() && object.commander,
        Atom::OwnedBy { player } => object.own == player.is_you(),
        Atom::ControlledBy { player } => object.controlled == player.is_you(),
        Atom::FaceDown => object.face_down,
        Atom::Is {
            object: Ref::Source,
        } => own,
        Atom::ManaValue {
            cmp,
            value: Amount::Fixed { value },
        } => (object.mana_value.as_ref()).is_none_or(|have| match cmp {
            Cmp::AtLeast => have >= value,
            Cmp::AtMost => have <= value,
            Cmp::Exactly => have == value,
        }),
        atom => atom.matches_characteristics(&object.values) == Some(true),
    })
}

fn normalize(pred: &mut Pred) {
    for atom in &mut pred.0 {
        match atom {
            Atom::AnyOf { alternatives } => {
                alternatives.iter_mut().for_each(normalize);
                alternatives.sort_unstable();
                alternatives.dedup();
            }
            Atom::AnyType { kinds } => {
                kinds.sort_unstable();
                kinds.dedup();
            }
            _ => (),
        }
    }
    pred.0.sort_unstable();
    pred.0.dedup();
}

#[derive(Clone, Copy, Default)]
struct PredicateUse {
    /// The producer's choice is still to be bound.
    linked: bool,
    /// A static ability asks, which has a source.
    source: bool,
}

fn valid_predicate(pred: &Pred, site: PredicateUse) -> bool {
    let whose = |player: &PlayerExpr| {
        player.is_you() || player.is_opponents_of_you() || player.is_each_other_than_you()
    };
    pred.0.windows(2).all(|pair| pair[0] < pair[1])
        && pred.0.iter().all(|atom| match atom {
            Atom::AnyOf { alternatives } => {
                (!(site.linked || site.source) || !alternatives.is_empty())
                    && alternatives.windows(2).all(|pair| pair[0] < pair[1])
                    && alternatives.iter().all(|pred| valid_predicate(pred, site))
            }
            Atom::AnyType { kinds } => {
                !kinds.is_empty() && kinds.windows(2).all(|pair| pair[0] < pair[1])
            }
            Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
            Atom::Color { color } | Atom::NotColor { color } => *color != Color::C,
            Atom::Type { .. }
            | Atom::NotType { .. }
            | Atom::Legendary
            | Atom::NotLegendary
            | Atom::Basic
            | Atom::NotBasic
            | Atom::FaceDown
            | Atom::Snow
            | Atom::ManaCostX {} => true,
            Atom::ManaValue {
                value: Amount::Fixed { value },
                ..
            } => !value.is_negative(),
            Atom::SourceChosenCreatureType {} => site.linked,
            Atom::CommanderOf { player } => player.is_you(),
            Atom::OwnedBy { player } | Atom::ControlledBy { player } => whose(player),
            Atom::Is {
                object: Ref::Source,
            } => site.source,
            _ => false,
        })
}

fn reads_choice(pred: &Pred) -> bool {
    pred.0.iter().any(|atom| match atom {
        Atom::SourceChosenCreatureType {} => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(reads_choice),
        _ => false,
    })
}

fn bind_choice(pred: &mut Pred, kind: Option<CreatureType>) {
    for atom in &mut pred.0 {
        match atom {
            Atom::SourceChosenCreatureType {} => {
                *atom = match kind {
                    Some(kind) => Atom::Subtype {
                        subtype: kind.name().to_owned(),
                    },
                    None => Atom::AnyOf {
                        alternatives: vec![],
                    },
                };
            }
            Atom::AnyOf { alternatives } => {
                alternatives
                    .iter_mut()
                    .for_each(|pred| bind_choice(pred, kind));
            }
            _ => (),
        }
    }
}

/// CR 609.4b, 118.14: the cost as a pool pays it when mana is spent "as
/// though" of another kind: the symbols any mana now pays become generic.
/// The cost itself keeps its symbols, and spent mana its color.
pub fn payable(cost: &ManaCost, spend: Option<SpendAs>) -> ManaCost {
    let mut due = cost.clone();
    if let Some(spend) = spend {
        due.colored
            .retain(|color| *color == Color::C && spend == SpendAs::AnyColor);
        due.generic
            .add(&((cost.colored.len() - due.colored.len()) as i64).into());
        // What its source was is no type or color.
        for mut part in std::mem::take(&mut due.parts) {
            if spend == SpendAs::AnyType || !part.by.colors.contains(Color::C) {
                part.by.colors = ManaTypes::default();
            }
            if part.by.is_any() {
                due.generic.add(&part.amount);
            } else {
                due.add_part(part);
            }
        }
    }
    due
}

/// Some mana of one color that a payment may spend, and what its source was.
#[derive(Clone, Debug)]
pub struct Fund {
    pub color: Color,
    pub from: SourceMarks,
    pub amount: Quantity,
}

impl Fund {
    pub fn pays(&self, by: &ManaTest) -> bool {
        by.admits_from(self.color, self.from)
    }
}

/// `cost` once `funds` paid what they can of its parts, and by color the mana
/// that leaves. A part still in it can't be paid.
pub fn past_parts(
    mut cost: ManaCost,
    funds: impl IntoIterator<Item = Fund>,
) -> (ManaCost, BTreeMap<Color, Quantity>) {
    let mut funds: Vec<_> = funds.into_iter().collect();
    if !cost.parts.is_empty() {
        pay_parts(&mut cost, &mut funds);
    }
    let mut left = BTreeMap::<Color, Quantity>::new();
    for fund in funds {
        left.entry(fund.color).or_default().add(&fund.amount);
    }
    (cost, left)
}

/// CR 107.4h, 601.2h: takes from `funds` what they pay of the parts of `cost`,
/// and those off it; which part each fund, by its index, paid how much of. A
/// part with a color is paid first, and mana that a colored symbol needs last.
pub fn pay_parts(cost: &mut ManaCost, funds: &mut [Fund]) -> Vec<(ManaTest, usize, Quantity)> {
    let mut paid = vec![];
    let mut parts = std::mem::take(&mut cost.parts);
    parts.sort_by_key(|part| (part.by.colors.is_empty(), part.by.from.is_none()));
    for part in &mut parts {
        let mut order: Vec<_> = (0..funds.len())
            .filter(|at| funds[*at].pays(&part.by))
            .collect();
        order.sort_by_key(|at| {
            let color = funds[*at].color;
            PAYMENT_ORDER.iter().position(|own| *own == color)
        });
        for last in [false, true] {
            for &at in &order {
                let color = funds[at].color;
                let mut most = funds[at].amount.clone();
                if !last {
                    // More than the symbols of its color need.
                    let mut over = Quantity::zero();
                    for fund in funds.iter().filter(|fund| fund.color == color) {
                        over.add(&fund.amount);
                    }
                    let need = cost.colored.iter().filter(|c| **c == color).count();
                    over.subtract(&Quantity::from(need as i64));
                    most = most.min(over).max(Quantity::zero());
                }
                let taken = most.min(part.amount.clone());
                if taken.is_zero() {
                    continue;
                }
                part.amount.subtract(&taken);
                funds[at].amount.subtract(&taken);
                paid.push((part.by, at, taken));
            }
        }
    }
    parts.retain(|part| !part.amount.is_zero());
    cost.parts = parts;
    paid
}

/// CR 601.2g-h, 605.3a: the colored mana that the rest of a payment plan
/// still needs, worked out from the plan's end back to one of its costs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept(BTreeMap<Color, Quantity>);

impl Kept {
    /// Going back over a cost: its colored symbols are needed too.
    pub fn owe(&mut self, cost: &ManaCost) {
        for color in &cost.colored {
            self.0.entry(*color).or_default().add(&1.into());
        }
        for part in &cost.parts {
            if let [color] = Vec::from(part.by.colors)[..] {
                self.0.entry(color).or_default().add(&part.amount);
            }
        }
    }

    /// Going back over mana that is made: it is there without being kept.
    pub fn make(&mut self, color: Color, amount: &Quantity) {
        if let Some(kept) = self.0.get_mut(&color) {
            let amount = amount.clone().min(kept.clone());
            kept.subtract(&amount);
        }
    }

    /// Whether paying `spent` from `available` leaves less than is kept.
    pub fn touched_by(
        &self,
        spent: &BTreeMap<Color, Quantity>,
        available: &BTreeMap<Color, Quantity>,
    ) -> bool {
        spent.iter().any(|(color, spent)| {
            let mut need = self.0.get(color).cloned().unwrap_or_default();
            need.add(spent);
            available.get(color).is_none_or(|have| *have < need)
        })
    }
}

pub fn spend(
    cost: &ManaCost,
    available: &BTreeMap<Color, Quantity>,
) -> Option<BTreeMap<Color, Quantity>> {
    spend_keeping(cost, available, &Kept::default())
}

/// [`spend`], but generic takes the mana over `kept` before any of it.
pub fn spend_keeping(
    cost: &ManaCost,
    available: &BTreeMap<Color, Quantity>,
    kept: &Kept,
) -> Option<BTreeMap<Color, Quantity>> {
    let used = payment_keeping(cost, available, kept)?;
    Some(
        PAYMENT_ORDER
            .into_iter()
            .zip(used)
            .filter(|(_, n)| *n > Quantity::zero())
            .collect(),
    )
}

/// Generic is paid from colorless first, keeping colored mana for colored
/// costs later in the same window.
pub const PAYMENT_ORDER: [Color; 6] = [Color::C, Color::B, Color::G, Color::W, Color::U, Color::R];

pub fn payment(cost: &ManaCost, available: &BTreeMap<Color, Quantity>) -> Option<[Quantity; 6]> {
    payment_keeping(cost, available, &Kept::default())
}

fn payment_keeping(
    cost: &ManaCost,
    available: &BTreeMap<Color, Quantity>,
    kept: &Kept,
) -> Option<[Quantity; 6]> {
    // What pays a part is told by more than its color: see [`pay_parts`].
    if !cost.parts.is_empty() {
        return None;
    }
    let mut used: [Quantity; 6] = Default::default();
    let one = Quantity::from(1);
    for c in &cost.colored {
        let index = match c {
            Color::C => 0,
            Color::B => 1,
            Color::G => 2,
            Color::W => 3,
            Color::U => 4,
            Color::R => 5,
        };
        let n = &mut used[index];
        n.add(&one);
        if &*n > available.get(c)? {
            return None;
        }
    }
    let mut rest = cost.generic.clone();
    for keep in [Some(&kept.0), None] {
        for (c, already) in PAYMENT_ORDER.into_iter().zip(&mut used) {
            if rest == Quantity::zero() {
                break;
            }
            let Some(mut n) = available.get(&c).cloned() else {
                continue;
            };
            n.subtract(already);
            if let Some(keep) = keep.and_then(|keep| keep.get(&c)) {
                n.subtract(keep);
            }
            let n = n.min(rest.clone());
            if n > Quantity::zero() {
                rest.subtract(&n);
                already.add(&n);
            }
        }
    }
    (rest == Quantity::zero()).then_some(used)
}
