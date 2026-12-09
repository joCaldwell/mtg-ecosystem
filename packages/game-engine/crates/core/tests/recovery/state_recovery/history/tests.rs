use super::*;
use mtg_contracts::{canonical, digest};
use serde_json::{Value, json};
use std::{
    fmt,
    sync::atomic::{AtomicUsize, Ordering},
};

fn entry<T>(h: &History<T>, i: usize) -> &Arc<HistoryEntry<T>> {
    let c = i / CHUNK;
    if c < h.chunks.len() {
        &h.chunks[c][i % CHUNK]
    } else {
        &h.tail[i % CHUNK]
    }
}
fn check<T: Clone + Eq + fmt::Debug + Serialize + for<'de> Deserialize<'de>>(
    h: &History<T>,
    r: &[T],
) {
    assert_eq!(
        (h.len(), h.is_empty(), h.last()),
        (r.len(), r.is_empty(), r.last())
    );
    assert_eq!(h.iter().collect::<Vec<_>>(), r.iter().collect::<Vec<_>>());
    assert_eq!(
        h.iter().rev().collect::<Vec<_>>(),
        r.iter().rev().collect::<Vec<_>>()
    );
    assert_eq!(format!("{h:?}"), format!("{r:?}"));
    assert_eq!(
        serde_json::to_string(h).unwrap(),
        serde_json::to_string(r).unwrap()
    );
    let wire = canonical(&r).unwrap();
    assert_eq!(
        (canonical(h).unwrap(), digest(h).unwrap()),
        (wire.clone(), digest(&r).unwrap())
    );
    assert_eq!(&serde_json::from_str::<History<T>>(&wire).unwrap(), h);
    assert!(r.first().is_none_or(|f| h.contains(f)));
}
fn val(n: usize) -> Value {
    json!({"z": [format!("view{n}: 雪\n\u{0}\"\\"), -((n as i64) + 1)], "a": {"objects": [{"handle": format!("v0-o{n}"), "oracle": "private memory"}], "knowledge": ["bottom first", "bottom last"]}, "numericKeys": {"2": n, "100": n, "11": n}})
}

#[test]
fn complete_arrays_match_vec_oracle_and_canonical_memos_invalidate() {
    let (mut orig, mut r) = (History::default(), vec![]);
    for len in 0..=132 {
        check(&orig, &r);
        let (mut br, mut bref) = (orig.clone(), r.clone());
        assert!(br == orig && (0..len).all(|i| Arc::ptr_eq(entry(&br, i), entry(&orig, i))));
        br.push(val(len + 1000));
        bref.push(val(len + 1000));
        check(&br, &bref);
        if len > 0 {
            let idx = len / 2;
            (br[idx], bref[idx]) = (val(len + 2000), val(len + 2000));
            assert!((0..len).all(|i| Arc::ptr_eq(entry(&br, i), entry(&orig, i)) == (i != idx)));
            check(&br, &bref);
        }
        check(&orig, &r);
        br.clear();
        check(&br, &[]);
        check(&orig, &r);
        orig.push(val(len));
        r.push(val(len));
    }

    let mut memo = History::default();
    for i in 0..97 {
        memo.push(val(i));
        memo.canonical_entry_bytes(i).unwrap();
    }
    let owire = canonical(&memo).unwrap();
    for idx in [0, 31, 32, 63, 64, 95, 96] {
        let mut br = memo.clone();
        let old = memo.canonical_entry_bytes(idx).unwrap().to_vec();
        assert!(entry(&br, idx).canonical.get().is_some());
        br[idx] = val(idx + 1000);
        assert!(entry(&br, idx).canonical.get().is_none());
        assert_ne!(br.canonical_entry_bytes(idx).unwrap(), old);
        let m_bytes = memo.canonical_entry_bytes(idx).unwrap();
        assert_eq!(
            (m_bytes, Arc::strong_count(entry(&br, idx))),
            (old.as_slice(), 1)
        );
        br[idx] = val(idx + 2000);
        assert!(entry(&br, idx).canonical.get().is_none());
        let exp2 = canonical(&val(idx + 2000)).unwrap();
        assert_eq!(br.canonical_entry_bytes(idx).unwrap(), exp2.as_bytes());
        let wire = canonical(&br).unwrap();
        assert_eq!(wire, canonical(&br.iter().collect::<Vec<_>>()).unwrap());
        let rest: History<Value> = j(&wire);
        assert!(rest == br && entry(&rest, idx).canonical.get().is_none());
        assert_eq!(
            rest.canonical_entry_bytes(idx).unwrap(),
            br.canonical_entry_bytes(idx).unwrap()
        );
        assert_eq!(canonical(&memo).unwrap(), owire);
    }
    let mut uniq = History::default();
    uniq.push(val(0));
    uniq.canonical_entry_bytes(0).unwrap();
    uniq[0]["z"][0] = "unique 雪\u{0}\n".into();
    assert!(entry(&uniq, 0).canonical.get().is_none());
    assert_eq!(
        uniq.canonical_entry_bytes(0).unwrap(),
        canonical(&uniq[0]).unwrap().as_bytes()
    );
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
    let mut orig: History<Counted> = History::default();
    for len in 0..=132 {
        clones.store(0, Ordering::Relaxed);
        let fork = orig.clone();
        assert_eq!((clones.load(Ordering::Relaxed), fork.len()), (0, len));
        let tail: Vec<_> = orig.iter().skip(len / CHUNK * CHUNK).cloned().collect();
        assert_eq!(clones.load(Ordering::Relaxed), len % CHUNK);
        drop(tail);
        if len > 0 {
            for idx in [0, len / 2, len - 1] {
                clones.store(0, Ordering::Relaxed);
                let mut br = orig.clone();
                br[idx].value = usize::MAX;
                let got = (
                    clones.load(Ordering::Relaxed),
                    orig[idx].value,
                    fork[idx].value,
                );
                assert_eq!(got, (1, idx, idx));
                assert!(
                    (0..len).all(|i| Arc::ptr_eq(entry(&br, i), entry(&orig, i)) == (i != idx))
                );
                br[idx].value = usize::MAX - 1;
                assert_eq!(clones.load(Ordering::Relaxed), 1);
            }
        }
        orig.push(Counted {
            value: len,
            clones: clones.clone(),
        });
    }
}
