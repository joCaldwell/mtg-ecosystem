//! Land plays vs lands put onto the battlefield (Horn of Greed, Dirtcowl Wurm, Burgeoning, City of
//! Traitors) and playing cards vs casting copies from exile (Prosper, Pia Nalaar, Isochron Scepter).
//! CR 108.2, 116.2a, 305.4, 603.2, 707.12.
use super::*;
use mtg_witness::{check, exec, record, setup};

const HORN_OF_GREED: &str = record!("b8181d53-1954-4f46-8670-8696440208e8");
const DIRTCOWL_WURM: &str = record!("608293f1-34aa-4e55-8389-73f975858de6");
const BURGEONING: &str = record!("88cf4c1a-5863-45fc-b76d-7ad33b175b2b");
const CITY_OF_TRAITORS: &str = record!("f161111d-9747-47b3-bb10-3c8bded32e21");
const SCARETILLER: &str = record!("e4b32e47-5484-4ee9-bac3-4ba37558a56a");
const PROSPER: &str = record!("1e9b0fd6-5aae-401a-8df5-d94ce6442696");
const PIA_NALAAR: &str = record!("65d4ebdb-8757-4e5e-9411-d78597e20d57");
const RECKLESS_IMPULSE: &str = record!("584cf0fd-112a-4ca6-9c0e-1f3228a7d325");
const ISOCHRON_SCEPTER: &str = record!("ddd649f4-dbaf-48ec-8ff7-95581257772d");
const TILLER_ENGINE: &str = record!("62f6baba-da3b-45b8-a3c1-efb75763cca8");
const DWARVEN_MINE: &str = record!("74ed0bd3-ac31-41a4-8220-d8e7c8c1c437");

fn resolve(g: &mut Game, pick: ObjectId) {
    for _ in 0..64 {
        let d = g.req();
        if g.state.rules.stack.is_empty()
            && g.state.rules.pending_triggers.is_empty()
            && matches!(g.state.rules.frame, Frame::Priority)
        {
            return;
        }
        let ans = match &d.reason {
            Reason::Priority => default_answer(&d),
            Reason::OptionalEffect => {
                let c = d
                    .candidates
                    .iter()
                    .find(|c| {
                        matches!(
                            c,
                            Candidate::Action {
                                action: Action::Cast { .. }
                            }
                        )
                    })
                    .unwrap_or(&Candidate::Flag { flag: Flag::Accept });
                d.pick_one(c).unwrap()
            }
            Reason::OrderTriggers => {
                assert_restorable(g);
                Answer::Order {
                    order: (0..d.candidates.len() as u32).collect(),
                }
            }
            Reason::Targets { .. } => d.entity_targets(vec![TargetEntity::Player {
                player: PlayerId(1),
            }]),
            Reason::Mana { .. } => Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            },
            Reason::SpendMana { .. } => Answer::Pay {
                pay: PayAnswer::Spend {
                    unrestricted: Default::default(),
                },
            },
            _ => d.pick_one(&Candidate::Object { object: pick }).unwrap(),
        };
        g.reply(&d, ans);
    }
    panic!("stack never emptied");
}

#[test]
fn land_plays_vs_put_and_exile_cards_vs_cast_copies() {
    // Playing City of Traitors triggers opp Horn, opp Wurm, own old City, and opp Burgeoning
    // (putting Forest onto B, which does NOT trigger Horn or own Wurm).
    let mut g = setup(
        &[HORN_OF_GREED, DIRTCOWL_WURM, BURGEONING, CITY_OF_TRAITORS],
        "1B Horn of Greed; 1B Dirtcowl Wurm; 0B Dirtcowl Wurm; 1B Burgeoning; \
         0H City of Traitors; 1H Forest; 0B City of Traitors; libs Island*6",
    );
    let put = g.obj(5);
    exec(&mut g, "land 4");
    resolve(&mut g, put);
    assert_restorable(&g);
    check(
        &g,
        "zone 4=B; zone 5=B; zone 6=G0; hand 0=1; hand 1=0; ctr 1:+1=1; ctr 2:+1=0",
    );
    // CR 608.2d: Scaretiller's mode "you may put a land card from your hand onto the
    // battlefield tapped" is the one choice of hand cards; choosing one puts it (not a play).
    let mut g = setup(&[SCARETILLER], "0B Scaretiller; 0H Forest");
    exec(&mut g, "atk 0->1; pass 4; pickc 1; settle");
    check(&g, "zone 1=B; tap 1=1");

    // Prosper ("play a card from exile") vs Pia ("play a land or cast a spell from exile"):
    // exiled Forest + exiled Bolt trigger both (2,2); Isochron Scepter copy triggers only Pia (2,3).
    let mut g = setup(
        &[PROSPER, PIA_NALAAR, RECKLESS_IMPULSE, ISOCHRON_SCEPTER],
        "0B Prosper, Tome-Bound; 0B Pia Nalaar, Consul of Revival; 0H Reckless Impulse; \
         0H Isochron Scepter; 0H Lightning Bolt; 0B Mountain*7; 0L Forest; 0L Lightning Bolt",
    );
    let imprint = g.obj(4);
    exec(&mut g, "play 2 pay=5,6 prio");
    resolve(&mut g, imprint);
    check(&g, "tok 0:Treasure Token=0; tok 0:Thopter Token=0");

    exec(&mut g, "land 12");
    resolve(&mut g, imprint);
    exec(&mut g, "cast 13; t p1; pay 7");
    resolve(&mut g, imprint);
    check(&g, "tok 0:Treasure Token=2; tok 0:Thopter Token=2");

    exec(&mut g, "play 3 pay=8,9 prio");
    resolve(&mut g, imprint);
    exec(&mut g, "act 3; pay 10,11");
    resolve(&mut g, imprint);
    assert_restorable(&g);
    check(&g, "tok 0:Treasure Token=2; tok 0:Thopter Token=3");
}

/// CR 110.5b, 603.6a: an entry trigger reads the status the permanent entered with.
#[test]
fn entry_status_is_read_as_the_permanent_enters() {
    // Entered tapped: Tiller Engine untaps the Mine, whose own "enters untapped" stays silent.
    let mut g = setup(
        &[TILLER_ENGINE, DWARVEN_MINE],
        "any; 0B Tiller Engine; 0B Mountain*2; 0H Dwarven Mine; libs Mountain*8",
    );
    exec(
        &mut g,
        "land 3; req; chk tap 3=y; chk stack=1; recover; settle; chk tap 3=n; chk tok 0=0",
    );
    // Entered untapped: only the Mine's own ability triggers.
    let mut g = setup(
        &[TILLER_ENGINE, DWARVEN_MINE],
        "any; 0B Tiller Engine; 0B Mountain*3; 0H Dwarven Mine; libs Mountain*8",
    );
    exec(
        &mut g,
        "land 4; req; chk tap 4=n; chk stack=1; settle; chk tok 0=1",
    );
}
