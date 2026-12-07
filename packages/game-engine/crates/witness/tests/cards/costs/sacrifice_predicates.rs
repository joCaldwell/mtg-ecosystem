//! CR 205.2, 601.2h, 602.2b, 701.21a: a chosen sacrifice reads the
//! permanent's characteristics when paying the cost.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const MAGMAW: &str = record!("bc891258-2f22-4248-9972-4f41905744c6");
const HEARTFIRE: &str = record!("2f6f5054-4a48-458e-969e-3a0f0e507354");
const CHANDRA: &str = record!("882619f7-69b4-4ce0-be4e-1e34e608f925");
const OOZE_GARDEN: &str = record!("ed1e065d-93b8-4017-9e12-427443548fc5");
const ACIDIC_SLIME: &str = record!("21f45043-5419-4019-8b6c-e5294bd5f549");
const FLAMEWRIGHT: &str = record!("0c73f566-3b8a-4d57-b7a9-7437b6f1f66d");
const UNBRIDLED_GROWTH: &str = record!("d749d075-6135-486a-a94a-36c3142960d7");
const ELITE_HEADHUNTER: &str = record!("fad0118b-d046-4ee7-87d9-e6799f70a7a8");

fn target_opponent(g: &mut Game) {
    let decision = Driver::request(g, u64::MAX);
    assert!(matches!(decision.reason, Reason::Targets { .. }));
    answer_candidate(
        g,
        &decision,
        Candidate::Player {
            player: PlayerId(1),
        },
    );
}

#[test]
fn magmaw_sacrifices_a_nonland_permanent() {
    let mut g = Game::new(
        board(&[(MAGMAW, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Magmaw", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Glorious Anthem", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .empty_libraries()
            .prepare(),
    );
    let source = Driver::object(&g, 0);
    let anthem = Driver::object(&g, 2);
    let opponent_life = life(&g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    target_opponent(&mut g);
    Driver::pay(&mut g, &[1]);
    let decision = expect(&mut g, 0, Reason::SacrificeCost);
    assert_eq!(
        decision.candidates,
        [source, anthem].map(|object| Candidate::Object { object })
    );
    let view = observation(&g, 0).view;
    let visible = |id: ObjectId| {
        let oracle = &g.state.rules.cards[&id.card].oracle_id;
        view.objects
            .iter()
            .find(|o| &o.oracle_id == oracle)
            .unwrap()
            .handle
            .clone()
    };
    assert_eq!(
        g.next_test_viewer_decision().candidates,
        [visible(source), visible(anthem)].map(|object| Candidate::Object { object }),
    );
    assert_recoverable((&g).into());
    Driver::pick_object(&mut g, anthem);
    expect(&mut g, 0, Reason::Priority);
    assert_recoverable((&g).into());

    // CR 608.2m, 800.4a: once resolution starts, a concession removes
    // the stack entry but leaves the started invocation with its paid fact.
    let mut departed = g.fork();
    let id = departed.state.rules.stack.last().unwrap().id;
    let land = departed
        .object_before(Driver::object(&departed, 1))
        .unwrap();
    for _ in 0..departed.live_players().len() {
        Driver::pass(&mut departed);
    }
    for _ in 0..32 {
        if matches!(&departed.state.rules.frame, Frame::Resolve { frame } if frame.stack_id == id) {
            break;
        }
        departed.advance(Budget::new(1));
    }
    assert!(
        matches!(&departed.state.rules.frame, Frame::Resolve { frame } if frame.stack_id == id)
    );
    departed.concede(PlayerId(0)).unwrap();
    departed.advance(Budget::new(1));
    assert!(departed.state.rules.detached[&id].sacrificed.is_some());
    checked(&departed);
    assert_recoverable((&departed).into());
    let mut forged: Snapshot = mtg_contracts::strict_read(&departed.snapshot().unwrap()).unwrap();
    forged.state.rules.detached.get_mut(&id).unwrap().sacrificed = Some(land);
    assert_ineligible_fact(&departed, forged);

    settle(&mut g);
    assert_eq!(zone(&g, 1), Some(Zone::Battlefield));
    assert_eq!(zone(&g, 2), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(life(&g, 1), plus(&opponent_life, -1));
}

#[test]
fn heartfire_sacrifices_a_creature_or_planeswalker() {
    let mut g = Game::new(
        board(&[(HEARTFIRE, Some(Tiers::EXECUTES)), (CHANDRA, None)])
            .permanent_or_hand("Heartfire", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Chandra, Novice Pyromancer", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let bears = Driver::object(&g, 3);
    let chandra = Driver::object(&g, 4);
    let opponent_life = life(&g, 1);
    Driver::cast(&mut g, CardId(0));
    target_opponent(&mut g);
    Driver::pay(&mut g, &[1, 2]);
    let decision = expect(&mut g, 0, Reason::SacrificeCost);
    assert_eq!(
        decision.candidates,
        [bears, chandra].map(|object| Candidate::Object { object })
    );
    assert_recoverable((&g).into());
    Driver::pick_object(&mut g, chandra);
    expect(&mut g, 0, Reason::Priority);
    assert_recoverable((&g).into());

    // The substituted fact is well-formed and has the correct controller,
    // but a Mountain cannot pay this cost even in the saved appearance.
    let mut snapshot: Snapshot = mtg_contracts::strict_read(&g.snapshot().unwrap()).unwrap();
    snapshot.state.rules.stack.last_mut().unwrap().sacrificed =
        Some(g.object_before(Driver::object(&g, 1)).unwrap());
    assert_ineligible_fact(&g, snapshot);

    settle(&mut g);
    assert_eq!(zone(&g, 3), Some(Zone::Battlefield));
    assert_eq!(zone(&g, 4), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(life(&g, 1), plus(&opponent_life, -4));
}

fn assert_ineligible_fact(g: &Game, mut forged: Snapshot) {
    forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
    let forged = mtg_contracts::canonical(&forged).unwrap();
    let Err(error) = Game::read_snapshot(g.prepared.as_ref().clone(), &forged) else {
        panic!("accepted an ineligible sacrifice");
    };
    assert!(
        error.contains("snapshot sacrificed cost predicate invariant"),
        "{error}"
    );
}

#[test]
fn ooze_garden_clause_only_excludes_oozes_from_the_cost() {
    use mtg_contracts::kir::{Atom, Pred};

    // Checked synthetic, clause only. The printed X/X token body is still
    // unsupported. Use Magmaw's damage effect to witness the cost at runtime.
    assert!(matches!(
        mtg_witness::compile_pinned(OOZE_GARDEN),
        mtg_compiler::CompileResult::Unsupported { path, reason }
            if path == "operand" && reason == "operand:token_stat:x"
    ));
    let mtg_compiler::CompileResult::Lowered { mut definition } =
        mtg_witness::compile_pinned(MAGMAW)
    else {
        panic!("invalid pinned Magmaw");
    };
    let [
        _,
        CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        },
    ] = definition.activated[0].cost.0.as_mut_slice()
    else {
        panic!("expected mana and a chosen sacrifice");
    };
    cost.filter = Pred(vec![
        Atom::Type {
            kind: CardKind::Creature,
        },
        Atom::NotSubtype {
            subtype: "Ooze".into(),
        },
    ]);
    definition.source_labels = None;
    definition.capabilities = definition.requirements();
    definition.validate().unwrap();
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(*definition);
    let mut g = Game::new(
        board_with_catalog(&[(ACIDIC_SLIME, None)], catalog)
            .permanent_or_hand("Magmaw", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Acidic Slime", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let source = Driver::object(&g, 0);
    let bears = Driver::object(&g, 3);
    let opponent_life = life(&g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    target_opponent(&mut g);
    Driver::pay(&mut g, &[1]);
    let decision = expect(&mut g, 0, Reason::SacrificeCost);
    assert_eq!(
        decision.candidates,
        [source, bears].map(|object| Candidate::Object { object })
    );
    assert_recoverable((&g).into());
    Driver::pick_object(&mut g, bears);
    expect(&mut g, 0, Reason::Priority);
    assert_recoverable((&g).into());
    settle(&mut g);
    assert_eq!(zone(&g, 2), Some(Zone::Battlefield));
    assert_eq!(zone(&g, 3), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert_eq!(life(&g, 1), plus(&opponent_life, -1));
}

#[test]
fn unaudited_keyword_costs_still_reject() {
    let result = mtg_witness::compile_pinned(FLAMEWRIGHT);
    assert!(
        matches!(result, mtg_compiler::CompileResult::Unsupported { ref path, ref reason }
        if path == "cost" && reason == "unsupported complete sacrifice filter"),
        "Flamewright: {result:?}"
    );
}

/// CR 201.5, 700.7: Unbridled Growth's "Sacrifice this Aura" names the
/// Aura itself, a word of its type line, so the cost is the source.
#[test]
fn this_aura_sacrifice_is_a_source_cost() {
    let result = mtg_witness::compile_pinned(UNBRIDLED_GROWTH);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("Unbridled Growth must lower: {result:?}");
    };
    assert!(definition.activated.iter().any(|ability| {
        ability
            .cost
            .has_source_object_cost(mtg_contracts::ChosenCostAction::Sacrifice)
    }));
}

#[test]
fn sacrifice_alternatives_with_unresolved_source_exclusion_reject() {
    // Throne of Eldraine Release Notes, Elite Headhunter: the source can
    // pay the artifact branch when it becomes an artifact.
    // https://magic.wizards.com/en/news/feature/throne-eldraine-release-notes-2019-09-20
    assert!(matches!(
        mtg_witness::compile_pinned(ELITE_HEADHUNTER),
        mtg_compiler::CompileResult::Unsupported { path, reason }
            if path == "cost" && reason == "unresolved source exclusion across sacrifice alternatives"
    ));
}
