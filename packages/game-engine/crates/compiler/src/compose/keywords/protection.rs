//! CR 702.16a,g,h: one independently functioning protection per quality.
use super::*;
use crate::operands::{Printed, Thing};
use mtg_contracts::fixed_color_protection::{KEYWORDS, keyword_for_name};

#[derive(Default)]
pub(crate) struct Protection {
    /// Grants only a static ability or a resolving effect gives: what they
    /// name is read as the game is.
    pub(crate) dynamic: Vec<kir::Change>,
    pub(crate) keywords: Vec<KeywordAbility>,
    pub(crate) qualities: Vec<kir::Pred>,
    pub(super) names: Vec<String>,
}

impl Protection {
    pub(crate) fn phrase(&self) -> String {
        format!("protection from {}", self.words())
    }

    /// The printed qualities, as they follow "from".
    pub(super) fn words(&self) -> String {
        let mut text = String::new();
        for (i, name) in self.names.iter().enumerate() {
            if i != 0 {
                text.push_str(if self.names.len() == 2 {
                    " and from "
                } else if i + 1 == self.names.len() {
                    ", and from "
                } else {
                    ", from "
                });
            }
            text.push_str(name);
        }
        text
    }

    pub(crate) fn changes(self) -> Vec<kir::Change> {
        let mut out = self.dynamic;
        let mut qualities = self.qualities;
        for name in self.keywords {
            if name == KeywordAbility::ProtectionFromEverything {
                out.push(kir::ProtectionFrom::Everything.grant());
            } else if let Some(color) = name.fixed_protection_color() {
                qualities.push(kir::Pred(vec![kir::Atom::Color { color }]));
            }
        }
        if !qualities.is_empty() {
            out.push(kir::ProtectionFrom::Qualities(qualities).grant());
        }
        out
    }
}

/// `lasting`: whether the words are read once the resolution has ended
/// ([`crate::operands::chosen_color`]).
pub(crate) fn protection(
    from: &[ast::ProtectionScope],
    lasting: bool,
) -> Result<Protection, String> {
    use ast::ProtectionScope as P;
    let mut result = Protection::default();
    if from.is_empty() {
        return Err("empty".into());
    }
    for scope in from {
        let quality = match scope {
            P::ColorsOutsideCommanderIdentity(x)
                if from.len() == 1 && matches!(*x.whose, ast::PlayerRef::You(_)) =>
            {
                result
                    .dynamic
                    .push(kir::ProtectionFrom::OutsideCommanderIdentity.grant());
                result
                    .names
                    .push("each color that's not in your commander's color identity".into());
                continue;
            }
            P::ChosenValue(chosen)
                if chosen.value.which == ast::ObjectFilterChosenColorWhich::Chosen =>
            {
                use ast::ChosenValueCategory as Category;
                let change = match chosen.value.category {
                    Category::Color => crate::operands::chosen_color(lasting)
                        .map(|of| kir::ProtectionFrom::ChosenColors(of).grant()),
                    Category::Player => crate::operands::the_chosen_player(lasting)
                        .map(|player| kir::ProtectionFrom::Player(player).grant()),
                    Category::CardType => crate::operands::chosen_card_type(lasting)
                        .map(|quality| kir::ProtectionFrom::Qualities(vec![quality]).grant()),
                    Category::CardName | Category::Parity => None,
                };
                result.dynamic.push(change.ok_or("chosen_value")?);
                result.names.push("the chosen quality".into());
                continue;
            }
            P::Everything(_) if from.len() == 1 => {
                result
                    .keywords
                    .push(KeywordAbility::ProtectionFromEverything);
                result.names.push("everything".into());
                continue;
            }
            P::Player(p) if from.len() == 1 && lasting => {
                let who = crate::operands::players(&p.player, &mut Printed::rule())
                    .map_err(|_| "player")?
                    .all();
                if !who.is_opponents_of_you() {
                    return Err("player".into());
                }
                result
                    .dynamic
                    .push(kir::ProtectionFrom::Player(who).grant());
                result.names.push("each of your opponents".into());
                continue;
            }
            P::AllColors(_) if from.len() == 1 => {
                result.keywords.extend(KEYWORDS);
                result.names.push("each color".into());
                continue;
            }
            P::Color(color) => {
                let name = color.color.as_str();
                let k = keyword_for_name(name).ok_or("color")?;
                if result.keywords.contains(&k) {
                    return Err("repeated".into());
                }
                result.keywords.push(k);
                result.names.push(name.to_owned());
                continue;
            }
            P::Colorless(_) => kir::Pred::colorless(),
            P::Multicolored(_) => kir::Pred(vec![kir::Atom::multicolored()]),
            P::Monocolored(_) => kir::Pred(vec![kir::Atom::monocolored()]),
            P::Filter(f) => {
                let quality = Printed::rule()
                    .lasting_if(lasting)
                    .describe(&f.filter, Thing::Source)
                    .map_err(|_| "filter")?;
                if f.filter.chosen_type.is_some() {
                    let qualities = vec![quality];
                    result
                        .dynamic
                        .push(kir::ProtectionFrom::Qualities(qualities).grant());
                    result.names.push("the chosen quality".into());
                    continue;
                }
                quality
            }
            _ => return Err(variant(scope)),
        };
        result
            .names
            .push(kir::nouns::quality(&quality).ok_or("unspellable_quality")?);
        result.qualities.push(quality);
    }
    if !result.qualities.is_empty() && !kir::Pred::valid_protection(&result.qualities) {
        return Err("quality_list".into());
    }
    Ok(result)
}
