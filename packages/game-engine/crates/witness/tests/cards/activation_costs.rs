//! An activated ability's cost changes, its own or a battlefield static's,
//! from exact current-cut source on private boards (CR 601.2f, 602.2b):
//! "This ability costs {N} less/more to activate for each [public count]" or
//! "if [condition]", and "Activated abilities of [permanents] cost {N} less
//! to activate". Each change is read
//! from its source as a static ability reads it, once, as the activation
//! begins, and locked into the total; increases apply before reductions and
//! generic mana is never reduced below zero (CR 118.7d). Each board is checked
//! for state validity, a snapshot round trip and journal recovery.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::SpellCostChange;
use mtg_core::testkit::*;

use mtg_witness::{check, exec, record, setup};

const TAMIYOS_LOGBOOK: &str = record!("d9356199-4ce3-44fa-9463-90fc134088f9");
const ESQUIRE_OF_THE_KING: &str = record!("3ccaa78e-f3e5-4de4-b53c-cecd73a73b9c");
const GHALTA_PRIMAL_HUNGER: &str = record!("b0b6be0c-41cf-4757-9f0e-87227b6ba6b3");
const THE_GREAT_HENGE: &str = record!("78427103-9543-41fb-b6d4-72963fe87275");
const LORESEEKERS_STONE: &str = record!("28a21e56-b97f-487d-9a89-61c248192cec");
/// "Activated abilities of creatures you control cost {2} less to activate.
/// This effect can't reduce the mana in that cost to less than one mana."
const TRAINING_GROUNDS: &str = record!("8de3eabe-9a8f-4865-beef-a4888c081d39");
/// "Activated abilities of creatures cost {1} less to activate. This effect
/// can't reduce the mana in that cost to less than one mana."
const HEARTSTONE: &str = record!("8f8ebf49-37c5-4da0-9cee-84ad22ab5d37");
/// "... Activated abilities of lands you control cost {1} less to activate.
/// ..."
const BLOSSOMING_TORTOISE: &str = record!("5e1bf23b-7fb0-45ff-8544-fce9fa3eba00");
/// "{T}: Add {C}. {2}: This land becomes a 2/2 Assembly-Worker artifact
/// creature until end of turn. It's still a land. ..."
const MISHRAS_FOUNDRY: &str = record!("b43e9772-6ad4-49c7-9557-b18ee1e4587d");
/// "{2}{B}: This creature gets +3/+3 and gains deathtouch until end of turn."
const KNIGHT_OF_THE_EBON_LEGION: &str = record!("3b4eaa50-dff6-4825-97da-42b2f5554218");
/// "{2}, {T}: Create a 0/1 green Egg creature token with defender. ..."
const ATLA_PALANI: &str = record!("b56cebe0-3752-4ce5-afbd-911543784015");
/// "{2}{R}: Target creature attacks this turn if able."
const HECKLING_FIENDS: &str = record!("4b8fb8dc-f1c5-4994-8a58-4849e7e85539");
/// "{2}, {T}: Add {B} for each Swamp you control."
const CABAL_COFFERS: &str = record!("7358e164-5704-4e78-9b21-6a9bf2a968ce");
/// "Sacrifice a creature: Add {C}{C}."
const ASHNODS_ALTAR: &str = record!("4d18bcba-a346-445e-a182-6cc30b7e066d");
/// "Equip abilities you activate cost {1} less to activate."
const BUREAU_HEADMASTER: &str = record!("c022b5df-1d85-44c0-94a1-d01b345b845b");
/// "Equip costs you pay cost {1} less."
const AURIOK_STEELSHAPER: &str = record!("e3ee8b0e-9bdc-4b9a-b4f9-59189dd6a80d");
/// "Cycling abilities you activate cost {2} less to activate."
const FLUCTUATOR: &str = record!("5ed0c7cc-9969-4387-90f8-3084dd18026b");
/// "Equip {1}"
const SKULLCLAMP: &str = record!("65986c1b-8e51-4604-b685-d82fa7d1263a");
/// "Equip {3}"
const PARIAHS_SHIELD: &str = record!("f2103ab8-a183-4db8-98dd-4146217b5125");
/// "{T}: Untap another target permanent. Cycling {1}{U}"
const VIZIER_OF_TUMBLING_SANDS: &str = record!("699fc7cf-1ad3-4c32-b3e4-49f9a2da4b26");
/// "Flying. Islandcycling {2}"
const SHORELINE_RANGER: &str = record!("606fbf99-d3e3-4131-b991-3cb71c003834");
/// "... Equip abilities you activate that target Cloud cost {2} less to
/// activate."
const CLOUD: &str = record!("8512bd08-ecba-4e0e-b65c-8209764a65e5");
/// "... Equip abilities you activate that target this creature cost {3} less
/// to activate."
const FERVENT_CHAMPION: &str = record!("8de50bda-1ef6-4ccf-9efc-fab10b7eb2e5");

fn mana(generic: i64, colored: &[Color]) -> ManaCost {
    ManaCost {
        generic: Quantity::from(generic),
        colored: colored.to_vec(),
    }
}

/// Begin activating `ability` of board object `id`, targeting board object
/// `target` if given, then return the locked total of the announced
/// activation. CR 601.2f, 602.2b: until its target is chosen the
/// activation has no lock and recovers.
fn activate(g: &mut Game, id: u32, ability: u32, target: Option<u32>) -> ManaCost {
    let action = Action::ActivateAbility {
        object: g.obj(id),
        ability: ActivatedAbilityIdentity::Printed { index: ability },
    };
    let d = g.req();
    assert!(
        d.candidates.contains(&Candidate::Action {
            action: action.clone()
        }),
        "{d:?}"
    );
    Driver::action(g, action);
    if let Some(target) = target {
        g.req();
        assert!(g.state.rules.stack.last().unwrap().cost_lock.is_none());
        assert_restorable(g);
        assert_recoverable((&*g).into());
        Driver::pick_object(g, g.obj(target));
    }
    // Advance to the mana window the announcement opens.
    exec(g, "req; restore");
    g.state.rules.stack.last().unwrap().total_cost.clone()
}

/// Ghalta, Primal Hunger ({10}{G}{G}) with Colossal Dreadmaw (6/6) and
/// Grizzly Bears (2/2) locks {2}{G}{G}; The Great Henge ({7}{G}{G}) with
/// the same creatures reads only the Dreadmaw's 6 and locks {1}{G}{G}. Both
/// resolve with exactly that mana.
#[test]
fn spell_cost_bindings_read_current_power_as_the_cost_locks() {
    for (raw, spell, cost, payment) in [
        (
            GHALTA_PRIMAL_HUNGER,
            "Ghalta, Primal Hunger",
            2,
            "pay 3,4,5,6; settle",
        ),
        (THE_GREAT_HENGE, "The Great Henge", 1, "pay 3,4,5; settle"),
    ] {
        let mut g = setup(
            &[raw],
            &format!(
                "any; seed=23; 0H {spell}; 0B Colossal Dreadmaw; 0B Grizzly Bears; 0B Forest*5; libs Island*8"
            ),
        );
        exec(&mut g, "cast 0; req");
        assert_eq!(
            g.state.rules.stack.last().unwrap().total_cost,
            mana(cost, &[Color::G, Color::G])
        );
        exec(&mut g, payment);
        check(&g, "zone 0=B");
    }
}

/// Tamiyo's Logbook: "{5}{U}, {T}: Draw a card. This ability costs {1} less
/// to activate for each other artifact you control." Two other artifacts
/// lock {3}{U}; six would reduce more than the generic {5}, leaving only
/// {U} (CR 118.7d: a generic reduction never reduces colored mana).
#[test]
fn tamiyos_logbook_counts_other_artifacts_and_keeps_its_colored_mana() {
    for (board, cost, pay) in [
        (
            "0B Darksteel Relic*2; 0B Island*4; 1B Sol Ring",
            3,
            "pay 3,4,5,6; settle",
        ),
        ("0B Darksteel Relic*6; 0B Island", 0, "pay 7; settle"),
    ] {
        let mut g = setup(
            &[TAMIYOS_LOGBOOK],
            &format!("any; seed=23; 0B Tamiyo's Logbook; {board}; libs Island*8"),
        );
        assert_eq!(activate(&mut g, 0, 0, None), mana(cost, &[Color::U]));
        exec(&mut g, pay);
        check(&g, "hand 0=1");
    }
}

/// Esquire of the King: "{4}{W}, {T}: Creatures you control get +1/+1 until
/// end of turn. This ability costs {2} less to activate if you control a
/// legendary creature." The condition holds with Isamaru and locks {2}{W};
/// without a legendary creature the printed {4}{W} remains.
#[test]
fn esquire_of_the_king_reduces_only_while_its_condition_holds() {
    for (cost, extra) in [(4, ""), (2, "0B Isamaru, Hound of Konda; ")] {
        let mut g = setup(
            &[ESQUIRE_OF_THE_KING],
            &format!("any; seed=23; 0B Esquire of the King; {extra}0B Plains*3; libs Island*8"),
        );
        assert_eq!(activate(&mut g, 0, 0, None), mana(cost, &[Color::W]));
        if cost == 2 {
            exec(&mut g, "pay 2,3,4; settle");
            assert_eq!(g.pt(g.obj(1)).0, 3.into());
        }
    }
}

/// CR 601.2f, 602.2b: a multiplied change repeats every symbol it names.
/// Loreseeker's Stone changed to {B} more for each card in its controller's
/// hand locks {3}{B}{B} with two cards there; the lock survives a snapshot
/// round trip and journal recovery, and five Swamps pay it.
#[test]
fn a_multiplied_activation_change_repeats_its_coloured_symbols() {
    let mut stone = mtg_witness::lower(LORESEEKERS_STONE);
    stone.activated[0].cost_changes[0].change = SpellCostChange::Increase {
        mana: mana(0, &[Color::B]),
    };
    let mut g = mtg_witness::board_defs([stone])
        .battlefield(0, "Loreseeker's Stone")
        .hand(0, "Grizzly Bears")
        .hand(0, "Unsummon")
        .battlefield_n(0, "Swamp", 5)
        .libraries("Island", 8)
        .seed([23; 32])
        .game(TraceMode::Detailed);
    assert_eq!(activate(&mut g, 0, 0, None), mana(3, &[Color::B, Color::B]));
    assert_recoverable((&g).into());
    exec(&mut g, "pay 3,4,5,6,7; settle");
    check(&g, "hand 0=5");
}

/// Both floor-sensitive reductions and target-dependent Equip reductions lock at announcement.
#[test]
fn battlefield_statics_lower_activated_abilities() {
    use Color::{B, R, U};
    // Ability source, printed index, target, locked cost and any payment.
    type Activation<'a> = (u32, u32, Option<u32>, ManaCost, &'a str);
    let rows: &[(&[&str], &str, &[Activation])] = &[
        (
            &[TRAINING_GROUNDS, KNIGHT_OF_THE_EBON_LEGION, ATLA_PALANI],
            "0B Training Grounds; 0B Knight of the Ebon Legion; 0B Swamp; 0B Atla Palani, Nest Tender",
            &[
                (1, 0, None, mana(0, &[B]), "pay 2; settle"),
                (3, 0, None, mana(1, &[]), ""),
            ],
        ),
        (
            &[TRAINING_GROUNDS, HECKLING_FIENDS],
            "0B Training Grounds; 0B Heckling Fiends",
            &[(1, 0, Some(1), mana(0, &[R]), "")],
        ),
        (
            &[HEARTSTONE, KNIGHT_OF_THE_EBON_LEGION],
            "1B Heartstone; 0B Knight of the Ebon Legion",
            &[(1, 0, None, mana(1, &[B]), "")],
        ),
        (
            &[TRAINING_GROUNDS, BLOSSOMING_TORTOISE, MISHRAS_FOUNDRY],
            "0B Training Grounds; 0B Blossoming Tortoise; 0B Mishra's Foundry; 0B Forest",
            &[
                (2, 0, None, mana(1, &[]), "pay 3; settle"),
                (2, 0, None, mana(0, &[]), ""),
            ],
        ),
        (
            &[KNIGHT_OF_THE_EBON_LEGION],
            "0B Knight of the Ebon Legion",
            &[(0, 0, None, mana(2, &[B]), "")],
        ),
        (
            &[BUREAU_HEADMASTER, SKULLCLAMP],
            "0B Bureau Headmaster; 0B Skullclamp",
            &[(1, 0, Some(0), mana(0, &[]), "")],
        ),
        (
            &[AURIOK_STEELSHAPER, PARIAHS_SHIELD],
            "0B Auriok Steelshaper; 1B Auriok Steelshaper; 0B Pariah's Shield",
            &[(2, 0, Some(0), mana(2, &[]), "")],
        ),
        (
            &[FLUCTUATOR, SHORELINE_RANGER, VIZIER_OF_TUMBLING_SANDS],
            "0B Fluctuator; 0H Shoreline Ranger; 0H Vizier of Tumbling Sands",
            &[
                (1, 0, None, mana(0, &[]), ""),
                (2, 1, None, mana(0, &[U]), ""),
            ],
        ),
        (
            &[TRAINING_GROUNDS, VIZIER_OF_TUMBLING_SANDS],
            "0B Training Grounds; 0H Vizier of Tumbling Sands",
            &[(1, 1, None, mana(1, &[U]), "")],
        ),
        (
            &[CLOUD, FERVENT_CHAMPION, PARIAHS_SHIELD],
            "0B Cloud, Planet's Champion; 0B Fervent Champion; 0B Pariah's Shield; 0B Plains",
            &[
                (2, 0, Some(0), mana(1, &[]), "pay 3; settle"),
                (2, 0, Some(1), mana(0, &[]), ""),
            ],
        ),
    ];
    for &(records, spec, activations) in rows {
        let mut g = setup(records, &format!("any; seed=23; {spec}; libs Island*8"));
        for (id, ability, target, total, payment) in activations {
            assert_eq!(&activate(&mut g, *id, *ability, *target), total, "{spec}");
            assert_recoverable((&g).into());
            exec(&mut g, payment);
        }
    }
    // CR 605.1a: a mana ability locks as it is activated. Tortoise takes
    // Cabal Coffers' {2} to {1}; sacrificing the Tortoise to Ashnod's Altar
    // mid-payment keeps {1}, so one {C} remains beside {B}{B}.
    let mut g = setup(
        &[BLOSSOMING_TORTOISE, CABAL_COFFERS, ASHNODS_ALTAR],
        "any; profile=r5-activation-cost-witness; seed=23; unstarted; 0B Blossoming Tortoise; \
     0B Cabal Coffers; 0B Ashnod's Altar; 0B Swamp*2; libs Island*8",
    );
    g.req();
    let coffers = g.obj(1);
    Driver::action(&mut g, Action::ActivateMana { object: coffers });
    let d = g.req();
    let altar = g.obj(2);
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: altar },
        })
        .unwrap();
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
    assert_eq!(g.req().reason, Reason::SacrificeCost);
    let tortoise = g.obj(0);
    Driver::pick_object(&mut g, tortoise);
    exec(&mut g, "finish_undo; restore");
    assert_eq!(
        g.state.rules.players[0].mana,
        [(Color::B, Quantity::from(2)), (Color::C, Quantity::from(1))].into()
    );
}
