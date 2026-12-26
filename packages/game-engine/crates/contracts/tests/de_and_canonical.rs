//! Table tests for `#[mtg_de::via_value]` runtime edge cases and `canonical_string`
//! parity with `serde_json::to_value`.
use mtg_contracts::canonical_into;
use serde::Deserialize;
use serde::ser::{Serialize, SerializeStruct, Serializer};

fn canonical_string<T: Serialize + ?Sized>(value: &T) -> Result<String, String> {
    let mut bytes = Vec::new();
    canonical_into(value, &mut bytes)?;
    Ok(String::from_utf8(bytes).unwrap())
}

#[derive(Debug, PartialEq, Deserialize)]
struct WrappedOption(Option<u8>);

#[mtg_de::via_value]
#[derive(Debug, PartialEq, Deserialize)]
struct MissingFieldCases {
    opt: Option<u8>,
    wrapped: WrappedOption,
}

#[mtg_de::via_value]
#[derive(Debug, PartialEq, Deserialize)]
#[serde(default)]
struct ContainerDefaultCases {
    a: u8,
    #[serde(default)]
    b: u8,
}

impl Default for ContainerDefaultCases {
    fn default() -> Self {
        Self { a: 7, b: 9 }
    }
}

#[test]
fn via_value_and_canonical_edge_cases() {
    // Missing newtype over Option must be refused (matches serde's MissingFieldDeserializer),
    // while bare Option<u8> defaults to None.
    assert!(serde_json::from_str::<MissingFieldCases>(r#"{"opt":1}"#).is_err());
    assert_eq!(
        serde_json::from_str::<MissingFieldCases>(r#"{"wrapped":null}"#).unwrap(),
        MissingFieldCases {
            opt: None,
            wrapped: WrappedOption(None),
        }
    );

    // Container #[serde(default)] uses Self::default() for fields without field-level #[serde(default)],
    // and Field::default() for fields with field-level #[serde(default)].
    assert_eq!(
        serde_json::from_str::<ContainerDefaultCases>(r#"{}"#).unwrap(),
        ContainerDefaultCases { a: 7, b: 0 }
    );

    // Canonical writer matches serde_json::to_value for f32 widening, 128-bit range, and raw Number.
    let f32_ref = serde_json::to_string(&serde_json::to_value(0.1_f32).unwrap()).unwrap();
    assert_eq!(canonical_string(&0.1_f32).unwrap(), f32_ref);
    assert_eq!(canonical_string(&f32::NAN).unwrap(), "null");

    assert!(canonical_string(&u128::MAX).is_err());
    assert!(canonical_string(&i128::MIN).is_err());
    assert_eq!(
        canonical_string(&(u64::MAX as u128)).unwrap(),
        u64::MAX.to_string()
    );
    assert_eq!(
        canonical_string(&(i64::MIN as i128)).unwrap(),
        i64::MIN.to_string()
    );

    struct RawNum(&'static str);
    impl Serialize for RawNum {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            let mut st = s.serialize_struct("$serde_json::private::Number", 1)?;
            st.serialize_field("$serde_json::private::Number", self.0)?;
            st.end()
        }
    }
    assert_eq!(canonical_string(&RawNum("1\n2")).unwrap(), "1\n2");
}
