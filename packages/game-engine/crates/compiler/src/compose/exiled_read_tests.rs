//! A present read of the one object an earlier step exiled face up reads the
//! step's result (CR 608.2h): exact frozen rows, each guard pinned by a
//! neighbour that fails it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::tests::{EditedSource, Fixture, changed, composed};
use super::*;
use crate::tests::CURRENT;
use kir::Node;
use serde_json::json;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const NEGATIVE_ZONE_PORTAL: &str = record!("8430ae03-2d4c-4031-aa29-4d53815ded78");
const SCRIB_NIBBLERS: &str = record!("458800d3-47b7-4f28-8371-25c8d1e60011");
const RUNDVELT_HORDEMASTER: &str = record!("1e080c7d-102c-4d28-bcb9-62b36d400d13");
const VANCES_BLASTING_CANNONS: &str = record!("5e7eca9c-a7b8-4b7b-a0a0-e8937530145a");
const LORD_OF_THE_VOID: &str = record!("626b85f8-8889-46e6-9659-460bac79ae9b");
const ESSENCE_FLUX: &str = record!("64824ae5-efab-4b55-9d3c-b9c690bad857");
const SOLD_OUT: &str = record!("6a69d4b1-72dd-4599-a16d-32299de5b0b9");
const NIVIX: &str = record!("9c482f1d-08b4-4882-918c-448a556d3fbe");
const KANG_PRIME: &str = record!("c8e0b90c-edfb-4024-9ed5-398966f4ac72");
const CHAOS_HARLEQUIN: &str = record!("c8e96a51-24c9-4955-8bf0-6ef448fa8011");

/// The frozen row with only its first printed line, so the activated block
/// lowers on its own.
fn first_line(raw: &str) -> EditedSource {
    changed(raw, |row| {
        let printed = row["source"]["oracle_text"].as_str().unwrap();
        let first = printed.split('\n').next().unwrap().to_owned();
        let result = &mut row["faces"][0]["result"];
        result["lines"].as_array_mut().unwrap().truncate(1);
        result["lines"][0]["text"] = json!(first);
        result["abilities"].as_array_mut().unwrap().truncate(1);
        row["source"]["oracle_text"] = json!(first);
    })
}

/// The first failure that stops `index`'s block: its own, or one found
/// before any block (the account declines a whole card).
fn code_at<'a>(fixture: impl Into<Fixture<'a>>, index: usize) -> Option<String> {
    let found = super::tests::blockers(accepted_manifest(CURRENT).unwrap(), fixture);
    let failure = found
        .blocks
        .iter()
        .find(|(block, _)| *block == index)
        .map(|(_, failure)| failure)
        .or(found.bindings.first())
        .or(found.card.as_ref());
    failure.map(|failure| crate::coverage::reason_code(&failure.path, &failure.reason, None))
}

/// The resolving body of the activated block of a lowered first line.
fn body(definition: &Definition) -> &[Node] {
    let [
        Instruction::Kernel {
            node: Node::Seq(nodes),
            ..
        },
    ] = definition.activated[0].program.instructions.as_slice()
    else {
        panic!("{:?}", definition.activated[0].program);
    };
    nodes
}

/// `Count(Result{0, filter, exile}) >= 1` after the exiling step.
fn reads_exiled_result(nodes: &[Node], atom: Atom) {
    reads_exiled_result_of(nodes, vec![atom]);
}

fn reads_exiled_result_of(nodes: &[Node], atoms: Vec<Atom>) {
    let [_, Node::If { condition, .. }] = nodes else {
        panic!("{nodes:?}")
    };
    assert_eq!(
        *condition,
        kir::Cond::Compare {
            left: kir::Amount::Count {
                set: SetExpr::Result {
                    step: 0,
                    filter: Pred(atoms),
                    destination: Some(kir::ZoneExpr::Exile),
                },
            },
            cmp: kir::Cmp::AtLeast,
            right: kir::Amount::fixed(1),
        }
    );
}

fn skip_printed_lines(skip: bool) {
    crate::compose::probe::with(|probe| probe.skip_printed_lines = skip);
}

/// "Exile target card from an opponent's graveyard. If it's a creature card,
/// draw a card" and "Exile the top card of target player's library. If it's
/// a land card, you gain 1 life": the condition reads the card the step
/// moved, in exile where the step put it (CR 608.2h), not the object's
/// characteristics wherever it went (CR 400.7). A negated card type stays
/// inside the read.
#[test]
fn a_present_read_of_the_one_exiled_card_counts_the_steps_result() {
    let portal = composed(&first_line(NEGATIVE_ZONE_PORTAL));
    let nodes = body(&portal);
    assert!(
        matches!(
            &nodes[0],
            Node::Do(Verb::Move {
                what: SetExpr::One {
                    object: kir::Ref::Target { slot: 0 }
                },
                to: Destination::Exile
            })
        ),
        "{nodes:?}"
    );
    let creature = CardKind::Creature;
    reads_exiled_result(nodes, Atom::Type { kind: creature });
    let noncreature = changed(&first_line(NEGATIVE_ZONE_PORTAL), |row| {
        let condition = &mut row["faces"][0]["result"]["abilities"][0]["effects"][1]["condition"];
        condition["filter"] = json!({"nonTypes": ["creature"], "cls": "card"});
    });
    skip_printed_lines(true);
    let negated = composed(&noncreature);
    reads_exiled_result(body(&negated), Atom::NotType { kind: creature });

    skip_printed_lines(false);
    // The exact row lowers, with its optional untap of the source decided
    // as the choice is offered (`kir::optional_feasible`, CR 701.26a).
    assert_eq!(code_at(SCRIB_NIBBLERS, 0), None);
    assert_eq!(code_at(SCRIB_NIBBLERS, 1), None);
    let nibblers = composed(&first_line(SCRIB_NIBBLERS));
    let nodes = body(&nibblers);
    assert!(
        matches!(
            &nodes[0],
            Node::Do(Verb::ExileLibraryTop { until: None, .. })
        ),
        "{nodes:?}"
    );
    reads_exiled_result(
        nodes,
        Atom::Type {
            kind: CardKind::Land,
        },
    );
}

/// Each neighbour fails one guard of the read and keeps its own meaning or
/// rejection: a past-tense read is the object's last-known information
/// (CR 608.2h), a later move makes it a new object (CR 400.7), several
/// exiled objects are not one "it", and a face-down exile hides the card
/// (CR 406.3).
#[test]
fn neighbours_that_fail_a_guard_keep_their_own_reading() {
    let edit = |change: &dyn Fn(&mut serde_json::Value)| {
        changed(&first_line(NEGATIVE_ZONE_PORTAL), |row| {
            change(&mut row["faces"][0]["result"]["abilities"][0]["effects"]);
        })
    };
    let past = edit(&|effects| effects[1]["condition"]["time"] = json!("previous"));
    let returned = edit(&|effects| {
        let back = json!({"effect": "move-zone", "what": {"ref": "it"},
            "to": {"zone": "hand", "owner": "your"}});
        effects[0]["steps"].as_array_mut().unwrap().push(back);
    });
    let two = edit(&|effects| effects[0]["steps"][0]["what"]["count"]["value"] = json!(2));
    let face_down = edit(&|effects| effects[0]["steps"][0]["faceDown"] = json!(true));
    skip_printed_lines(true);
    let codes = [&returned, &two, &face_down].map(|edited| code_at(edited, 0));
    let past = composed(&past);
    skip_printed_lines(false);
    assert_eq!(
        codes.each_ref().map(Option::as_deref),
        [
            Some("account:account_ref_ambiguous"),
            Some("compose.control:condition_object_now"),
            Some("verb:exile:exiled_state"),
        ]
    );
    // The past-tense read keeps the shared condition lowering, on the target.
    let instructions = &past.activated[0].program.instructions;
    assert!(
        matches!(
            instructions.as_slice(),
            [
                _,
                Instruction::Kernel {
                    node: Node::If {
                        condition: kir::Cond::Satisfies {
                            object: kir::Ref::Target { slot: 0 },
                            ..
                        },
                        ..
                    },
                    ..
                }
            ]
        ),
        "{instructions:?}"
    );
}

/// Frozen rows the read leaves located: each keeps its existing first
/// blocker.
#[test]
fn frozen_reads_outside_the_guards_stay_located() {
    for (raw, index, code) in [
        // A cast-time read of what resolution will exile (CR 601.3e).
        (NIVIX, 1, "account:account_ref_moved"),
        (LORD_OF_THE_VOID, 1, "account:account_ref_moved"),
        // The last move before the read is not the exile.
        (ESSENCE_FLUX, 0, "account:account_ref_ambiguous"),
        // Past tense: what was dealt damage.
        (SOLD_OUT, 0, "compose.control:condition_damage_history"),
        // A read of the card a selection found.
        (
            KANG_PRIME,
            1,
            "account:account_vocabulary_condition_has_keyword",
        ),
        // "Otherwise" over a result that may be empty.
        (CHAOS_HARLEQUIN, 0, "compose.control:sentence_shape"),
    ] {
        assert_eq!(code_at(raw, index).as_deref(), Some(code), "{raw:.80}");
    }
}

/// Only verbs and payments that move no object may sit between the exile
/// and the read: a sacrifice or discard payment (CR 701.21a, 701.9a) moves
/// one even when the paid-for effect does not.
#[test]
fn a_payment_that_moves_an_object_ends_the_exiled_read() {
    let gain = Node::Do(Verb::GainLife {
        player: kir::PlayerExpr::you(kir::Context::Activated),
        amount: kir::Amount::fixed(1),
    });
    let pays = |payment| Node::IfPays {
        payer: kir::PlayerExpr::you(kir::Context::Activated),
        payment,
        required: false,
        node: Box::new(gain.clone()),
    };
    let mana = pays(kir::ResolutionCost::mana(mtg_contracts::ManaCost {
        generic: 1.into(),
        colored: vec![],
    }));
    let life = pays(kir::ResolutionCost::PayLife {
        amount: kir::Amount::fixed(2),
    });
    let sacrifice = pays(kir::ResolutionCost::chosen(
        mtg_contracts::ChosenCostAction::Sacrifice,
        1,
        Pred::creatures(),
    ));
    let discard = pays(kir::ResolutionCost::chosen(
        mtg_contracts::ChosenCostAction::Discard,
        1,
        Pred(vec![Atom::Type {
            kind: CardKind::Artifact,
        }]),
    ));
    assert!(super::control::keeps_objects(&Node::Seq(vec![
        gain.clone(),
        mana.clone(),
        life
    ])));
    let mut nested = mana;
    if let Node::IfPays { node, .. } = &mut nested {
        **node = sacrifice.clone();
    }
    assert!(!super::control::keeps_objects(&nested));
    for moves in [sacrifice, discard] {
        assert!(!super::control::keeps_objects(&Node::Seq(vec![
            gain.clone(),
            moves
        ])));
    }
}

/// "Exile the top card of target player's library. Exile this creature. If
/// it's a land card, …", in one sentence or two: the read names the library
/// card, which is not what the last exile moved, so it never counts the
/// source's step. The account declines the mention first; the lowering
/// also reads only the last printed step's result.
#[test]
fn a_read_of_an_earlier_exile_does_not_count_a_later_one() {
    let source_too = changed(&first_line(SCRIB_NIBBLERS), |row| {
        let steps = &mut row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"];
        steps.as_array_mut().unwrap().push(json!({"effect": "exile",
            "what": {"ref": "this", "noun": "creature"}}));
    });
    let own_sentence = changed(&first_line(SCRIB_NIBBLERS), |row| {
        let effects = &mut row["faces"][0]["result"]["abilities"][0]["effects"];
        effects.as_array_mut().unwrap().insert(
            1,
            json!({"steps": [{"effect": "exile",
            "what": {"ref": "this", "noun": "creature"}}]}),
        );
    });
    skip_printed_lines(true);
    let codes = [&source_too, &own_sentence].map(|edited| code_at(edited, 0));
    skip_printed_lines(false);
    assert_eq!(
        codes.each_ref().map(Option::as_deref),
        [Some("account:account_ref_ambiguous"); 2]
    );
}

const STADIUM_TIDALMAGE: &str = record!("1c45e872-3af8-47a4-9dc7-a99c293338f8");

/// "You may draw a card. If you do, discard a card": the dependent sentence
/// reads the optional step's decision (CR 118.12), not the draw's result, so
/// a player who couldn't or didn't choose to draw doesn't discard. "If you
/// don't" negates the same read. After a mandatory draw there is no
/// decision to read, and the account still declines the sentence.
#[test]
fn if_you_do_reads_the_preceding_decision() {
    let tidalmage = composed(STADIUM_TIDALMAGE);
    let [
        Instruction::Kernel {
            node: Node::Seq(nodes),
            ..
        },
    ] = tidalmage.triggered[0].program.instructions.as_slice()
    else {
        panic!("{:?}", tidalmage.triggered[0].program);
    };
    let [
        Node::Optional { node: draw, .. },
        Node::If {
            condition,
            then,
            otherwise: None,
        },
    ] = nodes.as_slice()
    else {
        panic!("{nodes:?}");
    };
    assert!(matches!(**draw, Node::Do(Verb::Draw { .. })), "{draw:?}");
    assert!(matches!(**then, Node::Do(Verb::Discard { .. })), "{then:?}");
    let does = kir::Cond::Decision {
        step: 0,
        is: kir::StepDecision::Accepted,
    };
    assert_eq!(*condition, does);

    let dont = changed(STADIUM_TIDALMAGE, |row| {
        let effects = &mut row["faces"][0]["result"]["abilities"][0]["effects"];
        effects[1]["condition"]["condition"] = json!("you-dont");
        let printed = |text: &mut serde_json::Value| {
            *text = json!(
                text.as_str()
                    .unwrap()
                    .replace("If you do,", "If you don't,")
            );
        };
        printed(&mut row["source"]["oracle_text"]);
        for line in row["faces"][0]["result"]["lines"].as_array_mut().unwrap() {
            printed(&mut line["text"]);
        }
    });
    let dont = composed(&dont);
    let [
        Instruction::Kernel {
            node: Node::Seq(nodes),
            ..
        },
    ] = dont.triggered[0].program.instructions.as_slice()
    else {
        panic!("{:?}", dont.triggered[0].program);
    };
    let [_, Node::If { condition, .. }] = nodes.as_slice() else {
        panic!("{nodes:?}");
    };
    assert_eq!(
        *condition,
        kir::Cond::Not {
            condition: Box::new(does)
        }
    );

    let mandatory = changed(STADIUM_TIDALMAGE, |row| {
        let draw = &mut row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0];
        draw.as_object_mut().unwrap().remove("optional");
    });
    assert_eq!(
        code_at(&mandatory, 0).as_deref(),
        Some("account:account_decision_unlinked")
    );
}

/// "Exile the top card of your library. If it's a Goblin creature card, you
/// may cast that card until the end of your next turn" (and "If it's a
/// nonland card, you may cast that card this turn"): the reading sentence
/// joins the exile into one sequence, and the condition wraps only that
/// sentence's member, in place, so its grant still reads step 0 (CR 608.2c).
#[test]
fn a_condition_wraps_the_reading_member_of_a_joined_sequence() {
    for (raw, index, atoms, until) in [
        (
            RUNDVELT_HORDEMASTER,
            1,
            vec![
                Atom::Type {
                    kind: CardKind::Creature,
                },
                Atom::Subtype {
                    subtype: "Goblin".into(),
                },
            ],
            kir::Until::EndOfControllerNextTurn,
        ),
        (
            VANCES_BLASTING_CANNONS,
            0,
            vec![Atom::NotType {
                kind: CardKind::Land,
            }],
            kir::Until::EndOfTurn,
        ),
    ] {
        assert_eq!(code_at(raw, index), None);
        let definition = composed(raw);
        let ability = definition
            .triggered
            .iter()
            .find(|t| {
                matches!(t.program.instructions.as_slice(),
                [Instruction::Kernel { source_block, .. }] if *source_block as usize == index)
            })
            .expect("the exiling trigger");
        let [
            Instruction::Kernel {
                node: Node::Seq(nodes),
                ..
            },
        ] = ability.program.instructions.as_slice()
        else {
            panic!("{:?}", ability.program);
        };
        assert!(
            matches!(
                &nodes[..],
                [
                    Node::Do(Verb::ExileLibraryTop { .. }),
                    Node::If { then, otherwise: None, .. }
                ] if matches!(&**then, Node::Do(Verb::GrantPlay {
                    what: SetExpr::LiveResult { step: 0, zone: kir::ResultZone::Exile, .. },
                    until: found,
                    ..
                }) if *found == until)
            ),
            "{nodes:?}"
        );
        reads_exiled_result_of(nodes, atoms);
    }
}
