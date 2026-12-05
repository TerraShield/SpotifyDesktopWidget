//! Event-driven Windows SMTC monitor with a bounded polling fallback.
//!
//! Windows callbacks only signal the worker. WinRT reads and snapshot creation
//! remain on the dedicated MTA worker thread.

use crate::backend::smtc::{read_spotify_session, PlaybackSnapshot};
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};

const RECONCILIATION_INTERVAL: Duration = Duration::from_secs(5);

pub struct SmtcMonitor {
    stop_sender: Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl SmtcMonitor {
    /// Starts the monitor. The callback is invoked on the monitor worker thread.
    pub fn start<F>(on_update: F) -> Result<Self, String>
    where
        F: Fn(Option<PlaybackSnapshot>) + Send + Sync + 'static,
    {
        let (stop_sender, stop_receiver) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("spotify-smtc-monitor".into())
            .spawn(move || {
                if let Err(error) = run_monitor(stop_receiver, on_update) {
                    eprintln!("SMTC monitor stopped: {error}");
                }
            })
            .map_err(|error| format!("Could not start SMTC monitor thread: {error}"))?;

        Ok(Self {
            stop_sender,
            worker: Some(worker),
        })
    }

    /// Requests a graceful stop and waits for the worker to release WinRT events.
    pub fn stop(&mut self) {
        let _ = self.stop_sender.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for SmtcMonitor {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
fn run_monitor<F>(stop: Receiver<()>, on_update: F) -> Result<(), String>
where
    F: Fn(Option<PlaybackSnapshot>) + Send + Sync + 'static,
{
    use windows::{
        Foundation::TypedEventHandler,
        Media::Control::{
            GlobalSystemMediaTransportControlsSession,
            GlobalSystemMediaTransportControlsSessionManager,
        },
        Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED},
    };

    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|error| format!("Windows COM initialization failed: {error}"))?;
    }
    let _com_apartment = ComApartment;

    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .map_err(|error| format!("Could not access Windows media sessions: {error}"))?
        .join()
        .map_err(|error| format!("Windows media session request failed: {error}"))?;

    let (signal_sender, signal_receiver) = mpsc::channel();
    let sessions_sender = signal_sender.clone();
    let sessions_token = manager
        .SessionsChanged(TypedEventHandler::new(move |_, _| {
            let _ = sessions_sender.send(());
            Ok(())
        }))
        .map_err(|error| format!("Could not subscribe to Windows session changes: {error}"))?;

    let current_sender = signal_sender.clone();
    let current_token = match manager.CurrentSessionChanged(TypedEventHandler::new(move |_, _| {
        let _ = current_sender.send(());
        Ok(())
    })) {
        Ok(token) => token,
        Err(error) => {
            let _ = manager.RemoveSessionsChanged(sessions_token);
            return Err(format!("Could not subscribe to current-session changes: {error}"));
        }
    };

    let mut subscribed_session: Option<SessionSubscription> = None;
    let mut last_snapshot: Option<PlaybackSnapshot> = None;

    // Initial read, then event-driven refreshes with a five-second safety net.
    let mut should_refresh = true;
    loop {
        if !should_refresh {
            match signal_receiver.recv_timeout(RECONCILIATION_INTERVAL) {
                Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }

        match stop.try_recv() {
            Ok(()) | Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }

        if let Err(error) = refresh_session_subscription(
            &manager,
            &signal_sender,
            &mut subscribed_session,
        ) {
            eprintln!("SMTC event subscription refresh failed: {error}");
        }

        match read_spotify_session() {
            Ok(snapshot) => {
                if !snapshots_equivalent(last_snapshot.as_ref(), snapshot.as_ref()) {
                    on_update(snapshot.clone());
                    last_snapshot = snapshot;
                } else if let (Some(previous), Some(current)) =
                    (last_snapshot.as_mut(), snapshot.as_ref())
                {
                    // Keep the worker's timeline fresh without emitting on every poll.
                    previous.position_ms = current.position_ms;
                    previous.timeline_updated_at_unix_ms = current.timeline_updated_at_unix_ms;
                }
            }
            Err(error) => eprintln!("SMTC snapshot refresh failed: {error}"),
        }

        should_refresh = false;
    }

    if let Some(subscription) = subscribed_session.take() {
        subscription.unsubscribe();
    }
    let _ = manager.RemoveCurrentSessionChanged(current_token);
    let _ = manager.RemoveSessionsChanged(sessions_token);

    Ok(())
}

#[cfg(windows)]
fn refresh_session_subscription(
    manager: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,
    sender: &Sender<()>,
    current: &mut Option<SessionSubscription>,
) -> Result<(), String> {
    use windows::{
        Foundation::TypedEventHandler,
        Media::Control::GlobalSystemMediaTransportControlsSession,
    };

    let sessions = manager
        .GetSessions()
        .map_err(|error| format!("Could not enumerate Windows media sessions: {error}"))?;
    let mut spotify_session: Option<GlobalSystemMediaTransportControlsSession> = None;

    for index in 0..sessions
        .Size()
        .map_err(|error| format!("Could not read Windows media session count: {error}"))?
    {
        let session = sessions
            .GetAt(index)
            .map_err(|error| format!("Could not read Windows media session: {error}"))?;
        let app_id = session
            .SourceAppUserModelId()
            .map_err(|error| format!("Could not read media session application ID: {error}"))?
            .to_string();

        if app_id.to_ascii_lowercase().contains("spotify") {
            spotify_session = Some(session);
            break;
        }
    }

    if let Some(existing) = current.as_ref() {
        if spotify_session.as_ref().is_some_and(|session| session == &existing.session) {
            return Ok(());
        }
    }

    if let Some(existing) = current.take() {
        existing.unsubscribe();
    }

    let Some(session) = spotify_session else {
        return Ok(());
    };

    let media_sender = sender.clone();
    let media_token = session
        .MediaPropertiesChanged(TypedEventHandler::new(move |_, _| {
            let _ = media_sender.send(());
            Ok(())
        }))
        .map_err(|error| format!("Could not subscribe to media-property changes: {error}"))?;

    let playback_sender = sender.clone();
    let playback_token = match session.PlaybackInfoChanged(TypedEventHandler::new(move |_, _| {
        let _ = playback_sender.send(());
        Ok(())
    })) {
        Ok(token) => token,
        Err(error) => {
            let _ = session.RemoveMediaPropertiesChanged(media_token);
            return Err(format!("Could not subscribe to playback changes: {error}"));
        }
    };

    let timeline_sender = sender.clone();
    let timeline_token = match session.TimelinePropertiesChanged(TypedEventHandler::new(
        move |_, _| {
            let _ = timeline_sender.send(());
            Ok(())
        },
    )) {
        Ok(token) => token,
        Err(error) => {
            let _ = session.RemovePlaybackInfoChanged(playback_token);
            let _ = session.RemoveMediaPropertiesChanged(media_token);
            return Err(format!("Could not subscribe to timeline changes: {error}"));
        }
    };

    *current = Some(SessionSubscription {
        session,
        media_token,
        playback_token,
        timeline_token,
    });
    Ok(())
}

#[cfg(windows)]
struct SessionSubscription {
    session: windows::Media::Control::GlobalSystemMediaTransportControlsSession,
    media_token: i64,
    playback_token: i64,
    timeline_token: i64,
}

#[cfg(windows)]
impl SessionSubscription {
    fn unsubscribe(self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.media_token);
        let _ = self.session.RemovePlaybackInfoChanged(self.playback_token);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.timeline_token);
    }
}

#[cfg(windows)]
struct ComApartment;

#[cfg(windows)]
impl Drop for ComApartment {
    fn drop(&mut self) {
        use windows::Win32::System::Com::CoUninitialize;
        unsafe {
            CoUninitialize();
        }
    }
}

#[cfg(not(windows))]
fn run_monitor<F>(_stop: Receiver<()>, _on_update: F) -> Result<(), String>
where
    F: Fn(Option<PlaybackSnapshot>) + Send + Sync + 'static,
{
    Err("Windows media session monitoring is only available on Windows.".into())
}

#[cfg(not(windows))]
fn refresh_session_subscription(
    _manager: &(),
    _sender: &Sender<()>,
    _current: &mut Option<()>,
) -> Result<(), String> {
    Err("Windows media session monitoring is only available on Windows.".into())
}

#[cfg(windows)]
fn snapshots_equivalent(
    previous: Option<&PlaybackSnapshot>,
    current: Option<&PlaybackSnapshot>,
) -> bool {
    match (previous, current) {
        (None, None) => true,
        (Some(left), Some(right)) => {
            left.source_app_id == right.source_app_id
                && left.title == right.title
                && left.artist == right.artist
                && left.album == right.album
                && left.duration_ms == right.duration_ms
                && left.is_playing == right.is_playing
        }
        _ => false,
    }
}

use std::sync::mpsc::TryRecvError;
