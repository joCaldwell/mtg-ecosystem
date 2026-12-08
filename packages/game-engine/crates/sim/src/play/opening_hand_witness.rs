//! CR 103.6a whole-card witnesses: "If this card is in your opening hand, you
//! may begin the game with it on the battlefield." Four copies of one deck,
//! lowered from the pinned fixture cut: Kyodai, Soul of Kamigawa, the eight Leylines that
//! lower whole, Darksteel Relic, Raise the Alarm, Yoked Ox and basics. Each
//! seed below was found once by a seed search and is pinned with an assertion
//! on the opening hands it deals.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::capacity_witness::{DeckRow, bulk_artifact, witness_catalog};
use super::*;
use mtg_contracts::bulk_catalog::BulkArtifact;
use mtg_contracts::{Definition, OpeningHandAction, Quantity};
use mtg_core::testkit::{assert_recoverable, assert_recoverable_pending};
use mtg_core::{
    Action, Answer, Candidate, Decision, DeckRole, DynamicDeckEntry, DynamicPodTemplate, Flag,
    ObjectId, PayAnswer, Reason, Rules, Shape, TurnStep, Zone,
};
use std::collections::BTreeMap;
use std::sync::OnceLock;

macro_rules! card {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

pub(crate) const LEYLINE_AXE: &str = "Leyline Axe";
pub(crate) const MEEK: &str = "Leyline of the Meek";
pub(crate) const ANTICIPATION: &str = "Leyline of Anticipation";
const LEYLINES: [&str; 8] = [
    LEYLINE_AXE,
    MEEK,
    ANTICIPATION,
    "Leyline of Abundance",
    "Leyline of Lifeforce",
    "Leyline of Lightning",
    "Leyline of Punishment",
    "Leyline of Vitality",
];

fn artifact(edit: impl Fn(&mut Definition)) -> (BulkArtifact, [Vec<DynamicDeckEntry>; 4]) {
    let mut catalog = witness_catalog(&[
        card!("d89bd776-8489-4c34-94ea-db1b088d9379"), // Kyodai, Soul of Kamigawa
        card!("4f597675-0f6d-438c-990c-337171927a5e"),
        card!("971f7b30-0088-4e12-bc1a-262acc7f5f90"),
        card!("9dc65ffe-17fc-4280-b4bd-78073ac7e12b"),
        card!("1197a595-3afc-4f18-b868-bbb096771922"),
        card!("997478aa-b790-4269-a626-abf0cb30fea0"),
        card!("bb87ec08-bb1b-43d8-8809-92904cbba685"),
        card!("2608df54-dfbe-417d-aef5-49afbdfb03da"),
        card!("cbf2b19e-32a3-489f-9979-ba2748c52845"),
        card!("2bda1fb1-528c-4e66-89f1-bb1a85e9181e"), // Darksteel Relic
        card!("5b2364d7-a811-4595-a1b4-224c70555ffa"), // Raise the Alarm
        card!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8"), // Yoked Ox
        card!("bc71ebf6-2056-41f7-be35-b2e5c34afa99"), // Plains
        card!("b2c6aa39-2d2a-459c-a555-fb48ba993373"), // Island
        card!("b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6"), // Forest
        card!("a3fb7228-e76b-4e96-a40e-20b5fed75685"), // Mountain
    ]);
    for definition in &mut catalog.definitions {
        edit(definition);
        definition.capabilities = definition.requirements();
    }
    let mut deck: Vec<DeckRow> = vec![("Kyodai, Soul of Kamigawa", DeckRole::Commander, 1)];
    deck.extend(LEYLINES.map(|name| (name, DeckRole::Main, 1)));
    deck.extend([
        ("Darksteel Relic", DeckRole::Main, 1),
        ("Raise the Alarm", DeckRole::Main, 1),
        ("Yoked Ox", DeckRole::Main, 1),
        ("Plains", DeckRole::Main, 40),
        ("Island", DeckRole::Main, 16),
        ("Forest", DeckRole::Main, 16),
        ("Mountain", DeckRole::Main, 16),
    ]);
    bulk_artifact(catalog, [&deck; 4])
}

pub(super) const SEED_DOMAIN: &str = "cap53-opening-hand";

/// A card's name; a token's printed card is outside the deck catalog.
pub(super) fn name(game: &Game, object: ObjectId) -> &str {
    let oracle = &game.state.rules.cards[&object.card].oracle_id;
    game.prepared
        .catalog
        .definition_by_oracle_id(oracle)
        .map_or("token", |definition| &definition.name)
}

pub(super) fn hand(game: &Game, player: PlayerId) -> Vec<ObjectId> {
    let mut hand: Vec<_> = game
        .state
        .rules
        .objects
        .values()
        .filter(|object| object.zone == Zone::Hand { owner: player })
        .map(|object| object.id)
        .collect();
    hand.sort();
    hand
}

fn leylines_in_hand(game: &Game, player: PlayerId) -> Vec<&str> {
    let mut names: Vec<_> = hand(game, player)
        .into_iter()
        .map(|object| name(game, object))
        .filter(|name| LEYLINES.contains(name))
        .collect();
    names.sort();
    names
}

pub(super) type Staged = (BulkArtifact, [Vec<DynamicDeckEntry>; 4]);

/// The deck as printed.
fn printed() -> &'static Staged {
    static STAGED: OnceLock<Staged> = OnceLock::new();
    STAGED.get_or_init(|| artifact(|_| {}))
}

/// One seeded pod driven by hand. Routine decisions are answered by the
/// driver: keep every hand, pass priority, declare no attackers or blockers,
/// and let Develop answer anything else (bottoming, discards).
pub(super) struct Table {
    pub(super) game: Game,
    strategy: Strategy<'static>,
    /// Committed batches in order, without their sequence counters.
    pub(super) batches: Vec<serde_json::Value>,
    /// Each watched seat's observations at every decision, consecutive
    /// repeats dropped: what a host publishes to that seat.
    pub(super) published: BTreeMap<PlayerId, Vec<serde_json::Value>>,
}

impl Table {
    pub(super) fn new(staged: &'static Staged, index: u32, starting: u8) -> Self {
        mtg_core::install_build_identity(*crate::BUILD).unwrap();
        let pod = DynamicPodTemplate::admit(&staged.0, &staged.1)
            .unwrap()
            .prepare(PlayerId(starting), seed_for(SEED_DOMAIN, index), 0)
            .unwrap();
        Self {
            game: Game::with_trace(pod.prepared, TraceMode::Stream),
            strategy: Strategy::new(staged.0.catalog().catalog(), Policy::Develop, [0; 4]),
            batches: vec![],
            published: BTreeMap::new(),
        }
    }

    pub(super) fn request(&mut self) -> Decision<Rules> {
        loop {
            let next = self.game.advance(Budget::new(u64::MAX));
            let batches = &mut self.batches;
            self.game.drain_trace(&mut |record| {
                if let mtg_core::EvidenceRecord::Batch { batch } = &record.record {
                    batches.push(serde_json::to_value(batch).unwrap());
                }
            });
            match next {
                Advance::Suspended { .. } => continue,
                Advance::AwaitingDecision(request) => {
                    let seats: Vec<_> = self.published.keys().copied().collect();
                    for seat in seats {
                        let observation = self.observation(seat);
                        let published = self.published.get_mut(&seat).unwrap();
                        if published.last() != Some(&observation) {
                            published.push(observation);
                        }
                    }
                    return request;
                }
                other => panic!("expected a decision, got {other:?}"),
            }
        }
    }

    pub(super) fn respond(&mut self, request: &Decision<Rules>, answer: Answer) {
        self.game
            .respond(request.player, request.id, answer)
            .unwrap();
    }

    /// Answer routine decisions until `stop` holds for one.
    pub(super) fn until(
        &mut self,
        mut stop: impl FnMut(&Game, &Decision<Rules>) -> bool,
    ) -> Decision<Rules> {
        loop {
            let request = self.request();
            if stop(&self.game, &request) {
                return request;
            }
            let answer = match (&request.reason, &request.shape) {
                (Reason::Priority, _) => request.pass(),
                (Reason::OpeningHand { .. }, _) => {
                    request.select(Candidate::Flag { flag: Flag::Keep })
                }
                (Reason::Attackers | Reason::Blockers, Shape::Pick { slots, .. }) => Answer::Pick {
                    picks: vec![vec![]; slots.len()],
                },
                _ => {
                    let observation =
                        observe(&self.game, request.player, u64::MAX, &mut 0, &mut 0).unwrap();
                    self.strategy
                        .choose_with_game(&observation, &self.game)
                        .unwrap()
                }
            };
            self.respond(&request, answer);
        }
    }

    /// The next priority decision for `player` in `step` of their next own
    /// turn after this one.
    pub(super) fn priority(&mut self, player: PlayerId, step: TurnStep) -> Decision<Rules> {
        let now = self.game.turn().number;
        self.until(|game, request| {
            request.reason == Reason::Priority
                && request.player == player
                && game.active_player() == Some(player)
                && game.turn().step == step
                && game.turn().number > now
        })
    }

    /// Take `action`, then pay its mana cost with `lands`.
    pub(super) fn act(
        &mut self,
        request: &Decision<Rules>,
        action: Action<Rules>,
        lands: &[ObjectId],
    ) {
        let answer = request
            .pick_one(&Candidate::Action {
                action: action.clone(),
            })
            .unwrap_or_else(|e| {
                panic!(
                    "{e}: {action:?} turn {:?} hand {:?} offered {:?}",
                    self.game.turn(),
                    hand(&self.game, request.player)
                        .iter()
                        .map(|o| name(&self.game, *o))
                        .collect::<Vec<_>>(),
                    request.candidates
                )
            });
        self.respond(request, answer);
        let mut lands = lands.iter();
        loop {
            let request = self.request();
            // Targets are chosen before costs are paid (CR 601.2c, 602.2b).
            if matches!(request.reason, Reason::Targets { .. }) {
                let first = request.objects_offered()[0];
                self.respond(&request, request.targets(vec![first]));
                continue;
            }
            if !matches!(request.shape, Shape::Pay { .. }) {
                return;
            }
            let pay = match lands.next() {
                Some(&object) => PayAnswer::Activate {
                    source: request
                        .index(&Candidate::Action {
                            action: Action::ActivateMana { object },
                        })
                        .unwrap(),
                },
                None => PayAnswer::Finish {
                    undo_on_failure: true,
                },
            };
            let done = matches!(pay, PayAnswer::Finish { .. });
            self.respond(&request, Answer::Pay { pay });
            if done {
                return;
            }
        }
    }

    pub(super) fn observation(&self, player: PlayerId) -> serde_json::Value {
        serde_json::to_value(observe(&self.game, player, u64::MAX, &mut 0, &mut 0).unwrap())
            .unwrap()
    }
}

pub(super) fn named(game: &Game, objects: &[ObjectId], card: &str) -> ObjectId {
    *objects
        .iter()
        .find(|object| name(game, **object) == card)
        .unwrap_or_else(|| panic!("{card} not found"))
}

pub(super) fn offered_names<'a>(game: &'a Game, request: &Decision<Rules>) -> Vec<&'a str> {
    let mut names: Vec<_> = request
        .objects_offered()
        .into_iter()
        .map(|object| name(game, object))
        .collect();
    names.sort();
    names
}

/// The committed opening-hand actions in order: seat and card.
pub(super) fn opening_actions(batches: &[serde_json::Value]) -> Vec<(u64, Option<u32>)> {
    batches
        .iter()
        .map(|batch| &batch["group"]["proposed"]["action"])
        .filter(|action| action["action"] == "opening_action")
        .map(|action| {
            (
                action["player"].as_u64().unwrap(),
                action["object"]["card"].as_u64().map(|card| card as u32),
            )
        })
        .collect()
}

pub(super) fn none() -> Answer {
    Answer::Pick {
        picks: vec![vec![]],
    }
}

pub(super) fn battlefield(game: &Game, player: PlayerId) -> Vec<ObjectId> {
    let mut objects: Vec<_> = game
        .state
        .rules
        .objects
        .values()
        .filter(|object| object.zone == Zone::Battlefield && object.controller == player)
        .map(|object| object.id)
        .collect();
    objects.sort();
    objects
}

fn tapped(game: &Game, id: ObjectId) -> bool {
    game.state
        .rules
        .objects
        .values()
        .find(|o| o.id == id)
        .unwrap()
        .tapped
}

pub(super) const BASICS: [&str; 4] = ["Plains", "Island", "Forest", "Mountain"];

/// A basic land in `player`'s hand, `preferred` if they hold one.
pub(super) fn land_to_play(game: &Game, player: PlayerId, preferred: &str) -> ObjectId {
    let hand = hand(game, player);
    let basic = |card: &str| hand.iter().copied().find(|o| name(game, *o) == card);
    basic(preferred)
        .or_else(|| BASICS.into_iter().find_map(basic))
        .expect("a basic land in hand")
}

/// `player`'s lands, Plains first.
pub(super) fn lands(game: &Game, player: PlayerId) -> Vec<ObjectId> {
    let mut lands: Vec<_> = battlefield(game, player)
        .into_iter()
        .filter(|o| BASICS.contains(&name(game, *o)))
        .collect();
    lands.sort_by_key(|o| name(game, *o) != "Plains");
    lands
}

/// The object `card` is now, wherever it is.
pub(super) fn current(game: &Game, card: ObjectId) -> ObjectId {
    game.object_id(card.card).unwrap()
}

/// Seed 332, seat 2 starts: seats act in turn order 2, 3, 0, 1 (CR 103.6).
/// Seat 2 begins Leyline of the Meek, then Leyline Axe; seat 3 begins
/// Leyline of Anticipation and declines Leyline of Lightning; seats 0 and 1
/// hold none.
#[test]
#[ignore = "slow tier"]
fn leylines_begin_in_turn_order_and_work_from_the_first_upkeep() {
    let mut table = Table::new(printed(), 332, 2);
    let request = table.until(|_, request| request.reason == Reason::OpeningHandAction);
    let game = &table.game;
    assert_eq!(
        (0..4)
            .map(|seat| leylines_in_hand(game, PlayerId(seat)))
            .collect::<Vec<_>>(),
        [
            vec![],
            vec![],
            vec![LEYLINE_AXE, MEEK],
            vec![ANTICIPATION, "Leyline of Lightning"]
        ]
    );
    assert_eq!(request.player, PlayerId(2));
    assert_eq!(offered_names(game, &request), [LEYLINE_AXE, MEEK]);
    let hand2 = hand(game, PlayerId(2));
    let (meek, axe) = (named(game, &hand2, MEEK), named(game, &hand2, LEYLINE_AXE));
    table.respond(&request, request.pick_object(meek));
    let request = table.request();
    assert_eq!(request.player, PlayerId(2));
    assert_eq!(offered_names(&table.game, &request), [LEYLINE_AXE]);
    table.respond(&request, request.pick_object(axe));
    // Seat 2 is asked until it picks none, with no cards left to offer.
    let request = table.request();
    assert_eq!(request.player, PlayerId(2));
    assert!(request.objects_offered().is_empty());
    table.respond(&request, none());
    let request = table.request();
    assert_eq!(request.reason, Reason::OpeningHandAction);
    assert_eq!(request.player, PlayerId(3));
    let hand3 = hand(&table.game, PlayerId(3));
    let anticipation = named(&table.game, &hand3, ANTICIPATION);
    let lightning = named(&table.game, &hand3, "Leyline of Lightning");
    let relic = named(&table.game, &hand3, "Darksteel Relic");
    table.respond(&request, request.pick_object(anticipation));
    let request = table.request();
    assert_eq!(request.player, PlayerId(3));
    assert_eq!(
        offered_names(&table.game, &request),
        ["Leyline of Lightning"]
    );
    // Restore and replay with this opening-hand request open.
    assert_recoverable_pending(&table.game);
    table.respond(&request, none());
    // Seats 0 and 1 hold no Leyline and are still asked, with no cards.
    for seat in [0, 1] {
        let request = table.request();
        assert_eq!(
            (request.reason.clone(), request.player),
            (Reason::OpeningHandAction, PlayerId(seat))
        );
        assert!(request.objects_offered().is_empty());
        table.respond(&request, none());
    }

    // The first turn begins in seat 2's upkeep (CR 103.8).
    let request = table.request();
    assert_eq!(request.reason, Reason::Priority);
    assert_eq!(request.player, PlayerId(2));
    assert_eq!(
        (table.game.turn().number, table.game.turn().step),
        (1, TurnStep::Upkeep)
    );
    let game = &table.game;
    let (meek, axe) = (current(game, meek), current(game, axe));
    assert_eq!(battlefield(game, PlayerId(2)), {
        let mut both = vec![meek, axe];
        both.sort();
        both
    });
    assert!(!tapped(game, axe) && !tapped(game, meek));
    assert_eq!(
        battlefield(game, PlayerId(3)),
        [current(game, anticipation)]
    );
    assert!(battlefield(game, PlayerId(0)).is_empty() && battlefield(game, PlayerId(1)).is_empty());
    // The declined Leyline stays in its owner's hand.
    assert_eq!(
        game.zone(current(game, lightning)),
        Some(Zone::Hand { owner: PlayerId(3) })
    );
    // Each live seat commits exactly one finishing batch; the two begins
    // commit in the order seat 2 picked them.
    assert_eq!(
        opening_actions(&table.batches),
        [
            (2, Some(meek.card.0)),
            (2, Some(axe.card.0)),
            (2, None),
            (3, Some(anticipation.card.0)),
            (3, None),
            (0, None),
            (1, None),
        ]
    );

    // CR 702.8a via Leyline of Anticipation: seat 3 casts Darksteel Relic in
    // seat 2's upkeep, the first upkeep of the game.
    table.respond(&request, request.pass());
    let request = table.request();
    assert_eq!(request.player, PlayerId(3));
    assert_eq!(
        (table.game.turn().number, table.game.turn().step),
        (1, TurnStep::Upkeep)
    );
    table.act(&request, Action::Cast { card: relic }, &[]);
    table.until(|game, _| game.zone(current(game, relic)) == Some(Zone::Battlefield));
    assert_eq!(table.game.turn().step, TurnStep::Upkeep);

    // CR 613: Leyline of the Meek applies to tokens: Raise the Alarm's two
    // Soldiers are 2/2.
    // Seat 3 plays a land each turn, a Plains first, then Mountains.
    let land_drop = |table: &mut Table| {
        let request = table.priority(PlayerId(3), TurnStep::PrecombatMain);
        let held = lands(&table.game, PlayerId(3));
        let has_plains = held.iter().any(|o| name(&table.game, *o) == "Plains");
        let land = land_to_play(
            &table.game,
            PlayerId(3),
            if has_plains { "Mountain" } else { "Plains" },
        );
        table.act(&request, Action::PlayLand { object: land }, &[]);
        lands(&table.game, PlayerId(3))
    };
    let held = loop {
        let held = land_drop(&mut table);
        if held.len() >= 2 && name(&table.game, held[0]) == "Plains" {
            break held;
        }
    };
    let request = table.request();
    let raise = named(
        &table.game,
        &hand(&table.game, PlayerId(3)),
        "Raise the Alarm",
    );
    table.act(&request, Action::Cast { card: raise }, &held[..2]);
    table.until(|game, _| {
        game.zone(current(game, raise)) == Some(Zone::Graveyard { owner: PlayerId(3) })
    });
    let tokens: Vec<_> = battlefield(&table.game, PlayerId(3))
        .into_iter()
        .filter_map(|o| {
            let c = table.game.characteristics(o).unwrap();
            c.power.map(|power| (power, c.toughness.unwrap()))
        })
        .collect();
    let two = Quantity::from(2i64);
    assert_eq!(tokens, [(two.clone(), two.clone()), (two.clone(), two)]);

    // The declined Leyline of Lightning is cast from hand as any spell is.
    let held = loop {
        let held = land_drop(&mut table);
        let mountains = held
            .iter()
            .filter(|o| name(&table.game, **o) == "Mountain")
            .count();
        if held.len() >= 4 && mountains >= 2 {
            break held;
        }
    };
    let mut pay = held.clone();
    pay.sort_by_key(|o| name(&table.game, *o) != "Mountain");
    let request = table.request();
    table.act(&request, Action::Cast { card: lightning }, &pay[..4]);
    table.until(|game, _| game.zone(current(game, lightning)) == Some(Zone::Battlefield));
    assert_recoverable((&table.game).into());
}

/// The deck with Leyline of Anticipation and Leyline of Lightning stripped of
/// their opening-hand action, so seed 332 deals seat 3 no card to act with.
fn without_seat_three_actions() -> &'static Staged {
    static STAGED: OnceLock<Staged> = OnceLock::new();
    STAGED.get_or_init(|| {
        artifact(|definition| {
            if [ANTICIPATION, "Leyline of Lightning"].contains(&definition.name.as_str()) {
                definition.opening_hand_action = None;
            }
        })
    })
}

/// Seed 332 from the opening to seat 3's first priority, in seat 2's upkeep:
/// seat 2 begins Meek and the Axe, and seat 3 declines anything it is asked.
fn to_seat_three_upkeep(staged: &'static Staged) -> (Table, Decision<Rules>) {
    let mut table = Table::new(staged, 332, 2);
    for seat in 0..3 {
        table.published.insert(PlayerId(seat), vec![]);
    }
    let request = loop {
        let request = table.until(|_, request| {
            request.reason == Reason::OpeningHandAction
                || (request.reason == Reason::Priority && request.player == PlayerId(3))
        });
        if request.reason == Reason::Priority {
            break request;
        }
        let answer = match request.objects_offered().first() {
            Some(&object) if request.player == PlayerId(2) => request.pick_object(object),
            _ => none(),
        };
        table.respond(&request, answer);
    };
    (table, request)
}

/// Rule 4: seat 3 declining both its Leylines and seat 3 holding none it can
/// act with look the same to every other seat. Every live seat is asked, so
/// their observations at every decision, and so the host's publications, are
/// identical, and each case commits the same single finishing batch for
/// seat 3.
#[test]
fn a_decline_and_no_card_look_the_same_to_other_seats() {
    let (declined, request) = to_seat_three_upkeep(printed());
    let (no_card, _) = to_seat_three_upkeep(without_seat_three_actions());
    assert_eq!(
        leylines_in_hand(&declined.game, PlayerId(3)),
        [ANTICIPATION, "Leyline of Lightning"]
    );
    for seat in 0..3 {
        let seat = PlayerId(seat);
        assert_eq!(
            declined.published[&seat], no_card.published[&seat],
            "{seat:?}"
        );
    }
    let actions = opening_actions(&declined.batches);
    assert_eq!(actions, opening_actions(&no_card.batches));
    assert_eq!(&actions[2..], [(2, None), (3, None), (0, None), (1, None)]);
    let finish = |table: &Table| {
        table
            .batches
            .iter()
            .find(|batch| batch["group"]["proposed"]["action"]["player"] == 3)
            .cloned()
    };
    assert_eq!(finish(&declined), finish(&no_card));
    // Negative neighbour: without Leyline of Anticipation, Darksteel Relic
    // cannot be cast in an upkeep (CR 307.1).
    let relic = named(
        &declined.game,
        &hand(&declined.game, PlayerId(3)),
        "Darksteel Relic",
    );
    assert!(
        request
            .index(&Candidate::Action {
                action: Action::Cast { card: relic },
            })
            .is_none()
    );
}

/// Yoked Ox given "you may begin the game with it on the battlefield": no
/// printed creature with that action lowers whole, so these are reader
/// tests of the begin move, not card witnesses.
fn with_beginning_ox() -> &'static Staged {
    static STAGED: OnceLock<Staged> = OnceLock::new();
    STAGED.get_or_init(|| {
        artifact(|definition| {
            if definition.name == "Yoked Ox" {
                definition.opening_hand_action = Some(OpeningHandAction::BeginOnBattlefield);
            }
        })
    })
}

/// Seed 31, seat 2 starts and begins Leyline of Vitality, then the Ox.
fn ox_and_vitality_begun() -> (Table, Decision<Rules>, ObjectId) {
    let mut table = Table::new(with_beginning_ox(), 31, 2);
    let request = table.until(|_, request| request.reason == Reason::OpeningHandAction);
    assert_eq!(request.player, PlayerId(2));
    assert_eq!(
        offered_names(&table.game, &request),
        ["Leyline of Vitality", "Yoked Ox"]
    );
    let held = hand(&table.game, PlayerId(2));
    let vitality = named(&table.game, &held, "Leyline of Vitality");
    let ox = named(&table.game, &held, "Yoked Ox");
    table.respond(&request, request.pick_object(vitality));
    let request = table.request();
    table.respond(&request, request.pick_object(ox));
    let request = table.request();
    table.respond(&request, none());
    let mut request = table.request();
    while request.reason == Reason::OpeningHandAction {
        table.respond(&request, none());
        request = table.request();
    }
    let ox = current(&table.game, ox);
    (table, request, ox)
}

pub(super) fn view(observation: &serde_json::Value) -> &serde_json::Value {
    &observation["view"]
}

/// Reader test, CR 302.6: the begun Ox has been under seat 2's control since
/// before its first turn began, so it can attack in turn 1. A land played in
/// turn 1 is the negative neighbour: it did enter this turn.
#[test]
fn a_begun_creature_attacks_in_the_first_turn() {
    let (mut table, _, ox) = ox_and_vitality_begun();
    let request = table.until(|game, request| {
        request.reason == Reason::Priority
            && request.player == PlayerId(2)
            && game.turn().step == TurnStep::PrecombatMain
    });
    let land = land_to_play(&table.game, PlayerId(2), "Plains");
    table.act(&request, Action::PlayLand { object: land }, &[]);
    let land = current(&table.game, land);
    let entered: Vec<_> = view(&table.observation(PlayerId(2)))["objects"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o.get("entered_this_turn").is_some())
        .map(|o| o["names"][0].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(entered, [name(&table.game, land)]);
    let request = table.until(|_, request| request.reason == Reason::Attackers);
    assert_eq!((request.player, table.game.turn().number), (PlayerId(2), 1));
    assert_eq!(request.objects_offered(), [ox]);
}
