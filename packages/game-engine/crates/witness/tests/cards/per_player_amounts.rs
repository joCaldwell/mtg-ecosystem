//! Per-player amounts (CR 608.2c, 608.2h): "deals damage to each player
//! equal to the number of lands they control" and "each player loses 1 life
//! for each creature they control" read each player's own amount, every
//! amount before any of them changes the game, and deal or lose them as one
//! simultaneous event (CR 120.3, 120.4, 119.3). A player whose amount is 0
//! gets no event; a player who has left the game is skipped (CR 800.4a).
//! Four seats in seat 0's first precombat main phase, each with a library of
//! six Forests; every witness stays in that one turn. Every decision replays
//! in all trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::Definition;
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Acidic Soil deals damage to each player equal to the number of lands
/// they control."
const ACIDIC_SOIL: &str = r7!("4ccc1ac5-db90-4fc9-9795-7afaf7466c3e");
/// "Each player loses 1 life for each creature they control."
const STRONGHOLD_DISCIPLINE: &str = r7!("90e46d04-9d53-4a24-aff0-f8c61e1db97d");
/// "Price of Progress deals damage to each player equal to twice the number
/// of nonbasic lands that player controls."
const PRICE_OF_PROGRESS: &str = r7!("e9da499c-fa43-4e94-8395-5c030ff39502");
/// "{T}: Heartless Hidetsugu deals damage to each player equal to
/// half that player's life total, rounded down."
const HIDETSUGU: &str = r7!("b68e965a-96f4-447a-99be-35dbd27846e9");
/// "Target creature you control gets +2/+0 and gains lifelink until end of
/// turn. ..."
const BLESSED_DEFIANCE: &str = r7!("04e3d36f-5dec-422c-a371-15e135fdface");
/// "Treacherous Terrain deals damage to each opponent equal to the number
/// of lands that player controls."
const TREACHEROUS_TERRAIN: &str = r7!("eced76b8-b29a-4c89-b77a-cbae99f56cb7");
/// "Morph {3}{G}{G}"
const THELONITE_HERMIT: &str = r7!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
/// "Each player draws a card for each creature card in their graveyard."
const NATURES_RESURGENCE: &str = r7!("276f49ee-7cf3-4a4d-9b14-74aedcbef69f");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const SEATS: [PlayerId; 4] = [P0, P1, P2, P3];

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("per-player amount witness failed to lower: {result:?}");
    };
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    *definition
}

/// Seat 0's first precombat main phase with four seats at `life`; `cards`
/// are (name, seat, on the battlefield) in board-id order.
fn seated(life: [i64; 4], cards: &[(&str, u8, bool)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        ACIDIC_SOIL,
        STRONGHOLD_DISCIPLINE,
        PRICE_OF_PROGRESS,
        HIDETSUGU,
        BLESSED_DEFIANCE,
        THELONITE_HERMIT,
        TREACHEROUS_TERRAIN,
    ] {
        catalog.definitions.push(lowered(raw));
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "per-player-amounts")
        .step(TurnStep::PrecombatMain)
        .seats(4);
    for (seat, life) in SEATS.into_iter().zip(life) {
        board = board.life(seat, life.into());
    }
    for &(name, seat, battlefield) in cards {
        board = board.permanent_or_hand(name, seat, seat, !battlefield);
    }
    let mut g = Game::with_trace(board.libraries("Forest", 6).prepare(), TraceMode::Detailed);
    g.actual_journal = Some(Box::default());
    assert_turn(&mut g);
    g
}

/// Every witness stays in seat 0's first turn, in its precombat main phase.
fn assert_turn(g: &mut Game) {
    Driver::settle(g, u64::MAX);
    assert_eq!(g.state.rules.turn.number, 1);
    assert_eq!(g.state.rules.active, Some(P0));
    assert_eq!(g.state.rules.turn.step, TurnStep::PrecombatMain);
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_restorable(g);
    assert_recoverable(g.into());
}

fn life(g: &Game, seat: PlayerId) -> Quantity {
    g.state.rules.players[seat.0 as usize].life.clone()
}

fn lives(g: &Game) -> [Quantity; 4] {
    SEATS.map(|seat| life(g, seat))
}

fn quantities<const N: usize>(values: [i64; N]) -> [Quantity; N] {
    values.map(Quantity::from)
}

/// Pass priority until `seat` holds it on an empty stack.
fn priority_to(g: &mut Game, seat: PlayerId) {
    for _ in 0..8 {
        let r = Driver::request(g, u64::MAX);
        assert_eq!(r.reason, Reason::Priority);
        if r.player == seat && g.state.rules.stack.is_empty() {
            return;
        }
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
    }
    panic!("{seat:?} never held priority");
}

/// Pass priority until the stack is empty.
fn resolve(g: &mut Game) {
    for _ in 0..40 {
        let r = Driver::request(g, u64::MAX);
        let answer = match r.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => return,
            Reason::Priority => mtg_witness::temporary::pass(&r),
            ref reason => panic!("resolution request {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("stack did not resolve");
}

/// Cast board card `id` from hand at `targets` and pay with `lands`.
fn cast(g: &mut Game, id: u32, targets: &[TargetEntity], lands: &[u32]) {
    Driver::cast(g, CardId(id));
    if !targets.is_empty() {
        let r = Driver::request(g, u64::MAX);
        g.respond(r.player, r.id, r.entity_targets(targets.to_vec()))
            .unwrap();
    }
    Driver::pay(g, lands);
}

/// Each positive damage member in the actuals journal, in event order.
fn dealt(g: &mut Game) -> Vec<(DamageRecipient, Quantity)> {
    journal(g)
        .iter()
        .filter_map(|member| match member.facet(FacetKind::Damage) {
            Some(Facet::Damage { hit, .. }) => Some((hit.recipient, hit.amount.clone())),
            _ => None,
        })
        .collect()
}

fn journal(g: &mut Game) -> Vec<Actual> {
    let journal = g.actual_journal.replace(Box::default()).unwrap();
    journal.actuals
}

fn to_player(seat: PlayerId, amount: i64) -> (DamageRecipient, Quantity) {
    (DamageRecipient::Player { player: seat }, amount.into())
}

/// The damage events proposed in the trace: CR 120.3 one per damage step.
fn damage_events(g: &Game) -> usize {
    g.trace()
        .batches()
        .flat_map(|batch| &batch.occurrences)
        .filter(|row| matches!(row.proposed, ProposedEvent::Damage { .. }))
        .count()
}

/// CR 608.2c: each player's own lands, all read before any damage; seat 2
/// controls none and is dealt nothing. Seat 0's tapped lands still count.
#[test]
fn acidic_soil_deals_each_player_its_own_land_count() {
    let mut g = seated(
        [40; 4],
        &[
            ("Acidic Soil", 0, false),
            ("Mountain", 0, true),
            ("Mountain", 0, true),
            ("Mountain", 0, true),
            ("Command Tower", 0, true),
            ("Forest", 1, true),
            ("Forest", 1, true),
            ("Grizzly Bears", 2, true),
            ("Swamp", 3, true),
        ],
    );
    cast(&mut g, 0, &[], &[1, 2, 3]);
    // A restore between cast and resolution.
    checked(&g);
    resolve(&mut g);
    assert_eq!(
        dealt(&mut g),
        [to_player(P0, 4), to_player(P1, 2), to_player(P3, 1)]
    );
    assert_eq!(lives(&g), quantities([36, 38, 40, 39]));
    assert_eq!(damage_events(&g), 1);
    assert_turn(&mut g);
    checked(&g);
}

/// CR 608.2c, 102.2: each opponent is dealt its own land count; seat 0's
/// eight lands deal nothing, since it is not an opponent.
#[test]
fn treacherous_terrain_deals_each_opponent_its_own_land_count() {
    let mut g = seated(
        [40; 4],
        &[
            ("Treacherous Terrain", 0, false),
            ("Mountain", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 1, true),
            ("Command Tower", 2, true),
            ("Swamp", 2, true),
            ("Swamp", 2, true),
        ],
    );
    cast(&mut g, 0, &[], &[1, 2, 3, 4, 5, 6, 7, 8]);
    resolve(&mut g);
    assert_eq!(dealt(&mut g), [to_player(P1, 1), to_player(P2, 3)]);
    assert_eq!(lives(&g), quantities([40, 39, 37, 40]));
    assert_eq!(damage_events(&g), 1);
    assert_turn(&mut g);
    checked(&g);
}

/// CR 608.2c, 119.3: each player loses life for the creatures it controls,
/// as one simultaneous loss; seat 2 controls none and loses nothing.
#[test]
fn stronghold_discipline_takes_each_players_own_creature_count() {
    let mut g = seated(
        [40; 4],
        &[
            ("Stronghold Discipline", 0, false),
            ("Swamp", 0, true),
            ("Swamp", 0, true),
            ("Swamp", 0, true),
            ("Swamp", 0, true),
            ("Grizzly Bears", 0, true),
            ("Grizzly Bears", 1, true),
            ("Grizzly Bears", 1, true),
            ("Sol Ring", 2, true),
            ("Grizzly Bears", 3, true),
            ("Grizzly Bears", 3, true),
            ("Grizzly Bears", 3, true),
        ],
    );
    cast(&mut g, 0, &[], &[1, 2, 3, 4]);
    checked(&g);
    resolve(&mut g);
    assert_eq!(lives(&g), quantities([39, 38, 40, 37]));
    let losses: Vec<_> = journal(&mut g)
        .into_iter()
        .filter_map(|member| match member.facet(FacetKind::Life) {
            Some(Facet::Life(change)) => Some((change.player, member.group)),
            _ => None,
        })
        .collect();
    assert_eq!(
        losses.iter().map(|(seat, _)| *seat).collect::<Vec<_>>(),
        [P0, P1, P3]
    );
    assert!(losses[0].1.is_some() && losses.iter().all(|(_, group)| *group == losses[0].1));
    assert_turn(&mut g);
    checked(&g);
}

/// CR 608.2c, 708.2a, 800.4a: twice the nonbasic lands a player controls. Seat 0 controls only basics and its face-down Thelonite Hermit
/// (a nameless, typeless-but-creature 2/2), so it is dealt nothing; seat 3
/// concedes with the spell on the stack and is skipped.
#[test]
fn price_of_progress_counts_nonbasics_and_skips_a_departed_player() {
    let mut g = seated(
        [40; 4],
        &[
            ("Price of Progress", 0, false),
            ("Thelonite Hermit", 0, false),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Mountain", 0, true),
            ("Mountain", 0, true),
            ("Command Tower", 1, true),
            ("Command Tower", 2, true),
            ("Exotic Orchard", 2, true),
            ("Exotic Orchard", 3, true),
        ],
    );
    let hermit = Driver::object(&g, 1);
    Driver::action(&mut g, Action::CastFaceDown { card: hermit });
    Driver::pay(&mut g, &[2, 3, 4]);
    resolve(&mut g);
    assert!(g.current(Driver::object(&g, 1)).unwrap().face_down);
    journal(&mut g);

    cast(&mut g, 0, &[], &[5, 6]);
    g.concede(P3).unwrap();
    checked(&g);
    resolve(&mut g);
    assert!(!g.is_live(P3));
    assert_eq!(dealt(&mut g), [to_player(P1, 2), to_player(P2, 4)]);
    assert_eq!(lives(&g)[..3], quantities([40, 38, 36]));
    assert_eq!(damage_events(&g), 1);
    assert_turn(&mut g);
    checked(&g);
}

/// CR 608.2c, 120.3f, 702.15b: half of each player's own life total,
/// rounded down, all read before any damage, as one damage event; seat 2's
/// Hidetsugu has lifelink from Blessed Defiance, so seat 2 gains the damage
/// actually dealt in that event. Seat 0 is active, so seat 2 is dealt its
/// damage after seats 0 and 1.
fn hidetsugu(life: [i64; 4], damage: [i64; 4]) {
    let mut g = seated(
        life,
        &[
            ("Heartless Hidetsugu", 2, true),
            ("Blessed Defiance", 2, false),
            ("Plains", 2, true),
        ],
    );
    let hidetsugu = Driver::object(&g, 0);
    priority_to(&mut g, P2);
    cast(
        &mut g,
        1,
        &[TargetEntity::Object { object: hidetsugu }],
        &[2],
    );
    resolve(&mut g);
    journal(&mut g);
    priority_to(&mut g, P2);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: hidetsugu,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    checked(&g);
    resolve(&mut g);

    let total: i64 = damage.iter().sum();
    let expected: Vec<_> = SEATS
        .into_iter()
        .zip(damage)
        .filter(|(_, amount)| *amount > 0)
        .map(|(seat, amount)| to_player(seat, amount))
        .collect();
    let actuals = journal(&mut g);
    let hits: Vec<_> = actuals
        .iter()
        .filter_map(|member| match member.facet(FacetKind::Damage) {
            Some(Facet::Damage { hit, .. }) => {
                Some(((hit.recipient, hit.amount.clone()), member.group.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        hits.iter().map(|(hit, _)| hit.clone()).collect::<Vec<_>>(),
        expected
    );
    let group = hits[0].1.clone();
    assert!(group.is_some() && hits.iter().all(|(_, each)| *each == group));
    // CR 120.3f: the lifelink gain is part of that damage event and equals
    // the damage actually dealt.
    let gains: Vec<_> = actuals
        .iter()
        .filter_map(|member| match member.facet(FacetKind::Life) {
            Some(Facet::Life(change)) if change.source == Some(hidetsugu) => {
                let mut gain = change.current.clone();
                gain.subtract(&change.previous);
                Some((member.group.clone(), change.player, gain))
            }
            _ => None,
        })
        .collect();
    assert_eq!(gains, [(group, P2, Quantity::from(total))]);
    let mut after = life;
    for (life, damage) in after.iter_mut().zip(damage) {
        *life -= damage;
    }
    after[2] += total;
    assert_eq!(lives(&g), quantities(after));
    assert_eq!(damage_events(&g), 1);
    assert_turn(&mut g);
    checked(&g);
}

#[test]
fn heartless_hidetsugu_halves_each_life_total_with_lifelink() {
    hidetsugu([40, 18, 31, 7], [20, 9, 15, 3]);
}

/// Seat 3 at 1 life is dealt 0 (half of 1, rounded down): no event for it.
#[test]
fn heartless_hidetsugu_deals_nothing_to_a_player_at_one_life() {
    hidetsugu([40, 18, 31, 1], [20, 9, 15, 0]);
}

/// Nature's Resurgence's per-player draw stays refused until draws read
/// per-player amounts.
#[test]
fn per_player_draw_amounts_stay_refused() {
    let result = mtg_witness::compile_pinned(NATURES_RESURGENCE);
    assert!(
        matches!(
            &result,
            mtg_compiler::CompileResult::Unsupported { reason, .. }
                if reason == "operand:ref:member_out_of_scope"
        ),
        "{result:?}"
    );
}

/// The saved stage of the resolving damage step.
fn damage_stage(json: &mut serde_json::Value) -> &mut serde_json::Value {
    json["state"]["frames"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .filter_map(|frame| frame.get_mut("task")?.get_mut("stage"))
        .find(|stage| stage["progress"] == "damage")
        .expect("a suspended damage step")
}

/// Drive the resolving spell to its damage transaction's pre-commit
/// boundary.
fn to_damage_boundary(g: &mut Game) {
    for _ in 0..g.live_players().len() {
        Driver::pass(g);
    }
    for _ in 0..64 {
        if g.pending_damage().is_ok() {
            return;
        }
        assert_eq!(
            g.advance(Budget::new(1)),
            Advance::Suspended {
                required_minimum: 1
            }
        );
    }
    panic!("no damage boundary");
}

/// CR 608.2c, 800.4a: a damage step whose amounts read the member saves the
/// members it read them for, and its amounts hit-major. A restore checks
/// the rows against those saved members: reordered, missing or extra
/// members and a changed amount are refused. Seat 3 concedes inside the
/// transaction; its saved member still restores, and it is dealt nothing.
#[test]
fn a_suspended_member_damage_step_restores_against_its_saved_members() {
    let mut g = seated(
        [40; 4],
        &[
            ("Acidic Soil", 0, false),
            ("Mountain", 0, true),
            ("Mountain", 0, true),
            ("Mountain", 0, true),
            ("Command Tower", 0, true),
            ("Forest", 1, true),
            ("Forest", 1, true),
            ("Grizzly Bears", 2, true),
            ("Swamp", 3, true),
        ],
    );
    cast(&mut g, 0, &[], &[1, 2, 3]);
    to_damage_boundary(&mut g);
    let mut saved: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let stage = damage_stage(&mut saved).clone();
    assert_eq!(stage["members"], serde_json::json!([0, 1, 2, 3]));
    // One row per (hit, member); seat 2's zero row deals nothing.
    assert_eq!(stage["amounts"], serde_json::json!(["4", "2", "0", "1"]));
    let hits: Vec<_> = stage["recipients"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["recipient"]["player"].clone(), row["hits"].clone()))
        .collect();
    assert_eq!(
        hits,
        [(0, [0]), (1, [1]), (3, [3])].map(|(p, h)| (p.into(), serde_json::json!(h)))
    );
    for lie in ["reordered", "missing", "extra", "amount"] {
        let mut json = saved.clone();
        let stage = damage_stage(&mut json);
        match lie {
            "reordered" => stage["members"] = serde_json::json!([1, 0, 2, 3]),
            "missing" => {
                stage.as_object_mut().unwrap().remove("members");
            }
            "extra" => stage["members"] = serde_json::json!([0, 1, 2]),
            "amount" => stage["amounts"][1] = "3".into(),
            _ => unreachable!(),
        }
        let forged: Snapshot = serde_json::from_value(json).unwrap();
        let mut branch = g.fork();
        branch.state = forged.state;
        assert!(branch.validate_state().is_err(), "{lie}");
    }
    g.concede(P3).unwrap();
    let restored: Snapshot = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    g.state = restored.state;
    checked(&g);
    resolve(&mut g);
    assert_eq!(dealt(&mut g), [to_player(P0, 4), to_player(P1, 2)]);
    assert_eq!(lives(&g)[..3], quantities([36, 38, 40]));
    assert_turn(&mut g);
    checked(&g);
}

/// The first player `ForEach` in a definition's JSON.
fn member_loop(json: &mut serde_json::Value) -> Option<&mut serde_json::Value> {
    if json.get("for_each").is_some() {
        return json.get_mut("for_each");
    }
    match json {
        serde_json::Value::Object(map) => map.values_mut().find_map(member_loop),
        serde_json::Value::Array(items) => items.iter_mut().find_map(member_loop),
        _ => None,
    }
}

/// CR 608.2c, 400.2, 402.3: synthetic edits of Acidic Soil's checked KIR.
/// A member amount may read only the member: not a count of a hidden zone
/// by characteristics (only a hand's size is public), not "you" beside the
/// member, not a step result; and once a hit reads the member, every hit
/// goes only to the member or what it controls. The member's hand size
/// stays accepted.
#[test]
fn member_amounts_outside_the_member_predicate_are_refused() {
    let base = serde_json::to_value(lowered(ACIDIC_SOIL)).unwrap();
    let member = serde_json::json!({"player": "is", "who": {"ref": "bound_var", "id": 0}});
    let you = serde_json::json!({"player": "is", "who": {"ref": "controller", "role": "ability_controller"}});
    let hand = |filter: serde_json::Value| {
        serde_json::json!({"amount": "count", "set": {"set": "matching",
            "zone": {"zone": "hand", "of": member}, "filter": filter}})
    };
    let lands = member_loop(&mut base.clone()).unwrap()["body"]["do"]["hits"][0]["amount"].clone();
    let edited = |amount: Option<serde_json::Value>,
                  to: Option<serde_json::Value>,
                  fixed_to_you: bool| {
        let mut json = base.clone();
        let each = member_loop(&mut json).unwrap();
        assert_eq!(each["var"], 0);
        let hits = &mut each["body"]["do"]["hits"];
        if let Some(amount) = amount {
            hits[0]["amount"] = amount;
        }
        if let Some(to) = to {
            hits[0]["to"] = serde_json::json!([to]);
        }
        if fixed_to_you {
            let hit = serde_json::json!({"to": [{"to": "ref", "who": you["who"]}],
                "amount": {"amount": "fixed", "value": "2"}});
            hits.as_array_mut().unwrap().push(hit);
        }
        let body: mtg_contracts::kir::Node = serde_json::from_value(each["body"].clone()).unwrap();
        let definition: Definition = serde_json::from_value(json).unwrap();
        (
            mtg_contracts::kir::distributes_player_actions(0, &body),
            definition_tiers(&definition).is_ok(),
        )
    };
    assert_eq!(edited(None, None, false), (true, true));
    assert_eq!(
        edited(Some(hand(serde_json::json!([]))), None, false),
        (true, true)
    );
    // A fixed hit to "you" beside a member amount would be dealt once per
    // member.
    assert_eq!(edited(None, None, true), (false, false));
    for (case, amount, to) in [
        (
            "hidden characteristics",
            Some(hand(
                serde_json::json!([{"atom": "type", "kind": "creature"}]),
            )),
            None,
        ),
        (
            "you beside the member",
            Some(serde_json::json!({"amount": "sum",
                "terms": [lands.clone(), {"amount": "life_of", "player": you}]})),
            None,
        ),
        (
            "step result",
            Some(serde_json::json!({"amount": "var",
                "of": {"ref": "step_result", "step": 0, "role": "amount"}})),
            None,
        ),
        (
            "another recipient",
            None,
            Some(serde_json::json!({"to": "ref",
                "who": {"ref": "controller", "role": "ability_controller"}})),
        ),
    ] {
        assert_eq!(edited(amount, to, false), (false, false), "{case}");
    }
}

/// "When Goblin Chainwhirler enters, it deals 1 damage to each opponent and
/// each creature and planeswalker they control."
const CHAINWHIRLER: &str = r7!("0342b085-be20-475a-bc38-59b9cb6012e8");
/// A save taken at 2542999ec (before member rows) inside Chainwhirler's
/// damage transaction, on the board of [`chainwhirler_at_damage`]: run that
/// function at 2542999ec and write `Game::snapshot` at its boundary.
const OLD_CHAINWHIRLER_SAVE: &str =
    include_str!("../../../../tests/fixtures/saves/chainwhirler-damage-2542999ec.json");

/// Seat 0 casts Goblin Chainwhirler with four seats, a Grizzly Bears for
/// seats 1 and 3 and one Forest in each library, and its enters trigger
/// reaches its damage transaction's pre-commit boundary.
fn chainwhirler_at_damage() -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(lowered(CHAINWHIRLER));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let prepared = Board::new(catalog, "per-player")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([37; 32])
        .seats(4)
        .permanent_or_hand("Goblin Chainwhirler", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 3, 3, false)
        .libraries("Forest", 1)
        .prepare();
    let mut g = Game::new(prepared);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    for _ in 0..10_000 {
        if g.pending_damage().is_ok() {
            return g;
        }
        match g.advance(Budget::new(1)) {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(r) => {
                assert_eq!(r.reason, Reason::Priority);
                g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
                    .unwrap();
            }
            other => panic!("{other:?}"),
        }
    }
    panic!("no damage boundary");
}

/// A damage step with no member amounts keeps its one-row-per-hit save: a
/// save written before member rows existed is this build's state exactly,
/// restores, and deals its damage.
#[test]
fn an_old_damage_save_restores_unchanged() {
    let old: Snapshot = serde_json::from_str(OLD_CHAINWHIRLER_SAVE).unwrap();
    assert!(!OLD_CHAINWHIRLER_SAVE.contains(r#""members""#));
    let mut g = chainwhirler_at_damage();
    let current: Snapshot = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    assert_eq!(current.state, old.state);
    g.state = old.state;
    g.validate_state().unwrap();
    assert_restorable(&g);
    Driver::settle(&mut g, u64::MAX);
    for seat in [P1, P2, P3] {
        assert_eq!(life(&g, seat), 39.into());
    }
    for bears in [4, 5] {
        assert_eq!(
            g.current(Driver::object(&g, bears)).unwrap().marked_damage,
            1.into()
        );
    }
}
