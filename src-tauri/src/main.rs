#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use lanefuse_engine::{
    config::Config,
    engine::{ConnView, Engine, Snapshot},
    safety, speed, split, sysproxy,
    watch::{Alert, AppView, Door, Level, Watch},
};
use serde::Serialize;
use std::{path::PathBuf, sync::Arc};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent, Wry,
};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_dialog::DialogExt as _;
use tauri_plugin_notification::NotificationExt as _;
use tauri_plugin_opener::OpenerExt as _;
use tokio::sync::Mutex;

struct App {
    engine: Arc<Engine>,
    watch: Arc<Watch>,
    downloads: parking_lot::Mutex<Vec<Arc<split::Download>>>,
    testing: Mutex<()>,
    tray: parking_lot::Mutex<Option<(TrayIcon, CheckMenuItem<Wry>)>>,
}
type S<'a> = State<'a, App>;
type R<T> = Result<T, String>;
fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    #[serde(flatten)]
    snapshot: Snapshot,
    unseen: usize,
    exact: bool,
    downloads: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct About {
    version: &'static str,
    os: &'static str,
    autostart: bool,
    download_dir: String,
}

fn folder(app: &AppHandle, cfg: &Config) -> PathBuf {
    if cfg.download_dir.is_empty() { app.path().download_dir().unwrap_or_else(|_| std::env::temp_dir()) } else { cfg.download_dir.clone().into() }
}

#[tauri::command]
fn broke(text: String) {
    let _ = std::fs::write(lanefuse_engine::config::home().join("window-error.txt"), text.chars().take(4000).collect::<String>());
}
#[tauri::command]
fn about(app: AppHandle, s: S) -> About {
    About { version: env!("CARGO_PKG_VERSION"), os: std::env::consts::OS, autostart: app.autolaunch().is_enabled().unwrap_or(false), download_dir: folder(&app, &s.engine.config()).to_string_lossy().into() }
}
#[tauri::command]
fn status(s: S) -> Status {
    Status {
        snapshot: s.engine.snapshot(),
        unseen: s.watch.alerts().iter().filter(|a| !a.seen && a.level != lanefuse_engine::watch::Level::Info).count(),
        exact: s.watch.exact_on(),
        downloads: s.downloads.lock().iter().filter(|d| matches!(d.view().state, split::State::Running | split::State::Starting)).count(),
    }
}
async fn switch(app: &AppHandle, on: bool) -> R<()> {
    let s: S = app.state();
    let r = if on { s.engine.fuse_on().await.map(|_| ()).map_err(text) } else { s.engine.fuse_off().await; Ok(()) };
    let fused = s.engine.snapshot().fused;
    if let Some((t, item)) = &*s.tray.lock() {
        let _ = item.set_checked(fused);
        let _ = t.set_tooltip(Some(if fused { "LaneFuse: on" } else { "LaneFuse: off" }));
    }
    let _ = app.emit("fused", fused);
    r
}
#[tauri::command]
async fn fuse(app: AppHandle, on: bool) -> R<()> {
    switch(&app, on).await
}
#[tauri::command]
fn config(s: S) -> Config {
    s.engine.config()
}
#[tauri::command]
async fn set_config(app: AppHandle, s: S<'_>, config: Config) -> R<()> {
    let old = s.engine.config();
    let (port, proxy) = (config.port != old.port, config.system_proxy != old.system_proxy);
    s.engine.set_config(config).map_err(text)?;
    // These two only take effect when fusing starts.
    if (port || proxy) && s.engine.snapshot().fused {
        switch(&app, false).await?;
        switch(&app, true).await?;
    }
    Ok(())
}
#[tauri::command]
fn connections(s: S) -> Vec<ConnView> {
    s.engine.connections()
}
#[tauri::command]
fn close_connection(s: S, id: u64) {
    s.engine.close(id)
}
/// Runs something slow away from the window.
async fn away<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> R<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(text)
}
#[tauri::command]
async fn apps(s: S<'_>, days: u32) -> R<Vec<AppView>> {
    let w = s.watch.clone();
    away(move || w.apps(days.min(60))).await
}
#[tauri::command]
async fn doors(s: S<'_>) -> R<Vec<Door>> {
    let w = s.watch.clone();
    away(move || w.doors()).await
}
#[tauri::command]
fn alerts(s: S) -> Vec<Alert> {
    s.watch.alerts()
}
#[tauri::command]
fn alerts_seen(s: S) {
    s.watch.mark_seen()
}
#[tauri::command]
fn alerts_clear(s: S) {
    s.watch.clear_alerts()
}
#[tauri::command]
async fn exact(s: S<'_>, on: bool) -> R<()> {
    let w = s.watch.clone();
    away(move || if on { w.exact_start().map_err(text) } else { w.exact_stop(); Ok(()) }).await?
}
#[tauri::command]
async fn safety_check(s: S<'_>) -> R<Vec<safety::Check>> {
    Ok(safety::run(&s.watch).await)
}
#[tauri::command]
async fn firewall_block(s: S<'_>, path: String, block: bool) -> R<()> {
    let e = s.engine.clone();
    away(move || {
        safety::firewall_block(&path, block).map_err(text)?;
        e.refresh_walls(); // LaneFuse keeps to it as well, right away
        Ok(())
    })
    .await?
}
#[tauri::command]
async fn firewall_list() -> R<Vec<String>> {
    away(safety::firewall_list).await
}
#[tauri::command]
async fn speed_test(app: AppHandle, s: S<'_>) -> R<speed::Report> {
    let Ok(_one) = s.testing.try_lock() else { return Err("A test is already running.".into()) };
    speed::run(&s.engine, None, |x| {
        let _ = app.emit("speed", x);
    })
    .await
    .map_err(text)
}
#[tauri::command]
fn speed_history() -> Vec<speed::Report> {
    speed::history()
}
#[tauri::command]
async fn split_start(app: AppHandle, s: S<'_>, url: String) -> R<u64> {
    let d = split::start(&s.engine, &url, &folder(&app, &s.engine.config())).map_err(text)?;
    let id = d.view().id;
    s.downloads.lock().insert(0, d);
    Ok(id)
}
#[tauri::command]
fn split_list(s: S) -> Vec<split::View> {
    s.downloads.lock().iter().map(|d| d.view()).collect()
}
#[tauri::command]
fn split_stop(s: S, id: u64) {
    if let Some(d) = s.downloads.lock().iter().find(|d| d.view().id == id) {
        d.stop.cancel()
    }
}
/// Takes a finished download off the list. The file stays.
#[tauri::command]
fn split_forget(s: S, id: u64) {
    s.downloads.lock().retain(|d| d.view().id != id || matches!(d.view().state, split::State::Running | split::State::Starting))
}
/// Shows a downloaded file in the file manager. Only files from the list, so the page can't open anything else.
#[tauri::command]
fn split_show(app: AppHandle, s: S, id: u64) -> R<()> {
    let p = s.downloads.lock().iter().map(|d| d.view()).find(|v| v.id == id).map(|v| v.path).ok_or("It is no longer on the list.")?;
    app.opener().reveal_item_in_dir(p).map_err(text)
}
#[tauri::command]
fn reveal_app(app: AppHandle, path: String) -> R<()> {
    app.opener().reveal_item_in_dir(path).map_err(text)
}
#[tauri::command]
async fn pick_folder(app: AppHandle) -> R<Option<String>> {
    away(move || app.dialog().file().blocking_pick_folder().and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned())).await
}
#[tauri::command]
fn set_autostart(app: AppHandle, on: bool) -> R<()> {
    let a = app.autolaunch();
    if on { a.enable() } else { a.disable() }.map_err(text)
}
#[tauri::command]
fn open_page(app: AppHandle, page: &str) -> R<()> {
    const REPO: &str = env!("CARGO_PKG_REPOSITORY");
    let url = match page {
        "bug" => format!("{REPO}/issues/new/choose"),
        "releases" => format!("{REPO}/releases"),
        _ => REPO.to_string(),
    };
    app.opener().open_url(url, None::<&str>).map_err(text)
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let s: S = app.state();
        s.engine.fuse_off().await; // puts the system proxy back
        // Unfinished downloads remove their file when they stop.
        s.downloads.lock().iter().for_each(|d| d.stop.cancel());
        for _ in 0..20 {
            if !s.downloads.lock().iter().any(|d| matches!(d.view().state, split::State::Running | split::State::Starting)) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        s.watch.exact_stop();
        s.watch.save();
        s.engine.save();
        app.exit(0);
    });
}

/// Logging out and shutting down end programs with a signal.
#[cfg(unix)]
fn on_logout(app: &AppHandle) {
    use tokio::signal::unix::{signal, SignalKind};
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let (Ok(mut term), Ok(mut hup), Ok(mut int)) = (signal(SignalKind::terminate()), signal(SignalKind::hangup()), signal(SignalKind::interrupt())) else { return };
        tokio::select! { _ = term.recv() => {}, _ = hup.recv() => {}, _ = int.recv() => {} }
        quit(&app);
    });
}

fn tray(app: &AppHandle) -> tauri::Result<()> {
    let fuse = CheckMenuItem::with_id(app, "fuse", "Use all links together", true, false, None::<&str>)?;
    let menu = Menu::with_items(app, &[&MenuItem::with_id(app, "open", "Open LaneFuse", true, None::<&str>)?, &fuse, &PredefinedMenuItem::separator(app)?, &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?])?;
    let t = TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().expect("built in").clone())
        .tooltip("LaneFuse: off")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => show(app),
            "quit" => quit(app),
            _ => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let on = !app.state::<App>().engine.snapshot().fused;
                    if let Err(e) = switch(&app, on).await {
                        let _ = app.notification().builder().title("LaneFuse could not start").body(e).show();
                    }
                });
            }
        })
        .on_tray_icon_event(|t, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show(t.app_handle())
            }
        })
        .build(app)?;
    *app.state::<App>().tray.lock() = Some((t, fuse));
    Ok(())
}

fn main() {
    // Two small jobs that run as a process of their own.
    if sysproxy::flags() {
        return;
    }
    #[cfg(windows)]
    if let [_, flag, port, token] = &std::env::args().collect::<Vec<_>>()[..] {
        if flag == "--exact-monitor" {
            let _ = lanefuse_engine::exact::helper(port.parse().unwrap_or(0), token);
            return;
        }
    }
    let hidden = std::env::args().any(|a| a == "--hidden");

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            // Only after the single-instance check: a second copy must not undo what the first one set.
            let cfg = Config::load();
            sysproxy::tidy(cfg.port);
            let engine = Engine::new(cfg);
            let watch = Watch::new(engine.clone());
            let h = app.handle().clone();
            *watch.on_alert.lock() = Some(Box::new(move |a| {
                let _ = h.emit("alert", a);
                if a.level != Level::Info || a.kind == "cap" {
                    let _ = h.notification().builder().title(&a.title).body(&a.text).show();
                }
            }));
            app.manage(App { engine: engine.clone(), watch: watch.clone(), downloads: Default::default(), testing: Default::default(), tray: Default::default() });
            let h = app.handle().clone();
            tray(&h)?;
            #[cfg(unix)]
            on_logout(&h);
            tauri::async_runtime::spawn(async move {
                engine.start();
                watch.start();
                watch.follow();
                if engine.config().fuse_on_start {
                    let _ = switch(&h, true).await;
                }
            });
            if !hidden {
                show(app.handle());
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                if w.state::<App>().engine.config().close_to_tray {
                    let _ = w.hide();
                } else {
                    quit(w.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            about, broke, status, fuse, config, set_config, connections, close_connection, apps, doors, alerts, alerts_seen, alerts_clear, exact, safety_check, firewall_block, firewall_list, speed_test, speed_history, split_start,
            split_list, split_stop, split_forget, split_show, reveal_app, pick_folder, set_autostart, open_page
        ])
        .build(tauri::generate_context!())
        .expect("LaneFuse could not open its window")
        .run(|app, e| match e {
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => show(app),
            // Shutdown and "Quit" from the Dock end here.
            tauri::RunEvent::Exit => {
                let s: S = app.state();
                s.engine.let_go();
                s.watch.save();
                s.engine.save();
            }
            _ => {}
        });
}
