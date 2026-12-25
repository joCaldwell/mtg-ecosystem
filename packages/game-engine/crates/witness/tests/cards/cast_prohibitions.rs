//! CR 101.2, 205.4e, 305.1, 500.1, 514.2, 601.3, 604.1, 611.2c, 708.4, 712.8c, 716.3b: cast prohibitions.
use mtg_contracts::{
    CardKind, Color,
    kir::{Atom, PlayerAction, Pred, Tiers},
};
use mtg_core::testkit::*;
use mtg_witness::{exec, record, setup};

const DROMOKA: &str = record!("82cdd612-3322-4372-810f-1ff106ea8e6a");
const BARRACUDA: &str = record!("edfc0a46-414e-467d-9f27-e42d08ec127a");
const SILENCE: &str = record!("8aed54cb-d1bb-45ad-adbe-38e55d84ff31");
const STEEL_GOLEM: &str = record!("b5cd9c55-34ad-4e1f-92b2-527c9babc4d4");
const LLAWAN: &str = record!("55f9a9a2-2842-4555-8b54-03aebc8d6fb8");
const SWORDS: &str = record!("b1544f21-7e98-461b-aed5-e748b0168c52");
const MAULER: &str = record!("8d877ee9-1751-48a1-9f2f-02897dae153b");
const TWINS: &str = record!("105aea98-8eb9-4fb2-a0cb-7c7513317c5b");
const FLORAHEDRON: &str = record!("53542c79-a62a-4d6a-97db-5296e9c68302");
const BORROWER: &str = record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");
const RUINOUS_BLAST: &str = record!("978e0d87-3ff2-4a73-916c-ff0dc0ab2797");
const REBIRTH: &str = record!("8de8027b-072a-474b-b76b-dc49c417cc55");
const INFERNO: &str = record!("f5f0deb0-070a-45b6-9b81-0bc8143f3040");
const MOX_OPAL: &str = record!("de2440de-e948-4811-903c-0bbe376ff64d");

fn restricted_to(g: &Game, spells: Pred) -> Vec<bool> {
    (0..4)
        .map(|s| {
            g.player_restrictions(PlayerId(s))
                == [PlayerAction::Cast {
                    spells: spells.clone(),
                    from: None,
                    after: 0,
                }]
        })
        .collect()
}
fn restricted(g: &Game) -> Vec<bool> {
    restricted_to(g, Pred(vec![]))
}

#[test]
fn cast_prohibitions_turn_based_silence_and_filtered_spell_faces() {
    for raw in [DROMOKA, BARRACUDA, SILENCE, STEEL_GOLEM, LLAWAN] {
        mtg_witness::lower_tiers(raw, Tiers::EXECUTES);
    }

    // CR 205.4e: a legendary artifact doesn't allow a legendary sorcery, a legendary creature does.
    let mut g = setup(
        &[RUINOUS_BLAST, REBIRTH, INFERNO, MOX_OPAL],
        "0H Urza's Ruinous Blast; 0H Isamaru, Hound of Konda; 0B Mox Opal; 0B Plains*6; 1B Grizzly Bears; libs Island*8",
    );
    exec(
        &mut g,
        "chk can_cast 0=n; play 1 pay=3 check; recover; chk can_cast 0=y; play 0 pay=4,5,6,7,8 check; chk zone 9=E; chk zone 1=B; chk zone 2=B; chk zone 3=B",
    );

    // Dragonlord Dromoka: opponents can't cast on your turn (may still activate); exile lifts restriction.
    let mut cat = mtg_witness::catalog(&[DROMOKA, SWORDS]);
    Driver::add_damage_activation(
        cat.definitions
            .iter_mut()
            .find(|d| d.name == "Vampire Nighthawk")
            .unwrap(),
        1.into(),
    );
    let mut g = Board::from_catalog(cat, "cast-prohibitions")
        .battlefield(0, "Dragonlord Dromoka")
        .hand(0, "Lightning Bolt")
        .battlefield(0, "Mountain")
        .hand(0, "Swords to Plowshares")
        .battlefield(0, "Plains")
        .hand(1, "Lightning Bolt")
        .battlefield(1, "Mountain")
        .battlefield(1, "Vampire Nighthawk")
        .libraries("Island", 8)
        .seed([49; 32])
        .start();
    assert_eq!(restricted(&g), [false, true, true, true]);
    exec(
        &mut g,
        "recover; chk can_cast 1=y; play 1 t=p1 prio; recover; pass; chk reason=1:Priority; chk can_cast 5=n; chk can_act 7=y; settle; play 3 t=0 check; chk zone 0=E",
    );
    assert_eq!(restricted(&g), [false; 4]);
    exec(&mut g, "pass; chk can_cast 5=y");

    // Tidal Barracuda: forbids opp normal & face-down on P0's turn, grants flash in P1's upkeep.
    let mut g = setup(
        &[BARRACUDA, MAULER],
        "any; seed=49; 0B Tidal Barracuda; 0H Grizzly Bears; 0B Forest; 1H Grizzly Bears; 1H Sagu Mauler; 1B Forest*3; libs Island*8",
    );
    assert_eq!(restricted(&g), [false, true, true, true]);
    exec(
        &mut g,
        "pass; chk reason=1:Priority; chk can_cast 3=n; chk can_cast_down 4=n",
    );
    exec(&mut g, "to_turn 1; chk step=Upkeep");
    assert_eq!(restricted(&g), [false; 4]);
    exec(&mut g, "chk can_cast 3=y; play 3; recover; chk zone 3=B");
    exec(
        &mut g,
        "pass 3; chk reason=0:Priority; chk step=Upkeep; chk can_cast 1=y",
    );

    // Silence: already-stacked Bolt resolves; all opponents forbidden rest of turn, restored next turn.
    let mut g = setup(
        &[SILENCE],
        "any; seed=49; 0H Silence; 0B Plains; 0H Lightning Bolt; 0B Mountain; 1H Lightning Bolt*2; 1B Mountain*2; 2H Lightning Bolt; 2B Mountain; 3H Lightning Bolt; 3B Mountain; libs Island*8",
    );
    exec(
        &mut g,
        "pass; play 4 t=p0 prio; pass 3; play 0 prio; pass 4; req; chk zone 0=G0; chk stack=1; recover",
    );
    assert_eq!(restricted(&g), [false, true, true, true]);
    exec(
        &mut g,
        "chk can_cast 2=y; pass; chk can_cast 5=n; pass; chk can_cast 8=n; pass; chk can_cast 10=n; pass; req; chk stack=0; chk life 0=37; chk zone 4=G1",
    );
    exec(&mut g, "to_turn 1; chk step=Upkeep");
    assert_eq!(restricted(&g), [false; 4]);
    exec(
        &mut g,
        "chk can_cast 5=y; pass; chk can_cast 8=y; pass; chk can_cast 10=y; pass; chk can_cast 2=y",
    );

    // Steel Golem: blocks creature spells (incl. face-down/MDFC front/Adventure front), allows Bolt, Adventure back, MDFC land back.
    let mut g = setup(
        &[STEEL_GOLEM, TWINS, FLORAHEDRON, MAULER],
        "any; seed=49; 0B Steel Golem; 0H Grizzly Bears; 0H Twining Twins; 0H Tangled Florahedron; 0H Sagu Mauler; 0H Lightning Bolt; 0B Plains; 0B Island*2; 0B Forest*2; 0B Mountain; libs Island*8",
    );
    assert_eq!(
        restricted_to(
            &g,
            Pred(vec![Atom::Type {
                kind: CardKind::Creature
            }])
        ),
        [true, false, false, false]
    );
    exec(
        &mut g,
        "chk can_cast 1=n; chk can_cast 2=n; chk can_cast 3=n; chk can_cast_down 4=n; chk can_cast 5=y; chk can_cast_back 2=y",
    );
    assert!(
        g.next_test_decision()
            .index(&Candidate::Action {
                action: Action::PlayLandBackFace {
                    object: g.obj(3),
                    under: None
                }
            })
            .is_some()
    );
    exec(
        &mut g,
        "land_back 3; req; recover; chk zone 3=B; cast_back 2; t 0; pay; recover; settle; chk zone 0=E; chk zone 2=E; chk can_cast 1=y",
    );
    assert_eq!(restricted(&g), [false; 4]);

    // Llawan: blocks opponents' blue creature spells, allows green creatures & blue Adventure back face; bouncing lifts restriction.
    let mut g = setup(
        &[LLAWAN, BORROWER],
        "any; seed=49; 0B Llawan, Cephalid Empress; 0H Storm Crow; 0B Island*2; 1H Storm Crow; 1H Brazen Borrower; 1H Grizzly Bears; 1B Island*3; 1B Forest*2; libs Island*8",
    );
    assert_eq!(
        restricted_to(
            &g,
            Pred(vec![
                Atom::Type {
                    kind: CardKind::Creature
                },
                Atom::Color { color: Color::U }
            ])
        ),
        [false, true, true, true]
    );
    exec(
        &mut g,
        "chk can_cast 1=y; to_main 1; chk can_cast 4=n; chk can_cast 5=n; chk can_cast 6=y; chk can_cast_back 5=y; cast_back 5; t 0; pay; recover; settle; chk zone 0=H0; chk can_cast 4=y",
    );
    assert_eq!(restricted(&g), [false; 4]);
}
