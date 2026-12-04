//! Bevy UI for the HD-2D game: title screen and save slots, pause menu, HUD, the simulation's
//! modals (shops, dialogue, kitchen, morning summary) and the player panels (bag, skills, decor,
//! residents, atlas, mine lift). Text uses the embedded Fira Sans so accents render the same on
//! desktop and in the browser; symbols the font lacks (hearts, seasons, weather) are drawn icons.
//!
//! Input: every clickable node is a [`UiButton`] on a layer. Only the top-most layer under the
//! pointer reacts, and a click handled here is never forwarded to the world.

pub mod hud;
pub mod screens;

use std::collections::HashMap;

use bevy::{
    ecs::hierarchy::ChildSpawnerCommands,
    input::mouse::{MouseScrollUnit, MouseWheel},
    prelude::*,
    text::{FontSize, FontSource},
    ui::RelativeCursorPosition,
    window::PrimaryWindow,
};
use fazendinha_wasm::{
    hd2d_sprites::render_item_icon_rgba,
    render::render_portrait_buf,
    types::item_is_tool,
    world::Game,
};

use crate::{
    materials::make_pixel_art_image,
    sim::{Panel, UiState},
};

// ---------------------------------------------------------------------------------------------
// Palette (warm cream paper, walnut ink, meadow-green buttons — never sepia or medieval).

pub const PAPER: Color = Color::srgb(0.995, 0.962, 0.885);
pub const PAPER_DEEP: Color = Color::srgb(0.965, 0.905, 0.790);
pub const CARD: Color = Color::srgb(1.0, 0.985, 0.945);
pub const CARD_LINE: Color = Color::srgb(0.86, 0.75, 0.57);
pub const FRAME: Color = Color::srgb(0.56, 0.38, 0.22);
pub const INK: Color = Color::srgb(0.30, 0.20, 0.12);
pub const INK_SOFT: Color = Color::srgb(0.47, 0.35, 0.24);
pub const GOOD: Color = Color::srgb(0.20, 0.52, 0.24);
pub const BAD: Color = Color::srgb(0.72, 0.24, 0.20);
pub const HUD_BG: Color = Color::srgba(0.17, 0.14, 0.11, 0.84);
pub const HUD_LINE: Color = Color::srgba(0.90, 0.78, 0.54, 0.80);
pub const HUD_TEXT: Color = Color::srgb(0.99, 0.96, 0.89);
pub const HUD_SOFT: Color = Color::srgb(0.86, 0.80, 0.68);
pub const BACKDROP: Color = Color::srgba(0.10, 0.12, 0.16, 0.46);

/// Pointer layers, bottom to top.
pub const LAYER_HUD: u8 = 0;
pub const LAYER_OVERLAY: u8 = 1;
pub const LAYER_CONFIRM: u8 = 2;

// ---------------------------------------------------------------------------------------------
// Actions

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    // Title screen and slots.
    Continue,
    OpenSlots { load: bool },
    PlaySlot(String),
    NewInSlot(usize),
    AskDelete(String),
    Delete(String),
    ExportSlot(String),
    ImportSave,
    ImportLegacy,
    CreateFarm,
    BackToTitle,
    Quit,
    // Pause menu.
    Resume,
    SaveNow,
    PauseLoad,
    ToMenu,
    ToggleMute,
    Volume(i8),
    // Confirmation prompt.
    ConfirmYes,
    ConfirmNo,
    // HUD.
    TogglePanel(Panel),
    SelectSlot(usize),
    OpenPause,
    // Simulation modals and panels.
    CloseAll,
    DismissMorning,
    ShopTab(bool),
    BuyItem(u16, u16),
    BuyAnimal(u32),
    UpgradeTool(usize),
    Sell(usize, bool),
    Gift(usize),
    Cook(usize),
    BagTab(u8),
    InvCell(usize),
    SkillTab(u8),
    UnlockNode(usize),
    Craft(usize),
    BuyDecor(u16),
    UpgradeHouse,
    HouseStyle(u8),
    MineTravel(u16),
    SleepNow,
}

/// A yes/no prompt shown above everything else.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirm {
    pub title: String,
    pub body: String,
    pub yes: String,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Secondary,
    Danger,
    Tab,
    TabActive,
    Hud,
    HudActive,
    Slot,
    SlotActive,
    Ghost,
}

impl BtnKind {
    fn colors(self, enabled: bool) -> (Color, Color, Color) {
        // (background, hovered background, text)
        if !enabled {
            return match self {
                BtnKind::Hud | BtnKind::HudActive => (Color::srgba(0.30, 0.27, 0.24, 0.7), Color::srgba(0.30, 0.27, 0.24, 0.7), HUD_SOFT),
                _ => (Color::srgb(0.84, 0.81, 0.75), Color::srgb(0.84, 0.81, 0.75), Color::srgb(0.52, 0.48, 0.43)),
            };
        }
        match self {
            BtnKind::Primary => (Color::srgb(0.33, 0.60, 0.29), Color::srgb(0.40, 0.70, 0.35), Color::WHITE),
            BtnKind::Secondary => (Color::srgb(0.93, 0.80, 0.55), Color::srgb(0.98, 0.87, 0.62), INK),
            BtnKind::Danger => (Color::srgb(0.76, 0.30, 0.25), Color::srgb(0.86, 0.38, 0.31), Color::WHITE),
            BtnKind::Tab => (PAPER_DEEP, Color::srgb(0.99, 0.92, 0.78), INK_SOFT),
            BtnKind::TabActive => (Color::srgb(0.98, 0.76, 0.36), Color::srgb(1.0, 0.82, 0.44), INK),
            BtnKind::Hud => (HUD_BG, Color::srgba(0.30, 0.25, 0.19, 0.94), HUD_TEXT),
            BtnKind::HudActive => (Color::srgba(0.52, 0.38, 0.16, 0.95), Color::srgba(0.60, 0.45, 0.20, 0.95), HUD_TEXT),
            BtnKind::Slot => (Color::srgba(0.20, 0.17, 0.13, 0.86), Color::srgba(0.30, 0.25, 0.19, 0.92), HUD_TEXT),
            BtnKind::SlotActive => (Color::srgba(0.45, 0.33, 0.13, 0.95), Color::srgba(0.52, 0.39, 0.16, 0.95), HUD_TEXT),
            BtnKind::Ghost => (Color::NONE, Color::srgba(0.55, 0.38, 0.22, 0.12), INK),
        }
    }
}

#[derive(Component, Clone)]
pub struct UiButton {
    pub action: Action,
    pub layer: u8,
    pub enabled: bool,
    pub kind: BtnKind,
}

/// A node that captures the pointer on its layer (panels, HUD cards, backdrops).
#[derive(Component, Clone, Copy)]
pub struct UiBlocker(pub u8);

/// A scrollable column (mouse wheel scrolls it while hovered).
#[derive(Component)]
pub struct UiScroll;

/// Actions clicked this frame, applied by [`screens::apply_actions`].
#[derive(Resource, Default)]
pub struct PendingActions(pub Vec<Action>);

// ---------------------------------------------------------------------------------------------
// Fonts and icons

#[derive(Resource, Clone)]
pub struct UiFonts {
    pub regular: Handle<Font>,
    pub bold: Handle<Font>,
}

impl UiFonts {
    pub fn font(&self, px: f32, bold: bool) -> TextFont {
        TextFont {
            font: FontSource::Handle(if bold { self.bold.clone() } else { self.regular.clone() }),
            font_size: FontSize::Px(px),
            ..Default::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glyph {
    Heart,
    HeartEmpty,
    Coin,
    Star,
    Bolt,
    Drop,
    Spring,
    Summer,
    Autumn,
    Winter,
    Sun,
    Breeze,
    Rain,
    Lock,
    Pin,
    Clock,
    Check,
}

#[derive(Resource, Default)]
pub struct UiIcons {
    items: HashMap<(u16, u8), Handle<Image>>,
    portraits: HashMap<(usize, u8), Handle<Image>>,
    glyphs: HashMap<Glyph, Handle<Image>>,
}

impl UiIcons {
    pub fn item(&mut self, images: &mut Assets<Image>, item: u16, tier: u8) -> Handle<Image> {
        self.items
            .entry((item, tier))
            .or_insert_with(|| images.add(make_pixel_art_image(16, 16, render_item_icon_rgba(item, tier).to_vec())))
            .clone()
    }

    pub fn portrait(&mut self, images: &mut Assets<Image>, npc: usize, mood: u8) -> Handle<Image> {
        self.portraits
            .entry((npc, mood))
            .or_insert_with(|| {
                let mut buf = [0u32; 48 * 48];
                render_portrait_buf(&mut buf, npc, mood);
                let bytes: Vec<u8> = buf.iter().flat_map(|px| px.to_le_bytes()).collect();
                images.add(make_pixel_art_image(48, 48, bytes))
            })
            .clone()
    }

    pub fn glyph(&self, g: Glyph) -> Handle<Image> {
        self.glyphs.get(&g).cloned().unwrap_or_default()
    }
}

/// Tool icons follow the tool's upgrade tier.
pub fn item_tier(game: &Game, item: u16) -> u8 {
    if item_is_tool(item) && (1..=5).contains(&item) {
        game.tool_levels[item as usize - 1]
    } else {
        0
    }
}

/// Removes characters the embedded font has no glyph for (emoji in simulation messages) so the
/// text never shows empty boxes, on desktop or in the browser.
pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for c in s.chars() {
        let ok = matches!(c as u32,
            0x20..=0x7E | 0xA0..=0x17F | 0x2010..=0x2027 | 0x2030..=0x203A | 0x2190..=0x2193 | 0x2212)
            || c == '\n';
        if !ok {
            continue;
        }
        if c == ' ' {
            if last_space {
                continue;
            }
            last_space = true;
        } else {
            last_space = c == '\n';
        }
        out.push(c);
    }
    out.trim().replace(" \n", "\n").replace("\n ", "\n")
}

// ---------------------------------------------------------------------------------------------
// Widget helpers (all text goes through `clean`).

pub fn text(p: &mut ChildSpawnerCommands, fonts: &UiFonts, s: &str, px: f32, color: Color, bold: bool) -> Entity {
    p.spawn((Text::new(clean(s)), fonts.font(px, bold), TextColor(color), Pickable::IGNORE)).id()
}

pub fn text_centered(p: &mut ChildSpawnerCommands, fonts: &UiFonts, s: &str, px: f32, color: Color, bold: bool) -> Entity {
    p.spawn((Text::new(clean(s)), fonts.font(px, bold), TextColor(color), TextLayout::new(Justify::Center, LineBreak::WordBoundary), Pickable::IGNORE)).id()
}

pub fn image(p: &mut ChildSpawnerCommands, img: Handle<Image>, size: f32) -> Entity {
    p.spawn((ImageNode::new(img), Node { width: Val::Px(size), height: Val::Px(size), flex_shrink: 0.0, ..Default::default() }, Pickable::IGNORE)).id()
}

pub fn row(gap: f32) -> Node {
    Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(gap), ..Default::default() }
}

pub fn col(gap: f32) -> Node {
    Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(gap), ..Default::default() }
}

pub fn wrap_row(gap: f32) -> Node {
    Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(gap), row_gap: Val::Px(gap), ..Default::default() }
}

/// A rounded card on the paper.
pub fn card(width: Val) -> (Node, BackgroundColor, BorderColor) {
    (
        Node {
            width,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            padding: UiRect::all(Val::Px(10.0)),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(10.0)),
            ..Default::default()
        },
        BackgroundColor(CARD),
        BorderColor::all(CARD_LINE),
    )
}

/// A button with a text label.
#[allow(clippy::too_many_arguments)]
pub fn button_with(p: &mut ChildSpawnerCommands, fonts: &UiFonts, label: &str, icon: Option<Handle<Image>>, action: Action, kind: BtnKind, enabled: bool, layer: u8, px: f32) -> Entity {
    let (bg, _, fg) = kind.colors(enabled);
    let border = match kind {
        BtnKind::Hud | BtnKind::HudActive | BtnKind::Slot | BtnKind::SlotActive => HUD_LINE,
        BtnKind::Ghost => Color::NONE,
        BtnKind::Tab | BtnKind::TabActive => CARD_LINE,
        _ => Color::srgba(0.0, 0.0, 0.0, 0.18),
    };
    p.spawn((
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            column_gap: Val::Px(6.0),
            padding: UiRect::axes(Val::Px(12.0), Val::Px(7.0)),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(9.0)),
            ..Default::default()
        },
        BackgroundColor(bg),
        BorderColor::all(border),
        RelativeCursorPosition::default(),
        UiButton { action, layer, enabled, kind },
    ))
    .with_children(|b| {
        if let Some(img) = icon {
            image(b, img, px + 4.0);
        }
        if !label.is_empty() {
            b.spawn((Text::new(clean(label)), fonts.font(px, true), TextColor(fg), Pickable::IGNORE));
        }
    })
    .id()
}

/// A row of heart icons (`filled` of `total`).
pub fn hearts(p: &mut ChildSpawnerCommands, icons: &UiIcons, filled: u16, total: u16, size: f32) {
    p.spawn((row(1.0), Pickable::IGNORE)).with_children(|r| {
        for i in 0..total {
            image(r, icons.glyph(if i < filled { Glyph::Heart } else { Glyph::HeartEmpty }), size);
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Setup, scale and pointer handling

pub fn setup_ui(mut commands: Commands, mut fonts: ResMut<Assets<Font>>, mut images: ResMut<Assets<Image>>) {
    let regular = fonts.add(Font::from_bytes(include_bytes!("../../assets/fonts/FiraSans-Regular.ttf").to_vec()));
    let bold = fonts.add(Font::from_bytes(include_bytes!("../../assets/fonts/FiraSans-Bold.ttf").to_vec()));
    let ui_fonts = UiFonts { regular, bold };
    let mut icons = UiIcons::default();
    for g in [
        Glyph::Heart,
        Glyph::HeartEmpty,
        Glyph::Coin,
        Glyph::Star,
        Glyph::Bolt,
        Glyph::Drop,
        Glyph::Spring,
        Glyph::Summer,
        Glyph::Autumn,
        Glyph::Winter,
        Glyph::Sun,
        Glyph::Breeze,
        Glyph::Rain,
        Glyph::Lock,
        Glyph::Pin,
        Glyph::Clock,
        Glyph::Check,
    ] {
        icons.glyphs.insert(g, images.add(draw_glyph(g)));
    }
    hud::spawn_hud(&mut commands, &ui_fonts, &icons);
    screens::spawn_overlay_root(&mut commands);
    commands.insert_resource(ui_fonts);
    commands.insert_resource(icons);
}

/// Scales the whole UI with the window so it stays readable from 720p to 4K.
pub fn ui_scale_system(windows: Query<&Window, With<PrimaryWindow>>, mut scale: ResMut<UiScale>) {
    let Ok(w) = windows.single() else { return };
    let h = w.height().max(1.0);
    let wd = w.width().max(1.0);
    let s = (h / 900.0).min(wd / 1440.0).clamp(0.62, 2.2);
    let s = (s * 20.0).round() / 20.0;
    if (scale.0 - s).abs() > 0.001 {
        scale.0 = s;
    }
}

/// Finds what the pointer is over, highlights buttons and queues clicked actions.
#[allow(clippy::type_complexity)]
pub fn ui_pointer_system(
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    mut ui: ResMut<UiState>,
    mut pending: ResMut<PendingActions>,
    blockers: Query<(&UiBlocker, &RelativeCursorPosition, &InheritedVisibility)>,
    mut buttons: Query<(&UiButton, &RelativeCursorPosition, &InheritedVisibility, &mut BackgroundColor)>,
) {
    let mut top: Option<u8> = None;
    for (b, rel, vis) in &blockers {
        if vis.get() && rel.cursor_over() {
            top = Some(top.map_or(b.0, |t| t.max(b.0)));
        }
    }
    for (b, rel, vis, _) in &buttons {
        if vis.get() && rel.cursor_over() {
            top = Some(top.map_or(b.layer, |t| t.max(b.layer)));
        }
    }
    ui.cursor_over_ui = top.is_some();
    ui.click_consumed = false;
    // A tap on a touch screen clicks like the left button (Bevy UI places the pointer at the finger).
    let clicked = mouse.just_pressed(MouseButton::Left) || touches.any_just_pressed();
    let mut fired: Option<Action> = None;
    for (b, rel, vis, mut bg) in &mut buttons {
        let hovered = vis.get() && rel.cursor_over() && Some(b.layer) == top;
        let (base, hover, _) = b.kind.colors(b.enabled);
        let want = if hovered && b.enabled { hover } else { base };
        if bg.0 != want {
            bg.0 = want;
        }
        if hovered && clicked && b.enabled && fired.is_none() {
            fired = Some(b.action.clone());
        }
    }
    if clicked && top.is_some() {
        // A click on the UI never reaches the world, even on a disabled button or a card.
        ui.click_consumed = true;
    }
    if let Some(a) = fired {
        pending.0.push(a);
    }
}

/// Mouse-wheel scrolling for hovered [`UiScroll`] columns.
pub fn ui_scroll_system(
    mut wheel: MessageReader<MouseWheel>,
    ui: Res<UiState>,
    mut q: Query<(&RelativeCursorPosition, &ComputedNode, &mut ScrollPosition), With<UiScroll>>,
) {
    let mut dy = 0.0;
    for ev in wheel.read() {
        dy += match ev.unit {
            MouseScrollUnit::Line => ev.y * 48.0,
            MouseScrollUnit::Pixel => ev.y,
        };
    }
    if dy == 0.0 || !ui.cursor_over_ui {
        return;
    }
    for (rel, node, mut pos) in &mut q {
        if !rel.cursor_over() {
            continue;
        }
        let max = ((node.content_size.y - node.size.y) * node.inverse_scale_factor).max(0.0);
        pos.0.y = (pos.0.y - dy).clamp(0.0, max);
    }
}

// ---------------------------------------------------------------------------------------------
// Honest frame telemetry: every frame is recorded (no outlier is dropped).

#[derive(Resource)]
pub struct FrameTelemetry {
    pub samples_ms: Vec<f32>,
    pub cursor: usize,
    pub show_overlay: bool,
    pub total_frames: u64,
    pub stutters_50ms: u64,
    pub worst_ms: f32,
}

const TELEMETRY_WINDOW: usize = 600;

impl Default for FrameTelemetry {
    fn default() -> Self {
        Self { samples_ms: Vec::with_capacity(TELEMETRY_WINDOW), cursor: 0, show_overlay: false, total_frames: 0, stutters_50ms: 0, worst_ms: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    pub fps: f32,
    pub p50: f32,
    pub p95: f32,
    pub p99: f32,
    pub max: f32,
}

impl FrameTelemetry {
    pub fn record(&mut self, ms: f32) {
        if ms <= 0.0 {
            return;
        }
        self.total_frames += 1;
        if ms > 50.0 {
            self.stutters_50ms += 1;
        }
        self.worst_ms = self.worst_ms.max(ms);
        if self.samples_ms.len() < TELEMETRY_WINDOW {
            self.samples_ms.push(ms);
        } else {
            self.samples_ms[self.cursor % TELEMETRY_WINDOW] = ms;
        }
        self.cursor = self.cursor.wrapping_add(1);
    }

    pub fn stats(&self) -> FrameStats {
        stats_of(&self.samples_ms)
    }
}

pub fn stats_of(samples: &[f32]) -> FrameStats {
    if samples.is_empty() {
        return FrameStats::default();
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let n = sorted.len();
    let pct = |p: usize| sorted[((n * p).div_ceil(100)).saturating_sub(1).min(n - 1)];
    let mean = sorted.iter().sum::<f32>() / n as f32;
    FrameStats { fps: if mean > 0.0 { 1000.0 / mean } else { 0.0 }, p50: pct(50), p95: pct(95), p99: pct(99), max: sorted[n - 1] }
}

pub fn record_frame_time(time: Res<Time<Real>>, mut telemetry: ResMut<FrameTelemetry>) {
    telemetry.record(time.delta_secs() * 1000.0);
}

// ---------------------------------------------------------------------------------------------
// Procedural glyphs (smooth 32x32 icons, 4x4 supersampled).

fn draw_glyph(g: Glyph) -> Image {
    const N: usize = 32;
    let mut px = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let mut acc = [0.0f32; 4];
            for sy in 0..4 {
                for sx in 0..4 {
                    let u = ((x as f32 + (sx as f32 + 0.5) / 4.0) / N as f32) * 2.0 - 1.0;
                    let v = ((y as f32 + (sy as f32 + 0.5) / 4.0) / N as f32) * 2.0 - 1.0;
                    if let Some(c) = glyph_color(g, u, v) {
                        let a = c[3];
                        acc[0] += c[0] * a;
                        acc[1] += c[1] * a;
                        acc[2] += c[2] * a;
                        acc[3] += a;
                    }
                }
            }
            let i = (y * N + x) * 4;
            if acc[3] > 0.0 {
                px[i] = (acc[0] / acc[3] * 255.0) as u8;
                px[i + 1] = (acc[1] / acc[3] * 255.0) as u8;
                px[i + 2] = (acc[2] / acc[3] * 255.0) as u8;
                px[i + 3] = (acc[3] / 16.0 * 255.0) as u8;
            }
        }
    }
    let mut img = make_pixel_art_image(N as u32, N as u32, px);
    img.sampler = bevy::image::ImageSampler::linear();
    img
}

fn rgb(hex: u32) -> [f32; 4] {
    [((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0, 1.0]
}

fn circle(u: f32, v: f32, cx: f32, cy: f32, r: f32) -> bool {
    (u - cx).powi(2) + (v - cy).powi(2) <= r * r
}

fn seg_dist(u: f32, v: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (px, py) = (u - a.0, v - a.1);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((px - dx * t).powi(2) + (py - dy * t).powi(2)).sqrt()
}

fn heart(u: f32, v: f32) -> f32 {
    let x = u * 1.18;
    let y = -v * 1.18 + 0.28;
    (x * x + y * y - 1.0).powi(3) - x * x * y * y * y
}

fn glyph_color(g: Glyph, u: f32, v: f32) -> Option<[f32; 4]> {
    match g {
        Glyph::Heart => (heart(u, v) <= 0.0).then(|| if circle(u, v, -0.38, -0.38, 0.17) { rgb(0xFFC7D2) } else { rgb(0xE8445A) }),
        Glyph::HeartEmpty => {
            let h = heart(u, v);
            if h > 0.0 {
                None
            } else if heart(u * 1.32, v * 1.32 + 0.06) <= 0.0 {
                Some([1.0, 0.93, 0.93, 0.55])
            } else {
                Some(rgb(0xC9A9AE))
            }
        }
        Glyph::Coin => {
            if !circle(u, v, 0.0, 0.0, 0.92) {
                None
            } else if !circle(u, v, 0.0, 0.0, 0.70) {
                Some(rgb(0xD99A1E))
            } else if (u.abs() < 0.14 && v.abs() < 0.42) || circle(u, v, -0.25, -0.3, 0.16) {
                Some(rgb(0xFFF1A8))
            } else {
                Some(rgb(0xF7C83C))
            }
        }
        Glyph::Star => {
            let a = v.atan2(u) + std::f32::consts::FRAC_PI_2;
            let k = (a * 5.0 / std::f32::consts::TAU).fract();
            let r = 0.42 + 0.52 * (1.0 - (k - 0.5).abs() * 2.0).powf(2.2);
            ((u * u + v * v).sqrt() <= r).then(|| rgb(0xFFD447))
        }
        Glyph::Bolt => {
            let pts = [(0.25, -0.95), (-0.55, 0.12), (-0.02, 0.12), (-0.25, 0.95), (0.58, -0.18), (0.05, -0.18)];
            point_in_poly(u, v, &pts).then(|| rgb(0xFFCF3A))
        }
        Glyph::Drop => {
            let inside = circle(u, v, 0.0, 0.25, 0.62) || (v < 0.25 && v > -0.95 && u.abs() < (v + 0.95) * 0.5);
            inside.then(|| if circle(u, v, -0.22, 0.18, 0.15) { rgb(0xDDF4FF) } else { rgb(0x3FA2E8) })
        }
        Glyph::Spring => {
            for i in 0..5 {
                let a = i as f32 * std::f32::consts::TAU / 5.0 - 1.57;
                if circle(u, v, a.cos() * 0.48, a.sin() * 0.48, 0.38) && !circle(u, v, 0.0, 0.0, 0.22) {
                    return Some(rgb(0xF59AC0));
                }
            }
            circle(u, v, 0.0, 0.0, 0.26).then(|| rgb(0xFFD35A))
        }
        Glyph::Summer | Glyph::Sun => {
            if circle(u, v, 0.0, 0.0, 0.48) {
                return Some(rgb(0xFFC93C));
            }
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                if seg_dist(u, v, (a.cos() * 0.64, a.sin() * 0.64), (a.cos() * 0.92, a.sin() * 0.92)) < 0.09 {
                    return Some(rgb(0xFFA928));
                }
            }
            None
        }
        Glyph::Autumn => {
            let (x, y) = ((u + v) * std::f32::consts::FRAC_1_SQRT_2, (v - u) * std::f32::consts::FRAC_1_SQRT_2);
            if (x / 0.92).powi(2) + (y / 0.52).powi(2) <= 1.0 {
                return Some(if y.abs() < 0.05 { rgb(0x9A3E12) } else { rgb(0xE0722A) });
            }
            (seg_dist(u, v, (0.5, 0.5), (0.85, 0.85)) < 0.07).then(|| rgb(0x7A4A22))
        }
        Glyph::Winter => {
            for i in 0..3 {
                let a = i as f32 * std::f32::consts::PI / 3.0;
                let (c, s) = (a.cos(), a.sin());
                if seg_dist(u, v, (-c * 0.9, -s * 0.9), (c * 0.9, s * 0.9)) < 0.08 {
                    return Some(rgb(0x8FD0F5));
                }
                for sign in [-1.0f32, 1.0] {
                    let (bx, by) = (c * 0.55 * sign, s * 0.55 * sign);
                    for d in [0.6f32, -0.6] {
                        let (ca, sa) = ((a + d).cos() * sign, (a + d).sin() * sign);
                        if seg_dist(u, v, (bx, by), (bx + ca * 0.28, by + sa * 0.28)) < 0.06 {
                            return Some(rgb(0x8FD0F5));
                        }
                    }
                }
            }
            None
        }
        Glyph::Breeze => {
            for (cy, len) in [(-0.45f32, 0.8f32), (0.0, 1.0), (0.45, 0.65)] {
                let wave = cy + (u * 3.0).sin() * 0.08;
                if (v - wave).abs() < 0.08 && u > -0.9 && u < -0.9 + len * 1.6 {
                    return Some(rgb(0x7CC6A6));
                }
            }
            circle(u, v, 0.62, -0.5, 0.2).then(|| rgb(0xF59AC0))
        }
        Glyph::Rain => {
            if circle(u, v, -0.3, -0.2, 0.38) || circle(u, v, 0.2, -0.35, 0.45) || circle(u, v, 0.55, -0.05, 0.3) || (v > -0.2 && v < 0.12 && u > -0.65 && u < 0.8) {
                return Some(rgb(0xB9C6D6));
            }
            for x0 in [-0.45f32, 0.05, 0.5] {
                if seg_dist(u, v, (x0, 0.35), (x0 - 0.12, 0.85)) < 0.07 {
                    return Some(rgb(0x4C9BE0));
                }
            }
            None
        }
        Glyph::Lock => {
            if u.abs() < 0.62 && v > -0.1 && v < 0.85 {
                return Some(if circle(u, v, 0.0, 0.32, 0.13) { rgb(0x5B4632) } else { rgb(0xC99A42) });
            }
            let d = (u * u + (v + 0.12).powi(2)).sqrt();
            (v < -0.05 && d > 0.3 && d < 0.48).then(|| rgb(0x8E8A84))
        }
        Glyph::Pin => {
            let inside = circle(u, v, 0.0, -0.3, 0.52) || (v > -0.3 && v < 0.92 && u.abs() < (0.92 - v) * 0.42);
            inside.then(|| if circle(u, v, 0.0, -0.3, 0.2) { rgb(0xFFF2E0) } else { rgb(0xE0533D) })
        }
        Glyph::Clock => {
            if !circle(u, v, 0.0, 0.0, 0.9) {
                None
            } else if !circle(u, v, 0.0, 0.0, 0.72) {
                Some(rgb(0xC9925A))
            } else if seg_dist(u, v, (0.0, 0.0), (0.0, -0.5)) < 0.08 || seg_dist(u, v, (0.0, 0.0), (0.38, 0.0)) < 0.08 {
                Some(rgb(0x5B4632))
            } else {
                Some(rgb(0xFFF6E6))
            }
        }
        Glyph::Check => (seg_dist(u, v, (-0.6, 0.0), (-0.15, 0.5)) < 0.14 || seg_dist(u, v, (-0.15, 0.5), (0.65, -0.55)) < 0.14).then(|| rgb(0x3E9B4B)),
    }
}

fn point_in_poly(x: f32, y: f32, pts: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_strips_emoji_but_keeps_portuguese() {
        assert_eq!(clean("✨ Enxada aprimorada para Cobre!"), "Enxada aprimorada para Cobre!");
        assert_eq!(clean("Coração • Ação — Pão"), "Coração • Ação — Pão");
        assert_eq!(clean("🌅 Novo dia\n💾 Salvo"), "Novo dia\nSalvo");
    }

    #[test]
    fn stats_keep_every_sample() {
        let mut t = FrameTelemetry::default();
        for _ in 0..98 {
            t.record(8.0);
        }
        t.record(250.0);
        t.record(40.0);
        let s = t.stats();
        assert_eq!(s.max, 250.0, "long frames are never discarded");
        assert_eq!(s.p50, 8.0);
        assert_eq!(s.p99, 40.0);
        assert_eq!(t.stutters_50ms, 1);
    }
}
