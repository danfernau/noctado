//! Looks for a newer Noctado and installs it when the user says so.
//!
//! Only builds made by `scripts/release.sh` carry an update address. All others, such as the
//! developer's own, never ask and never get replaced.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::error::{Error, Result};
use crate::i18n::t;
use crate::pipeline::{Core, UPDATED};

const EVERY: Duration = Duration::from_secs(6 * 3600);

pub fn enabled(app: &AppHandle) -> bool {
    app.config().plugins.0.contains_key("updater")
}

/// Asks now and then. Being offline is no news, so failures stay quiet here.
pub async fn run(app: AppHandle, core: Arc<Core>) {
    loop {
        if let Ok(found) = find(&app).await {
            core.update(|l| l.update = found.map(|u| u.version));
        }
        tokio::time::sleep(EVERY).await;
    }
}

/// The user asked, so a failure shows.
pub async fn check(app: &AppHandle, core: &Core) {
    if !begin(core) {
        return;
    }
    let found = find(app).await;
    core.update(|l| {
        l.updating = false;
        match found {
            Ok(u) => l.update = u.map(|u| u.version),
            Err(e) => l.update_error = Some(e.to_string()),
        }
    });
}

/// Ends with a restart, unless something fails.
pub async fn install(app: &AppHandle, core: &Core) {
    if !begin(core) {
        return;
    }
    let done = replace(app, core).await;
    core.update(|l| {
        l.updating = false;
        match done {
            Ok(true) => {}
            Ok(false) => l.update = None,
            Err(e) => l.update_error = Some(e.to_string()),
        }
    });
}

/// False while another check or install runs.
fn begin(core: &Core) -> bool {
    let mut free = false;
    core.update(|l| {
        free = !l.updating;
        l.updating = true;
        if free {
            l.update_error = None;
        }
    });
    free
}

async fn find(app: &AppHandle) -> Result<Option<Update>> {
    if !enabled(app) {
        return Ok(None);
    }
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(failed)?;
    updater.check().await.map_err(failed)
}

async fn replace(app: &AppHandle, core: &Core) -> Result<bool> {
    if !replaceable(&std::env::current_exe()?) {
        return Err(Error::other(t(
            "Noctado zuerst in den Ordner „Programme“ ziehen und von dort öffnen.",
            "Move Noctado to the Applications folder first and open it from there.",
        )));
    }
    // Asked again: what was found hours ago may have been replaced since.
    let Some(mut update) = find(app).await? else {
        return Ok(false);
    };
    // The short limit is for the question; the download takes as long as it takes.
    update.timeout = None;
    // The signature is checked before anything is replaced.
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(failed)?;
    core.db.set(UPDATED, Some("yes"))?;
    app.request_restart();
    Ok(true)
}

/// Opened from the disk image or straight from Downloads, macOS runs Noctado from a read-only place.
fn replaceable(exe: &Path) -> bool {
    !exe.starts_with("/Volumes") && !exe.iter().any(|part| part == "AppTranslocation")
}

fn failed(e: tauri_plugin_updater::Error) -> Error {
    Error::other(format!(
        "{}: {e}",
        t("Update fehlgeschlagen", "The update failed")
    ))
}

/// True once after an update: the user clicked in the window, so it has to come back even if
/// Noctado was first started hidden.
pub fn just_updated(app: &AppHandle) -> bool {
    let core = app.state::<Arc<Core>>();
    let yes = matches!(core.db.get(UPDATED), Ok(Some(_)));
    if yes {
        let _ = core.db.set(UPDATED, None);
    }
    yes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_installed_app_can_be_replaced() {
        let ok = |p: &str| replaceable(Path::new(p));
        assert!(ok("/Applications/Noctado.app/Contents/MacOS/noctado"));
        assert!(ok(
            "/Users/jana/Applications/Noctado.app/Contents/MacOS/noctado"
        ));
        assert!(!ok("/Volumes/Noctado/Noctado.app/Contents/MacOS/noctado"));
        assert!(!ok(
            "/private/var/folders/x/T/AppTranslocation/1-2/d/Noctado.app/Contents/MacOS/noctado"
        ));
    }
}
