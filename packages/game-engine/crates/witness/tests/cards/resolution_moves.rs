//! Resolution moves from hand/graveyard: privacy, commander return, up-to-N, Aura entry
//! attachment, and seeded random selection (rejecting forged player choices).
//! CR 110.2, 115.10, 303.4f, 400.7, 401.2, 402.3, 608.2c-d, 903.9b.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const GROWTH_SPIRAL: &str = record!("34bcc217-dd91-45a0-90d7-a94d02f1f317");
const GRAPPLE_WITH_THE_PAST: &str = record!("d14c633d-977a-4f78-85c2-88582b3c3670");
const ANOTHER_CHANCE: &str = record!("df9cdc11-cb92-46ce-a83d-eb26e3cd004a");
const HAUNTED_FENGRAF: &str = record!("7c6143f3-ad2c-4d7f-9041-aa59f01d8fb7");
const KONA: &str = record!("76372327-41ec-4516-abff-3b612e073629");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const SEED_OF_HOPE: &str = record!("863d6607-912b-4186-9874-87d5473ec481");
const VOIDMAGE: &str = record!("d9fabfa8-b930-428d-af4e-640fb310a5b2");
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const TINKERER: &str = record!("0afc2d2f-4fdb-440f-9c35-45bf103c0437");
const REST_IN_PEACE: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");

fn card_choice(g: &mut Game, offered: &[u32], min: u32, max: u32) {
    let d = g.next_choice();
    assert!(d.player == PlayerId(0) && d.reason == Reason::ResolveCardChoice);
    let mut objs: Vec<_> = offered.iter().map(|&id| g.obj(id)).collect();
    objs.sort_by_cached_key(|o| g.handle_for(d.player, *o).unwrap());
    assert_eq!(
        d.candidates,
        objs.into_iter()
            .map(|object| Candidate::Object { object })
            .collect::<Vec<_>>()
    );
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    assert!(
        (slots.len(), slots[0].min, slots[0].max) == (1, min, max)
            && g.observe_seat(1).decision.is_none()
    );
    assert!(
        g.observe_seat(0)
            .view
            .objects
            .iter()
            .all(|o| !matches!(o.zone, Zone::Library { .. }))
    );
    assert_restorable(g);
}

/// CR 303.4f, 400.7, 402.3, 608.2c-d, 903.9b: Growth Spiral (put/decline + hidden-hand privacy),
/// Grapple with the Past, Another Chance, Kona Aura entry, and Haunted Fengraf random return + forgery.
#[test]
fn resolution_moves_privacy_commander_aura_and_random_selection() {
    // Growth Spiral: put Forest, decline Forest, decline Bolt; seat 1 view identical across both declines.
    let mut g = setup(
        &[GROWTH_SPIRAL],
        "seed=11; empty; 0H Growth Spiral; 0B Forest; 0B Island; 0H Forest; 0H Grizzly Bears; 0L Grizzly Bears; 1L Island",
    );
    exec(&mut g, "play 0 pay=1,2 prio");
    card_choice(&mut g, &[3], 0, 1);
    check(&g, "zone 5=H0");
    exec(&mut g, "pickc 3; settle");
    check(&g, "zone 3=B; tap 3=n; ctrl 3=0; zone 4=H0");

    let views: Vec<_> = [("Forest", &[3u32][..]), ("Lightning Bolt", &[][..])].into_iter().map(|(hidden, off)| {
        let mut g = setup(&[GROWTH_SPIRAL], &format!("seed=11; empty; 0H Growth Spiral; 0B Forest; 0B Island; 0H {hidden}; 0H Grizzly Bears; 0L Grizzly Bears; 1L Island"));
        exec(&mut g, "play 0 pay=1,2 prio");
        card_choice(&mut g, off, 0, u32::from(!off.is_empty()));
        let w = serde_json::to_string(&g.observe_seat(1)).unwrap();
        exec(&mut g, "recover; pick -; settle");
        check(&g, "zone 3=H0");
        (w, serde_json::to_string(&g.observe_seat(1)).unwrap())
    }).collect();
    assert_eq!(views[0], views[1]);

    // Grapple with the Past: mills 3 (instant excluded), optional return, CommanderReturn on Isamaru.
    for (cmd, expect) in [
        (
            "pick -; settle",
            "zone 3=G0; zone 4=G0; zone 5=G0; zone 6=G0",
        ),
        (
            "pickc 4; settle",
            "zone 3=G0; zone 4=H0; zone 5=G0; zone 6=G0",
        ),
        (
            "pickc 6; choice; restore; flag cmd; settle",
            "zone 3=G0; zone 4=G0; zone 5=G0; zone 6=C0",
        ),
    ] {
        let mut g = setup(
            &[GRAPPLE_WITH_THE_PAST],
            "seed=11; empty; 0H Grapple with the Past; 0B Forest*2; 0L Lightning Bolt; 0L Grizzly Bears; 0L Forest; 0G! Isamaru, Hound of Konda; 1L Island",
        );
        exec(&mut g, "play 0 pay=1,2 prio");
        card_choice(&mut g, &[4, 5, 6], 0, 1);
        check(&g, "zone 3=G0");
        exec(&mut g, &format!("recover; {cmd}"));
        check(&g, expect);
    }

    // Seed of Hope: one pick among only the milled cards, not the Bears already there,
    // in whichever public zone each reached (Rest in Peace exiles them, CR 614.1a).
    for (rip, milled) in [("", "G0"), ("; 0B Rest in Peace", "E")] {
        let mut g = setup(
            &[SEED_OF_HOPE, REST_IN_PEACE],
            &format!(
                "seed=11; empty; 0H Seed of Hope; 0B Forest; 0G Grizzly Bears; 0L Forest; 0L Island; 1L Island{rip}"
            ),
        );
        exec(&mut g, "play 0 pay=1 prio; choice");
        check(
            &g,
            "reason=0:ResolveEntityChoice; offer_objs=4,3; offer_slot 0=0..1; prompt 0=Put a card into hand",
        );
        exec(&mut g, "pickc 4; settle");
        check(
            &g,
            &format!("zone 2=G0; zone 3={milled}; zone 4=H0; life 0=42"),
        );
    }

    // Another Chance: decline mill, return 2 / 1 / 0 creatures (Forest excluded).
    for (picks, expect) in [
        (
            "pickc 4,6",
            "zone 4=H0; zone 5=G0; zone 6=H0; zone 7=G0; zone 8=L0",
        ),
        (
            "pickc 5",
            "zone 4=G0; zone 5=H0; zone 6=G0; zone 7=G0; zone 8=L0",
        ),
        (
            "pick -",
            "zone 4=G0; zone 5=G0; zone 6=G0; zone 7=G0; zone 8=L0",
        ),
    ] {
        let mut g = setup(
            &[ANOTHER_CHANCE],
            "seed=11; empty; 0H Another Chance; 0B Swamp*3; 0G Grizzly Bears; 0G Colossal Dreadmaw; 0G Typhoid Rats; 0G Forest; 0L Island*3; 1L Island",
        );
        exec(&mut g, "play 0 pay=1,2,3 prio; choice; flag decline");
        card_choice(&mut g, &[4, 5, 6], 0, 2);
        exec(&mut g, &format!("{picks}; settle"));
        check(&g, expect);
    }

    // Kona puts Pacifism onto opponent's Bears via EntryAttachment (new incarnation + trace).
    let mut g = setup(
        &[KONA, PACIFISM],
        "seed=11; step=BeginCombat; empty; 0B Kona, Rescue Beastie; 0H Pacifism; 0H Grizzly Bears; 0H Lightning Bolt; 1B Grizzly Bears; 0L Island; 1L Island",
    );
    exec(&mut g, "atk 0->1; blk -");
    let (kona, pac, bears) = (g.obj(0), g.obj(1), g.obj(4));
    card_choice(&mut g, &[1, 2], 0, 1);
    check(&g, "step=Main2");
    exec(&mut g, "pickc 1");
    let d = g.next_choice();
    assert!(d.player == PlayerId(0) && d.reason == Reason::EntryAttachment);
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!()
    };
    assert_eq!(
        slots[0].subject.map(|i| d.candidates[i as usize].clone()),
        Some(Candidate::Object { object: pac })
    );
    assert_eq!(
        slots[0]
            .allowed
            .iter()
            .map(|&i| d.candidates[i as usize].clone())
            .collect::<Vec<_>>(),
        [kona, bears].map(|object| Candidate::Object { object })
    );
    exec(&mut g, "restore; pickc 4; settle");
    assert_ne!(g.obj(1), pac);
    check(&g, "zone 1=B; ctrl 1=0; attach 1=4; zone 2=H0");
    assert!(g.trace().occurrences().any(|e| matches!(e, OccurrenceResult { actual: EventFacts { movement: Some(m), attachment: Some(AttachmentChange { target: Some(t), .. }), .. }, .. } if m.previous == pac && m.from == Zone::Hand { owner: PlayerId(0) } && *t == AttachmentHost::Object(bears))));

    // Haunted Fengraf: 1 random ordinal for 2 creatures, 0 for 1; forged player choice rejected.
    for (second, creatures) in [("Typhoid Rats", &[4u32, 5][..]), ("Forest", &[4][..])] {
        let mut g = setup(
            &[HAUNTED_FENGRAF],
            &format!(
                "seed=11; empty; 0B Haunted Fengraf; 0B Forest*3; 0G Grizzly Bears; 0G {second}; 0G Lightning Bolt; 0L Island; 1L Island"
            ),
        );
        let before = g
            .state
            .rules
            .match_state
            .as_ref()
            .unwrap()
            .random
            .seat_random[0];
        exec(&mut g, "use 0 pay=1,2,3 check");
        let cnt = |ids: &[u32]| {
            ids.iter()
                .filter(|&&c| g.card_zone(c) == Some(Zone::Hand { owner: PlayerId(0) }))
                .count()
        };
        assert_eq!((cnt(creatures), cnt(&[0, 4, 5, 6])), (1, 1));
        assert_eq!(
            g.state
                .rules
                .match_state
                .as_ref()
                .unwrap()
                .random
                .seat_random[0]
                - before,
            u64::from(creatures.len() > 1)
        );
    }
    let mut g = setup(
        &[HAUNTED_FENGRAF],
        "seed=11; empty; 0B Haunted Fengraf; 0B Forest*3; 0G Grizzly Bears; 0G Typhoid Rats; 0L Island; 1L Island",
    );
    exec(&mut g, "use 0 pay=1,2,3 prio");
    crate::pause_at_random_pick(&mut g);
    let mut enc = serde_json::to_value(&g.state.rules.frame).unwrap();
    let orig = g.state.rules.frame.clone();
    let pool = enc["task"]["stage"]["pool"]["objects"].clone();
    enc["task"]["stage"] = serde_json::json!({"stage": "choose", "chooser": PlayerId(0), "remaining": pool, "minimum": 1, "maximum": 1});
    g.state.rules.frame = serde_json::from_value(enc).unwrap();
    assert_eq!(g.validate_state().unwrap_err(), "invalid kernel suspension");
    g.state.rules.frame = orig;
    exec(&mut g, "settle");
    assert_eq!(
        [4, 5]
            .iter()
            .filter(|&&c| g.card_zone(c) == Some(Zone::Hand { owner: PlayerId(0) }))
            .count(),
        1
    );
}

/// CR 708.5, 707.2: a question names the card it moves only to a player who
/// may see it; a button names both steps of its effect.
#[test]
fn questions_and_buttons_name_what_they_do() {
    let prompt = |g: &Game| g.observe_seat(0).decision_context.unwrap().prompt;
    for (name, down) in [("Grizzly Bears", ""), ("Thelonite Hermit", "_down")] {
        let mut g = setup(
            &[VOIDMAGE, HERMIT],
            &format!("any; 1H {name}; 1B Forest*3; 0H Separatist Voidmage; 0B Island*4"),
        );
        exec(
            &mut g,
            &format!(
                "to_main 1; cast{down} 0; pay; settle_stack; to_main 0; play 4 pay=5..=8 prio; choice; t 0; choice"
            ),
        );
        check(&g, "reason=0:OptionalEffect");
        assert_eq!(prompt(&g).contains(name), down.is_empty());
    }

    // CR 115.1: which target it taps, itself too.
    for (target, name) in [(3, "Grizzly Bears"), (0, "Leonin Snarecaster")] {
        let mut g = setup(
            &[record!("75f269df-ee49-44db-b256-4d005e3022fb")],
            "any; 0H Leonin Snarecaster; 0B Plains*2; 1B Grizzly Bears",
        );
        exec(
            &mut g,
            &format!("play 0 pay=1,2 prio; choice; t {target}; choice"),
        );
        assert!(prompt(&g).contains(name));
    }

    let mut g = setup(
        &[TINKERER],
        "any; 0B Goblin Tinkerer; 0B Mountain; 1B Sol Ring",
    );
    g.req();
    let labels = g.observe_seat(0).decision_context.unwrap().candidates;
    let both = |text: &str| text.contains("Destroy") && text.contains("damage");
    assert!(labels.iter().any(|label| both(&label.text)));
}

/// CR 400.7j, 608.2c: cards an earlier step moved are found where it put them.
#[test]
fn cards_an_earlier_step_moved_move_again() {
    run_cases(&[
        (
            "every Elf card among the milled ones goes to the hand, and no other Elf",
            &[record!("77c97dad-17cc-4a28-a48b-907c044d9034")],
            "empty; 0H Cantankerous Keepers; 0B Forest*6; 0G Llanowar Elves; 0L Grizzly Bears; 0L Llanowar Elves*2; 0L Forest; 0L Llanowar Elves",
            "cast 0; pay 1..=6; settle",
            "zone 7=G0; zone 8=G0; zone 9=H0; zone 10=H0; zone 11=G0; zone 12=L0",
        ),
        (
            "a land card an opponent discarded enters under your control",
            &[record!("5d32dbf3-c157-4543-8813-da88f463de0e")],
            "empty; 0H Mind Roots; 0B Forest*2; 0B Swamp; 1H Forest; 1H Grizzly Bears",
            "cast 0; t p1; pay 1..=3; choice; chk offer_objs=4; pickc 4; settle",
            "zone 4=B; ctrl 4=0; tap 4=y; zone 5=G1",
        ),
    ]);
}
