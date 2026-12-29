//! The app shell. Windows and Android share everything here except how the
//! identity key is sealed and how Bluetooth is reached.

#[cfg_attr(windows, path = "protector_windows.rs")]
#[cfg_attr(target_os = "android", path = "protector_android.rs")]
mod protector;

#[cfg_attr(not(target_os = "android"), path = "saver_desktop.rs")]
#[cfg_attr(target_os = "android", path = "saver_android.rs")]
mod saver;
mod updates;
#[cfg(target_os = "android")]
mod updater_android;
#[cfg(windows)]
mod desktop_windows;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod background_android;
#[cfg(target_os = "android")]
mod bluetooth_android;
#[cfg(target_os = "android")]
mod location_android;

use std::{path::PathBuf, sync::Arc, time::Duration};

use base64::{Engine, prelude::BASE64_STANDARD};
use finalhope_core::{
    AlertNote, CoreError, FileList, Found, GroupMessage, Message, News, Node, SharedPlace,
    Snapshot, console::Output,
};
use tauri::{AppHandle, Emitter, Manager, State};

/// Stable error code shown to the interface. Never holds paths or private data.
type Code = &'static str;

struct AppState(Result<Node, Code>);

impl AppState {
    fn with<T>(&self, work: impl FnOnce(&Node) -> Result<T, CoreError>) -> Result<T, Code> {
        let node = self.0.as_ref().map_err(|code| *code)?;
        work(node).map_err(|error| error.code())
    }

    /// Makes a change and returns what the interface should now show.
    fn change(&self, work: impl FnOnce(&Node) -> Result<(), CoreError>) -> Result<Snapshot, Code> {
        self.with(|node| {
            work(node)?;
            let snapshot = node.snapshot()?;
            #[cfg(target_os = "android")]
            background_android::follow(&snapshot);
            Ok(snapshot)
        })
    }
}

/// Flashes the taskbar button, and for an alert the window too.
#[cfg(windows)]
fn draw_attention(app: &AppHandle, news: News) {
    use tauri::UserAttentionType::{Critical, Informational};
    let urgency = match news {
        News::Message => Informational,
        News::Alert => Critical,
    };
    if let Some(window) = app.get_webview_window("main")
        && !window.is_focused().unwrap_or(true)
    {
        let _ = window.request_user_attention(Some(urgency));
    }
}

/// A Windows notification about what arrived, unless the window is in front. It names the
/// sender and shows the text only if the person chose that in Settings.
#[cfg(windows)]
fn announce(app: &AppHandle, arrival: &finalhope_core::Arrival) {
    use tauri_plugin_notification::NotificationExt;
    draw_attention(app, arrival.news);
    let in_front = app
        .get_webview_window("main")
        .is_some_and(|window| window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false));
    if in_front {
        return;
    }
    let plain = match arrival.news {
        News::Message => "New message",
        News::Alert => "Emergency alert from a contact",
    };
    let _ = app
        .notification()
        .builder()
        .title(arrival.from.as_deref().unwrap_or("FINAL-HOPE"))
        .body(arrival.text.as_deref().unwrap_or(plain))
        .show();
}

#[tauri::command(async)]
fn load(state: State<'_, AppState>) -> Result<Snapshot, Code> {
    state.change(|_| Ok(()))
}

#[tauri::command(async)]
fn create_profile(state: State<'_, AppState>, username: String) -> Result<Snapshot, Code> {
    state.change(|node| node.create_profile(&username))
}

/// Saves the sealed backup in Downloads and returns the name it got.
#[tauri::command(async)]
fn export_backup(app: AppHandle, state: State<'_, AppState>, passphrase: String) -> Result<String, Code> {
    let file = state.with(|node| node.export_backup(&passphrase))?;
    let day = chrono_free_day();
    state.with(|_| saver::save_bytes(&app, &format!("finalhope-backup-{day}.fhb"), &file))
}

/// Today's date as YYYY-MM-DD in UTC, without another dependency.
fn chrono_free_day() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs() / 86_400) as i64;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[tauri::command(async)]
fn restore_backup(state: State<'_, AppState>, file: String, passphrase: String) -> Result<Snapshot, Code> {
    let file = BASE64_STANDARD.decode(file).map_err(|_| "backup_not_one")?;
    state.change(|node| node.restore_backup(&file, &passphrase))
}

#[tauri::command(async)]
fn rename(state: State<'_, AppState>, username: String) -> Result<Snapshot, Code> {
    state.change(|node| node.rename(&username))
}

#[tauri::command(async)]
fn set_reduced_motion(state: State<'_, AppState>, enabled: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_reduced_motion(enabled))
}

#[tauri::command(async)]
fn set_background(state: State<'_, AppState>, enabled: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_background(enabled))
}

#[tauri::command(async)]
fn set_shows_typing(state: State<'_, AppState>, enabled: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_shows_typing(enabled))
}

/// A wrong PIN changes the snapshot too: the next try may have to wait.
#[tauri::command(async)]
fn unlock_app(state: State<'_, AppState>, pin: String) -> Result<Snapshot, Code> {
    state.with(|node| node.unlock(&pin))?;
    state.change(|_| Ok(()))
}

#[tauri::command(async)]
fn set_app_lock(state: State<'_, AppState>, current: Option<String>, pin: Option<String>) -> Result<Snapshot, Code> {
    state.change(|node| node.set_app_lock(current.as_deref(), pin.as_deref()))
}

#[tauri::command(async)]
fn set_notification_detail(state: State<'_, AppState>, detail: String) -> Result<Snapshot, Code> {
    state.change(|node| node.set_notification_detail(&detail))
}

#[tauri::command(async)]
fn set_shows_seen(state: State<'_, AppState>, enabled: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_shows_seen(enabled))
}

#[tauri::command(async)]
fn set_keep_days(state: State<'_, AppState>, days: u32) -> Result<Snapshot, Code> {
    state.change(|node| node.set_keep_days(days))
}

#[tauri::command(async)]
fn typing(state: State<'_, AppState>, id: String, now: bool) -> Result<(), Code> {
    state.with(|node| node.typing(&id, now))
}

#[tauri::command(async)]
fn set_relay(state: State<'_, AppState>, enabled: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_relay(enabled))
}

#[tauri::command(async)]
fn set_lan(state: State<'_, AppState>, enabled: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_lan(enabled))
}

#[tauri::command(async)]
fn set_bluetooth(state: State<'_, AppState>, enabled: bool) -> Result<Snapshot, Code> {
    let snapshot = state.change(|node| node.set_bluetooth(enabled))?;
    if enabled {
        ask_for_bluetooth();
    }
    Ok(snapshot)
}

/// The system asks the person, or turns Bluetooth on if it lets apps do that.
fn ask_for_bluetooth() {
    #[cfg(target_os = "android")]
    bluetooth_android::fix();
    #[cfg(windows)]
    finalhope_ble::turn_on();
}

/// What is missing for finding others over Bluetooth, if the person can fix it.
#[tauri::command(async)]
fn bluetooth_needs() -> Option<&'static str> {
    #[cfg(target_os = "android")]
    return bluetooth_android::needs();
    #[cfg(not(target_os = "android"))]
    None
}

/// Choices that belong to the device rather than to the profile. `None`: not on this system.
#[derive(serde::Serialize)]
struct SystemOptions {
    notifications: Option<bool>,
    unrestricted: Option<bool>,
    starts_with_windows: Option<bool>,
    stays_in_tray: Option<bool>,
    checks_updates: Option<bool>,
}

/// Where the device's own choices are kept.
#[cfg_attr(not(windows), allow(dead_code))]
struct Folder(Option<PathBuf>);

#[tauri::command(async)]
fn system_options(folder: State<'_, Folder>) -> SystemOptions {
    let checks_updates = folder.0.as_deref().map(updates::checks_by_itself);
    #[cfg(target_os = "android")]
    return SystemOptions {
        notifications: background_android::notifications_allowed(),
        unrestricted: background_android::unrestricted(),
        starts_with_windows: None,
        stays_in_tray: None,
        checks_updates,
    };
    #[cfg(windows)]
    return SystemOptions {
        notifications: None,
        unrestricted: None,
        starts_with_windows: Some(desktop_windows::starts_with_windows()),
        stays_in_tray: folder.0.as_deref().map(desktop_windows::stays_in_tray),
        checks_updates,
    };
    #[cfg(not(any(windows, target_os = "android")))]
    SystemOptions { notifications: None, unrestricted: None, starts_with_windows: None, stays_in_tray: None, checks_updates }
}

#[tauri::command(async)]
fn set_checks_updates(app: AppHandle, folder: State<'_, Folder>, enabled: bool) -> Result<(), Code> {
    let place = folder.0.as_deref().ok_or("storage_unavailable")?;
    if !updates::set_checks_by_itself(place, enabled) {
        return Err("not_possible");
    }
    if enabled {
        look_for_updates(app);
    }
    Ok(())
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<updates::Update, Code> {
    updates::check(&app.package_info().version.to_string()).await
}

/// Downloads the file, checks it, and hands it to the system's installer.
#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), Code> {
    // Nothing about the file comes from the page: the app asks GitHub again and takes only a newer
    // release of this project, with the name, address, size and SHA-256 checked there.
    let mine = app.package_info().version.to_string();
    let update = updates::check(&mine).await?;
    let file = match update.file {
        Some(file) if update.newer => file,
        _ => return Err("not_possible"),
    };
    #[cfg(target_os = "android")]
    let folder = updater_android::folder().ok_or("storage_unavailable")?;
    #[cfg(not(target_os = "android"))]
    let folder = std::env::temp_dir().join("finalhope-update");
    let path = updates::fetch(&file, &folder).await?;
    #[cfg(target_os = "android")]
    {
        let _ = &app;
        updater_android::install(&path);
    }
    #[cfg(windows)]
    {
        std::process::Command::new(&path).spawn().map_err(|_| "not_possible")?;
        app.exit(0);
    }
    #[cfg(not(any(windows, target_os = "android")))]
    let _ = (app, path);
    Ok(())
}

/// With the person's permission, looks once a day and announces a newer version.
fn look_for_updates(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let Some(folder) = app.try_state::<Folder>().and_then(|folder| folder.0.clone()) else { return };
            if !updates::checks_by_itself(&folder) {
                return;
            }
            if updates::due(&folder) {
                let mine = app.package_info().version.to_string();
                if let Ok(update) = updates::check(&mine).await {
                    updates::looked(&folder);
                    if update.newer {
                        let _ = app.emit("update", &update);
                        #[cfg(target_os = "android")]
                        background_android::update_ready(&update.version);
                        #[cfg(windows)]
                        draw_attention(&app, News::Message);
                    }
                }
            }
            tokio_sleep(Duration::from_secs(60 * 60)).await;
        }
    });
}

async fn tokio_sleep(time: Duration) {
    // A blocking thread, so the app needs no timer of its own.
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(time)).await;
}

/// Opens a system screen: "notifications" or "battery" on Android.
#[tauri::command(async)]
fn open_system(which: String) -> Result<(), Code> {
    #[cfg(target_os = "android")]
    {
        let screen = match which.as_str() {
            "notifications" => 0,
            "battery" => 1,
            _ => return Err("not_possible"),
        };
        background_android::open_settings(screen);
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = which;
        Err("not_possible")
    }
}

/// Android's share sheet, for a contact code. The page itself has none there.
#[tauri::command(async)]
fn share_text(text: String) -> Result<(), Code> {
    if text.len() > 2000 {
        return Err("not_possible");
    }
    #[cfg(target_os = "android")]
    {
        background_android::share(&text);
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = text;
        Err("not_possible")
    }
}

#[tauri::command(async)]
fn set_starts_with_windows(enabled: bool) -> Result<(), Code> {
    #[cfg(windows)]
    return desktop_windows::set_starts_with_windows(enabled).then_some(()).ok_or("not_possible");
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("not_possible")
    }
}

#[tauri::command(async)]
fn set_stays_in_tray(app: AppHandle, folder: State<'_, Folder>, enabled: bool) -> Result<(), Code> {
    let _ = (&app, &folder, enabled);
    #[cfg(windows)]
    {
        let folder = folder.0.as_deref().ok_or("storage_unavailable")?;
        if !desktop_windows::set_stays_in_tray(folder, enabled) {
            return Err("not_possible");
        }
        show_tray(&app, enabled);
        Ok(())
    }
    #[cfg(not(windows))]
    Err("not_possible")
}

/// The tray icon exists only while the person wants the app to stay there.
#[cfg(windows)]
fn show_tray(app: &AppHandle, wanted: bool) {
    use tauri::{
        menu::{Menu, MenuItem},
        tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    };
    const ID: &str = "finalhope";
    if !wanted {
        let _ = app.remove_tray_by_id(ID);
        return;
    }
    if app.tray_by_id(ID).is_some() {
        return;
    }
    let made = (|| -> tauri::Result<()> {
        let open = MenuItem::with_id(app, "open", "Open FINAL-HOPE", true, None::<&str>)?;
        let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
        let menu = Menu::with_items(app, &[&open, &quit])?;
        let mut tray = TrayIconBuilder::with_id(ID).tooltip("FINAL-HOPE").menu(&menu).show_menu_on_left_click(false);
        if let Some(icon) = app.default_window_icon() {
            tray = tray.icon(icon.clone());
        }
        tray.on_menu_event(|app, event| match event.id().as_ref() {
            "open" => bring_back(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                bring_back(tray.app_handle());
            }
        })
        .build(app)?;
        Ok(())
    })();
    let _ = made;
}

#[cfg(windows)]
fn bring_back(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[tauri::command(async)]
fn fix_bluetooth() {
    ask_for_bluetooth();
}

#[tauri::command(async)]
fn set_internet(state: State<'_, AppState>, enabled: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_internet(enabled))
}

#[tauri::command(async)]
fn add_by_code(state: State<'_, AppState>, code: String) -> Result<Snapshot, Code> {
    state.change(|node| node.add_by_code(&code))
}

/// The animated picture: a number from 1 to 10, or 0 for none.
#[tauri::command(async)]
fn set_picture(state: State<'_, AppState>, picture: u32) -> Result<Snapshot, Code> {
    state.change(|node| node.set_picture(picture))
}

#[tauri::command(async)]
fn set_shows_last_seen(state: State<'_, AppState>, shown: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_shows_last_seen(shown))
}

#[tauri::command(async)]
fn set_auto_download(state: State<'_, AppState>, enabled: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_auto_download(enabled))
}

/// Counts and times shown when a person's name is tapped.
#[tauri::command(async)]
fn contact_info(state: State<'_, AppState>, id: String) -> Result<finalhope_core::ContactInfo, Code> {
    state.with(|node| node.contact_info(&id))
}

#[tauri::command(async)]
fn set_findable_by_name(state: State<'_, AppState>, enabled: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_findable_by_name(enabled))
}

/// The contact code found under a username. Waits for the lookup server.
#[tauri::command(async)]
fn find_by_name(state: State<'_, AppState>, name: String) -> Result<String, Code> {
    state.with(|node| node.find_by_name(&name))
}

#[tauri::command(async)]
fn stop_expecting(state: State<'_, AppState>, id: String) -> Result<Snapshot, Code> {
    state.change(|node| node.stop_expecting(&id))
}

#[tauri::command(async)]
fn connect_to(state: State<'_, AppState>, address: String) -> Result<Snapshot, Code> {
    state.change(|node| node.connect_to(&address))
}

#[tauri::command(async)]
fn add_contact(state: State<'_, AppState>, id: String) -> Result<Snapshot, Code> {
    state.change(|node| node.add_contact(&id))
}

#[tauri::command(async)]
fn block_contact(state: State<'_, AppState>, id: String) -> Result<Snapshot, Code> {
    state.change(|node| node.block_contact(&id))
}

#[tauri::command(async)]
fn set_verified(state: State<'_, AppState>, id: String, verified: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_verified(&id, verified))
}

#[tauri::command(async)]
fn messages(state: State<'_, AppState>, id: String, limit: u32) -> Result<Vec<Message>, Code> {
    state.with(|node| node.latest_messages(&id, limit))
}

#[tauri::command(async)]
fn search(state: State<'_, AppState>, words: String) -> Result<Vec<Found>, Code> {
    state.with(|node| node.search(&words))
}

#[tauri::command(async)]
fn set_muted(state: State<'_, AppState>, id: String, muted: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.set_muted(&id, muted))
}

#[tauri::command(async)]
fn send_text(state: State<'_, AppState>, id: String, text: String) -> Result<(), Code> {
    state.with(|node| node.send_text(&id, &text))
}

#[tauri::command(async)]
fn send_reply(state: State<'_, AppState>, id: String, text: String, reply_to: String) -> Result<(), Code> {
    state.with(|node| node.send_reply(&id, &text, &reply_to))
}

#[tauri::command(async)]
fn delete_messages(state: State<'_, AppState>, id: String) -> Result<Snapshot, Code> {
    state.change(|node| node.delete_messages(&id))
}

#[tauri::command(async)]
fn delete_message(
    state: State<'_, AppState>,
    chat: String,
    message: String,
    outgoing: bool,
) -> Result<Snapshot, Code> {
    state.change(|node| node.delete_message(&chat, &message, outgoing))
}

#[tauri::command(async)]
fn files(state: State<'_, AppState>) -> Result<FileList, Code> {
    state.with(Node::files)
}

/// Returns the media type and the content in base64.
#[tauri::command(async)]
fn picture(
    state: State<'_, AppState>,
    id: String,
    message: String,
) -> Result<(&'static str, String), Code> {
    let picture = state.with(|node| node.picture(&id, &message))?;
    Ok((picture.kind, BASE64_STANDARD.encode(picture.bytes)))
}

/// The page reads the file that the person chose and hands it over in parts.
/// It never learns or chooses a path.
#[tauri::command(async)]
fn begin_file(
    state: State<'_, AppState>,
    id: String,
    name: String,
    size: u64,
) -> Result<u64, Code> {
    state.with(|node| node.begin_file(&id, &name, size))
}

#[tauri::command(async)]
fn add_file_part(state: State<'_, AppState>, token: u64, part: String) -> Result<(), Code> {
    let part = BASE64_STANDARD.decode(part).map_err(|_| "file_changed")?;
    state.with(|node| node.add_file_part(token, &part))
}

#[tauri::command(async)]
fn finish_file(state: State<'_, AppState>, token: u64) -> Result<(), Code> {
    state.with(|node| node.finish_file(token))
}

#[tauri::command(async)]
fn drop_file(state: State<'_, AppState>, token: u64) -> Result<(), Code> {
    state.with(|node| {
        node.drop_file(token);
        Ok(())
    })
}

#[tauri::command(async)]
fn answer_file(
    state: State<'_, AppState>,
    id: String,
    message: String,
    outgoing: bool,
    answer: String,
) -> Result<Snapshot, Code> {
    state.change(|node| node.answer_file(&id, &message, outgoing, &answer))
}

/// Saves a received file in Downloads. Returns its name there. It is never
/// opened, and never replaces another file.
#[tauri::command(async)]
fn save_file(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    message: String,
) -> Result<String, Code> {
    state.with(|node| saver::save(&app, node, &id, &message))
}

/// Finds this device's position. It is shown to the person and sent to nobody.
#[tauri::command(async)]
fn find_place() -> Result<SharedPlace, Code> {
    #[cfg(target_os = "android")]
    return location_android::find();
    // Windows would ask a service on the internet, so there people type it in.
    #[cfg(not(target_os = "android"))]
    Err("place_unavailable")
}

#[tauri::command(async)]
fn send_place(state: State<'_, AppState>, id: String, place: SharedPlace) -> Result<(), Code> {
    state.with(|node| node.send_place(&id, &place))
}

#[tauri::command(async)]
fn send_alert(state: State<'_, AppState>, alert: String, text: String) -> Result<Snapshot, Code> {
    state.change(|node| node.send_alert(&alert, &text))
}

#[tauri::command(async)]
fn alerts(state: State<'_, AppState>) -> Result<Vec<AlertNote>, Code> {
    state.with(Node::alerts)
}

#[tauri::command(async)]
fn create_group(
    state: State<'_, AppState>,
    name: String,
    people: Vec<String>,
) -> Result<String, Code> {
    state.with(|node| node.create_group(&name, &people))
}

#[tauri::command(async)]
fn invite_to_group(
    state: State<'_, AppState>,
    group: String,
    id: String,
) -> Result<Snapshot, Code> {
    state.change(|node| node.invite_to_group(&group, &id))
}

#[tauri::command(async)]
fn remove_from_group(
    state: State<'_, AppState>,
    group: String,
    id: String,
) -> Result<Snapshot, Code> {
    state.change(|node| node.remove_from_group(&group, &id))
}

#[tauri::command(async)]
fn answer_group(state: State<'_, AppState>, group: String, join: bool) -> Result<Snapshot, Code> {
    state.change(|node| node.answer_group(&group, join))
}

#[tauri::command(async)]
fn group_messages(
    state: State<'_, AppState>,
    group: String,
    limit: u32,
) -> Result<Vec<GroupMessage>, Code> {
    state.with(|node| node.latest_group_messages(&group, limit))
}

#[tauri::command(async)]
fn send_group_text(state: State<'_, AppState>, group: String, text: String) -> Result<(), Code> {
    state.with(|node| node.send_group_text(&group, &text))
}

#[tauri::command(async)]
fn run_console(state: State<'_, AppState>, input: String) -> Result<Output, Code> {
    state.with(|node| Ok(node.console(&input)))
}

#[cfg(windows)]
fn bluetooth_roles() -> finalhope_ble::Roles {
    // Lets tests try one side of a link at a time. Not present in release builds.
    #[cfg(debug_assertions)]
    match std::env::var("FINALHOPE_TEST_BLUETOOTH").as_deref() {
        Ok("find") => return finalhope_ble::Roles::OnlyFind,
        Ok("be-found") => return finalhope_ble::Roles::OnlyBeFound,
        _ => {}
    }
    finalhope_ble::Roles::Both
}

fn data_folder(app: &tauri::App) -> Result<PathBuf, Code> {
    // Lets tests use a separate profile. Not present in release builds.
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("FINALHOPE_TEST_DATA") {
        return Ok(path.into());
    }
    app.path()
        .app_local_data_dir()
        .map(|path| path.join("data"))
        .map_err(|_| "storage_unavailable")
}

/// The page asks for the microphone only after the app's own dialog said yes, so the
/// WebView's own bubble, which shows an address, is never shown for it. Other kinds keep
/// the WebView's default. Also turns off the browser's right-click menu and keys.
// SAFETY: COM calls on the WebView the closure is handed, on its own thread; the
// handler only reads the request kind and sets its state.
#[cfg(windows)]
#[allow(unsafe_code)]
fn answer_permissions(window: &tauri::WebviewWindow) {
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
            COREWEBVIEW2_PERMISSION_STATE_ALLOW, ICoreWebView2Settings3,
        },
        PermissionRequestedEventHandler,
    };
    use windows_core::Interface;
    let _ = window.with_webview(|webview| unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        // No browser right-click menu (Back, Refresh, Print) and no browser keys
        // (reload, print, find): this is an app, not a web page.
        if let Ok(settings) = core.Settings() {
            let _ = settings.SetAreDefaultContextMenusEnabled(false);
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings3>() {
                let _ = settings.SetAreBrowserAcceleratorKeysEnabled(false);
            }
        }
        let handler = PermissionRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
            args.PermissionKind(&mut kind)?;
            if kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE {
                args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
            }
            Ok(())
        }));
        let mut token = Default::default();
        let _ = core.add_PermissionRequested(&handler, &mut token);
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_notification::init());
    builder
        .setup(|app| {
            let handle: AppHandle = app.handle().clone();
            // Windows blocks incoming connections by default, so there the app
            // only connects outwards instead of asking about the firewall.
            let listen = cfg!(target_os = "android");
            let node = data_folder(app).and_then(|folder| {
                Node::open(&folder, Box::new(protector::Protector), listen, move || {
                    let _ = handle.emit("changed", ());
                })
                .map_err(|error| error.code())
            });
            if let Ok(node) = &node {
                #[cfg(windows)]
                {
                    let handle = app.handle().clone();
                    node.notify_with(move |arrival| announce(&handle, &arrival));
                }
                #[cfg(target_os = "android")]
                node.notify_with(|arrival| {
                    background_android::arrived(arrival.news == News::Alert, arrival.from.as_deref(), arrival.text.as_deref())
                });
                #[cfg(windows)]
                node.use_bluetooth(Arc::new(finalhope_ble::WindowsRadio(bluetooth_roles())));
                #[cfg(target_os = "android")]
                node.use_bluetooth(Arc::new(bluetooth_android::Phone));
            }
            app.manage(AppState(node));
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                answer_permissions(&window);
            }
            let folder = data_folder(app).ok();
            #[cfg(windows)]
            if let Some(folder) = &folder {
                let tray = desktop_windows::stays_in_tray(folder);
                show_tray(app.handle(), tray);
                if tray
                    && std::env::args().any(|argument| argument == desktop_windows::HIDDEN)
                    && let Some(window) = app.get_webview_window("main")
                {
                    let _ = window.hide();
                }
            }
            app.manage(Folder(folder));
            look_for_updates(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load,
            create_profile,
            rename,
            export_backup,
            restore_backup,
            set_reduced_motion,
            set_background,
            set_relay,
            set_shows_typing,
            set_shows_seen,
            set_notification_detail,
            unlock_app,
            set_app_lock,
            typing,
            set_keep_days,
            send_alert,
            alerts,
            set_lan,
            set_bluetooth,
            bluetooth_needs,
            fix_bluetooth,
            set_internet,
            add_by_code,
            set_findable_by_name,
            set_picture,
            set_shows_last_seen,
            set_auto_download,
            contact_info,
            find_by_name,
            stop_expecting,
            connect_to,
            add_contact,
            block_contact,
            set_verified,
            messages,
            search,
            set_muted,
            send_text,
            send_reply,
            delete_messages,
            delete_message,
            files,
            picture,
            begin_file,
            add_file_part,
            finish_file,
            drop_file,
            answer_file,
            save_file,
            find_place,
            send_place,
            create_group,
            invite_to_group,
            remove_from_group,
            answer_group,
            group_messages,
            send_group_text,
            run_console,
            system_options,
            open_system,
            set_starts_with_windows,
            set_stays_in_tray,
            set_checks_updates,
            check_update,
            install_update,
            share_text
        ])
        .on_window_event(|window, event| {
            // With the tray on, closing the window only hides it.
            #[cfg(windows)]
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let keep = window
                    .try_state::<Folder>()
                    .and_then(|folder| folder.0.as_deref().map(desktop_windows::stays_in_tray))
                    .unwrap_or(false);
                if keep {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            let _ = (window, event);
        })
        .build(tauri::generate_context!())
        .expect("the FINAL-HOPE window could not be started")
        .run(|app, event| {
            #[cfg(target_os = "android")]
            follow_activity(app, &event);
            let _ = (app, event);
        });
}

/// With background use on, the app outlives its screen: swiping it away must
/// not stop the messages, and opening it again needs a new page.
#[cfg(target_os = "android")]
fn follow_activity(app: &AppHandle, event: &tauri::RunEvent) {
    match event {
        tauri::RunEvent::ExitRequested { api, .. } if background_android::is_running() => {
            api.prevent_exit();
        }
        tauri::RunEvent::ActivityRequested { activity_id, .. } => {
            if let Some(config) = app.config().app.windows.first() {
                let _ = tauri::WebviewWindowBuilder::from_config(app, config)
                    .and_then(|window| window.activity_id(*activity_id).build());
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    /// Release builds shrink the Kotlin code and drop classes that only Rust
    /// calls. Without a keep rule such a call fails only in the released app.
    #[test]
    fn every_kotlin_class_rust_calls_is_kept_in_release_builds() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let rules = std::fs::read_to_string(root.join("gen/android/app/proguard-rules.pro")).unwrap();
        let mut called = Vec::new();
        for entry in std::fs::read_dir(root.join("src")).unwrap() {
            let source = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            for part in source.split("with_class(\"").skip(1).chain(source.split("=> \"").skip(1)) {
                let name: String = part.chars().take_while(char::is_ascii_alphanumeric).collect();
                if part[name.len()..].starts_with('"') && name.starts_with(char::is_uppercase) {
                    called.push(name);
                }
            }
        }
        assert!(called.iter().any(|name| name == "Updater"), "{called:?}");
        for name in called {
            let rule = format!("-keep class app.finalhope.messenger.{name} {{ *; }}");
            assert!(rules.contains(&rule), "no keep rule for {name}");
        }
    }
}
