//! Host autopilot pass/payment verdicts and bot anti-loop / joint-rule policy tests.
mod autopilot {
    use mtg_contracts::Color;

    use mtg_core::{
        Action, ActivatedAbilityIdentity, Answer, Candidate, Flag, ManaHint, ObjectHandle,
        PlayerId, Reason, TurnStep,
    };
    use mtg_server::autopilot::*;
    use mtg_server::protocol::{PassStops, PilotWhy, Verdict};

    use serde_json::Value;

    /// The host's verdicts on the moments in tests/pass-moments.json: rules,
    /// the safety valve and a trigger-run yield; with mana in the pool it
    /// holds a pass back until the seat asks, and logs what it answered.
    #[test]
    fn host_verdicts_on_the_pass_moments() {
        let moments: Value = serde_json::from_str(include_str!("../pass-moments.json")).unwrap();
        let mut observation = crate::support::opening_observation();
        observation.view.turn_owner = PlayerId(1);
        let opened = observation.decision.as_mut().unwrap();
        opened.reason = Reason::Priority;
        opened.candidates[0] = Candidate::Action {
            action: Action::ActivateMana {
                object: ObjectHandle("land".into()),
            },
        };
        opened.candidates[1] = Candidate::Action {
            action: Action::Pass,
        };
        let token = opened.id.clone();
        for case in moments["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            observation.view.turn.step =
                serde_json::from_value(case["step"].clone()).unwrap_or(TurnStep::End);
            observation.view.combat =
                serde_json::from_value(case["combat"].clone()).unwrap_or_default();
            observation.view.stack = serde_json::from_value(case["stack"].clone()).unwrap();
            if let Some(fields) = case.get("object") {
                let mut row = serde_json::to_value(&observation.view.objects[0]).unwrap();
                (row.as_object_mut().unwrap()).extend(fields.as_object().unwrap().clone());
                (observation.view.objects).push(serde_json::from_value(row).unwrap());
            }
            let mut stops: PassStops = serde_json::from_value(moments["stops"].clone()).unwrap();
            stops.idle = case["idle"] == true;
            stops.yields = serde_json::from_value(case["yields"].clone()).unwrap_or_default();
            stops.rules = serde_json::from_value(case["rules"].clone()).unwrap_or_default();
            stops.mutes = serde_json::from_value(case["mutes"].clone()).unwrap_or_default();
            let pass = case["pass"].as_bool().unwrap();
            if !stops.rules.is_empty() {
                // Always pass counts among people as it does alone.
                let mut among = Autopilot::default();
                among.install(stops.clone(), true);
                let verdict = among.status(Some(&observation)).unwrap().open.unwrap();
                let passes = matches!(verdict.verdict, Verdict::Pass { .. });
                assert_eq!(passes, pass, "{name}, among people");
            }
            // A cast in hand core marks short (CR 601.2g-h) is nothing to play.
            let opened = observation.decision.as_mut().unwrap();
            opened.mana_hint = (case["short_cast"] == true).then(|| ManaHint::ShortCasts {
                candidates: vec![2],
                none_short: false,
            });
            opened.candidates.truncate(2);
            if opened.mana_hint.is_some() {
                opened.candidates.push(Candidate::Action {
                    action: Action::Cast {
                        card: ObjectHandle("bolt".into()),
                    },
                });
            }
            if case["activation"] == true {
                opened.candidates.push(Candidate::Action {
                    action: Action::ActivateAbility {
                        object: ObjectHandle("v0-o1".into()),
                        ability: ActivatedAbilityIdentity::Printed { index: 0 },
                    },
                });
            }
            let mut pilot = Autopilot {
                stops: Some(stops),
                ..Autopilot::default()
            };
            let status = pilot.status(Some(&observation)).unwrap();
            // The host offers the key it matches mutes against.
            let mutes = &pilot.stops.as_ref().unwrap().mutes;
            let offered: Vec<_> = status.abilities.iter().map(|a| a.key.clone()).collect();
            assert_eq!(&offered, mutes, "{name}");
            let verdict = status.open.unwrap();
            assert_eq!(verdict.token, token, "{name}");
            let passes = matches!(verdict.verdict, Verdict::Pass { .. });
            assert_eq!((passes, verdict.floating), (pass, false), "{name}");
            if name.starts_with("Pass all") {
                assert_eq!(status.run, Some(2), "{name}");
            }
            // With mana in the seat's pool it could still use, the pass waits for the seat.
            let mut floating = observation.clone();
            let seat = floating.view.viewer;
            let player = floating.view.players.iter_mut().find(|p| p.player == seat);
            player.unwrap().mana.push(mtg_core::VisibleMana {
                emptying: true,
                ..mtg_core::VisibleMana::plain(Color::G, 1.into())
            });
            let wasted = pilot.status(Some(&floating)).unwrap().open.unwrap();
            assert!(!wasted.floating, "{name}");
            let answered = pilot.answer(&floating);
            assert_eq!(answered.is_some(), pass, "{name}");
            let candidates = &mut floating.decision.as_mut().unwrap().candidates;
            candidates.push(Candidate::Action {
                action: Action::Cast {
                    card: ObjectHandle("opt".into()),
                },
            });
            // A usable cast ends an idle pass, asked or not.
            let held = pilot.status(Some(&floating)).unwrap().open.unwrap();
            assert!(held.floating, "{name}");
            let pass = matches!(held.verdict, Verdict::Pass { .. });
            assert_eq!(pilot.answer(&floating), None, "{name}");
            pilot.asked = Some(token.clone());
            let answered = pilot.answer(&floating);
            assert_eq!(answered.is_some(), pass, "{name}");
            if let Some((_, Some(logged))) = answered {
                pilot.record(logged);
                let passed = pilot.status(Some(&observation)).unwrap().passed;
                assert_eq!(passed.len(), 1, "{name}");
                assert_eq!(passed[0].times, 1, "{name}");
                let kept = serde_json::to_value(&passed[0]).unwrap();
                for field in ["named", "until"] {
                    if let Some(expected) = case.get(field) {
                        assert_eq!(&kept[field], expected, "{name}");
                    }
                }
            }
            // The same pilot at a later view of the turn.
            if let Some(then) = case.get("then") {
                observation.view.stack = serde_json::from_value(then["stack"].clone()).unwrap();
                let open = pilot.status(Some(&observation)).unwrap().open.unwrap();
                let passes = matches!(open.verdict, Verdict::Pass { .. });
                assert_eq!(passes, then["pass"] == true, "{name}, then");
            }
        }
    }

    /// A trigger's "you may" can be answered for good from the second trigger
    /// that asks it on: with either answer, logged, until the rule goes, and
    /// never under Full control. A question with a price is never kept.
    #[test]
    fn host_gives_a_standing_answer_from_the_second_time_on() {
        use mtg_server::protocol::AnswerRule;
        use serde_json::{from_value, json};
        let moments: Value = serde_json::from_str(include_str!("../pass-moments.json")).unwrap();
        let stops: PassStops = from_value(moments["stops"].clone()).unwrap();
        let mut asked = crate::support::opening_observation();
        let decision = asked.decision.as_mut().unwrap();
        decision.reason = Reason::OptionalEffect;
        decision.candidates = vec![
            Candidate::Flag { flag: Flag::Accept },
            Candidate::Flag {
                flag: Flag::Decline,
            },
        ];
        decision.shape = from_value(
            json!({"shape": "pick", "rules": [], "slots": [{"role": {"role": "choice"},
            "subject": null, "allowed": [0, 1], "min": 1, "max": 1, "repeat": false}]}),
        )
        .unwrap();
        let ask = |by: &str, yes: &str| {
            let mut asked = asked.clone();
            asked.view.stack = from_value(json!([{"cast_complete": true, "controller": 0, "handle": by, "spell": null, "targets": [],
                "triggered": {"ability": {"origin": "intrinsic", "index": 0}, "handle": by, "oracle_id": "angel", "source": {"announced": "o", "current": "o"}}}]))
            .unwrap();
            asked.decision_context = Some(
                from_value(json!({"name": "Angel", "prompt": "Gain life?", "candidates": [{"text": yes}, {"text": "Skip"}],
                    "source": {"kind": "triggered", "oracle_id": "angel", "ability": 0, "text": ""}}))
                .unwrap(),
            );
            asked
        };
        let mut pilot = Autopilot {
            stops: Some(stops),
            ..Autopilot::default()
        };
        // The same trigger asked anew, after a step back, is no second time.
        for (by, again) in [("s1", false), ("s1", false), ("s2", true)] {
            assert_eq!(pilot.answer(&ask(by, "Gain life")), None);
            let questions = pilot.status(Some(&ask(by, "Gain life"))).unwrap().questions;
            assert_eq!(questions[0].again, again, "{by}");
        }
        let question = pilot.asks[0].question.clone();
        for (accept, pick) in [(true, 0), (false, 1)] {
            pilot.stops.as_mut().unwrap().answers = vec![AnswerRule {
                question: question.clone(),
                accept,
            }];
            let (answer, pass) = pilot.answer(&ask("s3", "Gain life")).unwrap();
            assert_eq!(
                answer,
                Answer::Pick {
                    picks: vec![vec![pick]]
                }
            );
            let question = question.clone();
            assert_eq!(pass.unwrap().why, PilotWhy::Answer { question, accept });
            assert_eq!(pilot.answer(&ask("s3", "Gain more")), None);
            let mut paid = ask("s4", "Gain life");
            paid.decision_context.as_mut().unwrap().candidates[0].priced = true;
            assert_eq!(pilot.answer(&paid), None);
        }
        pilot.stops.as_mut().unwrap().full = true;
        assert_eq!(pilot.answer(&ask("s4", "Gain life")), None);
        pilot.stops.as_mut().unwrap().full = false;
        pilot.stops.as_mut().unwrap().answers.clear();
        assert_eq!(pilot.answer(&ask("s5", "Gain life")), None);
        pilot.asks.clear();
        pilot.answer(&ask("s6", "Return a card from your graveyard"));
        assert_eq!(pilot.status(None).unwrap().questions.len(), 1);
    }

    /// Among people the same table gets the same passes whatever a hand holds:
    /// an idle skip the browser asks for is off, and emptying mana always asks.
    #[test]
    fn among_people_a_hand_never_shows_in_the_passes() {
        let moments: Value = serde_json::from_str(include_str!("../pass-moments.json")).unwrap();
        let mut stops: PassStops = serde_json::from_value(moments["stops"].clone()).unwrap();
        stops.idle = true;
        let mut empty = crate::support::opening_observation();
        let decision = empty.decision.as_mut().unwrap();
        decision.reason = Reason::Priority;
        decision.candidates.truncate(1);
        decision.candidates[0] = Candidate::Action {
            action: Action::Pass,
        };
        let mut holding = empty.clone();
        (holding.decision.as_mut().unwrap().candidates).push(Candidate::Action {
            action: Action::Cast {
                card: ObjectHandle("opt".into()),
            },
        });
        let mut held = [false; 2];
        for (turn_owner, step, mana) in [0, 1].into_iter().flat_map(|owner| {
            [TurnStep::Upkeep, TurnStep::PrecombatMain, TurnStep::End]
                .into_iter()
                .flat_map(move |step| [false, true].map(|mana| (PlayerId(owner), step, mana)))
        }) {
            let [alone, bare, full] = [(false, &empty), (true, &empty), (true, &holding)].map(
                |(company, observation)| {
                    let mut observation = observation.clone();
                    let view = &mut observation.view;
                    (view.turn_owner, view.turn.step) = (turn_owner, step);
                    if mana {
                        let viewer = view.viewer;
                        let mut players = view.players.iter_mut();
                        let player = players.find(|p| p.player == viewer).unwrap();
                        player.mana.push(mtg_core::VisibleMana {
                            emptying: true,
                            ..mtg_core::VisibleMana::plain(Color::G, 1.into())
                        });
                    }
                    let mut pilot = Autopilot::default();
                    pilot.install(stops.clone(), company);
                    pilot.answer(&observation).is_some()
                },
            );
            assert_eq!(bare, full, "{turn_owner:?} {step:?} {mana}");
            assert!(!(mana && bare), "{turn_owner:?} {step:?}");
            held[usize::from(alone)] |= !bare;
        }
        // Alone the same stops do pass a moment that among people waits.
        assert!(held[1]);
    }

    /// Outside Full control the host refuses an optional payment the seat
    /// has no mana for, and logs it as unpaid.
    #[test]
    fn host_refuses_a_payment_the_seat_cant_make() {
        let moments: Value = serde_json::from_str(include_str!("../pass-moments.json")).unwrap();
        let mut observation = crate::support::opening_observation();
        let decision = observation.decision.as_mut().unwrap();
        decision.reason = Reason::OptionalEffect;
        decision.candidates = [Flag::Accept, Flag::Decline]
            .map(|flag| Candidate::Flag { flag })
            .into();
        let mut pilot = Autopilot {
            stops: serde_json::from_value(moments["stops"].clone()).unwrap(),
            ..Autopilot::default()
        };
        assert_eq!(pilot.answer(&observation), None);
        observation.decision.as_mut().unwrap().mana_hint = Some(ManaHint::Insufficient);
        let (answer, logged) = pilot.answer(&observation).unwrap();
        let picks = vec![vec![1]];
        assert_eq!(answer, Answer::Pick { picks });
        assert_eq!(logged.unwrap().why, PilotWhy::Unpaid);
        pilot.stops.as_mut().unwrap().full = true;
        assert_eq!(pilot.answer(&observation), None);
    }

    /// The host announces the one payable cost outcome outside Full control.
    #[test]
    fn host_announces_the_only_cost_outcome() {
        let moments: Value = serde_json::from_str(include_str!("../pass-moments.json")).unwrap();
        let mut observation = crate::support::opening_observation();
        let decision = observation.decision.as_mut().unwrap();
        decision.reason = Reason::ManaCostChoices;
        decision.mana_hint = Some(ManaHint::CostOutcomes {
            short: vec![0],
            announce: Some(1),
        });
        let stops: PassStops = serde_json::from_value(moments["stops"].clone()).unwrap();
        let mut pilot = Autopilot {
            stops: Some(stops),
            ..Autopilot::default()
        };
        let (answer, logged) = pilot.answer(&observation).unwrap();
        assert_eq!(
            answer,
            Answer::Pick {
                picks: vec![vec![1]]
            }
        );
        assert_eq!(logged.unwrap().why, PilotWhy::Announce { only: true });
        // After the seat's Back, the seat announces again itself.
        pilot.backed = true;
        assert_eq!(pilot.answer(&observation), None);
        assert_eq!(pilot.answer(&observation), None);
        pilot.skip = None;
        pilot.stops.as_mut().unwrap().full = true;
        assert_eq!(pilot.answer(&observation), None);
    }

    /// With no combat stop the seat is still asked for attackers (CR 508.1);
    /// only a turn-long yield chosen on this same turn skips the attack.
    #[test]
    fn a_creature_that_can_attack_always_asks() {
        use serde_json::json;
        let mut o = serde_json::to_value(crate::support::opening_observation()).unwrap();
        o["view"]["turn"]["number"] = 5.into();
        o["view"]["turn"]["step"] = "declare_attackers".into();
        o["view"]["turn_owner"] = o["view"]["viewer"].clone();
        o["decision"]["reason"] = json!({"reason": "attackers"});
        o["decision"]["shape"] = json!({"shape": "declare", "act": "attack", "pairs": [],
            "rows": [{"subject": 0, "allowed": [1], "most": 1, "wants": 0, "others": 0}], "ends": [], "limits": []});
        let observation = serde_json::from_value(o).unwrap();
        for (yields, skips) in [
            (json!([]), false),
            (json!([{"until": {"kind": "turn", "turn": 5}}]), true),
            (json!([{"until": {"kind": "next", "turn": 5}}]), true),
            // Chosen on the turn before: another player's, or the seat's own before an extra turn.
            (json!([{"until": {"kind": "turn", "turn": 4}}]), false),
            (json!([{"until": {"kind": "next", "turn": 4}}]), false),
        ] {
            let stops = json!({"own": ["precombat_main"], "others": [], "stack": "others",
                "attacked": true, "idle": true, "full": false, "yields": yields});
            let mut pilot = Autopilot::default();
            pilot.install(serde_json::from_value(stops).unwrap(), false);
            assert_eq!(pilot.answer(&observation).is_some(), skips, "{yields}");
        }
    }
}

mod policy {

    use mtg_core::{Answer, Candidate, Flag, JointRule, Shape, Slot};
    use mtg_server::policy::*;

    #[test]
    fn scripted_cancels_a_payment_that_keeps_rewinding() {
        use serde_json::json;
        let o = &mut serde_json::to_value(crate::support::opening_observation()).unwrap();
        o["decision"]["reason"] = json!({"reason": "mana"});
        o["decision"]["cancel"] = true.into();
        o["decision"]["candidates"] = json!([{"candidate": "action", "action": {"action": "activate_mana", "object": "prism"}}]);
        let mut seats = crate::support::seats("bot,person,person,person");
        let mut answer = |sources: serde_json::Value| {
            o["decision"]["shape"] = json!({"shape": "pay", "cost": {"generic": "0", "colored": ["U"]}, "pool": [],
                "step": {"step": "produce", "sources": sources, "tap_payers": [], "tapped": [], "equivalent": false}});
            let observation = serde_json::from_value(o.clone()).unwrap();
            let v = serde_json::to_value(seats.decide(0, &observation, 0).unwrap()).unwrap();
            v["pay"].get("step").unwrap_or(&v["answer"]).clone()
        };
        let (s, n) = (json!([{"candidate": 0, "options": []}]), json!([]));
        for _ in 0..PAY_FINISHES {
            assert_eq!(
                [answer(s.clone()), answer(n.clone())],
                ["activate", "finish"]
            );
        }
        assert_eq!([answer(n), answer(s)], ["cancel", "cancel"]);
    }
    // CR 734.1: no target or an unpaid attack rewinds. `Scripted`, which activates, plays on.
    #[test]
    fn practice_hands_over_the_turn_after_a_rewound_action() {
        use {mtg_server::practice::Practice, serde_json::json};
        let mut o = serde_json::to_value(crate::support::opening_observation()).unwrap();
        o["view"]["turn"]["step"] = "precombat_main".into();
        o["view"]["turn"]["lands_played"] = 1.into();
        o["decision"]["candidates"] = json!([{"candidate": "action", "action": {"action": "pass"}},
            {"candidate": "action", "action": {"action": "activate_ability",
            "object": o["view"]["objects"][0]["handle"], "ability": {"ability": "printed", "index": 0}}}]);
        let mut shape = o["decision"]["shape"].clone();
        let priority = json!([{"reason": "priority"}, shape, false]);
        shape["slots"][0]["allowed"] = json!([]);
        let targets = json!([{"reason": "targets", "specs": []}, shape, true]);
        let attack = json!([{"reason": "attackers"}, {"shape": "declare", "act": "attack",
            "rows": [], "pairs": [], "ends": [], "limits": []}, false]);
        let bot = Automation::parse("bot,person,person,person@0").unwrap();
        let mut seats = Practice::seats(bot, &crate::support::fixture_catalog().into());
        let mut play = |turn: u64, decision: &serde_json::Value| {
            o["view"]["turn"]["number"] = turn.into();
            let d = &mut o["decision"];
            [d["reason"], d["shape"], d["cancel"]] = [0, 1, 2].map(|i| decision[i].clone());
            let answer = seats.decide(0, &serde_json::from_value(o.clone()).unwrap(), 0);
            serde_json::to_value(answer.unwrap()).unwrap()["picks"].to_string()
        };
        let cancelled = [&priority, &targets, &priority].map(|d| play(1, d));
        assert_eq!(cancelled, ["[[0]]", "null", "[[1]]"]);
        let returned = [&priority, &attack, &priority, &attack, &priority].map(|d| play(2, d));
        assert_eq!(returned, ["[[0]]", "[]", "[[0]]", "[]", "[[1]]"]);
    }
    // Two targets that must differ (CR 115.3): each slot's first candidate
    // collides, so the alternatives start with a distinct pair.
    #[test]
    fn alternatives_satisfy_joint_rules_the_minimum_pick_breaks() {
        let slot = Slot {
            role: mtg_core::SlotRole::Choice,
            subject: None,
            allowed: vec![0, 1],
            min: 1,
            max: 1,
            repeat: false,
        };
        let mut obs = crate::support::opening_observation();
        let d = obs.decision.as_mut().unwrap();
        d.cancel = true;
        d.shape = Shape::Pick {
            slots: vec![slot.clone(), slot.clone()],
            rules: vec![JointRule::Distinct { slots: vec![0, 1] }],
        };
        let picks = [[0, 1], [1, 0]].map(|p| p.map(|i| vec![i]).to_vec());
        let [first, second] = picks.map(|picks| Answer::Pick { picks });
        assert_eq!(alternatives(d), [first, second, Answer::Cancel]);
        // A required pick with nothing to pick leaves only Cancel (CR 734.1).
        d.shape = Shape::Pick {
            slots: vec![Slot {
                allowed: vec![],
                ..slot.clone()
            }],
            rules: vec![],
        };
        assert_eq!(alternatives(d), [Answer::Cancel]);
        d.cancel = false;
        d.reason = mtg_core::Reason::ChosenObjectCost {
            action: mtg_core::CostChoiceAction::Tap,
        };
        d.candidates = (0..4)
            .map(|player| mtg_core::Candidate::Player {
                player: mtg_core::PlayerId(player),
            })
            .collect();
        d.shape = Shape::Pick {
            slots: vec![Slot {
                allowed: vec![0, 1, 2, 3],
                max: 4,
                ..slot.clone()
            }],
            rules: vec![JointRule::WeightAtLeast {
                weights: [0, 2, 4, 1].map(Into::into).to_vec(),
                min: 7.into(),
            }],
        };
        let mut seats = crate::support::seats("bot,person,person,person");
        let picks = vec![vec![1, 2, 3]];
        assert_eq!(seats.decide(0, &obs, 0).unwrap(), Answer::Pick { picks });

        let offer_shape = Shape::Pick {
            slots: vec![slot],
            rules: vec![],
        };
        // A passive seat attacks if it must (CR 508.1d) and declines every "you may".
        let d = obs.decision.as_mut().unwrap();
        d.reason = mtg_core::Reason::Attackers;
        let row = |subject, wants| mtg_core::DeclareRow {
            subject,
            allowed: vec![3],
            most: 1,
            wants,
            others: 0,
        };
        let mut problem = mtg_core::Declare {
            act: mtg_contracts::kir::Declaration::Attack,
            rows: vec![row(0, 0), row(1, 1)],
            pairs: vec![],
            prices: vec![],
            ends: vec![],
            limits: vec![],
            default: None,
        };
        problem.default = Some(mtg_core::declare::repair(&problem, &[vec![], vec![]]));
        d.shape = Shape::Declare(problem);
        let mut seats = crate::support::seats("passive,bot,bot,bot");
        let picks = vec![vec![], vec![3]];
        assert_eq!(seats.decide(0, &obs, 0).unwrap(), Answer::Pick { picks });
        let d = obs.decision.as_mut().unwrap();
        (d.reason, d.shape) = (mtg_core::Reason::OptionalEffect, offer_shape);
        let offer = [Flag::Accept, Flag::Decline].map(|flag| Candidate::Flag { flag });
        obs.decision.as_mut().unwrap().candidates = offer.into();
        let picks = vec![vec![1]];
        assert_eq!(seats.decide(0, &obs, 0).unwrap(), Answer::Pick { picks });
    }
}

mod worker_autopilot {
    use crate::worker_support::{
        Temp, board_cards, board_seat, board_start, create, decision, keep, main_pilot, now,
        permanent, pilot, request, scripted_answer, settle,
    };
    use mtg_core::PlayerId;
    use mtg_server::protocol::{CommandBody, Counter, ExecutionStatus, SubmissionResult};
    use mtg_server::start::MatchStart;
    use mtg_server::worker::*;
    use std::time::{Duration, Instant};

    #[test]
    fn stale_autopilot_answer_does_not_install_its_yield() {
        use mtg_server::protocol::{PassYield, YieldUntil};
        let (_temp, mut worker) = create();
        settle(&mut worker);
        let (seat, keep) = keep(&worker, 1);
        worker.set_autopilot(seat, main_pilot()).unwrap();
        let mut late = main_pilot();
        late.answer = worker.open_decision(seat);
        late.stops.as_mut().unwrap().yields.push(PassYield {
            at: late.answer.clone(),
            until: YieldUntil::Next { turn: 1 },
        });
        worker.submit(seat, keep, now(&worker)).unwrap();
        settle(&mut worker);
        worker.set_autopilot(seat, late).unwrap();
        assert!(worker.autopilot_status(seat).unwrap().yields.is_empty());
    }

    #[test]
    fn autopilot_passes_and_pays_for_the_human_inside_one_step() {
        use mtg_core::mana_advice::{PaymentAdvice, payment_advice};
        use mtg_core::{Reason, TurnStep};
        use mtg_server::policy::Scripted;
        use mtg_server::protocol::AutoPay;
        let (_temp, mut worker) = create();
        worker.set_automation(crate::support::seats("person,bot,bot,bot"));
        // Every step ends at its bound, so each can publish.
        worker.step_budget = Duration::ZERO;
        let run = |worker: &mut Worker, mut status: ExecutionStatus| {
            for _ in 0..10_000 {
                if !matches!(status, ExecutionStatus::Running) {
                    return status;
                }
                status = worker.step(Instant::now(), Worker::advance).unwrap();
                // One stop: no committed step, bounded ones included, shows
                // the human an empty-stack priority but its Main 1.
                if let mtg_server::protocol::ResumeState::Available { observation: o } =
                    worker.resume(0).unwrap().state
                    && o.view.stack.is_empty()
                    && o.decision
                        .is_some_and(|d| matches!(d.reason, Reason::Priority))
                {
                    let turn = (o.view.turn.step, o.view.turn_owner);
                    assert_eq!(turn, (TurnStep::PrecombatMain, o.view.viewer));
                }
            }
            panic!("worker progress limit");
        };
        let mut human = Scripted::default();
        let mut status = pilot(&mut worker, None).0;
        for id in 0..60 {
            status = run(&mut worker, status);
            assert!(matches!(status, ExecutionStatus::Waiting));
            let observation = observe(&worker.game, 0).unwrap();
            let decision = observation.decision.clone().unwrap();
            if let Some(PaymentAdvice::Plan {
                anchor: mtg_core::PaymentAnchor::Stack { stack },
                activations,
                ..
            }) = payment_advice(&worker.catalog, &observation)
            {
                assert!(!activations.is_empty());
                // A planned option that no longer adds what it showed hands back.
                let pay = mtg_server::autopilot::plan(&worker.catalog, &observation, None).unwrap();
                let mut changed = observation.clone();
                let mut host = mtg_server::autopilot::Autopilot {
                    pay: Some(pay),
                    ..Default::default()
                };
                let Some(mtg_core::Shape::Pay {
                    step: mtg_core::PayStep::Produce { sources, .. },
                    ..
                }) = changed.decision.as_mut().map(|d| &mut d.shape)
                else {
                    panic!("auto-pay starts at a Produce step");
                };
                for option in sources.iter_mut().flat_map(|s| &mut s.options) {
                    option.reversible = !option.reversible;
                }
                assert_eq!(host.answer(&changed), None);
                assert!(host.pay.is_none());
                // CR 605.4a: a color question is the seat's; then the run goes on.
                let pay = mtg_server::autopilot::plan(&worker.catalog, &observation, None);
                host.pay = Some(pay.unwrap());
                changed.decision = Some(decision.clone());
                changed.decision.as_mut().unwrap().reason = Reason::ManaColor {
                    source: None,
                    amount: None,
                };
                assert_eq!(host.answer(&changed), None);
                assert!(host.answer(&observation).is_some());
                let expected_revision = Counter::new(worker.host.viewer_cursors[0]);
                let (next, paying) = pilot(
                    &mut worker,
                    Some(AutoPay {
                        expected_revision,
                        token: decision.id,
                        taps: vec![],
                        plan: None,
                        reserve: None,
                    }),
                );
                assert!(paying);
                // One request finished the payment, by any number of host steps.
                run(&mut worker, next);
                let after = observe(&worker.game, 0).unwrap();
                assert!(
                    after
                        .view
                        .stack
                        .iter()
                        .any(|row| row.handle.as_ref() == Some(&stack) && row.cast_complete)
                );
                return;
            }
            // The human passes turn 1, so bot turns run before it pays.
            let pass = mtg_server::autopilot::offered_pass(&decision);
            let pass = pass.filter(|_| observation.view.turn.number == 1);
            let answer = pass.unwrap_or_else(|| scripted_answer(0, &observation, &mut human, 0));
            let token = decision.id;
            let request = request(&worker, 0, id, CommandBody::Decision { token, answer });
            assert!(matches!(
                worker.submit(0, request, Instant::now()).unwrap(),
                SubmissionResult::Accepted { .. }
            ));
            status = ExecutionStatus::Running;
        }
        panic!("the human never paid for a spell");
    }

    /// CR 601.2g-h, 605.3a: what the preview shows, auto-pay does: a pick
    /// pays its part, and by hand the unpicked reserve stays.
    #[test]
    fn auto_pay_leaves_the_mana_the_preview_shows() {
        use mtg_contracts::Color::{self, B, R, U};
        use mtg_core::CostPart::{self, Color as Of, Generic};
        use mtg_core::{Candidate, ObjectHandle};
        use mtg_server::protocol::{
            AutoPay, PaymentAdviceRequest, PaymentAdviceResponse, PlannedMana, ReservePick,
        };
        const ISLAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
        const MOUNTAIN: &str = "a3fb7228-e76b-4e96-a40e-20b5fed75685";
        const SIGNET: &str = "2fda4fe7-8b0c-489c-a000-6d358e614e34";
        const SPHERE: &str = "0bd8917c-bec4-4603-bc3f-8e0c2afae56a";
        const CROW: &str = "000d5588-5a4c-434e-988d-396632ade42c";
        const ADEPT: &str = "fd9b5462-6578-4bf6-8026-23eaf5af3eee";
        const CRUISE: &str = "5b6bdf5a-2742-4851-92cd-a857a3852836";
        const ALTAR: &str = "8d02b297-97c4-4379-9862-0a462400f66f";
        type Staged = &'static [(usize, Option<CostPart>)];
        struct Row {
            spell: &'static str,
            /// Each land or artifact, and whether it is untapped afterwards.
            board: &'static [(&'static str, bool)],
            staged: Staged,
            /// The steps picked for the own cost of another of the board, by hand.
            funds: &'static [(usize, usize)],
            /// The steps that name what of the board their cost takes.
            takes: &'static [(usize, usize)],
            /// Whether {B} floats, and by hand the part it is picked for.
            floats: bool,
            reserve: Option<Option<CostPart>>,
            auto: bool,
            /// What still floats; none when the picks are refused.
            left: Option<&'static [Color]>,
        }
        let row = |spell, board, staged, reserve, auto, left: Option<&'static [Color]>| Row {
            floats: ![ADEPT, CRUISE].contains(&spell),
            spell,
            board,
            staged,
            funds: &[],
            takes: &[],
            reserve,
            auto,
            left,
        };
        for (n, row) in [
            row(
                SPHERE,
                &[(MOUNTAIN, false)],
                &[(0, None)],
                None,
                false,
                Some(&[B][..]),
            ),
            row(
                SPHERE,
                &[(MOUNTAIN, true)],
                &[(0, None)],
                Some(Some(Generic)),
                false,
                Some(&[]),
            ),
            // CR 702.66a: lands alone pay for a delve spell, so it exiles nothing.
            row(CRUISE, &[(ISLAND, false); 8], &[], None, true, Some(&[])),
            // The Mountain funds the Signet; the reserve isn't touched.
            row(
                CROW,
                &[(MOUNTAIN, false), (SIGNET, false)],
                &[(1, None), (0, None)],
                Some(None),
                false,
                Some(&[B]),
            ),
            // The first Signet pays for the second. What either has to spare
            // pays for the third once Auto picks it.
            Row {
                funds: &[(1, 2), (2, 1)],
                ..row(
                    ADEPT,
                    &[
                        (ISLAND, false),
                        (SIGNET, false),
                        (SIGNET, false),
                        (SIGNET, false),
                    ],
                    &[(2, Some(Of(U))), (1, None), (0, None), (3, Some(Of(U)))],
                    Some(None),
                    true,
                    Some(&[R]),
                )
            },
            // CR 601.2h: the Altar takes the Crow named for it and asks nothing.
            Row {
                takes: &[(1, 2)],
                ..row(
                    CROW,
                    &[(ISLAND, false), (ALTAR, true), (CROW, false)],
                    &[(0, None), (1, None)],
                    Some(None),
                    false,
                    Some(&[B]),
                )
            },
            Row {
                takes: &[(0, 1), (1, 1)],
                ..row(
                    CROW,
                    &[(ALTAR, true), (CROW, false), (ALTAR, true)],
                    &[(0, None), (2, None)],
                    None,
                    false,
                    None,
                )
            },
            row(
                CROW,
                &[(ISLAND, true), (MOUNTAIN, true)],
                &[(1, Some(Of(U)))],
                None,
                false,
                None,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mana = |seat| match seat {
                0 if row.floats => serde_json::json!({"B": "1"}),
                _ => serde_json::json!({}),
            };
            let mut seats = [0, 1, 2].map(|seat| board_seat(seat, row.spell, mana(seat)));
            let seat = seats[0].as_object_mut().unwrap();
            let mut buried = seat["hand"][0].clone();
            buried["handle"] = "buried".into();
            seat["graveyard"] = vec![buried].into();
            let handles: Vec<_> = (0..row.board.len()).map(|i| format!("land{i}")).collect();
            let lands: Vec<_> = (row.board.iter().zip(&handles))
                .map(|((id, _), handle)| {
                    let card = serde_json::json!({"card": {"oracle_id": id}});
                    permanent(handle, 0, card, "0", &[])
                })
                .collect();
            let board = board_start(&seats, &lands);
            mtg_sim::install_catalog_provider();
            let ir = mtg_core::fixture_catalog_json("witness");
            let extra = [ISLAND, MOUNTAIN, SIGNET, SPHERE, CROW, ADEPT, CRUISE, ALTAR];
            let cards = board_cards(ir, &extra, &board);
            let start = MatchStart::Board {
                board: Box::new(board),
                looks: Default::default(),
                seed: [3; 32],
            };
            let temp = Temp::new();
            let mut worker =
                Worker::create(&temp.pod(), cards, start, "a1", Instant::now()).unwrap();
            worker.set_automation(crate::support::seats("person,passive,bot,bot"));
            settle(&mut worker);
            let (_, offer) = decision(&worker);
            let cast = (offer.candidates.iter()).find(|c| {
                matches!(
                    c,
                    Candidate::Action {
                        action: mtg_core::Action::Cast { .. }
                    }
                )
            });
            let body = CommandBody::Decision {
                answer: offer.pick_one(cast.unwrap()).unwrap(),
                token: offer.id.clone(),
            };
            let cast = request(&worker, 0, 1, body);
            worker.submit(0, cast, now(&worker)).unwrap();
            settle(&mut worker);
            // The real handles, found again by card.
            let view = observe(&worker.game, 0).unwrap();
            let mut taken: Vec<ObjectHandle> = vec![];
            for (id, _) in row.board {
                let found = view.view.objects.iter().find(|o| {
                    o.zone == mtg_core::Zone::Battlefield
                        && o.oracle_id == *id
                        && !taken.contains(&o.handle)
                });
                taken.push(found.unwrap().handle.clone());
            }
            let mut staged: Vec<_> = (row.staged.iter())
                .map(|(at, pays)| PlannedMana {
                    source: taken[*at].clone(),
                    option: 0,
                    output: Some(0),
                    hybrid: vec![],
                    pays: pays.map(|part| mtg_core::ManaUse::Part { part }),
                    takes: vec![],
                })
                .collect();
            for (step, to) in row.funds {
                let source = taken[*to].clone();
                staged[*step].pays = Some(mtg_core::ManaUse::Source { source });
            }
            for (step, object) in row.takes {
                staged[*step].takes = vec![taken[*object].clone()];
            }
            let reserve: Option<Vec<_>> = row.reserve.map(|pick| {
                let pick = pick.map(|part| ReservePick {
                    mana: mtg_core::PickedMana::Pool { group: 0 },
                    pays: mtg_core::ManaUse::Part { part },
                    amount: 1.into(),
                });
                pick.into_iter().collect()
            });
            let token = view.decision.unwrap().id;
            let expected_revision = Counter::new(worker.host.viewer_cursors[0]);
            let ask = PaymentAdviceRequest {
                protocol_version: mtg_server::protocol::PROTOCOL_VERSION,
                expected_revision: expected_revision.clone(),
                token: token.clone(),
                staged: staged.clone(),
                reserve: reserve.clone(),
            };
            let resume = worker.resume(0).unwrap();
            let shown = PaymentAdviceResponse::for_publication(&worker.catalog, ask, resume);
            let shown = shown.unwrap().staged;
            assert_eq!(shown.is_some(), row.left.is_some(), "row {n}");
            let (mut plan, mut reserve, mut progress) = (staged, reserve, None);
            if let Some(shown) = shown {
                progress = Some(shown.paid);
                if row.auto {
                    assert!(progress.is_some_and(|paid| !paid.covered), "row {n}");
                    plan.extend(shown.fill);
                    reserve
                        .iter_mut()
                        .for_each(|r| r.extend(shown.fill_reserve.clone()));
                    progress = shown.projected;
                }
            }
            let pay = AutoPay {
                expected_revision,
                token,
                plan: Some(plan),
                taps: vec![],
                reserve,
            };
            let (mut status, paying) = pilot(&mut worker, Some(pay));
            assert_eq!(paying, row.left.is_some(), "row {n}");
            let Some(left) = row.left else { continue };
            while status == ExecutionStatus::Running {
                status = worker.step(Instant::now(), Worker::advance).unwrap();
            }
            let view = observe(&worker.game, 0).unwrap().view;
            assert!(
                view.stack.iter().all(|spell| spell.cast_complete),
                "row {n}"
            );
            let untapped = |handle: &ObjectHandle| {
                let object = view.objects.iter().find(|o| o.handle == *handle);
                object.is_some_and(|o| !o.tapped)
            };
            let mut graves = view.objects.iter().map(|o| &o.zone);
            let grave = mtg_core::Zone::Graveyard { owner: PlayerId(0) };
            assert!(graves.any(|zone| *zone == grave), "row {n}");
            let kept: Vec<_> = taken.iter().map(untapped).collect();
            let expected: Vec<_> = row.board.iter().map(|(_, kept)| *kept).collect();
            assert_eq!(kept, expected, "row {n}");
            let progress = progress.unwrap();
            let told: Vec<_> = progress.left.iter().filter_map(|mana| mana.color).collect();
            let floats: Vec<_> = view.players[0].mana.iter().map(|mana| mana.color).collect();
            assert!(progress.covered, "row {n}");
            assert_eq!((&told[..], &floats[..]), (left, left), "row {n}");
        }
    }
}
