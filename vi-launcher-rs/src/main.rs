//! Vi Launcher — native launcher for Xbox Series X|S compatibility runners.
//! Rust/egui port of the .NET build: same runner recipes, same updater.
//! Builds for Windows (setup.exe) and for Linux (wine, where the ports need it).

#![windows_subsystem = "windows"]

mod app;
mod config;
mod gamefiles;
mod model;
mod net;
mod runners;
mod steam;
mod sys;
mod update;

#[cfg(windows)]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use eframe::egui;

/// Opt into per-monitor-v2 DPI awareness *before* the window exists.
///
/// Without it Windows hands the process virtualized coordinates: egui then lays the UI out in
/// points at 1.5 px per point while the framebuffer is only 1.0-scaled, so the right edge of the
/// top bar and the console panel end up painted outside the visible window.
#[cfg(windows)]
fn enable_dpi_awareness() {
    unsafe {
        use windows_sys::Win32::UI::HiDpi::{
            SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        };
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[cfg(not(windows))]
fn enable_dpi_awareness() {}

/// Default window size in logical points, clamped to what the primary display can show.
fn initial_size() -> [f32; 2] {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN,
        };
        let scale = (GetDpiForSystem().max(96) as f32) / 96.0;
        let width = GetSystemMetrics(SM_CXSCREEN) as f32 / scale;
        let height = GetSystemMetrics(SM_CYSCREEN) as f32 / scale;
        [
            (width - 48.0).clamp(1040.0, 1360.0),
            (height - 96.0).clamp(600.0, 880.0),
        ]
    }
    #[cfg(not(windows))]
    {
        [1360.0, 880.0]
    }
}

/// Windows 11 rounds the corners of its own windows, but not of a window that draws its own title
/// bar. Vi Launcher is borderless, so Windows leaves its corners square. Ask the desktop window
/// manager for the same round the system uses. Windows 10 and Linux do nothing here.
///
/// Returns whether the window was found and the setting was accepted, so the caller can stop
/// looking. The call is harmless when the system has no rounded corners.
#[cfg(windows)]
fn round_window_corners() -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

    // From dwmapi.h: DWMWA_WINDOW_CORNER_PREFERENCE is 33, DWMWCP_ROUND is 2.
    const CORNER_PREFERENCE: u32 = 33;
    const ROUND: u32 = 2;

    let title: Vec<u16> = "Vi Launcher\0".encode_utf16().collect();
    unsafe {
        let hwnd: HWND = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return false;
        }

        // Another program may own a window with the same title; only touch our own.
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != GetCurrentProcessId() {
            return false;
        }

        let preference = ROUND;
        let result = DwmSetWindowAttribute(
            hwnd,
            CORNER_PREFERENCE,
            &preference as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        result == 0
    }
}

#[cfg(not(windows))]
fn round_window_corners() -> bool {
    false
}

/// The visible window called "Vi Launcher", whichever process owns it.
#[cfg(windows)]
fn running_window() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, TRUE};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, IsWindowVisible,
    };

    struct Search {
        found: HWND,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> i32 {
        let search = unsafe { &mut *(lparam as *mut Search) };
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return TRUE;
        }
        let mut title = [0u16; 64];
        let len = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
        if len > 0 && String::from_utf16_lossy(&title[..len as usize]) == "Vi Launcher" {
            search.found = hwnd;
            return 0;
        }
        TRUE
    }

    let mut search = Search {
        found: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(callback), &mut search as *mut Search as LPARAM);
    }
    search.found
}

/// One launcher at a time. A second launch raises the window that is already running and stops
/// before it creates a second one, so the same config is never written by two processes at once.
#[cfg(windows)]
fn claim_single_instance() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    // Session-local, so two different Windows users can each run their own launcher.
    let mutex_name: Vec<u16> = "Local\\ViLauncher.SingleInstance\0".encode_utf16().collect();

    unsafe {
        // The handle is deliberately kept for the life of the process: it is the claim.
        let handle = CreateMutexW(std::ptr::null(), 1, mutex_name.as_ptr());
        if handle.is_null() || GetLastError() != ERROR_ALREADY_EXISTS {
            // First launch, or the mutex could not be made; either way carry on.
            return true;
        }

        let running = running_window();
        if !running.is_null() {
            ShowWindow(running, SW_RESTORE);
            SetForegroundWindow(running);
        }
        false
    }
}

#[cfg(not(windows))]
fn claim_single_instance() -> bool {
    true
}


fn main() -> eframe::Result<()> {
    std::panic::set_hook(Box::new(|info| {
        config::log(&format!("[!!] panic: {info}"));
    }));
    enable_dpi_awareness();

    // Steam starts the shortcut with --play. That process must stay alive, because Steam counts
    // the game by the process it started, so it always gets its own window.
    let auto_play = std::env::args().any(|arg| arg == steam::PLAY_OPTION);

    if !auto_play && !claim_single_instance() {
        // The launcher is already open; the running window has been brought forward.
        config::log("[..] Vi Launcher is already running; raised the open window.");
        return Ok(());
    }

    config::ensure_root();

    let size = initial_size();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Vi Launcher")
        .with_inner_size(size)
        .with_min_inner_size([1040.0, 600.0])
        .with_decorations(false)
        .with_resizable(true);

    if let Some(icon) = app::window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    // eframe makes the window just after this, so the corners are rounded in the background as
    // soon as the window can be found.
    #[cfg(windows)]
    std::thread::spawn(|| {
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if round_window_corners() {
                break;
            }
        }
    });

    eframe::run_native(
        "Vi Launcher",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, auto_play)))),
    )
}
