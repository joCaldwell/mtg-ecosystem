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
const PHALANX_TACTICS: &str = record!("9962a9cc-6e9f-461e-a9d3-8c28ec34caf1");
const IN_OKETRAS_NAME: &str = record!("f4a8756d-94df-40bc-a363-2938ada0a808");
const GRAVECRAWLER: &str = record!("09ff28b1-b6c9-48e6-b12e-2f0e644f709f");
const MARTIAL_COUP: &str = record!("2b7c4dab-e432-4b34-b058-3cec5c0d72df");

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

/// CR 608.2c: a spell's "other" set excludes the antecedent the reference
/// proof finds: its target, or the objects the instruction before acted on.
#[test]
fn spell_other_excludes_its_antecedent() {
    run_cases(&[
        (
            "phalanx tactics",
            &[PHALANX_TACTICS],
            "any; 0H Phalanx Tactics; 0B Plains*2; 0B Grizzly Bears*2; 1B Grizzly Bears; \
             libs Plains*4",
            "cast 0; t 3; pay 1,2; settle",
            "pt 3=4/3; pt 4=3/3; pt 5=2/2",
        ),
        (
            "in oketra's name",
            &[IN_OKETRAS_NAME, GRAVECRAWLER],
            "any; 0H In Oketra's Name; 0B Plains*2; 0B Gravecrawler; 0B Grizzly Bears; \
             1B Grizzly Bears; libs Plains*4",
            "cast 0; pay 1,2; settle",
            "pt 3=4/2; pt 4=3/3; pt 5=2/2",
        ),
        (
            "martial coup: CR 107.3a, 608.2c 'if X is 5 or more'",
            &[MARTIAL_COUP],
            "any; 0H Martial Coup*2; 0B Plains*13; 0B Grizzly Bears; 1B Grizzly Bears; libs Plains*4",
            "play 0 x=4 pay=2..=7; chk zone 15=B; chk tok 0=4; play 1 x=5 pay=8..=14",
            "zone 15=G0; zone 16=G1; tok 0=5",
        ),
    ]);
}
