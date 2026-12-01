//! Hwdec mode policy: which mpv hardware-decode backends each OS offers.

pub const HWDEC_DEFAULT: &str = "auto";

#[expect(
    dead_code,
    reason = "every OS row stays compiled; only CURRENT_OS's variant is constructed"
)]
enum TargetOs {
    Linux,
    Windows,
    Macos,
}

#[cfg(target_os = "linux")]
const CURRENT_OS: TargetOs = TargetOs::Linux;
#[cfg(target_os = "windows")]
const CURRENT_OS: TargetOs = TargetOs::Windows;
#[cfg(target_os = "macos")]
const CURRENT_OS: TargetOs = TargetOs::Macos;

pub fn hwdec_options() -> &'static [&'static str] {
    match CURRENT_OS {
        TargetOs::Linux => &["auto", "no", "vaapi", "nvdec", "vulkan"],
        // mpv has no zero-copy D3D12 interop on Windows (`hwdec=d3d12va`
        // fails device creation and falls back to software); `d3d12va-copy`
        // is the working D3D12 hardware decoder.
        TargetOs::Windows => &["auto", "no", "d3d11va", "d3d12va-copy", "nvdec", "vulkan"],
        TargetOs::Macos => &["auto", "no", "videotoolbox", "vulkan"],
    }
}

/// A hardware-decode mode this OS offers, parsed once from user input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hwdec(&'static str);

impl Hwdec {
    /// The mpv `hwdec` option value.
    pub fn as_str(self) -> &'static str {
        self.0
    }

    /// The mpv `gpu-api` this mode's interop needs, when mpv's own GPU API
    /// probe would not pick it.
    ///
    /// `hwdec=vulkan` requires `gpu-api=vulkan` for zero-copy Vulkan Video
    /// interop; every other mode leaves mpv's platform default in charge
    /// (e.g. Direct3D 11 on Windows).
    pub fn gpu_api(self) -> Option<&'static str> {
        match self.0 {
            "vulkan" => Some("vulkan"),
            _ => None,
        }
    }
}

impl Default for Hwdec {
    fn default() -> Self {
        Hwdec(HWDEC_DEFAULT)
    }
}

impl serde::Serialize for Hwdec {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> serde::Deserialize<'de> for Hwdec {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct HwdecVisitor;

        impl<'de> serde::de::Visitor<'de> for HwdecVisitor {
            type Value = Hwdec;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a hardware-decode mode this OS offers")
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
                v.parse().map_err(serde::de::Error::custom)
            }
        }

        deserializer.deserialize_str(HwdecVisitor)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("'{value}' is not a hardware-decode mode this OS offers")]
pub struct UnknownHwdec {
    value: String,
}

impl std::str::FromStr for Hwdec {
    type Err = UnknownHwdec;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        // Legacy settings migration: earlier builds offered `"d3d12va"` on
        // Windows, which falls back to software in mpv; upgrade it to
        // `"d3d12va-copy"` when offered on this OS.
        let normalized = if value == "d3d12va" {
            "d3d12va-copy"
        } else {
            value
        };
        hwdec_options()
            .iter()
            .find(|option| **option == normalized)
            .map(|option| Hwdec(option))
            .ok_or_else(|| UnknownHwdec {
                value: value.to_owned(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_always_valid() {
        assert_eq!(
            "auto".parse::<Hwdec>().ok().map(Hwdec::as_str),
            Some("auto")
        );
        assert_eq!("no".parse::<Hwdec>().ok().map(Hwdec::as_str), Some("no"));
        assert_eq!(HWDEC_DEFAULT.parse::<Hwdec>().ok(), Some(Hwdec::default()));
    }

    /// Jellium automatically selects a supported hardware decoder unless the
    /// user explicitly chooses software decoding or a particular backend.
    #[test]
    fn default_is_automatic_hardware_detection() {
        assert_eq!(Hwdec::default().as_str(), "auto");
    }

    #[test]
    fn gpu_api_is_pinned_only_for_vulkan() {
        for option in hwdec_options() {
            let hwdec: Hwdec = option.parse().unwrap();
            let expected = (*option == "vulkan").then_some("vulkan");
            assert_eq!(hwdec.gpu_api(), expected, "{option}");
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn legacy_d3d12va_upgrades_to_d3d12va_copy() {
        let hwdec: Hwdec = "d3d12va".parse().unwrap();
        assert_eq!(hwdec.as_str(), "d3d12va-copy");
        assert_eq!(hwdec.gpu_api(), None);
    }

    #[test]
    fn rejects_garbage() {
        let error = "".parse::<Hwdec>().unwrap_err();
        assert_eq!(
            error.to_string(),
            "'' is not a hardware-decode mode this OS offers"
        );
        let error = "garbage".parse::<Hwdec>().unwrap_err();
        assert_eq!(
            error.to_string(),
            "'garbage' is not a hardware-decode mode this OS offers"
        );
    }

    /// settings.json is read through `lenient` (an owned `serde_json::Value`),
    /// so a saved mode must survive that path and garbage must still be ignored.
    #[test]
    fn saved_mode_survives_settings_load() {
        let load = |json: &str| {
            serde_json::from_str::<crate::SettingsFile>(json)
                .expect("valid json")
                .hwdec
                .map(Hwdec::as_str)
        };
        assert_eq!(load(r#"{"hwdec":"auto"}"#), Some("auto"));
        assert_eq!(load(r#"{"hwdec":"garbage"}"#), None);
    }
}
