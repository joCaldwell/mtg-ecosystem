//! CAP-98: one filter-term lowering read at every site.
//! CR 205.3, 603.3d, 607.2d, 608.2b-d, 608.2h, 611.2c, 611.3a, 903.3.
use mtg_core::testkit::{Budget, VisibleTableEvent};
use mtg_witness::{exec, record, run_cases, setup};

const BASTION_PROTECTOR: &str = record!("858f53ef-3fec-4aa0-867d-b7f040614b3c");
const KINDRED_DOMINANCE: &str = record!("ccaa44f2-96be-44e2-884f-c31baa3908d5");
const KINDRED_DISCOVERY: &str = record!("005ee549-1bf5-478f-bc3f-3e791bd7eecf");
const HERALDS_HORN: &str = record!("c02c5547-b9c9-4b2d-9d12-e87bfba8f2d2");
const CRIPPLING_FEAR: &str = record!("e7a7ba65-ad14-41d5-889b-9bbeae9ab3f7");
const KNOW_NO_FEAR: &str = record!("0ea6d165-2c30-41a4-8829-6d0510afc03f");
const FELL_THE_MIGHTY: &str = record!("1fbb2a7c-8093-4729-b8fe-cf032d99470f");
const UNLIVING_PSYCHOPATH: &str = record!("038463c8-d2e1-4e7b-829d-67a744ae2660");
pub(crate) const TRYGON_PREDATOR: &str = record!("c744b5f4-fbcf-48b8-9d60-5e9c6ac297e0");
const THE_WASP: &str = record!("4b706959-ea38-4808-870a-7c35d83f7ab2");
const NOVIJEN: &str = record!("b3b5137d-0225-4dba-9231-d235ab0f137c");
const CHISHIRO: &str = record!("c98a4af3-3e58-4927-9a60-d2664cf0b139");
const BOOTS: &str = record!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const HELM: &str = record!("c01aafb8-3da5-4eb1-8731-2a223e747d63");
const FAITHS_REWARD: &str = record!("2fbb6703-3517-4117-9ca4-45e90a6216ce");
const SMALLPOX: &str = record!("7bd22c98-0782-447f-a5fa-4281585a3eab");

/// CR 903.3, 611.3a: "commander creatures" in a static's scope; CR 608.2c-d:
/// "that aren't of the chosen type" reads the resolution's choice.
#[test]
fn commander_scope_and_negated_chosen_type() {
    let mut g = setup(
        &[BASTION_PROTECTOR],
        "0B! Isamaru, Hound of Konda; 0B Grizzly Bears; 0B Bastion Protector; libs Forest*8",
    );
    exec(
        &mut g,
        "chk pt 0=4/4; chk has_kw 0=indestructible; chk pt 1=2/2; chk no_kw 1=indestructible; recover",
    );

    let mut g = setup(
        &[KINDRED_DOMINANCE],
        "0H Kindred Dominance; 0B Grizzly Bears; 1B Isamaru, Hound of Konda; 0B Swamp*7; libs Forest*8",
    );
    exec(
        &mut g,
        "play 0 pay=3,4,5,6,7,8,9 prio; choice; ctype Bear; settle; chk zone 1=B; chk zone 2=G1; \
         restore; recover",
    );
}

/// CR 607.2d: a trigger's event and a looked-at card read the source's
/// linked entry choice. CR 611.2c: an effect inside a resolution choice
/// locks its affected set as it begins.
#[test]
fn chosen_type_links_and_locked_sets() {
    let horn = "0H Herald's Horn; 0B Island*3; 0L Grizzly Bears; libs Forest*8";
    let horn_miss = "0H Herald's Horn; 0B Island*3; 0L Forest; libs Forest*8";
    // CR 402.3, 701.20e: neither the question nor its answer gives away a miss.
    let horn_script = "play 0 pay=1,2,3 prio; choice; ctype Bear; settle; to_choice";
    for answer in ["opt y", "opt n"] {
        let mut g = setup(&[HERALDS_HORN], horn_miss);
        exec(&mut g, horn_script);
        exec(&mut g, "recover");
        exec(&mut g, answer);
        let (_, events) = g.advance_with_table_events(Budget::unlimited());
        assert_eq!(
            events.map(|seat| seat
                .iter()
                .filter(|e| matches!(e, VisibleTableEvent::OptionalAnswered { .. }))
                .count()),
            [1, 0, 0, 0],
            "{answer}"
        );
        exec(&mut g, "settle; chk zone 4=L0; recover");
    }
    run_cases(&[
        (
            "Kindred Discovery draws for a Bear only",
            &[KINDRED_DISCOVERY],
            "0H Kindred Discovery; 0H Grizzly Bears; 0H Isamaru, Hound of Konda; 0B Island*5; \
             0B Forest*2; 0B Plains; libs Forest*8",
            "play 0 pay=3,4,5,6,7 prio; choice; ctype Bear; settle; play 1 pay=8,9 prio; settle; \
             chk hand 0=2; play 2 pay=10 prio; settle",
            "hand 0=1",
        ),
        (
            "Herald's Horn takes a Bear",
            &[HERALDS_HORN],
            horn,
            &format!("{horn_script}; opt y; settle"),
            "zone 4=H0",
        ),
        (
            "Crippling Fear spares the chosen type",
            &[CRIPPLING_FEAR],
            "0H Crippling Fear; 0B Grizzly Bears; 1B Colossal Dreadmaw; 0B Swamp*4; libs Forest*8",
            "play 0 pay=3,4,5,6 prio; choice; ctype Bear; settle",
            "pt 1=2/2; pt 2=3/3",
        ),
        (
            "And They Shall Know No Fear: both steps read the choice",
            &[KNOW_NO_FEAR],
            "0H And They Shall Know No Fear; 0B Grizzly Bears; 0B Isamaru, Hound of Konda; \
             0B Plains*2; libs Forest*8",
            "play 0 pay=3,4 prio; choice; ctype Bear; settle",
            "pt 1=3/2; has_kw 1=indestructible; pt 2=2/2; no_kw 2=indestructible",
        ),
    ]);
}

/// CR 608.2h: "power greater than target creature's power" reads the
/// target as the spell resolves; an equal power survives.
#[test]
fn comparison_with_a_target() {
    mtg_witness::run(
        &[FELL_THE_MIGHTY],
        "0H Fell the Mighty; 0B Grizzly Bears; 1B Colossal Dreadmaw; 1B Isamaru, Hound of Konda; \
         0B Plains*5; libs Forest*8",
        "play 0 t=1 pay=4..=8 prio; settle",
        "zone 1=B; zone 2=G1; zone 3=B",
    );
}

/// CR 601.2c, 608.2b: "power less than this creature's power" reads the
/// source's current power as the target is chosen; an equal power is not
/// offered.
#[test]
fn bound_by_the_source() {
    mtg_witness::run(
        &[UNLIVING_PSYCHOPATH],
        "0B Unliving Psychopath; 0B Swamp*3; 1B Llanowar Elves; 1B Grizzly Bears; libs Forest*8",
        "act 0; pay 1; settle; act 0; pay 2; settle; act 0.1; chk has_offer=4; chk no_offer=5; \
         t 4; pay 3; settle",
        "pt 0=2/2; zone 4=G1; zone 5=B",
    );
}

/// CR 603.3d, 608.2b: "that player controls" and "defending player
/// controls" name the player the trigger bound; only that player's
/// permanents are offered.
#[test]
fn controlled_by_the_bound_player() {
    mtg_witness::run(
        &[TRYGON_PREDATOR],
        "0B Trygon Predator; 1B Sol Ring; 2B Sol Ring; libs Island*8",
        "atk 0->1; to_choice; chk has_offer=1; chk no_offer=2; t 1; to_choice; flag y; settle",
        "zone 1=G1; zone 2=B",
    );
    mtg_witness::run(
        &[THE_WASP],
        "0B The Wasp, Winsome Avenger; 1B Grizzly Bears; 2B Grizzly Bears; libs Island*8",
        "atk 0->2; to_choice; chk has_offer=2; chk no_offer=1; t 2; settle",
        "tap 2=y; tap 1=n",
    );
}

/// CR 400.7, 603.6a: "each creature that entered this turn" is this
/// incarnation's own entry. CR 700.9: an equipped creature, then one with
/// a counter but no Equipment, is modified; a bare creature is not.
#[test]
fn entered_this_turn_and_modified() {
    mtg_witness::run(
        &[NOVIJEN],
        "0B Novijen, Heart of Progress; 0B Forest*2; 0B Island; 0B Grizzly Bears; 0H Llanowar Elves",
        "cast 5; pay 1; settle; chk can_act 0={G}{U}, {T}: Put a +1/+1 counter=-; act 0; pay 2,3; settle",
        "pt 5=2/2; pt 4=2/2",
    );
    mtg_witness::run(
        &[CHISHIRO, BOOTS],
        "profile=attachment-witness; 0B Chishiro, the Shattered Blade; 0B Swiftfoot Boots; 0B Grizzly Bears*2; 0B Forest*2; \
         libs Forest*8",
        "use 1 t=2 check; to End; settle; chk pt 2=3/3; chk pt 3=2/2; to_turn 0; to Main; \
         use 1 t=3 check; to End; settle",
        "pt 2=4/4; pt 3=3/3",
    );
    // CR 613.8: the host's characteristic joins the affected set.
    mtg_witness::run(
        &[HELM, CHISHIRO],
        "profile=attachment-witness; 0B Champion's Helm; 0B Chishiro, the Shattered Blade; 0B Grizzly Bears; \
         0B Forest*2",
        "use 0 t=1 check; chk has_kw 1=hexproof; use 0 t=2 check",
        "pt 2=4/4; no_kw 2=hexproof; no_kw 1=hexproof",
    );
}

/// CR 400.7, 700.4: "put there from the battlefield this turn" is this
/// card's own departure. The sacrificed creature and land return; a card
/// discarded this turn and one already in the graveyard stay.
#[test]
fn put_there_from_the_battlefield_this_turn() {
    use mtg_core::testkit::*;
    let mut live = mtg_witness::run(
        &[FAITHS_REWARD, SMALLPOX],
        "0H Faith's Reward; 0H Smallpox; 0H Grizzly Bears; 0G Grizzly Bears; 0B Grizzly Bears; \
         0B Swamp*2; 0B Plains*4; libs Forest*92",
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

/// CR 105.2c, 201.2a, 205.3m, 607.3, 608.2h, 702.73a.
#[test]
fn shared_characteristics() {
    run_cases(&[
        (
            "names match across artifact copies only for the target’s controller",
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
            "sharing two colors still deals one hit",
            &[
                record!("5c208258-f987-4d41-8eee-62e188d47ffb"),
                record!("d50b1d2e-1825-432a-ab73-068fdc356f50"),
            ],
            "any; 0H Cleansing Beam; 0B Mountain*5; 1B Yargle and Multani; 2B Yargle and Multani; 0B Colossal Dreadmaw; 0B Storm Crow; 0B Universal Automaton",
            "play 0 t=6 pay=1..=5 prio; restore; settle",
            "dmg 6=2; dmg 7=2; dmg 8=2; dmg 9=0; dmg 10=0",
        ),
        (
            "linked name matches the frozen mana producer",
            &[record!("e48f9fc7-72cf-4c3a-b3b3-d237edc01310")],
            "0H Extraplanar Lens; 0B Island*4; 1B Island; 1B Mountain; libs Island*6",
            "play 0 pay=1,2,3 prio; choice; t 4; choice; opt y; settle; restore; to_main 1; mana 5; mana 6; req",
            "zone 4=E; mana 1=U:2,R:1; stack=0",
        ),
    ]);
}

/// CR 400.3, 508.5, 608.2h, 611.2c. Read the named player's permanents
/// at resolution, including when another Dragon supplied the attack.
#[test]
fn named_controllers() {
    run_cases(&[
        (
            "borrowed nonland returns to its owner",
            &[record!("c52cfb41-18f3-4e73-b5e7-d75baf74e578")],
            "0H River's Rebuke; 0B Island*6; 2>1B Sol Ring; 1B Forest; 2B Grizzly Bears",
            "play 0 t=p1 pay=1..=6",
            "zone 7=H2; zone 8=B; zone 9=B",
        ),
        (
            "the attacking Dragon's defender",
            &[
                record!("b26c91d9-87de-45f7-a24c-bbe0cef3a35c"),
                record!("1817acd5-5ed0-47b8-8e56-4715a488867e"),
            ],
            "step=BeginCombat; 0B Silumgar, the Drifting Death; 0B Sparktongue Dragon; 1B Grizzly Bears; 2B Grizzly Bears",
            "atk 1->2; settle",
            "pt 2=2/2; pt 3=1/1",
        ),
        (
            "only the defender's lands count",
            &[record!("c7686204-0433-48cf-bbfb-5d32b6a25cc3")],
            "step=BeginCombat; 0B Terra Ravager; 1B Forest*2; 2B Forest",
            "atk 0->1; settle",
            "pt 0=2/4",
        ),
    ]);
}
