//! Player bindings in the shared condition reader (CR 102, 603.4,
//! 608.2h, 611.3a, 614.12).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::record;

const GIFT: &str = record!("1bd70be6-752c-4ecb-a3e8-2bacec4b94fc");
const GLADEMUSE: &str = record!("028f2c1d-9c1d-4ac3-adf4-644b5166502b");
const IMPACT: &str = record!("2bf65e7d-6d31-4ad6-93cd-623612d3175d");
const STONE: &str = record!("d0f06250-25a5-4003-8f3a-6d85ef32ea10");

fn board(definitions: impl IntoIterator<Item = Definition>) -> Board {
    let catalog = mtg_witness::catalog_defs(definitions);
    Board::from_catalog(catalog, "player-condition-bindings").seed([18; 32])
}

fn resolve(g: &mut Game, mut choose: impl FnMut(&Decision<Rules>) -> Answer) {
    for _ in 0..40 {
        let d = Driver::request(g, 1);
        let answer = if d.reason == Reason::Priority {
            if g.state.rules.stack.is_empty() {
                g.checked_recoverable();
                return;
            }
            default_answer(&d)
        } else {
            choose(&d)
        };
        g.reply(&d, answer);
    }
    panic!("resolution did not finish");
}

fn no_choice(d: &Decision<Rules>) -> Answer {
    panic!("unexpected decision: {d:?}");
}

fn priority(g: &mut Game, seat: PlayerId) {
    for _ in 0..4 {
        let d = Driver::request(g, 1);
        assert_eq!(d.reason, Reason::Priority);
        if d.player == seat {
            return;
        }
        Driver::pass(g);
    }
    panic!("{seat:?} did not receive priority");
}

fn pick_player(g: &mut Game, player: PlayerId) {
    let d = Driver::request(g, 1);
    assert!(matches!(d.reason, Reason::Targets { .. }));
    let answer = d.pick_one(&Candidate::Player { player }).unwrap();
    g.reply(&d, answer);
}

fn zone_size(g: &Game, zone: Zone) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == zone)
        .count()
}

#[test]
fn gift_compares_one_live_opponents_lands_to_yours() {
    // CR 305.1, 608.2h: each opponent's own lands, including unanimated
    // lands. Three opponents with one land apiece do not satisfy the test.
    for lands in [1, 3] {
        let b = board([mtg_witness::lower(GIFT)])
            .hand(0, "Gift of Estates")
            .battlefield_n(0, "Plains", 2)
            .battlefield(1, "Island")
            .battlefield(3, "Island")
            .battlefield_n(2, "Island", lands as usize);
        let hand = Zone::Hand { owner: PlayerId(0) };
        let plains_id = 5 + lands;
        let mut g = Game::new(b.library_card("Plains", 0).empty_libraries().prepare());
        let plains = g.obj(plains_id);
        g.play_spell(0).pay(&[1, 2]).to_priority();
        let mut searched = false;
        resolve(&mut g, |d| {
            assert_eq!(d.reason, Reason::SearchLibrary);
            assert!(!searched);
            searched = true;
            d.pick_one(&Candidate::Object { object: plains }).unwrap()
        });
        assert_eq!(searched, lands == 3);
        assert_eq!(zone_size(&g, hand), usize::from(searched));
    }
}

#[test]
fn glademuse_compares_the_recorded_casters_turn() {
    // CR 601.2, 603.4: replay the intervening test at both match and
    // resolution. Neither the Muse's controller nor the spell's target
    // substitutes for its caster.
    for caster in 0..3 {
        let player = PlayerId(caster);
        let mut g = Game::new(
            board([mtg_witness::lower(GLADEMUSE)])
                .battlefield(0, "Glademuse")
                .hand(caster, "Lightning Bolt")
                .battlefield(caster, "Mountain")
                .libraries("Island", 3)
                .prepare(),
        );
        priority(&mut g, player);
        Driver::cast(&mut g, CardId(1));
        pick_player(&mut g, PlayerId(3));
        Driver::pay(&mut g, &[2]);
        resolve(&mut g, no_choice);
        assert_eq!(
            zone_size(&g, Zone::Hand { owner: player }),
            usize::from(caster != 0)
        );
    }
}

#[test]
fn sudden_impact_reads_the_announced_players_current_hand() {
    // CR 402.3, 608.2b, 608.2h: the spell names the target's hand.
    for departs in [false, true] {
        let target = PlayerId(2);
        let mut g = Game::new(
            board([mtg_witness::lower(IMPACT)])
                .hand(0, "Sudden Impact")
                .battlefield_n(0, "Mountain", 4)
                .hand(2, "Island")
                .hand(2, "Island")
                .hand(3, "Forest")
                .life(target, 20.into())
                .empty_libraries()
                .prepare(),
        );
        Driver::cast(&mut g, CardId(0));
        pick_player(&mut g, target);
        Driver::pay(&mut g, &[1, 2, 3, 4]);
        if departs {
            g.concede(target).unwrap();
        }
        resolve(&mut g, no_choice);
        let expected = if departs { 20 } else { 18 };
        assert_eq!(g.state.rules.players[2].life, expected.into());
    }
}

#[test]
fn keening_stone_counts_the_target_graveyard_at_resolution() {
    // CR 404.1, 608.2h: the Bolt cast in response joins the target's
    // graveyard before the artifact ability reads the number of cards.
    let target = PlayerId(2);
    let graveyard = Zone::Graveyard { owner: target };
    let mut g = Game::new(
        board([mtg_witness::lower(STONE)])
            .battlefield(0, "Keening Stone")
            .battlefield_n(0, "Island", 5)
            .hand(2, "Lightning Bolt")
            .battlefield(2, "Mountain")
            .card("Forest", 2, 2, graveyard)
            .libraries("Plains", 3)
            .prepare(),
    );
    let object = g.obj(0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    pick_player(&mut g, target);
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    priority(&mut g, target);
    Driver::cast(&mut g, CardId(6));
    pick_player(&mut g, PlayerId(3));
    Driver::pay(&mut g, &[7]);
    resolve(&mut g, no_choice);
    assert_eq!(zone_size(&g, graveyard), 4);
}
