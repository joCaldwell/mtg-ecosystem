//! CR 608.2c-d, 700.3: what the bot answers when a resolving spell or ability asks it something.
use mtg_core::testkit::*;
use mtg_sim::policy::{Policy, PolicyMemory};
use mtg_witness::{exec, record, setup};

/// The bot answers the pending decision, whoever's it is.
fn bot_answers(g: &mut Game, bots: &mut PolicyMemory) {
    let (d, prepared) = (g.req(), g.prepared.clone());
    let seen = g.observe_seat(d.player.0);
    let answer = bots.choose(&prepared.catalog, Policy::Develop, &seen);
    g.reply(&d, answer.unwrap());
}

/// Sets the board up, performs `steps`, and settles the stack: every seat
/// passes at priority, and the bot answers everything else for all of them.
fn bots_settle(cards: &[&str], board: &str, steps: &str, checks: &str) {
    let mut g = setup(cards, board);
    exec(&mut g, steps);
    let mut bots = PolicyMemory::default();
    while !g.state.rules.stack.is_empty() {
        match g.req().reason {
            Reason::Priority => exec(&mut g, "pass"),
            _ => bot_answers(&mut g, &mut bots),
        }
    }
    exec(&mut g, checks);
}

#[test]
fn bots_take_what_is_free_and_split_piles_evenly() {
    let study = &[record!("53236dd7-845a-444c-96d5-f41ed7325d8f")][..];
    let cast = "0H Grizzly Bears; 0B Forest*2; 1B Rhystic Study";
    for (cards, board, steps, checks) in [
        // Their own draw, but not the last card (CR 104.3c).
        (
            study,
            format!("any; {cast}; libs Island*3"),
            "cast 0; pay 1,2",
            "chk hand 1=1; chk hand 0=0",
        ),
        (
            study,
            format!("any; empty; {cast}; 1L Island"),
            "cast 0; pay 1,2",
            "chk hand 1=0",
        ),
        // CR 107.1c: up to three, but not the last card.
        (
            &[record!("8ccb3bca-73da-450d-a9d0-61d3e2bd05a5")],
            "any; empty; 0H Indentured Djinn; 0B Island*3; 0L Island*3; 1L Island*4; 2L Island*2"
                .into(),
            "cast 0; pay 1,2,3",
            "chk hand 0=0; chk hand 1=3; chk hand 2=1; chk hand 3=0",
        ),
        // CR 118.12a: they pay {3} rather than lose their own spell.
        (
            &[record!("c61fe162-2202-4e56-9ba0-393547f9875f")],
            "any; 0H Grizzly Bears; 0B Forest*5; 1H Mana Leak; 1B Island*2".into(),
            "cast 0; pay 1,2; pass; cast 6; t s0; pay 7,8",
            "chk zone 0=B",
        ),
        // Each player's own lands (CR 101.4).
        (
            &[
                record!("fa9677d2-1535-4c57-baa8-c0408e15da47"),
                record!("938b4e2c-88d9-4637-bc00-e228920c9a78"),
            ],
            "any; empty; 0B Veteran Explorer; 0H Murder; 0B Swamp*3; 0L Forest*2; 1L Island*2"
                .into(),
            "cast 1; t 0; pay 2..=4",
            "chk zone 5=B; chk zone 6=B; chk zone 7=B; chk zone 8=B",
        ),
        // CR 601.2c: the target an opponent's ability has them pick.
        (
            &[record!("638eeb16-9e0e-4cc6-b97e-8ff0df81ca58")],
            "any; 0B Cuombajj Witches; 1B Grizzly Bears; libs Forest*4".into(),
            "act 0; t p1; t p2; chk reason=2:Targets",
            "chk life 1=39; chk life 2=40",
        ),
        // The draw is free, the discard it leads to isn't.
        (
            &[record!("49136bdc-bc50-49a2-999a-1ef9c16ea130")],
            "any; 0B Smuggler's Copter; 0B Grizzly Bears; 0H Forest; libs Island*3".into(),
            "act 0; pickc 1; settle; atk 0->1; to_choice; chk priced 0=y",
            "chk hand 0=1; chk gy 0=0",
        ),
        // CR 614.12a: the land is free, but the life it then asks for isn't.
        (
            &[
                record!("2ae71e86-4400-4a30-9077-4d57a43e7395"),
                record!("f1750962-a87c-49f6-b731-02ae971ac6ea"),
            ],
            "any; empty; life 0=2; 0H Risen Reef; 0B Island; 0B Forest*2; 0L Hallowed Fountain; 0L Island*3"
                .into(),
            "cast 0; pay 1,2,3",
            "chk zone 4=B; chk life 0=2",
        ),
        // CR 733.2a: one ability gets fifty yeses a turn, of these sixty.
        (
            &[
                record!("045a9d3d-c20d-427f-a77b-0bffc6f55526"),
                record!("30aa362b-7ab1-486e-9802-1171e0dc2416"),
            ],
            "life 0=60; 0H Storm Herd; 0B Plains*10; 0B Soul's Attendant".into(),
            "cast 0; pay 1..=10",
            "chk life 0=110",
        ),
        // CR 608.2d: "up to one" spares the bot's own creature, not a better one of theirs.
        (
            &[record!("14104a52-c4e8-4755-8196-7fa5c5a35f36")],
            "any; 0H Duneblast; 0B Plains*5; 0B Swamp; 0B Forest; 0B Storm Crow; 1B Grizzly Bears"
                .into(),
            "cast 0; pay 1..=7",
            "chk zone 8=B; chk zone 9=G1",
        ),
        // CR 608.2d: "up to three" asks a number first; all of it, against theirs.
        (
            &[
                record!("36924990-8e3a-434e-bcd1-f03603cb350d"),
                record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba"),
            ],
            "any; 0H Mabel, Bitter Recluse; 0B Swamp; 1B Jace Beleren; libs Island*4".into(),
            "cast 0; pay 1",
            "chk zone 2=G1",
        ),
        (
            &[record!("437b2dab-15e0-4b9a-a204-58622d37a3b3")],
            "any; empty; 0H Fact or Fiction; 0B Island*4; 0L Grizzly Bears; 0L Island*4".into(),
            "cast 0; pay 1..=4",
            "chk hand 0=3; chk gy 0=3",
        ),
    ] {
        bots_settle(cards, &board, steps, checks);
    }
}

#[test]
fn a_bot_does_not_repeat_an_activation_that_changes_nothing() {
    // It untaps itself with its own mana, and the others are asked to pass once.
    let cards = [record!("6b8cf2a0-b045-4d91-9d91-c602d40c6237")];
    let mut g = setup(&cards, "any; empty; 0B Basalt Monolith; libs Island*3");
    let (mut bots, turn, mut asked) = (PolicyMemory::default(), g.turn().number, 0);
    while g.turn().number == turn {
        let d = g.req();
        asked += u32::from(d.player.0 == 1 && !g.state.rules.stack.is_empty());
        bot_answers(&mut g, &mut bots);
    }
    assert_eq!(asked, 1);
}
