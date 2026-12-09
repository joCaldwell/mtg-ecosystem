//! CAP-54 cell 1: "becomes the color of your choice until end of turn".
//! The colour is named as the ability resolves (CR 608.2d), so every
//! player gets priority first; the choice offers the five colours and never
//! colorless (CR 105.1, 105.2c, 105.4). The new colour replaces the
//! object's colours in layer 5 (CR 105.3, 613.1e), is saved as the effect
//! begins (CR 608.2h), the later of two setters wins (CR 613.7), and the
//! effect ends at cleanup (CR 514.2).
//!
//! CAP-54 cell 2: Shifting Sky's static "are the chosen color" reads the
//! color its source chose as it entered (CR 607.2d, 614.12) and applies in
//! layer 5 in timestamp order with resolved setters (CR 613.7, 613.7a).
//!
//! CAP-54 cell 3: "the color or colors of your choice" names one to five
//! colors as the effect is applied (CR 105.4, 608.2d); the object becomes
//! exactly those colors.
//!
//! CAP-61 cell 3: Painter's Servant adds the chosen color to cards in every
//! zone, spells and permanents (CR 105.3, 611.3a, 613.1e); a later setter
//! replaces the result (CR 613.7).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{
    Change, ChangeOp, ColorsValue, StaticEffect, Tiers, ValueKind, definition_tiers,
};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "{T}: Target creature becomes the color of your choice until end of turn."
const TIDAL_VISIONARY: &str = record!("8fc72080-8d4d-427d-ae30-065bc8ee9a28");
/// "{T}: Target permanent becomes the color of your choice until end of turn."
const DISTORTING_LENS: &str = record!("9c9579c5-7edf-41ca-8595-713ca9245576");
/// A black and green creature with no abilities.
const YARGLE_AND_MULTANI: &str = record!("980e1721-3717-4425-95a4-938dbf2ac661");
/// "{2}, {T}: Target permanent you control becomes the color of your
/// choice. (This effect lasts indefinitely.)"
const ALCHORS_TOMB: &str = record!("61473d8e-45f1-4753-918d-04918a466031");
/// "As this enchantment enters, choose a color. All nonland permanents are
/// the chosen color."
const SHIFTING_SKY: &str = record!("4634fd4e-5b38-4cfb-ab73-bf3b14b3bdee");
/// "As this creature enters, choose a color. All cards that aren't on the
/// battlefield, spells, and permanents are the chosen color in addition to
/// their other colors."
const PAINTERS_SERVANT: &str = record!("baf93873-35e6-4bf2-bdcc-78a5206422fb");
/// "When Llawan enters, return all blue creatures your opponents control to
/// their owners' hands. Your opponents can't cast blue creature spells."
const LLAWAN: &str = record!("55f9a9a2-2842-4555-8b54-03aebc8d6fb8");
/// "Destroy target artifact or enchantment."
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
/// "{T}: Target creature becomes the color or colors of your choice until
/// end of turn."
const SCUTTLEMUTT: &str = record!("564c785b-c2fb-4857-a5bf-a14ae2cf6c93");
/// "Target creature becomes the color or colors of your choice until end of
/// turn. Draw a card."
const QUICKCHANGE: &str = record!("77f34281-6f93-4043-a13d-8d83014e7620");
/// "Target permanent becomes the color or colors of your choice. (This
/// effect lasts indefinitely.)"
const PRISMATIC_LACE: &str = record!("d4a3c9a5-3c91-4135-a19d-98eb5bcf5e00");
/// "Destroy target nonartifact, nonblack creature. It can't be regenerated."
const TERROR: &str = record!("b81f041d-98db-4408-9472-c483e4a502bc");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const FIVE: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

// Card ids, in board order.
const VISIONARY: u32 = 0;
const YARGLE: u32 = 2;
const BEARS: u32 = 3;
const TERROR_CARD: u32 = 4;
const SWAMPS: [u32; 2] = [5, 6];
const TOMB: u32 = 7;

fn catalog() -> Catalog {
    catalog_of(&[
        (TIDAL_VISIONARY, Tiers::EXECUTES),
        (DISTORTING_LENS, Tiers::EXECUTES),
        (YARGLE_AND_MULTANI, Tiers::ALL),
        (TERROR, Tiers::EXECUTES),
        (ALCHORS_TOMB, Tiers::EXECUTES),
    ])
}

/// The witness catalog plus `cards`, each lowered at its expected tiers.
fn catalog_of(cards: &[(&str, Tiers)]) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for &(raw, tiers) in cards {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("chosen colour witness did not lower: {result:?}")
        };
        definition.validate().unwrap();
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            tiers,
            "{}",
            definition.name
        );
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

/// Seat 0's precombat main: Tidal Visionary, Distorting Lens, seat 1's
/// Yargle and Multani, seat 0's Grizzly Bears, Terror in hand, two
/// Swamps and Alchor's Tomb.
fn game() -> Game {
    let board = Board::new(catalog(), "cap54-chosen-colour")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Tidal Visionary", 0, 0, false)
        .permanent_or_hand("Distorting Lens", 0, 0, false)
        .permanent_or_hand("Yargle and Multani", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Terror", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Alchor's Tomb", 0, 0, false);
    let mut g = Game::with_trace(
        board.libraries("Island", 8).seed([54; 32]).prepare(),
        TraceMode::Detailed,
    );
    Driver::request(&mut g, u64::MAX);
    g
}

fn object(g: &Game, card: u32) -> ObjectId {
    Driver::object(g, card)
}

fn colors(g: &Game, card: u32) -> Vec<Color> {
    g.characteristics(object(g, card)).unwrap().colors
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable_pending(g);
}

/// Seat 0 activates `source`'s ability at `target`.
fn activate(g: &mut Game, source: u32, target: u32) {
    let d = Driver::request(g, u64::MAX);
    assert_eq!((d.reason.clone(), d.player), (Reason::Priority, P0));
    Driver::action(
        g,
        Action::ActivateAbility {
            object: object(g, source),
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let target = object(g, target);
    g.respond(d.player, d.id, d.targets(vec![target])).unwrap();
}

/// Pass priority until the colour is asked.
fn colour_ask(g: &mut Game, quantum: u64) -> Decision<Rules> {
    for _ in 0..8 {
        let d = Driver::request(g, quantum);
        if d.reason != Reason::Priority {
            assert_eq!(
                d.reason,
                Reason::ChooseValue {
                    kind: ValueKind::Colors
                },
                "{d:?}"
            );
            return d;
        }
        Driver::pass(g);
    }
    panic!("no colour asked");
}

fn name(g: &mut Game, d: &Decision<Rules>, color: Color) {
    let answer = d.pick_one(&Candidate::Color { color }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

/// Pass until the stack is empty, then prove recovery from the journal.
fn settle(g: &mut Game) {
    for _ in 0..12 {
        let d = Driver::request(g, 1);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            assert_restorable(g);
            assert_recoverable((&*g).into());
            return;
        }
        Driver::pass(g);
    }
    panic!("stack never emptied");
}

fn next_turn(g: &mut Game) {
    let turn = g.state.rules.turn.number;
    for _ in 0..100 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.turn.number > turn {
            return;
        }
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![]),
            ref reason => panic!("unexpected turn boundary {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("cleanup did not finish");
}

/// CR 608.2d: the colour is named as the ability resolves, after every
/// player had priority with the ability on the stack. The five colours are
/// offered, colorless is not (CR 105.2c), and the black-green creature
/// becomes exactly the one named colour until cleanup (CR 105.3, 514.2).
#[test]
fn tidal_visionary_names_one_colour_as_it_resolves() {
    for quantum in [1, u64::MAX] {
        let mut g = game();
        activate(&mut g, VISIONARY, YARGLE);
        Driver::pass(&mut g);
        // An opponent holds priority before any colour exists.
        let d = Driver::request(&mut g, quantum);
        assert_eq!((d.reason.clone(), d.player), (Reason::Priority, P1));
        assert_eq!(g.state.rules.stack.len(), 1);
        assert_eq!(colors(&g, YARGLE), [Color::B, Color::G]);
        let d = colour_ask(&mut g, quantum);
        assert_eq!(d.player, P0);
        let offered: Vec<_> = d
            .candidates
            .iter()
            .map(|candidate| match candidate {
                Candidate::Color { color } => *color,
                other => panic!("not a colour: {other:?}"),
            })
            .collect();
        assert_eq!(offered, FIVE);
        assert!(matches!(&d.shape, Shape::Pick { slots, .. }
            if matches!(slots.as_slice(), [slot] if (slot.min, slot.max) == (1, 1))));
        // A restore with the ask open.
        checked(&g);
        name(&mut g, &d, Color::U);
        settle(&mut g);
        assert_eq!(colors(&g, YARGLE), [Color::U]);
        // Only the target changes.
        assert_eq!(colors(&g, BEARS), [Color::G]);
        assert_eq!(colors(&g, VISIONARY), [Color::U]);
        next_turn(&mut g);
        assert_eq!(colors(&g, YARGLE), [Color::B, Color::G]);
        assert_restorable(&g);
    }
}

/// Alchor's Tomb: the named colour lasts indefinitely (CR 611.2a), past
/// cleanup and into later turns.
#[test]
fn alchors_tomb_colour_lasts_indefinitely() {
    let mut g = game();
    let tomb = object(&g, TOMB);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: tomb,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let d = Driver::request(&mut g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    // Only a permanent seat 0 controls.
    assert!(!d.candidates.contains(&Candidate::Object {
        object: object(&g, YARGLE)
    }));
    let bears = object(&g, BEARS);
    g.respond(d.player, d.id, d.targets(vec![bears])).unwrap();
    Driver::pay(&mut g, &SWAMPS);
    let d = colour_ask(&mut g, u64::MAX);
    name(&mut g, &d, Color::W);
    settle(&mut g);
    assert_eq!(colors(&g, BEARS), [Color::W]);
    next_turn(&mut g);
    next_turn(&mut g);
    assert_eq!(colors(&g, BEARS), [Color::W]);
    assert_restorable(&g);
}

/// CR 115.1, 601.2c: Terror's "nonblack" filter reads the current colour.
/// The black creature is no target until it is named blue; Terror then
/// destroys it.
#[test]
fn a_colour_filter_sees_the_named_colour() {
    let mut g = game();
    let yargle = object(&g, YARGLE);
    Driver::cast(&mut g, CardId(TERROR_CARD));
    let d = Driver::request(&mut g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    assert!(!d.candidates.contains(&Candidate::Object { object: yargle }));
    // Start over: name it blue first.
    let mut g = game();
    activate(&mut g, VISIONARY, YARGLE);
    let d = colour_ask(&mut g, u64::MAX);
    name(&mut g, &d, Color::U);
    settle(&mut g);
    Driver::cast(&mut g, CardId(TERROR_CARD));
    let d = Driver::request(&mut g, u64::MAX);
    assert!(d.candidates.contains(&Candidate::Object { object: yargle }));
    g.respond(d.player, d.id, d.targets(vec![yargle])).unwrap();
    Driver::pay(&mut g, &SWAMPS);
    settle(&mut g);
    assert_eq!(
        g.state.rules.objects[&CardId(YARGLE)].zone,
        Zone::Graveyard { owner: P1 }
    );
}

// Shifting Sky board card ids, in board order.
const SKY: u32 = 0;
const SKY_YARGLE: u32 = 1;
const SKY_BEARS: u32 = 2;
const SKY_LENS: u32 = 3;
const SKY_VISIONARY: u32 = 4;
const SKY_ISLANDS: [u32; 3] = [5, 6, 7];
const LATE_BEARS: u32 = 8;
const FORESTS: [u32; 4] = [9, 10, 11, 12];
const NATURALIZE_CARD: u32 = 13;

/// Seat 0's precombat main: Shifting Sky in hand (or already on the
/// battlefield with no entry choice), seat 1's Yargle and Multani, seat
/// 0's Grizzly Bears, Distorting Lens, Tidal Visionary, three Islands,
/// Grizzly Bears and Naturalize in hand, and four Forests.
fn sky_game(sky_in_hand: bool) -> Game {
    let catalog = catalog_of(&[
        (SHIFTING_SKY, Tiers::EXECUTES),
        (TIDAL_VISIONARY, Tiers::EXECUTES),
        (DISTORTING_LENS, Tiers::EXECUTES),
        (YARGLE_AND_MULTANI, Tiers::ALL),
        (NATURALIZE, Tiers::EXECUTES),
    ]);
    let mut board = Board::new(catalog, "cap54-shifting-sky")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Shifting Sky", 0, 0, sky_in_hand)
        .permanent_or_hand("Yargle and Multani", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Distorting Lens", 0, 0, false)
        .permanent_or_hand("Tidal Visionary", 0, 0, false);
    for _ in SKY_ISLANDS {
        board = board.permanent_or_hand("Island", 0, 0, false);
    }
    board = board.permanent_or_hand("Grizzly Bears", 0, 0, true);
    for _ in FORESTS {
        board = board.permanent_or_hand("Forest", 0, 0, false);
    }
    let board = board.permanent_or_hand("Naturalize", 0, 0, true);
    let mut g = Game::with_trace(
        board.libraries("Island", 8).seed([54; 32]).prepare(),
        TraceMode::Detailed,
    );
    Driver::request(&mut g, u64::MAX);
    g
}

/// Seat 0 casts Shifting Sky and names `color` as it enters (CR 614.12),
/// restoring with the entry choice open.
fn cast_sky(g: &mut Game, color: Color, quantum: u64) {
    cast_naming(g, SKY, &SKY_ISLANDS, color, quantum);
}

/// Seat 0 casts `card` with `lands` and names `color` as it enters.
fn cast_naming(g: &mut Game, card: u32, lands: &[u32], color: Color, quantum: u64) {
    Driver::cast(g, CardId(card));
    Driver::pay(g, lands);
    for _ in 0..8 {
        let d = Driver::request(g, quantum);
        if d.candidates.contains(&Candidate::Color { color }) {
            // CR 105.1: the five colors, never colorless.
            assert!(!d.candidates.contains(&Candidate::Color { color: Color::C }));
            checked(g);
            name(g, &d, color);
            settle(g);
            return;
        }
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        Driver::pass(g);
    }
    panic!("{card} asked no color");
}

/// Seat 0 casts `card` from hand, paying with `lands`, aimed at `target`.
fn cast_from_hand(g: &mut Game, card: u32, target: Option<u32>, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    if let Some(target) = target {
        let d = Driver::request(g, u64::MAX);
        assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
        let target = object(g, target);
        g.respond(d.player, d.id, d.targets(vec![target])).unwrap();
    }
    Driver::pay(g, lands);
    settle(g);
}

/// CR 105.3, 613.1e: Shifting Sky makes every nonland permanent of every
/// player the chosen color: creatures, a colorless artifact and itself,
/// but no land. A permanent that enters later is that color at once
/// (CR 611.3a), and the printed colors return when Shifting Sky leaves.
#[test]
fn shifting_sky_colours_every_nonland_permanent() {
    for quantum in [1, u64::MAX] {
        let mut g = sky_game(true);
        cast_sky(&mut g, Color::U, quantum);
        for card in [SKY, SKY_YARGLE, SKY_BEARS, SKY_LENS, SKY_VISIONARY] {
            assert_eq!(colors(&g, card), [Color::U], "card {card}");
        }
        for land in SKY_ISLANDS.into_iter().chain(FORESTS) {
            assert!(colors(&g, land).is_empty(), "land {land}");
        }
        cast_from_hand(&mut g, LATE_BEARS, None, &FORESTS[..2]);
        assert_eq!(colors(&g, LATE_BEARS), [Color::U]);
        cast_from_hand(&mut g, NATURALIZE_CARD, Some(SKY), &FORESTS[2..]);
        assert_eq!(
            g.state.rules.objects[&CardId(SKY)].zone,
            Zone::Graveyard { owner: P0 }
        );
        assert_eq!(colors(&g, SKY_YARGLE), [Color::B, Color::G]);
        assert_eq!(colors(&g, SKY_BEARS), [Color::G]);
        assert_eq!(colors(&g, LATE_BEARS), [Color::G]);
        assert!(colors(&g, SKY_LENS).is_empty());
    }
}

/// CR 613.7: a resolved color change later than Shifting Sky's static
/// decides; one earlier than Shifting Sky's entry (CR 613.7a) does not.
#[test]
fn the_later_of_the_static_and_a_resolved_change_decides() {
    let mut g = sky_game(true);
    cast_sky(&mut g, Color::U, u64::MAX);
    activate(&mut g, SKY_VISIONARY, SKY_YARGLE);
    let d = colour_ask(&mut g, u64::MAX);
    name(&mut g, &d, Color::R);
    settle(&mut g);
    assert_eq!(colors(&g, SKY_YARGLE), [Color::R]);
    assert_eq!(colors(&g, SKY_BEARS), [Color::U]);

    let mut g = sky_game(true);
    activate(&mut g, SKY_VISIONARY, SKY_YARGLE);
    let d = colour_ask(&mut g, u64::MAX);
    name(&mut g, &d, Color::R);
    settle(&mut g);
    assert_eq!(colors(&g, SKY_YARGLE), [Color::R]);
    cast_sky(&mut g, Color::W, u64::MAX);
    assert_eq!(colors(&g, SKY_YARGLE), [Color::W]);
    // The earlier effect still lasts until cleanup, under the static.
    assert_eq!(g.state.rules.effects.len(), 1);
}

/// CR 607.2d: a Shifting Sky put onto the battlefield without entering
/// through its replacement chose no color, so it changes nothing.
#[test]
fn shifting_sky_with_no_chosen_colour_changes_nothing() {
    let g = sky_game(false);
    assert!(
        g.current(object(&g, SKY))
            .unwrap()
            .entry_selection
            .is_none()
    );
    assert_eq!(colors(&g, SKY_YARGLE), [Color::B, Color::G]);
    assert_eq!(colors(&g, SKY_BEARS), [Color::G]);
    assert!(colors(&g, SKY_LENS).is_empty());
    assert_eq!(colors(&g, SKY), [Color::U]);
    assert_restorable(&g);
    assert_recoverable((&g).into());
}

/// Interaction, CR 115.1, 601.2c: Terror's "nonblack" reads the static's
/// color. Shifting Sky names blue, so the black-green creature becomes a
/// legal target and is destroyed; its last known blue is admitted though
/// Shifting Sky is the catalog's only color setter.
#[test]
fn terror_destroys_what_shifting_sky_made_blue() {
    let catalog = catalog_of(&[
        (SHIFTING_SKY, Tiers::EXECUTES),
        (YARGLE_AND_MULTANI, Tiers::ALL),
        (TERROR, Tiers::EXECUTES),
    ]);
    // Ids: Shifting Sky 0, Yargle 1, Terror 2, Swamps 3 and 4, Islands 5-7.
    let mut board = Board::new(catalog, "cap54-sky-terror")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Shifting Sky", 0, 0, true)
        .permanent_or_hand("Yargle and Multani", 1, 1, false)
        .permanent_or_hand("Terror", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false);
    for _ in SKY_ISLANDS {
        board = board.permanent_or_hand("Island", 0, 0, false);
    }
    let mut g = Game::with_trace(
        board.libraries("Island", 8).seed([54; 32]).prepare(),
        TraceMode::Detailed,
    );
    Driver::request(&mut g, u64::MAX);
    let yargle = object(&g, SKY_YARGLE);
    cast_sky(&mut g, Color::U, u64::MAX);
    assert_eq!(colors(&g, SKY_YARGLE), [Color::U]);
    Driver::cast(&mut g, CardId(2));
    let d = Driver::request(&mut g, u64::MAX);
    assert!(d.candidates.contains(&Candidate::Object { object: yargle }));
    g.respond(d.player, d.id, d.targets(vec![yargle])).unwrap();
    Driver::pay(&mut g, &[3, 4]);
    settle(&mut g);
    assert_eq!(
        g.state.rules.objects[&CardId(SKY_YARGLE)].zone,
        Zone::Graveyard { owner: P1 }
    );
}

fn lowered(raw: &str) -> mtg_contracts::Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("did not lower: {result:?}")
    };
    *definition
}

/// Shifting Sky lowers its colour as the source's entry choice. Negative
/// neighbours: without an entry color choice the static is refused, and a
/// resolving setter cannot read a source's entry choice (CR 607.2d).
#[test]
fn a_source_chosen_colour_needs_its_entry_choice_and_a_static() {
    let sky = lowered(SHIFTING_SKY);
    let sets_chosen = |d: &mtg_contracts::Definition| {
        d.static_abilities.iter().any(|a| {
            matches!(&a.effect, StaticEffect::Continuous { changes, .. }
                if changes == &[Change::Colors { op: ChangeOp::Set, colors: ColorsValue::SourceChosen {} }])
        })
    };
    assert!(sets_chosen(&sky));
    sky.validate().unwrap();
    // The same card choosing a creature type instead of a color.
    let mut unchosen = sky.clone();
    for ability in &mut unchosen.static_abilities {
        if let StaticEffect::ChooseOnEntry { choice } = &mut ability.effect {
            *choice = mtg_contracts::kir::EntryChoiceSpec::CreatureType;
        }
    }
    assert!(sets_chosen(&unchosen));
    assert_eq!(
        unchosen.validate().unwrap_err(),
        "cell:static:continuous-change"
    );

    let mut visionary = lowered(TIDAL_VISIONARY);
    let program = serde_json::to_string(&visionary.activated[0]).unwrap();
    visionary.activated[0] = serde_json::from_str(&source_chosen(&program)).unwrap();
    assert!(
        visionary
            .validate()
            .unwrap_err()
            .contains("source-chosen colors outside a static")
    );
}

/// The one `{"value":"chosen","var":N}` in `json` becomes
/// `{"value":"source_chosen"}`.
fn source_chosen(json: &str) -> String {
    let start = json.find(r#"{"value":"chosen","var":"#).unwrap();
    let end = start + json[start..].find('}').unwrap() + 1;
    format!(
        "{}{}{}",
        &json[..start],
        r#"{"value":"source_chosen"}"#,
        &json[end..]
    )
}

// Cell 3 board card ids, in board order.
const MUTT: u32 = 0;
const MANY_YARGLE: u32 = 1;
const MANY_LENS: u32 = 2;
const QUICKCHANGE_CARD: u32 = 3;
const LACE: u32 = 4;
const MANY_ISLANDS: [u32; 2] = [5, 6];

/// Seat 0's precombat main: Scuttlemutt, seat 1's Yargle and Multani,
/// Distorting Lens, Quickchange and Prismatic Lace in hand, two Islands.
fn many_game() -> Game {
    let catalog = catalog_of(&[
        (SCUTTLEMUTT, Tiers::EXECUTES),
        (QUICKCHANGE, Tiers::EXECUTES),
        (PRISMATIC_LACE, Tiers::EXECUTES),
        (YARGLE_AND_MULTANI, Tiers::ALL),
        (DISTORTING_LENS, Tiers::EXECUTES),
    ]);
    let board = Board::new(catalog, "cap54-chosen-colours")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Scuttlemutt", 0, 0, false)
        .permanent_or_hand("Yargle and Multani", 1, 1, false)
        .permanent_or_hand("Distorting Lens", 0, 0, false)
        .permanent_or_hand("Quickchange", 0, 0, true)
        .permanent_or_hand("Prismatic Lace", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false);
    let mut g = Game::with_trace(
        board.libraries("Island", 8).seed([54; 32]).prepare(),
        TraceMode::Detailed,
    );
    Driver::request(&mut g, u64::MAX);
    g
}

/// CR 105.4, 608.2d: "the color or colors of your choice" asks for one to
/// five of the five colors as the effect is applied; zero is refused, and
/// the target becomes exactly the chosen colors, which every seat sees. A
/// spell, an ability and a noncreature (artifact) recipient; the "until end
/// of turn" ones end at cleanup (CR 514.2), Prismatic Lace's lasts (CR
/// 611.2a).
#[test]
fn the_color_or_colors_of_your_choice() {
    struct Row {
        start: fn(&mut Game),
        target: u32,
        chosen: &'static [Color],
        before: &'static [Color],
        after_turn: &'static [Color],
    }
    let rows = [
        Row {
            start: |g| {
                Driver::cast(g, CardId(QUICKCHANGE_CARD));
                let d = Driver::request(g, u64::MAX);
                let target = object(g, MANY_YARGLE);
                g.respond(d.player, d.id, d.targets(vec![target])).unwrap();
                Driver::pay(g, &MANY_ISLANDS);
            },
            target: MANY_YARGLE,
            chosen: &[Color::U, Color::R],
            before: &[Color::B, Color::G],
            after_turn: &[Color::B, Color::G],
        },
        Row {
            start: |g| {
                let source = object(g, MUTT);
                Driver::action(
                    g,
                    Action::ActivateAbility {
                        object: source,
                        ability: ActivatedAbilityIdentity::Printed { index: 0 },
                    },
                );
                let d = Driver::request(g, u64::MAX);
                let target = object(g, MANY_YARGLE);
                g.respond(d.player, d.id, d.targets(vec![target])).unwrap();
            },
            target: MANY_YARGLE,
            chosen: &FIVE,
            before: &[Color::B, Color::G],
            after_turn: &[Color::B, Color::G],
        },
        Row {
            start: |g| {
                Driver::cast(g, CardId(LACE));
                let d = Driver::request(g, u64::MAX);
                let target = object(g, MANY_LENS);
                g.respond(d.player, d.id, d.targets(vec![target])).unwrap();
                Driver::pay(g, &MANY_ISLANDS[..1]);
            },
            target: MANY_LENS,
            chosen: &[Color::W, Color::G],
            before: &[],
            after_turn: &[Color::W, Color::G],
        },
    ];
    for row in rows {
        let mut g = many_game();
        (row.start)(&mut g);
        let d = colour_ask(&mut g, u64::MAX);
        assert!(matches!(&d.shape, Shape::Pick { slots, .. }
            if matches!(slots.as_slice(), [slot] if (slot.min, slot.max) == (1, 5))));
        assert_eq!(colors(&g, row.target), row.before);
        let pick = |colors: &[Color]| Answer::Pick {
            picks: vec![
                colors
                    .iter()
                    .map(|c| FIVE.iter().position(|f| f == c).unwrap() as u32)
                    .collect(),
            ],
        };
        assert!(g.respond(d.player, d.id, pick(&[])).is_err());
        checked(&g);
        g.respond(d.player, d.id, pick(row.chosen)).unwrap();
        settle(&mut g);
        assert_eq!(colors(&g, row.target), row.chosen);
        let name = if row.target == MANY_LENS {
            "Distorting Lens"
        } else {
            "Yargle and Multani"
        };
        for seat in [P0, P1] {
            let QueryResult::Complete(QueryValue::Observation(observation)) =
                g.observe(seat, Budget::new(u64::MAX))
            else {
                panic!("expected permitted observation");
            };
            let seen = observation.view.objects.iter().find(|o| {
                o.names
                    .as_ref()
                    .is_some_and(|names| names.iter().any(|n| n == name))
            });
            assert_eq!(
                seen.and_then(|o| o.characteristics.as_ref())
                    .map(|c| c.colors.as_slice()),
                Some(row.chosen),
                "seat {seat:?}"
            );
        }
        next_turn(&mut g);
        assert_eq!(colors(&g, row.target), row.after_turn);
    }
}

/// CR 105.3, 611.3a, 613.1e: Painter's Servant names blue and adds it to
/// permanents (a land too), cards in hand and graveyard, and a spell as it
/// is cast. Seat 1 still sees nothing of seat 0's hand. Seat 1's Llawan
/// now stops seat 0 casting the green creature (CR 601.3). A later
/// "becomes the color of your choice" replaces the added blue (CR 613.7).
#[test]
fn painters_servant_adds_its_colour_everywhere() {
    const PAINTER: u32 = 0;
    const YARGLE: u32 = 1;
    const VISIONARY: u32 = 2;
    const HAND_BEARS: u32 = 3;
    const DEAD_BEARS: u32 = 4;
    const ISLANDS: [u32; 2] = [5, 6];
    const FORESTS: [u32; 2] = [7, 8];
    const BOLT: u32 = 10;
    const MOUNTAIN: u32 = 11;
    let catalog = catalog_of(&[
        (PAINTERS_SERVANT, Tiers::EXECUTES),
        (LLAWAN, Tiers::EXECUTES),
        (TIDAL_VISIONARY, Tiers::EXECUTES),
        (YARGLE_AND_MULTANI, Tiers::ALL),
    ]);
    let board = Board::new(catalog, "cap61-painters-servant")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Painter's Servant", 0, 0, true)
        .permanent_or_hand("Yargle and Multani", 1, 1, false)
        .permanent_or_hand("Tidal Visionary", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Llawan, Cephalid Empress", 1, 1, false)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false);
    let mut g = Game::with_trace(
        board.libraries("Island", 8).seed([61; 32]).prepare(),
        TraceMode::Detailed,
    );
    Driver::request(&mut g, u64::MAX);
    cast_naming(&mut g, PAINTER, &ISLANDS, Color::U, u64::MAX);
    for (card, expected) in [
        (PAINTER, &[Color::U][..]),
        (YARGLE, &[Color::U, Color::B, Color::G]),
        (VISIONARY, &[Color::U]),
        (HAND_BEARS, &[Color::U, Color::G]),
        (DEAD_BEARS, &[Color::U, Color::G]),
        (FORESTS[0], &[Color::U]),
    ] {
        assert_eq!(colors(&g, card), expected, "card {card}");
    }
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        g.observe(P1, Budget::new(u64::MAX))
    else {
        panic!("expected permitted observation");
    };
    assert!(observation.view.objects.iter().all(|o| {
        o.zone != (Zone::Hand { owner: P0 }) || (o.characteristics.is_none() && o.names.is_none())
    }));

    let d = Driver::request(&mut g, u64::MAX);
    let cast = |card| Candidate::Action {
        action: Action::Cast {
            card: object(&g, card),
        },
    };
    assert!(d.candidates.contains(&cast(BOLT)));
    assert!(!d.candidates.contains(&cast(HAND_BEARS)));

    Driver::cast(&mut g, CardId(BOLT));
    let d = Driver::request(&mut g, u64::MAX);
    let target = object(&g, YARGLE);
    g.respond(d.player, d.id, d.targets(vec![target])).unwrap();
    Driver::pay(&mut g, &[MOUNTAIN]);
    assert_eq!(colors(&g, BOLT), [Color::U, Color::R]);
    settle(&mut g);

    activate(&mut g, VISIONARY, YARGLE);
    let d = colour_ask(&mut g, u64::MAX);
    name(&mut g, &d, Color::R);
    settle(&mut g);
    assert_eq!(colors(&g, YARGLE), [Color::R]);
    assert_eq!(colors(&g, HAND_BEARS), [Color::U, Color::G]);
}
