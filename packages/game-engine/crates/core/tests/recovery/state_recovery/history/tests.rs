use super::*;
use mtg_contracts::{canonical, digest};
use serde_json::{Value, json};
use std::{
    fmt,
    sync::atomic::{AtomicUsize, Ordering},
};

fn entry<T>(history: &History<T>, index: usize) -> &Arc<HistoryEntry<T>> {
    let chunk = index / CHUNK;
    if chunk < history.chunks.len() {
        &history.chunks[chunk][index % CHUNK]
    } else {
        &history.tail[index % CHUNK]
    }
}
fn check<T>(history: &History<T>, reference: &[T])
where
    T: Clone + Eq + fmt::Debug + Serialize + for<'de> Deserialize<'de>,
{
    assert_eq!(history.len(), reference.len());
    assert_eq!(history.is_empty(), reference.is_empty());
    assert_eq!(history.last(), reference.last());
    assert_eq!(
        history.iter().collect::<Vec<_>>(),
        reference.iter().collect::<Vec<_>>()
    );
    assert_eq!(
        history.iter().rev().collect::<Vec<_>>(),
        reference.iter().rev().collect::<Vec<_>>()
    );
    assert_eq!(format!("{history:?}"), format!("{reference:?}"));
    assert_eq!(
        serde_json::to_string(history).unwrap(),
        serde_json::to_string(reference).unwrap()
    );
    assert_eq!(canonical(history).unwrap(), canonical(&reference).unwrap());
    assert_eq!(digest(history).unwrap(), digest(&reference).unwrap());
    let restored: History<T> = serde_json::from_str(&canonical(&reference).unwrap()).unwrap();
    assert_eq!(&restored, history);
    if let Some(first) = reference.first() {
        assert!(history.contains(first));
    }
}
fn value(n: usize) -> Value {
    json!({
        "z": [format!("view{n}: 雪\n\u{0}\"\\"), -((n as i64) + 1)],
        "a": {"objects": [{"handle": format!("v0-o{n}"), "oracle": "private memory"}],
              "knowledge": ["bottom first", "bottom last"]},
        "numericKeys": {"2": n, "100": n, "11": n}
    })
}
#[test]
fn complete_arrays_match_vec_oracle_across_every_chunk_edge_and_branch() {
    let mut original = History::default();
    let mut reference = vec![];
    for len in 0..=132 {
        check(&original, &reference);
        let mut branch = original.clone();
        let mut branch_reference = reference.clone();
        assert_eq!(branch, original);
        for i in 0..len {
            assert!(Arc::ptr_eq(entry(&branch, i), entry(&original, i)));
        }
        branch.push(value(len + 1000));
        branch_reference.push(value(len + 1000));
        check(&branch, &branch_reference);
        if len > 0 {
            let index = len / 2;
            branch[index] = value(len + 2000);
            branch_reference[index] = value(len + 2000);
            for i in 0..len {
                assert_eq!(
                    Arc::ptr_eq(entry(&branch, i), entry(&original, i)),
                    i != index
                );
            }
            check(&branch, &branch_reference);
        }
        check(&original, &reference);
        branch.clear();
        check(&branch, &[]);
        check(&original, &reference);
        original.push(value(len));
        reference.push(value(len));
    }
}

struct Counted {
    value: usize,
    clones: Arc<AtomicUsize>,
}
impl Clone for Counted {
    fn clone(&self) -> Self {
        self.clones.fetch_add(1, Ordering::Relaxed);
        Self {
            value: self.value,
            clones: self.clones.clone(),
        }
    }
}
#[test]
fn forks_clone_no_entries_and_mutation_copies_only_the_selected_shared_entry() {
    let clones = Arc::new(AtomicUsize::new(0));
    let mut original: History<Counted> = History::default();
    for len in 0..=132 {
        clones.store(0, Ordering::Relaxed);
        let fork = original.clone();
        assert_eq!(clones.load(Ordering::Relaxed), 0, "fork length {len}");
        assert_eq!(fork.len(), len);
        // Explicitly contrast the former deep-cloned tail representation.
        let former_tail: Vec<_> = original.iter().skip(len / CHUNK * CHUNK).cloned().collect();
        assert_eq!(clones.load(Ordering::Relaxed), len % CHUNK);
        drop(former_tail);
        if len > 0 {
            for index in [0, len / 2, len - 1] {
                clones.store(0, Ordering::Relaxed);
                let mut branch = original.clone();
                branch[index].value = usize::MAX;
                assert_eq!(
                    clones.load(Ordering::Relaxed),
                    1,
                    "mutating {index} of {len}"
                );
                assert_eq!(original[index].value, index);
                assert_eq!(fork[index].value, index);
                for i in 0..len {
                    assert_eq!(
                        Arc::ptr_eq(entry(&branch, i), entry(&original, i)),
                        i != index
                    );
                }
                // Its entry is now unique; editing it again performs no clone.
                branch[index].value = usize::MAX - 1;
                assert_eq!(clones.load(Ordering::Relaxed), 1);
            }
        }
        original.push(Counted {
            value: len,
            clones: clones.clone(),
        });
    }
}

#[test]
fn canonical_memos_invalidate_on_both_shared_and_unique_mutation_without_wire_changes() {
    let mut original = History::default();
    for index in 0..97 {
        original.push(value(index));
        original.canonical_entry_bytes(index).unwrap();
    }
    let original_wire = canonical(&original).unwrap();
    for index in [0, 31, 32, 63, 64, 95, 96] {
        let mut branch = original.clone();
        let old = original.canonical_entry_bytes(index).unwrap().to_vec();
        assert!(entry(&branch, index).canonical.get().is_some());
        branch[index] = value(index + 1000);
        assert!(entry(&branch, index).canonical.get().is_none());
        assert_ne!(branch.canonical_entry_bytes(index).unwrap(), old);
        assert_eq!(original.canonical_entry_bytes(index).unwrap(), old);
        // After COW this entry is unique. A second mutable borrow MUST evict
        // the warm memo even though Arc::make_mut no longer clones anything.
        assert_eq!(Arc::strong_count(entry(&branch, index)), 1);
        branch[index] = value(index + 2000);
        assert!(entry(&branch, index).canonical.get().is_none());
        assert_eq!(
            branch.canonical_entry_bytes(index).unwrap(),
            canonical(&value(index + 2000)).unwrap().as_bytes()
        );
        let entries: Vec<_> = branch.iter().collect();
        assert_eq!(canonical(&branch).unwrap(), canonical(&entries).unwrap());
        let restored: History<Value> = serde_json::from_str(&canonical(&branch).unwrap()).unwrap();
        assert_eq!(restored, branch);
        assert!(
            entry(&restored, index).canonical.get().is_none(),
            "derived bytes must never enter serde"
        );
        assert_eq!(
            restored.canonical_entry_bytes(index).unwrap(),
            branch.canonical_entry_bytes(index).unwrap()
        );
        assert_eq!(canonical(&original).unwrap(), original_wire);
    }
    let mut unique = History::default();
    unique.push(value(0));
    unique.canonical_entry_bytes(0).unwrap();
    unique[0]["z"][0] = "unique 雪\u{0}\n".into();
    assert!(entry(&unique, 0).canonical.get().is_none());
    assert_eq!(
        unique.canonical_entry_bytes(0).unwrap(),
        canonical(&unique[0]).unwrap().as_bytes()
    );
}
