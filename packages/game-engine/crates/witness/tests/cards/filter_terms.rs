//! CAP-98: one filter-term lowering read at every site.
//! CR 205.3, 603.3d, 607.2d, 608.2b-d, 608.2h, 611.2c, 611.3a, 903.3.
use mtg_witness::{record, run_cases};

const BASTION_PROTECTOR: &str = record!("858f53ef-3fec-4aa0-867d-b7f040614b3c");
const KINDRED_DOMINANCE: &str = record!("ccaa44f2-96be-44e2-884f-c31baa3908d5");
const KINDRED_DISCOVERY: &str = record!("005ee549-1bf5-478f-bc3f-3e791bd7eecf");
const HERALDS_HORN: &str = record!("c02c5547-b9c9-4b2d-9d12-e87bfba8f2d2");
const FELL_THE_MIGHTY: &str = record!("1fbb2a7c-8093-4729-b8fe-cf032d99470f");
const UNLIVING_PSYCHOPATH: &str = record!("038463c8-d2e1-4e7b-829d-67a744ae2660");
pub(crate) const TRYGON_PREDATOR: &str = record!("c744b5f4-fbcf-48b8-9d60-5e9c6ac297e0");
const NOVIJEN: &str = record!("b3b5137d-0225-4dba-9231-d235ab0f137c");
const CHISHIRO: &str = record!("c98a4af3-3e58-4927-9a60-d2664cf0b139");
const BOOTS: &str = record!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const FAITHS_REWARD: &str = record!("2fbb6703-3517-4117-9ca4-45e90a6216ce");
const SMALLPOX: &str = record!("7bd22c98-0782-447f-a5fa-4281585a3eab");

#[test]
fn filter_terms_chosen_type_bounds_modified_and_shared_characteristics() {
    run_cases(&[
        (
            "bastion protector buffs only commander creatures",
            &[BASTION_PROTECTOR],
            "0B! Isamaru, Hound of Konda; 0B Grizzly Bears; 0B Bastion Protector; libs Forest*8",
            "recover",
            "pt 0=4/4; has_kw 0=indestructible; pt 1=2/2; no_kw 1=indestructible",
        ),
        (
            "kindred dominance destroys non-chosen creature types",
            &[KINDRED_DOMINANCE],
            "0H Kindred Dominance; 0B Grizzly Bears; 1B Isamaru, Hound of Konda; 0B Swamp*7; libs Forest*8",
            "play 0 pay=3..=9 prio; choice; ctype Bear; settle; restore; recover",
            "zone 1=B; zone 2=G1",
        ),
        (
            "Kindred Discovery draws for a Bear only",
            &[KINDRED_DISCOVERY],
            "0H Kindred Discovery; 0H Grizzly Bears; 0H Isamaru, Hound of Konda; 0B Island*5; 0B Forest*2; 0B Plains; libs Forest*8",
            "play 0 pay=3..=7 prio; choice; ctype Bear; settle; play 1 pay=8,9 prio; settle; chk hand 0=2; play 2 pay=10 prio; settle",
            "hand 0=1",
        ),
        (
            "Herald's Horn takes a Bear from library top",
            &[HERALDS_HORN],
            "0H Herald's Horn; 0B Island*3; 0L Grizzly Bears; libs Forest*8",
            "play 0 pay=1..=3 prio; choice; ctype Bear; settle; to_choice; opt y; settle",
            "zone 4=H0",
        ),
        (
            "Fell the Mighty compares against target's power",
            &[FELL_THE_MIGHTY],
            "0H Fell the Mighty; 0B Grizzly Bears; 1B Colossal Dreadmaw; 1B Isamaru, Hound of Konda; 0B Plains*5; libs Forest*8",
            "play 0 t=1 pay=4..=8 prio; settle",
            "zone 1=B; zone 2=G1; zone 3=B",
        ),
        (
            "Unliving Psychopath bounds target by source power",
            &[UNLIVING_PSYCHOPATH],
            "0B Unliving Psychopath; 0B Swamp*3; 1B Llanowar Elves; 1B Grizzly Bears; libs Forest*8",
            "act 0; pay 1; settle; act 0; pay 2; settle; act 0.1; chk has_offer=4; chk no_offer=5; t 4; pay 3; settle",
            "pt 0=2/2; zone 4=G1; zone 5=B",
        ),
        (
            "Trygon Predator targets only permanents controlled by damaged player",
            &[TRYGON_PREDATOR],
            "0B Trygon Predator; 1B Sol Ring; 2B Sol Ring; libs Island*8",
            "atk 0->1; to_choice; chk has_offer=1; chk no_offer=2; t 1; to_choice; flag y; settle",
            "zone 1=G1; zone 2=B",
        ),
        (
            "Novijen puts counters only on creatures that entered this turn",
            &[NOVIJEN],
            "0B Novijen, Heart of Progress; 0B Forest*2; 0B Island; 0B Grizzly Bears; 0H Llanowar Elves",
            "cast 5; pay 1; settle; act 0; pay 2,3; settle",
            "pt 5=2/2; pt 4=2/2",
        ),
        (
            "Chishiro counts equipped and counter-modified creatures",
            &[CHISHIRO, BOOTS],
            "profile=attachment-witness; 0B Chishiro, the Shattered Blade; 0B Swiftfoot Boots; 0B Grizzly Bears*2; 0B Forest*2; libs Forest*8",
            "use 1 t=2 check; to End; settle; chk pt 2=3/3; chk pt 3=2/2; to_turn 0; to Main; use 1 t=3 check; to End; settle",
            "pt 2=4/4; pt 3=3/3",
        ),
        (
            "names match across artifact copies only for the target's controller",
            &[
                record!("dc29cb25-57f5-4cac-9764-efa644b41296"),
                record!("dd6601c6-810d-4883-89d2-5d31419fb1cc"),
            ],
            "0H Legions to Ashes; 1B Sol Ring*2; 0H Relm's Sketching; 0B Island*4; 1H Relm's Sketching; 1B Island*4; 0B Plains*2; 0B Swamp; libs Island*6",
            "play 3 t=1 pay=4..=7 check; to_main 1; play 8 t=1 pay=9..=12 check; to_main 0; chk tok 0=1; chk tok 1=1; play 0 t=1 pay=13..=15 prio; restore; settle",
            "zone 1=E; zone 2=B; tok 0=1; tok 1=0",
        ),
        (
            "each attacker counts other attackers sharing a type once",
            &[
                record!("a27445db-33f2-4571-98b5-83206b797484"),
                record!("d50b1d2e-1825-432a-ab73-068fdc356f50"),
            ],
            "any; 0B Shared Animosity; 0B Grizzly Bears*2; 0B Universal Automaton; 0B Llanowar Elves; 0B Grizzly Bears",
            "atk 1->1,2->1,3->1,4->1; order 0,1,2,3; req; restore; settle",
            "pt 1=4/2; pt 2=4/2; pt 3=4/1; pt 4=2/1; pt 5=2/2",
        ),
        (
            "linked name matches the frozen mana producer",
            &[record!("e48f9fc7-72cf-4c3a-b3b3-d237edc01310")],
            "0H Extraplanar Lens; 0B Island*4; 1B Island; 1B Mountain; libs Island*6",
            "play 0 pay=1,2,3 prio; choice; t 4; choice; opt y; settle; restore; to_main 1; mana 5; mana 6; req",
            "zone 4=E; mana 1=U:2,R:1; stack=0",
        ),
        (
            "borrowed nonland returns to its owner; attacking Dragon's defender shrinks",
            &[
                record!("c52cfb41-18f3-4e73-b5e7-d75baf74e578"),
                record!("b26c91d9-87de-45f7-a24c-bbe0cef3a35c"),
                record!("1817acd5-5ed0-47b8-8e56-4715a488867e"),
            ],
            "0H River's Rebuke; 0B Island*6; 2>1B Sol Ring; 1B Forest; 0B Silumgar, the Drifting Death; 0B Sparktongue Dragon; 2B Grizzly Bears",
            "play 0 t=p1 pay=1..=6; atk 10->2; settle",
            "zone 7=H2; zone 8=B; pt 11=1/1",
        ),
    ]);
}

/// CR 400.7, 700.4: "put there from the battlefield this turn" survives sampled search projection.
#[test]
fn put_there_from_the_battlefield_this_turn() {
    use mtg_core::testkit::*;
    let mut live = mtg_witness::run(
        &[FAITHS_REWARD, SMALLPOX],
        "0H Faith's Reward; 0H Smallpox; 0H Grizzly Bears; 0G Grizzly Bears; 0B Grizzly Bears; 0B Swamp*2; 0B Plains*4; libs Forest*92",
        "cast 1; pay 5,6; to_choice; pickc 2; to_choice; pickc 5; settle",
        "zone 4=G0; zone 5=G0",
    );
    let (mut sample, root_map) = super::search_projection::sampled_root(&live);
    let seat = PlayerId(0);
    let cards = [0, 2, 3, 4, 5, 7, 8, 9, 10];
    let mapped = cards.map(|card| {
        let handle = live.handle_for(seat, live.obj(card)).unwrap();
        let local = root_map.object(&handle).unwrap();
        sample.resolve_handle(seat, &local).unwrap().card.0
    });
    for (game, [spell, discard, buried, creature, land, mana @ ..]) in
        [(&mut live, cards), (&mut sample, mapped)]
    {
        Driver::cast(game, CardId(spell));
        Driver::pay(game, &mana);
        game.resolve_with(|_, d| panic!("unexpected decision {d:?}"));
        mtg_witness::check(
            game,
            &format!("zone {creature}=B; zone {land}=B; zone {discard}=G0; zone {buried}=G0"),
        );
    }
    live.checked_recoverable();
}
