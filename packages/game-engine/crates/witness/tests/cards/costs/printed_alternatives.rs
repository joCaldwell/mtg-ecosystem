//! CR 118.9, 119.4, 601.2b/h, 903.3d: printed alternative costs, locked conditions, and taxes.
use super::*;
use mtg_witness::{check, exec, setup};

const FIERCE: &str = record!("d09c9cba-fdd2-479b-ad5d-d05181c3e3f9");
const MOGG: &str = record!("0923ad85-2ea4-4463-8f71-b7d0a162b486");
const THORN: &str = record!("0c6c5336-9233-4ab1-9d55-79f20be7ea57");
const TOWER: &str = record!("1861e642-21d5-4232-89f3-b5557f2946c1");
const SNUFF_OUT: &str = record!("324824cb-f938-401c-b9b5-d8908b431ef0");
const FLARE: &str = record!("1766f1f4-0924-4436-8379-94030adcccc5");
const ABOLISH: &str = record!("d6d7faa8-ecc9-408b-9c46-a0f62c74f567");
const FORCE: &str = record!("956381ba-6d37-4a8a-846c-bad79222dbee");
const GUSH: &str = record!("16d8ee99-8ec8-429f-9ba7-818a74b6f910");
const DAZE: &str = record!("70486bee-6ee7-41ea-b834-8caf4699302b");

fn announce(g: &mut Game, offer: Option<i64>, take: bool, private: bool) {
    let key = mtg_contracts::PRINTED_ALTERNATIVE_COST;
    let oid = &g.definition(CardId(0)).unwrap().oracle_id;
    let o = g.observe_seat(0);
    let card = o
        .view
        .objects
        .iter()
        .find(|r| r.oracle_id == *oid && r.zone == Zone::Hand { owner: PlayerId(0) })
        .unwrap();
    assert_eq!(
        g.quote_alternative_cast_cost(PlayerId(0), &card.handle)
            .unwrap(),
        offer.map(|tax| (
            key.into(),
            ManaCost {
                generic: tax.into(),
                colored: vec![]
            }
        ))
    );
    exec(g, "cast 0");
    if offer.is_some() {
        exec(
            g,
            &format!(
                "chk reason=0:AdditionalCosts; chk offer_cost={key}; add_cost {}",
                if take { key } else { "-" }
            ),
        );
    } else {
        let d = g.req();
        if private {
            assert!(
                d.reason == Reason::AdditionalCosts
                    && d.candidates.is_empty()
                    && g.observe_seat(1).decision.is_none()
            );
        } else {
            assert_ne!(d.reason, Reason::AdditionalCosts);
        }
        assert_restorable(g);
    }
}

fn check_mv(g: &Game) {
    let e = g.state.rules.stack.last().unwrap();
    assert_eq!(e.source.unwrap().card, CardId(0));
    assert_eq!(
        g.stack_mana_value(e).unwrap(),
        g.definition(CardId(0))
            .unwrap()
            .characteristics
            .printed_mana_value()
    );
}

#[test]
fn commander_and_printed_alternative_costs_with_conditions_and_taxes() {
    mtg_witness::lower_tiers(FIERCE, Tiers::EXECUTES);
    for (cmd, extra, offer, after) in [
        ("0B!", "", Some(0), ""),
        ("0B!", "; 1B Thorn of Amethyst", Some(1), ""),
        ("0C!", "", None, ""),
        ("0>1B!", "", None, ""),
        ("0B", "", None, ""),
        ("0B!", "", Some(0), "bounce"),
        ("0B!", "", Some(0), "sacrifice"),
        ("2>0B!", "", Some(0), "concede"),
    ] {
        let mut g = setup(
            &[FIERCE, THORN, TOWER],
            &format!(
                "any; seed=59; 0H Fierce Guardianship; 0H Lightning Bolt; 0B Mountain*2; 0B Island*4; 0H Unsummon; 0B Phyrexian Tower; {cmd} Isamaru, Hound of Konda{extra}; libs Island*3"
            ),
        );
        let tax = offer == Some(1);
        exec(
            &mut g,
            if tax {
                "play 1 t=p1 pay=2,3 prio"
            } else {
                "play 1 t=p1 pay=2 prio"
            },
        );
        announce(
            &mut g,
            offer,
            !matches!(after, "bounce" | "sacrifice"),
            false,
        );
        if offer.is_none() {
            continue;
        }
        exec(&mut g, "t s0");
        check_mv(&g);
        let isamaru = g.obj(10);
        match after {
            "concede" => {
                exec(&mut g, "concede 2; req; restore");
                assert!(g.current(isamaru).is_err());
            }
            "bounce" => exec(&mut g, "pay 4..=6"),
            "sacrifice" => {
                exec(
                    &mut g,
                    "mana 9; pick 1; req; chk reason=0:SacrificeCost; chk has_offer=10; pickc 10",
                );
                if matches!(g.req().reason, Reason::CommanderReturn { .. }) {
                    exec(&mut g, "flag cmd");
                }
                exec(&mut g, "restore; pay 4");
            }
            // A free alternative cost asks no mana window.
            _ if tax => exec(&mut g, "pay 4"),
            _ => {}
        }
        if matches!(g.req().reason, Reason::CommanderReturn { .. }) {
            exec(&mut g, "flag cmd");
        }
        exec(&mut g, "restore");
        assert_recoverable_pending(&g);
        if after == "bounce" {
            exec(
                &mut g,
                "play 8 t=10 pay=7 prio; to_choice; flag cmd; restore",
            );
        }
        exec(&mut g, "settle; chk life 1=40");
    }

    for (raw, board, lead, tgt, offer, pay, ending) in [
        (
            MOGG,
            "0H Mogg Salvage; 1B Sol Ring; 0B Mountain; 1B Island",
            "",
            "t 1",
            Some(0),
            "settle",
            "zone 1=G1",
        ),
        (
            MOGG,
            "0H Mogg Salvage; 1B Sol Ring; 1B Island",
            "",
            "",
            None,
            "",
            "",
        ),
        (
            MOGG,
            "0H Mogg Salvage; 1B Sol Ring; 0B Mountain",
            "",
            "",
            None,
            "",
            "",
        ),
        (
            SNUFF_OUT,
            "0H Snuff Out; 1B Grizzly Bears; 0B Swamp",
            "",
            "chk chosen_costs 1=Pay 4 life; t 1",
            Some(0),
            "settle",
            "zone 1=G1; life 0=36",
        ),
        (
            SNUFF_OUT,
            "0H Snuff Out; 1B Grizzly Bears",
            "",
            "",
            None,
            "",
            "",
        ),
        (
            SNUFF_OUT,
            "life 0=3; 0H Snuff Out; 1B Grizzly Bears; 0B Swamp",
            "",
            "",
            None,
            "",
            "",
        ),
        (
            SNUFF_OUT,
            "life 0=4; 0H Snuff Out; 1B Grizzly Bears; 0B Swamp; 1B Thorn of Amethyst; 0B Mana Confluence",
            "",
            "t 1",
            Some(1),
            "",
            "zone 0=H0; life 0=3",
        ),
        (
            FLARE,
            "0H Flare of Cultivation; 0B Grizzly Bears",
            "",
            "",
            Some(0),
            "pickc 1; req; choice; pick -; settle",
            "zone 1=G0",
        ),
        (
            FLARE,
            "0H Flare of Cultivation; 0B Isamaru, Hound of Konda",
            "",
            "",
            None,
            "",
            "",
        ),
        (
            ABOLISH,
            "0H Abolish; 1B Sol Ring; 0H Plains",
            "",
            "t 1",
            Some(0),
            "pickc 2; settle",
            "zone 1=G1; zone 2=G0",
        ),
        (
            ABOLISH,
            "0H Abolish; 1B Sol Ring; 0H Island",
            "",
            "",
            None,
            "",
            "",
        ),
        (
            FORCE,
            "0H Force of Will; 0H Lightning Bolt; 0B Mountain; 0H Unsummon",
            "play 1 t=p1 pay=2 prio",
            "chk chosen_costs 1=Pay 1 life, exile a blue card; t s0",
            Some(0),
            "pickc 3; settle",
            "life 0=39; life 1=40; zone 3=E",
        ),
        (
            FORCE,
            "0H Force of Will; 0H Lightning Bolt; 0B Mountain; 0H Lightning Bolt",
            "play 1 t=p1 pay=2 prio",
            "",
            None,
            "",
            "",
        ),
        (GUSH, "0H Gush; 0B Island", "", "", None, "", ""),
        (
            GUSH,
            "0H Gush; 0B Island*2",
            "",
            "",
            Some(0),
            "pickc 1; pickc 2; settle",
            "zone 1=H0; zone 2=H0",
        ),
        (
            DAZE,
            "0H Daze; 0H Lightning Bolt; 0B Mountain; 1>0B Island",
            "play 1 t=p1 pay=2 prio",
            "t s0",
            Some(0),
            "pickc 3; req",
            "zone 3=H1",
        ),
    ] {
        mtg_witness::lower_tiers(raw, Tiers::EXECUTES);
        let mut g = setup(
            &[raw, THORN],
            &format!("any; seed=59; {board}; libs Island*3"),
        );
        exec(&mut g, lead);
        announce(
            &mut g,
            offer,
            true,
            matches!(raw, ABOLISH | FORCE) && offer.is_none(),
        );
        if offer.is_none() {
            continue;
        }
        exec(&mut g, tgt);
        check_mv(&g);
        if offer == Some(1) {
            g.req();
            crate::payment_advice::assert_no_advice(&g, PlayerId(0));
            exec(
                &mut g,
                "mana 4; req; chk reason=ManaColor; pick 0; finish_undo; restore",
            );
        } else {
            let (p, res) = pay
                .split_once("; choice")
                .or_else(|| pay.split_once("; settle"))
                .map_or((pay, ""), |(p, _)| (p, &pay[p.len() + 2..]));
            exec(&mut g, p);
            g.req();
            assert_restorable(&g);
            assert_recoverable_pending(&g);
            exec(&mut g, res);
        }
        check(&g, ending);
    }
}
