//! Source exclusion ("another" / "other") in targets, board sets, resolution choices, and counts.
//! CR 109.1, 118.12, 201.5, 601.2c, 603.3d, 608.2b/d/h.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const MOGG: &str = record!("088a63d4-22d2-4061-8aef-2aa3fc348639");
const WAVECRASHER: &str = record!("30868d69-2ba3-4373-9d47-4bc8978f35d1");
const PILEDRIVER: &str = record!("4d74d12b-1ffb-482f-8bac-635a8d4d32e9");
const TORCH_COURIER: &str = record!("34e2d6eb-aad4-4776-872e-cebab3938aa0");
const MANIFOLD_KEY: &str = record!("370c37f7-2484-40e8-8fd9-c10cf6f5d5f2");
const GRAVITY_NEGATOR: &str = record!("18dcf3db-d6c6-4780-a931-546e71a3ae3f");

/// CR 109.1, 201.5, 608.2d/h: Torch Courier, Manifold Key, Gravity Negator (target before optional
/// payment), Shrieking Mogg (simultaneous tap group), Yarok's Wavecrasher, and Goblin Piledriver.
#[test]
fn source_exclusion_in_targets_choices_sets_and_counts() {
    // Torch Courier excludes self, sacrifices self, grants Haste.
    let mut g = setup(
        &[TORCH_COURIER],
        "empty; 0B Torch Courier; 0B Grizzly Bears",
    );
    exec(&mut g, "act 0");
    assert!(
        g.req()
            .index(&Candidate::Object { object: g.obj(0) })
            .is_none()
    );
    exec(&mut g, "t 1; settle");
    check(&g, "zone 0=G0; has_kw 1=haste");

    // Manifold Key excludes noncreature self, taps Sol Ring for {1}, untaps Sol Ring.
    let mut g = setup(&[MANIFOLD_KEY], "empty; 0B Manifold Key; 0B Sol Ring");
    exec(&mut g, "act 0");
    assert_eq!(g.req().objects_offered(), [g.obj(1)]);
    exec(&mut g, "t 1; pay 1");
    check(&g, "tap 1=y");
    exec(&mut g, "settle");
    check(&g, "tap 0=y; tap 1=n");

    // Gravity Negator: attack trigger targets other creature before optional {C} payment.
    for (flag, paid) in [("accept", true), ("decline", false)] {
        let mut g = setup(
            &[GRAVITY_NEGATOR],
            "empty; step=BeginCombat; 0B Gravity Negator; 0B Sol Ring; 1B Grizzly Bears",
        );
        let bears = g.obj(2);
        exec(&mut g, "atk 0->1");
        let d = g.req();
        assert!(matches!(d.reason, Reason::Targets { .. }) && d.objects_offered() == [bears]);
        check(&g, "tap 1=n");
        exec(&mut g, "recover; t 2; choice");
        assert_eq!(
            (g.req().player, g.req().reason),
            (PlayerId(0), Reason::OptionalEffect)
        );
        check(&g, "no_kw 2=flying");
        exec(&mut g, &format!("recover; flag {flag}"));
        if paid {
            exec(&mut g, "recover; pay 1");
        }
        exec(&mut g, "settle");
        check(
            &g,
            if paid {
                "tap 1=y; has_kw 2=flying"
            } else {
                "tap 1=n; no_kw 2=flying"
            },
        );
    }

    // Shrieking Mogg: taps all other creatures in one simultaneous group while staying untapped.
    let mut g = setup(
        &[MOGG],
        "empty; 0H Shrieking Mogg; 0B Llanowar Elves; 1B Colossal Dreadmaw; 0B Mountain*2",
    );
    g.actual_journal = Some(Box::default());
    exec(&mut g, "play 0 pay=3,4 check");
    check(&g, "zone 0=B; tap 0=n; tap 1=y; tap 2=y");
    let (elf, dread) = (g.obj(1), g.obj(2));
    let journal = g.actual_journal.take().unwrap();
    let grps: Vec<_> = journal
        .actuals
        .iter()
        .filter_map(|m| match m.facet(FacetKind::TapStatus) {
            Some(Facet::TapStatus {
                object,
                tapped: true,
                ..
            }) if *object == elf || *object == dread => m.group.as_ref(),
            _ => None,
        })
        .collect();
    assert_eq!(grps.len(), 2);
    assert_eq!(grps[0], grps[1]);

    // Yarok's Wavecrasher: offers only own other creatures (not self or opponent's Dreadmaw).
    let mut g = setup(
        &[WAVECRASHER],
        "empty; 0H Yarok's Wavecrasher; 0B Llanowar Elves; 0B Grizzly Bears; 1B Colossal Dreadmaw; 0B Island*4",
    );
    exec(&mut g, "play 0 pay=4,5,6,7 prio; choice");
    let d = g.req();
    assert_eq!(d.reason, Reason::ResolveObjectChoice);
    let offered = d.objects_offered();
    assert!(offered.len() == 2 && offered.contains(&g.obj(1)) && offered.contains(&g.obj(2)));
    exec(&mut g, "pickc 1; settle");
    check(&g, "zone 0=B; zone 1=H0; zone 2=B");

    // Goblin Piledriver: counts only other attacking Goblins.
    run_cases(&[
        (
            "two attacking Piledrivers each get +2/+0",
            &[PILEDRIVER],
            "empty; 0B Goblin Piledriver*2",
            "atk 0->1,1->1; settle_order",
            "pt 0=3/2; pt 1=3/2",
        ),
        (
            "single attacking Piledriver gets +0/+0",
            &[PILEDRIVER],
            "empty; 0B Goblin Piledriver*2",
            "atk 0->1; settle",
            "pt 0=1/2",
        ),
    ]);
}
