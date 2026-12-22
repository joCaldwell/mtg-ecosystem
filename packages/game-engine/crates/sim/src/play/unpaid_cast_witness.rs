//! CR 608.2g, 734.1: a resolving instruction offers a reversed cast again.
use super::capacity_witness::{DeckRow, bulk_artifact, witness_catalog};
use super::opening_hand_witness::{Staged, Table, hand, name, named};
use super::*;
use mtg_core::{DeckRole, Reason, Zone};
use std::sync::OnceLock;

const TEMPER: &str = "Fiery Temper";

#[test]
fn the_bot_tries_an_unpayable_madness_cast_once() {
    static S: OnceLock<Staged> = OnceLock::new();
    let staged = S.get_or_init(|| {
        macro_rules! c {
            ($id:literal) => {
                include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
            };
        }
        let cat = witness_catalog(&[
            c!("d89bd776-8489-4c34-94ea-db1b088d9379"),
            c!("f07bd49d-8e71-4d56-be2a-638514011318"),
            c!("a3fb7228-e76b-4e96-a40e-20b5fed75685"),
        ]);
        let deck: &[DeckRow] = &[
            ("Kyodai, Soul of Kamigawa", DeckRole::Commander, 1),
            (TEMPER, DeckRole::Main, 1),
            ("Mountain", DeckRole::Main, 98),
        ];
        bulk_artifact(cat, [deck; 4])
    });
    let mut t = Table::new(staged, 0, 0);
    // No player plays a land, so each discards to hand size with no mana.
    let r = t.until(|g, r| {
        r.reason == Reason::Discard && hand(g, r.player).iter().any(|o| name(g, *o) == TEMPER)
    });
    let owner = r.player;
    let temper = named(&t.game, &hand(&t.game, owner), TEMPER);
    t.respond(&r, r.pick_object(temper));
    let mut decisions = 0;
    t.until(|g, _| {
        decisions += 1;
        assert!(decisions < 40, "the madness trigger never finished");
        g.zone(g.object_id(temper.card).unwrap()) == Some(Zone::Graveyard { owner })
    });
}
