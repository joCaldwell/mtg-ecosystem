//! CR 107.3a, 107.4e–f, 119.4, 601.2b/f–h, 602.2b: activated abilities announcing hybrid, Phyrexian, and X mana.
use mtg_contracts::ColorHybridSymbol;
use mtg_core::testkit::*;
use mtg_sim::policy::{Policy, Strategy};
use mtg_witness::{exec, outcome, record, run_cases, setup};

const AZORIUS_LOCKET: &str = record!("ca13dda2-fbb0-4b6b-9126-3c8df04dee2b");
const KESSIG_WOLF_RUN: &str = record!("c6911265-54ef-4c16-bcf2-1ffb24b7d426");
const INSATIABLE_SOULEATER: &str = record!("f81c0ddc-cd3c-42c0-a7d9-0057b69a5df1");
const SILKLASH_SPIDER: &str = record!("2d0c73da-ed8c-44fc-abd9-7c344b1f890d");
const MURDEROUS_BETRAYAL: &str = record!("a2fe1e2b-b621-4406-b5e0-f2eebd12c2ba");
const CAVES_OF_KOILOS: &str = record!("33de01e9-ce5a-42d4-afcb-343cd54a6d80");
const WAR_ROOM: &str = record!("71c52bf5-2a5d-488e-8b15-7ef290e4b77d");
const FRODO: &str = record!("58ee8c10-7be8-4889-944d-13cae0a4166d");
const SAM: &str = record!("2837be10-23ad-49d2-943e-b1e00edbbbd9");
const DAWNING_ARCHAIC: &str = record!("a3e10b9b-9349-4b44-a46c-c825293dbd05");

fn announce(g: &mut Game, outcomes: usize, picks: &[HybridPayment]) {
    let d = g.expect_decision(0, Reason::ManaCostChoices);
    assert_eq!(d.candidates.len(), outcomes);
    g.reply(&d, d.pick_one(&outcome(picks)).unwrap());
}

fn develop(g: &mut Game) -> (Vec<Candidate<Rules>>, Option<Quantity>) {
    let prepared = g.prepared.clone();
    let mut strat = Strategy::new(&prepared.catalog, Policy::Develop);
    let (mut hyb, mut x) = (vec![], None);
    for _ in 0..24 {
        let d = g.req();
        assert_eq!(d.player, PlayerId(0));
        if d.reason == Reason::Priority && !g.state.rules.stack.is_empty() {
            return (hyb, x);
        }
        let ans = strat.choose_with_game(&g.observe_seat(0), g).unwrap();
        match (&d.reason, &ans) {
            (Reason::ManaCostChoices, Answer::Pick { picks }) => {
                hyb.extend(picks.iter().map(|p| d.candidates[p[0] as usize].clone()))
            }
            (Reason::AnnounceX, Answer::Number { value }) => x = Some(value.clone()),
            (Reason::Priority, _) => assert_ne!(
                ans,
                d.pick_one(&Candidate::Action {
                    action: Action::Pass
                })
                .unwrap()
            ),
            _ => {}
        }
        g.reply(&d, ans);
        assert_restorable(g);
    }
    panic!("Develop never activated");
}

#[test]
fn hybrid_x_and_phyrexian_activated_announcements() {
    use HybridPayment::{Mana, PayTwoLife};
    // Azorius Locket: 4 W/U symbols announced before mana window, restore mid-payment, draw 2.
    let mut g = setup(
        &[AZORIUS_LOCKET],
        "profile=r4-cost-witness; unstarted; 0B Azorius Locket; 0B Plains*2; 0B Island*2; libs Island*4",
    );
    exec(
        &mut g,
        "chk can_act 0={W/U}{W/U}{W/U}{W/U}, {T}, sacrifice this: Draw cards=-; act 0; req; chk cost=0",
    );
    announce(&mut g, 5, &[Mana(Color::W); 4]);
    // Back from the activation's payment unlocks its cost (CR 602.2b).
    let d = g.req();
    g.reply(&d, Answer::Back);
    announce(&mut g, 5, &[Mana(Color::W); 4]);
    exec(
        &mut g,
        "req; announce W,W,U,U; req; chk reason=Pay; chk cost=0+W,W,U,U; restore; pay 1..=4; settle; chk zone 0=G0; chk hand 0=2",
    );

    // Kessig Wolf Run: X announced before target, adds generic + pumps power & grants trample.
    let mut g = setup(
        &[KESSIG_WOLF_RUN],
        "unstarted; 0B Kessig Wolf Run; 0B Mountain; 0B Forest; 0B Mountain*2; 0B Grizzly Bears; libs Island*4",
    );
    exec(&mut g, "act 0");
    let d = g.expect_decision(0, Reason::AnnounceX);
    assert!(matches!(&d.shape, Shape::Number { min, .. } if *min == Quantity::zero()));
    g.reply(&d, Answer::Number { value: 2.into() });
    exec(
        &mut g,
        "req; chk reason=Targets; restore; t 5; chk cost=2+R,G",
    );
    assert_eq!(g.top().unwrap().declaration.x, Some(2.into()));
    exec(
        &mut g,
        "pay 1..=4; settle; chk pt 5=4/2; chk has_kw 5=Trample",
    );

    // Insatiable Souleater: {G/P} pays 2 life, reverses at 1 life, or pays {G} at 1 life.
    for (start, pay, life, trample) in [
        (20, PayTwoLife, 18, true),
        (1, PayTwoLife, 1, false),
        (1, Mana(Color::G), 1, true),
    ] {
        let mut g = setup(
            &[INSATIABLE_SOULEATER],
            &format!(
                "unstarted; life 0={start}; 0B Insatiable Souleater; 0B Forest; libs Island*4"
            ),
        );
        exec(&mut g, "act 0");
        announce(&mut g, 2, &[pay]);
        if pay != PayTwoLife {
            exec(&mut g, "pay 1");
        }
        exec(
            &mut g,
            &format!("req; chk reason=Priority; restore; chk life 0={life}"),
        );
        if trample {
            exec(&mut g, "settle; recover; chk has_kw 0=Trample");
        } else {
            exec(&mut g, "recover; chk stack=0; chk no_kw 0=Trample");
        }
    }
}

#[test]
fn simulator_develop_announces_x_and_hybrid_phyrexian_activations() {
    let mut g = setup(
        &[record!("327c5ca2-4eeb-49cb-84fb-f6a4b06b24bc")],
        "any; 0H Rats' Feast; 0B Swamp*4; 1G Grizzly Bears*2; 2G Grizzly Bears; libs Forest*4",
    );
    assert_eq!(develop(&mut g).1, Some(2.into()));

    let mut g = setup(
        &[SILKLASH_SPIDER],
        "profile=r4-cost-witness; unstarted; 0B Silklash Spider; 0B Forest*4; 1B Storm Crow; 1B Birds of Paradise; libs Island*4",
    );
    let (hyb, x) = develop(&mut g);
    assert!(hyb.is_empty() && x == Some(2.into()));
    exec(
        &mut g,
        "chk paid=2+G,G; settle; recover; chk zone 5=G1; chk zone 6=G1",
    );

    let mut spider = mtg_witness::lower(SILKLASH_SPIDER);
    spider.activated[0].price = mtg_contracts::Cost::of(
        Some(mtg_contracts::ManaPrice {
            xs: 1,
            hybrid: vec![ColorHybridSymbol {
                colors: vec![HybridPayment::Mana(Color::G), HybridPayment::PayTwoLife],
            }],
            ..Default::default()
        }),
        vec![],
    )
    .into();
    spider.capabilities = spider.requirements();
    spider.validate().unwrap();
    let mut cat = FixtureCatalog::Witness.get().clone();
    cat.definitions.push(spider);
    cat.definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut g = Board::from_catalog(cat, "special-mana-x-hybrid-policy")
        .battlefield(0, "Silklash Spider")
        .battlefield_n(0, "Forest", 2)
        .battlefield(1, "Storm Crow")
        .libraries("Island", 4)
        .game(TraceMode::Detailed);
    let (hyb, x) = develop(&mut g);
    assert!(x == Some(2.into()) && hyb == [outcome(&[HybridPayment::PayTwoLife])]);
    exec(&mut g, "chk life 0=38; settle; recover; chk zone 3=G1");
}

/// CR 601.2f-h, 107.1a, 903.4f: a computed life cost locks with the total
/// and pays that number even after mana damage; commander colors count
/// partners' shared color once, a colorless commander pays 0, and with no
/// commander the ability isn't offered.
#[test]
fn computed_life_costs_lock_with_the_total() {
    let war_room = &[WAR_ROOM, FRODO, SAM, DAWNING_ARCHAIC][..];
    let board = |commanders: &str| format!("any; life 0=20; 0B War Room; 0B Island*3{commanders}");
    let partners = board("; 0C! Frodo, Adventurous Hobbit; 0C! Sam, Loyal Attendant");
    let colorless = board("; 0C! The Dawning Archaic");
    run_cases(&[
        (
            "half of 7 rounded up locks at 4; Caves' damage then doesn't change it",
            &[MURDEROUS_BETRAYAL, CAVES_OF_KOILOS],
            "life 0=7; 0B Murderous Betrayal; 0B Caves of Koilos; 0B Swamp; 1B Grizzly Bears",
            "act 0; t 3; req; chk reason 4=Pay; mana 1.1=1; req; recover; chk reason 4=Pay; pay 2; req; chk receipt 1=life:4; settle",
            "life 0=2; zone 3=G1",
        ),
        (
            "partners W/B and G/W pay 3",
            war_room,
            &partners,
            "act 0; pay 1,2,3; settle",
            "life 0=17; hand 0=1",
        ),
        (
            "a colorless commander pays 0",
            war_room,
            &colorless,
            "act 0; pay 1,2,3; settle",
            "life 0=20; hand 0=1",
        ),
        (
            "no commander, no offer",
            war_room,
            &board(""),
            "",
            "can_act 0=n",
        ),
    ]);
}

/// Whether Develop acts at each of `N` priorities in a row, settling the stack in between.
fn acts<const N: usize>(cards: &[&str], board: &str) -> [bool; N] {
    let mut g = setup(cards, board);
    let prepared = g.prepared.clone();
    let mut bot = Strategy::new(&prepared.catalog, Policy::Develop);
    [(); N].map(|()| {
        let d = g.req();
        let answer = bot.choose_with_game(&g.observe_seat(0), &g).unwrap();
        let pass = Candidate::Action {
            action: Action::Pass,
        };
        let used = answer != d.pick_one(&pass).unwrap();
        g.reply(&d, answer);
        exec(&mut g, "settle");
        used
    })
}

/// Nothing runs out when an ability costs nothing: Develop uses it once a
/// turn, and 16 times when only another permanent makes it free.
#[test]
fn develop_uses_a_free_ability_once_a_turn() {
    // CR 601.2f: no discount for a spell with no targets.
    let hinata = record!("aee473c7-c659-421c-96b5-05f57ca2ed97");
    let board = "any; 0B Hinata, Dawn-Crowned; 0H Grizzly Bears; 0B Forest";
    assert_eq!(acts(&[hinata], board), [false]);
    let crusader = record!(witness_only "45351d9d-453f-4245-84c0-053eb8aca345");
    assert_eq!(acts(&[crusader], "0B Varchild's Crusader"), [true, false]);
    let tortoise = record!("5e1bf23b-7fb0-45ff-8544-fce9fa3eba00");
    let mutavault = record!(witness_only "6b3cc59a-7ea5-4eb5-9bf9-5a9c07f80e2b");
    assert_eq!(
        acts(
            &[tortoise, mutavault],
            "0B Blossoming Tortoise; 0B Forest; 0B Mutavault"
        ),
        std::array::from_fn::<_, 17, _>(|use_| use_ < 16)
    );
}

/// CR 119.4, 119.8, 734.1: Develop plans no mana ability for the life a cost
/// takes, so it tries a cost only such an ability makes payable once a turn.
#[test]
fn develop_tries_an_unpayable_life_cost_once() {
    const EMPERION: &str = "0B Platinum Emperion; 0B Ashnod's Altar";
    let cards = [
        record!("776341cb-d2ec-423f-9250-92dc8bd8d503"),
        record!("1b3d7fce-e9fe-4176-9d9a-472415826cdd"),
        record!("579cbd92-797f-4cdf-91ed-fca7a523eae5"),
        record!("1ff62220-be95-4901-b8d8-812b9a1a1b0a"),
        record!("4d18bcba-a346-445e-a182-6cc30b7e066d"),
        record!("bcd2f70c-36c2-44b2-9d4b-1000e9bb62b6"),
    ];
    for board in [
        "life 0=2; 0H Bitter Triumph; 0B Swamp*2; 0B Pristine Talisman; 1B Grizzly Bears",
        &format!("0G Deep Analysis; 0B Island*2; {EMPERION}"),
        &format!("0B Greed; 0B Swamp; {EMPERION}"),
    ] {
        let mut g = setup(&cards, &format!("any; {board}; libs Island*8"));
        let prepared = g.prepared.clone();
        let mut bot = Strategy::new(&prepared.catalog, Policy::Develop);
        let passed = (0..24).any(|_| {
            let d = g.req();
            if d.player != PlayerId(0) {
                return true;
            }
            let answer = bot.choose_with_game(&g.observe_seat(0), &g).unwrap();
            g.reply(&d, answer);
            false
        });
        assert!(passed, "Develop never passed: {board}");
    }
}

/// CR 712.6d: a transformed permanent has only its back face's abilities.
#[test]
fn develop_reads_the_face_that_is_up() {
    let mut g = setup(
        &[record!(witness_only "b32253d6-5f00-40a8-a7e5-dc4655cd288c")],
        "0B Mysterious Tome; 0B Island*3; 1B Grizzly Bears; libs Island*8",
    );
    exec(&mut g, "use 0 pay=1,2; settle; to_main 1; to_main 0");
    develop(&mut g);
    exec(&mut g, "settle; chk tap 4=y; chk transforms 0=2");
}
