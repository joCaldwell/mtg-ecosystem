use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

#[test]
fn diag() {
    for raw in [
        record!("24227761-b50e-4b9e-93a2-e82d053b3e3d"),
        record!("cb7baa46-7963-4d45-9a6e-e3c34db3c0e6"),
        record!("5d2a9859-1353-4431-9343-f5999450acd1"),
        record!("8f2c8498-5b10-4ec7-8678-598c90987556"),
        record!("89c5dec1-cefe-4ce3-a9df-b5cb9fa73b35"),
        record!("6697fe5b-90ac-4321-aa2f-cdc6ec283cb4"),
        record!("380429d5-82db-449c-b9b9-3e82ab987972"),
        record!("dcd12cb6-6920-4bff-af73-104ad32f7d59"),
    ] {
        let r = mtg_witness::compile_pinned(raw);
        let s = format!("{r:?}");
        eprintln!("DIAG {}", &s[..s.len().min(400)]);
    }
    let _ = PlayerId(0);
}
