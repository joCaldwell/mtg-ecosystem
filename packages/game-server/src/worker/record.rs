//! Canonical worker record formatting and staged per-seat view publication.

use std::io::Write;

#[cfg(debug_assertions)]
use super::WorkerRecord;
use super::{
    Action, AdvanceStop, CoreOperation, DECISION_CLOCK_NS, HostState, TableEvents, VERSION,
    WorkerPhase, observe_committed,
};
use crate::protocol::{Publication, RulesResult, SubmissionResult};
use crate::recent::Recent;
use crate::store::{
    ExecutionUpdate, MAX_VIEW_BYTES, PreparedCommandCommit, execution_status_json,
    initial_execution_status_json,
};
use crate::views::{Encoded, Staged};
use mtg_contracts::canonical;
use mtg_core::{Game, PlayerId, Seats};

pub(super) fn write_canonical_host_state(
    host: &HostState,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    #[cfg(debug_assertions)]
    let start = out.len();
    out.extend_from_slice(br#"{"decisions":"#);
    serde_json::to_writer(&mut *out, &host.decisions).map_err(|e| e.to_string())?;
    if host.go_on != 0 {
        write!(out, r#","go_on":{}"#, host.go_on).map_err(|e| e.to_string())?;
    }
    if !host.handed.is_empty() {
        out.extend_from_slice(br#","handed":"#);
        mtg_contracts::canonical_into(&host.handed, out)?;
    }
    if let Some(stop) = &host.limit_stop {
        out.extend_from_slice(br#","limit_stop":"#);
        mtg_contracts::canonical_into(stop, out)?;
    }
    out.extend_from_slice(br#","outstanding":"#);
    if host.outstanding.is_empty() {
        out.extend_from_slice(b"[]");
    } else {
        out.extend_from_slice(canonical(&host.outstanding)?.as_bytes());
    }
    out.extend_from_slice(br#","phase":"#);
    match &host.phase {
        WorkerPhase::Running => out.extend_from_slice(br#"{"phase":"running"}"#),
        WorkerPhase::Waiting => out.extend_from_slice(br#"{"phase":"waiting"}"#),
        WorkerPhase::Paused { .. } | WorkerPhase::Finished { .. } => {
            out.extend_from_slice(canonical(&host.phase)?.as_bytes());
        }
    }
    out.extend_from_slice(br#","ready":"#);
    serde_json::to_writer(&mut *out, &host.ready).map_err(|e| e.to_string())?;
    out.extend_from_slice(br#","remaining_ns":"#);
    serde_json::to_writer(&mut *out, &host.remaining_ns).map_err(|e| e.to_string())?;
    if let Some(fault) = &host.rule_fault {
        out.extend_from_slice(br#","rule_fault":"#);
        mtg_contracts::canonical_into(fault, out)?;
    }
    out.extend_from_slice(br#","viewer_cursors":"#);
    serde_json::to_writer(&mut *out, &host.viewer_cursors).map_err(|e| e.to_string())?;
    out.push(b'}');
    #[cfg(debug_assertions)]
    debug_assert_eq!(&out[start..], canonical(host)?.as_bytes());
    Ok(())
}

fn write_canonical_action(action: &Action, out: &mut Vec<u8>) -> Result<(), String> {
    #[cfg(debug_assertions)]
    let start = out.len();
    if let Action::Core {
        operation:
            CoreOperation::Advance {
                budget,
                expected_return,
                processed,
            },
        command: None,
    } = action
    {
        write!(
            out,
            r#"{{"action":"core","command":null,"operation":{{"budget":{budget},"expected_return":"#
        )
        .map_err(|e| e.to_string())?;
        match expected_return {
            AdvanceStop::Suspended => out.extend_from_slice(br#"{"stop":"suspended"}"#),
            AdvanceStop::Awaiting {
                player,
                decision_id,
            } => {
                write!(
                    out,
                    r#"{{"decision_id":{decision_id},"player":{},"stop":"awaiting"}}"#,
                    player.0
                )
                .map_err(|e| e.to_string())?;
            }
            _ => out.extend_from_slice(canonical(expected_return)?.as_bytes()),
        }
        out.extend_from_slice(br#","operation":"advance","processed":"#);
        if processed.is_empty() {
            out.extend_from_slice(b"[]");
        } else {
            mtg_contracts::canonical_into(processed, out)?;
        }
        out.extend_from_slice(b"}}");
    } else {
        mtg_contracts::canonical_into(action, out)?;
    }
    #[cfg(debug_assertions)]
    debug_assert_eq!(&out[start..], canonical(action)?.as_bytes());
    Ok(())
}

pub(super) fn format_worker_record(
    elapsed_ns: u64,
    before_host_sha256: &str,
    action: &Action,
    after_host_json: &[u8],
    execution_updates: &[ExecutionUpdate],
    #[cfg(debug_assertions)] after_host: &HostState,
) -> Result<String, String> {
    let mut out = Vec::with_capacity(after_host_json.len() + 768);
    out.extend_from_slice(br#"{"action":"#);
    #[cfg(debug_assertions)]
    let action_start = out.len();
    write_canonical_action(action, &mut out)?;
    #[cfg(debug_assertions)]
    debug_assert_eq!(&out[action_start..], canonical(action)?.as_bytes());
    out.extend_from_slice(br#","after_host":"#);
    out.extend_from_slice(after_host_json);
    write!(
        out,
        r#","before_host_sha256":"{before_host_sha256}","elapsed_ns":{elapsed_ns},"execution_updates":["#
    )
    .map_err(|e| e.to_string())?;
    for (idx, update) in execution_updates.iter().enumerate() {
        if idx != 0 {
            out.push(b',');
        }
        out.extend_from_slice(br#"{"command_id":"#);
        serde_json::to_writer(&mut out, &update.command_id).map_err(|e| e.to_string())?;
        write!(
            out,
            r#","seat":{},"status":{}}}"#,
            update.seat,
            execution_status_json(&update.status)
        )
        .map_err(|e| e.to_string())?;
    }
    write!(out, r#"],"worker_record_version":{VERSION}}}"#).map_err(|e| e.to_string())?;
    let text = String::from_utf8(out).map_err(|e| e.to_string())?;
    #[cfg(debug_assertions)]
    {
        let expected = canonical(&WorkerRecord {
            worker_record_version: VERSION,
            elapsed_ns,
            before_host_sha256: before_host_sha256.to_owned(),
            action: action.clone(),
            after_host: after_host.clone(),
            execution_updates: execution_updates.to_vec(),
        })?;
        debug_assert_eq!(text, expected);
    }
    Ok(text)
}

pub(super) fn prepare_command_commit(
    seat: u8,
    request_id: String,
    request_json: String,
    result: &SubmissionResult,
) -> Result<PreparedCommandCommit, String> {
    let result_json = match result {
        SubmissionResult::Accepted { command_id } => {
            format!(r#"{{"command_id":"{command_id}","status":"accepted"}}"#)
        }
        SubmissionResult::Rejected { .. } => canonical(result)?,
    };
    #[cfg(debug_assertions)]
    debug_assert_eq!(result_json, canonical(result)?);
    let initial_status_json = initial_execution_status_json(result);
    let accepted = matches!(result, SubmissionResult::Accepted { .. });
    Ok(PreparedCommandCommit {
        seat,
        command_id: request_id,
        request_json,
        result_json,
        initial_status_json,
        accepted,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn publications(
    game: &Game,
    previous: &Recent,
    before: &HostState,
    after: &mut HostState,
    coherent: bool,
    terminal: Option<RulesResult>,
    mut events: Option<TableEvents>,
    lazy_seats: Seats<bool>,
) -> Result<Staged, String> {
    let mut output = Staged::new(game.seating());
    if coherent {
        after.ready.fill(false);
        let mut buf = Vec::with_capacity(16 * 1024);
        let forecasts = game.combat_forecasts();
        for PlayerId(seat) in game.seating().all() {
            let committed = observe_committed(game, seat, &forecasts, previous.looks())?;
            let index = usize::from(seat);
            after.ready[index] = committed.decision.is_some();
            let decision = committed.decision.as_ref().map(|d| d.id.0.clone());
            if decision.is_some() && decision != after.decisions[index] {
                after.remaining_ns[index] = DECISION_CLOCK_NS;
            }
            after.decisions[index] = decision;
            // Exact equality with this seat's previously published observation
            // proves identical canonical bytes and safe-integer check. What the
            // table saw happen meanwhile is still told.
            let told = (events.as_ref()).is_some_and(|events| !events[index].is_empty());
            if !told && previous.view(index) == Some(&committed) {
                if committed.decision.is_some() {
                    output.ready_observations[index] = Some(committed);
                }
                continue;
            }
            // Serialised once: the `view_replaced` wrapper and its inner
            // canonical observation bytes share one buffer, checking bounds and
            // JS-safe integers, and feeding eager delta encoding and lazy
            // `latest` storage.
            buf.clear();
            buf.extend_from_slice(crate::views::VIEW_REPLACED_PREFIX);
            let canon_start = buf.len();
            let safe = committed.write_canonical_checked(&mut buf)?;
            let canon_end = buf.len();
            buf.push(b'}');
            let canonical_bytes = &buf[canon_start..canon_end];
            if buf.len() > MAX_VIEW_BYTES {
                return Err("publication resource bound".into());
            }
            #[cfg(debug_assertions)]
            debug_assert_eq!(
                safe,
                mtg_core::json_integers_js_safe(canonical_bytes),
                "cached safe-integer flag differs from full JSON scan"
            );
            if !safe {
                return Err(
                    "core integer exceeds JavaScript safe range; resource pause required".into(),
                );
            }
            output.rows[index].push(Encoded::from_committed(
                previous.view(index),
                &committed,
                &buf,
                canonical_bytes,
                events.as_mut().map(|e| std::mem::take(&mut e[index])),
                lazy_seats[index],
            )?);
            output.views[index] = Some(committed.clone());
            if committed.decision.is_some() {
                output.ready_observations[index] = Some(committed);
            }
        }
    }
    if let Some(result) = terminal {
        if !matches!(before.phase, WorkerPhase::Finished { .. }) {
            let outcome = Encoded::of(&Publication::Outcome { result })?;
            for row in &mut output.rows {
                row.push(outcome.clone());
            }
        }
    } else {
        let status = after.phase.execution_status();
        let moved = (matches!(after.phase, WorkerPhase::Paused { .. })
            || matches!(before.phase, WorkerPhase::Paused { .. }))
            && before.phase.execution_status() != status;
        for (seat, row) in output.rows.iter_mut().enumerate() {
            let stop = after.stop(seat);
            // A change of player ends the seat's revision: what was sent for
            // it before, a concession too, is stale.
            let handed = before.handed(seat as u8) != after.handed(seat as u8);
            if moved || handed || before.stop(seat) != stop {
                let status = status.clone();
                row.push(Encoded::of(&Publication::Lifecycle { status, stop })?);
            }
        }
    }
    for (index, row) in output.rows.iter().enumerate() {
        after.viewer_cursors[index] = after.viewer_cursors[index]
            .checked_add(row.len() as u64)
            .ok_or("private cursor exhausted")?;
    }
    Ok(output)
}

pub(super) fn finish_advance(
    host: &mut HostState,
    stop: &AdvanceStop,
) -> (bool, Option<RulesResult>) {
    host.limit_stop = None;
    match stop {
        AdvanceStop::Suspended => {
            host.phase = WorkerPhase::Running;
            host.ready.fill(false);
            (false, None)
        }
        AdvanceStop::Awaiting { .. } => {
            host.phase = WorkerPhase::Waiting;
            (true, None)
        }
        AdvanceStop::Win { player } => {
            host.phase = WorkerPhase::Finished {
                result: RulesResult::Win { player: *player },
            };
            host.ready.fill(false);
            (true, Some(RulesResult::Win { player: *player }))
        }
        AdvanceStop::Draw => {
            host.phase = WorkerPhase::Finished {
                result: RulesResult::Draw,
            };
            host.ready.fill(false);
            (true, Some(RulesResult::Draw))
        }
    }
}
