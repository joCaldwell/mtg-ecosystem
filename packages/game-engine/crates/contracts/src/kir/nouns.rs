//! CR 109.2, 205: a description in words, for a question, an effect list and
//! a keyword alike. Every condition is said, or the description has no words
//! and the caller keeps its plain noun.

use super::{
    Amount, Atom, AttackPlayerTest, Cmp, ControllerRole, EventPlayerRole, MarkName, Place,
    PlayerExpr, Pred, Ref, SetExpr, SharedCharacteristic, TargetKind, ValueKind, ZoneExpr,
    subtype_plural,
};
use crate::{CardKind, KeywordAbility, TargetSpec};

/// A player as the words of a description name them.
pub struct Whose {
    name: String,
    /// "You control", "your opponents control", but "Seat 2 controls".
    many: bool,
}

impl Whose {
    pub fn you() -> Self {
        Self::many("you")
    }
    pub fn one(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            many: false,
        }
    }
    pub fn many(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            many: true,
        }
    }
    fn does(&self, verb: &str) -> String {
        let ending = if self.many { "" } else { "s" };
        format!("{} {verb}{ending}", self.name)
    }
    fn own(&self, thing: &str) -> String {
        match (self.name.as_str(), self.many) {
            ("you", _) => format!("your {thing}"),
            (name, true) => format!("{name}' {thing}"),
            (name, false) => format!("{name}'s {thing}"),
        }
    }
}

/// Who a player of a description is to the reader; `None` has no words.
pub type Named<'a> = &'a dyn Fn(&PlayerExpr) -> Option<Whose>;

/// CR 109.5: a question asks the controller who announces or pays, who is
/// "you".
pub fn asked(player: &PlayerExpr) -> Option<Whose> {
    match player {
        player if you(player) => Some(Whose::you()),
        PlayerExpr::OpponentsOf { player } if you(player) => Some(Whose::one("an opponent")),
        // CR 508.4, 702.39a: the defending player, or the one dealt damage.
        PlayerExpr::Is {
            who: Ref::EventPlayer {
                role: EventPlayerRole::Other,
            },
        } => Some(Whose::one("that player")),
        _ if player.marked() == Some(MarkName::Initiative) => {
            Some(Whose::one("the player who has the initiative"))
        }
        _ if player.marked() == Some(MarkName::Monarch) => Some(Whose::one("the monarch")),
        _ => None,
    }
}

/// A filter's noun with all its qualifiers ("nontoken creature you control"),
/// and whether it excludes its own source (CR 109.4: "another").
#[derive(Clone)]
pub struct Noun {
    one: String,
    many: String,
    another: bool,
}

impl Noun {
    /// A noun with no conditions, pluralized as the cost words always were.
    pub fn plain(item: &str) -> Self {
        Self {
            one: item.into(),
            many: plural(item),
            another: false,
        }
    }

    /// "a blue card", "another permanent".
    pub fn one(&self, another: bool) -> String {
        let which = if another || self.another {
            "another"
        } else {
            article(&self.one)
        };
        format!("{which} {}", self.one)
    }

    /// "2 other creatures"; "X" until a count is announced (CR 107.3a).
    pub fn counted(&self, count: Option<u32>, another: bool) -> String {
        self.numbered(count, another, |n| n.to_string())
    }

    /// The same as a cost is printed: "two other creatures".
    pub fn spelled(&self, count: Option<u32>, another: bool) -> String {
        self.numbered(count, another, number)
    }

    fn numbered(&self, count: Option<u32>, another: bool, say: fn(u32) -> String) -> String {
        if count == Some(1) {
            return self.one(another);
        }
        let number = count.map_or_else(|| "X".into(), say);
        let other = if another || self.another {
            "other "
        } else {
            ""
        };
        format!("{number} {other}{}", self.many)
    }

    /// "3 lands", "up to 3 other lands", "up to one land", "1 to 3 lands".
    pub fn between(&self, min: u32, max: u32) -> String {
        match min {
            _ if min == max => self.counted(Some(max), false),
            0 if max == 1 => {
                let other = if self.another { "other " } else { "" };
                format!("up to one {other}{}", self.one)
            }
            0 => format!("up to {}", self.counted(Some(max), false)),
            _ => format!("{min} to {}", self.counted(Some(max), false)),
        }
    }

    /// A matching set without a count ("other creatures you control").
    pub fn plural(self) -> String {
        if self.another {
            format!("other {}", self.many)
        } else {
            self.many
        }
    }

    /// The singular as a label, without an article ("Another creature").
    pub fn label(&self) -> String {
        capital(&if self.another {
            format!("another {}", self.one)
        } else {
            self.one.clone()
        })
    }

    /// The singular alone: "creature spell".
    pub fn single(self) -> String {
        self.one
    }

    /// The singular as a target inside a phrase ("another target creature").
    /// Only a subtype keeps its capital (CR 205.3).
    pub fn target(&self) -> String {
        let another = if self.another { "another " } else { "" };
        format!("{another}target {}", self.one)
    }
}

pub fn article(item: &str) -> &'static str {
    let item = item.to_ascii_lowercase();
    let vowel = item.starts_with(['a', 'e', 'i', 'o', 'u', '8']) || item.starts_with("11/");
    if vowel && !item.starts_with("unicorn") {
        "an"
    } else {
        "a"
    }
}

/// The text with its first letter a capital.
pub fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// "A", "a or b", "a, b, or c".
pub fn alternatives(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [one, other] => format!("{one} or {other}"),
        [first @ .., last] => format!("{}, or {last}", first.join(", ")),
    }
}

pub fn kind_word(kind: CardKind) -> &'static str {
    match kind {
        CardKind::Land => "land",
        CardKind::Creature => "creature",
        CardKind::Instant => "instant",
        CardKind::Sorcery => "sorcery",
        CardKind::Enchantment => "enchantment",
        CardKind::Artifact => "artifact",
        CardKind::Planeswalker => "planeswalker",
        CardKind::Kindred => "kindred",
    }
}

fn keyword(keyword: KeywordAbility) -> String {
    keyword.name().replace('_', " ")
}

/// The printed numbers from two.
pub const COUNT_WORDS: [&str; 9] = [
    "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
];

/// A small count in words.
pub fn number(n: u32) -> String {
    match n {
        1 => "one".to_owned(),
        2 => "two".to_owned(),
        3 => "three".to_owned(),
        n => n.to_string(),
    }
}

pub fn plural(noun: &str) -> String {
    match noun.strip_suffix("sorcery") {
        Some(head) => format!("{head}sorceries"),
        None => format!("{noun}s"),
    }
}

/// The words for what `is` describes, `base` naming it when no card type does
/// ("permanent", "card") and `whose` its players. `None` when any condition
/// has no words.
pub fn noun(is: &Pred, base: &'static str, whose: Named) -> Option<Noun> {
    let mut parts = Parts::new(base, whose);
    parts.all(is)?;
    parts.finish()
}

/// The words of a question.
pub fn object_noun(filter: &Pred, base: &'static str) -> Option<Noun> {
    noun(filter, base, &asked)
}

/// CR 702.11d, 702.16a: the quality after "from", as printed and shown:
/// "red", "multicolored", "Demons", "nonlegendary creatures".
pub fn quality(is: &Pred) -> Option<String> {
    if let [Atom::ManaValue { cmp, value }] = is.0.as_slice() {
        return compared("mana value", *cmp, value)
            .map(|s| s.trim_start_matches("with ").to_owned());
    }
    let characteristic = |atom: &Atom| match atom.stripped() {
        Atom::Type { .. } | Atom::Subtype { .. } | Atom::Supertype { .. } => true,
        Atom::Color { .. } => is.0.len() == 1 || atom.denied().is_some(),
        _ => *atom == Atom::multicolored() || *atom == Atom::monocolored(),
    };
    (!is.is_empty() && is.0.iter().all(characteristic))
        .then(|| noun(is, "", &|_| None))?
        .map(Noun::plural)
}

/// The words for what a cost takes, `whose` saying where its payer has it:
/// `item` when a condition has no words.
pub fn cost_noun(filter: &Pred, base: &'static str, item: &str, whose: &str) -> Noun {
    let mut parts = Parts::new(base, &asked);
    let said = parts.all(filter);
    if !whose.is_empty() && !parts.whose.iter().any(|said| said == whose) {
        parts.whose.push(whose.into());
    }
    said.and_then(|()| parts.finish()).unwrap_or_else(|| {
        let mut noun = Noun::plain(item);
        if !whose.is_empty() {
            for words in [&mut noun.one, &mut noun.many] {
                *words = format!("{words} {whose}");
            }
        }
        noun
    })
}

/// CR 115.1: a target's full description, each kind it may be.
pub fn target_noun(spec: &TargetSpec, named: Named) -> Option<Noun> {
    target_words(spec, Detail::Full, named)
}

/// A menu keeps the words before the noun when those after it do not fit.
pub fn target_short(spec: &TargetSpec, named: Named) -> Option<Noun> {
    target_words(spec, Detail::Before, named)
}

/// A menu can keep the target's types when its qualifiers do not fit.
pub fn target_type(spec: &TargetSpec, named: Named) -> Option<Noun> {
    target_words(spec, Detail::Type, named)
}

/// How much of a target's description its noun says.
#[derive(Clone, Copy, PartialEq)]
enum Detail {
    Full,
    Before,
    Type,
}

fn target_words(spec: &TargetSpec, detail: Detail, named: Named) -> Option<Noun> {
    // A player slot keeps its noun; only object words would mislead.
    if detail != Detail::Type && !spec.distinct_from.is_empty() && !spec.is_player() {
        return None;
    }
    kinds_noun(spec, detail, named)
}

/// The words for every kind a group may name, whatever other groups name.
pub fn described(spec: &TargetSpec, named: Named) -> Option<Noun> {
    kinds_noun(spec, Detail::Full, named)
}

/// CR 115.4: "any target" has no noun of its own.
fn kinds_noun(spec: &TargetSpec, detail: Detail, named: Named) -> Option<Noun> {
    if spec.things == TargetKind::any_target() {
        return None;
    }
    // "Player or planeswalker", "spell or permanent".
    let order = |kind: &&TargetKind| match kind.place {
        Place::Players { .. } => 0,
        Place::Stack { .. } => 1,
        Place::Battlefield | Place::Cards { .. } => 2,
    };
    let mut kinds: Vec<&TargetKind> = spec.things.iter().collect();
    kinds.sort_by_key(order);
    let nouns = (kinds.into_iter().map(|kind| kind_noun(kind, detail, named)))
        .collect::<Option<Vec<_>>>()?;
    let words = |of: fn(&Noun) -> &String| {
        alternatives(
            &nouns
                .iter()
                .map(|noun| of(noun).clone())
                .collect::<Vec<_>>(),
        )
    };
    Some(Noun {
        one: words(|noun| &noun.one),
        many: words(|noun| &noun.many),
        another: nouns.iter().any(|noun| noun.another),
    })
}

fn kind_noun(kind: &TargetKind, detail: Detail, named: Named) -> Option<Noun> {
    let bare = detail == Detail::Type;
    let mut parts = match &kind.place {
        Place::Battlefield => Parts::new("permanent", named),
        Place::Cards { zone } => Parts::new("card", named).tail(&match zone {
            ZoneExpr::Graveyard { of } => format!("in {}", named(of)?.own("graveyard")),
            ZoneExpr::Graveyards => "in a graveyard".into(),
            _ => return None,
        }),
        Place::Players { who } if who.is_opponents_of_you() => Parts::new("opponent", named),
        Place::Players { .. } => Parts::new("player", named),
        Place::Stack { holds } => {
            if !bare && (!kind.is.is_empty() || holds.chosen.is_some()) {
                return None;
            }
            Parts::new(
                match (holds.spells, holds.abilities()) {
                    (true, false) => "spell",
                    (true, true) => "spell or ability",
                    _ => "ability",
                },
                named,
            )
        }
    };
    if bare {
        parts.whose.clear();
        parts.tail.clear();
        let mut types = (kind.is.0.iter())
            .filter(|atom| matches!(atom, Atom::Type { .. } | Atom::AnyType { .. }));
        if let (Some(one), None) = (types.next(), types.next())
            && matches!(kind.place, Place::Battlefield | Place::Cards { .. })
        {
            parts.atom(one)?;
        }
        return parts.finish();
    }
    parts.all(&kind.is)?;
    if detail == Detail::Before {
        parts.whose.clear();
        parts.with.clear();
        parts.tail.clear();
    }
    parts.finish()
}

fn you(player: &PlayerExpr) -> bool {
    use ControllerRole::{AbilityController, SpellController, StaticController};
    matches!(
        player,
        PlayerExpr::Is {
            who: Ref::Controller {
                role: SpellController | AbilityController | StaticController
            }
        }
    )
}

fn compared(what: &str, cmp: Cmp, value: &Amount) -> Option<String> {
    let value = match value {
        Amount::Fixed { value } => value.to_string(),
        value if value.is_announced_x() => "X".into(),
        _ => return None,
    };
    Some(match cmp {
        Cmp::AtLeast => format!("with {what} {value} or greater"),
        Cmp::AtMost => format!("with {what} {value} or less"),
        Cmp::Exactly => format!("with {what} {value}"),
    })
}

/// A word that says a state alone: "tapped", "goaded".
fn state(atom: &Atom) -> Option<&'static str> {
    Some(match atom {
        Atom::FaceUp => "face-up",
        Atom::FaceDown => "face-down",
        Atom::Tapped => "tapped",
        Atom::Untapped => "untapped",
        Atom::Attacking { defender: None } => "attacking",
        Atom::Blocking { attacker: None } => "blocking",
        Atom::Blocked { by: None } => "blocked",
        Atom::Unblocked => "unblocked",
        Atom::Enchanted => "enchanted",
        Atom::Equipped => "equipped",
        Atom::Modified => "modified",
        Atom::BackFaceUp => "transformed",
        Atom::Marked { name, is: None } => match name {
            MarkName::Prepared => "prepared",
            MarkName::Monstrous => "monstrous",
            MarkName::Goaded => "goaded",
            MarkName::Renowned => "renowned",
            MarkName::Suspected => "suspected",
            MarkName::Saddled => "saddled",
            _ => return None,
        },
        _ => return None,
    })
}

/// Words that follow the noun, for one thing and for several.
type After = (String, String);

fn after(words: String) -> After {
    (words.clone(), words)
}

/// Words in printed order: qualifiers, subtypes, type or base, who controls
/// it, "with" and "without" phrases, then attacking, zone and what it shares.
struct Parts<'a> {
    base: &'static str,
    named: Named<'a>,
    before: Vec<String>,
    subtypes: Vec<String>,
    kinds: Vec<&'static str>,
    /// "Artifact or creature": one of these types.
    either: Vec<&'static str>,
    /// One of these whole descriptions.
    union: Vec<Noun>,
    token: bool,
    commander: bool,
    whose: Vec<String>,
    with: Vec<After>,
    tail: Vec<After>,
    another: bool,
}

impl<'a> Parts<'a> {
    fn new(base: &'static str, named: Named<'a>) -> Self {
        Self {
            base,
            named,
            before: vec![],
            subtypes: vec![],
            kinds: vec![],
            either: vec![],
            union: vec![],
            token: false,
            commander: false,
            whose: vec![],
            with: vec![],
            tail: vec![],
            another: false,
        }
    }

    fn tail(mut self, words: &str) -> Self {
        self.tail.push(after(words.into()));
        self
    }

    fn all(&mut self, is: &Pred) -> Option<()> {
        // CR 105.2c.
        let none = Pred::colorless();
        let colorless = none.0.iter().all(|atom| is.0.contains(atom));
        if colorless {
            self.before.push("colorless".into());
        }
        (is.0.iter())
            .filter(|atom| !colorless || !none.0.contains(atom))
            .try_for_each(|atom| self.atom(atom))
    }

    /// CR 105.2, 205: "one of these", as types where each is only a type.
    fn any_of(&mut self, alternatives: &[Pred]) -> Option<()> {
        if !self.either.is_empty() || !self.union.is_empty() || alternatives.is_empty() {
            return None;
        }
        let kinds: Option<Vec<_>> = (alternatives.iter())
            .map(|one| match one.0.as_slice() {
                [Atom::Type { kind }] => Some(kind_word(*kind)),
                _ => None,
            })
            .collect();
        if let Some(kinds) = kinds {
            self.either = kinds;
            return Some(());
        }
        for alternative in alternatives {
            let one = noun(alternative, self.base, self.named)?;
            if one.another {
                return None;
            }
            self.union.push(one);
        }
        Some(())
    }

    fn atom(&mut self, atom: &Atom) -> Option<()> {
        if let Some(word) = state(atom) {
            self.before.push(word.into());
            return Some(());
        }
        let with = |words: String| Some(after(words));
        let phrase = match atom {
            // A type already named is said once.
            Atom::Type { kind } => {
                let kind = kind_word(*kind);
                if !self.kinds.contains(&kind) {
                    self.kinds.push(kind);
                }
                return Some(());
            }
            Atom::AnyType { kinds } => {
                if !self.either.is_empty() || !self.union.is_empty() || kinds.is_empty() {
                    return None;
                }
                self.either = kinds.iter().map(|kind| kind_word(*kind)).collect();
                return Some(());
            }
            Atom::AnyOf { alternatives } => {
                let word = [
                    (Atom::monocolored(), "monocolored"),
                    (Atom::multicolored(), "multicolored"),
                ];
                if let Some((_, word)) = word.iter().find(|(known, _)| known == atom) {
                    self.before.push((*word).into());
                    return Some(());
                }
                return self.any_of(alternatives);
            }
            Atom::Subtype { subtype } => {
                self.subtypes.push(subtype.clone());
                return Some(());
            }
            Atom::Token => {
                self.token = true;
                return Some(());
            }
            Atom::Supertype { supertype } => {
                self.before.push(supertype.word().into());
                return Some(());
            }
            Atom::Color { color } => {
                self.before.push(color.word().into());
                return Some(());
            }
            Atom::IsNot {
                object: Ref::Source,
            } => {
                self.another = true;
                return Some(());
            }
            Atom::Not { is } => {
                let [denied] = is.0.as_slice() else {
                    return None;
                };
                let non = match denied {
                    Atom::Subtype { subtype } => format!("non-{subtype}"),
                    Atom::Type { kind } => format!("non{}", kind_word(*kind)),
                    Atom::Supertype { supertype } => format!("non{}", supertype.word()),
                    Atom::Color { color } => format!("non{}", color.word()),
                    Atom::Token => "nontoken".into(),
                    Atom::Keyword { keyword: k } => {
                        self.with.push(after(format!("without {}", keyword(*k))));
                        return Some(());
                    }
                    Atom::Named { name } => {
                        self.with.push(after(format!("not named {name}")));
                        return Some(());
                    }
                    denied => {
                        let state = state(denied)?;
                        (self.tail).push((
                            format!("that isn't {state}"),
                            format!("that aren't {state}"),
                        ));
                        return Some(());
                    }
                };
                self.before.push(non);
                return Some(());
            }
            Atom::Attacking {
                defender: Some(test),
            } => {
                let player = match &test.player {
                    None => None,
                    Some(AttackPlayerTest::Player { who }) => Some((self.named)(who)?.name),
                    Some(_) => return None,
                };
                let walker = match &test.planeswalker_controller {
                    None => None,
                    Some(who) => Some(format!(
                        "a planeswalker {}",
                        (self.named)(who)?.does("control")
                    )),
                };
                let whom: Vec<_> = player.into_iter().chain(walker).collect();
                if whom.is_empty() {
                    return None;
                }
                self.tail
                    .push(after(format!("attacking {}", alternatives(&whom))));
                return Some(());
            }
            Atom::Blocking {
                attacker: Some(Ref::Source),
            } => {
                self.tail.push(after("blocking it".into()));
                return Some(());
            }
            Atom::Blocked {
                by: Some(Ref::Source),
            } => {
                self.tail.push(after("blocked by it".into()));
                return Some(());
            }
            Atom::AttachedTo { host: Ref::Source } => {
                self.tail.push(after("attached to it".into()));
                return Some(());
            }
            Atom::Attached { to } => {
                let to = noun(to, "permanent", self.named)?.one(false);
                self.tail.push(after(format!("attached to {to}")));
                return Some(());
            }
            Atom::SharesValue {
                characteristic,
                set: SetExpr::One {
                    object: Ref::Source,
                },
            } => {
                let what = match characteristic {
                    SharedCharacteristic::Name => "a name",
                    SharedCharacteristic::CreatureType => "a creature type",
                    SharedCharacteristic::Color => "a color",
                    SharedCharacteristic::CardType => "a card type",
                };
                (self.tail).push((
                    format!("that shares {what} with it"),
                    format!("that share {what} with it"),
                ));
                return Some(());
            }
            // CR 201.2a: "a card with the same name as a permanent you control".
            Atom::SharesValue {
                characteristic: SharedCharacteristic::Name,
                set:
                    SetExpr::Matching {
                        zone: super::ZoneExpr::Battlefield,
                        filter,
                    },
            } => {
                let one = noun(filter, "permanent", self.named)?.one(false);
                self.tail
                    .push(after(format!("with the same name as {one}")));
                return Some(());
            }
            Atom::Keyword { keyword: k } => with(format!("with {}", keyword(*k))),
            Atom::Power { cmp, value, .. } => with(compared("power", *cmp, value)?),
            Atom::Toughness { cmp, value, .. } => with(compared("toughness", *cmp, value)?),
            Atom::ManaValue { cmp, value } => with(compared("mana value", *cmp, value)?),
            Atom::Has { ability } => with(
                match ability {
                    super::AbilityTest::Mana => "with a mana ability",
                    super::AbilityTest::Nonmana => {
                        "with an activated ability that isn't a mana ability"
                    }
                    super::AbilityTest::TapCost => {
                        "that has an activated ability with {T} in its cost"
                    }
                }
                .into(),
            ),
            Atom::ManaCostX {} => Some((
                "with {X} in its mana cost".into(),
                "with {X} in their mana costs".into(),
            )),
            Atom::Named { name } => with(format!("named {name}")),
            Atom::Parity { stat, is } => {
                let is = match is {
                    super::Parity::Odd => "odd",
                    super::Parity::Even => "even",
                    super::Parity::Chosen { .. } => "chosen",
                };
                let stat = match stat {
                    super::Stat::Power => "power",
                    super::Stat::Toughness => "toughness",
                    super::Stat::ManaValue => "mana value",
                };
                with(format!("with {is} {stat}"))
            }
            Atom::Counters {
                counter,
                cmp,
                value,
            } => {
                let kind = match counter {
                    Some(counter) => format!("{} counter", counter.name()),
                    None => "counter".into(),
                };
                let on = match (cmp, value.to_u32()?) {
                    (Cmp::AtLeast, 1) => format!("with {} {kind} on", article(&kind)),
                    (Cmp::AtLeast, n) => format!("with {} or more {kind}s on", number(n)),
                    (Cmp::Exactly | Cmp::AtMost, 0) => format!("with no {kind}s on"),
                    (Cmp::Exactly, 1) => format!("with exactly one {kind} on"),
                    (Cmp::Exactly, n) => format!("with exactly {} {kind}s on", number(n)),
                    (Cmp::AtMost, n) => format!("with {} or fewer {kind}s on", number(n)),
                };
                Some((format!("{on} it"), format!("{on} them")))
            }
            Atom::Chosen { what, negated, .. } => {
                if let ValueKind::CardName = what {
                    with("with the chosen name".into())
                } else {
                    let quality = match what {
                        ValueKind::Colors => "color",
                        _ => "type",
                    };
                    let of = format!("of the chosen {quality}");
                    Some(match negated {
                        true => (format!("that isn't {of}"), format!("that aren't {of}")),
                        false => after(of),
                    })
                }
            }
            Atom::ControlledBy { player } => {
                self.whose.push((self.named)(player)?.does("control"));
                return Some(());
            }
            Atom::OwnedBy { player } => {
                self.whose.push((self.named)(player)?.does("own"));
                return Some(());
            }
            // CR 903.3: a noun of its own beside no type.
            Atom::CommanderOf { player } => {
                self.commander = true;
                if *player != PlayerExpr::EachPlayer {
                    self.whose.push((self.named)(player)?.does("own"));
                }
                return Some(());
            }
            // No words yet: these keep the caller's plain noun.
            _ => None,
        };
        self.with.push(phrase?);
        Some(())
    }

    fn finish(self) -> Option<Noun> {
        // Of a card or a spell the type alone does not say what it is.
        let keeps = matches!(self.base, "card" | "spell" | "spell or ability");
        let typed = !self.kinds.is_empty() || !self.either.is_empty();
        if !self.union.is_empty() && (typed || self.token || self.commander)
            || !self.union.is_empty() && !self.subtypes.is_empty()
            || !self.either.is_empty() && !(self.kinds.is_empty() && self.subtypes.is_empty())
        {
            return None;
        }
        let last = match () {
            () if self.token => "token",
            () if self.commander => "commander",
            () if keeps || !typed => self.base,
            () => "",
        };
        let several = |word: &str| match word {
            "" => String::new(),
            word => plural(word),
        };
        let words = |parts: &[&str]| {
            let said = parts.iter().filter(|part| !part.is_empty()).copied();
            said.collect::<Vec<_>>().join(" ")
        };
        let subtypes = self.subtypes.join(" ");
        let mut nouns = if !self.union.is_empty() {
            (self.union.into_iter())
                .map(|noun| (noun.one, noun.many))
                .collect()
        } else if !self.either.is_empty() {
            let each: Vec<String> = self.either.iter().map(|kind| (*kind).into()).collect();
            let either = alternatives(&each);
            vec![match last {
                "" => {
                    let each: Vec<String> = each.iter().map(|kind| plural(kind)).collect();
                    (either, alternatives(&each))
                }
                last => (words(&[&either, last]), words(&[&either, &several(last)])),
            }]
        } else if let Some((name, first)) = self.subtypes.split_last()
            && !typed
            && last == self.base
            && !keeps
        {
            // "2 Goblins", or "2 Phoenix permanents" when the plural is not
            // certain.
            let many = match subtype_plural(name) {
                Some(name) => words(&[&first.join(" "), &name]),
                None if self.base.is_empty() => return None,
                None => words(&[&subtypes, &several(self.base)]),
            };
            vec![(subtypes, many)]
        } else {
            let kinds = self.kinds.join(" ");
            let one = words(&[&subtypes, &kinds, last]);
            let many = match (last, self.kinds.split_last()) {
                ("", Some((kind, first))) => words(&[&subtypes, &first.join(" "), &plural(kind)]),
                _ => words(&[&subtypes, &kinds, &several(last)]),
            };
            vec![(one, many)]
        };
        let before = self.before.join(" ");
        for (one, many) in &mut nouns {
            *one = words(&[&before, one]);
            *many = words(&[&before, many]);
        }
        let (one, many): (Vec<_>, Vec<_>) = nouns.into_iter().unzip();
        let whose = self.whose.into_iter().map(after);
        let (after_one, after_many): (Vec<_>, Vec<_>) =
            whose.chain(self.with).chain(self.tail).unzip();
        let said = |noun: String, after: Vec<String>| {
            std::iter::once(noun)
                .chain(after)
                .collect::<Vec<_>>()
                .join(" ")
        };
        Some(Noun {
            one: said(alternatives(&one), after_one),
            many: said(alternatives(&many), after_many),
            another: self.another,
        })
    }
}
