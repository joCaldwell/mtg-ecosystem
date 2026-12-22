//! CR 106.1b/4/12b, 605.1/4a, 608.2d/h, 614.5, 616.1f: fixed, counted, multiplied, split, and X-only mana production.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

mod chosen_counter_removal;
mod kept_mana;
mod resolving_mana;

const DARK_RITUAL: &str = record!("53f7c868-b03e-4fc2-8dcf-a75bbfa3272b");
const BATTLE_HYMN: &str = record!("4b977117-741c-4157-8fcf-719e475a8a4c");
pub(super) const MANA_REFLECTION: &str = record!("a3a8a044-283d-443e-bc40-c2f826d70c22");
const NYXBLOOM_ANCIENT: &str = record!("8b610f8f-c8dd-4eeb-bc6e-3bc706d5f63e");
const MANABARBS: &str = record!("0f1afedd-c60f-454f-b84a-c8117aec0128");
const SIMIC_GROWTH_CHAMBER: &str = record!("046f5783-cc7b-416a-8cf6-2bcef9c2cc1a");
pub(super) const MANA_FLARE: &str = record!("97159138-c34b-416e-b079-5c952383a243");
const KINNAN: &str = record!("8d11aa49-d4cd-48b1-aa0f-8548fa733416");
const ROSHEEN: &str = record!("892d318e-34bd-4fca-a2a1-0c3534c68068");
const SOL_RING: &str = record!("6ad8011d-3471-4369-9d68-b264cc027487");
const LUMBERJACK: &str = record!("383e3fe4-8558-4561-8632-6eadb5d5963c");
const CRUCIBLE: &str = record!("ecfbebc9-7fc7-474e-8c59-8ede800e082e");
const SANCTUM_WEAVER: &str = record!("acfe7ec0-0606-4d5e-b1fa-25f0c7aeec47");
const LOTUS_BLOSSOM: &str = record!("32e66ea0-5f35-4df8-8d00-580403c51bb5");
pub(super) const UTOPIA_SPRAWL: &str = record!("00d8efa6-a2d9-4249-8da7-b45173675329");
const GAUNTLET_OF_POWER: &str = record!("1182591d-8660-4a2e-8d77-2fc544b02b66");
const FORSAKEN_MONUMENT: &str = record!("7777fab1-df3f-467f-b9e2-46dd2bd2166e");
const FORBIDDEN_ORCHARD: &str = record!("cfd60d1f-9832-4408-b84e-0fd3018b015b");

#[test]
fn mana_production_multipliers_and_combinations() {
    run_cases(&[
        (
            "dark ritual adds BBB on resolution",
            &[DARK_RITUAL],
            "any; profile=mana-production; unstarted; 0H Dark Ritual; 0B Swamp; libs Forest*4",
            "play 0 pay=1 prio; pass 4; req",
            "stack=0; mana 0=B:3",
        ),
        (
            "battle hymn counts live creatures at resolution (killed in response -> 0)",
            &[BATTLE_HYMN],
            "any; profile=mana-production; unstarted; 0H Battle Hymn; 0B Mountain; 0B Forest; 0B Llanowar Elves; 1H Lightning Bolt; 1B Mountain; libs Forest*4",
            "play 0 pay=1,2 prio; pass; play 4 t=3 pay=5 prio; pass 4; req; chk zone 3=G0; pass 4; req",
            "stack=0; mana 0=-",
        ),
        (
            "kinnan adds one mana for nonland sources only",
            &[KINNAN],
            "any; profile=mana-production; unstarted; 0B Kinnan, Bonder Prodigy; 0B Sol Ring; 0B Llanowar Elves; 0B Forest; libs Forest*4",
            "mana 1; req; chk mana 0=C:3; mana 2; req; chk mana 0=C:3,G:2; mana 3; req",
            "stack=0; mana 0=C:3,G:3",
        ),
        (
            "mana reflection and nyxbloom ancient multiply once each (6G 6U, single manabarbs trigger)",
            &[
                MANA_REFLECTION,
                NYXBLOOM_ANCIENT,
                SIMIC_GROWTH_CHAMBER,
                MANABARBS,
            ],
            "any; profile=mana-production; unstarted; 0B Simic Growth Chamber; 0B Mana Reflection; 0B Nyxbloom Ancient; 1B Manabarbs; libs Forest*4",
            "mana 0; req",
            "reason=Priority; mana 0=G:6,U:6; stack=1",
        ),
        (
            "mana flare triggers during spell payment and reverses if cast is abandoned",
            &[MANA_FLARE, MANA_REFLECTION, SIMIC_GROWTH_CHAMBER, MANABARBS],
            "any; profile=mana-production; unstarted; 0B Simic Growth Chamber; 1B Mana Flare; 0B Mana Reflection; 1B Manabarbs; 0H Grizzly Bears; libs Forest*4",
            "cast 4; mana 0; col G; req; chk mana 0=U:2,G:3; pay -; req",
            "reason=Priority; tap 0=y; stack=2",
        ),
        (
            "lumberjack splits three among red and green after sacrifice",
            &[LUMBERJACK],
            "any; profile=mana-production; 0B Orcish Lumberjack; 0B Forest",
            "mana 0; pickc 1; chk reason=ManaColor; cols R,G,G; req",
            "zone 1=G0; mana 0=R:1,G:2",
        ),
        (
            "sanctum weaver adds one chosen color per enchantment with mana reflection",
            &[SANCTUM_WEAVER, MANA_REFLECTION],
            "any; profile=mana-production; 0B Sanctum Weaver*2; 0H Mana Reflection; 0B Forest*4",
            "mana 0; chk reason 2=ManaColor; col G; req; chk mana 0=G:2; play 2 pay=3..=6; mana 1; col G; req",
            "mana 0=G:6",
        ),
        (
            "lotus blossom counts its petals from last known info after sacrifice",
            &[LOTUS_BLOSSOM],
            "any; profile=mana-production; 0B Lotus Blossom",
            "to_choice; opt y; settle; to_main 0; mana 0; recover; col U; req",
            "zone 0=G0; mana 0=U:1",
        ),
        (
            "utopia sprawl adds its chosen color without the stack",
            &[UTOPIA_SPRAWL],
            "any; profile=mana-production; 0H Utopia Sprawl; 0B Forest*2",
            "cast 0; t 1; pay 2; choice; col U; settle; recover; mana 1; req",
            "stack=0; mana 0=G:1,U:1",
        ),
        (
            "forsaken monument adds one {C} a tap, and none for {G}",
            &[FORSAKEN_MONUMENT, SOL_RING],
            "any; profile=mana-production; 0B Forsaken Monument; 0B Sol Ring; 0B Forest",
            "mana 1; req; chk mana 0=C:3; mana 2; req",
            "stack=0; mana 0=C:3,G:1",
        ),
        (
            "gauntlet of power adds the chosen color to any player's basic land",
            &[GAUNTLET_OF_POWER],
            "any; profile=mana-production; 0H Gauntlet of Power; 0B Plains*5; 1B Forest; 1B Island; libs Forest*4",
            "cast 0; pay 1..=5; choice; col G; settle; to_main 1; mana 6; req; chk mana 1=G:2; mana 7; req",
            "stack=0; mana 0=-; mana 1=U:1,G:2",
        ),
        (
            "gauntlet of power with no color chosen adds nothing",
            &[GAUNTLET_OF_POWER],
            "any; profile=mana-production; 0B Gauntlet of Power; 0B Forest",
            "mana 1; req; recover",
            "stack=0; mana 0=G:1",
        ),
        (
            "forbidden orchard's targeted trigger waits on the stack, even when tapped to pay",
            &[FORBIDDEN_ORCHARD, SOL_RING],
            "any; profile=mana-production; 0B Forbidden Orchard*2; 0H Sol Ring",
            "mana 0; col U; t p1; chk stack=1; chk mana 0=U:1; chk tok 1=0; settle; chk tok 1:Spirit Token=1; to_main 0; cast 2; mana 1; col G; pay -; t p1; chk stack=2; chk tok 1=1; settle",
            "tok 1:Spirit Token=2; tok 0=0; zone 2=B",
        ),
    ]);

    // CR 106.6: split combination mana retains Dragon spend restriction.
    let mut g = setup(
        &[CRUCIBLE],
        "any; profile=mana-production; 0B Crucible of the Spirit Dragon; 0B Plains*2; 0L Plains*4",
    );
    exec(
        &mut g,
        "use 0 pay=1; to_main 0; use 0 pay=2; to_main 0; mana 0; pick 1; num 2; pick 0; chk reason=ManaColor; cols U,B; req",
    );
    check(&g, "ctr 0:storage=0; mana 0=-");
    let mut pool: Vec<_> = (g.state.rules.players[0].restricted_mana.iter())
        .map(|m| (m.color, m.amount.clone()))
        .collect();
    pool.sort();
    assert_eq!(pool, [(Color::U, 1.into()), (Color::B, 1.into())]);
}

#[test]
fn x_only_mana_pays_spell_ability_and_unless_pays_x() {
    use super::{continuous::MIRROR_ENTITY, entry_x::WALKING_BALLISTA};
    let mut g = setup(
        &[ROSHEEN, SOL_RING, WALKING_BALLISTA, MIRROR_ENTITY],
        "any; 0B Rosheen Meanderer; 0B Mirror Entity; 0H Sol Ring; 0H Walking Ballista",
    );
    exec(&mut g, "mana 0; cast 2; finish_undo; chk zone 2=H0");
    exec(
        &mut g,
        "cast 3; x 1; finish; settle_stack; act 1; x 2; finish; settle_stack; chk ctr 3:+1=1; chk pt 1=2/2",
    );

    let mut g = setup(
        &[super::where_x::ESPER_SENTINEL, ROSHEEN, SOL_RING],
        "any; 1B Esper Sentinel; 0B Rosheen Meanderer; 0B Plains; 0H Sol Ring; libs Island*6",
    );
    let hand1 = g.hand_cards(1).len();
    exec(
        &mut g,
        "mana 1; cast 3; pay 2; to_choice; opt y; finish; settle; chk zone 3=B",
    );
    assert_eq!(g.hand_cards(1).len(), hand1);
}
