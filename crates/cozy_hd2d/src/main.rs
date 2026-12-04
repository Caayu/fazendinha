//! Fazendinha Vale Verde — Cozy HD-2D Experimental Demo (Rust + Bevy 0.20 + WESL/WGSL).
//!
//! Runs natively on Windows and in the browser via WebAssembly + WebGPU, consuming the exact
//! `fazendinha_wasm::world::Game` simulation without duplicating gameplay rules.

mod lighting;
mod materials;
mod meshes;
mod showcase;
mod simulation;
mod ui;

use std::path::PathBuf;

use bevy::{
    diagnostic::FrameTimeDiagnosticsPlugin,
    prelude::*,
    window::{PresentMode, WindowResolution},
};

use crate::{
    lighting::{spawn_lighting, update_day_night_lighting},
    materials::{
        create_shared_materials, CozyMaterialsPlugin, GraphicsProfile, TerrainMaterial,
        WaterMaterial, WindMaterial,
    },
    meshes::spawn_static_farm_environment,
    showcase::{drive_automation, AutomationConfig},
    simulation::{
        create_showcase_game, handle_input_and_step_sim, setup_simulation_visuals,
        sync_world_visuals, update_pastoral_audio, PastoralAudio, PlotSyncCache, SimResource,
    },
    ui::{
        spawn_cozy_hud, update_hud_controls, update_hud_widgets, FrameTelemetry, IconImageCache,
    },
};

#[derive(Clone)]
struct LaunchArgs {
    profile: GraphicsProfile,
    width: u32,
    height: u32,
    vsync: bool,
    show_perf: bool,
    capture_dir: Option<PathBuf>,
    benchmark_out: Option<PathBuf>,
}

impl Default for LaunchArgs {
    fn default() -> Self {
        Self {
            profile: GraphicsProfile::default_for_platform(),
            width: 1600,
            height: 900,
            vsync: true,
            show_perf: false,
            capture_dir: None,
            benchmark_out: None,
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
            match args[i].as_str() {
                "--profile" if i + 1 < args.len() => {
                    cfg.profile = if args[i + 1].eq_ignore_ascii_case("web") {
                        GraphicsProfile::Web
                    } else {
                        GraphicsProfile::Desktop
                    };
                    i += 1;
                }
                "--width" if i + 1 < args.len() => {
                    if let Ok(w) = args[i + 1].parse() {
                        cfg.width = w;
                    }
                    i += 1;
                }
                "--height" if i + 1 < args.len() => {
                    if let Ok(h) = args[i + 1].parse() {
                        cfg.height = h;
                    }
                    i += 1;
                }
                "--vsync" if i + 1 < args.len() => {
                    cfg.vsync = !matches!(args[i + 1].as_str(), "off" | "false" | "0");
                    i += 1;
                }
                "--show-perf" => {
                    cfg.show_perf = true;
                }
                "--capture-showcase" if i + 1 < args.len() => {
                    cfg.capture_dir = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
                "--benchmark" if i + 1 < args.len() => {
                    cfg.benchmark_out = Some(PathBuf::from(&args[i + 1]));
                    cfg.vsync = false;
                    i += 1;
                }
                _ => {}
            }
            i += 1;
        }
    }

    #[cfg(target_arch = "wasm32")]
    {
        if let Some(win) = web_sys::window() {
            if let Ok(search) = win.location().search() {
                if search.contains("profile=desktop") {
                    cfg.profile = GraphicsProfile::Desktop;
                }
                if search.contains("perf=1") {
                    cfg.show_perf = true;
                }
            }
        }
    }

    cfg
}

fn main() {
    let launch = parse_launch_args();

    let mut window = Window {
        title: "Fazendinha Vale Verde — Cozy HD-2D".to_string(),
        resolution: WindowResolution::new(launch.width, launch.height),
        present_mode: if launch.vsync {
            PresentMode::AutoVsync
        } else {
            PresentMode::AutoNoVsync
        },
        fit_canvas_to_parent: true,
        prevent_default_event_handling: true,
        ..Default::default()
    };

    #[cfg(target_arch = "wasm32")]
    {
        window.canvas = Some("#bevy-canvas".to_string());
        // Keep physical resolution crisp at 1080p scale without multiplying 4K DPR overhead in browser
        window.resolution.set_scale_factor_override(Some(1.0));
    }

    #[cfg(not(target_arch = "wasm32"))]
    if launch.benchmark_out.is_some() || launch.capture_dir.is_some() {
        // Ensure exact requested physical pixel dimensions during automated benchmarks & captures!
        window.resolution.set_scale_factor_override(Some(1.0));
    }

    let mut telemetry = FrameTelemetry::default();
    telemetry.show_overlay = launch.show_perf;

    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(window),
                ..Default::default()
            }),
            FrameTimeDiagnosticsPlugin::default(),
            CozyMaterialsPlugin,
        ))
        .insert_resource(launch.profile)
        .insert_resource(SimResource {
            game: create_showcase_game(),
            time_paused: false,
        })
        .insert_resource(PlotSyncCache::default())
        .insert_resource(PastoralAudio::default())
        .insert_resource(IconImageCache::default())
        .insert_resource(telemetry)
        .insert_resource(AutomationConfig {
            capture_dir: launch.capture_dir,
            benchmark_out: launch.benchmark_out,
            ..Default::default()
        })
        .add_systems(Startup, setup_hd2d_world)
        .add_systems(
            Update,
            (
                drive_automation,
                update_hud_controls,
                handle_input_and_step_sim,
                apply_day_night_system,
                sync_world_visuals,
                update_pastoral_audio,
                update_hud_widgets,
            )
                .chain(),
        )
        .run();
}

fn setup_hd2d_world(
    mut commands: Commands,
    profile: Res<GraphicsProfile>,
    sim: Res<SimResource>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut terrain_mats: ResMut<Assets<TerrainMaterial>>,
    mut water_mats: ResMut<Assets<WaterMaterial>>,
    mut wind_mats: ResMut<Assets<WindMaterial>>,
) {
    let shared = create_shared_materials(
        &mut images,
        &mut std_mats,
        &mut terrain_mats,
        &mut water_mats,
        &mut wind_mats,
        &sim.game,
    );

    spawn_lighting(&mut commands, *profile);
    spawn_static_farm_environment(&mut commands, &mut meshes, &shared, &sim.game, *profile);

    let sprite_cache = setup_simulation_visuals(
        &mut commands,
        &mut meshes,
        &mut images,
        &mut std_mats,
        &mut wind_mats,
        &shared,
        &sim.game,
    );

    spawn_cozy_hud(&mut commands, &mut images);

    commands.insert_resource(shared);
    commands.insert_resource(sprite_cache);
}

fn apply_day_night_system(
    sim: Res<SimResource>,
    sun_q: Query<(&mut DirectionalLight, &mut Transform), With<crate::lighting::SunLight>>,
    night_lights: Query<(&mut PointLight, &crate::lighting::CozyNightPointLight)>,
    ambient: ResMut<GlobalAmbientLight>,
    clear_color: ResMut<ClearColor>,
    shared: Res< crate::materials::SharedMaterials >,
    std_mats: ResMut<Assets<StandardMaterial>>,
    terrain_mats: ResMut<Assets<TerrainMaterial>>,
    water_mats: ResMut<Assets<WaterMaterial>>,
) {
    update_day_night_lighting(
        sim.game.minutes,
        sun_q,
        night_lights,
        ambient,
        clear_color,
        shared,
        std_mats,
        terrain_mats,
        water_mats,
    );
}

#[cfg(target_arch = "wasm32")]
mod wasm_bridge {
    use wasm_bindgen::prelude::*;

    /// Exposed helper so the browser host page can read live WebGPU frame telemetry if needed.
    #[wasm_bindgen]
    pub fn hd2d_version() -> String {
        "fazendinha-cozy-hd2d-0.1.0".to_string()
    }
}
