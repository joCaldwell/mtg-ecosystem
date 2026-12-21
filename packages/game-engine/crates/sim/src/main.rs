// Keep main.rs generic-free so release builds do not re-monomorphize Catalog
// and compiler serde paths a second time in the binary crate.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    mtg_sim::cli::run()
}
