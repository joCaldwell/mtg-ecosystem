//! CR 115.3, 120.2, 120.4: one source dealing several damage clauses at
//! once ("N damage to any target and M damage to you"). Each clause is a
//! hit with its own amount; each distinct recipient is dealt the sum of
//! its hits as one damage event (CR 615.10, 616.1, 702.64b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{self, DamageHit, DamageTo, SetExpr, Tiers, Verb, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const GOBLIN_ARTILLERY: &str = record!("06db7444-0225-48c8-ab04-d69ff06e97b6");
const GRANGER_GUILDMAGE: &str = record!("0230fdda-d916-457e-9dfd-61783fcf4652");
const CHANDRAS_OUTRAGE: &str = record!("47437865-0032-4f47-b0ab-034cc841bb84");
const BASILISK_COLLAR: &str = record!("f5f4dd28-f4ae-4d39-b9b8-6ebfd63c93fe");
const STAR_OF_EXTINCTION: &str = record!("48220e6c-5752-46e0-9b7f-f0eef274d929");
const STORMS_WRATH: &str = record!("eeb6f5eb-0e16-468e-9dfe-6ec8d8172f86");
const VOLCANIC_SPITE: &str = record!("10426070-2e6f-47a5-bc8d-16dcfb058b26");
const URZAS_ARMOR: &str = record!("e5fa232a-c8f2-4532-88bf-60d1223181b0");
const FOG_BANK: &str = record!("3a2bb47d-228d-499e-a34b-9e10d99e9b2c");
const JACE_BELEREN: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const ARGIVIAN_BLACKSMITH: &str = record!("80240b6b-d20d-4dfb-a2c5-c272c3b43a70");
const JUGGERNAUT: &str = record!("4ac9116f-36bc-4d71-b696-d6ee064e1d58");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen per-part damage witness failed: {result:?}");
    };
    definition.validate().unwrap();
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    *definition
}

/// Seat 0's first main phase; `cards` are (name, seat, zone) in board-id
/// order.
fn seated(seats: u8, cards: &[(&str, u8, Zone)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        GOBLIN_ARTILLERY,
        GRANGER_GUILDMAGE,
        CHANDRAS_OUTRAGE,
        BASILISK_COLLAR,
        STAR_OF_EXTINCTION,
        STORMS_WRATH,
        URZAS_ARMOR,
        FOG_BANK,
        JACE_BELEREN,
        ARGIVIAN_BLACKSMITH,
        JUGGERNAUT,
    ] {
        let definition = lowered(raw);
        if !catalog
            .definitions
            .iter()
            .any(|d| d.oracle_id == definition.oracle_id)
        {
            catalog.definitions.push(definition);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "per-part-damage")
        .step(TurnStep::PrecombatMain)
        .seats(seats);
    for &(name, seat, zone) in cards {
        board = board.card(name, seat, seat, zone);
    }
    let mut g = Game::with_trace(board.libraries("Forest", 6).prepare(), TraceMode::Detailed);
    g.actual_journal = Some(Box::default());
    g
}

fn bf() -> Zone {
    Zone::Battlefield
}

fn hand(seat: PlayerId) -> Zone {
    Zone::Hand { owner: seat }
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_recoverable(g.into());
}

fn object(g: &Game, id: u32) -> ObjectId {
    Driver::object(g, id)
}

fn life(g: &Game, seat: PlayerId) -> Quantity {
    g.state.rules.players[seat.0 as usize].life.clone()
}

fn player(seat: PlayerId) -> TargetEntity {
    TargetEntity::Player { player: seat }
}

fn target(g: &Game, id: u32) -> TargetEntity {
    TargetEntity::Object {
        object: object(g, id),
    }
}

/// Activate board card `id`'s printed ability `index` at `targets`, pay,
/// and resolve; damage-effect choices go to `choose`.
fn activate(
    g: &mut Game,
    id: u32,
    index: u32,
    targets: Vec<TargetEntity>,
    choose: impl FnMut(&mut Game, &Decision<Rules>) -> Option<Answer>,
) {
    let source = object(g, id);
    Driver::action(
        g,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index },
        },
    );
    mtg_witness::equipped::pay_to_priority(g, u64::MAX, targets);
    resolve(g, choose);
}

fn cast(g: &mut Game, id: u32, targets: Vec<TargetEntity>) {
    Driver::cast(g, CardId(id));
    mtg_witness::equipped::pay_to_priority(g, u64::MAX, targets);
    resolve(g, no_choice);
}

fn resolve(g: &mut Game, mut choose: impl FnMut(&mut Game, &Decision<Rules>) -> Option<Answer>) {
    for _ in 0..40 {
        let r = Driver::request(g, u64::MAX);
        let answer = match r.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => return checked(g),
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Replacement { .. } => match choose(g, &r) {
                Some(answer) => answer,
                None => continue,
            },
            ref reason => panic!("resolution request {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("stack did not resolve");
}

fn no_choice(_: &mut Game, d: &Decision<Rules>) -> Option<Answer> {
    panic!("unexpected damage-effect choice {:?}", d.candidates)
}

/// Each positive damage member in the actuals journal: one per damage
/// event, so a "whenever a source deals damage to you" trigger would see
/// one event per entry (CR 603.2c).
fn dealt(g: &mut Game) -> Vec<(DamageRecipient, Quantity)> {
    let journal = g.actual_journal.replace(Box::default()).unwrap();
    journal
        .actuals
        .iter()
        .filter_map(|member| match member.facet(FacetKind::Damage) {
            Some(Facet::Damage { hit, .. }) => Some((hit.recipient, hit.amount.clone())),
            _ => None,
        })
        .collect()
}

fn to_player(seat: PlayerId, amount: i64) -> (DamageRecipient, Quantity) {
    (DamageRecipient::Player { player: seat }, amount.into())
}

fn to_object(g: &Game, id: u32, amount: i64) -> (DamageRecipient, Quantity) {
    (
        DamageRecipient::Permanent {
            object: object(g, id),
        },
        amount.into(),
    )
}

/// The definition's one damage verb, as its hits.
fn damage_verb(definition: &Definition) -> (kir::Ref, Vec<DamageHit>) {
    fn find(value: &serde_json::Value, out: &mut Vec<Verb>) {
        match value {
            serde_json::Value::Object(map) => {
                if map.get("verb").and_then(|v| v.as_str()) == Some("damage") {
                    out.push(serde_json::from_value(value.clone()).unwrap());
                }
                map.values().for_each(|v| find(v, out));
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| find(v, out)),
            _ => {}
        }
    }
    let mut found = vec![];
    find(&serde_json::to_value(definition).unwrap(), &mut found);
    let [Verb::Damage { source, hits }] = <[Verb; 1]>::try_from(found).expect("one damage verb")
    else {
        unreachable!()
    };
    (source, hits)
}

/// CR 115.3, 120.4: "2 damage to any target and 3 damage to you" is two
/// hits of one source. Aimed at its controller, the sums are dealt as ONE
/// event per recipient (CR 615.10, 702.64b): Artillery 5, Guildmage 2.
#[test]
fn per_part_damage_self_target_is_one_event_of_the_sum() {
    let artillery = lowered(GOBLIN_ARTILLERY);
    let (source, hits) = damage_verb(&artillery);
    assert_eq!(source, kir::Ref::Source);
    assert_eq!(hits.len(), 2);
    assert_eq!(
        hits[0].to,
        [DamageTo::Ref {
            who: kir::Ref::Target { slot: 0 }
        }]
    );
    assert!(matches!(hits[1].to.as_slice(), [DamageTo::Players { .. }]));

    let mut g = seated(2, &[("Goblin Artillery", 0, bf())]);
    activate(&mut g, 0, 0, vec![player(P0)], no_choice);
    assert_eq!(life(&g, P0), 35.into());
    assert_eq!(dealt(&mut g), [to_player(P0, 5)]);

    let mut g = seated(2, &[("Granger Guildmage", 0, bf()), ("Mountain", 0, bf())]);
    activate(&mut g, 0, 0, vec![player(P0)], no_choice);
    assert_eq!(life(&g, P0), 38.into());
    assert_eq!(dealt(&mut g), [to_player(P0, 2)]);
}

/// CR 615.10: Urza's Armor ("If a source would deal damage to you, prevent
/// 1 of that damage.") applies once to the one 2-damage event, not once
/// per hit, so its controller loses 1.
#[test]
fn per_part_damage_prevention_applies_once_to_the_summed_event() {
    let mut g = seated(
        2,
        &[
            ("Granger Guildmage", 0, bf()),
            ("Mountain", 0, bf()),
            ("Urza's Armor", 0, bf()),
        ],
    );
    activate(&mut g, 0, 0, vec![player(P0)], no_choice);
    assert_eq!(life(&g, P0), 39.into());
    assert_eq!(dealt(&mut g), [to_player(P0, 1)]);
}

/// CR 115.3: Chandra's Outrage's two hits are separate events to separate
/// recipients. Argivian Blacksmith's shield ("Prevent the next 2 damage
/// that would be dealt to target artifact creature this turn.") prevents 2
/// of the 4 to Juggernaut; its controller's 2 is untouched.
#[test]
fn per_part_damage_prevention_on_one_hit_leaves_the_other() {
    let mut g = seated(
        2,
        &[
            ("Argivian Blacksmith", 0, bf()),
            ("Chandra's Outrage", 0, hand(P0)),
            ("Mountain", 0, bf()),
            ("Mountain", 0, bf()),
            ("Mountain", 0, bf()),
            ("Mountain", 0, bf()),
            ("Juggernaut", 1, bf()),
        ],
    );
    let juggernaut = target(&g, 6);
    activate(&mut g, 0, 0, vec![juggernaut], no_choice);
    dealt(&mut g);
    cast(&mut g, 1, vec![juggernaut]);
    assert_eq!(g.current(object(&g, 6)).unwrap().marked_damage, 2.into());
    assert_eq!(life(&g, P1), 38.into());
    assert_eq!(dealt(&mut g), [to_object(&g, 6, 2), to_player(P1, 2)]);
}

/// CR 120.3f, 702.15b: lifelink gains the damage dealt. Both hits of the
/// lifelinked Artillery at its controller are one 5-damage event and one
/// gain of 5.
#[test]
fn per_part_damage_lifelink_gains_the_sum_once() {
    let mut g = seated(
        2,
        &[
            ("Goblin Artillery", 0, bf()),
            ("Basilisk Collar", 0, bf()),
            ("Mountain", 0, bf()),
            ("Mountain", 0, bf()),
        ],
    );
    let artillery = target(&g, 0);
    activate(&mut g, 1, 0, vec![artillery], no_choice);
    dealt(&mut g);
    let source = object(&g, 0);
    activate(&mut g, 0, 0, vec![player(P0)], no_choice);
    assert_eq!(life(&g, P0), 40.into());
    let journal = g.actual_journal.take().unwrap();
    let changes: Vec<_> = journal
        .actuals
        .iter()
        .filter_map(|member| match member.facet(FacetKind::Life) {
            Some(Facet::Life(change)) => Some(change.clone()),
            _ => None,
        })
        .collect();
    let gains: Vec<_> = changes
        .iter()
        .filter(|c| c.player == P0 && c.current > c.previous)
        .collect();
    let [gain] = gains.as_slice() else {
        panic!("expected one life gain: {changes:?}");
    };
    assert_eq!(gain.source, Some(source));
    let mut gained = gain.current.clone();
    gained.subtract(&gain.previous);
    assert_eq!(gained, 5.into());
}

/// CR 120.3c: Artillery's 2 at Jace Beleren removes 2 loyalty counters;
/// its controller is still dealt 3.
#[test]
fn per_part_damage_planeswalker_hit_removes_loyalty() {
    let mut g = seated(
        2,
        &[("Goblin Artillery", 0, bf()), ("Jace Beleren", 1, bf())],
    );
    let jace = target(&g, 1);
    activate(&mut g, 0, 0, vec![jace], no_choice);
    assert_eq!(g.current(object(&g, 1)).unwrap().loyalty_counters, 1.into());
    assert_eq!(life(&g, P0), 37.into());
    assert_eq!(dealt(&mut g), [to_object(&g, 1, 2), to_player(P0, 3)]);
}

/// CR 120.2, 608.2c: "each creature and each planeswalker" is one quantified
/// set with one amount, folded into one `Matching` part with `AnyOf`; each
/// member is dealt 20 once.
#[test]
fn per_part_damage_each_parts_fold_into_one_set() {
    let star = lowered(STAR_OF_EXTINCTION);
    let (_, hits) = damage_verb(&star);
    let [DamageHit { to, .. }] = hits.as_slice() else {
        panic!("{hits:?}");
    };
    let [
        DamageTo::Objects {
            set: SetExpr::Matching { filter, .. },
        },
    ] = to.as_slice()
    else {
        panic!("{to:?}");
    };
    assert!(
        matches!(filter.0.as_slice(), [kir::Atom::AnyOf { alternatives }] if alternatives.len() == 2)
    );

    let mut cards = vec![("Star of Extinction", 0, hand(P0))];
    cards.extend(std::iter::repeat_n(("Mountain", 0, bf()), 8));
    cards.extend([
        ("Grizzly Bears", 1, bf()),
        ("Jace Beleren", 1, bf()),
        ("Forest", 1, bf()),
    ]);
    let mut g = seated(2, &cards);
    let (bears, jace) = (object(&g, 9), object(&g, 10));
    let land = target(&g, 11);
    cast(&mut g, 0, vec![land]);
    let dealt = dealt(&mut g);
    assert_eq!(
        dealt,
        [
            (DamageRecipient::Permanent { object: bears }, 20.into()),
            (DamageRecipient::Permanent { object: jace }, 20.into()),
        ]
    );
}

/// Printed place orders a folded set: Storm's Wrath ("… deals 4 damage to
/// each creature and each planeswalker.") deals to the creature before a
/// planeswalker that entered the battlefield earlier.
#[test]
fn per_part_damage_fold_keeps_printed_order() {
    let mut cards = vec![("Storm's Wrath", 0, hand(P0))];
    cards.extend(std::iter::repeat_n(("Mountain", 0, bf()), 4));
    cards.extend([("Jace Beleren", 1, bf()), ("Grizzly Bears", 1, bf())]);
    let mut g = seated(2, &cards);
    let (jace, bears) = (object(&g, 5), object(&g, 6));
    cast(&mut g, 0, vec![]);
    assert_eq!(
        dealt(&mut g),
        [
            (DamageRecipient::Permanent { object: bears }, 4.into()),
            (DamageRecipient::Permanent { object: jace }, 4.into()),
        ]
    );
}

/// CR 120.1a, 120.3h: a battle is a damage recipient of its own kind, and
/// battle cards are not admitted. Volcanic Spite ("… deals 3 damage to
/// target creature, planeswalker, or battle.") rejects at its recipient
/// rather than dropping the battle alternative.
#[test]
fn per_part_damage_battle_recipient_rejects() {
    let result = mtg_witness::compile_pinned(VOLCANIC_SPITE);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { reason, .. }
            if reason == "operand:damage_recipient:battle"),
        "{result:?}"
    );
}

/// CR 616.1, 800.4a: two Urza's Armors make the controller's entry wait on
/// their order choice. The pending batch recovers; the targeted player
/// concedes during it, so their entry leaves with them, and the controller
/// still takes 3 − 2 = 1.
#[test]
fn per_part_damage_pending_order_choice_survives_concession() {
    let mut g = seated(
        3,
        &[
            ("Goblin Artillery", 0, bf()),
            ("Urza's Armor", 0, bf()),
            ("Urza's Armor", 0, bf()),
        ],
    );
    let mut conceded = false;
    let mut choices = 0;
    activate(&mut g, 0, 0, vec![player(P1)], |g, r| {
        assert_eq!(r.player, P0);
        assert_eq!(r.candidates.len(), 2);
        checked(g);
        if !conceded {
            conceded = true;
            g.concede(P1).unwrap();
            checked(g);
            return None;
        }
        choices += 1;
        Some(r.select(r.candidates[0].clone()))
    });
    assert!(conceded && !g.is_live(P1));
    assert_eq!(choices, 1);
    assert_eq!(life(&g, P0), 39.into());
    assert_eq!(dealt(&mut g), [to_player(P0, 1)]);
}
