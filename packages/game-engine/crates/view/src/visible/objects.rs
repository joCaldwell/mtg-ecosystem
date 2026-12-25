use super::*;

/// Public, noncopiable facts of a permanent (CR 701.15, 701.37, 707.2).
#[mtg_de::via_value]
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
    /// CR 701.43a: the players who exerted it, sorted. It won't untap during
    /// the next untap step of each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exerted: Vec<PlayerId>,
    /// CR 709.5c: the Room's unlocked doors, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unlocked: Vec<DoorHalf>,
}

impl ObjectDesignations {
    pub fn is_empty(&self) -> bool {
        self.class_level.is_none()
            && !self.monstrous
            && !self.prepared
            && !self.ring_bearer
            && self.goaders.is_empty()
            && self.exerted.is_empty()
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
            Unlocked { half } => self.unlocked.contains(&DoorHalf::from(half)),
            // A permanent is not in exile.
            Exiled { .. } => false,
        }
    }
    pub fn valid(&self, zone: Zone, seats: usize) -> bool {
        (zone == Zone::Battlefield || self.is_empty())
            && !matches!(self.class_level, Some(0 | 1))
            && [&self.goaders, &self.exerted].into_iter().all(|players| {
                players.windows(2).all(|p| p[0] < p[1])
                    && players.iter().all(|p| (p.0 as usize) < seats)
            })
            && self.unlocked.windows(2).all(|h| h[0] < h[1])
    }
}

/// CR 122.1: how many counters of one kind a permanent has.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleCounter {
    pub kind: String,
    pub count: Quantity,
}

/// What one answer to a choice names.
#[mtg_de::via_value]
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "chosen", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(rename = "ChoiceAnswer")]
pub enum VisibleAnswer {
    Color {
        color: Color,
    },
    CreatureType {
        kind: String,
    },
    CardType {
        kind: String,
    },
    LandType {
        kind: String,
    },
    Number {
        number: Quantity,
    },
    Parity {
        odd: bool,
    },
    Player {
        player: PlayerId,
    },
    CardName {
        name: String,
    },
    /// CR 614.12c: a printed word.
    Word {
        word: String,
    },
    /// Another player chose it in secret, and it isn't revealed yet.
    Hidden {},
}

/// CR 607.2d: an answer a permanent keeps, for its other abilities to read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Choice")]
pub struct VisibleChoice {
    /// What it is an answer to, such as "Chosen color".
    pub label: String,
    /// Which of the card's choices it is.
    pub link: u32,
    /// Who chose; no one when chance did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<PlayerId>,
    pub value: VisibleAnswer,
}

/// The printed parts of a double-faced, adventurer or split card. Available
/// only when the viewer can identify the card (CR 712.4-5).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleFaces {
    pub layout: ViewFaceLayout,
    pub front_name: String,
    /// The back face, inset Adventure or right split half (CR 709.3, 716.2).
    pub back_name: String,
    /// The selected face. A split card off the stack has both printed
    /// names and no single active half (CR 709.3b–4, 712.6, 716.3b).
    pub active_face: Option<ViewCardFace>,
}

/// CR 702.143a, 716.3d: the designation an exiled card carries and the
/// player it lets play the card; public to every seat.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleExilePermission {
    pub player: PlayerId,
    pub designation: VisibleExileDesignation,
    /// CR 702.143a: playable only on a turn after this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_turn: Option<u64>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleKeywordChanges {
    /// CR 613.1f, 707.2: current keywords absent from copiable values, sorted.
    pub gained: Vec<VisibleKeyword>,
    /// CR 613.1f, 707.2: copiable keywords absent from current values, sorted.
    pub lost: Vec<VisibleKeyword>,
    /// CR 702.16a, 613.1f, 707.2: current protection qualities absent from
    /// copiable values (display text). Face-down permanents have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gained_qualities: Vec<String>,
    /// CR 702.16a, 613.1f, 707.2: copiable protection qualities absent from
    /// current values (display text).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost_qualities: Vec<String>,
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
    /// CR 607.2a, 610.3: the permanent on the battlefield that exiled this
    /// card, by a linked ability or until it leaves. Public for a card exiled
    /// face down too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exiled_by: Option<H>,
    /// CR 610.3: this card returns when `exiled_by` leaves the battlefield. It
    /// is not a card "exiled with" that permanent (CR 607.2a).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exiled_until_it_leaves: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exile_permission: Option<VisibleExilePermission>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phased_out: bool,
    /// In the order chosen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<VisibleChoice>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub entered_this_turn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_ability_used: Option<bool>,
    /// CR 602.5b, 702.177a: the activated abilities, mana abilities
    /// included, this permanent has now that can be used only once while it
    /// is this permanent, used or not, and any other it can't use again this
    /// turn; then the modes that can be chosen only once, by the same rule.
    /// Public to every player.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limited_abilities: Vec<VisibleLimitedAbility>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_to: Option<H>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_player: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<H>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<VisibleKeyword>,
    /// CR 708.2, 613.1f: current abilities from face-down values, including copies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub face_down_abilities: Vec<VisibleAbilityLine>,
    /// CR 702.16a: non-color protection abilities on face-up battlefield objects (display text).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protection_qualities: Vec<String>,
    /// CR 613.1f, 707.2: net keyword changes on a battlefield permanent.
    /// Absent when unchanged or in another zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword_changes: Option<VisibleKeywordChanges>,
    /// CR 613.1f, 305.7, 707.2: this face-up battlefield permanent has none of
    /// the abilities of its copiable text now. What it has instead is in
    /// `keywords`, `protection_qualities` and `granted_abilities`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub printed_abilities_lost: bool,
    /// CR 305.7: an effect sets this face-up land's basic land types now, so
    /// those it has replace its printed ones. Absent while types are only added.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub basic_land_types_set: bool,
    /// CR 113.10a, 613.1f: abilities battlefield statics and resolved
    /// effects grant this permanent now, in timestamp order; public like
    /// its keywords. Each names its grant and carries the granted ability.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub granted_abilities: Vec<VisibleGrantedAbility<H, E>>,
    /// CR 604.1: this battlefield permanent's printed static abilities that
    /// function there, one row per printed line; public like its text. A row
    /// says the line is printed; its `holds`, whether its condition holds.
    /// None for any other zone, or a face-down, phased-out or ability-less permanent.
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_exceptions: Option<VisibleCopyExceptions>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restrictions: Vec<VisibleCreatureRestriction>,
    /// CR 602.5, 605.1a: each rule that forbids activating an ability this
    /// battlefield permanent has now, for every player who could activate it.
    /// Empty means the server proved that no rule does, not that it was not
    /// computed. An object that is not published (or is off the battlefield)
    /// carries no proof either way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activation_bans: Vec<VisibleActivationBan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<VisibleToken>,
    /// CR 111.3, 605.4a, 613.1f, 731.2a: present for a face-up battlefield
    /// permanent whose text no one card this row names gives: a token
    /// without a copied card identity, a merged permanent, or a copy of one.
    /// Absent, too, where it would be unproved but the token's whole text is
    /// a recipe of the card its `creator_oracle_id` names.
    /// Proved text also has no trigger on tapping for mana, no mana ability
    /// that reads power or toughness, takes no abilities or land types away,
    /// and never reads the colors spent on a spell. Keywords and grants are
    /// separate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_text: Option<ManaText>,
    #[serde(default, skip_serializing_if = "quantity_is_zero")]
    pub plus_one_counters: Quantity,
    #[serde(default, skip_serializing_if = "quantity_is_zero")]
    pub loyalty_counters: Quantity,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loyalty_used_this_turn: bool,
    /// CR 601.2i: this permanent lets its controller cast or play a limited
    /// number of cards each turn, and they have this turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub permission_used_this_turn: bool,
    /// CR 122.1: the other counter kinds on this permanent, public like
    /// +1/+1 counters, in kind order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counters: Vec<VisibleCounter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub characteristics: Option<VisibleCharacteristics>,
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
    /// CR 731.2: every card and token a merged permanent is, topmost first;
    /// empty for any other object. This row's own identity (`oracle_id`,
    /// `names`, `token`) is the topmost one's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<VisibleComponent>,
    pub owner: PlayerId,
    pub controller: PlayerId,
    pub zone: Zone,
    #[serde(default, skip_serializing_if = "ObjectDesignations::is_empty")]
    pub designations: ObjectDesignations,
    pub tapped: bool,
}

impl<H, E> VisibleObject<H, E> {
    pub fn has_keyword_ability(&self, keyword: mtg_contracts::KeywordAbility) -> bool {
        self.keywords.iter().any(|k| k.name == keyword)
    }

    pub fn can_remove_counters(
        &self,
        kind: &mtg_contracts::kir::CounterKind,
        n: &mtg_contracts::CostN,
    ) -> bool {
        self.counter_count(kind) >= n.least()
    }

    /// CR 122.1: +1/+1 and loyalty balances have dedicated public fields.
    pub fn counter_count(&self, kind: &mtg_contracts::kir::CounterKind) -> Quantity {
        use mtg_contracts::kir::CounterKind;
        match kind {
            CounterKind::PlusOnePlusOne => self.plus_one_counters.clone(),
            CounterKind::Loyalty => self.loyalty_counters.clone(),
            _ => {
                let label = counter_kind_label(kind);
                self.counters
                    .iter()
                    .find(|c| c.kind == label)
                    .map_or_else(Quantity::zero, |c| c.count.clone())
            }
        }
    }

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
            exiled_until_it_leaves: self.exiled_until_it_leaves,
            exile_permission: self.exile_permission,
            phased_out: self.phased_out,
            choices: self.choices,
            entered_this_turn: self.entered_this_turn,
            mana_ability_used: self.mana_ability_used,
            limited_abilities: self.limited_abilities,
            attached_to: self.attached_to.map(&mut convert),
            attached_player: self.attached_player,
            attachments: self.attachments.into_iter().map(&mut convert).collect(),
            keywords: self.keywords,
            face_down_abilities: self.face_down_abilities,
            protection_qualities: self.protection_qualities,
            keyword_changes: self.keyword_changes,
            printed_abilities_lost: self.printed_abilities_lost,
            basic_land_types_set: self.basic_land_types_set,
            granted_abilities: self
                .granted_abilities
                .into_iter()
                .map(|a| a.map_handles(&mut convert, &mut effect))
                .collect(),
            statics: self.statics,
            gained_abilities: self.gained_abilities,
            copy_exceptions: self.copy_exceptions,
            restrictions: self.restrictions,
            activation_bans: self.activation_bans,
            token: self.token,
            mana_text: self.mana_text,
            plus_one_counters: self.plus_one_counters,
            loyalty_counters: self.loyalty_counters,
            loyalty_used_this_turn: self.loyalty_used_this_turn,
            permission_used_this_turn: self.permission_used_this_turn,
            counters: self.counters,
            characteristics: self.characteristics,
            names: self.names,
            marked_damage: self.marked_damage,
            attack_ready: self.attack_ready,
            handle: convert(self.handle),
            oracle_id: self.oracle_id,
            copied_oracle_id: self.copied_oracle_id,
            merged: self.merged,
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
            exiled_until_it_leaves: self.exiled_until_it_leaves,
            exile_permission: self.exile_permission,
            phased_out: self.phased_out,
            choices: self.choices.clone(),
            entered_this_turn: self.entered_this_turn,
            mana_ability_used: self.mana_ability_used,
            limited_abilities: self.limited_abilities.clone(),
            attached_to: self.attached_to.as_ref().map(&mut convert),
            attached_player: self.attached_player,
            attachments: self.attachments.iter().map(&mut convert).collect(),
            keywords: self.keywords.clone(),
            face_down_abilities: self.face_down_abilities.clone(),
            protection_qualities: self.protection_qualities.clone(),
            keyword_changes: self.keyword_changes.clone(),
            printed_abilities_lost: self.printed_abilities_lost,
            basic_land_types_set: self.basic_land_types_set,
            granted_abilities: self
                .granted_abilities
                .iter()
                .map(|a| a.map_handles_ref(&mut convert, &mut effect))
                .collect(),
            statics: self.statics.clone(),
            gained_abilities: self.gained_abilities.clone(),
            copy_exceptions: self.copy_exceptions.clone(),
            restrictions: self.restrictions.clone(),
            activation_bans: self.activation_bans.clone(),
            token: self.token.clone(),
            mana_text: self.mana_text,
            plus_one_counters: self.plus_one_counters.clone(),
            loyalty_counters: self.loyalty_counters.clone(),
            loyalty_used_this_turn: self.loyalty_used_this_turn,
            permission_used_this_turn: self.permission_used_this_turn,
            counters: self.counters.clone(),
            characteristics: self.characteristics.clone(),
            names: self.names.clone(),
            marked_damage: self.marked_damage.clone(),
            attack_ready: self.attack_ready,
            handle: convert(&self.handle),
            oracle_id: self.oracle_id.clone(),
            copied_oracle_id: self.copied_oracle_id.clone(),
            merged: self.merged.clone(),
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
    /// Oracle identity of the face that created the emblem; none for The
    /// Ring, which the rules make.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    /// Earned ability text, or the quoted grant for an anonymous emblem.
    pub abilities: Vec<String>,
}

/// CR 605.3b, 611.3a: what the whole text of a permanent's copiable values
/// may change about the mana a payment makes, whether or not that text is
/// active now.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ManaText {
    /// Nothing, and it moves no power or toughness.
    Quiet,
    /// Only what reads power or toughness, by changing either.
    PowerOnly,
    /// It may change more, or read it.
    Unproved,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleToken {
    pub name: String,
    pub keywords: Vec<VisibleKeyword>,
    /// CR 111.10, 707.2: the token's copiable values match this whole
    /// predefined recipe, including its active printed mana and activated
    /// abilities, with their costs. Omitted means unproved, or a recipe with
    /// neither. Read the object row for usability and the token identity
    /// for display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predefined: Option<mtg_contracts::PredefinedToken>,
    /// The printed card whose Related Card Objects list this recipe token
    /// (Scryfall `all_parts`, https://scryfall.com/docs/api/cards#related-card-objects),
    /// so a client can show that token printing. Omitted for a copy of a card
    /// (see `copied_oracle_id`), a face-down token, or no known creator.
    /// Display only (CR 203.1), but for the text `mana_text` leaves to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator_oracle_id: Option<String>,
}

/// One printed static line of an object: `index` is the first of the
/// object's static abilities that line printed (`EffectKey::StaticAbility`).
/// CR 611.3a: `holds` says whether its "as long as" holds now. Absent for a
/// line with no condition or more than one, and where the answer could tell
/// this viewer something hidden from them (CR 400.2, 708.5).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleStatic {
    pub index: u32,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds: Option<bool>,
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

/// Which of a permanent's lists of abilities a limited one is in, and where.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LimitedAbilityId {
    /// The index of `ActivatedAbilityIdentity::Printed`.
    Activated { index: u32 },
    /// The index of `ActivatedAbilityIdentity::Gained`.
    Gained { index: u32 },
    /// The index of `ManaAbilityIdentity::Printed`.
    Mana { index: u32 },
    /// CR 607.2d: a mode, from zero as printed, of the modal ability that
    /// keeps what it chose under `link`.
    Mode { link: u32, index: u32 },
}

/// CR 602.5b, 607.2d, 702.177a: an ability or mode with a limit on how often it is used.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleLimitedAbility {
    pub ability: LimitedAbilityId,
    /// Whether the limit lasts as long as this is the same permanent
    /// (exhaust, power-up), not just this turn.
    pub once: bool,
    /// Whether it can't be used again within its limit.
    pub used: bool,
    /// The line it is printed in, without its reminder text; for a mode, its
    /// own line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// CR 707.9a: a copy-gained ability and the quoted text, when present.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleGainedAbility")]
pub struct VisibleGainedAbility {
    pub oracle_id: String,
    #[serde(default, skip_serializing_if = "ViewCardFace::is_front")]
    pub face: ViewCardFace,
    pub location: GainedAbilityLocation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}
