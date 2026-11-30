//! Application menu policy, composed into the shell and CEF adapters at startup.

use jfn_platform_abi::{
    MenuDelivery, MenuItem, MenuKind, MenuOpenError, MenuRequest, MenuSelection, WindowPoint,
};

// CEF's custom command range. Shell edit menus use their own request-local IDs.
const TOGGLE_FULLSCREEN: i32 = 26_500;
const CLIENT_SETTINGS: i32 = TOGGLE_FULLSCREEN + 1;
const EXIT: i32 = TOGGLE_FULLSCREEN + 2;
const TOGGLE_ALWAYS_ON_TOP: i32 = TOGGLE_FULLSCREEN + 3;
const TOGGLE_PIP: i32 = TOGGLE_FULLSCREEN + 4;

fn always_on_top_supported() -> bool {
    jfn_platform_abi::try_lease().is_some_and(|platform| platform.always_on_top_supported())
}

fn items(restricted: bool, always_on_top: bool, pip: bool) -> Vec<MenuItem> {
    [
        (TOGGLE_FULLSCREEN, "Toggle Fullscreen"),
        (TOGGLE_PIP, "Toggle Picture-in-Picture"),
        (TOGGLE_ALWAYS_ON_TOP, "Toggle Always on Top"),
        (CLIENT_SETTINGS, "Settings"),
        (EXIT, "Exit"),
    ]
    .into_iter()
    .filter(|(id, _)| {
        (!restricted || *id != CLIENT_SETTINGS)
            && (always_on_top || *id != TOGGLE_ALWAYS_ON_TOP)
            && (pip || *id != TOGGLE_PIP)
    })
    .map(|(id, label)| MenuItem {
        id,
        label: label.to_owned(),
        enabled: true,
        separator: false,
    })
    .collect()
}

fn dispatch(id: i32) -> bool {
    match id {
        TOGGLE_FULLSCREEN => {
            if let Some(platform) = jfn_platform_abi::try_lease() {
                platform.toggle_fullscreen();
            }
        }
        TOGGLE_PIP => crate::pip::toggle(),
        TOGGLE_ALWAYS_ON_TOP => {
            let next = !jfn_config::always_on_top();
            jfn_config::set_always_on_top(next);
            jfn_config::settings_save_async();
            if let Some(platform) = jfn_platform_abi::try_lease() {
                platform.set_always_on_top(next);
            }
        }
        CLIENT_SETTINGS => crate::shell::shell_open_client_settings(),
        EXIT => jfn_playback::shutdown::jfn_shutdown_initiate(),
        _ => return false,
    }
    true
}

fn open_host(
    anchor: WindowPoint,
    basis: jfn_platform_abi::WindowBasis,
    restricted: bool,
) -> Result<(), MenuOpenError> {
    let Some(platform) = jfn_platform_abi::try_lease() else {
        return Ok(());
    };
    let MenuDelivery::Host(host) = platform.menu_delivery(MenuKind::ContextMenu) else {
        return Ok(());
    };
    host.open(MenuRequest {
        items: items(
            restricted,
            platform.always_on_top_supported(),
            crate::pip::is_supported(),
        ),
        anchor,
        basis,
        width: 0,
        initial: jfn_platform_abi::MENU_DISMISSED,
        on_selected: MenuSelection::new(|id| {
            dispatch(id);
        }),
    })
    .map(drop)
}

pub(crate) fn shell_actions() -> crate::shell::ApplicationActions {
    crate::shell::ApplicationActions {
        open_menu: open_host,
    }
}
pub(crate) fn cef_menu() -> jfn_cef::ApplicationMenu {
    jfn_cef::ApplicationMenu {
        items: items(false, always_on_top_supported(), crate::pip::is_supported()),
        on_selected: std::sync::Arc::new(dispatch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricted_menu_keeps_fullscreen_and_exit_but_omits_settings() {
        assert_eq!(
            items(false, true, true)
                .iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            [
                TOGGLE_FULLSCREEN,
                TOGGLE_PIP,
                TOGGLE_ALWAYS_ON_TOP,
                CLIENT_SETTINGS,
                EXIT
            ]
        );
        assert_eq!(
            items(false, false, false)
                .iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            [TOGGLE_FULLSCREEN, CLIENT_SETTINGS, EXIT]
        );
        assert_eq!(
            items(true, true, false)
                .iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            [TOGGLE_FULLSCREEN, TOGGLE_ALWAYS_ON_TOP, EXIT]
        );
        assert!(!dispatch(jfn_platform_abi::MENU_DISMISSED));
    }
}
