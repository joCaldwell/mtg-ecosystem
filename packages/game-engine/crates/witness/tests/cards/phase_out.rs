//! CR 702.26: a resolving instruction phases a set of permanents out.
//! Each phases in during its controller's next untap step (702.26n),
//! anything attached goes with it indirectly (702.26g, h), and while out it
//! is treated as though it doesn't exist (702.26b) without changing zones
//! (702.26d). A departed controller hands it on through layer 2 or exiles
//! it (800.4a, 800.4c); an indirect member whose host leaves stays out and
//! leaves with its own owner (702.26k). An illegal target is not phased
//! out (608.2b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{CounterKind, Tiers, definition_tiers};
use mtg_core::testkit::*;
use std::collections::BTreeMap;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const REALITY_RIPPLE: &str = record!("504d5c29-7c37-4c31-8549-2a49eeef74c8");
const SLIP_OUT_THE_BACK: &str = record!("82506e51-3fe1-446f-83c9-69e67583cefc");
const CLEVER_CONCEALMENT: &str = record!("42bb7ea9-f6e4-4551-8d93-3b1eae84b865");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const SUPER_SHREDDER: &str = record!("b7ee76bf-d15a-489e-8f05-414788f8f649");
const THELONITE_HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const BLIND_WITH_ANGER: &str = record!("97913c3c-eec0-4510-921a-d70c022f7961");
/// "{2}, {T}: Untap target creature you control. It phases out until The
/// Moment leaves the battlefield."
const THE_MOMENT: &str = record!("8a5259cc-224d-4748-b764-63ad0e4e02f1");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        REALITY_RIPPLE,
        SLIP_OUT_THE_BACK,
        CLEVER_CONCEALMENT,
        PACIFISM,
        SUPER_SHREDDER,
        THELONITE_HERMIT,
        BLIND_WITH_ANGER,
    ] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("phase-out witness did not lower: {result:?}")
        };
        definition.validate().unwrap();
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

/// Seat 0's precombat main. Each entry is (name, owner, controller, in
/// hand); card ids follow the order.
fn game(cards: &[(&str, u8, u8, bool)]) -> Game {
    let mut board = Board::new(catalog(), "cap46-phase-out").step(TurnStep::PrecombatMain);
    for &(name, owner, controller, hand) in cards {
        board = board.permanent_or_hand(name, owner, controller, hand);
    }
    let mut g = Game::with_trace(
        board.libraries("Island", 8).seed([46; 32]).prepare(),
        TraceMode::Detailed,
    );
    Driver::request(&mut g, u64::MAX);
    g
}

fn object(g: &Game, card: u32) -> ObjectId {
    Driver::object(g, card)
}

fn status(g: &Game, card: u32) -> Option<PhaseReturn> {
    g.state.rules.objects[&CardId(card)].phased_out
}

/// Pass priority until `seat` holds it.
fn priority(g: &mut Game, seat: PlayerId, quantum: u64) -> Decision<Rules> {
    for _ in 0..8 {
        let d = Driver::request(g, quantum);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if d.player == seat {
            return d;
        }
        Driver::pass(g);
    }
    panic!("{seat:?} never held priority");
}

/// `seat` casts `card` at `targets`, paying with `lands`.
fn cast(g: &mut Game, seat: PlayerId, card: u32, targets: &[ObjectId], lands: &[u32]) {
    priority(g, seat, u64::MAX);
    Driver::cast(g, CardId(card));
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    // "Any number of target" is one slot that takes several objects.
    let answer = match &d.shape {
        Shape::Pick { slots, .. } if slots.len() == 1 => d.pick_objects(targets.to_vec()),
        _ => d.targets(targets.to_vec()),
    };
    g.respond(d.player, d.id, answer).unwrap();
    decline_convoke(g);
    Driver::pay(g, lands);
    decline_convoke(g);
}

/// CR 702.51a: convoke is declined; the lands' mana pays (CR 601.2h).
fn decline_convoke(g: &mut Game) {
    loop {
        let d = Driver::request(g, u64::MAX);
        match &d.shape {
            _ if matches!(d.reason, Reason::ChosenObjectCost { .. }) => {
                g.respond(d.player, d.id, d.pick_objects(vec![])).unwrap();
            }
            Shape::Pay {
                cost,
                pool: ManaPool { unrestricted, .. },
                step: PayStep::Spend,
            } => {
                let mut rest = unrestricted.clone();
                let mut spending = BTreeMap::<Color, Quantity>::new();
                for c in &cost.colored {
                    rest.get_mut(c).unwrap().subtract(&1.into());
                    spending.entry(*c).or_default().add(&1.into());
                }
                let mut generic = cost.generic.clone();
                for (c, n) in rest {
                    let used = n.min(generic.clone());
                    generic.subtract(&used);
                    if used > Quantity::zero() {
                        spending.entry(c).or_default().add(&used);
                    }
                }
                let pay = PayAnswer::Spend {
                    unrestricted: spending,
                };
                g.respond(d.player, d.id, Answer::Pay { pay }).unwrap();
            }
            _ => return,
        }
    }
}

/// Pass until the top of the stack has resolved, at `quantum`.
fn resolve(g: &mut Game, quantum: u64) {
    let top = g.top().unwrap().id;
    for _ in 0..8 {
        if g.state.rules.stack.iter().all(|e| e.id != top) {
            return;
        }
        let d = Driver::request(g, quantum);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        Driver::pass(g);
    }
    panic!("stack item did not resolve");
}

/// Pass every decision until `seat`'s next precombat main phase.
fn next_turn_of(g: &mut Game, seat: PlayerId, each: impl Fn(&Game)) {
    let start = g.state.rules.turn.number;
    for _ in 0..800 {
        let d = Driver::request(g, u64::MAX);
        each(g);
        let rules = &g.state.rules;
        if rules.turn.number > start
            && rules.turn_owner == seat
            && rules.turn.step == TurnStep::PrecombatMain
            && d.reason == Reason::Priority
            && rules.stack.is_empty()
        {
            return;
        }
        let answer = match d.reason {
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            _ => mtg_witness::temporary::pass(&d),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never reached {seat:?}'s turn");
}

/// The committed batches that phased something out.
fn phase_out_batches(g: &Game) -> usize {
    g.trace()
        .records
        .iter()
        .filter(|record| {
            matches!(&record.record, EvidenceRecord::Batch { batch }
                if batch.occurrences.iter().any(|o| matches!(o.proposed, ProposedEvent::PhaseOut { .. })))
        })
        .count()
}

fn observe(g: &Game, seat: PlayerId) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(seen)) = g.observe(seat, Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    seen
}

fn counters(g: &Game, card: u32) -> Quantity {
    g.state.rules.objects[&CardId(card)].counter_count(&CounterKind::PlusOnePlusOne)
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// CR 702.26b, d, n: Reality Ripple phases out a noncreature artifact and a
/// land. While out neither is offered for mana, the observation marks it,
/// and it phases in at its controller's next untap step, same incarnation.
#[test]
fn reality_ripple_phases_out_an_artifact_or_a_land_until_its_controllers_untap() {
    for (target, quantum) in [(3, 1), (4, u64::MAX)] {
        let mut g = game(&[
            ("Reality Ripple", 0, 0, true),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Sol Ring", 1, 1, false),
            ("Forest", 1, 1, false),
        ]);
        let id = object(&g, target);
        cast(&mut g, P0, 0, &[id], &[1, 2]);
        resolve(&mut g, quantum);
        assert_eq!(
            status(&g, target),
            Some(PhaseReturn::Direct {
                controller_at_phase_out: P1
            })
        );
        assert_eq!(object(&g, target), id);
        assert_eq!(g.zone(id), Some(Zone::Battlefield));
        assert_eq!(phase_out_batches(&g), 1);
        let seen = observe(&g, P1);
        let view = seen.view.objects.iter().find(|o| o.phased_out).unwrap();
        assert_eq!(view.zone, Zone::Battlefield);
        let d = priority(&mut g, P1, u64::MAX);
        assert!(
            d.index(&Candidate::Action {
                action: Action::ActivateMana { object: id }
            })
            .is_none()
        );
        checked(&g);
        next_turn_of(&mut g, P1, |_| {});
        assert_eq!(status(&g, target), None);
        assert_eq!(object(&g, target), id);
        checked(&g);
    }
}

/// CR 608.2b, 702.26b: Reality Ripple phases the Bears out in response,
/// so Slip Out the Back's only target is illegal. It goes to the graveyard
/// without placing a counter or phasing anything out.
#[test]
fn slip_out_the_back_does_nothing_once_its_target_phased_out() {
    let mut g = game(&[
        ("Slip Out the Back", 0, 0, true),
        ("Island", 0, 0, false),
        ("Grizzly Bears", 0, 0, false),
        ("Reality Ripple", 1, 1, true),
        ("Island", 1, 1, false),
        ("Island", 1, 1, false),
    ]);
    let bears = object(&g, 2);
    cast(&mut g, P0, 0, &[bears], &[1]);
    cast(&mut g, P1, 3, &[bears], &[4, 5]);
    resolve(&mut g, u64::MAX);
    assert!(status(&g, 2).is_some());
    resolve(&mut g, u64::MAX);
    assert_eq!(g.zone(object(&g, 0)), Some(Zone::Graveyard { owner: P0 }));
    assert_eq!(counters(&g, 2), 0.into());
    assert_eq!(phase_out_batches(&g), 1);
    checked(&g);
}

/// CR 702.26b, g: Slip Out the Back counters the Bears, then phases them
/// and the Pacifism on them out. Super Shredder sees no permanent leave,
/// and both phase in together with the counter kept.
#[test]
fn slip_out_the_back_phases_out_its_target_and_the_aura_on_it() {
    let mut g = game(&[
        ("Slip Out the Back", 0, 0, true),
        ("Pacifism", 0, 0, true),
        ("Island", 0, 0, false),
        ("Plains", 0, 0, false),
        ("Plains", 0, 0, false),
        ("Grizzly Bears", 0, 0, false),
        ("Super Shredder", 1, 1, false),
    ]);
    let bears = object(&g, 5);
    cast(&mut g, P0, 1, &[bears], &[3, 4]);
    resolve(&mut g, u64::MAX);
    cast(&mut g, P0, 0, &[bears], &[2]);
    resolve(&mut g, 1);
    assert_eq!(counters(&g, 5), 1.into());
    assert_eq!(
        status(&g, 5),
        Some(PhaseReturn::Direct {
            controller_at_phase_out: P0
        })
    );
    assert_eq!(
        status(&g, 1),
        Some(PhaseReturn::Indirect { attached_to: bears })
    );
    assert!(g.state.rules.stack.is_empty());
    assert_eq!(counters(&g, 6), 0.into());
    checked(&g);
    next_turn_of(&mut g, P0, |g| assert_eq!(counters(g, 6), 0.into()));
    assert_eq!((status(&g, 5), status(&g, 1)), (None, None));
    assert_eq!(
        g.current(object(&g, 1)).unwrap().attached_to,
        Some(AttachmentHost::Object(bears))
    );
    assert_eq!(counters(&g, 5), 1.into());
    checked(&g);
}

/// CR 702.26g, h: Clever Concealment names a creature, the Aura on it and
/// a noncreature artifact. The Aura goes indirectly, with its host, never
/// on its own.
#[test]
fn clever_concealment_targets_a_host_and_its_aura() {
    let mut g = game(&[
        ("Clever Concealment", 0, 0, true),
        ("Pacifism", 0, 0, true),
        ("Grizzly Bears", 0, 0, false),
        ("Plains", 0, 0, false),
        ("Plains", 0, 0, false),
        ("Plains", 0, 0, false),
        ("Plains", 0, 0, false),
        ("Plains", 0, 0, false),
        ("Plains", 0, 0, false),
        ("Sol Ring", 0, 0, false),
    ]);
    let bears = object(&g, 2);
    cast(&mut g, P0, 1, &[bears], &[3, 4]);
    resolve(&mut g, u64::MAX);
    let aura = object(&g, 1);
    let ring = object(&g, 9);
    cast(&mut g, P0, 0, &[bears, aura, ring], &[5, 6, 7, 8]);
    resolve(&mut g, u64::MAX);
    assert_eq!(
        status(&g, 9),
        Some(PhaseReturn::Direct {
            controller_at_phase_out: P0
        })
    );
    assert_eq!(
        status(&g, 2),
        Some(PhaseReturn::Direct {
            controller_at_phase_out: P0
        })
    );
    assert_eq!(
        status(&g, 1),
        Some(PhaseReturn::Indirect { attached_to: bears })
    );
    checked(&g);
}

/// Seat 0 enchants seat 1's Bears with Pacifism; seat 1 phases the Bears
/// out with Clever Concealment, and the Aura follows (CR 702.26g).
fn concealed_enchanted_bears(quantum: u64) -> Game {
    let mut g = game(&[
        ("Pacifism", 0, 0, true),
        ("Plains", 0, 0, false),
        ("Plains", 0, 0, false),
        ("Grizzly Bears", 1, 1, false),
        ("Clever Concealment", 1, 1, true),
        ("Plains", 1, 1, false),
        ("Plains", 1, 1, false),
        ("Plains", 1, 1, false),
        ("Plains", 1, 1, false),
    ]);
    let bears = object(&g, 3);
    cast(&mut g, P0, 0, &[bears], &[1, 2]);
    resolve(&mut g, u64::MAX);
    cast(&mut g, P1, 4, &[bears], &[5, 6, 7, 8]);
    resolve(&mut g, quantum);
    assert_eq!(
        status(&g, 0),
        Some(PhaseReturn::Indirect { attached_to: bears })
    );
    g
}

/// W7: a host with another player's Aura, phased out by one instruction
/// and restored at quanta 1 and `u64::MAX`. The Aura's status and kept
/// facts survive replay; both phase in at the host controller's untap.
#[test]
fn another_players_aura_phases_out_and_restores_with_its_host() {
    for quantum in [1, u64::MAX] {
        let mut g = concealed_enchanted_bears(quantum);
        let restored = restore_snapshot(&g, &g.snapshot().unwrap());
        assert_eq!(status(&restored, 0), status(&g, 0));
        assert_eq!(restored.state_digest().unwrap(), g.state_digest().unwrap());
        checked(&g);
        next_turn_of(&mut g, P1, |_| {});
        assert_eq!((status(&g, 0), status(&g, 3)), (None, None));
        assert_eq!(
            g.current(object(&g, 0)).unwrap().attached_to,
            Some(AttachmentHost::Object(object(&g, 3)))
        );
        checked(&g);
    }
}

/// W5a, CR 702.26g, 702.26k, 800.4a: the host's owner leaves. The Aura
/// stays phased out with no host through every untap step, publishes no
/// handle for the missing host, and leaves the game with its own owner.
#[test]
fn an_aura_whose_phased_out_host_left_stays_out_until_its_owner_leaves() {
    let mut g = concealed_enchanted_bears(u64::MAX);
    g.concede(P1).unwrap();
    Driver::request(&mut g, u64::MAX);
    assert_eq!(status(&g, 0), Some(PhaseReturn::Stranded));
    let aura = object(&g, 0);
    assert_eq!(g.current(aura).unwrap().attached_to, None);
    let seen = observe(&g, P0);
    let view = seen.view.objects.iter().find(|o| o.phased_out).unwrap();
    assert_eq!(view.attached_to, None);
    checked(&g);
    for seat in [P2, P3, P0, P2] {
        next_turn_of(&mut g, seat, |g| {
            assert_eq!(status(g, 0), Some(PhaseReturn::Stranded))
        });
    }
    checked(&g);
    g.concede(P0).unwrap();
    Driver::request(&mut g, u64::MAX);
    assert!(
        g.object_id(CardId(0))
            .is_none_or(|o| g.zone(o) != Some(Zone::Battlefield))
    );
    checked(&g);
}

/// W5b, CR 702.26g, 800.4c: seat 2 owns the Bears, seat 1 controls them by
/// default (a test-kit board: no lowered card sets a non-owner default
/// controller). Seat 0's Pacifism and the Bears phase out, seat 1 leaves,
/// and the Bears are exiled; the Aura stays out with no host. Super
/// Shredder sees nothing leave (CR 603.10a, 702.26b).
#[test]
fn a_phased_out_host_under_a_departed_default_controller_is_exiled() {
    let mut g = game(&[
        ("Pacifism", 0, 0, true),
        ("Plains", 0, 0, false),
        ("Plains", 0, 0, false),
        ("Reality Ripple", 0, 0, true),
        ("Island", 0, 0, false),
        ("Island", 0, 0, false),
        ("Grizzly Bears", 2, 1, false),
        ("Super Shredder", 0, 0, false),
    ]);
    let bears = object(&g, 6);
    cast(&mut g, P0, 0, &[bears], &[1, 2]);
    resolve(&mut g, u64::MAX);
    cast(&mut g, P0, 3, &[bears], &[4, 5]);
    resolve(&mut g, u64::MAX);
    assert_eq!(
        status(&g, 6),
        Some(PhaseReturn::Direct {
            controller_at_phase_out: P1
        })
    );
    g.concede(P1).unwrap();
    Driver::request(&mut g, u64::MAX);
    assert_eq!(g.zone(object(&g, 6)), Some(Zone::Exile));
    assert_eq!(status(&g, 0), Some(PhaseReturn::Stranded));
    assert_eq!(counters(&g, 7), 0.into());
    checked(&g);
    for seat in [P2, P3, P0] {
        next_turn_of(&mut g, seat, |g| {
            assert_eq!(status(g, 0), Some(PhaseReturn::Stranded))
        });
    }
    assert_eq!(counters(&g, 7), 0.into());
    checked(&g);
}

/// Seat 0 casts Thelonite Hermit face down; each of `thieves` takes it with
/// Blind with Anger; seat 0 phases it out with Reality Ripple; the last
/// thief leaves. Super Shredder (seat 0's) counts what leaves: the thief's
/// four Mountains, never the Hermit.
fn stolen_then_departed(thieves: &[PlayerId]) -> Game {
    let mut g = game(&[
        ("Thelonite Hermit", 0, 0, true),
        ("Forest", 0, 0, false),
        ("Forest", 0, 0, false),
        ("Forest", 0, 0, false),
        ("Reality Ripple", 0, 0, true),
        ("Island", 0, 0, false),
        ("Island", 0, 0, false),
        ("Super Shredder", 0, 0, false),
        ("Blind with Anger", 2, 2, true),
        ("Mountain", 2, 2, false),
        ("Mountain", 2, 2, false),
        ("Mountain", 2, 2, false),
        ("Mountain", 2, 2, false),
        ("Blind with Anger", 3, 3, true),
        ("Mountain", 3, 3, false),
        ("Mountain", 3, 3, false),
        ("Mountain", 3, 3, false),
        ("Mountain", 3, 3, false),
    ]);
    let card = object(&g, 0);
    Driver::action(&mut g, Action::CastFaceDown { card });
    Driver::request(&mut g, u64::MAX);
    Driver::pay(&mut g, &[1, 2, 3]);
    resolve(&mut g, u64::MAX);
    let hermit = object(&g, 0);
    assert!(g.current(hermit).unwrap().face_down);
    for &thief in thieves {
        let (card, lands) = if thief == P2 {
            (8, [9, 10, 11, 12])
        } else {
            (13, [14, 15, 16, 17])
        };
        cast(&mut g, thief, card, &[hermit], &lands);
        resolve(&mut g, u64::MAX);
        assert_eq!(g.current(hermit).unwrap().controller, thief);
    }
    cast(&mut g, P0, 4, &[hermit], &[5, 6]);
    resolve(&mut g, u64::MAX);
    let thief = *thieves.last().unwrap();
    assert_eq!(
        status(&g, 0),
        Some(PhaseReturn::Direct {
            controller_at_phase_out: thief
        })
    );
    g.concede(thief).unwrap();
    Driver::request(&mut g, u64::MAX);
    checked(&g);
    g
}

/// Whether `seat` may see the phased-out Hermit's face (CR 708.5).
fn sees_face(g: &Game, seat: PlayerId) -> bool {
    !observe(g, seat)
        .view
        .objects
        .iter()
        .find(|o| o.phased_out)
        .unwrap()
        .oracle_id
        .is_empty()
}

/// W4a, CR 613.7b, 702.26d, n, 800.4a: seat 2 then seat 3 took the
/// Hermit; seat 3 leaves, so seat 2's older grant controls it again, and
/// only seat 2 sees its face. It keeps seat 3's return seat and phases in
/// at seat 0's untap, when seat 3's turn would have begun.
#[test]
fn a_departed_controllers_phased_out_permanent_falls_to_the_surviving_grant() {
    let mut g = stolen_then_departed(&[P2, P3]);
    let hermit = object(&g, 0);
    assert_eq!(g.current(hermit).unwrap().controller, P2);
    assert!(sees_face(&g, P2) && !sees_face(&g, P0));
    next_turn_of(&mut g, P1, |g| assert!(status(g, 0).is_some()));
    next_turn_of(&mut g, P2, |g| assert!(status(g, 0).is_some()));
    next_turn_of(&mut g, P0, |_| {});
    assert_eq!(counters(&g, 7), 4.into());
    assert_eq!(status(&g, 0), None);
    assert_eq!(object(&g, 0), hermit);
    assert_eq!(g.current(hermit).unwrap().controller, P0);
    checked(&g);
}

/// W4b, CR 800.4a: the only thief leaves; the Hermit returns to its
/// owner, who alone sees its face.
#[test]
fn a_departed_thiefs_phased_out_permanent_returns_to_its_owner() {
    let g = stolen_then_departed(&[P3]);
    let hermit = object(&g, 0);
    assert_eq!(g.current(hermit).unwrap().controller, P0);
    assert!(status(&g, 0).is_some());
    assert!(sees_face(&g, P0) && !sees_face(&g, P2));
}

/// W4c, CR 800.4c: the Bears' default controller is not their owner (a
/// test-kit board) and leaves; no live player would control them, so they
/// are exiled. Super Shredder sees nothing leave.
#[test]
fn a_phased_out_permanent_with_a_departed_default_controller_is_exiled() {
    let mut g = game(&[
        ("Grizzly Bears", 0, 1, false),
        ("Super Shredder", 0, 0, false),
    ]);
    let bears = object(&g, 0);
    g.phase_out_permanents(&[bears]).unwrap();
    g.concede(P1).unwrap();
    Driver::request(&mut g, u64::MAX);
    assert_eq!(g.zone(object(&g, 0)), Some(Zone::Exile));
    assert_eq!(counters(&g, 1), 0.into());
    g.validate_state().unwrap();
}

/// CR 610.4: "phases out until ..." is refused by name, not lowered as a
/// plain phase-out.
#[test]
fn a_phase_out_duration_is_refused() {
    let result = mtg_witness::compile_pinned(THE_MOMENT);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { reason, .. }
            if reason == "account:vocabulary:duration=until-leaves-battlefield"),
        "{result:?}"
    );
}

/// CR 702.26: only a resolving instruction (or a test board) phases
/// permanents out, and a member must be present when the event applies.
#[test]
fn a_phase_out_outside_an_instruction_or_of_an_absent_member_is_refused() {
    let mut g = game(&[("Grizzly Bears", 0, 0, false)]);
    let bears = object(&g, 0);
    let event = || EventGroup::Simultaneous {
        occurrences: vec![ProposedEvent::PhaseOut {
            objects: vec![bears],
        }],
    };
    assert!(g.commit_batch(BatchCause::Cleanup, event()).is_err());
    assert_eq!(status(&g, 0), None);
    g.phase_out_permanents(&[bears]).unwrap();
    assert!(g.phase_out_permanents(&[bears]).is_err());
    assert_eq!(phase_out_batches(&g), 1);
    g.validate_state().unwrap();
}
