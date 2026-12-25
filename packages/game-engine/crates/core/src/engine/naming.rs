//! CR 201.4: the card names a player may choose.
use super::*;
use mtg_contracts::{
    Definition,
    card_names::{CardNameFilter, CardNames},
    kir::CardTypeName,
};
use mtg_view::NameSuggestion;

/// Every card's name, loaded when a player first needs one.
pub type NameTable = fn() -> Result<&'static CardNames, String>;

impl Prepared {
    /// The names a player may choose. Without them a match knows its own
    /// cards and [`KNOWN`].
    pub fn with_card_names(mut self, names: NameTable) -> Self {
        self.names = Some(names);
        self
    }
}

/// A name for each kind of card a printed filter asks for.
const KNOWN: [(&str, CardTypeName); 4] = [
    ("Lightning Bolt", CardTypeName::Instant),
    ("Grizzly Bears", CardTypeName::Creature),
    ("Sol Ring", CardTypeName::Artifact),
    ("Command Tower", CardTypeName::Land),
];

fn is_named(face: &Definition, name: &str, filter: &CardNameFilter) -> bool {
    let printed = &face.characteristics;
    let types: Vec<_> = (CardTypeName::ALL.iter().copied())
        .filter(|kind| kind.card_kind().is_some_and(|kind| printed.has_type(kind)))
        .collect();
    let land = types.contains(&CardTypeName::Land);
    face.name == name && filter.fits(&types, land && printed.basic)
}

/// The cards a name is judged by: every card, or without a table those of a
/// match and [`KNOWN`].
pub(in crate::engine) struct Nameable<'a> {
    pub every: Option<&'static CardNames>,
    pub own: &'a mtg_contracts::Catalog,
}

impl Nameable<'_> {
    /// CR 201.4, 201.4a-f: whether a card that fits is called `name`.
    pub fn fits(&self, name: &str, filter: &CardNameFilter) -> bool {
        if let Some(names) = self.every {
            return names.may_name(name, filter);
        }
        let own = |definition: &Definition| {
            is_named(definition, name, filter)
                || (definition.back_face.as_deref())
                    .is_some_and(|face| is_named(face, name, filter))
        };
        (KNOWN.iter()).any(|(known, kind)| *known == name && filter.fits(&[*kind], false))
            || self.own.definitions.iter().any(own)
    }
}

impl RulesTxn {
    /// Nothing is said of what this match holds: the host's table knows every
    /// card.
    pub(in crate::engine) fn nameable(&self) -> Result<Nameable<'_>, String> {
        Ok(Nameable {
            every: self.prepared.names.map(|names| names()).transpose()?,
            own: &self.prepared.catalog,
        })
    }

    pub(in crate::engine) fn may_name(
        &self,
        name: &str,
        filter: &CardNameFilter,
    ) -> Result<bool, String> {
        Ok(self.nameable()?.fits(name, filter))
    }

    /// The names that fit among the face-up cards of public zones, each once,
    /// opponents' first (CR 400.2). Never what only `player` knows.
    pub(in crate::engine) fn name_suggestions(
        &self,
        player: PlayerId,
        filter: &CardNameFilter,
    ) -> Result<Vec<(ObjectId, String)>, String> {
        let mut found = vec![];
        for yours in [false, true] {
            for object in self.state.rules.objects.values() {
                if (object.controller == player) != yours
                    || matches!(object.zone, Zone::Hand { .. } | Zone::Library { .. })
                {
                    continue;
                }
                for name in self.object_names(object)? {
                    if !found.iter().any(|(_, other)| other == name)
                        && self.may_name(name, filter)?
                    {
                        found.push((object.id, name.to_owned()));
                    }
                }
            }
        }
        Ok(found)
    }

    pub(in crate::engine) fn name_shape(
        &self,
        player: PlayerId,
        filter: &CardNameFilter,
    ) -> Result<Shape<Rules>, String> {
        let suggestions = self.name_suggestions(player, filter)?;
        let fallback = match (suggestions.first(), self.prepared.names) {
            (Some((_, name)), _) => Some(name.as_str()),
            (None, Some(names)) => names()?.first(filter),
            (None, None) => (KNOWN.iter())
                .find(|(_, kind)| filter.fits(&[*kind], false))
                .map(|(name, _)| *name),
        };
        Ok(Shape::Name {
            filter: filter.clone(),
            fallback: fallback.ok_or("no card name fits")?.to_owned(),
            suggestions: (0..)
                .zip(&suggestions)
                .map(|(candidate, (_, name))| NameSuggestion {
                    candidate,
                    name: name.clone(),
                })
                .collect(),
        })
    }

    /// CR 201.4: refuses a name no fitting card has.
    pub(in crate::engine) fn check_name(
        &self,
        shape: &Shape<Rules>,
        answer: &Answer,
    ) -> Result<(), String> {
        match (shape, answer) {
            (Shape::Name { filter, .. }, Answer::Name { name })
                if !self.may_name(name, filter)? =>
            {
                Err("no such card name".into())
            }
            _ => Ok(()),
        }
    }
}
