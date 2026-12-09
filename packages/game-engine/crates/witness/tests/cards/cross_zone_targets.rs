//! CR 109.2b, 115.2b, 400.7 and 608.2b: one announced target can be
//! a spell or a permanent, with the chosen branch fixed by its incarnation.
//!
//! CAP-61 cell 1: a resolved colour change reaches a spell (CR 611.2c, 109.2b) and
//! continues on the permanent it becomes (CR 400.7a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const VENSER: &str = record!("0f41cefc-d6ff-4db7-ba35-502b7e081de1");
const UNSUBSTANTIATE: &str = record!("c387f46f-ad91-4964-8dc6-acefe537fe3c");
const REPRIEVE: &str = record!("f0449cbd-855c-4c20-a1f5-f76a395d8d39");
const VERDICT: &str = record!("0230de18-8d15-4cfa-9d42-7ccddd9f9570");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const CAVERN: &str = record!("3763de30-28e1-4689-a71c-07d2fea3a466");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
/// "Target spell or permanent becomes red."
const CHAOSLACE: &str = record!("08842aa3-f923-46e9-a106-f542331e9cc1");
/// "{T}: Target spell becomes colorless." / "{T}: Target permanent becomes
/// colorless until end of turn."
const ERSATZ_GNOMES: &str = record!("ea016b84-7f77-42e7-bd14-2e62a1e35f3b");
/// "Protection from red"
const CRIMSON_ACOLYTE: &str = record!("969626f0-19d9-47ae-8766-4d59269e389c");
/// "{T}: Target instant or sorcery spell becomes the color of your choice."
const VODALIAN_MYSTIC: &str = record!("c7feecf0-5229-4c12-806a-16c9ab38e147");
/// "Protection from blue"
const GOBLIN_PILEDRIVER: &str = record!("4d74d12b-1ffb-482f-8bac-635a8d4d32e9");
/// "Counter target blue spell."
const GAINSAY: &str = record!("5115eb6b-efae-4561-912a-f7909cc75775");
/// "{1}{U}: Target spell or permanent becomes the color of your choice until
/// end of turn."
const BLIND_SEER: &str = record!("f905b72d-734a-44e8-b118-c8de889994a9");
/// "{1}: Target spell or permanent becomes white until end of turn."
const EIGHT_AND_A_HALF_TAILS: &str = record!("01c8d29f-4924-4d55-80bc-0c0c06bcb733");
const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn zone(game: &Game, card: u32) -> Option<Zone> {
    game.object_id(CardId(card))
        .and_then(|object| game.zone(object))
}

fn top(game: &Game) -> StackId {
    game.state.rules.stack.last().unwrap().id
}

fn pick(game: &mut Game, request: &Decision<Rules>, candidate: Candidate<Rules>) {
    let answer = request
        .pick_one(&candidate)
        .unwrap_or_else(|_| panic!("{candidate:?} was missing from {request:?}"));
    game.reply(request, answer);
}

fn cast_target(game: &mut Game, card: u32, candidate: Candidate<Rules>, payment: &[u32]) {
    Driver::cast(game, CardId(card));
    let request = Driver::request(game, 1);
    assert!(
        matches!(request.reason, Reason::Targets { .. }),
        "{request:?}"
    );
    pick(game, &request, candidate);
    Driver::pay(game, payment);
}

fn priority(game: &mut Game, seat: PlayerId) -> Decision<Rules> {
    for _ in game.live_players() {
        let request = Driver::request(game, 1);
        assert_eq!(request.reason, Reason::Priority);
        if request.player == seat {
            return request;
        }
        exec(game, "pass");
    }
    panic!("seat {seat:?} did not receive priority");
}

fn resolve_top(game: &mut Game, quantum: u64) -> Decision<Rules> {
    let resolving = top(game);
    for _ in 0..=game.live_players().len() {
        let request = Driver::request(game, quantum);
        if request.reason != Reason::Priority
            || game
                .state
                .rules
                .stack
                .last()
                .is_none_or(|entry| entry.id != resolving)
        {
            return request;
        }
        exec(game, "pass");
    }
    panic!("stack item {resolving:?} did not resolve");
}

fn check_stack_label(game: &Game, request: &Decision<Rules>, stack: StackId, label: &str) {
    let index = request.index(&Candidate::Stack { stack }).unwrap() as usize;
    let seen = super::checked_decision_labels(game, request);
    let Candidate::Stack { stack } = &seen.decision.unwrap().candidates[index] else {
        panic!("stack target projected without its candidate tag");
    };
    assert!(
        seen.view
            .stack
            .iter()
            .any(|card| card.handle.as_ref() == Some(stack))
    );
    assert_eq!(seen.decision_context.unwrap().candidates[index].text, label);
}

#[test]
fn venser_targets_its_own_source_a_noncreature_and_an_uncounterable_spell() {
    let mut g = setup(
        &[VENSER, VERDICT],
        "any; profile=cross-zone-targets; unstarted; 1H Venser, Shaper Savant; 0H Supreme Verdict; 0>1B Sol Ring; 0B Plains*2; 0B Island*2; 1B Island*4; libs Forest*6",
    );
    exec(&mut g, "cast 1; pay 3,4,5,6");
    let verdict = top(&g);
    priority(&mut g, P1);
    exec(&mut g, "cast 0; pay 7,8,9,10");

    let request = resolve_top(&mut g, 1);
    assert!(matches!(request.reason, Reason::Targets { .. }));
    assert_eq!(request.player, P1);
    let ring = g.obj(2);
    let venser = g.obj(0);
    assert_eq!(request.candidates.len(), 11);
    let choices = [
        (Candidate::Stack { stack: verdict }, 1, P0),
        (Candidate::Object { object: ring }, 2, P0),
        (Candidate::Object { object: venser }, 0, P1),
    ];
    check_stack_label(&g, &request, verdict, "Supreme Verdict");
    assert_recoverable((&g).into());
    let pending = g.snapshot().unwrap();
    for (candidate, card, owner) in choices {
        let mut fork = restore_snapshot(&g, &pending);
        let request = fork.req();
        pick(&mut fork, &request, candidate);
        assert_eq!(Driver::request(&mut fork, 1).reason, Reason::Priority);
        assert_recoverable((&fork).into());
        let after = resolve_top(&mut fork, u64::MAX);
        assert_eq!(after.reason, Reason::Priority);
        assert_eq!(after.player, P0);
        assert_eq!(zone(&fork, card), Some(Zone::Hand { owner }));
        assert_eq!(fork.state.rules.stack.len(), usize::from(card != 1));
        assert_recoverable((&fork).into());
    }
}

#[test]
fn reprieve_draws_only_after_a_legal_target_resolves() {
    for counter_first in [false, true] {
        let mut g = setup(
            &[REPRIEVE, THINK_TWICE, COUNTERSPELL],
            "any; profile=cross-zone-targets; unstarted; 0H Think Twice; 1H Reprieve; 0H Counterspell; 0B Island*4; 1B Plains*2; libs Forest*6",
        );
        exec(&mut g, "cast 0; pay 3,4");
        let spell = top(&g);
        priority(&mut g, P1);
        cast_target(&mut g, 1, Candidate::Stack { stack: spell }, &[7, 8]);
        if counter_first {
            priority(&mut g, P0);
            cast_target(&mut g, 2, Candidate::Stack { stack: spell }, &[5, 6]);
            assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        }
        assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        assert_eq!(
            zone(&g, 0),
            Some(if counter_first {
                Zone::Graveyard { owner: P0 }
            } else {
                Zone::Hand { owner: P0 }
            })
        );
        assert_eq!(g.hand_cards(P1.0).len(), usize::from(!counter_first));
        assert_recoverable((&g).into());
    }
}

#[test]
fn each_mixed_branch_offers_the_commanders_owner_the_hand_replacement() {
    for on_stack in [false, true] {
        for quantum in [1, u64::MAX] {
            let placement = if on_stack { "H" } else { "B" };
            let mut g = setup(
                &[UNSUBSTANTIATE],
                &format!(
                    "any; profile=cross-zone-targets; unstarted; 1H Unsubstantiate; 0{placement}! Isamaru, Hound of Konda; 0B Plains; 1B Island*2; libs Forest*6"
                ),
            );
            let candidate = if on_stack {
                exec(&mut g, "cast 1; pay 2");
                Candidate::Stack { stack: top(&g) }
            } else {
                Candidate::Object { object: g.obj(1) }
            };
            priority(&mut g, P1);
            cast_target(&mut g, 0, candidate, &[3, 4]);
            let request = resolve_top(&mut g, quantum);
            assert_eq!(request.player, P0);
            assert!(matches!(
                request.reason,
                Reason::CommanderReturn {
                    destination: Zone::Hand { owner: P0 },
                    ..
                }
            ));
            assert_recoverable((&g).into());
            let pending = g.snapshot().unwrap();
            for (flag, destination) in [
                (Flag::Destination, Zone::Hand { owner: P0 }),
                (Flag::CommandZone, Zone::Command { owner: P0 }),
            ] {
                let mut fork = restore_snapshot(&g, &pending);
                let restored = Driver::request(&mut fork, quantum);
                assert_eq!(restored, request);
                fork.actual_journal = Some(Box::default());
                pick(&mut fork, &restored, Candidate::Flag { flag });
                assert_eq!(Driver::request(&mut fork, quantum).reason, Reason::Priority);
                assert_eq!(zone(&fork, 1), Some(destination));
                let journal = fork.actual_journal.as_ref().unwrap();
                assert_eq!(
                    journal
                        .actuals
                        .iter()
                        .filter(|actual| {
                            actual
                                .zone_change()
                                .is_some_and(|movement| movement.previous.card == CardId(1))
                        })
                        .count(),
                    1
                );
                assert!(fork.state.rules.stack.is_empty());
                assert_recoverable((&fork).into());
            }
        }
    }
}

#[test]
fn a_face_down_spell_has_a_permitted_handle_and_is_revealed_on_return() {
    let mut g = setup(
        &[UNSUBSTANTIATE, CAVERN],
        "any; profile=cross-zone-targets; unstarted; 0H Zoetic Cavern; 1H Unsubstantiate; 0B Island*3; 1B Island*2; 0H Sol Ring; libs Forest*6",
    );
    exec(&mut g, "cast_down 0; pay 2,3,4");
    let spell = top(&g);
    priority(&mut g, P1);
    exec(&mut g, "cast 1");
    let d = Driver::request(&mut g, 1);
    check_stack_label(&g, &d, spell, "Face-down spell");
    assert!(g.observe_seat(P1.0).view.known_searched_hand.is_empty());
    pick(&mut g, &d, Candidate::Stack { stack: spell });
    exec(&mut g, "pay 5,6");
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    let oracle_id = "3763de30-28e1-4689-a71c-07d2fea3a466";
    check(&g, "zone 0=H0; face_down 0=n");
    for viewer in g.live_players() {
        let seen = g.observe_seat(viewer.0);
        assert_eq!(seen.view.known_searched_hand, [(P0, oracle_id.to_owned())]);
        assert_eq!(
            seen.view
                .objects
                .iter()
                .any(|r| r.oracle_id == oracle_id && r.zone == Zone::Hand { owner: P0 }),
            viewer == P0
        );
    }
    assert_recoverable((&g).into());
}

#[test]
fn a_copied_mixed_slot_can_retarget_into_either_branch() {
    for original_is_stack in [false, true] {
        let mut g = setup(
            &[UNSUBSTANTIATE, THINK_TWICE, TWINCAST],
            "any; profile=cross-zone-targets; unstarted; 0H Think Twice; 0H Twincast; 1H Unsubstantiate; 0B Grizzly Bears; 0B Sol Ring; 0B Island*4; 1B Island*2; libs Forest*6",
        );
        exec(&mut g, "cast 0; pay 5,6");
        let spell = top(&g);
        let bears = g.obj(3);
        priority(&mut g, P1);
        let (before, after) = if original_is_stack {
            (
                Candidate::Stack { stack: spell },
                Candidate::Object { object: bears },
            )
        } else {
            (
                Candidate::Object { object: bears },
                Candidate::Stack { stack: spell },
            )
        };
        cast_target(&mut g, 2, before, &[9, 10]);
        let original = top(&g);
        priority(&mut g, P0);
        cast_target(&mut g, 1, Candidate::Stack { stack: original }, &[7, 8]);
        let d = resolve_top(&mut g, 1);
        assert_eq!(d.reason, Reason::ResolveEntityChoice);
        assert!(d.index(&Candidate::Stack { stack: original }).is_some());
        assert_eq!(
            d.index(&Candidate::Object { object: bears }).is_some(),
            original_is_stack
        );
        assert!(d.index(&Candidate::Object { object: g.obj(4) }).is_none());
        assert_recoverable((&g).into());
        for (after, bounced) in [
            (after, if original_is_stack { 3 } else { 0 }),
            (Candidate::Stack { stack: original }, 2),
        ] {
            let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
            let request = Driver::request(&mut g, 1);
            assert_eq!(request, d);
            pick(&mut g, &request, after);
            assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
            check(&g, "stack=3");
            assert_recoverable((&g).into());
            assert_eq!(resolve_top(&mut g, u64::MAX).reason, Reason::Priority);
            assert_eq!(
                zone(&g, bounced),
                Some(Zone::Hand {
                    owner: if bounced == 2 { P1 } else { P0 },
                })
            );
            assert_recoverable((&g).into());
        }
    }
}

/// Chaoslace makes a blue spell red, so the creature it targets has
/// protection from it and it doesn't resolve (CR 702.16b, 608.2b). Ersatz
/// Gnomes makes a creature spell and an enchantment spell colourless, and
/// each permanent enters colourless (CR 400.7a). Other seats see the
/// changed spell. Vodalian Mystic makes a red instant blue, so a creature
/// with protection from blue has protection from it, and a spell that
/// counters a blue spell can target it.
#[test]
fn a_spell_keeps_a_colour_change() {
    let mut g = setup(
        &[CHAOSLACE, ERSATZ_GNOMES, CRIMSON_ACOLYTE],
        "any; profile=cross-zone-targets; unstarted; 0H Unsummon; 1H Chaoslace; 1B Crimson Acolyte; 0H Grizzly Bears; 0H Glorious Anthem; 0B Ersatz Gnomes*2; 0B Island; 0B Forest*2; 0B Plains*3; 1B Mountain; libs Forest*6",
    );
    let colors = |g: &Game, card: u32| g.characteristics(g.obj(card)).unwrap().colors;
    let acolyte = g.obj(2);

    cast_target(&mut g, 0, Candidate::Object { object: acolyte }, &[7]);
    let unsummon = top(&g);
    priority(&mut g, P1);
    cast_target(&mut g, 1, Candidate::Stack { stack: unsummon }, &[13]);
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    assert_eq!(colors(&g, 0), [Color::R]);
    let seen = g.observe_seat(P1.0);
    let spell = seen
        .view
        .objects
        .iter()
        .find(|o| o.zone == Zone::Stack)
        .unwrap();
    assert_eq!(spell.characteristics.as_ref().unwrap().colors, [Color::R]);
    assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
    check(&g, "zone 0=G0; zone 2=B");

    for (card, printed, gnomes, payment) in [
        (3, Color::G, 5, &[8, 9][..]),
        (4, Color::W, 6, &[10, 11, 12][..]),
    ] {
        Driver::cast(&mut g, CardId(card));
        Driver::pay(&mut g, payment);
        let stack = top(&g);
        let spell = g.obj(card);
        let gnomes = g.obj(gnomes);
        assert_eq!(colors(&g, card), [printed]);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: gnomes,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        let request = Driver::request(&mut g, 1);
        pick(&mut g, &request, Candidate::Stack { stack });
        assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        assert_eq!(colors(&g, card), []);
        assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        assert_eq!(zone(&g, card), Some(Zone::Battlefield));
        assert_ne!(g.obj(card), spell);
        assert_eq!(colors(&g, card), []);
    }
    assert_recoverable((&g).into());

    let mut g = setup(
        &[VODALIAN_MYSTIC, GOBLIN_PILEDRIVER, GAINSAY],
        "any; profile=cross-zone-targets; unstarted; 0H Lightning Bolt; 0B Vodalian Mystic; 1B Goblin Piledriver; 1H Gainsay; 0B Mountain; 1B Island*2; libs Forest*6",
    );
    let piledriver = g.obj(2);
    cast_target(&mut g, 0, Candidate::Object { object: piledriver }, &[4]);
    let bolt = top(&g);
    let mystic = g.obj(1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: mystic,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let request = Driver::request(&mut g, 1);
    pick(&mut g, &request, Candidate::Stack { stack: bolt });
    let request = resolve_top(&mut g, 1);
    pick(&mut g, &request, Candidate::Color { color: Color::U });
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    assert_eq!(colors(&g, 0), [Color::U]);
    let pending = g.snapshot().unwrap();
    for counter in [false, true] {
        let mut g = restore_snapshot(&g, &pending);
        if counter {
            priority(&mut g, P1);
            cast_target(&mut g, 3, Candidate::Stack { stack: bolt }, &[5, 6]);
        }
        assert_eq!(resolve_top(&mut g, 1).reason, Reason::Priority);
        assert!(g.state.rules.stack.is_empty());
        check(&g, "zone 0=G0; zone 2=B");
    }
}

/// CR 602.2b, 601.2c: an activated ability targets a spell or a permanent
/// as a spell does.
#[test]
fn an_activated_ability_targets_a_spell_or_permanent() {
    let open = setup(
        &[BLIND_SEER, EIGHT_AND_A_HALF_TAILS, CRIMSON_ACOLYTE],
        "any; profile=cross-zone-targets; unstarted; 0B Blind Seer; 0B Eight-and-a-Half-Tails; 0H Grizzly Bears; 1B Crimson Acolyte; 0B Island; 0B Forest*2; 0B Plains; libs Forest*6",
    );
    for (ability, pay, choose, color) in [("0", "4,7", true, "B"), ("1.1", "7", false, "W")] {
        for (spell, target, card) in [(true, "s0", 2), (false, "3", 3)] {
            let mut g = open.fork();
            if spell {
                exec(&mut g, "cast 2; pay 5,6");
            }
            exec(&mut g, &format!("act {ability}"));
            let request = Driver::request(&mut g, 1);
            assert!(
                matches!(request.reason, Reason::Targets { .. }),
                "{ability}, {target}"
            );
            exec(&mut g, &format!("t {target}; pay {pay}"));
            resolve_top(&mut g, 1);
            if choose {
                exec(&mut g, "col B");
            }
            assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
            check(&g, &format!("col {card}={color}"));
            if spell && choose {
                assert_recoverable((&g).into());
            }
        }
    }
}
