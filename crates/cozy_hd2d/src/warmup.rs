//! Shader warm-up behind the loading screen (OPEN-05).
//!
//! The renderer compiles a pipeline the first time something is drawn with it. In the browser
//! (WebGPU) that happens on the frame itself, so the first frame of each new look stalled the
//! game: 2.1 s on the very first frame, and again on the first night, interior or mine biome. On
//! the desktop the compile runs in the background, but the first frames still hitched and
//! objects could pop in a frame late.
//!
//! At start-up the game now shows a loading panel and, behind it, visits those looks on a
//! throw-away demo farm (never a save) until the renderer reports nothing left to compile. Then
//! the real state comes back exactly as it was (the title over a fresh farm, or the automation's
//! demo) and play starts with the pipelines ready. Saves cannot be touched meanwhile: the screen
//! stays on the main menu, where autosave, the browser's exit save and close-save are all off.
//! `--no-warmup` (desktop) or `?warmup=0` (browser) skips it, to measure the difference.

use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};

use bevy::{
    platform::time::Instant,
    prelude::*,
    render::{render_resource::PipelineCache, Render, RenderApp, RenderSystems},
};
use fazendinha_wasm::{
    types::{MapId, Season, Weather},
    world::Game,
};

use crate::{
    actors::MainCamera,
    scene::SceneCache,
    showcase::{apply_step, create_showcase_game, step, Overlay, Step},
    sim::{Panel, Screen, SimResource, UiState},
    ui::{
        screens::{MenuPage, MenuState},
        FrameTelemetry,
    },
};

/// Frames each look is shown at least (the render world runs a frame or two behind).
const MIN_FRAMES: u32 = 5;
/// Frames in a row with nothing compiling and no new pipeline before moving on.
const STABLE_FRAMES: u32 = 3;
/// A look that keeps compiling longer than this moves on anyway (and is reported).
const STEP_TIMEOUT_S: f32 = 6.0;

/// Pipelines the renderer knows about and how many of them are still compiling, written by the
/// render world every frame.
#[derive(Resource, Clone, Default)]
pub struct PipelineBacklog {
    pub total: Arc<AtomicUsize>,
    pub waiting: Arc<AtomicUsize>,
}

fn count_pipelines(cache: Res<PipelineCache>, backlog: Res<PipelineBacklog>) {
    backlog.total.store(cache.pipelines().count(), Ordering::Relaxed);
    backlog.waiting.store(cache.waiting_pipelines().count(), Ordering::Relaxed);
}

pub struct WarmUpPlugin;

impl Plugin for WarmUpPlugin {
    fn build(&self, app: &mut App) {
        let backlog = PipelineBacklog::default();
        app.insert_resource(backlog.clone());
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.insert_resource(backlog).add_systems(Render, count_pipelines.in_set(RenderSystems::Cleanup));
        }
    }
}

/// True once the warm-up is over (the page hides its loading card then).
pub static READY: AtomicBool = AtomicBool::new(false);
/// Looks visited so far and how many there are.
pub static PROGRESS: (AtomicUsize, AtomicUsize) = (AtomicUsize::new(0), AtomicUsize::new(0));
/// The warm-up report (JSON), for the benchmark and the page.
pub static REPORT: Mutex<String> = Mutex::new(String::new());

/// The looks visited: every map, day and night, rain (and snow), the four seasons, fishing, the
/// zoomed-out farm and the four mine biomes.
pub fn warmup_steps() -> Vec<Step> {
    use MapId::*;
    vec![
        step("farm_day", Farm, (12.5, 12.4), 600.0),
        step("farm_night", Farm, (12.5, 12.4), 1260.0),
        step("farm_rain", Farm, (12.5, 12.4), 660.0).weather(Weather::Rainy),
        step("farm_rain_night", Farm, (12.5, 12.4), 1260.0).weather(Weather::Rainy),
        step("farm_breeze", Farm, (31.5, 10.0), 750.0).weather(Weather::Breezy),
        step("farm_pond_fishing", Farm, (9.2, 24.8), 630.0).overlay(Overlay::Fishing).dir(2),
        step("farm_zoomed_out", Farm, (20.0, 14.0), 720.0).zoom(19.0),
        step("town_day", Town, (20.5, 16.5), 720.0),
        step("town_night", Town, (21.0, 16.0), 1250.0),
        step("town_rain", Town, (20.5, 16.5), 700.0).weather(Weather::Rainy),
        step("mountain_day", Mountain, (18.0, 13.0), 700.0),
        step("mountain_night", Mountain, (25.5, 12.8), 1250.0),
        step("farmhouse_day", Farmhouse, (8.0, 8.5), 600.0).dir(1),
        step("farmhouse_night", Farmhouse, (8.0, 8.5), 1260.0).dir(1),
        step("general_store", GeneralStore, (8.0, 7.5), 640.0).dir(1),
        step("ranch_shop", RanchShop, (8.0, 7.5), 640.0).dir(1),
        step("blacksmith", Blacksmith, (8.0, 7.5), 640.0).dir(1),
        step("tavern_evening", Tavern, (8.0, 7.5), 1150.0).dir(1),
        step("barn", Barn, (8.0, 8.0), 640.0).dir(1),
        step("coop", Coop, (8.0, 8.0), 640.0).dir(1),
        step("mine_moss", Mine, (0.0, 0.0), 700.0).mine(1),
        step("mine_amber", Mine, (0.0, 0.0), 700.0).mine(30),
        step("mine_blue", Mine, (0.0, 0.0), 700.0).mine(60),
        step("mine_heart", Mine, (0.0, 0.0), 700.0).mine(90),
        step("farm_summer", Farm, (12.5, 12.0), 720.0).season(Season::Verao),
        step("farm_autumn", Farm, (12.5, 12.0), 720.0).season(Season::Outono),
        step("farm_winter", Farm, (12.5, 12.0), 720.0).season(Season::Inverno),
        step("farm_winter_snow_night", Farm, (12.5, 12.0), 1260.0).season(Season::Inverno).weather(Weather::Rainy),
    ]
}

/// The state put aside while the warm-up shows its looks.
struct Saved {
    game: Game,
    screen: Screen,
    hud: bool,
    panel: Option<Panel>,
    page: MenuPage,
    zoom: f32,
    clock_frozen: bool,
}

#[derive(Resource)]
pub struct WarmUp {
    enabled: bool,
    pub done: bool,
    steps: Vec<Step>,
    index: usize,
    frames: u32,
    stable: u32,
    last_total: usize,
    step_total: usize,
    step_started: Option<Instant>,
    started: Option<Instant>,
    first_total: usize,
    saved: Option<Saved>,
    /// (look, milliseconds, pipelines it added, timed out)
    log: Vec<(&'static str, f32, usize, bool)>,
}

impl WarmUp {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            done: false,
            steps: if enabled { warmup_steps() } else { Vec::new() },
            index: 0,
            frames: 0,
            stable: 0,
            last_total: 0,
            step_total: 0,
            step_started: None,
            started: None,
            first_total: 0,
            saved: None,
            log: Vec::new(),
        }
    }
}

fn show_step(warm: &mut WarmUp, sim: &mut SimResource, ui: &mut UiState, menu: &mut MenuState, cam: &mut MainCamera, now: Instant) {
    let s = warm.steps[warm.index].clone();
    apply_step(&s, sim, ui, menu, cam);
    // The main menu keeps every save path off and hides the HUD; the loading panel covers it.
    ui.screen = Screen::MainMenu;
    ui.panel = None;
    ui.hud_visible = false;
    ui.loading = Some((warm.index as u16, warm.steps.len() as u16));
    PROGRESS.0.store(warm.index, Ordering::Relaxed);
    PROGRESS.1.store(warm.steps.len(), Ordering::Relaxed);
    warm.frames = 0;
    warm.stable = 0;
    warm.step_total = warm.last_total;
    warm.step_started = Some(now);
}

/// Runs the warm-up, one look at a time, then puts the real state back.
#[allow(clippy::too_many_arguments)]
pub fn drive_warmup(
    mut warm: ResMut<WarmUp>,
    backlog: Res<PipelineBacklog>,
    mut sim: ResMut<SimResource>,
    mut ui: ResMut<UiState>,
    mut menu: ResMut<MenuState>,
    mut cache: ResMut<SceneCache>,
    mut telemetry: ResMut<FrameTelemetry>,
    mut cam_q: Query<&mut MainCamera>,
) {
    if warm.done {
        return;
    }
    if !warm.enabled {
        warm.done = true;
        READY.store(true, Ordering::Relaxed);
        if let Ok(mut r) = REPORT.lock() {
            *r = "{\"enabled\":false}".into();
        }
        return;
    }
    let Ok(mut cam) = cam_q.single_mut() else { return };
    let now = Instant::now();
    let total = backlog.total.load(Ordering::Relaxed);
    let waiting = backlog.waiting.load(Ordering::Relaxed);
    let warm = &mut *warm;
    let Some(_) = warm.saved else {
        // First frame: put the real state aside and show the first look on a demo farm.
        warm.saved = Some(Saved {
            game: std::mem::replace(&mut sim.game, create_showcase_game()),
            screen: ui.screen,
            hud: ui.hud_visible,
            panel: ui.panel,
            page: menu.page,
            zoom: cam.viewport_height,
            clock_frozen: sim.clock_frozen,
        });
        warm.started = Some(now);
        warm.first_total = total;
        warm.last_total = total;
        show_step(warm, &mut sim, &mut ui, &mut menu, &mut cam, now);
        return;
    };

    warm.frames += 1;
    if total != warm.last_total || waiting > 0 {
        warm.stable = 0;
        warm.last_total = total;
    } else {
        warm.stable += 1;
    }
    let elapsed = warm.step_started.map_or(0.0, |t| now.duration_since(t).as_secs_f32());
    let timed_out = elapsed > STEP_TIMEOUT_S;
    if !(warm.frames >= MIN_FRAMES && warm.stable >= STABLE_FRAMES) && !timed_out {
        return;
    }
    let name = warm.steps[warm.index].name;
    let added = warm.last_total.saturating_sub(warm.step_total);
    warm.log.push((name, elapsed * 1000.0, added, timed_out));
    if timed_out {
        warn!("warm-up: {name} still compiling after {STEP_TIMEOUT_S} s ({waiting} pipelines waiting)");
    }
    warm.index += 1;
    if warm.index < warm.steps.len() {
        show_step(warm, &mut sim, &mut ui, &mut menu, &mut cam, now);
        return;
    }

    // Done: the real state comes back exactly as it was; its scene is rebuilt from scratch.
    let saved = warm.saved.take().expect("saved on the first frame");
    sim.game = saved.game;
    sim.epoch += 1;
    sim.clock_frozen = saved.clock_frozen;
    ui.screen = saved.screen;
    ui.hud_visible = saved.hud;
    ui.panel = saved.panel;
    ui.loading = None;
    menu.page = saved.page;
    cam.viewport_height = saved.zoom;
    let seconds = warm.started.map_or(0.0, |t| now.duration_since(t).as_secs_f32());
    let builds = cache.build_log.len();
    cache.build_log.clear();
    let frames = telemetry.total_frames;
    let (worst, stutters) = (telemetry.worst_ms, telemetry.stutters_50ms);
    telemetry.mark();
    let looks: Vec<String> = warm.log.iter().map(|(n, ms, added, t)| format!("{{\"look\":\"{n}\",\"ms\":{ms:.0},\"new_pipelines\":{added},\"timed_out\":{t}}}")).collect();
    let json = format!(
        "{{\"enabled\":true,\"seconds\":{seconds:.2},\"frames\":{frames},\"worst_frame_ms\":{worst:.1},\"frames_over_50ms\":{stutters},\"pipelines_before\":{},\"pipelines_after\":{},\"scene_builds\":{builds},\"looks\":[{}]}}",
        warm.first_total,
        warm.last_total,
        looks.join(",")
    );
    info!("warm-up finished in {seconds:.2} s: {} pipelines, {frames} frames, worst {worst:.1} ms", warm.last_total);
    if let Ok(mut r) = REPORT.lock() {
        *r = json;
    }
    PROGRESS.0.store(warm.steps.len(), Ordering::Relaxed);
    warm.done = true;
    READY.store(true, Ordering::Relaxed);
}
