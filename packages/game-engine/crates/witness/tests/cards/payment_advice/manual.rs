//! Manual payment staging, restricted/spare mana picks and delve planning.

use super::{
    DRUDGE_SKELETONS, GLORIOUS_ANTHEM, THINK_TWICE, activate, advice, answer, part, pay_by_hand,
    read, source_index, staged, step,
};
use mtg_core::mana_advice::{PaymentAdvice, surely_made};
use mtg_core::testkit::*;
use mtg_core::{ManaUse, PickedMana};
use mtg_witness::{exec, record, setup};

/// CR 107.4h, 601.2h: which of the lands pays matters to Berg Strider, so the
/// offer isn't all one payment, and each land pays the part it was picked for.
#[test]
fn a_source_a_card_asks_about_is_picked_and_pays() {
    let cards = [
        record!("9bdd68e7-7787-4579-a128-09e78fdbf0e2"),
        record!("5b2460a5-6ae5-4cad-ba94-1a9e98e6e4c0"),
    ];
    let mut g = setup(
        &cards,
        "any; 0H Berg Strider; 0B Snow-Covered Island; 0B Island*5; 1B Grizzly Bears",
    );
    exec(&mut g, "cast 0");
    let (blue, any) = (CostPart::Color(Color::U), CostPart::Generic);
    let plan = [(1, any), (2, blue), (3, any), (4, any), (5, any)]
        .map(|(land, pays)| (land, 0, 0, part(pays)));
    let (first, _, kinds) = pay_by_hand(&mut g, &plan, &[]);
    assert!(matches!(
        first.shape,
        Shape::Pay {
            step: PayStep::Produce {
                equivalent: false,
                ..
            },
            ..
        }
    ));
    assert_eq!(kinds.len(), 2);
}

/// CR 601.2h, 603.2: floating mana that pays alone keeps an opponent's Void
/// Mirror from countering the spell, and a pick that doesn't is named.
#[test]
fn mana_that_another_permanent_reads_is_spent_or_named() {
    let cards = [
        record!("08aaafc7-5fc0-4c28-a361-2a22536ec080"),
        record!("6ad8011d-3471-4369-9d68-b264cc027487"),
        record!("05d24b0c-904a-46b6-b42a-96a4d91a0dd4"),
    ];
    let board = "any; 0H Sol Ring; 1B Void Mirror; 0B Wastes; 0B Mountain";
    let mut g = setup(&cards, board);
    exec(&mut g, "cast 0");
    let view = read(&mut g, 0);
    let wastes = step(g.handle_for(PlayerId(0), g.obj(2)).unwrap(), 0, Some(0));
    let left_out = staged(&g, &view, &[wastes], &[], &[]).left_out;
    let mirror = g.handle_for(PlayerId(0), g.obj(1)).unwrap();
    assert!(matches!(&left_out[..], [wish] if wish.by == mirror && wish.read.saves));

    let mut g = setup(&cards, board);
    exec(&mut g, "mana 2; mana 3; cast 0");
    for _ in 0..2 {
        let view = read(&mut g, 0);
        let Some(PaymentAdvice::Answer { answer: pay, .. }) = advice(&g, &view) else {
            panic!("floating mana pays")
        };
        answer(&mut g, &view, pay);
    }
    exec(&mut g, "settle_stack; chk zone 0=B");
}

/// CR 106.6, 601.2h: of two kinds of restricted mana, a part is paid by the
/// one the seat picked for it, though the other was made first.
#[test]
fn the_picked_restricted_mana_pays() {
    let cards = [
        record!("338f0ab6-f744-4e5a-a358-05e71b93758d"),
        record!(witness_only "acc9c16a-5e72-43bd-87e1-56a16aa892f5"),
        record!("0baabe39-72ae-47bd-a095-cbf7eb8a6361"),
    ];
    let lands = "0B Haven of the Spirit Dragon; 0B Ancient Ziggurat; 0B Forest";
    let mut g = setup(&cards, &format!("any; 0H Woodland Changeling; {lands}"));
    exec(&mut g, "cast 0");
    let green = CostPart::Color(Color::G);
    let plan = [
        (2, 0, 4, None),
        (3, 0, 0, part(CostPart::Generic)),
        (1, 1, 4, part(green)),
    ];
    let (first, paid, kinds) = pay_by_hand(&mut g, &plan, &[]);
    let source = g.handle_for(PlayerId(0), g.obj(2)).unwrap();
    let ziggurat = mtg_core::ManaFrom::Step {
        source: source.clone(),
    };
    assert!(matches!(&paid.left[..], [left] if left.from == ziggurat));
    // Each option says the key its mana then has in the pool.
    let Shape::Pay {
        step: PayStep::Produce { sources, .. },
        ..
    } = &first.shape
    else {
        panic!("sources to activate")
    };
    let offer = source_index(&first, &source);
    let offer = sources.iter().find(|s| Some(s.candidate) == offer).unwrap();
    assert!(kinds.contains(&offer.options[0].kinds[&Color::G]));
}

/// CR 605.3a: two reserve picks for one source's own cost, the player's and
/// the one Auto adds, pay it together, and the run goes on to the payment.
#[test]
fn two_picks_for_one_source_pay_together() {
    let coffers = record!("7358e164-5704-4e78-9b21-6a9bf2a968ce");
    let board = "any; 0H Drudge Skeletons; 0B Cabal Coffers; 0B Swamp*2";
    let mut g = setup(&[DRUDGE_SKELETONS, coffers], board);
    exec(&mut g, "cast 0; mana 2; mana 3");
    let view = read(&mut g, 0);
    let made = surely_made(&g.prepared.catalog, &view);
    let decision = view.decision.unwrap();
    let source = g.handle_for(PlayerId(0), g.obj(1)).unwrap();
    let plan = [step(source.clone(), 0, Some(0))];
    let mut picks = vec![mtg_core::ReservePick {
        mana: PickedMana::Pool { group: 0 },
        pays: ManaUse::Source {
            source: source.clone(),
        },
        amount: 1.into(),
    }];
    let staging = mtg_core::Staging::new(&decision, &plan, &[], Some(&picks), &made).unwrap();
    let judged = staging.judge(&[], &[]).unwrap();
    let more = judged.fill_reserve;
    assert_eq!(more, picks);
    // The mana set aside for the Coffers, which still waits, isn't left over.
    let left = &judged.paid.left[..];
    assert!(matches!(left, [left] if left.color == Some(Color::B) && left.amount == 1.into()));
    picks.extend(more);
    let staging = mtg_core::Staging::new(&decision, &plan, &[], Some(&picks), &made).unwrap();
    assert!(staging.judge(&[], &[]).unwrap().paid.covered);
    // The two Swamps' mana, then as much again from the Coffers.
    let Shape::Pay { cost, pool, .. } = &decision.shape else {
        panic!("mana to make")
    };
    let own = mtg_contracts::ManaCost::new(2, vec![]);
    let mut run = mtg_core::ManaRun::new(&staging);
    run.activated(&source);
    run.reached(Some(&source));
    assert!(run.spend(Some(&source), &own, pool).is_some());
    run.reached(None);
    assert!(run.covers(None, cost, pool, true));
}

/// CR 605.3a: by hand, each Signet's mana pays what it was picked for. What it
/// makes besides pays for another Signet only once that is picked too; until
/// then the Signet waits, and core says for what and what it still owes.
#[test]
fn a_signets_spare_mana_pays_for_another_only_when_picked() {
    let mut g = setup(
        &[
            record!("ab9f03b4-eb67-4709-904d-abf4d491f0ee"),
            record!("2fda4fe7-8b0c-489c-a000-6d358e614e34"),
            record!("7358e164-5704-4e78-9b21-6a9bf2a968ce"),
        ],
        "any; 0H Ash Zealot; 0B Island; 0B Izzet Signet*3; 0B Cabal Coffers; 0B Swamp",
    );
    exec(&mut g, "cast 0");
    let view = read(&mut g, 0);
    let made = surely_made(&g.prepared.catalog, &view);
    let of = |n| g.handle_for(PlayerId(0), g.obj(n)).unwrap();
    let to = |n| Some(ManaUse::Source { source: of(n) });
    let (island, first, second, third, coffers, swamp) = (1, 2, 3, 4, 5, 6);
    let red = || part(CostPart::Color(Color::R));
    let plan = [
        (second, 0, 0, red()),
        (first, 0, 0, to(second)),
        (island, 0, 0, to(first)),
        (third, 0, 0, red()),
    ];
    let pay = |plan: &[(u32, u32, u32, Option<ManaUse>)], picks: &[ReservePick]| {
        let steps: Vec<_> = (plan.iter())
            .map(|(n, option, output, pays)| PlannedMana {
                pays: pays.clone(),
                ..step(of(*n), *option, Some(*output))
            })
            .collect();
        let decision = view.decision.as_ref().unwrap();
        let staging = mtg_core::Staging::new(decision, &steps, &[], Some(picks), &made);
        staging.unwrap().judge(&[], &[]).unwrap()
    };
    let judge = |plan: &[_]| pay(plan, &[]);
    let waits = |judged: &mtg_core::StagedPayment| {
        let waiting = judged.paid.funding.clone().unwrap();
        let paid: Vec<_> = waiting.paid.into_iter().map(|paid| paid.from).collect();
        (waiting.source, waiting.cost, paid)
    };
    let one = || mtg_contracts::ManaCost::new(1, vec![]);
    assert_eq!(waits(&judge(&plan[..2])), (of(first), one(), vec![]));
    let from = vec![mtg_core::ManaFrom::Step { source: of(swamp) }];
    let half = [(coffers, 0, 0, None), (swamp, 0, 0, to(coffers))];
    assert_eq!(waits(&judge(&half)), (of(coffers), one(), from));

    let judged = judge(&plan);
    assert_eq!(waits(&judged), (of(third), one(), vec![]));
    let spare = |use_: &mtg_core::ManaUses| match &use_.mana {
        mtg_core::UsableMana::Spare { source, .. } if use_.funds => Some(source.clone()),
        _ => None,
    };
    let offered: Vec<_> = judged.uses.iter().filter_map(spare).collect();
    assert_eq!(offered, [of(first), of(second)]);
    // Auto lays the same as a pick.
    assert!(judged.projected.unwrap().covered);
    let [pick] = &judged.fill_reserve[..] else {
        panic!("one spare mana")
    };
    assert!(
        matches!(&pick.mana, PickedMana::Spare { .. }) && Some(&pick.pays) == to(third).as_ref()
    );
    // A source picked after spare mana pays what that leaves.
    let after = [
        (first, 0, 0, red()),
        (island, 0, 0, to(first)),
        (coffers, 0, 0, None),
        (third, 0, 0, to(coffers)),
    ];
    let to_coffers = ReservePick {
        mana: PickedMana::Spare {
            source: of(first),
            color: Color::U,
        },
        pays: to(coffers).unwrap(),
        amount: 1.into(),
    };
    let judged = pay(&after, std::slice::from_ref(&to_coffers));
    assert_eq!(waits(&judged), (of(third), one(), vec![]));
    // It stays picked when what its source paid for is taken back.
    let [_, island, coffers, _] = after;
    let judged = pay(&[(first, 0, 0, None), island, coffers], &[to_coffers]);
    assert_eq!(waits(&judged).1, one());
    let picks = [pick.clone()];
    // Each Signet once its cost can be paid at once.
    let plan = [2, 1, 0, 3].map(|at| plan[at].clone());
    pay_by_hand(&mut g, &plan, &picks);
    exec(&mut g, "settle; chk zone 0=B; chk tap 6=n");
}

/// CR 702.66a: with cards to delve, a plan exiles none where the lands pay,
/// else the fewest, those of no use in a graveyard first. A card the seat has
/// picked pays like a tapped creature.
#[test]
fn delve_is_planned_after_mana_and_picked_like_a_tap() {
    let plan = |lands: u32, steps: &str| {
        let mut g = setup(
            &[record!("5b6bdf5a-2742-4851-92cd-a857a3852836"), THINK_TWICE],
            &format!(
                "any; 0H Treasure Cruise; 0G Think Twice; 0G Forest*6; 0B Island*{lands}; libs Forest*6"
            ),
        );
        exec(&mut g, &format!("cast 0{steps}"));
        let view = read(&mut g, 0);
        let Some(PaymentAdvice::Plan {
            activations, taps, ..
        }) = advice(&g, &view)
        else {
            return None;
        };
        let decision = view.decision.as_ref().unwrap();
        let bait = Candidate::Object {
            object: g.handle_for(PlayerId(0), g.obj(1)).unwrap(),
        };
        let bait = taps
            .iter()
            .any(|tap| decision.candidates[tap.candidate as usize] == bait);
        Some((activations.len(), taps.len(), bait))
    };
    assert_eq!(plan(8, ""), Some((8, 0, false)));
    assert_eq!(plan(2, ""), Some((2, 6, false)));
    assert_eq!(plan(1, ""), Some((1, 7, true)));
    assert_eq!(plan(8, "; reserve 1"), Some((7, 1, true)));
    assert_eq!(plan(8, "; mana 8"), Some((7, 0, false)));
}
/// CR 118.3, 601.2h, 605.3a: what a mana ability's cost takes is picked with
/// the payment, each object once, though one tapped before may still leave.
#[test]
fn picks_for_a_mana_cost_travel_with_the_payment() {
    let cards = [
        record!("8d02b297-97c4-4379-9862-0a462400f66f"),
        record!("bdeb440d-a714-40e8-9038-f651e6ae45fb"),
        record!("a97e760a-99c8-47ea-a875-451aca913ee7"),
        GLORIOUS_ANTHEM,
    ];
    let green = Some(4);
    let effort = "cast 0; mode 0,1; t 4 | 5; req";
    let elves = "0H Grizzly Bears; 0B Phyrexian Altar; 0B Llanowar Elves*2";
    let drum = "0H Grizzly Bears; 0B Phyrexian Altar; 0B Springleaf Drum; 0B Llanowar Elves";
    for (board, cast, steps, legal) in [
        (elves, "cast 0; req", &[(1, 2), (1, 3)][..], true),
        (elves, "cast 0; req", &[(1, 2), (1, 2)], false),
        (drum, "cast 0; req", &[(2, 3), (1, 3)], true),
        (drum, "cast 0; req", &[(1, 3), (2, 3)], false),
        // CR 702.120a: escalate still has to tap one of them, whichever way
        // the other is used up.
        (
            "0H Collective Effort; 0B Phyrexian Altar; 0B Llanowar Elves*2; 1B Colossal Dreadmaw; 1B Glorious Anthem",
            effort,
            &[(2, 2), (1, 3)],
            false,
        ),
        (
            "0H Collective Effort; 0B Phyrexian Altar; 0B Llanowar Elves*2; 1B Colossal Dreadmaw; 1B Glorious Anthem",
            effort,
            &[(1, 2), (1, 3)],
            false,
        ),
    ] {
        let mut g = setup(&cards, &format!("any; {board}"));
        exec(&mut g, cast);
        let mut view = read(&mut g, 0);
        let of = |g: &Game, n| g.handle_for(PlayerId(0), g.obj(n)).unwrap();
        let plan: Vec<_> = (steps.iter())
            .map(|(source, taken)| PlannedMana {
                // A source that takes itself just taps.
                takes: (source != taken)
                    .then(|| of(&g, *taken))
                    .into_iter()
                    .collect(),
                ..step(of(&g, *source), 0, green)
            })
            .collect();
        let made = surely_made(&g.prepared.catalog, &view);
        let first = view.decision.clone().unwrap();
        let staging = mtg_core::Staging::new(&first, &plan, &[], None, &made);
        assert_eq!(staging.is_some(), legal, "{board} {steps:?}");
        let Some(staging) = staging else { continue };
        assert!(staging.judge(&[], &[]).unwrap().paid.covered);
        let mut run = mtg_core::ManaRun::new(&staging);
        for step in &plan {
            run.reached(None);
            (view, _) = activate(&mut g, &view, step, &mut run);
            let reason = &view.decision.as_ref().unwrap().reason;
            assert!(
                matches!(reason, Reason::Mana { source: None }),
                "{reason:?}"
            );
        }
        assert_recoverable((&g).into());
        exec(&mut g, &format!("pay; chk zone {}=G0", steps[1].1));
    }
    // The tapped Elves pay nothing more, so the Altar may still take them.
    let mut g = setup(
        &cards,
        "any; 0H Collective Effort; 0B Phyrexian Altar; 0B Springleaf Drum; 0B Llanowar Elves*2; 1B Colossal Dreadmaw; 1B Glorious Anthem",
    );
    exec(&mut g, "cast 0; mode 0,1; t 5 | 6; req");
    let view = read(&mut g, 0);
    let of = |n| g.handle_for(PlayerId(0), g.obj(n)).unwrap();
    let made = surely_made(&g.prepared.catalog, &view);
    let first = view.decision.clone().unwrap();
    let offered = |plan: &[PlannedMana], n| {
        let staging = mtg_core::Staging::new(&first, plan, &[], None, &made).unwrap();
        let uses = staging.judge(&[], &[]).unwrap().uses;
        (uses.iter()).any(|uses| matches!(&uses.mana, mtg_core::UsableMana::Step { source, .. } if *source == of(n)))
    };
    let drum = PlannedMana {
        takes: vec![of(3)],
        ..step(of(2), 0, green)
    };
    assert!(offered(&[drum], 1));
    // Nor may the Drum tap the last one that escalate can.
    assert!(offered(&[], 2));
    assert!(!offered(&[step(of(3), 0, Some(0))], 2));
}

/// A source that is used up picks its own color where nothing reads it, and
/// asks for one where the spell counts the colors spent. One that also makes
/// mana for free never costs its player anything unasked.
#[test]
fn a_costly_source_says_whether_its_color_matters() {
    let cards = [
        record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
        record!("58a2d15f-1b4b-4303-b524-8cc0d1b3e7d2"),
        record!("40b36bc6-c185-4bda-99e7-0118953c2c97"),
        record!("8d02b297-97c4-4379-9862-0a462400f66f"),
    ];
    let green = CostPart::Color(Color::G);
    for (spell, source, part, matters) in [
        ("Grizzly Bears", "Lotus Petal", CostPart::Generic, false),
        ("Painful Truths", "Lotus Petal", CostPart::Generic, true),
        ("Grizzly Bears", "Phyrexian Altar", CostPart::Generic, false),
        ("Grizzly Bears", "Yavimaya Coast", green, true),
    ] {
        let mut g = setup(
            &cards,
            &format!("any; 0H {spell}; 0B {source}; 0B Swamp; 0B Forest*2; 0B Grizzly Bears"),
        );
        exec(&mut g, "cast 0; req");
        let view = read(&mut g, 0);
        let source = g.handle_for(PlayerId(0), g.obj(1)).unwrap();
        let uses = staged(&g, &view, &[], &[], &[]).uses;
        let part = |parts: &[CostPart]| parts.contains(&part);
        let of: Vec<_> = (uses.iter())
            .filter(|uses| matches!(&uses.mana, mtg_core::UsableMana::Step { source: from, .. } if *from == source))
            .collect();
        assert!(of.iter().any(|uses| part(&uses.pays)), "{spell}");
        assert_eq!(!of.iter().any(|uses| part(&uses.click)), matters, "{spell}");
    }
}
