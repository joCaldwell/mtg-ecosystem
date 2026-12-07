//! CR 115.3, 120.2, 120.4: one source dealing several damage clauses at
//! once ("N damage to any target and M damage to you"). Each clause is a
//! hit with its own amount; each distinct recipient is dealt the sum of
//! its hits as one damage event (CR 615.10, 616.1, 702.64b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{
    self, Amount, Context, DamageHit, DamageTo, PlayerExpr, Pred, SetExpr, Tiers, Verb, ZoneExpr,
    definition_tiers,
};
use mtg_contracts::{Instruction, SpellProgram, TargetDomain, TargetSpec};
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
/// "{T}: This creature deals 1 damage to any target and 1 damage to you."
const FIRESLINGER: &str = record!("0e5a5cee-d068-42cf-bf58-8e1360720be0");
/// "{X}, {T}: This creature deals half X damage, rounded down, to any
/// target, and half X damage, rounded up, to you."
const BANSHEE: &str = record!("438546b8-0b67-4bec-a43b-f2fc7449c90e");
/// "Enchant creature / All damage that would be dealt to you is dealt to
/// enchanted creature instead."
const PARIAH: &str = record!("2c5c8250-1860-42a1-a335-071f54830d37");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen per-part damage witness failed: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

/// The KIR check of `program`'s kernel instructions, with the verb tagged
/// `verb` rewritten by `edit` (on its JSON form) and the targets replaced.
pub(crate) fn check_edited(
    program: &SpellProgram,
    context: Context,
    announced_x: bool,
    targets: &[TargetSpec],
    verb: &str,
    edit: impl Fn(&mut serde_json::Value),
) -> Result<(), kir::KirError> {
    fn find<'a>(value: &'a mut serde_json::Value, verb: &str) -> Option<&'a mut serde_json::Value> {
        if value.get("verb").and_then(|v| v.as_str()) == Some(verb) {
            return Some(value);
        }
        match value {
            serde_json::Value::Object(map) => map.values_mut().find_map(|v| find(v, verb)),
            serde_json::Value::Array(items) => items.iter_mut().find_map(|v| find(v, verb)),
            _ => None,
        }
    }
    let env = kir::Env {
        in_combat: false,
        context,
        source_zone: program.functioning_zone,
        targets,
        event: None,
        single_cost_object: false,
        chosen_counter_removal: false,
        announced_x,
        granted: false,
    };
    let mut edited = 0;
    for instruction in &program.instructions {
        let Instruction::Kernel { node, .. } = instruction;
        let mut json = serde_json::to_value(node).unwrap();
        if let Some(found) = find(&mut json, verb) {
            edit(found);
            edited += 1;
        }
        kir::check(&serde_json::from_value(json).unwrap(), &env)?;
    }
    assert_eq!(edited, 1, "one {verb} verb");
    Ok(())
}

/// The amount "the number of cards in `slot`'s hand", a read of that
/// target player.
pub(crate) fn hand_of(slot: u32) -> serde_json::Value {
    serde_json::to_value(Amount::Count {
        set: SetExpr::Matching {
            zone: ZoneExpr::Hand {
                of: PlayerExpr::target(slot),
            },
            filter: Pred::default(),
        },
    })
    .unwrap()
}

/// The refusal of part amounts that differ in a read that can be absent.
pub(crate) fn refused_parts(result: Result<(), kir::KirError>) {
    match result {
        Err(kir::KirError::Type(found)) => assert_eq!(
            found,
            "part amounts that differ in a read that can be absent (CR 608.2b)"
        ),
        other => panic!("{other:?}"),
    }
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
        FIRESLINGER,
        PARIAH,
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
    assert_eq!(hits[1].to, [you()]);

    let mut g = seated(2, &[("Goblin Artillery", 0, bf())]);
    activate(&mut g, 0, 0, vec![player(P0)], no_choice);
    assert_eq!(life(&g, P0), 35.into());
    assert_eq!(dealt(&mut g), [to_player(P0, 5)]);

    let mut g = seated(2, &[("Granger Guildmage", 0, bf()), ("Mountain", 0, bf())]);
    activate(&mut g, 0, 0, vec![player(P0)], no_choice);
    assert_eq!(life(&g, P0), 38.into());
    assert_eq!(dealt(&mut g), [to_player(P0, 2)]);
}

/// CR 120.1: "to you" is the controller as one recipient, the same
/// reference form as a target, so a fixed "N to any target and M to you"
/// reaches the reviewed tiers of a target hit (no Headless: that needs the
/// parity corpus).
fn you() -> DamageTo {
    DamageTo::Ref {
        who: kir::Ref::controller(Context::Activated),
    }
}

/// CR 120.1, 120.4: Fireslinger and Goblin Artillery deal both hits; their
/// "to you" is one reference recipient. CR 608.2b: with the only target
/// gone before resolution (its player conceded), the ability does not
/// resolve, so its controller is dealt nothing.
#[test]
fn per_part_damage_to_you_is_one_reference_recipient() {
    for (raw, name, amounts) in [
        (FIRESLINGER, "Fireslinger", (1, 1)),
        (GOBLIN_ARTILLERY, "Goblin Artillery", (2, 3)),
    ] {
        let card = lowered(raw);
        assert_eq!(
            definition_tiers(&card).unwrap(),
            Tiers::SEARCH_HOSTING,
            "{name}"
        );
        let (_, hits) = damage_verb(&card);
        assert_eq!(hits[1].to, [you()], "{name}");

        let mut g = seated(3, &[(name, 0, bf())]);
        activate(&mut g, 0, 0, vec![player(P1)], no_choice);
        assert_eq!(life(&g, P1), (40 - amounts.0).into());
        assert_eq!(life(&g, P0), (40 - amounts.1).into());
        assert_eq!(
            dealt(&mut g),
            [to_player(P1, amounts.0), to_player(P0, amounts.1)]
        );

        let mut g = seated(3, &[(name, 0, bf())]);
        let source = object(&g, 0);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: source,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        mtg_witness::equipped::pay_to_priority(&mut g, u64::MAX, vec![player(P1)]);
        g.concede(P1).unwrap();
        resolve(&mut g, no_choice);
        assert_eq!(life(&g, P0), 40.into(), "{name}");
        assert_eq!(dealt(&mut g), [], "{name}");
    }
}

/// CR 608.2b: these are checker neighbours built by editing lowered KIR,
/// not card witnesses. A part amount may read a target only when every part
/// reads it or it is the program's only, mandatory target; otherwise the
/// part reading an illegal target would have to drop alone. Banshee (two
/// halves of the announced X) and Fireslinger as lowered are admitted.
#[test]
fn per_part_damage_checker_compares_part_amount_reads() {
    let banshee = lowered(BANSHEE);
    let ability = &banshee.activated[0];
    check_edited(
        &ability.program,
        Context::Activated,
        true,
        &ability.program.targets,
        "damage",
        |_| {},
    )
    .unwrap();

    let fireslinger = lowered(FIRESLINGER);
    let program = &fireslinger.activated[0].program;
    let check = |targets: &[TargetSpec], edit: &dyn Fn(&mut serde_json::Value)| {
        check_edited(program, Context::Activated, false, targets, "damage", edit)
    };
    check(&program.targets, &|_| {}).unwrap();

    // The only target, mandatory: its being illegal stops the program.
    let mut only = program.targets.clone();
    only[0].domain = TargetDomain::AnyPlayer;
    check(&only, &|verb| verb["hits"][1]["amount"] = hand_of(0)).unwrap();
    // "Up to one": with nothing chosen the program still resolves.
    only[0].announcement.optional = true;
    refused_parts(check(&only, &|verb| verb["hits"][1]["amount"] = hand_of(0)));

    // A second target read by one part's amount only.
    let mut two = program.targets.clone();
    two.push(TargetSpec::new(1, "line:0:99", TargetDomain::AnyPlayer));
    refused_parts(check(&two, &|verb| verb["hits"][1]["amount"] = hand_of(1)));
    // Read by every part: without it no part has its amount.
    check(&two, &|verb| {
        verb["hits"][0]["amount"] = hand_of(1);
        verb["hits"][1]["amount"] = hand_of(1);
    })
    .unwrap();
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

/// Pass priority until `seat` has priority in its own first main phase.
fn pass_to_main(g: &mut Game, seat: PlayerId) {
    for _ in 0..100 {
        let decision = Driver::request(g, u64::MAX);
        if decision.reason == Reason::Priority
            && decision.player == seat
            && g.state.rules.turn_owner == seat
            && g.state.rules.turn.step == TurnStep::PrecombatMain
        {
            return;
        }
        let answer = match decision.reason {
            Reason::Priority => mtg_witness::temporary::pass(&decision),
            Reason::Attackers => decision.attack(vec![]),
            Reason::Blockers => decision.block(vec![]),
            other => panic!("unexpected turn decision: {other:?}"),
        };
        g.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("main phase did not arrive");
}

/// CR 120.4, 615.7, 800.4a: the save of a step in parts names, for each
/// recipient, the hits it is dealt. In a 4-seat game, in P1's turn P0's Goblin Artillery deals
/// 2 to P1 and 3 to P0. P1's Pariah moves P1's 2 to P2's Fog Bank, then P0
/// orders its two Urza's Armors; P1 concedes there. The save round-trips
/// and deals Fog Bank 2 and P0 1. Departed P1's row still has to account
/// for its entry's original amount, and a live row's hits must be the ones
/// the step deals, so forged saves are refused, and a save without the
/// hits does not decode.
#[test]
fn per_part_damage_saved_rows_hold_across_redirect_and_concession() {
    let mut g = seated(
        4,
        &[
            ("Goblin Artillery", 0, bf()),
            ("Urza's Armor", 0, bf()),
            ("Urza's Armor", 0, bf()),
            ("Pariah", 1, hand(P1)),
            ("Plains", 1, bf()),
            ("Plains", 1, bf()),
            ("Plains", 1, bf()),
            ("Fog Bank", 2, bf()),
        ],
    );
    pass_to_main(&mut g, P1);
    let host = target(&g, 7);
    cast(&mut g, 3, vec![host]);
    // P1, P2 and P3 pass; P0 activates in P1's main phase.
    for seat in [P1, P2, PlayerId(3)] {
        let r = Driver::request(&mut g, u64::MAX);
        assert_eq!((&r.reason, r.player), (&Reason::Priority, seat));
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
    }
    let fog_bank = DamageRecipient::Permanent {
        object: object(&g, 7),
    };
    let mut conceded = false;
    activate(&mut g, 0, 0, vec![player(P1)], |g, r| {
        assert_eq!((r.player, r.candidates.len()), (P0, 2));
        if conceded {
            return Some(r.select(r.candidates[0].clone()));
        }
        conceded = true;
        let entries = &g.pending_damage().unwrap().entries;
        assert_eq!(entries[0].recipient, fog_bank);
        assert_eq!(
            entries[0].original_recipient,
            DamageRecipient::Player { player: P1 }
        );
        g.concede(P1).unwrap();

        let saved: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        for lie in ["departed_amount", "live_hits", "no_hits"] {
            let mut json = saved.clone();
            match lie {
                "departed_amount" => {
                    assert_eq!(saved_rows(&mut json)[0]["recipient"]["player"], 1);
                    // The entry and Pariah's application agree; only the
                    // saved hits still name 2.
                    let group = &mut json["state"]["frame"]["batch"]["occurrences"][0]["group"];
                    let entry = &mut group["entries"][0];
                    entry["original_amount"] = "4".into();
                    entry["amount"] = "4".into();
                    let redirect = &mut group["applications"][0];
                    assert_eq!(redirect["damage"], 0);
                    redirect["before"] = "4".into();
                    redirect["after"] = "4".into();
                }
                "live_hits" => saved_rows(&mut json)[1]["hits"] = serde_json::json!([0, 1]),
                "no_hits" => {
                    saved_rows(&mut json)[1]
                        .as_object_mut()
                        .unwrap()
                        .remove("hits");
                    assert!(serde_json::from_value::<Snapshot>(json).is_err());
                    continue;
                }
                _ => unreachable!(),
            }
            let forged: Snapshot = serde_json::from_value(json).unwrap();
            let mut branch = g.fork();
            branch.state = forged.state;
            assert_eq!(
                branch.validate_state(),
                Err("kernel damage entry differs from its step".into()),
                "{lie}"
            );
        }
        // The rest of the step runs from the round-tripped save.
        let restored: Snapshot = serde_json::from_value(saved).unwrap();
        g.state = restored.state;
        checked(g);
        None
    });
    assert!(conceded && !g.is_live(P1));
    assert_eq!(life(&g, P0), 39.into());
    assert_eq!(dealt(&mut g), [(fog_bank, 2.into()), to_player(P0, 1)]);
}

/// The saved recipient rows of the resolving step in parts.
fn saved_rows(json: &mut serde_json::Value) -> &mut serde_json::Value {
    let stage = json["state"]["frames"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .filter_map(|frame| frame.get_mut("task")?.get_mut("stage"))
        .find(|stage| stage["progress"] == "damage")
        .expect("a step in parts");
    &mut stage["recipients"]
}
