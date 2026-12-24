//! Player-filtered counts, linked draw counts, turn-history player sets and draw counts, APNAP
//! listed-player draws, and simultaneous tokens.
//! CR 102.3, 111.2, 121.1/2c/3, 603.3d, 608.2b/f/h, 611.3a, 715.2a, 800.4a.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const VOICE_OF_MANY: &str = record!("9b40faad-1b96-4461-89d8-9a207b58e832");
const CUT_A_DEAL: &str = record!("8b5cffd5-5db3-4151-9275-d91387554412");
const SECRET_RENDEZVOUS: &str = record!("34b90d3e-f48c-41ff-b3e4-5cab7a9cd597");
const FARSIGHT_ADEPT: &str = record!("72b10cba-0f46-4b99-9634-e7173ac4c259");
const OATH_OF_THE_GREY_HOST: &str = record!("228fe7f0-54ad-411b-bedb-65a1bc2a099b");
const KNOWLEDGE_IS_POWER: &str = record!("8806ee05-10d5-4492-b672-2f6bcab94be0");
const EYEKITE: &str = record!("fb3f2677-a31d-49ad-a9d1-7324733938d6");
const SMUGGLERS_SHARE: &str = record!("17b29350-4f37-4552-8192-4856b15345f9");
const GADRAK: &str = record!("42d7ec93-0943-43e2-9b65-b7edc3349410");
const RAISE_THE_ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const FURIOUS_SPINESPLITTER: &str = record!("f4964f74-07c0-4edc-984d-57722fb16961");

/// CR 111.2, 121.1/2c/3, 608.2f/h, 715.2a: Voice of Many counts opponents with fewer creatures,
/// Cut a Deal counts opponents who actually drew, Secret Rendezvous / Farsight Adept draw in APNAP
/// order, and Oath of the Grey Host creates two Food tokens in one simultaneous batch.
#[test]
fn player_counts_linked_draws_apnap_order_and_simultaneous_tokens() {
    run_cases(&[
        (
            "Voice of Many alone draws 1 (only P1 has 0 < 1)",
            &[VOICE_OF_MANY],
            "seed=17; 0H Voice of Many; 0B Forest*4; 2B Grizzly Bears; 3B Grizzly Bears*2; libs Island*4",
            "play 0 pay=1,2,3,4 check",
            "hand 0=1",
        ),
        (
            "Voice of Many with own Bears draws 2 (P1=0, P2=1 < 2)",
            &[VOICE_OF_MANY],
            "seed=17; 0H Voice of Many; 0B Forest*4; 2B Grizzly Bears; 3B Grizzly Bears*2; 0B Grizzly Bears; libs Island*4",
            "play 0 pay=1,2,3,4 check",
            "hand 0=2",
        ),
        (
            "Cut a Deal with all 3 opponents drawing draws 3",
            &[CUT_A_DEAL],
            "seed=17; 0H Cut a Deal; 0B Plains*3; libs Island*3",
            "play 0 pay=1,2,3 check",
            "hand 0=3; hand 1=1; hand 2=1; hand 3=1",
        ),
        (
            "Cut a Deal with P3 empty library draws 2",
            &[CUT_A_DEAL],
            "seed=17; empty; 0H Cut a Deal; 0B Plains*3; 0L Island*3; 1L Island*3; 2L Island*3",
            "play 0 pay=1,2,3 check",
            "hand 0=2; hand 1=1; hand 2=1; hand 3=0",
        ),
        (
            "Gyome counts the nontoken creature that entered for you, even once it died",
            &[
                record!("0f1b5cea-2035-444c-9f63-87dcb9782c74"),
                RAISE_THE_ALARM,
                record!("8957f7c2-040c-4048-9f21-efa7c97682b7"),
            ],
            "any; 0B Gyome, Master Chef; 0H Grizzly Bears; 0H Raise the Alarm; 0H Lightning Bolt; 1H Ambush Viper; 0B Forest*2; 0B Plains*2; 0B Mountain; 1B Forest*2; libs Island*4",
            "play 1 pay=5,6 check; play 2 pay=7,8 check; play 3 t=1 pay=9 check; pass; play 4 pay=10,11 check; to End; settle_stack",
            "zone 1=G0; zone 4=B; tok 0:Food Token=1",
        ),
        (
            "Estinien counts opponents he or a Dragon dealt combat damage",
            &[
                record!("29cf1dc2-3a6a-4a8b-8d61-4b6f0e74f271"),
                record!("1817acd5-5ed0-47b8-8e56-4715a488867e"),
            ],
            "0B Estinien Varlineau; 0B Sparktongue Dragon; 0B Grizzly Bears; libs Island*4",
            "atk 0->1,1->2,2->3; to PostcombatMain; settle_stack",
            "hand 0=2; life 0=38; life 3=38",
        ),
        (
            "Murmuration creates a Bird for each spell you cast this turn only",
            &[record!("84e7be36-b8cd-4111-a91b-3628f421d5d5")],
            "0B Murmuration; 0H Lightning Bolt*2; 0B Mountain*2; libs Island*8",
            "play 1 t=p1 pay=3 check; play 2 t=p1 pay=4 check; to End; settle_stack; chk tok 0=2; chk pt T0=2/3; to_turn 0; to End; settle_stack",
            "tok 0=2",
        ),
        (
            "Static amount and condition read this turn's draws and reset next turn",
            &[KNOWLEDGE_IS_POWER, EYEKITE],
            "0B Knowledge Is Power; 0B Eyekite; 0H Sign in Blood; 0B Swamp*2; libs Island*4",
            "chk pt 1=1/2; play 2 t=p0 pay=3,4 check; chk pt 1=5/4; next_turn",
            "pt 1=1/2",
        ),
        (
            "Smuggler's Share counts only opponents who drew two or more",
            &[SMUGGLERS_SHARE, CUT_A_DEAL],
            "0B Smuggler's Share; 0H Cut a Deal; 0H Sign in Blood; 0B Plains*3; 0B Swamp*2; libs Island*6",
            "play 1 pay=3,4,5 check; play 2 t=p1 pay=6,7 check; to End; settle_stack",
            "hand 0=4; hand 1=3; hand 2=1; tok 0=0",
        ),
        (
            "Greener Pastures: a tie is not more than each other player",
            &[record!(witness_only "f9e1346a-af72-4644-b384-8f7b0a35ec31")],
            "any; 0B Greener Pastures; 0B Forest; 1B Forest*2; 2B Forest*3; 3B Forest*3; 2H Forest; libs Island*9",
            "to_turn 2; settle; chk tok 2=0; to_main 2; land 10; to_turn 3; settle; chk tok 3=0; to_turn 2; settle",
            "tok 2:Saproling Token=1; tok 0=0",
        ),
        (
            "Furious Spinesplitter counts damaged opponents, one of whom left (CR 800.4i)",
            &[FURIOUS_SPINESPLITTER],
            "0B Furious Spinesplitter; 0H Lightning Bolt*2; 0B Mountain*2; libs Island*4",
            "play 1 t=p1 pay=3 check; play 2 t=p2 pay=4 check; concede 2; to End; settle_stack",
            "ctr 0:+1=2",
        ),
    ]);

    for (raw, name, draws, script) in [
        (
            SECRET_RENDEZVOUS,
            "Secret Rendezvous",
            3,
            "play 0 t=p2 pay=1,2,3 check",
        ),
        (
            FARSIGHT_ADEPT,
            "Farsight Adept",
            1,
            "play 0 pay=1,2,3 prio; choice; t p2; settle",
        ),
    ] {
        let mut g = setup(
            &[raw],
            &format!("seed=17; 0H {name}; 0B Plains*3; libs Island*5"),
        );
        exec(&mut g, script);
        let attempts: Vec<_> = g
            .trace()
            .occurrences()
            .filter_map(|r| match r.proposed {
                ProposedEvent::DrawAttempt { player, .. } => Some(player),
                _ => None,
            })
            .collect();
        let mut expected = vec![PlayerId(0); draws];
        expected.extend(vec![PlayerId(2); draws]);
        assert_eq!(attempts, expected, "{name}");
        check(&g, "hand 1=0; hand 3=0");
    }

    let mut g = setup(
        &[OATH_OF_THE_GREY_HOST],
        "seed=17; 0H Oath of the Grey Host; 0B Swamp*4; libs Island*5",
    );
    exec(&mut g, "play 0 pay=1,2,3,4 prio; choice; t p2; settle");
    let mut batches = g
        .trace()
        .batches()
        .filter(|b| b.occurrences.iter().any(|r| r.actual.creation.is_some()));
    let batch = batches.next().unwrap();
    assert!(batches.next().is_none());
    assert!(matches!(batch.group, EventGroup::Simultaneous { .. }));
    assert_eq!(batch.occurrences.len(), 2);
    check(&g, "tok 0:Food Token=1; tok 2:Food Token=1");
}

/// CR 111.1, 111.7, 700.4: Gadrak counts no token that died, live and in a sampled world that never
/// held one.
#[test]
fn a_dead_token_is_still_known_as_one() {
    let mut live = mtg_witness::run(
        &[
            GADRAK,
            RAISE_THE_ALARM,
            record!("e4bcd4ea-e7cd-4471-8f3b-18bb51d3d70c"),
        ],
        "any; 0B Gadrak, the Crown-Scourge; 0B Grizzly Bears; 0H Raise the Alarm; 0H Pyroclasm; 0B Plains*2; 0B Mountain*2; libs Forest*92",
        "play 2 pay=4,5 check; play 3 pay=6,7 check",
        "zone 0=B; zone 1=G0; tok 0=0",
    );
    let (mut sample, _) = super::search_projection::sampled_root(&live);
    for game in [&mut live, &mut sample] {
        exec(game, "to End");
        game.resolve_with(|_, d| panic!("unexpected decision {d:?}"));
        check(game, "tok 0:Treasure Token=1");
    }
    live.checked_recoverable();
}
