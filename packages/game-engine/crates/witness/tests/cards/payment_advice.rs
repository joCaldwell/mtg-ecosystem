//! Read-only payment advice preview: plan execution and ability/resolution payments.
//! CR 601.2g-h, 602.2b, 605.3, 608.2d.
use PayAnswer::{Finish, Spend};
use mtg_core::mana_advice::{PaymentAdvice, advice_around, payment_advice, surely_made};
use mtg_core::testkit::*;
use mtg_core::{ManaUse, PickedMana};
use mtg_witness::{exec, record, setup};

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

/// CR 601.2g-h, 602.2b, 605.3, 608.2d: payment advice plans and executes spell, ability, and unless-pays costs.
#[test]
fn payment_advice_plans_spells_abilities_and_resolving_costs() {
    let mut g = setup(
        &[BIOMASS_MUTATION],
        "any; empty; 0H Biomass Mutation; 0B Forest*2; 0B Island; 0B Gilded Lotus",
    );
    let o = read(&mut g, 0);
    assert_eq!(advice(&g, &o), None);
    exec(&mut g, "cast 0; x 4; hyb G,U");
    let mut view = read(&mut g, 0);
    let Some(PaymentAdvice::Plan {
        anchor: PaymentAnchor::Stack { stack },
        activations,
        taps,
        ..
    }) = advice(&g, &view)
    else {
        panic!("expected plan")
    };
    assert!(taps.is_empty() && activations.len() == 4);
    let plan: Vec<_> = activations.into_iter().map(Into::into).collect();
    let mut run = mana_run(&g, &view, &plan, &taps);
    for step in &plan {
        (view, _) = activate(&mut g, &view, step, &mut run);
    }
    for expect_finish in [true, false] {
        let Some(PaymentAdvice::Answer {
            anchor: PaymentAnchor::Stack { stack: bound },
            answer: next,
        }) = advice(&g, &view)
        else {
            panic!("expected answer")
        };
        assert_eq!(bound, stack);
        if expect_finish {
            assert_eq!(
                next,
                Answer::Pay {
                    pay: Finish {
                        undo_on_failure: true,
                    }
                }
            );
        } else {
            assert!(matches!(next, Answer::Pay { pay: Spend { .. } }));
        }
        answer(&mut g, &view, next);
        view = read(&mut g, 0);
    }
    assert!(
        view.view
            .stack
            .iter()
            .any(|r| r.handle.as_ref() == Some(&stack) && r.cast_complete)
    );

    let top = |cards: &[&str], table: &str, steps: &str| {
        let mut g = setup(
            cards,
            &format!("any; profile=r4-counter-regeneration; {table}"),
        );
        exec(&mut g, steps);
        let view = read(&mut g, 0);
        let top = view.view.stack.last().unwrap();
        let (PaymentAdvice::Plan {
            anchor: PaymentAnchor::Stack { stack },
            ..
        }
        | PaymentAdvice::Answer {
            anchor: PaymentAnchor::Stack { stack },
            ..
        }) = advice(&g, &view).expect("advice")
        else {
            panic!("expected a stack anchor")
        };
        assert_eq!(top.handle.as_ref(), Some(&stack));
        (top.ability.is_some(), top.cast_complete)
    };
    assert_eq!(
        [
            top(
                &[DRUDGE_SKELETONS],
                "0B Drudge Skeletons; 0B Swamp",
                "act 0"
            ),
            top(
                &[THINK_TWICE, MANA_LEAK],
                "0H Think Twice; 1H Mana Leak; 0B Island*5; 1B Island*2",
                "cast 0; pay 2,3; pass; cast 1; t s0; pay 7,8; pass 4; req; opt y",
            ),
        ],
        [(true, false), (false, true)]
    );
}

/// CR 701.36a, 707.2, 709.5: a populated Soldier or a Room with one
/// unlocked door leaves the next spell's mana plan available. CR 116.2b,
/// 709.5e: a payable unlock, a special action, gets its own plan.
/// CR 302.6: a haste grant changes no land. CR 605.3a: a Signet is paid with
/// mana the cost's coloured symbols don't need, whichever colour the fixed
/// rule spends first. CR 601.2h: a plan leaves the other costs payable and
/// the seat's to choose.
/// CR 118.3, 122.1: a land's counter is spent only when nothing else pays.
/// CR 106.12a-b, 702.140e: extra mana is counted only when it is sure, and an
/// opponent's doubler or a merged creature stops no plan. Creatures are
/// tapped only when nothing else pays, those without mana of their own last.
#[test]
fn payment_advice_pays_what_it_names() {
    let signet = record!("2fda4fe7-8b0c-489c-a000-6d358e614e34");
    let vivid = &[record!("20b32052-f66f-4eb8-b56e-00d531907f19")][..];
    let flare = record!("97159138-c34b-416e-b079-5c952383a243");
    let heron = record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3");
    let rite = record!("043f869d-b11c-4c0d-9591-2bf0df7bde55");
    let confluence = record!("d0ee5bdc-2b69-4b73-9a20-ffcc18783b29");
    let doubled = [
        record!("33de01e9-ce5a-42d4-afcb-343cd54a6d80"),
        record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
        record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
        record!("3d960d33-623a-4415-ae00-f8cffbc15f5a"),
    ];
    let manabarbs = record!("0f1afedd-c60f-454f-b84a-c8117aec0128");
    let brass = record!("f25351e3-539b-4bbc-b92d-6480acf4d722");
    let hub = record!("61c89b11-65c9-4fda-bbcd-d84de25df801");
    let tomb = [
        confluence,
        record!("23467047-6dba-4498-b783-1ebc4f74b8c2"),
        record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
    ];
    let vernal = record!("bf30b8ae-0125-4a00-bae8-ac1aa7703a08");
    let reads_power = [
        record!("1d725121-e50c-42f0-9128-56802f07c89e"),
        record!("75564721-e4e9-463a-b49e-f0c7cd6f53a7"),
    ];
    let chosen_tap = [
        rite,
        record!("4a2fea39-99d6-4766-9f2c-0a63925349cb"),
        record!("6ad8011d-3471-4369-9d68-b264cc027487"),
        record!("a97e760a-99c8-47ea-a875-451aca913ee7"),
        record!("24472823-d33c-4d96-add1-233116f6f4f7"),
        record!("90b540ab-b05a-4d29-b896-7ff5da0b101d"),
        record!("338f0ab6-f744-4e5a-a358-05e71b93758d"),
    ];
    let ring = [
        record!("ca4d3d27-ea3a-44ac-96e9-b52b563129f8"),
        record!("a32b8502-7427-48a5-a880-14516ff2fe77"),
        record!("91d01119-9b3e-4629-8cf0-bbca2c19a7cc"),
        record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
        record!("6ad8011d-3471-4369-9d68-b264cc027487"),
        record!("a972630e-651e-439d-9412-5be50da9b934"),
        record!("a5ec7ccd-d1fe-4ca6-b019-d4616c233771"),
        record!("2fda4fe7-8b0c-489c-a000-6d358e614e34"),
        THINK_TWICE,
    ];
    let shocks = [
        record!("22c044ad-77d7-4c93-953d-e2daa9686ff7"),
        record!("20283c4a-f1f0-42f0-bc08-6da87474426b"),
        record!("f1750962-a87c-49f6-b731-02ae971ac6ea"),
        record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
    ];
    let thief = "cast 0; mana 3.0=1; mana 4.0=1; mana 5.0=1; mana 6.0=1; finish; choice; t 10; settle; act 2; \
        t 0; mana 7.0=0; mana 8.0=0; mana 9.0=0; finish; settle; chk ctrl 10=0; to_turn 0; to_main 0; cast 1";
    let asked = [
        record!("cf14d4e5-5965-45ad-97f7-26facf2884b5"),
        record!("bf71c210-8fef-4eda-a943-8c52cbae6159"),
        record!("8b755881-a72d-4e21-a369-d2924eb4585a"),
        record!(witness_only "38538aff-b6f9-4c30-992e-7fd78da3c44a"),
    ];
    let grow = "cast 0; t 2; pay 2,3; settle; to_main 1; to_main 0; cast 1";
    let tested = [
        record!("5607bc18-f3b7-40b0-b97d-2e06affa99ac"),
        record!("8de3eabe-9a8f-4865-beef-a4888c081d39"),
        record!("5b2460a5-6ae5-4cad-ba94-1a9e98e6e4c0"),
        record!("43dac6fa-4cdf-49ec-9e11-2e5e8f9f928b"),
    ];
    for (cards, board, steps, after) in [
        (
            &[
                record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
                record!(witness_only "04046ae4-5c51-434b-930c-f3b1d348bf4b"),
            ][..],
            "any; 0H Raise the Alarm; 0H Rootborn Defenses; 0H Grizzly Bears; 0B Plains*5; 0B Forest*2",
            "play 0 pay=3,4; cast 1; pay 5,6,7; choice; pickc T0; settle_stack; chk tok 0=3; recover; cast 2",
            "",
        ),
        (
            &[record!(witness_only "b9ac4856-5cdb-479f-b0f5-7fa0b232a5ff")][..],
            "any; 0H Bottomless Pool; 0H Grizzly Bears; 0B Island*5; 0B Forest*2",
            "cast_back 0; pay 2..=6; settle_stack; chk zone 0=B; cast 1",
            "",
        ),
        (
            &[record!(witness_only "b9ac4856-5cdb-479f-b0f5-7fa0b232a5ff")][..],
            "any; 0B Bottomless Pool; 0B Island*5",
            "unlock_right 0",
            "",
        ),
        (
            // CR 601.2h, 702.153a: the owed creature is chosen by its power,
            // which no tap changes; one that also makes mana is still there.
            &[record!("1167fe30-32b8-4381-8067-a05cd345977b")][..],
            "any; 0H A Little Chat; 0B Island*2; 0B Llanowar Elves; 0B Grizzly Bears",
            "cast 0; add_cost casualty",
            "pickc 3",
        ),
        (
            // CR 702.66a: lands alone pay.
            &[record!("5b6bdf5a-2742-4851-92cd-a857a3852836")][..],
            "any; 0H Treasure Cruise; 0B Island*8; 0G Forest*2; libs Forest*6",
            "cast 0",
            "",
        ),
        (
            // CR 119.4, 601.2h: the damage changes no creature that is owed.
            &[record!("0c936582-d4c0-4da8-bc7e-49da5a433939"), doubled[0]][..],
            "any; 0H Bone Splinters; 0B Caves of Koilos; 0B Grizzly Bears; 1B Grizzly Bears",
            "cast 0; t 3",
            "chk life 0=39; pickc 2",
        ),
        (
            // CR 702.153a: nor any power.
            &[
                record!("1167fe30-32b8-4381-8067-a05cd345977b"),
                record!("40b36bc6-c185-4bda-99e7-0118953c2c97"),
            ][..],
            "any; 0H A Little Chat; 0B Yavimaya Coast; 0B Forest; 0B Grizzly Bears",
            "cast 0; add_cost casualty",
            "chk life 0=39; pickc 3",
        ),
        (
            // CR 603.4, 605.4a: the tapped Gremlin adds to every land's mana.
            &[record!("bd7accec-ca8a-49c7-9ae4-fe97d99b4a34")][..],
            "any; 0H Grizzly Bears; 0B Barbflare Gremlin; 0B Forest*2",
            "atk 1->1; to PostcombatMain; cast 0",
            "chk tap 3=n",
        ),
        (
            &[record!("1e414a4f-6e76-4cbe-9c69-d52852cd5bc0"), brass][..],
            "any; 0B Heartfire Immolator; 0B City of Brass; 1B Grizzly Bears",
            "act 0; t 2",
            "chk zone 0=G0",
        ),
        (
            // CR 605.3a: two lands stay, where six lands would strand both Signets.
            &[signet, record!("77637eff-2963-4402-88f3-ca346f762fc8")][..],
            "any; 0H Capsize; 0B Izzet Signet*2; 0B Island*6; 1B Forest",
            "cast 0; add_cost buyback; t 9",
            "chk tap 1=y; chk tap 2=y; chk tap 7=n; chk tap 8=n",
        ),
        (
            // CR 702.78a: two creatures that share a color with the spell.
            &[
                record!("d6b67c7e-3b24-4f60-8e3a-c6ca45229d7f"),
                record!("05eccdee-84f8-42d5-b79c-36d081656915"),
                record!("50608184-90d3-43d2-a221-deb186c78323"),
            ][..],
            "any; 0H Flame Jab; 0B Wort, the Raidmother; 0B Goblin Piker*2; 0B Mountain",
            "cast 0; add_cost 0; t p1",
            "pickc 2,3",
        ),
        (
            // CR 601.2h: a card that asks which mana was spent is paid for too.
            &[record!("d4c13349-2faa-46ec-bd8e-80a4e59ef407")][..],
            "any; 0H Henge Walker; 0B Island*2; 0B Swamp",
            "cast 0",
            "",
        ),
        (
            &[record!("e49b902f-a556-4dab-8928-93caf0a3f609")][..],
            "any; 0H Spiked Corridor; 0H Grizzly Bears; 0B Mountain*4; 0B Forest*2",
            "cast 0; pay 2..=5; settle_stack; chk tok 0=3; cast 1",
            "",
        ),
        (
            // CR 709.5: a copy of a Room has both halves.
            &[
                record!(witness_only "b9ac4856-5cdb-479f-b0f5-7fa0b232a5ff"),
                record!("87bc0b1f-49ef-4c06-9049-2c148b467882"),
            ][..],
            "any; 0B Bottomless Pool; 0H Copy Enchantment; 0H Grizzly Bears; 0B Island*3; 0B Forest*2",
            "play 1 pay=3,4,5 prio; choice; pickc 0; settle; cast 2",
            "",
        ),
        (
            // CR 723.3c: a prepared copy is the prepare spell alone.
            &[record!("1bf505a7-292e-4642-83b6-8ff41ebe5d51")][..],
            "any; 0H Blazing Firesinger; 0B Mountain*6",
            "cast 0; pay 1..=3; settle; cast T0",
            "",
        ),
        (
            // CR 702.26b: a phased-out token is treated as though it doesn't exist.
            &[
                record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
                record!("504d5c29-7c37-4c31-8549-2a49eeef74c8"),
            ][..],
            "any; 0H Raise the Alarm; 0H Reality Ripple; 0H Grizzly Bears; 0B Plains*2; 0B Island*2; 0B Forest*2",
            "play 0 pay=3,4; play 1 t=T0 pay=5,6; chk phased T0=y; cast 2",
            "",
        ),
        (
            &[record!("a972630e-651e-439d-9412-5be50da9b934")][..],
            "any; 0H Grizzly Bears; 0B Invigorating Hot Spring; 0B Forest*2",
            "cast 0",
            "",
        ),
        (
            &[signet, record!("ab9f03b4-eb67-4709-904d-abf4d491f0ee")][..],
            "any; 0H Ash Zealot; 0B Mountain; 0B Island*2; 0B Izzet Signet",
            "cast 0",
            "",
        ),
        (
            &[signet, record!("cc7f290f-ca00-4285-9bdb-4b4402444f30")][..],
            "any; 0H Lord of Atlantis; 0B Island; 0B Mountain; 0B Izzet Signet",
            "cast 0",
            "",
        ),
        (
            &[signet, record!("cc7f290f-ca00-4285-9bdb-4b4402444f30")][..],
            "any; 0H Lord of Atlantis; 0B Mountain; 0B Izzet Signet*2",
            "cast 0",
            "",
        ),
        (
            &[signet, record!("d04356f1-0e1a-4689-8e54-f88c4c6dd936")][..],
            "any; 0H Nivix Guildmage; 0B Mountain; 0B Izzet Signet",
            "cast 0",
            "",
        ),
        (
            // CR 106.7: what an opponent's land could produce stays the same.
            &[
                record!("27b047e3-0d41-45e2-98e9-9391d7923a1e"),
                record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
            ][..],
            "any; 0H Grizzly Bears; 0B Exotic Orchard; 0B Lotus Petal; 1B Forest",
            "cast 0",
            "",
        ),
        // CR 605.3a: a converter without a tap makes each missing colour.
        (
            &[record!("3c9535a2-7995-42de-a56f-0a445f2dd697")][..],
            "any; 0H Infest; 0B Manaforge Cinder; 0B Island*3",
            "cast 0",
            "",
        ),
        (
            &[record!("3adbd963-e85d-4569-963a-4472594f06f9")][..],
            "any; 0H Woe Strider; 0B Swamp*3",
            "cast 0",
            "",
        ),
        (
            &[record!("24227761-b50e-4b9e-93a2-e82d053b3e3d")][..],
            "any; 0H Fling; 0B Grizzly Bears; 0B Mountain*2",
            "cast 0; t p1",
            "chk reason=0:SacrificeCost; pickc 1",
        ),
        (
            &[record!("2549bc57-9ffb-4053-9f10-f2a5f792b845")][..],
            "any; 0B Myriad Landscape; 0B Plains*2",
            "act 0",
            "",
        ),
        (
            vivid,
            "any; 0H Vivid Marsh; 0H Grizzly Bears; 0B Swamp",
            "land 0; to_main 1; to_main 0; chk ctr 0:charge=2; cast 1",
            "chk ctr 0:charge=1",
        ),
        (
            vivid,
            "any; 0H Vivid Marsh; 0H Grizzly Bears; 0B Forest",
            "land 0; to_main 1; to_main 0; cast 1",
            "chk tap 0=y; chk ctr 0:charge=2",
        ),
        (
            &[
                record!("cfdd5dc6-593e-495a-8cfe-3a56b3c4c7df"),
                record!(witness_only "04c7f4fe-2098-4311-866d-6733c08d5178"),
            ][..],
            "any; 0H Grizzly Bears; 0B Temple of the False God; 0B Forest*2; 1B Nettlecyst",
            "cast 0",
            "",
        ),
        (
            // CR 609.4b, 702.51a: {1}{W} takes one green creature, then red mana pays the {W}.
            &[
                record!("6807167a-e290-4259-940e-3cbbfa75d0a1"),
                record!("e938ee4c-d5df-4d93-bd61-9e518fb1dc30"),
                record!("c1aba8c7-d940-4d5d-a176-68cc226906de"),
            ][..],
            "any; step=Untap; 0B Stolen Strategy; 0B Savvy Trader*2; 0B Mountain; 1B Sol Ring; \
             1L Conclave Tribunal; libs Island*6",
            "to Main; cast 5",
            "chk tap 3=y",
        ),
        (
            &[
                record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
                record!(witness_only "dba4fd31-8931-42dd-bd86-45479c2abf74"),
                record!(witness_only "04c7f4fe-2098-4311-866d-6733c08d5178"),
                record!("5c92f375-ae6a-4be5-a499-ab87d6bdc49b"),
            ][..],
            "any; 0H Palace Guard; 0B Lotus Petal; 0B Tolarian Academy; 0B Nettlecyst",
            "cast 0",
            "",
        ),
        (
            &[record!("05e6b243-48a6-4a42-bc5f-413441de9c33")][..],
            "any; 0B Elspeth, Sun's Champion; 0H Grizzly Bears; 0B Forest*2",
            "use 0.0; to_main 0; use 0.0; to_main 0; use 0.0; to_main 0; use 0.2; cast 1",
            "",
        ),
        (
            &[record!("2837be10-23ad-49d2-943e-b1e00edbbbd9")][..],
            "any; 0B Sam, Loyal Attendant; 0H Grizzly Bears; 0B Forest*2",
            "cast 1",
            "",
        ),
        (
            &[
                record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f"),
                record!(witness_only "7eadffcb-1e15-44c1-b1db-78c71b8ec1ce"),
                record!(witness_only "3adb7681-977f-4a32-9ec8-51481b958268"),
            ][..],
            "any; 0H Coiling Oracle; 0B Rupture Spire; 0B Rakdos Signet; 0B Forest",
            "cast 0",
            "",
        ),
        (
            &[
                record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f"),
                record!("dc974eb4-72b9-4213-887b-8ee684b93420"),
            ][..],
            "any; 0H Coiling Oracle; 0B Island; 0B Flooded Grove",
            "cast 0",
            "",
        ),
        (
            &[
                record!(witness_only "9aace0d3-89e6-4254-b96f-ee3a878f2f91"),
                record!("c749f23c-40c0-4159-b84c-a70cbb062c14"),
            ][..],
            "any; 0B Conqueror's Flail; 0B Grand Abolisher; 0H Grizzly Bears; 0B Forest*4",
            "use 0 t=1 pay=3,4; chk attach 0=1; cast 2", // CR 101.2, 500.1
            "",
        ),
        (
            &[record!("7a5dae5f-29ab-4996-b236-c754de8769bc")][..],
            "any; 0H Ainok Survivalist; 0B Mountain*3",
            "cast_down 0", // CR 702.37c: {3}, not the hidden card's cost.
            "",
        ),
        (
            &[
                record!("37d5c720-d090-44bc-91df-0a7bab79a03e"),
                record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
            ][..],
            "any; 0B The Underworld Cookbook; 0H Grizzly Bears; 0B Island*2; 0B Lotus Petal",
            "act 0; pickc 1; settle; act T0", // CR 111.10b
            "chk tap 2=y; chk tap 3=y; chk zone 4=B; chk tok 0=0",
        ),
        (
            &[
                record!("a3a8a044-283d-443e-bc40-c2f826d70c22"),
                record!("dbf0ad03-ab31-49d2-89b1-05b45948a61f"),
                heron,
            ][..],
            "any; 0H Grizzly Bears; 0B Forest*2; 1H Dreamtail Heron; 1B Colossal Dreadmaw; 1B Island*4; \
             1B Mana Reflection; 1B Vorinclex, Voice of Hunger; libs Forest*6",
            "to_main 1; cast 3; add_cost mutate; t 4; pay 5..=8; choice; inst 0; settle_order; to_main 0; cast 0",
            "",
        ),
        (
            // One Forest makes {G}, then {G} from each trigger.
            &[
                flare,
                record!("706ae742-1807-44b7-a4fa-f2e26f61519a"),
                record!("666af637-9282-4121-962a-048e528f9221"),
            ][..],
            "any; 0H Wild Growth; 0H Steel Leaf Champion; 0B Forest; 0B Mana Flare; libs Forest*6",
            "cast 0; t 2; pay 2; settle; to_main 1; to_main 0; cast 1",
            "",
        ),
        (
            // Song of the Dryads is in a deck, not on the board.
            &[
                record!("a3a8a044-283d-443e-bc40-c2f826d70c22"),
                record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
                record!("7c3944fa-7c86-4979-85a9-86196aa94594"),
            ][..],
            "any; 0H Raise the Alarm; 0H Grizzly Bears; 0B Plains; 0B Forest; 0B Mana Reflection",
            "play 0 pay=2; chk tok 0=2; cast 1",
            "",
        ),
        (
            &[heron, manabarbs][..],
            "any; 0H Dreamtail Heron; 0H Grizzly Bears; 0B Colossal Dreadmaw; 0B Island*4; 0B Forest*2; \
             0B Manabarbs; libs Forest*6",
            "cast 0; add_cost mutate; t 2; pay 3..=6; choice; inst 0; settle_order; cast 1",
            "",
        ),
        (
            // Mana Flare would ask which of the Chamber's two colors to add.
            &[flare, record!("046f5783-cc7b-416a-8cf6-2bcef9c2cc1a")][..],
            "any; 0H Grizzly Bears; 0B Simic Growth Chamber; 0B Forest*2; 1B Mana Flare",
            "cast 0",
            "chk tap 1=n",
        ),
        (
            // CR 605.4a: the enchanted Forest asks for a color as it is tapped.
            &asked[..],
            "any; 0H Fertile Ground; 0H Grizzly Bears; 0B Forest*2; libs Forest*6",
            grow,
            "",
        ),
        (
            // CR 107.4b: whatever color it asks for pays generic.
            &asked[..],
            "any; 0H Fertile Ground; 0H Bonded Horncrest; 0B Forest*2; 0B Mountain; libs Forest*6",
            grow,
            "",
        ),
        (
            // CR 107.14: one energy, so only one Hub makes {B}.
            &[hub, record!("feb244f8-bcb1-44cf-9940-2719221a7309")][..],
            "any; 0H Aether Hub; 0H Vampire Nighthawk; 0B Aether Hub; 0B Swamp",
            "land 0; settle; cast 1",
            "",
        ),
        (
            &[
                rite,
                record!(witness_only "7eadffcb-1e15-44c1-b1db-78c71b8ec1ce"),
            ][..],
            "any; 0H Grizzly Bears; 0B Cryptolith Rite; 0B Grizzly Bears; 0B Llanowar Elves; 0B Forest; 0B Rupture Spire",
            "cast 0",
            "chk tap 2=n; chk tap 3=n",
        ),
        (
            // One land too few: the creature with mana of its own pays.
            &[rite][..],
            "any; 0H Grizzly Bears; 0B Cryptolith Rite; 0B Grizzly Bears*2; 0B Llanowar Elves; 0B Forest",
            "cast 0",
            "chk tap 2=n; chk tap 3=n; chk tap 4=y; chk tap 5=y",
        ),
        (
            // Only a creature makes {G}.
            &[rite][..],
            "any; 0H Grizzly Bears; 0B Cryptolith Rite; 0B Grizzly Bears; 0B Llanowar Elves; 0B Island*2",
            "cast 0",
            "chk tap 2=n; chk tap 3=y",
        ),
        (
            // On a wide board too. The view lists handles as text, so the
            // Elves come last.
            &[rite][..],
            "any; 0H Grizzly Bears; 0B Cryptolith Rite; 0B Grizzly Bears*7; 0B Llanowar Elves; 0B Grizzly Bears*13",
            "cast 0",
            "chk tap 9=y",
        ),
        (
            &[record!("e938ee4c-d5df-4d93-bd61-9e518fb1dc30")][..],
            "any; 0H Conclave Tribunal; 0B Grizzly Bears; 0B Llanowar Elves; 0B Plains*4",
            "cast 0",
            "chk tap 1=n; chk tap 2=n",
        ),
        (
            &[confluence][..],
            "any; life 0=3; 0H Grizzly Bears; 0B Mana Confluence*2",
            "cast 0",
            "chk life 0=1",
        ),
        (
            // The Petal makes {W}, so the Caves' own {W} costs no life.
            &doubled[..],
            "any; life 0=1; 0H Raise the Alarm; 0B Caves of Koilos; 0B Lotus Petal",
            "cast 0",
            "chk life 0=1",
        ),
        (
            // CR 611.3a: haste while you control a Mountain, which the Petal isn't.
            &[
                record!("eaabd151-2160-4bff-82c0-3fa88659be98"),
                record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
            ][..],
            "any; 0G Anger; 0H Llanowar Elves; 0H Grizzly Bears; 0B Forest; 0B Mountain; 0B Lotus Petal",
            "play 1 pay=3; cast 2",
            "chk tap 1=y; chk zone 5=B",
        ),
        (
            &doubled[..],
            "any; life 0=2; 0H Raise the Alarm; 0B Caves of Koilos; 0B Lotus Petal; 1B Dictate of the Twin Gods",
            "cast 0",
            "chk life 0=2",
        ),
        (
            &doubled[..],
            "any; life 0=3; 0H Raise the Alarm; 0B Caves of Koilos; 0B Swamp; 1B Dictate of the Twin Gods",
            "cast 0",
            "chk life 0=1",
        ),
        (
            // CR 605.3b, 611.3a: power that may move changes only mana that reads it.
            &reads_power[..],
            "any; 0H Grizzly Bears; 0B Forest*2; 1B Selvala, Heart of the Wilds; 1B Cranial Plating",
            "cast 0",
            "",
        ),
        (
            &reads_power[..],
            "any; 0H Grizzly Bears; 0B Forest*2; 0B Selvala, Heart of the Wilds; 1B Cranial Plating",
            "cast 0",
            "chk tap 3=n",
        ),
        (
            // CR 111.3, 611.3a: the Elemental's power counts creatures.
            &[vernal][..],
            "any; 0H Vernal Sovereign; 0H Grizzly Bears; 0B Forest*4; 0B Plains*4",
            "play 0 pay=2,3,4,6,7,8; chk tok 0=1; cast 1",
            "",
        ),
        (
            // CR 613.1f: text that a Soldier lost, or never had, moves nothing.
            &[
                record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
                record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0"),
            ][..],
            "any; 0H Raise the Alarm; 0H Grizzly Bears; 0B Plains*2; 0B Forest*2; 1B Humility",
            "play 0 pay=2,3; cast 1",
            "",
        ),
        (
            // CR 118.3, 601.2g-h: a creature the cost may tap makes no mana.
            &chosen_tap[..],
            "any; 0B Selesnya Evangel; 0B Llanowar Elves; 0B Sol Ring",
            "act 0",
            "chk reason=0:Things; chk tap 1=n; pickc 1",
        ),
        (
            // CR 601.2g-h: what makes the mana is then sacrificed with the rest.
            &[
                record!("7d69be1e-701a-4bcb-a83e-38b4174f7828"),
                record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
            ][..],
            "any; 0H Kaervek's Spite; 0H Forest; 0B Swamp*2; 0B Lotus Petal",
            "cast 0; t p1",
            "chk reason=0:OrderCosts; pick 0; req; chk hand 0=0; chk zone 2=G0; chk zone 4=G0",
        ),
        (
            // CR 611.2b: the stolen Sol Ring goes home once the Thief is sacrificed.
            &ring[..],
            "any; 0H Master Thief; 0H Rampaging Ceratops; 0B Lotus Ring; 0B Lotus Petal*7; 1B Sol Ring",
            thief,
            "",
        ),
        (
            // CR 903.3: no payment changes which card is a commander.
            &[record!("1682cf24-17a3-49ad-8b6f-9b7f13ebf53c")][..],
            "any; 0H Grizzly Bears; 0B Raised by Giants; 0B Forest*2",
            "cast 0",
            "",
        ),
        (
            // CR 111.3, 611.3a: a token's own text gives haste, which only the
            // Elves' mana needs and no tap takes away.
            &[
                record!(witness_only "4b11e435-5888-4e3b-a255-db817392163f"),
                ring[3],
            ][..],
            "any; 0H Mabel, Heir to Cragflame; 0H Llanowar Elves; 0H Grizzly Bears; 0B Mountain; 0B Plains; 0B Forest*5",
            "play 0 pay=3,4,5; play 1 pay=6; use T0 t=1 pay=7,8; cast 2",
            "chk tap 1=y",
        ),
        (
            // CR 302.6: only the Elves' mana needs haste.
            &ring[..],
            "any; 0H Llanowar Elves; 0H Grizzly Bears; 0B Invigorating Hot Spring; 0B Lotus Ring; 0B Forest*6",
            "play 0 pay=4; use 3 t=0 pay=5,6,7; cast 1",
            "chk tap 0=n",
        ),
        (
            &[manabarbs][..],
            "any; life 0=3; 0H Grizzly Bears; 0B Forest*2; 1B Manabarbs",
            "cast 0",
            "",
        ),
        (
            // The Tomb and a Confluence would cost all 3 life.
            &tomb[..],
            "any; life 0=3; 0H Raise the Alarm; 0B Ancient Tomb; 0B Mana Confluence*2",
            "cast 0",
            "chk life 0=1",
        ),
        (
            // Only the Pool makes {G}, though the Fountain is no better for {U}.
            &shocks[..3],
            "any; 0H Kiora's Follower; 0B Breeding Pool; 0B Hallowed Fountain",
            "cast 0",
            "chk tap 1=y; chk tap 2=y",
        ),
        (
            &shocks[..],
            "any; 0H Kiora's Follower; 0B Breeding Pool; 0B Hallowed Fountain; 0B Lotus Petal",
            "cast 0",
            "chk tap 1=y; chk tap 2=y; chk zone 3=B",
        ),
        (
            // CR 702.140e: the Adventure card's text under the Heron makes no mana.
            &[heron, record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b")][..],
            "any; 0H Dreamtail Heron; 0H Grizzly Bears; 0B Brazen Borrower; 0B Island*4; 0B Forest*2; \
             libs Forest*6",
            "cast 0; add_cost mutate; t 2; pay 3..=6; choice; inst 0; settle_order; cast 1",
            "",
        ),
        (
            // Nor does a token's.
            &[heron, record!("5b2364d7-a811-4595-a1b4-224c70555ffa")][..],
            "any; 0H Raise the Alarm; 0H Dreamtail Heron; 0H Grizzly Bears; 0B Plains*2; 0B Island*4; \
             0B Forest*2; libs Forest*6",
            "play 0 pay=3,4; cast 1; add_cost mutate; t T0; pay 5..=8; choice; inst 0; settle_order; cast 2",
            "",
        ),
        (
            &COUNTED_SIZES[..],
            "any; 0H Grizzly Bears; 0B Fanatic of Rhonas; 0B Forest; 1B Dungrove Elder",
            "cast 0",
            "",
        ),
        (
            // CR 611.3a: each tap shrinks Maraxus, so only {T}: Add {G} is sure.
            &COUNTED_SIZES[..],
            "any; 0H Selvala, Heart of the Wilds; 0B Fanatic of Rhonas; 0B Maraxus of Keld; 0B Forest; 0B Island",
            "cast 0",
            "",
        ),
        (
            // No tap changes how many Forests there are.
            &COUNTED_SIZES[..],
            "any; 0H Colossal Dreadmaw; 0B Fanatic of Rhonas; 0B Dungrove Elder; 0B Forest*4",
            "cast 0",
            "",
        ),
        (
            // CR 605.3b: giving up the Petal for {W} ends no {T}: Add {G}.
            &[
                COUNTED_SIZES[0],
                record!("4a2fea39-99d6-4766-9f2c-0a63925349cb"),
                record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
            ][..],
            "any; 0H Selesnya Evangel; 0B Fanatic of Rhonas; 0B Lotus Petal",
            "cast 0",
            "",
        ),
        (
            // CR 107.4h: the snow lands are held for {S}{S}.
            &tested[..],
            "any; 0B Chillerpillar; 0B Training Grounds; 0B Snow-Covered Island*2; 0B Island*2",
            "act 0",
            "",
        ),
        (
            &tested[..],
            "any; 0H Myr Superion; 0B Swamp*2; 0B Llanowar Elves*2",
            "cast 0",
            "",
        ),
        (
            // The Forest leaves nothing over.
            &[record!("7c427c3d-ecd8-45ef-bebd-8f10f4a311db")][..],
            "any; 0H Llanowar Elves; 0B Gaea's Cradle; 0B Grizzly Bears*4; 0B Forest*2",
            "cast 0",
            "chk tap 1=n",
        ),
        (
            // One source of 18 mana.
            &[record!("7c427c3d-ecd8-45ef-bebd-8f10f4a311db")][..],
            "any; 0H Colossal Dreadmaw; 0B Gaea's Cradle; 0B Grizzly Bears*18",
            "cast 0",
            "",
        ),
        (
            // The other card in hand needs both Swamps.
            &[
                record!("c97361b5-af16-4a7b-af85-a429dbaf4ad2"),
                record!("c6207f6a-a624-4754-88f5-dbe700c841ff"),
            ][..],
            "any; 0H Mind Stone; 0H Sign in Blood; 0B Swamp*2; 0B Mountain*3",
            "cast 0",
            "chk tap 2=n; chk tap 3=n",
        ),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, steps);
        let mut view = read(&mut g, 0);
        let Some(PaymentAdvice::Plan { anchor, .. }) = advice(&g, &view) else {
            panic!("{board}")
        };
        // Following the advice completes the payment it names.
        while let Some(next) = advice(&g, &view) {
            match next {
                PaymentAdvice::Plan {
                    activations, taps, ..
                } => {
                    // The preview counts the plan's mana as the advice does.
                    let plan: Vec<_> = activations.into_iter().map(Into::into).collect();
                    let mut run = mana_run(&g, &view, &plan, &taps);
                    let staged = staged(&g, &view, &plan, &[], &taps);
                    let after = staged.projected.unwrap_or(staged.paid);
                    assert!(after.covered, "{board}: {after:?}");
                    if !taps.is_empty() {
                        let pay = PayAnswer::Tap { picks: taps };
                        answer(&mut g, &view, Answer::Pay { pay });
                        view = read(&mut g, 0);
                    }
                    for step in &plan {
                        (view, _) = activate(&mut g, &view, step, &mut run);
                    }
                }
                PaymentAdvice::Answer { answer: next, .. } => {
                    answer(&mut g, &view, next);
                    view = read(&mut g, 0);
                }
            }
        }
        exec(&mut g, after);
        view = read(&mut g, 0);
        let done = match anchor {
            PaymentAnchor::Stack { stack } => (view.view.stack.iter())
                .any(|row| row.handle.as_ref() == Some(&stack) && row.cast_complete),
            PaymentAnchor::Object { object } => (view.view.objects.iter())
                .any(|o| o.handle == object && o.designations.unlocked.contains(&DoorHalf::Right)),
            PaymentAnchor::Declaration => false,
        };
        assert!(done, "{board}");
    }
    // After a land is staged by hand, the fill first drops a second payment of
    // life, then the creature, then a Forest.
    for (other, kept) in [("Forest", 2), ("Mana Confluence", 1)] {
        let mut g = setup(
            &[confluence],
            &format!("any; 0H Grizzly Bears; 0B Llanowar Elves; 0B {other}; 0B Mana Confluence"),
        );
        exec(&mut g, "cast 0");
        let view = read(&mut g, 0);
        let Some(PaymentAdvice::Plan {
            activations, taps, ..
        }) = advice(&g, &view)
        else {
            panic!("expected plan")
        };
        let handle = |n| g.handle_for(PlayerId(0), g.obj(n)).unwrap();
        let advised: Vec<PlannedMana> =
            activations.iter().map(|step| step.clone().into()).collect();
        for n in [1, 2] {
            assert!(advised.iter().any(|row| row.source == handle(n)), "{other}");
        }
        // It makes {G}, so either advised source can pay the rest.
        let hand = [step(handle(3), 0, Some(4))];
        let staged = staged(&g, &view, &hand, &advised, &taps);
        assert!(staged.projected.is_some_and(|after| after.covered));
        assert_eq!(staged.fill, [step(handle(kept), 0, Some(0))], "{other}");
    }
    // CR 107.4b, 605.4a: the lands tapped where a tap asks for a color, and
    // whether the seat is asked.
    let mut enchanted = asked.to_vec();
    enchanted.extend([
        flare,
        record!("58a2d15f-1b4b-4303-b524-8cc0d1b3e7d2"),
        record!("8dc067bf-f78f-4ac4-b6e7-b305c42cf0bc"),
        record!("43a86d36-9653-4498-a533-8b30b919cdbf"),
    ]);
    let gift = "cast 0; t 2; pay 2..=4; settle; to_main 1; to_main 0; cast 1";
    let flared = [
        flare,
        record!("046f5783-cc7b-416a-8cf6-2bcef9c2cc1a"),
        asked[2],
        record!("00ef1c55-dea1-4564-bd57-66de86cba4df"),
        record!(witness_only "0cd28580-d718-4d0b-96e3-a836c2911c27"),
    ];
    let stone = [
        record!("b5cd9c55-34ad-4e1f-92b2-527c9babc4d4"),
        record!("c97361b5-af16-4a7b-af85-a429dbaf4ad2"),
        asked[3],
    ];
    // Dawn's Reflection: "an additional two mana in any combination of colors".
    let reflected = [flare, record!("362b7838-3b70-4a00-8c26-1c8b8a3b6acf")];
    let filtered = [
        brass,
        record!("514179c0-a50b-4565-8e71-9dad256edd85"),
        record!("b473e293-59e3-4e04-acf2-622604aeb25f"),
        record!("861fa80d-99e0-4332-a2b8-5aa959fd41a4"),
        record!("42bf259d-4bb9-49c3-b4ec-223dca62f4d6"),
        record!("1861e642-21d5-4232-89f3-b5557f2946c1"),
        record!("f413a83d-a40d-434c-b20a-4c707c0527fa"),
        record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
    ];
    let adamant = [record!("d4c13349-2faa-46ec-bd8e-80a4e59ef407"), stone[1]];
    let nethroi = [record!("16da72a3-d980-4dd8-99f2-8191cce00978"), stone[0]];
    let strider = [
        record!("9bdd68e7-7787-4579-a128-09e78fdbf0e2"),
        record!("5b2460a5-6ae5-4cad-ba94-1a9e98e6e4c0"),
        stone[0],
    ];
    let mirrored = [
        stone[1],
        record!("08aaafc7-5fc0-4c28-a361-2a22536ec080"),
        record!("05d24b0c-904a-46b6-b42a-96a4d91a0dd4"),
        signet,
    ];
    let truths = &[record!("58a2d15f-1b4b-4303-b524-8cc0d1b3e7d2")][..];
    let dead = &[record!("03259490-a789-4f96-8c5b-b410425bdd02")][..];
    for (cards, board, steps, tapped) in [
        // CR 106.1a: a split names each of its mana, for generic and colored.
        (
            &reflected[..],
            "0H Dawn's Reflection; 0H Mana Flare; 0B Forest*5",
            "cast 0; t 2; pay 3..=6; settle; cast 1",
            Some((&[2][..], false)),
        ),
        // CR 106.6: Path of Ancestry's mana, though it carries a rider, takes the
        // color that the others leave, so City of Brass deals no damage.
        (
            &filtered[..],
            "0C! Zedruu the Greathearted; 0B Path of Ancestry; 0B Mountain; 0B Swamp; 0B City of Brass; \
             0B Fetid Heath",
            "cast 0",
            Some((&[1, 2, 3, 5], false)),
        ),
        // CR 107.4h: a filter land makes the black that X takes, so no Petal goes.
        (
            &filtered[..],
            "0H Consume Spirit; 0B Fetid Heath; 0B Phyrexian Tower; 0B Swamp*2; 0B Temple Garden; 0B Lotus Petal",
            "cast 0; x 3; t p1",
            Some((&[1, 2, 3, 4, 5], false)),
        ),
        // The Swamp must pay for the filter land, not for X itself.
        (
            &filtered[..],
            "0H Consume Spirit; 0B Fetid Heath; 0B Phyrexian Tower; 0B Swamp; 0B Lotus Petal",
            "cast 0; x 1; t p1",
            Some((&[1, 2, 3], false)),
        ),
        (
            &filtered[..],
            "0H Consume Spirit; 0B Fetid Heath; 0B Phyrexian Tower; 0B Swamp",
            "cast 0; x 1; t p1",
            Some((&[1, 2, 3], false)),
        ),
        // CR 611.3a: what a source always does to itself is no change.
        (
            &[record!("782c47c5-b108-415c-9b70-a033ac52956f")],
            "0H Grizzly Bears; 0B Stonework Packbeast; 0B Forest*2",
            "cast 0",
            Some((&[2, 3], false)),
        ),
        // Any color pays the generic mana that the Mountain leaves.
        (
            &enchanted[..],
            "0H Mana Flare; 0B Forest*2; 0B Mountain",
            grow,
            Some((&[2, 4], false)),
        ),
        // Only red pays.
        (
            &enchanted[..],
            "0H Mana Flare; 0B Forest*2",
            grow,
            Some((&[2, 3], false)),
        ),
        // The spell counts the colors spent, so each is the seat's to name.
        (
            &enchanted[..],
            "0H Painful Truths; 0B Forest*2; 0B Swamp",
            grow,
            Some((&[2, 4], true)),
        ),
        // One mana stays, in the color the seat names.
        (
            &enchanted[..],
            "0H Llanowar Elves; 0B Forest; 0B Island",
            grow,
            Some((&[2], true)),
        ),
        // No color is {C}.
        (
            &enchanted[..],
            "0H Matter Reshaper; 0B Forest*2; 0B Mountain",
            grow,
            None,
        ),
        // An Aura that gives the land an ability of its own, for two of one
        // color: all three lands for {3}{R}, two of them for {2}{R}.
        (
            &enchanted[..],
            "0H Gift of Paradise; 0H Bonded Horncrest; 0B Forest; 0B Mountain; 0B Swamp",
            gift,
            Some((&[2, 3, 4], false)),
        ),
        (
            &enchanted[..],
            "0H Gift of Paradise; 0H Mana Flare; 0B Forest; 0B Mountain; 0B Swamp",
            gift,
            Some((&[2, 3], false)),
        ),
        // The land that awaken makes a creature is tapped last.
        (
            &[record!("7b4aa101-3c8a-44b3-9d87-91a4fe4fbae4")],
            "0H Ruinous Path; 0B Swamp*8; 1B Grizzly Bears",
            "cast 0; add_cost awaken; t 9,1; req",
            Some((&[2, 3, 4, 5, 6, 7, 8], false)),
        ),
        // CR 107.4f: a symbol paid with life leaves no mana to plan for.
        (
            &[record!("b33d2b77-f068-4fdc-a1a8-0353a35e3973")],
            "0H Tezzeret's Gambit; 0B Island*6",
            "cast 0; hyb life; req",
            Some((&[1, 2, 3], false)),
        ),
        // Generic mana takes {C} first, unless the hand asks for {C}.
        (
            &stone[..],
            "0H Steel Golem; 0B Island*3; 0B Mind Stone",
            "cast 0; req",
            Some((&[1, 2, 4], false)),
        ),
        (
            &stone[..],
            "0H Steel Golem; 0H Matter Reshaper; 0B Island*3; 0B Mind Stone",
            "cast 0; req",
            Some((&[2, 3, 4], false)),
        ),
        // CR 601.2h, 702.44a: the mana that the spell's own text asks about:
        // three of one color, {G} and {W}, snow, and each color.
        (
            &adamant[..],
            "0H Henge Walker; 0B Island*3; 0B Mind Stone",
            "cast 0; req",
            Some((&[1, 2, 3], false)),
        ),
        (
            &nethroi[..],
            "0H Mythos of Nethroi; 0B Swamp*3; 0B Forest; 0B Plains; 1B Steel Golem",
            "cast 0; t 6; req",
            Some((&[1, 4, 5], false)),
        ),
        (
            &strider[..],
            "0H Berg Strider; 0B Island*5; 0B Snow-Covered Island; 1B Steel Golem",
            "cast 0; req",
            Some((&[1, 2, 3, 4, 6], false)),
        ),
        (
            truths,
            "0H Painful Truths; 0B Swamp*3; 0B Island; 0B Plains",
            "cast 0; req",
            Some((&[1, 4, 5], false)),
        ),
        // CR 106.4: not at the price of losing the mana that floats.
        (
            &adamant[..],
            "0H Henge Walker; 0B Forest*2; 0B Island*3",
            "mana 1; mana 2; cast 0; req",
            Some((&[3], false)),
        ),
        // CR 605.3a: only the Signet makes the colored mana that saves it.
        (
            &mirrored[..],
            "0H Mind Stone; 1B Void Mirror; 0B Wastes*2; 0B Izzet Signet",
            "cast 0; req",
            Some((&[2, 4], false)),
        ),
        // CR 119.3: three colors would be the last three life.
        (
            truths,
            "life 0=3; 0H Painful Truths; 0B Swamp*3; 0B Island; 0B Plains",
            "cast 0; req",
            Some((&[1, 2, 3], false)),
        ),
        // CR 113.6: the other Haunted Dead's ability wants {B} too.
        (
            dead,
            "0G Haunted Dead*2; 0H Forest*4; 0B Swamp*2; 0B Island*2",
            "act 0; req",
            Some((&[6, 8], false)),
        ),
        // Mana Flare gives {G} or {U} for the Chamber's {G}{U}.
        (
            &flared[..],
            "0H Cultivate; 0B Simic Growth Chamber; 0B Forest; 1B Mana Flare",
            "cast 0",
            Some((&[1], false)),
        ),
        // Both lands could give the third {G}, but only one the second {W}.
        (
            &flared[..],
            "0H Titanic Ultimatum; 0B Selesnya Sanctuary; 0B Simic Growth Chamber; 0B Mountain; 1B Mana Flare",
            "cast 0",
            Some((&[1, 2, 3], false)),
        ),
    ] {
        let aura = if steps == grow {
            "0H Fertile Ground; "
        } else {
            ""
        };
        let mut g = setup(cards, &format!("any; {aura}{board}; libs Forest*6"));
        exec(&mut g, steps);
        let mut view = read(&mut g, 0);
        let plan = advice(&g, &view).map(|advice| match advice {
            PaymentAdvice::Plan { activations, .. } => activations,
            PaymentAdvice::Answer { .. } => panic!("{board}"),
        });
        let plan: Option<Vec<PlannedMana>> =
            plan.map(|plan| plan.into_iter().map(Into::into).collect());
        assert_eq!(plan.is_some(), tapped.is_some(), "{board}");
        let (Some(plan), Some((lands, asks))) = (plan, tapped) else {
            continue;
        };
        let mut lands: Vec<_> = (lands.iter())
            .map(|n| g.handle_for(PlayerId(0), g.obj(*n)).unwrap())
            .collect();
        let mut sources: Vec<_> = plan.iter().map(|step| step.source.clone()).collect();
        lands.sort();
        sources.sort();
        assert_eq!(sources, lands, "{board}");
        assert_eq!(staged(&g, &view, &[], &plan, &[]).fill.len(), lands.len());
        let (mut run, mut asked) = (mana_run(&g, &view, &plan, &[]), false);
        for step in &plan {
            let seat;
            (view, seat) = activate(&mut g, &view, step, &mut run);
            asked |= seat;
        }
        assert_eq!(asked, asks, "{board}");
        assert!(
            matches!(advice(&g, &view), Some(PaymentAdvice::Answer { .. })),
            "{board}"
        );
    }
    // Picked by hand for generic mana, the land that asks makes the red too.
    // With {C} paid by hand, whatever that land asks for pays generic.
    let flare_board = "0H Fertile Ground; 0H Mana Flare; 0B Forest*2";
    let reshaper = "0H Fertile Ground; 0H Matter Reshaper; 0B Forest; 0B Darksteel Citadel";
    for (board, n, part) in [
        (flare_board, 2, mtg_core::CostPart::Generic),
        (reshaper, 3, mtg_core::CostPart::Color(Color::C)),
    ] {
        let mut g = setup(&enchanted, &format!("any; {board}; libs Forest*6"));
        exec(&mut g, grow);
        let view = read(&mut g, 0);
        let mut pick = step(g.handle_for(PlayerId(0), g.obj(n)).unwrap(), 0, Some(0));
        pick.pays = Some(ManaUse::Part { part });
        let made = surely_made(&g.prepared.catalog, &view);
        let (d, picks) = (view.decision.as_ref().unwrap(), [pick]);
        let staging = mtg_core::Staging::new(d, &picks, &[], None, &made).unwrap();
        let Some(PaymentAdvice::Plan { activations, .. }) =
            advice_around(&g.prepared.catalog, &view, &staging)
        else {
            panic!("expected plan")
        };
        let rest: Vec<_> = activations.into_iter().map(Into::into).collect();
        assert_eq!(rest.len(), 1, "{board}");
        let judged = staging.judge(&rest, &[]).unwrap();
        assert!(judged.projected.unwrap().covered, "{board}");
    }
    // CR 118.3, 601.2h: both Bears tapped for mana leave escalate nothing to tap.
    let board = "any; 0H Collective Effort; 0B Grizzly Bears*2; 0B Cryptolith Rite; 0B Plains*3; 1B Colossal Dreadmaw; 1B Glorious Anthem";
    let mut g = setup(&chosen_tap, board);
    exec(&mut g, "cast 0; mode 0,1; t 7 | 8");
    let view = read(&mut g, 0);
    for (sources, starved) in [([1, 2, 4], true), ([1, 4, 5], false)] {
        let picks = sources.map(|n| step(g.handle_for(PlayerId(0), g.obj(n)).unwrap(), 0, Some(0)));
        assert!(staged(&g, &view, &picks, &[], &[]).paid.covered);
        let short = mtg_core::mana_advice::starves_taps(&g.prepared.catalog, &view, &picks);
        assert_eq!(short, Some(starved));
    }
    for (cards, board, steps, n, part) in [
        // CR 118.3: what a picked sacrifice changes may leave escalate nothing to tap.
        (
            &chosen_tap[..],
            "any; 0H Collective Effort; 0B Grizzly Bears; 0B Wild Cantor; 0B Plains*2; 1B Colossal Dreadmaw; 1B Glorious Anthem",
            "cast 0; mode 0,1; t 5 | 6",
            2,
            mtg_core::CostPart::Generic,
        ),
        // CR 611.2b: the Thief can't be sacrificed to fund the Signet it holds.
        (
            &ring[..],
            "any; 0H Master Thief; 0H Think Twice; 0B Lotus Ring; 0B Lotus Petal*7; 1B Izzet Signet",
            thief,
            10,
            mtg_core::CostPart::Color(Color::U),
        ),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, steps);
        let view = read(&mut g, 0);
        let mut pick = step(g.handle_for(PlayerId(0), g.obj(n)).unwrap(), 0, Some(0));
        pick.pays = Some(ManaUse::Part { part });
        let (d, made) = (view.decision.as_ref().unwrap(), Default::default());
        let staging =
            mtg_core::Staging::new(d, std::slice::from_ref(&pick), &[], None, &made).unwrap();
        let advice = advice_around(&g.prepared.catalog, &view, &staging);
        assert_eq!(advice, None, "{board}");
    }
    // CR 119.4, 704.5a: sources that cost the last life, or more, are the
    // seat's to pick, by their own ability or a trigger on the tap.
    for (cards, board) in [
        (
            &[confluence][..],
            "life 0=1; 0H Grizzly Bears; 0B Mana Confluence*2",
        ),
        (
            &[confluence],
            "life 0=2; 0H Grizzly Bears; 0B Mana Confluence*2",
        ),
        (
            &[manabarbs],
            "life 0=2; 0H Grizzly Bears; 0B Forest*2; 1B Manabarbs",
        ),
        (
            &[manabarbs],
            "life 0=2; 0H Llanowar Elves; 0B Forest; 0B Manabarbs*2",
        ),
        (&[brass], "life 0=1; 0H Llanowar Elves; 0B City of Brass"),
    ] {
        let mut g = setup(cards, &format!("any; {board}"));
        exec(&mut g, "cast 0; req");
        assert_no_advice(&g, PlayerId(0));
    }
    // CR 107.14: energy is no permanent, so a Forest pays the rest.
    let mut g = setup(&[hub], "any; 0H Aether Hub; 0H Grizzly Bears; 0B Forest");
    exec(&mut g, "land 0; settle; cast 1");
    let view = read(&mut g, 0);
    let handle = |n| g.handle_for(PlayerId(0), g.obj(n)).unwrap();
    let picks = [step(handle(0), 1, Some(4))];
    let (d, made) = (view.decision.as_ref().unwrap(), Default::default());
    let staging = mtg_core::Staging::new(d, &picks, &[], None, &made).unwrap();
    let Some(PaymentAdvice::Plan { activations, .. }) =
        advice_around(&g.prepared.catalog, &view, &staging)
    else {
        panic!("expected plan")
    };
    assert!(matches!(&activations[..], [forest] if forest.source == handle(2)));
    // CR 614.1a: the Caves deal the doubled damage.
    let board = "any; life 0=2; 0H Raise the Alarm; 0B Caves of Koilos; 0B Swamp; 1B Dictate of the Twin Gods";
    let mut g = setup(&doubled, board);
    exec(&mut g, "cast 0; req");
    assert_no_advice(&g, PlayerId(0));
    // CR 605.3b, 611.3a: power that may move, a token's or a card's, leaves
    // out the creature whose mana reads it. The Caves' damage shrinks the Soul.
    for (cards, board, steps) in [
        (
            &[vernal, record!("5f2be3c2-060a-43e1-b63b-9cd3c78ffcb0")][..],
            "any; 0H Vernal Sovereign; 0H Grizzly Bears; 0B Forest*4; 0B Plains*3; 0B Ilysian Caryatid",
            "play 0 pay=2,3,4,6,7,8; chk tok 0=1; cast 1; req",
        ),
        (
            &[
                record!("5c92f375-ae6a-4be5-a499-ab87d6bdc49b"),
                record!("33de01e9-ce5a-42d4-afcb-343cd54a6d80"),
                record!("5be6f245-31cf-4294-ace0-ca6ce3463fed"),
                record!(witness_only "4d211447-9f18-4d23-8f19-cdf6ad3c68ba"),
            ][..],
            "any; life 0=4; 0H Palace Guard; 0B Caves of Koilos; 0B Raucous Audience; 0B Soul of Eternity",
            "cast 0; req",
        ),
        (
            // CR 302.6: the Steward would take the Elves' haste along.
            &ring[..],
            "any; 0B Bloodsworn Steward; 0C! Llanowar Elves; 0B Lotus Ring; 0B Forest*5; 0H Rampaging Ceratops",
            "play 1 pay=6; use 2 t=0 pay=3,4,5; cast 8; req",
        ),
        (
            &COUNTED_SIZES[..],
            "any; 0H Colossal Dreadmaw; 0B Fanatic of Rhonas; 0B Maraxus of Keld; 0B Forest*4",
            "cast 0; req",
        ),
        // CR 118.3: only a creature could pay, or the last one made mana.
        (
            &chosen_tap[..],
            "any; 0B Selesnya Evangel; 0B Grizzly Bears; 0B Llanowar Elves",
            "act 0; req",
        ),
        (
            &chosen_tap[..],
            "any; 0B Selesnya Evangel; 0B Llanowar Elves; 0B Forest",
            "act 0; mana 1; req",
        ),
        (
            // CR 702.56a: each replicate payment taps another Dalek.
            &chosen_tap[..],
            "any; 0H Exterminate!; 0B Woodland Changeling*2; 0B Cryptolith Rite; 0B Swamp*3",
            "cast 0; add_cost replicate,replicate; t 1; mana 1; col B; req",
        ),
        // CR 603.3, 704.5a: the damage of an earlier tap still waits for the
        // spell, or is on the stack.
        (
            &[manabarbs][..],
            "any; life 0=2; 0H Grizzly Bears; 0B Forest*2; 1B Manabarbs",
            "cast 0; mana 1; req",
        ),
        (
            &[manabarbs, doubled[1]][..],
            "any; life 0=2; 0H Raise the Alarm; 0B Plains*2; 1B Manabarbs",
            "mana 1; req; cast 0; req",
        ),
        (
            // The enchanted Forest hurts whoever controls it.
            &[record!(witness_only "a60422e8-f2f4-4c37-a0f4-eedad27eb08c")][..],
            "any; life 0=2; 0H Psychic Venom; 0H Grizzly Bears; 0B Island*2; 0B Forest*2",
            "play 0 t=4 pay=2,3; chk attach 0=4; cast 1; req",
        ),
        (
            // CR 707.2: a Clone of the merged Vorinclex shows only the Heron
            // on top, but taps lands for more all the same.
            &[
                heron,
                record!("42226b87-0746-4ebf-9fd0-108d508462af"),
                record!("dbf0ad03-ab31-49d2-89b1-05b45948a61f"),
            ][..],
            "any; 0H Clone; 0H Grizzly Bears; 0B Island*4; 0B Forest*2; 1H Dreamtail Heron; \
             1B Vorinclex, Voice of Hunger; 1B Island*4; libs Forest*6",
            "to_main 1; cast 8; add_cost mutate; t 9; pay 10..=13; choice; inst 0; settle_order; to_main 0; \
             play 0 pay=2..=5 prio; choice; pickc 9; settle_order; cast 1; req",
        ),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, steps);
        assert_no_advice(&g, PlayerId(0));
    }
}

/// CR 107.4e, 605.3a, 702.21a: a filter needs funding, and ward has its own
/// payment. An offer to pay is marked only when no way to accept it can be paid,
/// and a spell's own price beside another one only when it can't be paid.
#[test]
fn mana_hints_for_filter_lands_ward_and_x() {
    use mtg_core::ManaHint;
    let filter = &[
        record!(witness_only "61b85077-64aa-4bcc-890d-2d88da9543c0"),
        record!(witness_only "20faefbd-059c-4aae-81e3-31683bf9f7bf"),
    ][..];
    let ward = &[record!("b68cf4e6-205e-40b6-b28b-f4b7d8af7017")][..];
    let offers = &[
        ward[0],
        record!("0baabe39-72ae-47bd-a095-cbf7eb8a6361"),
        record!("8f5c52d2-0583-4c94-a043-15b2118877fa"),
        crate::where_x::ESPER_SENTINEL,
    ][..];
    let guard = "any; 0H Unsummon; 0B Island; 1B Tomakul Honor Guard";
    let ziggurat = format!("{guard}; 0B Island; 0B Ancient Ziggurat");
    let ring = format!("{guard}; 0B Sol Ring");
    let extort = "any; 0H Unsummon; 0B Syndic of Tithes; 0B Island*2";
    let either = format!("{extort}; 0B Plains");
    let alone = "any; 0H Jaddi Offshoot; 0B Wooded Bastion";
    let funded = format!("{alone}; 0B Forest");
    let short = || Some(ManaHint::Insufficient);
    let highest = |x: i64| Some(ManaHint::HighestX { x: x.into() });
    let ballista = &[record!("4b515bb0-f275-4400-8032-3173b799ab40")][..];
    let mutation = &[record!("2dbe8aaa-2e34-4552-8da7-cf8ecbbaa7b6")][..];
    let rats = &[record!("104095ed-55e3-408e-bf70-4fe06bb16d2f")][..];
    let drain = &[record!("861fa80d-99e0-4332-a2b8-5aa959fd41a4")][..];
    let golem = &[record!("29b925e9-1e98-471c-9b23-e0372ac86485")][..];
    let chord = &[record!("6789a170-f2c5-4fc0-8a45-2b2361e67410")][..];
    let daze = &[record!("70486bee-6ee7-41ea-b834-8caf4699302b")][..];
    let island = "any; 0H Daze; 0H Grizzly Bears; 0B Forest*2; 0B Island";
    let second = format!("{island}; 0B Island");
    let own_price = ManaHint::ShortCasts {
        candidates: vec![],
        none_short: true,
    };
    for (cards, board, steps, hint) in [
        (daze, island, "cast 1; pay 2,3; cast 0", Some(own_price)),
        (daze, &second, "cast 1; pay 2,3; cast 0", None),
        (filter, alone, "cast 0", short()),
        (filter, &funded, "cast 0", None),
        (
            ballista,
            "0H Walking Ballista; 0B Forest*5",
            "cast 0",
            highest(2),
        ),
        (
            mutation,
            "0H Biomass Mutation; 0B Forest*5",
            "cast 0",
            highest(3),
        ),
        (
            rats,
            "0B Crypt Rats; 0B Swamp*2; 0B Forest*2",
            "act 0",
            highest(2),
        ),
        (
            drain,
            "0H Consume Spirit; 0B Swamp*3; 0B Forest",
            "chk can_cast 0=Cast Consume Spirit=-; cast 0",
            highest(2),
        ),
        // CR 702.51a: the Elves tap for mana or for convoke.
        (
            chord,
            "0H Chord of Calling; 0B Forest*5; 0B Llanowar Elves; 0B Grizzly Bears",
            "cast 0",
            highest(4),
        ),
        // CR 107.4h: no source of theirs is snow.
        (
            golem,
            "any; 0H Icehide Golem; 0B Island*2",
            "cast 0",
            short(),
        ),
        (ward, guard, "cast 0; t 2; pay 1; choice; opt y", short()),
        // CR 118.12: the offer says so already, whoever's turn it is.
        (offers, &ziggurat, "cast 0; t 2; pay 1; choice", short()),
        (offers, &ring, "cast 0; t 2; pay 1; choice", None),
        (
            offers,
            "any; 0H Unsummon; 0B Island; 1B Esper Sentinel; 1B Island; libs Island*9",
            "to_main 1; pass 3; cast 0; t 2; pay 1; choice",
            short(),
        ),
        (offers, extort, "cast 0; t 1; pay 2; choice", short()),
        (offers, &either, "cast 0; t 1; pay 2; choice", None),
    ] {
        let mut g = setup(cards, board);
        exec(&mut g, steps);
        let d = read(&mut g, 0).decision.unwrap();
        assert_eq!(d.mana_hint, hint, "{board}");
        assert_recoverable((&g).into());
    }
}

/// CR 106.6, 116.2: priority marks just the casts, activations and
/// special actions, and a cast's cost choice just the alternative, whose
/// payment can't then be made. Haven's coloured mana is only for the Dragon.
#[test]
fn mana_hints_match_the_payment_that_follows() {
    use mtg_core::ManaHint;
    let cards = [
        record!(witness_only "acc9c16a-5e72-43bd-87e1-56a16aa892f5"),
        record!(witness_only "526cd570-046e-402a-986c-f6ece68eec47"),
        record!("bb04f927-0348-4a14-9e74-381f18083f6a"),
        record!("4122720b-cad9-4ebb-b458-be71411c21e3"),
        record!("7a5dae5f-29ab-4996-b236-c754de8769bc"),
        record!("ab9f03b4-eb67-4709-904d-abf4d491f0ee"),
        record!("0baabe39-72ae-47bd-a095-cbf7eb8a6361"),
        record!("d75b9c82-1b49-4c3e-a1b5-aeef57d6644b"),
        record!("24d0f5e7-0d9e-4b76-900e-a7274e80312d"),
        record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3"),
        record!(witness_only "dc36f81e-d1b0-44a4-bf82-4cd276bc0812"),
        record!(witness_only "dba4fd31-8931-42dd-bd86-45479c2abf74"),
        record!("6807167a-e290-4259-940e-3cbbfa75d0a1"),
        record!("2837be10-23ad-49d2-943e-b1e00edbbbd9"),
        record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f"),
        record!(witness_only "7eadffcb-1e15-44c1-b1db-78c71b8ec1ce"),
        record!(witness_only "3adb7681-977f-4a32-9ec8-51481b958268"),
        record!(witness_only "c23e5b80-08d2-4e24-9908-fe2aa4f30f6f"),
        crate::ring::ESCAPE,
        record!("91179937-6f55-4d1b-8f06-2efe1c8fea7a"),
        record!("29062094-594d-4557-9496-11a15d7e3bb0"),
        record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4"),
        record!("68ca91ba-31fb-47e0-9b32-e4f3504cbbca"),
        record!("579cbd92-797f-4cdf-91ed-fca7a523eae5"),
        record!("1b3d7fce-e9fe-4176-9d9a-472415826cdd"),
        record!("69d4ecac-4735-4667-bfc1-c8800b436d08"),
        record!("f1266a1b-bae6-4ded-b4d5-7586a5b6c5d0"),
        record!("1861e642-21d5-4232-89f3-b5557f2946c1"),
        record!("5f2628e3-e29a-4d77-bc27-6e1ce240d192"),
        record!("ee6099b0-fb1f-42f1-b862-7708c6e36d05"),
        record!("eaabd151-2160-4bff-82c0-3fa88659be98"),
        record!("68954295-54e3-4303-a6bc-fc4547a4e3a3"),
        record!("faa0055b-c1d2-4ce7-875f-41b4be8030bd"),
        record!("4eafe717-4ba4-4901-8c67-11757230eb54"),
        record!("4ea488b2-5ba0-4565-b928-570c8e03b926"),
        record!("043f869d-b11c-4c0d-9591-2bf0df7bde55"),
        record!("7e64b1dc-a238-4bff-98ff-2bea44340568"),
        record!("4245ee98-2d4c-49d1-8d07-80760cae2bf9"),
        record!("8d02b297-97c4-4379-9862-0a462400f66f"),
        record!("de6fd93e-16d8-4855-a655-1cc0755c5d15"),
        record!("de75e5dd-8a52-406c-b55c-96d686885500"),
        GLORIOUS_ANTHEM,
        record!("2fda4fe7-8b0c-489c-a000-6d358e614e34"),
        record!("dc974eb4-72b9-4213-887b-8ee684b93420"),
        record!("db623754-e078-4030-ba07-818803c348a8"),
        COUNTED_SIZES[0],
        COUNTED_SIZES[1],
        COUNTED_SIZES[2],
        COUNTED_SIZES[3],
        COUNTED_SIZES[5],
    ];
    let stolen = "step=Untap; 1L Grizzly Bears; 0B Stolen Strategy; libs Island*6; 0B Mountain";
    let haven = "0B Haven of the Spirit Dragon; 0B Mountain";
    let suns = format!("0H Sweltering Suns; {haven}; 0B Forest*2");
    let regent = format!("0H Thunderbreak Regent; {haven}; 0B Forest*2");
    let morph = format!("0H Ainok Survivalist; 0B Mountain*3; {haven}");
    let turned = format!("0H Ainok Survivalist; 0B Mountain*3; {haven}; 0B Forest");
    let zealot = "0H Ash Zealot; 0B Haven of the Spirit Dragon; 0B Ancient Ziggurat; 0B Forest";
    let down = "cast_down 0; pay 1..=3; settle_stack";
    let ranks = "0H Endless Ranks of the Dead; 0B Sol Ring";
    let own_ban = format!("{ranks}; 0B Clarion Conqueror");
    let their_ban = format!("{ranks}; 1B Clarion Conqueror; 0B Grizzly Bears");
    for (board, steps, take, short) in [
        (&*suns, "", "cast 0", true),
        (&regent, "", "cast 0", false),
        ("0B Glassworks; 0B Mountain*4", "", "unlock_right 0", true),
        ("0B Glassworks; 0B Mountain*5", "", "unlock_right 0", false),
        (&morph, down, "face_up 0", true),
        (&turned, down, "face_up 0", false),
        (
            "0H Grizzly Bears; 0H Thancred Waters; 0B Plains*5; 0B Tolarian Academy",
            "cast 1; pay 2..=6; choice; t 7; settle_stack; chk has_kw 7=Indestructible",
            "cast 0",
            true,
        ),
        ("0H Glassworks", "", "cast_back 0", true),
        ("0H Cyclonic Rift; 0B Island*2", "", "cast 0", true),
        (
            "0H Cyclonic Rift; 0B Island*2; 1B Sol Ring",
            "cast 0",
            "add_cost overload",
            true,
        ),
        (
            "0H Cyclonic Rift; 0B Island*7; 1B Sol Ring",
            "cast 0",
            "add_cost overload",
            false,
        ),
        ("0B Time Bomb", "", "act 0", true),
        // CR 601.2h, 602.2b: each Signet waits for the other's {1}.
        ("0H Think Twice; 0B Izzet Signet*2", "", "cast 0", true),
        (
            "0H Grizzly Bears; 0B Flooded Grove; 0B Twilight Mire",
            "",
            "cast 0",
            true,
        ),
        ("0B Time Bomb; 0B Plains", "", "act 0", false),
        (
            "0H Mulldrifter; 0B Island*3",
            "",
            "cast 0; add_cost evoke",
            false,
        ),
        // CR 702.140a: mutate isn't offered without a creature to target.
        ("0H Dreamtail Heron; 0B Island*4", "", "cast 0", true),
        (zealot, "", "cast 0", true),
        ("0G Think Twice; 0B Island*2", "", "cast 0", true),
        ("0G Think Twice; 0B Island*3", "", "cast 0", false),
        (
            "0H Safehold Elite; 0B Mountain*2",
            "",
            "cast 0; hyb W",
            true,
        ),
        // CR 702.180a: what the tapped creature takes off is generic.
        (
            "0G Channeled Dragonfire; 0B Grizzly Bears; 0B Mountain; 0B Forest*4",
            "",
            "cast 0; pick -; t p1",
            true,
        ),
        // CR 702.180a: harmonize casts it only from the graveyard.
        (
            "0H Synchronized Charge; 0B Grizzly Bears; 0B Forest",
            "",
            "cast 0; t 1",
            true,
        ),
        // CR 702.119a: emerge takes off the mana value of a creature.
        ("0H Elder Deep-Fiend; 0B Island*7", "", "cast 0", true),
        (
            "0H Elder Deep-Fiend; 0B Thunderbreak Regent; 0B Island*3",
            "",
            "cast 0; add_cost emerge; pickc 1",
            false,
        ),
        // CR 609.4b: any color pays for an opponent's exiled card.
        (stolen, "to Main", "cast 0", true),
        (&format!("{stolen}*2"), "to Main", "cast 0", false),
        (
            "0H Sweltering Suns; 0B Sam, Loyal Attendant; 0B Mountain*2",
            "",
            "cast 0",
            true,
        ),
        (
            "0H Birthday Escape*2; 0B Island; libs Forest*8",
            "cast 1; pay 2; settle_stack",
            "cast 0",
            true,
        ),
        (
            "0H Coiling Oracle; 0B Rupture Spire; 0B Rakdos Signet; 0B Reliquary Tower",
            "",
            "cast 0",
            true,
        ),
        (
            "0H Coiling Oracle; 0B Rupture Spire; 0B Rakdos Signet; 0B Forest",
            "",
            "cast 0",
            false,
        ),
        // CR 119.4: mana abilities gain the life flashback pays.
        (
            "life 0=2; 0G Deep Analysis; 0B Island; 0B Pristine Talisman*2",
            "",
            "cast 0; t p0",
            false,
        ),
        // CR 611.3a: a size that counts hides no shortage, and power that may
        // still grow no way to pay.
        (
            "0H Grizzly Bears; 0B Fanatic of Rhonas; 1B Benalish Honor Guard",
            "mana 1; pick 0; to PostcombatMain",
            "cast 0",
            true,
        ),
        (
            "0H Grizzly Bears; 0B Selvala, Heart of the Wilds; 0B Maraxus of Keld; 0B Island",
            "",
            "cast 0",
            true,
        ),
        (
            "0H Maraxus of Keld; 0B Selvala, Heart of the Wilds; 0B Dungrove Elder; 0B Forest*4",
            "",
            "cast 0",
            false,
        ),
        // CR 605.3b, 611.3a: the Tower can sacrifice what bans the Ring.
        (
            &format!("{own_ban}; 0B Phyrexian Tower"),
            "",
            "cast 0; mana 3.1; pickc 2; mana 1; pay -; settle_stack; chk zone 0=B",
            false,
        ),
        (&format!("{own_ban}; 0B Swamp*2"), "", "cast 0", true),
        // CR 118.3: the Altar takes each creature once.
        (
            "0H Sweltering Suns; 0B Phyrexian Altar; 0B Grizzly Bears; 0B Mountain",
            "",
            "cast 0",
            true,
        ),
        // CR 106.6: what only artifacts take may pay for the Castle's mana, which
        // only creatures take.
        (
            "0H Endless Ranks of the Dead; 0B Battery Bearer; 0B Castle Garenbrig; 0B Swamp*2",
            "",
            "cast 0",
            true,
        ),
        (
            &format!("{their_ban}; 0B Phyrexian Tower"),
            "",
            "cast 0",
            true,
        ),
        // CR 113.6b, 702.10b: Anger gives haste once the Tower has sacrificed it.
        (
            "0H Grizzly Bears; 0H Llanowar Elves; 0B Forest; 0B Anger; 0B Mountain; 0B Phyrexian Tower",
            "cast 1; pay 2; settle_stack",
            "cast 0; mana 5.1; pickc 3; mana 1; pay -; settle_stack; chk zone 0=B",
            false,
        ),
        // CR 601.2f, 605.3a: a creature the Tower takes first lowers the cost
        // that counts creature cards in the graveyard, by that one.
        (
            "0H Ghoultree; 0B Grizzly Bears; 0B Phyrexian Tower; 0B Forest*5",
            "",
            "mana 2; pick 1; pickc 1; cast 0; pay 3..=7; settle_stack; chk zone 0=B",
            false,
        ),
        (
            "0H Ghoultree; 0B Grizzly Bears; 0B Phyrexian Tower; 0B Forest*4",
            "",
            "cast 0",
            true,
        ),
        // CR 602.5, 605.1a: "Activate only as an instant" gives its mana before
        // the cast.
        (
            "0G Think Twice; 0B Lion's Eye Diamond",
            "",
            "mana 1; col U; cast 0",
            false,
        ),
        // CR 611.3a, 700.5, 702.176a: a permanent that only stops being a
        // creature hides no shortage, but may make mana while it is one.
        (
            "0H Grizzly Bears; 0B Forest; 1B Heliod, God of the Sun",
            "",
            "cast 0",
            true,
        ),
        (
            "0H Grizzly Bears; 0B Forest; 0B Heliod, God of the Sun; 0B Cryptolith Rite; 0B Glorious Anthem*2",
            "",
            "cast 0",
            false,
        ),
        (
            "0H Grizzly Bears; 0H Overlord of the Mistmoors; 0B Plains*4; 0B Forest",
            "cast 1; add_cost impending; pay 2..=5; settle_stack; to PostcombatMain",
            "cast 0",
            true,
        ),
        // CR 118.9, 608.2g: the resolving trigger's {1}{U}, not {3}{U}{U}.
        (
            "step=Upkeep; 0L Devastation Tide; 0B Island",
            "to_choice; flag accept; to_choice",
            "cast 0",
            true,
        ),
        (
            "step=Upkeep; 0L Devastation Tide; 0B Island*2",
            "to_choice; flag accept; to_choice",
            "cast 0",
            false,
        ),
    ] {
        let mut g = setup(&cards, &format!("any; {board}"));
        exec(&mut g, steps);
        let d = read(&mut g, 0).decision.unwrap();
        let card = g.handle_for(d.player, g.obj(0)).unwrap();
        let mut offers = (0u32..).zip(&d.candidates).filter(|(_, c)| match c {
            Candidate::CastOption { .. } => true,
            Candidate::Action {
                action:
                    Action::Cast { card: o }
                    | Action::CastBackFace { card: o }
                    | Action::TurnFaceUp { object: o, .. }
                    | Action::UnlockDoor {
                        permanent: o,
                        half: DoorHalf::Right,
                    },
            } => *o == card,
            Candidate::Action {
                action: Action::ActivateAbility { object, .. },
            } => *object == card && take.starts_with("act"),
            _ => false,
        });
        let marked = offers.all(|(i, _)| {
            matches!(&d.mana_hint, Some(ManaHint::ShortCasts { candidates, .. })
                if candidates.contains(&i))
        });
        assert_eq!(marked, short, "{board}");
        exec(&mut g, take);
        let hint = read(&mut g, 0).decision.unwrap().mana_hint;
        let insufficient = short.then_some(ManaHint::Insufficient);
        assert_eq!(hint, insufficient, "{board}");
        assert_recoverable((&g).into());
    }
}

/// CR 602.2h, 603.4: an offer names what its use costs as the board stands: a
/// condition that holds for a trigger on the tap, or for the source's own sacrifice.
#[test]
fn an_offer_names_what_its_use_costs_now() {
    use serde_json::json;
    let cards = [
        record!("b1ee0503-be92-4a06-89cd-5dfa937930d3"),
        record!("bd7accec-ca8a-49c7-9ae4-fe97d99b4a34"),
        record!("0c828f10-4775-492f-9224-1e2814ad2cad"),
    ];
    let hurt = "0H Llanowar Elves; 0B Forest; 0B Overabundance; 0B Barbflare Gremlin";
    let mine = "0H Llanowar Elves; 0H Gemstone Mine";
    let damage = |amount| json!({"effect": "damage", "amount": amount});
    let counters = json!({"effect": "remove_counters"});
    let sacrifice = json!({"effect": "sacrifice", "source": true});
    let used = "mana 1; col B; req; to_main 0";
    for (board, steps, effects) in [
        (hurt, "", json!([damage("1")])),
        (hurt, "atk 3->1; to PostcombatMain", json!([damage("2")])),
        (mine, "land 1; req", json!([counters])),
        (
            mine,
            &format!("land 1; req; {used}; {used}"),
            json!([counters, sacrifice]),
        ),
    ] {
        let mut g = setup(&cards, &format!("any; {board}"));
        exec(&mut g, steps);
        exec(&mut g, "cast 0");
        let view = read(&mut g, 0);
        let Shape::Pay {
            step: PayStep::Produce { sources, .. },
            ..
        } = &view.decision.as_ref().unwrap().shape
        else {
            panic!("expected a payment")
        };
        let named = serde_json::to_value(&sources[0].options[0].effects).unwrap();
        assert_eq!(named, effects, "{board}: {steps}");
    }
}

/// CR 107.4e, 608.2g: the one hybrid outcome a player can pay is named alike
/// for a cast with priority and for one a resolving ability offers.
#[test]
fn the_only_payable_hybrid_outcome_is_named_for_either_cast() {
    use mtg_core::ManaHint;
    let cards = [
        record!("36b67014-0507-4976-ad52-a2a36676197d"),
        record!("11838086-db2f-4588-ae18-4129c9e2b67d"),
    ];
    let board = "0B Swamp*4; 1G Lightning Bolt; 1B Grizzly Bears; 0H Lightning Bolt; \
        0B Toshiro Umezawa; 0B Mountain";
    for (zone, steps) in [
        ("0H", "cast 0"),
        ("0G", "cast 7; t 6; pay 9; choice; t 0; choice; cast 0"),
    ] {
        let mut g = setup(&cards, &format!("any; {zone} Memory Plunder; {board}"));
        exec(&mut g, steps);
        let d = read(&mut g, 0).decision.unwrap();
        let Some(ManaHint::CostOutcomes { short, announce }) = &d.mana_hint else {
            panic!("{zone}: {:?}", d.mana_hint)
        };
        let only = announce.expect("one outcome left");
        assert_eq!((short.len(), short.contains(&only)), (4, false), "{zone}");
        assert_recoverable((&g).into());
        exec(&mut g, "hyb B,B,B,B; t 5; pay 1..=4");
    }
}

/// CR 119.7, 605.3a: a mana ability can end what forbids paying life.
#[test]
fn life_a_mana_ability_opens_is_not_marked_short() {
    use mtg_core::ManaHint;
    let mut g = setup(
        &[
            record!("64cf5d59-7bcd-4b0b-a160-c8468d4c0f60"),
            record!("bcd2f70c-36c2-44b2-9d4b-1000e9bb62b6"),
            record!("1861e642-21d5-4232-89f3-b5557f2946c1"),
        ],
        "any; 0H Vault Skirge; 0B Platinum Emperion; 0B Phyrexian Tower; libs Island*6",
    );
    exec(&mut g, "cast 0");
    let hint = read(&mut g, 0).decision.unwrap().mana_hint;
    let (short, announce) = (vec![], None);
    assert!(hint.is_none_or(|hint| hint == ManaHint::CostOutcomes { short, announce }));
    exec(
        &mut g,
        "hyb life; mana 2.1; pickc 1; pay -; settle; chk zone 0=B; chk life 0=38",
    );
}

/// CR 605.1b, 602.5b, 122.1: a mana trigger, a use each turn and counters left
/// bound the mana: the first card is out of reach, the second takes all of it.
/// CR 611.2b: no payment here ends what either Rubinia stole.
#[test]
fn mana_hints_count_triggers_and_sources_that_stay() {
    use mtg_core::ManaHint;
    let cards = [
        record!("706ae742-1807-44b7-a4fa-f2e26f61519a"),
        record!("72e8d67a-41e6-4074-bcbd-b54ead995237"),
        record!(witness_only "7c699180-d18e-4599-acd1-27b951d82136"),
        record!("bb04f927-0348-4a14-9e74-381f18083f6a"),
        record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f"),
        record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0"),
        record!(witness_only "526cd570-046e-402a-986c-f6ece68eec47"),
        record!("bd3eeaba-964b-49ea-bb11-5875a78b8a4c"),
        record!(witness_only "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
        record!("33de01e9-ce5a-42d4-afcb-343cd54a6d80"),
    ];
    for (board, stages) in [
        (
            "0H Coiling Oracle; 0H Grizzly Bears; 0B Forest*2; 0B Caves of Koilos; 0B Rubinia Soulsinger; 1B Grizzly Bears",
            &[("use 5 t=6", [true, false])][..],
        ),
        (
            "0H Coiling Oracle; 0H Grizzly Bears; 0B Forest*2; 0B Llanowar Elves; 0B Rubinia Soulsinger; \
             1B Rubinia Soulsinger; 1B Grizzly Bears; libs Forest*6",
            &[
                ("to_main 1; use 6 t=4; to_main 0", [true, false]),
                ("use 5 t=7", [true, false]),
            ][..],
        ),
        (
            "0H Coiling Oracle; 0H Grizzly Bears; 0H Wild Growth; 0B Forest*2",
            &[("cast 2; t 3; pay 4; settle_stack", [true, false])],
        ),
        (
            "0H Sweltering Suns; 0H Grizzly Bears; 0H Mana Bloom; 0B Forest*4",
            &[
                ("cast 2; x 2; pay 3..=5; settle_stack", [true, false]),
                ("mana 2; col R; to PostcombatMain", [true, true]),
            ],
        ),
        (
            "0H Thunderbreak Regent; 0H Sweltering Suns; 0H Pentad Prism; 0B Forest*2; 0B Island",
            &[("cast 2; pay 3,5; settle_stack", [true, false])],
        ),
    ] {
        let mut g = setup(&cards, &format!("any; {board}"));
        for (steps, short) in stages {
            exec(&mut g, steps);
            let d = read(&mut g, 0).decision.unwrap();
            let marked = [0, 1].map(|card| {
                let hand = g.handle_for(d.player, g.obj(card)).unwrap();
                let offer = d.candidates.iter().position(|c| {
                    matches!(c, Candidate::Action { action: Action::Cast { card } } if *card == hand)
                });
                let offer = offer.expect("a cast offer") as u32;
                matches!(&d.mana_hint, Some(ManaHint::ShortCasts { candidates, .. })
                    if candidates.contains(&offer))
            });
            assert_eq!(marked, *short, "{board}: {steps}");
        }
        exec(&mut g, "cast 0");
        let hint = read(&mut g, 0).decision.unwrap().mana_hint;
        assert_eq!(hint, Some(ManaHint::Insufficient), "{board}");
        assert_recoverable((&g).into());
    }
}

/// CR 609.4b, 106.1b: while mana is made and while it is spent, the payment
/// names the symbols owed and whether mana of any color or any type pays them.
#[test]
fn both_payment_steps_say_which_mana_may_pay() {
    let cards = [
        record!("6807167a-e290-4259-940e-3cbbfa75d0a1"),
        record!("287aae84-b098-456e-b9cb-8eac51c36360"),
    ];
    let strategy = "step=Untap; 1L Grizzly Bears; 0B Stolen Strategy; 0B Mountain*2";
    let gaze = "1L Grizzly Bears; 0H Lidless Gaze; 0B Mountain*5; 0B Swamp";
    for (board, steps, spend) in [
        (strategy, "to Main; cast 0", "any_color"),
        (gaze, "play 1 pay=4..=7; cast 0", "any_type"),
    ] {
        let mut g = setup(&cards, &format!("any; {board}; libs Island*6"));
        exec(&mut g, &format!("{steps}; mana 2; mana 3"));
        let any = serde_json::json!({"owed": {"generic": "1", "colored": ["G"]}, "spend": spend});
        let made = read(&mut g, 0);
        let undo_on_failure = false;
        let pay = Finish { undo_on_failure };
        answer(&mut g, &made, Answer::Pay { pay });
        for (view, step) in [(made, "produce"), (read(&mut g, 0), "spend")] {
            let shape = serde_json::to_value(view.decision.unwrap().shape).unwrap();
            let said = (&shape["step"]["step"], &shape["any_mana"]);
            assert_eq!(said, (&step.into(), &any));
        }
        assert_recoverable((&g).into());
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

/// CR 107.4b, 601.2h, 702.44a: when nothing reads which color of a land's
/// mana pays generic, one click pays it with the color not otherwise owed.
#[test]
fn one_click_pays_generic_from_a_land_of_two_colors() {
    let fountain = record!("f1750962-a87c-49f6-b731-02ae971ac6ea");
    let mulldrifter = record!("24d0f5e7-0d9e-4b76-900e-a7274e80312d");
    // It asks whether {U} was spent to cast it.
    let ribbons = record!("f074c0d0-8455-484d-ae75-820fdfbc4740");
    for (name, basic, cast, colors) in [
        (
            "Mulldrifter",
            "Island",
            "cast 0; add_cost -",
            &[Color::W][..],
        ),
        ("Ribbons of Night", "Swamp", "cast 0; t 6", &[]),
    ] {
        let board = format!("0H {name}; 0B Hallowed Fountain; 0B {basic}*4; 1B Mulldrifter");
        let mut g = setup(&[mulldrifter, ribbons, fountain], &format!("any; {board}"));
        exec(&mut g, cast);
        let view = read(&mut g, 0);
        let decision = view.decision.as_ref().unwrap();
        let land = g.handle_for(PlayerId(0), g.obj(1)).unwrap();
        let offer = source_index(decision, &land).unwrap();
        let Shape::Pay {
            step: PayStep::Produce { sources, .. },
            ..
        } = &decision.shape
        else {
            panic!("mana to make")
        };
        let offer = sources.iter().find(|s| s.candidate == offer).unwrap();
        let clicked: Vec<_> = (staged(&g, &view, &[], &[], &[]).uses.into_iter())
            .filter(|uses| uses.click.contains(&CostPart::Generic))
            .filter_map(|uses| match uses.mana {
                mtg_core::UsableMana::Step {
                    source,
                    option,
                    output,
                    ..
                } if source == land => {
                    Some(offer.options[option as usize].outputs[output.unwrap() as usize][0])
                }
                _ => None,
            })
            .collect();
        assert_eq!(clicked, colors, "{name}");
    }
}

/// CR 119.4, 605.3a: Auto leaves alone what costs life and doesn't tap; the
/// player picks it again while it still helps.
#[test]
fn a_source_that_costs_life_is_picked_by_hand_and_again() {
    let mut g = setup(
        &[
            record!("826d4279-1576-4898-a1c2-26fd547fb0d0"),
            record!("ab9f03b4-eb67-4709-904d-abf4d491f0ee"),
        ],
        "any; 0B Treasonous Ogre; 0H Ash Zealot",
    );
    exec(&mut g, "cast 1; req");
    assert_no_advice(&g, PlayerId(0));
    let view = read(&mut g, 0);
    let ogre = step(g.handle_for(PlayerId(0), g.obj(0)).unwrap(), 0, Some(0));
    let once = staged(&g, &view, std::slice::from_ref(&ogre), &[], &[]);
    assert!(!once.paid.covered && once.uses.iter().any(|open| !open.pays.is_empty()));
    let twice = staged(&g, &view, &[ogre.clone(), ogre], &[], &[]);
    assert!(twice.paid.covered);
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
