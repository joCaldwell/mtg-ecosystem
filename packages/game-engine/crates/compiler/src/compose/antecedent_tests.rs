//! Pronoun referents on exact frozen rows: the block account resolves each
//! pronoun and the trigger lowerer converts its answer, with the verb's own
//! checks. Each case has a neighbour with the opposite outcome. CR 110.1, 201.5, 400.7, 608.2b-c, 608.2h, 700.2,
//! 700.7. Player anaphors: CR 118.12, 603.2, 608.2c.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use crate::compile_frozen_witness as compile;
use crate::reference_trace::{Bound, Resolved, traced};
use crate::resolution::{
    RefEntry, ResolvedRef, ResolvedRefSource, ResolvedRefStepResult, ResolvedRefTarget,
    StepResultRole,
};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const FABLED_HERO: &str = record!("f9fd9b1c-4c00-4db7-bbfe-7fd5d8bb9258");
const BLOODCRAZED_HOPLITE: &str = record!("b1f441ce-7619-4ab5-ab36-724ed0a76728");
const LAGONNA_BAND_TRAILBLAZER: &str = record!("09cc0faa-71d7-428b-9fc4-5ba09e244e89");
const INFERNAL_PET: &str = record!("831b7dad-ab5a-4980-a52d-65c5633d474a");
const FEARLESS_FLEDGLING: &str = record!("75ae9b87-7137-47a0-b3e1-8915ccd0edf1");
const GILDED_SCUTTLER: &str = record!("093f6123-6b1d-456f-a526-8740bc969b4e");
const SYGGS_COMMAND: &str = record!("7fe5baab-b182-4cd9-bea5-912ce9b1464a");
const BRIGHTMARE: &str = record!("32025108-0dba-40bd-88db-5fcc48e3d054");
const ORIMS_THUNDER: &str = record!("380429d5-82db-449c-b9b9-3e82ab987972");
const JILT: &str = record!("382bc554-d170-4c19-82dd-829f254e855e");
const OLIVIA_MOBILIZED_FOR_WAR: &str = record!("1f8d387e-e4bb-4e76-a173-f46f7b107b95");
const WEDDING_ANNOUNCEMENT: &str = record!("259ac30c-cc05-4c04-9b23-71283f84b808");
const LLANOWAR_EMPATH: &str = record!("0f71416c-e244-48b4-acbe-2a8ef540db0f");
const ANAX_HARDENED_IN_THE_FORGE: &str = record!("e23cd06d-1360-4e5d-aecc-adf902bede69");
const EZURIS_PREDATION: &str = record!("d0dd425b-fdba-41b4-b9e6-f5161610bd7e");
const HAZEL_OF_THE_ROOTBLOOM: &str = record!("845b40b1-dc09-44fa-9910-22544c1424ba");
const LANDSCAPER_COLOS: &str = record!("144bef8b-3583-4e98-9285-a1965e7e17f8");
const MISINFORMATION: &str = record!("03dc8820-ec10-42c1-8200-d323cfcbf2b0");
const PATIENT_REBUILDING: &str = record!("df9fe645-6f7b-44a0-ab69-b68cb7e525cd");
const RHYSTIC_STUDY: &str = record!("53236dd7-845a-444c-96d5-f41ed7325d8f");
const MASSACRE_WURM: &str = record!("93cf50cf-0ecc-4d3e-abea-778c1ebacec4");
const DALEK_DRONE: &str = record!("95d018f4-7f97-4b2c-abb4-cef69031caa1");
const TREACHEROUS_TERRAIN: &str = record!("eced76b8-b29a-4c89-b77a-cbae99f56cb7");
const STRATEGIC_BETRAYAL: &str = record!("0127c13f-7b0f-44c3-8b35-97f306c5f239");
const CURSE_OF_OPULENCE: &str = record!("ba0d3df2-3acf-46d7-8d64-8d67d1579adc");
const LAQUATUSS_CHAMPION: &str = record!("693ddb18-00d2-4784-90a0-701a64195034");
const STARSCREAM: &str = record!("3e924a35-0e08-4050-b33a-a143d2ab5aea");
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
            Some(&Verb::PutCounters {
                on: SetExpr::source(),
                counter: kir::CounterKind::PlusOnePlusOne,
                amount: Amount::fixed(1),
            })
        );
    }
}

/// "Put a +1/+1 counter on this creature and it gains flying" (Infernal
/// Pet, on a cast) and "put a +1/+1 counter on this creature. It gains
/// flying" (Fearless Fledgling, on a land entering): the earlier step names
/// the source after the trigger's event subject, so "it" is this creature,
/// not the spell or the land. The account binds it to the source, and the
/// grant reads that answer (CR 608.2c, 700.7).
#[test]
fn it_after_a_step_naming_the_source_binds_the_source() {
    for (raw, index) in [(INFERNAL_PET, 0), (FEARLESS_FLEDGLING, 0)] {
        let (lowered, _) = lower_trigger_block(raw, index, None);
        let ability = lowered.unwrap();
        assert!(matches!(
            ability.program.instructions.as_slice(),
            [put, gain] if put.verb() == Some(&Verb::PutCounters {
                on: SetExpr::source(),
                counter: kir::CounterKind::PlusOnePlusOne,
                amount: Amount::fixed(1),
            }) && gain.verb() == Some(&Verb::Continuous {
                what: SetExpr::source(),
                changes: vec![kir::Change::AddKeywords {
                    keywords: vec![KeywordAbility::Flying],
                }],
                until: kir::Until::EndOfTurn,
            })
        ));
    }
}

/// Neighbour: "tap target creature an opponent controls and put a stun
/// counter on it" acts on the target nothing moved.
#[test]
fn acting_on_an_unmoved_target_binds_it() {
    let (lowered, trace) = lower_trigger_block(GILDED_SCUTTLER, 1, None);
    let ability = lowered.unwrap();
    assert_eq!(
        trace,
        [bound(
            1,
            Resolved::Target {
                selection: "line:1:6".into()
            }
        )]
    );
    assert_eq!(
        ability.program.instructions[1].verb(),
        Some(&Verb::PutCounters {
            on: SetExpr::target(0),
            counter: kir::CounterKind::Stun,
            amount: Amount::fixed(1),
        })
    );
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
        Some(&Verb::PutCounters {
            on: SetExpr::target(1),
            counter: kir::CounterKind::Stun,
            amount: Amount::fixed(1),
        })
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

/// CR 608.2b, 608.2h: Brightmare's "you gain life equal to that creature's
/// power" reads its up-to-one target directly, so the verb skips when no
/// target was chosen. Inside a sum or a product the other terms still have
/// values ("gain 2 life plus that creature's power"), so the tier rejects
/// rather than gain nothing.
#[test]
fn up_to_one_target_life_reads_admit_only_the_target_read_itself() {
    use mtg_contracts::kir::{ExecutionTier, definition_tiers};
    let CompileResult::Lowered { definition } = compile(CURRENT, BRIGHTMARE) else {
        panic!("Brightmare must lower");
    };
    assert!(
        definition_tiers(&definition)
            .unwrap()
            .admits(ExecutionTier::Executes)
    );
    let read = Amount::StatOf {
        object: Ref::Target { slot: 0 },
        stat: kir::Stat::Power,
    };
    for amount in [
        Amount::Sum {
            terms: vec![Amount::fixed(2), read.clone()],
        },
        Amount::Times {
            factor: 2.into(),
            of: Box::new(read.clone()),
        },
    ] {
        let mut changed = definition.clone();
        let program = &mut changed.triggered[0].program;
        let Some(Instruction::Kernel {
            node: kir::Node::Do(Verb::GainLife { amount: slot, .. }),
            ..
        }) = program.instructions.get_mut(1)
        else {
            panic!("unexpected Brightmare program {program:?}");
        };
        assert_eq!(*slot, read);
        *slot = amount;
        assert_eq!(
            definition_tiers(&changed).unwrap_err(),
            kir::KirError::Unaudited(
                "cell:target:up_to_requires_trailing_independent_object_leaves".into()
            )
        );
    }
}

/// CR 107.3: X read inside a quoted granted ability's nested amount is a
/// read of X by the granting step.
#[test]
fn a_nested_x_inside_a_quoted_ability_is_read() {
    let this = serde_json::json!({"ref": "this", "noun": "creature"});
    let quoted = serde_json::json!({
        "effect": "gain-abilities",
        "what": {"ref": "target", "filter": {"types": ["creature"]},
            "count": {"amount": "fixed", "value": 1}},
        "abilities": [{"gained": "quoted", "ability": {
            "kind": "activated",
            "costs": [],
            "effects": [{"steps": [{"effect": "sacrifice", "who": {"player": "you"},
                "what": this}]}],
        }}],
        "duration": {"duration": "end-of-turn"},
    });
    let reads_x = |value| crate::step_shape::reads_x(&serde_json::from_value(value).unwrap());
    assert!(!reads_x(quoted.clone()));
    let mut nested = quoted;
    nested["abilities"][0]["ability"]["effects"][0]["steps"][0] = serde_json::json!({
        "effect": "draw",
        "who": {"player": "you"},
        "amount": {"amount": "half", "of": {"amount": "x"}, "round": "up"},
    });
    assert!(reads_x(nested));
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

/// CR 700.2, 608.2c: "draw a card for each card discarded this way" reads
/// the discard of its own mode. An earlier chosen mode's discard in the
/// shared program is neither a competing producer nor a fallback one.
#[test]
fn discarded_this_way_reads_only_its_own_mode() {
    let discard = |who: &str| {
        serde_json::json!({"effect": "discard", "who": {"player": who},
            "what": {"ref": "filter", "filter": {"cls": "card"},
                "count": {"amount": "fixed", "value": 1}}})
    };
    let draw = serde_json::json!({"effect": "draw", "who": {"player": "you"},
        "amount": {"amount": "count", "of": {"cls": "card",
            "relation": {"relation": "event-result", "event": "discard", "scope": "this-way"}}}});
    let earlier =
        ast::Sentence::deserialize(serde_json::json!({"steps": [discard("each-opponent")]}))
            .unwrap();
    let own =
        ast::Sentence::deserialize(serde_json::json!({"steps": [discard("you"), draw.clone()]}))
            .unwrap();
    let mut selection = SpellProgram::instructions(SpellTiming::Instant);
    modal::append_mode(
        &mut selection,
        std::slice::from_ref(&earlier),
        0,
        &VarIds::default(),
    )
    .unwrap();
    modal::append_mode(
        &mut selection,
        std::slice::from_ref(&own),
        0,
        &VarIds::default(),
    )
    .unwrap();
    let [
        Instruction::Kernel {
            node: kir::Node::Do(opponents),
            ..
        },
        Instruction::Kernel {
            node: kir::Node::Seq(linked),
            ..
        },
    ] = selection.instructions.as_slice()
    else {
        panic!(
            "the later mode links its own discard: {:?}",
            selection.instructions
        );
    };
    assert!(opponents.evaluated().is_some());
    assert_eq!(linked.len(), 2);
    // Neighbour: a mode with no discard of its own cannot read the earlier
    // mode's.
    let alone = ast::Sentence::deserialize(serde_json::json!({"steps": [draw]})).unwrap();
    let mut selection = SpellProgram::instructions(SpellTiming::Instant);
    modal::append_mode(
        &mut selection,
        std::slice::from_ref(&earlier),
        0,
        &VarIds::default(),
    )
    .unwrap();
    assert_eq!(
        code(
            &modal::append_mode(
                &mut selection,
                std::slice::from_ref(&alone),
                0,
                &VarIds::default()
            )
            .unwrap_err()
        ),
        "operand:result:unbound_event_result"
    );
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

fn spell_source() -> ResolvedRef {
    ResolvedRef::Source(Box::new(ResolvedRefSource {}))
}

fn first_target() -> ResolvedRef {
    ResolvedRef::Target(Box::new(ResolvedRefTarget { slot: 0 }))
}

/// CR 608.2c, 201.5: "If this spell was kicked, it deals damage ..."
/// (Orim's Thunder, Jilt): the leading condition mentions this spell before
/// "it", and nothing else in the sentence does, so "it" is the spell, not
/// the permanent the first sentence destroyed or returned. Orim's Thunder's
/// "that permanent's mana value" still reads the destroyed target.
#[test]
fn a_leading_conditions_source_is_its_sentences_it() {
    for raw in [ORIMS_THUNDER, JILT] {
        let refs = account_refs(raw, 1, None).unwrap();
        assert_eq!(refs["/effects/1/steps/0/source"], spell_source());
    }
    let refs = account_refs(ORIMS_THUNDER, 1, None).unwrap();
    assert_eq!(refs["/effects/1/steps/0/amount/of"], first_target());
}

/// Neighbours of the leading-condition rule, each keeping the earlier
/// ranking (the first sentence's acted-on target):
/// - a trailing condition ("it deals damage ... if this spell was kicked")
///   comes after "it" in printed order;
/// - a second object mentioned before "it" in the same sentence ("tap that
///   permanent") leaves two candidates, so salience is not decided by the
///   sentence.
#[test]
fn a_trailing_or_shared_condition_mention_keeps_the_earlier_ranking() {
    let row: serde_json::Value = serde_json::from_str(ORIMS_THUNDER).unwrap();
    let effects = row["faces"][0]["result"]["abilities"][1]["effects"]
        .as_array()
        .unwrap()
        .clone();
    let mut trailing = effects.clone();
    trailing[1]["conditionPosition"] = "after".into();
    let refs = account_refs(ORIMS_THUNDER, 1, Some(trailing)).unwrap();
    assert_eq!(refs["/effects/1/steps/0/source"], first_target());

    let mut shared = effects;
    let tap = serde_json::json!({
        "effect": "tap",
        "what": {"ref": "that", "filter": {"cls": "permanent"}}
    });
    shared[1]["steps"].as_array_mut().unwrap().insert(0, tap);
    let refs = account_refs(ORIMS_THUNDER, 1, Some(shared)).unwrap();
    assert_eq!(refs["/effects/1/steps/0/what"], first_target());
    assert_eq!(refs["/effects/1/steps/1/source"], first_target());
}

/// CR 608.2c: Olivia's "put a +1/+1 counter on that creature and it gains
/// haste ... It becomes a Vampire": "that creature" is the entering
/// creature, the one object the sentence mentions before either "it", so
/// both name it rather than the card the earlier sentence discarded. With
/// no mention in its own sentence, "it gains haste" still rejects as the
/// moved card.
#[test]
fn an_earlier_instructions_object_is_its_sentences_it() {
    let refs = account_refs(OLIVIA_MOBILIZED_FOR_WAR, 1, None).unwrap();
    let entered = &refs["/effects/1/steps/0/on"];
    assert!(
        matches!(entered, ResolvedRef::EventObject(_)),
        "{entered:?}"
    );
    assert_eq!(&refs["/effects/1/steps/1/what"], entered);
    assert_eq!(&refs["/effects/1/steps/2/what"], entered);

    let row: serde_json::Value = serde_json::from_str(OLIVIA_MOBILIZED_FOR_WAR).unwrap();
    let mut effects = row["faces"][0]["result"]["abilities"][1]["effects"]
        .as_array()
        .unwrap()
        .clone();
    effects[1]["steps"].as_array_mut().unwrap().remove(0);
    let failure = account_refs(OLIVIA_MOBILIZED_FOR_WAR, 1, Some(effects)).unwrap_err();
    assert_eq!(code(&failure), "account:account_ref_moved");
}

/// CR 400.7, 608.2c: an instruction that creates a token changes no other
/// object's identity. Wedding Announcement's "Otherwise, create a 1/1 Human
/// token" comes before "transform it", and "it" is still this enchantment,
/// the one object the sentence's condition names.
#[test]
fn a_created_token_leaves_a_later_it_on_the_source() {
    let refs = account_refs(WEDDING_ANNOUNCEMENT, 0, None).unwrap();
    assert_eq!(refs["/effects/2/condition/what"], spell_source());
    assert_eq!(refs["/effects/2/steps/0/what"], spell_source());
}

/// CR 608.2c, 207.2a: Llanowar Empath's "Scry 2, then reveal the top card
/// of your library. If it's a creature card, put it into your hand." Scry
/// prints no noun for the cards it looks at, so "it" is the revealed card,
/// the one object an earlier instruction names.
#[test]
fn a_keyword_action_introduces_no_candidate() {
    let refs = account_refs(LLANOWAR_EMPATH, 0, None).unwrap();
    let revealed = ResolvedRef::StepResult(Box::new(ResolvedRefStepResult {
        step: "/effects/0/steps/1".into(),
        role: StepResultRole::Objects,
    }));
    assert_eq!(refs["/effects/1/condition/what"], revealed);
    assert_eq!(refs["/effects/1/steps/0/what"], revealed);
}

/// CR 608.2c, 614.6: a created object exists only for the instructions after
/// its own. Anax's "If that creature had power 4 or greater, create two of
/// those tokens instead" is checked before either creation, so "that
/// creature" never means the token its own original event creates. Its
/// one remaining candidate is the trigger's dying creature.
#[test]
fn a_replacement_condition_does_not_see_its_own_events_token() {
    let refs = account_refs(ANAX_HARDENED_IN_THE_FORGE, 1, None).unwrap();
    assert_eq!(
        serde_json::to_value(&refs["/effects/0/steps/0/condition/what"]).unwrap(),
        serde_json::json!({"ref": "event-object", "role": "dies"})
    );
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

/// Every reference entry of block `block` of face `face`, as serialized
/// (object and player references, derived players, evaluated reads).
fn face_entries(
    edited: &super::tests::EditedSource,
    face: usize,
    block: usize,
) -> Result<Vec<serde_json::Value>, Failure> {
    let card = super::tests::edited_card(accepted_manifest(CURRENT).unwrap(), edited)?;
    let (mut resolution, _) = block_account::account(&card)?;
    resolution.select_face(face)?;
    Ok(resolution
        .block_refs(block)?
        .iter()
        .map(|entry| serde_json::to_value(entry).unwrap())
        .collect())
}

fn entries(raw: &str, block: usize) -> Result<Vec<serde_json::Value>, Failure> {
    face_entries(&super::tests::edit_source(raw, |_| {}), 0, block)
}

fn entry(entries: &[serde_json::Value], path: &str) -> serde_json::Value {
    let found: Vec<_> = entries.iter().filter(|e| e["path"] == path).collect();
    let [one] = found.as_slice() else {
        panic!("{path}: {entries:?}");
    };
    (*one).clone()
}

fn target_owner(path: &str) -> serde_json::Value {
    serde_json::json!({"path": path,
        "derived": {"relation": "owner", "of": {"ref": "target", "slot": 0}}})
}

fn target_player(path: &str) -> serde_json::Value {
    serde_json::json!({"path": path, "ref": {"ref": "target", "slot": 0}})
}

/// CR 608.2c: player anaphors resolve in printed order, not AST order.
/// Landscaper Colos's "put target card from an opponent's graveyard on the
/// bottom of their library" and Misinformation's "on top of their library"
/// print the target card before "their", while the AST path of the
/// destination (`/to`) sorts before the moved card's (`/what`). "their" is
/// the target card's owner.
#[test]
fn printed_order_puts_the_target_card_before_their_library() {
    for raw in [LANDSCAPER_COLOS, MISINFORMATION] {
        let card = super::tests::edited_card(
            accepted_manifest(CURRENT).unwrap(),
            &super::tests::edit_source(raw, |_| {}),
        )
        .unwrap();
        let starts = &card.faces[0].1.lines[0].node_starts;
        let (what, to) = ("/effects/0/steps/0/what", "/effects/0/steps/0/to");
        assert!(to < what);
        assert!(starts[what].unwrap() < starts[to].unwrap(), "{starts:?}");
        let refs = entries(raw, 0).unwrap();
        assert_eq!(
            entry(&refs, "/effects/0/steps/0/to/owner"),
            target_owner("/effects/0/steps/0/to/owner")
        );
    }
}

/// CR 608.2c: Patient Rebuilding's "you draw a card for each land card put
/// into their graveyard this way": "you" is never an antecedent, so
/// "their" is the target opponent that milled.
#[test]
fn their_skips_you_for_the_earlier_target_opponent() {
    let refs = entries(PATIENT_REBUILDING, 0).unwrap();
    let owner = "/effects/0/steps/1/forEach/relation/to/owner";
    assert_eq!(entry(&refs, owner), target_player(owner));
}

/// CR 603.2, 118.12: Rhystic Study's "you may draw a card unless that
/// player pays {1}": "you" is printed between the trigger's opponent and
/// "that player" but is never an antecedent, so the casting opponent pays.
#[test]
fn that_player_skips_you_for_the_trigger_player() {
    let refs = entries(RHYSTIC_STUDY, 0).unwrap();
    let caster = serde_json::json!({"ref": "event-player", "role": "caster"});
    for path in [
        "/effects/0/condition/who",
        "/effects/0/condition/cost/0/payer",
    ] {
        assert_eq!(entry(&refs, path)["ref"], caster, "{path}");
    }
}

/// CR 608.2c: a player named only through an object's filter is a mention.
/// Massacre Wurm's "Whenever a creature an opponent controls dies, that
/// player loses 2 life" names the controller matched by the trigger. Dalek Drone's
/// "destroy target creature an opponent controls. That player loses 3
/// life" is the target's controller.
#[test]
fn a_controller_filter_can_name_that_player() {
    let wurm = entries(MASSACRE_WURM, 1).unwrap();
    assert_eq!(
        entry(&wurm, "/effects/0/steps/0/who")["ref"],
        serde_json::json!({"ref": "event-player", "role": "controller-of-event-object"})
    );
    let dalek = entries(DALEK_DRONE, 1).unwrap();
    assert_eq!(
        entry(&dalek, "/effects/1/steps/0/who")["derived"],
        serde_json::json!({"relation": "controller", "of": {"ref": "target", "slot": 0}})
    );
}

/// CR 608.2c: Strategic Betrayal's "Target opponent exiles a creature they
/// control and their graveyard": the step's subject, the target opponent,
/// is "they" and "their" in both of its split steps.
#[test]
fn they_and_their_are_the_steps_target_opponent_subject() {
    let refs = entries(STRATEGIC_BETRAYAL, 0).unwrap();
    for path in [
        "/effects/0/steps/0/steps/0/what/filter/controlledBy",
        "/effects/0/steps/0/steps/1/what/owner",
    ] {
        assert_eq!(entry(&refs, path), target_player(path));
    }
}

/// CR 608.2c: Treacherous Terrain names the member of its own recipient
/// group. Laquatus's Champion's leaves trigger cannot read a different
/// block's announced target.
#[test]
fn a_player_member_stays_inside_its_block() {
    let refs = entries(TREACHEROUS_TERRAIN, 0).unwrap();
    assert_eq!(
        entry(&refs, "/effects/0/steps/0/amount/of/control")["ref"],
        serde_json::json!({"ref": "bound-var", "id": "/effects/0/steps/0/to/ref"})
    );
    let failure = entries(LAQUATUSS_CHAMPION, 1).unwrap_err();
    assert_eq!(code(&failure), "account:account_ref_unbound");
}

/// Curse of Opulence lowers through the enchanted-player operand. With the
/// trigger's enchanted player replaced by "you", "each opponent attacking
/// that player" is a filtered group, which the account declines at its own
/// boundary code (CAP-5 PR 3 owns it), so "that player" never names the
/// group's member.
#[test]
fn that_player_inside_a_group_phrase_never_names_its_member() {
    assert!(entries(CURSE_OF_OPULENCE, 1).is_ok());
    let edited = super::tests::edit_source(CURSE_OF_OPULENCE, |row| {
        let result = &mut row["faces"][0]["result"];
        result["abilities"][1]["trigger"]["who"] = serde_json::json!({"player": "you"});
        result["lines"][1]["ability"] = result["abilities"][1].clone();
    });
    let failure = face_entries(&edited, 0, 1).unwrap_err();
    assert_eq!(code(&failure), "account:account_player_filtered");
}

/// A player inside a negated condition is no mention. Starscream, Seeker
/// Leader's "Whenever Starscream deals combat damage to a player, if there
/// is no monarch, that player becomes the monarch": "that player" is the
/// damaged player, not the absent monarch. The lines the account rejects
/// first ("More Than Meets the Eye" and both "convert" triggers) are
/// dropped so it reaches that line.
#[test]
fn a_negated_conditions_player_is_no_antecedent() {
    let edited = super::tests::edit_source(STARSCREAM, |row| {
        for (face, drop) in [(0, &[3, 0][..]), (1, &[3][..])] {
            let text = row["source"]["card_faces"][face]["oracle_text"]
                .as_str()
                .unwrap()
                .to_owned();
            let mut lines: Vec<&str> = text.lines().collect();
            let result = &mut row["faces"][face]["result"];
            for &line in drop {
                lines.remove(line);
                result["abilities"].as_array_mut().unwrap().remove(line);
                result["lines"].as_array_mut().unwrap().remove(line);
            }
            row["source"]["card_faces"][face]["oracle_text"] = lines.join("\n").into();
        }
    });
    let refs = face_entries(&edited, 1, 2).unwrap();
    let damaged = serde_json::json!({"ref": "event-player", "role": "deals-damage"});
    assert_eq!(
        entry(&refs, "/effects/0/steps/0/who")["ref"],
        damaged,
        "{refs:?}"
    );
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

/// Shepherd of the Clouds' trigger block with its effects edited.
fn shepherd_with(edit: impl FnOnce(&mut serde_json::Value)) -> super::tests::EditedSource {
    super::tests::edit_source(SHEPHERD_OF_THE_CLOUDS, |row| {
        let result = &mut row["faces"][0]["result"];
        edit(&mut result["abilities"][1]["effects"]);
        result["lines"][1]["ability"] = result["abilities"][1].clone();
    })
}

/// Neighbours: only your own card enters this way. A card from any
/// graveyard (put under your control) and a permanent target reject at the
/// move; a card an earlier instruction moved is a new object (CR 400.7),
/// which the account already refuses to name.
#[test]
fn that_card_enters_only_from_your_graveyard_unmoved() {
    let foreign = |exile: bool| {
        shepherd_with(move |effects| {
            let step = &mut effects[0]["steps"][0];
            let original = &mut step["original"];
            original["what"]["filter"]["zone"]["owner"] = "any".into();
            if exile {
                original["effect"] = "exile".into();
                original.as_object_mut().unwrap().remove("to");
            } else {
                original["to"] = "owner".into();
            }
            step["instead"][0]["controller"] = "you".into();
        })
    };
    let permanent = shepherd_with(|effects| {
        let step = &mut effects[0]["steps"][0];
        let filter = step["original"]["what"]["filter"].as_object_mut().unwrap();
        filter.insert("cls".into(), "permanent".into());
        filter.remove("permanent");
        filter.remove("zone");
        step["original"]["to"] = "owner".into();
        step["instead"][0]["what"]["filter"] = serde_json::json!({"cls": "permanent"});
    });
    let moved = shepherd_with(|effects| {
        let step = effects[0]["steps"][0].clone();
        *effects = serde_json::json!([
            {"steps": [step["original"]]},
            {"steps": [step["instead"][0]]}
        ]);
    });
    for (edited, expected) in [
        (
            foreign(false),
            "operand:object:pronoun:graveyard_entry_owner",
        ),
        (
            foreign(true),
            "operand:object:pronoun:graveyard_entry_owner",
        ),
        (permanent, "operand:object:pronoun:noncard_entry"),
        (moved, "account:ref:moved"),
    ] {
        match super::tests::compile(CURRENT, &edited) {
            CompileResult::Unsupported { reason, .. } => assert_eq!(reason, expected),
            other => panic!("{expected}: {other:?}"),
        }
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

/// CR 608.2c, 700.7: "As long as this creature is equipped, it gets +1/+1
/// and has flying" (Kitesail Apprentice) and "As long as this creature is
/// enchanted or equipped, it can attack as though it didn't have defender"
/// (Novice Knight): the condition names the source, nothing else in the
/// sentence competes, so the account resolves the effect's "it" to the
/// source and the static's scope reads that answer. Hope Against Hope's
/// "As long as enchanted creature is a Human, it has first strike" resolves
/// the same pronoun to the enchanted creature instead.
#[test]
fn it_after_this_creature_in_a_static_condition_names_the_source() {
    for (raw, index) in [(KITESAIL_APPRENTICE, 0), (NOVICE_KNIGHT, 1)] {
        let refs = account_refs(raw, index, None).unwrap();
        assert_eq!(refs.get("/effect/effect/what"), Some(&spell_source()));
        assert_eq!(compiled(raw), Ok(()));
    }
    let refs = account_refs(HOPE_AGAINST_HOPE, 2, None).unwrap();
    assert!(matches!(
        refs.get("/effect/effect/what"),
        Some(ResolvedRef::AttachedTo(_))
    ));
}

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

const GRACEBLADE_ARTISAN: &str = record!("2fa4e241-6b2f-4372-8bb6-a876e5ae7c50");
const GOLEM_SKIN_GAUNTLETS: &str = record!("2a956224-8bdb-40d8-8405-2aa29eb228e0");
const MYR_ADAPTER: &str = record!("714f916a-10ac-4c54-b1c7-a97b7ad8b9e5");

/// CR 301.5a, 303.4b: "This creature gets +2/+2 for each Aura attached to
/// it" (Graceblade Artisan, Myr Adapter) counts permanents attached to the
/// source; "Equipped creature gets +1/+0 for each Equipment attached to it"
/// (Golem-Skin Gauntlets) counts those attached to the equipped creature.
/// The account names each host, and the count lowers.
#[test]
fn an_attachment_count_names_the_host_the_account_resolves() {
    for raw in [GRACEBLADE_ARTISAN, MYR_ADAPTER, GOLEM_SKIN_GAUNTLETS] {
        assert_eq!(compiled(raw), Ok(()));
    }
}

const STRONG_BACK: &str = record!("097992a9-7b88-4c3f-8191-1ff10a4a735d");
const EARNEST_FELLOWSHIP: &str = record!("26f87a39-29ed-4649-b5d8-204f6a40a41d");
const ABSOLUTE_LAW: &str = record!("f4aa8391-34d5-4ad2-a981-9aa08f8229db");
const ETCHED_CHAMPION: &str = record!("7cd7102d-6413-4f46-9434-9130aefa2f88");
const WHITE_WARD: &str = record!("860468b3-625a-4663-a5ae-336ae10fc7d0");
const EMPTY_SHRINE_KANNUSHI: &str = record!("39a32629-8b05-4539-9ce7-1a6e467d0064");
const RIDERS_OF_GAVONY: &str = record!("60dabe9e-4872-4aec-9e8e-35358b3b7dd5");

/// Strong Back's "+2/+2 for each Aura and Equipment attached to it": the
/// account resolves "it" to the enchanted creature, so the count's host is
/// the source's own host. Its earlier cost lines were refused by the
/// granted-ability guard; they now pass the account and stop at the cost
/// change's own boundary.
#[test]
fn strong_back_counts_attachments_to_the_enchanted_creature() {
    let refs = account_refs(STRONG_BACK, 3, None).unwrap();
    assert!(matches!(
        refs.get("/effect/modifiers/0/forEach/attachedTo"),
        Some(ResolvedRef::AttachedTo(_))
    ));
    for block in 1..3 {
        assert!(
            account_refs(STRONG_BACK, block, None).is_ok(),
            "block {block}"
        );
    }
    assert_eq!(
        compiled(STRONG_BACK),
        Err("static:cost-modification:activation".into())
    );
}

/// CR 702.16a, 702.16g, 105.2: granted protection from a named colour
/// (Absolute Law), from each colour (Etched Champion) and from each of a
/// recipient's own colours (Earnest Fellowship, whose "its" the account
/// resolves to each recipient) lowers. The colours of other objects, a
/// non-colour quality and an attachment exception ("This effect doesn't
/// remove this Aura", CR 702.16c-d) stay located.
#[test]
fn granted_protection_from_colors_lowers() {
    let refs = account_refs(EARNEST_FELLOWSHIP, 0, None).unwrap();
    assert!(matches!(
        refs.get("/effect/modifiers/0/abilities/0/keyword/from/0/what"),
        Some(ResolvedRef::BoundVar(_))
    ));
    for raw in [ABSOLUTE_LAW, ETCHED_CHAMPION, EARNEST_FELLOWSHIP] {
        assert_eq!(compiled(raw), Ok(()));
    }
    for (raw, reason) in [
        (
            EMPTY_SHRINE_KANNUSHI,
            "static:modifier:protection:colors-of",
        ),
        (RIDERS_OF_GAVONY, "static:modifier:protection:filter"),
        (
            WHITE_WARD,
            "static:modifier:protection:attachment-exception",
        ),
    ] {
        assert_eq!(compiled(raw), Err(reason.into()));
    }
}
