//! CR 111.1, 400.7, 603.7c–d, 607.3, 614.16: delayed resolution-trigger capture of created tokens.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, setup};

const RAKDOS_GUILDMAGE: &str = record!("650949ca-609b-46c5-bc6b-6f782cdcb6d2");
const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const TIDAL_WAVE: &str = record!("c5f5b7e5-af1e-4c8a-8d44-3e2152955d4e");
const CONTROL_MAGIC: &str = record!("cd0d7141-46d2-4aa3-bc77-6b3b4513803e");

fn run_until(g: &mut Game, q: u64, done: impl Fn(&Game, &Decision<Rules>) -> bool) {
    for _ in 0..400 {
        let d = Driver::request(g, q);
        let ans = match d.reason {
            Reason::Priority if done(g, &d) => return,
            Reason::Priority => default_answer(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            r => panic!("unexpected {r:?}"),
        };
        g.reply(&d, ans);
    }
    panic!("never reached {:?}", g.turn());
}

fn tokens(g: &Game) -> Vec<ObjectId> {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card))
        .map(|o| o.id)
        .collect()
}

fn exiled(g: &Game) -> Vec<ObjectId> {
    g.trace()
        .occurrences()
        .filter_map(|e| e.actual.movement.as_ref())
        .filter(|m| m.destination == Zone::Exile)
        .map(|m| m.previous)
        .collect()
}

fn at_end(turn: u64, trigger: bool) -> impl Fn(&Game, &Decision<Rules>) -> bool {
    move |g, d| {
        g.turn().number == turn
            && g.turn().step == TurnStep::End
            && (!g.state.rules.stack.is_empty()) == trigger
            && (!trigger || d.player == PlayerId(0))
    }
}

#[test]
fn rakdos_guildmage_and_doubling_season_created_captures() {
    for q in [1, u64::MAX] {
        // Two activations: precombat token exiled this end step; end-step token waits until next turn's end step.
        let mut g = setup(
            &[RAKDOS_GUILDMAGE],
            "any; profile=s3d-d4-created-capture; 0B Rakdos Guildmage; 0B Mountain*8; libs Island*8",
        );
        let turn = g.turn().number;
        exec(&mut g, "use 0.1 pay=1..=4 prio");
        run_until(&mut g, q, |g, _| g.state.rules.stack.is_empty());
        let [first] = tokens(&g)[..] else {
            panic!("one goblin")
        };
        exec(&mut g, "restore; recover");
        run_until(&mut g, q, at_end(turn, true));
        exec(&mut g, "restore; recover; use 0.1 pay=5..=8 prio");
        run_until(&mut g, q, |g, _| g.state.rules.stack.is_empty());
        let [second] = tokens(&g)[..] else {
            panic!("second goblin")
        };
        assert!(second.card != first.card && exiled(&g) == [first]);
        exec(&mut g, "restore; recover");
        run_until(&mut g, q, |g, _| {
            g.turn().number == turn + 1 && g.turn().step == TurnStep::End
        });
        assert_eq!(tokens(&g), [second]);
        exec(&mut g, "restore; recover");
        run_until(&mut g, q, at_end(turn + 1, false));
        assert!(tokens(&g).is_empty() && exiled(&g) == [first, second]);
        exec(&mut g, "restore; recover");

        // Doubling Season: captures both Goblins; forged capture mutations are rejected.
        let mut g = setup(
            &[RAKDOS_GUILDMAGE, DOUBLING_SEASON],
            "any; profile=s3d-d4-created-capture; 0B Rakdos Guildmage; 0B Doubling Season; 0B Mountain*4; libs Island*8",
        );
        let turn = g.turn().number;
        exec(&mut g, "use 0.1 pay=2..=5 prio");
        run_until(&mut g, q, |g, _| g.state.rules.stack.is_empty());
        let goblins = tokens(&g);
        assert_eq!(goblins.len(), 2);
        exec(&mut g, "restore; recover");
        let (mtn, src) = (
            serde_json::to_value(g.obj(2)).unwrap(),
            serde_json::to_value(g.obj(0)).unwrap(),
        );
        #[allow(clippy::type_complexity)]
        let edits: [&dyn Fn(&mut Vec<serde_json::Value>); 4] = [
            &|c| drop(c.pop()),
            &Vec::clear,
            &|c| c[1]["prior"] = mtn.clone(),
            &|c| c[0]["prior"] = src.clone(),
        ];
        for edit in edits {
            reject_forged(
                &g,
                |s| {
                    let c = s["resolution_triggers"]
                        .as_object_mut()
                        .unwrap()
                        .values_mut()
                        .next()
                        .unwrap()[0]["taken"][0]["result"]["objects"]
                        .as_array_mut()
                        .unwrap();
                    assert_eq!(c.len(), 2);
                    edit(c);
                },
                "delayed trigger taken entry invariant",
            );
        }
        run_until(&mut g, q, at_end(turn, true));
        exec(&mut g, "restore; recover");
        run_until(&mut g, q, at_end(turn, false));
        let mut moved = exiled(&g);
        moved.sort();
        assert!(tokens(&g).is_empty() && moved == goblins);
        exec(&mut g, "restore; recover");
    }
}

#[test]
fn tidal_wave_sacrifices_controlled_walls_after_spell_leaves() {
    for q in [1, u64::MAX] {
        for steal in [false, true] {
            let mut g = setup(
                &[TIDAL_WAVE, DOUBLING_SEASON, CONTROL_MAGIC],
                "any; profile=s3d-d4-created-capture; seed=7; unstarted; 0H Tidal Wave; 0B Doubling Season; 0B Island*3; 1H Control Magic; 1B Island*4; libs Island*8",
            );
            let turn = g.turn().number + 1;
            run_until(&mut g, q, |g, d| {
                g.turn().number == turn
                    && g.turn().step == TurnStep::PrecombatMain
                    && d.player == PlayerId(0)
            });
            exec(&mut g, "cast 0; pay 2..=4");
            run_until(&mut g, q, |g, _| g.state.rules.stack.is_empty());
            let [first, second] = tokens(&g)[..] else {
                panic!("two walls")
            };
            let spell = g.obj(0);
            check(&g, "zone 0=G0");
            exec(&mut g, "restore; recover");
            reject_forged(
                &g,
                |s| {
                    s["resolution_triggers"]
                        .as_object_mut()
                        .unwrap()
                        .values_mut()
                        .next()
                        .unwrap()[0]["creator_program"]["mode"] = 1.into();
                },
                "missing resolution trigger creator program",
            );
            if steal {
                run_until(&mut g, q, |_, d| d.player == PlayerId(1));
                exec(&mut g, "cast 5");
                Driver::pick_object(&mut g, first);
                exec(&mut g, "pay 6..=9");
                run_until(&mut g, q, |g, _| g.state.rules.stack.is_empty());
                assert_eq!(g.current(first).unwrap().controller, PlayerId(1));
            }
            run_until(&mut g, q, at_end(turn, true));
            let trig = g.top().unwrap();
            let tsrc = trig.source.unwrap();
            assert!(
                trig.controller == PlayerId(0)
                    && tsrc.card == spell.card
                    && tsrc.incarnation < spell.incarnation
            );
            exec(&mut g, "restore; recover");
            run_until(&mut g, q, at_end(turn, false));
            let moves: Vec<_> = g
                .trace()
                .occurrences()
                .filter_map(|e| match e.proposed {
                    ProposedEvent::Sacrifice { player, object } => {
                        Some((e.id.batch, player, object))
                    }
                    _ => None,
                })
                .collect();
            let batch = moves[0].0;
            if steal {
                assert!(moves == [(batch, PlayerId(0), second)] && tokens(&g) == [first]);
            } else {
                assert!(
                    moves == [(batch, PlayerId(0), first), (batch, PlayerId(0), second)]
                        && tokens(&g).is_empty()
                );
            }
            exec(&mut g, "restore; recover");
        }
    }
}
