//! Bridge between player input and the authoritative `Game` simulation.
//!
//! Input is consumed in layers: menus and panels first (the UI systems run before this and set
//! [`UiState::cursor_over_ui`] / [`UiState::click_consumed`]), then simulation modals (shop,
//! dialogue, kitchen, morning summary), then the world. World clicks only act on the tile under
//! the cursor when it is within reach; the reticle shows exactly that tile.

use bevy::{
    input::mouse::MouseWheel,
    prelude::*,
    window::{PrimaryWindow, WindowFocused},
};
use fazendinha_wasm::{
    types::HOTBAR_SIZE,
    world::Game,
};

use crate::{
    actors::MainCamera,
    coords::{world_to_sim, world_to_tile},
};

#[derive(Resource)]
pub struct SimResource {
    pub game: Game,
    /// Bumped whenever `game` is replaced (new game, load): the scene is rebuilt from scratch.
    pub epoch: u32,
    /// Dev-only clock freeze (`P` with `--dev`); also used by the capture tour.
    pub clock_frozen: bool,
    /// Movement injected by the benchmark (same bits as `Game::input_mask`).
    pub scripted_mask: u8,
    /// Capture tour only: a frozen player action `(held item, progress 0..1)` for close-ups.
    pub pose_override: Option<(u16, f32)>,
}

/// Developer shortcuts (time presets, instant sleep, clock freeze) only exist with `--dev`
/// (or `?dev=1` in the browser); normal play never sees them.
#[derive(Resource, Default, Clone, Copy)]
pub struct DevMode(pub bool);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// Title screen with save slots.
    MainMenu,
    Playing,
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel {
    Bag,
    Skills,
    Decor,
    Kitchen,
    Residents,
    Atlas,
    MineLift,
}

#[derive(Resource)]
pub struct UiState {
    pub screen: Screen,
    pub panel: Option<Panel>,
    /// Set by the UI layer each frame when the pointer is over an interactive UI node.
    pub cursor_over_ui: bool,
    /// Set by the UI layer when it handled this frame's click.
    pub click_consumed: bool,
    /// The last input came from the mouse (reticle follows the cursor) or keyboard (front tile).
    pub mouse_mode: bool,
    pub hud_visible: bool,
    pub muted: bool,
    pub volume: f32,
    /// Confirmation prompt (e.g. delete a save); blocks everything below it.
    pub confirm: Option<crate::ui::Confirm>,
    pub reel_mouse: bool,
    pub reel_key: bool,
    /// Escape was already handled this frame by the menus.
    pub esc_consumed: bool,
    /// Shader warm-up in progress (looks done, looks in all): the loading panel is up.
    pub loading: Option<(u16, u16)>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            screen: Screen::MainMenu,
            panel: None,
            cursor_over_ui: false,
            click_consumed: false,
            mouse_mode: true,
            hud_visible: true,
            muted: false,
            volume: 0.8,
            confirm: None,
            reel_mouse: false,
            reel_key: false,
            esc_consumed: false,
            loading: None,
        }
    }
}

impl UiState {
    /// True when world clicks and the reticle are active.
    pub fn accepts_world_input(&self) -> bool {
        self.screen == Screen::Playing && self.panel.is_none() && self.confirm.is_none()
    }

    pub fn accepts_world_keys(&self) -> bool {
        self.accepts_world_input()
    }
}

/// The tile the next action will affect, as shown by the reticle.
#[derive(Resource, Default)]
pub struct Hover {
    pub tile: Option<(i32, i32)>,
    /// Ground point under the cursor (sim pixels), if the cursor is over the world.
    pub cursor_sim: Option<(f32, f32)>,
    pub in_reach: bool,
}

/// Projects the cursor onto the walkable ground (`Y = 0`) and decides the target tile.
pub fn update_hover(
    windows: Query<&Window, With<PrimaryWindow>>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut cursor_moved: MessageReader<CursorMoved>,
    keys: Res<ButtonInput<KeyCode>>,
    touches: Res<Touches>,
    mut ui: ResMut<UiState>,
    mut sim: ResMut<SimResource>,
    mut hover: ResMut<Hover>,
) {
    if cursor_moved.read().count() > 0 || touches.any_just_pressed() {
        ui.mouse_mode = true;
    }
    let movement = [KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD, KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight, KeyCode::Space];
    if keys.any_just_pressed(movement) {
        ui.mouse_mode = false;
    }
    hover.cursor_sim = None;
    let game = &mut sim.game;
    if let (Ok(window), Ok((camera, cam_tf))) = (windows.single(), cam_q.single()) {
        // The finger on touch screens, else the mouse cursor (the same pointer path for both).
        // A finger wins: on a touch laptop the idle mouse cursor may rest over the window.
        if let Some(pos) = touches.first_pressed_position().or_else(|| window.cursor_position()) {
            if let Ok(ray) = camera.viewport_to_world(cam_tf, pos) {
                if let Some(d) = ray.intersect_plane(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y)) {
                    let hit = ray.get_point(d);
                    hover.cursor_sim = Some(world_to_sim(hit));
                }
            }
        }
    }
    let cursor_tile = hover.cursor_sim.map(|(x, y)| world_to_tile(crate::coords::sim_to_world(x, y)));
    let (w, h) = game.map_dims(game.map);
    let inside = |t: (i32, i32)| t.0 >= 0 && t.1 >= 0 && t.0 < w as i32 && t.1 < h as i32;
    if ui.mouse_mode && !ui.cursor_over_ui {
        if let Some(t) = cursor_tile.filter(|t| inside(*t)) {
            hover.tile = Some(t);
            hover.in_reach = game.click_target(t.0, t.1).is_some();
            game.hover_tx = t.0;
            game.hover_ty = t.1;
            return;
        }
    }
    let front = game.front_tile();
    hover.tile = if inside(front) { Some(front) } else { None };
    hover.in_reach = true;
    game.hover_tx = front.0;
    game.hover_ty = front.1;
}

/// Keyboard and mouse handling for gameplay (after the UI layer had its turn).
#[allow(clippy::too_many_arguments)]
pub fn gameplay_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    mut wheel: MessageReader<MouseWheel>,
    mut focus: MessageReader<WindowFocused>,
    dev: Res<DevMode>,
    hover: Res<Hover>,
    mut ui: ResMut<UiState>,
    mut sim: ResMut<SimResource>,
) {
    let lost_focus = focus.read().any(|f| !f.focused);
    // A tap is a left click; holding the finger reels like holding the button.
    let left_pressed = mouse.just_pressed(MouseButton::Left) || touches.any_just_pressed();
    let left_held = mouse.pressed(MouseButton::Left) || touches.iter().next().is_some();
    let scripted = sim.scripted_mask;
    let game = &mut sim.game;
    if lost_focus {
        // Never keep walking or reeling after the window loses focus.
        game.input_mask = 0;
        game.fishing.reel_hold = false;
        ui.reel_key = false;
        ui.reel_mouse = false;
        return;
    }
    if ui.screen != Screen::Playing {
        game.input_mask = 0;
        game.fishing.reel_hold = false;
        wheel.clear();
        return;
    }

    // Escape: confirm prompt > panel > simulation modal > pause menu.
    if keys.just_pressed(KeyCode::Escape) && !ui.esc_consumed {
        if ui.confirm.is_some() {
            ui.confirm = None;
        } else if ui.panel.is_some() {
            ui.panel = None;
        } else if game.modal_open() {
            game.close_modals();
        } else {
            ui.screen = Screen::Paused;
            game.input_mask = 0;
            return;
        }
    }
    if ui.confirm.is_some() {
        game.input_mask = 0;
        return;
    }

    // Panel hotkeys (same letters as the 2D game).
    for (key, panel) in [
        (KeyCode::KeyI, Panel::Bag),
        (KeyCode::KeyH, Panel::Skills),
        (KeyCode::KeyB, Panel::Decor),
        (KeyCode::KeyC, Panel::Kitchen),
        (KeyCode::KeyR, Panel::Residents),
        (KeyCode::KeyM, Panel::Atlas),
        (KeyCode::KeyG, Panel::MineLift),
    ] {
        if keys.just_pressed(key) {
            ui.panel = if ui.panel == Some(panel) { None } else { Some(panel) };
            game.close_modals();
        }
    }

    for (i, key) in [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9, KeyCode::Digit0].into_iter().enumerate() {
        if keys.just_pressed(key) {
            game.select_slot(i);
        }
    }
    if !ui.cursor_over_ui && ui.panel.is_none() && !game.modal_open() {
        for ev in wheel.read() {
            if ev.y > 0.05 {
                game.select_slot((game.selected_slot + HOTBAR_SIZE - 1) % HOTBAR_SIZE);
            } else if ev.y < -0.05 {
                game.select_slot((game.selected_slot + 1) % HOTBAR_SIZE);
            }
        }
    } else {
        wheel.clear();
    }

    if keys.just_pressed(KeyCode::KeyE) {
        if ui.panel.is_some() {
            ui.panel = None;
        } else {
            game.press_interact();
        }
    }

    // Fishing minigame: hold Space or the left button to reel.
    let reeling = game.fishing.mode == 3;
    if reeling {
        if keys.just_pressed(KeyCode::Space) {
            ui.reel_key = true;
        }
        if left_pressed && !ui.click_consumed {
            ui.reel_mouse = true;
        }
    }
    if !keys.pressed(KeyCode::Space) {
        ui.reel_key = false;
    }
    if !left_held {
        ui.reel_mouse = false;
    }
    game.fishing.reel_hold = reeling && (ui.reel_key || ui.reel_mouse);

    if keys.just_pressed(KeyCode::Space) && !reeling {
        if !game.morning_summary.is_empty() || game.active_dialogue_npc >= 0 {
            game.close_modals();
        } else if ui.panel.is_none() {
            game.press_action();
        }
    }

    let world = ui.panel.is_none() && !ui.cursor_over_ui && !ui.click_consumed && !game.modal_open();
    if world && !reeling {
        if left_pressed {
            ui.mouse_mode = true;
            if game.fishing.mode > 0 {
                // Hook the bite (or cancel an early pull) like the 2D game.
                let (fx, fy) = game.front_tile();
                game.use_active_item(fx, fy);
            } else if let Some((wx, wy)) = hover.cursor_sim {
                let tile = ((wx.floor() as i32) >> 4, (wy.floor() as i32) >> 4);
                if game.click_target(tile.0, tile.1).is_some() || character_under(game, wx, wy) {
                    game.click_world(wx, wy, false);
                }
                // Out of reach: the red reticle already says so; never act on another tile.
            }
        }
        if mouse.just_pressed(MouseButton::Right) {
            if let Some((wx, wy)) = hover.cursor_sim {
                game.click_world(wx, wy, true);
            } else {
                game.interact();
            }
        }
    }

    // Movement is blocked under panels and modals.
    let mut mask = 0u8;
    if ui.panel.is_none() && !game.modal_open() {
        if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
            mask |= 1;
        }
        if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
            mask |= 2;
        }
        if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
            mask |= 4;
        }
        if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
            mask |= 8;
        }
    }
    game.input_mask = mask | scripted;

    if dev.0 {
        dev_shortcuts(&keys, &mut sim);
    }
}

/// Mirrors `click_world`'s character priority so clicks on nearby NPCs/animals still work when
/// their tile is just outside tool reach.
fn character_under(game: &Game, wx: f32, wy: f32) -> bool {
    let npc = game.npcs.iter().any(|n| {
        n.map == game.map && (n.x - wx).abs() <= 14.0 && ((n.y - 6.0) - wy).abs() <= 18.0 && ((n.x - game.px).powi(2) + (n.y - game.py).powi(2)).sqrt() <= 48.0
    });
    let animal = game.animals.iter().any(|a| {
        let (ax, ay) = (a.x + 8.0, a.y + 8.0);
        a.map == game.map && ((ax - wx).powi(2) + (ay - wy).powi(2)).sqrt() <= 14.0 && ((ax - game.px).powi(2) + (ay - game.py).powi(2)).sqrt() <= 44.0
    });
    npc || animal
}

fn dev_shortcuts(keys: &ButtonInput<KeyCode>, sim: &mut SimResource) {
    let presets = [(KeyCode::F5, 375.0, "Amanhecer (06:15)"), (KeyCode::F6, 750.0, "Meio-dia (12:30)"), (KeyCode::F7, 1065.0, "Entardecer (17:45)"), (KeyCode::F8, 1260.0, "Noite (21:00)")];
    for (k, minutes, label) in presets {
        if keys.just_pressed(k) {
            sim.game.minutes = minutes;
            sim.game.show_toast(&format!("[dev] Iluminação: {label}"));
        }
    }
    if keys.just_pressed(KeyCode::KeyP) {
        sim.clock_frozen = !sim.clock_frozen;
        sim.game.show_toast(if sim.clock_frozen { "[dev] Relógio pausado" } else { "[dev] Relógio retomado" });
    }
    if keys.just_pressed(KeyCode::KeyN) {
        sim.game.sleep_now();
    }
    if keys.just_pressed(KeyCode::F9) {
        sim.game.season = fazendinha_wasm::types::Season::from_u8(sim.game.season as u8 + 1);
        sim.game.show_toast(&format!("[dev] Estação: {}", sim.game.season.name()));
    }
    if keys.just_pressed(KeyCode::F10) {
        sim.game.weather = fazendinha_wasm::types::Weather::from_u8(sim.game.weather as u8 + 1);
        sim.game.show_toast(&format!("[dev] Clima: {}", sim.game.weather.name()));
    }
}

/// Advances the simulation while playing. Menus and the pause screen freeze it; modals are left
/// to the simulation (it freezes its own clock while they are open).
pub fn step_simulation(time: Res<Time>, ui: Res<UiState>, mut sim: ResMut<SimResource>) {
    if ui.screen != Screen::Playing {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    let minutes = sim.game.minutes;
    let (day, season) = (sim.game.day, sim.game.season);
    sim.game.tick(dt);
    if sim.clock_frozen && sim.game.day == day && sim.game.season == season {
        sim.game.minutes = minutes;
    }
}

