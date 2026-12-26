//! CR 602.2, 608.2, 707.10: how often each ability was activated and resolved
//! this turn, kept for the abilities that ask it of themselves.
use super::*;
use mtg_contracts::kir::UseMade;

/// CR 113.7a, 400.7: one ability of one object, named as the stack names it;
/// a mana ability by its place among them on its face (CR 605.3b).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum UsedAbility {
    Activated(ability_layers::ActivatedKey),
    Triggered(EffectiveTriggerAbility),
    Mana { index: u32 },
}

/// The uses of one ability this turn. They outlast its source.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AbilityUses {
    pub source: ObjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<copiable_identity::ValuesKey>,
    pub ability: UsedAbility,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lenders: Vec<ability_layers::GrantKey>,
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    pub activated: u32,
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    pub resolved: u32,
}

impl AbilityUses {
    /// CR 707.10: a copy is of the same ability of the same source.
    fn of(entry: &StackInstance) -> Option<Self> {
        let ability = match &entry.kind {
            StackKind::Activated { .. } => UsedAbility::Activated(entry.kind.used_activation()?),
            StackKind::Triggered { ability, .. } => UsedAbility::Triggered(*ability),
            StackKind::Body {
                by: BodyCause::ManaAbility { index, .. },
                ..
            } => UsedAbility::Mana { index: *index },
            StackKind::Spell | StackKind::Body { .. } => return None,
        };
        Some(Self {
            source: entry.source?,
            key: entry.source_key,
            ability,
            lenders: entry.kind.lenders().to_vec(),
            activated: 0,
            resolved: 0,
        })
    }

    fn names(&self, other: &Self) -> bool {
        (self.source, self.key, self.ability) == (other.source, other.key, other.ability)
            && self.lenders == other.lenders
    }
}

impl RulesTxn {
    /// Count one use of this entry's ability, if it ever asks.
    pub(super) fn count_ability_use(&mut self, id: StackId, made: UseMade) -> Result<(), String> {
        let used = self.asked_uses(self.entry(id)?)?;
        used.map_or(Ok(()), |used| self.count_use(used, made))
    }

    /// CR 605.3b: a mana ability resolves as soon as it is activated.
    pub(super) fn count_mana_use(&mut self, entry: &StackInstance) -> Result<(), String> {
        let Some(used) = self.asked_uses(entry)? else {
            return Ok(());
        };
        self.count_use(used.clone(), UseMade::Activated)?;
        self.count_use(used, UseMade::Resolved)
    }

    fn asked_uses(&self, entry: &StackInstance) -> Result<Option<AbilityUses>, String> {
        if entry.kind.is_spell() || !self.program_for(entry)?.counts_its_uses() {
            return Ok(None);
        }
        (AbilityUses::of(entry).map(Some))
            .ok_or_else(|| "an unnamed ability counts its uses".into())
    }

    fn count_use(&mut self, used: AbilityUses, made: UseMade) -> Result<(), String> {
        let rows = &mut self.rules_mut().ability_uses;
        let at = match rows.iter().position(|row| row.names(&used)) {
            Some(at) => at,
            None => {
                rows.push(used);
                rows.len() - 1
            }
        };
        let count = match made {
            UseMade::Activated => &mut rows[at].activated,
            UseMade::Resolved => &mut rows[at].resolved,
        };
        *count = count.checked_add(1).ok_or("ability use resource limit")?;
        Ok(())
    }

    /// How often `entry`'s ability was so used this turn, this use included.
    pub(super) fn ability_uses(&self, entry: &StackInstance, made: UseMade) -> Quantity {
        let row = AbilityUses::of(entry)
            .and_then(|used| (self.state.rules.ability_uses.iter()).find(|row| row.names(&used)));
        let count = row.map_or(0, |row| match made {
            UseMade::Activated => row.activated,
            UseMade::Resolved => row.resolved,
        });
        Quantity::from_u64(count.into())
    }

    pub(super) fn validate_ability_uses(&self) -> Result<(), String> {
        let rows = &self.state.rules.ability_uses;
        for (at, row) in rows.iter().enumerate() {
            let activated = !matches!(row.ability, UsedAbility::Triggered(_));
            if row.activated == 0 && row.resolved == 0
                || row.activated > 0 && !activated
                || rows[..at].iter().any(|earlier| earlier.names(row))
                || self.physical_definition(row.source.card).is_err()
            {
                return Err("snapshot ability use invariant".into());
            }
            if let Some(key) = row.key {
                self.face_definition(key)?;
            }
        }
        Ok(())
    }
}
