//! Until December 2026 the app was called Nox. Its first start as Noctado takes over what is there.

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::error::Result;

/// The old app id: name of its data folder and of its keychain entries.
pub const ID: &str = "com.nox.desktop";

/// Copies, so the old app keeps working as a way back. The database gets its final name last:
/// interrupted, the next start tries again.
pub fn import(old: &Path, new: &Path) -> Result<()> {
    let (from, to) = (old.join("nox.db"), new.join("noctado.db"));
    if to.exists() || !from.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(new.join("models"))?;
    if let Ok(models) = std::fs::read_dir(old.join("models")) {
        for file in models {
            let file = file?;
            let target = new.join("models").join(file.file_name());
            let whole = file.path().extension().is_none_or(|e| e != "part");
            if whole && file.file_type()?.is_file() && !target.exists() {
                // A second name for the same 3 GB. Models are never written to once complete.
                std::fs::hard_link(file.path(), target)?;
            }
        }
    }
    let part = new.join("noctado.db.part");
    if part.exists() {
        std::fs::remove_file(&part)?;
    }
    // SQLite makes the copy: recent changes are in a second file, and Nox may still be running.
    let conn = Connection::open_with_flags(&from, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.execute("VACUUM INTO ?1", [part.to_string_lossy()])?;
    std::fs::rename(part, to)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dirs() -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("noctado-legacy-{}", rand::random::<u64>()));
        let (old, new) = (root.join("old"), root.join("new"));
        std::fs::create_dir_all(old.join("models")).unwrap();
        (root, old, new)
    }

    fn text(db: &Path) -> String {
        let conn = Connection::open(db).unwrap();
        conn.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn takes_over_once_even_while_nox_runs() {
        let (root, old, new) = dirs();
        std::fs::write(old.join("models/m.gguf"), "model").unwrap();
        std::fs::write(old.join("models/n.gguf.part"), "half").unwrap();
        // Stays open, so the row is only in the write-ahead log.
        let nox = Connection::open(old.join("nox.db")).unwrap();
        nox.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA user_version = 4;
             CREATE TABLE t (x TEXT); INSERT INTO t VALUES ('to-do');",
        )
        .unwrap();
        // Left over from an interrupted start.
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("noctado.db.part"), "junk").unwrap();

        import(&old, &new).unwrap();
        let db = new.join("noctado.db");
        assert_eq!(text(&db), "to-do");
        let version: i64 = Connection::open(&db)
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 4);
        assert_eq!(std::fs::read(new.join("models/m.gguf")).unwrap(), b"model");
        assert!(!new.join("models/n.gguf.part").exists());

        nox.execute("UPDATE t SET x = 'later'", []).unwrap();
        import(&old, &new).unwrap();
        assert_eq!(text(&db), "to-do");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn without_nox_nothing_happens() {
        let (root, old, new) = dirs();
        import(&old, &new).unwrap();
        assert!(!new.exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
