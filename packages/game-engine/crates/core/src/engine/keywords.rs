//! Intrinsic and continuous layer-6 granted keywords. CR 702.2/9/10/15/17/20, 120.3f, 510.2, 704.5h.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
#[mtg_de::via_value]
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
        player: PlayerId,
    ) -> Result<bool, String> {
        protected_from(self, target, source, player)
    }

    /// [`Self::protected_from`] of a permanent as it is now.
    pub(crate) fn protected_from_object(
        &self,
        target: ObjectId,
        source: ObjectId,
    ) -> Result<bool, String> {
        let player = self.current(source)?.controller;
        self.protected_from(target, self.color_layer(source)?.as_ref(), player)
    }

    #[inline]
    pub(in crate::engine) fn target_barred(
        &self,
        target: ObjectId,
        by: &effects::TargetedBy<'_>,
    ) -> Result<bool, String> {
        target_barred(self, target, by)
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

    #[inline]
    pub(crate) fn can_block(
        &self,
        blocker: &combat::Ruled,
        attacker: &combat::Ruled,
    ) -> Result<bool, String> {
        can_block(self, blocker, attacker)
    }

    // CR 702.13b, 702.28b, 702.31b, 702.36b, 702.118b: checked against the
    // current characteristics at the declaration (CR 509.1b); different
    // evasion abilities are cumulative.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    fn evasion_prevents_block(
        &self,
        blocker: &combat::Ruled,
        attacker: ObjectId,
        keywords: &[KeywordAbility],
    ) -> Result<bool, String> {
        evasion_prevents_block(self, blocker, attacker, keywords)
    }

    // CR 509.1b/702.14: each attack has its own defending player. Basic land
    // types are current subtypes, independently of the Basic supertype.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    fn landwalk_prevents_block(
        &self,
        attacker: &combat::Ruled,
        keywords: &[KeywordAbility],
    ) -> bool {
        landwalk_prevents_block(self, attacker, keywords)
    }
}

fn has_keyword<'a>(
    txn: &RulesTxn,
    object: impl Into<KeywordSource<'a>>,
    keyword: KeywordAbility,
) -> Result<bool, String> {
    Ok(match object.into() {
        KeywordSource::Current(object) => txn.current_keywords(object)?.contains(&keyword),
        KeywordSource::Historical(object) => object.keywords.has(keyword),
    })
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
/// CR 702.16b-f,j,k: whether `target` has protection from a quality of
/// `source`, or from `player`, who controls it, or owns it while nobody does.
fn protected_from(
    txn: &RulesTxn,
    target: ObjectId,
    source: &Characteristics,
    player: PlayerId,
) -> Result<bool, String> {
    // CR 702.16b–f,j: use current types and colors, or the retained LKI.
    if !txn
        .current(target)
        .is_ok_and(|o| o.present_on_battlefield())
    {
        return Ok(false);
    }
    let held = attachments::current_abilities::<KeywordAbility>(txn, target, None)?;
    Ok(held.protects(source, player))
}

impl attachments::CurrentAbilities {
    /// CR 702.16b-f: one test of the source for every protection.
    pub(super) fn protects(&self, source: &Characteristics, player: PlayerId) -> bool {
        self.keywords
            .contains(&KeywordAbility::ProtectionFromEverything)
            || self.players.contains(&player)
            || self
                .keywords
                .iter()
                .filter_map(|k| k.fixed_protection_color())
                .any(|color| source.colors.contains(&color))
            || self
                .qualities
                .iter()
                .any(|q| q.matches_characteristics(source) == Some(true))
    }
}
/// CR 101.2, 702.11b,d, 702.16b: whether a rule, protection, or hexproof
/// from a quality of its source keeps the spell or ability `by` from
/// targeting `target`.
fn target_barred(
    txn: &RulesTxn,
    target: ObjectId,
    by: &effects::TargetedBy<'_>,
) -> Result<bool, String> {
    let source = by.source;
    if txn.protected_from(target, source, by.controller)? {
        return Ok(true);
    }
    let Ok(o) = txn.current(target) else {
        return Ok(false);
    };
    if !o.present_on_battlefield() {
        return Ok(false);
    }
    if txn.targeting_forbidden(target, by)? {
        return Ok(true);
    }
    if o.controller == by.controller
        || !(txn.current_keywords(target)?).contains(&KeywordAbility::HexproofFrom)
    {
        return Ok(false);
    }
    Ok(txn.current_keyword_values(target)?.iter().any(|k| {
        k.name == KeywordAbility::HexproofFrom
            && (k.quality.as_ref()).is_some_and(|q| q.matches_characteristics(source) == Some(true))
    }))
}
fn targeting_characteristics<'a>(
    txn: &'a RulesTxn,
    entry: &'a StackInstance,
) -> Result<std::borrow::Cow<'a, Characteristics>, String> {
    let Some(source) = entry.source else {
        // CR 114.3: an emblem has no card types, mana cost or color. Kindred
        // stands for no type: no protection or target reads it.
        return Ok(std::borrow::Cow::Owned(Characteristics {
            kind: CardKind::Kindred,
            additional_types: Vec::new(),
            subtypes: Vec::new(),
            all_creature_types: false,
            basic: false,
            legendary: false,
            snow: false,
            hybrid_mana: Vec::new(),
            mana_cost: ManaCost::default(),
            mana_cost_x: 0,
            colors: Vec::new(),
            color_identity: Vec::new(),
            power: None,
            toughness: None,
            loyalty: None,
            no_mana_cost: true,
            front_face_mana_value: None,
        }));
    };
    if txn.current(source).is_ok_and(|o| o.phased_out.is_none()) {
        txn.color_layer(source)
    } else {
        entry
            .source_facts
            .as_ref()
            .filter(|facts| Some(facts.object) == entry.source)
            .map(|facts| std::borrow::Cow::Borrowed(&facts.characteristics))
            .ok_or_else(|| "missing last-known targeting source".into())
    }
}
fn can_block(
    txn: &RulesTxn,
    blocker_rules: &combat::Ruled,
    attacker_rules: &combat::Ruled,
) -> Result<bool, String> {
    let (blocker, attacker) = (blocker_rules.object, attacker_rules.object);
    let keywords = txn.current_keywords(attacker)?;
    Ok(!txn.protected_from_object(attacker, blocker)?
        && (!keywords.contains(&KeywordAbility::Flying)
            || txn.has_keyword(blocker, KeywordAbility::Flying)?
            || txn.has_keyword(blocker, KeywordAbility::Reach)?
            || blocker_rules.can_ignore(
                txn,
                mtg_contracts::kir::CombatObstacle::Reach,
                attacker,
            )?)
        && !txn.landwalk_prevents_block(attacker_rules, &keywords)
        && !txn.evasion_prevents_block(blocker_rules, attacker, &keywords)?
        && txn.block_rules_permit(blocker_rules, attacker_rules)?)
}
fn evasion_prevents_block(
    txn: &RulesTxn,
    blocker_rules: &combat::Ruled,
    attacker: ObjectId,
    keywords: &[KeywordAbility],
) -> Result<bool, String> {
    use KeywordAbility as K;
    let blocker = blocker_rules.object;
    let blocker_keywords = txn.current_keywords(blocker)?;
    let has = |k| keywords.contains(&k);
    if has(K::Shadow) != blocker_keywords.contains(&K::Shadow)
        && !(has(K::Shadow)
            && blocker_rules.can_ignore(
                txn,
                mtg_contracts::kir::CombatObstacle::Shadow,
                attacker,
            )?)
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
    attacker_rules: &combat::Ruled,
    keywords: &[KeywordAbility],
) -> bool {
    let attacker = attacker_rules.object;
    let land_types: Vec<_> = keywords
        .iter()
        .filter_map(|keyword| {
            keyword
                .basic_landwalk_type()
                .filter(|_| !attacker_rules.ignores_walk(*keyword))
        })
        .collect();
    let mut walked = vec![];
    if keywords.contains(&KeywordAbility::Landwalk)
        && !attacker_rules.ignores_walk(KeywordAbility::Landwalk)
    {
        let Ok(values) = txn.current_keyword_values(attacker) else {
            return false;
        };
        walked.extend(
            values
                .into_iter()
                .filter_map(|k| k.quality.filter(|_| k.name == KeywordAbility::Landwalk)),
        );
    }
    if land_types.is_empty() && walked.is_empty() {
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
            && (land_types
                .iter()
                .any(|land_type| land.subtypes.iter().any(|s| s == land_type.subtype()))
                || (walked.iter())
                    .any(|land_is| land_is.matches_characteristics(&land) == Some(true)))
    })
}
