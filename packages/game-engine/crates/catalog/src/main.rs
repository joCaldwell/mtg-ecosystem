fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let build_id = mtg_build_id::fields().0;
    if let Err(error) = mtg_catalog::run(build_id, &args) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
