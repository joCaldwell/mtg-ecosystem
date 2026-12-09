//! CR 118.9, 601.2b and 903.3d: a spell's own printed alternative cost,
//! "If [condition], you may cast this spell without paying its mana cost"
//! or "you may [cost] rather than pay this spell's mana cost", is offered
//! when its printed condition holds as the caster announces it and its
//! life and chosen objects can be paid in full (CR 119.4, 601.2h). The
//! condition is read once (CR 601.2b); taxes still apply (CR 118.9d) and
//! the mana value is unchanged (CR 118.9c). A returned permanent goes to
//! its owner's hand (CR 400.3).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const FIERCE_GUARDIANSHIP: &str = record!("d09c9cba-fdd2-479b-ad5d-d05181c3e3f9");
const DEADLY_ROLLICK: &str = record!("0456ec64-2c81-4763-a352-8ff64a4c3d6b");
const OBSCURING_HAZE: &str = record!("d0a31db0-69db-405c-99a3-945617900c54");
const MOGG_SALVAGE: &str = record!("0923ad85-2ea4-4463-8f71-b7d0a162b486");
const THORN_OF_AMETHYST: &str = record!("0c6c5336-9233-4ab1-9d55-79f20be7ea57");
const PHYREXIAN_TOWER: &str = record!("1861e642-21d5-4232-89f3-b5557f2946c1");
const SNUFF_OUT: &str = record!("324824cb-f938-401c-b9b5-d8908b431ef0");
const FLARE_OF_CULTIVATION: &str = record!("1766f1f4-0924-4436-8379-94030adcccc5");
const ABOLISH: &str = record!("d6d7faa8-ecc9-408b-9c46-a0f62c74f567");
const FORCE_OF_WILL: &str = record!("956381ba-6d37-4a8a-846c-bad79222dbee");
const GUSH: &str = record!("16d8ee99-8ec8-429f-9ba7-818a74b6f910");
const DAZE: &str = record!("70486bee-6ee7-41ea-b834-8caf4699302b");

/// Where the board's one Isamaru is, and whether it is a commander.
#[derive(Clone, Copy, Debug)]
enum Commander {
    Absent,
    /// Owned and controlled by the caster.
    Own,
    /// The caster's commander, still in the command zone.
    CommandZone,
    /// The caster's commander under an opponent's control.
    Lent,
    /// Seat 2's commander under the caster's control (CR 903.3d).
    Borrowed,
    /// The caster's Isamaru, not a commander.
    Ordinary,
}

/// What a printed cost's life or chosen objects pay with.
#[derive(Clone, Copy, Debug)]
enum Payer {
    Nothing,
    /// The caster controls a Swamp and has this much life.
    Swamp(i64),
    /// The caster controls a Grizzly Bears.
    GreenCreature,
    /// The caster's hand holds a Plains card, or else an Island card.
    PlainsCard(bool),
    /// The caster's hand holds a blue card (Unsummon), or else a red one.
    BlueCard(bool),
    /// The caster controls only this many Islands.
    Islands(u8),
    /// The caster controls one Island seat 1 owns.
    BorrowedIsland,
}

/// What happens after the offer.
#[derive(Clone, Copy, Debug)]
enum Then {
    Take,
    /// Decline, pay in full, then bounce the commander with the spell on
    /// the stack.
    DeclineThenBounce,
    /// Decline and sacrifice the commander to a mana ability while paying
    /// (CR 601.2g).
    DeclineSacrificingToTower,
    /// Take, then the commander's owner concedes before mana (CR 800.4a).
    TakeThenOwnerConcedes,
    /// Take, then pay the tax with Mana Confluence's 1 life, leaving too
    /// little life for the alternative: the cast reverses (CR 119.4).
    TaxPaidWithLife,
}

struct Seats {
    cards: Vec<&'static str>,
    board: Option<Board>,
}

impl Seats {
    fn add(&mut self, name: &'static str, owner: u8, controller: u8, zone: Zone) -> u32 {
        self.board = Some(
            self.board
                .take()
                .unwrap()
                .card(name, owner, controller, zone),
        );
        self.cards.push(name);
        u32::try_from(self.cards.len() - 1).unwrap()
    }

    fn land(&mut self, name: &'static str, seat: u8) -> u32 {
        self.add(name, seat, seat, Zone::Battlefield)
    }
}

/// Quote the printed alternative cost of seat 0's card in hand.
fn quote(g: &mut Game, card: u32) -> Option<(String, ManaCost)> {
    Driver::request(g, u64::MAX);
    let oracle_id = g.definition(CardId(card)).unwrap().oracle_id.clone();
    let handle = observation(g, 0)
        .view
        .objects
        .iter()
        .find(|o| o.oracle_id == oracle_id && o.zone == Zone::Hand { owner: PlayerId(0) })
        .unwrap()
        .handle
        .clone();
    g.quote_alternative_cast_cost(PlayerId(0), &handle).unwrap()
}

/// One printed-condition row: the offer follows the condition as the cast
/// announces it, a taken offer pays nothing beyond taxes, and a board
/// change after the announcement changes neither the offer nor the
/// selection. Every step is state-checked and the end replays.
#[test]
fn printed_alternative_costs_offer_under_their_printed_condition() {
    let hand = Zone::Hand { owner: PlayerId(0) };
    for (spell, commander, (mountain, island), thorn, payer, then, offered) in [
        (
            "Fierce Guardianship",
            Commander::Own,
            (true, false),
            false,
            Payer::Nothing,
            Then::Take,
            true,
        ),
        (
            "Fierce Guardianship",
            Commander::Own,
            (true, false),
            true,
            Payer::Nothing,
            Then::Take,
            true,
        ),
        (
            "Fierce Guardianship",
            Commander::CommandZone,
            (true, false),
            false,
            Payer::Nothing,
            Then::Take,
            false,
        ),
        (
            "Fierce Guardianship",
            Commander::Lent,
            (true, false),
            false,
            Payer::Nothing,
            Then::Take,
            false,
        ),
        (
            "Fierce Guardianship",
            Commander::Ordinary,
            (true, false),
            false,
            Payer::Nothing,
            Then::Take,
            false,
        ),
        (
            "Fierce Guardianship",
            Commander::Own,
            (true, false),
            false,
            Payer::Nothing,
            Then::DeclineThenBounce,
            true,
        ),
        (
            "Fierce Guardianship",
            Commander::Own,
            (true, false),
            false,
            Payer::Nothing,
            Then::DeclineSacrificingToTower,
            true,
        ),
        (
            "Deadly Rollick",
            Commander::Borrowed,
            (false, false),
            false,
            Payer::Nothing,
            Then::TakeThenOwnerConcedes,
            true,
        ),
        (
            "Obscuring Haze",
            Commander::Own,
            (false, false),
            false,
            Payer::Nothing,
            Then::Take,
            true,
        ),
        (
            "Mogg Salvage",
            Commander::Absent,
            (true, true),
            false,
            Payer::Nothing,
            Then::Take,
            true,
        ),
        (
            "Mogg Salvage",
            Commander::Absent,
            (false, true),
            false,
            Payer::Nothing,
            Then::Take,
            false,
        ),
        (
            "Mogg Salvage",
            Commander::Absent,
            (true, false),
            false,
            Payer::Nothing,
            Then::Take,
            false,
        ),
        (
            "Snuff Out",
            Commander::Absent,
            (false, false),
            false,
            Payer::Swamp(40),
            Then::Take,
            true,
        ),
        (
            "Snuff Out",
            Commander::Absent,
            (false, false),
            false,
            Payer::Nothing,
            Then::Take,
            false,
        ),
        (
            "Snuff Out",
            Commander::Absent,
            (false, false),
            false,
            Payer::Swamp(3),
            Then::Take,
            false,
        ),
        (
            "Snuff Out",
            Commander::Absent,
            (false, false),
            true,
            Payer::Swamp(4),
            Then::TaxPaidWithLife,
            true,
        ),
        (
            "Flare of Cultivation",
            Commander::Absent,
            (false, false),
            false,
            Payer::GreenCreature,
            Then::Take,
            true,
        ),
        (
            "Flare of Cultivation",
            Commander::Ordinary,
            (false, false),
            false,
            Payer::Nothing,
            Then::Take,
            false,
        ),
        (
            "Abolish",
            Commander::Absent,
            (false, false),
            false,
            Payer::PlainsCard(true),
            Then::Take,
            true,
        ),
        (
            "Abolish",
            Commander::Absent,
            (false, false),
            false,
            Payer::PlainsCard(false),
            Then::Take,
            false,
        ),
        (
            "Force of Will",
            Commander::Absent,
            (true, false),
            false,
            Payer::BlueCard(true),
            Then::Take,
            true,
        ),
        (
            "Force of Will",
            Commander::Absent,
            (true, false),
            false,
            Payer::BlueCard(false),
            Then::Take,
            false,
        ),
        (
            "Gush",
            Commander::Absent,
            (false, false),
            false,
            Payer::Islands(1),
            Then::Take,
            false,
        ),
        (
            "Gush",
            Commander::Absent,
            (false, false),
            false,
            Payer::Islands(2),
            Then::Take,
            true,
        ),
        (
            "Daze",
            Commander::Absent,
            (true, false),
            false,
            Payer::BorrowedIsland,
            Then::Take,
            true,
        ),
    ] {
        let row = format!("{spell} {commander:?} {mountain} {island} {thorn} {payer:?} {then:?}");
        let mut seats = Seats {
            cards: vec![],
            board: Some(board(&[
                (FIERCE_GUARDIANSHIP, Some(Tiers::EXECUTES)),
                (DEADLY_ROLLICK, Some(Tiers::EXECUTES)),
                (OBSCURING_HAZE, Some(Tiers::EXECUTES)),
                (MOGG_SALVAGE, Some(Tiers::EXECUTES)),
                (SNUFF_OUT, Some(Tiers::EXECUTES)),
                (FLARE_OF_CULTIVATION, Some(Tiers::EXECUTES)),
                (ABOLISH, Some(Tiers::EXECUTES)),
                (FORCE_OF_WILL, Some(Tiers::EXECUTES)),
                (GUSH, Some(Tiers::EXECUTES)),
                (DAZE, Some(Tiers::EXECUTES)),
                (THORN_OF_AMETHYST, None),
                (PHYREXIAN_TOWER, None),
            ])),
        };
        let card = seats.add(spell, 0, 0, hand);
        let isamaru = match commander {
            Commander::Absent => None,
            Commander::Own | Commander::Ordinary => {
                Some(seats.add("Isamaru, Hound of Konda", 0, 0, Zone::Battlefield))
            }
            Commander::CommandZone => Some(seats.add(
                "Isamaru, Hound of Konda",
                0,
                0,
                Zone::Command { owner: PlayerId(0) },
            )),
            Commander::Lent => Some(seats.add("Isamaru, Hound of Konda", 0, 1, Zone::Battlefield)),
            Commander::Borrowed => {
                Some(seats.add("Isamaru, Hound of Konda", 2, 0, Zone::Battlefield))
            }
        };
        // A noncreature spell to counter or target.
        let bolt = matches!(spell, "Fierce Guardianship" | "Force of Will" | "Daze")
            .then(|| seats.add("Lightning Bolt", 0, 0, hand));
        let bounce =
            matches!(then, Then::DeclineThenBounce).then(|| seats.add("Unsummon", 0, 0, hand));
        let mountain = mountain.then(|| seats.land("Mountain", 0));
        let thorn_mountain = thorn.then(|| seats.land("Mountain", 0));
        if thorn {
            seats.land("Thorn of Amethyst", 1);
        }
        if island {
            seats.land("Island", 1);
        }
        let tower = matches!(then, Then::DeclineSacrificingToTower)
            .then(|| seats.land("Phyrexian Tower", 0));
        let confluence =
            matches!(then, Then::TaxPaidWithLife).then(|| seats.land("Mana Confluence", 0));
        let paid_with: Vec<u32> = match payer {
            Payer::Nothing => vec![],
            Payer::Swamp(_) => vec![seats.land("Swamp", 0)],
            Payer::GreenCreature => vec![seats.land("Grizzly Bears", 0)],
            Payer::PlainsCard(plains) => {
                vec![seats.add(if plains { "Plains" } else { "Island" }, 0, 0, hand)]
            }
            Payer::BlueCard(blue) => {
                vec![seats.add(if blue { "Unsummon" } else { "Lightning Bolt" }, 0, 0, hand)]
            }
            Payer::Islands(n) => (0..n).map(|_| seats.land("Island", 0)).collect(),
            Payer::BorrowedIsland => vec![seats.add("Island", 1, 0, Zone::Battlefield)],
        };
        // A return cost's rows control only the Islands they pay with.
        let islands: Vec<u32> = if matches!(payer, Payer::Islands(_) | Payer::BorrowedIsland) {
            vec![]
        } else {
            (0..4).map(|_| seats.land("Island", 0)).collect()
        };
        let bears = seats.land("Grizzly Bears", 1);
        let ring = seats.land("Sol Ring", 1);
        let mut fixture = seats.board.take().unwrap();
        if !matches!(commander, Commander::Absent | Commander::Ordinary) {
            fixture = fixture.commander(CardId(isamaru.unwrap()));
        }
        if let Payer::Swamp(life) = payer {
            fixture = fixture.life(PlayerId(0), life.into());
        }
        let mut g = Game::with_trace(
            fixture.libraries("Island", 3).seed([59; 32]).prepare(),
            TraceMode::Detailed,
        );
        let isamaru = isamaru.map(|card| Driver::object(&g, card));
        // Fierce Guardianship needs a noncreature spell to counter.
        let bolt_id = bolt.map(|bolt| {
            Driver::cast(&mut g, CardId(bolt));
            let d = Driver::request(&mut g, 1);
            g.respond(
                d.player,
                d.id,
                d.entity_targets(vec![TargetEntity::Player {
                    player: PlayerId(1),
                }]),
            )
            .unwrap();
            let lands: Vec<u32> = mountain.into_iter().chain(thorn_mountain).collect();
            Driver::pay(&mut g, &lands);
            g.state.rules.stack.last().unwrap().id
        });
        let quoted = quote(&mut g, card);
        assert_eq!(quoted.is_some(), offered, "{row}");
        if let Some((identity, cost)) = &quoted {
            assert_eq!(identity, mtg_contracts::PRINTED_ALTERNATIVE_COST, "{row}");
            assert_eq!(cost.generic, Quantity::from(i64::from(thorn)), "{row}");
            assert!(cost.colored.is_empty(), "{row}");
        }
        Driver::cast(&mut g, CardId(card));
        if offered {
            let d = expect(&mut g, 0, Reason::AdditionalCosts);
            let [Candidate::AdditionalCost { id, .. }] = d.candidates.as_slice() else {
                panic!("{row}: one printed alternative, got {d:?}");
            };
            assert_eq!(id, mtg_contracts::PRINTED_ALTERNATIVE_COST, "{row}");
            let take = !matches!(
                then,
                Then::DeclineThenBounce | Then::DeclineSacrificingToTower
            );
            let picks = if take { vec![0] } else { vec![] };
            g.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
                .unwrap();
        }
        if !offered {
            // Not offered: the paid cast announces no optional cost. Only
            // the offer is the claim; reverse the pending cast. A hand card
            // the cost would need is hidden, so the announcement still
            // opens, offering the caster nothing (CR 601.2h).
            let d = Driver::request(&mut g, u64::MAX);
            if matches!(payer, Payer::PlainsCard(false) | Payer::BlueCard(false)) {
                assert_eq!(d.reason, Reason::AdditionalCosts, "{row}");
                assert!(d.candidates.is_empty(), "{row}");
                assert!(observation(&g, 1).decision.is_none(), "{row}");
            } else {
                assert_ne!(d.reason, Reason::AdditionalCosts, "{row}");
            }
            checked(&g);
            continue;
        }
        let target = match spell {
            "Fierce Guardianship" | "Force of Will" | "Daze" => Some(Candidate::Stack {
                stack: bolt_id.unwrap(),
            }),
            "Deadly Rollick" => Some(Candidate::Object {
                object: Driver::object(&g, bears),
            }),
            "Mogg Salvage" | "Abolish" => Some(Candidate::Object {
                object: Driver::object(&g, ring),
            }),
            "Snuff Out" => Some(Candidate::Object {
                object: Driver::object(&g, bears),
            }),
            _ => None,
        };
        if let Some(target) = target {
            let reason = Driver::request(&mut g, u64::MAX).reason;
            pick(&mut g, 0, reason, &[target]);
        }
        let entry = g
            .state
            .rules
            .stack
            .iter()
            .find(|e| e.source.is_some_and(|s| s.card == CardId(card)))
            .unwrap();
        // CR 118.9c: the mana value is the printed one.
        assert_eq!(
            g.stack_mana_value(entry).unwrap(),
            g.definition(CardId(card))
                .unwrap()
                .characteristics
                .printed_mana_value(),
            "{row}"
        );
        if matches!(then, Then::TakeThenOwnerConcedes) {
            g.concede(PlayerId(2)).unwrap();
            Driver::request(&mut g, u64::MAX);
            assert!(g.current(isamaru.unwrap()).is_err());
            checked(&g);
        }
        match then {
            // Thorn of Amethyst's tax is the free cast's whole cost.
            Then::Take | Then::TakeThenOwnerConcedes => {
                Driver::pay(&mut g, &islands[..usize::from(thorn)]);
                // CR 601.2h: the chosen objects, chosen as the cost is paid.
                let mut unpaid = paid_with.iter();
                loop {
                    let d = Driver::request(&mut g, u64::MAX);
                    if !matches!(
                        d.reason,
                        Reason::SacrificeCost | Reason::ChosenObjectCost { .. }
                    ) {
                        break;
                    }
                    checked(&g);
                    let object = Driver::object(&g, *unpaid.next().unwrap());
                    answer_candidate(&mut g, &d, Candidate::Object { object });
                }
            }
            Then::TaxPaidWithLife => {
                let confluence = Driver::object(&g, confluence.unwrap());
                let payment = Driver::request(&mut g, 1);
                let source = payment
                    .index(&Candidate::Action {
                        action: Action::ActivateMana { object: confluence },
                    })
                    .unwrap();
                g.respond(
                    payment.player,
                    payment.id,
                    Answer::Pay {
                        pay: PayAnswer::Activate { source },
                    },
                )
                .unwrap();
                let color = Driver::request(&mut g, 1);
                assert!(matches!(color.reason, Reason::ManaColor { .. }), "{row}");
                g.respond(
                    color.player,
                    color.id,
                    Answer::Pick {
                        picks: vec![vec![0]],
                    },
                )
                .unwrap();
                Driver::pay(&mut g, &[]);
                // CR 119.4, 734.1: 3 life can't pay 4; the cast reverses.
                assert_eq!(life(&g, 0), 3.into(), "{row}");
                assert_eq!(zone_of(&g, card), hand, "{row}");
                checked(&g);
                continue;
            }
            Then::DeclineThenBounce => Driver::pay(&mut g, &islands[..3]),
            Then::DeclineSacrificingToTower => {
                let tower = Driver::object(&g, tower.unwrap());
                let payment = Driver::request(&mut g, 1);
                let source = payment
                    .index(&Candidate::Action {
                        action: Action::ActivateMana { object: tower },
                    })
                    .unwrap();
                g.respond(
                    payment.player,
                    payment.id,
                    Answer::Pay {
                        pay: PayAnswer::Activate { source },
                    },
                )
                .unwrap();
                let ability = Driver::request(&mut g, 1);
                answer_candidate(
                    &mut g,
                    &ability,
                    Candidate::ManaAbility {
                        ability: mtg_core::ManaAbilityIdentity::Printed { index: 1 },
                    },
                );
                let cost = expect(&mut g, 0, Reason::SacrificeCost);
                answer_candidate(
                    &mut g,
                    &cost,
                    Candidate::Object {
                        object: isamaru.unwrap(),
                    },
                );
                commander_to_command_zone(&mut g);
                checked(&g);
                Driver::pay(&mut g, &islands[..1]);
            }
        }
        commander_to_command_zone(&mut g);
        // CR 601.2b: the spell, paid or free, is on the stack and restores.
        checked(&g);
        assert_recoverable_pending(&g);
        if let Payer::BorrowedIsland = payer {
            // CR 400.3: the returned Island is in its owner's hand.
            assert_eq!(
                zone_of(&g, paid_with[0]),
                Zone::Hand { owner: PlayerId(1) },
                "{row}"
            );
            continue;
        }
        if let Some(bounce) = bounce {
            Driver::cast(&mut g, CardId(bounce));
            Driver::pick_object(&mut g, isamaru.unwrap());
            Driver::pay(&mut g, &islands[3..]);
            while g.current(isamaru.unwrap()).is_ok() {
                let d = Driver::request(&mut g, 1);
                if matches!(d.reason, Reason::CommanderReturn { .. }) {
                    commander_to_command_zone(&mut g);
                } else {
                    assert_eq!(d.reason, Reason::Priority, "{row}");
                    Driver::pass(&mut g);
                }
            }
            checked(&g);
        }
        if spell == "Flare of Cultivation" {
            // Find no basic land: "up to two" (CR 701.23d).
            let search = loop {
                let d = Driver::request(&mut g, 1);
                if d.reason != Reason::Priority {
                    break d;
                }
                Driver::pass(&mut g);
            };
            g.respond(
                search.player,
                search.id,
                Answer::Pick {
                    picks: vec![vec![]],
                },
            )
            .unwrap();
        }
        settle(&mut g);
        match spell {
            "Fierce Guardianship" => assert_eq!(life(&g, 1), 40.into(), "{row}"),
            "Force of Will" => {
                assert_eq!(life(&g, 1), 40.into(), "{row}");
                assert_eq!(life(&g, 0), 39.into(), "{row}");
                assert_eq!(zone_of(&g, paid_with[0]), Zone::Exile, "{row}");
            }
            "Gush" => {
                for &island in &paid_with {
                    assert_eq!(zone_of(&g, island), hand, "{row}");
                }
            }
            "Deadly Rollick" => assert_eq!(zone_of(&g, bears), Zone::Exile, "{row}"),
            "Mogg Salvage" | "Abolish" => assert_eq!(
                zone_of(&g, ring),
                Zone::Graveyard { owner: PlayerId(1) },
                "{row}"
            ),
            "Snuff Out" => {
                assert_eq!(
                    zone_of(&g, bears),
                    Zone::Graveyard { owner: PlayerId(1) },
                    "{row}"
                );
                assert_eq!(life(&g, 0), 36.into(), "{row}");
            }
            _ => {}
        }
        // The sacrificed creature or discarded card.
        if let (Payer::GreenCreature | Payer::PlainsCard(true), [paid]) = (payer, &paid_with[..]) {
            assert_eq!(
                zone_of(&g, *paid),
                Zone::Graveyard { owner: PlayerId(0) },
                "{row}"
            );
        }
    }
}

fn zone_of(g: &Game, card: u32) -> Zone {
    g.state.rules.objects[&CardId(card)].zone
}

/// CR 903.9a: a commander leaving the battlefield may go to the command zone.
fn commander_to_command_zone(g: &mut Game) {
    let d = Driver::request(g, u64::MAX);
    if matches!(d.reason, Reason::CommanderReturn { .. }) {
        answer_candidate(
            g,
            &d,
            Candidate::Flag {
                flag: Flag::CommandZone,
            },
        );
    }
}
