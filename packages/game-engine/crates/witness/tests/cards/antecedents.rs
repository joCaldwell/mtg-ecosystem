//! Pronoun antecedents and a spell's stack mana value (CR 202.3e, 603.10a, 608.2b/h, 509.3d).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, run_cases, setup};

const MIRRORWEAVE: &str = record!("026b7221-0caf-4c8b-8c1b-e7de836797b7");
const VRESTIN: &str = record!("1db6a042-303e-4b76-bb6c-63df846fd6c9");
const VOHAR: &str = record!("4380df08-7be4-48ca-9783-d644fd2ea27d");
const SELF_DESTRUCT: &str = record!("98bf6311-bc9b-4bf8-ac83-c041973b86d0");
const RETHINK: &str = record!("ede61683-fa78-4103-8248-e0e64162ed49");
const BOLT: &str = record!("4457ed35-7c10-48c8-9776-456485fdf070");
const PIKER: &str = record!("50608184-90d3-43d2-a221-deb186c78323");
const RAPPORT: &str = record!("7121b877-d262-4627-acd8-a159f8a779b1");
const KIRIN: &str = record!("31d572b8-2c5e-4819-b2a6-e7ef90872d9e");
const PLAGUE: &str = record!("91cac048-90ca-41bc-9177-56c78453c4a2");
const VIGILANTE: &str = record!("31c77036-8627-476a-996b-2a6b005c9e12");
const LAMPREY: &str = record!("f5b374d8-bf22-44f7-a18a-18c096a84640");
const SOWER: &str = record!("e5cc1492-c9cc-48f0-8c11-02ead883675c");
const DISPATCH: &str = record!("133c99c0-3652-410f-8100-68015a47af9f");
const HASTE_MAGIC: &str = record!("5249dd0d-3bda-452e-ac6e-774c0ebc2e41");
const YGGDRASIL: &str = record!("7617a6f7-c83b-4ee5-a681-c7e164456526");
const NORTHAMPTON_FARM: &str = record!("e05f1a43-16ce-4e88-b0ad-2202efb25516");
const SAFE_HAVEN: &str = record!("8f7f4061-8998-40e9-b980-c63f27e7a5cd");
const WORMFANG_BEHEMOTH: &str = record!("77a000de-76d9-44f8-9789-875aa9f576e7");
const SCARAB_GOD: &str = record!("c75e55f2-fd6c-4816-9d96-21eeb8369aff");
const CLEAVER_SKAAB: &str = record!("9fa66e03-7b20-43f6-8c53-1ce18169c382");
const FELDON: &str = record!("be094704-5232-4b10-beeb-aa9bbfae063d");
const LEYLINE_OF_THE_VOID: &str = record!("f4e32fc1-1b8d-441e-8e76-71f19f98e925");
const JACE_BELEREN: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const DECREE_OF_PAIN: &str = record!("932668fa-d6e3-41c0-ad0c-8e0a00e68d11");
const ZERO_POINT_BALLAD: &str = record!(witness_only "835abd35-27ea-45fe-b55d-25081c57bd4a");
const CORPSE_COBBLE: &str = record!(witness_only "5b0b6c8f-472a-4ee2-8368-3b17a2df498d");
const BLIGHTNING: &str = record!(witness_only "a6496440-dc0c-4d9b-bf37-f537b6f0187b");
const ULTIMATE_NULLIFICATION: &str = record!(witness_only "2fe0ebf5-52ed-4e92-9b93-81e9ae564439");
const PERMEATING_MASS: &str = record!("5e719329-612e-4ad5-ac95-6eb5328738ab");
const UNIVERSAL_AUTOMATON: &str = record!("d50b1d2e-1825-432a-ab73-068fdc356f50");

#[test]
fn predators_rapport_uses_current_stats_of_the_still_legal_target() {
    for (response, mana, life) in [
        ("Giant Growth", "Forest", "life 0=50"),
        ("Unsummon", "Island", "life 0=40"),
    ] {
        let mut g = setup(
            &[RAPPORT],
            &format!(
                "any; 0H Predator's Rapport; 0B Forest*3; 0B Grizzly Bears; 1B Grizzly Bears; \
                      0H {response}; 0B {mana}; libs Forest*4"
            ),
        );
        exec(&mut g, "cast 0");
        assert_eq!(g.req().candidates, [Candidate::Object { object: g.obj(4) }]);
        exec(&mut g, "t 4; pay 1,2,3; play 6 t=4 pay=7 check");
        check(&g, life);
    }
}

#[test]
fn arcane_x_and_the_identity_of_the_blocking_creature() {
    let mut g = setup(
        &[KIRIN, PLAGUE],
        "0B Bounteous Kirin; 0H Swallowing Plague; 0B Swamp*4; 1B Grizzly Bears; libs Swamp*4",
    );
    exec(&mut g, "cast 1");
    exec(
        &mut g,
        "chk reason=0:AnnounceX; x 2; t 6; pay 2,3,4,5; choice; opt y; settle",
    );
    check(&g, "life 0=46; zone 6=G1");

    for (raw, name, ending) in [
        (
            VIGILANTE,
            "Somberwald Vigilante",
            "dmg 1=1; ctr 1:-1=0; life 0=40; life 1=40",
        ),
        (
            LAMPREY,
            "Quagmire Lamprey",
            "dmg 1=0; ctr 1:-1=1; life 0=40; life 1=40",
        ),
        (
            SOWER,
            "Gloom Sower",
            "dmg 1=0; ctr 1:-1=0; life 0=42; life 1=38",
        ),
    ] {
        let g = run(
            &[raw],
            &format!("step=BeginCombat; 0B {name}; 1B Grizzly Bears; libs Plains*4"),
            "atk 0->1; blk 1->0; settle",
            ending,
        );
        check(&g, "step=Blockers; dmg 0=0; ctr 0:-1=0");
    }
}

#[test]
fn a_later_paragraph_names_an_earlier_target_or_the_latest_object() {
    run_cases(&[
        (
            "\"that creature's controller\" is the tapped creature's after the Aura moved",
            &[
                record!("33a6d78a-a3c7-44f1-8ce9-d6632123fec1"),
                record!("445c46d1-b571-4fe9-92cc-2873242d748f"),
            ],
            "any; 0H Insolence; 0B Mountain*3; 1B Grizzly Bears; 2B Grizzly Bears; 0H Aura Finesse; 0B Island; libs Island*8",
            "play 0 t=4 pay=1,2,3; to_main 1; atk 4->3; pass 3; cast 6; t 0,5; pay 7; settle",
            "attach 0=5; life 1=38; life 2=40",
        ),
        (
            "\"its controller\" is whoever cast the spell that targeted frost titan",
            &[record!("4c5a2443-a038-44d3-83a4-5e9a6db7b1a7")],
            "any; 0B Frost Titan; 1H Unsummon*2; 1B Island*4; libs Island*8",
            "to_main 1; play 1 t=0 pay=3 prio; to_choice; opt n; settle; chk zone 1=G1; chk zone 0=B; cast 2; t 0; pay 4; to_choice; opt y; pay 5,6; settle",
            "zone 0=H0; zone 2=G1",
        ),
        (
            // CR 603.4: checked on entry and again as the ability resolves.
            "valakut counts the Mountains besides the one that entered, even once that one is gone",
            &[
                record!("1bc44216-4e06-4f66-89b7-5c327004604e"),
                record!("77637eff-2963-4402-88f3-ca346f762fc8"),
            ],
            "any; 0H Mountain*2; 0B Valakut, the Molten Pinnacle; 0B Mountain*4; 0H Capsize; 0B Island*3; libs Island*8",
            "land 0; chk stack=0; to_main 1; to_main 0; land 1; t p1; cast 7; add_cost -; t 1; pay 8,9,10; pass 4; req; chk zone 1=H0; to_choice; opt y; settle",
            "life 1=37",
        ),
        (
            "\"any other target\" is a player or a permanent besides the first",
            &[record!("f1c26b25-371e-4fbf-a43d-7fd59a364d3a")],
            "any; 0H Arc Trail; 0B Mountain*3; 1B Grizzly Bears; libs Island*8",
            "cast 0; t p1,4; pay 1,2,3; settle",
            "life 1=38; dmg 4=1",
        ),
        (
            "willbreaker takes the creature its controller's spell targeted",
            &[record!(witness_only "7c365041-806f-42d6-a2ff-40e20dd8e9f0")],
            "any; 0B Willbreaker; 0H Giant Growth; 1B Grizzly Bears; 0B Forest; libs Island*8",
            "cast 1; t 2; pay 3; chk stack=2; recover; settle; recover",
            "ctrl 2=0; pt 2=5/5",
        ),
        (
            // CR 400.7e, 708.2a: the card in the graveyard, not the 2/2.
            "\"it's an instant card\" asks the card a face-down creature was",
            &[record!(witness_only "214cfbc8-369e-4035-9b65-80d0e0024889")],
            "any; 0B Cryptic Pursuit; 0H Lightning Bolt; 0B Mountain; 0H Murder; 0B Swamp*3; libs Murder*8",
            "play 1 t=p1 pay=2; settle; chk face_down 7=y; play 3 t=7 pay=4,5,6; settle; recover",
            "zone 7=E",
        ),
        (
            // CR 603.7c: the blocker, even after the enchanted creature died.
            "venom destroys the other creature at end of combat",
            &[record!("ee55ca31-73f3-4e9d-8373-0a44009a25bd")],
            "any; 0H Venom; 0B Forest*3; 0B Grizzly Bears; 1B Colossal Dreadmaw; libs Island*8",
            "cast 0; t 4; pay 1..=3; settle; atk 4->1; blk 5->4; to_main 0",
            "zone 4=G0; zone 5=G1",
        ),
        (
            "\"otherwise, it\" is the enchanted creature while it isn't white",
            &[
                record!("1521f26b-9972-4e95-9e14-3ccbb078a1c8"),
                record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8"),
            ],
            "any; 0H Serra's Boon*2; 0B Plains*6; 1B Grizzly Bears; 1B Yoked Ox; libs Island*8",
            "play 0 t=8 pay=2,3,4; play 1 t=9 pay=5,6,7",
            "pt 8=0/1; pt 9=1/6",
        ),
        (
            "only the declared creature returns to its owner's hand when it dies this turn",
            &[record!("36b19ec0-d581-4213-bfae-1d7808a2f60d")],
            "any; 0H Together Forever; 0B Plains*3; 0B Grizzly Bears; 1B Grizzly Bears; 0H Lightning Bolt*2; 0B Mountain*2; libs Forest*4",
            "cast 0; pay 1,2; choice; recover; t 4,5; settle; act 0; recover; t 5; pay 3; settle; recover; play 6 t=4 pay=8 check; play 7 t=5 pay=9 check",
            "zone 4=G0; zone 5=H1",
        ),
        (
            "the declared opponent's artifacts alone determine the number of Beasts",
            &[record!("e6f2e363-e361-4571-af37-6c63da04bdbf")],
            "any; 0H Curious Herd; 0B Forest*4; 1B Sol Ring; 2B Darksteel Relic*2; libs Forest*4",
            "cast 0; recover; t p2; pay 1..=4; settle",
            "tok 0:Beast Token=2; pt T0=3/3",
        ),
        (
            "Emry grants a cast only for the chosen artifact and only this turn",
            &[record!("da3e7d3d-2ca0-40c3-9602-fca37c92f507")],
            "any; 0B Emry, Lurker of the Loch; 0G Sol Ring*2; 0B Island; libs Forest*5",
            "act 0; recover; t 1; settle; chk can_cast 2=n; play 1 pay=3 check; to_main 0; use 0 t=2 check; chk can_cast 2=y; to_main 0",
            "zone 1=B; zone 2=G0; can_cast 2=n",
        ),
        (
            "the addendum grants vigilance and counters to the original recipients",
            &[record!("97435e03-2fff-4fe0-8fa9-69ab0a046a33")],
            "0H Unbreakable Formation; 0B Plains*3; 0B Grizzly Bears*2; 1B Grizzly Bears; libs Plains*5",
            "play 0 pay=1..=3 check",
            "pt 4=3/3; has_kw 4=Indestructible; has_kw 5=Vigilance; ctr 6:+1=0; no_kw 6=Vigilance",
        ),
        (
            "both targets skip untapping even when one taps in response",
            &[record!("9e3fd1e9-7db6-40de-b1de-cd8cc9f60590")],
            "0H Send to Sleep; 0B Island*2; 0G Giant Growth*2; 1B Grizzly Bears; 1B Llanowar Elves; libs Forest*5",
            "cast 0; t 5,6; pay 1,2; pass; mana 6; settle; to_main 1",
            "tap 5=y; tap 6=y",
        ),
        (
            "declared attackers across defenders share the pump",
            &[record!("57e4a1c0-4218-4a07-88e7-d6083884c2b6")],
            "step=BeginCombat; 0B Champions from Beyond; 0B Grizzly Bears*9; libs Island*5",
            "atk 1->1,2->2,3->1,4->1,5->1,6->1,7->1,8->1; choice; order 0,1; choice; pick -; choice; order 0,1; settle",
            "pt 1=6/6; pt 8=6/6; pt 9=2/2; hand 0=1",
        ),
        (
            // CR 207.2c, 601.2c: the ability word's paragraph names the spell's target.
            "dispatch exiles the target with metalcraft",
            &[DISPATCH],
            "0H Dispatch; 0B Plains; 0B Darksteel Relic*3; 1B Grizzly Bears; libs Plains*4",
            "cast 0; t 5; pay 1; settle",
            "zone 5=E",
        ),
        (
            "dispatch only taps without metalcraft",
            &[DISPATCH],
            "0H Dispatch; 0B Plains; 0B Darksteel Relic*2; 1B Grizzly Bears; libs Plains*4",
            "cast 0; t 4; pay 1; settle",
            "zone 4=B; tap 4=y",
        ),
        (
            // CR 608.2c: "it" names the card the latest sentence exiled.
            "haste magic lets its controller play the exiled card",
            &[HASTE_MAGIC],
            "0H Haste Magic; 0B Mountain*2; 0B Grizzly Bears; 0L Forest; libs Island*4",
            "cast 0; t 3; pay 1,2; settle; req; chk can_land 4=y",
            "zone 4=E; pt 3=5/3",
        ),
        (
            // CR 607.2a, 607.3: two exiling abilities fill one list, the top
            // of a library included, and a pick takes one creature card of it.
            "yggdrasil returns one creature card of the three it exiled",
            &[YGGDRASIL],
            "0B Yggdrasil, Rebirth Engine; 0B Forest*4; 1B Forest; empty; 0L Grizzly Bears; 0L Forest; \
             0L Storm Crow; 0L Forest*4; 1L Forest*4; 2L Forest*4; 3L Forest*4",
            "act 0.0; settle; chk exile=3; to_turn 1; to_main 0; act 0.1; pay 1..=4; to_choice; \
             chk offer_objs=8,6; recover; pickc 6; settle",
            "zone 6=B; has_kw 6=Haste; zone 7=E; zone 8=E",
        ),
        (
            // CR 602.2b, 113.7a: the land is gone when its ability reads the
            // cards it exiled; "each other card" is what the pick left.
            "northampton farm returns one creature and hands back the other",
            &[NORTHAMPTON_FARM],
            "0B Northampton Farm; 0B Forest*2; 0B Grizzly Bears; 0B Storm Crow; libs Forest*6",
            "act 0.0; t 3; pay 1; settle; to_turn 1; to_main 0; act 0.0; t 4; pay 1; settle; to_turn 1; \
             to_main 0; act 0.1; pay 1,2; to_choice; pickc 3; settle",
            "zone 0=G0; zone 3=B; zone 4=H0; exile=0",
        ),
        (
            // CR 110.2a, 608.2f: "if you do" returns both cards together,
            // each under its owner's control.
            "safe haven returns each creature to its owner",
            &[SAFE_HAVEN],
            "0B Safe Haven; 0B Plains*2; 1>0B Grizzly Bears; libs Plains*6",
            "act 0; t 3; pay 1,2; settle; chk zone 3=E; to_turn 1; to_choice; opt y; settle",
            "zone 0=G0; zone 3=B; ctrl 3=1; exile=0",
        ),
        (
            // CR 402.1, 607.2a: a whole hand is exiled and comes back.
            "wormfang behemoth takes its controller's hand and returns it",
            &[WORMFANG_BEHEMOTH],
            "0H Wormfang Behemoth; 0B Island*6; 0H Forest*2; 1H Unsummon; 1B Island; libs Forest*4",
            "play 0 pay=1..=5; settle; chk hand 0=0; chk exile=2; to_turn 1; cast 9; t 0; pay 10; settle",
            "hand 0=3; exile=0",
        ),
        (
            // CR 205.1a, 707.9b, 707.9d: the exiled card's copy keeps its
            // card types; its colour and creature types are replaced.
            "the scarab god makes a changeling only a black Zombie",
            &[SCARAB_GOD, UNIVERSAL_AUTOMATON],
            "any; 0B The Scarab God; 0B Island*2; 0B Swamp*2; 1G Universal Automaton; libs Forest*4",
            "act 0; t 5; pay 1,2,3,4; settle; recover",
            "zone 5=E; tok 0:Universal Automaton=1; pt T0=4/4; col T0=B; subtypes T0=Zombie; \
             has_type T0=artifact; has_type T0=creature",
        ),
        (
            // CR 608.2h, 707.2: the paid cost's creature as it last existed.
            "cleaver skaab copies the creature it sacrificed twice",
            &[CLEAVER_SKAAB, UNIVERSAL_AUTOMATON],
            "any; 0B Cleaver Skaab; 0B Island*3; 0B Universal Automaton; libs Forest*4",
            "act 0; pay 1,2,3; pickc 4; settle; recover",
            "zone 4=G0; tok 0:Universal Automaton=2; pt T0=1/1; has_type T1=artifact",
        ),
        (
            // CR 603.7c, 707.2: a card is copied where it lies.
            "feldon copies a card that stays in the graveyard",
            &[FELDON],
            "0B Feldon of the Third Path; 0B Mountain*3; 0G Grizzly Bears; libs Forest*4",
            "act 0; t 4; pay 1,2,3; settle; chk tok 0:Grizzly Bears=1; chk has_type T0=artifact; \
             chk has_kw T0=Haste; recover; to_turn 1",
            "zone 4=G0; tok 0=0",
        ),
        (
            // CR 608.2h, 707.2: the source died in the same damage.
            "permeating mass is copied as it last existed",
            &[PERMEATING_MASS],
            "0B Permeating Mass; 1B Colossal Dreadmaw; libs Forest*4",
            "atk 0->1; blk 1->0; settle; recover; next_turn",
            "zone 0=G0; zone 1=B; pt 1=1/3; ctrl 1=1; no_kw 1=Trample",
        ),
    ]);

    // CR 608.2h: recover between draws, while the counted set is still bound.
    let mut g = setup(
        &[
            record!("bc72d463-8818-4c19-bd5a-f47841d1adb0"),
            record!("9b9a10ff-5a5d-4df8-88aa-18d84ff9117c"),
        ],
        "0H Gird for Battle; 0B Plains; 0B Grizzly Bears*3; 0H Inspiring Call; 0B Forest*3; libs Forest*5",
    );
    exec(
        &mut g,
        "cast 0; t 2,3; pay 1; settle; play 5 pay=6..=8 prio; pass 4",
    );
    assert!((0..100).any(
        |_| matches!(g.advance(Budget::new(1)), Advance::Suspended { .. })
            && g.hand_cards(0).len() == 1
    ));
    exec(&mut g, "recover; settle");
    check(
        &g,
        "hand 0=2; has_kw 2=Indestructible; has_kw 3=Indestructible; no_kw 4=Indestructible",
    );
}

/// CR 400.7j, 608.2h, 608.2i: what an earlier step moved, hit or destroyed.
#[test]
fn later_words_name_what_an_earlier_step_did() {
    run_cases(&[
        (
            "CR 608.2b: a missing land leaves the declared opponent and their creatures",
            &[
                record!(witness_only "bfd8d447-7253-40d0-a153-78e9700045d7"),
                record!("77637eff-2963-4402-88f3-ca346f762fc8"),
            ],
            "any; 0H The Fall of Kroog; 0H Capsize; 0B Mountain*6; 0B Island*3; 1B Forest; 1B Grizzly Bears; 2B Grizzly Bears; libs Forest*4",
            "cast 0; t p1,11; pay 2..=7; cast 1; add_cost -; t 11; pay 8,9,10; settle",
            "zone 11=H1; life 1=37; dmg 12=1; dmg 13=0",
        ),
        (
            "the named opponent supplies the graveyard after milling",
            &[record!(witness_only "dac76b28-23e8-4138-8442-51579a590f16")],
            "any; 0H Grasping Tentacles; 0B Island*2; 0B Swamp; 1G Sol Ring; 2G Sol Ring; libs Forest*9",
            "cast 0; t p1; pay 1..=3; choice; chk offer_objs=4; recover; pickc 4; settle",
            "zone 4=B; ctrl 4=0; zone 5=G2; gy 1=8",
        ),
        (
            "a creature exiled instead was not put into a graveyard this way",
            &[ZERO_POINT_BALLAD, LEYLINE_OF_THE_VOID],
            "any; 0H Zero Point Ballad; 0B Leyline of the Void; 0B Grizzly Bears*2; 1B Grizzly Bears; 0B Swamp*7; libs Swamp*4",
            "cast 0; x 6; pay 5..=11; to_choice; recover; chk offer_objs=2,3; pickc 2; settle",
            "zone 2=B; zone 3=G0; zone 4=E; life 0=34",
        ),
        (
            "an \"if\" asks what a returned card is now",
            &[
                record!(witness_only "dbf9c3e8-35dd-4b80-bd23-f43e21cfd991"),
                UNIVERSAL_AUTOMATON,
            ],
            "any; 0H Defy Death*2; 0G Universal Automaton; 0G Grizzly Bears; 0B Plains*10; libs Plains*4",
            "cast 0; t 2; pay 4..=8; settle; cast 1; t 3; pay 9..=13; settle",
            "zone 2=B; ctr 2:+1=2; zone 3=B; ctr 3:+1=0",
        ),
        (
            "creatures destroyed this way count wherever they went",
            &[DECREE_OF_PAIN, LEYLINE_OF_THE_VOID],
            "any; 0H Decree of Pain; 0B Leyline of the Void; 0B Grizzly Bears; 1B Grizzly Bears*2; 0B Swamp*8; libs Swamp*4",
            "cast 0; pay 5..=12; settle",
            "zone 2=G0; zone 3=E; zone 4=E; hand 0=3",
        ),
        (
            "the controller of a targeted planeswalker discards",
            &[BLIGHTNING, JACE_BELEREN],
            "any; 0H Blightning; 1B Jace Beleren; 1H Island*2; 0H Swamp; 0B Swamp*2; 0B Mountain; libs Swamp*4",
            "cast 0; t 1; pay 5..=7; settle",
            "zone 1=G1; hand 1=0; hand 0=1; life 1=40",
        ),
        (
            "CR 601.2h, 608.2h: the creatures a cost took, as many as were announced",
            &[CORPSE_COBBLE],
            "any; 0H Corpse Cobble; 0B Grizzly Bears; 0B Colossal Dreadmaw; 0B Llanowar Elves; 0B Swamp; 0B Island; libs Swamp*4",
            "cast 0; x 2; recover; pay 4,5; pickc 1,2; recover; settle",
            "zone 1=G0; zone 2=G0; zone 3=B; tok 0:Zombie Token=1; pt T0=8/8",
        ),
        (
            "a targeted player discards",
            &[BLIGHTNING],
            "any; 0H Blightning; 1H Island*2; 0H Swamp; 0B Swamp*2; 0B Mountain; libs Swamp*4",
            "cast 0; t p1; pay 4..=6; settle",
            "hand 1=0; hand 0=1; life 1=37",
        ),
        (
            "a spell puts itself under its owner's library after exiling creatures and graveyards",
            &[ULTIMATE_NULLIFICATION],
            "any; 0H Ultimate Nullification; 0B Isamaru, Hound of Konda; 1B Grizzly Bears; 1G Forest; 0B Plains*5; libs Forest*4",
            "cast 0; pay 4..=8; pickc 1; settle",
            "zone 0=L0; lib 0=5; zone 2=E; zone 3=E; gy 0=0; gy 1=0",
        ),
        (
            "CR 608.2b: \"those creatures\" are the targets still legal",
            &[record!(witness_only "d96763a0-6a6e-4520-899a-468b4bb307c8")],
            "any; 0H Mass Mutiny; 0B Mountain*5; 1B Grizzly Bears; 2B! Grizzly Bears; 0H Unsummon; 0B Island; libs Forest*4",
            "cast 0; t 6 | 7 | -; pay 1..=5; play 8 t=6 pay=9; settle",
            "zone 6=H1; ctrl 7=0; has_kw 7=Haste; tap 7=n",
        ),
        (
            "\"that creature\" is the other one of a block",
            &[record!(witness_only "867c5592-50d5-420c-ac71-50014bc390eb")],
            "any; 0B Barrow-Blade; 0B Colossal Dreadmaw; 0B Forest; 1B Colossal Dreadmaw; libs Forest*4",
            "use 0 t=1 pay=2; settle; atk 1->1; blk 3->1; settle_stack",
            "no_kw 3=Trample; has_kw 1=Trample",
        ),
        (
            "\"that creature\" is the only one, for as long as it is",
            &[record!(witness_only "3bc51b45-1f96-4277-8b80-bb0a528c6ac2")],
            "any; 0B Homicidal Seclusion; 0B Grizzly Bears; 0H Llanowar Elves; 0B Forest; 1B Grizzly Bears; libs Forest*4",
            "chk pt 1=5/3; chk has_kw 1=Lifelink; chk pt 4=2/2; play 2 pay=3; settle",
            "pt 1=2/2; no_kw 1=Lifelink; pt 2=1/1",
        ),
        (
            "CR 608.2h: a creature an earlier paragraph destroyed still had a controller",
            &[
                record!(witness_only "9c51893f-9118-4d95-b88a-e264f4cbd7a8"),
                record!("7121b877-d262-4627-acd8-a159f8a779b1"),
            ],
            "any; 0H Predator's Rapport; 0B Grizzly Bears; 0B Forest*3; 0H Foolish Fate; 0B Swamp*3; 1B Grizzly Bears; libs Forest*4",
            "play 0 t=1 pay=2,3,4; play 5 t=9 pay=6,7,8; settle",
            "zone 9=G1; life 1=37; life 0=44",
        ),
    ]);
}

/// CR 608.2f, 608.2h, 613.4c: words that name each one of a group.
#[test]
fn a_group_is_measured_one_by_one() {
    run_cases(&[
        (
            "CR 107.3i, 614.6: replacing one draw does not reduce the defined X",
            &[
                record!(witness_only "59a405d7-2f28-41b8-a5bb-011f45a5fdf2"),
                record!("650bf82e-7f83-470c-bf4a-34281bfe9341"),
                record!("f1fad5ab-d087-4912-b1b9-42733fa34707"),
            ],
            "any; 0B Bebop, Skull & Crossbones; 0H Battlegrowth*3; 0B Forest*4; 0B Words of Worship; libs Forest*6",
            "play 1 t=0 pay=4; play 2 t=0 pay=5; play 3 t=0 pay=6; use 8 pay=7; settle; atk 0->1; blk -; choice; recover; opt y; to Main2",
            "life 0=42; hand 0=2",
        ),
        (
            "CR 608.2c: both instructions read the actual discard count",
            &[record!(witness_only "b8dab16c-681c-4abe-b164-fcfb5dc66678")],
            "any; 0H Nantuko Cultivator; 0B Forest*4; 0H Island*3; libs Forest*6",
            "cast 0; pay 1..=4; choice; pickc 5,6; settle",
            "ctr 0:+1=2; hand 0=3; gy 0=2",
        ),
        (
            "CR 107.1b: a negative magnitude gives no bonus",
            &[record!(witness_only "5cd99378-e8e2-43fe-80fc-13d680746a4a")],
            "any; 0H Flunk; 0B Swamp*2; 1B Grizzly Bears; 1H Forest*9; libs Forest*4",
            "cast 0; t 3; pay 1,2; settle; recover",
            "pt 3=2/2",
        ),
        (
            "CR 115.3: Amy Rose isn't an \"other\" creature, though an Equipment is named before",
            &[record!(witness_only "b2d597b4-f9ba-44b0-a947-0c2ecda2d308")],
            "any; 0B Amy Rose; libs Forest*4",
            "atk 0->1; choice; chk offer_objs=-; t -|-; settle_stack",
            "pt 0=3/3",
        ),
        (
            "a creature's power is its own when the ones tougher than strong are counted",
            &[record!(witness_only "1c95b7cf-be4d-4961-9073-3e39487492c8")],
            "any; 0H Plagon, Lord of the Beach; 0B Island*3; 0B Grizzly Bears; libs Forest*4",
            "cast 0; pay 1..=3; settle",
            "hand 0=1",
        ),
        (
            "each creature reads its own controller's counters",
            &[record!(witness_only "47148b5d-3850-4614-822e-6ef2755996f8")],
            "any; 0H Phyresis Outbreak; 0B Swamp*3; 0B Grizzly Bears; 1B Grizzly Bears; libs Forest*4",
            "cast 0; pay 1..=3; settle",
            "pt 4=2/2; pt 5=1/1; poison 1=1",
        ),
        (
            "CR 903.9b: a commander among creatures put on the bottom together goes elsewhere",
            &[record!(witness_only "dcaaddee-00b1-495c-9161-40c91c900aac")],
            "any; 1B! Isamaru, Hound of Konda; 1B Grizzly Bears*2; 0H Hallowed Burial; 0B Plains*5; libs Forest*4",
            "cast 3; pay 4..=8; choice; chk reason=1:OrderLibraryBottom; orderc 0,1,2; choice; chk reason=1:CommanderReturn; flag cmd; settle_stack",
            "zone 0=C1; zone 1=L1; zone 2=L1",
        ),
        (
            "CR 704.5d: two tokens put into libraries together cease to exist together",
            &[
                record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
                record!(witness_only "dcaaddee-00b1-495c-9161-40c91c900aac"),
            ],
            "any; 0H Raise the Alarm; 0H Hallowed Burial; 0B Plains*7; libs Forest*4",
            "cast 0; pay 2,3; settle; chk tok 0=2; cast 1; pay 4..=8; settle",
            "tok 0=0; zone 1=G0",
        ),
        (
            "the one chosen of the exiled cards may be played",
            &[record!(witness_only "43306a78-85b5-4df4-a018-75dd75aa8997")],
            "empty; 0H Heroes' Hangout; 0B Mountain; 0L Forest; 0L Island",
            "cast 0; pay 1; choice; pickc 3; settle; land 3; settle",
            "zone 2=E; zone 3=B",
        ),
        (
            "each creature is measured before any grows",
            &[record!(witness_only "ec1e69b1-f664-494b-8da2-c7199872b08b")],
            "any; 0B Canopy Gargantuan; 0B Grizzly Bears; 0B Colossal Dreadmaw; 1B Grizzly Bears; libs Forest*4",
            "to_turn 0; settle",
            "ctr 0:+1=0; ctr 1:+1=2; ctr 2:+1=6; ctr 3:+1=0",
        ),
        (
            "a description reads the thing it describes, and a change the one it changes",
            &[
                record!(witness_only "d714f1f6-539e-4a2a-b738-226854d7ff09"),
                record!(witness_only "5f7f133e-58ea-41ab-b1be-be4b400fac4c"),
            ],
            "any; 0B Ancient Lumberknot; 0B Coat of Arms; 0B Llanowar Elves*2; 0B Grizzly Bears; 1B Llanowar Elves; libs Forest*4",
            "chk pt 0=1/4; chk pt 2=3/3; chk pt 4=2/2; chk pt 5=3/3; atk 0->1,4->1; to PostcombatMain",
            "life 1=34",
        ),
    ]);
}

#[test]
fn conditions_about_a_thing_named_before() {
    const SADDLE: &str = record!(witness_only "d6780d29-0dd7-4f04-95b8-4ca6a55308f2");
    const PRIZE: &str = record!(witness_only "a37387f0-9d57-49ff-aa38-2c6b359e8916");
    const PATROL: &str = record!(witness_only "41618227-a1c9-41e2-b567-7dfb493974c4");
    run_cases(&[
        (
            "\"instead\" does the other thing alone",
            &[SADDLE, UNIVERSAL_AUTOMATON],
            "any; 0H Throw from the Saddle; 0B Forest*2; 0B Universal Automaton; 1B Grizzly Bears; libs Forest*8",
            "cast 0; t 3 | 4; pay 1,2; settle",
            "pt 3=2/2; ctr 3:+1=1; zone 4=G1",
        ),
        (
            "and what it replaces when it isn't one",
            &[SADDLE],
            "any; 0H Throw from the Saddle; 0B Forest*2; 0B Grizzly Bears; 1B Grizzly Bears; libs Forest*8",
            "cast 0; t 3 | 4; pay 1,2; settle",
            "pt 3=3/3; ctr 3:+1=0; zone 4=G1",
        ),
        (
            "CR 608.2b: neither, once the one asked about is an illegal target",
            &[SADDLE],
            "any; 0H Throw from the Saddle; 0B Forest*2; 0B Grizzly Bears; 1B Grizzly Bears; 0H Unsummon; 0B Island; libs Forest*8",
            "cast 0; t 3 | 4; pay 1,2; play 5 t=3 pay=6; settle",
            "zone 3=H0; dmg 4=0; zone 4=B",
        ),
        (
            "a discarded card is asked about where it went",
            &[PRIZE],
            "any; 0H Grab the Prize*2; 0H Forest; 0H Grizzly Bears; 0B Mountain*4; libs Forest*8",
            "cast 0; pay 4,5; pickc 2; settle; chk life 1=40; cast 1; pay 6,7; pickc 3; settle; chk life 0=40",
            "life 1=38; life 2=38",
        ),
        (
            "CR 701.20e: a kinship look asks whatever the card is",
            &[PATROL],
            "0B Winnower Patrol; libs Forest*8",
            "to_main 3; to_choice; opt y; to_choice; opt y; settle",
            "ctr 0:+1=0",
        ),
        (
            "and a creature of a shared type is revealed for the counter",
            &[PATROL, UNIVERSAL_AUTOMATON],
            "any; 0B Winnower Patrol; libs Universal Automaton*8",
            "to_main 3; to_choice; opt y; to_choice; opt y; settle",
            "ctr 0:+1=1",
        ),
        (
            "CR 400.7d: a creature that was cast, and one that was put there",
            &[
                record!(witness_only "098a43e3-341d-4b27-8c17-ef5990e21b0a"),
                record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0"),
            ],
            "any; 0B Rapid Augmenter; 0H Reanimate; 0B Swamp; 0H Grizzly Bears; 0B Forest*2; 1G Grizzly Bears; libs Forest*8",
            "play 3 pay=4,5; settle; chk ctr 0:+1=0; play 1 t=6 pay=2; settle",
            "ctr 0:+1=1",
        ),
        (
            "CR 700.2c: each mode asks about its own target",
            &[
                record!(witness_only "ecc435e2-deb1-420a-a79f-01dd08747314"),
                record!("4c5a2443-a038-44d3-83a4-5e9a6db7b1a7"),
            ],
            "any; 0B Frost Titan; 1B Grizzly Bears; 0H Pyroblast*3; 0H Unsummon; 0B Island; 0B Mountain*3; libs Forest*8",
            "cast 2; t 0; pay 7; settle; cast 3; t 1; pay 8; settle; cast 5; t 1; pay 6; cast 4; mode 0; t s0; pay 9; settle",
            "zone 0=G0; zone 1=B; zone 5=G0",
        ),
        (
            "a trigger's mode has its own \"if\"",
            &[record!(witness_only "3759f1de-eda1-4f09-b12b-ea5f5fc731d7")],
            "any; 0H Federation Field Medic*3; 0B Plains*12; libs Forest*8",
            "cast 0; pay 3..=6; pass 4; mode 1; settle; chk hand 0=2; cast 1; pay 7..=10; pass 4; mode 0; t 1; settle; cast 2; pay 11..=14; pass 4; mode 1; settle",
            "hand 0=1",
        ),
    ]);
}

#[test]
fn cards_an_object_exiled_and_what_one_or_more_did() {
    const STEED: &str = record!(witness_only "22c643b1-62dd-477c-8944-97b3becdfdbe");
    const CONVERTER: &str = record!(witness_only "981298e6-ddee-49c0-9377-f47f019b4138");
    run_cases(&[
        (
            "CR 607.3: a copied ability exiled a second card, and both are \"the exiled card\"",
            &[
                STEED,
                record!("cf751552-156f-4f81-ac94-9814dce099f9"),
                record!("6879f5ce-7a1b-4606-bad1-885779b0d456"),
            ],
            "any; 0H Phantom Steed; 0B Island*6; 0B Strionic Resonator; 0B Grizzly Bears; 0B Llanowar Elves; libs Forest*8",
            "cast 0; pay 1..=4; pass 4; t 8; act 7; t s0; pay 5,6; to_choice; pickc 9; settle; chk zone 8=E; chk zone 9=E; to_turn 1; to_turn 0; to BeginCombat; atk 0->1; to_choice; pick 1; to_choice; pick 1; settle",
            "tok 0:Grizzly Bears=1; tok 0:Llanowar Elves=1",
        ),
        (
            "CR 113.7a: a waiting Steed trigger reads its own exile though the Steed is a copy by now",
            &[
                STEED,
                record!("6879f5ce-7a1b-4606-bad1-885779b0d456"),
                record!(witness_only "14221c18-7801-49c9-a2c8-53b8c5181d63"),
            ],
            "any; 0H Phantom Steed; 0B Island*4; 0B Grizzly Bears; 0B Llanowar Elves; 0H Cytoshape; 0B Forest; libs Forest*8",
            "cast 0; pay 1..=4; pass 4; t 5; settle; to_turn 1; to_turn 0; to BeginCombat; atk 0->1; play 7 t=0 pay=1,2,8 prio; to_choice; pickc 6; to_choice; pick 1; settle",
            "tok 0:Grizzly Bears=1",
        ),
        (
            "CR 400.7: a Steed that left and came back reads only what it exiled since",
            &[STEED, record!("6879f5ce-7a1b-4606-bad1-885779b0d456")],
            "any; 0H Phantom Steed; 0B Island*4; 0B Grizzly Bears; 0B Llanowar Elves; 0H Cloudshift; 0B Plains; libs Forest*8",
            "cast 0; pay 1..=4; pass 4; t 5; settle; chk zone 5=E; cast 7; t 0; pay 8; pass 4; t 6; settle; chk zone 5=B; chk zone 6=E; to_turn 1; to_turn 0; to BeginCombat; atk 0->1; to_choice; pick 1; settle",
            "tok 0:Grizzly Bears=0; tok 0:Llanowar Elves=1",
        ),
        (
            "CR 400.7e: one of the three milled cards has left the graveyard",
            &[
                record!(witness_only "df8e0d1b-b47c-4807-9c9b-84dcec835254"),
                record!("1ff25f67-36a7-4cfa-a2b1-2135b5b6fb67"),
            ],
            "any; 0B Colossal Grave-Reaver; 1B Scavenging Ooze; 1B Forest; 0L Grizzly Bears*2; 0L Llanowar Elves; libs Forest*8",
            "to BeginCombat; atk 0->1; pass 4; pass 1; act 1; t 3; pay 2; to_choice; pickc 5; settle",
            "zone 3=E; zone 4=G0; zone 5=B; ctrl 5=0",
        ),
        (
            "a mirror that stopped being a copy no longer has the card it exiled as one",
            &[CONVERTER, record!("6a84eda1-7e72-4b5a-849f-b6e177565aeb")],
            "any; 0B Mirage Mirror; 1B Currency Converter; 0B Island*6; 0H Grizzly Bears; libs Forest*8",
            "act 0; t 1; pay 2,3; settle; act 0.0; pay 4,5; to_choice; pickc 8; to_choice; opt y; settle; chk exile=1; to_turn 1; to_turn 0; to PrecombatMain; act 0; t 1; pay 2,3; settle; act 0.1; settle",
            "exile=1; tok 0=0",
        ),
        (
            "CR 400.3: necropotence's card goes to the hand it came from",
            &[record!(witness_only "94a844d2-0574-45a7-b347-e0e329767c42")],
            "any; 0B Necropotence; 0H Grizzly Bears; libs Forest*8",
            "act 0; settle; chk exile=1; chk hand 0=1; to_turn 1",
            "exile=0; hand 0=2; life 0=39",
        ),
        (
            "\"they\" are all the attackers",
            &[record!(witness_only "2f959c67-2b0b-4ba8-a8aa-90c25a3806ec")],
            "any; 0B Angelic Guardian; 0B Grizzly Bears*2; libs Forest*8",
            "to BeginCombat; atk 0->1,1->2; settle",
            "has_kw 0=indestructible; has_kw 1=indestructible; no_kw 2=indestructible",
        ),
    ]);
}

#[test]
fn a_word_means_what_its_own_sentence_is_about() {
    run_cases(&[
        (
            "CR 611.2c: flying applies to the same set after its type changes",
            &[record!(witness_only "67dbc5dd-6d05-43e7-83f7-70e10eb54807")],
            "any; 0B Sarkhan the Masterless; libs Forest*8",
            "act 0.0; settle",
            "pt 0=4/4; has_kw 0=flying",
        ),
        (
            "CR 202.3, 118.12a: its controller pays X, the mana value of the spell itself",
            &[RETHINK],
            "any; 0H Grizzly Bears; 1H Rethink; 0B Forest*4; 1B Island*3",
            "cast 0; pay 2,3; pass 1; cast 1; t s0; pay 6,7,8; to_choice; opt y; pay 4,5; settle",
            "zone 0=B; zone 1=G1",
        ),
        (
            "CR 608.2h: one X for both, read from the creature targeted",
            &[SELF_DESTRUCT],
            "any; 0H Self-Destruct; 0B Grizzly Bears; 0B Mountain*2",
            "play 0 t=1,p1 pay=2,3 prio; settle",
            "life 1=38; zone 1=G0",
        ),
        (
            "CR 508.3d: only the attackers the words describe",
            &[VRESTIN],
            "any; 0H Vrestin, Menoptra Leader; 0B Grizzly Bears; 0B Forest*3; 0B Plains; libs Forest*20",
            "cast 0; x 1; pay 2,3,4,5; settle; to_turn 1; to_turn 0; atk T0->1,1->1; settle_stack; restore; blk -; to Main2",
            "ctr T0:+1=1; ctr 0:+1=1; ctr 1:+1=0; life 1=36",
        ),
        (
            "CR 614.1a: that spell is the one the permission was for",
            &[VOHAR, BOLT],
            "any; 0B Vohar, Vodalian Desecrator; 0G Lightning Bolt; 0B Mountain*3",
            "act 0.1; t 1; pay 2,3; settle; cast 1; t p1; pay 4; settle",
            "life 1=37; zone 1=E",
        ),
        (
            "CR 707.2: each creature but the one targeted becomes a copy of it",
            &[MIRRORWEAVE, PIKER],
            "any; 0H Mirrorweave; 0B Grizzly Bears; 1B Goblin Piker; 0B Plains*4",
            "cast 0; hyb W,W; t 2; pay 3,4,5,6; settle",
            "pt 1=2/1; pt 2=2/1",
        ),
        (
            // The token was made one step earlier, and the red planeswalker is the dealer.
            "CR 120.2b, 201.5: \"he\" is the card itself",
            &[
                record!(witness_only "2588f348-d7a3-46c8-9ace-dca53ed5ef99"),
                record!(witness_only "65ddd04c-7207-4f6c-ae1b-c5e02a520a51"),
                record!("95e94dea-5ac0-4d6f-adec-ca147aee861f"),
                BOLT,
                PIKER,
            ],
            "any; 0B Ajani, Nacatl Pariah; 0B Ajani's Pridemate; 0B Goblin Piker; 0G Chandra's Phoenix; \
             0H Lightning Bolt; 0B Mountain; libs Forest*8",
            "play 4 t=1 pay=5 prio; to_choice; opt y; settle; act 0.1; to_choice; t p1; settle",
            "life 1=38; zone 3=H0",
        ),
    ]);
}

/// CR 406.3-4, 607.2a, 607.2q: a card in exile found by what put it there or
/// by its owner, whether an ability counts, targets or picks it.
#[test]
fn cards_in_exile_are_found_like_those_of_any_other_place() {
    run_cases(&[
        (
            "CR 607.2a: only a card exiled with it is a target",
            &[record!("26e988da-52cf-4382-8646-a27c5ad1b92d"), PIKER],
            "any; 0B Dino DNA; 1G Goblin Piker; 0E Goblin Piker; 0B Forest*7; libs Forest*8",
            "act 0; t 1; pay 3; settle; act 0.1; chk has_offer=1; chk no_offer=2; t 1; pay 4..=9; settle",
            "pt T0=6/6; zone 1=E",
        ),
        (
            "CR 607.2q: it enters with a counter for each instant and sorcery delved for it",
            &[record!("7f993ac7-c2cd-413c-a106-2c051a77ebf6"), BOLT, PIKER],
            "any; 0H Murktide Regent; 0G Lightning Bolt*3; 0G Goblin Piker; 0B Island*4; libs Forest*8",
            "cast 0; reserve 1,2,4; mana 5; mana 6; mana 7; mana 8; finish; settle",
            "pt 0=5/5; zone 3=G0",
        ),
        (
            "CR 607.2q, 603.10a: once dead, it still finds a card its additional cost exiled",
            &[record!("04238d49-941e-4298-8ef6-8e8e723f4034"), BOLT, PIKER],
            "any; 0H Gorex, the Tombshell; 0G Goblin Piker*2; 0E Goblin Piker; 0B Swamp*4; 0H Lightning Bolt*2; 0B Mountain*2; libs Forest*8",
            "cast 0; add_cost 0; pickc 1,2; pay 4..=7; settle; play 8 t=0 pay=10; play 9 t=0 pay=11",
            "hand 0=1; zone 3=E; zone 0=G0; exile=2",
        ),
        (
            "CR 406.4: a player who can't look at a pile names the pile, and chance the card",
            &[
                record!("060076e7-3705-4f8e-8fac-59402835902b"),
                record!("1fd5e5e7-f23d-4891-86c4-268195ea09fc"),
                record!("af31febb-af53-4b48-b930-9e1f9e5d8f26"),
                PIKER,
            ],
            "any; 0H Mind Raker; 0B Umbris, Fear Manifest; 1B Bottled Cloister; 1H Goblin Piker*3; 0B Swamp*4; libs Forest*20",
            "to_turn 2; to Draw; chk exile=5; chk pt 1=6/6; chk sees 0:3=n; chk sees 1:3=n; to_turn 0; to PrecombatMain; cast 0; pay 6..=9; pass 4; to_choice; flag accept; to_choice; restore; pickc 3; settle",
            "gy 1=1; exile=4; pt 1=5/5",
        ),
        (
            "CR 608.2d: two cards can't be taken from exile when it holds one of an opponent's",
            &[record!("bd213210-42d1-49af-9959-08188abe692a"), BOLT, PIKER],
            "any; 0H Ulamog's Nullifier; 0H Lightning Bolt; 1E Goblin Piker; 0E Goblin Piker; 0B Island*2; 0B Swamp*2; 0B Mountain; libs Forest*8",
            "cast 1; t p1; pay 8; cast 0; pay 4..=7; pass 4; t s0; settle",
            "life 1=37; zone 2=E",
        ),
        (
            "CR 205.2a, 611.3a: card types among what it exiled",
            &[
                record!("46ce3698-e4e6-44e9-8b99-2b12a703e91e"),
                record!("1fd5e5e7-f23d-4891-86c4-268195ea09fc"),
                BOLT,
                PIKER,
            ],
            "any; 0B Keen-Eyed Curator; 1G Lightning Bolt; 1G Goblin Piker; 1G Forest; 1G Bottled Cloister; 0B Forest*4; 0E Goblin Piker; libs Forest*8",
            "act 0; t 1; pay 5; settle; act 0; t 2; pay 6; settle; act 0; t 3; pay 7; settle; chk pt 0=3/3; act 0; t 4; pay 8; settle",
            "pt 0=7/7; kw 0=trample",
        ),
    ]);
}
