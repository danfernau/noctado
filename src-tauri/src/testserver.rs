//! Tiny HTTP server for tests: answers requests in order from a script.

use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub struct TestServer {
    pub base: String,
    /// Raw requests as received.
    pub seen: Arc<Mutex<Vec<String>>>,
}

pub type Reply = (u16, &'static str, String);

/// `{base}` in a reply body becomes the server's own address.
pub async fn serve(replies: Vec<Reply>) -> TestServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (log, own) = (seen.clone(), base.clone());
    tokio::spawn(async move {
        for (status, headers, body) in replies {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut req = Vec::new();
            let mut buf = [0; 4096];
            loop {
                let n = s.read(&mut buf).await.unwrap();
                req.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&req).to_string();
                let Some((head, rest)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let len = head
                    .lines()
                    .find_map(|l| {
                        l.to_lowercase()
                            .strip_prefix("content-length: ")?
                            .parse()
                            .ok()
                    })
                    .unwrap_or(0);
                if n == 0 || rest.len() >= len {
                    log.lock().unwrap().push(text);
                    break;
                }
            }
            let body = body.replace("{base}", &own);
            let out = format!(
                "HTTP/1.1 {status} X\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(out.as_bytes()).await.unwrap();
        }
    });
    TestServer { base, seen }
}
