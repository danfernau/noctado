//! Measures whether the model recognises the same task in other words.
//! cargo run --example duplicates -- <llama-server> <model.gguf> <duplicates.json>

use futures_util::StreamExt;
use noctado_lib::{llm::Llm, same};
use serde::Deserialize;

#[derive(Deserialize)]
struct File {
    list: Vec<same::Entry>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    new: same::Entry,
    same: Option<i64>,
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [server, model, file] = a.as_slice() else {
        eprintln!("duplicates <llama-server> <model.gguf> <duplicates.json>");
        std::process::exit(2);
    };
    let text = std::fs::read_to_string(file).expect("file");
    let File { list, cases } = serde_json::from_str(&text).expect("json");
    let llm = Llm::start(server.as_ref(), model.as_ref(), 4, |_| {})
        .await
        .expect("model");
    let (mut found, mut missed, mut swallowed) = (0, 0, 0);
    let start = std::time::Instant::now();
    let (llm_ref, list) = (&llm, &list);
    let answers: Vec<_> = futures_util::stream::iter(cases.iter().map(|c| async move {
        let near = same::candidates(&c.new, list);
        let (system, user) = same::prompt(&c.new, &near);
        let raw = llm_ref
            .complete(&system, &user, &same::schema(&near))
            .await
            .expect("reply");
        (same::check(&raw, &c.new, &near), raw)
    }))
    .buffered(4)
    .collect()
    .await;
    for (c, (got, raw)) in cases.iter().zip(answers) {
        let raw = raw.split_whitespace().collect::<String>();
        let word = match (c.same, got) {
            (a, b) if a == b => {
                found += usize::from(a.is_some());
                continue;
            }
            (Some(_), None) => {
                missed += 1;
                "DOPPELT    "
            }
            _ => {
                swallowed += 1;
                "VERSCHLUCKT"
            }
        };
        println!("{word} {}: {raw}", c.new.title);
    }
    println!(
        "\n{} Fälle, {:.1} s/Fall\nDoppelte erkannt: {found}/{}\nFälschlich zusammengelegt: {swallowed}/{}",
        cases.len(),
        start.elapsed().as_secs_f64() / cases.len() as f64,
        found + missed,
        cases.len() - found - missed,
    );
    llm.stop().await;
}
