//! Printed triggered keywords lowered to their defining triggers, from exact
//! current-cut source on private boards: CR 702.108 (prowess), 702.45
//! (bushido), 702.135 (afterlife) and 702.46 (soulshift).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::Atom;

const THOR_ODINSON: &str = record!("ec9b74d0-e4fe-4764-b628-992a62f2a1cf");
const JADE_AVENGER: &str = record!("177248b7-f3fd-42f8-b325-2625a2bb28ff");
const MINISTRANT_OF_OBLIGATION: &str = record!("0cee5539-d10b-4de2-aee8-e02f0e24ac26");

fn power_toughness(g: &Game, object: ObjectId) -> (Option<Quantity>, Option<Quantity>) {
    let c = g.characteristics(object).unwrap();
    (c.power, c.toughness)
}

fn pt(power: i64, toughness: i64) -> (Option<Quantity>, Option<Quantity>) {
    (Some(power.into()), Some(toughness.into()))
}

/// Cast Lightning Bolt (`bolt`) at the opponent, paying with `mountain`.
fn bolt_opponent(g: &mut Game, bolt: u32, mountain: u32) {
    Driver::cast(g, CardId(bolt));
    let d = g.req();
    let answer = d
        .pick_one(&Candidate::Player {
            player: PlayerId(1),
        })
        .unwrap();
    g.reply(&d, answer);
    Driver::pay(g, &[mountain]);
}

/// Thor Odinson prints "prowess, prowess": each instance triggers
/// separately on a noncreature spell (CR 702.108b), so Lightning Bolt puts
/// two triggers on the stack and Thor gets +2/+2. Casting a creature spell
/// triggers neither.
#[test]
fn prowess_instances_trigger_separately_on_noncreature_spells_only() {
    let mut g = mtg_witness::board_executes(&[THOR_ODINSON])
        .battlefield(0, "Thor Odinson")
        .hand(0, "Lightning Bolt")
        .hand(0, "Grizzly Bears")
        .battlefield(0, "Mountain")
        .battlefield(0, "Forest")
        .battlefield(0, "Forest")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let thor = g.obj(0);
    let definition = g.definition(CardId(0)).unwrap();
    assert_eq!(definition.triggered.len(), 2);
    assert!(definition.triggered.iter().all(|t| matches!(
        t.condition.pattern(),
        EventPattern::Cast { spell, .. } if spell.0 == [Atom::NotType { kind: CardKind::Creature }]
    )));
    bolt_opponent(&mut g, 1, 3);
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 3);
    assert!(
        g.state.rules.stack[1..]
            .iter()
            .all(|s| s.source == Some(thor) && matches!(s.kind, StackKind::Triggered { .. }))
    );
    assert_restorable(&g);
    settle(&mut g);
    assert_eq!(power_toughness(&g, thor), pt(6, 6));
    g.play_spell(2).pay(&[4, 5]).to_priority();
    let d = g.req();
    assert_eq!(d.reason, Reason::Priority);
    assert_eq!(
        g.state.rules.stack.len(),
        1,
        "a creature spell triggers no prowess"
    );
    settle(&mut g);
    assert_eq!(power_toughness(&g, thor), pt(6, 6));
    assert_recoverable((&g).into());
}

/// Jade Avenger ("Bushido 2") attacks. Blocked by Grizzly Bears, it becomes
/// blocked and gets +2/+2 before damage, killing the Bears and surviving;
/// unblocked, nothing triggers (CR 702.45a, 509.3c).
#[test]
fn bushido_pumps_when_the_creature_becomes_blocked() {
    for blocked in [true, false] {
        let mut g = mtg_witness::board_executes(&[JADE_AVENGER])
            .step(TurnStep::BeginningCombat)
            .battlefield(0, "Jade Avenger")
            .battlefield(1, "Grizzly Bears")
            .libraries("Island", 6)
            .game(TraceMode::Detailed);
        let (avenger, bears) = (g.obj(0), g.obj(1));
        for _ in 0..64 {
            let d = g.req();
            if g.state.rules.turn.step == TurnStep::DeclareBlockers
                && d.reason == Reason::Priority
                && g.state.rules.stack.is_empty()
            {
                break;
            }
            let answer = match &d.reason {
                Reason::Priority => default_answer(&d),
                Reason::Attackers => d.attack(vec![(avenger, PlayerId(1))]),
                Reason::Blockers => d.block(if blocked {
                    vec![(bears, avenger)]
                } else {
                    vec![]
                }),
                other => panic!("unexpected decision {other:?}"),
            };
            g.reply(&d, answer);
        }
        assert_eq!(g.state.rules.turn.step, TurnStep::DeclareBlockers);
        let expected = if blocked { pt(4, 4) } else { pt(2, 2) };
        assert_eq!(power_toughness(&g, avenger), expected);
        assert_restorable(&g);
        drive(&mut g, &[], |g| {
            g.state.rules.turn.step == TurnStep::EndCombat
        });
        assert_eq!(g.current(avenger).unwrap().zone, Zone::Battlefield);
        assert_eq!(g.current(bears).is_err(), blocked);
        assert_recoverable((&g).into());
    }
}

/// Ministrant of Obligation ("Afterlife 2") dies to Lightning Bolt; its
/// controller creates two 1/1 white and black Spirit tokens with flying
/// (CR 702.135a).
#[test]
fn afterlife_creates_flying_spirits_when_the_permanent_dies() {
    let mut g = mtg_witness::board_executes(&[MINISTRANT_OF_OBLIGATION])
        .battlefield(0, "Ministrant of Obligation")
        .hand(1, "Lightning Bolt")
        .battlefield(1, "Mountain")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let ministrant = g.obj(0);
    Driver::pass(&mut g);
    g.play_spell(1)
        .target_obj(ministrant)
        .pay(&[2])
        .to_priority();
    settle(&mut g);
    assert!(g.current(ministrant).is_err());
    let spirits: Vec<_> = g
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card))
        .cloned()
        .collect();
    assert_eq!(spirits.len(), 2);
    for spirit in &spirits {
        assert_eq!(spirit.controller, PlayerId(0));
        let c = g.characteristics(spirit.id).unwrap();
        assert_eq!((c.power, c.toughness), pt(1, 1));
        assert_eq!(c.colors, vec![Color::W, Color::B]);
        assert_eq!(c.subtypes, vec!["Spirit".to_string()]);
        let keywords = &g.copiable_definition(spirit.id).unwrap().keywords;
        assert_eq!(keywords, &vec![KeywordAbility::Flying]);
    }
    assert_recoverable((&g).into());
}
