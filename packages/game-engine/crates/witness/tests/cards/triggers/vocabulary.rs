//! CR 400.7j, 508.1m, 601.2i, 603.12, 608.2h and 903.8: counted attacks, command-zone casts,
//! reflexive payment triggers, monarch, linked exile, linked abilities, amass, and GY permissions.
use super::*;
use mtg_witness::{check, exec, record, run, setup};

const INSIGNIA: &str = record!("979a5d92-1c67-4fa4-b932-638b0cc1adcd");
const FONT: &str = record!("755230c3-0b89-4123-bed4-2f7729daa859");
const INTELLIGENCE: &str = record!("464bfcdb-a82b-4573-92a4-c5e463724fbe");
const TY_LEE: &str = record!("3726b9a0-67cb-4f45-ab50-62db50f93568");
const REAVER: &str = record!("85643f9b-49ea-434b-9f27-c1431064345e");
const CREBAIN: &str = record!("9dd755a5-0bef-4bde-92fa-14ef2a1a1410");
const LIVES: &str = record!("84dc94b2-95fb-4d53-aaa2-191cb645639f");
const BANISHING_LIGHT: &str = record!("f28b21a6-f7ce-437a-8c5b-0423cb55cefb");
const OBLIVION_RING: &str = record!("bd9b9772-f5f9-4c6b-913e-7193bea5d0a7");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const PETRADON: &str = record!("ef2e711f-7362-4eed-8f91-f3d653e7f434");
const THORN: &str = record!("a7894a81-8c0a-4015-8bc1-2698cf5306d1");
const LABYRINTH: &str = record!("d565cd3d-68d4-4039-9e45-7e69e31d0ffb");
const SANCTUM: &str = record!("643ddf81-bbd3-4398-b5a7-1169c6e2b081");
const CRUSHER: &str = record!("597bce51-af89-4d13-9a97-667b4f4f4694");
const GHOSTLY_FLICKER: &str = record!("ad0070db-6454-41cb-861f-8f5b8fc2a3b8");
const GRAVECRAWLER: &str = record!("09ff28b1-b6c9-48e6-b12e-2f0e644f709f");
const ZUL_ASHUR: &str = record!("a7c6c9b3-91f2-4ecf-b2b0-b0edd96974d9");
const STAFF: &str = record!("0c4e2c90-c17b-42cc-b4d7-cf75970fbe90");
const BATS: &str = record!("0636b6c3-0662-420a-b30d-f0a14e7c512d");

pub(super) fn until_reason(game: &mut Game, reason: Reason<Rules>) -> Decision<Rules> {
    game.pass_until(|_, d| d.reason == reason)
}

/// Counted attacks (Military Intelligence), command-zone cast counts (Insignia + Font), and
/// reflexive payment trigger targeting a blocker only when paid (Ty Lee).
#[test]
fn attacks_command_casts_and_reflexive_payment() {
    // Below threshold (1 attacker) does not trigger; at threshold (2 across defenders) triggers once.
    for (atk, triggers) in [("1->1", false), ("1->1,2->2", true)] {
        let mut g = setup(
            &[INTELLIGENCE],
            "step=BeginCombat; 0B Military Intelligence; 0B Grizzly Bears*3; libs Island*6",
        );
        exec(&mut g, &format!("atk {atk}; req"));
        if triggers {
            assert!(matches!(&g.top().unwrap().kind,
                StackKind::Triggered { witness: TriggerEventWitness::AttackDeclared { player, attackers, per_defender: false, .. }, .. }
                    if *player == PlayerId(0) && attackers.len() == 2));
            exec(&mut g, "recover; settle");
            check(&g, "hand 0=1");
        } else {
            assert!(!triggered(&g));
            check(&g, "hand 0=0");
        }
    }

    // Commander's Insignia (+1/+1) and Font of Magic (-1 generic) track command-zone casts.
    let mut g = setup(
        &[INSIGNIA, FONT],
        "0C! Isamaru, Hound of Konda; 0B Commander's Insignia; 0B Font of Magic; \
         0B Grizzly Bears; 0H Murder; 0B Plains; libs Island*6",
    );
    let murder_generic = |g: &Game| {
        let o = g
            .observe_seat(0)
            .view
            .objects
            .into_iter()
            .find(|c| c.oracle_id == "938b4e2c-88d9-4637-bc00-e228920c9a78")
            .unwrap();
        g.quote_cast_cost(PlayerId(0), &o.handle, None)
            .unwrap()
            .generic
    };
    check(&g, "pt 3=2/2");
    assert_eq!(murder_generic(&g), 1.into());
    exec(&mut g, "play 0 pay=5 check");
    check(&g, "pt 3=3/3");
    assert_eq!(murder_generic(&g), 0.into());

    // Ty Lee: reflexive payment targets blocker only if {R} is paid.
    for pay in [true, false] {
        let mut g = setup(
            &[TY_LEE],
            "step=BeginCombat; 0B Ty Lee, Artful Acrobat; 1B Grizzly Bears; 0B Mountain; libs Island*6",
        );
        exec(&mut g, "atk 0->1; choice");
        assert!(g.top().unwrap().targets.is_empty());
        exec(&mut g, if pay { "opt y; pay 2" } else { "opt n" });
        if pay {
            let d = g.req();
            assert_eq!(d.objects_offered().len(), 2);
            exec(&mut g, "recover; pickc 1");
        }
        let blocks = g.pass_until(|_, d| d.reason == Reason::Blockers);
        assert_eq!(
            crate::evasion::offered(&g, &blocks)
                .get(&1)
                .is_some_and(|a| a.contains(&0)),
            !pay
        );
        g.checked_recoverable();
    }
}

/// Monarch draws on end step and transfers on combat damage through source-independent triggers.
#[test]
fn monarch_draws_and_transfers_through_source_independent_triggers() {
    let mut g = setup(
        &[THORN],
        "any; step=Main2; 0H Thorn of the Black Rose; 1B Grizzly Bears; 0B Swamp*4; libs Island*6",
    );
    check(&g, "monarch=-");
    exec(&mut g, "play 0 pay=2,3,4,5 check");
    check(&g, "monarch=0");
    drive(&mut g, &[], |g| g.top().is_ok_and(|e| e.source.is_none()));
    assert!(matches!(
        g.top().unwrap().kind,
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Rule { .. },
            ..
        }
    ));
    exec(&mut g, "recover; settle");
    check(&g, "hand 0=1");
    drive(&mut g, &[], |g| {
        g.state.rules.active == Some(PlayerId(1)) && g.turn().step == TurnStep::BeginningCombat
    });
    exec(&mut g, "atk 1->0");
    drive(&mut g, &[], |g| g.top().is_ok_and(|e| e.source.is_none()));
    check(&g, "monarch=0");
    exec(&mut g, "recover; settle");
    check(&g, "monarch=1");
}

/// Linked exile (Banishing Light one-shot duration vs Oblivion Ring and Petradon's separate LTB
/// trigger returning "the exiled cards") and per-object linked exile scoping (Ugin's Labyrinth &
/// Synod Sanctum).
#[test]
fn linked_exile_and_linked_abilities() {
    for (raw, name, separate) in [
        (BANISHING_LIGHT, "Banishing Light", false),
        (OBLIVION_RING, "Oblivion Ring", true),
    ] {
        for early in [false, true] {
            let mut g = setup(
                &[raw, NATURALIZE],
                &format!(
                    "any; 0H {name}; 1B Grizzly Bears; 0H Naturalize; 0B Forest; 0B Plains*3; 0B Forest; libs Island*6"
                ),
            );
            let orig_inc = g.obj(1).incarnation;
            exec(&mut g, "cast 0; pay 4,5,6; choice; pickc 1");
            if !early {
                exec(&mut g, "settle");
                check(&g, "zone 1=E");
            }
            exec(&mut g, "play 2 t=0 pay=3,7 check");
            if separate && early {
                check(&g, "zone 1=E");
                assert_eq!(g.obj(1).incarnation, orig_inc + 1);
            } else {
                check(&g, "zone 1=B; ctrl 1=1");
                assert_eq!(g.obj(1).incarnation, orig_inc + if early { 0 } else { 2 });
            }
        }
    }

    // Petradon exiles two target lands; when it dies both return to their owner.
    run(
        &[PETRADON],
        "any; 0H Petradon; 1B Forest; 1B Island; 0B Mountain*8; 0H Murder; 0B Swamp*3; libs Island*6",
        "cast 0; pay 3,4,5,6,7,8,9,10; choice; pickc 1,2; settle; chk zone 1=E; chk zone 2=E; play 11 t=0 pay=12,13,14 check; settle",
        "zone 0=G0; zone 1=B; zone 2=B; ctrl 1=1; ctrl 2=1",
    );

    // Ugin's Labyrinth: decline, imprint for {C}{C} (other Labyrinth still {C}), return, flicker breaks link.
    for (label, script, first_mana, second_mana, expected, links) in [
        (
            "decline",
            "land 0; choice; pick -; settle",
            "C:1",
            "C:2",
            "zone 1=H0",
            0,
        ),
        (
            "imprint_mana",
            "land 0; choice; pickc 1; settle",
            "C:2",
            "C:3",
            "zone 1=E",
            1,
        ),
        (
            "imprint_return",
            "land 0; choice; pickc 1; settle; act 0; settle",
            "",
            "",
            "zone 1=H0",
            0,
        ),
        (
            "flicker",
            "land 0; cast 3; pickc 0,4; pay 4,5,6; choice; pick -; choice; pickc 1; settle",
            "C:1",
            "C:2",
            "zone 1=E",
            0,
        ),
    ] {
        let mut g = run(
            &[LABYRINTH, CRUSHER, GHOSTLY_FLICKER],
            "any; 0H Ugin's Labyrinth; 0H Ulamog's Crusher; 0B Ugin's Labyrinth; 0H Ghostly Flicker; 0B Island*3; libs Island*6",
            script,
            expected,
        );
        assert_eq!(g.state.rules.linked_exile.len(), links, "{label}");
        if !first_mana.is_empty() {
            exec(&mut g, "mana 0; req");
            check(&g, &format!("mana 0={first_mana}"));
            exec(&mut g, "mana 2; req");
            check(&g, &format!("mana 0={second_mana}"));
            assert_restorable(&g);
        }
    }

    // Synod Sanctum exiles 0 or 2 permanents across turns; sacrifice returns only linked ones.
    for exiles in [0, 2] {
        let mut g = setup(
            &[SANCTUM],
            "any; 0B Synod Sanctum; 0B Grizzly Bears*2; 0B Island*6; libs Island*6",
        );
        for id in 1..=exiles {
            if id == 2 {
                exec(&mut g, "to_main 0");
            }
            exec(&mut g, &format!("use 0 t={id} check"));
            check(&g, &format!("zone {id}=E"));
        }
        exec(&mut g, "use 0.1 check");
        check(&g, "zone 1=B; zone 2=B; ctrl 1=0; ctrl 2=0");
    }
}

/// Amass chooses an Army at resolution and adds a second subtype; "you create [one or more]
/// tokens" triggers (CR 111.2); graveyard cast permissions (Gravecrawler and Zul Ashur grant).
#[test]
fn amass_token_triggers_and_graveyard_cast_permissions() {
    // The Staff's own Spirit triggers it (grouped) and Mirkwood Bats (any-of with a sacrifice).
    run(
        &[STAFF, BATS],
        "any; 0H Staff of the Storyteller; 0B Mirkwood Bats; 0B Plains*2; libs Island*6",
        "cast 0; pay 2,3; settle_order",
        "tok 0=1; ctr 0:story=1; life 1=39",
    );
    // CR 111.13: Hatut's resolving spell copy becomes a token without being created.
    run(
        &[STAFF, record!("92ac307e-6531-4465-8870-07988458f5d4")],
        "any; 0C! Isamaru, Hound of Konda; 0H Hatut Zeraze Strike Force; 0B Staff of the Storyteller; \
         1B Sol Ring; 2B Sol Ring; 0B Plains*5",
        "play 0 pay=5; play 1 pay=6..=9 prio; choice; t 3; choice; t 4; settle",
        "tok 0:Hatut Zeraze Strike Force=1; ctr 2:story=0",
    );
    let mut g = setup(
        &[REAVER, CREBAIN, LIVES],
        "0H Dunland Crebain; 0H Lazotep Reaver; 0B Parallel Lives; 0B Swamp*5; libs Island*6",
    );
    exec(&mut g, "cast 0; pay 3,4,5; choice");
    let armies = g.req().objects_offered();
    assert_eq!(armies.len(), 2);
    assert!(g.top().unwrap().targets.is_empty());
    exec(&mut g, "recover; pick 0; settle");
    let c = g.characteristics(armies[0]).unwrap();
    assert!(c.has_subtype("Army") && c.has_subtype("Orc") && c.power == Some(2.into()));
    assert!(g.current(armies[1]).is_err());
    exec(&mut g, "cast 1; pay 6,7; settle");
    let c = g.characteristics(armies[0]).unwrap();
    assert!(
        c.has_subtype("Army")
            && c.has_subtype("Orc")
            && c.has_subtype("Zombie")
            && c.power == Some(3.into())
    );
    assert_eq!(g.state.rules.tokens.len(), 2);

    // Gravecrawler self-permission vs Zul Ashur granting Lazotep Reaver from graveyard.
    let mut g = setup(
        &[GRAVECRAWLER, ZUL_ASHUR, REAVER],
        "0B Zul Ashur, Lich Lord; 0G Lazotep Reaver; 0G Gravecrawler; 0B Swamp*3; libs Island*6",
    );
    check(&g, "can_cast 1=n; can_cast 2=y");
    exec(
        &mut g,
        "act 0; pickc 1; settle; cast 1; pay 3,4; recover; settle; play 2 pay=5 check",
    );
    check(&g, "zone 1=B; zone 2=B");
}
