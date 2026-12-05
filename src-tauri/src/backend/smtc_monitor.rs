//! Event-driven Windows SMTC monitor with a bounded polling fallback.
//!
//! Windows callbacks only signal the worker. WinRT reads and snapshot creation
//! remain on the dedicated MTA worker thread.

use crate::backend::smtc::{read_spotify_session, PlaybackSnapshot};
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError},
    thread::{self, JoinHandle},
    time::Duration,
};

const RECONCILIATION_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MonitorSignal {
    Refresh,
    Stop,
}

pub struct SmtcMonitor {
    signal_sender: SyncSender<MonitorSignal>,
    worker: Option<JoinHandle<()>>,
}

impl SmtcMonitor {
    /// Starts the monitor and waits for successful Windows initialization.
    /// The callback is invoked on the monitor worker thread.
    pub fn start<F>(on_update: F) -> Result<Self, String>
    where
        F: Fn(Option<PlaybackSnapshot>) + Send + Sync + 'static,
    {
        let (signal_sender, signal_receiver) = mpsc::sync_channel(1);
        let (startup_sender, startup_receiver) = mpsc::sync_channel(1);

        let worker_signal_sender = signal_sender.clone();
        let worker = thread::Builder::new()
            .name("spotify-smtc-monitor".into())
            .spawn(move || {
                if let Err(error) = run_monitor(
                    signal_receiver,
                    worker_signal_sender,
                    on_update,
                    startup_sender,
                ) {
                    eprintln!("SMTC monitor stopped: {error}");
                }
            })
            .map_err(|error| format!("Could not start SMTC monitor thread: {error}"))?;

        match startup_receiver.recv() {
            Ok(Ok(())) => Ok(Self {
                signal_sender,
                worker: Some(worker),
            }),
            Ok(Err(error)) => {
                let _ = worker.join();
                Err(error)
            }
            Err(_) => {
                let _ = worker.join();
                Err("SMTC monitor exited before completing startup.".into())
            }
        }
    }

    /// Requests an immediate graceful stop and waits for event cleanup.
    pub fn stop(&mut self) {
        // A full channel can contain only a coalesced Refresh signal.
        // send() waits until the worker consumes it, then queues Stop.
        let _ = self.signal_sender.send(MonitorSignal::Stop);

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
fn run_monitor<F>(
    signals: Receiver<MonitorSignal>,
    event_sender: SyncSender<MonitorSignal>,
    on_update: F,
    startup: SyncSender<Result<(), String>>,
) -> Result<(), String>
where
    F: Fn(Option<PlaybackSnapshot>) + Send + Sync + 'static,
{
    let mut startup = Some(startup);
    let result = run_monitor_inner(signals, event_sender, on_update, &mut startup);

    // If initialization failed before the startup acknowledgement,
    // propagate the original error to SmtcMonitor::start().
    if let Err(error) = &result {
        if let Some(sender) = startup.take() {
            let _ = sender.send(Err(error.clone()));
        }
    }

    result
}

#[cfg(windows)]
fn run_monitor_inner<F>(
    signals: Receiver<MonitorSignal>,
    event_sender: SyncSender<MonitorSignal>,
    on_update: F,
    startup: &mut Option<SyncSender<Result<(), String>>>,
) -> Result<(), String>
where
    F: Fn(Option<PlaybackSnapshot>) + Send + Sync + 'static,
{
    use windows::{
        Foundation::TypedEventHandler,
        Media::Control::GlobalSystemMediaTransportControlsSessionManager,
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

    let sessions_sender = event_sender.clone();
    let sessions_handler = TypedEventHandler::new(move |_, _| {
        signal_refresh(&sessions_sender);
        Ok(())
    });
    let sessions_token = manager
        .SessionsChanged(&sessions_handler)
        .map_err(|error| format!("Could not subscribe to Windows session changes: {error}"))?;

    let current_sender = event_sender.clone();
    let current_handler = TypedEventHandler::new(move |_, _| {
        signal_refresh(&current_sender);
        Ok(())
    });
    let current_token = match manager.CurrentSessionChanged(&current_handler) {
        Ok(token) => token,
        Err(error) => {
            let _ = manager.RemoveSessionsChanged(sessions_token);
            return Err(format!(
                "Could not subscribe to current-session changes: {error}"
            ));
        }
    };

    let mut subscribed_session: Option<SessionSubscription> = None;

    // Establish the initial Spotify session subscription before reporting
    // successful startup to the caller.
    if let Err(error) =
        refresh_session_subscription(&manager, &event_sender, &mut subscribed_session)
    {
        if let Some(subscription) = subscribed_session.take() {
            subscription.unsubscribe();
        }
        let _ = manager.RemoveCurrentSessionChanged(current_token);
        let _ = manager.RemoveSessionsChanged(sessions_token);
        return Err(format!(
            "Could not initialize Spotify session monitoring: {error}"
        ));
    }

    // start() can now safely return Ok.
    if let Some(sender) = startup.take() {
        if sender.send(Ok(())).is_err() {
            if let Some(subscription) = subscribed_session.take() {
                subscription.unsubscribe();
            }
            let _ = manager.RemoveCurrentSessionChanged(current_token);
            let _ = manager.RemoveSessionsChanged(sessions_token);
            return Err("SMTC monitor startup receiver was dropped.".into());
        }
    }

    // Publish the initial snapshot.
    match read_spotify_session() {
        Ok(snapshot) => on_update(snapshot),
        Err(error) => eprintln!("Initial SMTC snapshot failed: {error}"),
    }

    loop {
        match signals.recv_timeout(RECONCILIATION_INTERVAL) {
            Ok(MonitorSignal::Stop) => break,
            Ok(MonitorSignal::Refresh) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        if let Err(error) =
            refresh_session_subscription(&manager, &event_sender, &mut subscribed_session)
        {
            eprintln!("SMTC event subscription refresh failed: {error}");
        }

        match read_spotify_session() {
            Ok(snapshot) => on_update(snapshot),
            Err(error) => eprintln!("SMTC snapshot refresh failed: {error}"),
        }
    }

    // Always release session and manager event registrations.
    if let Some(subscription) = subscribed_session.take() {
        subscription.unsubscribe();
    }
    let _ = manager.RemoveCurrentSessionChanged(current_token);
    let _ = manager.RemoveSessionsChanged(sessions_token);

    Ok(())
}

#[cfg(windows)]
fn signal_refresh(sender: &SyncSender<MonitorSignal>) {
    match sender.try_send(MonitorSignal::Refresh) {
        Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
    }
}

#[cfg(windows)]
fn refresh_session_subscription(
    manager: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,
    sender: &SyncSender<MonitorSignal>,
    current: &mut Option<SessionSubscription>,
) -> Result<(), String> {
    use windows::{
        Foundation::TypedEventHandler,
        Media::Control::{
            GlobalSystemMediaTransportControlsSession,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus,
        },
    };

    let sessions = manager
        .GetSessions()
        .map_err(|error| format!("Could not enumerate Windows media sessions: {error}"))?;

    let mut selected_session: Option<GlobalSystemMediaTransportControlsSession> = None;
    let mut playing_session: Option<GlobalSystemMediaTransportControlsSession> = None;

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

        if !app_id.to_ascii_lowercase().contains("spotify") {
            continue;
        }

        let playback_status = session
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackStatus())
            .map_err(|error| format!("Could not read Spotify playback status: {error}"))?;

        if playback_status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
            playing_session = Some(session);
            break;
        }

        if selected_session.is_none() {
            selected_session = Some(session);
        }
    }

    let spotify_session = playing_session.or(selected_session);

    if let Some(existing) = current.as_ref() {
        if spotify_session
            .as_ref()
            .is_some_and(|session| session == &existing.session)
        {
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
    let media_handler = TypedEventHandler::new(move |_, _| {
        signal_refresh(&media_sender);
        Ok(())
    });
    let media_token = session
        .MediaPropertiesChanged(&media_handler)
        .map_err(|error| format!("Could not subscribe to media-property changes: {error}"))?;

    let playback_sender = sender.clone();
    let playback_handler = TypedEventHandler::new(move |_, _| {
        signal_refresh(&playback_sender);
        Ok(())
    });
    let playback_token = match session.PlaybackInfoChanged(&playback_handler) {
        Ok(token) => token,
        Err(error) => {
            let _ = session.RemoveMediaPropertiesChanged(media_token);
            return Err(format!("Could not subscribe to playback changes: {error}"));
        }
    };

    let timeline_sender = sender.clone();
    let timeline_handler = TypedEventHandler::new(move |_, _| {
        signal_refresh(&timeline_sender);
        Ok(())
    });
    let timeline_token = match session.TimelinePropertiesChanged(&timeline_handler) {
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
fn run_monitor<F>(
    _signals: Receiver<MonitorSignal>,
    _event_sender: SyncSender<MonitorSignal>,
    _on_update: F,
    startup: SyncSender<Result<(), String>>,
) -> Result<(), String>
where
    F: Fn(Option<PlaybackSnapshot>) + Send + Sync + 'static,
{
    let error = "Windows media session monitoring is only available on Windows.".to_string();
    let _ = startup.send(Err(error.clone()));
    Err(error)
}
