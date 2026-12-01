//! Locked activation quote and public funding observations across the cost migration.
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
use mtg_observe::action::{Composer, Step};
use mtg_observe::catalog::ObservationCatalog;

const EVANGEL: &str = record!("4a2fea39-99d6-4766-9f2c-0a63925349cb");
const LOGBOOK: &str = record!("d9356199-4ce3-44fa-9463-90fc134088f9");
const MIRROR_ENTITY: &str = record!("17e905ca-c0bd-473d-95a7-e180ba5fea43");
const HAWKER: &str = record!("215fd0b4-5817-4335-a0ed-1694e44bde41");

fn funding(game: &Game, index: u32) -> Option<(i32, u8, u8)> {
    let o = observation(game, 0);
    let d = o.decision.as_ref().unwrap();
    let object = game
        .handle_for(PlayerId(0), Driver::object(game, index))
        .unwrap();
    let action = d.index(&Candidate::Action {
        action: Action::ActivateAbility { object, ability: 0 },
    })? as usize;
    let Step::Choose(choices) = Composer::compose(d, &[], None).unwrap() else {
        panic!("expected priority options")
    };
    let catalog = ObservationCatalog::new(game.prepared.catalog.clone());
    let row = mtg_observe::encode(&catalog, &o, 0, &choices, false).unwrap();
    let masked = mtg_observe::encode(&catalog, &o, 0, &choices, true).unwrap();
    Some((
        row.cand[action][5],
        row.ptr_mask[action],
        masked.ptr_mask[action],
    ))
}

#[test]
fn activation_funding_projection_matches_shared_quotes() {
    let mut observed = Vec::new();
    for (with_helpers, with_forest, expected) in [
        (true, true, Some((1, 1, 1))),
        (true, false, None),
        (false, true, None),
    ] {
        let b = board(&[(EVANGEL, Some(Tiers::EXECUTES))]).permanent_or_hand(
            "Selesnya Evangel",
            0,
            0,
            false,
        );
        let b = if with_helpers {
            b.permanent_or_hand("Grizzly Bears", 0, 0, false)
        } else {
            b
        };
        let b = if with_forest {
            b.permanent_or_hand("Forest", 0, 0, false)
        } else {
            b
        };
        let mut g = Game::new(b.prepare());
        expect(&mut g, 0, Reason::Priority);
        let projection = funding(&g, 0);
        assert_eq!(projection, expected);
        observed.push((with_helpers, with_forest, projection));
    }

    let mut druid = Game::new(
        board(&[(QUAGMIRE_DRUID, Some(Tiers::EXECUTES))])
            .permanent_or_hand("Quagmire Druid", 0, 0, false)
            .permanent_or_hand("Glorious Anthem", 1, 1, false)
            .prepare(),
    );
    expect(&mut druid, 0, Reason::Priority);
    let unfunded = funding(&druid, 0);
    assert_eq!(unfunded, Some((0, 1, 0)));

    let mut g = Game::new(
        board(&[(LOGBOOK, None)])
            .permanent_or_hand("Tamiyo's Logbook", 0, 0, false)
            .permanent_or_hand("Darksteel Relic", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .libraries("Island", 4)
            .prepare(),
    );
    expect(&mut g, 0, Reason::Priority);
    let initial = funding(&g, 0);
    assert_eq!(initial, Some((2, 1, 1)));
    let logbook = Driver::object(&g, 0);
    Driver::action(&mut g, activate(logbook, 0));
    let payment = Driver::request(&mut g, u64::MAX);
    let Shape::Pay { cost, .. } = payment.shape else {
        panic!("expected the locked payment")
    };
    assert_eq!(cost.generic, 4.into());
    assert_eq!(cost.colored, [Color::U]);
    eprintln!(
        "ACTIVATION_FUNDING {:?}",
        (observed, unfunded, initial, cost)
    );

    let mut bounds = Vec::new();
    for restricted in [false, true] {
        let b = board(&[(MIRROR_ENTITY, None), (HAWKER, None)])
            .permanent_or_hand("Mirror Entity", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false);
        let b = if restricted {
            b.permanent_or_hand("Omen Hawker", 0, 0, false)
        } else {
            b
        };
        let mut g = Game::new(b.prepare());
        if restricted {
            let hawker = Driver::object(&g, 2);
            Driver::action(&mut g, Action::ActivateMana { object: hawker });
            expect(&mut g, 0, Reason::Priority);
        }
        let entity = Driver::object(&g, 0);
        Driver::action(&mut g, activate(entity, 0));
        expect(&mut g, 0, Reason::AnnounceX);
        let o = observation(&g, 0);
        let c = ObservationCatalog::new(g.prepared.catalog.clone());
        let bound = mtg_observe::number_bound(&c, &o);
        assert_eq!(bound, (!restricted).then_some(Quantity::from(1)));
        assert_eq!(
            o.view.players[0].restricted_mana.len(),
            if restricted { 2 } else { 0 }
        );
        bounds.push((restricted, bound));
    }
    eprintln!("ACTIVATION_NUMBER_BOUND {bounds:?}");
}
