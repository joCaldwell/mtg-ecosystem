//! CR 608.2c-d, 701.20a-b: public library prefix reveals.
use super::*;

const GRISLY_SALVAGE: &str = record!("a89ebf63-63c9-42cd-98b4-ec852cd9b0a8");
const COILING_ORACLE: &str = record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f");
const MULCH: &str = record!("12c03a03-36bf-487e-b8be-e55399525da5");
const BOUNTY_OF_SKEMFAR: &str = record!("e4bfe005-7c4e-4178-ae41-a28eb2352ad1");
const GENESIS_HYDRA: &str = record!("4345c359-b9d6-43c8-997f-e00746e6e318");
const HORN_OF_GREED: &str = record!("b8181d53-1954-4f46-8670-8696440208e8");

fn known_prefix(g: &Game, seat: u8) -> Vec<(u32, String)> {
    let mut known: Vec<_> = g
        .observe_seat(seat)
        .view
        .known_library_positions
        .into_iter()
        .map(|p| {
            assert_eq!(p.library_owner, PlayerId(0));
            (p.position, p.oracle_id)
        })
        .collect();
    known.sort();
    known
}

#[test]
fn grisly_salvage_reveals_publicly_and_mills_the_rest() {
    let prefix: Vec<_> = (1..)
        .zip(
            [
                "Grizzly Bears",
                "Island",
                "Lightning Bolt",
                "Forest",
                "Sol Ring",
            ]
            .map(identity),
        )
        .collect();
    let mut waits = vec![];
    for (hidden, take) in [
        ("Lightning Bolt", true),
        ("Plains", true),
        ("Lightning Bolt", false),
    ] {
        let mut g = setup(
            &[GRISLY_SALVAGE],
            &format!(
                "profile=r4-library-witness; empty; 0H Grisly Salvage; 0B Swamp; 0B Forest; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Forest; 0L Sol Ring; 0L {hidden}; 1L Forest"
            ),
        );
        let original = library(&g, 0);
        exec(
            &mut g,
            "cast 0; pay 1,2; choice; chk reason=0:ResolveEntityChoice; chk offer_objs=3,4,6; chk offer_slot 0=0..1; recover",
        );
        for s in 0..2 {
            assert_eq!(known_prefix(&g, s), prefix);
            assert_eq!(g.observe_seat(s).decision.is_some(), s == 0);
        }
        waits.push((g.observe_seat(0), g.observe_seat(1)));
        exec(
            &mut g,
            if take {
                "pickc 3; settle"
            } else {
                "pickc -; settle"
            },
        );
        check(&g, if take { "zone 3=H0" } else { "zone 3=G0" });
        check(
            &g,
            "zone 4=G0; zone 5=G0; zone 6=G0; zone 7=G0; shuffles 0=0",
        );
        assert_eq!(library(&g, 0), original[5..]);
    }
    assert!(waits[0] == waits[1], "card below prefix leaked");
}

#[test]
fn revealed_prefix_table_scenarios() {
    run_cases(&[
        (
            "parley counts the nonland before the draws and the empty library loses afterward",
            &[record!(witness_only "e5e42293-ce01-4872-be2a-a79ff4312992")],
            "any; players=3; empty; 0H Rousing of Souls; 0B Plains*3; 0L Plains; 1L Grizzly Bears",
            "cast 0; pay 1..=3; settle",
            "tok 0=1; zone 4=H0; zone 5=H1; live 2=n",
        ),
        (
            "only the caster sees the top of each library after drawing",
            &[record!(witness_only "575d067a-83a0-49e7-8a74-e3e46a946c8c")],
            "any; empty; 0H Case the Joint; 0B Island*4; 0L Forest*2; 0L Grizzly Bears; 1L Island",
            "cast 0; pay 1..=4; settle",
            "zone 5=H0; zone 6=H0; known 0=0/0:1,1:1; known 1=0/",
        ),
        (
            "the targeted opponent chooses from the public prefix after recovery",
            &[record!(witness_only "78d2a3fd-864c-49f3-b531-c71dc3b35977")],
            "any; empty; 0B Thran Tome; 0B Plains*5; 0L Grizzly Bears; 0L Forest; 0L Plains",
            "act 0; t p1; pay 1..=5; choice; recover; chk reason=1:ResolveObjectChoice; chk offer_objs=6,7,8; pickc 7; settle",
            "zone 7=G0; zone 6=H0; zone 8=H0",
        ),
        (
            "land to battlefield",
            &[COILING_ORACLE],
            "profile=top-card-otherwise; empty; 0H Coiling Oracle; 0B Forest; 0B Island; 0L Plains; 1L Forest",
            "cast 0; pay 1,2; settle",
            "zone 3=B; lib 0=0; lib 1=1",
        ),
        (
            "nonland to hand",
            &[COILING_ORACLE],
            "profile=top-card-otherwise; empty; 0H Coiling Oracle; 0B Forest; 0B Island; 0L Grizzly Bears; 1L Forest",
            "cast 0; pay 1,2; settle",
            "zone 3=H0; lib 0=0; lib 1=1",
        ),
        (
            "empty library skipped",
            &[COILING_ORACLE],
            "profile=top-card-otherwise; empty; 0H Coiling Oracle; 0B Forest; 0B Island; 1L Forest",
            "cast 0; pay 1,2; settle",
            "zone 0=B; zone 1=B; zone 2=B; lib 0=0; lib 1=1",
        ),
        (
            "mulch takes every land without asking",
            &[MULCH],
            "empty; 0H Mulch; 0B Forest*2; 0L Plains; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Forest",
            "cast 0; pay 1,2; settle",
            "zone 3=H0; zone 4=G0; zone 5=H0; zone 6=G0; lib_order 0=7",
        ),
        (
            // CR 608.2c: "the rest" is what neither pick took.
            "a creature card and/or a land card, and the rest goes to the graveyard",
            &[record!("d39c378b-f0a2-400f-af40-a632e24b6d72")],
            "empty; 0H Relentless Pursuit; 0B Forest*3; 0L Grizzly Bears; 0L Forest; 0L Storm Crow; 0L Island; 0L Sol Ring",
            "cast 0; pay 1..=3; choice; chk offer_objs=4,5,6,7; pickc 4; choice; recover; chk offer_objs=5,7; pickc 5; settle",
            "zone 4=H0; zone 5=H0; zone 6=G0; zone 7=G0; lib_order 0=8",
        ),
        (
            "muxus puts every small Goblin onto the battlefield without asking, and the rest on the bottom",
            &[
                record!("07c82cde-f00d-4454-9df4-9286e344c9bb"),
                record!("c18013e4-0b99-44e3-a2b2-027ace68723a"),
                record!("c18ab011-c5e0-4174-b623-d89e4d745ce6"),
            ],
            "empty; 0H Muxus, Goblin Grandee; 0B Mountain*6; 0L Skirk Prospector; 0L Grizzly Bears; 0L Mardu Scout; 0L Storm Crow; 0L Island*2; 0L Forest",
            "cast 0; pay 1..=6; settle",
            "zone 7=B; zone 9=B; lib 0=5",
        ),
        (
            "bounty of skemfar's declined land is among the rest",
            &[BOUNTY_OF_SKEMFAR],
            "empty; 0H Bounty of Skemfar; 0B Forest*3; 0L Plains; 0L Llanowar Elves; 0L Grizzly Bears; 0L Lightning Bolt; 0L Storm Crow; 0L Sol Ring; 0L Island",
            "cast 0; pay 1..=3; choice; chk offer_objs=4; chk offer_slot 0=0..1; pickc -; choice; chk offer_objs=5; pickc 5; settle",
            "zone 5=H0; lib_order 0=10,6,7,9,4,8",
        ),
        (
            "genesis hydra reveals X cards, picks by X and shuffles the rest",
            &[GENESIS_HYDRA, HORN_OF_GREED],
            "empty; 0H Genesis Hydra; 0B Forest*4; 0L Horn of Greed; 0L Grizzly Bears; 0L Storm Crow; 0L Island",
            "cast 0; x 2; pay 1..=4; choice; chk known 0=0/0:1,0:2; chk known 1=0/0:1,0:2; chk known 3=0/0:1,0:2; chk offer_objs=6; chk offer_slot 0=0..1; recover; pickc 6; settle",
            "zone 6=B; ctr 0:+1=2; lib 0=3; shuffles 0=1; known 0=0/; known 1=0/; known 3=0/",
        ),
        (
            "genesis hydra with X = 0 shows nothing and still shuffles",
            &[GENESIS_HYDRA],
            "empty; 0H Genesis Hydra; 0B Forest*2; 0L Forest; 0L Storm Crow",
            "cast 0; x 0; pay 1,2; settle",
            "zone 0=G0; lib 0=2; shuffles 0=1; known 1=0/",
        ),
    ]);
}

const FACT_OR_FICTION: &str = record!("437b2dab-15e0-4b9a-a204-58622d37a3b3");
const STEAM_AUGURY: &str = record!("0aa556a6-66aa-42f1-ba41-0001e10c20a4");

/// CR 800.4g: when the opponent who separates or chooses the piles leaves, the
/// controller chooses another opponent, who is asked instead.
#[test]
fn another_opponent_makes_a_departed_opponents_pile_choice() {
    run_cases(&[
        (
            "the separator leaves, then the next one, and the last opponent is asked without a choice",
            &[FACT_OR_FICTION],
            "empty; 0H Fact or Fiction; 0B Island*4; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Forest; 0L Sol Ring; 1L Plains",
            "cast 0; pay 1..=4; choice; pickp 1; choice; leaves; concede 1; choice; chk reason=0:ResolveEntityChoice; recover; pickp 3; choice; chk reason=3:SeparatePiles; concede 3; choice; chk reason=2:SeparatePiles; recover; pickc 5,9; choice; chk reason=0:ChooseValue; pick 1; settle",
            "zone 5=G0; zone 6=H0; zone 7=H0; zone 8=H0; zone 9=G0",
        ),
        (
            "the pile chooser leaves, and the piles stay as they were separated",
            &[STEAM_AUGURY],
            "empty; 0H Steam Augury; 0B Island*3; 0B Mountain; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Forest; 0L Sol Ring; 1L Plains",
            "cast 0; pay 1..=4; choice; pickc 5,6; choice; pickp 1; choice; leaves; concede 1; choice; chk reason=0:ResolveEntityChoice; pickp 2; choice; chk reason=2:ChooseValue; recover; pick 0; settle",
            "zone 5=H0; zone 6=H0; zone 7=G0; zone 8=G0; zone 9=G0",
        ),
    ]);
}

/// CR 701.20a, 701.20e: a card shown as it moves into a hand is named for the
/// seats that saw it. A pile may be empty, so the other holds every card.
#[test]
fn a_card_shown_as_it_moves_to_a_hand_is_named_for_the_seats_that_saw_it() {
    use VisibleTableEvent::{PileChosen, PilesSeparated};
    for (card, board, script, split, end, named) in [
        (
            FACT_OR_FICTION,
            "empty; 0H Fact or Fiction; 0B Island*4; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Forest; 0L Sol Ring; 1L Plains",
            "cast 0; pay 1..=4; choice; pickp 1; choice; chk reason=1:SeparatePiles; chk known 0=0/0:1,0:2,0:3,0:4,0:5; chk known 1=0/0:1,0:2,0:3,0:4,0:5; chk known 2=0/0:1,0:2,0:3,0:4,0:5; chk known 3=0/0:1,0:2,0:3,0:4,0:5; pickc 5,9; choice; chk reason=0:ChooseValue; recover",
            Some((0, [&[5, 9][..], &[6, 7, 8][..]])),
            "zone 5=G0; zone 6=H0; zone 7=H0; zone 8=H0; zone 9=G0",
            &["Island", "Lightning Bolt", "Forest"][..],
        ),
        (
            STEAM_AUGURY,
            "empty; 0H Steam Augury; 0B Island*3; 0B Mountain; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Forest; 0L Sol Ring; 1L Plains",
            "cast 0; pay 1..=4; choice; chk reason=0:SeparatePiles; pickc 5..=9; choice; pickp 1; choice; chk reason=1:ChooseValue",
            Some((1, [&[5, 6, 7, 8, 9][..], &[][..]])),
            "zone 5=G0; zone 6=G0; zone 7=G0; zone 8=G0; zone 9=G0",
            &[],
        ),
        (
            STOCK_UP,
            "empty; 0H Stock Up; 0B Island*3; 0L Forest*5; 1L Plains",
            "cast 0; pay 1..=3; choice; pickc 5,4; choice; orderc 8,7,6; settle",
            None,
            "zone 4=H0; zone 5=H0; lib 0=3",
            &[],
        ),
    ] {
        let mut g = setup(&[card], board);
        let events = g.capture_table_events(|g| {
            exec(g, script);
            if let Some((seat, groups)) = split {
                let ctx = g.observe_seat(seat).decision_context.unwrap();
                assert_eq!(ctx.prompt, "Choose the pile that goes to hand");
                assert_eq!(ctx.submit.as_deref(), Some("Put in hand"));
                let labels = ctx.candidates;
                let handle = |&id| g.handle_for(PlayerId(seat), g.obj(id)).unwrap();
                let handles = groups.map(|ids| Some(ids.iter().map(handle).collect()));
                assert!(labels.into_iter().map(|l| l.objects).eq(handles));
                exec(g, "pick 1; settle");
            }
        });
        if let Some((seat, groups)) = split {
            let oracle = |id| g.copiable_definition(g.obj(id)).unwrap().oracle_id.clone();
            let piles = groups
                .map(|ids| VisiblePile {
                    count: ids.len() as u32,
                    cards: ids.iter().copied().map(oracle).collect(),
                })
                .to_vec();
            let separated = PilesSeparated {
                player: PlayerId(1 - seat),
                piles,
            };
            let chosen = PileChosen {
                player: PlayerId(seat),
                pile: 1,
            };
            for log in &events {
                let steps = log
                    .iter()
                    .filter(|e| matches!(e, PilesSeparated { .. } | PileChosen { .. }));
                assert!(steps.eq([&separated, &chosen]), "{log:?}");
            }
        }
        check(&g, end);
        // CR 401.4: another seat is told how many went to the bottom, never which.
        let placed = |e: &_| matches!(e, VisibleTableEvent::LibraryPlaced { count: 3, cards, .. } if cards.is_empty());
        assert_eq!(events[1].iter().any(placed), split.is_none());
        let owner = PlayerId(0);
        let seen = events[1].iter().filter_map(|event| match event {
            VisibleTableEvent::Moved {
                from,
                to: to @ (Zone::Hand { .. } | Zone::Library { .. }),
                previous,
                successor,
                oracle_id,
                ..
            } => Some((*from, *to, previous, successor, oracle_id.clone())),
            _ => None,
        });
        let (from, to) = (Zone::Library { owner }, Zone::Hand { owner });
        let row = |n: &&str| (from, to, &None, &None, Some(identity(n)));
        assert!(seen.eq(named.iter().map(row)));
    }
}

/// CR 401.4, 608.2c, 701.20a, 701.20e: another player's cards, shown to
/// everyone or looked at by one player.
#[test]
fn another_players_cards_are_shown_or_looked_at() {
    run_cases(&[
        (
            "goblin guide's defender reveals a land and keeps it",
            &[record!("51d9564b-44fc-4de1-9119-09d7b4089378")],
            "step=BeginCombat; 0B Goblin Guide; 1L Forest; 1L Grizzly Bears; 0L Forest",
            "atk 0->1; settle",
            "zone 1=H1; lib_order 1=2; lib 0=1; known 0=1/; known 3=1/",
        ),
        (
            "balustrade spy finds no land, and every revealed card goes to its owner's graveyard",
            &[record!("39b4a47a-df51-4bd9-9a20-43ac80a5d352")],
            "0H Balustrade Spy; 0B Swamp*4; 1L Grizzly Bears*3; 0L Island",
            "cast 0; pay 1..=4; choice; pickp 1; settle",
            "gy 1=3; lib 1=0; gy 0=0; lib 0=1; live 1=y",
        ),
        (
            "portent's caster orders another library, and its owner knows nothing of it",
            &[record!("e744dbb6-2d56-462a-8d49-d79c73944048")],
            "empty; 0H Portent; 0B Island; 1L Forest; 1L Grizzly Bears; 1L Sol Ring; 1L Plains",
            "play 0 t=p1 pay=1 prio; choice; chk reason=0:OrderLibraryTop; chk private 0=3; leaves; recover; orderc 4,2,3; choice; chk known 0=0/1:1,1:2,1:3; chk known 1=0/; opt n; settle; chk known 1=0/",
            "lib_order 1=4,2,3,5; known 0=0/1:1,1:2,1:3; shuffles 1=0",
        ),
        (
            "a card shown from among cards only its owner saw keeps its place to itself, also while its owner chooses where a commander goes",
            &[
                record!("34f9c2a9-ca7c-4a02-aec5-e8f407d09580"),
                record!("3db1ac09-e35a-4f50-97c4-f65dbc28daef"),
            ],
            "empty; 0H Gift of the Gargantuan; 0B Forest*3; 0L Island; 0L! Selenia, Dark Angel; 0L Sol Ring; 0L Plains",
            "cast 0; pay 1..=3; choice; pickc 5; pickc; choice; chk reason=0:CommanderReturn; chk known 1=0/; flag cmd; choice; orderc 4,6,7; settle",
            "zone 5=C0; known 1=0/",
        ),
        (
            "portent's caster forgets the order with the shuffle",
            &[record!("e744dbb6-2d56-462a-8d49-d79c73944048")],
            "empty; 0H Portent; 0B Island; 1L Forest; 1L Grizzly Bears; 1L Sol Ring; 1L Plains",
            "play 0 t=p1 pay=1 prio; choice; orderc 4,2,3; choice; opt y; settle",
            "lib 1=4; known 0=0/; shuffles 1=1; shuffles 0=0",
        ),
    ]);
}

/// CR 701.9b, 701.20a: nobody, the hand's owner included, sees which card
/// chance picks before it is revealed to everyone; a game saved between the
/// two goes on.
#[test]
fn a_card_picked_at_random_from_a_hand_is_hidden_until_the_reveal() {
    let mut g = setup(
        &[record!("d004b481-a1d5-459d-8282-76baa9d13652")],
        "any; seed=11; step=BeginCombat; 0B Merfolk Spy; 1H Forest; 1H Grizzly Bears; libs Island*2",
    );
    exec(&mut g, "atk 0->1; to CombatDamage");
    let views = |g: &Game| [0, 1, 2, 3].map(|seat| g.observe_seat(seat).view.objects);
    let before = views(&g);
    let shown = g.capture_table_events(|g| {
        crate::pause_at_random_pick(g);
        assert_eq!(views(g), before);
        exec(g, "recover");
    });
    let revealed = |event: &&VisibleTableEvent| matches!(event, VisibleTableEvent::Revealed { .. });
    assert!(!shown.iter().flatten().any(|event| revealed(&event)));
    let shown = g.capture_table_events(|g| exec(g, "settle_stack"));
    for seat in &shown {
        let reveals: Vec<_> = seat.iter().filter(revealed).collect();
        assert!(
            matches!(reveals[..], [VisibleTableEvent::Revealed { player: PlayerId(1), cards, .. }] if cards.len() == 1)
        );
    }
    check(&g, "hand 1=2");
}
