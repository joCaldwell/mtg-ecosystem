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
const SHADOW_IN_THE_WARP: &str = record!("4d81db0d-2f56-42ac-92ce-249a34d262d4");
const SAGE_OF_THE_BEYOND: &str = record!("fc74f6a6-9064-4e1b-8dc1-446192bbc448");
const MOROPHON: &str = record!("bf418a2f-e639-4e52-9cad-5a0713a1829b");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");

fn hand_card(g: &Game, card: u32) -> ObjectHandle {
    let oid = &g.state.rules.cards[&CardId(card)].oracle_id;
    let obs = g.observe_seat(0);
    let row = obs
        .view
        .objects
        .iter()
        .find(|o| o.zone == Zone::Hand { owner: PlayerId(0) } && &o.oracle_id == oid)
        .unwrap();
    row.handle.clone()
}

fn quote(g: &Game, card: u32) -> ManaCost {
    g.quote_cast_cost(PlayerId(0), &hand_card(g, card), None)
        .unwrap()
}

/// The cost the offer to cast a card in hand carries.
fn offered_cost(g: &Game, card: u32) -> Option<ManaCost> {
    let mut asked = g.fork();
    asked.req();
    let card = hand_card(&asked, card);
    let action = Action::Cast { card };
    let seen = asked.observe_seat(0);
    let offers = seen.decision.unwrap().candidates;
    let at = (offers.iter()).position(|c| {
        *c == Candidate::Action {
            action: action.clone(),
        }
    });
    seen.decision_context.unwrap().candidates[at.unwrap()]
        .mana
        .clone()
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
    assert_eq!(offered_cost(&g, 1), Some(cost(2, &[G, G])));
    assert_eq!(offered_cost(&g, 2), None);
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
    exec(
        &mut g,
        "play 0 pay=3,4,5 prio; choice; ctype Dinosaur; settle",
    );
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

/// CR 601.2a, 601.2f, 118.7b-c: reductions qualified by the turn's cast count, the zone the cast
/// began in, and colored-only reductions that never touch generic mana.
#[test]
fn a_cost_reduction_reads_its_cast_qualifiers() {
    run_cases(&[
        (
            "Shadow in the Warp reduces only the first creature spell each turn",
            &[SHADOW_IN_THE_WARP],
            "any; seed=70; 0B Shadow in the Warp; 0H Grizzly Bears; 0H Grizzly Bears; 0B Forest*4; libs Island*8",
            "cast 1; req; chk cost=0+G; pay 3; settle; cast 2; req; chk cost=1+G; recover; pay 4,5; settle",
            "zone 1=B; zone 2=B",
        ),
        (
            "Sage of the Beyond reduces flashback from the graveyard, not a cast from hand",
            &[SAGE_OF_THE_BEYOND, THINK_TWICE],
            "any; seed=70; 0B Sage of the Beyond; 0G Think Twice; 0H Think Twice; 0B Island*3; libs Island*8",
            "cast 1; req; chk cost=0+U; recover; pay 3; settle; cast 2; req; chk cost=1+U; pay 4,5; settle",
            "zone 1=E; zone 2=G0",
        ),
        (
            "Morophon removes Bear colored mana but never generic",
            &[MOROPHON],
            "any; seed=70; 0H Morophon, the Boundless; 0H Grizzly Bears; 0B Forest*8; libs Island*8",
            "play 0 pay=2..=8 prio; choice; ctype Bear; settle; cast 1; req; chk cost=1; recover; pay 9; settle",
            "zone 1=B",
        ),
        (
            "Blood for the Blood God! costs less for each creature of any player that died this turn",
            &[
                record!("a6079dff-9479-4665-aba5-2cddefb9a2bc"),
                record!("e4bcd4ea-e7cd-4471-8f3b-18bb51d3d70c"), // Pyroclasm
            ],
            "any; 0H Blood for the Blood God!; 0H Pyroclasm; 0B Grizzly Bears; 1B Grizzly Bears*2; 0B Mountain*3; 0B Swamp*7; libs Island*9",
            "play 1 pay=5,6; cast 0; req; chk cost=5+B,B,R; pay; settle",
            "zone 0=E; life 1=32",
        ),
        (
            // CR 202.3: Glorious Anthem is 3; Nyx Weaver is a creature.
            "Nyxborn Behemoth costs less by your noncreature enchantments' mana values, then by Ezzaroot Channeler's life gained",
            &[
                record!("58e20ca7-5fe3-49ff-bee0-0388722e3cab"),
                record!("6f8bf968-0571-4582-8c04-9791e44d5df0"), // Nyx Weaver
                record!("3e72ec1f-9941-42e6-b832-58b79b44066b"),
            ],
            "any; 0B Ezzaroot Channeler; 0H Nyxborn Behemoth; 0B Glorious Anthem; 0B Nyx Weaver; 1B Glorious Anthem; 0B Forest*7",
            "cast 1; req; chk cost=7+G,G; cancel; use 0; cast 1; req; chk cost=5+G,G; pay; settle",
            "zone 1=B",
        ),
    ]);
}
