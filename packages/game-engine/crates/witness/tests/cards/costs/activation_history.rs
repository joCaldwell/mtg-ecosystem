//! "Activate only if" conditions on turn history, opponents' boards, shared
//! names, graveyard card types and life from current-cut (CR 602.5, 500,
//! 601.2i, 111.2, 102.2-102.3, 201.2, 205.2a, 103.4). One measurement
//! decides whether an activation is offered and may begin; the counts it
//! read stay with the activation and survive a snapshot round trip.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_core::HistoryFact;
use mtg_core::ManaAbilityIdentity;
use mtg_witness::{check, exec, setup};

const IDOL: &str = record!("c232d974-9c65-4bce-b045-e5a7cc0c62e0");
const ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const PRIEST: &str = record!("c6064c08-e4e0-49f4-9f0b-55cdecf443af");
const ATLAS: &str = record!("cb923c4d-1d2e-4039-90bb-72d1981b9738");
const SCEPTRE: &str = record!("ce08aff3-efe6-4186-9557-274e00a7ca38");
const STALLION: &str = record!("0dc6a90e-c517-445e-9a93-29b3119fb4dc");

/// The values an activation condition read, in order (CR 602.5).
fn read_values(c: &ConditionEvidence) -> Vec<u32> {
    c.observed
        .iter()
        .filter_map(|o| match o {
            Observed::Value(v) => v.to_u32(),
            Observed::Absent | Observed::Members(_) => None,
        })
        .collect()
}

/// Passing evidence that read `counts`.
fn read_counts(counts: Vec<u32>) -> ConditionEvidence {
    ConditionEvidence {
        passed: true,
        observed: counts
            .into_iter()
            .map(|n| Observed::Value(i64::from(n).into()))
            .collect(),
    }
}

/// The top stack entry's recorded activation-time counts.
fn evidence(g: &Game) -> Option<Vec<u32>> {
    match &g.state.rules.stack.last()?.kind {
        StackKind::Activated { condition, .. } => condition.as_ref().map(read_values),
        _ => None,
    }
}

/// A fork whose top activation carries `counts` instead.
fn forge(g: &Game, counts: Vec<u32>) -> Game {
    let mut f = g.fork();
    let StackKind::Activated { condition, .. } = &mut f.state.rules.stack.last_mut().unwrap().kind
    else {
        panic!("expected an activated stack entry")
    };
    *condition = Some(read_counts(counts));
    f
}

fn may(g: &Game, seat: u8, object: ObjectId, ability: u32) -> bool {
    g.validate_activation(
        PlayerId(seat),
        object,
        ActivatedAbilityIdentity::Printed { index: ability },
    )
    .is_ok()
}

/// Idol of Oblivion: "{T}: Draw a card. Activate only if you created a token
/// this turn." Raise the Alarm creates two tokens; the draw then reads both
/// (CR 111.2) and keeps that count. Counts the turn never reached, or that
/// fail the condition, are rejected.
#[test]
fn idol_of_oblivion_draws_after_its_controller_creates_a_token() {
    mtg_witness::lower_tiers(IDOL, Tiers::EXECUTES);
    let mut g = setup(
        &[IDOL, ALARM],
        "any; profile=r4-cost-witness; 0B Idol of Oblivion; 0H Raise the Alarm; 0B Plains; \
         0B Sol Ring; 1H Raise the Alarm; libs Forest*3",
    );
    let idol = g.obj(0);
    assert!(!g.priority_actions().contains(&activate(idol, 0)));
    assert!(!may(&g, 0, idol, 0));
    exec(&mut g, "play 1 pay=2,3 check");
    assert_eq!(
        u32::try_from(
            turn_history(&g, 0)
                .filter(|fact| matches!(fact, HistoryFact::CreatedToken {}))
                .count()
        )
        .unwrap(),
        2
    );
    assert_eq!(
        u32::try_from(
            turn_history(&g, 1)
                .filter(|fact| matches!(fact, HistoryFact::CreatedToken {}))
                .count()
        )
        .unwrap(),
        0
    );
    let hand = g.hand_cards(0).len();
    assert!(g.priority_actions().contains(&activate(idol, 0)));
    Driver::action(&mut g, activate(idol, 0));
    g.req();
    assert_eq!(evidence(&g), Some(vec![2]));
    assert_restorable(&g);
    forge(&g, vec![2]).validate_state().unwrap();
    for counts in [vec![0], vec![3], vec![2, 2]] {
        assert!(
            forge(&g, counts.clone()).validate_state().is_err(),
            "{counts:?}"
        );
    }
    g.settle_and_recover();
    assert_eq!(g.hand_cards(0).len(), hand + 1);
    assert_recoverable((&g).into());
}

/// Skirsdag High Priest: "Morbid — {T}, Tap two untapped creatures you
/// control: Create a 5/5 black Demon creature token with flying. Activate
/// only if a creature died this turn." An opponent's creature dying counts.
#[test]
fn skirsdag_high_priest_reads_any_creature_dying() {
    let mut g = setup(
        &[PRIEST],
        "profile=r4-cost-witness; unstarted; 0B Skirsdag High Priest; 0B Grizzly Bears*2; \
     1B Grizzly Bears; 0H Lightning Bolt; 0B Mountain; empty",
    );
    let priest = g.obj(0);
    assert!(!may(&g, 0, priest, 0));
    exec(&mut g, "play 4 t=3 pay=5 check");
    assert!(may(&g, 0, priest, 0));
    assert!(g.priority_actions().contains(&activate(priest, 0)));
    assert_restorable(&g);
    assert_recoverable((&g).into());
}

/// Endless Atlas: "{2}, {T}: Draw a card. Activate only if you control three
/// or more lands with the same name." Sceptre of Eternal Glory's second mana
/// ability has the same condition (CR 201.2, 605.3a). Two Forests and an
/// Island are not three of one name.
#[test]
fn shared_name_conditions_count_one_name() {
    let printed = |index| Candidate::ManaAbility {
        ability: ManaAbilityIdentity::Printed { index },
    };
    for (third, holds) in [("Island", false), ("Forest", true)] {
        let mut g = setup(
            &[ATLAS, SCEPTRE],
            &format!(
                "0B Endless Atlas; 0B Sceptre of Eternal Glory; 0B Forest*2; 0B {third}; 0B Sol Ring; libs Forest*3"
            ),
        );
        let [atlas, sceptre] = [0, 1].map(|i| g.obj(i));
        assert_eq!(g.priority_actions().contains(&activate(atlas, 0)), holds);
        let mut f = g.fork();
        let answer = f.next_test_decision().activate_mana(sceptre);
        Driver::answer(&mut f, u64::MAX, answer);
        let d = f.req();
        let expected: Vec<_> = if holds {
            vec![printed(0), printed(1)]
        } else {
            vec![printed(0)]
        };
        assert_eq!(d.candidates, expected, "{d:?}");
        if holds {
            Driver::action(&mut g, activate(atlas, 0));
            exec(&mut g, "pay 5");
            assert_eq!(evidence(&g), Some(vec![3]));
            assert!(forge(&g, vec![2]).validate_state().is_err());
            exec(&mut g, "restore; settle");
        }
    }
}

/// Stallion of Ashmouth: "Delirium — Activate only if there are four or
/// more card types among cards in your graveyard." (CR 205.2a)
#[test]
fn stallion_of_ashmouth_counts_card_types_in_its_graveyard() {
    for artifact in [false, true] {
        let own_artifact = if artifact { "; 0G Sol Ring" } else { "" };
        let mut g = setup(
            &[STALLION],
            &format!(
                "0B Stallion of Ashmouth; 0B Swamp; 0B Forest; 0G Forest; \
                 0G Lightning Bolt; 0G Grizzly Bears; 1G Sol Ring{own_artifact}; empty"
            ),
        );
        check(
            &g,
            if artifact {
                "can_act 0=y"
            } else {
                "can_act 0=n"
            },
        );
        if artifact {
            exec(&mut g, "act 0; pay 1,2");
            assert_eq!(evidence(&g), Some(vec![4]));
            for counts in [vec![3], vec![10]] {
                assert!(forge(&g, counts).validate_state().is_err());
            }
            exec(&mut g, "restore; settle");
        }
    }
}

const PIT_IMP: &str = record!("3decbc45-3e79-455f-9d62-878ee31b458d");

/// Pit Imp: "{B}: This creature gets +1/+0 until end of turn. Activate no
/// more than twice each turn." Two completed activations use the limit
/// (CR 602.5b); the uses survive a round trip, forged or gapped uses are
/// rejected, and the Imp returned to hand and recast is a new object with
/// a fresh limit (CR 400.7).
#[test]
fn pit_imp_activates_at_most_twice_per_object_each_turn() {
    let mut g = setup(
        &[PIT_IMP],
        "profile=r4-cost-witness; unstarted; 0B Pit Imp; 0B Swamp*4; 0H Unsummon; 0B Island; empty",
    );
    let imp = g.obj(0);
    for script in ["use 0 pay=1 check", "use 0 pay=2 check"] {
        check(&g, "can_act 0=y");
        exec(&mut g, script);
    }
    assert_eq!(g.state.rules.activation_uses.len(), 2);
    assert!(!g.priority_actions().contains(&activate(imp, 0)));
    assert!(!may(&g, 0, imp, 0));
    // Pit Imp is 0/1: two resolved pumps.
    assert_eq!(g.characteristics(imp).unwrap().power, Some(2.into()));
    // A third use, or a second use without its first, is rejected.
    let used = *g.state.rules.activation_uses.iter().next().unwrap();
    let mut f = g.fork();
    f.state
        .rules
        .activation_uses
        .insert(stack_costs::ActivationUse { nth: 2, ..used });
    assert!(f.validate_state().is_err());
    let mut f = g.fork();
    f.state.rules.activation_uses.retain(|k| k.nth != 0);
    assert!(f.validate_state().is_err());
    // CR 400.7: bounced and recast, the Imp is a new object.
    exec(&mut g, "play 5 t=0 pay=6 check");
    assert!(g.state.rules.activation_uses.is_empty());
    let card = imp.card;
    Driver::cast(&mut g, card);
    exec(&mut g, "pay 3; settle");
    let again = g.object_id(card).unwrap();
    assert_ne!(again, imp);
    assert!(g.priority_actions().contains(&activate(again, 0)));
}

const BEAR: &str = record!("2f6f49a4-f2ea-4147-a6d3-69cf875c302e");

/// Dragon-Scarred Bear: "Formidable — {1}{G}: Regenerate this creature.
/// Activate only if creatures you control have total power 8 or greater."
/// Only your creatures count (CR 208.1); 3 + 2 + 2 is seven, and a
/// Colossal Dreadmaw makes it thirteen.
#[test]
fn formidable_reads_the_total_power_you_control() {
    for dreadmaw in [false, true] {
        let ally = if dreadmaw {
            "; 0B Colossal Dreadmaw"
        } else {
            ""
        };
        let mut g = setup(
            &[BEAR],
            &format!(
                "0B Dragon-Scarred Bear; 0B Forest*2; 0B Grizzly Bears*2; 1B Colossal Dreadmaw{ally}; empty"
            ),
        );
        check(
            &g,
            if dreadmaw {
                "can_act 0=y"
            } else {
                "can_act 0=n"
            },
        );
        if dreadmaw {
            exec(&mut g, "act 0; pay 1,2");
            assert_eq!(evidence(&g), Some(vec![13]));
            assert!(forge(&g, vec![7]).validate_state().is_err());
            exec(&mut g, "restore; settle");
        }
    }
}

const RAPACIOUS_DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");

/// Cast Murder on `target`, sacrifice `source` for black mana in its mana
/// window and finish with too little mana, so the cast and every mana
/// activation are reversed (CR 734.1). `during` sees the held receipt.
fn failed_murder(
    g: &mut Game,
    murder: ObjectId,
    target: ObjectId,
    source: ObjectId,
    during: impl Fn(&Game),
) {
    Driver::cast(g, murder.card);
    Driver::pick_object(g, target);
    let d = g.req();
    let slot = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: source },
        })
        .unwrap();
    Driver::answer(
        g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Activate { source: slot },
        },
    );
    let d = g.req();
    if matches!(d.reason, Reason::ManaColor { .. }) {
        let black = d.pick_one(&Candidate::Color { color: Color::B }).unwrap();
        g.reply(&d, black);
        g.req();
    }
    during(g);
    Driver::answer(
        g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    assert_eq!(g.req().reason, Reason::Priority);
    check(g, "stack=0");
}

/// The ledger rows the held mana receipts of the current payment frame
/// would revert.
fn held_turn_history(g: &Game) -> Vec<mtg_core::HistoryRecord> {
    let (Frame::Mana { cast } | Frame::Payment { cast, .. }) = &g.state.rules.frame else {
        panic!("expected a mana window")
    };
    cast.mana_activations
        .iter()
        .flat_map(|p| p.ledger.records.clone())
        .collect()
}

const WILD_CANTOR: &str = record!("24472823-d33c-4d96-add1-233116f6f4f7");

/// CR 302.6, 605.3b, 700.4, 734.1: a newly entered Cantor can pay its
/// sacrifice cost. Its death triggers once if the cast completes, and
/// reversal of the cast removes the death and pending trigger together.
#[test]
fn wild_cantor_death_survives_only_a_completed_payment() {
    const OVERSEER: &str = record!("c1f085ce-5b52-45b3-aef0-f77f36b3da36");
    for complete in [false, true] {
        let mut g = setup(
            &[WILD_CANTOR, OVERSEER],
            "any; profile=r4-cost-witness; unstarted; 0H Wild Cantor; 0B Forest; 0H Murder; 1B Grizzly Bears; \
     1B Overseer of the Damned; 0B Swamp; 0B Island; libs Island*4",
        );
        exec(&mut g, "cast 0");
        g.expect_decision(0, Reason::ManaCostChoices);
        exec(&mut g, "hyb G; pay 1; settle");

        let cantor = g.obj(0);
        let observer = g.obj(4);
        let history = g.state.rules.history.clone();
        let before = g.current(cantor).unwrap().clone();
        let mana = g.state.rules.players[0].mana.clone();
        let target = g.obj(3);
        exec(&mut g, "cast 2");
        Driver::pick_object(&mut g, target);
        let d = g.req();
        g.reply(&d, d.activate_mana(cantor));
        let d = g.req();
        assert!(matches!(d.reason, Reason::ManaColor { .. }));
        check(&g, "zone 0=G0");
        // CR 113.7a, 608.2h: the color choice names the sacrificed Cantor's
        // ability, read from the facts its paid receipt kept.
        let QueryResult::Complete(QueryValue::Observation(seen)) =
            g.observe(PlayerId(0), Budget::unlimited())
        else {
            panic!("observation");
        };
        let source = seen.decision_context.unwrap().source.unwrap();
        assert_eq!(
            (source.kind, source.ability, source.text.as_ref()),
            (
                DecisionSourceKind::ManaAbility,
                Some(0),
                "Sacrifice this creature: Add one mana of any color."
            )
        );
        assert_recoverable((&g).into());
        let black = d.pick_one(&Candidate::Color { color: Color::B }).unwrap();
        g.reply(&d, black);
        g.req();
        assert_eq!(
            g.state
                .rules
                .pending_triggers
                .iter()
                .filter(|t| t.source == Some(observer))
                .count(),
            1
        );
        assert!(matches!(
            held_turn_history(&g).as_slice(),
            [row, sacrificed] if matches!(&row.fact, HistoryFact::Moved { appearance, .. }
                if appearance.object == Some(cantor))
                && matches!(&sacrificed.fact, HistoryFact::Sacrificed { appearance }
                    if appearance.object == Some(cantor))
        ));
        assert_recoverable((&g).into());

        Driver::pay(&mut g, if complete { &[5, 6] } else { &[] });
        g.settle_and_recover();
        if complete {
            check(&g, "zone 0=G0");
            assert_eq!(g.state.rules.tokens.len(), 1);
        } else {
            assert_eq!(g.current(cantor).unwrap(), &before);
            assert_eq!(g.state.rules.players[0].mana, mana);
            assert_eq!(g.state.rules.history, history);
            assert!(g.state.rules.pending_triggers.is_empty());
            assert!(g.state.rules.tokens.is_empty());
        }
        assert_recoverable((&g).into());
    }
}

/// CR 734.1, 700.4: an animated Treasure (its token definition made a 1/1
/// artifact creature on this private board, standing in for an animation
/// effect) dies paying for a Murder that then fails. Reversed, no creature
/// died this turn, so Skirsdag High Priest is not offered; an opponent's
/// creature's death before the payment still counts. The edited token is not a reachable state,
/// so only the rules outcome is asserted here.
#[test]
fn reversed_mana_sacrifice_does_not_enable_morbid() {
    for earlier in [false, true] {
        mtg_witness::lower_tiers(PRIEST, Tiers::EXECUTES);
        let mut g = setup(
            &[RAPACIOUS_DRAGON, PRIEST],
            "any; profile=r4-cost-witness; 0H Rapacious Dragon; 0B Skirsdag High Priest; 0H Murder; \
             1B Grizzly Bears; 0H Lightning Bolt; 1B Grizzly Bears; 0B Mountain*6; empty",
        );
        let [priest, murder, theirs] = [1, 2, 3].map(|i| g.obj(i));
        exec(&mut g, "play 0 pay=6,7,8,9,10 prio; settle");
        if earlier {
            exec(&mut g, "play 4 t=5 pay=11 check");
        }
        let treasure = g
            .state
            .rules
            .objects
            .values()
            .find(|o| g.state.rules.tokens.contains_key(&o.id.card))
            .unwrap()
            .id;
        let animated = &mut std::sync::Arc::make_mut(&mut g.state.rules.tokens)
            .get_mut(&treasure.card)
            .unwrap()
            .definition
            .characteristics;
        animated.kind = CardKind::Creature;
        animated.additional_types = vec![CardKind::Artifact];
        animated.power = Some(1.into());
        animated.toughness = Some(1.into());
        // Controlled since the turn began, so it may pay its own {T}.
        g.state
            .rules
            .objects
            .get_mut(&treasure.card)
            .unwrap()
            .attack_ready = true;
        assert_eq!(may(&g, 0, priest, 0), earlier);
        failed_murder(&mut g, murder, theirs, treasure, |g| {
            assert!(turn_history(g, 0).any(|fact| matches!(fact, HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. } if appearance.characteristics.has_type(CardKind::Creature))));
            let undo = held_turn_history(g);
            assert_eq!(undo.len(), 2);
            assert!(matches!(undo[1].fact, HistoryFact::Sacrificed { .. }));
            assert!(matches!(&undo[0].fact,
                HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. }
                    if appearance.characteristics.has_type(CardKind::Creature)));
            assert_eq!(undo[0].player, PlayerId(0));
        });
        // The Treasure's death is undone; the Bears' death, recorded for
        // its controller, is independent and kept.
        assert!(!turn_history(&g, 0).any(|fact| matches!(fact, HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. } if appearance.characteristics.has_type(CardKind::Creature))));
        assert_eq!(turn_history(&g, 1).any(|fact| matches!(fact, HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. } if appearance.characteristics.has_type(CardKind::Creature))), earlier);
        assert_eq!(g.current(treasure).map(|o| o.zone), Ok(Zone::Battlefield));
        assert_eq!(may(&g, 0, priest, 0), earlier);
    }
}
