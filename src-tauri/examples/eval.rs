//! Measures the prompt and model against labelled messages, with the app's own code.
//! cargo run --example eval -- <llama-server> <model.gguf> <messages.jsonl>

use futures_util::StreamExt;
use noctado_lib::{connectors::Message, extract, llm::Llm};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    author: String,
    #[serde(default)]
    subject: String,
    /// "teams" for chats, with earlier lines as context. "typed" for the user's own notes.
    #[serde(default)]
    source: String,
    #[serde(default)]
    context: String,
    body: String,
    /// ISO date the message was sent.
    sent: String,
    expect: Vec<Want>,
}

#[derive(Deserialize)]
struct Want {
    /// Any of these, lowercase, must appear in title or quote.
    any: Vec<String>,
    due: Option<String>,
    /// "week" etc. if the task comes back.
    repeat: Option<String>,
    /// "HH:MM"
    time: Option<String>,
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [server, model, file] = a.as_slice() else {
        eprintln!("eval <llama-server> <model.gguf> <messages.jsonl>");
        std::process::exit(2);
    };
    let text = std::fs::read_to_string(file).expect("messages");
    let cases: Vec<Case> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect();
    let llm = Llm::start(server.as_ref(), model.as_ref(), 4, |_| {})
        .await
        .expect("model");
    let (mut regular, mut rhythm_wrong, mut time_wrong) = (0, 0, 0);
    let (mut hit, mut wrong, mut missed, mut due_ok, mut dropped) = (0, 0, 0, 0, 0);
    let start = std::time::Instant::now();

    let llm_ref = &llm;
    let answers: Vec<_> =
        futures_util::stream::iter(cases.iter().enumerate().map(|(i, c)| async move {
            let sent = format!("{}T09:00:00Z", c.sent)
                .parse::<chrono::DateTime<chrono::Utc>>()
                .unwrap();
            let m = Message {
                source: c.source.clone(),
                context: c.context.clone(),
                external_id: i.to_string(),
                thread_id: String::new(),
                author: c.author.clone(),
                subject: c.subject.clone(),
                body: extract::strip_history(&c.body),
                url: String::new(),
                sent_at: sent.timestamp(),
                bulk: false,
                mine: false,
            };
            let own = c.source == "typed";
            let ((system, user), schema) = if own {
                (extract::own_prompt(&m), extract::own_schema())
            } else {
                (extract::prompt(&m, "Daniel", &[]), extract::schema(&m, &[]))
            };
            let raw = llm_ref
                .complete(&system, &user, &schema)
                .await
                .expect("reply");
            let found = if own {
                extract::own_check(&raw, &m)
            } else {
                extract::check(&raw, &m, &[])
            };
            let found = found.expect("json");
            (raw, m, found)
        }))
        .buffered(4)
        .collect()
        .await;
    let took = start.elapsed().as_secs_f64();

    for (i, (c, (raw, _, found))) in cases.iter().zip(&answers).enumerate() {
        let claimed = serde_json::from_str::<serde_json::Value>(raw).unwrap()["todos"]
            .as_array()
            .map_or(0, Vec::len);
        dropped += claimed - found.len();

        let mut open: Vec<&Want> = c.expect.iter().collect();
        for f in found {
            let hay = format!("{} {}", f.title, f.quote).to_lowercase();
            match open
                .iter()
                .position(|w| w.any.iter().any(|k| hay.contains(k.as_str())))
            {
                Some(p) => {
                    let w = open.remove(p);
                    hit += 1;
                    let every = f.every.map(|e| e.as_str());
                    regular += usize::from(w.repeat.is_some());
                    if every != w.repeat.as_deref() {
                        rhythm_wrong += 1;
                        println!(
                            "RHYTHMUS #{i:<2} {}: {every:?} statt {:?}, Worte {:?}",
                            f.title, w.repeat, f.repeat
                        );
                    }
                    if w.time.is_some() && f.time != w.time {
                        time_wrong += 1;
                        println!(
                            "ZEIT   #{i:<2} {}: {:?} statt {:?}",
                            f.title, f.time, w.time
                        );
                    }
                    if w.due == f.due {
                        due_ok += 1;
                        println!(
                            "ok     #{i:<2} {} [{}]",
                            f.title,
                            f.due.as_deref().unwrap_or("-")
                        );
                    } else {
                        println!("DATUM  #{i:<2} {}: {:?} statt {:?}", f.title, f.due, w.due);
                    }
                }
                None => {
                    wrong += 1;
                    println!("FALSCH #{i:<2} {} <- {:?}", f.title, f.quote);
                }
            }
        }
        for w in open {
            missed += 1;
            println!("FEHLT  #{i:<2} {:?}", w.any);
        }
    }
    let pct = |a: usize, b: usize| {
        if b == 0 {
            100.0
        } else {
            100.0 * a as f64 / b as f64
        }
    };
    println!(
        "\n{} Nachrichten, {:.1} s/Nachricht\nVorschläge korrekt: {:.0} % ({hit}/{})\n\
         To-dos gefunden:    {:.0} % ({hit}/{})\nDatum korrekt:      {:.0} % ({due_ok}/{hit})\n\
         Ohne Beleg verworfen: {dropped}",
        cases.len(),
        took / cases.len() as f64,
        pct(hit, hit + wrong),
        hit + wrong,
        pct(hit, hit + missed),
        hit + missed,
        pct(due_ok, hit),
    );
    println!(
        "Rhythmus falsch:    {rhythm_wrong} von {hit}, davon {regular} regelmäßig. Uhrzeit falsch: {time_wrong}"
    );
    llm.stop().await;
}
