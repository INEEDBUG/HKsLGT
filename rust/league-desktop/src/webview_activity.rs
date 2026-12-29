//! Match WebView2's activity to its host without suspending scripts or network connections.
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, WebviewWindow};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW as LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL as NORMAL,
};
use windows::core::{Interface, BOOL};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic, IsWindowVisible};

// Window events run on the UI thread. Never take the sampler's lock from there.
#[derive(Default)]
pub(super) struct WindowActivity {
    playing: AtomicBool,
    main_hidden: AtomicBool,
}

pub(crate) fn main_visible(app: &AppHandle) -> bool {
    !app.try_state::<WindowActivity>()
        .is_some_and(|s| s.main_hidden.load(Ordering::Relaxed))
}

pub(crate) fn set_in_game(app: &AppHandle, playing: bool) {
    if let Some(activity) = app.try_state::<WindowActivity>() {
        activity.playing.store(playing, Ordering::Relaxed);
        if let Some(main) = app.get_webview_window("main") {
            sync(&main, None);
        }
    }
}

fn low_memory(visible: bool, playing: bool, foreground: bool) -> bool {
    !visible || (playing && !foreground)
}

pub(super) fn sync(window: &WebviewWindow, shown: Option<bool>) {
    let host = window.clone();
    // Explicit show/hide can be queued before the HWND visibility flag changes.
    // Minimize, focus and game changes read the live state on the UI thread.
    let dispatched = window.with_webview(move |view| {
        let Ok(hwnd) = host.hwnd() else { return };
        // SAFETY: hwnd is the top-level window of this live WebView.
        let visible = unsafe {
            shown.unwrap_or_else(|| IsWindowVisible(hwnd.0) != 0) && IsIconic(hwnd.0) == 0
        };
        let mut playing = false;
        if host.label() == "main" {
            if let Some(state) = host.try_state::<WindowActivity>() {
                state.main_hidden.store(!visible, Ordering::Relaxed);
                playing = state.playing.load(Ordering::Relaxed);
            }
        }
        let foreground = unsafe { GetForegroundWindow() == hwnd.0 };
        let low = low_memory(visible, playing, foreground);
        if host.label() == "main" {
            if let Some(runtime) = host.try_state::<crate::client_runtime::ClientRuntime>() {
                runtime.set_background_game(playing && low);
            }
        }
        if let Err(error) = apply(&view.controller(), visible, low) {
            eprintln!("Could not synchronize WebView activity: {:?}", error.code());
        }
    });
    if dispatched.is_err() {
        eprintln!("WebView activity update unavailable during window teardown");
    }
}

fn apply(
    controller: &ICoreWebView2Controller,
    visible: bool,
    low: bool,
) -> windows::core::Result<()> {
    // SAFETY: invoked only inside with_webview on the COM owner thread.
    unsafe {
        let mut shown = BOOL::default();
        controller.IsVisible(&mut shown)?;
        if shown.as_bool() != visible {
            controller.SetIsVisible(visible)?;
        }
        // Older runtimes still support the visibility optimization.
        if let Ok(core) = controller.CoreWebView2()?.cast::<ICoreWebView2_19>() {
            let mut current = NORMAL;
            core.MemoryUsageTargetLevel(&mut current)?;
            let target = if low { LOW } else { NORMAL };
            if current != target {
                core.SetMemoryUsageTargetLevel(target)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn visible_foreground_and_idle_windows_keep_normal_memory() {
    assert!(!low_memory(true, true, true));
    assert!(!low_memory(true, false, false));
    assert!(low_memory(true, true, false));
    assert!(low_memory(false, true, false));
    assert!(low_memory(false, false, true));
}
