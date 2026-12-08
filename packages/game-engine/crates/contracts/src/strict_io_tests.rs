use super::*;
use std::io::Cursor;

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    text: String,
    nested: Nested,
}
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Nested {
    quantity: Quantity,
}
const GOOD: &str = r#"{"text":"☃🧪\n\"\\","nested":{"quantity":"-7"}}"#;

struct Fragmented {
    cursor: Cursor<Vec<u8>>,
    width: usize,
    interrupted: bool,
    fail_after: Option<u64>,
    fail_position: bool,
    fail_rewind: bool,
    change_to: Option<Vec<u8>>,
}
impl Fragmented {
    fn new(bytes: &[u8], width: usize) -> Self {
        Self {
            cursor: Cursor::new(bytes.to_vec()),
            width,
            interrupted: false,
            fail_after: None,
            fail_position: false,
            fail_rewind: false,
            change_to: None,
        }
    }
}
impl Read for Fragmented {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        assert!(buffer.len() <= BUFFER, "no unbounded input buffering");
        if self.interrupted {
            self.interrupted = false;
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.fail_after.is_some_and(|n| self.cursor.position() >= n) {
            return Err(io::Error::other("injected read failure"));
        }
        let count = buffer.len().min(self.width);
        self.cursor.read(&mut buffer[..count])
    }
}
impl Seek for Fragmented {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        if self.fail_position && matches!(position, SeekFrom::Current(_)) {
            return Err(io::Error::other("injected position failure"));
        }
        if matches!(position, SeekFrom::Start(_)) {
            if self.fail_rewind {
                return Err(io::Error::other("injected rewind failure"));
            }
            if let Some(replacement) = self.change_to.take() {
                self.cursor = Cursor::new(replacement);
            }
        }
        self.cursor.seek(position)
    }
}

#[test]
fn strict_seekable_matches_original_typed_reader_at_every_fragment_and_nonzero_offset() {
    let expected: Row = strict_read(GOOD).unwrap();
    for width in [1, 2, 3, 7, 63, 64, BUFFER] {
        let mut source = Fragmented::new(format!("prefix{GOOD} \n\t").as_bytes(), width);
        source.cursor.set_position(6);
        source.interrupted = true;
        assert_eq!(
            strict_read_seekable::<Row, _>(&mut source).unwrap(),
            expected
        );
        assert_eq!(
            source.cursor.position(),
            source.cursor.get_ref().len() as u64
        );
    }
    let bytes = format!("{GOOD} \n\t").into_bytes();
    let (_, proof) =
        strict_read_seekable_verified::<Row, _>(&mut Cursor::new(&bytes), bytes.len() as u64)
            .unwrap();
    assert_eq!(proof.bytes, bytes.len() as u64);
    assert_eq!(proof.sha256, sha256(&bytes));
}

#[test]
fn strict_seekable_rejects_original_unknown_duplicate_nested_trailing_and_truncated_inputs() {
    let cases = [
        r#"{"text":"a","text":"b","nested":{"quantity":"1"}}"#,
        r#"{"text":"a","\u0074ext":"b","nested":{"quantity":"1"}}"#,
        r#"{"text":"a","nested":{"quantity":"1","quantity":"2"}}"#,
        r#"{"text":"a","nested":{"quantity":"1"},"extra":0}"#,
        r#"{"text":"a","nested":{"quantity":"1","extra":0}}"#,
        r#"{"text":"a","nested":{"quantity":"01"}}"#,
        r#"{"text":"a","nested":{"quantity":"1"}} {}"#,
        r#"{"text":"a","nested":{"quantity":"1"}} trailing"#,
    ];
    for raw in cases {
        assert!(strict_read::<Row>(raw).is_err(), "old reader: {raw}");
        assert!(
            strict_read_seekable::<Row, _>(&mut Fragmented::new(raw.as_bytes(), 1)).is_err(),
            "new reader: {raw}"
        );
    }
    for end in 0..GOOD.len() {
        assert!(strict_read_seekable::<Row, _>(&mut Cursor::new(&GOOD.as_bytes()[..end])).is_err());
    }
    assert!(strict_read_seekable::<Row, _>(&mut Cursor::new([0xff, 0xfe])).is_err());
    // Discard-only scan also sees nested duplicates in tagged/otherwise ignored
    // shapes; it must reject before typed serde could discard an extra field.
    assert!(
        strict_read_seekable::<serde_json::Value, _>(&mut Cursor::new(
            br#"{"kind":"pass","ignored":{"x":1,"x":2}}"#
        ))
        .is_err()
    );
}
