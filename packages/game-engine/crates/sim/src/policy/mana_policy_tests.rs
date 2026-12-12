use super::{empty_policy_view, insert_mana_fixture, visible_card};
use mtg_compiler::compile_frozen_witness as compile_fixture;
use mtg_contracts::kir::{Amount, Change, SetExpr};
use mtg_contracts::{
    CardKind, Catalog, Color::*, ColorHybridSymbol, HybridPayment::*, ManaCost, ManaProduction,
};
use mtg_core::mana_advice::{first_announcement, plan_for, plan_with_reservations};
use mtg_core::{
    GrantedAbilityId, ManaAbilityIdentity, ObjectHandle, PlayerId, VisibleGrantedAbility,
    VisibleToken, Zone,
};

macro_rules! c {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}
fn lower(raw: &str) -> mtg_contracts::Definition {
    match compile_fixture(mtg_compiler::fixtures::CURRENT_HEADER, raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        _ => panic!("lower"),
    }
}
fn land(c: &Catalog, name: &str, ctrl: u8) -> mtg_core::VisibleObject {
    let mut o = visible_card(c, name, ctrl, Zone::Battlefield);
    o.keywords.clear();
    o.handle = ObjectHandle(format!("{name}-{ctrl}"));
    o
}
fn mc(colored: &[mtg_contracts::Color]) -> ManaCost {
    ManaCost {
        generic: 0.into(),
        colored: colored.to_vec(),
    }
}

#[test]
fn granted_hybrid_counted_and_conditional_mana_planning() {
    let mut c = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let rite_def = lower(c!("043f869d-b11c-4c0d-9591-2bf0df7bde55"));
    let mtg_contracts::StaticEffect::Continuous { changes, .. } =
        &rite_def.static_abilities[0].effect
    else {
        panic!()
    };
    let Change::GrantAbility { ability } = &changes[0] else {
        panic!()
    };
    let ab = ability.clone();
    insert_mana_fixture(&mut c, rite_def);
    let mut v = empty_policy_view();
    let rite = land(&c, "Cryptolith Rite", 3);
    let grant = GrantedAbilityId::Static {
        grantor: rite.handle.clone(),
        static_ability: 0,
        change: 0,
    };
    let granted = vec![VisibleGrantedAbility {
        id: grant.clone(),
        ability: ab,
        text: None,
    }];
    let mut forest = land(&c, "Forest", 3);
    forest.granted_abilities = granted.clone();
    v.objects.extend([forest, rite]);
    let (blue, want_g) = (mc(&[U]), Some(ManaAbilityIdentity::Granted { grant }));
    assert_eq!(plan_for(&c, &v, &blue, None).unwrap()[0].ability, want_g);

    let oc = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mut ov = v.clone();
    ov.viewer = PlayerId(0);
    ov.objects.push(land(&oc, "Exotic Orchard", 0));
    let op = plan_for(&oc, &ov, &blue, None).unwrap();
    assert!(op[0].source == ov.objects[2].handle && op[0].color == Some(U));

    v.objects[0].granted_abilities.clear();
    let tok: VisibleToken = serde_json::from_str(r#"{"name":"Saproling","keywords":[]}"#).unwrap();
    (v.objects[0].oracle_id, v.objects[0].token) = (String::new(), Some(tok));
    assert!(plan_for(&c, &v, &mc(&[G]), None).is_none());
    v.objects[0].granted_abilities = granted;
    assert_eq!(plan_for(&c, &v, &blue, None).unwrap()[0].ability, want_g);

    // CR 107.14. A quote spends each energy counter at most once.
    insert_mana_fixture(&mut c, lower(c!("61c89b11-65c9-4fda-bbcd-d84de25df801")));
    let mut hubs = empty_policy_view();
    hubs.objects = vec![land(&c, "Aether Hub", 3); 2];
    hubs.objects[1].handle = ObjectHandle("second hub".into());
    hubs.players[3].energy_counters = 1.into();
    assert!(plan_for(&c, &hubs, &mc(&[U, U]), None).is_none());
    assert!(plan_for(&c, &hubs, &blue, None).is_some());

    let mut hv = empty_policy_view();
    let pair = ColorHybridSymbol {
        colors: [Mana(W), Mana(U)],
    };
    let mut tried = 0;
    let found = first_announcement(&hv, &[pair; 3], |ch| {
        tried += 1;
        (ch[0] == Mana(W) && ch[2] == Mana(U)).then_some(())
    });
    assert!(found.unwrap().0 == [Mana(W), Mana(W), Mana(U)] && tried == 2);
    let phyr = ColorHybridSymbol {
        colors: [Mana(G), PayTwoLife],
    };
    hv.players[3].life = 3.into();
    tried = 0;
    let miss = first_announcement(&hv, &[phyr; 2], |_| {
        tried += 1;
        None::<()>
    });
    assert!(miss.is_none() && tried == 3);

    let mut cradle = lower(c!("7c427c3d-ecd8-45ef-bebd-8f10f4a311db"));
    if let ManaProduction::Repeated { count, .. } = &mut cradle.mana_abilities[0].production
        && let Amount::Count {
            set: SetExpr::Matching { filter, .. },
        } = count.as_mut()
    {
        filter.0.push(mtg_contracts::kir::Atom::Untapped);
    }
    insert_mana_fixture(&mut c, cradle);
    insert_mana_fixture(&mut c, lower(c!("5f2be3c2-060a-43e1-b63b-9cd3c78ffcb0")));

    let mut v = empty_policy_view();
    let mut isl = land(&c, "Island", 3);
    isl.characteristics
        .as_mut()
        .unwrap()
        .additional_types
        .push(CardKind::Creature);
    let mut cr = land(&c, "Forest", 3);
    let ch = cr.characteristics.as_mut().unwrap();
    (ch.kind, ch.subtypes) = (CardKind::Creature, vec![]);
    v.objects.extend([land(&c, "Gaea's Cradle", 3), isl, cr]);
    let p = plan_for(&c, &v, &mc(&[U, G]), None).unwrap();
    assert!(p[0].source == v.objects[1].handle && p[1].source == v.objects[0].handle);
    assert!(plan_for(&c, &v, &mc(&[U, G, G]), None).is_none());
    let res = [&v.objects[1].handle, &v.objects[2].handle];
    assert!(plan_with_reservations(&c, &v, &mc(&[G]), None, &[], &res).is_none());

    let mut cv = empty_policy_view();
    let mut big = land(&c, "Grizzly Bears", 2);
    big.characteristics.as_mut().unwrap().power = Some(4.into());
    cv.objects.extend([land(&c, "Ilysian Caryatid", 3), big]);
    assert!(plan_for(&c, &cv, &mc(&[U, U]), None).is_none());
    cv.objects[1].controller = PlayerId(3);
    let p = plan_for(&c, &cv, &mc(&[U, U]), None).unwrap();
    assert!(p.len() == 1 && p[0].source == cv.objects[0].handle && p[0].color == Some(U));
    assert!(plan_for(&c, &cv, &mc(&[U, B]), None).is_none());
}
