//! CR 400.7d, 601.2b/f–h, 614.12, 702.33a/c–e:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::{CardFace, KICKER_COST, kir::CounterKind};
use mtg_sim::policy::{Policy, Strategy};

const R7: &str = mtg_witness::CURRENT_MANIFEST;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}
const CHALICE: &str = r7!("0a79237e-0811-4a8a-bd4d-db3ca91bff22");
const PACK: &str = r7!("be6e835c-822e-45ff-a992-249d4d9781dc");
const KAVU: &str = r7!("ce585b28-f22f-41ba-8858-aebc0164922d");
const ACOLYTE: &str = r7!("53ec394a-5aaa-4d83-82ec-f00e99902c0d");
const MARKET: &str = r7!("21338b71-37f5-4121-9b84-565025ebcd17");
const PALETTE: &str = r7!("6d588e25-7b4d-43c0-b45b-1b0ffb277a78");
const TITAN: &str = r7!("df166d0e-f944-404d-83b9-8cf53e220774");
const LIGHTKEEPER: &str = r7!("7f31aa43-cf75-4488-b47f-e16e923a2d01");

fn fixture(raw: &str, cards: &[(&str, Option<Tiers>)]) -> Board {
    let result = mtg_witness::compile(R7, raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen cost witness failed: {result:?}");
    };
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(*definition);
    board_with_catalog(cards, catalog)
}

fn select(game: &mut Game, times: usize) {
    let choice = expect(game, 0, Reason::AdditionalCosts);
    assert!(matches!(
        choice.candidates.as_slice(),
        [Candidate::AdditionalCost { id, .. }] if id == KICKER_COST
    ));
    let seen = crate::checked_decision_labels(game, &choice);
    let spell = game.state.rules.stack.last().unwrap().source.unwrap();
    let definition = game.copiable_definition(spell).unwrap();
    let cost = definition
        .spell
        .as_ref()
        .unwrap()
        .optional_additional_costs
        .first()
        .unwrap();
    let printed = &definition.source_labels.as_ref().unwrap().blocks[cost.source_block as usize];
    assert!(printed.contains("kicker") || printed.contains("Kicker"));
    let labels = seen.decision_context.unwrap().candidates;
    assert_eq!(&labels[0].text, printed);
    let label_source = labels[0].source.as_ref().unwrap();
    assert_eq!(&label_source.text, printed);
    assert_eq!(
        label_source.object,
        Some(game.handle_for(choice.player, spell).unwrap())
    );
    assert_recoverable((&*game).into());
    game.respond(
        choice.player,
        choice.id,
        Answer::Pick {
            picks: vec![vec![0; times]],
        },
    )
    .unwrap();
}

fn quote(game: &mut Game, times: usize) -> Result<ManaCost, String> {
    Driver::request(game, u64::MAX);
    let o = observation(game, 0);
    let card = o
        .decision
        .as_ref()
        .unwrap()
        .candidates
        .iter()
        .find_map(|c| match c {
            Candidate::Action {
                action: Action::Cast { card },
            } => Some(card),
            _ => None,
        })
        .unwrap();
    game.quote_optional_cast_cost(
        o.view.viewer,
        card,
        CardFace::Front,
        None,
        &vec![KICKER_COST.into(); times],
    )
}

#[test]
fn multikicker_chalice_locks_cost_and_enters_with_charge_counters() {
    const STATUE: &str = include_str!(
        "../../../../../tests/fixtures/cards/183954d2-7b40-4c7e-adfa-d80191ab5ad6.json"
    );
    let mut b =
        fixture(CHALICE, &[(STATUE, None)]).permanent_or_hand("Everflowing Chalice", 0, 0, true);
    for _ in 0..6 {
        b = b.permanent_or_hand("Forest", 0, 0, false);
    }
    let mut g = Game::new(
        b.permanent_or_hand("God-Pharaoh's Statue", 1, 1, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    let cost = quote(&mut g, 2).unwrap();
    assert_eq!(cost.generic, 6.into());
    Driver::cast(&mut g, CardId(0));
    select(&mut g, 2);
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    let spell = g.state.rules.stack.last().unwrap();
    assert_eq!(spell.paid.as_ref(), Some(&cost));
    assert_eq!(g.stack_mana_value(spell).unwrap(), 0.into());
    settle(&mut g);
    let chalice = g.current(Driver::object(&g, 0)).unwrap();
    assert_eq!(
        chalice.counter_count(&CounterKind::Named {
            name: "charge".into()
        }),
        2.into()
    );
    let source = Driver::object(&g, 0);
    Driver::action(&mut g, Action::ActivateMana { object: source });
    Driver::request(&mut g, u64::MAX);
    assert_eq!(
        g.state.rules.players[0].mana.get(&Color::C),
        Some(&2.into())
    );
    assert_recoverable((&g).into());
}

#[test]
fn multikicker_pack_has_colored_payments_and_blink_has_no_cast_facts() {
    const CLOUDSHIFT: &str = include_str!(
        "../../../../../tests/fixtures/cards/6879f5ce-7a1b-4606-bad1-885779b0d456.json"
    );
    let mut b = fixture(PACK, &[(CLOUDSHIFT, None)]).permanent_or_hand("Gnarlid Pack", 0, 0, true);
    for _ in 0..6 {
        b = b.permanent_or_hand("Forest", 0, 0, false);
    }
    let mut g = Game::new(
        b.permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Cloudshift", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
    );
    let cost = quote(&mut g, 2).unwrap();
    assert_eq!(cost.generic, 3.into());
    assert_eq!(cost.colored, [Color::G; 3]);
    Driver::cast(&mut g, CardId(0));
    select(&mut g, 2);
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    settle(&mut g);
    let pack = Driver::object(&g, 0);
    assert_eq!(g.current(pack).unwrap().plus_one_counters, 2.into());
    Driver::cast(&mut g, CardId(8));
    Driver::pick_object(&mut g, pack);
    Driver::pay(&mut g, &[7]);
    settle(&mut g);
    let blinked = Driver::object(&g, 0);
    assert_ne!(blinked, pack);
    assert_eq!(g.current(blinked).unwrap().plus_one_counters, 0.into());
}

#[test]
fn fixed_kicker_is_optional_and_cannot_be_paid_twice() {
    for times in 0..=1 {
        let mut b = fixture(KAVU, &[]).permanent_or_hand("Untamed Kavu", 0, 0, true);
        for _ in 0..5 {
            b = b.permanent_or_hand("Forest", 0, 0, false);
        }
        let mut g = Game::new(b.libraries("Forest", 4).prepare());
        assert!(quote(&mut g, 2).is_err());
        assert_eq!(
            quote(&mut g, times).unwrap().generic,
            (1 + 3 * times as i64).into()
        );
        Driver::cast(&mut g, CardId(0));
        let d = expect(&mut g, 0, Reason::AdditionalCosts);
        assert!(
            g.respond(
                d.player,
                d.id,
                Answer::Pick {
                    picks: vec![vec![0, 0]]
                }
            )
            .is_err()
        );
        select(&mut g, times);
        Driver::pay(
            &mut g,
            if times == 0 {
                &[1, 2]
            } else {
                &[1, 2, 3, 4, 5]
            },
        );
        settle(&mut g);
        let kavu = g.current(Driver::object(&g, 0)).unwrap();
        assert_eq!(kavu.plus_one_counters, (3 * times as i64).into());
    }
}

#[test]
fn fixed_kicker_on_acolyte_adds_its_colored_payment_and_entry_counters() {
    let b = fixture(ACOLYTE, &[]).permanent_or_hand("Shalai's Acolyte", 0, 0, true);
    let b = (0..6).fold(b, |board, _| board.permanent_or_hand("Forest", 0, 0, false));
    let mut g = Game::new(
        b.permanent_or_hand("Plains", 0, 0, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    let cost = quote(&mut g, 1).unwrap();
    assert_eq!(cost.generic, 5.into());
    assert_eq!(cost.colored, [Color::W, Color::G]);
    Driver::cast(&mut g, CardId(0));
    select(&mut g, 1);
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6, 7]);
    settle(&mut g);
    let acolyte = g.current(Driver::object(&g, 0)).unwrap();
    assert_eq!(acolyte.plus_one_counters, 2.into());
}

#[test]
fn develop_plans_repeatable_cost_using_the_same_quote_as_payment() {
    for lands in [1, 2] {
        let b = fixture(CHALICE, &[]).permanent_or_hand("Everflowing Chalice", 0, 0, true);
        let b = (0..lands).fold(b, |board, _| board.permanent_or_hand("Forest", 0, 0, false));
        let mut g = Game::new(b.libraries("Forest", 4).prepare());
        let request = Driver::request(&mut g, u64::MAX);
        let catalog = g.prepared.catalog.clone();
        let mut strategy = Strategy::new(&catalog, Policy::Develop, [0; 4]);
        let priority = observation(&g, 0);
        let answer = strategy.choose_with_game(&priority, &g).unwrap();
        let d = priority.decision.as_ref().unwrap();
        assert!(matches!(&answer, Answer::Pick { picks }
            if matches!(d.candidate(picks[0][0]), Ok(Candidate::Action { action: Action::Cast { .. } }))));
        g.respond(request.player, request.id, answer).unwrap();
        let d = expect(&mut g, 0, Reason::AdditionalCosts);
        let answer = strategy.choose_with_game(&observation(&g, 0), &g).unwrap();
        assert_eq!(
            answer,
            Answer::Pick {
                picks: vec![vec![0; usize::from(lands == 2)]]
            }
        );
        g.respond(d.player, d.id, answer).unwrap();
    }
}

#[test]
fn linked_costs_and_counter_mana_decline_unimplemented_riders() {
    for raw in [TITAN, LIGHTKEEPER, PALETTE] {
        let result = mtg_witness::compile(R7, raw);
        assert!(
            matches!(result, mtg_compiler::CompileResult::Unsupported { ref path, .. } if !path.is_empty()),
            "{result:?}"
        );
    }
}

/// CR 605.1b, 608.2h: a trigger tied to a phase uses the stack and
/// counts the source's current named counters when it resolves.
#[test]
fn source_counter_mana_counts_black_markets_charge_counters() {
    let mut game = Game::new(
        fixture(MARKET, &[])
            .step(TurnStep::Draw)
            .permanent_or_hand("Black Market", 0, 0, false)
            .permanent_or_hand("Murder", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    let bears = Driver::object(&game, 2);
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, bears);
    Driver::pay(&mut game, &[3, 4, 5]);
    settle(&mut game);
    let market = Driver::object(&game, 0);
    assert_eq!(
        game.current(market)
            .unwrap()
            .counter_count(&CounterKind::Named {
                name: "charge".into(),
            }),
        1.into()
    );
    for _ in 0..12 {
        Driver::request(&mut game, u64::MAX);
        if game.state.rules.players[0].mana.get(&Color::B) == Some(&1.into()) {
            assert_eq!(game.turn().step, TurnStep::PrecombatMain);
            assert_recoverable((&game).into());
            return;
        }
        Driver::pass(&mut game);
    }
    panic!("the precombat main phase trigger never added its charge-counter mana");
}
