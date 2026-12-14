//! Intrinsic creature protection from named colors, CR 702.16a–g.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const COLORS: [(Color, &str, KeywordAbility); 5] = [
    (Color::W, "white", KeywordAbility::ProtectionFromWhite),
    (Color::U, "blue", KeywordAbility::ProtectionFromBlue),
    (Color::B, "black", KeywordAbility::ProtectionFromBlack),
    (Color::R, "red", KeywordAbility::ProtectionFromRed),
    (Color::G, "green", KeywordAbility::ProtectionFromGreen),
];

impl KeywordAbility {
    pub fn fixed_protection_color(self) -> Option<Color> {
        COLORS
            .iter()
            .find_map(|(color, _, keyword)| (*keyword == self).then_some(*color))
    }

    /// Protection from one colour or each colour: granted only as
    /// [`crate::kir::Change::ColorProtection`] (CR 702.16a, 702.16g).
    pub fn is_color_protection(self) -> bool {
        self == Self::ProtectionFromEachColor || self.fixed_protection_color().is_some()
    }
}

pub fn color_name(color: Color) -> Option<&'static str> {
    COLORS
        .iter()
        .find_map(|(c, name, _)| (*c == color).then_some(*name))
}

/// The five separate qualities used by protection from each color (CR 702.16g).
pub const KEYWORDS: [KeywordAbility; 5] = [
    COLORS[0].2,
    COLORS[1].2,
    COLORS[2].2,
    COLORS[3].2,
    COLORS[4].2,
];

pub fn keyword_for_name(name: &str) -> Option<KeywordAbility> {
    COLORS
        .iter()
        .find_map(|(_, color_name, keyword)| (*color_name == name).then_some(*keyword))
}

/// The protection keyword of one colour (CR 702.16g).
pub fn keyword_for_color(color: Color) -> Option<&'static KeywordAbility> {
    static GRANTED: [KeywordAbility; 5] = KEYWORDS;
    GRANTED
        .iter()
        .find(|k| k.fixed_protection_color() == Some(color))
}
