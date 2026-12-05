//! Seasonal and weather ambience around the camera: petals drifting in spring, dandelion fluff in
//! summer days, tumbling leaves in autumn, flurries in winter and rain splashes on the ground.
//!
//! A fixed pool of entities is spawned once and moved analytically every frame (no spawning, no
//! allocation). Positions are anchored in the world and wrapped around the camera focus, so the
//! particles do not slide along with the player when walking.

use bevy::{light::NotShadowCaster, prelude::*, render::render_resource::Face};
use fazendinha_wasm::types::{Season, Weather};

use crate::{
    actors::MainCamera,
    materials::GraphicsProfile,
    scene::{ActiveScene, LightingKind},
    sim::SimResource,
};

#[derive(Component)]
pub struct Mote {
    slot: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    None,
    Petals,
    Fluff,
    Leaves,
    Snow,
    Splashes,
}

impl Mode {
    /// How many pool entries the mode uses (the rest stay hidden).
    fn count(self, pool: usize) -> usize {
        let n = match self {
            Mode::None => 0,
            Mode::Petals => 46,
            Mode::Fluff => 30,
            Mode::Leaves => 64,
            Mode::Snow => 90,
            Mode::Splashes => 110,
        };
        n.min(pool)
    }
}

#[derive(Resource)]
pub struct AmbienceAssets {
    leaf: Handle<Mesh>,
    petal: Handle<Mesh>,
    flake: Handle<Mesh>,
    ring: Handle<Mesh>,
    leaf_mats: [Handle<StandardMaterial>; 3],
    petal_mats: [Handle<StandardMaterial>; 2],
    fluff_mat: Handle<StandardMaterial>,
    snow_mat: Handle<StandardMaterial>,
    splash_mat: Handle<StandardMaterial>,
    pool: usize,
}

#[derive(Resource, Default)]
pub struct AmbienceState {
    mode: Option<Mode>,
}

fn hash(n: f32) -> f32 {
    ((n * 12.9898).sin() * 43_758.547).fract().abs()
}

/// Wraps world coordinate `v` into a window of `span` centred on `centre`.
fn wrap(v: f32, centre: f32, span: f32) -> f32 {
    centre + (v - centre + span * 0.5).rem_euclid(span) - span * 0.5
}

pub fn setup_ambience(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, profile: Res<GraphicsProfile>) {
    let leaf_mesh = {
        // A small pointed leaf (diamond) lying in the XZ plane.
        let mut m = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
        let p = vec![[0.0, 0.0, -0.085], [0.05, 0.0, 0.0], [0.0, 0.0, 0.07], [-0.05, 0.0, 0.0]];
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p);
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 4]);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.5, 0.0], [1.0, 0.5], [0.5, 1.0], [0.0, 0.5]]);
        m.insert_indices(bevy::mesh::Indices::U32(vec![0, 2, 1, 0, 3, 2]));
        m
    };
    let petal_mesh = {
        let mut m = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
        let p = vec![[0.0, 0.0, -0.045], [0.035, 0.0, 0.0], [0.0, 0.0, 0.04], [-0.035, 0.0, 0.0]];
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p);
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 4]);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.5, 0.0], [1.0, 0.5], [0.5, 1.0], [0.0, 0.5]]);
        m.insert_indices(bevy::mesh::Indices::U32(vec![0, 2, 1, 0, 3, 2]));
        m
    };
    let leaf = meshes.add(leaf_mesh);
    let petal = meshes.add(petal_mesh);
    let flake = meshes.add(Sphere::new(0.05).mesh().ico(1).unwrap());
    let ring = meshes.add(Mesh::from(Annulus::new(0.11, 0.15)).rotated_by(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)));
    let two_sided = |c: Color| StandardMaterial { base_color: c, double_sided: true, cull_mode: None, perceptual_roughness: 0.8, ..Default::default() };
    let leaf_mats = [
        mats.add(two_sided(Color::srgb(0.88, 0.42, 0.14))),
        mats.add(two_sided(Color::srgb(0.78, 0.22, 0.12))),
        mats.add(two_sided(Color::srgb(0.95, 0.70, 0.22))),
    ];
    let petal_mats = [mats.add(two_sided(Color::srgb(1.0, 0.78, 0.86))), mats.add(two_sided(Color::srgb(1.0, 0.92, 0.95)))];
    let fluff_mat = mats.add(StandardMaterial { base_color: Color::srgba(1.0, 1.0, 0.96, 0.85), alpha_mode: AlphaMode::Blend, unlit: true, ..Default::default() });
    let snow_mat = mats.add(StandardMaterial { base_color: Color::srgb(0.97, 0.98, 1.0), emissive: LinearRgba::rgb(0.25, 0.27, 0.32), ..Default::default() });
    let splash_mat = mats.add(StandardMaterial {
        base_color: Color::srgba(0.86, 0.93, 1.0, 0.55),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        cull_mode: Some(Face::Back),
        ..Default::default()
    });
    let pool = if *profile == GraphicsProfile::Web { 70 } else { 110 };
    for slot in 0..pool {
        commands.spawn((
            Name::new("AmbientMote"),
            Mote { slot },
            Mesh3d(leaf.clone()),
            MeshMaterial3d(leaf_mats[0].clone()),
            NotShadowCaster,
            Transform::IDENTITY,
            Visibility::Hidden,
        ));
    }
    commands.insert_resource(AmbienceAssets { leaf, petal, flake, ring, leaf_mats, petal_mats, fluff_mat, snow_mat, splash_mat, pool });
}

fn pick_mode(sim: &SimResource, active: &ActiveScene) -> Mode {
    if active.lighting != Some(LightingKind::Outdoor) {
        return Mode::None;
    }
    let g = &sim.game;
    if g.weather == Weather::Rainy {
        return Mode::Splashes;
    }
    let day = (360.0..1110.0).contains(&g.minutes.rem_euclid(1440.0));
    match g.season {
        Season::Primavera => Mode::Petals,
        Season::Verao if day => Mode::Fluff,
        Season::Verao => Mode::None,
        Season::Outono => Mode::Leaves,
        Season::Inverno => Mode::Snow,
    }
}

#[allow(clippy::type_complexity)]
pub fn update_ambience(
    sim: Res<SimResource>,
    active: Res<ActiveScene>,
    assets: Option<Res<AmbienceAssets>>,
    mut state: ResMut<AmbienceState>,
    time: Res<Time>,
    cam_q: Query<&MainCamera>,
    mut q: Query<(&Mote, &mut Transform, &mut Visibility, &mut Mesh3d, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let Some(assets) = assets else { return };
    let mode = pick_mode(&sim, &active);
    let changed = state.mode != Some(mode);
    state.mode = Some(mode);
    let active_n = mode.count(assets.pool);
    let focus = cam_q.single().map(|c| c.focus).unwrap_or(Vec3::ZERO);
    let t = time.elapsed_secs();
    // The visible ground around the focus at the default zoom (the view is deeper than wide
    // because of the camera pitch).
    let (span_x, span_z, back) = (28.0, 24.0, -2.0);
    for (m, mut tf, mut vis, mut mesh, mut mat) in &mut q {
        let i = m.slot;
        if i >= active_n {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        }
        if changed {
            let (me, ma) = match mode {
                Mode::Leaves => (assets.leaf.clone(), assets.leaf_mats[i % 3].clone()),
                Mode::Petals => (assets.petal.clone(), assets.petal_mats[i % 2].clone()),
                Mode::Fluff => (assets.flake.clone(), assets.fluff_mat.clone()),
                Mode::Snow => (assets.flake.clone(), assets.snow_mat.clone()),
                Mode::Splashes => (assets.ring.clone(), assets.splash_mat.clone()),
                Mode::None => continue,
            };
            mesh.0 = me;
            mat.0 = ma;
        }
        if *vis != Visibility::Visible {
            *vis = Visibility::Visible;
        }
        let seed = i as f32 * 0.618_034 + 0.37;
        match mode {
            Mode::Leaves | Mode::Petals | Mode::Snow => {
                let (period, top, drift, sway) = match mode {
                    Mode::Leaves => (7.5, 6.5, 1.6, 0.55),
                    Mode::Petals => (9.0, 6.0, 2.2, 0.35),
                    _ => (10.0, 7.5, 0.9, 0.25),
                };
                let cyc = t / period + hash(seed);
                let n = cyc.floor();
                let phase = cyc - n;
                // A new spot every cycle so the pattern never repeats visibly.
                let bx = hash(seed * 3.1 + n * 1.7) * 200.0;
                let bz = hash(seed * 5.3 + n * 2.3) * 200.0;
                let fall = phase.min(0.92) / 0.92;
                let x = bx + drift * fall * period * 0.3 + (t * 1.3 + seed * 6.0).sin() * sway;
                let z = bz + (t * 0.9 + seed * 4.0).cos() * sway * 0.6;
                let y = (top * (1.0 - fall)).max(0.02);
                tf.translation = Vec3::new(wrap(x, focus.x, span_x), y, wrap(z, focus.z + back, span_z));
                if mode == Mode::Snow {
                    tf.rotation = Quat::IDENTITY;
                    tf.scale = Vec3::splat(0.8 + hash(seed * 7.0) * 0.6);
                } else if phase >= 0.92 {
                    // Settled on the ground for a moment before the next fall.
                    tf.rotation = Quat::from_rotation_y(seed * 9.0);
                    tf.scale = Vec3::splat(1.5 * (1.0 - (phase - 0.92) / 0.08 * 0.9));
                } else {
                    let spin = t * (1.8 + hash(seed) * 1.4) + seed * 10.0;
                    tf.rotation = Quat::from_euler(EulerRot::XYZ, spin.sin() * 1.1, spin * 0.6, (spin * 0.8).cos() * 0.9);
                    tf.scale = Vec3::splat(if mode == Mode::Leaves { 1.6 } else { 1.45 });
                }
            }
            Mode::Fluff => {
                let period = 12.0;
                let cyc = t / period + hash(seed);
                let n = cyc.floor();
                let phase = cyc - n;
                let bx = hash(seed * 3.1 + n * 1.7) * 200.0;
                let bz = hash(seed * 5.3 + n * 2.3) * 200.0;
                let x = bx + phase * 3.0 + (t * 0.7 + seed * 5.0).sin() * 0.4;
                let z = bz + (t * 0.5 + seed).cos() * 0.3;
                let y = 0.4 + phase * 2.6 + (t * 1.1 + seed * 3.0).sin() * 0.15;
                tf.translation = Vec3::new(wrap(x, focus.x, span_x), y, wrap(z, focus.z + back, span_z));
                let fade = (phase * 6.0).min(1.0) * ((1.0 - phase) * 6.0).min(1.0);
                tf.scale = Vec3::splat(0.55 * fade.max(0.01));
                tf.rotation = Quat::IDENTITY;
            }
            Mode::Splashes => {
                let period = 0.55 + hash(seed * 2.0) * 0.3;
                let cyc = t / period + hash(seed);
                let n = cyc.floor();
                let phase = cyc - n;
                let x = hash(seed * 3.1 + n * 1.7) * 200.0;
                let z = hash(seed * 5.3 + n * 2.3) * 200.0;
                tf.translation = Vec3::new(wrap(x, focus.x, span_x * 0.8), 0.035, wrap(z, focus.z + back, span_z * 0.8));
                tf.rotation = Quat::IDENTITY;
                let grow = 0.35 + phase * 1.4;
                tf.scale = if phase < 0.7 { Vec3::new(grow, 1.0, grow * 0.8) } else { Vec3::ZERO };
            }
            Mode::None => {}
        }
    }
}
