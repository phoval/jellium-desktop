//! Startup update availability check policy and native modal.

use iced_core::text::Wrapping;
use iced_core::widget::Id;
use iced_core::{Alignment, Color, Element, Length, Padding};
use iced_widget::{
    Widget as _, button, column, container, mouse_area, row, scrollable, space, text,
};
use jfn_cef::ReleaseInfo;

use crate::shell::controls;
use crate::shell::theme::{self, Theme};

pub const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/phoval/jellium-desktop/releases/latest";

pub const NOTES_SCROLL: Id = Id::new("shell-update-notes-scroll");
pub const CLOSE_CONTROL: Id = Id::new("shell-update-close");
pub const DOWNLOAD_CONTROL: Id = Id::new("shell-update-download");
pub const LATER_CONTROL: Id = Id::new("shell-update-later");
pub const SKIP_CONTROL: Id = Id::new("shell-update-skip");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct SemVer<'a> {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Option<&'a str>,
}

fn parse_version(raw: &str) -> Option<SemVer<'_>> {
    let trimmed = raw.trim().strip_prefix(['v', 'V']).unwrap_or(raw.trim());
    let without_build = trimmed.split('+').next()?;
    let (core, prerelease) = match without_build.split_once('-') {
        Some((core, pre)) if !pre.is_empty() => (core, Some(pre)),
        Some(_) => return None,
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
        prerelease,
    })
}

/// True when running inside a Flatpak sandbox, where updates are managed by
/// Flatpak/Flathub rather than the application.
pub fn is_flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some()
}

/// True for `-dev` builds (such as `0.1.0-dev` or `0.1.0-dev+0ebf3da`).
pub fn is_dev_version(version: &str) -> bool {
    parse_version(version).is_some_and(|v| {
        v.prerelease
            .is_some_and(|pre| pre == "dev" || pre.starts_with("dev.") || pre.starts_with("dev-"))
    })
}

/// Startup gate: checks once on launch only when enabled in config, not a
/// `-dev` build, and not inside Flatpak.
pub fn should_check_on_startup(current_version: &str, check_enabled: bool, flatpak: bool) -> bool {
    check_enabled && !flatpak && !is_dev_version(current_version)
}

/// True when `latest` is a stable semver strictly newer than `current`.
pub fn is_newer_release(current: &str, latest: &str) -> bool {
    let (Some(cur), Some(lat)) = (parse_version(current), parse_version(latest)) else {
        return false;
    };
    if lat.prerelease.is_some() {
        return false;
    }
    let cur_tuple = (cur.major, cur.minor, cur.patch);
    let lat_tuple = (lat.major, lat.minor, lat.patch);
    lat_tuple > cur_tuple || (lat_tuple == cur_tuple && cur.prerelease.is_some())
}

/// True when `release` should be shown to the user given the running version
/// and any previously skipped version.
pub fn should_notify(current_version: &str, ignored_version: &str, release: &ReleaseInfo) -> bool {
    let ignored = ignored_version.trim();
    let ignored = ignored.strip_prefix(['v', 'V']).unwrap_or(ignored);
    is_newer_release(current_version, &release.version) && ignored != release.version
}

#[derive(Clone, Debug)]
pub enum Message {
    Download,
    Later,
    SkipVersion,
    Swallow,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    None,
    Dismiss,
}

pub struct UpdateAvailable {
    current_version: String,
    release: ReleaseInfo,
}

impl UpdateAvailable {
    pub fn new(current_version: String, release: ReleaseInfo) -> Self {
        Self {
            current_version,
            release,
        }
    }

    pub fn release(&self) -> &ReleaseInfo {
        &self.release
    }

    pub fn update(&self, message: Message) -> Outcome {
        match message {
            Message::Swallow => Outcome::None,
            Message::Later => Outcome::Dismiss,
            Message::Download => {
                if let Some(lease) = jfn_platform_abi::try_lease() {
                    lease.platform().open_external_url(&self.release.url);
                }
                Outcome::Dismiss
            }
            Message::SkipVersion => {
                jfn_config::set_ignored_update_version(&self.release.version);
                jfn_config::settings_save_async();
                Outcome::Dismiss
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message, Theme, iced_wgpu::Renderer> {
        let close = controls::action(
            CLOSE_CONTROL,
            button(text("\u{00d7}").size(18))
                .on_press(Message::Later)
                .class(theme::ButtonClass::Chrome),
            Message::Later,
        );
        let header = row![
            text("Update available").size(20),
            space::horizontal(),
            close,
        ]
        .align_y(Alignment::Center)
        .spacing(12);

        let version_line = format!("{} \u{2192} {}", self.current_version, self.release.version);
        let mut details = column![
            text("A new version of Jellium Desktop is available.").boxed(),
            text(version_line).class(Some(theme::LINK)).boxed(),
        ]
        .spacing(8);

        if let Some(title) = self.distinct_release_name() {
            details = details.push(text(title).size(13).class(Some(theme::MUTED)).boxed());
        }

        if let Some(notes) = self.release.notes.as_deref() {
            let notes_box = container(
                scrollable(text(notes).size(13).wrapping(Wrapping::WordOrGlyph))
                    .id(NOTES_SCROLL)
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fixed(180.0))
            .padding(Padding::from([10, 12]))
            .class(theme::ContainerClass::Well);
            details = details.push(notes_box.boxed());
        }

        let skip = controls::action(
            SKIP_CONTROL,
            button(text("Skip this version"))
                .on_press(Message::SkipVersion)
                .class(theme::ButtonClass::Chrome)
                .padding(Padding::from([8, 12])),
            Message::SkipVersion,
        );
        let later = controls::action(
            LATER_CONTROL,
            button(text("Later"))
                .on_press(Message::Later)
                .class(theme::ButtonClass::Tab)
                .padding(Padding::from([8, 14])),
            Message::Later,
        );
        let download = controls::action(
            DOWNLOAD_CONTROL,
            button(text("Download"))
                .on_press(Message::Download)
                .class(theme::ButtonClass::Primary)
                .padding(Padding::from([8, 16])),
            Message::Download,
        );
        let actions = row![skip, space::horizontal(), later, download]
            .align_y(Alignment::Center)
            .spacing(10);

        let body = column![header, details, actions].spacing(18);
        let card = mouse_area(
            container(body)
                .width(Length::Fixed(450.0))
                .padding(Padding::from([18, 24]))
                .clip(true)
                .class(theme::ContainerClass::Card),
        )
        .on_press(Message::Swallow);

        mouse_area(
            container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(24)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .class(theme::ContainerClass::Backdrop),
        )
        .on_press(Message::Later)
        .boxed()
    }

    fn distinct_release_name(&self) -> Option<&str> {
        let name = self.release.name.as_deref()?;
        if name == self.release.tag || name == self.release.version {
            return None;
        }
        Some(name)
    }

    pub fn backdrop(&self) -> Color {
        Color {
            a: 0.5,
            ..Color::BLACK
        }
    }

    pub fn focus_target(&self) -> Option<Id> {
        Some(DOWNLOAD_CONTROL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_release(version: &str) -> ReleaseInfo {
        ReleaseInfo {
            version: version.to_owned(),
            tag: format!("v{version}"),
            url: format!("https://github.com/phoval/jellium-desktop/releases/tag/v{version}"),
            name: Some(format!("Jellium Desktop {version}")),
            notes: Some("- Bug fixes and improvements".to_owned()),
        }
    }

    #[test]
    fn dev_versions_disable_startup_check() {
        assert!(is_dev_version("0.1.0-dev"));
        assert!(is_dev_version("0.1.0-dev+0ebf3da"));
        assert!(is_dev_version("0.1.0-dev+0ebf3da-dirty"));
        assert!(is_dev_version("0.1.0-dev.2"));
        assert!(!is_dev_version("0.1.0"));
        assert!(!is_dev_version("0.1.0-rc.1"));

        assert!(!should_check_on_startup("0.1.0-dev", true, false));
        assert!(!should_check_on_startup("0.1.0-dev+0ebf3da", true, false));
        assert!(!should_check_on_startup("0.1.0", false, false));
        assert!(!should_check_on_startup("0.1.0", true, true));
        assert!(should_check_on_startup("0.1.0", true, false));
    }

    #[test]
    fn compares_stable_semver_releases() {
        assert!(is_newer_release("0.1.0", "0.2.0"));
        assert!(is_newer_release("0.1.0", "v0.1.1"));
        assert!(is_newer_release("0.9.9", "1.0.0"));
        assert!(is_newer_release("0.2.0-rc.1", "0.2.0"));

        assert!(!is_newer_release("0.2.0", "0.2.0"));
        assert!(!is_newer_release("0.2.1", "0.2.0"));
        assert!(!is_newer_release("0.1.0", "0.2.0-rc.1"));
        assert!(!is_newer_release("0.1.0", "not-a-version"));
        assert!(!is_newer_release("not-a-version", "0.2.0"));
    }

    #[test]
    fn skipped_version_suppresses_notification_until_newer_release() {
        let r020 = sample_release("0.2.0");
        let r030 = sample_release("0.3.0");

        assert!(should_notify("0.1.0", "", &r020));
        assert!(!should_notify("0.1.0", "0.2.0", &r020));
        assert!(!should_notify("0.1.0", "v0.2.0", &r020));
        assert!(should_notify("0.1.0", "0.2.0", &r030));
    }

    #[test]
    fn modal_messages_have_expected_outcomes() {
        let modal = UpdateAvailable::new("0.1.0".to_owned(), sample_release("0.2.0"));
        assert_eq!(modal.backdrop().a, 0.5);
        assert_eq!(modal.focus_target(), Some(DOWNLOAD_CONTROL));
        assert_eq!(modal.update(Message::Swallow), Outcome::None);
        assert_eq!(modal.update(Message::Later), Outcome::Dismiss);
        assert_eq!(modal.update(Message::Download), Outcome::Dismiss);
    }

    #[test]
    fn skip_version_persists_ignored_release_and_dismisses() {
        jfn_config::set_ignored_update_version("");
        let modal = UpdateAvailable::new("0.1.0".to_owned(), sample_release("0.2.0"));
        assert_eq!(modal.update(Message::SkipVersion), Outcome::Dismiss);
        assert_eq!(jfn_config::ignored_update_version(), "0.2.0");
        jfn_config::set_ignored_update_version("");
    }
}
