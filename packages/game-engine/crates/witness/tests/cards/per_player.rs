//! Per-player "they" control/sacrifice, opponent-controlled damage and
//! per-player target picks.
//! CR 101.4, 108.3, 120.3c, 120.4, 601.2c, 608.2b-c, 610.3, 613.1b/4c/7, 701.21a.
use mtg_contracts::Instruction;
use mtg_contracts::kir::{Node, PlayerExpr, Tiers, Verb, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

const CHAINWHIRLER: &str = record!("0342b085-be20-475a-bc38-59b9cb6012e8");
const HOMEWARD_PATH: &str = record!("cb8ec2e4-8223-4172-8f2c-37c918a573fa");
const TROSTANI: &str = record!("9a2fdc0e-e0de-47fc-95e4-04e725ddf060");
const DEATH_PIT_OFFERING: &str = record!("d445032b-b243-4203-9c88-a0ac357fb9b5");
const HELIOD: &str = record!("4ea488b2-5ba0-4565-b928-570c8e03b926");
const AKROMA: &str = record!("107f204c-9fd3-490d-8887-be63d14fc6a4");
const GRASP_OF_FATE: &str = record!("1b26a54f-6c27-4940-b77e-2a66175c5eff");
const SYLVAN_OFFERING: &str = record!("732aaa4b-22ea-49e2-b09f-e6169f726537");

/// CR 108.3, 608.2c/f, 611.2c, 613.1b/4c/7b: Homeward Path and Trostani Discordant return each
/// creature to its owner in one effect (leaving noncreatures and already-owned creatures unchanged,
/// and dropping anthem buffs). Akroma's return makes Heliod a creature only afterwards, so it stays.
#[test]
fn each_player_gains_control_of_the_creatures_they_own() {
    let mut g = run(
        &[HOMEWARD_PATH, HELIOD, AKROMA],
        "seed=37; any; 0B Homeward Path; 1>0B Grizzly Bears; 1>0B Island; 1>0B Heliod, God of the Sun; 0B Soul's Attendant; 0>1B Akroma, Angel of Wrath; 2B Island; libs Forest*8",
        "use 0 check",
        "ctrl 1=1; ctrl 2=0; ctrl 3=0; ctrl 5=0; has_type 3=Creature",
    );
    // CR 800.4a: an owner leaving takes their members; the rest stay returned.
    exec(&mut g, "concede 1; req; chk ctrl 5=0; recover");

    let mut g = setup(
        &[TROSTANI],
        "seed=37; 0B Trostani Discordant; 1>0B Grizzly Bears; libs Forest*8",
    );
    check(&g, "pt 1=3/3");
    g.pass_until(|game, _| {
        game.state.rules.turn.step == TurnStep::End && !game.state.rules.stack.is_empty()
    });
    exec(&mut g, "recover; settle");
    check(&g, "ctrl 1=1; ctrl 0=0; pt 1=2/2");
}

/// CR 101.4, 120.3c, 120.4, 701.21a: simultaneous each-player sacrifice (widened Death Pit Offering)
/// and Chainwhirler's single damage event hitting current opponents, their creatures, and planeswalkers.
#[test]
fn each_player_sacrifices_all_and_chainwhirler_hits_current_opponents() {
    let mut offering = mtg_witness::lower_tiers(DEATH_PIT_OFFERING, Tiers::EXECUTES);
    let mut widened = 0;
    for ability in &mut offering.triggered {
        for instr in &mut ability.program.instructions {
            if let Instruction::Kernel {
                node:
                    Node::Do(Verb::Sacrifice {
                        player,
                        count: None,
                        ..
                    }),
                ..
            } = instr
            {
                *player = PlayerExpr::EachPlayer;
                widened += 1;
            }
        }
    }
    assert_eq!(widened, 1);
    offering.capabilities = offering.requirements();
    assert_eq!(definition_tiers(&offering).unwrap(), Tiers::EXECUTES);
    let mut g = Board::from_catalog(mtg_witness::catalog_defs([offering]), "per-player")
        .seed([37; 32])
        .hand(0, "Death Pit Offering")
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Typhoid Rats")
        .battlefield(1, "Llanowar Elves")
        .battlefield_n(0, "Swamp", 4)
        .libraries("Forest", 8)
        .start();
    exec(&mut g, "play 0 pay=4,5,6,7 check");
    check(&g, "zone 1=G0; zone 2=G1; zone 3=G1");

    let g = run(
        &[CHAINWHIRLER, super::planeswalker::JACE],
        "seed=37; 0H Goblin Chainwhirler; 0B Mountain*3; 1B Jace Beleren; 0>1B Grizzly Bears; 1>0B Grizzly Bears; 1B Sol Ring; libs Forest*8",
        "play 0 pay=1,2,3 check",
        "life 1=39; ctr 4:loyalty=2; dmg 5=1; dmg 6=0; dmg 7=0",
    );
    assert_eq!(
        g.trace()
            .batches()
            .flat_map(|b| &b.occurrences)
            .filter(|r| matches!(r.proposed, ProposedEvent::Damage { .. }))
            .count(),
        1
    );
}

/// CR 601.2c, 608.2b, 610.3: "for each opponent, exile up to one target
/// ... that player controls" offers one optional pick per opponent. A
/// picked creature stolen by another opponent before resolution is no
/// longer controlled by its pick's player, so only the other pick is exiled.
#[test]
fn each_opponent_picks_one_target_that_player_controls() {
    use crate::token_controllers::{ACT_OF_AGGRESSION, aggression};
    let mut g = setup(
        &[GRASP_OF_FATE, ACT_OF_AGGRESSION],
        "any; 0H Grasp of Fate; 0B Plains*3; 1B Grizzly Bears; 2B Sol Ring; \
         3B Grizzly Bears; 2H Act of Aggression; 2B Mountain*5; libs Island*8",
    );
    exec(&mut g, "play 0 pay=1,2,3 prio; to_choice; t 4|5|-; pass 2");
    mtg_witness::reject_forged(
        &g,
        |s| s["stack"][0]["targets"][0][0]["player"] = u8::MAX.into(),
        "target",
    );
    let stolen = g.obj(4);
    aggression(&mut g, 7, stolen, &[8, 9, 10, 11, 12]);
    exec(&mut g, "settle");
    check(&g, "ctrl 4=2; zone 4=B; zone 5=E; zone 6=B");
}

/// CR 101.4, 120.3, 121.2c, 122.1f, 608.2b/c/h, 701.21a: the instruction
/// selects each qualifying member once, using its own event or target.
#[test]
fn filtered_player_instructions() {
    const SHATTER: &str = record!("2ffc7509-c7ce-44c4-a8cf-90ed161b5d10");
    const ORNAMENT: &str = record!("634a61a1-47a4-4a23-b138-fb487e6a7cba");
    const FEED: &str = record!("405a2cf9-62a0-460c-bf2a-ce4c351b61ce");
    const ATLAS: &str = record!("b85d54e9-4f21-4440-9fd4-7b73b560c99d");
    const DRAGONS: &str = record!("88e912e3-0548-4a4a-94c1-c804093ca1b0");
    const HYDRA: &str = record!("8f504855-f3df-4284-a189-e799bcddf620");
    const VINCENT: &str = record!("b8961205-87fa-4cce-aba9-84fa2f91a67f");
    const PAPALYMO: &str = record!("334e83cd-b513-4bd4-89a2-86875667e6c4");
    const ELF: &str = record!("9d95d173-5c7f-4e0c-bcdc-9b90fcd7339b");
    mtg_witness::run_cases(&[
        (
            "control before destruction, one draw even for two large creatures",
            &[SHATTER, HYDRA],
            "0H Shatter the Sky; 0B Plains*4; 1>2B Hydra Omnivore*2; 3B Grizzly Bears",
            "play 0 pay=1,2,3,4",
            "hand 1=0; hand 2=1; hand 3=0; zone 5=G1; zone 6=G1; zone 7=G3",
        ),
        (
            "the named permanent may belong to another player",
            &[ORNAMENT],
            "0B Bonder's Ornament; 0B Forest*4; 1>3B Bonder's Ornament",
            "use 0 pay=1,2,3,4",
            "hand 0=1; hand 1=0; hand 2=0; hand 3=1",
        ),
        (
            "three poison qualifies but two does not",
            &[FEED, ATLAS, ELF],
            "0H Feed the Infection; 0B Swamp*4; 0B Glistener Elf*5",
            "atk 5->1,6->1,7->1,8->2,9->2; to PostcombatMain; play 0 pay=1,2,3,4",
            "hand 0=3; life 0=37; poison 1=3; life 1=37; poison 2=2; life 2=40; life 3=40",
        ),
        (
            "exclude only the legal target",
            &[DRAGONS],
            "0H Death by Dragons; 0B Mountain*6",
            "play 0 t=p2 pay=1,2,3,4,5,6",
            "tok 0:Dragon Token=1; tok 1:Dragon Token=1; tok 2=0; tok 3:Dragon Token=1",
        ),
        (
            "lost sole target stops the spell",
            &[DRAGONS],
            "0H Death by Dragons; 0B Mountain*6",
            "play 0 t=p2 pay=1,2,3,4,5,6 prio; concede 2; settle",
            "tok 0=0; tok 1=0; tok 3=0; zone 0=G0",
        ),
        (
            "combat recipient takes no second hit",
            &[HYDRA, VINCENT],
            "0B Hydra Omnivore",
            "atk 0->2; to PostcombatMain",
            "life 0=40; life 1=32; life 2=32; life 3=32",
        ),
        (
            "only the opponent who lost life chooses among their strongest creatures",
            &[PAPALYMO, HYDRA],
            "0B Papalymo Totolymo; 0B Forest*4; 0B Grizzly Bears; 1B Grizzly Bears; 1B Hydra Omnivore*2; 2B Hydra Omnivore",
            "atk 5->1; blk -; to PostcombatMain; use 0 pay=1,2,3,4 prio; choice; chk offer_objs=7,8; restore; pickc 7; settle",
            "zone 0=G0; zone 6=B; zone 7=G1; zone 8=B; zone 9=B",
        ),
    ]);
}

/// CR 608.2d, 608.2f, 608.2h: "you and that player each" includes the
/// controller and the opponent chosen or dealt combat damage.
#[test]
fn you_and_that_player_share_the_effect() {
    run(
        &[SYLVAN_OFFERING],
        "any; 0H Sylvan Offering; 0B Forest*3; libs Forest*8",
        "play 0 x=2 pay=1,2,3 prio; to_choice; recover; pickp 2; to_choice; pickp 3; settle; recover",
        "tok 0=3; tok 1=0; tok 2=1; tok 3=2; pt T0=2/2",
    );
    let mut g = setup(
        &[record!("911b8849-dd0a-4383-8403-ea80227c5d7d")],
        "0B Diviner Spirit; libs Forest*4",
    );
    exec(
        &mut g,
        "atk 0->2; blk -; to CombatDamage; req; chk reads 3=other:p2,amount:2; recover; chk reads 1=other:p2,amount:2; to PostcombatMain",
    );
    check(&g, "life 2=38; hand 0=2; hand 1=0; hand 2=2; hand 3=0");
}

/// CR 400.3, 608.2c-d,h: resolve each choice and set for the player named there.
#[test]
fn named_player_cards_and_permanents() {
    let skullwinder = record!(witness_only "d3d8dd6e-a80b-4063-a542-ff67ef8dad4f");
    mtg_witness::run_cases(&[
        (
            "the chosen opponent picks after the target returns",
            &[skullwinder],
            "0H Skullwinder; 0B Forest*3; 0G Plains; 1G Island; 2G Mountain; 2G Forest",
            "cast 0; pay 1,2,3; choice; t 4; choice; chk zone 4=H0; pickp 2; choice; recover; chk reason=2:ResolveCardChoice; chk prompt 2=Return a card from graveyard to hand; chk offer_objs=6,7; pickc 7; settle",
            "zone 7=H2; zone 6=G2; zone 5=G1",
        ),
        (
            "empty graveyard needs no answer",
            &[skullwinder],
            "0H Skullwinder; 0B Forest*3; 0G Plains; 1G Island",
            "cast 0; pay 1,2,3; choice; t 4; choice; pickp 2; settle",
            "zone 4=H0; zone 5=G1; hand 2=0",
        ),
        (
            "all matching cards go to their owners",
            &[record!(witness_only "49e0af9d-eb76-4ad6-b60a-430ae353728c")],
            "0H Empty the Catacombs; 0B Swamp*4; 0G Grizzly Bears; 2G Grizzly Bears*2; 2G Island",
            "play 0 pay=1..=4",
            "zone 5=H0; zone 6=H2; zone 7=H2; zone 8=G2",
        ),
        (
            "any number of opponents, one target each",
            &[record!("de1ca6ed-b275-4f62-ba05-f31b3659b352")],
            "0H Windgrace's Judgment; 0B Swamp*3; 0B Forest*2; 1B Grizzly Bears; 2B Sol Ring; 3B Grizzly Bears",
            "cast 0; t 6|-|8; pay 1..=5; settle",
            "zone 6=G1; zone 7=B; zone 8=G3",
        ),
        (
            "only artifacts controlled by the damaged player",
            &[record!(witness_only "d9b066ff-9519-415c-ae17-bfea703c9889")],
            "0B Hellkite Tyrant; 1B Sol Ring; 1>2B Sol Ring; 2B Sol Ring; 2B Forest",
            "atk 0->2; blk -; to PostcombatMain",
            "ctrl 1=1; ctrl 2=0; ctrl 3=0; ctrl 4=2",
        ),
        (
            "draw with one opponent and untap with another",
            &[record!(witness_only "73ec7a0b-274a-4a10-a173-ff1625d62fce")],
            "0H Intellectual Offering; 0B Island*5; 0B Sol Ring; 1B Sol Ring; 2B Sol Ring; 2B Forest; libs Forest*5",
            "cast 0; pay 1..=5; mana 6; pass; mana 7; pass; mana 8; mana 9; choice; pickp 1; choice; pickp 2; settle",
            "hand 0=3; hand 1=3; hand 2=0; tap 6=n; tap 7=y; tap 8=n; tap 9=y",
        ),
    ]);
}

/// CR 601.2c, 608.2b, 608.2d, 608.2g, 614.1a: one optional pick in each opponent's graveyard. The
/// controller casts the legal picks in any order, or declines any of the cards that would enter.
#[test]
fn each_opponents_graveyard_has_its_own_pick() {
    const DILUVIAN: &str = record!("f21ce158-2925-4658-ab7b-b73718d31965");
    const SEPULCHRAL: &str = record!("480454a0-fb10-432b-a963-8b0c0ffc6680");
    const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");
    const SPELLS: &str = "any; 0H Diluvian Primordial; 0B Island*7; 1G Lightning Bolt; 2G Lightning Bolt; 3G Lightning Bolt; 0H Cremate; 0B Swamp; libs Island*8";
    mtg_witness::run_cases(&[
        (
            "two of three picked, cast in the chosen order",
            &[DILUVIAN, CREMATE],
            SPELLS,
            "play 0 pay=1..=7 prio; to_choice; t 8|-|10; choice; chk offer_count=3; restore; cast 10; cancel; recover; cast 10; t p1; choice; recover; cast 8; t p2; settle",
            "life 1=37; life 2=37; zone 8=E; zone 9=G2; zone 10=E",
        ),
        (
            "a picked card that left is not cast",
            &[DILUVIAN, CREMATE],
            SPELLS,
            "play 0 pay=1..=7 prio; to_choice; t 8|-|10; play 11 t=8 pay=12 prio; choice; chk can_cast 10=y; chk offer_count=2; cast 10; t p1; settle",
            "life 1=37; zone 8=E; zone 10=E",
        ),
    ]);

    let mut g = setup(
        &[SEPULCHRAL],
        "any; 0H Sepulchral Primordial; 0B Swamp*7; 1G Grizzly Bears; 2G Grizzly Bears; 3G Grizzly Bears; 3G Lightning Bolt; libs Island*8",
    );
    exec(
        &mut g,
        "play 0 pay=1..=7 prio; to_choice; t 8|9|10; req; recover",
    );
    mtg_witness::reject_forged(
        &g,
        |s| s["stack"][0]["targets"][0][0]["player"] = u8::MAX.into(),
        "target",
    );
    exec(
        &mut g,
        "choice; chk offer_count=3; restore; pickc 8,10; settle",
    );
    check(&g, "zone 8=B; ctrl 8=0; zone 9=G2; zone 10=B; ctrl 10=0");
    let entered = |event: &ProposedEvent| matches!(event, ProposedEvent::Move { object, .. } if [CardId(8), CardId(10)].contains(&object.card));
    assert!(
        g.trace().batches().any(|b| b
            .occurrences
            .iter()
            .filter(|r| entered(&r.proposed))
            .count()
            == 2),
        "the kept picks enter together"
    );
}

/// CR 101.4, 402.3, 608.2d: each player picks from their own permanents or hand in turn
/// order. A hand choice is asked even with nothing to pick, and other seats learn only
/// that it was made; the picked cards then move together. A player may leave, or the game
/// be saved, between two answers.
#[test]
fn each_player_picks_their_own_cards() {
    run(
        &[record!("6ff1e793-1569-4887-b6bb-d9855c5e8a26")],
        "0H Curfew; 0B Island; 0B Grizzly Bears*2; 2B Grizzly Bears; 2B Storm Crow; 2B Forest; 3B Grizzly Bears",
        "play 0 pay=1 prio; to_choice; chk choosing 1=0,0,0; chk offer_objs=2,3; pickc 3; to_choice; leaves; restore; chk choosing 1=2,2,1; chk offer_objs=4,5; pickc 5; settle; recover",
        "zone 2=B; zone 3=H0; zone 4=B; zone 5=H2; zone 6=B; zone 7=H3",
    );
    run(
        &[record!("6420e8a0-3ef4-4f95-bb6a-12409eef4d48")],
        "0H Skullcap Snail; 0B Swamp*2; 1H Grizzly Bears; 1H Forest; 1H Island",
        "cast 0; pay 1,2; to_choice; t p1; to_choice; chk reason=1:ResolveCardChoice; chk seen 0,1=0; chk offer_objs=3,4,5; pickc 4; settle; recover; chk seen 0,1=0",
        "zone 3=H1; zone 4=E; zone 5=H1",
    );
    let show = |picked: &str| {
        let mut g = setup(
            &[record!("b83a3ba0-249e-4c39-bbf0-cb005413f7d2")],
            "0H Show and Tell; 0B Island*3; 0H Sol Ring; 1H Grizzly Bears; 1H Forest; 2H Lightning Bolt; 3H Grizzly Bears",
        );
        exec(
            &mut g,
            "play 0 pay=1..=3 prio; to_choice; chk choosing 1=0,0,0",
        );
        let told = g.capture_table_events(|g| {
            exec(g, &format!("{picked}; to_choice; chk choosing 0=1,1,0"))
        });
        let seen = [1, 2, 3].map(|seat| {
            serde_json::to_string(&(g.observe_seat(seat), &told[seat as usize])).unwrap()
        });
        (g, seen)
    };
    // Sol Ring or nothing: the others' views and logs are the same until all have chosen.
    let [(mut g, seen), (_, other)] = ["pickc 4", "pick -"].map(show);
    assert_eq!(seen, other);
    exec(
        &mut g,
        "pickc 6; to_choice; chk choosing 1=2,2,0; chk offer_count=0; pick -; to_choice; chk seen 3,1=0; pick -; settle; recover",
    );
    check(
        &g,
        "zone 4=B; ctrl 4=0; zone 5=H1; zone 6=B; ctrl 6=1; zone 7=H2; zone 8=H3",
    );
}

/// CR 111.2, 302.6, 305.6, 608.2d,h. Resolve the creator and chooser
/// at the instruction, including the controller before exile.
#[test]
fn resolving_creators_and_draws() {
    mtg_witness::run_cases(&[
        (
            "land creatures tap for green only after summoning sickness",
            &[record!("3cc79d36-1a24-4395-8ad1-915a65db8a60")],
            "any; 0H Awaken the Woods; 0B Forest*3; libs Forest*5",
            "play 0 x=1 pay=1,2,3 check; chk can_mana T0=n; to_main 1; to_main 0; mana T0; req",
            "has_type T0=Land; pt T0=1/1; mana 0=G:1",
        ),
        (
            "the caster chooses one opponent on resolution of the alternative price",
            &[record!("adfcdadd-ddda-477b-8e72-0cae2430fb63")],
            "any; 0H Baleful Mastery; 1B Grizzly Bears; 0B Swamp*2; libs Island*4",
            "cast 0; add_cost 0; t 1; pay 2,3; to_choice; recover; pickp 2; settle",
            "hand 1=0; hand 2=1; zone 1=E",
        ),
        (
            "all except the last controller copy the exiled permanent",
            &[record!("1515b0c2-1b55-4cd4-ad81-fb6b1f3e8188")],
            "any; 0H Fractured Identity; 1>2B Grizzly Bears; 0B Island*4; 0B Plains; libs Island*4",
            "play 0 t=1 pay=2..=6 check",
            "zone 1=E; tok 0=1; tok 1=1; tok 2=0; tok 3=1",
        ),
    ]);
}
