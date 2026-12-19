mod alerts;
mod auto_ping;
mod codex_resets;
mod credentials;
mod db;
mod messages;
mod model;
mod notify;
mod oauth;
mod parse;
mod telemetry;
#[cfg(target_os = "macos")]
mod tray_activation;
mod tray_icons;
mod updater;

use std::{path::PathBuf, sync::Arc, time::Duration};

use db::Database;
use model::{ConnectionAlerts, DashboardState, TraySummary, UpdateChannel};
use oauth::{LoginSessions, LoginStart};
#[cfg(target_os = "macos")]
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder,
};
use tauri_plugin_autostart::ManagerExt as AutostartManagerExt;
use tauri_plugin_positioner::{Position, WindowExt};

#[derive(Clone)]
struct Core {
    database: Database,
    app_data_dir: PathBuf,
    client: reqwest::Client,
    logins: LoginSessions,
    refresh_gate: Arc<tokio::sync::Mutex<()>>,
    /// The cached codex-resets.com news, shared by every window.
    codex_resets: codex_resets::Cache,
    telemetry: telemetry::Telemetry,
}

#[tauri::command]
fn get_dashboard_state(core: State<'_, Core>) -> Result<DashboardState, String> {
    core.database.dashboard_state()
}

#[tauri::command]
async fn start_login(app: AppHandle, provider: String) -> Result<LoginStart, String> {
    let core = app.state::<Core>().inner().clone();
    let provider = model::Provider::from_db(&provider)
        .ok_or_else(|| "This provider is not supported.".to_string())?;
    let session_id = core.logins.reserve();
    let result = oauth::start(&core.client, provider.clone()).await;
    let (mut start, pending) = match result {
        Ok(result) => result,
        Err(error) => {
            core.logins.cancel(&session_id);
            report_login_failure(&core, &provider, &error);
            return Err(error.into());
        }
    };
    core.logins.install(&session_id, pending)?;
    start.session_id = session_id;
    Ok(start)
}

#[tauri::command]
async fn finish_login(app: AppHandle, session_id: String) -> Result<DashboardState, String> {
    let core = app.state::<Core>().inner().clone();
    let pending = core
        .logins
        .take(&session_id)
        .ok_or_else(|| "The sign-in session ended. Start again.".to_string())?;
    let provider = pending.pending.provider.clone();
    let mut outcome = match pending.run(&core.client).await {
        Ok(outcome) => outcome,
        Err(error) => {
            core.logins.cancel(&session_id);
            report_login_failure(&core, &provider, &error);
            return Err(error.into());
        }
    };
    outcome.credentials.last_refresh_at = Some(chrono::Utc::now());
    let connection = oauth::connection_for(&provider, &outcome);
    {
        let _guard = credentials::lock(&core.app_data_dir, &connection.id).await;
        core.logins
            .commit(&session_id, || {
                credentials::save(&core.app_data_dir, &connection.id, &outcome.credentials)?;
                core.database.upsert_connections(&[connection.clone()])?;
                core.database.set_enabled(&connection.id, true)
            })
            .inspect_err(|message| {
                let error = oauth::LoginError::new("save", "storage", message.clone());
                report_login_failure(&core, &provider, &error);
            })?;
    }
    core.telemetry.capture(
        "provider_connected",
        serde_json::json!({ "provider": provider.as_str() }),
    );
    if let Some(connection) = core.database.connection_by_id(&connection.id)? {
        refresh_one(&app, &core, &connection, true).await;
    }
    publish_state(&app, &core)
}

/// Whether the Antigravity CLI is installed and signed in on this Mac.
#[tauri::command]
async fn antigravity_cli_status() -> oauth::antigravity_cli::CliStatus {
    oauth::antigravity_cli::status().await
}

/// Adds the account the Antigravity CLI is signed in to. The quota is read
/// through the CLI, so no browser sign-in happens and no token is saved.
#[tauri::command]
async fn connect_antigravity_cli(app: AppHandle) -> Result<DashboardState, String> {
    let core = app.state::<Core>().inner().clone();
    let status = oauth::antigravity_cli::status().await;
    if !status.installed {
        return Err("The Antigravity CLI (agy) was not found on this Mac.".to_string());
    }
    if !status.signed_in {
        return Err(
            "The Antigravity CLI is signed out. Run `agy login` in a terminal, then try again."
                .to_string(),
        );
    }
    let connection = oauth::antigravity_cli::connection_for(status.account.as_deref());
    core.database.upsert_connections(&[connection.clone()])?;
    core.database.set_enabled(&connection.id, true)?;
    core.telemetry.capture(
        "provider_connected",
        serde_json::json!({ "provider": connection.provider.as_str(), "source": "cli" }),
    );
    if let Some(connection) = core.database.connection_by_id(&connection.id)? {
        refresh_one(&app, &core, &connection, true).await;
    }
    publish_state(&app, &core)
}

/// Anonymous: the provider, the step that failed, and a coarse reason. Never the message.
fn report_login_failure(core: &Core, provider: &model::Provider, error: &oauth::LoginError) {
    core.telemetry.capture(
        "provider_login_failed",
        serde_json::json!({
            "provider": provider.as_str(),
            "stage": error.stage,
            "reason": error.reason,
        }),
    );
}

#[tauri::command]
fn submit_login_code(
    core: State<'_, Core>,
    session_id: String,
    code: String,
) -> Result<(), String> {
    core.logins.submit_code(&session_id, code)
}

#[tauri::command]
fn cancel_login(core: State<'_, Core>, session_id: String) {
    core.logins.cancel(&session_id);
}

#[tauri::command]
async fn remove_connection(
    app: AppHandle,
    core: State<'_, Core>,
    connection_id: String,
) -> Result<DashboardState, String> {
    let _guard = credentials::lock(&core.app_data_dir, &connection_id).await;
    let provider = core
        .database
        .connection_by_id(&connection_id)?
        .map(|connection| connection.provider.as_str());
    core.database.delete_connection(&connection_id)?;
    credentials::remove(&core.app_data_dir, &connection_id);
    core.telemetry.capture(
        "provider_removed",
        serde_json::json!({ "provider": provider }),
    );
    publish_state(&app, &core)
}

#[tauri::command]
async fn refresh_all(app: AppHandle) -> Result<DashboardState, String> {
    refresh_all_internal(&app, true).await
}

#[tauri::command]
async fn refresh_connection(
    app: AppHandle,
    connection_id: String,
) -> Result<DashboardState, String> {
    refresh_connection_internal(&app, &connection_id).await
}

async fn refresh_connection_internal(
    app: &AppHandle,
    connection_id: &str,
) -> Result<DashboardState, String> {
    let core = app.state::<Core>().inner().clone();
    let connection = core
        .database
        .connection_by_id(connection_id)?
        .ok_or_else(|| "The connection does not exist.".to_string())?;
    refresh_one(app, &core, &connection, true).await;
    publish_state(app, &core)
}

#[tauri::command]
fn set_connection_enabled(
    app: AppHandle,
    core: State<'_, Core>,
    connection_id: String,
    enabled: bool,
) -> Result<DashboardState, String> {
    core.database.set_enabled(&connection_id, enabled)?;
    publish_state(&app, &core)
}

#[tauri::command]
fn rename_connection(
    app: AppHandle,
    core: State<'_, Core>,
    connection_id: String,
    label: Option<String>,
) -> Result<DashboardState, String> {
    core.database
        .set_custom_label(&connection_id, label.as_deref())?;
    publish_state(&app, &core)
}

#[tauri::command]
fn set_connection_alerts(
    app: AppHandle,
    core: State<'_, Core>,
    connection_id: String,
    alerts: ConnectionAlerts,
) -> Result<DashboardState, String> {
    core.database
        .set_connection_alerts(&connection_id, &alerts)?;
    publish_state(&app, &core)
}

/// Runs on the async pool: the native calls wait for the notification daemon.
#[tauri::command]
async fn notification_permission_state() -> String {
    notify::permission_state()
}

#[tauri::command]
async fn request_notification_permission() -> Result<bool, String> {
    notify::request_permission()
}

#[tauri::command]
async fn send_test_notification(
    app: AppHandle,
    core: State<'_, Core>,
    connection_id: String,
) -> Result<(), String> {
    let connection = core
        .database
        .connection_by_id(&connection_id)?
        .ok_or_else(|| "Unknown account".to_string())?;
    alerts::send_test(&app, &core.database, &connection)
}

#[tauri::command]
fn set_hidden_windows(
    app: AppHandle,
    core: State<'_, Core>,
    connection_id: String,
    window_keys: Vec<String>,
) -> Result<DashboardState, String> {
    core.database
        .set_hidden_windows(&connection_id, &window_keys)?;
    publish_state(&app, &core)
}

#[tauri::command]
fn set_auto_ping(
    app: AppHandle,
    core: State<'_, Core>,
    connection_id: String,
    enabled: bool,
) -> Result<DashboardState, String> {
    let connection = core
        .database
        .connection_by_id(&connection_id)?
        .ok_or_else(|| "The connection does not exist.".to_string())?;
    if enabled && !auto_ping::supported(&connection) {
        return Err("The Quota Optimizer supports Claude and Codex accounts only.".to_string());
    }
    core.database
        .set_auto_ping_enabled(&connection_id, enabled)?;
    publish_state(&app, &core)
}

/// Spends one Codex reset credit, then reads the quota again.
#[tauri::command]
async fn use_reset_credit(
    app: AppHandle,
    connection_id: String,
    credit_id: String,
) -> Result<DashboardState, String> {
    let core = app.state::<Core>().inner().clone();
    let connection = core
        .database
        .connection_by_id(&connection_id)?
        .ok_or_else(|| "The connection does not exist.".to_string())?;
    if connection.provider != model::Provider::Codex {
        return Err("Reset credits exist for Codex accounts only.".to_string());
    }
    if !connection
        .reset_credits
        .iter()
        .any(|credit| credit.id == credit_id)
    {
        return Err("This reset credit is not available any more.".to_string());
    }
    let credentials =
        oauth::credentials_for_request(&connection, &core.app_data_dir, &core.client).await?;
    let request_id = uuid::Uuid::new_v4().to_string();
    match oauth::codex::consume_reset_credit(&core.client, &credentials, &request_id).await {
        Err(error) if error.kind == oauth::ErrorKind::AccessExpired => {
            let renewed =
                oauth::renew_rejected(&connection, &core.app_data_dir, &core.client, &credentials)
                    .await?;
            oauth::codex::consume_reset_credit(&core.client, &renewed, &request_id).await?;
        }
        result => result?,
    }
    refresh_one(&app, &core, &connection, true).await;
    publish_state(&app, &core)
}

#[tauri::command]
fn set_tray_summary(
    app: AppHandle,
    core: State<'_, Core>,
    summary: Option<TraySummary>,
) -> Result<DashboardState, String> {
    core.database.set_tray_summary(summary.as_ref())?;
    core.telemetry.capture(
        "setting_changed",
        serde_json::json!({ "setting": "tray_summary", "custom": summary.is_some() }),
    );
    publish_state(&app, &core)
}

#[tauri::command]
fn set_menu_bar_item_visible(
    app: AppHandle,
    core: State<'_, Core>,
    visible: bool,
) -> Result<DashboardState, String> {
    core.database.set_show_menu_bar_item(visible)?;
    core.telemetry.capture(
        "setting_changed",
        serde_json::json!({ "setting": "show_menu_bar_item", "value": visible }),
    );
    apply_tray_visibility(&app, visible);
    publish_state(&app, &core)
}

/// Picks which release channel updates come from.
#[tauri::command]
fn set_update_channel(
    app: AppHandle,
    core: State<'_, Core>,
    pending: State<'_, updater::PendingUpdate>,
    channel: UpdateChannel,
) -> Result<DashboardState, String> {
    core.database.set_update_channel(channel)?;
    core.telemetry.capture(
        "setting_changed",
        serde_json::json!({ "setting": "update_channel", "value": channel.as_str() }),
    );
    // An update found on the old channel must not install any more.
    pending.clear();
    publish_state(&app, &core)
}

/// Turns anonymous usage events and crash reports on or off.
#[tauri::command]
fn set_telemetry_enabled(
    app: AppHandle,
    core: State<'_, Core>,
    enabled: bool,
) -> Result<DashboardState, String> {
    if !enabled {
        // The last event goes out while the setting still allows it.
        core.telemetry.capture(
            "setting_changed",
            serde_json::json!({ "setting": "telemetry_enabled", "value": false }),
        );
    }
    core.database.set_telemetry_enabled(enabled)?;
    if enabled {
        core.telemetry.capture(
            "setting_changed",
            serde_json::json!({ "setting": "telemetry_enabled", "value": true }),
        );
    }
    publish_state(&app, &core)
}

/// Whether the app starts at login. Read from the OS each time: it owns the state.
#[tauri::command]
fn launch_at_login_enabled(app: AppHandle) -> Result<bool, String> {
    app.autolaunch()
        .is_enabled()
        .map_err(|error| error.to_string())
}

/// Registers or removes the app as a login item.
#[tauri::command]
fn set_launch_at_login(
    app: AppHandle,
    core: State<'_, Core>,
    enabled: bool,
) -> Result<bool, String> {
    let autolaunch = app.autolaunch();
    if enabled {
        autolaunch.enable()
    } else {
        autolaunch.disable()
    }
    .map_err(|error| error.to_string())?;
    core.telemetry.capture(
        "setting_changed",
        serde_json::json!({ "setting": "launch_at_login", "value": enabled }),
    );
    autolaunch.is_enabled().map_err(|error| error.to_string())
}

/// Stores the interface language and relabels the tray menu.
#[tauri::command]
fn set_language(app: AppHandle, core: State<'_, Core>, locale: String) -> Result<(), String> {
    if !messages::is_supported(&locale) {
        return Err("This language is not supported.".to_string());
    }
    core.database.set_language(&locale)?;
    core.telemetry.capture(
        "setting_changed",
        serde_json::json!({ "setting": "language", "value": locale }),
    );
    apply_tray_language(&app, &locale).map_err(|error| error.to_string())
}

/// The saved language, else the closest supported system language.
fn current_language(core: &Core) -> String {
    core.database
        .language()
        .ok()
        .flatten()
        .filter(|locale| messages::is_supported(locale))
        .or_else(|| {
            sys_locale::get_locale().and_then(|tag| messages::closest(&tag).map(str::to_string))
        })
        .unwrap_or_else(|| messages::DEFAULT_LOCALE.to_string())
}

fn tray_menu<M: Manager<tauri::Wry>>(manager: &M, locale: &str) -> tauri::Result<Menu<tauri::Wry>> {
    let open = MenuItem::with_id(
        manager,
        "open",
        messages::t(locale, "Tray.Open", &[]),
        true,
        None::<&str>,
    )?;
    let refresh = MenuItem::with_id(
        manager,
        "refresh",
        messages::t(locale, "Tray.RefreshAll", &[]),
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(
        manager,
        "quit",
        messages::t(locale, "Tray.Quit", &[]),
        true,
        None::<&str>,
    )?;
    Menu::with_items(manager, &[&open, &refresh, &quit])
}

fn apply_tray_language(app: &AppHandle, locale: &str) -> tauri::Result<()> {
    let Some(tray) = app.tray_by_id("main-tray") else {
        return Ok(());
    };
    tray.set_menu(Some(tray_menu(app, locale)?))?;
    #[cfg(target_os = "macos")]
    configure_tray_activation(&tray)?;
    tray.set_tooltip(Some(messages::t(locale, "Tray.Tooltip", &[])))
}

fn apply_tray_visibility(app: &AppHandle, visible: bool) {
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_visible(visible);
        #[cfg(target_os = "macos")]
        if visible {
            let _ = configure_tray_activation(&tray);
        }
    }
}

/// The community reset news shown in the Codex cards.
#[tauri::command]
async fn get_codex_resets_status(
    app: AppHandle,
) -> Result<codex_resets::CodexResetsStatus, String> {
    let core = app.state::<Core>().inner().clone();
    codex_resets::status(&core.client, &core.codex_resets, false).await
}

/// Event with the reset news after a forced refresh, for every window.
const CODEX_RESETS_UPDATED: &str = "codex-resets:updated";

/// Fetches the reset news on its own task, so a slow site does not hold up the refresh.
fn refresh_codex_resets(app: &AppHandle, core: &Core) {
    let app = app.clone();
    let core = core.clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(status) = codex_resets::status(&core.client, &core.codex_resets, true).await {
            let _ = app.emit(CODEX_RESETS_UPDATED, &status);
        }
    });
}

/// The sites the reset news links to. Nothing else opens from the app.
const EXTERNAL_HOSTS: &[&str] = &["codex-resets.com", "x.com", "twitter.com"];

/// Opens a web link in the default browser: `https`, a known host, no credentials.
#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let parsed = reqwest::Url::parse(&url).map_err(|_| "The link is not valid.".to_string())?;
    let host = parsed.host_str().unwrap_or_default();
    let known = EXTERNAL_HOSTS
        .iter()
        .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")));
    if url.len() > 2048
        || parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || !known
    {
        return Err("The link cannot open from the app.".to_string());
    }
    open::that_detached(parsed.as_str()).map_err(|_| "The browser could not open.".to_string())
}

#[tauri::command]
fn open_main_window(app: AppHandle) -> Result<(), String> {
    show_main_window(&app)
}

#[tauri::command]
fn hide_popover(app: AppHandle) -> Result<(), String> {
    app.get_webview_window("popover")
        .ok_or_else(|| "The quota popover does not exist.".to_string())?
        .hide()
        .map_err(|error| error.to_string())
}

/// Refreshes every enabled connection. `force` (the refresh button) skips the quota cache.
async fn refresh_all_internal(app: &AppHandle, force: bool) -> Result<DashboardState, String> {
    let core = app.state::<Core>().inner().clone();
    let connections: Vec<_> = core
        .database
        .dashboard_state()?
        .connections
        .into_iter()
        .filter(|item| item.enabled)
        .collect();
    // The news only shows in Codex cards; other users never contact the site.
    if force
        && connections
            .iter()
            .any(|item| item.provider == model::Provider::Codex)
    {
        refresh_codex_resets(app, &core);
    }
    for connection in &connections {
        refresh_one(app, &core, connection, force).await;
    }
    publish_state(app, &core)
}

async fn refresh_one(
    app: &AppHandle,
    core: &Core,
    connection: &model::ProviderConnection,
    force: bool,
) {
    let _guard = core.refresh_gate.lock().await;
    let current = core
        .database
        .connection_by_id(&connection.id)
        .ok()
        .flatten()
        .unwrap_or_else(|| connection.clone());
    match oauth::refresh_quota(&current, &core.app_data_dir, &core.client, force).await {
        Ok(reading) => {
            let _ = core.database.save_reading(&current.id, &reading);
            if reading.stale {
                return;
            }
            alerts::after_reading(app, &core.database, &current, &reading);
            auto_ping::after_reading(
                &core.database,
                &core.app_data_dir,
                &core.client,
                &current,
                &reading,
            )
            .await;
        }
        Err(error) => {
            let status = error.status(!current.windows.is_empty());
            let message = error.to_string();
            core.telemetry.capture(
                "quota_refresh_failed",
                serde_json::json!({
                    "provider": current.provider.as_str(),
                    "status": status.as_str(),
                    "error_kind": telemetry_error_kind(&message),
                }),
            );
            let _ = core.database.save_failure(&current.id, status, &message);
        }
    }
}

async fn auto_ping_tick(app: &AppHandle) {
    let core = app.state::<Core>().inner().clone();
    let Ok(state) = core.database.dashboard_state() else {
        return;
    };
    let now = chrono::Utc::now();
    let mut refreshed = false;
    for connection in state
        .connections
        .into_iter()
        .filter(|connection| auto_ping::refresh_due(connection, now))
    {
        refresh_one(app, &core, &connection, true).await;
        refreshed = true;
    }
    if refreshed {
        let _ = publish_state(app, &core);
    }
}

/// A coarse class for a refresh error; the message may name an account and stays local.
fn telemetry_error_kind(message: &str) -> &'static str {
    let lower = message.to_lowercase();
    if lower.contains("sign in") || lower.contains("login") || lower.contains("expired") {
        "auth"
    } else if lower.contains("timed out") || lower.contains("timeout") {
        "timeout"
    } else if lower.contains("connect") || lower.contains("dns") || lower.contains("network") {
        "network"
    } else if lower.contains("429") || lower.contains("rate limit") {
        "rate_limited"
    } else if lower.contains("500") || lower.contains("502") || lower.contains("503") {
        "server"
    } else if lower.contains("parse") || lower.contains("json") || lower.contains("unexpected") {
        "parse"
    } else {
        "other"
    }
}

fn publish_state(app: &AppHandle, core: &Core) -> Result<DashboardState, String> {
    let state = core.database.dashboard_state()?;
    let _ = app.emit("quota:updated", &state);
    update_tray_title(app, &state);
    Ok(state)
}

/// The window the menu bar shows: the user's pick while it is valid, else the
/// enabled, visible window with the least quota left. A window past its reset
/// holds an outdated percent, so the automatic choice skips it.
fn tray_window<'a>(
    state: &'a DashboardState,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<(&'a model::ProviderConnection, &'a model::QuotaWindow)> {
    let enabled = || {
        state
            .connections
            .iter()
            .filter(|connection| connection.enabled)
    };
    let picked = state.settings.tray_summary.as_ref().and_then(|summary| {
        let connection = enabled().find(|connection| connection.id == summary.connection_id)?;
        let window = connection
            .windows
            .iter()
            .filter(|window| !connection.hidden_windows.contains(&window.key))
            .filter(|window| !window.is_credit_status())
            .find(|window| window.key == summary.window_key)?;
        Some((connection, window))
    });
    picked.or_else(|| {
        enabled()
            .flat_map(|connection| connection.windows.iter().map(move |w| (connection, w)))
            .filter(|(connection, window)| !connection.hidden_windows.contains(&window.key))
            .filter(|(_, window)| !window.paid && !window.unlimited)
            .filter(|(_, window)| !window.has_reset(now))
            .min_by(|(_, a), (_, b)| a.used_percent.total_cmp(&b.used_percent).reverse())
    })
}

/// Shows one provider logo and its percent left in the menu bar.
fn update_tray_title(app: &AppHandle, state: &DashboardState) {
    let Some(tray) = app.tray_by_id("main-tray") else {
        return;
    };
    let now = chrono::Utc::now();
    match tray_window(state, now) {
        Some((connection, window)) => {
            let _ = tray.set_title(Some(tray_title(window, now)));
            if let Some(icon) = tray_icons::provider_icon(&connection.provider) {
                let _ = tray.set_icon(Some(icon));
            }
        }
        None => {
            let _ = tray.set_title(Some("—"));
            if let Some(icon) = app.default_window_icon() {
                let _ = tray.set_icon(Some(icon.clone()));
            }
        }
    }
}

/// "37%" left, or a dash for a pinned window whose saved percent predates its reset.
fn tray_title(window: &model::QuotaWindow, now: chrono::DateTime<chrono::Utc>) -> String {
    if window.has_reset(now) {
        return "—".to_string();
    }
    let left = (100.0 - window.used_percent).clamp(0.0, 100.0);
    format!("{left:.0}%")
}

fn show_main_window(app: &AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "The main window does not exist.".to_string())?;
    // A regular app while the main window is open, a menu bar app once closed.
    #[cfg(target_os = "macos")]
    let _ = app.set_dock_visibility(true);
    window.show().map_err(|error| error.to_string())?;
    window.unminimize().map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    activate_app();
    window.set_focus().map_err(|error| error.to_string())
}

/// Brings the app to the front. macOS does not activate a relaunch after an
/// update, and an inactive app swallows clicks. Accessory apps never activate
/// on their own.
#[cfg(target_os = "macos")]
fn activate_app() {
    use objc2_app_kit::NSApplication;
    // SAFETY: Tauri runs setup and commands on the main thread.
    let mtm = unsafe { objc2::MainThreadMarker::new_unchecked() };
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
}

fn toggle_popover(app: &AppHandle) {
    trace_tray("toggle popover");
    let Some(window) = app.get_webview_window("popover") else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        trace_tray("hide visible popover");
        let _ = window.hide();
        return;
    }
    // Native/AX activation may arrive before any mouse event. Refresh the
    // positioner's anchor so it also works on the first click and after moving
    // the menu bar to another display.
    if let Some(tray) = app.tray_by_id("main-tray") {
        if let Ok(Some(rect)) = tray.rect() {
            tauri_plugin_positioner::on_tray_event(
                app,
                &TrayIconEvent::Move {
                    id: tray.id().clone(),
                    position: rect.position.to_physical::<f64>(1.0),
                    rect,
                },
            );
        }
    }
    let _ = window.move_window(Position::TrayCenter);
    // A non-activating panel becomes key without activating the app; key, so
    // an outside click makes it lose focus and hide.
    let _ = window.show();
    let _ = window.set_focus();
    trace_tray(&format!(
        "popover visible after show: {:?}",
        window.is_visible()
    ));
}

/// Set `DEVIE_TRAY_TRACE=1` to log tray clicks, activation, and popover
/// visibility to stderr when debugging the menu bar item.
fn trace_tray(message: &str) {
    if std::env::var_os("DEVIE_TRAY_TRACE").is_some() {
        eprintln!("[tray] {message}");
    }
}

fn build_windows(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let main = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Devie AI Quota Tracker")
        .inner_size(1120.0, 760.0)
        .min_inner_size(780.0, 560.0)
        .center();
    // Custom title bar; macOS keeps the traffic lights, which
    // TitleBar.module.scss clears with a left inset.
    #[cfg(target_os = "macos")]
    let main = main
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(20.0, 27.0));
    main.build()?;

    let popover =
        WebviewWindowBuilder::new(app, "popover", WebviewUrl::App("?surface=popover".into()))
            .title("Devie AI Quota Tracker — Quotas")
            .inner_size(POPOVER_WIDTH, 480.0)
            // The popover sizes itself to its content; the user cannot resize or move it.
            .min_inner_size(POPOVER_WIDTH, 120.0)
            .max_inner_size(POPOVER_WIDTH, 760.0)
            .resizable(false)
            .decorations(false)
            // The interface draws a rounded frame on a transparent window.
            .transparent(true);
    #[cfg(target_os = "macos")]
    let popover = popover.effects(
        EffectsBuilder::new()
            .effect(Effect::Popover)
            .radius(12.0)
            .state(EffectState::FollowsWindowActiveState)
            .build(),
    );
    let popover = popover
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(true)
        .visible(false)
        .build()?;
    #[cfg(target_os = "macos")]
    make_non_activating_panel(&popover);
    #[cfg(target_os = "macos")]
    hide_popover_on_outside_click(app.handle().clone(), &popover);
    Ok(())
}

const POPOVER_WIDTH: f64 = 440.0;

/// Turns the popover into a non-activating panel, like a native menu bar popover.
#[cfg(target_os = "macos")]
fn make_non_activating_panel(window: &tauri::WebviewWindow) {
    use objc2::{define_class, runtime::AnyObject, ClassType, MainThreadOnly};
    use objc2_app_kit::{NSPanel, NSWindowCollectionBehavior, NSWindowStyleMask};

    define_class!(
        // A borderless NSPanel refuses key status, which kills hover, tooltips,
        // and focus-lost events. This subclass accepts.
        #[unsafe(super(NSPanel))]
        #[thread_kind = MainThreadOnly]
        #[name = "DevieQuotaPopoverPanel"]
        struct PopoverPanel;

        impl PopoverPanel {
            #[unsafe(method(canBecomeKeyWindow))]
            fn can_become_key_window(&self) -> bool {
                true
            }
        }
    );

    let Ok(pointer) = window.ns_window() else {
        return;
    };
    // SAFETY: the pointer is the live NSWindow of this webview window, and
    // NSPanel only adds behavior on top of NSWindow. tao allocated it as its
    // `TaoWindow` subclass, which carries one extra ivar, so the object is
    // larger than the panel class expects; that ivar stays in place for the
    // life of the window. `object_setClass` is called directly because
    // objc2's `set_class` asserts equal instance sizes in debug builds.
    unsafe {
        objc2::ffi::object_setClass(pointer.cast::<AnyObject>(), PopoverPanel::class());
        let panel = &*(pointer as *const NSPanel);
        panel.setStyleMask(panel.styleMask() | NSWindowStyleMask::NonactivatingPanel);
        panel.setFloatingPanel(true);
        panel.setHidesOnDeactivate(false);
        // A non-key window gets no mouse-moved events, so tooltips never open.
        panel.setAcceptsMouseMovedEvents(true);
        // Shows on every Space, also over a full-screen app. The level stays
        // floating: a higher one ends up under the notch.
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
    }
}

/// A non-activating panel does not always resign key on an outside click, so
/// mouse monitors hide the popover: a global one for other apps, a local one
/// for this app's windows.
#[cfg(target_os = "macos")]
fn hide_popover_on_outside_click(app: AppHandle, popover: &tauri::WebviewWindow) {
    use objc2_app_kit::{NSEvent, NSEventMask};

    let Ok(panel_pointer) = popover.ns_window() else {
        return;
    };
    let panel_pointer = panel_pointer as usize;
    let mask =
        NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown;

    let hide = {
        let app = app.clone();
        move || {
            if let Some(window) = app.get_webview_window("popover") {
                if window.is_visible().unwrap_or(false) {
                    trace_tray("outside click hides popover");
                    let _ = window.hide();
                }
            }
        }
    };

    let global_hide = hide.clone();
    let global = block2::RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| {
        // SAFETY: AppKit keeps the event alive for this monitor callback.
        if !tray_activation::is_primary_click_on_tray(unsafe { event.as_ref() }) {
            global_hide();
        }
    });
    let local = block2::RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| {
        // SAFETY: AppKit hands the monitor a live event for the duration of the call.
        let event_window = unsafe {
            event
                .as_ref()
                .window(objc2::MainThreadMarker::new_unchecked())
        };
        let inside = event_window
            .map(|window| objc2::rc::Retained::as_ptr(&window) as usize == panel_pointer)
            .unwrap_or(false);
        // Preserve visibility until the tray's mouse-up toggle. Otherwise the
        // same click hides the panel here and then opens/focuses it again.
        if !inside && !tray_activation::is_primary_click_on_tray(unsafe { event.as_ref() }) {
            hide();
        }
        event.as_ptr()
    });
    // The monitors live as long as the app.
    if let Some(monitor) = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global) {
        std::mem::forget(monitor);
    }
    // SAFETY: the block returns the event it received, unchanged.
    if let Some(monitor) =
        unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) }
    {
        std::mem::forget(monitor);
    }
}

fn build_tray(app: &tauri::App, locale: &str) -> Result<(), Box<dyn std::error::Error>> {
    let menu = tray_menu(app, locale)?;
    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip(messages::t(locale, "Tray.Tooltip", &[]))
        .title("—")
        // Provider logos keep their colors; a template icon would be a flat square.
        .icon_as_template(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => {
                let _ = show_main_window(app);
            }
            "refresh" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = refresh_all_internal(&app, true).await;
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button,
                button_state,
                ..
            } = &event
            {
                trace_tray(&format!("mouse {button:?} {button_state:?}"));
            }
            tauri_plugin_positioner::on_tray_event(tray.app_handle(), &event);
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                toggle_popover(tray.app_handle());
            }
            #[cfg(target_os = "macos")]
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Right,
                    button_state: MouseButtonState::Down,
                    ..
                }
            ) {
                trace_tray("open right-click menu");
                tray_activation::show_context_menu();
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let _tray = builder.build(app)?;
    #[cfg(target_os = "macos")]
    configure_tray_activation(&_tray)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn configure_tray_activation(tray: &tauri::tray::TrayIcon) -> tauri::Result<()> {
    let app = tray.app_handle().clone();
    tray.with_inner_tray_icon(move |inner| {
        // The native button's default action now opens quotas. Keep right-click
        // explicit instead of tray-icon calling performClick on that button.
        inner.set_show_menu_on_right_click(false);
        if let Some(item) = inner.ns_status_item() {
            tray_activation::install(item, move || {
                trace_tray("native status-item action");
                toggle_popover(&app);
            });
            trace_tray("installed native status-item action");
        }
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_positioner::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            let database = Database::open(app_data_dir.join("devie-quota.sqlite3"))
                .map_err(std::io::Error::other)?;
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .build()?;
            let version = app.package_info().version.to_string();
            let telemetry = telemetry::Telemetry::new(database.clone(), version.clone());
            telemetry.install_panic_hook();
            let previous_version = database.record_run_version(&version).unwrap_or_default();
            app.manage(Core {
                database,
                app_data_dir,
                client,
                logins: LoginSessions::default(),
                refresh_gate: Arc::new(tokio::sync::Mutex::new(())),
                codex_resets: codex_resets::Cache::default(),
                telemetry: telemetry.clone(),
            });
            app.manage(updater::PendingUpdate::default());
            build_windows(app)?;
            #[cfg(target_os = "macos")]
            activate_app();
            let locale = current_language(&app.state::<Core>());
            build_tray(app, &locale)?;
            let settings = app.state::<Core>().database.settings().unwrap_or_default();
            apply_tray_visibility(app.handle(), settings.show_menu_bar_item);
            let connections = app
                .state::<Core>()
                .database
                .dashboard_state()
                .map(|state| state.connections)
                .unwrap_or_default();
            telemetry.capture(
                "app_opened",
                serde_json::json!({
                    "connections": connections.len(),
                    "providers": connections
                        .iter()
                        .map(|connection| connection.provider.as_str())
                        .collect::<std::collections::BTreeSet<_>>(),
                    "update_channel": settings.update_channel.as_str(),
                    "show_menu_bar_item": settings.show_menu_bar_item,
                }),
            );
            if let Some(previous_version) = previous_version {
                telemetry.capture(
                    "app_updated",
                    serde_json::json!({ "previous_version": previous_version }),
                );
            }

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let _ = refresh_all_internal(&handle, false).await;
                    tokio::time::sleep(Duration::from_secs(300)).await;
                }
            });
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    auto_ping_tick(&handle).await;
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                // Closing the window leaves the menu bar item running.
                api.prevent_close();
                let _ = window.hide();
                #[cfg(target_os = "macos")]
                let _ = window.app_handle().set_dock_visibility(false);
            }
            tauri::WindowEvent::Focused(false) if window.label() == "popover" => {
                // On macOS the mouse monitors do this: a full screen Space takes
                // key focus back when its menu bar slides away, and the popover
                // must stay open.
                #[cfg(not(target_os = "macos"))]
                let _ = window.hide();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            get_dashboard_state,
            start_login,
            finish_login,
            cancel_login,
            submit_login_code,
            antigravity_cli_status,
            connect_antigravity_cli,
            remove_connection,
            refresh_all,
            refresh_connection,
            set_connection_enabled,
            rename_connection,
            set_connection_alerts,
            notification_permission_state,
            request_notification_permission,
            send_test_notification,
            set_hidden_windows,
            set_auto_ping,
            use_reset_credit,
            set_tray_summary,
            set_menu_bar_item_visible,
            launch_at_login_enabled,
            set_launch_at_login,
            set_language,
            set_update_channel,
            set_telemetry_enabled,
            updater::fetch_update,
            updater::download_update,
            updater::install_update,
            get_codex_resets_status,
            open_external_url,
            open_main_window,
            hide_popover,
        ])
        .build(tauri::generate_context!())
        .expect("Devie AI Quota Tracker failed to start")
        .run(|app, event| {
            // A Dock click with no visible window reopens the main window.
            if let tauri::RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } = event
            {
                let _ = show_main_window(app);
            }
        });
}

#[cfg(test)]
mod quota_status_tests {
    use super::*;

    fn now() -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339("2026-10-27T12:00:00Z")
            .unwrap()
            .to_utc()
    }

    fn dashboard() -> DashboardState {
        let directory = tempfile::tempdir().unwrap();
        let database = db::Database::open(directory.path().join("test.sqlite3")).unwrap();
        for (id, used) in [("one", 20.0), ("two", 80.0)] {
            database
                .upsert_connections(&[model::NewConnection {
                    id: id.into(),
                    provider: model::Provider::Codex,
                    label: id.into(),
                    source_locator: format!("oauth/codex/{id}"),
                    identity: None,
                }])
                .unwrap();
            database
                .save_reading(
                    id,
                    &model::QuotaReading {
                        source: "fixture".into(),
                        identity: None,
                        reset_credits: None,
                        windows: vec![model::QuotaWindow {
                            key: "session".into(),
                            used_percent: used,
                            ..Default::default()
                        }],
                        observed_at: None,
                        stale: false,
                    },
                )
                .unwrap();
        }
        database.dashboard_state().unwrap()
    }

    #[test]
    fn automatic_tray_picks_most_used_visible_enabled_metered_window() {
        let mut state = dashboard();
        state.connections[0].windows.extend([
            model::QuotaWindow {
                key: "paid".into(),
                used_percent: 100.0,
                paid: true,
                ..Default::default()
            },
            model::QuotaWindow {
                key: "unlimited".into(),
                used_percent: 100.0,
                unlimited: true,
                ..Default::default()
            },
        ]);
        assert_eq!(tray_window(&state, now()).unwrap().0.id, "two");
        state.connections[1].hidden_windows = vec!["session".into()];
        assert_eq!(tray_window(&state, now()).unwrap().0.id, "one");
        state.connections[1].hidden_windows.clear();
        state.connections[1].enabled = false;
        assert_eq!(tray_window(&state, now()).unwrap().0.id, "one");
        state.connections[0].hidden_windows = vec!["session".into()];
        assert!(tray_window(&state, now()).is_none());
    }

    #[test]
    fn a_window_past_its_reset_never_shows_its_saved_percent_in_the_menu_bar() {
        let mut state = dashboard();
        // "two" is the most used, but its window reset an hour ago.
        state.connections[1].windows[0].resets_at = Some("2026-10-27T11:00:00Z".into());
        state.connections[0].windows[0].resets_at = Some("2026-10-27T15:00:00Z".into());
        let (connection, window) = tray_window(&state, now()).unwrap();
        assert_eq!(connection.id, "one");
        assert_eq!(tray_title(window, now()), "80%");

        // A pinned window stays the pick; its outdated percent becomes a dash.
        state.settings.tray_summary = Some(model::TraySummary {
            connection_id: "two".into(),
            window_key: "session".into(),
        });
        let (connection, window) = tray_window(&state, now()).unwrap();
        assert_eq!(connection.id, "two");
        assert_eq!(tray_title(window, now()), "—");

        // With every window past its reset, nothing is left to choose.
        state.settings.tray_summary = None;
        state.connections[0].windows[0].resets_at = Some("2026-10-27T11:59:00Z".into());
        assert!(tray_window(&state, now()).is_none());
    }

    #[test]
    fn explicit_tray_pin_wins_until_hidden_disabled_or_missing() {
        let mut state = dashboard();
        state.settings.tray_summary = Some(model::TraySummary {
            connection_id: "one".into(),
            window_key: "session".into(),
        });
        assert_eq!(tray_window(&state, now()).unwrap().0.id, "one");
        state.connections[0].hidden_windows = vec!["session".into()];
        assert_eq!(tray_window(&state, now()).unwrap().0.id, "two");
        state.connections[0].hidden_windows.clear();
        state.connections[0].enabled = false;
        assert_eq!(tray_window(&state, now()).unwrap().0.id, "two");
        state.connections[0].enabled = true;
        state.settings.tray_summary.as_mut().unwrap().window_key = "removed".into();
        assert_eq!(tray_window(&state, now()).unwrap().0.id, "two");
        state.settings.tray_summary.as_mut().unwrap().connection_id = "removed".into();
        assert_eq!(tray_window(&state, now()).unwrap().0.id, "two");
    }

    #[test]
    fn explicit_pin_can_select_measured_paid_usage_but_empty_dashboard_has_no_summary() {
        let mut state = dashboard();
        state.connections[0].windows[0].paid = true;
        state.connections[0].windows[0].amount = Some(model::QuotaAmount {
            used: Some(2.0),
            total: 10.0,
            unit: Some("USD".into()),
            overage: None,
        });
        state.settings.tray_summary = Some(model::TraySummary {
            connection_id: "one".into(),
            window_key: "session".into(),
        });
        assert_eq!(tray_window(&state, now()).unwrap().0.id, "one");
        state.connections.clear();
        assert!(tray_window(&state, now()).is_none());
    }

    #[test]
    fn hidden_credit_status_survives_storage_and_ignores_an_old_tray_pin() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = db::Database::open(directory.path().join("test.sqlite3")).expect("database");
        database
            .upsert_connections(&[model::NewConnection {
                id: "codex-member".into(),
                provider: model::Provider::Codex,
                label: "Codex member".into(),
                source_locator: "oauth/codex/member".into(),
                identity: None,
            }])
            .expect("connection");
        let reading = oauth::codex::parse_usage(&serde_json::json!({
            "credits": {"has_credits": true, "unlimited": false, "balance": null},
            "spend_control": {"reached": false, "individual_limit": null}
        }))
        .expect("available credits");
        database
            .save_reading("codex-member", &reading)
            .expect("reading");
        database
            .set_tray_summary(Some(&model::TraySummary {
                connection_id: "codex-member".into(),
                window_key: "credits".into(),
            }))
            .expect("old pin");

        let mut state = database.dashboard_state().expect("stored state");
        let credits = &state.connections[0].windows[0];
        assert!(credits.is_credit_status());
        assert_eq!(credits.used_percent, 0.0);
        assert!(tray_window(&state, now()).is_none());

        state.connections[0].windows.push(model::QuotaWindow {
            key: "primary".into(),
            used_percent: 25.0,
            ..Default::default()
        });
        assert_eq!(tray_window(&state, now()).unwrap().1.key, "primary");
    }
}
