//! CR 113.10, 205.1b, 514.2, 603.2, 605.1a, 611.2a/c, 613.1d–f, 613.4b, 701.47: continuous records, ability loss, indefinite Amass, partial P/T, locked sets.
use super::*;
use mtg_witness::{check, exec, record as r7, setup};

const TURN_TO_FROG: &str = r7!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const SARUMANS_TRICKERY: &str = r7!("1b415806-a3e3-4d87-b4c1-ccd11a8ee589");
const LAZOTEP_REAVER: &str = r7!("85643f9b-49ea-434b-9f27-c1431064345e");
const SINGING_TREE: &str = r7!("23f9bee4-ac7e-4828-82c0-576fee0d29b7");
const AMBUSH_VIPER: &str = r7!("8957f7c2-040c-4048-9f21-efa7c97682b7");

fn settle_choosing(g: &mut Game) {
    for _ in 0..60 {
        let r = g.req();
        let ans = match &r.reason {
            Reason::Priority
                if g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty() =>
            {
                return g.checked_recoverable();
            }
            Reason::Priority => default_answer(&r),
            Reason::ResolveObjectChoice => r.pick_object(r.objects_offered()[0]),
            x => panic!("settle {x:?}"),
        };
        g.reply(&r, ans);
    }
    panic!("stack did not settle");
}

#[test]
fn resolved_continuous_records_ability_loss_amass_partial_pt_and_locked_sets() {
    // CR 611.2e, 603.6a: the Bear is already a black Zombie when
    // Wayward Servant checks the return, even from another graveyard.
    let mut g = setup(
        &[
            r7!("4e769107-0f32-4181-9e57-ffebc2228d3a"),
            r7!("2916f041-f080-450f-ae79-dc09076d971a"),
        ],
        "0H Rise from the Grave; 1G Grizzly Bears; 0B Wayward Servant; 0B Swamp*5; libs Forest*6",
    );
    exec(
        &mut g,
        "play 0 t=1 pay=3..=7 prio; pass 4; req; chk ctrl 1=0; chk stack=1; recover; settle",
    );
    check(
        &g,
        "subtypes 1=Bear,Zombie; col 1=B,G; life 0=41; life 1=39; life 2=39; life 3=39",
    );

    // Turn to Frog: blue 1/1 Frog, loses abilities, cleanup restores Vampire 2/3 Flying.
    let mut g = setup(
        &[TURN_TO_FROG],
        "0H Turn to Frog; 1B Vampire Nighthawk; 0B Island*2; libs Forest*6",
    );
    exec(
        &mut g,
        "play 0 t=1 pay=2..=3 check; chk pt 1=1/1; chk col 1=U; chk subtypes 1=Frog; chk kw 1=-; next_turn; recover; chk pt 1=2/3; chk has_kw 1=Flying; chk col 1=B; chk subtypes 1=Vampire,Shaman",
    );
    assert!(g.state.rules.effects.is_empty());

    // Saruman's Trickery + Lazotep Reaver: Army becomes Orc indefinitely past cleanup (1 effect persists).
    let mut g = setup(
        &[SARUMANS_TRICKERY, LAZOTEP_REAVER],
        "0H Lazotep Reaver; 0H Saruman's Trickery; 0H Grizzly Bears; 0B Swamp*2; 0B Forest*2; 0B Island*2; 0B Swamp; libs Forest*6",
    );
    exec(&mut g, "cast 0; pay 3..=4");
    settle_choosing(&mut g);
    check(&g, "subtypes T0=Zombie,Army");
    exec(&mut g, "cast 2; pay 5..=6; req; cast 1; t s0; pay 7..=9");
    settle_choosing(&mut g);
    check(&g, "subtypes T0=Zombie,Army,Orc; pt T0=2/2");
    exec(
        &mut g,
        "next_turn; recover; chk subtypes T0=Zombie,Army,Orc",
    );
    assert_eq!(g.state.rules.effects.len(), 1);

    // Singing Tree: sets only base power to 0 (toughness stays 2); cleanup restores 2/2.
    let mut g = setup(
        &[SINGING_TREE],
        "0B Singing Tree; 0B Grizzly Bears; libs Forest*6",
    );
    exec(
        &mut g,
        "atk 1->1; act 0; t 1; settle; chk pt 1=0/2; blk -; next_turn; recover; chk pt 1=2/2",
    );

    // Vedalken Humiliator locks opponents' creatures at resolution; Ambush Viper flashed in afterward keeps 2/1 Deathtouch.
    let mut g = setup(
        &[VEDALKEN_HUMILIATOR, AMBUSH_VIPER],
        "0B Vedalken Humiliator; 0B Sol Ring*3; 1B Vampire Nighthawk; 1H Ambush Viper; 1B Forest*2; libs Forest*6",
    );
    exec(&mut g, "atk 0->1");
    g.pass_until(|g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty() && d.player == PlayerId(1)
    });
    check(&g, "pt 4=1/1; kw 4=-");
    exec(
        &mut g,
        "play 5 pay=6..=7; recover; chk zone 5=B; chk pt 5=2/1; chk has_kw 5=Deathtouch; chk pt 4=1/1",
    );
}

#[test]
fn quoted_abilities_last_as_long_as_their_grant() {
    const RAIN_OF_FILTH: &str = r7!("aa77980d-0434-40f0-990f-1c8c50610174");
    const GIANTS_AMULET: &str = r7!("016a6ec3-f4f6-4b47-9931-e0b14a25bd5e");
    const DIONUS: &str = r7!("d5e5cf55-eb9e-4f01-9056-791215411b27");
    const LLANOWAR_ELVES: &str = r7!("68954295-54e3-4303-a6bc-fc4547a4e3a3");
    const SHADOW_THIEVES: &str = r7!("b2142d8b-ea53-443e-bd60-9e70d9da9bd7");
    run_cases(&[
        (
            "CR 514.2, 605.1a: a mana ability granted until end of turn",
            &[RAIN_OF_FILTH],
            "any; 0H Rain of Filth; 0B Swamp*3; libs Forest*6",
            "play 0 pay=1 check; mana 1; chk offer_count=1; pick 0; req; recover; chk zone 1=G0; chk mana 0=B:1; to_main 0; mana 2; req",
            "zone 2=B; tap 2=y; mana 0=B:1",
        ),
        (
            "CR 613.6, 613.7e: a keyword under a condition goes with its holder's abilities and comes back with a later grant",
            &[GIANTS_AMULET, TURN_TO_FROG],
            "any; 0B Giant's Amulet; 0B Grizzly Bears*2; 0H Turn to Frog; 0B Island*8; libs Forest*6",
            "use 0 t=1 pay=4,5 check; chk has_kw 1=Hexproof; play 3 t=1 pay=6,7 check; chk no_kw 1=Hexproof; \
             use 0 t=2 pay=8,9 check; chk has_kw 2=Hexproof; use 0 t=1 pay=10,11 check; chk has_kw 1=Hexproof; \
             chk pt 1=1/2; choice; atk 1->1; req; chk tap 1=y; chk no_kw 1=Hexproof; to_main 1",
            "no_kw 1=Hexproof; pt 1=2/3",
        ),
        (
            "CR 603.2, 603.3: each holder's own once-each-turn trigger",
            &[DIONUS, LLANOWAR_ELVES],
            "any; 0B Dionus, Elvish Archdruid; 0B Llanowar Elves*2; libs Forest*6",
            "mana 1; req; settle; chk tap 1=n; chk ctr 1:+1=1; mana 1; req; settle; chk tap 1=y; mana 2; req; settle; recover",
            "ctr 1:+1=1; tap 2=n; ctr 2:+1=1",
        ),
        (
            "CR 508.5, 603.4: no opponent has more life than the attacked player",
            &[SHADOW_THIEVES],
            "any; 0B! Grizzly Bears; 0B Agent of the Shadow Thieves; life 2=41; libs Forest*6",
            "atk 0->1; req; settle; chk ctr 0:+1=0; to_main 0; atk 0->2; req; settle; recover",
            "ctr 0:+1=1; has_kw 0=Deathtouch",
        ),
    ]);
}

/// CR 120.1, 205.4b: a source's captured facts keep a supertype an effect gave it.
#[test]
fn a_land_made_snow_deals_damage() {
    let mut g = setup(
        &[
            r7!(witness_only "6b3cc59a-7ea5-4eb5-9bf9-5a9c07f80e2b"),
            r7!("2013df0b-9e8c-4dbf-87b2-0dec983266fa"),
        ],
        "0B Mutavault; 0H Glittering Frost; 0B Forest*6; libs Forest*6",
    );
    exec(
        &mut g,
        "play 1 t=0 pay=2..=5 prio; settle; use 0 pay=6; settle; atk 0->1; to PostcombatMain; chk life 1=38; recover",
    );
}

#[test]
fn a_card_defines_its_own_colors_and_an_entry_choice_names_a_type() {
    const DARKEST_HOUR: &str = r7!("5667376e-e59c-4b17-b096-5d92cdfe3db1");
    const ALLOY_GOLEM: &str = r7!("410b7faf-365c-4b73-a64d-bddbe49cfded");
    const TRANSGUILD_COURIER: &str = r7!("86f94f8e-f45e-42fc-8ad6-e9bdfaaa997d");
    const ARCANE_ADAPTATION: &str = r7!("2188c03f-11b6-4651-914a-b4fdd59127e3");
    const ADAPTIVE_AUTOMATON: &str = r7!("53c730c6-2f8c-4af8-b400-b9d573a71e60");
    run_cases(&[
        (
            "CR 604.3, 613.3: a defined color holds in a graveyard, and applies before an older effect",
            &[DARKEST_HOUR, ALLOY_GOLEM, TRANSGUILD_COURIER],
            "any; 0B Darkest Hour; 0H Alloy Golem; 0G Transguild Courier; 0B Forest*6; libs Forest*6",
            "chk col 2=W,U,B,R,G; play 1 pay=3..=8 prio; choice; col R; settle; recover",
            "col 1=B; zone 1=B",
        ),
        (
            "CR 607.2d, 613.3: the chosen type on the battlefield, in the hand and on the source itself",
            &[ARCANE_ADAPTATION, ADAPTIVE_AUTOMATON],
            "any; 0H Arcane Adaptation; 0H Adaptive Automaton; 0B Grizzly Bears; 1B Grizzly Bears; 0H Grizzly Bears; 0B Island*6; libs Forest*6",
            "play 0 pay=5..=7 prio; choice; ctype Goblin; settle; chk subtypes 2=Bear,Goblin; chk subtypes 3=Bear; \
             chk subtypes 4=Bear,Goblin; play 1 pay=8..=10 prio; choice; ctype Goblin; settle; recover",
            "subtypes 1=Construct,Goblin; pt 1=2/2; pt 2=3/3; pt 3=2/2",
        ),
    ]);
}
