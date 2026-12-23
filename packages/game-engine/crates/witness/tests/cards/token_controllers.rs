//! Derived token controllers: destroyed-creature LKI, damaged player, live controller change in
//! response, and batched multi-opponent creation. CR 111.1-2, 510.2, 603.2, 608.2b/f/h.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

const GENESIS_CHAMBER: &str = record!("150ab025-5cc3-4468-a724-bbba8838445d");
pub(crate) const ACT_OF_AGGRESSION: &str = record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c");
const SLAUGHTER_SPECIALIST: &str = record!("ab431f93-73bb-49d9-9321-a0712f096ed7");
const VARCHILD: &str = record!("26ae37ab-91f8-4113-beb0-1154f9b62d28");
const TRANSMOGRIFYING_WAND: &str = record!("921345ce-2eaf-4b95-b65d-1c27204665ed");
const TEMPTING_CONTRACT: &str = record!("cc4f1023-09e4-4f27-8712-be72e9694a80");

/// Cast Act of Aggression (`card`) on `object`, paying {R} for each Phyrexian symbol with `lands`.
pub(crate) fn aggression(g: &mut Game, card: u32, object: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    loop {
        let d = g.req();
        let answer = match d.reason {
            Reason::ManaCostChoices => {
                let red = HybridPayment::Mana(Color::R);
                d.pick_one(&mtg_witness::outcome(&[red, red])).unwrap()
            }
            Reason::Targets { .. } => d.pick_one(&Candidate::Object { object }).unwrap(),
            _ => break,
        };
        g.reply(&d, answer);
    }
    Driver::pay(g, lands);
}

#[test]
fn token_controllers_lki_damage_theft_and_batches() {
    // Transmogrifying Wand: rejects noncreature land; destroyed Bears gives P1 Ox via LKI; Unsummon fizzles.
    for bounce in [false, true] {
        let mut g = setup(
            &[TRANSMOGRIFYING_WAND],
            "any; seed=11; 0H Transmogrifying Wand; 0H Unsummon; 1B Grizzly Bears; 0B Island*5; libs Island*6",
        );
        exec(
            &mut g,
            "play 0 pay=3,4,5 check; act 0; chk no_offer=6; t 2; pay 6",
        );
        if bounce {
            exec(&mut g, "play 1 t=2 pay=7 prio");
        }
        exec(&mut g, "settle");
        check(
            &g,
            if bounce {
                "zone 2=H1; tok 0:Ox Token=0; tok 1:Ox Token=0"
            } else {
                "zone 2=G1; tok 0:Ox Token=0; tok 1:Ox Token=1"
            },
        );
    }

    // Varchild deals 3 combat damage to P1 -> P1 creates 3 Survivor tokens, P0 creates 0.
    run(
        &[VARCHILD],
        "any; seed=11; 0B Varchild, Betrayer of Kjeldor; libs Island*6",
        "atk 0->1; blk -; to Main2",
        "step=Main2; tok 1:Survivor Token=3; tok 0:Survivor Token=0",
    );

    // Genesis Chamber: current controller of entered Bears (changed by Act of Aggression) gets the Myr.
    for steal in [false, true] {
        let mut g = setup(
            &[GENESIS_CHAMBER, ACT_OF_AGGRESSION],
            "any; seed=11; 1B Genesis Chamber; 0H Grizzly Bears; 0B Forest*2; \
             1H Act of Aggression; 1B Mountain*5; libs Island*6",
        );
        exec(&mut g, "play 1 pay=2,3 prio");
        g.pass_until(|g, d| {
            d.player == PlayerId(1)
                && g.card_zone(1) == Some(Zone::Battlefield)
                && !g.state.rules.stack.is_empty()
        });
        if steal {
            let bears = g.obj(1);
            aggression(&mut g, 4, bears, &[5, 6, 7, 8, 9]);
        }
        exec(&mut g, "settle");
        assert_eq!(g.state.rules.cards[&CardId(1)].owner, PlayerId(0));
        check(
            &g,
            if steal {
                "ctrl 1=1; tok 1:Myr Token=1; tok 0:Myr Token=0"
            } else {
                "ctrl 1=0; tok 0:Myr Token=1; tok 1:Myr Token=0"
            },
        );
    }

    // Tempting Contract: opponents answer in APNAP order; a yes-sayer who concedes creates nothing
    // and is not counted (CR 101.4, 800.4a); the yes-sayers create at once (CR 608.2f).
    let mut g = setup(
        &[TEMPTING_CONTRACT],
        "any; 1B Tempting Contract; libs Island*6",
    );
    exec(&mut g, "to_choice; chk prompt 2=Create a token?");
    let handle = g.observe_seat(1).view.stack[0].handle.clone().unwrap();
    for (seat, accepted) in [(2, true), (3, false), (0, true)] {
        if seat == 3 {
            exec(&mut g, "concede 2; recover");
        }
        if seat == 0 {
            for viewer in 0..4 {
                check(&g, &format!("choosing {viewer}=0,0,0,2y,3n"));
            }
        }
        exec(&mut g, if accepted { "flag y" } else { "flag n" });
        let (_, events) = g.advance_with_table_events(Budget::unlimited());
        let answer = VisibleTableEvent::OptionalAnswered {
            player: PlayerId(seat),
            accepted,
            answer: Some(
                if accepted {
                    "Create token"
                } else {
                    "Skip token"
                }
                .into(),
            ),
            number: None,
            source: Some(handle.clone()),
        };
        assert_eq!(events[1][0], answer);
    }
    exec(&mut g, "settle");
    check(
        &g,
        "tok 0:Treasure Token=1; tok 3:Treasure Token=0; tok 1:Treasure Token=1; live 2=n",
    );

    // Slaughter Specialist: all three opponents create Human tokens in one simultaneous batch.
    let g = run(
        &[SLAUGHTER_SPECIALIST],
        "any; 0H Slaughter Specialist; 0B Swamp*2; libs Island*6",
        "play 0 pay=1,2 check",
        "tok 1=1; tok 2=1; tok 3=1",
    );
    let creators: Vec<_> = g
        .trace()
        .batches()
        .filter_map(|b| {
            let c: Vec<_> = b
                .occurrences
                .iter()
                .filter_map(|r| r.actual.creation.as_ref().map(|x| x.controller))
                .collect();
            (!c.is_empty()).then_some(c)
        })
        .collect();
    assert_eq!(creators, [vec![PlayerId(1), PlayerId(2), PlayerId(3)]]);
}
