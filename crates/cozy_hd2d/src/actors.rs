//! Everything that moves or changes while playing: camera rig, player (with the occlusion
//! silhouette), NPCs, animals, crops and obstacles, structures and decorations, coop eggs, mine
//! props, in-bounds meadow grass, the terrain splat, the tile reticle, fishing and rain.
//!
//! The simulation stays the only source of truth: these systems read `Game` and keep the 3D
//! entities in sync, rebuilding a piece only when its source data changed.

use std::collections::HashMap;

use bevy::{
    asset::uuid_handle,
    camera::{OrthographicProjection, Projection, ScalingMode},
    light::NotShadowCaster,
    prelude::*,
};
use fazendinha_wasm::{
    mine::{MINE_H, MINE_W},
    npcs::{NPCS, NPC_COUNT},
    types::{AnimalKind, CropKind, FarmPlot, FishingMode, MapId, Season, Weather, CROP_COUNT},
    world::{Game, FARM_W, INDOOR_W},
};
use fazendinha_wasm::tiles::{self, obstacle};

use crate::{
    animator::{FishLine, ImpactGate, PlayerAnim, FISH_LINE_SEGMENTS, PXN},
    coords::{animal_feet, sim_to_world},
    materials::{build_splat_bytes, make_pixel_art_image, GraphicsProfile, SharedMaterials, WindExtension, WindMaterial, WindParams, XrayExtension, XrayMaterial},
    meshes::{build_contact_shadow_disc, build_folded_sprite_quad, build_grounded_sprite_quad, build_tile_selector_mesh, hash2, MeshBuilder},
    pixelart::{
        self,
        creatures::{self, Act, Species},
        crops::{render_crop, render_obstacle, CROP_H, CROP_W, OBST_H, OBST_W},
        looks::npc_look,
        Clip, Extra, Look, CELL_H, CELL_W,
    },
    scene::{
        ground::HeightField,
        kit::{self, c, Kit, WHITE},
        mine::{mine_palette, push_mine_prop},
        ActiveScene, Batches, LightingKind, OccluderGroup, SceneEntity, SceneMat,
    },
    sim::{Hover, SimResource, UiState},
};

pub const PUFF_MESH: Handle<Mesh> = uuid_handle!("6a1f0c2e-3b44-4d1a-9c5e-11aa00000001");
pub const MOTE_MESH: Handle<Mesh> = uuid_handle!("6a1f0c2e-3b44-4d1a-9c5e-11aa00000002");
pub const DROPLET_MESH: Handle<Mesh> = uuid_handle!("6a1f0c2e-3b44-4d1a-9c5e-11aa00000003");

pub fn shared_puff_mesh() -> Handle<Mesh> {
    PUFF_MESH
}
pub fn shared_mote_mesh() -> Handle<Mesh> {
    MOTE_MESH
}
pub fn shared_droplet_mesh() -> Handle<Mesh> {
    DROPLET_MESH
}

pub const PITCH_DEG: f32 = 40.0;
pub const CAMERA_DIST: f32 = 40.0;



#[derive(Component)]
pub struct MainCamera {
    pub viewport_height: f32,
    pub focus: Vec3,
}

#[derive(Component)]
pub struct PlayerSprite;

#[derive(Component)]
pub struct PlayerSilhouette;

#[derive(Component)]
pub struct PlayerLantern;

#[derive(Component)]
pub struct Reticle {
    blocked: bool,
}

#[derive(Component)]
pub struct NpcSprite {
    id: usize,
}

#[derive(Component)]
pub struct NpcHeart {
    id: usize,
}

#[derive(Component)]
pub struct AnimalSprite {
    pub(crate) index: usize,
}

#[derive(Component)]
pub struct AnimalEmote {
    index: usize,
}

#[derive(Component)]
pub struct CritterSprite {
    index: usize,
}

#[derive(Component)]
pub struct Bobber;

#[derive(Component)]
pub struct BiteAlert;

#[derive(Component)]
pub struct RainDrop {
    seed: f32,
}

/// Material swapped out while a building is ghosted (player behind it).
#[derive(Component)]
pub struct Ghosted(Handle<StandardMaterial>);

/// Cache key of a rendered animal frame: species, behaviour, frame, facing right, wool, coat variant.
type AnimalFrameKey = (Species, Act, u8, bool, bool, u8);

#[derive(Resource)]
pub struct SpriteAssets {
    pub(crate) player_image: Handle<Image>,
    crop_mats: Vec<[Handle<WindMaterial>; 4]>,
    /// Field obstacle sprites per season (`Season as usize`) and kind.
    obstacle_wind: [[Option<Handle<WindMaterial>>; 8]; 4],
    obstacle_rigid: [[Option<Handle<StandardMaterial>>; 8]; 4],
    /// Animal frames, rendered on first use.
    animal_mats: HashMap<AnimalFrameKey, Handle<StandardMaterial>>,
    /// Quads per species: chicken, cow, sheep.
    animal_meshes: [Handle<Mesh>; 3],
    npc_mats: HashMap<(usize, Clip, u8, u8), Handle<StandardMaterial>>,
    npc_looks: Vec<Look>,
    crop_mesh: Handle<Mesh>,
    obstacle_mesh: Handle<Mesh>,
    npc_mesh: Handle<Mesh>,
    small_shadow: Handle<Mesh>,
    heart_mesh: Handle<Mesh>,
    heart_mat: Handle<StandardMaterial>,
    butterfly_mesh: Handle<Mesh>,
    bird_mesh: Handle<Mesh>,
    critter_mats: [Handle<StandardMaterial>; 5],
    rain_mat: Handle<StandardMaterial>,
}

/// Change tracking for the dynamic layers of the active scene.
#[derive(Resource, Default)]
pub struct DynamicSync {
    plots: Vec<FarmPlot>,
    plot_entities: Vec<Option<Entity>>,
    plots_ready: bool,
    plots_season: Option<Season>,
    splat_sig: u64,
    placed_sig: u64,
    placed_entities: Vec<Entity>,
    placed_lights: Vec<Entity>,
    eggs_sig: u64,
    eggs_entities: Vec<Entity>,
    mine_sig: u64,
    mine_entities: Vec<Entity>,
    meadow_sigs: HashMap<(i32, i32), (u64, Entity)>,
    animal_count: usize,
    /// Wool and care reaction of each animal as last shown: held while an action's impact is
    /// still to come, so shearing and petting show on the clip's impact frame.
    animal_shown: Vec<(bool, bool)>,
    pub rebuilds: u32,
}

pub fn setup_actors(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut wind_mats: ResMut<Assets<WindMaterial>>,
    mut xray_mats: ResMut<Assets<XrayMaterial>>,
    shared: Res<SharedMaterials>,
    sim: Res<SimResource>,
) {
    let _ = meshes.insert(&PUFF_MESH, Sphere::new(0.16).mesh().ico(1).unwrap());
    let _ = meshes.insert(&MOTE_MESH, Sphere::new(0.045).mesh().ico(1).unwrap());
    let _ = meshes.insert(&DROPLET_MESH, Sphere::new(0.05).mesh().ico(1).unwrap());
    let game = &sim.game;

    // Camera.
    let focus = sim_to_world(game.px, game.py);
    commands.spawn((
        Name::new("Hd2dCamera"),
        MainCamera { viewport_height: 13.5, focus },
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection {
            near: 0.1,
            far: 160.0,
            scaling_mode: ScalingMode::FixedVertical { viewport_height: 13.5 },
            ..OrthographicProjection::default_3d()
        }),
        Msaa::Sample4,
        camera_transform(focus),
        // Graded per time of day, season and weather by `lighting::update_lighting`.
        bevy::render::view::ColorGrading::default(),
    ));

    // Player sprite with contact shadow and the silhouette drawn through occluders.
    let first = pixelart::render_humanoid(&Look::farmer(), Clip::Idle, 0, game.pdir & 3, Extra::default());
    let player_image = images.add(make_pixel_art_image(CELL_W as u32, CELL_H as u32, first.bytes()));
    let player_mat = std_mats.add(sprite_material(player_image.clone()));
    // Layered sprites: 64 px upright plus a 14 px apron folded onto the ground ahead.
    let quad = meshes.add(layered_sprite_quad());
    let shadow = meshes.add(build_contact_shadow_disc(0.30, 0.18));
    commands
        .spawn((Name::new("Player"), PlayerSprite, Mesh3d(quad.clone()), MeshMaterial3d(player_mat.clone()), NotShadowCaster, Transform::IDENTITY))
        .with_children(|p| {
            p.spawn((Mesh3d(shadow), MeshMaterial3d(shared.shadow_disc.clone()), NotShadowCaster, Transform::from_xyz(0.0, 0.005, -0.08)));
        });
    // The silhouette keeps the sprite's alpha but ignores depth, so it shows through occluders.
    let silhouette_mat = xray_mats.add(XrayMaterial {
        base: StandardMaterial {
            base_color: Color::srgba(0.62, 0.82, 1.0, 0.55),
            base_color_texture: Some(player_image.clone()),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..Default::default()
        },
        extension: XrayExtension {},
    });
    commands.spawn((Name::new("PlayerSilhouette"), PlayerSilhouette, Mesh3d(quad), MeshMaterial3d(silhouette_mat), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden));
    commands.spawn((
        Name::new("PlayerLantern"),
        PlayerLantern,
        PointLight { color: Color::srgb(1.0, 0.82, 0.56), intensity: 0.0, range: 7.0, radius: 0.2, shadow_maps_enabled: false, ..Default::default() },
        Transform::IDENTITY,
    ));

    // Reticles: normal and out-of-reach.
    let selector = meshes.add(build_tile_selector_mesh());
    commands.spawn((Name::new("Reticle"), Reticle { blocked: false }, Mesh3d(selector.clone()), MeshMaterial3d(shared.tile_selector.clone()), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden));
    commands.spawn((Name::new("ReticleBlocked"), Reticle { blocked: true }, Mesh3d(selector), MeshMaterial3d(shared.tile_blocked.clone()), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden));

    // Crops (12 kinds x 4 stages) and field obstacles, swaying in the wind where they are soft.
    let mut crop_mats = Vec::with_capacity(CROP_COUNT);
    for kind in 0..CROP_COUNT {
        let stages = std::array::from_fn(|stage| {
            let layer = render_crop(kind as u8, stage as u8);
            let img = images.add(make_pixel_art_image(CROP_W as u32, CROP_H as u32, layer.bytes()));
            wind_mats.add(wind_sprite(img, if stage == 0 { 0.015 } else { 0.045 }))
        });
        crop_mats.push(stages);
    }
    let mut obstacle_wind: [[Option<Handle<WindMaterial>>; 8]; 4] = Default::default();
    let mut obstacle_rigid: [[Option<Handle<StandardMaterial>>; 8]; 4] = Default::default();
    for season in [Season::Primavera, Season::Verao, Season::Outono, Season::Inverno] {
        let si = season as usize;
        for obs in 1..=7u8 {
            let layer = render_obstacle(obs, season);
            let img = images.add(make_pixel_art_image(OBST_W as u32, OBST_H as u32, layer.bytes()));
            if matches!(obs, obstacle::WEED | obstacle::WILDFLOWER | obstacle::TALL_GRASS) {
                // Winter stalks are stiff with frost: barely any sway.
                obstacle_wind[si][obs as usize] = Some(wind_mats.add(wind_sprite(img, if season == Season::Inverno { 0.015 } else { 0.05 })));
            } else {
                obstacle_rigid[si][obs as usize] = Some(std_mats.add(sprite_material(img)));
            }
        }
    }
    let heart_mat = std_mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.42, 0.56), emissive: LinearRgba::rgb(0.9, 0.2, 0.35), unlit: true, ..Default::default() });
    let mut heart = MeshBuilder::default();
    for (x, y, w, h) in [(-0.09f32, 0.07f32, 0.09f32, 0.07f32), (0.0, 0.07, 0.09, 0.07), (-0.07, 0.0, 0.14, 0.07), (-0.035, -0.06, 0.07, 0.06)] {
        heart.push_quad_with_normal(Vec3::new(x, y, 0.0), Vec3::new(x + w, y, 0.0), Vec3::new(x + w, y + h, 0.0), Vec3::new(x, y + h, 0.0), Vec3::Z, WHITE);
    }
    let mut butterfly = MeshBuilder::default();
    butterfly.push_quad_with_normal(Vec3::new(-0.09, 0.0, -0.05), Vec3::new(0.0, 0.0, -0.05), Vec3::new(0.0, 0.0, 0.05), Vec3::new(-0.09, 0.0, 0.05), Vec3::Y, WHITE);
    butterfly.push_quad_with_normal(Vec3::new(0.0, 0.0, -0.05), Vec3::new(0.09, 0.0, -0.05), Vec3::new(0.09, 0.0, 0.05), Vec3::new(0.0, 0.0, 0.05), Vec3::Y, WHITE);
    let mut bird = MeshBuilder::default();
    bird.push_foliage_lobe(Vec3::new(0.0, 0.08, 0.0), Vec3::new(0.09, 0.07, 0.07), 3, 6, c(0.36, 0.26, 0.18), c(0.52, 0.38, 0.26), c(0.62, 0.48, 0.34), 1.0);
    bird.push_foliage_lobe(Vec3::new(0.08, 0.14, 0.0), Vec3::new(0.05, 0.05, 0.05), 3, 6, c(0.36, 0.26, 0.18), c(0.52, 0.38, 0.26), c(0.62, 0.48, 0.34), 2.0);
    let critter_mats = std::array::from_fn(|i| {
        let col = [Color::srgb(1.0, 0.46, 0.63), Color::srgb(1.0, 0.83, 0.28), Color::srgb(0.44, 0.78, 1.0), Color::srgb(0.77, 0.55, 1.0), Color::WHITE][i];
        std_mats.add(StandardMaterial { base_color: col, cull_mode: None, perceptual_roughness: 0.7, ..Default::default() })
    });
    let rain_mat = std_mats.add(StandardMaterial { base_color: Color::srgba(0.78, 0.86, 1.0, 0.45), alpha_mode: AlphaMode::Blend, unlit: true, ..Default::default() });

    commands.insert_resource(SpriteAssets {
        player_image,
        crop_mats,
        obstacle_wind,
        obstacle_rigid,
        animal_mats: HashMap::new(),
        animal_meshes: [Species::Chicken, Species::Cow, Species::Sheep].map(|sp| {
            let (w, h) = sp.cell();
            meshes.add(build_grounded_sprite_quad(w as f32 * PXN, h as f32 * PXN))
        }),        npc_mats: HashMap::new(),
        npc_looks: (0..NPC_COUNT).map(npc_look).collect(),
        crop_mesh: meshes.add(build_grounded_sprite_quad(CROP_W as f32 * PXN, CROP_H as f32 * PXN)),
        obstacle_mesh: meshes.add(build_grounded_sprite_quad(OBST_W as f32 * PXN, OBST_H as f32 * PXN)),
        npc_mesh: meshes.add(layered_sprite_quad()),
        small_shadow: meshes.add(build_contact_shadow_disc(0.25, 0.15)),
        heart_mesh: meshes.add(heart.into_mesh()),
        heart_mat,
        butterfly_mesh: meshes.add(butterfly.into_mesh()),
        bird_mesh: meshes.add(bird.into_mesh()),
        critter_mats,
        rain_mat,
    });
    commands.insert_resource(DynamicSync::default());
}

/// Quad for the layered humanoid sprites (`CELL_W` x `CELL_H`, feet on row 63).
pub fn layered_sprite_quad() -> Mesh {
    let upright = 64.0;
    build_folded_sprite_quad(CELL_W as f32 * PXN, upright * PXN, (CELL_H as f32 - upright) * PXN)
}

fn sprite_material(img: Handle<Image>) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(img),
        alpha_mode: AlphaMode::Mask(0.5),
        perceptual_roughness: 0.85,
        reflectance: 0.12,
        cull_mode: None,
        ..Default::default()
    }
}

fn wind_sprite(img: Handle<Image>, strength: f32) -> WindMaterial {
    WindMaterial {
        base: StandardMaterial {
            base_color_texture: Some(img),
            alpha_mode: AlphaMode::Mask(0.5),
            perceptual_roughness: 0.80,
            reflectance: 0.16,
            cull_mode: None,
            ..Default::default()
        },
        extension: WindExtension { wind: WindParams { strength, speed: 2.1, anchor_y: 0.05, height_scale: 0.95 } },
    }
}

pub fn camera_transform(focus: Vec3) -> Transform {
    let pitch = PITCH_DEG.to_radians();
    let target = focus + Vec3::Y * 0.45;
    Transform::from_translation(target + Vec3::new(0.0, CAMERA_DIST * pitch.sin(), CAMERA_DIST * pitch.cos())).looking_at(target, Vec3::Y)
}

/// Where the camera may look: the playable rectangle plus a scenic margin outdoors; small maps
/// (interiors) stay centred.
pub fn clamp_focus(focus: Vec3, size: Vec2, viewport_h: f32, aspect: f32, indoor: bool) -> Vec3 {
    let half_w = viewport_h * aspect * 0.5;
    let half_d = viewport_h * 0.5 / PITCH_DEG.to_radians().sin();
    let margin = if indoor { 0.6 } else { 1.5 };
    let axis = |v: f32, half: f32, len: f32, lo_pad: f32, hi_pad: f32| {
        let lo = half - lo_pad;
        let hi = len - half + hi_pad;
        if lo > hi {
            len * 0.5
        } else {
            v.clamp(lo, hi)
        }
    };
    // The camera looks north, so the far (north) side shows more scenery than the near side.
    Vec3::new(axis(focus.x, half_w, size.x, margin, margin), 0.0, axis(focus.z, half_d * 0.9, size.y, margin + 1.0, margin))
}

/// Follows the player; snaps on scene changes; zoom with `+`/`-` (or `Z`/`X`).
pub fn update_camera(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    sim: Res<SimResource>,
    ui: Res<UiState>,
    active: Res<ActiveScene>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut cam_q: Query<(&mut Transform, &mut Projection, &mut MainCamera)>,
) {
    let Ok((mut tf, mut proj, mut rig)) = cam_q.single_mut() else { return };
    let dt = time.delta_secs().min(0.1);
    if ui.accepts_world_keys() {
        let zoom = if keys.pressed(KeyCode::Equal) || keys.pressed(KeyCode::NumpadAdd) || keys.pressed(KeyCode::KeyZ) {
            -7.5 * dt
        } else if keys.pressed(KeyCode::Minus) || keys.pressed(KeyCode::NumpadSubtract) || keys.pressed(KeyCode::KeyX) {
            7.5 * dt
        } else {
            0.0
        };
        if zoom != 0.0 {
            rig.viewport_height = (rig.viewport_height + zoom).clamp(9.0, 19.0);
        }
    }
    let indoor = active.lighting != Some(LightingKind::Outdoor);
    let target_h = if indoor && active.lighting == Some(LightingKind::Interior) { rig.viewport_height.min(12.5) } else { rig.viewport_height };
    if let Projection::Orthographic(ref mut ortho) = *proj {
        ortho.scaling_mode = ScalingMode::FixedVertical { viewport_height: target_h };
    }
    let aspect = windows.single().map(|w| w.width() / w.height().max(1.0)).unwrap_or(16.0 / 9.0);
    let player = sim_to_world(sim.game.px, sim.game.py);
    let desired = clamp_focus(player, active.size, target_h, aspect, indoor);
    if active.just_changed || rig.focus.distance(desired) > 30.0 {
        rig.focus = desired;
    } else {
        let a = 1.0 - (-10.0 * dt).exp();
        rig.focus = rig.focus.lerp(desired, a);
    }
    *tf = camera_transform(rig.focus);
}

/// Player sprite frame, position, silhouette (when hidden by an occluder) and mine lantern.
#[allow(clippy::too_many_arguments)]
pub fn sync_player(
    sim: Res<SimResource>,
    sprites: Res<SpriteAssets>,
    active: Res<ActiveScene>,
    shared: Res<SharedMaterials>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    cam_q: Query<&GlobalTransform, With<MainCamera>>,
    mut player_q: Query<&mut Transform, (With<PlayerSprite>, Without<PlayerSilhouette>, Without<PlayerLantern>)>,
    mut sil_q: Query<(&mut Transform, &mut Visibility), (With<PlayerSilhouette>, Without<PlayerLantern>)>,
    mut lantern_q: Query<(&mut Transform, &mut PointLight), With<PlayerLantern>>,
    mut ghost_q: Query<(Entity, &OccluderGroup, Option<&mut MeshMaterial3d<StandardMaterial>>, Option<&Ghosted>, &mut Visibility), Without<PlayerSilhouette>>,
    mut commands: Commands,
) {
    let game = &sim.game;
    let feet = sim_to_world(game.px, game.py + 4.0);
    let pos = feet + Vec3::new(0.0, 0.01, 0.0);
    let Ok(mut tf) = player_q.single_mut() else { return };
    tf.translation = pos;
    let _ = &sprites;

    // Occlusion: sample the sprite's body against every occluder along the view ray.
    let mut hidden = false;
    let mut groups: Vec<u16> = Vec::new();
    if let Ok(cam) = cam_q.single() {
        let back = cam.back().as_vec3();
        for occ in &active.occluders {
            for h in [0.35f32, 0.9, 1.45] {
                let origin = pos + Vec3::Y * h;
                if ray_hits_box(origin, back, occ.min, occ.max) {
                    hidden = true;
                    if let Some(g) = occ.group {
                        if !groups.contains(&g) {
                            groups.push(g);
                        }
                    }
                    break;
                }
            }
        }
    }
    if let Ok((mut stf, mut vis)) = sil_q.single_mut() {
        stf.translation = pos + Vec3::new(0.0, 0.0, 0.001);
        *vis = if hidden { Visibility::Visible } else { Visibility::Hidden };
    }
    let _ = &mut std_mats;
    for (e, group, mat, ghosted, mut vis) in &mut ghost_q {
        let ghost = groups.contains(&group.0);
        match (mat, ghosted, ghost) {
            (Some(mut m), None, true) => {
                commands.entity(e).insert(Ghosted(m.0.clone()));
                m.0 = shared.painted_ghost.clone();
            }
            (Some(mut m), Some(orig), false) => {
                m.0 = orig.0.clone();
                commands.entity(e).remove::<Ghosted>();
            }
            (None, _, g) => {
                *vis = if g { Visibility::Hidden } else { Visibility::Inherited };
            }
            _ => {}
        }
    }
    if let Ok((mut ltf, mut light)) = lantern_q.single_mut() {
        ltf.translation = pos + Vec3::new(0.0, 1.6, 0.5);
        let night = !(375.0..=1095.0).contains(&game.minutes);
        light.intensity = match active.lighting {
            Some(LightingKind::Mine) => 26_000.0,
            Some(LightingKind::Outdoor) if night => 5_000.0,
            _ => 0.0,
        };
    }
}

fn ray_hits_box(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> bool {
    let mut t0 = 0.05f32;
    let mut t1 = 200.0f32;
    for a in 0..3 {
        let (o, d, lo, hi) = (origin[a], dir[a], min[a], max[a]);
        if d.abs() < 1e-6 {
            if o < lo || o > hi {
                return false;
            }
            continue;
        }
        let (mut ta, mut tb) = ((lo - o) / d, (hi - o) / d);
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
        }
        t0 = t0.max(ta);
        t1 = t1.min(tb);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// Tile reticle: yellow on the tile an action will affect, red when a cursor target is out of
/// reach. Hidden in menus and while a modal is open.
pub fn sync_reticle(time: Res<Time>, hover: Res<Hover>, ui: Res<UiState>, sim: Res<SimResource>, mut q: Query<(&Reticle, &mut Transform, &mut Visibility)>) {
    let show = ui.accepts_world_input() && !sim.game.modal_open() && sim.game.fishing.mode == FishingMode::Idle;
    let pulse = 1.0 + (time.elapsed_secs() * 4.5).sin() * 0.025;
    for (r, mut tf, mut vis) in &mut q {
        let Some((tx, ty)) = hover.tile else {
            *vis = Visibility::Hidden;
            continue;
        };
        let visible = show && r.blocked != hover.in_reach;
        *vis = if visible { Visibility::Visible } else { Visibility::Hidden };
        tf.translation = Vec3::new(tx as f32, 0.006, ty as f32);
        tf.scale = Vec3::new(pulse, 1.0, pulse);
    }
}

fn npc_material(sprites: &mut SpriteAssets, images: &mut Assets<Image>, std_mats: &mut Assets<StandardMaterial>, id: usize, clip: Clip, frame: u8, dir: u8) -> Handle<StandardMaterial> {
    let look = sprites.npc_looks[id];
    sprites
        .npc_mats
        .entry((id, clip, frame, dir))
        .or_insert_with(|| {
            let layer = pixelart::render_humanoid(&look, clip, frame, dir & 3, Extra::default());
            std_mats.add(sprite_material(images.add(make_pixel_art_image(CELL_W as u32, CELL_H as u32, layer.bytes()))))
        })
        .clone()
}

/// NPCs on the current map (sprites are cached per direction and walk frame).
#[allow(clippy::too_many_arguments)]
pub fn sync_npcs(
    mut commands: Commands,
    sim: Res<SimResource>,
    mut sprites: ResMut<SpriteAssets>,
    shared: Res<SharedMaterials>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut npc_q: Query<(&NpcSprite, &mut Transform, &mut MeshMaterial3d<StandardMaterial>, &mut Visibility), Without<NpcHeart>>,
    mut heart_q: Query<(&NpcHeart, &mut Transform, &mut Visibility), Without<NpcSprite>>,
    time: Res<Time>,
) {
    let game = &sim.game;
    if npc_q.is_empty() {
        for id in 0..NPC_COUNT {
            let mat = npc_material(&mut sprites, &mut images, &mut std_mats, id, Clip::Idle, 0, 0);
            commands
                .spawn((Name::new(format!("Npc_{}", NPCS[id].name)), NpcSprite { id }, Mesh3d(sprites.npc_mesh.clone()), MeshMaterial3d(mat), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden))
                .with_children(|p| {
                    p.spawn((Mesh3d(sprites.small_shadow.clone()), MeshMaterial3d(shared.shadow_disc.clone()), NotShadowCaster, Transform::from_xyz(0.0, 0.005, -0.06)));
                });
            commands.spawn((NpcHeart { id }, Mesh3d(sprites.heart_mesh.clone()), MeshMaterial3d(sprites.heart_mat.clone()), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden));
        }
        return;
    }
    for (npc, mut tf, mut mat, mut vis) in &mut npc_q {
        let n = &game.npcs[npc.id];
        if n.map != game.map {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Visible;
        tf.translation = sim_to_world(n.x, n.y + 4.0) + Vec3::Y * 0.01;
        // Villagers breathe while they stand and stride with the shared walk cycle.
        let (clip, frame) = if n.walk_anim > 0.0 { (Clip::Walk, Clip::Walk.frame_at_phase(n.walk_anim / 3.6)) } else { (Clip::Idle, Clip::Idle.frame_at(time.elapsed_secs() + npc.id as f32 * 0.37)) };
        let want = npc_material(&mut sprites, &mut images, &mut std_mats, npc.id, clip, frame, n.dir);
        if mat.0 != want {
            mat.0 = want;
        }
    }
    let t = time.elapsed_secs();
    for (h, mut tf, mut vis) in &mut heart_q {
        let n = &game.npcs[h.id];
        let show = n.map == game.map && NPCS[h.id].romanceable && n.points >= 200;
        *vis = if show { Visibility::Visible } else { Visibility::Hidden };
        if show {
            tf.translation = sim_to_world(n.x, n.y + 4.0) + Vec3::new(0.0, 2.05 + (t * 2.0 + h.id as f32).sin() * 0.05, -0.2);
            tf.rotation = Quat::from_rotation_x(-0.1);
        }
    }
}

/// Animals on the current map; entities follow purchases (count changes) and map changes.
#[allow(clippy::too_many_arguments)]
pub fn sync_animals(
    mut commands: Commands,
    sim: Res<SimResource>,
    mut sprites: ResMut<SpriteAssets>,
    shared: Res<SharedMaterials>,
    mut dyn_sync: ResMut<DynamicSync>,
    time: Res<Time>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    gate: Res<ImpactGate>,
    existing: Query<Entity, Or<(With<AnimalSprite>, With<AnimalEmote>)>>,
    mut animal_q: Query<(&AnimalSprite, &mut Transform, &mut MeshMaterial3d<StandardMaterial>, &mut Visibility), Without<AnimalEmote>>,
    mut emote_q: Query<(&AnimalEmote, &mut Transform, &mut Visibility), Without<AnimalSprite>>,
) {
    let game = &sim.game;
    let species_of = |k: AnimalKind| match k {
        AnimalKind::Chicken => Species::Chicken,
        AnimalKind::Cow => Species::Cow,
        AnimalKind::Sheep => Species::Sheep,
    };
    if dyn_sync.animal_count != game.animals.len() || existing.is_empty() && !game.animals.is_empty() {
        for e in &existing {
            commands.entity(e).despawn();
        }
        for (index, animal) in game.animals.iter().enumerate() {
            let sp = species_of(animal.kind);
            let mesh = sprites.animal_meshes[sp as usize].clone();
            let mat = animal_material(&mut sprites, &mut images, &mut std_mats, (sp, Act::Idle, 0, false, true, 0));
            let (rx, rz) = match sp {
                Species::Chicken => (0.2, 0.12),
                _ => (0.55, 0.24),
            };
            let shadow = sprites.small_shadow.clone();
            commands
                .spawn((Name::new(format!("Animal_{index}")), AnimalSprite { index }, Mesh3d(mesh), MeshMaterial3d(mat), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden))
                .with_children(|p| {
                    p.spawn((Mesh3d(shadow), MeshMaterial3d(shared.shadow_disc.clone()), NotShadowCaster, Transform::from_xyz(0.0, 0.005, -0.04).with_scale(Vec3::new(rx / 0.25, 1.0, rz / 0.15))));
                });
            commands.spawn((AnimalEmote { index }, Mesh3d(sprites.heart_mesh.clone()), MeshMaterial3d(sprites.heart_mat.clone()), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden));
        }
        dyn_sync.animal_count = game.animals.len();
        return;
    }
    let t = time.elapsed_secs();
    let hold = gate.closed(t);
    dyn_sync.animal_shown.resize(game.animals.len(), (true, false));
    for (i, animal) in game.animals.iter().enumerate() {
        if !hold {
            dyn_sync.animal_shown[i] = (animal.kind != AnimalKind::Sheep || animal.wool_days == 0, animal.emote_timer > 0.0);
        }
    }
    for (a, mut tf, mut mat, mut vis) in &mut animal_q {
        let Some(animal) = game.animals.get(a.index) else { continue };
        let (wool, react) = dyn_sync.animal_shown[a.index];
        if animal.map != game.map {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Visible;
        tf.translation = animal_feet(animal.x, animal.y) + Vec3::new(0.0, 0.01, 0.0);
        let sp = species_of(animal.kind);
        let right = animal.dir == 3 || animal.vx > 0.05;
        let moving = animal.vx.abs() + animal.vy.abs() > 0.05;
        let seed = a.index as f32 * 1.73;
        // Behaviour: walk while moving, a happy hop after care, otherwise graze/peck or rest.
        let (act, frame) = if react {
            (Act::React, ((t * 4.0) as u32 % 2) as u8)
        } else if moving {
            (Act::Walk, ((animal.anim_phase * 1.25) as u32 % 4) as u8)
        } else {
            let slot = ((t + seed) / 3.2).floor() as u32;
            let graze = (slot.wrapping_mul(2_654_435_761) ^ (a.index as u32 * 97)) % 5 < 2;
            if graze {
                let speed = if sp == Species::Chicken { 6.0 } else { 2.4 };
                let k = ((t + seed) * speed) as u32;
                (Act::Graze, if (t + seed).rem_euclid(3.2) < 0.3 { 0 } else { (1 + k % 3) as u8 })
            } else {
                (Act::Idle, (((t + seed) * 1.6) as u32 % 4) as u8)
            }
        };
        let variant = if sp == Species::Cow { (a.index % 3) as u8 } else { 0 };
        let want = animal_material(&mut sprites, &mut images, &mut std_mats, (sp, act, frame, right, wool, variant));
        if mat.0 != want {
            mat.0 = want;
        }
    }
    for (e, mut tf, mut vis) in &mut emote_q {
        let Some(animal) = game.animals.get(e.index) else { continue };
        let show = animal.map == game.map && dyn_sync.animal_shown.get(e.index).is_some_and(|s| s.1);
        *vis = if show { Visibility::Visible } else { Visibility::Hidden };
        if show {
            let h = if animal.kind == AnimalKind::Chicken { 1.05 } else { 1.65 };
            tf.translation = animal_feet(animal.x, animal.y) + Vec3::new(0.0, h + (t * 5.0).sin() * 0.04, -0.1);
        }
    }
}

fn animal_material(sprites: &mut SpriteAssets, images: &mut Assets<Image>, std_mats: &mut Assets<StandardMaterial>, key: (Species, Act, u8, bool, bool, u8)) -> Handle<StandardMaterial> {
    sprites
        .animal_mats
        .entry(key)
        .or_insert_with(|| {
            let (sp, act, frame, right, wool, variant) = key;
            let layer = creatures::render(sp, act, frame, right, wool, variant);
            let (w, h) = sp.cell();
            std_mats.add(sprite_material(images.add(make_pixel_art_image(w as u32, h as u32, layer.bytes()))))
        })
        .clone()
}

fn crop_stage(plot: &FarmPlot) -> usize {
    let Some(kind) = CropKind::from_u8(plot.crop) else { return 0 };
    if plot.harvest_ready {
        return 3;
    }
    let need = kind.def().days_to_grow.max(1);
    if plot.days_grown == 0 {
        0
    } else if plot.days_grown * 2 < need {
        1
    } else {
        2
    }
}

/// Crops and field obstacles on the farm, rebuilt per changed plot.
pub fn sync_plots(mut commands: Commands, sim: Res<SimResource>, sprites: Res<SpriteAssets>, active: Res<ActiveScene>, mut ds: ResMut<DynamicSync>, gate: Res<ImpactGate>, time: Res<Time>) {
    let game = &sim.game;
    // Crops and obstacles change on the tool's impact frame, not on the click.
    if !active.just_changed && gate.closed(time.elapsed_secs()) {
        return;
    }
    if active.just_changed {
        // Scene entities (including plot sprites) were despawned with the old scene.
        ds.plots.clear();
        ds.plot_entities.clear();
        ds.plots_ready = false;
    }
    if game.map != MapId::Farm || active.key.map(|k| k.map()) != Some(MapId::Farm) {
        return;
    }
    let n = game.farm_plots.len();
    if ds.plots_season != Some(game.season) {
        // Obstacles look different each season: redraw them all.
        ds.plots_season = Some(game.season);
        for e in ds.plot_entities.iter_mut().filter_map(|e| e.take()) {
            commands.entity(e).despawn();
        }
        ds.plots_ready = false;
    }
    if !ds.plots_ready {
        ds.plots = vec![FarmPlot::default(); n];
        ds.plot_entities = vec![None; n];
    }
    for idx in 0..n {
        let cur = game.farm_plots[idx];
        let prev = ds.plots[idx];
        let same = cur.has_crop == prev.has_crop && cur.crop == prev.crop && cur.harvest_ready == prev.harvest_ready && crop_stage(&cur) == crop_stage(&prev) && cur.obstacle == prev.obstacle;
        if ds.plots_ready && same {
            continue;
        }
        ds.plots[idx] = cur;
        if let Some(e) = ds.plot_entities[idx].take() {
            commands.entity(e).despawn();
        }
        let x = (idx % FARM_W) as f32 + 0.5;
        let z = (idx / FARM_W) as f32 + 0.56;
        let tf = Transform::from_xyz(x, 0.01, z);
        let entity = if cur.has_crop {
            let mat = sprites.crop_mats[(cur.crop as usize).min(CROP_COUNT - 1)][crop_stage(&cur)].clone();
            Some(commands.spawn((SceneEntity, Mesh3d(sprites.crop_mesh.clone()), MeshMaterial3d(mat), tf)).id())
        } else if (obstacle::WEED..=obstacle::EGG).contains(&cur.obstacle) {
            let o = cur.obstacle as usize;
            let si = game.season as usize;
            if let Some(m) = &sprites.obstacle_wind[si][o] {
                Some(commands.spawn((SceneEntity, Mesh3d(sprites.obstacle_mesh.clone()), MeshMaterial3d(m.clone()), tf)).id())
            } else {
                sprites.obstacle_rigid[si][o].as_ref().map(|m| commands.spawn((SceneEntity, Mesh3d(sprites.obstacle_mesh.clone()), MeshMaterial3d(m.clone()), tf)).id())
            }
        } else {
            None
        };
        ds.plot_entities[idx] = entity;
    }
    ds.plots_ready = true;
}

fn fnv(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(0x100000001b3);
}

/// Keeps the active map's terrain splat in step with tilled/watered soil and stone paths.
pub fn sync_splat(sim: Res<SimResource>, active: Res<ActiveScene>, mut ds: ResMut<DynamicSync>, mut images: ResMut<Assets<Image>>, gate: Res<ImpactGate>, time: Res<Time>) {
    let game = &sim.game;
    if !active.just_changed && gate.closed(time.elapsed_secs()) {
        return;
    }
    let Some(key) = active.key else { return };
    if key.map() != game.map {
        return;
    }
    let Some(splat) = &active.splat else { return };
    let mut sig = 0xcbf29ce484222325u64 ^ key.map as u64;
    if game.map == MapId::Farm {
        for (i, p) in game.farm_plots.iter().enumerate() {
            if p.tilled || p.watered {
                fnv(&mut sig, (i as u64) << 2 | (p.tilled as u64) << 1 | p.watered as u64);
            }
        }
        for d in &game.decorations {
            fnv(&mut sig, (d.map as u64) << 24 | (d.x as u64) << 16 | (d.y as u64) << 8 | d.kind as u64);
        }
    }
    if active.just_changed || sig != ds.splat_sig {
        ds.splat_sig = sig;
        if let Some(mut img) = images.get_mut(splat) {
            img.data = Some(build_splat_bytes(game, game.map));
        }
    }
}

/// Structures (scarecrows, sprinklers) and placed decorations on the farm and in the farmhouse.
#[allow(clippy::too_many_arguments)]
pub fn sync_placed(
    mut commands: Commands,
    sim: Res<SimResource>,
    active: Res<ActiveScene>,
    shared: Res<SharedMaterials>,
    mut ds: ResMut<DynamicSync>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let game = &sim.game;
    if active.key.map(|k| k.map()) != Some(game.map) {
        return;
    }
    let mut sig = 0xcbf29ce484222325u64 ^ game.map as u64;
    if game.map == MapId::Farm {
        for s in &game.structures {
            fnv(&mut sig, 1 << 32 | (s.x as u64) << 16 | (s.y as u64) << 8 | s.kind as u64);
        }
    }
    for d in game.decorations.iter().filter(|d| d.map == game.map) {
        fnv(&mut sig, 2 << 32 | (d.x as u64) << 16 | (d.y as u64) << 8 | d.kind as u64);
    }
    fnv(&mut sig, game.season as u64);
    if !active.just_changed && sig == ds.placed_sig {
        return;
    }
    ds.placed_sig = sig;
    let mut stale = std::mem::take(&mut ds.placed_entities);
    stale.append(&mut ds.placed_lights);
    for e in stale {
        if let Ok(mut ec) = commands.get_entity(e) {
            ec.despawn();
        }
    }
    let mut kit = Kit::default();
    let mut lights = Vec::new();
    if game.map == MapId::Farm {
        for s in &game.structures {
            push_structure(&mut kit, s.kind, s.x as f32, s.y as f32);
        }
    }
    for d in game.decorations.iter().filter(|d| d.map == game.map) {
        if let Some(l) = push_decoration(&mut kit, game, d.kind, d.x as i32, d.y as i32) {
            lights.push(l);
        }
    }
    let mut b = Batches::default();
    kit.flush("Placed", &mut b, &shared, None);
    let mut out = crate::scene::SceneBuild::new(active.key.unwrap(), Vec2::ZERO, LightingKind::Outdoor);
    b.finish(&mut meshes, &mut out);
    for m in out.meshes {
        let e = spawn_scene_mesh(&mut commands, &m);
        ds.placed_entities.push(e);
    }
    for pos in lights {
        let e = commands
            .spawn((SceneEntity, PointLight { color: Color::srgb(1.0, 0.8, 0.5), intensity: 7_000.0, range: 5.0, radius: 0.2, ..Default::default() }, Transform::from_translation(pos)))
            .id();
        ds.placed_lights.push(e);
    }
}

pub fn spawn_scene_mesh(commands: &mut Commands, m: &crate::scene::SceneMesh) -> Entity {
    let mut e = commands.spawn((SceneEntity, Name::new(m.name.clone()), Mesh3d(m.mesh.clone()), Transform::IDENTITY));
    match &m.mat {
        SceneMat::Std(h) => e.insert(MeshMaterial3d(h.clone())),
        SceneMat::Wind(h) => e.insert(MeshMaterial3d(h.clone())),
        SceneMat::Terrain(h) => e.insert(MeshMaterial3d(h.clone())),
        SceneMat::Water(h) => e.insert(MeshMaterial3d(h.clone())),
    };
    if !m.cast_shadows {
        e.insert(NotShadowCaster);
    }
    e.id()
}

/// Scarecrow (0), sprinkler (1) and advanced sprinkler (2).
fn push_structure(kit: &mut Kit, kind: u8, tx: f32, ty: f32) {
    let (cx, cz) = (tx + 0.5, ty + 0.5);
    match kind {
        0 => {
            let wood = c(0.50, 0.34, 0.20);
            kit.solid.push_box(Vec3::new(cx - 0.05, 0.0, cz - 0.05), Vec3::new(cx + 0.05, 1.55, cz + 0.05), wood);
            kit.solid.push_box(Vec3::new(cx - 0.55, 1.05, cz - 0.04), Vec3::new(cx + 0.55, 1.13, cz + 0.04), wood);
            kit.solid.push_box(Vec3::new(cx - 0.22, 0.75, cz - 0.12), Vec3::new(cx + 0.22, 1.2, cz + 0.12), c(0.42, 0.56, 0.78));
            kit.solid.push_foliage_lobe(Vec3::new(cx, 1.42, cz), Vec3::new(0.17, 0.17, 0.16), 4, 8, c(0.86, 0.74, 0.46), c(0.94, 0.84, 0.56), c(0.98, 0.90, 0.66), cx);
            kit.solid.push_tapered_cylinder(Vec3::new(cx, 1.52, cz), 0.06, 0.34, 0.32, 10, c(0.86, 0.64, 0.30), c(0.92, 0.72, 0.36));
            kit.solid.push_tapered_cylinder(Vec3::new(cx, 1.58, cz), 0.22, 0.16, 0.06, 10, c(0.86, 0.64, 0.30), c(0.92, 0.72, 0.36));
            for side in [-1.0f32, 1.0] {
                kit.canopy.push_foliage_lobe(Vec3::new(cx + side * 0.58, 1.09, cz), Vec3::new(0.08, 0.06, 0.06), 3, 5, c(0.86, 0.74, 0.40), c(0.94, 0.84, 0.50), c(0.98, 0.92, 0.6), cx + side);
            }
        }
        _ => {
            let metal = if kind == 2 { c(0.86, 0.72, 0.34) } else { c(0.62, 0.64, 0.68) };
            kit.solid.push_box(Vec3::new(cx - 0.2, 0.0, cz - 0.2), Vec3::new(cx + 0.2, 0.08, cz + 0.2), c(0.50, 0.48, 0.46));
            kit.gloss.push_tapered_cylinder(Vec3::new(cx, 0.08, cz), 0.34, 0.06, 0.05, 8, metal, metal);
            kit.gloss.push_tapered_cylinder(Vec3::new(cx, 0.42, cz), 0.08, 0.14, 0.08, 8, metal, shade_lift(metal));
            for i in 0..4 {
                let a = i as f32 * std::f32::consts::FRAC_PI_2 + 0.4;
                kit.gloss.push_beam(Vec3::new(cx, 0.46, cz), Vec3::new(cx + a.cos() * 0.16, 0.48, cz + a.sin() * 0.16), 0.025, metal);
            }
            if kind == 2 {
                kit.ember.push_box(Vec3::new(cx - 0.03, 0.5, cz - 0.03), Vec3::new(cx + 0.03, 0.56, cz + 0.03), c(0.5, 0.9, 1.0));
            }
        }
    }
}

fn shade_lift(col: [f32; 4]) -> [f32; 4] {
    kit::shade(col, 1.15)
}

/// Placed decorations: stone path (0), garden fence (1), rug (2), table (3), flowerpot (4),
/// lamp (5). Returns a light position for lamps.
fn push_decoration(kit: &mut Kit, game: &Game, kind: u8, tx: i32, ty: i32) -> Option<Vec3> {
    let (x, z) = (tx as f32, ty as f32);
    let (cx, cz) = (x + 0.5, z + 0.5);
    match kind {
        0 => {
            for (ox, oz, w) in [(0.08f32, 0.1f32, 0.4f32), (0.52, 0.12, 0.38), (0.12, 0.54, 0.36), (0.54, 0.56, 0.36)] {
                let k = 0.9 + hash2(x + ox, z + oz) * 0.2;
                kit.solid.push_box(Vec3::new(x + ox, -0.02, z + oz), Vec3::new(x + ox + w, 0.025, z + oz + w * 0.9), kit::shade(c(0.78, 0.74, 0.68), k));
            }
        }
        1 => {
            let same = |dx: i32, dy: i32| game.decorations.iter().any(|d| d.map == game.map && d.kind == 1 && d.x as i32 == tx + dx && d.y as i32 == ty + dy);
            kit::push_fence(kit, cx, cz, same(1, 0), same(0, 1));
        }
        2 => kit::push_rug(kit, x, z, 1.0, 1.0, c(0.30, 0.52, 0.68), c(0.94, 0.86, 0.62)),
        3 => {
            kit::push_table(kit, cx, cz, Some(c(0.96, 0.94, 0.86)));
        }
        4 => kit::push_potted_plant(kit, cx, cz, true),
        5 => return Some(kit::push_floor_lamp(kit, cx, cz) + Vec3::Y * 0.2),
        _ => {}
    }
    None
}

/// Eggs waiting in the coop's nesting boxes.
#[allow(clippy::too_many_arguments)]
pub fn sync_coop_eggs(mut commands: Commands, sim: Res<SimResource>, active: Res<ActiveScene>, shared: Res<SharedMaterials>, mut ds: ResMut<DynamicSync>, mut meshes: ResMut<Assets<Mesh>>, gate: Res<ImpactGate>, time: Res<Time>) {
    let game = &sim.game;
    if game.map != MapId::Coop || active.key.map(|k| k.map()) != Some(MapId::Coop) {
        return;
    }
    // An egg leaves the nest when the pick-up clip reaches it, not on the click.
    if !active.just_changed && gate.closed(time.elapsed_secs()) {
        return;
    }
    let mut sig = 0xcbf29ce484222325u64;
    for (i, &e) in game.coop_eggs.iter().enumerate() {
        if e != 0 {
            fnv(&mut sig, (i as u64) << 2 | e as u64);
        }
    }
    if !active.just_changed && sig == ds.eggs_sig {
        return;
    }
    ds.eggs_sig = sig;
    for e in ds.eggs_entities.drain(..) {
        if let Ok(mut ec) = commands.get_entity(e) {
            ec.despawn();
        }
    }
    let mut kit = Kit::default();
    for (i, &egg) in game.coop_eggs.iter().enumerate() {
        if egg == 0 {
            continue;
        }
        let (tx, ty) = ((i % INDOOR_W) as f32, (i / INDOOR_W) as f32);
        let col = if egg == 2 { c(1.0, 0.84, 0.30) } else { c(0.98, 0.95, 0.88) };
        let p = Vec3::new(tx + 0.5, 0.12, ty + 0.6);
        if egg == 2 {
            kit.ember.push_foliage_lobe(p, Vec3::new(0.11, 0.14, 0.11), 5, 8, col, col, WHITE, p.x);
        } else {
            kit.gloss.push_foliage_lobe(p, Vec3::new(0.11, 0.14, 0.11), 5, 8, kit::shade(col, 0.85), col, WHITE, p.x);
        }
    }
    let mut b = Batches::default();
    kit.flush("CoopEggs", &mut b, &shared, None);
    let mut out = crate::scene::SceneBuild::new(active.key.unwrap(), Vec2::ZERO, LightingKind::Interior);
    b.finish(&mut meshes, &mut out);
    for m in out.meshes {
        let e = spawn_scene_mesh(&mut commands, &m);
        ds.eggs_entities.push(e);
    }
}

/// Rocks, ores, gems, crystals, mushrooms, chests and stairs of the current mine floor.
#[allow(clippy::too_many_arguments)]
pub fn sync_mine_props(mut commands: Commands, sim: Res<SimResource>, active: Res<ActiveScene>, shared: Res<SharedMaterials>, mut ds: ResMut<DynamicSync>, mut meshes: ResMut<Assets<Mesh>>, gate: Res<ImpactGate>, time: Res<Time>) {
    let game = &sim.game;
    if game.map != MapId::Mine || active.key.map(|k| k.map()) != Some(MapId::Mine) {
        return;
    }
    // Rocks crack and break on the pickaxe's impact frame, not on the click.
    if !active.just_changed && gate.closed(time.elapsed_secs()) {
        return;
    }
    let mut sig = 0xcbf29ce484222325u64 ^ game.mine_floor as u64 ^ (game.mine_seed as u64) << 20;
    for i in 0..MINE_W * MINE_H {
        let t = game.mine_tiles[i];
        if (tiles::ROCK..=tiles::MUSHROOM).contains(&t) {
            fnv(&mut sig, (i as u64) << 16 | (t as u64) << 8 | game.mine_damage[i] as u64);
        }
    }
    if !active.just_changed && sig == ds.mine_sig {
        return;
    }
    ds.mine_sig = sig;
    ds.rebuilds += 1;
    for e in ds.mine_entities.drain(..) {
        if let Ok(mut ec) = commands.get_entity(e) {
            ec.despawn();
        }
    }
    let pal = mine_palette(game.mine_floor);
    let mut kit = Kit::default();
    for i in 0..MINE_W * MINE_H {
        let t = game.mine_tiles[i];
        if (tiles::ROCK..=tiles::MUSHROOM).contains(&t) && t != tiles::LIFT {
            push_mine_prop(&mut kit, t, (i % MINE_W) as i32, (i / MINE_W) as i32, game.mine_damage[i], &pal, game.mine_floor);
        }
    }
    let mut b = Batches::default();
    kit.flush("MineProps", &mut b, &shared, None);
    let mut out = crate::scene::SceneBuild::new(active.key.unwrap(), Vec2::ZERO, LightingKind::Mine);
    b.finish(&mut meshes, &mut out);
    for m in out.meshes {
        let e = spawn_scene_mesh(&mut commands, &m);
        ds.mine_entities.push(e);
    }
}

const CHUNK: i32 = 8;

/// In-bounds grass and wildflowers, rebuilt per 8x8 chunk when tiles or plots change so blades
/// never poke through tilled soil, crops, paths or placed decorations.
#[allow(clippy::too_many_arguments)]
pub fn sync_meadow(
    mut commands: Commands,
    sim: Res<SimResource>,
    active: Res<ActiveScene>,
    shared: Res<SharedMaterials>,
    profile: Res<GraphicsProfile>,
    mut ds: ResMut<DynamicSync>,
    mut meshes: ResMut<Assets<Mesh>>,
    gate: Res<ImpactGate>,
    time: Res<Time>,
) {
    let game = &sim.game;
    let Some(key) = active.key else { return };
    if active.just_changed {
        ds.meadow_sigs.clear();
    }
    // Grass cut or hoed away goes on the tool's impact frame; chunks still being built after a
    // scene switch carry on.
    let hold = !active.just_changed && gate.closed(time.elapsed_secs());
    let map = key.map();
    if map != game.map || !matches!(map, MapId::Farm | MapId::Town | MapId::Mountain) {
        return;
    }
    let (w, h) = game.map_dims(map);
    let (w, h) = (w as i32, h as i32);
    let mut field: Option<HeightField> = None;
    let tufts = profile.meadow_tufts_per_tile();
    let mut rebuilt = 0;
    for cy in 0..(h + CHUNK - 1) / CHUNK {
        for cx in 0..(w + CHUNK - 1) / CHUNK {
            if hold && ds.meadow_sigs.contains_key(&(cx, cy)) {
                continue;
            }
            let mut sig = 0xcbf29ce484222325u64 ^ game.season as u64;
            for ty in cy * CHUNK..((cy + 1) * CHUNK).min(h) {
                for tx in cx * CHUNK..((cx + 1) * CHUNK).min(w) {
                    let t = game.get_tile(map, tx, ty) as u64;
                    let p = if map == MapId::Farm {
                        let pl = game.farm_plots[(ty * w + tx) as usize];
                        (pl.tilled as u64) | (pl.has_crop as u64) << 1 | (pl.obstacle as u64) << 2
                    } else {
                        0
                    };
                    fnv(&mut sig, t << 8 | p);
                }
            }
            if let Some((old, e)) = ds.meadow_sigs.get(&(cx, cy)) {
                if *old == sig {
                    continue;
                }
                if let Ok(mut ec) = commands.get_entity(*e) {
                    ec.despawn();
                }
            }
            // Spread rebuilds over frames after a scene switch.
            if rebuilt >= 12 {
                ds.meadow_sigs.remove(&(cx, cy));
                continue;
            }
            rebuilt += 1;
            let field = field.get_or_insert_with(|| HeightField::new(game, map));
            let mut mb = MeshBuilder::default();
            for ty in cy * CHUNK..((cy + 1) * CHUNK).min(h) {
                for tx in cx * CHUNK..((cx + 1) * CHUNK).min(w) {
                    if map == MapId::Farm && game.farm_plots[(ty * w + tx) as usize].obstacle != obstacle::NONE {
                        continue;
                    }
                    kit::push_meadow_tile(&mut mb, game, map, field, tx, ty, tufts, game.season);
                }
            }
            let e = if mb.is_empty() {
                commands.spawn((SceneEntity, Transform::IDENTITY)).id()
            } else {
                commands
                    .spawn((SceneEntity, Name::new("MeadowChunk"), Mesh3d(meshes.add(mb.into_mesh())), MeshMaterial3d(shared.meadow_foliage_wind.clone()), NotShadowCaster, Transform::IDENTITY))
                    .id()
            };
            ds.meadow_sigs.insert((cx, cy), (sig, e));
        }
    }
}

/// Butterflies and sparrows from the simulation's critters.
pub fn sync_critters(mut commands: Commands, sim: Res<SimResource>, sprites: Res<SpriteAssets>, time: Res<Time>, mut q: Query<(&CritterSprite, &mut Transform, &mut Visibility, &mut Mesh3d, &mut MeshMaterial3d<StandardMaterial>)>) {
    let game = &sim.game;
    if q.is_empty() {
        for index in 0..game.critters.len() {
            commands.spawn((CritterSprite { index }, Mesh3d(sprites.butterfly_mesh.clone()), MeshMaterial3d(sprites.critter_mats[0].clone()), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden));
        }
        return;
    }
    let t = time.elapsed_secs();
    for (cs, mut tf, mut vis, mut mesh, mut mat) in &mut q {
        let cr = &game.critters[cs.index];
        if cr.map != game.map {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Visible;
        let base = sim_to_world(cr.x, cr.y);
        if cr.kind == 0 {
            mesh.0 = sprites.butterfly_mesh.clone();
            let ci = match cr.color & 0xFFFFFF {
                0xFF75A0 => 0,
                0xFFD447 => 1,
                0x70C8FF => 2,
                _ => 3,
            };
            mat.0 = sprites.critter_mats[ci].clone();
            let flap = (t * 14.0 + cr.phase).sin();
            tf.translation = base + Vec3::Y * (0.5 + cr.z / 16.0);
            tf.scale = Vec3::new(1.0, 1.0, 0.25 + flap.abs() * 0.75);
            tf.rotation = Quat::from_rotation_y(cr.vx.atan2(cr.vy));
        } else {
            mesh.0 = sprites.bird_mesh.clone();
            mat.0 = sprites.critter_mats[4].clone();
            tf.translation = base + Vec3::Y * (cr.z / 16.0);
            tf.scale = Vec3::ONE;
            tf.rotation = Quat::from_rotation_y(if cr.vx >= 0.0 { 0.0 } else { std::f32::consts::PI });
        }
    }
}

/// Fishing bobber and the "!" bite alert.
#[allow(clippy::too_many_arguments)]
pub fn sync_fishing(
    mut commands: Commands,
    sim: Res<SimResource>,
    sprites: Res<SpriteAssets>,
    shared: Res<SharedMaterials>,
    time: Res<Time>,
    anim: Res<PlayerAnim>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut bob_q: Query<(&mut Transform, &mut Visibility), (With<Bobber>, Without<BiteAlert>, Without<FishLine>)>,
    mut alert_q: Query<(&mut Transform, &mut Visibility), (With<BiteAlert>, Without<Bobber>, Without<FishLine>)>,
    mut line_q: Query<(&FishLine, &mut Transform, &mut Visibility), (Without<Bobber>, Without<BiteAlert>)>,
) {
    if bob_q.is_empty() {
        let mut b = MeshBuilder::default();
        b.push_foliage_lobe(Vec3::new(0.0, 0.06, 0.0), Vec3::new(0.09, 0.09, 0.09), 4, 8, c(0.9, 0.2, 0.2), c(0.95, 0.3, 0.25), WHITE, 1.0);
        commands.spawn((Bobber, Mesh3d(meshes.add(b.into_mesh())), MeshMaterial3d(shared.painted_gloss.clone()), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden));
        let mut a = MeshBuilder::default();
        a.push_box(Vec3::new(-0.05, 0.12, -0.02), Vec3::new(0.05, 0.5, 0.02), WHITE);
        a.push_box(Vec3::new(-0.05, 0.0, -0.02), Vec3::new(0.05, 0.08, 0.02), WHITE);
        commands.spawn((BiteAlert, Mesh3d(meshes.add(a.into_mesh())), MeshMaterial3d(sprites.heart_mat.clone()), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden));
        return;
    }
    let f = &sim.game.fishing;
    let active = f.mode != FishingMode::Idle;
    let t = time.elapsed_secs();
    let pos = sim_to_world(f.bobber_x, f.bobber_y) + Vec3::Y * (-0.1 + (t * 3.0).sin() * 0.02 - if f.mode == FishingMode::BiteAlert { 0.05 } else { 0.0 });
    if let Ok((mut tf, mut vis)) = bob_q.single_mut() {
        *vis = if active { Visibility::Visible } else { Visibility::Hidden };
        tf.translation = pos;
    }
    if let Ok((mut tf, mut vis)) = alert_q.single_mut() {
        *vis = if f.mode == FishingMode::BiteAlert { Visibility::Visible } else { Visibility::Hidden };
        tf.translation = pos + Vec3::Y * (0.5 + (t * 8.0).sin().abs() * 0.1);
    }
    // The line: from the rod tip to the bobber, sagging when slack and taut while reeling.
    let ends = match (active, anim.rod_tip) {
        (true, Some(tip)) => Some((tip, pos + Vec3::Y * 0.07)),
        _ => None,
    };
    let sag = match f.mode {
        FishingMode::WaitingBite => 0.35,
        FishingMode::BiteAlert => 0.12,
        _ => 0.05,
    };
    for (seg, mut tf, mut vis) in &mut line_q {
        let Some((a, b)) = ends else {
            *vis = Visibility::Hidden;
            continue;
        };
        let point = |k: f32| a.lerp(b, k) - Vec3::Y * (sag * 4.0 * k * (1.0 - k));
        let k0 = seg.0 as f32 / FISH_LINE_SEGMENTS as f32;
        let k1 = (seg.0 + 1) as f32 / FISH_LINE_SEGMENTS as f32;
        let (p0, p1) = (point(k0), point(k1));
        let d = p1 - p0;
        let len = d.length();
        if len < 1e-4 {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Visible;
        *tf = Transform::from_translation((p0 + p1) * 0.5).looking_to(d / len, Vec3::Y).with_scale(Vec3::new(1.0, 1.0, len));
    }
}

/// Rain streaks around the camera on rainy days outdoors.
pub fn sync_weather(mut commands: Commands, sim: Res<SimResource>, sprites: Res<SpriteAssets>, active: Res<ActiveScene>, profile: Res<GraphicsProfile>, time: Res<Time>, mut meshes: ResMut<Assets<Mesh>>, cam_q: Query<&MainCamera>, mut q: Query<(&RainDrop, &mut Transform, &mut Visibility)>) {
    if q.is_empty() {
        let mesh = meshes.add(Cuboid::new(0.015, 0.42, 0.015));
        let count = if *profile == GraphicsProfile::Web { 220 } else { 420 };
        for i in 0..count {
            commands.spawn((RainDrop { seed: i as f32 * 0.6180339 }, Mesh3d(mesh.clone()), MeshMaterial3d(sprites.rain_mat.clone()), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden));
        }
        return;
    }
    let raining = sim.game.weather == Weather::Rainy && active.lighting == Some(LightingKind::Outdoor);
    let focus = cam_q.single().map(|c| c.focus).unwrap_or(Vec3::ZERO);
    let t = time.elapsed_secs();
    for (d, mut tf, mut vis) in &mut q {
        if !raining {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Visible;
        let fx = (d.seed * 97.31).fract();
        let fz = (d.seed * 57.17).fract();
        let phase = (t * 1.6 + d.seed * 13.0).fract();
        tf.translation = focus + Vec3::new((fx - 0.5) * 30.0 - phase * 0.8, 9.0 * (1.0 - phase), (fz - 0.5) * 28.0);
        tf.rotation = Quat::from_rotation_z(0.12);
    }
}
