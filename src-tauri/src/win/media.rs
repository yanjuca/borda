use crate::win::com::run_winrt_mta;
use base64::Engine;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::{Buffer, InputStreamOptions};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaState {
    pub available: bool,
    pub is_playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_app: String,
    pub thumbnail_data_url: Option<String>,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
}

impl Default for MediaState {
    fn default() -> Self {
        Self {
            available: false,
            is_playing: false,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            source_app: String::new(),
            thumbnail_data_url: None,
            can_play_pause: false,
            can_next: false,
            can_previous: false,
        }
    }
}

struct ArtCache {
    key: String,
    data_url: Option<String>,
}

static ART_CACHE: Lazy<Mutex<ArtCache>> = Lazy::new(|| {
    Mutex::new(ArtCache {
        key: String::new(),
        data_url: None,
    })
});

fn friendly_source_name(raw_id: &str) -> String {
    let lower = raw_id.to_lowercase();
    if lower.contains("spotify") {
        return "Spotify".to_string();
    }
    if lower.contains("firefox") {
        return "Firefox".to_string();
    }
    if lower.contains("chrome") || lower.contains("helium") {
        return "Navegador".to_string();
    }
    if lower.contains("msedge") {
        return "Edge".to_string();
    }
    if lower.contains("vlc") {
        return "VLC".to_string();
    }
    if lower.contains("music") || lower.contains("zune") {
        return "Mídia".to_string();
    }
    let clean = raw_id
        .rsplit('\\')
        .next()
        .unwrap_or(raw_id)
        .split('!')
        .next()
        .unwrap_or(raw_id)
        .trim_end_matches(".exe");
    if clean.is_empty() {
        "Reprodutor".to_string()
    } else {
        clean.to_string()
    }
}

fn read_thumbnail_data_url(
    thumb_ref: &windows::Storage::Streams::IRandomAccessStreamReference,
) -> Option<String> {
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as usize;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }

    let content_type = stream
        .ContentType()
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "image/png".to_string());
    let mime = if content_type.starts_with("image/") {
        content_type
    } else {
        "image/png".to_string()
    };

    let buf = Buffer::Create(size as u32).ok()?;
    let read_buf = stream
        .ReadAsync(&buf, size as u32, InputStreamOptions::ReadAhead)
        .ok()?
        .get()
        .ok()?;

    let len = read_buf.Length().ok()? as usize;
    if len == 0 {
        return None;
    }

    let reader = windows::Storage::Streams::DataReader::FromBuffer(&read_buf).ok()?;
    let mut bytes = vec![0u8; len];
    reader.ReadBytes(&mut bytes).ok()?;

    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{};base64,{}", mime, encoded))
}

fn query_media_state_mta() -> MediaState {
    let Ok(manager_op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
        return MediaState::default();
    };
    let Ok(manager) = manager_op.get() else {
        return MediaState::default();
    };

    let session = match manager.GetCurrentSession() {
        Ok(s) => s,
        Err(_) => {
            // Fall back to first available session if Windows has no "current" focus session
            let Ok(sessions) = manager.GetSessions() else {
                return MediaState::default();
            };
            if sessions.Size().unwrap_or(0) == 0 {
                return MediaState::default();
            }
            match sessions.GetAt(0) {
                Ok(s) => s,
                Err(_) => return MediaState::default(),
            }
        }
    };

    let Ok(props_op) = session.TryGetMediaPropertiesAsync() else {
        return MediaState::default();
    };
    let Ok(props) = props_op.get() else {
        return MediaState::default();
    };

    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
    let album = props.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();

    if title.trim().is_empty() && artist.trim().is_empty() {
        return MediaState::default();
    }

    let playback_info = session.GetPlaybackInfo().ok();
    let is_playing = playback_info
        .as_ref()
        .and_then(|p| p.PlaybackStatus().ok())
        .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let controls = playback_info.as_ref().and_then(|p| p.Controls().ok());
    let can_play_pause = controls
        .as_ref()
        .and_then(|c| c.IsPlayPauseToggleEnabled().ok())
        .unwrap_or(true);
    let can_next = controls
        .as_ref()
        .and_then(|c| c.IsNextEnabled().ok())
        .unwrap_or(true);
    let can_previous = controls
        .as_ref()
        .and_then(|c| c.IsPreviousEnabled().ok())
        .unwrap_or(true);

    let source_raw = session
        .SourceAppUserModelId()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let source_app = friendly_source_name(&source_raw);

    let cache_key = format!("{}|{}|{}", title, artist, album);
    let thumbnail_data_url = {
        let cached = ART_CACHE.lock();
        if cached.key == cache_key {
            cached.data_url.clone()
        } else {
            drop(cached);
            let loaded = props
                .Thumbnail()
                .ok()
                .and_then(|r| read_thumbnail_data_url(&r));
            let mut guard = ART_CACHE.lock();
            guard.key = cache_key;
            guard.data_url = loaded.clone();
            loaded
        }
    };

    MediaState {
        available: true,
        is_playing,
        title,
        artist,
        album,
        source_app,
        thumbnail_data_url,
        can_play_pause,
        can_next,
        can_previous,
    }
}

pub fn get_media_state() -> MediaState {
    run_winrt_mta(1200, query_media_state_mta).unwrap_or_default()
}

pub fn media_command(cmd: &str) -> Result<(), String> {
    let cmd_owned = cmd.to_string();
    run_winrt_mta(1200, move || {
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .map_err(|e| e.to_string())?
            .get()
            .map_err(|e| e.to_string())?;

        let session = manager
            .GetCurrentSession()
            .or_else(|_| {
                manager
                    .GetSessions()
                    .and_then(|list| list.GetAt(0))
            })
            .map_err(|e| e.to_string())?;

        match cmd_owned.as_str() {
            "play_pause" => {
                let _ = session.TryTogglePlayPauseAsync().and_then(|op| op.get());
            }
            "next" => {
                let _ = session.TrySkipNextAsync().and_then(|op| op.get());
            }
            "previous" => {
                let _ = session.TrySkipPreviousAsync().and_then(|op| op.get());
            }
            _ => return Err(format!("Comando de mídia desconhecido: {}", cmd_owned)),
        }
        Ok(())
    })
    .unwrap_or_else(|| Err("Tempo esgotado no controle de mídia".to_string()))
}
