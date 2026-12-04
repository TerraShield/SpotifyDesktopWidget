use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

const SPOTIFY_APP_ID_FRAGMENT: &str = "spotify";
const WINDOWS_EPOCH_OFFSET_SECONDS: i64 = 11_644_473_600;
const MAX_INTERPOLATION_AGE_MS: u64 = 10_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackSnapshot {
    pub source_app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub position_ms: u64,
    pub is_playing: bool,
    pub playback_status: String,
    pub timeline_updated_at_unix_ms: Option<i64>,
}

/// Reads the Spotify session exposed by Windows System Media Transport Controls.
///
/// This is intentionally a one-shot probe. A long-lived event-driven monitor will be
/// introduced only after this API has been validated on supported Windows versions.
#[cfg(windows)]
pub fn read_spotify_session() -> Result<Option<PlaybackSnapshot>, String> {
    use windows::{
        Media::Control::{
            GlobalSystemMediaTransportControlsSession,
            GlobalSystemMediaTransportControlsSessionManager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus,
        },
        Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
    };

    // WinRT calls require COM initialization on the calling thread.
    // The blocking Tauri worker is not the UI thread, so MTA is appropriate here.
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

    let sessions = manager
        .GetSessions()
        .map_err(|error| format!("Could not enumerate Windows media sessions: {error}"))?;

    let mut selected: Option<(
        GlobalSystemMediaTransportControlsSession,
        String,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    )> = None;

    for index in 0..sessions
        .Size()
        .map_err(|error| format!("Could not read Windows media session count: {error}"))?
    {
        let session = sessions
            .GetAt(index)
            .map_err(|error| format!("Could not read Windows media session: {error}"))?;

        let source_app_id = session
            .SourceAppUserModelId()
            .map_err(|error| format!("Could not read media session application ID: {error}"))?
            .to_string();

        if !source_app_id
            .to_ascii_lowercase()
            .contains(SPOTIFY_APP_ID_FRAGMENT)
        {
            continue;
        }

        let playback_status = session
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackStatus())
            .map_err(|error| format!("Could not read Spotify playback status: {error}"))?;

        if playback_status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
            selected = Some((session, source_app_id, playback_status));
            break;
        }

        if selected.is_none() {
            selected = Some((session, source_app_id, playback_status));
        }
    }

    let Some((session, source_app_id, playback_status)) = selected else {
        return Ok(None);
    };

    let media = session
        .TryGetMediaPropertiesAsync()
        .map_err(|error| format!("Could not request Spotify track metadata: {error}"))?
        .join()
        .map_err(|error| format!("Could not read Spotify track metadata: {error}"))?;

    let timeline = session
        .GetTimelineProperties()
        .map_err(|error| format!("Could not read Spotify playback timeline: {error}"))?;

    let title = media
        .Title()
        .map_err(|error| format!("Could not read Spotify track title: {error}"))?
        .to_string();
    let artist = media
        .Artist()
        .map_err(|error| format!("Could not read Spotify artist: {error}"))?
        .to_string();
    let album = media
        .AlbumTitle()
        .map_err(|error| format!("Could not read Spotify album: {error}"))?
        .to_string();

    let start_ticks = timeline
        .StartTime()
        .map_err(|error| format!("Could not read Spotify timeline start: {error}"))?
        .Duration;
    let end_ticks = timeline
        .EndTime()
        .map_err(|error| format!("Could not read Spotify timeline end: {error}"))?
        .Duration;
    let position_ticks = timeline
        .Position()
        .map_err(|error| format!("Could not read Spotify position: {error}"))?
        .Duration;
    let updated_ticks = timeline
        .LastUpdatedTime()
        .map_err(|error| format!("Could not read Spotify timeline timestamp: {error}"))?
        .UniversalTime;

    let duration_ms = ticks_to_milliseconds(end_ticks.saturating_sub(start_ticks));
    let raw_position_ms = ticks_to_milliseconds(position_ticks);
    let is_playing =
        playback_status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;

    let timeline_updated_at_unix_ms = windows_time_to_unix_ms(updated_ticks);
    let age_ms = timeline_updated_at_unix_ms
        .and_then(|updated| current_unix_ms().checked_sub(updated))
        .filter(|age| *age >= 0)
        .map(|age| age as u64);

    let position_ms =
        interpolate_position_ms(raw_position_ms, duration_ms, is_playing, age_ms);

    Ok(Some(PlaybackSnapshot {
        source_app_id,
        title,
        artist,
        album,
        duration_ms,
        position_ms,
        is_playing,
        playback_status: format!("{playback_status:?}"),
        timeline_updated_at_unix_ms,
    }))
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
pub fn read_spotify_session() -> Result<Option<PlaybackSnapshot>, String> {
    Err("Windows media session detection is only available on Windows.".into())
}

fn ticks_to_milliseconds(ticks: i64) -> u64 {
    if ticks <= 0 {
        0
    } else {
        (ticks / 10_000) as u64
    }
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or_default()
}

fn windows_time_to_unix_ms(windows_ticks: i64) -> Option<i64> {
    let unix_ticks = windows_ticks.checked_sub(WINDOWS_EPOCH_OFFSET_SECONDS * 10_000_000)?;
    Some(unix_ticks / 10_000)
}

fn interpolate_position_ms(
    position_ms: u64,
    duration_ms: u64,
    is_playing: bool,
    age_ms: Option<u64>,
) -> u64 {
    let elapsed = if is_playing {
        age_ms.unwrap_or_default().min(MAX_INTERPOLATION_AGE_MS)
    } else {
        0
    };

    position_ms
        .saturating_add(elapsed)
        .min(if duration_ms > 0 {
            duration_ms
        } else {
            u64::MAX
        })
}

#[cfg(test)]
mod tests {
    use super::interpolate_position_ms;

    #[test]
    fn paused_position_is_not_interpolated() {
        assert_eq!(
            interpolate_position_ms(12_000, 180_000, false, Some(4_000)),
            12_000
        );
    }

    #[test]
    fn playing_position_uses_elapsed_time_since_windows_update() {
        assert_eq!(
            interpolate_position_ms(12_000, 180_000, true, Some(1_500)),
            13_500
        );
    }

    #[test]
    fn interpolation_is_bounded_when_windows_timestamp_is_stale() {
        assert_eq!(
            interpolate_position_ms(12_000, 180_000, true, Some(60_000)),
            22_000
        );
    }

    #[test]
    fn interpolated_position_never_exceeds_track_duration() {
        assert_eq!(
            interpolate_position_ms(179_500, 180_000, true, Some(2_000)),
            180_000
        );
    }
}
