//! One resolved continuous record (CAP-7 PR 1): ability loss, partial base
//! P/T setters, creature-type setters, a keyword grant on a noncreature, a
//! set locked at resolution and an indefinite Amass subtype that outlives
//! cleanup. CR 113.10, 205.1a, 514.2, 611.2a/c, 613.1b/d-f, 613.4b-c,
//! 613.6-7, 701.47a-b, 702.10.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! fixture {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const TURN_TO_FROG: &str = fixture!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const SARUMANS_TRICKERY: &str = fixture!("1b415806-a3e3-4d87-b4c1-ccd11a8ee589");
const LAZOTEP_REAVER: &str = fixture!("85643f9b-49ea-434b-9f27-c1431064345e");
const SINGING_TREE: &str = fixture!("23f9bee4-ac7e-4828-82c0-576fee0d29b7");
const AMBUSH_VIPER: &str = fixture!("8957f7c2-040c-4048-9f21-efa7c97682b7");

fn stats(g: &Game, object: ObjectId) -> (Option<Quantity>, Option<Quantity>) {
    let facts = g.characteristics(object).unwrap();
    (facts.power, facts.toughness)
}

fn pt(power: i64, toughness: i64) -> (Option<Quantity>, Option<Quantity>) {
    (Some(power.into()), Some(toughness.into()))
}

/// Pass priority, pick the first offered object for a resolution choice,
/// and stop on an empty stack.
fn settle_choosing(g: &mut Game) {
    for _ in 0..60 {
        let r = Driver::request(g, u64::MAX);
        let answer = match &r.reason {
            Reason::Priority
                if g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty() =>
            {
                return checked(g);
            }
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::ResolveObjectChoice => r.pick_object(r.objects_offered()[0]),
            x => panic!("settle {x:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("stack did not settle");
}

// CR 205.1b, 613.1d/f, 613.4b: "loses all abilities and becomes a blue Frog
// with base power and toughness 1/1" until end of turn; cleanup restores it.
#[test]
fn turn_to_frog_removes_abilities_and_sets_frog_until_cleanup() {
    let mut g = with(
        board(&[TURN_TO_FROG]),
        &[
            ("Turn to Frog", 0, true),
            ("Vampire Nighthawk", 1, false),
            ("Island", 0, false),
            ("Island", 0, false),
        ],
    );
    let hawk = object(&g, 1);
    cast_on(&mut g, 0, &[target(hawk)], &[2, 3]);
    let frog = g.characteristics(hawk).unwrap();
    assert_eq!(frog.colors, [Color::U]);
    assert_eq!(frog.subtypes, ["Frog"]);
    assert_eq!(stats(&g, hawk), pt(1, 1));
    assert!(keywords(&g, hawk).is_empty());
    let mut forged = g.fork();
    let effect = forged.state.rules.effects.first_mut().unwrap();
    let ResolvedEffectKind::Continuous { changes, .. } = &mut effect.kind else {
        panic!("ability loss");
    };
    let [ResolvedChange::RemoveAllAbilities { except_own_grants }] = changes.as_mut_slice() else {
        panic!("one ability loss change");
    };
    *except_own_grants = true;
    assert!(forged.validate_state().is_err());
    next_turn(&mut g);
    let hawk_again = g.characteristics(hawk).unwrap();
    assert_eq!(hawk_again.colors, [Color::B]);
    assert!(hawk_again.has_subtype("Vampire") && !hawk_again.has_subtype("Frog"));
    assert_eq!(stats(&g, hawk), pt(2, 3));
    assert!(keywords(&g, hawk).contains(&KeywordAbility::Flying));
    assert!(g.state.rules.effects.is_empty());
    checked(&g);
}

// CR 113.10, 603.3d: "It" is the tapped target; it loses all abilities until
// end of turn.
// CR 701.47a-b, 611.2a: the Army becomes an Orc in addition to its other
// types, with no stated duration, so it stays an Orc after cleanup.
#[test]
fn sarumans_trickery_makes_an_existing_army_an_orc_beyond_cleanup() {
    let mut g = with(
        board(&[SARUMANS_TRICKERY, LAZOTEP_REAVER]),
        &[
            ("Lazotep Reaver", 0, true),
            ("Saruman's Trickery", 0, true),
            ("Grizzly Bears", 0, true),
            ("Swamp", 0, false),
            ("Swamp", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Swamp", 0, false),
        ],
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4]);
    settle_choosing(&mut g);
    let army = g
        .state
        .rules
        .objects
        .values()
        .find(|o| g.state.rules.tokens.contains_key(&o.id.card))
        .unwrap()
        .id;
    let zombie = g.characteristics(army).unwrap();
    assert!(zombie.has_subtype("Army") && !zombie.has_subtype("Orc"));
    Driver::cast(&mut g, CardId(2));
    Driver::pay(&mut g, &[5, 6]);
    assert_eq!(Driver::request(&mut g, u64::MAX).reason, Reason::Priority);
    let bears = g.state.rules.stack.first().unwrap().id;
    Driver::cast(&mut g, CardId(1));
    let r = Driver::request(&mut g, u64::MAX);
    let answer = r.pick_one(&Candidate::Stack { stack: bears }).unwrap();
    g.respond(r.player, r.id, answer).unwrap();
    Driver::pay(&mut g, &[7, 8, 9]);
    settle_choosing(&mut g);
    let orc = g.characteristics(army).unwrap();
    assert!(orc.has_subtype("Zombie") && orc.has_subtype("Orc"));
    assert_eq!(orc.power, Some(2.into()));
    next_turn(&mut g);
    let orc = g.characteristics(army).unwrap();
    assert!(orc.has_subtype("Zombie") && orc.has_subtype("Army") && orc.has_subtype("Orc"));
    assert_eq!(g.state.rules.effects.len(), 1);
    checked(&g);
}

// CR 302.6, 613.1b/f: Hijack's haste applies to a stolen noncreature
// artifact, and both effects end in cleanup.
// CR 613.4b: Singing Tree sets only base power; toughness keeps its value.
#[test]
fn singing_tree_sets_only_the_attackers_base_power() {
    let mut g = with(
        board(&[SINGING_TREE]),
        &[("Singing Tree", 0, false), ("Grizzly Bears", 0, false)],
    );
    let [tree, bears] = [0, 1].map(|card| object(&g, card));
    let r = attackers(&mut g);
    g.respond(r.player, r.id, r.attack(vec![(bears, PlayerId(1))]))
        .unwrap();
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: tree,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.entity_targets(vec![target(bears)]))
        .unwrap();
    settle(&mut g, &[]);
    assert_eq!(stats(&g, bears), pt(0, 2));
    let mut r = Driver::request(&mut g, u64::MAX);
    while r.reason == Reason::Priority {
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
        r = Driver::request(&mut g, u64::MAX);
    }
    assert_eq!(r.reason, Reason::Blockers);
    g.respond(r.player, r.id, r.block(vec![])).unwrap();
    next_turn(&mut g);
    assert_eq!(stats(&g, bears), pt(2, 2));
    checked(&g);
}

// CR 613.4b-c, 613.7: Chariot's base toughness 1 applies in 7b, then a later
// Giant Growth adds in 7c; flying ends with both in cleanup.
// CR 509.1b, 611.2c, 613.4c: Falter's live rule and Giant Growth's captured
// pump share one turn; both end in cleanup.
// CR 611.2c: Vedalken Humiliator's set is the opponents' creatures at
// resolution; ability loss and base 1/1 lower as two captured records.
// CR 205.1a, 613.1d-f, 613.4b, 613.6: one effect that makes Vampire Nighthawk
// a blue Dragon Illusion, removes all its abilities and then grants flying
// keeps the flying it grants; cleanup restores the printed creature.
// CR 611.2c: Vedalken Humiliator's affected set is the opponents' creatures
// when its trigger resolves. Ambush Viper, flashed in afterward, keeps
// deathtouch and its printed 2/1.
#[test]
fn vedalken_humiliator_locks_its_set_at_resolution() {
    let mut g = with(
        board(&[VEDALKEN_HUMILIATOR, AMBUSH_VIPER]),
        &[
            ("Vedalken Humiliator", 0, false),
            ("Sol Ring", 0, false),
            ("Sol Ring", 0, false),
            ("Sol Ring", 0, false),
            ("Vampire Nighthawk", 1, false),
            ("Ambush Viper", 1, true),
            ("Forest", 1, false),
            ("Forest", 1, false),
        ],
    );
    let [humiliator, hawk] = [0, 4].map(|card| object(&g, card));
    let r = attackers(&mut g);
    g.respond(r.player, r.id, r.attack(vec![(humiliator, PlayerId(1))]))
        .unwrap();
    for _ in 0..20 {
        let r = Driver::request(&mut g, u64::MAX);
        assert_eq!(r.reason, Reason::Priority);
        if g.state.rules.stack.is_empty() && r.player == PlayerId(1) {
            break;
        }
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
    }
    assert_eq!(stats(&g, hawk), pt(1, 1));
    assert!(keywords(&g, hawk).is_empty());
    Driver::cast(&mut g, CardId(5));
    Driver::pay(&mut g, &[6, 7]);
    settle(&mut g, &[]);
    let viper = g.object_id(CardId(5)).unwrap();
    assert_eq!(g.zone(viper), Some(Zone::Battlefield));
    assert_eq!(stats(&g, viper), pt(2, 1));
    assert!(keywords(&g, viper).contains(&KeywordAbility::Deathtouch));
    assert_eq!(stats(&g, hawk), pt(1, 1));
    checked(&g);
}

// CR 205.1a, 613.1d-e, 613.4b-c, 613.7: "becomes a blue Serpent with base
// power and toughness 5/5" replaces only creature types. A Forest that Natural
// Affinity made a 2/2 creature stays a land and a Forest, turns blue in layer
// 5, takes the later 5/5 in 7b and a later Giant Growth in 7c.
