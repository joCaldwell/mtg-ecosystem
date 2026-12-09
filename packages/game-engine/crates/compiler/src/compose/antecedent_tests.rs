//! Pronoun referents on exact frozen rows: the block account resolves each
//! pronoun and the trigger lowerer converts its answer, with the verb's own
//! checks. Each case has a neighbour with the opposite outcome. CR 110.1, 201.5, 400.7, 608.2b-c, 608.2h, 700.2,
//! 700.7. Player anaphors: CR 118.12, 603.2, 608.2c.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use crate::compile_frozen_witness as compile;
use crate::reference_trace::{Bound, Resolved, traced};
use crate::resolution::{RefEntry, ResolvedRef, ResolvedRefTarget};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const FABLED_HERO: &str = record!("f9fd9b1c-4c00-4db7-bbfe-7fd5d8bb9258");
const BLOODCRAZED_HOPLITE: &str = record!("b1f441ce-7619-4ab5-ab36-724ed0a76728");
const LAGONNA_BAND_TRAILBLAZER: &str = record!("09cc0faa-71d7-428b-9fc4-5ba09e244e89");
const SYGGS_COMMAND: &str = record!("7fe5baab-b182-4cd9-bea5-912ce9b1464a");
const EZURIS_PREDATION: &str = record!("d0dd425b-fdba-41b4-b9e6-f5161610bd7e");
const HAZEL_OF_THE_ROOTBLOOM: &str = record!("845b40b1-dc09-44fa-9910-22544c1424ba");
const MASSACRE_WURM: &str = record!("93cf50cf-0ecc-4d3e-abea-778c1ebacec4");
const SHEPHERD_OF_THE_CLOUDS: &str = record!("c0535854-e4e7-43e4-bc5c-7cc95fb17929");
const COURT_OF_ARDENVALE: &str = record!("be14d3be-295e-431c-b891-590164b730dd");
use crate::tests::CURRENT;

fn printed(kind: CardKind) -> Card<'static> {
    Card {
        kind,
        additional_types: &[],
        subtypes: &[],
    }
}

fn ability(raw: &str, index: usize) -> serde_json::Value {
    let row: serde_json::Value = serde_json::from_str(raw).unwrap();
    row["faces"][0]["result"]["abilities"][index].clone()
}

fn code(failure: &Failure) -> String {
    crate::coverage::reason_code(&failure.path, &failure.reason, None)
}

/// Lower one frozen triggered block of a creature card, recording every
/// pronoun binding.
fn lower_trigger_block(
    raw: &str,
    index: usize,
    effects: Option<Vec<serde_json::Value>>,
) -> (Result<TriggeredAbility, Failure>, Vec<Bound>) {
    lower_printed_block(CardKind::Creature, raw, index, effects)
}

/// Lower one frozen triggered block with `effects` (its own sentences unless
/// given), recording every pronoun binding. The block account resolves the
/// pronouns, as in composition.
fn lower_printed_block(
    kind: CardKind,
    raw: &str,
    index: usize,
    effects: Option<Vec<serde_json::Value>>,
) -> (Result<TriggeredAbility, Failure>, Vec<Bound>) {
    assert_eq!(ability(raw, index)["kind"], "triggered");
    let block = ability(raw, index);
    traced(|| {
        let (resolution, mut typed) = super::tests::accounted(raw, index, effects)?;
        // As in composition: modifiers come off before the table borrows
        // the block, whose nodes it then holds.
        let ast::Ability::Triggered(triggered) = &mut typed else {
            panic!("triggered block");
        };
        let modifiers = triggered.trigger.take_modifiers(false);
        let _references = crate::references::install(&typed, resolution.block_refs(index)?);
        let ast::Ability::Triggered(triggered) = &typed else {
            panic!("triggered block");
        };
        let ast::AbilityTriggered {
            trigger: event,
            effects,
            ..
        } = &**triggered;
        direct_sentences(effects)?;
        let condition = block
            .get("condition")
            .map(ast::Condition::deserialize)
            .transpose()
            .unwrap();
        trigger(
            &printed(kind),
            event,
            &modifiers,
            TriggerBody::Effects(effects),
            condition
                .as_ref()
                .map(|clause| (clause, resolution.block_refs(index).unwrap())),
            index,
            &crate::compose::vars::VarIds::default(),
        )
    })
}

fn bound(index: u32, resolved: Resolved) -> Bound {
    Bound {
        block: index,
        word: "it",
        resolved,
    }
}

/// "Whenever you cast a spell that targets this creature, put a +1/+1
/// counter on it": "it" is this creature (CR 201.5), never the spell on the
/// stack, which is not a permanent (CR 110.1). The trigger condition names
/// the source and the counter step acts on a permanent.
#[test]
fn heroic_it_names_the_targeted_source_not_the_cast_spell() {
    for (raw, index) in [
        (FABLED_HERO, 1),
        (BLOODCRAZED_HOPLITE, 0),
        (LAGONNA_BAND_TRAILBLAZER, 0),
    ] {
        let (lowered, trace) = lower_trigger_block(raw, index, None);
        let ability = lowered.unwrap();
        assert!(matches!(
            ability.condition.pattern(),
            EventPattern::Cast {
                targets_source: true,
                ..
            }
        ));
        assert_eq!(trace, [bound(index as u32, Resolved::Source)]);
        assert_eq!(
            ability.program.instructions[0].verb(),
            Some(&Verb::put_counters(
                SetExpr::source(),
                kir::CounterKind::PlusOnePlusOne,
                Amount::fixed(1)
            ))
        );
    }
}

/// CR 700.2: Sygg's Command's "Tap target creature. Put a stun counter on
/// it." is its own mode. Chosen with "create a token that's a copy of target
/// Merfolk you control", the shared program already holds the Merfolk, but
/// "it" still means the creature this mode tapped.
#[test]
fn a_later_modes_pronoun_sees_only_its_own_targets() {
    let (resolution, typed) = super::tests::accounted(SYGGS_COMMAND, 0, None).unwrap();
    let _references = crate::references::install(&typed, resolution.block_refs(0).unwrap());
    let ast::Ability::Spell(spell) = &typed else {
        panic!("spell block");
    };
    let ast::Effect::Modal(modal) = &spell.effects[0].steps[0] else {
        panic!("modal step");
    };
    let option = |i: usize| &modal.options[i].effects;
    let mut selection = SpellProgram::instructions(SpellTiming::Instant);
    // The first mode's announced Merfolk, as the combined selection holds
    // it (its copy-token step has no lowering of its own).
    bind_target(
        &mut selection,
        &mut BTreeMap::new(),
        "line:1:8",
        TargetDomain::BattlefieldPermanent,
    )
    .unwrap();
    let (lowered, trace) =
        traced(|| modal::append_mode(&mut selection, option(3), 0, &VarIds::default()));
    lowered.unwrap();
    assert_eq!(selection.targets.len(), 2);
    assert_eq!(
        trace,
        [bound(
            0,
            Resolved::Target {
                selection: selection.targets[1].selection_id.clone()
            }
        )]
    );
    assert_eq!(
        selection.instructions.last().and_then(Instruction::verb),
        Some(&Verb::put_counters(
            SetExpr::target(1),
            kir::CounterKind::Stun,
            Amount::fixed(1)
        ))
    );
    // Neighbour: without its own targeting sentence the mode's "it" still
    // names that sentence's target, which this lowering never announced, so
    // it rejects rather than reach the earlier mode's creature.
    let mut selection = SpellProgram::instructions(SpellTiming::Instant);
    bind_target(
        &mut selection,
        &mut BTreeMap::new(),
        "line:1:8",
        TargetDomain::BattlefieldPermanent,
    )
    .unwrap();
    let stun = crate::references::copied_sentences(&option(3)[1..], vec![option(3)[1].clone()]);
    assert_eq!(
        code(&modal::append_mode(&mut selection, &stun, 0, &VarIds::default()).unwrap_err()),
        "operand:object:target:unbound"
    );
}

/// CR 700.2, 608.2h: "you gain life equal to the life lost this way" reads
/// the life loss of its own mode. In a selection where an earlier chosen
/// mode made opponents lose life, a later mode cannot read that loss, so it
/// rejects; the same two steps in one mode link.
#[test]
fn life_lost_this_way_reads_only_its_own_mode() {
    let lose = ast::Sentence::deserialize(serde_json::json!({"steps": [{"effect": "lose-life",
        "who": {"player": "each-opponent"}, "amount": {"amount": "fixed", "value": 2}}]}))
    .unwrap();
    let gain = ast::Sentence::deserialize(
        serde_json::json!({"steps": [{"effect": "gain-life", "who": {"player": "you"},
        "amount": {"amount": "event-quantity", "event": "life-change", "scope": "this-way",
            "change": "lost"}}]}),
    )
    .unwrap();
    let mut selection = SpellProgram::instructions(SpellTiming::Instant);
    modal::append_mode(
        &mut selection,
        std::slice::from_ref(&lose),
        0,
        &VarIds::default(),
    )
    .unwrap();
    assert!(
        modal::append_mode(
            &mut selection,
            std::slice::from_ref(&gain),
            0,
            &VarIds::default()
        )
        .is_err_and(|failure| {
            failure
                .reason
                .contains("no dominating life-change projection")
        })
    );
    // Neighbour: one mode prints both steps, so the gain reads the loss.
    let mut selection = SpellProgram::instructions(SpellTiming::Instant);
    modal::append_mode(&mut selection, &[lose, gain], 0, &VarIds::default()).unwrap();
    let [
        Instruction::Kernel {
            node: kir::Node::Seq(nodes),
            ..
        },
    ] = selection.instructions.as_slice()
    else {
        panic!("one linked life change: {:?}", selection.instructions);
    };
    assert!(matches!(
        nodes.as_slice(),
        [
            kir::Node::Do(Verb::LoseLife { .. }),
            kir::Node::Do(Verb::GainLife { .. })
        ]
    ));
}

/// The block account's object references of one block, by path.
fn account_refs(
    raw: &str,
    index: usize,
    effects: Option<Vec<serde_json::Value>>,
) -> Result<BTreeMap<String, ResolvedRef>, Failure> {
    let (resolution, _) = super::tests::accounted(raw, index, effects)?;
    Ok(resolution
        .block_refs(index)?
        .iter()
        .filter_map(|entry| match entry {
            RefEntry::Ref(row) => Some((row.path.clone(), row.r#ref.as_ref().clone())),
            _ => None,
        })
        .collect())
}

fn first_target() -> ResolvedRef {
    ResolvedRef::Target(Box::new(ResolvedRefTarget { slot: 0 }))
}

/// CR 608.2c: Ezuri's Predation's "those tokens" ties the created tokens
/// with the "for each" group; noun agreement does not yet separate them, so
/// the reference stays ambiguous rather than picking one.
#[test]
fn created_tokens_tied_with_a_for_each_group_stay_ambiguous() {
    let failure = account_refs(EZURIS_PREDATION, 0, None).unwrap_err();
    assert_eq!(code(&failure), "account:account_ref_ambiguous");
}

/// CR 614.6, 608.2c: Hazel of the Rootbloom's "create a token that's a copy
/// of target token you control. If that token is a Squirrel, instead create
/// two tokens that are copies of it." The replaced event never happens, so
/// the "instead" event's "it" is the target, never the token the original
/// event would have made. The X mana ability (line 0) is dropped so the
/// account reaches the trigger.
#[test]
fn an_instead_event_does_not_see_its_original_events_token() {
    let edited = super::tests::edit_source(HAZEL_OF_THE_ROOTBLOOM, |row| {
        let text = row["source"]["oracle_text"].as_str().unwrap();
        let rest = text.split_once('\n').unwrap().1.to_owned();
        row["source"]["oracle_text"] = rest.into();
        let result = &mut row["faces"][0]["result"];
        result["abilities"].as_array_mut().unwrap().remove(0);
        result["lines"].as_array_mut().unwrap().remove(0);
    });
    let card = super::tests::edited_card(accepted_manifest(CURRENT).unwrap(), &edited).unwrap();
    let (resolution, _) = block_account::account(&card).unwrap();
    let refs: BTreeMap<String, ResolvedRef> = resolution
        .block_refs(0)
        .unwrap()
        .iter()
        .filter_map(|entry| match entry {
            RefEntry::Ref(row) => Some((row.path.clone(), row.r#ref.as_ref().clone())),
            _ => None,
        })
        .collect();
    assert_eq!(refs["/effects/0/steps/0/condition/what"], first_target());
    assert_eq!(
        refs["/effects/0/steps/0/instead/0/token/copyOf"],
        first_target()
    );
}

fn entry(entries: &[serde_json::Value], path: &str) -> serde_json::Value {
    let found: Vec<_> = entries.iter().filter(|e| e["path"] == path).collect();
    let [one] = found.as_slice() else {
        panic!("{path}: {entries:?}");
    };
    (*one).clone()
}

/// A negation hides only the players it mentions; a reference inside it
/// still resolves. Massacre Wurm's "that player loses 2 life", edited to
/// add "unless that player is the monarch" (CR 724.1): the "that player"
/// inside the `not` is the dying creature's controller, as the step's is.
#[test]
fn a_reference_inside_a_negation_still_resolves() {
    let row: serde_json::Value = serde_json::from_str(MASSACRE_WURM).unwrap();
    let mut effects = row["faces"][0]["result"]["abilities"][1]["effects"]
        .as_array()
        .unwrap()
        .clone();
    effects[0]["condition"] = serde_json::json!({"condition": "not", "of": {
        "condition": "designation", "who": {"player": "that-player"},
        "designation": "monarch"}});
    effects[0]["conditionPosition"] = "after".into();
    let (resolution, _) = super::tests::accounted(MASSACRE_WURM, 1, Some(effects)).unwrap();
    let refs: Vec<_> = resolution
        .block_refs(1)
        .unwrap()
        .iter()
        .map(|entry| serde_json::to_value(entry).unwrap())
        .collect();
    let controller =
        serde_json::json!({"ref": "event-player", "role": "controller-of-event-object"});
    for path in ["/effects/0/condition/of/who", "/effects/0/steps/0/who"] {
        assert_eq!(entry(&refs, path)["ref"], controller, "{path}");
    }
}

/// "Return target permanent card with mana value 3 or less from your
/// graveyard to your hand. Return that card to the battlefield instead if
/// [C]" (Shepherd of the Clouds; Court of Ardenvale): "that card" is the
/// one announced target, which enters under your control through the
/// printed target's own move (CR 110.2a, 608.2c, 614.15), type-blind.
#[test]
fn that_card_from_your_graveyard_enters_as_the_announced_target() {
    for (raw, selection) in [
        (SHEPHERD_OF_THE_CLOUDS, "line:1:6"),
        (COURT_OF_ARDENVALE, "line:1:8"),
    ] {
        let (compiled, trace) = traced(|| compile(CURRENT, raw));
        let CompileResult::Lowered { definition } = compiled else {
            panic!("{selection} must lower: {compiled:?}");
        };
        let program = &definition.triggered.last().unwrap().program;
        assert!(matches!(
            program.targets.as_slice(),
            [target] if target.domain == TargetDomain::OwnGraveyardCard
        ));
        assert_eq!(
            trace,
            [Bound {
                block: 1,
                word: "that",
                resolved: Resolved::Target {
                    selection: selection.into()
                },
            }]
        );
        let card = SetExpr::target(0);
        let [
            Instruction::Kernel {
                node:
                    kir::Node::If {
                        then,
                        otherwise: Some(otherwise),
                        ..
                    },
                ..
            },
        ] = program.instructions.as_slice()
        else {
            panic!("unexpected program {program:?}");
        };
        assert_eq!(
            **then,
            kir::Node::Do(Verb::Move {
                what: card.clone(),
                to: kir::Destination::Battlefield {
                    controller: PlayerExpr::you(Context::Triggered),
                    tapped: false,
                    counters: vec![],
                },
            })
        );
        assert_eq!(
            **otherwise,
            kir::Node::Do(Verb::Move {
                what: card,
                to: kir::Destination::OwnerHand,
            })
        );
    }
}

/// `raw`'s frozen row compiled whole: lowered, or its rejection reason.
fn compiled(raw: &str) -> Result<(), String> {
    match super::tests::compile(CURRENT, &super::tests::edit_source(raw, |_| {})) {
        CompileResult::Lowered { .. } => Ok(()),
        CompileResult::Unsupported { reason, .. } | CompileResult::Invalid { reason, .. } => {
            Err(reason)
        }
    }
}

const KITESAIL_APPRENTICE: &str = record!("c2157f2c-a3a4-47aa-b33e-b2c65e11c2e5");
const NOVICE_KNIGHT: &str = record!("916d2a0d-1c3e-4102-958d-524b6b4df509");
const HOPE_AGAINST_HOPE: &str = record!("553b9606-0519-4b85-b6ae-acc126e537e1");

/// Neighbours: an "it" the account resolves to anything but the source keeps
/// its rejection. Hope Against Hope's "it" is the enchanted creature, and the
/// condition rejects first. Edited Kitesail Apprentice and Novice Knight rows
/// whose condition names the enchanted creature resolve "it" to that
/// creature and keep the attachment-kind rejection. The scope's own refusal
/// of a target, attached-to, scoped or unresolved "it" is
/// `operand_tests::static_it_scope_reads_only_the_unscoped_source`.
#[test]
fn it_naming_another_object_in_a_static_keeps_its_rejection() {
    assert_eq!(
        compiled(HOPE_AGAINST_HOPE),
        Err("static:conditional:is_filter".into())
    );
    let enchanted = serde_json::json!({"ref": "enchanted", "noun": "creature"});
    let edit = |raw: &str,
                index: usize,
                field: &dyn Fn(&mut serde_json::Value) -> &mut serde_json::Value| {
        super::tests::edit_source(raw, |row| {
            let result = &mut row["faces"][0]["result"];
            *field(&mut result["abilities"][index]["effect"]["condition"]) = enchanted.clone();
            let abilities = result["abilities"].as_array().unwrap().clone();
            for (line, ability) in abilities.into_iter().enumerate() {
                result["lines"][line]["ability"] = ability;
            }
        })
    };
    for edited in [
        edit(KITESAIL_APPRENTICE, 0, &|condition| &mut condition["what"]),
        edit(NOVICE_KNIGHT, 1, &|condition| {
            &mut condition["conditions"][1]["what"]
        }),
    ] {
        match super::tests::compile(CURRENT, &edited) {
            CompileResult::Unsupported { reason, .. } => {
                assert_eq!(reason, "static:attachment-kind")
            }
            other => panic!("{other:?}"),
        }
    }
}
