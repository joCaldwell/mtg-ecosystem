//! Variable, hybrid, Phyrexian, cycling, typecycling, kicker, buyback, flashback, delve, convoke,
//! improvise, sacrifice, life, and counter-removal costs.
//! CR 107.3a, 107.4e-f, 118.3, 119.4, 122.1, 601.2b/f-i, 602.2b, 701.21a, 702.27/29/33/34/51/66/126, 734.1.
use mtg_contracts::HybridPayment;
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, run_cases, setup};

fn answer_candidate(game: &mut Game, decision: &Decision<Rules>, candidate: Candidate<Rules>) {
    let answer = decision.pick_one(&candidate).unwrap();
    game.reply(decision, answer);
}

mod activation_conditions;
mod activation_history;
mod activation_order;
mod alternative_costs;
mod announced_activations;
mod cast_and_life_keywords;
mod chosen_objects;
mod conditional_modes;
mod counter_placement;
pub(crate) use counter_placement::add_creature_counter_replacement;
mod graveyard_and_target_costs;
mod keyword_actions;
mod modal_and_text_costs;
mod monocolored_hybrid;
mod printed_alternatives;
mod target_counts;
mod vehicles;

const BLAZE: &str = record!("0596920f-9946-42f4-a03b-24aab67f9f1b");
const BOROS_RECRUIT: &str = record!("00abb43b-550f-42d2-9049-61ac56ff5d8d");
const VAULT_SKIRGE: &str = record!("64cf5d59-7bcd-4b0b-a160-c8468d4c0f60");
const LAY_WASTE: &str = record!("04cc9d99-69a9-499b-91bc-f2f30d217bdd");
const OTAWARA: &str = record!("e9b6a394-691c-425a-9307-76d8edc7375e");
const TWINSHOT_SNIPER: &str = record!("b72fd535-0051-4f59-9d99-75895f751006");
const TOLARIAN_GEYSER: &str = record!("d2240ce8-0bd6-4c4f-a73e-fb0a2af5bfac");
const RITE_OF_REPLICATION: &str = record!("fb60739e-1dc3-481d-a056-ad72e665c680");
const AGONIZING_DEMISE: &str = record!("41681a1f-0777-4b96-8c7e-d6a5d1b1c8fc");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const BONE_SPLINTERS: &str = record!("0c936582-d4c0-4da8-bc7e-49da5a433939");
const GREED: &str = record!("1ff62220-be95-4901-b8d8-812b9a1a1b0a");
const GHAVE: &str = record!("e579a72f-4933-40fe-9e57-96f8d65370bc");
const POWER_CONDUIT: &str = record!("2e358f7e-c282-4b92-8255-1436c99cda49");
const SPIKE_FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
const QUAGMIRE_DRUID: &str = record!("560e1e81-6675-4d08-8e82-cdf1abd4b3d0");
const GUTTERSNIPE: &str = record!("c6bdaf76-6a03-4695-9c4b-f040e73435af");
const CORROSIVE_GALE: &str = record!("6143073f-4110-4a37-bc0c-89fbda2fc839");
const ASH_BARRENS: &str = record!("58257464-278e-45fa-8e0b-bcd9a7500bc1");
const SHORELINE_RANGER: &str = record!("606fbf99-d3e3-4131-b991-3cb71c003834");
const WHISPERS: &str = record!("a4a8af4e-8686-45ba-94fd-ccf6cc8adaae");
const CRUISE: &str = record!("5b6bdf5a-2742-4851-92cd-a857a3852836");
const HOUR: &str = record!("3bc13640-03f8-4b19-b0a4-7e7cb5271c0c");
const DRUM: &str = record!("bdeb440d-a714-40e8-9038-f651e6ae45fb");
const DISASTER_RADIUS: &str = record!("3322c865-bb2a-4201-9115-979883cd7894");
const TOXIC_DELUGE: &str = record!("afaef788-34d1-460b-b884-9d7ae6ddeb18");
const CRUEL_SADIST: &str = record!("9fceca3c-fc10-4e46-a727-122aafcef349");
const FUMAROLE: &str = record!("a9e33138-e1c0-4b69-b868-1ce8493c073d");
const BREATH_OF_DARIGAAZ: &str = record!("1954994f-17bf-4ea5-af72-60f9bfcb6569");
const FLAMEBLAST_DRAGON: &str = record!("3180ee4f-66d7-4b73-bc10-9ee0c790ec18");

/// Core cost mechanics table: Phyrexian life/mana/reversal, kicker, buyback, sacrifice cost,
/// life activation cost, counter-removal cost, and a revealed card (CR 701.20a) that every seat
/// sees until its spell leaves the stack.
#[test]
fn core_cost_mechanics_table() {
    run_cases(&[
        (
            "rite of replication unkicked: CR 601.2c both branches read the target",
            &[RITE_OF_REPLICATION],
            "empty; 0H Rite of Replication; 0B Island*9; 1B Grizzly Bears",
            "cast 0; add_cost -; t 10; pay 1..=4; settle",
            "tok 0=1; zone 10=B",
        ),
        (
            "rite of replication kicked: CR 601.2c both branches read the target",
            &[RITE_OF_REPLICATION],
            "empty; 0H Rite of Replication; 0B Island*9; 1B Grizzly Bears",
            "cast 0; add_cost 0; t 10; pay 1..=9; settle",
            "tok 0=5; zone 10=B",
        ),
        (
            "breath of darigaaz kicked: CR 614.15 only the larger damage is dealt",
            &[BREATH_OF_DARIGAAZ],
            "empty; 0H Breath of Darigaaz; 0B Mountain*4; 0B Grizzly Bears; 1B Grizzly Bears; 1B Storm Crow",
            "cast 0; add_cost 0; pay 1..=4; settle",
            "life 0=36; life 1=36; zone 5=G0; zone 6=G1; zone 7=B; zone 1=B",
        ),
        (
            "agonizing demise unkicked: CR 608.2h the destroyed target's power",
            &[AGONIZING_DEMISE],
            "empty; 0H Agonizing Demise; 0B Swamp*4; 0B Mountain*2; 1B Colossal Dreadmaw",
            "cast 0; add_cost -; t 7; pay 1..=4; settle",
            "zone 7=G1; life 1=40",
        ),
        (
            "agonizing demise kicked: CR 608.2h the destroyed target's power",
            &[AGONIZING_DEMISE],
            "empty; 0H Agonizing Demise; 0B Swamp*4; 0B Mountain*2; 1B Colossal Dreadmaw",
            "cast 0; add_cost 0; t 7; pay 1..=6; settle",
            "zone 7=G1; life 1=34",
        ),
        (
            "disaster radius reveals Dreadmaw to all and deals its mana value",
            &[DISASTER_RADIUS],
            "empty; 0H Disaster Radius; 0H Colossal Dreadmaw; 1B Grizzly Bears; 1B Colossal Dreadmaw; 0B Mountain*7",
            "chk seen 1,0=0; cast 0; pay 4,5,6,7,8,9,10; pickc 1; req; chk seen 1,0=1; recover; settle",
            "zone 1=H0; zone 2=G1; zone 3=G1; seen 1,0=0",
        ),
        (
            "vault skirge phyrexian life 20",
            &[VAULT_SKIRGE],
            "empty; life 0=20; 0H Vault Skirge; 0B Swamp*2",
            "cast 0; hyb life; pay 1; settle",
            "life 0=18; zone 0=B",
        ),
        (
            "vault skirge phyrexian life 1 reverses",
            &[VAULT_SKIRGE],
            "empty; life 0=1; 0H Vault Skirge; 0B Swamp*2",
            "cast 0; hyb life; pay 1",
            "life 0=1; stack=0; zone 0=H0",
        ),
        (
            "vault skirge phyrexian paid as B at 1 life",
            &[VAULT_SKIRGE],
            "empty; life 0=1; 0H Vault Skirge; 0B Swamp*2",
            "cast 0; hyb B; pay 1,2; settle",
            "life 0=1; zone 0=B",
        ),
        (
            "greed life 1 not offered",
            &[GREED],
            "life 0=1; 0B Greed; 0B Swamp; libs Island*2",
            "",
            "can_act 0=n",
        ),
        (
            "greed pays 2 life and draws",
            &[GREED],
            "life 0=20; 0B Greed; 0B Swamp; libs Island*2",
            "use 0 pay=1 check",
            "life 0=18; hand 0=1",
        ),
        (
            "spike feeder removes counters; 0/0 dies while ability resolves",
            &[SPIKE_FEEDER],
            "empty; 0H Spike Feeder; 0B Forest*3",
            "play 0 pay=1,2,3 check; act 0.1; settle; act 0.1; settle",
            "zone 0=G0; life 0=44",
        ),
        (
            "bone splinters not offered without own creature",
            &[BONE_SPLINTERS],
            "empty; 0H Bone Splinters; 0B Swamp; 1B Colossal Dreadmaw",
            "",
            "can_cast 0=n",
        ),
        (
            "toxic deluge pays announced X life; all creatures get -X/-X",
            &[TOXIC_DELUGE],
            "life 0=20; 0H Toxic Deluge; 0B Swamp*3; 1B Grizzly Bears; 1B Colossal Dreadmaw",
            "cast 0; x 3; req; recover; chk reason 3=Pay; pay 1..=3; settle",
            "life 0=17; zone 4=G1; pt 5=3/3",
        ),
        (
            "fumarole pays its fixed additional life",
            &[FUMAROLE],
            "life 0=20; 0H Fumarole; 0B Swamp*3; 0B Mountain*2; 1B Grizzly Bears; 1B Forest",
            "play 0 t=6,7 pay=1..=5 check",
            "life 0=17; zone 6=G1; zone 7=G1",
        ),
        (
            "cruel sadist removes X +1/+1 counters and deals X damage",
            &[CRUEL_SADIST],
            "0B Cruel Sadist; 0B Swamp*4; 1B Grizzly Bears",
            "use 0 pay=1 check; to_turn 0; to_main 0; act 0.1; num 1; t 5; pay 2..=4; settle",
            "ctr 0:+1=0; dmg 5=1; life 0=39",
        ),
        (
            "ghave and power conduit remove a named or any counter from a chosen permanent",
            &[
                GHAVE,
                POWER_CONDUIT,
                record!("1380f0cc-e875-46ec-a802-c6684bf3965c"),
            ],
            "empty; 0H Ghave, Guru of Spores; 0B Power Conduit; 0B Plains; 0B Swamp; 0B Forest*4; 0B Grizzly Bears; 0B Power Conduit; 0H Protection Magic; 0B Plains*2",
            "cast 0; pay 2..=6; settle; act 0; pay 7; req; chk offer_objs=0; pickc 0; settle; act 1; mode 1; t 8; req; chk offer_objs=0; pickc 0; settle; \
             play 10 t=0 pay=11,12; chk ctr 0:+1=3; chk ctr 0:shield=1; act 9; mode 1; t 8; req; pickc 0; req; chk reason=ChooseValue; chk title 0=Power Conduit; recover; pick 1; settle",
            "ctr 0:+1=3; ctr 0:shield=0; tok 0=1; ctr 8:+1=2",
        ),
        (
            "a departing counter source reopens the permanent choice",
            &[
                GHAVE,
                POWER_CONDUIT,
                record!("1380f0cc-e875-46ec-a802-c6684bf3965c"),
            ],
            "empty; 0H Ghave, Guru of Spores; 0B Power Conduit*2; 0B Plains; 0B Swamp; 0B Forest*3; 2>0B Grizzly Bears; 0H Protection Magic; 0B Plains*2",
            "cast 0; pay 3..=7; settle; act 1; mode 1; t 8; pickc 0; settle; play 9 t=8 pay=10,11; act 2; mode 1; t 0; pickc 8; req; chk reason=ChooseValue; recover; concede 2; req; restore",
            "reason=ChosenObjectCost; offer_objs=0",
        ),
        (
            "flameblast dragon: X chosen as its payment starts, saved mid-payment",
            &[FLAMEBLAST_DRAGON],
            "0B Flameblast Dragon; 0B Mountain*4",
            "atk 0->1; t p1; choice; opt y; num 2; restore; pay 1..=3; settle",
            "life 1=38; tap 4=n",
        ),
    ]);
    // CR 119.4: a life X is announced at most the life total.
    let mut g = setup(&[TOXIC_DELUGE], "life 0=3; 0H Toxic Deluge; 0B Swamp*3");
    exec(&mut g, "cast 0");
    let d = g.expect_decision(0, Reason::AnnounceX);
    assert!(matches!(&d.shape, Shape::Number { max: Some(max), .. } if *max == 3.into()));
    // CR 107.3f, 118.12: the policy chooses the most X its mana pays
    // beyond the payment's {R}.
    let mut g = setup(&[FLAMEBLAST_DRAGON], "0B Flameblast Dragon; 0B Mountain*4");
    exec(&mut g, "atk 0->1; t p1; choice; opt y; req");
    let prep = g.prepared.clone();
    let mut strat =
        mtg_sim::policy::Strategy::new(&prep.catalog, mtg_sim::policy::Policy::Develop, [0; 4]);
    let x = strat.choose_with_game(&g.observe_seat(0), &g).unwrap();
    assert_eq!(x, Answer::Number { value: 3.into() });
    // Vault Skirge at 2 life pays 2 life and dies before priority.
    let mut g = setup(
        &[VAULT_SKIRGE],
        "empty; life 0=2; 0H Vault Skirge; 0B Swamp*2",
    );
    exec(&mut g, "cast 0; hyb life; pay 1; restore");
    check(&g, "life 0=0");

    run_cases(&[
        (
            "Primal Growth sacrifices a creature for two basic lands",
            &[record!(witness_only "3cbdf37b-7fe3-4791-b33c-8591158b0ce5")],
            "0H Primal Growth; 0B Forest*3; 0B Grizzly Bears; 0L Island*2",
            "cast 0; add_cost kicker; pay 1..=3; req; recover; pickc 4; choice; pickc 5,6; settle",
            "zone 4=G0; zone 5=B; zone 6=B",
        ),
        (
            "Dissection Tools sacrifices a creature after choosing its host",
            &[record!(witness_only "50de5faa-d22e-4909-a1ff-3810cfcfcb1a")],
            "0B Dissection Tools; 0B Grizzly Bears*2",
            "act 0; t 1; req; recover; pickc 2; settle",
            "zone 2=G0; attach 0=1",
        ),
        (
            "Salvation Colossus pays eight energy before returning",
            &[
                record!(witness_only "8b5c6754-36bd-44ac-b0c0-5a3cd2d9f2c3"),
                record!("53b2c8f2-db9a-4ab0-a4e8-17385b2fa3bd"),
            ],
            "any; 0G Salvation Colossus; 0H Aethertide Whale*2; 0B Island*12",
            "play 1 pay=3..=8; settle_stack; chk can_act 0=n; play 2 pay=9..=14; settle_stack; chk energy 0=12; act 0; req; recover; chk energy 0=4; settle",
            "zone 0=B; energy 0=4",
        ),
    ]);

    // Tolarian Geyser: kicker adds {W} to locked colored cost and gains 3 life iff kicked.
    for (choice, expected, payment, life) in [
        ("-", &[Color::U][..], "1,2,3", 40),
        ("0", &[Color::U, Color::W][..], "1,2,3,4", 43),
    ] {
        let mut g = setup(
            &[TOLARIAN_GEYSER],
            "0H Tolarian Geyser; 0B Island*3; 0B Plains; 1B Grizzly Bears; libs Island*2",
        );
        exec(
            &mut g,
            &format!("cast 0; add_cost {choice}; t 5; req; restore"),
        );
        let colored = &g.state.rules.stack.last().unwrap().total_cost.colored;
        assert_eq!(colored.as_slice(), expected);
        exec(&mut g, &format!("pay {payment}; settle"));
        check(&g, &format!("zone 5=H1; hand 0=1; life 0={life}"));
    }

    // Whispers of the Muse: exact BUYBACK_COST candidate identity, paid/unpaid/reversed departure.
    for (choice, lands, pay, expected) in [
        ("-", 1, "1", "hand 0=1; zone 0=G0"),
        ("0", 6, "1,2,3,4,5,6", "hand 0=2; zone 0=H0"),
        ("0", 1, "1", "hand 0=1; zone 0=H0"),
    ] {
        let mut g = setup(
            &[WHISPERS],
            &format!("0H Whispers of the Muse; 0B Island*{lands}; libs Island*2"),
        );
        exec(&mut g, "cast 0");
        let d = g.expect_decision(0, Reason::AdditionalCosts);
        assert!(matches!(
            d.candidates.as_slice(),
            [Candidate::AdditionalCost { id, .. }] if id == mtg_contracts::BUYBACK_COST
        ));
        exec(&mut g, &format!("add_cost {choice}; pay {pay}; settle"));
        check(&g, expected);
    }
}

/// Blaze X announcement order + locked cost + forged origin check; Boros Recruit exact hybrid
/// candidates; Bone Splinters exact sacrifice candidates.
#[test]
fn x_hybrid_and_sacrifice_cost_invariants() {
    let mut g = setup(
        &[BLAZE],
        "0H Blaze; 0B Mountain*3; 1B Colossal Dreadmaw; libs Island*2",
    );
    exec(&mut g, "cast 0");
    assert!(matches!(
        g.expect_decision(0, Reason::AnnounceX).shape,
        Shape::Number { .. }
    ));
    exec(&mut g, "x 2; t p1");
    assert!(matches!(g.req().reason, Reason::Mana { .. }));
    let entry = g.state.rules.stack.last().unwrap();
    assert_eq!(entry.x, Some(2.into()));
    assert_eq!(
        entry.total_cost,
        ManaCost {
            generic: 2.into(),
            colored: vec![Color::R]
        }
    );
    let mut forged = g.fork();
    forged.state.rules.stack[0].cast_from = Zone::Graveyard { owner: PlayerId(0) };
    assert!(
        forged
            .validate_state()
            .unwrap_err()
            .contains("casting origin")
    );
    exec(&mut g, "pay 1,2,3; settle");
    check(&g, "life 1=38; zone 0=G0");

    // Boros Recruit exact hybrid candidates.
    let mut g = setup(&[BOROS_RECRUIT], "empty; 0H Boros Recruit; 0B Plains");
    exec(&mut g, "cast 0");
    assert_eq!(
        g.expect_decision(0, Reason::ManaCostChoices).candidates,
        [Color::R, Color::W].map(|c| mtg_witness::outcome(&[HybridPayment::Mana(c)]))
    );
    exec(&mut g, "hyb W; pay 1; settle");
    check(&g, "zone 0=B");

    // Bone Splinters offers only caster's own creature for sacrifice.
    let mut g = setup(
        &[BONE_SPLINTERS],
        "empty; 0H Bone Splinters; 0B Swamp; 0B Grizzly Bears; 1B Colossal Dreadmaw",
    );
    exec(&mut g, "cast 0; t 3; pay 1");
    assert_eq!(
        g.expect_decision(0, Reason::SacrificeCost).candidates,
        vec![Candidate::Object { object: g.obj(2) }]
    );
    let old = [0, 1, 2, 3].map(|s| [2, 3].map(|c| g.handle_for(PlayerId(s), g.obj(c)).unwrap()));
    let events = g.capture_table_events(|g| {
        exec(g, "pickc 2; req; restore");
        let view = g.observe_seat(1).view;
        let paid = &view.stack[0].paid_costs.as_ref().unwrap().objects;
        assert!(
            matches!(paid.as_slice(), [bear] if bear.handle.as_ref() == Some(&old[1][0]) && bear.name.as_deref() == Some("Grizzly Bears"))
        );
        exec(g, "settle");
    });
    check(&g, "zone 2=G0; zone 3=G1");
    // CR 601.2h, 608.2, 701.21a: every seat reads the sacrifice as the spell's
    // cost, marked as one, and the destruction, unmarked, as its resolution.
    for (seat, old) in events.iter().zip(&old) {
        use {VisibleBatchCause::*, VisibleTableEvent::*};
        assert!(
            matches!(&seat[..], [
                Batch { cause: Cost { stack: paid } }, Moved { previous: Some(bears), sacrificed: true, .. },
                Resolving { handle, .. },
                Batch { cause: Resolution { stack } }, Moved { previous: Some(dreadmaw), sacrificed: false, .. },
                Departed { .. },
            ] if [paid, stack] == [handle; 2] && [bears, dreadmaw] == old.each_ref()),
            "{seat:?}"
        );
    }
}

/// Cycling privacy, typecycling filter + always-shuffle, flashback exile/reversal/trigger, and
/// concession during announcement (with forged announcement-order check).
#[test]
fn cycling_flashback_and_concession_during_announcement() {
    // Lay Waste cycles privately from hand. Channel discards its source the
    // same way (CR 113.6j, 602.2a): Otawara costs {1} less per legendary
    // creature you control and only taps on the battlefield; Twinshot
    // Sniper's "It" is the discarded card (CR 113.7a).
    let mut g = setup(
        &[LAY_WASTE, OTAWARA, TWINSHOT_SNIPER],
        "empty; 0H Lay Waste; 0B Mountain*2; 0L Storm Crow; 1L Island; 0H Otawara, Soaring City; 0H Twinshot Sniper; 0B Otawara, Soaring City; 0B Island*3; 0B Mountain*2; 0B Isamaru, Hound of Konda; 1B Grizzly Bears",
    );
    // CR 207.2c, 602.2b: a hand ability shows its ability word and its cost now.
    let d = g.expect_decision(0, Reason::Priority);
    let labels = crate::checked_decision_labels(&g, &d)
        .decision_context
        .unwrap()
        .candidates;
    let shown = |card| {
        d.candidates.iter().zip(&labels).find_map(|(c, l)| match c {
            Candidate::Action {
                action: Action::ActivateAbility { object, .. },
            } if *object == g.obj(card) => Some((l.text.as_str(), l.mana.clone().unwrap())),
            _ => None,
        })
    };
    let cost = |generic: i64, colored: &[Color]| ManaCost {
        generic: Quantity::from(generic),
        colored: colored.to_vec(),
    };
    assert_eq!(shown(0), Some(("Cycling Lay Waste", cost(2, &[]))));
    assert_eq!(
        shown(5),
        Some(("Channel Otawara, Soaring City", cost(2, &[Color::U])))
    );
    exec(
        &mut g,
        "act 0; req; recover; chk reason -=Pay; pay 1,2; settle; act 5.0; t 14; pay 8..=10; settle; act 6.0; t p1; pay 11,12; settle",
    );
    check(
        &g,
        "zone 0=G0; zone 3=H0; hand 0=1; zone 5=G0; zone 14=H1; zone 6=G0; life 1=38; can_act 7.0=n; can_mana 7=y",
    );
    let crow = oracle_id(FixtureCatalog::Witness.get(), "Storm Crow");
    assert!(
        g.observe_seat(0)
            .view
            .objects
            .iter()
            .any(|o| o.oracle_id == crow)
    );
    assert!(
        g.observe_seat(1)
            .view
            .objects
            .iter()
            .all(|o| o.oracle_id != crow)
    );

    // Typecycling: Ash Barrens (basic land) vs Shoreline Ranger (Island), find vs decline.
    for (raw, name, pay, offered) in [
        (ASH_BARRENS, "Ash Barrens", "1", &[3u32, 5][..]),
        (SHORELINE_RANGER, "Shoreline Ranger", "1,2", &[3][..]),
    ] {
        for (pick, expected) in [
            ("pickc 3", "zone 3=H0; hand 0=1"),
            ("pick -", "zone 3=L0; hand 0=0"),
        ] {
            let mut g = setup(
                &[raw],
                &format!(
                    "empty; 0H {name}; 0B Island*2; 0L Island; 0L Grizzly Bears; 0L Forest; 1L Island"
                ),
            );
            check(&g, "can_act 0=y");
            exec(&mut g, &format!("act 0; pay {pay}; choice"));
            let d = g.expect_decision(0, Reason::SearchLibrary);
            let want: Vec<_> = offered.iter().map(|&id| g.obj(id)).collect();
            assert_eq!(d.objects_offered(), want, "{name}");
            exec(&mut g, &format!("{pick}; settle"));
            assert_eq!(
                g.state.rules.match_state.as_ref().unwrap().library_shuffles[0],
                1
            );
            check(&g, expected);
        }
    }

    // Think Twice flashback: offered while Bolt is not; abandoned cast reverses; paid cast exiles & triggers Guttersnipe.
    let mut g = setup(
        &[THINK_TWICE, GUTTERSNIPE],
        "any; 0G Think Twice; 0G Lightning Bolt; 0B Guttersnipe; 0B Island*3; libs Island*2",
    );
    check(&g, "can_cast 0=y; can_cast 1=n");
    let mut abandoned = g.fork();
    exec(&mut abandoned, "cast 0; pay -; restore");
    check(&abandoned, "stack=0; zone 0=G0");
    // CR 400.2, 702.34a: a cast from the graveyard publishes its move to every seat.
    let moves = g.capture_moves(|g| exec(g, "play 0 pay=3,4,5 check"));
    let yard = Zone::Graveyard { owner: PlayerId(0) };
    let want = [(yard, Zone::Stack, true, true, None)];
    assert!(moves[..2].iter().all(|m| m == &want), "{moves:?}");
    check(&g, "zone 0=E; hand 0=1; life 1=38; can_cast 0=n");

    // Corrosive Gale: concession during X or hybrid finishes validly; forged hybrid-before-X rejected.
    for at_hybrid in [false, true] {
        let mut g = setup(&[CORROSIVE_GALE], "empty; 0H Corrosive Gale; 0B Forest*2");
        exec(&mut g, if at_hybrid { "cast 0; x 1" } else { "cast 0" });
        g.expect_decision(
            0,
            if at_hybrid {
                Reason::ManaCostChoices
            } else {
                Reason::AnnounceX
            },
        );
        exec(&mut g, "concede 1; concede 2; concede 3");
        let end = Driver::settle(&mut g, 1);
        assert!(
            matches!(
                end,
                Advance::Finished {
                    winner: PlayerId(0)
                }
            ),
            "{end:?}"
        );
        g.checked_recoverable();
        let entry = g.state.rules.stack.last().unwrap();
        assert!(
            entry.paid.is_none()
                && entry.x.is_some() == at_hybrid
                && entry.hybrid_colors.is_empty()
        );
        if !at_hybrid {
            let mut forged = g.fork();
            forged.state.rules.stack.last_mut().unwrap().hybrid_colors =
                vec![HybridPayment::Mana(Color::G)];
            assert!(
                forged
                    .validate_state()
                    .unwrap_err()
                    .contains("announcement order")
            );
        }
    }
}

/// CR 702.66, 702.51, 702.126: delve (generic only + mid-spend restore), convoke (color/generic
/// slots, excludes Drum-tapped Elf), and improvise (generic artifacts only).
#[test]
fn delve_convoke_and_improvise_payments() {
    use mtg_sim::policy::{Policy, Strategy};

    // Delve: Treasure Cruise exiles 6 own GY cards (ignoring seat 1's GY), survives mid-spend restore.
    let mut g = setup(
        &[CRUISE],
        "any; 0H Treasure Cruise; 0B Island; 0B Forest; 1G Island; 0G Forest*6; libs Island*4",
    );
    let prep = g.prepared.clone();
    let mut strat = Strategy::new(&prep.catalog, Policy::Develop, [0; 4]);
    let mut saw = false;
    for _ in 0..12 {
        let d = g.req();
        let view = g.observe_seat(0);
        if saw {
            assert!(
                matches!(&d.shape, Shape::Pay { cost, step: PayStep::Spend { .. }, .. }
                if cost.generic == 1.into() && cost.colored == [Color::U])
            );
            crate::payment_advice::assert_no_advice(&g, d.player);
            g = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
            let ans = strat.choose_with_game(&view, &g).unwrap();
            g.reply(&d, ans);
            g.req();
            check(&g, "exile=6; cost=7+U");
            assert_restorable(&g);
            break;
        }
        let from = mtg_contracts::CostCardZone::Graveyard;
        let action = CostChoiceAction::Exile { from };
        if d.reason == (Reason::ChosenObjectCost { action }) {
            assert_eq!(d.candidates.len(), 6);
            saw = true;
        }
        let ans = strat.choose_with_game(&view, &g).unwrap();
        g.reply(&d, ans);
    }
    assert!(saw);

    // A cast can be announced even when neither mana nor convoke can cover it.
    let mut short = setup(&[HOUR], "0H Hour of Reckoning; 0B Forest; libs Island*2");
    short.req();
    assert!(matches!(
        short.observe_seat(0).decision.unwrap().mana_hint,
        Some(ManaHint::ShortCasts { .. })
    ));
    exec(&mut short, "cast 0; req");
    let unfunded = short.observe_seat(0).decision.unwrap();
    assert_eq!(unfunded.mana_hint, Some(ManaHint::Insufficient));
    assert!(unfunded.cancel);

    // CR 122.1, 605.3a: Vivid Marsh's counter-removing ability still counts.
    let vivid = record!("20b32052-f66f-4eb8-b56e-00d531907f19");
    let board = "0H Grizzly Bears; 0H Colossal Dreadmaw; 0B Forest; 0B Vivid Marsh";
    let g = setup(&[vivid], &format!("any; empty; {board}"));
    let candidates = vec![2];
    let hint = g.observe_seat(0).decision.unwrap().mana_hint;
    assert_eq!(hint, Some(ManaHint::ShortCasts { candidates }));

    use super::payment_advice::{DRUDGE_SKELETONS, GLORIOUS_ANTHEM};
    let keep = record!("79638767-fbc7-451a-b29f-d93f2ac6f102");
    let refuge = record!("07462467-e4a3-409e-bcef-9cc92ca4c299");
    // Mana-only offers stay. A chosen discard needs a fundable assignment.
    let discard = "Pegasus Refuge; 0H Island";
    for (card, source, land, short) in [
        (DRUDGE_SKELETONS, "Drudge Skeletons", "Forest", Some(true)),
        (DRUDGE_SKELETONS, "Drudge Skeletons", "Swamp", Some(false)),
        (keep, "Kher Keep", "Mountain", Some(true)),
        (keep, "Kher Keep", "Mountain*2", Some(false)),
        (refuge, discard, "Forest", None),
        (refuge, discard, "Forest*2", Some(false)),
    ] {
        let board = format!("any; empty; 0B {source}; 0B {land}; 1B Glorious Anthem");
        let mut g = setup(&[card, GLORIOUS_ANTHEM], &board);
        g.req();
        let d = g.observe_seat(0).decision.unwrap();
        let object = g.handle_for(PlayerId(0), g.obj(0)).unwrap();
        let ability = ActivatedAbilityIdentity::Printed { index: 0 };
        let action = Action::ActivateAbility { object, ability };
        let index = d.index(&Candidate::Action { action });
        assert_eq!(index.is_some(), short.is_some(), "{board}");
        let candidates = index.into_iter().collect();
        let hint = ManaHint::ShortCasts { candidates };
        let expected = short.unwrap_or(false).then_some(hint);
        assert_eq!(d.mana_hint, expected, "{board}");
    }

    // CR 601.2g–h, 702.51a: the Insect and both other creatures are
    // reserved, so the Drum cannot tap one. Emmara triggers only at payment.
    let mut g = setup(
        &[
            record!("e938ee4c-d5df-4d93-bd61-9e518fb1dc30"),
            record!("123d2b6e-114e-4767-860d-50790382ca4a"),
            record!("c65ba242-3369-48a9-864f-1b1f85238f67"),
            BLAZE,
            DRUM,
        ],
        "0H Conclave Tribunal; 0B Hornet Nest; 0B Emmara, Soul of the Accord; \
         0B Plains; 0B Springleaf Drum; 0H Blaze; 0B Mountain*2; libs Island*2",
    );
    exec(&mut g, "play 5 x=1 t=1 pay=6,7; chk tok 0=1; cast 0");
    let d = g.req();
    let Shape::Pay {
        step: PayStep::Produce { tap_payers, .. },
        ..
    } = &d.shape
    else {
        panic!()
    };
    assert!(tap_payers.iter().any(|p| {
        [TapSymbol::Color(Color::W), TapSymbol::Generic]
            .iter()
            .all(|s| p.pays.iter().any(|pay| pay.symbol == *s))
    }));
    let picks = tap_payers
        .iter()
        .map(|p| TapPick {
            candidate: p.candidate,
            pay: p
                .pays
                .iter()
                .copied()
                .find(|pay| pay.symbol == TapSymbol::Generic),
        })
        .collect();
    let pay = PayAnswer::Tap { picks };
    g.reply(&d, Answer::Pay { pay });
    let d = g.req();
    assert!(
        matches!(d.shape, Shape::Pay { cost, step: PayStep::Produce { tap_payers, tapped, equivalent: false, .. }, .. }
        if cost.generic == 0.into() && cost.colored == [Color::W] && tapped.len() == 3
        && tap_payers.iter().all(|p| tapped.iter().any(|t| t.candidate == p.candidate)))
    );
    check(&g, "tap 1=n; tap 2=n; tap T0=n; can_mana 4=n; stack=1");
    assert!(g.observe_seat(1).decision.is_none());
    exec(&mut g, "recover; mana 3; finish; req");
    check(
        &g,
        "reason=Priority; tap 1=y; tap 2=y; tap T0=y; tap 3=y; stack=2",
    );

    // Emmara can pay either colour. Leave white for the Snarecaster.
    let rosemane = |other: &str, land: &str| {
        let mut g = setup(
            &[
                record!("54b3ccdc-e5b0-44d9-bc81-a296fc5dc005"),
                record!("c65ba242-3369-48a9-864f-1b1f85238f67"),
            ],
            &format!(
                "0H Rosemane Centaur; 0B Emmara, Soul of the Accord; 0B {other}; 0B Island*3; 0B {land}; libs Island*2"
            ),
        );
        exec(&mut g, "cast 0; mana 3; mana 4; mana 5; req");
        g
    };
    let g = rosemane("Leonin Snarecaster", "Forest");
    for incremental in [false, true] {
        let mut g = g.fork();
        if incremental {
            exec(&mut g, "reserve 1");
            assert!(
                matches!(g.req().shape, Shape::Pay {cost, step: PayStep::Produce { tapped, .. }, ..}
                if cost.colored == [Color::W] && tapped[0].pay.map(|p| p.symbol) == Some(TapSymbol::Color(Color::G)))
            );
            exec(
                &mut g.fork(),
                "chk offer_submit=n; finish_undo; req; chk zone 0=H0; chk tap 1=n; chk tap 3=n",
            );
        }
        exec(&mut g, "reserve 1,2");
        assert!(
            matches!(g.req().shape, Shape::Pay { step: PayStep::Produce { tapped, .. }, .. }
            if tapped.iter().map(|p| p.pay.map(|p| p.symbol)).eq([Color::G, Color::W].map(|c| Some(TapSymbol::Color(c)))))
        );
        exec(&mut g, "finish; settle");
        check(&g, "zone 0=B; tap 1=y; tap 2=y");
    }

    // Either floating colour plus Emmara suffices. Ignore the unselected payer.
    for mut g in [g, rosemane("Grizzly Bears", "Plains")] {
        exec(&mut g, "mana 6; req");
        exec(&mut g, "reserve 1");
        exec(&mut g, "finish; settle");
        check(&g, "zone 0=B; tap 1=y; tap 2=n");
    }

    // Hour of Reckoning needs white and generic mana. The Elf paid for the Drum.
    let mut g = setup(
        &[HOUR, DRUM],
        "0H Hour of Reckoning; 1B Leonin Snarecaster; 0B Llanowar Elves; \
         0H Isamaru, Hound of Konda; 0B Leonin Snarecaster*2; 0B Grizzly Bears*3; \
         0B Plains; 0B Springleaf Drum; libs Island*2",
    );
    exec(&mut g, "play 3 pay=9 check");
    assert!(!g.state.rules.objects[&CardId(3)].attack_ready);
    let prep = g.prepared.clone();
    let mut strat = Strategy::new(&prep.catalog, Policy::Develop, [0; 4]);
    exec(&mut g, "cast 0; req; mana 10; pickc 2; col G; req");
    let view = g.observe_seat(0);
    use mtg_core::mana_advice::{PaymentAdvice, payment_advice};
    let Some(PaymentAdvice::Plan {
        activations, taps, ..
    }) = payment_advice(&prep.catalog, &view)
    else {
        panic!()
    };
    let staged =
        mtg_core::staged_payment(view.decision.as_ref().unwrap(), &[], &[], &taps).unwrap();
    assert!(
        activations.is_empty()
            && taps.len() == 6
            && staged.taps == taps
            && staged.projected.unwrap().covered
    );
    for symbol in [TapSymbol::Generic, TapSymbol::Color(Color::W)] {
        assert_eq!(
            taps.iter()
                .filter(|p| p.pay.map(|p| p.symbol) == Some(symbol))
                .count(),
            3
        );
    }
    for _ in 0..3 {
        let d = g.req();
        let ans = strat.choose_with_game(&g.observe_seat(0), &g).unwrap();
        g.reply(&d, ans);
    }
    assert_eq!(g.req().reason, Reason::Priority);
    check(
        &g,
        "tap 1=n; tap 2=y; tap 3=y; tap 4=y; tap 5=y; tap 6=y; tap 7=y; tap 8=y",
    );
    assert_restorable(&g);

    let view = g.observe_seat(1).view;
    let paid = view.stack[0].paid_costs.as_ref().unwrap();
    assert_eq!(
        paid.objects
            .iter()
            .map(|p| p.handle.clone().unwrap())
            .collect::<std::collections::BTreeSet<_>>(),
        (3..=8)
            .map(|i| g.handle_for(PlayerId(1), g.obj(i)).unwrap())
            .collect()
    );
}
