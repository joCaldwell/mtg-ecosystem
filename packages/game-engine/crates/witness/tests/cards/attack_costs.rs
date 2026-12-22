//! CR 106.4, 508.1d/f-k, 509.1d-g, 601.2f, 734.1: attack & block declaration costs and reversals.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record as r7, run, run_cases, setup};

const ANNEX: &str = r7!("9a1fbe72-4a17-42be-8e23-d7d30a5e59c1");
const ARCHANGEL: &str = r7!("ff5caed4-0276-476d-8fae-edae2536df7f");
const PROPAGANDA: &str = r7!("ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd");
const BAIRD: &str = r7!("69aa6809-5468-413a-94c9-562e6de93957");
const SPHERE_OF_SAFETY: &str = r7!("92f6c063-a740-4c3c-a60a-569fd298854d");
const WAR_CADENCE: &str = r7!("49d0fdd6-cc8f-4fe1-a6bd-4321dac18404");
const WAR_TAX: &str = r7!("fd5ff6ad-f3f1-470f-adef-fb4ce6536365");
const FORBIDDING_SPIRIT: &str = r7!("efd8dc6c-8233-45b2-99bd-e38ca2e0b35f");
const BRAINWASH: &str = r7!("5a81755f-bc44-47ac-8039-8847a5e37922");
const QAL_SISMA: &str = r7!("636e9863-29ac-476a-86db-d8f73b4adbf4");
const MYR_PROTOTYPE: &str = r7!("496e0fbb-cb01-41d6-9c56-23e3ae2bb4f7");
const LIVING_LANDS: &str = r7!("8f0179fe-6d7d-49cc-ab06-d3b402c6fc8d");
const HOODED_BRAWLER: &str = r7!("4e40a68a-5e0c-4f4f-9757-02f8139797e2");
const TRUEHEART_TWINS: &str = r7!("5d3be0d2-0940-4904-9f12-de592c990bdb");
const GLORYBRINGER: &str = r7!("b75c3902-633e-4d24-acde-d7a9cc8f466e");
const EMPERION: &str = r7!("bcd2f70c-36c2-44b2-9d4b-1000e9bb62b6");
const MIND_CONTROL: &str = r7!("5912546a-acc2-448c-b042-64bdac5ec129");
const THRULL_CHAMPION: &str = r7!("728f0a3f-722d-4936-ade8-31883499f56d");
const PHYREXIAN_ALTAR: &str = r7!("8d02b297-97c4-4379-9862-0a462400f66f");

fn attacking(g: &Game) -> Vec<ObjectId> {
    g.state.rules.combat.iter().map(|a| a.attacker).collect()
}

#[test]
fn attack_and_block_declaration_costs() {
    for (cards, board, script, expect, want_attackers) in [
        (
            &[PROPAGANDA][..],
            "profile=attack-costs; seed=31; step=BeginningCombat; unstarted; 0B Grizzly Bears; 0B Plains; 1B Propaganda; libs Plains*4",
            "atk 0->1; pay 1; req; chk reason=Attackers; chk mana 0=-; chk tap 0=n; chk tap 1=n; recover; atk -; recover",
            "stack=0",
            &[][..],
        ),
        (
            &[PROPAGANDA],
            "profile=attack-costs; seed=31; step=BeginningCombat; unstarted; 0B Grizzly Bears; 0B Plains*2; 1B Propaganda; libs Plains*4",
            "atk 0->1; mana 1; cancel; req",
            "reason=Attackers; tap 0=n; tap 1=n; mana 0=-",
            &[][..],
        ),
        (
            &[PROPAGANDA],
            "profile=attack-costs; seed=31; step=BeginningCombat; unstarted; 0B Llanowar Elves; 0B Grizzly Bears; 0B Plains; 1B Propaganda; libs Plains*4",
            "atk 0->1; req; chk can_mana 0=n; chk can_mana 2=y; recover; pay 2; req; chk reason=Attackers; atk 1->1; req; chk can_mana 0=y; pay 0,2; recover",
            "tap 0=y; tap 1=y; tap 2=y",
            &[1],
        ),
        (
            &[SPHERE_OF_SAFETY, PROPAGANDA],
            "profile=attack-costs; seed=31; step=BeginningCombat; 0B Grizzly Bears; 0B Plains*4; 1B Sphere of Safety; 1B Propaganda; libs Plains*4",
            "atk 0->1; req; pay 1..=4; recover",
            "mana 0=-; tap 0=y; tap 4=y",
            &[0],
        ),
        (
            &[ANNEX],
            "0B Grizzly Bears; 1B Norn's Annex",
            "atk 0->1; hyb life; finish",
            "life 0=38; tap 0=y",
            &[0],
        ),
        (
            &[ARCHANGEL, r7!("5c92f375-ae6a-4be5-a499-ab87d6bdc49b")],
            "0B Archangel of Tithes; 0B Grizzly Bears*2; 1B Palace Guard; 1B Plains; 1B Grizzly Bears; libs Plains*6",
            "atk 0->1,1->1,2->1; blk 3->1,3->2; req; chk reason=1:Mana; recover; finish_undo; req; chk reason=1:Blockers; blk 3->1,3->2; pay 4; chk mana 1=-; to_choice; dmg_dist 1=1,2=0; to_main 1; atk 5->0; req",
            "reason=Priority; tap 5=y",
            &[5],
        ),
    ] {
        let g = run(cards, board, script, expect);
        let want: Vec<_> = want_attackers.iter().map(|&c| g.obj(c)).collect();
        assert_eq!(attacking(&g), want);
    }

    // Baird taxes planeswalker attacks while Propaganda does not.
    for (card, name, cost) in [
        (BAIRD, "Baird, Steward of Argive", 1),
        (PROPAGANDA, "Propaganda", 0),
    ] {
        let mut g = setup(
            &[card, super::planeswalker::JACE],
            &format!(
                "profile=attack-costs; seed=31; step=BeginningCombat; 0B Grizzly Bears; 0B Plains; 1B {name}; 1B Jace Beleren; libs Plains*4"
            ),
        );
        let (bears, jace) = (g.obj(0), g.obj(3));
        exec(&mut g, "to Attackers");
        let d = g.req();
        let ans = d.assign([(bears, Candidate::Object { object: jace })]);
        g.reply(&d, ans);
        if cost > 0 {
            exec(&mut g, "recover; pay 1");
        } else {
            Driver::settle(&mut g, u64::MAX);
        }
        assert!(attacking(&g) == [bears] && g.state.rules.combat[0].planeswalker == Some(jace));
    }
}

/// CR 508.1h, 509.1f, 611.2c: a resolved ability, an Aura and a creature's own text set prices.
#[test]
fn prices_from_an_instruction_and_for_one_creature() {
    run_cases(&[
        (
            "X was fixed when the ability resolved, and is paid for each attacker",
            &[WAR_TAX],
            "any; 0B War Tax; 0B Island*4; 0B Grizzly Bears*2; libs Island*8",
            "use 0 x=1 pay=1,2; atk 5->1,6->2; recover; pay 3,4; chk stack=0; to_turn 1; to_main 0; atk 5->1; req",
            "tap 5=y",
        ),
        (
            "and for each blocker",
            &[WAR_CADENCE],
            "any; 0B War Cadence; 0B Mountain*3; 0B Grizzly Bears; 1B Grizzly Bears; 1B Plains*2; libs Island*8",
            "use 0 x=2 pay=1,2,3; atk 4->1; blk 5->4; pay 6,7",
            "blocks 5=4",
        ),
        (
            "an attacker leaves combat with another player's effect while a block's price is paid",
            &[WAR_CADENCE, LIVING_LANDS],
            "any; 0B War Cadence; 0B Mountain*3; 0B Forest; 1B Grizzly Bears; 1B Plains*2; 3B Living Lands; libs Island*8",
            "use 0 x=2 pay=1,2,3; atk 4->1; blk 5->4; req; concede 3; recover; pay 6,7; to PostcombatMain",
            "life 1=40; tap 6=y",
        ),
        (
            "what gave control of a blocker is sacrificed for the price's mana: the other block stands",
            &[THRULL_CHAMPION, PHYREXIAN_ALTAR, WAR_CADENCE],
            "any; 1B Thrull Champion; 2B Thrull Champion; 1B Grizzly Bears*2; 1B Phyrexian Altar; 1B Mountain; 0B War Cadence; 0B Mountain*2; 0B Grizzly Bears*2; libs Island*8",
            "to_main 1; use 0 t=1; to_main 0; use 6 x=1 pay=7,8; atk 9->1,10->1; blk 1->9,2->10; mana 4; pickc 0; col R; req; recover; mana 5; finish; to PostcombatMain",
            "ctrl 1=2; zone 2=G1; zone 10=G0; life 1=38",
        ),
        (
            "the price ends as its creator's next turn begins",
            &[FORBIDDING_SPIRIT],
            "any; 0H Forbidding Spirit; 0B Plains*3; 1B Grizzly Bears; 1B Plains*2; 2B Grizzly Bears; libs Island*8",
            "play 0 pay=1,2,3; to_main 1; atk 4->0; pay 5,6; to_main 2; atk 7->1; to_main 0; to_main 1; atk 4->0; req",
            "tap 4=y; tap 5=n",
        ),
        (
            "only the enchanted creature has a price",
            &[BRAINWASH],
            "any; 0H Brainwash; 0B Plains*4; 0B Grizzly Bears*2; libs Island*8",
            "play 0 t=5 pay=1; atk 5->1,6->1; pay 2,3,4",
            "tap 5=y; tap 6=y",
        ),
        (
            "a creature's own price to attack, and to block",
            &[QAL_SISMA],
            "any; 0B Qal Sisma Behemoth; 0B Mountain*2; 1B Qal Sisma Behemoth; 1B Mountain*2; libs Island*8",
            "atk 0->1; pay 1,2; blk 3->0; pay 4,5",
            "blocks 3=0",
        ),
        (
            "and one counted from its counters",
            &[MYR_PROTOTYPE],
            "any; 1B Myr Prototype; 1B Plains; libs Island*8",
            "to_main 1; settle; chk pt 0=3/3; atk 0->2; pay 1",
            "tap 0=y; tap 1=y",
        ),
    ]);
}

/// CR 508.1g, 607.2h, 701.43: exert is chosen as attackers are declared.
#[test]
fn exerting_attackers() {
    run_cases(&[
        (
            "only the exerted creature's own trigger fires, and it alone misses one untap step",
            &[HOODED_BRAWLER],
            "any; 0B Hooded Brawler*2; libs Island*8",
            "atk 0->1,1->1; req; chk offer_objs=0,1; recover; pickc 0; settle; chk pt 0=5/4; chk pt 1=3/2; to_main 1; to_main 0; chk tap 0=y; chk tap 1=n; to_main 1; to_main 0",
            "tap 0=n",
        ),
        (
            "an attack without exerting",
            &[HOODED_BRAWLER],
            "any; 0B Hooded Brawler; libs Island*8",
            "atk 0->1; pick -; settle; chk pt 0=3/2; chk tap 0=y; to_main 1; to_main 0",
            "tap 0=n",
        ),
        (
            "\"whenever you exert a creature\" sees each exerted creature",
            &[TRUEHEART_TWINS, GLORYBRINGER],
            "any; 0B Trueheart Twins; 0B Glorybringer; 1B Grizzly Bears; libs Island*8",
            "atk 0->1,1->1; pickc 0,1; to_choice; t 2; settle",
            "pt 0=6/4; pt 1=6/4; zone 2=G1",
        ),
        (
            "an offered creature leaves with its owner during the question",
            &[HOODED_BRAWLER],
            "any; 1>0B Hooded Brawler; 0B Hooded Brawler; libs Island*8",
            "atk 0->2,1->2; req; concede 1; req; chk offer_objs=1; recover; pickc 1; settle",
            "pt 1=5/4",
        ),
        (
            "and the only one: the question ends",
            &[HOODED_BRAWLER],
            "any; 1>0B Hooded Brawler; 0B Grizzly Bears; libs Island*8",
            "atk 0->2,1->2; req; concede 1; recover; to PostcombatMain",
            "life 2=38; tap 1=y",
        ),
    ]);
}

/// CR 119.8, 734.1, 800.4a: a player leaves as the mana is allocated, so the
/// cost can't be paid and the declaration starts over. The exerted creature
/// leaves with its owner, or Platinum Emperion returns to the payer.
#[test]
fn a_departure_during_payment_makes_the_cost_unpayable() {
    for (cards, board, declare, leave, expect) in [
        (
            &[HOODED_BRAWLER, PROPAGANDA][..],
            "any; 1>0B Hooded Brawler; 0B Plains*2; 2B Propaganda; libs Island*8",
            "atk 0->2; pickc 0; mana 1; mana 2",
            "concede 1",
            "reason=Attackers; tap 1=n",
        ),
        (
            &[ANNEX, PROPAGANDA, EMPERION, MIND_CONTROL],
            "any; 0B Grizzly Bears; 0B Island*2; 0B Mountain*2; 2B Norn's Annex; 2B Propaganda; 0B Platinum Emperion; 3H Mind Control; 3B Island*5; libs Island*8",
            "to_main 3; play 8 t=7 pay=9,10,11,12,13; to_main 0; atk 0->2; hyb life; mana 1; mana 2; mana 3; mana 4",
            "concede 3",
            "reason=Attackers; tap 0=n; tap 1=n; life 0=40",
        ),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, declare);
        let pay = PayAnswer::Finish {
            undo_on_failure: true,
        };
        let d = g.req();
        g.reply(&d, Answer::Pay { pay });
        exec(&mut g, &format!("req; {leave}; recover"));
        g.complete_test_mana();
        exec(&mut g, "req");
        check(&g, expect);
    }
}
