//! What a card already on the battlefield reads that only its own past can
//! tell: a game set up from a board has no such record.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::kir::{Atom, Past};
use crate::{
    Definition, FunctioningZone, TriggeredAbility,
    kir::{
        Amount, Destination, EventAct, HistoryAggregate, HistoryField, HistoryQuery, HistoryWindow,
        Ref, Rule, SetExpr, TapCost, Until, Verb,
    },
};
use crate::{ManaTest, SourceMarks, StaticEffect, kir::EntryChoice};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;

/// One kind of fact a permanent carries from its earlier play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RememberedFact {
    /// CR 610.3: the cards it exiled until it leaves the battlefield.
    ExiledUntilItLeaves,
    /// CR 607.2a: the cards its linked ability exiled.
    LinkedExile,
    /// CR 601.2h, 607.2: how the spell it was had been paid for, read later
    /// than its own entry.
    PaidCost,
    /// CR 107.3m: the announced X, read later than its own entry.
    X,
    /// CR 611.2b, 702.84a: an effect its own instructions keep for as long
    /// as something holds, or unearth's.
    Effect,
}

impl Definition {
    /// CR 614.12a: what is chosen as a permanent with this face enters, in the
    /// order printed.
    pub fn entry_choices(&self) -> impl Iterator<Item = &EntryChoice> {
        self.static_abilities
            .iter()
            .filter_map(|ability| match &ability.effect {
                StaticEffect::ChooseOnEntry { choice } => Some(choice),
                _ => None,
            })
    }

    /// CR 607.2d: each choice whose answer a permanent with this face keeps:
    /// those made as it enters, then those its triggered abilities make.
    pub fn kept_choices(
        &self,
    ) -> impl Iterator<Item = (u32, &crate::kir::ChoiceBy, &crate::kir::ChoiceDomain)> {
        let triggered = (self.triggered.iter()).flat_map(|ability| &ability.program.instructions);
        (self
            .entry_choices()
            .map(|choice| (choice.link, &choice.chooser, &choice.domain)))
        .chain(
            triggered.filter_map(|crate::Instruction::Kernel { node, .. }| match node {
                crate::kir::Node::Choose {
                    keep: Some(link),
                    chooser,
                    domain,
                    ..
                } => Some((*link, chooser, domain)),
                _ => None,
            }),
        )
    }

    /// The facts this card's abilities need remembered while it is on the
    /// battlefield, besides [`Self::entry_choices`]. Its own entry is past, so
    /// an enters trigger and the counters it enters with need none.
    pub fn remembered_facts(&self) -> BTreeSet<RememberedFact> {
        let mut facts = BTreeSet::new();
        self.collect_remembered(&mut facts);
        if let Some(back) = &self.back_face
            && (self.transforms() || self.room.is_some())
        {
            back.collect_remembered(&mut facts);
        }
        facts
    }

    /// CR 607.2a: whether anything this face says asks for the cards exiled
    /// with it.
    pub(crate) fn reads_linked_exile(&self) -> bool {
        reads_linked_exile(&(
            &self.static_abilities,
            &self.mana_abilities,
            &self.activated,
            &self.triggered,
            (&self.spell, &self.modal_spell, &self.cast_options),
        ))
    }

    fn collect_remembered(&self, facts: &mut BTreeSet<RememberedFact>) {
        for ability in &self.static_abilities {
            if ability.functioning_zone == FunctioningZone::Battlefield {
                let value = json(ability);
                collect_linked(&value, facts);
                if !ability.effect.replaces_only_own_entry() {
                    collect_cast(&value, facts);
                }
            }
        }
        for ability in &self.mana_abilities {
            let value = json(ability);
            collect_linked(&value, facts);
            collect_paid(&value, facts);
            if keeps_effect(&value) {
                facts.insert(RememberedFact::Effect);
            }
        }
        for ability in &self.activated {
            let value = json(ability);
            if ability.functioning_zone == FunctioningZone::Battlefield {
                collect_linked(&value, facts);
                // The ability announces its own X (CR 107.3a).
                collect_paid(&value, facts);
            }
            if keeps_effect(&value)
                || lends_linked(&value)
                || ability.functioning_zone == FunctioningZone::Graveyard && unearths(&value)
            {
                facts.insert(RememberedFact::Effect);
            }
        }
        for ability in &self.triggered {
            let value = json(ability);
            if ability.functioning_zone == FunctioningZone::Battlefield {
                collect_linked(&value, facts);
                if !reads_its_own_event(ability) {
                    collect_cast(&value, facts);
                }
            }
            if keeps_effect(&value) || lends_linked(&value) {
                facts.insert(RememberedFact::Effect);
            }
        }
    }
}

/// A trigger on this permanent entering, or on a spell being cast, reads
/// that event's own spell.
fn reads_its_own_event(ability: &TriggeredAbility) -> bool {
    ability
        .condition
        .event()
        .is_some_and(|event| event.is_own(EventAct::Enters) || event.is(EventAct::Casts))
}

/// CR 601.2h, 702.44a: what a rule in `value`, an ability or a whole card,
/// asks about the mana that was spent: whether its color matters, and which
/// kinds of source.
pub fn spent_mana_read(value: &impl Serialize) -> (bool, SourceMarks) {
    // Most text asks nothing, and writing it is far cheaper than walking it.
    let text = serde_json::to_string(value).expect("an ability serializes");
    let asks = [
        r#""mana_spent""#,
        r#""aggregate":"colors""#,
        r#""aggregate":"same_color""#,
        r#""by":{"#,
        r#""spend_only""#,
        r#""x_from""#,
    ];
    if !asks.iter().any(|form| text.contains(form)) {
        return (false, SourceMarks::NONE);
    }
    let value = serde_json::from_str(&text).expect("an ability deserializes");
    let field = json(&HistoryField::ManaSpent {
        test: ManaTest::ANY,
    });
    let colors = std::cell::Cell::new(
        has_form(&value, "aggregate", &HistoryAggregate::Colors {})
            || has_form(&value, "aggregate", &HistoryAggregate::SameColor {}),
    );
    let marks = std::cell::Cell::new(SourceMarks::NONE);
    any_object(&value, &|object| {
        if object.get("field") == field.get("field")
            && let Some(test) = object.get("test")
        {
            let test: ManaTest = serde_json::from_value(test.clone()).expect("a mana test");
            colors.set(colors.get() || !test.colors.is_empty());
            marks.set(marks.get().union(test.from.into_iter().collect()));
        }
        // What pays a cost: {S}, or what "Spend only" says.
        let pays = [
            object.get("by"),
            object.get("spend_only").and_then(|only| only.get("mana")),
            object.get("x_from").and_then(|only| only.get("mana")),
        ];
        for test in pays.into_iter().flatten() {
            if let Ok(test) = serde_json::from_value::<ManaTest>(test.clone()) {
                marks.set(marks.get().union(test.from.into_iter().collect()));
            }
        }
        false
    });
    (colors.get(), marks.get())
}

/// CR 400.7d, 601.2h: whether `value` asks which mana was spent on casts it
/// names or counts, not only on the reader's own or its event's.
pub fn names_spent_mana_of_casts(value: &impl Serialize) -> bool {
    any_object(&json(value), &|object| {
        object.contains_key("window")
            && serde_json::from_value::<HistoryQuery>(Value::Object(object.clone())).is_ok_and(
                |query| {
                    spent_mana_read(&query) != (false, SourceMarks::NONE)
                        && (query.window != HistoryWindow::CommittedCast
                            || !matches!(query.named_cast(), None | Some(Ref::Source)))
                },
            )
    })
}

fn json(value: &impl Serialize) -> Value {
    serde_json::to_value(value).expect("an ability serializes")
}

/// Whether `wanted` holds of any object inside `value`. The operand types
/// nest too many ways for one typed walk, and every form is tagged.
pub(crate) fn any_object(
    value: &Value,
    wanted: &impl Fn(&serde_json::Map<String, Value>) -> bool,
) -> bool {
    match value {
        Value::Object(object) => {
            wanted(object) || object.values().any(|value| any_object(value, wanted))
        }
        Value::Array(values) => values.iter().any(|value| any_object(value, wanted)),
        _ => false,
    }
}

/// Whether `value` holds the same variant as `form`, whose tag is `tag`.
fn has_form(value: &Value, tag: &str, form: &impl Serialize) -> bool {
    let form = json(form);
    let name = form.get(tag).expect("a form carries its tag");
    any_object(value, &|object| object.get(tag) == Some(name))
}

/// CR 607.2a: whether anything inside `value` asks for the cards exiled with
/// its source, wherever it stands: a target, a cost, an effect, a condition
/// or a number. An ability it gives, or a token's, names its own holder.
pub(crate) fn reads_linked_exile(value: &impl Serialize) -> bool {
    fn within(value: &Value, reads: &impl Fn(&serde_json::Map<String, Value>) -> bool) -> bool {
        match value {
            Value::Object(object) => {
                let is = |tag: &str, name: &str| object.get(tag).is_some_and(|held| held == name);
                let own = |key: &str| match () {
                    () if is("change", "grant_ability") => false,
                    () if is("token", "recipe") => matches!(key, "power" | "toughness"),
                    () => true,
                };
                reads(object) || (object.iter()).any(|(key, held)| own(key) && within(held, reads))
            }
            Value::Array(values) => values.iter().any(|value| within(value, reads)),
            _ => false,
        }
    }
    let forms = [
        json(&Atom::exiled_with_source()),
        json(&Past::Linked { link: 0 }),
        json(&Verb::ReturnFromLinkedExile),
        json(&Rule::LinkedExileLook),
    ];
    within(&json(value), &|object| {
        forms.iter().any(|form| {
            (form.as_object().into_iter().flatten())
                .all(|(key, held)| object.get(key) == Some(held))
        })
    })
}

fn collect_linked(value: &Value, facts: &mut BTreeSet<RememberedFact>) {
    let until = has_form(value, "to", &Destination::ExileUntilSourceLeaves);
    if until {
        facts.insert(RememberedFact::ExiledUntilItLeaves);
    }
    if !until && reads_linked_exile(value)
        || any_object(value, &|object| {
            object
                .get("keep")
                .and_then(|k| k.get("link"))
                .is_some_and(|write| write.get("result").is_some())
        })
    {
        facts.insert(RememberedFact::LinkedExile);
    }
}

fn collect_paid(value: &Value, facts: &mut BTreeSet<RememberedFact>) {
    let window = json(&HistoryWindow::CommittedCast);
    if any_object(value, &|object| object.get("window") == Some(&window))
        || has_form(value, "amount", &Amount::CostPayments { options: vec![] })
        || has_form(
            value,
            "set",
            &SetExpr::TappedFor {
                cost: TapCost::Convoke,
            },
        )
    {
        facts.insert(RememberedFact::PaidCost);
    }
}

fn collect_cast(value: &Value, facts: &mut BTreeSet<RememberedFact>) {
    collect_paid(value, facts);
    let announced = json(&crate::kir::Ref::AnnouncedX);
    if any_object(value, &|object| {
        object.values().any(|value| *value == announced)
    }) {
        facts.insert(RememberedFact::X);
    }
}

/// CR 611.2b: "for as long as".
fn keeps_effect(value: &Value) -> bool {
    any_object(value, &|object| object.contains_key("as_long_as"))
}

/// CR 611.2b, 400.7: whether the cards it exiles as its own may be played for
/// as long as they stay there.
fn lends_linked(value: &Value) -> bool {
    let mut linked = BTreeSet::new();
    collect_linked(value, &mut linked);
    let until = json(&Until::Indefinite);
    let lends = |object: &serde_json::Map<String, Value>| {
        object.get("verb").is_some_and(|verb| verb == "permit")
            && object.get("until") == Some(&until)
    };
    !linked.is_empty() && any_object(value, &lends)
}

/// CR 614.1a, 702.84a: whether it returns the card with a replacement
/// effect that lasts, as unearth does.
fn unearths(value: &Value) -> bool {
    any_object(value, &|object| {
        object
            .get("verb")
            .is_some_and(|verb| verb == "install_replacement")
    })
}
