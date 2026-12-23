//! Turns the user's decisions into cases for `eval`, on this Mac only. The file holds real
//! messages: keep it out of Git, as eval/real.jsonl is.
//! cargo run --example export -- <noctado.db> ../eval/real.jsonl

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [db, file] = a.as_slice() else {
        eprintln!("export <noctado.db> <cases.jsonl>");
        std::process::exit(2);
    };
    let cases = noctado_lib::db::Db::read_only(db.as_ref())?.cases()?;
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(file)?;
    for c in &cases {
        writeln!(out, "{c}")?;
    }
    println!("{} Nachrichten in {file}", cases.len());
    Ok(())
}
