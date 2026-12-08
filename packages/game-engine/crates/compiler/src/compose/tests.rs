use super::*;
use serde_json::json;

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

#[test]
fn a_compound_stack_object_description_cannot_name_the_permanent_source() {
    let fixture =
        include_str!("../../../../tests/fixtures/cards/05a7ca83-e820-433f-b9e9-151e817d3708.json");
    let effect = json!({"steps": [{
        "effect": "damage", "source": {"ref": "this", "noun": "creature"},
        "amount": {"amount": "fixed", "value": 3},
        "to": {"to": "player", "ref": {"player": "controller", "of": {
            "ref": "that", "filter": {"allOf": [{"anyOf": [
                {"cls": "spell"}, {"cls": "ability"}
            ]}]}
        }}}
    }]});
    let Err(error) = accounted(fixture, 0, Some(vec![effect])) else {
        panic!("the targeting spell or ability needs its own antecedent");
    };
    assert_eq!(
        crate::coverage::reason_code(&error.path, &error.reason, None),
        "account:account_ref_unbound"
    );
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

#[test]
fn distinct_power_stays_at_the_intervening_condition() {
    const WARDENS: &str =
        include_str!("../../../../tests/fixtures/cards/0604ed6c-a85f-41da-a163-0c414e57d133.json");
    const LEINORE: &str =
        include_str!("../../../../tests/fixtures/cards/cd47eedd-57cb-460d-b339-4785f63a5475.json");
    const ATLAS: &str =
        include_str!("../../../../tests/fixtures/cards/cb923c4d-1d2e-4039-90bb-72d1981b9738.json");
    let constraints = |constraint| {
        edit_source(WARDENS, |row| {
            let face = &mut row["faces"][0]["result"];
            face["abilities"][1]["condition"]["groupConstraints"] = json!([constraint]);
            face["lines"][1]["ability"] = face["abilities"][1].clone();
        })
    };
    for constraint in [
        json!({"constraint": "pairwise-different", "property": "mana-value"}),
        json!({"constraint": "pairwise-different", "property": "controller"}),
        json!({"constraint": "shared-value", "characteristic": "creature-type"}),
    ] {
        let failure = lower_current(&constraints(constraint)).unwrap_err();
        assert_eq!(failure.path, "abilities.condition", "{failure:?}");
        assert!(failure.reason.contains("controls_subset"), "{failure:?}");
    }
    let definition = lower_current(ATLAS).unwrap();
    assert!(matches!(
        definition.activated[0]
            .restriction
            .as_ref()
            .and_then(|restriction| restriction.condition.as_ref()),
        Some(kir::Cond::Measured {
            measure: kir::Measure::SharedName { .. },
            ..
        })
    ));
    let failure = lower_current(LEINORE).unwrap_err();
    assert_eq!(failure.path, "compose.control");
    assert_eq!(failure.reason, "condition:distinct_power:resolution_site");
}

const GROUPED_MEMBERS_CARDS: [&str; 2] = [
    include_str!("../../../../tests/fixtures/cards/9f2f12cc-0adb-482d-bbce-05e4ce8850c4.json"),
    include_str!("../../../../tests/fixtures/cards/c598d97f-fec6-4238-8eed-8051e9541d31.json"),
];

#[test]
fn grouped_members_account_pins_the_damage_subject() {
    for raw in GROUPED_MEMBERS_CARDS {
        let (account, _) = accounted(raw, 1, None).unwrap();
        let selected = account
            .block_refs(1)
            .unwrap()
            .iter()
            .find(|entry| resolution::entry_path(entry) == "/effects/0/steps/0/on")
            .unwrap();
        let resolution::RefEntry::Ref(row) = selected else {
            panic!("expected an accounted reference, got {selected:?}");
        };
        let resolution::ResolvedRef::EventMembers(members) = row.r#ref.as_ref() else {
            panic!("expected event members, got {:?}", row.r#ref);
        };
        assert_eq!(members.antecedent, "/trigger/what");
        assert_eq!(
            resolution::object_role(&members.role),
            Some(kir::EventObjectRole::DealtDamage)
        );
        let definition = lower_current(raw).unwrap();
        let trigger = &definition.triggered[0];
        assert!(matches!(
            trigger.condition.pattern(),
            kir::EventPattern::Grouped {
                by: kir::EventGroupBy::Recipient,
                ..
            }
        ));
        assert!(trigger.programs().any(kir::reads_event_subject));
    }
}

#[test]
fn grouped_members_prevent_the_once_each_turn_fold() {
    let capped = edit_source(GROUPED_MEMBERS_CARDS[0], |row| {
        let printed = format!(
            "{} This ability triggers only once each turn.",
            row["source"]["oracle_text"].as_str().unwrap()
        );
        row["source"]["oracle_text"] = json!(printed);
        let result = &mut row["faces"][0]["result"];
        result["abilities"][1]["limit"] = json!({"maximum": 1, "period": "turn"});
        result["lines"][1]["ability"] = result["abilities"][1].clone();
        result["lines"][1]["text"] = json!(printed.lines().last().unwrap());
    });
    assert_eq!(
        lower_current(&capped).unwrap_err().reason,
        "trigger:grouping:event-reference"
    );
}

fn card(kind: CardKind) -> Card<'static> {
    Card {
        kind,
        additional_types: &[],
        subtypes: &[],
    }
}

#[test]
fn rose_sacrifice_clause_does_not_become_a_stack_mana_trigger() {
    const CRIME_NOVELIST: &str =
        include_str!("../../../../tests/fixtures/cards/5996b1d0-7fe3-4fec-8730-9db901d887b1.json");
    const ROSE: &str =
        include_str!("../../../../tests/fixtures/cards/5a721c27-3e02-4f60-995e-b29d678d93b3.json");
    let rose: serde_json::Value = serde_json::from_str(ROSE).unwrap();
    let trigger = &rose["faces"][0]["result"]["lines"][2];
    assert_eq!(trigger["ok"], true);
    // The separate raid line has no frozen AST. Use only the exact parsed
    // sacrifice clause in a checked synthetic one-ability card.
    let edited = edit_source(CRIME_NOVELIST, |row| {
        row["source"]["oracle_text"] = trigger["text"].clone();
        let face = &mut row["faces"][0]["result"];
        face["lines"] = json!([trigger]);
        face["abilities"] = json!([trigger["ability"]]);
    });
    let failure = lower_current(&edited).unwrap_err();
    assert!(
        failure.unsupported
            && !failure.path.is_empty()
            && failure.reason.contains("trigger mana origin"),
        "{failure:?}"
    );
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
            field: kir::HistoryField::ManaSpent { color: Color::C }
        }
    );
    assert_eq!((check.cmp, check.value), (kir::Cmp::AtLeast, 3.into()));
    assert!(turn_facts::spell_cast(&paid, kir::HistoryWindow::CastInProgress).is_none());
}

/// CR 603.2 and 725.3: a source attack can read the monarch at match time.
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
fn action_history_requires_an_unqualified_subject_and_exact_player_aggregate() {
    let lower = |value| {
        let clause = ast::Condition::deserialize(value).unwrap();
        turn_facts::lower(&clause, &|what| unsupported("abilities.condition", what))
    };
    let mut archive = json!({
        "condition": "player-action-history", "who": {"player": "an-opponent"},
        "action": {"action": "discard", "what": {"cls": "card"}},
        "comparison": {"op": "ge", "value": {"amount": "fixed", "value": 2}},
        "during": "last-turn"
    });
    let check = lower(archive.clone()).unwrap().unwrap();
    assert_eq!(check.query.window, kir::HistoryWindow::PreviousTurn);
    assert_eq!(check.query.player, kir::HistoryPlayer::Opponents);
    assert_eq!(
        check.query.aggregate,
        kir::HistoryAggregate::MaxPerPlayer { field: None }
    );
    assert_eq!(
        check.query.event,
        kir::HistoryEvent::Discard { cycled: false }
    );

    archive["comparison"]["op"] = json!("eq");
    let Err(error) = lower(archive.clone()) else {
        panic!("a maximum cannot establish one player's exact count");
    };
    assert_eq!(error.reason, "player_action_history:per_player_count");

    archive["action"]["what"]["types"] = json!(["creature"]);
    let Err(error) = lower(archive) else {
        panic!("a discard row cannot read its card's type");
    };
    assert_eq!(error.reason, "player_action_history:subject");
}

#[test]
fn life_amount_for_one_of_many_players_is_their_greatest_settled_total() {
    let lower = |value| {
        let clause = ast::Condition::deserialize(value).unwrap();
        turn_facts::lower(&clause, &|what| unsupported("abilities.condition", what))
    };
    let mut archive = json!({
        "condition": "life-change", "who": {"player": "a-player"}, "change": "lost",
        "comparison": {"op": "ge", "value": {"amount": "fixed", "value": 4}},
        "during": "this-turn"
    });
    let weighted = kir::HistoryAggregate::MaxPerPlayer {
        field: Some(kir::HistoryField::Amount {}),
    };
    for (who, player) in [
        ("a-player", kir::HistoryPlayer::Any),
        ("an-opponent", kir::HistoryPlayer::Opponents),
    ] {
        archive["who"]["player"] = json!(who);
        let check = lower(archive.clone()).unwrap().unwrap();
        assert_eq!(check.query.player, player);
        assert_eq!(check.query.aggregate, weighted);
        assert_eq!(check.query.event, kir::HistoryEvent::Life { gain: false });
        assert_eq!((check.cmp, check.value), (kir::Cmp::AtLeast, 4.into()));
    }

    archive["comparison"]["value"]["value"] = json!(1);
    let check = lower(archive.clone()).unwrap().unwrap();
    assert_eq!(check.query.aggregate, kir::HistoryAggregate::Exists {});

    // CR 119.3: a maximum cannot say every player stayed below or at a total.
    for op in ["eq", "le", "lt"] {
        archive["comparison"] = json!({"op": op, "value": {"amount": "fixed", "value": 4}});
        let Err(error) = lower(archive.clone()) else {
            panic!("{op}: a maximum cannot establish one player's exact or bounded total");
        };
        assert_eq!(error.reason, "life_change:per_player_amount");
    }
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

#[test]
fn produced_mana_type_requires_the_accounted_parent_and_one_unit() {
    let flare =
        include_str!("../../../../tests/fixtures/cards/97159138-c34b-416e-b079-5c952383a243.json");
    let definition = lower_current(flare).unwrap();
    let [trigger] = definition.triggered.as_slice() else {
        panic!("expected one trigger");
    };
    assert_eq!(
        trigger.immediate_mana_output(),
        Some((
            &kir::PlayerExpr::event(kir::EventPlayerRole::ActivatingPlayer),
            &mtg_contracts::ManaProduction::EventProducedType {},
        ))
    );

    for (field, value) in [
        ("amount", json!({"amount":"fixed","value":2})),
        ("colorOnly", json!(true)),
        ("what", json!({"ref":"this","noun":"enchantment"})),
    ] {
        let edit = edit_source(flare, |row| {
            let result = &mut row["faces"][0]["result"];
            result["abilities"][0]["effects"][0]["steps"][0]["mana"][field] = value;
            result["lines"][0]["ability"] = result["abilities"][0].clone();
        });
        let failure = lower_current(&edit).unwrap_err();
        assert_eq!(
            failure.reason, "verb:add-mana:unproved-production-types",
            "{field}: {failure:?}"
        );
    }

    let mut tomb = lower_current(include_str!(
        "../../../../tests/fixtures/cards/23467047-6dba-4498-b783-1ebc4f74b8c2.json"
    ))
    .unwrap();
    tomb.mana_abilities[0].production = mtg_contracts::ManaProduction::EventProducedType {};
    assert_eq!(
        kir::mana_ability_tiers(&tomb.mana_abilities[0]),
        Err(kir::KirError::Unaudited(
            "unbound event mana production".into()
        )),
    );
}

#[test]
fn spell_step_damage_is_not_a_trigger_participant() {
    let raw =
        include_str!("../../../../tests/fixtures/cards/ac844303-487b-49e9-9170-02892153ca6a.json");
    let (account, _) = accounted(raw, 0, None).unwrap();
    assert!(account.block_refs(0).unwrap().iter().all(|entry| {
        !matches!(entry, resolution::RefEntry::Ref(row)
            if matches!(row.r#ref.as_ref(), resolution::ResolvedRef::EventPlayer(_)))
    }));
    assert_eq!(
        lower_current(raw).unwrap_err().reason,
        "operand:object:pronoun:spell_source"
    );
}

/// CR 506.2: battles are attack destinations, but have no combat operand
/// in this engine yet. Their printed field is reported on either form.
#[test]
fn battle_defenders_reject_at_their_printed_field() {
    let creature = card(CardKind::Creature);
    let battle = json!({"ref":"filter","filter":{"types":["battle"]},
        "count":{"amount":"fixed","value":1}});
    for (raw, reason) in [
        (
            json!({"trigger":"attacks","what":{"ref":"this","noun":"creature"},
            "whom":[battle]}),
            "trigger:attacks:whom:battle",
        ),
        (
            json!({"trigger":"player-attacks","who":{"player":"you"},
            "per":"declaration","whomPermanents":battle}),
            "trigger:player-attacks:whomPermanents:battle",
        ),
    ] {
        let result = sourced_trigger(raw, json!([]), |trigger, _| {
            events::pattern(&creature, trigger)
        });
        assert_eq!(result.unwrap_err().reason, reason);
    }
}

/// CR 115.3, 120.2: clauses of one simultaneous instruction become hits of
/// one damage event only when one source deals them all. Chandra's Outrage
/// with its second clause dealt by the target creature instead has two
/// sources and rejects.
#[test]
fn simultaneous_damage_from_two_sources_rejects() {
    let raw =
        include_str!("../../../../tests/fixtures/cards/47437865-0032-4f47-b0ab-034cc841bb84.json");
    lower_current(raw).unwrap();
    let edited = edit_source(raw, |row| {
        let result = &mut row["faces"][0]["result"];
        let members = &mut result["abilities"][0]["effects"][0]["steps"][0]["steps"];
        assert_eq!(members[1]["effect"], "damage");
        members[1]["source"] = json!({"ref": "that", "filter": {"types": ["creature"]}});
        result["lines"][0]["ability"] = result["abilities"][0].clone();
    });
    assert_eq!(
        lower_current(&edited).unwrap_err().reason,
        "verb:simultaneous:mixed_sources"
    );
}

/// CR 122.6, 608.2c: counter clauses join only other counter clauses; a
/// counter clause beside a destruction is two actions, not one placement.
#[test]
fn simultaneous_counters_beside_another_verb_reject() {
    let raw =
        include_str!("../../../../tests/fixtures/cards/682eb224-cab4-4829-810b-72e63a9ceb5d.json");
    lower_current(raw).unwrap();
    let edited = edit_source(raw, |row| {
        let result = &mut row["faces"][0]["result"];
        let members = &mut result["abilities"][0]["effects"][0]["steps"][0]["steps"];
        assert_eq!(members[1]["effect"], "put-counters");
        let what = members[1]["on"].clone();
        members[1] = json!({"effect": "destroy", "what": what});
        result["lines"][0]["ability"] = result["abilities"][0].clone();
    });
    assert_eq!(
        lower_current(&edited).unwrap_err().reason,
        "verb:simultaneous:mixed_verbs"
    );
}

#[test]
fn lane_d_observed_triggers_require_complete_alternatives_and_intervening_operands() {
    let creature = card(CardKind::Creature);
    let source = json!({"ref":"this","noun":"creature"});
    let enters = json!({"trigger":"enters","what":source});
    let dies = json!({"trigger":"dies","what":source});
    let pair = |a, b| json!({"trigger":"any-of","events":[a,b]});
    let event = |raw: &serde_json::Value| {
        sourced_trigger(raw.clone(), json!([]), |trigger, _| {
            events::pattern(&creature, trigger).map(|(event, _)| event)
        })
    };
    let mixed = event(&pair(enters.clone(), dies.clone())).unwrap();
    let EventPattern::AnyOf { first, second } = mixed.clone() else {
        panic!("expected both printed event branches");
    };
    assert_eq!(
        event(&pair(dies, enters.clone())).unwrap(),
        EventPattern::AnyOf {
            first: second,
            second: first,
        }
    );
    for other in [
        json!({"trigger":"dies","what":{"ref":"filter","filter":{"types":["creature"]},
            "count":{"amount":"fixed","value":1}}}),
        json!({"trigger":"phase","phase":"upkeep","whose":"your"}),
    ] {
        assert!(matches!(
            event(&pair(enters.clone(), other)),
            Ok(EventPattern::AnyOf { .. })
        ));
    }
    for (bad, reason) in [
        (
            json!({"trigger":"attacks","what":source,"grouping":"one-or-more"}),
            "trigger:attacks:grouping",
        ),
        (
            json!({"trigger":"becomes-untapped","what":source}),
            "trigger:becomes-untapped:unlowered",
        ),
    ] {
        assert_eq!(
            event(&pair(enters.clone(), bad)).unwrap_err().reason,
            reason
        );
    }

    let count = json!({"condition":"count","of":{"cls":"card","types":["creature"],
        "zone":{"zone":"graveyard","owner":"your"}},
        "comparison":{"op":"ge","value":{"amount":"fixed","value":3}}});
    // CR 603.4: the count reads the current graveyard whichever event
    // alternative occurred.
    assert!(read_intervening(&count, &EventPattern::self_enters()).is_ok());
    assert!(read_intervening(&count, &mixed).is_ok());
    let mut wrong_owner = count.clone();
    wrong_owner["of"]["zone"]["owner"] = json!("opponent");
    let mut dropped_qualifier = count;
    dropped_qualifier["of"]["control"] = json!("you");
    for bad in [wrong_owner, dropped_qualifier] {
        assert!(
            read_intervening(&bad, &EventPattern::self_enters()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn per_counter_placement_with_a_placer_is_located() {
    let creature = card(CardKind::Creature);
    sourced_trigger(
        json!({
            "trigger": "counter-change",
            "direction": "put",
            "counter": {"type": "+1/+1"},
            "on": {"recipient": "object", "what": {"ref": "this", "noun": "creature"}},
            "match": {"counters": "each", "recipients": "each"},
            "by": {"player": "you"}
        }),
        json!([]),
        |trigger, _| {
            assert_eq!(
                events::pattern(&creature, trigger).unwrap_err().reason,
                "trigger:counter-change:by",
            );
        },
    );
}

fn read_intervening(raw: &serde_json::Value, pattern: &EventPattern) -> Result<kir::Cond, Failure> {
    let condition = ast::Condition::deserialize(raw)
        .map_err(|error| unsupported("abilities.condition", error.to_string()))?;
    events::intervening(&condition, pattern, None)
}

#[test]
fn intervening_conditions_locate_the_first_unread_leaf() {
    let own_cast = json!({
        "condition": "was-cast", "what": {"ref": "it"}, "by": {"player": "you"}
    });
    let unread = json!({
        "condition": "status", "what": {"ref": "this", "noun": "creature"}, "status": "flipped"
    });
    let pattern = EventPattern::self_dies();
    let both = |first, second| json!({"condition": "all-of", "conditions": [first, second]});
    let first = read_intervening(&both(own_cast.clone(), unread.clone()), &pattern).unwrap_err();
    assert_eq!(first.path, "abilities.condition");
    assert!(
        first.reason.starts_with("intervening_if:was_cast:"),
        "{first:?}"
    );
    assert!(
        first.reason.ends_with("condition:committed_cast"),
        "{first:?}"
    );
    assert_eq!(
        read_intervening(&both(unread, own_cast), &pattern)
            .unwrap_err()
            .reason,
        "intervening_if:status"
    );
}

#[test]
fn intervening_it_requires_its_accounted_role_to_be_the_source_in_every_alternative() {
    const TOTEM: &str =
        include_str!("../../../../tests/fixtures/cards/65afedc9-9446-4417-8576-807279061342.json");
    let (resolution, typed) = accounted(TOTEM, 2, None).unwrap();
    let _references = crate::references::install(&typed, resolution.block_refs(2).unwrap());
    let ast::Ability::Triggered(triggered) = &typed else {
        panic!("Totem's triggered ability");
    };
    let clause = triggered.condition.as_deref().unwrap();
    let read = |pattern: &EventPattern| events::intervening(clause, pattern, None);
    let source_damage = |combat| EventPattern::IsDealtDamage {
        object: kir::Pred::source(),
        combat,
    };
    let other_damage = EventPattern::DealsDamage {
        source: kir::Pred::source(),
        combat: true,
        recipient: None,
        permanent_recipient: Some(kir::Pred(vec![kir::Atom::Type {
            kind: CardKind::Creature,
        }])),
    };
    let either = |first, second| EventPattern::AnyOf {
        first: Box::new(first),
        second: Box::new(second),
    };
    assert_eq!(
        read(&either(source_damage(false), source_damage(true))).unwrap(),
        kir::Cond::Satisfies {
            object: kir::Ref::Source,
            filter: kir::Pred(vec![kir::Atom::Type {
                kind: CardKind::Creature,
            }]),
        }
    );
    // Both patterns supply the accounted damage recipient. In the second
    // alternative only the dealer is the source, which proves nothing about it.
    for pattern in [
        other_damage.clone(),
        either(source_damage(false), other_damage),
    ] {
        let failure = read(&pattern).unwrap_err();
        assert_eq!(failure.path, "abilities.condition");
        assert_eq!(failure.reason, "intervening_if:is_filter");
    }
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

fn costs(raw: serde_json::Value) -> Vec<ast::Cost> {
    serde_json::from_value(raw).unwrap()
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
fn cost_terms_outside_the_table_reject_by_name() {
    let reason = |raw| sourced_costs(raw).unwrap_err().reason;
    let fixed = |value| json!({"amount":"fixed","value":value});
    assert_eq!(
        reason(json!([{"cost":"mana","symbols":["1"],"multiplier":fixed(2)}])),
        "cost:multiplied"
    );
    assert_eq!(
        reason(json!([{"cost":"pay-life","amount":fixed(2),"multiplier":fixed(2)}])),
        "cost:multiplied"
    );
    assert_eq!(reason(json!([{"cost":"untap-self"}])), "cost:untap_self");
    let remove = |distributed: bool| {
        let mut cost = json!({"cost":"remove-counters","counter":{"type":"+1/+1"},
            "count":fixed(1),"from":{"ref":"self"}});
        if distributed {
            cost["distributed"] = json!(true);
        }
        json!([{"cost":"tap-self"}, cost])
    };
    assert!(sourced_costs(remove(false)).is_ok());
    assert_eq!(reason(remove(true)), "distributed source counter removal");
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

#[test]
fn chosen_source_counter_cost_requires_one_kind_and_an_open_range() {
    let cost = |count, from, counter| json!([{"cost":"remove-counters","counter":{"type":counter},"count":count,"from":from}]);
    let chosen = json!({"amount":"chosen","minimum":0});
    let source = json!({"ref":"this","noun":"artifact"});
    for minimum in [0, 1, 2] {
        assert_eq!(
            sourced_costs(cost(
                json!({"amount":"chosen","minimum":minimum}),
                source.clone(),
                "charge"
            ))
            .unwrap(),
            ActivationCost(vec![CostTerm::RemoveSourceCounters {
                cost: RemoveCounterCost {
                    kind: kir::CounterKind::Named {
                        name: "charge".into()
                    },
                    amount: CounterCostAmount::Chosen {
                        minimum: minimum.into(),
                    },
                },
            }])
        );
    }
    for (count, reason) in [
        (
            json!({"amount":"chosen","minimum":-1}),
            "operand:amount:chosen_counter_removal_minimum",
        ),
        (
            json!({"amount":"chosen","minimum":0,"maximum":{"amount":"fixed","value":2}}),
            "operand:amount:chosen_counter_removal_maximum",
        ),
    ] {
        assert_eq!(
            sourced_costs(cost(count, source.clone(), "charge"))
                .unwrap_err()
                .reason,
            reason
        );
    }
    assert!(sourced_costs(cost(chosen, json!({"ref":"it"}), "charge")).is_err());
}

#[test]
fn chosen_object_cost_requires_a_recorded_complete_term() {
    let discard = json!({"cost":"discard","what":{"ref":"filter",
        "filter":{"cls":"card","types":["land"]},"count":{"amount":"fixed","value":2}}});
    let tap = json!({"cost":"tap-objects","what":{"ref":"filter","filter":{
        "types":["creature"],"control":"you","status":["untapped"],"other":true},
        "count":{"amount":"fixed","value":1}}});
    let exile = json!({"cost":"exile","what":{"ref":"filter","filter":{
        "cls":"card","zone":{"zone":"graveyard","owner":"your"}},
        "count":{"amount":"fixed","value":3}}});
    for (term, printed) in [
        (discard.clone(), "Discard two land cards"),
        (tap.clone(), "Tap another untapped creature you control"),
        (exile, "Exile three cards from your graveyard"),
    ] {
        let terms = costs(json!([term]));
        let mut line = SourceLine {
            text: format!("{printed}: Draw a card."),
            ok: true,
            ability: serde_json::Value::Null,
            recorded_costs: BTreeMap::from([(0, 0..printed.len())]),
            node_starts: BTreeMap::new(),
        };
        assert!(costs::printed(&terms, (&line).into()).is_ok());
        line.recorded_costs.get_mut(&0).unwrap().end -= 1;
        assert!(costs::printed(&terms, (&line).into()).is_err());
        line.recorded_costs.clear();
        assert!(costs::printed(&terms, (&line).into()).is_err());
    }
    assert!(sourced_costs(json!([tap, discard])).is_err());
}

/// CR 201.5, 603.6a, 700.7: "this [type]" the account binds to the source
/// is one self entry and one self death however spelled.
#[test]
fn self_events_name_the_source_by_its_own_type() {
    let event = |kind, raw: serde_json::Value| {
        sourced_trigger(raw, json!([]), |trigger, _| {
            events::pattern(&card(kind), trigger).map(|(event, _)| event)
        })
    };
    let enters = |noun: &str| json!({"trigger":"enters","what":{"ref":"this","noun":noun}});
    for (kind, noun) in [
        (CardKind::Artifact, "artifact"),
        (CardKind::Land, "land"),
        (CardKind::Creature, "creature"),
        (CardKind::Enchantment, "enchantment"),
    ] {
        assert_eq!(
            event(kind, enters(noun)).unwrap(),
            EventPattern::self_enters(),
            "{noun}"
        );
    }
    // Another object's type is not a self reference: the account rejects it
    // (`trigger_dispatch_pins_subjects_precedence_intervening_and_rejections`).
    let dies = json!({"trigger":"dies","what":{"ref":"this","noun":"creature"}});
    assert_eq!(
        event(CardKind::Creature, dies).unwrap(),
        EventPattern::self_dies()
    );
}

#[test]
fn mentors_event_rejects_by_name() {
    let raw =
        include_str!("../../../../tests/fixtures/cards/99eb05eb-11ef-456f-9132-166a0691dd04.json");
    let row: serde_json::Value = serde_json::from_str(raw).unwrap();
    let event = &row["faces"][0]["result"]["abilities"][1]["trigger"];
    let failure = trigger_event(
        &card(CardKind::Artifact),
        &ast::Trigger::deserialize(event).unwrap(),
        TriggerBody::Effects(&[]),
        None,
        1,
        &crate::compose::vars::VarIds::default(),
    )
    .unwrap_err();
    assert_eq!(failure.reason, "trigger:mentors");
    assert!(matches!(
        compile(CURRENT, raw),
        CompileResult::Unsupported { .. }
    ));
}

#[test]
fn keyword_rows_reject_parameters_and_unknown_keywords() {
    let keywords = |raw: serde_json::Value| -> Vec<ast::KeywordInstance> {
        let mut listed: Vec<ast::KeywordInstance> = serde_json::from_value(raw).unwrap();
        for keyword in &mut listed {
            keywords::admit(keyword).unwrap();
        }
        listed
    };
    let creature = CardKind::Creature;
    assert_eq!(
        keywords::lower(
            creature,
            &keywords(json!([{"keyword":"flying"},{"keyword":"first-strike"}])),
            "Flying, first strike",
        )
        .unwrap(),
        [KeywordAbility::Flying, KeywordAbility::FirstStrike]
    );
    assert!(keywords::lower(creature, &[], "").is_err());
    assert!(
        keywords::lower(
            creature,
            &keywords(json!([{"keyword":"cycling","cost":[{"cost":"mana","symbols":["2"]}]}])),
            "Cycling {2}",
        )
        .is_err()
    );
    let mut rebound = serde_json::from_value(json!({"keyword":"rebound"})).unwrap();
    let failure = keywords::admit(&mut rebound).unwrap_err();
    assert_eq!(failure.path, "keyword");
    assert_eq!(
        failure.reason,
        "keyword:rebound:hand-cast-replacement-and-next-upkeep-cast"
    );
}

use crate::tests::CURRENT;

const NECTAR: &str =
    include_str!("../../../../tests/fixtures/cards/30870ee5-6ad7-48a9-983e-d3b018f2344f.json");
const HYMN: &str =
    include_str!("../../../../tests/fixtures/cards/992d9a72-d34d-47d7-96fb-37f0efb515ef.json");

/// Rewrite a one-line spell's printed sentence and its AST step together.
fn respelled(raw: &str, text: &str, step: serde_json::Value) -> EditedSource {
    changed(raw, |row| {
        row["source"]["oracle_text"] = json!(text);
        row["faces"][0]["result"]["lines"][0]["text"] = json!(text);
        row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0] = step;
    })
}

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

#[test]
fn each_opponent_reads_alike_for_every_player_action() {
    let archive = accepted_manifest(CURRENT).unwrap();
    let each = json!({ "player": "each-opponent" });
    let four = json!({ "amount": "fixed", "value": 4 });
    for (text, step) in [
        (
            "Each opponent loses 4 life.",
            json!({ "effect": "lose-life", "who": each, "amount": four }),
        ),
        (
            "Each opponent gains 4 life.",
            json!({ "effect": "gain-life", "who": each, "amount": four }),
        ),
        (
            "Each opponent draws four cards.",
            json!({ "effect": "draw", "who": each, "amount": four }),
        ),
        (
            "Each opponent mills four cards.",
            json!({ "effect": "mill", "who": each, "amount": four }),
        ),
        (
            "Each opponent discards four cards.",
            json!({ "effect": "discard", "who": each,
            "what": { "ref": "filter", "filter": { "cls": "card" }, "count": four } }),
        ),
    ] {
        let definition = lower(archive, &respelled(NECTAR, text, step)).unwrap();
        let player = match only_verb(&definition) {
            Verb::LoseLife { player, .. }
            | Verb::GainLife { player, .. }
            | Verb::Draw { player, .. }
            | Verb::Mill { player, .. }
            | Verb::Discard { player, .. } => player,
            verb => panic!("{text}: {verb:?}"),
        };
        assert_eq!(*player, PlayerExpr::opponents(Context::Spell), "{text}");
    }
}

const SYPHON: &str =
    include_str!("../../../../tests/fixtures/cards/abc37d6c-6300-47b5-a679-9db5b83eb54f.json");
const VERDICT: &str =
    include_str!("../../../../tests/fixtures/cards/670b5dfb-ffdf-43ed-acc3-855006e352fc.json");

/// The two verbs of a linked count's one kernel sequence.
fn linked_verbs(definition: &Definition) -> [&Verb; 2] {
    let [instruction] = definition.spell.as_ref().unwrap().instructions.as_slice() else {
        panic!("one instruction");
    };
    let Instruction::Kernel {
        node: kir::Node::Seq(nodes),
        source_block: 0,
    } = instruction
    else {
        panic!("one kernel sequence: {instruction:?}");
    };
    let [kir::Node::Do(first), kir::Node::Do(second)] = nodes.as_slice() else {
        panic!("two actions: {nodes:?}");
    };
    [first, second]
}

#[test]
fn linked_counts_read_the_cards_discarded_this_way() {
    let archive = accepted_manifest(CURRENT).unwrap();
    let result = |filter: Vec<kir::Atom>| Amount::Count {
        set: SetExpr::Result {
            step: 0,
            filter: kir::Pred(filter),
            destination: None,
        },
    };
    // CR 806.1, 903.2, 608.2c: each other player discards; you draw one card
    // for each card they actually discarded.
    let syphon = lower(archive, SYPHON).unwrap();
    assert!(syphon.spell.as_ref().unwrap().targets.is_empty());
    let [discard, draw] = linked_verbs(&syphon);
    assert!(matches!(discard,
        Verb::Discard { player: PlayerExpr::Where { .. }, amount: Some(amount), random: false, what: None }
            if *amount == Amount::fixed(1)));
    assert!(
        matches!(draw, Verb::Draw { player, amount } if player.is_you() && *amount == result(vec![]))
    );
    // Three life for each land card among the target player's two discards.
    let verdict = lower(archive, VERDICT).unwrap();
    let [discard, gain] = linked_verbs(&verdict);
    assert!(matches!(discard,
        Verb::Discard { player: PlayerExpr::Is { who: kir::Ref::Target { slot: 0 } }, amount: Some(amount), random: false, what: None }
            if *amount == Amount::fixed(2)));
    let land = vec![kir::Atom::Type {
        kind: CardKind::Land,
    }];
    assert!(
        matches!(gain, Verb::GainLife { player, amount } if player.is_you()
        && *amount == Amount::Times { factor: Quantity::from(3), of: Box::new(result(land)) })
    );
}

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
fn printed_counter_multipliers_require_the_name_and_the_count() {
    let mind_unbound =
        include_str!("../../../../tests/fixtures/cards/0f12aec9-5898-4261-bebd-1b545e0aea68.json");
    assert!(lower(accepted_manifest(CURRENT).unwrap(), mind_unbound).is_ok());
    let suffix = "count:/effects/0/steps/1";
    rejects_printed_action(
        mind_unbound,
        |effects| {
            effects[0]["steps"][1]["amount"]["factors"][1]["counter"]["type"] = json!("charge");
        },
        suffix,
    );
    rejects_printed_action(
        mind_unbound,
        |effects| {
            effects[0]["steps"][1]["amount"]["factors"]
                .as_array_mut()
                .unwrap()
                .remove(1);
        },
        suffix,
    );
    rejects_printed_action(
        mind_unbound,
        |effects| effects[0]["steps"][1]["amount"] = json!({"amount": "fixed", "value": 1}),
        suffix,
    );
}

/// CR 105.1, 608.2h: "Draw a card for each color among permanents you
/// control" proves the printed factor and the counted characteristic.
#[test]
fn printed_distinct_counts_require_the_factor_and_the_characteristic() {
    let soul =
        include_str!("../../../../tests/fixtures/cards/eb014442-5935-4333-8078-ee4896dce653.json");
    assert!(lower(accepted_manifest(CURRENT).unwrap(), soul).is_ok());
    let rejects = |change: fn(&mut serde_json::Value)| {
        let changed = changed(soul, |row| {
            change(&mut row["faces"][0]["result"]["abilities"][1]["effects"][0]["steps"][0]);
        });
        let failure = lower(accepted_manifest(CURRENT).unwrap(), &changed).unwrap_err();
        assert_eq!(failure.path, "account");
        assert_eq!(failure.reason, "account:printed:count:/effects/0/steps/0");
    };
    rejects(|step| step["amount"]["factors"][1]["characteristic"] = json!("card-type"));
    rejects(|step| step["amount"]["factors"][1]["characteristic"] = json!("basic-land-type"));
    rejects(|step| step["amount"]["factors"][0]["value"] = json!(2));
    rejects(|step| step["amount"] = json!({"amount": "fixed", "value": 1}));
}

#[test]
fn printed_modal_operands_cannot_borrow_another_options_words() {
    let page =
        include_str!("../../../../tests/fixtures/cards/f1c87913-9374-41d7-ae70-444d427290b4.json");
    assert!(lower(accepted_manifest(CURRENT).unwrap(), page).is_ok());
    // The first mode prints "You gain 2 life". Neither word belongs to
    // the last mode, which prints "Each opponent loses 1 life".
    rejects_printed_action(
        page,
        |effects| {
            effects[0]["steps"][0]["options"][2]["effects"][0]["steps"][0]["amount"]["value"] =
                json!(2);
        },
        "count:/effects/0/steps/0/options/2/effects/0/steps/0",
    );
    rejects_printed_action(
        page,
        |effects| {
            effects[0]["steps"][0]["options"][2]["effects"][0]["steps"][0]["who"] =
                json!({"player": "you"});
        },
        "recipient:/effects/0/steps/0/options/2/effects/0/steps/0",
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

#[test]
fn each_other_player_is_the_only_filtered_player_the_account_admits() {
    let archive = accepted_manifest(CURRENT).unwrap();
    // CR 102.2, 806.1, 903.2: each other player discards; every other
    // player filter or base rejects at the account's filtered player.
    for who in [
        json!({ "player": "filtered", "base": { "player": "each-player" },
            "filter": { "other": true, "handSize": { "op": "ge", "value": { "amount": "fixed", "value": 1 } } } }),
        json!({ "player": "filtered", "base": { "player": "each-opponent" }, "filter": { "other": true } }),
        json!({ "player": "filtered", "base": { "player": "each-player" }, "filter": { "other": true },
            "random": true }),
    ] {
        let raw = changed(SYPHON, |row| {
            row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0]["who"] =
                who.clone();
        });
        let failure = lower(archive, &raw).unwrap_err();
        assert!(failure.unsupported, "{who}");
        assert_eq!(failure.reason, "account:player:filtered", "{who}");
    }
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
fn continuous_effect_on_a_self_discard_source_rejects_at_its_block() {
    // Use the frozen carrier for a self-discard trigger with a synthetic body
    // that changes the exact source's color (CR 611.2c).
    const VIZIER: &str =
        include_str!("../../../../tests/fixtures/cards/699fc7cf-1ad3-4c32-b3e4-49f9a2da4b26.json");
    let rewrite = |recipient, what| {
        changed(VIZIER, |row| {
            let text =
                format!("When you discard this card, {recipient} becomes red until end of turn.");
            let printed = row["source"]["oracle_text"].as_str().unwrap();
            let (prefix, _) = printed.rsplit_once('\n').unwrap();
            row["source"]["oracle_text"] = json!(format!("{prefix}\n{text}"));
            let result = &mut row["faces"][0]["result"];
            result["lines"][2]["text"] = json!(text);
            let trigger = &mut result["abilities"][2];
            trigger["trigger"]["trigger"] = json!("discards");
            trigger["effects"][0]["steps"][0] = json!({
                "effect":"become","what":what,"spec":{"colors":["red"]},
                "duration":{"duration":"end-of-turn"}
            });
        })
    };
    let source = rewrite("this creature", json!({"ref":"this","noun":"creature"}));
    assert_eq!(
        compile(CURRENT, &source),
        CompileResult::Unsupported {
            path: "composition".into(),
            reason: "unsupported kernel operation: continuous effect on a source outside the battlefield at source block 2".into(),
        }
    );
    let target = rewrite(
        "target creature",
        json!({
            "ref":"target","filter":{"types":["creature"]},
            "count":{"amount":"fixed","value":1},"selectionId":"line:2:6"
        }),
    );
    let definition = composed(&target);
    let trigger = &definition.triggered[0];
    assert_eq!(trigger.functioning_zone, FunctioningZone::Graveyard);
    assert!(matches!(
        trigger.program.instructions[0].verb(),
        Some(Verb::Continuous { what, .. }) if *what == SetExpr::target(0)
    ));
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

/// The failure lowering reports once binding checks are deferred.
pub(super) fn lowering(found: &Blockers) -> Option<&Failure> {
    found.blocks.first().map(|(_, f)| f).or(found.card.as_ref())
}

#[test]
fn deferred_binding_checks_name_the_first_block_blocker_without_admitting() {
    let archive = accepted_manifest(CURRENT).unwrap();
    // Shapes the print contradicts are block blockers: block 0 carries a
    // timing restriction it does not print, block 1 gives +X/+2 where it
    // prints +X/+0.
    fn block(row: &mut serde_json::Value, index: usize) -> &mut serde_json::Value {
        &mut row["faces"][0]["result"]["abilities"][index]
    }
    fn sync(row: &mut serde_json::Value, index: usize) {
        row["faces"][0]["result"]["lines"][index]["ability"] = block(row, index).clone();
    }
    let opponent_mana = |row: &mut serde_json::Value| {
        block(row, 0)["effects"][0]["steps"][0]["who"] = json!({"player": "each-opponent"});
        sync(row, 0);
    };
    let renumbered = |row: &mut serde_json::Value| {
        block(row, 1)["effects"][0]["steps"][0]["toughness"]["amount"]["value"] = json!(2);
        sync(row, 1);
    };
    let summary = |found: &Blockers| {
        (
            found.bindings.first().map(|f| f.path.clone()),
            lowering(found).map(|f| f.path.clone()),
            found.blocks.first().map(|(block, _)| *block),
        )
    };
    let clean = blockers(archive, KESSIG_WOLF_RUN);
    assert_eq!(summary(&clean), (None, None, None));
    assert!(lower(archive, KESSIG_WOLF_RUN).is_ok());
    // Only the block fails: the report and lowering agree.
    let only_block = changed(KESSIG_WOLF_RUN, renumbered);
    let failure = lower(archive, &only_block).unwrap_err();
    let found = blockers(archive, &only_block);
    assert_eq!(summary(&found), (None, Some(failure.path), Some(1)));
    assert_eq!(lowering(&found).unwrap().reason, failure.reason);
    assert_eq!(found.blocks.len(), 1);
    // Every failing block is named, not only the first: lowering stops at
    // block 0, the report goes on to block 1.
    let two = changed(KESSIG_WOLF_RUN, |row| {
        opponent_mana(row);
        renumbered(row);
    });
    assert!(lower(archive, &two).is_err());
    let found = blockers(archive, &two);
    assert_eq!(
        found
            .blocks
            .iter()
            .map(|(block, f)| (*block, f.path.as_str()))
            .collect::<Vec<_>>(),
        [(0, "mana"), (1, "compose.effects")]
    );
    assert!(found.card.is_none());
    // The account is whole-card: a shape it declines is a card blocker,
    // located at the account, and no block is inspected.
    let unprinted = changed(KESSIG_WOLF_RUN, |row| {
        block(row, 1)["abilityWord"] = json!("Unprinted");
    });
    let failure = lower(archive, &unprinted).unwrap_err();
    let found = blockers(archive, &unprinted);
    assert_eq!(summary(&found), (None, Some("account".to_owned()), None));
    assert_eq!(lowering(&found).unwrap().reason, failure.reason);
}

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
    // CR 107.3, 107.4e-f: one leading X and two-color, monocolored hybrid
    // or Phyrexian symbols are announced; several X, colorless Phyrexian
    // and hybrid Phyrexian symbols have no runtime cost.
    match compile(
        CURRENT,
        &changed(PIE, |row| {
            row["source"]["mana_cost"] = json!("{X}{B/G}{B/P}")
        }),
    ) {
        CompileResult::Lowered { definition, .. } => {
            assert!(definition.x_mana_cost);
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
    for cost in ["{X}{X}{B}", "{B}{X}", "{2/C}", "{3/B}", "{C/P}", "{B/G/P}"] {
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

#[test]
fn activation_and_intervening_if_read_the_same_public_set() {
    let count = |of| {
        json!({"condition":"count","of":of,
            "comparison":{"op":"ge","value":{"amount":"fixed","value":2}}})
    };
    let read_trigger =
        |clause: &serde_json::Value| read_intervening(clause, &EventPattern::self_enters());
    let read_activation = |clause: &serde_json::Value| {
        read_activation_restriction(
            Some(json!({"restriction":"condition","condition":clause})),
            &|_| Ok(None),
        )
        .map(|(_, restriction)| restriction.unwrap().condition.unwrap())
    };
    for (filter, set) in [
        (
            json!({"types":["creature"],"other":true,"control":"opponent",
                "zone":{"zone":"battlefield"}}),
            kir::SetExpr::battlefield(Pred(vec![
                Atom::Type {
                    kind: CardKind::Creature,
                },
                Atom::ControlledBy {
                    player: PlayerExpr::opponents(Context::Triggered),
                },
                Atom::IsNot {
                    object: kir::Ref::Source,
                },
            ])),
        ),
        (
            json!({"cls":"card","zone":{"zone":"graveyard","owner":"your"},
                "allOf":[{"anyOf":[{"types":["instant"]},{"types":["sorcery"]}]}]}),
            kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Graveyard {
                    of: PlayerExpr::you(Context::Triggered),
                },
                filter: Pred(vec![Atom::AnyOf {
                    alternatives: vec![
                        Pred(vec![Atom::Type {
                            kind: CardKind::Instant,
                        }]),
                        Pred(vec![Atom::Type {
                            kind: CardKind::Sorcery,
                        }]),
                    ],
                }]),
            },
        ),
    ] {
        let clause = count(filter);
        let expected = kir::Cond::Compare {
            left: kir::Amount::Count { set },
            cmp: kir::Cmp::AtLeast,
            right: kir::Amount::fixed(2),
        };
        assert_eq!(read_trigger(&clause).unwrap(), expected);
        assert_eq!(read_activation(&clause).unwrap(), expected);
    }

    for (of, path, reason) in [
        (
            json!({"cls":"card","types":["creature"],"zone":{"zone":"hand","owner":"your"}}),
            "abilities.condition",
            "intervening_if:counted_set",
        ),
        (
            json!({"cls":"card","status":["tapped"],"zone":{"zone":"graveyard","owner":"your"}}),
            "operand",
            "operand:filter:library_card:status",
        ),
        (
            json!({"types":["creature"],"zone":{"zone":"battlefield","owner":"your"}}),
            "abilities.condition",
            "intervening_if:counted_set",
        ),
    ] {
        let clause = count(of);
        let error = read_trigger(&clause).unwrap_err();
        assert_eq!((error.path.as_str(), error.reason.as_str()), (path, reason));
        assert!(read_activation(&clause).is_err());
    }
}

/// Synthetic negative mutations: each changes the printed text or a span
/// without the other side agreeing, and each rejects with the
/// check that caught it rather than lowering something else.
#[test]
fn edited_resolution_inputs_reject() {
    const SAGA: &str =
        include_str!("../../../../tests/fixtures/cards/a97d6c5c-1cff-442d-b535-fc8389160b0b.json");
    let archive = accepted_manifest(CURRENT).unwrap();
    assert!(lower(archive, SCAVENGING_OOZE).is_ok());
    // A truncated activation restriction: the AST keeps the field, the text
    // no longer prints it.
    let truncated = changed(SCAVENGING_OOZE, |row| {
        row["faces"][0]["result"]["abilities"][0]["restriction"] = json!({"restriction":"sorcery"});
    });
    let failure = |raw: &EditedSource| {
        let failure = lower(archive, raw).map(|_| ()).unwrap_err();
        (failure.path, failure.reason)
    };
    assert_eq!(
        failure(&truncated),
        ("account".into(), "account:spans:restriction".into())
    );
    // CR 602.5: the converse, a printed restriction sentence the AST does not
    // read, and one that is not the ability's final sentence.
    let printed = |suffix: &str, restricted: bool| {
        changed(SCAVENGING_OOZE, |row| {
            let line = row["faces"][0]["result"]["lines"][0]["text"]
                .as_str()
                .unwrap();
            let text = format!("{line} {suffix}");
            row["source"]["oracle_text"] = json!(text);
            row["faces"][0]["result"]["lines"][0]["text"] = json!(text);
            if restricted {
                row["faces"][0]["result"]["abilities"][0]["restriction"] =
                    json!({"restriction":"sorcery"});
            }
        })
    };
    for (suffix, restricted) in [
        ("Activate only as a sorcery.", false),
        (
            "Activate only as a sorcery. Any player may activate this ability.",
            true,
        ),
    ] {
        assert_eq!(
            failure(&printed(suffix, restricted)),
            ("account".into(), "account:spans:restriction".into()),
            "{suffix} {restricted}"
        );
    }
    // A span shifted into a multi-byte character ("—" is three bytes).
    let read = |resolution: serde_json::Value| {
        resolution::Resolution::proved(serde_json::from_value(resolution).unwrap())
    };
    let row: serde_json::Value = serde_json::from_str(SAGA).unwrap();
    let (_, trace) = crate::reference_trace::traced_record(|| compile(CURRENT, SAGA));
    let account = trace.proved_account.unwrap();
    let resolution = read(account.clone());
    let (text, ability) = (
        row["faces"][0]["result"]["lines"][1]["text"]
            .as_str()
            .unwrap(),
        ast::Ability::deserialize(&row["faces"][0]["result"]["abilities"][1]).unwrap(),
    );
    assert!(resolution.spans(1, text, &ability).is_ok());
    let mut shifted = account;
    let dash = text.find('—').unwrap();
    shifted["faces"][0]["blocks"][1]["spans"]["certificate"]["segments"][0]["end"] =
        json!(dash + 1);
    let shifted = read(shifted);
    assert!(shifted.spans(1, text, &ability).is_err());
}

const BONES: &str =
    include_str!("../../../../tests/fixtures/cards/5bf4d8d9-a2b2-4dba-ac05-9d4470a89db2.json");
const BAUBLE: &str =
    include_str!("../../../../tests/fixtures/cards/31f15274-301b-47c5-ba19-0ced04520878.json");
const GALVANIC: &str =
    include_str!("../../../../tests/fixtures/cards/d211c03a-03cd-40c5-b7c8-ada352fd01a6.json");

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

/// CR 701.22a, 701.23a, 701.24a: Read the Bones scries and Wayfarer's
/// Bauble searches and shuffles through their checked library procedures.
#[test]
fn library_procedures_have_executes_only_qualification() {
    use kir::{Tiers, definition_tiers};
    for raw in [BONES, BAUBLE] {
        let CompileResult::Lowered { definition } = compile(CURRENT, raw) else {
            panic!("library procedure did not lower");
        };
        assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
        let mut operations = (false, false, false);
        for program in definition.spell_programs().chain(
            definition
                .activated
                .iter()
                .flat_map(ActivatedAbility::programs),
        ) {
            for Instruction::Kernel { node, .. } in &program.instructions {
                kir::visit_verbs(node, &mut |verb| match verb {
                    Verb::PartitionLibraryTop {
                        destination: kir::LibraryPartitionDestination::Bottom,
                        ..
                    } => operations.0 = true,
                    Verb::Search { .. } => operations.1 = true,
                    Verb::Shuffle { .. } => operations.2 = true,
                    _ => {}
                });
            }
        }
        assert_eq!(
            operations,
            if raw == BONES {
                (true, false, false)
            } else {
                (false, true, true)
            }
        );
    }
}

/// The parser keeps an ability-word rider ("Metalcraft — ... instead") in
/// the block it modifies. Every printed line is accounted for, but the block
/// mirror cannot represent that grouping: reject as unsupported, and keep
/// `invalid` for text the parse does not account for.
#[test]
fn rider_blocks_reject_without_claiming_unaccounted_text() {
    assert!(matches!(
        compile(CURRENT, GALVANIC),
        CompileResult::Unsupported { ref path, .. } if path == "lines"
    ));
    let truncated = changed(GALVANIC, |row| {
        let text = row["source"]["oracle_text"].as_str().unwrap().to_owned();
        row["source"]["oracle_text"] = format!("{text}\nDraw a card.").into();
    });
    assert!(matches!(
        compile(CURRENT, &truncated),
        CompileResult::Invalid { ref path, .. } if path == "lines"
    ));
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
const ROADSIDE_RELIQUARY: &str =
    include_str!("../../../../tests/fixtures/cards/2fb13687-0518-4ba0-a5ae-dd609464b026.json");
const AESI: &str =
    include_str!("../../../../tests/fixtures/cards/6511f317-bd38-46d0-b800-7125a3f420da.json");
const SCHOLAR_OF_STARS: &str =
    include_str!("../../../../tests/fixtures/cards/0753aee4-33db-48c5-9854-16a9d91535b2.json");
const MIRE_KAVU: &str =
    include_str!("../../../../tests/fixtures/cards/0bc58096-7925-4870-bb95-58cce51ea8e7.json");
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

#[test]
fn control_without_its_printed_clause_or_with_an_unread_condition_rejects() {
    let code = |raw: &EditedSource| match compile(CURRENT, raw) {
        CompileResult::Unsupported { path, reason } => {
            crate::coverage::reason_code(&path, &reason, None)
        }
        other => panic!("expected a rejection, got {other:?}"),
    };
    fn ast(row: &mut serde_json::Value) -> &mut serde_json::Value {
        &mut row["faces"][0]["result"]["abilities"][0]["effects"]
    }
    // A printed "may" whose AST choice was removed is mandatory against its text.
    assert_eq!(
        code(&changed(SOULS_ATTENDANT, |row| {
            ast(row)[0]["steps"][0]
                .as_object_mut()
                .unwrap()
                .remove("optional");
        })),
        "compose.effects:printed_choice_limit_or_condition_disagrees_with_the_ast"
    );
    // A payment no "if you do" reads is no control construct.
    assert!(matches!(
        compile(
            CURRENT,
            &changed(WOODEN_SPHERE, |row| {
                ast(row)[0]["steps"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("optional");
            })
        ),
        CompileResult::Unsupported { .. }
    ));
    // "If that player pays" has no payment row; it is not "unless".
    assert_eq!(
        code(&changed(RHYSTIC_STUDY, |row| {
            ast(row)[0]["conditionKind"] = json!("if");
        })),
        "compose.control:condition_pays"
    );
    // A condition outside the board rows rejects instead of guessing.
    assert_eq!(
        code(&changed(TEMPORAL_MACHINATIONS, |row| {
            ast(row)[1]["condition"]["what"]["count"]["value"] = json!(2);
        })),
        "compose.control:condition_control"
    );
}

/// Return the located rejection of a frozen or edited source.
fn rejection<'a>(raw: impl Into<Fixture<'a>>) -> String {
    match compile(CURRENT, raw) {
        CompileResult::Unsupported { path, reason } => {
            crate::coverage::reason_code(&path, &reason, None)
        }
        other => panic!("expected a rejection, got {other:?}"),
    }
}

#[test]
fn mana_replacements_reject_qualified_and_noncommuting_shapes_by_name() {
    let virtue =
        include_str!("../../../../tests/fixtures/cards/31af78dd-e962-4d9a-b696-f3048be03486.json");
    assert_eq!(rejection(virtue), "static:replacement:mana-qualifier");

    // The other static on Damping Sphere stops at the block account. Read
    // the exact archived replacement in isolation to exercise its lowerer.
    let damping =
        include_str!("../../../../tests/fixtures/cards/fd50d76c-7654-47b9-a5b6-d075874e4357.json");
    let archive = accepted_manifest(CURRENT).unwrap();
    let verified = ingest::verify_current_fixture(archive, damping).unwrap();
    let card = ingest::read_card(&verified).unwrap();
    let abilities: Vec<ast::Ability> =
        decode(card.faces[0].1.abilities.get(), "abilities").unwrap();
    let ast::Ability::Static(ability) = &abilities[0] else {
        panic!("Damping Sphere's first ability is static");
    };
    let site = StaticSite {
        quoted: &|_| panic!("the replacement has no quoted ability"),
        block: 0,
    };
    let error = lower_static(&ability.effect, &site).unwrap_err();
    assert_eq!(
        crate::coverage::reason_code(&error.path, &error.reason, None),
        "static:replacement:mana-noncommuting"
    );

    let reflection =
        include_str!("../../../../tests/fixtures/cards/a3a8a044-283d-443e-bc40-c2f826d70c22.json");
    let mut definition = lower_current(reflection).unwrap();
    let mtg_contracts::StaticEffect::Rule {
        rule: kir::StaticRule::ModifyQuantity { event, change },
        ..
    } = &mut definition.static_abilities[0].effect
    else {
        panic!("expected the quantity rule");
    };
    assert_eq!(*event, kir::QuantityEvent::ProduceMana);
    *change = mtg_contracts::QuantityModification::Add { amount: 1.into() };
    assert_eq!(
        kir::definition_tiers(&definition),
        Err(kir::KirError::Unaudited(
            "cell:static:replacement:mana-noncommuting".into()
        ))
    );
}

const DISAGREES: &str = "compose.effects:printed_choice_limit_or_condition_disagrees_with_the_ast";

#[test]
fn printed_choices_match_their_carriers_in_number_and_polarity() {
    fn effects(row: &mut serde_json::Value, block: usize) -> &mut serde_json::Value {
        &mut row["faces"][0]["result"]["abilities"][block]["effects"]
    }
    // Both conditions lower; dropping one leaves a printed "if" unconsumed.
    let reliquary = composed(ROADSIDE_RELIQUARY);
    assert!(matches!(
        reliquary.activated[0].program.instructions.as_slice(),
        [
            Instruction::Kernel {
                node: kir::Node::If { .. },
                ..
            },
            Instruction::Kernel {
                node: kir::Node::If { .. },
                ..
            },
        ]
    ));
    let dropped = changed(ROADSIDE_RELIQUARY, |row| {
        let first = effects(row, 1)[0].as_object_mut().unwrap();
        first.remove("condition");
        first.remove("conditionKind");
        first.remove("conditionPosition");
        row["faces"][0]["result"]["lines"][1]["ability"] =
            row["faces"][0]["result"]["abilities"][1].clone();
    });
    assert_eq!(rejection(&dropped), DISAGREES);
    // "If" and "unless" cannot stand in for each other.
    assert_eq!(
        rejection(&changed(TEMPORAL_MACHINATIONS, |row| {
            effects(row, 0)[1]["conditionKind"] = json!("unless");
        })),
        DISAGREES
    );
    // A condition moved to the sentence that does not print it.
    let moved = changed(TEMPORAL_MACHINATIONS, |row| {
        let effects = effects(row, 0);
        let second = effects[1].as_object_mut().unwrap();
        let (condition, kind) = (
            second.remove("condition").unwrap(),
            second.remove("conditionKind").unwrap(),
        );
        second.remove("conditionPosition");
        effects[0]["condition"] = condition;
        effects[0]["conditionKind"] = kind;
        row["faces"][0]["result"]["lines"][0]["ability"] =
            row["faces"][0]["result"]["abilities"][0].clone();
    });
    assert_eq!(rejection(&moved), DISAGREES);
    // "If you do" cannot lower as "if you don't" (CR 118.12).
    let inverted = changed(WOODEN_SPHERE, |row| {
        effects(row, 0)[1]["condition"] = json!({"condition": "you-dont"});
        row["faces"][0]["result"]["lines"][0]["ability"] =
            row["faces"][0]["result"]["abilities"][0].clone();
    });
    assert_eq!(rejection(&inverted), DISAGREES);
    // A static block is checked too. Aesi's printed "may" is its land-play
    // permission; Mire Kavu's "as long as" is its condition, and without it
    // the static would lower as an unconditional +1/+1.
    composed(AESI);
    composed(MIRE_KAVU);
    let unconditional = changed(MIRE_KAVU, |row| {
        let ability = &mut row["faces"][0]["result"]["abilities"][0];
        ability["effect"]
            .as_object_mut()
            .unwrap()
            .remove("condition");
        row["faces"][0]["result"]["lines"][0]["ability"] = ability.clone();
    });
    assert_eq!(rejection(&unconditional), DISAGREES);
}

#[test]
fn payers_and_choosers_bind_exactly_the_printed_player() {
    fn block(row: &mut serde_json::Value) -> &mut serde_json::Value {
        &mut row["faces"][0]["result"]["abilities"][0]
    }
    // CR 118.12a, 603.2: "unless that player pays" makes the triggering
    // caster the payer of the condition's cost.
    composed(RHYSTIC_STUDY);
    // A payer the trigger does not name rejects at the condition.
    let unnamed = changed(RHYSTIC_STUDY, |row| {
        block(row)["effects"][0]["condition"]["who"] = json!({"player": "each-opponent"});
        row["faces"][0]["result"]["lines"][0]["ability"] = block(row).clone();
    });
    assert_eq!(rejection(&unnamed), "account:account_payer_condition");
    // A chooser other than the controller rejects at the control composer
    // (CR 800.4g reassignment is not performed by the continuation).
    let other = changed(RHYSTIC_STUDY, |row| {
        block(row)["effects"][0]["steps"][0]["decidedBy"] = json!({"player": "that-player"});
        row["faces"][0]["result"]["lines"][0]["ability"] = block(row).clone();
    });
    assert_eq!(rejection(&other), "compose.control:optional_chooser");
}

/// CR 603.4: the archive records "When this creature enters, if you control an
/// artifact," as one header span naming `/trigger` and `/condition`. The
/// printed guards accept it, and the block reaches the trigger lowerer's own
/// intervening-if decision instead of a resolution-only `If`.
#[test]
fn a_certified_trigger_header_with_its_condition_reaches_the_trigger_decision() {
    // CR 603.4: "When this creature enters, if you control an artifact,
    // draw a card." lowers its clause as a battlefield count that "you"
    // control, checked when the event occurs and on resolution.
    let scholar = composed(SCHOLAR_OF_STARS);
    assert_eq!(
        scholar.triggered[0].condition.intervening_if(),
        Some(&kir::Cond::Exists {
            set: kir::SetExpr::battlefield(Pred(vec![
                Atom::Type {
                    kind: CardKind::Artifact
                },
                Atom::ControlledBy {
                    player: PlayerExpr::you(Context::Triggered)
                },
            ])),
        })
    );
    // Without its block condition the same printed header is a spans defect,
    // never a sentence condition.
    let dropped = changed(SCHOLAR_OF_STARS, |row| {
        let ability = &mut row["faces"][0]["result"]["abilities"][0];
        let condition = ability
            .as_object_mut()
            .unwrap()
            .remove("condition")
            .unwrap();
        ability["effects"][0]["condition"] = condition;
        ability["effects"][0]["conditionKind"] = json!("if");
        row["faces"][0]["result"]["lines"][0]["ability"] = ability.clone();
    });
    assert!(!matches!(
        compile(CURRENT, &dropped),
        CompileResult::Lowered { .. }
    ));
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
    assert!(keywords::triggered(&card(CardKind::Artifact), &prowess, 0).is_err());
    assert!(keywords::triggered(&card(CardKind::Artifact), &afterlife, 0).is_ok());
    assert!(keywords::triggered(&card(CardKind::Instant), &soulshift, 0).is_err());
}

fn abilities(raw: serde_json::Value) -> Vec<ast::Ability> {
    serde_json::from_value(raw).unwrap()
}

/// A printed keyword instance is admitted only with a known name, exactly
/// the parameters its row reads, a fixed positive N and color qualities;
/// anything else rejects by name.
#[test]
fn keyword_instances_outside_their_rows_reject_by_name() {
    for (raw, reason) in [
        (
            json!({"keyword":"bushido"}),
            "keyword:bushido:field:missing_parameter",
        ),
        (
            json!({"keyword":"afterlife","amount":0}),
            "keyword:afterlife:amount",
        ),
        (
            json!({"keyword":"annihilator","amount":"x"}),
            "keyword:annihilator:amount",
        ),
        (
            json!({"keyword":"flying","amount":1}),
            "keyword:flying:field:amount",
        ),
        (
            json!({"keyword":"cycling","cost":[{"cost":"mana","symbols":["2"]}],"filter":{"types":["land"]}}),
            "keyword:cycling:field:filter",
        ),
        (
            json!({"keyword":"split second","amount":1}),
            "keyword:split second:field:amount",
        ),
        (
            json!({"keyword":"protection","from":[{"scope":"everything"}]}),
            "keyword:protection:quality",
        ),
    ] {
        let mut keyword: ast::KeywordInstance = serde_json::from_value(raw.clone()).unwrap();
        let failure = keywords::admit(&mut keyword).unwrap_err();
        assert_eq!(failure.reason, reason, "{raw}");
    }
    let mut strike: ast::KeywordInstance =
        serde_json::from_value(json!({"keyword":"first-strike"})).unwrap();
    keywords::admit(&mut strike).unwrap();
    assert_eq!(strike.keyword, "first strike");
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

/// CR 109.2, 201.5, 603.2: "other" in a permanent's trigger excludes the
/// source, also after "it" names the attacking source; in a nonpermanent's
/// ability it names no source and is a located rejection, not a silent
/// exclusion.
#[test]
fn source_exclusion_requires_the_source_referent() {
    const KAVU_MAULER: &str =
        include_str!("../../../../tests/fixtures/cards/6ffbcaba-5437-4fb6-a2d6-e94b1e6dc1d2.json");
    const PILEDRIVER: &str =
        include_str!("../../../../tests/fixtures/cards/4d74d12b-1ffb-482f-8bac-635a8d4d32e9.json");
    let archive = accepted_manifest(CURRENT).unwrap();
    for raw in [KAVU_MAULER, PILEDRIVER] {
        let (definition, trace) = crate::reference_trace::traced_record(|| lower(archive, raw));
        definition.unwrap();
        assert_eq!(trace.proved_account.unwrap()["faces"], pinned_account(raw));
        let instant = changed(raw, |row| {
            row["source"]["type_line"] = json!("Instant");
        });
        let failure = lower(archive, &instant).unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            ("account", "account:other:context")
        );
    }
}

macro_rules! card_fixture {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// CR 115.3, 400.7e: an attached host, a moved graveyard card, or a
/// competing target occurrence cannot be replaced by the ability's source.
#[test]
fn another_target_requires_a_proved_exclusion() {
    let archive = accepted_manifest(CURRENT).unwrap();
    for (raw, reason) in [
        // Myr Retriever would exclude the card in its new zone.
        (
            card_fixture!("d07d3be3-f69d-4484-8467-cffd43871788"),
            "account:other:context",
        ),
        // Arc Trail can exclude players as well as permanents.
        (
            card_fixture!("f1c26b25-371e-4fbf-a43d-7fd59a364d3a"),
            "account:other:context",
        ),
        // Blue Dragon's third target must exclude more than one slot.
        (
            card_fixture!("1d00e54a-5897-43dc-9c38-a0e2ce6a7433"),
            "account:other:ambiguous-target",
        ),
        // Skyrider Patrol announces its target in a reflexive child's scope.
        (
            card_fixture!("104386d9-93b4-4a18-86d5-68718b474f4a"),
            "account:other:later-instruction",
        ),
    ] {
        let failure = lower(archive, raw).unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            ("account", reason)
        );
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

/// CR 305.6: "every basic land type in addition to its other types"
/// (Prismatic Omen) lowers as the five basic land types; every other
/// non-list form of that item, and a set or remove of it, is refused by
/// name.
#[test]
fn every_basic_land_type_is_the_only_unlisted_addition() {
    let archive = accepted_manifest(CURRENT).unwrap();
    let omen = card_fixture!("d90882ae-6572-4214-8d9c-0bdfb75f9be2");
    assert!(lower(archive, omen).is_ok());
    let code = |edit: &dyn Fn(&mut serde_json::Value)| {
        let row = changed(omen, |row| {
            edit(
                &mut row["faces"][0]["result"]["abilities"][0]["effect"]["modifiers"][0]["change"]
                    ["subtypes"][0],
            )
        });
        let failure = lower(archive, Fixture::from(&row)).unwrap_err();
        crate::coverage::reason_code(&failure.path, &failure.reason, None)
    };
    for (edit, expected) in [
        // Every land type (Omo, Queen of Vesuva).
        (json!({"all": true}), "static:modifier:type-operands"),
        // Every nonbasic land type (Planar Nexus).
        (
            json!({"all": true, "basic": false}),
            "static:modifier:type-operands",
        ),
        (
            json!({"choice": "fresh-choice", "category": "basic-land-type",
                "who": {"player": "you"}, "when": "effect-created"}),
            "static:modifier:type-operands",
        ),
    ] {
        assert_eq!(
            code(&|item| item["types"] = edit.clone()),
            expected,
            "{edit}"
        );
    }
    for operation in ["set", "remove"] {
        assert_eq!(
            code(&|item| item["operation"] = json!(operation)),
            "static:modifier:type-operands",
            "{operation}"
        );
    }
    // A creature family keeps its own every-type reading (CR 205.3m), and
    // "every basic creature type" is no form.
    assert_eq!(
        code(&|item| item["family"] = json!("creature")),
        "static:modifier:type-operands"
    );
}

/// CR 603.2: a typed trigger outside the reviewed forms rejects at the
/// field no reviewed form reads; a shape the typed AST does not hold never
/// decodes.
#[test]
fn unreviewed_triggers_reject_at_their_field() {
    let reason = |raw: serde_json::Value| {
        sourced_trigger(raw, json!([]), |trigger, _| events::typed_fields(trigger))
            .unwrap_err()
            .reason
    };
    // The recipient-specific typed row requires a recipient. Source groups
    // lower through the object row, as the Exalted Angel dispatch test shows.
    assert_eq!(
        reason(json!({"trigger": "deals-damage", "what": {"ref": "this", "noun": "creature"}})),
        "trigger:deals-damage:to"
    );
    assert_eq!(
        reason(
            json!({"trigger": "enters", "what": {"ref": "this", "noun": "creature"}, "controller": {"player": "you"}})
        ),
        "trigger:enters:controller"
    );
    assert_eq!(
        reason(json!({"trigger": "becomes-untapped", "what": {"ref": "this", "noun": "creature"}})),
        "trigger:becomes-untapped:unlowered"
    );
    // Neighbour: the reviewed enters form holds.
    assert!(sourced_trigger(
        json!({"trigger": "enters", "what": {"ref": "this", "noun": "creature"}}),
        json!([]),
        |trigger, _| events::typed_fields(trigger).is_ok()
    ));
    assert!(serde_json::from_value::<ast::Trigger>(json!({"trigger": "no-such-trigger"})).is_err());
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
fn devoid_cannot_consume_an_unlowered_keyword_on_the_same_line() {
    let nighthawk = card_fixture!("feb244f8-bcb1-44cf-9940-2719221a7309");
    let raw = changed(nighthawk, |row| {
        let text = "Devoid, ward {1}";
        let oracle = row["source"]["oracle_text"]
            .as_str()
            .unwrap()
            .replacen("Flying", text, 1);
        row["source"]["oracle_text"] = json!(oracle);
        row["source"]["colors"] = json!([]);
        row["faces"][0]["result"]["lines"][0]["text"] = json!(text);
        row["faces"][0]["result"]["abilities"][0]["keywords"] = json!([
            {"keyword":"devoid"},
            {"keyword":"ward","cost":[{"cost":"mana","symbols":["1"]}]}
        ]);
    });
    let failure = lower(accepted_manifest(CURRENT).unwrap(), &raw).unwrap_err();
    assert_eq!(failure.path, "keyword");
    assert_eq!(failure.reason, "keyword:devoid:combined-line");
}

/// The pinned account of a frozen record's card
/// (`tests/fixtures/proved-accounts.json`).
fn pinned_account(raw: &str) -> serde_json::Value {
    let accounts: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/proved-accounts.json"
    ))
    .unwrap();
    let id = serde_json::from_str::<serde_json::Value>(raw).unwrap()["oracleIdentity"].clone();
    accounts[id.as_str().unwrap()]["faces"].clone()
}

#[test]
fn activation_and_intervening_if_read_the_same_turn_fact() {
    use kir::{Cmp, HistoryCast, HistoryPlayer, HistoryQuery, HistoryWindow};
    use serde_json::Value;

    let you = |_: &str| Ok(Some(PlayerExpr::you(kir::Context::Activated)));
    let restriction = |condition: &Value| {
        read_activation_restriction(
            Some(json!({"restriction": "condition", "condition": condition})),
            &you,
        )
    };
    let read = |condition: &Value| read_intervening(condition, &EventPattern::self_enters());
    let clause = json!({
        "condition": "cast-count",
        "who": {"player": "you"},
        "what": {"cls": "spell", "nonTypes": ["creature"]},
        "comparison": {"op": "ge", "value": {"amount": "fixed", "value": 2}},
        "during": "this-turn"
    });
    let (_, terms) = restriction(&clause).unwrap();
    let cond = terms.unwrap().condition.unwrap();
    assert_eq!(
        cond,
        HistoryQuery::casts(
            HistoryWindow::Turn,
            HistoryPlayer::Controller,
            HistoryCast {
                spell: kir::Pred(vec![kir::Atom::NotType {
                    kind: CardKind::Creature
                }]),
                ..Default::default()
            },
        )
        .compare(Cmp::AtLeast, 2.into())
    );
    assert_eq!(read(&clause).unwrap(), cond);

    let mut qualified = clause.clone();
    qualified["what"]["colors"] = json!(["red"]);
    let mut opponent = clause.clone();
    opponent["who"]["player"] = json!("an-opponent");
    let mut comparison = clause;
    comparison["comparison"]["value"] = json!({"amount": "x"});
    for unsupported in [qualified, opponent, comparison] {
        assert!(restriction(&unsupported).is_err());
        assert!(read(&unsupported).is_err());
    }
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
fn resolving_life_gain_keeps_its_located_rejection_boundaries() {
    let doctor = card_fixture!("b1c8fddb-d686-4b4a-8aff-d79ea747801c");
    for (path, value, reason) in [
        ("/change", json!("lost"), "condition_life_change"),
        (
            "/who",
            json!({"player": "an-opponent"}),
            "condition_life_change",
        ),
        ("/during", json!("last-turn"), "condition_life_change"),
        (
            "/comparison/value",
            json!({"amount": "life-total", "of": {"player": "you"}}),
            "condition_life_change",
        ),
        (
            "",
            json!({
                "condition": "attacked",
                "who": {"player": "you"},
                "during": "this-turn",
            }),
            "condition_attacked",
        ),
    ] {
        let edited = edit_source(doctor, |row| {
            let result = &mut row["faces"][0]["result"];
            let ability = &mut result["abilities"][1];
            let condition = &mut ability["effects"][0]["steps"][0]["condition"];
            *condition.pointer_mut(path).unwrap() = value;
            result["lines"][1]["ability"] = result["abilities"][1].clone();
        });
        let failed = lower_current(&edited).unwrap_err();
        assert_eq!(failed.path, "compose.control", "{path}: {failed:?}");
        assert_eq!(
            crate::coverage::reason_code(&failed.path, &failed.reason, None),
            format!("compose.control:{reason}"),
            "{path}",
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

/// CR 400.7j, 603.7c: the return needs the preceding exile and the exact
/// member's owner, including in a hand-built program.
#[test]
fn delayed_owner_return_requires_the_exile_and_its_bound_member() {
    const FLICKERWISP: &str =
        include_str!("../../../../tests/fixtures/cards/b23a3d30-6b8e-4aad-890f-db0c3af43ace.json");
    let CompileResult::Lowered { definition } = compile(CURRENT, FLICKERWISP) else {
        panic!("expected the exact Flickerwisp to lower");
    };
    kir::definition_tiers(&definition).unwrap();
    let mut wrong_producer = definition.clone();
    let actions = &mut wrong_producer.triggered[0].program.instructions;
    actions[0] =
        Instruction::move_target(0, kir::Destination::OwnerHand, actions[0].source_block());
    let error = kir::definition_tiers(&wrong_producer).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("delayed_capture_requires_preceding_move"),
        "{error}"
    );

    let mut later_return = definition.clone();
    let Instruction::Kernel {
        node: kir::Node::Delayed { event, .. },
        ..
    } = &mut later_return.triggered[0].program.instructions[1]
    else {
        panic!("missing delayed owner return");
    };
    *event = kir::DelayedEvent::step(
        mtg_contracts::BeginningStep::Upkeep,
        kir::PlayerExpr::you(Context::Triggered),
        false,
    );
    assert_eq!(
        kir::definition_tiers(&later_return),
        Err(kir::KirError::Unaudited(
            "exiled capture needs the next end step".into()
        ))
    );

    let mut wrong_owner = definition;
    let Instruction::Kernel {
        node: kir::Node::Delayed { program, .. },
        ..
    } = &mut wrong_owner.triggered[0].program.instructions[1]
    else {
        panic!("missing delayed owner return");
    };
    let Instruction::Kernel {
        node: kir::Node::ForEach { body, .. },
        ..
    } = &mut program.instructions[0]
    else {
        panic!("missing captured member iteration");
    };
    let kir::Node::Do(kir::Verb::Move {
        to: kir::Destination::Battlefield { controller, .. },
        ..
    }) = body.as_mut()
    else {
        panic!("missing bound move");
    };
    *controller = kir::PlayerExpr::you(Context::Triggered);
    assert!(kir::definition_tiers(&wrong_owner).is_err());
}

/// S3-D D4: "Exile it at the beginning of the next end step" after a
/// creation names the created set through the account's step result (CR
/// 111.1, 603.7c, 608.2c). Rakdos Guildmage (activated) and Daring Piracy
/// (triggered) use ordinary exile. Elemental Mastery's granted activation
/// names the same kind of set with "them". Tidal Wave uses ordinary sacrifice.
/// The edited hand return still lacks an account-proved owner, and the
/// earlier creation cannot be read across another instruction.
#[test]
fn delayed_move_of_a_created_token_captures_its_creation() {
    const RAKDOS_GUILDMAGE: &str =
        include_str!("../../../../tests/fixtures/cards/650949ca-609b-46c5-bc6b-6f782cdcb6d2.json");
    const DARING_PIRACY: &str =
        include_str!("../../../../tests/fixtures/cards/ae74efc6-4649-4783-a3a5-7a34d4667f64.json");
    const ELEMENTAL_MASTERY: &str =
        include_str!("../../../../tests/fixtures/cards/4234f07e-583f-40db-8b47-7e16c7316e19.json");
    const TIDAL_WAVE: &str =
        include_str!("../../../../tests/fixtures/cards/c5f5b7e5-af1e-4c8a-8d44-3e2152955d4e.json");
    #[track_caller]
    fn captured<'a>(raw: impl Into<Fixture<'a>>) -> kir::Verb {
        let result = compile(CURRENT, raw);
        let CompileResult::Lowered { definition } = result else {
            panic!("{result:?}");
        };
        kir::definition_tiers(&definition).unwrap();
        let program = definition
            .spell_programs()
            .chain(definition.activated.iter().map(|ability| &ability.program))
            .chain(definition.triggered.iter().map(|ability| &ability.program))
            .chain(
                definition
                    .granted_activated()
                    .map(|ability| &ability.program),
            )
            .find(|program| program.instructions.len() == 2)
            .unwrap();
        let [
            create,
            Instruction::Kernel {
                node:
                    kir::Node::Delayed {
                        event,
                        capture_from,
                        capture_event_object: None,
                        program: body,
                    },
                ..
            },
        ] = program.instructions.as_slice()
        else {
            panic!("expected creation then capture: {program:?}");
        };
        assert!(create.token_recipe_at(&[]).is_some());
        assert_eq!(
            *event,
            kir::DelayedEvent::step(
                mtg_contracts::BeginningStep::End,
                kir::PlayerExpr::EachPlayer,
                false
            )
        );
        assert_eq!(*capture_from, Some(0));
        let [
            Instruction::Kernel {
                node: kir::Node::Do(verb),
                ..
            },
        ] = body.instructions.as_slice()
        else {
            panic!("expected a captured move: {body:?}");
        };
        verb.clone()
    }
    fn step(row: &mut serde_json::Value) -> &mut serde_json::Value {
        &mut row["faces"][0]["result"]["abilities"][0]["effects"][1]["steps"][0]["effects"][0]["steps"]
            [0]
    }
    let exile = kir::Verb::Move {
        what: kir::SetExpr::Captured {},
        to: kir::Destination::Exile,
    };
    assert_eq!(captured(RAKDOS_GUILDMAGE), exile);
    assert_eq!(captured(DARING_PIRACY), exile);
    assert_eq!(captured(ELEMENTAL_MASTERY), exile);
    assert_eq!(
        captured(TIDAL_WAVE),
        kir::Verb::Sacrifice {
            player: kir::PlayerExpr::you(Context::Triggered),
            count: None,
            what: kir::SetExpr::Captured {},
            greatest_power: false,
        }
    );
    let CompileResult::Lowered { mut definition } = compile(CURRENT, TIDAL_WAVE) else {
        panic!("Tidal Wave did not lower");
    };
    let Some(Instruction::Kernel {
        node: kir::Node::Do(kir::Verb::CreateTokens { controller, .. }),
        ..
    }) = definition
        .spell
        .as_mut()
        .and_then(|program| program.instructions.first_mut())
    else {
        panic!("Tidal Wave did not create tokens");
    };
    *controller = kir::PlayerExpr::EachPlayer;
    let error = kir::definition_tiers(&definition).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("delayed_capture_requires_preceding_move"),
        "{error}"
    );
    let hand = changed(DARING_PIRACY, |row| {
        *step(row) = json!({"effect": "return-to-hand", "what": {"ref": "it"}, "to": "owner"});
    });
    // The lowering maps "its owner's hand" to the captured hand move, but the
    // account still treats the owner it derives inside a delayed body as
    // unproved (CR 603.7c), so this row stops there, as before.
    let result = compile(CURRENT, &hand);
    assert!(
        matches!(&result, CompileResult::Unsupported { path, reason }
            if path == "account" && reason == "account:scope:nested-ability"),
        "{result:?}"
    );
    // A step between the creation and the registration leaves "it" an
    // ordinary step result, which no delayed body reads.
    let separated = changed(DARING_PIRACY, |row| {
        let steps = &mut row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"];
        steps.as_array_mut().unwrap().push(json!({
            "effect": "draw", "who": {"player": "you"}, "amount": {"amount": "fixed", "value": 1}
        }));
    });
    let result = compile(CURRENT, &separated);
    assert!(
        !matches!(result, CompileResult::Lowered { .. }),
        "{result:?}"
    );
}

/// Rukh Egg names itself by identity even when it is no longer a creature
/// (CR 700.4, 700.7), and its delayed registration triggers on the same self
/// death as every "when this creature dies": the event never depends on the
/// effects it starts.
#[test]
fn delayed_registration_on_self_death_uses_source_identity() {
    let trigger = json!({"trigger": "dies", "what": {"ref": "this", "noun": "creature"}});
    let effects = [json!({"steps": [{
        "effect": "create-delayed-trigger",
        "trigger": {"trigger": "phase", "phase": "end-step", "whose": "each-player"},
        "occurrence": "next", "nextOnly": true, "targets": "enclosing-ability",
        "effects": [{"steps": [{
            "effect": "create-token", "count": {"amount": "fixed", "value": 1},
            "token": {
                "colors": ["red"], "supertypes": [], "types": ["creature"],
                "subtypes": ["Bird"], "keywords": [{"keyword": "flying"}],
                "power": {"amount": "fixed", "value": 4},
                "toughness": {"amount": "fixed", "value": 4}
            }
        }]}]
    }]})];
    let ability = sourced_trigger(trigger, json!(effects), |trigger, effects| {
        trigger_event(
            &card(CardKind::Creature),
            trigger,
            TriggerBody::Effects(effects),
            None,
            0,
            &crate::compose::vars::VarIds::default(),
        )
    })
    .unwrap();
    assert_eq!(
        *ability.condition.pattern(),
        EventPattern::Dies {
            object: kir::Pred::source()
        }
    );
    assert_eq!(*ability.condition.pattern(), EventPattern::self_dies());
    assert!(matches!(
        ability.program.instructions.as_slice(),
        [Instruction::Kernel {
            node: kir::Node::Delayed {
                event: kir::DelayedEvent {
                    pattern: EventPattern::StepBegins {
                        step: mtg_contracts::BeginningStep::End,
                        active: kir::PlayerExpr::EachPlayer,
                    },
                    next_turn_only: false,
                    this_turn: false,
                },
                ..
            },
            source_block: 0,
        }]
    ));
}

/// CR 601.2c, 608.2c, 701.24c: a standalone declaration announces one
/// target. Its owner and the object moved both come from that announcement.
#[test]
fn declared_permanent_is_metadata_and_the_shuffle_reads_its_antecedent() {
    const RAW: &str =
        include_str!("../../../../tests/fixtures/cards/049d2e18-8fa9-44d9-8618-f675592cb624.json");
    let raw: serde_json::Value = serde_json::from_str(RAW).unwrap();
    let effects = raw["faces"][0]["result"]["abilities"][0]["effects"]
        .as_array()
        .unwrap();
    let (resolution, typed) = accounted(RAW, 0, None).unwrap();
    let _references = crate::references::install(&typed, resolution.block_refs(0).unwrap());
    let ast::Ability::Spell(spell) = &typed else {
        panic!("spell block");
    };
    let lower = |effects: &[ast::Sentence]| {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        append_effects(
            &mut program,
            effects,
            0,
            &mut BTreeMap::new(),
            Context::Spell,
            Scope::default(),
            &crate::compose::vars::VarIds::default(),
        )?;
        Ok::<_, Failure>(program)
    };
    // An edited copy keeps the account's entries where its nodes are unchanged.
    let decode = |effects: &[serde_json::Value]| {
        let copy = effects
            .iter()
            .map(ast::Sentence::deserialize)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        crate::references::copied_sentences(&spell.effects, copy)
    };
    let program = lower(&spell.effects).unwrap();
    assert_eq!(program.targets.len(), 1);
    assert!(!program.has_optional_targets());
    assert_eq!(
        program.instructions,
        [Instruction::act(
            kir::Verb::Move {
                what: kir::SetExpr::target(0),
                to: kir::Destination::OwnerLibraryShuffled,
            },
            0,
        )]
    );

    // The shuffle's "it" names the declared target, which this lowering
    // never announced.
    let failure = lower(&spell.effects[1..]).unwrap_err();
    assert_eq!(failure.reason, "operand:object:target:unbound");

    let mut optional = effects.to_vec();
    optional[0]["steps"][0]["what"]["upTo"] = json!(true);
    let failure = lower(&decode(&optional)).unwrap_err();
    assert_eq!(failure.reason, "verb:declare-target:mandatory_permanent");

    let mut controlled = effects.to_vec();
    controlled[0]["steps"][0]["optional"] = json!(true);
    let controlled = decode(&controlled);
    let peeled = control::peel(&controlled).unwrap();
    let mut program = lower(&peeled.sentences).unwrap();
    let resolution = resolution::Resolution::proved(
        serde_json::from_value(json!({
            "artifactKind": "oracle-resolution", "schemaVersion": 1, "faces": [],
        }))
        .unwrap(),
    );
    let site = control::Site {
        resolution: &resolution,
        index: 0,
        typed: &ast::Ability::deserialize(&raw["faces"][0]["result"]["abilities"][0]).unwrap(),
        context: Context::Spell,
        optional_placement: None,
        vars: &crate::compose::vars::VarIds::default(),
        trigger: None,
    };
    let failure = control::apply(&peeled, &site, &mut program.instructions, 0, |prefix| {
        Ok(lower(prefix)?.instructions)
    })
    .unwrap_err();
    assert_eq!(failure.path, "compose.control");
    assert_eq!(failure.reason, "empty_wrapped_range");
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

#[test]
fn a_step_watch_cannot_read_an_unbound_enclosing_event_object() {
    let wall =
        include_str!("../../../../tests/fixtures/cards/16128b90-9b81-476e-8999-3ef498728c39.json");
    let edited = edit_source(wall, |row| {
        let oracle =
            "Defender\nWhenever a creature you control blocks, destroy it at end of combat.";
        row["source"]["oracle_text"] = json!(oracle);
        let face = &mut row["faces"][0]["result"];
        face["abilities"][1]["trigger"]["what"] = json!({
            "ref": "filter",
            "filter": {"types": ["creature"], "control": "you"},
            "count": {"amount": "fixed", "value": 1}
        });
        face["lines"][1]["text"] = json!(oracle.lines().nth(1).unwrap());
        face["lines"][1]["ability"] = face["abilities"][1].clone();
    });
    let failure = lower_current(&edited).unwrap_err();
    assert_eq!(failure.path, "account");
    assert_eq!(failure.reason, "account:ref:unrepresented");
}

#[test]
fn typed_delayed_departure_requires_an_event_and_capture() {
    let lucius =
        include_str!("../../../../tests/fixtures/cards/fa726aac-f4ae-4e34-ac08-36c1f50215f3.json");
    let result = compile(CURRENT, lucius);
    assert!(
        matches!(&result, CompileResult::Unsupported { path, reason }
            if path == "account" && reason == "account:ref:ambiguous"),
        "{result:?}"
    );
    let row: serde_json::Value = serde_json::from_str(lucius).unwrap();
    let ast::Effect::CreateDelayedTrigger(delayed) = serde_json::from_value(
        row["faces"][0]["result"]["abilities"][1]["effects"][1]["steps"][0].clone(),
    )
    .unwrap() else {
        panic!("frozen departure trigger");
    };
    assert!(matches!(
        resolution_triggers::delayed(
            &delayed,
            Context::Triggered,
            1,
            &SpellProgram::instructions(SpellTiming::Instant),
            None,
            crate::operands::EventRoles::default(),
        ),
        Err(failure) if failure.unsupported && failure.path == "effects.steps" && failure.reason == "verb:create-delayed-trigger:departure_capture"
    ));
    for name in [
        "next_end_step_after_exile",
        "target_leaves_after_exiling_source",
    ] {
        assert!(serde_json::from_value::<kir::DelayedEvent>(json!({"at":name,"slot":0})).is_err());
    }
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

#[test]
fn spent_mana_symbols_require_their_own_condition() {
    let raw = card_fixture!("f074c0d0-8455-484d-ae75-820fdfbc4740");
    let archive = accepted_manifest(CURRENT).unwrap();
    lower(archive, raw).unwrap();
    let wrong_color = changed(raw, |row| {
        row["faces"][0]["result"]["abilities"][0]["effects"][1]["condition"]["mana"] =
            json!("green");
    });
    let failure = lower(archive, &wrong_color).unwrap_err();
    assert_eq!(failure.reason, "account:symbols:unread");

    let mut stray = edited_card(archive, &edit_source(raw, |_| {})).unwrap();
    let line = &mut stray.faces[0].1.lines[0];
    let condition = "/effects/1/condition";
    let start = line.node_starts[condition].unwrap();
    assert_eq!(&line.text[start..start + 3], "{U}");
    // Add an unread symbol to the action without shifting any recorded start.
    line.text.insert_str(line.text.len() - 1, " {U}");
    let Err(failure) = block_account::account(&stray) else {
        panic!("a matching symbol in the action went unread");
    };
    assert_eq!(failure.reason, "account:symbols:unread");
}

#[test]
fn self_entry_mana_reads_one_symbol_at_the_printed_condition_site() {
    let grotesque = lower_current(card_fixture!("20c8b03c-303d-4e19-96ec-3fabae843352")).unwrap();
    let condition = &grotesque.triggered[0].condition;
    assert_eq!(*condition.pattern(), EventPattern::self_enters());
    let paid = |color| kir::HistoryQuery::mana_spent(color).compare(kir::Cmp::AtLeast, 1.into());
    assert_eq!(condition.intervening_if(), Some(&paid(Color::B)));

    let plaxmanta = lower_current(card_fixture!("36780340-824d-420b-b41b-182f88d944de")).unwrap();
    let ability = &plaxmanta.triggered[1];
    assert_eq!(*ability.condition.pattern(), EventPattern::self_enters());
    assert!(ability.condition.intervening_if().is_none());
    let node = only_node(&ability.program);
    let kir::Node::If { condition, .. } = node else {
        panic!("missing resolving unless: {node:?}");
    };
    assert_eq!(
        *condition,
        kir::Cond::Not {
            condition: Box::new(paid(Color::G))
        }
    );

    let mut wrong_event = ability.condition.clone();
    let TriggerCondition::Event { pattern, .. } = &mut wrong_event;
    *pattern = EventPattern::other_creature_enters();
    let mut env = control_env(
        Context::Triggered,
        ability.functioning_zone,
        &[],
        Some(&wrong_event),
    );
    assert_eq!(
        kir::check(node, &env),
        Err(kir::KirError::Scope(
            "committed cast history requires a spell invocation".into()
        )),
    );
    env.context = Context::Activated;
    env.event = None;
    assert!(kir::check(node, &env).is_err());
}

#[test]
fn self_entry_mana_symbols_reject_doubled_or_unproved_subjects() {
    let raw = card_fixture!("20c8b03c-303d-4e19-96ec-3fabae843352");
    for (field, value) in [
        ("mana", json!("any")),
        (
            "comparison",
            json!({"op":"ge", "value":{"amount":"fixed", "value":2}}),
        ),
    ] {
        let edited = changed(raw, |row| {
            row["faces"][0]["result"]["abilities"][1]["condition"][field] = value;
        });
        assert_eq!(
            lower_current(&edited).unwrap_err().reason,
            "account:symbols:unread"
        );
    }
    let edited = changed(raw, |row| {
        row["faces"][0]["result"]["abilities"][1]["trigger"]["trigger"] = json!("dies");
    });
    assert_eq!(
        lower_current(&edited).unwrap_err().reason,
        "account:symbols:unread"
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

/// CR 608.2d, 701.20e: the neighbours of a library-prefix choice reject by
/// name. A private choice whose chosen cards and rest both stay in the
/// owner's library rejects as `private_library_split`: the partition would
/// reach a seat that remembered one of those cards' positions (CR 401.4).
#[test]
fn library_prefix_choices_reject_their_neighbours() {
    fn effects(row: &mut serde_json::Value) -> &mut Vec<serde_json::Value> {
        row["faces"][0]["result"]["abilities"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|a| {
                let first = &a["effects"][0]["steps"][0]["effect"];
                first == "look-at" || first == "reveal"
            })
            .unwrap()["effects"]
            .as_array_mut()
            .unwrap()
    }
    let rejects = |raw: &str, change: &dyn Fn(&mut Vec<serde_json::Value>), wanted: &str| {
        assert_eq!(rejection(&changed(raw, |row| change(effects(row)))), wanted);
    };
    // One card on top of your library and the rest on the bottom.
    rejects(
        STOCK_UP,
        &|e| {
            e[1]["steps"][0]["steps"][0]["to"] =
                json!({"zone": "library", "owner": "your", "position": "top"});
        },
        "compose.inspection:private_library_split",
    );
    // A random pool member is not the chooser's selection.
    rejects(
        STOCK_UP,
        &|e| e[1]["steps"][0]["steps"][0]["what"]["random"] = json!(true),
        "verb:look-at:selection",
    );
    // No count to choose.
    rejects(
        STOCK_UP,
        &|e| e[1]["steps"][0]["steps"][0]["what"]["count"] = json!({"amount": "fixed", "value": 0}),
        "verb:look-at:fixed_positive_count",
    );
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

/// CR 701.23a: a search alone in its sentence joins only a plain next
/// sentence that begins with its reveal or move. A conditional or a
/// non-move next sentence leaves the search without its run, so the card
/// rejects instead of moving the found cards.
#[test]
fn a_search_joins_only_a_plain_next_sentence_that_moves_its_cards() {
    const LOTUSLIGHT_DANCERS: &str =
        include_str!("../../../../tests/fixtures/cards/83c8f1ca-194e-4cb6-9d5f-029133c1edbc.json");
    fn next(row: &mut serde_json::Value) -> &mut serde_json::Value {
        &mut row["faces"][0]["result"]["abilities"][1]["effects"][1]
    }
    assert!(matches!(
        compile(CURRENT, LOTUSLIGHT_DANCERS),
        CompileResult::Lowered { .. }
    ));
    let rejects = |raw: &EditedSource, wanted: &str| {
        let result = compile(CURRENT, raw);
        assert!(
            matches!(&result, CompileResult::Unsupported { reason, .. } if reason == wanted),
            "{result:?}"
        );
    };
    // "If it is a permanent card, put those cards ...": the condition keeps
    // the sentences apart, so the search has no move of its found cards.
    rejects(
        &changed(LOTUSLIGHT_DANCERS, |row| {
            let next = next(row);
            next["condition"] = json!({"condition": "is-filter", "what": {"ref": "it"},
                "filter": {"cls": "card", "permanent": true}});
            next["conditionKind"] = json!("if");
        }),
        "verb:search:found_cards",
    );
    // A substituted draw lacks any printed action in the certified sentence.
    rejects(
        &changed(LOTUSLIGHT_DANCERS, |row| {
            next(row)["steps"][0] = json!({"effect": "draw", "who": {"player": "you"},
                "amount": {"amount": "fixed", "value": 1}});
        }),
        "account:printed:action:/effects/1/steps/0",
    );
}

/// CR 608.2c: "the rest" of a revealed prefix follows the selection from
/// among it; a rest printed before the selection has no producer.
#[test]
fn the_rest_of_a_reveal_needs_an_earlier_selection_from_among_it() {
    let raw = changed(GRISLY_SALVAGE, |row| {
        row["faces"][0]["result"]["abilities"][0]["effects"]
            .as_array_mut()
            .unwrap()
            .swap(1, 2);
    });
    assert!(matches!(
        compile(CURRENT, &raw),
        CompileResult::Unsupported { ref path, ref reason }
            if path == "account" && reason == "account:rest:group"
    ));
}

const CULTIVATE: &str =
    include_str!("../../../../tests/fixtures/cards/8b755881-a72d-4e21-a369-d2924eb4585a.json");

/// CR 608.2c, 701.23a: "put one onto the battlefield tapped and the other
/// into your hand" selects one of the found cards, then moves the rest; "the
/// other" printed before "one" has no selection to be the rest of.
#[test]
fn the_rest_of_a_search_needs_an_earlier_selection_from_among_it() {
    assert!(matches!(
        compile(CURRENT, CULTIVATE),
        CompileResult::Lowered { .. }
    ));
    let members = |row: &mut serde_json::Value| {
        row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][2]["steps"]
            .as_array_mut()
            .unwrap()
            .swap(0, 1);
    };
    assert!(matches!(
        compile(CURRENT, &changed(CULTIVATE, members)),
        CompileResult::Unsupported { ref path, ref reason }
            if path == "account" && reason == "account:rest:group"
    ));
}

/// Scryfall's `keywords` list: absent is not empty. The intrinsic-keyword
/// account cannot witness the AST's keywords without a list, the triggered
/// account reads an absent list as naming none, and a null list is malformed
/// source rather than either (CR 702.1).
#[test]
fn absent_source_keywords_stay_distinct_from_empty() {
    let without = |raw: &str| {
        changed(raw, |row| {
            row["source"].as_object_mut().unwrap().remove("keywords");
        })
    };
    let listed =
        |raw: &str, list: serde_json::Value| changed(raw, |row| row["source"]["keywords"] = list);
    fn lowered<'a>(raw: impl Into<Fixture<'a>>) -> bool {
        matches!(compile(CURRENT, raw), CompileResult::Lowered { .. })
    }
    // Intrinsic account: an empty list lowers, an absent one rejects.
    for raw in [STRIP, PIE] {
        assert!(lowered(raw));
        assert!(lowered(&listed(raw, json!([]))));
        assert!(matches!(
            compile(CURRENT, &without(raw)),
            CompileResult::Unsupported { ref path, ref reason }
                if path == "source.keywords" && reason == "keyword list differs from the AST"
        ));
    }
    // Triggered account: absent and empty both leave the printed trigger
    // unlisted and reject at that trigger, never at the absent list.
    for raw in [JADE_AVENGER, THOR_ODINSON] {
        assert!(lowered(raw));
        let absent = format!("{:?}", compile(CURRENT, &without(raw)));
        let empty = format!("{:?}", compile(CURRENT, &listed(raw, json!([]))));
        assert_eq!(absent, empty);
        assert!(absent.contains("path: \"keyword\""), "{absent}");
    }
    // A null list is neither.
    for raw in [STRIP, JADE_AVENGER] {
        let null = compile(CURRENT, &listed(raw, serde_json::Value::Null));
        assert!(matches!(null, CompileResult::Invalid { .. }), "{null:?}");
    }
}

/// CR 608.2c: "it" after a token creation names that step's tokens only when
/// the creation is the instruction just before it. Wild Hypothesis's account
/// names the creation for "put X +1/+1 counters on it"; with a life gain
/// lowered between them (a step that moves and introduces nothing), the read
/// stays a located rejection rather than a guess.
#[test]
fn a_step_result_whose_producer_is_not_the_preceding_instruction_rejects() {
    const RAW: &str =
        include_str!("../../../../tests/fixtures/cards/2e56507d-af77-47c8-a29a-410cf14cfe20.json");
    let (resolution, mut typed) = accounted(RAW, 0, None).unwrap();
    let lower = |typed: &ast::Ability| {
        let _references = crate::references::install(typed, resolution.block_refs(0).unwrap());
        let ast::Ability::Spell(spell) = typed else {
            panic!("spell block");
        };
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        append_effects(
            &mut program,
            &spell.effects,
            0,
            &mut BTreeMap::new(),
            Context::Spell,
            Scope::default(),
            &crate::compose::vars::VarIds::default(),
        )
    };
    lower(&typed).unwrap();
    let ast::Ability::Spell(spell) = &mut typed else {
        panic!("spell block");
    };
    spell.effects[0].steps.push(
        ast::Effect::deserialize(json!({"effect": "gain-life", "who": {"player": "you"},
            "amount": {"amount": "fixed", "value": 2}}))
        .unwrap(),
    );
    let failure = lower(&typed).unwrap_err();
    assert_eq!(
        crate::coverage::reason_code(&failure.path, &failure.reason, None),
        "operand:object:step_result"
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
    // CR 725.3: "if you're the monarch" on Throne Warden's trigger, Dawnglade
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

#[test]
fn keleth_commander_attack_clause_lowers_with_event_time_control() {
    const KELETH: &str =
        include_str!("../../../../tests/fixtures/cards/6df7f4b4-a3a8-44d0-845f-84304bf6a3f8.json");
    let failure = lower_current(KELETH).unwrap_err();
    assert_eq!(failure.reason, "keyword:partner");
    // CR 903.3d. Check the exact trigger and its body on their own.
    let clause = edit_source(KELETH, |row| {
        let face = &mut row["faces"][0]["result"];
        let line = face["lines"][0].clone();
        face["lines"] = json!([line]);
        face["abilities"] = json!([line["ability"]]);
        row["source"]["oracle_text"] = line["text"].clone();
    });
    let definition = lower_current(&clause).unwrap();
    let [ability] = definition.triggered.as_slice() else {
        panic!("expected one commander trigger");
    };
    let EventPattern::Attacks {
        attacker,
        defender: None,
    } = ability.condition.pattern()
    else {
        panic!("expected an attack");
    };
    assert!(attacker.0.contains(&Atom::CommanderOf {
        player: PlayerExpr::EachPlayer,
    }));
    assert!(attacker.0.contains(&Atom::ControlledBy {
        player: PlayerExpr::you(Context::Triggered),
    }));
    let [instruction] = ability.program.instructions.as_slice() else {
        panic!("one instruction");
    };
    assert!(matches!(
        instruction.verb().and_then(Verb::sole_counter_part),
        Some(kir::CounterPart {
            on: SetExpr::One {
                object: Ref::EventObject {
                    role: kir::EventObjectRole::Attacked
                }
            },
            counter: kir::CounterKind::PlusOnePlusOne,
            ..
        })
    ));
}

#[test]
fn nakia_commander_entry_clause_lowers_with_its_controllers_designation() {
    const NAKIA: &str =
        include_str!("../../../../tests/fixtures/cards/3f2ab9ff-10b8-494a-be7a-2fce172f62a3.json");
    // The whole card lowers: "target creature or Vehicle" takes its
    // counters whether or not the Vehicle is a creature (CR 122.1).
    lower_current(NAKIA).unwrap();
    // CR 903.3d. Keep Reach and the exact commander entry clause.
    let clause = edit_source(NAKIA, |row| {
        let source = row["source"]["oracle_text"].as_str().unwrap();
        row["source"]["oracle_text"] = source.lines().take(2).collect::<Vec<_>>().join("\n").into();
        let face = &mut row["faces"][0]["result"];
        face["lines"].as_array_mut().unwrap().truncate(2);
        face["abilities"].as_array_mut().unwrap().truncate(2);
    });
    let definition = lower_current(&clause).unwrap();
    let [ability] = definition.triggered.as_slice() else {
        panic!("expected one commander trigger");
    };
    assert_eq!(
        ability.condition.pattern(),
        &EventPattern::Enters {
            object: Pred(vec![Atom::CommanderOf {
                player: PlayerExpr::you(Context::Triggered)
            }]),
        }
    );
    assert!(matches!(ability.program.instructions.as_slice(),
        [Instruction::Kernel { node: kir::Node::Do(Verb::SetDesignation {
            designation: kir::PlayerDesignation::Monarch, holder,
        }), .. }] if holder.is_you()
    ));
}

/// CR 903.3b-c: the physical-card designation lookup cannot represent
/// the components of a melded or merged permanent.
#[test]
fn composite_commander_sources_keep_located_admission_rejections() {
    let cases = [
        (
            include_str!(
                "../../../../tests/fixtures/cards/bce7e45d-b2c5-43aa-91a6-3a3c24f30850.json"
            ),
            "layout:meld",
        ),
        (
            include_str!(
                "../../../../tests/fixtures/cards/e9137b54-3464-4f57-95e3-f94bf2ac854e.json"
            ),
            "layout:mutate",
        ),
    ];
    for (raw, reason) in cases {
        let failure = lower_current(raw).unwrap_err();
        assert_eq!(failure.path, "source.layout");
        assert_eq!(failure.reason, reason);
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

#[test]
fn value_choice_without_its_reader_or_printed_choice_rejects() {
    fn steps(row: &mut serde_json::Value, block: usize) -> &mut serde_json::Value {
        &mut row["faces"][0]["result"]["abilities"][0]["effects"][block]["steps"][0]
    }
    let unread = |raw| {
        changed(raw, |row| {
            let what = &mut steps(row, 1)["what"]["filter"];
            what.as_object_mut().unwrap().remove("chosenType");
        })
    };
    for (raw, expected) in [
        // A choice no later step reads is not performed (CR 608.2c).
        (unread(CREEPING_RENAISSANCE), "verb:choose-value:unlowered"),
        (unread(WORLD_QUELLER), "verb:choose-value:unlowered"),
        // A printed "may" with a mandatory AST choice leaves "If you do"
        // linked to no decision (CR 608.2d).
        (
            changed(WORLD_QUELLER, |row| {
                steps(row, 0).as_object_mut().unwrap().remove("optional");
            }),
            "account:account_decision_unlinked",
        ),
    ] {
        assert_eq!(rejection(&raw), expected);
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

/// CR 608.2d: a choice the instruction domain cannot express rejects
/// instead of lowering part of it.
#[test]
fn instruction_choice_neighbours_reject() {
    let rejects = |change: fn(&mut serde_json::Value)| {
        let raw = changed(TOILS_OF_NIGHT_AND_DAY, |row| {
            change(&mut row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0])
        });
        lower(accepted_manifest(CURRENT).unwrap(), &raw).unwrap_err()
    };
    // Options that announce two different targets: the printed text has
    // one, so the account rejects before the lowerer's own guard.
    let failure = rejects(|choice| choice["options"][1]["what"]["selectionId"] = json!("line:0:9"));
    assert_eq!(failure.reason, "account:other:ambiguous-target");
    // One option is no choice.
    let failure = rejects(|choice| {
        choice["options"].as_array_mut().unwrap().pop();
    });
    assert_eq!(
        (failure.path.as_str(), failure.reason.as_str()),
        ("effects.steps", "verb:choice:options")
    );
    // Another player chooses: not the printed chooser.
    let failure = rejects(|choice| choice["who"] = json!({"player": "opponent"}));
    assert_eq!(failure.path, "account");
}

/// Respells an attachment word throughout a row's printed text and AST.
fn respell(value: &mut serde_json::Value, from: &str, to: &str) {
    match value {
        serde_json::Value::String(s) if s == from => *s = to.into(),
        serde_json::Value::String(s) => {
            let capital = |w: &str| w[..1].to_uppercase() + &w[1..];
            *s = s.replace(&capital(from), &capital(to));
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|v| respell(v, from, to)),
        serde_json::Value::Object(fields) => fields.values_mut().for_each(|v| respell(v, from, to)),
        _ => {}
    }
}

/// CR 301.5, 303.4: "equipped" names an Equipment's host and "enchanted" an
/// Aura's. The lowered scope reads only the source's attachment, so a static
/// whose word names the other kind rejects instead of lowering.
#[test]
fn attachment_words_name_the_sources_own_kind() {
    const STALACTITE: &str =
        include_str!("../../../../tests/fixtures/cards/1c169307-71f5-4679-8b5a-d60c1109b9db.json");
    const ENSOUL: &str =
        include_str!("../../../../tests/fixtures/cards/02628058-c9d8-4265-afd1-3fb697ec89f7.json");
    for (raw, from, to) in [
        (STALACTITE, "equipped", "enchanted"),
        (ENSOUL, "enchanted", "equipped"),
    ] {
        assert!(lower_current(raw).is_ok(), "{from}");
        let edited = changed(raw, |row| {
            respell(&mut row["source"]["oracle_text"], from, to);
            respell(&mut row["faces"][0]["result"], from, to);
        });
        assert_eq!(
            lower_current(&edited).unwrap_err().reason,
            "static:attachment-kind",
            "{from}"
        );
    }
}

/// CR 301.5, 303.4: a trigger's "equipped/enchanted" subject is the host of
/// the source's own attachment kind. An Equipment's "enchanted" subject and
/// an Aura's "equipped" one reject at the subject; a multi-subtype source
/// (Lead Pipe, a Clue Equipment) waits on the executable tier's sole-subtype
/// row.
#[test]
fn trigger_host_subjects_name_the_sources_own_kind() {
    const LOST_JITTE: &str =
        include_str!("../../../../tests/fixtures/cards/a9d72f78-2ab5-4e2e-ab7b-ef875e0a0609.json");
    const FAVOR_OF_THE_WOODS: &str =
        include_str!("../../../../tests/fixtures/cards/285ba9af-bdb8-4b31-b0c5-59aa40d4e3e9.json");
    const LEAD_PIPE: &str =
        include_str!("../../../../tests/fixtures/cards/ed2ef95e-8851-4226-9c63-4c19ea323b82.json");
    for (raw, from, to) in [
        (LOST_JITTE, "equipped", "enchanted"),
        (FAVOR_OF_THE_WOODS, "enchanted", "equipped"),
    ] {
        assert!(lower_current(raw).is_ok(), "{from}");
        let edited = changed(raw, |row| {
            respell(&mut row["source"]["oracle_text"], from, to);
            respell(&mut row["faces"][0]["result"], from, to);
        });
        let failure = lower_current(&edited).unwrap_err();
        assert_eq!(
            (failure.path.as_str(), failure.reason.as_str()),
            ("trigger.what", "host_without_attachment"),
            "{from}"
        );
    }
    let failure = lower_current(LEAD_PIPE).unwrap_err();
    assert_eq!(
        (failure.path.as_str(), failure.reason.as_str()),
        ("trigger.what", "host_with_other_subtypes")
    );
    // Farrel's Mantle: "Whenever enchanted creature attacks and isn't
    // blocked, its controller may have it deal damage …". "It" is the
    // creature that attacked (CR 603.2), which the event names with no
    // object role; the host words alone do not prove it after a reattach.
    let failure = lower_current(card_fixture!("ffae3ff4-67f7-4e41-b166-c63f88c7aa08")).unwrap_err();
    assert_eq!(
        (failure.path.as_str(), failure.reason.as_str()),
        ("account", "account:ref:unrepresented")
    );
}

#[test]
fn an_ordinary_trigger_antecedent_requires_a_checked_amount() {
    const NEST: &str =
        include_str!("../../../../tests/fixtures/cards/1f21cf59-6390-44b4-ab2e-ef290dfd8c85.json");
    let missing = edit_source(NEST, |row| {
        let text =
            "When this enchantment enters, create that many 1/1 black Insect creature tokens.";
        row["source"]["oracle_text"] = json!(text);
        let result = &mut row["faces"][0]["result"];
        result["abilities"][0]["trigger"] = json!({
            "trigger": "enters",
            "what": {"ref": "this", "noun": "enchantment"}
        });
        result["lines"][0]["text"] = json!(text);
        result["lines"][0]["ability"] = result["abilities"][0].clone();
    });
    let CompileResult::Unsupported { path, reason } = compile(CURRENT, &missing) else {
        panic!("entry unexpectedly supplied an amount");
    };
    assert_eq!(path, "operand");
    assert_eq!(reason, "operand:amount:quantity_event_unavailable");
}

/// CR 608.2c: an inspection's body is a new sequence, so a step it takes in
/// that reads an earlier step's result would silently read a different step.
/// The fold rejects it; a body that reads no step result folds.
#[test]
fn inspection_fold_rejects_a_moved_step_read() {
    let you = json!({"player": "is", "who": {"ref": "controller", "role": "ability_controller"}});
    let node = |value: serde_json::Value| serde_json::from_value::<kir::Node>(value).unwrap();
    let draw = node(
        json!({"do": {"verb": "draw", "player": you, "amount": {"amount": "fixed", "value": "1"}}}),
    );
    let gain = node(
        json!({"do": {"verb": "gain_life", "player": you, "amount": {"amount": "fixed", "value": "1"}}}),
    );
    let untap_drawn = node(json!({"do": {"verb": "untap", "what": {"set": "pool",
        "pool": {"ref": "step_result", "role": "objects", "step": 0}}}}));
    let inspect = node(
        json!({"inspect": {"var": 0, "viewer": you, "visibility": "private",
        "source": {"from": "library_top", "player": you, "count": 1}, "body": {"seq": []}}}),
    );
    let mill = node(
        json!({"do": {"verb": "move", "what": {"set": "revealed", "var": 0, "filter": []},
        "to": {"to": "owner_graveyard"}}}),
    );
    let mut moved = kir::Node::Seq(vec![
        draw.clone(),
        inspect.clone(),
        gain.clone(),
        untap_drawn,
        mill.clone(),
    ]);
    let failure = super::inspection::fold_node(&mut moved).unwrap_err();
    assert!(
        format!("{failure:?}").contains("readdressed_step"),
        "{failure:?}"
    );
    let mut kept = kir::Node::Seq(vec![draw, inspect, gain, mill]);
    super::inspection::fold_node(&mut kept).unwrap();
    let kir::Node::Seq(members) = &kept else {
        unreachable!()
    };
    assert!(matches!(&members[..], [_, kir::Node::Inspect { body, .. }]
        if matches!(body.as_ref(), kir::Node::Seq(inner) if inner.len() == 2)));
}

#[test]
fn retarget_rejects_a_spell_or_ability_without_needing_an_earlier_fence() {
    let fixture =
        include_str!("../../../../tests/fixtures/cards/74a7d880-5a49-412b-af4d-0b4cdb8453ee.json");
    let edited = edit_source(fixture, |row| {
        let text = "You may choose new targets for target spell or ability.";
        row["source"]["oracle_text"] = text.into();
        let result = &mut row["faces"][0]["result"];
        let mut ability = result["abilities"][0].clone();
        ability["effects"][0]["steps"][0]["what"]["filter"] =
            json!({"allOf": [{"anyOf": [{"cls": "spell"}, {"cls": "ability"}]}]});
        result["abilities"][0] = ability.clone();
        result["lines"][0]["ability"] = ability;
        result["lines"][0]["text"] = text.into();
    });
    let result = compile(CURRENT, &edited);
    assert!(
        matches!(result, CompileResult::Unsupported { ref reason, .. }
            if reason == "verb:retarget:operand:spell_only"),
        "{result:?}"
    );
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

#[test]
fn a_move_replacement_rejects_subjects_without_an_announced_identity() {
    fn replacement(node: &serde_json::Value) -> Option<&serde_json::Value> {
        match node {
            serde_json::Value::Object(fields) => {
                if fields.get("effect").and_then(serde_json::Value::as_str)
                    == Some("create-replacement")
                {
                    return Some(node);
                }
                fields.values().find_map(replacement)
            }
            serde_json::Value::Array(children) => children.iter().find_map(replacement),
            _ => None,
        }
    }

    for (raw, reason) in [
        (
            move_rule_fixture!("762f891e-5d88-42b0-8abf-c69f3421011b"),
            "move_subject:damage_result",
        ),
        (
            move_rule_fixture!("c7ecaa1a-fbf7-436b-a1c9-d7810b0dc5dc"),
            "move_subject:characteristics",
        ),
        (
            move_rule_fixture!("92d6af2f-728e-4e41-87cb-5c90878a2f2f"),
            "move_subject:conditional",
        ),
        (
            move_rule_fixture!("53987a39-c18c-4c13-b1ea-fd1b2a369f9e"),
            "move_destination:missing",
        ),
    ] {
        let row: serde_json::Value = serde_json::from_str(raw).unwrap();
        let node = replacement(&row["faces"][0]["result"]["abilities"]).unwrap();
        let ast::Effect::CreateReplacement(effect) = serde_json::from_value(node.clone()).unwrap()
        else {
            panic!("expected replacement");
        };
        assert!(matches!(rules::move_exile(&effect), Err(actual) if actual == reason));
        let result = compile(CURRENT, raw);
        assert!(
            matches!(result, CompileResult::Unsupported { .. }),
            "{result:?}"
        );
    }
}

#[test]
fn an_installed_move_cannot_choose_among_multiple_antecedents_or_slots() {
    let faunsbane = move_rule_fixture!("b707c131-de13-4d4d-839d-b9f47d62f090");
    let unnatural = move_rule_fixture!("597d1dce-67e8-4c37-9781-eeaeb7c2d7b7");
    let full = compile(CURRENT, faunsbane);
    assert!(
        matches!(&full, CompileResult::Unsupported { path, reason }
            if path == "account" && reason == "account:vocabulary:effect=create-role"),
        "{full:?}"
    );
    let full = compile(CURRENT, unnatural);
    assert!(
        matches!(&full, CompileResult::Unsupported { path, reason }
            if path == "account" && reason == "account:ref:ambiguous"),
        "{full:?}"
    );

    // Read Faunsbane's unchanged replacement in the two-creature fight scope,
    // independently of its earlier Role and sacrifice-cost admission.
    let faunsbane: serde_json::Value = serde_json::from_str(faunsbane).unwrap();
    let other: serde_json::Value = serde_json::from_str(unnatural).unwrap();
    let fight = other["faces"][0]["result"]["abilities"][1]["effects"][0].clone();
    let replace = faunsbane["faces"][0]["result"]["abilities"][1]["effects"][1].clone();
    let Err(failure) = accounted(unnatural, 1, Some(vec![fight, replace])) else {
        panic!("a type-only reference must not choose one of two creatures");
    };
    assert_eq!(failure.path, "account");
    assert_eq!(failure.reason, "account:ref:ambiguous");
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

const THE_GAFFER: &str =
    include_str!("../../../../tests/fixtures/cards/a177295e-3b58-4e46-a1cb-fc003a7a0848.json");
const LASTING_TARFIRE: &str =
    include_str!("../../../../tests/fixtures/cards/ff5502d2-37f5-4ad5-bee2-3a03ec973268.json");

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

/// CR 603.4: the search projection drops counter placements, so a trigger
/// condition reading one never earns Search, nested or not. The Gaffer's own
/// condition over life gained keeps the tier it earns.
#[test]
fn unsampled_history_conditions_never_earn_search() {
    use kir::{Cond, ExecutionTier, unqualified};
    fn condition(d: &mut Definition) -> &mut Option<kir::Cond> {
        let TriggerCondition::Event { intervening_if, .. } = &mut d.triggered[0].condition;
        intervening_if
    }
    let lowered = |raw| {
        let CompileResult::Lowered { definition } = compile(CURRENT, raw) else {
            panic!("fixture must lower");
        };
        definition
    };
    let read = |d: &Definition| unqualified(d, ExecutionTier::Search).unwrap().1;
    let gaffer = lowered(THE_GAFFER);
    assert!(!read(&gaffer), "a sampled history read earns Search");
    let placed = condition(&mut lowered(LASTING_TARFIRE)).clone().unwrap();
    for read_placement in [
        placed.clone(),
        Cond::Not {
            condition: Box::new(placed.clone()),
        },
        Cond::All {
            conditions: vec![
                condition(&mut gaffer.clone()).clone().unwrap(),
                Cond::Not {
                    condition: Box::new(placed.clone()),
                },
            ],
        },
    ] {
        let mut changed = gaffer.clone();
        *condition(&mut changed) = Some(read_placement);
        assert!(read(&changed), "a counter placement must keep Search out");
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

const ELANOR_GARDNER: &str =
    include_str!("../../../../tests/fixtures/cards/ad4c39d6-a8b3-4dd9-816d-09761fc9651d.json");
const DETECTIVES_SATCHEL: &str =
    include_str!("../../../../tests/fixtures/cards/e4ecfccd-b8b4-4b18-b989-30de79b4971e.json");

/// CR 701.21a: "if you've sacrificed an artifact this turn" is the
/// controller's sacrifice existence this turn over the permanent's last
/// battlefield appearance; every other sacrificer, window and count refuses.
/// Both printed readers lower whole and never earn Search.
#[test]
fn sacrifice_history_lowers_only_your_sacrifice_this_turn() {
    let lower = |value| {
        let clause = ast::Condition::deserialize(value).unwrap();
        turn_facts::lower(&clause, &|what| unsupported("abilities.condition", what))
    };
    let archive = json!({
        "condition": "player-action-history", "who": {"player": "you"},
        "action": {"action": "sacrifice", "what": {"types": ["artifact"]}},
        "comparison": {"op": "ge", "value": {"amount": "fixed", "value": 1}},
        "during": "this-turn"
    });
    let check = lower(archive.clone()).unwrap().unwrap();
    assert_eq!(check.query.window, kir::HistoryWindow::Turn);
    assert_eq!(check.query.player, kir::HistoryPlayer::Controller);
    assert_eq!(check.query.aggregate, kir::HistoryAggregate::Exists {});
    assert_eq!(
        check.query.event,
        kir::HistoryEvent::Sacrifice {
            object: Pred(vec![kir::Atom::Type {
                kind: CardKind::Artifact
            }])
        }
    );
    assert_eq!((check.cmp, check.value), (kir::Cmp::AtLeast, 1.into()));

    for (path, value, reason) in [
        ("/who/player", json!("an-opponent"), "sacrificer"),
        ("/during", json!("last-turn"), "sacrifice_window"),
        ("/comparison/value/value", json!(2), "sacrifice_count"),
        ("/comparison/op", json!("eq"), "sacrifice_count"),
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

    for raw in [ELANOR_GARDNER, DETECTIVES_SATCHEL] {
        let CompileResult::Lowered { definition } = compile(CURRENT, raw) else {
            panic!("fixture must lower");
        };
        let (_, unqualified) = kir::unqualified(&definition, kir::ExecutionTier::Search).unwrap();
        assert!(
            unqualified,
            "{}: a sacrifice read keeps Search out",
            definition.name
        );
    }
}

/// CR 113.7, 608.2c: a triggered removal of counters acts on its own source
/// only. Reluctant Dounguard's "remove a -1/-1 counter from this creature"
/// lowers; read as "it" (the creature that entered), as "each creature you
/// control" or as "all -1/-1 counters", it is refused.
#[test]
fn a_triggered_counter_removal_admits_only_its_source() {
    const DOUNGUARD: &str =
        include_str!("../../../../tests/fixtures/cards/162dcfa0-36e4-41cd-8322-08e810ff04d4.json");
    lower_current(DOUNGUARD).unwrap();
    let one = json!({"amount": "fixed", "value": 1});
    for (from, count) in [
        (json!({"ref": "it"}), one.clone()),
        (
            json!({"ref": "each", "filter": {"types": ["creature"], "control": "you"}}),
            one,
        ),
        (json!({"ref": "this", "noun": "creature"}), json!("all")),
    ] {
        let edited = edit_source(DOUNGUARD, |row| {
            let result = &mut row["faces"][0]["result"];
            let step = &mut result["abilities"][1]["effects"][0]["steps"][0];
            assert_eq!(step["effect"], "remove-counters");
            step["from"] = from.clone();
            step["count"] = count.clone();
            result["lines"][1]["ability"] = result["abilities"][1].clone();
        });
        assert_eq!(
            lower_current(&edited).unwrap_err().reason,
            "verb:remove-counters:counter_kind_or_amount",
            "{from} {count}"
        );
    }
}

// CAP-54 cell 1 (CR 105.4, 608.2d): "becomes the color of your choice" asks
// for one colour as the effect is made and saves it in the one setter.
const TIDAL_VISIONARY: &str =
    include_str!("../../../../tests/fixtures/cards/8fc72080-8d4d-427d-ae30-065bc8ee9a28.json");
const DISTORTING_LENS: &str =
    include_str!("../../../../tests/fixtures/cards/9c9579c5-7edf-41ca-8595-713ca9245576.json");

#[test]
fn a_colour_of_your_choice_is_one_choice_read_by_its_setter() {
    use kir::{Change, ChoiceDomain, ColorsValue, Node, SetExpr, Until, ValueDomain, Verb};
    for raw in [TIDAL_VISIONARY, DISTORTING_LENS] {
        let definition = composed(raw);
        let Node::Choose {
            var,
            chooser,
            domain:
                ChoiceDomain::Value {
                    kind:
                        ValueDomain::Colors {
                            minimum: 1,
                            maximum: 1,
                        },
                },
            body,
        } = only_node(&definition.activated[0].program)
        else {
            panic!("{:?}", definition.activated[0].program);
        };
        assert!(chooser.decider().is_some_and(PlayerExpr::is_you));
        let Node::Do(Verb::Continuous {
            what: SetExpr::One { .. },
            changes,
            until: Until::EndOfTurn,
        }) = body.as_ref()
        else {
            panic!("{body:?}");
        };
        assert_eq!(
            changes.as_slice(),
            [Change::SetColors {
                colors: ColorsValue::Chosen { var: *var }
            }]
        );
        executes_only(&definition);
    }
}
