//! CR 608.2g, 734.1: a resolving instruction offers a reversed cast again.
use super::capacity_witness::{bulk_artifact, fixture_cards, witness_catalog};
use super::opening_hand_witness::{Table, hand, name, named};
use super::*;
use mtg_core::{DeckRole::*, Reason, Zone};

const TEMPER: &str = "Fiery Temper";

#[test]
fn the_bot_tries_an_unpayable_madness_cast_once() {
    let cat = witness_catalog(fixture_cards![
        "d89bd776-8489-4c34-94ea-db1b088d9379",
        "f07bd49d-8e71-4d56-be2a-638514011318",
        "a3fb7228-e76b-4e96-a40e-20b5fed75685",
    ]);
    let kyodai = ("Kyodai, Soul of Kamigawa", Commander, 1);
    let deck = [kyodai, (TEMPER, Main, 1), ("Mountain", Main, 98)];
    let staged = Box::leak(Box::new(bulk_artifact(cat, [&deck; 4])));
    // No player plays a land, so each discards to hand size with no mana.
    let mut t = Table::new(staged, 0, 0);
    let holds = |g: &Game, p| hand(g, p).iter().any(|o| name(g, *o) == TEMPER);
    let r = t.until(|g, r| r.reason == Reason::Discard && holds(g, r.player));
    let (owner, temper) = (r.player, named(&t.game, &hand(&t.game, r.player), TEMPER));
    t.respond(&r, r.pick_object(temper));
    let mut decisions = 0;
    t.until(|g, _| {
        decisions += 1;
        assert!(decisions < 40, "the madness trigger never finished");
        g.zone(g.object_id(temper.card).unwrap()) == Some(Zone::Graveyard { owner })
    });
}
