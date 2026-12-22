fn main() {
    // Used by scripts/update.sh to see whether macOS lets this build run.
    if std::env::args().any(|a| a == "--version") {
        println!("Nox {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    nox_lib::run();
}
