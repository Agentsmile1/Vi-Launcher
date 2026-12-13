//! Vi Launcher, native Rust shell. Neon pink/violet Vice City UI on top of the runner
//! and update services: project rail, hero build page, Portwatch board, settings, console.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Vec2,
};

use crate::config::{self, AppConfig};
use crate::gamefiles;
use crate::model::{self, RunnerProfile};
use crate::net::{self, PortBuild, PortsSnapshot};
use crate::runners::{self, GameHandle};
use crate::steam;
use crate::update::{self, LauncherRelease, UpdateProgress, Version};

// ------------------------------------------------------------------ palette

const BG: Color32 = Color32::from_rgb(0x0A, 0x06, 0x16);
const BG_TOP: Color32 = Color32::from_rgb(0x1C, 0x0D, 0x36);
const PANEL: Color32 = Color32::from_rgb(0x18, 0x10, 0x2E);
const PANEL_SEL: Color32 = Color32::from_rgb(0x30, 0x16, 0x4E);
const BORDER: Color32 = Color32::from_rgb(0x2C, 0x1D, 0x4A);
const BORDER_LIGHT: Color32 = Color32::from_rgb(0x3F, 0x29, 0x68);
const TEXT: Color32 = Color32::from_rgb(0xF6, 0xEF, 0xFF);
const MUTED: Color32 = Color32::from_rgb(0xAB, 0x99, 0xC9);
const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x2E, 0x9A);
const ACCENT2: Color32 = Color32::from_rgb(0x9D, 0x5C, 0xFF);
const CYAN: Color32 = Color32::from_rgb(0x2A, 0xE0, 0xF0);
const GOOD: Color32 = Color32::from_rgb(0x3D, 0xE8, 0xB0);
const BAD: Color32 = Color32::from_rgb(0xFF, 0x4D, 0x7A);
const DISCORD_INVITE: &str = "https://discord.gg/Qr6UhhfJp";

fn family_bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

fn family_display() -> FontFamily {
    FontFamily::Name("display".into())
}

// -------------------------------------------------------------------- theme

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_LIGHT);
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.menu_corner_radius = CornerRadius::same(12);
    visuals.extreme_bg_color = Color32::from_rgb(0x12, 0x0A, 0x22);
    visuals.faint_bg_color = Color32::from_rgb(0x16, 0x0E, 0x28);
    visuals.override_text_color = Some(TEXT);
    visuals.widgets.noninteractive.bg_fill = PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(10);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x1E, 0x13, 0x34);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x1E, 0x13, 0x34);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(10);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x2A, 0x1A, 0x48);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x2A, 0x1A, 0x48);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(10);
    visuals.widgets.active.bg_fill = Color32::from_rgb(0x36, 0x20, 0x5C);
    visuals.widgets.active.corner_radius = CornerRadius::same(10);
    visuals.selection.bg_fill = Color32::from_rgb(0x55, 0x14, 0x52);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    ctx.set_style(style);
}

fn install_fonts(ctx: &egui::Context) {
    /// Reads the first of these font files the system has: Segoe UI on Windows, DejaVu or
    /// Liberation on Linux. egui's own font stays as the fallback.
    fn read_font(files: &[&str]) -> Option<Vec<u8>> {
        crate::sys::read_font(files)
    }

    let mut fonts = egui::FontDefinitions::default();
    let proportional = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    if let Some(bytes) = read_font(&["segoeui.ttf", "DejaVuSans.ttf", "LiberationSans-Regular.ttf"]) {
        fonts
            .font_data
            .insert("segoe".to_string(), egui::FontData::from_owned(bytes).into());
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "segoe".to_string());
        }
    }

    let mut bold_list = Vec::new();
    if let Some(bytes) = read_font(&["segoeuib.ttf", "DejaVuSans-Bold.ttf", "LiberationSans-Bold.ttf"]) {
        fonts
            .font_data
            .insert("segoeuib".to_string(), egui::FontData::from_owned(bytes).into());
        bold_list.push("segoeuib".to_string());
    } else if let Some(bytes) = read_font(&["seguisb.ttf", "DejaVuSans-Bold.ttf"]) {
        fonts
            .font_data
            .insert("seguisb".to_string(), egui::FontData::from_owned(bytes).into());
        bold_list.push("seguisb".to_string());
    }
    bold_list.extend(proportional.iter().cloned());
    fonts.families.insert(family_bold(), bold_list);

    let mut display_list = Vec::new();
    if let Some(bytes) = read_font(&["bahnschrift.ttf", "DejaVuSans-Bold.ttf", "LiberationSans-Bold.ttf"]) {
        fonts
            .font_data
            .insert("bahnschrift".to_string(), egui::FontData::from_owned(bytes).into());
        display_list.push("bahnschrift".to_string());
    }
    display_list.extend(proportional.iter().cloned());
    fonts.families.insert(family_display(), display_list);

    ctx.set_fonts(fonts);
}

/// How an update is put in place, in the words of this system.
fn update_install_words() -> &'static str {
    #[cfg(windows)]
    {
        "Windows asks for administrator rights once. Vi Launcher reopens when the upgrade finishes."
    }
    #[cfg(not(windows))]
    {
        "The new build is unpacked beside the old one and started again. Your settings, runners and \
         builds stay where they are."
    }
}

// ------------------------------------------------------------------ painting

fn lighten(color: Color32, amount: f32) -> Color32 {
    if color.a() == 0 {
        return color;
    }
    blend(color, Color32::WHITE, amount)
}

fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Smooth horizontal gradient: one quad, colours interpolated by the GPU, so there are
/// no visible steps across wide areas such as the hero overlay.
fn grad_h(painter: &egui::Painter, rect: Rect, from: Color32, to: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), from);
    mesh.colored_vertex(rect.left_bottom(), from);
    mesh.colored_vertex(rect.right_bottom(), to);
    mesh.colored_vertex(rect.right_top(), to);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

fn grad_v(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// Horizontal gradient that follows a rounded rectangle, so buttons and pills keep
/// their corners while running pink into violet.
fn grad_round_h(painter: &egui::Painter, rect: Rect, from: Color32, to: Color32, radius: u8) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }

    let r = radius as f32;
    let steps = 160;
    let step = rect.width() / steps as f32;
    let half = rect.width() * 0.5;

    for i in 0..steps {
        let t = (i as f32 + 0.5) / steps as f32;
        let x = rect.left() + step * i as f32;
        let from_center = (x + step * 0.5 - rect.center().x).abs();
        let inset = if r <= 0.0 || half <= r {
            0.0
        } else {
            let edge = from_center - (half - r);
            if edge <= 0.0 {
                0.0
            } else {
                r - (r * r - edge * edge).max(0.0).sqrt()
            }
        };

        let strip = Rect::from_min_max(
            Pos2::new(x, rect.top() + inset),
            Pos2::new(x + step + 0.6, rect.bottom() - inset),
        );
        painter.rect_filled(strip, CornerRadius::ZERO, blend(from, to, t));
    }
}

/// The sunset backdrop: violet at the top, deep indigo at the bottom, with a pink bloom
/// rising from the bottom edge and a violet haze in the top corner.
fn paint_backdrop(painter: &egui::Painter, rect: Rect) {
    grad_v(painter, rect, BG_TOP, BG);

    let bottom = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + rect.height() * 0.50),
        rect.max,
    );
    grad_v(
        painter,
        bottom,
        Color32::from_rgba_unmultiplied(255, 46, 154, 0),
        Color32::from_rgba_unmultiplied(255, 46, 154, 34),
    );

    let top = Rect::from_min_max(
        rect.left_top(),
        Pos2::new(rect.right(), rect.top() + rect.height() * 0.38),
    );
    grad_v(
        painter,
        top,
        Color32::from_rgba_unmultiplied(157, 92, 255, 30),
        Color32::from_rgba_unmultiplied(157, 92, 255, 0),
    );
}

fn image_cover(painter: &egui::Painter, rect: Rect, texture: &egui::TextureHandle) {
    let size = texture.size_vec2();
    if size.x <= 0.0 || size.y <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let scale = (rect.width() / size.x).max(rect.height() / size.y);
    let drawn = size * scale;
    let uv_w = (rect.width() / drawn.x).min(1.0);
    let uv_h = (rect.height() / drawn.y).min(1.0);
    let u0 = (1.0 - uv_w) * 0.5;
    let v0 = (1.0 - uv_h) * 0.5;
    painter.image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(u0 + uv_w, v0 + uv_h)),
        Color32::WHITE,
    );
}

fn draw_text(
    painter: &egui::Painter,
    pos: Pos2,
    text: &str,
    size: f32,
    color: Color32,
    family: FontFamily,
) {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::new(size, family), color);
    painter.galley(pos, galley, color);
}

fn draw_text_clipped(
    painter: &egui::Painter,
    pos: Pos2,
    max_width: f32,
    text: &str,
    size: f32,
    color: Color32,
    family: FontFamily,
) {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::new(size, family), color);
    let clip = Rect::from_min_size(pos, Vec2::new(max_width.max(0.0), galley.size().y.max(1.0)));
    painter.with_clip_rect(clip).galley(pos, galley, color);
}

fn draw_centered(
    painter: &egui::Painter,
    rect: Rect,
    text: &str,
    size: f32,
    color: Color32,
    family: FontFamily,
) {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::new(size, family), color);
    painter.galley(rect.center() - galley.size() * 0.5, galley, color);
}

// ------------------------------------------------------------------- widgets

#[derive(Clone, Copy)]
enum Btn {
    Accent,
    Ghost,
    Danger,
    Link,
}

fn button(ui: &mut egui::Ui, label: &str, kind: Btn, enabled: bool, min_width: f32) -> bool {
    let (text_color, pad, radius) = match kind {
        Btn::Accent => (Color32::WHITE, Vec2::new(20.0, 10.0), 12),
        Btn::Ghost => (TEXT, Vec2::new(14.0, 7.0), 10),
        Btn::Danger => (BAD, Vec2::new(14.0, 7.0), 10),
        Btn::Link => (CYAN, Vec2::new(2.0, 3.0), 0),
    };

    let text_color = if enabled {
        text_color
    } else {
        Color32::from_rgb(0x6E, 0x5F, 0x8C)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::new(12.0, family_bold()), text_color);
    let size = Vec2::new(
        (galley.size().x + pad.x * 2.0).max(min_width),
        galley.size().y + pad.y * 2.0,
    );

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && response.hovered();

    let painter = ui.painter();
    match kind {
        Btn::Accent => {
            let (from, to) = if hovered {
                (lighten(ACCENT, 0.14), lighten(ACCENT2, 0.12))
            } else {
                (ACCENT, ACCENT2)
            };
            grad_round_h(painter, rect, from, to, radius);
            if hovered {
                painter.rect_stroke(
                    rect.expand(1.5),
                    CornerRadius::same(radius + 2),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 110, 200, 110)),
                    StrokeKind::Outside,
                );
            }
        }
        Btn::Ghost => {
            let fill = if hovered { Color32::from_rgb(0x2C, 0x1B, 0x4C) } else { Color32::TRANSPARENT };
            if fill.a() > 0 {
                painter.rect_filled(rect, CornerRadius::same(radius), fill);
            }
            painter.rect_stroke(
                rect,
                CornerRadius::same(radius),
                Stroke::new(1.0_f32, if hovered { BORDER_LIGHT } else { BORDER }),
                StrokeKind::Inside,
            );
        }
        Btn::Danger => {
            let fill = if hovered {
                Color32::from_rgb(0x3A, 0x10, 0x2E)
            } else {
                Color32::TRANSPARENT
            };
            if fill.a() > 0 {
                painter.rect_filled(rect, CornerRadius::same(radius), fill);
            }
            painter.rect_stroke(
                rect,
                CornerRadius::same(radius),
                Stroke::new(1.0_f32, Color32::from_rgb(0x60, 0x21, 0x44)),
                StrokeKind::Inside,
            );
        }
        Btn::Link => {}
    }
    painter.galley(rect.center() - galley.size() * 0.5, galley, text_color);

    enabled && response.clicked()
}

fn pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::new(11.0, family_bold()), fg);
    let size = galley.size() + Vec2::new(22.0, 10.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(200), bg);
    ui.painter().galley(rect.center() - galley.size() * 0.5, galley, fg);
}

fn text_display(ui: &mut egui::Ui, value: &str, size: f32, color: Color32) {
    ui.label(RichText::new(value)
            .size(size)
            .color(color)
            .font(FontId::new(size, family_display())),
    );
}

fn wrapped(ui: &mut egui::Ui, value: &str, size: f32, color: Color32) {
    ui.add(egui::Label::new(RichText::new(value).size(size).color(color)).wrap());
}

fn section(ui: &mut egui::Ui, value: &str) {
    ui.label(RichText::new(value.to_uppercase())
            .size(9.5)
            .color(MUTED)
            .font(FontId::new(9.5, family_display())),
    );
}

fn card_frame() -> Frame {
    Frame {
        fill: PANEL,
        stroke: Stroke::new(1.0_f32, BORDER),
        corner_radius: CornerRadius::same(18),
        inner_margin: Margin::same(18),
        shadow: egui::epaint::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(0, 0, 0, 70),
        },
        ..Default::default()
    }
}

fn paint_nav(ui: &mut egui::Ui, rect: Rect, label: &str, active: bool, badge: usize) -> bool {
    let response = ui.interact(rect, ui.id().with(("nav", label)), Sense::click());
    let body = rect.shrink2(Vec2::new(2.0, 6.0));

    if active {
        grad_round_h(
            ui.painter(),
            body,
            blend(PANEL_SEL, ACCENT, 0.14),
            PANEL_SEL,
            12,
        );
        ui.painter().rect_stroke(
            body,
            CornerRadius::same(12),
            Stroke::new(1.0_f32, blend(ACCENT, BORDER_LIGHT, 0.55)),
            StrokeKind::Inside,
        );
    } else if response.hovered() {
        ui.painter().rect_filled(
            body,
            CornerRadius::same(12),
            Color32::from_rgb(0x23, 0x16, 0x3C),
        );
    }

    let color = if active { Color32::WHITE } else { MUTED };
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::new(11.0, family_display()),
        color,
    );
    let pos = Pos2::new(rect.left() + 12.0, rect.center().y - galley.size().y * 0.5 - 2.0);
    ui.painter().galley(pos, galley.clone(), color);

    if active {
        let bar = Rect::from_min_size(
            Pos2::new(pos.x, pos.y + galley.size().y + 6.0),
            Vec2::new(galley.size().x, 2.0),
        );
        grad_round_h(ui.painter(), bar, ACCENT, ACCENT2, 2);
    }

    if badge > 0 {
        let badge_rect = Rect::from_center_size(
            Pos2::new(pos.x + galley.size().x + 14.0, rect.center().y - 3.0),
            Vec2::new(20.0, 15.0),
        );
        grad_round_h(ui.painter(), badge_rect, ACCENT, ACCENT2, 8);
        draw_centered(
            ui.painter(),
            badge_rect,
            &badge.to_string(),
            9.5,
            Color32::WHITE,
            family_bold(),
        );
    }

    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn paint_icon(ui: &mut egui::Ui, rect: Rect, glyph: &str, danger: bool) -> bool {
    let response = ui.interact(rect, ui.id().with(("icon", glyph)), Sense::click());
    if response.hovered() {
        let fill = if danger {
            Color32::from_rgb(0x8C, 0x20, 0x30)
        } else {
            Color32::from_rgb(0x2A, 0x1A, 0x44)
        };
        ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    }
    let color = if response.hovered() { Color32::WHITE } else { MUTED };
    draw_centered(
        ui.painter(),
        rect,
        glyph,
        if danger { 15.0 } else { 11.0 },
        color,
        family_display(),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn avatar_color(id: &str) -> Color32 {
    const COLORS: [Color32; 5] = [
        Color32::from_rgb(0xFF, 0x4F, 0xB4),
        Color32::from_rgb(0xA9, 0x6B, 0xFF),
        Color32::from_rgb(0x2A, 0xE0, 0xF0),
        Color32::from_rgb(0xFF, 0x9A, 0x4D),
        Color32::from_rgb(0x5C, 0xF2, 0xD0),
    ];
    let mut hash: u32 = 2166136261;
    for byte in id.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16777619);
    }
    COLORS[(hash as usize) % COLORS.len()]
}

fn line_color(line: &str) -> Color32 {
    if line.starts_with("[!!]") {
        BAD
    } else if line.starts_with("[ok]") {
        GOOD
    } else if line.starts_with("[..]") {
        MUTED
    } else if line.starts_with('>') {
        ACCENT2
    } else if line.starts_with("===") {
        ACCENT
    } else {
        Color32::from_rgb(0xD6, 0xCB, 0xEA)
    }
}

fn texture_from_bytes(
    ctx: &egui::Context,
    name: &str,
    bytes: &[u8],
) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory(bytes).ok()?;
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let pixels = rgba.into_raw();
    Some(ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(size, &pixels),
        egui::TextureOptions::LINEAR,
    ))
}

/// Same as [`texture_from_bytes`], but shrinks large source images first. The UI draws avatars at 40 px
/// and the icon fallback at 52 px, so keeping a 460 px avatar in GPU memory only costs RAM.
fn texture_scaled(
    ctx: &egui::Context,
    name: &str,
    bytes: &[u8],
    max_edge: u32,
) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory(bytes).ok()?;
    let image = if image.width() > max_edge || image.height() > max_edge {
        image.thumbnail(max_edge, max_edge)
    } else {
        image
    };
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let pixels = rgba.into_raw();
    Some(ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(size, &pixels),
        egui::TextureOptions::LINEAR,
    ))
}

pub fn window_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(include_bytes!("../assets/app.png")).ok()?;
    // Hand Windows the full-size art: it picks and scales the size it needs for the titlebar,
    // taskbar, Alt-Tab and thumbnails itself. Downscaling to a 64 px thumbnail here made the
    // taskbar button a soft, washed-out copy of the icon instead of the real artwork.
    let rgba = image.into_rgba8();
    Some(egui::IconData {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

// --------------------------------------------------------------------- state

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Builds,
    Runner,
    Ports,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Checking,
    Available,
    Downloading,
    Verifying,
    Closing,
    Failed,
    Succeeded,
}

#[derive(Clone)]
enum ConfirmAction {
    UpdateLauncher,
    DeleteRunner(String),
}

#[derive(Clone)]
struct Confirm {
    title: String,
    body: String,
    ok: String,
    action: ConfirmAction,
}

enum Msg {
    Log(String),
    Ports(Result<PortsSnapshot, String>),
    Avatar(String, Vec<u8>),
    GameListSaved(Result<usize, String>),
    GameFilesChecked(Result<gamefiles::Check, String>),
    Install {
        id: String,
        name: String,
        ok: bool,
        version: Option<String>,
        cancelled: bool,
    },
    Check {
        name: String,
        message: String,
    },
    UpdateChecked(Result<Option<LauncherRelease>, String>),
    UpdateVerifying,
    UpdateReady(PathBuf, String, String),
    UpdateProgress(UpdateProgress),
    UpdateError(String),
}

struct Job {
    cancel: Arc<AtomicBool>,
}

/// Set until the first frame has had a chance to un-minimise the window.
static STARTUP_RESTORE_PENDING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

/// Windows can hand the process a minimised or hidden show state: Inno Setup's post-install run,
/// the updater relaunching the app, or any parent shell. `ViewportCommand` does not lift that, so
/// ask the window itself to restore once the window exists.
#[cfg(windows)]
fn show_startup_window() {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, TRUE};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, GetWindowTextW, IsWindowVisible, SetForegroundWindow,
        ShowWindow, SW_RESTORE,
    };

    struct Search {
        pid: u32,
        found: HWND,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> i32 {
        let search = unsafe { &mut *(lparam as *mut Search) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == search.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            let mut title = [0u16; 64];
            let len = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
            let name = String::from_utf16_lossy(&title[..len.max(0) as usize]);
            if name == "Vi Launcher" {
                search.found = hwnd;
                return 0;
            }
        }
        TRUE
    }

    let mut search = Search {
        pid: unsafe { GetCurrentProcessId() },
        found: std::ptr::null_mut(),
    };

    unsafe {
        EnumWindows(Some(callback), &mut search as *mut Search as LPARAM);
        if !search.found.is_null() {
            ShowWindow(search.found, SW_RESTORE);
            SetForegroundWindow(search.found);
        }
    }
}

#[cfg(not(windows))]
fn show_startup_window() {}

pub struct App {
    config: AppConfig,
    base_runners: Vec<RunnerProfile>,
    runners: Vec<RunnerProfile>,
    selected: Option<String>,
    page: Page,
    search: String,
    ports: Option<PortsSnapshot>,
    ports_loading: bool,
    ports_error: Option<String>,
    new_ports: Vec<String>,
    new_badge: usize,
    seen: HashSet<String>,
    last_ports_check: Instant,
    log_lines: Vec<String>,
    job: Option<Job>,
    game: Option<GameHandle>,
    pending_launch: Option<(String, Option<String>)>,
    hero_tex: Option<egui::TextureHandle>,
    promo_tex: Option<egui::TextureHandle>,
    app_tex: Option<egui::TextureHandle>,
    discord_tex: Option<egui::TextureHandle>,
    avatars: HashMap<String, egui::TextureHandle>,
    avatar_loading: HashSet<String>,
    avatar_failed: HashSet<String>,
    update_release: Option<LauncherRelease>,
    update_stage: Stage,
    update_note: String,
    update_progress: Option<UpdateProgress>,
    update_latest: Option<Version>,
    update_busy: bool,
    update_postponed: bool,
    last_update_check: Instant,
    just_updated: bool,
    update_manual: bool,
    confirm: Option<Confirm>,
    game_list_count: Option<usize>,
    game_check: Option<gamefiles::Check>,
    game_files_busy: bool,
    /// The result of the last Steam shortcut, and whether it worked.
    steam_status: Option<(bool, String)>,
    /// Steam started this window with `--play`: start the picked game at once.
    auto_play: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, auto_play: bool) -> Self {
        let ctx = cc.egui_ctx.clone();
        if let Some(gl) = cc.gl.as_ref() {
            // One line in the log makes "why is this PC slow / heavy" answerable from a bug report.
            use eframe::glow::{self, HasContext};
            unsafe {
                config::log(&format!(
                    "[..] Renderer: {} ({})",
                    gl.get_parameter_string(glow::RENDERER),
                    gl.get_parameter_string(glow::VERSION)
                ));
            }
        }
        apply_theme(&ctx);
        install_fonts(&ctx);

        let (tx, rx) = channel();
        let config = AppConfig::load();
        let seen = config.seen_ports.iter().cloned().collect();

        let mut app = App {
            config,
            base_runners: Vec::new(),
            runners: Vec::new(),
            selected: None,
            page: Page::Builds,
            search: String::new(),
            ports: None,
            ports_loading: false,
            ports_error: None,
            new_ports: Vec::new(),
            new_badge: 0,
            seen,
            last_ports_check: Instant::now(),
            log_lines: Vec::new(),
            job: None,
            game: None,
            pending_launch: None,
            hero_tex: texture_from_bytes(&ctx, "hero", include_bytes!("../assets/hero.jpg")),
            // Portwatch's banner art is decoded the first time that page is opened.
            promo_tex: None,
            app_tex: texture_scaled(&ctx, "app", include_bytes!("../assets/app.png"), 256),
            discord_tex: texture_scaled(
                &ctx,
                "discord",
                include_bytes!("../assets/discord.png"),
                128,
            ),
            avatars: HashMap::new(),
            avatar_loading: HashSet::new(),
            avatar_failed: HashSet::new(),
            update_release: None,
            update_stage: Stage::Idle,
            update_note: String::new(),
            update_progress: None,
            update_latest: None,
            update_busy: false,
            update_postponed: false,
            last_update_check: Instant::now(),
            just_updated: false,
            update_manual: false,
            confirm: None,
            game_list_count: None,
            game_check: None,
            game_files_busy: false,
            steam_status: None,
            auto_play,
            tx,
            rx,
        };

        app.load_runners();
        app.game_list_count = gamefiles::load().map(|files| files.len());
        app.log_line(format!("Vi Launcher {}", config::VERSION));
        app.update_note = format!("You are running Vi Launcher {}.", config::VERSION);
        app.report_finished_update();
        app.start_ports(&ctx);
        app.last_ports_check = Instant::now();

        if app.config.auto_check_launcher {
            app.check_launcher(&ctx, false);
        }

        app
    }

    // ------------------------------------------------------------- data

    fn load_runners(&mut self) {
        runners::invalidate_exe_cache();
        let data = config::data_file();

        let text = std::fs::read_to_string(&data).ok().or_else(|| {
            let embedded = include_str!("../assets/runners.json").to_string();
            if let Some(parent) = data.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&data, &embedded);
            Some(embedded)
        });

        let parsed = text.and_then(|text| serde_json::from_str::<Vec<RunnerProfile>>(&text).ok());
        let list = match parsed {
            Some(list) => list,
            None => {
                self.log_line(
                    "[!!] Data\\runners.json could not be read; using the built-in list.".to_string(),
                );
                serde_json::from_str::<Vec<RunnerProfile>>(include_str!("../assets/runners.json"))
                    .unwrap_or_default()
            }
        };

        self.base_runners = list
            .into_iter()
            .filter(|runner| !runner.id.trim().is_empty())
            .map(RunnerProfile::normalized)
            .collect();

        if self.config.game_folder.trim().is_empty() && !self.config.game_exe.trim().is_empty() {
            if let Some(parent) = Path::new(&self.config.game_exe).parent() {
                self.config.game_folder = parent.to_string_lossy().to_string();
            }
        }

        self.rebuild_runners();
    }

    fn rebuild_runners(&mut self) {
        // Portwatch renames ports now and then; move the installed copy to the port's new folder
        // before the list is rebuilt, so it does not look uninstalled after a rename.
        let builds = self
            .ports
            .as_ref()
            .map(|ports| ports.builds.clone())
            .unwrap_or_default();
        let (renamed, notes) = runners::adopt_renamed_ports(&mut self.config, &builds);
        for note in notes {
            self.log_line(note);
        }
        if renamed {
            self.config.save();
        }

        let mut merged = self.base_runners.clone();
        let mut known: HashSet<String> = merged
            .iter()
            .map(|runner| model::repo_key(&runner.git_url))
            .filter(|key| !key.is_empty())
            .collect();
        let mut added = 0;

        if let Some(ports) = &self.ports {
            for build in &ports.builds {
                if build.repo.trim().is_empty() {
                    continue;
                }
                let key = model::repo_key(&format!(
                    "https://github.com/{}",
                    build.repo.trim().trim_matches('/')
                ));
                if !known.insert(key) {
                    continue;
                }
                // Two ports can slugify to the same folder name; the best-ranked one keeps it.
                let runner = model::tracker_runner(build);
                if merged.iter().any(|other| other.id == runner.id) {
                    continue;
                }
                merged.push(runner);
                added += 1;
            }
        }

        self.runners = merged;

        let exists = |id: &str, list: &[RunnerProfile]| list.iter().any(|runner| runner.id == id);
        let mut selected = self.config.selected_runner_id.clone();
        let mut persist = false;

        if selected.is_empty() || !exists(&selected, &self.runners) {
            selected = self
                .runners
                .iter()
                .find(|runner| model::is_cnf_runner(Some(runner)))
                .or_else(|| self.runners.first())
                .map(|runner| runner.id.clone())
                .unwrap_or_default();
            persist = self
                .runners
                .iter()
                .find(|runner| runner.id == selected)
                .is_some_and(|runner| model::is_cnf_runner(Some(runner)));
        }

        self.selected = if selected.is_empty() {
            None
        } else {
            Some(selected.clone())
        };

        if persist {
            self.config.selected_runner_id = selected;
            self.config.save();
        }

        if added > 0 {
            self.log_line(format!(
                "[..] Runners: {} set up + {added} Portwatch ports.",
                self.base_runners.len()
            ));
        }
    }

    fn selected_runner(&self) -> Option<RunnerProfile> {
        let id = self.selected.as_ref()?;
        self.runners.iter().find(|runner| &runner.id == id).cloned()
    }

    fn select(&mut self, id: &str) {
        if !self.runners.iter().any(|runner| runner.id == id) {
            return;
        }
        self.selected = Some(id.to_string());
        self.config.selected_runner_id = id.to_string();
        self.config.save();
    }

    fn status_text(&self, runner: &RunnerProfile) -> String {
        if !runners::is_installed(runner) {
            return "not installed".to_string();
        }
        match self.config.installed_versions.get(&runner.id) {
            Some(version) if !version.trim().is_empty() => format!("built · {version}"),
            _ => "built".to_string(),
        }
    }

    fn runner_matches(&self, runner: &RunnerProfile, query: &str) -> bool {
        let query = query.to_ascii_lowercase();
        runner.name.to_ascii_lowercase().contains(&query)
            || runner.git_url.to_ascii_lowercase().contains(&query)
    }

    fn avatar_key(owner: &str) -> String {
        format!("avatar:{}", owner.to_ascii_lowercase())
    }

    fn ensure_avatars(&mut self, ctx: &egui::Context) {
        if self.avatar_loading.len() >= 4 {
            return;
        }

        let owners: Vec<String> = self
            .runners
            .iter()
            .filter_map(|runner| net::owner_from_repo(&runner.git_url))
            .collect();

        for owner in owners {
            if self.avatar_loading.len() >= 4 {
                break;
            }
            let key = Self::avatar_key(&owner);
            if self.avatars.contains_key(&key)
                || self.avatar_failed.contains(&key)
                || self.avatar_loading.contains(&key)
            {
                continue;
            }

            self.avatar_loading.insert(key);
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let bytes = net::load_avatar(&owner).unwrap_or_default();
                let _ = tx.send(Msg::Avatar(owner, bytes));
                ctx.request_repaint();
            });
        }
    }

    fn log_line(&mut self, line: String) {
        config::log(&line);
        self.log_lines.push(line);
        if self.log_lines.len() > 1500 {
            let excess = self.log_lines.len() - 1500;
            self.log_lines.drain(0..excess);
        }
    }

    fn log_sink(&self) -> Arc<dyn Fn(String) + Send + Sync> {
        let tx = Mutex::new(self.tx.clone());
        Arc::new(move |line: String| {
            if let Ok(guard) = tx.lock() {
                let _ = guard.send(Msg::Log(line));
            }
        })
    }

    // --------------------------------------------------------- background

    fn start_ports(&mut self, ctx: &egui::Context) {
        if self.ports_loading {
            return;
        }
        self.ports_loading = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = net::fetch_ports();
            let _ = tx.send(Msg::Ports(result));
            ctx.request_repaint();
        });
    }

     fn start_install(&mut self, ctx: &egui::Context, id: &str) {
        if self.job.is_some() {
            self.log_line("[..] Another install or update is still running.".to_string());
            return;
        }
        let runner = match self.runners.iter().find(|runner| runner.id == id).cloned() {
            Some(runner) => runner,
            None => return,
        };

        let cancel = Arc::new(AtomicBool::new(false));
        self.job = Some(Job {
            cancel: cancel.clone(),
        });

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let log_tx = Mutex::new(tx.clone());
            let log = move |line: String| {
                if let Ok(guard) = log_tx.lock() {
                    let _ = guard.send(Msg::Log(line));
                }
            };

            let (ok, version) = runners::install_or_update(&runner, &log, &cancel);
            let cancelled = cancel.load(Ordering::SeqCst);
            let _ = tx.send(Msg::Install {
                id: runner.id.clone(),
                name: runner.name.clone(),
                ok,
                version,
                cancelled,
            });
            ctx.request_repaint();
        });
    }

    fn check_runner(&mut self, ctx: &egui::Context, id: &str) {
        let runner = match self.runners.iter().find(|runner| runner.id == id).cloned() {
            Some(runner) => runner,
            None => return,
        };

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (message, _) = runners::check_for_update(&runner);
            let _ = tx.send(Msg::Check {
                name: runner.name.clone(),
                message,
            });
            ctx.request_repaint();
        });
    }

    fn check_launcher(&mut self, ctx: &egui::Context, manual: bool) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        self.update_stage = Stage::Checking;
        self.update_manual = manual;
        self.last_update_check = Instant::now();
        if manual {
            self.update_postponed = false;
            self.update_note = format!(
                "Checking for updates... Installed version: {}.",
                update::installed_version_text()
            );
            self.log_line(format!("[..] {}", self.update_note));
        }

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = update::get_latest_launcher();
            let _ = tx.send(Msg::UpdateChecked(result));
            ctx.request_repaint();
        });
    }

    fn start_update(&mut self, ctx: &egui::Context) {
        let release = match self.update_release.clone() {
            Some(release) => release,
            None => return,
        };

        if self.game.is_some() {
            self.update_stage = Stage::Failed;
            self.update_note = "Close the game and let any runner install finish before updating the launcher.".to_string();
            return;
        }
        if self.job.is_some() {
            self.update_stage = Stage::Failed;
            self.update_note = "Let the running runner install finish before updating the launcher.".to_string();
            return;
        }
        if update::is_windows_installer_busy() {
            self.update_stage = Stage::Failed;
            self.update_note =
                "A Vi Launcher setup is already running. Let it finish, then try again."
                    .to_string();
            return;
        }

        self.update_busy = true;
        self.update_stage = Stage::Downloading;
        self.update_progress = Some(UpdateProgress::default());
        self.update_note = format!(
            "Downloading update... Vi Launcher {}.",
            update::version_text(release.version)
        );
        self.log_line(format!(
            "[..] Downloading update... {} from release {}.",
            release.asset_name, release.tag
        ));

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let progress_tx = tx.clone();
            let progress_ctx = ctx.clone();
            let mut progress = move |value: UpdateProgress| {
                let _ = progress_tx.send(Msg::UpdateProgress(value));
                progress_ctx.request_repaint();
            };
            let cancel = AtomicBool::new(false);

            match update::download_installer(&release, &mut progress, &cancel) {
                Ok(path) => {
                    let _ = tx.send(Msg::Log(format!("[ok] Downloaded {}.", release.asset_name)));
                    let _ = tx.send(Msg::UpdateVerifying);
                    ctx.request_repaint();

                    match update::verify_installer(&path, &release) {
                        Ok(verified) => {
                            let _ = tx.send(Msg::UpdateReady(
                                path,
                                verified.sha256,
                                verified.expected_from,
                            ));
                        }
                        Err(err) => {
                            let _ = tx.send(Msg::UpdateError(err));
                        }
                    }
                }
                Err(err) => {
                    let _ = tx.send(Msg::UpdateError(err));
                }
            }
            ctx.request_repaint();
        });
    }

    fn report_finished_update(&mut self) {
        // The setup relaunches the launcher with the version it just installed.
        let Some(version) = std::env::args().find_map(|arg| {
            arg.strip_prefix("/updated=")
                .filter(|value| !value.is_empty())
                .map(|value| value.to_string())
        }) else {
            return;
        };

        self.just_updated = true;
        self.update_stage = Stage::Succeeded;
        self.update_note = format!("Successfully updated! Vi Launcher {version} is installed.");
        self.log_line(format!("[ok] {}", self.update_note));
    }

    // ------------------------------------------------------------- actions

    fn play(&mut self, ctx: &egui::Context, console: Option<&str>) {
        let Some(runner) = self.selected_runner() else {
            return;
        };
        if self.game.is_some() {
            self.log_line("[..] The game is already running.".to_string());
            return;
        }

        if !runners::is_installed(&runner) {
            self.log_line(format!(
                "[..] {} is not installed yet — installing it now.",
                runner.name
            ));
            self.pending_launch = Some((runner.id.clone(), console.map(|value| value.to_string())));
            self.start_install(ctx, &runner.id);
            return;
        }

        if self.config.game_exe.trim().is_empty() || !Path::new(&self.config.game_exe).is_file() {
            self.log_line("[..] Choose the game executable to launch with.".to_string());
            self.choose_exe();
            if self.config.game_exe.trim().is_empty()
                || !Path::new(&self.config.game_exe).is_file()
            {
                self.log_line("[!!] No game executable chosen.".to_string());
                return;
            }
        }

        match runners::spawn_game(&runner, &self.config, console, self.log_sink()) {
            Ok(handle) => {
                self.log_line(format!("[ok] {} started.", runner.name));
                self.game = Some(handle);
                self.sync_steam_name();
            }
            Err(err) => self.log_line(format!("[!!] {err}")),
        }
    }

    fn stop_game(&mut self) {
        if let Some(mut game) = self.game.take() {
            runners::stop_game(&mut game);
            self.log_line("[..] Game stopped.".to_string());
        }
    }

    fn delete_runner(&mut self, id: &str) {
        let runner = match self.runners.iter().find(|runner| runner.id == id).cloned() {
            Some(runner) => runner,
            None => return,
        };

        if self.job.is_some() {
            self.log_line("[..] Let the running install finish first.".to_string());
            return;
        }
        if self.game.is_some() {
            self.log_line("[..] Stop the game before deleting its runner.".to_string());
            return;
        }

        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            runners::delete_source(&runner)
        })) {
            Ok(()) => {
                self.config.installed_versions.remove(&runner.id);
                self.config.save();
                self.log_line(format!("[ok] Deleted {}.", runner.name));
            }
            Err(_) => self.log_line(format!("[!!] Could not delete {}.", runner.name)),
        }
    }

    fn choose_exe(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Select the game executable")
            .add_filter("Executables", &["exe"])
            .pick_file()
        {
            self.config.game_exe = path.to_string_lossy().to_string();

            let folder = self
                .config
                .game_folder
                .trim()
                .trim_end_matches(['\\', '/'])
                .to_string();
            let inside = !folder.is_empty()
                && path
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with(&format!("{}\\", folder.to_ascii_lowercase()));
            if !inside {
                if let Some(parent) = path.parent() {
                    self.config.game_folder = parent.to_string_lossy().to_string();
                }
            }

            self.config.save();
            self.log_line(format!("[..] Game executable: {}", self.config.game_exe));
        }
    }

    fn choose_folder(&mut self) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("Select the game folder")
            .pick_folder()
        {
            self.config.game_folder = folder.to_string_lossy().to_string();
            self.config.save();
        }
    }

    fn open_target(target: &str) {
        // A link or a folder, opened by the system's own handler.
        #[cfg(windows)]
        let _ = std::process::Command::new("explorer.exe").arg(target).spawn();
        #[cfg(not(windows))]
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }

    fn save_and_close(&mut self, ctx: &egui::Context) {
        self.config.save();
        self.log_line("[..] Vi Launcher closed.".to_string());
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    // ----------------------------------------------------------------- msgs

    fn handle(&mut self, ctx: &egui::Context, msg: Msg) {
        match msg {
            Msg::Log(line) => self.log_line(line),

            Msg::Ports(result) => {
                self.ports_loading = false;
                match result {
                    Ok(snapshot) => self.apply_ports(snapshot),
                    Err(err) => {
                        self.ports_error = Some(err.clone());
                        self.log_line(format!("[..] Portwatch feed: {err}"));
                    }
                }
            }

            Msg::Avatar(owner, bytes) => {
                let key = Self::avatar_key(&owner);
                self.avatar_loading.remove(&key);
                if bytes.is_empty() {
                    self.avatar_failed.insert(key);
                } else if let Some(texture) = texture_scaled(ctx, &key, &bytes, 96) {
                    self.avatars.insert(key, texture);
                } else {
                    self.avatar_failed.insert(key);
                }
            }

            Msg::GameListSaved(result) => {
                self.game_files_busy = false;
                match result {
                    Ok(count) => {
                        self.game_list_count = Some(count);
                        self.game_check = None;
                        self.log_line(format!("[ok] Saved a list of {count} game files."));
                    }
                    Err(err) => self.log_line(format!("[!!] {err}")),
                }
            }

            Msg::GameFilesChecked(result) => {
                self.game_files_busy = false;
                match result {
                    Ok(check) => {
                        if check.missing.is_empty() && check.changed.is_empty() {
                            self.log_line("[ok] Game files: every saved file is there.".to_string());
                        } else {
                            self.log_line(format!(
                                "[..] Game files: {} missing, {} changed, {} new.",
                                check.missing.len(),
                                check.changed.len(),
                                check.extra
                            ));
                            for path in &check.missing {
                                self.log_line(format!("[!!] Missing: {path}"));
                            }
                            for path in &check.changed {
                                self.log_line(format!("[..] Different size: {path}"));
                            }
                        }
                        self.game_check = Some(check);
                    }
                    Err(err) => self.log_line(format!("[!!] {err}")),
                }
            }

            Msg::Install {
                id,
                name,
                ok,
                version,
                cancelled,
            } => {
                self.job = None;
                if let Some(version) = version {
                    self.config.installed_versions.insert(id.clone(), version);
                }
                self.config.save();
                runners::invalidate_exe_cache();

                if cancelled {
                    self.log_line("[..] Cancelled.".to_string());
                } else if ok {
                    self.log_line(format!("[ok] {name} is ready to launch."));
                } else {
                    self.log_line(format!("[!!] {name} is not ready."));
                }

                if ok {
                    if let Some((pending, console)) = self.pending_launch.clone() {
                        if pending == id {
                            self.pending_launch = None;
                            self.play(ctx, console.as_deref());
                        }
                    }
                }
            }

            Msg::Check { name, message } => {
                self.log_line(format!("[..] {name}: {message}"));
            }

            Msg::UpdateChecked(result) => {
                self.update_busy = false;
                let manual = self.update_manual;

                match result {
                    Ok(release) => {
                        let installed = update::installed_version();
                        self.update_latest = release.as_ref().map(|release| release.version);

                        match release {
                            Some(release) if release.version > installed => {
                                self.update_stage = Stage::Available;
                                self.update_release = Some(release.clone());
                                self.update_note = format!(
                                    "A new update is available! Vi Launcher {} is newer than the installed {}.",
                                    update::version_text(release.version),
                                    update::version_text(installed)
                                );
                                self.log_line(format!("[..] {}", self.update_note));
                            }
                            Some(release) => {
                                self.update_release = None;
                                if self.just_updated && !manual {
                                    self.update_stage = Stage::Succeeded;
                                    self.update_note = format!(
                                        "Successfully updated! Vi Launcher {} is installed.",
                                        update::installed_version_text()
                                    );
                                } else {
                                    self.update_stage = Stage::Idle;
                                    self.update_note = format!(
                                        "You are up to date — Vi Launcher {} is the newest release.",
                                        update::version_text(release.version)
                                    );
                                }
                                if manual {
                                    self.log_line(format!("[..] {}", self.update_note));
                                }
                            }
                            None => {
                                self.update_release = None;
                                self.update_stage = Stage::Idle;
                                self.update_note = format!(
                                    "No Vi Launcher release with a {} build was found on GitHub.",
                                    if crate::sys::IS_WINDOWS {
                                        "Windows x64"
                                    } else {
                                        "Linux x64"
                                    }
                                );
                                if manual {
                                    self.log_line(format!("[..] {}", self.update_note));
                                }
                            }
                        }
                    }
                    Err(err) => {
                        self.update_stage = Stage::Failed;
                        self.update_note = format!("Could not check for updates: {err}");
                        self.log_line(format!("[!!] {}", self.update_note));
                    }
                }
            }

            Msg::UpdateVerifying => {
                self.update_stage = Stage::Verifying;
                self.update_note =
                    "Verifying installer... Checking the SHA-256 checksum and the package identity."
                        .to_string();
            }

            Msg::UpdateProgress(progress) => {
                self.update_progress = Some(progress);
            }

            Msg::UpdateError(err) => {
                self.update_busy = false;
                self.update_stage = Stage::Failed;
                self.update_note = format!(
                    "Update failed: {err} Vi Launcher {} is unchanged.",
                    update::installed_version_text()
                );
                self.log_line(format!("[!!] {}", self.update_note));
            }

            Msg::UpdateReady(path, sha256, expected_from) => {
                let Some(release) = self.update_release.clone() else {
                    self.update_busy = false;
                    return;
                };

                self.update_stage = Stage::Closing;
                self.update_note = if crate::sys::IS_WINDOWS {
                    "Closing launcher... The setup is upgrading it in place.".to_string()
                } else {
                    "Closing launcher... The new build is being unpacked and started.".to_string()
                };
                self.log_line(format!(
                    "[ok] Installer verified: SHA-256 {}… ({expected_from}).",
                    &sha256[..16.min(sha256.len())]
                ));

                let verified = update::VerifiedInstaller {
                    sha256,
                    expected_from,
                };

                match update::install(&path, release.version, &verified) {
                    Ok(()) => {
                        self.config.save();
                        self.log_line(
                            "[..] The installer is running. Vi Launcher reopens on the new version when it finishes."
                                .to_string(),
                        );
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(err) => {
                        self.update_busy = false;
                        self.update_stage = Stage::Failed;
                        self.update_note = format!(
                            "Update failed: {err} Vi Launcher {} is unchanged.",
                            update::installed_version_text()
                        );
                        self.log_line(format!("[!!] {}", self.update_note));
                    }
                }
            }

        }
    }

    fn apply_ports(&mut self, snapshot: PortsSnapshot) {
        self.ports_error = None;

        match &self.ports {
            Some(previous) if previous.signature() != snapshot.signature() => {
                for build in &snapshot.builds {
                    if !self.seen.iter().any(|name| name.eq_ignore_ascii_case(&build.name)) {
                        self.new_ports.push(build.name.clone());
                        self.seen.insert(build.name.clone());
                    }
                }
            }
            Some(_) => {}
            None => {
                for build in &snapshot.builds {
                    self.seen.insert(build.name.clone());
                }
            }
        }

        self.new_badge = self.new_ports.len();
        self.config.seen_ports = self.seen.iter().cloned().collect();
        let excess = self.config.seen_ports.len().saturating_sub(500);
        if excess > 0 {
            self.config.seen_ports.drain(0..excess);
        }

        self.ports = Some(snapshot);
        self.rebuild_runners();
        self.config.save();
    }

    // ---------------------------------------------------------------- timers

    fn tick(&mut self, ctx: &egui::Context) {
        if let Some(mut game) = self.game.take() {
            match game.child.try_wait() {
                Ok(Some(status)) => {
                    let code = status.code().unwrap_or(-1);
                    if code == 0 {
                        self.log_line(format!("[ok] {} closed.", game.name));
                    } else {
                        self.log_line(format!("[!!] {} exited with code {code}.", game.name));
                        if let Some(root) = game.package_root.clone() {
                            for line in runners::package_log_tail(&root) {
                                self.log_line(line);
                            }
                        }
                    }
                    runners::invalidate_exe_cache();
                }
                Ok(None) => self.game = Some(game),
                Err(_) => self.game = Some(game),
            }
        }

        if self.config.watch_ports
            && !self.ports_loading
            && self.last_ports_check.elapsed() >= Duration::from_secs(self.config.watch_minutes() as u64 * 60)
        {
            self.last_ports_check = Instant::now();
            self.start_ports(ctx);
        }

        let idle = matches!(self.update_stage, Stage::Idle | Stage::Failed | Stage::Succeeded);
        if self.config.auto_check_launcher
            && !self.update_busy
            && !self.update_postponed
            && self.update_release.is_none()
            && idle
            && self.last_update_check.elapsed() >= Duration::from_secs(300)
        {
            self.check_launcher(ctx, false);
        }
    }

    // ---------------------------------------------------------------- panels

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        grad_v(
            &ui.painter().with_clip_rect(rect),
            rect,
            Color32::from_rgb(0x1D, 0x10, 0x38),
            Color32::from_rgb(0x0A, 0x06, 0x16),
        );
        ui.painter().line_segment(
            [rect.right_top(), rect.right_bottom()],
            Stroke::new(1.0_f32, BORDER),
        );

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            text_display(ui, "VI", 24.0, Color32::WHITE);
            ui.add_space(2.0);
            text_display(ui, "Launcher", 22.0, ACCENT);
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            let width = (rect.width() - 32.0).max(140.0);
            Frame {
                fill: Color32::from_rgb(0x1C, 0x12, 0x32),
                stroke: Stroke::new(1.0_f32, BORDER),
                corner_radius: CornerRadius::same(11),
                inner_margin: Margin::symmetric(10, 8),
                ..Default::default()
            }
            .show(ui, |ui| {
                ui.set_width(width - 20.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search library")
                        .desired_width(f32::INFINITY)
                        .frame(false),
                );
            });
        });

        // The rail stays short: the first three projects, then every Portwatch port. The runners
        // further down the list are still on the Runners page and in Data\runners.json.
        const RAIL_PROJECTS: usize = 3;
        ui.add_space(12.0);

        let list_height = (ui.available_height() - 236.0).max(90.0);
        let query = self.search.trim().to_string();
        let mut clicked: Option<String> = None;

        egui::ScrollArea::vertical()
            .id_salt("runner-rail")
            .max_height(list_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                let mut ports_header = true;
                let mut projects = 0usize;
                let tracker_count = self.runners.iter().filter(|runner| runner.auto_build).count();

                for runner in &self.runners {
                    if !query.is_empty() && !self.runner_matches(runner, &query) {
                        continue;
                    }

                    // A search still looks through every runner; the plain rail shows three cards.
                    if query.is_empty() && !runner.auto_build {
                        if projects >= RAIL_PROJECTS {
                            continue;
                        }
                        projects += 1;
                    }

                    if runner.auto_build && ports_header {
                        ports_header = false;
                        if query.is_empty() {
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                section(ui, &format!("Portwatch ports · {tracker_count}"));
                            });
                        }
                    }

                    let selected = self.selected.as_deref() == Some(runner.id.as_str());
                    let (row, response) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::click());
                    let body = row.shrink2(Vec2::new(8.0, 2.0));

                    if selected {
                        ui.painter().rect_filled(body, CornerRadius::same(12), PANEL_SEL);
                    } else if response.hovered() {
                        ui.painter().rect_filled(
                            body,
                            CornerRadius::same(12),
                            Color32::from_rgb(0x23, 0x16, 0x3C),
                        );
                    }

                    let avatar_rect = Rect::from_center_size(
                        Pos2::new(row.left() + 28.0, row.center().y),
                        Vec2::splat(40.0),
                    );
                    let owner = net::owner_from_repo(&runner.git_url);
                    let texture = owner
                        .as_ref()
                        .and_then(|owner| self.avatars.get(&Self::avatar_key(owner)).cloned());

                    match texture {
                        Some(texture) => {
                            ui.painter().rect_filled(
                                avatar_rect,
                                CornerRadius::same(12),
                                Color32::from_rgb(0x1E, 0x14, 0x32),
                            );
                            let painter = ui.painter().with_clip_rect(avatar_rect);
                            image_cover(&painter, avatar_rect, &texture);
                        }
                        None => {
                            ui.painter().rect_filled(
                                avatar_rect,
                                CornerRadius::same(12),
                                avatar_color(&runner.id),
                            );
                            draw_centered(
                                ui.painter(),
                                avatar_rect,
                                &model::initials(&runner.name),
                                15.0,
                                Color32::WHITE,
                                family_bold(),
                            );
                        }
                    }

                    let text_x = avatar_rect.right() + 12.0;
                    let max_width = (row.right() - text_x - 12.0).max(40.0);
                    draw_text_clipped(
                        ui.painter(),
                        Pos2::new(text_x, row.center().y - 15.0),
                        max_width,
                        &runner.name,
                        13.0,
                        TEXT,
                        family_bold(),
                    );
                    draw_text_clipped(
                        ui.painter(),
                        Pos2::new(text_x, row.center().y + 3.0),
                        max_width,
                        &self.status_text(runner),
                        11.0,
                        MUTED,
                        FontFamily::Proportional,
                    );

                    if response.clicked() {
                        clicked = Some(runner.id.clone());
                    }

                    response.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
            });

        if let Some(id) = clicked {
            self.select(&id);
            self.page = Page::Runner;
        }

        // Bottom block: add a build, game exe, version, update offer.
        ui.add_space(6.0);
        let width = rect.width() - 32.0;
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            if button(ui, "+  Add a build", Btn::Ghost, true, width) {
                Self::open_target(&config::root().to_string_lossy());
                self.log_line(
                    "[..] Add a build: edit Data\\runners.json in the launcher data folder, then reload it from Settings."
                        .to_string(),
                );
            }
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            section(ui, "Game exe");
        });
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.set_width(width - 4.0);
            let exe = if self.config.game_exe.trim().is_empty() {
                "not set".to_string()
            } else {
                self.config.game_exe.clone()
            };
            ui.add(egui::Label::new(RichText::new(exe).size(11.0).color(MUTED)).truncate());
        });

        ui.add_space(8.0);
        let (version_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
        draw_text(
            ui.painter(),
            Pos2::new(version_rect.left() + 18.0, version_rect.top()),
            "MIAMI · 1986",
            9.5,
            MUTED,
            family_display(),
        );
        let version = format!("v{}", config::VERSION);
        let galley = ui.painter().layout_no_wrap(
            version,
            FontId::new(9.5, family_display()),
            MUTED,
        );
        ui.painter().galley(
            Pos2::new(
                version_rect.right() - 18.0 - galley.size().x,
                version_rect.top(),
            ),
            galley,
            MUTED,
        );

        if let Some(release) = self.update_release.clone() {
            if !self.update_busy {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    let label = format!("Update to {}", update::version_text(release.version));
                    if button(ui, &label, Btn::Accent, true, width) {
                        self.confirm = Some(Confirm {
                            title: "Update Vi Launcher".to_string(),
                            body: format!(
                                "Update Vi Launcher to {}?\n\n\
                                 The official build is downloaded from GitHub and its SHA-256 checksum is verified. \
                                 Vi Launcher then closes and the new build takes the place of the old one. Settings, runners and builds in your launcher data folder are kept.\n\n\
                                 {}",
                                update::version_text(release.version),
                                update_install_words()
                            ),
                            ok: "Update now".to_string(),
                            action: ConfirmAction::UpdateLauncher,
                        });
                    }
                });
            }
        }
        ui.add_space(8.0);
    }

    fn top_bar(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(0x0E, 0x08, 0x1C));
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0_f32, BORDER),
        );

        let drag = ui.interact(rect, ui.id().with("titlebar"), Sense::click_and_drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }

        // The window is undecorated, so the chrome is placed explicitly (right to left).
        let cy = rect.center().y;
        let mut x = rect.right() - 10.0;

        let close_rect = Rect::from_min_size(Pos2::new(x - 34.0, cy - 17.0), Vec2::splat(34.0));
        x -= 36.0;
        if paint_icon(ui, close_rect, "×", true) {
            self.save_and_close(ctx);
        }

        let maximize_rect = Rect::from_min_size(Pos2::new(x - 34.0, cy - 17.0), Vec2::splat(34.0));
        x -= 36.0;
        if paint_icon(ui, maximize_rect, "□", false) {
            let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }

        let minimize_rect = Rect::from_min_size(Pos2::new(x - 34.0, cy - 17.0), Vec2::splat(34.0));
        x -= 46.0;
        if paint_icon(ui, minimize_rect, "–", false) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }

        let separator = Rect::from_center_size(Pos2::new(x, cy), Vec2::new(1.0, 24.0));
        ui.painter()
            .rect_filled(separator, CornerRadius::ZERO, Color32::from_rgb(0x2C, 0x1D, 0x4A));
        x -= 10.0;

        let badge = self.new_badge;
        let items = [
            ("SETTINGS", Page::Settings, 0),
            ("PORTWATCH", Page::Ports, badge),
            ("RUNNER", Page::Runner, 0),
            ("BUILDS", Page::Builds, 0),
        ];

        for (label, page, badge) in items {
            let galley = ui.painter().layout_no_wrap(
                label.to_string(),
                FontId::new(11.0, family_display()),
                Color32::WHITE,
            );
            let width = galley.size().x + 24.0 + if badge > 0 { 26.0 } else { 0.0 };
            let nav_rect =
                Rect::from_min_size(Pos2::new(x - width, cy - 21.0), Vec2::new(width, 42.0));
            x -= width;

            if paint_nav(ui, nav_rect, label, self.page == page, badge) {
                self.page = page;
                if page == Page::Ports {
                    self.new_badge = 0;
                    self.new_ports.clear();
                }
            }
        }
    }

    fn console(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(0x0C, 0x07, 0x18));
        ui.painter().line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0_f32, BORDER),
        );

        ui.add_space(6.0);
        let mut clear = false;
        let mut open_log = false;

        ui.horizontal(|ui| {
            ui.add_space(20.0);
            section(ui, "Console");
            ui.add_space(4.0);
            ui.label(RichText::new(format!("{} lines", self.log_lines.len()))
                    .size(10.0)
                    .color(MUTED),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(16.0);
                if button(ui, "Open log", Btn::Link, true, 0.0) {
                    open_log = true;
                }
                if button(ui, "Clear", Btn::Link, true, 0.0) {
                    clear = true;
                }
            });
        });

        if clear {
            self.log_lines.clear();
        }
        if open_log {
            Self::open_target(&config::log_file().to_string_lossy());
        }

        egui::ScrollArea::vertical()
            .id_salt("console-scroll")
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(2.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                for line in &self.log_lines {
                    ui.label(RichText::new(line)
                            .size(11.0)
                            .monospace()
                            .color(line_color(line)),
                    );
                }
            });
    }

    // ----------------------------------------------------------------- pages

    fn builds_page(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("builds-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(8.0);
                self.hero(ctx, ui);
                ui.add_space(16.0);
                ui.columns(2, |columns| {
                    self.game_card(&mut columns[0]);
                    self.port_pick_card(&mut columns[1]);
                });
                ui.add_space(10.0);
            });
    }

    fn hero(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 580.0), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);

        painter.rect_filled(rect, CornerRadius::same(20), BG);
        if let Some(hero) = self.hero_tex.clone() {
            image_cover(&painter, rect, &hero);
        }
        grad_h(
            &painter,
            rect,
            Color32::from_rgba_unmultiplied(14, 6, 30, 225),
            Color32::from_rgba_unmultiplied(14, 6, 30, 0),
        );
        let bottom = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + rect.height() * 0.40),
            rect.max,
        );
        grad_v(
            &painter,
            bottom,
            Color32::from_rgba_unmultiplied(14, 6, 30, 0),
            Color32::from_rgba_unmultiplied(10, 4, 22, 252),
        );
        grad_round_h(
            &painter,
            Rect::from_min_max(
                Pos2::new(rect.left() + 24.0, rect.bottom() - 2.0),
                Pos2::new(rect.right() - 24.0, rect.bottom() - 0.5),
            ),
            ACCENT,
            ACCENT2,
            1,
        );
        painter.rect_stroke(
            rect,
            CornerRadius::same(20),
            Stroke::new(1.0_f32, BORDER_LIGHT),
            StrokeKind::Inside,
        );

        let runner = self.selected_runner();
        let content = Rect::from_min_max(
            Pos2::new(rect.left() + 34.0, rect.top() + 160.0),
            Pos2::new(rect.right() - 34.0, rect.bottom() - 24.0),
        );

        let mut hero_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("hero-content")
                .max_rect(content)
                .layout(Layout::top_down(Align::Min)),
        );
        hero_ui.set_width(content.width().min(560.0));

        let (avatar_rect, _) = hero_ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
        let owner = runner
            .as_ref()
            .and_then(|runner| net::owner_from_repo(&runner.git_url));
        let avatar = owner
            .as_ref()
            .and_then(|owner| self.avatars.get(&Self::avatar_key(owner)).cloned());
        let artwork = avatar.or_else(|| self.app_tex.clone());
        if let Some(artwork) = artwork {
            let painter = hero_ui.painter().with_clip_rect(avatar_rect);
            painter.rect_filled(avatar_rect, CornerRadius::same(14), PANEL);
            image_cover(&painter, avatar_rect, &artwork);
        }

        hero_ui.add_space(12.0);
        let name = runner
            .as_ref()
            .map(|runner| runner.name.clone())
            .unwrap_or_else(|| "No runner".to_string());
        hero_ui.label(RichText::new(name)
                .size(40.0)
                .color(Color32::WHITE)
                .font(FontId::new(40.0, family_display())),
        );

        let note = runner
            .as_ref()
            .map(|runner| runner.notes.clone())
            .unwrap_or_else(|| "Add a runner in Data\\runners.json.".to_string());
        hero_ui.add_space(2.0);
        hero_ui.add(
            egui::Label::new(
                RichText::new(note)
                    .size(13.0)
                    .color(Color32::from_rgb(0xE8, 0xDC, 0xF8)),
            )
            .wrap(),
        );

        let package = runner
            .as_ref()
            .map(runners::has_package_launch)
            .unwrap_or(false);
        let running = self.game.is_some();
        let busy = self.job.is_some();

        hero_ui.add_space(14.0);
        hero_ui.horizontal(|ui| {
            if running {
                if button(ui, "STOP", Btn::Danger, true, 0.0) {
                    self.stop_game();
                }
            } else if package {
                if button(ui, "PLAY · SERIES X", Btn::Accent, !busy, 0.0) {
                    self.play(ctx, Some("x"));
                }
                if button(ui, "SERIES S", Btn::Ghost, !busy, 0.0) {
                    self.play(ctx, Some("s"));
                }
            } else if button(ui, "PLAY", Btn::Accent, !busy, 0.0) {
                self.play(ctx, None);
            }

            if button(ui, "Choose game exe", Btn::Ghost, true, 0.0) {
                self.choose_exe();
            }
        });

        hero_ui.add_space(10.0);
        let installed = runner
            .as_ref()
            .map(runners::is_installed)
            .unwrap_or(false);
        let status = runner
            .as_ref()
            .map(|runner| self.status_text(runner))
            .unwrap_or_else(|| "not installed".to_string());
        hero_ui.horizontal(|ui| {
            pill(
                ui,
                &status,
                if installed { GOOD } else { MUTED },
                if installed {
                    Color32::from_rgb(0x11, 0x33, 0x2C)
                } else {
                    Color32::from_rgb(0x22, 0x16, 0x3A)
                },
            );
        });

        let hint = if package {
            "Series X / Series S start the game through the runner's own launcher; Stop ends the runner and the game."
        } else {
            "Play installs the selected runner first when it is missing, then starts it with your game."
        };
        hero_ui.add_space(4.0);
        hero_ui.add(
            egui::Label::new(RichText::new(hint).size(11.0).color(Color32::from_rgb(0xC4, 0xB6, 0xDE)))
                .wrap(),
        );

        // Stats
        hero_ui.add_space(12.0);
        let installed_count = self.runners.iter().filter(|r| runners::is_installed(r)).count();
        let picked = self.picked_build();
        hero_ui.horizontal(|ui| {
            ui.vertical(|ui| {
                text_display(
                    ui,
                    &format!("{installed_count}/{}", self.runners.len()),
                    20.0,
                    TEXT,
                );
                section(ui, "Runners installed");
            });
            ui.add_space(22.0);
            ui.vertical(|ui| {
                match &picked {
                    Some(build) => {
                        text_display(ui, &build.name, 20.0, TEXT);
                        let score = if build.scored {
                            format!("{:.1}%", build.score)
                        } else {
                            "unranked".to_string()
                        };
                        section(ui, &format!("Your port · {score}"));
                    }
                    None => {
                        text_display(ui, "not picked yet", 20.0, MUTED);
                        section(ui, "Your port");
                    }
                }
            });
        });

        let detail = match &picked {
            Some(build) => {
                let milestone = if build.reached.trim().is_empty() {
                    "chosen by you".to_string()
                } else {
                    format!("{} · chosen by you", build.reached)
                };
                milestone
            }
            None => self
                .ports
                .as_ref()
                .and_then(|ports| ports.builds.iter().find(|build| build.scored && build.rank == 1))
                .map(|leader| {
                    format!(
                        "Leading build right now: {} ({:.1}%). Open Portwatch to pick yours.",
                        leader.name, leader.score
                    )
                })
                .unwrap_or_else(|| {
                    "Open Portwatch to compare every build and pick the one you want.".to_string()
                }),
        };
        hero_ui.add_space(2.0);
        hero_ui.add(
            egui::Label::new(RichText::new(detail).size(11.0).color(Color32::from_rgb(0xC4, 0xB6, 0xDE)))
                .wrap(),
        );

        hero_ui.add_space(10.0);
        hero_ui.horizontal(|ui| {
            ui.label(RichText::new("Launcher data:")
                    .size(11.0)
                    .color(Color32::from_rgb(0xA0, 0x90, 0xC0)),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(config::root().to_string_lossy().to_string())
                        .size(11.0)
                        .color(Color32::from_rgb(0xC4, 0xB6, 0xDE)),
                )
                .truncate(),
            );
            if button(ui, "Change", Btn::Link, true, 0.0) {
                self.page = Page::Settings;
            }
            if button(ui, "Open folder", Btn::Link, true, 0.0) {
                Self::open_target(&config::root().to_string_lossy());
            }
        });

        // Community button, bottom right of the hero.
        let fab = Rect::from_center_size(
            Pos2::new(rect.right() - 52.0, rect.bottom() - 48.0),
            Vec2::splat(48.0),
        );
        let response = ui.interact(fab, ui.id().with("discord"), Sense::click());
        if let Some(texture) = self.discord_tex.as_ref() {
            // The asset is already a circle with transparent corners, so this keeps the round button.
            let shade = if response.hovered() {
                Color32::from_rgb(0xE6, 0xE0, 0xFF)
            } else {
                Color32::WHITE
            };
            painter.image(
                texture.id(),
                fab,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                shade,
            );
        } else {
            painter.circle_filled(
                fab.center(),
                24.0,
                if response.hovered() {
                    lighten(ACCENT2, 0.12)
                } else {
                    ACCENT2
                },
            );
            draw_centered(&painter, fab, "D", 18.0, Color32::WHITE, family_bold());
        }
        if response.clicked() {
            Self::open_target(DISCORD_INVITE);
            self.log_line("[..] Opening the Discord invite…".to_string());
        }
        response.on_hover_text("Join the Vi Launcher Discord (opens in your browser).");
    }

    /// The picked Portwatch build is matched by the feed's own build key, which survives a
    /// rename; a pick saved by an older launcher only stores the name, so the name is a fallback.
    fn is_picked(&self, key: &str, name: &str) -> bool {
        let picked_key = self.config.picked_port_key.trim();
        if !picked_key.is_empty() {
            return key.eq_ignore_ascii_case(picked_key);
        }
        !self.config.picked_port.trim().is_empty()
            && name.eq_ignore_ascii_case(self.config.picked_port.trim())
    }

    fn pick_port(&mut self, key: &str, name: &str) {
        self.config.picked_port = name.to_string();
        self.config.picked_port_key = key.to_string();
        self.config.save();
        self.log_line(format!("[..] Your port: {name}."));
    }

    fn picked_build(&self) -> Option<net::PortBuild> {
        let ports = self.ports.as_ref()?;
        ports
            .builds
            .iter()
            .find(|build| self.is_picked(&build.key, &build.name))
            .cloned()
    }

    fn game_card(&mut self, ui: &mut egui::Ui) {
        card_frame().show(ui, |ui| {
            section(ui, "Game");
            ui.add_space(4.0);

            ui.label(RichText::new("Folder")
                    .size(11.0)
                    .color(MUTED),
            );
            let folder = if self.config.game_folder.trim().is_empty() {
                "not set".to_string()
            } else {
                self.config.game_folder.clone()
            };
            ui.add(egui::Label::new(RichText::new(folder).size(12.5).color(TEXT)).truncate());

            ui.add_space(4.0);
            ui.label(RichText::new("Executable").size(11.0).color(MUTED));
            let exe = if self.config.game_exe.trim().is_empty() {
                "not set".to_string()
            } else {
                Path::new(&self.config.game_exe)
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| self.config.game_exe.clone())
            };
            ui.add(egui::Label::new(RichText::new(exe).size(12.5).color(TEXT)).truncate());

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if button(ui, "Game folder", Btn::Ghost, true, 0.0) {
                    self.choose_folder();
                }
                if button(ui, "Game exe", Btn::Ghost, true, 0.0) {
                    self.choose_exe();
                }
                if button(ui, "Runner files", Btn::Ghost, true, 0.0) {
                    Self::open_target(&config::root().to_string_lossy());
                }
            });
        });
    }

    fn port_pick_card(&mut self, ui: &mut egui::Ui) {
        let mut refresh = false;
        let mut clicked: Option<(String, String)> = None;
        let mut open_repo: Option<String> = None;
        let mut go_ports = false;

        card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    section(ui, "Choose your port");
                    wrapped(
                        ui,
                        "Everything on Portwatch VI, best first. Click one to make it yours.",
                        11.0,
                        MUTED,
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if button(ui, "Refresh", Btn::Ghost, true, 0.0) {
                        refresh = true;
                    }
                });
            });

            let updated = self
                .ports
                .as_ref()
                .map(|ports| ports.updated.clone())
                .unwrap_or_else(|| "not loaded".to_string());
            ui.label(RichText::new(updated).size(10.5).color(MUTED));

            egui::ScrollArea::vertical()
                .id_salt("port-pick")
                .max_height(150.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let builds: Vec<(String, String, bool, f64, i32)> = self
                        .ports
                        .as_ref()
                        .map(|ports| {
                            ports
                                .builds
                                .iter()
                                .take(40)
                                .map(|build| {
                                    (
                                        build.key.clone(),
                                        build.name.clone(),
                                        build.scored,
                                        build.score,
                                        build.rank,
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();

                    if builds.is_empty() {
                        wrapped(
                            ui,
                            self.ports_error
                                .as_deref()
                                .unwrap_or("Loading the Portwatch VI feed…"),
                            11.5,
                            MUTED,
                        );
                    }

                    for (key, name, scored, score, rank) in builds {
                        let picked = self.is_picked(&key, &name);
                        let (row, response) = ui
                            .allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
                        if picked || response.hovered() {
                            ui.painter().rect_filled(
                                row,
                                CornerRadius::same(8),
                                if picked {
                                    Color32::from_rgb(0x3E, 0x12, 0x40)
                                } else {
                                    Color32::from_rgb(0x1A, 0x1A, 0x1A)
                                },
                            );
                        }

                        let label = if scored {
                            format!("#{rank}  {name}")
                        } else {
                            format!("—   {name}")
                        };
                        draw_text_clipped(
                            ui.painter(),
                            Pos2::new(row.left() + 8.0, row.center().y - 7.0),
                            (row.width() - 100.0).max(40.0),
                            &label,
                            11.5,
                            TEXT,
                            FontFamily::Proportional,
                        );

                        let score_text = if scored {
                            format!("{score:.1}%")
                        } else {
                            "testing".to_string()
                        };
                        let galley = ui.painter().layout_no_wrap(
                            score_text,
                            FontId::new(11.0, family_bold()),
                            MUTED,
                        );
                        ui.painter().galley(
                            Pos2::new(
                                row.right() - 8.0 - galley.size().x,
                                row.center().y - 7.0,
                            ),
                            galley,
                            MUTED,
                        );

                        if response.clicked() {
                            clicked = Some((key.clone(), name.clone()));
                        }
                    }
                });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);

            let picked = self.picked_build();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    match &picked {
                        Some(build) => {
                            ui.add(
                                egui::Label::new(RichText::new(&build.name).size(12.0).color(TEXT))
                                    .truncate(),
                            );
                            ui.label(RichText::new(&build.repo)
                                    .size(10.5)
                                    .color(ACCENT2),
                            );
                        }
                        None => {
                            ui.label(RichText::new("No port picked yet.")
                                    .size(12.0)
                                    .color(TEXT),
                            );
                        }
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Portwatch", Btn::Ghost, true, 0.0) {
                        go_ports = true;
                    }
                    if button(ui, "Open repo", Btn::Ghost, picked.is_some(), 0.0) {
                        if let Some(build) = &picked {
                            open_repo = Some(build.repo.clone());
                        }
                    }
                });
            });
        });

        if refresh {
            self.start_ports(ui.ctx());
        }
        if go_ports {
            self.page = Page::Ports;
        }
        if let Some(repo) = open_repo {
            let url = if repo.contains("://") {
                repo
            } else {
                format!("https://github.com/{}", repo.trim_matches('/'))
            };
            Self::open_target(&url);
        }
        if let Some((key, name)) = clicked {
            self.pick_port(&key, &name);
        }
    }

    fn runner_page(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let runner = self.selected_runner();
        let busy = self.job.is_some();
        let running = self.game.is_some();

        egui::ScrollArea::vertical()
            .id_salt("runner-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.0);
                text_display(ui, "RUNNER", 28.0, Color32::WHITE);
                let subtitle = format!(
                    "{} runners you set up, plus {} Portwatch ports. Any of them builds from source on your PC.",
                    self.base_runners.len(),
                    self.runners.len().saturating_sub(self.base_runners.len())
                );
                wrapped(ui, &subtitle, 12.0, MUTED);
                ui.add_space(12.0);

                let Some(runner) = runner.clone() else {
                    card_frame().show(ui, |ui| {
                        wrapped(ui, "Add entries to Data\\runners.json next to the executable.", 12.0, MUTED);
                    });
                    return;
                };

                let installed = runners::is_installed(&runner);
                let package = runners::has_package_launch(&runner);

                card_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            text_display(ui, &runner.name, 26.0, Color32::WHITE);
                            let repo = if runner.git_url.trim().is_empty() {
                                "No repository set — add one in Data\\runners.json".to_string()
                            } else {
                                runner.git_url.clone()
                            };
                            ui.add(
                                egui::Label::new(RichText::new(repo).size(11.0).color(MUTED))
                                    .truncate(),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            let status = self.status_text(&runner);
                            pill(
                                ui,
                                &status,
                                if installed { GOOD } else { MUTED },
                                if installed {
                                    Color32::from_rgb(0x0F, 0x40, 0x38)
                                } else {
                                    Color32::from_rgb(0x22, 0x16, 0x3A)
                                },
                            );
                        });
                    });

                    if !runner.notes.trim().is_empty() {
                        ui.add_space(6.0);
                        wrapped(ui, &runner.notes, 12.0, MUTED);
                    }

                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        let install_label = if installed { "Update / Rebuild" } else { "Install" };
                        if button(ui, install_label, Btn::Accent, !busy, 0.0) {
                            self.start_install(ctx, &runner.id);
                        }
                        if button(ui, "Check for updates", Btn::Ghost, !busy && installed, 0.0) {
                            self.log_line(format!("[..] {}: checking the repository…", runner.name));
                            self.check_runner(ctx, &runner.id);
                        }
                        if running {
                            if button(ui, "Stop game", Btn::Danger, true, 0.0) {
                                self.stop_game();
                            }
                        } else if package {
                            if button(ui, "Launch · Series X", Btn::Accent, !busy, 0.0) {
                                self.play(ctx, Some("x"));
                            }
                            if button(ui, "Launch · Series S", Btn::Ghost, !busy, 0.0) {
                                self.play(ctx, Some("s"));
                            }
                        } else if button(ui, "Launch game", Btn::Accent, !busy, 0.0) {
                            self.play(ctx, None);
                        }
                        if busy {
                            if button(ui, "Cancel", Btn::Ghost, true, 0.0) {
                                if let Some(job) = &self.job {
                                    job.cancel.store(true, Ordering::SeqCst);
                                }
                            }
                        }
                        if button(ui, "Delete", Btn::Danger, !busy && !running && installed, 0.0) {
                            self.confirm = Some(Confirm {
                                title: "Delete runner".to_string(),
                                body: format!(
                                    "Delete {}?\n\nThis removes the installed files:\n{}\n\nYou can install the runner again at any time.",
                                    runner.name,
                                    runners::source_dir(&runner).display()
                                ),
                                ok: "Delete".to_string(),
                                action: ConfirmAction::DeleteRunner(runner.id.clone()),
                            });
                        }
                    });

                    ui.add_space(16.0);
                    ui.separator();
                    ui.add_space(12.0);

                    section(ui, "Console mode · what the game sees");
                    let has_console = runner.console_args.is_some();
                    let mode = self
                        .config
                        .console_mode
                        .get(&runner.id)
                        .cloned()
                        .unwrap_or_else(|| if has_console { "x".to_string() } else { "off".to_string() });

                    let mut chosen: Option<String> = None;
                    ui.horizontal(|ui| {
                        if segment(ui, "Series X", has_console && mode == "x", has_console) {
                            chosen = Some("x".to_string());
                        }
                        if segment(ui, "Series S", has_console && mode == "s", has_console) {
                            chosen = Some("s".to_string());
                        }
                        if segment(ui, "Off", has_console && mode == "off", has_console) {
                            chosen = Some("off".to_string());
                        }
                    });
                    if let Some(chosen) = chosen {
                        self.config.console_mode.insert(runner.id.clone(), chosen);
                        self.config.save();
                    }
                    ui.label(RichText::new(if has_console {
                            "Passed to the runner as a command-line switch."
                        } else {
                            "This runner has no console switch."
                        })
                        .size(11.0)
                        .color(MUTED),
                    );

                    ui.add_space(12.0);
                    section(ui, "Graphics card profile");
                    let has_recommended = !runner.recommended.is_empty();
                    let gpu = self
                        .config
                        .runner_gpu
                        .get(&runner.id)
                        .cloned()
                        .unwrap_or_else(|| "off".to_string());

                    let mut gpu_chosen: Option<String> = None;
                    ui.horizontal(|ui| {
                        if segment(ui, "AMD", has_recommended && gpu == "amd", has_recommended) {
                            gpu_chosen = Some("amd".to_string());
                        }
                        if segment(ui, "Nvidia", has_recommended && gpu == "nvidia", has_recommended) {
                            gpu_chosen = Some("nvidia".to_string());
                        }
                        if segment(ui, "Off", !has_recommended || gpu == "off", has_recommended) {
                            gpu_chosen = Some("off".to_string());
                        }
                    });
                    if let Some(gpu) = gpu_chosen {
                        self.config.runner_gpu.insert(runner.id.clone(), gpu);
                        self.config.save();
                    }

                    let note = if !has_recommended {
                        "This runner does not define recommended settings.".to_string()
                    } else {
                        let key = if gpu == "off" { "both" } else { gpu.as_str() };
                        let set = runner
                            .recommended
                            .get(key)
                            .or_else(|| runner.recommended.get("both"));
                        let prefix = if self.config.use_recommended {
                            ""
                        } else {
                            "Recommended settings are off. "
                        };
                        format!(
                            "{prefix}{}",
                            set.and_then(|set| set.summary.clone())
                                .filter(|summary| !summary.trim().is_empty())
                                .unwrap_or_else(|| "Uses the runner's own defaults.".to_string())
                        )
                    };
                    ui.label(RichText::new(note).size(11.0).color(MUTED));

                    ui.add_space(10.0);
                    let label = format!(
                        "Recommended: {}",
                        if self.config.use_recommended { "ON" } else { "OFF" }
                    );
                    if button(ui, &label, Btn::Ghost, has_recommended, 0.0) {
                        self.config.use_recommended = !self.config.use_recommended;
                        self.config.save();
                    }
                });

                ui.add_space(12.0);
            });
    }

    fn ports_page(&mut self, ui: &mut egui::Ui) {
        let mut refresh = false;
        let mut open_tracker = false;
        let mut linux_toggle = false;
        let mut clicked: Option<(String, String)> = None;
        let mut open_repo: Option<String> = None;
        let mut dismiss = false;

        if self.promo_tex.is_none() {
            self.promo_tex = texture_scaled(
                ui.ctx(),
                "promo",
                include_bytes!("../assets/promo.jpg"),
                900,
            );
        }

        ui.add_space(6.0);
        let width = ui.available_width();
        let (banner, _) = ui.allocate_exact_size(Vec2::new(width, 150.0), Sense::hover());
        let painter = ui.painter().with_clip_rect(banner);
        painter.rect_filled(banner, CornerRadius::same(18), BG);
        if let Some(promo) = self.promo_tex.clone() {
            image_cover(&painter, banner, &promo);
        }
        grad_h(
            &painter,
            banner,
            Color32::from_rgba_unmultiplied(11, 11, 11, 247),
            Color32::from_rgba_unmultiplied(11, 11, 11, 40),
        );
        painter.rect_stroke(
            banner,
            CornerRadius::same(18),
            Stroke::new(1.0_f32, Color32::from_rgb(0x3F, 0x29, 0x68)),
            StrokeKind::Inside,
        );
        draw_text(
            &painter,
            Pos2::new(banner.left() + 26.0, banner.top() + 42.0),
            "PORTWATCH",
            34.0,
            Color32::WHITE,
            family_display(),
        );
        draw_text(
            &painter,
            Pos2::new(banner.left() + 26.0, banner.top() + 88.0),
            "Every community build from Portwatch VI, scored by the people testing it.",
            12.0,
            Color32::from_rgb(0xE8, 0xDC, 0xF8),
            FontFamily::Proportional,
        );

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let totals = match &self.ports {
                Some(ports) => format!(
                    "{} builds · {} ranked · {} testers · {} reports",
                    if self.config.ports_linux_only {
                        ports
                            .builds
                            .iter()
                            .filter(|build| build.linux_reports > 0)
                            .count()
                    } else {
                        ports.builds.len()
                    },
                    ports.ranked,
                    ports.testers,
                    ports.reports
                ),
                None => self
                    .ports_error
                    .clone()
                    .unwrap_or_else(|| "Loading the Portwatch VI feed…".to_string()),
            };
            ui.label(RichText::new(totals).size(11.5).color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, "Open tracker", Btn::Ghost, true, 0.0) {
                    open_tracker = true;
                }
                if button(ui, "Refresh", Btn::Ghost, true, 0.0) {
                    refresh = true;
                }
                // The Linux board keeps only the builds somebody has run on Linux; the other
                // builds have no reports there yet.
                if button(
                    ui,
                    if self.config.ports_linux_only {
                        "Linux builds only: ON"
                    } else {
                        "Linux builds only: OFF"
                    },
                    Btn::Ghost,
                    true,
                    0.0,
                ) {
                    linux_toggle = true;
                }
                let updated = self
                    .ports
                    .as_ref()
                    .map(|ports| ports.updated.clone())
                    .unwrap_or_else(|| "not loaded".to_string());
                ui.label(RichText::new(updated).size(11.0).color(MUTED));
            });
        });

        if !self.new_ports.is_empty() {
            ui.add_space(8.0);
            Frame {
                fill: Color32::from_rgb(0x2A, 0x10, 0x2C),
                stroke: Stroke::new(1.0_f32, ACCENT),
                corner_radius: CornerRadius::same(12),
                inner_margin: Margin::symmetric(14, 10),
                ..Default::default()
            }
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        section(ui, "New on the board");
                        let names = self.new_ports.join(", ");
                        ui.label(RichText::new(names).size(12.0).color(TEXT));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, "Dismiss", Btn::Ghost, true, 0.0) {
                            dismiss = true;
                        }
                    });
                });
            });
        }

        ui.add_space(8.0);
        // Table header
        let (header, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
        let p = ui.painter();
        let hfont = FontId::new(9.0, family_display());
        let cols = columns(header);
        let labels = ["RANK", "BUILD", "SCORE", "MILESTONE", "TESTERS", "FPS"];
        for (label, x) in labels.iter().zip(cols.iter()) {
            p.text(
                Pos2::new(*x, header.center().y),
                Align2::LEFT_CENTER,
                *label,
                hfont.clone(),
                MUTED,
            );
        }

        let (list_rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), ui.available_height().max(60.0)),
            Sense::hover(),
        );
        let mut table = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("ports-table")
                .max_rect(list_rect)
                .layout(Layout::top_down(Align::Min)),
        );

        egui::ScrollArea::vertical()
            .id_salt("ports-scroll")
            .auto_shrink([false, false])
            .show(&mut table, |ui| {
                let builds: Vec<PortBuild> = self
                    .ports
                    .as_ref()
                    .map(|ports| ports.builds.clone())
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|build| !self.config.ports_linux_only || build.linux_reports > 0)
                    .collect();

                for build in &builds {
                    let picked = self.is_picked(&build.key, &build.name);
                    let (row, response) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
                    let body = row.shrink2(Vec2::new(0.0, 2.0));

                    if picked {
                        ui.painter().rect_filled(
                            body,
                            CornerRadius::same(10),
                            Color32::from_rgb(0x2A, 0x16, 0x3C),
                        );
                    } else if response.hovered() {
                        ui.painter().rect_filled(
                            body,
                            CornerRadius::same(10),
                            Color32::from_rgb(0x1A, 0x11, 0x2E),
                        );
                    }

                    let painter = ui.painter();
                    let cols = columns(row);
                    let rank = if build.scored {
                        format!("#{}", build.rank)
                    } else {
                        "—".to_string()
                    };
                    draw_text(painter, Pos2::new(cols[0], row.center().y - 7.0), &rank, 12.0, if build.scored { ACCENT } else { MUTED }, family_bold());
                    draw_text_clipped(
                        painter,
                        Pos2::new(cols[1], row.center().y - 7.0),
                        (cols[2] - cols[1] - 20.0).max(60.0),
                        &build.name,
                        12.5,
                        TEXT,
                        family_bold(),
                    );

                    // Score bar
                    let bar = Rect::from_min_size(
                        Pos2::new(cols[2], row.center().y - 4.0),
                        Vec2::new((cols[3] - cols[2] - 30.0).max(40.0), 8.0),
                    );
                    ui.painter().rect_filled(
                        bar,
                        CornerRadius::same(4),
                        Color32::from_rgb(0x28, 0x1A, 0x48),
                    );
                    if build.scored {
                        let filled = Rect::from_min_size(
                            bar.min,
                            Vec2::new(bar.width() * (build.score as f32 / 100.0).clamp(0.0, 1.0), bar.height()),
                        );
                        ui.painter()
                            .rect_filled(filled, CornerRadius::same(4), ACCENT);
                        draw_text(
                            ui.painter(),
                            Pos2::new(bar.right() + 8.0, row.center().y - 7.0),
                            &format!("{:.1}%", build.score),
                            11.0,
                            TEXT,
                            family_bold(),
                        );
                    } else {
                        draw_text(
                            ui.painter(),
                            Pos2::new(bar.right() + 8.0, row.center().y - 7.0),
                            "testing",
                            11.0,
                            MUTED,
                            FontFamily::Proportional,
                        );
                    }

                    draw_text_clipped(
                        ui.painter(),
                        Pos2::new(cols[3], row.center().y - 7.0),
                        (cols[4] - cols[3] - 16.0).max(40.0),
                        if build.reached.trim().is_empty() { "—" } else { &build.reached },
                        11.0,
                        MUTED,
                        FontFamily::Proportional,
                    );
                    // On the Linux board the numbers are the Linux reports, not every report.
                    let (testers, fps) = if self.config.ports_linux_only {
                        (build.linux_reports, build.linux_fps)
                    } else {
                        (build.testers, build.fps)
                    };
                    draw_text(
                        ui.painter(),
                        Pos2::new(cols[4], row.center().y - 7.0),
                        &testers.to_string(),
                        11.0,
                        MUTED,
                        FontFamily::Proportional,
                    );
                    let fps_text = if fps > 0.0 {
                        format!("{:.0}", fps)
                    } else {
                        "—".to_string()
                    };
                    draw_text(
                        ui.painter(),
                        Pos2::new(cols[5], row.center().y - 7.0),
                        &fps_text,
                        11.0,
                        MUTED,
                        FontFamily::Proportional,
                    );

                    if response.clicked() {
                        clicked = Some((build.key.clone(), build.name.clone()));
                    }
                    if response.double_clicked() {
                        open_repo = Some(build.repo.clone());
                    }
                    response.on_hover_text("Click to make this your port. Double-click to open its repository.");
                }

                if builds.is_empty() {
                    ui.add_space(10.0);
                    let empty = self.ports_error.clone().unwrap_or_else(|| {
                        if self.config.ports_linux_only && self.ports.is_some() {
                            "No build has a Linux report yet. Turn the filter off to see every build."
                                .to_string()
                        } else if self.ports.is_some() {
                            "The feed is empty.".to_string()
                        } else {
                            "Loading the Portwatch VI feed…".to_string()
                        }
                    });
                    ui.label(RichText::new(
                            empty
                        )
                        .size(11.5)
                        .color(MUTED),
                    );
                }
            });

        if refresh {
            self.start_ports(ui.ctx());
        }
        if open_tracker {
            Self::open_target("https://portwatch-vi.xyz/");
        }
        if dismiss {
            self.new_ports.clear();
        }
        if linux_toggle {
            self.config.ports_linux_only = !self.config.ports_linux_only;
            self.config.save();
        }
        if let Some((key, name)) = clicked {
            self.pick_port(&key, &name);
        }
        if let Some(repo) = open_repo {
            if !repo.trim().is_empty() {
                let url = if repo.contains("://") {
                    repo
                } else {
                    format!("https://github.com/{}", repo.trim_matches('/'))
                };
                Self::open_target(&url);
            }
        }
    }

    /// Reads the game folder and saves the list of files it holds.
    fn save_game_list(&mut self, ctx: &egui::Context) {
        let folder = self.config.game_folder.trim().to_string();
        if folder.is_empty() || !Path::new(&folder).is_dir() {
            self.log_line("[!!] Set the game folder first.".to_string());
            return;
        }

        self.game_files_busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let files = gamefiles::scan(Path::new(&folder));
            let result = if files.is_empty() {
                Err(format!("No files found in {folder}."))
            } else {
                gamefiles::save(&files).map(|()| files.len())
            };
            let _ = tx.send(Msg::GameListSaved(result));
            ctx.request_repaint();
        });
    }

    /// Compares the game folder with the saved list and names what is missing.
    fn check_game_files(&mut self, ctx: &egui::Context) {
        let folder = self.config.game_folder.trim().to_string();
        if folder.is_empty() || !Path::new(&folder).is_dir() {
            self.log_line("[!!] Set the game folder first.".to_string());
            return;
        }

        self.game_files_busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = match gamefiles::load() {
                None => Err("No saved file list yet. Press Save file list first.".to_string()),
                Some(saved) => Ok(gamefiles::compare(&saved, Path::new(&folder))),
            };
            let _ = tx.send(Msg::GameFilesChecked(result));
            ctx.request_repaint();
        });
    }

    /// The name Steam shows for the shortcut: the typed game name when it is on, else the runner.
    fn steam_shortcut_name(&self) -> String {
        let typed = self.config.steam_game_name.trim();
        if self.config.steam_name_show && !typed.is_empty() {
            return typed.to_string();
        }
        match self.selected_runner() {
            Some(runner) if !runner.name.trim().is_empty() => runner.name,
            _ => "Vi Launcher".to_string(),
        }
    }

    /// Adds Vi Launcher to Steam as a non-Steam shortcut, so Steam starts the picked runner.
    fn add_to_steam(&mut self) {
        let name = self.steam_shortcut_name();
        let exe = match std::env::current_exe() {
            Ok(path) => path,
            Err(err) => {
                let note = format!("Could not find the Vi Launcher file: {err}");
                self.steam_status = Some((false, note.clone()));
                self.log_line(format!("[!!] {note}"));
                return;
            }
        };

        match steam::add(&name, &exe) {
            Ok(file) => {
                let note = if steam::is_running() {
                    format!("Added \"{name}\". Steam is on: close Steam, then start it again to see the shortcut.")
                } else {
                    format!("Added \"{name}\". Start Steam to see the shortcut.")
                };
                self.steam_status = Some((true, note));
                self.log_line(format!(
                    "[ok] Steam shortcut \"{name}\" saved to {}.",
                    file.display()
                ));
            }
            Err(err) => {
                self.steam_status = Some((false, err.clone()));
                self.log_line(format!("[!!] Steam shortcut: {err}"));
            }
        }
    }

    /// Sets the Steam shortcut name when the game starts and Steam is on.
    fn sync_steam_name(&mut self) {
        if !steam::is_running() {
            return;
        }

        let name = self.steam_shortcut_name();
        let Ok(exe) = std::env::current_exe() else {
            return;
        };

        match steam::rename(&name, &exe) {
            Ok(Some(_)) => self.log_line(format!("[ok] Steam name is now \"{name}\".")),
            Ok(None) => {}
            Err(err) => self.log_line(format!("[!!] Steam shortcut: {err}")),
        }
    }

    fn settings_page(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("settings-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.0);
                text_display(ui, "SETTINGS", 28.0, Color32::WHITE);
                ui.add_space(2.0);
                wrapped(
                    ui,
                    "Your game, the launcher's data folder, and how Vi Launcher keeps itself and the Portwatch feed up to date.",
                    12.0,
                    MUTED,
                );
                ui.add_space(12.0);

                card_frame().show(ui, |ui| {
                    section(ui, "Game");
                    ui.add_space(4.0);
                    ui.label(RichText::new("Game folder").size(11.0).color(MUTED));
                    let folder = if self.config.game_folder.trim().is_empty() {
                        "not set".to_string()
                    } else {
                        self.config.game_folder.clone()
                    };
                    ui.add(egui::Label::new(RichText::new(folder).size(12.5).color(TEXT)).truncate());
                    ui.add_space(4.0);
                    ui.label(RichText::new("Game executable").size(11.0).color(MUTED));
                    let exe = if self.config.game_exe.trim().is_empty() {
                        "not set".to_string()
                    } else {
                        self.config.game_exe.clone()
                    };
                    ui.add(egui::Label::new(RichText::new(exe).size(12.5).color(TEXT)).truncate());
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if button(ui, "Change folder", Btn::Ghost, true, 0.0) {
                            self.choose_folder();
                        }
                        if button(ui, "Change exe", Btn::Ghost, true, 0.0) {
                            self.choose_exe();
                        }
                    });
                });

                ui.add_space(12.0);
                card_frame().show(ui, |ui| {
                    section(ui, "Game files");
                    ui.add_space(4.0);
                    wrapped(
                        ui,
                        "Save a list of the files in your game folder. A later check names the files that are missing or have a different size. Nothing is downloaded.",
                        11.0,
                        MUTED,
                    );
                    ui.add_space(6.0);
                    let folder = self.config.game_folder.trim().to_string();
                    let has_folder = !folder.is_empty() && Path::new(&folder).is_dir();
                    let saved = self
                        .game_list_count
                        .map(|count| format!("Saved list: {count} files."))
                        .unwrap_or_else(|| "No saved list yet.".to_string());
                    ui.label(RichText::new(saved).size(11.0).color(MUTED));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if button(
                            ui,
                            "Save file list",
                            Btn::Ghost,
                            has_folder && !self.game_files_busy,
                            0.0,
                        ) {
                            self.save_game_list(ctx);
                        }
                        if button(
                            ui,
                            "Check game files",
                            Btn::Ghost,
                            has_folder && !self.game_files_busy && self.game_list_count.is_some(),
                            0.0,
                        ) {
                            self.check_game_files(ctx);
                        }
                        if button(ui, "Open game folder", Btn::Ghost, has_folder, 0.0) {
                            Self::open_target(&folder);
                        }
                    });

                    if let Some(check) = &self.game_check {
                        ui.add_space(6.0);
                        if check.missing.is_empty() && check.changed.is_empty() {
                            wrapped(ui, "Every saved file is there.", 11.5, GOOD);
                        } else {
                            if !check.missing.is_empty() {
                                let mut text = format!("Missing ({}):", check.missing.len());
                                for path in check.missing.iter().take(12) {
                                    text.push_str(&format!("\n  {path}"));
                                }
                                if check.missing.len() > 12 {
                                    text.push_str(&format!(
                                        "\n  and {} more, see the console.",
                                        check.missing.len() - 12
                                    ));
                                }
                                wrapped(ui, &text, 11.5, BAD);
                            }
                            if !check.changed.is_empty() {
                                let mut text = format!("Different size ({}):", check.changed.len());
                                for path in check.changed.iter().take(12) {
                                    text.push_str(&format!("\n  {path}"));
                                }
                                if check.changed.len() > 12 {
                                    text.push_str(&format!(
                                        "\n  and {} more, see the console.",
                                        check.changed.len() - 12
                                    ));
                                }
                                wrapped(ui, &text, 11.5, ACCENT2);
                            }
                        }
                    }
                });

                ui.add_space(12.0);
                card_frame().show(ui, |ui| {
                    section(ui, "Steam");
                    ui.add_space(6.0);
                    let total = ui.available_width();
                    let mut name = self.config.steam_game_name.clone();
                    let mut show = self.config.steam_name_show;
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width((total - 300.0).max(180.0));
                            ui.label(
                                RichText::new(format!(
                                    "Show game name in Steam: {}",
                                    if show { "ON" } else { "OFF" }
                                ))
                                .size(12.5)
                                .color(TEXT)
                                .strong(),
                            );
                            ui.add_space(2.0);
                            wrapped(
                                ui,
                                "Steam shows this name for the Vi Launcher shortcut. It also updates when you start the game with Steam on. Click Add your runner to Steam again after you change it.",
                                11.0,
                                MUTED,
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut name)
                                    .hint_text("Grand Theft Auto VI")
                                    .desired_width(210.0),
                            );
                            if switch(ui, &mut show) {
                                changed = true;
                            }
                        });
                    });
                    if name != self.config.steam_game_name {
                        self.config.steam_game_name = name;
                        changed = true;
                    }
                    if show != self.config.steam_name_show {
                        self.config.steam_name_show = show;
                        changed = true;
                    }
                    if changed {
                        self.config.save();
                    }

                    ui.add_space(10.0);
                    if button(ui, "Add your runner to Steam", Btn::Ghost, true, 0.0) {
                        self.add_to_steam();
                    }
                    ui.add_space(4.0);
                    wrapped(
                        ui,
                        "Steam starts Vi Launcher and the game at once. Start the game from Steam, not from this window, or Steam will not show it on your profile. Close Steam before you add, then open it again.",
                        11.0,
                        MUTED,
                    );
                    if let Some((ok, note)) = &self.steam_status {
                        ui.add_space(4.0);
                        wrapped(ui, note, 11.5, if *ok { GOOD } else { BAD });
                    }
                });

                ui.add_space(12.0);
                card_frame().show(ui, |ui| {
                    section(ui, "Launcher data");
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(config::root().to_string_lossy().to_string())
                                .size(12.0)
                                .color(TEXT),
                        )
                        .truncate(),
                    );
                    ui.add_space(4.0);
                    wrapped(
                        ui,
                        "Settings, runner sources, the avatar cache and logs live here. They are kept across upgrades and uninstalls.",
                        11.0,
                        MUTED,
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if button(ui, "Open folder", Btn::Ghost, true, 0.0) {
                            Self::open_target(&config::root().to_string_lossy());
                        }
                        if button(ui, "Open log", Btn::Ghost, true, 0.0) {
                            Self::open_target(&config::log_file().to_string_lossy());
                        }
                        if button(ui, "Reload runners", Btn::Ghost, true, 0.0) {
                            self.load_runners();
                            self.log_line("[..] Runner list reloaded.".to_string());
                        }
                    });
                });

                ui.add_space(12.0);
                card_frame().show(ui, |ui| {
                    section(ui, "Portwatch feed");
                    ui.add_space(4.0);
                    let mut watch = self.config.watch_ports;
                    if button(
                        ui,
                        &format!("Watch the feed: {}", if watch { "ON" } else { "OFF" }),
                        Btn::Ghost,
                        true,
                        0.0,
                    ) {
                        watch = !watch;
                        self.config.watch_ports = watch;
                        self.config.save();
                        self.log_lines.push(format!(
                            "[..] Portwatch watching is now {}.",
                            if watch { "on" } else { "off" }
                        ));
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Check every").size(11.5).color(MUTED));
                        let mut minutes = self.config.watch_minutes;
                        if ui
                            .add(egui::DragValue::new(&mut minutes).range(1..=60).speed(1.0))
                            .changed()
                        {
                            self.config.watch_minutes = minutes.clamp(1, 60);
                            self.config.save();
                        }
                        ui.label(RichText::new("minutes").size(11.5).color(MUTED));
                        if button(ui, "Refresh now", Btn::Ghost, true, 0.0) {
                            self.last_ports_check = Instant::now();
                            self.start_ports(ctx);
                        }
                    });
                    let updated = self
                        .ports
                        .as_ref()
                        .map(|ports| ports.updated.clone())
                        .unwrap_or_else(|| "not loaded".to_string());
                    ui.label(RichText::new(format!("Last update: {updated}")).size(11.0).color(MUTED));
                });

                ui.add_space(12.0);
                card_frame().show(ui, |ui| {
                    section(ui, "Launcher update");
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Installed").size(10.5).color(MUTED));
                            text_display(ui, &update::installed_version_text(), 20.0, TEXT);
                        });
                        ui.add_space(26.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Latest").size(10.5).color(MUTED));
                            text_display(
                                ui,
                                &self
                                    .update_latest
                                    .map(update::version_text)
                                    .unwrap_or_else(|| "—".to_string()),
                                20.0,
                                TEXT,
                            );
                        });
                    });

                    ui.add_space(6.0);
                    let note_color = match self.update_stage {
                        Stage::Failed => BAD,
                        Stage::Succeeded => GOOD,
                        Stage::Available => ACCENT2,
                        _ => MUTED,
                    };
                    wrapped(ui, &self.update_note, 11.5, note_color);

                    if matches!(self.update_stage, Stage::Downloading)
                        || matches!(self.update_stage, Stage::Verifying)
                    {
                        let progress = self.update_progress.clone().unwrap_or_default();
                        let fraction = if progress.total > 0 {
                            progress.received as f32 / progress.total as f32
                        } else {
                            0.0
                        };
                        let speed = if progress.bytes_per_second > 1024.0 * 1024.0 {
                            format!("{:.1} MB/s", progress.bytes_per_second / 1024.0 / 1024.0)
                        } else if progress.bytes_per_second > 0.0 {
                            format!("{:.0} KB/s", progress.bytes_per_second / 1024.0)
                        } else {
                            String::new()
                        };
                        let label = if progress.total > 0 {
                            format!(
                                "{}% · {:.1} of {:.1} MB {}",
                                progress.percent,
                                progress.received as f64 / 1024.0 / 1024.0,
                                progress.total as f64 / 1024.0 / 1024.0,
                                speed
                            )
                        } else {
                            format!("{} MB {}", progress.received as f64 / 1024.0 / 1024.0, speed)
                        };
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .desired_width(ui.available_width().min(420.0))
                                .text(label),
                        );
                    }

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if self.update_release.is_some() {
                            if button(ui, "Update Now", Btn::Accent, !self.update_busy, 0.0) {
                                if let Some(release) = self.update_release.clone() {
                                    self.confirm = Some(Confirm {
                                        title: "Update Vi Launcher".to_string(),
                                        body: format!(
                                            "Update Vi Launcher to {}?\n\nThe official build is downloaded from GitHub, its SHA-256 checksum is verified, and it replaces the installed copy. Settings, runners and builds are kept.\n\n{}",
                                            update::version_text(release.version),
                                            update_install_words()
                                        ),
                                        ok: "Update now".to_string(),
                                        action: ConfirmAction::UpdateLauncher,
                                    });
                                }
                            }
                            if button(ui, "Remind Me Later", Btn::Ghost, !self.update_busy, 0.0) {
                                self.update_release = None;
                                self.update_postponed = true;
                                self.update_stage = Stage::Idle;
                                self.update_note = "Vi Launcher update postponed. Check again when you are ready.".to_string();
                                self.log_line("[..] Update postponed.".to_string());
                            }
                        }
                        let check_label = if self.update_busy { "Checking…" } else { "Check for Updates" };
                        if button(ui, check_label, Btn::Ghost, !self.update_busy, 0.0) {
                            self.check_launcher(ctx, true);
                        }
                        if button(
                            ui,
                            &format!(
                                "Auto-update: {}",
                                if self.config.auto_check_launcher { "ON" } else { "OFF" }
                            ),
                            Btn::Ghost,
                            true,
                            0.0,
                        ) {
                            self.config.auto_check_launcher = !self.config.auto_check_launcher;
                            self.config.save();
                            self.update_postponed = false;
                            if self.config.auto_check_launcher {
                                self.last_update_check = Instant::now();
                                self.check_launcher(ctx, false);
                            }
                        }
                    });
                });

                ui.add_space(12.0);
                ui.label(RichText::new(format!("Vi Launcher {} · native Rust build", config::VERSION))
                        .size(10.5)
                        .color(Color32::from_rgb(0x7E, 0x6E, 0xA0)),
                );
                ui.add_space(10.0);
            });
    }

    fn modal(&mut self, ctx: &egui::Context) {
        let Some(confirm) = self.confirm.clone() else {
            return;
        };

        let mut decision: Option<bool> = None;
        egui::Window::new(confirm.title.clone())
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(RichText::new(&confirm.body).size(12.0).color(TEXT)).wrap(),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if button(ui, "Cancel", Btn::Ghost, true, 0.0) {
                        decision = Some(false);
                    }
                    if button(ui, &confirm.ok, Btn::Accent, true, 0.0) {
                        decision = Some(true);
                    }
                });
            });

        match decision {
            Some(false) => self.confirm = None,
            Some(true) => {
                self.confirm = None;
                match confirm.action {
                    ConfirmAction::UpdateLauncher => self.start_update(ctx),
                    ConfirmAction::DeleteRunner(id) => self.delete_runner(&id),
                }
            }
            None => {}
        }
    }
}

fn segment(ui: &mut egui::Ui, label: &str, on: bool, enabled: bool) -> bool {
    let fg = if !enabled {
        Color32::from_rgb(0x76, 0x66, 0x9A)
    } else if on {
        Color32::WHITE
    } else {
        MUTED
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::new(11.5, family_bold()), fg);
    let size = galley.size() + Vec2::new(28.0, 14.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);

    let fill = if on && enabled {
        ACCENT
    } else if response.hovered() && enabled {
        Color32::from_rgb(0x28, 0x1A, 0x48)
    } else {
        Color32::TRANSPARENT
    };
    if fill.a() > 0 {
        ui.painter().rect_filled(rect, CornerRadius::same(9), fill);
    }
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0_f32, if on && enabled { ACCENT } else { BORDER_LIGHT }),
        StrokeKind::Inside,
    );
    ui.painter().galley(rect.center() - galley.size() * 0.5, galley, fg);

    enabled && response.clicked()
}

/// A small on/off switch. Gives back true on the frame it is clicked.
fn switch(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(38.0, 20.0), Sense::click());
    let clicked = response.clicked();
    if clicked {
        *on = !*on;
    }

    let fill = if *on {
        ACCENT
    } else {
        Color32::from_rgb(0x35, 0x2A, 0x4E)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
    let knob = if *on {
        rect.right() - 10.0
    } else {
        rect.left() + 10.0
    };
    ui.painter()
        .circle_filled(Pos2::new(knob, rect.center().y), 7.5, Color32::WHITE);
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
    clicked
}

fn columns(rect: Rect) -> [f32; 6] {
    let width = rect.width();
    [
        rect.left() + 10.0,
        rect.left() + width * 0.09,
        rect.left() + width * 0.42,
        rect.left() + width * 0.64,
        rect.left() + width * 0.82,
        rect.left() + width * 0.92,
    ]
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if STARTUP_RESTORE_PENDING.swap(false, std::sync::atomic::Ordering::Relaxed) {
            show_startup_window();
        }

        while let Ok(msg) = self.rx.try_recv() {
            self.handle(ctx, msg);
        }

        if self.auto_play {
            self.auto_play = false;
            self.play(ctx, None);
        }

        self.tick(ctx);
        self.ensure_avatars(ctx);

        egui::SidePanel::left("rail")
            .exact_width(292.0)
            .resizable(false)
            .frame(Frame::default())
            .show(ctx, |ui| self.sidebar(ui));

        egui::TopBottomPanel::top("topbar")
            .exact_height(64.0)
            .frame(Frame::default())
            .show(ctx, |ui| self.top_bar(ctx, ui));

        egui::CentralPanel::default()
            .frame(Frame::default().fill(BG))
            .show(ctx, |ui| {
                let area = ui.max_rect();
                paint_backdrop(&ui.painter().with_clip_rect(area), area);
                let console_height = (area.height() * 0.25).clamp(96.0, 142.0);
                let console_rect = Rect::from_min_max(
                    Pos2::new(area.left(), area.bottom() - console_height),
                    area.max,
                );
                let page_rect = Rect::from_min_max(
                    area.min,
                    Pos2::new(area.right(), area.bottom() - console_height),
                );

                let mut console_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("console-panel")
                        .max_rect(console_rect)
                        .layout(Layout::top_down(Align::Min)),
                );
                self.console(&mut console_ui);

                let inner = Rect::from_min_max(
                    Pos2::new(page_rect.left() + 20.0, page_rect.top() + 4.0),
                    Pos2::new(page_rect.right() - 20.0, page_rect.bottom() - 10.0),
                );
                let mut page_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("page")
                        .max_rect(inner)
                        .layout(Layout::top_down(Align::Min)),
                );
                match self.page {
                    Page::Builds => self.builds_page(ctx, &mut page_ui),
                    Page::Runner => self.runner_page(ctx, &mut page_ui),
                    Page::Ports => self.ports_page(&mut page_ui),
                    Page::Settings => self.settings_page(ctx, &mut page_ui),
                }
            });

        // Undecorated window: a resize grip in the bottom-right corner.
        let screen = ctx.input(|input| input.screen_rect());
        let grip_pos = Pos2::new(screen.right() - 18.0, screen.bottom() - 18.0);
        let mut grip_dragged = false;
        egui::Area::new(egui::Id::new("resize-grip"))
            .fixed_pos(grip_pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::drag());
                let color = if response.hovered() {
                    ACCENT
                } else {
                    Color32::from_rgb(0x33, 0x22, 0x52)
                };
                ui.painter().rect_filled(rect, CornerRadius::same(3), color);
                if response.drag_started() {
                    grip_dragged = true;
                }
            });
        if grip_dragged {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(
                egui::viewport::ResizeDirection::SouthEast,
            ));
        }

        self.modal(ctx);

        // Timers (Portwatch refresh, launcher update) must run while idle.
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.config.save();
    }
}
