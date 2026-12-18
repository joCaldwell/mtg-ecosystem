//! Predefined tokens: Treasure mana_template under ability loss, Blood under Rest in Peace with
//! privacy/forged-outcome checks, Doubling Season per-creator batching, and Food activation.
//! CR 111.4, 111.10a-c/f/g, 601.2h, 614.6, 707.2.
use super::*;
use mtg_contracts::PredefinedToken;
use mtg_core::HistoryFact;
use mtg_witness::reject_forged;

const FOUNTAIN: &str = record!("abfa5753-8c02-4e2f-8f98-b0636907293a");
const COOKBOOK: &str = record!("37d5c720-d090-44bc-91df-0a7bab79a03e");
const DOUBLE: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const RIP: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
const ALLOY_ANIMIST: &str = record!("4acacdd2-a736-43a2-ad67-891b9bd124f8");
const DRESS_DOWN: &str = record!("c1cbbda0-e02b-4b9c-8669-ea87ca629520");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const KHER_KEEP: &str = record!("79638767-fbc7-451a-b29f-d93f2ac6f102");
const AWAKENING_ZONE: &str = record!("f955bc96-d602-4142-a9a2-87009cc7028c");
const ARGOTHIAN_OPPORTUNIST: &str = record!("cc9d3868-9814-4506-80b3-660bc462ff98");
const FLESH_CARVER: &str = record!("8fcaaf1c-c99b-4f28-bf95-7115a11e803d");

fn mana_tmpl(g: &Game, seat: u8, obj: ObjectId) -> Option<PredefinedToken> {
    token_row(g, seat, obj).mana_template
}

fn assert_tok(g: &Game, obj: ObjectId, kind: PredefinedToken) {
    let c = g.characteristics(obj).unwrap();
    assert!(
        c.kind == CardKind::Artifact
            && c.subtypes == kind.recipe().subtypes
            && c.power.is_none()
            && c.toughness.is_none()
            && c.colors.is_empty()
    );
    assert_eq!(
        mana_tmpl(g, 0, obj),
        matches!(kind, PredefinedToken::Gold | PredefinedToken::Treasure).then_some(kind)
    );
}

fn finish_discard(g: &mut Game, card: u32) {
    let obj = g.obj(card);
    let d = g.expect_decision(
        0,
        Reason::ChosenObjectCost {
            action: CostChoiceAction::Discard,
        },
    );
    assert_recoverable_pending(g);
    let before = g.observe_seat(1);
    let ans = d.pick_one(&Candidate::Object { object: obj }).unwrap();
    assert!(before.decision.is_none() && g.respond(PlayerId(1), d.id, ans.clone()).is_err());
    g.reply(&d, ans);
    // The accepted answer ends seat 0's announced wait; nothing else shows.
    let mut after = g.observe_seat(1);
    after.view.choosing.clone_from(&before.view.choosing);
    assert_eq!(after, before);
    let next = g.req();
    if next.reason == Reason::OrderCosts {
        assert_recoverable_pending(g);
        let first = next.pick_one(&next.candidates[0]).unwrap();
        g.reply(&next, first);
    } else {
        assert_eq!(next.reason, Reason::Priority);
    }
    assert_recoverable_pending(g);
}

#[test]
fn predefined_tokens_mana_template_blood_privacy_replacements_and_food() {
    for dd in [false, true] {
        let b = "any; 0H Rapacious Dragon; 0B Mountain*5; 0B Alloy Animist; 0B Forest*3; 1H Dress Down; 1H Turn to Frog; 1B Island*2; libs Island*6";
        let mut g = setup(
            &[RAPACIOUS_DRAGON, ALLOY_ANIMIST, DRESS_DOWN, TURN_TO_FROG],
            b,
        );
        exec(&mut g, "play 0 pay=1,2,3,4,5 check");
        let [anim, art]: [ObjectId; 2] = g.tokens(0, Some("Treasure Token")).try_into().unwrap();
        // Scryfall all_parts: the card that made them names the printing.
        let dragon = &g.state.rules.cards[&g.obj(0).card].oracle_id;
        assert!(
            [anim, art]
                .iter()
                .all(|t| token_row(&g, 1, *t).creator_oracle_id.as_ref() == Some(dragon))
        );
        exec(
            &mut g,
            &format!("use 6 t={} pay=7,8,9 check; pass", anim.card.0),
        );
        assert!(
            g.characteristics(anim)
                .unwrap()
                .has_type(CardKind::Creature)
                && mana_tmpl(&g, 0, anim) == Some(PredefinedToken::Treasure)
        );
        exec(
            &mut g,
            &if dd {
                "play 10 pay=12,13 check".into()
            } else {
                format!("play 11 t={} pay=12,13 check", anim.card.0)
            },
        );
        let res = restore_snapshot(&g, &g.snapshot().unwrap());
        for s in [0, 1] {
            for st in [&g, &res] {
                assert!(
                    mana_tmpl(st, s, anim).is_none()
                        && mana_tmpl(st, s, art) == Some(PredefinedToken::Treasure)
                );
            }
        }
    }

    let b = "any; 0H Blood Fountain; 0B Swamp; 0B Island; 1B Rest in Peace; 0H Grizzly Bears; 1B Swamp; 1H Grizzly Bears; libs Island*6";
    let mut g = setup(&[FOUNTAIN, RIP], b);
    exec(&mut g, "play 0 pay=1 check");
    let [blood]: [ObjectId; 1] = g.tokens(0, Some("Blood Token")).try_into().unwrap();
    assert_tok(&g, blood, PredefinedToken::Blood);
    let ident = &g.state.rules.tokens[&blood.card];
    let b_obj = g.current(blood).unwrap().clone();
    assert!(
        g.definition(blood.card).unwrap().provenance
            != g.copiable_definition(ident.source).unwrap().provenance
            && g.state.rules.cards[&blood.card].owner == PlayerId(0)
            && b_obj.controller == PlayerId(0)
            && !b_obj.tapped
    );

    let act = Candidate::Action {
        action: Action::ActivateAbility {
            object: blood,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    };
    // CR 111.10g: the rule's text, offered, and kept on the stack row once
    // the token paid for itself.
    let text = "{1}, {T}, Discard a card, Sacrifice this token: Draw a card.";
    let d = g.req();
    assert!(
        d.candidates.contains(&act)
            && g.respond(PlayerId(1), d.id, d.pick_one(&act).unwrap())
                .is_err()
    );
    let offers = crate::checked_decision_labels(&g, &d).decision_context;
    assert!(offers.unwrap().candidates.iter().any(|offer| {
        let source = offer.source.as_ref();
        source.is_some_and(|source| source.text == text)
    }));
    let mut opp = g.fork();
    exec(&mut opp, "pass");
    let od = opp.req();
    assert!(
        od.player == PlayerId(1) && od.reason == Reason::Priority && !od.candidates.contains(&act)
    );
    let mut tapped = g.fork();
    tapped
        .state
        .rules
        .objects
        .get_mut(&blood.card)
        .unwrap()
        .tapped = true;
    assert!(
        tapped
            .respond(PlayerId(0), d.id, d.pick_one(&act).unwrap())
            .is_err()
    );

    exec(&mut g, &format!("act {}", blood.card.0));
    let mut unpaid = g.fork();
    exec(&mut unpaid, "pay -");
    assert!(unpaid.req().reason == Reason::Priority && unpaid.current(blood).unwrap() == &b_obj);
    check(&unpaid, "zone 4=H0");
    unpaid.checked_recoverable();

    exec(&mut g, "pay 2; req");
    check(&g, "title 0=Blood Token");
    finish_discard(&mut g, 4);
    check(&g, "zone 4=E; hand 0=0");
    let row = g.observe_seat(1).view.stack.remove(0);
    let fountain = Some(g.state.rules.cards[&CardId(0)].oracle_id.clone());
    let (blood_use, bound) = (row.ability.unwrap(), row.bound.unwrap());
    assert_eq!(blood_use.source_name.as_deref(), Some("Blood Token"));
    assert_eq!(blood_use.creator_oracle_id, fountain);
    assert_eq!(blood_use.text.as_deref(), Some(text));
    assert_eq!(bound.action, Some(CostChoiceAction::Discard));
    let recs = &g.state.rules.history.records;
    assert!(g.object_id(blood.card).is_none()
        && recs.iter().filter(|r| r.player == PlayerId(0) && matches!(r.fact, HistoryFact::Discarded { cycled: false })).count() == 1
        && recs.iter().any(|r| matches!(&r.fact, HistoryFact::Moved { to: Some(Zone::Exile), appearance, .. } if appearance.object == Some(blood))));

    assert_restorable(&g);
    for (fld, val) in [
        (
            "destination",
            serde_json::json!({"zone": "graveyard", "owner": 0}),
        ),
        ("redirect", serde_json::Value::Null),
    ] {
        reject_forged(
            &g,
            |s| {
                let rows = s["stack"][0]["chosen_payment"].as_array_mut().unwrap();
                let row = rows
                    .iter_mut()
                    .find(|r| r["outcome"].get("moved").is_some());
                let moved = row.unwrap()["outcome"]["moved"].as_object_mut().unwrap();
                // A `None` redirect is omitted from the canonical encoding.
                if val.is_null() {
                    moved.remove(fld);
                } else {
                    moved.insert(fld.into(), val);
                }
            },
            "snapshot chosen-object cost outcome invariant",
        );
    }
    exec(&mut g, "settle");
    check(&g, "hand 0=1");

    let mut g = setup(
        &[FOUNTAIN, DOUBLE],
        "any; 0H Blood Fountain; 0B Doubling Season; 0B Swamp; 1H Blood Fountain; 1B Swamp; libs Island*6",
    );
    exec(&mut g, "play 0 pay=2 check");
    let blood = g.tokens(0, Some("Blood Token"));
    assert_eq!(blood.len(), 2);
    check(&g, "tok 1:Blood Token=0; hand 0=0");
    for &id in &blood {
        assert_tok(&g, id, PredefinedToken::Blood);
        check(&g, &format!("can_act {}=n", id.card.0));
    }
    exec(&mut g, "to_main 1; play 3 pay=4 check");
    let creations: Vec<_> = g
        .trace()
        .occurrences()
        .filter_map(|r| r.actual.creation.as_ref())
        .filter(|c| c.predefined == Some(PredefinedToken::Blood))
        .map(|c| (c.controller.0, c.objects.len()))
        .collect();
    let ob = g.tokens(1, Some("Blood Token"))[0];
    assert!(creations == [(0, 2), (1, 1)] && g.state.rules.cards[&ob.card].owner == PlayerId(1));
    assert_tok(&g, ob, PredefinedToken::Blood);

    let mut g = setup(
        &[COOKBOOK],
        "any; 0B The Underworld Cookbook; 0H Grizzly Bears; 0B Island*2; libs Island*6",
    );
    let moves = g.capture_moves(|g| {
        exec(g, "act 0");
        finish_discard(g, 1);
    });
    check(&g, "zone 1=G0");
    // CR 701.9a, 400.2: a cost discard's move; only the owner gets the hand handle.
    let hand = Zone::Hand { owner: PlayerId(0) };
    let yard = Zone::Graveyard { owner: PlayerId(0) };
    let own = vec![(hand, yard, true, true, None)];
    let other = vec![(hand, yard, false, true, None)];
    assert_eq!(moves[..2], [own, other]);
    exec(&mut g, "settle");
    let [food]: [ObjectId; 1] = g.tokens(0, Some("Food Token")).try_into().unwrap();
    assert_tok(&g, food, PredefinedToken::Food);
    exec(&mut g, &format!("use {} pay=2,3 check", food.card.0));
    check(&g, "life 0=43");
    assert!(g.object_id(food.card).is_none());
}

/// CR 111.4: a named recipe token shows its name; CR 111.3, 605.1a: its
/// quoted mana ability stays a mana ability; CR 111.10h: a Powerstone is
/// its row; CR 608.2h: an X/X reads its dead source's pumped power once,
/// and the saved token restores.
#[test]
fn recipe_tokens_named_quoted_mana_and_powerstone() {
    run(
        &[FLESH_CARVER],
        "0B Flesh Carver; 0H Giant Growth; 0H Murder; 0B Forest; 0B Swamp*3",
        "play 1 t=0 pay=3; play 2 t=0 pay=4,5,6; settle; restore",
        "tok 0:Horror Token=1; pt T0=5/5",
    );
    let g = run(
        &[KHER_KEEP],
        "any; 0B Kher Keep; 0B Mountain*2",
        "use 0 pay=1,2",
        "tok 0:Kobolds of Kher Keep=1",
    );
    let [kobold] = g
        .tokens(0, Some("Kobolds of Kher Keep"))
        .try_into()
        .unwrap();
    assert_eq!(token_row(&g, 1, kobold).name, "Kobolds of Kher Keep");
    run(
        &[AWAKENING_ZONE],
        "1B Awakening Zone; libs Island*6",
        "to_choice; opt y; settle; mana T0; req",
        "tok 1=0; mana 1=C:1",
    );
    let g = run(
        &[ARGOTHIAN_OPPORTUNIST],
        "0H Argothian Opportunist; 0B Forest*3",
        "play 0 pay=1,2,3; settle",
        "tok 0:Powerstone Token=1; tap T0=y",
    );
    let [stone] = g.tokens(0, Some("Powerstone Token")).try_into().unwrap();
    assert_eq!(mana_tmpl(&g, 0, stone), Some(PredefinedToken::Powerstone));
}
