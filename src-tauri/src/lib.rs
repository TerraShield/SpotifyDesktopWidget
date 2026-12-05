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
fn start_custom_window_drag(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        native_window_drag::start(app, window)
    }

    #[cfg(not(windows))]
    {
        let _ = (app, window);
        Err("Custom window dragging is only available on Windows.".to_string())
    }
}

#[tauri::command]
fn set_retracted_window(
    window: tauri::WebviewWindow,
    height: u32,
) -> Result<(), String> {
    use tauri::{PhysicalPosition, PhysicalSize};

    let monitor = match window.current_monitor().map_err(|error| error.to_string())? {
        Some(monitor) => monitor,
        None => window
            .primary_monitor()
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "No display monitor is available.".to_string())?,
    };

    let monitor_position = monitor.position();
    let monitor_size = monitor.size();

    window
        .set_min_size(PhysicalSize::new(1, 1))
        .map_err(|error| error.to_string())?;
    window
        .set_always_on_top(true)
        .map_err(|error| error.to_string())?;
    window
        .set_resizable(false)
        .map_err(|error| error.to_string())?;
    window
        .set_size(PhysicalSize::new(monitor_size.width, height))
        .map_err(|error| error.to_string())?;
    window
        .set_position(PhysicalPosition::new(
            monitor_position.x,
            monitor_position.y,
        ))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn restore_normal_window(window: tauri::WebviewWindow) -> Result<(), String> {
    window
        .set_always_on_top(false)
        .map_err(|error| error.to_string())?;
    window
        .set_resizable(true)
        .map_err(|error| error.to_string())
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
mod native_window_drag {
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        thread,
        time::Duration,
    };

    use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetCursorPos(point: *mut Point) -> i32;
        fn GetAsyncKeyState(key: i32) -> i16;
        fn SetWindowPos(
            hwnd: isize,
            insert_after: isize,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> i32;
    }

    const VK_LBUTTON: i32 = 0x01;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const POSITION_FLAGS: u32 = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;

    static DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);

    pub fn start(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
        if DRAG_ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Ok(());
        }

        let start_result = (|| {
            let hwnd = window.hwnd().map_err(|error| error.to_string())?;
            let origin = window.outer_position().map_err(|error| error.to_string())?;
            let mut cursor = Point::default();

            if unsafe { GetCursorPos(&mut cursor) } == 0 {
                return Err("Windows could not read the cursor position.".to_string());
            }

            Ok((hwnd.0 as isize, origin, cursor))
        })();

        let (hwnd, origin, initial_cursor) = match start_result {
            Ok(values) => values,
            Err(error) => {
                DRAG_ACTIVE.store(false, Ordering::Release);
                return Err(error);
            }
        };

        thread::Builder::new()
            .name("spotify-widget-window-drag".to_string())
            .spawn(move || {
                let offset_x = initial_cursor.x.saturating_sub(origin.x);
                let offset_y = initial_cursor.y.saturating_sub(origin.y);
                let mut last_position = (origin.x, origin.y);

                loop {
                    if (unsafe { GetAsyncKeyState(VK_LBUTTON) } as u16) & 0x8000 == 0 {
                        break;
                    }

                    let mut cursor = Point::default();
                    if unsafe { GetCursorPos(&mut cursor) } == 0 {
                        break;
                    }

                    let next_position = (
                        cursor.x.saturating_sub(offset_x),
                        cursor.y.saturating_sub(offset_y),
                    );

                    if next_position != last_position {
                        let moved = unsafe {
                            SetWindowPos(
                                hwnd,
                                0,
                                next_position.0,
                                next_position.1,
                                0,
                                0,
                                POSITION_FLAGS,
                            )
                        };

                        if moved == 0 {
                            break;
                        }
                        last_position = next_position;
                    }

                    // Poll independently of React/WebView rendering for low-latency tracking.
                    thread::sleep(Duration::from_millis(8));
                }

                DRAG_ACTIVE.store(false, Ordering::Release);
                if let Err(error) = app.emit("window-move-ended", ()) {
                    eprintln!("Could not emit custom window move-end event: {error}");
                }
            })
            .map_err(|error| {
                DRAG_ACTIVE.store(false, Ordering::Release);
                format!("Could not start the native window-drag worker: {error}")
            })?;

        Ok(())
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
            start_custom_window_drag,
            set_retracted_window,
            restore_normal_window,
            minimize_window,
            hide_window,
            show_window
        ])
        .setup(|app| {
            backend::spotify::start_refresh_worker(app.handle().clone());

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
