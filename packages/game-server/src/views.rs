//! Seat publications serialised once. Each changed view is encoded to its
//! canonical JSON one time; those bytes give its digest, the durable latest
//! row and the full form a stream entry carries. A seat's stream carries its
//! full view only for its first view and the first of each turn, and
//! otherwise `ViewChanges` from its previous view plus the full view's digest
//! (protocol.rs `Publication::ViewChanged`), whichever is smaller. A resume or
//! a cursor older than the ring reads the latest full view (`latest`), which
//! never carries events. Changes are computed from the two permitted views
//! alone. Best-effort animation events are supplied separately by core for
//! this seat and ride only the live form (`wire`), full or changed, `[]`
//! included: an absent list tells the reader the events are unknown.
use crate::{
    protocol::{Publication, ViewChanges},
    store::MAX_VIEW_BYTES,
};
use mtg_contracts::sha256;
use serde_json::{Map, Value};
use std::{collections::BTreeMap, sync::Arc};

/// One publication as bytes: `wire` is the stream's form, `latest` the form a
/// resume or gap reads (for a view, the full view; otherwise the same bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encoded {
    pub kind: &'static str,
    /// A view's viewer, so the store admits it to that seat's stream only.
    pub viewer: Option<u8>,
    pub wire: Arc<str>,
    pub latest: Arc<str>,
}
impl Encoded {
    /// Any publication sent whole, as fixtures and non-view publications are.
    /// `latest` is `wire` here, so a view given to it must carry no events.
    pub fn of(publication: &Publication) -> Result<Self, String> {
        let wire: Arc<str> = mtg_contracts::canonical(publication)?.into();
        Ok(Self {
            kind: crate::store::publication_kind(publication),
            viewer: match publication {
                Publication::ViewReplaced { observation, .. } => Some(observation.view.viewer.0),
                _ => None,
            },
            latest: wire.clone(),
            wire,
        })
    }
    /// The stream's form for a changed view: the changes when there is a
    /// previous view this turn and they are smaller, otherwise the full view.
    /// The size test ignores events; the winner carries them unless that
    /// would pass `MAX_VIEW_BYTES` (events are best-effort). `latest` never.
    pub(crate) fn view(
        previous: Option<&Value>,
        next: &Value,
        canonical: &str,
        digest: &str,
        events: Option<Vec<mtg_core::VisibleTableEvent>>,
    ) -> Result<Self, String> {
        let full: Arc<str> =
            format!(r#"{{"kind":"view_replaced","observation":{canonical}}}"#).into();
        let delta = match previous.and_then(|previous| changes(previous, next)) {
            Some(changes) => Some(
                serde_json::to_string(&Publication::ViewChanged {
                    changes: Box::new(changes),
                    events: None,
                    digest: digest.into(),
                })
                .map_err(|e| e.to_string())?,
            ),
            None => None,
        };
        let bare: Arc<str> = match delta {
            Some(delta) if delta.len() < full.len() => delta.into(),
            _ => full.clone(),
        };
        // Both forms are objects; known `events` join the winner as its last
        // field (`,"events":` is 10 bytes). None: unknown (a replay, a dropped
        // animation), so the bare form.
        let events = match events {
            Some(events) => Some(serde_json::to_string(&events).map_err(|e| e.to_string())?),
            None => None,
        };
        let wire = match events {
            Some(events) if bare.len() + 10 + events.len() <= MAX_VIEW_BYTES => {
                format!(r#"{},"events":{events}}}"#, &bare[..bare.len() - 1]).into()
            }
            _ => bare,
        };
        let viewer = next["view"]["viewer"]
            .as_u64()
            .and_then(|v| u8::try_from(v).ok());
        Ok(Self {
            kind: "view_replaced",
            viewer: Some(viewer.ok_or("view without a viewer")?),
            wire,
            latest: full,
        })
    }
    /// The record's publication hash: of the full form, so a replay that
    /// starts without the previous view reproduces it.
    pub(crate) fn hash(&self) -> String {
        sha256(self.latest.as_bytes())
    }
}

/// One transition's publications per seat and each changed seat's new view.
#[derive(Default)]
pub(crate) struct Staged {
    pub rows: [Vec<Encoded>; 4],
    pub views: [Option<Value>; 4],
}
impl Staged {
    /// Publication hashes per seat for the worker record.
    pub(crate) fn hashes(&self) -> [Vec<String>; 4] {
        std::array::from_fn(|seat| self.rows[seat].iter().map(Encoded::hash).collect())
    }
}

fn turn(view: &Map<String, Value>) -> Option<&Value> {
    view.get("turn")?.get("number")
}
/// None (send the full view) unless both are observations of the same turn.
pub(crate) fn changes(previous: &Value, next: &Value) -> Option<ViewChanges> {
    let (Value::Object(before), Value::Object(after)) = (previous, next) else {
        return None;
    };
    let (Some(Value::Object(old)), Some(Value::Object(new))) =
        (before.get("view"), after.get("view"))
    else {
        return None;
    };
    if turn(old).is_none() || turn(old) != turn(new) {
        return None;
    }
    let mut changes = ViewChanges::default();
    fields(before, after, "view", &mut changes.set, &mut changes.remove);
    let keyed = objects(old.get("objects"), new.get("objects"));
    let skip = if keyed.is_some() { "objects" } else { "" };
    fields(
        old,
        new,
        skip,
        &mut changes.view_set,
        &mut changes.view_remove,
    );
    if let Some((rows, removed, order)) = keyed {
        changes.objects = rows;
        changes.removed_objects = removed;
        changes.object_order = order;
    }
    Some(changes)
}
fn fields(
    before: &Map<String, Value>,
    after: &Map<String, Value>,
    skip: &str,
    set: &mut BTreeMap<String, Value>,
    remove: &mut Vec<String>,
) {
    for (key, value) in after {
        if key != skip && before.get(key) != Some(value) {
            set.insert(key.clone(), value.clone());
        }
    }
    remove.extend(
        before
            .keys()
            .filter(|key| *key != skip && !after.contains_key(*key))
            .cloned(),
    );
}
type ObjectChanges = (Vec<Value>, Vec<String>, Option<Vec<String>>);
/// Rows keyed by their unique handle; None when a row lacks one or repeats it.
fn objects(before: Option<&Value>, after: Option<&Value>) -> Option<ObjectChanges> {
    fn keyed(rows: &[Value]) -> Option<(Vec<&str>, BTreeMap<&str, &Value>)> {
        let order: Vec<&str> = rows
            .iter()
            .map(|row| row.get("handle")?.as_str())
            .collect::<Option<_>>()?;
        let map: BTreeMap<_, _> = order.iter().copied().zip(rows).collect();
        (map.len() == rows.len()).then_some((order, map))
    }
    let (Some(Value::Array(before)), Some(Value::Array(after))) = (before, after) else {
        return None;
    };
    let ((old_order, old), (new_order, new)) = (keyed(before)?, keyed(after)?);
    let rows = new_order
        .iter()
        .filter(|handle| old.get(*handle) != new.get(*handle))
        .map(|handle| new[handle].clone())
        .collect();
    let removed = old_order
        .iter()
        .filter(|handle| !new.contains_key(*handle))
        .map(|handle| handle.to_string())
        .collect();
    // Applying keeps surviving rows in place and appends new ones in order.
    let applied: Vec<&str> = old_order
        .iter()
        .filter(|handle| new.contains_key(*handle))
        .chain(new_order.iter().filter(|handle| !old.contains_key(*handle)))
        .copied()
        .collect();
    let order = (applied != new_order).then(|| new_order.iter().map(|h| h.to_string()).collect());
    Some((rows, removed, order))
}

/// Applies changes the way a client does (protocol.rs `ViewChanges`).
#[cfg(test)]
pub(crate) fn apply(base: &mut Value, changes: &ViewChanges) {
    let top = base.as_object_mut().unwrap();
    changes.remove.iter().for_each(|key| drop(top.remove(key)));
    top.extend(changes.set.clone());
    let view = top.get_mut("view").unwrap().as_object_mut().unwrap();
    changes
        .view_remove
        .iter()
        .for_each(|key| drop(view.remove(key)));
    view.extend(changes.view_set.clone());
    let rows = view.get_mut("objects").unwrap().as_array_mut().unwrap();
    rows.retain(|row| !changes.removed_objects.iter().any(|h| row["handle"] == **h));
    for row in &changes.objects {
        match rows.iter_mut().find(|old| old["handle"] == row["handle"]) {
            Some(old) => *old = row.clone(),
            None => rows.push(row.clone()),
        }
    }
    if let Some(order) = &changes.object_order {
        rows.sort_by_key(|row| order.iter().position(|h| row["handle"] == **h));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    #[test]
    fn a_live_full_view_carries_the_advance_events_and_its_resume_form_none() {
        let at = |turn: u32| json!({"view": {"viewer": 0, "turn": {"number": turn}}});
        let look = json!({"kind": "revealed", "player": 1, "from": {"zone": "hand", "owner": 1},
            "cards": ["oracle"], "looked": true});
        let events = vec![serde_json::from_value(look.clone()).unwrap()];
        let read = |text: &str| serde_json::from_str::<Value>(text).unwrap();
        let e = super::Encoded::view(Some(&at(1)), &at(2), &at(2).to_string(), "", Some(events));
        let (wire, latest) = e.map(|e| (read(&e.wire), read(&e.latest))).unwrap();
        assert!(wire["kind"] == "view_replaced" && wire["events"] == json!([look]));
        assert!(latest.get("events").is_none() && latest["observation"] == wire["observation"]);
        let none =
            super::Encoded::view(None, &at(2), &at(2).to_string(), "", Some(Vec::new())).unwrap();
        assert_eq!(read(&none.wire)["events"], json!([]));
        let unknown = super::Encoded::view(None, &at(2), &at(2).to_string(), "", None).unwrap();
        assert!(read(&unknown.wire).get("events").is_none());
    }
}
