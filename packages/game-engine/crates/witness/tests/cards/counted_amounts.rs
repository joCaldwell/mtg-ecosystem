//! CR 107.1a, 122.6, 608.2h, 613.4c, 614.12: dynamic static counts, evaluated token counts, halves, and entry counters.
use mtg_contracts::kir::{CounterKind, SetExpr, StaticEffect, Verb, ZoneExpr};
use mtg_core::testkit::*;
use mtg_witness::{exec, record, run, run_cases, setup};

const WIGHT: &str = record!("6397c046-4c59-4f0b-9b44-2a804eb95edf");
const HONOR_GUARD: &str = record!("0595b074-8f25-469d-9e82-ed60c4a7a2cd");
const DEATH_BARON: &str = record!("99024aa8-5687-4d38-8a4b-feef42d6c1ff");
const STORM_HERD: &str = record!("30aa362b-7ab1-486e-9802-1171e0dc2416");
const GISA: &str = record!("0dd894cb-1968-471c-af08-ea7ec5ce8428");
const ENDLESS_RANKS: &str = record!("69d4ecac-4735-4667-bfc1-c8800b436d08");
const INFERNAL_CONTRACT: &str = record!("4372205f-45e6-49c7-b1fd-13a41e20d4de");
const DIREGRAF: &str = record!("fd62ad01-601f-4250-bc2a-8ef3982e45c4");
const GARGOYLE: &str = record!("a175de44-3a7e-4165-8f9a-8173c0df13d6");

fn eval_tokens(d: &Definition) -> bool {
    crate::has_verb(
        d,
        |v| matches!(v, Verb::CreateTokens { count, .. } if count.as_fixed().is_none()),
    )
}

#[test]
fn dynamic_counts_evaluated_tokens_halves_and_entry_counters() {
    let mut g = setup(
        &[WIGHT, HONOR_GUARD],
        "any; 0B Wight of Precinct Six; 0B Benalish Honor Guard; 0B Isamaru, Hound of Konda; 1B Isamaru, Hound of Konda; 1B Grizzly Bears; 0H Lightning Bolt; 0B Mountain; 1G Grizzly Bears; 1G Lightning Bolt; 0G Grizzly Bears",
    );
    exec(
        &mut g,
        "chk pt 0=2/2; chk pt 1=3/2; play 5 t=4 pay=6 check; chk zone 4=G1; chk pt 0=3/3; chk pt 1=3/2",
    );

    assert!(eval_tokens(&mtg_witness::lower(STORM_HERD)));
    let g = run(
        &[STORM_HERD],
        "any; life 0=6; 0H Storm Herd; 0B Plains*10",
        "play 0 pay=1..=10 check",
        "zone 0=G0; tok 0:Pegasus Token=6",
    );
    assert!(g.has_keyword(
        g.tokens(0, Some("Pegasus Token"))[0],
        KeywordAbility::Flying
    ));

    let mut g = setup(
        &[GISA],
        "any; 0B Ghoulcaller Gisa; 0B Colossal Dreadmaw; 0B Swamp",
    );
    assert!(eval_tokens(g.copiable_definition(g.obj(0)).unwrap()));
    exec(
        &mut g,
        "act 0; pay 2; req; chk reason=0:SacrificeCost; chk offer_objs=1; pickc 1; settle_order; chk zone 1=G0; chk tok 0:Zombie Token=6",
    );

    let ranks = mtg_witness::lower(ENDLESS_RANKS);
    let dbg = format!("{:?}", ranks.triggered);
    assert!(dbg.contains("Half") && !dbg.contains("round_up: true") && eval_tokens(&ranks));
    assert!(
        mtg_witness::lower(GARGOYLE)
            .static_abilities
            .iter()
            .any(|a| matches!(
                &a.effect,
                StaticEffect::EntersWithCounters {
                    kind: CounterKind::PlusOnePlusOne,
                    per: Some(SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    }),
                    ..
                }
            ))
    );

    run_cases(&[
        (
            "Infernal Contract rounds half of 7 up",
            &[INFERNAL_CONTRACT],
            "any; life 0=7; 0H Infernal Contract; 0B Swamp*3",
            "play 0 pay=1..=3 check",
            "life 0=3",
        ),
        (
            "Diregraf Colossus counts own graveyard Zombies",
            &[DIREGRAF, DEATH_BARON],
            "any; 0H Diregraf Colossus; 0B Swamp*3; 0G Death Baron; 0G Diregraf Colossus; 0G Grizzly Bears; 1G Death Baron",
            "play 0 pay=1..=3 check",
            "zone 0=B; ctr 0:+1=2; pt 0=4/4",
        ),
    ]);
}
