//! Chosen sacrifice mana costs: undo order, color reversal, rechecks, and exile redirects.
//! CR 614.6, 701.21a, 734.1.
use super::*;
use mtg_witness::{check, exec, record, setup};

const ASHNODS_ALTAR: &str = record!("4d18bcba-a346-445e-a182-6cc30b7e066d");
const PROSPECTOR: &str = record!("c18013e4-0b99-44e3-a2b2-027ace68723a");
const PHYREXIAN_ALTAR: &str = record!("8d02b297-97c4-4379-9862-0a462400f66f");
const ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
const ARTIST: &str = record!("310f141c-7f37-4729-aed6-dd9c09db448d");

#[test]
fn chosen_mana_sacrifices_reversal_rechecks_and_exile_redirects() {
    // Ashnod's Altar repeated sacrifices reverse cleanly on failed payment.
    let mut g = setup(
        &[ASHNODS_ALTAR, DRAGON],
        "any; 0B Ashnod's Altar; 0B Grizzly Bears*2; 0H Rapacious Dragon; libs Forest*4",
    );
    let members = [1, 2].map(|i| g.obj(i));
    let before = members.map(|m| g.current(m).unwrap().clone());
    let hist = g.state.rules.history.clone();
    exec(&mut g, "cast 3");
    for (m, total) in members.into_iter().zip([2, 4]) {
        exec(
            &mut g,
            &format!(
                "mana 0; req; chk reason=SacrificeCost; restore; pickc {}; req; chk mana 0=C:{total}",
                m.card.0
            ),
        );
    }
    exec(&mut g, "finish_undo; req; restore");
    assert!(before.iter().all(|b| g.current(b.id).unwrap() == b));
    assert!(g.state.rules.history == hist && g.state.rules.stack.is_empty());

    // Phyrexian Altar restores sacrificed creature even after paid color choice.
    let mut g = setup(
        &[PHYREXIAN_ALTAR, DRAGON],
        "any; 0B Phyrexian Altar; 0B Grizzly Bears; 0H Rapacious Dragon; libs Forest*4",
    );
    let before = g.current(g.obj(1)).unwrap().clone();
    exec(
        &mut g,
        "cast 2; mana 0; pickc 1; col G; req; chk mana 0=G:1; finish_undo; req; restore",
    );
    assert_eq!(g.current(before.id).unwrap(), &before);

    // Skirk Prospector rechecks control, subtype, phase-out, and owner concession.
    let mut g = setup(
        &[PROSPECTOR],
        "any; 0B Skirk Prospector; 1>0B Skirk Prospector; 2B Skirk Prospector; 0B Grizzly Bears; libs Forest*4",
    );
    let [src, stolen] = [0, 1].map(|i| g.obj(i));
    exec(&mut g, "mana 0; req");
    assert_eq!(
        g.req().candidates,
        [src, stolen].map(|object| Candidate::Object { object })
    );
    let mut phased = g.fork();
    phased.phase_out_permanents(&[stolen]).unwrap();
    assert_eq!(phased.req().candidates, [Candidate::Object { object: src }]);
    exec(&mut g, "concede 1");
    assert_eq!(g.req().candidates, [Candidate::Object { object: src }]);
    exec(&mut g, "pickc 0; req; restore");
    check(&g, "mana 0=R:1");

    // Exile redirects (Rest in Peace & unearth) suppress death triggers and reverse cleanly.
    for (rec, extra, prep) in [
        (
            crate::move_replacements::RIP,
            "0B Colossal Dreadmaw; 1B Rest in Peace",
            "",
        ),
        (ZOMBIE, "0G Dregscape Zombie; 0B Swamp", "use 3 pay=4 check"),
    ] {
        let mut g = setup(
            &[ASHNODS_ALTAR, DRAGON, ARTIST, rec],
            &format!(
                "any; 0B Ashnod's Altar; 0H Rapacious Dragon; 0B Blood Artist; {extra}; libs Forest*4"
            ),
        );
        exec(&mut g, prep);
        let member = g.obj(3);
        let before = g.current(member).unwrap().clone();
        let hist = g.state.rules.history.clone();
        exec(&mut g, "cast 1; mana 0; pickc 3; req; chk zone 3=E");
        assert!(g.state.rules.pending_triggers.is_empty());
        exec(&mut g, "recover; finish_undo; req; restore");
        assert!(g.current(member).unwrap() == &before && g.state.rules.history == hist);
    }
}
