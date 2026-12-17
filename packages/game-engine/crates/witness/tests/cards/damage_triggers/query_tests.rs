//! Query predictions from the named fixture board, checked against derived and permitted facts.
use super::*;
use mtg_contracts::kir::{Atom, Pred, ZoneExpr};
use mtg_contracts::{CreaturePowerFilter, PermanentFilter};
use mtg_core::testkit::query::{self, ObjectFacts, Tri};
use mtg_witness::exec;

const BEARS: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const CROW: &str = "000d5588-5a4c-434e-988d-396632ade42c";
const DREADMAW: &str = "08c7db90-c0cf-4482-b7ee-bb033e5996d2";
const SOL_RING: &str = "6ad8011d-3471-4369-9d68-b264cc027487";
const ANTHEM: &str = "e3886fe8-9b76-4613-8891-4ec74657c087";
const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const BOLT: &str = "4457ed35-7c10-48c8-9776-456485fdf070";
const CREATURE_LAND: &str = "ffffffff-0000-4000-8000-0000000000b0";

type Slots = u64;
const fn slots(ids: &[u8]) -> Slots {
    let (mut r, mut i) = (0, 0);
    while i < ids.len() {
        r |= 1 << ids[i];
        i += 1;
    }
    r
}
const CREATURES: Slots = slots(&[0, 1, 2, 5, 12, 13, 14, 17, 24, 25, 26, 29, 36, 38, 41, 49]);
const LANDS: Slots = slots(&[4, 5, 16, 17, 28, 29, 40, 41]);
const ARTIFACTS: Slots = slots(&[3, 15, 27, 39]);
const ENCHANTMENTS: Slots = 1 << 48;
const PERMANENTS: Slots = CREATURES | LANDS | ARTIFACTS | ENCHANTMENTS;
const FLYING: Slots = slots(&[1, 13, 25]);
const GREEN: Slots = CREATURES & !FLYING;
const STRONG: Slots = slots(&[0, 2, 5, 14, 24, 26, 38, 49]);
const TAPPED: Slots = slots(&[2, 27, 28]);
const GRAVEYARD: Slots = slots(&[6, 7, 18, 19, 30, 31, 42, 43]);
const BEAR_SUBTYPE: Slots = slots(&[0, 5, 12, 17, 24, 29, 36, 41]);
const CONTROLLED: [Slots; 4] = [
    slots(&[0, 1, 2, 3, 4, 5, 48]),
    slots(&[12, 13, 14, 15, 16, 17]),
    slots(&[24, 25, 26, 27, 28, 29]),
    slots(&[36, 38, 39, 40, 41, 49]),
];

fn make_board() -> (Game, [ObjectId; 5]) {
    let mut cat = FixtureCatalog::Witness.get().clone();
    let mut arbor = cat.definition_by_oracle_id(BEARS).unwrap().clone();
    (
        arbor.oracle_id,
        arbor.name,
        arbor.characteristics.additional_types,
    ) = (
        CREATURE_LAND.into(),
        "Synthetic Creature Land".into(),
        vec![CardKind::Land],
    );
    cat.definitions.push(arbor);
    cat.definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut cfg = ScenarioConfig::turns_permanents();
    (cfg.profile, cfg.initial.turn_step) =
        ("query-differential-witness".into(), TurnStep::PrecombatMain);
    cfg.cards.clear();
    let mut place = |o: &str, own: u8, ctrl: u8, z: Zone| {
        let id = CardId(cfg.cards.len() as u32);
        cfg.cards.push(CardSetup {
            id,
            oracle_id: o.into(),
            owner: PlayerId(own),
            controller: PlayerId(ctrl),
            zone: z,
        });
    };
    for s in 0..4 {
        for o in [BEARS, CROW, DREADMAW, SOL_RING, FOREST, CREATURE_LAND] {
            place(o, s, s, Zone::Battlefield);
        }
        for o in [BEARS, SOL_RING] {
            place(o, s, s, Zone::Graveyard { owner: PlayerId(s) });
        }
        place(BOLT, s, s, Zone::Hand { owner: PlayerId(s) });
        for _ in 0..3 {
            place(FOREST, s, s, Zone::Library { owner: PlayerId(s) });
        }
    }
    place(ANTHEM, 0, 0, Zone::Battlefield);
    place(DREADMAW, 2, 3, Zone::Battlefield);
    let prep = Prepared {
        catalog_digest: digest(&cat).unwrap(),
        catalog: Arc::new(cat),
        profile_digest: digest(&cfg).unwrap(),
        config: cfg,
        match_source: None,
        stack_limit: None,
    };
    let mut g = Game::new(prep);
    let ids @ [attacker, blocker, grown, phased, _] = [2, 12, 24, 37, 17].map(|i| g.obj(i));
    exec(&mut g, "to Attackers");
    let d = g.req();
    g.reply(&d, d.attack(vec![(attacker, PlayerId(1))]));
    exec(&mut g, "to Blockers");
    let d = g.req();
    g.reply(&d, d.block(vec![(blocker, attacker)]));
    exec(&mut g, "req");
    let objs = &mut g.state.rules.objects;
    for c in [27, 28] {
        objs.get_mut(&CardId(c)).unwrap().tapped = true;
    }
    objs.get_mut(&grown.card).unwrap().plus_one_counters = 3.into();
    objs.get_mut(&phased.card).unwrap().phased_out = Some(phasing::PhaseReturn::Direct {
        controller_at_phase_out: PlayerId(3),
    });
    g.refresh_visibility().unwrap();
    (g, ids)
}

fn core_domain(g: &Game, o: &Object, you: PlayerId, domain: &TargetDomain) -> bool {
    match domain {
        TargetDomain::BattlefieldPermanent => o.present_on_battlefield(),
        TargetDomain::ControlledBattlefieldPermanent => {
            o.present_on_battlefield() && o.controller == you
        }
        TargetDomain::GraveyardCard { .. }
        | TargetDomain::OwnGraveyardCard
        | TargetDomain::OwnGraveyardCreatureCard => {
            g.graveyard_target_legal(o, you, domain.clone())
        }
        TargetDomain::AnyDamageTarget => g.creature_or_planeswalker(o.id),
        _ => false,
    }
}

fn filters() -> Vec<(PermanentFilter, [Slots; 4])> {
    let mut out = vec![];
    for (types, inc) in [
        (vec![], PERMANENTS),
        (vec![CardKind::Creature], CREATURES),
        (vec![CardKind::Land], LANDS),
        (vec![CardKind::Artifact], ARTIFACTS),
        (vec![CardKind::Enchantment], ENCHANTMENTS),
        (vec![CardKind::Artifact, CardKind::Land], ARTIFACTS | LANDS),
    ] {
        for (non_types, exc) in [
            (vec![], 0),
            (vec![CardKind::Land], LANDS),
            (vec![CardKind::Creature], CREATURES),
        ] {
            for (non_colors, cols) in [
                (vec![], 0),
                (vec![Color::G], GREEN),
                (vec![Color::U, Color::W], FLYING | ENCHANTMENTS),
            ] {
                for (opponent, tapped) in
                    [(false, false), (true, false), (false, true), (true, true)]
                {
                    for (power, pows) in [
                        (None, PERMANENTS),
                        (
                            Some(CreaturePowerFilter::AtLeast { value: 3.into() }),
                            STRONG,
                        ),
                        (
                            Some(CreaturePowerFilter::AtMost { value: 2.into() }),
                            CREATURES & !STRONG,
                        ),
                    ] {
                        let exp = CONTROLLED.map(|own| {
                            inc & !exc
                                & !cols
                                & pows
                                & if tapped { TAPPED } else { PERMANENTS }
                                & if opponent { !own } else { PERMANENTS }
                        });
                        out.push((
                            PermanentFilter {
                                types: types.clone(),
                                non_types: non_types.clone(),
                                non_colors: non_colors.clone(),
                                opponent,
                                tapped,
                                power,
                                predicate: None,
                            },
                            exp,
                        ));
                    }
                }
            }
        }
    }
    out
}

fn sets(own: Slots) -> [(ZoneExpr, Pred, Slots); 12] {
    let ctrl = Atom::ControlledBy {
        player: PlayerExpr::you(Context::Spell),
    };
    let opp = Atom::ControlledBy {
        player: PlayerExpr::opponents(Context::Spell),
    };
    let c_with = |a| {
        let mut f = Pred::creatures();
        f.0.push(a);
        f
    };
    let mut opp_nl = Pred::nonland_permanents();
    opp_nl.0.push(opp.clone());
    [
        (ZoneExpr::Battlefield, c_with(ctrl.clone()), CREATURES & own),
        (ZoneExpr::Battlefield, Pred(vec![ctrl]), own),
        (ZoneExpr::Battlefield, Pred::creatures(), CREATURES),
        (
            ZoneExpr::Battlefield,
            Pred::nonland_permanents(),
            PERMANENTS & !LANDS,
        ),
        (ZoneExpr::Battlefield, opp_nl, PERMANENTS & !LANDS & !own),
        (
            ZoneExpr::Battlefield,
            Pred(vec![Atom::Type {
                kind: CardKind::Enchantment,
            }]),
            ENCHANTMENTS,
        ),
        (
            ZoneExpr::Battlefield,
            Pred(vec![Atom::Type {
                kind: CardKind::Artifact,
            }]),
            ARTIFACTS,
        ),
        (ZoneExpr::Graveyards, Pred::default(), GRAVEYARD),
        (
            ZoneExpr::Battlefield,
            c_with(Atom::Attacking { defender: None }),
            1 << 2,
        ),
        (ZoneExpr::Battlefield, c_with(opp), CREATURES & !own),
        (
            ZoneExpr::Battlefield,
            c_with(Atom::Keyword {
                keyword: KeywordAbility::Flying,
            }),
            FLYING,
        ),
        (
            ZoneExpr::Battlefield,
            c_with(Atom::NotKeyword {
                keyword: KeywordAbility::Flying,
            }),
            CREATURES & !FLYING,
        ),
    ]
}

fn controlled_pred(o: &impl ObjectFacts, p: PlayerId, f: &Pred) -> Tri {
    if !query::is_controlled_permanent(o, p) {
        Tri::No
    } else {
        query::matches_battlefield_pred(o, p, f)
    }
}

#[test]
fn query_matches_expected_board_sets_on_derived_and_permitted_facts() {
    let (g, [attacker, blocker, grown, phased, creature_land]) = make_board();
    let views: Vec<_> = (0..4).map(|s| g.observe_seat(s).view).collect();
    let mut filters = filters();
    let blocking = PermanentFilter {
        predicate: Some(Pred(vec![Atom::Blocking])),
        ..PermanentFilter::any().with_types([CardKind::Creature])
    };
    filters.push((blocking.clone(), [1 << blocker.card.0; 4]));
    let sacrifices = [
        Pred::creatures(),
        Pred(vec![Atom::AnyType {
            kinds: vec![CardKind::Artifact, CardKind::Land],
        }]),
        Pred(vec![Atom::Subtype {
            subtype: "Bear".into(),
        }]),
    ];
    let domains = [
        TargetDomain::BattlefieldPermanent,
        TargetDomain::ControlledBattlefieldPermanent,
        TargetDomain::GraveyardCard {
            opponents_only: false,
        },
        TargetDomain::GraveyardCard {
            opponents_only: true,
        },
        TargetDomain::OwnGraveyardCreatureCard,
        TargetDomain::OwnGraveyardCard,
        TargetDomain::AnyDamageTarget,
        TargetDomain::OpponentPlayer,
        TargetDomain::stack_spells(),
        TargetDomain::PlayerOrPlaneswalker,
        TargetDomain::AnyPlayer,
    ];
    let (mut counted, mut unproven_blockers) = ([0usize; 3], 0usize);
    for o in g.state.rules.objects.values() {
        let derived = g.object_facts(o);
        let seen: Vec<_> = views
            .iter()
            .filter_map(|v| {
                let h = g.handle_for(v.viewer, o.id).ok()?;
                Some((v, v.objects.iter().find(|x| x.handle == h)?))
            })
            .collect();
        if o.zone == Zone::Battlefield {
            assert_eq!(seen.len(), 4);
        }
        for kw in [
            KeywordAbility::Flying,
            KeywordAbility::Trample,
            KeywordAbility::Hexproof,
        ] {
            let core = Tri::from(g.has_keyword(o.id, kw));
            assert_eq!(derived.has_keyword(kw), core);
            for &(v, obj) in &seen {
                for ans in [query::in_view(v, obj).has_keyword(kw), obj.has_keyword(kw)] {
                    assert!(ans == Tri::Unknown || ans == core);
                }
            }
        }
        let bit = 1u64 << o.id.card.0;
        for seat in 0..4usize {
            let you = PlayerId(seat as u8);
            let mut verify = |exp: bool, core: Tri, perm: Vec<(Tri, Tri)>, complete: bool| {
                assert_eq!(core, Tri::from(exp));
                for (iv, al) in perm {
                    assert!(
                        (iv == Tri::Unknown || iv == core) && (al == Tri::Unknown || al == core)
                    );
                    if complete {
                        assert_eq!(iv, core);
                    } else if iv == Tri::Unknown {
                        unproven_blockers += 1;
                    }
                }
            };
            for (f, exp) in &filters {
                counted[0] += 1;
                let want = exp[seat] & bit != 0;
                assert_eq!(g.matches_permanent_filter(o.id, you, f), want);
                verify(
                    want,
                    query::matches_permanent_filter(&derived, you, f),
                    seen.iter()
                        .map(|&(v, ob)| {
                            (
                                query::matches_permanent_filter(&query::in_view(v, ob), you, f),
                                query::matches_permanent_filter(ob, you, f),
                            )
                        })
                        .collect(),
                    f != &blocking,
                );
            }
            for (z, f, exp) in &sets(CONTROLLED[seat]) {
                counted[1] += 1;
                verify(
                    exp & bit != 0,
                    query::matches_zone_pred(&derived, you, z, f),
                    seen.iter()
                        .map(|&(v, ob)| {
                            (
                                query::matches_zone_pred(&query::in_view(v, ob), you, z, f),
                                query::matches_zone_pred(ob, you, z, f),
                            )
                        })
                        .collect(),
                    true,
                );
            }
            for (f, exp) in sacrifices
                .iter()
                .zip([CREATURES, ARTIFACTS | LANDS, BEAR_SUBTYPE])
            {
                let want = exp & CONTROLLED[seat] & bit != 0;
                assert_eq!(g.sacrifice_candidates(you, f).contains(&o.id), want);
                verify(
                    want,
                    controlled_pred(&derived, you, f),
                    seen.iter()
                        .map(|&(v, ob)| {
                            (
                                controlled_pred(&query::in_view(v, ob), you, f),
                                controlled_pred(ob, you, f),
                            )
                        })
                        .collect(),
                    true,
                );
            }
            for d in &domains {
                counted[2] += 1;
                verify(
                    core_domain(&g, o, you, d),
                    query::matches_target_domain(&derived, you, d),
                    seen.iter()
                        .map(|&(v, ob)| {
                            (
                                query::matches_target_domain(&query::in_view(v, ob), you, d),
                                query::matches_target_domain(ob, you, d),
                            )
                        })
                        .collect(),
                    true,
                );
            }
        }
    }
    assert!(counted.iter().all(|n| *n > 1_000) && unproven_blockers > 0);

    // Edge cases: creature land, derived counter power, phased out, combat membership, hidden/graveyard Unknowns.
    let (view, you) = (&views[0], PlayerId(0));
    let seen = |id| {
        let h = g.handle_for(you, id).unwrap();
        query::in_view(view, view.objects.iter().find(|v| v.handle == h).unwrap())
    };
    let mut opp_nl = Pred::nonland_permanents();
    opp_nl.0.push(Atom::ControlledBy {
        player: PlayerExpr::opponents(Context::Spell),
    });
    for f in [Pred::nonland_permanents(), opp_nl] {
        assert!(
            query::matches_battlefield_pred(
                &g.object_facts(g.current(creature_land).unwrap()),
                you,
                &f
            ) == Tri::No
                && query::matches_battlefield_pred(&seen(creature_land), you, &f) == Tri::No
        );
    }
    assert_eq!(
        query::matches_battlefield_pred(&seen(creature_land), you, &Pred::creatures()),
        Tri::Yes
    );
    let strong = PermanentFilter {
        types: vec![CardKind::Creature],
        non_types: vec![],
        non_colors: vec![],
        opponent: false,
        tapped: false,
        power: Some(CreaturePowerFilter::AtLeast { value: 5.into() }),
        predicate: None,
    };
    assert!(
        query::matches_permanent_filter(&seen(grown), you, &strong) == Tri::Yes
            && query::matches_permanent_filter(&seen(creature_land), you, &strong) == Tri::No
            && g.matches_permanent_filter(grown, you, &strong)
    );
    let any = PermanentFilter {
        power: None,
        types: vec![],
        ..strong
    };
    assert!(
        g.current(phased).unwrap().phased_out.is_some()
            && query::matches_permanent_filter(&seen(phased), you, &any) == Tri::No
            && query::matches_battlefield_pred(&seen(phased), you, &Pred::creatures()) == Tri::No
    );
    assert!(
        query::matches_atom(
            &seen(attacker),
            you.into(),
            &Atom::Attacking { defender: None }
        ) == Tri::Yes
            && seen(blocker).blocking() == Tri::Yes
            && seen(grown).blocking() == Tri::Unknown
            && query::matches_permanent_filter(&seen(grown), you, &blocking) == Tri::Unknown
    );
    let hidden = VisibleObject {
        entry_selection: None,
        faces: None,
        characteristics: None,
        ..view
            .objects
            .iter()
            .find(|v| v.zone == Zone::Battlefield)
            .unwrap()
            .clone()
    };
    assert!(
        query::matches_permanent_filter(&hidden, you, &any) == Tri::Unknown
            && query::matches_battlefield_pred(&hidden, you, &Pred::creatures()) == Tri::Unknown
            && hidden.has_keyword(KeywordAbility::Flying) == Tri::Unknown
    );
    let buried = view
        .objects
        .iter()
        .find(|v| matches!(v.zone, Zone::Graveyard { .. }))
        .unwrap();
    let group = TargetDomain::PlayerGraveyardCards {
        owner_slot: 0,
        maximum: 2,
    };
    assert!(
        buried.has_keyword(KeywordAbility::Flying) == Tri::Unknown
            && seen(attacker).has_keyword(KeywordAbility::Trample) == Tri::Yes
            && seen(attacker).has_keyword(KeywordAbility::Flying) == Tri::No
    );
    assert!(
        query::matches_target_domain(buried, you, &group) == Tri::Unknown
            && query::matches_target_domain(&seen(attacker), you, &group) == Tri::No
    );
}
