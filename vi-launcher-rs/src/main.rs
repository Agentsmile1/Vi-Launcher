//! Vi Launcher — native Windows launcher for Xbox Series X|S compatibility runners.
//! Rust/egui port of the .NET build: same data folder, same runner recipes, same MSI updater.

#![windows_subsystem = "windows"]

mod app;
mod config;
mod model;
mod net;
mod runners;
mod update;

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

fn main() -> eframe::Result<()> {
    std::panic::set_hook(Box::new(|info| {
        config::log(&format!("[!!] panic: {info}"));
    }));
    enable_dpi_awareness();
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

    eframe::run_native(
        "Vi Launcher",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
