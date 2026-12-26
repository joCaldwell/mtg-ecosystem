//! Board export roundtrips, drop accounting, mutated piles, phasing, linked exile and copies.

use super::{
    BANISHING_LIGHT, BLIND_WITH_ANGER, BORROWER, CACKLING_COUNTERPART, CAPTIVE, CHARLATAN, CLONE,
    COPY_ENCHANTMENT, DARK_DEPTHS, DARK_IMPOSTOR, DEMON_BOLT, ESSENCE_WARDEN, FIRESINGER,
    HEMOPHAGE, HERMIT, HERON, LION, MIND_CONTROL, MURDER, NATURALIZE, OB_NIXILIS, OBLIVION_RING,
    OUTPOST_SIEGE, PHANTASMAL_IMAGE, PHYREXIAN_METAMORPH, REALITY_RIPPLE, REALMWALKER,
    RECKLESS_IMPULSE, SPIKED_CORRIDOR, SWIFTFOOT_BOOTS, TECTONIC_HAZARD, THRIVING_GROVE,
    TIDAL_WAVE, add_token, card, copy_of, cover, dropped, exiled, exported, host, id, ids,
    loaded_as_sent, on_board, player, refused, run, seen, sent, start, under,
};
use crate::mana_production::UTOPIA_SPRAWL;
use BoardRefusalCode::*;
use mtg_contracts::kir::PlayerCounterKind;
use mtg_core::testkit::*;
use mtg_witness::{catalog, check, exec, reject_forged};

/// CR 800.4a: who left the game is on no board kept from it, and the board
/// names the others by their place on it.
#[test]
fn a_board_kept_after_a_player_left_has_only_the_others() {
    let places = "players=3; 0>2B Colossal Dreadmaw; 0B Grizzly Bears; 1B Sol Ring; 2B Mountain; \
                  2H Tectonic Hazard; 2C Isamaru, Hound of Konda; libs Island*3";
    let (cards, mut board) = on_board(&[TECTONIC_HAZARD], places);
    player(&mut board, 1).life = 1.into();
    player(&mut board, 2)
        .marks
        .give(Mark::flag(MarkName::Monarch));
    let [dreadmaw, bears, ..] = &mut board.battlefield[..] else {
        panic!()
    };
    let goad = |by| Mark::by(MarkName::Goaded, by);
    dreadmaw.marks = [PlayerId(0), PlayerId(1)].map(goad).into_iter().collect();
    bears.marks = [PlayerId(2)].map(goad).into_iter().collect();
    let damage = [(PlayerId(0), 4.into()), (PlayerId(1), 3.into())];
    player(&mut board, 2).commanders[0].damage = damage.into();
    let mut g = start(&cards, &board);
    let hazard = id(&g, &cards, 2, "Tectonic Hazard");
    exec(&mut g, &format!("play {hazard} check; settle_stack"));
    let out = exported(&g);
    assert_eq!(out.seats, [PlayerId(0), PlayerId(2)]);
    let mut kept = out.board;
    assert_eq!((kept.seats.len(), kept.active), (2, PlayerId(1)));
    assert_eq!(kept.round, 2);
    let crown = |row: &BoardPlayer| row.marks.has(MarkName::Monarch);
    assert_eq!(
        kept.seats.iter().map(crown).collect::<Vec<_>>(),
        [false, true]
    );
    let [dreadmaw, bears, mountain] = &kept.battlefield[..] else {
        panic!("Sol Ring left with its owner");
    };
    let sides = [dreadmaw, bears, mountain].map(|p| (p.owner.0, p.controller.0));
    assert_eq!(sides, [(0, 1), (0, 0), (1, 1)]);
    let goads = [dreadmaw, bears].map(|p| p.marks.givers(MarkName::Goaded).collect::<Vec<_>>());
    assert_eq!(goads, [[PlayerId(0)], [PlayerId(1)]]);
    let taken = player(&mut kept, 1).commanders[0].damage.clone();
    assert_eq!(taken, [(PlayerId(0), 4.into())].into());
    // The next turn is seat 0's, and starts a round.
    let mut g = loaded_as_sent(&cards, &kept);
    let dreadmaw = id(&g, &cards, 0, "Colossal Dreadmaw");
    exec(&mut g, &format!("atk {dreadmaw}->0; to_turn 0"));
    assert_eq!((g.turn().round, g.live_players().len()), (3, 2));
}

#[test]
fn a_loaded_board_exports_as_it_was_sent() {
    let raws = [
        BORROWER,
        DEMON_BOLT,
        MIND_CONTROL,
        SPIKED_CORRIDOR,
        SWIFTFOOT_BOOTS,
        THRIVING_GROVE,
        OUTPOST_SIEGE,
        HERMIT,
        REALMWALKER,
    ];
    let places = "2B Grizzly Bears; 2B Swiftfoot Boots; 0>2B Colossal Dreadmaw; 2B Mind Control; \
                  2B Thriving Grove; 2B Outpost Siege; 3B Thelonite Hermit; 2B Island*3; 3B Island*3; \
                  2H Lightning Bolt; 3H Forest; 3E Brazen Borrower; 2E Demon Bolt; 0E Sol Ring; \
                  2C Isamaru, Hound of Konda; 0G Realmwalker; 0G Forest; libs Mountain*3";
    let (cards, mut board) = on_board(&raws, places);
    board.lands_played = 1;
    player(&mut board, 3)
        .marks
        .give(Mark::flag(MarkName::Monarch));
    let maker = oracle_id(&cards, "Spiked Corridor");
    let dies = "When this token dies, it deals 1 damage to any target.";
    add_token(&mut board, ("Devil", Color::R), Some(1), dies, &[maker]);
    add_token(&mut board, ("Spirit", Color::W), Some(1), "Flying", &[]);
    let written = [(2, dies, vec![]), (1, "flying", vec!["flying".into()])];
    for (from_end, text, keywords) in written {
        let at = board.battlefield.len() - from_end;
        let BoardPermanentKind::Token(token) = &mut board.battlefield[at].kind else {
            panic!()
        };
        token.name += " Token";
        (token.text, token.keywords) = (Some(text.into()), Some(keywords));
    }
    let [bears, boots, dreadmaw, aura, grove, siege, hermit, ..] = &mut board.battlefield[..]
    else {
        panic!()
    };
    bears.counters = vec![("+1/+1".into(), 2.into()), ("trample".into(), 1.into())];
    bears.damage = 1.into();
    bears.marks.give(Mark::flag(MarkName::RingBearer));
    dreadmaw.marks.give(Mark::by(MarkName::Goaded, PlayerId(3)));
    boots.attached_to = host("0");
    (dreadmaw.ready, dreadmaw.entered_this_turn) = (false, true);
    aura.attached_to = host("2");
    grove.tapped = true;
    let color = Color::W;
    grove.remembered = vec![VisibleAnswer::Color { color }];
    siege.face_down = Some(BoardFaceDown::Manifest);
    hermit.phased_out = true;
    let caster = player(&mut board, 2);
    caster.mana = [(Color::R, 2.into())].into();
    caster.ring_temptations = 1.into();
    caster.commanders[0].casts = 2.into();
    caster.commanders[0].damage = [(PlayerId(3), 4.into())].into();
    caster.exile[0].exiled = Some(BoardExile::Foretold { this_turn: true });
    let other = player(&mut board, 3);
    other.life = 7.into();
    other.counters = PlayerCounterKind::ALL.map(|kind| (kind, 3.into())).into();
    other.marks.give(Mark::flag(MarkName::CitysBlessing));
    let by = Some(PlayerId(2));
    other.exile[0].exiled = Some(BoardExile::OnAdventure { by });

    let mut g = start(&cards, &board);
    let out = exported(&g);
    assert_eq!(out.dropped, []);
    assert_eq!(out.board, board);
    // CR 716.3d: the player who cast the Adventure may play the card, so its
    // owner, who could pay for it, may not.
    let view = g.observe_seat(0).view;
    let holders = view.objects.iter().filter_map(|o| o.exile_permission);
    let adventures = holders.filter(|p| p.designation == VisibleExileDesignation::Adventure);
    let holders: Vec<_> = adventures.map(|p| p.player).collect();
    assert_eq!(holders, [PlayerId(2)]);
    let borrower = id(&g, &cards, 3, "Brazen Borrower");
    exec(
        &mut g,
        &format!("chk can_cast {borrower}=y; to_turn 3; to Main; chk can_cast {borrower}=n"),
    );
}

/// CR 731.2, 702.140e, 903.3c: a commander under a mutate card.
#[test]
fn a_mutated_commander_loads_exports_and_leaves_as_both_cards() {
    let cards = catalog(&[HERON, ESSENCE_WARDEN, SWIFTFOOT_BOOTS, MURDER]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .battlefield(2, "Dreamtail Heron")
            .battlefield(2, "Swiftfoot Boots")
            .battlefield_n(2, "Swamp", 3)
            .battlefield_n(2, "Forest", 7)
            .battlefield(2, "Essence Warden")
            .hand(2, "Grizzly Bears")
            .hand(2, "Murder")
            .libraries("Island", 3),
    );
    cover(&mut board, 0);
    let commander = board.battlefield[0].merged[0].handle.clone();
    player(&mut board, 2).commanders.push(BoardCommander {
        card: commander,
        casts: 2.into(),
        damage: [(PlayerId(3), 4.into())].into(),
    });
    let creature = &mut board.battlefield[0];
    creature.counters = vec![("+1/+1".into(), 1.into())];
    creature.damage = 2.into();
    board.battlefield[1].attached_to = host("0");

    let mut g = start(&cards, &board);
    let out = exported(&g);
    assert_eq!((out.board, out.dropped), (board, vec![]));
    let [warden, heron, boots, bears, murder, swamp, forest] = [
        "Essence Warden",
        "Dreamtail Heron",
        "Swiftfoot Boots",
        "Grizzly Bears",
        "Murder",
        "Swamp",
        "Forest",
    ]
    .map(|name| ids(&g, &cards, 2, name)[0]);
    assert_eq!(under(&g, 0), ["Dreamtail Heron", "Essence Warden"]);
    let (swamps, forests) = (swamp + 2, forest + 2);
    let script = format!(
        "chk hand 2=2; chk pt {warden}=4/5; chk dmg {warden}=2; chk attach {boots}={warden}; chk kw {warden}=Flying,Haste,Hexproof,Mutate; recover; \
             cast {bears}; pay {forest},{}; settle; chk life 2=41; cast {murder}; t {warden}; pay {swamp}..={swamps}; choice; order 0,1; choice; restore; flag cmd; settle; \
             chk zone {heron}=G2; chk zone {warden}=C2; cast {warden}; req; chk cost=4+G; pay {forests}..={}; settle; chk zone {warden}=B",
        forest + 1,
        forest + 6,
    );
    exec(&mut g, &script);
    g.checked_recoverable();
}

/// CR 702.140c, 723.3c, 731.2d-e: what a pile is depends on what is on top,
/// and a game's own pile loads as a board's does.
#[test]
fn piles_load_by_their_top_and_only_as_a_game_makes_them() {
    let cards = catalog(&[HERON, HERMIT, FIRESINGER, HEMOPHAGE]);
    let built = |under: &str| {
        let built = Board::from_catalog(cards.clone(), "board")
            .battlefield(2, "Dreamtail Heron")
            .battlefield_n(2, "Island", 5)
            .battlefield_n(2, "Mountain", 5)
            .battlefield(2, under)
            .libraries("Island", 3);
        sent(built)
    };
    let mut morph = built("Thelonite Hermit");
    morph.battlefield.last_mut().unwrap().face_down = Some(BoardFaceDown::Morph);
    cover(&mut morph, 0);
    let g = loaded_as_sent(&cards, &morph);
    let hermit = id(&g, &cards, 2, "Thelonite Hermit");
    check(&g, &format!("face_down {hermit}=n; pt {hermit}=3/4"));
    assert_eq!(under(&g, 2), ["Dreamtail Heron", "Thelonite Hermit"]);
    assert_eq!(under(&g, 0), ["Dreamtail Heron", "?"]);

    let mut token = built("Grizzly Bears");
    let spirit = add_token(&mut token, ("Spirit", Color::W), Some(1), "", &[]);
    token.battlefield.swap(0, 12);
    cover(&mut token, 0);
    let out = exported(&start(&cards, &token));
    assert_eq!(out.dropped, []);
    let g = loaded_as_sent(&cards, &out.board);
    check(
        &g,
        &format!("tok 2=1; pt {spirit}=1/1; kw {spirit}=Flying,Mutate"),
    );

    let mut prepared = built("Blazing Firesinger");
    cover(&mut prepared, 0);
    prepared.battlefield[0]
        .marks
        .give(Mark::flag(MarkName::Prepared));
    let g = loaded_as_sent(&cards, &prepared);
    let singer = id(&g, &cards, 2, "Blazing Firesinger");
    check(
        &g,
        &format!("bears {singer}=prepared; zone T0=E; can_cast T0=y"),
    );
    let mut copied = prepared.clone();
    let singer = oracle_id(&cards, "Blazing Firesinger");
    copied.battlefield[0].merged[0].kind = copy_of(singer, None);
    let g = loaded_as_sent(&cards, &copied);
    check(&g, "tok 2=1; bears T0=prepared; can_cast T1=y");

    let covered = prepared.battlefield[0].merged[0].handle.0.clone();
    let mut owners = prepared.clone();
    owners.battlefield[0].merged[0].owner = PlayerId(0);
    let mut cast = prepared;
    cast.battlefield[0].kind = BoardPermanentKind::Card {
        oracle_id: oracle_id(&cards, "Grizzly Bears").into(),
    };
    for board in [owners, cast] {
        assert_eq!(refused(&cards, &board), [(card(&covered), CannotMerge)]);
    }

    // CR 702.140e, 731.2e: under a creature mutated over the pile, the first
    // card stays face down and the one below it keeps its abilities.
    let places = "2B Thelonite Hermit; 2B Swamp*3; 2B Dreamtail Heron; 2H Insatiable Hemophage; libs Island*3";
    let (_, mut pile) = on_board(&[HERON, HERMIT, HEMOPHAGE], places);
    pile.battlefield[0].face_down = Some(BoardFaceDown::Morph);
    cover(&mut pile, 0);
    let mut g = start(&cards, &pile);
    let swamp = ids(&g, &cards, 2, "Swamp")[0];
    let script = format!(
        "cast [Insatiable Hemophage]; add_cost mutate; t [Thelonite Hermit]; pay {swamp}..={}; choice; inst 0; settle_order; \
         restore; chk face_down [Thelonite Hermit]=n; chk pt [Thelonite Hermit]=3/3; chk kw [Thelonite Hermit]=Deathtouch,Flying,Mutate; chk hand 2=1",
        swamp + 2
    );
    run(&mut g, &cards, &script);
    let out = exported(&g);
    assert_eq!(out.dropped, []);
    let again = loaded_as_sent(&cards, &out.board);
    let names = ["Insatiable Hemophage", "?", "Dreamtail Heron"];
    assert_eq!([under(&g, 0), under(&again, 0)], [names, names]);

    // CR 701.37b, 702.140e: a copy of a pile exports as one of its top card,
    // with none of the facts only a card under that one can have.
    let places = "2B Dreamtail Heron*2; 2B Shameless Charlatan; 2B Grizzly Bears; 2B Fleecemane Lion; 2B Dark Impostor; 2C Clone; 2H Clone; libs Island*2";
    let (cards, mut board) = on_board(&[HERON, CHARLATAN, LION, DARK_IMPOSTOR, CLONE], places);
    cover(&mut board, 1);
    cover(&mut board, 0);
    board.battlefield[1].nothing_exiled = true;
    player(&mut board, 2).mana = [Color::U, Color::G, Color::W]
        .map(|c| (c, 20.into()))
        .into();
    let mut g = start(&cards, &board);
    let [a, b] = ids(&g, &cards, 2, "Clone")[..] else {
        panic!("not two Clones");
    };
    let script = format!(
        "cast {a}; finish; choice; pickc [Fleecemane Lion]; settle_stack; cast {b}; finish; choice; pickc [Dark Impostor]; settle_stack; \
         act {a}; finish; settle_stack; chk ctr {a}:+1=1"
    );
    run(&mut g, &cards, &script);
    let out = exported(&g);
    let source = Some(oracle_id(&cards, "Clone"));
    let lost = [4, 5].map(|row| {
        let at = BoardSubject::Card(out.board.battlefield[row].handle.clone());
        dropped(at, source, DropKind::CopiedValues)
    });
    assert_eq!(out.dropped, lost);
    loaded_as_sent(&cards, &out.board);
    // CR 701.37b: it stays monstrous as an exact copy of what can't be.
    let script = format!("act_grant {a}; t [Grizzly Bears]; finish; settle_stack; chk pt {a}=3/3");
    run(&mut g, &cards, &script);
    let out = exported(&g);
    assert_eq!(out.dropped, lost);
    loaded_as_sent(&cards, &out.board);
}

#[test]
fn an_export_names_what_it_leaves_out() {
    let places = "2B Ob Nixilis Reignited; 2B Grizzly Bears; 2B Island*3; 2B Mountain*2; 2B Forest; \
                  2H Tidal Wave; 2H Reckless Impulse; 2H Giant Growth; libs Plains*6";
    let (cards, mut board) = on_board(&[TIDAL_WAVE, RECKLESS_IMPULSE, OB_NIXILIS], places);
    board.battlefield[0].counters = vec![("loyalty".into(), 9.into())];
    let mut g = start(&cards, &board);
    let [ob, bears, wave, impulse, growth] = [
        "Ob Nixilis Reignited",
        "Grizzly Bears",
        "Tidal Wave",
        "Reckless Impulse",
        "Giant Growth",
    ]
    .map(|name| id(&g, &cards, 2, name));
    exec(&mut g, &format!("use {ob}.2 t=p0"));
    let used = exported(&g).dropped;
    let row = |at, name, kind| dropped(at, Some(oracle_id(&cards, name)), kind);
    let opponent = BoardSubject::Player(PlayerId(0));
    let emblem = row(opponent, "Ob Nixilis Reignited", DropKind::Emblem);
    let loyalty = row(card("0"), "Ob Nixilis Reignited", DropKind::UsedThisTurn);
    assert_eq!(used, [emblem.clone(), loyalty]);
    let lands = |name| ids(&g, &cards, 2, name)[0];
    let [island, mountain, forest] = ["Island", "Mountain", "Forest"].map(lands);
    let script = format!(
        "to_turn 0; to_turn 2; to Main; play {wave} pay={island}..={} check; play {impulse} pay={mountain}..={} check; cast {growth}; t {bears}; pay {forest}",
        island + 2,
        mountain + 1
    );
    exec(&mut g, &script);
    assert_eq!(export_board(&g).unwrap(), Err(NotNow::StackNotEmpty));
    exec(&mut g, "settle_stack; to Main2");

    let out = exported(&g);
    let mut sent = out.board.clone();
    let wall = sent.battlefield.last().unwrap().handle.clone();
    let [a, b] = [0, 1].map(|at| player(&mut sent, 2).exile[at].handle.clone());
    let playable = |at| {
        let at = BoardSubject::Card(at);
        row(at, "Reckless Impulse", DropKind::PlayPermission)
    };
    let expected = [
        playable(a),
        playable(b),
        row(card("1"), "Giant Growth", DropKind::TemporaryEffect),
        row(
            BoardSubject::Card(wall),
            "Tidal Wave",
            DropKind::DelayedTrigger,
        ),
        emblem,
    ];
    assert_eq!(out.dropped, expected);

    let mut loaded = start(&cards, &out.board);
    let again = exported(&loaded);
    assert_eq!((again.board, again.dropped), (out.board, vec![]));
    let smaller = id(&loaded, &cards, 2, "Grizzly Bears");
    check(&g, &format!("pt {bears}=5/5"));
    check(&loaded, &format!("pt {smaller}=2/2"));
    for seat in 0..4 {
        let (before, after) = (seen(&g, seat), seen(&loaded, seat));
        assert_eq!(before.len(), after.len());
        let changed = before.iter().filter(|row| !after.contains(row));
        assert_eq!(changed.count(), 1, "only the Bears differ for {seat}");
    }
    assert!(loaded.observe_seat(0).view.emblems.is_empty());
    exec(&mut loaded, "to End; settle_stack; chk tok 2=1");
}

/// CR 702.26a, 702.26g, 702.26n: Boots that phased out before their host come
/// back without it, and a stolen creature when its departed thief's turn would
/// have begun. CR 613.1b: one whose theft ended goes home as it phases in, and
/// one an Aura holds goes to whoever had it before the Aura.
#[test]
fn a_phased_out_permanent_that_returns_otherwise_is_named() {
    let cards = catalog(&[
        SWIFTFOOT_BOOTS,
        REALITY_RIPPLE,
        BLIND_WITH_ANGER,
        MIND_CONTROL,
        NATURALIZE,
    ]);
    let named = [
        ("BOOTS", 2, "Swiftfoot Boots"),
        ("DREADMAW", 2, "Colossal Dreadmaw"),
        ("BEARS", 3, "Grizzly Bears"),
        ("GIVEN", 0, "Isamaru, Hound of Konda"),
        ("OWN", 0, "Grizzly Bears"),
        ("BLIND", 0, "Blind with Anger"),
        ("RIPPLE", 2, "Reality Ripple"),
        ("OTHER", 3, "Reality Ripple"),
        ("CONTROL", 2, "Mind Control"),
        ("NATURALIZE", 2, "Naturalize"),
    ];
    let mut built = Board::from_catalog(cards.clone(), "board");
    for ((_, owner, name), controller) in named.iter().zip([2, 2, 3, 2, 0]) {
        built = built.card(name, *owner, controller, Zone::Battlefield);
    }
    for (_, owner, name) in &named[5..] {
        built = built.hand(*owner, name);
    }
    let mut board = sent(built.battlefield_n(2, "Forest", 2).libraries("Island", 3));
    board.battlefield[0].attached_to = host("2");
    for seat in [0, 2, 3] {
        player(&mut board, seat).mana = [(Color::U, 3.into()), (Color::R, 4.into())].into();
    }
    // `seats`: which of the first game's players each seat of `game` is.
    let run = |game: &mut Game, seats: &[PlayerId], script: &str| {
        let place = |seat| seats.iter().position(|kept| *kept == PlayerId(seat));
        let used = named.iter().filter(|(tag, ..)| script.contains(tag));
        let next = place(1).unwrap().to_string();
        let script = used.fold(
            script.replace("NEXT", &next),
            |script, (tag, seat, name)| {
                let seat = place(*seat).unwrap() as u8;
                script.replace(tag, &id(game, &cards, seat, name).to_string())
            },
        );
        exec(game, &script);
    };
    let play = |spell, target| format!("cast {spell}; t {target}; finish; settle_stack; ");
    let ripple = |target| play("RIPPLE", target);
    let apart = ripple("BOOTS") + "pass; " + &play("OTHER", "BEARS");
    let stolen = "pass 2; ".to_owned() + &play("BLIND", "DREADMAW") + &ripple("DREADMAW");
    let held = |target| play("CONTROL", target) + &ripple(target);
    let freed = "to_turn 3; to_turn 2; to Main; play NATURALIZE t=CONTROL check; chk ctrl ";
    let (given, own) = (&format!("{freed}GIVEN="), &format!("{freed}OWN="));
    let boots = "to_turn 3; chk phased BOOTS=";
    let sooner = "to_turn NEXT; chk phased DREADMAW=";
    let theirs = "to_turn 0; chk phased DREADMAW=n; chk ctrl DREADMAW=";
    let (gone, ended) = ("concede 0; req", "to_turn 3; to Main");
    let phase_in = |at| vec![(card(at), DropKind::PhaseIn)];
    let lasting = |at| vec![(card(at), DropKind::LastingEffect)];
    for (script, named, then, here, loaded) in [
        (apart, phase_in("0"), boots, "y", "n"),
        (stolen.clone() + gone, phase_in("1"), sooner, "n", "y"),
        (stolen + ended, lasting("1"), theirs, "2", "0"),
        (held("GIVEN"), lasting("3"), given, "2", "0"),
        (held("OWN"), vec![], own, "0", "0"),
    ] {
        let mut g = start(&cards, &board);
        let all: Vec<_> = g.seating().all().collect();
        run(&mut g, &all, &script);
        let out = exported(&g);
        let rows = out.dropped.iter().map(|row| (row.at.clone(), row.kind));
        let kinds = [DropKind::LastingEffect, DropKind::PhaseIn];
        let rows: Vec<_> = rows.filter(|(_, kind)| kinds.contains(kind)).collect();
        assert_eq!(rows, named, "{script}");
        run(&mut g, &all, &format!("{then}{here}"));
        let mut kept = start(&cards, &out.board);
        run(&mut kept, &out.seats, &format!("{then}{loaded}"));
    }
}

/// CR 607.2a, 607.3, 610.3: each card comes back to its owner, whoever's
/// ability exiled it, and one no permanent names stays.
#[test]
fn exiled_cards_return_when_what_exiled_them_leaves() {
    let raws = [OBLIVION_RING, BANISHING_LIGHT, NATURALIZE];
    let places = "2B Oblivion Ring; 2B Banishing Light; 0E Grizzly Bears; 1E Colossal Dreadmaw; 3E Sol Ring; 0E Isamaru, Hound of Konda; 2H Naturalize; libs Island*2";
    let (cards, mut board) = on_board(&raws, places);
    player(&mut board, 2).mana = [(Color::G, 2.into())].into();
    board.battlefield[0].links = exiled(&["2", "3"]);
    // Whether each seat's Sol Ring names Banishing Light as holding it.
    let held = |g: &Game| {
        [0, 1, 2, 3].map(|seat| {
            let view = g.observe_seat(seat).view;
            let rows = view.objects;
            let row = |name| rows.iter().find(|o| o.oracle_id == oracle_id(&cards, name));
            let ring = row("Sol Ring").unwrap();
            let relation = view.links.iter().find(|l| l.from == ring.handle);
            assert!(relation.is_none_or(|l| l.kind == VisibleLinkKind::UntilSourceLeaves));
            relation.is_some_and(|l| Some(&l.to) == row("Banishing Light").map(|o| &o.handle))
        })
    };
    for (by_light, leaves, [ring, light]) in [
        (&["4"][..], "Oblivion Ring", ["B", "E"]),
        (&["4"], "Banishing Light", ["E", "B"]),
        (&[], "Banishing Light", ["E", "E"]),
    ] {
        board.battlefield[1].links = exiled(by_light);
        board.battlefield[1].nothing_exiled = by_light.is_empty();
        let mut g = loaded_as_sent(&cards, &board);
        assert_eq!(held(&g), [!by_light.is_empty(); 4]);
        let script = format!(
            "chk stack=0; restore; cast [Naturalize]; t [{leaves}]; finish; settle_stack; recover; chk zone [Isamaru, Hound of Konda]=E; \
             chk zone [Grizzly Bears]={ring}; chk zone [Colossal Dreadmaw]={ring}; chk ctrl [Colossal Dreadmaw]=1; chk zone [Sol Ring]={light}; chk ctrl [Sol Ring]=3"
        );
        run(&mut g, &cards, &script);
        assert_eq!(held(&g), [!by_light.is_empty() && light == "E"; 4]);
    }
}

#[test]
fn a_card_exiled_in_a_game_exports_with_what_exiled_it() {
    let places = "0B Grizzly Bears; 2H Oblivion Ring; 2H Naturalize; libs Island*2";
    let (cards, mut board) = on_board(&[OBLIVION_RING, NATURALIZE], places);
    player(&mut board, 2).mana = [(Color::W, 3.into()), (Color::G, 2.into())].into();
    let mut g = start(&cards, &board);
    let script = "cast [Oblivion Ring]; finish; choice; pickc [Grizzly Bears]; settle_stack; chk zone [Grizzly Bears]=E";
    run(&mut g, &cards, script);
    let out = exported(&g);
    assert_eq!(out.dropped, []);
    let script = "cast [Naturalize]; t [Oblivion Ring]; finish; settle_stack; chk zone [Grizzly Bears]=B; chk ctrl [Grizzly Bears]=0";
    run(&mut loaded_as_sent(&cards, &out.board), &cards, script);
    // Only a board's own answer stands for the move that exiled a card.
    let unmoved = |state: &mut serde_json::Value| {
        let link = state["linked_exile"][0].as_object_mut().unwrap();
        link.remove("movement").unwrap();
    };
    reject_forged(&g, unmoved, "linked exile");
}

/// CR 603.8, 610.3, 707.2, 723.3c: no card these tokens copy is in the game.
#[test]
fn a_token_copy_has_all_of_its_cards_text() {
    let raws = [
        BANISHING_LIGHT,
        NATURALIZE,
        DARK_DEPTHS,
        FIRESINGER,
        CAPTIVE,
    ];
    let places = "2B Banishing Light; 2B Dark Depths; 2B Blazing Firesinger; 2B Ulvenwald Captive; \
                  0E Grizzly Bears; 2H Naturalize; libs Island*2";
    let (cards, mut board) = on_board(&raws, places);
    player(&mut board, 2).mana = [(Color::R, 6.into()), (Color::G, 2.into())].into();
    for permanent in &mut board.battlefield {
        if let BoardPermanentKind::Card { oracle_id } = &permanent.kind {
            permanent.kind = copy_of(oracle_id, None);
        }
    }
    board.battlefield[0].links = exiled(&["4"]);
    board.battlefield[1].counters = vec![("ice".into(), 1.into())];
    board.battlefield[2]
        .marks
        .give(Mark::flag(MarkName::Prepared));
    board.battlefield[3].back_face = true;
    let mut g = loaded_as_sent(&cards, &board);
    let other = oracle_id(&cards, "Naturalize");
    let forge = |state: &mut serde_json::Value| {
        state["tokens"][(1_u32 << 31).to_string()]["spec"]["board_oracle_id"] = other.into();
    };
    reject_forged(&g, forge, "snapshot board token");
    let script = "chk pt T3=4/6; recover; cast [Naturalize]; t T0; finish; settle_stack; chk zone T0=gone; chk zone [Grizzly Bears]=B; \
                  act T1; finish; settle; chk zone T1=gone; chk tok 2:Marit Lage=1; cast T4; finish; recover; settle_stack; chk bears T2=-";
    run(&mut g, &cards, script);
}

/// CR 707.2, 707.8a: only the copy of a Clone lacks the Captive's other face.
#[test]
fn a_token_copy_made_in_a_game_exports_and_is_copied_again() {
    let places =
        "2B Ulvenwald Captive; 2H Cackling Counterpart*2; 2H Clone; 2H Murder; libs Island*2";
    let (cards, mut board) = on_board(&[CAPTIVE, CACKLING_COUNTERPART, CLONE], places);
    let mana = [Color::U, Color::B, Color::G].map(|color| (color, 20.into()));
    player(&mut board, 2).mana = mana.into();
    let mut g = start(&cards, &board);
    let counterpart = ids(&g, &cards, 2, "Cackling Counterpart")[0];
    let script = format!(
        "cast {counterpart}; t [Ulvenwald Captive]; finish; settle_stack; cast [Clone]; finish; choice; pickc [Ulvenwald Captive]; settle_stack; \
         cast {}; t [Clone]; finish; settle_stack; cast [Murder]; t [Ulvenwald Captive]; finish; settle_stack",
        counterpart + 1
    );
    run(&mut g, &cards, &script);
    let mut out = exported(&g);
    let token = BoardSubject::Card(out.board.battlefield[2].handle.clone());
    let source = Some(oracle_id(&cards, "Cackling Counterpart"));
    assert_eq!(
        out.dropped,
        [dropped(token, source, DropKind::CopiedValues)]
    );

    out.board.battlefield.truncate(1);
    let caster = player(&mut out.board, 2);
    caster.hand = std::mem::take(&mut caster.graveyard);
    let mut again = start(&cards, &out.board);
    let script = format!(
        "cast {counterpart}; t T0; finish; settle_stack; act T1; finish; settle_stack; chk pt T1=4/6; recover"
    );
    run(&mut again, &cards, &script);
}

/// CR 607.2a, 707.2, 707.8, 707.9a: no card these copy is in the game, and
/// off the battlefield each is its own card again.
#[test]
fn a_card_that_is_a_copy_plays_on_and_leaves_as_itself() {
    let raws = [
        CLONE,
        COPY_ENCHANTMENT,
        PHYREXIAN_METAMORPH,
        PHANTASMAL_IMAGE,
        BANISHING_LIGHT,
        CAPTIVE,
        SPIKED_CORRIDOR,
        NATURALIZE,
    ];
    let places = "2B Clone*2; 2B Copy Enchantment; 2B Phyrexian Metamorph; 2B Phantasmal Image; \
                  0E Isamaru, Hound of Konda; 2H Lightning Bolt; 2H Murder; 2H Naturalize; libs Island*2";
    let (cards, mut board) = on_board(&raws, places);
    let mana = [Color::U, Color::B, Color::R, Color::G].map(|color| (color, 20.into()));
    player(&mut board, 2).mana = mana.into();
    let bear = "Grizzly Bears";
    let originals = [bear, bear, "Banishing Light", "Ulvenwald Captive", bear];
    for (permanent, name) in board.battlefield.iter_mut().zip(originals) {
        if let BoardPermanentKind::Card { oracle_id: own } = &permanent.kind {
            permanent.kind = copy_of(oracle_id(&cards, name), Some(own));
        }
    }
    let dies = "When this token dies, it deals 1 damage to any target.";
    let maker = [oracle_id(&cards, "Spiked Corridor")];
    add_token(&mut board, ("Devil", Color::R), Some(1), dies, &maker);
    let token = board.battlefield.pop().unwrap().kind;
    if let (BoardPermanentKind::Copy { of, .. }, BoardPermanentKind::Token(mut token)) =
        (&mut board.battlefield[1].kind, token)
    {
        (token.name, token.keywords) = ("Devil Token".into(), Some(vec![]));
        *of = BoardCopyOf::Token(token);
    }
    board.battlefield[2].links = exiled(&["5"]);
    board.battlefield[3].back_face = true;

    let mut g = loaded_as_sent(&cards, &board);
    let metamorph = g.obj(id(&g, &cards, 2, "Phyrexian Metamorph"));
    assert!((g.characteristics(metamorph).unwrap()).has_type(CardKind::Artifact));
    let clones = ids(&g, &cards, 2, "Clone");
    let (bears, devil) = (clones[0], clones[1]);
    let script = format!(
        "chk stack=0; chk pt {bears}=2/2; chk pt {devil}=1/1; chk pt [Phyrexian Metamorph]=4/6; recover; \
         cast [Murder]; t {bears}; finish; settle_stack; chk zone {bears}=G2; \
         cast [Naturalize]; t [Copy Enchantment]; finish; settle_stack; chk zone [Copy Enchantment]=G2; chk zone [Isamaru, Hound of Konda]=B; \
         cast [Lightning Bolt]; t {devil}; finish; to_choice; t [Phantasmal Image]; settle_stack; chk zone [Phantasmal Image]=G2; recover"
    );
    run(&mut g, &cards, &script);

    // CR 707.3: the Clone's own text doesn't make it an artifact.
    let mut out = exported(&g);
    assert_eq!(out.dropped, []);
    let caster = player(&mut out.board, 2);
    caster.hand = std::mem::take(&mut caster.graveyard);
    let mut again = start(&cards, &out.board);
    let script = format!(
        "cast {bears}; finish; choice; pickc [Phyrexian Metamorph]; settle_stack; chk pt {bears}=4/6"
    );
    run(&mut again, &cards, &script);
    let out = exported(&again);
    let source = Some(oracle_id(&cards, "Clone"));
    let expected = [dropped(card("0"), source, DropKind::CopiedValues)];
    assert_eq!(out.dropped, expected);
}

/// CR 614.12a, 708.8: turned face up, a manifested card was never asked.
#[test]
fn a_card_that_chose_nothing_exports_and_loads() {
    let cards = catalog(&[REALMWALKER]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .battlefield(2, "Realmwalker")
            .libraries("Island", 1),
    );
    board.battlefield[0].face_down = Some(BoardFaceDown::Manifest);
    player(&mut board, 2).mana = [(Color::G, 3.into())].into();
    let mut g = start(&cards, &board);
    let walker = id(&g, &cards, 2, "Realmwalker");
    exec(&mut g, &format!("face_up_cost {walker}; finish; req"));
    let out = exported(&g);
    assert_eq!(out.dropped, []);
    let shown = &out.board.battlefield[0];
    assert_eq!((shown.face_down, shown.nothing_chosen), (None, true));
    let loaded = start(&cards, &out.board);
    check(&loaded, &format!("pt {walker}=2/3"));
    assert_eq!(exported(&loaded), out);

    // CR 106.5: mana of a color never chosen is no mana.
    let cards = catalog(&[UTOPIA_SPRAWL]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .battlefield(2, "Forest")
            .battlefield(2, "Utopia Sprawl")
            .libraries("Island", 1),
    );
    board.battlefield[1].attached_to = host("0");
    board.battlefield[1].nothing_chosen = true;
    let mut g = start(&cards, &board);
    let forest = id(&g, &cards, 2, "Forest");
    exec(&mut g, &format!("mana {forest}; req; recover"));
    check(&g, "stack=0; mana 2=G:1");
}

/// CR 702.95. Pairing is optional and doesn't answer any exile question.
#[test]
fn soulbond_gives_both_creatures_double_strike() {
    let paladin = mtg_witness::record!("ded0316f-5eed-4a80-91ad-ca236fd16f01");
    let (cards, field) = on_board(&[paladin], "2B Silverblade Paladin; libs Island*2");
    loaded_as_sent(&cards, &field);
    mtg_witness::run_cases(&[(
        "CR 702.95a: the second trigger can pair with the entering creature",
        &[paladin],
        "any; 0B Silverblade Paladin; 0H Grizzly Bears; 0B Forest*2; libs Island*2",
        "cast 1; pay 2,3; choice; restore; pickc 1; settle_stack",
        "kw 1=double strike",
    )]);
    let (cards, mut board) = on_board(
        &[paladin],
        "2B Grizzly Bears; 2B Colossal Dreadmaw; 2H Silverblade Paladin; libs Island*2",
    );
    player(&mut board, 2).mana = [(Color::W, 3.into())].into();
    let mut g = start(&cards, &board);
    run(
        &mut g,
        &cards,
        "cast [Silverblade Paladin]; finish; choice; restore; pickc [Grizzly Bears]; settle_stack; recover; \
         chk kw [Grizzly Bears]=double strike; chk kw [Silverblade Paladin]=double strike,soulbond",
    );
    let view = g.observe_seat(0).view;
    assert!(
        matches!(view.links.as_slice(), [l] if l.kind == VisibleLinkKind::Paired && !l.gives.is_empty())
    );
    loaded_as_sent(&cards, &exported(&g).board);

    // CR 702.95e. A board drops temporary animation, so the pair ends on load.
    let vault = mtg_witness::record!(witness_only "6b3cc59a-7ea5-4eb5-9bf9-5a9c07f80e2b");
    let (cards, mut board) = on_board(
        &[paladin, vault],
        "2B Mutavault; 2H Silverblade Paladin; libs Island*2",
    );
    player(&mut board, 2).mana = [(Color::W, 4.into())].into();
    let mut g = start(&cards, &board);
    run(
        &mut g,
        &cards,
        "act [Mutavault]; finish; settle_stack; cast [Silverblade Paladin]; finish; choice; pickc [Mutavault]; settle_stack; chk kw [Mutavault]=double strike",
    );
    let again = start(&cards, &exported(&g).board);
    assert!(again.observe_seat(2).view.links.is_empty());
}

/// CR 702.99. The stolen host's controller casts each copy.
#[test]
fn a_stolen_creature_carries_two_encoded_spells() {
    let cards = catalog(&[
        mtg_witness::record!("649d983a-e861-4893-8ae8-fb0a22cfad0a"),
        mtg_witness::record!("30b533a3-afc3-4500-a8f0-54e84301988f"),
    ]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .card("Grizzly Bears", 0, 2, Zone::Battlefield)
            .hand(2, "Last Thoughts")
            .hand(2, "Stolen Identity")
            .libraries("Island", 4),
    );
    player(&mut board, 2).mana = [(Color::U, 10.into())].into();
    let mut g = start(&cards, &board);
    run(
        &mut g,
        &cards,
        "cast [Last Thoughts]; finish; choice; restore; pickc [Grizzly Bears]; settle_stack; recover; chk zone [Last Thoughts]=E; \
         cast [Stolen Identity]; t [Grizzly Bears]; finish; choice; pickc [Grizzly Bears]; settle_stack; recover",
    );
    let view = g.observe_seat(0).view;
    assert!(
        matches!(view.links.as_slice(), [a,b] if a.from != b.from && a.to == b.to && [a,b].iter().all(|l| l.kind == VisibleLinkKind::Encoded && !l.gives.is_empty()))
    );
    loaded_as_sent(&cards, &exported(&g).board);
    run(
        &mut g,
        &cards,
        "to Attackers; atk [Grizzly Bears]->1; pass 4; blk -; choice; restore; order 1,0; choice; flag accept; choice; pick 1; \
         choice; flag accept; choice; pick 1; t [Grizzly Bears]; settle_stack; recover; chk hand 2=2; chk tok 2=2",
    );
}
