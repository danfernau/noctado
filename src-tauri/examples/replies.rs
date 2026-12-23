//! Measures how well the model reads what happens after a to-do: settled by a later
//! message (settle-*.jsonl), promises and requests by the user (outgoing-*.jsonl).
//! cargo run --example replies -- <llama-server> <model.gguf> <file.jsonl> ...

use futures_util::StreamExt;
use noctado_lib::connectors::Message;
use noctado_lib::extract::{Existing, Found, Kind};
use noctado_lib::{llm::Llm, outgoing, settle};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    /// The other side; "me" for a mail by the user where nobody else matters.
    author: String,
    source: String,
    subject: String,
    context: String,
    body: String,
    sent: String,
    known: Vec<Known>,
    /// settle: ids that are done after the message.
    done: Option<Vec<i64>>,
    /// outgoing: what stays open.
    #[serde(default)]
    expect: Vec<Want>,
}
#[derive(Deserialize)]
struct Known {
    id: i64,
    title: String,
    kind: Kind,
}
#[derive(Deserialize)]
struct Want {
    kind: Kind,
    any: Vec<String>,
    due: Option<String>,
}

enum Answer {
    Settled(Vec<i64>),
    Found(Vec<Found>),
}

async fn ask(llm: &Llm, c: &Case) -> (Answer, String) {
    let sent = format!("{}T09:00:00Z", c.sent)
        .parse::<chrono::DateTime<chrono::Utc>>()
        .unwrap();
    let m = Message {
        source: c.source.clone(),
        author: if c.author == "me" {
            String::new()
        } else {
            c.author.clone()
        },
        subject: c.subject.clone(),
        context: c.context.clone(),
        body: c.body.clone(),
        sent_at: sent.timestamp(),
        mine: c.source != "teams" && (c.author == "me" || c.done.is_none()),
        ..Default::default()
    };
    let known: Vec<Existing> = c
        .known
        .iter()
        .map(|k| Existing {
            id: k.id,
            title: k.title.clone(),
            kind: k.kind,
        })
        .collect();
    let settles = c.done.is_some();
    let ((system, user), schema) = if settles {
        (settle::prompt(&m, &known), settle::schema(&known))
    } else {
        (outgoing::prompt(&m, &known), outgoing::schema(&known))
    };
    let raw = llm.complete(&system, &user, &schema).await.expect("reply");
    let answer = if settles {
        let got = settle::check(&raw, &m, &known).expect("json");
        Answer::Settled(got.into_iter().map(|s| s.id).collect())
    } else {
        Answer::Found(outgoing::check(&raw, &m, &known).expect("json"))
    };
    (answer, raw.split_whitespace().collect::<Vec<_>>().join(" "))
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [server, model, files @ ..] = a.as_slice() else {
        eprintln!("replies <llama-server> <model.gguf> <file.jsonl> ...");
        std::process::exit(2);
    };
    let read = |f: &String| std::fs::read_to_string(f).expect("file");
    let text: String = files.iter().map(read).collect();
    let cases: Vec<Case> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect();
    let llm = Llm::start(server.as_ref(), model.as_ref(), 4, |_| {})
        .await
        .expect("model");
    let start = std::time::Instant::now();
    let answers: Vec<_> = futures_util::stream::iter(cases.iter().map(|c| ask(&llm, c)))
        .buffered(4)
        .collect()
        .await;
    let took = start.elapsed().as_secs_f64();
    let (mut hit, mut wrong, mut missed, mut dates) = (0, 0, 0, 0);
    for (i, (c, (answer, raw))) in cases.iter().zip(answers).enumerate() {
        let before = (wrong, missed, dates);
        match answer {
            Answer::Settled(got) => {
                let want = c.done.as_deref().unwrap_or_default();
                hit += got.iter().filter(|id| want.contains(id)).count();
                wrong += got.iter().filter(|id| !want.contains(id)).count();
                missed += want.iter().filter(|id| !got.contains(id)).count();
            }
            Answer::Found(got) => {
                let mut open: Vec<&Want> = c.expect.iter().collect();
                for f in got {
                    let hay = format!("{} {}", f.title, f.quote).to_lowercase();
                    let fits =
                        |w: &&Want| w.kind == f.kind && w.any.iter().any(|k| hay.contains(&k[..]));
                    match open.iter().position(fits) {
                        Some(p) => {
                            hit += 1;
                            dates += usize::from(open.remove(p).due != f.due);
                        }
                        None => wrong += 1,
                    }
                }
                missed += open.len();
            }
        }
        for (word, n) in [
            ("FALSCH", wrong - before.0),
            ("FEHLT ", missed - before.1),
            ("DATUM ", dates - before.2),
        ] {
            if n > 0 {
                println!("{word} #{i:<2} {:?}\n          {raw}", c.body);
            }
        }
    }
    println!(
        "\n{} Nachrichten, {:.1} s/Nachricht\nRichtig: {hit}, falsch: {wrong}, übersehen: {missed}, Datum falsch: {dates}",
        cases.len(),
        took / cases.len() as f64
    );
    llm.stop().await;
}
