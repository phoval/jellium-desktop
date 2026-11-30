//! Lightweight Picture-in-Picture (mini-player) over mpv's native window
//! properties (`border`, `ontop`, `geometry`).
//!
//! Supported on backends where mpv owns the window (Windows and macOS).

use jfn_config::JfnWindowGeometry;
use jfn_platform_abi::{WindowPlacement, WindowState};
use parking_lot::Mutex;

/// 30% of screen width, anchored bottom-right with a 24px margin.
const PIP_GEOMETRY: &str = "30%-24-24";
/// 30% of screen height for portrait videos so mpv derives width from video
/// aspect without overflowing vertically.
const PIP_GEOMETRY_PORTRAIT: &str = "x30%-24-24";

#[derive(Clone, Debug)]
struct SavedState {
    geometry: JfnWindowGeometry,
    was_fullscreen: bool,
    was_maximized: bool,
}

static STATE: Mutex<Option<SavedState>> = Mutex::new(None);

/// True on backends where mpv owns the top-level window (Windows and macOS).
pub fn is_supported() -> bool {
    jfn_platform_abi::try_lease().is_some_and(|p| p.picture_in_picture_supported())
}

pub fn is_active() -> bool {
    STATE.lock().is_some()
}

/// Returns the pre-PiP geometry while PiP is active so exit persistence never
/// overwrites the normal window bounds with the compact PiP window.
pub fn saved_geometry() -> Option<JfnWindowGeometry> {
    STATE.lock().as_ref().map(|s| s.geometry.clone())
}

pub fn toggle() {
    if !is_supported() {
        return;
    }
    if is_active() {
        exit();
    } else {
        enter();
    }
}

pub fn set_enabled(enabled: bool, aspect_ratio: Option<f64>) {
    if !is_supported() {
        return;
    }
    if enabled {
        enter_with_aspect(aspect_ratio);
    } else {
        exit();
    }
}

pub fn enter() {
    enter_with_aspect(None);
}

fn pip_geometry_for_aspect(aspect_ratio: Option<f64>) -> &'static str {
    match aspect_ratio {
        Some(ratio) if ratio.is_finite() && ratio > 0.0 && ratio < 1.0 => PIP_GEOMETRY_PORTRAIT,
        _ => PIP_GEOMETRY,
    }
}

fn enter_with_aspect(aspect_ratio: Option<f64>) {
    let Some(platform) = jfn_platform_abi::try_lease() else {
        return;
    };
    if !platform.picture_in_picture_supported() {
        return;
    }

    let source = platform.window_owner().source();
    let live = source.window_state().ok();
    let placement = source.window_placement().ok().flatten();
    let prior_saved = jfn_config::window_geometry();
    let was_max_before_fs =
        jfn_playback::browser_sink::jfn_playback_was_maximized_before_fullscreen();

    let saved = capture_restore_state(live, placement, prior_saved, was_max_before_fs);

    {
        let mut slot = STATE.lock();
        if slot.is_some() {
            return;
        }
        *slot = Some(saved.clone());
    }

    if saved.was_fullscreen {
        platform.set_fullscreen(false);
    }
    jfn_platform_abi::set_pip_active(true);
    jfn_mpv::api::jfn_mpv_set_border(false);
    jfn_mpv::api::jfn_mpv_set_ontop(true);
    jfn_mpv::api::jfn_mpv_set_geometry_str(pip_geometry_for_aspect(aspect_ratio));
    jfn_playback::exec_js::call("window._nativePictureInPictureChanged?.(true)");
}

pub fn exit() {
    let Some(saved) = STATE.lock().take() else {
        return;
    };

    jfn_platform_abi::set_pip_active(false);
    jfn_mpv::api::jfn_mpv_set_border(true);
    jfn_mpv::api::jfn_mpv_set_ontop(jfn_config::always_on_top());
    if let Some(geom) = format_restore_geometry(&saved.geometry) {
        jfn_mpv::api::jfn_mpv_set_geometry_str(&geom);
    }
    if saved.was_maximized {
        jfn_mpv::api::jfn_mpv_set_window_maximized(true);
    }
    if saved.was_fullscreen
        && let Some(platform) = jfn_platform_abi::try_lease()
    {
        platform.set_fullscreen(true);
    }
    jfn_playback::exec_js::call("window._nativePictureInPictureChanged?.(false)");
}

fn capture_restore_state(
    live: Option<WindowState>,
    placement: Option<WindowPlacement>,
    prior_saved: JfnWindowGeometry,
    was_max_before_fs: bool,
) -> SavedState {
    match live {
        Some(window) if window.fullscreen => {
            let mut geometry = prior_saved;
            geometry.maximized = was_max_before_fs;
            SavedState {
                geometry,
                was_fullscreen: true,
                was_maximized: was_max_before_fs,
            }
        }
        Some(window) if window.maximized => {
            let mut geometry = prior_saved;
            geometry.maximized = true;
            SavedState {
                geometry,
                was_fullscreen: false,
                was_maximized: true,
            }
        }
        Some(window) => SavedState {
            geometry: JfnWindowGeometry {
                logical: Some(window.extent.logical()),
                physical: Some(window.extent.physical()),
                placement,
                maximized: false,
            },
            was_fullscreen: false,
            was_maximized: false,
        },
        None => SavedState {
            was_fullscreen: false,
            was_maximized: prior_saved.maximized,
            geometry: prior_saved,
        },
    }
}

fn format_restore_geometry(g: &JfnWindowGeometry) -> Option<String> {
    let physical = g.physical?;
    let mut s = format!("{}x{}", physical.w, physical.h);
    if let Some(placement) = &g.placement {
        let pos = placement.position();
        s.push_str(&format!("+{}+{}", pos.x, pos.y));
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jfn_platform_abi::{PhysicalSize, WindowPos};

    #[test]
    fn restore_geometry_formats_size_with_optional_position() {
        let no_pos = JfnWindowGeometry {
            physical: Some(PhysicalSize { w: 1600, h: 900 }),
            ..JfnWindowGeometry::default()
        };
        assert_eq!(
            format_restore_geometry(&no_pos).as_deref(),
            Some("1600x900")
        );

        let with_pos = JfnWindowGeometry {
            physical: Some(PhysicalSize { w: 1280, h: 720 }),
            placement: Some(WindowPlacement::new(None, WindowPos { x: 100, y: 50 })),
            ..JfnWindowGeometry::default()
        };
        assert_eq!(
            format_restore_geometry(&with_pos).as_deref(),
            Some("1280x720+100+50")
        );

        let negative_pos = JfnWindowGeometry {
            physical: Some(PhysicalSize { w: 1280, h: 720 }),
            placement: Some(WindowPlacement::new(None, WindowPos { x: -1920, y: -40 })),
            ..JfnWindowGeometry::default()
        };
        assert_eq!(
            format_restore_geometry(&negative_pos).as_deref(),
            Some("1280x720+-1920+-40")
        );

        assert_eq!(format_restore_geometry(&JfnWindowGeometry::default()), None);
    }

    #[test]
    fn capture_preserves_prior_unmaximized_bounds_when_entering_from_fullscreen_or_maximized() {
        let prior = JfnWindowGeometry {
            physical: Some(PhysicalSize { w: 1400, h: 800 }),
            placement: Some(WindowPlacement::new(None, WindowPos { x: 80, y: 60 })),
            ..JfnWindowGeometry::default()
        };
        let state = capture_restore_state(None, None, prior.clone(), false);
        assert_eq!(state.geometry.physical, prior.physical);
        assert!(!state.was_fullscreen);
        assert!(!state.was_maximized);
    }

    #[test]
    fn pip_geometry_uses_height_anchor_only_for_valid_portrait_aspect() {
        assert_eq!(pip_geometry_for_aspect(None), PIP_GEOMETRY);
        assert_eq!(pip_geometry_for_aspect(Some(16.0 / 9.0)), PIP_GEOMETRY);
        assert_eq!(pip_geometry_for_aspect(Some(1.0)), PIP_GEOMETRY);
        assert_eq!(pip_geometry_for_aspect(Some(f64::NAN)), PIP_GEOMETRY);
        assert_eq!(pip_geometry_for_aspect(Some(0.0)), PIP_GEOMETRY);
        assert_eq!(
            pip_geometry_for_aspect(Some(9.0 / 16.0)),
            PIP_GEOMETRY_PORTRAIT
        );
    }
}
