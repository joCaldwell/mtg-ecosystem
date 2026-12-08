//! CR 107.1b, 603.4, 613.4: intervening conditions count distinct signed
//! powers of creatures as derived at each check.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::KeywordAbility;

const WARDENS: &str = record!("0604ed6c-a85f-41da-a163-0c414e57d133");
const CAVALRY: &str = record!("edfd2614-8875-4741-b64b-390afc0d2376");
const MYSTIC_SUBDUAL: &str = record!("fdd423d5-f19b-4bb2-98ca-75cc3c058d32");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const TAINTED_STRIKE: &str = record!("95a53dd7-76dc-46f1-8833-fafd02ba49c4");
const FERRY: &str = record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");

fn cast_on(g: &mut Game, spell: u32, target: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(spell));
    Driver::pick_object(g, target);
    Driver::pay(g, lands);
}

#[test]
fn wardens_distinguishes_negative_and_zero_power_then_rechecks_after_restore() {
    for respond in [false, true] {
        let cards = &[WARDENS, MYSTIC_SUBDUAL, ORNITHOPTER, TAINTED_STRIKE];
        let board = board_with(compiled(cards, false), TurnStep::PrecombatMain)
            .permanent_or_hand("Dawnhart Wardens", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Ornithopter", 0, 0, false)
            .permanent_or_hand("Mystic Subdual", 0, 0, true)
            .permanent_or_hand("Tainted Strike", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false);
        let mut g = Game::with_trace(prepare(board), TraceMode::Detailed);
        let [wardens, elves, ornithopter] = [0, 1, 2].map(|id| Driver::object(&g, id));
        cast_on(&mut g, 3, elves, &[5, 6]);
        settle(&mut g);
        assert_eq!(g.characteristics(elves).unwrap().power, Some((-1).into()));
        assert_eq!(
            g.characteristics(ornithopter).unwrap().power,
            Some(0.into())
        );
        drive(&mut g, &[], triggered);
        assert_eq!(g.state.rules.turn.step, TurnStep::BeginningCombat);
        assert_eq!(intervening(&g, wardens), [(true, true)]);
        assert_recoverable((&g).into());
        let snapshot = g.snapshot().unwrap();
        let mut g = restore_snapshot(&g, &snapshot);

        if respond {
            cast_on(&mut g, 4, elves, &[7]);
            drive(&mut g, &[], triggered);
            assert_eq!(g.characteristics(elves).unwrap().power, Some(0.into()));
        }
        settle(&mut g);
        assert_eq!(intervening(&g, wardens), [(true, true), (false, !respond)]);
        let power = if respond { 3 } else { 4 };
        assert_eq!(
            g.characteristics(wardens).unwrap().power,
            Some(power.into())
        );
        assert_recoverable((&g).into());
    }
}

#[test]
fn cavalry_counts_a_crewed_vehicle_and_cannot_trigger_after_collection() {
    for crewed in [false, true] {
        let board = board_with(compiled(&[CAVALRY, FERRY], false), TurnStep::PrecombatMain)
            .permanent_or_hand("Candlelit Cavalry", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Skybox Ferry", 0, 0, false)
            .permanent_or_hand("Giant Growth", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false);
        let mut g = Game::with_trace(prepare(board), TraceMode::Detailed);
        let [cavalry, elves, ferry] = [0, 1, 3].map(|id| Driver::object(&g, id));
        assert_eq!(g.characteristics(ferry).unwrap().power, None);
        if crewed {
            Driver::action(
                &mut g,
                Action::ActivateAbility {
                    object: ferry,
                    ability: ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            Driver::pick_object(&mut g, cavalry);
            Driver::answer(
                &mut g,
                u64::MAX,
                Answer::Pick {
                    picks: vec![vec![]],
                },
            );
            settle(&mut g);
            assert_eq!(g.characteristics(ferry).unwrap().power, Some(4.into()));
        }
        drive(&mut g, &[], |g| {
            g.state.rules.turn.step == TurnStep::BeginningCombat
        });
        assert_eq!(intervening(&g, cavalry), [(true, crewed)]);
        assert_eq!(triggered(&g), crewed);
        assert_recoverable((&g).into());
        let snapshot = g.snapshot().unwrap();
        let mut g = restore_snapshot(&g, &snapshot);

        if !crewed {
            cast_on(&mut g, 4, elves, &[5]);
        }
        settle(&mut g);
        if crewed {
            assert_eq!(intervening(&g, cavalry), [(true, true), (false, true)]);
        } else {
            assert_eq!(g.characteristics(elves).unwrap().power, Some(4.into()));
            assert_eq!(intervening(&g, cavalry), [(true, false)]);
        }
        assert_eq!(g.has_keyword(cavalry, KeywordAbility::Trample), crewed);
        assert_recoverable((&g).into());
    }
}
