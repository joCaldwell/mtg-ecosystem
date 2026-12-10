//! Chosen sacrifice mana costs: undo order, token/color reversal, rechecks, and exile redirects.
//! CR 614.6, 701.21a, 734.1.
use super::*;
use mtg_core::HistoryFact;
use mtg_witness::{check, exec, record, setup};

const ASHNODS_ALTAR: &str = record!("4d18bcba-a346-445e-a182-6cc30b7e066d");
const IRONWORKS: &str = record!("68e1f7e0-a9b3-437f-8086-0c0cb85f2880");
const PROSPECTOR: &str = record!("c18013e4-0b99-44e3-a2b2-027ace68723a");
const PHYREXIAN_ALTAR: &str = record!("8d02b297-97c4-4379-9862-0a462400f66f");
const SPRAY: &str = record!("fe16f1ab-58b4-4452-abe4-cbd9addd348f");
const ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
const ARTIST: &str = record!("310f141c-7f37-4729-aed6-dd9c09db448d");

/// Repeated Ashnod's Altar sacrifices, Ironworks Treasure token reversal, Phyrexian Altar color
/// reversal, and Skirk Prospector rechecks on phase-out and owner concession.
#[test]
fn chosen_mana_sacrifices_undo_tokens_colors_and_rechecks() {
    let mut g = setup(
        &[ASHNODS_ALTAR, DRAGON],
        "any; 0B Ashnod's Altar; 0B Grizzly Bears*2; 0H Rapacious Dragon; libs Forest*4",
    );
    let members = [1, 2].map(|i| g.obj(i));
    let before = members.map(|m| g.current(m).unwrap().clone());
    let (hist, pool) = (
        g.state.rules.history.clone(),
        g.state.rules.players[0].mana.clone(),
    );
    exec(&mut g, "cast 3");
    for (m, total) in members.into_iter().zip([2, 4]) {
        begin(&mut g, true);
        assert_eq!(g.req().reason, Reason::SacrificeCost);
        assert_restorable(&g);
        Driver::pick_object(&mut g, m);
        g.req();
        assert!(g.current(m).is_err());
        check(&g, &format!("mana 0=C:{total}"));
        g = restore_snapshot(&g, &g.snapshot().unwrap());
    }
    exec(&mut g, "finish_undo; req; restore");
    assert!(before.iter().all(|b| g.current(b.id).unwrap() == b));
    assert!(
        g.state.rules.players[0].mana == pool
            && g.state.rules.history == hist
            && g.state.rules.pending_triggers.is_empty()
            && g.state.rules.stack.is_empty()
    );

    // Ironworks reverses a sacrificed Treasure token.
    let mut g = setup(
        &[IRONWORKS, DRAGON],
        "any; 0B Krark-Clan Ironworks; 0H Rapacious Dragon; 0H Colossal Dreadmaw; 0B Mountain*5; libs Forest*4",
    );
    exec(&mut g, "play 1 pay=3,4,5,6,7 check");
    let tok = g
        .state
        .rules
        .objects
        .values()
        .find(|r| g.state.rules.tokens.contains_key(&r.id.card))
        .unwrap()
        .clone();
    let hist = g.state.rules.history.clone();
    exec(&mut g, "cast 2");
    begin(&mut g, true);
    assert_eq!(g.req().reason, Reason::SacrificeCost);
    Driver::pick_object(&mut g, tok.id);
    exec(&mut g, "req; restore");
    assert!(g.current(tok.id).is_err());
    check(&g, "mana 0=C:2");
    exec(&mut g, "finish_undo; req; restore");
    assert!(g.current(tok.id).unwrap() == &tok && g.state.rules.history == hist);

    // Phyrexian Altar restores sacrificed creature even after paid color choice.
    let mut g = setup(
        &[PHYREXIAN_ALTAR, DRAGON],
        "any; 0B Phyrexian Altar; 0B Grizzly Bears; 0H Rapacious Dragon; libs Forest*4",
    );
    let (bears, before) = (g.obj(1), g.current(g.obj(1)).unwrap().clone());
    exec(&mut g, "cast 2");
    begin(&mut g, true);
    exec(&mut g, "pickc 1; col G; req");
    check(&g, "mana 0=G:1");
    assert!(g.current(bears).is_err());
    exec(&mut g, "finish_undo; req; restore");
    assert_eq!(g.current(bears).unwrap(), &before);

    // Skirk Prospector rechecks control, subtype, phase-out, and owner concession.
    let mut g = setup(
        &[PROSPECTOR],
        "any; 0B Skirk Prospector; 1>0B Skirk Prospector; 2B Skirk Prospector; 0B Grizzly Bears; libs Forest*4",
    );
    let [src, stolen] = [0, 1].map(|i| g.obj(i));
    begin(&mut g, false);
    assert_eq!(
        g.req().candidates,
        [src, stolen].map(|object| Candidate::Object { object })
    );
    assert_restorable(&g);
    let mut paid = g.fork();
    exec(&mut paid, "pickc 1; req; restore");
    check(&paid, "mana 0=R:1; zone 1=G1");
    let mut phased = g.fork();
    phased.phase_out_permanents(&[stolen]).unwrap();
    assert_eq!(phased.req().candidates, [Candidate::Object { object: src }]);
    exec(&mut g, "concede 1");
    assert_eq!(g.req().candidates, [Candidate::Object { object: src }]);
    exec(&mut g, "pickc 0; req; restore");
    check(&g, "mana 0=R:1");
}

/// CR 614.6, 701.21a, 734.1: all three exile-redirect kinds pay the sacrifice, suppress death
/// triggers, reject forged receipts/aliases/ledgers/changed-members, and reverse cleanly.
#[test]
fn chosen_sacrifice_restores_each_exile_redirect() {
    for (route, rec, extra, prep) in [
        (
            0,
            crate::move_replacements::RIP,
            "0B Colossal Dreadmaw; 1B Rest in Peace",
            "",
        ),
        (
            1,
            SPRAY,
            "0B Colossal Dreadmaw; 0H Magma Spray; 0B Mountain",
            "play 4 t=3 pay=5 check",
        ),
        (
            2,
            ZOMBIE,
            "0G Dregscape Zombie; 0B Swamp",
            "use 3 pay=4 check",
        ),
    ] {
        let mut g = setup(
            &[ASHNODS_ALTAR, DRAGON, ARTIST, rec],
            &format!(
                "any; 0B Ashnod's Altar; 0H Rapacious Dragon; 0B Blood Artist; {extra}; libs Forest*4"
            ),
        );
        exec(&mut g, prep);
        let member = g.obj(3);
        let (before, alias, hist) = (
            g.current(member).unwrap().clone(),
            g.stored_handle_for(PlayerId(0), member).unwrap(),
            g.state.rules.history.clone(),
        );
        exec(&mut g, "cast 1");
        begin(&mut g, true);
        g.actual_journal = Some(Box::default());
        exec(&mut g, "pickc 3; req");
        let j = g.actual_journal.take().unwrap();
        let mov = j
            .actuals
            .iter()
            .find_map(|r| match r.facet(FacetKind::Moved) {
                Some(Facet::Moved { change, .. }) if change.previous == member => {
                    assert!(matches!(
                        r.facet(FacetKind::ZoneAction),
                        Some(Facet::ZoneAction(ZoneAction::Sacrifice {
                            player: PlayerId(0)
                        }))
                    ));
                    Some(change)
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(mov.destination, Zone::Exile);
        let redir = &mov.redirect.as_ref().unwrap().applied;
        assert!(match route {
            0 => matches!(redir.as_slice(), [MoveReplacementKey::Static { .. }]),
            1 => matches!(redir.as_slice(), [MoveReplacementKey::Resolved { .. }]),
            _ => matches!(redir.as_slice(), [MoveReplacementKey::ExileOnLeave]),
        });
        assert!(g.state.rules.pending_triggers.is_empty());
        exec(&mut g, "recover");

        let snap: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        assert_eq!(
            snap["state"]["frame"]["cast"]["mana_activations"][0]["sacrifice_handles"][0],
            alias.to_string()
        );
        let forge = |edit: &dyn Fn(&mut serde_json::Value)| {
            let mut f = snap.clone();
            edit(&mut f["state"]["frame"]["cast"]["mana_activations"][0]);
            f["state_sha256"] = mtg_contracts::digest(&f["state"]).unwrap().into();
            Game::restore(g.prepared.as_ref().clone(), &f.to_string())
                .err()
                .expect("forged restored")
        };
        let other = g.stored_handle_for(PlayerId(0), g.obj(0)).unwrap();
        assert!(
            forge(&|r| r["sacrifice_handles"][0] = other.to_string().into())
                .contains("invalid retired mana sacrifice alias")
        );
        assert!(
            forge(&|r| {
                r["chosen_sacrifice"]
                    .as_object_mut()
                    .unwrap()
                    .remove("redirect");
            })
            .contains("invalid chosen sacrifice destination")
        );
        if route == 1 {
            for edit in [
                (|r: &mut serde_json::Value| {
                    r["chosen_sacrifice"]["object"] = r["source"]["object"].clone()
                }) as fn(&mut serde_json::Value),
                |r| r["chosen_sacrifice"]["object"]["incarnation"] = 99.into(),
                |r| r["chosen_sacrifice"]["event"]["member"] = 1.into(),
                |r| r["chosen_sacrifice"]["before"]["controller"] = 1.into(),
                |r| r["chosen_sacrifice"]["before"]["face_down"] = true.into(),
                |r| {
                    r.as_object_mut().unwrap().remove("chosen_sacrifice");
                },
                |r| r["chosen_sacrifice"]["unexpected"] = true.into(),
                |r| r["kept"] = true.into(),
            ] {
                forge(&edit);
            }
            let mut inv = g.fork();
            let Frame::Mana { cast } = &mut inv.state.rules.frame else {
                panic!()
            };
            let [row, sac] = cast.mana_activations[0].ledger.records.as_mut_slice() else {
                panic!()
            };
            assert!(matches!(sac.fact, HistoryFact::Sacrificed { .. }));
            let HistoryFact::Moved { to, .. } = &mut row.fact else {
                panic!()
            };
            *to = Some(Zone::Library { owner: PlayerId(0) });
            assert!(
                inv.validate_state()
                    .unwrap_err()
                    .contains("invalid chosen sacrifice destination")
            );

            let Frame::Mana { cast } = &g.state.rules.frame else {
                panic!()
            };
            let rec_obj = &cast.mana_activations[0];
            let mut chg = g.fork();
            chg.state.rules.objects.get_mut(&member.card).unwrap().zone =
                Zone::Hand { owner: PlayerId(0) };
            let cp = chg.state_digest().unwrap();
            let cause = BatchCause::ManaActivation {
                decision_id: g.state.rules.revision,
                player: PlayerId(0),
                source: rec_obj.source.object,
            };
            assert!(
                chg.commit(
                    ProposedEvent::ReverseManaActivation {
                        receipt: Box::new(rec_obj.clone())
                    },
                    cause
                )
                .unwrap_err()
                .contains("sacrificed mana member changed")
            );
            assert_eq!(chg.state_digest().unwrap(), cp);
        }

        exec(&mut g, "finish_undo; req; restore");
        assert!(
            g.current(member).unwrap() == &before
                && g.stored_handle_for(PlayerId(0), member).unwrap() == alias
                && g.state.rules.history == hist
        );
    }
}
