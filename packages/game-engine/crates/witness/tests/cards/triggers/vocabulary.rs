//! CR 400.7j, 508.1m, 601.2i, 603.8, 603.12, 608.2h and 903.8: counted attacks, command-zone casts,
//! state triggers, reflexive payment triggers, monarch, linked exile, linked abilities, amass, and GY permissions.
use super::*;
use mtg_witness::{exec, record, run_cases, setup};

const INSIGNIA: &str = record!("979a5d92-1c67-4fa4-b932-638b0cc1adcd");
const INTELLIGENCE: &str = record!("464bfcdb-a82b-4573-92a4-c5e463724fbe");
const TY_LEE: &str = record!("3726b9a0-67cb-4f45-ab50-62db50f93568");
const REAVER: &str = record!("85643f9b-49ea-434b-9f27-c1431064345e");
const CREBAIN: &str = record!("9dd755a5-0bef-4bde-92fa-14ef2a1a1410");
const LIVES: &str = record!("84dc94b2-95fb-4d53-aaa2-191cb645639f");
const BANISHING_LIGHT: &str = record!("f28b21a6-f7ce-437a-8c5b-0423cb55cefb");
const OBLIVION_RING: &str = record!("bd9b9772-f5f9-4c6b-913e-7193bea5d0a7");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const THORN: &str = record!("a7894a81-8c0a-4015-8bc1-2698cf5306d1");
const LABYRINTH: &str = record!("d565cd3d-68d4-4039-9e45-7e69e31d0ffb");
const CRUSHER: &str = record!("597bce51-af89-4d13-9a97-667b4f4f4694");
const GRAVECRAWLER: &str = record!("09ff28b1-b6c9-48e6-b12e-2f0e644f709f");
const ZUL_ASHUR: &str = record!("a7c6c9b3-91f2-4ecf-b2b0-b0edd96974d9");
const STAFF: &str = record!("0c4e2c90-c17b-42cc-b4d7-cf75970fbe90");
const BATS: &str = record!("0636b6c3-0662-420a-b30d-f0a14e7c512d");
const ENDREK: &str = record!("47a0079f-3544-45bc-a32a-bd93844c8c43");
const THRULL_CHAMPION: &str = record!("728f0a3f-722d-4936-ade8-31883499f56d");
const VIPER: &str = record!("8957f7c2-040c-4048-9f21-efa7c97682b7");
const SCULLER: &str = record!("51b55057-8b14-4277-894b-4813b4f7eb39");
const PRINCESS: &str = record!("70d52457-1867-482c-ba7a-1f7dacc4514f");
const SKYCLAVE: &str = record!("d90af00a-d322-4265-9954-7b1e80702e18");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");

#[test]
fn trigger_vocabulary_monarch_linked_exile_amass_and_gy_permissions() {
    run_cases(&[
        (
            "CR 603.10a: a copied leaves trigger keeps its links",
            &[
                record!("87bc0b1f-49ef-4c06-9049-2c148b467882"),
                OBLIVION_RING,
                NATURALIZE,
            ],
            "any; 0B Oblivion Ring; 0H Copy Enchantment; 0B Grizzly Bears; 0H Naturalize; 0B Island*3; 0B Forest*2; libs Island*8",
            "cast 1; pay 4..=6; choice; pickc 0; choice; pickc 2; settle; chk zone 2=E; play 3 t=1 pay=7,8; recover",
            "zone 2=B",
        ),
        (
            "military intelligence triggers once when two creatures attack across defenders",
            &[INTELLIGENCE],
            "step=BeginCombat; 0B Military Intelligence; 0B Grizzly Bears*3; libs Island*6",
            "atk 1->1,2->2; req; recover; settle",
            "hand 0=1",
        ),
        (
            "commander's insignia tracks command-zone casts",
            &[INSIGNIA],
            "0C! Isamaru, Hound of Konda; 0B Commander's Insignia; 0B Grizzly Bears; 0B Plains; libs Island*6",
            "chk pt 2=2/2; play 0 pay=3 check",
            "pt 2=3/3",
        ),
        (
            "banishing light removed before ETB resolves leaves target on battlefield",
            &[BANISHING_LIGHT, NATURALIZE],
            "any; 0H Banishing Light; 1B Grizzly Bears; 0H Naturalize; 0B Forest; 0B Plains*3; 0B Forest; libs Island*6",
            "cast 0; pay 4,5,6; choice; pickc 1; play 2 t=0 pay=3,7 check",
            "zone 1=B; ctrl 1=1",
        ),
        (
            "oblivion ring removed before ETB resolves exiles target permanently",
            &[OBLIVION_RING, NATURALIZE],
            "any; 0H Oblivion Ring; 1B Grizzly Bears; 0H Naturalize; 0B Forest; 0B Plains*3; 0B Forest; libs Island*6",
            "cast 0; pay 4,5,6; choice; pickc 1; play 2 t=0 pay=3,7 check",
            "zone 1=E",
        ),
        (
            "tidehollow sculler exiles the chosen card and returns it when it leaves (CR 607.2a)",
            &[SCULLER, MURDER],
            "any; 0H Tidehollow Sculler; 0H Murder; 1H Grizzly Bears; 1H Island; 0B Plains; 0B Swamp*4; libs Island*6",
            "cast 0; pay 4,5; choice; pickp 1; choice; pickc 2; settle; chk zone 2=E; play 1 t=0 pay=6,7,8 check",
            "zone 0=G0; zone 2=H1",
        ),
        (
            "skyclave apparition's exiled card gives its owner a token of its mana value (CR 607.2a, 108.3)",
            &[SKYCLAVE, BANISHING_LIGHT, MURDER],
            "any; 0H Skyclave Apparition; 3>1B Banishing Light; 0H Murder; 0B Plains*3; 0B Swamp*3; libs Island*6",
            "cast 0; pay 3..=5; choice; pickc 1; settle; chk zone 1=E; play 2 t=0 pay=6..=8 check",
            "zone 1=E; tok 3=1; pt T0=3/3; tok 0=0; tok 1=0",
        ),
        (
            "skyclave apparition gone before its first trigger resolves: exiled for good, no token",
            &[SKYCLAVE, BANISHING_LIGHT, MURDER],
            "any; 0H Skyclave Apparition; 1B Banishing Light; 0H Murder; 0B Plains*3; 0B Swamp*3; libs Island*6",
            "cast 0; pay 3..=5; choice; pickc 1; play 2 t=0 pay=6..=8 check",
            "zone 0=G0; zone 1=E; tok 0=0; tok 1=0",
        ),
        (
            "the princess takes flight: chapter I exiles, chapter III returns it to its owner (CR 715.2)",
            &[PRINCESS],
            "0H The Princess Takes Flight; 1B Grizzly Bears; 0B Plains*3; libs Island*6",
            "cast 0; pay 2,3,4; choice; pickc 1; settle; chk zone 1=E; to_main 0; settle; to_main 0; settle",
            "zone 1=B; ctrl 1=1; zone 0=G0",
        ),
        (
            "ugin's labyrinth imprints for {C}{C} and returns the imprinted card",
            &[LABYRINTH, CRUSHER],
            "any; 0H Ugin's Labyrinth; 0H Ulamog's Crusher; 0B Ugin's Labyrinth; libs Island*6",
            "land 0; choice; pickc 1; settle; chk zone 1=E; mana 0; req; chk mana 0=C:2; mana 2; req; chk mana 0=C:3; to_main 0; act 0; settle",
            "zone 1=H0",
        ),
        (
            "staff of the storyteller and mirkwood bats trigger on token creation",
            &[STAFF, BATS],
            "any; 0H Staff of the Storyteller; 0B Mirkwood Bats; 0B Plains*2; libs Island*6",
            "cast 0; pay 2,3; settle_order",
            "tok 0=1; ctr 0:story=1; life 1=39",
        ),
        (
            "endrek sahr's state trigger fires once while stacked, then resolves (CR 603.8)",
            &[ENDREK, THRULL_CHAMPION, VIPER],
            "0B Endrek Sahr, Master Breeder; 0B Thrull Champion*5; 0B Forest*4; 0H Ambush Viper*2; libs Island*6",
            "cast 10; pay 6,7; pass 4; req; chk tok 0=2; chk stack=2; cast 11; pay 8,9; pass 4; req; chk tok 0=4; chk stack=3; restore; settle",
            "zone 0=G0; stack=0",
        ),
        (
            "gravecrawler self-permission and zul ashur graveyard grant",
            &[GRAVECRAWLER, ZUL_ASHUR, REAVER],
            "0B Zul Ashur, Lich Lord; 0G Lazotep Reaver; 0G Gravecrawler; 0B Swamp*3; libs Island*6",
            "chk can_cast 1=n; chk can_cast 2=y; act 0; pickc 1; settle; cast 1; pay 3,4; recover; settle; play 2 pay=5 check",
            "zone 1=B; zone 2=B",
        ),
    ]);

    // Ty Lee: reflexive payment stops blocker only when paid.
    let mut g = setup(
        &[TY_LEE],
        "step=BeginCombat; 0B Ty Lee, Artful Acrobat; 1B Grizzly Bears; 0B Mountain; libs Island*6",
    );
    exec(&mut g, "atk 0->1; choice; opt y; pay 2; recover; pickc 1");
    let blocks = g.pass_until(|_, d| d.reason == Reason::Blockers);
    assert!(!crate::evasion::offered(&g, &blocks).contains_key(&1));

    // Monarch draws on end step and transfers on combat damage.
    let mut g = setup(
        &[THORN],
        "any; step=Main2; 0H Thorn of the Black Rose; 1B Grizzly Bears*2; 0B Swamp*4; libs Island*6",
    );
    exec(&mut g, "play 0 pay=3,4,5,6 check; chk monarch=0");
    drive(&mut g, &[], |g| g.top().is_ok_and(|e| e.source.is_none()));
    exec(&mut g, "recover; settle; chk hand 0=1");
    drive(&mut g, &[], |g| {
        g.state.rules.active == Some(PlayerId(1)) && g.turn().step == TurnStep::BeginningCombat
    });
    // CR 603.3b, 726.2: one player's two creatures make the same trigger twice, so no order is asked.
    exec(
        &mut g,
        "atk 1->0,2->0; blk -; to_pending; req; chk stack=2; recover; settle; chk monarch=1",
    );
    // Master Thief dies in combat, so the Cathodion it took would make seat 2 the monarch.
    let mut g = setup(
        &[
            record!("a32b8502-7427-48a5-a880-14516ff2fe77"),
            record!("fcd4f816-2de1-4b30-82fb-cb87f45747ea"),
            record!("9684447a-5955-4bc7-8ad0-8bb8b316873b"), // Throne of the High City
        ],
        "any; 0H Master Thief; 2B Cathodion; 0B Grizzly Bears; 1B Throne of the High City; 1B Mountain*4; 1B Colossal Dreadmaw; 0B Island*4; libs Forest*12",
    );
    exec(
        &mut g,
        "play 0 pay=9..=12 prio; to_choice; t 1; settle; to_main 1; use 3 pay=4..=7 prio; settle; chk monarch=1; to_main 0; \
         atk 0->1,1->1,2->1; blk 8->0; to_pending; req; chk reason=1:OrderTriggers",
    );

    // Amass chooses an Army at resolution and adds a second subtype.
    let mut g = setup(
        &[REAVER, CREBAIN, LIVES],
        "0H Dunland Crebain; 0H Lazotep Reaver; 0B Parallel Lives; 0B Swamp*5; libs Island*6",
    );
    exec(&mut g, "cast 0; pay 3,4,5; choice");
    let armies = g.req().objects_offered();
    assert_eq!(armies.len(), 2);
    exec(&mut g, "recover; pick 0; settle");
    let c = g.characteristics(armies[0]).unwrap();
    assert!(
        c.has_subtype("Army")
            && c.has_subtype("Orc")
            && c.power == Some(2.into())
            && g.current(armies[1]).is_err()
    );
    exec(&mut g, "cast 1; pay 6,7; settle");
    let c = g.characteristics(armies[0]).unwrap();
    assert!(
        c.has_subtype("Army")
            && c.has_subtype("Orc")
            && c.has_subtype("Zombie")
            && c.power == Some(3.into())
    );
}
