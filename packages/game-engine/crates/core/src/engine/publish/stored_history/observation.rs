//! Per-seat public observation cache, committed observations, and same-turn `ViewChanges` diffs.

use std::{collections::BTreeMap, io::Write, sync::Arc};

use mtg_view::{
    CombatForecast, Decision, DecisionContext, ObjectHandle, Observation, PlayerCount, PlayerId,
    TurnStep, Viewer,
};

use super::{
    canonical::{write_canonical_field, write_opt_player, write_player_slice, write_turn},
    rows::{StoredObject, json_integers_js_safe},
    view::{StoredPermittedView, StoredViewBody, StoredViewData},
};
use crate::engine::publish::StoredObjectHandle;

/// Per-seat reusable `Observation` buffer that incrementally syncs from each
/// viewer's Arc-shared `StoredPermittedView`, avoiding full `VisibleObject`
/// clones on every decision in headless simulation.
#[derive(Default)]
pub struct PublicViewCache {
    seats: [Option<CachedSeatObservation>; PlayerCount::MAX],
}

struct CachedSeatObservation {
    stored: StoredPermittedView,
    observation: Observation,
}

impl PublicViewCache {
    pub(in crate::engine) fn update_seat(
        &mut self,
        viewer: PlayerId,
        stored: &StoredPermittedView,
        decision: Option<Decision<Viewer>>,
        decision_context: Option<DecisionContext>,
        observation_version: u32,
    ) -> &Observation {
        let slot = &mut self.seats[viewer.0 as usize];
        if slot.as_ref().is_some_and(|c| c.stored.viewer == viewer) {
            let cached = slot.as_mut().expect("checked above");
            stored.sync_public_view(&cached.stored, &mut cached.observation.view);
            cached.stored = stored.clone();
            cached.observation.combat_forecast.clear();
            cached.observation.decision = decision;
            cached.observation.decision_context = decision_context;
            cached.observation.observation_version = observation_version;
            return &cached.observation;
        }
        let inserted = slot.insert(CachedSeatObservation {
            stored: stored.clone(),
            observation: Observation {
                card_looks: Default::default(),
                combat_forecast: vec![],
                observation_version,
                decision_context,
                view: stored.to_public(),
                decision,
            },
        });
        &inserted.observation
    }
}

/// A viewer's committed observation backed by the engine's Arc-shared
/// `StoredPermittedView` and its cached per-row canonical JSON bytes.
/// Enables canonical serialization and same-turn view diffs without
/// materializing intermediate `serde_json::Value` trees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommittedObservation {
    pub(in crate::engine) view: StoredPermittedView,
    /// `Observation::card_looks`, which only the host sets and writes out.
    pub card_looks: Arc<BTreeMap<ObjectHandle, String>>,
    pub combat_forecast: Vec<CombatForecast>,
    pub decision: Option<Decision<Viewer>>,
    pub decision_context: Option<DecisionContext>,
    pub observation_version: u32,
}

impl CommittedObservation {
    pub fn from_observation(observation: Observation) -> Self {
        Self {
            view: StoredPermittedView::from(observation.view),
            card_looks: Arc::new(observation.card_looks),
            combat_forecast: observation.combat_forecast,
            decision: observation.decision,
            decision_context: observation.decision_context,
            observation_version: observation.observation_version,
        }
    }

    pub fn viewer(&self) -> PlayerId {
        self.view.viewer
    }

    pub fn turn_number(&self) -> u64 {
        self.view.turn.number
    }

    pub fn turn_owner(&self) -> PlayerId {
        self.view.turn_owner
    }

    pub fn turn_step(&self) -> TurnStep {
        self.view.turn.step
    }

    pub fn stack_is_empty(&self) -> bool {
        self.view.stack.len == 0
    }

    /// What a policy or the autopilot reads: no looks, so none can depend on one.
    pub fn to_observation(&self) -> Observation {
        Observation {
            card_looks: Default::default(),
            combat_forecast: self.combat_forecast.clone(),
            observation_version: self.observation_version,
            decision_context: self.decision_context.clone(),
            view: self.view.to_public(),
            decision: self.decision.clone(),
        }
    }

    /// Streams exact canonical lexical-key JSON for `Observation`.
    pub fn write_canonical<W: Write>(&self, writer: &mut W) -> Result<(), String> {
        writer.write_all(b"{").map_err(|e| e.to_string())?;
        if !self.card_looks.is_empty() {
            writer
                .write_all(br#""card_looks":"#)
                .map_err(|e| e.to_string())?;
            write_canonical_field(writer, &*self.card_looks)?;
            writer.write_all(b",").map_err(|e| e.to_string())?;
        }
        if !self.combat_forecast.is_empty() {
            writer
                .write_all(br#""combat_forecast":"#)
                .map_err(|e| e.to_string())?;
            write_canonical_field(writer, &self.combat_forecast)?;
            writer.write_all(b",").map_err(|e| e.to_string())?;
        }
        writer
            .write_all(br#""decision":"#)
            .map_err(|e| e.to_string())?;
        match &self.decision {
            Some(decision) => write_canonical_field(writer, decision)?,
            None => writer.write_all(b"null").map_err(|e| e.to_string())?,
        }
        if let Some(context) = &self.decision_context {
            writer
                .write_all(br#","decision_context":"#)
                .map_err(|e| e.to_string())?;
            write_canonical_field(writer, context)?;
        }
        write!(
            writer,
            r#","observation_version":{},"view":"#,
            self.observation_version
        )
        .map_err(|e| e.to_string())?;
        self.view.write_canonical(writer)?;
        writer.write_all(b"}").map_err(|e| e.to_string())
    }

    /// Streams exact canonical lexical-key JSON into `buf` and returns whether
    /// every integer in the output is within JavaScript's safe-integer range,
    /// reusing per-row and metadata cached safety flags.
    pub fn write_canonical_checked(&self, buf: &mut Vec<u8>) -> Result<bool, String> {
        let mut all_safe = true;
        buf.push(b'{');
        if !self.card_looks.is_empty() {
            buf.extend_from_slice(br#""card_looks":"#);
            write_canonical_field(buf, &*self.card_looks)?;
            buf.push(b',');
        }
        if !self.combat_forecast.is_empty() {
            buf.extend_from_slice(br#""combat_forecast":"#);
            let start = buf.len();
            write_canonical_field(buf, &self.combat_forecast)?;
            all_safe &= json_integers_js_safe(&buf[start..]);
            buf.push(b',');
        }
        buf.extend_from_slice(br#""decision":"#);
        match &self.decision {
            Some(decision) => {
                let start = buf.len();
                write_canonical_field(buf, decision)?;
                all_safe &= json_integers_js_safe(&buf[start..]);
            }
            None => buf.extend_from_slice(b"null"),
        }
        if let Some(context) = &self.decision_context {
            buf.extend_from_slice(br#","decision_context":"#);
            let start = buf.len();
            write_canonical_field(buf, context)?;
            all_safe &= json_integers_js_safe(&buf[start..]);
        }
        write!(
            buf,
            r#","observation_version":{},"view":"#,
            self.observation_version
        )
        .map_err(|e| e.to_string())?;
        all_safe &= self.view.write_canonical_checked(buf)?;
        buf.push(b'}');
        Ok(all_safe)
    }

    /// Streams the `ViewChanges` JSON object from `previous` to `self` when
    /// both observations belong to the same turn. Returns `Ok(false)` when a
    /// full view should be sent (turn changed).
    pub fn write_view_changes<W: Write>(
        &self,
        previous: &Self,
        writer: &mut W,
    ) -> Result<bool, String> {
        if previous.view.turn.number != self.view.turn.number {
            return Ok(false);
        }
        writer.write_all(b"{").map_err(|e| e.to_string())?;
        let mut wrote_section = false;

        self.write_observation_top_changes(previous, writer, &mut wrote_section)?;

        let p = previous.view.data.as_ref();
        let n = self.view.data.as_ref();
        let same_body = Arc::ptr_eq(&p.body, &n.body);
        let obj_diff = diff_keyed_objects(same_body, &p.body.objects, &n.body.objects);

        write_view_field_changes(p, n, same_body, &obj_diff, writer, &mut wrote_section)?;
        write_object_changes(&obj_diff, &n.body.objects, writer, &mut wrote_section)?;

        writer.write_all(b"}").map_err(|e| e.to_string())?;
        Ok(true)
    }

    // 1. Top-level Observation `set` and `remove` (excluding `view`).
    fn write_observation_top_changes<W: Write>(
        &self,
        previous: &Self,
        writer: &mut W,
        wrote_section: &mut bool,
    ) -> Result<(), String> {
        let looks_changed = previous.card_looks != self.card_looks;
        let looks_removed = looks_changed && self.card_looks.is_empty();
        let looks_set = looks_changed && !looks_removed;
        let forecast_changed = previous.combat_forecast != self.combat_forecast;
        let forecast_removed = forecast_changed && self.combat_forecast.is_empty();
        let forecast_set = forecast_changed && !forecast_removed;
        let decision_changed = previous.decision != self.decision;
        let ctx_removed = previous.decision_context.is_some() && self.decision_context.is_none();
        let ctx_set =
            self.decision_context.is_some() && previous.decision_context != self.decision_context;
        let version_changed = previous.observation_version != self.observation_version;
        if looks_set || forecast_set || decision_changed || ctx_set || version_changed {
            sep(writer, wrote_section)?;
            writer.write_all(br#""set":{"#).map_err(|e| e.to_string())?;
            let mut first = true;
            if looks_set {
                first = false;
                writer
                    .write_all(br#""card_looks":"#)
                    .map_err(|e| e.to_string())?;
                write_canonical_field(writer, &*self.card_looks)?;
            }
            if forecast_set {
                if !first {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                first = false;
                writer
                    .write_all(br#""combat_forecast":"#)
                    .map_err(|e| e.to_string())?;
                write_canonical_field(writer, &self.combat_forecast)?;
            }
            if decision_changed {
                if !first {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                first = false;
                writer
                    .write_all(br#""decision":"#)
                    .map_err(|e| e.to_string())?;
                match &self.decision {
                    Some(d) => write_canonical_field(writer, d)?,
                    None => writer.write_all(b"null").map_err(|e| e.to_string())?,
                }
            }
            if ctx_set {
                if !first {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                first = false;
                writer
                    .write_all(br#""decision_context":"#)
                    .map_err(|e| e.to_string())?;
                write_canonical_field(writer, self.decision_context.as_ref().unwrap())?;
            }
            if version_changed {
                if !first {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                write!(
                    writer,
                    r#""observation_version":{}"#,
                    self.observation_version
                )
                .map_err(|e| e.to_string())?;
            }
            writer.write_all(b"}").map_err(|e| e.to_string())?;
        }
        let mut removed = vec![];
        for (gone, key) in [
            (looks_removed, "card_looks"),
            (forecast_removed, "combat_forecast"),
            (ctx_removed, "decision_context"),
        ] {
            if gone {
                removed.push(key);
            }
        }
        if !removed.is_empty() {
            sep(writer, wrote_section)?;
            writer
                .write_all(br#""remove":"#)
                .map_err(|e| e.to_string())?;
            write_canonical_field(writer, &removed)?;
        }
        Ok(())
    }
}

fn sep<W: Write>(w: &mut W, flag: &mut bool) -> Result<(), String> {
    if *flag {
        w.write_all(b",").map_err(|e| e.to_string())?;
    }
    *flag = true;
    Ok(())
}

struct ObjectDiff<'a> {
    keyed_objects: bool,
    changed_objs: Vec<&'a StoredObject>,
    removed_objs: Vec<&'a StoredObjectHandle>,
    reorder_objs: bool,
    objects_changed_unkeyed: bool,
}

// 2. Compare `objects` (keyed by unique handle).
fn diff_keyed_objects<'a>(
    same_body: bool,
    prev_objs: &'a Arc<super::rows::SharedRows<StoredObject>>,
    next_objs: &'a Arc<super::rows::SharedRows<StoredObject>>,
) -> ObjectDiff<'a> {
    let mut keyed_objects = true;
    let mut changed_objs: Vec<&StoredObject> = Vec::new();
    let mut removed_objs: Vec<&StoredObjectHandle> = Vec::new();
    let mut reorder_objs = false;
    let mut objects_changed_unkeyed = false;
    if !same_body && !Arc::ptr_eq(prev_objs, next_objs) {
        let old_map: BTreeMap<&StoredObjectHandle, &StoredObject> =
            prev_objs.iter().map(|o| (&o.handle, o)).collect();
        let new_map: BTreeMap<&StoredObjectHandle, &StoredObject> =
            next_objs.iter().map(|o| (&o.handle, o)).collect();
        if old_map.len() != prev_objs.len() || new_map.len() != next_objs.len() {
            keyed_objects = false;
            objects_changed_unkeyed = prev_objs != next_objs;
        } else {
            for row in next_objs.iter() {
                if old_map.get(&row.handle).is_none_or(|old| *old != row) {
                    changed_objs.push(row);
                }
            }
            for row in prev_objs.iter() {
                if !new_map.contains_key(&row.handle) {
                    removed_objs.push(&row.handle);
                }
            }
            let applied = prev_objs
                .iter()
                .filter(|o| new_map.contains_key(&o.handle))
                .chain(
                    next_objs
                        .iter()
                        .filter(|o| !old_map.contains_key(&o.handle)),
                )
                .map(|o| &o.handle);
            reorder_objs = !applied.eq(next_objs.iter().map(|o| &o.handle));
        }
    }
    ObjectDiff {
        keyed_objects,
        changed_objs,
        removed_objs,
        reorder_objs,
        objects_changed_unkeyed,
    }
}

fn start_vs<W: Write>(
    w: &mut W,
    wrote_sec: &mut bool,
    started: &mut bool,
    key: &str,
) -> Result<(), String> {
    if !*started {
        if *wrote_sec {
            w.write_all(b",").map_err(|e| e.to_string())?;
        }
        *wrote_sec = true;
        w.write_all(br#""view_set":{"#).map_err(|e| e.to_string())?;
        *started = true;
    } else {
        w.write_all(b",").map_err(|e| e.to_string())?;
    }
    write!(w, r#""{key}":"#).map_err(|e| e.to_string())
}

// 3. `view_set` and `view_remove` over all StoredViewData/StoredViewBody fields in lexical order.
fn write_view_field_changes<W: Write>(
    p: &StoredViewData,
    n: &StoredViewData,
    same_body: bool,
    obj_diff: &ObjectDiff<'_>,
    writer: &mut W,
    wrote_section: &mut bool,
) -> Result<(), String> {
    let StoredViewData {
        choosing: n_choosing,
        turn: n_turn,
        priority: n_priority,
        passed: n_passed,
        body: n_body,
        metadata_len: _,
        standalone_charge: _,
    } = n;
    let StoredViewBody {
        active: n_active,
        combat: n_combat,
        links: n_links,
        commanders: n_commanders,
        effects: n_effects,
        emblems: n_emblems,
        known_library_positions: n_known_lib,
        known_searched_hand: n_known_hand,
        live_turn_order: n_live_order,
        objects: next_objs,
        players: n_players,
        random_outcomes: n_random,
        revealed_face_down: n_rev_fd,
        setup: n_setup,
        stack: n_stack,
        turn_owner: n_turn_owner,
        viewer: n_viewer,
        votes: n_votes,
    } = n_body.as_ref();
    let pb = p.body.as_ref();

    let mut view_remove: Vec<&'static str> = Vec::new();
    let mut view_set_started = false;

    if !same_body && pb.active != *n_active {
        start_vs(writer, wrote_section, &mut view_set_started, "active")?;
        write_opt_player(writer, *n_active)?;
    }
    if p.choosing != *n_choosing {
        if let Some(v) = n_choosing {
            start_vs(writer, wrote_section, &mut view_set_started, "choosing")?;
            write_canonical_field(writer, v)?;
        } else {
            view_remove.push("choosing");
        }
    }
    if !same_body && pb.combat != *n_combat {
        start_vs(writer, wrote_section, &mut view_set_started, "combat")?;
        if n_combat.is_empty() {
            writer.write_all(b"[]").map_err(|e| e.to_string())?;
        } else {
            write_canonical_field(writer, n_combat)?;
        }
    }
    if !same_body && !Arc::ptr_eq(&pb.commanders, n_commanders) && pb.commanders != *n_commanders {
        start_vs(writer, wrote_section, &mut view_set_started, "commanders")?;
        let (bytes, _) = n_commanders.bytes_and_safe()?;
        writer.write_all(bytes).map_err(|e| e.to_string())?;
    }
    if !same_body && pb.effects != *n_effects {
        if !n_effects.is_empty() {
            start_vs(writer, wrote_section, &mut view_set_started, "effects")?;
            write_canonical_field(writer, n_effects)?;
        } else {
            view_remove.push("effects");
        }
    }
    if !same_body && pb.emblems != *n_emblems {
        if !n_emblems.is_empty() {
            start_vs(writer, wrote_section, &mut view_set_started, "emblems")?;
            write_canonical_field(writer, n_emblems)?;
        } else {
            view_remove.push("emblems");
        }
    }
    if !same_body && pb.known_library_positions != *n_known_lib {
        if !n_known_lib.is_empty() {
            start_vs(
                writer,
                wrote_section,
                &mut view_set_started,
                "known_library_positions",
            )?;
            write_canonical_field(writer, n_known_lib)?;
        } else {
            view_remove.push("known_library_positions");
        }
    }
    if !same_body && pb.known_searched_hand != *n_known_hand {
        if !n_known_hand.is_empty() {
            start_vs(
                writer,
                wrote_section,
                &mut view_set_started,
                "known_searched_hand",
            )?;
            write_canonical_field(writer, n_known_hand)?;
        } else {
            view_remove.push("known_searched_hand");
        }
    }
    if !same_body && pb.links != *n_links {
        if n_links.is_empty() {
            view_remove.push("links");
        } else {
            start_vs(writer, wrote_section, &mut view_set_started, "links")?;
            write_canonical_field(writer, n_links)?;
        }
    }
    if !same_body && pb.live_turn_order != *n_live_order {
        start_vs(
            writer,
            wrote_section,
            &mut view_set_started,
            "live_turn_order",
        )?;
        write_player_slice(writer, n_live_order)?;
    }
    if !obj_diff.keyed_objects && obj_diff.objects_changed_unkeyed {
        start_vs(writer, wrote_section, &mut view_set_started, "objects")?;
        writer.write_all(b"[").map_err(|e| e.to_string())?;
        let (bytes, _) = next_objs.bytes_and_safe()?;
        writer.write_all(bytes).map_err(|e| e.to_string())?;
        writer.write_all(b"]").map_err(|e| e.to_string())?;
    }
    if p.passed != *n_passed {
        if !n_passed.is_empty() {
            start_vs(writer, wrote_section, &mut view_set_started, "passed")?;
            write_player_slice(writer, n_passed)?;
        } else {
            view_remove.push("passed");
        }
    }
    if !same_body && !Arc::ptr_eq(&pb.players, n_players) && pb.players != *n_players {
        start_vs(writer, wrote_section, &mut view_set_started, "players")?;
        writer.write_all(b"[").map_err(|e| e.to_string())?;
        let (bytes, _) = n_players.bytes_and_safe()?;
        writer.write_all(bytes).map_err(|e| e.to_string())?;
        writer.write_all(b"]").map_err(|e| e.to_string())?;
    }
    if p.priority != *n_priority {
        start_vs(writer, wrote_section, &mut view_set_started, "priority")?;
        write_opt_player(writer, *n_priority)?;
    }
    if !same_body && pb.random_outcomes != *n_random {
        if !n_random.is_empty() {
            start_vs(
                writer,
                wrote_section,
                &mut view_set_started,
                "random_outcomes",
            )?;
            write_canonical_field(writer, n_random)?;
        } else {
            view_remove.push("random_outcomes");
        }
    }
    if !same_body && pb.revealed_face_down != *n_rev_fd {
        if !n_rev_fd.is_empty() {
            start_vs(
                writer,
                wrote_section,
                &mut view_set_started,
                "revealed_face_down",
            )?;
            write_canonical_field(writer, n_rev_fd)?;
        } else {
            view_remove.push("revealed_face_down");
        }
    }
    if !same_body && pb.setup != *n_setup {
        if let Some(v) = n_setup {
            start_vs(writer, wrote_section, &mut view_set_started, "setup")?;
            write_canonical_field(writer, v)?;
        } else {
            view_remove.push("setup");
        }
    }
    if !same_body && pb.stack != *n_stack {
        start_vs(writer, wrote_section, &mut view_set_started, "stack")?;
        writer.write_all(b"[").map_err(|e| e.to_string())?;
        n_stack.write_canonical(writer)?;
        writer.write_all(b"]").map_err(|e| e.to_string())?;
    }
    if p.turn != *n_turn {
        start_vs(writer, wrote_section, &mut view_set_started, "turn")?;
        write_turn(writer, n_turn)?;
    }
    if !same_body && pb.turn_owner != *n_turn_owner {
        start_vs(writer, wrote_section, &mut view_set_started, "turn_owner")?;
        write!(writer, "{}", n_turn_owner.0).map_err(|e| e.to_string())?;
    }
    if !same_body && pb.viewer != *n_viewer {
        start_vs(writer, wrote_section, &mut view_set_started, "viewer")?;
        write!(writer, "{}", n_viewer.0).map_err(|e| e.to_string())?;
    }
    if !same_body && pb.votes != *n_votes {
        if !n_votes.is_empty() {
            start_vs(writer, wrote_section, &mut view_set_started, "votes")?;
            write_canonical_field(writer, n_votes)?;
        } else {
            view_remove.push("votes");
        }
    }
    if view_set_started {
        writer.write_all(b"}").map_err(|e| e.to_string())?;
    }

    if !view_remove.is_empty() {
        sep(writer, wrote_section)?;
        writer
            .write_all(br#""view_remove":["#)
            .map_err(|e| e.to_string())?;
        for (i, key) in view_remove.iter().enumerate() {
            if i != 0 {
                writer.write_all(b",").map_err(|e| e.to_string())?;
            }
            write!(writer, r#""{key}""#).map_err(|e| e.to_string())?;
        }
        writer.write_all(b"]").map_err(|e| e.to_string())?;
    }
    Ok(())
}

// 4. `objects`, `removed_objects`, `object_order` (when keyed).
fn write_object_changes<W: Write>(
    obj_diff: &ObjectDiff<'_>,
    next_objs: &super::rows::SharedRows<StoredObject>,
    writer: &mut W,
    wrote_section: &mut bool,
) -> Result<(), String> {
    if obj_diff.keyed_objects {
        if !obj_diff.changed_objs.is_empty() {
            sep(writer, wrote_section)?;
            writer
                .write_all(br#""objects":["#)
                .map_err(|e| e.to_string())?;
            for (i, row) in obj_diff.changed_objs.iter().enumerate() {
                if i != 0 {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                writer.write_all(row.bytes()?).map_err(|e| e.to_string())?;
            }
            writer.write_all(b"]").map_err(|e| e.to_string())?;
        }
        if !obj_diff.removed_objs.is_empty() {
            sep(writer, wrote_section)?;
            writer
                .write_all(br#""removed_objects":["#)
                .map_err(|e| e.to_string())?;
            for (i, h) in obj_diff.removed_objs.iter().enumerate() {
                if i != 0 {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                mtg_contracts::compact_json_write(h, &mut *writer)?;
            }
            writer.write_all(b"]").map_err(|e| e.to_string())?;
        }
        if obj_diff.reorder_objs {
            sep(writer, wrote_section)?;
            writer
                .write_all(br#""object_order":["#)
                .map_err(|e| e.to_string())?;
            for (i, o) in next_objs.iter().enumerate() {
                if i != 0 {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                mtg_contracts::compact_json_write(&o.handle, &mut *writer)?;
            }
            writer.write_all(b"]").map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
