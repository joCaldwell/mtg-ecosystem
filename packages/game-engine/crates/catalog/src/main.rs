fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "build-id")]
    let build_id = Some(mtg_build_id::fields().0);
    #[cfg(not(feature = "build-id"))]
    let build_id = None;
    if let Err(error) = mtg_catalog::run(build_id, &args) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
