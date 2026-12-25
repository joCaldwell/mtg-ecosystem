//! What rules text asks of the mana spent to cast a spell, as goals that
//! whoever pays for it may meet. CR 106.3, 601.2h, 702.44a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::kir::{Cmp, HistoryAggregate, HistoryField, HistoryQuery};
use crate::{ManaTest, Quantity};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value};

/// One number read from the mana spent, and what the payer wants it to be.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpentRead {
    pub measure: SpentMeasure,
    pub goal: SpentGoal,
    /// Unless the goal is met, the spell is countered or its permanent
    /// sacrificed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub saves: bool,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "measure", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpentMeasure {
    /// How much mana passes the test.
    Mana { test: ManaTest },
    /// How many colors it has.
    Colors {},
    /// The most mana of one color.
    SameColor {},
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "goal", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpentGoal {
    AtLeast {
        amount: u32,
    },
    AtMost {
        amount: u32,
    },
    /// Each one more counts.
    More {},
}

/// Whose text reads the mana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpentReader {
    /// The spell's own.
    Spell,
    /// Another object's that the payer controls.
    Payers,
    Others,
}

/// The one reader of what `ability`, or a spell's program, asks about which
/// mana was spent on the cast it sees. The second value: it also makes its
/// controller lose life.
pub fn spent_reads(ability: &impl Serialize, reader: SpentReader) -> (Vec<SpentRead>, bool) {
    // Most text asks nothing, and writing it is far cheaper than walking it.
    let text = serde_json::to_string(ability).expect("an ability serializes");
    if !text.contains(r#""committed_cast""#) {
        return (vec![], false);
    }
    let value = serde_json::from_str(&text).expect("an ability deserializes");
    let mut reads = vec![];
    let walk = Walk {
        own: reader == SpentReader::Spell,
    };
    walk.collect(&value, reader != SpentReader::Others, false, &mut reads);
    (reads, holds(&value, &loses_life))
}

struct Walk {
    /// The text is the spell's own.
    own: bool,
}

impl Walk {
    /// `wanted`: whether the payer wants the conditions in `value` to hold.
    fn collect(&self, value: &Value, wanted: bool, saves: bool, reads: &mut Vec<SpentRead>) {
        let object = match value {
            Value::Array(values) => {
                return values
                    .iter()
                    .for_each(|v| self.collect(v, wanted, saves, reads));
            }
            Value::Object(object) => object,
            _ => return,
        };
        let mut add = |query: &Value, goal: Option<SpentGoal>| {
            if let (Some(measure), Some(goal)) = (measure(query), goal) {
                let read = SpentRead {
                    measure,
                    goal,
                    saves,
                };
                if !reads.contains(&read) {
                    reads.push(read);
                }
            }
        };
        if tagged(object, "cond", "compare")
            && let Some(query) = object["left"].get("query")
            && let Some((cmp, value)) = compared(object)
        {
            return add(query, goal(cmp, value, wanted));
        }
        if let Some(query) = object.get("query") {
            return add(query, wanted.then_some(SpentGoal::More {}));
        }
        if tagged(object, "cond", "not") {
            return self.collect(&object["condition"], !wanted, saves, reads);
        }
        // What a condition guards: an instruction's branch, or a trigger's body.
        let guarded = object.get("then").or_else(|| object.get("program"));
        let lost = guarded.is_some_and(|body| holds(body, &|step| self.loses_spell(step)));
        for (key, value) in object {
            if key == "condition" && lost {
                self.collect(value, false, true, reads);
            } else {
                self.collect(value, wanted, saves, reads);
            }
        }
    }

    /// CR 701.6, 701.21: it counters the spell cast, or sacrifices the permanent
    /// that the spell became.
    fn loses_spell(&self, object: &Map<String, Value>) -> bool {
        let what = object.get("what");
        let names = |value: Option<&Value>| match value
            .and_then(|v| v.get("ref"))
            .and_then(Value::as_str)
        {
            Some("event_stack_object") => true,
            Some("source" | "event_object") => self.own,
            _ => false,
        };
        tagged(object, "verb", "counter") && names(what)
            || tagged(object, "verb", "sacrifice")
                && names(what.and_then(|what| what.get("object")))
    }
}

fn tagged(object: &Map<String, Value>, tag: &str, name: &str) -> bool {
    object.get(tag).and_then(Value::as_str) == Some(name)
}

/// The comparison with a fixed number; none with any other.
fn compared(object: &Map<String, Value>) -> Option<(Cmp, u32)> {
    let cmp = serde_json::from_value(object.get("cmp")?.clone()).ok()?;
    let value = serde_json::from_value::<Quantity>(object["right"].get("value")?.clone()).ok()?;
    Some((cmp, value.to_u32()?))
}

/// What one cast's record measures; none when it isn't which mana was spent.
fn measure(query: &Value) -> Option<SpentMeasure> {
    let query: HistoryQuery = serde_json::from_value(query.clone()).ok()?;
    if !query.cast_number() || query.named_cast().is_some() {
        return None;
    }
    match query.aggregate {
        HistoryAggregate::Colors {} => Some(SpentMeasure::Colors {}),
        HistoryAggregate::SameColor {} => Some(SpentMeasure::SameColor {}),
        HistoryAggregate::Sum {
            field: HistoryField::ManaSpent { test },
        } if test != ManaTest::ANY => Some(SpentMeasure::Mana { test }),
        _ => None,
    }
}

fn goal(cmp: Cmp, value: u32, wanted: bool) -> Option<SpentGoal> {
    let least = |amount| (amount > 0).then_some(SpentGoal::AtLeast { amount });
    let most = |amount| Some(SpentGoal::AtMost { amount });
    match (cmp, wanted) {
        (Cmp::AtLeast, true) => least(value),
        (Cmp::AtLeast, false) => most(value.checked_sub(1)?),
        (Cmp::AtMost, false) => least(value + 1),
        (Cmp::AtMost, true) | (Cmp::Exactly, true) if value == 0 => most(0),
        (Cmp::AtMost, true) => most(value),
        (Cmp::Exactly, true) => least(value),
        (Cmp::Exactly, false) => (value == 0).then(|| least(1)).flatten(),
    }
}

/// Whether `wanted` holds of any object inside `value`.
fn holds(value: &Value, wanted: &impl Fn(&Map<String, Value>) -> bool) -> bool {
    match value {
        Value::Object(object) => {
            wanted(object) || object.values().any(|value| holds(value, wanted))
        }
        Value::Array(values) => values.iter().any(|value| holds(value, wanted)),
        _ => false,
    }
}

fn loses_life(object: &Map<String, Value>) -> bool {
    let who = object.get("player").and_then(|player| player.get("who"));
    tagged(object, "verb", "lose_life")
        && (who.and_then(|who| who.get("ref")).and_then(Value::as_str)) == Some("controller")
}
