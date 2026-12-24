pub mod connectors;
pub mod db;
pub mod error;
pub mod extract;
pub mod history;
mod i18n;
mod keychain;
mod legacy;
pub mod llm;
pub mod model;
pub mod outgoing;
pub mod pipeline;
mod remind;
pub mod repeat;
pub mod same;
pub mod settle;
mod speech;
#[cfg(test)]
mod testserver;
mod update;

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{ActivationPolicy, AppHandle, Emitter, Manager, RunEvent, State, WindowEvent, Wry};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;

use connectors::microsoft::{Access, Graph};
use connectors::{outlook, teams};
use db::{Schedule, Status, TYPED, Todo, VOICE};
use error::{Error, Result};
use history::{Past, Quality, Read};
use i18n::{LANGUAGE, t};
use model::QWEN_4B;
use pipeline::{
    ACCOUNT, CLIENT_ID, CURSOR, Core, Live, MAIL, MAIL_CURSOR, MY_NAME, REMIND_AT, REMIND_BEFORE,
    SENT_CURSOR, TEAMS, TEAMS_ME, TEAMS_SINCE, WELCOMED,
};
use speech::Speech;

type Noctado<'a> = State<'a, Arc<Core>>;

#[derive(Serialize)]
struct View {
    todos: Vec<Todo>,
    waiting: i64,
    /// Messages that could not be read, until the user has seen them.
    failed: i64,
    model_ready: bool,
    model_size: u64,
    client_id: Option<String>,
    account: Option<String>,
    apple_mail: bool,
    teams: Option<String>,
    speech: bool,
    welcome: bool,
    remind_at: String,
    remind_before: i64,
    /// "de" or "en", as shown, and what the user chose, None to go by the Mac.
    language: &'static str,
    language_choice: Option<String>,
    version: String,
    /// Whether this build looks for newer ones.
    updates: bool,
    live: Live,
}

#[tauri::command]
fn view(app: AppHandle, core: Noctado, speech: State<Speech>) -> Result<View> {
    let remind = remind::Defaults::load(&core)?;
    Ok(View {
        todos: core.db.todos()?,
        waiting: core.db.count_unread()?,
        failed: core.db.count_failed()?,
        model_ready: model::installed(&core.models, &QWEN_4B).is_some(),
        model_size: QWEN_4B.size,
        client_id: core.db.get(CLIENT_ID)?,
        account: core.db.get(ACCOUNT)?,
        apple_mail: core.db.get(MAIL)?.is_some(),
        teams: core.db.get(TEAMS)?,
        speech: speech.available(),
        welcome: core.db.get(WELCOMED)?.is_none(),
        remind_at: remind.at.format("%H:%M").to_string(),
        remind_before: remind.before,
        language: i18n::current(),
        language_choice: core.db.get(LANGUAGE)?,
        version: app.package_info().version.to_string(),
        updates: update::enabled(&app),
        live: core.live(),
    })
}

#[tauri::command]
fn set_status(core: Noctado, id: i64, status: Status) -> Result<()> {
    core.db.set_status(id, status)?;
    core.changed();
    Ok(())
}

#[tauri::command]
fn rename_todo(core: Noctado, id: i64, title: String) -> Result<()> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return Err(Error::other(t("Kein Text.", "No text.")));
    }
    core.db.rename(id, &title)?;
    core.changed();
    Ok(())
}

#[tauri::command]
fn set_schedule(core: Noctado, id: i64, schedule: Schedule) -> Result<()> {
    if let Some(time) = &schedule.time {
        remind::check_time(time)?;
    }
    remind::check_before(schedule.before.unwrap_or(0))?;
    core.db.schedule(id, &schedule)?;
    core.changed();
    Ok(())
}

/// The usual time and lead for to-dos without their own.
#[tauri::command]
fn set_reminders(core: Noctado, at: String, before: i64) -> Result<()> {
    remind::check_time(&at)?;
    remind::check_before(before)?;
    core.db.set(REMIND_AT, Some(&at))?;
    core.db.set(REMIND_BEFORE, Some(&before.to_string()))?;
    core.changed();
    Ok(())
}

/// None: as the Mac.
#[tauri::command]
fn set_language(app: AppHandle, core: Noctado, language: Option<String>) -> Result<()> {
    let language = language.filter(|l| l == "de" || l == "en");
    core.db.set(LANGUAGE, language.as_deref())?;
    i18n::choose(language.as_deref());
    renew_menu(&app);
    core.changed();
    // What went wrong earlier is kept as text; the next check says it in the new language.
    core.wake.notify_one();
    Ok(())
}

/// macOS does not tell whether notifications are allowed, so the user has to look.
#[tauri::command]
fn test_reminder(app: AppHandle) -> Result<()> {
    notify(
        &app,
        remind::Note {
            id: None,
            title: t("Noctado erinnert dich", "Noctado reminds you").into(),
            body: t(
                "So sieht eine Erinnerung aus.",
                "This is what a reminder looks like.",
            )
            .into(),
        },
    )
}

fn notify(app: &AppHandle, note: remind::Note) -> Result<()> {
    // The id comes back with the click, see `run`.
    let id = note.id.and_then(|id| i32::try_from(id).ok()).unwrap_or(0);
    app.notification()
        .builder()
        .id(id)
        .title(note.title)
        .body(note.body)
        .show()
        .map_err(|e| Error::other(e.to_string()))
}

#[tauri::command]
fn decline_done(core: Noctado, id: i64, no: bool) -> Result<()> {
    core.db.decline(id, no)?;
    core.changed();
    Ok(())
}

#[tauri::command]
fn postpone(core: Noctado, id: i64, due: Option<chrono::NaiveDate>) -> Result<()> {
    core.db.postpone(id, due)?;
    core.changed();
    Ok(())
}

#[tauri::command]
fn reopen_todo(core: Noctado, id: i64) -> Result<()> {
    core.db.reopen(id)?;
    core.changed();
    Ok(())
}

#[tauri::command]
fn past_todos(core: Noctado, query: String, done: bool) -> Result<Vec<Past>> {
    core.db.past(&query, done)
}

#[derive(Serialize)]
struct Log {
    messages: Vec<Read>,
    quality: Vec<Quality>,
}

#[tauri::command]
fn read_log(core: Noctado, query: String) -> Result<Log> {
    Ok(Log {
        messages: core.db.read_log(&query)?,
        quality: core.db.quality()?,
    })
}

#[tauri::command]
fn failures_seen(core: Noctado) -> Result<()> {
    if core.db.count_failed()? > 0 {
        core.db.failures_seen()?;
        core.changed();
    }
    Ok(())
}

/// Returns the id of the new to-do.
#[tauri::command]
fn todo_from_message(core: Noctado, id: i64) -> Result<i64> {
    let todo = core.db.add_from(id)?;
    core.changed();
    Ok(todo)
}

#[tauri::command]
fn retry_message(core: Noctado, id: i64) -> Result<()> {
    core.db.retry(id)?;
    core.changed();
    core.wake.notify_one();
    Ok(())
}

#[tauri::command]
fn open_message(core: Noctado, id: i64) -> Result<()> {
    match core.db.url_of_message(id)? {
        Some(url) => open_link(&url),
        None => Ok(()),
    }
}

#[tauri::command]
fn split_todo(core: Noctado, id: i64) -> Result<()> {
    core.db.split(id)?;
    core.changed();
    Ok(())
}

/// Returns the id of the new to-do.
#[tauri::command]
fn add_todo(core: Noctado, text: String, voice: bool) -> Result<i64> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::other(t("Kein Text.", "No text.")));
    }
    let source = if voice { VOICE } else { TYPED };
    let id = core.db.add(text, source, chrono::Utc::now().timestamp())?;
    core.changed();
    core.wake.notify_one();
    Ok(id)
}

#[tauri::command]
async fn speech_start(core: Noctado<'_>, speech: State<'_, Speech>) -> Result<()> {
    let language = core.db.get(LANGUAGE)?;
    speech.start(language.as_deref()).await
}

#[tauri::command]
async fn speech_stop(speech: State<'_, Speech>) -> Result<String> {
    speech.stop().await
}

#[tauri::command]
async fn speech_cancel(speech: State<'_, Speech>) -> Result<()> {
    speech.cancel().await;
    Ok(())
}

#[tauri::command]
fn welcomed(core: Noctado) -> Result<()> {
    core.db.set(WELCOMED, Some("yes"))?;
    core.changed();
    Ok(())
}

#[tauri::command]
fn check_now(core: Noctado) {
    core.wake.notify_one();
}

#[tauri::command]
async fn check_update(app: AppHandle, core: Noctado<'_>) -> Result<()> {
    update::check(&app, &core).await;
    Ok(())
}

#[tauri::command]
async fn install_update(app: AppHandle, core: Noctado<'_>) -> Result<()> {
    update::install(&app, &core).await;
    Ok(())
}

#[tauri::command]
fn open_source(core: Noctado, id: i64) -> Result<()> {
    match core.db.url_of(id)? {
        Some(url) => open_link(&url),
        None => Ok(()),
    }
}

#[tauri::command]
async fn download_model(core: Noctado<'_>) -> Result<()> {
    if core.live().downloading.is_some() {
        return Ok(());
    }
    core.update(|l| (l.downloading, l.model_error) = (Some(0), None));
    let mut last = Instant::now();
    let done = model::download(&core.models, &QWEN_4B, QWEN_4B.url, |bytes| {
        if last.elapsed() > Duration::from_millis(250) {
            last = Instant::now();
            core.update(|l| l.downloading = Some(bytes));
        }
    })
    .await;
    core.update(|l| {
        l.downloading = None;
        l.model_error = done.err().map(|e| e.to_string());
    });
    core.wake.notify_one();
    Ok(())
}

#[tauri::command]
async fn connect_outlook(core: Noctado<'_>, client_id: String) -> Result<()> {
    if core.live().connecting.is_some() {
        return Ok(());
    }
    core.update(|l| (l.connecting, l.outlook_error) = (Some("outlook"), None));
    let result = login_outlook(&core, client_id.trim()).await;
    core.update(|l| {
        l.connecting = None;
        l.outlook_error = result.err().map(|e| e.to_string());
    });
    core.wake.notify_one();
    Ok(())
}

async fn login_outlook(core: &Core, client_id: &str) -> Result<()> {
    let Some(mut graph) = login(core, &outlook::ACCESS, client_id).await? else {
        return Ok(());
    };
    let me = graph.account().await?;
    keychain::save("outlook", graph.refresh_token())?;
    if core.db.get(ACCOUNT)?.as_deref() != Some(&me.address) {
        core.db.set(CURSOR, None)?;
        core.db.set(SENT_CURSOR, None)?;
    }
    core.db.set(CLIENT_ID, Some(client_id))?;
    core.db.set(MY_NAME, Some(&me.name))?;
    core.db.set(ACCOUNT, Some(&me.address))?;
    *core.outlook.lock().await = Some(graph);
    Ok(())
}

#[tauri::command]
async fn connect_teams(core: Noctado<'_>, client_id: String) -> Result<()> {
    if core.live().connecting.is_some() {
        return Ok(());
    }
    core.update(|l| (l.connecting, l.teams_error) = (Some(teams::SOURCE), None));
    let result = login_teams(&core, client_id.trim()).await;
    core.update(|l| {
        l.connecting = None;
        l.teams_error = result.err().map(|e| e.to_string());
    });
    core.wake.notify_one();
    Ok(())
}

async fn login_teams(core: &Core, client_id: &str) -> Result<()> {
    let Some(mut graph) = login(core, &teams::ACCESS, client_id).await? else {
        return Ok(());
    };
    let me = graph.account().await?;
    keychain::save(teams::SOURCE, graph.refresh_token())?;
    if core.db.get(TEAMS_ME)?.as_deref() != Some(&me.id) {
        core.db.set(TEAMS_SINCE, None)?;
    }
    core.db.set(CLIENT_ID, Some(client_id))?;
    core.db.set(MY_NAME, Some(&me.name))?;
    core.db.set(TEAMS_ME, Some(&me.id))?;
    core.db.set(TEAMS, Some(&me.address))?;
    *core.teams.lock().await = Some(graph);
    Ok(())
}

/// None if the user gave up, e.g. because an admin has to approve first.
async fn login(core: &Core, access: &'static Access, client_id: &str) -> Result<Option<Graph>> {
    tokio::select! {
        graph = Graph::login(access, client_id, open_link) => graph.map(Some),
        _ = core.cancel.notified() => Ok(None),
    }
}

#[tauri::command]
fn cancel_login(core: Noctado) {
    core.cancel.notify_waiters();
}

#[tauri::command]
async fn disconnect_outlook(core: Noctado<'_>) -> Result<()> {
    *core.outlook.lock().await = None;
    keychain::clear("outlook")?;
    core.db.set(ACCOUNT, None)?;
    core.db.set(CURSOR, None)?;
    core.db.set(SENT_CURSOR, None)?;
    core.update(|l| l.outlook_error = None);
    Ok(())
}

#[tauri::command]
async fn disconnect_teams(core: Noctado<'_>) -> Result<()> {
    *core.teams.lock().await = None;
    keychain::clear(teams::SOURCE)?;
    core.db.set(TEAMS, None)?;
    core.db.set(TEAMS_SINCE, None)?;
    core.update(|l| l.teams_error = None);
    Ok(())
}

/// macOS asks the user on the first call, so this can take a while.
#[tauri::command]
async fn connect_mail(core: Noctado<'_>) -> Result<()> {
    let name = core.mail.name().await?;
    if !name.is_empty() {
        core.db.set(MY_NAME, Some(&name))?;
    }
    core.db.set(MAIL, Some("on"))?;
    core.update(|l| l.mail_error = None);
    core.wake.notify_one();
    Ok(())
}

#[tauri::command]
fn disconnect_mail(core: Noctado) -> Result<()> {
    core.db.set(MAIL, None)?;
    core.db.set(MAIL_CURSOR, None)?;
    core.update(|l| l.mail_error = None);
    Ok(())
}

fn open_link(url: &str) -> Result<()> {
    // Links come out of mail data; `open` would also start files and other apps.
    if !url.starts_with("https://") && !url.starts_with("message://%3C") {
        return Err(Error::other(t(
            "Link ist nicht verfügbar.",
            "The link is not available.",
        )));
    }
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .spawn()?;
    Ok(())
}

fn show(app: &AppHandle) {
    let _ = app.set_activation_policy(ActivationPolicy::Regular);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let auto_on = app.autolaunch().is_enabled().unwrap_or(false);
    let new = MenuItem::with_id(
        app,
        "new",
        t("Neues To-do …", "New to-do …"),
        true,
        None::<&str>,
    )?;
    let check = MenuItem::with_id(
        app,
        "check",
        t("Jetzt prüfen", "Check now"),
        true,
        None::<&str>,
    )?;
    let setup = MenuItem::with_id(
        app,
        "setup",
        t("Quellen und Modell …", "Sources and model …"),
        true,
        None::<&str>,
    )?;
    let auto = CheckMenuItem::with_id(
        app,
        "auto",
        t("Bei Anmeldung starten", "Start at login"),
        true,
        auto_on,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(
        app,
        "quit",
        t("Noctado beenden", "Quit Noctado"),
        true,
        None::<&str>,
    )?;
    let line = PredefinedMenuItem::separator(app)?;
    Menu::with_items(app, &[&new, &check, &setup, &auto, &line, &quit])
}

/// After a change of language or of a check mark.
fn renew_menu(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("noctado"), menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn tray(app: &AppHandle) -> tauri::Result<()> {
    TrayIconBuilder::with_id("noctado")
        .icon_templated(Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .tooltip("Noctado")
        .menu(&menu(app)?)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "check" => app.state::<Arc<Core>>().wake.notify_one(),
            "new" => {
                show(app);
                let _ = app.emit("new", ());
            }
            "setup" => {
                show(app);
                let _ = app.emit("setup", ());
            }
            "auto" => {
                let launch = app.autolaunch();
                let on = launch.is_enabled().unwrap_or(false);
                let _ = if on {
                    launch.disable()
                } else {
                    launch.enable()
                };
                renew_menu(app);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

pub fn run() {
    let app = tauri::Builder::default()
        // Must be first: a second start only brings up the running window.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            view,
            set_status,
            rename_todo,
            set_schedule,
            set_reminders,
            set_language,
            test_reminder,
            split_todo,
            decline_done,
            postpone,
            reopen_todo,
            past_todos,
            read_log,
            failures_seen,
            todo_from_message,
            retry_message,
            open_message,
            check_now,
            check_update,
            install_update,
            welcomed,
            open_source,
            download_model,
            connect_outlook,
            disconnect_outlook,
            connect_teams,
            disconnect_teams,
            cancel_login,
            connect_mail,
            disconnect_mail,
            add_todo,
            speech_start,
            speech_stop,
            speech_cancel
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            // NOCTADO_DATA_DIR keeps development and tests away from real data.
            let data = match std::env::var_os("NOCTADO_DATA_DIR") {
                Some(dir) => dir.into(),
                None => {
                    let data = app.path().app_data_dir()?;
                    legacy::import(&data.with_file_name(legacy::ID), &data)?;
                    data
                }
            };
            std::fs::create_dir_all(&data)?;
            let server = app.path().resource_dir()?.join("llama/llama-server");
            let ears = handle.clone();
            let helper = app.path().resource_dir()?.join("speech/noctado-speech");
            app.manage(Speech::new(helper, move |heard| {
                let _ = ears.emit("speech", heard);
            }));
            let ui = handle.clone();
            let core = Core::new(
                &data,
                server,
                Box::new(move || {
                    let _ = ui.emit("changed", ());
                    if let (Some(core), Some(tray)) =
                        (ui.try_state::<Arc<Core>>(), ui.tray_by_id("noctado"))
                    {
                        let n = core.db.count_undecided().unwrap_or(0);
                        let _ = tray.set_title((n > 0).then(|| n.to_string()));
                    }
                }),
            )?;
            let core = Arc::new(core);
            i18n::choose(core.db.get(LANGUAGE)?.as_deref());
            tray(&handle)?;
            app.manage(core.clone());
            let (app_, core_) = (handle.clone(), core.clone());
            tauri::async_runtime::spawn(async move {
                app_.state::<Speech>().check().await;
                core_.changed();
            });
            let clicked = handle.clone();
            handle.notification().on_action(move |action| {
                let id = action.notification().map_or(0, |n| n.id());
                let app = clicked.clone();
                let _ = clicked.run_on_main_thread(move || {
                    show(&app);
                    let _ = app.emit("select", id);
                });
            })?;
            let (app_, core_) = (handle.clone(), core.clone());
            tauri::async_runtime::spawn(remind::run(core_, move |note| notify(&app_, note)));
            if update::enabled(&handle) {
                handle.plugin(tauri_plugin_updater::Builder::new().build())?;
                tauri::async_runtime::spawn(update::run(handle.clone(), core.clone()));
            }
            tauri::async_runtime::spawn(async move { core.run().await });
            // Logout or `kill`: leave through RunEvent::Exit, so the model process stops too.
            let quit = handle.clone();
            tauri::async_runtime::spawn(async move {
                use tokio::signal::unix::{SignalKind, signal};
                if let Ok(mut term) = signal(SignalKind::terminate()) {
                    term.recv().await;
                    quit.exit(0);
                }
            });

            let updated = update::just_updated(&handle);
            if !updated && std::env::args().any(|a| a == "--hidden") {
                app.set_activation_policy(ActivationPolicy::Accessory);
            } else {
                show(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps Noctado running in the menu bar.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                // Never keep listening without a visible window.
                let app = window.app_handle().clone();
                tauri::async_runtime::spawn(async move { app.state::<Speech>().cancel().await });
                let _ = window.hide();
                let _ = window
                    .app_handle()
                    .set_activation_policy(ActivationPolicy::Accessory);
            }
        })
        .build(tauri::generate_context!())
        .expect("Noctado could not start");

    app.run(|app, event| match event {
        RunEvent::Reopen { .. } => show(app),
        RunEvent::Exit => {
            if let Some(core) = app.try_state::<Arc<Core>>() {
                pipeline::kill_leftover(&core.pidfile);
            }
        }
        _ => {}
    });
}
