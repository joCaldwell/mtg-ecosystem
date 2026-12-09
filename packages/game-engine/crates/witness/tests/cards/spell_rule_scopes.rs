//! Spell rules reading face, CDA power, chosen creature type, and multi-type scopes on cast/stack.
//! CR 208.2a, 601.2f, 611.3a.
use mtg_core::testkit::*;
use mtg_witness::{exec, record, run_cases, setup};

const GORECLAW: &str = record!("befb211f-37ca-4083-98d4-9ff1f28be3f2");
const URZAS_INCUBATOR: &str = record!("b380c04b-0bce-4328-8f0a-1425e48bee72");
const BOSK_BANNERET: &str = record!("b84dedfd-4020-444f-ac5a-54c65c0d0378");
const SPELLBREAKER_BEHEMOTH: &str = record!("cba07472-7212-4411-a9f9-38a48870ad69");
const EVERBARK_SHAMAN: &str = record!("cf319bc8-2aed-4c2c-8ae0-b669d2cf613e");
const DUNGROVE_ELDER: &str = record!("32083c9f-04c6-4b6f-9e24-cc8f3cae3e3e");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");

fn quote(g: &Game, card: u32) -> ManaCost {
    let oid = &g.state.rules.cards[&CardId(card)].oracle_id;
    let obs = g.observe_seat(0);
    let handle = &obs
        .view
        .objects
        .iter()
        .find(|o| o.zone == Zone::Hand { owner: PlayerId(0) } && &o.oracle_id == oid)
        .unwrap()
        .handle;
    g.quote_cast_cost(PlayerId(0), handle, None).unwrap()
}

/// CR 208.2a, 601.2f, 611.3a: cost reductions (power + CDA, dual-subtype deduplication, chosen
/// creature type) and uncounterable scope on the stack.
#[test]
fn a_spell_rule_reads_the_spell_as_it_is_cast() {
    use Color::{B, G};
    let cost = |generic: i64, colored: &[Color]| ManaCost {
        generic: Quantity::from(generic),
        colored: colored.to_vec(),
    };

    // Goreclaw reads printed power (Dreadmaw 6, Bears 2) and CDA power (Dungrove Elder = 4 Forests).
    let g = setup(
        &[GORECLAW, DUNGROVE_ELDER],
        "any; seed=70; 0B Goreclaw, Terror of Qal Sisma; 0H Colossal Dreadmaw; 0H Grizzly Bears; \
         0H Dungrove Elder; 0B Forest*4; libs Island*8",
    );
    assert_eq!(quote(&g, 1), cost(2, &[G, G]));
    assert_eq!(quote(&g, 2), cost(1, &[G]));
    assert_eq!(quote(&g, 3), cost(0, &[G]));
    g.checked_recoverable();

    // Bosk Banneret reduces Treefolk Shaman once, Shaman once, Dinosaur zero.
    let g = setup(
        &[BOSK_BANNERET, EVERBARK_SHAMAN],
        "any; seed=70; 0B Bosk Banneret; 0H Everbark Shaman; 0H Vampire Nighthawk; \
         0H Colossal Dreadmaw; libs Island*8",
    );
    assert_eq!(quote(&g, 1), cost(3, &[G]));
    assert_eq!(quote(&g, 2), cost(0, &[B, B]));
    assert_eq!(quote(&g, 3), cost(4, &[G, G]));
    g.checked_recoverable();

    // Urza's Incubator (named Dinosaur) reduces Dreadmaw by {2}, not Grizzly Bears.
    let mut g = setup(
        &[URZAS_INCUBATOR],
        "any; seed=70; 0H Urza's Incubator; 0H Colossal Dreadmaw; 0H Grizzly Bears; \
         0B Forest*3; libs Island*8",
    );
    exec(&mut g, "play 0 pay=3,4,5 prio; choice");
    let d = g.req();
    let dino = mtg_contracts::kir::CreatureType::from_name("Dinosaur").unwrap();
    let ans = d.pick_one(&Candidate::CreatureType { kind: dino }).unwrap();
    g.reply(&d, ans);
    exec(&mut g, "settle");
    assert_eq!(quote(&g, 1), cost(2, &[G, G]));
    assert_eq!(quote(&g, 2), cost(1, &[G]));
    g.checked_recoverable();

    // Spellbreaker Behemoth stops Counterspell on Dreadmaw (6) but not Grizzly Bears (2).
    let cards = &[SPELLBREAKER_BEHEMOTH, COUNTERSPELL];
    let board = "any; seed=70; 0B Spellbreaker Behemoth; 0H Colossal Dreadmaw; 0H Grizzly Bears; \
                 0B Forest*6; 1H Counterspell; 1B Island*2; libs Island*8";
    run_cases(&[
        (
            "Dreadmaw uncounterable",
            cards,
            board,
            "play 1 pay=3,4,5,6,7,8 prio; pass; cast 9; t s0; pay 10,11; recover; settle",
            "zone 1=B",
        ),
        (
            "Bears countered",
            cards,
            board,
            "play 2 pay=3,4 prio; pass; cast 9; t s0; pay 10,11; recover; settle",
            "zone 2=G0",
        ),
    ]);
}
