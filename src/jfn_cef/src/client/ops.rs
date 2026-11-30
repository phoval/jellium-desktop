//! Input and navigation operations on the browser the web overlay drives.

use cef::{
    ImplBrowser, ImplBrowserHost, KeyEvent, MouseButtonType, MouseEvent, PointerType, TouchEvent,
    TouchEventType, ZoomCommand, sys,
};
use jfn_input::TouchPhase;
use std::os::raw::c_int;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

use super::Inner;

impl Inner {
    pub(crate) fn can_go_back(&self) -> bool {
        self.browser_clone().is_some_and(|b| b.can_go_back() == 1)
    }

    pub(crate) fn can_go_forward(&self) -> bool {
        self.browser_clone()
            .is_some_and(|b| b.can_go_forward() == 1)
    }

    pub(crate) fn go_back(&self) {
        if let Some(b) = self.browser_clone() {
            b.go_back();
        }
    }

    pub(crate) fn go_forward(&self) {
        if let Some(b) = self.browser_clone() {
            b.go_forward();
        }
    }

    pub(crate) fn set_focus(&self, focus: bool) {
        if let Some(host) = self.host() {
            host.set_focus(if focus { 1 } else { 0 });
        }
    }

    #[allow(clippy::too_many_arguments)] // mirrors CEF's KeyEvent layout 1:1
    pub(crate) fn send_key_event(
        &self,
        type_: c_int,
        modifiers: u32,
        windows_key_code: c_int,
        native_key_code: c_int,
        is_system_key: bool,
        character: u16,
        unmodified_character: u16,
    ) {
        let Some(host) = self.host() else {
            return;
        };
        let raw_type: sys::cef_key_event_type_t = unsafe { std::mem::transmute(type_ as u32) };
        let ev = KeyEvent {
            type_: raw_type.into(),
            modifiers,
            windows_key_code,
            native_key_code,
            is_system_key: if is_system_key { 1 } else { 0 },
            character,
            unmodified_character,
            ..KeyEvent::default()
        };
        host.send_key_event(Some(&ev));
    }

    pub(crate) fn send_mouse_click(
        &self,
        x: c_int,
        y: c_int,
        modifiers: u32,
        button: c_int,
        mouse_up: bool,
        click_count: c_int,
    ) {
        let Some(host) = self.host() else {
            return;
        };
        let me = MouseEvent { x, y, modifiers };
        let raw_btn: sys::cef_mouse_button_type_t = unsafe { std::mem::transmute(button as u32) };
        host.send_mouse_click_event(
            Some(&me),
            MouseButtonType::from(raw_btn),
            if mouse_up { 1 } else { 0 },
            click_count,
        );
    }

    pub(crate) fn send_mouse_move(&self, x: c_int, y: c_int, modifiers: u32) {
        let Some(host) = self.host() else {
            return;
        };
        let me = MouseEvent { x, y, modifiers };
        host.send_mouse_move_event(Some(&me), 0);
    }

    pub(crate) fn send_mouse_leave(&self, x: c_int, y: c_int, modifiers: u32) {
        let Some(host) = self.host() else {
            return;
        };
        let me = MouseEvent { x, y, modifiers };
        host.send_mouse_move_event(Some(&me), 1);
    }

    pub(crate) fn send_capture_lost(&self) {
        if let Some(host) = self.host() {
            host.send_capture_lost_event();
        }
    }

    pub(crate) fn send_mouse_wheel(
        self: &Arc<Self>,
        x: c_int,
        y: c_int,
        modifiers: u32,
        dx: c_int,
        dy: c_int,
    ) {
        // Ctrl/Cmd + wheel → page zoom. Must post to TID_UI: BrowserHost::zoom
        // is UI-thread-only (unlike send_mouse_wheel_event, which CEF marshals).
        if zoom_from_wheel(self, modifiers, dy) {
            return;
        }
        let Some(host) = self.host() else {
            return;
        };
        let me = MouseEvent { x, y, modifiers };
        host.send_mouse_wheel_event(Some(&me), dx, dy);
    }

    /// Contact shape, rotation and pressure are not forwarded and stay zero.
    pub(crate) fn send_touch_event(
        &self,
        id: c_int,
        x: f32,
        y: f32,
        modifiers: u32,
        phase: TouchPhase,
    ) {
        let Some(host) = self.host() else {
            return;
        };
        let type_ = match phase {
            TouchPhase::Pressed => sys::cef_touch_event_type_t::CEF_TET_PRESSED,
            TouchPhase::Moved => sys::cef_touch_event_type_t::CEF_TET_MOVED,
            TouchPhase::Released => sys::cef_touch_event_type_t::CEF_TET_RELEASED,
            TouchPhase::Cancelled => sys::cef_touch_event_type_t::CEF_TET_CANCELLED,
        };
        let ev = TouchEvent {
            id,
            x,
            y,
            type_: TouchEventType::from(type_),
            modifiers,
            pointer_type: PointerType::from(sys::cef_pointer_type_t::CEF_POINTER_TYPE_TOUCH),
            ..TouchEvent::default()
        };
        host.send_touch_event(Some(&ev));
    }
}

/// One standard wheel detent (Win32 `WHEEL_DELTA` and Wayland `axis_value120`).
const WHEEL_DELTA: i32 = 120;

fn zoom_from_wheel(inner: &Arc<Inner>, modifiers: u32, dy: c_int) -> bool {
    use jfn_platform_abi::event_flags::{
        EVENTFLAG_ALT_DOWN, EVENTFLAG_CONTROL_DOWN, EVENTFLAG_PRECISION_SCROLLING_DELTA,
    };

    static PRECISE_ACCUM: AtomicI32 = AtomicI32::new(0);

    let action = jfn_platform_abi::try_lease()
        .map(|p| p.display().action_modifier_flag())
        .unwrap_or(EVENTFLAG_CONTROL_DOWN);
    if (modifiers & action) == 0 || (modifiers & EVENTFLAG_ALT_DOWN) != 0 {
        PRECISE_ACCUM.store(0, Ordering::Relaxed);
        return false;
    }
    if dy == 0 {
        return true;
    }

    let precise = (modifiers & EVENTFLAG_PRECISION_SCROLLING_DELTA) != 0;
    if precise {
        let mut accum = PRECISE_ACCUM.load(Ordering::Relaxed) + dy;
        while accum >= WHEEL_DELTA {
            let _ = super::tasks::post_zoom(Arc::clone(inner), ZoomCommand::IN);
            accum -= WHEEL_DELTA;
        }
        while accum <= -WHEEL_DELTA {
            let _ = super::tasks::post_zoom(Arc::clone(inner), ZoomCommand::OUT);
            accum += WHEEL_DELTA;
        }
        PRECISE_ACCUM.store(accum, Ordering::Relaxed);
    } else {
        PRECISE_ACCUM.store(0, Ordering::Relaxed);
        let _ = super::tasks::post_zoom(
            Arc::clone(inner),
            if dy > 0 {
                ZoomCommand::IN
            } else {
                ZoomCommand::OUT
            },
        );
    }
    true
}
