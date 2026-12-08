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
