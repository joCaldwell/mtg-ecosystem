use super::*;

/// CR 111.1, 111.4: one quantity and its own token characteristics.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TokenPart {
    pub count: Amount,
    pub token: TokenSpec,
}

impl TokenPart {
    /// CR 707.2, 707.9: only a sole copy has an original and copy exceptions.
    pub fn sole_copy(parts: &[Self]) -> Option<&TokenSpec> {
        match parts {
            [part] if matches!(part.token, TokenSpec::Copy { .. }) => Some(&part.token),
            _ => None,
        }
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "token", rename_all = "snake_case", deny_unknown_fields)]
pub enum TokenSpec {
    /// CR 111.3-111.4, 111.10: a token with exactly this recipe's
    /// characteristics; a predefined token's row, as its effect modified it.
    Recipe(TokenRecipe),
    /// CR 111.1, 707.2: a token that's a copy of the object `original`
    /// names on the battlefield, read once as the step is performed, or
    /// as it last existed once it has left (CR 400.7, 608.2h). Its
    /// copiable values are the original's, with `exceptions` (CR 707.9);
    /// counters, status and other effects are not copied.
    Copy {
        original: Ref,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exceptions: Vec<CopyException>,
    },
}

impl TokenSpec {
    /// CR 111.1, 608.2h: whether `created`, a created token's saved spec,
    /// is one this spec made ([`TokenRecipe::made`]).
    pub fn made(&self, created: &Self) -> bool {
        match (self, created) {
            (Self::Recipe(recipe), Self::Recipe(created)) => recipe.made(created),
            _ => self == created,
        }
    }
}
