//! Pronoun referents on exact frozen rows: the block account resolves each
//! pronoun and the trigger lowerer converts its answer, with the verb's own
//! checks. Each case has a neighbour with the opposite outcome. CR 110.1, 201.5, 400.7, 608.2b-c, 608.2h, 700.2,
//! 700.7.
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
        let (resolution, typed) = super::tests::accounted(raw, index, effects)?;
        let ast::Ability::Triggered(triggered) = &typed else {
            panic!("triggered block");
        };
        let _references = crate::references::install(&typed, resolution.block_refs(index)?);
        let effects = &triggered.effects;
        direct_sentences(effects)?;
        let mut event = (*triggered.trigger).clone();
        let modifiers = event.take_modifiers(false);
        let condition = block
            .get("condition")
            .map(ast::Condition::deserialize)
            .transpose()
            .unwrap();
        trigger(
            &printed(kind),
            &event,
            &modifiers,
            TriggerBody::Effects(effects),
            condition.as_ref(),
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
/// not the spell or the land. The gain-abilities verb does not act on a
/// non-target pronoun yet, so both still reject by name.
#[test]
fn it_after_a_step_naming_the_source_binds_the_source() {
    for (raw, index) in [(INFERNAL_PET, 0), (FEARLESS_FLEDGLING, 0)] {
        let (lowered, trace) = lower_trigger_block(raw, index, None);
        assert_eq!(code(&lowered.unwrap_err()), "operand:target:ref_it");
        assert_eq!(trace, [bound(index as u32, Resolved::Source)]);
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
    let stun = vec![option(3)[1].clone()];
    crate::references::copied_sentences(&option(3)[1..], &stun);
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
/// one remaining candidate is the trigger's dying creature, which the
/// account does not yet represent here, so the block still rejects (were
/// the token visible, the account would bind it and pass).
#[test]
fn a_replacement_condition_does_not_see_its_own_events_token() {
    let failure = account_refs(ANAX_HARDENED_IN_THE_FORGE, 1, None).unwrap_err();
    assert_eq!(code(&failure), "account:account_ref_unrepresented");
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
