//! Canonical State bytes streamed with cached row, metadata and entry memos.
//! The wire contract remains generic lexical-key canonical JSON, and
//! `state_digest` equals `sha256(canonical(&state))`. Each viewer's `Knowledge`
//! binds its complete ordered permitted-view history through a domain-separated
//! rolling SHA-256 chain (`history_len`, `history_digest`) plus `last_view`
//! rather than retaining every historical `PermittedView` in `State`, so digest
//! cost and snapshot size are bounded in published-view count (the remaining
//! game-length term in `State` is `audit.journal`, streamed from cached
//! per-entry canonical bytes). Complete `PermittedHistory` for Search/RL is
//! derived by verified replay against that chain.
use super::*;
use std::io::{BufWriter, Write};

pub const HASH_BUFFER_BYTES: usize = 64 * 1024;
#[cfg(feature = "testkit")]
pub type ObjectBytes = BTreeMap<String, (VisibleObject, Vec<u8>)>;

fn json<W: Write, T: Serialize>(writer: &mut W, value: &T) -> Result<(), String> {
    serde_json::to_writer(writer, value).map_err(|e| e.to_string())
}
pub fn raw<W: Write>(writer: &mut W, bytes: &[u8]) -> Result<(), String> {
    writer.write_all(bytes).map_err(|e| e.to_string())
}
fn object_entries(value: &serde_json::Value) -> Result<Vec<(&String, &serde_json::Value)>, String> {
    let mut entries = value
        .as_object()
        .ok_or("canonical state object invariant")?
        .iter()
        .collect::<Vec<_>>();
    entries.sort_unstable_by(|a, b| a.0.cmp(b.0));
    Ok(entries)
}
// Retain the earlier typed-row encoder as a test oracle alongside generic
// canonical serialization; production uses shared row/metadata segments.
#[cfg(feature = "testkit")]
pub fn write_view<W: Write>(
    writer: &mut W,
    view: &PermittedView,
    previous: &mut ObjectBytes,
) -> Result<(), String> {
    // Keep every serialized field dynamically. Only object rows get a local
    // accelerator, whose full typed equality witness includes all row fields.
    let mut skeleton = view.clone();
    skeleton.objects.clear();
    let value = serde_json::to_value(&skeleton).map_err(|e| e.to_string())?;
    drop(skeleton);
    let mut objects_seen = false;
    let mut next = ObjectBytes::new();
    raw(writer, b"{")?;
    for (index, (key, value)) in object_entries(&value)?.into_iter().enumerate() {
        if index != 0 {
            raw(writer, b",")?;
        }
        json(writer, key)?;
        raw(writer, b":")?;
        if key != "objects" {
            json(writer, value)?;
            continue;
        }
        if !value.as_array().is_some_and(Vec::is_empty) {
            return Err("canonical view skeleton still contains objects".into());
        }
        objects_seen = true;
        raw(writer, b"[")?;
        // Preserve the original row order, including malformed duplicate
        // handles in an untrusted envelope. Removing a cache entry permits at
        // most one reuse per key; every duplicate is still emitted separately.
        for (index, object) in view.objects.iter().enumerate() {
            if index != 0 {
                raw(writer, b",")?;
            }
            let cached = match previous.remove(&object.handle.0) {
                Some(cached) if cached.0 == *object => cached,
                _ => {
                    let value = serde_json::to_value(object).map_err(|e| e.to_string())?;
                    let bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
                    (object.clone(), bytes)
                }
            };
            raw(writer, &cached.1)?;
            next.insert(object.handle.0.clone(), cached);
        }
        raw(writer, b"]")?;
    }
    raw(writer, b"}")?;
    if !objects_seen {
        return Err("canonical view objects field missing".into());
    }
    // Only this cold view's rows survive: removed handles/incarnations never
    // accumulate with history length, and caches never cross viewers/digests.
    *previous = next;
    Ok(())
}
fn write_knowledge<W: Write>(
    writer: &mut W,
    skeleton: &serde_json::Value,
    knowledge: &visibility::Knowledge,
) -> Result<(), String> {
    let entries = object_entries(skeleton)?;
    let mut need_last_view = knowledge.last_view.is_some();
    let mut wrote = false;
    raw(writer, b"{")?;
    for (key, value) in entries {
        if key == "last_view" {
            return Err("canonical knowledge skeleton still contains last_view".into());
        }
        if need_last_view && key.as_str() > "last_view" {
            if wrote {
                raw(writer, b",")?;
            }
            raw(writer, b"\"last_view\":")?;
            knowledge
                .last_view
                .as_ref()
                .ok_or("canonical knowledge last_view invariant")?
                .write_canonical(writer)?;
            wrote = true;
            need_last_view = false;
        }
        if wrote {
            raw(writer, b",")?;
        }
        json(writer, key)?;
        raw(writer, b":")?;
        json(writer, value)?;
        wrote = true;
    }
    if need_last_view {
        if wrote {
            raw(writer, b",")?;
        }
        raw(writer, b"\"last_view\":")?;
        knowledge
            .last_view
            .as_ref()
            .ok_or("canonical knowledge last_view invariant")?
            .write_canonical(writer)?;
    }
    raw(writer, b"}")
}
pub fn write_state<W: Write>(state: &State, writer: &mut W) -> Result<(), String> {
    // Clear streamed fields on the skeleton clone before Value conversion so
    // views and append-only audit arrays emit from cached canonical bytes.
    let mut skeleton = state.clone();
    for knowledge in &mut skeleton.knowledge.visibility {
        if knowledge.last_view.is_some() {
            knowledge.last_view = None;
        }
    }
    skeleton.audit.journal.clear();
    skeleton.audit.external_inputs.clear();
    let value = serde_json::to_value(&skeleton).map_err(|e| e.to_string())?;
    drop(skeleton);
    let mut visibility_seen = false;
    let mut journal_seen = false;
    let mut external_inputs_seen = false;
    raw(writer, b"{")?;
    for (index, (key, value)) in object_entries(&value)?.into_iter().enumerate() {
        if index != 0 {
            raw(writer, b",")?;
        }
        json(writer, key)?;
        raw(writer, b":")?;
        if key == "visibility" {
            visibility_seen = true;
            let rows = value
                .as_array()
                .ok_or("canonical visibility array invariant")?;
            if rows.len() != state.knowledge.visibility.len() {
                return Err("canonical visibility length invariant".into());
            }
            raw(writer, b"[")?;
            for (index, (row, knowledge)) in
                rows.iter().zip(&state.knowledge.visibility).enumerate()
            {
                if index != 0 {
                    raw(writer, b",")?;
                }
                write_knowledge(writer, row, knowledge)?;
            }
            raw(writer, b"]")?;
        } else if key == "journal" {
            if !value.as_array().is_some_and(Vec::is_empty) {
                return Err("canonical State skeleton still contains journal".into());
            }
            journal_seen = true;
            state.audit.journal.write_canonical(writer)?;
        } else if key == "external_inputs" {
            if !value.as_array().is_some_and(Vec::is_empty) {
                return Err("canonical State skeleton still contains external_inputs".into());
            }
            external_inputs_seen = true;
            state.audit.external_inputs.write_canonical(writer)?;
        } else {
            json(writer, value)?;
        }
    }
    raw(writer, b"}")?;
    if !visibility_seen || !journal_seen || !external_inputs_seen {
        return Err("canonical State streamed field missing".into());
    }
    Ok(())
}
pub fn write_buffered_state<W: Write>(state: &State, sink: &mut W) -> Result<(), String> {
    // Serializer fragments are often single bytes. Buffer only the byte
    // sink, preserving every canonical byte while batching SHA updates.
    let mut writer = BufWriter::with_capacity(HASH_BUFFER_BYTES, sink);
    write_state(state, &mut writer)?;
    writer.flush().map_err(|e| e.to_string())
}
pub fn state_digest(state: &State) -> Result<String, String> {
    let mut sink = Sha256Sink::new();
    write_buffered_state(state, &mut sink)?;
    Ok(sink.finalize_hex())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn check(game: &Game) {
        let expected = canonical(&game.state).unwrap();
        let mut actual = vec![];
        write_state(&game.state, &mut actual).unwrap();
        assert_eq!(actual, expected.as_bytes());
        assert_eq!(game.state_digest().unwrap(), sha256(expected.as_bytes()));
    }
    fn prepared() -> Prepared {
        Prepared::admit_pod(
            Catalog::read(include_str!(
                "../../../../tests/fixtures/expected-match-ir.json"
            ))
            .unwrap(),
            MatchConfig::for_profile("commander-foundations-v1", [0; 32], PlayerId(0)).unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn canonical_state_bytes_match_all_historical_profile_families_and_match_setup() {
        let groups = [
            (
                include_str!("../../../../tests/fixtures/expected-ir.json"),
                vec![
                    ScenarioConfig::land_return(),
                    ScenarioConfig::commander_foundation(),
                    ScenarioConfig::stack_response(),
                    ScenarioConfig::casting_reversal(),
                    ScenarioConfig::turns_permanents(),
                    ScenarioConfig::combat_game(),
                    ScenarioConfig::combat_interactions(),
                ],
            ),
            (
                include_str!("../../../../tests/fixtures/expected-action-ir.json"),
                vec![
                    ScenarioConfig::command_casting(),
                    ScenarioConfig::commander_lifecycle(),
                    ScenarioConfig::commander_exile(),
                ],
            ),
            (
                include_str!("../../../../tests/fixtures/expected-action-ir.json"),
                vec![
                    ScenarioConfig::commander_damage(),
                    ScenarioConfig::commander_damage_borrowed(),
                ],
            ),
            (
                include_str!("../../../../tests/fixtures/expected-action-ir.json"),
                vec![ScenarioConfig::commander_library()],
            ),
            (
                include_str!("../../../../tests/fixtures/expected-action-ir.json"),
                vec![
                    ScenarioConfig::actions(),
                    ScenarioConfig::actions_borrowed(),
                    ScenarioConfig::actions_empty_library(),
                    ScenarioConfig::mixed_mana(),
                ],
            ),
        ];
        for (catalog, configs) in groups {
            for config in configs {
                check(&Game::new(
                    Prepared::admit(Catalog::read(catalog).unwrap(), config).unwrap(),
                ));
            }
        }
        let mut game = Game::new(prepared());
        check(&game);
        let _ = game.advance(Budget::new(37));
        check(&game);
        let _ = game.advance(Budget::unlimited());
        check(&game);
    }
    #[test]
    fn every_mutation_preserves_nested_canonical_order_escaping_and_history_chain() {
        let mut game = Game::new(prepared());
        let _ = game.advance(Budget::unlimited());
        let original = game.state.clone();
        let trace = game.trace.clone();
        let mut expected_chain = game.state.knowledge.visibility[0].history_digest.clone();
        // Numeric keys 1,2,10,100 must follow JSON lexical ordering, not numeric
        // BTreeMap order. Non-ASCII, control/quote/backslash escaping is exact.
        for i in 0..70 {
            let mut view = game.state.knowledge.visibility[0]
                .last_view
                .as_ref()
                .unwrap()
                .to_public();
            view.objects[0].oracle_id = format!("\"\\\n\u{0000}é🦀/{i}");
            view.players[0].life = Quantity::from(-(i + 1));
            let canonical_view = canonical(&view).unwrap();
            let mut sink = Sha256Sink::new();
            sink.update(visibility::VIEW_HISTORY_DOMAIN);
            sink.update(expected_chain.as_bytes());
            sink.update(b"\0");
            sink.update(canonical_view.as_bytes());
            expected_chain = sink.finalize_hex();
            assert!(
                game.state.knowledge.visibility[0]
                    .record_public_view(view)
                    .unwrap()
            );
        }
        check(&game);
        let mut bytes = vec![];
        write_state(&game.state, &mut bytes).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["visibility"][0]["history_len"], 71);
        assert_eq!(value["visibility"][0]["history_digest"], expected_chain);
        assert!(value["visibility"][0]["last_view"].is_object());
        assert_eq!(game.trace, trace);
        assert_eq!(
            game.state.knowledge.visibility[1],
            original.knowledge.visibility[1]
        );
        let before = game.state.clone();
        check(&game);
        assert_eq!(game.state, before);
        struct Reject;
        impl Write for Reject {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("test sink failure"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        assert!(write_state(&game.state, &mut Reject).is_err());
        assert_eq!(game.state, before);
    }
}
