//! Read-only payment advice preview: plan execution, privacy, Blood Moon, and restricted mana.
//! CR 601.2g-h, 605.3.
use PayAnswer::{Finish, Spend};
use mtg_core::mana_advice::{
    ActivationAdvice, PaymentAdvice, payment_advice, payment_advice_with_limit,
};
use mtg_core::testkit::*;
use mtg_core::{PlannedMana, staged_payment};
use mtg_witness::{check, exec, record, setup};

const BIOMASS_MUTATION: &str = record!("2dbe8aaa-2e34-4552-8da7-cf8ecbbaa7b6");
const BLOOD_MOON: &str = record!("94fac5fe-97d5-4c12-a80c-8efff9d853ae");
const THELONITE_HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const AINOK_SURVIVALIST: &str = record!("7a5dae5f-29ab-4996-b236-c754de8769bc");
const LAPIS_ORB: &str = record!("c61ab8e1-ef23-465d-bcd3-f771434988b2");
const ANCIENT_ZIGGURAT: &str = record!("0baabe39-72ae-47bd-a095-cbf7eb8a6361");
const DRAGON_HATCHLING: &str = record!("3f48f6a7-906d-4287-8440-06bfabc93b89");
pub(super) const DRUDGE_SKELETONS: &str = record!("c180ed02-07f4-4538-9bea-8c249234a8e2");
pub(super) const GLORIOUS_ANTHEM: &str = record!("e3886fe8-9b76-4613-8891-4ec74657c087");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const MANA_LEAK: &str = record!("c61fe162-2202-4e56-9ba0-393547f9875f");
const VAULT_SKIRGE: &str = record!("64cf5d59-7bcd-4b0b-a160-c8468d4c0f60");
const RISHKAR: &str = record!("761021ce-4559-464e-aa03-85c2fe78e267");
const COURSER: &str = record!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e");

fn read(g: &mut Game, seat: u8) -> Observation {
    g.req();
    g.observe_seat(seat)
}

fn advice(g: &Game, view: &Observation) -> Option<PaymentAdvice> {
    payment_advice(&g.prepared.catalog, view)
}

pub(super) fn assert_no_advice(game: &Game, seat: PlayerId) {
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

fn source_index(d: &Decision<Viewer>, src: &ObjectHandle) -> Option<u32> {
    let Shape::Pay { step, .. } = &d.shape else {
        return None;
    };
    let PayStep::Produce { sources, .. } = step else {
        return None;
    };
    let i = d.index(&Candidate::Action {
        action: Action::ActivateMana {
            object: src.clone(),
        },
    })?;
    sources.iter().any(|s| s.candidate == i).then_some(i)
}

fn source_named(view: &Observation, name: &str) -> ObjectHandle {
    let d = view.decision.as_ref().unwrap();
    view.view
        .objects
        .iter()
        .find(|o| {
            o.names
                .as_ref()
                .is_some_and(|ns| ns.iter().any(|n| n == name))
                && source_index(d, &o.handle).is_some()
        })
        .unwrap_or_else(|| panic!("{name} must be offered"))
        .handle
        .clone()
}

fn current_quote<'a>(
    view: &'a Observation,
    stack: &StackHandle,
) -> Option<(&'a ManaCost, &'a ManaPool)> {
    let entry = view.view.stack.last()?;
    if entry.handle.as_ref() != Some(stack) || entry.cast_complete {
        return None;
    }
    let d = view.decision.as_ref()?;
    let Shape::Pay {
        cost, pool, step, ..
    } = &d.shape
    else {
        return None;
    };
    matches!(
        (&d.reason, step),
        (Reason::Mana { source: None }, PayStep::Produce { .. })
            | (Reason::SpendMana { source: None }, PayStep::Spend { .. })
    )
    .then_some((cost, pool))
}

/// Activates the named offered sources in order and reads the next view.
fn produce(g: &mut Game, mut view: Observation, names: &[&str]) -> Observation {
    for name in names {
        let src = source_named(&view, name);
        let source = source_index(view.decision.as_ref().unwrap(), &src).unwrap();
        let pay = PayAnswer::activate(source);
        answer(g, &view, Answer::Pay { pay });
        view = read(g, view.view.viewer.0);
    }
    view
}

/// The advised entry is still on the stack, with payment complete.
fn assert_complete(view: &Observation, stack: &StackHandle) {
    let entries = &view.view.stack;
    assert!(
        entries
            .iter()
            .any(|r| r.handle.as_ref() == Some(stack) && r.cast_complete)
    );
}

/// Read the next finish or spend answer, bound to its stack entry.
fn advised_answer(g: &Game, view: &Observation) -> (StackHandle, Answer) {
    let Some(PaymentAdvice::Answer { stack, answer }) = advice(g, view) else {
        panic!("expected payment answer")
    };
    (stack, answer)
}

/// Follow the complete plan on fresh offers, checking the quote and stale answers.
fn pay_by_advice(g: &mut Game, mut view: Observation) -> (ManaCost, Vec<ActivationAdvice>) {
    let Some(PaymentAdvice::Plan {
        stack,
        activations,
        taps,
    }) = advice(g, &view)
    else {
        panic!("expected plan")
    };
    assert!(taps.is_empty());
    let quote = current_quote(&view, &stack).unwrap().0.clone();
    let pay = Finish {
        undo_on_failure: true,
    };
    let undo = Answer::Pay { pay };
    for step in &activations {
        let d = view.decision.as_ref().unwrap();
        let old = d.id.clone();
        let pay = PayAnswer::Activate {
            source: source_index(d, &step.source).unwrap(),
            option: Some(step.option),
            output: step.output,
        };
        answer(g, &view, Answer::Pay { pay });
        // CR 107.4e, 605.3a: announce as planned, then pay the source's own cost.
        if !step.hybrid.is_empty() {
            let halves: Vec<_> = (step.hybrid.iter())
                .map(|half| format!("{:?}", half.color().unwrap()))
                .collect();
            exec(g, &format!("hyb {}; recover; finish", halves.join(",")));
        }
        view = read(g, 0);
        assert_eq!(current_quote(&view, &stack).map(|q| q.0), Some(&quote));
        assert!(matches!(
            g.player_session(PlayerId(0))
                .check_response(old, undo.clone(), Budget::unlimited()),
            QueryResult::Rejected(_)
        ));
    }
    for finish in [true, false] {
        let (bound, next) = advised_answer(g, &view);
        assert!(bound == stack && current_quote(&view, &stack).unwrap().0 == &quote);
        if finish {
            assert_eq!(next, undo);
        } else {
            assert!(matches!(
                next,
                Answer::Pay {
                    pay: Spend { .. } | PayAnswer::SpendRestricted { .. }
                }
            ));
        }
        answer(g, &view, next);
        view = read(g, 0);
    }
    assert_complete(&view, &stack);
    assert_eq!(advice(g, &view), None);
    (quote, activations)
}

/// CR 602.2b, 608.2d: an ability's mana cost and a resolving "unless pays" get advice on their entry.
#[test]
fn payment_advice_for_abilities_and_resolution_payments() {
    let top = |cards: &[&str], table: &str, steps: &str| {
        let table = format!("any; profile=r4-counter-regeneration; {table}");
        let mut g = setup(cards, &table);
        exec(&mut g, steps);
        let view = read(&mut g, 0);
        let top = view.view.stack.last().unwrap();
        let (PaymentAdvice::Plan { stack, .. } | PaymentAdvice::Answer { stack, .. }) =
            advice(&g, &view).expect("advice");
        assert_eq!(top.handle.as_ref(), Some(&stack));
        (top.ability.is_some(), top.cast_complete)
    };
    let skeletons = top(
        &[DRUDGE_SKELETONS],
        "0B Drudge Skeletons; 0B Swamp",
        "act 0",
    );
    let (leak, steps) = (
        "0H Think Twice; 1H Mana Leak; 0B Island*5; 1B Island*2",
        "cast 0; pay 2,3; pass; cast 1; t s0; pay 7,8; pass 4; req; opt y",
    );
    let leak = top(&[THINK_TWICE, MANA_LEAK], leak, steps);
    assert_eq!([skeletons, leak], [(true, false), (false, true)]);
}

/// CR 601.2g-h, 605.3: payment advice walks fresh offers (rejecting stale decision IDs) through
/// finish & spend, uses Blood Moon lands, allocates restricted mana, and stays blind to hidden state.
#[test]
fn payment_advice_plans_blood_moon_restricted_and_privacy() {
    let mut g = setup(
        &[BIOMASS_MUTATION],
        "any; empty; 0H Biomass Mutation; 0B Forest*2; 0B Island; 0B Gilded Lotus",
    );
    let prio = read(&mut g, 0);
    assert_eq!(advice(&g, &prio), None);
    exec(&mut g, "cast 0; x 4; hyb G,U");
    let view = read(&mut g, 0);
    let lotus = source_named(&view, "Gilded Lotus");
    assert_recoverable_pending(&g);
    let (quote, steps) = pay_by_advice(&mut g, view);
    assert!(quote.generic == 4.into() && quote.colored == [Color::G, Color::U]);
    assert!(
        steps.len() == 4
            && steps
                .iter()
                .any(|s| s.source == lotus && s.color.is_some() && s.option == 0)
    );
    exec(&mut g, "recover");

    // CR 601.2g–h, 605.3. Follow the plan through payment and resolve the spell.
    for (cards, board, cast, resolve) in [
        (
            &[
                record!("653f0452-5802-4639-86c2-1500c3964fcb"),
                record!("f7716dff-5de7-4b52-966e-72ee3adc8d9a"),
                record!("dcb7e046-f01b-497c-88e5-57794eb30ce5"),
                record!("6b75b94e-83b7-457e-ac41-7ca90b5a59aa"),
                record!("2de7367b-a5a4-43f4-8f8f-b931ea28150d"),
            ][..],
            "0H Cloud, Ex-SOLDIER; 0B Canopy Vista; 0B Battlefield Forge; 0B Forest; 0B Mountain; 0B Slayers' Stronghold; 2H Gleaming Overseer; 2B Island; 2B Swamp*2",
            "to_main 2; play 6 pay=7,8,9; chk tok 2=1; to_main 0; cast 0",
            "choice; t -; settle; chk zone 0=B",
        ),
        (
            &[
                record!("16e015b2-f8a3-4b1a-80be-58a8f5fb5e8c"),
                record!("2549bc57-9ffb-4053-9f10-f2a5f792b845"),
                record!("27b047e3-0d41-45e2-98e9-9391d7923a1e"),
                record!("31f15274-301b-47c5-ba19-0ced04520878"),
                record!("868f0a0a-ca9e-4baf-8295-6b228aa834e5"),
                record!("922a030c-857b-4c61-93df-b70ebb32abd3"),
            ][..],
            "0H Frantic Search; 0B Myriad Landscape; 0B Exotic Orchard; 0B Wayfarer's Bauble; 0B Swamp*2; 0B Tegwyll, Duke of Splendor; 1B Bronze Guardian; 2B Island; 0L Mountain*2",
            "cast 0",
            "choice; pick -; settle; chk zone 0=G0; chk gy 0=3",
        ),
        (
            &[
                record!("6734497c-16f0-4c4b-ba24-337333511fc6"),
                record!("b473e293-59e3-4e04-acf2-622604aeb25f"),
                record!("6ad8011d-3471-4369-9d68-b264cc027487"),
            ][..],
            "0C! Ezuri, Renegade Leader; 0B Path of Ancestry; 0H Sol Ring",
            "cast 2",
            "settle; chk zone 2=B",
        ),
        // CR 107.4e: only Twilight Mire's {B/G} filter, announced G, makes the {B}.
        (
            &[
                record!("db623754-e078-4030-ba07-818803c348a8"),
                record!("ad09b3c3-c8e7-481c-8c45-e7f234935117"),
            ][..],
            "0H Anguished Unmaking; 0B Plains; 0B Forest; 0B Twilight Mire; 1B Sol Ring",
            "cast 0; t 4",
            "settle; chk zone 4=E",
        ),
    ] {
        let mut g = setup(cards, &format!("any; {board}"));
        exec(&mut g, cast);
        let view = read(&mut g, 0);
        pay_by_advice(&mut g, view);
        exec(&mut g, resolve);
    }

    // CR 122.1, 613.1f: no payment moves a counter, so Rishkar's grant
    // holds. Courser is a mana short; Bears pays with the countered Bears.
    let mut g = setup(
        &[RISHKAR, COURSER],
        "any; 0H Rishkar, Peema Renegade; 0B Forest*4; 0B Grizzly Bears; 0H Grizzly Bears; 0H Centaur Courser",
    );
    exec(&mut g, "play 0 pay=1,2,3 prio; to_choice; t 5; settle");
    let hint = read(&mut g, 0).decision.unwrap().mana_hint;
    assert!(matches!(hint, Some(ManaHint::ShortCasts { candidates }) if candidates.len() == 1));
    exec(&mut g, "cast 6");
    let view = read(&mut g, 0);
    pay_by_advice(&mut g, view);
    exec(&mut g, "settle; chk zone 6=B");

    // CR 205.4, 305.7: tapping doesn't change basic status. Necropolis stays a Mountain.
    let mut g = setup(
        &[BIOMASS_MUTATION, BLOOD_MOON],
        "any; empty; 0H Biomass Mutation; 0B Crumbling Necropolis; 0B Forest; 0B Island; 1B Blood Moon",
    );
    exec(&mut g, "cast 0; x 1; hyb G,U");
    let view = read(&mut g, 0);
    let necropolis = source_named(&view, "Crumbling Necropolis");
    let (_, plan) = pay_by_advice(&mut g, view);
    let colors = plan.iter().map(|step| step.color);
    assert!(colors.eq([Color::U, Color::G, Color::R].map(Some)));
    assert_eq!(plan[2].source, necropolis);

    // Restricted mana: Lapis Orb + Mountain -> advice produces Finish then SpendRestricted.
    let mut g = setup(
        &[DRAGON_HATCHLING, LAPIS_ORB],
        "any; 0H Dragon Hatchling; 0B Lapis Orb of Dragonkind; 0B Mountain; libs Island*4",
    );
    exec(&mut g, "cast 0");
    let mut view = read(&mut g, 0);
    source_named(&view, "Lapis Orb of Dragonkind");
    assert!(matches!(
        advice(&g, &view),
        Some(PaymentAdvice::Plan { .. })
    ));
    view = produce(&mut g, view, &["Lapis Orb of Dragonkind", "Mountain"]);
    let (_, fin) = advised_answer(&g, &view);
    answer(&mut g, &view, fin);
    view = read(&mut g, 0);
    let (stack, spend) = advised_answer(&g, &view);
    assert!(
        matches!(&spend, Answer::Pay { pay: PayAnswer::SpendRestricted { restricted, .. } } if restricted.len() == 1)
    );
    answer(&mut g, &view, spend);
    view = read(&mut g, 0);
    assert_complete(&view, &stack);
    exec(&mut g, "recover");

    // Auto-pay over floating G (game-server `autopilot::pay`): the run's
    // Lapis U and Mountain R cover the cost, so it finishes then and spends
    // them, keeping G; the Lapis scry triggers (CR 106.6).
    let mut g = setup(
        &[DRAGON_HATCHLING, LAPIS_ORB],
        "any; 0H Dragon Hatchling; 0B Lapis Orb of Dragonkind; 0B Mountain; 0B Forest; libs Island*4",
    );
    exec(&mut g, "mana 3; cast 0");
    let pool = |view: &Observation| match &view.decision.as_ref().unwrap().shape {
        Shape::Pay { cost, pool, .. } => (cost.clone(), pool.clone()),
        _ => panic!("payment"),
    };
    let view = read(&mut g, 0);
    let (_, kept) = pool(&view);
    let view = produce(&mut g, view, &["Lapis Orb of Dragonkind", "Mountain"]);
    let (cost, now) = pool(&view);
    assert!(now.since(&kept).spend(&cost).is_some());
    let pay = Finish {
        undo_on_failure: true,
    };
    answer(&mut g, &view, Answer::Pay { pay });
    let view = read(&mut g, 0);
    let (cost, now) = pool(&view);
    let pay = now.spend_keeping(&cost, &kept).unwrap();
    answer(&mut g, &view, Answer::Pay { pay });
    g.req();
    check(&g, "mana 0=G:1");
    assert_eq!(super::mana_spent::triggers_from(&g, g.obj(1)), 1);

    // Staged Ancient Ziggurat mana pays a creature's pip but nothing of an
    // instant (CR 106.6), and a click on it commits only where it can pay.
    let staged = |spell: &str, output: u32, names: &[&str]| {
        let mut g = setup(
            &[ANCIENT_ZIGGURAT, THINK_TWICE],
            &format!("any; empty; 0H {spell}; 0B Ancient Ziggurat; 0B Forest"),
        );
        exec(&mut g, "cast 0");
        let view = read(&mut g, 0);
        let ziggurat = source_named(&view, "Ancient Ziggurat");
        let plan: Vec<_> = names
            .iter()
            .map(|name| PlannedMana {
                source: source_named(&view, name),
                option: 0,
                output: Some(output),
                hybrid: vec![],
            })
            .collect();
        let s = staged_payment(view.decision.as_ref().unwrap(), &plan, &[], &[]).unwrap();
        (
            s.paid.covered,
            s.paid.remaining.generic.to_usize().unwrap(),
            s.paid.remaining.colored,
            s.recommended.iter().any(|r| r.source == ziggurat),
        )
    };
    let both = &["Ancient Ziggurat", "Forest"];
    let first = &both[..1];
    for picked in [&both[..0], first] {
        assert_eq!(
            staged("Think Twice", 1, picked),
            (false, 1, vec![Color::U], false)
        );
    }
    assert_eq!(
        staged("Grizzly Bears", 4, &[]),
        (false, 1, vec![Color::G], true)
    );
    assert_eq!(staged("Grizzly Bears", 4, first), (false, 1, vec![], false));
    assert_eq!(staged("Grizzly Bears", 0, both), (true, 0, vec![], false));

    // Privacy: unseen hand card, library order, and morph identity yield identical view & plan.
    let obs = [(false, false, false), (true, false, false), (false, true, false), (false, false, true)].map(|(hand, ord, morph)| {
        let (a, b) = if ord { ("Forest", "Island") } else { ("Island", "Forest") };
        let mut g = setup(
            &[BIOMASS_MUTATION, THELONITE_HERMIT, AINOK_SURVIVALIST],
            &format!(
                "any; empty; 0H {}; 0H {}; 0B Forest*3; 1H Biomass Mutation; 1B Forest; 1B Island; 0L {a}; 0L {b}",
                if morph { "Ainok Survivalist" } else { "Thelonite Hermit" },
                if hand { "Sol Ring" } else { "Swamp" },
            ),
        );
        exec(&mut g, "cast_down 0; pay 2,3,4; settle_stack; pass; cast 5; x 0; hyb G,U");
        let view = read(&mut g, 1);
        let before = g.snapshot().unwrap();
        let Some(PaymentAdvice::Plan { stack, activations, taps }) = advice(&g, &view) else { panic!() };
        let rows: Vec<_> = activations.into_iter().map(|s| (s.source, s.option, s.output, s.color)).collect();
        assert!(payment_advice_with_limit(&g.prepared.catalog, &view, 40).is_none() && g.snapshot().unwrap() == before);
        (serde_json::to_vec(&view).unwrap(), serde_json::to_vec(&(stack, rows, taps)).unwrap())
    });
    assert!(obs[1..].iter().all(|o| o == &obs[0]));
}

/// CR 605.3a: advice pays generic from a Talisman's {C} option rather than
/// its damaging one, and funds a Signet's own {1} before activating it.
/// A Produce step is `equivalent` only when every payment is the same.
#[test]
fn payment_advice_prefers_harmless_options_and_funds_signets() {
    let plan = |table: &str, name: &str| {
        let mut g = setup(&[], &format!("any; empty; {table}"));
        exec(&mut g, "cast 0");
        let view = read(&mut g, 0);
        let Some(PaymentAdvice::Plan { activations, .. }) = advice(&g, &view) else {
            panic!("expected plan")
        };
        let named = source_named(&view, name);
        activations
            .iter()
            .map(|s| (s.source == named, s.option))
            .collect::<Vec<_>>()
    };
    let talisman = plan(
        "0H Grizzly Bears; 0B Forest; 0B Talisman of Creativity",
        "Talisman of Creativity",
    );
    assert_eq!(
        talisman.iter().filter(|r| r.0).collect::<Vec<_>>(),
        [&(true, 0)]
    );
    let signet = plan(
        "0H Colossal Dreadmaw; 0B Forest*5; 0B Izzet Signet",
        "Izzet Signet",
    );
    assert!(signet.len() == 6 && signet[0] == (false, 0) && signet.contains(&(true, 0)));
    // `equivalent`: every way to pay is the same, or the choice matters.
    let equivalent = |table: &str| {
        let mut g = setup(&[], &format!("any; empty; 0H Grizzly Bears; {table}"));
        exec(&mut g, "cast 0");
        let shape = read(&mut g, 0).decision.unwrap().shape;
        matches!(shape, Shape::Pay { step: PayStep::Produce { equivalent, .. }, .. } if equivalent)
    };
    assert_eq!(
        [
            "0B Forest*3",
            "0B Forest; 0B Island; 0B Plains",
            "0B Forest*2; 0B Llanowar Elves"
        ]
        .map(equivalent),
        [true, false, false]
    );
}

/// CR 601.2b, 119.4: cost outcomes grey only the totals the bound proves
/// short and name the lone life-free one; Back returns to them with X kept.
#[test]
fn cost_outcomes_short_only_and_back() {
    let hint = |g: &mut Game| read(g, 0).decision.unwrap().mana_hint;
    let mut g = setup(
        &[BIOMASS_MUTATION],
        "any; empty; 0H Biomass Mutation; 0B Forest; 0B Island; 0B Mountain",
    );
    exec(&mut g, "cast 0; x 1");
    let only = ManaHint::CostOutcomes {
        short: vec![0, 2],
        only: Some(1),
    };
    assert_eq!(hint(&mut g), Some(only));
    exec(&mut g, "hyb G,U");
    let d = g.req();
    assert!(d.back);
    g.reply(&d, Answer::Back);
    g.expect_decision(0, Reason::ManaCostChoices);
    assert_eq!(g.top().unwrap().x, Some(1.into()));
    exec(&mut g, "hyb G,U; pay 1,2,3; settle; chk zone 0=G0");

    let mut g = setup(&[VAULT_SKIRGE], "any; empty; 0H Vault Skirge; 0B Mountain");
    exec(&mut g, "cast 0");
    let life = ManaHint::CostOutcomes {
        short: vec![0],
        only: None,
    };
    assert_eq!(hint(&mut g), Some(life));
}
