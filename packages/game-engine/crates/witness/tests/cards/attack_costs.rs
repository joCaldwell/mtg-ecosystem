//! CR 106.4, 508.1d/f-k, 509.1d-g, 601.2f, 734.1: attack & block declaration costs and reversals.
use mtg_core::testkit::*;
use mtg_witness::{exec, record as r7, run, setup};

const ANNEX: &str = r7!("9a1fbe72-4a17-42be-8e23-d7d30a5e59c1");
const ARCHANGEL: &str = r7!("ff5caed4-0276-476d-8fae-edae2536df7f");
const PROPAGANDA: &str = r7!("ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd");
const BAIRD: &str = r7!("69aa6809-5468-413a-94c9-562e6de93957");
const SPHERE_OF_SAFETY: &str = r7!("92f6c063-a740-4c3c-a60a-569fd298854d");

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
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!("pick")
        };
        let (subj, tgt) = (
            d.index(&Candidate::Object { object: bears }).unwrap(),
            d.index(&Candidate::Object { object: jace }).unwrap(),
        );
        let ans = Answer::Pick {
            picks: slots
                .iter()
                .map(|s| {
                    if s.subject == Some(subj) {
                        vec![tgt]
                    } else {
                        vec![]
                    }
                })
                .collect(),
        };
        g.reply(&d, ans);
        if cost > 0 {
            exec(&mut g, "recover; pay 1");
        } else {
            Driver::settle(&mut g, u64::MAX);
        }
        assert!(attacking(&g) == [bears] && g.state.rules.combat[0].planeswalker == Some(jace));
    }
}
