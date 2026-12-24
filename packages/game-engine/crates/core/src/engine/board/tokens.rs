//! Which token a board's facts describe. They never say who made it, and
//! the token is refused unless one recipe gives exactly those facts.
//! CR 111.3-111.4, 111.10, 208.2a, 702.1.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::BoardRefusalCode as Code;
use super::inspect::Lookup;
use super::*;
use crate::engine::tokens::{TOKEN_ID_START, TokenIdentity, TokenTemplate, token_copy_definition};
use mtg_contracts::kir::{
    Amount, EventChange, Node, Replacement, StaticEffect, StaticRule, TokenSpec, Verb,
};
use mtg_contracts::{PredefinedToken, PrintedAbilities, TokenRecipe};
use serde::de::value::{Error as NameError, StrDeserializer};

/// The recipe of a board's token, and the card whose text gave it.
pub(super) struct Found<'a> {
    pub recipe: TokenRecipe,
    maker: Option<&'a str>,
}

/// A token the board put on the battlefield, in every game it starts, or the
/// values one of its cards is a copy of.
pub(in crate::engine) struct LoadedToken {
    /// The token, or the card.
    pub(super) handle: BoardHandle,
    /// CR 707.2: a card is a copy of it. No object is it, as once a token a
    /// permanent copied has ceased to exist.
    pub(super) copied: bool,
    pub owner: PlayerId,
    pub controller: PlayerId,
    pub identity: TokenIdentity,
    pub maker: Option<String>,
}

impl LoadedBoard {
    /// The token `card` was loaded as: the board's are the first token ids.
    pub(in crate::engine) fn token(&self, card: CardId) -> Option<&LoadedToken> {
        let index = card.0.checked_sub(TOKEN_ID_START)?;
        self.tokens.get(usize::try_from(index).ok()?)
    }

    pub(in crate::engine) fn token_count(&self) -> usize {
        self.tokens.len()
    }

    /// The identity with the values the card `handle` is a copy of.
    pub(super) fn copied(&self, handle: &BoardHandle) -> Option<CardId> {
        let mut copied = self.tokens.iter().filter(|token| token.copied);
        let found = copied.find(|token| token.handle == *handle)?;
        Some(found.identity.source.card)
    }
}

/// The Oracle IDs of the catalog `board` plays with: its cards, each card one
/// of them or a token copies, and each maker a token's recipe comes from.
pub(super) fn catalog_ids<'a>(board: &'a BoardStart, lookup: &Lookup<'_>) -> BTreeSet<&'a str> {
    let mut ids = board.oracle_ids();
    ids.extend(identities(board).filter_map(|(_, _, token)| match token {
        BoardTokenIs::Described(token) => find(token, lookup).ok()?.maker,
        BoardTokenIs::CopyOf(id) => Some(id),
    }));
    ids
}

/// The board's tokens in battlefield order, then what each of its copying
/// cards is a copy of.
pub(super) fn loaded(board: &BoardStart, lookup: &Lookup<'_>) -> Result<Vec<LoadedToken>, String> {
    let rows = identities(board).zip(TOKEN_ID_START..);
    rows.map(|((permanent, part, token), id)| {
        let card = CardId(id);
        let (definition, spec, maker) = match token {
            BoardTokenIs::Described(token) => {
                let found = find(token, lookup).map_err(|code| format!("board token: {code:?}"))?;
                (
                    found.recipe.definition(format!("token:{id}")),
                    TokenTemplate::Recipe(found.recipe),
                    found.maker.map(str::to_owned),
                )
            }
            BoardTokenIs::CopyOf(copied) => {
                let printed = lookup(copied).map_err(|gap| format!("board copy: {gap:?}"))?;
                let board_oracle_id = copied.to_owned();
                (
                    token_copy_definition(printed, card),
                    TokenTemplate::BoardCopy { board_oracle_id },
                    None,
                )
            }
        };
        Ok(LoadedToken {
            handle: part.handle.clone(),
            copied: part.kind.copying().is_some(),
            owner: part.owner,
            controller: permanent.controller,
            identity: TokenIdentity {
                source: ObjectId {
                    card,
                    incarnation: 0,
                    face: CardFace::Front,
                },
                definition: Some(definition),
                spec,
                origin: None,
                replaced_by: None,
            },
            maker,
        })
    })
    .collect()
}

/// Each token, then what each copying card is a copy of, with the permanent
/// the token or card is or is part of.
fn identities(
    board: &BoardStart,
) -> impl Iterator<Item = (&BoardPermanent, Part<'_>, BoardTokenIs<'_>)> {
    let parts = || {
        let permanents = board.battlefield.iter();
        permanents.flat_map(|p| p.parts().map(move |part| (p, part)))
    };
    let tokens = parts().filter_map(|(p, part)| Some((p, part, part.kind.token()?)));
    let copied = parts().filter_map(|(p, part)| Some((p, part, part.kind.copying()?)));
    tokens.chain(copied)
}

/// The one recipe with exactly `token`'s facts: a maker's, else the rules'
/// own (CR 111.10), else one its simple keywords complete.
pub(super) fn find<'a>(token: &'a BoardToken, lookup: &Lookup<'_>) -> Result<Found<'a>, Code> {
    let (keywords, more) = abilities(token).ok_or(Code::TokenNotLoaded)?;
    let facts = Facts {
        token,
        keywords,
        more,
    };
    let recipe = |recipe| Found {
        recipe,
        maker: None,
    };
    let found = (token.makers.iter())
        .find_map(|maker| {
            Some(Found {
                recipe: facts.made_by(lookup(maker).ok()?)?,
                maker: Some(maker),
            })
        })
        .or_else(|| {
            let name = token.name.strip_suffix(" Token");
            let kind = PredefinedToken::from_name(name.unwrap_or(&token.name))?;
            facts.agreeing(kind.recipe()).map(recipe)
        })
        .or_else(|| facts.plain().map(recipe))
        .ok_or(Code::TokenNotLoaded)?;
    let made = &found.recipe;
    if !made.evaluated() || made.is_creature() && (made.power.is_none() || made.toughness.is_none())
    {
        return Err(Code::TokenSizeUnknown);
    }
    // CR 603.8: only a card's state triggers are looked for (`CardIndex`).
    let state = |ability: &TriggeredAbility| ability.condition.state().is_some();
    if made.validate().is_err() || made.abilities.triggered.iter().any(state) {
        return Err(Code::TokenNotLoaded);
    }
    Ok(found)
}

/// The token's simple keywords, and whether it has any other ability.
/// `None`: its keywords aren't told, or its list and its text disagree.
fn abilities(token: &BoardToken) -> Option<(BTreeSet<KeywordAbility>, bool)> {
    let Some(text) = &token.text else {
        let listed = token.keywords.as_ref()?.iter();
        let known = listed.filter_map(|name| simple_keyword(name));
        return Some((known.collect(), true));
    };
    let text = without_reminders(text).to_lowercase();
    let (mut keywords, mut more) = (BTreeSet::new(), false);
    for line in text.lines().map(str::trim) {
        // CR 702.1: keywords stand in a list, other abilities in sentences.
        if line.contains('.') {
            more = true;
        } else if !line.is_empty() {
            for name in line.split(',') {
                match simple_keyword(name) {
                    Some(keyword) => drop(keywords.insert(keyword)),
                    None => more = true,
                }
            }
        }
    }
    // A list may name only the family: "Protection" for "protection from red".
    let in_text = |name: &String| match simple_keyword(name) {
        Some(keyword) => keywords.contains(&keyword),
        None => more || text.contains(&name.to_lowercase()),
    };
    let agree = token.keywords.iter().flatten().all(in_text);
    agree.then_some((keywords, more))
}

/// CR 207.2: reminder text, in parentheses, has no rules meaning.
fn without_reminders(text: &str) -> String {
    let mut depth = 0_usize;
    let kept = text.chars().filter(|letter| {
        match letter {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                return false;
            }
            _ => {}
        }
        depth == 0
    });
    kept.collect()
}

/// The keyword printed as `name`, unless a token's text can't hold it whole.
fn simple_keyword(name: &str) -> Option<KeywordAbility> {
    let mut name = name.trim().to_lowercase();
    if name.starts_with("protection from ") {
        name = name.replace(' ', "_");
    }
    KeywordAbility::deserialize(StrDeserializer::<NameError>::new(&name))
        .ok()
        .filter(|keyword| name_alone(*keyword))
}

/// Whether the name says it all: no number, no quality, no ability with it.
/// "Landwalk" and "Toxic" in a token's list only name the family.
fn name_alone(keyword: KeywordAbility) -> bool {
    let facts = keyword.facts();
    facts.whole && !facts.adds_up && !facts.quality
}

struct Facts<'a> {
    token: &'a BoardToken,
    keywords: BTreeSet<KeywordAbility>,
    more: bool,
}

impl Facts<'_> {
    /// The recipe of `maker` with these facts, if it has exactly one.
    fn made_by(&self, maker: &Definition) -> Option<TokenRecipe> {
        copy_capacity_gap(maker).is_none().then_some(())?;
        let mut recipes = vec![];
        recipes_of(maker, &mut recipes);
        let mut found = recipes.iter().filter_map(|recipe| self.agreeing(recipe));
        let first = found.next()?;
        // Labels only repeat the text of the abilities compared here.
        let unlabelled = |recipe: &TokenRecipe| TokenRecipe {
            labels: None,
            ..recipe.clone()
        };
        let only = unlabelled(&first);
        found
            .all(|other| unlabelled(&other) == only)
            .then_some(first)
    }

    /// `recipe` at the token's size, if every fact agrees.
    fn agreeing(&self, recipe: &TokenRecipe) -> Option<TokenRecipe> {
        let token = self.token;
        let kinds = [recipe.kind]
            .into_iter()
            .chain(recipe.additional_types.clone());
        // A keyword that brings other abilities, or a number, is text the
        // simple names don't cover.
        let simple: BTreeSet<_> = (recipe.abilities.keywords.iter())
            .map(|k| k.name)
            .filter(|name| name_alone(*name))
            .collect();
        let only_keywords = !recipe.all_creature_types
            && recipe.abilities.keywords.len() == simple.len()
            && recipe.abilities
                == PrintedAbilities::of_keywords(recipe.abilities.keywords.iter().map(|k| k.name));
        let named = match &recipe.name {
            Some(name) => *name == token.name,
            None => self.generic_name(),
        };
        let agrees = named
            && recipe.legendary == token.legendary
            && recipe.snow == token.snow
            && kinds.collect::<BTreeSet<_>>() == token.types.iter().copied().collect()
            && same(&recipe.subtypes, &token.subtypes)
            && same(&recipe.colors, &token.colors)
            && simple == self.keywords
            && only_keywords != self.more;
        agrees.then_some(())?;
        Some(TokenRecipe {
            power: at_size(&token.power, &recipe.power)?,
            toughness: at_size(&token.toughness, &recipe.toughness)?,
            ..recipe.clone()
        })
    }

    /// CR 111.4: whether the token has the name its subtypes give it, with
    /// or without the word "Token".
    fn generic_name(&self) -> bool {
        let name = self.token.name.strip_suffix(" Token");
        let mut words: Vec<_> = name.unwrap_or(&self.token.name).split(' ').collect();
        let mut subtypes: Vec<_> = self.token.subtypes.iter().map(String::as_str).collect();
        words.sort_unstable();
        subtypes.sort_unstable();
        words == subtypes
    }

    /// The recipe of a token with nothing but simple keywords.
    fn plain(&self) -> Option<TokenRecipe> {
        let token = self.token;
        let mut kinds = token.types.clone();
        // The creature type leads (`TokenRecipe::kind`).
        kinds.sort_by_key(|kind| *kind != CardKind::Creature);
        let (&kind, additional_types) = kinds.split_first().filter(|_| !self.more)?;
        let size = |stat: &Option<Quantity>| stat.clone().map(Amount::fixed);
        Some(TokenRecipe {
            name: (!self.generic_name()).then(|| token.name.clone()),
            legendary: token.legendary,
            snow: token.snow,
            kind,
            additional_types: additional_types.to_vec(),
            subtypes: token.subtypes.clone(),
            all_creature_types: false,
            colors: token.colors.clone(),
            power: size(&token.power),
            toughness: size(&token.toughness),
            abilities: PrintedAbilities::of_keywords(self.keywords.iter().copied()),
            labels: None,
            back: None,
        })
    }
}

fn same<T: Ord>(a: &[T], b: &[T]) -> bool {
    a.iter().collect::<BTreeSet<_>>() == b.iter().collect()
}

/// CR 208.2a, 608.2h: the recipe's power or toughness, a computed one set
/// to the token's; `None` when they differ.
fn at_size(given: &Option<Quantity>, printed: &Option<Amount>) -> Option<Option<Amount>> {
    let agrees = match (given, printed) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(given), Some(printed)) => match printed.as_fixed() {
            Some(fixed) => fixed == given,
            None => return (!given.is_negative()).then(|| Some(Amount::fixed(given.clone()))),
        },
    };
    agrees.then(|| printed.clone())
}

/// Every token recipe in the text of `card`: what it creates, what it makes
/// other creations into, and what those tokens create themselves.
fn recipes_of(card: &Definition, out: &mut Vec<TokenRecipe>) {
    let faces = [Some(card), card.back_face.as_deref(), card.fused.as_deref()];
    for face in faces.into_iter().flatten() {
        let mut programs = face.face_programs();
        if let Some(OpeningHandAction::Reveal { program }) = &face.opening_hand_action {
            programs.push(program);
        }
        let steps = programs
            .into_iter()
            .flat_map(|program| &program.instructions);
        let nodes = steps.map(|Instruction::Kernel { node, .. }| node);
        let mut found = vec![];
        for node in nodes.chain(&face.rebound).chain(face.replacement_bodies()) {
            node.each_node(&mut |node| {
                if let Node::Do(Verb::CreateTokens { parts, .. }) = node {
                    found.extend(parts.iter().filter_map(|part| match &part.token {
                        TokenSpec::Recipe(recipe) => Some(recipe),
                        TokenSpec::Copy { .. } => None,
                    }));
                }
            });
        }
        for ability in face.static_abilities.iter().chain(face.emblem_statics()) {
            if let StaticEffect::Rule {
                rule:
                    StaticRule::Replacement {
                        replacement:
                            Replacement {
                                change: EventChange::Tokens { change },
                                ..
                            },
                    },
                ..
            } = &ability.effect
            {
                found.extend(change.recipes());
            }
        }
        for recipe in found {
            out.push(recipe.clone());
            recipes_of(&recipe.definition(String::new()), out);
        }
    }
}
