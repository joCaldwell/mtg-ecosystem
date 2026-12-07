//! CR 106.4, 605.1, 608.2h: fixed and counted production while resolving.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

mod chosen_counter_removal;
mod source_payment;

const DARK_RITUAL: &str = record!("53f7c868-b03e-4fc2-8dcf-a75bbfa3272b");
const SEETHING_SONG: &str = record!("64bf8929-f5f2-4d50-8667-13b1d007bcfc");
const CHANNEL_THE_SUNS: &str = record!("d1b1be96-b2aa-4386-97d2-eb0a8cc47210");
const BATTLE_HYMN: &str = record!("4b977117-741c-4157-8fcf-719e475a8a4c");
const BLACK_MARKET: &str = record!("21338b71-37f5-4121-9b84-565025ebcd17");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
const GEMSTONE_MINE: &str = record!("0c828f10-4775-492f-9224-1e2814ad2cad");
const CRIME_NOVELIST: &str = record!("5996b1d0-7fe3-4fec-8730-9db901d887b1");
const ROSE: &str = record!("5a721c27-3e02-4f60-995e-b29d678d93b3");
pub(super) const MANA_REFLECTION: &str = record!("a3a8a044-283d-443e-bc40-c2f826d70c22");
const NYXBLOOM_ANCIENT: &str = record!("8b610f8f-c8dd-4eeb-bc6e-3bc706d5f63e");

const P0: PlayerId = PlayerId(0);
const Q: u64 = u64::MAX;

fn board(raw: &str, name: &str) -> Board {
    board_with(&[raw]).permanent_or_hand(name, 0, 0, true)
}

fn board_with(records: &[&str]) -> Board {
    Board::new(catalog_with(records), "mana-production").step(TurnStep::PrecombatMain)
}

fn catalog_with(records: &[&str]) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let result = mtg_witness::compile_pinned(raw);
        let CompileResult::Lowered { definition } = result else {
            panic!("frozen mana-production witness did not lower: {result:?}");
        };
        catalog
            .definitions
            .retain(|candidate| candidate.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

fn pass_round(game: &mut Game) {
    for _ in game.live_players() {
        Driver::pass(game);
    }
}

fn advance_round(game: &mut Game, current: u64) {
    let mut turn = current;
    let mut seat = 0;
    for _ in 0..160 {
        let decision = Driver::request(game, Q);
        if game.turn().number != turn {
            turn += 1;
            seat = (seat + 1) % 4;
            assert_eq!(game.turn().number, turn);
        }
        assert_eq!(game.active_player(), Some(PlayerId(seat)));
        if turn == current + 4 && game.turn().step == TurnStep::PrecombatMain {
            assert_eq!(decision.reason, Reason::Priority);
            return;
        }
        let answer = match decision.reason {
            Reason::Priority => decision.pass(),
            Reason::Attackers => decision.attack(vec![]),
            Reason::Discard => decision.pick_one(&decision.candidates[0]).unwrap(),
            other => panic!("unexpected decision advancing round: {other:?}"),
        };
        game.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("did not reach seat zero's next main phase");
}

fn mana(game: &Game, color: Color) -> Quantity {
    game.mana(P0, color).unwrap_or_default()
}

#[test]
fn spells_credit_the_printed_fixed_bundle() {
    for (raw, name, land, lands, expected) in [
        (DARK_RITUAL, "Dark Ritual", "Swamp", 1, &[(Color::B, 3)][..]),
        (
            SEETHING_SONG,
            "Seething Song",
            "Mountain",
            3,
            &[(Color::R, 5)],
        ),
        (
            CHANNEL_THE_SUNS,
            "Channel the Suns",
            "Forest",
            4,
            &[
                (Color::W, 1),
                (Color::U, 1),
                (Color::B, 1),
                (Color::R, 1),
                (Color::G, 1),
            ],
        ),
    ] {
        let mut prepared = board(raw, name);
        for _ in 0..lands {
            prepared = prepared.permanent_or_hand(land, 0, 0, false);
        }
        let mut game = Game::new(prepared.libraries("Forest", 4).prepare());
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &(1..=lands).collect::<Vec<_>>());
        assert_eq!(game.state.rules.stack.len(), 1);
        for &(color, _) in expected {
            assert_eq!(mana(&game, color), Quantity::zero());
        }
        pass_round(&mut game);
        // The complete bundle settles in one rule step even at quantum one.
        for _ in 0..32 {
            if mana(&game, expected[0].0) > Quantity::zero() {
                break;
            }
            assert!(matches!(
                game.advance(Budget::new(1)),
                Advance::Suspended { .. }
            ));
        }
        for &(color, amount) in expected {
            assert_eq!(mana(&game, color), Quantity::from(amount));
        }
        assert_recoverable((&game).into());
        assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
        assert!(game.state.rules.stack.is_empty());
    }
}

#[test]
fn battle_hymn_reads_the_creature_count_on_resolution() {
    for destroy in [false, true] {
        let mut game = Game::new(
            board(BATTLE_HYMN, "Battle Hymn")
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Llanowar Elves", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 1, 1, true)
                .permanent_or_hand("Mountain", 1, 1, false)
                .libraries("Forest", 4)
                .prepare(),
        );
        let creature = Driver::object(&game, 3);
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[1, 2]);
        if destroy {
            Driver::pass(&mut game);
            Driver::cast(&mut game, CardId(4));
            Driver::pick_object(&mut game, creature);
            Driver::pay(&mut game, &[5]);
            pass_round(&mut game);
            assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
            assert!(game.zone(creature).is_none());
            assert_eq!(game.state.rules.stack.len(), 1);
        }
        pass_round(&mut game);
        assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
        assert!(game.state.rules.stack.is_empty());
        assert_eq!(mana(&game, Color::R), Quantity::from(i64::from(!destroy)));
        assert_recoverable((&game).into());
    }
}

/// CR 605.1b, 608.2h: a main-phase trigger uses the stack and reads its
/// own counters through LKI if its source leaves before it resolves.
#[test]
fn black_market_adds_mana_from_its_departed_source() {
    let mut game = Game::new(
        board_with(&[BLACK_MARKET, DISENCHANT])
            .step(TurnStep::Draw)
            .permanent_or_hand("Black Market", 0, 0, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Disenchant", 1, 1, true)
            .permanent_or_hand("Plains", 1, 1, false)
            .permanent_or_hand("Plains", 1, 1, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    let market = Driver::object(&game, 0);
    let creature = Driver::object(&game, 2);
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, creature);
    Driver::pay(&mut game, &[3]);
    pass_round(&mut game); // Lightning Bolt
    pass_round(&mut game); // Black Market's charge-counter trigger
    pass_round(&mut game); // End of draw step
    let choice = Driver::request(&mut game, Q);
    assert_eq!(choice.reason, Reason::Priority);
    assert_eq!(game.turn().step, TurnStep::PrecombatMain);
    assert_eq!(mana(&game, Color::B), Quantity::zero());
    assert!(matches!(&game.state.rules.stack[..],
            [entry] if entry.source == Some(market) && matches!(entry.kind, StackKind::Triggered { .. })));
    Driver::pass(&mut game);
    Driver::cast(&mut game, CardId(4));
    Driver::pick_object(&mut game, market);
    Driver::pay(&mut game, &[5, 6]);
    pass_round(&mut game); // Disenchant
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    assert!(game.zone(market).is_none());
    assert_recoverable((&game).into());
    pass_round(&mut game); // Black Market's production trigger
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    assert!(game.state.rules.stack.is_empty());
    assert_eq!(mana(&game, Color::B), Quantity::from(1));
    assert_recoverable((&game).into());
}

#[test]
fn unproved_mana_origins_and_controls_reject_at_their_boundary() {
    for (raw, expected) in [
        (GEMSTONE_MINE, "unsupported mana control"),
        (CRIME_NOVELIST, "trigger mana origin"),
    ] {
        let result = mtg_witness::compile_pinned(raw);
        assert!(
            matches!(&result, CompileResult::Unsupported { path, reason }
                if !path.is_empty() && reason.contains(expected)),
            "{result:?}"
        );
    }
    // The frozen Raid line is unsupported by the parser. The parsed Junk
    // sacrifice clause is also checked separately as a compiler unit witness.
    let result = mtg_witness::compile_pinned(ROSE);
    assert!(
        matches!(&result, CompileResult::Unsupported { path, .. } if !path.is_empty()),
        "{result:?}"
    );
}

const MANABARBS: &str = record!("0f1afedd-c60f-454f-b84a-c8117aec0128");
const SCALD: &str = record!("1de0b522-f12a-4597-9d5f-9a246443487e");
const ANCIENT_TOMB: &str = record!("23467047-6dba-4498-b783-1ebc4f74b8c2");
const WILD_GROWTH: &str = record!("706ae742-1807-44b7-a4fa-f2e26f61519a");
const REGAL_BEHEMOTH: &str = record!("797c2b1c-c373-4735-b397-f561559c7c61");
const FERTILE_GROUND: &str = record!("cf14d4e5-5965-45ad-97f7-26facf2884b5");
const SIMIC_GROWTH_CHAMBER: &str = record!("046f5783-cc7b-416a-8cf6-2bcef9c2cc1a");
pub(super) const MANA_FLARE: &str = record!("97159138-c34b-416e-b079-5c952383a243");

fn activate_mana(game: &mut Game, q: u64, card: u32) {
    let object = Driver::object(game, card);
    let decision = Driver::request(game, q);
    let answer = decision.activate_mana(object);
    game.respond(decision.player, decision.id, answer).unwrap();
}

fn pick_color(game: &mut Game, q: u64, color: Color) {
    let decision = Driver::request(game, q);
    assert!(matches!(decision.reason, Reason::ManaColor { .. }));
    let answer = decision.pick_one(&Candidate::Color { color }).unwrap();
    game.respond(decision.player, decision.id, answer).unwrap();
}

fn put_aura_on_land(game: &mut Game, aura: u32, land: u32, payment: &[u32]) {
    Driver::cast(game, CardId(aura));
    Driver::pick_object(game, Driver::object(game, land));
    Driver::pay(game, payment);
    pass_round(game);
    assert_eq!(Driver::request(game, Q).reason, Reason::Priority);
}

fn production_rows(game: &Game) -> Vec<&ManaProductionFacts> {
    game.trace()
        .occurrences()
        .filter_map(|row| row.actual.mana.as_ref()?.production.as_ref())
        .collect()
}

/// CR 106.1b, 605.4a, 608.2d, 733.1: the payer chooses a type the land
/// actually produced. Its parent's and child's credits reverse together.
#[test]
fn mana_flare_restores_the_frozen_choice_and_reverses_abandoned_payment() {
    const BURST_OF_ENERGY: &str = record!("b795ecfd-31ac-4a2a-9679-97b088932d93");
    for q in [1, Q] {
        for (color, keep) in [(Color::U, true), (Color::G, false)] {
            let mut game = Game::with_trace(
                board_with(&[
                    MANA_FLARE,
                    MANA_REFLECTION,
                    SIMIC_GROWTH_CHAMBER,
                    MANABARBS,
                    BURST_OF_ENERGY,
                ])
                .permanent_or_hand("Simic Growth Chamber", 0, 0, false)
                .permanent_or_hand("Mana Flare", 1, 1, false)
                .permanent_or_hand("Mana Reflection", 0, 0, false)
                .permanent_or_hand("Manabarbs", 1, 1, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, true)
                .permanent_or_hand("Burst of Energy", 0, 0, true)
                .libraries("Forest", 4)
                .prepare(),
                TraceMode::Detailed,
            );
            let chamber = Driver::object(&game, 0);
            let flare = Driver::object(&game, 1);
            activate_mana(&mut game, q, 4);
            assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
            let before = game.state.rules.players[0].mana.clone();
            assert_eq!(mana(&game, Color::C), 4.into());
            assert_eq!(production_rows(&game).len(), 1, "Sol Ring is not a land");
            Driver::cast(&mut game, CardId(if keep { 5 } else { 6 }));
            if !keep {
                Driver::pick_object(&mut game, chamber);
            }
            activate_mana(&mut game, q, 0);
            let request = Driver::request(&mut game, q);
            assert_eq!(request.player, P0);
            assert_eq!(
                request.reason,
                Reason::ManaColor {
                    source: Some(flare)
                }
            );
            assert_eq!(
                request.candidates,
                [
                    Candidate::Color { color: Color::U },
                    Candidate::Color { color: Color::G }
                ]
            );
            assert_eq!(mana(&game, Color::U), 2.into());
            assert_eq!(mana(&game, Color::G), 2.into());
            let [casting] = game.state.rules.stack.as_slice() else {
                panic!("only the spell being cast belongs on the stack");
            };
            assert!(!matches!(casting.kind, StackKind::Triggered { .. }));
            assert_eq!(game.state.rules.pending_triggers.len(), 1);
            assert_recoverable((&game).into());

            let snapshot = game.snapshot().unwrap();
            let mut forged: Snapshot = strict_read(&snapshot).unwrap();
            let mut frame = serde_json::to_value(&forged.state.rules.frame).unwrap();
            let buckets = &mut frame["mana"]["ordered"][0]["witness"]["production"]["buckets"];
            assert_eq!(buckets.as_array().unwrap().len(), 2);
            buckets[0]["color"] = serde_json::json!("R");
            forged.state.rules.frame = serde_json::from_value(frame).unwrap();
            forged.state_sha256 = digest(&forged.state).unwrap();
            let error =
                Game::read_snapshot(game.prepared.as_ref().clone(), &canonical(&forged).unwrap())
                    .err()
                    .expect("different types in the witness and parent credit");
            assert!(
                error.contains("snapshot immediate mana continuation invariant"),
                "{error}"
            );

            let mut game = Game::restore(game.prepared.as_ref().clone(), &snapshot).unwrap();
            let restored = Driver::request(&mut game, q);
            assert_eq!(restored, request);
            assert!(
                game.respond(
                    P0,
                    restored.id,
                    Answer::Pick {
                        picks: vec![vec![2]]
                    }
                )
                .is_err()
            );
            pick_color(&mut game, q, color);
            assert!(matches!(
                Driver::request(&mut game, q).shape,
                Shape::Pay { .. }
            ));
            for kind in [Color::U, Color::G] {
                assert_eq!(mana(&game, kind), (2 + i64::from(kind == color)).into());
            }
            let rows = production_rows(&game);
            assert_eq!(rows.len(), 3);
            assert_eq!(rows[2].source, flare);
            assert!(rows[2].activation.is_none());
            assert_eq!(
                rows[2].buckets,
                [ManaBucket {
                    color,
                    amount: 1.into(),
                    restriction: None
                }]
            );

            Driver::pay(&mut game, &[]);
            assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
            assert_eq!(game.current(chamber).unwrap().tapped, keep);
            assert_eq!(game.state.rules.stack.len(), if keep { 2 } else { 0 });
            assert!(game.state.rules.pending_triggers.is_empty());
            if !keep {
                assert_eq!(game.state.rules.players[0].mana, before);
            }
            assert_recoverable((&game).into());
        }
    }
}

/// CR 106.1b, 605.4a: the first child makes green, but Mana Flare
/// sees only the colorless parent. Both children wait for the damage rider.
#[test]
fn mana_flare_copies_colorless_after_the_rider_and_ignores_sibling_types() {
    for q in [1, Q] {
        let mut game = Game::with_trace(
            board_with(&[MANA_FLARE, ANCIENT_TOMB, WILD_GROWTH])
                .permanent_or_hand("Wild Growth", 0, 0, true)
                .permanent_or_hand("Ancient Tomb", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Mana Flare", 1, 1, false)
                .libraries("Forest", 4)
                .prepare(),
            TraceMode::Detailed,
        );
        put_aura_on_land(&mut game, 0, 1, &[2]);
        let start = game.trace().occurrences().count();
        let mut life = game.state.rules.players[0].life.clone();
        life.subtract(&2.into());
        activate_mana(&mut game, q, 1);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(game.state.rules.players[0].life, life);
        assert_eq!(mana(&game, Color::C), 3.into());

        let committed: Vec<_> = game.trace().occurrences().skip(start).collect();
        let damage = committed
            .iter()
            .position(|row| row.actual.damage.is_some())
            .unwrap();
        let mana_rows: Vec<_> = committed
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let facts = row.actual.mana.as_ref()?.production.as_ref()?;
                Some((index, facts.source, facts.buckets[0].color))
            })
            .collect();
        assert_eq!(mana_rows.len(), 3);
        assert!(mana_rows[0].0 < damage && damage < mana_rows[1].0);
        assert_eq!(mana_rows[1].1, Driver::object(&game, 0));
        assert_eq!(mana_rows[1].2, Color::G);
        assert_eq!(mana_rows[2].1, Driver::object(&game, 3));
        assert_eq!(mana_rows[2].2, Color::C);
        assert_recoverable((&game).into());
    }
}

/// CR 106.12a, 205.3i: the printed subtype disjunction selects the
/// production event before its type can be copied.
#[test]
fn mana_flare_projection_composes_with_the_keepers_land_subtypes() {
    const KEEPER: &str = record!("a30241b4-5e92-44cd-b19b-7d6d59e95ada");
    for q in [1, Q] {
        let mut game = Game::new(
            board_with(&[KEEPER])
                .permanent_or_hand("Keeper of Progenitus", 1, 1, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
        );
        activate_mana(&mut game, q, 1);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(mana(&game, Color::G), 2.into());
        activate_mana(&mut game, q, 2);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(mana(&game, Color::U), 1.into());
        assert!(game.state.rules.stack.is_empty());
        assert_recoverable((&game).into());
    }
}

/// CR 106.12a–b, 614.15: ownership is immaterial. The Tower's self-
/// replacement determines the starting quantity before Reflection applies.
#[test]
fn mana_events_multiply_the_activators_own_tap_after_self_replacement() {
    const TOWER: &str = record!("32fbb638-ab14-4e8b-a07a-d4c44e3496f2");
    const MINE: &str = record!("33e85a8a-86df-4cdc-a9cc-8cbabe92c3c0");
    const POWER_PLANT: &str = record!("e11966cd-2ee3-4df4-b099-abf42dcdf0db");
    for q in [1, Q] {
        let mut game = Game::with_trace(
            board_with(&[MANA_REFLECTION, TOWER, MINE, POWER_PLANT])
                .permanent_or_hand("Sol Ring", 1, 0, false)
                .permanent_or_hand("Sol Ring", 1, 1, false)
                .permanent_or_hand("Mana Reflection", 0, 0, false)
                .permanent_or_hand("Urza's Tower", 0, 0, false)
                .permanent_or_hand("Urza's Mine", 0, 0, false)
                .permanent_or_hand("Urza's Power Plant", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
            TraceMode::Detailed,
        );
        activate_mana(&mut game, q, 0);
        assert_eq!(Driver::request(&mut game, q).player, P0);
        assert_eq!(mana(&game, Color::C), 4.into());
        activate_mana(&mut game, q, 3);
        assert_eq!(Driver::request(&mut game, q).player, P0);
        assert_eq!(mana(&game, Color::C), 10.into());
        Driver::pass(&mut game);
        activate_mana(&mut game, q, 1);
        let opponent = PlayerId(1);
        assert_eq!(Driver::request(&mut game, q).player, opponent);
        assert_eq!(game.mana(opponent, Color::C), Some(2.into()));
        assert_eq!(production_rows(&game).len(), 3);
        assert_recoverable((&game).into());
    }
}

/// CR 614.5, 616.1f: both replacements apply to each base bucket once.
/// CR 106.12b: the settled bundle is one production for Manabarbs.
#[test]
fn mana_events_multiply_a_bundle_with_both_replacements() {
    for q in [1, Q] {
        let mut game = Game::with_trace(
            board_with(&[
                MANA_REFLECTION,
                NYXBLOOM_ANCIENT,
                SIMIC_GROWTH_CHAMBER,
                MANABARBS,
            ])
            .permanent_or_hand("Simic Growth Chamber", 0, 0, false)
            .permanent_or_hand("Mana Reflection", 0, 0, false)
            .permanent_or_hand("Nyxbloom Ancient", 0, 0, false)
            .permanent_or_hand("Manabarbs", 1, 1, false)
            .libraries("Forest", 4)
            .prepare(),
            TraceMode::Detailed,
        );
        activate_mana(&mut game, q, 0);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(mana(&game, Color::G), 6.into());
        assert_eq!(mana(&game, Color::U), 6.into());
        assert_eq!(game.state.rules.stack.len(), 1);
        assert_eq!(production_rows(&game).len(), 1);
        let row = game
            .trace()
            .occurrences()
            .find(|row| row.actual.mana.is_some())
            .unwrap();
        let ProposedEvent::AddMana { buckets, .. } = &row.proposed else {
            panic!("mana production proposal");
        };
        assert_eq!(buckets.len(), 2);
        assert_eq!(row.quantities.len(), 2);
        for (bucket, application) in buckets.iter().zip(&row.quantities) {
            assert_eq!(bucket.amount, 1.into());
            assert_eq!(application.original, bucket.amount);
            assert_eq!(application.amount, 6.into());
            assert_eq!(application.applied.len(), 2);
            assert_ne!(application.applied[0], application.applied[1]);
        }
        assert_recoverable((&game).into());
    }
}

/// CR 106.12a, 605.1b and 605.4a: two land types still describe one
/// activation. Manabarbs and Scald use the stack, whereas Wild Growth
/// settles immediately and Sol Ring is outside both printed land filters.
#[test]
fn mana_events_match_activations_and_printed_land_filters() {
    for q in [1, Q] {
        let mut game = Game::with_trace(
            board_with(&[MANABARBS, SCALD, WILD_GROWTH, SIMIC_GROWTH_CHAMBER])
                .permanent_or_hand("Wild Growth", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Simic Growth Chamber", 0, 0, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand("Manabarbs", 1, 1, false)
                .permanent_or_hand("Scald", 1, 1, false)
                .permanent_or_hand("Island", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
            TraceMode::Detailed,
        );
        put_aura_on_land(&mut game, 0, 1, &[2]);
        pass_round(&mut game);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert!(game.state.rules.stack.is_empty());
        let start = production_rows(&game).len();

        activate_mana(&mut game, q, 1);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(mana(&game, Color::G), 2.into());
        assert_eq!(game.state.rules.stack.len(), 1);
        let rows = production_rows(&game);
        assert_eq!(rows.len(), start + 2);
        assert!(rows[start].producer_at_tap.is_some());
        assert!(rows[start + 1].activation.is_none());

        activate_mana(&mut game, q, 4);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(mana(&game, Color::C), 2.into());
        assert_eq!(game.state.rules.stack.len(), 1);

        activate_mana(&mut game, q, 3);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(mana(&game, Color::G), 3.into());
        assert_eq!(mana(&game, Color::U), 1.into());
        // Simic Growth Chamber has neither of Scald's required types.
        assert_eq!(game.state.rules.stack.len(), 2);
        assert_eq!(production_rows(&game).last().unwrap().buckets.len(), 2);
        activate_mana(&mut game, q, 7);
        let order = Driver::request(&mut game, q);
        assert_eq!(order.reason, Reason::OrderTriggers);
        assert_eq!(order.candidates.len(), 2);
        let seen = crate::checked_decision_labels(&game, &order);
        let descriptions = seen.decision_context.unwrap().candidates;
        assert_ne!(descriptions[0].text, descriptions[1].text);
        for (candidate, description) in order.candidates.iter().zip(descriptions) {
            let Candidate::Trigger { trigger } = candidate else {
                panic!("{candidate:?}");
            };
            let pending = game
                .state
                .rules
                .pending_triggers
                .iter()
                .find(|row| row.id == *trigger)
                .unwrap();
            let object = pending.source.unwrap();
            let printed = match object.card {
                CardId(5) => {
                    "Whenever a player taps a land for mana, this enchantment deals 1 damage to that player."
                }
                CardId(6) => {
                    "Whenever a player taps an Island for mana, this enchantment deals 1 damage to that player."
                }
                _ => panic!("{pending:?}"),
            };
            assert_eq!(description.text, printed);
            assert_eq!(
                description.source.unwrap().object,
                Some(game.handle_for(order.player, object).unwrap())
            );
        }
        game.respond(order.player, order.id, Answer::Order { order: vec![0, 1] })
            .unwrap();
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        // The Island adds one Manabarbs and one Scald trigger.
        assert_eq!(game.state.rules.stack.len(), 4);
        assert_eq!(production_rows(&game).len(), start + 5);
        assert_recoverable((&game).into());
    }
}

#[test]
fn decision_labels_distinguish_copies_with_the_same_trigger_text() {
    for q in [1, Q] {
        let mut game = Game::new(
            board_with(&[MANABARBS])
                .permanent_or_hand("Manabarbs", 0, 0, false)
                .permanent_or_hand("Manabarbs", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
        );
        activate_mana(&mut game, q, 2);
        let order = Driver::request(&mut game, q);
        assert_eq!(order.reason, Reason::OrderTriggers);
        assert_eq!(order.candidates.len(), 2);
        let seen = crate::checked_decision_labels(&game, &order);
        let labels = seen.decision_context.unwrap().candidates;
        assert_eq!(labels[0].text, labels[1].text);
        assert_eq!(
            labels[0].text,
            "Whenever a player taps a land for mana, this enchantment deals 1 damage to that player."
        );
        let mut sources = vec![];
        for (candidate, label) in order.candidates.iter().zip(labels) {
            let Candidate::Trigger { trigger } = candidate else {
                panic!("{candidate:?}");
            };
            let pending = game
                .state
                .rules
                .pending_triggers
                .iter()
                .find(|row| row.id == *trigger)
                .unwrap();
            let handle = game
                .handle_for(order.player, pending.source.unwrap())
                .unwrap();
            assert!(!label.text.contains(&handle.0));
            assert_eq!(label.source.unwrap().object, Some(handle.clone()));
            sources.push(handle);
        }
        assert_ne!(sources[0], sources[1]);
        assert_recoverable((&game).into());
        game.respond(order.player, order.id, Answer::Order { order: vec![1, 0] })
            .unwrap();
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(game.state.rules.stack.len(), 2);
    }
}

/// CR 605.3b and 605.4a: Ancient Tomb pays its rider before the child
/// offers a color. The parent and child stay in the original cast payment.
#[test]
fn mana_events_tomb_rider_precedes_the_restorable_child_choice() {
    for q in [1, Q] {
        let mut game = Game::with_trace(
            board_with(&[ANCIENT_TOMB, FERTILE_GROUND, WILD_GROWTH, MANA_REFLECTION])
                .permanent_or_hand("Wild Growth", 0, 0, true)
                .permanent_or_hand("Ancient Tomb", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, true)
                .permanent_or_hand("Fertile Ground", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Mana Reflection", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
            TraceMode::Detailed,
        );
        put_aura_on_land(&mut game, 0, 1, &[2]);
        put_aura_on_land(&mut game, 5, 1, &[3]);
        Driver::cast(&mut game, CardId(4));
        let life = game.state.rules.players[0].life.clone();
        let start = game.trace().occurrences().count();
        activate_mana(&mut game, q, 1);
        let decision = Driver::request(&mut game, q);
        let aura = Driver::object(&game, 5);
        assert_eq!(decision.reason, Reason::ManaColor { source: Some(aura) });
        assert_eq!(decision.player, P0);
        assert_eq!(decision.candidates.len(), 5);
        assert_eq!(mana(&game, Color::C), 4.into());
        assert_eq!(mana(&game, Color::G), 2.into());
        let mut remaining_life = life;
        remaining_life.subtract(&2.into());
        assert_eq!(game.state.rules.players[0].life, remaining_life);
        let committed: Vec<_> = game.trace().occurrences().skip(start).collect();
        let parent = committed
            .iter()
            .position(|row| row.actual.mana.is_some())
            .unwrap();
        let damage = committed
            .iter()
            .position(|row| row.actual.damage.is_some())
            .unwrap();
        let child = committed
            .iter()
            .rposition(|row| row.actual.mana.is_some())
            .unwrap();
        assert!(parent < damage && damage < child);
        assert_recoverable((&game).into());

        pick_color(&mut game, q, Color::U);
        assert!(matches!(
            Driver::request(&mut game, q).shape,
            Shape::Pay { .. }
        ));
        assert_eq!(mana(&game, Color::U), 1.into());
        Driver::pay(&mut game, &[]);
        assert_eq!(game.state.rules.stack.len(), 1);
        assert_recoverable((&game).into());
    }
}

/// CR 725.1: Regal Behemoth reads the designation as the player taps
/// the land. The same controller's first tap lacks a designation.
#[test]
fn mana_events_regal_freezes_the_monarch_gate() {
    for q in [1, Q] {
        let mut board = board_with(&[REGAL_BEHEMOTH])
            .permanent_or_hand("Regal Behemoth", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false);
        for _ in 0..6 {
            board = board.permanent_or_hand("Forest", 0, 0, false);
        }
        let mut game = Game::new(
            board
                .permanent_or_hand("Regal Behemoth", 1, 1, false)
                .permanent_or_hand("Forest", 1, 1, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
        );
        activate_mana(&mut game, q, 1);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(mana(&game, Color::G), 1.into());

        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[2, 3, 4, 5, 6]);
        pass_round(&mut game);
        pass_round(&mut game);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(game.state.rules.monarch, Some(P0));
        activate_mana(&mut game, q, 7);
        let decision = Driver::request(&mut game, q);
        assert_eq!(
            decision.reason,
            Reason::ManaColor {
                source: Some(Driver::object(&game, 0))
            }
        );
        assert_eq!(decision.candidates.len(), 5);
        assert_recoverable((&game).into());
        pick_color(&mut game, q, Color::U);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(mana(&game, Color::U), 1.into());
        activate_mana(&mut game, q, 10);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(mana(&game, Color::C), 2.into());
        Driver::pass(&mut game);
        let opponent = Driver::request(&mut game, q).player;
        assert_eq!(opponent, PlayerId(1));
        activate_mana(&mut game, q, 9);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(game.mana(opponent, Color::G), Some(1.into()));
        assert_eq!(game.state.rules.monarch, Some(P0));
        assert_recoverable((&game).into());
    }
}

/// CR 733.1: the dependent activation refunds both greens first. The
/// originating activation then reverses both credits, its tap, and its
/// pending Manabarbs trigger. A kept activation keeps the whole chain.
#[test]
fn mana_events_reverse_bundled_children_through_nested_payment() {
    use mtg_contracts::kir::{Node, PlayerExpr, Verb};
    use mtg_contracts::{CostTerm, ManaActivationRestriction, ManaProduction};

    for q in [1, Q] {
        for kept in [false, true] {
            let burst = record!("b795ecfd-31ac-4a2a-9679-97b088932d93");
            let mut catalog = catalog_with(&[WILD_GROWTH, MANABARBS, MANA_REFLECTION, burst]);
            let signet = catalog
                .definitions
                .iter_mut()
                .find(|d| d.name == "Izzet Signet")
                .unwrap();
            let ability = &mut signet.mana_abilities[0];
            let cost = ability
                .costs
                .0
                .iter_mut()
                .find_map(|term| {
                    if let CostTerm::Mana { cost } = term {
                        Some(cost)
                    } else {
                        None
                    }
                })
                .unwrap();
            cost.generic = 0.into();
            cost.colored = vec![Color::G; 3];
            ability.restriction = Some(ManaActivationRestriction::OnceEachTurn);
            ability.production = ManaProduction::Fixed {
                symbols: vec![Color::U],
            };
            if kept {
                ability.riders = vec![Node::Do(Verb::GainLife {
                    player: PlayerExpr::you(mtg_contracts::kir::Context::Activated),
                    amount: Amount::Fixed { value: 1.into() },
                })];
            }
            signet.source_labels = None;
            signet.capabilities = signet.requirements();
            let mut game = Game::with_trace(
                Board::new(catalog, "mana-production-reversal")
                    .step(TurnStep::PrecombatMain)
                    .permanent_or_hand("Wild Growth", 0, 0, true)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Izzet Signet", 0, 0, false)
                    .permanent_or_hand("Grizzly Bears", 0, 0, true)
                    .permanent_or_hand("Sol Ring", 0, 0, false)
                    .permanent_or_hand("Manabarbs", 1, 1, false)
                    .permanent_or_hand("Burst of Energy", 0, 0, true)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Mana Reflection", 0, 0, false)
                    .libraries("Forest", 4)
                    .prepare(),
                TraceMode::Detailed,
            );
            put_aura_on_land(&mut game, 0, 1, &[2]);
            pass_round(&mut game);
            // Leave the main phase where Wild Growth was paid for, so the
            // test starts with no vacant green entry left by that payment.
            for _ in 0..20 {
                let decision = Driver::request(&mut game, q);
                if game.state.rules.turn.step == TurnStep::PostcombatMain {
                    assert_eq!(decision.reason, Reason::Priority);
                    break;
                }
                let answer = match decision.reason {
                    Reason::Priority => decision.pass(),
                    Reason::Attackers => decision.attack(vec![]),
                    other => panic!("advance to main phase: {other:?}"),
                };
                game.respond(decision.player, decision.id, answer).unwrap();
            }
            assert_eq!(game.state.rules.turn.step, TurnStep::PostcombatMain);

            activate_mana(&mut game, q, 5);
            assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
            Driver::cast(&mut game, CardId(4));
            activate_mana(&mut game, q, 3);
            activate_mana(&mut game, q, 1);
            assert_eq!(Driver::request(&mut game, q).player, P0);
            assert_eq!(mana(&game, Color::G), 3.into());
            assert_eq!(game.state.rules.pending_triggers.len(), 1);
            let manabarbs = game.state.rules.pending_triggers[0].id;
            Driver::pay(&mut game, &[]);
            assert_eq!(Driver::request(&mut game, q).player, P0);
            assert_eq!(mana(&game, Color::G), 0.into());
            assert_eq!(mana(&game, Color::U), 2.into());
            assert!(game.mana_ability_used(Driver::object(&game, 3)));
            assert_recoverable((&game).into());

            // The spell still needs green.
            Driver::pay(&mut game, &[]);
            assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
            assert_eq!(mana(&game, Color::G), 0.into());
            assert_eq!(mana(&game, Color::U), (2 * i64::from(kept)).into());
            if !kept {
                let pool = &game.state.rules.players[0].mana;
                assert!(!pool.contains_key(&Color::G));
                assert!(!pool.contains_key(&Color::U));
            }
            assert_eq!(mana(&game, Color::C), 4.into());
            assert_eq!(game.current(Driver::object(&game, 1)).unwrap().tapped, kept);
            assert_eq!(game.current(Driver::object(&game, 3)).unwrap().tapped, kept);
            assert_eq!(game.mana_ability_used(Driver::object(&game, 3)), kept);
            assert_eq!(game.state.rules.stack.len(), usize::from(kept));
            if kept {
                assert!(matches!(
                    &game.state.rules.stack[0].kind,
                    StackKind::Triggered { trigger_id, .. } if *trigger_id == manabarbs
                ));
            }
            assert_recoverable((&game).into());

            let signet = Driver::object(&game, 3);
            if kept {
                Driver::cast(&mut game, CardId(7));
                Driver::pick_object(&mut game, signet);
                Driver::pay(&mut game, &[8]);
                while !game.state.rules.stack.is_empty() {
                    pass_round(&mut game);
                    assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
                }
            }
            assert!(!game.current(signet).unwrap().tapped);
            let decision = Driver::request(&mut game, q);
            assert_eq!(
                decision
                    .index(&Candidate::Action {
                        action: Action::ActivateMana { object: signet },
                    })
                    .is_some(),
                !kept,
            );
            if !kept {
                activate_mana(&mut game, q, 3);
                assert!(matches!(
                    Driver::request(&mut game, q).shape,
                    Shape::Pay { .. }
                ));
            } else {
                assert!(
                    game.respond(decision.player, decision.id, decision.activate_mana(signet))
                        .is_err()
                );
            }
            assert_recoverable((&game).into());
        }
    }
}

const OVERGROWTH: &str = record!("e6ccebf4-f4f0-404f-a634-4d751ef9c8aa");
const RELIC_OF_LEGENDS: &str = record!("4d9554de-c005-41ab-a941-39328ebff9de");
const PARADISE_MANTLE: &str = record!("c1121b83-1ba2-473d-89c9-e3bbd4529072");
const PATH_OF_ANCESTRY: &str = record!("b473e293-59e3-4e04-acf2-622604aeb25f");

/// CR 106.12a: only an ability's own tap symbol qualifies. A
/// granted tap symbol qualifies on its host, and zero mana never does.
#[test]
fn mana_events_prove_the_exact_own_tap_and_positive_output() {
    for q in [1, Q] {
        let mut game = Game::with_trace(
            board_with(&[
                RELIC_OF_LEGENDS,
                PARADISE_MANTLE,
                PATH_OF_ANCESTRY,
                MANABARBS,
                MANA_REFLECTION,
                MANA_FLARE,
            ])
            .permanent_or_hand("Relic of Legends", 0, 0, false)
            .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
            .permanent_or_hand("Paradise Mantle", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Path of Ancestry", 0, 0, false)
            .permanent_or_hand("Manabarbs", 1, 1, false)
            .permanent_or_hand("Mana Reflection", 0, 0, false)
            .permanent_or_hand("Mana Flare", 1, 1, false)
            .libraries("Forest", 4)
            .prepare(),
            TraceMode::Detailed,
        );
        let select_relic = |game: &mut Game, index| {
            activate_mana(game, q, 0);
            let decision = Driver::request(game, q);
            let answer = decision
                .pick_one(&Candidate::ManaAbility {
                    ability: ManaAbilityIdentity::Printed { index },
                })
                .unwrap();
            game.respond(decision.player, decision.id, answer).unwrap();
        };
        select_relic(&mut game, 1);
        let helper = Driver::object(&game, 1);
        Driver::pick_object(&mut game, helper);
        pick_color(&mut game, q, Color::U);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert!(game.current(Driver::object(&game, 1)).unwrap().tapped);
        let rows = production_rows(&game);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].activation.as_ref().unwrap().tap.is_none());
        assert!(rows[0].producer_at_tap.is_none());
        assert_eq!(mana(&game, Color::U), 1.into());

        select_relic(&mut game, 0);
        pick_color(&mut game, q, Color::G);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        let rows = production_rows(&game);
        assert_eq!(rows.len(), 2);
        assert_eq!(mana(&game, Color::G), 2.into());
        assert!(rows[1].activation.as_ref().unwrap().tap.is_some());
        assert_eq!(
            rows[1].producer_at_tap.as_ref().unwrap().object,
            Driver::object(&game, 0)
        );

        let equipment = Driver::object(&game, 2);
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: equipment,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        let creature = Driver::object(&game, 3);
        Driver::pick_object(&mut game, creature);
        Driver::pay(&mut game, &[]);
        pass_round(&mut game);
        activate_mana(&mut game, q, 3);
        pick_color(&mut game, q, Color::R);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        let rows = production_rows(&game);
        assert_eq!(rows.len(), 3);
        let granted = rows[2].activation.as_ref().unwrap();
        assert!(matches!(
            granted.ability,
            ManaAbilityIdentity::Granted { .. }
        ));
        assert!(granted.tap.is_some());
        assert_eq!(
            rows[2].producer_at_tap.as_ref().unwrap().object,
            Driver::object(&game, 3)
        );
        assert!(game.state.rules.stack.is_empty());

        activate_mana(&mut game, q, 4);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert!(game.current(Driver::object(&game, 4)).unwrap().tapped);
        assert_eq!(production_rows(&game).len(), 3);
        assert!(game.state.rules.stack.is_empty());
        assert_recoverable((&game).into());
    }
}

/// The affected land's controller receives the entire additional bundle.
#[test]
fn mana_events_follow_the_land_controller_across_an_aura() {
    for q in [1, Q] {
        let mut game = Game::new(
            board_with(&[OVERGROWTH])
                .permanent_or_hand("Overgrowth", 0, 0, true)
                .permanent_or_hand("Forest", 1, 1, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
        );
        put_aura_on_land(&mut game, 0, 1, &[2, 3, 4]);
        Driver::pass(&mut game);
        assert_eq!(Driver::request(&mut game, q).player, PlayerId(1));
        activate_mana(&mut game, q, 1);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(game.mana(PlayerId(1), Color::G), Some(3.into()));
        assert_eq!(mana(&game, Color::G), Quantity::zero());
        assert_recoverable((&game).into());
    }
}

/// CR 106.1b, 605.1b, 605.4a: Kinnan, Bonder Prodigy: "Whenever you tap a
/// nonland permanent for mana, add one mana of any type that permanent
/// produced." Sol Ring and Llanowar Elves each make one more of their own
/// type; a Forest makes nothing more.
#[test]
fn kinnan_adds_a_type_only_nonland_permanents_produced() {
    const KINNAN: &str = record!("8d11aa49-d4cd-48b1-aa0f-8548fa733416");
    for q in [1, Q] {
        let mut game = Game::new(
            board_with(&[KINNAN])
                .permanent_or_hand("Kinnan, Bonder Prodigy", 0, 0, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand("Llanowar Elves", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
        );
        for (card, color, total) in [(1, Color::C, 3), (2, Color::G, 2), (3, Color::G, 3)] {
            activate_mana(&mut game, q, card);
            assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
            assert_eq!(mana(&game, color), total.into(), "card {card}");
        }
        assert!(game.state.rules.stack.is_empty());
        assert_recoverable((&game).into());
    }
}
