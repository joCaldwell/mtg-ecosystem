//! Read-only payment advice preview, mana hints and manual staging.
//! Children: `plans` (advice planning and execution), `hints` (priority/X/ward mana hints), `manual` (hand-picked mana and delve staging).
use PayAnswer::Finish;
use mtg_core::ManaUse;
use mtg_core::mana_advice::{PaymentAdvice, payment_advice, surely_made};
use mtg_core::testkit::*;
use mtg_witness::record;

const BIOMASS_MUTATION: &str = record!("2dbe8aaa-2e34-4552-8da7-cf8ecbbaa7b6");
pub(super) const DRUDGE_SKELETONS: &str = record!("c180ed02-07f4-4538-9bea-8c249234a8e2");
pub(super) const GLORIOUS_ANTHEM: &str = record!("e3886fe8-9b76-4613-8891-4ec74657c087");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
/// A mana ability only a power of 4 allows, beside sizes that count Forests or
/// untapped permanents.
const COUNTED_SIZES: [&str; 6] = [
    record!("7973820b-fdaf-46ec-9e3e-d4c0e77b5067"),
    record!("32083c9f-04c6-4b6f-9e24-cc8f3cae3e3e"),
    record!("af4b67c5-53dc-4e4d-9ec4-fa51cc3cd49a"),
    record!("1d725121-e50c-42f0-9128-56802f07c89e"),
    record!("08c7db90-c0cf-4482-b7ee-bb033e5996d2"),
    record!("0595b074-8f25-469d-9e82-ed60c4a7a2cd"),
];
const MANA_LEAK: &str = record!("c61fe162-2202-4e56-9ba0-393547f9875f");

mod hints;
mod manual;
mod plans;

fn read(g: &mut Game, seat: u8) -> Observation {
    g.req();
    g.observe_seat(seat)
}

pub(super) fn advice(g: &Game, view: &Observation) -> Option<PaymentAdvice> {
    payment_advice(&g.prepared.catalog, view)
}

fn assert_no_advice(game: &Game, seat: PlayerId) {
    let view = game.observe_seat(seat.0);
    assert!(matches!(
        view.decision.as_ref().unwrap().shape,
        Shape::Pay { .. }
    ));
    assert_eq!(advice(game, &view), None);
}

fn answer(g: &mut Game, view: &Observation, ans: Answer) {
    let id = view.decision.as_ref().unwrap().id.clone();
    let QueryResult::Complete(QueryValue::Validated(rcpt)) = g
        .player_session(view.view.viewer)
        .check_response(id, ans, Budget::unlimited())
    else {
        panic!("public answer refused");
    };
    g.submit(rcpt).unwrap();
}

fn step(source: ObjectHandle, option: u32, output: Option<u32>) -> PlannedMana {
    PlannedMana {
        source,
        option,
        output,
        hybrid: vec![],
        pays: None,
        takes: vec![],
    }
}

fn staged(
    g: &Game,
    view: &Observation,
    plan: &[PlannedMana],
    advice: &[PlannedMana],
    taps: &[TapPick],
) -> mtg_core::StagedPayment {
    let made = surely_made(&g.prepared.catalog, view);
    let decision = view.decision.as_ref().unwrap();
    let staging = mtg_core::Staging::new(decision, plan, &[], None, &made).unwrap();
    staging.judge(advice, taps).unwrap()
}

/// The mana side of an automatic payment that follows `plan` and `taps`.
fn mana_run(
    g: &Game,
    view: &Observation,
    plan: &[PlannedMana],
    taps: &[TapPick],
) -> mtg_core::ManaRun {
    let made = surely_made(&g.prepared.catalog, view);
    let decision = view.decision.as_ref().unwrap();
    mtg_core::ManaRun::new(&mtg_core::Staging::new(decision, plan, taps, None, &made).unwrap())
}

fn source_index(d: &Decision<Viewer>, src: &ObjectHandle) -> Option<u32> {
    let Shape::Pay {
        step: PayStep::Produce { sources, .. },
        ..
    } = &d.shape
    else {
        return None;
    };
    let i = d.index(&Candidate::Action {
        action: Action::ActivateMana {
            object: src.clone(),
        },
    })?;
    sources.iter().any(|s| s.candidate == i).then_some(i)
}

/// CR 107.4e, 605.3a: activates one planned source, announces its hybrid
/// symbols as planned, names its colors, then pays its own mana cost as
/// automatic payments do. Whether a color was left to the seat comes last.
fn activate(
    g: &mut Game,
    view: &Observation,
    step: &PlannedMana,
    run: &mut mtg_core::ManaRun,
) -> (Observation, bool) {
    run.activated(&step.source);
    let d = view.decision.as_ref().unwrap();
    let mut next = Answer::Pay {
        pay: PayAnswer::Activate {
            source: source_index(d, &step.source).unwrap(),
            option: Some(step.option),
            output: step.output,
            takes: (step.takes.iter())
                .map(|object| {
                    let object = object.clone();
                    d.index(&Candidate::Object { object }).unwrap()
                })
                .collect(),
        },
    };
    let mut view = view.clone();
    let mut asked = false;
    loop {
        answer(g, &view, next);
        view = read(g, 0);
        let Some(d) = &view.decision else {
            return (view, asked);
        };
        if let Reason::ManaCostChoices = d.reason {
            let planned = mtg_contracts::HybridOutcome::of(step.hybrid.clone());
            let pick = d.candidates.iter().position(|c| {
                matches!(c, Candidate::CostOutcome { cost, life } if planned.announces(cost, life))
            });
            let picks = vec![vec![pick.expect("planned hybrid announcement") as u32]];
            next = Answer::Pick { picks };
            continue;
        }
        if let Reason::ManaColor { source, .. } = &d.reason {
            let named = run.name(source.as_ref(), d);
            asked |= named.is_none();
            next = named.unwrap_or_else(|| Answer::Pick {
                picks: vec![vec![0]],
            });
            continue;
        }
        let Shape::Pay { cost, pool, .. } = &d.shape else {
            return (view, asked);
        };
        let pay = match &d.reason {
            Reason::Mana { source: Some(_) } => Finish {
                undo_on_failure: true,
            },
            Reason::SpendMana {
                source: source @ Some(_),
            } => {
                run.reached(source.as_ref());
                run.spend(source.as_ref(), cost, pool).expect("source paid")
            }
            _ => return (view, asked),
        };
        next = Answer::Pay { pay };
    }
}

fn part(part: CostPart) -> Option<ManaUse> {
    Some(ManaUse::Part { part })
}

/// Pays by hand with `plan`, each source, option, output and what it was
/// picked for, and the picks of `reserve`: the first offer, what the preview
/// said and the pool's keys.
fn pay_by_hand(
    g: &mut Game,
    plan: &[(u32, u32, u32, Option<ManaUse>)],
    reserve: &[mtg_core::ReservePick],
) -> (Decision<Viewer>, mtg_core::PaymentProgress, Vec<String>) {
    let mut view = read(g, 0);
    let made = surely_made(&g.prepared.catalog, &view);
    let first = view.decision.clone().unwrap();
    let plan: Vec<_> = (plan.iter())
        .map(|(n, option, output, pays)| PlannedMana {
            source: g.handle_for(PlayerId(0), g.obj(*n)).unwrap(),
            option: *option,
            output: Some(*output),
            hybrid: vec![],
            pays: pays.clone(),
            takes: vec![],
        })
        .collect();
    let staging = mtg_core::Staging::new(&first, &plan, &[], Some(reserve), &made).unwrap();
    let paid = staging.judge(&[], &[]).unwrap().paid;
    assert!(paid.covered);
    let mut run = mtg_core::ManaRun::new(&staging);
    for step in &plan {
        run.reached(None);
        (view, _) = activate(g, &view, step, &mut run);
    }
    let undo_on_failure = true;
    let pay = Finish { undo_on_failure };
    answer(g, &view, Answer::Pay { pay });
    view = read(g, 0);
    let Shape::Pay { cost, pool, .. } = &view.decision.as_ref().unwrap().shape else {
        panic!("mana to spend")
    };
    run.reached(None);
    let pay = run.spend(None, cost, pool).unwrap();
    let kinds = pool.0.iter().map(|mana| mana.key.clone()).collect();
    answer(g, &view, Answer::Pay { pay });
    (first, paid, kinds)
}
