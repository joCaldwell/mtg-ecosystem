//! Intrinsic and continuous layer-6 granted keywords. CR 702.2/9/10/15/17/20, 120.3f, 510.2, 704.5h.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifelinkGain {
    pub source: ObjectId,
    pub player: PlayerId,
    pub amount: Quantity,
    pub previous: Quantity,
    pub current: Quantity,
}
pub enum KeywordSource<'a> {
    Current(ObjectId),
    Historical(&'a ObjectBefore),
}
impl From<ObjectId> for KeywordSource<'_> {
    fn from(o: ObjectId) -> Self {
        Self::Current(o)
    }
}
impl<'a> From<&'a ObjectBefore> for KeywordSource<'a> {
    fn from(o: &'a ObjectBefore) -> Self {
        Self::Historical(o)
    }
}
impl RulesTxn {
    /// Current checks include continuous grants (CR 613.1f); saved
    /// ObjectBefore keywords bind damage LKI to the exact source (702.15c/2e).
    #[inline]
    pub(crate) fn has_keyword<'a>(
        &self,
        object: impl Into<KeywordSource<'a>>,
        keyword: KeywordAbility,
    ) -> Result<bool, String> {
        has_keyword(self, object, keyword)
    }

    // CR 105.1/702.16b–h. Evaluate the source colors at their applicable boundary, including
    // instantiated token colors. C denotes colorless and is not a sixth color.
    #[inline]
    pub(crate) fn has_color(source: &Characteristics) -> bool {
        has_color(source)
    }

    #[inline]
    pub(super) fn printed_protection_from_everything(
        &self,
        object: ObjectId,
    ) -> Result<bool, String> {
        printed_protection_from_everything(self, object)
    }

    #[inline]
    pub(super) fn effective_protection_colors(
        &self,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = Color>, String> {
        effective_protection_colors(self, object)
    }

    #[inline]
    pub(crate) fn protected_from(
        &self,
        target: ObjectId,
        source: &Characteristics,
    ) -> Result<bool, String> {
        protected_from(self, target, source)
    }

    // CR 608.2b: when the exact ability source has left, use its LKI,
    // even if the same physical card has since returned.
    #[inline]
    pub(crate) fn targeting_characteristics<'a>(
        &'a self,
        entry: &'a StackInstance,
    ) -> Result<std::borrow::Cow<'a, Characteristics>, String> {
        targeting_characteristics(self, entry)
    }

    /// CR 608.2b, 702.134a: mentor compares layer-7 power. Other target
    /// restrictions need only the source's color layer for protection.
    #[inline]
    pub(super) fn targeting_source<'a>(
        &'a self,
        entry: &'a StackInstance,
        needs_power: bool,
    ) -> Result<std::borrow::Cow<'a, Characteristics>, String> {
        targeting_source(self, entry, needs_power)
    }

    #[inline]
    pub(crate) fn can_block(&self, blocker: ObjectId, attacker: ObjectId) -> Result<bool, String> {
        can_block(self, blocker, attacker)
    }

    // CR 702.13b, 702.28b, 702.31b, 702.36b, 702.118b: checked against the
    // current characteristics at the declaration (CR 509.1b); different
    // evasion abilities are cumulative.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    #[inline]
    fn evasion_prevents_block(
        &self,
        blocker: ObjectId,
        attacker: ObjectId,
        keywords: &[KeywordAbility],
    ) -> Result<bool, String> {
        evasion_prevents_block(self, blocker, attacker, keywords)
    }

    // CR 509.1b/702.14: each attack has its own defending player. Basic land
    // types are current subtypes, independently of the Basic supertype.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    #[inline]
    fn landwalk_prevents_block(&self, attacker: ObjectId, keywords: &[KeywordAbility]) -> bool {
        landwalk_prevents_block(self, attacker, keywords)
    }

    /// Called inside the atomic final damage commit, after all validation and
    /// prevention. No SBA or trigger placement can occur between damage/gains.
    /// CR 702.15e: aggregate one gain per source, distinct simultaneous sources
    /// remain separate gains (including when a source damages several objects).
    #[inline]
    pub(crate) fn damage_keywords(
        &mut self,
        actual: &[ActualDamage],
        source_appearances: &BTreeMap<DamageId, ObjectBefore>,
        gain_prior: &RulesTxn,
    ) -> Result<Vec<LifelinkGain>, String> {
        damage_keywords(self, actual, source_appearances, gain_prior)
    }
}

fn has_keyword<'a>(
    txn: &RulesTxn,
    object: impl Into<KeywordSource<'a>>,
    keyword: KeywordAbility,
) -> Result<bool, String> {
    Ok(match object.into() {
        KeywordSource::Current(object) => txn.current_keywords(object)?.contains(&keyword),
        KeywordSource::Historical(object) => object.keywords.contains(&keyword),
    })
}
fn has_color(source: &Characteristics) -> bool {
    source.colors.iter().any(|color| *color != Color::C)
}
fn printed_protection_from_everything(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    Ok(txn
        .copiable_definition(object)?
        .keywords
        .contains(&KeywordAbility::ProtectionFromEverything)
        && !txn.printed_abilities_lost(object)?)
}
fn effective_protection_colors(
    txn: &RulesTxn,
    object: ObjectId,
) -> Result<impl Iterator<Item = Color>, String> {
    Ok(txn
        .current_keywords(object)?
        .into_iter()
        .filter_map(KeywordAbility::fixed_protection_color))
}
fn protected_from(
    txn: &RulesTxn,
    target: ObjectId,
    source: &Characteristics,
) -> Result<bool, String> {
    // CR 702.16b–f,j. Printed protection from everything functions on
    // the battlefield. Only the separate each-color grant tests color.
    Ok(txn
        .current(target)
        .is_ok_and(|o| o.present_on_battlefield())
        && (txn.printed_protection_from_everything(target)?
            || txn
                .effective_protection_colors(target)?
                .any(|color| source.colors.contains(&color))
            || (!txn.state.rules.effects.is_empty()
                && RulesTxn::has_color(source)
                && txn.has_keyword(target, KeywordAbility::ProtectionFromEachColor)?)))
}
fn targeting_characteristics<'a>(
    txn: &'a RulesTxn,
    entry: &'a StackInstance,
) -> Result<std::borrow::Cow<'a, Characteristics>, String> {
    txn.targeting_source(entry, false)
}
fn targeting_source<'a>(
    txn: &'a RulesTxn,
    entry: &'a StackInstance,
    needs_power: bool,
) -> Result<std::borrow::Cow<'a, Characteristics>, String> {
    if txn
        .current(entry.source_id()?)
        .is_ok_and(|o| o.phased_out.is_none())
    {
        if needs_power {
            return txn
                .characteristics(entry.source_id()?)
                .map(std::borrow::Cow::Owned);
        }
        txn.color_layer(entry.source_id()?)
    } else {
        entry
            .source_facts
            .as_ref()
            .filter(|facts| Some(facts.object) == entry.source)
            .map(|facts| std::borrow::Cow::Borrowed(&facts.characteristics))
            .ok_or_else(|| "missing last-known targeting source".into())
    }
}
fn can_block(txn: &RulesTxn, blocker: ObjectId, attacker: ObjectId) -> Result<bool, String> {
    let keywords = txn.current_keywords(attacker)?;
    let attacker_flies = keywords.contains(&KeywordAbility::Flying);
    Ok(
        !txn.protected_from(attacker, txn.color_layer(blocker)?.as_ref())?
            && !txn.has_restriction(attacker, CreatureRestriction::CantBeBlocked)?
            && !txn.creature_restrictions(blocker)?.any(|restriction| {
                restriction == CreatureRestriction::CantAttackOrBlock
                    || restriction == CreatureRestriction::CantBlock
                    || (!attacker_flies && restriction == CreatureRestriction::CanBlockOnlyFlying)
            })
            && (!attacker_flies
                || txn.has_keyword(blocker, KeywordAbility::Flying)?
                || txn.has_keyword(blocker, KeywordAbility::Reach)?)
            && !txn.landwalk_prevents_block(attacker, &keywords)
            && !txn.evasion_prevents_block(blocker, attacker, &keywords)?
            && txn.block_rules_permit(blocker, attacker)?,
    )
}
fn evasion_prevents_block(
    txn: &RulesTxn,
    blocker: ObjectId,
    attacker: ObjectId,
    keywords: &[KeywordAbility],
) -> Result<bool, String> {
    use KeywordAbility as K;
    let blocker_keywords = txn.current_keywords(blocker)?;
    let has = |k| keywords.contains(&k);
    if has(K::Shadow) != blocker_keywords.contains(&K::Shadow)
        || (has(K::Horsemanship) && !blocker_keywords.contains(&K::Horsemanship))
    {
        return Ok(true);
    }
    if !(has(K::Fear) || has(K::Intimidate) || has(K::Skulk)) {
        return Ok(false);
    }
    let (Ok(blocking), Ok(attacking)) =
        (txn.characteristics(blocker), txn.characteristics(attacker))
    else {
        return Ok(true);
    };
    let artifact = blocking.has_type(CardKind::Artifact);
    let shares_color = blocking
        .colors
        .iter()
        .any(|c| *c != Color::C && attacking.colors.contains(c));
    Ok(
        (has(K::Fear) && !artifact && !blocking.colors.contains(&Color::B))
            || (has(K::Intimidate) && !artifact && !shares_color)
            || (has(K::Skulk)
                && blocking
                    .power
                    .as_ref()
                    .zip(attacking.power.as_ref())
                    .is_none_or(|(b, a)| b > a)),
    )
}
fn landwalk_prevents_block(
    txn: &RulesTxn,
    attacker: ObjectId,
    keywords: &[KeywordAbility],
) -> bool {
    let land_types: Vec<_> = keywords
        .iter()
        .filter_map(|keyword| keyword.basic_landwalk_type())
        .collect();
    if land_types.is_empty() {
        return false;
    }
    let Some(attack) = txn
        .state
        .rules
        .combat
        .iter()
        .find(|a| a.attacker == attacker)
    else {
        return false;
    };
    txn.state.rules.objects.values().any(|object| {
        if object.controller != attack.defender || !object.present_on_battlefield() {
            return false;
        }
        let Ok(land) = txn.structural_characteristics(object.id) else {
            return false;
        };
        land.has_type(CardKind::Land)
            && land_types
                .iter()
                .any(|land_type| land.subtypes.iter().any(|s| s == land_type.subtype()))
    })
}
fn damage_keywords(
    txn: &mut RulesTxn,
    actual: &[ActualDamage],
    // Assignment facts may predate control or grant changes.
    source_appearances: &BTreeMap<DamageId, ObjectBefore>,
    gain_prior: &RulesTxn,
) -> Result<Vec<LifelinkGain>, String> {
    if source_appearances.len() != actual.len() {
        return Err("incomplete damage-time source appearances".into());
    }
    for damage in actual {
        let fact = source_appearances
            .get(&damage.id)
            .ok_or("missing damage-time source appearance")?;
        txn.validate_fact_identity(fact)?;
        if fact.object != damage.source.object
            || fact.owner != damage.source.owner
            || fact.default_controller != damage.source.default_controller
            || fact.zone != damage.source.zone
            || fact.controller.0 >= 4
            || fact.default_controller.0 >= 4
            || fact.marked_damage.is_negative()
            || txn
                .state
                .rules
                .cards
                .get(&fact.object.card)
                .is_none_or(|c| c.owner != fact.owner)
        {
            return Err("invalid damage-time source appearance".into());
        }
    }
    let mut gains: BTreeMap<(ObjectId, PlayerId), Quantity> = BTreeMap::new();
    for d in actual {
        if d.amount <= Quantity::zero() {
            continue;
        }
        // CR 611.3a-b/702.2b,e/702.15b-c: source properties are current
        // when damage is dealt, or latest LKI if that exact source left.
        // Assignment-time deathtouch still separately proves the legal
        // trample split (702.2c); it does not preserve a lost damage grant.
        let appearance = &source_appearances[&d.id];
        if appearance.keywords.contains(&KeywordAbility::Lifelink)
            && txn.is_live(appearance.controller)
        {
            gains
                .entry((d.source.object, appearance.controller))
                .or_default()
                .add(&d.amount);
        }
        if appearance.keywords.contains(&KeywordAbility::Deathtouch)
            && let DamageRecipient::Permanent { object } = d.recipient
            && txn.is_battlefield_creature(object)?
        {
            let o = txn
                .rules_mut()
                .objects
                .get_mut(&object.card)
                .ok_or("missing deathtouch recipient")?;
            if o.id != object || o.zone != Zone::Battlefield {
                return Err("stale deathtouch recipient".into());
            }
            o.deathtouch_damage = true;
        }
    }
    let mut results = vec![];
    for ((source, player), amount) in gains {
        let application = gain_prior.replace_life_gain(player, Some(source), &amount);
        let application = txn.defer_replacement(application)?;
        let change = txn.apply_life_gain(application)?;
        results.push(LifelinkGain {
            source,
            player,
            amount: change.amount(),
            previous: change.previous,
            current: change.current,
        });
    }
    Ok(results)
}
