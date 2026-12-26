//! CR 702: the one list of keyword names, what the rules ask of a name
//! alone, and the record of one keyword an object has.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::{
    Capability, CardKind, Quantity,
    kir::{Atom, Pred},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de, ser::SerializeStruct};

/// The objects a keyword works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeywordHolder {
    Any,
    Permanent,
    Creature,
}

/// What contracts and core ask of a keyword's name, without its abilities.
#[derive(Clone, Copy, Debug)]
pub struct KeywordFacts {
    pub holder: KeywordHolder,
    /// The name is the whole ability: rules read it, and no other ability
    /// comes with it. Any other name comes with the abilities it stands for.
    pub whole: bool,
    /// An effect may give it to a permanent, or take it away.
    pub given: bool,
    /// CR 122.1b: a counter gives the name alone, so exalted and decayed,
    /// which need a trigger, can't be one.
    pub counter: bool,
    /// The numbers of several instances are added (CR 702.164b).
    pub adds_up: bool,
    /// It has a quality its rule reads (CR 702.11d, 702.14a).
    pub quality: bool,
    pub(crate) capability: Option<Capability>,
}

/// A name rules read by itself.
const fn whole(holder: KeywordHolder, capability: Capability) -> KeywordFacts {
    KeywordFacts {
        holder,
        whole: true,
        given: true,
        counter: false,
        adds_up: false,
        quality: false,
        capability: Some(capability),
    }
}

/// [`whole`], also as a counter.
const fn counter(holder: KeywordHolder, capability: Capability) -> KeywordFacts {
    KeywordFacts {
        counter: true,
        ..whole(holder, capability)
    }
}

/// A name no effect gives or takes: it is read from the printed card, or
/// has a change of its own.
const fn printed(holder: KeywordHolder, capability: Capability) -> KeywordFacts {
    KeywordFacts {
        given: false,
        ..whole(holder, capability)
    }
}

/// A name whose abilities come with it, printed or given.
const fn made() -> KeywordFacts {
    KeywordFacts {
        holder: KeywordHolder::Any,
        whole: false,
        given: true,
        counter: false,
        adds_up: false,
        quality: false,
        capability: None,
    }
}

/// A name of a card's casting, its deck or its characteristics.
const fn card() -> KeywordFacts {
    KeywordFacts {
        given: false,
        ..made()
    }
}

macro_rules! keywords {
    ($($(#[$note:meta])* $name:ident $text:literal $facts:expr;)*) => {
        /// A keyword ability's name, written as the parser spells it.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, JsonSchema)]
        pub enum KeywordAbility {
            $($(#[$note])* #[serde(rename = $text)] $name,)*
        }

        impl KeywordAbility {
    /// CR 113.6k: whether an effect may give it to a card that is neither a
    /// permanent nor a spell.
    pub fn given_to_cards(self) -> bool {
        use KeywordAbility::*;
        matches!(
            self,
            Embalm | Encore | Escape | Eternalize | Flashback | Foretell | Harmonize
                | JumpStart | Madness | Mayhem | Miracle | Plot | Retrace | Scavenge
                | Unearth | Warp
        )
    }

            pub const ALL: &'static [Self] = &[$(Self::$name,)*];

            pub const fn name(self) -> &'static str {
                match self { $(Self::$name => $text,)* }
            }

            pub const fn facts(self) -> KeywordFacts {
                use Capability::*;
                use KeywordHolder::*;
                match self { $(Self::$name => $facts,)* }
            }

            /// The keyword of exactly this name.
            pub fn named(name: &str) -> Option<Self> {
                match name { $($text => Some(Self::$name),)* _ => None }
            }
        }

        impl<'de> Deserialize<'de> for KeywordAbility {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                // The schema publishes strings; serde's other spelling of a
                // unit variant is not accepted.
                let name = String::deserialize(d)?;
                Self::named(&name).ok_or_else(|| de::Error::unknown_variant(&name, &[$($text,)*]))
            }
        }
    };
}

keywords! {
    Cipher "cipher" made();
    /// CR 702.131b: static ascend on a permanent.
    Ascend "ascend" printed(Permanent, PlayerDesignationV1);
    /// CR 702.195a: any time you control three artifacts, Sagas and legendary
    /// permanents.
    Storied "storied" printed(Permanent, PlayerDesignationV1);
    /// CR 702.179a: a player who controls one and has no speed gets speed 1.
    StartYourEngines "start your engines!" printed(Permanent, PlayerDesignationV1);
    /// CR 702.145: day and night turn these permanents over.
    Daybound "daybound" printed(Permanent, DayNightV1);
    Nightbound "nightbound" printed(Permanent, DayNightV1);
    /// It never works on the battlefield.
    Flash "flash" printed(Permanent, FlashV1);
    Hexproof "hexproof" counter(Permanent, AttachmentsV1);
    /// CR 502.1, 702.26a: the active player's phasing event.
    Phasing "phasing" whole(Permanent, PhaseOutV1);
    Shroud "shroud" whole(Permanent, AttachmentsV1);
    Defender "defender" whole(Creature, DefenderV1);
    Flying "flying" counter(Creature, FlyingV1);
    Reach "reach" counter(Creature, ReachV1);
    Vigilance "vigilance" counter(Creature, VigilanceV1);
    Haste "haste" counter(Creature, HasteV1);
    Lifelink "lifelink" counter(Creature, LifelinkV1);
    Deathtouch "deathtouch" counter(Creature, DeathtouchV1);
    /// CR 702.80c, 702.90e: wither and infect determine the results of
    /// damage from any object, in any zone.
    Wither "wither" whole(Any, MinusOneCountersV1);
    Infect "infect" whole(Any, MinusOneCountersV1);
    Indestructible "indestructible" counter(Permanent, IndestructibleV1);
    Trample "trample" counter(Creature, TrampleV1);
    FirstStrike "first strike" counter(Creature, FirstStrikeV1);
    DoubleStrike "double strike" counter(Creature, DoubleStrikeV1);
    Menace "menace" counter(Creature, MenaceV1);
    Plainswalk "plainswalk" whole(Creature, BasicLandwalkV1);
    Islandwalk "islandwalk" whole(Creature, BasicLandwalkV1);
    Swampwalk "swampwalk" whole(Creature, BasicLandwalkV1);
    Mountainwalk "mountainwalk" whole(Creature, BasicLandwalkV1);
    Forestwalk "forestwalk" whole(Creature, BasicLandwalkV1);
    /// CR 702.16a,g: one colour each; given only as
    /// [`crate::kir::Change::Protection`].
    ProtectionFromWhite "protection_from_white" printed(Creature, FixedColorProtectionV1);
    ProtectionFromBlue "protection_from_blue" printed(Creature, FixedColorProtectionV1);
    ProtectionFromBlack "protection_from_black" printed(Creature, FixedColorProtectionV1);
    ProtectionFromRed "protection_from_red" printed(Creature, FixedColorProtectionV1);
    ProtectionFromGreen "protection_from_green" printed(Creature, FixedColorProtectionV1);
    /// CR 702.16j: from every source.
    ProtectionFromEverything "protection_from_everything" printed(Creature, ProtectionFromEverythingV1);
    /// CR 702.13, 702.28, 702.31, 702.36, 702.118: which creatures can block
    /// it (and, for shadow, be blocked by it).
    Intimidate "intimidate" whole(Creature, EvasionKeywordsV1);
    Shadow "shadow" counter(Creature, EvasionKeywordsV1);
    Horsemanship "horsemanship" whole(Creature, EvasionKeywordsV1);
    Fear "fear" whole(Creature, EvasionKeywordsV1);
    Skulk "skulk" whole(Creature, EvasionKeywordsV1);
    Flanking "flanking" KeywordFacts { capability: Some(FlankingV1), ..made() };
    /// CR 702.147a: block legality reads the name.
    Decayed "decayed" KeywordFacts { capability: Some(DecayedV1), ..made() };
    /// CR 702.155a: its Saga's chapters read the name the turn it enters.
    ReadAhead "read ahead" printed(Permanent, SagaV1);
    /// CR 702.160: the printed box supplies alternate characteristics.
    Prototype "prototype" card();
    /// CR 702.62b: "suspended" reads the name in exile.
    Suspend "suspend" KeywordFacts { capability: Some(SuspendV1), ..card() };
    /// CR 702.164a-c, 120.3g: combat damage reads the total number.
    Toxic "toxic" KeywordFacts { adds_up: true, ..whole(Creature, PlayerCountersV1) };
    /// CR 702.11d: opponents can't target it with what has the quality.
    HexproofFrom "hexproof from" KeywordFacts { quality: true, ..whole(Permanent, AttachmentsV1) };
    /// CR 702.14a: for lands that aren't one of the basic types alone. The
    /// quality is that of the land.
    Landwalk "landwalk" KeywordFacts { quality: true, ..whole(Creature, BasicLandwalkV1) };

    Afflict "afflict" made();
    Afterlife "afterlife" made();
    Amplify "amplify" made();
    Annihilator "annihilator" made();
    Backup "backup" made();
    BattleCry "battle cry" made();
    Bloodthirst "bloodthirst" made();
    /// Boast, exhaust and power-up label one activated ability.
    Boast "boast" card();
    Bushido "bushido" made();
    Champion "champion" made();
    Craft "craft" made();
    Crew "crew" made();
    Station "station" made();
    /// CR 702.29f: typecycling abilities are cycling abilities.
    Cycling "cycling" made();
    Dethrone "dethrone" made();
    Devour "devour" made();
    Echo "echo" made();
    Embalm "embalm" made();
    Encore "encore" made();
    Equip "equip" made();
    Eternalize "eternalize" made();
    Soulbond "soulbond" made();
    Evolve "evolve" made();
    Exalted "exalted" made();
    Exhaust "exhaust" card();
    Exploit "exploit" made();
    Extort "extort" made();
    Fabricate "fabricate" made();
    ForMirrodin "for mirrodin!" made();
    Graft "graft" made();
    Hideaway "hideaway" made();
    JobSelect "job select" made();
    LevelUp "level up" made();
    LivingWeapon "living weapon" made();
    Melee "melee" made();
    Mentor "mentor" made();
    Modular "modular" made();
    Myriad "myriad" made();
    Ninjutsu "ninjutsu" made();
    Outlast "outlast" made();
    Persist "persist" made();
    PowerUp "power-up" card();
    Prowess "prowess" made();
    Rampage "rampage" made();
    Ravenous "ravenous" made();
    Reconfigure "reconfigure" made();
    Recover "recover" made();
    Reinforce "reinforce" made();
    Renown "renown" made();
    Riot "riot" made();
    Saddle "saddle" made();
    Scavenge "scavenge" made();
    Soulshift "soulshift" made();
    Sunburst "sunburst" made();
    Training "training" made();
    Transmute "transmute" made();
    Tribute "tribute" made();
    Typecycling "typecycling" made();
    UmbraArmor "umbra armor" made();
    Undying "undying" made();
    Unleash "unleash" made();
    Unearth "unearth" made();
    Vanishing "vanishing" made();
    CumulativeUpkeep "cumulative upkeep" made();
    Fading "fading" made();
    Firebending "firebending" made();
    Frenzy "frenzy" made();
    Increment "increment" made();
    Ingest "ingest" made();
    Mobilize "mobilize" made();
    Poisonous "poisonous" made();
    Provoke "provoke" made();
    Ward "ward" made();

    Affinity "affinity" card();
    Aftermath "aftermath" card();
    Awaken "awaken" card();
    Bargain "bargain" card();
    Bestow "bestow" card();
    Blitz "blitz" card();
    Buyback "buyback" card();
    Cascade "cascade" card();
    Casualty "casualty" card();
    Changeling "changeling" card();
    Cleave "cleave" card();
    Conspire "conspire" card();
    Convoke "convoke" card();
    Dash "dash" card();
    Delve "delve" card();
    Demonstrate "demonstrate" card();
    Devoid "devoid" card();
    Disguise "disguise" card();
    Disturb "disturb" card();
    Dredge "dredge" card();
    Emerge "emerge" card();
    Enchant "enchant" card();
    Entwine "entwine" card();
    Escalate "escalate" card();
    Escape "escape" card();
    Evoke "evoke" card();
    Flashback "flashback" card();
    Foretell "foretell" card();
    Freerunning "freerunning" card();
    Fuse "fuse" card();
    Gift "gift" card();
    Gravestorm "gravestorm" card();
    Harmonize "harmonize" card();
    Impending "impending" card();
    Improvise "improvise" card();
    JumpStart "jump-start" card();
    Kicker "kicker" card();
    Madness "madness" card();
    Mayhem "mayhem" card();
    Megamorph "megamorph" card();
    Miracle "miracle" card();
    Morph "morph" card();
    /// CR 702.33c.
    Multikicker "multikicker" card();
    Mutate "mutate" card();
    Offspring "offspring" card();
    Overload "overload" card();
    Plot "plot" card();
    Prowl "prowl" card();
    Rebound "rebound" card();
    Replicate "replicate" card();
    Retrace "retrace" card();
    Sneak "sneak" card();
    Spectacle "spectacle" card();
    SplitSecond "split second" card();
    Squad "squad" card();
    Storm "storm" card();
    Surge "surge" card();
    Teamwork "teamwork" card();
    Undaunted "undaunted" card();
    Warp "warp" card();
    WebSlinging "web-slinging" card();

    /// CR 702.124a: the partner abilities change deck construction.
    Partner "partner" card();
    PartnerWith "partner with" card();
    PartnerFriendsForever "partner—friends forever" card();
    PartnerCharacterSelect "partner—character select" card();
    PartnerSurvivors "partner—survivors" card();
    FriendsForever "friends forever" card();
    DoctorsCompanion "doctor's companion" card();
    ChooseABackground "choose a background" card();
}

impl KeywordAbility {
    /// Whether an effect that says "`family`" means this keyword too. The
    /// rule of a keyword itself always asks for its exact name.
    pub fn counts_as(self, family: Self) -> bool {
        self == family
            || match family {
                // CR 702.11d.
                Self::Hexproof => self == Self::HexproofFrom,
                // CR 702.14a.
                Self::Landwalk => self.basic_landwalk_type().is_some(),
                // CR 702.29f.
                Self::Cycling => self == Self::Typecycling,
                // CR 702.33c.
                Self::Kicker => self == Self::Multikicker,
                // CR 702.37b.
                Self::Morph => self == Self::Megamorph,
                _ => false,
            }
    }

    /// CR 702.124a: a partner ability, which works before the game.
    pub fn deck_construction(self) -> bool {
        matches!(
            self,
            Self::Partner
                | Self::PartnerWith
                | Self::PartnerFriendsForever
                | Self::PartnerCharacterSelect
                | Self::PartnerSurvivors
                | Self::FriendsForever
                | Self::DoctorsCompanion
                | Self::ChooseABackground
        )
    }
}

/// One keyword an object has. Only what a rule reads later is kept: the
/// number and quality of an ability that comes with it are in that ability.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Keyword {
    pub name: KeywordAbility,
    pub amount: Option<Quantity>,
    pub quality: Option<Pred>,
}

impl From<KeywordAbility> for Keyword {
    fn from(name: KeywordAbility) -> Self {
        Self {
            name,
            amount: None,
            quality: None,
        }
    }
}

impl Keyword {
    /// Whether `held` keeps this one beside its equals.
    pub fn joins<'a>(&self, held: impl IntoIterator<Item = &'a Self>) -> bool {
        self.name.facts().adds_up || !held.into_iter().any(|k| k == self)
    }

    /// The numbers of every instance of `name`, added (CR 702.164b).
    pub fn total(held: &[Self], name: KeywordAbility) -> Quantity {
        let mut total = Quantity::zero();
        for amount in held.iter().filter(|k| k.name == name) {
            total.add(amount.amount.as_ref().unwrap_or(&Quantity::zero()));
        }
        total
    }

    /// It has a number or a quality exactly if a rule reads one.
    fn complete(&self) -> bool {
        let facts = self.name.facts();
        (match &self.amount {
            Some(amount) => facts.adds_up && *amount > Quantity::zero(),
            None => !facts.adds_up,
        }) && match &self.quality {
            Some(quality) => facts.quality && quality.fixed_quality() && self.words().is_some(),
            None => !facts.quality,
        }
    }

    /// The keyword as rules text prints it, or `None` for a quality without
    /// printed words.
    pub fn words(&self) -> Option<String> {
        let name = self.name.name().replace('_', " ");
        Some(match (&self.amount, &self.quality) {
            (Some(amount), _) => format!("{name} {amount}"),
            (None, None) => name,
            (None, Some(quality)) if self.name == KeywordAbility::Landwalk => {
                let mut before = String::new();
                let mut land = "land".to_owned();
                for atom in &quality.0 {
                    match atom {
                        Atom::Supertype { supertype } => {
                            before.push_str(&format!("{} ", supertype.word()));
                        }
                        atom if atom.denied() == Some(&Atom::BASIC) => {
                            before.push_str("nonbasic ");
                        }
                        Atom::Type {
                            kind: CardKind::Artifact,
                        } => before.push_str("artifact "),
                        Atom::Subtype { subtype } => land = subtype.to_lowercase(),
                        _ => return None,
                    }
                }
                format!("{before}{land}walk")
            }
            (None, Some(quality)) => format!("{name} {}", crate::kir::nouns::quality(quality)?),
        })
    }
}

/// Whether one object can have these: each is complete, and a name that is a
/// whole ability stands once. Instances of any other keyword each count
/// (CR 702.108b), and the numbers of some are added.
pub(crate) fn keywords_fit(keywords: &[Keyword]) -> bool {
    keywords.iter().enumerate().all(|(i, k)| {
        let facts = k.name.facts();
        k.complete() && (!facts.whole || facts.adds_up || !keywords[..i].contains(k))
    })
}

/// Questions about the keywords an object has.
pub trait KeywordList {
    /// Exactly this keyword, as the keyword's own rule asks.
    fn has(&self, name: KeywordAbility) -> bool;
    /// This keyword or one of its family, as an effect that names it asks.
    fn has_any(&self, family: KeywordAbility) -> bool;
}

impl KeywordList for [Keyword] {
    fn has(&self, name: KeywordAbility) -> bool {
        self.iter().any(|k| k.name == name)
    }
    fn has_any(&self, family: KeywordAbility) -> bool {
        self.iter().any(|k| k.name.counts_as(family))
    }
}

impl KeywordList for [KeywordAbility] {
    fn has(&self, name: KeywordAbility) -> bool {
        self.contains(&name)
    }
    fn has_any(&self, family: KeywordAbility) -> bool {
        self.iter().any(|k| k.counts_as(family))
    }
}

/// The written form of a [`Keyword`] with more than a name.
#[mtg_de::via_value(crate)]
#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "KeywordValue")]
#[serde(deny_unknown_fields)]
struct Full {
    name: KeywordAbility,
    #[serde(default)]
    amount: Option<Quantity>,
    #[serde(default)]
    quality: Option<Pred>,
}

/// A keyword with only a name is written as the bare name.
#[mtg_de::via_value(crate)]
#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "Keyword")]
#[serde(untagged)]
enum Written {
    Name(KeywordAbility),
    Full(Full),
}

impl Serialize for Keyword {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Self {
            name,
            amount,
            quality,
        } = self;
        if amount.is_none() && quality.is_none() {
            return name.serialize(s);
        }
        let fields = 1 + usize::from(amount.is_some()) + usize::from(quality.is_some());
        let mut out = s.serialize_struct("Keyword", fields)?;
        out.serialize_field("name", name)?;
        if let Some(amount) = amount {
            out.serialize_field("amount", amount)?;
        }
        if let Some(quality) = quality {
            out.serialize_field("quality", quality)?;
        }
        out.end()
    }
}

impl<'de> Deserialize<'de> for Keyword {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match Written::deserialize(d)? {
            Written::Name(name) => name.into(),
            Written::Full(Full {
                name,
                amount,
                quality,
            }) => {
                // One written form for each keyword.
                if amount.is_none() && quality.is_none() {
                    return Err(de::Error::custom("a keyword with only a name is its name"));
                }
                Self {
                    name,
                    amount,
                    quality,
                }
            }
        })
    }
}

impl JsonSchema for Keyword {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        Written::schema_name()
    }
    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        Written::json_schema(generator)
    }
}
