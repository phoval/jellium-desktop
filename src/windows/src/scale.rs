//! The Windows scale rule: the DPI the OS reports, the extent a client rect
//! at that DPI names, and the pointer mapping that extent gives.

use std::num::NonZeroU64;

use jfn_platform_abi::{
    ExtentError, LogicalPoint, PhysicalPoint, PhysicalSize, Scale, WindowExtent, WindowStateError,
};
#[cfg(target_os = "windows")]
use jfn_platform_abi::{WindowPlacement, WindowPos};

/// The DPI every Windows scale is expressed against.
pub const BASE_DPI: NonZeroU64 = match NonZeroU64::new(96) {
    Some(d) => d,
    None => unreachable!(),
};

/// The exact `dpi / 96`. `None` for a zero DPI.
pub fn scale_from_dpi(dpi: u32) -> Option<Scale> {
    Scale::from_ratio(u64::from(dpi), BASE_DPI)
}

/// The scale Windows reports for a raw `GetDpiFor*` result.
///
/// Logs the raw DPI beside the value reported whenever the exact conversion
/// rejects it; [`Scale::ONE`] is what this backend reports then.
pub fn report_dpi(source: &str, dpi: u32) -> Scale {
    if let Some(scale) = scale_from_dpi(dpi) {
        return scale;
    }
    let reported = Scale::ONE;
    tracing::warn!(
        target: "platform",
        "{source} reported {dpi} DPI; Windows reports {reported}"
    );
    reported
}

/// Effective DPI scale for `monitor`, falling back to `None` if Win32 rejects it.
#[cfg(target_os = "windows")]
fn scale_for_monitor(monitor: windows::Win32::Graphics::Gdi::HMONITOR) -> Option<Scale> {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let mut dpi_x: u32 = 0;
    let mut dpi_y: u32 = 0;
    unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.ok()?;
    scale_from_dpi(dpi_x)
}

/// The scale Windows reports for the monitor containing `at`, falling back to
/// `GetDpiForSystem()` when `at` is absent or the monitor query fails.
#[cfg(target_os = "windows")]
pub fn display_scale(at: Option<WindowPos>) -> Scale {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
    if let Some(pos) = at {
        let monitor =
            unsafe { MonitorFromPoint(POINT { x: pos.x, y: pos.y }, MONITOR_DEFAULTTONEAREST) };
        if let Some(scale) = scale_for_monitor(monitor) {
            return scale;
        }
    }
    crate::platform::win_display_scale()
}

/// The scale Windows reports for a saved [`WindowPlacement`]: resolves the
/// named monitor directly under `PerMonitorV2` (where saved positions are
/// relative to that monitor's work area), falling back to [`display_scale`].
#[cfg(target_os = "windows")]
pub fn placement_display_scale(placement: Option<&WindowPlacement>) -> Scale {
    if let Some(screen) = placement.and_then(WindowPlacement::screen)
        && let Some(monitor) = crate::monitor::Monitor::find_handle(screen)
        && let Some(scale) = scale_for_monitor(monitor)
    {
        return scale;
    }
    display_scale(placement.map(WindowPlacement::position))
}

/// The extent a client rect and a window DPI name.
///
/// Windows publishes no logical size, so this backend divides the client
/// size by the scale that DPI names.
pub fn extent(client: PhysicalSize, dpi: u32) -> Result<WindowExtent, ClientExtentError> {
    let scale = scale_from_dpi(dpi).ok_or(ClientExtentError::ZeroDpi)?;
    let logical = client.to_logical(scale).map_err(ExtentError::from)?;
    Ok(WindowExtent::new(client, scale, logical)?)
}

#[derive(Copy, Clone, Debug, PartialEq, thiserror::Error)]
pub enum ClientExtentError {
    #[error("the window DPI is zero")]
    ZeroDpi,
    #[error("the window's client rect could not be read")]
    ClientRect,
    #[error(transparent)]
    Extent(#[from] ExtentError),
}

impl From<ClientExtentError> for jfn_platform_abi::WindowStateError {
    fn from(e: ClientExtentError) -> Self {
        match e {
            ClientExtentError::ZeroDpi => Self::ZeroDpi,
            ClientExtentError::ClientRect => Self::ClientRect,
            ClientExtentError::Extent(e) => Self::Extent(e),
        }
    }
}

pub fn view_point(
    sampled: Result<WindowExtent, WindowStateError>,
    p: PhysicalPoint,
) -> Result<LogicalPoint, WindowStateError> {
    match sampled {
        Ok(extent) => Ok(extent.to_logical_point(p)),
        Err(WindowStateError::NoWindow) => Ok(LogicalPoint { x: p.x, y: p.y }),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jfn_platform_abi::COVERED_SCALES;

    /// The DPI Windows reports for each scale in the covered set — the
    /// display-scaling percentages 50, 75, 100, 125, 150 and 200 of 96.
    const COVERED_DPI: [u32; 6] = [48, 72, 96, 120, 144, 192];

    const CLIENT: PhysicalSize = PhysicalSize { w: 1280, h: 720 };

    #[test]
    fn every_covered_scale_has_its_windows_dpi() {
        assert_eq!(
            COVERED_DPI.map(scale_from_dpi).to_vec(),
            COVERED_SCALES.map(Some).to_vec()
        );
    }

    #[test]
    fn the_extent_carries_the_reported_scale_at_every_covered_scale() {
        let scales: Vec<Result<Scale, ClientExtentError>> = COVERED_DPI
            .into_iter()
            .map(|dpi| Ok(extent(CLIENT, dpi)?.scale()))
            .collect();
        assert_eq!(scales, COVERED_SCALES.map(Ok).to_vec());
    }

    #[test]
    fn the_last_physical_pixel_maps_to_the_last_logical_pixel_at_every_covered_scale() {
        let corners: Vec<Result<(LogicalPoint, LogicalPoint), WindowStateError>> = COVERED_DPI
            .into_iter()
            .map(|dpi| {
                let e = extent(CLIENT, dpi)?;
                let logical = e.logical();
                let last = view_point(
                    Ok(e),
                    PhysicalPoint {
                        x: CLIENT.w - 1,
                        y: CLIENT.h - 1,
                    },
                )?;
                Ok((
                    last,
                    LogicalPoint {
                        x: logical.w - 1,
                        y: logical.h - 1,
                    },
                ))
            })
            .collect();
        let agrees: Vec<Result<bool, WindowStateError>> = corners
            .into_iter()
            .map(|pair| pair.map(|(got, want)| got == want))
            .collect();
        assert_eq!(agrees, vec![Ok(true); COVERED_DPI.len()]);
    }

    #[test]
    fn a_zero_dpi_reports_one() {
        assert_eq!(scale_from_dpi(0), None);
        assert_eq!(report_dpi("test", 0), Scale::ONE);
        assert_eq!(extent(CLIENT, 0), Err(ClientExtentError::ZeroDpi));
        let physical = PhysicalSize { w: 0, h: 720 };
        assert_eq!(
            extent(physical, 96),
            Err(ClientExtentError::Extent(ExtentError::BelowTwoPixels {
                physical,
                logical: jfn_platform_abi::LogicalSize { w: 0, h: 720 },
            }))
        );
    }

    #[test]
    fn a_pointer_maps_by_the_identity_before_the_first_sample() {
        assert_eq!(
            view_point(
                Err(WindowStateError::NoWindow),
                PhysicalPoint { x: 37, y: 11 }
            ),
            Ok(LogicalPoint { x: 37, y: 11 })
        );
    }
}
