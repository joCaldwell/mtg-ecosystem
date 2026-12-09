use super::*;
use serde_json::json;

macro_rules! card_fixture {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}
pub(super) use card_fixture;

pub(super) fn lowered_fixture<'a>(raw: impl Into<Fixture<'a>>) -> Definition {
    match compile(CURRENT, raw) {
        CompileResult::Lowered { definition } => *definition,
        other => panic!("expected a lowering, got {other:?}"),
    }
}

pub(super) fn reject_reason<'a>(raw: impl Into<Fixture<'a>>) -> String {
    match compile(CURRENT, raw) {
        CompileResult::Unsupported { reason, .. } | CompileResult::Invalid { reason, .. } => reason,
        CompileResult::Lowered { .. } => panic!("changed source lowered unexpectedly"),
    }
}

pub(super) enum Fixture<'a> {
    Exact(&'a str),
    Edited(&'a EditedSource),
}

pub(super) struct EditedSource {
    original: String,
    row: serde_json::Value,
}

impl<'a> From<&'a str> for Fixture<'a> {
    fn from(raw: &'a str) -> Self {
        Self::Exact(raw)
    }
}

impl<'a> From<&&'a str> for Fixture<'a> {
    fn from(raw: &&'a str) -> Self {
        Self::Exact(raw)
    }
}

impl<'a> From<&'a EditedSource> for Fixture<'a> {
    fn from(edited: &'a EditedSource) -> Self {
        Self::Edited(edited)
    }
}

pub(super) fn edit_source<'a>(
    fixture: impl Into<Fixture<'a>>,
    edit: impl FnOnce(&mut serde_json::Value),
) -> EditedSource {
    let (original, mut row) = match fixture.into() {
        Fixture::Exact(raw) => (raw.to_owned(), serde_json::from_str(raw).unwrap()),
        Fixture::Edited(edited) => (edited.original.clone(), edited.row.clone()),
    };
    edit(&mut row);
    EditedSource { original, row }
}

/// Synthetic neighbors test semantic lowering after the printed verifier.
/// Read the seed through the exact input route, then edit the same card input
/// the verifier normally hands to composition.
pub(super) fn edited_card(
    archive: &AcceptedArchive,
    edited: &EditedSource,
) -> Result<CardSource, Failure> {
    let verified = ingest::verify_current_fixture(archive, &edited.original)?;
    let mut card = ingest::read_card(&verified)?;
    let shape = &edited.row["source"];
    card.source = decode(&shape.to_string(), "source")?;
    card.record.source = serde_json::value::to_raw_value(shape).unwrap();
    card.record.source_sha256 = sha256(card.record.source.get().as_bytes());
    let mut abilities = Vec::new();
    for (index, (source, result)) in card.faces.iter_mut().enumerate() {
        let printed = shape.get("card_faces").map_or(shape, |faces| &faces[index]);
        let face = &edited.row["faces"][index]["result"];
        *source = decode(&printed.to_string(), "source.face")?;
        let verified = std::mem::take(&mut result.lines);
        *result = decode(&face.to_string(), "faces.result")?;
        // An unchanged printed line keeps its verified node starts; an
        // edited node absent from them takes its enclosing node's start.
        for (line, verified) in result.lines.iter_mut().zip(verified) {
            if line.text == verified.text {
                line.node_starts = verified.node_starts;
            }
        }
        abilities.push(result.abilities.get());
    }
    card.ast_sha256 = sha256(format!("[{}]", abilities.join(",")).as_bytes());
    // The synthetic source and lines will be checked again by composition.
    card.verified_faces = false;
    Ok(card)
}

/// The block account of a frozen row, with block `index`'s sentences
/// replaced by `effects` when given, and that block as composition decodes
/// it. Install the account for the block before lowering its nodes.
pub(super) fn accounted(
    raw: &str,
    index: usize,
    effects: Option<Vec<serde_json::Value>>,
) -> Result<(resolution::Resolution, ast::Ability), Failure> {
    let edited = edit_source(raw, |row| {
        if let Some(effects) = effects {
            let result = &mut row["faces"][0]["result"];
            result["abilities"][index]["effects"] = effects.into();
            let abilities = result["abilities"].as_array().unwrap().clone();
            for (line, ability) in abilities.into_iter().enumerate() {
                result["lines"][line]["ability"] = ability;
            }
        }
    });
    let card = edited_card(accepted_manifest(CURRENT).unwrap(), &edited)?;
    let (resolution, mut typed) = block_account::account(&card)?;
    Ok((resolution, typed.swap_remove(0).swap_remove(index)))
}

fn lower<'a>(
    archive: &AcceptedArchive,
    fixture: impl Into<Fixture<'a>>,
) -> Result<Definition, Failure> {
    match fixture.into() {
        Fixture::Exact(raw) => crate::catalog::lower_archive_fixture(archive, raw),
        Fixture::Edited(edited) => compose_card(archive, edited_card(archive, edited)?, None),
    }
}

pub(super) fn compile<'a>(header: &str, fixture: impl Into<Fixture<'a>>) -> CompileResult {
    compile_result(
        accepted_manifest(header)
            .map_err(|e| invalid("manifest", e))
            .and_then(|archive| lower(archive, fixture)),
    )
}

pub(super) fn blockers<'a>(archive: &AcceptedArchive, fixture: impl Into<Fixture<'a>>) -> Blockers {
    match fixture.into() {
        Fixture::Exact(raw) => {
            let verified = ingest::verify_current_fixture(archive, raw).unwrap();
            super::blockers(archive, &verified)
        }
        Fixture::Edited(edited) => {
            let (mut found, failure) =
                probe_blockers(archive, edited_card(archive, edited).unwrap());
            found.card = failure;
            found
        }
    }
}

fn lower_current<'a>(fixture: impl Into<Fixture<'a>>) -> Result<Definition, Failure> {
    lower(accepted_manifest(CURRENT).unwrap(), fixture)
}

fn card(kind: CardKind) -> Card<'static> {
    Card {
        kind,
        additional_types: &[],
        subtypes: &[],
    }
}

#[test]
fn frozen_temporal_operands_carry_their_exact_window_and_fields() {
    const MANIFEST: &str = crate::fixtures::CURRENT_HEADER_FILE;
    let accepted = mtg_contracts::accepted_archives().unwrap();
    let archive = accepted
        .iter()
        .find(|row| row.manifest_file == MANIFEST)
        .unwrap();
    let condition = |raw: &str, pointer: &str| {
        ingest::verify_current_fixture(archive, raw).unwrap();
        let row: serde_json::Value = serde_json::from_str(raw).unwrap();
        ast::Condition::deserialize(row.pointer(pointer).unwrap()).unwrap()
    };
    // The condition's "this creature" is the account's source (CR 700.7).
    let (resolution, dragster) = accounted(
        include_str!("../../../../tests/fixtures/cards/6aa96a6e-9a88-4662-aa26-b4c16c0ef650.json"),
        0,
        None,
    )
    .unwrap();
    let _references = crate::references::install(&dragster, resolution.block_refs(0).unwrap());
    let ast::Ability::Triggered(dragster) = &dragster else {
        panic!("triggered block");
    };
    let dragster = dragster.condition.as_deref().unwrap();
    let query = turn_facts::lower(dragster, &|what| unsupported("condition", what))
        .unwrap()
        .unwrap()
        .query;
    assert_eq!(
        query.event,
        kir::HistoryEvent::CombatDeclaration {
            role: kir::HistoryCombatRole::Either,
            participant: kir::Pred::source(),
            defender: None,
            counterpart: None,
            candidate: false,
        }
    );
    assert_eq!(query.window, kir::HistoryWindow::Combat);

    let phase = condition(
        include_str!("../../../../tests/fixtures/cards/3029df1d-d02a-4fed-8ab4-000a2096f823.json"),
        "/faces/0/result/abilities/0/effects/1/condition",
    );
    for window in [
        kir::HistoryWindow::CastInProgress,
        kir::HistoryWindow::CommittedCast,
    ] {
        let query = turn_facts::spell_cast(&phase, window).unwrap().query;
        assert_eq!(
            query,
            kir::HistoryQuery::casts(
                window,
                kir::HistoryPlayer::Controller,
                kir::HistoryCast {
                    phase: Some(kir::HistoryPhase::Main),
                    own_turn: true,
                    ..Default::default()
                }
            )
        );
        query.check().unwrap();
    }

    let paid = condition(
        include_str!("../../../../tests/fixtures/cards/c9cd57f6-1f69-4ea1-9672-ca944759c7e8.json"),
        "/faces/0/result/abilities/1/effects/0/condition",
    );
    let check = turn_facts::spell_cast(&paid, kir::HistoryWindow::CommittedCast).unwrap();
    check.query.check().unwrap();
    assert_eq!(
        check.query.aggregate,
        kir::HistoryAggregate::Sum {
            field: kir::HistoryField::ManaSpent {
                color: Some(Color::C)
            }
        }
    );
    assert_eq!((check.cmp, check.value), (kir::Cmp::AtLeast, 3.into()));
    assert!(turn_facts::spell_cast(&paid, kir::HistoryWindow::CastInProgress).is_none());
}

/// CR 603.2 and 726.3: a source attack can read the monarch at match time.
/// The opponent attack in Emberwilde Captain and cast events keep their
/// located gate rejections.
#[test]
fn move_history_checks_the_shared_filter_and_route() {
    let lower = |value| {
        let clause = ast::Condition::deserialize(value).unwrap();
        turn_facts::lower(&clause, &|what| unsupported("abilities.condition", what))
    };
    let mut archive = json!({
        "condition": "zone-change-history", "event": "put-into-zone",
        "subject": {
            "match": "filter",
            "filter": {"allOf": [{"anyOf": [{"types": ["artifact"]}, {"types": ["creature"]}]}]},
            "comparison": {"op": "ge", "value": {"amount": "fixed", "value": 2}}
        },
        "from": {"zone": "battlefield"}, "to": {"zone": "graveyard", "owner": "any"},
        "during": "last-turn"
    });
    // Both disjuncts are in one predicate over one move, even when the
    // moving permanent has both types (CR 205.2b, 603.10a).
    let check = lower(archive.clone()).unwrap().unwrap();
    assert_eq!(check.query.window, kir::HistoryWindow::PreviousTurn);
    assert_eq!(check.query.aggregate, kir::HistoryAggregate::Count {});
    let kir::HistoryEvent::Move { from, to, object } = check.query.event else {
        panic!("expected a single move query");
    };
    assert_eq!(
        (from, to),
        (kir::HistoryZone::Battlefield, kir::HistoryZone::Graveyard)
    );
    assert!(matches!(
        object.0.as_slice(),
        [kir::Atom::AnyOf { alternatives }] if alternatives.len() == 2
    ));

    archive["subject"]["filter"]["allOf"][0]["anyOf"][1]["status"] = json!(["tapped"]);
    let Err(error) = lower(archive.clone()) else {
        panic!("history cannot read whether the departing object was tapped");
    };
    assert_eq!(error.path, "abilities.condition");
    assert!(
        error
            .reason
            .ends_with("predicate needs facts absent from retained appearance: Tapped")
    );

    archive["to"]["owner"] = json!("your");
    let Err(error) = lower(archive) else {
        panic!("a graveyard owner's relationship is not the move actor");
    };
    assert_eq!(error.reason, "zone_change_history:route");
}

#[test]
fn event_gates_read_designations_on_supported_events() {
    let creature = card(CardKind::Creature);
    let attacks = json!({"trigger":"attacks","what":{"ref":"this","noun":"creature"}});
    let gate = |event, condition| {
        json!({"trigger":"event-gated","event":event,
            "gate":{"gate":"condition","condition":condition}})
    };
    let read = |raw: serde_json::Value| {
        sourced_trigger(raw, json!([]), |trigger, _| {
            events::pattern(&creature, trigger)
        })
    };
    let monarch = json!({"condition":"designation","who":{"player":"you"},"designation":"monarch"});
    let (pattern, condition) = read(gate(attacks.clone(), monarch.clone())).unwrap();
    assert!(
        matches!(pattern, EventPattern::Attacks { attacker, .. } if attacker == kir::Pred::source())
    );
    assert_eq!(
        condition,
        Some(kir::Cond::Designated {
            players: kir::PlayerExpr::you(Context::Triggered),
            designation: kir::PlayerDesignation::Monarch,
        })
    );
    let opponent_attacks_you = json!({"trigger":"player-attacks","who":{"player":"an-opponent"},
        "per":"declaration","whom":{"player":"you"}});
    // CR 603.2, 603.10: Emberwilde Captain's "an opponent attacks you while
    // you're the monarch" reads the monarch after the declaration.
    let (pattern, condition) = read(gate(opponent_attacks_you, monarch)).unwrap();
    assert!(matches!(pattern, EventPattern::AttackDeclaration { .. }));
    assert_eq!(
        condition,
        Some(kir::Cond::Designated {
            players: kir::PlayerExpr::you(Context::Triggered),
            designation: kir::PlayerDesignation::Monarch,
        })
    );
    let dinosaur = json!({"condition":"control","who":{"player":"you"},
        "what":{"ref":"filter","filter":{"subtypes":["Dinosaur"]},
            "count":{"amount":"fixed","value":1}}});
    let (pattern, condition) = read(gate(attacks, dinosaur.clone())).unwrap();
    assert!(matches!(pattern, EventPattern::Attacks { .. }) && condition.is_some());
    let cast = json!({"trigger":"cast","who":{"player":"an-opponent"},"what":{"cls":"spell"}});
    assert_eq!(
        read(gate(cast, dinosaur)).unwrap_err().reason,
        "trigger:event_gated:cast"
    );
}

fn read_intervening(raw: &serde_json::Value, pattern: &EventPattern) -> Result<kir::Cond, Failure> {
    let condition = ast::Condition::deserialize(raw)
        .map_err(|error| unsupported("abilities.condition", error.to_string()))?;
    events::intervening(&condition, pattern, None)
}

fn read_activation_restriction(
    raw: Option<serde_json::Value>,
    player: &dyn Fn(&str) -> Result<Option<PlayerExpr>, Failure>,
) -> Result<(SpellTiming, Option<ActivationRestriction>), Failure> {
    let restriction = raw
        .map(ast::ActivationRestriction::deserialize)
        .transpose()
        .map_err(|error| unsupported("restriction", error.to_string()))?;
    activation_restrictions::lower(restriction.as_ref(), player)
}

/// Lower `raw` cost terms as one activated ability's, with the account's
/// source answer installed (`references::source_fragment`).
fn sourced_costs(raw: serde_json::Value) -> Result<ActivationCost, Failure> {
    let (ability, refs) = crate::references::source_fragment(
        json!({"kind": "activated", "costs": raw, "effects": []}),
    );
    let _source = crate::references::install(&ability, &refs);
    let ast::Ability::Activated(activated) = &ability else {
        unreachable!("an activated ability");
    };
    costs::lower(&activated.costs)
}

/// Read the `raw` trigger as one triggered ability's, with the account's
/// source answer installed (`references::source_fragment`).
fn sourced_trigger<R>(
    raw: serde_json::Value,
    effects: serde_json::Value,
    read: impl FnOnce(&ast::Trigger, &[ast::Sentence]) -> R,
) -> R {
    let (ability, refs) = crate::references::source_fragment(
        json!({"kind": "triggered", "trigger": raw, "effects": effects}),
    );
    let _source = crate::references::install(&ability, &refs);
    let ast::Ability::Triggered(triggered) = &ability else {
        unreachable!("a triggered ability");
    };
    read(&triggered.trigger, &triggered.effects)
}

#[test]
fn cost_terms_select_one_complete_runtime_cost_and_never_drop_a_term() {
    let this = |noun: &str| json!({"cost":"sacrifice","what":{"ref":"this","noun":noun}});
    assert_eq!(
        sourced_costs(json!([{"cost":"tap-self"}])).unwrap(),
        ActivationCost(vec![CostTerm::TapSource])
    );
    assert_eq!(
        sourced_costs(
            json!([{"cost":"mana","symbols":["2"]},{"cost":"tap-self"},this("artifact")])
        )
        .unwrap(),
        ActivationCost(vec![
            CostTerm::Mana {
                cost: mana_cost("{2}").unwrap()
            },
            CostTerm::TapSource,
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Sacrifice
                }
            }
        ])
    );
    // CR 701.21a: the printed source is an exact object in either type.
    assert_eq!(
        sourced_costs(json!([this("creature")])).unwrap(),
        ActivationCost(vec![CostTerm::Object {
            cost: ObjectCost::Source {
                action: ChosenCostAction::Sacrifice
            }
        }])
    );
    assert_eq!(
        sourced_costs(json!([this("enchantment")])).unwrap(),
        ActivationCost(vec![CostTerm::Object {
            cost: ObjectCost::Source {
                action: ChosenCostAction::Sacrifice
            }
        }])
    );
    let another = json!({"cost":"sacrifice","what":{"ref":"filter","filter":{"types":["creature"]},
        "count":{"amount":"fixed","value":1}}});
    assert!(matches!(
        sourced_costs(json!([{"cost":"mana","symbols":["1"]},another]))
            .unwrap()
            .0
            .as_slice(),
        [
            CostTerm::Mana { .. },
            CostTerm::Object {
                cost: ObjectCost::Chosen(ChosenObjectCost {
                    count: 1,
                    action: ChosenCostAction::Sacrifice,
                    ..
                })
            }
        ]
    ));
    // Lower both subjects exactly. The activation checker separately rejects
    // combining a source sacrifice with a selected sacrifice cohort.
    assert!(matches!(
        sourced_costs(json!([this("artifact"), another]))
            .unwrap()
            .0
            .as_slice(),
        [
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Sacrifice
                }
            },
            CostTerm::Object {
                cost: ObjectCost::Chosen(ChosenObjectCost {
                    action: ChosenCostAction::Sacrifice,
                    count: 1,
                    ..
                })
            }
        ]
    ));
    // CR 602.2b: the source tap is paid with the chosen sacrifice; "another"
    // excludes the source and a count chooses several (CR 109.1, 701.21a).
    let others = json!({"cost":"sacrifice","what":{"ref":"filter",
        "filter":{"types":["artifact"],"other":true},"count":{"amount":"fixed","value":2}}});
    assert_eq!(
        sourced_costs(json!([{"cost":"tap-self"},others])).unwrap(),
        ActivationCost(vec![
            CostTerm::TapSource,
            CostTerm::Object {
                cost: ObjectCost::Chosen(ChosenObjectCost {
                    count: 2,
                    filter: Pred(vec![Atom::Type {
                        kind: CardKind::Artifact
                    }]),
                    another: true,
                    minimum_power: None,
                    action: ChosenCostAction::Sacrifice,
                })
            }
        ])
    );
    let life = json!({"cost":"pay-life","amount":{"amount":"fixed","value":1}});
    let counter = |noun: &str, kind: &str| {
        json!({"cost":"remove-counters","counter":{"type":kind},
        "count":{"amount":"fixed","value":1},"from":{"ref":"this","noun":noun}})
    };
    // CR 119.4, 122.1: life and the source's +1/+1 counters are paid with the
    // other source terms.
    assert_eq!(
        sourced_costs(
            json!([{"cost":"mana","symbols":["B"]},life.clone(),counter("creature","+1/+1")])
        )
        .unwrap(),
        ActivationCost(vec![
            CostTerm::Mana {
                cost: mana_cost("{B}").unwrap()
            },
            CostTerm::PayLife { amount: 1.into() },
            CostTerm::RemoveSourceCounters {
                cost: RemoveCounterCost {
                    kind: kir::CounterKind::PlusOnePlusOne,
                    amount: CounterCostAmount::Fixed(1.into()),
                }
            }
        ])
    );
    assert_eq!(
        sourced_costs(json!([{"cost":"tap-self"},life.clone(),this("artifact")])).unwrap(),
        ActivationCost(vec![
            CostTerm::TapSource,
            CostTerm::PayLife { amount: 1.into() },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Sacrifice
                }
            }
        ])
    );
    for unsupported in [
        json!([]),
        json!([{"cost":"tap-self"},{"cost":"tap-self"}]),
        json!([{"cost":"mana","symbols":["1"]},{"cost":"mana","symbols":["1"]}]),
        json!([{"cost":"mana","symbols":["C"]}]),
        json!([{"cost":"mana","symbols":["{1}"]}]),
        json!([another, another]),
    ] {
        assert!(sourced_costs(unsupported.clone()).is_err(), "{unsupported}");
    }
}

use crate::tests::CURRENT;

const NECTAR: &str =
    include_str!("../../../../tests/fixtures/cards/30870ee5-6ad7-48a9-983e-d3b018f2344f.json");
const HYMN: &str =
    include_str!("../../../../tests/fixtures/cards/992d9a72-d34d-47d7-96fb-37f0efb515ef.json");

fn only_verb(definition: &Definition) -> &Verb {
    let [instruction] = definition.spell.as_ref().unwrap().instructions.as_slice() else {
        panic!("one instruction");
    };
    instruction.verb().unwrap()
}

#[test]
fn printed_life_and_discard_lower() {
    let archive = accepted_manifest(CURRENT).unwrap();
    assert!(matches!(
        only_verb(&lower(archive, NECTAR).unwrap()),
        Verb::GainLife { player, amount } if player.is_you() && *amount == Amount::fixed(4)
    ));
    assert!(matches!(
        only_verb(&lower(archive, HYMN).unwrap()),
        Verb::Discard { player: PlayerExpr::Is { who: kir::Ref::Target { slot: 0 } }, amount: Some(amount), random: true, what: None }
            if *amount == Amount::fixed(2)
    ));
}

const SYPHON: &str =
    include_str!("../../../../tests/fixtures/cards/abc37d6c-6300-47b5-a679-9db5b83eb54f.json");
const VERDICT: &str =
    include_str!("../../../../tests/fixtures/cards/670b5dfb-ffdf-43ed-acc3-855006e352fc.json");

fn rejects_printed_action(raw: &str, change: impl FnOnce(&mut serde_json::Value), suffix: &str) {
    let changed = changed(raw, |row| {
        change(&mut row["faces"][0]["result"]["abilities"][0]["effects"]);
    });
    let failure = lower(accepted_manifest(CURRENT).unwrap(), &changed).unwrap_err();
    assert_eq!(failure.path, "account");
    assert_eq!(failure.reason, format!("account:printed:{suffix}"));
}

#[test]
fn printed_recipients_and_counts_belong_to_their_action() {
    let archive = accepted_manifest(CURRENT).unwrap();
    let sign =
        include_str!("../../../../tests/fixtures/cards/c6207f6a-a624-4754-88f5-dbe700c841ff.json");
    assert!(lower(archive, sign).is_ok());
    // The draw's two cards cannot prove the other action's printed 2 life.
    rejects_printed_action(
        sign,
        |effects| effects[0]["steps"][1]["amount"]["value"] = json!(3),
        "count:/effects/0/steps/1",
    );
    // The subject of "and loses" still names the announced target.
    rejects_printed_action(
        sign,
        |effects| effects[0]["steps"][1]["who"] = json!({"player": "you"}),
        "recipient:/effects/0/steps/1",
    );
    rejects_printed_action(
        SYPHON,
        |effects| effects[0]["steps"][0]["who"] = json!({"player": "each-player"}),
        "recipient:/effects/0/steps/0",
    );
    rejects_printed_action(
        SYPHON,
        |effects| effects[1]["steps"][0]["amount"]["value"] = json!(2),
        "count:/effects/1/steps/0",
    );
    // A fixed draw cannot erase the printed multiplier. The linked result
    // must also preserve the card qualification from the same clause.
    rejects_printed_action(
        SYPHON,
        |effects| {
            effects[1]["steps"][0]
                .as_object_mut()
                .unwrap()
                .remove("forEach");
        },
        "count:/effects/1/steps/0",
    );
    rejects_printed_action(
        VERDICT,
        |effects| effects[1]["steps"][0]["forEach"]["types"] = json!(["creature"]),
        "count:/effects/1/steps/0",
    );
    let collective =
        include_str!("../../../../tests/fixtures/cards/38abf769-e4ef-4b47-9c79-c8cda0b90f6c.json");
    assert!(lower(archive, collective).is_ok());
    rejects_printed_action(
        collective,
        |effects| {
            effects[0]["steps"][0]
                .as_object_mut()
                .unwrap()
                .remove("forEach");
        },
        "count:/effects/0/steps/0",
    );
    rejects_printed_action(
        sign,
        |effects| {
            effects[0]["steps"][0]["forEach"] = json!({"types": ["creature"], "control": "you"})
        },
        "count:/effects/0/steps/0",
    );
}

#[test]
fn printed_draw_mill_and_discard_prove_x_hand_and_random_operands() {
    let hymn =
        include_str!("../../../../tests/fixtures/cards/992d9a72-d34d-47d7-96fb-37f0efb515ef.json");
    let wheel =
        include_str!("../../../../tests/fixtures/cards/a8abd966-de7b-46a3-8ac7-8747ab35653a.json");
    let indignation =
        include_str!("../../../../tests/fixtures/cards/c724dd2e-c62d-4a20-a1b9-54264d0b811a.json");
    let archive = accepted_manifest(CURRENT).unwrap();
    for raw in [hymn, wheel, indignation] {
        assert!(lower(archive, raw).is_ok());
    }
    let suffix = "count:/effects/0/steps/0";
    rejects_printed_action(
        hymn,
        |effects| {
            effects[0]["steps"][0]
                .as_object_mut()
                .unwrap()
                .remove("random");
        },
        suffix,
    );
    rejects_printed_action(
        SYPHON,
        |effects| effects[0]["steps"][0]["random"] = json!(true),
        suffix,
    );
    rejects_printed_action(
        hymn,
        |effects| effects[0]["steps"][0]["what"] = json!("hand"),
        suffix,
    );
    rejects_printed_action(
        wheel,
        |effects| {
            effects[0]["steps"][0]["what"] = json!({"ref": "filter", "filter": {"cls": "card"}, "count": {"amount": "fixed", "value": 1}});
        },
        suffix,
    );
    rejects_printed_action(
        indignation,
        |effects| effects[0]["steps"][0]["amount"] = json!({"amount": "fixed", "value": 2}),
        suffix,
    );
}

const STRIP: &str =
    include_str!("../../../../tests/fixtures/cards/d21a89eb-7c5b-459a-acc7-12b20b13bf79.json");
const SEAL: &str =
    include_str!("../../../../tests/fixtures/cards/f14dbb39-c9f9-4f64-b22a-38dba28f5b1e.json");
const MARSH: &str =
    include_str!("../../../../tests/fixtures/cards/6bc8fd7e-7616-484a-ac23-04d37c93733b.json");
const DRAGON: &str =
    include_str!("../../../../tests/fixtures/cards/b0104d66-5c28-482f-838a-416aabaeaf43.json");
const PIE: &str =
    include_str!("../../../../tests/fixtures/cards/1b9ec782-0ba1-41f1-bc39-d3302494ecb3.json");
const WITNESSES: [&str; 9] = [
    include_str!("../../../../tests/fixtures/cards/236f318e-9bd1-4eb0-8b19-af015b3a74ea.json"),
    include_str!("../../../../tests/fixtures/cards/f3e8dc56-2810-474e-a6a7-9c3555f94ae9.json"),
    STRIP,
    SEAL,
    include_str!("../../../../tests/fixtures/cards/153bb46f-ee8a-4da3-aab4-ae884f6ff403.json"),
    include_str!("../../../../tests/fixtures/cards/3a9d29ce-e8e2-402f-b0c2-873f70418234.json"),
    MARSH,
    DRAGON,
    PIE,
];

pub(super) fn composed<'a>(raw: impl Into<Fixture<'a>>) -> Definition {
    let CompileResult::Lowered { definition } = compile(CURRENT, raw) else {
        panic!("composed fixture must lower");
    };
    assert!(
        definition
            .capabilities
            .contains(&Capability::ComposedAbilityV1)
    );
    *definition
}

/// Re-hash a changed archive row, keeping each line's AST equal to the aggregate.
pub(super) fn changed<'a>(
    raw: impl Into<Fixture<'a>>,
    change: impl FnOnce(&mut serde_json::Value),
) -> EditedSource {
    edit_source(raw, |row| {
        change(row);
        let result = &mut row["faces"][0]["result"];
        let abilities = result["abilities"].as_array().unwrap().clone();
        for (i, ability) in abilities.into_iter().enumerate() {
            result["lines"][i]["ability"] = ability;
        }
    })
}

#[test]
fn frozen_witnesses_lower_block_by_block_and_round_trip_executable_ir() {
    for raw in WITNESSES {
        let definition = composed(raw);
        definition.validate().unwrap();
        // Executable IR v1 round trip: the marker capability survives, and
        // the strict reader accepts exactly what the compiler emitted.
        let catalog = Catalog {
            schema_version: CURRENT_IR_VERSION,
            rules_edition: RULES_EDITION.into(),
            rules_sha256: RULES_SHA256.into(),
            definitions: vec![definition.clone()],
        };
        let json = serde_json::to_string(&catalog).unwrap();
        assert_eq!(Catalog::read(&json).unwrap().definitions, [definition]);
    }
}

/// Fixtures whose references the Rust account declines, so composition
/// still reads their archive resolution: an announced X (Kessig Wolf Run),
/// a reflexive trigger's event object (Sparktongue Dragon), a pronoun after
/// a zone move (Scavenging Ooze), and a sacrificed object's toughness
/// (Disciple of Griselbrand).
const KESSIG_WOLF_RUN: &str =
    include_str!("../../../../tests/fixtures/cards/c6911265-54ef-4c16-bcf2-1ffb24b7d426.json");
const SPARKTONGUE_DRAGON: &str =
    include_str!("../../../../tests/fixtures/cards/1817acd5-5ed0-47b8-8e56-4715a488867e.json");
const SCAVENGING_OOZE: &str =
    include_str!("../../../../tests/fixtures/cards/1ff25f67-36a7-4cfa-a2b1-2135b5b6fb67.json");

#[test]
fn composed_blocks_keep_their_printed_order_cost_and_operands() {
    // A land: one mana block and one tap-and-sacrifice activation.
    let strip = composed(STRIP);
    assert_eq!(strip.mana_abilities.len(), 1);
    let [ability] = strip.activated.as_slice() else {
        panic!("one activation")
    };
    assert!(matches!(
        ability.cost.0.as_slice(),
        [
            CostTerm::TapSource,
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Sacrifice
                }
            }
        ]
    ));
    assert!(matches!(
        ability.program.instructions.as_slice(),
        [kernel!(Destroy { what: target_object!(0), regeneration_forbidden: _ } @ 1)]
    ));
    assert_eq!(
        ability.program.targets[0].domain,
        TargetDomain::BattlefieldPermanent
    );
    // An enchantment sacrifices itself; the self noun is the card's own type.
    let seal = composed(SEAL);
    assert!(matches!(
        seal.activated[0].cost.0.as_slice(),
        [CostTerm::Object {
            cost: ObjectCost::Source {
                action: ChosenCostAction::Sacrifice
            }
        }]
    ));
    // A land's own entry replacement, entry trigger and mana ability.
    let marsh = composed(MARSH);
    assert_eq!(
        marsh.static_abilities[0].effect,
        StaticEffect::EntersTapped {
            affects: mtg_contracts::kir::Scope::Source,
            condition: None,
        }
    );
    assert_eq!(
        marsh.triggered[0].condition,
        TriggerCondition::on(EventPattern::self_enters())
    );
    assert_eq!(
        marsh.triggered[0].program.targets[0].domain,
        TargetDomain::AnyPlayer
    );
    let labels = marsh.source_labels.as_ref().unwrap();
    assert_eq!(
        (labels.statics.as_slice(), labels.triggered.as_slice()),
        (&[0][..], &[1][..])
    );
    assert_eq!(labels.mana, [2]);
    // A spell sequence stays in printed order.
    let pie = composed(PIE);
    assert_eq!(
        pie.spell.as_ref().unwrap().instructions,
        [
            Instruction::destroy_target(0, false, 0),
            Instruction::create_tokens(
                kir::Context::Spell,
                1,
                kir::TokenSpec::Predefined {
                    kind: PredefinedToken::Food
                },
                0
            )
        ]
    );
    // A creature's dies trigger on any noncreature permanent.
    let dragon = composed(DRAGON);
    assert_eq!(dragon.keywords, [KeywordAbility::Flying]);
    assert_eq!(
        dragon.triggered[0].condition,
        TriggerCondition::on(EventPattern::self_dies())
    );
}

#[test]
fn printed_text_and_ast_must_agree_on_choices_words_and_numbers() {
    let rejected =
        |raw: &EditedSource| !matches!(compile(CURRENT, raw), CompileResult::Lowered { .. });
    let reworded = |raw: &str, from: &str, to: &str| {
        changed(raw, |row| {
            let text = row["source"]["oracle_text"]
                .as_str()
                .unwrap()
                .replace(from, to);
            assert_ne!(row["source"]["oracle_text"], json!(text));
            row["source"]["oracle_text"] = json!(text);
            let line = &mut row["faces"][0]["result"]["lines"][0]["text"];
            *line = json!(line.as_str().unwrap().replace(from, to));
        })
    };
    // A printed choice the AST makes mandatory, and an AST choice not printed.
    assert!(rejected(&reworded(
        PIE,
        "Create a Food token.",
        "You may create a Food token."
    )));
    assert!(rejected(&changed(PIE, |row| {
        row["faces"][0]["result"]["abilities"][0]["effects"][1]["steps"][0]["optional"] =
            json!(true);
    })));
    // A printed limit or condition the AST does not carry.
    assert!(rejected(&reworded(
        PIE,
        "Destroy target creature.",
        "Destroy up to one target creature."
    )));
    assert!(rejected(&reworded(
        PIE,
        "Create a Food token.",
        "Create a Food token if you control a Swamp."
    )));
    // A printed number the AST does not carry.
    assert!(rejected(&reworded(
        PIE,
        "Create a Food token.",
        "Create 4 Food tokens."
    )));
    // The reflexive payment must match the cost in its own printed sentence.
    assert!(rejected(&reworded(
        SPARKTONGUE_DRAGON,
        "you may pay {2}{R}.",
        "you may pay {3}{R}."
    )));
    // An evergreen keyword in the printed keyword list but not the AST, and
    // an ability word the block does not print.
    assert!(rejected(&changed(PIE, |row| {
        row["source"]["keywords"] = json!(["Flash"])
    })));
    assert!(rejected(&changed(PIE, |row| {
        row["faces"][0]["result"]["abilities"][0]["abilityWord"] = json!("Delirium");
    })));
}

#[test]
fn changed_sources_reject_instead_of_dropping_or_guessing() {
    let rejected =
        |raw: &EditedSource| !matches!(compile(CURRENT, raw), CompileResult::Lowered { .. });
    // An unconsumed step field.
    assert!(rejected(&changed(STRIP, |row| {
        row["faces"][0]["result"]["abilities"][1]["effects"][0]["steps"][0]["unless"] = json!(true);
    })));
    // An extra cost term the runtime cannot pay atomically.
    assert!(rejected(&changed(STRIP, |row| {
        row["faces"][0]["result"]["abilities"][1]["costs"]
            .as_array_mut()
            .unwrap()
            .push(json!({"cost":"pay-life","amount":{"amount":"fixed","value":1}}));
    })));
    // A self reference naming a type the card does not have (CR 201.5).
    assert!(rejected(&changed(SEAL, |row| {
        row["faces"][0]["result"]["abilities"][0]["costs"][0]["what"]["noun"] = json!("creature");
    })));
    // An activation restriction outside the timing table.
    assert!(rejected(&changed(SEAL, |row| {
        row["faces"][0]["result"]["abilities"][0]["restriction"] =
            json!({"restriction":"timing","turn":"your"});
    })));
    // An injected clause has no printed text.
    assert!(rejected(&changed(SCAVENGING_OOZE, |row| {
        row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"]
            .as_array_mut()
            .unwrap()
            .push(json!({"effect":"draw","who":{"player":"you"},
                "amount":{"amount":"fixed","value":1}}));
    })));
    // A printed clause the AST does not carry.
    assert!(rejected(&changed(SEAL, |row| {
        let text = format!(
            "{} Draw a card.",
            row["source"]["oracle_text"].as_str().unwrap()
        );
        row["source"]["oracle_text"] = json!(text);
        row["faces"][0]["result"]["lines"][0]["text"] = json!(text);
    })));
    // A changed cost term that reference binding does not cover.
    assert!(rejected(&changed(STRIP, |row| {
        row["faces"][0]["result"]["abilities"][1]["costs"][0] =
            json!({"cost":"mana","symbols":["1"]});
    })));
    // CR 107.3, 107.3i, 107.4e-f: leading X symbols and two-color,
    // monocolored hybrid or Phyrexian symbols are announced; an X after
    // another symbol, colorless Phyrexian and hybrid Phyrexian symbols have
    // no runtime cost.
    match compile(
        CURRENT,
        &changed(PIE, |row| {
            row["source"]["mana_cost"] = json!("{X}{X}{B/G}{B/P}")
        }),
    ) {
        CompileResult::Lowered { definition, .. } => {
            assert_eq!(definition.characteristics.mana_cost_x, 2);
            assert_eq!(definition.characteristics.mana_cost.colored, vec![]);
            assert_eq!(
                definition.characteristics.hybrid_mana,
                vec![
                    ColorHybridSymbol {
                        colors: [HybridPayment::Mana(Color::B), HybridPayment::Mana(Color::G)],
                    },
                    ColorHybridSymbol {
                        colors: [HybridPayment::Mana(Color::B), HybridPayment::PayTwoLife],
                    },
                ]
            );
        }
        other => panic!("{other:?}"),
    }
    let CompileResult::Lowered { definition, .. } = compile(
        CURRENT,
        &changed(PIE, |row| row["source"]["mana_cost"] = json!("{2/B}")),
    ) else {
        panic!("monocolored hybrid lowers");
    };
    assert_eq!(
        definition.characteristics.hybrid_mana,
        [ColorHybridSymbol {
            colors: [HybridPayment::Mana(Color::B), HybridPayment::PayTwoGeneric],
        }]
    );
    assert_eq!(definition.characteristics.printed_mana_value(), 2.into());
    for cost in ["{X}{B}{X}", "{B}{X}", "{2/C}", "{3/B}", "{C/P}", "{B/G/P}"] {
        assert!(
            rejected(&changed(PIE, |row| row["source"]["mana_cost"] = json!(cost))),
            "{cost}"
        );
    }
    // An intervening condition on a table event.
    assert!(rejected(&changed(MARSH, |row| {
        row["faces"][0]["result"]["abilities"][1]["condition"] = json!({"condition":"cards-in-hand","who":{"player":"you"},
                "comparison":{"op":"eq","value":{"amount":"fixed","value":0}}});
    })));
}

#[test]
fn timing_table_lowers_printed_sorcery_speed() {
    // CR 602.5d: a sorcery-speed activation announces at main-phase timing.
    let restrict = |row: &mut serde_json::Value| {
        row["faces"][0]["result"]["abilities"][0]["restriction"] = json!({"restriction":"sorcery"});
    };
    // The restriction is one more printed sentence; without it the row's
    // text and AST disagree.
    assert!(!matches!(
        compile(CURRENT, &changed(SEAL, restrict)),
        CompileResult::Lowered { .. }
    ));
    let sorcery = changed(SEAL, |row| {
        restrict(row);
        let printed = row["source"]["oracle_text"].as_str().unwrap().to_owned();
        let text = format!("{printed} Activate only as a sorcery.");
        row["source"]["oracle_text"] = json!(text);
        row["faces"][0]["result"]["lines"][0]["text"] = json!(text);
    });
    let CompileResult::Lowered { definition } = compile(CURRENT, &sorcery) else {
        panic!("timing row must lower")
    };
    assert_eq!(
        definition.activated[0].program.timing,
        SpellTiming::MainPhase
    );
    assert_eq!(
        composed(SEAL).activated[0].program.timing,
        SpellTiming::Instant
    );
    let you = |_: &str| Ok(Some(PlayerExpr::you(kir::Context::Activated)));
    let timing = |source: Option<serde_json::Value>| read_activation_restriction(source, &you);
    assert_eq!(
        timing(Some(json!({"restriction":"sorcery"}))).unwrap(),
        (SpellTiming::MainPhase, None)
    );
    assert_eq!(timing(None).unwrap(), (SpellTiming::Instant, None));
    assert!(timing(Some(json!({"restriction":"sorcery","turn":"your"}))).is_err());
    assert_eq!(
        timing(
            Some(json!({"restriction":"all-of","restrictions":[{"restriction":"sorcery"},{"restriction":"once-each-turn"}]}))
        )
        .unwrap(),
        (
            SpellTiming::MainPhase,
            Some(ActivationRestriction {
                window: None,
                once_each_turn: true,
                times_each_turn: None,
                condition: None
            })
        )
    );
    assert_eq!(
        timing(Some(
            json!({"restriction":"timing","turn":"your","phase":"upkeep"})
        ))
        .unwrap()
        .1,
        Some(ActivationRestriction {
            window: Some(ActivationWindow::YourUpkeep),
            once_each_turn: false,
            times_each_turn: None,
            condition: None
        })
    );
    // CR 602.5: "Activate only if" lowers the typed condition; the block
    // account proves the printed sentence.
    let control = |filter: serde_json::Value| {
        json!({"restriction":"condition","condition":{"condition":"control",
            "who":{"player":"you"},
            "what":{"ref":"filter","filter":filter,"count":{"amount":"fixed","value":1}}}})
    };
    let lands = json!({"restriction":"condition","condition":{"condition":"control-count",
        "who":{"player":"you"},"of":{"types":["land"]},
        "comparison":{"op":"ge","value":{"amount":"fixed","value":5}}}});
    let (_, five) = timing(Some(lands.clone())).unwrap();
    let five = five.unwrap().condition.unwrap();
    assert_eq!(
        five,
        kir::Cond::Compare {
            left: kir::Amount::Count {
                set: kir::SetExpr::battlefield(Pred(vec![
                    Atom::Type {
                        kind: CardKind::Land
                    },
                    Atom::ControlledBy {
                        player: PlayerExpr::you(Context::Activated)
                    },
                ])),
            },
            cmp: kir::Cmp::AtLeast,
            right: kir::Amount::fixed(5),
        }
    );
    // An unread comparison, a counted zone the condition does not name, and
    // an unbound player reject.
    for (field, value) in [
        ("comparison", json!({"op":"ge","value":{"amount":"x"}})),
        ("of", json!({"types":["land"],"zone":{"zone":"graveyard"}})),
        ("of", json!({"types":["land"],"control":"you"})),
    ] {
        let mut wrong = lands.clone();
        wrong["condition"][field] = value;
        assert!(timing(Some(wrong)).is_err(), "{field}");
    }
    // The condition's player must bind to the activator.
    let opponent = |_: &str| Ok(Some(PlayerExpr::opponents(Context::Activated)));
    assert!(read_activation_restriction(Some(lands), &opponent).is_err());
    for filter in [
        json!({"types":["artifact"]}),
        json!({"subtypes":["Swamp"]}),
        json!({"anyOf":[{"subtypes":["Island"]},{"subtypes":["Mountain"]}]}),
        json!({"types":["land"],"anyOf":[{"subtypes":["Island"]},{"subtypes":["Mountain"]}]}),
        json!({"supertypes":["legendary"],"types":["creature"]}),
        json!({"types":["creature"],"withAbility":["flying"]}),
    ] {
        assert!(timing(Some(control(filter.clone()))).is_ok(), "{filter}");
    }
    // Terms the core cannot read exactly reject by name.
    for filter in [
        json!({"supertypes":["snow"],"types":["land"]}),
        json!({"anyOf":[{"subtypes":["Island"]}]}),
        json!({"anyOf":[{"subtypes":["Island"]},{"zone":{"zone":"graveyard","owner":"your"}}]}),
    ] {
        assert!(timing(Some(control(filter.clone()))).is_err(), "{filter}");
    }
    let graveyard = json!({"restriction":"all-of","restrictions":[{"restriction":"sorcery"},
        {"restriction":"condition","condition":{"condition":"count",
            "of":{"cls":"card","zone":{"zone":"graveyard","owner":"your"}},
            "comparison":{"op":"ge","value":{"amount":"fixed","value":7}}}}]});
    let (timing_kind, restriction) = timing(Some(graveyard)).unwrap();
    assert_eq!(timing_kind, SpellTiming::MainPhase);
    assert!(matches!(
        restriction.unwrap().condition.unwrap(),
        kir::Cond::Compare {
            left: kir::Amount::Count {
                set: kir::SetExpr::Matching {
                    zone: kir::ZoneExpr::Graveyard { .. },
                    ..
                }
            },
            cmp: kir::Cmp::AtLeast,
            ..
        }
    ));
}

/// CR 107.3a, 602.2b: Kessig Wolf Run's announced X compiles from a
/// current record without the retired binder's fields.
#[test]
fn records_compile_without_the_binder_fields() {
    let row: serde_json::Value = serde_json::from_str(KESSIG_WOLF_RUN).unwrap();
    for key in ["binding", "bindingSha256", "resolution", "resolutionSha256"] {
        assert!(row.get(key).is_none());
    }
    composed(KESSIG_WOLF_RUN);
}

#[test]
fn explicit_nulls_reject_under_their_field_before_any_decoder() {
    let code = |raw: &EditedSource| match compile(CURRENT, raw) {
        CompileResult::Unsupported { path, reason } => {
            crate::coverage::reason_code(&path, &reason, None)
        }
        other => panic!("{other:?}"),
    };
    const UNSUMMON: &str =
        include_str!("../../../../tests/fixtures/cards/837182db-1bf3-4a2c-bd01-1af9d9873561.json");
    for witness in [MARSH, UNSUMMON] {
        assert!(matches!(
            compile(CURRENT, witness),
            CompileResult::Lowered { .. }
        ));
    }
    // A null object member: the player mirror would drop the selection.
    let marsh = changed(MARSH, |row| {
        row["faces"][0]["result"]["abilities"][1]["effects"][0]["steps"][0]["who"]["selectionId"] =
            serde_json::Value::Null;
    });
    assert_eq!(code(&marsh), "operand:ast:null:selectionId");
    // A null array element, named by its array's field.
    let unsummon = changed(UNSUMMON, |row| {
        row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0]["what"]["filter"]["types"] =
            json!(["creature", null]);
    });
    assert_eq!(code(&unsummon), "operand:ast:null:types");
    // A null abilities list is named by its own field.
    let empty = edit_source(UNSUMMON, |row| {
        row["faces"][0]["result"]["abilities"] = serde_json::Value::Null;
    });
    assert_eq!(code(&empty), "operand:ast:null:abilities");
    // Null target-filter qualifiers reject the same way.
    for field in ["control", "other"] {
        let qualified = changed(UNSUMMON, |row| {
            row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0]["what"]["filter"]
                [field] = serde_json::Value::Null;
        });
        assert_eq!(code(&qualified), format!("operand:ast:null:{field}"));
    }
}

// Wave W5 control (CR 118.12, 608.2c-d): frozen witnesses.
const RHYSTIC_STUDY: &str =
    include_str!("../../../../tests/fixtures/cards/53236dd7-845a-444c-96d5-f41ed7325d8f.json");
const WOODEN_SPHERE: &str =
    include_str!("../../../../tests/fixtures/cards/0bd8917c-bec4-4603-bc3f-8e0c2afae56a.json");
const SOULS_ATTENDANT: &str =
    include_str!("../../../../tests/fixtures/cards/045a9d3d-c20d-427f-a77b-0bffc6f55526.json");
const TEMPORAL_MACHINATIONS: &str =
    include_str!("../../../../tests/fixtures/cards/f0adab66-c3fe-4989-b7c8-ab7bdc7f0fd1.json");

/// A newly opened control surface earns `Executes` and nothing above it.
fn executes_only(definition: &Definition) {
    let tiers = kir::definition_tiers(definition).unwrap();
    assert!(tiers.admits(kir::ExecutionTier::Executes));
    for tier in [
        kir::ExecutionTier::HeadlessQualified,
        kir::ExecutionTier::Search,
        kir::ExecutionTier::Hosting,
    ] {
        assert!(!tiers.admits(tier), "{} leaks {tier:?}", definition.name);
    }
    assert!(
        definition
            .requirements()
            .contains(&Capability::KernelControlV1)
    );
}

fn only_node(program: &SpellProgram) -> &kir::Node {
    let [Instruction::Kernel { node, .. }] = program.instructions.as_slice() else {
        panic!("one control instruction: {:?}", program.instructions);
    };
    node
}

#[test]
fn printed_may_unless_and_if_lower_to_kernel_control_nodes() {
    use kir::{Node, ResolutionCost};
    let drawn = |node: &Node| {
        matches!(node, Node::Do(Verb::Draw { player, amount })
            if player.is_you() && amount.as_fixed() == Some(&Quantity::from(1)))
    };
    // "You may draw a card unless that player pays {1}": the caster's payment
    // decides first, then the controller's choice (CR 118.12a, 608.2d).
    let study = composed(RHYSTIC_STUDY);
    let Node::UnlessPays {
        payer,
        payment: ResolutionCost::Mana { cost },
        node,
    } = only_node(&study.triggered[0].program)
    else {
        panic!("{:?}", study.triggered[0].program);
    };
    assert_eq!(*payer, PlayerExpr::event(kir::EventPlayerRole::Caster));
    assert_eq!(
        cost.fixed_cost(),
        Some(ManaCost {
            generic: 1.into(),
            colored: vec![]
        })
    );
    assert!(matches!(&**node, Node::Optional { chooser, node } if chooser.is_you() && drawn(node)));
    // "You may pay {1}. If you do, you gain 1 life."
    let sphere = composed(WOODEN_SPHERE);
    assert!(matches!(
        only_node(&sphere.triggered[0].program),
        Node::IfPays { payer, payment: ResolutionCost::Mana { cost }, node, .. }
            if payer.is_you()
                && cost.fixed_cost() == Some(ManaCost { generic: 1.into(), colored: vec![] })
                && matches!(&**node, Node::Do(Verb::GainLife { .. }))
    ));
    // "You may gain 1 life."
    let attendant = composed(SOULS_ATTENDANT);
    assert!(matches!(
        only_node(&attendant.triggered[0].program),
        Node::Optional { chooser, node }
            if chooser.is_you() && matches!(&**node, Node::Do(Verb::GainLife { .. }))
    ));
    // "Return target creature ... If you control an artifact, draw a card."
    // The condition is read on resolution (CR 608.2c); the return is plain.
    let machinations = composed(TEMPORAL_MACHINATIONS);
    let spell = machinations.spell.as_ref().unwrap();
    let [
        Instruction::Kernel { node: first, .. },
        Instruction::Kernel { node: second, .. },
    ] = spell.instructions.as_slice()
    else {
        panic!("{spell:?}");
    };
    assert!(matches!(first, Node::Do(Verb::Move { .. })));
    let Node::If {
        condition:
            kir::Cond::Exists {
                set: SetExpr::Matching { zone, filter },
            },
        then,
        otherwise: None,
    } = second
    else {
        panic!("{second:?}");
    };
    assert_eq!(*zone, kir::ZoneExpr::Battlefield);
    assert!(filter.0.contains(&kir::Atom::Type {
        kind: CardKind::Artifact
    }));
    assert!(filter.0.iter().any(|atom| matches!(atom,
        kir::Atom::ControlledBy { player } if player.is_you())));
    assert!(drawn(then));
    for definition in [&study, &sphere, &attendant, &machinations] {
        executes_only(definition);
    }
}

const JADE_AVENGER: &str =
    include_str!("../../../../tests/fixtures/cards/177248b7-f3fd-42f8-b325-2625a2bb28ff.json");
/// An AST left with only evergreen keywords under a line that still prints
/// more is rejected by the printed-keyword account.
const KEYWORD_LINE_DIFFERS: (&str, &str) = (
    "compose.printed_keywords",
    "printed keyword line differs from its keywords",
);
const THOR_ODINSON: &str =
    include_str!("../../../../tests/fixtures/cards/ec9b74d0-e4fe-4764-b628-992a62f2a1cf.json");
const HUNDRED_TALON_KAMI: &str =
    include_str!("../../../../tests/fixtures/cards/100b4440-c588-423e-93d2-23c9b595614d.json");

/// The one kernel node of a triggered program.
fn sole_node(ability: &TriggeredAbility) -> &kir::Node {
    let [Instruction::Kernel { node, .. }] = ability.program.instructions.as_slice() else {
        panic!("expected one kernel instruction: {ability:?}");
    };
    node
}

/// CR 702.108a, 702.45a, 702.46a: each printed instance lowers to its
/// defining trigger from the exact keyword and N, and a keyword the source
/// list, the printed line or the card type does not support rejects.
#[test]
fn triggered_keywords_lower_their_defining_triggers_or_reject() {
    let pump = |node: &kir::Node| match node.verb() {
        Some(kir::Verb::Continuous {
            what: kir::SetExpr::One {
                object: kir::Ref::Source,
            },
            changes,
            until: kir::Until::EndOfTurn,
        }) => match changes.as_slice() {
            [kir::Change::PowerToughness { power, toughness }] => {
                (power.clone(), toughness.clone())
            }
            other => panic!("expected a source pump: {other:?}"),
        },
        other => panic!("expected a source pump: {other:?}"),
    };
    let fixed = |n: i64| kir::Amount::fixed(n);

    let jade = lower_current(JADE_AVENGER).unwrap();
    let [bushido] = jade.triggered.as_slice() else {
        panic!("one bushido trigger");
    };
    assert_eq!(
        *bushido.condition.pattern(),
        EventPattern::AnyOf {
            first: Box::new(EventPattern::Blocks {
                blocker: kir::Pred::source()
            }),
            second: Box::new(EventPattern::BecomesBlocked {
                attacker: kir::Pred::source()
            }),
        }
    );
    assert_eq!(pump(sole_node(bushido)), (fixed(2), fixed(2)));

    // "Flying, vigilance, prowess, prowess": two evergreen keywords and two
    // separate prowess triggers (CR 702.108b).
    let thor = lower_current(THOR_ODINSON).unwrap();
    assert_eq!(
        thor.keywords,
        [KeywordAbility::Flying, KeywordAbility::Vigilance]
    );
    assert_eq!(thor.triggered.len(), 2);
    for prowess in &thor.triggered {
        assert!(matches!(
            prowess.condition.pattern(),
            EventPattern::Cast { caster, spell, targets_source: false, .. }
                if caster.is_you() && spell.0 == [kir::Atom::NotType { kind: CardKind::Creature }]
        ));
        assert_eq!(pump(sole_node(prowess)), (fixed(1), fixed(1)));
    }

    let kami = lower_current(HUNDRED_TALON_KAMI).unwrap();
    let [soulshift] = kami.triggered.as_slice() else {
        panic!("one soulshift trigger");
    };
    assert_eq!(
        *soulshift.condition.pattern(),
        EventPattern::Dies {
            object: kir::Pred::source()
        }
    );
    let [target] = soulshift.program.targets.as_slice() else {
        panic!("one soulshift target");
    };
    assert_eq!(target.domain, TargetDomain::OwnGraveyardCard);
    assert_eq!(
        target.filter.as_ref().and_then(|f| f.predicate.clone()),
        Some(kir::Pred(vec![
            kir::Atom::Subtype {
                subtype: "Spirit".into()
            },
            kir::Atom::ManaValue {
                cmp: kir::Cmp::AtMost,
                value: fixed(4),
            },
        ]))
    );
    assert!(matches!(sole_node(soulshift), kir::Node::Optional { .. }));

    // A consistently changed N lowers that N.
    let renumbered = |row: &mut serde_json::Value, from: &str, to: &str, n: serde_json::Value| {
        let text = row["source"]["oracle_text"]
            .as_str()
            .unwrap()
            .replace(from, to);
        row["source"]["oracle_text"] = text.into();
        row["faces"][0]["result"]["lines"][0]["text"] = to.into();
        row["faces"][0]["result"]["abilities"][0]["keywords"][0]["amount"] = n;
    };
    let three = lower_current(&changed(JADE_AVENGER, |row| {
        renumbered(row, "Bushido 2", "Bushido 3", json!(3))
    }))
    .unwrap();
    assert_eq!(pump(sole_node(&three.triggered[0])), (fixed(3), fixed(3)));
    // An X amount, an N the line does not print and a keyword the source
    // list does not name all reject.
    for bad in [
        changed(JADE_AVENGER, |row| {
            row["faces"][0]["result"]["abilities"][0]["keywords"][0]["amount"] = json!("x");
        }),
        changed(JADE_AVENGER, |row| {
            row["faces"][0]["result"]["abilities"][0]["keywords"][0]["amount"] = json!(3);
        }),
        changed(JADE_AVENGER, |row| {
            row["source"]["keywords"] = json!([]);
        }),
        changed(THOR_ODINSON, |row| {
            row["faces"][0]["result"]["abilities"][0]["keywords"][3] =
                json!({"keyword":"prowess","amount":1});
        }),
    ] {
        assert!(lower_current(&bad).is_err());
    }
    // An AST that drops printed instances while the Oracle line and source
    // keyword list keep them rejects instead of losing the triggers.
    for kept in [2, 3] {
        let dropped = changed(THOR_ODINSON, |row| {
            let keywords = row["faces"][0]["result"]["abilities"][0]["keywords"]
                .as_array_mut()
                .unwrap();
            keywords.truncate(kept);
        });
        // The printed-keyword account sees a line that no longer spells the
        // instances left.
        let failure = lower_current(&dropped).unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            KEYWORD_LINE_DIFFERS
        );
    }
    // Parser-accepted `and` / `, and` / trailing `.` forms must lower intact
    // and reject if prowess is dropped: the evergreen keywords left no longer
    // spell the printed line.
    let reword_line = |line: &str| {
        changed(THOR_ODINSON, |row| {
            row["source"]["oracle_text"] = json!(line);
            row["faces"][0]["result"]["lines"][0]["text"] = json!(line);
            row["faces"][0]["result"]["abilities"][0]["keywords"]
                .as_array_mut()
                .unwrap()
                .truncate(3);
        })
    };
    for line in [
        "Flying, vigilance and prowess",
        "Flying, vigilance, and prowess",
        "Flying, vigilance, prowess.",
    ] {
        let intact = reword_line(line);
        let lowered_line = lower_current(&intact).unwrap();
        assert_eq!(
            lowered_line.keywords,
            [KeywordAbility::Flying, KeywordAbility::Vigilance]
        );
        assert_eq!(lowered_line.triggered.len(), 1);
        let dropped = changed(&intact, |row| {
            row["faces"][0]["result"]["abilities"][0]["keywords"]
                .as_array_mut()
                .unwrap()
                .truncate(2);
        });
        let failure = lower_current(&dropped).unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            KEYWORD_LINE_DIFFERS
        );
    }
    // Protection clauses (any position, separator or terminal period) and
    // whitespace before separators match `parseKeywordLine` and still reject
    // when prowess is dropped.
    for line in [
        "Prowess, protection from red and from green",
        "Prowess, protection from red and from green.",
        "Prowess, protection from red, from green",
        "Prowess, protection from red, and from green",
        "Prowess and protection from red and from green",
        "Prowess; and protection from red and from green",
        "Protection from red and from green, prowess",
        "Protection from red, from green, prowess",
        "Protection from red, and from green, prowess",
    ] {
        let protection_first = line.starts_with("Protection");
        let kws = if protection_first {
            json!([
                {"keyword": "protection", "from": [{"scope": "color", "color": "red"}, {"scope": "color", "color": "green"}]},
                {"keyword": "prowess"}
            ])
        } else {
            json!([
                {"keyword": "prowess"},
                {"keyword": "protection", "from": [{"scope": "color", "color": "red"}, {"scope": "color", "color": "green"}]}
            ])
        };
        let protection_intact = changed(THOR_ODINSON, |row| {
            row["source"]["oracle_text"] = json!(line);
            row["source"]["keywords"] = json!(["Prowess", "Protection"]);
            row["faces"][0]["result"]["lines"][0]["text"] = json!(line);
            row["faces"][0]["result"]["abilities"][0]["keywords"] = kws;
        });
        let protection_lowered = lower_current(&protection_intact).unwrap();
        assert_eq!(
            protection_lowered.keywords,
            [
                KeywordAbility::ProtectionFromRed,
                KeywordAbility::ProtectionFromGreen,
            ],
            "{line}"
        );
        assert_eq!(protection_lowered.triggered.len(), 1, "{line}");
        let protection_dropped = changed(&protection_intact, |row| {
            row["faces"][0]["result"]["abilities"][0]["keywords"] = json!([
                {"keyword": "protection", "from": [{"scope": "color", "color": "red"}, {"scope": "color", "color": "green"}]}
            ]);
        });
        // The printed-keyword account sees a line that no longer spells the
        // instances left.
        let failure = lower_current(&protection_dropped).unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            KEYWORD_LINE_DIFFERS,
            "{line}"
        );
        let direct = keywords::triggered_instances_printed(
            &[line.to_owned()],
            &abilities(json!([{"kind": "keywords", "keywords": [{"keyword": "protection"}]}])),
        )
        .unwrap_err();
        assert_eq!(
            (direct.path.as_str(), direct.reason.as_str()),
            ("keyword", "keyword:triggered:printed_instances"),
            "{line}"
        );
    }
    for line in [
        "Prowess; and protection from each color.",
        "Protection from each color, prowess",
        "Prowess, protection from each color.",
    ] {
        let protection_first = line.starts_with("Protection");
        let kws = if protection_first {
            json!([
                {"keyword": "protection", "from": [{"scope": "all-colors"}]},
                {"keyword": "prowess"}
            ])
        } else {
            json!([
                {"keyword": "prowess"},
                {"keyword": "protection", "from": [{"scope": "all-colors"}]}
            ])
        };
        let all_colors_intact = changed(THOR_ODINSON, |row| {
            row["source"]["oracle_text"] = json!(line);
            row["source"]["keywords"] = json!(["Prowess", "Protection"]);
            row["faces"][0]["result"]["lines"][0]["text"] = json!(line);
            row["faces"][0]["result"]["abilities"][0]["keywords"] = kws;
        });
        let all_colors_lowered = lower_current(&all_colors_intact).unwrap();
        assert_eq!(
            all_colors_lowered.keywords,
            mtg_contracts::fixed_color_protection::KEYWORDS,
            "{line}"
        );
        assert_eq!(all_colors_lowered.triggered.len(), 1, "{line}");
        let all_colors_dropped = changed(&all_colors_intact, |row| {
            row["faces"][0]["result"]["abilities"][0]["keywords"] = json!([
                {"keyword": "protection", "from": [{"scope": "all-colors"}]}
            ]);
        });
        let failure = lower_current(&all_colors_dropped).unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            KEYWORD_LINE_DIFFERS,
            "{line}"
        );
        let direct = keywords::triggered_instances_printed(
            &[line.to_owned()],
            &abilities(json!([{"kind": "keywords", "keywords": [{"keyword": "protection"}]}])),
        )
        .unwrap_err();
        assert_eq!(
            (direct.path.as_str(), direct.reason.as_str()),
            ("keyword", "keyword:triggered:printed_instances"),
            "{line}"
        );
    }
    // Possessive forms never match `Cursor::word(...)` in the parser.
    for (line, kws, source_keywords) in [
        (
            "Prowess's",
            json!([{"keyword": "prowess"}]),
            json!(["Prowess"]),
        ),
        (
            "Prowess'",
            json!([{"keyword": "prowess"}]),
            json!(["Prowess"]),
        ),
        (
            "Prowess and's flying",
            json!([{"keyword": "prowess"}, {"keyword": "flying"}]),
            json!(["Prowess", "Flying"]),
        ),
        (
            "Prowess, protection from red's",
            json!([{"keyword": "prowess"}, {"keyword": "protection", "from": [{"scope": "color", "color": "red"}]}]),
            json!(["Prowess", "Protection"]),
        ),
        (
            "Flying, vigilance, prowess's",
            json!([{"keyword": "flying"}, {"keyword": "vigilance"}]),
            json!(["Flying", "Vigilance"]),
        ),
    ] {
        let corrupted = changed(THOR_ODINSON, |row| {
            row["source"]["oracle_text"] = json!(line);
            row["source"]["keywords"] = source_keywords.clone();
            row["faces"][0]["result"]["lines"][0]["text"] = json!(line);
            row["faces"][0]["result"]["abilities"][0]["keywords"] = kws.clone();
        });
        let failure = lower_current(&corrupted).unwrap_err();
        // Every instance here is one the printed-keyword account claims, so
        // it rejects a line that does not spell them before the keyword
        // lowerer reads it.

        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            KEYWORD_LINE_DIFFERS,
            "{line}"
        );
    }
    for line in [
        "Flying , vigilance, prowess",
        "Flying, vigilance ; and prowess",
    ] {
        let intact = reword_line(line);
        let lowered_line = lower_current(&intact).unwrap();
        assert_eq!(
            lowered_line.keywords,
            [KeywordAbility::Flying, KeywordAbility::Vigilance],
            "{line}"
        );
        assert_eq!(lowered_line.triggered.len(), 1, "{line}");
        let dropped = changed(&intact, |row| {
            row["faces"][0]["result"]["abilities"][0]["keywords"]
                .as_array_mut()
                .unwrap()
                .truncate(2);
        });
        let failure = lower_current(&dropped).unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            KEYWORD_LINE_DIFFERS,
            "{line}"
        );
    }
    // Malformed punctuation or extra trailing periods reject both intact and
    // with prowess dropped from the AST.
    for line in [
        "Flying, vigilance, and, prowess",
        "Flying, vigilance, .prowess",
        "Flying, vigilance, prowess..",
    ] {
        let malformed = reword_line(line);
        assert!(lower_current(&malformed).is_err(), "{line}");
        let dropped = changed(&malformed, |row| {
            row["faces"][0]["result"]["abilities"][0]["keywords"]
                .as_array_mut()
                .unwrap()
                .truncate(2);
        });
        assert!(
            lower_current(&dropped).is_err(),
            "{line} with dropped prowess"
        );
    }
    // Replacing a triggered-keyword line's AST block with a valid static AST
    // (or dropping prowess from non-keyword prose lines) must still reject at
    // `keyword:triggered:printed_instances`.
    for line in ["Prowess, prowess", "Prowess. Draw a card."] {
        let corrupted = changed(MARSH, |row| {
            let rest = row["source"]["oracle_text"]
                .as_str()
                .unwrap()
                .split_once('\n')
                .unwrap()
                .1
                .to_owned();
            row["source"]["oracle_text"] = json!(format!("{line}\n{rest}"));
            row["faces"][0]["result"]["lines"][0]["text"] = json!(line);
        });
        let failure = lower_current(&corrupted).unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            ("keyword", "keyword:triggered:printed_instances")
        );
    }
    for prose in [
        "Other Allies you control have menace and prowess.",
        "Create a 1/1 Bird creature token with flying and prowess.",
        "Create a 1/1 Bird creature token with flying and afterlife1.",
    ] {
        let failure = keywords::triggered_instances_printed(
            &[prose.to_owned()],
            &abilities(json!([{"kind": "keywords", "keywords": [{"keyword": "flying"}]}])),
        )
        .unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            ("keyword", "keyword:triggered:printed_instances")
        );
    }

    // "This creature" keywords need a creature card; "this permanent"
    // keywords any permanent card.
    let keyword = |raw: serde_json::Value| -> ast::KeywordInstance {
        let mut keyword = serde_json::from_value(raw).unwrap();
        keywords::admit(&mut keyword).unwrap();
        keyword
    };
    let prowess = keyword(json!({"keyword":"prowess"}));
    let afterlife = keyword(json!({"keyword":"afterlife","amount":1}));
    let soulshift = keyword(json!({"keyword":"soulshift","amount":2}));
    let holder = |kind| keywords::Holder::of(&card(kind));
    assert!(keywords::triggered(holder(CardKind::Artifact), &prowess, 0).is_err());
    assert!(keywords::triggered(holder(CardKind::Artifact), &afterlife, 0).is_ok());
    assert!(keywords::triggered(holder(CardKind::Instant), &soulshift, 0).is_err());
}

fn abilities(raw: serde_json::Value) -> Vec<ast::Ability> {
    serde_json::from_value(raw).unwrap()
}

const IGNOBLE_HIERARCH: &str =
    include_str!("../../../../tests/fixtures/cards/c8de43a3-ebd3-4000-b343-a6ffed11d34d.json");
const CATHEDRAL_OF_WAR: &str =
    include_str!("../../../../tests/fixtures/cards/5ff647e4-730a-498f-8f2c-5bd64d5a9780.json");

const HAMMER_DROPPER: &str =
    include_str!("../../../../tests/fixtures/cards/088c9fa7-65ec-48c6-90cc-9087bc9df43e.json");

/// CR 702.83a: exalted on a creature or a land lowers to "whenever a creature
/// you control attacks alone, that creature gets +1/+1 until end of turn".
/// CR 702.134a: mentor targets an attacking creature with power below its source.
#[test]
fn combat_keywords_lower_their_defining_triggers() {
    let dropper = lower_current(HAMMER_DROPPER).unwrap();
    let [mentor] = dropper.triggered.as_slice() else {
        panic!("one mentor trigger");
    };
    assert_eq!(
        *mentor.condition.pattern(),
        EventPattern::Attacks {
            attacker: kir::Pred::source(),
            defender: None,
        }
    );
    let [target] = mentor.program.targets.as_slice() else {
        panic!("one mentor target");
    };
    let filter = target.filter.as_ref().unwrap();
    assert_eq!(filter.types, [CardKind::Creature]);
    assert_eq!(
        filter.predicate,
        Some(kir::Pred(vec![kir::Atom::Attacking]))
    );
    assert!(target.requires_source_power());
    assert!(
        sole_node(mentor).verb()
            == Some(&kir::Verb::put_counters(
                kir::SetExpr::target(target.slot),
                kir::CounterKind::PlusOnePlusOne,
                kir::Amount::fixed(1),
            ))
    );
    let you = kir::Atom::ControlledBy {
        player: kir::PlayerExpr::you(kir::Context::Triggered),
    };
    let creature = kir::Atom::Type {
        kind: CardKind::Creature,
    };
    for raw in [IGNOBLE_HIERARCH, CATHEDRAL_OF_WAR] {
        let card = lower_current(raw).unwrap();
        let [exalted] = card.triggered.as_slice() else {
            panic!("one exalted trigger");
        };
        assert_eq!(
            *exalted.condition.pattern(),
            EventPattern::AttacksAlone {
                attacker: kir::Pred(vec![creature.clone(), you.clone()])
            }
        );
        assert!(matches!(
            sole_node(exalted).verb(),
            Some(kir::Verb::Continuous {
                what: kir::SetExpr::One {
                    object: kir::Ref::EventObject {
                        role: kir::EventObjectRole::Attacked
                    }
                },
                changes,
                until: kir::Until::EndOfTurn,
            }) if matches!(changes.as_slice(), [kir::Change::PowerToughness { power, toughness }]
                if *power == kir::Amount::fixed(1) && *toughness == kir::Amount::fixed(1))
        ));
    }
}

/// The lowering mirror decides no rejection: a shape the complete typed AST
/// holds and the mirror does not rejects by name at its single owner, on
/// the current cut: the account (a cast without paying, an X it does not
/// announce), the step lowerer, the trigger lowerer or the remove-counter
/// cost. CR 107.3a, 107.7, 602.1a,
/// 603.2, 606.4, 608.2c.
#[test]
fn unlowered_mirror_shapes_reject_at_their_owner() {
    let code = |archive, raw: Fixture<'_>| {
        let failure = lower(archive, raw).unwrap_err();
        crate::coverage::reason_code(&failure.path, &failure.reason, None)
    };
    let archive = accepted_manifest(CURRENT).unwrap();
    for (raw, expected) in [
        // Archangel Elspeth: "becomes an artifact in addition to its other
        // types" with no end. The end-less duration is read (CAP-30); the
        // artifact-only type addition is not.
        (
            card_fixture!("0b2481d6-97a0-4f92-b7e5-3451863fd7fb"),
            "verb:become:type_operation",
        ),
        // Counterlash: the free cast's "shares a card type with it" relation.
        (
            card_fixture!("16de96d0-a58e-42a7-9a13-45358542a246"),
            "operand:filter:characteristic_relations",
        ),
        // Sidisi, Brood Tyrant: creature cards put into your graveyard from your library.
        (
            card_fixture!("3fad7072-21e3-446e-a28f-615038c8bfea"),
            "trigger:put-into-graveyard:grouping",
        ),
        // Power Conduit: "Remove a counter from a permanent you control".
        (
            card_fixture!("2e358f7e-c282-4b92-8255-1436c99cda49"),
            "cost:source_counter_removal_of_any_counter_kind",
        ),
        // Arcbound Javelineer: "Remove X +1/+1 counters from this creature".
        (
            card_fixture!("48e3f6dd-68ab-420a-ad4d-fe7ee39486d3"),
            "account:account_binding_x_unannounced",
        ),
        // Ugin, the Spirit Dragon and Tezzeret the Seeker: [-X].
        (
            card_fixture!("eecb3047-a563-441a-9175-200421981ac3"),
            "account:account_binding_x_unannounced",
        ),
        (
            card_fixture!("4aeafdf3-7828-4114-8c74-3bd46357caec"),
            "account:account_binding_x_unannounced",
        ),
    ] {
        assert_eq!(code(archive, Fixture::Exact(raw)), expected);
    }
    // Neighbours: the mirror's own shapes of the same effects still lower
    // (Spike Feeder, Jace Beleren, Alloy Animist, Goldvein Pick,
    // Femeref Enchantress).
    let spike = card_fixture!("5b147eab-39dd-4c2a-8f59-d778037788aa");
    let jace = card_fixture!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
    let animist = card_fixture!("4acacdd2-a736-43a2-ad67-891b9bd124f8");
    for raw in [
        spike,
        jace,
        animist,
        card_fixture!("c1624d10-8838-4af8-aea1-a96c0fe6fd6b"),
        card_fixture!("8b983a46-580f-4a94-8ef3-5253e503148e"),
    ] {
        assert!(lower(archive, raw).is_ok());
    }
    // One field past the mirror on a lowered card moves it to the owner's
    // rejection, never to a lowering. (An X loyalty cost cannot be forged on
    // Jace: the printed-number evidence check rejects it first, so Ugin and
    // Tezzeret above are its witnesses.)
    let ability =
        |row: &mut serde_json::Value, block: usize, edit: &dyn Fn(&mut serde_json::Value)| {
            edit(&mut row["faces"][0]["result"]["abilities"][block]);
            row["faces"][0]["result"]["lines"][block]["ability"] =
                row["faces"][0]["result"]["abilities"][block].clone();
        };
    let variable = changed(spike, |row| {
        ability(row, 2, &|a| a["costs"][0]["count"] = json!({"amount": "x"}))
    });
    // CR 107.3: an X the card does not announce rejects at the account.
    assert_eq!(
        code(archive, (&variable).into()),
        "account:account_binding_x_unannounced"
    );
    let any_kind = changed(spike, |row| {
        ability(row, 2, &|a| a["costs"][0]["counter"] = json!("any"))
    });
    assert_eq!(
        code(archive, (&any_kind).into()),
        "cost:source_counter_removal_of_any_counter_kind"
    );
    let in_addition = changed(animist, |row| {
        ability(row, 0, &|a| {
            a["effects"][0]["steps"][0]["spec"]["inAddition"] = json!("types")
        })
    });
    // CR 205.1b: the mirror holds "in addition to its other types", so the
    // become lowerer, not the decoder, rejects it.
    assert_eq!(
        code(archive, (&in_addition).into()),
        "verb:become:type_operation"
    );
}

/// CR 109.5, 201.5, 602.1, 603.1, 608.2c, 700.2: whole cards whose
/// references are AST-local compile from the Rust account.
#[test]
fn ast_local_reference_cards_compile_without_the_binder() {
    let archive = accepted_manifest(CURRENT).unwrap();
    let attendant = card_fixture!("045a9d3d-c20d-427f-a77b-0bffc6f55526");
    for raw in [
        // Soul's Attendant: "Whenever another creature enters, you may gain 1 life."
        attendant,
        // Dawnbringer Cleric: an enters trigger choosing one of three bullets,
        // two with targets.
        card_fixture!("0146f430-da82-48d3-a576-c2b05101797f"),
        // Vampire Hounds: "Discard a creature card: This creature gets +2/+2
        // until end of turn."
        card_fixture!("0184d74b-e9aa-4b5a-8db0-b15cecbc17fb"),
    ] {
        let (definition, trace) = crate::reference_trace::traced_record(|| lower(archive, raw));
        definition.unwrap();
        assert!(trace.proved_account.is_some());
    }
    // Neighbours reject where the account declines, never reading the
    // binder. CR 110.4: "another" on an instant's trigger names no source,
    // and a field outside the account's vocabulary is not read.
    for (edit, reason) in [
        (
            &(|row: &mut serde_json::Value| {
                row["source"]["type_line"] = json!("Instant");
            }) as &dyn Fn(&mut serde_json::Value),
            "account:other:context",
        ),
        (
            &|row: &mut serde_json::Value| {
                row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0]["unvocabulary"] =
                    json!(1);
            },
            // The typed AST does not decode a field outside its shape.
            "account:face:abilities",
        ),
    ] {
        let (definition, trace) =
            crate::reference_trace::traced_record(|| lower(archive, &changed(attendant, edit)));
        let failure = definition.unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            ("account", reason)
        );
        assert!(trace.proved_account.is_none());
    }
}

/// CR 702.1a, 702.2–702.21: a vanilla card and a card printing only
/// parameterless keywords compile from the printed text.
#[test]
fn printed_keyword_cards_compile_from_text_without_the_binder() {
    let archive = accepted_manifest(CURRENT).unwrap();
    let nighthawk = card_fixture!("feb244f8-bcb1-44cf-9940-2719221a7309");
    for raw in [
        // Vampire Nighthawk: "Flying", "Deathtouch", "Lifelink".
        nighthawk,
        // Storm Crow: "Flying".
        card_fixture!("000d5588-5a4c-434e-988d-396632ade42c"),
        // Underground Sea and Swab Goblin print no ability.
        card_fixture!("4b22be3a-8ce1-47d1-b82e-6c3ccfb0548b"),
        card_fixture!("343ecf2f-0bbc-4840-8fb3-f5f61b26e76f"),
        // Akroma, Angel of Wrath: "..., haste, protection from black and from red".
        card_fixture!("107f204c-9fd3-490d-8887-be63d14fc6a4"),
        // Vodalian Zombie: "Protection from green".
        card_fixture!("58e4f299-bb32-4727-8498-a364166adc38"),
        // Jade Avenger: "Bushido 2".
        card_fixture!("177248b7-f3fd-42f8-b325-2625a2bb28ff"),
        // Niblis of Dusk: "Flying", "Prowess".
        card_fixture!("d14d41a5-6f38-43c7-b95c-b4a723002c20"),
    ] {
        let (definition, trace) = crate::reference_trace::traced_record(|| lower(archive, raw));
        definition.unwrap();
        assert!(trace.proved_account.is_some());
    }
    // A printed line that does not spell its keywords rejects; it never
    // falls back to the binder. (A line the source does not print is an
    // integrity failure first.)
    let unsourced = changed(nighthawk, |row| {
        row["faces"][0]["result"]["lines"][0]["text"] = json!("Deathtouch");
    });
    assert_eq!(lower(archive, &unsourced).unwrap_err().path, "lines");
    let reordered = changed(nighthawk, |row| {
        let text =
            row["source"]["oracle_text"]
                .as_str()
                .unwrap()
                .replacen("Flying", "Deathtouch", 1);
        row["source"]["oracle_text"] = json!(text);
        row["faces"][0]["result"]["lines"][0]["text"] = json!("Deathtouch");
    });
    let failure = lower(archive, &reordered).unwrap_err();
    assert_eq!(
        (failure.path.as_str(), failure.reason.as_str()),
        (
            "compose.printed_keywords",
            "printed keyword line differs from its keywords"
        )
    );
}

#[test]
fn printed_turn_history_keeps_each_condition_sites_admission() {
    const DRUDGE: &str =
        include_str!("../../../../tests/fixtures/cards/1c6a0d19-c7dd-4353-95ad-dfdef2d5d2d9.json");
    const ANIMATOR: &str =
        include_str!("../../../../tests/fixtures/cards/6e51a0b2-e07f-4c9d-b055-dd1dcd2e29d4.json");
    const REGENT: &str =
        include_str!("../../../../tests/fixtures/cards/bb1c6266-5e25-4a5b-b15a-faeda3ce04dc.json");
    const FORTRESS: &str =
        include_str!("../../../../tests/fixtures/cards/027dd013-baa7-4111-b3c9-f4d1414e9c45.json");
    let row: serde_json::Value = serde_json::from_str(DRUDGE).unwrap();
    let clauses =
        &row["faces"][0]["result"]["abilities"][0]["effects"][0]["condition"]["conditions"];
    let cast = clauses[0].clone();
    let activate = clauses[1].clone();
    let mut cast_anywhere = cast.clone();
    cast_anywhere.as_object_mut().unwrap().remove("from");
    let mut draw = activate.clone();
    draw["action"] = json!({"action": "draw"});
    let you = |_: &str| Ok(Some(PlayerExpr::you(kir::Context::Activated)));
    let edit = |raw, path: &str, clause: &serde_json::Value| {
        let edited = changed(raw, |row| *row.pointer_mut(path).unwrap() = clause.clone());
        lower_current(&edited).map(|_| ())
    };

    for (label, clause, resolving, shared) in [
        ("cast from a graveyard", cast, true, false),
        ("activate from a graveyard", activate, true, false),
        ("cast anywhere", cast_anywhere, false, true),
        ("draw this turn", draw, false, true),
    ] {
        let sites = [
            (
                "Resolution",
                edit(
                    DRUDGE,
                    "/faces/0/result/abilities/0/effects/0/condition",
                    &clause,
                ),
                resolving,
            ),
            (
                "Trigger",
                read_intervening(&clause, &EventPattern::self_enters()).map(|_| ()),
                shared,
            ),
            (
                "Activation",
                read_activation_restriction(
                    Some(json!({"restriction": "condition", "condition": clause})),
                    &you,
                )
                .map(|_| ()),
                shared,
            ),
            (
                "Duration",
                edit(
                    ANIMATOR,
                    "/faces/0/result/abilities/0/effects/0/steps/0/duration/condition",
                    &clause,
                ),
                false,
            ),
            (
                "Static",
                edit(
                    REGENT,
                    "/faces/0/result/abilities/1/effect/condition",
                    &clause,
                ),
                false,
            ),
            (
                "Entry",
                edit(
                    FORTRESS,
                    "/faces/0/result/abilities/0/effect/condition",
                    &clause,
                ),
                false,
            ),
        ];
        for (site, result, admits) in sites {
            let outcome = match &result {
                Ok(()) => "admit".into(),
                Err(failure) => crate::coverage::reason_code(&failure.path, &failure.reason, None),
            };
            println!("{site}\t{label}\t{outcome}");
            assert_eq!(result.is_ok(), admits, "{site}: {label}: {result:?}");
        }
    }
}

#[test]
fn resolving_life_gain_uses_the_existing_history_sum_and_retains_the_target() {
    use kir::{
        Cmp, HistoryAggregate, HistoryEvent, HistoryField, HistoryPlayer, HistoryQuery,
        HistoryWindow, Node,
    };
    let gained = |minimum: i64| {
        HistoryQuery {
            aggregate: HistoryAggregate::Sum {
                field: HistoryField::Amount {},
            },
            ..HistoryQuery::count(
                HistoryWindow::Turn,
                HistoryEvent::Life { gain: true },
                HistoryPlayer::Controller,
            )
        }
        .compare(Cmp::AtLeast, minimum.into())
    };
    for (raw, minimum, intervening) in [
        (
            card_fixture!("b1c8fddb-d686-4b4a-8aff-d79ea747801c"),
            1,
            None,
        ),
        (
            card_fixture!("d6cba688-faff-4d9f-8148-37d389fa5fb3"),
            7,
            Some(gained(1)),
        ),
    ] {
        let definition = lower_current(raw).unwrap();
        let [trigger] = definition.triggered.as_slice() else {
            panic!("expected one trigger");
        };
        assert_eq!(trigger.condition.intervening_if(), intervening.as_ref());
        let [target] = trigger.program.targets.as_slice() else {
            panic!("expected one announced target");
        };
        assert_eq!(target.slot, 0);
        let [
            Instruction::Kernel {
                node:
                    Node::If {
                        condition,
                        then,
                        otherwise: Some(otherwise),
                    },
                ..
            },
        ] = trigger.program.instructions.as_slice()
        else {
            panic!("expected the two return branches");
        };
        assert_eq!(condition, &gained(minimum));
        let Node::Do(kir::Verb::Move {
            what,
            to: kir::Destination::Battlefield { tapped: false, .. },
        }) = then.as_ref()
        else {
            panic!("expected return to the battlefield: {then:?}");
        };
        assert_eq!(what, &SetExpr::target(0));
        assert_eq!(
            otherwise.as_ref(),
            &Node::Do(kir::Verb::Move {
                what: SetExpr::target(0),
                to: kir::Destination::OwnerHand,
            })
        );
    }
}

#[test]
fn delayed_registration_and_tokens_share_the_typed_effect_path() {
    let token = json!({
        "effect": "create-token", "count": {"amount": "fixed", "value": 2},
        "token": {"predefined": "Treasure"}
    });
    let delayed = json!({
        "effect": "create-delayed-trigger",
        "trigger": {"trigger": "phase-in-turn", "phase": "upkeep", "turn": {"turn": "next"}},
        "occurrence": "next", "nextOnly": true, "targets": "enclosing-ability",
        "effects": [{"steps": [{
            "effect": "draw", "who": {"player": "you"}, "amount": {"amount": "fixed", "value": 1}
        }]}]
    });
    let lower = |token: &serde_json::Value, delayed: &serde_json::Value| {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        let sentence = ast::Sentence::deserialize(json!({"steps": [token, delayed]})).unwrap();
        direct_sentence(&sentence)?;
        append_effects(
            &mut program,
            std::slice::from_ref(&sentence),
            3,
            &mut BTreeMap::new(),
            Context::Spell,
            Scope::default(),
            &crate::compose::vars::VarIds::default(),
        )?;
        Ok::<_, Failure>(program.instructions)
    };
    let instructions = lower(&token, &delayed).unwrap();
    let [
        create,
        Instruction::Kernel {
            node:
                kir::Node::Delayed {
                    event,
                    capture_from,
                    capture_event_object: None,
                    program,
                },
            source_block,
        },
    ] = instructions.as_slice()
    else {
        panic!("expected creation followed by delayed registration: {instructions:?}");
    };
    assert_eq!(
        *create,
        Instruction::create_tokens(
            Context::Spell,
            2,
            kir::TokenSpec::Predefined {
                kind: PredefinedToken::Treasure
            },
            3,
        )
    );
    assert_eq!(
        *event,
        kir::DelayedEvent::step(
            mtg_contracts::BeginningStep::Upkeep,
            kir::PlayerExpr::EachPlayer,
            true
        )
    );
    assert_eq!(*capture_from, None);
    assert_eq!(*source_block, 3);
    assert!(
        matches!(program.instructions.as_slice(), [Instruction::Kernel {
        node: kir::Node::Do(kir::Verb::Draw { player, amount }),
        source_block: 3,
    }] if *player == PlayerExpr::you(Context::Triggered) && amount.as_fixed() == Some(&1.into()))
    );

    let mut repeating = delayed.clone();
    repeating["occurrence"] = json!("each");
    let mut no_next = delayed.clone();
    no_next.as_object_mut().unwrap().remove("nextOnly");
    let mut qualified = delayed.clone();
    qualified["trigger"]["turn"]["whose"] = json!({"player": "you"});
    let mut targeted = delayed.clone();
    targeted["triggerTargets"] = json!("enclosing-ability");
    let mut unproved_return = delayed;
    unproved_return["trigger"] =
        json!({"trigger": "phase", "phase": "end-step", "whose": "each-player"});
    unproved_return["effects"][0]["steps"][0] = json!({
        "effect": "move-zone", "what": {"ref": "that", "filter": {"cls": "card"}},
        "to": {"zone": "battlefield"}, "controller": "owner"
    });
    for (bad, field) in [
        (repeating, "occurrence"),
        (no_next, "nextOnly"),
        (qualified, "trigger"),
        (targeted, "triggerTargets"),
        (unproved_return, "unproved_capture"),
    ] {
        let failure = lower(&token, &bad).unwrap_err();
        assert_eq!(failure.path, "effects.steps");
        assert_eq!(
            failure.reason,
            format!("verb:create-delayed-trigger:{field}")
        );
    }
}

#[test]
fn graveyard_shuffle_requires_the_announced_players_whole_zone() {
    const RAW: &str =
        include_str!("../../../../tests/fixtures/cards/296c4d2b-e41c-416b-807e-5b4db638ec57.json");
    let (resolution, typed) = accounted(RAW, 0, None).unwrap();
    let _references = crate::references::install(&typed, resolution.block_refs(0).unwrap());
    let ast::Ability::Spell(spell) = &typed else {
        panic!("spell block");
    };
    let raw: serde_json::Value = serde_json::from_str(RAW).unwrap();
    let effects = raw["faces"][0]["result"]["abilities"][0]["effects"]
        .as_array()
        .unwrap();
    let lower = |change: Option<(&str, serde_json::Value)>, announced: Option<&str>| {
        let mut copy = effects.clone();
        if let Some((path, replacement)) = change {
            *copy[0]["steps"][0].pointer_mut(path).unwrap() = replacement;
        }
        let copy = copy
            .iter()
            .map(ast::Sentence::deserialize)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let copied = crate::references::copied_sentences(&spell.effects, copy);
        let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
        let mut slots = BTreeMap::new();
        if let Some(selection) = announced {
            crate::operands::bind_target(
                &mut program,
                &mut slots,
                selection,
                TargetDomain::AnyPlayer,
            )?;
        }
        append_effects(
            &mut program,
            &copied,
            0,
            &mut slots,
            Context::Spell,
            Scope::default(),
            &crate::compose::vars::VarIds::default(),
        )?;
        Ok::<_, Failure>(program)
    };
    let program = lower(None, None).unwrap();
    assert_eq!(program.targets.len(), 1);
    assert_eq!(program.targets[0].domain, TargetDomain::AnyPlayer);
    assert_eq!(
        program.instructions,
        [Instruction::act(
            kir::Verb::Move {
                what: kir::SetExpr::Matching {
                    zone: kir::ZoneExpr::Graveyard {
                        of: PlayerExpr::target(0),
                    },
                    filter: kir::Pred::default(),
                },
                to: kir::Destination::OwnerLibraryShuffled,
            },
            0,
        )]
    );
    let reject = |change, announced| {
        assert_eq!(
            lower(Some(change), announced).unwrap_err().reason,
            "verb:shuffle-into-library:object_or_owner"
        );
    };
    // The graveyard's recorded owner is the earlier, already bound slot.
    reject(("/who/selectionId", json!("another:0")), Some("line:0:0"));
    reject(("/what/0/owner", json!({"player": "that-player"})), None);
    reject(("/library/owner", json!("your")), None);
    reject(("/who", json!({"player": "each-player"})), None);
    reject(
        (
            "/what",
            json!([
                {"ref": "zone-cards", "zone": "graveyard", "owner": {"player": "they"}},
                {"ref": "zone-cards", "zone": "hand", "owner": {"player": "they"}}
            ]),
        ),
        None,
    );
    reject(
        (
            "/what/0",
            json!({
                "ref": "target",
                "filter": {"cls": "card", "zone": {"zone": "graveyard", "owner": "their"}},
                "count": {"amount": "fixed", "value": 3},
                "upTo": true,
                "selectionId": "line:0:6"
            }),
        ),
        None,
    );
}

#[test]
fn typed_reflexive_bodies_bind_payment_source_and_child_target() {
    let crackshot =
        include_str!("../../../../tests/fixtures/cards/b1ce2971-fffa-40b3-9bfd-29afdb929e74.json");
    for (raw, cost, target) in [
        (SPARKTONGUE_DRAGON, "{2}{R}", TargetDomain::AnyDamageTarget),
        (crackshot, "{2}{W}", TargetDomain::BattlefieldPermanent),
    ] {
        let definition = match compile(CURRENT, raw) {
            CompileResult::Lowered { definition } => definition,
            other => panic!("{cost}: {other:?}"),
        };
        // CR 603.12, 118.12: "When you do" is the optional payment's body.
        let paid = definition.triggered.iter().find_map(|trigger| {
            match trigger.program.instructions.last() {
                Some(Instruction::Kernel {
                    node:
                        kir::Node::IfPays {
                            payer,
                            payment,
                            required: false,
                            node,
                        },
                    ..
                }) => Some((payer, payment, node)),
                _ => None,
            }
        });
        let Some((payer, payment, node)) = paid else {
            panic!(
                "frozen payment and reflexive body: {:?}",
                definition.triggered
            );
        };
        assert_eq!(*payer, PlayerExpr::you(Context::Triggered));
        assert_eq!(
            *payment,
            kir::ResolutionCost::mana(mana_cost(cost).unwrap())
        );
        let kir::Node::Reflexive {
            when: kir::ReflexiveWhen::Paid,
            program,
        } = node.as_ref()
        else {
            panic!("a separate one-shot ability: {node:?}");
        };
        assert_eq!(program.targets.len(), 1);
        assert_eq!(program.targets[0].domain, target);
        if target == TargetDomain::BattlefieldPermanent {
            assert!(
                program.targets[0]
                    .filter
                    .as_ref()
                    .is_some_and(PermanentFilter::requires_creature)
            );
        }
        match &program.instructions[..] {
            // CR 603.7e: "it" is the reflexive ability's source.
            [
                Instruction::Kernel {
                    node:
                        kir::Node::Do(kir::Verb::Damage {
                            source: kir::Ref::Source,
                            ..
                        }),
                    ..
                },
            ] if target == TargetDomain::AnyDamageTarget => (),
            [
                Instruction::Kernel {
                    node: kir::Node::Do(kir::Verb::Tap { .. }),
                    ..
                },
            ] if target == TargetDomain::BattlefieldPermanent => (),
            instructions => panic!("unexpected reflexive body: {instructions:?}"),
        }
        // CR 603.7d: a spell's reflexive source is the spell, which core's
        // resolution triggers do not prove; it rejects by name.
        let row: serde_json::Value = serde_json::from_str(raw).unwrap();
        let triggered = row["faces"][0]["result"]["abilities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|ability| ability["kind"] == "triggered")
            .unwrap();
        let ast::Effect::CreateReflexiveTrigger(trigger) =
            serde_json::from_value(triggered["effects"][1]["steps"][0].clone()).unwrap()
        else {
            panic!("the printed reflexive step");
        };
        assert!(matches!(
            resolution_triggers::reflexive_actor(&trigger, Context::Spell),
            Err(failure) if failure.unsupported
                && failure.reason == "verb:create-reflexive-trigger:spell_source"
        ));
        // A reflexive trigger no payment reads is a result read (slice 4).
        let unread = changed(raw, |row| {
            let triggered = row["faces"][0]["result"]["abilities"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|ability| ability["kind"] == "triggered")
                .unwrap();
            triggered["effects"][1]["steps"][0]["event"]["performed"] = json!(false);
        });
        let result = compile(CURRENT, &unread);
        assert!(
            matches!(&result, CompileResult::Unsupported { reason, .. }
                if reason == "verb:create-reflexive-trigger:preceding_action"),
            "{result:?}"
        );
    }
    // Use an edited source to check that composition rejects before
    // the typed reflexive lowerer can read a null as an absent modifier.
    let with_null = changed(SPARKTONGUE_DRAGON, |row| {
        let triggered = row["faces"][0]["result"]["abilities"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|ability| ability["kind"] == "triggered")
            .unwrap();
        triggered["effects"][0]["steps"][0]["times"] = json!(null);
    });
    let result = compile(CURRENT, &with_null);
    assert!(
        matches!(&result, CompileResult::Unsupported { path, reason }
            if path == "operand" && reason == "operand:ast:null:times"),
        "{result:?}"
    );
}

/// The single trigger dispatch (`events::pattern` and `events::intervening`)
/// over whole frozen cards, with synthetic negative neighbours. Event
/// subjects (CR 603.2, 700.4, 700.7, 201.5, 301.5, 303.4), tier precedence (the
/// typed-field gate before the source row), intervening-if (CR 603.4) and the
/// located rejection codes are each pinned by two unrelated cards.
#[test]
fn trigger_dispatch_pins_subjects_precedence_intervening_and_rejections() {
    fn condition<'a>(raw: impl Into<Fixture<'a>>) -> TriggerCondition {
        let definition = lower_current(raw).unwrap_or_else(|failure| panic!("{failure:?}"));
        definition.triggered[0].condition.clone()
    }
    fn event<'a>(raw: impl Into<Fixture<'a>>) -> String {
        format!("{:?}", condition(raw))
    }
    fn failure<'a>(raw: impl Into<Fixture<'a>>) -> (String, String) {
        let failure = lower_current(raw).unwrap_err();
        (failure.path, failure.reason)
    }
    let plain = |pattern: &str| {
        format!(
            "Event {{ pattern: {pattern}, intervening_if: None, match_if: None, once_each_turn: false, your_turn: false }}"
        )
    };
    let casts = |cmp, value| {
        kir::HistoryQuery::casts(
            kir::HistoryWindow::Turn,
            kir::HistoryPlayer::Controller,
            kir::HistoryCast::default(),
        )
        .compare(cmp, value)
    };
    let departure = kir::HistoryQuery::count(
        kir::HistoryWindow::Turn,
        kir::HistoryEvent::Move {
            from: kir::HistoryZone::Battlefield,
            to: kir::HistoryZone::Any,
            object: kir::Pred::default(),
        },
        kir::HistoryPlayer::Controller,
    )
    .compare(kir::Cmp::AtLeast, 1.into());
    let source = "Pred([Is { object: Source }])";
    let controller = "Is { who: Controller { role: AbilityController } }";
    let opponents = format!("{:?}", PlayerExpr::opponents(Context::Triggered));
    let cases = [
        // "this creature" and "this land" are the source itself (CR 700.7).
        (card_fixture!("002a9cea-8cf7-48ba-83eb-e1c87a7024e5"), plain(&format!("Enters {{ object: {source} }}"))),
        (card_fixture!("00ef1c55-dea1-4564-bd57-66de86cba4df"), plain(&format!("Enters {{ object: {source} }}"))),
        // "When Keiga dies" and "When this creature dies" (CR 201.5, 700.4).
        (card_fixture!("521b1598-58c6-47a0-a7b3-021d70bf2b05"), plain(&format!("Dies {{ object: {source} }}"))),
        (card_fixture!("cf0936ea-2741-43a4-ad6a-a1258b54945b"), plain(&format!("Dies {{ object: {source} }}"))),
        // Skullclamp and Bequeathal: the equipped and enchanted creature (CR 301.5, 303.4).
        (card_fixture!("65986c1b-8e51-4604-b685-d82fa7d1263a"), plain("Dies { object: Pred([Is { object: AttachedTo }, Type { kind: Creature }]) }")),
        (card_fixture!("2a9054ce-7276-4030-901a-cf6aa18f2b62"), plain("Dies { object: Pred([Is { object: AttachedTo }, Type { kind: Creature }]) }")),
        // "another creature" and "another Elf" exclude this source.
        (card_fixture!("045a9d3d-c20d-427f-a77b-0bffc6f55526"), plain("Enters { object: Pred([Type { kind: Creature }, IsNot { object: Source }]) }")),
        (card_fixture!("4163aa30-7e3d-424f-b003-f4a300f0071e"), plain("Enters { object: Pred([Subtype { subtype: \"Elf\" }, IsNot { object: Source }]) }")),
        // Gristle Grinner's "a creature" includes the source; Morbid Opportunist
        // keeps its once-each-turn limit on the general row.
        (card_fixture!("419f4648-2ace-4bd4-9ae4-8d456688c089"), plain("Dies { object: Pred([Type { kind: Creature }]) }")),
        (
            card_fixture!("322f44f0-e6da-4ee0-b474-e7d5e9a461c5"),
            "Event { pattern: Dies { object: Pred([Type { kind: Creature }, IsNot { object: Source }]) }, intervening_if: None, match_if: None, once_each_turn: true, your_turn: false }".into(),
        ),
        // Player subjects.
        (card_fixture!("2876e74f-a242-4995-9702-0b737a1ab67a"), plain(&format!("Draws {{ player: {controller} }}"))),
        (card_fixture!("95e94dea-5ac0-4d6f-adec-ca147aee861f"), plain(&format!("GainsLife {{ player: {controller} }}"))),
        // Targeting by an opponent's spell or ability, and by your spell.
        (card_fixture!("2b761ce6-4fb1-4f22-b51c-d9f25f62b39a"), plain(&format!("BecomesTarget {{ object: {source}, by: {opponents}, kind: SpellOrAbility }}"))),
        (card_fixture!("a9530416-d5fb-4ddd-ae6f-0eefb9f276c5"), plain(&format!("BecomesTarget {{ object: {source}, by: {controller}, kind: Spell }}"))),
        // Intervening-if (CR 603.4): control, turn history, source status, negated cast count.
        (
            card_fixture!("60e3ccf2-63f5-4435-a752-1d82fefb55d7"),
            format!("Event {{ pattern: Enters {{ object: {source} }}, intervening_if: Some(Exists {{ set: Matching {{ zone: Battlefield, filter: Pred([Type {{ kind: Enchantment }}, ControlledBy {{ player: {controller} }}]) }} }}), match_if: None, once_each_turn: false, your_turn: false }}"),
        ),
        (
            card_fixture!("009a399b-c78e-475b-8bc3-7db2afc9d676"),
            format!("Event {{ pattern: Enters {{ object: {source} }}, intervening_if: Some({departure:?}), match_if: None, once_each_turn: false, your_turn: false }}"),
        ),
        (
            card_fixture!("d26b27db-a567-4631-b4b6-7294222fbdd1"),
            "Event { pattern: StepBegins { step: Draw, active: EachPlayer }, intervening_if: Some(Satisfies { object: Source, filter: Pred([Untapped]) }), match_if: None, once_each_turn: false, your_turn: false }".into(),
        ),
        (
            card_fixture!("4d67357c-5939-45c8-a656-aaf76728a5a6"),
            format!("Event {{ pattern: StepBegins {{ step: End, active: {controller} }}, intervening_if: Some({:?}), match_if: None, once_each_turn: false, your_turn: false }}", casts(kir::Cmp::Exactly, 0.into())),
        ),
        // "this creature or another creature [you control] dies" is one death
        // matched by either alternative, the source by identity (CR 603.2c, 700.7).
        (card_fixture!("76b003e0-15af-4f22-bdf2-1ade5430964a"), plain(&format!("Dies {{ object: Pred([AnyOf {{ alternatives: [{source}, Pred([Type {{ kind: Creature }}, ControlledBy {{ player: {controller} }}, IsNot {{ object: Source }}])] }}]) }}"))),
        (card_fixture!("4cdbc466-42fc-471f-beab-397caec18101"), plain(&format!("Dies {{ object: Pred([AnyOf {{ alternatives: [{source}, Pred([Type {{ kind: Creature }}, ControlledBy {{ player: {controller} }}, IsNot {{ object: Source }}])] }}]) }}"))),
        (card_fixture!("3739b179-bc81-4737-8376-66a57e16b942"), plain(&format!("Dies {{ object: Pred([AnyOf {{ alternatives: [{source}, Pred([Type {{ kind: Creature }}, IsNot {{ object: Source }}])] }}]) }}"))),
        (card_fixture!("d61fb9e8-d05a-481a-a90f-5def300c9abb"), plain(&format!("Dies {{ object: Pred([AnyOf {{ alternatives: [{source}, Pred([Type {{ kind: Creature }}, IsNot {{ object: Source }}])] }}]) }}"))),
    ];
    for (raw, expected) in &cases {
        assert_eq!(event(raw), *expected);
    }
    // The source rows are the shared self patterns the capabilities read.
    assert_eq!(
        *condition(cases[0].0).pattern(),
        EventPattern::self_enters()
    );
    assert_eq!(
        *condition(cases[1].0).pattern(),
        EventPattern::self_enters()
    );
    assert_eq!(*condition(cases[2].0).pattern(), EventPattern::self_dies());
    assert_eq!(*condition(cases[3].0).pattern(), EventPattern::self_dies());

    // Exalted Angel observes all simultaneous damage from its own appearance.
    assert_eq!(
        *condition(card_fixture!("2f6e9ab8-6951-4c5f-bcde-0e96e0fe87f2")).pattern(),
        EventPattern::Grouped {
            pattern: Box::new(EventPattern::DealsDamage {
                source: kir::Pred::source(),
                combat: false,
                recipient: None,
                permanent_recipient: None,
            }),
            by: kir::EventGroupBy::Source,
        }
    );
    // A first-time-each-turn target trigger still has a located rejection.
    let trapper = card_fixture!("5b0a4530-6e19-41a2-9ea6-e4c8cf85b6c4");
    assert_eq!(
        failure(trapper),
        (
            "compose.block".into(),
            "trigger:occurrence:becomes_target".into()
        )
    );

    // Synthetic negative neighbours, one field away from a witness.
    let ability = |raw: &str, i: usize, change: fn(&mut serde_json::Value)| {
        changed(raw, |row| {
            change(&mut row["faces"][0]["result"]["abilities"][i])
        })
    };
    let (mummy, aura, attendant, crawler, mine, elder, ambusher) = (
        cases[0].0,
        cases[3].0,
        cases[6].0,
        cases[10].0,
        cases[16].0,
        cases[14].0,
        cases[17].0,
    );
    // Precedence: an unreviewed field rejects before the source row can match.
    assert_eq!(
        failure(&ability(mummy, 0, |a| a["trigger"]["from"] =
            json!({"zone": "graveyard"}))),
        ("abilities.trigger".into(), "trigger:enters:from".into())
    );
    // Subjects: a creature card's "this artifact" names no object it can be
    // (CR 201.5, 700.7); the account rejects the noun.
    assert_eq!(
        failure(&ability(aura, 1, |a| a["trigger"]["what"]["noun"] =
            json!("artifact"))),
        ("account".into(), "account:ref:source-noun".into())
    );
    // Nor is an Equipment's "this Vehicle" (CR 301.5, 301.7).
    let spear = card_fixture!("2202faf1-5638-46bf-8bf4-91870b669717");
    assert_eq!(
        failure(&ability(spear, 1, |a| a["costs"][1]["what"]["noun"] =
            json!("vehicle"))),
        ("account".into(), "account:ref:source-noun".into())
    );
    // Without "another", the source is one of the entering creatures.
    assert_eq!(
        event(&ability(attendant, 0, |a| {
            a["trigger"]["what"]["filter"]
                .as_object_mut()
                .unwrap()
                .remove("other");
        })),
        plain("Enters { object: Pred([Type { kind: Creature }]) }")
    );
    assert_eq!(
        event(&ability(crawler, 1, |a| a["trigger"]["who"] =
            json!({"player": "an-opponent"}))),
        plain(&format!(
            "Draws {{ player: {:?} }}",
            PlayerExpr::opponents(Context::Triggered)
        ))
    );
    // Without its first-time limit the target trigger lowers.
    assert_eq!(
        event(&ability(trapper, 1, |a| {
            a["trigger"].as_object_mut().unwrap().remove("occurrence");
        })),
        plain(&format!(
            "BecomesTarget {{ object: {source}, by: {controller}, kind: SpellOrAbility }}"
        ))
    );
    // "this creature or a creature you control dies" overlaps at the source
    // and still triggers once per death (CR 603.2c); a nontoken qualifier
    // stays on the other alternative.
    let cutthroat = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/cards/76b003e0-15af-4f22-bdf2-1ade5430964a.json"
    ));
    assert_eq!(
        event(&ability(cutthroat, 0, |a| {
            a["trigger"]["events"][1]["what"]["filter"]
                .as_object_mut()
                .unwrap()
                .remove("other");
        })),
        plain(&format!(
            "Dies {{ object: Pred([AnyOf {{ alternatives: [{source}, Pred([Type {{ kind: Creature }}, ControlledBy {{ player: {controller} }}])] }}]) }}"
        ))
    );
    assert_eq!(
        event(&ability(
            cutthroat,
            0,
            |a| a["trigger"]["events"][1]["what"]["filter"]["nonToken"] = json!(true)
        )),
        plain(&format!(
            "Dies {{ object: Pred([AnyOf {{ alternatives: [{source}, Pred([Type {{ kind: Creature }}, ControlledBy {{ player: {controller} }}, NotToken, IsNot {{ object: Source }}])] }}]) }}"
        ))
    );
    // Intervening-if: the neighbouring statuses, counts and polarity.
    assert_eq!(
        event(&ability(mine, 0, |a| a["condition"]["status"] = json!("tapped"))),
        "Event { pattern: StepBegins { step: Draw, active: EachPlayer }, intervening_if: Some(Satisfies { object: Source, filter: Pred([Tapped]) }), match_if: None, once_each_turn: false, your_turn: false }"
    );
    assert_eq!(
        event(&ability(ambusher, 2, |a| a["condition"] =
            a["condition"]["of"].clone())),
        format!(
            "Event {{ pattern: StepBegins {{ step: End, active: {controller} }}, intervening_if: Some({:?}), match_if: None, once_each_turn: false, your_turn: false }}",
            casts(kir::Cmp::AtLeast, 1.into())
        )
    );
    assert_eq!(
        failure(&ability(mine, 0, |a| a["condition"]["status"] = json!("flipped"))),
        ("abilities.condition".into(), "intervening_if:status".into())
    );
    assert_eq!(
        failure(&ability(
            elder,
            0,
            |a| a["condition"]["what"]["count"]["value"] = json!(2)
        )),
        (
            "abilities.condition".into(),
            "intervening_if:control".into()
        )
    );
}

/// The block account proves every printed symbol against the AST field its
/// clause owns (CR 107.4, 107.5, 107.14, 614.6): mana costs with hybrid,
/// Phyrexian and announced `{X}`, `{T}`, a mana ability's output and a
/// counted "six {G}", `{E}`, quoted abilities, a "where X is" cost
/// reduction and an "… instead" replacement, on whole frozen cards; synthetic neighbours one symbol away reject at the account.
#[test]
fn printed_symbols_prove_against_their_clause_fields() {
    let archive = accepted_manifest(CURRENT).unwrap();
    let fetid = card_fixture!("42bf259d-4bb9-49c3-b4ec-223dca62f4d6");
    let castle = card_fixture!("de75e5dd-8a52-406c-b55c-96d686885500");
    let tune = card_fixture!("4262a726-d1da-4bdc-ab14-73212aa83f9c");
    let leafkin = card_fixture!("55eb9310-f24b-410b-850b-a7d0d5117946");
    let lantern = card_fixture!("539f5396-d99a-417d-a84c-dff7930b5900");
    let dragon = card_fixture!("dc2d67bb-29b3-43d7-8ebf-2100c5287bbf");
    let wolf_run = card_fixture!("c6911265-54ef-4c16-bcf2-1ffb24b7d426");
    for raw in [
        fetid,
        // Flooded Grove: a second hybrid filter land.
        card_fixture!("dc974eb4-72b9-4213-887b-8ee684b93420"),
        castle,
        tune,
        // Live Fast: "… and get {E}{E}."
        card_fixture!("04d02394-e17f-43cd-932f-f58e8cc56629"),
        leafkin,
        // River of Tears: "Add {U}. If …, add {B} instead."
        card_fixture!("8a83d284-75a0-4901-b7d9-c4b7586ee327"),
        lantern,
        // Gemhide Sliver: All Slivers have "{T}: Add one mana of any color."
        card_fixture!("2c09ca09-8e62-4fe3-9b3d-61573dd2ffbc"),
        dragon,
        // Insatiable Souleater: {G/P}.
        card_fixture!("f81c0ddc-cd3c-42c0-a7d9-0057b69a5df1"),
        wolf_run,
        // Silklash Spider: {X}{G}{G}.
        card_fixture!("2d0c73da-ed8c-44fc-abd9-7c344b1f890d"),
        // Ghalta and The Great Henge: "costs {X} less …, where X is".
        card_fixture!("b0b6be0c-41cf-4757-9f0e-87227b6ba6b3"),
        card_fixture!("78427103-9543-41fb-b6d4-72963fe87275"),
    ] {
        lower(archive, raw).unwrap();
    }
    let rejects = |raw: &str, block: usize, change: fn(&mut serde_json::Value), reason: &str| {
        let raw = changed(raw, |row| {
            change(&mut row["faces"][0]["result"]["abilities"][block])
        });
        let failure = lower(archive, &raw).unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            ("account", reason)
        );
    };
    let unread = "account:symbols:unread";
    let unprinted = "account:symbols:unprinted";
    // A hybrid, Phyrexian or colored cost symbol the text does not print.
    rejects(
        fetid,
        1,
        |a| a["costs"][0]["symbols"] = json!(["W/U"]),
        unread,
    );
    rejects(
        dragon,
        1,
        |a| a["costs"][0]["symbols"] = json!(["R"]),
        unread,
    );
    rejects(
        wolf_run,
        1,
        |a| a["costs"][0]["symbols"] = json!(["X", "R", "R"]),
        unread,
    );
    // A printed {T} with no tap cost, and an X the text prints once.
    rejects(
        wolf_run,
        1,
        |a| {
            a["costs"].as_array_mut().unwrap().pop();
        },
        unread,
    );
    rejects(
        wolf_run,
        1,
        |a| a["costs"][0]["symbols"] = json!(["X", "X", "R", "G"]),
        unprinted,
    );
    // A mana ability's output: one option, and the count a word prints.
    rejects(
        fetid,
        1,
        |a| a["effects"][0]["steps"][0]["mana"]["options"][1]["symbols"] = json!(["W", "U"]),
        unread,
    );
    rejects(
        castle,
        2,
        |a| a["effects"][0]["steps"][0]["mana"]["symbols"] = json!(["G", "G", "G", "G", "G"]),
        unread,
    );
    // Clause by clause: the same block total with one {G} moved into the cost.
    rejects(
        castle,
        2,
        |a| {
            a["costs"][0]["symbols"] = json!(["2", "G", "G", "G"]);
            a["effects"][0]["steps"][0]["mana"]["symbols"] = json!(["G", "G", "G", "G", "G"]);
        },
        unprinted,
    );
    // Energy: a count the text does not print, and an unfixed count.
    rejects(
        tune,
        0,
        |a| a["effects"][1]["steps"][0]["count"]["value"] = json!(3),
        unprinted,
    );
    rejects(
        tune,
        0,
        |a| {
            a["effects"][1]["steps"][0]["count"] = json!({
                "amount": "attribute-extremum", "extremum": "maximum", "attribute": "power",
                "among": {"types": ["creature"], "control": "you"},
            })
        },
        "account:symbols:energy-count",
    );
    // The "… instead" sentence prints the replacement, not the original.
    rejects(
        leafkin,
        0,
        |a| a["effects"][0]["steps"][0]["instead"][0]["mana"]["symbols"] = json!(["G"]),
        unread,
    );
    rejects(
        leafkin,
        0,
        |a| {
            let steps = &mut a["effects"][0]["steps"][0];
            steps["original"]["mana"]["symbols"] = json!(["G", "G"]);
            steps["instead"][0]["mana"]["symbols"] = json!(["G"]);
        },
        unprinted,
    );
    // A quoted ability's {T} is read inside the granted ability.
    rejects(
        lantern,
        0,
        |a| a["effect"]["modifiers"][0]["abilities"][0]["ability"]["costs"] = json!([]),
        unread,
    );
}

const GLINT_NEST_CRANE: &str =
    include_str!("../../../../tests/fixtures/cards/1983478a-cedb-4053-adab-ac5f1a163296.json");
const STOCK_UP: &str =
    include_str!("../../../../tests/fixtures/cards/2251e34e-4ce8-4452-9dc6-d8cce8583996.json");

const GRISLY_SALVAGE: &str =
    include_str!("../../../../tests/fixtures/cards/a89ebf63-63c9-42cd-98b4-ec852cd9b0a8.json");

/// The one instruction of `raw`'s look or reveal ability: a library-prefix
/// inspection, its visibility and count, and its body.
fn prefix_inspection(raw: &str) -> (kir::InspectVisibility, u32, u32, kir::Node) {
    let CompileResult::Lowered { definition } = compile(CURRENT, raw) else {
        panic!("library prefix must lower: {:?}", compile(CURRENT, raw));
    };
    let programs: Vec<_> = definition
        .spell_programs()
        .chain(definition.triggered.iter().map(|trigger| &trigger.program))
        .filter(|program| !program.instructions.is_empty())
        .collect();
    let [program] = programs.as_slice() else {
        panic!("one program: {programs:?}");
    };
    let [Instruction::Kernel { node, .. }] = program.instructions.as_slice() else {
        panic!("one kernel instruction: {:?}", program.instructions);
    };
    let kir::Node::Inspect {
        var,
        source: kir::InspectSource::LibraryTop {
            count, until: None, ..
        },
        visibility,
        body,
        ..
    } = node
    else {
        panic!("{node:?}");
    };
    (*visibility, *var, *count, (**body).clone())
}

/// Each move of `node`, in written order, as its set and destination.
fn prefix_moves(node: &kir::Node, out: &mut Vec<(kir::SetExpr, kir::Destination)>) {
    match node {
        kir::Node::Do(Verb::Move { what, to }) => out.push((what.clone(), to.clone())),
        kir::Node::Do(_) | kir::Node::Delayed { .. } | kir::Node::Reflexive { .. } => {}
        kir::Node::Seq(members) => members.iter().for_each(|m| prefix_moves(m, out)),
        kir::Node::If {
            then, otherwise, ..
        } => {
            prefix_moves(then, out);
            if let Some(otherwise) = otherwise {
                prefix_moves(otherwise, out);
            }
        }
        kir::Node::Optional { .. } => panic!("a prefix choice is not a yes/no prompt: {node:?}"),
        kir::Node::Choose { body, .. }
        | kir::Node::ForEach { body, .. }
        | kir::Node::Inspect { body, .. }
        | kir::Node::UnlessPays { node: body, .. }
        | kir::Node::IfPays { node: body, .. }
        | kir::Node::Repeat { body, .. } => prefix_moves(body, out),
    }
}

/// CR 401.2, 608.2c-d, 701.20a, 701.20e: a look or a reveal of your
/// library's top cards is an inspection whose body chooses among them; the
/// chosen cards and the rest move inside that choice, and a printed "may"
/// is the choice's minimum of zero, not a yes/no prompt.
#[test]
fn library_prefix_choices_lower_inside_their_inspection() {
    use kir::{Destination as D, InspectVisibility as V};
    for (raw, visibility, count, bounds, chosen_to, rest_to) in [
        (
            GLINT_NEST_CRANE,
            V::Private,
            4,
            (0, 1),
            D::OwnerHand,
            D::OwnerLibraryBottom,
        ),
        (
            STOCK_UP,
            V::Private,
            5,
            (2, 2),
            D::OwnerHand,
            D::OwnerLibraryBottom,
        ),
        (
            GRISLY_SALVAGE,
            V::Public,
            5,
            (0, 1),
            D::OwnerHand,
            D::OwnerGraveyard,
        ),
    ] {
        let (shown, look, looked, body) = prefix_inspection(raw);
        assert_eq!((shown, looked), (visibility, count));
        let kir::Node::Seq(members) = &body else {
            panic!("{body:?}");
        };
        let [
            kir::Node::Choose {
                var: chosen,
                domain:
                    kir::ChoiceDomain::Objects {
                        set:
                            kir::SetExpr::Revealed {
                                var: pool,
                                except: None,
                                ..
                            },
                        minimum,
                        maximum,
                    },
                ..
            },
        ] = members.as_slice()
        else {
            panic!("{body:?}");
        };
        assert_eq!(*pool, look);
        assert_eq!(
            (minimum, maximum),
            (&kir::Amount::fixed(bounds.0), &kir::Amount::fixed(bounds.1))
        );
        let mut moves = vec![];
        prefix_moves(&body, &mut moves);
        let revealed = |var, except| kir::SetExpr::Revealed {
            var,
            filter: kir::Pred::default(),
            except,
        };
        assert_eq!(
            moves,
            [
                (revealed(*chosen, None), chosen_to),
                (revealed(look, Some(*chosen)), rest_to),
            ]
        );
    }
}

const COILING_ORACLE: &str =
    include_str!("../../../../tests/fixtures/cards/69fd4ddf-9ed8-4c56-bef3-9944daf05e4f.json");

/// CR 608.2c: "If it's a land card, put it onto the battlefield. Otherwise,
/// put that card into your hand." lowers with the one-card reveal: the put
/// takes the matching card, and the otherwise moves the card only while it
/// is still in the library. Every other "otherwise" rejects whole.
#[test]
fn a_revealed_cards_otherwise_lowers_with_its_put_and_rejects_its_neighbours() {
    let CompileResult::Lowered { definition } = compile(CURRENT, COILING_ORACLE) else {
        panic!("{:?}", compile(CURRENT, COILING_ORACLE));
    };
    let [Instruction::Kernel { node, .. }] =
        definition.triggered[0].program.instructions.as_slice()
    else {
        panic!("one kernel instruction");
    };
    let kir::Node::Inspect {
        source: kir::InspectSource::LibraryTop { count: 1, .. },
        visibility: kir::InspectVisibility::Public,
        body,
        ..
    } = node
    else {
        panic!("{node:?}");
    };
    let kir::Node::Seq(steps) = body.as_ref() else {
        panic!("{body:?}");
    };
    let [
        kir::Node::Do(kir::Verb::Move {
            what:
                kir::SetExpr::Revealed {
                    var: 0,
                    filter,
                    except: None,
                },
            to: kir::Destination::Battlefield { tapped: false, .. },
        }),
        kir::Node::Do(kir::Verb::Move {
            what:
                kir::SetExpr::Revealed {
                    var: 0,
                    filter: rest,
                    except: None,
                },
            to: kir::Destination::OwnerHand,
        }),
    ] = steps.as_slice()
    else {
        panic!("{steps:?}");
    };
    assert_ne!(filter, &kir::Pred::default());
    assert_eq!(rest, &kir::Pred::default());
    let rejects = |change: &dyn Fn(&mut serde_json::Value), detail: &str| {
        let result = compile(
            CURRENT,
            &changed(COILING_ORACLE, |row| {
                change(&mut row["faces"][0]["result"]["abilities"][0]["effects"][1]["otherwise"])
            }),
        );
        assert!(
            matches!(&result, CompileResult::Unsupported { .. }),
            "{detail}: {result:?}"
        );
    };
    rejects(
        &|o| o["on"] = json!("condition-true"),
        "read when the test is true",
    );
    rejects(
        &|o| o["on"] = json!("action-not-performed"),
        "read when an action is not performed",
    );
    rejects(
        &|o| o["steps"][0]["to"]["owner"] = json!("their"),
        "another player's hand",
    );
    rejects(&|o| o["steps"][0]["to"]["zone"] = json!("exile"), "exile");
    rejects(
        &|o| {
            o["steps"][0]["to"] = json!({"zone": "library", "owner": "your", "position": "bottom"})
        },
        "the library bottom",
    );
    rejects(
        &|o| o["steps"][0]["optional"] = json!(true),
        "an optional move",
    );
    rejects(
        &|o| o["steps"][0]["who"] = json!({"player": "opponent"}),
        "another mover",
    );
    rejects(
        &|o| {
            let step = o["steps"][0].clone();
            o["steps"].as_array_mut().unwrap().push(step);
        },
        "two steps",
    );
    rejects(
        &|o| {
            o["steps"][0]["what"] =
                json!({"ref": "that", "filter": {"cls": "card", "types": ["land"]}})
        },
        "a qualified card",
    );
}

/// CR 608.2c: a resolving condition lowers through the one condition lowerer,
/// so equivalent printed forms produce one meaning.
#[test]
fn resolving_conditions_lower_through_the_shared_lowerer() {
    let condition = |definition: &Definition| {
        let spell = definition.spell.as_ref().unwrap();
        let Some(Instruction::Kernel {
            node: kir::Node::If { condition, .. },
            ..
        }) = spell.instructions.get(1)
        else {
            panic!("{spell:?}");
        };
        condition.clone()
    };
    let edited = |change: &dyn Fn(serde_json::Value) -> serde_json::Value| {
        condition(&composed(&changed(TEMPORAL_MACHINATIONS, |row| {
            let ability = &mut row["faces"][0]["result"]["abilities"][0];
            let printed = ability["effects"][1]["condition"].take();
            ability["effects"][1]["condition"] = change(printed);
            row["faces"][0]["result"]["lines"][0]["ability"] = ability.clone();
        })))
    };
    let exists = condition(&composed(TEMPORAL_MACHINATIONS));
    assert!(matches!(exists, kir::Cond::Exists { .. }), "{exists:?}");
    // A one-member group lowers as at every other site, meaning its member.
    assert_eq!(
        edited(&|printed| json!({"condition": "all-of", "conditions": [printed]})),
        kir::Cond::All {
            conditions: vec![exists.clone()]
        }
    );
    // "N or more" over a controlled set compares its count; one or more is
    // existence and none is its negation.
    let count = |op: &str, value: i64| {
        edited(&|_| {
            json!({
                "condition": "control-count",
                "who": {"player": "you"},
                "of": {"types": ["artifact"]},
                "comparison": {"op": op, "value": {"amount": "fixed", "value": value}},
            })
        })
    };
    assert_eq!(count("ge", 1), exists);
    assert_eq!(
        count("eq", 0),
        kir::Cond::Not {
            condition: Box::new(exists.clone())
        }
    );
}

#[test]
fn designation_reads_admit_one_holder_test_and_reject_each_and_unread_designations() {
    // CR 726.3: "if you're the monarch" on Throne Warden's trigger, Dawnglade
    // Regent's static and Court of Embereth's resolution, each edited in its
    // player and designation. "each ..." would need a per-player read, and
    // only the monarch has a holder the engine reads.
    const WARDEN: &str =
        include_str!("../../../../tests/fixtures/cards/b50c1dd3-0495-427f-b5a9-9ac44a4554d1.json");
    const REGENT: &str =
        include_str!("../../../../tests/fixtures/cards/bb1c6266-5e25-4a5b-b15a-faeda3ce04dc.json");
    const EMBERETH: &str =
        include_str!("../../../../tests/fixtures/cards/87a82441-9dfb-49bd-8b9e-eaab2c552843.json");
    let warden = |field: &str, value: serde_json::Value| {
        changed(WARDEN, |row| {
            row["faces"][0]["result"]["abilities"][0]["condition"][field] = value;
        })
    };
    let read = |who| {
        lower_current(&warden("who", who))
            .map(|definition| definition.triggered[0].condition.intervening_if().cloned())
            .unwrap()
    };
    let holder = |players| {
        Some(kir::Cond::Designated {
            designation: kir::PlayerDesignation::Monarch,
            players,
        })
    };
    assert!(matches!(
        read(json!({"player": "you"})),
        Some(kir::Cond::Designated { designation: kir::PlayerDesignation::Monarch, ref players })
            if players.is_you()
    ));
    assert_eq!(
        read(json!({"player": "an-opponent"})),
        holder(kir::PlayerExpr::opponents(Context::Triggered))
    );
    assert_eq!(
        read(json!({"player": "a-player"})),
        holder(kir::PlayerExpr::EachPlayer)
    );
    let code = |raw: &EditedSource| match compile(CURRENT, raw) {
        CompileResult::Unsupported { path, reason } => {
            crate::coverage::reason_code(&path, &reason, None)
        }
        other => panic!("{other:?}"),
    };
    let edit = |raw, condition: &[&str], field: &str, value: &str| {
        changed(raw, |row| {
            let mut node = &mut row["faces"][0]["result"]["abilities"];
            for key in condition {
                node = match key.parse::<usize>() {
                    Ok(index) => &mut node[index],
                    Err(_) => &mut node[*key],
                };
            }
            node[field] = match field {
                "who" => json!({"player": value}),
                _ => json!(value),
            };
        })
    };
    for (raw, condition, each, initiative) in [
        (
            WARDEN,
            &["0", "condition"][..],
            "abilities.condition:intervening_if_designation_each",
            "abilities.condition:intervening_if_designation_initiative",
        ),
        (
            REGENT,
            &["1", "effect", "condition"],
            "static:conditional:designation:each",
            "static:conditional:designation:initiative",
        ),
        (
            EMBERETH,
            &["1", "effects", "1", "condition"],
            "compose.control:condition_designation_each",
            "compose.control:condition_designation_initiative",
        ),
    ] {
        for who in ["each-opponent", "each-player"] {
            assert_eq!(code(&edit(raw, condition, "who", who)), each, "{who}");
        }
        assert_eq!(
            code(&edit(raw, condition, "designation", "initiative")),
            initiative
        );
    }
}

// CAP-10 2a (CR 608.2c-d, 205.2a, 110.4): a resolution choice of a value.
const CREEPING_RENAISSANCE: &str =
    include_str!("../../../../tests/fixtures/cards/e2375f13-fd45-4087-abd1-c884acc6c736.json");
const WORLD_QUELLER: &str =
    include_str!("../../../../tests/fixtures/cards/2ac27b74-aa44-412d-8099-ace5009628f0.json");

#[test]
fn value_choice_binds_exactly_the_reader_of_the_chosen_type() {
    use kir::{CardTypeName, ChoiceDomain, Node, ValueDomain};
    let chooses = |node: &Node, among: &[CardTypeName]| match node {
        Node::Choose {
            var,
            chooser,
            domain:
                ChoiceDomain::Value {
                    kind: ValueDomain::CardType { among: offered },
                },
            body,
        } => {
            assert!(chooser.decider().is_some_and(PlayerExpr::is_you));
            assert_eq!(offered.as_slice(), among);
            // The body reads this choice's value and no other (CR 608.2c).
            serde_json::to_string(body)
                .unwrap()
                .contains(&format!(r#"{{"atom":"chosen_value","var":{var}}}"#))
        }
        other => panic!("{other:?}"),
    };
    // "Choose a permanent type. Return all cards of the chosen type ..."
    let renaissance = composed(CREEPING_RENAISSANCE);
    let spell = renaissance.spell.as_ref().unwrap();
    let [Instruction::Kernel { node, .. }] = spell.instructions.as_slice() else {
        panic!("{spell:?}");
    };
    assert!(chooses(node, &CardTypeName::PERMANENT));
    // "You may choose a card type. If you do, each player sacrifices ..."
    let queller = composed(WORLD_QUELLER);
    let Node::Optional { chooser, node } = only_node(&queller.triggered[0].program) else {
        panic!("{:?}", queller.triggered[0].program);
    };
    assert!(chooser.is_you());
    assert!(chooses(node, &CardTypeName::ALL));
    for definition in [&renaissance, &queller] {
        executes_only(definition);
    }
}

const TOILS_OF_NIGHT_AND_DAY: &str =
    include_str!("../../../../tests/fixtures/cards/a50be01d-821f-4fdc-b12a-4a1a76432a21.json");
const NOT_FORGOTTEN: &str =
    include_str!("../../../../tests/fixtures/cards/e0fa6d08-1808-4a29-b1e4-5cec9d31d798.json");

/// CR 608.2d: "tap or untap target permanent" lowers to one choice whose
/// options are evaluated verbs on the one announced target; a printed may
/// wraps it, and an unoptional choice ("your choice of the top or bottom")
/// does not.
#[test]
fn instruction_choices_lower_options_over_one_announcement() {
    use kir::{ChoiceDomain, Node, SetExpr};
    let options = |node: &Node| match node {
        Node::Choose {
            domain: ChoiceDomain::Instructions { options },
            body,
            ..
        } if matches!(&**body, Node::Seq(nodes) if nodes.is_empty()) => options
            .iter()
            .map(|option| match option {
                Node::Do(verb) => verb.clone(),
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let one = |slot| SetExpr::One {
        object: kir::Ref::Target { slot },
    };
    let CompileResult::Lowered { definition } = compile(CURRENT, TOILS_OF_NIGHT_AND_DAY) else {
        panic!("{:?}", compile(CURRENT, TOILS_OF_NIGHT_AND_DAY));
    };
    let [program] = definition.spell_programs().collect::<Vec<_>>()[..] else {
        panic!("one spell program");
    };
    assert_eq!(program.targets.len(), 2);
    for (slot, instruction) in program.instructions.iter().enumerate() {
        let Instruction::Kernel {
            node: Node::Optional { node, .. },
            ..
        } = instruction
        else {
            panic!("{instruction:?}");
        };
        let slot = u32::try_from(slot).unwrap();
        assert_eq!(
            options(node),
            [
                Verb::Tap { what: one(slot) },
                Verb::Untap { what: one(slot) }
            ]
        );
    }
    let CompileResult::Lowered { definition } = compile(CURRENT, NOT_FORGOTTEN) else {
        panic!("{:?}", compile(CURRENT, NOT_FORGOTTEN));
    };
    let [program] = definition.spell_programs().collect::<Vec<_>>()[..] else {
        panic!("one spell program");
    };
    let Instruction::Kernel { node, .. } = &program.instructions[0];
    let [
        Verb::Move { what: top, .. },
        Verb::Move { what: bottom, .. },
    ] = &options(node)[..]
    else {
        panic!("{node:?}");
    };
    assert_eq!((top, bottom), (&one(0), &one(0)));
}

macro_rules! move_rule_fixture {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

#[test]
fn a_move_replacement_reads_one_announced_permanent() {
    for raw in [
        move_rule_fixture!("fa71db44-5181-4c51-8b24-7fbedf36e3ca"),
        move_rule_fixture!("fe16f1ab-58b4-4452-abe4-cbd9addd348f"),
        move_rule_fixture!("d14f313c-fea6-49c4-8197-5b74ee584a6b"),
    ] {
        let result = compile(CURRENT, raw);
        let CompileResult::Lowered { definition } = result else {
            panic!("{result:?}");
        };
        let spell = definition.spell.as_ref().unwrap();
        let [target] = spell.targets.as_slice() else {
            panic!("one permanent target required");
        };
        assert_eq!(
            target.domain,
            mtg_contracts::TargetDomain::BattlefieldPermanent
        );
        assert!(!target.announcement.optional);
        assert!(matches!(
            spell.instructions.last().and_then(Instruction::verb),
            Some(kir::Verb::InstallReplacement { rule, until: kir::Until::EndOfTurn })
                if rule.battlefield_exile_target() == Some(target.slot)
        ));
        assert!(
            definition
                .capabilities
                .contains(&Capability::ResolvedMoveReplacementV1)
        );
    }
}

/// CR 705.1-705.2: Boompile's flip lowers; one coin, flipped by its
/// controller, with outcomes all called or all uncalled and none repeated,
/// is the whole of the supported flip. Each other shape rejects at its field.
#[test]
fn coin_flips_reject_every_unsupported_shape() {
    let raw =
        include_str!("../../../../tests/fixtures/cards/85b8902f-2515-4ded-b28a-a83334f089f1.json");
    lower_current(raw).unwrap();
    let flip = |edit: fn(&mut serde_json::Value)| {
        let edited = edit_source(raw, |row| {
            let result = &mut row["faces"][0]["result"];
            let step = &mut result["abilities"][0]["effects"][0]["steps"][0];
            assert_eq!(step["effect"], "flip-coin");
            edit(step);
            result["lines"][0]["ability"] = result["abilities"][0].clone();
        });
        lower_current(&edited).unwrap_err().reason
    };
    assert_eq!(
        flip(|step| step["count"]["value"] = json!(2)),
        "verb:flip-coin:count"
    );
    assert_eq!(
        flip(|step| step["who"] = json!({"player": "each-opponent"})),
        "verb:flip-coin:flipper"
    );
    assert_eq!(
        flip(|step| {
            let mut other = step["outcomes"][0].clone();
            other["result"] = json!("heads");
            step["outcomes"].as_array_mut().unwrap().push(other);
        }),
        "verb:flip-coin:mixed_outcomes"
    );
    assert_eq!(
        flip(|step| {
            let other = step["outcomes"][0].clone();
            step["outcomes"].as_array_mut().unwrap().push(other);
        }),
        "verb:flip-coin:repeated_outcome"
    );
}

/// CR 122.1, 608.2i: "if you put a counter on a creature this turn" is the
/// controller's placement existence this turn over the holder's appearance
/// just after it; every other placer, kind, holder, window and count refuses.
#[test]
fn counter_placement_lowers_only_your_any_counter_this_turn() {
    let lower = |value| {
        let clause = ast::Condition::deserialize(value).unwrap();
        turn_facts::lower(&clause, &|what| unsupported("abilities.condition", what))
    };
    let archive = json!({
        "condition": "player-action-history", "who": {"player": "you"},
        "action": {"action": "put-counters", "counter": "any",
            "on": {"match": "filter", "filter": {"types": ["creature"]}}},
        "comparison": {"op": "ge", "value": {"amount": "fixed", "value": 1}},
        "during": "this-turn"
    });
    let check = lower(archive.clone()).unwrap().unwrap();
    assert_eq!(check.query.window, kir::HistoryWindow::Turn);
    assert_eq!(check.query.player, kir::HistoryPlayer::Controller);
    assert_eq!(check.query.aggregate, kir::HistoryAggregate::Exists {});
    assert_eq!(
        check.query.event,
        kir::HistoryEvent::CountersPlaced {
            holder: Pred(vec![kir::Atom::Type {
                kind: CardKind::Creature
            }])
        }
    );
    assert_eq!((check.cmp, check.value), (kir::Cmp::AtLeast, 1.into()));

    for (path, value, reason) in [
        ("/who/player", json!("an-opponent"), "counter_placer"),
        ("/action/counter", json!({"type": "+1/+1"}), "counter_kind"),
        (
            "/action/on",
            json!({"match": "object", "what": {"ref": "this", "noun": "creature"}}),
            "counter_holder",
        ),
        ("/during", json!("last-turn"), "counters_window"),
        ("/comparison/value/value", json!(2), "counter_count"),
        ("/comparison/op", json!("eq"), "counter_count"),
    ] {
        let mut changed = archive.clone();
        *changed.pointer_mut(path).unwrap() = value;
        let Ok(clause) = ast::Condition::deserialize(changed) else {
            panic!("{path}: the archive shape must deserialize");
        };
        let Err(error) =
            turn_facts::lower(&clause, &|what| unsupported("abilities.condition", what))
        else {
            panic!("{path}: must refuse");
        };
        assert_eq!(error.reason, format!("player_action_history:{reason}"));
    }
}

/// CR 608.2c, 701.16a, 701.34a, 701.36a: a printed fixed count of two or
/// more is that many performances of any keyword action, each its own
/// lowering; "X times" and a count below two stay refused by name.
#[test]
fn a_printed_keyword_action_count_is_that_many_performances() {
    const WAVESIFTER: &str =
        include_str!("../../../../tests/fixtures/cards/d1ec1e4e-faa6-4afc-9e00-a3327105c11b.json");
    let definition = lower_current(WAVESIFTER).unwrap();
    let [mtg_contracts::Instruction::Kernel { node, .. }] =
        definition.triggered[0].program.instructions.as_slice()
    else {
        panic!("one instruction: {:?}", definition.triggered[0].program);
    };
    let kir::Node::Seq(nodes) = node else {
        panic!("a sequence: {node:?}");
    };
    assert_eq!(nodes.len(), 2);
    for node in nodes {
        assert!(
            matches!(
                node,
                kir::Node::Do(kir::Verb::CreateTokens {
                    token: kir::TokenSpec::Predefined {
                        kind: mtg_contracts::PredefinedToken::Clue
                    },
                    ..
                })
            ),
            "{node:?}"
        );
    }
    let edited = |action: &str, times: serde_json::Value| {
        edit_source(WAVESIFTER, |row| {
            let face = &mut row["faces"][0]["result"];
            face["abilities"][1]["effects"][0]["steps"][0]["action"] = json!(action);
            face["abilities"][1]["effects"][0]["steps"][0]["times"] = times;
            face["lines"][1]["ability"] = face["abilities"][1].clone();
        })
    };
    for (action, times, reason) in [
        (
            "investigate",
            json!({"amount": "fixed", "value": 1}),
            "investigate:count",
        ),
        (
            "proliferate",
            json!({"amount": "fixed", "value": 1}),
            "proliferate:count",
        ),
        (
            "populate",
            json!({"amount": "fixed", "value": 0}),
            "populate:count",
        ),
    ] {
        let failure = lower_current(&edited(action, times)).unwrap_err();
        assert!(failure.reason.contains(reason), "{action}: {failure:?}");
    }
    // CR 608.2c: a printed fixed count unrolls for every keyword action,
    // each pass its own lowering with its own bound names.
    for (action, passes) in [("proliferate", 2), ("populate", 3)] {
        let definition =
            lower_current(&edited(action, json!({"amount": "fixed", "value": passes})))
                .unwrap_or_else(|failure| panic!("{action}: {failure:?}"));
        let [mtg_contracts::Instruction::Kernel { node, .. }] =
            definition.triggered[0].program.instructions.as_slice()
        else {
            panic!("one instruction: {:?}", definition.triggered[0].program);
        };
        let kir::Node::Seq(nodes) = node else {
            panic!("a sequence: {node:?}");
        };
        assert_eq!(nodes.len(), passes, "{action}");
        // Each pass is its own whole choice, a sibling binder scope; the
        // depth-indexed ids (`VarIds::bind`) repeat across siblings.
        for node in nodes {
            assert!(
                matches!(node, kir::Node::Choose { .. }),
                "{action}: {node:?}"
            );
            assert_eq!(node, &nodes[0], "{action}: the passes differ");
        }
    }
    // "investigate X times, where X is ...".
    let failure = lower_current(include_str!(
        "../../../../tests/fixtures/cards/24038629-7c12-45ef-8ec4-0d2bb3e2265c.json"
    ))
    .unwrap_err();
    assert!(
        failure.reason.contains("investigate:count_not_fixed"),
        "{failure:?}"
    );
}
