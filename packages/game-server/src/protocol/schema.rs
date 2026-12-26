//! Draft-07 protocol schema assembly, JS safe-integer bounds, and command validation.
use super::{
    AutopilotRequest, AutopilotResult, BoardAnswer, CardNamesRequest, CardNamesResponse,
    ClientConfig, CommandEnvelope, CommandExecution, DraftCheckRequest, DraftCheckResponse,
    JS_MAX_SAFE_INTEGER, MAX_COMMAND_BYTES, MAX_RESUME_BYTES, PROTOCOL_VERSION,
    PaymentAdviceRequest, PaymentAdviceResponse, ROUTES, SeatBootstrap, SeatResume, StreamPage,
    SubmissionResult,
};
use schemars::{JsonSchema, Schema, generate::SchemaSettings};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub fn client_config_schema() -> Schema {
    schema::<ClientConfig>(true)
}
pub fn bootstrap_schema() -> Schema {
    schema::<SeatBootstrap>(false)
}
pub fn resume_schema() -> Schema {
    safe_numeric_schema(schema::<SeatResume>(true))
}

/// Exported as types, not as roots with a validator: they travel between the
/// site and Rust, never on a route a seat client calls.
const TYPES_ONLY: [&str; 3] = ["board_answer", "board_start", "board_refusal"];

/// Inbound (deserialized) wire roots, compiled with `for_deserialize()`.
#[derive(JsonSchema)]
#[allow(dead_code)]
struct InboundRoots {
    autopilot_request: AutopilotRequest,
    board_start: mtg_core::BoardStart,
    card_names_request: CardNamesRequest,
    command: CommandEnvelope,
    draft_check_request: DraftCheckRequest,
    payment_advice_request: PaymentAdviceRequest,
}

/// Outbound (serialized) wire roots, compiled with `for_serialize()`.
#[derive(JsonSchema)]
#[allow(dead_code)]
struct OutboundRoots {
    autopilot: AutopilotResult,
    board_answer: BoardAnswer,
    board_refusal: mtg_core::BoardRefusal,
    card_names: CardNamesResponse,
    client_config: ClientConfig,
    draft_check: DraftCheckResponse,
    execution: CommandExecution,
    payment_advice: PaymentAdviceResponse,
    resume: SeatResume,
    stream: StreamPage,
    submission: SubmissionResult,
}

fn draft07_settings(outbound: bool) -> SchemaSettings {
    // Draft7 has tuple items supported by our generated TypeScript consumer.
    // https://docs.rs/schemars/1.2.3/schemars/generate/struct.SchemaSettings.html
    let settings = SchemaSettings::draft07().with(|s| {
        s.definitions_path = "#/$defs/".into();
    });
    if outbound {
        settings.for_serialize()
    } else {
        settings.for_deserialize()
    }
}

fn rewrite_def_refs(value: &Value, map_ref: &impl Fn(&str) -> String) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(k, v)| {
                    if k == "$ref"
                        && let Some(target) = v.as_str().and_then(|s| s.strip_prefix("#/$defs/"))
                    {
                        (k.clone(), Value::String(map_ref(target)))
                    } else {
                        (k.clone(), rewrite_def_refs(v, map_ref))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| rewrite_def_refs(item, map_ref))
                .collect(),
        ),
        _ => value.clone(),
    }
}

fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
            let sorted: BTreeMap<&str, &Value> =
                fields.iter().map(|(k, v)| (k.as_str(), v)).collect();
            let mut out = String::from("{");
            for (i, (k, v)) in sorted.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).expect("key"));
                out.push(':');
                out.push_str(&canonical_json(v));
            }
            out.push('}');
            out
        }
        Value::Array(items) => {
            let mut out = String::from("[");
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&canonical_json(item));
            }
            out.push(']');
            out
        }
        _ => serde_json::to_string(value).expect("primitive"),
    }
}

/// One self-contained Draft-07 schema document defining every shared protocol
/// type once under `$defs` and referencing it from `roots`. Inbound roots keep
/// deserialize semantics and outbound roots keep serialize semantics; types
/// whose shapes genuinely differ between the two stay distinct in `$defs`.
pub fn protocol_schema() -> Value {
    let inbound = serde_json::to_value(
        draft07_settings(false)
            .into_generator()
            .into_root_schema_for::<InboundRoots>(),
    )
    .expect("generated inbound protocol schema");
    let mut outbound = serde_json::to_value(
        draft07_settings(true)
            .into_generator()
            .into_root_schema_for::<OutboundRoots>(),
    )
    .expect("generated outbound protocol schema");
    constrain_safe_integers(&mut outbound["$defs"]);

    let mut entries: Vec<(u8, String, Value)> = Vec::new();
    for (side, doc) in [(0_u8, &inbound), (1_u8, &outbound)] {
        let defs = doc["$defs"].as_object().expect("generated $defs");
        let sorted: BTreeMap<&str, &Value> = defs.iter().map(|(k, v)| (k.as_str(), v)).collect();
        for (name, body) in sorted {
            entries.push((side, name.to_owned(), body.clone()));
        }
    }

    let mut classes: BTreeMap<(u8, String), usize> = entries
        .iter()
        .map(|(side, name, _)| ((*side, name.clone()), 0))
        .collect();
    let mut prev_count = 0;
    loop {
        let mut sig_to_class: BTreeMap<String, usize> = BTreeMap::new();
        let mut next_classes: BTreeMap<(u8, String), usize> = BTreeMap::new();
        for (side, name, body) in &entries {
            let sig = canonical_json(&rewrite_def_refs(body, &|target| {
                let cls = classes
                    .get(&(*side, target.to_owned()))
                    .unwrap_or_else(|| panic!("unknown $defs target {target}"));
                format!("cls:{cls}")
            }));
            let next_id = sig_to_class.len();
            let cls = *sig_to_class.entry(sig).or_insert(next_id);
            next_classes.insert((*side, name.clone()), cls);
        }
        classes = next_classes;
        if sig_to_class.len() == prev_count {
            break;
        }
        prev_count = sig_to_class.len();
    }

    let mut class_to_name: BTreeMap<usize, String> = BTreeMap::new();
    let mut used_names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (side, name, _) in &entries {
        let cls = classes[&(*side, name.clone())];
        if class_to_name.contains_key(&cls) {
            continue;
        }
        let mut candidate = if !used_names.contains(name) {
            name.clone()
        } else if *side == 1 {
            format!("{name}Outbound")
        } else {
            format!("{name}Inbound")
        };
        let mut suffix = 2_u32;
        while used_names.contains(&candidate) {
            candidate = format!("{name}_{suffix}");
            suffix += 1;
        }
        used_names.insert(candidate.clone());
        class_to_name.insert(cls, candidate);
    }

    let mut defs = serde_json::Map::new();
    let mut built_classes: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
    for (side, name, body) in &entries {
        let cls = classes[&(*side, name.clone())];
        if !built_classes.insert(cls) {
            continue;
        }
        let assigned = class_to_name[&cls].clone();
        let rewritten = rewrite_def_refs(body, &|target| {
            let target_cls = classes[&(*side, target.to_owned())];
            format!("#/$defs/{}", class_to_name[&target_cls])
        });
        defs.insert(assigned, rewritten);
    }

    let mut roots = serde_json::Map::new();
    for (side, doc) in [(0_u8, &inbound), (1_u8, &outbound)] {
        let props = doc["properties"].as_object().expect("generated roots");
        for (root_name, root_schema) in props {
            if TYPES_ONLY.contains(&root_name.as_str()) {
                continue;
            }
            let rewritten = rewrite_def_refs(root_schema, &|target| {
                let target_cls = classes[&(side, target.to_owned())];
                format!("#/$defs/{}", class_to_name[&target_cls])
            });
            roots.insert(root_name.clone(), rewritten);
        }
    }

    // CR 309.2, 309.5. These public plans are constant across games. Publish
    // them once with the SDK instead of resending them with each view.
    use mtg_contracts::dungeons::DungeonName;
    let dungeons = DungeonName::OPEN
        .iter()
        .copied()
        .chain([DungeonName::Undercity])
        .map(|name| {
            let rooms = name
                .rooms()
                .iter()
                .map(|room| {
                    serde_json::json!({
                        "name": room.name, "text": room.text, "exits": room.exits,
                    })
                })
                .collect::<Vec<_>>();
            (
                name,
                serde_json::json!({ "name": name.title(), "rooms": rooms }),
            )
        })
        .collect::<std::collections::BTreeMap<_, _>>();

    serde_json::json!({
        "$schema": outbound["$schema"],
        "$defs": Value::Object(defs),
        "protocol_version": PROTOCOL_VERSION,
        "roots": Value::Object(roots),
        "routes": ROUTES,
        "dungeons": dungeons,
    })
}

#[doc(hidden)]
pub fn schema<T: JsonSchema>(outbound: bool) -> Schema {
    draft07_settings(outbound)
        .into_generator()
        .into_root_schema_for::<T>()
}
pub fn command_schema() -> Schema {
    schema::<CommandEnvelope>(false)
}
pub fn stream_schema() -> Schema {
    safe_numeric_schema(schema::<StreamPage>(true))
}
fn safe_numeric_schema(input: Schema) -> Schema {
    let mut value = serde_json::to_value(input).expect("generated schema");
    constrain_safe_integers(&mut value);
    Schema::try_from(value).expect("generated schema object")
}
fn constrain_safe_integers(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            let integer = fields.get("type").is_some_and(|t| {
                t == "integer"
                    || t.as_array()
                        .is_some_and(|a| a.iter().any(|t| t == "integer"))
            });
            if integer && !fields.contains_key("const") {
                if fields
                    .get("maximum")
                    .and_then(Value::as_f64)
                    .is_none_or(|n| n > JS_MAX_SAFE_INTEGER as f64)
                {
                    fields.insert("maximum".into(), JS_MAX_SAFE_INTEGER.into());
                }
                if fields
                    .get("minimum")
                    .and_then(Value::as_f64)
                    .is_none_or(|n| n < -(JS_MAX_SAFE_INTEGER as f64))
                {
                    fields.insert("minimum".into(), (-(JS_MAX_SAFE_INTEGER as i64)).into());
                }
            }
            for child in fields.values_mut() {
                constrain_safe_integers(child);
            }
        }
        Value::Array(values) => {
            for child in values {
                constrain_safe_integers(child);
            }
        }
        _ => {}
    }
}
pub fn submission_schema() -> Schema {
    schema::<SubmissionResult>(true)
}

/// Reused validator with no remote-reference features or request-controlled schemas.
pub struct CommandDecoder {
    validator: jsonschema::Validator,
}
impl CommandDecoder {
    pub fn new() -> Result<Self, String> {
        let schema = serde_json::to_value(command_schema()).map_err(|e| e.to_string())?;
        let validator = jsonschema::draft7::options()
            .build(&schema)
            .map_err(|e| e.to_string())?;
        Ok(Self { validator })
    }
    pub fn decode(&self, json: &str) -> Result<CommandEnvelope, String> {
        if json.len() > MAX_COMMAND_BYTES {
            return Err("command body exceeds limit".into());
        }
        // UniqueJson checks nested duplicates BEFORE Value/tagged-enum decoding.
        let value: Value = mtg_contracts::strict_read(json)?;
        self.validator
            .validate(&value)
            .map_err(|_| "command schema mismatch")?;
        let command: CommandEnvelope = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if command.protocol_version != PROTOCOL_VERSION {
            return Err("unsupported protocol version".into());
        }
        Ok(command)
    }
}
pub fn checked_resume(value: &SeatResume) -> Result<String, String> {
    let encoded = checked_public_json(value)?;
    if encoded.len() > MAX_RESUME_BYTES {
        return Err("resume exceeds bound".into());
    }
    Ok(encoded)
}
fn checked_public_json(value: &impl Serialize) -> Result<String, String> {
    let encoded = mtg_contracts::canonical(value)?;
    if !mtg_core::json_integers_js_safe(encoded.as_bytes()) {
        return Err("core integer exceeds JavaScript safe range; resource pause required".into());
    }
    Ok(encoded)
}
/// Existing core u64 fields really serialize as JSON numbers. Pause publication
/// before exceeding JavaScript's exact range rather than falsifying their schema.
pub fn check_safe_integers(value: &Value) -> Result<(), String> {
    fn check(value: &Value) -> Result<(), String> {
        match value {
            Value::Number(n)
                if n.as_u64().is_some_and(|n| n > JS_MAX_SAFE_INTEGER)
                    || n.as_i64()
                        .is_some_and(|n| n < -(JS_MAX_SAFE_INTEGER as i64)) =>
            {
                Err("core integer exceeds JavaScript safe range; resource pause required".into())
            }
            Value::Array(values) => {
                for value in values {
                    check(value)?;
                }
                Ok(())
            }
            Value::Object(values) => {
                for value in values.values() {
                    check(value)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    check(value)
}
