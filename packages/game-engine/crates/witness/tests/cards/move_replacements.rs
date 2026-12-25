//! Move replacement effects, lineage receipts, privacy, and competing replacement order.
//! CR 400.6, 614.5-6, 616.1, 701.8, 702.27a, 702.84a, 716.3d, 903.9.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, setup};

pub(super) const RIP: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
const CAPSIZE: &str = record!("77637eff-2963-4402-88f3-ca346f762fc8");
const DREGSCAPE_ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");

fn pick_destination(g: &mut Game, destination: Zone) {
    let d = g.req();
    assert!(matches!(d.reason, Reason::Replacement { .. }), "{d:?}");
    let offered = d.candidates.iter().find(|candidate| {
        matches!(candidate, Candidate::Replacement {
            choice: ReplacementOption::Move { destination: to, grants_play: false, .. },
        } if *to == destination)
    });
    g.reply(&d, d.pick_one(offered.unwrap()).unwrap());
}

/// CR 614.6, 701.8: Rest in Peace exiles graveyards, replaces noncreature destruction with
/// recorded lineage, and redirects mill without leaking hidden library order.
#[test]
fn rest_in_peace_exiles_replaces_departures_and_keeps_mill_private() {
    let mut g = setup(
        &[RIP],
        "any; 0H Rest in Peace; 0B Plains*2; 0G Grizzly Bears; 1G Sol Ring; 1B Sol Ring; libs Island*5",
    );
    exec(&mut g, "play 0 pay=1,2 check");
    check(&g, "zone 3=E; zone 4=E");
    let (rip, ring) = (g.obj(0), g.obj(5));
    g.actual_journal = Some(Box::default());
    g.commit_batch(
        BatchCause::Fixture,
        EventGroup::Occurrence {
            proposed: ProposedEvent::DestroyPermanent { object: ring },
        },
    )
    .unwrap();
    let journal = g.actual_journal.take().unwrap();
    let dep = journal
        .actuals
        .iter()
        .find(|a| a.departure().is_some())
        .unwrap();
    let mov = dep.zone_change().unwrap();
    assert_eq!((mov.previous, mov.destination), (ring, Zone::Exile));
    assert!(matches!(
        mov.redirect.as_ref().unwrap().applied.as_slice(),
        [key] if key.as_static() == Some(mtg_core::StaticKey::printed(rip, 0))
    ));
    assert_eq!(
        dep.lineage.as_ref().unwrap().applied,
        mov.redirect.as_ref().unwrap().applied
    );
    g.validate_state().unwrap();

    // Redirected mill retains lineage and hides source library order from both seats.
    let views = [["Sol Ring", "Grizzly Bears"], ["Grizzly Bears", "Sol Ring"]].map(|lib| {
        let mut g = setup(
            &[RIP],
            &format!("any; empty; 0B Rest in Peace; 1L {}; 1L {}", lib[0], lib[1]),
        );
        let cards = g.library_prefix(PlayerId(1), &2.into()).unwrap();
        g.commit_batch(
            BatchCause::Fixture,
            EventGroup::Occurrence {
                proposed: ProposedEvent::Mill {
                    player: PlayerId(1),
                    count: 2.into(),
                    cards,
                },
            },
        )
        .unwrap();
        g.refresh_visibility().unwrap();
        [0, 1].map(|seat| {
            let obs = g.observe_seat(seat);
            assert_eq!(obs.view.players[1].exile.len(), 2);
            obs
        })
    });
    assert_eq!(views[0], views[1]);
}

/// CR 616.1, 702.27a, 702.84a, 903.9: competing move replacements (buyback vs RIP with forged
/// offer rejection; unearthed commander vs command-zone replacement under either order).
#[test]
fn competing_move_replacements_order_and_forged_offer_rejection() {
    for dest in [Zone::Hand { owner: PlayerId(0) }, Zone::Exile] {
        let mut g = setup(
            &[RIP, CAPSIZE],
            "any; 0H Capsize; 1B Rest in Peace; 1B Sol Ring; 0B Island*6; libs Island*5",
        );
        exec(
            &mut g,
            "cast 0; add_cost 0; t 2; pay 3,4,5,6,7,8; choice; restore",
        );
        assert_eq!(g.req().player, PlayerId(0));
        reject_forged(
            &g,
            |s| s["frame"]["order"]["request"]["choice"]["offer"]["member"] = 1.into(),
            "snapshot is not reachable",
        );
        pick_destination(&mut g, dest);
        exec(&mut g, "settle");
        assert_eq!(g.zone(g.obj(0)), Some(dest));
        check(&g, "zone 2=H1");
    }

    for first in [Zone::Exile, Zone::Command { owner: PlayerId(0) }] {
        let mut catalog = mtg_witness::catalog(&[DREGSCAPE_ZOMBIE]);
        let z = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == "Dregscape Zombie")
            .unwrap();
        z.characteristics.legendary = true;
        z.capabilities = z.requirements();
        let mut g = Board::from_catalog(catalog, "cap21-move")
            .card(
                "Dregscape Zombie",
                0,
                0,
                Zone::Graveyard { owner: PlayerId(0) },
            )
            .battlefield(0, "Swamp")
            .hand(0, "Unsummon")
            .battlefield(0, "Island")
            .commander(CardId(0))
            .libraries("Island", 5)
            .start();
        exec(&mut g, "use 0 pay=1 check");
        let unearthed = g.obj(0);
        exec(&mut g, "play 2 t=0 pay=3 prio; choice; restore");
        g.actual_journal = Some(Box::default());
        pick_destination(&mut g, first);
        let sba = g.next_choice();
        assert!(matches!(
            sba.reason,
            Reason::CommanderReturn {
                destination: Zone::Exile,
                ..
            }
        ));
        let journal = g.actual_journal.take().unwrap();
        let dep = journal
            .actuals
            .iter()
            .filter_map(Actual::zone_change)
            .find(|m| m.previous == unearthed)
            .unwrap();
        assert_eq!(dep.destination, Zone::Exile);
        let applied = &dep.redirect.as_ref().unwrap().applied;
        let (exiled, before) = applied.split_last().unwrap();
        assert!(matches!(exiled, ReplacementKey::Effect { .. }));
        let commander = ReplacementKey::Rule {
            rule: MoveRule::Commander,
        };
        let declined = if first == Zone::Exile { 0 } else { 1 };
        assert_eq!(before, &[commander][..declined]);
        assert_eq!(g.zone(dep.successor), Some(Zone::Exile));
        exec(&mut g, "restore; flag cmd; settle");
        check(&g, "zone 0=C0");
    }
}
