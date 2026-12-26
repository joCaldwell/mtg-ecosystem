//! CR 116.2a, 601.3, 611.2-3: leave to play or cast cards. A static ability,
//! a lasting effect and a resolving instruction state it in one record.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::SpellProgram;

/// CR 601.3: which cards may be played, by whom, for what, how often, and
/// what follows.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Permit {
    /// Which cards, and where. `Matching` and the source's linked exile are
    /// whatever is there at the offer (CR 607.2a, 611.2c: a permission
    /// changes no characteristic); any other set names its cards once.
    pub cards: SetExpr,
    pub who: PermitHolder,
    pub action: PlayAction,
    /// CR 611.2b: a lasting one's own condition, asked at each offer ("during
    /// any turn you attacked with a Rogue, you may cast that card").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Cond>,
    /// CR 601.3e: the spell as it would be cast; for a land, the land.
    #[serde(default, skip_serializing_if = "Pred::is_empty")]
    pub spell: Pred,
    /// CR 118.9a: the one way of its own a card is cast under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<CastBy>,
    /// CR 118.9, 601.2f-h: what a cast under it pays; its own costs if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<PlayPrice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend: Option<SpendAs>,
    /// None: any number of times.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses: Option<Uses>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub then: Vec<Then>,
}

/// CR 118.9a, 601.2b: "using its blitz ability", "as an Adventure", "by
/// paying its suspend cost": a card without that is not one the permit is for.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CastBy {
    /// The card's alternative cost with this keyword.
    Keyword(crate::CastKeyword),
    /// CR 716.3a.
    Adventure,
    /// CR 702.62a: for its suspend cost.
    Suspend,
}

/// CR 109.5, 601.3: who a permit lets play its cards.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum PermitHolder {
    Is(PlayerExpr),
    /// CR 701.65a: each card's own owner.
    Owner,
}

/// CR 601.2i, 305.1: how often a permit or a gift may be used. A use is
/// counted as the cast completes or the land enters.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Uses {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<Amount>,
    /// The most mana value the spells cast may have together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<Amount>,
    pub per: UsesPer,
    /// CR 205.2b: "for each nonland card type, … a spell of that type":
    /// `most` for each. A spell of several types takes one of them.
    #[serde(default, skip_serializing_if = "is_false")]
    pub each_type: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum UsesPer {
    /// "Once each turn"; `yours`: "once during each of your turns".
    Turn { yours: bool },
    /// As long as the permission lasts.
    Whole,
}

/// CR 601.2, 611.3: what a play under a permit does to that spell or land
/// and to the permanent it becomes. A copy and a card that left and returned
/// have none of it (CR 400.7, 707.10).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Then {
    /// Only for a spell or land that matches.
    #[serde(default, skip_serializing_if = "Pred::is_empty")]
    pub spell: Pred,
    pub does: Follows,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Follows {
    /// CR 614.1a: "If a spell cast this way would be put into a graveyard,
    /// exile it instead."
    ExiledInstead,
    /// CR 614.1c: "it enters [tapped and] with [counters] on it."
    Enters {
        #[serde(default, skip_serializing_if = "is_false")]
        tapped: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counters: Vec<EntryCounter>,
    },
    /// CR 601.2f: "a spell cast this way costs {2} more"; `opponents`: only
    /// one an opponent of the permission's controller casts.
    Costs {
        change: ManaChange,
        #[serde(default, skip_serializing_if = "is_false")]
        opponents: bool,
    },
    /// CR 611.2a, 611.3d: "it gains [ability]". The program's one instruction
    /// changes the captured spell or land as it is played, and the change
    /// stays after the permission's source left.
    Gains { program: Box<SpellProgram> },
}

impl Permit {
    /// Leave to `action` any of `cards`, for their own costs.
    pub fn new(cards: SetExpr, who: PlayerExpr, action: PlayAction) -> Self {
        Self {
            cards,
            who: PermitHolder::Is(who),
            action,
            when: None,
            spell: Pred::default(),
            by: None,
            price: None,
            spend: None,
            uses: None,
            then: vec![],
        }
    }

    /// Leave to cast one of `cards` for `price`.
    pub fn cast_one(cards: SetExpr, who: PlayerExpr, price: PlayPrice) -> Self {
        Self {
            price: Some(price),
            uses: Some(Uses::once()),
            ..Self::new(cards, who, PlayAction::Cast)
        }
    }

    /// CR 702.34a: `cards` have flashback for their own mana cost. A captured
    /// card can have another face, so the spell itself must be one flashback
    /// can be on (CR 712.6).
    pub fn flashback(cards: SetExpr, who: PlayerExpr) -> Self {
        Self {
            spell: Pred(vec![Atom::AnyType {
                kinds: vec![CardKind::Instant, CardKind::Sorcery],
            }]),
            price: Some(PlayPrice::granted_flashback()),
            ..Self::new(cards, who, PlayAction::Cast)
        }
    }

    /// The most cards it lets one player play while it lasts, if fixed.
    pub fn plays_one(&self) -> bool {
        self.uses.as_ref() == Some(&Uses::once())
    }

    /// The zone of a set read at each offer; `None` for named cards.
    pub fn live_zone(&self) -> Option<&ZoneExpr> {
        match &self.cards {
            one if one.one_in().is_some() => None,
            SetExpr::Matching { zone, .. } => Some(zone),
            SetExpr::Past {
                of: Past::Linked { .. },
                ..
            } => Some(&ZoneExpr::Exile),
            _ => None,
        }
    }

    /// CR 608.2h: whose graveyard "that player's graveyard" is; a lasting
    /// effect settles it as it begins.
    pub fn names_zone_owner(&self) -> Option<&PlayerExpr> {
        match self.live_zone()? {
            ZoneExpr::Graveyard { of } if of.names_one() && !of.is_you() => Some(of),
            _ => None,
        }
    }

    /// CR 611.2c: whether a lasting one reads its cards at each offer.
    /// Flashback changes the cards themselves, so it names them once.
    pub fn stays_live(&self) -> bool {
        self.live_zone().is_some() && !self.price.as_ref().is_some_and(PlayPrice::exiles)
    }

    /// CR 611.2a: what it gives the card played, in written order.
    pub fn gains(&self) -> impl Iterator<Item = &SpellProgram> {
        self.then.iter().filter_map(Then::program)
    }

    /// Every filter and number read as a spell's or a set's are.
    pub fn any_pred(&self, test: &mut impl FnMut(&Pred) -> bool) -> bool {
        test(&self.spell)
            || (self.cards.filter()).is_some_and(&mut *test)
            || self.then.iter().any(|then| test(&then.spell))
    }
}

impl Uses {
    /// "You may cast *a* spell": one play for the whole permit.
    pub fn once() -> Self {
        Self {
            most: Some(Amount::fixed(1)),
            total: None,
            per: UsesPer::Whole,
            each_type: false,
        }
    }

    pub fn per_turn(most: u32, yours: bool) -> Self {
        Self {
            most: Some(Amount::fixed(i64::from(most))),
            total: None,
            per: UsesPer::Turn { yours },
            each_type: false,
        }
    }

    pub fn each_turn(&self) -> bool {
        matches!(self.per, UsesPer::Turn { .. })
    }

    /// A printed number of plays each turn, and whether only in the player's
    /// own turns.
    pub fn turn_limit(&self) -> Option<(u32, bool)> {
        let UsesPer::Turn { yours } = self.per else {
            return None;
        };
        let most = self.most.as_ref()?.as_fixed()?.to_u32()?;
        (self.total.is_none() && !self.each_type && most > 0).then_some((most, yours))
    }

    /// A printed number of plays for as long as the permission lasts, of each
    /// type if it says so.
    pub fn whole_limit(&self) -> Option<u32> {
        let most = self.most.as_ref()?.as_fixed()?.to_u32()?;
        (!self.each_turn() && self.total.is_none() && most > 0 && (!self.each_type || most == 1))
            .then_some(most)
    }
}

impl Follows {
    /// CR 614.1c: the counters it enters with.
    pub fn counters(&self) -> &[EntryCounter] {
        match self {
            Self::Enters { counters, .. } => counters,
            Self::ExiledInstead | Self::Costs { .. } | Self::Gains { .. } => &[],
        }
    }

    /// CR 614.1c: whether it enters tapped.
    pub fn tapped(&self) -> bool {
        matches!(self, Self::Enters { tapped: true, .. })
    }
}

impl Then {
    pub fn always(does: Follows) -> Self {
        Self {
            spell: Pred::default(),
            does,
        }
    }

    /// CR 611.2a: what the played card gains, for `until`.
    pub fn gains(change: Change, until: Until, source_block: u32) -> Self {
        let verb = Verb::continuous(SetExpr::kept(0), until, vec![change]);
        Self::always(Follows::Gains {
            program: Box::new(SpellProgram::body(Node::Do(verb), source_block)),
        })
    }

    pub fn program(&self) -> Option<&SpellProgram> {
        match &self.does {
            Follows::Gains { program } => Some(program),
            Follows::ExiledInstead | Follows::Enters { .. } | Follows::Costs { .. } => None,
        }
    }
}

/// CR 305.1, 601.2, 611.2: what a permission to play an exiled card allows.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PlayAction {
    /// Play a land or cast a spell (CR 305.1, 601.2).
    Play,
    /// Cast a spell only (CR 601.2).
    Cast,
}

/// CR 609.4b, 118.14: how freely mana pays for a spell cast this way.
/// Wider spending sorts later.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SpendAs {
    /// "As though it were mana of any color": {C} still needs colorless.
    AnyColor,
    /// "Mana of any type can be spent": {C} too (CR 106.1b).
    AnyType,
}

/// CR 118.8-9, 601.2f-h: what a cast pays that an effect or a permission lets
/// a player make. Any alternative excludes every other one (CR 118.9a);
/// additional costs and increases still apply (CR 118.9d), and an X is 0
/// unless its cost has one (CR 107.3b).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayPrice {
    /// In place of the mana cost, or in addition to it.
    pub role: crate::CastRole,
    /// CR 702.34a, 702.138a: the ability this alternative cost belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<crate::CastKeyword>,
    pub price: Price,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<crate::CastDeparture>,
}

impl PlayPrice {
    pub fn instead(price: impl Into<Price>) -> Self {
        Self {
            role: crate::CastRole::Instead,
            keyword: None,
            price: price.into(),
            then: None,
        }
    }

    /// "In addition to paying its other costs."
    pub fn extra(price: impl Into<Price>) -> Self {
        Self {
            role: crate::CastRole::Extra {
                required: true,
                repeat: false,
            },
            ..Self::instead(price)
        }
    }

    pub fn cost(&self) -> &Cost {
        self.price.first()
    }

    /// CR 118.9: it stands in place of the mana cost.
    pub fn replaces(&self) -> bool {
        self.role == crate::CastRole::Instead
    }

    /// CR 118.9: "equal to its mana cost".
    pub fn own_mana(&self) -> bool {
        self.replaces() && self.cost().own_mana()
    }

    /// CR 702.34a: the spell is exiled whenever it would leave the stack.
    pub fn exiles(&self) -> bool {
        self.then == Some(crate::CastDeparture::Exile)
    }

    /// CR 118.9, 601.2f-h: mana in place of the mana cost, its own or stated,
    /// or added terms only, and what else such a cast pays. Only an
    /// alternative exiles the spell (CR 702.34a).
    pub(crate) fn valid(&self) -> bool {
        let Some(cost) = self.price.sole() else {
            return false;
        };
        let mana = match (&cost.mana, self.replaces()) {
            (None, false) => *self == Self::extra(cost.clone()) && !cost.terms.is_empty(),
            (Some(mana), true) if mana.own => *mana == ManaPrice::own(),
            (Some(_), true) => tiers::alternative_mana(cost),
            _ => false,
        };
        let keyword = match self.keyword {
            Some(crate::CastKeyword::Escape) => {
                // CR 702.138a: just as for the printed cost, the cards
                // must be others in the spell's owner's graveyard.
                return mana
                    && self.own_mana()
                    && self.then.is_none()
                    && matches!(cost.terms.as_slice(),[CostTerm::Things(t)] if t.act == Act::Exile &&
                        t.only_from(CostCardZone::Graveyard) && t.valid() && t.excludes_source() && !t.random);
            }
            Some(crate::CastKeyword::Flashback) => self.exiles(),
            None => self.then.is_none(),
            _ => false,
        };
        mana && keyword && tiers::given_terms(&cost.terms)
    }

    /// CR 118.9, 202.3: "pay life equal to its mana value". The source of a
    /// cast's price is the spell.
    pub fn life_of_spell() -> CostTerm {
        CostTerm::Life(CostN::Is(Amount::Total {
            set: SetExpr::source(),
            stat: Stat::ManaValue,
        }))
    }

    /// CR 601.2f: what it pays besides mana for a spell with this mana value.
    pub fn terms_for(&self, mana_value: &crate::Quantity) -> Vec<LockedTerm> {
        (self.cost().terms.locked(Some(mana_value), None)).map_or_else(|_| vec![], |terms| terms.0)
    }

    /// CR 702.34a, 118.9: flashback for the recipient's own mana cost.
    pub fn granted_flashback() -> Self {
        Self {
            keyword: Some(crate::CastKeyword::Flashback),
            then: Some(crate::CastDeparture::Exile),
            ..Self::instead(ManaPrice::own())
        }
    }

    /// CR 118.9: "without paying its mana cost".
    pub fn free() -> Self {
        Self::instead(crate::ManaCost::default())
    }
}
