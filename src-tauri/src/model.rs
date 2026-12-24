//! Downloads the language model once, resumable and verified.

use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use reqwest::{Client, StatusCode, header::RANGE};
use sha2::{Digest, Sha256};
use tokio::fs::{self, File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::{Error, Result};

pub struct Model {
    pub file: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// Apache-2.0. Pinned to one revision so the checksum stays valid.
pub const QWEN_4B: Model = Model {
    file: "qwen3.5-4b-q4_k_m.gguf",
    url: "https://huggingface.co/ggml-org/Qwen3.5-4B-GGUF/resolve/8d43d974efc48399cb58957ad49c8b26bf5a109c/Qwen3.5-4B-Q4_K_M.gguf",
    sha256: "217002fa8008ef4fc6d548353a3aebef055a96e6ff8e0e2c0953ef8254a89c14",
    size: 3_032_091_584,
};

/// The final name only ever exists for a verified file.
pub fn installed(dir: &Path, m: &Model) -> Option<PathBuf> {
    let path = dir.join(m.file);
    path.is_file().then_some(path)
}

pub async fn download(
    dir: &Path,
    m: &Model,
    url: &str,
    mut progress: impl FnMut(u64),
) -> Result<PathBuf> {
    fs::create_dir_all(dir).await?;
    let part = dir.join(format!("{}.part", m.file));
    let mut hash = Sha256::new();
    let mut have = 0;

    if let Ok(mut f) = File::open(&part).await {
        let mut buf = vec![0; 1 << 20];
        loop {
            let n = f.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            have += n as u64;
        }
    }
    if have < m.size {
        let http = Client::builder()
            .read_timeout(std::time::Duration::from_secs(60))
            .build()?;
        let res = http
            .get(url)
            .header(RANGE, format!("bytes={have}-"))
            .send()
            .await?;
        let res = res.error_for_status()?;
        let resumed = res.status() == StatusCode::PARTIAL_CONTENT;
        if !resumed {
            hash = Sha256::new();
            have = 0;
        }
        let mut f = OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(&part)
            .await?;
        let mut body = res.bytes_stream();
        while let Some(chunk) = body.next().await {
            let chunk = chunk?;
            f.write_all(&chunk).await?;
            hash.update(&chunk);
            have += chunk.len() as u64;
            progress(have);
        }
        f.sync_all().await?;
    }
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != m.sha256 {
        fs::remove_file(&part).await?;
        return Err(Error::other(crate::i18n::t(
            "Modell ist beschädigt angekommen, bitte erneut laden.",
            "The model arrived damaged, please load it again.",
        )));
    }
    let path = dir.join(m.file);
    fs::rename(&part, &path).await?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::serve;

    const HELLO: Model = Model {
        file: "m",
        url: "",
        // sha256("hello world")
        sha256: "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9",
        size: 11,
    };
    fn dir() -> PathBuf {
        std::env::temp_dir().join(format!("noctado-model-{}", rand::random::<u64>()))
    }

    #[tokio::test]
    async fn resumes_and_verifies() {
        let d = dir();
        fs::create_dir_all(&d).await.unwrap();
        fs::write(d.join("m.part"), "hello ").await.unwrap();
        let s = serve(vec![(206, "", "world".into())]).await;
        let path = download(&d, &HELLO, &s.base, |_| {}).await.unwrap();
        assert_eq!(fs::read_to_string(path).await.unwrap(), "hello world");
        assert!(
            s.seen.lock().unwrap()[0]
                .to_lowercase()
                .contains("range: bytes=6-")
        );
        assert!(installed(&d, &HELLO).is_some());
        fs::remove_dir_all(d).await.unwrap();
    }

    #[tokio::test]
    async fn server_without_resume_starts_over() {
        let d = dir();
        fs::create_dir_all(&d).await.unwrap();
        fs::write(d.join("m.part"), "hel").await.unwrap();
        let s = serve(vec![(200, "", "hello world".into())]).await;
        assert!(download(&d, &HELLO, &s.base, |_| {}).await.is_ok());
        fs::remove_dir_all(d).await.unwrap();
    }

    #[tokio::test]
    async fn rejects_a_wrong_file() {
        let d = dir();
        let s = serve(vec![(200, "", "evil  bytes".into())]).await;
        assert!(download(&d, &HELLO, &s.base, |_| {}).await.is_err());
        assert!(installed(&d, &HELLO).is_none());
        assert!(!d.join("m.part").exists());
        fs::remove_dir_all(d).await.unwrap();
    }
}
