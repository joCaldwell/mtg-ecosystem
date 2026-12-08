//! "Its controller creates": the creating player is a player the ability's
//! account derives from an object it names (CR 111.1-111.2, 608.2h). The
//! object's controller is read as the step is performed, from the object
//! as it currently exists, or as it last existed if it has left its zone
//! (CR 608.2h). Each board runs at quanta 1 and u64::MAX, and every
//! resolved board is checked for state validity, a snapshot round trip and
//! journal recovery.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{EventPlayerRole, PlayerExpr, Ref, Verb};
use mtg_core::testkit::*;
mod targeted;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Whenever a land enters, its controller creates a 1/1 green Snake
/// creature token."
const SEED_THE_LAND: &str = record!("75b39a67-6720-482f-935a-c142ca0f7891");
/// "Whenever a nontoken creature enters, if this artifact is untapped, that
/// creature's controller creates a 1/1 colorless Myr artifact creature
/// token."
const GENESIS_CHAMBER: &str = record!("150ab025-5cc3-4468-a724-bbba8838445d");
/// "Return target permanent to its owner's hand."
const BOOMERANG: &str = record!("dc4a4996-108a-4aac-850f-2d9f76403446");
/// "Gain control of target creature an opponent controls until end of turn.
/// Untap that creature. It gains haste until end of turn."
pub(crate) const ACT_OF_AGGRESSION: &str = record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c");
/// "When this creature enters, each opponent creates a 1/1 white Human
/// creature token."
const SLAUGHTER_SPECIALIST: &str = record!("ab431f93-73bb-49d9-9321-a0712f096ed7");
/// "When ~ enters, each player sacrifices half the non-God creatures they
/// control of their choice, rounded down."
const ZODIARK: &str = record!("f1190fb9-72a2-48f8-bc2d-61240f1e9119");

/// "Whenever Varchild deals combat damage to a player, that player creates
/// that many 1/1 red Survivor creature tokens."
const VARCHILD: &str = record!("26ae37ab-91f8-4113-beb0-1154f9b62d28");
/// "Whenever a player casts their first spell each turn, they create a
/// Treasure token."
const PAIN_DISTRIBUTOR: &str = record!("435df16b-3dd4-446e-a643-f9478aaa47c0");
/// "Whenever a player casts a noncreature spell, counter that spell. That
/// player creates X 1/1 white and blue Bird creature tokens with flying,
/// where X is the spell's mana value."
const DOVESCAPE: &str = record!("d9f4af37-c85e-44ab-9fea-3c67e2f3cf27");
const TRANSMOGRIFYING_WAND: &str = record!("921345ce-2eaf-4b95-b65d-1c27204665ed");

/// "When this creature enters, draw a card."
const ELVISH_VISIONARY: &str = record!("c6a3a882-a127-4590-93d7-679ef4313efe");
const CARRIER_PIGEONS: &str = record!("2d30a634-43c6-4e78-ba10-7ef7ee17ac40");
const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen token-controller witness failed: {result:?}");
    };
    *definition
}

fn game(records: &[&str], cards: &[(&str, u8, bool)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        catalog.definitions.push(lowered(raw));
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut b = Board::new(catalog, "cap5-token-controllers-witness").step(TurnStep::PrecombatMain);
    for &(name, seat, hand) in cards {
        b = b.permanent_or_hand(name, seat, seat, hand);
    }
    Game::with_trace(
        b.libraries("Island", 6).seed([11; 32]).prepare(),
        TraceMode::Detailed,
    )
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Pass priority until seat 1 holds priority over a trigger, with card
/// `entered` on the battlefield.
fn to_response(g: &mut Game, entered: u32) {
    for _ in 0..24 {
        let d = Driver::request(g, u64::MAX);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        let entered = g
            .object_id(CardId(entered))
            .and_then(|o| g.current(o).ok())
            .is_some_and(|o| o.zone == Zone::Battlefield);
        if d.player == P1 && entered && !g.state.rules.stack.is_empty() {
            return;
        }
        Driver::pass(g);
    }
    panic!("no response window");
}

/// Pass priority at `quantum` until the stack is empty, then check.
fn resolve(g: &mut Game, quantum: u64) {
    for _ in 0..24 {
        let d = Driver::request(g, quantum);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            checked(g);
            return;
        }
        let pass = mtg_witness::temporary::pass(&d);
        g.respond(d.player, d.id, pass).unwrap();
    }
    panic!("stack did not empty");
}

/// The battlefield tokens `player` controls named `name`.
fn tokens(g: &Game, player: PlayerId, name: &str) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == player
                && g.state.rules.tokens.contains_key(&o.id.card)
                && g.copiable_definition(o.id).is_ok_and(|d| d.name == name)
        })
        .count()
}

/// CR 608.2b, 608.2h: a creature destroyed during resolution still has
/// last-known information. A creature that left before resolution is illegal.
#[test]
fn transmogrifying_wand_uses_the_destroyed_creatures_controller() {
    for quantum in [1, u64::MAX] {
        for returned_in_response in [false, true] {
            let mut g = game(
                &[TRANSMOGRIFYING_WAND],
                &[
                    ("Transmogrifying Wand", 0, true),
                    ("Unsummon", 0, true),
                    ("Grizzly Bears", 1, false),
                    ("Island", 0, false),
                    ("Island", 0, false),
                    ("Island", 0, false),
                    ("Island", 0, false),
                    ("Island", 0, false),
                ],
            );
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &[3, 4, 5]);
            resolve(&mut g, quantum);
            let wand = Driver::object(&g, 0);
            let bears = Driver::object(&g, 2);
            let island = Driver::object(&g, 6);
            Driver::action(
                &mut g,
                Action::ActivateAbility {
                    object: wand,
                    ability: mtg_core::ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            let targets = Driver::request(&mut g, quantum);
            assert!(
                matches!(targets.reason, Reason::Targets { .. }),
                "{targets:?}"
            );
            assert!(
                targets
                    .pick_one(&Candidate::Object { object: island })
                    .is_err()
            );
            Driver::pick_object(&mut g, bears);
            Driver::pay(&mut g, &[6]);
            if returned_in_response {
                Driver::cast(&mut g, CardId(1));
                Driver::pick_object(&mut g, bears);
                Driver::pay(&mut g, &[7]);
            }
            resolve(&mut g, quantum);
            let zone = if returned_in_response {
                Zone::Hand { owner: P1 }
            } else {
                Zone::Graveyard { owner: P1 }
            };
            assert_eq!(g.zone(Driver::object(&g, 2)), Some(zone));
            assert_eq!(tokens(&g, P0, "Ox Token"), 0);
            assert_eq!(
                tokens(&g, P1, "Ox Token"),
                usize::from(!returned_in_response)
            );
        }
    }
}

/// Whether a trigger creates tokens for the event object's controller,
/// read as the step is performed (CR 608.2h).
fn creates_for_event_objects_controller(definition: &Definition) -> bool {
    super::has_verb(definition, |verb| {
        matches!(
            verb,
            Verb::CreateTokens {
                controller: PlayerExpr::ControllerOf {
                    object: Ref::EventObject { .. }
                },
                ..
            }
        )
    })
}

#[test]
fn the_controller_of_the_event_object_creates_the_token() {
    for raw in [SEED_THE_LAND, GENESIS_CHAMBER] {
        assert!(creates_for_event_objects_controller(&lowered(raw)));
    }
}

/// Whether a trigger creates tokens for the event's player in `role`
/// (CR 603.2).
fn creates_for_event_player(definition: &Definition, role: EventPlayerRole) -> bool {
    super::has_verb(definition, |verb| {
        matches!(
            verb,
            Verb::CreateTokens { controller, .. } if *controller == PlayerExpr::event(role)
        )
    })
}

/// "That player" or "they" is the player the trigger's event names: the
/// damaged player or the caster.
#[test]
fn the_events_player_creates_the_token() {
    for (raw, role) in [
        (VARCHILD, EventPlayerRole::DamagedPlayer),
        (PAIN_DISTRIBUTOR, EventPlayerRole::Caster),
        (DOVESCAPE, EventPlayerRole::Caster),
    ] {
        assert!(creates_for_event_player(&lowered(raw), role), "{role:?}");
    }
}

/// Varchild, controlled by seat 0, deals 3 combat damage to seat 1:
/// seat 1, the damaged player, creates exactly that many Survivors
/// (CR 510.2, 603.2).
#[test]
fn varchild_gives_survivors_to_the_damaged_player() {
    for quantum in [1, u64::MAX] {
        let mut g = game(&[VARCHILD], &[("Varchild, Betrayer of Kjeldor", 0, false)]);
        let varchild = Driver::object(&g, 0);
        let mut attacked = false;
        for _ in 0..60 {
            let d = Driver::request(&mut g, quantum);
            if g.state.rules.turn.step == TurnStep::PostcombatMain && g.state.rules.stack.is_empty()
            {
                break;
            }
            let answer = match d.reason {
                Reason::Attackers if !attacked => {
                    attacked = true;
                    d.attack(vec![(varchild, P1)])
                }
                Reason::Attackers => d.attack(vec![]),
                Reason::Blockers => d.block(vec![]),
                Reason::Priority => mtg_witness::temporary::pass(&d),
                ref reason => panic!("unexpected decision {reason:?}"),
            };
            g.respond(d.player, d.id, answer).unwrap();
        }
        assert!(attacked);
        assert_eq!(g.state.rules.turn.step, TurnStep::PostcombatMain);
        assert_eq!(tokens(&g, P1, "Survivor Token"), 3);
        assert_eq!(tokens(&g, P0, "Survivor Token"), 0);
        checked(&g);
    }
}

/// Pain Distributor, controlled by seat 0: seat 1 casts its first spell of
/// the turn, Lightning Bolt, and seat 1, the caster, creates the Treasure.
#[test]
fn pain_distributor_gives_the_treasure_to_the_caster() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[PAIN_DISTRIBUTOR],
            &[
                ("Pain Distributor", 0, false),
                ("Lightning Bolt", 1, true),
                ("Mountain", 1, false),
            ],
        );
        Driver::pass(&mut g);
        Driver::cast(&mut g, CardId(1));
        let d = Driver::request(&mut g, u64::MAX);
        assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
        let answer = d.pick_one(&Candidate::Player { player: P0 }).unwrap();
        g.respond(d.player, d.id, answer).unwrap();
        Driver::pay(&mut g, &[2]);
        resolve(&mut g, quantum);
        assert_eq!(tokens(&g, P1, "Treasure Token"), 1);
        assert_eq!(tokens(&g, P0, "Treasure Token"), 0);
    }
}

/// Seed the Land, controlled by seat 1, sees seat 0 play a Forest: the
/// land's controller, seat 0, creates the Snake, not the trigger's
/// controller. The land is a noncreature permanent. When seat 1 Boomerangs
/// the Forest in response, its controller is read as it last existed on
/// the battlefield and seat 0 still creates the Snake (CR 608.2h).
#[test]
fn seed_the_land_gives_the_snake_to_the_lands_controller() {
    for quantum in [1, u64::MAX] {
        for bounce in [false, true] {
            let mut g = game(
                &[SEED_THE_LAND, BOOMERANG],
                &[
                    ("Seed the Land", 1, false),
                    ("Forest", 0, true),
                    ("Boomerang", 1, true),
                    ("Island", 1, false),
                    ("Island", 1, false),
                ],
            );
            let forest = Driver::object(&g, 1);
            Driver::action(&mut g, Action::PlayLand { object: forest });
            to_response(&mut g, 1);
            if bounce {
                let forest = Driver::object(&g, 1);
                Driver::cast(&mut g, CardId(2));
                Driver::pick_object(&mut g, forest);
                Driver::pay(&mut g, &[3, 4]);
            }
            resolve(&mut g, quantum);
            assert_eq!(tokens(&g, P0, "Snake Token"), 1);
            assert_eq!(tokens(&g, P1, "Snake Token"), 0);
            let forest = Driver::object(&g, 1);
            let zone = g.current(forest).unwrap().zone;
            if bounce {
                assert_eq!(zone, Zone::Hand { owner: P0 });
            } else {
                assert_eq!(zone, Zone::Battlefield);
            }
        }
    }
}

/// Genesis Chamber, controlled by seat 1, sees seat 0's Grizzly Bears
/// enter. Unanswered, seat 0 creates the Myr. When seat 1 takes the Bears
/// with Act of Aggression in response, the Bears' current controller,
/// seat 1, creates it: the owner is not the controller (CR 608.2h).
#[test]
fn genesis_chamber_gives_the_myr_to_the_creatures_current_controller() {
    for quantum in [1, u64::MAX] {
        for steal in [false, true] {
            let mut g = game(
                &[GENESIS_CHAMBER, ACT_OF_AGGRESSION],
                &[
                    ("Genesis Chamber", 1, false),
                    ("Grizzly Bears", 0, true),
                    ("Forest", 0, false),
                    ("Forest", 0, false),
                    ("Act of Aggression", 1, true),
                    ("Mountain", 1, false),
                    ("Mountain", 1, false),
                    ("Mountain", 1, false),
                    ("Mountain", 1, false),
                    ("Mountain", 1, false),
                ],
            );
            Driver::cast(&mut g, CardId(1));
            Driver::pay(&mut g, &[2, 3]);
            to_response(&mut g, 1);
            let bears = Driver::object(&g, 1);
            if steal {
                aggression(&mut g, 4, bears, &[5, 6, 7, 8, 9]);
            }
            resolve(&mut g, quantum);
            let bears = g.current(bears).unwrap();
            assert_eq!(g.state.rules.cards[&bears.id.card].owner, P0);
            let (taker, other) = if steal { (P1, P0) } else { (P0, P1) };
            assert_eq!(bears.controller, taker);
            assert_eq!(tokens(&g, taker, "Myr Token"), 1);
            assert_eq!(tokens(&g, other, "Myr Token"), 0);
        }
    }
}

/// "Target artifact, creature, or land phases out."
const REALITY_RIPPLE: &str = record!("504d5c29-7c37-4c31-8549-2a49eeef74c8");

/// CR 603.4, 702.26b: seat 1 phases its Genesis Chamber out in response to
/// its trigger. The intervening "if" reads the Chamber as it phased out,
/// untapped, so seat 0 still creates the Myr.
#[test]
fn genesis_chamber_reads_itself_as_it_phased_out() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[GENESIS_CHAMBER, REALITY_RIPPLE],
            &[
                ("Genesis Chamber", 1, false),
                ("Grizzly Bears", 0, true),
                ("Forest", 0, false),
                ("Forest", 0, false),
                ("Reality Ripple", 1, true),
                ("Island", 1, false),
                ("Island", 1, false),
            ],
        );
        Driver::cast(&mut g, CardId(1));
        Driver::pay(&mut g, &[2, 3]);
        to_response(&mut g, 1);
        let chamber = Driver::object(&g, 0);
        Driver::cast(&mut g, CardId(4));
        Driver::pick_object(&mut g, chamber);
        Driver::pay(&mut g, &[5, 6]);
        resolve(&mut g, quantum);
        assert!(g.current(chamber).unwrap().phased_out.is_some());
        assert_eq!(tokens(&g, P0, "Myr Token"), 1);
        assert_eq!(tokens(&g, P1, "Myr Token"), 0);
    }
}

/// Pass priority until `stop` holds while a player has priority.
fn pass_until(g: &mut Game, mut stop: impl FnMut(&Game, PlayerId) -> bool) {
    for _ in 0..48 {
        let d = Driver::request(g, u64::MAX);
        let answer = match d.reason {
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            Reason::Priority if stop(g, d.player) => return,
            Reason::Priority => mtg_witness::temporary::pass(&d),
            _ => panic!("unexpected decision: {d:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the stop condition never held");
}

/// CR 603.3a, 608.2h: Elvish Visionary's enters trigger is controlled by
/// seat 0, who controlled it when it triggered. Seat 1 takes the
/// Visionary with Act of Aggression and Bolts it while the trigger waits.
/// The trigger's source facts now name seat 1 as its last controller, but
/// the trigger stays seat 0's, the board stays valid and recoverable, and
/// seat 0 draws.
#[test]
fn a_stolen_entering_sources_trigger_keeps_its_controller() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[ELVISH_VISIONARY, ACT_OF_AGGRESSION],
            &[
                ("Elvish Visionary", 0, true),
                ("Forest", 0, false),
                ("Forest", 0, false),
                ("Act of Aggression", 1, true),
                ("Mountain", 1, false),
                ("Mountain", 1, false),
                ("Mountain", 1, false),
                ("Mountain", 1, false),
                ("Mountain", 1, false),
                ("Lightning Bolt", 1, true),
                ("Mountain", 1, false),
            ],
        );
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2]);
        to_response(&mut g, 0);
        let visionary = Driver::object(&g, 0);
        aggression(&mut g, 3, visionary, &[4, 5, 6, 7, 8]);
        pass_until(&mut g, |g, player| {
            player == P1
                && g.state.rules.stack.len() == 1
                && g.current(visionary).unwrap().controller == P1
        });
        Driver::cast(&mut g, CardId(9));
        Driver::pick_object(&mut g, visionary);
        Driver::pay(&mut g, &[10]);
        pass_until(&mut g, |g, _| {
            g.current(visionary).is_err() && g.state.rules.stack.len() == 1
        });
        let entry = &g.state.rules.stack[0];
        assert!(
            matches!(entry.kind, StackKind::Triggered { .. }),
            "{entry:?}"
        );
        assert_eq!(entry.controller, P0);
        assert_eq!(entry.source_facts.as_ref().unwrap().controller, P1);
        checked(&g);
        // A snapshot that hands the trigger to the thief agrees with the
        // refreshed source facts, so no stored fact can refute it. Restore
        // replays the accepted inputs, which fix the controller at trigger
        // time, and rejects the forged state as unreachable.
        let forge = |controller: u8| {
            let mut forged: serde_json::Value =
                serde_json::from_str(&g.snapshot().unwrap()).unwrap();
            forged["state"]["stack"][0]["controller"] = controller.into();
            forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
            Game::restore(g.prepared.as_ref().clone(), &forged.to_string()).map(|_| ())
        };
        assert_eq!(forge(0), Ok(()));
        assert_eq!(
            forge(1),
            Err("snapshot is not reachable from this scenario's accepted inputs".into())
        );
        let hand = |g: &Game, seat| {
            g.state
                .rules
                .objects
                .values()
                .filter(|o| o.zone == Zone::Hand { owner: seat })
                .count()
        };
        let (seat0, seat1) = (hand(&g, P0), hand(&g, P1));
        resolve(&mut g, quantum);
        assert_eq!((hand(&g, P0), hand(&g, P1)), (seat0 + 1, seat1));
    }
}

/// CR 603.3a, 603.7e, 608.2h: Carrier Pigeons' enters trigger creates a
/// delayed "draw a card at the beginning of the next turn's upkeep"
/// controlled by seat 0, who controlled the enters trigger as it resolved.
/// Seat 1 then takes the Pigeons with Act of Aggression and Bolts them. When
/// the delayed trigger fires, its source facts name seat 1 as the Pigeons'
/// last controller, but seat 0 still controls it and draws.
#[test]
fn a_stolen_sources_delayed_trigger_keeps_its_creators_controller() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[CARRIER_PIGEONS, ACT_OF_AGGRESSION],
            &[
                ("Carrier Pigeons", 0, true),
                ("Plains", 0, false),
                ("Plains", 0, false),
                ("Plains", 0, false),
                ("Plains", 0, false),
                ("Act of Aggression", 1, true),
                ("Mountain", 1, false),
                ("Mountain", 1, false),
                ("Mountain", 1, false),
                ("Mountain", 1, false),
                ("Mountain", 1, false),
                ("Lightning Bolt", 1, true),
                ("Mountain", 1, false),
            ],
        );
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4]);
        resolve(&mut g, quantum);
        let pigeons = Driver::object(&g, 0);
        assert_eq!(g.current(pigeons).unwrap().zone, Zone::Battlefield);
        pass_until(&mut g, |_, player| player == P1);
        aggression(&mut g, 5, pigeons, &[6, 7, 8, 9, 10]);
        pass_until(&mut g, |g, player| {
            player == P1
                && g.state.rules.stack.is_empty()
                && g.current(pigeons).unwrap().controller == P1
        });
        Driver::cast(&mut g, CardId(11));
        Driver::pick_object(&mut g, pigeons);
        Driver::pay(&mut g, &[12]);
        pass_until(&mut g, |g, _| {
            g.current(pigeons).is_err() && g.state.rules.stack.is_empty()
        });
        checked(&g);
        pass_until(&mut g, |g, _| {
            g.state.rules.turn.step == TurnStep::Upkeep && g.state.rules.stack.len() == 1
        });
        assert_eq!(g.state.rules.active, Some(P1));
        let entry = &g.state.rules.stack[0];
        assert!(
            matches!(entry.kind, StackKind::Triggered { .. }),
            "{entry:?}"
        );
        assert_eq!(entry.controller, P0);
        assert_eq!(entry.source_facts.as_ref().unwrap().controller, P1);
        checked(&g);
        let (seat0, seat1) = (in_hand(&g, P0), in_hand(&g, P1));
        resolve(&mut g, quantum);
        assert_eq!((in_hand(&g, P0), in_hand(&g, P1)), (seat0 + 1, seat1));
    }
}

fn in_hand(g: &Game, seat: PlayerId) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: seat })
        .count()
}

/// Cast Act of Aggression (`card`) on `object`, paying {R} for each
/// Phyrexian symbol with `lands`. Shared by the other stolen-source witnesses.
pub(crate) fn aggression(g: &mut Game, card: u32, object: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    loop {
        let d = Driver::request(g, u64::MAX);
        let answer = match d.reason {
            Reason::ManaCostChoices => {
                let Shape::Pick { slots, .. } = &d.shape else {
                    panic!("expected pick: {d:?}");
                };
                let red = d
                    .index(&Candidate::HybridPayment {
                        payment: HybridPayment::Mana(Color::R),
                    })
                    .unwrap();
                Answer::Pick {
                    picks: slots.iter().map(|_| vec![red]).collect(),
                }
            }
            Reason::Targets { .. } => d.pick_one(&Candidate::Object { object }).unwrap(),
            _ => break,
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    Driver::pay(g, lands);
}

/// CR 111.1–2, 608.2f: all opponents create their own tokens in one batch.
#[test]
fn slaughter_specialists_opponents_create_together() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(lowered(SLAUGHTER_SPECIALIST));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut g = Game::with_trace(
        Board::new(catalog, "cap5-slaughter-specialist")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Slaughter Specialist", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .libraries("Island", 6)
            .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    resolve(&mut g, 1);
    let creators: Vec<_> = g
        .trace()
        .batches()
        .filter_map(|batch| {
            let creators: Vec<_> = batch
                .occurrences
                .iter()
                .filter_map(|row| {
                    row.actual
                        .creation
                        .as_ref()
                        .map(|creation| creation.controller)
                })
                .collect();
            (!creators.is_empty()).then_some(creators)
        })
        .collect();
    assert_eq!(creators, [vec![P1, PlayerId(2), PlayerId(3)]]);
}

/// Zodiark's "they" still requires a per-member quantity and chooser.
#[test]
fn zodiarks_unavailable_member_stays_located() {
    match mtg_witness::compile_pinned(ZODIARK) {
        mtg_compiler::CompileResult::Unsupported { path, reason } => {
            assert!(!path.is_empty());
            assert_eq!(reason, "operand:ref:member_out_of_scope");
        }
        other => panic!("expected a located rejection: {other:?}"),
    }
}
