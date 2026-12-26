//! CR 103.6b opening-hand reveal witnesses (seeds 278 and 316 pinned on deck order).
use super::capacity_witness::{DeckRow, bulk_artifact, fixture_cards, witness_catalog};
use super::opening_hand_witness::{
    Staged, Table, battlefield, hand, name, named, none, offered_names, opening_actions,
};
use super::*;
use mtg_contracts::Quantity;
use mtg_core::testkit::assert_recoverable;
use mtg_core::{DeckRole, Reason, TurnStep};
use std::sync::OnceLock;

const FORGE: &str = "Chancellor of the Forge";
const TANGLE: &str = "Chancellor of the Tangle";
const SPHINX: &str = "Sphinx of Foresight";
const REVEALS: [&str; 3] = [FORGE, TANGLE, SPHINX];

fn printed() -> &'static Staged {
    static S: OnceLock<Staged> = OnceLock::new();
    S.get_or_init(|| {
        let cat = witness_catalog(fixture_cards![
            "d89bd776-8489-4c34-94ea-db1b088d9379",
            "0aedf049-db6b-420e-80e7-591ed38d4fba",
            "2a521811-7106-4531-b69c-631e207b8988",
            "d1108bd1-87b2-4795-9690-54ff4504e04f",
            "bc71ebf6-2056-41f7-be35-b2e5c34afa99",
            "b2c6aa39-2d2a-459c-a555-fb48ba993373",
            "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6",
            "a3fb7228-e76b-4e96-a40e-20b5fed75685",
        ]);
        let mut deck: Vec<DeckRow> = vec![("Kyodai, Soul of Kamigawa", DeckRole::Commander, 1)];
        deck.extend(REVEALS.map(|n| (n, DeckRole::Main, 1)));
        let lands = [
            ("Plains", 40),
            ("Island", 24),
            ("Forest", 16),
            ("Mountain", 16),
        ];
        deck.extend(lands.map(|(n, q)| (n, DeckRole::Main, q)));
        bulk_artifact(cat, [&deck; 4])
    })
}
fn oname(id: &str) -> &'static str {
    match id {
        "0aedf049-db6b-420e-80e7-591ed38d4fba" => FORGE,
        "2a521811-7106-4531-b69c-631e207b8988" => TANGLE,
        "d1108bd1-87b2-4795-9690-54ff4504e04f" => SPHINX,
        _ => "other",
    }
}
fn open(t: &mut Table, skip0: bool) -> Vec<(u8, Vec<&'static str>)> {
    let mut asked = vec![];
    loop {
        let r = t.until(|_, r| matches!(r.reason, Reason::OpeningHandAction | Reason::Priority));
        if r.reason == Reason::Priority {
            return asked;
        }
        let off: Vec<_> = offered_names(&t.game, &r)
            .into_iter()
            .map(|c| *REVEALS.iter().find(|x| **x == c).unwrap())
            .collect();
        let pick = (!skip0 || r.player.0 != 0)
            .then(|| off.first().copied())
            .flatten();
        let a = pick.map_or_else(none, |c| {
            r.pick_object(named(&t.game, &hand(&t.game, r.player), c))
        });
        asked.push((r.player.0, off));
        t.respond(&r, a);
    }
}
fn record(t: &mut Table, last: u64) -> String {
    let (mut seen, mut ids) = (vec![], std::collections::BTreeSet::new());
    t.until(|g, req| {
        let turn = g.turn();
        if turn.number > last {
            return true;
        }
        let st = match turn.step {
            TurnStep::Upkeep => "U",
            TurnStep::PrecombatMain => "M",
            _ => "O",
        };
        let mut push = |row: String| {
            if !seen.contains(&row) {
                seen.push(row);
            }
        };
        if matches!(req.reason, Reason::LibraryPartition { .. }) {
            push(format!("{}:{st}:S:{}", turn.number, req.player.0));
        }
        if !matches!(turn.step, TurnStep::Upkeep | TurnStep::PrecombatMain) {
            return false;
        }
        let has_stack_or_mana = !g.state.rules.stack.is_empty()
            || g.state.rules.players.iter().any(|p| !p.mana.is_empty());
        if !has_stack_or_mana {
            return false;
        }
        let v = &serde_json::to_value(observe(g, PlayerId(0), u64::MAX, &mut 0, &mut 0).unwrap())
            .unwrap()["view"];
        for e in v["stack"].as_array().unwrap() {
            if e["triggered"].is_object() && ids.insert((turn.number, e["handle"].to_string())) {
                let who = oname(e["triggered"]["oracle_id"].as_str().unwrap_or(""));
                push(format!("{}:{st}:T:{}:{who}", turn.number, e["controller"]));
            }
        }
        for p in v["players"].as_array().unwrap() {
            for mana in p["mana"].as_array().unwrap() {
                let (color, amount) = (&mana["color"], &mana["amount"]);
                push(format!(
                    "{}:{st}:M:{}:{color}{amount}",
                    turn.number, p["player"]
                ));
            }
        }
        false
    });
    seen.join("|")
}

#[test]
fn reveals_fire_once_forge_tokens_arrive_and_conceding_retires_trigger() {
    let mut t = Table::new(printed(), 278, 1);
    assert!(open(&mut t, true).len() == 7 && opening_actions(&t.batches).len() == 7);
    for s in 0..4 {
        let o = t.observation(PlayerId(s));
        let k: Vec<_> = o["view"]["known_searched_hand"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r[0].as_u64().unwrap(), oname(r[1].as_str().unwrap())))
            .collect();
        assert_eq!(k, [(1, TANGLE), (3, TANGLE), (3, SPHINX)]);
    }
    assert_eq!(
        record(&mut t, 5),
        r#"1:M:T:1:Chancellor of the Tangle|1:M:M:1:"G""1"|3:U:T:3:Sphinx of Foresight|3:U:S:3|3:M:T:3:Chancellor of the Tangle|3:M:M:3:"G""1""#
    );
    assert!(
        hand(&t.game, PlayerId(0))
            .into_iter()
            .any(|o| name(&t.game, o) == SPHINX)
    );
    assert_recoverable((&t.game).into());

    let mut c = Table::new(printed(), 316, 2);
    let r = c.until(|_, r| r.reason == Reason::OpeningHandAction);
    let forge = named(&c.game, &hand(&c.game, PlayerId(2)), FORGE);
    c.respond(&r, r.pick_object(forge));
    let _ = c.request();
    c.game.concede(PlayerId(2)).unwrap();
    assert_eq!(open(&mut c, false)[0], (3, vec![FORGE]));
    assert!(
        record(&mut c, 1) == format!("1:U:T:3:{FORGE}")
            && battlefield(&c.game, PlayerId(2)).is_empty()
    );

    let mut f = Table::new(printed(), 316, 1);
    open(&mut f, false);
    assert_eq!(
        record(&mut f, 2),
        r#"1:U:T:2:Chancellor of the Forge|1:U:T:3:Chancellor of the Forge|1:M:T:1:Chancellor of the Tangle|1:M:M:1:"G""1""#
    );
    for s in [2, 3] {
        let bf = battlefield(&f.game, PlayerId(s));
        let toks: Vec<_> = bf
            .into_iter()
            .filter(|o| name(&f.game, *o) == "token")
            .collect();
        let ch = f.game.characteristics(toks[0]).unwrap();
        let one = Some(Quantity::from(1i64));
        assert!(toks.len() == 1 && ch.power == one && ch.toughness == one);
    }
    assert!(
        battlefield(&f.game, PlayerId(1))
            .iter()
            .all(|o| name(&f.game, *o) != "token")
    );
    assert_recoverable((&f.game).into());
}
