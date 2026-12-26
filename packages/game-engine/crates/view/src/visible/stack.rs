use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleAbility")]
#[serde(bound(deserialize = "H: Deserialize<'de>, O: Deserialize<'de>, E: Deserialize<'de>"))]
pub struct VisibleAbility<H = StackHandle, O = ObjectHandle, E = EffectHandle> {
    pub handle: H,
    pub source: VisibleTarget<O>,
    pub oracle_id: String,
    /// CR 113.7a, 113.10, 608.2h: the card the source was last known as,
    /// only when the ability is printed on another card, `oracle_id`. Absent
    /// for a face-down source (CR 708.2) and a token that copies no card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_oracle_id: Option<String>,
    /// CR 111.4: a token source's name, only when no printed card names it:
    /// `oracle_id` is then empty, or the card that lent it the ability. Kept
    /// once the token has left. A face-down source has none (CR 708.2).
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
            source_oracle_id: self.source_oracle_id,
            source_name: self.source_name,
            creator_oracle_id: self.creator_oracle_id,
            ability: self
                .ability
                .map_handles(|object| P::from(&object), |effect| F::from(&effect)),
            text: self.text,
        }
    }
}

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
    /// CR 603.7c, 603.12: a trigger a resolving spell or ability created.
    Followup {
        /// The objects it was created about that it would still find now, by
        /// the handles their viewer already has.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        about: Vec<O>,
    },
    /// CR 309.4c: the room that triggered, even after the dungeon has left.
    Room {
        dungeon: String,
        room: String,
        label: String,
    },
    Rule {
        name: String,
        label: String,
        /// CR 726–727: the designation whose inherent ability triggered.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        designation: Option<mtg_contracts::marks::MarkName>,
    },
    /// CR 114.4: the original emblem ability or its anonymous grant line.
    Emblem {
        label: String,
    },
}

impl<O, E> VisibleTriggerAbility<O, E> {
    /// Public title for a room or inherent rule, separate from its effect.
    pub fn trigger_name(&self) -> Option<String> {
        match self {
            Self::Room { dungeon, room, .. } => Some(format!("{room} — {dungeon}")),
            Self::Rule { name, .. } => Some(name.clone()),
            _ => None,
        }
    }

    pub fn map_handles<T, F>(
        self,
        convert: impl FnMut(O) -> T,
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
            Self::Followup { about } => VisibleTriggerAbility::Followup {
                about: about.into_iter().map(convert).collect(),
            },
            Self::Room {
                dungeon,
                room,
                label,
            } => VisibleTriggerAbility::Room {
                dungeon,
                room,
                label,
            },
            Self::Rule {
                name,
                label,
                designation,
            } => VisibleTriggerAbility::Rule {
                name,
                label,
                designation,
            },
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

#[mtg_de::via_value]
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

/// CR 601.2c: one target of an object on the stack.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "entity", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(rename = "VisibleStackTarget")]
#[serde(bound(deserialize = "H: Deserialize<'de>, O: Deserialize<'de>"))]
pub enum VisibleStackTarget<H = StackHandle, O = ObjectHandle> {
    Player {
        player: PlayerId,
    },
    Object {
        object: VisibleTarget<O>,
    },
    Stack {
        /// CR 608.2b.
        legal: bool,
        announced: H,
        current: Option<H>,
    },
}

impl<H, O> VisibleStackTarget<H, O> {
    pub fn map_handles<T, P: for<'a> From<&'a O>>(
        self,
        mut convert: impl FnMut(H) -> T,
    ) -> VisibleStackTarget<T, P> {
        match self {
            Self::Player { player } => VisibleStackTarget::Player { player },
            Self::Object { object } => VisibleStackTarget::Object {
                object: object.convert(),
            },
            Self::Stack {
                legal,
                announced,
                current,
            } => VisibleStackTarget::Stack {
                legal,
                announced: convert(announced),
                current: current.map(convert),
            },
        }
    }

    /// The permanent or card this targets, while it is still there.
    pub fn current_object(&self) -> Option<&O> {
        match self {
            Self::Object { object } => object.current.as_ref(),
            _ => None,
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

/// CR 601.2h, 701.67a, 702.51a, 702.126a: how one object paid a cost.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum PaidAction {
    Convoke,
    Improvise,
    Waterbend,
    Discard,
    Exile { from: CostZone },
    Reveal,
    ReturnToHand,
    Sacrifice,
    Tap,
    Untap,
    Exert,
    Behold,
    Unattach,
}

impl PaidAction {
    /// What a cost did with a thing it took from `from`.
    pub fn new(act: mtg_contracts::Act, from: mtg_contracts::CostCardZone) -> Self {
        use mtg_contracts::Act as A;
        match act {
            A::Discard => Self::Discard,
            A::Exile => Self::Exile { from: from.into() },
            A::Reveal => Self::Reveal,
            A::Return => Self::ReturnToHand,
            A::Sacrifice => Self::Sacrifice,
            A::Tap => Self::Tap,
            A::Untap => Self::Untap,
            A::Exert => Self::Exert,
            A::Behold => Self::Behold,
            A::Unattach => Self::Unattach,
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
        counter: String,
        count: Quantity,
    },
    /// A permanent chosen as the cost was paid.
    Object {
        removed: bool,
        counter: String,
        count: Quantity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        handle: Option<O>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// CR 107.14: the payer's own counters, removed.
    Payer { counter: String, count: Quantity },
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

/// The schema of a value only the server's payment advice reads; its real type
/// would add every cost filter to the client's schema.
#[derive(schemars::JsonSchema)]
#[serde(untagged)]
#[expect(dead_code, reason = "names a schema only")]
enum PlainJson {
    Null,
    Bool(bool),
    Integer(u32),
    Text(String),
    List(Vec<PlainJson>),
    Object(std::collections::BTreeMap<String, PlainJson>),
}

/// CR 601.2b: one option the spell was announced with.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclaredOption {
    pub label: String,
    /// CR 702.33c: how many times it is paid.
    pub times: u32,
    /// The mana of one payment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana: Option<ManaCost>,
    /// CR 118.9: it stands in place of the mana cost.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub instead: bool,
    /// CR 612: the spell has this option's text, not its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub becomes: bool,
    /// CR 702.174a: the opponent it names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerId>,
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
    /// CR 601.2f, 602.2b: formatted change amount ("−{2}", "+{1}").
    pub label: String,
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
    /// CR 118.9, 601.2f: mana before additions and changes, when different
    /// from the proposed spell's mana cost or when cast face down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_cost: Option<ManaCost>,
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
    /// CR 700.2e: the opponent who chose the modes; absent when the controller
    /// or chance did, and until modes are announced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_chooser: Option<PlayerId>,
    /// CR 601.2c, 700.2c-d: each chosen mode's targets, in `chosen_modes`
    /// order, as positions in `targets`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mode_targets: Vec<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared: Option<Vec<DeclaredOption>>,
    /// CR 601.2f-h: what a spell being paid for owes beside its mana.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Vec<PlainJson>>")]
    pub terms: Option<Vec<mtg_contracts::LockedTerm>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Quantity>,
    /// CR 707.10: how many copies an ability that counts them makes, as the
    /// count stands now (storm, CR 702.40a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies: Option<Quantity>,
    /// CR 601.2d: the announced share of each target, in target order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub divided: Vec<Quantity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_colors: Vec<HybridPayment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_value: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triggered: Option<VisibleTriggered<H, O, E>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<H>,
    pub spell: Option<O>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability: Option<VisibleAbility<H, O, E>>,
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
    /// CR 601.2c: every target, in printed order.
    pub targets: Vec<VisibleStackTarget<H, O>>,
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
            base_cost: self.base_cost,
            cost_changes: self
                .cost_changes
                .into_iter()
                .map(|row| VisibleCostChange {
                    source: row.source.as_ref().map(P::from),
                    gone: row.gone,
                    label: row.label,
                })
                .collect(),
            tax: self.tax,
            paid_costs: self.paid_costs.map(VisiblePaidCosts::convert),
            mode_mask: self.mode_mask,
            chosen_modes: self.chosen_modes,
            chosen_mode_labels: self.chosen_mode_labels,
            mode_chooser: self.mode_chooser,
            mode_targets: self.mode_targets,
            declared: self.declared,
            terms: self.terms,
            x: self.x,
            copies: self.copies,
            divided: self.divided,
            hybrid_colors: self.hybrid_colors,
            mana_value: self.mana_value,
            triggered: self.triggered.map(|row| row.map_handles(&mut convert)),
            handle: self.handle.map(&mut convert),
            spell: self.spell.as_ref().map(P::from),
            ability: self.ability.map(|row| row.map_handles(&mut convert)),
            controller: self.controller,
            cast_complete: self.cast_complete,
            copy: self.copy,
            flashback: self.flashback,
            permission_oracle_id: self.permission_oracle_id,
            cant_be_countered: self.cant_be_countered,
            targets: self
                .targets
                .into_iter()
                .map(|row| row.map_handles(&mut convert))
                .collect(),
        }
    }
}
