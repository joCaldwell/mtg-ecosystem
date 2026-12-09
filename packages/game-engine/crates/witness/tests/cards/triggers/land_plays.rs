//! CR 116.2a, 305.4 and 603.2: playing a land is its own event; a land an
//! effect puts onto the battlefield isn't played. Glossary "Play" 2: playing
//! a card is playing it as a land or casting it, and a cast copy of a card
//! is not a card (CR 108.2, 707.12).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const HORN_OF_GREED: &str = record!("b8181d53-1954-4f46-8670-8696440208e8");
const DIRTCOWL_WURM: &str = record!("608293f1-34aa-4e55-8389-73f975858de6");
const BURGEONING: &str = record!("88cf4c1a-5863-45fc-b76d-7ad33b175b2b");
const CITY_OF_TRAITORS: &str = record!("f161111d-9747-47b3-bb10-3c8bded32e21");
const PROSPER: &str = record!("1e9b0fd6-5aae-401a-8df5-d94ce6442696");
const PIA_NALAAR: &str = record!("65d4ebdb-8757-4e5e-9411-d78597e20d57");
const RECKLESS_IMPULSE: &str = record!("584cf0fd-112a-4ca6-9c0e-1f3228a7d325");
const ISOCHRON_SCEPTER: &str = record!("ddd649f4-dbaf-48ec-8ff7-95581257772d");

/// Answer until the stack and pending triggers are empty: pass, accept,
/// cast an offered copy, order triggers as offered, target seat 1, finish
/// and spend nothing on a free payment, and pick `pick` for any other
/// choice.
fn resolve(g: &mut Game, pick: ObjectId) {
    for _ in 0..64 {
        let d = Driver::request(g, u64::MAX);
        if g.state.rules.stack.is_empty()
            && g.state.rules.pending_triggers.is_empty()
            && matches!(g.state.rules.frame, Frame::Priority)
        {
            return;
        }
        let cast = d.candidates.iter().find_map(|c| match c {
            Candidate::Action {
                action: action @ Action::Cast { .. },
            } => Some(action.clone()),
            _ => None,
        });
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::OptionalEffect => match cast {
                Some(action) => d.pick_one(&Candidate::Action { action }).unwrap(),
                None => d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            },
            Reason::OrderTriggers => {
                checked(g);
                Answer::Order {
                    order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
                }
            }
            Reason::Targets { .. } => d.entity_targets(vec![TargetEntity::Player {
                player: PlayerId(1),
            }]),
            Reason::Mana { .. } => Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            },
            Reason::SpendMana { .. } => Answer::Pay {
                pay: PayAnswer::Spend {
                    unrestricted: Default::default(),
                },
            },
            _ => d.pick_one(&Candidate::Object { object: pick }).unwrap(),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the stack never emptied");
}

/// Seat 0 plays City of Traitors. Seat 1's Horn of Greed has seat 0 draw,
/// seat 1's Dirtcowl Wurm grows, seat 0's own Wurm doesn't, seat 0's other
/// City is sacrificed while the played City ignores its own play, and seat
/// 1's Burgeoning puts seat 1's Forest onto the battlefield, which neither
/// Horn nor seat 0's Wurm sees as played.
#[test]
fn a_land_play_triggers_but_a_land_put_onto_the_battlefield_does_not() {
    let mut g = Game::new(prepare(
        board(
            &[HORN_OF_GREED, DIRTCOWL_WURM, BURGEONING, CITY_OF_TRAITORS],
            TurnStep::PrecombatMain,
        )
        .permanent_or_hand("Horn of Greed", 1, 1, false)
        .permanent_or_hand("Dirtcowl Wurm", 1, 1, false)
        .permanent_or_hand("Dirtcowl Wurm", 0, 0, false)
        .permanent_or_hand("Burgeoning", 1, 1, false)
        .permanent_or_hand("City of Traitors", 0, 0, true)
        .permanent_or_hand("Forest", 1, 1, true)
        .permanent_or_hand("City of Traitors", 0, 0, false),
    ));
    let (theirs, ours) = (Driver::object(&g, 1), Driver::object(&g, 2));
    let (played, put, city) = (
        Driver::object(&g, 4),
        Driver::object(&g, 5),
        Driver::object(&g, 6),
    );
    Driver::action(&mut g, Action::PlayLand { object: played });
    resolve(&mut g, put);
    checked(&g);
    let on_battlefield = |g: &Game, card| {
        g.state
            .rules
            .objects
            .values()
            .any(|o| o.id.card == card && o.zone == Zone::Battlefield)
    };
    assert!(on_battlefield(&g, played.card) && on_battlefield(&g, put.card));
    assert!(!on_battlefield(&g, city.card));
    assert_eq!((hand(&g, 0), hand(&g, 1)), (1, 0));
    assert_eq!(g.current(theirs).unwrap().plus_one_counters, 1.into());
    assert_eq!(g.current(ours).unwrap().plus_one_counters, 0.into());
}

/// Seat 0's Prosper, Tome-Bound ("Whenever you play a card from exile") and
/// Pia Nalaar ("Whenever you play a land from exile or cast a spell from
/// exile"). Reckless Impulse and Isochron Scepter cast from hand trigger
/// neither. Its exiled Forest played and Lightning Bolt cast trigger both.
/// The Scepter's copy of a Bolt, cast from exile, is a spell and not a card:
/// Pia makes a Thopter and Prosper no Treasure.
#[test]
fn a_card_played_from_exile_triggers_but_a_cast_copy_is_not_a_card() {
    // 0 Prosper, 1 Pia, 2 Reckless Impulse, 3 Isochron Scepter, 4 Lightning
    // Bolt, 5-11 Mountain, 12 Forest (top), 13 Lightning Bolt.
    let mut b = board(
        &[PROSPER, PIA_NALAAR, RECKLESS_IMPULSE, ISOCHRON_SCEPTER],
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("Prosper, Tome-Bound", 0, 0, false)
    .permanent_or_hand("Pia Nalaar, Consul of Revival", 0, 0, false)
    .permanent_or_hand("Reckless Impulse", 0, 0, true)
    .permanent_or_hand("Isochron Scepter", 0, 0, true)
    .permanent_or_hand("Lightning Bolt", 0, 0, true);
    for _ in 0..7 {
        b = b.permanent_or_hand("Mountain", 0, 0, false);
    }
    let b = b
        .library_card("Forest", 0)
        .library_card("Lightning Bolt", 0);
    let mut g = Game::new(prepare(b));
    let made = |g: &Game| {
        let count = |name: &str| {
            g.state
                .rules
                .objects
                .values()
                .filter(|o| {
                    o.zone == Zone::Battlefield
                        && g.state.rules.tokens.contains_key(&o.id.card)
                        && g.copiable_definition(o.id).is_ok_and(|d| d.name == name)
                })
                .count()
        };
        (count("Treasure Token"), count("Thopter Token"))
    };
    let imprint = Driver::object(&g, 4);
    Driver::cast(&mut g, CardId(2));
    Driver::pay(&mut g, &[5, 6]);
    resolve(&mut g, imprint);
    assert_eq!(made(&g), (0, 0));

    let forest = Driver::object(&g, 12);
    Driver::action(&mut g, Action::PlayLand { object: forest });
    resolve(&mut g, imprint);
    Driver::cast(&mut g, CardId(13));
    let d = Driver::request(&mut g, u64::MAX);
    let answer = d.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(&mut g, &[7]);
    resolve(&mut g, imprint);
    assert_eq!(made(&g), (2, 2));

    Driver::cast(&mut g, CardId(3));
    Driver::pay(&mut g, &[8, 9]);
    resolve(&mut g, imprint);
    let scepter = Driver::object(&g, 3);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: scepter,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[10, 11]);
    resolve(&mut g, imprint);
    checked(&g);
    assert_eq!(made(&g), (2, 3));
}
