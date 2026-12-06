//! CR 115.3, 120.2, 120.4: one source dealing several damage clauses at
//! once ("N damage to any target and M damage to you"). Each clause is a
//! hit with its own amount; each distinct recipient is dealt the sum of
//! its hits as one damage event (CR 615.10, 616.1, 702.64b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{self, Node, Verb};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const GOBLIN_ARTILLERY: &str = record!("06db7444-0225-48c8-ab04-d69ff06e97b6");
const GRANGER_GUILDMAGE: &str = record!("0230fdda-d916-457e-9dfd-61783fcf4652");
const CHANDRAS_OUTRAGE: &str = record!("47437865-0032-4f47-b0ab-034cc841bb84");
const BASILISK_COLLAR: &str = record!("f5f4dd28-f4ae-4d39-b9b8-6ebfd63c93fe");
const STAR_OF_EXTINCTION: &str = record!("48220e6c-5752-46e0-9b7f-f0eef274d929");
const VOLCANIC_SPITE: &str = record!("10426070-2e6f-47a5-bc8d-16dcfb058b26");
const URZAS_ARMOR: &str = record!("e5fa232a-c8f2-4532-88bf-60d1223181b0");
const FOG_BANK: &str = record!("3a2bb47d-228d-499e-a34b-9e10d99e9b2c");
const JACE_BELEREN: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");

#[test]
fn per_part_damage_probe() {
    for raw in [
        GOBLIN_ARTILLERY,
        GRANGER_GUILDMAGE,
        CHANDRAS_OUTRAGE,
        BASILISK_COLLAR,
        STAR_OF_EXTINCTION,
        VOLCANIC_SPITE,
        URZAS_ARMOR,
        FOG_BANK,
        JACE_BELEREN,
    ] {
        match mtg_witness::compile_pinned(raw) {
            mtg_compiler::CompileResult::Lowered { definition } => {
                println!("{} LOWERED tiers={:?}", definition.name, kir::definition_tiers(&definition));
                println!("{}", serde_json::to_string(&definition.activated).unwrap());
                println!("{}", serde_json::to_string(&definition.spell).unwrap());
            }
            other => println!("REJECT {other:?}"),
        }
    }
    let _ = (Node::Seq(vec![]), std::marker::PhantomData::<Verb>);
}
