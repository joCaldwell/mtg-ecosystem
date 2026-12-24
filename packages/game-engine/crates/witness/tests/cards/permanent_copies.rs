//! Token copies, enter-as-a-copy, provenance, morph privacy, legend/commander, and copy exceptions.
//! CR 107.4f, 113.7a, 303.4f-g, 614.1c/12a, 704.5j, 707.2-3/9, 708.2/5.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, setup};

const RELMS_SKETCHING: &str = record!("dd6601c6-810d-4883-89d2-5d31419fb1cc");
pub(super) const CACKLING_COUNTERPART: &str = record!("9e2adca5-f39c-4a09-bcce-8238ebac2c4a");
const BREEDING_POOL: &str = record!("20283c4a-f1f0-42f0-bc08-6da87474426b");
const EXALTED_ANGEL: &str = record!("2f6e9ab8-6951-4c5f-bcde-0e96e0fe87f2");
pub(super) const CLONE: &str = record!("42226b87-0746-4ebf-9fd0-108d508462af");
const SCULPTING_STEEL: &str = record!("6c85271c-c711-49b0-a72e-9e576c33714d");
const SPIKE_FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
const FILIGREE_FAMILIAR: &str = record!("b544f690-e4bf-4a5b-984d-9256518fd574");
const SPARK_DOUBLE: &str = record!("8dcb35e5-ae44-455f-86e3-4a77d496ff34");
pub(super) const PHYREXIAN_METAMORPH: &str = record!("340bbe8b-e987-4c3e-ab4e-9dee63e57d4f");
pub(super) const PHANTASMAL_IMAGE: &str =
    record!(witness_only "bde94af8-faea-41ff-8eed-ba642eac9968");
pub(super) const COPY_ENCHANTMENT: &str = record!("87bc0b1f-49ef-4c06-9049-2c148b467882");
const EMBLEM_OF_THE_WARMIND: &str = record!("86e88219-0f8e-405d-8439-c3b4acf11330");
const REST_IN_PEACE: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");

/// CR 303.4d, 303.4g: a token that's both an Aura and a creature can't enchant anything, so it isn't created.
#[test]
fn an_aura_that_is_also_a_creature_is_not_created() {
    let mut g = setup(
        &[
            record!("a20e2e1a-90d8-4073-96e9-efce86f0178e"), // Astral Dragon
            EMBLEM_OF_THE_WARMIND,
        ],
        "any; 0H Astral Dragon; 0H Emblem of the Warmind; 0B Grizzly Bears; 0B Mountain*3; 0B Island*8; libs Forest*6",
    );
    exec(
        &mut g,
        "play 1 t=2 pay=3,4; settle; cast 0; pay 6..=13; to_choice; t 1; settle_stack; recover",
    );
    check(&g, "zone 0=B; zone 1=B; tok 0=0");
}

fn the_token(g: &Game) -> ObjectId {
    let mut ids: Vec<_> = g
        .state
        .rules
        .tokens
        .keys()
        .filter_map(|c| g.state.rules.objects.get(c))
        .filter(|o| o.zone == Zone::Battlefield)
        .map(|o| o.id)
        .collect();
    ids.sort();
    let [t] = ids[..] else { panic!("{ids:?}") };
    t
}

#[test]
fn token_copies_entry_payments_morph_privacy_and_legend_rule() {
    for (pay, script) in [
        (
            true,
            "play 4 t=5 pay=0,1,2,3 prio; choice; chk reason=0:OptionalEffect; restore; flag accept; settle",
        ),
        (
            false,
            "play 4 t=5 pay=0,1,2,3 prio; choice; chk reason=0:OptionalEffect; flag decline; settle",
        ),
    ] {
        let mut g = setup(
            &[RELMS_SKETCHING, BREEDING_POOL],
            "life 0=40; 0B Island*4; 0H Relm's Sketching; 2B Breeding Pool; libs Forest*20",
        );
        exec(&mut g, script);
        let tok = the_token(&g);
        assert_eq!(g.current(tok).unwrap().tapped, !pay);
        if pay {
            reject_forged(
                &g,
                |s| {
                    s["tokens"][tok.card.0.to_string()]["spec"]
                        .as_object_mut()
                        .unwrap()
                        .remove("copied_oracle_id");
                },
                "copy provenance invariant",
            );
        }
        check(&g, &format!("life 0={}", 40 - if pay { 2 } else { 0 }));
    }

    // Face-down morph copy is a face-up nameless 2/2 with zero hidden-identity leaks.
    let mut g = setup(
        &[RELMS_SKETCHING, EXALTED_ANGEL],
        "0H Exalted Angel; 0B Island*7; 0H Relm's Sketching; libs Forest*20",
    );
    exec(
        &mut g,
        "cast_down 0; req; pay 1,2,3; settle; play 8 t=0 pay=4,5,6,7 check",
    );
    let tok = the_token(&g);
    let vals = g.characteristics(tok).unwrap();
    assert!(
        g.current(tok).unwrap().face_down.is_none()
            && vals.power == Some(2.into())
            && vals.toughness == Some(2.into())
            && vals.colors.is_empty()
    );
    let oracle = g.definition(CardId(0)).unwrap().oracle_id.clone();
    for seat in 1..4u8 {
        assert!(
            !serde_json::to_string(&g.observe_seat(seat))
                .unwrap()
                .contains(&oracle)
        );
    }

    // Pumped commander copy triggers legend rule; commander returns to command zone.
    let mut g = setup(
        &[CACKLING_COUNTERPART],
        "0B! Isamaru, Hound of Konda; 0H Giant Growth; 0H Cackling Counterpart; 0B Island*3; 0B Forest; libs Forest*20",
    );
    exec(
        &mut g,
        "play 1 t=0 pay=6 check; play 2 t=0 pay=3,4,5 prio; choice; restore",
    );
    let tok = the_token(&g);
    let d = g.req();
    assert!(matches!(d.reason, Reason::LegendRule { .. }));
    g.reply(&d, d.pick_one(&Candidate::Object { object: tok }).unwrap());
    exec(&mut g, "choice; flag cmd; settle; chk zone 0=C0");
    assert_eq!(g.characteristics(tok).unwrap().power, Some(2.into()));
}

#[test]
fn clone_sculpting_steel_and_entry_copy_exceptions() {
    // CR 707.9a: Image inherits Copycrook's attack trigger on a vanilla base
    // and adds its own sacrifice trigger. Both trigger on Image.
    mtg_witness::run(
        &[
            PHANTASMAL_IMAGE,
            record!(witness_only "ce184565-71fb-4e23-b45b-8786727d21f7"),
        ],
        "any; 0B Grizzly Bears; 0H Copycrook; 0H Phantasmal Image; 0H Giant Growth; 0H Island; 0B Island*6; 0B Forest; libs Forest*20",
        "play 1 pay=5..=8 prio; choice; pickc 0; settle; play 2 pay=9,10 prio; choice; pickc 1; settle; \
         next_turn; to_main 0; atk 2->1; choice; chk reason=0:ResolveDiscard; pickc 4; settle; \
         play 3 t=2 pay=11 prio; restore; settle",
        "zone 2=G0; zone 1=B",
    );
    let mut g = setup(
        &[CLONE, SCULPTING_STEEL, SPIKE_FEEDER, FILIGREE_FAMILIAR],
        "any; 0H Spike Feeder; 0B Filigree Familiar; 0H Clone*2; 0H Sculpting Steel; 0B Island*12; 0B Forest*3; libs Forest*20",
    );
    exec(
        &mut g,
        "play 0 pay=17,18,19 check; play 2 pay=5,6,7,8 prio; choice; restore; pickc 0; settle; chk ctr 2:+1=2; \
         play 3 pay=9,10,11,12 prio; choice; pickc 1; settle; play 4 pay=13,14,15,16 prio; choice; pickc 3; settle",
    );
    assert_eq!(
        g.current(g.obj(4)).unwrap().copy,
        g.current(g.obj(3)).unwrap().copy
    );

    // Spark Double (nonlegendary +1/+1 or +1 loyalty) and Phyrexian Metamorph (artifact exception).
    let mut g = setup(
        &[
            EXALTED_ANGEL,
            SPARK_DOUBLE,
            PHYREXIAN_METAMORPH,
            CLONE,
            super::planeswalker::JACE,
        ],
        "0B Isamaru, Hound of Konda; 0B Jace Beleren; 0B Exalted Angel; 0H Spark Double*2; 0H Phyrexian Metamorph; 0H Clone; 0B Island*16; libs Forest*20",
    );
    exec(
        &mut g,
        "play 3 pay=7..=10 prio; choice; pickc 0; settle; play 4 pay=11..=14 prio; choice; pickc 1; settle; \
         cast 5; hyb life; pay 15..=17; choice; pickc 2; settle; play 6 pay=18..=21 prio; choice; pickc 5; settle",
    );
    check(
        &g,
        "zone 0=B; zone 1=B; zone 3=B; zone 4=B; ctr 3:+1=1; ctr 4:loyalty=4",
    );
    for (card, art) in [(3, false), (4, false), (5, true), (6, true)] {
        let c = g.characteristics(g.obj(card)).unwrap();
        assert!(!c.legendary && c.has_type(CardKind::Artifact) == art);
    }

    // CR 113.7a, 603.10a: a copy's death trigger names the card whose values
    // had it, once the copier is gone.
    let mut g = setup(
        &[
            PHYREXIAN_METAMORPH,
            record!("d1a60f44-7696-49ee-91fb-cab5b3102962"), // Wurmcoil Engine
        ],
        "any; 0B Wurmcoil Engine; 0H Phyrexian Metamorph; 0H Murder; 0B Island*3; 0B Swamp*3; libs Forest*20",
    );
    exec(
        &mut g,
        "cast 1; hyb life; pay 3..=5; choice; pickc 0; settle; play 2 t=1 pay=6..=8 prio; pass 4; req; \
         chk zone 1=G0; chk stack=1; recover",
    );
    let row = g.observe_seat(1).view.stack.pop().unwrap();
    let wurmcoil = &g.state.rules.cards[&CardId(0)].oracle_id;
    assert_eq!(row.triggered.unwrap().oracle_id.as_ref(), Some(wurmcoil));

    // CR 704.5j, 707.2: a permanent that entered as a copy is as legendary as what it copied.
    let mut g = setup(
        &[CLONE],
        "0B Isamaru, Hound of Konda; 0H Clone; 0B Island*4; libs Forest*20",
    );
    exec(
        &mut g,
        "play 1 pay=2..=5 prio; choice; pickc 0; choice; restore",
    );
    assert!(matches!(g.req().reason, Reason::LegendRule { .. }));
    exec(&mut g, "pickc 1; settle; chk zone 0=G0; chk zone 1=B");
    // CR 613.1d, 701.54c: a nonlegendary copy becomes legendary as the Ring-bearer.
    let mut g = setup(
        &[SPARK_DOUBLE, super::ring::ESCAPE],
        "0B Isamaru, Hound of Konda; 0H Spark Double; 0H Birthday Escape; 0B Island*5; libs Forest*20",
    );
    exec(
        &mut g,
        "play 1 pay=3..=6 prio; choice; pickc 0; settle; chk zone 0=B; chk zone 1=B; \
         cast 2; pay 7; choice; pickc 1; choice",
    );
    assert!(matches!(g.req().reason, Reason::LegendRule { .. }));
    exec(&mut g, "pickc 1; settle; chk zone 0=G0; chk zone 1=B");

    // Copied Aura chooses host as it enters; with no legal host, goes to graveyard (or exile under RIP).
    let mut g = setup(
        &[COPY_ENCHANTMENT, EMBLEM_OF_THE_WARMIND, REST_IN_PEACE],
        "0B Isamaru, Hound of Konda; 0B Grizzly Bears; 0H Emblem of the Warmind; 0H Copy Enchantment; 1H Copy Enchantment; 0B Mountain*2; 0B Island*3; 1B Island*3; 1B Rest in Peace; libs Forest*20",
    );
    exec(
        &mut g,
        "play 2 t=0 pay=5,6 prio; settle; play 3 pay=7,8,9 prio; choice; pickc 2; choice; restore; pickc 1; settle; chk attach 3=1; \
         to_main 1; play 4 pay=10,11,12 prio; choice; pickc 2; settle; chk zone 4=E",
    );
}
