use super::*;

fn is_zero_quantity(value: &Quantity) -> bool {
    *value == Quantity::zero()
}
/// Public, noncopiable facts of a permanent (CR 701.15, 701.37, 707.2).
#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ObjectDesignations {
    /// CR 717.2b,d: absent is level one, never a copiable value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class_level: Option<u8>,
    pub monstrous: bool,
    /// CR 723.3a: the permanent has the prepared designation.
    pub prepared: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ring_bearer: bool,
    pub goaders: Vec<PlayerId>,
    /// CR 709.5c: the Room's unlocked doors, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unlocked: Vec<mtg_contracts::kir::SplitHalf>,
}

impl ObjectDesignations {
    pub fn is_empty(&self) -> bool {
        self.class_level.is_none()
            && !self.monstrous
            && !self.prepared
            && !self.ring_bearer
            && self.goaders.is_empty()
            && self.unlocked.is_empty()
    }
    pub fn level_matches(&self, cmp: mtg_contracts::kir::Cmp, level: u8) -> bool {
        use mtg_contracts::kir::Cmp;
        let current = self.class_level.unwrap_or(1);
        match cmp {
            Cmp::Exactly => current == level,
            Cmp::AtLeast => current >= level,
            Cmp::AtMost => current <= level,
        }
    }
    pub fn has(&self, designation: mtg_contracts::kir::ObjectDesignation) -> bool {
        use mtg_contracts::kir::ObjectDesignation::*;
        match designation {
            Monstrous => self.monstrous,
            Prepared => self.prepared,
            RingBearer => self.ring_bearer,
            Goaded => !self.goaders.is_empty(),
            Unlocked { half } => self.unlocked.contains(&half),
        }
    }
    pub fn valid(&self, zone: Zone, seats: usize) -> bool {
        (zone == Zone::Battlefield || self.is_empty())
            && !matches!(self.class_level, Some(0 | 1))
            && self.goaders.windows(2).all(|p| p[0] < p[1])
            && self.goaders.iter().all(|p| (p.0 as usize) < seats)
            && self.unlocked.windows(2).all(|h| h[0] < h[1])
    }
}

/// CR 122.1: how many counters of one kind a permanent has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleCounter {
    pub kind: mtg_contracts::kir::CounterKind,
    pub count: Quantity,
}

/// A CR 614.1c choice attached to one public battlefield incarnation.
#[mtg_de::via_value]
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "chosen", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntrySelection {
    Color {
        color: mtg_contracts::Color,
    },
    CreatureType {
        kind: mtg_contracts::kir::CreatureType,
    },
    Player {
        player: PlayerId,
    },
    /// CR 614.12c: the chosen anchor word.
    Anchor {
        word: String,
    },
}

impl EntrySelection {
    pub fn color(&self) -> Option<mtg_contracts::Color> {
        match *self {
            Self::Color { color } => Some(color),
            _ => None,
        }
    }

    /// CR 607.2d: the linked creature-type answer, as the value
    /// [`mtg_contracts::kir::Pred::with_source_choice`] reads in.
    pub fn chosen_type(&self) -> Option<mtg_contracts::kir::ChosenValue> {
        match *self {
            Self::CreatureType { kind } => {
                Some(mtg_contracts::kir::ChosenValue::CreatureType { kind })
            }
            _ => None,
        }
    }
}

impl<H, E> VisibleObject<H, E> {
    pub fn can_remove_counters(&self, cost: &mtg_contracts::RemoveCounterCost) -> bool {
        self.counter_count(&cost.kind) >= *cost.amount.minimum()
    }

    /// CR 122.1: +1/+1 and loyalty balances have dedicated public fields.
    pub fn counter_count(&self, kind: &mtg_contracts::kir::CounterKind) -> Quantity {
        use mtg_contracts::kir::CounterKind;
        match kind {
            CounterKind::PlusOnePlusOne => self.plus_one_counters.clone(),
            CounterKind::Loyalty => self.loyalty_counters.clone(),
            _ => self
                .counters
                .iter()
                .find(|c| &c.kind == kind)
                .map_or_else(Quantity::zero, |c| c.count.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleCommanderReturnChoice {
    pub designation: String,
    pub owner: PlayerId,
    pub to_command: bool,
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct ObjectHandle(pub String);
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct StackHandle(pub String);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleAbility")]
#[serde(bound(deserialize = "H: Deserialize<'de>, O: Deserialize<'de>, E: Deserialize<'de>"))]
pub struct VisibleAbility<H = StackHandle, O = ObjectHandle, E = EffectHandle> {
    pub handle: H,
    pub source: VisibleTarget<O>,
    pub oracle_id: String,
    /// CR 111.4: a token source's name, only when `oracle_id` names no
    /// printed card; kept once the token has left. A face-down source has
    /// none (CR 708.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    /// The printed card that names the printing of the token `source_name`
    /// names, as `VisibleToken::creator_oracle_id` does; kept once the token
    /// has left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator_oracle_id: Option<String>,
    pub ability: ActivatedAbilityIdentity<O, E>,
    /// CR 113.7a: the line the ability was activated from, as it was then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}
impl<H, O, E> VisibleAbility<H, O, E> {
    pub fn map_handles<T, P: for<'a> From<&'a O>, F: for<'a> From<&'a E>>(
        self,
        mut convert: impl FnMut(H) -> T,
    ) -> VisibleAbility<T, P, F> {
        VisibleAbility {
            handle: convert(self.handle),
            source: self.source.convert(),
            oracle_id: self.oracle_id,
            source_name: self.source_name,
            creator_oracle_id: self.creator_oracle_id,
            ability: self
                .ability
                .map_handles(|object| P::from(&object), |effect| F::from(&effect)),
            text: self.text,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TriggerHandle(pub String);
/// Public origin uses only already captured public/historical handles.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "origin", rename_all = "snake_case", deny_unknown_fields)]
#[serde(bound(deserialize = "O: Deserialize<'de>, E: Deserialize<'de>"))]
#[schemars(rename = "VisibleTriggerAbility")]
pub enum VisibleTriggerAbility<O = ObjectHandle, E = EffectHandle> {
    Gained {
        ability: VisibleGainedAbility,
    },
    Intrinsic {
        index: u32,
    },
    /// CR 113.7a, 113.10a: a triggered ability a static or a resolved
    /// effect grants (CR 611.2a: a spell rule's cast trigger among them);
    /// the grantor's or effect's handle is the one announced as it
    /// triggered.
    Granted {
        grant: GrantedAbilityId<O, E>,
        /// A resolved effect's grant only: the source of the instruction
        /// that created the effect, as the effect kept it when it began; it
        /// may have left since.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        installer: Option<O>,
    },
    Followup {},
    Rule {
        label: String,
    },
    /// CR 114.4: the original emblem ability or its anonymous grant line.
    Emblem {
        label: String,
    },
}
impl<O, E> VisibleTriggerAbility<O, E> {
    pub fn map_handles<T, F>(
        self,
        convert: impl FnOnce(O) -> T,
        effect: impl FnOnce(E) -> F,
    ) -> VisibleTriggerAbility<T, F> {
        match self {
            Self::Gained { ability } => VisibleTriggerAbility::Gained { ability },
            Self::Intrinsic { index } => VisibleTriggerAbility::Intrinsic { index },
            Self::Granted {
                grant:
                    GrantedAbilityId::Effect {
                        effect: id,
                        step,
                        change,
                    },
                installer,
            } => VisibleTriggerAbility::Granted {
                grant: GrantedAbilityId::Effect {
                    effect: effect(id),
                    step,
                    change,
                },
                installer: installer.map(convert),
            },
            Self::Granted { grant, .. } => VisibleTriggerAbility::Granted {
                grant: grant.map_handles(convert, effect),
                installer: None,
            },
            Self::Followup {} => VisibleTriggerAbility::Followup {},
            Self::Rule { label } => VisibleTriggerAbility::Rule { label },
            Self::Emblem { label } => VisibleTriggerAbility::Emblem { label },
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleTriggered")]
#[serde(bound(deserialize = "H: Deserialize<'de>, O: Deserialize<'de>, E: Deserialize<'de>"))]
pub struct VisibleTriggered<H = StackHandle, O = ObjectHandle, E = EffectHandle> {
    pub handle: H,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<VisibleTarget<O>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_id: Option<String>,
    /// CR 111.4: a token source's name, only when `oracle_id` names no
    /// printed card; kept once the token has left. A face-down source has
    /// none (CR 708.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    /// The printed card that names the printing of the token `source_name`
    /// names, as `VisibleToken::creator_oracle_id` does; kept once the token
    /// has left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator_oracle_id: Option<String>,
    pub ability: VisibleTriggerAbility<O, E>,
    /// CR 113.7a: the line the ability triggered from, as it was then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}
impl<H, O, E> VisibleTriggered<H, O, E> {
    pub fn map_handles<T, P: for<'a> From<&'a O>, F: for<'a> From<&'a E>>(
        self,
        mut convert: impl FnMut(H) -> T,
    ) -> VisibleTriggered<T, P, F> {
        VisibleTriggered {
            handle: convert(self.handle),
            source: self.source.map(VisibleTarget::convert),
            oracle_id: self.oracle_id,
            source_name: self.source_name,
            creator_oracle_id: self.creator_oracle_id,
            ability: self
                .ability
                .map_handles(|object| P::from(&object), |effect| F::from(&effect)),
            text: self.text,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisiblePendingTrigger {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub handle: TriggerHandle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<VisibleTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_id: Option<String>,
    /// CR 111.4: a token source's name, only when `oracle_id` names no
    /// printed card; kept once the token has left. A face-down source has
    /// none (CR 708.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    pub ability: VisibleTriggerAbility,
}
fn is_zero(value: &u64) -> bool {
    *value == 0
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct DecisionToken(pub String);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisiblePlayer")]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
pub struct VisiblePlayer<O = ObjectHandle> {
    /// CR 701.54d: completed temptations, including those without a choice.
    #[serde(default, skip_serializing_if = "is_zero_quantity")]
    pub temptations: Quantity,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub monarch: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub citys_blessing: bool,
    /// Public viewer handles, grouped by physical owner (CR406.1–3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exile: Vec<O>,
    /// CR 404.1–2: current public handles in this owner's pile, bottom to top.
    pub graveyard: Vec<O>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub library_shuffles: u64,
    #[serde(default, skip_serializing_if = "is_zero_quantity")]
    pub poison_counters: Quantity,
    #[serde(default, skip_serializing_if = "is_zero_quantity")]
    pub energy_counters: Quantity,
    pub player: PlayerId,
    pub status: PlayerStatus,
    pub life: Quantity,
    /// Unrestricted mana only; restricted units are in `restricted_mana`.
    pub mana: BTreeMap<Color, Quantity>,
    /// CR 106.4a-b: players announce the mana left in their pools, so pools
    /// are public. CR 106.6: restricted units keep their canonical
    /// (restriction, color) buckets; the visible total is `mana` plus these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restricted_mana: Vec<mtg_contracts::RestrictedMana>,
    /// CR 106.4, 500.5, 514.2: the mana by color, restricted units included,
    /// the engine empties from this pool as the current step ends; mana kept
    /// until end of turn stays out of it until a cleanup step ends. Absent
    /// when nothing would empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub emptying_mana: BTreeMap<Color, Quantity>,
    pub hand_count: u32,
    pub library_count: u32,
    /// CR 101.2: actions a static rule now forbids this player, sorted.
    /// Absent means the server proved no such rule applies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restrictions: Vec<mtg_contracts::kir::PlayerAction>,
    /// CR 702.11c, 702.18a: this player's current keyword abilities, sorted
    /// without duplicates. Absent means the player has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<KeywordAbility>,
}
impl<O> VisiblePlayer<O> {
    /// The whole visible pool by color, restricted units included.
    pub fn mana_total(&self) -> BTreeMap<Color, Quantity> {
        let mut total = self.mana.clone();
        for unit in &self.restricted_mana {
            total.entry(unit.color).or_default().add(&unit.amount);
        }
        total
    }
    pub fn convert_ref<T: for<'a> From<&'a O>>(&self) -> VisiblePlayer<T> {
        VisiblePlayer {
            monarch: self.monarch,
            citys_blessing: self.citys_blessing,
            exile: self.exile.iter().map(T::from).collect(),
            graveyard: self.graveyard.iter().map(T::from).collect(),
            library_shuffles: self.library_shuffles,
            temptations: self.temptations.clone(),
            poison_counters: self.poison_counters.clone(),
            energy_counters: self.energy_counters.clone(),
            player: self.player,
            status: self.status,
            life: self.life.clone(),
            mana: self.mana.clone(),
            restricted_mana: self.restricted_mana.clone(),
            emptying_mana: self.emptying_mana.clone(),
            hand_count: self.hand_count,
            library_count: self.library_count,
            restrictions: self.restrictions.clone(),
            keywords: self.keywords.clone(),
        }
    }
    pub fn convert<T: for<'a> From<&'a O>>(self) -> VisiblePlayer<T> {
        VisiblePlayer {
            monarch: self.monarch,
            citys_blessing: self.citys_blessing,
            exile: self.exile.iter().map(T::from).collect(),
            graveyard: self.graveyard.iter().map(T::from).collect(),
            library_shuffles: self.library_shuffles,
            temptations: self.temptations,
            poison_counters: self.poison_counters,
            energy_counters: self.energy_counters,
            player: self.player,
            status: self.status,
            life: self.life,
            mana: self.mana,
            restricted_mana: self.restricted_mana,
            emptying_mana: self.emptying_mana,
            hand_count: self.hand_count,
            library_count: self.library_count,
            restrictions: self.restrictions,
            keywords: self.keywords,
        }
    }
}
/// The printed parts of a double-faced, adventurer or split card. Available
/// only when the viewer can identify the card (CR 712.4-5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleFaces {
    pub layout: FaceLayout,
    pub front_name: String,
    /// The back face, inset Adventure or right split half (CR 709.3, 716.2).
    pub back_name: String,
    /// The selected face. A split card off the stack has both printed
    /// names and no single active half (CR 709.3b–4, 712.6, 716.3b).
    pub active_face: Option<CardFace>,
}

/// CR 702.143a, 716.3d: the designation an exiled card carries and the
/// player it lets play the card; public to every seat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleExilePermission {
    pub player: PlayerId,
    pub designation: mtg_contracts::ExileDesignation,
    /// CR 702.143a: playable only on a turn after this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_turn: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleKeywordChanges {
    /// CR 613.1f, 707.2: current keywords absent from copiable values, sorted.
    pub gained: Vec<KeywordAbility>,
    /// CR 613.1f, 707.2: copiable keywords absent from current values, sorted.
    pub lost: Vec<KeywordAbility>,
    /// CR 702.16a, 613.1f, 707.2: current protection qualities absent from
    /// copiable values. Face-down permanents have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gained_qualities: Vec<mtg_contracts::kir::Pred>,
    /// CR 702.16a, 613.1f, 707.2: copiable protection qualities absent from
    /// current values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost_qualities: Vec<mtg_contracts::kir::Pred>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleObject")]
#[serde(bound(deserialize = "H: Deserialize<'de>, E: Deserialize<'de>"))]
pub struct VisibleObject<H = ObjectHandle, E = EffectHandle> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faces: Option<VisibleFaces>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub face_down: bool,
    /// CR 607.2a: the permanent whose linked ability exiled this face-up
    /// card. Face-down and unidentified rows never carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exiled_by: Option<H>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exile_permission: Option<VisibleExilePermission>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phased_out: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_selection: Option<EntrySelection>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub entered_this_turn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_ability_used: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_to: Option<H>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_player: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<H>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<KeywordAbility>,
    /// CR 702.16a: non-color protection abilities on face-up battlefield objects.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protection_qualities: Vec<mtg_contracts::kir::Pred>,
    /// CR 613.1f, 707.2: net keyword changes on a battlefield permanent.
    /// Absent when unchanged or in another zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword_changes: Option<VisibleKeywordChanges>,
    /// CR 113.10a, 613.1f: abilities battlefield statics and resolved
    /// effects grant this permanent now, in timestamp order; public like
    /// its keywords. Each names its grant and carries the granted ability.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub granted_abilities: Vec<VisibleGrantedAbility<H, E>>,
    /// CR 604.1: this battlefield permanent's printed static abilities that
    /// function there, one row per printed line; public like its text. A row
    /// says the line is printed, not that its condition holds. None for any
    /// other zone, or a face-down, phased-out or ability-less permanent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub statics: Vec<VisibleStatic>,
    /// CR 707.9a: activated abilities this permanent's copiable values
    /// gained from copy exceptions, in order; public like its copied card.
    /// `ActivatedAbilityIdentity::Gained` indexes this list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gained_abilities: Vec<VisibleGainedAbility>,
    /// CR 707.9b: how the copy exceptions change the printed card
    /// `copied_oracle_id` names: card types added, supertypes removed and
    /// keywords added. Shown with `copied_oracle_id`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copy_exceptions: Vec<mtg_contracts::kir::CopyException>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restrictions: Vec<CreatureRestriction>,
    /// CR 602.5, 605.1a: the activated abilities of this battlefield
    /// permanent that a rule forbids activating now, for every player who
    /// could activate them. Absent means the server proved that no such rule
    /// applies, not that it was not computed. An object that is not
    /// published (or is off the battlefield) carries no proof either way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation_ban: Option<mtg_contracts::kir::ActivationBan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<VisibleToken>,
    #[serde(default, skip_serializing_if = "quantity_is_zero")]
    pub plus_one_counters: Quantity,
    #[serde(default, skip_serializing_if = "quantity_is_zero")]
    pub loyalty_counters: Quantity,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loyalty_used_this_turn: bool,
    /// CR 122.1: the other counter kinds on this permanent, public like
    /// +1/+1 counters, in kind order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counters: Vec<VisibleCounter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub characteristics: Option<Characteristics>,
    /// CR 201.2: the object's names, published with its identity. Empty for
    /// a face-down object or a card exiled face down, which
    /// have no name (CR 708.2a, 406.3a); absent when unpublished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
    pub marked_damage: Quantity,
    pub attack_ready: bool,
    pub handle: H,
    /// The printed card this object shows (CR 203.1); for a copy of a spell
    /// that is not a token, the card whose values it has (CR 707.2, 111.13).
    /// Empty for a token (`token` names any copied card), a copy of a
    /// face-down spell (CR 708.2) and an object whose identity this viewer is
    /// not shown.
    pub oracle_id: String,
    /// CR 707.2, 707.3: for a copy, token or not, the Oracle ID of the
    /// printed card whose copiable values it has, so the table can draw that
    /// card (with `faces` for a two-faced token, CR 707.8a, or the face
    /// `names` names). Display only (CR 203.1). Absent for an object that is
    /// no copy, a token made from a recipe, a copy of a face-down object and
    /// any later copy of that copy (CR 708.2), and an object whose identity
    /// this viewer is not shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied_oracle_id: Option<String>,
    pub owner: PlayerId,
    pub controller: PlayerId,
    pub zone: Zone,
    #[serde(default, skip_serializing_if = "ObjectDesignations::is_empty")]
    pub designations: ObjectDesignations,
    pub tapped: bool,
}

impl<H, E> VisibleObject<H, E> {
    /// The printed card whose values this object has: `copied_oracle_id`
    /// for a copy, else `oracle_id`.
    pub fn values_oracle_id(&self) -> &str {
        self.copied_oracle_id.as_deref().unwrap_or(&self.oracle_id)
    }

    pub fn map_handles<T, F>(
        self,
        mut convert: impl FnMut(H) -> T,
        mut effect: impl FnMut(E) -> F,
    ) -> VisibleObject<T, F> {
        VisibleObject {
            faces: self.faces,
            face_down: self.face_down,
            exiled_by: self.exiled_by.map(&mut convert),
            exile_permission: self.exile_permission,
            phased_out: self.phased_out,
            entry_selection: self.entry_selection,
            entered_this_turn: self.entered_this_turn,
            mana_ability_used: self.mana_ability_used,
            attached_to: self.attached_to.map(&mut convert),
            attached_player: self.attached_player,
            attachments: self.attachments.into_iter().map(&mut convert).collect(),
            keywords: self.keywords,
            protection_qualities: self.protection_qualities,
            keyword_changes: self.keyword_changes,
            granted_abilities: self
                .granted_abilities
                .into_iter()
                .map(|a| a.map_handles(&mut convert, &mut effect))
                .collect(),
            statics: self.statics,
            gained_abilities: self.gained_abilities,
            copy_exceptions: self.copy_exceptions,
            restrictions: self.restrictions,
            activation_ban: self.activation_ban,
            token: self.token,
            plus_one_counters: self.plus_one_counters,
            loyalty_counters: self.loyalty_counters,
            loyalty_used_this_turn: self.loyalty_used_this_turn,
            counters: self.counters,
            characteristics: self.characteristics,
            names: self.names,
            marked_damage: self.marked_damage,
            attack_ready: self.attack_ready,
            handle: convert(self.handle),
            oracle_id: self.oracle_id,
            copied_oracle_id: self.copied_oracle_id,
            owner: self.owner,
            controller: self.controller,
            zone: self.zone,
            designations: self.designations,
            tapped: self.tapped,
        }
    }
    pub fn map_handles_ref<T, F>(
        &self,
        mut convert: impl FnMut(&H) -> T,
        mut effect: impl FnMut(&E) -> F,
    ) -> VisibleObject<T, F> {
        VisibleObject {
            faces: self.faces.clone(),
            face_down: self.face_down,
            exiled_by: self.exiled_by.as_ref().map(&mut convert),
            exile_permission: self.exile_permission,
            phased_out: self.phased_out,
            entry_selection: self.entry_selection.clone(),
            entered_this_turn: self.entered_this_turn,
            mana_ability_used: self.mana_ability_used,
            attached_to: self.attached_to.as_ref().map(&mut convert),
            attached_player: self.attached_player,
            attachments: self.attachments.iter().map(&mut convert).collect(),
            keywords: self.keywords.clone(),
            protection_qualities: self.protection_qualities.clone(),
            keyword_changes: self.keyword_changes.clone(),
            granted_abilities: self
                .granted_abilities
                .iter()
                .map(|a| a.map_handles_ref(&mut convert, &mut effect))
                .collect(),
            statics: self.statics.clone(),
            gained_abilities: self.gained_abilities.clone(),
            copy_exceptions: self.copy_exceptions.clone(),
            restrictions: self.restrictions.clone(),
            activation_ban: self.activation_ban,
            token: self.token.clone(),
            plus_one_counters: self.plus_one_counters.clone(),
            loyalty_counters: self.loyalty_counters.clone(),
            loyalty_used_this_turn: self.loyalty_used_this_turn,
            counters: self.counters.clone(),
            characteristics: self.characteristics.clone(),
            names: self.names.clone(),
            marked_damage: self.marked_damage.clone(),
            attack_ready: self.attack_ready,
            handle: convert(&self.handle),
            oracle_id: self.oracle_id.clone(),
            copied_oracle_id: self.copied_oracle_id.clone(),
            owner: self.owner,
            controller: self.controller,
            zone: self.zone,
            designations: self.designations.clone(),
            tapped: self.tapped,
        }
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleEmblem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub owner: PlayerId,
    /// Oracle identity of the face that created the emblem.
    pub creator: String,
    /// Earned ability text, or the quoted grant for an anonymous emblem.
    pub abilities: Vec<String>,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleCommander {
    pub designation: String,
    pub oracle_id: String,
    /// CR 903.8. Tax alone for the owner's next cast from the command zone,
    /// excluding other increases and reductions to the total cost.
    pub next_tax: Quantity,
    pub history: CommanderHistory,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleTarget")]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
pub struct VisibleTarget<O = ObjectHandle> {
    /// CR 608.2b. Absent for a source or other non-target reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legal: Option<bool>,
    pub announced: O,
    pub current: Option<O>,
}
impl<O> VisibleTarget<O> {
    pub fn convert<T: for<'a> From<&'a O>>(self) -> VisibleTarget<T> {
        VisibleTarget {
            legal: self.legal,
            announced: T::from(&self.announced),
            current: self.current.as_ref().map(T::from),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleStackTarget")]
#[serde(bound(deserialize = "H: Deserialize<'de>"))]
pub struct VisibleStackTarget<H = StackHandle> {
    pub legal: bool,
    pub announced: H,
    pub current: Option<H>,
}
impl<H> VisibleStackTarget<H> {
    pub fn map_handles<T>(self, mut convert: impl FnMut(H) -> T) -> VisibleStackTarget<T> {
        VisibleStackTarget {
            legal: self.legal,
            announced: convert(self.announced),
            current: self.current.map(&mut convert),
        }
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "entity", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlayerTargetEntity {
    Player { player: PlayerId },
    Object { object: ObjectHandle },
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "entity", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(rename = "VisibleEntityTarget")]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
pub enum VisibleEntityTarget<O = ObjectHandle> {
    Player { player: PlayerId },
    Object { object: VisibleTarget<O> },
}
impl<O> VisibleEntityTarget<O> {
    pub fn convert<T: for<'a> From<&'a O>>(self) -> VisibleEntityTarget<T> {
        match self {
            Self::Player { player } => VisibleEntityTarget::Player { player },
            Self::Object { object } => VisibleEntityTarget::Object {
                object: object.convert(),
            },
        }
    }
}
/// CR 601.2h, 702.51a, 702.126a: how one object paid a cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum PaidAction {
    Convoke,
    Improvise,
    Discard,
    Exile { from: mtg_contracts::CostCardZone },
    Reveal,
    ReturnToHand,
    Sacrifice,
    Tap,
}

impl From<mtg_contracts::ChosenCostAction> for PaidAction {
    fn from(action: mtg_contracts::ChosenCostAction) -> Self {
        use mtg_contracts::ChosenCostAction as A;
        match action {
            A::Discard => Self::Discard,
            A::Exile { from } => Self::Exile { from },
            A::Reveal => Self::Reveal,
            A::ReturnToHand => Self::ReturnToHand,
            A::Sacrifice => Self::Sacrifice,
            A::Tap => Self::Tap,
        }
    }
}

/// One object a cost used, as it was known when paid. Its successor need
/// not be visible or even exist (CR 400.7, 111.7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, bound(deserialize = "O: Deserialize<'de>"))]
#[schemars(rename = "VisiblePaidObject")]
pub struct VisiblePaidObject<O = ObjectHandle> {
    pub action: PaidAction,
    /// The invocation's own source, which the entry already names.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source: bool,
    /// Absent for the source, and when this viewer had no handle for the
    /// object before the payment moved it (CR 400.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<O>,
    /// Absent while the card stayed hidden or face down (CR 708.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// CR 118.3, 614.1: the counters a cost actually put or removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(
    tag = "on",
    rename_all = "snake_case",
    deny_unknown_fields,
    bound(deserialize = "O: Deserialize<'de>")
)]
#[schemars(rename = "VisiblePaidCounters")]
pub enum VisiblePaidCounters<O = ObjectHandle> {
    Source {
        removed: bool,
        counter: mtg_contracts::kir::CounterKind,
        count: Quantity,
    },
    /// A permanent chosen as the cost was paid.
    Object {
        removed: bool,
        counter: mtg_contracts::kir::CounterKind,
        count: Quantity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        handle: Option<O>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// CR 107.14: the payer's own counters, removed.
    Payer {
        counter: mtg_contracts::kir::PlayerCounterKind,
        count: Quantity,
    },
}

/// What a spell's or ability's cost did, mana excluded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, bound(deserialize = "O: Deserialize<'de>"))]
#[schemars(rename = "VisiblePaidCosts")]
pub struct VisiblePaidCosts<O = ObjectHandle> {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<VisiblePaidObject<O>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counters: Vec<VisiblePaidCounters<O>>,
    /// CR 606.4: the loyalty cost's signed change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loyalty: Option<Quantity>,
    /// CR 119.4, 107.4f: life paid, Phyrexian life included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub life: Option<Quantity>,
}

impl<O> VisiblePaidCosts<O> {
    fn convert<P: for<'a> From<&'a O>>(self) -> VisiblePaidCosts<P> {
        VisiblePaidCosts {
            objects: self
                .objects
                .into_iter()
                .map(|row| VisiblePaidObject {
                    action: row.action,
                    source: row.source,
                    handle: row.handle.as_ref().map(P::from),
                    name: row.name,
                })
                .collect(),
            counters: self
                .counters
                .into_iter()
                .map(|row| match row {
                    VisiblePaidCounters::Source {
                        removed,
                        counter,
                        count,
                    } => VisiblePaidCounters::Source {
                        removed,
                        counter,
                        count,
                    },
                    VisiblePaidCounters::Object {
                        removed,
                        counter,
                        count,
                        handle,
                        name,
                    } => VisiblePaidCounters::Object {
                        removed,
                        counter,
                        count,
                        handle: handle.as_ref().map(P::from),
                        name,
                    },
                    VisiblePaidCounters::Payer { counter, count } => {
                        VisiblePaidCounters::Payer { counter, count }
                    }
                })
                .collect(),
            loyalty: self.loyalty,
            life: self.life,
        }
    }
}

/// CR 601.2b: one announced choice, with the same label and mana as the offer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleChosenCost {
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana: Option<ManaCost>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleCostChange")]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
pub struct VisibleCostChange<O = ObjectHandle> {
    /// CR 400.2: the maker's handle disclosed to this viewer at lock time, if any.
    pub source: Option<O>,
    /// CR 400.7: the maker has since left its zone.
    pub gone: bool,
    /// CR 601.2f, 602.2b: the full change before applying any floor.
    pub change: mtg_contracts::kir::SpellCostChange,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleBound")]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
pub struct VisibleBound<O = ObjectHandle> {
    pub objects: Vec<VisibleTarget<O>>,
    pub amount: Option<Quantity>,
    /// How the chosen object in `objects` was paid (CR 601.2h): discarded,
    /// exiled, tapped. Absent when this viewer sees none of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<CostChoiceAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleStackEntry")]
#[serde(bound(deserialize = "H: Deserialize<'de>, O: Deserialize<'de>, E: Deserialize<'de>"))]
pub struct VisibleStackEntry<H = StackHandle, O = ObjectHandle, E = EffectHandle> {
    /// CR 601.2h, 608.2h: what a spell or activation's payment bound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound: Option<VisibleBound<O>>,
    /// CR 603.2, 603.3b: a trigger's event operands, as its order choice
    /// permitted this viewer when it was put on the stack.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub event_reads: Vec<TriggerEventRead<H, O>>,
    /// CR 601.2f, 602.2b: changes to the spell or activation in lock order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cost_changes: Vec<VisibleCostChange<O>>,
    /// CR 903.8: commander tax included in the locked cost before reductions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid_costs: Option<VisiblePaidCosts<O>>,
    /// Union of chosen modes. Bit zero is the first printed mode.
    /// Absent until modes are announced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_mask: Option<u8>,
    /// Zero-based indices in printed order, including each repeated choice.
    /// Absent until modes are announced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_modes: Option<Vec<u8>>,
    /// CR 700.2: each chosen mode's printed line, in `chosen_modes` order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chosen_mode_labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_additional_costs: Option<Vec<VisibleChosenCost>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Quantity>,
    /// CR 601.2d: the announced share of each target, in target order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub divided: Vec<Quantity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_colors: Vec<HybridPayment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_value: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triggered: Option<VisibleTriggered<H, O, E>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entity_targets: Vec<VisibleEntityTarget<O>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<H>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stack_targets: Vec<VisibleStackTarget<H>>,
    pub spell: Option<O>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability: Option<VisibleAbility<H, O, E>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_targets: Vec<PlayerId>,
    pub controller: PlayerId,
    pub cast_complete: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub copy: bool,
    /// CR 702.34a: this spell was cast from its owner's graveyard for its
    /// flashback cost and is exiled as it leaves the stack.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flashback: bool,
    /// Another card whose static permission was used for this cast (CR 601.2a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_oracle_id: Option<String>,
    /// CR 101.2: a counter effect would leave this spell on the stack.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cant_be_countered: bool,
    pub targets: Vec<VisibleTarget<O>>,
}
impl<H, O, E> VisibleStackEntry<H, O, E> {
    pub fn map_handles<T, P: for<'a> From<&'a O>, F: for<'a> From<&'a E>>(
        self,
        mut convert: impl FnMut(H) -> T,
    ) -> VisibleStackEntry<T, P, F> {
        VisibleStackEntry {
            bound: self.bound.map(|bound| VisibleBound {
                objects: bound.objects.into_iter().map(|t| t.convert()).collect(),
                amount: bound.amount,
                action: bound.action,
            }),
            event_reads: self
                .event_reads
                .into_iter()
                .map(|read| read.map_handles(&mut convert))
                .collect(),
            cost_changes: self
                .cost_changes
                .into_iter()
                .map(|row| VisibleCostChange {
                    source: row.source.as_ref().map(P::from),
                    gone: row.gone,
                    change: row.change,
                })
                .collect(),
            tax: self.tax,
            paid_costs: self.paid_costs.map(VisiblePaidCosts::convert),
            mode_mask: self.mode_mask,
            chosen_modes: self.chosen_modes,
            chosen_mode_labels: self.chosen_mode_labels,
            selected_additional_costs: self.selected_additional_costs,
            x: self.x,
            divided: self.divided,
            hybrid_colors: self.hybrid_colors,
            mana_value: self.mana_value,
            triggered: self.triggered.map(|row| row.map_handles(&mut convert)),
            entity_targets: self
                .entity_targets
                .into_iter()
                .map(|t| t.convert())
                .collect(),
            handle: self.handle.map(&mut convert),
            stack_targets: self
                .stack_targets
                .into_iter()
                .map(|row| row.map_handles(&mut convert))
                .collect(),
            spell: self.spell.as_ref().map(P::from),
            ability: self.ability.map(|row| row.map_handles(&mut convert)),
            player_targets: self.player_targets,
            controller: self.controller,
            cast_complete: self.cast_complete,
            copy: self.copy,
            flashback: self.flashback,
            permission_oracle_id: self.permission_oracle_id,
            cant_be_countered: self.cant_be_countered,
            targets: self.targets.into_iter().map(|t| t.convert()).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleAttacker")]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
pub struct VisibleAttacker<O = ObjectHandle> {
    pub attacker: O,
    pub defender: PlayerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planeswalker: Option<O>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub defender_removed: bool,
    pub blocked: bool,
    pub blockers: Vec<O>,
}
impl<O> VisibleAttacker<O> {
    pub fn convert<T: for<'a> From<&'a O>>(self) -> VisibleAttacker<T> {
        VisibleAttacker {
            attacker: T::from(&self.attacker),
            defender: self.defender,
            planeswalker: self.planeswalker.as_ref().map(T::from),
            defender_removed: self.defender_removed,
            blocked: self.blocked,
            blockers: self.blockers.iter().map(T::from).collect(),
        }
    }
}
/// CR 101.4, 101.4b, 608.2d: the seat that owes a non-priority decision whose
/// existence is public, and the player it is made for (itself unless an
/// APNAP choice among public objects is made for another). `picks` are the
/// choices of that APNAP choice already announced, each with the player it
/// was made for, and `fate`, what the effect that follows does to them
/// (CR 101.4c, 400.2), present only with picks. A decision whose existence
/// is hidden (CR 702.94a) is absent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleChoosing")]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
pub struct VisibleChoosing<O = ObjectHandle> {
    pub chooser: PlayerId,
    pub member: PlayerId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub picks: Vec<(PlayerId, O)>,
    /// CR 101.4b: earlier answers to a public optional action, in turn order,
    /// even if the player has since left. A missing earlier member was not
    /// asked (could not act or left first) and did not decline. The member
    /// being asked and those after them have no answer yet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<(PlayerId, bool)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fate: Option<PickFate>,
    /// CR 601.2g-h, 602.2b, 605.3a, 118.12: the chooser is paying a cost.
    /// Public and the same for every seat; it names no pick or payment.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paying: bool,
}
impl<O> VisibleChoosing<O> {
    pub fn convert<T: for<'a> From<&'a O>>(&self) -> VisibleChoosing<T> {
        VisibleChoosing {
            chooser: self.chooser,
            member: self.member,
            picks: self.picks.iter().map(|(p, o)| (*p, T::from(o))).collect(),
            answers: self.answers.clone(),
            fate: self.fate,
            paying: self.paying,
        }
    }
}
/// CR 708.9: a face-down card revealed as its owner left the game, named by
/// the viewer's handle for that spell or permanent just before it left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevealedFaceDown {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<ObjectHandle>,
    pub owner: PlayerId,
    pub oracle_id: String,
}
/// A remembered public tuck. Position is one-based; memory gives no object
/// handle or authority to inspect or target a card in a hidden library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KnownLibraryPosition {
    pub library_owner: PlayerId,
    pub position: u32,
    pub oracle_id: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PermittedView")]
#[serde(bound(deserialize = "O: Deserialize<'de>"))]
pub struct PermittedView<O = ObjectHandle> {
    /// Identities this seat knows in hands, one row per known copy: those
    /// every player saw (CR 701.20a) and those it alone looked at in
    /// another player's hand (CR 701.20e).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_searched_hand: Vec<(PlayerId, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_library_positions: Vec<KnownLibraryPosition>,
    /// CR 701.20a: library identities revealed while a spell resolves.
    /// A reveal gives neither a position nor an object handle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revealed_library_cards: Vec<(PlayerId, String)>,
    /// CR 708.9: the face-down cards each departed owner revealed as they
    /// left the game, by owner and Oracle identity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revealed_face_down: Vec<RevealedFaceDown>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choosing: Option<VisibleChoosing<O>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<VisibleSetup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<VisibleEffect>,
    /// CR 705, 706: the coins flipped and dice rolled this turn and the
    /// previous one, oldest first, for every seat alike.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub random_outcomes: Vec<RandomOutcome>,
    /// CR 701.38a: the votes held this turn and the previous one, oldest
    /// first, for every seat alike; each shows its ballots as they are cast.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub votes: Vec<Vote>,
    /// CR 114.2, 400.2: public command-zone emblems in creation order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emblems: Vec<VisibleEmblem>,
    pub combat: Vec<VisibleAttacker<O>>,
    pub viewer: PlayerId,
    pub active: Option<PlayerId>,
    pub turn_owner: PlayerId,
    pub turn: TurnState,
    pub live_turn_order: Vec<PlayerId>,
    pub commanders: Vec<VisibleCommander>,
    pub priority: Option<PlayerId>,
    /// CR 117.4. Consecutive passes in priority order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passed: Vec<PlayerId>,
    pub players: Vec<VisiblePlayer>,
    pub objects: Vec<VisibleObject>,
    pub stack: Vec<VisibleStackEntry>,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_context: Option<DecisionContext>,
    pub observation_version: u32,
    pub view: PermittedView,
    pub decision: Option<Decision<Viewer>>,
}

pub(crate) fn quantity_is_zero(value: &Quantity) -> bool {
    *value == Quantity::zero()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Beginning,
    PrecombatMain,
    Combat,
    PostcombatMain,
    Ending,
}
impl Phase {
    const PRINTED: [Self; 5] = [
        Self::Beginning,
        Self::PrecombatMain,
        Self::Combat,
        Self::PostcombatMain,
        Self::Ending,
    ];
    /// CR 501-505, 511-512: the step or main phase that begins this phase.
    pub fn first_step(self) -> TurnStep {
        match self {
            Self::Beginning => TurnStep::Untap,
            Self::PrecombatMain => TurnStep::PrecombatMain,
            Self::Combat => TurnStep::BeginningCombat,
            Self::PostcombatMain => TurnStep::PostcombatMain,
            Self::Ending => TurnStep::End,
        }
    }
    /// CR 500.1: the printed phase after this one; the ending phase is
    /// followed by the next turn's beginning phase.
    pub fn printed_successor(self) -> Self {
        let index = Self::PRINTED.iter().position(|phase| *phase == self);
        Self::PRINTED[index.map_or(0, |index| (index + 1) % Self::PRINTED.len())]
    }
}
/// CR 500.8: a phase of the current turn; `added` when an effect created it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnPhase {
    pub phase: Phase,
    pub added: bool,
}
/// CR 500.1, 500.8: the phases of the current turn that have begun, the
/// current one last, and the added phases still to come, the next first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhaseSchedule {
    pub begun: Vec<TurnPhase>,
    pub to_come: Vec<Phase>,
}
impl PhaseSchedule {
    /// The printed phases of a turn through the one that holds `step`.
    pub fn printed_through(step: TurnStep) -> Self {
        let last = step.phase();
        let count = Phase::PRINTED
            .iter()
            .position(|phase| *phase == last)
            .unwrap_or(0)
            + 1;
        Self {
            begun: Phase::PRINTED[..count]
                .iter()
                .map(|phase| TurnPhase {
                    phase: *phase,
                    added: false,
                })
                .collect(),
            to_come: vec![],
        }
    }
    /// The index of the current phase in `begun`.
    pub fn current(&self) -> usize {
        self.begun.len().saturating_sub(1)
    }
    /// CR 505.1b: how many main phases of this turn have begun.
    pub fn main_phases(&self) -> usize {
        self.begun
            .iter()
            .filter(|entry| matches!(entry.phase, Phase::PrecombatMain | Phase::PostcombatMain))
            .count()
    }
    /// How many combat phases of this turn have begun.
    pub fn combats(&self) -> usize {
        self.begun
            .iter()
            .filter(|entry| entry.phase == Phase::Combat)
            .count()
    }
}
// Steps in their chronological order within one phase.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TurnStep {
    Untap,
    Upkeep,
    Draw,
    PrecombatMain,
    BeginningCombat,
    DeclareAttackers,
    DeclareBlockers,
    FirstStrikeDamage,
    CombatDamage,
    EndCombat,
    PostcombatMain,
    End,
    Cleanup,
}
impl TurnStep {
    pub fn phase(self) -> Phase {
        match self {
            Self::Untap | Self::Upkeep | Self::Draw => Phase::Beginning,
            Self::PrecombatMain => Phase::PrecombatMain,
            Self::BeginningCombat
            | Self::DeclareAttackers
            | Self::DeclareBlockers
            | Self::FirstStrikeDamage
            | Self::CombatDamage
            | Self::EndCombat => Phase::Combat,
            Self::PostcombatMain => Phase::PostcombatMain,
            Self::End | Self::Cleanup => Phase::Ending,
        }
    }
    pub fn next_step(self) -> Self {
        match self {
            Self::Untap => Self::Upkeep,
            Self::Upkeep => Self::Draw,
            Self::Draw => Self::PrecombatMain,
            Self::PrecombatMain => Self::BeginningCombat,
            Self::BeginningCombat => Self::DeclareAttackers,
            Self::DeclareAttackers => Self::DeclareBlockers,
            Self::DeclareBlockers => Self::CombatDamage,
            Self::FirstStrikeDamage => Self::CombatDamage,
            Self::CombatDamage => Self::EndCombat,
            Self::EndCombat => Self::PostcombatMain,
            Self::PostcombatMain => Self::End,
            Self::End => Self::Cleanup,
            Self::Cleanup => Self::Untap,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnState {
    pub number: u64,
    pub step: TurnStep,
    pub lands_played: u32,
    pub schedule: PhaseSchedule,
}
impl TurnState {
    /// A turn at `step` that has had only its printed phases.
    pub fn new(number: u64, step: TurnStep) -> Self {
        Self {
            number,
            step,
            lands_played: 0,
            schedule: PhaseSchedule::printed_through(step),
        }
    }
    /// Step beginnings in strict game order: turn, phase of the turn, step.
    pub fn position(&self) -> (u64, usize, TurnStep) {
        (self.number, self.schedule.current(), self.step)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VisibleSetupPhase {
    Declare,
    Bottom,
    /// CR 103.6: players take opening-hand actions. Names no player, so no
    /// seat learns who is asked or who holds such a card.
    OpeningActions,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleSetupPlayer {
    pub player: PlayerId,
    pub kept: bool,
    /// Accepted declaration rule-steps, including the current round before redraw.
    pub mulligans_taken: u8,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleSetup {
    pub round: u8,
    pub phase: VisibleSetupPhase,
    pub players: Vec<VisibleSetupPlayer>,
}
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DecisionSourceKind {
    Spell,
    Activated,
    Triggered,
    ManaAbility,
    Effect,
}
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct DecisionSource {
    pub kind: DecisionSourceKind,
    pub oracle_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability: Option<u32>,
    pub text: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionInstruction {
    pub source_block: u32,
    pub text: String,
}
fn true_only_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "boolean", "const": true})
}

/// CR 705.2: a face of a coin.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CoinFace {
    Heads,
    Tails,
}

/// One coin of a flip instruction (CR 705.1-705.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FlippedCoin {
    /// The natural face that landed. An effect that states the result
    /// (CR 705.3) never redefines it.
    pub heads: bool,
    /// CR 705.2: the flipper's call, present when the flip is called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<CoinFace>,
    /// Present when the flip has a winner (CR 705.2, 705.3): whether the
    /// flipper won it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub won: Option<bool>,
}

/// One die of a roll instruction (CR 706.1-706.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RolledDie {
    /// CR 706.1a: the die has `sides` equally likely faces, 1 to `sides`.
    pub sides: u32,
    /// CR 706.2: the natural result, the face that landed. A later modifier
    /// or ignored roll never redefines it.
    pub natural: u32,
}

/// The source of a random outcome as this viewer may know it, captured as
/// the outcome happened. A face-down source has no `oracle_id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RandomOutcomeSource {
    pub kind: DecisionSourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability: Option<u32>,
    /// Present exactly when `object` has no row in this view.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schemars(schema_with = "true_only_schema")]
    pub gone: bool,
}

/// One resolved random instruction, public to every seat. `id` is unique
/// in the game and never reused; `turn` is the turn it happened in.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RandomOutcome {
    /// CR 705: one flip instruction and the coins it flipped.
    Coin {
        id: u64,
        turn: u64,
        player: PlayerId,
        source: RandomOutcomeSource,
        coins: Vec<FlippedCoin>,
    },
    /// CR 706: one roll instruction and the dice it rolled, in roll order.
    Dice {
        id: u64,
        turn: u64,
        player: PlayerId,
        source: RandomOutcomeSource,
        dice: Vec<RolledDie>,
    },
}

/// CR 701.38a: one vote, public to every seat. `id` is unique in the game
/// and never reused; `turn` is the turn it happened in. `options` are the
/// words voted between, and `ballots` the votes cast so far in voting order;
/// a voter who left the game before their turn to vote has none (CR 800.4a).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Vote {
    pub id: u64,
    pub turn: u64,
    pub source: RandomOutcomeSource,
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ballots: Vec<Ballot>,
}

/// One vote cast: `choice` indexes the vote's `options`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ballot {
    pub voter: PlayerId,
    pub choice: u32,
}

/// The exact object publicly bound to a granted trigger.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct TriggerSourceRef {
    pub object: ObjectHandle,
    /// Present exactly when the former handle has no row in this view.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schemars(schema_with = "true_only_schema")]
    pub gone: bool,
}

/// An event operand read by a trigger, as permitted for the chooser.
#[mtg_de::via_value]
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[serde(bound(deserialize = "H: Deserialize<'de>, O: Deserialize<'de>"))]
#[schemars(rename = "TriggerEventRead")]
pub enum TriggerEventRead<H = StackHandle, O = ObjectHandle> {
    Object {
        role: mtg_contracts::kir::EventObjectRole,
        object: O,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[schemars(schema_with = "true_only_schema")]
        gone: bool,
    },
    Player {
        role: mtg_contracts::kir::EventPlayerRole,
        player: PlayerId,
    },
    Amount {
        amount: Quantity,
    },
    Stack {
        stack: H,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[schemars(schema_with = "true_only_schema")]
        gone: bool,
    },
}
impl<H, O> TriggerEventRead<H, O> {
    pub fn map_handles<T, P: for<'a> From<&'a O>>(
        self,
        convert: impl FnOnce(H) -> T,
    ) -> TriggerEventRead<T, P> {
        match self {
            Self::Object { role, object, gone } => TriggerEventRead::Object {
                role,
                object: P::from(&object),
                gone,
            },
            Self::Player { role, player } => TriggerEventRead::Player { role, player },
            Self::Amount { amount } => TriggerEventRead::Amount { amount },
            Self::Stack { stack, gone } => TriggerEventRead::Stack {
                stack: convert(stack),
                gone,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChoiceGroup {
    /// Candidate index of the first copy, never a substitute for a member's answer.
    pub first: u32,
    pub count: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CandidateLabel {
    /// Printed card as last known, or its revealed front face if it left the battlefield face down (CR 701.50b, 708.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub departed_oracle_id: Option<String>,
    /// Creator of a departed token, as shown on the live token. Prefer departed_oracle_id for copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub departed_creator_oracle_id: Option<String>,
    /// None for no card list or if the decider cannot identify every card.
    /// An empty pile is Some([]) (CR 700.3d).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objects: Option<Vec<ObjectHandle>>,
    /// Nonmana terms of the graveyard route or permission, excluding the
    /// spell's own additional costs (CR 601.2f, 118.8).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terms: Vec<String>,
    /// Card supplying the static cast permission, including a card's own permission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_oracle_id: Option<String>,
    /// The exact offered effect and damage occurrence, in the deciding seat's space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit: Option<Box<VisibleDamageEffectCandidate>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana: Option<ManaCost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ordinal: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<ChoiceGroup>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<DecisionSource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub event_reads: Vec<TriggerEventRead>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "TriggerSourceRef")]
    pub trigger_source: Option<TriggerSourceRef>,
}
/// Orientation of the submitted order, including complete cost permutations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrderDirection {
    TopFirst,
    BottomGroupTopFirst,
    ResolvesLastFirst,
    PaidFirst,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OriginalTarget {
    /// Absent for another player. Use that seat's displayed name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// A keep choice only when this index is offered in this slot (CR 115.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<StackHandle>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlotLabel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<OriginalTarget>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// CR 508.1d: the attack requirements on this slot's creature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclarationProduction {
    pub activate: String,
    pub finish: String,
    /// Finish abandons this declaration instead of advancing to spending.
    pub exit: bool,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionContext {
    /// This seat’s current handle for the object the question concerns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<ObjectHandle>,
    pub name: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<SlotLabel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<OrderDirection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submit: Option<String>,
    /// Label of the checked answer with every selection empty, distinct from Decline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel: Option<String>,
    /// Only for producing mana during an attack or block declaration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub production: Option<DeclarationProduction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<DecisionSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction: Option<DecisionInstruction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<CandidateLabel>,
    /// Progress through a multi-object cost (CR 601.2h) or an unconditional repeat (CR 608.2c).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<DecisionProgress>,
}
/// Objects chosen or passes completed before this decision, out of the fixed total.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionProgress {
    pub chosen: u32,
    pub total: u32,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleToken {
    pub name: String,
    pub keywords: Vec<KeywordAbility>,
    /// CR 111.3, 111.10, 613.1f: a face-up battlefield recipe token
    /// whose printed abilities still match and have no static or triggered
    /// rows. Keywords are separate (`keywords`), as are granted abilities.
    /// Absence gives no proof.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    /// Identifies the checked predefined template (CR 111.10) when the token's whole
    /// recipe is the template's, all active printed abilities equal it, including
    /// costs and output, and it prints a mana ability. Omitted means unproved. This identifies
    /// abilities. Read the object row for usability and use the existing token
    /// identity for display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "mtg_contracts::PredefinedToken")]
    pub mana_template: Option<mtg_contracts::PredefinedToken>,
    /// The printed card whose Related Card Objects list this recipe token
    /// (Scryfall `all_parts`, https://scryfall.com/docs/api/cards#related-card-objects),
    /// so a client can show that token printing. Omitted for a copy of a card
    /// (see `copied_oracle_id`), a face-down token, or no known creator.
    /// Display only (CR 203.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator_oracle_id: Option<String>,
}
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "zone", rename_all = "snake_case", deny_unknown_fields)]
pub enum Zone {
    Battlefield,
    Hand { owner: PlayerId },
    Graveyard { owner: PlayerId },
    Library { owner: PlayerId },
    Command { owner: PlayerId },
    Exile,
    Stack,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommanderHistory {
    pub owner: PlayerId,
    pub color_identity: Vec<Color>,
    #[serde(deserialize_with = "player_quantity_map")]
    pub command_casts: BTreeMap<PlayerId, Quantity>,
    #[serde(deserialize_with = "player_quantity_map")]
    pub combat_damage: BTreeMap<PlayerId, Quantity>,
}
// JSON object keys are strings. Internally tagged publication/IPC enums
// deserialize buffered Content, which cannot decode a string as the numeric
// scalar inside PlayerId. Adapt these map KEYS only; PlayerId values remain
// numeric. Serialization and JsonSchema still use the original field types.
pub(super) fn player_quantity_map<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<PlayerId, Quantity>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct PlayerQuantities;
    impl<'de> serde::de::Visitor<'de> for PlayerQuantities {
        type Value = BTreeMap<PlayerId, Quantity>;
        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a map with canonical decimal u8 player keys")
        }
        fn visit_map<M>(self, mut map: M) -> Result<Self::Value, M::Error>
        where
            M: serde::de::MapAccess<'de>,
        {
            let mut result = BTreeMap::new();
            while let Some((key, quantity)) = map.next_entry::<String, Quantity>()? {
                let player = key
                    .parse::<u8>()
                    .map_err(|_| serde::de::Error::custom("invalid player history map key"))?;
                if key != player.to_string() {
                    return Err(serde::de::Error::custom(
                        "noncanonical player history map key",
                    ));
                }
                if result.insert(PlayerId(player), quantity).is_some() {
                    return Err(serde::de::Error::custom("duplicate player history map key"));
                }
            }
            Ok(result)
        }
    }
    deserializer.deserialize_map(PlayerQuantities)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerStatus {
    Live,
    Left,
}
/// The intrinsic ability for a basic land type, an index into this source's
/// printed mana abilities, or a mana ability a battlefield static grants it
/// now, named by its grant (`VisibleObject::granted_abilities`, CR 113.10a).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "ability", rename_all = "snake_case", deny_unknown_fields)]
#[serde(bound(deserialize = "O: Deserialize<'de>, E: Deserialize<'de>"))]
#[schemars(rename = "ManaAbilityIdentity")]
pub enum ManaAbilityIdentity<O = ObjectHandle, E = EffectHandle> {
    Intrinsic { color: Color },
    Printed { index: u32 },
    Granted { grant: GrantedAbilityId<O, E> },
}
impl<O, E> ManaAbilityIdentity<O, E> {
    pub fn map_handles<T, F>(
        self,
        convert: impl FnOnce(O) -> T,
        effect: impl FnOnce(E) -> F,
    ) -> ManaAbilityIdentity<T, F> {
        match self {
            Self::Intrinsic { color } => ManaAbilityIdentity::Intrinsic { color },
            Self::Printed { index } => ManaAbilityIdentity::Printed { index },
            Self::Granted { grant } => ManaAbilityIdentity::Granted {
                grant: grant.map_handles(convert, effect),
            },
        }
    }
}

/// CR 602.1, 602.2: the activated ability an action activates or a stack
/// item came from: an index into its source's printed activated abilities,
/// an activated ability a battlefield static or a resolved effect grants
/// it, named by its grant (`VisibleObject::granted_abilities`, CR 113.10a),
/// or one its copiable values gained from a copy exception, an index into
/// `VisibleObject::gained_abilities` (CR 707.9a). A gained ability is part
/// of the copiable values (layer 1), not a grant (layer 6); only an action
/// names one, and its stack item names the defining activation or exception.
#[mtg_de::via_value]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "ability", rename_all = "snake_case", deny_unknown_fields)]
#[serde(bound(deserialize = "O: Deserialize<'de>, E: Deserialize<'de>"))]
#[schemars(rename = "ActivatedAbilityIdentity")]
pub enum ActivatedAbilityIdentity<O = ObjectHandle, E = EffectHandle> {
    Printed {
        index: u32,
    },
    Granted {
        grant: GrantedAbilityId<O, E>,
    },
    Gained {
        index: u32,
    },
    /// CR 113.7a: the stack retains the quote's position on its defining face.
    Exception {
        static_index: u32,
        exception_index: u32,
    },
}
impl<O, E> ActivatedAbilityIdentity<O, E> {
    /// The printed index this identity names.
    pub fn printed_index(&self) -> Option<u32> {
        match self {
            Self::Printed { index } => Some(*index),
            Self::Granted { .. } | Self::Gained { .. } | Self::Exception { .. } => None,
        }
    }
    /// The grant this identity names.
    pub fn granted(&self) -> Option<&GrantedAbilityId<O, E>> {
        match self {
            Self::Granted { grant } => Some(grant),
            Self::Printed { .. } | Self::Gained { .. } | Self::Exception { .. } => None,
        }
    }
    pub fn map_handles<T, F>(
        self,
        convert: impl FnOnce(O) -> T,
        effect: impl FnOnce(E) -> F,
    ) -> ActivatedAbilityIdentity<T, F> {
        match self {
            Self::Printed { index } => ActivatedAbilityIdentity::Printed { index },
            Self::Gained { index } => ActivatedAbilityIdentity::Gained { index },
            Self::Exception {
                static_index,
                exception_index,
            } => ActivatedAbilityIdentity::Exception {
                static_index,
                exception_index,
            },
            Self::Granted { grant } => ActivatedAbilityIdentity::Granted {
                grant: grant.map_handles(convert, effect),
            },
        }
    }
    pub fn try_map_handles<T, F, X>(
        self,
        convert: impl FnOnce(O) -> Result<T, X>,
        effect: impl FnOnce(E) -> Result<F, X>,
    ) -> Result<ActivatedAbilityIdentity<T, F>, X> {
        Ok(match self {
            Self::Printed { index } => ActivatedAbilityIdentity::Printed { index },
            Self::Gained { index } => ActivatedAbilityIdentity::Gained { index },
            Self::Exception {
                static_index,
                exception_index,
            } => ActivatedAbilityIdentity::Exception {
                static_index,
                exception_index,
            },
            Self::Granted { grant } => ActivatedAbilityIdentity::Granted {
                grant: grant.try_map_handles(convert, effect)?,
            },
        })
    }
}

/// CR 113.10a, 613.1f: a granted ability named by its grant, never by a
/// position in the recipient's current list, so another grant leaving
/// never renames it.
/// - `Static`: the granting object, the index of its printed static
///   ability and that static's change. Once the grantor leaves, its handle
///   no longer resolves.
/// - `Effect`: a resolved continuous effect (CR 611.2c), the grant step
///   of the face whose instruction created it, and that step's change.
///   Once the effect ends, its handle no longer resolves; an ability on the
///   stack still stands alone (CR 113.7a).
#[mtg_de::via_value]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "grant", rename_all = "snake_case", deny_unknown_fields)]
#[serde(bound(deserialize = "O: Deserialize<'de>, E: Deserialize<'de>"))]
#[schemars(rename = "GrantedAbilityId")]
pub enum GrantedAbilityId<O = ObjectHandle, E = EffectHandle> {
    Static {
        grantor: O,
        static_ability: u32,
        change: u32,
    },
    Effect {
        effect: E,
        step: u32,
        change: u32,
    },
}
impl<O, E> GrantedAbilityId<O, E> {
    /// The granting object of a static's grant.
    pub fn grantor(&self) -> Option<&O> {
        match self {
            Self::Static { grantor, .. } => Some(grantor),
            Self::Effect { .. } => None,
        }
    }
    pub fn map_handles<T, F>(
        self,
        convert: impl FnOnce(O) -> T,
        effect: impl FnOnce(E) -> F,
    ) -> GrantedAbilityId<T, F> {
        match self {
            Self::Static {
                grantor,
                static_ability,
                change,
            } => GrantedAbilityId::Static {
                grantor: convert(grantor),
                static_ability,
                change,
            },
            Self::Effect {
                effect: id,
                step,
                change,
            } => GrantedAbilityId::Effect {
                effect: effect(id),
                step,
                change,
            },
        }
    }
    pub fn map_handles_ref<T, F>(
        &self,
        convert: impl FnOnce(&O) -> T,
        effect: impl FnOnce(&E) -> F,
    ) -> GrantedAbilityId<T, F> {
        match self {
            Self::Static {
                grantor,
                static_ability,
                change,
            } => GrantedAbilityId::Static {
                grantor: convert(grantor),
                static_ability: *static_ability,
                change: *change,
            },
            Self::Effect {
                effect: id,
                step,
                change,
            } => GrantedAbilityId::Effect {
                effect: effect(id),
                step: *step,
                change: *change,
            },
        }
    }
    pub fn try_map_handles<T, F, X>(
        self,
        convert: impl FnOnce(O) -> Result<T, X>,
        effect: impl FnOnce(E) -> Result<F, X>,
    ) -> Result<GrantedAbilityId<T, F>, X> {
        Ok(match self {
            Self::Static {
                grantor,
                static_ability,
                change,
            } => GrantedAbilityId::Static {
                grantor: convert(grantor)?,
                static_ability,
                change,
            },
            Self::Effect {
                effect: id,
                step,
                change,
            } => GrantedAbilityId::Effect {
                effect: effect(id)?,
                step,
                change,
            },
        })
    }
}

/// One printed static line of an object: `index` is the first of the
/// object's static abilities that line printed (`EffectKey::StaticAbility`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleStatic {
    pub index: u32,
    pub text: String,
}

/// One ability a battlefield static or a resolved effect grants an object
/// (CR 113.10a, 613.1f): its grant and the ability itself. The ability is
/// published because a grantor need not have a catalog Oracle ID: a token
/// copy (CR 111.1, 707.2) publishes none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[serde(bound(deserialize = "O: Deserialize<'de>, E: Deserialize<'de>"))]
#[schemars(rename = "VisibleGrantedAbility")]
pub struct VisibleGrantedAbility<O = ObjectHandle, E = EffectHandle> {
    pub id: GrantedAbilityId<O, E>,
    pub ability: mtg_contracts::kir::GrantedAbility,
    /// CR 113.10a: the granting line, named by its grantor, as the decision
    /// labels show it. Absent when the grantor has no printed line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}
impl<O, E> VisibleGrantedAbility<O, E> {
    pub fn map_handles<T, F>(
        self,
        convert: impl FnOnce(O) -> T,
        effect: impl FnOnce(E) -> F,
    ) -> VisibleGrantedAbility<T, F> {
        VisibleGrantedAbility {
            id: self.id.map_handles(convert, effect),
            ability: self.ability,
            text: self.text,
        }
    }
    pub fn map_handles_ref<T, F>(
        &self,
        convert: impl FnOnce(&O) -> T,
        effect: impl FnOnce(&E) -> F,
    ) -> VisibleGrantedAbility<T, F> {
        VisibleGrantedAbility {
            id: self.id.map_handles_ref(convert, effect),
            ability: self.ability.clone(),
            text: self.text.clone(),
        }
    }
}

/// CR 707.9a: where a copy-gained ability is defined on its face.
#[mtg_de::via_value]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GainedAbilityLocation {
    Printed {
        index: u32,
    },
    Exception {
        static_index: u32,
        exception_index: u32,
    },
}

/// CR 707.9a: a copy-gained ability and the quoted text, when present.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleGainedAbility")]
pub struct VisibleGainedAbility {
    pub oracle_id: String,
    #[serde(default, skip_serializing_if = "CardFace::is_front")]
    pub face: CardFace,
    pub location: GainedAbilityLocation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct PlayerId(pub u8);
impl From<&ObjectHandle> for ObjectHandle {
    fn from(handle: &Self) -> Self {
        handle.clone()
    }
}
impl From<&StackHandle> for StackHandle {
    fn from(handle: &Self) -> Self {
        handle.clone()
    }
}
impl From<&EffectHandle> for EffectHandle {
    fn from(handle: &Self) -> Self {
        handle.clone()
    }
}

/// CR 608.2a–b, 701.6a–b. Removed includes spells returned without being countered.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "result", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleStackOutcome {
    Resolved,
    Countered {
        by: StackHandle,
    },
    Fizzled,
    Removed,
    /// CR 603.3d, 734.1: placement failed or the announcement was reversed.
    Withdrawn,
}

/// CR 614.1a, 616.1: the replacements that sent a move elsewhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleMoveReplacement {
    pub proposed: Zone,
    pub by: Vec<VisibleMoveReason>,
}

/// CR 122.1h finality, 702.84a leave-to-exile, 903.9b commander; any other
/// effect names its source only when this viewer can see it.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "reason", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleMoveReason {
    Finality,
    ExileOnLeave,
    Commander,
    Effect {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
    },
}

/// One declared attacker and what it attacks (CR 508.1b).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleAttack {
    pub attacker: ObjectHandle,
    pub defender: PlayerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planeswalker: Option<ObjectHandle>,
}

/// One declared blocker and one attacker it blocks (CR 509.1a).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleBlock {
    pub blocker: ObjectHandle,
    pub attacker: ObjectHandle,
}

/// The keyword action a [`VisibleTableEvent::KeywordAction`] completed
/// (CR 701.1).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "keyword", rename_all = "snake_case", deny_unknown_fields)]
pub enum TableKeywordAction {
    /// CR 701.17a-b: `count` cards actually left the library, which is fewer
    /// than instructed when the library ran out.
    Mill {
        count: u32,
    },
    Surveil,
    /// CR 701.22a, 701.22d: the public count of cards the scry looked at,
    /// fewer than instructed when the library ran out. Never the cards.
    Scry {
        looked: u32,
    },
    Explore,
    Connive,
    Tempt,
    ManifestDread,
}

impl From<mtg_contracts::kir::KeywordAction> for TableKeywordAction {
    fn from(action: mtg_contracts::kir::KeywordAction) -> Self {
        use mtg_contracts::kir::KeywordAction as Kir;
        match action {
            Kir::Surveil => Self::Surveil,
            Kir::Explore => Self::Explore,
            Kir::Connive => Self::Connive,
            Kir::Tempt => Self::Tempt,
            Kir::ManifestDread => Self::ManifestDread,
        }
    }
}

/// What kept a permanent on the battlefield when it would have been
/// destroyed: regeneration (CR 701.19a-b), a shield counter (122.1c),
/// indestructible (702.12b), or its Aura destroyed instead (702.89a), named
/// when this seat has a handle for it.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleDestructionBy {
    Regenerated,
    ShieldCounter,
    Indestructible,
    AuraDestroyed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        aura: Option<ObjectHandle>,
    },
}

/// CR 700.3: each seat sees the size, only seats shown the pool see oracle ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisiblePile {
    pub count: u32,
    pub cards: Vec<String>,
}

/// What settled the results after a [`VisibleTableEvent::Batch`]. A cause whose
/// stack object has no handle for this seat is `other`.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleBatchCause {
    /// CR 608.2: an instruction or the completion of the resolving `stack`
    /// object, costs paid as it resolves included, mana abilities used to
    /// pay them too (CR 605.3a).
    Resolution { stack: StackHandle },
    /// CR 601.2h, 602.2b: a cost of the spell or ability `stack`.
    Cost { stack: StackHandle },
    /// CR 508-510: combat damage, or a declaration and its costs.
    Combat,
    /// CR 704.3, 903.9a: state-based actions and a commander's return.
    StateBased,
    /// CR 502, 504.1, 505.4, 514: a turn-based action or the turn moving on.
    Turn,
    /// No cause given; never "caused by what came before". Land plays,
    /// casting reversals and mana abilities read so, unless they pay for a
    /// resolving object's cost (then `resolution`).
    Other,
}

/// CR 401.4: an end of a library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LibraryEnd {
    Top,
    Bottom,
}

/// Cosmetic events local to one viewer's delta, in rules order.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleTableEvent {
    /// The cause of the results after it, until the next `batch` or the end of
    /// this delivery's events; the same cause may repeat. `pushed`,
    /// `resolving`, `optional_answered`, `departed`, `revealed`, `piles_separated` and
    /// `pile_chosen` stand on their own: a `batch` says nothing about them and
    /// they do not end it. Sent only before a result this seat sees,
    /// or when a continuous effect begins.
    Batch {
        cause: VisibleBatchCause,
    },
    /// CR 602.2a, 603.3: the viewer's stack identity at announcement.
    /// Targets and costs may still be undecided.
    Pushed {
        handle: StackHandle,
        controller: PlayerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spell: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ability: Option<Box<VisibleAbility>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        triggered: Option<Box<VisibleTriggered>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        copy: bool,
    },
    Resolving {
        handle: StackHandle,
        passed: Vec<PlayerId>,
    },
    /// CR 608.2d: a player answered an optional effect or payment during resolution.
    /// A draw count above zero is a yes. Skipped players raise no event.
    /// Only the chooser receives an answer under a private look (CR 402.3, 701.20e).
    OptionalAnswered {
        /// Public words of the chosen instruction, when safe to name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer: Option<String>,
        player: PlayerId,
        accepted: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<StackHandle>,
    },
    Departed {
        handle: StackHandle,
        outcome: VisibleStackOutcome,
        destination: Option<Zone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        successor: Option<ObjectHandle>,
    },
    /// `oracle_id` names the card only when it was shown to this viewer as it
    /// moved (CR 701.20a, 701.20e, 708.9). Into a library it names only a
    /// permanent that was face down, to every seat (CR 708.9), and several at
    /// once come in no library order (CR 401.4). The move may then have
    /// neither handle. `position` is the end a card put into a library went
    /// to, absent unless proven: never after a shuffle of that library in
    /// the same batch, nor when a replacement sent it there.
    Moved {
        from: Zone,
        to: Zone,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        successor: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oracle_id: Option<String>,
        /// CR 701.21a: the permanent was sacrificed, also when a
        /// replacement sent it somewhere other than its owner's graveyard.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        sacrificed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replaced: Option<VisibleMoveReplacement>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<LibraryEnd>,
    },
    /// CR 401.4: `count` cards already in `owner`'s library were put on its
    /// `end`. `cards` names, by oracle id and sorted, only those this seat
    /// was already shown; never the order they went in.
    LibraryPlaced {
        owner: PlayerId,
        end: LibraryEnd,
        count: u32,
        cards: Vec<String>,
    },
    /// CR 701.24a: `player` shuffled their library during play.
    Shuffled {
        player: PlayerId,
    },
    /// CR 701.26a-b: permanents one event tapped or untapped, in this seat's
    /// handle order. The untap step, an attack's own taps (508.1f) and a
    /// mana ability's own {T} send none.
    TapChanged {
        objects: Vec<ObjectHandle>,
        tapped: bool,
    },
    TokenCreated {
        creator: PlayerId,
        object: ObjectHandle,
    },
    /// CR 723.3c: the controller of a prepared permanent creates its copy in exile.
    PrepareCopyCreated {
        creator: PlayerId,
        object: ObjectHandle,
        source: ObjectHandle,
    },
    CountersChanged {
        holder: PlayerTargetEntity,
        counter: mtg_contracts::kir::CounterKind,
        previous: Quantity,
        current: Quantity,
    },
    /// CR 120.4b, 120.8: one hit of damage actually dealt, after replacement
    /// and prevention, before the results it is processed into (120.4c).
    /// `source` is absent for a source in a hidden zone or without a handle
    /// for this seat; `oracle_id` names its card only beside `source`, and
    /// never a face-down one (CR 708.2).
    DamageDealt {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oracle_id: Option<String>,
        controller: PlayerId,
        recipient: PlayerTargetEntity,
        amount: Quantity,
        combat: bool,
    },
    /// CR 615.1a, 120.8: one hit a prevention applied to, partly or fully,
    /// with the summed amount prevented and the recipient it applied to.
    /// The source and recipient are named as in `damage_dealt`.
    DamagePrevented {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oracle_id: Option<String>,
        controller: PlayerId,
        recipient: PlayerTargetEntity,
        amount: Quantity,
        combat: bool,
    },
    /// CR 701.8, 614.8: a permanent that would have been destroyed stayed
    /// on the battlefield. Handle only: a face-down one stays unnamed.
    DestructionReplaced {
        object: ObjectHandle,
        by: VisibleDestructionBy,
    },
    /// CR 110.2, 613.1b: one change of a permanent's controller, in the
    /// batch that caused it. Handle only: a face-down one stays unnamed.
    ControlChanged {
        object: ObjectHandle,
        previous: PlayerId,
        controller: PlayerId,
    },
    /// CR 702.26b, 702.26g: permanents that phased out together in place,
    /// attachments included. Handles only: a face-down one stays unnamed.
    PhasedOut {
        objects: Vec<ObjectHandle>,
    },
    /// CR 702.26c, 502.1: permanents that phased in together, in their
    /// controller's untap step.
    PhasedIn {
        objects: Vec<ObjectHandle>,
    },
    /// CR 707.2: a resolved effect made `object` a copy of the printed card
    /// `copied_oracle_id` names. None for face-down or recipe-token values, or
    /// when `object` is face down to this seat. Entering as a copy (CR 707.5)
    /// is the move's own and sends none.
    BecameCopy {
        object: ObjectHandle,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copied_oracle_id: Option<String>,
    },
    Drawn {
        player: PlayerId,
        count: Quantity,
    },
    LifeChanged {
        player: PlayerId,
        previous: Quantity,
        current: Quantity,
    },
    /// CR 508.1: the attack declaration, in declaration order, before any
    /// trigger it causes. Creatures put onto the battlefield attacking never
    /// "attacked" (CR 508.4) and appear in none. `combat` in the view stays
    /// the authority; this event only places and attributes log lines.
    AttackersDeclared {
        attacks: Vec<VisibleAttack>,
    },
    /// CR 509.1: one block declaration, one row per blocker and attacker it
    /// blocks. Blocks by effect are not declared (CR 509.4) and appear in
    /// none. `combat` in the view stays the authority.
    BlockersDeclared {
        blocks: Vec<VisibleBlock>,
    },
    /// CR 701.20a, 701.20c, 701.20e, 708.9: `player`'s cards shown from
    /// `from`, named only by oracle id, once per reveal action, again on a
    /// repeat. Every seat gets a reveal; a look at another player's hand or
    /// library reaches the looker alone (`looked`, 701.20e). A player's own
    /// private looks emit nothing. Like every event it is absent from resume
    /// reads, from seats whose view did not change, from replayed rows and
    /// from a view too large to carry it, so no reveal is guaranteed here.
    Revealed {
        player: PlayerId,
        from: Zone,
        cards: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
        looked: bool,
    },
    /// CR 701.17a, 701.50a: `player` completed `action`, after the moves it
    /// made. `objects` are this seat's handles, in its handle order: the
    /// milled cards in whatever public zone they reached (701.17c), the
    /// permanent that explored or connived (possibly only its convoke
    /// receipt handle after departure), or the chosen Ring-bearer. One
    /// without a handle for this seat is dropped, so a mill's `count` can
    /// exceed them. A mill that moved no card is not sent.
    KeywordAction {
        player: PlayerId,
        action: TableKeywordAction,
        objects: Vec<ObjectHandle>,
    },
    /// CR 700.3a,d: selected pile first, then the remainder, each in look order.
    PilesSeparated {
        player: PlayerId,
        piles: Vec<VisiblePile>,
    },
    /// Zero-based index into the separated piles.
    PileChosen {
        player: PlayerId,
        pile: u8,
    },
    /// CR 800.4a, 104.5: `player` left the game, and the objects they owned
    /// outside the stack left with it. One per departing player, after the
    /// life or poison change that caused it and before their stack objects
    /// leave. `objects` are this seat's handles, in its handle order: never a
    /// library card, a hand card only if this seat saw it, a face-down card
    /// by handle alone (708.9). `permanents` counts those on the battlefield,
    /// phased-out ones included (702.26k).
    PlayerLeft {
        player: PlayerId,
        objects: Vec<ObjectHandle>,
        permanents: u32,
    },
}
