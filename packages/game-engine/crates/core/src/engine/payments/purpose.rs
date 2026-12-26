//! CR 106.6, 609.4b: what a payment is for. Its purpose says which mana may
//! pay it and what that mana may be spent as.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::{
    CastKeyword, KeywordAbility,
    kir::{HistoryZone, Rule, SpendAs},
    mana_spend::{PaidObject, PaidSpell, Paying, PayingFor, payable},
};

/// The purchase that owns one payment window, with the widest "as though"
/// that covers it.
#[derive(Clone)]
pub(in crate::engine) struct ManaUse {
    paying: Paying,
    spend: Option<SpendAs>,
    asks: SourceMarks,
}

/// The symbols of a cost that rules about mana look for.
#[derive(Clone, Copy, Default)]
pub(in crate::engine) struct CostMarks {
    pub x: bool,
    pub colorless: bool,
    /// What it asks of a mana's source.
    pub from: SourceMarks,
}

impl CostMarks {
    pub fn of(cost: &ManaCost) -> Self {
        Self {
            x: false,
            colorless: cost.colored.contains(&Color::C),
            from: cost.asks(),
        }
    }

    pub fn with_x(self, x: bool) -> Self {
        Self { x, ..self }
    }
}

impl ManaUse {
    /// `about`: the object `player` pays for.
    fn new(
        txn: &RulesTxn,
        player: PlayerId,
        about: Option<ObjectId>,
        what: PayingFor,
        marks: CostMarks,
    ) -> Result<Self, String> {
        let paying = Paying {
            what,
            x_cost: marks.x,
            colorless_cost: marks.colorless,
        };
        let spend = static_spend(txn, player, about, &paying)?;
        Ok(Self {
            paying,
            spend,
            asks: marks.from,
        })
    }

    /// CR 116.2, 508.1h, 509.1d, 608.2d: neither a spell nor an ability.
    pub fn other(txn: &RulesTxn, player: PlayerId, marks: CostMarks) -> Result<Self, String> {
        Self::new(txn, player, None, PayingFor::Other, marks)
    }

    /// CR 116.2b, 116.2h, 116.2m.
    pub fn special(
        txn: &RulesTxn,
        player: PlayerId,
        kind: face_down::SpecialActionKind,
        object: ObjectId,
        marks: CostMarks,
    ) -> Result<Self, String> {
        use face_down::SpecialActionKind as Kind;
        let what = match kind {
            Kind::TurnFaceUp { .. } => {
                let values = txn.derived_characteristics_with_sources(object, None)?;
                PayingFor::TurnFaceUp(paid_object(txn, player, txn.current(object)?, values).into())
            }
            Kind::ExileFromHand => PayingFor::Foretell,
            Kind::Unlock { .. } => PayingFor::UnlockDoor,
        };
        Self::new(txn, player, Some(object), what, marks)
    }

    /// An activation of `source`, or of what it was when it left.
    pub fn activation(
        txn: &RulesTxn,
        player: PlayerId,
        source: ObjectId,
        last: Option<&ObjectBefore>,
        keyword: Option<KeywordAbility>,
        marks: CostMarks,
    ) -> Result<Self, String> {
        let (object, battlefield) = match txn.current(source) {
            Ok(object) => {
                let values = txn.derived_characteristics_with_sources(source, None)?;
                (
                    Some(paid_object(txn, player, object, values)),
                    object.present_on_battlefield(),
                )
            }
            Err(_) => {
                let known = last.map(|last| {
                    let values = last.characteristics.clone();
                    paid_object(txn, player, &last.restored_object(), values)
                });
                (known, false)
            }
        };
        let what = PayingFor::Activation {
            source: object.map(Box::new),
            battlefield,
            keyword,
        };
        Self::new(txn, player, Some(source), what, marks)
    }

    /// The spell or ability being put on the stack.
    pub fn announced(txn: &RulesTxn, entry: &StackInstance) -> Result<Self, String> {
        let source = entry.source_id()?;
        let owed = &entry.payment.total;
        if !entry.kind.is_spell() {
            let activated = txn.entry_activated(entry)?;
            let marks = CostMarks::of(owed).with_x(activated.cost().xs() > 0);
            let last = entry.source_facts.as_ref();
            let keyword = activated.keyword;
            return Self::activation(txn, entry.controller, source, last, keyword, marks);
        }
        let definition = txn.stack_definition(entry)?;
        let paid = history_query::paid_options(txn, entry);
        let options: Vec<_> = (paid.iter())
            .filter_map(|row| row.option.resolve(definition))
            .collect();
        let mut paid: Vec<_> = options.iter().filter_map(|option| option.keyword).collect();
        paid.extend(route_keyword(txn, source, entry)?);
        if *owed == zero_mana_cost() {
            // CR 601.2b: until the total is locked, more may be announced.
            let open = txn.optional_cost_declarations(entry)?;
            paid.extend(open.iter().filter_map(|(_, option)| option.keyword));
        }
        let values = txn.derived_characteristics_with_sources(source, None)?;
        let mut object = paid_object(txn, entry.controller, txn.current(source)?, values);
        let x = entry.declaration.x.as_ref();
        if x.is_some() || object.values.mana_cost_x == 0 {
            object.mana_value = Some(object.values.stack_mana_value(x));
        }
        let from = cast_zone(entry.cast_facts()?.from, entry.controller);
        let marks = CostMarks::of(match *owed == zero_mana_cost() {
            true => &definition.characteristics.mana_cost,
            false => owed,
        })
        .with_x(
            costs::entry_symbols(txn, entry)?.x > 0
                || definition.required_mana_x()
                || options.iter().any(|option| option.cost().xs() > 0),
        );
        let spell = paid_spell(object, from, definition, paid);
        let mut use_on = Self::new(
            txn,
            entry.controller,
            Some(source),
            PayingFor::Spell(spell),
            marks,
        )?;
        use_on.spend = use_on.spend.max(txn.permission_spend(entry.permission()));
        Ok(use_on)
    }

    /// A cast on offer, which may still pay any option its card has.
    pub fn proposed(
        txn: &RulesTxn,
        cast: &casting::SpellAnnouncement,
        object: &Object,
        definition: &Definition,
    ) -> Result<Self, String> {
        let (player, printed) = (cast.player, &definition.characteristics);
        let face = (cast.face, cast.face_down);
        let values = casting::proposal_values(txn, object, face.0, face.1, player, printed)?;
        let mut paid_for = paid_object(txn, player, object, values.into_owned());
        paid_for.controlled = true;
        paid_for.face_down = cast.face_down;
        let mut paid: Vec<_> = (definition.cast_options.iter())
            .filter_map(|option| option.keyword)
            .collect();
        paid.extend(casting::cast_offer_route(txn, cast)?.keyword);
        let from = cast_zone(cast.cast_from, player);
        let x =
            definition.announces_x() || definition.cast_options.iter().any(|o| o.cost().xs() > 0);
        let marks = CostMarks::of(&printed.mana_cost).with_x(x);
        let spell = paid_spell(paid_for, from, definition, paid);
        let about = Some(cast.source());
        let mut use_on = Self::new(txn, player, about, PayingFor::Spell(spell), marks)?;
        use_on.spend = (use_on.spend).max(txn.permission_spend(cast.play_permission.as_ref()));
        Ok(use_on)
    }

    pub fn permits(&self, rule: &mtg_contracts::ManaUnitRule) -> bool {
        rule.permits(&self.paying)
    }

    pub fn spend(&self) -> Option<SpendAs> {
        self.spend
    }

    /// The marks of a mana's source that its cost asks for.
    pub fn asks(&self) -> SourceMarks {
        self.asks
    }

    /// CR 609.4b, 118.14: `cost` as the mana of this payment may pay it.
    pub fn due(&self, cost: &ManaCost) -> ManaCost {
        payable(cost, self.spend)
    }

    pub fn spell(&self) -> Option<&PaidObject> {
        match &self.paying.what {
            PayingFor::Spell(spell) => Some(&spell.object),
            _ => None,
        }
    }
}

fn paid_object(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    values: Characteristics,
) -> PaidObject {
    PaidObject {
        mana_value: (values.mana_cost_x == 0).then(|| values.printed_mana_value()),
        own: txn.card_owner(object.id.card) == Some(player),
        controlled: object.controller == player,
        commander: txn.state.rules.commanders.owner(object.id.card) == Some(player),
        face_down: object.face_down.is_some(),
        values,
    }
}

fn paid_spell(
    object: PaidObject,
    from: Option<HistoryZone>,
    definition: &Definition,
    paid: Vec<CastKeyword>,
) -> Box<PaidSpell> {
    // CR 702.34a: a granted flashback is one the spell has as it is cast.
    let printed = definition.cast_options.iter().filter_map(|o| o.keyword);
    Box::new(PaidSpell {
        has: paid.iter().copied().chain(printed).collect(),
        object,
        from,
        paid,
    })
}

/// CR 702.34a: a permission that exiles the spell is flashback.
fn route_keyword(
    txn: &RulesTxn,
    source: ObjectId,
    entry: &StackInstance,
) -> Result<Option<CastKeyword>, String> {
    if let Some(cost) = (entry.permission()).and_then(|id| txn.permission_cost(id)) {
        return Ok(cost.keyword);
    }
    let from = entry.cast_facts()?.from;
    Ok(costs::opened_or_transformed(txn, source, from, None)?
        .and_then(|(_, (_, option))| option.keyword))
}

fn cast_zone(from: Zone, caster: PlayerId) -> Option<HistoryZone> {
    Some(match from {
        Zone::Hand { .. } => HistoryZone::Hand,
        Zone::Graveyard { owner } if owner == caster => HistoryZone::OwnGraveyard,
        Zone::Graveyard { .. } => HistoryZone::Graveyard,
        Zone::Exile => HistoryZone::Exile,
        Zone::Command { .. } => HistoryZone::Command,
        _ => return None,
    })
}

/// CR 609.4b, 611.3a: the widest way a static ability lets `player` spend
/// mana on this.
fn static_spend(
    txn: &RulesTxn,
    player: PlayerId,
    about: Option<ObjectId>,
    paying: &Paying,
) -> Result<Option<SpendAs>, String> {
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.spend_as {
        return Ok(None);
    }
    let rules = txn.static_rules(None, |rule| matches!(rule, Rule::SpendMana { .. }))?;
    Ok((rules.into_iter())
        .filter_map(|held| match held.rule {
            Rule::SpendMana {
                player: who,
                on,
                spend,
            } => {
                let own = about.is_some() && about == held.maker.id();
                let covers = on.is_empty() || on.iter().any(|purchase| purchase.is(paying, own));
                (covers && txn.static_player(who, txn.seats(held.maker), player)).then_some(*spend)
            }
            _ => None,
        })
        .max())
}
