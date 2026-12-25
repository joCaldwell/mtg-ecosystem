use super::*;

/// A status `Verb::ClearStatus` removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClearedStatus {
    /// CR 120.6: all damage marked on the permanent.
    Damage,
    /// CR 506.4: it is no longer attacking or blocking.
    Combat,
    /// CR 701.3d: it is no longer attached to anything.
    Attachment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LibraryPartitionDestination {
    Bottom,
    Graveyard,
}

/// How a permanent enters (CR 616.1): as the face its card shows, with its
/// other face up, or face down.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntryFace {
    /// CR 712.11: front face up, or as the spell or land it was played as.
    #[default]
    Front,
    /// CR 701.27j, 712.11a: "transformed", with its back face up. A card
    /// that isn't double-faced stays where it is.
    Transformed,
    /// CR 708.2a: face down.
    FaceDown(FaceDownEntry),
}

impl EntryFace {
    /// CR 712.11: no effect names a face.
    pub fn is_front(&self) -> bool {
        *self == Self::Front
    }

    pub fn face_down(&self) -> Option<&FaceDownEntry> {
        match self {
            Self::FaceDown(entry) => Some(entry),
            _ => None,
        }
    }
}

/// CR 708.2a: absent a listing, a face-down entrant is a 2/2 creature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceDownEntry {
    /// CR 701.58a: the default creature also has ward {2}.
    #[serde(default, skip_serializing_if = "is_false")]
    pub ward: bool,
    /// CR 701.40b, 701.58b: a creature card may turn face up for its mana
    /// cost.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mana_turn_up: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing: Option<Box<FaceDownListing>>,
}

impl FaceDownEntry {
    /// CR 708.2a: neither manifested nor cloaked, with `listing`'s values if
    /// the effect lists any.
    pub fn plain(listing: Option<Box<FaceDownListing>>) -> Self {
        Self {
            ward: false,
            mana_turn_up: false,
            listing,
        }
    }
}

/// How `Verb::ChangeFace` turns a permanent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FaceTurn {
    /// CR 701.27a: its other printed face up.
    #[default]
    Other,
    /// CR 708.8: face up.
    Up,
    /// CR 708.2a: face down, with these values.
    Down(FaceDownEntry),
}

impl FaceTurn {
    pub fn is_other(&self) -> bool {
        *self == Self::Other
    }
}

/// CR 708.2: the entire type line and stats supplied by the effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceDownListing {
    pub types: Vec<CardKind>,
    pub subtypes: Vec<String>,
    pub power: Option<Quantity>,
    pub toughness: Option<Quantity>,
}

/// Where in its owner's library a card goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum LibraryPlace {
    Top,
    Bottom,
    /// CR 401.7: `depth` cards from the top, at least 2, or on the bottom of
    /// a library with fewer cards above it.
    Nth {
        depth: u32,
    },
    /// CR 701.24c-d: anywhere, as these players then shuffle their libraries,
    /// even when no card arrives.
    Shuffled {
        whose: PlayerExpr,
    },
}

/// Who orders cards that go to one place of a library together.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum LibraryOrder {
    /// CR 401.4: their owner.
    #[default]
    Owner,
    /// The player an effect tells to put them there "in any order". Their
    /// owner never learns that order.
    By {
        player: PlayerExpr,
    },
    Random,
}

impl LibraryOrder {
    fn is_owner(&self) -> bool {
        *self == Self::Owner
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "to", rename_all = "snake_case", deny_unknown_fields)]
pub enum Destination {
    Exile {
        /// CR 122.6, 702.62a: counters the card is exiled with ("exile it
        /// with three time counters on it").
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counters: Vec<EntryCounter>,
        /// CR 406.3: exile it face down; only the players an enclosing
        /// inspection shows it to may look at it.
        #[serde(default, skip_serializing_if = "is_false")]
        face_down: bool,
    },
    /// CR 610.3, 400.7: exile a battlefield object until the invocation's
    /// source incarnation leaves. Then return the exiled incarnation.
    #[serde(deserialize_with = "no_operands")]
    ExileUntilSourceLeaves,
    /// CR 607.2a: exile linked to the invocation's source, read by its other
    /// linked abilities. CR 406.3: `face_down` exiles it face down; only
    /// the players allowed to look at it (an inspection's viewers and a
    /// [`super::StaticRule::LinkedExileLook`] grant) may look at it.
    ExileLinkedToSource {
        #[serde(default, skip_serializing_if = "is_false")]
        face_down: bool,
    },
    /// CR 400.3: an object goes to its owner's hand, library or graveyard.
    #[serde(deserialize_with = "no_operands")]
    OwnerHand,
    Library {
        at: LibraryPlace,
        #[serde(default, skip_serializing_if = "LibraryOrder::is_owner")]
        order: LibraryOrder,
    },
    /// Search only: choose one found card to enter tapped under the
    /// searcher's control, then put the remainder into the owner's hand.
    #[serde(deserialize_with = "no_operands")]
    OneTappedRestOwnerHand,
    #[serde(deserialize_with = "no_operands")]
    OwnerGraveyard,
    /// CR 408.3, 903.9: the command zone, for commanders.
    #[serde(deserialize_with = "no_operands")]
    Command,
    Battlefield {
        controller: PlayerExpr,
        #[serde(default, skip_serializing_if = "is_false")]
        tapped: bool,
        /// CR 122.6, 614.1c: counters the entrant is given as it enters,
        /// placed with its own entry counters.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counters: Vec<EntryCounter>,
        /// CR 508.4: the entrant enters attacking.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attacking: Option<AttackEntry>,
        #[serde(default, skip_serializing_if = "EntryFace::is_front")]
        face: EntryFace,
        /// CR 301.5e, 303.4i: the one permanent each entrant enters attached
        /// to. An Aura that can't enchant it stays where it is; any other
        /// card that can't be attached enters unattached.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attached: Option<SetExpr>,
        /// CR 611.2e: fixed changes applied with entry to this incarnation.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        changes: Vec<Change>,
    },
}

/// CR 508.4: what a creature put onto the battlefield attacking attacks.
/// CR 506.3, 508.4a-b: an entrant that can't attack it (not a creature,
/// not the attacking player's, outside combat, or a defender gone) enters
/// but never attacks.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "attack", rename_all = "snake_case", deny_unknown_fields)]
pub enum AttackEntry {
    /// Its controller chooses a defending player or a planeswalker one
    /// controls as it enters. A named player restricts both alternatives
    /// to that seat (CR 702.116a).
    Chosen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<Ref>,
    },
    /// The player `player` names ("attacking that player").
    Player { player: Ref },
    /// The player or planeswalker `object` was attacking when a cost moved
    /// it, read from the paid-cost facts (CR 702.49c); none if it was not
    /// attacking anything (CR 506.4c) or that defender is gone (CR 508.4a,
    /// 506.3c).
    SameAs { object: Ref },
}

impl Destination {
    /// CR 110.2a: onto the battlefield under `controller`, as printed.
    pub const fn battlefield(controller: PlayerExpr) -> Self {
        Self::Battlefield {
            controller,
            tapped: false,
            counters: vec![],
            attacking: None,
            face: EntryFace::Front,
            attached: None,
            changes: vec![],
        }
    }

    /// CR 406.3: plain exile, face up and with no counters.
    pub const fn exile() -> Self {
        Self::Exile {
            counters: vec![],
            face_down: false,
        }
    }

    /// A library place whose owner orders the cards (CR 401.4).
    pub const fn library(at: LibraryPlace) -> Self {
        Self::Library {
            at,
            order: LibraryOrder::Owner,
        }
    }

    /// CR 401.4: on the bottom "in a random order".
    pub const fn bottom_at_random() -> Self {
        Self::Library {
            at: LibraryPlace::Bottom,
            order: LibraryOrder::Random,
        }
    }

    pub const fn shuffled_into(whose: PlayerExpr) -> Self {
        Self::library(LibraryPlace::Shuffled { whose })
    }

    /// The player other than their owner who orders cards that go there.
    pub fn orderer(&self) -> Option<&PlayerExpr> {
        match self {
            Self::Library {
                order: LibraryOrder::By { player },
                ..
            } => Some(player),
            _ => None,
        }
    }

    /// The same library place, with `player` ordering the cards.
    #[must_use]
    pub fn ordered_by(mut self, player: PlayerExpr) -> Self {
        if let Self::Library { order, .. } = &mut self {
            *order = LibraryOrder::By { player };
        }
        self
    }

    pub fn is_top(&self) -> bool {
        matches!(
            self,
            Self::Library {
                at: LibraryPlace::Top,
                ..
            }
        )
    }

    /// CR 401.4: whether two cards that go there together need an order.
    pub fn orders(&self) -> bool {
        matches!(
            self,
            Self::Library {
                at: LibraryPlace::Top | LibraryPlace::Bottom | LibraryPlace::Nth { .. },
                order: LibraryOrder::Owner | LibraryOrder::By { .. },
            }
        )
    }

    /// The players who shuffle once the cards are in their libraries.
    pub fn shuffles(&self) -> Option<&PlayerExpr> {
        match self {
            Self::Library {
                at: LibraryPlace::Shuffled { whose },
                ..
            } => Some(whose),
            _ => None,
        }
    }

    /// Counters the moved object enters its new zone with (CR 122.6).
    pub fn entry_counters(&self) -> &[EntryCounter] {
        match self {
            Self::Battlefield { counters, .. } | Self::Exile { counters, .. } => counters,
            _ => &[],
        }
    }
}

/// CR 701.23: what a search looks for and where the found cards go. An
/// empty filter is a search "simply for a quantity of cards": the searcher
/// must find `maximum`, or as many as the library holds (CR 701.23d). With a
/// stated quality they may find any number up to `maximum` (CR 701.23b). The
/// found cards move together to `to`; `reveal` shows them first (CR 701.23e).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchSpec {
    pub filter: Pred,
    pub maximum: Amount,
    pub to: Destination,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<SearchGroup>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reveal: bool,
}

/// Additional criteria for the cards found in one hidden library search
/// (CR 608.2c, 701.23a–b, 701.23h).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SearchGroup {
    /// Each card has a name, and no two found cards share one (CR 201.2b).
    DifferentNames,
    /// Each found card fills a different slot with its own printed quality.
    /// A single card cannot fill two slots. Unfilled slots are permitted.
    Separate { slots: Vec<Pred> },
    /// Any two found cards share a land type (CR 205.3i), as in "up to two
    /// basic land cards that share a land type". One card forms no pair.
    SharedLandType,
}
