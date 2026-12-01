//! Native client settings modal.

use iced_core::widget::Id;
use iced_core::{Element, Length, Padding};
use iced_widget::{Widget as _, button, checkbox, column, scrollable, text};
use jfn_platform_abi::{DisplayBackend, WindowDecorations};
use std::sync::OnceLock;

use crate::shell::controls;
use crate::shell::theme::{self, Theme};

pub const SETTINGS_SCROLL: Id = Id::new("shell-settings-scroll");
pub const CLOSE_CONTROL: Id = Id::new("shell-settings-close");
pub const HARDWARE_DECODING_CONTROL: Id = Id::new("shell-settings-hardware-decoding");
pub const HDR_MODE_CONTROL: Id = Id::new("shell-settings-hdr-mode");
pub const DEBAND_CONTROL: Id = Id::new("shell-settings-deband");
pub const SMOOTH_MOTION_CONTROL: Id = Id::new("shell-settings-smooth-motion");
pub const DEMUXER_CACHE_FIELD: Id = Id::new("shell-settings-demuxer-cache");
pub const AUDIO_PASSTHROUGH_FIELD: Id = Id::new("shell-settings-audio-passthrough");
pub const EXCLUSIVE_AUDIO_CONTROL: Id = Id::new("shell-settings-exclusive-audio");
pub const CHANNEL_LAYOUT_CONTROL: Id = Id::new("shell-settings-channel-layout");
pub const FORCE_TRANSCODE_CONTROL: Id = Id::new("shell-settings-force-transcode");
const CODEC_CONTROLS: [(&str, &str, Id); 3] = [
    (
        "hevc",
        "Disable HEVC Direct Play",
        Id::new("shell-settings-disable-hevc"),
    ),
    (
        "av1",
        "Disable AV1 Direct Play",
        Id::new("shell-settings-disable-av1"),
    ),
    (
        "vp9",
        "Disable VP9 Direct Play",
        Id::new("shell-settings-disable-vp9"),
    ),
];
static SUPPORTED_VIDEO_CODECS: OnceLock<Vec<String>> = OnceLock::new();

/// Decoder names reported by mpv at startup, before the settings overlay opens.
pub(crate) fn set_supported_video_codecs<'a>(codecs: impl Iterator<Item = &'a str>) {
    SUPPORTED_VIDEO_CODECS.get_or_init(|| codecs.map(str::to_owned).collect());
}
pub const STARTUP_MODE_CONTROL: Id = Id::new("shell-settings-startup-mode");
pub const ALWAYS_ON_TOP_CONTROL: Id = Id::new("shell-settings-always-on-top");
pub const WINDOW_DECORATION_CONTROL: Id = Id::new("shell-settings-window-decoration");
pub const TRANSPARENT_TITLEBAR_CONTROL: Id = Id::new("shell-settings-transparent-titlebar");
pub const HIDE_SCROLLBAR_CONTROL: Id = Id::new("shell-settings-hide-scrollbar");
pub const DEVICE_NAME_FIELD: Id = Id::new("shell-settings-device-name");
pub const LOG_LEVEL_CONTROL: Id = Id::new("shell-settings-log-level");
pub const CHECK_FOR_UPDATES_CONTROL: Id = Id::new("shell-settings-check-for-updates");
pub const OPEN_MPV_CONFIG_CONTROL: Id = Id::new("shell-settings-open-mpv-config");
pub const RESET_SERVER_CONTROL: Id = Id::new("shell-settings-reset-server");

pub const TITLE: &str = "Settings";
pub const CLOSE_LABEL: &str = "Close Settings";

pub const SECTION_TITLES: [&str; 6] = [
    "Playback",
    "Audio",
    "Transcode",
    "Advanced",
    "MPV config",
    "Server",
];

#[derive(Clone, Debug)]
pub enum Message {
    HardwareDecodingChanged(String),
    HdrModeChanged(jfn_config::HdrMode),
    DebandChanged(bool),
    SmoothMotionChanged(bool),
    DemuxerCacheEdited(String),
    CommitDemuxerCache,
    StartupWindowModeChanged(jfn_config::StartupWindowMode),
    AlwaysOnTopChanged(bool),
    AudioPassthroughEdited(String),
    CommitAudioPassthrough,
    ExclusiveAudioOutputChanged(bool),
    AudioChannelLayoutChanged(String),
    ForceTranscodingChanged(bool),
    VideoCodecDisabled(String, bool),
    WindowDecorationsChanged(Option<WindowDecorations>),
    TransparentTitlebarChanged(bool),
    HideScrollbarChanged(bool),
    DeviceNameEdited(String),
    CommitDeviceName,
    LogLevelChanged(String),
    CheckForUpdatesChanged(bool),
    OpenMpvConfigDirectory,
    ResetSavedServer,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    None,
    Dismiss,
    ResetSavedServer,
}

pub struct Settings {
    pub demuxer_cache_size: String,
    pub audio_passthrough: String,
    pub device_name: String,
    pub device_name_default: String,
    server_available: bool,
    decoration_options: Vec<Option<WindowDecorations>>,
    startup_modes: Vec<jfn_config::StartupWindowMode>,
    initial_demuxer_cache_size: String,
    initial_startup_window_mode: jfn_config::StartupWindowMode,
    initial_decorations: Option<WindowDecorations>,
    initial_transparent_titlebar: bool,
    initial_hide_scrollbar: bool,
    initial_log_level: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self::new()
    }
}

impl Settings {
    pub fn new() -> Self {
        let startup_modes =
            startup_modes(jfn_platform_abi::try_lease().map(|lease| lease.platform().display()));
        let decoration_options = jfn_platform_abi::try_lease().map_or_else(Vec::new, |lease| {
            let platform = lease.platform();
            decoration_options(
                platform.window_decorations_supported(),
                platform.window_decoration_options().iter(),
            )
        });
        let demuxer_cache_size = jfn_config::demuxer_cache_size();
        Self {
            initial_demuxer_cache_size: demuxer_cache_size.clone(),
            demuxer_cache_size,
            audio_passthrough: jfn_config::audio_passthrough(),
            device_name: jfn_config::device_name(),
            device_name_default: jfn_config::default_device_name(),
            server_available: !jfn_config::server_url().is_empty(),
            decoration_options,
            startup_modes,
            initial_startup_window_mode: jfn_config::startup_window_mode(),
            initial_decorations: jfn_config::configured_window_decorations(),
            initial_transparent_titlebar: jfn_config::transparent_titlebar(),
            initial_hide_scrollbar: jfn_config::hide_scrollbar(),
            initial_log_level: jfn_config::log_level(),
        }
    }

    pub fn view(&self) -> Element<'_, Message, Theme, iced_wgpu::Renderer> {
        let hwdec_selected = Self::selected_hwdec(jfn_config::hwdec());
        let audio_channels = jfn_config::audio_channels();
        let log_level = jfn_config::log_level();
        let disabled_codecs = jfn_config::disabled_video_codecs();
        let mut transcode = column![self.toggle(
            FORCE_TRANSCODE_CONTROL,
            "Force Transcoding",
            jfn_config::force_transcoding(),
            Message::ForceTranscodingChanged,
            "Always request a transcoded stream from the server, even when direct play would work.",
        )];
        for (codec, label, id) in CODEC_CONTROLS {
            if SUPPORTED_VIDEO_CODECS
                .get()
                .is_some_and(|codecs| codecs.iter().any(|name| name == codec))
            {
                transcode = transcode.push(self.toggle(
                    id,
                    label,
                    disabled_codecs.iter().any(|name| name == codec),
                    move |disabled| Message::VideoCodecDisabled(codec.to_owned(), disabled),
                    "Transcode this codec on the server instead of playing it directly.",
                ));
            }
        }

        let restart_banner = if self.restart_pending() {
            text("One or more changed settings require restarting the application to take effect.")
                .size(13)
                .class(Some(theme::LINK))
        } else {
            text("Settings marked with 'Requires restart' take effect after restarting the application.")
                .size(13)
                .class(Some(theme::MUTED))
        };

        let hwdec_restart_notice = self
            .hwdec_restart_pending()
            .then_some("Restart required for the selected hardware decoder to take effect.");
        let demuxer_cache_restart_notice = self
            .demuxer_cache_restart_pending()
            .then_some("Restart required to restore mpv's default demuxer cache size.");

        let mut controls = column![
            restart_banner,
            self.group(
                SECTION_TITLES[0],
                column![
                    self.selection_with_notice(
                        "Hardware Decoding",
                        controls::select(
                            HARDWARE_DECODING_CONTROL,
                            hwdec_selected,
                            Self::hardware_decoding_choices(),
                            Clone::clone,
                            Message::HardwareDecodingChanged,
                        ),
                        "Hardware video decoding mode. Use \"auto\" for automatic detection or \"no\" to disable. Switching between Direct3D 11 and Vulkan/NVDEC requires restart.",
                        hwdec_restart_notice,
                    ),
                    self.selection(
                        "HDR Passthrough",
                        controls::select(
                            HDR_MODE_CONTROL,
                            jfn_config::hdr_mode(),
                            vec![
                                jfn_config::HdrMode::Auto,
                                jfn_config::HdrMode::Enabled,
                                jfn_config::HdrMode::Disabled,
                            ],
                            hdr_mode_label,
                            Message::HdrModeChanged,
                        ),
                        "Pass HDR10/HLG colorspace metadata through to HDR-capable displays (mpv target-colorspace-hint). Auto defers to mpv and mpv.conf.",
                    ),
                    self.toggle(
                        DEBAND_CONTROL,
                        "Debanding",
                        jfn_config::deband(),
                        Message::DebandChanged,
                        "Enable mpv's GPU debanding filter to reduce color banding in compressed video.",
                    ),
                    self.toggle(
                        SMOOTH_MOTION_CONTROL,
                        "Smooth Motion",
                        jfn_config::smooth_motion(),
                        Message::SmoothMotionChanged,
                        "Resample video to the display refresh rate with temporal interpolation (video-sync=display-resample + interpolation) to reduce judder.",
                    ),
                    self.setting_with_notice(
                        "Demuxer Cache Size",
                        crate::shell::field::field(
                            DEMUXER_CACHE_FIELD,
                            "Default (mpv)",
                            &self.demuxer_cache_size,
                        )
                        .on_input(Message::DemuxerCacheEdited)
                        .on_submit(Message::CommitDemuxerCache)
                        .on_unfocus(Message::CommitDemuxerCache)
                        .padding(Padding::from([8, 10]))
                        .boxed(),
                        "Maximum forward network buffer (mpv demuxer-max-bytes), e.g. 256MiB, 512, or 1GiB. Leave blank for mpv's default.",
                        demuxer_cache_restart_notice,
                    ),
                ],
            ),
            self.group(SECTION_TITLES[1], column![
                self.setting(
                    "Audio Passthrough",
                    crate::shell::field::field(AUDIO_PASSTHROUGH_FIELD, "", &self.audio_passthrough)
                        .on_input(Message::AudioPassthroughEdited)
                        .on_submit(Message::CommitAudioPassthrough)
                        .on_unfocus(Message::CommitAudioPassthrough)
                        .padding(Padding::from([8, 10]))
                        .boxed(),
                    "Comma-separated list of codecs to pass through to the audio device (e.g. ac3,eac3,dts-hd,truehd). Leave empty to disable.",
                ),
                self.toggle(
                    EXCLUSIVE_AUDIO_CONTROL,
                    "Exclusive Audio Output",
                    jfn_config::audio_exclusive(),
                    Message::ExclusiveAudioOutputChanged,
                    "Take exclusive control of the audio device during playback. May reduce latency but prevents other apps from playing audio.",
                ),
                self.selection(
                    "Audio Channel Layout",
                    controls::select(
                        CHANNEL_LAYOUT_CONTROL,
                        audio_channels,
                        ["", "stereo", "5.1", "7.1"].map(str::to_owned).to_vec(),
                        |value: &String| audio_channel_label(value),
                        Message::AudioChannelLayoutChanged,
                    ),
                    "Force a specific channel layout. Leave empty for auto-detection.",
                ),
            ]),
            self.group(SECTION_TITLES[2], transcode),
        ]
        .spacing(22);

        let startup_mode_notice = (jfn_config::startup_window_mode()
            != self.initial_startup_window_mode)
            .then_some("Restart required to apply startup window mode.");
        let mut advanced = column![self.selection_with_notice(
            "Startup Window Mode",
            controls::select(
                STARTUP_MODE_CONTROL,
                jfn_config::startup_window_mode(),
                self.startup_modes.clone(),
                |mode: &jfn_config::StartupWindowMode| match mode {
                    jfn_config::StartupWindowMode::Remember => "Remember last state".to_owned(),
                    jfn_config::StartupWindowMode::Windowed => "Open windowed".to_owned(),
                    jfn_config::StartupWindowMode::Maximized => "Open maximized".to_owned(),
                    jfn_config::StartupWindowMode::Fullscreen => "Open fullscreen".to_owned(),
                },
                Message::StartupWindowModeChanged,
            ),
            "How the window opens on the saved display. Requires restart.",
            startup_mode_notice,
        )]
        .spacing(16);
        if jfn_platform_abi::try_lease()
            .is_some_and(|lease| lease.platform().always_on_top_supported())
        {
            advanced = advanced.push(self.toggle(
                ALWAYS_ON_TOP_CONTROL,
                "Always on Top",
                jfn_config::always_on_top(),
                Message::AlwaysOnTopChanged,
                "Keep the window above other windows.",
            ));
        }
        if !self.decoration_options.is_empty() {
            let dec_notice = (jfn_config::configured_window_decorations()
                != self.initial_decorations)
                .then_some("Restart required to apply window decoration changes.");
            advanced = advanced.push(self.selection_with_notice(
                "Window Decorations",
                controls::select(
                    WINDOW_DECORATION_CONTROL,
                    jfn_config::configured_window_decorations(),
                    self.decoration_options.clone(),
                    decoration_label,
                    Message::WindowDecorationsChanged,
                ),
                "How the window titlebar is drawn. Requires restart.",
                dec_notice,
            ));
        }
        if jfn_platform_abi::try_lease()
            .is_some_and(|lease| transparent_titlebar_visible(lease.platform().display()))
        {
            let trans_notice = (jfn_config::transparent_titlebar()
                != self.initial_transparent_titlebar)
                .then_some("Restart required to apply titlebar transparency.");
            advanced = advanced.push(self.toggle_with_notice(
                TRANSPARENT_TITLEBAR_CONTROL,
                "Transparent Titlebar",
                jfn_config::transparent_titlebar(),
                Message::TransparentTitlebarChanged,
                "Overlay traffic light buttons on the window content instead of a separate titlebar. Requires restart.",
                trans_notice,
            ));
        }
        let scroll_notice = (jfn_config::hide_scrollbar() != self.initial_hide_scrollbar)
            .then_some("Restart required to update scrollbar visibility.");
        let log_notice = (jfn_config::log_level() != self.initial_log_level)
            .then_some("Restart required to apply new log level.");
        advanced = advanced
            .push(self.toggle_with_notice(
                HIDE_SCROLLBAR_CONTROL,
                "Hide Scrollbar",
                jfn_config::hide_scrollbar(),
                Message::HideScrollbarChanged,
                "Hide scrollbars throughout the app. Scrolling with the wheel, trackpad, and keyboard still works. Requires restart.",
                scroll_notice,
            ))
            .push(self.setting(
                "Device Name",
                crate::shell::field::field(DEVICE_NAME_FIELD, &self.device_name_default, &self.device_name)
                    .on_input(Message::DeviceNameEdited)
                    .on_submit(Message::CommitDeviceName)
                    .on_unfocus(Message::CommitDeviceName)
                    .padding(Padding::from([8, 10]))
                    .boxed(),
                "Identifies this machine to the server. Leave blank to use the system hostname.",
            ))
            .push(self.selection_with_notice(
                "Log Level",
                controls::select(
                    LOG_LEVEL_CONTROL,
                    log_level,
                    ["", "verbose", "debug", "warn", "error"]
                        .map(str::to_owned)
                        .to_vec(),
                    |value: &String| log_level_label(value),
                    Message::LogLevelChanged,
                ),
                "Set the application log verbosity level. Requires restart.",
                log_notice,
            ))
            .push(self.toggle(
                CHECK_FOR_UPDATES_CONTROL,
                "Check for Updates on Startup",
                jfn_config::check_for_updates(),
                Message::CheckForUpdatesChanged,
                "Check GitHub for new releases when the application starts.",
            ));
        controls = controls.push(self.group(SECTION_TITLES[3], advanced));
        if self.server_available {
            controls = controls
                .push(self.group(
                    SECTION_TITLES[4],
                    column![self.action(
                        OPEN_MPV_CONFIG_CONTROL,
                        "Open mpv config directory",
                        Message::OpenMpvConfigDirectory,
                    )],
                ))
                .push(self.group(
                    SECTION_TITLES[5],
                    column![self.action(
                        RESET_SERVER_CONTROL,
                        "Reset Saved Server",
                        Message::ResetSavedServer,
                    )],
                ));
        }

        scrollable(controls)
            .id(SETTINGS_SCROLL)
            .height(Length::Fill)
            .boxed()
    }

    /// The mode the Hardware Decoding control shows: the stored value itself,
    /// so an unset setting shows the mode mpv is given, not a guess.
    fn selected_hwdec(hwdec: jfn_config::Hwdec) -> String {
        hwdec.as_str().to_owned()
    }

    pub fn hardware_decoding_choices() -> Vec<String> {
        jfn_config::hwdec_options()
            .iter()
            .map(|value| (*value).to_owned())
            .collect()
    }

    pub fn commit_text(&mut self, message: Message) {
        match message {
            Message::CommitDemuxerCache => {
                let normalized = jfn_config::set_demuxer_cache_size(&self.demuxer_cache_size);
                self.demuxer_cache_size = normalized.clone();
                jfn_mpv::api::jfn_mpv_set_demuxer_max_bytes(&normalized);
                jfn_config::settings_save_async();
            }
            Message::CommitAudioPassthrough => {
                jfn_config::set_audio_passthrough(&self.audio_passthrough);
                jfn_config::settings_save_async();
            }
            Message::CommitDeviceName => {
                jfn_config::set_device_name(&self.device_name, &self.device_name_default);
                jfn_config::settings_save_async();
            }
            _ => {}
        }
    }

    /// Commits text drafts before the containing overlay is dismissed.
    pub fn dismiss(&mut self) -> Outcome {
        self.commit_text(Message::CommitDemuxerCache);
        self.commit_text(Message::CommitAudioPassthrough);
        self.commit_text(Message::CommitDeviceName);
        Outcome::Dismiss
    }

    pub fn update(&mut self, message: Message) -> Outcome {
        match message {
            Message::StartupWindowModeChanged(value) => jfn_config::set_startup_window_mode(value),
            Message::AlwaysOnTopChanged(value) => {
                jfn_config::set_always_on_top(value);
                if let Some(lease) = jfn_platform_abi::try_lease() {
                    lease.platform().set_always_on_top(value);
                }
            }
            Message::HardwareDecodingChanged(value) => {
                if let Ok(hwdec) = value.parse::<jfn_config::Hwdec>() {
                    jfn_config::set_hwdec(hwdec);
                    let outcome =
                        jfn_mpv::api::jfn_mpv_apply_hwdec(hwdec.as_str(), hwdec.gpu_api());
                    tracing::info!(
                        target: "Settings",
                        "hwdec={} gpu-api={}: {outcome:?}",
                        hwdec.as_str(),
                        hwdec.gpu_api().unwrap_or("auto"),
                    );
                }
            }
            Message::HdrModeChanged(value) => {
                jfn_config::set_hdr_mode(value);
                jfn_mpv::api::jfn_mpv_set_target_colorspace_hint(value.as_mpv_str());
            }
            Message::DebandChanged(value) => {
                jfn_config::set_deband(value);
                jfn_mpv::api::jfn_mpv_set_deband(value);
            }
            Message::SmoothMotionChanged(value) => {
                jfn_config::set_smooth_motion(value);
                jfn_mpv::api::jfn_mpv_set_smooth_motion(value);
            }
            Message::DemuxerCacheEdited(value) => {
                self.demuxer_cache_size = value;
                return Outcome::None;
            }
            Message::CommitDemuxerCache => {
                self.commit_text(Message::CommitDemuxerCache);
                return Outcome::None;
            }
            Message::AudioPassthroughEdited(value) => {
                self.audio_passthrough = value;
                return Outcome::None;
            }
            Message::CommitAudioPassthrough => {
                self.commit_text(Message::CommitAudioPassthrough);
                return Outcome::None;
            }
            Message::ExclusiveAudioOutputChanged(value) => jfn_config::set_audio_exclusive(value),
            Message::AudioChannelLayoutChanged(value) => jfn_config::set_audio_channels(&value),
            Message::ForceTranscodingChanged(value) => jfn_config::set_force_transcoding(value),
            Message::VideoCodecDisabled(codec, disabled) => {
                let mut codecs = jfn_config::disabled_video_codecs();
                if disabled {
                    codecs.push(codec);
                } else {
                    codecs.retain(|name| name != &codec);
                }
                jfn_config::set_disabled_video_codecs(codecs);
            }
            Message::WindowDecorationsChanged(value) => {
                jfn_config::set_window_decorations(value.map(WindowDecorations::as_str));
            }
            Message::TransparentTitlebarChanged(value) => {
                jfn_config::set_transparent_titlebar(value);
            }
            Message::HideScrollbarChanged(value) => jfn_config::set_hide_scrollbar(value),
            Message::DeviceNameEdited(value) => {
                self.device_name = value;
                return Outcome::None;
            }
            Message::CommitDeviceName => {
                self.commit_text(Message::CommitDeviceName);
                return Outcome::None;
            }
            Message::LogLevelChanged(value) => jfn_config::set_log_level(&value),
            Message::CheckForUpdatesChanged(value) => jfn_config::set_check_for_updates(value),
            Message::OpenMpvConfigDirectory => {
                if let Some(lease) = jfn_platform_abi::try_lease() {
                    lease.platform().open_path(&jfn_paths::mpv_home());
                }
                return Outcome::None;
            }
            Message::ResetSavedServer => {
                self.commit_text(Message::CommitDemuxerCache);
                self.commit_text(Message::CommitAudioPassthrough);
                self.commit_text(Message::CommitDeviceName);
                jfn_config::set_server_url("");
                jfn_config::settings_save_async();
                return Outcome::ResetSavedServer;
            }
        }
        jfn_config::settings_save_async();
        Outcome::None
    }

    pub fn focus_target(&self) -> Option<Id> {
        Some(AUDIO_PASSTHROUGH_FIELD)
    }

    pub fn hwdec_restart_pending(&self) -> bool {
        jfn_mpv::boot::current_raw_handle().is_some()
            && jfn_mpv::boot::boot_gpu_api().as_deref() != jfn_config::hwdec().gpu_api()
    }

    pub fn demuxer_cache_restart_pending(&self) -> bool {
        !self.initial_demuxer_cache_size.is_empty() && jfn_config::demuxer_cache_size().is_empty()
    }

    pub fn restart_pending(&self) -> bool {
        self.hwdec_restart_pending()
            || self.demuxer_cache_restart_pending()
            || jfn_config::startup_window_mode() != self.initial_startup_window_mode
            || jfn_config::configured_window_decorations() != self.initial_decorations
            || jfn_config::transparent_titlebar() != self.initial_transparent_titlebar
            || jfn_config::hide_scrollbar() != self.initial_hide_scrollbar
            || jfn_config::log_level() != self.initial_log_level
    }

    #[cfg(test)]
    pub(crate) fn testing() -> Self {
        Self {
            demuxer_cache_size: String::new(),
            audio_passthrough: String::new(),
            device_name: String::new(),
            device_name_default: "host".to_owned(),
            server_available: false,
            decoration_options: Vec::new(),
            startup_modes: startup_modes(None),
            initial_demuxer_cache_size: String::new(),
            initial_startup_window_mode: jfn_config::startup_window_mode(),
            initial_decorations: jfn_config::configured_window_decorations(),
            initial_transparent_titlebar: jfn_config::transparent_titlebar(),
            initial_hide_scrollbar: jfn_config::hide_scrollbar(),
            initial_log_level: jfn_config::log_level(),
        }
    }

    fn group<'a>(
        &self,
        title: &'a str,
        controls: iced_widget::Column<Element<'a, Message, Theme, iced_wgpu::Renderer>>,
    ) -> Element<'a, Message, Theme, iced_wgpu::Renderer> {
        column![text(title).size(20), controls.spacing(16)]
            .spacing(10)
            .boxed()
    }

    fn setting_with_notice<'a>(
        &self,
        label: &'a str,
        control: Element<'a, Message, Theme, iced_wgpu::Renderer>,
        help: &'a str,
        notice: Option<&'a str>,
    ) -> Element<'a, Message, Theme, iced_wgpu::Renderer> {
        let mut col = column![
            text(label),
            control,
            text(help).size(13).class(Some(theme::MUTED)),
        ];
        if let Some(notice_text) = notice {
            col = col.push(text(notice_text).size(13).class(Some(theme::LINK)).boxed());
        }
        col.spacing(5).boxed()
    }

    fn setting<'a>(
        &self,
        label: &'a str,
        control: Element<'a, Message, Theme, iced_wgpu::Renderer>,
        help: &'a str,
    ) -> Element<'a, Message, Theme, iced_wgpu::Renderer> {
        self.setting_with_notice(label, control, help, None)
    }

    fn selection_with_notice<'a>(
        &self,
        label: &'a str,
        control: Element<'a, Message, Theme, iced_wgpu::Renderer>,
        help: &'a str,
        notice: Option<&'a str>,
    ) -> Element<'a, Message, Theme, iced_wgpu::Renderer> {
        self.setting_with_notice(label, control, help, notice)
    }

    fn selection<'a>(
        &self,
        label: &'a str,
        control: Element<'a, Message, Theme, iced_wgpu::Renderer>,
        help: &'a str,
    ) -> Element<'a, Message, Theme, iced_wgpu::Renderer> {
        self.selection_with_notice(label, control, help, None)
    }

    fn toggle_with_notice<'a>(
        &self,
        id: Id,
        label: &'a str,
        value: bool,
        changed: impl Fn(bool) -> Message + Copy + 'a,
        help: &'a str,
        notice: Option<&'a str>,
    ) -> Element<'a, Message, Theme, iced_wgpu::Renderer> {
        let mut col = column![
            controls::action(
                id,
                checkbox(value).label(label).on_toggle(changed),
                changed(!value),
            ),
            text(help).size(13).class(Some(theme::MUTED)),
        ];
        if let Some(notice_text) = notice {
            col = col.push(text(notice_text).size(13).class(Some(theme::LINK)).boxed());
        }
        col.spacing(5).boxed()
    }

    fn toggle<'a>(
        &self,
        id: Id,
        label: &'a str,
        value: bool,
        changed: impl Fn(bool) -> Message + Copy + 'a,
        help: &'a str,
    ) -> Element<'a, Message, Theme, iced_wgpu::Renderer> {
        self.toggle_with_notice(id, label, value, changed, help, None)
    }

    fn action<'a>(
        &self,
        id: Id,
        label: &'a str,
        message: Message,
    ) -> Element<'a, Message, Theme, iced_wgpu::Renderer> {
        controls::action(id, button(text(label)).on_press(message.clone()), message)
    }
}

fn decoration_options(
    supported: bool,
    options: impl Iterator<Item = WindowDecorations>,
) -> Vec<Option<WindowDecorations>> {
    let options: Vec<_> = options.collect();
    if !supported || options.len() <= 1 {
        return Vec::new();
    }
    std::iter::once(None)
        .chain(options.into_iter().map(Some))
        .collect()
}

/// Maximized is not a distinct state on macOS (zoom) or Wayland, so it is
/// offered only where the window manager has one.
fn startup_modes(display: Option<DisplayBackend>) -> Vec<jfn_config::StartupWindowMode> {
    use jfn_config::StartupWindowMode::{Fullscreen, Maximized, Remember, Windowed};
    match display {
        Some(DisplayBackend::MacOS | DisplayBackend::Wayland) => {
            vec![Remember, Windowed, Fullscreen]
        }
        _ => vec![Remember, Windowed, Maximized, Fullscreen],
    }
}

fn transparent_titlebar_visible(display: DisplayBackend) -> bool {
    display == DisplayBackend::MacOS
}

#[cfg(test)]
fn always_on_top_visible(display: DisplayBackend) -> bool {
    display != DisplayBackend::Wayland
}

#[cfg(test)]
fn control_order(display: DisplayBackend, decorations: bool, server: bool) -> Vec<Id> {
    let mut ids = vec![
        HARDWARE_DECODING_CONTROL,
        HDR_MODE_CONTROL,
        DEBAND_CONTROL,
        SMOOTH_MOTION_CONTROL,
        DEMUXER_CACHE_FIELD,
        AUDIO_PASSTHROUGH_FIELD,
        EXCLUSIVE_AUDIO_CONTROL,
        CHANNEL_LAYOUT_CONTROL,
        FORCE_TRANSCODE_CONTROL,
        STARTUP_MODE_CONTROL,
    ];
    if always_on_top_visible(display) {
        ids.push(ALWAYS_ON_TOP_CONTROL);
    }
    if decorations {
        ids.push(WINDOW_DECORATION_CONTROL);
    }
    if transparent_titlebar_visible(display) {
        ids.push(TRANSPARENT_TITLEBAR_CONTROL);
    }
    ids.extend([
        HIDE_SCROLLBAR_CONTROL,
        DEVICE_NAME_FIELD,
        LOG_LEVEL_CONTROL,
        CHECK_FOR_UPDATES_CONTROL,
    ]);
    if server {
        ids.extend([OPEN_MPV_CONFIG_CONTROL, RESET_SERVER_CONTROL]);
    }
    ids
}

fn hdr_mode_label(value: &jfn_config::HdrMode) -> String {
    match value {
        jfn_config::HdrMode::Auto => "Auto",
        jfn_config::HdrMode::Enabled => "Enabled",
        jfn_config::HdrMode::Disabled => "Disabled",
    }
    .to_owned()
}

fn audio_channel_label(value: &str) -> String {
    match value {
        "" => "Auto",
        "stereo" => "Stereo",
        "5.1" => "5.1 Surround",
        "7.1" => "7.1 Surround",
        value => value,
    }
    .to_owned()
}

fn log_level_label(value: &str) -> String {
    match value {
        "" => "Default (Info)",
        "verbose" => "Verbose",
        "debug" => "Debug",
        "warn" => "Warning",
        "error" => "Error",
        value => value,
    }
    .to_owned()
}

fn decoration_label(value: &Option<WindowDecorations>) -> String {
    match value {
        None => "Auto",
        Some(WindowDecorations::Csd) => "In-app (client-side)",
        Some(WindowDecorations::Server) => "System (server-side)",
        Some(WindowDecorations::ServerThemed) => "System, themed (KDE)",
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jfn_platform_abi::{DisplayBackend, WindowDecorations};

    #[test]
    fn unset_hwdec_shows_the_mode_mpv_is_given() {
        assert_eq!(
            Settings::selected_hwdec(jfn_config::Hwdec::default()),
            jfn_config::HWDEC_DEFAULT
        );
    }

    #[test]
    fn hardware_choices_are_the_mpv_authority() {
        assert_eq!(
            Settings::hardware_decoding_choices(),
            jfn_config::hwdec_options()
        );
    }

    #[test]
    fn decoration_choices_follow_platform_order_after_auto() {
        let choices = decoration_options(
            true,
            [
                WindowDecorations::Csd,
                WindowDecorations::Server,
                WindowDecorations::ServerThemed,
            ]
            .into_iter(),
        );
        assert_eq!(
            choices,
            [
                None,
                Some(WindowDecorations::Csd),
                Some(WindowDecorations::Server),
                Some(WindowDecorations::ServerThemed),
            ]
        );
        assert_eq!(
            choices.iter().map(decoration_label).collect::<Vec<_>>(),
            [
                "Auto",
                "In-app (client-side)",
                "System (server-side)",
                "System, themed (KDE)",
            ]
        );
    }

    #[test]
    fn unsupported_and_csd_only_omit_decorations() {
        assert!(
            decoration_options(
                false,
                [WindowDecorations::Csd, WindowDecorations::Server].into_iter()
            )
            .is_empty()
        );
        assert!(decoration_options(true, [WindowDecorations::Csd].into_iter()).is_empty());
    }

    #[test]
    fn transparent_titlebar_is_macos_only() {
        assert!(
            !startup_modes(Some(DisplayBackend::MacOS))
                .contains(&jfn_config::StartupWindowMode::Maximized)
        );
        assert!(
            !startup_modes(Some(DisplayBackend::Wayland))
                .contains(&jfn_config::StartupWindowMode::Maximized)
        );
        assert!(
            startup_modes(Some(DisplayBackend::Windows))
                .contains(&jfn_config::StartupWindowMode::Maximized)
        );
        assert!(transparent_titlebar_visible(DisplayBackend::MacOS));
        assert!(!transparent_titlebar_visible(DisplayBackend::Wayland));
        assert!(!transparent_titlebar_visible(DisplayBackend::X11));
        assert!(!transparent_titlebar_visible(DisplayBackend::Windows));
    }

    #[test]
    fn labels_and_empty_audio_focus_target_are_stable() {
        assert_eq!(audio_channel_label(""), "Auto");
        assert_eq!(audio_channel_label("5.1"), "5.1 Surround");
        assert_eq!(log_level_label(""), "Default (Info)");
        let settings = Settings::testing();
        assert!(settings.audio_passthrough.is_empty());
        assert_eq!(settings.focus_target(), Some(AUDIO_PASSTHROUGH_FIELD));
    }

    #[test]
    fn section_headings_are_the_six_required_peers_in_order() {
        assert_eq!(
            SECTION_TITLES,
            [
                "Playback",
                "Audio",
                "Transcode",
                "Advanced",
                "MPV config",
                "Server",
            ]
        );
    }

    #[test]
    fn control_order_follows_platform_and_server_visibility() {
        assert_eq!(
            control_order(DisplayBackend::Wayland, true, true),
            [
                HARDWARE_DECODING_CONTROL,
                HDR_MODE_CONTROL,
                DEBAND_CONTROL,
                SMOOTH_MOTION_CONTROL,
                DEMUXER_CACHE_FIELD,
                AUDIO_PASSTHROUGH_FIELD,
                EXCLUSIVE_AUDIO_CONTROL,
                CHANNEL_LAYOUT_CONTROL,
                FORCE_TRANSCODE_CONTROL,
                STARTUP_MODE_CONTROL,
                WINDOW_DECORATION_CONTROL,
                HIDE_SCROLLBAR_CONTROL,
                DEVICE_NAME_FIELD,
                LOG_LEVEL_CONTROL,
                CHECK_FOR_UPDATES_CONTROL,
                OPEN_MPV_CONFIG_CONTROL,
                RESET_SERVER_CONTROL,
            ]
        );
        assert_eq!(
            control_order(DisplayBackend::MacOS, false, false),
            [
                HARDWARE_DECODING_CONTROL,
                HDR_MODE_CONTROL,
                DEBAND_CONTROL,
                SMOOTH_MOTION_CONTROL,
                DEMUXER_CACHE_FIELD,
                AUDIO_PASSTHROUGH_FIELD,
                EXCLUSIVE_AUDIO_CONTROL,
                CHANNEL_LAYOUT_CONTROL,
                FORCE_TRANSCODE_CONTROL,
                STARTUP_MODE_CONTROL,
                ALWAYS_ON_TOP_CONTROL,
                TRANSPARENT_TITLEBAR_CONTROL,
                HIDE_SCROLLBAR_CONTROL,
                DEVICE_NAME_FIELD,
                LOG_LEVEL_CONTROL,
                CHECK_FOR_UPDATES_CONTROL,
            ]
        );
    }

    #[test]
    fn committing_device_name_preserves_the_whitespace_padded_draft() {
        let mut settings = Settings::testing();
        settings.device_name = "  living   room  ".to_owned();

        settings.commit_text(Message::CommitDeviceName);

        assert_eq!(settings.device_name, "  living   room  ");
    }

    #[test]
    fn display_copy_and_explicit_dismissal_are_stable() {
        assert_eq!(TITLE, "Settings");
        assert_eq!(CLOSE_LABEL, "Close Settings");
        assert_eq!(Settings::testing().dismiss(), Outcome::Dismiss);
    }

    #[test]
    fn restart_pending_tracks_restart_sensitive_settings() {
        let mut settings = Settings::testing();
        settings.initial_log_level = "info".to_owned();
        jfn_config::set_log_level("info");
        assert!(!settings.restart_pending());

        jfn_config::set_log_level("debug");
        assert!(settings.restart_pending());

        jfn_config::set_log_level("info");
        assert!(!settings.restart_pending());

        settings.initial_hide_scrollbar = false;
        jfn_config::set_hide_scrollbar(true);
        assert!(settings.restart_pending());
        jfn_config::set_hide_scrollbar(false);
        assert!(!settings.restart_pending());
    }

    #[test]
    fn demuxer_cache_commit_normalizes_and_tracks_clear_restart() {
        assert_eq!(hdr_mode_label(&jfn_config::HdrMode::Auto), "Auto");
        assert_eq!(hdr_mode_label(&jfn_config::HdrMode::Enabled), "Enabled");
        assert_eq!(hdr_mode_label(&jfn_config::HdrMode::Disabled), "Disabled");

        let mut settings = Settings::testing();
        settings.initial_demuxer_cache_size = "256MiB".to_owned();
        settings.demuxer_cache_size = "512".to_owned();
        settings.commit_text(Message::CommitDemuxerCache);
        assert_eq!(settings.demuxer_cache_size, "512MiB");
        assert_eq!(jfn_config::demuxer_cache_size(), "512MiB");
        assert!(!settings.demuxer_cache_restart_pending());

        settings.demuxer_cache_size.clear();
        settings.commit_text(Message::CommitDemuxerCache);
        assert!(settings.demuxer_cache_size.is_empty());
        assert!(settings.demuxer_cache_restart_pending());
    }
}
