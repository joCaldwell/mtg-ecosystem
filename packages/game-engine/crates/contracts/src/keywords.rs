use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KeywordAbility {
    // CR 702.131b: static ascend on a permanent.
    Ascend,
    // CR 702.145: day and night turn these permanents over.
    Daybound,
    Nightbound,
    Flash,
    Hexproof,
    Shroud,
    Defender,
    Flying,
    Reach,
    Vigilance,
    Haste,
    Lifelink,
    Deathtouch,
    // CR 702.80, 702.90: these keywords determine the results of damage.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    Wither,
    Infect,
    Indestructible,
    Trample,
    #[serde(rename = "first strike")]
    FirstStrike,
    #[serde(rename = "double strike")]
    DoubleStrike,
    Menace,
    Plainswalk,
    Islandwalk,
    Swampwalk,
    Mountainwalk,
    Forestwalk,
    ProtectionFromWhite,
    ProtectionFromBlue,
    ProtectionFromBlack,
    ProtectionFromRed,
    ProtectionFromGreen,
    // CR 702.16j: intrinsic battlefield protection from every source.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    ProtectionFromEverything,
    // CR 702.13, 702.28, 702.31, 702.36, 702.118: evasion abilities that
    // restrict which creatures can block (and, for shadow, be blocked by).
    Intimidate,
    Shadow,
    Horsemanship,
    Fear,
    Skulk,
    // CR 702.25a: flanking is a triggered ability; this marker is what "a
    // creature without flanking" reads. Each printed instance is its own
    // trigger, and nothing grants or removes the marker alone.
    Flanking,
    // CR 702.147a: filters and block legality read this marker. Its
    // attack trigger is compiled alongside it.
    Decayed,
    // CR 702.62a-b: suspend's hand action and two exile triggers are
    // compiled abilities; this marker is what "suspended" and "has suspend"
    // read. A grant of suspend carries the triggers with it.
    Suspend,
}

impl<'de> Deserialize<'de> for KeywordAbility {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // The executable schema publishes string keywords. Do not accept serde's
        // alternative externally-tagged unit-map spelling as an IR vocabulary.
        match String::deserialize(d)?.as_str() {
            "ascend" => Ok(Self::Ascend),
            "daybound" => Ok(Self::Daybound),
            "nightbound" => Ok(Self::Nightbound),
            "flash" => Ok(Self::Flash),
            "defender" => Ok(Self::Defender),
            "flying" => Ok(Self::Flying),
            "reach" => Ok(Self::Reach),
            "vigilance" => Ok(Self::Vigilance),
            "haste" => Ok(Self::Haste),
            "lifelink" => Ok(Self::Lifelink),
            "deathtouch" => Ok(Self::Deathtouch),
            "wither" => Ok(Self::Wither),
            "infect" => Ok(Self::Infect),
            "indestructible" => Ok(Self::Indestructible),
            "trample" => Ok(Self::Trample),
            "first strike" => Ok(Self::FirstStrike),
            "double strike" => Ok(Self::DoubleStrike),
            "menace" => Ok(Self::Menace),
            "plainswalk" => Ok(Self::Plainswalk),
            "islandwalk" => Ok(Self::Islandwalk),
            "swampwalk" => Ok(Self::Swampwalk),
            "mountainwalk" => Ok(Self::Mountainwalk),
            "forestwalk" => Ok(Self::Forestwalk),
            "protection_from_white" => Ok(Self::ProtectionFromWhite),
            "protection_from_blue" => Ok(Self::ProtectionFromBlue),
            "protection_from_black" => Ok(Self::ProtectionFromBlack),
            "protection_from_red" => Ok(Self::ProtectionFromRed),
            "protection_from_green" => Ok(Self::ProtectionFromGreen),
            "protection_from_everything" => Ok(Self::ProtectionFromEverything),
            "hexproof" => Ok(Self::Hexproof),
            "shroud" => Ok(Self::Shroud),
            "intimidate" => Ok(Self::Intimidate),
            "shadow" => Ok(Self::Shadow),
            "horsemanship" => Ok(Self::Horsemanship),
            "fear" => Ok(Self::Fear),
            "skulk" => Ok(Self::Skulk),
            "flanking" => Ok(Self::Flanking),
            "decayed" => Ok(Self::Decayed),
            "suspend" => Ok(Self::Suspend),

            other => Err(de::Error::unknown_variant(
                other,
                &[
                    "daybound",
                    "nightbound",
                    "flash",
                    "defender",
                    "flying",
                    "reach",
                    "vigilance",
                    "haste",
                    "lifelink",
                    "deathtouch",
                    "wither",
                    "infect",
                    "indestructible",
                    "trample",
                    "first strike",
                    "double strike",
                    "menace",
                    "plainswalk",
                    "islandwalk",
                    "swampwalk",
                    "mountainwalk",
                    "forestwalk",
                    "protection_from_white",
                    "protection_from_blue",
                    "protection_from_black",
                    "protection_from_red",
                    "protection_from_green",
                    "protection_from_everything",
                    "hexproof",
                    "shroud",
                    "intimidate",
                    "shadow",
                    "horsemanship",
                    "fear",
                    "skulk",
                    "flanking",
                    "decayed",
                    "suspend",
                ],
            )),
        }
    }
}
