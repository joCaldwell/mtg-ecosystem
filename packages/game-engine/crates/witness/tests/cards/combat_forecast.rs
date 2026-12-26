//! CR 510, 702.4, 702.19, 702.90, 708.5, 903.10a: what an attack would do is what it then does.
use mtg_contracts::kir::PlayerCounterKind;
use mtg_core::testkit::*;
use mtg_witness::{exec, record, setup};

const TRUE_CONVICTION: &str = record!("fc299c1c-50f3-492a-b6b8-a3664bb72ab7");
const DREADMAW: &str = record!("08c7db90-c0cf-4482-b7ee-bb033e5996d2");
const GLISTENER_ELF: &str = record!("9d95d173-5c7f-4e0c-bcdc-9b90fcd7339b");
const SYPHONER: &str = record!(witness_only "1b27303b-756e-45b9-956f-6bbbd83d31ab");
const DICTATE: &str = record!("3d960d33-623a-4415-ae00-f8cffbc15f5a");
const URZAS_ARMOR: &str = record!("e5fa232a-c8f2-4532-88bf-60d1223181b0");
const EMPERION: &str = record!("bcd2f70c-36c2-44b2-9d4b-1000e9bb62b6");
const ANGEL: &str = record!("b148578c-c0bf-4785-b97c-4b6f83028008");
const ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const PATH: &str = record!("d683d985-9888-4d21-8b5f-69e69ce4a03b");
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");

/// `seat`'s rows, each as `player: damage life poison commander totals loss`,
/// a planeswalker's as `player's: damage loyalty 0`.
pub(super) fn told(rows: &[CombatForecast]) -> String {
    let row = |row: &CombatForecast| {
        let result = row.result.as_ref().map_or(" ?".to_owned(), |r| {
            let commanders: String = (r.commanders.iter())
                .map(|c| format!(" c{}", c.damage))
                .collect();
            let loses = r.loses.map_or(String::new(), |why| format!(" {why:?}"));
            format!(" {} {} {}{commanders}{loses}", r.damage, r.life, r.poison)
        });
        let of = if row.permanent.is_some() { "'s" } else { "" };
        format!("{}{of}:{result}", row.player.0)
    };
    rows.iter().map(row).collect::<Vec<_>>().join("; ")
}

/// Cards, board, attacks, the block, and the rows told after each declaration.
type Case<'a> = (
    &'a [&'a str],
    &'a str,
    &'a [(u32, u8)],
    Option<(u32, u32)>,
    [&'a str; 2],
);

/// Attack, then block, each drafted first: a draft reads as the declaration it
/// becomes. `want` tells seat 0's rows after each, and then they come true.
fn foretell((cards, board, attacks, block, want): Case, opening: &str) {
    let mut g = setup(cards, &format!("any; {board}; libs Forest*8"));
    exec(&mut g, opening);
    for history in g.state.rules.commanders.records.values_mut() {
        history.combat_damage.insert(PlayerId(1), 19.into());
    }
    let mut rows = vec![];
    for (step, want) in ["to DeclareAttackers", "to DeclareBlockers"]
        .iter()
        .zip(want)
    {
        exec(&mut g, step);
        let d = g.req();
        let answer = if d.reason == Reason::Attackers {
            let on = |&(card, seat): &(u32, u8)| (g.obj(card), PlayerId(seat));
            d.attack(attacks.iter().map(on).collect())
        } else {
            d.block(block.iter().map(|&(a, b)| (g.obj(a), g.obj(b))).collect())
        };
        let Answer::Pick { picks } = &answer else {
            panic!("{d:?}")
        };
        let before = g.state_digest();
        let draft = g.draft_combat_forecast(d.player, picks).unwrap();
        assert_eq!(g.state_digest(), before, "a forecast changes nothing");
        assert_eq!(
            draft[0].blocks,
            d.reason == Reason::Blockers && block.is_some()
        );
        g.reply(&d, answer);
        g.req();
        let seats = g.combat_forecasts();
        assert_eq!(told(&draft), told(&seats[d.player.0 as usize]), "{board}");
        rows = seats[0].clone();
        assert_eq!(told(&rows), want, "{board}");
        assert_eq!(rows[0].blocks, d.reason == Reason::Blockers);
        if !opening.is_empty() {
            assert_eq!(told(&seats[3]), "1: 4 36 0", "CR 708.5: {board}");
            // As while the spell that killed it still asks: its death would show it.
            let mut dying = g.fork();
            let card = dying.state.rules.objects.get_mut(&g.obj(0).card).unwrap();
            card.marked_damage = 2.into();
            assert_eq!(told(&dying.combat_forecasts()[3]), "1: ?", "CR 708.9");
        }
    }
    if rows.iter().all(|row| row.result.is_some()) {
        exec(&mut g, "to Main2");
    }
    for row in &rows {
        let Some(result) = &row.result else { continue };
        let alive = g.live_players().contains(&row.player);
        assert_eq!(alive, result.loses.is_none(), "{board}");
        if alive {
            let player = &g.state.rules.players[row.player.0 as usize];
            let poison = player.counters.get(&PlayerCounterKind::Poison);
            assert_eq!(player.life, result.life, "{board}");
            assert_eq!(poison.cloned().unwrap_or_default(), result.poison);
        }
    }
}

#[test]
fn a_forecast_says_what_the_attack_then_does() {
    let lethal = "1: 2 38 0 c21 CommanderDamage";
    let cases: [Case; 7] = [
        // A double striking trampler kills its blocker first, then hits in full.
        (
            &[TRUE_CONVICTION, DREADMAW],
            "0B Colossal Dreadmaw; 0B Grizzly Bears; 0B True Conviction; 1B Grizzly Bears",
            &[(0, 1), (1, 2)],
            Some((3, 0)),
            ["1: 12 28 0; 2: 4 36 0", "1: 10 30 0; 2: 4 36 0"],
        ),
        (
            &[GLISTENER_ELF, DICTATE],
            "0B Glistener Elf; 0B Grizzly Bears; 0B Dictate of the Twin Gods",
            &[(0, 1), (1, 1)],
            None,
            ["1: 4 36 2"; 2],
        ),
        // CR 702.164c: toxic's poison comes in addition to the damage.
        (
            &[GLISTENER_ELF, SYPHONER],
            "0B Glistener Elf; 0B Pestilent Syphoner",
            &[(0, 1), (1, 1)],
            None,
            ["1: 1 39 2"; 2],
        ),
        (
            &[EMPERION],
            "0B Grizzly Bears; 1B Platinum Emperion",
            &[(0, 1)],
            None,
            ["1: 2 40 0"; 2],
        ),
        (&[], "0B! Grizzly Bears", &[(0, 1)], None, [lethal; 2]),
        // CR 704.3: the next check finds the loss once the Angel has died blocking.
        (
            &[ANGEL, DREADMAW],
            "0B! Grizzly Bears; 0B Colossal Dreadmaw; 1B Platinum Angel",
            &[(0, 1), (1, 1)],
            Some((2, 1)),
            ["1: 8 32 0 c21", "1: 4 36 0 c21 CommanderDamage"],
        ),
        // CR 616.1: the player attacked orders the two.
        (
            &[DICTATE, URZAS_ARMOR],
            "0B Grizzly Bears; 0B Dictate of the Twin Gods; 1B Urza's Armor",
            &[(0, 1)],
            None,
            ["1: ?"; 2],
        ),
    ];
    for case in cases {
        foretell(case, "");
    }
    // CR 120.3c: an attacked planeswalker has its own row, drafted or declared.
    let mut g = setup(
        &[crate::planeswalker::JACE, DREADMAW],
        "any; 0B Colossal Dreadmaw; 0B Grizzly Bears; 1B Jace Beleren; libs Forest*8",
    );
    exec(&mut g, "to DeclareAttackers");
    let d = g.req();
    let jace = Candidate::Object { object: g.obj(2) };
    let on = [
        Candidate::Player {
            player: PlayerId(1),
        },
        jace,
    ]
    .map(|c| vec![d.index(&c).unwrap()]);
    let draft = g.draft_combat_forecast(d.player, &on).unwrap();
    g.reply(&d, Answer::Pick { picks: on.to_vec() });
    g.req();
    let rows = &g.combat_forecasts()[0];
    assert_eq!(
        (told(&draft), told(rows)),
        (told(rows), "1: 6 34 0; 1's: 2 1 0".into())
    );
    exec(&mut g, "to Main2; chk life 1=34; chk ctr 2:loyalty=1");
    // Only its controller learns that the face-down first striker is lethal.
    let hidden: Case = (
        &[TRUE_CONVICTION, HERMIT],
        "0C! Thelonite Hermit; 0B Forest*3; 0B True Conviction",
        &[(0, 1)],
        None,
        ["1: 4 36 0 c23 CommanderDamage"; 2],
    );
    foretell(hidden, "cast_down 0; pay 1,2,3; settle_stack; to_turn 0");
    // CR 704.5d: a token exiled by the spell that still asks ceases to exist first.
    let mut g = setup(
        &[ALARM, PATH],
        "any; 0B Grizzly Bears; 0B Plains*3; 0H Raise the Alarm; 0H Path to Exile; libs Forest*8",
    );
    exec(
        &mut g,
        "play 4 pay=1,2; atk 0->1; cast 5; t T0; pay 3; choice; opt y; choice; chk reason=0:SearchLibrary; chk zone T0=E",
    );
    assert_eq!(told(&g.combat_forecasts()[0]), "1: 2 38 0");
    exec(&mut g, "pickc -; to Main2; chk life 1=38");
    // CR 616.1, 510.4: the armor choice cannot undo first-strike deaths.
    let g = mtg_witness::run(
        &[
            TRUE_CONVICTION,
            record!("354affb3-1be7-4a9e-91da-2989eb54f62d"),
        ],
        "any; 0B Llanowar Elves; 0H Hyena Umbra*2; 0H Lightning Bolt; 0B Plains*2; 0B Mountain; 0B Grizzly Bears; 1B Grizzly Bears; 0B True Conviction; 1B True Conviction; libs Forest*4",
        "play 1 t=0 pay=4; play 2 t=0 pay=5; atk 7->1; blk 8->7; play 3 t=0 pay=6 prio; to_choice",
        "reason=0:Replacement",
    );
    assert_eq!(told(&g.combat_forecasts()[1]), "1: 0 42 0");
}
