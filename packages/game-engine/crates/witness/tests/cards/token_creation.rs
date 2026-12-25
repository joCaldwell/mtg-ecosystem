//! Counted/specified token creation, replacements, tapped/attacking, ninjutsu, and quoted token statics.
//! CR 111.1-4, 508.4, 603.6a, 608.2h, 614.1a/6, 616.1, 702.49a.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, run_cases, setup};

mod copies;
mod predefined;

const STRIDEHANGAR_AUTOMATON: &str = record!("9070c98b-fd01-4eeb-a4ec-fc464946c7c0");
const RAPACIOUS_DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const KRENKO_MOB_BOSS: &str = record!("68418069-f615-40ef-ae0d-764192acae00");
const GOBLIN_PIKER: &str = record!("50608184-90d3-43d2-a221-deb186c78323");
const SECURE_THE_WASTES: &str = record!("b2347910-d6c6-4681-8316-7ef27056485c");
const OVERSEER_OF_THE_DAMNED: &str = record!("c1f085ce-5b52-45b3-aef0-f77f36b3da36");
const HERO_OF_BLADEHOLD: &str = record!("454a8902-8120-4373-96ee-bbf352b04e8d");
const BEASTMASTER_ASCENSION: &str = record!("11b5308d-5bc0-4782-875f-a28be36e665d");
const BEARS: &str = record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0");
const NINJA_OF_THE_DEEP_HOURS: &str = record!("1f3c2b00-0000-4ae1-9650-9553accac52e");
const URZA: &str = record!("9deced63-80d0-419e-a5ac-71b06ba1459e");
const VERNAL_SOVEREIGN: &str = record!("bf30b8ae-0125-4a00-bae8-ac1aa7703a08");

/// CR 111.4, 603.6a, 614.5: both recipes double and the four same-named entrants trigger Swarmkeeper once.
#[test]
fn simultaneous_token_recipes() {
    run(
        &[
            record!("d1a60f44-7696-49ee-91fb-cab5b3102962"), // Wurmcoil Engine
            record!("84dc94b2-95fb-4d53-aaa2-191cb645639f"), // Parallel Lives
            record!("61f09fcc-11cd-4999-a43a-54488b19861d"), // Cloakwood Swarmkeeper
        ],
        "any; 0B Wurmcoil Engine; 0B Parallel Lives; 0B Cloakwood Swarmkeeper; 0H Murder; 0B Swamp*3",
        "play 3 t=0 pay=4,5,6 prio; pass 8; chk triggers=1; restore; settle",
        "tok 0:Phyrexian Wurm Token=4; kw T0=deathtouch; kw T1=deathtouch; kw T2=lifelink; kw T3=lifelink; pt T0=3/3; pt T2=3/3; ctr 2:+1=1",
    );
}

/// CR 603.7c, 614.6: a later sacrifice or exile takes the tokens that were made, changed or added.
#[test]
fn a_later_instruction_takes_the_tokens_replacements_made() {
    run_cases(&[
        (
            "changed to another token",
            &[
                record!("ae74efc6-4649-4783-a3a5-7a34d4667f64"), // Daring Piracy
                record!("5917216f-5b42-41fa-8976-401bdbeb782e"), // Divine Visitation
            ],
            "0B Daring Piracy; 0B Divine Visitation; libs Forest*6",
            "to BeginCombat; settle; chk tok 0:Angel Token=1; recover; to End; settle_stack",
            "tok 0=0",
        ),
        (
            "another kind added, gaining haste first",
            &[
                record!("f6e72f4e-d6e0-4537-93c1-7045385c8401"), // Salt Road Skirmish
                record!("f15b3b76-d38a-48db-bb44-3296183c8641"), // Chatterfang, Squirrel General
            ],
            "0H Salt Road Skirmish; 0B Swamp*4; 0B Chatterfang, Squirrel General; 1B Grizzly Bears; libs Forest*6",
            "play 0 t=6 pay=1..=4; settle; chk tok 0:Squirrel Token=2; chk tok 0=4; chk has_kw T3=haste; recover; to End; settle_stack",
            "tok 0=0; zone 5=B",
        ),
    ]);
}

/// The card whose printings show seat 0's first token called `name`.
#[track_caller]
pub(super) fn check_creator(g: &Game, name: &str, creator: u32) {
    let want = Some(&g.state.rules.cards[&CardId(creator)].oracle_id);
    let tok = g.tokens(0, Some(name))[0];
    let h = g.handle_for(PlayerId(1), tok).unwrap();
    let mut rows = g.observe_seat(1).view.objects.into_iter();
    let row = rows.find(|r| r.handle == h).unwrap();
    assert_eq!(row.token.unwrap().creator_oracle_id.as_ref(), want);
}

/// CR 614.1a, 614.6, 616.1: an added token row is replaced and doubled like any other and records creator_oracle_id.
#[test]
fn token_rows_added_and_replaced() {
    let g = run(
        &[
            RAPACIOUS_DRAGON,
            STRIDEHANGAR_AUTOMATON,
            record!("5917216f-5b42-41fa-8976-401bdbeb782e"), // Divine Visitation
            record!("84dc94b2-95fb-4d53-aaa2-191cb645639f"), // Parallel Lives
        ],
        "any; 0H Rapacious Dragon; 0B Mountain*5; 0B Stridehangar Automaton; 0B Divine Visitation; 0B Parallel Lives",
        "play 0 pay=1,2,3,4,5 prio; choice; pickc 6; settle",
        "tok 0:Treasure Token=4; tok 0:Angel Token=2; tok 0:Thopter Token=0",
    );
    check_creator(&g, "Angel Token", 7);
    check_creator(&g, "Treasure Token", 0);

    // CR 111.1, 113.10a: a granted ability's token names the card that grants it.
    let g = run(
        &[record!("ab42398c-f0a1-4b94-ac5f-b8768e1b4e05")], // Presence of Gond
        "any; 0H Presence of Gond; 0B Grizzly Bears; 0B Forest*3; libs Forest*6",
        "play 0 t=1 pay=2,3,4 check; act_grant 1; settle; recover",
        "tok 0:Elf Warrior Token=1",
    );
    check_creator(&g, "Elf Warrior Token", 0);

    // CR 614.5, 616.1f: each token becomes one of each kind, and a second
    // Manufactor replaces what the first made. Equal rules need no order.
    for (copies, each) in [(1, 2), (2, 6)] {
        run(
            &[
                RAPACIOUS_DRAGON,
                record!("f36d1d8b-8303-44a9-ab56-531931641ea2"), // Academy Manufactor
            ],
            &format!("any; 0H Rapacious Dragon; 0B Mountain*5; 0B Academy Manufactor*{copies}"),
            "play 0 pay=1,2,3,4,5 check",
            &format!(
                "tok 0:Clue Token={each}; tok 0:Food Token={each}; tok 0:Treasure Token={each}"
            ),
        );
    }
}

#[test]
fn token_creation_treasures_counts_tapped_and_x() {
    let mut g = setup(
        &[RAPACIOUS_DRAGON],
        "any; 0H Rapacious Dragon; 0H Lightning Bolt; 0B Mountain*5; 1B Grizzly Bears; libs Island*6",
    );
    exec(&mut g, "play 0 pay=2,3,4,5,6 check");
    let tr = g.tokens(0, Some("Treasure Token"));
    assert_eq!(tr.len(), 2);
    exec(
        &mut g,
        &format!(
            "cast 1; t 7; mana {}; col R; finish_undo; settle",
            tr[0].card.0
        ),
    );
    check(&g, "tok 0:Treasure Token=1; zone 7=G1");

    // Krenko counts live Goblins at resolution (not activation) and tokens are owned by activator.
    let mut g = setup(
        &[KRENKO_MOB_BOSS, GOBLIN_PIKER],
        "any; 0H Lightning Bolt; 1>0B! Krenko, Mob Boss; 0B Goblin Piker; 0B Mountain; libs Island*6",
    );
    exec(&mut g, "act 1; play 0 t=2 pay=3 prio; settle");
    let gobs = g.tokens(0, Some("Goblin Token"));
    assert!(gobs.len() == 1 && g.state.rules.cards[&gobs[0].card].owner == PlayerId(0));

    let g = run(
        &[OVERSEER_OF_THE_DAMNED],
        "any; 0H Lightning Bolt; 0B Overseer of the Damned; 0B Mountain; 1B Grizzly Bears; libs Island*6",
        "play 0 t=3 pay=2 check",
        "tok 0:Zombie Token=1",
    );
    assert!(
        g.current(g.tokens(0, Some("Zombie Token"))[0])
            .unwrap()
            .tapped
    );

    run(
        &[SECURE_THE_WASTES],
        "any; 0H Secure the Wastes; 0B Plains*3; libs Island*6",
        "cast 0; x 2; pay 1,2,3; settle",
        "tok 0:Warrior Token=2",
    );
}

/// CR 508.4, 702.49a, 111.4: tokens entering tapped and attacking, ninjutsu swap, and quoted token statics.
#[test]
fn attacking_tokens_ninjutsu_and_quoted_statics() {
    run(
        &[HERO_OF_BLADEHOLD, BEASTMASTER_ASCENSION],
        "0B Hero of Bladehold; 0B Beastmaster Ascension",
        "atk 0->1; to_choice; chk title 0=Hero of Bladehold; pickp 1; req; chk prompt 0=Choose what Soldier (2 of 2) attacks; chk detail 0=Already attacking: Seat 2; pickp 1; to_choice; opt y; to PostcombatMain",
        "tok 0:Soldier Token=2; ctr 1:quest=1; life 1=33",
    );
    // CR 508.4a: once a chosen player leaves, that token and those after it ask again.
    let mut g = setup(
        &[
            HERO_OF_BLADEHOLD,
            record!("01546b7d-a233-4176-8843-d732074dc5b6"),
        ],
        "0B Hero of Bladehold; 0B Doubling Season",
    );
    exec(
        &mut g,
        "atk 0->3; to_choice; pickp 1; pickp 2; req; concede 1",
    );
    let d = g.req();
    assert!(
        matches!(
            &d.reason,
            Reason::AttackDestination { token: Some(token), previous } if token.number == 1 && previous.is_empty()
        ),
        "{d:?}"
    );

    let mut g = run(
        &[BEARS, NINJA_OF_THE_DEEP_HOURS],
        "any; 0B! Grizzly Bears; 0H Ninja of the Deep Hours; 0B Island*2",
        "atk 0->1; blk -; act 1; pay 2,3; req; pickc 0; pick 0; flag cmd; req; chk stack=1; restore",
        "zone 0=C0; hand 0=1",
    );
    check(&g, "receipt 1=reveal:src|return_to_hand:Grizzly Bears");
    exec(
        &mut g,
        "settle; chk tap 1=y; to_choice; opt y; to PostcombatMain; chk zone 1=B; chk life 1=38",
    );

    run(
        &[URZA, VERNAL_SOVEREIGN],
        "0B Urza, Chief Artificer; 0B Vernal Sovereign",
        "atk 1->1; to End; settle",
        "tok 0:Elemental Token=1; tok 0:Construct Token=1; pt T0=4/4; pt T1=1/1",
    );
}

/// CR 614.1a, 616.1: nine doublers turn two tokens into 1,024, past the first room. The step is refused
/// with the resolving spell named, one raise makes room for it, and the journal replays to the same state.
#[test]
fn a_larger_room_lets_the_refused_step_go_on() {
    let mut g = setup(
        &[
            SECURE_THE_WASTES,
            record!("84dc94b2-95fb-4d53-aaa2-191cb645639f"), // Parallel Lives
        ],
        "any; 0H Secure the Wastes; 0B Plains*3; 0B Parallel Lives*9; libs Island*6",
    );
    exec(&mut g, "cast 0; x 2; pay 1,2,3; pass 4");
    let mut before = g.fork();
    while !matches!(g.advance(Budget::new(1)), Advance::Fault(_)) {
        before = g.fork();
    }
    assert!(matches!(
        g.state.rules.typed_fault,
        Some(RuleFault::TokenCapacityExceeded { capacity: 512, .. })
    ));
    assert_eq!(g.fault_entry(), Some(0));
    assert!(before.raise_room(2_048).is_err());
    before.raise_room(1_024).unwrap();
    exec(&mut before, "settle");
    check(&before, "tok 0:Warrior Token=1024");
    assert_recoverable((&before).into());
}
