use super::*;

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

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum VisibleLinkKind {
    ExiledWith,
    ExiledUntilItLeaves,
    Paired,
    Encoded,
    Haunting,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "LinkLine")]
pub struct LinkLine<O> {
    pub by: O,
    pub text: VisibleAbilityLine,
}

/// CR 406.3, 607.2a, 610.3. Only public endpoints, expressed in this viewer's handles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "VisibleLink")]
pub struct VisibleLink<O> {
    pub kind: VisibleLinkKind,
    pub from: O,
    pub to: O,
    pub gives: Vec<LinkLine<O>>,
}

impl<O> VisibleLink<O> {
    pub fn convert<T: for<'a> From<&'a O>>(self) -> VisibleLink<T> {
        VisibleLink {
            kind: self.kind,
            from: T::from(&self.from),
            to: T::from(&self.to),
            gives: self
                .gives
                .into_iter()
                .map(|line| LinkLine {
                    by: T::from(&line.by),
                    text: line.text,
                })
                .collect(),
        }
    }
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
    /// CR 101.4b: what was named for each earlier player of the same choice,
    /// such as "top", in the order asked. A choice made in secret lists none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named: Vec<RevealedChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fate: Option<VisiblePickFate>,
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
            named: self.named.clone(),
            fate: self.fate,
            paying: self.paying,
        }
    }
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<VisibleLink<O>>,
    pub viewer: PlayerId,
    pub active: Option<PlayerId>,
    pub turn_owner: PlayerId,
    pub turn: VisibleTurn,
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
impl<O> PermittedView<O> {
    /// The seats of the game, which has a row for each player, left or not.
    pub fn seating(&self) -> Seating {
        Seating::of(self.players.len()).expect("a view has a row for each player")
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    /// The look each physical card came into the game with, for every row of
    /// `view.objects` that names this viewer that card and shows its own
    /// printing: never a token, a copy or a card the viewer can't identify.
    /// Display only; no rule reads it.
    /// The host fills it; the engine leaves it empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub card_looks: BTreeMap<ObjectHandle, String>,
    /// CR 510: what the attack under way would do to each player and planeswalker
    /// attacked.
    /// The host fills it; the engine leaves it empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub combat_forecast: Vec<CombatForecast>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_context: Option<DecisionContext>,
    pub observation_version: u32,
    pub view: PermittedView,
    pub decision: Option<Decision<Viewer>>,
}
