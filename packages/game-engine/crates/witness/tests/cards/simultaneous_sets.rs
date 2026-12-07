//! CR 608.2c, 700.1: one instruction naming several objects ("A and B")
//! acts on them as one set, in one event. Announced parts are one
//! `Targets`, filters of one zone one `Matching`, and parts of different
//! shapes one `Union`.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{self, Atom, CounterKind, Destination, Node, Pred, ZoneExpr};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const WORD_OF_UNDOING: &str = record!("2597a1ee-fe9e-44b5-a5e3-d34332c6c123");
const SNOW_HOUND: &str = record!("2fe8512f-826c-400d-ba6d-1de4f315b617");
const SOUL_NOVA: &str = record!("30dc2a1a-c17e-4e95-9dd8-d0e9be1dcd77");
const RETRIEVE: &str = record!("157a4cba-b2e6-4c42-b7dc-62db19625c9c");
const RELIC_CRUSH: &str = record!("92381398-94f6-471f-874a-b5894e6f9487");
const HUBRIS: &str = record!("95fbd573-c04c-408a-a8c3-f7e1ad5ddac0");
const WIZARD_MENTOR: &str = record!("a1fb1b77-a49f-4447-bbe0-156407f192e2");
const IN_GARRUKS_WAKE: &str = record!("a6899b94-427d-4851-a474-4087e0a0918a");
const EATEN_BY_SPIDERS: &str = record!("d4c04cec-3a0d-4e86-95ed-8d367fe7220d");
// Board pieces: a white Aura, a green Aura, an Equipment, a planeswalker.
const SENTINELS_EYES: &str = record!("0a7d6489-b239-4ce8-aea3-7b5d0e436f70");
const BRIAR_SHIELD: &str = record!("9d437391-d476-4976-8714-6a1d3185ab52");
const PARADISE_MANTLE: &str = record!("c1121b83-1ba2-473d-89c9-e3bbd4529072");
const JACE_BELEREN: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
// Attachment hosts beyond creatures: an Aura on a land, a Curse on a player.
const ESSENCE_RELIQUARY: &str = record!("528039f3-e8e6-499d-add4-43cf2d731b65");
const PORTAL_OF_SANCTUARY: &str = record!("c30491b5-08fe-4694-9ac8-53be7b4b92ce");
const WILD_GROWTH: &str = record!("706ae742-1807-44b7-a4fa-f2e26f61519a");
const CURSE_OF_OPULENCE: &str = record!("ba0d3df2-3acf-46d7-8d64-8d67d1579adc");

fn lowered(raw: &str) -> Definition {
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        other => panic!("fixture must lower: {other:?}"),
    }
}

/// The one kernel node of a single-instruction program.
fn node(instructions: &[Instruction]) -> &Node {
    let [Instruction::Kernel { node, .. }] = instructions else {
        panic!("one kernel instruction");
    };
    node
}

fn game(records: &[&str], rows: &[(&str, u8, u8, bool)], attached: &[(u32, u32)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let definition = lowered(raw);
        if catalog
            .definition_by_oracle_id(&definition.oracle_id)
            .is_none()
        {
            catalog.definitions.push(definition);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "simultaneous-set-witness")
        .step(TurnStep::PrecombatMain)
        .seats(2);
    for &(name, owner, controller, hand) in rows {
        board = board.permanent_or_hand(name, owner, controller, hand);
    }
    let mut g = Game::new(board.libraries("Plains", 4).prepare());
    for &(attachment, host) in attached {
        let host = Driver::object(&g, host);
        let o = g.state.rules.objects.get_mut(&CardId(attachment)).unwrap();
        o.attached_to = Some(AttachmentHost::Object(host));
        o.attachment_timestamp = Some(1);
    }
    g
}

/// Answers the announced target slots, one list per slot (an empty list
/// leaves an "up to one" slot unchosen), then pays with `lands`.
fn announce(g: &mut Game, slots: &[&[u32]], lands: &[u32]) {
    if slots.is_empty() {
        return Driver::pay(g, lands);
    }
    let r = Driver::request(g, u64::MAX);
    assert!(
        matches!(r.reason, Reason::Targets { .. }),
        "target request: {r:?}"
    );
    let picks = slots
        .iter()
        .map(|slot| {
            slot.iter()
                .map(|card| {
                    r.index(&Candidate::Object {
                        object: Driver::object(g, *card),
                    })
                    .unwrap()
                })
                .collect()
        })
        .collect();
    Driver::answer(g, u64::MAX, Answer::Pick { picks });
    // A cost of {T} alone asks for no mana.
    if lands.is_empty() && !matches!(Driver::request(g, u64::MAX).reason, Reason::Mana { .. }) {
        return;
    }
    Driver::pay(g, lands);
}

fn cast(g: &mut Game, card: u32, slots: &[&[u32]], lands: &[u32]) {
    Driver::cast(g, CardId(card));
    announce(g, slots, lands);
}

fn activate(g: &mut Game, card: u32, slots: &[&[u32]], lands: &[u32]) {
    let object = Driver::object(g, card);
    Driver::action(
        g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    announce(g, slots, lands);
}

/// Passes priority until the stack is empty.
fn settle(g: &mut Game) {
    for _ in 0..8 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.stack.is_empty() {
            return;
        }
        assert_eq!(r.reason, Reason::Priority, "unexpected request {r:?}");
        Driver::pass(g);
    }
    panic!("stack did not resolve");
}

fn zone(g: &Game, card: u32) -> Zone {
    g.state.rules.objects[&CardId(card)].zone
}

fn hand(seat: u8) -> Zone {
    Zone::Hand {
        owner: PlayerId(seat),
    }
}

fn graveyard(seat: u8) -> Zone {
    Zone::Graveyard {
        owner: PlayerId(seat),
    }
}

#[test]
fn each_shape_has_one_canonical_set() {
    // Two announced objects: one `Targets`, including an "up to one" slot.
    let relic = lowered(RELIC_CRUSH);
    let Node::Do(Verb::Destroy { what, .. }) = node(&relic.spell.as_ref().unwrap().instructions)
    else {
        panic!("Relic Crush destroys");
    };
    assert_eq!(*what, SetExpr::Targets { slots: vec![0, 1] });
    // Two filters of one zone: one `Matching` with `AnyOf`.
    let wake = lowered(IN_GARRUKS_WAKE);
    let Node::Do(Verb::Destroy {
        what: SetExpr::Matching { zone, filter },
        ..
    }) = node(&wake.spell.as_ref().unwrap().instructions)
    else {
        panic!("In Garruk's Wake destroys one filtered set");
    };
    assert_eq!(*zone, ZoneExpr::Battlefield);
    assert!(
        matches!(filter.0.as_slice(), [Atom::AnyOf { alternatives }] if alternatives.len() == 2)
    );
    // The source and a target: a `Union`.
    for raw in [SNOW_HOUND, WIZARD_MENTOR] {
        let hound = lowered(raw);
        let Node::Do(Verb::Move {
            what: SetExpr::Union { parts },
            to: Destination::OwnerHand,
        }) = node(&hound.activated[0].program.instructions)
        else {
            panic!("the source and its target return as one set");
        };
        assert_eq!(
            parts.as_slice(),
            [
                SetExpr::One {
                    object: Ref::Source
                },
                SetExpr::One {
                    object: Ref::Target { slot: 0 }
                },
            ]
        );
    }
    // A target and the noncreature permanents attached to it: a `Union`
    // whose filter reads the target as the host.
    for (raw, to) in [
        (WORD_OF_UNDOING, Some(Destination::OwnerHand)),
        (HUBRIS, Some(Destination::OwnerHand)),
        (SOUL_NOVA, Some(Destination::Exile)),
        (EATEN_BY_SPIDERS, None),
    ] {
        let card = lowered(raw);
        let what = match (node(&card.spell.as_ref().unwrap().instructions), &to) {
            (Node::Do(Verb::Move { what, to: moved }), Some(to)) if moved == to => what,
            (Node::Do(Verb::Destroy { what, .. }), None) => what,
            other => panic!("{}: unexpected node {other:?}", card.name),
        };
        let SetExpr::Union { parts } = what else {
            panic!("{}: a union", card.name);
        };
        let [
            SetExpr::One {
                object: Ref::Target { slot: 0 },
            },
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            },
        ] = parts.as_slice()
        else {
            panic!("{}: target and attached set, got {parts:?}", card.name);
        };
        assert!(
            filter.0.contains(&Atom::AttachedTo {
                host: Ref::Target { slot: 0 }
            }),
            "{}: host is the target",
            card.name
        );
    }
}

/// CR 601.2c, 115.1: target lists are dense, so two independent "up to
/// one" slots can't be stored and Retrieve stays rejected by name.
/// CR 115.3, 608.2c: the checker admits one canonical union over
/// battlefield objects and the attachment host only as a top-level filter
/// of a destroyed or moved battlefield set; every other shape rejects.
#[test]
fn the_checker_admits_only_canonical_unions() {
    let card = lowered(WORD_OF_UNDOING);
    let spell = card.spell.as_ref().unwrap();
    let env = kir::Env {
        in_combat: false,
        context: Context::Spell,
        source_zone: spell.functioning_zone,
        targets: &spell.targets,
        event: None,
        single_cost_object: false,
        chosen_counter_removal: false,
        announced_x: false,
        granted: false,
    };
    let Node::Do(Verb::Move {
        what: SetExpr::Union { parts },
        ..
    }) = node(&spell.instructions)
    else {
        panic!("Word of Undoing moves one union");
    };
    let [target, attached] = parts.as_slice() else {
        panic!("a target and its attachments");
    };
    let SetExpr::Matching { filter, .. } = attached else {
        panic!("the attachments are a battlefield filter");
    };
    let union = |parts: Vec<SetExpr>| SetExpr::Union { parts };
    let back = |what| {
        Node::Do(Verb::Move {
            what,
            to: Destination::OwnerHand,
        })
    };
    let matching = |zone, filter: &Pred| SetExpr::Matching {
        zone,
        filter: filter.clone(),
    };
    let host = |atom: &Atom| matches!(atom, Atom::AttachedTo { .. });
    let unhosted = Pred(
        filter
            .0
            .iter()
            .filter(|atom| !host(atom))
            .cloned()
            .collect(),
    );
    let hosted_by = |who| {
        Pred(
            filter
                .0
                .iter()
                .map(|atom| match atom {
                    Atom::AttachedTo { .. } => Atom::AttachedTo { host: who },
                    other => other.clone(),
                })
                .collect(),
        )
    };
    assert!(kir::check(&back(union(parts.clone())), &env).is_ok());
    let rejected = [
        ("one part", back(union(vec![target.clone()]))),
        (
            "nested",
            back(union(vec![union(parts.clone()), attached.clone()])),
        ),
        (
            "duplicate",
            back(union(vec![target.clone(), target.clone()])),
        ),
        (
            "two announced parts",
            back(union(vec![
                target.clone(),
                SetExpr::Targets { slots: vec![0] },
            ])),
        ),
        (
            "two filters of one zone",
            back(union(vec![
                target.clone(),
                attached.clone(),
                matching(ZoneExpr::Battlefield, &unhosted),
            ])),
        ),
        (
            "a part outside the battlefield",
            back(union(vec![
                target.clone(),
                matching(ZoneExpr::Graveyards, &unhosted),
            ])),
        ),
        (
            "counters on a union",
            Node::Do(Verb::put_counters(
                union(parts.clone()),
                CounterKind::PlusOnePlusOne,
                Amount::fixed(1),
            )),
        ),
        (
            "a host outside the battlefield",
            back(union(vec![
                target.clone(),
                matching(ZoneExpr::Graveyards, filter),
            ])),
        ),
        (
            "a player host",
            back(union(vec![
                target.clone(),
                matching(
                    ZoneExpr::Battlefield,
                    &hosted_by(Ref::Controller {
                        role: Context::Spell.controller_role(),
                    }),
                ),
            ])),
        ),
        (
            "a nested host",
            back(union(vec![
                target.clone(),
                matching(
                    ZoneExpr::Battlefield,
                    &Pred(vec![Atom::AnyOf {
                        alternatives: vec![filter.clone(), unhosted.clone()],
                    }]),
                ),
            ])),
        ),
        (
            "a union the tap audit does not read",
            Node::Do(Verb::Tap {
                what: union(parts.clone()),
            }),
        ),
        (
            "a union the untap audit does not read",
            Node::Do(Verb::Untap {
                what: union(parts.clone()),
            }),
        ),
    ];
    for (case, node) in rejected {
        assert!(kir::check(&node, &env).is_err(), "{case} must reject");
    }
}

#[test]
fn retrieve_two_optional_slots_stay_rejected() {
    let result = mtg_witness::compile_pinned(RETRIEVE);
    let mtg_compiler::CompileResult::Unsupported { reason, .. } = &result else {
        panic!("Retrieve must reject: {result:?}");
    };
    assert_eq!(reason, "operand:target:up_to:mixed_occurrences");
}

/// Word of Undoing returns the creature and only the white Auras its
/// caster owns attached to it; the rest fall off and go to graveyards
/// (CR 704.5m). A white Aura on another creature stays.
#[test]
fn word_of_undoing_returns_the_target_with_your_white_auras() {
    let mut g = game(
        &[WORD_OF_UNDOING, SENTINELS_EYES, BRIAR_SHIELD],
        &[
            ("Word of Undoing", 0, 0, true),    // 0
            ("Island", 0, 0, false),            // 1
            ("Grizzly Bears", 1, 1, false),     // 2: the target
            ("Sentinel's Eyes", 0, 1, false),   // 3: white, yours
            ("Sentinel's Eyes", 1, 1, false),   // 4: white, not yours
            ("Briar Shield", 0, 1, false),      // 5: yours, green
            ("Colossal Dreadmaw", 1, 1, false), // 6
            ("Sentinel's Eyes", 0, 1, false),   // 7: on the other creature
        ],
        &[(3, 2), (4, 2), (5, 2), (7, 6)],
    );
    cast(&mut g, 0, &[&[2]], &[1]);
    settle(&mut g);
    assert_eq!(zone(&g, 2), hand(1));
    assert_eq!(zone(&g, 3), hand(0));
    assert_eq!(zone(&g, 4), graveyard(1));
    assert_eq!(zone(&g, 5), graveyard(0));
    assert_eq!(zone(&g, 7), Zone::Battlefield);
    // A forged board has no replay journal to restore from.
    g.validate_state().unwrap();
}

/// With nothing attached, the filter part names no object and the target
/// alone returns.
#[test]
fn word_of_undoing_without_auras_returns_the_target() {
    let mut g = game(
        &[WORD_OF_UNDOING],
        &[
            ("Word of Undoing", 0, 0, true),
            ("Island", 0, 0, false),
            ("Grizzly Bears", 1, 1, false),
        ],
        &[],
    );
    cast(&mut g, 0, &[&[2]], &[1]);
    settle(&mut g);
    assert_eq!(zone(&g, 2), hand(1));
    assert_recoverable((&g).into());
}

/// Snow Hound returns itself and the targeted creature together.
#[test]
fn snow_hound_returns_itself_and_its_target() {
    let mut g = game(
        &[SNOW_HOUND],
        &[
            ("Snow Hound", 0, 0, false),        // 0
            ("Birds of Paradise", 0, 0, false), // 1: green, yours
            ("Plains", 0, 0, false),            // 2
        ],
        &[],
    );
    activate(&mut g, 0, &[&[1]], &[2]);
    settle(&mut g);
    assert_eq!(zone(&g, 0), hand(0));
    assert_eq!(zone(&g, 1), hand(0));
    assert_recoverable((&g).into());
}

/// Relic Crush destroys the required target, and the "up to one other"
/// target only when it was chosen. An enchantment is a noncreature member.
#[test]
fn relic_crush_destroys_one_or_both_targets() {
    for (slots, second) in [
        (&[&[1u32][..], &[2u32][..]][..], graveyard(1)),
        (&[&[1u32][..], &[][..]][..], Zone::Battlefield),
    ] {
        let mut g = game(
            &[RELIC_CRUSH],
            &[
                ("Relic Crush", 0, 0, true),      // 0
                ("Sol Ring", 1, 1, false),        // 1
                ("Glorious Anthem", 1, 1, false), // 2
                ("Forest", 0, 0, false),          // 3
                ("Forest", 0, 0, false),          // 4
                ("Forest", 0, 0, false),          // 5
                ("Forest", 0, 0, false),          // 6
                ("Forest", 0, 0, false),          // 7
            ],
            &[],
        );
        cast(&mut g, 0, slots, &[3, 4, 5, 6, 7]);
        settle(&mut g);
        assert_eq!(zone(&g, 1), graveyard(1));
        assert_eq!(zone(&g, 2), second);
        assert_recoverable((&g).into());
    }
}

/// In Garruk's Wake destroys the creatures and planeswalkers you don't
/// control, and none of yours.
#[test]
fn in_garruks_wake_destroys_both_kinds_you_dont_control() {
    let mut rows = vec![
        ("In Garruk's Wake", 0, 0, true), // 0
        ("Grizzly Bears", 1, 1, false),   // 1
        ("Jace Beleren", 1, 1, false),    // 2: noncreature
        ("Grizzly Bears", 0, 0, false),   // 3
        ("Jace Beleren", 0, 0, false),    // 4
        ("Sol Ring", 1, 1, false),        // 5
    ];
    rows.extend(std::iter::repeat_n(("Swamp", 0, 0, false), 9));
    let mut g = game(&[IN_GARRUKS_WAKE, JACE_BELEREN], &rows, &[]);
    cast(&mut g, 0, &[], &(6..15).collect::<Vec<_>>());
    settle(&mut g);
    assert_eq!(zone(&g, 1), graveyard(1));
    assert_eq!(zone(&g, 2), graveyard(1));
    assert_eq!(zone(&g, 3), Zone::Battlefield);
    assert_eq!(zone(&g, 4), Zone::Battlefield);
    assert_eq!(zone(&g, 5), Zone::Battlefield);
    assert_recoverable((&g).into());
}

/// The host need not be a creature: Essence Reliquary returns a land and
/// the Auras you control on it. An opponent's Aura on that land falls off
/// (CR 704.5m); your Aura on another land stays.
#[test]
fn essence_reliquary_returns_a_land_with_your_auras() {
    let mut g = game(
        &[ESSENCE_RELIQUARY, WILD_GROWTH],
        &[
            ("Essence Reliquary", 0, 0, false), // 0
            ("Forest", 0, 0, false),            // 1: the target
            ("Wild Growth", 0, 0, false),       // 2: yours, on the target
            ("Wild Growth", 1, 1, false),       // 3: not yours, on the target
            ("Forest", 0, 0, false),            // 4
            ("Wild Growth", 0, 0, false),       // 5: yours, on the other land
        ],
        &[(2, 1), (3, 1), (5, 4)],
    );
    activate(&mut g, 0, &[&[1]], &[]);
    settle(&mut g);
    assert_eq!(zone(&g, 1), hand(0));
    assert_eq!(zone(&g, 2), hand(0));
    assert_eq!(zone(&g, 3), graveyard(1));
    assert_eq!(zone(&g, 5), Zone::Battlefield);
    // A forged board has no replay journal to restore from.
    g.validate_state().unwrap();
}

/// "Each Aura attached to it" names permanents attached to that object only:
/// a Curse on the target's controller is attached to a player, so it stays
/// (CR 303.4, 702.5 Enchant player).
#[test]
fn portal_of_sanctuary_leaves_a_curse_on_its_controller() {
    let mut g = game(
        &[PORTAL_OF_SANCTUARY, CURSE_OF_OPULENCE],
        &[
            ("Portal of Sanctuary", 0, 0, false), // 0
            ("Grizzly Bears", 0, 0, false),       // 1: the target
            ("Curse of Opulence", 1, 1, false),   // 2: on the target's controller
            ("Island", 0, 0, false),              // 3
        ],
        &[],
    );
    let curse = g.state.rules.objects.get_mut(&CardId(2)).unwrap();
    curse.attached_to = Some(AttachmentHost::Player {
        player: PlayerId(0),
    });
    curse.attachment_timestamp = Some(1);
    activate(&mut g, 0, &[&[1]], &[3]);
    settle(&mut g);
    assert_eq!(zone(&g, 1), hand(0));
    assert_eq!(zone(&g, 2), Zone::Battlefield);
    assert_eq!(
        g.state.rules.objects[&CardId(2)].attached_to,
        Some(AttachmentHost::Player {
            player: PlayerId(0)
        })
    );
    // A forged board has no replay journal to restore from.
    g.validate_state().unwrap();
}

/// "Each Aura attached to it" reads the Aura subtype: Equipment on the
/// returned creature stays on the battlefield, unattached (CR 301.5c).
#[test]
fn portal_of_sanctuary_leaves_equipment_behind() {
    let mut g = game(
        &[PORTAL_OF_SANCTUARY, BRIAR_SHIELD, PARADISE_MANTLE],
        &[
            ("Portal of Sanctuary", 0, 0, false), // 0
            ("Grizzly Bears", 0, 0, false),       // 1: the target
            ("Briar Shield", 0, 0, false),        // 2: an Aura
            ("Paradise Mantle", 0, 0, false),     // 3: an Equipment
            ("Island", 0, 0, false),              // 4
        ],
        &[(2, 1), (3, 1)],
    );
    activate(&mut g, 0, &[&[1]], &[4]);
    settle(&mut g);
    assert_eq!(zone(&g, 1), hand(0));
    assert_eq!(zone(&g, 2), hand(0));
    assert_eq!(zone(&g, 3), Zone::Battlefield);
    assert_eq!(g.state.rules.objects[&CardId(3)].attached_to, None);
    // A forged board has no replay journal to restore from.
    g.validate_state().unwrap();
}

/// Eaten by Spiders destroys the flier and the Equipment attached to it in
/// one event; Equipment on another creature stays.
#[test]
fn eaten_by_spiders_destroys_the_target_and_its_equipment() {
    let mut g = game(
        &[EATEN_BY_SPIDERS, PARADISE_MANTLE],
        &[
            ("Eaten by Spiders", 0, 0, true), // 0
            ("Storm Crow", 1, 1, false),      // 1: the target
            ("Paradise Mantle", 1, 1, false), // 2: on the target
            ("Grizzly Bears", 1, 1, false),   // 3
            ("Paradise Mantle", 1, 1, false), // 4: on another creature
            ("Forest", 0, 0, false),          // 5
            ("Forest", 0, 0, false),          // 6
            ("Forest", 0, 0, false),          // 7
        ],
        &[(2, 1), (4, 3)],
    );
    cast(&mut g, 0, &[&[1]], &[5, 6, 7]);
    settle(&mut g);
    assert_eq!(zone(&g, 1), graveyard(1));
    assert_eq!(zone(&g, 2), graveyard(1));
    assert_eq!(zone(&g, 4), Zone::Battlefield);
    // A forged board has no replay journal to restore from.
    g.validate_state().unwrap();
}
