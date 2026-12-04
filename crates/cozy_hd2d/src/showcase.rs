//! Automated real-render screenshot & frame-time benchmark harness for native validation.
//!
//! Invoked via `--capture-showcase <dir>` or `--benchmark <metrics.json>`.
//! Waits until async shader pipelines finish compiling so every captured PNG and frame-time sample
//! reflects steady-state GPU execution.

use std::path::PathBuf;

use bevy::{
    app::AppExit,
    prelude::*,
    render::view::screenshot::{save_to_disk, Screenshot},
    window::PrimaryWindow,
};
use fazendinha_wasm::types::{ITEM_WATERING_CAN, TILE};

use crate::{
    materials::GraphicsProfile,
    simulation::{MainCameraRig, SimResource},
    ui::FrameTelemetry,
};

#[derive(Resource, Default)]
pub struct AutomationConfig {
    pub capture_dir: Option<PathBuf>,
    pub benchmark_out: Option<PathBuf>,
    pub frame: u32,
    pub warmup_elapsed: f32,
    pub ready_frame_base: Option<u32>,
    pub bench_samples_ms: Vec<f32>,
}

struct ShotSpec {
    offset_frame: u32,
    filename: &'static str,
    minutes: f32,
    px_tile: (f32, f32),
    pdir: u8,
    viewport_h: f32,
    hud_visible: bool,
    show_perf: bool,
    trigger_watering: bool,
}

const SHOTS: &[ShotSpec] = &[
    // 1. Hero Noon Overview (3D Farmhouse, multi-stage crops, dry vs watered soil, trees, well, bin)
    ShotSpec {
        offset_frame: 16,
        filename: "hd2d_noon.png",
        minutes: 750.0,
        px_tile: (10.5, 8.6),
        pdir: 0,
        viewport_h: 13.5,
        hud_visible: true,
        show_perf: false,
        trigger_watering: false,
    },
    // 2. Delicately Rosy Dawn (06:15)
    ShotSpec {
        offset_frame: 40,
        filename: "hd2d_dawn.png",
        minutes: 375.0,
        px_tile: (10.5, 8.6),
        pdir: 0,
        viewport_h: 13.5,
        hud_visible: false,
        show_perf: false,
        trigger_watering: false,
    },
    // 3. Soft Peach Sunset (17:45)
    ShotSpec {
        offset_frame: 64,
        filename: "hd2d_sunset.png",
        minutes: 1065.0,
        px_tile: (10.5, 8.6),
        pdir: 3,
        viewport_h: 13.5,
        hud_visible: false,
        show_perf: false,
        trigger_watering: false,
    },
    // 4. Legible Tranquil Blue Night + Cozy Glowing Windows & Lanterns (21:00)
    ShotSpec {
        offset_frame: 88,
        filename: "hd2d_night.png",
        minutes: 1260.0,
        px_tile: (10.5, 8.8),
        pdir: 0,
        viewport_h: 13.5,
        hud_visible: false,
        show_perf: false,
        trigger_watering: false,
    },
    // 5. Spring Pond Animated Water, Shore Foam, Lily Pads & Jetty
    ShotSpec {
        offset_frame: 112,
        filename: "hd2d_pond.png",
        minutes: 630.0,
        px_tile: (9.2, 24.8),
        pdir: 2,
        viewport_h: 11.8,
        hud_visible: false,
        show_perf: false,
        trigger_watering: false,
    },
    // 6. NE Barn, Coop, Split-Rail Fences & Grazing Farm Animals
    ShotSpec {
        offset_frame: 136,
        filename: "hd2d_pasture.png",
        minutes: 660.0,
        px_tile: (32.5, 8.8),
        pdir: 0,
        viewport_h: 13.2,
        hud_visible: false,
        show_perf: false,
        trigger_watering: false,
    },
    // 7. Active Farming Gameplay Closeup (Watering Can action + HUD + Perf Overlay)
    ShotSpec {
        offset_frame: 160,
        filename: "hd2d_gameplay_action.png",
        minutes: 600.0,
        px_tile: (14.5, 11.2),
        pdir: 0,
        viewport_h: 11.0,
        hud_visible: true,
        show_perf: true,
        trigger_watering: true,
    },
];

pub fn drive_automation(
    mut commands: Commands,
    real_time: Res<Time<bevy::time::Real>>,
    mut cfg: ResMut<AutomationConfig>,
    mut sim: ResMut<SimResource>,
    mut telemetry: ResMut<FrameTelemetry>,
    profile: Res<GraphicsProfile>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut cam_q: Query<(&mut Projection, &mut MainCameraRig)>,
    mut exit_writer: MessageWriter<AppExit>,
) {
    if cfg.capture_dir.is_none() && cfg.benchmark_out.is_none() {
        return;
    }

    cfg.frame += 1;
    cfg.warmup_elapsed += real_time.delta_secs();

    // Wait at least 1.6s AND 90 rendered frames so all async WESL/PBR pipelines are 100% compiled on GPU!
    if cfg.ready_frame_base.is_none() {
        if cfg.frame >= 90 && cfg.warmup_elapsed >= 1.6 {
            cfg.ready_frame_base = Some(cfg.frame);
        } else {
            return;
        }
    }

    let rel = cfg.frame - cfg.ready_frame_base.unwrap();

    if let Some(ref out_dir) = cfg.capture_dir.clone() {
        let _ = std::fs::create_dir_all(out_dir);
        sim.time_paused = true;

        for spec in SHOTS {
            if rel == spec.offset_frame.saturating_sub(10) {
                sim.game.minutes = spec.minutes;
                sim.game.px = spec.px_tile.0 * TILE as f32;
                sim.game.py = spec.px_tile.1 * TILE as f32;
                sim.game.pdir = spec.pdir;
                telemetry.hud_visible = spec.hud_visible;
                telemetry.show_overlay = spec.show_perf;
                if let Ok((mut proj, mut rig)) = cam_q.single_mut() {
                    rig.viewport_height = spec.viewport_h;
                    rig.smooth_focus = Vec3::new(spec.px_tile.0, 0.45, spec.px_tile.1);
                    if let Projection::Orthographic(ref mut ortho) = *proj {
                        ortho.scaling_mode = bevy::camera::ScalingMode::FixedVertical {
                            viewport_height: spec.viewport_h,
                        };
                    }
                }
                if spec.trigger_watering {
                    sim.game.selected_slot = 1;
                    sim.game.inv[1].item = ITEM_WATERING_CAN;
                    sim.game.hover_tx = 14;
                    sim.game.hover_ty = 11;
                    sim.game.use_active_item(14, 11);
                    sim.game.swing_timer = 0.16;
                }
            }
            if rel == spec.offset_frame {
                let path = out_dir.join(spec.filename);
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(path));
            }
        }
    }

    let bench_start = if cfg.capture_dir.is_some() { 185 } else { 15 };
    let bench_frames = 360u32;

    if rel >= bench_start && rel < bench_start + bench_frames {
        let t = (rel - bench_start) as f32 * 0.035;
        sim.game.minutes = 620.0 + t * 4.0;
        sim.game.px = (14.0 + t.sin() * 6.5) * TILE as f32;
        sim.game.py = (11.5 + (t * 0.7).cos() * 3.2) * TILE as f32;
        sim.game.input_mask = 8;
        sim.game.walk_anim += 0.12;

        let dt_ms = real_time.delta_secs() * 1000.0;
        if dt_ms > 0.05 && dt_ms < 250.0 {
            cfg.bench_samples_ms.push(dt_ms);
        }
    }

    let finish_rel = if cfg.benchmark_out.is_some() {
        bench_start + bench_frames + 5
    } else {
        180
    };

    if rel >= finish_rel {
        if let Some(ref json_path) = cfg.benchmark_out {
            if let Some(parent) = json_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let mut sorted = cfg.bench_samples_ms.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let n = sorted.len().max(1);
            let mean_ms = if sorted.is_empty() {
                0.0
            } else {
                sorted.iter().sum::<f32>() / n as f32
            };
            let avg_fps = if mean_ms > 0.001 {
                1000.0 / mean_ms
            } else {
                0.0
            };
            let p50 = sorted.get(n * 50 / 100).copied().unwrap_or(0.0);
            let p95 = sorted.get(n * 95 / 100).copied().unwrap_or(0.0);
            let p99 = sorted.get((n * 99 / 100).min(n - 1)).copied().unwrap_or(0.0);
            let min_ms = sorted.first().copied().unwrap_or(0.0);
            let max_ms = sorted.last().copied().unwrap_or(0.0);

            let (phys_w, phys_h, log_w, log_h) = if let Ok(win) = window_q.single() {
                (
                    win.physical_width(),
                    win.physical_height(),
                    win.width(),
                    win.height(),
                )
            } else {
                (0, 0, 0.0, 0.0)
            };

            let json = format!(
                "{{\n  \"profile\": \"{}\",\n  \"physical_width\": {},\n  \"physical_height\": {},\n  \"logical_width\": {:.1},\n  \"logical_height\": {:.1},\n  \"sample_frames\": {},\n  \"avg_fps\": {:.2},\n  \"mean_frame_ms\": {:.3},\n  \"p50_ms\": {:.3},\n  \"p95_ms\": {:.3},\n  \"p99_ms\": {:.3},\n  \"min_ms\": {:.3},\n  \"max_ms\": {:.3}\n}}\n",
                profile.label(),
                phys_w,
                phys_h,
                log_w,
                log_h,
                cfg.bench_samples_ms.len(),
                avg_fps,
                mean_ms,
                p50,
                p95,
                p99,
                min_ms,
                max_ms
            );
            let _ = std::fs::write(json_path, json);
        }
        exit_writer.write(AppExit::Success);
    }
}
