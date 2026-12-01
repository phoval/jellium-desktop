use jfn_mailbox::Mailbox;
use jfn_platform_abi::{
    LogicalSize, PhysicalSize, ScreenName, WindowDecorations, WindowPlacement, WindowPos,
};
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::thread::{self, JoinHandle};

mod hardware_decode;
pub use hardware_decode::{HWDEC_DEFAULT, Hwdec, UnknownHwdec, hwdec_options};

const DEVICE_NAME_MAX: usize = 64;

#[derive(Clone, Debug, Default)]
pub struct JfnWindowGeometry {
    pub logical: Option<LogicalSize>,
    pub physical: Option<PhysicalSize>,
    pub placement: Option<WindowPlacement>,
    pub maximized: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StartupWindowMode {
    #[default]
    Remember,
    Windowed,
    Maximized,
    Fullscreen,
}

impl StartupWindowMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Remember => "remember",
            Self::Windowed => "windowed",
            Self::Maximized => "maximized",
            Self::Fullscreen => "fullscreen",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "remember" => Some(Self::Remember),
            "windowed" => Some(Self::Windowed),
            "maximized" => Some(Self::Maximized),
            "fullscreen" => Some(Self::Fullscreen),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HdrMode {
    #[default]
    Auto,
    Enabled,
    Disabled,
}

impl HdrMode {
    /// The mpv `target-colorspace-hint` option value for live updates.
    pub fn as_mpv_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Enabled => "yes",
            Self::Disabled => "no",
        }
    }

    /// Boot-time override for `target-colorspace-hint`. `None` for `Auto` so
    /// the user's `mpv.conf` stays in charge when untouched.
    pub fn boot_override(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::Enabled => Some("yes"),
            Self::Disabled => Some("no"),
        }
    }
}

#[derive(Clone, Debug)]
struct SettingsData {
    server_url: String,
    hwdec: Hwdec,
    hdr_mode: HdrMode,
    deband: bool,
    smooth_motion: bool,
    demuxer_cache_size: String,
    startup_window_mode: StartupWindowMode,
    audio_passthrough: String,
    audio_channels: String,
    log_level: String,
    device_name: String,
    window: JfnWindowGeometry,
    audio_exclusive: bool,
    disable_gpu_compositing: bool,
    transparent_titlebar: bool,
    force_transcoding: bool,
    disabled_video_codecs: Vec<String>,
    window_decorations: Option<WindowDecorations>,
    hide_scrollbar: bool,
    always_on_top: bool,
    check_for_updates: bool,
    ignored_update_version: String,
}

impl Default for SettingsData {
    fn default() -> Self {
        Self {
            server_url: String::new(),
            hwdec: Hwdec::default(),
            hdr_mode: HdrMode::default(),
            deband: false,
            smooth_motion: false,
            demuxer_cache_size: String::new(),
            startup_window_mode: StartupWindowMode::default(),
            audio_passthrough: String::new(),
            audio_channels: String::new(),
            log_level: String::new(),
            device_name: String::new(),
            window: JfnWindowGeometry::default(),
            audio_exclusive: false,
            disable_gpu_compositing: false,
            transparent_titlebar: true,
            force_transcoding: false,
            disabled_video_codecs: Vec::new(),
            window_decorations: None,
            hide_scrollbar: true,
            always_on_top: false,
            check_for_updates: true,
            ignored_update_version: String::new(),
        }
    }
}

/// The settings.json document. Every key is optional on load; a key at its
/// default is absent on save. Field order is the on-disk key order.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct SettingsFile {
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    server_url: Option<String>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    window_width: Option<i32>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    window_height: Option<i32>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    window_logical_width: Option<i32>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    window_logical_height: Option<i32>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    window_x: Option<i32>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    window_y: Option<i32>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    window_screen: Option<String>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    window_maximized: Option<bool>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    hwdec: Option<Hwdec>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    hdr_mode: Option<HdrMode>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    deband: Option<bool>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    smooth_motion: Option<bool>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    demuxer_cache_size: Option<String>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    startup_window_mode: Option<StartupWindowMode>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    audio_passthrough: Option<String>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    audio_exclusive: Option<bool>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    audio_channels: Option<String>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    disable_gpu_compositing: Option<bool>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    transparent_titlebar: Option<bool>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    log_level: Option<String>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    force_transcoding: Option<bool>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    disabled_video_codecs: Option<Vec<Value>>,

    #[serde(
        deserialize_with = "lenient_decorations",
        serialize_with = "serialize_decorations",
        skip_serializing_if = "Option::is_none"
    )]
    window_decorations: Option<WindowDecorations>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    hide_scrollbar: Option<bool>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    device_name: Option<String>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    check_for_updates: Option<bool>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    ignored_update_version: Option<String>,

    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    always_on_top: Option<bool>,
}

/// Reads any JSON value and yields `None` unless it deserializes as `T`, so a
/// key of the wrong type is ignored instead of failing the whole load.
fn lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = Value::deserialize(deserializer)?;
    Ok(T::deserialize(value).ok())
}

/// Decoration names outside the wire contract are ignored like any other
/// malformed key.
fn lenient_decorations<'de, D>(deserializer: D) -> Result<Option<WindowDecorations>, D::Error>
where
    D: Deserializer<'de>,
{
    let name: Option<String> = lenient(deserializer)?;
    Ok(name.as_deref().and_then(WindowDecorations::parse))
}

/// Emits the wire literal from `WindowDecorations::as_str`.
fn serialize_decorations<S>(
    value: &Option<WindowDecorations>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match value {
        Some(d) => serializer.serialize_str(d.as_str()),
        None => serializer.serialize_none(),
    }
}

/// The settings blob the web UI parses. `windowDecorations` is absent:
/// resolving its effective value needs the Platform default, unavailable in
/// the CEF renderer where this is built.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CliSettings<'a> {
    hwdec: Hwdec,
    startup_window_mode: StartupWindowMode,

    #[serde(skip_serializing_if = "Option::is_none")]
    audio_passthrough: Option<&'a str>,

    #[serde(skip_serializing_if = "Option::is_none")]
    audio_exclusive: Option<bool>,

    #[serde(skip_serializing_if = "Option::is_none")]
    audio_channels: Option<&'a str>,

    #[serde(skip_serializing_if = "Option::is_none")]
    disable_gpu_compositing: Option<bool>,

    #[serde(skip_serializing_if = "Option::is_none")]
    transparent_titlebar: Option<bool>,

    #[serde(skip_serializing_if = "Option::is_none")]
    log_level: Option<&'a str>,

    force_transcoding: bool,

    disabled_video_codecs: &'a [String],

    hide_scrollbar: bool,

    #[serde(skip_serializing_if = "Option::is_none")]
    device_name: Option<&'a str>,

    device_name_default: String,

    hwdec_options: &'static [&'static str],
}

impl SettingsData {
    fn overlay(&mut self, file: SettingsFile) {
        if let Some(v) = file.server_url {
            self.server_url = v;
        }
        if let Some(v) = file.hwdec {
            self.hwdec = v;
        }
        if let Some(v) = file.hdr_mode {
            self.hdr_mode = v;
        }
        if let Some(v) = file.deband {
            self.deband = v;
        }
        if let Some(v) = file.smooth_motion {
            self.smooth_motion = v;
        }
        if let Some(v) = file.demuxer_cache_size {
            self.demuxer_cache_size = normalize_demuxer_cache_size(&v);
        }
        if let Some(v) = file.startup_window_mode {
            self.startup_window_mode = v;
        }
        if let Some(v) = file.audio_passthrough {
            self.audio_passthrough = v;
        }
        if let Some(v) = file.audio_channels {
            self.audio_channels = v;
        }
        if let Some(v) = file.log_level {
            self.log_level = v;
        }
        if let Some(mut v) = file.device_name {
            truncate_device_name(&mut v);
            self.device_name = v;
        }
        match (file.window_width, file.window_height) {
            (None, None) => {}
            (Some(w), Some(h)) if w > 0 && h > 0 => {
                self.window.physical = Some(PhysicalSize { w, h });
            }
            _ => {
                eprintln!("[config] windowWidth/windowHeight ignored");
                self.window.physical = None;
            }
        }
        match (file.window_logical_width, file.window_logical_height) {
            (None, None) => {}
            (Some(w), Some(h)) if w > 0 && h > 0 => {
                self.window.logical = Some(LogicalSize { w, h });
            }
            _ => {
                eprintln!("[config] windowLogicalWidth/windowLogicalHeight ignored");
                self.window.logical = None;
            }
        }
        let screen = file.window_screen.and_then(ScreenName::new);
        match (file.window_x, file.window_y) {
            (None, None) => {
                if screen.is_some() {
                    eprintln!("[config] windowScreen ignored: no windowX/windowY is saved");
                }
            }
            (Some(x), Some(y)) => {
                self.window.placement = Some(WindowPlacement::new(screen, WindowPos { x, y }));
            }
            (Some(_), None) | (None, Some(_)) => {
                eprintln!("[config] windowX/windowY ignored: only one is saved");
                self.window.placement = None;
            }
        }
        if let Some(v) = file.window_maximized {
            self.window.maximized = v;
        }
        if let Some(v) = file.audio_exclusive {
            self.audio_exclusive = v;
        }
        if let Some(v) = file.disable_gpu_compositing {
            self.disable_gpu_compositing = v;
        }
        if let Some(v) = file.transparent_titlebar {
            self.transparent_titlebar = v;
        }
        if let Some(v) = file.force_transcoding {
            self.force_transcoding = v;
        }
        if let Some(codecs) = file.disabled_video_codecs {
            self.disabled_video_codecs =
                normalize_video_codecs(codecs.iter().filter_map(Value::as_str).map(str::to_string));
        }
        if let Some(v) = file.window_decorations {
            self.window_decorations = Some(v);
        }
        if let Some(v) = file.hide_scrollbar {
            self.hide_scrollbar = v;
        }
        if let Some(v) = file.check_for_updates {
            self.check_for_updates = v;
        }
        if let Some(v) = file.ignored_update_version {
            self.ignored_update_version = v;
        }
        if let Some(v) = file.always_on_top {
            self.always_on_top = v;
        }
    }

    fn to_file(&self) -> SettingsFile {
        SettingsFile {
            server_url: Some(self.server_url.clone()),
            window_width: self.window.physical.map(|s| s.w),
            window_height: self.window.physical.map(|s| s.h),
            window_logical_width: self.window.logical.map(|s| s.w),
            window_logical_height: self.window.logical.map(|s| s.h),
            window_x: self.window.placement.as_ref().map(|p| p.position().x),
            window_y: self.window.placement.as_ref().map(|p| p.position().y),
            window_screen: self
                .window
                .placement
                .as_ref()
                .and_then(WindowPlacement::screen)
                .map(|s| s.as_str().to_owned()),
            window_maximized: Some(self.window.maximized),
            hwdec: (self.hwdec != Hwdec::default()).then_some(self.hwdec),
            hdr_mode: (self.hdr_mode != HdrMode::default()).then_some(self.hdr_mode),
            deband: self.deband.then_some(true),
            smooth_motion: self.smooth_motion.then_some(true),
            demuxer_cache_size: (!self.demuxer_cache_size.is_empty())
                .then(|| self.demuxer_cache_size.clone()),
            startup_window_mode: (self.startup_window_mode != StartupWindowMode::default())
                .then_some(self.startup_window_mode),
            audio_passthrough: (!self.audio_passthrough.is_empty())
                .then(|| self.audio_passthrough.clone()),
            audio_exclusive: self.audio_exclusive.then_some(true),
            audio_channels: (!self.audio_channels.is_empty()).then(|| self.audio_channels.clone()),
            disable_gpu_compositing: self.disable_gpu_compositing.then_some(true),
            transparent_titlebar: (!self.transparent_titlebar).then_some(false),
            log_level: (!self.log_level.is_empty()).then(|| self.log_level.clone()),
            force_transcoding: self.force_transcoding.then_some(true),
            disabled_video_codecs: (!self.disabled_video_codecs.is_empty()).then(|| {
                self.disabled_video_codecs
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect()
            }),
            window_decorations: self.window_decorations,
            hide_scrollbar: (!self.hide_scrollbar).then_some(false),
            device_name: (!self.device_name.is_empty()).then(|| self.device_name.clone()),
            check_for_updates: (!self.check_for_updates).then_some(false),
            ignored_update_version: (!self.ignored_update_version.is_empty())
                .then(|| self.ignored_update_version.clone()),
            always_on_top: self.always_on_top.then_some(true),
        }
    }

    fn cli_json(&self) -> String {
        let view = CliSettings {
            hwdec: self.hwdec,
            startup_window_mode: self.startup_window_mode,
            audio_passthrough: (!self.audio_passthrough.is_empty())
                .then_some(self.audio_passthrough.as_str()),
            audio_exclusive: self.audio_exclusive.then_some(true),
            audio_channels: (!self.audio_channels.is_empty())
                .then_some(self.audio_channels.as_str()),
            disable_gpu_compositing: self.disable_gpu_compositing.then_some(true),
            transparent_titlebar: (!self.transparent_titlebar).then_some(false),
            log_level: (!self.log_level.is_empty()).then_some(self.log_level.as_str()),
            force_transcoding: self.force_transcoding,
            disabled_video_codecs: &self.disabled_video_codecs,
            hide_scrollbar: self.hide_scrollbar,
            device_name: (!self.device_name.is_empty()).then_some(self.device_name.as_str()),
            device_name_default: default_device_name(),
            hwdec_options: hwdec_options(),
        };
        serde_json::to_string(&view).unwrap_or_default()
    }
}

struct State {
    data: SettingsData,
    path: PathBuf,
}

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| {
        Mutex::new(State {
            data: SettingsData::default(),
            path: PathBuf::new(),
        })
    })
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static SAVE_LOCK: Mutex<()> = Mutex::new(());

// Single persistent background save worker. save_async() coalesces into
// SavePending::data (only the newest snapshot survives); the worker wakes,
// writes the latest snapshot, then sleeps. Shutdown drains any queued write
// and joins the thread so nothing is lost at exit.

/// Coalescing slot for the background writer: only the newest snapshot
/// survives, and `stop` both drains the slot and ends the worker.
struct SavePending {
    data: Option<SettingsData>,
    path: PathBuf,
    stop: bool,
}

struct SaveWorker {
    mailbox: Mailbox<SavePending>,
    /// `Some` exactly while the worker thread is running; taken by shutdown.
    handle: Mutex<Option<JoinHandle<()>>>,
}

static SAVE_WORKER: OnceLock<SaveWorker> = OnceLock::new();

fn save_worker() -> &'static SaveWorker {
    SAVE_WORKER.get_or_init(|| SaveWorker {
        mailbox: Mailbox::new(SavePending {
            data: None,
            path: PathBuf::new(),
            stop: false,
        }),
        handle: Mutex::new(None),
    })
}

fn save_worker_loop(w: &'static SaveWorker) {
    // A stop with a snapshot still queued writes it, then exits on the next
    // pass with an empty slot.
    while let Some((data, path)) = w.mailbox.wait(
        |p| p.data.is_some() || p.stop,
        |p| p.data.take().map(|d| (d, p.path.clone())),
    ) {
        save_data(&path, &data);
    }
}

fn save_data(path: &Path, data: &SettingsData) -> bool {
    let Ok(mut text) = serde_json::to_string_pretty(&data.to_file()) else {
        return false;
    };
    text.push('\n');
    let _guard = SAVE_LOCK.lock();
    jfn_paths::write_atomic(path, text.as_bytes()).is_ok()
}

// =====================================================================
// Public Rust API
// =====================================================================

/// Initialize the settings store with the on-disk path. Idempotent: only the
/// first call sets the path; subsequent calls are ignored.
pub fn settings_init(path: &Path) {
    let mut st = state().lock();
    if st.path.as_os_str().is_empty() {
        st.path = path.to_path_buf();
    }
}

/// Load settings from the configured path. Missing keys keep their defaults.
/// Returns false if the file is missing or contains invalid JSON.
pub fn settings_load() -> bool {
    let mut st = state().lock();
    let path = st.path.clone();
    let Ok(contents) = fs::read_to_string(&path) else {
        return false;
    };
    let Ok(file) = serde_json::from_str::<SettingsFile>(&contents) else {
        return false;
    };
    st.data.overlay(file);
    true
}

/// Serialize current state and atomically write to the configured path.
pub fn settings_save() -> bool {
    let (path, snap) = {
        let st = state().lock();
        (st.path.clone(), st.data.clone())
    };
    save_data(&path, &snap)
}

/// Snapshot current state and hand it to the background save worker. Repeated
/// calls coalesce: only the most recent snapshot is written. The worker is
/// started lazily on the first call. After [`settings_shutdown_save_worker`]
/// this becomes a no-op.
pub fn settings_save_async() {
    let (path, snap) = {
        let st = state().lock();
        (st.path.clone(), st.data.clone())
    };
    let w = save_worker();
    // Hold `handle` across the spawn so a second caller racing in between the
    // enqueue and the JoinHandle store can't observe a started worker before
    // the thread actually exists.
    let mut handle = w.handle.lock();
    let queued = w.mailbox.update(|p| {
        if p.stop {
            return false;
        }
        p.data = Some(snap);
        p.path = path;
        true
    });
    if queued && handle.is_none() {
        *handle = Some(thread::spawn(|| save_worker_loop(save_worker())));
    }
}

/// Stop the background save worker after draining any pending write. Safe to
/// call if the worker was never started; safe to call multiple times.
pub fn settings_shutdown_save_worker() {
    let Some(w) = SAVE_WORKER.get() else {
        return;
    };
    if !w.mailbox.update(|p| !std::mem::replace(&mut p.stop, true)) {
        return;
    }
    let handle = w.handle.lock().take();
    if let Some(h) = handle
        && let Err(e) = h.join()
    {
        eprintln!("[config] save worker panicked: {e:?}");
    }
}

macro_rules! string_accessors {
    ($getter:ident, $setter:ident, $field:ident) => {
        pub fn $getter() -> String {
            state().lock().data.$field.clone()
        }
        pub fn $setter(v: &str) {
            state().lock().data.$field = v.to_string();
        }
    };
}

macro_rules! bool_accessors {
    ($getter:ident, $setter:ident, $field:ident) => {
        pub fn $getter() -> bool {
            state().lock().data.$field
        }
        pub fn $setter(v: bool) {
            state().lock().data.$field = v;
        }
    };
}

string_accessors!(server_url, set_server_url, server_url);

pub fn startup_window_mode() -> StartupWindowMode {
    state().lock().data.startup_window_mode
}

pub fn set_startup_window_mode(v: StartupWindowMode) {
    state().lock().data.startup_window_mode = v;
}

pub fn hwdec() -> Hwdec {
    state().lock().data.hwdec
}

pub fn set_hwdec(v: Hwdec) {
    state().lock().data.hwdec = v;
}

pub fn hdr_mode() -> HdrMode {
    state().lock().data.hdr_mode
}

pub fn set_hdr_mode(v: HdrMode) {
    state().lock().data.hdr_mode = v;
}

bool_accessors!(deband, set_deband, deband);
bool_accessors!(smooth_motion, set_smooth_motion, smooth_motion);

/// Normalize an mpv `demuxer-max-bytes` size string.
///
/// Accepts a positive integer (interpreted as MiB, e.g. `"512"` -> `"512MiB"`)
/// or a positive integer with a standard mpv unit (`K`, `KiB`, `M`, `MiB`,
/// `G`, `GiB`, case-insensitive). Empty or invalid input returns `""` so mpv's
/// own default remains in charge.
pub fn normalize_demuxer_cache_size(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let digit_end = trimmed
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(trimmed.len());
    if digit_end == 0 {
        return String::new();
    }
    let Ok(amount) = trimmed[..digit_end].parse::<u64>() else {
        return String::new();
    };
    if amount == 0 {
        return String::new();
    }
    let unit_raw = trimmed[digit_end..].trim();
    let canonical_unit = match unit_raw.to_ascii_lowercase().as_str() {
        "" | "mib" | "mb" => "MiB",
        "m" => "M",
        "k" => "K",
        "kib" | "kb" => "KiB",
        "g" => "G",
        "gib" | "gb" => "GiB",
        _ => return String::new(),
    };
    format!("{amount}{canonical_unit}")
}

pub fn demuxer_cache_size() -> String {
    state().lock().data.demuxer_cache_size.clone()
}

pub fn set_demuxer_cache_size(raw: &str) -> String {
    let normalized = normalize_demuxer_cache_size(raw);
    state().lock().data.demuxer_cache_size = normalized.clone();
    normalized
}
string_accessors!(audio_passthrough, set_audio_passthrough, audio_passthrough);
string_accessors!(audio_channels, set_audio_channels, audio_channels);
string_accessors!(log_level, set_log_level, log_level);

pub fn device_name() -> String {
    state().lock().data.device_name.clone()
}

/// Clamp to the server's 64-byte DeviceName column, never splitting a
/// character.
fn truncate_device_name(s: &mut String) {
    if s.len() <= DEVICE_NAME_MAX {
        return;
    }
    let mut end = DEVICE_NAME_MAX;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
}

#[cfg(unix)]
pub fn default_device_name() -> String {
    let mut s = gethostname::gethostname().to_string_lossy().into_owned();
    truncate_device_name(&mut s);
    s
}

#[cfg(windows)]
pub fn default_device_name() -> String {
    let mut s = std::env::var("COMPUTERNAME").unwrap_or_default();
    truncate_device_name(&mut s);
    s
}

/// Setter for device_name. Trims and collapses whitespace, truncates to the
/// server's 64-char DeviceName column limit, and clears the override when the
/// result matches `platform_default` (so hostname changes propagate
/// automatically on the next launch).
pub fn set_device_name(raw: &str, platform_default: &str) {
    let cleaned = normalize_device_name(raw, platform_default);
    state().lock().data.device_name = cleaned;
}

bool_accessors!(audio_exclusive, set_audio_exclusive, audio_exclusive);
bool_accessors!(
    disable_gpu_compositing,
    set_disable_gpu_compositing,
    disable_gpu_compositing
);
bool_accessors!(
    transparent_titlebar,
    set_transparent_titlebar,
    transparent_titlebar
);
bool_accessors!(force_transcoding, set_force_transcoding, force_transcoding);

/// Codecs excluded from direct play and transcoding output.
pub fn disabled_video_codecs() -> Vec<String> {
    state().lock().data.disabled_video_codecs.clone()
}

/// Setter for the list of disabled video codecs. Normalizes the input list.
pub fn set_disabled_video_codecs(codecs: Vec<String>) {
    state().lock().data.disabled_video_codecs = normalize_video_codecs(codecs);
}

/// The user's explicit decoration choice, unresolved; `None` when unset.
pub fn configured_window_decorations() -> Option<WindowDecorations> {
    state().lock().data.window_decorations
}

/// Browser-process only: falls back to the installed `Platform`, which panics
/// if absent.
pub fn window_decorations_mode() -> WindowDecorations {
    let configured = state().lock().data.window_decorations;
    jfn_platform_abi::resolve_window_decorations(configured)
}

pub fn window_decorations() -> String {
    window_decorations_mode().as_str().to_string()
}
pub fn set_window_decorations(v: Option<&str>) {
    state().lock().data.window_decorations = v.and_then(WindowDecorations::parse);
}

/// True when the app draws its own (client-side) titlebar.
pub fn client_side_decorations() -> bool {
    window_decorations_mode() == WindowDecorations::Csd
}
pub fn titlebar_theme_color() -> bool {
    window_decorations_mode() == WindowDecorations::ServerThemed
}
bool_accessors!(hide_scrollbar, set_hide_scrollbar, hide_scrollbar);
bool_accessors!(always_on_top, set_always_on_top, always_on_top);
bool_accessors!(check_for_updates, set_check_for_updates, check_for_updates);
string_accessors!(
    ignored_update_version,
    set_ignored_update_version,
    ignored_update_version
);

pub fn window_geometry() -> JfnWindowGeometry {
    state().lock().data.window.clone()
}

pub fn set_window_geometry(g: JfnWindowGeometry) {
    state().lock().data.window = g;
}

pub fn cli_json() -> String {
    let snap = state().lock().data.clone();
    snap.cli_json()
}

fn normalize_device_name(raw: &str, platform_default: &str) -> String {
    // Server's auth header parser preserves whitespace verbatim, so " foo "
    // would round-trip into the Devices table.
    let mut trimmed = String::with_capacity(raw.len());
    let mut in_space = true;
    for c in raw.chars() {
        let ws = matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{0b}' | '\u{0c}');
        if ws {
            if !in_space {
                trimmed.push(' ');
            }
            in_space = true;
        } else {
            trimmed.push(c);
            in_space = false;
        }
    }
    if trimmed.ends_with(' ') {
        trimmed.pop();
    }
    truncate_device_name(&mut trimmed);
    if trimmed == platform_default {
        trimmed.clear();
    }
    trimmed
}

fn normalize_video_codecs(codecs: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut normalized = Vec::new();
    for codec in codecs {
        let codec = codec.trim().to_ascii_lowercase();
        if !codec.is_empty() && !normalized.contains(&codec) {
            normalized.push(codec);
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::{
        HdrMode, LogicalSize, PhysicalSize, ScreenName, SettingsData, SettingsFile,
        WindowDecorations, WindowPlacement, WindowPos, default_device_name,
        normalize_demuxer_cache_size, normalize_device_name,
    };

    const PLATFORM: &str = "platform-host";

    /// Top-level keys in the order they appear in the text; `serde_json::Value`
    /// would reorder them.
    fn keys(json: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut depth = 0usize;
        let mut chars = json.chars().peekable();
        let mut current = String::new();
        let mut in_string = false;
        while let Some(c) = chars.next() {
            if in_string {
                match c {
                    '\\' => {
                        chars.next();
                    }
                    '"' => in_string = false,
                    _ => current.push(c),
                }
                continue;
            }
            match c {
                '"' => {
                    in_string = true;
                    current.clear();
                }
                ':' if depth == 1 => out.push(std::mem::take(&mut current)),
                '{' | '[' => depth += 1,
                '}' | ']' => depth -= 1,
                _ => {}
            }
        }
        out
    }

    fn loaded(json: &str) -> SettingsData {
        let file: SettingsFile = serde_json::from_str(json).expect("valid json");
        let mut data = SettingsData::default();
        data.overlay(file);
        data
    }

    #[test]
    fn disabled_video_codecs_round_trip() {
        let data = loaded(r#"{"disabledVideoCodecs":[" HEVC ","av1","hevc","",7,null]}"#);
        let saved = serde_json::to_value(data.to_file()).expect("serializes");
        assert_eq!(
            saved["disabledVideoCodecs"],
            serde_json::json!(["hevc", "av1"])
        );
        let cli: serde_json::Value =
            serde_json::from_str(&data.cli_json()).expect("valid cli json");
        assert_eq!(cli["disabledVideoCodecs"], saved["disabledVideoCodecs"]);
        let reloaded = loaded(&saved.to_string());
        assert_eq!(reloaded.disabled_video_codecs, data.disabled_video_codecs);
        assert!(
            loaded(r#"{"disabledVideoCodecs":7}"#)
                .disabled_video_codecs
                .is_empty()
        );
    }

    #[test]
    fn default_settings_write_only_server_url_and_maximized() {
        let text = serde_json::to_string(&SettingsData::default().to_file()).expect("serializes");
        assert_eq!(text, r#"{"serverUrl":"","windowMaximized":false}"#);
    }

    #[test]
    fn every_key_writes_in_schema_order() {
        let data = SettingsData {
            server_url: "http://host".into(),
            hwdec: "no"
                .parse()
                .expect("software decoding is offered everywhere"),
            hdr_mode: HdrMode::Enabled,
            deband: true,
            smooth_motion: true,
            demuxer_cache_size: "512MiB".into(),
            startup_window_mode: super::StartupWindowMode::Maximized,
            audio_passthrough: "eac3".into(),
            audio_channels: "stereo".into(),
            log_level: "debug".into(),
            device_name: "box".into(),
            window: super::JfnWindowGeometry {
                logical: Some(LogicalSize { w: 5, h: 6 }),
                physical: Some(PhysicalSize { w: 3, h: 4 }),
                placement: Some(WindowPlacement::new(
                    ScreenName::new("DISPLAY2".into()),
                    WindowPos { x: 1, y: 2 },
                )),
                maximized: true,
            },
            audio_exclusive: true,
            disable_gpu_compositing: true,
            transparent_titlebar: false,
            force_transcoding: true,
            disabled_video_codecs: vec!["hevc".into()],
            window_decorations: Some(WindowDecorations::ServerThemed),
            hide_scrollbar: false,
            always_on_top: true,
            check_for_updates: false,
            ignored_update_version: "0.2.0".into(),
        };
        let text = serde_json::to_string(&data.to_file()).expect("serializes");
        assert_eq!(
            keys(&text),
            [
                "serverUrl",
                "windowWidth",
                "windowHeight",
                "windowLogicalWidth",
                "windowLogicalHeight",
                "windowX",
                "windowY",
                "windowScreen",
                "windowMaximized",
                "hwdec",
                "hdrMode",
                "deband",
                "smoothMotion",
                "demuxerCacheSize",
                "startupWindowMode",
                "audioPassthrough",
                "audioExclusive",
                "audioChannels",
                "disableGpuCompositing",
                "transparentTitlebar",
                "logLevel",
                "forceTranscoding",
                "disabledVideoCodecs",
                "windowDecorations",
                "hideScrollbar",
                "deviceName",
                "checkForUpdates",
                "ignoredUpdateVersion",
                "alwaysOnTop",
            ]
        );
        assert!(text.contains(r#""windowDecorations":"serverThemed""#));
    }

    #[test]
    fn startup_window_mode_round_trips_and_ignores_invalid() {
        for (wire, expected) in [
            ("remember", super::StartupWindowMode::Remember),
            ("windowed", super::StartupWindowMode::Windowed),
            ("maximized", super::StartupWindowMode::Maximized),
            ("fullscreen", super::StartupWindowMode::Fullscreen),
        ] {
            let json =
                format!(r#"{{"startupWindowMode":"{wire}","serverUrl":"http://example.test"}}"#);
            let data = loaded(&json);
            assert_eq!(data.startup_window_mode, expected);
            assert_eq!(data.server_url, "http://example.test");
            let saved = serde_json::to_string(&data.to_file()).expect("serializes");
            if expected == super::StartupWindowMode::Remember {
                assert!(!saved.contains("startupWindowMode"));
            } else {
                assert!(saved.contains(&format!(r#""startupWindowMode":"{wire}""#)));
            }
            assert_eq!(loaded(&saved).startup_window_mode, expected);
        }
        for bad in [
            r#"{"startupWindowMode":"unsupported","serverUrl":"http://example.test"}"#,
            r#"{"startupWindowMode":17,"serverUrl":"http://example.test"}"#,
            r#"{"startupWindowMode":null,"serverUrl":"http://example.test"}"#,
        ] {
            let data = loaded(bad);
            assert_eq!(data.startup_window_mode, super::StartupWindowMode::Remember);
            assert_eq!(data.server_url, "http://example.test");
        }
    }

    #[test]
    fn absent_keys_leave_defaults() {
        let data = loaded(r#"{"serverUrl":"http://host"}"#);
        assert_eq!(data.server_url, "http://host");
        assert_eq!(data.hwdec.as_str(), "auto");
        assert!(data.transparent_titlebar);
        assert!(data.hide_scrollbar);
        assert!(data.check_for_updates);
        assert!(data.ignored_update_version.is_empty());
        assert_eq!(data.window.placement, None);
    }

    #[test]
    fn update_settings_round_trip_and_omit_defaults() {
        let disabled = loaded(r#"{"checkForUpdates":false,"ignoredUpdateVersion":"0.2.0"}"#);
        assert!(!disabled.check_for_updates);
        assert_eq!(disabled.ignored_update_version, "0.2.0");
        let saved = serde_json::to_string(&disabled.to_file()).expect("serializes");
        assert!(saved.contains(r#""checkForUpdates":false"#));
        assert!(saved.contains(r#""ignoredUpdateVersion":"0.2.0""#));
        let reloaded = loaded(&saved);
        assert!(!reloaded.check_for_updates);
        assert_eq!(reloaded.ignored_update_version, "0.2.0");

        let default_json =
            serde_json::to_string(&SettingsData::default().to_file()).expect("serializes");
        assert!(!default_json.contains("checkForUpdates"));
        assert!(!default_json.contains("ignoredUpdateVersion"));
    }

    #[test]
    fn hwdec_loads_and_round_trips() {
        let data = loaded(r#"{"hwdec":"vulkan"}"#);
        assert_eq!(data.hwdec.as_str(), "vulkan");
        let saved = serde_json::to_string(&data.to_file()).expect("serializes");
        assert!(saved.contains(r#""hwdec":"vulkan""#));
        let reloaded = loaded(&saved);
        assert_eq!(reloaded.hwdec.as_str(), "vulkan");
    }

    #[test]
    fn transparent_titlebar_false_round_trips_and_true_is_omitted() {
        let false_data = loaded(r#"{"transparentTitlebar":false}"#);
        assert!(!false_data.transparent_titlebar);
        let false_json = serde_json::to_string(&false_data.to_file()).expect("serializes");
        assert!(false_json.contains(r#""transparentTitlebar":false"#));
        assert!(!loaded(&false_json).transparent_titlebar);

        let true_json =
            serde_json::to_string(&SettingsData::default().to_file()).expect("serializes");
        assert!(!true_json.contains("transparentTitlebar"));
        assert!(loaded(&true_json).transparent_titlebar);
    }

    #[test]
    fn wrong_typed_key_is_ignored_and_rest_of_file_loads() {
        let data = loaded(concat!(
            r#"{"windowWidth":"wide","windowHeight":900,"#,
            r#""serverUrl":"http://host","hideScrollbar":7}"#,
        ));
        assert_eq!(data.window.physical, None);
        assert!(data.hide_scrollbar);
        assert_eq!(data.server_url, "http://host");
    }

    #[test]
    fn window_sizes_load_only_with_both_axes_positive() {
        let data = loaded(concat!(
            r#"{"windowWidth":1600,"windowHeight":900,"#,
            r#""windowLogicalWidth":1280,"windowLogicalHeight":720}"#,
        ));
        assert_eq!(data.window.physical, Some(PhysicalSize { w: 1600, h: 900 }));
        assert_eq!(data.window.logical, Some(LogicalSize { w: 1280, h: 720 }));

        for json in [
            r#"{"windowWidth":1600,"windowLogicalWidth":1280}"#,
            concat!(
                r#"{"windowWidth":0,"windowHeight":900,"#,
                r#""windowLogicalWidth":1280,"windowLogicalHeight":0}"#,
            ),
            concat!(
                r#"{"windowWidth":-1600,"windowHeight":900,"#,
                r#""windowLogicalWidth":1280,"windowLogicalHeight":-720}"#,
            ),
        ] {
            let data = loaded(json);
            assert_eq!(data.window.physical, None, "{json}");
            assert_eq!(data.window.logical, None, "{json}");
            let text = serde_json::to_string(&data.to_file()).expect("serializes");
            assert!(!text.contains("windowWidth"), "{json}");
            assert!(!text.contains("windowLogicalWidth"), "{json}");
        }
    }

    #[test]
    fn a_negative_window_position_round_trips() {
        let data = loaded(r#"{"windowX":-1920,"windowY":-40}"#);
        assert_eq!(
            data.window.placement,
            Some(WindowPlacement::new(None, WindowPos { x: -1920, y: -40 }))
        );
        let text = serde_json::to_string(&data.to_file()).expect("serializes");
        assert!(text.contains(r#""windowX":-1920,"windowY":-40"#));
        assert!(!text.contains("windowScreen"));
    }

    #[test]
    fn a_window_screen_round_trips_with_its_position() {
        let data = loaded(r#"{"windowX":100,"windowY":50,"windowScreen":"\\\\.\\DISPLAY2"}"#);
        let expected = Some(WindowPlacement::new(
            ScreenName::new(r"\\.\DISPLAY2".into()),
            WindowPos { x: 100, y: 50 },
        ));
        assert_eq!(data.window.placement, expected);
        let text = serde_json::to_string(&data.to_file()).expect("serializes");
        assert!(text.contains(r#""windowX":100,"windowY":50,"windowScreen":"\\\\.\\DISPLAY2""#));
        assert_eq!(loaded(&text).window.placement, expected);
    }

    #[test]
    fn an_absent_or_empty_window_screen_names_the_primary() {
        for json in [
            r#"{"windowX":100,"windowY":50}"#,
            r#"{"windowX":100,"windowY":50,"windowScreen":""}"#,
            r#"{"windowX":100,"windowY":50,"windowScreen":7}"#,
        ] {
            let data = loaded(json);
            assert_eq!(
                data.window.placement,
                Some(WindowPlacement::new(None, WindowPos { x: 100, y: 50 })),
                "{json}"
            );
            let text = serde_json::to_string(&data.to_file()).expect("serializes");
            assert!(!text.contains("windowScreen"), "{json}");
        }
    }

    #[test]
    fn a_window_screen_without_a_position_is_ignored() {
        for json in [
            r#"{"windowScreen":"DISPLAY2"}"#,
            r#"{"windowX":100,"windowScreen":"DISPLAY2"}"#,
        ] {
            let data = loaded(json);
            assert_eq!(data.window.placement, None, "{json}");
            let text = serde_json::to_string(&data.to_file()).expect("serializes");
            assert!(!text.contains("windowScreen"), "{json}");
        }
    }

    #[test]
    fn unknown_keys_and_unknown_decorations_are_ignored() {
        let data = loaded(r#"{"nope":1,"windowDecorations":"fancy","serverUrl":"u"}"#);
        assert_eq!(data.window_decorations, None);
        assert_eq!(data.server_url, "u");
    }

    #[test]
    fn overlong_device_name_loads_truncated_on_char_boundary() {
        let ascii = "x".repeat(100);
        let data = loaded(&format!(r#"{{"deviceName":"{ascii}"}}"#));
        assert_eq!(data.device_name, "x".repeat(64));

        let multibyte = "é".repeat(40);
        let data = loaded(&format!(r#"{{"deviceName":"{multibyte}"}}"#));
        assert!(data.device_name.len() <= 64);
        assert_eq!(data.device_name, "é".repeat(32));
    }

    #[test]
    fn cli_json_emits_the_web_ui_contract() {
        let data = SettingsData {
            transparent_titlebar: false,
            device_name: "box".into(),
            ..SettingsData::default()
        };
        let text = data.cli_json();
        assert_eq!(
            keys(&text),
            [
                "hwdec",
                "startupWindowMode",
                "transparentTitlebar",
                "forceTranscoding",
                "disabledVideoCodecs",
                "hideScrollbar",
                "deviceName",
                "deviceNameDefault",
                "hwdecOptions",
            ]
        );
        let options = serde_json::to_string(super::hwdec_options()).expect("serializes");
        assert!(text.contains(&format!(r#""hwdecOptions":{options}"#)));
        assert!(text.contains(&format!(
            r#""deviceNameDefault":"{}""#,
            default_device_name()
        )));
    }

    #[test]
    fn trims_leading_and_trailing_whitespace() {
        assert_eq!(normalize_device_name("  foo  ", PLATFORM), "foo");
        assert_eq!(normalize_device_name("\t\nfoo\r\n", PLATFORM), "foo");
    }

    #[test]
    fn collapses_internal_whitespace_runs() {
        assert_eq!(normalize_device_name("foo  bar", PLATFORM), "foo bar");
        assert_eq!(normalize_device_name("foo\t\tbar", PLATFORM), "foo bar");
        assert_eq!(
            normalize_device_name("foo \t\nbar   baz", PLATFORM),
            "foo bar baz"
        );
    }

    #[test]
    fn whitespace_only_is_empty() {
        assert_eq!(normalize_device_name("   \t\n  ", PLATFORM), "");
    }

    #[test]
    fn preserves_single_internal_spaces() {
        assert_eq!(
            normalize_device_name("Andrew's MacBook Pro", PLATFORM),
            "Andrew's MacBook Pro"
        );
    }

    #[test]
    fn clamps_to_64_chars() {
        let long_name = "x".repeat(100);
        assert_eq!(normalize_device_name(&long_name, PLATFORM), "x".repeat(64));
    }

    #[test]
    fn clamps_after_whitespace_normalization() {
        let padded = format!("  {}  ", "x".repeat(70));
        assert_eq!(normalize_device_name(&padded, PLATFORM).len(), 64);
    }

    #[test]
    fn clears_override_when_value_equals_platform_default() {
        assert_eq!(normalize_device_name(PLATFORM, PLATFORM), "");
    }

    #[test]
    fn clears_override_when_whitespace_padded_default() {
        let padded = format!("  {}  ", PLATFORM);
        assert_eq!(normalize_device_name(&padded, PLATFORM), "");
    }

    #[test]
    fn normalizes_valid_demuxer_cache_sizes_and_rejects_invalid() {
        assert_eq!(normalize_demuxer_cache_size(""), "");
        assert_eq!(normalize_demuxer_cache_size("   "), "");
        assert_eq!(normalize_demuxer_cache_size("0"), "");
        assert_eq!(normalize_demuxer_cache_size("0MiB"), "");
        assert_eq!(normalize_demuxer_cache_size("-512"), "");
        assert_eq!(normalize_demuxer_cache_size("abc"), "");
        assert_eq!(normalize_demuxer_cache_size("512TB"), "");
        assert_eq!(normalize_demuxer_cache_size("512"), "512MiB");
        assert_eq!(normalize_demuxer_cache_size(" 256 mib "), "256MiB");
        assert_eq!(normalize_demuxer_cache_size("1GiB"), "1GiB");
        assert_eq!(normalize_demuxer_cache_size("2g"), "2G");
        assert_eq!(normalize_demuxer_cache_size("65536kib"), "65536KiB");
    }

    #[test]
    fn mpv_playback_settings_roundtrip_and_omit_defaults() {
        let defaults = SettingsData::default();
        let json = serde_json::to_string(&defaults.to_file()).expect("serializes");
        assert!(!json.contains("hdrMode"));
        assert!(!json.contains("deband"));
        assert!(!json.contains("smoothMotion"));
        assert!(!json.contains("demuxerCacheSize"));

        let mut data = SettingsData::default();
        let file: SettingsFile = serde_json::from_str(
            r#"{"hdrMode":"enabled","deband":true,"smoothMotion":true,"demuxerCacheSize":"512"}"#,
        )
        .expect("parses");
        data.overlay(file);
        assert_eq!(data.hdr_mode, HdrMode::Enabled);
        assert!(data.deband);
        assert!(data.smooth_motion);
        assert_eq!(data.demuxer_cache_size, "512MiB");
        assert_eq!(HdrMode::Auto.boot_override(), None);
        assert_eq!(HdrMode::Enabled.boot_override(), Some("yes"));
        assert_eq!(HdrMode::Disabled.boot_override(), Some("no"));
    }
}
