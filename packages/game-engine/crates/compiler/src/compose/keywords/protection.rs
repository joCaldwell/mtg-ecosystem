//! CR 702.16a,g,h: one independently functioning protection per quality.
use super::*;
use mtg_contracts::fixed_color_protection::{KEYWORDS, keyword_for_name};

#[derive(Default)]
pub(crate) struct Protection {
    pub(crate) dynamic: Option<kir::ColorsValue>,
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
        let mut out = Vec::new();
        if let Some(colors) = self.dynamic {
            out.push(kir::Change::ColorProtection { colors });
        }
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

pub(crate) fn protection(from: &[ast::ProtectionScope]) -> Result<Protection, String> {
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
                result.dynamic = Some(kir::ColorsValue::OutsideCommanderIdentity {});
                result
                    .names
                    .push("each color that's not in your commander's color identity".into());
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
            P::Multicolored(_) => kir::Pred(vec![kir::Atom::multicolored()]),
            P::Monocolored(_) => kir::Pred(vec![kir::Atom::monocolored()]),
            P::Filter(f) => {
                for field in crate::operands::present_fields(&f.filter) {
                    if !matches!(field, "types" | "subtypes" | "non_subtypes" | "supertypes") {
                        return Err(format!("filter:{field}"));
                    }
                }
                if let Some(name) = f
                    .filter
                    .supertypes
                    .iter()
                    .flatten()
                    .find(|s| !matches!(s.as_str(), "legendary" | "basic"))
                {
                    return Err(format!("filter:{name}"));
                }
                crate::operands::lower_card_filter(&f.filter).map_err(|_| "filter")?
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
