//! CR 701.36a, 702.40, 702.101, 702.137, 707.8a/10g: extort, spectacle, storm, disturb, spell copying.
use super::*;
use mtg_witness::{exec, run_cases, setup};

const SYNDIC: &str = record!("8f5c52d2-0583-4c94-a043-15b2118877fa");
const SKEWER: &str = record!("c43b616e-ef87-4c12-810b-a1a3260168fa");
const CHATTER: &str = record!("7e6c7b57-bd6a-4ac8-bcab-c3a879f479c2");
const GRAPE: &str = record!("ebd2d760-5ad8-4027-b124-171822f3edfe");
const WEATHER: &str = record!("3a091f7b-efc9-4aaa-9da8-157ef8099a36");
const COUNTER: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const BEGGAR: &str = record!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const WAKE_THE_REFLECTIONS: &str = record!("211868ca-662b-4054-bf50-c9e16bb58c49");
const LANTERN: &str = record!("67a025eb-6e65-435c-becb-b51085175292");
const LIGHT_UP_THE_STAGE: &str = record!("8d286376-f386-43ab-a9bd-8478fb9e2497");
const DUALCASTER: &str = record!("8eb7c0a5-6190-40de-b473-2d1daa3bbe28");
const CHAIN: &str = record!("ea14c26b-bf2f-48b4-b879-6e63069ded1f");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const MIRARI: &str = record!("8f6a2fce-719e-4745-80d3-aabce5c9bafa");

// CR 601.2i, 603.3, 608.2h, 707.10c: keep the cast's X and latest
// targets after the original leaves. Each copy may change its own target.
#[test]
fn counted_spell_copies() {
    run_cases(&[
        (
            "commander casts from the command zone",
            &[record!("0af5f9f4-04d6-4701-be1f-65d4a0940737")],
            "any; 0C! Isamaru, Hound of Konda; 0H Empyrial Storm*2; 0B Plains*7",
            "play 1 pay=3..=8 check; chk tok 0:Angel Token=1; play 0 pay=9 check; to_turn 0; to_main 0; play 2 pay=3..=8 check",
            "tok 0:Angel Token=3",
        ),
        (
            "the permanent spell copy enters before the original and each triggers",
            &[record!("92ac307e-6531-4465-8870-07988458f5d4")],
            "any; 0C! Isamaru, Hound of Konda; 0H Hatut Zeraze Strike Force; 1B Sol Ring; 2B Sol Ring; 0B Plains*5",
            "play 0 pay=4; play 1 pay=5..=8 prio; choice; chk zone 1=S; t 2; choice; t 3; settle",
            "zone 1=B; tok 0:Hatut Zeraze Strike Force=1; zone 2=G1; zone 3=G2",
        ),
        (
            "the first spell with X keeps its announced value on the optional copy",
            &[
                record!("36d6d6c0-721c-40c3-b81f-4f027fcf847e"),
                record!("3428287b-cfd5-45bc-b5f9-1e3f5a425a68"),
            ],
            "0B Owlin Spiralmancer; 0H Mind Spring; 0B Island*4; libs Island*6",
            "play 1 x=2 pay=2..=5 prio; choice; opt y; settle",
            "hand 0=4; lib 0=2; zone 1=G0",
        ),
        (
            "two copies after Redirect and Counterspell",
            &[
                record!("a5424e33-ff4e-4c82-8aa9-9d25ced7830a"),
                record!("74a7d880-5a49-412b-af4d-0b4cdb8453ee"),
                COUNTER,
            ],
            "any; 0H Photon Blast Barrage; 0H Redirect; 0H Counterspell; 1B Grizzly Bears*3; 0B Mountain*4; 0B Island*4",
            "play 0 x=2 t=3 pay=6..=9 prio; chk stack=2; cast 1; t s0; pay 10,11; choice; t 4; req; cast 2; t s0; pay 12,13; pass 4; req; chk zone 0=G0; restore; choice; pick -; choice; pickc 5; settle",
            "dmg 3=0; dmg 4=1; dmg 5=1",
        ),
        (
            "own cast trigger reads half X",
            &[record!("6bd872b2-5c40-4e11-9a7f-0136a51b0642")],
            "any; 0H Hydroid Krasis; 0B Forest*3; 0B Island*3; libs Island*5",
            "cast 0; x 4; pay 1..=6; settle",
            "life 0=42; hand 0=2; ctr 0:+1=4",
        ),
        (
            "cast trigger reads a countered X spell's X",
            &[
                record!("a9946ea0-bf0e-4c9c-a3c6-21337a5029ab"),
                record!("3428287b-cfd5-45bc-b5f9-1e3f5a425a68"),
                COUNTER,
            ],
            "any; 0B Zaxara, the Exemplary; 0H Mind Spring; 1H Counterspell; 0B Island*5; 1B Island*2; libs Island*5",
            "cast 1; x 3; pay 3..=7; pass; cast 2; t s0; pay 8,9; settle",
            "zone 1=G0; hand 0=0; tok 0=1; ctr T0:+1=3",
        ),
    ]);
}

#[test]
fn storm_disturb_chain_of_smog_and_dualcaster_scenarios() {
    run_cases(&[
        (
            "chatterstorm copies even when original is countered",
            &[CHATTER, COUNTER],
            "any; profile=r4-cost-witness; 1H Lightning Bolt; 0H Chatterstorm; 1H Counterspell; 1B Mountain; 0B Forest*2; 1B Island*2; libs Island*3",
            "pass; play 0 t=p0 pay=3 check; cast 1; pay 4,5; pass; cast 2; t s0; pay 6,7; settle",
            "tok 0:Squirrel Token=1; zone 1=G0",
        ),
        (
            "grapeshot storm retargets and weather the storm ignores copies",
            &[GRAPE, WEATHER],
            "any; profile=r4-cost-witness; 0H Lightning Bolt; 0H Grapeshot; 0H Weather the Storm; 0B Mountain*3; 0B Forest*2; 0H Lightning Bolt; 0B Mountain; 2B Grizzly Bears; libs Island*3",
            "play 0 t=p1 pay=3 check; play 8 t=p2 pay=9 check; cast 1; t p1; pay 4,5; choice; chk reason=ResolveEntityChoice; chk no_offer=p1; recover; pickc 10; choice; chk reason=ResolveEntityChoice; recover; pickp 2; settle; chk life 1=36; chk life 2=36; chk dmg 10=1; play 2 pay=6,7 prio; settle",
            "life 0=52",
        ),
        (
            "only the next matching cast this turn is copied",
            &[record!("c51ed6e3-813b-49c4-b1de-7f92a77f8f6e")],
            "any; 0H Galvanic Iteration*2; 0H Lightning Bolt*3; 0B Island*2; 0B Mountain*4; libs Island*8",
            "play 0 pay=5,7 check; play 2 t=p1 pay=8 prio; recover; choice; pick -; settle; \
             play 3 t=p1 pay=9 check; chk life 1=31; play 1 pay=6,10 check; \
             to_turn 0; to_main 0; play 4 t=p2 pay=7 check",
            "life 1=31; life 2=37",
        ),
        (
            "dualcaster copies live bolt; mirari's copy retargets",
            &[DUALCASTER, COUNTER, MIRARI],
            "any; profile=r4-cost-witness; 0H Lightning Bolt; 0H Dualcaster Mage; 0H Counterspell; 0B Mountain*4; 0B Island*2; 0B Mirari; 0B Mountain*3; libs Island*3",
            "cast 0; t p1; pay 3; choice; opt y; pay 10..=12; choice; chk reason=ResolveEntityChoice; pickp 2; cast 1; pay 4..=6; choice; chk reason=Targets; t s0; choice; chk reason=ResolveEntityChoice; recover; pick -; settle",
            "life 1=34; life 2=37",
        ),
        (
            "CR 702.144a, 707.10c: demonstrate copies for you, then one opponent retargets their own",
            &[record!("163baf58-b35d-4f2b-aa53-8384b8b5800a")],
            "any; profile=r4-cost-witness; 0H Replication Technique; 0B Island*5; 0B Grizzly Bears; 0B Sol Ring; 1B Llanowar Elves; libs Island*3",
            "cast 0; t 6; pay 1..=5; choice; chk reason=0:OptionalEffect; opt y; choice; chk reason=0:ResolveEntityChoice; chk title 0=Your copy · Replication Technique; pickc 7; choice; pickp 1; choice; chk reason=1:ResolveEntityChoice; chk title 1=Your copy · Replication Technique; chk prompt 1=Choose a new target · was Grizzly Bears; pickc 8; settle",
            "tok 0:Grizzly Bears=1; tok 0:Sol Ring=1; tok 0=2; tok 1:Llanowar Elves=1; tok 1=1",
        ),
        (
            "demonstrate with one opponent left gives them the copy without asking",
            &[record!("163baf58-b35d-4f2b-aa53-8384b8b5800a")],
            "any; profile=r4-cost-witness; 0H Replication Technique; 0B Island*5; 0B Grizzly Bears; 0B Sol Ring; 1B Llanowar Elves; libs Island*3",
            "concede 2; concede 3; cast 0; t 6; pay 1..=5; choice; opt y; choice; pickc 7; choice; chk reason=1:ResolveEntityChoice; pickc 8; settle",
            "tok 0=2; tok 1:Llanowar Elves=1",
        ),
        (
            "dualcaster fizzles when target bolt countered",
            &[DUALCASTER, COUNTER],
            "any; profile=r4-cost-witness; 0H Lightning Bolt; 0H Dualcaster Mage; 0H Counterspell; 0B Mountain*4; 0B Island*2; libs Island*3",
            "cast 0; t p1; pay 3; cast 1; pay 4..=6; choice; t s0; cast 2; t s0; pay 7,8; settle",
            "life 1=40",
        ),
    ]);

    // Chain of Smog: targeted player controls each copy and retargets back and forth.
    let mut g = setup(
        &[CHAIN],
        "any; profile=r4-cost-witness; 0H Chain of Smog; 0B Swamp*2; libs Island*3",
    );
    exec(&mut g, "cast 0; t p1; pay 1,2");
    let mut prev = g.state.rules.stack.last().unwrap().id;
    for (copier, target) in [(1u8, 0u8), (0, 1)] {
        exec(
            &mut g,
            &format!(
                "choice; chk reason={copier}:OptionalEffect; opt y; choice; chk reason={copier}:ResolveEntityChoice; recover; pickp {target}; req; chk reason=Priority; chk stack=1; restore"
            ),
        );
        let copy = g.state.rules.stack.last().unwrap();
        assert!(copy.id > prev && copy.controller == PlayerId(copier));
        assert_eq!(copy.player_targets, [PlayerId(target)]);
        prev = copy.id;
    }
    exec(
        &mut g,
        "choice; chk reason=1:OptionalEffect; opt n; settle; chk stack=0",
    );

    // Disturb permanent & Aura enter transformed back-face up and exile front-face up on departure.
    let mut g = setup(
        &[BEGGAR],
        "any; profile=r4-cost-witness; 0G Beloved Beggar; 0B Plains*6; 1H Murder; 1B Swamp*3; libs Island*3",
    );
    exec(&mut g, "cast_back 0; pay 1..=6; settle; chk zone 0=B");
    assert_eq!(g.obj(0).face, CardFace::Back);
    exec(
        &mut g,
        "restore; pass; play 7 t=0 pay=8..=10 check; chk zone 0=E; recover",
    );
    assert_eq!(g.obj(0).face, CardFace::Front);

    let mut g = setup(
        &[LANTERN],
        "any; profile=r4-cost-witness; 0G Lantern Bearer; 1B Grizzly Bears; 1H Murder; 1B Swamp*3; 0B Island*3; libs Island*3",
    );
    exec(
        &mut g,
        "cast_back 0; t 1; pay 6..=8; settle; chk zone 0=B; chk attach 0=1",
    );
    assert_eq!(g.obj(0).face, CardFace::Back);
    exec(
        &mut g,
        "restore; pass; play 2 t=1 pay=3..=5 check; chk zone 0=E",
    );
    assert_eq!(g.obj(0).face, CardFace::Front);
}

#[test]
fn extort_spectacle_and_copied_double_faced_permanent_spell() {
    // Extort offers {W} or {B}, rejects off-color {U} and wrong seat, drains 1 from each opponent.
    for (basic, col, col_str) in [("Plains", Color::W, "W"), ("Swamp", Color::B, "B")] {
        let mut g = setup(
            &[SYNDIC],
            &format!(
                "any; profile=r4-cost-witness; 0B Syndic of Tithes; 0H Lightning Bolt; 0B Mountain; 0B {basic}; libs Island*3"
            ),
        );
        exec(
            &mut g,
            "cast 1; t p2; pay 2; choice; chk reason=0:OptionalEffect; recover",
        );
        assert!(g.observe_seat(1).decision.is_none());
        let d = g.next_test_decision();
        let off = HybridPayment::Mana(Color::U);
        assert!(
            d.pick_one(&mtg_witness::outcome(&[off])).is_err()
                && g.quote_resolution_hybrid_payment(d.player, off).is_err()
        );
        let ok = d
            .pick_one(&mtg_witness::outcome(&[HybridPayment::Mana(col)]))
            .unwrap();
        assert!(g.respond(PlayerId(1), d.id, ok).is_err());
        exec(
            &mut g,
            &format!(
                "hyb {col_str}; pay 3; settle; chk life 0=43; chk life 1=39; chk life 2=36; chk life 3=39"
            ),
        );
    }

    // Spectacle quote in hand and exile flips once an opponent loses life.
    let mut g = setup(
        &[SKEWER, LIGHT_UP_THE_STAGE],
        "any; profile=r4-cost-witness; 0H Skewer the Critics; 0H Lightning Bolt*2; 0B Mountain*3; 0H Light Up the Stage; 0B Mountain*3; 0L Skewer the Critics; libs Island*3",
    );
    exec(
        &mut g,
        "play 6 pay=7..=9 check; chk zone 10=E; play 1 t=p0 pay=3 check",
    );
    let quote = |g: &Game, z: Zone| {
        let o = g.observe_seat(0);
        let h = &o
            .view
            .objects
            .iter()
            .find(|o| o.oracle_id == "c43b616e-ef87-4c12-810b-a1a3260168fa" && o.zone == z)
            .unwrap()
            .handle;
        g.quote_alternative_cast_cost(PlayerId(0), h).unwrap()
    };
    assert!(
        quote(&g, Zone::Hand { owner: PlayerId(0) }).is_none() && quote(&g, Zone::Exile).is_none()
    );
    exec(&mut g, "play 2 t=p1 pay=4 check");
    assert_eq!(
        (
            quote(&g, Zone::Hand { owner: PlayerId(0) })
                .unwrap()
                .0
                .as_str(),
            quote(&g, Zone::Exile).unwrap().0.as_str()
        ),
        ("spectacle", "spectacle")
    );
    exec(
        &mut g,
        "cast 0; chk reason=0:AdditionalCosts; add_cost spectacle; t p1; pay 5; settle; chk life 0=37; chk life 1=34; recover",
    );

    // Copied double-faced permanent spell keeps both faces, back face up; countering records Countered; populate copies back face up.
    let mut cat = mtg_witness::catalog(&[BEGGAR, WAKE_THE_REFLECTIONS, TWINCAST, COUNTER]);
    let copier = cat
        .definitions
        .iter_mut()
        .find(|d| d.name == "Twincast")
        .unwrap();
    (copier.oracle_id, copier.name) = (
        "c6b478b9-c6e0-4cbc-a21a-0dc774570448".into(),
        "Synthetic Permanent Spell Copier".into(),
    );
    copier.spell.as_mut().unwrap().targets[0].domain = TargetDomain::stack_spells();
    assert_eq!(definition_tiers(copier).unwrap(), Tiers::EXECUTES);
    cat.definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut g = Board::from_catalog(cat, "r4-cost-witness")
        .card(
            "Beloved Beggar",
            0,
            0,
            Zone::Graveyard { owner: PlayerId(0) },
        )
        .hand(0, "Synthetic Permanent Spell Copier")
        .hand(0, "Counterspell")
        .battlefield_n(0, "Plains", 6)
        .battlefield_n(0, "Island", 4)
        .hand(0, "Wake the Reflections")
        .battlefield(0, "Plains")
        .libraries("Island", 3)
        .game(TraceMode::Detailed);
    exec(
        &mut g,
        "cast_back 0; pay 3..=8; cast 1; t s0; pay 9,10; pass 4; req; chk reason=Priority; recover",
    );
    let copy_entry = g.state.rules.stack.last().unwrap();
    let (copy_id, copy_obj) = (copy_entry.id, copy_entry.source.unwrap());
    assert!(copy_entry.paid.is_none() && copy_obj.face == CardFace::Back);
    let tok = &g.state.rules.tokens[&copy_obj.card];
    assert_eq!(
        (
            tok.definition.name.as_str(),
            tok.definition.face(CardFace::Back).unwrap().name.as_str()
        ),
        ("Beloved Beggar", "Generous Soul")
    );
    let mut countered = g.fork();
    exec(&mut countered, "cast 2; t s1; pay 11,12; pass 4");
    for _ in 0..50 {
        if matches!(&countered.state.rules.frame, Frame::Resolve { frame } if frame.cursor == 1) {
            break;
        }
        countered.advance(Budget::new(1));
    }
    let Frame::Resolve { frame } = &countered.state.rules.frame else {
        panic!("countered")
    };
    assert!(
        matches!(frame.outcomes.as_slice(), [InstructionOutcome::Countered { target, movement: Some(m) }] if *target == copy_id && m.previous == copy_obj)
    );
    exec(&mut countered, "recover; settle");
    assert_ne!(
        countered
            .state
            .rules
            .objects
            .get(&copy_obj.card)
            .map(|o| o.zone),
        Some(Zone::Battlefield)
    );
    exec(&mut g, "settle; cast 13; pay 14; pass 4; settle; recover");
    assert_eq!(
        (
            g.state.rules.objects[&copy_obj.card].zone,
            g.state.rules.objects[&copy_obj.card].face()
        ),
        (Zone::Battlefield, CardFace::Back)
    );
    let pop = g.obj(
        g.state
            .rules
            .tokens
            .keys()
            .copied()
            .find(|c| *c != copy_obj.card)
            .unwrap()
            .0,
    );
    assert_eq!(
        (
            g.zone(pop),
            pop.face,
            pop.incarnation,
            g.copiable_definition(pop).unwrap().name.as_str()
        ),
        (Some(Zone::Battlefield), CardFace::Back, 0, "Generous Soul")
    );
}
