use mtg_contracts::{
    Quantity, STRICT_IO_BUFFER as BUFFER, sha256, strict_read, strict_read_seekable,
    strict_read_seekable_verified,
};
use serde::Deserialize;
use std::io::{self, Cursor, Read, Seek, SeekFrom};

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

struct Frag(Cursor<Vec<u8>>, usize, bool);
impl Read for Frag {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        assert!(buf.len() <= BUFFER);
        if std::mem::take(&mut self.2) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let n = buf.len().min(self.1);
        self.0.read(&mut buf[..n])
    }
}
impl Seek for Frag {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.0.seek(pos)
    }
}

#[test]
fn strict_seekable_reads_fragments_and_rejects_malformed_inputs() {
    let want: Row = strict_read(GOOD).unwrap();
    for w in [1, 64, BUFFER] {
        let mut s = Frag(
            Cursor::new(format!("prefix{GOOD} \n\t").into_bytes()),
            w,
            true,
        );
        s.0.set_position(6);
        assert!(
            strict_read_seekable::<Row, _>(&mut s).unwrap() == want
                && s.0.position() == s.0.get_ref().len() as u64
        );
    }
    let bytes = format!("{GOOD} \n\t").into_bytes();
    let (_, pr) =
        strict_read_seekable_verified::<Row, _>(&mut Cursor::new(&bytes), bytes.len() as u64)
            .unwrap();
    assert!(pr.bytes == bytes.len() as u64 && pr.sha256 == sha256(&bytes));
    const BAD: &str = "{\"text\":\"a\",\"text\":\"b\",\"nested\":{\"quantity\":\"1\"}}\n{\"text\":\"a\",\"\\u0074ext\":\"b\",\"nested\":{\"quantity\":\"1\"}}\n{\"text\":\"a\",\"nested\":{\"quantity\":\"1\",\"quantity\":\"2\"}}\n{\"text\":\"a\",\"nested\":{\"quantity\":\"1\"},\"extra\":0}\n{\"text\":\"a\",\"nested\":{\"quantity\":\"01\"}}\n{\"text\":\"a\",\"nested\":{\"quantity\":\"1\"}} {}";
    for raw in BAD.lines() {
        assert!(
            strict_read::<Row>(raw).is_err()
                && strict_read_seekable::<Row, _>(&mut Frag(Cursor::new(raw.into()), 1, false))
                    .is_err()
        );
    }
    for end in [0, GOOD.len() / 2, GOOD.len() - 1] {
        assert!(strict_read_seekable::<Row, _>(&mut Cursor::new(&GOOD.as_bytes()[..end])).is_err());
    }
    assert!(strict_read_seekable::<Row, _>(&mut Cursor::new([0xff, 0xfe])).is_err());
    assert!(
        strict_read_seekable::<serde_json::Value, _>(&mut Cursor::new(
            br#"{"kind":"pass","ignored":{"x":1,"x":2}}"#
        ))
        .is_err()
    );
}
