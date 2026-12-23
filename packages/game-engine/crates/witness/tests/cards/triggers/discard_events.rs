//! Cycle & filtered discard triggers: cycle observers, actual journal ZoneAction/HistoryFact,
//! cleanup land discard, first-cycle-each-turn history gate, and source exclusion.
//! CR 603.2, 603.10, 701.9a, 702.29a/d.
use super::*;
use mtg_witness::{check, exec, record, setup};

const STOIC_CHAMPION: &str = record!("1203a80f-11ac-46ed-aa2a-5a6782b6303d");
const FLOURISHING_FOX: &str = record!("44add927-4e6b-408e-907f-6a665add8b16");
const HORROR: &str = record!("6de20c2c-b8a8-4f12-897b-a2f55d7eed87");
const GREEN_GOBLIN: &str = record!("d1f1e48f-f1f4-497f-9112-79159d2f443b");
const VALIANT_RESCUER: &str = record!("c9de9f0b-bf07-4171-b54d-69033424a212");

#[test]
fn discard_and_cycling_triggers_observers_filters_and_first_each_turn() {
    mtg_witness::run_cases(&[
        (
            "cycling a namesake triggers the battlefield observer once and the cycled card never",
            &[HORROR],
            "0B Horror of the Broken Lands; 0H Horror of the Broken Lands; 0B Swamp; libs Island*6",
            "act 1; pay 2; req; chk stack=2; restore; settle",
            "pt 0=6/5; zone 1=G0; hand 0=1",
        ),
        (
            // CR 614.6, 701.9a: a discarded card may go elsewhere.
            "a discard exiled by rest in peace still triggers",
            &[
                record!("ef809e99-34a2-4471-8269-f56bf8037686"),
                record!("2f807301-37df-4724-871a-08e3512b07b3"),
                record!("087f9ad7-e74f-40e2-8102-1ed2925d0418"),
            ],
            "any; 0B Geth's Grimoire; 0B Rest in Peace; 0H Burglar Rat; 0B Swamp*2; 1H Forest; libs Island*6",
            "play 2 pay=3,4 prio; to_choice; recover; opt y; settle",
            "zone 5=E; hand 0=1",
        ),
        (
            // CR 702.29c: from whatever zone the card winds up in.
            "a cycled card exiled by rest in peace triggers from exile",
            &[
                record!("087f9ad7-e74f-40e2-8102-1ed2925d0418"),
                record!("21f507fd-6a26-455c-879a-f838e0aa2a43"),
            ],
            "any; 0B Rest in Peace; 0H Grixis Sojourners; 0B Swamp*3; 1G Forest; libs Island*6",
            "act 1; pay 2..=4; to_choice; chk zone 1=E; chk hand 0=0; restore; t 5; to_choice; restore; opt y; settle",
            "zone 5=E; hand 0=1",
        ),
        (
            "a discarded card exiled by rest in peace triggers for its owner",
            &[
                record!("087f9ad7-e74f-40e2-8102-1ed2925d0418"),
                record!("2f807301-37df-4724-871a-08e3512b07b3"),
                record!("510bccb1-61cd-49f1-a54a-80352653d1e3"),
            ],
            "any; 0B Rest in Peace; 0H Burglar Rat; 0B Swamp*2; 1H Titanbones, Towering Heart; libs Island*6",
            "play 1 pay=2,3; settle",
            "zone 4=E; life 1=43",
        ),
    ]);

    // Cycling another Fox triggers own Fox (+1/+1) and opp Stoic Champion (+2/+2), not cycled Fox in GY.
    let mut g = setup(
        &[FLOURISHING_FOX, STOIC_CHAMPION],
        "0B Flourishing Fox; 1B Stoic Champion; 0H Flourishing Fox; 0B Plains; libs Island*6",
    );
    exec(&mut g, "act 2; pay 3");
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 3);
    exec(&mut g, "restore; settle");
    check(&g, "ctr 0:+1=1; pt 1=4/4");
    g.checked_recoverable();

    // Cleanup discard of Island: triggers Green Goblin's land row (tapped Treasure), not Fox's cycle row.
    let mut g = setup(
        &[FLOURISHING_FOX, GREEN_GOBLIN],
        "step=End; 0B Flourishing Fox; 0B Green Goblin, Nemesis; 0H Island*8; libs Island*6",
    );
    exec(&mut g, "pass 4; chk reason=Discard; pickc 2");
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 1);
    exec(&mut g, "restore; settle");
    check(&g, "ctr 0:+1=0; tok 0:Treasure Token=1; tap T0=y");

    // Valiant Rescuer: first cycle each turn triggers once across two Fox cycles; ledger counts both.
    let mut g = setup(
        &[VALIANT_RESCUER, FLOURISHING_FOX],
        "0B Valiant Rescuer; 0H Flourishing Fox*2; 0B Plains*2; libs Island*6",
    );
    exec(
        &mut g,
        "act 1; pay 3; restore; settle; act 2; pay 4; restore; settle",
    );
    check(&g, "tok 0=1; hand 0=2; zone 1=G0; zone 2=G0");
}

// CR 702.29c, 113.6m: the cycle trigger resolves above the draw, and
// a graveyard trigger can return its own card after an optional payment.
#[test]
fn spell_card_triggers_after_cycling_or_from_the_graveyard() {
    mtg_witness::run_cases(&[
        (
            "optional damage before the draw",
            &[record!("463fc961-d34e-4f40-b383-5b78a0fcb5c8")],
            "0H Slice and Dice; 0B Mountain*3; 0B Grizzly Bears; 1B Grizzly Bears",
            "act 0; pay 1..=3; to_choice; chk hand 0=0; restore; opt y; settle",
            "dmg 4=1; dmg 5=1; hand 0=1; zone 0=G0",
        ),
        (
            "mandatory mill",
            &[record!("cf32524e-0df9-4af8-9371-84feeb0a86c6")],
            "0H Fractured Sanity; 0B Island*2; libs Island*6",
            "act 0; pay 1,2; settle",
            "gy 0=1; gy 1=4; hand 0=1",
        ),
        (
            "choose X on resolution",
            &[record!("67a98359-6f02-4556-ad47-c01b643686d6")],
            "0H Decree of Justice; 0B Plains*5",
            "act 0; pay 1..=3; to_choice; opt y; num 2; pay 4,5; settle",
            "tok 0:Soldier Token=2; hand 0=1",
        ),
        (
            "pay to return",
            &[
                record!("f63278e0-3c67-421d-87ce-67725e5e74df"),
                record!("3f48f6a7-906d-4287-8440-06bfabc93b89"),
            ],
            "any; 0G Spit Flame; 0H Dragon Hatchling; 0B Mountain*3",
            "cast 1; pay 2,3; to_choice; opt y; pay 4; settle",
            "zone 0=H0; tap 4=y",
        ),
        (
            "silent in exile",
            &[
                record!("f63278e0-3c67-421d-87ce-67725e5e74df"),
                record!("3f48f6a7-906d-4287-8440-06bfabc93b89"),
            ],
            "any; 0E Spit Flame; 0H Dragon Hatchling; 0B Mountain*3",
            "play 1 pay=2,3",
            "zone 1=B; stack=0; triggers=0",
        ),
        (
            "return without payment",
            &[
                record!("6be663a5-70e2-435a-91ae-16168402787b"),
                record!("8957f7c2-040c-4048-9f21-efa7c97682b7"),
            ],
            "any; 0G Sosuke's Summons; 0H Ambush Viper; 0B Forest*2",
            "cast 1; pay 2,3; to_choice; opt y; settle",
            "zone 0=H0",
        ),
        (
            "decline the discard, then discard two to return",
            &[record!("86ef2ceb-b7e6-4451-92ec-8528ea191d3a")],
            "step=Draw; 0G Old One Eye; 0H Island*3; libs Island*6",
            "to_choice; opt n; settle; chk zone 0=G0; chk hand 0=3; to_choice; restore; opt y; to_choice; pickc 1,2; settle",
            "zone 0=H0; zone 1=G0; zone 2=G0; hand 0=3",
        ),
    ]);
}
