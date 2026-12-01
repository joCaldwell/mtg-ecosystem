//! Casting cards while an instruction resolves (CR 608.2g, 601.2a-i), without
//! paying their mana costs (CR 118.9, 107.3b), and the "if that spell would
//! be put into your graveyard, exile it instead" rider on such a cast
//! (CR 614.1a), from pinned Oracle text. Every finished resolution replays in
//! all trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const RISHKARS_EXPERTISE: &str = r7!("97407cd0-2bd2-4074-94d3-4ec3d243fa78");
const GOBLIN_DARK_DWELLERS: &str = r7!("bab0ab8d-74d2-49a3-b258-b93d19925d99");
const TORRENTIAL_GEARHULK: &str = r7!("a6395447-677d-4c39-8eda-2d57e527c94e");
const ETALI_PRIMAL_STORM: &str = r7!("078def07-ae5d-4591-8db6-d156834aab97");
const MIND_SPRING: &str = r7!("3428287b-cfd5-45bc-b5f9-1e3f5a425a68");
const DILUVIAN_PRIMORDIAL: &str = r7!("f21ce158-2925-4658-ab7b-b73718d31965");
const IMPULSIVITY: &str = r7!("02b6900b-219f-4832-8f93-6ef27ee76c0c");
const ASSAULT_BATTERY: &str =
    include_str!("../../../../tests/fixtures/cards/fcdeb83f-531c-4087-9254-7f19eb065f00.json");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn board() -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        RISHKARS_EXPERTISE,
        GOBLIN_DARK_DWELLERS,
        TORRENTIAL_GEARHULK,
        ETALI_PRIMAL_STORM,
        MIND_SPRING,
    ] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("resolution cast witness failed to lower: {result:?}");
        };
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog.definitions.push(*definition);
    }
    let result = mtg_witness::compile_pinned(ASSAULT_BATTERY);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("split witness failed to lower: {result:?}");
    };
    catalog.definitions.push(*definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "resolution-cast")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([13; 32])
}

/// State validation and an exact snapshot round trip.
fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
}

/// Pass priority until a choice other than priority is asked.
fn next_choice(g: &mut Game) -> Decision<Rules> {
    for _ in 0..24 {
        let d = Driver::request(g, 1);
        if d.reason != Reason::Priority {
            checked(g);
            return d;
        }
        assert!(
            !g.state.rules.stack.is_empty(),
            "stack emptied before a choice"
        );
        Driver::pass(g);
    }
    panic!("no resolution choice");
}

/// Resolve to an empty stack, then prove replay from the journal.
fn settle(g: &mut Game) {
    for _ in 0..24 {
        let d = Driver::request(g, 1);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            checked(g);
            assert_recoverable((&*g).into());
            return;
        }
        Driver::pass(g);
    }
    panic!("no empty-stack priority");
}

/// The front faces offered for casting.
fn casts(d: &Decision<Rules>) -> Vec<ObjectId> {
    d.candidates
        .iter()
        .filter_map(|candidate| match candidate {
            Candidate::Action {
                action: Action::Cast { card },
            } => Some(*card),
            _ => None,
        })
        .collect()
}

fn objects(d: &Decision<Rules>) -> Vec<ObjectId> {
    d.candidates
        .iter()
        .filter_map(|candidate| match candidate {
            Candidate::Object { object } => Some(*object),
            _ => None,
        })
        .collect()
}

fn zone(g: &Game, card: u32) -> Zone {
    g.zone(Driver::object(g, card)).unwrap()
}

fn hand(g: &Game, player: PlayerId) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: player })
        .count()
}

fn life_after(g: &Game, player: PlayerId, damage: i64) -> Quantity {
    let mut expected = g.state.rules.players[player.0 as usize].life.clone();
    expected.subtract(&damage.into());
    expected
}

/// The resolution offer: Decline plus exactly `offered`.
fn offer(g: &mut Game, offered: &[u32]) -> Decision<Rules> {
    let d = next_choice(g);
    assert_eq!(
        (d.player, &d.reason),
        (P0, &Reason::OptionalEffect),
        "{d:?}"
    );
    assert!(d.candidates.contains(&Candidate::Flag {
        flag: Flag::Decline
    }));
    let expected: Vec<_> = offered
        .iter()
        .map(|&card| Driver::object(g, card))
        .collect();
    assert_eq!(casts(&d), expected);
    d
}

fn bolt_player(g: &mut Game, player: PlayerId) {
    let d = next_choice(g);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let answer = d.entity_targets(vec![TargetEntity::Player { player }]);
    g.respond(d.player, d.id, answer).unwrap();
    free(g);
}

/// CR 601.2g-h: the payment step still opens, for a total cost of zero.
fn free(g: &mut Game) {
    let d = Driver::request(g, 1);
    assert_eq!(d.reason, Reason::Mana { source: None }, "{d:?}");
    let Shape::Pay { cost, .. } = &d.shape else {
        panic!("{d:?}");
    };
    assert!(
        cost.generic == Quantity::zero() && cost.colored.is_empty(),
        "{cost:?}"
    );
    Driver::pay(g, &[]);
}

/// Cards 0 Rishkar's Expertise, 1-6 Forest, 7 Grizzly Bears, then `hand`
/// from card 8, then four Islands in each library.
fn expertise(hand: &[&str]) -> Game {
    let mut b = board().permanent_or_hand("Rishkar's Expertise", 0, 0, true);
    for _ in 0..6 {
        b = b.permanent_or_hand("Forest", 0, 0, false);
    }
    b = b.permanent_or_hand("Grizzly Bears", 0, 0, false);
    for name in hand {
        b = b.permanent_or_hand(name, 0, 0, true);
    }
    let mut g = Game::new(b.libraries("Island", 4).prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    g
}

/// Rishkar's Expertise draws two for the Bears, then offers only Lightning
/// Bolt: Colossal Dreadmaw's mana value is 6 and the drawn Islands have no
/// spell. Bolt is cast for free above nothing, since the Expertise has
/// finished resolving, and deals 3 (CR 608.2g, 118.9).
#[test]
fn rishkars_expertise_casts_one_hand_spell_without_paying() {
    let mut g = expertise(&["Lightning Bolt", "Colossal Dreadmaw"]);
    let expected = life_after(&g, P1, 3);
    let d = offer(&mut g, &[8]);
    assert_eq!(hand(&g, P0), 4);
    let bolt = Driver::object(&g, 8);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Action {
            action: Action::Cast { card: bolt },
        })
        .unwrap(),
    )
    .unwrap();
    bolt_player(&mut g, P1);
    let d = Driver::request(&mut g, 1);
    assert_eq!(d.reason, Reason::Priority);
    assert_eq!(
        g.state.rules.stack.len(),
        1,
        "only Bolt remains on the stack"
    );
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, expected);
    assert_eq!(zone(&g, 8), Zone::Graveyard { owner: P0 });
    assert_eq!(zone(&g, 9), Zone::Hand { owner: P0 });
}

#[test]
fn synthetic_permission_cast_records_only_the_completed_cast() {
    // CR 707.12, 608.2g, 601.2: this proves ordinary cast completion from a
    // resolution permission. The producer of the exiled card here is a
    // move, so the witness does not require a linked imprint or card copy.
    use mtg_contracts::kir::{Destination, Node, PlayAction, Pred, ResultZone, SetExpr, Verb};
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let mut permission = catalog
        .definitions
        .iter()
        .find(|definition| definition.name == "Lightning Bolt")
        .unwrap()
        .clone();
    permission.name = "Synthetic Cast Permission".into();
    permission.oracle_id = "b65cd20e-3ed5-4be4-9b77-f7c539d00862".into();
    let program = permission.spell.as_mut().unwrap();
    program.targets = vec![TargetSpec::new(0, "0", TargetDomain::OwnGraveyardCard)];
    program.instructions = vec![Instruction::Kernel {
        source_block: 0,
        node: Node::Seq(vec![
            Node::Do(Verb::Move {
                what: SetExpr::target(0),
                to: Destination::Exile,
            }),
            Node::Do(Verb::Play {
                what: SetExpr::LiveResult {
                    step: 0,
                    zone: ResultZone::Exile,
                    filter: Pred::default(),
                },
                action: PlayAction::Cast,
                without_mana_cost: true,
                any_number: false,
                graveyard_exile: false,
            }),
        ]),
    }];
    permission.source_labels = None;
    permission.capabilities = permission.requirements();
    assert_eq!(definition_tiers(&permission).unwrap(), Tiers::EXECUTES);
    catalog.definitions.push(permission);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut g = Game::new(
        Board::new(catalog, "synthetic-permission")
            .seats(2)
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Synthetic Cast Permission", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .card("Lightning Bolt", 0, 0, Zone::Graveyard { owner: P0 })
            .libraries("Island", 4)
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    let target = Driver::object(&g, 2);
    Driver::pick_object(&mut g, target);
    Driver::pay(&mut g, &[1]);
    let decision = offer(&mut g, &[2]);
    let bolt = Driver::object(&g, 2);
    assert_eq!(zone(&g, 2), Zone::Exile);
    let before = g.state.rules.history.records.len();
    g.respond(
        decision.player,
        decision.id,
        decision
            .pick_one(&Candidate::Action {
                action: Action::Cast { card: bolt },
            })
            .unwrap(),
    )
    .unwrap();
    let target = next_choice(&mut g);
    assert_eq!(g.state.rules.history.records.len(), before);
    g.respond(
        target.player,
        target.id,
        target.entity_targets(vec![TargetEntity::Player { player: P1 }]),
    )
    .unwrap();
    free(&mut g);
    let expected = life_after(&g, P1, 3);
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    let cast = g.state.rules.stack.last().unwrap();
    assert_eq!(cast.source.unwrap().card, bolt.card);
    let ledger = serde_json::to_value(&g.state.rules.history.records).unwrap();
    assert!(ledger.as_array().unwrap().iter().any(|row| {
        row["id"]["cast"] == serde_json::json!(cast.id)
            && row["fact"]["cast"]["from"] == serde_json::json!(Zone::Exile)
            && row["fact"]["cast"]["spent"] == serde_json::json!({})
    }));
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, expected);
}

/// Each half of Assault // Battery is a spell with mana value 5 or less,
/// so both are offered (CR 601.3e, 709.3a). Battery is cast for free and
/// makes a 3/3 Elephant.
#[test]
fn rishkars_expertise_offers_each_half_of_a_split_card() {
    let mut g = expertise(&["Assault"]);
    let battlefield = |g: &Game| {
        g.state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == Zone::Battlefield)
            .count()
    };
    let before = battlefield(&g);
    let d = offer(&mut g, &[8]);
    let card = Driver::object(&g, 8);
    let back = Candidate::Action {
        action: Action::CastBackFace { card },
    };
    assert!(d.candidates.contains(&back));
    g.respond(d.player, d.id, d.pick_one(&back).unwrap())
        .unwrap();
    free(&mut g);
    settle(&mut g);
    assert_eq!(zone(&g, 8), Zone::Graveyard { owner: P0 });
    assert_eq!(battlefield(&g), before + 1);
}

/// Declining leaves the hand spell in hand.
#[test]
fn rishkars_expertise_may_decline_the_cast() {
    let mut g = expertise(&["Lightning Bolt"]);
    let d = offer(&mut g, &[8]);
    let answer = d
        .pick_one(&Candidate::Flag {
            flag: Flag::Decline,
        })
        .unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    settle(&mut g);
    assert_eq!(zone(&g, 8), Zone::Hand { owner: P0 });
    assert_eq!(hand(&g, P0), 3);
}

/// Mind Spring cast without paying its mana cost has X = 0 and draws
/// nothing (CR 107.3b).
#[test]
fn a_free_x_spell_has_x_zero() {
    let mut g = expertise(&["Mind Spring"]);
    let d = offer(&mut g, &[8]);
    let spring = Driver::object(&g, 8);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Action {
            action: Action::Cast { card: spring },
        })
        .unwrap(),
    )
    .unwrap();
    free(&mut g);
    settle(&mut g);
    assert_eq!(zone(&g, 8), Zone::Graveyard { owner: P0 });
    assert_eq!(
        hand(&g, P0),
        2,
        "the two Islands drawn by the Expertise only"
    );
}

/// Cards 0 `creature` in hand, then `lands`, then the graveyard cards from
/// the next id, then a Grizzly Bears for the opponent and four Islands in
/// each library.
fn enters(creature: &str, land: &str, lands: u32, graveyard: &[&str]) -> Game {
    let mut b = board().permanent_or_hand(creature, 0, 0, true);
    for _ in 0..lands {
        b = b.permanent_or_hand(land, 0, 0, false);
    }
    for name in graveyard {
        b = b.card(name, 0, 0, Zone::Graveyard { owner: P0 });
    }
    let b = b
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .libraries("Island", 4);
    let mut g = Game::new(b.prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &(1..=lands).collect::<Vec<_>>());
    g
}

/// The enter trigger announces one target among exactly `legal` cards in
/// your graveyard (CR 601.2c, 603.3d).
fn announce_graveyard_target(g: &mut Game, legal: &[u32], pick: u32) -> ObjectId {
    let d = next_choice(g);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let expected: Vec<_> = legal.iter().map(|&card| Driver::object(g, card)).collect();
    assert_eq!(objects(&d), expected);
    let target = Driver::object(g, pick);
    Driver::pick_object(g, target);
    target
}

/// Goblin Dark-Dwellers targets Lightning Bolt in your graveyard (Murder's
/// mana value is 3 too, Grizzly Bears is no instant or sorcery), casts it
/// for free, and the resolved Bolt is exiled instead (CR 614.1a).
#[test]
fn goblin_dark_dwellers_casts_a_graveyard_spell_and_exiles_it() {
    // 0 Dark-Dwellers, 1-5 Mountain, 6 Bolt, 7 Murder, 8 Bears (graveyard).
    let mut g = enters(
        "Goblin Dark-Dwellers",
        "Mountain",
        5,
        &["Lightning Bolt", "Murder", "Grizzly Bears"],
    );
    let expected = life_after(&g, P1, 3);
    let bolt = announce_graveyard_target(&mut g, &[6, 7], 6);
    let d = offer(&mut g, &[6]);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Action {
            action: Action::Cast { card: bolt },
        })
        .unwrap(),
    )
    .unwrap();
    bolt_player(&mut g, P1);
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, expected);
    assert_eq!(zone(&g, 6), Zone::Exile);
    assert_eq!(zone(&g, 7), Zone::Graveyard { owner: P0 });
}

/// Declining leaves the target in the graveyard; nothing is exiled.
#[test]
fn goblin_dark_dwellers_may_decline() {
    let mut g = enters("Goblin Dark-Dwellers", "Mountain", 5, &["Lightning Bolt"]);
    announce_graveyard_target(&mut g, &[6], 6);
    let d = offer(&mut g, &[6]);
    let answer = d
        .pick_one(&Candidate::Flag {
            flag: Flag::Decline,
        })
        .unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    settle(&mut g);
    assert_eq!(zone(&g, 6), Zone::Graveyard { owner: P0 });
}

/// Torrential Gearhulk targets only the instant: Unsummon returns the
/// opponent's Grizzly Bears and is exiled instead of going to the graveyard;
/// the sorcery Sign in Blood is never a legal target.
#[test]
fn torrential_gearhulk_casts_an_instant_and_exiles_it() {
    // 0 Gearhulk, 1-6 Island, 7 Unsummon, 8 Sign in Blood, 9 opposing Bears.
    let mut g = enters(
        "Torrential Gearhulk",
        "Island",
        6,
        &["Unsummon", "Sign in Blood"],
    );
    let unsummon = announce_graveyard_target(&mut g, &[7], 7);
    let d = offer(&mut g, &[7]);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Action {
            action: Action::Cast { card: unsummon },
        })
        .unwrap(),
    )
    .unwrap();
    let d = next_choice(&mut g);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let bears = Driver::object(&g, 9);
    Driver::pick_object(&mut g, bears);
    free(&mut g);
    settle(&mut g);
    assert_eq!(zone(&g, 9), Zone::Hand { owner: P1 });
    assert_eq!(zone(&g, 7), Zone::Exile);
    assert_eq!(zone(&g, 8), Zone::Graveyard { owner: P0 });
}

/// Interaction: Rishkar's Expertise casts Goblin Dark-Dwellers from hand for
/// free; the creature resolves and its enter trigger casts Lightning Bolt
/// from the graveyard, which is then exiled. Each free cast is a separate
/// 608.2g cast with its own departure.
#[test]
fn expertise_casts_dark_dwellers_which_casts_bolt() {
    // 0 Expertise, 1-6 Forest, 7 Bears, 8 Dark-Dwellers, 9 Bolt (graveyard).
    let mut b = board().permanent_or_hand("Rishkar's Expertise", 0, 0, true);
    for _ in 0..6 {
        b = b.permanent_or_hand("Forest", 0, 0, false);
    }
    let b = b
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Goblin Dark-Dwellers", 0, 0, true)
        .card("Lightning Bolt", 0, 0, Zone::Graveyard { owner: P0 })
        .libraries("Island", 4);
    let mut g = Game::new(b.prepare());
    let expected = life_after(&g, P1, 3);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    let d = offer(&mut g, &[8]);
    let dwellers = Driver::object(&g, 8);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Action {
            action: Action::Cast { card: dwellers },
        })
        .unwrap(),
    )
    .unwrap();
    free(&mut g);
    let bolt = announce_graveyard_target(&mut g, &[9], 9);
    assert_eq!(zone(&g, 8), Zone::Battlefield);
    let d = offer(&mut g, &[9]);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Action {
            action: Action::Cast { card: bolt },
        })
        .unwrap(),
    )
    .unwrap();
    bolt_player(&mut g, P1);
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, expected);
    assert_eq!(zone(&g, 9), Zone::Exile);
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
}

/// Casting from another player's graveyard is not admitted, so neither
/// neighbour compiles (CR 608.2g with an opponent's card).
#[test]
fn casts_from_other_graveyards_reject_by_name() {
    for raw in [DILUVIAN_PRIMORDIAL, IMPULSIVITY] {
        let mtg_compiler::CompileResult::Unsupported { reason, .. } =
            mtg_witness::compile_pinned(raw)
        else {
            panic!("an other-graveyard cast lowered");
        };
        assert_eq!(
            reason.to_string(),
            "account:vocabulary:effect=create-replacement"
        );
    }
}

/// Cards 0 Etali, Primal Storm, 1 Grizzly Bears for the opponent, then the
/// top of your library (2) and of theirs (3), above four Islands each.
/// Etali attacks; its trigger exiles both top cards (CR 406.3).
fn etali(yours: &str, theirs: &str) -> Game {
    let b = board()
        .step(TurnStep::BeginningCombat)
        .permanent_or_hand("Etali, Primal Storm", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .library_card(yours, 0)
        .library_card(theirs, 1)
        .libraries("Island", 4);
    let mut g = Game::new(b.prepare());
    let etali = Driver::object(&g, 0);
    for _ in 0..16 {
        let d = Driver::request(&mut g, 1);
        match d.reason {
            Reason::Attackers => {
                let answer = d.attack(vec![(etali, P1)]);
                g.respond(d.player, d.id, answer).unwrap();
                return g;
            }
            Reason::Priority => Driver::pass(&mut g),
            reason => panic!("unexpected decision {reason:?}"),
        }
    }
    panic!("no attack declaration");
}

fn pick(g: &mut Game, d: &Decision<Rules>, card: u32) {
    let object = Driver::object(g, card);
    let answer = d
        .pick_one(&Candidate::Action {
            action: Action::Cast { card: object },
        })
        .unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

/// Etali exiles Lightning Bolt from your library and the opponent's Grizzly
/// Bears from theirs, then you cast both for free, one at a time: the Bears
/// you cast enter under your control though the opponent owns them, and
/// Bolt deals 3 (CR 608.2g, 108.3, 110.2).
#[test]
fn etali_casts_spells_from_every_players_library() {
    let mut g = etali("Lightning Bolt", "Grizzly Bears");
    let expected = life_after(&g, P1, 3);
    let d = offer(&mut g, &[2, 3]);
    assert_eq!(zone(&g, 2), Zone::Exile);
    assert_eq!(zone(&g, 3), Zone::Exile);
    pick(&mut g, &d, 3);
    free(&mut g);
    let d = offer(&mut g, &[2]);
    pick(&mut g, &d, 2);
    bolt_player(&mut g, P1);
    settle(&mut g);
    assert_eq!(g.state.rules.players[1].life, expected);
    assert_eq!(zone(&g, 2), Zone::Graveyard { owner: P0 });
    assert_eq!(zone(&g, 3), Zone::Battlefield);
    assert_eq!(g.current(Driver::object(&g, 3)).unwrap().controller, P0);
}

/// A land exiled this way is never offered (CR 305.9 lands are played, not
/// cast), and declining leaves the exiled spell in exile.
#[test]
fn etali_offers_no_land_and_may_decline() {
    let mut g = etali("Island", "Lightning Bolt");
    let d = offer(&mut g, &[3]);
    let answer = d
        .pick_one(&Candidate::Flag {
            flag: Flag::Decline,
        })
        .unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    settle(&mut g);
    assert_eq!(zone(&g, 2), Zone::Exile);
    assert_eq!(zone(&g, 3), Zone::Exile);
}
