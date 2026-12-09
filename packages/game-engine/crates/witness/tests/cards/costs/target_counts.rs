//! A spell's total cost that counts its targets: its own strive ("This
//! spell costs {U} more to cast for each target beyond the first") or a
//! permanent's rule for other spells (Hinata, Dawn-Crowned). The count is
//! the targets announced (CR 601.2c, 115.3), read once as the total locks
//! (CR 601.2f); a quote before targets are announced reads none. A
//! multiplied change repeats every symbol in it (CR 601.2f, 118.7).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{Amount, SpellCostChange, StaticEffect, StaticRule};

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const KIORAS_DISMISSAL: &str = r7!("6f866b14-dcdd-4c7d-b935-6db431d83b86");
const CONSIGN_TO_DUST: &str = r7!("8ac493f2-9519-44d7-b6ac-8c020ad2cede");
const SPHERE_OF_RESISTANCE: &str = r7!("09c96077-3804-4f12-a613-5bebc5e0413f");
const HINATA_DAWN_CROWNED: &str = r7!("aee473c7-c659-421c-96b5-05f57ca2ed97");
const AGONY_WARP: &str = r7!("377c217b-ddad-4e1a-9122-f347113d3dfa");
const SHATTERING_BLOW: &str = r7!("dc9374df-134d-4d32-842e-991e2bfb2dc1");
const SWAY_OF_ILLUSION: &str = r7!("9a7e2298-8855-43a7-8cb1-4b31e4058c3f");
const PHALANX_FORMATION: &str = r7!("799e7bb4-b03c-4568-b321-7810868bdcd7");
const DWARVEN_SONG: &str = r7!("29b7a220-cfcf-4b44-a5fb-737fd47d46cb");
const HEARTS_ON_FIRE: &str = r7!("c7502366-1a13-473a-b952-a26ce2e21cf2");
const WAVE_OF_INDIFFERENCE: &str = r7!("932a47fa-9b78-4c7b-8df8-65e0309d663c");
const BLINDING_FLARE: &str = r7!("3c8b0a8a-8f80-4c3e-8f27-fb1df94aa0d4");
const RUNED_ARCH: &str = r7!("32717625-46c6-45c5-ad0a-fb6a91f9878c");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("target-count witness failed to lower: {result:?}");
    };
    definition_tiers(&definition).unwrap();
    *definition
}

fn board_of(definitions: Vec<Definition>) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(definitions);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "cap60-strive").step(TurnStep::PrecombatMain)
}

fn spell_cost(definition: &mut Definition) -> (&mut SpellCostChange, &mut Option<Amount>) {
    definition
        .static_abilities
        .iter_mut()
        .find_map(|a| match &mut a.effect {
            StaticEffect::Rule {
                rule:
                    StaticRule::SpellCost {
                        change, multiplier, ..
                    },
                ..
            } => Some((change, multiplier)),
            _ => None,
        })
        .expect("spell cost rule")
}

fn mana(generic: i64, colored: &[Color]) -> ManaCost {
    ManaCost {
        generic: generic.into(),
        colored: colored.to_vec(),
    }
}

fn hand_handle(g: &Game) -> ObjectHandle {
    observation(g, 0)
        .view
        .objects
        .into_iter()
        .find(|o| o.zone == (Zone::Hand { owner: PlayerId(0) }))
        .unwrap()
        .handle
}

/// Answer the pending target choice with board objects `slots`, one list
/// per target word.
fn targets(g: &mut Game, slots: &[&[u32]]) {
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let picks = slots
        .iter()
        .map(|ids| {
            ids.iter()
                .map(|id| {
                    d.index(&Candidate::Object {
                        object: Driver::object(g, *id),
                    })
                    .unwrap()
                })
                .collect()
        })
        .collect();
    g.respond(d.player, d.id, Answer::Pick { picks }).unwrap();
}

/// Kiora's Dismissal ({U}, "Return any number of target enchantments to
/// their owners' hands"): three targets lock {U}{U}{U}, one or none {U}; a
/// spell tax of {1} is added once, not per target. Zero targets resolve and
/// do nothing (CR 601.2c). The quote in hand reads no targets, and no
/// reduction counts them, so the quote gates as before.
#[test]
fn kioras_dismissal_costs_u_more_for_each_target_beyond_the_first() {
    use Color::U;
    let definition = lowered(KIORAS_DISMISSAL);
    assert!(matches!(
        spell_cost(&mut definition.clone()),
        (
            SpellCostChange::Increase { mana: m },
            Some(Amount::SpellTargets { beyond: 1 })
        ) if *m == mana(0, &[U])
    ));
    for (chosen, taxed, total) in [
        (&[][..], false, mana(0, &[U])),
        (&[5][..], false, mana(0, &[U])),
        (&[5, 6, 7][..], false, mana(0, &[U, U, U])),
        (&[5, 6, 7][..], true, mana(1, &[U, U, U])),
    ] {
        let mut b = board_of(vec![definition.clone(), lowered(SPHERE_OF_RESISTANCE)])
            .permanent_or_hand("Kiora's Dismissal", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Glorious Anthem", 1, 1, false)
            .permanent_or_hand("Dega Sanctuary", 2, 2, false)
            .permanent_or_hand("Glorious Anthem", 3, 3, false);
        if taxed {
            b = b.permanent_or_hand("Sphere of Resistance", 1, 1, false);
        }
        let mut g = Game::with_trace(b.libraries("Island", 2).prepare(), TraceMode::Detailed);
        expect(&mut g, 0, Reason::Priority);
        let handle = hand_handle(&g);
        let quote = g.quote_cast_cost(PlayerId(0), &handle, None).unwrap();
        assert_eq!(quote, mana(i64::from(taxed), &[U]));
        assert!(
            !g.cast_cost_reduced_by_targets(PlayerId(0), &handle, CardFace::Front)
                .unwrap()
        );
        Driver::cast(&mut g, CardId(0));
        let d = Driver::request(&mut g, u64::MAX);
        assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
        // Before targets are chosen, only the open target choice prices them.
        for n in 0..4u32 {
            let expected = mana(i64::from(taxed), &vec![U; n.max(1) as usize]);
            assert_eq!(
                g.quote_announced_targets_cost(PlayerId(0), n).unwrap(),
                expected
            );
        }
        assert!(g.quote_announced_targets_cost(PlayerId(1), 1).is_err());
        targets(&mut g, &[chosen]);
        Driver::request(&mut g, u64::MAX);
        assert!(g.quote_announced_targets_cost(PlayerId(0), 0).is_err());
        assert_eq!(g.state.rules.stack.last().unwrap().total_cost, total);
        checked(&g);
        assert_recoverable((&g).into());
        let lands = 1 + total.generic.to_u32().unwrap() + total.colored.len() as u32;
        Driver::pay(&mut g, &(1..lands).collect::<Vec<_>>());
        settle(&mut g);
        for (id, owner) in [(5, 1), (6, 2), (7, 3)] {
            let returned = chosen.contains(&id);
            assert_eq!(
                zone(&g, id)
                    == Some(Zone::Hand {
                        owner: PlayerId(owner)
                    }),
                returned,
                "{id}"
            );
        }
        assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: PlayerId(0) }));
    }
}

/// Consign to Dust ({2}{G}, "Destroy any number of target artifacts
/// and/or enchantments"; {2}{G} more for each target beyond the first):
/// two targets lock {4}{G}{G}. A target destroyed in response leaves the
/// locked and paid total unchanged; the other target is still destroyed.
#[test]
fn consign_to_dust_locks_its_total_when_targets_are_announced() {
    use Color::G;
    let mut g = Game::with_trace(
        board_of(vec![lowered(CONSIGN_TO_DUST)])
            .permanent_or_hand("Consign to Dust", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Glorious Anthem", 2, 2, false)
            .permanent_or_hand("Shatter", 1, 1, true)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .libraries("Island", 2)
            .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    targets(&mut g, &[&[7, 8]]);
    Driver::request(&mut g, u64::MAX);
    let locked = mana(4, &[G, G]);
    assert_eq!(g.state.rules.stack.last().unwrap().total_cost, locked);
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    expect(&mut g, 0, Reason::Priority);
    Driver::pass(&mut g);
    expect(&mut g, 1, Reason::Priority);
    Driver::cast(&mut g, CardId(9));
    let sol_ring = Driver::object(&g, 7);
    Driver::pick_object(&mut g, sol_ring);
    Driver::pay(&mut g, &[10, 11]);
    expect(&mut g, 1, Reason::Priority);
    let consign = &g.state.rules.stack[0];
    assert_eq!(consign.total_cost, locked);
    assert_eq!(consign.paid, Some(locked.clone()));
    settle(&mut g);
    assert_eq!(zone(&g, 7), Some(Zone::Graveyard { owner: PlayerId(1) }));
    assert_eq!(zone(&g, 8), Some(Zone::Graveyard { owner: PlayerId(2) }));
    assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: PlayerId(0) }));
}

/// Hinata, Dawn-Crowned (P0): "Spells you cast cost {1} less to cast for
/// each target. Spells your opponents cast cost {1} more to cast for each
/// target." Each row casts one spell and reads the total it locks. A
/// reduction never takes coloured mana (CR 601.2f): Kiora's Dismissal's
/// strive {U}{U} stays {U}{U}. One creature chosen for both of Agony Warp's
/// target words counts twice (CR 115.3). A spell with no target is
/// unchanged. Only your spells' reduction makes the in-hand quote a bound.
#[test]
fn hinata_changes_each_spells_cost_by_its_target_count() {
    use Color::{B, G, R, U};
    let p = PlayerId;
    let rows: [(u8, &str, &[&[u32]], ManaCost); 6] = [
        (0, "Consign to Dust", &[&[4, 5]], mana(2, &[G, G])),
        (0, "Kiora's Dismissal", &[&[5, 6]], mana(0, &[U, U])),
        (0, "Shatter", &[&[4]], mana(0, &[R])),
        (0, "Sol Ring", &[], mana(1, &[])),
        (1, "Shatter", &[&[4]], mana(2, &[R])),
        (1, "Agony Warp", &[&[3], &[3]], mana(2, &[U, B])),
    ];
    let hinata = lowered(HINATA_DAWN_CROWNED);
    for (caster, spell, chosen, total) in rows {
        let mut g = Game::with_trace(
            board_of(vec![
                hinata.clone(),
                lowered(CONSIGN_TO_DUST),
                lowered(KIORAS_DISMISSAL),
                lowered(AGONY_WARP),
            ])
            .permanent_or_hand(spell, caster, caster, true)
            .permanent_or_hand("Hinata, Dawn-Crowned", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 2, 2, false)
            .permanent_or_hand("Sol Ring", 2, 2, false)
            .permanent_or_hand("Glorious Anthem", 2, 2, false)
            .permanent_or_hand("Dega Sanctuary", 3, 3, false)
            .libraries("Island", 2)
            .prepare(),
            TraceMode::Detailed,
        );
        expect(&mut g, 0, Reason::Priority);
        if caster == 1 {
            Driver::pass(&mut g);
            expect(&mut g, 1, Reason::Priority);
        }
        let handle = observation(&g, caster)
            .view
            .objects
            .into_iter()
            .find(|o| o.zone == (Zone::Hand { owner: p(caster) }))
            .unwrap()
            .handle;
        assert_eq!(
            g.cast_cost_reduced_by_targets(p(caster), &handle, CardFace::Front)
                .unwrap(),
            caster == 0,
            "{spell}"
        );
        Driver::cast(&mut g, CardId(0));
        if !chosen.is_empty() {
            targets(&mut g, chosen);
        }
        let d = Driver::request(&mut g, u64::MAX);
        assert!(matches!(d.shape, Shape::Pay { .. }), "{spell}: {d:?}");
        assert_eq!(
            g.state.rules.stack.last().unwrap().total_cost,
            total,
            "{spell}"
        );
        checked(&g);
        assert_recoverable((&g).into());
    }
}

/// A spell whose own reduction counts its targets ({3}{U}, {1} less for each
/// target): its in-hand quote ({3}{U}) is only the highest total, so the
/// simulator offers it with two Islands anyway. At target choice it prices
/// each count with the engine and settles on two targets, the count two
/// Islands fund ({1}{U}); the engine locks and accepts that payment.
#[test]
fn simulator_chooses_a_target_count_the_locked_total_can_fund() {
    use Color::U;
    use mtg_sim::policy::{Policy, Strategy};
    let mut definition = lowered(KIORAS_DISMISSAL);
    definition.characteristics.mana_cost = mana(3, &[U]);
    let (change, multiplier) = spell_cost(&mut definition);
    *change = SpellCostChange::Reduce {
        mana: mana(1, &[]),
        floor: false,
    };
    *multiplier = Some(Amount::SpellTargets { beyond: 0 });
    assert!(definition_tiers(&definition).is_ok());
    let mut g = Game::with_trace(
        board_of(vec![definition])
            .permanent_or_hand("Kiora's Dismissal", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Glorious Anthem", 1, 1, false)
            .permanent_or_hand("Dega Sanctuary", 2, 2, false)
            .libraries("Island", 2)
            .prepare(),
        TraceMode::Detailed,
    );
    expect(&mut g, 0, Reason::Priority);
    let handle = hand_handle(&g);
    assert_eq!(
        g.quote_cast_cost(PlayerId(0), &handle, None).unwrap(),
        mana(3, &[U])
    );
    assert!(
        g.cast_cost_reduced_by_targets(PlayerId(0), &handle, CardFace::Front)
            .unwrap()
    );
    let prepared = g.prepared.clone();
    let mut strategy = Strategy::new(&prepared.catalog, Policy::Develop, [0; 4]);
    for _ in 0..24 {
        let d = Driver::request(&mut g, u64::MAX);
        if d.reason == Reason::Priority && !g.state.rules.stack.is_empty() {
            break;
        }
        let answer = strategy.choose_with_game(&observation(&g, 0), &g).unwrap();
        g.respond(d.player, d.id, answer).unwrap();
        checked(&g);
    }
    let entry = g.state.rules.stack.last().expect("the spell was cast");
    assert_eq!(entry.total_cost, mana(1, &[U]));
    assert_eq!(entry.paid, Some(mana(1, &[U])));
    settle(&mut g);
    assert_eq!(zone(&g, 3), Some(Zone::Hand { owner: PlayerId(1) }));
    assert_eq!(zone(&g, 4), Some(Zone::Hand { owner: PlayerId(2) }));
}

/// Under Hinata, the in-hand quote of hybrid Shattering Blow ({1}{R/W},
/// "Exile target artifact") is only a bound: one Mountain cannot pay it.
/// The simulator casts it anyway, announces the hybrid half (CR 601.2b),
/// targets Sol Ring, and pays the locked {R} with the Mountain.
#[test]
fn simulator_casts_a_hybrid_spell_whose_bound_it_cannot_pay() {
    use mtg_sim::policy::{Policy, Strategy};
    let mut g = Game::with_trace(
        board_of(vec![lowered(HINATA_DAWN_CROWNED), lowered(SHATTERING_BLOW)])
            .permanent_or_hand("Shattering Blow", 0, 0, true)
            .permanent_or_hand("Hinata, Dawn-Crowned", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .libraries("Island", 2)
            .prepare(),
        TraceMode::Detailed,
    );
    expect(&mut g, 0, Reason::Priority);
    let handle = hand_handle(&g);
    assert!(
        g.cast_cost_reduced_by_targets(PlayerId(0), &handle, CardFace::Front)
            .unwrap()
    );
    let prepared = g.prepared.clone();
    let mut strategy = Strategy::new(&prepared.catalog, Policy::Develop, [0; 4]);
    for _ in 0..24 {
        let d = Driver::request(&mut g, u64::MAX);
        if d.reason == Reason::Priority && !g.state.rules.stack.is_empty() {
            break;
        }
        let answer = strategy.choose_with_game(&observation(&g, 0), &g).unwrap();
        g.respond(d.player, d.id, answer).unwrap();
        checked(&g);
    }
    let entry = g.state.rules.stack.last().expect("the spell was cast");
    assert_eq!(entry.total_cost, mana(0, &[Color::R]));
    assert_eq!(entry.paid, Some(mana(0, &[Color::R])));
    settle(&mut g);
    assert_eq!(zone(&g, 3), Some(Zone::Exile));
}

/// One lasting change over a variable target set (CR 608.2b, 611.2c): Sway
/// of Illusion ({1}{U}, "Any number of target creatures become the color of
/// your choice until end of turn. Draw a card.") and Phalanx Formation
/// ({2}{W}, strive {1}{W}, "... each gain double strike until end of
/// turn"). The colour is named once for the set (CR 608.2d). Zero targets
/// resolve (CR 601.2c); a member Unsummoned in response is skipped and its
/// new object is unchanged (CR 400.7); with every target gone the spell does
/// not resolve and draws nothing. The untargeted Bears never change.
/// Recovery replays the live effect over its members.
#[test]
fn a_variable_target_set_changes_every_legal_member() {
    let p = PlayerId;
    // Spell, its five lands, then Bears (0), Elves (1), Crow (2), Bears (3),
    // and seat 1's Unsummon with an Island.
    // Spell, land, targets, Unsummoned, changed, a card is drawn.
    type Row<'a> = (&'a str, &'a str, &'a [u32], Option<u32>, &'a [u32], bool);
    let rows: [Row; 4] = [
        ("Sway of Illusion", "Island", &[], None, &[], true),
        (
            "Sway of Illusion",
            "Island",
            &[6, 7, 8],
            Some(7),
            &[6, 8],
            true,
        ),
        ("Sway of Illusion", "Island", &[7], Some(7), &[], false),
        ("Phalanx Formation", "Plains", &[6, 8], None, &[6, 8], false),
    ];
    for (spell, land, chosen, unsummoned, changed, drew) in rows {
        let mut b = board_of(vec![lowered(SWAY_OF_ILLUSION), lowered(PHALANX_FORMATION)])
            .permanent_or_hand(spell, 0, 0, true);
        for _ in 1..=5 {
            b = b.permanent_or_hand(land, 0, 0, false);
        }
        let mut g = Game::with_trace(
            b.permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Llanowar Elves", 1, 1, false)
                .permanent_or_hand("Storm Crow", 2, 2, false)
                .permanent_or_hand("Grizzly Bears", 3, 3, false)
                .permanent_or_hand("Unsummon", 1, 1, true)
                .permanent_or_hand("Island", 1, 1, false)
                .libraries("Island", 2)
                .prepare(),
            TraceMode::Detailed,
        );
        expect(&mut g, 0, Reason::Priority);
        Driver::cast(&mut g, CardId(0));
        targets(&mut g, &[chosen]);
        Driver::request(&mut g, u64::MAX);
        let cost = g.state.rules.stack.last().unwrap().total_cost.clone();
        let lands = cost.generic.to_u32().unwrap() + cost.colored.len() as u32;
        Driver::pay(&mut g, &(1..=lands).collect::<Vec<_>>());
        if let Some(id) = unsummoned {
            expect(&mut g, 0, Reason::Priority);
            Driver::pass(&mut g);
            expect(&mut g, 1, Reason::Priority);
            Driver::cast(&mut g, CardId(10));
            let object = Driver::object(&g, id);
            Driver::pick_object(&mut g, object);
            Driver::pay(&mut g, &[11]);
        }
        let named = Color::W;
        for _ in 0..24 {
            let d = Driver::request(&mut g, 1);
            match d.reason {
                Reason::Priority if g.state.rules.stack.is_empty() => break,
                Reason::Priority => Driver::pass(&mut g),
                Reason::ChooseValue { .. } => {
                    let answer = d.pick_one(&Candidate::Color { color: named }).unwrap();
                    g.respond(d.player, d.id, answer).unwrap();
                }
                ref reason => panic!("{spell}: unexpected {reason:?}"),
            }
        }
        assert!(g.state.rules.stack.is_empty(), "{spell}");
        checked(&g);
        assert_recoverable((&g).into());
        observation(&g, 1);
        let hand = observation(&g, 0)
            .view
            .objects
            .into_iter()
            .filter(|o| o.zone == (Zone::Hand { owner: p(0) }))
            .count();
        assert_eq!(hand == 1, drew, "{spell} {chosen:?}");
        assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: p(0) }));
        for id in [6, 7, 8, 9] {
            if Some(id) == unsummoned {
                assert_eq!(zone(&g, id), Some(Zone::Hand { owner: p(1) }));
                continue;
            }
            let object = Driver::object(&g, id);
            let affected = if spell == "Sway of Illusion" {
                g.characteristics(object).unwrap().colors == [named]
            } else {
                g.visible_object(p(0), g.current(object).unwrap())
                    .unwrap()
                    .unwrap()
                    .keywords
                    .contains(&KeywordAbility::DoubleStrike)
            };
            assert_eq!(affected, changed.contains(&id), "{spell} {chosen:?} {id}");
        }
    }
}

/// A variable target count's minimum and maximum (CR 601.2c, 115.6): Dwarven
/// Song ({R}, "One or more target creatures become red until end of turn")
/// takes one to every creature; Hearts on Fire ({1}{R}, "One or two target
/// creatures each get +2/+1 until end of turn") one or two. Neither is cast
/// without a creature to target, and an announcement outside the bounds is
/// refused without changing the game.
#[test]
fn a_target_minimum_bounds_the_announcement() {
    // Spell, creatures on the board, refused picks, accepted pick, bounds.
    type Row<'a> = (&'a str, bool, &'a [&'a [u32]], &'a [u32], (u32, u32));
    let rows: [Row; 4] = [
        ("Dwarven Song", false, &[], &[], (0, 0)),
        ("Dwarven Song", true, &[&[]], &[3, 4, 5], (1, 3)),
        ("Hearts on Fire", false, &[], &[], (0, 0)),
        ("Hearts on Fire", true, &[&[], &[3, 4, 5]], &[3], (1, 2)),
    ];
    for (spell, creatures, refused, accepted, bounds) in rows {
        let mut b = board_of(vec![lowered(DWARVEN_SONG), lowered(HEARTS_ON_FIRE)])
            .permanent_or_hand(spell, 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false);
        if creatures {
            b = b
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Llanowar Elves", 1, 1, false)
                .permanent_or_hand("Storm Crow", 2, 2, false);
        }
        let mut g = Game::with_trace(b.libraries("Island", 2).prepare(), TraceMode::Detailed);
        expect(&mut g, 0, Reason::Priority);
        let cast = Candidate::Action {
            action: Action::Cast {
                card: Driver::object(&g, 0),
            },
        };
        let offered = Driver::request(&mut g, u64::MAX).candidates.contains(&cast);
        assert_eq!(offered, creatures, "{spell}");
        if !creatures {
            continue;
        }
        Driver::cast(&mut g, CardId(0));
        let d = Driver::request(&mut g, u64::MAX);
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!("{d:?}");
        };
        assert_eq!((slots[0].min, slots[0].max), bounds, "{spell}");
        let index: Vec<_> = (0..6)
            .map(|id| {
                d.index(&Candidate::Object {
                    object: Driver::object(&g, id),
                })
            })
            .collect();
        let pick = |ids: &[u32]| Answer::Pick {
            picks: vec![ids.iter().map(|id| index[*id as usize].unwrap()).collect()],
        };
        let before = g.snapshot().unwrap();
        for ids in refused {
            assert!(g.respond(d.player, d.id, pick(ids)).is_err(), "{spell}");
            assert_eq!(g.snapshot().unwrap(), before);
        }
        g.respond(d.player, d.id, pick(accepted)).unwrap();
        Driver::request(&mut g, u64::MAX);
        let cost = g.state.rules.stack.last().unwrap().total_cost.clone();
        let lands = cost.generic.to_u32().unwrap() + cost.colored.len() as u32;
        Driver::pay(&mut g, &(1..=lands).collect::<Vec<_>>());
        while !g.state.rules.stack.is_empty() {
            Driver::pass(&mut g);
        }
        assert!(g.state.rules.stack.is_empty(), "{spell}");
        checked(&g);
        for id in [3, 4, 5] {
            let c = g.characteristics(Driver::object(&g, id)).unwrap();
            let changed = if spell == "Dwarven Song" {
                c.colors == [Color::R]
            } else {
                c.power == Some(3.into()) || c.power == Some(4.into())
            };
            assert_eq!(changed, accepted.contains(&id), "{spell} {id}");
        }
    }
}

/// A combat restriction over a variable occurrence restricts each legal
/// member alone (CR 601.2c, 608.2b, 611.2c): Wave of Indifference ({X}{R},
/// "X target creatures can't block this turn"), Blinding Flare ({R}, strive
/// {R}, "Any number of target creatures can't block this turn") and Runed
/// Arch ("{X}, {T}, Sacrifice this artifact: X target creatures with power
/// 2 or less can't be blocked this turn"). X = 0 announces no target and
/// restricts nothing. Seat 0 then attacks with both its creatures.
#[test]
fn a_combat_restriction_restricts_each_member_of_a_variable_set() {
    // Source, X, targets, then seat 1's offered blocks by blocker. Board:
    // source 0, Mountains 1-4, seat 0's Bears 5 and Elves 6, seat 1's
    // Bears 7 and Crow 8.
    type Row<'a> = (&'a str, Option<i64>, &'a [u32], &'a [(u32, &'a [u32])]);
    let rows: [Row; 4] = [
        ("Wave of Indifference", Some(2), &[7, 8], &[]),
        (
            "Wave of Indifference",
            Some(0),
            &[],
            &[(7, &[5, 6]), (8, &[5, 6])],
        ),
        ("Blinding Flare", None, &[7], &[(8, &[5, 6])]),
        ("Runed Arch", Some(1), &[5], &[(7, &[6]), (8, &[6])]),
    ];
    for (source, x, chosen, blocks) in rows {
        let definitions = [WAVE_OF_INDIFFERENCE, BLINDING_FLARE, RUNED_ARCH].map(lowered);
        let mut b =
            board_of(definitions.to_vec()).permanent_or_hand(source, 0, 0, source != "Runed Arch");
        for _ in 1..=4 {
            b = b.permanent_or_hand("Mountain", 0, 0, false);
        }
        let mut g = Game::with_trace(
            b.permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Llanowar Elves", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Storm Crow", 1, 1, false)
                .libraries("Island", 2)
                .prepare(),
            TraceMode::Detailed,
        );
        expect(&mut g, 0, Reason::Priority);
        let object = Driver::object(&g, 0);
        Driver::action(
            &mut g,
            match source {
                "Runed Arch" => Action::ActivateAbility {
                    object,
                    ability: ActivatedAbilityIdentity::Printed { index: 0 },
                },
                _ => Action::Cast { card: object },
            },
        );
        loop {
            let d = Driver::request(&mut g, u64::MAX);
            let answer = match d.reason {
                Reason::AnnounceX => Answer::Number {
                    value: x.unwrap().into(),
                },
                Reason::Targets { .. } => Answer::Pick {
                    picks: vec![
                        chosen
                            .iter()
                            .map(|id| {
                                d.index(&Candidate::Object {
                                    object: Driver::object(&g, *id),
                                })
                                .unwrap()
                            })
                            .collect(),
                    ],
                },
                _ => break,
            };
            g.respond(d.player, d.id, answer).unwrap();
        }
        let cost = g.state.rules.stack.last().unwrap().total_cost.clone();
        let lands = cost.generic.to_u32().unwrap() + cost.colored.len() as u32;
        Driver::pay(&mut g, &(1..=lands).collect::<Vec<_>>());
        while !g.state.rules.stack.is_empty() {
            Driver::pass(&mut g);
        }
        checked(&g);
        let d = crate::evasion::attack(&mut g, &[5, 6]);
        let offered: Vec<_> = crate::evasion::offered(&g, &d)
            .into_iter()
            .filter(|(_, attackers)| !attackers.is_empty())
            .collect();
        let expected: Vec<_> = blocks.iter().map(|(b, a)| (*b, a.to_vec())).collect();
        assert_eq!(offered, expected, "{source} {chosen:?}");
    }
}

/// Negative neighbours: the announced target count is read only by a spell
/// cost change. As an activated ability's cost multiplier or an attack
/// cost's, KIR rejects it with a located reason.
#[test]
fn a_spell_target_count_outside_a_spell_cost_rejects() {
    const LORESEEKERS_STONE: &str = r7!("28a21e56-b97f-487d-9a89-61c248192cec");
    const PROPAGANDA: &str = r7!("ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd");
    let count = Some(Amount::SpellTargets { beyond: 0 });
    let mut stone = lowered(LORESEEKERS_STONE);
    stone.activated[0].cost_changes[0].multiplier = count.clone();
    assert!(definition_tiers(&stone).is_err());
    let mut propaganda = lowered(PROPAGANDA);
    for ability in &mut propaganda.static_abilities {
        if let StaticEffect::Rule {
            rule: StaticRule::AttackCost { multiplier, .. },
            ..
        } = &mut ability.effect
        {
            *multiplier = count.clone();
        }
    }
    assert!(definition_tiers(&propaganda).is_err());
}
