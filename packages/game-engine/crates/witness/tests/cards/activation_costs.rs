//! CR 118.7d, 601.2f, 602.2b, 605.1a: activated/spell cost changes, floors, target-dependent equip, and mana ability locks.
use mtg_contracts::kir::SpellCostChange;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const TAMIYOS_LOGBOOK: &str = record!("d9356199-4ce3-44fa-9463-90fc134088f9");
const ESQUIRE_OF_THE_KING: &str = record!("3ccaa78e-f3e5-4de4-b53c-cecd73a73b9c");
const GHALTA: &str = record!("b0b6be0c-41cf-4757-9f0e-87227b6ba6b3");
const GREAT_HENGE: &str = record!("78427103-9543-41fb-b6d4-72963fe87275");
const LORESEEKERS_STONE: &str = record!("28a21e56-b97f-487d-9a89-61c248192cec");
const TRAINING_GROUNDS: &str = record!("8de3eabe-9a8f-4865-beef-a4888c081d39");
const HEARTSTONE: &str = record!("8f8ebf49-37c5-4da0-9cee-84ad22ab5d37");
const BLOSSOMING_TORTOISE: &str = record!("5e1bf23b-7fb0-45ff-8544-fce9fa3eba00");
const MISHRAS_FOUNDRY: &str = record!("b43e9772-6ad4-49c7-9557-b18ee1e4587d");
const KNIGHT_EBON: &str = record!("3b4eaa50-dff6-4825-97da-42b2f5554218");
const ATLA_PALANI: &str = record!("b56cebe0-3752-4ce5-afbd-911543784015");
const HECKLING_FIENDS: &str = record!("4b8fb8dc-f1c5-4994-8a58-4849e7e85539");
const CABAL_COFFERS: &str = record!("7358e164-5704-4e78-9b21-6a9bf2a968ce");
const ASHNODS_ALTAR: &str = record!("4d18bcba-a346-445e-a182-6cc30b7e066d");
const BUREAU_HEADMASTER: &str = record!("c022b5df-1d85-44c0-94a1-d01b345b845b");
const AURIOK_STEELSHAPER: &str = record!("e3ee8b0e-9bdc-4b9a-b4f9-59189dd6a80d");
const FLUCTUATOR: &str = record!("5ed0c7cc-9969-4387-90f8-3084dd18026b");
const SKULLCLAMP: &str = record!("65986c1b-8e51-4604-b685-d82fa7d1263a");
const PARIAHS_SHIELD: &str = record!("f2103ab8-a183-4db8-98dd-4146217b5125");
const VIZIER_SANDS: &str = record!("699fc7cf-1ad3-4c32-b3e4-49f9a2da4b26");
const SHORELINE_RANGER: &str = record!("606fbf99-d3e3-4131-b991-3cb71c003834");
const CLOUD: &str = record!("8512bd08-ecba-4e0e-b65c-8209764a65e5");
const FERVENT_CHAMPION: &str = record!("8de50bda-1ef6-4ccf-9efc-fab10b7eb2e5");
const ELDRAZI_DISPLACER: &str = record!("9b1f552a-bddc-4fcb-ac67-b4a65b2f48ba");
const ENDBRINGER: &str = record!("db1ea6e0-4076-49dd-92f7-7e6d7eb65a27");

fn act_lock(g: &mut Game, id: u32, ability: u32, target: Option<u32>, cost: &str) {
    let action = Action::ActivateAbility {
        object: g.obj(id),
        ability: ActivatedAbilityIdentity::Printed { index: ability },
    };
    assert!(g.req().candidates.contains(&Candidate::Action {
        action: action.clone()
    }));
    Driver::action(g, action);
    if let Some(t) = target {
        g.req();
        assert!(g.state.rules.stack.last().unwrap().cost_lock.is_none());
        exec(g, &format!("restore; recover; t {t}"));
    }
    exec(g, &format!("req; restore; recover; chk cost={cost}"));
}

#[test]
fn own_and_multiplied_cost_changes() {
    for (raw, board, steps) in [
        (
            GHALTA,
            "0H Ghalta, Primal Hunger; 0B Colossal Dreadmaw; 0B Grizzly Bears; 0B Forest*5",
            "cast 0; req; chk cost=2+G,G; pay 3..=6; settle; chk zone 0=B",
        ),
        (
            GREAT_HENGE,
            "0H The Great Henge; 0B Colossal Dreadmaw; 0B Grizzly Bears; 0B Forest*5",
            "cast 0; req; chk cost=1+G,G; pay 3..=5; settle; chk zone 0=B",
        ),
    ] {
        let mut g = setup(&[raw], &format!("any; seed=23; {board}; libs Island*8"));
        exec(&mut g, steps);
    }
    for (raw, board, cost, tail) in [
        (
            TAMIYOS_LOGBOOK,
            "0B Tamiyo's Logbook; 0B Darksteel Relic*2; 0B Island*4; 1B Sol Ring",
            "3+U",
            "pay 3..=6; settle; chk hand 0=1",
        ),
        (
            TAMIYOS_LOGBOOK,
            "0B Tamiyo's Logbook; 0B Darksteel Relic*6; 0B Island",
            "0+U",
            "pay 7; settle; chk hand 0=1",
        ),
        (
            ESQUIRE_OF_THE_KING,
            "0B Esquire of the King; 0B Plains*3",
            "4+W",
            "",
        ),
        (
            ESQUIRE_OF_THE_KING,
            "0B Esquire of the King; 0B Isamaru, Hound of Konda; 0B Plains*3",
            "2+W",
            "pay 2..=4; settle; chk pt 1=3/3",
        ),
    ] {
        let mut g = setup(&[raw], &format!("any; seed=23; {board}; libs Island*8"));
        act_lock(&mut g, 0, 0, None, cost);
        exec(&mut g, tail);
    }
    let mut stone = mtg_witness::lower(LORESEEKERS_STONE);
    stone.activated[0].cost_changes[0].change = SpellCostChange::Increase {
        mana: ManaCost {
            generic: 0.into(),
            colored: vec![Color::B],
        },
    };
    let mut g = mtg_witness::board_defs([stone])
        .battlefield(0, "Loreseeker's Stone")
        .hand(0, "Grizzly Bears")
        .hand(0, "Unsummon")
        .battlefield_n(0, "Swamp", 5)
        .libraries("Island", 8)
        .seed([23; 32])
        .game(TraceMode::Detailed);
    act_lock(&mut g, 0, 0, None, "3+B,B");
    exec(&mut g, "pay 3..=7; settle; chk hand 0=5");
}

#[test]
fn battlefield_statics_and_mana_ability_cost_locks() {
    type Act<'a> = (u32, u32, Option<u32>, &'a str, &'a str);
    let rows: &[(&[&str], &str, &[Act])] = &[
        (
            &[TRAINING_GROUNDS, KNIGHT_EBON, ATLA_PALANI],
            "0B Training Grounds; 0B Knight of the Ebon Legion; 0B Swamp; 0B Atla Palani, Nest Tender",
            &[(1, 0, None, "0+B", "pay 2; settle"), (3, 0, None, "1", "")],
        ),
        (
            &[TRAINING_GROUNDS, HECKLING_FIENDS],
            "0B Training Grounds; 0B Heckling Fiends",
            &[(1, 0, Some(1), "0+R", "")],
        ),
        (
            &[HEARTSTONE, KNIGHT_EBON],
            "1B Heartstone; 0B Knight of the Ebon Legion",
            &[(1, 0, None, "1+B", "")],
        ),
        (
            &[TRAINING_GROUNDS, BLOSSOMING_TORTOISE, MISHRAS_FOUNDRY],
            "0B Training Grounds; 0B Blossoming Tortoise; 0B Mishra's Foundry; 0B Forest",
            &[(2, 0, None, "1", "pay 3; settle"), (2, 0, None, "0", "")],
        ),
        (
            &[KNIGHT_EBON],
            "0B Knight of the Ebon Legion",
            &[(0, 0, None, "2+B", "")],
        ),
        (
            &[BUREAU_HEADMASTER, SKULLCLAMP],
            "0B Bureau Headmaster; 0B Skullclamp",
            &[(1, 0, Some(0), "0", "")],
        ),
        (
            &[AURIOK_STEELSHAPER, PARIAHS_SHIELD],
            "0B Auriok Steelshaper; 1B Auriok Steelshaper; 0B Pariah's Shield",
            &[(2, 0, Some(0), "2", "")],
        ),
        (
            &[FLUCTUATOR, SHORELINE_RANGER, VIZIER_SANDS],
            "0B Fluctuator; 0H Shoreline Ranger; 0H Vizier of Tumbling Sands",
            &[(1, 0, None, "0", ""), (2, 1, None, "0+U", "")],
        ),
        (
            &[TRAINING_GROUNDS, VIZIER_SANDS],
            "0B Training Grounds; 0H Vizier of Tumbling Sands",
            &[(1, 1, None, "1+U", "")],
        ),
        (
            &[CLOUD, FERVENT_CHAMPION, PARIAHS_SHIELD],
            "0B Cloud, Planet's Champion; 0B Fervent Champion; 0B Pariah's Shield; 0B Plains",
            &[
                (2, 0, Some(0), "1", "pay 3; settle"),
                (2, 0, Some(1), "0", ""),
            ],
        ),
    ];
    for &(recs, spec, acts) in rows {
        let mut g = setup(recs, &format!("any; seed=23; {spec}; libs Island*8"));
        for &(id, ab, target, cost, pay) in acts {
            act_lock(&mut g, id, ab, target, cost);
            exec(&mut g, pay);
        }
    }
    // CR 605.1a: mana ability locks cost before sacrifice removes the cost reducer.
    let mut g = setup(
        &[BLOSSOMING_TORTOISE, CABAL_COFFERS, ASHNODS_ALTAR],
        "any; profile=r5-activation-cost-witness; seed=23; unstarted; 0B Blossoming Tortoise; 0B Cabal Coffers; 0B Ashnod's Altar; 0B Swamp*2; libs Island*8",
    );
    g.req();
    let (coffers, altar, tortoise) = (g.obj(1), g.obj(2), g.obj(0));
    Driver::action(&mut g, Action::ActivateMana { object: coffers });
    let d = g.req();
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: altar },
        })
        .unwrap();
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::activate(source),
        },
    );
    assert_eq!(g.req().reason, Reason::SacrificeCost);
    Driver::pick_object(&mut g, tortoise);
    exec(&mut g, "finish_undo; restore");
    check(&g, "mana 0=B:2,C:1");
}

/// CR 107.4c: {C} in an activation cost takes colorless mana only; Displacer's
/// exiled creature returns tapped under its owner's control (CR 110.2a).
#[test]
fn colorless_activation_costs() {
    let mut g = setup(
        &[ELDRAZI_DISPLACER, ENDBRINGER],
        "0B Eldrazi Displacer; 0B Grizzly Bears; 0B Plains*3; 0B Sol Ring*2; 0B Endbringer; libs Island*4",
    );
    exec(
        &mut g,
        "act 0; t 1; pay 2,3,4; chk tap 2=n; chk zone 1=B; \
         act 0; t 1; pay 2,5; settle_stack; chk tap 1=y; \
         act 7.2; pay 6; settle_stack; chk hand 0=1",
    );
}
