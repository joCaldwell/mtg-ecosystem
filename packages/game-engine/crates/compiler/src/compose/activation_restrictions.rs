//! CR 602.1b, 602.5, 602.5b-d, 307.5 and 508.1 (2026-09-25). The printed
//! restriction is a permission gate, separate from the cost and effect.
//! "Activate only if [condition]" reads the current game state as the
//! activation begins (CR 602.5). We consume the printed clause in order
//! and check its fields against the AST before admitting the condition.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use kir::{Atom, Cmp, Cond};
use serde_json::{Map, Value, json};

fn reject() -> Failure {
    unsupported("restriction", "unsupported activation restriction")
}

/// Binds a printed player path ("/restriction/condition/who") to a kernel
/// player through the block's resolution.
pub(super) type PlayerAt<'a> = dyn Fn(&str) -> Result<Option<PlayerExpr>, Failure> + 'a;

#[derive(Default)]
struct Terms {
    timing: Option<SpellTiming>,
    window: Option<ActivationWindow>,
    once_each_turn: bool,
    condition: Option<Cond>,
}

pub(super) fn lower(
    source: Option<Value>,
    line: &str,
    player: &PlayerAt<'_>,
) -> Result<(SpellTiming, Option<ActivationRestriction>), Failure> {
    let line = line.lines().next().unwrap_or_default().replace('’', "'");
    let mut clauses = line
        .split(". ")
        .filter(|clause| clause.starts_with("Activate "));
    let suffix = clauses.next();
    let Some(source) = source else {
        require(suffix.is_none())?;
        return Ok((SpellTiming::Instant, None));
    };
    let suffix = suffix
        .filter(|part| line.ends_with(part))
        .ok_or_else(reject)?;
    require(clauses.next().is_none())?;
    let suffix = suffix.strip_suffix('.').ok_or_else(reject)?;
    let mut printed = Printed(suffix);
    printed.expect("Activate ")?;
    let source: ast::ActivationRestriction = typed(&source, "restriction").map_err(|_| reject())?;
    if let ast::ActivationRestriction::ActivationLimit(limit) = &source {
        let n = limit.maximum;
        require((2..=12).contains(&n) && limit.period.as_str() == "turn")?;
        printed.expect("no more than ")?;
        if n == 2 {
            printed.expect("twice")?;
        } else {
            printed.number_is(Quantity::from(n), false)?;
            printed.expect(" times")?;
        }
        printed.expect(" each turn")?;
        printed.finish()?;
        return Ok((
            SpellTiming::Instant,
            Some(ActivationRestriction {
                window: None,
                once_each_turn: false,
                times_each_turn: Some(n as u32),
                condition: None,
            }),
        ));
    }
    printed.expect("only ")?;
    let mut terms = Terms::default();
    if let ast::ActivationRestriction::AllOf(group) = &source {
        require(group.restrictions.len() >= 2)?;
        for (i, term) in group.restrictions.iter().enumerate() {
            if i > 0 {
                printed.expect(" and only ")?;
            }
            lower_term(
                &format!("/restriction/restrictions/{i}"),
                term,
                &mut terms,
                player,
                &mut printed,
            )?;
        }
    } else {
        lower_term("/restriction", &source, &mut terms, player, &mut printed)?;
    }
    printed.finish()?;
    let timing = terms.timing.unwrap_or(SpellTiming::Instant);
    let restriction = (terms.window.is_some() || terms.once_each_turn || terms.condition.is_some())
        .then_some(ActivationRestriction {
            window: terms.window,
            once_each_turn: terms.once_each_turn,
            times_each_turn: None,
            condition: terms.condition,
        });
    Ok((timing, restriction))
}

fn lower_term(
    path: &str,
    term: &ast::ActivationRestriction,
    terms: &mut Terms,
    player: &PlayerAt<'_>,
    printed: &mut Printed<'_>,
) -> Result<(), Failure> {
    use ast::{ActivationRestriction as R, ActivationRestrictionTiming as Timing};
    use ast::{
        ActivationRestrictionTimingBefore::DeclareAttackers, ActivationRestrictionTimingTurn::Your,
    };
    let (window, words) = match term {
        R::OnceEachTurn(_) if !terms.once_each_turn => {
            terms.once_each_turn = true;
            return printed.expect("once each turn");
        }
        R::Sorcery(_) if terms.timing.is_none() && terms.window.is_none() => {
            terms.timing = Some(SpellTiming::MainPhase);
            return printed.expect("as a sorcery");
        }
        R::Timing(timing) => match timing.as_ref() {
            Timing {
                turn: Some(Your),
                phase: None,
                before: None,
                after: None,
            } => (ActivationWindow::YourTurn, "during your turn"),
            Timing {
                turn: Some(Your),
                phase: Some(ast::PhaseName::Upkeep),
                before: None,
                after: None,
            } => (ActivationWindow::YourUpkeep, "during your upkeep"),
            Timing {
                turn: Some(Your),
                phase: None,
                before: Some(DeclareAttackers),
                after: None,
            } => (
                ActivationWindow::YourTurnBeforeAttackers,
                "during your turn, before attackers are declared",
            ),
            Timing {
                turn: None,
                phase: Some(ast::PhaseName::Combat),
                before: None,
                after: None,
            } => (ActivationWindow::Combat, "during combat"),
            Timing {
                turn: None,
                phase: Some(ast::PhaseName::EndOfCombat),
                before: None,
                after: None,
            } => (
                ActivationWindow::EndOfCombat,
                "during the end of combat step",
            ),
            _ => return Err(reject()),
        },
        R::Condition(clause)
            if matches!(clause.condition.as_ref(), ast::Condition::NotYourTurn(_)) =>
        {
            (ActivationWindow::NotYourTurn, "if it's not your turn")
        }
        R::Condition(clause) if terms.condition.is_none() => {
            printed.expect("if ")?;
            terms.condition = Some(condition(
                &format!("{path}/condition"),
                &clause.condition,
                player,
                printed,
            )?);
            return Ok(());
        }
        _ => return Err(reject()),
    };
    require(terms.window.is_none() && terms.timing.is_none())?;
    terms.window = Some(window);
    printed.expect(words)
}

/// Require that the complete read condition agrees with its printed tokens.
pub(super) fn condition(
    path: &str,
    clause: &ast::Condition,
    player: &PlayerAt<'_>,
    printed: &mut Printed<'_>,
) -> Result<Cond, Failure> {
    let value = archived(clause);
    let value = &value;
    let fields = value.as_object().map(Map::len).unwrap_or(0);
    let you = || PlayerExpr::you(kir::Context::Activated);
    let activator = |who: &str| -> Result<(), Failure> {
        (player(&format!("{path}/{who}"))? == Some(you()))
            .then_some(())
            .ok_or_else(reject)
    };
    if let Some(turn_facts::Check {
        fact,
        cmp,
        value: n,
    }) = turn_facts::lower(clause)
    {
        if value.get("who").is_some() {
            activator("who")?;
        }
        printed.history(fact, cmp, &n)?;
        let cond = Cond::TurnHistory {
            fact,
            cmp,
            value: n,
        };
        kir::ActivationCondition::of(&cond).map_err(|_| reject())?;
        return Ok(cond);
    }
    let cond = match value["condition"].as_str() {
        // "if you control a [filter]": at least one such permanent.
        Some("control") if fields == 3 && value["who"] == json!({"player": "you"}) => {
            activator("who")?;
            let what = &value["what"];
            if what.as_object().map(Map::len) != Some(3)
                || what["ref"] != "filter"
                || what["count"] != json!({"amount": "fixed", "value": 1})
            {
                return Err(reject());
            }
            let filter = &what["filter"];
            printed.expect("you control ")?;
            printed.noun(filter, Noun::Singular)?;
            controlled(filter, Cmp::AtLeast, 1.into())?
        }
        // "if you control N or more [filter]" / "no [filter]".
        Some("control-count") if fields == 4 && value["who"] == json!({"player": "you"}) => {
            activator("who")?;
            let (cmp, n) = control::comparison(&value["comparison"])?;
            printed.expect("you control ")?;
            match (cmp, n.to_u32()) {
                (Cmp::Exactly, Some(0)) => printed.expect("no ")?,
                (Cmp::AtLeast, Some(2..=12)) => printed.at_least(&n)?,
                _ => return Err(reject()),
            }
            printed.noun(&value["of"], Noun::Plural)?;
            controlled(&value["of"], cmp, n)?
        }
        // CR 400.7: "if this land entered this turn", the source itself.
        Some("zone-change-history")
            if fields == 5
                && value["event"] == "enters"
                && value["to"] == json!({"zone": "battlefield"})
                && value["during"] == "this-turn"
                && value["subject"]["match"] == "object"
                && value["subject"].as_object().map(Map::len) == Some(2)
                && value["subject"]["what"]["ref"] == "this"
                && value["subject"]["what"].as_object().map(Map::len) == Some(2) =>
        {
            let noun = match value["subject"]["what"]["noun"].as_str() {
                Some(n @ ("land" | "creature" | "artifact" | "enchantment" | "permanent")) => n,
                _ => return Err(reject()),
            };
            printed.expect("this ")?;
            printed.expect(noun)?;
            printed.expect(" entered this turn")?;
            Cond::Measured {
                measure: kir::Measure::SourceEnteredThisTurn {},
                cmp: Cmp::AtLeast,
                value: 1.into(),
            }
        }
        // CR 208.1, 107.1b: "if creatures you control have total power N or
        // greater".
        Some("compare")
            if fields == 3
                && value["value"]["amount"] == "attribute-sum"
                && value["value"]["attribute"] == "power"
                && value["value"].as_object().map(Map::len) == Some(3)
                && value["value"]["among"]["ref"] == "each"
                && value["value"]["among"].as_object().map(Map::len) == Some(2)
                && value["value"]["among"]["filter"]["control"] == "you" =>
        {
            let (cmp, n) = control::comparison(&value["comparison"])?;
            if cmp != Cmp::AtLeast || !matches!(n.to_u32(), Some(1..=40)) {
                return Err(reject());
            }
            let mut filter = value["value"]["among"]["filter"].clone();
            filter.as_object_mut().ok_or_else(reject)?.remove("control");
            printed.noun(&filter, Noun::Plural)?;
            printed.expect(" you control have total power ")?;
            printed.number_is(n.clone(), true)?;
            printed.expect(" or greater")?;
            let Cond::Compare {
                left:
                    kir::Amount::Count {
                        set: kir::SetExpr::Matching { filter: pred, .. },
                    },
                ..
            } = controlled(&filter, Cmp::AtLeast, n.clone())?
            else {
                return Err(reject());
            };
            Cond::Measured {
                measure: kir::Measure::TotalPower { filter: pred },
                cmp: Cmp::AtLeast,
                value: n,
            }
        }
        // CR 102.2-102.3: "if an opponent controls more lands than you".
        Some("control-count")
            if fields == 4
                && value["who"] == json!({"player": "an-opponent"})
                && value["comparison"]["op"] == "gt"
                && value["comparison"]["value"]["amount"] == "count" =>
        {
            let kind = match &value["of"] {
                of if *of == json!({"types": ["land"]}) => (CardKind::Land, "lands"),
                of if *of == json!({"types": ["creature"]}) => (CardKind::Creature, "creatures"),
                _ => return Err(reject()),
            };
            let mut mine = value["of"].clone();
            mine["control"] = json!("you");
            if value["comparison"] != json!({"op": "gt", "value": {"amount": "count", "of": mine}})
            {
                return Err(reject());
            }
            printed.expect("an opponent controls more ")?;
            printed.expect(kind.1)?;
            printed.expect(" than you")?;
            let comparison = kir::BoardCountComparison {
                filter: Pred(vec![Atom::Type { kind: kind.0 }]),
                player: kir::ComparedPlayer::Opponents { var: 0 },
            };
            comparison.condition(Context::Activated)
        }
        // CR 102.2-102.3, 109.5: "if an opponent controls N or more
        // [filter]", one opponent's permanents.
        Some("control-count")
            if fields == 4 && value["who"] == json!({"player": "an-opponent"}) =>
        {
            let (cmp, n) = control::comparison(&value["comparison"])?;
            require(cmp == Cmp::AtLeast && matches!(n.to_u32(), Some(2..=12)))?;
            printed.expect("an opponent controls ")?;
            printed.at_least(&n)?;
            printed.noun(&value["of"], Noun::Plural)?;
            opponent_controls(&value["of"], n)?
        }
        // "if an opponent controls a [filter]".
        Some("control") if fields == 3 && value["who"] == json!({"player": "an-opponent"}) => {
            let what = &value["what"];
            if what.as_object().map(Map::len) != Some(3)
                || what["ref"] != "filter"
                || what["count"] != json!({"amount": "fixed", "value": 1})
            {
                return Err(reject());
            }
            let filter = &what["filter"];
            printed.expect("an opponent controls ")?;
            printed.noun(filter, Noun::Singular)?;
            opponent_controls(filter, 1.into())?
        }
        // CR 201.2: "if you control N or more [filter] with the same name".
        Some("controls-subset") if fields == 5 => {
            activator("who")?;
            if value["groupConstraints"]
                != json!([{"constraint": "shared-value", "characteristic": "name"}])
            {
                return Err(reject());
            }
            let minimum = &value["minimum"];
            let n = (minimum.as_object().map(Map::len) == Some(2) && minimum["amount"] == "fixed")
                .then(|| minimum["value"].as_i64())
                .flatten()
                .filter(|n| *n >= 2)
                .map(Quantity::from)
                .ok_or_else(reject)?;
            printed.expect("you control ")?;
            printed.number_is(n.clone(), false)?;
            printed.expect(" or more ")?;
            printed.noun(&value["of"], Noun::Plural)?;
            printed.expect(" with the same name")?;
            let Cond::Compare {
                left:
                    kir::Amount::Count {
                        set: kir::SetExpr::Matching { filter, .. },
                    },
                ..
            } = controlled(&value["of"], Cmp::AtLeast, n.clone())?
            else {
                return Err(reject());
            };
            Cond::Measured {
                measure: kir::Measure::SharedName { filter },
                cmp: Cmp::AtLeast,
                value: n,
            }
        }
        // CR 205.2a: "if there are N or more card types among cards in your
        // graveyard".
        Some("compare")
            if fields == 3
                && value["value"]
                    == json!({
                        "amount": "distinct-count", "characteristic": "card-type",
                        "among": {"ref": "each", "filter": {
                            "cls": "card", "zone": {"zone": "graveyard", "owner": "your"}
                        }}
                    }) =>
        {
            let (cmp, n) = control::comparison(&value["comparison"])?;
            if cmp != Cmp::AtLeast || n < 1.into() {
                return Err(reject());
            }
            printed.expect("there are ")?;
            printed.number_is(n.clone(), false)?;
            printed.expect(" or more card types among cards in your graveyard")?;
            Cond::Compare {
                left: kir::Amount::Distinct {
                    set: kir::SetExpr::Matching {
                        zone: kir::ZoneExpr::Graveyard { of: you() },
                        filter: kir::Pred::default(),
                    },
                    characteristic: kir::DistinctCharacteristic::CardType,
                },
                cmp,
                right: kir::Amount::fixed(n),
            }
        }
        // CR 103.4: "if you have at least N life more than your starting
        // life total".
        Some("life-total") if fields == 3 => {
            activator("who")?;
            let comparison = &value["comparison"];
            let b = &comparison["value"]["b"];
            if comparison.as_object().map(Map::len) != Some(2)
                || comparison["op"] != "ge"
                || comparison["value"].as_object().map(Map::len) != Some(3)
                || comparison["value"]["amount"] != "plus"
                || comparison["value"]["a"]
                    != json!({"amount": "starting-life-total", "of": {"player": "you"}})
                || b.as_object().map(Map::len) != Some(2)
                || b["amount"] != "fixed"
            {
                return Err(reject());
            }
            let n = b["value"].as_i64().filter(|n| *n >= 1).ok_or_else(reject)?;
            printed.expect("you have at least ")?;
            printed.number_is(Quantity::from(n), true)?;
            printed.expect(" life more than your starting life total")?;
            Cond::Measured {
                measure: kir::Measure::LifeAboveStarting {},
                cmp: Cmp::AtLeast,
                value: n.into(),
            }
        }
        // "if there are N or more [type] cards in your graveyard".
        Some("count") if fields == 3 => {
            let of = value["of"].as_object().ok_or_else(reject)?;
            if of.get("zone") != Some(&json!({"zone": "graveyard", "owner": "your"}))
                || of.get("cls") != Some(&json!("card"))
            {
                return Err(reject());
            }
            let mut filter = of.clone();
            filter.remove("zone");
            filter.remove("cls");
            let filter = Value::Object(filter);
            let (cmp, n) = control::comparison(&value["comparison"])?;
            require(cmp == Cmp::AtLeast)?;
            match n.to_u32() {
                Some(1) => {
                    printed.expect("there is ")?;
                    printed.noun(&filter, Noun::CardSingular)?;
                }
                Some(2..=12) => {
                    printed.expect("there are ")?;
                    printed.at_least(&n)?;
                    printed.noun(&filter, Noun::CardPlural)?;
                }
                _ => return Err(reject()),
            }
            printed.expect(" in your graveyard")?;
            let pred = predicate(&filter)?;
            let set = kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Graveyard { of: you() },
                filter: pred,
            };
            count(set, cmp, n)
        }
        // "if you have no cards in hand" / "exactly seven cards in hand".
        Some("cards-in-hand") if fields == 3 => {
            activator("who")?;
            let (cmp, n) = control::comparison(&value["comparison"])?;
            printed.expect("you have ")?;
            match (cmp, n.to_u32()) {
                (Cmp::Exactly, Some(0)) => printed.expect("no ")?,
                (Cmp::Exactly, Some(1..=12)) => {
                    printed.expect("exactly ")?;
                    printed.number_is(n.clone(), false)?;
                    printed.expect(" ")?;
                }
                (Cmp::AtLeast, Some(2..=12)) => {
                    printed.number_is(n.clone(), false)?;
                    printed.expect(" or more ")?;
                }
                (Cmp::AtMost, Some(0..=12)) => {
                    printed.number_is(n.clone(), false)?;
                    printed.expect(" or fewer ")?;
                }
                _ => return Err(reject()),
            }
            printed.expect("cards in ")?;
            if cmp == Cmp::AtLeast {
                printed.take("your ");
            }
            printed.expect("hand")?;
            let set = kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Hand { of: you() },
                filter: kir::Pred::default(),
            };
            count(set, cmp, n)
        }
        // CR 506.4: "if this creature is attacking".
        Some("status") if fields == 3 => {
            let (atom, word) = source_status(value)?;
            let filter = kir::Pred(vec![atom]);
            printed.expect("this creature is ")?;
            printed.expect(word)?;
            source(filter)
        }
        // CR 208.1: "if this creature's power is N or greater".
        Some("compare") if fields == 3 => {
            let measured = &value["value"];
            let stat = measured["attribute"].as_str();
            if measured["of"] != json!({"noun": "creature", "ref": "this"})
                && measured["of"] != json!({"ref": "self"})
            {
                return Err(reject());
            }
            if measured.as_object().map(Map::len) != Some(3) || measured["amount"] != "attribute" {
                return Err(reject());
            }
            let (cmp, n) = control::comparison(&value["comparison"])?;
            if cmp != Cmp::AtLeast || !matches!(n.to_u32(), Some(0..=20)) {
                return Err(reject());
            }
            let value = kir::Amount::fixed(n.clone());
            let (atom, stat) = match stat {
                Some("power") => (Atom::Power { cmp, value }, "power"),
                Some("toughness") => (Atom::Toughness { cmp, value }, "toughness"),
                _ => return Err(reject()),
            };
            if !printed.take("this creature's ") {
                printed.expect("~'s ")?;
            }
            printed.expect(stat)?;
            printed.expect(" is ")?;
            printed.number_is(n, true)?;
            printed.expect(" or greater")?;
            source(kir::Pred(vec![atom]))
        }
        // "if this creature is attacking or blocking": one fact of the source.
        Some("any-of")
            if fields == 2
                && value["conditions"]
                    .as_array()
                    .is_some_and(|parts| parts.iter().all(|p| p["condition"] == "status")) =>
        {
            let parts = value["conditions"].as_array().ok_or_else(reject)?;
            let statuses = parts
                .iter()
                .map(source_status)
                .collect::<Result<Vec<_>, _>>()?;
            let [(first, a), (second, b)] = statuses.as_slice() else {
                return Err(reject());
            };
            let filter = kir::Pred(vec![Atom::AnyOf {
                alternatives: vec![
                    kir::Pred(vec![first.clone()]),
                    kir::Pred(vec![second.clone()]),
                ],
            }]);
            printed.expect("this creature is ")?;
            printed.expect(a)?;
            printed.expect(" or ")?;
            printed.expect(b)?;
            source(filter)
        }
        // "A or B": at least one holds.
        Some("any-of") if fields == 2 => {
            let ast::Condition::Conditions(parts) = clause else {
                return Err(reject());
            };
            require(parts.conditions.len() >= 2)?;
            let mut conditions = Vec::new();
            for (i, part) in parts.conditions.iter().enumerate() {
                if i > 0 {
                    printed.expect(" or ")?;
                    printed.take("if ");
                }
                let condition =
                    condition(&format!("{path}/conditions/{i}"), part, player, printed)?;
                conditions.push(Cond::Not {
                    condition: Box::new(condition),
                });
            }
            Cond::Not {
                condition: Box::new(Cond::All { conditions }),
            }
        }
        _ => return Err(reject()),
    };
    kir::ActivationCondition::of(&cond).map_err(|_| reject())?;
    Ok(cond)
}

/// "an opponent controls ... [filter]": the filter names no controller.
fn opponent_controls(filter: &Value, n: Quantity) -> Result<Cond, Failure> {
    if filter.get("control").is_some() || filter.get("zone").is_some() {
        return Err(reject());
    }
    Ok(Cond::Measured {
        measure: kir::Measure::OpponentControls {
            filter: predicate(filter)?,
        },
        cmp: Cmp::AtLeast,
        value: n,
    })
}

fn source(filter: kir::Pred) -> Cond {
    Cond::Satisfies {
        object: kir::Ref::Source,
        filter,
    }
}

/// CR 506.4: the source's printed combat status.
fn source_status(value: &Value) -> Result<(Atom, &'static str), Failure> {
    if value.as_object().map(Map::len) != Some(3)
        || value["what"] != json!({"noun": "creature", "ref": "this"})
    {
        return Err(reject());
    }
    match value["status"].as_str() {
        Some("attacking") => Ok((Atom::Attacking, "attacking")),
        Some("blocking") => Ok((Atom::Blocking, "blocking")),
        _ => Err(reject()),
    }
}

fn count(set: kir::SetExpr, cmp: Cmp, n: Quantity) -> Cond {
    Cond::Compare {
        left: kir::Amount::Count { set },
        cmp,
        right: kir::Amount::fixed(n),
    }
}

/// The permanents the activator controls matching a printed board filter.
fn controlled(filter: &Value, cmp: Cmp, n: Quantity) -> Result<Cond, Failure> {
    if filter.get("control").is_some() || filter.get("zone").is_some() {
        return Err(reject());
    }
    let mut pred = predicate(filter)?;
    pred.0.push(Atom::ControlledBy {
        player: PlayerExpr::you(kir::Context::Activated),
    });
    Ok(count(kir::SetExpr::battlefield(pred), cmp, n))
}

/// A printed filter's predicate; "a Plains or a Swamp" is one
/// [`Atom::AnyOf`] over the alternatives' own predicates.
fn predicate(filter: &Value) -> Result<kir::Pred, Failure> {
    if let Some(alternatives) = filter.get("anyOf") {
        let alternatives = alternatives
            .as_array()
            .filter(|a| a.len() >= 2 && filter.as_object().is_some_and(|o| o.len() == 1))
            .ok_or_else(reject)?
            .iter()
            .map(predicate)
            .collect::<Result<_, _>>()?;
        return Ok(kir::Pred(vec![Atom::AnyOf { alternatives }]));
    }
    let typed: ast::ObjectFilter = typed(filter, "filter")?;
    lower_filter(&typed, kir::Context::Activated)
}

fn color_word(c: &Value) -> Result<&'static str, Failure> {
    Ok(match c.as_str() {
        Some("white") => "white",
        Some("blue") => "blue",
        Some("black") => "black",
        Some("red") => "red",
        Some("green") => "green",
        _ => return Err(reject()),
    })
}

fn require(ok: bool) -> Result<(), Failure> {
    ok.then_some(()).ok_or_else(reject)
}

#[derive(Clone, Copy)]
enum Noun {
    Singular,
    Plural,
    CardSingular,
    CardPlural,
}

/// A reading cursor over the actual printed restriction or mana premise.
pub(super) struct Printed<'a>(pub &'a str);

impl Printed<'_> {
    pub(super) fn take(&mut self, words: &str) -> bool {
        let Some(rest) = self.0.strip_prefix(words) else {
            return false;
        };
        self.0 = rest;
        true
    }

    pub(super) fn expect(&mut self, words: &str) -> Result<(), Failure> {
        require(self.take(words))
    }

    pub(super) fn finish(&self) -> Result<(), Failure> {
        require(self.0.is_empty())
    }

    pub(super) fn number_is(&mut self, expected: Quantity, digits: bool) -> Result<(), Failure> {
        const WORDS: &[&str] = &[
            "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
            "eleven", "twelve",
        ];
        let end = self.0.find(' ').unwrap_or(self.0.len());
        let (word, rest) = self.0.split_at(end);
        let number = if digits {
            if !word.bytes().all(|byte| byte.is_ascii_digit())
                || (word.starts_with('0') && word != "0")
            {
                return Err(reject());
            }
            word.parse::<u32>().ok()
        } else {
            WORDS.iter().position(|w| *w == word).map(|n| n as u32)
        };
        require(number == expected.to_u32() && number.is_some())?;
        self.0 = rest;
        Ok(())
    }

    fn at_least(&mut self, expected: &Quantity) -> Result<(), Failure> {
        let prefix = self.take("at least ");
        self.number_is(expected.clone(), false)?;
        self.expect(if prefix { " " } else { " or more " })
    }

    fn noun(&mut self, filter: &Value, mode: Noun) -> Result<(), Failure> {
        if let Some(alternatives) = filter.get("anyOf") {
            let alternatives = alternatives
                .as_array()
                .filter(|parts| parts.len() >= 2 && filter.as_object().map(Map::len) == Some(1))
                .filter(|_| matches!(mode, Noun::Singular | Noun::CardSingular))
                .ok_or_else(reject)?;
            for (i, alternative) in alternatives.iter().enumerate() {
                if i > 0 {
                    self.expect(" or ")?;
                }
                self.noun(alternative, mode)?;
            }
            return Ok(());
        }
        let shape = filter.as_object().ok_or_else(reject)?;
        let fields = [
            "supertypes",
            "colors",
            "subtypes",
            "types",
            "cls",
            "withAbility",
            "properties",
        ];
        require(shape.keys().all(|field| fields.contains(&field.as_str())))?;
        let mut nouns = Vec::new();
        for field in ["supertypes", "colors", "subtypes", "types"] {
            let Some(items) = shape.get(field) else {
                continue;
            };
            let items = items
                .as_array()
                .filter(|v| !v.is_empty())
                .ok_or_else(reject)?;
            for item in items {
                let word = if field == "colors" {
                    color_word(item)?
                } else {
                    item.as_str().ok_or_else(reject)?
                };
                require(field != "supertypes" || matches!(word, "legendary" | "basic"))?;
                nouns.push(word);
            }
        }
        match (
            matches!(mode, Noun::CardSingular | Noun::CardPlural),
            shape.get("cls"),
        ) {
            (true, None) => nouns.push("card"),
            (false, Some(cls)) if cls == "permanent" && !shape.contains_key("types") => {
                nouns.push("permanent")
            }
            (false, None) => (),
            _ => return Err(reject()),
        }
        let Some((last, lead)) = nouns.split_last() else {
            return Err(reject());
        };
        if matches!(mode, Noun::Singular | Noun::CardSingular) {
            let article = if matches!(
                nouns[0].chars().next().map(|c| c.to_ascii_lowercase()),
                Some('a' | 'e' | 'i' | 'o' | 'u')
            ) {
                "an "
            } else {
                "a "
            };
            self.expect(article)?;
        }
        for word in lead {
            self.expect(word)?;
            self.expect(" ")?;
        }
        self.expect(last)?;
        if matches!(mode, Noun::Plural | Noun::CardPlural) {
            let regular = [
                "artifact",
                "creature",
                "enchantment",
                "land",
                "planeswalker",
                "permanent",
                "card",
            ];
            require(
                regular.contains(last)
                    || shape.get("subtypes").is_some_and(|s| {
                        s.as_array()
                            .is_some_and(|t| t.len() == 1 && t[0].as_str() == Some(last))
                    }),
            )?;
            self.expect("s")?;
        }
        match (shape.get("withAbility"), shape.get("properties")) {
            (None, None) => Ok(()),
            (Some(ability), None) if *ability == json!(["flying"]) => self.expect(" with flying"),
            (None, Some(properties)) => {
                let Some([property]) = properties.as_array().map(Vec::as_slice) else {
                    return Err(reject());
                };
                let (cmp, n) = control::comparison(&property["comparison"])?;
                require(
                    cmp == Cmp::AtLeast
                        && matches!(n.to_u32(), Some(0..=20))
                        && property.as_object().map(Map::len) == Some(2),
                )?;
                self.expect(" with ")?;
                match property["property"].as_str() {
                    Some(stat @ ("power" | "toughness")) => self.expect(stat)?,
                    _ => return Err(reject()),
                }
                self.expect(" ")?;
                self.number_is(n, true)?;
                self.expect(" or greater")
            }
            _ => Err(reject()),
        }
    }

    fn history(&mut self, fact: kir::TurnFact, cmp: Cmp, n: &Quantity) -> Result<(), Failure> {
        use kir::TurnFact::*;
        require(cmp == Cmp::AtLeast)?;
        match (fact, n.to_u32()) {
            (Attacked, Some(1)) => self.expect("you attacked this turn"),
            (CreatureDied, Some(1)) => self.expect("a creature died this turn"),
            (LifeGained, Some(1)) => self.expect("you gained life this turn"),
            (TokensCreated, Some(1)) => self.expect("you created a token this turn"),
            (NoncreatureSpellsCast, Some(1)) => {
                self.expect("you've cast a noncreature spell this turn")
            }
            (InstantOrSorcerySpellsCast, Some(1)) => {
                self.expect("you've cast an instant or sorcery spell this turn")
            }
            (SpellsCast | NoncreatureSpellsCast | InstantOrSorcerySpellsCast, Some(2..=12)) => {
                self.expect("you've cast ")?;
                self.number_is(n.clone(), false)?;
                self.expect(" or more ")?;
                match fact {
                    NoncreatureSpellsCast => self.expect("noncreature ")?,
                    InstantOrSorcerySpellsCast => self.expect("instant and/or sorcery ")?,
                    _ => {}
                }
                self.expect("spells this turn")
            }
            _ => Err(reject()),
        }
    }
}
