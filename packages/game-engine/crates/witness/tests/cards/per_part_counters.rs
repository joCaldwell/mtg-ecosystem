//! CR 122.6, 608.2c: one instruction putting counters in several parts
//! ("two +1/+1 counters and a reach counter on target creature", "a +1/+1
//! counter on target creature and a +1/+1 counter on up to one target
//! Merfolk") is one simultaneous placement. Each holder gets one event
//! carrying every kind it receives, and a holder two parts name with one
//! kind gets their sum as one change, so a "whenever counters are put"
//! observer sees one placement per holder and kind (CR 603.2c).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{
    self, Context, CounterKind, CounterPart, EventPattern, PlayerExpr, Pred, SetExpr, Tiers, Verb,
    definition_tiers,
};
use mtg_core::HistoryFact;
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

/// "Put a +1/+1 counter on target creature and a +1/+1 counter on up to
/// one target Merfolk."
const RIVER_HERALDS_BOON: &str = record!("682eb224-cab4-4829-810b-72e63a9ceb5d");
/// "Renew — {4}{G}, Exile this card from your graveyard: Put two +1/+1
/// counters and a reach counter on target creature. Activate only as a
/// sorcery."
const SAGU_PUMMELER: &str = record!("00f1d167-c143-471d-bd52-da2a65d087c4");
/// A Merfolk creature: "When this creature enters, look at target player's
/// hand."
const MERFOLK_OBSERVER: &str = record!("0b5d49ce-7e02-4de6-8a65-bfc88ac0cf72");
/// "Whenever you put one or more -1/-1 counters on a creature, create that
/// many 1/1 black Insect creature tokens." Its trigger is re-aimed at the
/// kinds a test watches.
const NEST_OF_SCARABS: &str = record!("1f21cf59-6390-44b4-ab2e-ef290dfd8c85");
/// An enchantment: "Landfall — Whenever a land you control enters, put a
/// +1/+1 counter on target creature you control and a plan counter on this
/// enchantment."
const CLAIM_THE_KINGDOM: &str = record!("3cd15225-e9b6-4998-b545-76536c72e948");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen per-part counter witness failed: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

/// The definition's one counter verb, as its parts.
fn counter_parts(definition: &Definition) -> Vec<CounterPart> {
    fn find(value: &serde_json::Value, out: &mut Vec<Verb>) {
        match value {
            serde_json::Value::Object(map) => {
                if map.get("verb").and_then(|v| v.as_str()) == Some("put_counters") {
                    out.push(serde_json::from_value(value.clone()).unwrap());
                }
                map.values().for_each(|v| find(v, out));
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| find(v, out)),
            _ => {}
        }
    }
    let mut found = vec![];
    find(&serde_json::to_value(definition).unwrap(), &mut found);
    let [Verb::PutCounters { parts }] = <[Verb; 1]>::try_from(found).expect("one counter verb")
    else {
        unreachable!()
    };
    parts
}

/// Seat 0's first main phase with Sol Ring carrying one "whenever you put
/// one or more counters of this kind on a permanent, create that many
/// tokens" trigger per watched kind. `cards` are (name, zone) for seat 0
/// in board-id order after Sol Ring (board id 0).
fn watched(kinds: &[CounterKind], cards: &[(&str, Zone)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        RIVER_HERALDS_BOON,
        SAGU_PUMMELER,
        MERFOLK_OBSERVER,
        CLAIM_THE_KINGDOM,
    ] {
        let definition = lowered(raw);
        if catalog
            .definition_by_oracle_id(&definition.oracle_id)
            .is_none()
        {
            catalog.definitions.push(definition);
        }
    }
    let nest = lowered(NEST_OF_SCARABS);
    let watch = catalog
        .definitions
        .iter_mut()
        .find(|definition| definition.name == "Sol Ring")
        .unwrap();
    for kind in kinds {
        let mut trigger = nest.triggered[0].clone();
        trigger.condition = TriggerCondition::on(EventPattern::CountersPlaced {
            object: Pred::default(),
            counter: kind.clone(),
            placer: Some(PlayerExpr::you(Context::Triggered)),
            per_counter: false,
        });
        watch.triggered.push(trigger);
    }
    watch.source_labels = None;
    watch.capabilities = watch.requirements();
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "per-part-counters")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Sol Ring", 0, 0, false);
    for &(name, zone) in cards {
        board = board.card(name, 0, 0, zone);
    }
    let mut g = Game::with_trace(board.libraries("Forest", 6).prepare(), TraceMode::Detailed);
    g.actual_journal = Some(Box::default());
    g
}

fn reach() -> CounterKind {
    CounterKind::Keyword {
        keyword: mtg_contracts::KeywordAbility::Reach,
    }
}

fn bf() -> Zone {
    Zone::Battlefield
}

fn target(g: &Game, id: u32) -> TargetEntity {
    TargetEntity::Object {
        object: Driver::object(g, id),
    }
}

/// Pass priority until the pending "counters were put" triggers are
/// waiting, then check they survive restore and journal recovery.
fn pending_watchers(g: &mut Game, count: usize) {
    for _ in 0..64 {
        if g.state.rules.pending_triggers.len() == count {
            assert_recoverable_pending(g);
            return;
        }
        match g.advance(Budget::new(1)) {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(d) => {
                assert_eq!(d.reason, Reason::Priority, "{d:?}");
                Driver::pass(g);
            }
            other => panic!("unexpected state before the watchers: {other:?}"),
        }
    }
    panic!("missing counter-placement triggers");
}

fn settle(g: &mut Game) {
    for _ in 0..40 {
        let d = Driver::request(g, u64::MAX);
        match d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => {
                g.validate_state().unwrap();
                assert_recoverable((&*g).into());
                return;
            }
            Reason::Priority => Driver::pass(g),
            Reason::OrderTriggers => {
                let order = (0..d.candidates.len() as u32).collect();
                g.respond(d.player, d.id, Answer::Order { order }).unwrap();
            }
            ref reason => panic!("resolution request {reason:?}"),
        }
    }
    panic!("stack did not resolve");
}

/// The "that many" of each watcher token creation, sorted.
fn token_counts(g: &Game) -> Vec<u32> {
    let mut counts: Vec<u32> = g
        .trace()
        .occurrences()
        .filter_map(|occurrence| match &occurrence.proposed {
            ProposedEvent::CreateTokens { count, .. } => Some(*count),
            _ => None,
        })
        .collect();
    counts.sort_unstable();
    counts
}

/// Each recorded placement on `object`, as (kind, amount).
fn placements(g: &Game, object: ObjectId) -> Vec<(CounterKind, Quantity)> {
    g.state
        .rules
        .history
        .records
        .iter()
        .filter_map(|row| match &row.fact {
            HistoryFact::CountersPlaced { change, .. }
                if matches!(change.holder, CounterHolder::Permanent { object: holder, .. }
                    if holder == object) =>
            {
                Some((change.counter.clone(), change.delta()))
            }
            _ => None,
        })
        .collect()
}

/// CR 608.2c: the Boon's two clauses are two parts of one placement, one
/// per target word.
#[test]
fn per_part_counters_lower_one_part_per_clause() {
    let boon = lowered(RIVER_HERALDS_BOON);
    assert_eq!(definition_tiers(&boon).unwrap(), Tiers::EXECUTES);
    let one = |slot| CounterPart {
        on: SetExpr::target(slot),
        counter: CounterKind::PlusOnePlusOne,
        amount: kir::Amount::fixed(1),
    };
    assert_eq!(counter_parts(&boon), [one(0), one(1)]);

    let pummeler = lowered(SAGU_PUMMELER);
    assert_eq!(
        counter_parts(&pummeler),
        [
            CounterPart {
                on: SetExpr::target(0),
                counter: CounterKind::PlusOnePlusOne,
                amount: kir::Amount::fixed(2),
            },
            CounterPart {
                on: SetExpr::target(0),
                counter: reach(),
                amount: kir::Amount::fixed(1),
            },
        ]
    );
}

/// Seat 0 with the Boon in hand, two Forests, a Merfolk (board id 4) and
/// a non-Merfolk creature (board id 5).
fn boon_game() -> Game {
    watched(
        &[CounterKind::PlusOnePlusOne],
        &[
            ("River Heralds' Boon", Zone::Hand { owner: PlayerId(0) }),
            ("Forest", bf()),
            ("Forest", bf()),
            ("Merfolk Observer", bf()),
            ("Grizzly Bears", bf()),
        ],
    )
}

/// Cast the Boon at `targets` in slot order; a missing trailing target is
/// the omitted "up to one" Merfolk. Resolves to the pending watchers.
fn cast_boon(g: &mut Game, targets: Vec<TargetEntity>, watchers: usize) {
    Driver::cast(g, CardId(1));
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let Answer::Pick { mut picks } = d.entity_targets(targets) else {
        unreachable!()
    };
    picks.resize(2, vec![]);
    g.respond(d.player, d.id, Answer::Pick { picks }).unwrap();
    mtg_witness::equipped::pay_to_priority(g, u64::MAX, vec![]);
    Driver::pass(g);
    pending_watchers(g, watchers);
    settle(g);
}

/// CR 122.6, 603.2c: two different holders are two changes.
#[test]
fn per_part_counters_keep_distinct_holders() {
    let mut g = boon_game();
    let (merfolk, bears) = (target(&g, 4), target(&g, 5));
    cast_boon(&mut g, vec![bears, merfolk], 2);
    let (merfolk, bears) = (Driver::object(&g, 4), Driver::object(&g, 5));
    for holder in [merfolk, bears] {
        assert_eq!(g.current(holder).unwrap().plus_one_counters, 1.into());
        assert_eq!(
            placements(&g, holder),
            [(CounterKind::PlusOnePlusOne, 1.into())]
        );
    }
    assert_eq!(token_counts(&g), [1, 1]);
}

/// CR 608.2b: without the optional Merfolk the first part still places
/// its counter.
#[test]
fn per_part_counters_skip_an_omitted_part() {
    let mut g = boon_game();
    let bears = target(&g, 5);
    cast_boon(&mut g, vec![bears], 1);
    let (merfolk, bears) = (Driver::object(&g, 4), Driver::object(&g, 5));
    assert_eq!(g.current(bears).unwrap().plus_one_counters, 1.into());
    assert_eq!(g.current(merfolk).unwrap().plus_one_counters, 0.into());
    assert_eq!(token_counts(&g), [1]);
}

/// CR 115.3, 122.6: one Merfolk chosen for both target words gets both
/// counters as ONE +2 change, so the +1/+1 watcher triggers once and
/// creates two tokens.
#[test]
fn per_part_counters_fold_one_holders_same_kind_into_one_change() {
    let mut g = boon_game();
    let merfolk = target(&g, 4);
    cast_boon(&mut g, vec![merfolk, merfolk], 1);
    let merfolk = Driver::object(&g, 4);
    assert_eq!(g.current(merfolk).unwrap().plus_one_counters, 2.into());
    assert_eq!(
        placements(&g, merfolk),
        [(CounterKind::PlusOnePlusOne, 2.into())]
    );
    assert_eq!(token_counts(&g), [2]);
}

/// CR 122.6, 603.2c: two kinds on one creature are one event and two
/// changes; each kind's watcher triggers once with its own amount.
#[test]
fn per_part_counters_place_every_kind_in_one_event() {
    let mut g = watched(
        &[CounterKind::PlusOnePlusOne, reach()],
        &[
            ("Sagu Pummeler", Zone::Graveyard { owner: PlayerId(0) }),
            ("Forest", bf()),
            ("Forest", bf()),
            ("Forest", bf()),
            ("Forest", bf()),
            ("Forest", bf()),
            ("Merfolk Observer", bf()),
        ],
    );
    let observer = Driver::object(&g, 7);
    let pummeler = Driver::object(&g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: pummeler,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    mtg_witness::equipped::pay_to_priority(
        &mut g,
        u64::MAX,
        vec![TargetEntity::Object { object: observer }],
    );
    Driver::pass(&mut g);
    pending_watchers(&mut g, 2);
    settle(&mut g);
    let placed: Vec<_> = g
        .trace()
        .occurrences()
        .filter(|occurrence| {
            matches!(&occurrence.proposed, ProposedEvent::PutCounters { object, .. }
                if *object == observer)
        })
        .collect();
    assert_eq!(placed.len(), 1, "one event carries both kinds");
    let mut seen = placements(&g, observer);
    seen.sort();
    assert_eq!(
        seen,
        [(CounterKind::PlusOnePlusOne, 2.into()), (reach(), 1.into()),]
    );
    assert_eq!(g.current(observer).unwrap().plus_one_counters, 2.into());
    assert_eq!(token_counts(&g), [1, 2]);
}

/// CR 122.6, 603.2c: a part may name a noncreature permanent. Claim the
/// Kingdom's landfall places a +1/+1 counter on the targeted creature and a
/// plan counter on the enchantment itself, one change on each holder.
#[test]
fn per_part_counters_place_on_a_noncreature_holder() {
    let plan = CounterKind::Named {
        name: "plan".into(),
    };
    // Its landfall trigger alone: the fourth-plan-counter trigger places
    // its own indestructible counter.
    let mut landfall = lowered(CLAIM_THE_KINGDOM);
    landfall.triggered.truncate(1);
    assert_eq!(
        counter_parts(&landfall),
        [
            CounterPart {
                on: SetExpr::target(0),
                counter: CounterKind::PlusOnePlusOne,
                amount: kir::Amount::fixed(1),
            },
            CounterPart {
                on: SetExpr::source(),
                counter: plan.clone(),
                amount: kir::Amount::fixed(1),
            },
        ]
    );
    let mut g = watched(
        &[CounterKind::PlusOnePlusOne, plan.clone()],
        &[
            ("Claim the Kingdom", bf()),
            ("Grizzly Bears", bf()),
            ("Forest", Zone::Hand { owner: PlayerId(0) }),
        ],
    );
    let (kingdom, bears, forest) = (
        Driver::object(&g, 1),
        Driver::object(&g, 2),
        Driver::object(&g, 3),
    );
    Driver::action(&mut g, Action::PlayLand { object: forest });
    let d = Driver::request(&mut g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    g.respond(d.player, d.id, d.targets(vec![bears])).unwrap();
    pending_watchers(&mut g, 2);
    settle(&mut g);
    assert_eq!(
        placements(&g, bears),
        [(CounterKind::PlusOnePlusOne, 1.into())]
    );
    assert_eq!(placements(&g, kingdom), [(plan, 1.into())]);
    assert_eq!(g.current(bears).unwrap().plus_one_counters, 1.into());
    assert_eq!(token_counts(&g), [1, 1]);
}

/// CR 608.2b: checker neighbours built by editing lowered KIR, not card
/// witnesses. A part amount may read a target only when every part reads it
/// or it is the program's only, mandatory target. The Boon's second slot is
/// "up to one", so a part reading it alone is refused; Sagu Pummeler's
/// parts may read its only target.
#[test]
fn per_part_counters_checker_compares_part_amount_reads() {
    use super::per_part_damage::{check_edited, refused_parts};
    let power = |slot| {
        serde_json::to_value(kir::Amount::StatOf {
            object: kir::Ref::Target { slot },
            stat: kir::Stat::Power,
        })
        .unwrap()
    };

    let boon = lowered(RIVER_HERALDS_BOON);
    let spell = boon.spell.as_ref().unwrap();
    let check = |edit: &dyn Fn(&mut serde_json::Value)| {
        check_edited(
            spell,
            Context::Spell,
            false,
            &spell.targets,
            "put_counters",
            edit,
        )
    };
    check(&|_| {}).unwrap();
    refused_parts(check(&|verb| verb["parts"][0]["amount"] = power(1)));

    let pummeler = lowered(SAGU_PUMMELER);
    let renew = pummeler
        .activated
        .iter()
        .find(|ability| {
            serde_json::to_string(ability)
                .unwrap()
                .contains("put_counters")
        })
        .unwrap();
    let program = &renew.program;
    check_edited(
        program,
        Context::Activated,
        false,
        &program.targets,
        "put_counters",
        |verb| verb["parts"][1]["amount"] = power(0),
    )
    .unwrap();
}
