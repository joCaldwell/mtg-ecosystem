//! Quantity & counter/token replacements, effect-vs-cost origin, APNAP ordering, concession
//! rebuild, and chosen creature-type mana.
//! CR 111.1, 118.11, 122.6, 306.5b, 614.1a/c/5/6/12/16, 616.1-2, 800.4a.
use mtg_contracts::kir;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const HARDENED_SCALES: &str = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");
const GIRD_FOR_BATTLE: &str = record!("bc72d463-8818-4c19-bd5a-f47841d1adb0");
const BATTLEGROWTH: &str = record!("650bf82e-7f83-470c-bf4a-34281bfe9341");
const VORINCLEX: &str = record!("5a3fdf5a-bff8-4896-b288-3f43f9a72d9b");
const FAITHFUL_WATCHDOG: &str = record!("139fb542-89fd-4b9e-87e6-ec925bcca93a");
const CONTENTIOUS_PLAN: &str = record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c");
const CAVERN_OF_SOULS: &str = record!("89ca686a-7c72-4d8f-9290-e89635624a83");

fn until_choice(g: &mut Game) -> Decision<Rules> {
    let d =
        g.pass_until(|game, d| d.reason != Reason::Priority || game.state.rules.stack.is_empty());
    assert_restorable(g);
    d
}

fn pick_repl(g: &mut Game, d: &Decision<Rules>, card: u32) {
    let offered = replacement_from(d, g.obj(card)).unwrap();
    g.reply(d, d.pick_one(offered).unwrap());
}

#[test]
fn printed_life_and_draw_replacements() {
    const SALVAGE: &str = record!("cdc4048a-73ec-4ec1-a179-2b36c397bf1a");
    const DARKBLAST: &str = record!("64446130-46d0-4129-a718-ed6a04218100");
    const ANGEL: &str = record!("635fe908-6f58-4c9e-ac55-0775a7c6f278");
    const BOON: &str = record!("b86d3142-568a-4eea-b1ae-5fcfc1453533");
    const VORTEX: &str = record!("7652f328-e142-494b-a869-772ced10c26a");
    const THOUGHT: &str = record!("692a6833-3014-42f6-b1ad-333bb3292c65");
    const INSIGHT: &str = record!("1c9e1f75-73f0-4846-b53f-458a0984b1bb");
    for (first, expected) in [(1, "life 0=25; pt 1=4/4"), (2, "life 0=24; pt 1=2/2")] {
        let mut g = setup(
            &[ANGEL, BOON],
            "life 0=21; 0B Pristine Talisman; 0B Angel of Vitality; 0B Boon Reflection",
        );
        exec(&mut g, "mana 0; req; chk reason=0:Replacement; restore");
        let d = g.req();
        pick_repl(&mut g, &d, first);
        exec(&mut g, "req");
        check(&g, expected);
    }
    // CR 616.1, 701.12g: asked once the exchange is under way, the order
    // still leaves one exchange, of the values from before it.
    let mut g = setup(
        &[ANGEL, BOON, super::characteristic_pt::REDEMPTION],
        "life 0=4; 0B Tree of Redemption; 0B Angel of Vitality; 0B Boon Reflection",
    );
    exec(&mut g, "act 0");
    let d = until_choice(&mut g);
    pick_repl(&mut g, &d, 1);
    exec(&mut g, "settle");
    check(&g, "life 0=24; pt 0=0/4");
    mtg_witness::run_cases(&[
        (
            "CR 121.6b, 702.52: a doubled draw can dredge what its first child milled",
            &[THOUGHT, SALVAGE, DARKBLAST],
            "step=Upkeep; empty; 0B Thought Reflection; 0G Dakmor Salvage; 0L Darkblast; 0L Island*4",
            "choice; pickc 0; req; recover; pickc 1; req; recover; pickc 2; settle",
            "zone 1=H0; zone 2=H0; hand 0=2; lib 0=0",
        ),
        (
            "CR 616.1: dredge first leaves no draw for Thought Reflection",
            &[THOUGHT, DARKBLAST],
            "step=Upkeep; empty; 0B Thought Reflection; 0G Darkblast; 0L Island*3",
            "choice; recover; pickc 1; settle",
            "zone 1=H0; hand 0=1; lib 0=0",
        ),
        (
            "another player's replacement eliminates the gain",
            &[VORTEX, ANGEL],
            "1B Sulfuric Vortex; 0B Pristine Talisman; 0B Angel of Vitality",
            "mana 1; req",
            "life 0=40; mana 0=C:1",
        ),
        (
            "Insight checks each child of the turn draw, then the later draw",
            &[THOUGHT, INSIGHT],
            "step=Upkeep; 0B Thought Reflection; 0B Teferi's Ageless Insight; 0B Grizzly Bears; 0H Pressure Point; 0B Plains*2; libs Island*9",
            "to Draw; chk hand 0=4; play 3 t=2 pay=4,5",
            "hand 0=7; lib 0=2",
        ),
    ]);
    // CR 702.52a: the offer says it is their draw and what a dredge does.
    let mut g = setup(
        &[DARKBLAST],
        "step=Upkeep; empty; 0G Darkblast; 0L Island*3",
    );
    exec(&mut g, "choice; chk prompt 0=Draw, or dredge?");
    let offered = g.observe_seat(0).decision_context.unwrap().candidates;
    assert_eq!(
        offered.iter().map(|row| &row.text).collect::<Vec<_>>(),
        ["Darkblast: mill 3, return it to hand", "Draw a card"]
    );
}

/// CR 614.6, 614.10, 121.6: what an instruction-bearing replacement does
/// instead of a move, a draw or a gain of life, and when it may be declined.
#[test]
fn replacements_that_do_something_else_instead() {
    const FOUNTAIN: &str = record!("abfa5753-8c02-4e2f-8f98-b0636907293a");
    const STUDY: &str = record!("53236dd7-845a-444c-96d5-f41ed7325d8f");
    const SPITE: &str = record!("7d69be1e-701a-4bcb-a83e-38b4174f7828");
    const KALITAS: &str = record!("e1cfd1cb-44a5-429f-a5c1-e6d29bad1c71");
    const ECLIPSE: &str = record!("5beb8d6e-d3c1-46a5-8516-d6bf66413cff");
    const STRIDER: &str = record!("3adbd963-e85d-4569-963a-4472594f06f9");
    const LEYLINE: &str = record!("f4e32fc1-1b8d-441e-8e76-71f19f98e925");
    const COLOSSUS: &str = record!("1b09d0cf-403c-4a15-aeee-602a1bdaf0c1");
    const THIEF: &str = record!("f8dab16e-1d50-443e-9431-8b6f1cf61c9c");
    const MANIAC: &str = record!("aa286dd5-aa19-446d-9003-684d81eb57ca");
    const REMEDY: &str = record!("51b114cd-c174-4d74-a854-07c68b41fc9d");
    const FAMILIAR: &str = record!("fbfa8b3f-58a7-44ca-8c22-6747b56fdcb9");
    const SWORDS: &str = record!("b1544f21-7e98-461b-aed5-e748b0168c52");
    const SKEINS: &str = record!("6d42dff5-97ec-4768-b112-84a3584d0b87");
    const TOMORROW: &str = record!("51d517c9-2812-44ce-ab4d-e5422b5ecf6c");
    const SIGN: &str = record!("c6207f6a-a624-4754-88f5-dbe700c841ff");
    const SCOUR: &str = record!("83101ba8-a569-4827-8c53-9ca0dfcd59a7");
    const CANTOR: &str = record!("24472823-d33c-4d96-add1-233116f6f4f7");
    const REST: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
    const GHOUL: &str = record!("67d55b4f-944e-4376-93ed-1a240bca1eae");
    const NECROMANCER: &str = record!("d1a6aa5f-2ad6-4bc7-82f0-4262f66af730");
    const TAKER: &str = record!("c5c2d209-e3ef-4b0d-85f5-e7402dcf09eb");
    const ALTAR: &str = record!("8d02b297-97c4-4379-9862-0a462400f66f");
    const HEART: &str = record!("21d700e8-0255-418e-96a0-6fe05b3f836d");
    const FLING: &str = record!("24227761-b50e-4b9e-93a2-e82d053b3e3d");
    const WAND: &str = record!("3d175a59-c1b4-43b8-8a1f-f7cbcefe130e");
    mtg_witness::run_cases(&[
        (
            "Kalitas exiles an opponent's creature and makes a Zombie; yours dies",
            &[KALITAS],
            "any; 0B Kalitas, Traitor of Ghet; 1B Grizzly Bears; 0B Grizzly Bears; 0H Murder*2; 0B Swamp*6; libs Island*6",
            "play 3 t=1 pay=5,6,7; settle; chk zone 1=E; chk tok 0:Zombie Token=1; play 4 t=2 pay=8,9,10; settle",
            "zone 2=G0; tok 0:Zombie Token=1; tok 1=0",
        ),
        (
            "two Leylines exile only what goes to an opponent's graveyard, and ask nothing",
            &[LEYLINE],
            "any; 0B Leyline of the Void*2; 1B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Island*6",
            "play 3 t=2 pay=4,5,6; settle",
            "zone 2=E; zone 3=G0",
        ),
        (
            "a milled Colossus is shuffled into its owner's library",
            &[COLOSSUS, SCOUR],
            "any; empty; 0H Thought Scour; 0B Island; 0L Darksteel Colossus; 0L Grizzly Bears; 0L Island*3",
            "play 0 t=p0 pay=1; settle",
            "lib 0=3; zone 3=G0; shuffles 0=1",
        ),
        (
            "a gain is replaced by losing that much",
            &[REMEDY, SWORDS],
            "any; 0B Tainted Remedy; 1B Grizzly Bears; 0H Swords to Plowshares; 0B Plains; libs Island*6",
            "play 2 t=1 pay=3; settle",
            "zone 1=E; life 1=38; life 0=40",
        ),
        (
            "a mana cost whose replacement did something else is not undone",
            &[KALITAS, CANTOR],
            "any; 0B Wild Cantor; 0H Murder; 1B Grizzly Bears; 1B Kalitas, Traitor of Ghet; 0B Swamp; libs Island*4",
            "cast 1; t 2; mana 0; req; recover; col B; req; recover; pay -; settle",
            "zone 0=E; zone 1=H0; mana 0=B:1; tok 1:Zombie Token=1",
        ),
        (
            "an ability's mana source and its own sacrifice each ask which replacement applies",
            &[KALITAS, REST, GHOUL, CANTOR],
            "any; 0B Silversmote Ghoul; 0B Wild Cantor; 0B Swamp; 1B Kalitas, Traitor of Ghet; 1B Rest in Peace; libs Island*4",
            "act 0; mana 1; req; chk reason=0:Replacement; restore; recover; pick 0; col B; mana 2; pay -; req; chk reason=0:Replacement; restore; recover; pick 0; settle",
            "zone 0=E; zone 1=E; hand 0=1",
        ),
        (
            "a payer who leaves is asked no more, and the ability leaves too",
            &[KALITAS, REST, GHOUL, CANTOR],
            "any; 0B Silversmote Ghoul; 0B Wild Cantor; 1B Kalitas, Traitor of Ghet; 1B Rest in Peace; libs Island*4",
            "act 0; mana 1; req; chk reason=0:Replacement; concede 0; req; recover",
            "live 0=n; stack=0; tok 1=0",
        ),
        (
            "a cost whose permanent leaves with its owner takes the activation back",
            &[NECROMANCER, KALITAS, REST],
            "any; 1>0B Apprentice Necromancer; 0B Swamp; 0G Grizzly Bears; 2B Kalitas, Traitor of Ghet; 2B Rest in Peace; libs Island*4",
            "act 0; t 2; mana 1; pay -; req; chk reason=0:Replacement; concede 1; req; recover; settle",
            "stack=0; tap 1=n; zone 2=G0; tok 2=0",
        ),
        (
            "a creature tapped for convoke leaves with its owner as a sacrifice asks, and the payment starts over",
            &[FLING, WAND, KALITAS, REST],
            "any; 0H Fling; 2>0B Grizzly Bears; 0B Wand of the Worldsoul; 0B Mountain; 0B Grizzly Bears; 1B Kalitas, Traitor of Ghet; 1B Rest in Peace; libs Island*4",
            "act 2; settle; cast 0; t p1; reserve 1; mana 3; finish; pickc 4; req; chk reason=0:Replacement; concede 2; recover; reserve 4; finish; pickc 4; pick 0; settle",
            "zone 0=E; zone 4=E; life 1=38",
        ),
        (
            "a question in a payment stays, with the answers given, when a player it doesn't concern leaves",
            &[SPITE, KALITAS, REST],
            "any; 0H Kaervek's Spite; 0B Swamp*3; 0B Grizzly Bears*2; 1B Kalitas, Traitor of Ghet; 1B Rest in Peace",
            "cast 0; t p1; pay 1..=3; pick 0; req; pick 0; req; chk reason=0:Replacement; leaves; concede 3; recover; pick 0; settle",
            "zone 4=E; zone 5=E; life 1=35",
        ),
        (
            "a permanent sacrificed with others leaves with its owner while another asks, and the cost is paid without it",
            &[SPITE, KALITAS, REST],
            "any; 0H Kaervek's Spite; 0B Swamp*3; 0B Grizzly Bears; 2>0B Grizzly Bears; 0H Forest; 1B Kalitas, Traitor of Ghet; 1B Rest in Peace",
            "cast 0; t p1; pay 1..=3; pick 0; req; chk reason=0:Replacement; leaves; concede 2; recover; pick 0; settle",
            "zone 4=E; zone 6=E; life 1=35",
        ),
        (
            "a payment an effect asks for ends unpaid when the payer leaves while its mana source asks",
            &[STUDY, CANTOR, KALITAS, REST],
            "any; 1B Rhystic Study; 0B Wild Cantor; 0B Forest*2; 0H Grizzly Bears; 1B Kalitas, Traitor of Ghet; 3B Rest in Peace; libs Swamp*8",
            "cast 4; pay 2,3; choice; opt y; mana 1; req; chk reason=0:Replacement; leaves; concede 0; req; recover; opt y; settle",
            "live 0=n; stack=0; hand 1=1",
        ),
        (
            "an order that no answer lets the player finish isn't offered",
            &[FOUNTAIN, REST, COLOSSUS],
            "any; 0H Blood Fountain; 0H Darksteel Colossus; 0B Swamp*2; 1B Rest in Peace; libs Island*4",
            "cast 0; pay 2; settle; act T0; pay 3; pickc 1; chk offer_count=3; pick 2; req; chk reason=0:Replacement; recover; pick 0; settle",
            "zone T0=gone; hand 0=1; stack=0",
        ),
        (
            "what a cost was paid with stays recorded when a player leaves, whoever the effect that exiled it spoke of",
            &[FLING, ALTAR, LEYLINE],
            "any; 0H Fling; 0B Mountain; 0B Phyrexian Altar; 2>0B Grizzly Bears*2; 1B Leyline of the Void; libs Swamp*8",
            "cast 0; t p1; mana 2; pickc 3; req; col R; leaves; mana 1; pay -; pickc 4; req; leaves; concede 2; recover; settle",
            "zone 0=E; stack=0; life 1=38",
        ),
        (
            "and when the payer leaves, whose creature an effect of the turn exiled",
            &[ECLIPSE, STRIDER],
            "any; 0H Malicious Eclipse; 0B Swamp*3; 1B Woe Strider; 1B Colossal Dreadmaw*2; 1B Glorious Anthem; libs Island*10",
            "play 0 pay=1..=3; pass; act 4; pickc 5; req; chk zone 5=E; choice; leaves; concede 1; req; recover; settle",
            "live 1=n; stack=0",
        ),
        (
            "a permanent returned during a payment still enters when the payer leaves",
            &[TAKER, ALTAR, HEART],
            "any; 0H Hostage Taker; 0B Island*3; 0B Swamp; 0B Phyrexian Altar; 1B Coldsteel Heart; 1B Grizzly Bears; 0H Grizzly Bears; 0B Forest*2; libs Island*4",
            "cast 0; pay 1..=4; choice; t 6; settle; cast 8; mana 5; pickc 0; req; concede 0; req; recover; col G; settle",
            "live 0=n; stack=0; zone 6=B; tap 6=y",
        ),
        (
            "each replaced draw looks at three cards and puts one into the hand",
            &[TOMORROW, SIGN],
            "any; empty; 0B Tomorrow, Azami's Familiar; 0H Sign in Blood; 0B Swamp*2; 0L Grizzly Bears; 0L Island*2; 0L Plains*2; 0L Mountain",
            "play 1 t=p0 pay=2,3 prio; choice; pickc 4; choice; orderc 5,6; choice; pickc 9; choice; orderc 7,8; settle",
            "zone 4=H0; zone 9=H0; hand 0=2; lib 0=4; life 0=38",
        ),
    ]);

    // CR 121.6b: each draw of an instruction is replaced on its own, and what
    // replaces one finishes before the next. The Familiar is asked inside the
    // Thief's draws too, and the Thief leaves its controller's own draws alone.
    let mut g = setup(
        &[THIEF, FAMILIAR, SKEINS],
        "any; 0B Notion Thief; 0B Obstinate Familiar; 0H Vision Skeins; 0B Island*2; libs Island*9",
    );
    exec(&mut g, "play 2 pay=3,4 prio");
    for index in 0..8 {
        let d = until_choice(&mut g);
        assert!(
            matches!(d.reason, Reason::Replacement { .. }),
            "{index}: {d:?}"
        );
        let answer = if index % 2 == 0 {
            replacement_from(&d, g.obj(1)).unwrap().clone()
        } else {
            Candidate::Flag {
                flag: Flag::Decline,
            }
        };
        g.reply(&d, d.pick_one(&answer).unwrap());
    }
    assert_eq!(until_choice(&mut g).reason, Reason::Priority);
    check(
        &g,
        "hand 0=4; hand 1=0; hand 2=0; hand 3=0; lib 0=5; lib 1=9",
    );

    // CR 121.6a, 104.2b: the second draw finds the library empty and wins.
    let mut g = setup(
        &[MANIAC, SIGN],
        "any; empty; 0B Laboratory Maniac; 0H Sign in Blood; 0B Swamp*2; 0L Island",
    );
    exec(&mut g, "play 1 t=p0 pay=2,3 prio");
    // CR 104.3a: not for a player who conceded as the spell began to resolve.
    let mut conceded = g.fork();
    exec(
        &mut conceded,
        "pass 4; concede 0; req; chk live 0=n; chk live 1=y",
    );
    exec(&mut g, "settle_stack");
    let winner = PlayerId(0);
    assert_eq!(Driver::settle(&mut g, 1), Advance::Finished { winner });
    check(&g, "hand 0=1");
}

/// CR 119.3, 122.6, 122.6a, 606.4, 614.1a, 701.17a: how much life a player
/// loses, how many cards they mill, and who puts how many counters on what.
#[test]
fn printed_life_loss_mill_and_counter_replacements() {
    const BLOODLETTER: &str = record!("469956a2-7cd4-4695-b8f4-c841526f160d");
    const BRUVAC: &str = record!("274b999f-f193-48fd-9a4a-0fdaf535e6c3");
    const CONSTRICTOR: &str = record!("c9404d7d-a026-4082-9fcb-1ab571a136b5");
    const SIGN: &str = record!("c6207f6a-a624-4754-88f5-dbe700c841ff");
    const SCOUR: &str = record!("83101ba8-a569-4827-8c53-9ca0dfcd59a7");
    const ELF: &str = record!("9d95d173-5c7f-4e0c-bcdc-9b90fcd7339b");
    const WHALE: &str = record!("53b2c8f2-db9a-4ab0-a4e8-17385b2fa3bd");
    mtg_witness::run_cases(&[
        (
            "an opponent loses twice as much on your turn, to a spell or to damage",
            &[BLOODLETTER, SIGN],
            "any; unstarted; 0B Bloodletter of Aclazotz; 0H Sign in Blood*2; 0B Swamp*4; libs Island*9",
            "play 1 t=p1 pay=3,4; settle; chk life 1=36; play 2 t=p0 pay=5,6; settle; chk life 0=38; atk 0->1; to Main2",
            "life 1=32",
        ),
        (
            "an opponent mills twice as many, you mill as many",
            &[BRUVAC, SCOUR],
            "any; 0B Bruvac the Grandiloquent; 0H Thought Scour*2; 0B Island*2; libs Island*9",
            "play 1 t=p1 pay=3; settle; chk gy 1=4; play 2 t=p0 pay=4; settle",
            "gy 0=4; lib 1=5; lib 0=5",
        ),
        (
            "one more counter on your creature and on you, whoever puts it there",
            &[CONSTRICTOR, BATTLEGROWTH, WHALE],
            "any; 0B Winding Constrictor; 1H Battlegrowth*2; 1B Forest*2; 1B Grizzly Bears; 0H Aethertide Whale; 0B Island*6",
            "play 6 pay=7..=12; settle_stack; chk energy 0=7; pass; play 1 t=0 pay=3 prio; settle; to_turn 1; play 2 t=5 pay=4; settle",
            "ctr 0:+1=2; ctr 5:+1=1",
        ),
        (
            "poison from infect is one more too",
            &[CONSTRICTOR, ELF],
            "any; unstarted; 1B Winding Constrictor; 0B Glistener Elf; libs Forest*3",
            "atk 1->1; blk -; to Main2",
            "poison 1=2; life 1=40",
        ),
        (
            "you put twice as many, an opponent half as many",
            &[VORINCLEX, BATTLEGROWTH],
            "any; 0B Vorinclex, Monstrous Raider; 0H Battlegrowth; 0B Forest; 1H Battlegrowth; 1B Forest; 1B Grizzly Bears; libs Island*6",
            "play 1 t=5 pay=2; settle; to_turn 1; play 3 t=5 pay=4; settle",
            "ctr 5:+1=2",
        ),
        (
            "loyalty you enter with and loyalty you pay are both doubled",
            &[VORINCLEX, super::planeswalker::JACE],
            "any; 0B Vorinclex, Monstrous Raider; 0H Jace Beleren; 0B Island*3; libs Island*8",
            "play 1 pay=2,3,4; settle; chk ctr 1:loyalty=6; act 1.0; req; chk ctr 1:loyalty=10; settle",
            "ctr 1:loyalty=10",
        ),
    ]);
}

#[test]
fn counter_replacements_ordering_origin_apnap_and_concession() {
    // Hardened Scales + Doubling Season: affected controller orders them ((1+1)*2=4 vs (1*2)+1=3).
    for (scales_first, want) in [(true, 4), (false, 3)] {
        let mut g = setup(
            &[BATTLEGROWTH, HARDENED_SCALES, DOUBLING_SEASON],
            "any; seed=12; 0H Battlegrowth; 0B Forest; 0B Grizzly Bears; 0B Hardened Scales; 0B Doubling Season; libs Island*6",
        );
        exec(&mut g, "play 0 t=2 pay=1 prio");
        let d = until_choice(&mut g);
        pick_repl(&mut g, &d, if scales_first { 3 } else { 4 });
        assert_eq!(until_choice(&mut g).reason, Reason::Priority);
        check(&g, &format!("ctr 2:+1={want}"));
    }

    // Faithful Watchdog entry counters: (3+1)*2 = 8.
    let mut g = setup(
        &[FAITHFUL_WATCHDOG, HARDENED_SCALES, DOUBLING_SEASON],
        "any; 0H Faithful Watchdog; 0B Forest; 0B Plains; 0B Hardened Scales; 0B Doubling Season; libs Island*6",
    );
    exec(&mut g, "play 0 pay=1,2 prio");
    let d = until_choice(&mut g);
    pick_repl(&mut g, &d, 3);
    assert_eq!(until_choice(&mut g).reason, Reason::Priority);
    check(&g, "ctr 0:+1=8");

    // Jace + Doubling Season: entry doubles (6), +2 loyalty cost does NOT double (8), proliferate doubles (10).
    let mut g = setup(
        &[super::planeswalker::JACE, DOUBLING_SEASON, CONTENTIOUS_PLAN],
        "any; 0H Jace Beleren; 0H Contentious Plan; 0B Island*5; 0B Doubling Season; libs Island*8",
    );
    exec(
        &mut g,
        "play 0 pay=2,3,4 check; chk ctr 0:loyalty=6; act 0.0; req; chk ctr 0:loyalty=8; settle; play 1 pay=5,6 prio",
    );
    let jace = g.obj(0);
    crate::proliferate(&mut g, 0, &[(jace, true)], None);
    exec(&mut g, "settle; chk ctr 0:loyalty=10");

    // CR 614.5, 616.1f, 616.2: "enters with an additional counter" is one more
    // effect to order, and gives a doubler its first counter to double.
    let watchdog = "any; 0H Faithful Watchdog; 0B Forest; 0B Plains; 0B Grumgully, the Generous; 0B Doubling Season; libs Island*6";
    let ordered = [3, 4].map(|first| {
        format!(
            "play 0 pay=1,2 prio; choice; chk reason=0:Replacement; restore; pickc {first}; settle"
        )
    });
    let cards = &[
        super::counted_amounts::GRUMGULLY,
        FAITHFUL_WATCHDOG,
        DOUBLING_SEASON,
    ];
    mtg_witness::run_cases(&[
        (
            "a creature with no counters gets one, then it is doubled",
            cards,
            "any; 0H Grizzly Bears; 0B Forest*2; 0B Grumgully, the Generous; 0B Doubling Season; libs Island*6",
            "play 0 pay=1,2 check",
            "ctr 0:+1=2",
        ),
        (
            "add, then double",
            cards,
            watchdog,
            &ordered[0],
            "ctr 0:+1=8",
        ),
        (
            "double, then add",
            cards,
            watchdog,
            &ordered[1],
            "ctr 0:+1=7",
        ),
        (
            "an opponent's halving gives two in either order, so nothing is asked",
            &[
                super::counted_amounts::GRUMGULLY,
                FAITHFUL_WATCHDOG,
                VORINCLEX,
            ],
            "any; 0H Faithful Watchdog; 0B Forest; 0B Plains; 0B Grumgully, the Generous; 1B Vorinclex, Monstrous Raider; libs Island*6",
            "play 0 pay=1,2 check",
            "ctr 0:+1=2",
        ),
    ]);

    // Gird for Battle: APNAP replacement ordering + concession mid-replacement rebuilds suspended order.
    let mut g = setup(
        &[GIRD_FOR_BATTLE, HARDENED_SCALES, DOUBLING_SEASON],
        "any; 0H Gird for Battle; 0B Plains; 0B Grizzly Bears; 2B Grizzly Bears; 2B Hardened Scales; 2B Doubling Season; 0B Hardened Scales; 0B Doubling Season; libs Island*6",
    );
    exec(&mut g, "cast 0; t 3,2; pay 1");
    let d1 = until_choice(&mut g);
    assert_eq!(d1.player, PlayerId(0));
    pick_repl(&mut g, &d1, 6);
    let d2 = until_choice(&mut g);
    assert_eq!(d2.player, PlayerId(2));
    exec(&mut g, "concede 2; recover");
    assert_eq!(until_choice(&mut g).reason, Reason::Priority);
    check(&g, "live 2=n; ctr 2:+1=4");
}

#[test]
fn chosen_creature_type_mana_can_only_pay_the_linked_purchase() {
    let elf = kir::CreatureType::from_name("Elf").unwrap();
    for (spell, ok) in [("Llanowar Elves", true), ("Grizzly Bears", false)] {
        let mut g = setup(
            &[CAVERN_OF_SOULS],
            &format!("any; 0H Cavern of Souls; 0H {spell}; libs Island*6"),
        );
        exec(&mut g, "land 0");
        let d = g.req();
        g.reply(
            &d,
            d.pick_one(&Candidate::CreatureType { kind: elf }).unwrap(),
        );
        g.req();
        exec(&mut g, "cast 1; mana 0");
        let d = g.req();
        let ab = Candidate::ManaAbility {
            ability: ManaAbilityIdentity::Printed { index: 1 },
        };
        g.reply(&d, d.pick_one(&ab).unwrap());
        exec(&mut g, "col G");
        let Shape::Pay { pool, .. } = &g.req().shape else {
            panic!()
        };
        assert_eq!(pool.has_rules(), ok);
        exec(&mut g, "finish_undo");
        g.req();
        if ok {
            assert!(
                g.state
                    .rules
                    .stack
                    .last()
                    .unwrap()
                    .cast
                    .as_ref()
                    .unwrap()
                    .mana_uncounterable
            );
        } else {
            check(&g, "stack=0");
        }
    }
}
