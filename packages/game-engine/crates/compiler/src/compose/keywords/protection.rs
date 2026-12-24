//! CR 702.16a,g,h: one independently functioning protection per quality.
use super::*;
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
        if !self.keywords.is_empty() {
            let colors = self
                .keywords
                .into_iter()
                .filter_map(KeywordAbility::fixed_protection_color)
                .collect();
            out.push(kir::Change::ColorProtection {
                colors: kir::ColorsValue::Listed { colors },
            });
        }
        if !self.qualities.is_empty() {
            out.push(kir::Change::QualityProtection {
                qualities: self.qualities,
            });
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
                result.dynamic.push(kir::Change::ColorProtection {
                    colors: kir::ColorsValue::OutsideCommanderIdentity {},
                });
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
                    Category::Color => crate::operands::chosen_color(lasting).map(|of| {
                        kir::Change::ColorProtection {
                            colors: kir::ColorsValue::Chosen { of },
                        }
                    }),
                    Category::Player => crate::operands::the_chosen_player(lasting)
                        .map(|player| kir::Change::PlayerProtection { player }),
                    Category::CardType => {
                        crate::operands::chosen_card_type(lasting).map(|quality| {
                            kir::Change::QualityProtection {
                                qualities: vec![quality],
                            }
                        })
                    }
                    Category::CardName | Category::Parity => None,
                };
                result.dynamic.push(change.ok_or("chosen_value")?);
                result.names.push("the chosen quality".into());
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
                for field in crate::operands::present_fields(&f.filter) {
                    if !matches!(
                        field,
                        "types" | "subtypes" | "non_subtypes" | "supertypes" | "chosen_type"
                    ) {
                        return Err(format!("filter:{field}"));
                    }
                }
                if let Some(name) = f
                    .filter
                    .supertypes
                    .iter()
                    .flatten()
                    .find(|s| !kir::Supertype::named(s).is_some())
                {
                    return Err(format!("filter:{name}"));
                }
                let mut fixed = (*f.filter).clone();
                fixed.chosen_type = None;
                let mut quality =
                    crate::operands::lower_card_filter(&fixed).map_err(|_| "filter")?;
                let chosen = crate::operands::chosen_terms(&f.filter, lasting, "filter")
                    .map_err(|_| "filter:chosen_type")?;
                if !chosen.is_empty() {
                    quality.0.extend(chosen);
                    let qualities = vec![quality];
                    result
                        .dynamic
                        .push(kir::Change::QualityProtection { qualities });
                    result.names.push("the chosen quality".into());
                    continue;
                }
                quality
            }
            _ => return Err(variant(scope)),
        };
        result
            .names
            .push(quality.protection_name().ok_or("unspellable_quality")?);
        result.qualities.push(quality);
    }
    if !result.qualities.is_empty() && !kir::Pred::valid_protection(&result.qualities) {
        return Err("quality_list".into());
    }
    Ok(result)
}
