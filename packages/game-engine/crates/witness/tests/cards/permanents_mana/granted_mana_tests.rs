//! Quoted mana abilities granted by battlefield statics: Chromatic Lantern,
//! Gemhide Sliver and Abundant Growth from exact current-cut source. A granted
//! ability belongs to its recipient, which taps itself; "you" is the player
//! who activates it. Pinned CR 106.7, 109.5, 113.10, 113.10a, 302.6,
//! 605.1a, 605.3a, 613.1f, 613.7a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{
    Atom, Change, ExecutionTier, GrantedAbility, Pred, Scope, StaticEffect, definition_tiers,
};
use mtg_contracts::{ManaProduction, strict_read};
use mtg_core::{GrantedAbilityId, ManaAbilityIdentity};

const LANTERN: &str =
    include_str!("../../../../../tests/fixtures/cards/539f5396-d99a-417d-a84c-dff7930b5900.json");
const GEMHIDE: &str =
    include_str!("../../../../../tests/fixtures/cards/2c09ca09-8e62-4fe3-9b3d-61573dd2ffbc.json");
const GROWTH: &str =
    include_str!("../../../../../tests/fixtures/cards/947a2665-2f4d-4193-8768-118f85334549.json");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen granted-mana witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

/// "Creatures you control have \"{T}: Add one mana of any color.\""
const CRYPTOLITH_RITE: &str =
    include_str!("../../../../../tests/fixtures/cards/043f869d-b11c-4c0d-9591-2bf0df7bde55.json");
/// "Whenever you cast an artifact, instant, or sorcery spell, copy that
/// spell. ... This ability triggers only once each turn. (A copy of a
/// permanent spell becomes a token.)"
const JIN_GITAXIAS: &str =
    include_str!("../../../../../tests/fixtures/cards/f5daadc1-98ff-480a-82bb-fe7bfaa7b60e.json");
/// "Destroy target artifact or enchantment."
const DISENCHANT: &str =
    include_str!("../../../../../tests/fixtures/cards/a7e97fa9-4b72-4548-b854-5be5f18a6f1a.json");
/// "All creatures lose all abilities and have base power and toughness 1/1."
const HUMILITY: &str =
    include_str!("../../../../../tests/fixtures/cards/ed7bdb3e-5c51-4547-9266-76a791e0b2b0.json");
/// "When this creature enters, tap target creature an opponent controls. It
/// loses all abilities until end of turn."
const MERFOLK_TRICKSTER: &str =
    include_str!("../../../../../tests/fixtures/cards/f712aed5-d6e0-45d3-ae20-518b765ce9da.json");

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(
        [
            LANTERN,
            GEMHIDE,
            GROWTH,
            CRYPTOLITH_RITE,
            DISENCHANT,
            JIN_GITAXIAS,
            HUMILITY,
            MERFOLK_TRICKSTER,
        ]
        .map(lowered),
    );
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    catalog
}

/// Cards are numbered in order: `(name, controller, in hand)`.
fn game(cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::new(catalog(), "granted-mana-witness").step(TurnStep::PrecombatMain);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    let mut g = Game::with_trace(board.libraries("Forest", 4).prepare(), TraceMode::Detailed);
    Driver::request(&mut g, u64::MAX);
    g
}

/// Restore `g`'s snapshot with its open mana activation edited and the
/// state digest recomputed, so only state validation can reject it.
fn forged_activation(g: &Game, edit: &dyn Fn(&mut serde_json::Value)) -> Result<(), String> {
    let mut forged: serde_json::Value = strict_read(&g.snapshot().unwrap()).unwrap();
    edit(&mut forged["state"]["frame"]["activation"]);
    forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
    Game::restore(g.prepared.as_ref().clone(), &forged.to_string()).map(|_| ())
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// The grant of card `grantor`'s printed mana-granting static (CR 113.10a,
/// 613.1f): the grantor object, the static's index and the change's index.
fn grant_of(g: &Game, grantor: u32) -> GrantedAbilityId<ObjectId> {
    let d = g.definition(CardId(grantor)).unwrap();
    let (static_ability, change) = d
        .static_abilities
        .iter()
        .enumerate()
        .find_map(|(s, a)| match &a.effect {
            StaticEffect::Continuous { changes, .. } => changes
                .iter()
                .position(|c| matches!(c, Change::GrantAbility { .. }))
                .map(|c| (s as u32, c as u32)),
            _ => None,
        })
        .expect("a mana grant");
    GrantedAbilityId {
        grantor: Driver::object(g, grantor),
        static_ability,
        change,
    }
}

fn granted(g: &Game, grantor: u32) -> Candidate<Rules> {
    Candidate::ManaAbility {
        ability: ManaAbilityIdentity::Granted {
            grant: grant_of(g, grantor),
        },
    }
}

fn any_color() -> Vec<Candidate<Rules>> {
    [Color::W, Color::U, Color::B, Color::R, Color::G]
        .map(|color| Candidate::Color { color })
        .to_vec()
}

fn pick(g: &mut Game, expected: &[Candidate<Rules>], choice: Candidate<Rules>) {
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.player, PlayerId(0));
    assert_eq!(d.candidates, expected, "{:?}", d.reason);
    let answer = d.pick_one(&choice).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

fn pool(g: &Game, seat: usize) -> BTreeMap<Color, Quantity> {
    g.state.rules.players[seat]
        .mana
        .iter()
        .filter(|(_, n)| **n > Quantity::zero())
        .map(|(c, n)| (*c, n.clone()))
        .collect()
}

fn grant(d: &Definition) -> (&Scope, &[mtg_contracts::ManaAbility]) {
    let [ability] = d
        .static_abilities
        .iter()
        .filter_map(|s| match &s.effect {
            StaticEffect::Continuous {
                affects,
                changes,
                condition: None,
            } => match changes.as_slice() {
                [
                    Change::GrantAbility {
                        ability: GrantedAbility::Mana(ability),
                    },
                ] => Some((affects, std::slice::from_ref(ability))),
                _ => None,
            },
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("{} has one mana grant", d.name);
    };
    ability
}

#[test]
fn quoted_mana_grants_lower_with_distinct_recipients() {
    let c = catalog();
    let find = |name| c.definitions.iter().find(|d| d.name == name).unwrap();
    let you = Atom::ControlledBy {
        player: mtg_contracts::kir::PlayerExpr::static_controller(),
    };
    let land = Atom::Type {
        kind: CardKind::Land,
    };
    let lantern = find("Chromatic Lantern");
    let (scope, abilities) = grant(lantern);
    assert_eq!(*scope, Scope::matching(Pred(vec![land.clone(), you])));
    // The printed ability stays printed; the quoted one is granted only.
    assert_eq!(lantern.mana_abilities.len(), 1);
    for a in abilities.iter().chain(&lantern.mana_abilities) {
        assert_eq!(a.production, ManaProduction::AnyColor);
        assert!(a.costs.taps_source() && a.riders.is_empty() && a.costs.mana().is_none());
    }
    // "All Slivers": every controller's Slivers.
    let (scope, _) = grant(find("Gemhide Sliver"));
    assert_eq!(
        *scope,
        Scope::matching(Pred(vec![Atom::Subtype {
            subtype: "Sliver".into()
        }]))
    );
    let (scope, _) = grant(find("Abundant Growth"));
    assert_eq!(*scope, Scope::attached(Pred(vec![land])));
    for name in ["Chromatic Lantern", "Gemhide Sliver", "Abundant Growth"] {
        let d = find(name);
        assert!(d.capabilities.contains(&Capability::GrantedManaAbilitiesV1));
        assert!(
            !definition_tiers(d)
                .unwrap()
                .admits(ExecutionTier::HeadlessQualified)
        );
    }
}

/// CR 113.10a, 605.3a, 106.7: the Forest chooses between its intrinsic {G}
/// and the granted ability, taps itself for blue, and the blue pays for a
/// spell. The opponent's Island gains nothing.
#[test]
fn lantern_land_taps_itself_for_granted_mana_and_spends_it() {
    let mut g = game(&[
        ("Chromatic Lantern", 0, false),
        ("Forest", 0, false),
        ("Island", 1, false),
        ("Storm Crow", 0, true),
        ("Forest", 0, false),
    ]);
    let forest = Driver::object(&g, 1);
    let island = Driver::object(&g, 2);
    assert_eq!(
        g.granted_mana_abilities(forest)
            .into_iter()
            .map(|(key, _)| key)
            .collect::<Vec<_>>(),
        vec![grant_of(&g, 0)]
    );
    assert!(g.granted_mana_abilities(island).is_empty());
    // The Lantern is not a land: it keeps only its printed ability.
    assert!(g.granted_mana_abilities(Driver::object(&g, 0)).is_empty());
    assert_eq!(g.mana_abilities(island).unwrap(), vec![Color::U]);
    assert_eq!(
        g.mana_abilities(forest).unwrap(),
        vec![Color::G, Color::W, Color::U, Color::B, Color::R]
    );

    Driver::cast(&mut g, CardId(3));
    for (land, color) in [(1, Color::U), (4, Color::B)] {
        let object = Driver::object(&g, land);
        let d = Driver::request(&mut g, u64::MAX);
        let source = d
            .index(&Candidate::Action {
                action: Action::ActivateMana { object },
            })
            .unwrap();
        g.respond(
            d.player,
            d.id,
            Answer::Pay {
                pay: PayAnswer::Activate { source },
            },
        )
        .unwrap();
        let lantern = granted(&g, 0);
        pick(
            &mut g,
            &[
                Candidate::ManaAbility {
                    ability: ManaAbilityIdentity::Intrinsic { color: Color::G },
                },
                lantern.clone(),
            ],
            lantern,
        );
        pick(&mut g, &any_color(), Candidate::Color { color });
        assert!(g.current(object).unwrap().tapped);
        Driver::request(&mut g, u64::MAX);
    }
    assert_eq!(
        pool(&g, 0),
        BTreeMap::from([(Color::U, 1.into()), (Color::B, 1.into())])
    );
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    g.complete_test_mana();
    assert!(pool(&g, 0).is_empty());
    assert_eq!(g.state.rules.stack.len(), 1);
    for _ in g.live_players() {
        Driver::pass(&mut g);
    }
    Driver::request(&mut g, u64::MAX);
    assert_eq!(
        g.current(Driver::object(&g, 3)).unwrap().zone,
        Zone::Battlefield
    );
    checked(&g);
}

/// CR 302.6, 109.5: each Gemhide grants every Sliver an ability; a Sliver
/// taps only once its controller has controlled it since the turn began,
/// and the mana goes to the player who activates it. An opponent's Sliver
/// has the abilities too and publishes them.
#[test]
fn gemhide_slivers_grant_every_sliver_and_respect_summoning_sickness() {
    let mut g = game(&[("Gemhide Sliver", 0, false), ("Gemhide Sliver", 1, false)]);
    let mine = Driver::object(&g, 0);
    let theirs = Driver::object(&g, 1);
    assert_eq!(g.granted_mana_abilities(mine).len(), 2);
    assert_eq!(g.granted_mana_abilities(theirs).len(), 2);
    let QueryResult::Complete(QueryValue::Observation(view)) =
        g.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("observation");
    };
    // Each published grant names its grantor's handle and printed static,
    // and carries the granted ability.
    let handles: Vec<_> = [mine, theirs]
        .map(|o| {
            g.visible_object(PlayerId(0), g.current(o).unwrap())
                .unwrap()
                .unwrap()
                .handle
        })
        .to_vec();
    for o in view
        .view
        .objects
        .iter()
        .filter(|o| o.zone == Zone::Battlefield)
    {
        let grantors: Vec<_> = o.granted_abilities.iter().map(|a| &a.id.grantor).collect();
        assert_eq!(grantors, handles.iter().collect::<Vec<_>>());
        for a in &o.granted_abilities {
            assert_eq!(
                a.ability,
                GrantedAbility::Mana(g.granted_mana_abilities(mine)[0].1.clone())
            );
            assert_eq!(
                (a.id.static_ability, a.id.change),
                (grant_of(&g, 0).static_ability, grant_of(&g, 0).change)
            );
        }
    }
    let mut sick = g.fork();
    sick.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .attack_ready = false;
    assert!(
        !sick
            .next_test_decision()
            .candidates
            .contains(&Candidate::Action {
                action: Action::ActivateMana { object: mine }
            })
    );
    let answer = g.next_test_decision().activate_mana(mine);
    Driver::answer(&mut g, u64::MAX, answer);
    let (first, second) = (granted(&g, 0), granted(&g, 1));
    pick(&mut g, &[first, second.clone()], second);
    pick(&mut g, &any_color(), Candidate::Color { color: Color::R });
    Driver::request(&mut g, u64::MAX);
    assert_eq!(pool(&g, 0), BTreeMap::from([(Color::R, 1.into())]));
    assert!(pool(&g, 1).is_empty());
    assert!(g.current(mine).unwrap().tapped && !g.current(theirs).unwrap().tapped);
    checked(&g);
}

/// CR 303.4, 613.1f: the enchanted land has the ability, the other land
/// does not, and the draw trigger resolves.
#[test]
fn abundant_growth_grants_only_its_enchanted_land() {
    let mut g = game(&[
        ("Abundant Growth", 0, true),
        ("Forest", 0, false),
        ("Plains", 0, false),
        ("Mountain", 0, false),
    ]);
    let plains = Driver::object(&g, 2);
    let mountain = Driver::object(&g, 3);
    let hand = |g: &Game| {
        g.state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == Zone::Hand { owner: PlayerId(0) })
            .count()
    };
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    assert!(r.objects_offered().contains(&plains));
    g.respond(r.player, r.id, r.targets(vec![plains])).unwrap();
    Driver::pay(&mut g, &[1]);
    let before = hand(&g);
    while !g.state.rules.stack.is_empty() || !g.state.rules.pending_triggers.is_empty() {
        Driver::pass(&mut g);
        Driver::request(&mut g, u64::MAX);
    }
    assert_eq!(hand(&g), before + 1);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().attached_to,
        Some(AttachmentHost::Object(plains))
    );
    assert_eq!(g.granted_mana_abilities(plains).len(), 1);
    assert!(g.granted_mana_abilities(mountain).is_empty());
    let answer = g.next_test_decision().activate_mana(plains);
    Driver::answer(&mut g, u64::MAX, answer);
    let grant = granted(&g, 0);
    pick(
        &mut g,
        &[
            Candidate::ManaAbility {
                ability: ManaAbilityIdentity::Intrinsic { color: Color::W },
            },
            grant.clone(),
        ],
        grant,
    );
    pick(&mut g, &any_color(), Candidate::Color { color: Color::G });
    Driver::request(&mut g, u64::MAX);
    assert_eq!(pool(&g, 0), BTreeMap::from([(Color::G, 1.into())]));
    checked(&g);
}

/// Saved state names an exact current ability: a granted activation whose
/// slot, recipient or ability no longer matches is rejected on restore.
#[test]
fn forged_granted_mana_activations_reject() {
    let mut g = game(&[("Chromatic Lantern", 0, false), ("Forest", 0, false)]);
    let forest = Driver::object(&g, 1);
    let answer = g.next_test_decision().activate_mana(forest);
    Driver::answer(&mut g, u64::MAX, answer);
    let grant = granted(&g, 0);
    pick(
        &mut g,
        &[
            Candidate::ManaAbility {
                ability: ManaAbilityIdentity::Intrinsic { color: Color::G },
            },
            grant.clone(),
        ],
        grant,
    );
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.candidates, any_color());
    checked(&g);
    let valid = g.snapshot().unwrap();
    let base: serde_json::Value = strict_read(&valid).unwrap();
    let activation = &base["state"]["frame"]["activation"];
    let grant = &activation["slot"]["granted"];
    assert_eq!(grant["static_ability"], grant_of(&g, 0).static_ability);
    assert_eq!(forged_activation(&g, &|_| {}), Ok(()));
    let forge = |edit: &dyn Fn(&mut serde_json::Value)| forged_activation(&g, edit).unwrap_err();
    // The activation no longer names the source's current ability.
    let stale = "nested mana snapshot invariant";
    // Another change, another static, a grantor that grants nothing, or
    // the first printed slot.
    assert_eq!(forge(&|a| a["slot"]["granted"]["change"] = 1.into()), stale);
    assert_eq!(
        forge(&|a| a["slot"]["granted"]["static_ability"] = 7.into()),
        stale
    );
    assert_eq!(
        forge(&|a| a["slot"]["granted"]["grantor"] = a["source"].clone()),
        stale
    );
    assert_eq!(
        forge(&|a| {
            a.as_object_mut().unwrap().remove("slot");
        }),
        stale
    );
    // No admitted grant is restricted, so its receipt records no per-turn
    // use (CR 605.1a); a use row on a granted receipt is impossible.
    assert!(activation["paid"].is_object(), "{activation}");
    let turn = g.state.rules.turn.number;
    let evidence = "mana receipt ability evidence";
    assert_eq!(
        forge(&|a| {
            a["paid"]["ability_use"] = serde_json::json!({
                "source": a["source"].clone(),
                "kind": "mana",
                "index": 0,
                "turn": turn,
            })
        }),
        evidence
    );
    assert_eq!(
        forge(&|a| a["paid"]["previously_used"] = true.into()),
        evidence
    );
    assert_eq!(
        forge(&|a| {
            a["ability"]["production"] = serde_json::json!({"mana": "fixed", "symbols": ["G"]})
        }),
        stale
    );
}

/// CR 113.10a, 602.1: only the admitted grant shape validates. A recipient
/// filter that reads tapped status, a guarding condition, or a cost, rider
/// or restriction the activation could not keep stable rejects by name.
#[test]
fn unadmitted_mana_grant_shapes_reject() {
    let lantern = lowered(LANTERN);
    let index = lantern
        .static_abilities
        .iter()
        .position(|s| matches!(s.effect, StaticEffect::Continuous { .. }))
        .unwrap();
    let edit = |change: &dyn Fn(&mut StaticEffect)| {
        let mut d = lantern.clone();
        change(&mut d.static_abilities[index].effect);
        d.validate()
    };
    let ability = |edit_ability: &dyn Fn(&mut mtg_contracts::ManaAbility)| {
        edit(&|effect: &mut StaticEffect| {
            let StaticEffect::Continuous { changes, .. } = effect else {
                unreachable!()
            };
            let [
                Change::GrantAbility {
                    ability: GrantedAbility::Mana(ability),
                },
            ] = changes.as_mut_slice()
            else {
                unreachable!()
            };
            edit_ability(ability);
        })
    };
    assert!(edit(&|_| {}).is_ok());
    let rejected = |result: Result<(), String>| {
        assert_eq!(result.unwrap_err(), "cell:static:continuous-change");
    };
    rejected(edit(&|effect| {
        let StaticEffect::Continuous { affects, .. } = effect else {
            unreachable!()
        };
        let Scope::Matching { filter, .. } = affects else {
            unreachable!()
        };
        filter.0.push(Atom::Untapped);
    }));
    rejected(ability(&|a| {
        a.costs.0.push(mtg_contracts::CostTerm::Object {
            cost: mtg_contracts::ObjectCost::Source {
                action: mtg_contracts::ChosenCostAction::Sacrifice,
            },
        })
    }));
    rejected(ability(&|a| {
        a.costs.0.push(mtg_contracts::CostTerm::Mana {
            cost: mtg_contracts::ManaCost {
                generic: 1.into(),
                colored: vec![],
            },
        })
    }));
    rejected(ability(&|a| a.costs.0.clear()));
    // CR 602.5b: an activation condition belongs to its own admission row.
    rejected(ability(&|a| {
        a.condition = Some(mtg_contracts::kir::Cond::Among {
            player: mtg_contracts::kir::PlayerExpr::active(),
            players: mtg_contracts::kir::PlayerExpr::static_controller(),
        })
    }));
    rejected(ability(&|a| {
        a.restriction = Some(mtg_contracts::ManaActivationRestriction::OnceEachTurn)
    }));
    rejected(ability(&|a| {
        a.production = ManaProduction::Fixed { symbols: vec![] }
    }));
    // A guarded grant is rejected before its changes are read.
    let guarded = edit(&|effect| {
        let StaticEffect::Continuous { condition, .. } = effect else {
            unreachable!()
        };
        *condition = Some(mtg_contracts::kir::Cond::Among {
            player: mtg_contracts::kir::PlayerExpr::active(),
            players: mtg_contracts::kir::PlayerExpr::static_controller(),
        });
    });
    assert!(guarded.is_err());
}

/// Answer targets with `target`, pass priority and stop on an empty stack.
fn settle_on(g: &mut Game, target: ObjectId) {
    for _ in 0..40 {
        let r = Driver::request(g, u64::MAX);
        let answer = match &r.reason {
            Reason::Targets { .. } => {
                r.entity_targets(vec![TargetEntity::Object { object: target }])
            }
            Reason::Priority if g.state.rules.stack.is_empty() => return,
            Reason::Priority => mtg_witness::temporary::pass(&r),
            x => panic!("settle {x:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("stack did not settle");
}

/// The granted mana abilities each battlefield object publishes to seat 0.
fn published(g: &Game, object: ObjectId) -> usize {
    let QueryResult::Complete(QueryValue::Observation(view)) =
        g.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("observation");
    };
    let handle = g
        .visible_object(PlayerId(0), g.current(object).unwrap())
        .unwrap()
        .unwrap()
        .handle;
    view.view
        .objects
        .iter()
        .find(|o| o.handle == handle)
        .map_or(0, |o| o.granted_abilities.len())
}

/// CR 613.7, 611.2c: Merfolk Trickster's resolved "loses all abilities"
/// is later than both Gemhide grants on seat 1's Sliver, so it takes them;
/// the Sliver's own static stops existing, so seat 0's Sliver keeps only
/// its own grant (CR 613.6, 613.8a). A Gemhide that enters after the
/// effect began grants its ability to the frogged Sliver too (CR 613.7).
#[test]
fn a_resolved_removal_takes_earlier_mana_grants_only() {
    let mut g = game(&[
        ("Gemhide Sliver", 0, false),
        ("Gemhide Sliver", 1, false),
        ("Merfolk Trickster", 0, true),
        ("Island", 0, false),
        ("Island", 0, false),
        ("Gemhide Sliver", 0, true),
        ("Forest", 0, false),
        ("Forest", 0, false),
    ]);
    let mine = Driver::object(&g, 0);
    let theirs = Driver::object(&g, 1);
    assert_eq!(g.granted_mana_abilities(theirs).len(), 2);
    Driver::cast(&mut g, CardId(2));
    Driver::pay(&mut g, &[3, 4]);
    settle_on(&mut g, theirs);
    assert!(g.current(theirs).unwrap().tapped);
    assert!(g.granted_mana_abilities(theirs).is_empty());
    assert_eq!(published(&g, theirs), 0);
    assert!(g.mana_abilities(theirs).unwrap().is_empty());
    assert_eq!(g.granted_mana_abilities(mine).len(), 1);
    assert_eq!(published(&g, mine), 1);
    checked(&g);

    Driver::cast(&mut g, CardId(5));
    Driver::pay(&mut g, &[6, 7]);
    settle_on(&mut g, theirs);
    assert_eq!(g.granted_mana_abilities(theirs).len(), 1);
    assert_eq!(g.granted_mana_abilities(mine).len(), 2);
    checked(&g);
}

/// CR 613.7: Humility's removal takes Cryptolith Rite's grant when the
/// Rite is earlier, and the Rite's grant survives when it is later. The
/// later card is cast, so its timestamp is the later one.
#[test]
fn humility_takes_an_earlier_rite_grant_and_not_a_later_one() {
    for (first, later, lands, expected) in [
        ("Cryptolith Rite", "Humility", "Plains", 0),
        ("Humility", "Cryptolith Rite", "Forest", 1),
    ] {
        let mut g = game(&[
            (first, 0, false),
            ("Grizzly Bears", 0, false),
            (later, 0, true),
            (lands, 0, false),
            (lands, 0, false),
            (lands, 0, false),
            (lands, 0, false),
        ]);
        let bears = Driver::object(&g, 1);
        Driver::cast(&mut g, CardId(2));
        let cost = if later == "Humility" { 4 } else { 2 };
        Driver::pay(&mut g, &[3, 4, 5, 6][..cost]);
        for _ in g.live_players() {
            Driver::pass(&mut g);
        }
        Driver::request(&mut g, u64::MAX);
        assert!(g.state.rules.stack.is_empty(), "{later}");
        assert_eq!(g.characteristics(bears).unwrap().power, Some(1.into()));
        assert_eq!(g.granted_mana_abilities(bears).len(), expected, "{later}");
        assert_eq!(published(&g, bears), expected, "{later}");
        checked(&g);
    }
}

/// CR 113.10a, 613.1f, 400.7: a grant is named by its grantor and printed
/// static, not by its position. When the first of two Cryptolith Rites
/// leaves, the second Rite's grant keeps its id on the engine and on the
/// wire, and a saved activation naming the departed Rite's grant does not
/// restore. Disenchant destroys the first Rite (CR 701.8a).
#[test]
fn a_grant_keeps_its_id_when_an_earlier_grantor_leaves() {
    let mut g = game(&[
        ("Cryptolith Rite", 0, false),
        ("Cryptolith Rite", 0, false),
        ("Grizzly Bears", 0, false),
        ("Disenchant", 0, true),
        ("Plains", 0, false),
        ("Plains", 0, false),
    ]);
    let (first, bears) = (Driver::object(&g, 0), Driver::object(&g, 2));
    let (gone, kept) = (grant_of(&g, 0), grant_of(&g, 1));
    let keys = |g: &Game| -> Vec<_> {
        g.granted_mana_abilities(bears)
            .into_iter()
            .map(|(key, _)| key)
            .collect()
    };
    let wire = |g: &Game| {
        let result = g.observe(PlayerId(0), Budget::unlimited());
        let QueryResult::Complete(QueryValue::Observation(view)) = result else {
            panic!("observation");
        };
        let handle = g
            .visible_object(PlayerId(0), g.current(bears).unwrap())
            .unwrap()
            .unwrap()
            .handle;
        view.view
            .objects
            .into_iter()
            .find(|o| o.handle == handle)
            .unwrap()
            .granted_abilities
    };
    assert_eq!(keys(&g), vec![gone, kept]);
    let before = wire(&g);
    assert_eq!(before.len(), 2);

    Driver::cast(&mut g, CardId(3));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![first])).unwrap();
    Driver::pay(&mut g, &[4, 5]);
    settle_on(&mut g, first);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_eq!(keys(&g), vec![kept]);
    // The second Rite's published id is unchanged; a position would have
    // shifted from 1 to 0.
    assert_eq!(wire(&g), before[1..]);
    checked(&g);

    let answer = g.next_test_decision().activate_mana(bears);
    Driver::answer(&mut g, u64::MAX, answer);
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.candidates, any_color());
    assert_eq!(forged_activation(&g, &|_| {}), Ok(()));
    let err = forged_activation(&g, &|a| {
        let grantor = &mut a["slot"]["granted"]["grantor"];
        assert_eq!(*grantor, serde_json::to_value(kept.grantor).unwrap());
        *grantor = serde_json::to_value(first).unwrap();
    })
    .unwrap_err();
    assert_eq!(err, "nested mana snapshot invariant");
    checked(&g);
}

/// CR 113.7a, 608.2h, 800.4a: an activated granted mana ability exists
/// apart from its grant. Seat 1 owns the Cryptolith Rite that seat 0
/// controls. Seat 0 taps Grizzly Bears for the Rite's granted mana, and
/// seat 1 concedes while seat 0 chooses the color. The Rite leaves the
/// game, and the activation still adds the chosen mana.
#[test]
fn a_granted_mana_activation_outlives_its_departed_grantor() {
    let board = Board::new(catalog(), "granted-mana-witness")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Cryptolith Rite", 1, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false);
    let mut g = Game::with_trace(board.libraries("Forest", 4).prepare(), TraceMode::Detailed);
    Driver::request(&mut g, u64::MAX);
    let (rite, bears) = (Driver::object(&g, 0), Driver::object(&g, 1));
    assert_eq!(
        g.granted_mana_abilities(bears)
            .into_iter()
            .map(|(key, _)| key)
            .collect::<Vec<_>>(),
        vec![grant_of(&g, 0)]
    );
    let answer = g.next_test_decision().activate_mana(bears);
    Driver::answer(&mut g, u64::MAX, answer);
    assert_eq!(Driver::request(&mut g, u64::MAX).candidates, any_color());

    g.concede(PlayerId(1)).unwrap();
    pick(&mut g, &any_color(), Candidate::Color { color: Color::G });
    Driver::request(&mut g, u64::MAX);
    assert!(!g.is_live(PlayerId(1)));
    assert!(g.current(rite).is_err());
    assert_eq!(pool(&g, 0), BTreeMap::from([(Color::G, 1.into())]));
    assert!(g.current(bears).unwrap().tapped);
    checked(&g);
}

/// CR 707.10, 111.1, 113.10a: Jin-Gitaxias copies a Chromatic Lantern
/// spell, and the copy resolves into a noncreature token Lantern whose grant
/// reaches the same lands. The token's published Oracle ID names no catalog
/// definition, so each published grant carries its ability. Once Disenchant
/// destroys the printed Lantern (CR 701.8a), the simulator's policy pays
/// Storm Crow's {U} through the token's grant to a Forest.
#[test]
fn a_token_copy_grantor_publishes_and_plans_its_grant() {
    use mtg_sim::policy::{Policy, Strategy};

    let mut g = game(&[
        ("Jin-Gitaxias, Progress Tyrant", 0, false),
        ("Chromatic Lantern", 0, true),
        ("Forest", 0, false),
        ("Plains", 0, false),
        ("Plains", 0, false),
        ("Plains", 0, false),
        ("Disenchant", 0, true),
        ("Plains", 0, false),
        ("Plains", 0, false),
        ("Storm Crow", 0, true),
        ("Forest", 0, false),
    ]);
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[3, 4, 5]);
    let spell = Driver::object(&g, 1);
    settle_on(&mut g, spell);
    let lantern = Driver::object(&g, 1);
    let token = g
        .state
        .rules
        .objects
        .values()
        .find(|o| {
            o.zone == Zone::Battlefield
                && g.state.rules.tokens.contains_key(&o.id.card)
                && g.definition(o.id.card).unwrap().name == "Chromatic Lantern"
        })
        .expect("the copy resolved into a token Lantern")
        .id;
    let token_grant = GrantedAbilityId {
        grantor: token,
        ..grant_of(&g, 1)
    };
    let forest = Driver::object(&g, 2);
    let keys = |g: &Game| -> Vec<_> {
        g.granted_mana_abilities(forest)
            .into_iter()
            .map(|(key, _)| key)
            .collect()
    };
    // The copy resolved first, so its grant is earlier (CR 613.7d).
    assert_eq!(keys(&g), vec![token_grant, grant_of(&g, 1)]);
    // The token is a noncreature artifact and grants itself nothing.
    assert!(
        !g.characteristics(token)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert!(g.granted_mana_abilities(token).is_empty());

    let QueryResult::Complete(QueryValue::Observation(view)) =
        g.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("observation");
    };
    let handle = |id: ObjectId| {
        g.visible_object(PlayerId(0), g.current(id).unwrap())
            .unwrap()
            .unwrap()
            .handle
    };
    let published = |id: ObjectId| {
        let h = handle(id);
        view.view.objects.iter().find(|o| o.handle == h).unwrap()
    };
    let token_oracle = &published(token).oracle_id;
    assert!(
        g.prepared
            .catalog
            .definitions
            .iter()
            .all(|d| &d.oracle_id != token_oracle)
    );
    let ability = GrantedAbility::Mana(g.granted_mana_abilities(forest)[0].1.clone());
    let wire = &published(forest).granted_abilities;
    assert_eq!(
        wire.iter()
            .map(|a| (&a.id.grantor, &a.ability))
            .collect::<Vec<_>>(),
        vec![(&handle(token), &ability), (&handle(lantern), &ability)]
    );
    let grantor_handles = vec![handle(token), handle(lantern)];

    Driver::cast(&mut g, CardId(6));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![lantern])).unwrap();
    // Each Plains has both grants; it taps for its intrinsic {W}.
    for land in [7, 8] {
        let object = Driver::object(&g, land);
        let answer = g.next_test_decision().activate_mana(object);
        Driver::answer(&mut g, u64::MAX, answer);
        let intrinsic = Candidate::ManaAbility {
            ability: ManaAbilityIdentity::Intrinsic { color: Color::W },
        };
        let both = [token_grant, grant_of(&g, 1)].map(|grant| Candidate::ManaAbility {
            ability: ManaAbilityIdentity::Granted { grant },
        });
        // The two same-named grants are labelled apart by their grantors.
        let choice = Driver::request(&mut g, u64::MAX);
        let seen = crate::checked_decision_labels(&g, &choice);
        let labels = &seen.decision_context.unwrap().candidates;
        let grantors: Vec<_> = labels[1..]
            .iter()
            .map(|l| {
                assert_eq!(l.text, "Mana ability granted by Chromatic Lantern");
                let source = l.source.as_ref().unwrap();
                assert_eq!(source.text, "Granted by Chromatic Lantern: Lands you control have \"{T}: Add one mana of any color.\"");
                source.object.clone().unwrap()
            })
            .collect();
        assert_eq!(grantors, grantor_handles);
        pick(
            &mut g,
            &[&[intrinsic.clone()][..], &both].concat(),
            intrinsic,
        );
    }
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    g.complete_test_mana();
    settle_on(&mut g, lantern);
    assert_eq!(
        g.current(Driver::object(&g, 1)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_eq!(keys(&g), vec![token_grant]);
    checked(&g);

    // Only the two Forests are untapped; the {U} has one source: the
    // token's grant.
    Driver::cast(&mut g, CardId(9));
    let catalog = g.prepared.catalog.clone();
    let mut strategy = Strategy::new(&catalog, Policy::Develop, [0; 4]);
    for _ in 0..12 {
        let r = Driver::request(&mut g, u64::MAX);
        if r.reason == Reason::Priority {
            break;
        }
        let session = g.player_session(r.player);
        let QueryResult::Complete(QueryValue::Observation(observation)) =
            session.observe(Budget::unlimited())
        else {
            panic!("observation");
        };
        let answer = strategy.choose(&observation).unwrap();
        let QueryResult::Complete(QueryValue::Validated(receipt)) = session.check_response(
            observation.decision.as_ref().unwrap().id.clone(),
            answer,
            Budget::unlimited(),
        ) else {
            panic!("invalid policy answer");
        };
        g.submit(receipt).unwrap();
    }
    assert_eq!(g.state.rules.stack.len(), 1);
    assert_eq!(
        g.zone(Driver::object(&g, 9)),
        Some(Zone::Stack),
        "the policy paid Storm Crow"
    );
    for land in [2, 10] {
        assert!(g.current(Driver::object(&g, land)).unwrap().tapped);
    }
    checked(&g);
}

/// Kwende, Pride of Femeref: "Creatures you control with first strike have
/// double strike." A layer-6 grant whose recipients are read by a keyword
/// would depend on the abilities it changes (CR 613.8). The compiler
/// rejects its scope before a definition reaches the checker's layer guard
/// (`predicate_in_layer`, unit-tested in contracts).
#[test]
fn kwende_keyword_scoped_grant_rejects_at_its_scope() {
    const KWENDE: &str = include_str!(
        "../../../../../tests/fixtures/cards/3adebbbf-39fe-4b42-b719-2f8edb009693.json"
    );
    let result = mtg_witness::compile_pinned(KWENDE);
    let mtg_compiler::CompileResult::Unsupported { path, reason } = result else {
        panic!("Kwende must reject: {result:?}");
    };
    assert_eq!(
        (path.as_str(), reason.as_str()),
        (
            "static",
            "static:scope:operand:filter:with_ability:first strike"
        )
    );
}
