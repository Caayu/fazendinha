//! Natural Cozy HD-2D Day/Night lighting controller.
//!
//! Strictly follows the Vale Verde lighting direction:
//! - Abundant sky-tinted cool-blue ambient light (never muddy brown or dark medieval shadows).
//! - Delicately rosy dawn, luminous noon, soft peach sunset, tranquil & legible blue night.
//! - Cozy warm amber window and lantern lights automatically illuminating at dusk & night.
//! - Zero sepia filters, zero vignettes, zero permanent fog, zero aggressive DoF.

use bevy::{
    light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap},
    prelude::*,
    render::view::ColorGrading,
};

use crate::{
    materials::{GraphicsProfile, SharedMaterials, TerrainMaterial, WaterMaterial},
    scene::{ActiveScene, LightingKind},
    sim::SimResource,
};
use fazendinha_wasm::types::{Season, Weather};

#[derive(Component)]
pub struct SunLight;

#[derive(Component)]
pub struct CozyNightPointLight {
    pub max_intensity: f32,
}

#[derive(Clone, Copy, Debug)]
struct TimeKeyframe {
    minutes: f32,
    sun_color: Vec3,
    sun_illuminance: f32,
    sun_dir: Vec3, // Direction FROM sun TO ground (normalized later)
    ambient_color: Vec3,
    ambient_brightness: f32,
    clear_color: Vec3,
    window_glow: f32,
    dapple: f32,
    sparkle: f32,
}

const KEYFRAMES: [TimeKeyframe; 8] = [
    // 00:00 — Tranquil, legible starlight blue night
    TimeKeyframe {
        minutes: 0.0,
        sun_color: Vec3::new(0.56, 0.68, 0.95),
        sun_illuminance: 1_550.0,
        sun_dir: Vec3::new(-0.32, -0.78, -0.52),
        ambient_color: Vec3::new(0.46, 0.60, 0.88),
        ambient_brightness: 420.0,
        clear_color: Vec3::new(0.08, 0.13, 0.24),
        window_glow: 1.0,
        dapple: 0.10,
        sparkle: 0.18,
    },
    // 05:00 — Pre-dawn cool periwinkle
    TimeKeyframe {
        minutes: 300.0,
        sun_color: Vec3::new(0.72, 0.74, 0.96),
        sun_illuminance: 2_200.0,
        sun_dir: Vec3::new(-0.55, -0.56, -0.46),
        ambient_color: Vec3::new(0.56, 0.66, 0.90),
        ambient_brightness: 480.0,
        clear_color: Vec3::new(0.22, 0.28, 0.45),
        window_glow: 0.85,
        dapple: 0.22,
        sparkle: 0.25,
    },
    // 06:15 — Delicately rosy dawn (Amanhecer delicadamente rosado)
    TimeKeyframe {
        minutes: 375.0,
        sun_color: Vec3::new(1.00, 0.80, 0.83),
        sun_illuminance: 7_400.0,
        sun_dir: Vec3::new(-0.66, -0.52, -0.42),
        ambient_color: Vec3::new(0.74, 0.80, 0.96),
        ambient_brightness: 720.0,
        clear_color: Vec3::new(0.72, 0.66, 0.78),
        window_glow: 0.30,
        dapple: 0.55,
        sparkle: 0.50,
    },
    // 09:00 — Fresh crisp morning
    TimeKeyframe {
        minutes: 540.0,
        sun_color: Vec3::new(1.00, 0.97, 0.92),
        sun_illuminance: 11_200.0,
        sun_dir: Vec3::new(-0.46, -0.78, -0.44),
        ambient_color: Vec3::new(0.72, 0.85, 1.00),
        ambient_brightness: 880.0,
        clear_color: Vec3::new(0.56, 0.79, 0.96),
        window_glow: 0.0,
        dapple: 0.82,
        sparkle: 0.72,
    },
    // 12:30 — Luminous natural solar noon (Meio-dia luminoso)
    TimeKeyframe {
        minutes: 750.0,
        sun_color: Vec3::new(1.00, 0.985, 0.95),
        sun_illuminance: 13_200.0,
        sun_dir: Vec3::new(-0.24, -0.90, -0.38),
        ambient_color: Vec3::new(0.70, 0.85, 1.00),
        ambient_brightness: 960.0,
        clear_color: Vec3::new(0.52, 0.78, 0.97),
        window_glow: 0.0,
        dapple: 0.90,
        sparkle: 0.85,
    },
    // 16:00 — Warm afternoon sun with cool blue sky fill
    TimeKeyframe {
        minutes: 960.0,
        sun_color: Vec3::new(1.00, 0.94, 0.86),
        sun_illuminance: 10_600.0,
        sun_dir: Vec3::new(0.42, -0.74, -0.44),
        ambient_color: Vec3::new(0.70, 0.83, 0.99),
        ambient_brightness: 840.0,
        clear_color: Vec3::new(0.58, 0.78, 0.94),
        window_glow: 0.0,
        dapple: 0.78,
        sparkle: 0.75,
    },
    // 17:45 — Soft peach sunset (Entardecer com tons suaves de pêssego)
    TimeKeyframe {
        minutes: 1065.0,
        sun_color: Vec3::new(1.00, 0.76, 0.63),
        sun_illuminance: 7_200.0,
        sun_dir: Vec3::new(0.68, -0.50, -0.44),
        ambient_color: Vec3::new(0.68, 0.76, 0.96),
        ambient_brightness: 690.0,
        clear_color: Vec3::new(0.84, 0.66, 0.64),
        window_glow: 0.62,
        dapple: 0.48,
        sparkle: 0.62,
    },
    // 20:00 — Tranquil blue dusk & glowing windows (Noite azulada, tranquila e legível)
    TimeKeyframe {
        minutes: 1200.0,
        sun_color: Vec3::new(0.58, 0.70, 0.96),
        sun_illuminance: 1_750.0,
        sun_dir: Vec3::new(0.36, -0.76, -0.52),
        ambient_color: Vec3::new(0.48, 0.62, 0.90),
        ambient_brightness: 440.0,
        clear_color: Vec3::new(0.10, 0.16, 0.30),
        window_glow: 1.0,
        dapple: 0.12,
        sparkle: 0.22,
    },
];

fn sample_keyframe(minutes: f32) -> TimeKeyframe {
    let m = minutes.rem_euclid(1440.0);
    let len = KEYFRAMES.len();
    for i in 0..len {
        let a = KEYFRAMES[i];
        let b = KEYFRAMES[(i + 1) % len];
        let b_min = if i + 1 == len { 1440.0 } else { b.minutes };
        if m >= a.minutes && m <= b_min {
            let span = (b_min - a.minutes).max(1.0);
            let t = ((m - a.minutes) / span).clamp(0.0, 1.0);
            // Smoothstep interpolation for silky transitions
            let s = t * t * (3.0 - 2.0 * t);
            return TimeKeyframe {
                minutes: m,
                sun_color: a.sun_color.lerp(b.sun_color, s),
                sun_illuminance: a.sun_illuminance + (b.sun_illuminance - a.sun_illuminance) * s,
                sun_dir: a.sun_dir.lerp(b.sun_dir, s).normalize_or_zero(),
                ambient_color: a.ambient_color.lerp(b.ambient_color, s),
                ambient_brightness: a.ambient_brightness
                    + (b.ambient_brightness - a.ambient_brightness) * s,
                clear_color: a.clear_color.lerp(b.clear_color, s),
                window_glow: a.window_glow + (b.window_glow - a.window_glow) * s,
                dapple: a.dapple + (b.dapple - a.dapple) * s,
                sparkle: a.sparkle + (b.sparkle - a.sparkle) * s,
            };
        }
    }
    KEYFRAMES[4]
}

pub fn build_cascade_config(profile: GraphicsProfile) -> bevy::light::CascadeShadowConfig {
    CascadeShadowConfigBuilder {
        num_cascades: profile.shadow_cascades(),
        minimum_distance: 16.0,
        maximum_distance: 58.0,
        first_cascade_far_bound: 39.0,
        overlap_proportion: 0.2,
    }
    .build()
}

pub fn spawn_lighting(commands: &mut Commands, profile: GraphicsProfile) {
    commands.insert_resource(DirectionalLightShadowMap {
        size: profile.shadow_map_size(),
    });
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.70, 0.85, 1.00),
        brightness: 920.0,
        affects_lightmapped_meshes: true,
    });
    commands.insert_resource(ClearColor(Color::srgb(0.52, 0.78, 0.97)));

    commands.spawn((
        SunLight,
        DirectionalLight {
            color: Color::srgb(1.0, 0.985, 0.95),
            illuminance: 13_000.0,
            shadow_maps_enabled: true,
            shadow_depth_bias: 0.015,
            shadow_normal_bias: 0.55,
            ..Default::default()
        },
        build_cascade_config(profile),
        Transform::from_xyz(0.0, 25.0, 0.0).looking_to(Vec3::new(-0.24, -0.90, -0.38), Vec3::Y),
    ));
}

/// Last values pushed into shared materials (they are only touched when these change).
#[derive(Resource, Default)]
pub struct LightingState {
    material_key: Option<(u8, i32, u8, usize)>,
}

fn rgb(v: Vec3) -> Color {
    Color::srgb(v.x, v.y, v.z)
}

/// Day/night, weather and per-scene lighting (outdoors, interiors, mine).
#[allow(clippy::too_many_arguments)]
pub fn update_lighting(
    sim: Res<SimResource>,
    active: Res<ActiveScene>,
    profile: Res<GraphicsProfile>,
    mut state: ResMut<LightingState>,
    mut sun_q: Query<(&mut DirectionalLight, &mut Transform), With<SunLight>>,
    mut night_lights: Query<(&mut PointLight, &CozyNightPointLight)>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut clear_color: ResMut<ClearColor>,
    shared: Res<SharedMaterials>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut terrain_mats: ResMut<Assets<TerrainMaterial>>,
    mut water_mats: ResMut<Assets<WaterMaterial>>,
    mut grading_q: Query<&mut ColorGrading>,
) {
    let game = &sim.game;
    let kind = active.lighting.unwrap_or(LightingKind::Outdoor);
    let mut kf = sample_keyframe(game.minutes);
    let rain = game.weather == Weather::Rainy && kind == LightingKind::Outdoor;
    if rain {
        // Overcast but still cozy and readable: softer sun, cooler grey-blue sky.
        kf.sun_illuminance *= 0.55;
        kf.sun_color = kf.sun_color.lerp(Vec3::new(0.80, 0.86, 0.95), 0.5);
        kf.ambient_color = kf.ambient_color.lerp(Vec3::new(0.72, 0.78, 0.88), 0.45);
        kf.clear_color = kf.clear_color.lerp(Vec3::new(0.52, 0.58, 0.66), 0.55);
        kf.dapple *= 0.3;
        kf.sparkle *= 0.4;
    }
    let night = kf.window_glow;
    let want = grade(kind, game.minutes, night, game.season, rain);
    for mut g in &mut grading_q {
        if *g != want {
            *g = want.clone();
        }
    }

    let (sun_lux, sun_col, sun_shadows, amb_col, amb_bright, clear) = match kind {
        LightingKind::Outdoor => (kf.sun_illuminance, kf.sun_color, true, kf.ambient_color, kf.ambient_brightness, kf.clear_color),
        LightingKind::Interior => {
            // Soft daylight through the windows by day, warm lamplight at night.
            let day = 1.0 - night;
            (
                2_600.0 * day + 400.0,
                Vec3::new(1.0, 0.95, 0.86),
                false,
                Vec3::new(1.0, 0.90, 0.78).lerp(Vec3::new(0.86, 0.80, 0.92), night * 0.4),
                620.0 + 180.0 * day,
                Vec3::new(0.10, 0.08, 0.07),
            )
        }
        // Neutral, fairly bright work light so each biome keeps its own palette (moss, amber, blue,
        // violet); torches and the lantern add the warm pools.
        LightingKind::Mine => (1_300.0, Vec3::new(1.0, 0.94, 0.86), false, Vec3::new(0.88, 0.88, 0.92), 540.0, Vec3::new(0.02, 0.02, 0.03)),
    };

    if let Ok((mut light, mut tf)) = sun_q.single_mut() {
        light.color = rgb(sun_col);
        light.illuminance = sun_lux;
        let shadows = sun_shadows && profile.shadow_cascades() > 0;
        if light.shadow_maps_enabled != shadows {
            light.shadow_maps_enabled = shadows;
        }
        let dir = if kind == LightingKind::Outdoor && kf.sun_dir.length_squared() > 0.001 { kf.sun_dir } else { Vec3::new(-0.3, -0.9, -0.3).normalize() };
        let want = Transform::from_xyz(22.0, 25.0, 16.0).looking_to(dir, Vec3::Y);
        if *tf != want {
            *tf = want;
        }
    }
    ambient.color = rgb(amb_col);
    ambient.brightness = amb_bright;
    clear_color.0 = rgb(clear);

    // Lamps follow the evening outdoors and indoors; mine lights are always on (not night-only).
    let lamp = match kind {
        LightingKind::Outdoor => night,
        LightingKind::Interior => 0.35 + night * 0.65,
        LightingKind::Mine => 1.0,
    };
    for (mut pt, cfg) in &mut night_lights {
        let want = cfg.max_intensity * lamp;
        if (pt.intensity - want).abs() > 1.0 {
            pt.intensity = want;
        }
    }

    // Shared materials: only when the quantized state changes (no per-frame uploads).
    let key = (kind as u8, (game.minutes / 2.0) as i32, rain as u8, active.transitions as usize);
    if state.material_key == Some(key) {
        return;
    }
    state.material_key = Some(key);
    if let Some(mut m) = std_mats.get_mut(&shared.window_glow) {
        let glow = if kind == LightingKind::Outdoor { night } else { lamp };
        let c = Vec3::new(0.58, 0.78, 0.94).lerp(Vec3::new(1.00, 0.84, 0.54), glow);
        m.base_color = rgb(c);
        let e = glow * 4.2;
        m.emissive = LinearRgba::rgb(e, e * 0.68, e * 0.28);
    }
    if let Some(mut m) = std_mats.get_mut(&shared.lantern_glow) {
        let e = 0.25 + lamp * 5.2;
        m.emissive = LinearRgba::rgb(e, e * 0.72, e * 0.30);
    }
    if let Some(mut m) = std_mats.get_mut(&shared.window_indoor) {
        // Windows seen from inside: bright sky by day, deep blue at night.
        let day = 1.0 - night;
        let c = Vec3::new(0.16, 0.20, 0.36).lerp(Vec3::new(0.86, 0.95, 1.0), day);
        m.base_color = rgb(c);
        m.emissive = LinearRgba::rgb(0.25 + 1.15 * day, 0.30 + 1.30 * day, 0.55 + 1.25 * day);
    }
    for (_, m) in terrain_mats.iter_mut() {
        m.extension.params.dapple_strength = kf.dapple;
        m.extension.params.sun_warmth = 1.0 - night * 0.5;
    }
    if let Some(mut w) = water_mats.get_mut(&shared.water) {
        w.extension.params.sparkle_intensity = kf.sparkle;
    }
}

/// Gentle filmic grading on top of the lighting keyframes: warmer golden hours, a cool and
/// slightly calmer night, each season's own temperature, and a muted, cooler rainy day. Values
/// stay small on purpose (no sepia, no crushed blacks); colours remain readable at all times.
fn grade(kind: LightingKind, minutes: f32, night: f32, season: Season, rain: bool) -> ColorGrading {
    let mut g = ColorGrading::default();
    let m = minutes.rem_euclid(1440.0);
    // Golden hours peak around 06:30 and 18:00.
    let golden = (1.0 - ((m - 390.0) / 70.0).abs()).max(0.0).max((1.0 - ((m - 1080.0) / 80.0).abs()).max(0.0));
    let (mut temp, mut sat, mut contrast) = (0.0f32, 1.05f32, 1.03f32);
    match kind {
        LightingKind::Outdoor => {
            // The night palette is already blue in the keyframes: only calm its saturation.
            temp += golden * 0.045;
            sat += golden * 0.04 - night * 0.05;
            let (st, ss) = match season {
                Season::Primavera => (0.0, 0.02),
                Season::Verao => (0.008, 0.03),
                Season::Outono => (0.015, 0.0),
                Season::Inverno => (-0.015, -0.06),
            };
            temp += st;
            sat += ss;
            if rain {
                temp -= 0.012;
                sat -= 0.12;
                contrast -= 0.03;
            }
        }
        LightingKind::Interior => {
            temp += 0.012 + night * 0.01;
        }
        LightingKind::Mine => {
            sat += 0.03;
            contrast += 0.02;
        }
    }
    g.global.temperature = temp;
    g.global.post_saturation = sat;
    g.midtones.contrast = contrast;
    // Lift the shadows a touch at night so the dark stays legible.
    g.shadows.lift = night * 0.008;
    g
}
