//! Direct canonical JSON streaming and metadata byte-length calculation for stored views.

use std::{io::Write, sync::Arc};

use mtg_contracts::canonical;
use mtg_view::{PlayerId, TurnStep, VisibleTurn};
use serde::Serialize;

use super::{
    charge::payload_charge,
    rows::{JS_MAX_SAFE_INTEGER, SharedCommanders, SharedRows, StoredStack, json_integers_js_safe},
    view::{StoredPermittedView, StoredViewBody, StoredViewData},
};

#[inline]
fn put(w: &mut dyn Write, len: &mut usize, bytes: &[u8]) -> Result<(), String> {
    w.write_all(bytes).map_err(|e| e.to_string())?;
    *len = len.saturating_add(bytes.len());
    Ok(())
}
#[inline]
fn put_u64(w: &mut dyn Write, len: &mut usize, mut n: u64) -> Result<(), String> {
    let mut buf = [0u8; 20];
    let mut i = 20usize;
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    put(w, len, &buf[i..])
}
#[inline]
fn put_opt_player(
    w: &mut dyn Write,
    len: &mut usize,
    player: Option<PlayerId>,
) -> Result<(), String> {
    match player {
        None => put(w, len, b"null"),
        Some(p) => put_u64(w, len, u64::from(p.0)),
    }
}
#[inline]
fn put_players(w: &mut dyn Write, len: &mut usize, list: &[PlayerId]) -> Result<(), String> {
    put(w, len, b"[")?;
    for (i, p) in list.iter().enumerate() {
        if i != 0 {
            put(w, len, b",")?;
        }
        put_u64(w, len, u64::from(p.0))?;
    }
    put(w, len, b"]")
}
#[inline]
fn put_canonical<T: Serialize>(
    w: &mut dyn Write,
    len: &mut usize,
    all_safe: &mut bool,
    value: &T,
) -> Result<(), String> {
    let encoded = canonical(value)?;
    *all_safe &= json_integers_js_safe(encoded.as_bytes());
    put(w, len, encoded.as_bytes())
}
#[inline]
fn put_json<T: Serialize>(
    w: &mut dyn Write,
    len: &mut usize,
    all_safe: &mut bool,
    value: &T,
) -> Result<(), String> {
    let encoded = mtg_contracts::compact_json_vec(value)?;
    *all_safe &= json_integers_js_safe(&encoded);
    put(w, len, &encoded)
}
#[inline]
fn phase_json(phase: mtg_view::Phase) -> &'static [u8] {
    match phase {
        mtg_view::Phase::Beginning => b"\"beginning\"",
        mtg_view::Phase::PrecombatMain => b"\"precombat_main\"",
        mtg_view::Phase::Combat => b"\"combat\"",
        mtg_view::Phase::PostcombatMain => b"\"postcombat_main\"",
        mtg_view::Phase::Ending => b"\"ending\"",
    }
}
#[inline]
fn step_json(step: TurnStep) -> &'static [u8] {
    match step {
        TurnStep::Untap => b"\"untap\"",
        TurnStep::Upkeep => b"\"upkeep\"",
        TurnStep::Draw => b"\"draw\"",
        TurnStep::PrecombatMain => b"\"precombat_main\"",
        TurnStep::BeginningCombat => b"\"beginning_combat\"",
        TurnStep::DeclareAttackers => b"\"declare_attackers\"",
        TurnStep::DeclareBlockers => b"\"declare_blockers\"",
        TurnStep::FirstStrikeDamage => b"\"first_strike_damage\"",
        TurnStep::CombatDamage => b"\"combat_damage\"",
        TurnStep::EndCombat => b"\"end_combat\"",
        TurnStep::PostcombatMain => b"\"postcombat_main\"",
        TurnStep::End => b"\"end\"",
        TurnStep::Cleanup => b"\"cleanup\"",
    }
}

#[inline]
fn u64_len(n: u64) -> usize {
    if n < 10 {
        1
    } else if n < 100 {
        2
    } else if n < 1_000 {
        3
    } else if n < 10_000 {
        4
    } else {
        (n.ilog10() as usize) + 1
    }
}
#[inline]
fn opt_player_len(player: Option<PlayerId>) -> usize {
    match player {
        None => 4, // "null"
        Some(p) => u64_len(u64::from(p.0)),
    }
}
#[inline]
fn players_len(list: &[PlayerId]) -> usize {
    let mut len = 2usize; // "[]"
    for (i, p) in list.iter().enumerate() {
        if i != 0 {
            len += 1;
        }
        len += u64_len(u64::from(p.0));
    }
    len
}
#[inline]
fn phase_len(phase: mtg_view::Phase) -> usize {
    match phase {
        mtg_view::Phase::Beginning => 11,      // "\"beginning\""
        mtg_view::Phase::PrecombatMain => 16,  // "\"precombat_main\""
        mtg_view::Phase::Combat => 8,          // "\"combat\""
        mtg_view::Phase::PostcombatMain => 17, // "\"postcombat_main\""
        mtg_view::Phase::Ending => 8,          // "\"ending\""
    }
}
#[inline]
fn step_len(step: TurnStep) -> usize {
    match step {
        TurnStep::Untap => 7,
        TurnStep::Upkeep => 8,
        TurnStep::Draw => 6,
        TurnStep::PrecombatMain => 16,
        TurnStep::BeginningCombat => 18,
        TurnStep::DeclareAttackers => 19,
        TurnStep::DeclareBlockers => 18,
        TurnStep::FirstStrikeDamage => 21,
        TurnStep::CombatDamage => 15,
        TurnStep::EndCombat => 12,
        TurnStep::PostcombatMain => 17,
        TurnStep::End => 5,
        TurnStep::Cleanup => 9,
    }
}

fn stream_turn_canonical(
    writer: &mut dyn Write,
    meta_len: &mut usize,
    all_safe: &mut bool,
    turn: &VisibleTurn,
) -> Result<(), String> {
    // VisibleTurn fields in exact lexical order: coming, day_night, extra, lands_played, number, round,
    // schedule, skips, step, without.
    let VisibleTurn {
        number,
        round,
        step,
        lands_played,
        schedule: mtg_view::PhaseSchedule { begun, to_come },
        extra,
        day_night,
        coming,
        skips,
        without,
    } = turn;
    put(writer, meta_len, b",\"turn\":{")?;
    if !coming.is_empty() {
        put(writer, meta_len, b"\"coming\":")?;
        put_canonical(writer, meta_len, all_safe, coming)?;
        put(writer, meta_len, b",")?;
    }
    if let Some(now) = day_night {
        put(writer, meta_len, day_night_field(*now))?;
    }
    if *extra {
        put(writer, meta_len, b"\"extra\":true,")?;
    }
    put(writer, meta_len, b"\"lands_played\":")?;
    put_u64(writer, meta_len, u64::from(*lands_played))?;
    put(writer, meta_len, b",\"number\":")?;
    put_u64(writer, meta_len, *number)?;
    put(writer, meta_len, b",\"round\":")?;
    put_u64(writer, meta_len, *round)?;
    put(writer, meta_len, b",\"schedule\":")?;
    for (key, entries) in [
        (b"{\"begun\":[".as_slice(), begun),
        (b"],\"to_come\":[", to_come),
    ] {
        put(writer, meta_len, key)?;
        for (i, entry) in entries.iter().enumerate() {
            if i != 0 {
                put(writer, meta_len, b",")?;
            }
            let mtg_view::TurnPhase { phase, added } = entry;
            put(
                writer,
                meta_len,
                if *added {
                    b"{\"added\":true,\"phase\":"
                } else {
                    b"{\"added\":false,\"phase\":"
                },
            )?;
            put(writer, meta_len, phase_json(*phase))?;
            put(writer, meta_len, b"}")?;
        }
    }
    put(writer, meta_len, b"]}")?;
    if !skips.is_empty() {
        put(writer, meta_len, b",\"skips\":")?;
        put_canonical(writer, meta_len, all_safe, skips)?;
    }
    put(writer, meta_len, b",\"step\":")?;
    put(writer, meta_len, step_json(*step))?;
    if !without.is_empty() {
        put(writer, meta_len, b",\"without\":")?;
        put_canonical(writer, meta_len, all_safe, without)?;
    }
    Ok(())
}

fn turn_metadata_len(turn: &VisibleTurn) -> usize {
    let VisibleTurn {
        number,
        round,
        step,
        lands_played,
        schedule: mtg_view::PhaseSchedule { begun, to_come },
        extra,
        day_night,
        coming,
        skips,
        without,
    } = turn;
    let mut len = u64_len(u64::from(*lands_played))
        .saturating_add(u64_len(*number))
        .saturating_add(u64_len(*round));
    if !coming.is_empty() {
        len = len
            .saturating_add(10) // `"coming":,`
            .saturating_add(payload_charge(coming));
    }
    if let Some(now) = day_night {
        len = len.saturating_add(day_night_field(*now).len());
    }
    if *extra {
        len = len.saturating_add(13); // `"extra":true,`
    }
    if !skips.is_empty() {
        len = len
            .saturating_add(9) // `,"skips":`
            .saturating_add(payload_charge(skips));
    }
    if !without.is_empty() {
        len = len
            .saturating_add(11) // `,"without":`
            .saturating_add(payload_charge(without));
    }
    for entries in [begun, to_come] {
        for (i, entry) in entries.iter().enumerate() {
            if i != 0 {
                len = len.saturating_add(1);
            }
            // `{"added":true,"phase":` (22) or `{"added":false,"phase":` (23) + `}` (1)
            let prefix = if entry.added { 23 } else { 24 };
            len = len
                .saturating_add(prefix)
                .saturating_add(phase_len(entry.phase));
        }
    }
    len.saturating_add(step_len(*step))
}

impl StoredPermittedView {
    fn stream_canonical(
        &self,
        writer: &mut dyn Write,
        include_rows: bool,
    ) -> Result<(usize, bool), String> {
        // Exhaustive destructure: adding a field to `StoredViewData`/`StoredViewBody`
        // requires placing it in exact lexical key order below.
        let StoredViewData {
            choosing,
            turn,
            priority,
            passed,
            body,
            metadata_len: _,
            standalone_charge: _,
        } = self.data.as_ref();
        let StoredViewBody {
            known_searched_hand,
            known_library_positions,
            revealed_face_down,
            setup,
            effects,
            random_outcomes,
            votes,
            emblems,
            combat,
            links,
            viewer,
            active,
            turn_owner,
            live_turn_order,
            commanders: _,
            players: _,
            objects: _,
            stack: _,
        } = body.as_ref();

        let mut meta_len = 0usize;
        let mut all_safe = turn.number <= JS_MAX_SAFE_INTEGER;
        put(writer, &mut meta_len, b"{\"active\":")?;
        put_opt_player(writer, &mut meta_len, *active)?;
        if let Some(choosing) = choosing {
            put(writer, &mut meta_len, b",\"choosing\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, choosing)?;
        }
        put(writer, &mut meta_len, b",\"combat\":")?;
        if combat.is_empty() {
            put(writer, &mut meta_len, b"[]")?;
        } else {
            put_canonical(writer, &mut meta_len, &mut all_safe, combat)?;
        }
        put(writer, &mut meta_len, b",\"commanders\":[")?;
        if include_rows {
            let (bytes, safe) = self.commanders.bytes_and_safe()?;
            all_safe &= safe;
            writer
                .write_all(&bytes[1..bytes.len() - 1])
                .map_err(|e| e.to_string())?;
        }
        put(writer, &mut meta_len, b"]")?;
        if !effects.is_empty() {
            put(writer, &mut meta_len, b",\"effects\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, effects)?;
        }
        if !emblems.is_empty() {
            put(writer, &mut meta_len, b",\"emblems\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, emblems)?;
        }
        if !known_library_positions.is_empty() {
            put(writer, &mut meta_len, b",\"known_library_positions\":")?;
            put_canonical(
                writer,
                &mut meta_len,
                &mut all_safe,
                known_library_positions,
            )?;
        }
        if !known_searched_hand.is_empty() {
            put(writer, &mut meta_len, b",\"known_searched_hand\":")?;
            put_json(writer, &mut meta_len, &mut all_safe, known_searched_hand)?;
        }
        if !links.is_empty() {
            put(writer, &mut meta_len, br#","links":"#)?;
            put_canonical(writer, &mut meta_len, &mut all_safe, links)?;
        }
        put(writer, &mut meta_len, b",\"live_turn_order\":")?;
        put_players(writer, &mut meta_len, live_turn_order)?;
        put(writer, &mut meta_len, b",\"objects\":[")?;
        if include_rows {
            let (bytes, safe) = self.objects.bytes_and_safe()?;
            all_safe &= safe;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
        }
        put(writer, &mut meta_len, b"]")?;
        if !passed.is_empty() {
            put(writer, &mut meta_len, b",\"passed\":")?;
            put_players(writer, &mut meta_len, passed)?;
        }
        put(writer, &mut meta_len, b",\"players\":[")?;
        if include_rows {
            let (bytes, safe) = self.players.bytes_and_safe()?;
            all_safe &= safe;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
        }
        put(writer, &mut meta_len, b"]")?;
        put(writer, &mut meta_len, b",\"priority\":")?;
        put_opt_player(writer, &mut meta_len, *priority)?;
        if !random_outcomes.is_empty() {
            put(writer, &mut meta_len, b",\"random_outcomes\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, random_outcomes)?;
        }
        if !revealed_face_down.is_empty() {
            put(writer, &mut meta_len, b",\"revealed_face_down\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, revealed_face_down)?;
        }
        if let Some(setup) = setup {
            put(writer, &mut meta_len, b",\"setup\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, setup)?;
        }
        put(writer, &mut meta_len, b",\"stack\":[")?;
        if include_rows {
            all_safe &= self.stack.write_canonical_checked(writer)?;
        }
        put(writer, &mut meta_len, b"]")?;
        stream_turn_canonical(writer, &mut meta_len, &mut all_safe, turn)?;
        put(writer, &mut meta_len, b"},\"turn_owner\":")?;
        put_u64(writer, &mut meta_len, u64::from(turn_owner.0))?;
        put(writer, &mut meta_len, b",\"viewer\":")?;
        put_u64(writer, &mut meta_len, u64::from(viewer.0))?;
        if !votes.is_empty() {
            put(writer, &mut meta_len, b",\"votes\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, votes)?;
        }
        put(writer, &mut meta_len, b"}")?;
        Ok((meta_len, all_safe))
    }
    fn metadata_len_direct(&self) -> usize {
        let StoredViewData {
            choosing,
            turn,
            priority,
            passed,
            body,
            metadata_len: _,
            standalone_charge: _,
        } = self.data.as_ref();
        let StoredViewBody {
            known_searched_hand,
            known_library_positions,
            revealed_face_down,
            setup,
            effects,
            random_outcomes,
            votes,
            emblems,
            combat,
            links,
            viewer,
            active,
            turn_owner,
            live_turn_order,
            commanders: _,
            players: _,
            objects: _,
            stack: _,
        } = body.as_ref();

        // Fixed scaffolding (always-present keys, brackets, colons, commas, closing brace):
        // `{"active":` (10)
        // `,"combat":` (10)
        // `,"commanders":[]` (16)
        // `,"live_turn_order":` (19)
        // `,"objects":[]` (13)
        // `,"players":[]` (13)
        // `,"priority":` (12)
        // `,"stack":[]` (11)
        // `,"turn":{"lands_played":` (24)
        // `,"number":` (10)
        // `,"round":` (9)
        // `,"schedule":{"begun":[` (22)
        // `],"to_come":[` (13)
        // `]},"step":` (10)
        // `},"turn_owner":` (15)
        // `,"viewer":` (10)
        // `}` (1)
        // Total fixed = 218 bytes.
        let mut len = 218usize;
        len = len.saturating_add(opt_player_len(*active));
        if let Some(choosing) = choosing {
            len = len
                .saturating_add(12) // `,"choosing":`
                .saturating_add(payload_charge(choosing));
        }
        if combat.is_empty() {
            len = len.saturating_add(2); // `[]`
        } else {
            len = len.saturating_add(payload_charge(combat));
        }
        if !effects.is_empty() {
            len = len
                .saturating_add(11) // `,"effects":`
                .saturating_add(payload_charge(effects));
        }
        if !emblems.is_empty() {
            len = len
                .saturating_add(11) // `,"emblems":`
                .saturating_add(payload_charge(emblems));
        }
        if !known_library_positions.is_empty() {
            len = len
                .saturating_add(27) // `,"known_library_positions":`
                .saturating_add(payload_charge(known_library_positions));
        }
        if !known_searched_hand.is_empty() {
            len = len
                .saturating_add(23) // `,"known_searched_hand":`
                .saturating_add(payload_charge(known_searched_hand));
        }
        if !links.is_empty() {
            len = len.saturating_add(9).saturating_add(payload_charge(links));
        }
        len = len.saturating_add(players_len(live_turn_order));
        if !passed.is_empty() {
            len = len
                .saturating_add(10) // `,"passed":`
                .saturating_add(players_len(passed));
        }
        len = len.saturating_add(opt_player_len(*priority));
        if !random_outcomes.is_empty() {
            len = len
                .saturating_add(19) // `,"random_outcomes":`
                .saturating_add(payload_charge(random_outcomes));
        }
        if !revealed_face_down.is_empty() {
            len = len
                .saturating_add(22) // `,"revealed_face_down":`
                .saturating_add(payload_charge(revealed_face_down));
        }
        if let Some(setup) = setup {
            len = len
                .saturating_add(9) // `,"setup":`
                .saturating_add(payload_charge(setup));
        }
        len = len
            .saturating_add(turn_metadata_len(turn))
            .saturating_add(u64_len(u64::from(turn_owner.0)))
            .saturating_add(u64_len(u64::from(viewer.0)));
        if !votes.is_empty() {
            len = len
                .saturating_add(9) // `,"votes":`
                .saturating_add(payload_charge(votes));
        }
        len
    }
    pub(super) fn cached_metadata_len(&self) -> usize {
        *self.data.metadata_len.get_or_init(|| {
            let direct = self.metadata_len_direct();
            #[cfg(debug_assertions)]
            {
                struct Sink;
                impl Write for Sink {
                    #[inline]
                    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                        Ok(buf.len())
                    }
                    #[inline]
                    fn flush(&mut self) -> std::io::Result<()> {
                        Ok(())
                    }
                }
                let mut sink = Sink;
                if let Ok((streamed, _)) = self.stream_canonical(&mut sink, false) {
                    debug_assert_eq!(
                        direct, streamed,
                        "metadata_len_direct diverged from stream_canonical"
                    );
                }
            }
            direct
        })
    }
    pub fn write_canonical(&self, writer: &mut dyn Write) -> Result<(), String> {
        self.write_canonical_checked(writer).map(|_| ())
    }
    pub fn write_canonical_checked(&self, writer: &mut dyn Write) -> Result<bool, String> {
        #[cfg(debug_assertions)]
        if self.data.metadata_len.get().is_none() {
            let mut actual = Vec::with_capacity(256);
            self.stream_canonical(&mut actual, false)?;
            let mut skeleton = self.data.as_ref().clone();
            let body = Arc::make_mut(&mut skeleton.body);
            body.objects = Arc::new(SharedRows::new(vec![]));
            body.stack = StoredStack::default();
            body.players = Arc::new(SharedRows::new(vec![]));
            body.commanders = Arc::new(SharedCommanders::new(vec![]));
            let expected = canonical(&skeleton)?;
            debug_assert_eq!(
                actual,
                expected.as_bytes(),
                "direct canonical stream diverged from canonical skeleton"
            );
        }
        let (meta_len, all_safe) = self.stream_canonical(writer, true)?;
        let _ = self.data.metadata_len.set(meta_len);
        Ok(all_safe)
    }
}

pub(super) fn write_opt_player<W: Write>(
    out: &mut W,
    player: Option<PlayerId>,
) -> Result<(), String> {
    match player {
        Some(p) => write!(out, "{}", p.0),
        None => out.write_all(b"null"),
    }
    .map_err(|e| e.to_string())
}

pub(super) fn write_player_slice<W: Write>(
    out: &mut W,
    players: &[PlayerId],
) -> Result<(), String> {
    out.write_all(b"[").map_err(|e| e.to_string())?;
    for (i, p) in players.iter().enumerate() {
        if i != 0 {
            out.write_all(b",").map_err(|e| e.to_string())?;
        }
        write!(out, "{}", p.0).map_err(|e| e.to_string())?;
    }
    out.write_all(b"]").map_err(|e| e.to_string())
}

/// `VisibleTurn::day_night` as the canonical JSON has it.
fn day_night_field(now: mtg_contracts::kir::DayNight) -> &'static [u8] {
    match now {
        mtg_contracts::kir::DayNight::Day => b"\"day_night\":\"day\",",
        mtg_contracts::kir::DayNight::Night => b"\"day_night\":\"night\",",
    }
}
pub(super) fn write_turn<W: Write>(out: &mut W, turn: &VisibleTurn) -> Result<(), String> {
    let VisibleTurn {
        number,
        round,
        step,
        lands_played,
        schedule: mtg_view::PhaseSchedule { begun, to_come },
        extra,
        day_night,
        coming,
        skips,
        without,
    } = turn;
    out.write_all(b"{").map_err(|e| e.to_string())?;
    if !coming.is_empty() {
        out.write_all(b"\"coming\":").map_err(|e| e.to_string())?;
        write_canonical_field(out, coming)?;
        out.write_all(b",").map_err(|e| e.to_string())?;
    }
    if let Some(now) = day_night {
        out.write_all(day_night_field(*now))
            .map_err(|e| e.to_string())?;
    }
    if *extra {
        out.write_all(b"\"extra\":true,")
            .map_err(|e| e.to_string())?;
    }
    write!(
        out,
        "\"lands_played\":{lands_played},\"number\":{number},\"round\":{round},\"schedule\":"
    )
    .map_err(|e| e.to_string())?;
    for (key, entries) in [("{\"begun\":[", begun), ("],\"to_come\":[", to_come)] {
        out.write_all(key.as_bytes()).map_err(|e| e.to_string())?;
        for (i, tp) in entries.iter().enumerate() {
            if i != 0 {
                out.write_all(b",").map_err(|e| e.to_string())?;
            }
            write!(out, "{{\"added\":{},\"phase\":", tp.added).map_err(|e| e.to_string())?;
            out.write_all(phase_json(tp.phase))
                .map_err(|e| e.to_string())?;
            out.write_all(b"}").map_err(|e| e.to_string())?;
        }
    }
    out.write_all(b"]}").map_err(|e| e.to_string())?;
    if !skips.is_empty() {
        out.write_all(b",\"skips\":").map_err(|e| e.to_string())?;
        write_canonical_field(out, skips)?;
    }
    out.write_all(b",\"step\":").map_err(|e| e.to_string())?;
    out.write_all(step_json(*step)).map_err(|e| e.to_string())?;
    if !without.is_empty() {
        out.write_all(b",\"without\":").map_err(|e| e.to_string())?;
        write_canonical_field(out, without)?;
    }
    out.write_all(b"}").map_err(|e| e.to_string())
}

pub(super) fn write_canonical_field<W: Write, T: Serialize>(
    out: &mut W,
    value: &T,
) -> Result<(), String> {
    mtg_contracts::canonical_write(value, out)
}
