mod ability_loss;
mod activation_bans;
mod activation_costs;
mod added_phases;
mod additional_triggers;
mod all_graveyards;
mod antecedents;
mod artifact_lands;
mod attachments;
mod attack_costs;
mod board_start;
mod bot_choices;
mod card_movement;
mod cast_prohibitions;
mod changeling;
mod characteristic_pt;
mod chosen_colour;
mod clash;
mod coin_flips;
mod colour_counts;
mod combat_forecast;
mod combat_removal;
mod combat_requirements;
mod committed_event_roles;
mod continuous;
mod control;
mod copy_effects;
mod costs;
mod counted_amounts;
mod counted_results;
mod counter_regeneration;
mod counters;
mod created_capture;
mod cross_zone_targets;
mod damage_sources;
mod damage_triggers;
mod declared_this_turn;
mod detain;
mod dice_and_random_picks;
mod doubled_pt;
mod dungeons;
mod ended_turns;
mod energy;
mod entry_costs;
mod entry_x;
mod evaluated_moves;
mod evasion;
mod evasion_rules;
mod extra_turns;
mod face_down;
mod faces;
mod filter_terms;
mod given_statics;
mod granted_activated;
mod granted_cast_keywords;
mod granted_costs;
mod granted_triggered;
mod impulse_draw;
mod installed_move_replacement;
mod installed_rules;
mod kept_choices;
mod keyword_parts;
mod keywords;
mod lasting_durations;
mod layered_reads;
mod library;
mod library_exile_until;
mod mana_production;
mod mana_spent;
mod marks;
mod modal_double_faced;
mod modes;
mod move_replacements;
mod moved_reads;
mod names;
mod next_step_permissions;
mod noun_readings;
mod observe_tests;
mod payment_advice;
mod per_part_damage;
mod per_player;
mod per_player_amounts;
mod permanent_copies;
mod permanents_mana;
mod phase_out;
mod planeswalker;
mod player_activation_bans;
mod player_condition_bindings;
mod player_counters;
mod player_counts;
mod player_rules;
mod preparation;
mod qualities;
mod removal_wipes;
mod repeat_process;
mod replacement_prevention;
mod replacements;
mod resolution_cast;
mod resolution_moves;
mod retarget;
mod reveal_until;
mod ring;
mod rule_conditions;
mod sagas;
mod search_projection;
mod secret_choices;
mod sentence_parts;
mod simultaneous_sets;
mod source_copies;
mod source_exclusion;
mod source_host;
mod spell_rule_scopes;
mod split;
mod stack_spell_filters;
mod step_results;
mod table_log;
mod table_sizes;
mod target_operands;
mod token_controllers;
mod token_creation;
mod transform_adventure;
mod triggered_casts;
mod triggers;
mod turn_history;
mod untap_step;
mod verb_operands;
mod votes;
mod ward;

/// Resolve the stack one step at a time until a random pick is under way.
fn pause_at_random_pick(g: &mut mtg_core::testkit::Game) {
    use mtg_core::testkit::*;
    for _ in 0..4096 {
        let frame = serde_json::to_value(&g.state.rules.frame).unwrap();
        if frame["task"]["stage"]["progress"] == "random_choice" {
            return;
        }
        match g.advance(Budget::new(1)) {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(d)
                if d.reason == Reason::Priority && !g.state.rules.stack.is_empty() =>
            {
                g.reply(&d, default_answer(&d))
            }
            other => panic!("{other:?}"),
        }
    }
    panic!("no random pick");
}

/// Index distinct-mode answers by the mask published on the stack.
fn distinct_modes(
    d: &mtg_core::testkit::Decision<mtg_core::testkit::Rules>,
) -> std::collections::BTreeMap<u8, mtg_core::testkit::Answer> {
    d.mode_answers()
        .into_iter()
        .map(|(modes, answer)| (modes.into_iter().fold(0, |mask, i| mask | (1 << i)), answer))
        .collect()
}

/// Seat 0 is asked to cast from either pool only it sees, with that many
/// candidates, and declines; the offer names the whole pool, and no other
/// seat can tell the pools apart.
fn assert_pool_hidden(cards: &[&str], pools: [(String, u32); 2], ask: &str, declined: &str) {
    use mtg_core::testkit::Zone;
    use mtg_witness::{check, exec, setup};
    let [one, other] = pools.map(|(board, offers)| {
        let mut g = setup(cards, &board);
        let others =
            |g: &mtg_core::testkit::Game| (1..4).map(|s| g.observe_seat(s)).collect::<Vec<_>>();
        exec(&mut g, ask);
        check(
            &g,
            &format!("reason=0:OptionalEffect; offer_count={offers}"),
        );
        let seen = g.observe_seat(0);
        let mut pool = seen.view.objects;
        pool.retain(|o| matches!(o.zone, Zone::Hand { .. } | Zone::Library { .. }));
        let pool: Vec<_> = pool.into_iter().map(|o| o.handle).collect();
        assert_eq!(seen.decision_context.unwrap().among, pool);
        exec(&mut g, "recover");
        let asked = others(&g);
        exec(&mut g, "flag decline; settle");
        check(&g, declined);
        (asked, others(&g))
    });
    assert_eq!(one, other, "the question leaked the pool");
}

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
    // The seat's shape names the payment anchor by handle; the rest matches.
    fn unanchored<S: Space>(shape: Shape<S>) -> Shape {
        shape
            .map_anchor(|_| Ok::<_, ()>(PaymentAnchor::Declaration))
            .unwrap()
    }
    assert_eq!(
        unanchored(decision.shape.clone()),
        unanchored(choice.shape.clone())
    );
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
    let printed = |source: &Value, face: usize| match source["card_faces"].get(face) {
        Some(printed) => printed.clone(),
        None => source.clone(),
    };
    let identity: std::collections::BTreeSet<_> = front
        .characteristics
        .color_identity
        .iter()
        .chain(&back.characteristics.color_identity)
        .copied()
        .collect();
    let identity: Vec<_> = identity.into_iter().collect();
    source["card_faces"] = json!([printed(&source, 0), printed(&back_source, 1)]);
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

/// CR 122.1, 608.2i: whether `seat` put a counter this turn on a permanent
/// that was a creature just after the placement, as a trigger condition that
/// player controls reads it.
#[track_caller]
fn placed_on_creature(g: &mtg_core::testkit::Game, seat: u8) -> bool {
    use mtg_contracts::kir::{self, HistoryAggregate, HistoryEvent, HistoryPlayer, HistoryQuery};
    let query = HistoryQuery {
        window: kir::HistoryWindow::Turn,
        player: HistoryPlayer::Controller,
        event: HistoryEvent::CountersChanged {
            counter: None,
            holder: kir::Pred(vec![kir::Atom::Type {
                kind: mtg_contracts::CardKind::Creature,
            }]),
        },
        aggregate: HistoryAggregate::Exists {},
    };
    let asked = query.clone().compare(kir::Cmp::AtLeast, 1.into());
    (kir::Asker::trigger(&kir::EventPattern::your_upkeep()).check(&asked)).unwrap();
    let read = g
        .read_controller_history(&query, mtg_core::testkit::PlayerId(seat))
        .unwrap();
    assert!(read <= 1.into());
    read == 1.into()
}

/// CR 701.34a: check and answer the permanent and player offers in turn.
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
        let d = g.next_choice();
        assert_eq!(d.player, PlayerId(seat));
        assert_eq!(d.reason, Reason::ResolveEntityChoice);
        mtg_witness::check(g, &format!("fate {seat}=proliferated"));
        assert_restorable(g);
        d
    };
    if !objects.is_empty() {
        let d = next(g);
        let mut offered: Vec<_> = objects.iter().map(|&(id, _)| id).collect();
        offered.sort_by_key(|&id| g.handle_for(d.player, id).unwrap());
        assert_eq!(d.objects_offered(), offered);
        let chosen = objects
            .iter()
            .filter_map(|&(id, take)| take.then_some(id))
            .collect();
        g.reply(&d, d.pick_objects(chosen));
    }
    if let Some((offered, chosen)) = players {
        let d = next(g);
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
