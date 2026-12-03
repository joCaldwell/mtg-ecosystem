//! Amounts counting the players who pass a test or who drew in a linked
//! draw (CR 102.3, 121.1, 608.2h), and "for each [object], create a token"
//! read once as the token count (CR 608.2f, 608.2h), from frozen R7-2
//! source. Every finished resolution replays in all trace modes at quanta 1
//! and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Destination, Node, Tiers, TokenSpec, definition_tiers};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const VOICE_OF_MANY: &str = r7!("9b40faad-1b96-4461-89d8-9a207b58e832");
const WOLFCALLERS_HOWL: &str = r7!("e4383685-04e2-4516-b089-863c8d309250");
const CUT_A_DEAL: &str = r7!("8b5cffd5-5db3-4151-9275-d91387554412");
const BRASS_BOUNTY: &str = r7!("63b0538e-aa94-4e23-adf1-704cbf5bc3e5");
const MOOGLES_VALOR: &str = r7!("9627ed9a-5ade-412d-bf8d-f0705b1c9405");
const CULMINATION: &str = r7!("d4e124af-d335-4c42-b60a-fe578f69f7ed");
const SPINESPLITTER: &str = r7!("f4964f74-07c0-4edc-984d-57722fb16961");

const SECRET_RENDEZVOUS: &str = r7!("34b90d3e-f48c-41ff-b3e4-5cab7a9cd597");
const FARSIGHT_ADEPT: &str = r7!("72b10cba-0f46-4b99-9634-e7173ac4c259");
const OATH_OF_THE_GREY_HOST: &str = r7!("228fe7f0-54ad-411b-bedb-65a1bc2a099b");
const BLOODROOT_APOTHECARY: &str = r7!("09ecb8df-2a17-4e5a-814c-474bce54794d");

const P0: PlayerId = PlayerId(0);

/// Four seats, each with a library from `libraries` (CR 103.1).
fn board() -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        VOICE_OF_MANY,
        WOLFCALLERS_HOWL,
        CUT_A_DEAL,
        BRASS_BOUNTY,
        MOOGLES_VALOR,
        SECRET_RENDEZVOUS,
        FARSIGHT_ADEPT,
        OATH_OF_THE_GREY_HOST,
    ] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("count witness failed to lower: {result:?}");
        };
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "player-counts")
        .step(TurnStep::PrecombatMain)
        .seats(4)
        .seed([17; 32])
}

fn lands(mut board: Board, name: &str, count: usize) -> Board {
    for _ in 0..count {
        board = board.permanent_or_hand(name, 0, 0, false);
    }
    board
}

/// State validation and an exact snapshot round trip.
fn checked(g: &Game) {
    assert_restorable(g);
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

fn hand_size(g: &Game, seat: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone
                == Zone::Hand {
                    owner: PlayerId(seat),
                }
        })
        .count()
}

fn permanents(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && o.controller == P0)
        .count()
}

/// Pass every decision until P0's precombat main phase of its next turn,
/// then prove replay from the journal.
fn next_own_turn(g: &mut Game) {
    let start = g.state.rules.turn.number;
    for _ in 0..800 {
        let d = Driver::request(g, u64::MAX);
        let rules = &g.state.rules;
        if rules.turn.number > start
            && rules.turn_owner == P0
            && rules.turn.step == TurnStep::PrecombatMain
            && d.reason == Reason::Priority
            && d.player == P0
            && rules.stack.is_empty()
        {
            checked(g);
            assert_recoverable((&*g).into());
            return;
        }
        let answer = match &d.reason {
            Reason::Attackers => d.attack(vec![]),
            _ => mtg_witness::temporary::pass(&d),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("P0's next turn not reached");
}

/// Voice of Many draws for each opponent who controls fewer creatures than
/// its controller as the trigger resolves, itself included (CR 608.2h).
/// Opponents control zero, one and two creatures.
#[test]
fn voice_of_many_counts_opponents_with_fewer_creatures() {
    for (with_bears, draws) in [(false, 1), (true, 2)] {
        // Cards: 0 Voice of Many, 1-4 Forest, 5 P2's and 6-7 P3's Grizzly
        // Bears, then P0's Grizzly Bears when present.
        let mut b = lands(
            board().permanent_or_hand("Voice of Many", 0, 0, true),
            "Forest",
            4,
        )
        .permanent_or_hand("Grizzly Bears", 2, 2, false)
        .permanent_or_hand("Grizzly Bears", 3, 3, false)
        .permanent_or_hand("Grizzly Bears", 3, 3, false);
        if with_bears {
            b = b.permanent_or_hand("Grizzly Bears", 0, 0, false);
        }
        let mut g = Game::new(b.libraries("Island", 4).prepare());
        let hand = hand_size(&g, 0);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4]);
        settle(&mut g);
        assert_eq!(hand_size(&g, 0), hand - 1 + draws);
    }
}

/// Wolfcaller's Howl counts the opponents with four or more cards in hand
/// at the beginning of its controller's upkeep (CR 503.1a).
#[test]
fn wolfcallers_howl_counts_opponents_by_hand_size() {
    for (second, wolves) in [(2, 1), (3, 2)] {
        // Each opponent draws once before P0's next upkeep (CR 504.1); the
        // third starts with an empty hand.
        let mut b = board().permanent_or_hand("Wolfcaller's Howl", 0, 0, false);
        for (seat, count) in [(1, 3), (2, second)] {
            for _ in 0..count {
                b = b.permanent_or_hand("Island", seat, seat, true);
            }
        }
        let mut g = Game::new(b.libraries("Island", 6).prepare());
        let before = permanents(&g);
        next_own_turn(&mut g);
        assert_eq!(permanents(&g), before + wolves);
    }
}

/// Cut a Deal: each opponent draws, then its controller draws for each
/// opponent who drew a card this way; one with an empty library did not
/// (CR 121.1, 121.3).
#[test]
fn cut_a_deal_counts_the_opponents_who_drew() {
    for (empty, draws) in [(false, 3), (true, 2)] {
        // Cards: 0 Cut a Deal, 1-3 Plains, then the libraries; P3's is
        // empty in the second case.
        let mut b = lands(
            board().permanent_or_hand("Cut a Deal", 0, 0, true),
            "Plains",
            3,
        );
        for seat in 0..4 {
            if !(empty && seat == 3) {
                for _ in 0..3 {
                    b = b.library_card("Island", seat);
                }
            }
        }
        let mut g = Game::new(b.prepare());
        let hands: Vec<_> = (0..4).map(|seat| hand_size(&g, seat)).collect();
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        settle(&mut g);
        assert_eq!(hand_size(&g, 0), hands[0] - 1 + draws);
        assert_eq!(hand_size(&g, 1), hands[1] + 1);
        assert_eq!(hand_size(&g, 2), hands[2] + 1);
        assert_eq!(hand_size(&g, 3), hands[3] + usize::from(!empty));
    }
}

/// Brass's Bounty and Moogles' Valor create one token for each object the
/// count describes, read once as the spell resolves; an opponent's objects
/// are not counted (CR 608.2h).
#[test]
fn for_each_object_creates_that_many_tokens() {
    for (spell, land, cost, counted) in [
        ("Brass's Bounty", "Mountain", 7usize, None),
        ("Moogles' Valor", "Plains", 5, Some("Grizzly Bears")),
    ] {
        let mut b = lands(board().permanent_or_hand(spell, 0, 0, true), land, cost)
            .permanent_or_hand(land, 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false);
        if let Some(creature) = counted {
            b = b
                .permanent_or_hand(creature, 0, 0, false)
                .permanent_or_hand(creature, 0, 0, false);
        }
        let mut g = Game::new(b.libraries("Island", 4).prepare());
        let before = permanents(&g);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &(1..=cost as u32).collect::<Vec<_>>());
        settle(&mut g);
        let tokens = if counted.is_some() { 2 } else { cost };
        assert_eq!(permanents(&g), before + tokens, "{spell}");
    }
}

/// Negative neighbours: a for-each body other than token creation, and a
/// player test over damage history, reject at a located boundary.
#[test]
fn other_bodies_and_player_tests_reject() {
    for (raw, why) in [
        (CULMINATION, "operand:for_each_body:draw"),
        (SPINESPLITTER, "operand:player_count:filter:damageHistory"),
    ] {
        let mtg_compiler::CompileResult::Unsupported { reason, .. } =
            mtg_witness::compile_pinned(raw)
        else {
            panic!("{why}: must reject");
        };
        assert_eq!(reason, why);
    }
}

fn pick_player(g: &mut Game, player: PlayerId) {
    let decision = Driver::request(g, 1);
    assert!(
        matches!(decision.reason, Reason::Targets { .. }),
        "{decision:?}"
    );
    let answer = decision.pick_one(&Candidate::Player { player }).unwrap();
    g.respond(decision.player, decision.id, answer).unwrap();
}

/// CR 121.2c, 603.3d, 608.2b: a spell and an entry trigger both produce the
/// listed group. Only the effect controller and the announced opponent
/// draw, with the active player drawing their whole allocation first.
#[test]
fn listed_players_draw_in_apnap_order() {
    for (name, draws) in [("Secret Rendezvous", 3), ("Farsight Adept", 1)] {
        let mut g = Game::with_trace(
            lands(board().permanent_or_hand(name, 0, 0, true), "Plains", 3)
                .libraries("Island", 5)
                .prepare(),
            TraceMode::Detailed,
        );
        Driver::cast(&mut g, CardId(0));
        if draws == 3 {
            pick_player(&mut g, PlayerId(2));
        }
        Driver::pay(&mut g, &[1, 2, 3]);
        if draws == 1 {
            choose_trigger_target(&mut g, PlayerId(2));
        }
        settle(&mut g);
        let attempts: Vec<_> = g
            .trace()
            .occurrences()
            .filter_map(|row| match row.proposed {
                ProposedEvent::DrawAttempt { player, .. } => Some(player),
                _ => None,
            })
            .collect();
        let mut expected = vec![P0; draws];
        expected.extend(vec![PlayerId(2); draws]);
        assert_eq!(attempts, expected, "{name}");
        assert_eq!((hand_size(&g, 1), hand_size(&g, 3)), (0, 0));
    }
}

/// CR 111.2, 608.2b,f: one controller listed twice still creates once.
/// An illegal target contributes nobody if another target stays legal.
/// If the only target is illegal the entire spell fails to resolve.
#[test]
fn listed_players_create_separate_artifacts_in_one_batch() {
    let target = PlayerId(2);
    for (concedes, other_target, expected) in [
        (false, false, vec![P0, target]),
        (true, true, vec![P0]),
        (true, false, vec![]),
    ] {
        let mut prepared = lands(
            board().permanent_or_hand("Secret Rendezvous", 0, 0, true),
            "Plains",
            3,
        )
        .libraries("Island", 5)
        .prepare();
        let catalog = std::sync::Arc::make_mut(&mut prepared.catalog);
        let def = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == "Secret Rendezvous")
            .unwrap();
        let spell = def.spell.as_mut().unwrap();
        let controller = PlayerExpr::you(Context::Spell);
        let mut instructions = vec![Instruction::Kernel {
            node: Node::Do(Verb::CreateTokens {
                controller: PlayerExpr::Union {
                    members: vec![PlayerExpr::target(0), controller.clone(), controller],
                },
                count: Amount::fixed(1),
                token: TokenSpec::Predefined {
                    kind: PredefinedToken::Food,
                },
                tapped: false,
            }),
            source_block: 0,
        }];
        if other_target {
            spell
                .targets
                .push(TargetSpec::new(1, "line:0:3", TargetDomain::OpponentPlayer));
            instructions.push(Instruction::Kernel {
                node: Node::Do(Verb::GainLife {
                    player: PlayerExpr::target(1),
                    amount: Amount::fixed(1),
                }),
                source_block: 0,
            });
        }
        spell.instructions = instructions;
        def.capabilities = def.requirements();
        def.validate().unwrap();
        prepared.catalog_digest = digest(catalog).unwrap();

        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        if other_target {
            let decision = Driver::request(&mut g, 1);
            let opponent = decision
                .index(&Candidate::Player { player: target })
                .unwrap();
            let other = decision
                .index(&Candidate::Player {
                    player: PlayerId(3),
                })
                .unwrap();
            g.respond(
                decision.player,
                decision.id,
                Answer::Pick {
                    picks: vec![vec![opponent], vec![other]],
                },
            )
            .unwrap();
        } else {
            pick_player(&mut g, target);
        }
        Driver::pay(&mut g, &[1, 2, 3]);
        if concedes {
            g.concede(target).unwrap();
        }
        settle(&mut g);

        assert_food_batch(&g, &expected);
    }
}

/// CR 111.2, 608.2f, 714.2a: Chapter I creates one Food for each of its
/// two distinct players, in the same batch.
#[test]
fn oath_of_the_grey_host_creates_two_foods_together() {
    let mut g = Game::with_trace(
        lands(
            board().permanent_or_hand("Oath of the Grey Host", 0, 0, true),
            "Swamp",
            4,
        )
        .libraries("Island", 5)
        .prepare(),
        TraceMode::Detailed,
    );
    let opponent = PlayerId(2);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    choose_trigger_target(&mut g, opponent);
    settle(&mut g);
    assert_food_batch(&g, &[P0, opponent]);
}

fn choose_trigger_target(g: &mut Game, player: PlayerId) {
    for _ in 0..12 {
        let d = Driver::request(g, 1);
        if matches!(d.reason, Reason::Targets { .. }) {
            pick_player(g, player);
            return;
        }
        Driver::pass(g);
    }
    panic!("trigger did not request a target");
}

fn assert_food_batch(g: &Game, expected: &[PlayerId]) {
    let mut batches = g.trace().batches().filter(|batch| {
        batch
            .occurrences
            .iter()
            .any(|row| row.actual.creation.is_some())
    });
    if expected.is_empty() {
        assert!(batches.next().is_none());
        return;
    }
    let batch = batches.next().unwrap();
    assert!(batches.next().is_none());
    if expected.len() == 2 {
        assert!(matches!(batch.group, EventGroup::Simultaneous { .. }));
    }
    assert_eq!(batch.occurrences.len(), expected.len());
    for (index, (event, &creator)) in batch.occurrences.iter().zip(expected).enumerate() {
        if batch.occurrences.len() > 1 {
            assert_eq!(event.id.path, [index as u32]);
        }
        let creation = event.actual.creation.as_ref().unwrap();
        assert_eq!(creation.controller, creator);
        assert_eq!(creation.predefined, Some(PredefinedToken::Food));
        let [id] = creation.objects.as_slice() else {
            panic!("{creation:?}")
        };
        let token = g.current(*id).unwrap();
        assert_eq!(g.state.rules.cards[&id.card].owner, creator);
        assert_eq!(token.controller, creator);
        assert_eq!(
            g.copiable_definition(*id).unwrap().characteristics.kind,
            CardKind::Artifact
        );
    }
}

/// Bloodroot Apothecary stays rejected at an unresolved ability reference.
#[test]
fn bloodroot_apothecary_keeps_its_independent_rejection() {
    match mtg_witness::compile_pinned(BLOODROOT_APOTHECARY) {
        mtg_compiler::CompileResult::Unsupported { path, reason } => {
            assert_eq!(path, "account");
            assert_eq!(reason, "account:ref:unrepresented");
        }
        other => panic!("expected a located rejection: {other:?}"),
    }
}

/// CR 110.2, 400.7, 608.2h: the Sol Ring's owner and controller both
/// draw, including when the very same instruction has moved the artifact.
#[test]
fn listed_players_read_noncreature_owner_and_controller() {
    for bounce in [false, true] {
        let owner = PlayerId(1);
        let controller = PlayerId(2);
        let mut prepared = lands(
            board().permanent_or_hand("Secret Rendezvous", 0, 0, true),
            "Plains",
            3,
        )
        .permanent_or_hand("Sol Ring", owner.0, controller.0, false)
        .libraries("Island", 5)
        .prepare();
        let catalog = std::sync::Arc::make_mut(&mut prepared.catalog);
        let def = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == "Secret Rendezvous")
            .unwrap();
        let spell = def.spell.as_mut().unwrap();
        spell.targets = vec![
            TargetSpec::new(0, "line:0:1", TargetDomain::BattlefieldPermanent)
                .with_filter(PermanentFilter::any().with_types([CardKind::Artifact])),
        ];
        let target = Ref::Target { slot: 0 };
        let draw = Node::Do(Verb::Draw {
            player: PlayerExpr::Union {
                members: vec![
                    PlayerExpr::OwnerOf {
                        object: target.clone(),
                    },
                    PlayerExpr::ControllerOf {
                        object: target.clone(),
                    },
                ],
            },
            amount: Amount::fixed(1),
        });
        let node = if bounce {
            Node::Seq(vec![
                Node::Do(Verb::Move {
                    what: SetExpr::One { object: target },
                    to: Destination::OwnerHand,
                }),
                draw,
            ])
        } else {
            draw
        };
        spell.instructions = vec![Instruction::Kernel {
            node,
            source_block: 0,
        }];
        def.capabilities = def.requirements();
        def.validate().unwrap();
        prepared.catalog_digest = digest(catalog).unwrap();

        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let ring = Driver::object(&g, 4);
        assert_eq!(g.current(ring).unwrap().controller, controller);
        assert_eq!(g.state.rules.cards[&ring.card].owner, owner);
        Driver::cast(&mut g, CardId(0));
        Driver::pick_object(&mut g, ring);
        Driver::pay(&mut g, &[1, 2, 3]);
        settle(&mut g);

        if bounce {
            assert!(g.current(ring).is_err());
            assert_eq!(
                g.current(Driver::object(&g, 4)).unwrap().zone,
                Zone::Hand { owner }
            );
        }
        let drawn_by: Vec<_> = g
            .trace()
            .occurrences()
            .filter_map(|row| match row.proposed {
                ProposedEvent::DrawAttempt { player, .. } => Some(player),
                _ => None,
            })
            .collect();
        assert_eq!(drawn_by, [owner, controller]);
    }
}
