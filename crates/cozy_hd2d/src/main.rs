//! Fazendinha Vale Verde — Cozy HD-2D (Rust + Bevy 0.20 + WESL/WGSL).
//!
//! The whole game runs on the shared `fazendinha_wasm::world::Game` simulation; this crate only
//! renders it in HD-2D, routes input to it and stores its `FAZ1` saves. Native on Windows and in
//! the browser through WebAssembly + WebGPU.
//!
//! Start-up always shows the title screen with the three save slots. Developer shortcuts need
//! `--dev` (or `?dev=1`); the curated demo farm needs `--showcase` (or `?showcase=1`).

mod actors;
mod ambience;
mod animator;
mod audio;
mod coords;
mod journey;
mod lighting;
mod materials;
mod meshes;
mod persistence;
mod pixelart;
mod recorder;
mod scene;
mod showcase;
mod sim;
mod ui;
mod warmup;

use std::path::PathBuf;

use bevy::{
    prelude::*,
    window::{PresentMode, WindowResolution},
};

use crate::{
    actors::{
        setup_actors, sync_animals, sync_coop_eggs, sync_critters, sync_fishing, sync_meadow, sync_mine_props, sync_npcs, sync_placed, sync_player, sync_plots, sync_reticle, sync_splat, sync_weather,
        update_camera, DynamicSync,
    },
    animator::{animate_player, setup_animator, update_fx_particles, ImpactGate, PlayerAnim},
    audio::{update_audio, AudioState},
    journey::{drive_journey, Journey},
    lighting::{spawn_lighting, update_lighting, LightingState},
    materials::{create_shared_materials, CozyMaterialsPlugin, GraphicsProfile, WaterMaterial, WindMaterial},
    persistence::SaveStore,
    scene::{animate_scene_fx, manage_scene, ActiveScene, SceneCache},
    showcase::{automation_store, create_showcase_game, drive_automation, soak_probe, Automation},
    sim::{gameplay_input, step_simulation, update_hover, DevMode, Hover, Screen, SimResource, UiState},
    warmup::{drive_warmup, WarmUp, WarmUpPlugin},
    ui::{
        hud::{update_fishing_widget, update_hud},
        record_frame_time,
        screens::{apply_actions, autosave_system, import_picked_saves, menu_keys, refresh_overlay, save_on_close, Autosave, MenuState},
        setup_ui, ui_pointer_system, ui_scale_system, ui_scroll_system, FrameTelemetry, PendingActions, TouchGesture,
    },
};
use fazendinha_wasm::world::Game;

#[derive(Clone)]
struct LaunchArgs {
    profile: GraphicsProfile,
    width: u32,
    height: u32,
    vsync: bool,
    show_perf: bool,
    dev: bool,
    showcase: bool,
    save_dir: Option<PathBuf>,
    capture_dir: Option<PathBuf>,
    benchmark_out: Option<PathBuf>,
    journey_dir: Option<PathBuf>,
    browser_bench: bool,
    bench_seconds: f32,
    /// Leak soak: only the map-transition phase (mine floors included) for this many seconds.
    soak_seconds: Option<f32>,
    /// Shader warm-up behind a loading panel at start-up (`--no-warmup` / `?warmup=0` skip it).
    warmup: bool,
    /// Writes the pixel-art review sheets into this folder and exits (`--sprite-sheet <dir>`).
    sprite_sheet: Option<PathBuf>,
    /// Records the review videos' frames into this folder and exits (`--record <dir>`).
    record_dir: Option<PathBuf>,
}

impl Default for LaunchArgs {
    fn default() -> Self {
        Self {
            profile: GraphicsProfile::default_for_platform(),
            width: 1600,
            height: 900,
            vsync: true,
            show_perf: false,
            dev: false,
            showcase: false,
            save_dir: None,
            capture_dir: None,
            benchmark_out: None,
            journey_dir: None,
            browser_bench: false,
            bench_seconds: 8.0,
            soak_seconds: None,
            warmup: true,
            sprite_sheet: None,
            record_dir: None,
        }
    }
}

fn parse_launch_args() -> LaunchArgs {
    let mut cfg = LaunchArgs::default();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let args: Vec<String> = std::env::args().collect();
        let mut i = 1;
        while i < args.len() {
            let next = args.get(i + 1).cloned();
            match (args[i].as_str(), next) {
                ("--profile", Some(v)) => {
                    cfg.profile = if v.eq_ignore_ascii_case("web") { GraphicsProfile::Web } else { GraphicsProfile::Desktop };
                    i += 1;
                }
                ("--width", Some(v)) => {
                    cfg.width = v.parse().unwrap_or(cfg.width);
                    i += 1;
                }
                ("--height", Some(v)) => {
                    cfg.height = v.parse().unwrap_or(cfg.height);
                    i += 1;
                }
                ("--vsync", Some(v)) => {
                    cfg.vsync = !matches!(v.as_str(), "off" | "false" | "0");
                    i += 1;
                }
                ("--save-dir", Some(v)) => {
                    cfg.save_dir = Some(PathBuf::from(v));
                    i += 1;
                }
                ("--capture", Some(v)) | ("--capture-showcase", Some(v)) => {
                    cfg.capture_dir = Some(PathBuf::from(v));
                    i += 1;
                }
                ("--benchmark", Some(v)) => {
                    cfg.benchmark_out = Some(PathBuf::from(v));
                    cfg.vsync = false;
                    i += 1;
                }
                ("--journey", Some(v)) => {
                    cfg.journey_dir = Some(PathBuf::from(v));
                    i += 1;
                }
                ("--soak-seconds", Some(v)) => {
                    cfg.soak_seconds = v.parse().ok();
                    i += 1;
                }
                ("--bench-seconds", Some(v)) => {
                    cfg.bench_seconds = v.parse().unwrap_or(cfg.bench_seconds);
                    i += 1;
                }
                ("--sprite-sheet", Some(v)) => {
                    cfg.sprite_sheet = Some(PathBuf::from(v));
                    i += 1;
                }
                ("--show-perf", _) => cfg.show_perf = true,
                ("--no-warmup", _) => cfg.warmup = false,
                ("--record", Some(v)) => {
                    cfg.record_dir = Some(PathBuf::from(v));
                    i += 1;
                }
                ("--dev", _) => cfg.dev = true,
                ("--showcase", _) => cfg.showcase = true,
                _ => {}
            }
            i += 1;
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(search) = web_sys::window().and_then(|w| w.location().search().ok()) {
            let has = |k: &str| search.trim_start_matches('?').split('&').any(|p| p == k);
            if has("profile=desktop") {
                cfg.profile = GraphicsProfile::Desktop;
            }
            cfg.show_perf = has("perf=1");
            cfg.dev = has("dev=1");
            cfg.showcase = has("showcase=1");
            cfg.browser_bench = has("bench=1");
            cfg.warmup = !has("warmup=0");
        }
    }
    cfg
}

fn main() {
    let launch = parse_launch_args();
    if let Some(dir) = &launch.sprite_sheet {
        match pixelart::export_sheets(dir) {
            Ok(files) => println!("sprite sheets: {} files in {}", files.len(), dir.display()),
            Err(e) => eprintln!("sprite sheets failed: {e}"),
        }
        return;
    }
    let automated = launch.capture_dir.is_some() || launch.benchmark_out.is_some() || launch.browser_bench || launch.record_dir.is_some();

    let mut window = Window {
        title: "Fazendinha Vale Verde — Cozy HD-2D".to_string(),
        resolution: WindowResolution::new(launch.width, launch.height),
        present_mode: if launch.vsync { PresentMode::AutoVsync } else { PresentMode::AutoNoVsync },
        fit_canvas_to_parent: true,
        prevent_default_event_handling: true,
        ..Default::default()
    };
    #[cfg(target_arch = "wasm32")]
    {
        window.canvas = Some("#bevy-canvas".to_string());
    }
    #[cfg(not(target_arch = "wasm32"))]
    if automated || launch.journey_dir.is_some() {
        // Captures and benchmarks render at exactly the requested physical size.
        window.resolution.set_scale_factor_override(Some(1.0));
    }

    // The journey plays on its own throw-away folder; automation and the showcase stay in memory.
    let store = if let Some(dir) = &launch.journey_dir {
        SaveStore::open(Some(dir.join("saves")))
    } else if automated || launch.showcase {
        automation_store()
    } else {
        SaveStore::open(launch.save_dir.clone())
    };
    let mut ui_state = UiState::default();
    let game = if launch.showcase || automated {
        ui_state.screen = Screen::Playing;
        create_showcase_game()
    } else {
        // Title screen over a quiet, fresh farm (never auto-loads or modifies a save).
        Game::new()
    };
    let mut store = store;
    if launch.showcase || automated {
        if let Some(id) = store.slots()[0].as_ref().map(|s| s.profile.id.clone()) {
            let _ = store.select(&id);
        }
    }
    let telemetry = FrameTelemetry { show_overlay: launch.show_perf, ..Default::default() };

    let mut app = App::new();
    if launch.record_dir.is_some() {
        // Every frame of a recording is exactly 1/30 s of game time.
        app.insert_resource(recorder::time_step());
    }
    app
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(window),
                // The journey drives the game with synthetic touches; Bevy UI prefers the OS
                // cursor's position over a touch, so a real mouse resting over the window would
                // steal every tap. Let mouse events fall through the window while it runs.
                primary_cursor_options: Some(bevy::window::CursorOptions { hit_test: launch.journey_dir.is_none(), ..Default::default() }),
                ..Default::default()
            }),
            CozyMaterialsPlugin,
            WarmUpPlugin,
        ))
        .insert_resource(WarmUp::new(launch.warmup))
        .insert_resource(launch.profile)
        .insert_resource(SimResource { game, epoch: 0, clock_frozen: false, scripted_mask: 0, pose_override: None })
        .insert_resource(ui_state)
        .insert_resource(DevMode(launch.dev))
        .insert_resource(store)
        .insert_resource(Autosave { enabled: !automated, ..Default::default() })
        .insert_resource(telemetry)
        .insert_resource(Journey::new(launch.journey_dir.clone(), (launch.width, launch.height)))
        .insert_resource(recorder::Recorder::new(launch.record_dir.clone()))
        .insert_resource(Automation::new(launch.capture_dir.clone(), launch.benchmark_out.clone(), launch.browser_bench, launch.bench_seconds, (launch.width, launch.height), launch.soak_seconds))
        .init_resource::<Hover>()
        .init_resource::<MenuState>()
        .init_resource::<PendingActions>()
        .init_resource::<TouchGesture>()
        .init_resource::<ActiveScene>()
        .init_resource::<SceneCache>()
        .init_resource::<DynamicSync>()
        .init_resource::<LightingState>()
        .init_resource::<AudioState>()
        .init_resource::<PlayerAnim>()
        .init_resource::<ImpactGate>()
        .init_resource::<sim::HeldCommands>()
        .init_resource::<ambience::AmbienceState>()
        .add_systems(Startup, (setup_materials, setup_actors, setup_animator, ambience::setup_ambience, setup_ui).chain())
        .add_systems(
            Update,
            (
                (drive_warmup, record_frame_time, ui_scale_system, ui_pointer_system, ui_scroll_system, menu_keys, apply_actions, import_picked_saves).chain(),
                (recorder::drive_recorder, update_hover, gameplay_input, step_simulation, autosave_system, save_on_close).chain(),
                manage_scene,
                (sync_player, animate_player, update_fx_particles, sync_reticle, sync_npcs, sync_animals, sync_plots, sync_splat, sync_placed, sync_coop_eggs, sync_mine_props, sync_meadow, sync_critters, sync_fishing, sync_weather).chain(),
                (update_camera, animate_scene_fx, update_lighting, ambience::update_ambience, update_audio).chain(),
                (update_hud, update_fishing_widget, refresh_overlay, soak_probe, drive_automation, drive_journey, recorder::capture_recorder).chain(),
            )
                .chain(),
        )
        .run();
}

fn setup_materials(
    mut commands: Commands,
    profile: Res<GraphicsProfile>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut water_mats: ResMut<Assets<WaterMaterial>>,
    mut wind_mats: ResMut<Assets<WindMaterial>>,
) {
    let shared = create_shared_materials(&mut images, &mut std_mats, &mut water_mats, &mut wind_mats);
    spawn_lighting(&mut commands, *profile);
    commands.insert_resource(shared);
}

#[cfg(target_arch = "wasm32")]
mod wasm_bridge {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub fn hd2d_version() -> String {
        format!("fazendinha-cozy-hd2d-{}", env!("CARGO_PKG_VERSION"))
    }

    /// Writes the farm's latest state; the page calls it on `pagehide` and when the tab is hidden.
    #[wasm_bindgen]
    pub fn hd2d_flush_exit_save() -> bool {
        crate::persistence::flush_staged_exit_save()
    }

    /// True once the shader warm-up is over (the page keeps its loading card up until then).
    #[wasm_bindgen]
    pub fn hd2d_ready() -> bool {
        crate::warmup::READY.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Warm-up progress for the page's loading card, as "looks done/looks in all".
    #[wasm_bindgen]
    pub fn hd2d_loading_progress() -> String {
        use std::sync::atomic::Ordering::Relaxed;
        format!("{}/{}", crate::warmup::PROGRESS.0.load(Relaxed), crate::warmup::PROGRESS.1.load(Relaxed))
    }

    /// The warm-up report (JSON; empty until it finishes).
    #[wasm_bindgen]
    pub fn hd2d_warmup_json() -> String {
        crate::warmup::REPORT.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Benchmark result of `?bench=1` (empty until it finishes).
    #[wasm_bindgen]
    pub fn hd2d_bench_json() -> String {
        crate::showcase::BENCH_JSON.lock().map(|s| s.clone()).unwrap_or_default()
    }
}
