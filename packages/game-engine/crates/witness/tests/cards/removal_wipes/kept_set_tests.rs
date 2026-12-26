//! Objects chosen for each player in APNAP order, then the instruction
//! performed once on them or on the rest. CR 101.4, 101.4b, 608.2c-d.
use mtg_contracts::kir::{CardTypeName, CombatOther, CombatRule};
use mtg_core::testkit::{
    Answer, BoundPlayer, CardId, Game, GameTestkit, PlayerId, Reason, ResolvedEffectKind, Shape,
    assert_recoverable_pending,
};
use mtg_witness::{check, exec, record, setup};

const TRAGIC: &str = record!("8a29bd35-33ef-4317-9fe5-8aaff5d7d64d");
const OPALESCENCE: &str = record!("59489b46-9d02-4f3c-bcd0-884e7605e9a5");
const GLORIOUS_ANTHEM: &str = record!("e3886fe8-9b76-4613-8891-4ec74657c087");
const ARCHFIEND: &str = record!("af247e2f-b271-4f5b-ab98-4579d2c17c21");
const DUNEBLAST: &str = record!("14104a52-c4e8-4755-8196-7fa5c5a35f36");
const RECKONING: &str = record!("15d8b339-7520-43c9-b2dc-4a936357042b");
const FELIDAR: &str = record!("43296f8b-58d9-446e-a538-1c4921552c41");
const VALEFOR: &str = record!("67d29e56-9ca8-46bc-9ee0-20184e867ce4");
const DREDGE: &str = record!("10e286b0-7245-4c30-a7a9-6d4a9c49b0a7");
const ANT: &str = record!("abe377f8-35f0-4dea-a681-91d31a36815c");
const PROMISE: &str = record!("e1d294e8-67b1-4a4a-86b8-f98f28a327d9");
const HEXMAGE: &str = record!("fcb2a95b-cef0-4b29-8b2b-538f380aff2b");
const YANLING: &str = record!("5f39accf-62fd-407a-a147-781210569d33");
const PATRON: &str = record!("fb084141-cb80-479e-b5d4-114c1f31eb6c");

/// Tragic Arrogance (ruling 2015-06-22): one pick per player holds a slot for
/// each type they have, the forced artifact too, and the Myr offered once can
/// fill two (CR 205.2b). A player with no choice is not asked. A seat leaving
/// with Opalescence drops a type from the open question, asked again even when
/// that forces every slot left.
#[test]
fn tragic_arrogance_keeps_one_permanent_for_two_types() {
    let mut g = setup(
        &[TRAGIC, OPALESCENCE, GLORIOUS_ANTHEM],
        "any; 0H Tragic Arrogance; 0B Plains*5; 1B Darksteel Myr; 1B Grizzly Bears; 1B Forest; \
         2B Opalescence; 2>3B Grizzly Bears; 3B Glorious Anthem",
    );
    exec(&mut g, "play 0 pay=1,2,3,4,5 prio; pass 4; req");
    let answer = |g: &mut Game, types: &[CardTypeName], slots: &[&[u32]], picks: &[u32]| {
        let d = g.req();
        let Shape::Pick { slots: offered, .. } = &d.shape else {
            panic!("expected a pick");
        };
        assert!(offered.iter().map(|s| &s.allowed).eq(slots));
        assert!(matches!(&d.reason, Reason::ChooseForEach { types: t, .. } if t == types));
        let picks = picks.iter().map(|&pick| vec![pick]).collect();
        g.reply(&d, Answer::Pick { picks });
    };
    check(&g, "offer_objs=6,7; choosing 1=0,1,0");
    use CardTypeName::{Artifact, Creature, Enchantment};
    answer(&mut g, &[Artifact, Creature], &[&[0], &[0, 1]], &[0, 0]);
    exec(&mut g, "req; recover; chk offer_objs=10,11");
    let mut stayed = g.fork();
    answer(
        &mut stayed,
        &[Creature, Enchantment],
        &[&[0, 1], &[1]],
        &[1, 1],
    );
    exec(&mut g, "concede 2; req; recover; chk offer_objs=11");
    answer(&mut g, &[Enchantment], &[&[0]], &[0]);
    exec(&mut g, "settle; chk zone 6=B; chk zone 7=G1; chk zone 8=B");
    check(&g, "zone 11=B; choosing 1=-");
}

/// Archfiend of Depravity: the opponent keeps up to two creatures at their
/// end step and sacrifices the third.
#[test]
fn archfiend_of_depravity_keeps_two_creatures() {
    let mut g = setup(
        &[ARCHFIEND],
        "any; 0B Archfiend of Depravity; 1B Grizzly Bears*3",
    );
    exec(&mut g, "to_turn 1; to_choice; req");
    check(&g, "choosing 0=1,1,0");
    exec(&mut g, "chk offer_objs=1,2,3; pickc 1,3; settle");
    check(&g, "zone 1=B; zone 2=G1; zone 3=B");
}

/// The chosen objects or the rest: destroyed, returned, or put onto the
/// battlefield together once every player has chosen.
#[test]
fn an_instruction_acts_on_the_chosen_objects_or_the_rest() {
    for (card, board, steps) in [
        // Up to one, chosen once by you: none, and everything is destroyed.
        (
            DUNEBLAST,
            "0H Duneblast; 0B Plains*5; 0B Swamp; 0B Forest; 0B Grizzly Bears; 1B Grizzly Bears",
            "play 0 pay=1..=7 prio; pass 4; req; chk fate 0=kept; chk offer_objs=8,9; \
             pick -; settle; chk zone 8=G0; chk zone 9=G1; chk zone 7=B",
        ),
        // Each player keeps one of their own.
        (
            RECKONING,
            "0H Divine Reckoning; 0B Plains*4; 0B Grizzly Bears*2; 1B Grizzly Bears*2",
            "play 0 pay=1..=4 prio; pass 4; req; pickc 5; req; \
             chk choosing 0=1,1,1,k; pickc 8; settle; \
             chk zone 5=B; chk zone 6=G0; chk zone 7=G1; chk zone 8=B",
        ),
        // Every creature tied for the greatest power is offered.
        (
            FELIDAR,
            "0H Highcliff Felidar; 0B Plains*7; 1B Grizzly Bears*2; 1B Darksteel Myr; 2B Grizzly Bears*2",
            "play 0 pay=1..=7 prio; to_choice; req; \
             chk offer_objs=8,9; pickc 8; req; chk choosing 1=0,2,1; pickc 12; settle; \
             chk zone 8=G1; chk zone 9=B; chk zone 10=B; chk zone 11=B; chk zone 12=G2; chk zone 0=B",
        ),
        // Each opponent chooses among their own greatest mana values.
        (
            VALEFOR,
            "0H Summon: Valefor; 0B Island*5; 1B Darksteel Myr*2; 1B Grizzly Bears; 2B Grizzly Bears",
            "play 0 pay=1..=5 prio; to_choice; req; chk offer_objs=6,7; \
             pickc 7; settle; chk zone 6=B; chk zone 7=H1; chk zone 8=B; chk zone 9=H2",
        ),
        // A card in each opponent's graveyard, under your control.
        (
            DREDGE,
            "0H Dredge the Mire; 0B Swamp*4; 0G Grizzly Bears; 1G Grizzly Bears*2; 1G Forest; 2G Grizzly Bears",
            "play 0 pay=1..=4 prio; pass 4; req; chk offer_objs=6,7; \
             pickc 7; settle; chk zone 5=G0; chk zone 6=G1; chk zone 7=B; chk ctrl 7=0; chk zone 9=B; \
             chk ctrl 9=0",
        ),
    ] {
        let mut g = setup(&[card], &format!("any; {board}"));
        exec(&mut g, steps);
    }
}

/// CR 101.4, 608.2c-d: every player picks in turn, from what all of them see
/// or from their own, and then one instruction reads all the picks.
#[test]
fn everyone_picks_and_then_it_happens_together() {
    mtg_witness::run_cases(&[
        (
            "two players choose the same artifact and two choose none",
            &[record!("5bb32efd-9e58-4021-bbda-4ffccfa1d601")],
            "any; 0H Druid of Purification; 0B Forest*4; 1B Sol Ring; 2B Sol Ring; 0B Sol Ring; libs Forest*4",
            "play 0 pay=1..=4 prio; to_choice; chk offer_objs=5,6; pickc 5; to_choice; chk offer_objs=5,6; pickc 5; to_choice; pick -; to_choice; pick -; settle",
            "zone 5=G1; zone 6=B; zone 7=B",
        ),
        (
            "\"all other permanents\" are the ones nobody chose",
            &[record!("fb4d99c2-daec-430a-9ca2-5a178a96618b")],
            "any; 0B Urza's Sylex; 0B Plains*7; 1B Forest; 1B Grizzly Bears; 0B Grizzly Bears; libs Forest*4",
            "act 0; pay 1..=4; to_choice; flag n; to_choice; pickc 1..=6; settle",
            "zone 0=E; zone 1=B; zone 6=B; zone 7=G0; zone 8=B; zone 9=G1; zone 10=G0",
        ),
        (
            "each opponent exiles the rest of their own graveyard",
            &[record!("9ac46f46-3099-4ad9-ae58-bf25d7270e87")],
            "any; 0B Watchers of the Dead; 0G Grizzly Bears; 1G Grizzly Bears*3; 2G Forest; libs Forest*4",
            "act 0; to_choice; pickc 2,3; settle",
            "zone 1=G0; zone 2=G1; zone 3=G1; zone 4=E; zone 5=G2",
        ),
        (
            "you gain control of what each opponent chose",
            &[record!("c2c66419-c2ca-4259-afc6-eaec6d3bb897")],
            "any; 0G Rags; 0B Island*7; 1B Grizzly Bears*2; 2B Grizzly Bears; libs Forest*4",
            "cast_back 0; pay 1..=7; to_choice; pickc 9; settle",
            "ctrl 8=1; ctrl 9=0; ctrl 10=0; zone 0=E",
        ),
        (
            "\"from among permanents your opponents control\" leaves yours out",
            &[
                record!("521a63cf-5e83-4649-9800-c62b2fc474d6"),
                record!("b26c91d9-87de-45f7-a24c-bbe0cef3a35c"),
            ],
            "any; 0H The Legend of Yangchen; 0B Plains*5; 1>2B Silumgar, the Drifting Death; 0B Silumgar, the Drifting Death; 1B Grizzly Bears; libs Forest*4",
            "play 0 pay=1..=5 prio; to_choice; chk offer_objs=6; pick -; to_choice; pickc 6; to_choice; pick -; to_choice; pick -; settle",
            "zone 6=E; zone 7=B; zone 8=B",
        ),
    ]);
}

/// Agitator Ant: each player who puts counters on their creature is the one
/// who puts them (CR 122.6), so another player's do not draw for Generous
/// Patron, and only a creature that got counters is goaded.
#[test]
fn agitator_ant_goads_what_each_player_chose_to_grow() {
    let mut g = setup(
        &[ANT, PATRON],
        "any; 0B Agitator Ant; 0B Generous Patron; 1B Grizzly Bears; 2B Grizzly Bears; 3B Grizzly Bears",
    );
    exec(&mut g, "to_choice; req; chk offer_objs=0,1; pick -; req");
    check(&g, "offer_objs=2");
    exec(&mut g, "pickc 2; req; pick -; req");
    assert_recoverable_pending(&g);
    exec(&mut g, "pickc 4; settle_stack");
    check(
        &g,
        "ctr 0:+1=0; ctr 2:+1=2; ctr 3:+1=0; ctr 4:+1=2; hand 0=0",
    );
    let goaded = |g: &Game, card| {
        g.current(g.obj(card))
            .unwrap()
            .marks
            .has(mtg_core::testkit::MarkName::Goaded)
    };
    assert_eq!(
        [0, 2, 3, 4].map(|card| goaded(&g, card)),
        [false, true, false, true]
    );
}

/// Promise of Loyalty: each player keeps the creature they put a vow counter
/// on, which can't attack you or your planeswalkers while it has the counter
/// (CR 508.1c, 611.2b).
#[test]
fn promise_of_loyalty_binds_each_kept_creature_while_it_has_its_counter() {
    let mut g = setup(
        &[PROMISE, HEXMAGE, YANLING],
        "any; 0H Promise of Loyalty; 0B Plains*5; 0B Grizzly Bears*2; 1B Grizzly Bears*2; \
         1B Swamp*2; 1H Vampire Hexmage; 0B Mu Yanling, Celestial Wind",
    );
    exec(
        &mut g,
        "play 0 pay=1..=5 prio; pass 4; req; chk offer_objs=6,7; pickc 6; req",
    );
    check(&g, "offer_objs=8,9");
    assert_recoverable_pending(&g);
    exec(&mut g, "pickc 9; settle; chk ctr 6:vow=1; chk ctr 9:vow=1");
    check(&g, "zone 6=B; zone 7=G0; zone 8=G1; zone 9=B");
    // A saved restriction names its caster and an object not named before,
    // which still has its counter.
    let ours = g.state.rules.effects[0].clone();
    let forge = |edit: &dyn Fn(&mut Game)| {
        let mut forged = g.fork();
        edit(&mut forged);
        forged.validate_state().is_ok()
    };
    let twice = forge(&|g| {
        let theirs = &mut g.state.rules.effects[1];
        theirs.kind = ours.kind.clone();
        theirs.target_handles = ours.target_handles.clone();
    });
    let elsewhere = forge(&|g| {
        if let ResolvedEffectKind::Rule { bound, .. } = &mut g.state.rules.effects[1].kind
            && let CombatRule::Declare { other, .. } = &mut bound.combat[0]
        {
            *other = CombatOther::player(BoundPlayer::Is(PlayerId(2)));
        }
    });
    let bare = forge(&|g| {
        let kept = g.state.rules.objects.get_mut(&CardId(9)).unwrap();
        kept.counters.clear();
    });
    assert_eq!([twice, elsewhere, bare], [false; 3]);
    exec(
        &mut g,
        "to_turn 1; to Attackers; restore; chk no_offer=p0; chk no_offer=13",
    );
    exec(
        &mut g,
        "atk 9->2; to Main2; chk life 2=38; play 12 pay=10,11 check",
    );
    // Without its counter the creature attacks you and your planeswalkers.
    exec(
        &mut g,
        "use 12 t=9; settle; chk ctr 9:vow=0; to_turn 1; to Attackers; restore",
    );
    exec(
        &mut g,
        "chk has_offer=p0; chk has_offer=13; atk 9->0; to Main2; chk life 0=38",
    );
}
