//! Modal spell lowering from frozen source: each legal selection is an
//! ordinary program in printed order, and every departure from the printed
//! declaration rejects by name (CR 601.2b, 700.2a-d, 608.2c).
use super::*;
use crate::tests::CURRENT;
use serde_json::json;

use super::super::tests::{EditedSource, blockers, compile, edit_source};
const GRIXIS_CHARM: &str =
    include_str!("../../../../tests/fixtures/cards/387ae7be-1cb5-4ae8-bb63-edf4941945a9.json");
const AUSTERE_COMMAND: &str =
    include_str!("../../../../tests/fixtures/cards/09cc8709-fe10-472a-b05c-e89f3523018d.json");
const FAREWELL: &str =
    include_str!("../../../../tests/fixtures/cards/4eb813fd-2d5a-4b02-8193-662681ef4e7d.json");

fn lowered(raw: &str) -> Definition {
    match compile(CURRENT, raw) {
        CompileResult::Lowered { definition } => *definition,
        other => panic!("frozen modal source must lower: {other:?}"),
    }
}

fn reason(raw: &EditedSource) -> String {
    match compile(CURRENT, raw) {
        CompileResult::Unsupported { reason, .. } | CompileResult::Invalid { reason, .. } => reason,
        CompileResult::Lowered { .. } => panic!("changed modal source lowered"),
    }
}

/// Re-hash a changed archive row, keeping each line's AST equal to the aggregate.
fn changed(raw: &str, change: impl FnOnce(&mut serde_json::Value)) -> EditedSource {
    edit_source(raw, |row| {
        change(row);
        let result = &mut row["faces"][0]["result"];
        let abilities = result["abilities"].as_array().unwrap().clone();
        for (i, ability) in abilities.into_iter().enumerate() {
            result["lines"][i]["ability"] = ability;
        }
    })
}

#[test]
fn modal_spells_lower_each_legal_selection_in_printed_order() {
    let grixis = lowered(GRIXIS_CHARM);
    grixis.validate().unwrap();
    let modal = grixis.modal_spell.as_ref().unwrap();
    let base = grixis.spell.as_ref().unwrap();
    assert!(base.targets.is_empty() && base.instructions.is_empty());
    assert_eq!((modal.min, modal.max), (1, 1));
    assert_eq!(
        modal.labels,
        [
            "Return target permanent to its owner's hand.",
            "Target creature gets -4/-4 until end of turn.",
            "Creatures you control get +2/+0 until end of turn.",
        ]
    );
    assert_eq!(
        modal.selections.keys().copied().collect::<Vec<_>>(),
        [1, 2, 4]
    );
    // Each selection announces only its own target, in slot 0 (CR 700.2c).
    let targets = |mask| modal.selections[&mask].targets.len();
    assert_eq!([targets(1), targets(2), targets(4)], [1, 1, 0]);
    assert!(grixis.requirements().contains(&Capability::ModalChoiceV1));

    // "Choose two": each pair of distinct modes once (CR 700.2d), its
    // instructions the two modes' in printed order (CR 608.2c).
    let austere = lowered(AUSTERE_COMMAND);
    let modal = austere.modal_spell.as_ref().unwrap();
    assert_eq!(
        modal.selections.keys().copied().collect::<Vec<_>>(),
        [3, 5, 6, 9, 10, 12]
    );
    let ordered = |mask: u8| {
        modal.selections[&mask]
            .instructions
            .iter()
            .map(|i| serde_json::to_string(i).unwrap())
            .collect::<Vec<_>>()
    };
    let farewell = lowered(FAREWELL);
    let all = farewell.modal_spell.as_ref().unwrap();
    assert_eq!((all.min, all.max), (1, 4));
    assert_eq!(all.selections.len(), 15);
    // Mode 0 then mode 2 is mode 0's text followed by mode 2's.
    let (first, third) = (ordered(3)[..1].to_vec(), ordered(12)[..1].to_vec());
    assert_eq!(ordered(5), [first, third].concat());
}

#[test]
fn modal_declarations_that_disagree_with_print_reject_by_name() {
    let options = |row: &mut serde_json::Value| -> serde_json::Value {
        row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0].clone()
    };
    // The AST count must be the printed "Choose one".
    let recount = changed(GRIXIS_CHARM, |row| {
        let mut step = options(row);
        step["count"] = json!({"exactly": 2});
        row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0] = step;
    });
    assert_eq!(reason(&recount), "verb:modal:count_disagrees_with_print");
    // Every printed bullet is one AST option; the account spans each
    // bullet, so a dropped option never reaches lowering.
    let dropped = changed(GRIXIS_CHARM, |row| {
        let mut step = options(row);
        step["options"].as_array_mut().unwrap().pop();
        row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0] = step;
    });
    assert_eq!(reason(&dropped), "account:spans:options");
    // CR 700.2d: a repeat declaration the header does not print rejects at
    // the modal lowerer.
    let extra = changed(GRIXIS_CHARM, |row| {
        let mut step = options(row);
        step["allowRepeat"] = json!(true);
        row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0] = step;
    });
    assert_eq!(reason(&extra), "verb:modal:printed_repeat");
}

#[test]
fn modal_executable_shape_is_closed() {
    let grixis = lowered(GRIXIS_CHARM);
    let rejects = |change: &dyn Fn(&mut Definition)| {
        let mut d = grixis.clone();
        change(&mut d);
        assert!(d.validate().is_err());
    };
    // Only instants and sorceries announce modes here.
    rejects(&|d| d.characteristics.kind = CardKind::Creature);
    // The base program carries no effects of its own.
    rejects(&|d| {
        let first = d.modal_spell.as_ref().unwrap().selections[&1].clone();
        d.spell = Some(first);
    });
    // The selections are exactly the legal counts.
    rejects(&|d| {
        d.modal_spell.as_mut().unwrap().selections.remove(&4);
    });
    rejects(&|d| d.modal_spell.as_mut().unwrap().max = 2);
    // One selection announces at most one target.
    rejects(&|d| {
        let modal = d.modal_spell.as_mut().unwrap();
        let extra = modal.selections[&1].targets[0].clone();
        modal.selections.get_mut(&2).unwrap().targets.push(extra);
    });
}

const TRUFFLESNOUT: &str =
    include_str!("../../../../tests/fixtures/cards/8a15841a-dcb6-454a-b865-43a067f42b4e.json");
const COLISEUM_BEHEMOTH: &str =
    include_str!("../../../../tests/fixtures/cards/076cf4f1-b3d4-4175-b976-938ad851cc0e.json");
const KNIGHT_OF_AUTUMN: &str =
    include_str!("../../../../tests/fixtures/cards/c4212ba4-8c43-40ca-aa36-b3b535659fa8.json");
const GOBLIN_CRATERMAKER: &str =
    include_str!("../../../../tests/fixtures/cards/1962d9b3-f057-4d2c-9c5b-386d9a66148a.json");

/// CR 603.3c, 700.2: a modal trigger keeps its event and timing on an empty
/// base program; each selection is its modes' complete programs in order.
#[test]
fn modal_triggers_lower_each_selection_beside_their_event() {
    let behemoth = lowered(COLISEUM_BEHEMOTH);
    behemoth.validate().unwrap();
    assert!(behemoth.modal_spell.is_none());
    let [trigger] = behemoth.triggered.as_slice() else {
        panic!("one trigger");
    };
    assert_eq!(
        trigger.condition,
        TriggerCondition::on(kir::EventPattern::self_enters())
    );
    assert!(trigger.program.targets.is_empty() && trigger.program.instructions.is_empty());
    let modal = trigger.modal.as_ref().unwrap();
    assert_eq!(
        modal.labels,
        ["Destroy target artifact or enchantment.", "Draw a card."]
    );
    let targets = |mask| modal.selections[&mask].targets.len();
    assert_eq!(modal.selections.keys().copied().collect::<Vec<_>>(), [1, 2]);
    assert_eq!([targets(1), targets(2)], [1, 0]);
    assert!(behemoth.requirements().contains(&Capability::ModalChoiceV1));
    assert_eq!(
        lowered(KNIGHT_OF_AUTUMN).triggered[0]
            .modal
            .as_ref()
            .unwrap()
            .selections
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        [1, 2, 4]
    );
    // The printed count binds the AST for an ability as for a spell.
    let recount = changed(TRUFFLESNOUT, |row| {
        row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0]["count"] =
            json!({"exactly": 2});
    });
    assert_eq!(reason(&recount), "verb:modal:count_disagrees_with_print");
}

/// CR 602.2b: a modal activation lowers each mode as a complete activation
/// of the same cost. Goblin Cratermaker's second mode must keep both the
/// nonland restriction and its five-color exclusion (CR 105.2c).
#[test]
fn modal_activations_lower_each_mode_through_the_activation_lowerer() {
    let definition = lowered(GOBLIN_CRATERMAKER);
    let [ability] = definition.activated.as_slice() else {
        panic!("one activated ability");
    };
    let modes = &ability.modal.as_ref().unwrap().selections;
    assert_eq!(modes.keys().copied().collect::<Vec<_>>(), [1, 2]);
    let [damage] = modes[&1].instructions.as_slice() else {
        panic!("one damage instruction");
    };
    assert!(matches!(damage.verb(), Some(Verb::Damage { .. })));
    let [destroy] = modes[&2].instructions.as_slice() else {
        panic!("one destruction instruction");
    };
    assert!(matches!(destroy.verb(), Some(Verb::Destroy { .. })));
    let [target] = modes[&2].targets.as_slice() else {
        panic!("one destruction target");
    };
    let filter = target.filter.as_ref().unwrap();
    assert_eq!(filter.non_types, [CardKind::Land]);
    assert_eq!(
        filter.predicate.as_ref().unwrap().0,
        [Color::W, Color::U, Color::B, Color::R, Color::G]
            .map(|color| kir::Atom::NotColor { color })
    );
}

#[test]
fn modal_ability_executable_shape_is_closed() {
    let behemoth = lowered(COLISEUM_BEHEMOTH);
    let rejects = |change: &dyn Fn(&mut Definition)| {
        let mut d = behemoth.clone();
        change(&mut d);
        assert!(d.validate().is_err());
    };
    // The base program carries no effects of its own.
    rejects(&|d| {
        let first = d.triggered[0].modal.as_ref().unwrap().selections[&2].clone();
        d.triggered[0].program = first;
    });
    // The selections are exactly the legal counts.
    rejects(&|d| {
        d.triggered[0].modal.as_mut().unwrap().selections.remove(&2);
    });
    // A selection may not leave the declaring block.
    rejects(&|d| d.triggered[0].modal.as_mut().unwrap().source_block += 1);
    // A modal activation still requires a battlefield source. Its payment
    // uses the same checked terms as an ordinary activation (CR 602.2b).
    let activated = |cost: ActivationCost, zone: FunctioningZone| {
        move |d: &mut Definition| {
            let trigger = d.triggered.remove(0);
            d.activated.push(ActivatedAbility {
                functioning_zone: zone,
                x_mana_cost: false,
                hybrid_mana: vec![],
                restriction: None,
                cost: cost.clone(),
                program: trigger.program,
                modal: trigger.modal,
                cost_changes: vec![],
            });
            if let Some(labels) = &mut d.source_labels {
                labels.activated = std::mem::take(&mut labels.triggered);
            }
            d.capabilities = d.requirements();
        }
    };
    let mana = ActivationCost(vec![CostTerm::Mana {
        cost: ManaCost {
            generic: Quantity::from(1),
            colored: vec![],
        },
    }]);
    let mut admitted = behemoth.clone();
    activated(mana.clone(), FunctioningZone::Battlefield)(&mut admitted);
    admitted.validate().unwrap();
    rejects(&activated(mana, FunctioningZone::Hand));
    let mut admitted = behemoth.clone();
    activated(
        ActivationCost(vec![
            CostTerm::TapSource,
            CostTerm::PayLife {
                amount: Quantity::from(1),
            },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Sacrifice,
                },
            },
        ]),
        FunctioningZone::Battlefield,
    )(&mut admitted);
    admitted.validate().unwrap();

    // A second sacrifice of the source cannot pay the same activation.
    let mut repeated = admitted.activated[0].cost.clone();
    repeated.0.push(repeated.0.last().unwrap().clone());
    rejects(&activated(repeated, FunctioningZone::Battlefield));

    // The current sacrifice checker admits one departure subject or cohort.
    let mut combined = admitted.activated[0].cost.clone();
    combined.0.push(CostTerm::Object {
        cost: ObjectCost::Chosen(ChosenObjectCost {
            action: ChosenCostAction::Sacrifice,
            count: 1,
            filter: Pred::default(),
            another: true,
            minimum_power: None,
        }),
    });
    rejects(&activated(combined, FunctioningZone::Battlefield));
}

/// CR 605.1a: a modal activation with a mode that adds mana would be a mana
/// ability, which never uses the stack; it rejects by name instead of
/// lowering as a modal stack activation. No frozen record has one, and a
/// changed record fails the archive's span coverage first, so exercise the
/// activated classifier on Goblin Cratermaker's frozen block with one mode
/// replaced. The other mode's target does not apply to this one (CR 700.2c).
#[test]
fn a_modal_activation_that_adds_mana_rejects_by_name() {
    let row: serde_json::Value = serde_json::from_str(GOBLIN_CRATERMAKER).unwrap();
    let mut ability = row["faces"][0]["result"]["abilities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "activated")
        .unwrap()
        .clone();
    let typed = ast::Ability::deserialize(&ability).unwrap();
    assert!(!is_mana_activation(&typed).unwrap());
    ability["effects"][0]["steps"][0]["options"][1]["effects"] = json!([{"steps": [{
        "effect": "add-mana",
        "who": {"player": "you"},
        "mana": {"mana": "fixed", "symbols": ["C", "C"]}
    }]}]);
    let typed = ast::Ability::deserialize(ability).unwrap();
    assert_eq!(
        is_mana_activation(&typed).unwrap_err().reason,
        "verb:modal:mana_ability"
    );
}

const DROWN_IN_DREAMS: &str =
    include_str!("../../../../tests/fixtures/cards/d3cec4b5-bc93-44a2-a29d-3478f0a5dac6.json");
const AKROMAS_WILL: &str =
    include_str!("../../../../tests/fixtures/cards/fd949f82-fc10-4e37-8aa9-6c7569fe3c55.json");
const GO_NUTS: &str =
    include_str!("../../../../tests/fixtures/cards/0efe1357-bfbb-42c0-9cc9-6a919d686c66.json");

#[test]
fn conditional_modal_spells_lower_both_bullets_and_each_announcement() {
    for raw in [DROWN_IN_DREAMS, AKROMAS_WILL] {
        let definition = lowered(raw);
        definition.validate().unwrap();
        let modal = definition.modal_spell.unwrap();
        let range = modal.conditional_count.as_ref().unwrap();
        assert_eq!((modal.min, modal.max), (1, 1));
        assert_eq!((range.min, range.max), (1, 2));
        assert_eq!(
            modal.selections.keys().copied().collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert!(!modal.allows_selection(3, false));
        assert!(modal.allows_selection(3, true));
        assert_eq!(modal.selections[&3].instructions.len(), 2);
    }
    let cut = accepted_manifest(CURRENT).unwrap();
    let changed_factor = changed(DROWN_IN_DREAMS, |row| {
        let quantity = &mut row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0]["options"]
            [1]["effects"][0]["steps"][0]["amount"];
        *quantity = json!({"amount": "x"});
    });
    match blockers(cut, &changed_factor).card {
        Some(failure) => assert!(
            failure.reason.starts_with("account:printed:count:"),
            "{failure:?}"
        ),
        None => panic!("an AST count disagrees with the printed factor"),
    }
}

#[test]
fn conditional_modal_counts_require_printed_permission_and_the_spell_site() {
    for (raw, change, header, expected) in [
        (
            DROWN_IN_DREAMS,
            true,
            Header::Spell,
            "conditional-count-optional",
        ),
        (GO_NUTS, false, Header::Spell, "conditional-count-optional"),
        (
            DROWN_IN_DREAMS,
            false,
            Header::Triggered,
            "conditional-count-context",
        ),
        (
            DROWN_IN_DREAMS,
            false,
            Header::Activated,
            "conditional-count-context",
        ),
    ] {
        let row: serde_json::Value = serde_json::from_str(raw).unwrap();
        let blocks = row["faces"][0]["result"]["lines"].as_array().unwrap();
        let block = blocks
            .iter()
            .find(|block| block["ability"]["effects"][0]["steps"][0]["effect"] == "modal")
            .unwrap();
        let typed = ast::Ability::deserialize(block["ability"].clone()).unwrap();
        let ast::Ability::Spell(spell) = &typed else {
            panic!("printed modal spell");
        };
        let text = block["text"].as_str().unwrap();
        let text = if change {
            text.replace("may choose", "choose")
        } else {
            text.to_owned()
        };
        // These refusals precede span use and allocation. In particular,
        // the full Go Nuts! account rejects Teamwork earlier still.
        let resolution = resolution::Resolution::proved(resolution::CardResolution {
            artifact_kind: resolution::LitOracleResolution::OracleResolution,
            schema_version: ast::Int,
            faces: vec![],
        });
        let vars = VarIds::default();
        let site = control::Site {
            resolution: &resolution,
            index: 0,
            typed: &typed,
            context: Context::Spell,
            optional_placement: None,
            vars: &vars,
            trigger: None,
        };
        let Err(failure) = printed(&spell.effects, &text, header, &site) else {
            panic!("unproved conditional mode count lowered");
        };
        assert_eq!(failure.reason, format!("verb:modal:{expected}"));
    }
}

#[test]
fn a_commander_with_any_owner_is_read_only_at_spell_announcement() {
    let row: serde_json::Value = serde_json::from_str(DROWN_IN_DREAMS).unwrap();
    let typed =
        ast::Condition::deserialize(
            row["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0]["conditionalCount"]
                ["condition"]
                .clone(),
        )
        .unwrap();
    let reject = |detail: &str| unsupported("test.condition", detail);
    let vars = VarIds::default();
    for at in [
        condition::ReadAt::Source,
        condition::ReadAt::Resolution,
        condition::ReadAt::Duration,
    ] {
        let site = condition::Site {
            you: PlayerExpr::you(Context::Spell),
            resolved: None,
            event_pattern: None,
            set: &|_, _| Err(reject("set")),
            amount: &|_| Err(reject("amount")),
            reject: &reject,
            object: None,
            at,
            leaf: None,
            vars: &vars,
        };
        assert_eq!(
            condition::lower(&site, "", &typed).unwrap_err().reason,
            "commander_at_announcement"
        );
    }
}
