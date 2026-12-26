//! CR 607.2d, 614.12a: the choices a permanent's own abilities asked for and
//! it keeps, and what a player may answer as a permanent enters.
use mtg_contracts::kir::{ChoiceDomain, CreatureType, PickedValue, ValueDomain};
use mtg_contracts::{Color, Definition, Quantity};
use mtg_view::{Answer, RevealedChoice, Shape, VisibleAnswer, VisibleChoice};
use serde::{Deserialize, Serialize};

use super::PendingInput;
use super::ability_layers::Maker;
use super::board::BoardAsk;
use super::kir::{Asked, ChoiceAnswer, Picked};
use super::naming::Nameable;
use super::{
    AttachmentHost, Candidate, CardId, CopiedValues, Object, ObjectBefore, ObjectId, PlayerId,
    Rules, RulesTxn, Zone, publish,
};

use crate::query::{ChosenPlayers, PlayerView, player_in};

/// One answer a permanent keeps, for as long as it is that object (CR 400.7).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptChoice {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) lenders: Vec<super::ability_layers::GrantKey>,
    /// The choosing ability of the card, by the number its readers use.
    pub link: u32,
    /// CR 607.2d: the ability was one of a card this permanent was a copy of.
    /// The answer goes with it; those its own printed abilities asked for stay.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub copied: bool,
    pub turn: u64,
    pub answer: ChoiceAnswer,
    /// Chosen in secret and not yet revealed: only who chose sees the answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// The answers a permanent's abilities read now.
#[derive(Clone, Copy, Default)]
pub(crate) struct Kept<'a> {
    rows: &'a [KeptChoice],
    copied: bool,
}

impl<'a> Kept<'a> {
    /// The answers of rows that all count, as [`Self::rows`] gives them.
    pub(in crate::engine) fn all(rows: &'a [KeptChoice]) -> Self {
        Self {
            rows,
            copied: rows.first().is_some_and(|row| row.copied),
        }
    }

    fn counting(self) -> impl DoubleEndedIterator<Item = &'a KeptChoice> {
        (self.rows.iter()).filter(move |row| row.copied == self.copied)
    }

    pub(in crate::engine) fn rows(self) -> Vec<KeptChoice> {
        self.counting().cloned().collect()
    }

    /// The last answer the choosing ability `link` got.
    fn answer(self, link: u32) -> Option<&'a Picked> {
        (self.counting().rev())
            .find(|row| row.link == link)
            .map(|row| &row.answer.picked)
    }

    pub(crate) fn value(self, link: u32) -> Option<&'a PickedValue> {
        match self.answer(link)? {
            Picked::Value(value) => Some(value),
            _ => None,
        }
    }

    pub(in crate::engine) fn player(self, link: u32) -> Option<PlayerId> {
        self.players().get(link as usize).copied().flatten()
    }

    /// By link, the player each choosing ability chose last.
    pub(crate) fn players(self) -> ChosenPlayers {
        let mut chosen = ChosenPlayers::default();
        for row in self.counting() {
            if let (Picked::Players(players), Some(kept)) =
                (&row.answer.picked, chosen.get_mut(row.link as usize))
            {
                *kept = players.first().copied();
            }
        }
        chosen
    }

    /// The last answer the choosing ability `link` got, as it is shown.
    pub(in crate::engine) fn shown(self, link: u32) -> Option<VisibleAnswer> {
        answer_shown(self.answer(link)?)
    }

    /// Whether a secret answer here is another player's.
    pub(in crate::engine) fn hides_from(self, viewer: PlayerId) -> bool {
        self.counting()
            .any(|row| row.hidden && row.answer.by != Some(viewer))
    }

    /// The rows as `viewer` sees them. A secret one tells the others that it
    /// was made, and nothing more.
    pub(in crate::engine) fn visible(self, viewer: PlayerId) -> Vec<VisibleChoice> {
        let shown = |row: &KeptChoice| {
            let value = match row.hidden && row.answer.by != Some(viewer) {
                true => VisibleAnswer::Hidden {},
                false => answer_shown(&row.answer.picked)?,
            };
            Some(VisibleChoice {
                label: match value {
                    _ if row.hidden => "Secretly chosen",
                    VisibleAnswer::Hidden {} => "Chosen",
                    VisibleAnswer::Color { .. } => "Chosen color",
                    VisibleAnswer::CreatureType { .. } => "Chosen creature type",
                    VisibleAnswer::CardType { .. } => "Chosen card type",
                    VisibleAnswer::LandType { .. } => "Chosen land type",
                    VisibleAnswer::Number { .. } => "Chosen number",
                    VisibleAnswer::Parity { .. } => "Chosen quality",
                    VisibleAnswer::Player { .. } => "Chosen player",
                    VisibleAnswer::CardName { .. } => "Chosen name",
                    VisibleAnswer::Word { .. } => "Chosen",
                }
                .into(),
                link: row.link,
                by: row.answer.by,
                value,
            })
        };
        self.counting().filter_map(shown).collect()
    }

    /// The rows as every player may know them, to order objects by.
    pub(in crate::engine) fn public(self) -> Vec<KeptChoice> {
        let mut rows = self.rows();
        for row in rows.iter_mut().filter(|row| row.hidden) {
            row.answer.picked = Picked::Nothing;
        }
        rows
    }

    /// Whether `player` made the choice `link` in secret and can show it.
    pub(in crate::engine) fn revealable(self, link: u32, player: PlayerId) -> bool {
        self.counting()
            .any(|row| row.link == link && row.hidden && row.answer.by == Some(player))
    }

    pub(in crate::engine) fn has_hidden(self) -> bool {
        self.rows.iter().any(|row| row.hidden)
    }

    /// CR 614.12c: whether `word` is a kept answer.
    pub(in crate::engine) fn has_word(self, of: &mtg_contracts::kir::Ref, word: &str) -> bool {
        let value = of.answer_link().and_then(|link| self.value(link));
        matches!(value, Some(PickedValue::Word { word: kept }) if kept == word)
    }
}

/// What `picked` names, as a player is shown it.
pub(in crate::engine) fn answer_shown(picked: &Picked) -> Option<VisibleAnswer> {
    Some(match picked {
        Picked::Players(players) => match players[..] {
            [player] => VisibleAnswer::Player { player },
            _ => return None,
        },
        Picked::Value(value) => match value {
            PickedValue::CreatureType { kind } => VisibleAnswer::CreatureType {
                kind: kind.name().to_owned(),
            },
            PickedValue::CardType { kind } => VisibleAnswer::CardType {
                kind: kind.name().to_owned(),
            },
            PickedValue::LandType { kind } => VisibleAnswer::LandType {
                kind: kind.name().to_owned(),
            },
            PickedValue::Number { number } => VisibleAnswer::Number {
                number: number.clone(),
            },
            &PickedValue::Parity { odd } => VisibleAnswer::Parity { odd },
            PickedValue::CardName { name } => VisibleAnswer::CardName { name: name.clone() },
            PickedValue::Word { word } => VisibleAnswer::Word { word: word.clone() },
            value => VisibleAnswer::Color {
                color: value.color()?,
            },
        },
        _ => return None,
    })
}

/// What `picked` names, one by one.
fn each_shown(picked: &Picked) -> Vec<VisibleAnswer> {
    match picked {
        Picked::Players(players) => (players.iter())
            .map(|&player| VisibleAnswer::Player { player })
            .collect(),
        Picked::Value(PickedValue::Colors { colors }) => (colors.iter())
            .map(|&color| VisibleAnswer::Color { color })
            .collect(),
        picked => answer_shown(picked).into_iter().collect(),
    }
}

/// What each of `answers` names, by the player it is about.
pub(in crate::engine) fn answers_shown(answers: &[ChoiceAnswer]) -> Vec<RevealedChoice> {
    named_by(answers, |answer| answer.for_)
}

/// What each of `answers` names, by the player who chose it: another one may
/// choose for a player who left (CR 800.4g).
pub(in crate::engine) fn choices_shown(answers: &[ChoiceAnswer]) -> Vec<RevealedChoice> {
    named_by(answers, |answer| answer.by.unwrap_or(answer.for_))
}

fn named_by(
    answers: &[ChoiceAnswer],
    player: impl Fn(&ChoiceAnswer) -> PlayerId,
) -> Vec<RevealedChoice> {
    let row = |answer| {
        let player = player(answer);
        let shown = each_shown(&answer.picked).into_iter();
        shown.map(move |answer| RevealedChoice { player, answer })
    };
    answers.iter().flat_map(row).collect()
}

/// Whether a permanent's abilities are those of a card it is a copy of. What
/// merged with it doesn't change whose they are (CR 731.2a).
fn copied(copy: Option<&CopiedValues>) -> bool {
    match copy {
        None => false,
        Some(CopiedValues::Merged { host, .. }) => copied(host.as_deref()),
        Some(_) => true,
    }
}

impl Object {
    /// Whether this keeps modes as chosen.
    pub(in crate::engine) fn keeps_modes(&self) -> bool {
        (self.choices.iter()).any(|row| matches!(row.answer.picked, Picked::Option(_)))
    }

    /// Keeps the answer `by` gave the choosing ability `link` as this enters.
    pub(in crate::engine) fn keep(
        &mut self,
        link: u32,
        hidden: bool,
        turn: u64,
        by: PlayerId,
        picked: Picked,
    ) {
        self.choices.push(KeptChoice {
            lenders: vec![],
            link,
            hidden,
            copied: copied(self.copy.as_ref()),
            turn,
            answer: Asked::own(by).answered(picked),
        });
    }
}

impl ObjectBefore {
    pub(in crate::engine) fn kept(&self) -> Kept<'_> {
        Kept {
            rows: &self.choices,
            copied: copied(self.copy.as_ref()),
        }
    }
}

impl RulesTxn {
    pub(in crate::engine) fn kept<'a>(&self, holder: impl Into<Maker<'a>>) -> Kept<'a> {
        // An emblem asks nobody for a choice.
        let Some(object) = holder.into().object() else {
            return Kept::default();
        };
        match object.choices.is_empty() {
            true => Kept::default(),
            false => Kept {
                rows: &object.choices,
                copied: copied(self.effective_copy(object)),
            },
        }
    }

    /// Whom the words of `source` mean by "you", "enchanted player" and "the
    /// chosen player".
    pub(in crate::engine) fn seats<'a>(&self, source: impl Into<Maker<'a>>) -> PlayerView {
        let source = source.into();
        let attached = source.object().and_then(|object| object.attached_to);
        PlayerView {
            you: source.you(),
            enchanted_player: attached.and_then(AttachmentHost::player),
            chosen: self.kept(source).players(),
        }
    }

    /// CR 607.2d: `source`, while it is on the battlefield, keeps `answer`
    /// in the place of the last one the choosing ability `link` got.
    pub(in crate::engine) fn keep_choice(
        &mut self,
        source: ObjectId,
        link: u32,
        answer: ChoiceAnswer,
        hidden: bool,
    ) {
        let turn = self.state.rules.turn.number;
        let Ok(object) = self.current(source) else {
            return;
        };
        if !object.present_on_battlefield() {
            return;
        }
        let copied = copied(self.effective_copy(object));
        if let Some(object) = self.rules_mut().objects.get_mut(&source.card) {
            (object.choices).retain(|row| row.link != link || row.copied != copied);
            object.choices.push(KeptChoice {
                lenders: vec![],
                link,
                copied,
                turn,
                answer,
                hidden,
            });
        }
    }

    /// CR 607.2d: `source`, while it is on the battlefield, keeps the modes
    /// `chosen` as bits: none of them can be chosen again.
    pub(in crate::engine) fn keep_modes(
        &mut self,
        source: ObjectId,
        rule: mtg_contracts::Unchosen,
        chosen: u8,
        lenders: Vec<super::ability_layers::GrantKey>,
    ) {
        let turn = self.state.rules.turn.number;
        let Some(object) = (self.current(source).ok()).filter(|o| o.present_on_battlefield())
        else {
            return;
        };
        let (copied, by) = (copied(self.effective_copy(object)), object.controller);
        let Some(object) = self.rules_mut().objects.get_mut(&source.card) else {
            return;
        };
        if rule.this_turn {
            (object.choices).retain(|row| row.link != rule.link || row.turn == turn);
        }
        for mode in (0..u8::BITS).filter(|mode| chosen & (1 << mode) != 0) {
            object.choices.push(KeptChoice {
                lenders: lenders.clone(),
                link: rule.link,
                copied,
                turn,
                answer: Asked::own(by).answered(Picked::Option(mode)),
                hidden: false,
            });
        }
    }

    /// The modes `source` keeps as chosen under `rule`, as bits.
    pub(in crate::engine) fn kept_modes(
        &self,
        source: ObjectId,
        rule: mtg_contracts::Unchosen,
        lenders: &[super::ability_layers::GrantKey],
    ) -> u8 {
        let Ok(object) = self.current(source) else {
            return 0;
        };
        let turn = self.state.rules.turn.number;
        (self.kept(object).counting())
            .filter(|row| {
                row.lenders == lenders
                    && row.link == rule.link
                    && (!rule.this_turn || row.turn == turn)
            })
            .fold(0, |used, row| match row.answer.picked {
                Picked::Option(mode) => used | 1u8.checked_shl(mode).unwrap_or(0),
                _ => used,
            })
    }

    /// The player who chose in secret shows everyone the answer `source` keeps.
    pub(in crate::engine) fn reveal_choice(
        &mut self,
        source: ObjectId,
        link: u32,
    ) -> Result<(), String> {
        let copied = copied(self.effective_copy(self.current(source)?));
        let row = (self.rules_mut().objects.get_mut(&source.card))
            .and_then(|object| {
                (object.choices.iter_mut())
                    .find(|row| row.link == link && row.copied == copied && row.hidden)
            })
            .ok_or("no secret choice to reveal")?;
        row.hidden = false;
        let answer = row.answer.clone();
        publish::table_events::choices_made(self, true, &[answer]);
        Ok(())
    }

    /// CR 607.2d: a permanent whose copied values are replaced loses the
    /// abilities it had only through them, and what they asked with them.
    pub(in crate::engine) fn forget_copied_choices(&mut self, card: CardId) {
        let keeps = |row: &KeptChoice| !row.copied;
        if (self.state.rules.objects.get(&card)).is_some_and(|o| !o.choices.iter().all(keeps))
            && let Some(object) = self.rules_mut().objects.get_mut(&card)
        {
            object.choices.retain(keeps);
        }
    }

    /// Whether the abilities of `object` are those of a card it is a copy of.
    pub(in crate::engine) fn as_copy(&self, object: &Object) -> bool {
        copied(self.effective_copy(object))
    }
}

/// Every answer to a choice of one listed value, in the order offered. `None`
/// for one the game must list.
pub(in crate::engine) fn listed(domain: &ChoiceDomain) -> Option<Vec<PickedValue>> {
    Some(match domain {
        ChoiceDomain::Value { kind } => match kind {
            // CR 105.4: the five colors; colorless is not a color.
            ValueDomain::Colors { except, .. } => {
                [Color::W, Color::U, Color::B, Color::R, Color::G]
                    .into_iter()
                    .filter(|color| !except.contains(color))
                    .map(|color| PickedValue::Colors {
                        colors: vec![color],
                    })
                    .collect()
            }
            ValueDomain::CreatureType { among, .. } if !among.is_empty() => (among.iter())
                .map(|&kind| PickedValue::CreatureType { kind })
                .collect(),
            ValueDomain::CreatureType { except, .. } => CreatureType::all()
                .filter(|kind| !except.contains(kind))
                .map(|kind| PickedValue::CreatureType { kind })
                .collect(),
            ValueDomain::LandType { among } => (among.iter())
                .map(|&kind| PickedValue::LandType { kind })
                .collect(),
            ValueDomain::Parity => [true, false].map(|odd| PickedValue::Parity { odd }).into(),
            ValueDomain::CardType { among } => (among.iter())
                .map(|&kind| PickedValue::CardType { kind })
                .collect(),
            ValueDomain::CounterKind { .. }
            | ValueDomain::Number { .. }
            | ValueDomain::CardName { .. }
            | ValueDomain::Coin { .. }
            | ValueDomain::Die { .. } => return None,
        },
        // CR 614.12c, 701.38a: the printed words, in print order.
        ChoiceDomain::Words { words } => (words.iter())
            .map(|word| PickedValue::Word { word: word.clone() })
            .collect(),
        _ => return None,
    })
}

/// The rows a player is offered for a choice of one listed value; `None` as
/// for [`listed`].
pub(in crate::engine) fn candidates(
    domain: &ChoiceDomain,
) -> Result<Option<Vec<Candidate<Rules>>>, String> {
    let Some(listed) = listed(domain) else {
        return Ok(None);
    };
    let row = |(index, value)| {
        Ok(match value {
            PickedValue::Colors { colors } => Candidate::Color {
                color: *colors.first().ok_or("no color offered")?,
            },
            PickedValue::CreatureType { kind } => Candidate::CreatureType { kind },
            PickedValue::LandType { kind } => Candidate::LandType { kind },
            PickedValue::Parity { odd } => Candidate::Parity { odd },
            PickedValue::Number { .. } | PickedValue::CardName { .. } => {
                return Err("a number or a name is not listed".into());
            }
            PickedValue::CardType { kind } => Candidate::CardType { kind },
            PickedValue::CounterKind { counter } => Candidate::CounterKind { counter },
            PickedValue::Word { .. } => Candidate::Instruction {
                index: u8::try_from(index).map_err(|_| "too many words")?,
            },
        })
    };
    (listed.into_iter().enumerate().map(row))
        .collect::<Result<_, String>>()
        .map(Some)
}

/// Whether the answers are too many to list: a number, or a card's name.
pub(in crate::engine) fn unlisted(domain: &ChoiceDomain) -> bool {
    matches!(
        domain,
        ChoiceDomain::Value {
            kind: ValueDomain::Number { .. } | ValueDomain::CardName { .. },
        }
    )
}

/// The question of a choice whose answers are [`unlisted`], and the cards it
/// shows.
#[allow(clippy::type_complexity)]
pub(in crate::engine) fn unlisted_shape(
    txn: &RulesTxn,
    chooser: PlayerId,
    domain: &ChoiceDomain,
) -> Result<Option<(Vec<Candidate<Rules>>, Shape<Rules>)>, String> {
    let ChoiceDomain::Value { kind } = domain else {
        return Ok(None);
    };
    let number = |bound: u32| Quantity::from(i64::from(bound));
    Ok(match kind {
        ValueDomain::Number { minimum, maximum } => Some((
            vec![],
            Shape::Number {
                min: number(*minimum),
                max: maximum.map(number),
            },
        )),
        ValueDomain::CardName { filter } => {
            let rows = (txn.name_suggestions(chooser, filter)?.into_iter())
                .map(|(object, _)| Candidate::Object { object })
                .collect();
            Some((rows, txn.name_shape(chooser, filter)?))
        }
        _ => None,
    })
}

/// The value a player's answer names, if the game needs to list nothing.
pub(in crate::engine) fn picked_value(input: &PendingInput) -> Result<PickedValue, String> {
    if let Answer::Number { value } = &input.answer {
        return Ok(PickedValue::Number {
            number: value.clone(),
        });
    }
    if let Answer::Name { name } = &input.answer {
        return Ok(PickedValue::CardName { name: name.clone() });
    }
    if let Some(Candidate::Color { .. }) = input.rows()?.first() {
        return Ok(PickedValue::Colors {
            colors: input.colors()?,
        });
    }
    Ok(match input.one()? {
        Candidate::CreatureType { kind } => PickedValue::CreatureType { kind: *kind },
        Candidate::LandType { kind } => PickedValue::LandType { kind: *kind },
        Candidate::Parity { odd } => PickedValue::Parity { odd: *odd },
        Candidate::CardType { kind } => PickedValue::CardType { kind: *kind },
        Candidate::CounterKind { counter } => PickedValue::CounterKind {
            counter: counter.clone(),
        },
        _ => return Err("expected a chosen value".into()),
    })
}

/// What each choice made as a permanent with this face enters asks, in print
/// order; `None` if only a running game can offer one's answers.
pub(in crate::engine) fn entry_asks(face: &Definition) -> Option<Vec<BoardAsk>> {
    (face.entry_choices())
        .map(|choice| {
            Some(match &choice.domain {
                ChoiceDomain::Value {
                    kind: ValueDomain::CardName { filter },
                } => BoardAsk::CardName {
                    filter: filter.clone(),
                },
                &ChoiceDomain::Value {
                    kind: ValueDomain::Number { minimum, maximum },
                } => BoardAsk::Number { minimum, maximum },
                domain => BoardAsk::Listed {
                    answers: (listed(domain)?.into_iter())
                        .map(|value| answer_shown(&Picked::Value(value)))
                        .collect::<Option<_>>()?,
                },
            })
        })
        .collect()
}

/// What `given` picks from the domain of an entry choice, whatever cards have
/// a name it gives; `None` if it is no answer.
fn entry_answer(domain: &ChoiceDomain, given: &VisibleAnswer) -> Option<Picked> {
    let value = match given {
        VisibleAnswer::CardName { name } => PickedValue::CardName { name: name.clone() },
        VisibleAnswer::Number { number } => PickedValue::Number {
            number: number.clone(),
        },
        _ => {
            let mut listed = listed(domain)?.into_iter().map(Picked::Value);
            return listed.find(|picked| answer_shown(picked).as_ref() == Some(given));
        }
    };
    let fits = matches!(domain, ChoiceDomain::Value { kind } if value.within(kind));
    fits.then_some(Picked::Value(value))
}

/// Whether `given` answers each choice made as a permanent with this face
/// enters.
pub(in crate::engine) fn answers_all(
    face: &Definition,
    given: &[VisibleAnswer],
    names: &Nameable<'_>,
) -> bool {
    let answers = |(domain, answer): (&ChoiceDomain, &VisibleAnswer)| {
        entry_answer(domain, answer).is_some()
            && match (domain, answer) {
                (
                    ChoiceDomain::Value {
                        kind: ValueDomain::CardName { filter },
                    },
                    VisibleAnswer::CardName { name },
                ) => names.fits(name, filter),
                _ => true,
            }
    };
    face.entry_choices().count() == given.len()
        && (face.entry_choices().map(|choice| &choice.domain))
            .zip(given)
            .all(answers)
}

/// The answers `given` to the choices of `face`, by link. Admission has
/// judged the names.
pub(in crate::engine) fn entry_given(
    face: &Definition,
    given: &[VisibleAnswer],
) -> Result<Vec<(u32, Picked)>, String> {
    (face.entry_choices().zip(given))
        .map(|(choice, answer)| {
            entry_answer(&choice.domain, answer)
                .map(|picked| (choice.link, picked))
                .ok_or_else(|| "no such answer to an entry choice".into())
        })
        .collect()
}

/// CR 614.12, 614.12a: what `chooser` may answer as a permanent enters.
pub(in crate::engine) fn entry_candidates(
    txn: &RulesTxn,
    chooser: PlayerId,
    domain: &ChoiceDomain,
) -> Result<Vec<Candidate<Rules>>, String> {
    if let ChoiceDomain::Players { .. } = domain {
        return Ok((txn.apnap_seats())
            .filter(|&player| txn.is_live(player) && offers_player(domain, chooser, player))
            .map(|player| Candidate::Player { player })
            .collect());
    }
    if unlisted(domain) {
        return Ok(vec![]);
    }
    candidates(domain)?.ok_or_else(|| "an entry choice has no listed answers".into())
}

fn offers_player(domain: &ChoiceDomain, chooser: PlayerId, player: PlayerId) -> bool {
    matches!(domain, ChoiceDomain::Players { players, .. }
        if player_in(players, Some(player), chooser.into()))
}

/// What the answer to an entry choice names.
pub(in crate::engine) fn entry_picked(
    domain: &ChoiceDomain,
    input: &PendingInput,
) -> Result<Picked, String> {
    if unlisted(domain) {
        return picked_value(input).map(Picked::Value);
    }
    Ok(match (domain, input.one()?) {
        (ChoiceDomain::Players { .. }, Candidate::Player { player }) => {
            Picked::Players(vec![*player])
        }
        (ChoiceDomain::Words { words }, Candidate::Instruction { index }) => {
            let word = words.get(usize::from(*index)).ok_or("no such word")?;
            Picked::Value(PickedValue::Word { word: word.clone() })
        }
        _ => Picked::Value(picked_value(input)?),
    })
}

/// Whether `picked` answers an entry choice `chooser` makes.
pub(in crate::engine) fn entry_admits(
    domain: &ChoiceDomain,
    chooser: PlayerId,
    picked: &Picked,
) -> bool {
    match (domain, picked) {
        (ChoiceDomain::Value { kind }, Picked::Value(value)) => value.within(kind),
        (ChoiceDomain::Words { words }, Picked::Value(PickedValue::Word { word })) => {
            words.contains(word)
        }
        (ChoiceDomain::Players { .. }, Picked::Players(players)) => {
            matches!(players[..], [player] if offers_player(domain, chooser, player))
        }
        _ => false,
    }
}

/// Whether a saved object could hold these rows.
pub(in crate::engine) fn valid(object: &Object, num_players: usize) -> bool {
    let answers = |row: &KeptChoice| {
        let seat = |player: PlayerId| (player.0 as usize) < num_players;
        seat(row.answer.for_)
            && row.answer.by.is_none_or(seat)
            && row.answer.picked.is_canonical()
            && match &row.answer.picked {
                Picked::Players(players) => players.iter().all(|&player| seat(player)),
                // CR 105.4, 614.12c: colorless is no color, and a word is
                // printed, never empty.
                Picked::Value(PickedValue::Colors { colors }) => {
                    !colors.is_empty() && !colors.contains(&Color::C)
                }
                Picked::Value(PickedValue::Word { word }) => !word.trim().is_empty(),
                Picked::Value(_) => true,
                // CR 607.2d: a mode this permanent's ability used up.
                Picked::Option(mode) => *mode < mtg_contracts::ModalSpell::MAX_MODES as u32,
                Picked::Things(_) | Picked::Nothing => false,
            }
    };
    object.choices.is_empty()
        || object.zone == Zone::Battlefield && object.choices.iter().all(answers)
}
