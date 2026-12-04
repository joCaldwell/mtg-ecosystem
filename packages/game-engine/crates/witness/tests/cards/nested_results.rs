//! Durable results nested under non-iterating control (CR 608.2c, 611.2,
//! 111.1): a token or continuous effect made by a step inside `Optional`,
//! `If` or `IfPays` records the node address it came from. Restore reads the
//! result at exactly that address; a forged address is refused. Every board
//! comes from frozen current-cut source and is checked for a snapshot round
//! trip and journal replay at each decision and after resolution.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const BRAWL_BASH_OGRE: &str = record!("0156bfbc-26bc-4699-a7ff-437f7c043716");
const TURNTIMBER_RANGER: &str = record!("391fdf1e-e489-410e-9f33-b674fd98d0fc");
const GOBLINSLIDE: &str = record!("4885354f-0b77-47b6-b8f7-00753804436f");
const FRENZIED_GOBLIN: &str = record!("6ac470a1-c2be-4971-a5ca-10bb189ebe4d");
const ZHENTARIM_BANDIT: &str = record!("86a7f685-05d0-4167-b5bb-8f6943c23087");
const TOOLCRAFT_EXEMPLAR: &str = record!("c51b0667-a24e-44c0-bc95-bf61b393f3cf");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen nested-result witness failed: {result:?}");
    };
    *definition
}

fn board(raw: &str, step: TurnStep) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(lowered(raw));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "cap10-nested-results-witness")
        .step(step)
        .seats(2)
}

/// Libraries come after the numbered cards, so card ids follow the board.
fn game(b: Board) -> Game {
    Game::with_trace(
        b.libraries("Island", 6).seed([11; 32]).prepare(),
        TraceMode::Detailed,
    )
}

fn accept(d: &Decision<Rules>) -> Answer {
    d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap()
}

fn decline(d: &Decision<Rules>) -> Answer {
    d.pick_one(&Candidate::Flag {
        flag: Flag::Decline,
    })
    .unwrap()
}

/// Pass priority, attack seat 1 with `attackers` and declare no blocks until
/// `stop` accepts a decision, which is returned unanswered.
fn until(
    g: &mut Game,
    attackers: &[ObjectId],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    for _ in 0..64 {
        let d = Driver::request(g, u64::MAX);
        if stop(g, &d) {
            return d;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(attackers.iter().map(|&a| (a, P1)).collect()),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never stopped");
}

fn optional(g: &mut Game, attackers: &[ObjectId]) -> Decision<Rules> {
    let d = until(g, attackers, |_, d| d.reason == Reason::OptionalEffect);
    assert_eq!(d.player, P0);
    assert_recoverable((&*g).into());
    d
}

/// Resolve until seat 0 holds priority on an empty stack.
fn resolved(g: &mut Game, attackers: &[ObjectId]) {
    until(g, attackers, |g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty()
    });
    assert_restorable(g);
    assert_recoverable((&*g).into());
}

/// The battlefield tokens seat 0 controls named `name`.
fn tokens(g: &Game, name: &str) -> Vec<ObjectId> {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == P0
                && g.state.rules.tokens.contains_key(&o.id.card)
                && g.copiable_definition(o.id).is_ok_and(|d| d.name == name)
        })
        .map(|o| o.id)
        .collect()
}

fn snapshot(g: &Game) -> serde_json::Value {
    mtg_contracts::strict_read(&g.snapshot().unwrap()).unwrap()
}

/// Every durable origin in the snapshot state (a token's `origin` or an
/// effect's `origin`): its JSON pointer and recorded node address.
fn origins(g: &Game) -> Vec<(String, Vec<u64>)> {
    fn walk(value: &serde_json::Value, at: String, out: &mut Vec<(String, Vec<u64>)>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, child) in map {
                    let here = format!("{at}/{}", key.replace('~', "~0").replace('/', "~1"));
                    if key == "origin" && child.get("stack_id").is_some() {
                        let path = child
                            .get("path")
                            .and_then(|p| p.as_array())
                            .map(|p| p.iter().map(|i| i.as_u64().unwrap()).collect())
                            .unwrap_or_default();
                        out.push((here.clone(), path));
                    }
                    walk(child, here, out);
                }
            }
            serde_json::Value::Array(items) => {
                for (index, child) in items.iter().enumerate() {
                    walk(child, format!("{at}/{index}"), out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(&snapshot(g)["state"], "/state".into(), &mut out);
    out
}

/// The one origin recorded at a nonempty address.
fn nested_origin(g: &Game) -> (String, Vec<u64>) {
    let nested: Vec<_> = origins(g)
        .into_iter()
        .filter(|(_, path)| !path.is_empty())
        .collect();
    assert_eq!(nested.len(), 1, "{nested:?}");
    nested.into_iter().next().unwrap()
}

/// Whether the snapshot restores with the origin at `pointer` moved to
/// `path`.
fn restores_at(g: &Game, pointer: &str, path: &[u64]) -> bool {
    let mut forged = snapshot(g);
    let origin = forged
        .pointer_mut(pointer)
        .unwrap()
        .as_object_mut()
        .unwrap();
    if path.is_empty() {
        origin.remove("path");
    } else {
        origin.insert("path".into(), serde_json::json!(path));
    }
    let mut forged: mtg_core::Snapshot =
        mtg_contracts::strict_read(&serde_json::to_string(&forged).unwrap()).unwrap();
    forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
    Game::restore(
        g.prepared.as_ref().clone(),
        &serde_json::to_string(&forged).unwrap(),
    )
    .is_ok()
}

/// The live result restores at its own address and nowhere else.
fn refuses_forged(g: &Game, real: &[u64], forged: &[&[u64]]) {
    let (pointer, path) = nested_origin(g);
    assert_eq!(path, real);
    assert!(restores_at(g, &pointer, real));
    for path in forged {
        assert!(!restores_at(g, &pointer, path), "{path:?} restored");
    }
}

fn power(g: &Game, object: ObjectId) -> Quantity {
    g.characteristics(object).unwrap().power.unwrap()
}

/// Turntimber Ranger: "Whenever this creature or another Ally you control
/// enters, you may create a 2/2 green Wolf creature token. If you do, put a
/// +1/+1 counter on this creature." Cards: 0 the Ranger in hand, 1-5
/// Forests. The Wolf comes from `Seq[0] / Optional`, the counter from the
/// following `If` (CR 608.2c).
fn turntimber(answer: fn(&Decision<Rules>) -> Answer) -> Game {
    let mut b = board(TURNTIMBER_RANGER, TurnStep::PrecombatMain).permanent_or_hand(
        "Turntimber Ranger",
        0,
        0,
        true,
    );
    for _ in 0..5 {
        b = b.permanent_or_hand("Forest", 0, 0, false);
    }
    let mut g = game(b);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    let d = optional(&mut g, &[]);
    g.respond(d.player, d.id, answer(&d)).unwrap();
    resolved(&mut g, &[]);
    g
}

/// Accepting creates the Wolf, then puts the counter on the Ranger.
#[test]
fn turntimber_ranger_creates_the_wolf_then_the_counter() {
    let g = turntimber(accept);
    let ranger = Driver::object(&g, 0);
    assert_eq!(tokens(&g, "Wolf Token").len(), 1);
    assert_eq!(g.current(ranger).unwrap().plus_one_counters, 1.into());
    let position = |wanted: fn(&ProposedEvent) -> bool| {
        g.trace()
            .batches()
            .position(|batch| batch.occurrences.iter().any(|row| wanted(&row.proposed)))
            .unwrap()
    };
    let created = position(|e| matches!(e, ProposedEvent::CreateTokens { .. }));
    let countered = position(|e| matches!(e, ProposedEvent::PutCounters { .. }));
    assert!(created < countered);
}

/// Declining makes neither the Wolf nor the counter.
#[test]
fn turntimber_ranger_declined_makes_nothing() {
    let g = turntimber(decline);
    assert!(tokens(&g, "Wolf Token").is_empty());
    assert!(g.state.rules.tokens.is_empty());
    let ranger = Driver::object(&g, 0);
    assert_eq!(g.current(ranger).unwrap().plus_one_counters, 0.into());
}

/// The live Wolf restores at `[0, 0]` only: not at the `Seq` root, the
/// `Optional` itself, the counter leaf `[1, 0]`, or past the end.
#[test]
fn turntimber_ranger_wolf_restores_only_at_its_address() {
    let g = turntimber(accept);
    refuses_forged(&g, &[0, 0], &[&[], &[0], &[1, 0], &[0, 1], &[2, 0]]);
}

/// Goblinslide: "Whenever you cast a noncreature spell, you may pay {1}. If
/// you do, create a 1/1 red Goblin creature token with haste." Cards: 0
/// Goblinslide, 1 Sol Ring in hand, 2-3 Mountains.
#[test]
fn goblinslide_pays_mana_for_a_nested_goblin() {
    let mut g = game(
        board(GOBLINSLIDE, TurnStep::PrecombatMain)
            .permanent_or_hand("Goblinslide", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false),
    );
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2]);
    let d = optional(&mut g, &[]);
    g.respond(d.player, d.id, accept(&d)).unwrap();
    Driver::pay(&mut g, &[3]);
    resolved(&mut g, &[]);
    assert_eq!(tokens(&g, "Goblin Token").len(), 1);
    refuses_forged(&g, &[0], &[&[], &[1]]);
}

/// Zhentarim Bandit: "Whenever this creature attacks, you may pay 1 life. If
/// you do, create a Treasure token." A noncreature result under `IfPays`.
fn bandit(answer: fn(&Decision<Rules>) -> Answer) -> Game {
    let mut g = game(
        board(ZHENTARIM_BANDIT, TurnStep::BeginningCombat).permanent_or_hand(
            "Zhentarim Bandit",
            0,
            0,
            false,
        ),
    );
    let bandit = Driver::object(&g, 0);
    let d = optional(&mut g, &[bandit]);
    g.respond(d.player, d.id, answer(&d)).unwrap();
    resolved(&mut g, &[bandit]);
    g
}

#[test]
fn zhentarim_bandit_pays_life_for_a_nested_treasure() {
    let before = bandit(decline);
    assert!(before.state.rules.tokens.is_empty());
    let g = bandit(accept);
    assert_eq!(
        g.state.rules.players[0].life,
        plus(&before.state.rules.players[0].life, -1)
    );
    let treasure = tokens(&g, "Treasure Token");
    assert_eq!(treasure.len(), 1);
    assert_eq!(
        g.characteristics(treasure[0]).unwrap().kind,
        CardKind::Artifact
    );
    refuses_forged(&g, &[0], &[&[], &[1], &[0, 0]]);
}

/// Brawl-Bash Ogre: "Whenever this creature attacks, you may sacrifice
/// another creature. If you do, this creature gets +2/+2 until end of turn."
/// Cards: 0 the Ogre, 1 Grizzly Bears.
fn ogre(sacrifice: bool) -> Game {
    let mut g = game(
        board(BRAWL_BASH_OGRE, TurnStep::BeginningCombat)
            .permanent_or_hand("Brawl-Bash Ogre", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false),
    );
    let ogre = Driver::object(&g, 0);
    let bears = Driver::object(&g, 1);
    let d = optional(&mut g, &[ogre]);
    let answer = if sacrifice {
        d.pick_object(bears)
    } else {
        decline(&d)
    };
    g.respond(d.player, d.id, answer).unwrap();
    until(&mut g, &[ogre], |g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty()
    });
    assert_recoverable((&g).into());
    g
}

/// The pump is live through combat and restores only at its address.
#[test]
fn brawl_bash_ogre_sacrifice_pumps_it_until_end_of_turn() {
    let unpaid = ogre(false);
    let ogre_id = Driver::object(&unpaid, 0);
    let base = power(&unpaid, ogre_id);
    assert_eq!(
        unpaid.zone(Driver::object(&unpaid, 1)),
        Some(Zone::Battlefield)
    );
    let g = ogre(true);
    assert_eq!(
        g.zone(Driver::object(&g, 1)),
        Some(Zone::Graveyard { owner: P0 })
    );
    assert_eq!(power(&g, Driver::object(&g, 0)), plus(&base, 2));
    refuses_forged(&g, &[0], &[&[], &[1], &[0, 0]]);
}

/// Frenzied Goblin: "Whenever this creature attacks, you may pay {R}. If you
/// do, target creature can't block this turn." Cards: 0 the Goblin, 1 a
/// Mountain, 2 seat 1's Grizzly Bears.
#[test]
fn frenzied_goblin_pays_so_its_target_cannot_block() {
    let mut g = game(
        board(FRENZIED_GOBLIN, TurnStep::BeginningCombat)
            .permanent_or_hand("Frenzied Goblin", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false),
    );
    let goblin = Driver::object(&g, 0);
    let bears = Driver::object(&g, 2);
    let d = until(&mut g, &[goblin], |_, d| {
        matches!(d.reason, Reason::Targets { .. })
    });
    g.respond(d.player, d.id, d.targets(vec![bears])).unwrap();
    let d = optional(&mut g, &[goblin]);
    g.respond(d.player, d.id, accept(&d)).unwrap();
    Driver::pay(&mut g, &[1]);
    let d = until(&mut g, &[goblin], |_, d| d.reason == Reason::Blockers);
    assert_recoverable((&g).into());
    refuses_forged(&g, &[0], &[&[], &[1], &[0, 0]]);
    assert!(
        g.respond(d.player, d.id, d.block(vec![(bears, goblin)]))
            .is_err()
    );
    g.respond(d.player, d.id, d.block(vec![])).unwrap();
    resolved(&mut g, &[goblin]);
}

/// Toolcraft Exemplar: "At the beginning of combat on your turn, if you
/// control an artifact, this creature gets +2/+1 until end of turn. If you
/// control three or more artifacts, it also gains first strike until end of
/// turn." Cards: 0 the Exemplar, then `artifacts` Sol Rings. The first
/// strike effect is instruction 1's `If` body, at `[0]`.
fn exemplar(artifacts: usize) -> Game {
    let mut b = board(TOOLCRAFT_EXEMPLAR, TurnStep::PrecombatMain).permanent_or_hand(
        "Toolcraft Exemplar",
        0,
        0,
        false,
    );
    for _ in 0..artifacts {
        b = b.permanent_or_hand("Sol Ring", 0, 0, false);
    }
    let mut g = game(b);
    until(&mut g, &[], |g, d| {
        d.reason == Reason::Priority
            && g.state.rules.turn.step == TurnStep::BeginningCombat
            && !g.state.rules.stack.is_empty()
    });
    assert_recoverable((&g).into());
    until(&mut g, &[], |g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty()
    });
    assert_restorable(&g);
    assert_recoverable((&g).into());
    g
}

fn first_strike(g: &Game) -> bool {
    g.current_keywords(Driver::object(g, 0))
        .contains(&mtg_contracts::KeywordAbility::FirstStrike)
}

#[test]
fn toolcraft_exemplar_gains_first_strike_only_with_three_artifacts() {
    let one = exemplar(1);
    let base = one.copiable_definition(Driver::object(&one, 0)).unwrap();
    let printed: Quantity = base.characteristics.power.clone().unwrap();
    assert_eq!(power(&one, Driver::object(&one, 0)), plus(&printed, 2));
    assert!(!first_strike(&one));
    assert!(origins(&one).iter().all(|(_, path)| path.is_empty()));
    let three = exemplar(3);
    assert_eq!(power(&three, Driver::object(&three, 0)), plus(&printed, 2));
    assert!(first_strike(&three));
    refuses_forged(&three, &[0], &[&[], &[1], &[0, 0]]);
}

fn plus(base: &Quantity, delta: i64) -> Quantity {
    let mut sum = base.clone();
    sum.add(&Quantity::from(delta));
    sum
}
