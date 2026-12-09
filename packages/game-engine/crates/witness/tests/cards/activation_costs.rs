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

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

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

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen activation-cost witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

fn board(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog
        .definitions
        .extend(records.iter().map(|raw| lowered(raw)));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    Board::new(catalog, "r5-activation-cost-witness").step(TurnStep::PrecombatMain)
}

fn game(b: Board) -> Game {
    Game::with_trace(
        b.libraries("Island", 8).seed([23; 32]).prepare(),
        TraceMode::Detailed,
    )
}

fn checked(g: &Game) {
    assert_restorable(g);
}

/// Pass priority until the stack is empty, then check and recover.
fn resolve(g: &mut Game) {
    for _ in 0..32 {
        let d = Driver::request(g, u64::MAX);
        if g.state.rules.stack.is_empty() && d.reason == Reason::Priority {
            break;
        }
        match d.reason {
            Reason::Priority => Driver::pass(g),
            ref other => panic!("unexpected decision {other:?}"),
        }
    }
    assert!(g.state.rules.stack.is_empty());
    checked(g);
    assert_recoverable((&*g).into());
}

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
        object: Driver::object(g, id),
        ability: ActivatedAbilityIdentity::Printed { index: ability },
    };
    let d = Driver::request(g, u64::MAX);
    assert!(
        d.candidates.contains(&Candidate::Action {
            action: action.clone()
        }),
        "{d:?}"
    );
    Driver::action(g, action);
    if let Some(target) = target {
        Driver::request(g, u64::MAX);
        assert!(g.state.rules.stack.last().unwrap().cost_lock.is_none());
        checked(g);
        assert_recoverable((&*g).into());
        Driver::pick_object(g, Driver::object(g, target));
    }
    // Advance to the mana window the announcement opens.
    Driver::request(g, u64::MAX);
    checked(g);
    g.state.rules.stack.last().unwrap().total_cost.clone()
}

fn hand(g: &Game, player: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone
                == Zone::Hand {
                    owner: PlayerId(player),
                }
        })
        .count()
}

/// Ghalta, Primal Hunger ({10}{G}{G}) with Colossal Dreadmaw (6/6) and
/// Grizzly Bears (2/2) locks {2}{G}{G}; The Great Henge ({7}{G}{G}) with
/// the same creatures reads only the Dreadmaw's 6 and locks {1}{G}{G}. Both
/// resolve with exactly that mana.
#[test]
fn spell_cost_bindings_read_current_power_as_the_cost_locks() {
    for (raw, name, total) in [
        (
            GHALTA_PRIMAL_HUNGER,
            "Ghalta, Primal Hunger",
            mana(2, &[Color::G, Color::G]),
        ),
        (
            THE_GREAT_HENGE,
            "The Great Henge",
            mana(1, &[Color::G, Color::G]),
        ),
    ] {
        let lands: u32 = 4 + u32::from(name == "Ghalta, Primal Hunger");
        let mut b = board(&[raw])
            .permanent_or_hand(name, 0, 0, true)
            .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false);
        for _ in 0..lands {
            b = b.permanent_or_hand("Forest", 0, 0, false);
        }
        let mut g = game(b);
        Driver::cast(&mut g, CardId(0));
        Driver::request(&mut g, u64::MAX);
        assert_eq!(g.state.rules.stack.last().unwrap().total_cost, total);
        let paid: Vec<u32> =
            (3..3 + total.colored.len() as u32 + total.generic.to_u32().unwrap()).collect();
        Driver::pay(&mut g, &paid);
        resolve(&mut g);
        assert_eq!(
            g.state.rules.objects[&CardId(0)].zone,
            Zone::Battlefield,
            "{name}"
        );
    }
}

/// Tamiyo's Logbook: "{5}{U}, {T}: Draw a card. This ability costs {1} less
/// to activate for each other artifact you control." Two other artifacts
/// lock {3}{U}; six would reduce more than the generic {5}, leaving only
/// {U} (CR 118.7d: a generic reduction never reduces colored mana).
#[test]
fn tamiyos_logbook_counts_other_artifacts_and_keeps_its_colored_mana() {
    let mut g = game(
        board(&[TAMIYOS_LOGBOOK])
            .permanent_or_hand("Tamiyo's Logbook", 0, 0, false)
            .permanent_or_hand("Darksteel Relic", 0, 0, false)
            .permanent_or_hand("Wooden Sphere", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            // An opponent's artifact is not counted.
            .permanent_or_hand("Sol Ring", 1, 1, false),
    );
    let before = hand(&g, 0);
    assert_eq!(activate(&mut g, 0, 0, None), mana(3, &[Color::U]));
    Driver::pay(&mut g, &[3, 4, 5, 6]);
    resolve(&mut g);
    assert_eq!(hand(&g, 0), before + 1);

    let mut g = game(
        board(&[TAMIYOS_LOGBOOK])
            .permanent_or_hand("Tamiyo's Logbook", 0, 0, false)
            .permanent_or_hand("Darksteel Relic", 0, 0, false)
            .permanent_or_hand("Wooden Sphere", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Izzet Signet", 0, 0, false)
            .permanent_or_hand("Pristine Talisman", 0, 0, false)
            .permanent_or_hand("Standing Stones", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let before = hand(&g, 0);
    assert_eq!(activate(&mut g, 0, 0, None), mana(0, &[Color::U]));
    Driver::pay(&mut g, &[7]);
    resolve(&mut g);
    assert_eq!(hand(&g, 0), before + 1);
}

/// Esquire of the King: "{4}{W}, {T}: Creatures you control get +1/+1 until
/// end of turn. This ability costs {2} less to activate if you control a
/// legendary creature." The condition holds with Isamaru and locks {2}{W};
/// without a legendary creature the printed {4}{W} remains.
#[test]
fn esquire_of_the_king_reduces_only_while_its_condition_holds() {
    let mut g = game(
        board(&[ESQUIRE_OF_THE_KING])
            .permanent_or_hand("Esquire of the King", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false),
    );
    assert_eq!(activate(&mut g, 0, 0, None), mana(4, &[Color::W]));

    let mut g = game(
        board(&[ESQUIRE_OF_THE_KING])
            .permanent_or_hand("Esquire of the King", 0, 0, false)
            .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false),
    );
    assert_eq!(activate(&mut g, 0, 0, None), mana(2, &[Color::W]));
    Driver::pay(&mut g, &[2, 3, 4]);
    resolve(&mut g);
    let isamaru = g.characteristics(Driver::object(&g, 1)).unwrap();
    assert_eq!(isamaru.power, Some(Quantity::from(3)));
}

/// CR 601.2f, 602.2b: a multiplied change repeats every symbol it names.
/// Loreseeker's Stone changed to {B} more for each card in its controller's
/// hand locks {3}{B}{B} with two cards there; the lock survives a snapshot
/// round trip and journal recovery, and five Swamps pay it.
#[test]
fn a_multiplied_activation_change_repeats_its_coloured_symbols() {
    let mut stone = lowered(LORESEEKERS_STONE);
    stone.activated[0].cost_changes[0].change = SpellCostChange::Increase {
        mana: mana(0, &[Color::B]),
    };
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(stone);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut g = game(
        Board::new(catalog, "r5-activation-cost-witness")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Loreseeker's Stone", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false),
    );
    assert_eq!(activate(&mut g, 0, 0, None), mana(3, &[Color::B, Color::B]));
    assert_recoverable((&g).into());
    Driver::pay(&mut g, &[3, 4, 5, 6, 7]);
    resolve(&mut g);
    assert_eq!(hand(&g, 0), 5);
}

/// CR 601.2f, 602.2b, 605.1a: a battlefield static lowers every activated
/// ability its scope reaches, joining the ability's cost lock. Each row is
/// a board, the activations in order and each locked total.
/// - Training Grounds takes Knight of the Ebon Legion's {2}{B} to {B}, but
///   Atla Palani's {2} only to {1} (its floor), and Heckling Fiends' {2}{R}
///   to {R} once its target is chosen.
/// - Heartstone under an opponent's control reaches your creature.
/// - Blossoming Tortoise (no floor) takes Mishra's Foundry's {2} to {1};
///   once the Foundry is a creature, Training Grounds' floored reduction
///   applies first, so {2} becomes {1}, then {0}.
/// - Without a static the printed cost stands.
/// - CR 702.6a, 702.29a, 702.29f: statics naming a keyword family reach that
///   family wherever it is activated. Bureau Headmaster takes Skullclamp's
///   Equip {1} to {0}; your Auriok Steelshaper takes Pariah's Shield's
///   Equip {3} to {2}, an opponent's adds nothing. Fluctuator takes
///   islandcycling {2} to {0} and Vizier of Tumbling Sands' Cycling {1}{U}
///   to {U} in hand, leaving coloured mana untouched; Training Grounds does
///   not reach a creature card in hand.
/// - CR 115.1, 601.2c: "Equip abilities you activate that target [this]"
///   reads the chosen target. Pariah's Shield's Equip {3} targeting Cloud
///   costs {1} (Fervent Champion's {3} less is for itself), then {0}
///   targeting Fervent Champion.
#[test]
fn battlefield_statics_lower_activated_abilities() {
    // (card id, printed index, target id, locked total, lands that pay it)
    type Activation<'a> = (u32, u32, Option<u32>, ManaCost, &'a [u32]);
    // (records, permanents and their controller, cards in player 0's hand,
    // activations in order)
    type Row<'a> = (
        &'a [&'a str],
        &'a [(&'a str, u8)],
        &'a [&'a str],
        &'a [Activation<'a>],
    );
    let rows: [Row; 10] = [
        (
            &[TRAINING_GROUNDS, KNIGHT_OF_THE_EBON_LEGION, ATLA_PALANI],
            &[
                ("Training Grounds", 0),
                ("Knight of the Ebon Legion", 0),
                ("Swamp", 0),
                ("Atla Palani, Nest Tender", 0),
            ],
            &[],
            &[
                (1, 0, None, mana(0, &[Color::B]), &[2]),
                (3, 0, None, mana(1, &[]), &[]),
            ],
        ),
        (
            &[TRAINING_GROUNDS, HECKLING_FIENDS],
            &[("Training Grounds", 0), ("Heckling Fiends", 0)],
            &[],
            &[(1, 0, Some(1), mana(0, &[Color::R]), &[])],
        ),
        (
            &[HEARTSTONE, KNIGHT_OF_THE_EBON_LEGION],
            &[("Heartstone", 1), ("Knight of the Ebon Legion", 0)],
            &[],
            &[(1, 0, None, mana(1, &[Color::B]), &[])],
        ),
        (
            &[TRAINING_GROUNDS, BLOSSOMING_TORTOISE, MISHRAS_FOUNDRY],
            &[
                ("Training Grounds", 0),
                ("Blossoming Tortoise", 0),
                ("Mishra's Foundry", 0),
                ("Forest", 0),
            ],
            &[],
            &[
                (2, 0, None, mana(1, &[]), &[3]),
                (2, 0, None, mana(0, &[]), &[]),
            ],
        ),
        (
            &[KNIGHT_OF_THE_EBON_LEGION],
            &[("Knight of the Ebon Legion", 0)],
            &[],
            &[(0, 0, None, mana(2, &[Color::B]), &[])],
        ),
        (
            &[BUREAU_HEADMASTER, SKULLCLAMP],
            &[("Bureau Headmaster", 0), ("Skullclamp", 0)],
            &[],
            &[(1, 0, Some(0), mana(0, &[]), &[])],
        ),
        (
            &[AURIOK_STEELSHAPER, PARIAHS_SHIELD],
            &[
                ("Auriok Steelshaper", 0),
                ("Auriok Steelshaper", 1),
                ("Pariah's Shield", 0),
            ],
            &[],
            &[(2, 0, Some(0), mana(2, &[]), &[])],
        ),
        (
            &[FLUCTUATOR, SHORELINE_RANGER, VIZIER_OF_TUMBLING_SANDS],
            &[("Fluctuator", 0)],
            &["Shoreline Ranger", "Vizier of Tumbling Sands"],
            &[
                (1, 0, None, mana(0, &[]), &[]),
                (2, 1, None, mana(0, &[Color::U]), &[]),
            ],
        ),
        (
            &[TRAINING_GROUNDS, VIZIER_OF_TUMBLING_SANDS],
            &[("Training Grounds", 0)],
            &["Vizier of Tumbling Sands"],
            &[(1, 1, None, mana(1, &[Color::U]), &[])],
        ),
        (
            &[CLOUD, FERVENT_CHAMPION, PARIAHS_SHIELD],
            &[
                ("Cloud, Planet's Champion", 0),
                ("Fervent Champion", 0),
                ("Pariah's Shield", 0),
                ("Plains", 0),
            ],
            &[],
            &[
                (2, 0, Some(0), mana(1, &[]), &[3]),
                (2, 0, Some(1), mana(0, &[]), &[]),
            ],
        ),
    ];
    for (records, cards, hand, activations) in rows {
        let mut b = board(records);
        for (name, controller) in cards {
            b = b.permanent_or_hand(name, *controller, *controller, false);
        }
        for name in hand {
            b = b.permanent_or_hand(name, 0, 0, true);
        }
        let mut g = game(b);
        for (id, ability, target, total, paid) in activations {
            assert_eq!(
                &activate(&mut g, *id, *ability, *target),
                total,
                "{cards:?}"
            );
            assert_recoverable((&g).into());
            if !paid.is_empty() {
                Driver::pay(&mut g, paid);
                resolve(&mut g);
            }
        }
    }
    // CR 605.1a: a mana ability locks as it is activated. Tortoise takes
    // Cabal Coffers' {2} to {1}; sacrificing the Tortoise to Ashnod's Altar
    // mid-payment keeps {1}, so one {C} remains beside {B}{B}.
    let mut g = game(
        board(&[BLOSSOMING_TORTOISE, CABAL_COFFERS, ASHNODS_ALTAR])
            .permanent_or_hand("Blossoming Tortoise", 0, 0, false)
            .permanent_or_hand("Cabal Coffers", 0, 0, false)
            .permanent_or_hand("Ashnod's Altar", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false),
    );
    Driver::request(&mut g, u64::MAX);
    let coffers = Driver::object(&g, 1);
    Driver::action(&mut g, Action::ActivateMana { object: coffers });
    let d = Driver::request(&mut g, u64::MAX);
    let altar = Driver::object(&g, 2);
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
    assert_eq!(
        Driver::request(&mut g, u64::MAX).reason,
        Reason::SacrificeCost
    );
    let tortoise = Driver::object(&g, 0);
    Driver::pick_object(&mut g, tortoise);
    Driver::pay(&mut g, &[]);
    checked(&g);
    assert_eq!(
        g.state.rules.players[0].mana,
        [(Color::B, Quantity::from(2)), (Color::C, Quantity::from(1))].into()
    );
}
