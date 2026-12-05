mod backend;

use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Emitter, Manager, State, WindowEvent,
};

#[tauri::command]
fn desktop_layer_status() -> &'static str {
    // The Windows desktop-host integration is intentionally not enabled yet.
    // It must pass an Explorer/Win+D prototype before the window is re-parented.
    "not-integrated"
}

#[tauri::command]
fn backend_status(state: State<'_, backend::AppState>) -> backend::BackendStatus {
    state.status()
}

#[tauri::command]
fn start_spotify_auth(app: tauri::AppHandle) -> Result<(), String> {
    backend::spotify::start_auth(app)
}

#[tauri::command]
fn disconnect_spotify(state: State<'_, backend::AppState>) -> Result<(), String> {
    backend::spotify::disconnect(&state.credential_store).map_err(|error| error.to_string())
}

#[tauri::command]
fn spotify_resume_playback(state: State<'_, backend::AppState>) -> Result<(), String> {
    backend::player::resume(&state.credential_store)
}

#[tauri::command]
fn spotify_pause_playback(state: State<'_, backend::AppState>) -> Result<(), String> {
    backend::player::pause(&state.credential_store)
}

#[tauri::command]
fn spotify_next_track(state: State<'_, backend::AppState>) -> Result<(), String> {
    backend::player::next(&state.credential_store)
}

#[tauri::command]
fn spotify_previous_track(state: State<'_, backend::AppState>) -> Result<(), String> {
    backend::player::previous(&state.credential_store)
}

#[tauri::command]
fn get_spotify_playlists(
    state: State<'_, backend::AppState>,
    offset: u32,
) -> Result<backend::library::PlaylistPage, String> {
    backend::library::get_playlists(&state.credential_store, offset)
}

#[tauri::command]
fn get_spotify_playlist_items(
    state: State<'_, backend::AppState>,
    playlist_id: String,
    offset: u32,
) -> Result<backend::library::PlaylistItemsPage, String> {
    backend::library::get_playlist_items(&state.credential_store, &playlist_id, offset)
}

#[tauri::command]
fn get_spotify_saved_tracks(
    state: State<'_, backend::AppState>,
    offset: u32,
) -> Result<backend::library::SavedTracksPage, String> {
    backend::library::get_saved_tracks(&state.credential_store, offset)
}

#[tauri::command]
fn spotify_open_content(uri: String) -> Result<(), String> {
    backend::library::open_in_spotify(&uri)
}

#[tauri::command]
fn spotify_play_track(
    state: State<'_, backend::AppState>,
    track_uri: String,
) -> Result<(), String> {
    backend::player::play_track(&state.credential_store, &track_uri)
}

#[tauri::command]
async fn detect_windows_media_session() -> Result<Option<backend::smtc::PlaybackSnapshot>, String> {
    tauri::async_runtime::spawn_blocking(backend::smtc::read_spotify_session)
        .await
        .map_err(|error| format!("Windows media detection task failed: {error}"))?
}

#[tauri::command]
fn start_smtc_monitor(
    app: tauri::AppHandle,
    state: State<'_, backend::AppState>,
) -> Result<(), String> {
    let mut monitor = state
        .smtc_monitor
        .lock()
        .map_err(|_| "SMTC monitor state lock is poisoned.".to_string())?;

    if monitor.is_some() {
        return Ok(());
    }

    let event_app = app.clone();
    let started = backend::smtc_monitor::SmtcMonitor::start(move |snapshot| {
        if let Err(error) = event_app.emit("smtc-playback", snapshot) {
            eprintln!("Could not emit SMTC playback update: {error}");
        }
    })?;

    *monitor = Some(started);
    Ok(())
}

#[tauri::command]
fn stop_smtc_monitor(state: State<'_, backend::AppState>) -> Result<(), String> {
    let mut monitor = state
        .smtc_monitor
        .lock()
        .map_err(|_| "SMTC monitor state lock is poisoned.".to_string())?;
    let mut running_monitor = monitor.take();
    drop(monitor);

    if let Some(ref mut running_monitor) = running_monitor {
        running_monitor.stop();
    }

    Ok(())
}

#[tauri::command]
fn minimize_window(window: tauri::WebviewWindow) -> Result<(), String> {
    window.minimize().map_err(|error| error.to_string())
}

#[tauri::command]
fn hide_window(window: tauri::WebviewWindow) -> Result<(), String> {
    window.hide().map_err(|error| error.to_string())
}

#[tauri::command]
fn show_window(app: tauri::AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "Main window not found".to_string())?;

    window.show().map_err(|error| error.to_string())?;
    window.set_focus().map_err(|error| error.to_string())
}

fn tray_icon() -> Image<'static> {
    let mut rgba = vec![0_u8; 16 * 16 * 4];

    for y in 0..16 {
        for x in 0..16 {
            let dx = x as i32 - 7;
            let dy = y as i32 - 7;
            let in_disc = dx * dx + dy * dy <= 49;
            let note_stem = (x == 9 && (3..=10).contains(&y))
                || (x == 8 && y == 10)
                || (x == 10 && y == 3)
                || (x == 11 && y == 4);
            let note_head = (x == 6 && y == 11) || (x == 7 && y == 10);

            if in_disc {
                let offset = (y * 16 + x) * 4;
                let pixel = if note_stem || note_head {
                    [17, 18, 20, 255]
                } else {
                    [182, 242, 197, 255]
                };
                rgba[offset..offset + 4].copy_from_slice(&pixel);
            }
        }
    }

    Image::new_owned(rgba, 16, 16)
}


#[cfg(windows)]
mod native_window_events {
    use std::sync::OnceLock;
    use tauri::{AppHandle, Emitter, Manager};
    use windows::Win32::{
        Foundation::HWND,
        UI::{
            Accessibility::{SetWinEventHook, HWINEVENTHOOK},
            WindowsAndMessaging::{EVENT_SYSTEM_MOVESIZEEND, WINEVENT_OUTOFCONTEXT},
        },
    };

    static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();
    static MAIN_WINDOW_HANDLE: OnceLock<isize> = OnceLock::new();

    pub fn install(app: &AppHandle) -> Result<(), String> {
        let window = app.get_webview_window("main")
            .ok_or_else(|| "Main window not found while installing move-end hook.".to_string())?;
        let hwnd = window.hwnd().map_err(|error| error.to_string())?;

        APP_HANDLE.set(app.clone())
            .map_err(|_| "Native window event hook was already initialized.".to_string())?;
        MAIN_WINDOW_HANDLE.set(hwnd.0 as isize)
            .map_err(|_| "Main window handle was already initialized.".to_string())?;

        let hook: HWINEVENTHOOK = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_MOVESIZEEND,
                EVENT_SYSTEM_MOVESIZEEND,
                None,
                Some(on_window_move_end),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };

        if hook.is_invalid() {
            return Err("Windows could not register the move-end event hook.".to_string());
        }
        Ok(())
    }

    unsafe extern "system" fn on_window_move_end(
        _hook: HWINEVENTHOOK,
        event: u32,
        hwnd: HWND,
        _object_id: i32,
        _child_id: i32,
        _event_thread_id: u32,
        _event_time: u32,
    ) {
        if event != EVENT_SYSTEM_MOVESIZEEND
            || MAIN_WINDOW_HANDLE.get().copied() != Some(hwnd.0 as isize)
        {
            return;
        }

        if let Some(app) = APP_HANDLE.get() {
            if let Err(error) = app.emit("window-move-ended", ()) {
                eprintln!("Could not emit native window move-end event: {error}");
            }
        }
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        if let Err(error) = app.emit("window-restore-requested", ()) {
                            eprintln!("Could not emit window restore request: {error}");
                        }
                    }
                })
                .build(),
        )
        .manage(backend::AppState::new())
        .invoke_handler(tauri::generate_handler![
            desktop_layer_status,
            backend_status,
            start_spotify_auth,
            disconnect_spotify,
            spotify_resume_playback,
            spotify_pause_playback,
            spotify_next_track,
            spotify_previous_track,
            get_spotify_playlists,
            get_spotify_playlist_items,
            get_spotify_saved_tracks,
            spotify_open_content,
            spotify_play_track,
            detect_windows_media_session,
            start_smtc_monitor,
            stop_smtc_monitor,
            minimize_window,
            hide_window,
            show_window
        ])
        .setup(|app| {
            backend::spotify::start_refresh_worker(app.handle().clone());

            #[cfg(windows)]
            if let Err(error) = native_window_events::install(app.handle()) {
                eprintln!("Could not install native window move-end hook: {error}");
            }

            if let Err(error) = app.global_shortcut().register("Ctrl+Alt+Space") {
                eprintln!("Could not register Ctrl+Alt+Space: {error}");
            }

            let show_item =
                MenuItem::with_id(app, "show", "Afficher le widget", true, None::<&str>)?;
            let hide_item = MenuItem::with_id(app, "hide", "Masquer", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &hide_item, &quit_item])?;

            TrayIconBuilder::new()
                .icon(tray_icon())
                .tooltip("Spotify Desktop Widget")
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "hide" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.hide();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            if let Some(window) = app.get_webview_window("main") {
                let window_for_event = window.clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = window_for_event.hide();
                    }
                });
            }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Spotify Desktop Widget");
}
