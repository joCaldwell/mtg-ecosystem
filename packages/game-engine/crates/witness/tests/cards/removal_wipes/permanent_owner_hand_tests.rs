//! Owner-hand permanent bounce (Regress/Disperse): new incarnation, stale target rejection,
//! commander hand-vs-command choice, and profile feature guards. CR 500.3/7, 608.2b, 903.9b.
use super::*;
use mtg_core::testkit::{Feature, ProfileError};
use mtg_witness::{check, exec, setup};

/// CR 608.2b, 903.9b: Regress bounces borrowed permanents to owner's hand with new incarnation
/// (rejecting both old & hand IDs); Disperse prompts commander owner for hand vs command zone;
/// Hosting & Search profile guards reject `PermanentOwnerHandMoveV1`.
#[test]
fn permanent_owner_hand_bounce_commander_choice_and_profile_guards() {
    let catalog = FixtureCatalog::Witness.get();
    for name in ["Regress", "Disperse"] {
        assert!(
            catalog
                .definitions
                .iter()
                .find(|d| d.name == name)
                .unwrap()
                .capabilities
                .contains(&Capability::PermanentOwnerHandMoveV1)
        );
    }

    for name in ["Island", "Sol Ring"] {
        let mut g = setup(
            &[],
            &format!("1>2B {name}; 0H Regress; 0B Island*3; 0H Regress"),
        );
        let old = g.obj(0);
        exec(&mut g, "play 1 t=0 pay=2,3,4 prio");
        let stack = g.top().unwrap().id;
        exec(&mut g, "settle");
        assert!(g.trace().diagnostics().any(|e| matches!(e, Event::SpellCompleted { stack_id, resolved: true } if *stack_id == stack)));
        let new_id = g.obj(0);
        assert!(new_id != old && g.current(old).is_err());
        check(&g, "zone 0=H1; ctrl 0=1");

        // Second Regress rejects both retired battlefield ID and new hand ID without state drift.
        exec(&mut g, "cast 5");
        let d = g.req();
        assert!(matches!(d.reason, Reason::Targets { .. }));
        let before = g.snapshot().unwrap();
        for bad in [old, new_id] {
            assert!(g.respond(d.player, d.id, d.targets(vec![bad])).is_err());
            assert_eq!(g.snapshot().unwrap(), before);
        }
    }

    for (flag, expected_zone) in [("dest", "H1"), ("cmd", "C1")] {
        let mut g = setup(&[], "1B! Isamaru, Hound of Konda; 0H Disperse; 0B Island*2");
        exec(&mut g, "play 1 t=0 pay=2,3 prio");
        let stack = g.top().unwrap().id;
        exec(&mut g, "choice");
        let d = g.req();
        assert_eq!(d.player, PlayerId(1));
        assert!(matches!(d.reason, Reason::CommanderReturn { .. }));
        exec(&mut g, &format!("flag {flag}; settle"));
        assert!(g.trace().diagnostics().any(|e| matches!(e, Event::SpellCompleted { stack_id, resolved: true } if *stack_id == stack)));
        check(&g, &format!("zone 0={expected_zone}"));
    }

    for feature in [Feature::Hosting, Feature::Search] {
        let mut profile = match_profile("commander-foundations-v1").unwrap().clone();
        profile.hosted = feature == Feature::Hosting;
        profile.search = feature == Feature::Search;
        assert!(matches!(
            profile.validate_requested_features(catalog),
            Err(ProfileError::UnreviewedCapabilities { feature: actual, capabilities })
                if actual == feature && capabilities.contains(&Capability::PermanentOwnerHandMoveV1)
        ));
    }
}
