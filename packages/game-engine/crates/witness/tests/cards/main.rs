mod ability_loss;
mod activation_bans;
mod activation_costs;
mod actuals;
mod antecedents;
mod attachments;
mod attack_costs;
mod card_movement;
mod cast_prohibitions;
mod changeling;
mod characteristic_pt;
mod chosen_colour;
mod coin_flips;
mod colour_counts;
mod combat_history;
mod combat_restrictions;
mod committed_event_roles;
mod continuous;
mod control;
mod costs;
mod counted_amounts;
mod counted_conditions;
mod counted_results;
mod counter_regeneration;
mod counters;
mod created_capture;
mod cross_zone_targets;
mod damage_sources;
mod damage_triggers;
mod detain;
mod dice_and_random_picks;
mod end_of_combat;
mod entry_color_mana;
mod entry_costs;
mod entry_replacements;
mod entry_x;
mod evaluated_moves;
mod evasion;
mod evasion_rules;
mod face_down;
mod grammar_batch_two;
mod granted_activated;
mod granted_cast_keywords;
mod granted_triggered;
mod history_operand;
mod host_events;
mod impulse_draw;
mod installed_move_replacement;
mod installed_rules;
mod keywords;
mod lasting_durations;
mod lasting_setters;
mod library;
mod library_exile_until;
mod mana_production;
mod mana_spent;
mod modal_double_faced;
mod mode_results;
mod move_replacements;
mod moved_conditions;
mod moved_reads;
mod multicolored_casts;
mod names;
mod nested_results;
mod next_step_permissions;
mod next_turn_durations;
mod noncreature_counters;
mod noncreature_recipients;
mod payment_advice;
mod per_part_counters;
mod per_part_damage;
mod per_player;
mod per_player_amounts;
mod permanent_copies;
mod permanents_mana;
mod phase_out;
mod planeswalker;
mod player_activation_bans;
mod player_condition_bindings;
mod player_counts;
mod player_rules;
mod r7_event_cut;
mod r7_grammar_batch_two;
mod ref_salience;
mod removal_wipes;
mod repeat_process;
mod replacement_prevention;
mod replacements;
mod resolution_cast;
mod resolution_moves;
mod retarget;
mod reveal_until;
mod sagas;
mod search_projection;
mod simultaneous_sets;
mod source_copies;
mod source_exclusion;
mod source_host;
mod source_pronouns;
mod spell_copy_rows;
mod split;
mod step_results;
mod subtype_pump;
mod target_operands;
mod token_controllers;
mod token_creation;
mod token_entry;
mod transform_adventure;
mod triggers;
mod turn_history;
mod verb_operands;
mod votes;
mod ward;

fn checked_decision_labels(
    game: &mtg_core::testkit::Game,
    choice: &mtg_core::testkit::Decision<mtg_core::testkit::Rules>,
) -> mtg_core::testkit::Observation {
    use mtg_core::testkit::*;

    let observe = |game: &Game| match game.observe(choice.player, Budget::unlimited()) {
        QueryResult::Complete(QueryValue::Observation(seen)) => seen,
        _ => panic!("decision observation unavailable"),
    };
    let seen = observe(game);
    let decision = seen.decision.as_ref().unwrap();
    assert_eq!(decision.shape, choice.shape);
    assert_eq!(decision.candidates.len(), choice.candidates.len());
    assert_eq!(
        seen.decision_context.as_ref().unwrap().candidates.len(),
        choice.candidates.len()
    );
    let mut restored = restore_snapshot(game, &game.snapshot().unwrap());
    assert_eq!(observe(&restored), seen);
    assert_eq!(Driver::request(&mut restored, 1), *choice);
    seen
}

/// Build a checked private two-face fixture from already lowered faces.
/// The composite source and provenance belong only to the runtime test.
fn pair_faces(
    layout: mtg_contracts::FaceLayout,
    mut front: mtg_contracts::Definition,
    mut back: mtg_contracts::Definition,
) -> mtg_contracts::Definition {
    use mtg_contracts::{FaceLayout, sha256};
    use serde_json::{Value, json};

    let mut source: Value = serde_json::from_str(&front.provenance.source_json).unwrap();
    let back_source: Value = serde_json::from_str(&back.provenance.source_json).unwrap();
    let printed_back = if back_source["card_faces"].is_array() {
        back_source["card_faces"][1].clone()
    } else {
        back_source
    };
    let identity: std::collections::BTreeSet<_> = front
        .characteristics
        .color_identity
        .iter()
        .chain(&back.characteristics.color_identity)
        .copied()
        .collect();
    let identity: Vec<_> = identity.into_iter().collect();
    source["card_faces"] = json!([source.clone(), printed_back]);
    source["layout"] = json!(match layout {
        FaceLayout::ModalDoubleFaced => "modal_dfc",
        FaceLayout::Transforming => "transform",
        _ => panic!("unsupported synthetic face layout"),
    });
    source["name"] = json!(format!("{} // {}", front.name, back.name));
    source["color_identity"] = json!(identity);

    front.layout = layout;
    front.characteristics.color_identity.clone_from(&identity);
    back.characteristics.color_identity = identity;
    if layout == FaceLayout::Transforming {
        back.characteristics.front_face_mana_value =
            Some(front.characteristics.printed_mana_value());
    }
    back.oracle_id.clone_from(&front.oracle_id);
    front.provenance.source_json = source.to_string();
    front.provenance.source_sha256 = sha256(front.provenance.source_json.as_bytes());
    front.provenance.ast_sha256 = sha256(
        format!(
            "[{},{}]",
            front.provenance.abilities_json, back.provenance.abilities_json
        )
        .as_bytes(),
    );
    let back_abilities = std::mem::take(&mut back.provenance.abilities_json);
    back.provenance.clone_from(&front.provenance);
    back.provenance.abilities_json = back_abilities;
    front.back_face = Some(Box::new(back));
    front.capabilities = front.requirements();
    front.validate().unwrap();
    front
}

fn has_verb(
    definition: &mtg_contracts::Definition,
    mut predicate: impl FnMut(&mtg_contracts::kir::Verb) -> bool,
) -> bool {
    definition
        .spell_programs()
        .chain(
            definition
                .activated
                .iter()
                .flat_map(mtg_contracts::ActivatedAbility::programs),
        )
        .chain(
            definition
                .triggered
                .iter()
                .flat_map(mtg_contracts::TriggeredAbility::programs),
        )
        .flat_map(|program| &program.instructions)
        .any(|mtg_contracts::Instruction::Kernel { node, .. }| {
            let mut found = false;
            mtg_contracts::kir::visit_verbs(node, &mut |verb| found |= predicate(verb));
            found
        })
}

/// A frozen card the block account declines rejects whole, located at
/// `account` with the declined shape, and never lowers through another path.
#[track_caller]
fn account_rejects(raw: &str, reason: &str) {
    account_rejects_in(mtg_witness::CURRENT_MANIFEST, raw, reason);
}

/// [`account_rejects`] for a record compiled under `manifest`, such as an
/// R6 cut's copy of the card.
#[track_caller]
fn account_rejects_in(manifest: &str, raw: &str, reason: &str) {
    let result = mtg_witness::compile(manifest, raw);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { path, reason: actual }
            if path == "account" && actual == reason),
        "expected account rejection {reason}, got {result:?}"
    );
}

/// A whole-card rejection located at `path` with exactly `reason`, for a
/// shape the block account admits and its lowerer declines.
#[track_caller]
fn rejects_at(manifest: &str, raw: &str, path: &str, reason: &str) {
    let result = mtg_witness::compile(manifest, raw);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { path: actual_path, reason: actual }
            if actual_path == path && actual == reason),
        "expected {path} rejection {reason}, got {result:?}"
    );
}

/// CR 122.1, 608.2i: whether `seat` put a counter this turn on a permanent
/// that was a creature just after the placement, as a trigger condition that
/// player controls reads it.
#[track_caller]
fn placed_on_creature(g: &mtg_core::testkit::Game, seat: u8) -> bool {
    use mtg_contracts::kir::{self, HistoryAggregate, HistoryEvent, HistoryPlayer, HistoryQuery};
    let query = HistoryQuery {
        window: kir::HistoryWindow::Turn,
        player: HistoryPlayer::Controller,
        event: HistoryEvent::CountersPlaced {
            holder: kir::Pred(vec![kir::Atom::Type {
                kind: mtg_contracts::CardKind::Creature,
            }]),
        },
        aggregate: HistoryAggregate::Exists {},
    };
    query.check_at(kir::HistoryReader::Trigger).unwrap();
    let read = g
        .read_controller_history(&query, mtg_core::testkit::PlayerId(seat))
        .unwrap();
    assert!(read <= 1.into());
    read == 1.into()
}

/// CR 701.34a: answers proliferate's two nested picks for `seat`, passing
/// priority until the first. Each permanent with a counter is asked in turn
/// and named by its decision instruction (`objects`: the permanent, and
/// whether to include it). Then, only when some player has a
/// counter, one pick offers exactly `players.0` and names `players.1`. Every
/// pick is checked for state validity and an exact snapshot round trip.
#[track_caller]
fn proliferate(
    g: &mut mtg_core::testkit::Game,
    seat: u8,
    objects: &[(mtg_core::testkit::ObjectId, bool)],
    players: Option<(
        &[mtg_core::testkit::PlayerId],
        &[mtg_core::testkit::PlayerId],
    )>,
) {
    use mtg_core::testkit::*;
    let next = |g: &mut Game| {
        for _ in 0..24 {
            let d = Driver::request(g, u64::MAX);
            if d.reason != Reason::Priority {
                assert_eq!(d.player, PlayerId(seat), "{d:?}");
                assert_restorable(g);
                return d;
            }
            Driver::pass(g);
        }
        panic!("expected a proliferate pick");
    };
    for &(object, include) in objects {
        let d = next(g);
        assert_eq!(d.reason, Reason::OptionalEffect, "{object:?}: {d:?}");
        let handle = g.handle_for(PlayerId(seat), object).unwrap().0;
        let QueryResult::Complete(QueryValue::Observation(o)) =
            g.observe(PlayerId(seat), Budget::unlimited())
        else {
            panic!("missing observation");
        };
        let text = o.decision_context.unwrap().instruction.unwrap().text;
        assert_eq!(text, format!("Include {handle} among the chosen objects?"));
        let flag = if include { Flag::Accept } else { Flag::Decline };
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag { flag }).unwrap(),
        )
        .unwrap();
    }
    if let Some((offered, chosen)) = players {
        let d = next(g);
        assert_eq!(d.reason, Reason::ResolveEntityChoice, "{d:?}");
        let candidates: Vec<_> = offered
            .iter()
            .map(|&player| Candidate::Player { player })
            .collect();
        assert_eq!(d.candidates, candidates);
        let picks = chosen
            .iter()
            .map(|&player| d.index(&Candidate::Player { player }).unwrap())
            .collect();
        g.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
            .unwrap();
    }
}
mod where_x;
