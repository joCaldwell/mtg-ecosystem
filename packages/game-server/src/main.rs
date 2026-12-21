// Keep main.rs generic-free so release builds do not re-monomorphize Catalog
// deserialization and axum/tokio handlers a second time in the binary crate.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    mtg_server::cli::run()
}
