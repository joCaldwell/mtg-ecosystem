//! CR 109.2b, 115.2b, 400.7a, 601.2c, 602.2b, 608.2b, 611.2c, 702.16b: cross-zone spell/permanent targets & color changes.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const VENSER: &str = record!("0f41cefc-d6ff-4db7-ba35-502b7e081de1");
const UNSUBSTANTIATE: &str = record!("c387f46f-ad91-4964-8dc6-acefe537fe3c");
const REPRIEVE: &str = record!("f0449cbd-855c-4c20-a1f5-f76a395d8d39");
const VERDICT: &str = record!("0230de18-8d15-4cfa-9d42-7ccddd9f9570");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const CHAOSLACE: &str = record!("08842aa3-f923-46e9-a106-f542331e9cc1");
const ERSATZ_GNOMES: &str = record!("ea016b84-7f77-42e7-bd14-2e62a1e35f3b");
const CRIMSON_ACOLYTE: &str = record!("969626f0-19d9-47ae-8766-4d59269e389c");
const BLIND_SEER: &str = record!("f905b72d-734a-44e8-b118-c8de889994a9");

#[test]
fn stack_publications_follow_the_committed_resolution() {
    use VisibleStackOutcome::*;
    use VisibleTableEvent::*;
    let mut g = setup(
        &[REPRIEVE, THINK_TWICE, COUNTERSPELL],
        "any; profile=cross-zone-targets; unstarted; 0H Think Twice; 1H Reprieve; 0H Counterspell; 0B Island*4; 1B Plains*2; libs Forest*6",
    );
    exec(&mut g, "cast 0; pay 3,4; pass; req");
    assert_eq!(g.observe_seat(1).view.passed, [PlayerId(0)]);
    exec(&mut g, "cast 1");
    let (_, events) = g.advance_with_table_events(Budget::unlimited());
    assert!(matches!(events[0].as_slice(), [Pushed { .. }]));
    exec(&mut g, "t s0; pay 7,8; pass 3; req");
    let mut counter = g.fork();
    exec(&mut g, "pass");
    let (_, events) = g.advance_with_table_events(Budget::unlimited());
    check(&g, "zone 0=H0; hand 1=1");
    for (viewer, seat) in events.into_iter().enumerate() {
        assert!(
            matches!(seat.as_slice(), [
            Resolving { handle, .. },
            Departed { outcome: Removed, destination: Some(Zone::Hand { owner: PlayerId(0) }), successor, .. },
            Batch { cause: VisibleBatchCause::Resolution { stack } },
            Drawn { player: PlayerId(1), count },
            Departed { outcome: Resolved, destination: Some(Zone::Graveyard { owner: PlayerId(1) }), .. }
        ] if *count == 1.into() && stack == handle && successor.is_some() == (viewer == 0)),
            "{seat:?}"
        );
    }
    g.checked_recoverable();
    exec(&mut counter, "cast 2; t s0; pay 5,6; pass 4");
    let (_, events) = counter.advance_with_table_events(Budget::unlimited());
    assert!(
        matches!(events[0].as_slice(), [
        Resolving { .. }, Departed { outcome: Countered { by }, destination: Some(Zone::Graveyard { .. }), .. },
        Departed { handle, outcome: Resolved, .. }
    ] if by == handle),
        "{events:?}"
    );
    exec(&mut counter, "pass 4");
    let (_, events) = counter.advance_with_table_events(Budget::unlimited());
    assert!(matches!(
        events[0].as_slice(),
        [
            Resolving { .. },
            Departed {
                outcome: Fizzled,
                ..
            }
        ]
    ));
    check(&counter, "zone 0=G0; hand 1=0");
    counter.checked_recoverable();
}

#[test]
fn cross_zone_spell_or_permanent_targets_and_color_changes() {
    run_cases(&[
        (
            "blind seer colors spell on stack",
            &[BLIND_SEER, CRIMSON_ACOLYTE],
            "any; profile=cross-zone-targets; unstarted; 0B Blind Seer; 0H Grizzly Bears; 1B Crimson Acolyte; 0B Island; 0B Forest*2; 0B Plains; libs Forest*6",
            "cast 1; pay 4,5; act 0; chk reason=Targets; t s0; pay 3,6; pass 4; col B; req",
            "col 1=B",
        ),
        (
            "blind seer colors permanent",
            &[BLIND_SEER, CRIMSON_ACOLYTE],
            "any; profile=cross-zone-targets; unstarted; 0B Blind Seer; 0H Grizzly Bears; 1B Crimson Acolyte; 0B Island; 0B Forest*2; 0B Plains; libs Forest*6",
            "act 0; chk reason=Targets; t 2; pay 3,6; pass 4; col B; req",
            "col 2=B",
        ),
        (
            "venser bounces uncounterable supreme verdict from the stack",
            &[VENSER, VERDICT],
            "any; profile=cross-zone-targets; unstarted; 1H Venser, Shaper Savant; 0H Supreme Verdict; 0>1B Sol Ring; 0B Plains*2; 0B Island*2; 1B Island*4; libs Forest*6",
            "cast 1; pay 3..=6; pass; cast 0; pay 7..=10; pass 4; req; chk reason=1:Targets; t s0; req; recover; pass 4; req",
            "zone 1=H0; stack=0",
        ),
        (
            "unsubstantiate bouncing stack commander triggers CommanderReturn",
            &[UNSUBSTANTIATE],
            "any; profile=cross-zone-targets; unstarted; 1H Unsubstantiate; 0H! Isamaru, Hound of Konda; 0B Plains; 1B Island*2; libs Forest*6",
            "cast 1; pay 2; pass; cast 0; t s0; pay 3,4; pass 4; req; chk reason=0:CommanderReturn; flag cmd; req; recover",
            "zone 1=C0; stack=0",
        ),
        (
            "twincast copying unsubstantiate retargets between stack and creature",
            &[UNSUBSTANTIATE, THINK_TWICE, TWINCAST],
            "any; profile=cross-zone-targets; unstarted; 0H Think Twice; 0H Twincast; 1H Unsubstantiate; 0B Grizzly Bears; 0B Sol Ring; 0B Island*4; 1B Island*2; libs Forest*6",
            "cast 0; pay 5,6; pass; cast 2; t s0; pay 9,10; pass 3; cast 1; t s1; pay 7,8; pass 4; req; chk reason=ResolveEntityChoice; chk has_offer=3; chk no_offer=4; t 3; req; recover; pass 4; req",
            "zone 3=H0",
        ),
        (
            "chaoslace red fizzles unsummon via protection; ersatz gnomes colorless persists onto permanent",
            &[CHAOSLACE, ERSATZ_GNOMES, CRIMSON_ACOLYTE],
            "any; profile=cross-zone-targets; unstarted; 0H Unsummon; 1H Chaoslace; 1B Crimson Acolyte; 0H Grizzly Bears; 0B Ersatz Gnomes; 0B Island; 0B Forest*2; 1B Mountain; libs Forest*6",
            "cast 0; t 2; pay 5; pass; cast 1; t s0; pay 8; pass 4; req; chk col 0=R; pass 4; req; chk zone 0=G0; chk zone 2=B; cast 3; pay 6,7; act 4; t s0; pass 4; req; chk col 3=-; pass 4; req; recover",
            "zone 3=B; col 3=-; inc 3=2",
        ),
        (
            "a mode that names a spell or creature beside one that names a creature",
            &[record!("71d178b3-e5ca-4576-83f7-8dce74758acd"), THINK_TWICE],
            "any; 0H Brutal Expulsion; 1H Think Twice; 1B Grizzly Bears; 0B Island*2; 0B Mountain*2; 1B Island*2",
            "pass; cast 1; pay 7,8; pass 3; cast 0; mode 0,1; t s0 | 2; pay 3..=6; req; recover; settle",
            "zone 1=H1; zone 2=E",
        ),
    ]);
}

/// CR 406.3a, 608.2b, 702.62b. Check suspended status and the
/// identity of the card in exile again at resolution.
#[test]
fn surviving_target_zones() {
    run_cases(&[
        (
            "the card is no longer suspended after the first removal",
            &[
                record!("b86b1878-65a9-48df-9727-1e80683d7e86"),
                record!("9cdc9f99-c6fa-40cd-90b0-e47d43a8cc3c"),
            ],
            "any; 0H Search for Tomorrow; 0H Fury Charm*2; 0B Mountain*4; 0B Forest; libs Island*5",
            "req; exile_hand 0; pay 7; cast 1; t 0; pay 3,4; cast 2; t 0; pay 5,6; choice; chk ctr 0:time=0; recover; flag decline; settle",
            "zone 0=E; zone 1=G0; zone 2=G0",
        ),
        (
            "one choice covers both a suspended card and a nonland permanent",
            &[
                record!("9cdc9f99-c6fa-40cd-90b0-e47d43a8cc3c"),
                record!("048f4bb9-c5da-42d4-9af0-bd8754afce1a"),
            ],
            "any; 0H Search for Tomorrow; 0H Venser's Diffusion; 0B Island*3; 0B Forest; 1B Grizzly Bears; libs Island*4",
            "req; exile_hand 0; pay 5; cast 1; chk offer_objs=6,0; t 0; pay 2,3,4; recover; settle",
            "zone 0=H0; zone 6=B",
        ),
        (
            "only a face-up card in exile goes to its owner's graveyard",
            &[record!("2903bd66-6948-445b-a18a-12e2ce1a86c3")],
            "any; 0H Pull from Eternity; 0B Plains; 1E Grizzly Bears; 1G Llanowar Elves; libs Forest*4",
            "cast 0; chk offer_objs=2; t 2; pay 1; settle; recover",
            "zone 2=G1",
        ),
    ]);
}
