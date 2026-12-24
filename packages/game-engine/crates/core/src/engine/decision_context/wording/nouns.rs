//! CR 109.2, 205: an object filter in words. Every condition is said, or the
//! filter has no words and the caller keeps its plain noun.

use super::{colour, keyword_name, kind_name, title};
use crate::engine::{CardKind, TargetSpec};
use mtg_contracts::kir::{
    Amount, Atom, AttackPlayerTest, Cmp, Place, PlayerExpr, Pred, Ref, TargetKind, ZoneExpr,
    subtype_plural,
};

/// A filter's noun with all its qualifiers ("nontoken creature you control"),
/// and whether it excludes its own source (CR 109.4: "another").
pub(super) struct Noun {
    one: String,
    many: String,
    another: bool,
}

impl Noun {
    /// A noun with no conditions, pluralized as the cost words always were.
    pub(super) fn plain(item: &str) -> Self {
        Self {
            one: item.into(),
            many: plural(item),
            another: false,
        }
    }

    /// "a blue card", "another permanent".
    pub(super) fn one(&self, another: bool) -> String {
        let which = if another || self.another {
            "another"
        } else {
            article(&self.one)
        };
        format!("{which} {}", self.one)
    }

    /// "2 other creatures"; "X" until a count is announced (CR 107.3a).
    pub(super) fn counted(&self, count: Option<u32>, another: bool) -> String {
        if count == Some(1) {
            return self.one(another);
        }
        let number = count.map_or_else(|| "X".into(), |n| n.to_string());
        let other = if another || self.another {
            "other "
        } else {
            ""
        };
        format!("{number} {other}{}", self.many)
    }

    /// "3 lands", "up to 3 other lands", "up to one land", "1 to 3 lands".
    pub(super) fn between(&self, min: u32, max: u32) -> String {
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
    pub(super) fn plural(self) -> String {
        if self.another {
            format!("other {}", self.many)
        } else {
            self.many
        }
    }

    /// The singular as a label, without an article ("Another creature").
    pub(super) fn label(&self) -> String {
        title(&if self.another {
            format!("another {}", self.one)
        } else {
            self.one.clone()
        })
    }

    /// The singular as a target inside a phrase ("another target creature").
    /// Only a subtype keeps its capital (CR 205.3).
    pub(super) fn target(&self) -> String {
        let another = if self.another { "another " } else { "" };
        format!("{another}target {}", self.one)
    }
}

pub(super) fn article(item: &str) -> &'static str {
    let item = item.to_ascii_lowercase();
    let vowel = item.starts_with(['a', 'e', 'i', 'o', 'u', '8']) || item.starts_with("11/");
    if vowel && !item.starts_with("unicorn") {
        "an"
    } else {
        "a"
    }
}

fn plural(noun: &str) -> String {
    match noun.strip_suffix("sorcery") {
        Some(head) => format!("{head}sorceries"),
        None => format!("{noun}s"),
    }
}

/// The words for objects matching `filter`, `base` naming them when no card
/// type does ("permanent", "card"). `None` when any condition has no words.
pub(super) fn object_noun(filter: &Pred, base: &'static str) -> Option<Noun> {
    let mut parts = Parts::new(base);
    for atom in &filter.0 {
        parts.atom(atom)?;
    }
    parts.finish()
}

/// CR 115.1: a target's full description, each kind it may be, from the
/// announcing controller's side (`Chooser` has only `Controller`).
pub(super) fn target_noun(spec: &TargetSpec) -> Option<Noun> {
    target_words(spec, Detail::Full)
}

/// A menu keeps the words before the noun when those after it do not fit.
pub(super) fn target_short(spec: &TargetSpec) -> Option<Noun> {
    target_words(spec, Detail::Before)
}

/// A menu can keep the target's type when its qualifiers do not fit.
pub(super) fn target_type(spec: &TargetSpec) -> Option<Noun> {
    target_words(spec, Detail::Type)
}

/// How much of a target's description its noun says.
#[derive(Clone, Copy, PartialEq)]
enum Detail {
    Full,
    Before,
    Type,
}

fn target_words(spec: &TargetSpec, detail: Detail) -> Option<Noun> {
    // A player slot keeps its noun; only object words would mislead.
    if detail != Detail::Type && !spec.distinct_from.is_empty() && !spec.is_player() {
        return None;
    }
    kinds_noun(spec, detail)
}

/// The words for every kind a group may name, whatever other groups name.
pub(super) fn described(spec: &TargetSpec) -> Option<Noun> {
    kinds_noun(spec, Detail::Full)
}

/// CR 115.4: "any target" has no noun of its own.
fn kinds_noun(spec: &TargetSpec, detail: Detail) -> Option<Noun> {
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
    let nouns =
        (kinds.into_iter().map(|kind| kind_noun(kind, detail))).collect::<Option<Vec<_>>>()?;
    nouns.into_iter().reduce(|all, next| Noun {
        one: format!("{} or {}", all.one, next.one),
        many: format!("{} or {}", all.many, next.many),
        another: all.another || next.another,
    })
}

fn kind_noun(kind: &TargetKind, detail: Detail) -> Option<Noun> {
    let bare = detail == Detail::Type;
    let mut parts = match &kind.place {
        Place::Battlefield => Parts::new("permanent"),
        Place::Cards { zone } => Parts::new("card").tail(match zone {
            ZoneExpr::Graveyard { of } if of.is_you() => "in your graveyard",
            ZoneExpr::Graveyard { of } if of.is_opponents_of_you() => "in an opponent's graveyard",
            ZoneExpr::Graveyards => "in a graveyard",
            _ => return None,
        }),
        Place::Players { who } if who.is_opponents_of_you() => Parts::new("opponent"),
        Place::Players { .. } => Parts::new("player"),
        Place::Stack { holds } => {
            if !bare && (!kind.is.is_empty() || holds.chosen.is_some()) {
                return None;
            }
            Parts::new(match (holds.spells, holds.abilities()) {
                (true, false) => "spell",
                (true, true) => "spell or ability",
                _ => "ability",
            })
        }
    };
    if bare {
        parts.tail.clear();
        let mut types = kind.is.0.iter().filter_map(|atom| match atom {
            Atom::Type { kind } => Some(kind),
            _ => None,
        });
        if let (Some(one), None) = (types.next(), types.next())
            && matches!(kind.place, Place::Battlefield | Place::Cards { .. })
        {
            parts.kind(one);
        }
        return parts.finish();
    }
    for atom in &kind.is.0 {
        parts.atom(atom)?;
    }
    if detail == Detail::Before {
        parts.with.clear();
        parts.tail.clear();
    }
    parts.finish()
}

/// CR 109.5: "you" is the controller who announces or pays.
fn you(player: &PlayerExpr) -> bool {
    use mtg_contracts::kir::ControllerRole::*;
    matches!(
        player,
        PlayerExpr::Is {
            who: Ref::Controller {
                role: SpellController | AbilityController | StaticController
            }
        }
    )
}

fn whose(player: &PlayerExpr, verb: &str) -> Option<String> {
    match player {
        player if you(player) => Some(format!("you {verb}")),
        PlayerExpr::OpponentsOf { player } if you(player) => Some(format!("an opponent {verb}s")),
        _ => None,
    }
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

/// Words in printed order: qualifiers, subtypes, type or base, "with" and
/// "without" phrases, then attacking, control and zone.
struct Parts {
    base: &'static str,
    before: Vec<String>,
    subtypes: Vec<String>,
    kinds: Vec<&'static str>,
    union: Option<Vec<(String, String)>>,
    token: bool,
    with: Vec<String>,
    tail: Vec<String>,
    another: bool,
}

impl Parts {
    fn new(base: &'static str) -> Self {
        Self {
            base,
            before: vec![],
            subtypes: vec![],
            kinds: vec![],
            union: None,
            token: false,
            with: vec![],
            tail: vec![],
            another: false,
        }
    }

    fn tail(mut self, words: &str) -> Self {
        self.tail.push(words.into());
        self
    }

    /// A type already named is said once.
    fn kind(&mut self, kind: &CardKind) {
        let kind = kind_name(kind);
        if !self.kinds.contains(&kind) {
            self.kinds.push(kind);
        }
    }

    fn union(&mut self, names: Vec<String>) -> Option<()> {
        if self.union.is_some() {
            return None;
        }
        let card = self.base == "card";
        let names = names.into_iter().map(|n| {
            let one = if card { format!("{n} card") } else { n };
            (plural(&one), one)
        });
        self.union = Some(names.map(|(many, one)| (one, many)).collect());
        Some(())
    }

    fn atom(&mut self, atom: &Atom) -> Option<()> {
        let before = |words: String| Some(words);
        let word = match atom {
            Atom::Type { kind } => {
                self.kind(kind);
                return Some(());
            }
            Atom::AnyType { kinds } => {
                return self.union(kinds.iter().map(|k| kind_name(k).to_owned()).collect());
            }
            Atom::AnyOf { alternatives } => {
                let mut names = Vec::new();
                for alternative in alternatives {
                    let noun = object_noun(alternative, self.base)?;
                    if noun.another {
                        return None;
                    }
                    names.push((noun.one, noun.many));
                }
                if self.union.is_some() || names.is_empty() {
                    return None;
                }
                self.union = Some(names);
                return Some(());
            }
            Atom::Subtype { subtype } => {
                self.subtypes.push(subtype.clone());
                return Some(());
            }
            Atom::Token => {
                self.token = true;
                return Some(());
            }
            Atom::IsNot {
                object: Ref::Source,
            } => {
                self.another = true;
                return Some(());
            }
            Atom::NotSubtype { subtype } => before(format!("non-{subtype}")),
            Atom::NotType { kind } => before(format!("non{}", kind_name(kind))),
            Atom::Supertype { supertype } => before(supertype.word().into()),
            Atom::NotSupertype { supertype } => before(format!("non{}", supertype.word())),
            Atom::Color { color } => before(colour(color).to_lowercase()),
            Atom::NotColor { color } => before(format!("non{}", colour(color).to_lowercase())),
            Atom::NotToken => before("nontoken".into()),
            Atom::FaceUp => before("face-up".into()),
            Atom::FaceDown => before("face-down".into()),
            Atom::Tapped => before("tapped".into()),
            Atom::Untapped => before("untapped".into()),
            Atom::Blocking { attacker: None } => before("blocking".into()),
            Atom::Blocked { by: None } => before("blocked".into()),
            Atom::Enchanted => before("enchanted".into()),
            Atom::Transformed => before("transformed".into()),
            Atom::Unblocked => before("unblocked".into()),
            Atom::Modified => before("modified".into()),
            Atom::Equipped => before("equipped".into()),
            Atom::Attacking { defender: None } => before("attacking".into()),
            Atom::Attacking {
                defender: Some(test),
            } => {
                let player = match &test.player {
                    None => None,
                    Some(AttackPlayerTest::Player { who }) if you(who) => Some("you"),
                    Some(_) => return None,
                };
                let walker = match &test.planeswalker_controller {
                    None => None,
                    Some(who) if you(who) => Some("a planeswalker you control"),
                    Some(_) => return None,
                };
                let whom = match (player, walker) {
                    (Some(p), Some(w)) => format!("{p} or {w}"),
                    (Some(one), None) | (None, Some(one)) => one.into(),
                    (None, None) => return None,
                };
                self.tail.push(format!("attacking {whom}"));
                return Some(());
            }
            Atom::Keyword { keyword } => {
                self.with.push(format!("with {}", keyword_name(keyword)));
                return Some(());
            }
            Atom::NotKeyword { keyword } => {
                self.with.push(format!("without {}", keyword_name(keyword)));
                return Some(());
            }
            Atom::Power { cmp, value, .. } => {
                self.with.push(compared("power", *cmp, value)?);
                return Some(());
            }
            Atom::Toughness { cmp, value, .. } => {
                self.with.push(compared("toughness", *cmp, value)?);
                return Some(());
            }
            Atom::ManaValue { cmp, value } => {
                self.with.push(compared("mana value", *cmp, value)?);
                return Some(());
            }
            Atom::SourceChosenCreatureType {} => {
                self.with.push("of the chosen type".into());
                return Some(());
            }
            Atom::SourceChosenColor {} => {
                self.with.push("of the chosen color".into());
                return Some(());
            }
            Atom::ControlledBy { player } => {
                self.tail.push(whose(player, "control")?);
                return Some(());
            }
            Atom::OwnedBy { player } => {
                self.tail.push(whose(player, "own")?);
                return Some(());
            }
            atom if atom.shares_source_color() => {
                self.tail.push("that shares a color with the spell".into());
                return Some(());
            }
            // No words yet: these keep the caller's plain noun.
            Atom::History { .. }
            | Atom::ManaCostX {}
            | Atom::Named { .. }
            | Atom::NotNamed { .. }
            | Atom::ChosenValue { .. }
            | Atom::CommanderOf { .. }
            | Atom::SharesValue { .. }
            | Atom::ClassLevel { .. }
            | Atom::Designated { .. }
            | Atom::Counters { .. }
            | Atom::Is { .. }
            | Atom::IsNot { .. }
            | Atom::AttachedTo { .. }
            | Atom::Blocking { attacker: Some(_) }
            | Atom::Blocked { by: Some(_) }
            | Atom::Targets { .. }
            | Atom::From { .. } => None,
        };
        self.before.push(word?);
        Some(())
    }

    fn finish(self) -> Option<Noun> {
        let card = self.base == "card";
        let core = |kinds: &[&str]| -> (String, String) {
            let mut words: Vec<&str> = kinds.to_vec();
            if self.token {
                words.push("token");
            } else if card || kinds.is_empty() {
                words.push(self.base);
            }
            let one = words.join(" ");
            (one.clone(), plural(&one))
        };
        let mut nouns = match self.union {
            Some(_) if !self.kinds.is_empty() || self.token || !self.subtypes.is_empty() => {
                return None;
            }
            Some(names) => names,
            None if !self.subtypes.is_empty() => {
                let subtypes = self.subtypes.join(" ");
                let (one, many) = core(&self.kinds);
                let one = format!("{subtypes} {one}");
                let many = format!("{subtypes} {many}");
                if self.kinds.is_empty() && !self.token && !card {
                    // "2 Goblins", or "2 Phoenix permanents" when the plural
                    // is not certain.
                    let (last, first) = self.subtypes.split_last()?;
                    let many = subtype_plural(last).map_or(many, |last| {
                        (first.iter().cloned().chain([last]))
                            .collect::<Vec<_>>()
                            .join(" ")
                    });
                    vec![(subtypes, many)]
                } else {
                    vec![(one, many)]
                }
            }
            None => vec![core(&self.kinds)],
        };
        let before = self.before.join(" ");
        if !before.is_empty() {
            for (one, many) in &mut nouns {
                *one = format!("{before} {one}");
                *many = format!("{before} {many}");
            }
        }
        let (one, many): (Vec<_>, Vec<_>) = nouns.into_iter().unzip();
        let after = self.with.into_iter().chain(self.tail).collect::<Vec<_>>();
        let suffix = after.iter().map(|w| format!(" {w}")).collect::<String>();
        Some(Noun {
            one: format!("{}{suffix}", one.join(" or ")),
            many: format!("{}{suffix}", many.join(" or ")),
            another: self.another,
        })
    }
}
