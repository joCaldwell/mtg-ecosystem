//! Shared fixture builders for suspended kernel control snapshots (`formats_tests`).
use super::formats_tests::{actions_scenario, cast_edict};
use super::*;

fn edict_prep(f: impl FnOnce(&mut Prepared, &mut SpellProgram)) -> Prepared {
    let (mut p, mut tmp) = (actions_scenario(), actions_scenario());
    let cat = Arc::make_mut(&mut p.catalog);
    let d = cat.definitions.iter_mut().find(|d| d.name == "Cruel Edict");
    let prog = d.unwrap().spell.as_mut().unwrap();
    let mut copy = prog.clone();
    f(&mut tmp, &mut copy);
    (p.config, *prog) = (tmp.config, copy);
    p.catalog_digest = digest(cat).unwrap();
    p
}

pub(crate) fn suspended_control() -> Game {
    let raw = r#"{"op":"kernel","node":{"seq":[{"if":{"condition":{"cond":"exists","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]}},"then":{"optional":{"chooser":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"node":{"do":{"verb":"gain_life","player":{"player":"opponents_of","of":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"amount":{"amount":"fixed","value":"2"}}}}}}},{"choose":{"var":3,"chooser":{"by":"decision","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"domain":{"domain":"objects","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]},"minimum":{"amount":"fixed","value":"1"},"maximum":{"amount":"fixed","value":"1"}},"body":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"count","set":{"set":"pool","pool":{"ref":"bound_var","id":3}}}}}}},{"keep":{"id":10,"node":{"pay":{"who":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"price":[{"terms":[{"life":{"is":{"amount":"fixed","value":"3"}}}]}]}}}},{"if":{"condition":{"cond":"not","condition":{"cond":"past","of":{"past":"step","id":10},"is":"accepted"}},"then":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"10"}}}}},{"keep":{"id":11,"node":{"pay":{"who":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"price":[{"mana":{"base":{"generic":"0","colored":[]}}}]}}}},{"if":{"condition":{"cond":"not","condition":{"cond":"past","of":{"past":"step","id":11},"is":"accepted"}},"then":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"10"}}}}}]},"source_block":0}"#;
    let mut g = cast_edict(edict_prep(|_, p| p.instructions = vec![j(raw)]));
    assert!(g.req().reason == Reason::OptionalEffect && g.state.rules.frames.len() > 1);
    g.validate_state().unwrap();
    g
}

pub(super) fn suspended_counted_draw() -> Game {
    let raw = r#"{"op":"kernel","node":{"seq":[{"keep":{"id":0,"node":{"optional":{"chooser":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"node":{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"target","slot":0}},"amount":{"amount":"fixed","value":"2"}}}}}}},{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"target","slot":0}},"amount":{"amount":"fixed","value":"0"}}},{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"0"}}},{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"var","of":{"ref":"past","of":{"past":"step","id":0},"role":"amount"}}}}]},"source_block":0}"#;
    let prep = edict_prep(|_, p| {
        let player = kir::TargetKind::player(kir::PlayerExpr::EachPlayer);
        (p.targets[0].things, p.instructions) = (vec![player], vec![j(raw)]);
    });
    let mut g = cast_edict(prep);
    pick_flag(&mut g, Flag::Accept);
    let init = g.state.rules.libraries[&PlayerId(1)].len();
    for _ in 0..16 {
        susp1(&mut g);
        if g.state.rules.libraries[&PlayerId(1)].len() + 1 == init {
            return g;
        }
    }
    panic!("draw did not commit")
}

pub(crate) fn suspended_computed_payment() -> Game {
    let raw = r#"{"op":"kernel","node":{"seq":[{"keep":{"id":12,"node":{"pay":{"who":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"price":[{"mana":{"base":{"generic":"0","colored":[]},"plus":{"amount":"count","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"land"},{"atom":"untapped"},{"atom":"controlled_by","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}}]}}}}]}}}},{"if":{"condition":{"cond":"past","of":{"past":"step","id":12},"is":"accepted"},"then":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"1"}}}}}]},"source_block":0}"#;
    let prep = edict_prep(|_, p| {
        let you = kir::PlayerExpr::you(kir::Context::Spell);
        let opponent = kir::TargetKind::player(kir::PlayerExpr::OpponentsOf {
            player: Box::new(you),
        });
        (p.targets[0].things, p.instructions) = (vec![opponent], vec![j(raw)]);
    });
    let mut g = cast_edict(prep);
    assert_eq!(g.next_test_decision().reason, Reason::OptionalEffect);
    pick_flag(&mut g, Flag::Accept);
    let cost_of = |g: &mut Game| match g.req().shape {
        Shape::Pay { cost, .. } => cost,
        _ => panic!("missing payment price"),
    };
    let orig = cost_of(&mut g);
    assert!(orig.generic > Quantity::zero());
    let land = Driver::object(&g, 7);
    let mana = g.next_test_decision().activate_mana(land);
    ans(&mut g, mana);
    assert!(cost_of(&mut g) == orig && g.current(land).unwrap().tapped);
    g
}

pub(super) fn suspended_creature_payment(required: bool) -> Game {
    let req = if required { r#","must":true"# } else { "" };
    let inst = format!(
        r#"{{"op":"kernel","node":{{"seq":[{{"keep":{{"id":10,"node":{{"pay":{{"who":{{"player":"is","who":{{"ref":"controller","role":"spell_controller"}}}},"price":[{{"terms":[{{"things":{{"act":"sacrifice","n":{{"is":{{"amount":"fixed","value":"1"}}}},"any_of":[{{"filter":[{{"atom":"type","kind":"creature"}}],"zone":"battlefield"}}]}}}}]}}]{req}}}}}}}}},{{"if":{{"condition":{{"cond":"past","of":{{"past":"step","id":10}},"is":"accepted"}},"then":{{"do":{{"verb":"gain_life","player":{{"player":"is","who":{{"ref":"controller","role":"spell_controller"}}}},"amount":{{"amount":"fixed","value":"5"}}}}}}}}}}]}},"source_block":0}}"#
    );
    let mut g = cast_edict(edict_prep(|prep, p| {
        prep.config.cards[1].controller = PlayerId(0);
        p.instructions = vec![j(&inst)];
    }));
    let exp = if required {
        Reason::Sacrifice
    } else {
        Reason::OptionalEffect
    };
    assert_eq!(g.req().reason, exp);
    g.validate_state().unwrap();
    g
}

fn twice_voted(answered: usize) -> Game {
    let raw = r#"{"op":"kernel","node":{"choose":{"var":0,"chooser":{"by":"each","member":90,"players":{"player":"each_player"},"vote":true,"start":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"domain":{"domain":"words","words":["death","torture"]},"body":{"choose":{"var":1,"chooser":{"by":"each","member":90,"players":{"player":"each_player"},"vote":true,"start":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"domain":{"domain":"words","words":["death","torture"]},"body":{"choose":{"var":3,"chooser":{"by":"decision","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"domain":{"domain":"objects","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]},"minimum":{"amount":"fixed","value":"1"},"maximum":{"amount":"fixed","value":"1"}},"body":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"sum","terms":[{"amount":"votes","var":0,"word":0},{"amount":"votes","var":1,"word":0}]}}}}}}}}},"source_block":0}"#;
    let mut g = cast_edict(edict_prep(|_, p| p.instructions = vec![j(raw)]));
    let vote = Reason::ChooseValue {
        kind: mtg_core::ChooseValueKind::Word,
    };
    for _ in 0..answered {
        let d = g.req();
        assert_eq!(d.reason, vote);
        g.reply(&d, pass_pick());
    }
    assert_eq!(g.req().reason == vote, answered < 8);
    g.validate_state().unwrap();
    g
}

pub(crate) fn suspended_votes() -> [Game; 2] {
    [twice_voted(1), twice_voted(8)]
}
