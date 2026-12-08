//! COR-10: an effect never skips a recipient because of its card type
//! unless a rule reads that type. A card from any graveyard enters the
//! battlefield under the control of the player the effect names, whatever
//! its type (CR 110.2a, 400.3, 404.1); a land put there is not a land
//! played (CR 305.4) and an Aura is attached as it enters (CR 303.4f).
//! "Destroy target ... you control" destroys the announced permanent
//! (CR 109.5, 701.8). Every boundary replays at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! fixture {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Put target land card from a graveyard onto the battlefield under your
/// control."
const RESTORE: &str = fixture!("cf3165bf-1d59-4e63-8650-bbda119e6335");
/// "Put target artifact or creature card from a graveyard onto the
/// battlefield under your control. Shuffle Beacon of Unrest into its
/// owner's library."
const BEACON_OF_UNREST: &str = fixture!("aef874fa-93c0-4f86-8b0d-dc24ec51467d");
/// "Put target creature or enchantment card from an opponent's graveyard
/// onto the battlefield under your control. // Destroy each artifact,
/// creature, and enchantment with mana value X."
const CRIME_PUNISHMENT: &str = fixture!("c3df3574-c4da-415f-a56b-807ed8e41d73");
/// "III — Put target creature or planeswalker card from a graveyard onto
/// the battlefield under your control."
const ELDEST_REBORN: &str = fixture!("44ed4c0c-a012-4895-a547-b04150553bba");
/// "• Put target non-Dragon creature card from a graveyard onto the
/// battlefield under your control. You lose 2 life."
const JUNJI: &str = fixture!("78a48f4e-ba4c-4d8d-938a-9ddb342a885b");
/// "{B}: Destroy target artifact, creature, or land you control."
const RATS_OF_RATH: &str = fixture!("75458175-eeb1-4a6b-93d9-c744c93b3759");

/// "Enchant creature / Enchanted creature can't attack or block."
const PACIFISM: &str = fixture!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");

const CARDS: [&str; 6] = [
    RESTORE,
    BEACON_OF_UNREST,
    CRIME_PUNISHMENT,
    ELDEST_REBORN,
    JUNJI,
    RATS_OF_RATH,
];

const QUANTA: [u64; 2] = [1, u64::MAX];

#[track_caller]
fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("noncreature recipient witness failed to lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

/// Each consumer lowers whole, including Punishment and the Saga's other
/// chapters, at the executes tier.
#[test]
fn every_consumer_lowers_whole() {
    for raw in CARDS {
        let definition = lowered(raw);
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
    }
}

fn board() -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in CARDS.into_iter().chain([PACIFISM]) {
        catalog.definitions.push(lowered(raw));
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "noncreature-recipients")
        .step(TurnStep::PrecombatMain)
        .seed([7; 32])
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
    assert_recoverable(g.into());
}

/// Pass priority until the next decision that is not priority; `None` once
/// the stack is empty.
fn next_choice(g: &mut Game, quanta: u64) -> Option<Decision<Rules>> {
    for _ in 0..16 {
        let d = Driver::request(g, quanta);
        if d.reason != Reason::Priority {
            return Some(d);
        }
        if g.state.rules.stack.is_empty() {
            checked(g);
            return None;
        }
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap(),
        )
        .unwrap();
    }
    panic!("no boundary within 16 priority passes")
}

fn objects(g: &Game, cards: &[u32]) -> Vec<TargetEntity> {
    cards
        .iter()
        .map(|card| TargetEntity::Object {
            object: Driver::object(g, *card),
        })
        .collect()
}

/// The target decision that follows announcing `card`'s spell or ability.
fn targets(g: &mut Game) -> Decision<Rules> {
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    d
}

fn choose_targets(g: &mut Game, d: &Decision<Rules>, cards: &[u32]) {
    g.respond(d.player, d.id.clone(), d.entity_targets(objects(g, cards)))
        .unwrap();
}

fn zone(g: &Game, card: u32) -> Option<Zone> {
    g.zone(Driver::object(g, card))
}

fn controller(g: &Game, card: u32) -> PlayerId {
    g.current(Driver::object(g, card)).unwrap().controller
}

fn graveyard(seat: u8) -> Zone {
    Zone::Graveyard {
        owner: PlayerId(seat),
    }
}

/// Card 0 is Restore in seat 0's hand, 1-2 its Forests; card 3 is a Forest
/// in seat 1's graveyard and 4 Grizzly Bears in seat 1's graveyard.
fn restore() -> Game {
    Game::new(
        board()
            .permanent_or_hand("Restore", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .card("Forest", 1, 1, graveyard(1))
            .card("Grizzly Bears", 1, 1, graveyard(1))
            .libraries("Island", 4)
            .prepare(),
    )
}

/// CR 110.2a, 305.4, 404.1: Restore puts a land card from an opponent's
/// graveyard onto the battlefield under its caster's control; that is not
/// a land played this turn. The Bears are not a land card, so they are not
/// offered.
#[test]
fn restore_puts_an_opponents_land_card_under_your_control() {
    for quanta in QUANTA {
        let mut g = restore();
        let played = g.state.rules.turn.lands_played;
        Driver::cast(&mut g, CardId(0));
        let d = targets(&mut g);
        assert!(d.objects_offered().contains(&Driver::object(&g, 3)));
        assert!(!d.objects_offered().contains(&Driver::object(&g, 4)));
        choose_targets(&mut g, &d, &[3]);
        Driver::pay(&mut g, &[1, 2]);
        assert!(next_choice(&mut g, quanta).is_none());
        assert_eq!(zone(&g, 3), Some(Zone::Battlefield));
        assert_eq!(controller(&g, 3), PlayerId(0));
        assert_eq!(g.state.rules.turn.lands_played, played);
        assert_eq!(zone(&g, 4), Some(graveyard(1)));
    }
}

/// Card 0 is Crime // Punishment in seat 0's hand, 1 a Plains, 2 a Swamp
/// and 3-5 Islands; card 6 is Pacifism in seat 1's graveyard, 7 Pacifism in
/// seat 0's graveyard and 8 Grizzly Bears on seat 2's battlefield.
fn crime() -> Game {
    let mut board = board()
        .permanent_or_hand("Crime", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false);
    for _ in 0..3 {
        board = board.permanent_or_hand("Island", 0, 0, false);
    }
    Game::new(
        board
            .card("Pacifism", 1, 1, graveyard(1))
            .card("Pacifism", 0, 0, graveyard(0))
            .permanent_or_hand("Grizzly Bears", 2, 2, false)
            .libraries("Island", 4)
            .prepare(),
    )
}

/// CR 110.2a, 303.4f: Crime puts an Aura card from an opponent's graveyard
/// onto the battlefield under its caster's control, attached to a creature
/// that player chooses as it enters. A card in the caster's own graveyard
/// is not offered (CR 115.1, "an opponent's graveyard").
#[test]
fn crime_puts_an_opponents_aura_card_onto_the_battlefield_attached() {
    for quanta in QUANTA {
        let mut g = crime();
        Driver::cast(&mut g, CardId(0));
        let d = targets(&mut g);
        assert!(d.objects_offered().contains(&Driver::object(&g, 6)));
        assert!(!d.objects_offered().contains(&Driver::object(&g, 7)));
        choose_targets(&mut g, &d, &[6]);
        Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
        let d = next_choice(&mut g, quanta).expect("the Aura's attachment");
        assert_eq!(
            (d.player, &d.reason),
            (PlayerId(0), &Reason::EntryAttachment)
        );
        let bears = Driver::object(&g, 8);
        // The one allowed choice is the Bears; the slot's subject is the
        // entering Pacifism.
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!("{d:?}")
        };
        assert_eq!(slots[0].allowed, [0]);
        assert_eq!(d.candidates[0], Candidate::Object { object: bears });
        assert_eq!(
            d.candidates[1],
            Candidate::Object {
                object: Driver::object(&g, 6)
            }
        );
        checked(&g);
        g.respond(
            d.player,
            d.id.clone(),
            d.pick_one(&Candidate::Object { object: bears }).unwrap(),
        )
        .unwrap();
        assert!(next_choice(&mut g, quanta).is_none());
        assert_eq!(zone(&g, 6), Some(Zone::Battlefield));
        assert_eq!(controller(&g, 6), PlayerId(0));
        assert_eq!(
            g.current(Driver::object(&g, 6)).unwrap().attached_to,
            Some(AttachmentHost::Object(bears))
        );
        assert_eq!(zone(&g, 7), Some(graveyard(0)));
    }
}

/// Card 0 is Beacon of Unrest in seat 0's hand, 1-2 Swamps and 3-5
/// Islands; card 6 is Sol Ring in seat 1's graveyard and 7 a Forest there.
fn beacon() -> Game {
    let mut board = board()
        .permanent_or_hand("Beacon of Unrest", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false);
    for _ in 0..3 {
        board = board.permanent_or_hand("Island", 0, 0, false);
    }
    Game::new(
        board
            .card("Sol Ring", 1, 1, graveyard(1))
            .card("Forest", 1, 1, graveyard(1))
            .libraries("Island", 4)
            .prepare(),
    )
}

/// CR 110.2a, 404.1: Beacon puts an artifact card from an opponent's
/// graveyard onto the battlefield under its caster's control, then shuffles
/// itself into its owner's library. A land card is not offered.
#[test]
fn beacon_puts_an_opponents_artifact_card_under_your_control() {
    for quanta in QUANTA {
        let mut g = beacon();
        Driver::cast(&mut g, CardId(0));
        let d = targets(&mut g);
        assert!(d.objects_offered().contains(&Driver::object(&g, 6)));
        assert!(!d.objects_offered().contains(&Driver::object(&g, 7)));
        choose_targets(&mut g, &d, &[6]);
        Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
        assert!(next_choice(&mut g, quanta).is_none());
        assert_eq!(zone(&g, 6), Some(Zone::Battlefield));
        assert_eq!(controller(&g, 6), PlayerId(0));
        assert_eq!(zone(&g, 0), Some(Zone::Library { owner: PlayerId(0) }));
    }
}

/// Card 0 is Junji on seat 0's battlefield, 1 Murder in its hand and 2-4
/// Swamps; card 5 is Grizzly Bears in seat 1's graveyard.
fn junji() -> Game {
    Game::new(
        board()
            .permanent_or_hand("Junji, the Midnight Sky", 0, 0, false)
            .permanent_or_hand("Murder", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .card("Grizzly Bears", 1, 1, graveyard(1))
            .libraries("Island", 4)
            .prepare(),
    )
}

/// CR 110.2a, 404.1: when Junji dies, its second mode returns a non-Dragon
/// creature card from an opponent's graveyard under its controller's
/// control. Junji itself is a Dragon card in a graveyard and is not offered.
#[test]
fn junji_returns_a_non_dragon_creature_card_and_refuses_itself() {
    for quanta in QUANTA {
        let mut g = junji();
        Driver::cast(&mut g, CardId(1));
        let d = targets(&mut g);
        choose_targets(&mut g, &d, &[0]);
        Driver::pay(&mut g, &[2, 3, 4]);
        let d = next_choice(&mut g, quanta).expect("Junji's mode");
        assert_eq!(d.reason, Reason::ChooseModes, "{d:?}");
        checked(&g);
        let second = d.candidates[1].clone();
        g.respond(d.player, d.id.clone(), d.pick_one(&second).unwrap())
            .unwrap();
        let d = next_choice(&mut g, quanta).expect("the mode's target");
        assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
        assert!(d.objects_offered().contains(&Driver::object(&g, 5)));
        assert!(!d.objects_offered().contains(&Driver::object(&g, 0)));
        assert_eq!(zone(&g, 0), Some(graveyard(0)));
        choose_targets(&mut g, &d, &[5]);
        let life = g.state.rules.players[0].life.clone();
        assert!(next_choice(&mut g, quanta).is_none());
        assert_eq!(zone(&g, 5), Some(Zone::Battlefield));
        assert_eq!(controller(&g, 5), PlayerId(0));
        let mut expected = life;
        expected.subtract(&Quantity::from(2));
        assert_eq!(g.state.rules.players[0].life, expected);
    }
}

/// Card 0 is Rats of Rath and 1-2 Swamps on seat 0's battlefield; 3 its Sol
/// Ring, 4 its Grizzly Bears and 5 another Swamp; 6-8 are seat 1's Sol
/// Ring, Grizzly Bears and Forest.
fn rats() -> Game {
    Game::new(
        board()
            .permanent_or_hand("Rats of Rath", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Forest", 1, 1, false)
            .libraries("Island", 4)
            .prepare(),
    )
}

fn activate_rats(g: &mut Game) -> Decision<Rules> {
    let rats = Driver::object(g, 0);
    Driver::action(
        g,
        Action::ActivateAbility {
            object: rats,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    targets(g)
}

/// CR 109.5, 701.8: Rats of Rath destroys an artifact, a creature or a
/// land its controller controls.
#[test]
fn rats_destroy_your_own_artifact_creature_or_land() {
    for quanta in QUANTA {
        for (victim, owner) in [(3, 0), (4, 0), (5, 0)] {
            let mut g = rats();
            let d = activate_rats(&mut g);
            for own in [0, 3, 4, 5] {
                assert!(d.objects_offered().contains(&Driver::object(&g, own)));
            }
            choose_targets(&mut g, &d, &[victim]);
            Driver::pay(&mut g, &[1]);
            assert!(next_choice(&mut g, quanta).is_none());
            assert_eq!(zone(&g, victim), Some(graveyard(owner)));
            assert_eq!(zone(&g, 0), Some(Zone::Battlefield));
        }
    }
}

/// CR 109.5, 115.1: an opponent's artifact, creature or land is not a
/// legal target for "you control"; announcing one is refused and changes
/// nothing.
#[test]
fn rats_cannot_target_an_opponents_permanent() {
    for foreign in [6, 7, 8] {
        let mut g = rats();
        let d = activate_rats(&mut g);
        assert!(!d.objects_offered().contains(&Driver::object(&g, foreign)));
        let before = g.snapshot().unwrap();
        assert!(
            g.respond(
                d.player,
                d.id.clone(),
                d.entity_targets(objects(&g, &[foreign]))
            )
            .is_err()
        );
        assert_eq!(g.snapshot().unwrap(), before);
        checked(&g);
    }
}
