//! CR 500.7, 611.2a–b, 800.4a/m: as-long-as bounds, pending grants starting mid-resolution, next turns, and departed players.
use mtg_contracts::kir::{
    Change, Context, Node, PlayerExpr, SetExpr, Tiers, Until, Verb, definition_tiers,
};
use mtg_contracts::{Definition, Instruction};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const AEGIS_ANGEL: &str = record!("5902e074-7154-4fc7-8776-b87e8b1925e7");
const MU_YANLING: &str = record!("5f39accf-62fd-407a-a147-781210569d33");
const ACT_OF_TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");
const ACT_OF_AGGRESSION: &str = record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c");

#[test]
fn as_long_as_pending_resolution_bounds_and_departed_until_next_turn() {
    // Aegis Angel: grant ends permanently when Act of Treason steals the Angel.
    let mut g = setup(
        &[AEGIS_ANGEL, ACT_OF_TREASON],
        "profile=cap30-lasting-durations; seed=30; 0H Aegis Angel; 0B Plains*6; 1B Grizzly Bears; 1H Act of Treason; 1B Mountain*3; libs Island*8",
    );
    exec(
        &mut g,
        "cast 0; pay 1..=6; choice; t 7; settle; chk has_kw 7=Indestructible; chk no_kw 0=Indestructible",
    );
    exec(
        &mut g,
        "to_main 1; recover; chk has_kw 7=Indestructible; play 8 t=0 pay=9..=11 check; chk ctrl 0=1; chk no_kw 7=Indestructible",
    );
    exec(
        &mut g,
        "to_main 0; recover; chk ctrl 0=0; chk no_kw 7=Indestructible",
    );

    // Synthetic Reclaiming Angel: stolen in response -> grant created pending -> reclaimed in same resolution -> starts & lasts.
    let mut angel: Definition = mtg_witness::lower_tiers(AEGIS_ANGEL, Tiers::EXECUTES);
    (angel.name, angel.oracle_id, angel.source_labels) = (
        "Synthetic Reclaiming Angel".into(),
        "3a0e7c52-30a1-4c55-9d1e-6c1f0b0d7e30".into(),
        None,
    );
    let Instruction::Kernel { source_block, .. } = angel.triggered[0].program.instructions[0];
    angel.triggered[0]
        .program
        .instructions
        .push(Instruction::Kernel {
            source_block,
            node: Node::Do(Verb::continuous(
                SetExpr::source(),
                Until::Indefinite,
                vec![Change::Controller {
                    player: PlayerExpr::you(Context::Triggered),
                }],
            )),
        });
    angel.capabilities = angel.requirements();
    assert_eq!(definition_tiers(&angel).unwrap(), Tiers::EXECUTES);
    let cat = mtg_witness::catalog_defs([
        angel,
        mtg_witness::lower_tiers(ACT_OF_AGGRESSION, Tiers::EXECUTES),
    ]);
    let mut g = Board::from_catalog(cat, "cap30-lasting-durations")
        .seed([30; 32])
        .hand(0, "Synthetic Reclaiming Angel")
        .battlefield_n(0, "Plains", 6)
        .battlefield(1, "Grizzly Bears")
        .hand(1, "Act of Aggression")
        .battlefield_n(1, "Mountain", 5)
        .libraries("Island", 8)
        .start();
    exec(
        &mut g,
        "cast 0; pay 1..=6; choice; t 7; pass; req; chk reason=1:Priority; chk stack=1; chk zone 0=B; cast 8; hyb R,R; t 0; pay 9..=13; settle; chk ctrl 0=0; chk has_kw 7=Indestructible",
    );
    exec(
        &mut g,
        "to_main 1; recover; chk ctrl 0=0; chk has_kw 7=Indestructible",
    );

    // Mu Yanling -5/-0 until seat 0's next turn: seat 0 concedes in seat 1's turn -> stands through seats 1-3, ends at seat 1's next main.
    let mut g = setup(
        &[MU_YANLING],
        "profile=cap30-lasting-durations; seed=30; 0H Mu Yanling, Celestial Wind; 0B Island*6; 1B Grizzly Bears; libs Island*8",
    );
    exec(
        &mut g,
        "play 0 pay=1..=6 check; use 0 t=7 check; chk pt 7=-3/2",
    );
    exec(
        &mut g,
        "to_main 1; recover; chk pt 7=-3/2; concede 0; recover; chk pt 7=-3/2",
    );
    for step in ["to End", "to_turn 2; to End", "to_turn 3; to End"] {
        exec(&mut g, &format!("{step}; recover; chk pt 7=-3/2"));
    }
    exec(&mut g, "to_main 1; recover; chk pt 7=2/2");
    check(&g, "pt 7=2/2");
}

/// CR 500.7, 608.2d, 611.2a-b, 800.4a: when stated durations begin and end, and which change is chosen.
#[test]
fn stated_durations_and_chosen_changes() {
    const POSSESSION_ENGINE: &str = record!("ab7c0256-eea9-4e0d-932d-c25460eed836");
    const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
    const AQUITECTS_WILL: &str = record!("d02befcb-3e2c-4cfe-a913-9bb648e5bb2c");
    const VAMPIRE_HEXMAGE: &str = record!("fcb2a95b-cef0-4b29-8b2b-538f380aff2b");
    const TAUNT: &str = record!("24cf7fad-233b-49fd-b2a1-a29e3e30041c");
    const SPHINXS_DECREE: &str = record!("7d615b37-8dc6-4142-bf9a-9815dd99025a");
    const TIME_WARP: &str = record!("dbd6a94b-62ff-4a10-9d52-bdd90b26e425");
    const BRIGHTLING: &str = record!("909ff4a8-8bdd-4478-bd43-ce5175a02d68");
    const RESILIENT_KHENRA: &str = record!("eb23f999-e7f9-4082-b322-5b00ba64b458");
    run_cases(&[
        (
            "a Vehicle destroyed before its trigger resolves neither steals nor stops the creature",
            &[POSSESSION_ENGINE, DISENCHANT],
            "any; 0H Possession Engine; 1B Grizzly Bears; 1H Disenchant; 0B Island*5; 1B Plains*2; libs Forest*6",
            "cast 0; pay 3..=7; choice; t 1; pass; req; cast 2; t 0; pay 8,9; settle; chk zone 0=G0; chk ctrl 1=1; to_turn 1; atk 1->0; to PostcombatMain",
            "life 0=38",
        ),
        (
            "removing one land's flood counter leaves the other an Island",
            &[AQUITECTS_WILL, VAMPIRE_HEXMAGE],
            "any; 0H Aquitect's Will*2; 1B Mountain*2; 0B Vampire Hexmage; 0B Island*2; libs Forest*6",
            "play 0 t=2 pay=5 check; play 1 t=3 pay=6 check; chk subtypes 2=Mountain,Island; use 4 t=2 check",
            "subtypes 2=Mountain; subtypes 3=Mountain,Island",
        ),
        (
            "an extra turn is the taunted player's next turn, and the one after it is free",
            &[TAUNT, TIME_WARP],
            "any; 0H Taunt; 0H Time Warp; 1B Grizzly Bears; 0B Island*6; libs Forest*6",
            "play 0 t=p1 pay=3 check; play 1 t=p1 pay=4..=8 check; to_turn 1; refuse -; atk 2->0; to End; next_turn; atk -; settle",
            "live 1=y; life 0=38",
        ),
        (
            "a taunted player who leaves takes the effect along",
            &[TAUNT],
            "any; 0H Taunt; 1B Grizzly Bears; 2B Grizzly Bears; 0B Island; libs Forest*6",
            "play 0 t=p1 pay=3 check; concede 1; recover; to_turn 2; atk -; recover",
            "live 1=n; life 0=40",
        ),
        (
            "each opponent's instants wait through that player's own next turn alone",
            &[SPHINXS_DECREE],
            "any; 0H Sphinx's Decree; 1H Lightning Bolt; 2H Lightning Bolt; 1B Mountain; 2B Mountain; 0B Plains*2; libs Forest*6",
            "play 0 pay=5,6 check; pass; chk can_cast 1=y; to_turn 1; chk can_cast 1=n; pass; chk can_cast 2=y; to_turn 2; chk can_cast 2=n; pass 3",
            "can_cast 1=y",
        ),
        (
            "Brightling's one ability offers either change",
            &[BRIGHTLING],
            "any; 0B Brightling; 0B Island*3; libs Forest*6",
            "act 0.3; pay 1; choice; inst 1; settle; chk pt 0=2/4; act 0.3; pay 2; choice; inst 0; settle; act 0.3; pay 3; choice; inst 0; settle",
            "pt 0=4/2",
        ),
        (
            "Khenra's optional pump reads its power once",
            &[RESILIENT_KHENRA],
            "any; 0H Resilient Khenra*2; 1B Grizzly Bears; 0B Forest*4; libs Forest*6",
            "cast 0; pay 3,4; choice; t 0; choice; opt y; settle; chk pt 0=4/4; cast 1; pay 5,6; choice; t 2; choice; opt n; settle",
            "pt 0=4/4; pt 2=2/2",
        ),
    ]);
}

/// CR 608.2d, 701.12a-b, 800.4a: exchanged control, and control given to a chosen opponent.
#[test]
fn exchanged_and_given_control() {
    const SWITCHEROO: &str = record!("68227969-39cf-42cf-b3b8-cf8a04647d7e");
    const LIGHTNING_BOLT: &str = record!("4457ed35-7c10-48c8-9776-456485fdf070");
    const AVARICE_TOTEM: &str = record!("c4698dcc-baa0-44c5-a283-22f9dfe150f5");
    const AKROAN_HORSE: &str = record!("8d0213d7-9e25-49d2-93fa-1d346cb2e869");
    run_cases(&[
        (
            "an exchange with one target gone moves neither creature",
            &[SWITCHEROO, LIGHTNING_BOLT],
            "any; 0H Switcheroo; 0B Grizzly Bears; 1B Grizzly Bears; 1H Lightning Bolt; 0B Island*5; 1B Mountain; libs Forest*6",
            "cast 0; t 1,2; pay 4..=8; pass; req; cast 3; t 1; pay 9; settle",
            "zone 1=G0; ctrl 2=1",
        ),
        (
            "an exchanged creature stays when the control effect it was under ends",
            &[SWITCHEROO, ACT_OF_TREASON],
            "any; 0H Switcheroo; 0H Act of Treason; 1B Grizzly Bears; 2B Grizzly Bears; 0B Island*5; 0B Mountain*3; libs Forest*6",
            "play 1 t=2 pay=9..=11 check; cast 0; t 2,3; pay 4..=8; settle; chk ctrl 2=2; chk ctrl 3=0; to_turn 1; recover",
            "ctrl 2=2; ctrl 3=0",
        ),
        (
            "a creature given in exchange comes back when its new controller leaves",
            &[SWITCHEROO],
            "any; 0H Switcheroo; 0B Grizzly Bears; 1B Grizzly Bears; 0B Island*5; libs Forest*6",
            "cast 0; t 1,2; pay 3..=7; settle; chk ctrl 1=1; chk ctrl 2=0; concede 1; recover; to End",
            "ctrl 1=0; zone 2=gone",
        ),
        (
            "Avarice Totem trades itself for a permanent of another player only",
            &[AVARICE_TOTEM],
            "any; 0B Avarice Totem; 0B Grizzly Bears; 1B Grizzly Bears; 0B Forest*10; libs Forest*6",
            "use 0 t=1 pay=3..=7 check; chk ctrl 0=0; chk ctrl 1=0; use 0 t=2 pay=8..=12 check",
            "ctrl 0=1; ctrl 2=0",
        ),
        (
            "you choose the opponent who gets the Horse",
            &[AKROAN_HORSE],
            "any; 0H Akroan Horse; 0B Forest*4; libs Forest*6",
            "cast 0; pay 1..=4; choice; pickp 2; settle; recover; chk ctrl 0=2; to_main 2; settle",
            "tok 0=1; tok 1=1; tok 2=0; tok 3=1",
        ),
    ]);
}

/// CR 205.1a, 508.1d, 701.12b: a resolved effect says what it does in Magic's words.
#[test]
fn an_effect_says_what_it_does() {
    for (records, board, script, text) in [
        (
            &[record!("2315b044-bfd2-40dd-a73e-4cf064b36999")][..],
            "any; 0B Hidden Gibbons; 1H Lightning Bolt; 1B Mountain; libs Forest*6",
            "pass; play 1 t=p0 pay=2; settle",
            "Is a 4/4 Ape creature",
        ),
        (
            &[
                record!("3577c47e-76d3-4659-b922-31c4b74be3a0"),
                record!("938b4e2c-88d9-4637-bc00-e228920c9a78"),
            ],
            "any; 1>0B Enduring Vitality; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Forest*6",
            "play 2 t=0 pay=3,4,5; settle",
            "Is an enchantment and not a creature",
        ),
        (
            &[record!("68227969-39cf-42cf-b3b8-cf8a04647d7e")],
            "any; 0H Switcheroo; 0B Grizzly Bears; 1B Storm Crow; 0B Island*5; libs Forest*6",
            "cast 0; t 1,2; pay 3..=7; settle",
            "You control Storm Crow, Seat 2 controls Grizzly Bears",
        ),
        (
            &[record!("24cf7fad-233b-49fd-b2a1-a29e3e30041c")],
            "any; 0H Taunt; 1B Grizzly Bears; 0B Island; libs Forest*6",
            "play 0 t=p1 pay=2 check",
            "Creatures Seat 2 controls attack you if able",
        ),
    ] {
        let mut g = setup(records, board);
        exec(&mut g, script);
        let effects = g.observe_seat(0).view.effects;
        let said: Vec<_> = effects.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(said, [text]);
    }
}

#[test]
fn kept_tapped_for_as_long_as_it_stays_tapped() {
    const RUBINIA_SOULSINGER: &str = record!("bd3eeaba-964b-49ea-bb11-5875a78b8a4c");
    const EVERGLOVE_COURIER: &str = record!("31da3df3-5b79-42d0-9018-76bc73411954");
    const STATIC_ORB: &str = record!("0004ebd0-dfd6-4276-b4a6-de0003e94237");
    run_cases(&[(
        "CR 502.3: what stays tapped keeps its effect and leaves the limit to the rest",
        &[RUBINIA_SOULSINGER, EVERGLOVE_COURIER, STATIC_ORB],
        "any; 0B Rubinia Soulsinger; 0B Everglove Courier; 0B Static Orb; 0B Forest*3; 1B Grizzly Bears; libs Forest*6",
        "use 0 t=6 check; use 1 t=1 pay=3..=5 check; chk ctrl 6=0; chk pt 1=4/3; \
         to_choice; recover; pickc 0,1; recover; pickc 3,4; to_main 0; chk tap 5=y; chk ctrl 6=0; chk pt 1=4/3; \
         to_choice; pickc 1; to_main 0; chk tap 0=n",
        "ctrl 6=1; pt 1=4/3",
    )]);
}
