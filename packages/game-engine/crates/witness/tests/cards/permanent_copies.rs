//! Token copies, enter-as-a-copy, provenance, morph privacy, legend/commander, and copy exceptions.
//! CR 107.4f, 113.7a, 119.4, 601.3, 603.10a, 614.1c/12a, 704.5f/j, 707.2-3/5/8a/9, 708.2/5, 715.3a.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const RELMS_SKETCHING: &str = record!("dd6601c6-810d-4883-89d2-5d31419fb1cc");
const CACKLING_COUNTERPART: &str = record!("9e2adca5-f39c-4a09-bcce-8238ebac2c4a");
const BREEDING_POOL: &str = record!("20283c4a-f1f0-42f0-bc08-6da87474426b");
const EXALTED_ANGEL: &str = record!("2f6e9ab8-6951-4c5f-bcde-0e96e0fe87f2");
const LIQUIMETAL_COATING: &str = record!("f4bdc551-c2eb-4a34-a3e3-b4a017c925af");
const CLONE: &str = record!("42226b87-0746-4ebf-9fd0-108d508462af");
const SCULPTING_STEEL: &str = record!("6c85271c-c711-49b0-a72e-9e576c33714d");
const SPIKE_FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
const FILIGREE_FAMILIAR: &str = record!("b544f690-e4bf-4a5b-984d-9256518fd574");
const GISA_AND_GERALF: &str = record!("20e94d0f-6887-45f8-a137-877011d786c6");
const DIREGRAF_GHOUL: &str = record!("6048fc70-0dcc-4b54-977d-16e240225f82");
const SPARK_DOUBLE: &str = record!("8dcb35e5-ae44-455f-86e3-4a77d496ff34");
const PHYREXIAN_METAMORPH: &str = record!("340bbe8b-e987-4c3e-ab4e-9dee63e57d4f");
const VESUVA: &str = record!("4001b868-ada1-43f4-92e2-27ab0e80c913");
const CURSED_MIRROR: &str = record!("4d67e2a7-4aa7-44cc-853b-500d7aac046d");
const COPY_ENCHANTMENT: &str = record!("87bc0b1f-49ef-4c06-9049-2c148b467882");
const EMBLEM_OF_THE_WARMIND: &str = record!("86e88219-0f8e-405d-8439-c3b4acf11330");
const FLICKERWISP: &str = record!("b23a3d30-6b8e-4aad-890f-db0c3af43ace");
const REST_IN_PEACE: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");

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

pub(crate) fn shown(g: &Game) -> [Vec<Option<String>>; 4] {
    std::array::from_fn(|seat| {
        let mut s: Vec<_> = g
            .observe_seat(seat as u8)
            .view
            .objects
            .iter()
            .filter(|r| r.token.is_some() || r.copied_oracle_id.is_some())
            .map(|r| r.copied_oracle_id.clone())
            .collect();
        s.sort();
        s
    })
}

pub(crate) fn shown_to_all(printed: &[Option<&str>]) -> [Vec<Option<String>>; 4] {
    let mut p: Vec<_> = printed.iter().map(|s| s.map(str::to_owned)).collect();
    p.sort();
    std::array::from_fn(|_| p.clone())
}

pub(crate) fn oracle_of(g: &Game, card: CardId) -> String {
    g.definition(card).unwrap().oracle_id.clone()
}

pub(crate) fn assert_forged_printed_refused(g: &Game, token: ObjectId, printed: Option<&str>) {
    let mut f: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let spec = f["state"]["tokens"][token.card.0.to_string()]["spec"]
        .as_object_mut()
        .unwrap();
    if let Some(p) = printed {
        spec.insert("copied_oracle_id".into(), p.into());
    } else {
        spec.remove("copied_oracle_id");
    }
    f["state_sha256"] = mtg_contracts::digest(&f["state"]).unwrap().into();
    let err = Game::restore(g.prepared.as_ref().clone(), &f.to_string())
        .err()
        .expect("forged copy restored");
    assert!(err.contains("copy provenance invariant"), "{err}");
}

/// Token copies: shockland (pay/decline/1-life + batch order + provenance + forged refusal),
/// face-down morph privacy, pumped commander legend/command return, and coated Saga lore.
#[test]
fn token_copies_entry_payments_morph_privacy_commander_and_saga() {
    for (start, pay, script) in [
        (
            40,
            true,
            "play 4 t=5 pay=0,1,2,3 prio; choice; chk reason=0:OptionalEffect; restore; flag accept; settle",
        ),
        (
            40,
            false,
            "play 4 t=5 pay=0,1,2,3 prio; choice; chk reason=0:OptionalEffect; restore; flag decline; settle",
        ),
        (1, false, "play 4 t=5 pay=0,1,2,3 check"),
    ] {
        let mut g = setup(
            &[RELMS_SKETCHING, BREEDING_POOL],
            &format!(
                "life 0={start}; 0B Island*4; 0H Relm's Sketching; 2B Breeding Pool; libs Forest*20"
            ),
        );
        exec(&mut g, script);
        let tok = the_token(&g);
        let c = g.current(tok).unwrap();
        assert!(
            g.state.rules.cards[&tok.card].owner == PlayerId(0)
                && c.controller == PlayerId(0)
                && c.tapped == !pay
        );
        assert_eq!(
            g.state.rules.tokens[&tok.card].definition.name,
            "Breeding Pool"
        );
        let pool_oid = oracle_of(&g, CardId(5));
        assert_eq!(shown(&g), shown_to_all(&[Some(&pool_oid)]));
        assert_eq!(
            shown(&restore_snapshot(&g, &g.snapshot().unwrap())),
            shown(&g)
        );
        assert!(
            g.observe_seat(1)
                .view
                .objects
                .iter()
                .filter(|r| r.token.is_some())
                .all(|r| r.oracle_id.is_empty())
        );
        if pay {
            assert_forged_printed_refused(&g, tok, Some(&oracle_of(&g, CardId(4))));
            assert_forged_printed_refused(&g, tok, None);
            let occs: Vec<_> = g.trace().occurrences().collect();
            let lost = occs
                .iter()
                .find(|o| {
                    matches!(
                        o.proposed,
                        ProposedEvent::LoseLife {
                            player: PlayerId(0),
                            ..
                        }
                    )
                })
                .unwrap();
            let cr = occs.iter().find(|o| o.actual.creation.is_some()).unwrap();
            assert!(lost.id.batch == cr.id.batch && lost.id.path < cr.id.path);
        }
        check(
            &g,
            &format!(
                "life 0={}; ctrl 5=2; tap 5=n",
                start - if pay { 2 } else { 0 }
            ),
        );
    }

    // Face-down morph copy: face-up nameless colorless 2/2, zero leaks, forged refusal.
    let mut g = setup(
        &[RELMS_SKETCHING, EXALTED_ANGEL],
        "0H Exalted Angel; 0B Island*7; 0H Relm's Sketching; libs Forest*20",
    );
    exec(&mut g, "cast_down 0; req; pay 1,2,3; settle");
    let oracle = oracle_of(&g, CardId(0));
    let mentions = |g: &Game| -> [usize; 4] {
        std::array::from_fn(|s| {
            let t = serde_json::to_string(&g.observe_seat(s as u8)).unwrap();
            t.matches(&oracle).count() + t.matches("Exalted Angel").count()
        })
    };
    let before = mentions(&g);
    assert_eq!(&before[1..], [0, 0, 0]);
    exec(&mut g, "play 8 t=0 pay=4,5,6,7 check");
    let tok = the_token(&g);
    let vals = g.characteristics(tok).unwrap();
    assert!(
        !g.current(tok).unwrap().face_down
            && vals.kind == CardKind::Creature
            && vals.subtypes.is_empty()
            && vals.colors.is_empty()
    );
    assert_eq!(
        (vals.power.clone(), vals.toughness.clone()),
        (Some(2.into()), Some(2.into()))
    );
    let id = &g.state.rules.tokens[&tok.card];
    assert!(
        matches!(
            id.spec,
            tokens::TokenTemplate::TokenCopy {
                original_face_down: true,
                ..
            }
        ) && id.definition.face_down.is_none()
    );
    assert_eq!((mentions(&g), shown(&g)), (before, shown_to_all(&[None])));
    assert_forged_printed_refused(&g, tok, Some(&oracle));
    let rest = restore_snapshot(&g, &g.snapshot().unwrap());
    assert_eq!(
        (
            mentions(&rest),
            shown(&rest),
            rest.characteristics(tok).unwrap()
        ),
        (before, shown_to_all(&[None]), vals)
    );

    // Pumped commander Isamaru -> 2/2 legendary non-commander -> legend rule -> command zone.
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
    assert!(
        matches!(d.reason, Reason::LegendRule { .. })
            && d.candidates == [tok, g.obj(0)].map(|object| Candidate::Object { object })
    );
    g.reply(&d, d.pick_one(&Candidate::Object { object: tok }).unwrap());
    assert!(matches!(
        g.next_choice().reason,
        Reason::CommanderReturn {
            designation: CardId(0),
            ..
        }
    ));
    exec(&mut g, "restore; flag cmd; settle");
    let vals = g.characteristics(tok).unwrap();
    assert!(vals.legendary && vals.power == Some(2.into()) && vals.toughness == Some(2.into()));
    check(&g, "zone 0=C0");
    assert!((0..4).all(|s| g.observe_seat(s).view.commanders.len() == 1));
    assert_eq!(
        restore_snapshot(&g, &g.snapshot().unwrap())
            .characteristics(tok)
            .unwrap(),
        vals
    );

    // Coated Saga token copy enters with lore=1 and triggers Chapter I library search.
    let mut g = setup(
        &[RELMS_SKETCHING, LIQUIMETAL_COATING],
        "0B The Birth of Meletis; 0B Liquimetal Coating; 0H Relm's Sketching; 0B Island*4; libs Forest*20",
    );
    let before = g.counters(g.obj(0), mtg_contracts::kir::CounterKind::Lore);
    exec(
        &mut g,
        "use 1 t=0 check; play 2 t=0 pay=3,4,5,6 prio; choice; restore",
    );
    assert_eq!(g.req().reason, Reason::SearchLibrary);
    exec(&mut g, "pick -; settle");
    let tok = the_token(&g);
    assert_eq!(
        g.counters(tok, mtg_contracts::kir::CounterKind::Lore),
        1.into()
    );
    assert_eq!(
        g.counters(g.obj(0), mtg_contracts::kir::CounterKind::Lore),
        before
    );
}

/// Clone & Sculpting Steel enter-as-copy (Spike Feeder, Filigree Familiar copy-of-copy, Gisa and
/// Geralf granted cast) and copy exceptions (Spark Double, Phyrexian Metamorph, Vesuva).
#[test]
fn clone_sculpting_steel_and_entry_copy_exceptions() {
    let mut g = setup(
        &[CLONE, SCULPTING_STEEL, SPIKE_FEEDER, FILIGREE_FAMILIAR],
        "any; 0H Spike Feeder; 0B Filigree Familiar; 0H Clone*2; 0H Sculpting Steel; 0H Murder; 0B Island*12; 0B Swamp*3; 0B Forest*3; libs Forest*20",
    );
    exec(
        &mut g,
        "play 0 pay=21,22,23 check; play 2 pay=6,7,8,9 prio; choice; restore; pickc 0; settle",
    );
    check(&g, "ctr 2:+1=2");
    assert_eq!(
        g.characteristics(g.obj(2)).unwrap(),
        g.characteristics(g.obj(0)).unwrap()
    );
    let f_oid = oracle_of(&g, CardId(0));
    assert_eq!(shown(&g), shown_to_all(&[Some(&f_oid)]));
    exec(&mut g, "act 2.1; act 2.1; req; restore");
    check(&g, "zone 2=G0; stack=2");
    exec(
        &mut g,
        "settle; play 3 pay=10,11,12,13 prio; choice; pickc 1; settle; play 4 pay=14,15,16,17 prio; choice; pickc 3; settle",
    );
    check(&g, "life 0=48");
    assert_eq!(
        g.current(g.obj(4)).unwrap().copy,
        g.current(g.obj(3)).unwrap().copy
    );
    let fam_oid = oracle_of(&g, CardId(1));
    assert_eq!(shown(&g), shown_to_all(&[Some(&fam_oid), Some(&fam_oid)]));
    let h = g.hand_cards(0).len();
    exec(&mut g, "play 5 t=3 pay=18,19,20 check");
    assert_eq!(g.hand_cards(0).len(), h);
    check(&g, "zone 3=G0");

    // Clone copies opponent's Gisa and Geralf -> casts Diregraf Ghoul from GY -> dies in response.
    let mut g = setup(
        &[CLONE, GISA_AND_GERALF, DIREGRAF_GHOUL],
        "2B Gisa and Geralf; 0H Clone; 0G Diregraf Ghoul; 0H Murder; 0B Island*4; 0B Swamp*4; libs Forest*20",
    );
    exec(
        &mut g,
        "play 1 pay=4,5,6,7 prio; choice; pickc 0; settle; cast_grant 2@1; pay 8; play 3 t=1 pay=9,10,11 prio; settle",
    );
    check(&g, "zone 1=G0; zone 2=B; tap 2=y");

    // Spark Double (nonlegendary +1/+1 or +1 loyalty), Metamorph (artifact -> Clone), chained Vesuva.
    let mut g = setup(
        &[
            EXALTED_ANGEL,
            SPARK_DOUBLE,
            PHYREXIAN_METAMORPH,
            CLONE,
            VESUVA,
            super::planeswalker::JACE,
        ],
        "0B Isamaru, Hound of Konda; 0B Jace Beleren; 0B Exalted Angel; 0H Spark Double*2; 0H Phyrexian Metamorph; 0H Clone; 0B Vesuva; 0H Vesuva; 0B Island*16; libs Forest*92",
    );
    exec(
        &mut g,
        "play 3 pay=9,10,11,12 prio; choice; pickc 0; settle; play 4 pay=13,14,15,16 prio; choice; pickc 1; settle; \
         cast 5; hyb life; pay 17,18,19; choice; pickc 2; settle; play 6 pay=20,21,22,23 prio; choice; pickc 5; settle",
    );
    check(
        &g,
        "zone 0=B; zone 1=B; zone 3=B; zone 4=B; ctr 3:+1=1; ctr 4:loyalty=4",
    );
    for (card, art) in [(3, false), (4, false), (5, true), (6, true)] {
        let c = g.characteristics(g.obj(card)).unwrap();
        assert!(!c.legendary && c.has_type(CardKind::Artifact) == art);
    }
    // CR 707.2, 707.9b: a sampled Metamorph keeps the Angel and the artifact exception.
    let (world, budget) = (SearchWorldWitness::new(&g), Budget::unlimited());
    let cap = world.capture(PlayerId(0), budget).unwrap();
    let forest = oracle_id(&g.prepared.catalog, "Forest");
    let proposal = super::search_projection::proposal(&cap, forest);
    let SampleBuildOutcome::Complete { game, .. } = world.build(&cap, proposal, budget) else {
        panic!()
    };
    let view = game.test_game().observe_seat(1).view;
    let printed = oracle_of(&g, CardId(5));
    let meta = view
        .objects
        .iter()
        .find(|o| o.oracle_id == printed)
        .unwrap();
    let c = meta.characteristics.as_ref().unwrap();
    assert!(
        meta.values_oracle_id() == oracle_of(&g, CardId(2))
            && c.has_type(CardKind::Creature)
            && c.has_type(CardKind::Artifact)
    );
    exec(
        &mut g,
        "land 8; choice; pickc 7; choice; pickc 9; settle; chk tap 8=y; chk subtypes 8=Island",
    );

    // CR 400.7, 402.3: neither replay order can identify Vesuva’s original Island.
    let mut g = setup(
        &[VESUVA, BREEDING_POOL],
        "any; 1B Island; 1H Island; 0H Vesuva; 0H Regress; 0B Breeding Pool; 0B Forest*2; libs Forest*92",
    );
    exec(
        &mut g,
        "land 2; choice; pickc 0; settle; cast 3; t 0; mana 4; pick 1; pay 5,6; settle",
    );
    let mut other = g.fork();
    for (a, b) in [(0, 1), (1, 0)] {
        let replay = |game: &mut Game, island| {
            exec(game, &format!("to_main 1; land {island}; to_main 0"));
            let (steps, Err(SearchRejection::UnsupportedHistory(_))) =
                SearchWorldWitness::new(game).capture_with_progress(PlayerId(0), Budget::new(1))
            else {
                panic!()
            };
            (game.observe_seat(0), steps)
        };
        assert_eq!(replay(&mut g, a), replay(&mut other, b));
    }

    // Cursed Mirror is an Angel with haste until cleanup; a Clone of it stays one (CR 514.2,
    // 611.2a, 707.2). Search still refuses the temporary copy.
    let mut g = setup(
        &[CURSED_MIRROR, CLONE, EXALTED_ANGEL],
        "0B Exalted Angel; 0H Cursed Mirror; 0H Clone; 0B Mountain; 0B Island*6; libs Forest*20",
    );
    exec(
        &mut g,
        "play 1 pay=3,4,5 prio; choice; pickc 0; settle; play 2 pay=6,7,8,9 prio; choice; pickc 1; settle; chk has_kw 1=Haste; restore; recover",
    );
    let search = SearchWorldWitness::new(&g).capture(PlayerId(0), Budget::unlimited());
    let Err(SearchRejection::UnsupportedHistory(path)) = search else {
        panic!()
    };
    assert!(path.ends_with("].state"), "COR-28: {path}");
    exec(&mut g, "next_turn");
    check(&g, "has_kw 2=Haste; subtypes 2=Angel; kind 1=Artifact");

    // A copied Aura chooses its host as it enters (CR 303.4f). With none it doesn't enter: from the
    // stack it heads to the graveyard (Rest in Peace exiles it), from exile it stays there (CR 303.4g).
    let mut g = setup(
        &[
            COPY_ENCHANTMENT,
            EMBLEM_OF_THE_WARMIND,
            FLICKERWISP,
            REST_IN_PEACE,
        ],
        "0B Isamaru, Hound of Konda; 0B Grizzly Bears; 1>0B Copy Enchantment; 0H Emblem of the Warmind; 0H Copy Enchantment; 0H Flickerwisp; 1H Copy Enchantment; 0B Mountain*2; 0B Island*3; 0B Plains*3; 1B Island*3; 1B Rest in Peace; libs Forest*20",
    );
    exec(
        &mut g,
        "play 3 t=0 pay=7,8 prio; settle; play 4 pay=9,10,11 prio; choice; pickc 3; choice; restore; pickc 1; settle; chk attach 4=1; restore; recover; \
         play 5 pay=12,13,14 prio; choice; pickc 2; settle; to End; choice; pickc 3; settle; chk zone 2=E; restore; recover; \
         to_main 1; play 6 pay=15,16,17 prio; choice; pickc 3; settle; chk zone 6=E; restore; recover",
    );
}
