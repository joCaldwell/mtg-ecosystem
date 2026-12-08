//! Typed operand lowering: every operand kind reads its generated AST type
//! and an unrepresented shape rejects under its own `operand:<kind>:<shape>`
//! code, never an opaque fall-through. CR 115, 601.2c, 608.2b-h.
use super::*;
use serde_json::json;

fn code(failure: Failure) -> String {
    crate::coverage::reason_code(&failure.path, &failure.reason, None)
}

fn program() -> SpellProgram {
    SpellProgram::instructions(SpellTiming::Instant)
}

#[test]
fn target_occurrences_name_their_qualifier() {
    let target = |extra: serde_json::Value| {
        let mut what = json!({"ref":"target","filter":{"types":["creature"]},
            "count":{"amount":"fixed","value":1},"selectionId":"line:0:1"});
        what.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        object(&what).unwrap()
    };
    let mut slots = BTreeMap::new();
    let mut p = program();
    assert_eq!(
        bind_printed_target(
            &mut p,
            &mut slots,
            &target(json!({})),
            TargetRequirement::Creature
        )
        .unwrap(),
        0
    );
    let mut optional = program();
    bind_printed_target(
        &mut optional,
        &mut BTreeMap::new(),
        &target(json!({"upTo":true})),
        TargetRequirement::Creature,
    )
    .unwrap();
    assert!(optional.has_optional_targets());
    let mut controlled = program();
    bind_printed_target(
        &mut controlled,
        &mut BTreeMap::new(),
        &target(json!({"filter":{"types":["creature"],"control":"you"}})),
        TargetRequirement::Creature,
    )
    .unwrap();
    assert_eq!(
        controlled.targets[0].domain,
        TargetDomain::ControlledBattlefieldPermanent
    );
    assert_eq!(
        controlled.targets[0].filter.as_ref().unwrap().types,
        [CardKind::Creature]
    );
    let mut grounded = program();
    bind_printed_target(
        &mut grounded,
        &mut BTreeMap::new(),
        &target(
            json!({"filter":{"types":["creature"],"control":"you","withoutAbility":["flying"]}}),
        ),
        TargetRequirement::Creature,
    )
    .unwrap();
    assert_eq!(
        grounded.targets[0].filter.as_ref().unwrap().predicate,
        Some(Pred(vec![Atom::NotKeyword {
            keyword: KeywordAbility::Flying
        }]))
    );
    for (extra, expected) in [
        (json!({"upTo":false}), "operand:target:up_to"),
        (
            json!({"upTo":true,"count":{"amount":"fixed","value":2}}),
            "operand:target:up_to",
        ),
        (
            json!({"count":{"amount":"fixed","value":2}}),
            "operand:target:count",
        ),
        (
            json!({"filter":{"types":["creature"],"control":"you","withoutAbility":["banding"]}}),
            "operand:target_filter:without_ability:banding",
        ),
    ] {
        let failure = bind_printed_target(
            &mut program(),
            &mut BTreeMap::new(),
            &target(extra),
            TargetRequirement::Creature,
        )
        .expect_err("qualified target");
        assert_eq!(code(failure), expected);
    }
    // An explicit null is never an absent term (CR 601.2c: no printed
    // qualifier is dropped): "target creature" with a null controller or
    // "other" term rejects instead of lowering as an unqualified creature.
    for (field, expected) in [
        ("control", "operand:object:null:control"),
        ("other", "operand:object:null:other"),
    ] {
        let mut what = json!({"ref":"target","filter":{"types":["creature"]},
            "count":{"amount":"fixed","value":1},"selectionId":"line:0:1"});
        what["filter"][field] = serde_json::Value::Null;
        assert_eq!(code(object(&what).unwrap_err()), expected);
    }
    // A set is not a target occurrence.
    let all = object(&json!({"ref":"all","filter":{"types":["creature"]}})).unwrap();
    let failure = bind_printed_target(
        &mut program(),
        &mut BTreeMap::new(),
        &all,
        TargetRequirement::Permanent,
    )
    .unwrap_err();
    assert_eq!(code(failure), "operand:target:ref_all");
}

#[test]
fn amounts_players_destinations_and_durations_are_typed() {
    let amount = |v| typed::<ast::Amount>(&v, "amount").unwrap();
    assert_eq!(
        fixed_positive_amount(&amount(json!({"amount":"fixed","value":3}))).unwrap(),
        Quantity::from(3)
    );
    for (v, expected) in [
        (
            json!({"amount":"fixed","value":0}),
            "operand:amount:fixed:range",
        ),
        (json!({"amount":"x"}), "operand:amount:x"),
    ] {
        assert_eq!(
            code(fixed_positive_amount(&amount(v)).unwrap_err()),
            expected
        );
    }
    let selector = |v| serde_json::from_value::<ast::PlayerRef>(v).unwrap();
    let player = |v| {
        lower_player_ref(
            &mut program(),
            &mut BTreeMap::new(),
            selector(v),
            Context::Activated,
        )
    };
    assert_eq!(
        player(json!({"player":"you"})).unwrap(),
        PlayerExpr::you(Context::Activated)
    );
    assert_eq!(
        code(player(json!({"player":"that-player"})).unwrap_err()),
        "operand:player:that_player"
    );
    assert_eq!(
        code(player(json!({"player":"each-player"})).unwrap_err()),
        "operand:player:each_player"
    );
    assert_eq!(
        lower_zone_destination(
            &typed(
                &json!({"zone":"library","owner":"its-owner","position":"top"}),
                "destination"
            )
            .unwrap()
        )
        .unwrap(),
        kir::Destination::OwnerLibraryTop
    );
    assert_eq!(
        code(
            lower_zone_destination(&typed(&json!({"zone":"battlefield"}), "destination").unwrap())
                .unwrap_err()
        ),
        "operand:destination:battlefield"
    );
}

/// CR 115.3, 608.2b: a counted occurrence lowers each step once per member,
/// in slot order, so every member reads the same actions. A repeated step on
/// the same occurrence rebinds the same slots (Windborne Charge, frozen
/// source), and a non-spell damage group rejects by name.
#[test]
fn counted_target_groups_lower_one_leaf_per_member_and_step() {
    let target = json!({"ref":"target","filter":{"types":["creature"],"control":"you"},
        "count":{"amount":"fixed","value":2},"selectionId":"line:0:1"});
    let sentence: ast::Sentence = serde_json::from_value(json!({"steps":[
        {"effect":"pump","what":target,
         "power":{"sign":1,"amount":{"amount":"fixed","value":2}},
         "toughness":{"sign":1,"amount":{"amount":"fixed","value":2}},
         "duration":{"duration":"end-of-turn"}},
        {"effect":"gain-abilities","what":target,
         "abilities":[{"gained":"keyword","keyword":{"keyword":"flying"}}],
         "duration":{"duration":"end-of-turn"}}]}))
    .unwrap();
    let mut p = program();
    append_spell_effects(
        &mut p,
        &[sentence],
        0,
        &mut BTreeMap::new(),
        Scope::default(),
        Context::Spell,
        &crate::compose::vars::VarIds::default(),
    )
    .unwrap();
    assert_eq!(p.target_group(), Some(2));
    assert!(!p.has_optional_targets());
    let slots: Vec<_> = p
        .instructions
        .iter()
        .map(|Instruction::Kernel { node, .. }| node.group_leaf_slot())
        .collect();
    assert_eq!(slots, [Some(0), Some(1), Some(0), Some(1)]);
    let damage: ast::Sentence = serde_json::from_value(json!({"steps":[
        {"effect":"damage","source":{"ref":"this","noun":"creature"},
         "amount":{"amount":"fixed","value":3},
         "to":{"to":"object","ref":{"ref":"target","filter":{"types":["creature"]},
            "count":{"amount":"fixed","value":2},"selectionId":"line:0:8"}}}]}))
    .unwrap();
    let failure = append_spell_effects(
        &mut program(),
        &[damage],
        0,
        &mut BTreeMap::new(),
        Scope::default(),
        Context::Triggered,
        &crate::compose::vars::VarIds::default(),
    )
    .unwrap_err();
    assert_eq!(code(failure), "operand:target:count:damage_source");
}

#[test]
fn bound_x_rejects_by_name_where_its_reads_are_not_exact() {
    // CR 107.3, 608.2h: "where X is [a number]" is read as each step that
    // prints X is performed. A step that cannot read it, a re-read after a
    // step that could change the number, and an unsupported quantity reject.
    let creatures = json!({"amount":"count","of":{"types":["creature"],"control":"you"}});
    let pump = json!({"effect":"pump","what":{"ref":"target","filter":{"types":["creature"]},
        "count":{"amount":"fixed","value":1},"selectionId":"line:0:0"},
        "power":{"sign":1,"amount":{"amount":"x"}},
        "toughness":{"sign":1,"amount":{"amount":"fixed","value":0}},
        "duration":{"duration":"end-of-turn"}});
    let draw = json!({"effect":"draw","who":{"player":"you"},"amount":{"amount":"x"}});
    let mill = json!({"effect":"mill","who":{"player":"you"},"amount":{"amount":"x"}});
    let lower = |steps: serde_json::Value, value: serde_json::Value| {
        let sentence = ast::Sentence::deserialize(
            json!({"steps":steps,"bindings":[{"variable":"x","value":value}]}),
        )
        .unwrap();
        append_spell_effects(
            &mut program(),
            &[sentence],
            0,
            &mut BTreeMap::new(),
            Scope::default(),
            Context::Spell,
            &crate::compose::vars::VarIds::default(),
        )
    };
    assert!(lower(json!([draw.clone()]), creatures.clone()).is_ok());
    assert!(lower(json!([mill.clone()]), creatures.clone()).is_ok());
    assert!(
        lower(
            json!([draw.clone()]),
            json!({"amount":"plus","a":{"amount":"fixed","value":1},
                "b":{"amount":"fixed","value":1}}),
        )
        .is_ok()
    );
    for (steps, value, expected) in [
        (
            json!([pump, draw]),
            creatures.clone(),
            "operand:bindings:reread_after_change",
        ),
        (
            json!([mill, draw]),
            json!({"amount":"count","of":{"cls":"card","zone":{"zone":"graveyard","owner":"your"}}}),
            "operand:bindings:reread_after_change",
        ),
        (
            json!([draw]),
            json!({"amount":"plus","a":{"amount":"fixed","value":1},
                "b":{"amount":"x"}}),
            "operand:bindings:plus",
        ),
        (
            json!([draw]),
            json!({"amount":"attribute-extremum","extremum":"minimum","attribute":"power",
                "among":{"types":["creature"],"control":"you"}}),
            "operand:bindings:attribute_extremum:minimum",
        ),
    ] {
        assert_eq!(code(lower(steps, value).unwrap_err()), expected);
    }
}

/// CR 614.12, 701.20a: "you may reveal a [filter] card from your hand"
/// lowers to its hidden-card filter; every other reveal shape rejects by name.
fn lower_static_fixture(
    raw: &serde_json::Value,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    ast::StaticEffect::deserialize(raw)
        .map_err(|error| unsupported("static", error.to_string()))?;
    sourced_static(raw, |effect| lower_static(effect, site))
}

fn read_characteristic_pt(raw: &serde_json::Value) -> Option<Result<StaticAbility, Failure>> {
    sourced_static(raw, characteristic_pt)
}

/// Read `raw` as one static ability's effect, with the account's source
/// answer installed (`references::source_fragment`).
fn sourced_static<R>(raw: &serde_json::Value, read: impl FnOnce(&ast::StaticEffect) -> R) -> R {
    let (ability, refs) =
        crate::references::source_fragment(json!({"kind": "static", "effect": raw}));
    let _source = crate::references::install(&ability, &refs);
    let ast::Ability::Static(ability) = &ability else {
        unreachable!("a static ability");
    };
    read(&ability.effect)
}

#[test]
fn as_enters_reads_exactly_one_unqualified_controller_choice() {
    use kir::EntryChoiceSpec::{Color, CreatureType, Player};
    let site = StaticSite {
        quoted: &|_| unreachable!("no quoted ability"),
        keyword: &|_, _| Ok(None),
        block: 0,
        cause: &|_| unreachable!("no additional-triggers cause"),
    };
    let choose =
        |category| json!({"effect":"choose-value","who":{"player":"you"},"category":category});
    let choose_player =
        |player| json!({"effect":"choose-object","who":{"player":"you"},"what":{"player":player}});
    let entry =
        |step| json!({"static":"as-enters","what":{"ref":"self"},"effects":[{"steps":[step]}]});
    for (step, expected) in [
        (choose("creature-type"), CreatureType),
        (choose("color"), Color { excluding: vec![] }),
        (
            {
                let mut other = choose("color");
                other["excluding"] = json!(["green"]);
                other
            },
            Color {
                excluding: vec![mtg_contracts::Color::G],
            },
        ),
        (choose_player("a-player"), Player { opponent: false }),
        (choose_player("an-opponent"), Player { opponent: true }),
    ] {
        let mut raw = entry(step);
        let lowered = lower_static_fixture(&raw, &site).unwrap();
        assert!(matches!(
            lowered.as_slice(),
            [StaticAbility { effect: StaticEffect::ChooseOnEntry { choice }, .. }]
                if *choice == expected
        ));

        // Even an empty binding list or an optional step changes the
        // exact shape the entry replacement admits.
        let mut bindings = raw.clone();
        bindings["effects"][0]["bindings"] = json!([]);
        raw["effects"][0]["steps"][0]["optional"] = json!(true);
        for qualified in [bindings, raw] {
            assert_eq!(
                lower_static_fixture(&qualified, &site).unwrap_err().reason,
                "static:entry-choice:as-enters"
            );
        }
    }

    let mut color = choose("color");
    color["count"] = json!(1);
    assert_eq!(
        lower_static_fixture(&entry(color), &site)
            .unwrap_err()
            .reason,
        "static:entry-choice:as-enters"
    );
}

/// CR 608.2c, 700.7: a static's "it" takes the source's scope only when the
/// block account resolved it to the unscoped source. A target, the attached
/// object, a source scoped to a quoted grant, or no answer at all keeps
/// `static:scope:it`. The frozen rows are in `compose/antecedent_tests.rs`.
#[test]
fn static_it_scope_reads_only_the_unscoped_source() {
    use crate::resolution::vocabulary::{
        RefEntryRef, ResolvedRefAttachedTo, ResolvedRefSource, ResolvedRefTarget,
    };
    use crate::resolution::{RefEntry, ResolvedRef};
    let site = StaticSite {
        quoted: &|_| unreachable!("no quoted ability"),
        keyword: &|_, _| Ok(None),
        block: 0,
        cause: &|_| unreachable!("no additional-triggers cause"),
    };
    let ability = ast::Ability::deserialize(json!({"kind": "static", "effect": {
        "static": "modify", "what": {"ref": "it"},
        "modifiers": [{"modifier": "pt",
            "power": {"sign": 1, "amount": {"amount": "fixed", "value": 1}},
            "toughness": {"sign": 1, "amount": {"amount": "fixed", "value": 1}}}]
    }}))
    .unwrap();
    let mut path = None;
    ability.visit_operands(|at, node| {
        if matches!(node, ast::AbilityNode::Object(ast::ObjectRef::It(_))) {
            path = Some(at.to_owned());
        }
    });
    let path = path.expect("the effect's \"it\"");
    let entry = |scope: Option<&str>, resolved: ResolvedRef| {
        vec![RefEntry::Ref(Box::new(RefEntryRef {
            path: path.clone(),
            scope: scope.map(str::to_owned),
            r#ref: Box::new(resolved),
        }))]
    };
    let source = || ResolvedRef::Source(Box::new(ResolvedRefSource {}));
    let lower = |refs: Vec<RefEntry>| {
        let _account = crate::references::install(&ability, &refs);
        let ast::Ability::Static(printed) = &ability else {
            unreachable!("a static ability");
        };
        lower_static(&printed.effect, &site)
    };
    assert!(lower(entry(None, source())).is_ok());
    for refs in [
        vec![],
        entry(Some("grant"), source()),
        entry(
            None,
            ResolvedRef::Target(Box::new(ResolvedRefTarget { slot: 0 })),
        ),
        entry(
            None,
            ResolvedRef::AttachedTo(Box::new(ResolvedRefAttachedTo {})),
        ),
    ] {
        assert_eq!(lower(refs).unwrap_err().reason, "static:scope:it");
    }
}

#[test]
fn entry_reveal_lowers_one_filtered_hand_card_or_rejects() {
    let reveal = |what: serde_json::Value| {
        json!({"static":"entry-choice","what":{"ref":"this","noun":"land"},"who":{"player":"you"},
            "costs":[{"cost":"reveal","what":what}],"declined":{"tapped":true}})
    };
    let hand = |filter: serde_json::Value, count: i64| {
        let mut filter = filter;
        filter["cls"] = json!("card");
        filter["zone"] = json!({"zone":"hand","owner":"your"});
        json!({"ref":"filter","filter":filter,"count":{"amount":"fixed","value":count}})
    };
    let site = StaticSite {
        quoted: &|_| unreachable!("no quoted ability"),
        keyword: &|_, _| Ok(None),
        block: 0,
        cause: &|_| unreachable!("no additional-triggers cause"),
    };
    let lowered = lower_static_fixture(
        &reveal(hand(
            json!({"allOf":[{"anyOf":[{"subtypes":["Plains"]},{"subtypes":["Island"]}]}]}),
            1,
        )),
        &site,
    )
    .unwrap();
    let [
        StaticAbility {
            effect: StaticEffect::RevealOrEnterTapped { filter },
            ..
        },
    ] = lowered.as_slice()
    else {
        panic!("{lowered:?}")
    };
    assert_eq!(
        filter,
        &Pred(vec![Atom::AnyOf {
            alternatives: vec![
                Pred(vec![Atom::Subtype {
                    subtype: "Plains".into()
                }]),
                Pred(vec![Atom::Subtype {
                    subtype: "Island".into()
                }]),
            ]
        }])
    );
    for (what, expected) in [
        (
            hand(json!({"subtypes":["Elf"]}), 2),
            "static:entry-choice:reveal:count",
        ),
        (hand(json!({}), 1), "static:entry-choice:reveal:unfiltered"),
        (
            json!({"ref":"filter","filter":{"subtypes":["Elf"],"cls":"card","zone":{"zone":"graveyard","owner":"your"}},
                "count":{"amount":"fixed","value":1}}),
            "static:entry-choice:reveal:zone",
        ),
        (
            hand(json!({"subtypes":["Elf"],"control":"you"}), 1),
            "operand:filter:library_card:control",
        ),
    ] {
        let failure =
            lower_static_fixture(&reveal(what.clone()), &site).expect_err("rejected reveal");
        assert_eq!(code(failure), expected, "{what}");
    }
}

/// CR 208.2a, 604.3: a printed star is zero until one self CDA defines the
/// stat; `N+*` prints the fixed term of that CDA's sum, and a CDA cannot
/// define a stat printed as a number.
#[test]
fn printed_stars_need_their_characteristic_defining_ability() {
    use crate::assemble::{printed_stat, stars_defined};
    let n = |v: i64| Quantity::from(v);
    assert_eq!(printed_stat("*").unwrap(), (n(0), Some(n(0))));
    assert_eq!(printed_stat("1+*").unwrap(), (n(1), Some(n(1))));
    assert_eq!(printed_stat("*+1").unwrap(), (n(1), Some(n(1))));
    assert_eq!(printed_stat("3").unwrap(), (n(3), None));
    for spelling in ["7-*", "*\u{b2}", "+1", "+*"] {
        assert!(printed_stat(spelling).is_err(), "{spelling}");
    }
    let count = json!({"amount":"count","of":{"types":["creature"],"cls":"card",
        "zone":{"zone":"graveyard","owner":"all-players"}}});
    let lhurgoyf = read_characteristic_pt(&json!({"static":"group","effects":[
        {"static":"cda-pt","what":{"ref":"self"},"stat":"power","value":count},
        {"static":"cda-pt","what":{"ref":"self"},"stat":"toughness",
         "value":{"amount":"plus","a":count,"b":{"amount":"fixed","value":1}}}]}))
    .unwrap()
    .unwrap();
    let statics = [lhurgoyf];
    stars_defined(&statics, &[Some(n(0)), Some(n(1))]).unwrap();
    for (stars, reason) in [
        (
            [None, Some(n(1))],
            "characteristic-defining ability for a printed number",
        ),
        (
            [Some(n(0)), Some(n(2))],
            "printed fixed term outside the characteristic-defining sum",
        ),
    ] {
        let failure = stars_defined(&statics, &stars).unwrap_err();
        assert_eq!(failure.reason, reason);
    }
    let failure = stars_defined(&[], &[Some(n(0)), None]).unwrap_err();
    assert_eq!(
        (failure.path.as_str(), failure.reason.as_str()),
        (
            "source.power",
            "printed star without a characteristic-defining ability"
        )
    );
    let life = read_characteristic_pt(&json!({"static":"cda-pt","what":{"ref":"self"},
        "stat":"both","value":{"amount":"life-total","of":{"player":"you"}}}))
    .unwrap()
    .unwrap_err();
    assert_eq!(code(life), "static:cda-pt:amount:life_total");
    for (filter, expected) in [
        (
            json!({"control":"you","supertypes":["snow"]}),
            "static:cda-pt:filter:supertypes:snow",
        ),
        (
            json!({"types":["creature"],"status":["face-down"]}),
            "static:cda-pt:filter:status:face-down",
        ),
    ] {
        let failure = read_characteristic_pt(&json!({"static":"cda-pt","what":{"ref":"self"},
            "stat":"both","value":{"amount":"count","of":filter}}))
        .unwrap()
        .unwrap_err();
        assert_eq!(code(failure), expected);
    }
}
