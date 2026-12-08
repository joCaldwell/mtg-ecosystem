//! "Target opponent creates": the announced player creates the tokens and
//! owns and controls them (CR 111.2, 115.1). A player who has left the game
//! is no longer a legal target, so an ability whose only target that player
//! was does not resolve and creates nothing (CR 608.2b, 800.4a). A token
//! printed with protection from a colour has it (CR 702.16). Boards run
//! at quanta 1 and u64::MAX; every resolved board is checked for state
//! validity, a snapshot round trip and journal recovery.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::{BOOMERANG, P0, P1, checked, game, resolve, tokens};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// "When this creature dies, target opponent creates two Treasure tokens."
const WANTED_SCOUNDRELS: &str = record!("1c63c4ca-5d5a-4ab9-af0d-ed1254b581cc");
/// "When this enchantment enters, exile target creature an opponent
/// controls with mana value 3 or less. When this enchantment leaves the
/// battlefield, target opponent creates a 3/3 green Dinosaur creature token
/// with trample."
const BAFFLING_END: &str = record!("03c35670-84ac-4825-b395-cefb76ceb89a");
/// "{G}: Phelddagrif gains trample until end of turn. Target opponent
/// creates a 1/1 green Hippo creature token."
const PHELDDAGRIF: &str = record!("d0e99535-0ea0-4aa5-99f5-6c5255b27c38");
/// "Trample. When this creature enters, target opponent creates two 3/3
/// green Centaur creature tokens with protection from black."
const HUNTED_HORROR: &str = record!("3469463e-ed4d-44bb-81f3-42bbe09d34ad");

const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

/// Pass priority until seat 0 announces a target, and return that decision.
fn announcement(g: &mut Game) -> Decision<Rules> {
    for _ in 0..24 {
        let d = Driver::request(g, u64::MAX);
        match d.reason {
            Reason::Targets { .. } => {
                assert_eq!(d.player, P0);
                return d;
            }
            Reason::Priority => Driver::pass(g),
            ref reason => panic!("unexpected decision {reason:?}"),
        }
    }
    panic!("no target announcement");
}

/// Seat 0 announces `player` as the target opponent; seat 0 itself is no
/// candidate (CR 115.1, 102.2).
fn target_opponent(g: &mut Game, player: PlayerId) {
    let d = announcement(g);
    assert!(d.pick_one(&Candidate::Player { player: P0 }).is_err());
    let answer = d.pick_one(&Candidate::Player { player }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

/// Advance to the priority after the announced ability is on the stack.
fn on_the_stack(g: &mut Game) {
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.reason, Reason::Priority, "{d:?}");
    assert!(!g.state.rules.stack.is_empty());
}

/// The owner and controller of each battlefield token named `name`.
fn holders(g: &Game, name: &str) -> Vec<(PlayerId, PlayerId)> {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && g.state.rules.tokens.contains_key(&o.id.card)
                && g.copiable_definition(o.id).is_ok_and(|d| d.name == name)
        })
        .map(|o| (g.state.rules.cards[&o.id.card].owner, o.controller))
        .collect()
}

/// Wanted Scoundrels, controlled by seat 0, dies to seat 0's Lightning
/// Bolt; seat 1, the announced opponent, creates two Treasures, noncreature
/// artifacts it owns and controls. If seat 1 concedes before the trigger
/// resolves, its only target is illegal and nobody creates a Treasure.
#[test]
fn wanted_scoundrels_gives_treasures_to_the_target_opponent() {
    for quantum in [1, u64::MAX] {
        for conceded in [false, true] {
            let mut g = game(
                &[WANTED_SCOUNDRELS],
                &[
                    ("Wanted Scoundrels", 0, false),
                    ("Lightning Bolt", 0, true),
                    ("Mountain", 0, false),
                ],
            );
            let scoundrels = Driver::object(&g, 0);
            Driver::cast(&mut g, CardId(1));
            Driver::pick_object(&mut g, scoundrels);
            Driver::pay(&mut g, &[2]);
            target_opponent(&mut g, P1);
            if conceded {
                on_the_stack(&mut g);
                g.concede(P1).unwrap();
            }
            resolve(&mut g, quantum);
            let treasures = holders(&g, "Treasure Token");
            if conceded {
                assert!(treasures.is_empty(), "{treasures:?}");
            } else {
                assert_eq!(treasures, [(P1, P1), (P1, P1)]);
                for o in g.state.rules.objects.values().filter(|o| {
                    o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card)
                }) {
                    let c = g.characteristics(o.id).unwrap();
                    assert_eq!(c.kind, CardKind::Artifact);
                }
            }
        }
    }
}

/// Baffling End exiles seat 1's Grizzly Bears, then seat 0 Boomerangs it:
/// its leaves-the-battlefield trigger gives seat 2, the announced opponent,
/// a 3/3 green Dinosaur with trample that seat 2 owns and controls.
#[test]
fn baffling_end_gives_the_dinosaur_to_the_target_opponent() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[BAFFLING_END, BOOMERANG],
            &[
                ("Baffling End", 0, true),
                ("Boomerang", 0, true),
                ("Grizzly Bears", 1, false),
                ("Plains", 0, false),
                ("Plains", 0, false),
                ("Island", 0, false),
                ("Island", 0, false),
            ],
        );
        let bears = Driver::object(&g, 2);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[3, 4]);
        let d = announcement(&mut g);
        g.respond(d.player, d.id, d.targets(vec![bears])).unwrap();
        resolve(&mut g, quantum);
        assert_eq!(g.zone(Driver::object(&g, 2)), Some(Zone::Exile));
        let end = Driver::object(&g, 0);
        Driver::cast(&mut g, CardId(1));
        Driver::pick_object(&mut g, end);
        Driver::pay(&mut g, &[5, 6]);
        target_opponent(&mut g, P2);
        resolve(&mut g, quantum);
        assert_eq!(holders(&g, "Dinosaur Token"), [(P2, P2)]);
        assert_eq!(tokens(&g, P0, "Dinosaur Token"), 0);
        let dinosaur = g
            .state
            .rules
            .objects
            .values()
            .find(|o| o.controller == P2 && o.zone == Zone::Battlefield)
            .unwrap()
            .id;
        let c = g.characteristics(dinosaur).unwrap();
        assert_eq!((c.power, c.toughness), (Some(3.into()), Some(3.into())));
        assert_eq!(c.colors, vec![Color::G]);
        assert!(
            g.current_keywords(dinosaur)
                .contains(&KeywordAbility::Trample)
        );
    }
}

/// Seat 0 activates Phelddagrif's {G} ability targeting seat 3: seat 3
/// creates the Hippo and Phelddagrif gains trample. If seat 3 concedes
/// first, the ability does not resolve: no Hippo and no trample.
#[test]
fn phelddagrif_gives_the_hippo_to_the_target_opponent() {
    for quantum in [1, u64::MAX] {
        for conceded in [false, true] {
            let mut g = game(
                &[PHELDDAGRIF],
                &[("Phelddagrif", 0, false), ("Forest", 0, false)],
            );
            let phelddagrif = Driver::object(&g, 0);
            Driver::action(
                &mut g,
                Action::ActivateAbility {
                    object: phelddagrif,
                    ability: mtg_core::ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            target_opponent(&mut g, P3);
            Driver::pay(&mut g, &[1]);
            if conceded {
                on_the_stack(&mut g);
                g.concede(P3).unwrap();
            }
            resolve(&mut g, quantum);
            let hippos = holders(&g, "Hippo Token");
            if conceded {
                assert!(hippos.is_empty(), "{hippos:?}");
            } else {
                assert_eq!(hippos, [(P3, P3)]);
            }
            assert_eq!(
                g.current_keywords(phelddagrif)
                    .contains(&KeywordAbility::Trample),
                !conceded
            );
        }
    }
}

/// Whether seat 0 may announce `object` as the first target of card
/// `card`, read on a fork so the game itself is unchanged.
fn may_target(g: &Game, card: u32, object: ObjectId) -> bool {
    let mut fork = g.fork();
    Driver::cast(&mut fork, CardId(card));
    let d = Driver::request(&mut fork, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    d.index(&Candidate::Object { object }).is_some()
}

/// Whether `blocker` may block `attacker` in this block declaration.
fn may_block(d: &Decision<Rules>, blocker: ObjectId, attacker: ObjectId) -> bool {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("block shape")
    };
    let (Some(subject), Some(row)) = (
        d.index(&Candidate::Object { object: blocker }),
        d.index(&Candidate::Object { object: attacker }),
    ) else {
        return false;
    };
    slots
        .iter()
        .any(|s| s.subject == Some(subject) && s.allowed.contains(&row))
}

/// Pass priority until `player` declares attackers, attack `defender` with
/// `attacker`, and return the block declaration.
fn attack(
    g: &mut Game,
    player: PlayerId,
    attacker: ObjectId,
    defender: PlayerId,
) -> Decision<Rules> {
    for _ in 0..100 {
        let d = Driver::request(g, u64::MAX);
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers if d.player == player => d.attack(vec![(attacker, defender)]),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => return d,
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("no block declaration");
}

/// Hunted Horror's trigger gives seat 1, the announced opponent, two 3/3
/// green Centaurs with protection from black that seat 1 owns and
/// controls. CR 702.16b: black Murder cannot target them while red
/// Lightning Bolt can. CR 702.16c: black Typhoid Rats' deathtouch combat
/// damage to a blocking Centaur is prevented, so it survives undamaged.
/// CR 702.16e: on seat 1's turn black Vampire Nighthawk cannot block an
/// attacking Centaur while green Grizzly Bears can.
#[test]
fn hunted_horror_gives_protected_centaurs_to_the_target_opponent() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[HUNTED_HORROR],
            &[
                ("Hunted Horror", 0, true),
                ("Murder", 0, true),
                ("Lightning Bolt", 0, true),
                ("Typhoid Rats", 0, false),
                ("Vampire Nighthawk", 0, false),
                ("Grizzly Bears", 0, false),
                ("Grizzly Bears", 1, false),
                ("Swamp", 0, false),
                ("Swamp", 0, false),
            ],
        );
        let [rats, nighthawk, bears, theirs] = [3, 4, 5, 6].map(|i| Driver::object(&g, i));
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[7, 8]);
        target_opponent(&mut g, P1);
        resolve(&mut g, quantum);
        assert_eq!(holders(&g, "Centaur Token"), [(P1, P1), (P1, P1)]);
        assert_eq!(tokens(&g, P0, "Centaur Token"), 0);
        let centaurs: Vec<ObjectId> = g
            .state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card)
            })
            .map(|o| o.id)
            .collect();
        for &centaur in &centaurs {
            let c = g.characteristics(centaur).unwrap();
            assert_eq!((c.power, c.toughness), (Some(3.into()), Some(3.into())));
            assert_eq!(c.colors, vec![Color::G]);
            let protection: Vec<_> = g
                .current_keywords(centaur)
                .into_iter()
                .filter(|k| k.fixed_protection_color().is_some())
                .collect();
            assert_eq!(protection, [KeywordAbility::ProtectionFromBlack]);
            assert!(!may_target(&g, 1, centaur));
            assert!(may_target(&g, 2, centaur));
        }
        assert!(may_target(&g, 1, theirs));

        let d = attack(&mut g, P0, rats, P1);
        assert_eq!(d.player, P1);
        assert!(may_block(&d, centaurs[0], rats));
        g.respond(d.player, d.id, d.block(vec![(centaurs[0], rats)]))
            .unwrap();
        while g.state.rules.turn.step != TurnStep::PostcombatMain {
            Driver::pass(&mut g);
        }
        assert_eq!(
            g.zone(Driver::object(&g, 3)),
            Some(Zone::Graveyard { owner: P0 })
        );
        assert_eq!(g.zone(centaurs[0]), Some(Zone::Battlefield));
        assert_eq!(
            g.current(centaurs[0]).unwrap().marked_damage,
            Quantity::zero()
        );
        checked(&g);
        let d = attack(&mut g, P1, centaurs[0], P0);
        assert_eq!(d.player, P0);
        assert!(!may_block(&d, nighthawk, centaurs[0]));
        assert!(may_block(&d, bears, centaurs[0]));
        g.respond(d.player, d.id, d.block(vec![])).unwrap();
        checked(&g);
    }
}
