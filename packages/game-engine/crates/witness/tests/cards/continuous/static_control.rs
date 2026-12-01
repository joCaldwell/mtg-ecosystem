//! Static "You control enchanted …" Auras (CAP-7 PR 5). Layer 2 gives the
//! host to the Aura's controller as layer 2 itself has it, so a control
//! change on the Aura applies first (CR 613.8a); two such Auras enchanting
//! each other are a loop and apply in timestamp order (CR 613.8b).
//! CR 303.4, 613.1b, 613.7m, 702.26b, 704.5m, 800.4a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! fixture {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const MIND_CONTROL: &str = fixture!("5912546a-acc2-448c-b042-64bdac5ec129");
const CONTROL_MAGIC: &str = fixture!("cd0d7141-46d2-4aa3-bc77-6b3b4513803e");
const CONFISCATE: &str = fixture!("d599a38c-7719-443e-bb59-55bd43a8fee6");
const DUSKMOURNS_DOMINATION: &str = fixture!("ebdace8f-8e8e-411b-b1d5-5b27cca7d9fb");
const IMPRISONED_IN_THE_MOON: &str = fixture!("339a7418-9a29-4eae-a3c2-ea590d175936");
const LIVING_LANDS: &str = fixture!("8f0179fe-6d7d-49cc-ab06-d3b402c6fc8d");

/// Cards as (name, owner, controller, in hand). Each (aura, host) pair is
/// attached as if it had entered attached with the other setup permanents
/// (one shared timestamp, so seats order the statics in APNAP order).
fn unstarted(cards: &[(&str, u8, u8, bool)], attached: &[(u32, u32)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        MIND_CONTROL,
        CONTROL_MAGIC,
        CONFISCATE,
        DUSKMOURNS_DOMINATION,
        IMPRISONED_IN_THE_MOON,
        LIVING_LANDS,
        ACT_OF_TREASON,
        DISENCHANT,
        KEIGA,
    ] {
        let d = lowered(raw);
        if !catalog
            .definitions
            .iter()
            .any(|x| x.oracle_id == d.oracle_id)
        {
            catalog.definitions.push(d);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "r4-continuous-effects").step(TurnStep::PrecombatMain);
    for &(name, owner, controller, hand) in cards {
        board = board.permanent_or_hand(name, owner, controller, hand);
    }
    let mut g = Game::with_trace(board.libraries("Forest", 6).prepare(), TraceMode::Detailed);
    for &(aura, host) in attached {
        let host = object(&g, host);
        let o = g.state.rules.objects.get_mut(&CardId(aura)).unwrap();
        o.attached_to = Some(AttachmentHost::Object(host));
        o.attachment_timestamp = Some(1);
    }
    g
}

fn game(cards: &[(&str, u8, u8, bool)], attached: &[(u32, u32)]) -> Game {
    let mut g = unstarted(cards, attached);
    g.reconcile_controllers().unwrap();
    Driver::request(&mut g, u64::MAX);
    valid(&g);
    g
}

/// Forged setup attachments are not in the scenario, so these games are
/// checked by validation, not replay or restore.
fn valid(g: &Game) {
    g.validate_state().unwrap();
}

fn controller(g: &Game, id: u32) -> PlayerId {
    g.current(object(g, id)).unwrap().controller
}

fn on_battlefield(g: &Game, id: u32) -> bool {
    g.current(object(g, id))
        .is_ok_and(|o| o.present_on_battlefield())
}

#[test]
fn control_auras_lower() {
    for raw in [
        MIND_CONTROL,
        CONTROL_MAGIC,
        CONFISCATE,
        DUSKMOURNS_DOMINATION,
    ] {
        let d = lowered(raw);
        assert!(d.static_abilities.iter().any(|s| matches!(
            &s.effect,
            mtg_contracts::kir::StaticEffect::Continuous { changes, .. }
                if matches!(changes.as_slice(), [mtg_contracts::kir::Change::Controller { .. }])
        )));
    }
}

/// CR 303.4, 613.1b: Mind Control takes its host while it is on the
/// battlefield; when it leaves, the host returns to its owner.
#[test]
fn mind_control_takes_its_host_until_it_leaves() {
    let mut g = game(
        &[
            ("Mind Control", 0, 0, true),
            ("Grizzly Bears", 1, 1, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Disenchant", 0, 0, true),
            ("Plains", 0, 0, false),
            ("Plains", 0, 0, false),
        ],
        &[],
    );
    let t = target(object(&g, 1));
    cast_on(&mut g, 0, &[t], &[2, 3, 4, 5, 6]);
    assert_eq!(controller(&g, 1), PlayerId(0));
    let t = target(object(&g, 0));
    cast_on(&mut g, 7, &[t], &[8, 9]);
    assert!(!on_battlefield(&g, 0));
    assert_eq!(controller(&g, 1), PlayerId(1));
    checked(&g);
}

/// CR 303.4m: "enchanted creature" is whatever Mind Control is attached
/// to, so a Forest that is a creature only in layer 4 (Living Lands) is
/// still taken in layer 2.
#[test]
fn mind_control_takes_an_animated_land() {
    let mut g = game(
        &[
            ("Mind Control", 0, 0, true),
            ("Forest", 1, 1, false),
            ("Living Lands", 1, 1, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
        ],
        &[],
    );
    let t = target(object(&g, 1));
    cast_on(&mut g, 0, &[t], &[3, 4, 5, 6, 7]);
    assert!(on_battlefield(&g, 0));
    assert_eq!(controller(&g, 1), PlayerId(0));
    checked(&g);
}

/// CR 613.7a, 613.7b, 514.2: a later resolved grant beats Control Magic
/// until it ends at cleanup, then Control Magic's grant shows again.
#[test]
fn a_later_resolved_grant_overrides_control_magic_until_cleanup() {
    let mut g = game(
        &[
            ("Control Magic", 0, 0, true),
            ("Grizzly Bears", 2, 2, false),
            ("Act of Treason", 1, 1, true),
            ("Mountain", 1, 1, false),
            ("Mountain", 1, 1, false),
            ("Mountain", 1, 1, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
        ],
        &[],
    );
    let t = target(object(&g, 1));
    cast_on(&mut g, 0, &[t], &[6, 7, 8, 9]);
    assert_eq!(controller(&g, 1), PlayerId(0));
    next_turn(&mut g);
    while g.state.rules.turn.step != TurnStep::PrecombatMain {
        Driver::pass(&mut g);
        Driver::request(&mut g, u64::MAX);
    }
    cast_on(&mut g, 2, &[t], &[3, 4, 5]);
    assert_eq!(controller(&g, 1), PlayerId(1));
    next_turn(&mut g);
    assert_eq!(controller(&g, 1), PlayerId(0));
    checked(&g);
}

/// CR 613.8a: Confiscate on Mind Control changes who Mind Control gives its
/// host to, so it applies first even though seat 0's Mind Control is
/// earlier in APNAP order. Seat 1 gets both.
#[test]
fn confiscate_on_mind_control_is_a_dependency() {
    let g = game(
        &[
            ("Mind Control", 0, 0, false),
            ("Grizzly Bears", 2, 2, false),
            ("Confiscate", 1, 1, false),
        ],
        &[(0, 1), (2, 0)],
    );
    assert_eq!(controller(&g, 0), PlayerId(1));
    assert_eq!(controller(&g, 1), PlayerId(1));
}

/// CR 613.8b: two Confiscates enchanting each other depend on each other,
/// so they apply in timestamp order (APNAP for simultaneous entries,
/// CR 613.7m). Seat 0's applies first and takes seat 1's, which then gives
/// seat 0's Confiscate to its new controller.
#[test]
fn two_confiscates_on_each_other_apply_in_timestamp_order() {
    for (first, second) in [(0, 1), (1, 0)] {
        let g = game(
            &[
                ("Confiscate", first, first, false),
                ("Confiscate", second, second, false),
            ],
            &[(0, 1), (1, 0)],
        );
        assert_eq!(controller(&g, 0), PlayerId(0));
        assert_eq!(controller(&g, 1), PlayerId(0));
    }
}

/// CR 613.7m: once seat 0's Confiscate takes one of seat 1's two
/// Confiscates, seat 1's pair enchanting each other is a loop of one
/// controller's simultaneous effects whose order decides both controllers.
/// That order is seat 1's choice, which the engine does not ask.
#[test]
fn one_controllers_simultaneous_control_loop_is_refused() {
    let g = unstarted(
        &[
            ("Confiscate", 0, 0, false),
            ("Confiscate", 1, 1, false),
            ("Confiscate", 1, 1, false),
        ],
        &[(0, 1), (1, 2), (2, 1)],
    );
    assert_eq!(
        g.derived_controllers().unwrap_err(),
        "simultaneous control grants require timestamp order (CR 613.7m)"
    );
}

/// CR 704.5m: Imprisoned in the Moon makes the stolen creature a land, so
/// Mind Control is put into its owner's graveyard and the land returns.
#[test]
fn imprisoned_in_the_moon_ends_mind_control() {
    let mut cards = vec![
        ("Mind Control", 0, 0, true),
        ("Grizzly Bears", 1, 1, false),
        ("Imprisoned in the Moon", 0, 0, true),
    ];
    cards.extend([("Island", 0, 0, false); 8]);
    let mut g = game(&cards, &[]);
    let t = target(object(&g, 1));
    cast_on(&mut g, 0, &[t], &[3, 4, 5, 6, 7]);
    assert_eq!(controller(&g, 1), PlayerId(0));
    cast_on(&mut g, 2, &[t], &[8, 9, 10]);
    assert!(!on_battlefield(&g, 0));
    assert_eq!(controller(&g, 1), PlayerId(1));
    let bears = object(&g, 1);
    assert!(g.characteristics(bears).unwrap().has_type(CardKind::Land));
    checked(&g);
}

/// CR 800.4a: when Confiscate's owner leaves, Mind Control and its host
/// return to seat 0; when Mind Control's owner leaves, the host returns to
/// its owner.
#[test]
fn departed_control_sources_stop_granting() {
    let mut g = game(
        &[
            ("Mind Control", 0, 0, false),
            ("Grizzly Bears", 2, 2, false),
            ("Confiscate", 1, 1, false),
        ],
        &[(0, 1), (2, 0)],
    );
    g.concede(PlayerId(1)).unwrap();
    Driver::request(&mut g, u64::MAX);
    assert_eq!(controller(&g, 0), PlayerId(0));
    assert_eq!(controller(&g, 1), PlayerId(0));
    valid(&g);
    g.concede(PlayerId(0)).unwrap();
    Driver::request(&mut g, u64::MAX);
    assert_eq!(controller(&g, 1), PlayerId(2));
    valid(&g);
}

/// CR 702.26b, 702.26d, 702.26f: a phased-out Mind Control is treated as
/// though it does not exist, so its host returns to its owner. A stolen
/// creature that phases out takes Mind Control with it, and both phase in
/// under Mind Control's controller.
#[test]
fn phased_out_control_auras_grant_nothing() {
    let cards = [
        ("Mind Control", 0, 0, false),
        ("Grizzly Bears", 1, 1, false),
    ];
    let mut g = game(&cards, &[(0, 1)]);
    let aura = object(&g, 0);
    g.phase_out_permanents(phasing::PhaseSelection::Target(aura))
        .unwrap();
    g.reconcile_controllers().unwrap();
    assert_eq!(controller(&g, 1), PlayerId(1));
    valid(&g);

    let mut g = game(&cards, &[(0, 1)]);
    let bears = object(&g, 1);
    g.phase_out_permanents(phasing::PhaseSelection::Target(bears))
        .unwrap();
    g.reconcile_controllers().unwrap();
    assert!(!on_battlefield(&g, 0) && !on_battlefield(&g, 1));
    // Seat 0's untap step, after seat 3's turn.
    g.phase_in_for_next_untap(PlayerId(3)).unwrap();
    g.reconcile_controllers().unwrap();
    assert!(on_battlefield(&g, 0));
    assert_eq!(controller(&g, 1), PlayerId(0));
    valid(&g);
}

/// CR 613.1b, 613.1f, 613.4c: Duskmourn's Domination takes Keiga, which
/// loses flying and gets -3/-0.
#[test]
fn duskmourns_domination_takes_and_weakens_its_host() {
    let g = game(
        &[
            ("Duskmourn's Domination", 0, 0, false),
            ("Keiga, the Tide Star", 1, 1, false),
        ],
        &[(0, 1)],
    );
    let keiga = object(&g, 1);
    assert_eq!(controller(&g, 1), PlayerId(0));
    assert!(keywords(&g, keiga).is_empty());
    let c = g.characteristics(keiga).unwrap();
    assert_eq!(
        (c.power.unwrap(), c.toughness.unwrap()),
        (Quantity::from(2), Quantity::from(5))
    );
}

/// KIR admits only an Aura's whole, unconditioned "You control enchanted
/// [type]" (CR 303.4, 613.1b); every other control-change shape rejects.
#[test]
fn other_static_control_shapes_reject() {
    use mtg_contracts::kir::{Atom, Change, Cond, PlayerExpr, Pred, Scope, StaticEffect};
    let mind_control = lowered(MIND_CONTROL);
    // "As long as it's your turn".
    let condition = Cond::ActivePlayer {
        player: PlayerExpr::static_controller(),
    };
    let edited = |edit: &dyn Fn(&mut StaticEffect)| {
        let mut d = mind_control.clone();
        let index = d
            .static_abilities
            .iter()
            .position(|s| matches!(s.effect, StaticEffect::Continuous { .. }))
            .unwrap();
        edit(&mut d.static_abilities[index].effect);
        d.validate()
    };
    fn parts(e: &mut StaticEffect) -> (&mut Scope, &mut Vec<Change>, &mut Option<Cond>) {
        let StaticEffect::Continuous {
            affects,
            changes,
            condition,
        } = e
        else {
            unreachable!()
        };
        (affects, changes, condition)
    }
    assert!(edited(&|_| {}).is_ok());
    let edits: [&dyn Fn(&mut StaticEffect); 4] = [
        // A later-layer part in the same effect.
        &|e| {
            parts(e).1.push(Change::RemoveAllAbilities {
                except_own_grants: false,
            })
        },
        // A condition.
        &|e| *parts(e).2 = Some(condition.clone()),
        // A scope other than the enchanted object.
        &|e| {
            *parts(e).0 = Scope::Matching {
                filter: Pred(vec![Atom::Type {
                    kind: CardKind::Creature,
                }]),
            }
        },
        // A recipient filter beyond copiable types.
        &|e| {
            let Scope::Attachment { filter, .. } = parts(e).0 else {
                unreachable!()
            };
            filter.0.push(Atom::Color { color: Color::U });
        },
    ];
    for edit in edits {
        assert_eq!(edited(edit).unwrap_err(), "cell:static:continuous-change");
    }
}
