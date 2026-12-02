//! Saved settings (a small JSON file in the user's app-data folder).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::audio::Source;
use crate::proto::{Codec, DEFAULT_BITRATE};

/// Player queue limits (ms). Defaults 0 / 100 ms.
pub const BUFFER_MIN_DEFAULT_MS: u32 = 0;
pub const BUFFER_MAX_DEFAULT_MS: u32 = 100;
pub const BUFFER_MIN_RANGE: (u32, u32) = (0, 300);
pub const BUFFER_MAX_RANGE: (u32, u32) = (5, 1000);
/// Volume boost bounds (dB).
pub const BOOST_MAX_DB: f32 = 15.0;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PlayerMode {
    #[default]
    Playback,
    Mic,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub device_name: String,
    pub server_enabled: bool,
    pub source: Source,
    pub low_latency_capture: bool,
    pub continuous_capture: bool,
    pub player_mode: PlayerMode,
    pub player_output: Option<String>,
    pub mic_output: Option<String>,
    pub buffer_min_ms: u32,
    pub buffer_max_ms: u32,
    pub boost_db: f32,
    pub compression: bool,
    pub bitrate: i32,
    pub last_address: String,
    pub launch_on_startup: bool,
    pub start_minimized: bool,
    pub minimize_on_close: bool,
    /// Minimizing hides the window to the system tray instead of the taskbar.
    pub minimize_to_tray: bool,
    pub instance_id: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            device_name: default_name(),
            server_enabled: true,
            source: Source::DefaultOutput,
            low_latency_capture: true,
            continuous_capture: true,
            player_mode: PlayerMode::Playback,
            player_output: None,
            mic_output: None,
            buffer_min_ms: BUFFER_MIN_DEFAULT_MS,
            buffer_max_ms: BUFFER_MAX_DEFAULT_MS,
            boost_db: 0.0,
            compression: true,
            bitrate: DEFAULT_BITRATE,
            last_address: String::new(),
            launch_on_startup: false,
            start_minimized: false,
            minimize_on_close: false,
            minimize_to_tray: true,
            instance_id: 0,
        }
    }
}

impl Settings {
    pub fn codec(&self) -> Codec {
        if self.compression { Codec::Opus } else { Codec::Pcm }
    }

    pub fn output_for_mode(&self) -> Option<String> {
        match self.player_mode {
            PlayerMode::Playback => self.player_output.clone(),
            PlayerMode::Mic => self.mic_output.clone(),
        }
    }
}

pub fn default_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "My computer".into())
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))
    })?;
    Some(base.join("PhoneSpeaketh").join("settings.json"))
}

pub fn load() -> Settings {
    let mut s: Settings = path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if s.instance_id == 0 {
        s.instance_id = random_id();
    }
    s.buffer_min_ms = s.buffer_min_ms.clamp(BUFFER_MIN_RANGE.0, BUFFER_MIN_RANGE.1);
    s.buffer_max_ms = s.buffer_max_ms.clamp(BUFFER_MAX_RANGE.0, BUFFER_MAX_RANGE.1).max(s.buffer_min_ms + 5);
    s.boost_db = s.boost_db.clamp(0.0, BOOST_MAX_DB);
    s
}

pub fn save(s: &Settings) {
    if let Some(p) = path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(b) = serde_json::to_vec_pretty(s) {
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(tmp, p);
            }
        }
    }
}

fn random_id() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1));
    h.write_u32(std::process::id());
    h.finish() | 1
}

/// Launch at sign-in (Windows: the current user's Run key).
#[cfg(windows)]
pub fn set_launch_on_startup(on: bool) -> Result<(), String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .map_err(|e| e.to_string())?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let cmd = format!("\"{}\" --autostart", exe.display());
        key.set_value("PhoneSpeaketh", &cmd).map_err(|e| e.to_string())
    } else {
        match key.delete_value("PhoneSpeaketh") {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(not(windows))]
pub fn set_launch_on_startup(_on: bool) -> Result<(), String> {
    Err("Only available on Windows".into())
}
