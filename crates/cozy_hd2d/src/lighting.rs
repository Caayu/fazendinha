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
};

use crate::materials::{GraphicsProfile, SharedMaterials, TerrainMaterial, WaterMaterial};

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

/// Synchronizes solar angle, sky-blue ambient bounce, water sparkle, and warm night window lights
/// with the authoritative `game.minutes` clock.
pub fn update_day_night_lighting(
    minutes: f32,
    mut sun_q: Query<(&mut DirectionalLight, &mut Transform), With<SunLight>>,
    mut night_lights: Query<(&mut PointLight, &CozyNightPointLight)>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut clear_color: ResMut<ClearColor>,
    shared: Res<SharedMaterials>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut terrain_mats: ResMut<Assets<TerrainMaterial>>,
    mut water_mats: ResMut<Assets<WaterMaterial>>,
) {
    let kf = sample_keyframe(minutes);

    if let Ok((mut light, mut tf)) = sun_q.single_mut() {
        light.color = Color::srgb(kf.sun_color.x, kf.sun_color.y, kf.sun_color.z);
        light.illuminance = kf.sun_illuminance;
        let dir = if kf.sun_dir.length_squared() > 0.001 {
            kf.sun_dir
        } else {
            Vec3::new(-0.2, -0.9, -0.3).normalize()
        };
        *tf = Transform::from_xyz(22.0, 25.0, 16.0).looking_to(dir, Vec3::Y);
    }

    ambient.color = Color::srgb(kf.ambient_color.x, kf.ambient_color.y, kf.ambient_color.z);
    ambient.brightness = kf.ambient_brightness;
    clear_color.0 = Color::srgb(kf.clear_color.x, kf.clear_color.y, kf.clear_color.z);

    for (mut pt, cfg) in &mut night_lights {
        pt.intensity = cfg.max_intensity * kf.window_glow;
    }

    if let Some(mut win_mat) = std_mats.get_mut(&shared.window_glow) {
        let day_glass = Vec3::new(0.58, 0.78, 0.94);
        let night_glass = Vec3::new(1.00, 0.84, 0.54);
        let c = day_glass.lerp(night_glass, kf.window_glow);
        win_mat.base_color = Color::srgb(c.x, c.y, c.z);
        let e = kf.window_glow * 4.2;
        win_mat.emissive = LinearRgba::rgb(e * 1.0, e * 0.68, e * 0.28);
    }

    if let Some(mut lan_mat) = std_mats.get_mut(&shared.lantern_glow) {
        let e = 0.25 + kf.window_glow * 5.2;
        lan_mat.emissive = LinearRgba::rgb(e * 1.0, e * 0.72, e * 0.30);
    }

    if let Some(mut t_mat) = terrain_mats.get_mut(&shared.terrain) {
        t_mat.extension.params.dapple_strength = kf.dapple;
        t_mat.extension.params.sun_warmth = 1.0 - kf.window_glow * 0.5;
    }

    if let Some(mut w_mat) = water_mats.get_mut(&shared.water) {
        w_mat.extension.params.sparkle_intensity = kf.sparkle;
    }
}
