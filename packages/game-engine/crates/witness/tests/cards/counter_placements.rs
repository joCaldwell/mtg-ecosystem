//! Counter placement triggers: per-counter binding, forged pending-trigger lies, Hapatra per-holder, and Saga main-phase lore.
use super::*;
use mtg_contracts::kir::{EventPattern, Pred};
use mtg_core::HistoryFact;
use mtg_witness::{exec, setup};

const NEST: &str = record!("1f21cf59-6390-44b4-ab2e-ef290dfd8c85");
const HAPATRA: &str = record!("a8ddea1c-8d80-49c1-a5b4-630d5e51d66e");
pub(super) const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const HISTORY_BENALIA: &str = record!("c15bb7eb-aaaa-4468-9641-8f706d6137e8");

fn zenith_game(watcher: &str, card: &str) -> Game {
    let mut g = setup(
        &[BLACK_SUNS_ZENITH, watcher, DOUBLING_SEASON],
        &format!(
            "0H Black Sun's Zenith; 0B Swamp*3; 0B {card}; 0B Doubling Season; 0B Colossal Dreadmaw; 1B Colossal Dreadmaw; 0H Unsummon; 0B Island; libs Island*2"
        ),
    );
    exec(&mut g, "cast 0; x 1; pay 1..=3; to_pending");
    g
}

fn token_counts(g: &Game) -> Vec<u32> {
    g.trace()
        .occurrences()
        .filter_map(|o| match o.proposed {
            ProposedEvent::CreateTokens { count, .. } => Some(count),
            _ => None,
        })
        .collect()
}

#[test]
fn nest_of_scarabs_and_hapatra_counter_placement_bindings() {
    let mut g = zenith_game(NEST, "Nest of Scarabs");
    assert_recoverable_pending(&g);
    for lie in [
        "amount",
        "omit",
        "holder",
        "placer",
        "missing_receipt",
        "receipt_amount",
    ] {
        let mut j: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        let t = j["state"]["pending_triggers"].as_array_mut().unwrap();
        match lie {
            "amount" => t[0]["binding"]["amounts"] = t[1]["binding"]["amounts"].clone(),
            "omit" => {
                t[0]["binding"].as_object_mut().unwrap().remove("amounts");
            }
            "holder" => {
                t[0]["witness"]["change"]["holder"] = t[1]["witness"]["change"]["holder"].clone()
            }
            "placer" => t[0]["witness"]["change"]["placed_by"] = serde_json::json!([1]),
            "missing_receipt" => j["state"]["history"]["records"]
                .as_array_mut()
                .unwrap()
                .retain(|r| r["fact"]["fact"] != "counters_changed"),
            _ => {
                j["state"]["history"]["records"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|r| r["fact"]["fact"] == "counters_changed")
                    .unwrap()["fact"]["change"]["current"] = "9".into()
            }
        }
        let forged: Snapshot = serde_json::from_value(j).unwrap();
        let mut branch = g.fork();
        branch.state = forged.state;
        assert!(branch.validate_state().is_err(), "accepted {lie}");
    }
    exec(
        &mut g,
        "req; chk reason=0:OrderTriggers; order 1,0; req; chk reason=Priority; chk stack=2",
    );
    assert_recoverable_pending(&g);
    exec(&mut g, "cast 8; t 6; pay 9; settle; chk zone 6=H0");
    let mut counts = token_counts(&g);
    counts.sort();
    assert_eq!(counts, [1, 2]);

    let mut g = zenith_game(HAPATRA, "Hapatra, Vizier of Poisons");
    exec(&mut g, "req; chk reason=Priority; chk stack=3; settle");
    assert_eq!(token_counts(&g), [1, 1, 1]);
}

#[test]
fn saga_main_phase_lore_uses_active_player_and_keeps_chapter_crossings() {
    let mut cat = mtg_witness::catalog(&[HISTORY_BENALIA]);
    let mut trig = mtg_witness::lower(NEST).triggered.remove(0);
    trig.condition = TriggerCondition::on(EventPattern::CountersChanged {
        object: Pred::default(),
        counter: mtg_contracts::kir::CounterPick::Named(CounterKind::Lore),
        removed: false,
        by: Some(PlayerExpr::you(Context::Triggered)),
        occurs: Default::default(),
    });
    let watch = cat
        .definitions
        .iter_mut()
        .find(|d| d.name == "Sol Ring")
        .unwrap();
    watch.triggered.push(trig);
    (watch.source_labels, watch.capabilities) = (None, watch.requirements());
    let mut g = Board::new(cat, "general-counter-placement")
        .step(TurnStep::PrecombatMain)
        .battlefield(0, "Sol Ring")
        .battlefield(0, "History of Benalia")
        .battlefield(1, "History of Benalia")
        .libraries("Island", 8)
        .game(TraceMode::Detailed);
    let [own, other] = [g.obj(1), g.obj(2)];
    let saw_lore = |g: &Game, obj: ObjectId, p: u8| {
        assert!(g.state.rules.history.records.iter().any(|r| matches!(&r.fact, HistoryFact::CountersChanged { change, route, .. }
        if change.counter == CounterKind::Lore && change.placed_by == [PlayerId(p)] && serde_json::to_value(route).unwrap() == "main_phase_lore"
        && matches!(change.holder, CounterHolder::Object { object, .. } if object == obj))))
    };
    exec(&mut g, "to_main 1; chk stack=1");
    assert!(g.top().unwrap().source == Some(other) && !crate::placed_on_creature(&g, 1));
    saw_lore(&g, other, 1);
    // Lore counts prove no chapter crossed during seats 2 and 3's turns.
    exec(
        &mut g,
        "to_main 0; chk stack=2; chk ctr 1:lore=1; chk ctr 2:lore=1",
    );
    assert!(
        !crate::placed_on_creature(&g, 0)
            && g.state.rules.stack.iter().any(|r| r.source == Some(own))
            && g.state
                .rules
                .stack
                .iter()
                .any(|r| r.source == Some(g.obj(0)))
    );
    saw_lore(&g, own, 0);
    assert_recoverable_pending(&g);
    exec(&mut g, "settle");
}

#[test]
fn counters_of_several_kinds_are_put_and_removed() {
    const GLISSA: &str = record!(witness_only "8859a692-d107-4de2-9110-4681fc2761c7");
    const ARMORER: &str = record!(witness_only "5bbd27b1-0afd-4d98-a73c-c348c8f08625");
    const DREADMAW: &str = record!("08c7db90-c0cf-4482-b7ee-bb033e5996d2");
    run_cases(&[
        (
            "CR 122.1a, 609.3: signed pairs add up, and the player shares a removal among the kinds",
            &[GLISSA, ARMORER, DREADMAW],
            "any; 0B Glissa Sunslayer; 0B Dwarven Armorer*3; 0B Colossal Dreadmaw; 0B Mountain*3; 0H Mountain*3; libs Forest*8",
            "act 1; t 4; pay 5; pickc 8; to_choice; inst 0; settle; act 2; t 4; pay 6; pickc 9; to_choice; inst 1; settle; act 3; t 4; pay 7; pickc 10; to_choice; inst 1; settle; chk pt 4=8/7; to BeginCombat; atk 0->1; to_choice; mode 2; t 4; to_choice; num 2; restore; div ctr:+1/+0,ctr:+0/+1; settle; recover",
            "ctr 4:+1/+0=1; ctr 4:+0/+1=0; pt 4=7/6",
        ),
        (
            "CR 122.1e, 606.3: a planeswalker's own trigger adds loyalty, and any permanent can lose it",
            &[
                GLISSA,
                record!(witness_only "0d60c095-4c6c-4618-8ef3-508f3d454efa"),
            ],
            "any; 0B Glissa Sunslayer; 0H Ajani Resolute; 0B Plains*2; libs Forest*8",
            "play 1 pay=2..=3; settle; act 1; settle; chk ctr 1:loyalty=3; to BeginCombat; atk 0->1; to_choice; mode 2; t 1; to_choice; num 2; settle",
            "ctr 1:loyalty=1; life 0=41; zone 1=B",
        ),
    ]);
}

#[test]
fn permanents_enter_with_counters_for_what_came_before() {
    const BEARS: &str = record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0");
    run_cases(&[
        (
            "CR 614.12, 616.1f: a type chosen on entry qualifies for another giver",
            &[record!(witness_only "1f91297a-ec2b-4ea8-9198-aa1daac20ff8")],
            "any; 0H Metallic Mimic*2; 0B Forest*4; libs Forest*8",
            "play 0 pay=2..=3 prio; choice; ctype Elf; settle; play 1 pay=4..=5 prio; choice; ctype Elf; settle",
            "ctr 1:+1=1; pt 1=3/2",
        ),
        (
            "CR 614.12: each giver reads itself for the number and the entrant for the kind",
            &[
                record!(witness_only "c0891157-f3dd-4866-866f-fd13e9be9633"),
                record!(witness_only "6cf8a502-6620-460f-8fab-b4ede28beb11"),
                record!(witness_only "1f91297a-ec2b-4ea8-9198-aa1daac20ff8"),
                BEARS,
            ],
            "any; 0B Arwen, Weaver of Hope; 0B Curator Beastie; 0H Metallic Mimic; 0H Grizzly Bears; 0B Forest*4; libs Forest*8",
            "play 2 pay=4..=5 prio; choice; ctype Bear; settle; chk ctr 2:+1=3; play 3 pay=6..=7; settle; recover",
            "ctr 3:+1=2; pt 3=4/4",
        ),
        (
            "CR 614.12, 700.4: a death earlier this turn counts, one still to come doesn't",
            &[
                record!(witness_only "be1fc2cf-00b8-424f-b683-3743fba285c9"),
                record!("4457ed35-7c10-48c8-9776-456485fdf070"),
                BEARS,
            ],
            "any; 0H Festerhide Boar*2; 0H Lightning Bolt; 1B Grizzly Bears; 0B Forest*8; 0B Mountain; libs Forest*8",
            "play 0 pay=4..=7; settle; play 2 t=3 pay=12; settle; play 1 pay=8..=11; settle",
            "ctr 0:+1=0; ctr 1:+1=2; pt 1=5/5",
        ),
        (
            "CR 702.38a: any number of cards sharing a creature type, each shown and worth three",
            &[
                record!(witness_only "5cb73cd3-2cd2-45e2-a593-a498a73b2cf5"),
                record!("05a6a571-643e-429e-8e5c-1c3f8b0dc746"),
                BEARS,
            ],
            "any; 0H Kilnmouth Dragon; 0H Utvara Hellkite*2; 0H Grizzly Bears; 0B Mountain*7; libs Forest*8",
            "play 0 pay=4..=10 prio; choice; chk offer_objs=1,2; restore; pickc 1; settle; recover",
            "ctr 0:+1=3; pt 0=8/8; hand 0=3; known 1=1/",
        ),
        (
            "CR 701.20a: a revealed card stays in the hand, so it serves both that enter at once",
            &[
                record!(witness_only "e5223a09-f732-4747-8914-e6546ab0ef4c"),
                record!(witness_only "5cb73cd3-2cd2-45e2-a593-a498a73b2cf5"),
                record!("05a6a571-643e-429e-8e5c-1c3f8b0dc746"),
            ],
            "any; 0H Rise of the Dark Realms; 0G Kilnmouth Dragon*2; 0H Utvara Hellkite; 0B Swamp*9; libs Forest*8",
            "play 0 pay=4..=12 prio; choice; pickc 3; choice; restore; chk offer_objs=3; pickc 3; settle; recover",
            "ctr 1:+1=3; ctr 2:+1=3; hand 0=1",
        ),
        (
            "CR 400.2: a hand with nothing to show is asked all the same",
            &[
                record!(witness_only "5cb73cd3-2cd2-45e2-a593-a498a73b2cf5"),
                BEARS,
            ],
            "any; 0H Kilnmouth Dragon; 0H Grizzly Bears; 0B Mountain*7; libs Forest*8",
            "play 0 pay=2..=8 prio; choice; chk offer_objs=-; restore; pickc -; settle; recover",
            "ctr 0:+1=0; zone 0=B; hand 0=1",
        ),
    ]);
}
