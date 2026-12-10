//! CR 103.6a opening-hand Leyline witnesses (seeds 332 and 31 pinned on deck order).
use super::capacity_witness::{DeckRow, bulk_artifact, witness_catalog};
use super::*;
use mtg_contracts::{Definition, OpeningHandAction, bulk_catalog::BulkArtifact};
use mtg_core::testkit::{assert_recoverable, assert_recoverable_pending};
use mtg_core::{
    Action, Answer, Candidate, Decision, DeckRole, DynamicDeckEntry, DynamicPodTemplate, Flag,
    ObjectId, PayAnswer, Reason, Rules, Shape, TurnStep, Zone,
};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const AXE: &str = "Leyline Axe";
const MEEK: &str = "Leyline of the Meek";
const ANTIC: &str = "Leyline of Anticipation";
const BOLT: &str = "Leyline of Lightning";
const LEYLINES: [&str; 8] = [
    AXE,
    MEEK,
    ANTIC,
    "Leyline of Abundance",
    "Leyline of Lifeforce",
    BOLT,
    "Leyline of Punishment",
    "Leyline of Vitality",
];
pub(super) type Staged = (BulkArtifact, [Vec<DynamicDeckEntry>; 4]);

fn artifact(edit: impl Fn(&mut Definition)) -> Staged {
    macro_rules! c {
        ($id:literal) => {
            include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
        };
    }
    let mut cat = witness_catalog(&[
        c!("d89bd776-8489-4c34-94ea-db1b088d9379"),
        c!("4f597675-0f6d-438c-990c-337171927a5e"),
        c!("971f7b30-0088-4e12-bc1a-262acc7f5f90"),
        c!("9dc65ffe-17fc-4280-b4bd-78073ac7e12b"),
        c!("1197a595-3afc-4f18-b868-bbb096771922"),
        c!("997478aa-b790-4269-a626-abf0cb30fea0"),
        c!("bb87ec08-bb1b-43d8-8809-92904cbba685"),
        c!("2608df54-dfbe-417d-aef5-49afbdfb03da"),
        c!("cbf2b19e-32a3-489f-9979-ba2748c52845"),
        c!("2bda1fb1-528c-4e66-89f1-bb1a85e9181e"),
        c!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
        c!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8"),
        c!("bc71ebf6-2056-41f7-be35-b2e5c34afa99"),
        c!("b2c6aa39-2d2a-459c-a555-fb48ba993373"),
        c!("b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6"),
        c!("a3fb7228-e76b-4e96-a40e-20b5fed75685"),
    ]);
    for d in &mut cat.definitions {
        edit(d);
        d.capabilities = d.requirements();
    }
    let mut deck: Vec<DeckRow> = vec![("Kyodai, Soul of Kamigawa", DeckRole::Commander, 1)];
    deck.extend(LEYLINES.map(|n| (n, DeckRole::Main, 1)));
    let rest = [
        ("Darksteel Relic", 1),
        ("Raise the Alarm", 1),
        ("Yoked Ox", 1),
        ("Plains", 40),
        ("Island", 16),
        ("Forest", 16),
        ("Mountain", 16),
    ];
    deck.extend(rest.map(|(n, q)| (n, DeckRole::Main, q)));
    bulk_artifact(cat, [&deck; 4])
}
fn printed() -> &'static Staged {
    static S: OnceLock<Staged> = OnceLock::new();
    S.get_or_init(|| artifact(|_| {}))
}
pub(super) fn name(g: &Game, o: ObjectId) -> &str {
    let id = &g.state.rules.cards[&o.card].oracle_id;
    g.prepared
        .catalog
        .definition_by_oracle_id(id)
        .map_or("token", |d| &d.name)
}
pub(super) fn hand(g: &Game, p: PlayerId) -> Vec<ObjectId> {
    g.hand_cards(p.0)
}
pub(super) fn named(g: &Game, xs: &[ObjectId], card: &str) -> ObjectId {
    *xs.iter().find(|o| name(g, **o) == card).unwrap()
}
pub(super) fn offered_names<'a>(g: &'a Game, r: &Decision<Rules>) -> Vec<&'a str> {
    let mut v: Vec<_> = r
        .objects_offered()
        .into_iter()
        .map(|o| name(g, o))
        .collect();
    v.sort();
    v
}
pub(super) fn opening_actions(bs: &[serde_json::Value]) -> Vec<(u64, Option<u32>)> {
    let mut out = vec![];
    for b in bs {
        let a = &b["group"]["proposed"]["action"];
        if a["action"] == "opening_action" {
            out.push((
                a["player"].as_u64().unwrap(),
                a["object"]["card"].as_u64().map(|n| n as u32),
            ));
        }
    }
    out
}
pub(super) fn none() -> Answer {
    Answer::Pick {
        picks: vec![vec![]],
    }
}
pub(super) fn battlefield(g: &Game, p: PlayerId) -> Vec<ObjectId> {
    let mut v: Vec<_> = g
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && o.controller == p)
        .map(|o| o.id)
        .collect();
    v.sort();
    v
}

pub(super) struct Table {
    pub(super) game: Game,
    strategy: Strategy<'static>,
    pub(super) batches: Vec<serde_json::Value>,
    pub(super) published: BTreeMap<PlayerId, Vec<serde_json::Value>>,
}
impl Table {
    pub(super) fn new(staged: &'static Staged, index: u32, starting: u8) -> Self {
        mtg_core::install_build_identity(*crate::BUILD).unwrap();
        let tpl = DynamicPodTemplate::admit(&staged.0, &staged.1).unwrap();
        let pod = tpl
            .prepare(PlayerId(starting), seed_for("cap53-opening-hand", index), 0)
            .unwrap();
        let strategy = Strategy::new(staged.0.catalog().catalog(), Policy::Develop, [0; 4]);
        Self {
            game: Game::with_trace(pod.prepared, TraceMode::Stream),
            strategy,
            batches: vec![],
            published: BTreeMap::new(),
        }
    }
    pub(super) fn request(&mut self) -> Decision<Rules> {
        loop {
            let next = self.game.advance(Budget::new(u64::MAX));
            self.game.drain_trace(&mut |r| {
                if let mtg_core::EvidenceRecord::Batch { batch } = &r.record {
                    self.batches.push(serde_json::to_value(batch).unwrap());
                }
            });
            match next {
                Advance::Suspended { .. } => continue,
                Advance::AwaitingDecision(req) => {
                    for s in self.published.keys().copied().collect::<Vec<_>>() {
                        let o = self.observation(s);
                        let list = self.published.get_mut(&s).unwrap();
                        if list.last() != Some(&o) {
                            list.push(o);
                        }
                    }
                    return req;
                }
                other => panic!("{other:?}"),
            }
        }
    }
    pub(super) fn respond(&mut self, req: &Decision<Rules>, ans: Answer) {
        self.game.respond(req.player, req.id, ans).unwrap();
    }
    pub(super) fn until(
        &mut self,
        mut stop: impl FnMut(&Game, &Decision<Rules>) -> bool,
    ) -> Decision<Rules> {
        loop {
            let req = self.request();
            if stop(&self.game, &req) {
                return req;
            }
            let ans = match (&req.reason, &req.shape) {
                (Reason::Priority, _) => req.pass(),
                (Reason::OpeningHand { .. }, _) => req.select(Candidate::Flag { flag: Flag::Keep }),
                (Reason::Attackers | Reason::Blockers, Shape::Pick { slots, .. }) => Answer::Pick {
                    picks: vec![vec![]; slots.len()],
                },
                _ => {
                    let o = observe(&self.game, req.player, u64::MAX, &mut 0, &mut 0).unwrap();
                    self.strategy.choose_with_game(&o, &self.game).unwrap()
                }
            };
            self.respond(&req, ans);
        }
    }
    pub(super) fn observation(&self, p: PlayerId) -> serde_json::Value {
        serde_json::to_value(observe(&self.game, p, u64::MAX, &mut 0, &mut 0).unwrap()).unwrap()
    }
    fn pick(&mut self, req: &Decision<Rules>, card: Option<&str>) {
        let a = card.map_or_else(none, |c| {
            req.pick_object(named(&self.game, &hand(&self.game, req.player), c))
        });
        self.respond(req, a);
    }
}

#[test]
#[ignore = "slow tier"]
fn leylines_begin_in_turn_order_and_work_from_the_first_upkeep() {
    let mut t = Table::new(printed(), 332, 2);
    let r = t.until(|_, r| r.reason == Reason::OpeningHandAction);
    assert_eq!(
        (r.player, offered_names(&t.game, &r)),
        (PlayerId(2), vec![AXE, MEEK])
    );
    let h3 = hand(&t.game, PlayerId(3));
    let (bolt, relic) = (
        named(&t.game, &h3, BOLT),
        named(&t.game, &h3, "Darksteel Relic"),
    );
    for (who, exp, pick) in [
        (2, vec![AXE, MEEK], Some(MEEK)),
        (2, vec![AXE], Some(AXE)),
        (2, vec![], None),
        (3, vec![ANTIC, BOLT], Some(ANTIC)),
        (3, vec![BOLT], None),
        (0, vec![], None),
        (1, vec![], None),
    ] {
        let r = if who == 2 && pick == Some(MEEK) {
            r.clone()
        } else {
            t.request()
        };
        assert_eq!((r.player, offered_names(&t.game, &r)), (PlayerId(who), exp));
        if who == 3 && pick.is_none() {
            assert_recoverable_pending(&t.game);
        }
        t.pick(&r, pick);
    }
    let r = t.request();
    assert!(
        r.reason == Reason::Priority
            && r.player == PlayerId(2)
            && t.game.turn().step == TurnStep::Upkeep
    );
    assert_eq!(
        (
            battlefield(&t.game, PlayerId(2)).len(),
            battlefield(&t.game, PlayerId(3)).len()
        ),
        (2, 1)
    );
    assert_eq!(
        t.game.zone(t.game.object_id(bolt.card).unwrap()),
        Some(Zone::Hand { owner: PlayerId(3) })
    );
    assert_eq!(opening_actions(&t.batches).len(), 7);
    t.respond(&r, r.pass());
    let r = t.request();
    t.respond(
        &r,
        r.pick_one(&Candidate::Action {
            action: Action::Cast { card: relic },
        })
        .unwrap(),
    );
    let p = t.request();
    t.respond(
        &p,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    t.until(|g, _| g.zone(g.object_id(relic.card).unwrap()) == Some(Zone::Battlefield));
    assert_eq!(t.game.turn().step, TurnStep::Upkeep);
    assert_recoverable((&t.game).into());
}

#[test]
fn decline_privacy_and_begun_creature_attack_readiness() {
    static NO_S3: OnceLock<Staged> = OnceLock::new();
    let no_s3 = NO_S3.get_or_init(|| {
        artifact(|d| {
            if [ANTIC, BOLT].contains(&d.name.as_str()) {
                d.opening_hand_action = None;
            }
        })
    });
    let to_s3 = |staged| {
        let mut t = Table::new(staged, 332, 2);
        (0..3).for_each(|s| _ = t.published.insert(PlayerId(s), vec![]));
        let req = loop {
            let r = t.until(|_, r| {
                r.reason == Reason::OpeningHandAction
                    || (r.reason == Reason::Priority && r.player == PlayerId(3))
            });
            if r.reason == Reason::Priority {
                break r;
            }
            let a = r
                .objects_offered()
                .first()
                .filter(|_| r.player == PlayerId(2))
                .map_or_else(none, |&o| r.pick_object(o));
            t.respond(&r, a);
        };
        (t, req)
    };
    let ((dec, req), (no_c, _)) = (to_s3(printed()), to_s3(no_s3));
    assert!((0..3).all(|s| dec.published[&PlayerId(s)] == no_c.published[&PlayerId(s)]));
    assert_eq!(
        opening_actions(&dec.batches),
        opening_actions(&no_c.batches)
    );
    let relic = named(&dec.game, &hand(&dec.game, PlayerId(3)), "Darksteel Relic");
    assert!(
        req.index(&Candidate::Action {
            action: Action::Cast { card: relic }
        })
        .is_none()
    );

    static OX: OnceLock<Staged> = OnceLock::new();
    let with_ox = OX.get_or_init(|| {
        artifact(|d| {
            if d.name == "Yoked Ox" {
                d.opening_hand_action = Some(OpeningHandAction::BeginOnBattlefield);
            }
        })
    });
    let mut t = Table::new(with_ox, 31, 2);
    let r = t.until(|_, r| r.reason == Reason::OpeningHandAction);
    let ox = named(&t.game, &hand(&t.game, PlayerId(2)), "Yoked Ox");
    t.pick(&r, Some("Leyline of Vitality"));
    let r = t.request();
    t.pick(&r, Some("Yoked Ox"));
    let r = t.until(|g, r| {
        r.reason == Reason::Priority
            && r.player == PlayerId(2)
            && g.turn().step == TurnStep::PrecombatMain
    });
    let h2 = hand(&t.game, PlayerId(2));
    let land = *h2
        .iter()
        .find(|o| ["Plains", "Island", "Forest", "Mountain"].contains(&name(&t.game, **o)))
        .unwrap();
    t.respond(
        &r,
        r.pick_one(&Candidate::Action {
            action: Action::PlayLand { object: land },
        })
        .unwrap(),
    );
    t.request();
    let obs = t.observation(PlayerId(2));
    let ent: Vec<_> = obs["view"]["objects"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o.get("entered_this_turn").is_some())
        .map(|o| o["names"][0].as_str().unwrap())
        .collect();
    assert_eq!(ent, [name(&t.game, t.game.object_id(land.card).unwrap())]);
    let atk = t.until(|_, r| r.reason == Reason::Attackers);
    assert!(
        atk.player == PlayerId(2)
            && t.game.turn().number == 1
            && atk.objects_offered() == [t.game.object_id(ox.card).unwrap()]
    );
}
