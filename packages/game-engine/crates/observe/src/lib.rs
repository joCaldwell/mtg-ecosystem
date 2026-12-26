//! Integer encoding of the viewer's published knowledge. Hidden zone access
//! follows CR 400.2 and 401.2 (pinned20261106):
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]
pub mod action;
pub mod catalog;
mod funding;
#[doc(hidden)]
pub use funding::intrinsic_supply;
use mtg_contracts::marks::MarkName;
use mtg_contracts::{Catalog, Color, Quantity};
use mtg_view::*;
use std::collections::HashMap;

/// Fixed number of object, stack, remembered-library and known-hand rows in
/// each observation.
pub const MAX_ENTITIES: usize = 256;
/// Number of integer features in each player row.
pub const PLAYER_WIDTH: usize = 23;

/// A frame can only be exposed if every entity and every candidate has a row.
/// How many players a row has room for. A learned model reads their columns by
/// place, so a game of another size is refused rather than padded.
pub const ROW_PLAYERS: usize = 4;

pub fn fits_layout(view: &PermittedView, decision: &Decision<Viewer>) -> bool {
    view.objects.len()
        + view.stack.len()
        + view.known_library_positions.len()
        + view.known_searched_hand.len()
        <= MAX_ENTITIES
        && (decision.candidates.len() <= action::STOP || action::paged_creature_types(decision))
        && view.players.len() == ROW_PLAYERS
}

pub fn int(q: &Quantity) -> i32 {
    if let Some(n) = q.to_u32() {
        return i32::try_from(n).unwrap_or(i32::MAX);
    }
    if q.is_negative() {
        q.to_string().parse().unwrap_or(i32::MIN)
    } else {
        i32::MAX
    }
}
pub fn color(c: Color) -> usize {
    match c {
        Color::W => 0,
        Color::U => 1,
        Color::B => 2,
        Color::R => 3,
        Color::G => 4,
        Color::C => 5,
    }
}
fn card(c: &Catalog, id: &str) -> Result<i32, String> {
    if id.is_empty() {
        return Ok(0);
    }
    c.definitions
        .binary_search_by(|d| d.oracle_id.as_str().cmp(id))
        .map(|i| i as i32 + 1)
        .map_err(|_| format!("missing visible catalog identity {id}"))
}
/// A finite payment ceiling is justified only for a fully modeled AnnounceX
/// of a mana X; mana supply never bounds an X paid in another cost.
pub fn number_bound(c: &catalog::ObservationCatalog, o: &Observation) -> Option<Quantity> {
    if !o
        .decision
        .as_ref()
        .is_some_and(|d| matches!(d.reason, Reason::AnnounceX))
    {
        return None;
    }
    let v = &o.view;
    if c.has_visible_reducer(v)
        || v.objects.iter().any(|o| {
            o.zone == Zone::Stack
                && (c.reduces_cost(&o.oracle_id) || c.announces_non_mana_x(&o.oracle_id))
        })
    {
        return None;
    }
    let (pool, complete) = funding::intrinsic_supply(c, v);
    complete.then(|| {
        let mut total = Quantity::zero();
        for amount in pool.values() {
            total.add(amount);
        }
        total
    })
}
#[derive(Clone, PartialEq, Eq)]
pub struct Row {
    pub globals: [i32; 48],
    pub players: [[i32; PLAYER_WIDTH]; ROW_PLAYERS],
    pub ent_int: [[i32; 10]; MAX_ENTITIES],
    pub ent_num: [[i32; 24]; MAX_ENTITIES],
    pub ent_mask: [u8; MAX_ENTITIES],
    pub cand: [[i32; 6]; 128],
    pub ptr_mask: [u8; 131],
    pub num_mask: [u8; 64],
    pub head: u8,
    pub seat: u8,
    pub reward: [i32; ROW_PLAYERS],
    pub done: u8,
    pub info: [i32; 8],
}
impl Default for Row {
    fn default() -> Self {
        Self {
            globals: [0; 48],
            players: [[0; PLAYER_WIDTH]; ROW_PLAYERS],
            ent_int: [[-1; 10]; MAX_ENTITIES],
            ent_num: [[0; 24]; MAX_ENTITIES],
            ent_mask: [0; MAX_ENTITIES],
            cand: [[-1; 6]; 128],
            ptr_mask: [0; 131],
            num_mask: [0; 64],
            head: 0,
            seat: 0,
            reward: [0; ROW_PLAYERS],
            done: 0,
            info: [0; 8],
        }
    }
}
fn zone(z: Zone) -> i32 {
    match z {
        Zone::Battlefield => 0,
        Zone::Hand { .. } => 1,
        Zone::Graveyard { .. } => 2,
        Zone::Library { .. } => 3,
        Zone::Command { .. } => 4,
        Zone::Exile => 5,
        Zone::Stack => 6,
    }
}

/// One three-bit digit per choice, first choice least significant. Zero
/// pads the list; a digit of one denotes the first printed mode.
/// CR 113.10a: a granted ability's grantor (a static's), its kind (0 a
/// static's grant, 1 a resolved effect's), and its static ability or grant
/// step and change packed in fixed width. A borrowed one (kind 2) is its
/// last member and its position there. Kinds 3 and 4 hold borrowed grants
/// and use eight bits each for the outer and inner change.
fn granted(grant: &GrantedAbilityId) -> (Option<&ObjectHandle>, i32, i32) {
    let (kind, slot, change) = match grant {
        GrantedAbilityId::Borrowed {
            member, position, ..
        } => {
            let (table, index) = match position {
                BorrowedPosition::Given {
                    place,
                    change,
                    inner,
                } => {
                    let (tag, slot) = match place {
                        mtg_view::GivenPlace::Static(slot) => (3, *slot),
                        mtg_view::GivenPlace::Effect(slot) => (4, *slot),
                    };
                    let nested = inner.map_or(0, |n| n.saturating_add(1).min(255));
                    return (
                        Some(member),
                        tag,
                        packed(slot, change.min(&255) << 8 | nested),
                    );
                }
                BorrowedPosition::Gained { index } => (3, *index),
                BorrowedPosition::Exception { at } => {
                    use mtg_contracts::ClauseAt;
                    return match at {
                        ClauseAt::Static {
                            static_ability,
                            change,
                        } => (Some(member), 5, packed(*static_ability, *change)),
                        ClauseAt::Step { step, change } => {
                            (Some(member), 6, packed(*step, *change))
                        }
                        ClauseAt::Followup { block } => (Some(member), 7, packed(*block, 0)),
                    };
                }
                BorrowedPosition::Activated { index } => (0, *index),
                BorrowedPosition::Mana { index } => (1, *index),
                BorrowedPosition::Intrinsic { color: c } => (2, color(*c) as u32),
            };
            return (Some(member), 2, packed(table, index));
        }
        GrantedAbilityId::Static {
            static_ability,
            change,
            ..
        } => (0, *static_ability, *change),
        GrantedAbilityId::Effect { step, change, .. } => (1, *step, *change),
    };
    (grant.grantor(), kind, packed(slot, change))
}

fn packed(slot: u32, change: u32) -> i32 {
    i32::try_from(slot.min(0x7fff) << 16 | change.min(0xffff)).unwrap_or(i32::MAX)
}

fn packed_modes(indices: &[u8]) -> i32 {
    indices
        .iter()
        .rev()
        .fold(0, |packed, &index| (packed << 3) | (i32::from(index) + 1))
}

pub fn encode(
    c: &catalog::ObservationCatalog,
    o: &Observation,
    micro: usize,
    choices: &action::Choices,
    mask_unfundable: bool,
) -> Result<Row, String> {
    let v = &o.view;
    let d = o.decision.as_ref().ok_or("expected viewer decision")?;
    let relative = |p: PlayerId| v.seating().distance(v.viewer, p) as i32;
    if !fits_layout(v, d) {
        return Err("permitted view exceeds tensor capacity".into());
    }
    let funding = funding::funding(c, o, d);
    let mut r = Row {
        head: choices.numeric as u8,
        seat: v.viewer.0,
        ptr_mask: choices.pointer,
        num_mask: choices.number,
        ..Default::default()
    };
    let g = &mut r.globals;
    g[..12].copy_from_slice(&[
        v.turn.number.min(i32::MAX as u64) as i32,
        v.turn.step as i32,
        v.active.map_or(-1, relative),
        v.priority.map_or(-1, relative),
        v.stack.len() as i32,
        v.live_turn_order.len() as i32,
        match d.shape {
            Shape::Pick { .. } => 0,
            Shape::Order { .. } => 1,
            Shape::Distribute { .. } | Shape::CombatDistribute { .. } => 2,
            Shape::Number { .. } => 3,
            Shape::Pay { .. } => 4,
            Shape::Declare(_) => 5,
            Shape::Name { .. } => 6,
        },
        i32::from(d.reason.code()),
        micro as i32,
        choices.slot as i32,
        choices.picked as i32,
        choices.remaining,
    ]);
    if let Shape::Pay { cost, pool, .. } = &d.shape {
        for &c in &cost.colored {
            g[12 + color(c)] += 1;
        }
        g[18] = int(&cost.uncolored());
        for (c, q) in pool.available() {
            g[19 + color(c)] = int(&q);
        }
    } else if let Some(p) = v.players.iter().find(|p| p.player == v.viewer) {
        for (c, q) in p.mana_total() {
            g[19 + color(c)] = int(&q);
        }
    }
    g[26] = v.setup.as_ref().map_or(0, |s| match s.phase {
        VisibleSetupPhase::Declare => 1,
        VisibleSetupPhase::Bottom => 2,
        VisibleSetupPhase::OpeningActions => 3,
    });
    for p in &v.players {
        let row = &mut r.players[relative(p.player) as usize];
        row[..4].copy_from_slice(&[
            int(&p.life),
            p.hand_count as i32,
            p.library_count as i32,
            p.library_shuffles.min(i32::MAX as u64) as i32,
        ]);
        // CR 106.4a-b, 106.6: columns 4-9 hold the whole public pool and column
        // 19 the part of it that is restricted.
        for (c, q) in p.mana_total() {
            row[4 + color(c)] = int(&q);
        }
        let mut restricted = Quantity::zero();
        for mana in p.mana.iter().filter(|mana| mana.rule.is_some()) {
            restricted.add(&mana.amount);
        }
        row[19] = int(&restricted);
        row[20] = int(&p.temptations);
        row[10] = p.status as i32;
        for cmd in &v.commanders {
            let src = relative(cmd.history.owner) as usize;
            if let Some(q) = cmd.history.command_casts.get(&p.player) {
                row[11 + src] = row[11 + src].saturating_add(int(q));
            }
            if let Some(q) = cmd.history.combat_damage.get(&p.player) {
                row[15 + src] = row[15 + src].saturating_add(int(q));
            }
        }
    }
    let objects_sorted = v
        .objects
        .windows(2)
        .all(|pair| pair[0].handle < pair[1].handle);
    let objects_map: Option<HashMap<&str, i32>> = (!objects_sorted).then(|| {
        v.objects
            .iter()
            .enumerate()
            .map(|(i, o)| (o.handle.0.as_str(), i as i32))
            .collect()
    });
    let object_index = |handle: &ObjectHandle| -> Option<usize> {
        if let Some(map) = &objects_map {
            map.get(handle.0.as_str()).map(|&i| i as usize)
        } else {
            v.objects.binary_search_by(|o| o.handle.cmp(handle)).ok()
        }
    };
    let object = |h: &ObjectHandle| object_index(h).map_or(-1, |i| i as i32);
    // CR 601.2a: the permission a play names, by its giver and which one.
    let giver = |under: &Option<Under<ObjectHandle>>| {
        (under.as_ref().and_then(|under| under.source.as_ref())).map_or(-1, object)
    };
    let nth = |under: &Option<Under<ObjectHandle>>| {
        under.as_ref().map_or(0, |under| i32::from(under.nth))
    };
    for (i, o) in v.objects.iter().enumerate() {
        r.ent_mask[i] = 1;
        let row = &mut r.ent_int[i];
        row[..6].copy_from_slice(&[
            card(c, &o.oracle_id)?,
            zone(o.zone),
            relative(o.owner),
            relative(o.controller),
            o.attached_to.as_ref().map_or(-1, object),
            // CR 607.2a: only a card a linked ability reads.
            v.links
                .iter()
                .find(|l| l.kind == mtg_view::VisibleLinkKind::LinkedExile && l.from == o.handle)
                .map(|l| &l.to)
                .map_or(-1, object),
        ]);
        let n = &mut r.ent_num[i];
        n[..6].copy_from_slice(&[
            o.tapped as i32,
            o.attack_ready as i32,
            o.entered_this_turn as i32,
            o.phased_out as i32,
            o.face_down as i32,
            o.token.is_some() as i32,
        ]);
        if let Some(ch) = &o.characteristics {
            n[6] = ch.power.as_ref().map_or(0, int);
            n[7] = ch.toughness.as_ref().map_or(0, int);
        }
        n[8] = int(&o.marked_damage);
        n[9] = int(&o.plus_one_counters);
        // CR 701.15, 701.37: bit zero marks monstrous, bits 1..4
        // are the goaders in the observer's relative seat order.
        // CR 701.54a: bit 5 marks the effective bearer.
        n[23] = i32::from(o.marks.has(MarkName::Monstrous))
            | (i32::from(o.marks.has(MarkName::RingBearer)) << 5);
        for player in o.marks.givers(MarkName::Goaded) {
            n[23] |= 1 << (1 + relative(player));
        }
        // CR 122.1: -1/-1 counters, then every other kind together.
        for counter in &o.counters {
            let column = if counter.kind == "-1/-1" { 20 } else { 21 };
            n[column] = n[column].saturating_add(int(&counter.count));
        }
        for k in &o.keywords {
            // Two words hold the names up to this one; the restrictions follow.
            if k.name <= mtg_contracts::KeywordAbility::Suspend {
                let bit = k.name as usize;
                n[11 + bit / 32] |= 1 << (bit % 32);
            }
        }
        for r in &o.restrictions {
            n[13] |= 1 << r.kind.bit();
        }
        n[10] = i32::try_from(o.granted_abilities.len()).unwrap_or(i32::MAX);
        n[15] = -1;
        n[18] = -1;
    }
    for a in &v.combat {
        let i = object(&a.attacker);
        if i >= 0 {
            r.ent_int[i as usize][7] = relative(a.defender);
        }
        for b in &a.blockers {
            let j = object(b);
            if j >= 0 {
                r.ent_int[j as usize][6] = i;
            }
        }
    }
    let base = v.objects.len();
    let stack_index = |handle: &str| -> i32 {
        v.stack
            .iter()
            .position(|s| s.handle.as_ref().is_some_and(|h| h.0 == handle))
            .map_or(-1, |i| (base + i) as i32)
    };
    for (j, s) in v.stack.iter().enumerate() {
        let i = base + j;
        r.ent_mask[i] = 1;
        let row = &mut r.ent_int[i];
        let source = s
            .spell
            .as_ref()
            .and_then(object_index)
            .map(|x| &v.objects[x]);
        let id = source
            .map(|o| o.oracle_id.as_str())
            .or_else(|| s.ability.as_ref().map(|a| a.oracle_id.as_str()))
            .or_else(|| s.triggered.as_ref().and_then(|t| t.oracle_id.as_deref()))
            .unwrap_or("");
        row[..4].copy_from_slice(&[
            card(c, id)?,
            6,
            source.map_or(-1, |o| relative(o.owner)),
            relative(s.controller),
        ]);
        let targets = s.targets.iter().map(|t| match t {
            VisibleStackTarget::Player { .. } => -1,
            VisibleStackTarget::Object { object: t } => t.current.as_ref().map_or(-1, object),
            VisibleStackTarget::Stack { current, .. } => {
                (current.as_ref()).map_or(-1, |h| stack_index(h.0.as_str()))
            }
        });
        for (field, value) in row[8..].iter_mut().zip(targets) {
            *field = value
        }
        let n = &mut r.ent_num[i];
        n[14] = s.x.as_ref().map_or(0, int);
        n[15] = -1;
        n[16] = s.cast_complete as i32;
        n[17] = s.copy as i32;
        n[18] = -1;
        // CR 702.34a: a flashback spell is exiled as it leaves the stack.
        n[19] = s.flashback as i32;
        n[22] = s.chosen_modes.as_deref().map_or(0, packed_modes);
    }
    for (j, k) in v.known_library_positions.iter().enumerate() {
        let i = base + v.stack.len() + j;
        r.ent_mask[i] = 1;
        let p = relative(k.library_owner);
        r.ent_int[i][..4].copy_from_slice(&[card(c, &k.oracle_id)?, 3, p, p]);
        r.ent_num[i][15] = -1;
        r.ent_num[i][18] = k.position as i32;
    }
    // CR 701.23e: each publicly known copy of a revealed card in a hand, by
    // identity only; it has no handle, position or incarnation.
    let base = base + v.stack.len() + v.known_library_positions.len();
    for (j, (owner, oracle_id)) in v.known_searched_hand.iter().enumerate() {
        let i = base + j;
        r.ent_mask[i] = 1;
        let p = relative(*owner);
        r.ent_int[i][..4].copy_from_slice(&[card(c, oracle_id)?, 1, p, p]);
        r.ent_num[i][15] = -1;
        r.ent_num[i][18] = -1;
    }
    let offset = choices.candidate_offset;
    for (i, k) in d
        .candidates
        .iter()
        .skip(offset)
        .take(action::STOP)
        .enumerate()
    {
        let (kind, entity, seat, a, b) = match k {
            Candidate::Object { object: h }
            | Candidate::Replacement {
                choice:
                    ReplacementOption::Effect {
                        source: Some(h), ..
                    },
            } => (0, object(h), -1, 0, 0),
            Candidate::Stack { stack: h } => (15, stack_index(h.0.as_str()), -1, 0, 0),
            Candidate::Player { player } => (1, -1, relative(*player), 0, 0),
            Candidate::Trigger { .. } => (2, -1, -1, 0, 0),
            Candidate::Replacement {
                choice: ReplacementOption::Damage { .. } | ReplacementOption::Effect { .. },
            } => (3, -1, -1, 0, 0),
            // CR 616.1: `a` marks the destruction replacement offers.
            Candidate::Replacement {
                choice: ReplacementOption::Destroy { .. },
            } => (3, -1, -1, 1, 0),
            Candidate::Replacement {
                choice:
                    ReplacementOption::Move {
                        destination,
                        grants_play,
                        shuffles,
                        ..
                    },
            } => (
                19,
                -1,
                -1,
                zone(*destination),
                i32::from(*grants_play) + 2 * i32::from(*shuffles),
            ),
            Candidate::CostTerm { order } => (
                18,
                -1,
                -1,
                order
                    .iter()
                    .fold(0i32, |packed, i| (packed << 3) | (i32::from(*i) + 1)),
                order.len() as i32,
            ),
            Candidate::Color { color: c } => (4, -1, -1, color(*c) as i32, 0),
            // CR 608.2d: one named value; `b` is its kind.
            Candidate::CreatureType { kind } => (
                17,
                -1,
                -1,
                mtg_contracts::kir::CreatureType::from_name(kind)
                    .map_or(-1, |k| i32::from(k.index())),
                0,
            ),
            Candidate::LandType { kind } => (
                17,
                -1,
                -1,
                mtg_contracts::kir::LandType::all()
                    .position(|t| t == *kind)
                    .map_or(-1, |t| t as i32),
                4,
            ),
            Candidate::Parity { odd } => (17, -1, -1, i32::from(*odd), 5),
            Candidate::CardType { kind } => (
                17,
                -1,
                -1,
                mtg_contracts::kir::CardTypeName::ALL
                    .iter()
                    .find(|t| t.name() == kind)
                    .map_or(-1, |t| i32::from(t.index())),
                1,
            ),
            // CR 122.5: named counters have no finite catalog. Encode the
            // ordinal within this public holder's offered kinds.
            Candidate::CounterKind { .. } => (17, -1, -1, (offset + i) as i32, 3),
            Candidate::Instruction { index } => (17, -1, -1, i32::from(*index), 2),
            Candidate::ManaBundle { symbols } => {
                let mut counts = [0i32; 6];
                for symbol in symbols {
                    counts[color(*symbol)] += 1;
                }
                let packed = counts
                    .iter()
                    .enumerate()
                    .map(|(index, count)| count << (3 * index))
                    .sum();
                (16, -1, -1, packed, 0)
            }
            Candidate::ManaAbility { ability } => match ability {
                ManaAbilityIdentity::Printed { index } => (5, -1, -1, 1, *index as i32),
                // CR 113.10a: the grantor's entity row, and its static
                // ability and change packed in fixed width.
                ManaAbilityIdentity::Granted { grant } => {
                    let (grantor, kind, packed) = granted(grant);
                    (5, grantor.map_or(-1, object), -1, 2 + kind, packed)
                }
                ManaAbilityIdentity::Intrinsic { color: c } => (5, -1, -1, 0, color(*c) as i32),
            },
            Candidate::CastOption { mana, .. } => {
                let (generic, colored) = (mana.as_ref()).map_or((0, 0), |mana| {
                    (int(&mana.uncolored()), mana.colored.len() as i32)
                });
                (6, -1, -1, generic, colored)
            }
            // Colored pips as base-8 counts by color; generic and life packed.
            Candidate::CostOutcome { cost, life } => (
                7,
                -1,
                -1,
                cost.colored
                    .iter()
                    .map(|c| 8_i32.pow(color(*c) as u32))
                    .sum(),
                int(&cost.uncolored()) + 16 * int(life),
            ),
            Candidate::Flag { flag } => (8, -1, -1, *flag as i32, 0),
            Candidate::Modes { chosen_modes, .. } => (14, -1, -1, packed_modes(chosen_modes), 0),
            Candidate::Action { action } => match action {
                Action::Pass => (9, -1, -1, 0, 0),
                Action::PlayLand { object: h, under } => {
                    (10, object(h), giver(under), 0, nth(under))
                }
                Action::Cast { card: h } => (11, object(h), -1, 0, 0),
                Action::PlayLandBackFace { object: h, under } => {
                    (10, object(h), giver(under), 1, nth(under))
                }
                Action::CastBackFace { card: h } => (11, object(h), -1, 1, 0),
                Action::CastFused { card: h } => (11, object(h), -1, 5, 0),
                Action::CastGranted {
                    card: h,
                    face,
                    under,
                } => (
                    11,
                    object(h),
                    giver(under),
                    3 + i32::from(!face.is_front()),
                    nth(under),
                ),
                Action::CastFaceDown { card: h, under } => {
                    (11, object(h), giver(under), 2, nth(under))
                }
                Action::TurnFaceUp { object: h, route } => (
                    16,
                    object(h),
                    -1,
                    match route {
                        FaceUpRoute::Morph => 0,
                        FaceUpRoute::ManaCost => 2,
                    },
                    0,
                ),
                Action::ExileFromHand { card: h } => (16, object(h), -1, 1, 0),
                Action::UnlockDoor { permanent: h, half } => {
                    (16, object(h), -1, 4 + *half as i32, 0)
                }
                Action::ActivateMana { object: h } => (12, object(h), -1, 0, 0),
                Action::ActivateAbility {
                    object: h,
                    ability: ActivatedAbilityIdentity::Printed { index },
                } => (13, object(h), -1, *index as i32, 0),
                Action::ActivateAbility {
                    ability: ActivatedAbilityIdentity::Exception { .. },
                    ..
                } => return Err("stack identity in activation offer".into()),
                // CR 707.9a: a gained ability, by its index into the holder's
                // gained abilities, apart from the printed ones.
                Action::ActivateAbility {
                    object: h,
                    ability: ActivatedAbilityIdentity::Gained { index },
                } => (13, object(h), -1, -1, -2 - *index as i32),
                // CR 113.10a: the grantor's entity row beside the holder's,
                // as a granted cast's source; its static ability and
                // change packed as for a granted mana ability.
                Action::ActivateAbility {
                    object: h,
                    ability: ActivatedAbilityIdentity::Granted { grant },
                } => {
                    let (grantor, kind, packed) = granted(grant);
                    (13, object(h), grantor.map_or(-1, object), -1 - kind, packed)
                }
            },
        };
        let funding = funding[offset + i];
        r.cand[i] = [kind, entity, seat, a, b, i32::from(funding)];
        if mask_unfundable && funding == 0 {
            r.ptr_mask[i] = 0;
        }
    }
    if mask_unfundable && !choices.numeric && !r.ptr_mask.contains(&1) {
        r.ptr_mask = choices.pointer;
    }
    Ok(r)
}
