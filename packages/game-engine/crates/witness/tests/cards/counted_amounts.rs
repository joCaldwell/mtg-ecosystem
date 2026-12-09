//! Evaluated amounts and entry counters (CR 107.1a, 122.6, 608.2h, 613.4c, 614.12).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{CounterKind, SetExpr, StaticEffect, Verb, ZoneExpr};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, run_cases, setup};

const WIGHT_OF_PRECINCT_SIX: &str = record!("6397c046-4c59-4f0b-9b44-2a804eb95edf");
const BENALISH_HONOR_GUARD: &str = record!("0595b074-8f25-469d-9e82-ed60c4a7a2cd");
const DEATH_BARON: &str = record!("99024aa8-5687-4d38-8a4b-feef42d6c1ff");
const STORM_HERD: &str = record!("30aa362b-7ab1-486e-9802-1171e0dc2416");
const GHOULCALLER_GISA: &str = record!("0dd894cb-1968-471c-af08-ea7ec5ce8428");
const ENDLESS_RANKS: &str = record!("69d4ecac-4735-4667-bfc1-c8800b436d08");
const INFERNAL_CONTRACT: &str = record!("4372205f-45e6-49c7-b1fd-13a41e20d4de");
const DIREGRAF_COLOSSUS: &str = record!("fd62ad01-601f-4250-bc2a-8ef3982e45c4");
const GATEKEEPER_GARGOYLE: &str = record!("a175de44-3a7e-4165-8f9a-8173c0df13d6");

fn evaluated_tokens(d: &Definition) -> bool {
    crate::has_verb(
        d,
        |verb| matches!(verb, Verb::CreateTokens { count, .. } if count.as_fixed().is_none()),
    )
}

#[test]
fn counted_static_modifications_recount_as_objects_move() {
    let mut g = setup(
        &[WIGHT_OF_PRECINCT_SIX, BENALISH_HONOR_GUARD],
        "any; 0B Wight of Precinct Six; 0B Benalish Honor Guard; 0B Isamaru, Hound of Konda; \
         1B Isamaru, Hound of Konda; 1B Grizzly Bears; 0H Lightning Bolt; 0B Mountain; \
         1G Grizzly Bears; 1G Lightning Bolt; 0G Grizzly Bears",
    );
    check(&g, "pt 0=2/2; pt 1=3/2");
    exec(&mut g, "play 5 t=4 pay=6 check");
    check(&g, "zone 4=G1; pt 0=3/3; pt 1=3/2");
}

#[test]
fn token_counts_use_current_life_or_the_sacrificed_creatures_power() {
    assert!(evaluated_tokens(&mtg_witness::lower(STORM_HERD)));
    let g = run(
        &[STORM_HERD],
        "any; life 0=6; 0H Storm Herd; 0B Plains*10",
        "play 0 pay=1,2,3,4,5,6,7,8,9,10 check",
        "zone 0=G0; tok 0:Pegasus Token=6",
    );
    assert!(g.has_keyword(
        g.tokens(0, Some("Pegasus Token"))[0],
        KeywordAbility::Flying
    ));

    let mut g = setup(
        &[GHOULCALLER_GISA],
        "any; 0B Ghoulcaller Gisa; 0B Colossal Dreadmaw; 0B Swamp",
    );
    assert!(evaluated_tokens(g.copiable_definition(g.obj(0)).unwrap()));
    exec(&mut g, "act 0; pay 2");
    let d = g.expect_decision(0, Reason::SacrificeCost);
    assert_eq!(d.candidates, [Candidate::Object { object: g.obj(1) }]);
    exec(&mut g, "pickc 1; settle_order");
    check(&g, "zone 1=G0; tok 0:Zombie Token=6");
}

#[test]
fn halves_and_entry_counters() {
    let ranks = mtg_witness::lower(ENDLESS_RANKS);
    let printed = format!("{:?}", ranks.triggered);
    assert!(
        printed.contains("Half") && !printed.contains("round_up: true"),
        "{printed}"
    );
    assert!(evaluated_tokens(&ranks));
    let gargoyle = mtg_witness::lower(GATEKEEPER_GARGOYLE);
    assert!(gargoyle.static_abilities.iter().any(|a| matches!(
        &a.effect,
        StaticEffect::EntersWithCounters {
            kind: CounterKind::PlusOnePlusOne,
            per: Some(SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            }),
            ..
        }
    )));

    run_cases(&[
        (
            "Infernal Contract rounds half of seven up",
            &[INFERNAL_CONTRACT],
            "any; life 0=7; 0H Infernal Contract; 0B Swamp*3",
            "play 0 pay=1,2,3 check",
            "life 0=3",
        ),
        (
            "Diregraf Colossus counts only Zombies in its controller's graveyard",
            &[DIREGRAF_COLOSSUS, DEATH_BARON],
            "any; 0H Diregraf Colossus; 0B Swamp*3; 0G Death Baron; 0G Diregraf Colossus; 0G Grizzly Bears; 1G Death Baron",
            "play 0 pay=1,2,3 check",
            "zone 0=B; ctr 0:+1=2; pt 0=4/4",
        ),
    ]);
}
