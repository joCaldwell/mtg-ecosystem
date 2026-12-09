//! Changeling and "is every creature type" from exact current-cut source.
//! Pinned CR 205.3d, 205.3m, 604.3, 613.1d, 613.3, 702.73a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::record;

const MUSCLE_SLIVER: &str = record!("06e0459f-d691-4470-884a-27c09b6612d2");
const RUNED_STALACTITE: &str = record!("1c169307-71f5-4679-8b5a-d60c1109b9db");
const WOODLAND_CHANGELING: &str = record!("338f0ab6-f744-4e5a-a358-05e71b93758d");
const DARU_WARCHIEF: &str = record!("3fce53fb-6914-4f43-b46b-18ca32ab21b2");
const ELVISH_VANGUARD: &str = record!("4163aa30-7e3d-424f-b003-f4a300f0071e");
const IRREGULAR_COHORT: &str = record!("c0636d16-671c-4e80-af8c-67d80d2cd979");

fn game(cards: &[&str], setup: impl FnOnce(Board) -> Board) -> Game {
    setup(Board::from_catalog(
        mtg_witness::catalog(cards),
        "changeling-witness",
    ))
    .libraries("Island", 4)
    .game(TraceMode::Detailed)
}

/// Pass priority, accept optional effects and order triggers as offered
/// until the stack and pending triggers are empty.
fn settle(g: &mut Game) {
    g.resolve_with(|_, d| match d.reason {
        Reason::OptionalEffect => d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
        Reason::OrderTriggers => Answer::Order {
            order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
        },
        _ => panic!("unexpected decision {d:?}"),
    });
    assert_restorable(g);
}

/// CR 205.3m, 613.4c: a changeling is a Sliver and a Soldier, so both lords'
/// tribal statics apply; a non-changeling creature gets neither.
#[test]
fn changeling_counts_for_tribal_statics() {
    let g = game(&[MUSCLE_SLIVER, DARU_WARCHIEF, WOODLAND_CHANGELING], |b| {
        b.battlefield(0, "Muscle Sliver")
            .battlefield(0, "Daru Warchief")
            .battlefield(0, "Woodland Changeling")
            .battlefield(0, "Grizzly Bears")
    });
    // Woodland Changeling 2/2: +1/+1 (Sliver) and +1/+2 (Soldier).
    assert_eq!(g.pt(g.obj(2)), (Quantity::from(4), Quantity::from(5)));
    assert_eq!(g.pt(g.obj(3)), (Quantity::from(2), Quantity::from(2)));
    assert_restorable(&g);
}

/// CR 603.2, 111.1: Elvish Vanguard sees the changeling creature and the
/// changeling Shapeshifter token it creates each enter as another Elf.
#[test]
fn changeling_and_changeling_token_trigger_creature_type_entries() {
    let mut g = game(&[ELVISH_VANGUARD, IRREGULAR_COHORT], |b| {
        b.battlefield(0, "Elvish Vanguard")
            .hand(0, "Irregular Cohort")
            .battlefield_n(0, "Plains", 4)
    });
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3, 4, 5]);
    settle(&mut g);
    assert_eq!(g.state.rules.tokens.len(), 1);
    let token = g
        .state
        .rules
        .objects
        .values()
        .find(|o| g.state.rules.tokens.contains_key(&o.id.card))
        .unwrap()
        .id;
    assert!(g.characteristics(token).unwrap().has_subtype("Elf"));
    // Elvish Vanguard 1/1 with two +1/+1 counters.
    assert_eq!(g.pt(g.obj(0)), (Quantity::from(3), Quantity::from(3)));
    assert_recoverable((&g).into());
}

/// CR 613.1d, 613.7e: an equipped creature becomes every creature type, so
/// Muscle Sliver pumps it; unequipped it is only a Bear.
#[test]
fn equipment_makes_the_equipped_creature_every_creature_type() {
    let mut g = game(&[RUNED_STALACTITE, MUSCLE_SLIVER], |b| {
        b.battlefield(0, "Runed Stalactite")
            .battlefield(0, "Muscle Sliver")
            .battlefield(0, "Grizzly Bears")
            .battlefield_n(0, "Forest", 2)
    });
    let bears = g.obj(2);
    assert!(!g.characteristics(bears).unwrap().has_subtype("Sliver"));
    assert_eq!(g.pt(g.obj(2)), (Quantity::from(2), Quantity::from(2)));
    let gear = g.obj(0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: gear,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let r = g.req();
    g.reply(&r, r.targets(vec![bears]));
    g.finish_pay().resolve();
    assert_restorable(&g);
    let c = g.characteristics(bears).unwrap();
    assert!(c.all_creature_types && c.has_subtype("Sliver") && c.has_subtype("Bear"));
    // 2/2 +1/+1 (Stalactite) +1/+1 (Sliver).
    assert_eq!(g.pt(g.obj(2)), (Quantity::from(4), Quantity::from(4)));
    assert_recoverable((&g).into());
}
