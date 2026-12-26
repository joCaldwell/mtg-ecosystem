//! Turn history predicates: opponent life loss (damage vs prevention vs life payment), previous
//! table turn ("last turn") aging out, and discard history vs plain hand moves.
//! CR 602.5, 603.4.
use mtg_core::{HistoryFact, testkit::*};
use mtg_witness::{check, exec, record, run_cases, setup};

const VULTURE: &str = record!("169d24f3-a308-4a2e-ae25-85dae448994e");
const CLAW: &str = record!("031cfc7d-8bda-454b-b88a-15d3f5fe47e2");
const RESPONSE: &str = record!("0fe66bc0-8eda-4625-a068-6a5de826466f");
const MIRAGE: &str = record!("60733a3a-dfc9-429a-af2d-f0ce9a58d533");
const PROWLER: &str = record!("63e86054-5e9c-48fe-92a1-b71aeb6ee57f");
const SALVE: &str = record!("8da8644c-75a1-4fe9-8e94-900d948d631c");
const GREED: &str = record!("1ff62220-be95-4901-b8d8-812b9a1a1b0a");
const NEONATE: &str = record!("a9a1d92d-150b-48e1-b41b-dd746b7c1626");

fn checkpoint(g: &mut Game, card: u32, triggers: bool) {
    let src = g.obj(card);
    assert_eq!(
        g.state.rules.stack.iter().any(|e| e.source == Some(src)),
        triggers
    );
    assert_recoverable_pending(g);
    *g = restore_snapshot(g, &g.snapshot().unwrap());
}

fn tokens_created(g: &Game) -> usize {
    turn_history(g, 0)
        .filter(|f| matches!(f, HistoryFact::CreatedToken {}))
        .count()
}

#[test]
fn turn_history_life_loss_last_turn_and_discard() {
    // Opponent life loss: damage triggers; prevented damage or self-damage does not; Greed life payment does.
    for (salve, payment, victim, triggers, life1) in [
        (false, false, 1, true, 37),
        (true, false, 1, false, 40),
        (false, false, 0, false, 40),
        (true, true, 1, true, 38),
    ] {
        let mut g = setup(
            &[VULTURE, CLAW, SALVE, GREED],
            "0B Lion Vulture; 0B Hired Claw; 0H Lightning Bolt; 0H Healing Salve; \
             0B Mountain; 0B Plains; 1B Greed; 1B Swamp; 0B Mountain; 0B Sol Ring; libs Island*6",
        );
        check(&g, "can_act 1=n");
        if salve {
            exec(&mut g, "cast 3; mode 1; t p1; pay 5; settle");
        }
        exec(&mut g, &format!("play 2 t=p{victim} pay=4; settle"));
        if payment {
            exec(&mut g, "pass; use 6 pay=7; settle");
        }
        check(
            &g,
            &format!(
                "can_act 1={}; life 1={life1}",
                if triggers { "y" } else { "n" }
            ),
        );
        exec(&mut g, "to End");
        checkpoint(&mut g, 0, triggers);
        exec(&mut g, "settle");
        check(&g, &format!("ctr 0:+1={}", i64::from(triggers)));
        assert_eq!(
            turn_history(&g, 0)
                .filter(|f| matches!(f, HistoryFact::Drew {}))
                .count(),
            usize::from(triggers)
        );
        g.checked_recoverable();
    }

    // First Response ("last turn"): triggers on turn 2 after turn 1 self-Bolt, ages out on turn 3,
    // triggers on turn 4 after seat 1's Bolt on turn 3.
    let mut g = setup(
        &[RESPONSE],
        "0B First Response; 0H Lightning Bolt; 1H Lightning Bolt; 0B Mountain; 1B Mountain; libs Island*6",
    );
    exec(&mut g, "play 1 t=p0 pay=3; settle; to Upkeep");
    checkpoint(&mut g, 0, true);
    exec(&mut g, "settle");
    assert_eq!(tokens_created(&g), 1);
    exec(&mut g, "to_turn 2; chk turn=3; chk step=Upkeep");
    checkpoint(&mut g, 0, false);
    g.pass_until(|_, d| d.reason == Reason::Priority && d.player == PlayerId(1));
    exec(&mut g, "play 2 t=p0 pay=4; settle");
    assert_eq!(tokens_created(&g), 0);
    g.pass_until(|g, d| {
        d.reason == Reason::Priority && g.turn().number == 4 && g.turn().step == TurnStep::Upkeep
    });
    checkpoint(&mut g, 0, true);
    exec(&mut g, "settle; recover");
    assert_eq!(tokens_created(&g), 1);

    // Discard history: playing a land doesn't count; Neonate discard unlocks Prowler & Mirage,
    // survives restore, and ages out by seat 0's next end step (turn 5).
    for discarded in [false, true] {
        let mut g = setup(
            &[MIRAGE, PROWLER, NEONATE],
            "0B Mysterio's Mirage; 0B Gilt-Blade Prowler; 0B Insolent Neonate; \
             0H Mountain; 0B Swamp; libs Forest*6",
        );
        check(&g, "can_act 1=n");
        if discarded {
            exec(&mut g, "act 2; pickc 3; settle");
        } else {
            exec(&mut g, "land 3");
        }
        check(
            &g,
            &format!("can_act 1={}", if discarded { "y" } else { "n" }),
        );
        exec(&mut g, "to End");
        checkpoint(&mut g, 0, discarded);
        exec(&mut g, "settle");
        assert_eq!(tokens_created(&g), usize::from(discarded));
        exec(&mut g, "to_turn 0; to End; chk turn=5");
        checkpoint(&mut g, 0, false);
        assert_eq!(tokens_created(&g), 0);
        g.checked_recoverable();
    }
}

/// CR 120.10, 400.7, 500.7, 508.1a, 608.2i: what was done to a permanent, by
/// one, or on a player's own last turn.
#[test]
fn what_permanents_and_players_did() {
    run_cases(&[
        (
            "Thunder Salvo counts a resolved spell and excludes itself",
            &[record!("d3ce7c83-986f-410a-ae00-6c1c1f918a2b")],
            "any; 0H Thunder Salvo; 0H Lightning Bolt; 1B Colossal Dreadmaw; 0B Mountain*3",
            "play 1 t=p1 pay=3; play 0 t=2 pay=4,5 check",
            "dmg 2=3",
        ),
        (
            "Each opponent loses their own loss again",
            &[record!("b09206a4-8b73-4125-8b79-53f6fd511b16")],
            "any; 0B Wound Reflection; 0H Lightning Bolt; 0B Mountain; libs Island*6",
            "play 1 t=p1 pay=2; to End; settle",
            "life 1=34; life 2=40",
        ),
        (
            "A crime before the creature entered gives it double strike",
            &[record!("852e3d89-64a0-4b32-be2b-b1d6cd7c2f64")],
            "any; 0H Omenport Vigilante; 0H Lightning Bolt; 0B Mountain; 0B Plains*2",
            "play 1 t=p1 pay=2; play 0 pay=3,4 check",
            "has_kw 0=double strike",
        ),
        (
            "Two graveyards of ten do not make one of twenty",
            &[record!("c68964df-51ae-43b0-abea-74735016c13f")],
            "any; 0H Visions of Beyond; 0B Island; 0G Island*10; 1G Forest*10; libs Island*6",
            "play 0 pay=1 check",
            "hand 0=1",
        ),
        (
            "Damage that cannot be prevented still mills twice the incoming amount",
            &[
                record!("92380c57-0a92-48eb-b562-2be149b5792a"),
                record!("6a4ef075-9254-4d36-9572-622833fae54e"),
            ],
            "any; 0B Frenzied Baloth; 1B Angel of Suffering; libs Island*10",
            "atk 0->1; blk -; to Main2",
            "life 1=37; gy 1=6",
        ),
        (
            "A Faerie removed after casting still counts",
            &[
                record!("450a9b73-9024-4103-b9f9-216a2f395cff"),
                record!("a984db23-40ea-428d-829f-e944267280f8"),
            ],
            "any; 0H Faerie Fencing; 0B Faerie Mastermind; 0H Lightning Bolt; 0B Swamp; 0B Mountain; 1B Colossal Dreadmaw",
            "play 0 x=0 t=5 pay=3 prio; play 2 t=1 pay=4 prio; restore; settle",
            "zone 1=G0; pt 5=3/3",
        ),
        (
            "A permanent put onto the battlefield was never kicked",
            &[record!("0c77d37e-791c-415e-b369-55e93147ec34")],
            "any; 0B Skizzik; libs Island*6",
            "to End; settle",
            "zone 0=G0",
        ),
        (
            "The same permanent remembers damage after cleanup",
            &[record!("41129dc1-be88-4198-94f9-032817a79bc7")],
            "any; 0B Karakyk Guardian; libs Island*6",
            "chk has_kw 0=hexproof; atk 0->1; blk -; to_main 1; restore",
            "life 1=34; no_kw 0=hexproof",
        ),
        (
            "A creature's last damage is remembered of it as both die together",
            &[
                record!(witness_only "c640350b-16a5-4227-87fa-8b24fdb367c7"), // Axelrod Gunnarson
                record!("e4bcd4ea-e7cd-4471-8f3b-18bb51d3d70c"),              // Pyroclasm
            ],
            "any; 0B Axelrod Gunnarson; 1B Kamahl, Pit Fighter",
            "to_main 1; atk 1->0; blk 0->1; to_choice; t p1; settle",
            "zone 0=G0; zone 1=G1; life 0=41; life 1=39",
        ),
        (
            "Damage to a creature is not damage to its controller",
            &[record!(witness_only "007161cb-a44b-4443-a53a-dfaacc6cfb86")], // Carnage Wurm
            "any; 0H Carnage Wurm; 0H Lightning Bolt; 1B Colossal Dreadmaw; 0B Mountain; 0B Forest*7",
            "play 1 t=2 pay=3 check; play 0 pay=4..=10 check",
            "dmg 2=3; ctr 0:+1=0",
        ),
        (
            // The asker's own two turns lie between, and it stays that player's last.
            "A player's own last turn outlives the extra turns after it",
            &[
                record!(witness_only "65a64759-3a93-4542-84fc-3af5ccb741f4"), // Avenge
                record!("8d0adc5c-3fdd-4e22-b783-5651f8e57b65"),              // Final Fortune
            ],
            "any; 0H Avenge; 0H Final Fortune; 1B Grizzly Bears; 0B Plains*3; 0B Mountain*2",
            "chk can_cast 0=Cast Avenge=-; to_main 1; atk 2->0; to_main 0; restore; play 1 pay=6,7; to_main 0; restore; chk turn=6; chk can_cast 0=Cast Avenge=2+W,W; play 0 pay=3..=6 check",
            "zone 2=G1; life 0=39",
        ),
        (
            "Pack tactics adds the attackers' power as they were declared",
            &[record!(witness_only "e74c4001-d958-4d2b-b57d-c3601f01580c")], // Battle Cry Goblin
            "0B Battle Cry Goblin; 0B Grizzly Bears; 0B Colossal Dreadmaw",
            "atk 0->1,1->1; to Main2; chk tok 0=0; to_main 1; to_main 0; atk 0->1,2->1; to_choice; pickp 1; settle",
            "tok 0=1",
        ),
        (
            "Damage beyond a creature's toughness is excess",
            &[
                record!(witness_only "a46f9f5c-775c-470d-8935-9556e1bbb23d"), // Maarika
                record!("d4649dd8-9a30-4f7e-8b9d-8edee8b2dbd7"),              // Khalni Hydra
            ],
            "any; 0B Maarika, Brutal Gladiator; 1B Khalni Hydra; 1B Grizzly Bears; 1B Sol Ring",
            "atk 0->1; blk 1->0; to Main2; chk zone 3=B; to_main 1; to_main 0; atk 0->1; blk 2->0; to Main2",
            "zone 3=G1",
        ),
        (
            "A card left a graveyard this turn",
            &[
                record!(witness_only "e28a3f0e-40bd-4293-b5eb-ec9d185c1e1c"), // Essence Anchor
                record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0"),              // Reanimate
            ],
            "0B Essence Anchor; 0H Reanimate; 1G Grizzly Bears; 0G Storm Crow; 0B Swamp",
            "chk can_act 0=n; play 1 t=3 pay=4 check; restore; use 0 check",
            "tok 0=1",
        ),
    ]);
}
