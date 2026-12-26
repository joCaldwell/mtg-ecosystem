//! Variable, hybrid, Phyrexian, cycling, typecycling, kicker, buyback, flashback, delve, convoke,
//! sacrifice, life, and counter-removal costs.
//! CR 107.3a, 107.4e-f, 118.3, 119.4, 122.1, 601.2b/f-i, 602.2b, 701.21a, 702.27/29/33/34/51/66, 734.1.
use mtg_contracts::HybridPayment;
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
mod bestowed;
mod cast_and_life_keywords;
mod cast_windows;
mod changed_programs;
mod chosen_objects;
mod chosen_reductions;
mod compared_things;
mod conditional_modes;
mod cost_words;
mod counter_placement;
mod described_things;
mod exiled_to_cast;
mod given_costs;
mod graveyard_and_target_costs;
mod keyword_actions;
mod keyword_x;
mod modal_and_text_costs;
mod monocolored_hybrid;
mod offers;
mod printed_alternatives;
mod resolving_prices;
mod shared_counters;
mod source_pays;
mod spell_additions;
mod target_counts;
mod vehicles;
mod waterbend;

const BLAZE: &str = record!("0596920f-9946-42f4-a03b-24aab67f9f1b");
const BOROS_RECRUIT: &str = record!("00abb43b-550f-42d2-9049-61ac56ff5d8d");
const VAULT_SKIRGE: &str = record!("64cf5d59-7bcd-4b0b-a160-c8468d4c0f60");
const LAY_WASTE: &str = record!("04cc9d99-69a9-499b-91bc-f2f30d217bdd");
const OTAWARA: &str = record!("e9b6a394-691c-425a-9307-76d8edc7375e");
const QUAGMIRE_DRUID: &str = record!("560e1e81-6675-4d08-8e82-cdf1abd4b3d0");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const RITE_OF_REPLICATION: &str = record!("fb60739e-1dc3-481d-a056-ad72e665c680");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const BONE_SPLINTERS: &str = record!("0c936582-d4c0-4da8-bc7e-49da5a433939");
const GREED: &str = record!("1ff62220-be95-4901-b8d8-812b9a1a1b0a");
const ISOCHRON_SCEPTER: &str = record!("ddd649f4-dbaf-48ec-8ff7-95581257772d");
const GHAVE: &str = record!("e579a72f-4933-40fe-9e57-96f8d65370bc");
const POWER_CONDUIT: &str = record!("2e358f7e-c282-4b92-8255-1436c99cda49");
const SPIKE_FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
const GUTTERSNIPE: &str = record!("c6bdaf76-6a03-4695-9c4b-f040e73435af");
const ASH_BARRENS: &str = record!("58257464-278e-45fa-8e0b-bcd9a7500bc1");
const WHISPERS: &str = record!("a4a8af4e-8686-45ba-94fd-ccf6cc8adaae");
const CRUISE: &str = record!("5b6bdf5a-2742-4851-92cd-a857a3852836");
const DRUM: &str = record!("bdeb440d-a714-40e8-9038-f651e6ae45fb");
const DISASTER_RADIUS: &str = record!("3322c865-bb2a-4201-9115-979883cd7894");
const TOXIC_DELUGE: &str = record!("afaef788-34d1-460b-b884-9d7ae6ddeb18");
const FLAMEBLAST_DRAGON: &str = record!("3180ee4f-66d7-4b73-bc10-9ee0c790ec18");
const MASK_OF_GRISELBRAND: &str = record!("b46da6bd-578c-4040-97c3-0005b78e31be");
const COURSER: &str = record!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e");
const SALVE: &str = record!("8da8644c-75a1-4fe9-8e94-900d948d631c");

#[test]
fn core_cost_mechanics_table() {
    run_cases(&[
        (
            "rite of replication unkicked",
            &[RITE_OF_REPLICATION],
            "empty; 0H Rite of Replication; 0B Island*9; 1B Grizzly Bears",
            "cast 0; add_cost -; t 10; pay 1..=4; settle",
            "tok 0=1; zone 10=B",
        ),
        (
            "CR 702.33d, 707.10: a kicked spell saved between its questions is paid, and its copy is kicked too",
            &[RITE_OF_REPLICATION, TWINCAST],
            "empty; 0H Rite of Replication; 0B Island*9; 1B Grizzly Bears; 0H Twincast; 0B Island*2",
            "cast 0; add_cost 0; req; restore; t 10; req; restore; pay 1..=9; cast 11; t s0; pay 12,13; pass 4; req; restore; chk stack=2; settle; recover",
            "tok 0=10; zone 10=B",
        ),
        (
            "CR 702.33d, 707.12: a cast copy of a card counts as kicked",
            &[
                ISOCHRON_SCEPTER,
                record!(witness_only "c2898bbd-82a4-4d26-b6ee-169b0ebe71b4"),
                record!(witness_only "ec17b9db-dd80-4b46-a1b5-215f26bf6498"),
            ],
            "any; 0H Isochron Scepter; 0H Into the Roil; 0B Bloodstone Goblin; 0B Island*6; 1B Grizzly Bears",
            "play 0 pay=3,4 prio; choice; pickc 1; act 0; pay 5,6; choice; flag accept; choice; pick 1; add_cost 0; t 9; pay 7,8; settle; recover",
            "pt 2=3/3; zone 9=H1",
        ),
        (
            "CR 601.2h: one card can't pay for discarding two",
            &[record!(witness_only "52e92296-7af9-4e68-8045-40b6d6b73910")],
            "any; 0G Rona, Sheoldred's Faithful; 0B Swamp*2; 0B Island*2; 0H Island*1",
            "",
            "can_cast 0=n",
        ),
        (
            "two cards can",
            &[record!(witness_only "52e92296-7af9-4e68-8045-40b6d6b73910")],
            "any; 0G Rona, Sheoldred's Faithful; 0B Swamp*2; 0B Island*2; 0H Island*2",
            "",
            "can_cast 0=y",
        ),
        (
            "CR 707.10: a flashed-back spell is copied after it was countered",
            &[
                record!("f5daadc1-98ff-480a-82bb-fe7bfaa7b60e"),
                record!("c51ed6e3-813b-49c4-b1de-7f92a77f8f6e"),
                record!("cc187110-1148-4090-bbb8-e205694a39f5"),
            ],
            "any; 0B Jin-Gitaxias, Progress Tyrant; 0G Galvanic Iteration; 0H Counterspell; 0B Island*4; 0B Mountain",
            "cast 1; pay 3,4,7; req; cast 2; t s0; pay 5,6; pass 4; req; restore; chk zone 1=E; pass 4; req",
            "stack=1",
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
            "greed pays 2 life to draw at 3 life and is not offered at 1 life",
            &[GREED],
            "life 0=3; 0B Greed; 0B Swamp*2; libs Island*2",
            "chk can_act 0=y; act 0; pay 1; settle",
            "life 0=1; hand 0=1; can_act 0=n",
        ),
        (
            "spike feeder removes counters; 0/0 dies while ability resolves",
            &[SPIKE_FEEDER],
            "empty; 0H Spike Feeder; 0B Forest*3",
            "play 0 pay=1,2,3 check; act 0.1; settle; act 0.1; settle",
            "zone 0=G0; life 0=44",
        ),
        (
            "toxic deluge pays announced X life; all creatures get -X/-X",
            &[TOXIC_DELUGE],
            "life 0=20; 0H Toxic Deluge; 0B Swamp*3; 1B Grizzly Bears; 1B Colossal Dreadmaw",
            "cast 0; x 3; req; recover; chk reason 3=Pay; pay 1..=3; settle",
            "life 0=17; zone 4=G1; pt 5=3/3",
        ),
        (
            // CR 107.3a-b: only a mana cost's X is 0 when that cost isn't paid.
            "toxic deluge cast free by cascade still pays its announced X life",
            &[
                TOXIC_DELUGE,
                record!("3f0c9466-5ab9-4205-a84f-b4b27b5a678e"),
            ],
            "life 0=20; 0H Bloodbraid Elf; 0B Mountain*2; 0B Forest*2; 0L Toxic Deluge; 1B Grizzly Bears; 1B Colossal Dreadmaw",
            "play 0 pay=1..=4 prio; choice; cast 5; x 3; recover; pay; settle",
            "life 0=17; zone 5=G0; zone 6=G1; pt 7=3/3",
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
             play 10 t=0 pay=11,12; chk ctr 0:+1=3; chk ctr 0:shield=1; act 9; mode 1; t 8; req; pickc 0; req; chk reason=ChooseValue; recover; pick 1; settle",
            "ctr 0:+1=3; ctr 0:shield=0; tok 0=1; ctr 8:+1=2",
        ),
        (
            "flameblast dragon: X chosen as its payment starts, saved mid-payment",
            &[FLAMEBLAST_DRAGON],
            "0B Flameblast Dragon; 0B Mountain*4",
            "atk 0->1; t p1; choice; opt y; num 2; restore; pay 1..=3; settle",
            "life 1=38; tap 4=n",
        ),
        (
            "CR 107.3c: Mask of Griselbrand's X is the power 3, never chosen",
            &[MASK_OF_GRISELBRAND, COURSER],
            "any; 0B Mask of Griselbrand; 0B Centaur Courser; 0B Swamp*6; 0H Murder; libs Island*9",
            "act 0; t 1; pay 2..=4; settle; cast 8; t 1; pay 5..=7; to_choice; opt y; settle",
            "life 0=37; hand 0=3",
        ),
        (
            "CR 119.4: 3 life is not offered at 2 life",
            &[MASK_OF_GRISELBRAND, COURSER],
            "any; life 0=2; 0B Mask of Griselbrand; 0B Centaur Courser; 0B Swamp*6; 0H Murder; libs Island*9",
            "act 0; t 1; pay 2..=4; settle; cast 8; t 1; pay 5..=7; settle",
            "zone 1=G0; life 0=2; hand 0=0",
        ),
        (
            "CR 107.1b, 119.4b: power -1 offers 0 life, which draws nothing",
            &[
                MASK_OF_GRISELBRAND,
                COURSER,
                record!("a636b62a-340b-444d-9161-f6d3367b745c"),
            ],
            "any; life 0=2; 0B Mask of Griselbrand; 0B Centaur Courser; 0B Swamp*8; 0H Death Wind; libs Island*9",
            "act 0; t 1; pay 2..=4; settle; cast 10; x 4; t 1; pay 5..=9; to_choice; opt y; settle",
            "zone 1=G0; life 0=2; hand 0=0",
        ),
        (
            "CR 603.2h: G'raha Tia declines one spell, pays for the next, and is done this turn",
            &[record!("f558c758-8f12-45f9-8683-eee33ba1fb0d"), SALVE],
            "any; 0B G'raha Tia, Scion Reborn; 0B Plains*2; 0B Swamp*2; 0H Healing Salve*2; 0H Sign in Blood; libs Island*9",
            "cast 5; mode 0; t p1; pay 1; to_choice; opt n; settle; cast 7; t p1; pay 3,4; to_choice; opt y; settle; chk life 0=38; cast 6; mode 0; t p1; pay 2; settle",
            "life 0=38; life 1=44; tok 0=1; pt T0=3/3",
        ),
        (
            "CR 800.4i: Tymna's X counts the opponent her attack killed",
            &[record!("d15642e4-e61c-4d29-af48-de837991245e")],
            "any; life 1=2; 0B Tymna the Weaver; 0B Grizzly Bears; libs Island*9",
            "atk 0->2,1->1; to_choice; chk live 1=n; opt y; settle",
            "life 0=40; hand 0=2",
        ),
        (
            "CR 734.1: Cancel after choosing X declines Flameblast Dragon's payment",
            &[FLAMEBLAST_DRAGON],
            "0B Flameblast Dragon; 0B Plains",
            "atk 0->1; t p1; choice; opt y; num 1; mana 1; cancel; req",
            "reason=0:Priority; life 1=40; tap 1=n; mana 0=-; stack=0",
        ),
        (
            "CR 734.1: Cancel reverses a Locker Room unlock; the door stays locked",
            &[record!(witness_only "b9ac4856-5cdb-479f-b0f5-7fa0b232a5ff")],
            "0B Bottomless Pool; 0B Plains",
            "unlock_right 0; mana 1; cancel; req; chk reason=0:Priority; chk tap 1=n; unlock_right 0; cancel",
            "reason=0:Priority; tap 1=n; mana 0=-",
        ),
        (
            "whispers of the muse buyback returns to hand when paid",
            &[WHISPERS],
            "0H Whispers of the Muse; 0B Island*6; libs Island*2",
            "cast 0; add_cost 0; pay 1..=6; settle",
            "hand 0=2; zone 0=H0",
        ),
        (
            "Primal Growth sacrifices a creature for two basic lands",
            &[record!(witness_only "3cbdf37b-7fe3-4791-b33c-8591158b0ce5")],
            "0H Primal Growth; 0B Forest*3; 0B Grizzly Bears; 0L Island*2",
            "cast 0; add_cost kicker; pay 1..=3; req; recover; pickc 4; choice; pickc 5,6; settle",
            "zone 4=G0; zone 5=B; zone 6=B",
        ),
        (
            "blood tribute kicked by tapping a Vampire gains the life lost",
            &[record!("aa2da79c-b36c-4120-8d7d-f5571e87e45e")],
            "0H Blood Tribute; 0B Swamp*6; 0B Vampire Nighthawk",
            "cast 0; add_cost kicker; t p1; pay 1..=6; pickc 7; settle; recover",
            "tap 7=y; life 1=20; life 0=60",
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
}

#[test]
fn a_chosen_x_stops_at_its_maximum() {
    // CR 107.3f: the player chooses X as the payment starts, up to the printed maximum.
    for (cards, board, ask, max, answer, expected) in [
        (
            [record!("b0394cf2-12a0-4d4f-87e0-fe8937e6faff"), SALVE],
            "any; 0B Well of Lost Dreams; 0B Plains*4; 0H Healing Salve*2; libs Island*9",
            "cast 5; mode 0; t p0; pay 1; to_choice; opt y; req",
            3,
            "num 2; pay 2,3; settle; chk hand 0=3; cast 6; mode 0; t p0; pay 4; to_choice; opt n; settle",
            "life 0=46; hand 0=2",
        ),
        (
            // The pain land loses 1 more life while X is being paid.
            [
                record!("588eecbf-dcfc-4b97-b81c-8b9f3d39e08f"),
                record!("33de01e9-ce5a-42d4-afcb-343cd54a6d80"),
            ],
            "any; 0B Mortarion, Daemon Primarch; 0B Swamp*3; 0B Caves of Koilos; 0H Sign in Blood; libs Island*9",
            "cast 5; t p0; pay 1,2; settle; to_choice; opt y; req",
            2,
            "num 2; mana 4.1=1; restore; pay 3; settle",
            "life 0=37; tok 0=2",
        ),
    ] {
        let mut g = setup(&cards, board);
        exec(&mut g, ask);
        let d = g.expect_decision(0, Reason::AnnounceX);
        assert!(
            matches!(&d.shape, Shape::Number { min, max: Some(top), .. }
                if *min == Quantity::zero() && *top == max.into()),
            "{d:?}"
        );
        let seen = g.capture_table_events(|g| exec(g, answer));
        assert!(seen.iter().all(|events| events.iter().any(
            |e| matches!(e, VisibleTableEvent::OptionalAnswered { accepted: true, number: Some(x), .. }
                if *x == 2.into())
        )));
        check(&g, expected);
    }
}

/// CR 702.29e, 702.53a, 702.77a: hand abilities a keyword line prints.
#[test]
fn transmute_reinforce_and_typecycling_lists() {
    run_cases(&[
        (
            // A land's mana value is 0 (CR 202.3a).
            "transmute finds a card with the same mana value, as a sorcery",
            &[
                record!("0826cf7d-7ccc-459b-a92f-29dc169628f8"), // Muddle the Mixture
                record!("46eefc72-2d9e-4389-8ae1-26d9ee472b5c"), // Tolaria West
            ],
            "step=Upkeep; 0H Muddle the Mixture; 0H Tolaria West; 0B Island*6; 0L Island; 0L Grizzly Bears; 0L Isamaru, Hound of Konda; 0L Forest; 0L Storm Crow; 0L Colossal Dreadmaw",
            "chk can_act 0=n; to_main 0; act 0; pay 2,3,4; choice; restore; chk zone 0=G0; chk offer_objs=12,9; pickc 9; settle; \
             act 1; pay 5,6,7; choice; chk offer_objs=11; pickc 11; settle",
            "zone 1=G0; zone 9=H0; zone 11=H0; shuffles 0=2",
        ),
        (
            "reinforce puts its counters on an attacker",
            &[record!("66bf0c4b-0c36-4d63-a929-5a7427a07279")], // Hunting Triad
            "0H Hunting Triad; 0B Forest*4; 0B Grizzly Bears",
            "to Attackers; atk 5->1; act 0; t 5; pay 1..=4; recover; settle; to End",
            "zone 0=G0; ctr 5:+1=3; life 1=35",
        ),
        (
            "each typecycling of a list is its own ability",
            &[record!("d0a3b261-3daf-4082-8bc5-e66326a6c382")], // Valley Rannet
            "0H Valley Rannet*2; 0B Island*4; 0L Mountain; 0L Forest; 0L Island",
            "act 0.0; pay 2,3; choice; chk offer_objs=6; pickc 6; settle; act 1.1; pay 4,5; choice; chk offer_objs=7; pickc 7; settle",
            "zone 0=G0; zone 1=G0; zone 6=H0; zone 7=H0",
        ),
    ]);
}

/// Blaze X announcement + forged origin, Boros Recruit hybrid, Bone Splinters sacrifice,
/// cycling/channel/typecycling, flashback, delve, and convoke.
#[test]
fn x_hybrid_sacrifice_cycling_flashback_delve_and_convoke() {
    let mut g = setup(
        &[BLAZE],
        "0H Blaze; 0B Mountain*3; 1B Colossal Dreadmaw; libs Island*2",
    );
    exec(&mut g, "cast 0; x 2; t p1; req");
    let mut forged = g.fork();
    let cast = forged.state.rules.stack[0].cast.as_mut().unwrap();
    cast.from = Zone::Graveyard { owner: PlayerId(0) };
    assert!(forged.validate_state().is_err());
    exec(&mut g, "pay 1,2,3; settle; chk life 1=38; chk zone 0=G0");

    let mut g = setup(&[BOROS_RECRUIT], "empty; 0H Boros Recruit; 0B Plains");
    exec(&mut g, "cast 0");
    assert_eq!(
        g.expect_decision(0, Reason::ManaCostChoices).candidates,
        [Color::R, Color::W].map(|c| mtg_witness::outcome(&[HybridPayment::Mana(c)]))
    );
    exec(&mut g, "hyb W; pay 1; settle; chk zone 0=B");

    let mut g = setup(
        &[BONE_SPLINTERS],
        "empty; 0H Bone Splinters; 0B Swamp; 0B Grizzly Bears; 1B Colossal Dreadmaw",
    );
    exec(
        &mut g,
        "cast 0; t 3; req; chk then 0=Sacrifice a creature; pay 1",
    );
    assert_eq!(
        g.expect_decision(0, Reason::SacrificeCost).candidates,
        vec![Candidate::Object { object: g.obj(2) }]
    );
    exec(
        &mut g,
        "pickc 2; req; restore; settle; chk zone 2=G0; chk zone 3=G1",
    );

    // Cycling, channel cost reduction, and typecycling.
    let mut g = setup(
        &[LAY_WASTE, OTAWARA, ASH_BARRENS],
        "empty; 0H Lay Waste; 0B Mountain*2; 0L Storm Crow; 0H Otawara, Soaring City; 0B Island*3; 0B Isamaru, Hound of Konda; 1B Grizzly Bears; 0H Ash Barrens; 0B Mountain; 0L Island",
    );
    exec(
        &mut g,
        "act 0; req; recover; pay 1,2; settle; act 4.0; t 9; pay 5..=7; settle; act 10; pay 11; choice; pickc 12; settle",
    );
    check(
        &g,
        "zone 0=G0; zone 3=H0; zone 4=G0; zone 9=H1; zone 10=G0; zone 12=H0; shuffles 0=1",
    );

    // Flashback: offered in graveyard, abandoned reverses, paid exiles & triggers Guttersnipe.
    let mut g = setup(
        &[THINK_TWICE, GUTTERSNIPE],
        "any; 0G Think Twice; 0G Lightning Bolt; 0B Guttersnipe; 0B Island*3; libs Island*2",
    );
    check(&g, "can_cast 0=y; can_cast 1=n");
    exec(
        &mut g.fork(),
        "cast 0; pay -; restore; chk stack=0; chk zone 0=G0",
    );
    exec(
        &mut g,
        "play 0 pay=3,4,5 check; chk zone 0=E; chk hand 0=1; chk life 1=38; chk can_cast 0=n",
    );

    // Delve: Treasure Cruise exiles 6 own graveyard cards (ignoring opponent's graveyard).
    let mut g = setup(
        &[CRUISE],
        "any; 0H Treasure Cruise; 0B Island; 0B Forest; 1G Island; 0G Forest*6; libs Island*4",
    );
    exec(
        &mut g,
        "cast 0; reserve 4,5,6,7,8,9; mana 1; mana 2; finish",
    );
    exec(
        &mut g,
        "req; chk exile=6; chk cost=7+U; recover; settle; chk hand 0=3",
    );

    // Convoke: Conclave Tribunal reserves creatures so Springleaf Drum cannot tap them; Emmara triggers at payment.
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
    let picks = tap_payers
        .iter()
        .map(|p| TapPick {
            candidate: p.candidate,
            pay: p
                .pays
                .iter()
                .copied()
                .find(|pay| pay.symbol == CostPart::Generic),
        })
        .collect();
    g.reply(
        &d,
        Answer::Pay {
            pay: PayAnswer::Tap { picks },
        },
    );
    check(&g, "tap 1=n; tap 2=n; tap T0=n; can_mana 4=n; stack=1");
    exec(
        &mut g,
        "recover; mana 3; finish; req; chk reason=Priority; chk tap 1=y; chk tap 2=y; chk tap T0=y; chk tap 3=y; chk stack=2",
    );
}
