use super::*;

/// How long a resolved effect lasts (CR 611.2a-b, 514.2). In every member
/// that carries it, `turn` is the turn the effect was made in; each member
/// states its own end from it.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "duration", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleDuration {
    /// `turn` is the turn the effect was made in. It ends in the cleanup
    /// step of that turn (CR 514.2).
    EndOfTurn { turn: u64 },
    /// `turn` is the turn the effect was made in. It ends as that turn's
    /// combat phase ends (CR 500.5a, 511.2).
    EndOfCombat { turn: u64 },
    /// Ends as `player`'s next turn begins, or would have begun if `player`
    /// has left the game (CR 611.2a, 800.4m).
    UntilTurnOf { player: PlayerId },
    /// `turn` is the turn the effect was made in. It ends in the cleanup
    /// step of `player`'s first turn numbered after `turn` (CR 514.2).
    ThroughTurnOf { player: PlayerId, turn: u64 },
    /// Ends as `step` next begins in a turn of `player` (CR 500.4).
    /// `step` is already display-formatted ("upkeep", "end step", ...).
    UntilStepOf { player: PlayerId, step: String },
    /// Starts as `player`'s next turn begins and ends with it (CR 611.2a);
    /// `pending` until then.
    DuringNextTurnOf { player: PlayerId, pending: bool },
    /// CR 611.2b: lasts while `condition` holds (formatted for display, or
    /// `None` for the fallback "a condition holds").
    AsLongAs {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<String>,
        pending: bool,
    },
    /// No stated end.
    Indefinite {},
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct EffectHandle(pub String);

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct DamageHandle(pub String);

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DamageEffectKind {
    PreventDamage,
    ModifyDamage,
    RedirectDamage,
    ProtectionFromEverything,
    ProtectionFromColor,
    ProtectionFromQuality,
    /// CR 122.1c: a shield counter's prevention effect.
    ShieldCounter,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleDamageEffectCandidate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub effect: EffectHandle,
    pub damage: DamageHandle,
    pub kind: DamageEffectKind,
    pub effect_source: VisibleTarget,
    pub effect_controller: PlayerId,
    pub damage_source: VisibleTarget,
    /// Public last-known face of a departed source (CR 608.2h).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_known_name: Option<String>,
    /// One-based among distinct same-named sources in this offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ordinal: Option<u32>,
    pub amount_before: Quantity,
    pub amount_after: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipient_after: Option<VisibleTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleEffectSource")]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
pub struct VisibleEffectSource<O = ObjectHandle> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<VisibleTarget<O>>,
    /// CR 113.7a: for a resolved effect, the card whose printed ability or
    /// spell made it, even while `source` is a copy of another card. Empty
    /// when no card may be named (CR 708.2a, 111.4).
    pub oracle_id: String,
    /// CR 113.7a, 113.10, 608.2h: the card the source was last known as, only
    /// when another card, `oracle_id`, lent it the ability that made the
    /// effect. Absent for a face-down source (CR 708.2) and a token that
    /// copies no card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_oracle_id: Option<String>,
    /// CR 111.4: the name of a token source no printed card names; kept once
    /// the token has left. A face-down source has none (CR 708.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    pub controller: PlayerId,
}

impl<O> VisibleEffectSource<O> {
    pub fn convert<T: for<'a> From<&'a O>>(self) -> VisibleEffectSource<T> {
        VisibleEffectSource {
            source: self.source.map(VisibleTarget::convert),
            oracle_id: self.oracle_id,
            source_oracle_id: self.source_oracle_id,
            source_name: self.source_name,
            controller: self.controller,
        }
    }
}

/// Flat display projection of an ongoing resolved effect or waiting delayed trigger.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "H: Deserialize<'de>, O: Deserialize<'de>")
)]
#[schemars(rename = "VisibleEffect")]
pub struct VisibleEffect<H = EffectHandle, O = ObjectHandle> {
    pub handle: H,
    pub kind: VisibleEffectKind,
    pub origin: VisibleEffectSource<O>,
    pub duration: VisibleDuration,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affects: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<O>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub players: Vec<PlayerId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub table: bool,
    pub mark: EffectMark,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmet: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unmet_on: Vec<VisibleUnmet<O>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_rule: Option<VisiblePlayerRule>,
    /// Extra land plays granted to `origin.controller` (CR 305.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_land_plays: Option<Quantity>,
    /// CR 113.10: this continuous effect removes all abilities from `cards`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removes_all_abilities: bool,
    /// CR 602.5: player rule banning activations of a tap-unstable filter.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tap_unstable_ban: bool,
    /// CR 611.2b: it lasts only as long as its source remains tapped.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub while_tapped: bool,
}

impl<H, O> VisibleEffect<H, O> {
    pub fn map_handle<T, P: for<'a> From<&'a O>>(
        self,
        convert: impl FnOnce(H) -> T,
    ) -> VisibleEffect<T, P> {
        VisibleEffect {
            handle: convert(self.handle),
            kind: self.kind,
            origin: self.origin.convert(),
            duration: self.duration,
            text: self.text,
            affects: self.affects,
            cards: self.cards.iter().map(P::from).collect(),
            players: self.players,
            table: self.table,
            mark: self.mark,
            unmet: self.unmet,
            unmet_on: self
                .unmet_on
                .into_iter()
                .map(|row| VisibleUnmet {
                    object: P::from(&row.object),
                    text: row.text,
                })
                .collect(),
            player_rule: self.player_rule,
            additional_land_plays: self.additional_land_plays,
            removes_all_abilities: self.removes_all_abilities,
            tap_unstable_ban: self.tap_unstable_ban,
            while_tapped: self.while_tapped,
        }
    }
}
