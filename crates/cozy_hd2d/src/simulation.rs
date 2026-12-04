//! Authoritative `Game` simulation bridge, 3D orthographic camera rig, 3D ground-plane cursor
//! raycast, nearest-neighbor sprite synchronization, ambient particles, and pastoral audio.

use std::time::Duration;

use bevy::{
    audio::{AudioPlayer, Pitch, PlaybackSettings},
    camera::{OrthographicProjection, Projection, ScalingMode},
    input::mouse::MouseWheel,
    prelude::*,
    window::PrimaryWindow,
};
use fazendinha_wasm::{
    hd2d_sprites::{
        render_animal_sprite, render_crop_atlas, render_farmer_cell, render_obstacle_sprite,
        CROP_CELL_H, CROP_CELL_W, PLAYER_CELL_H, PLAYER_CELL_W,
    },
    types::{
        Animal, AnimalKind, CropKind, FarmPlot, InvSlot, MapId, CROP_COUNT, HOTBAR_SIZE, ITEM_AXE,
        ITEM_FISHING_ROD, ITEM_HOE, ITEM_PICKAXE, ITEM_SCYTHE, ITEM_SEED_BASE, ITEM_WATERING_CAN,
        TILE,
    },
    world::{
        Game, FARM_H, FARM_W, SFX_CHICKEN, SFX_CHOP, SFX_COIN, SFX_COW, SFX_DOOR, SFX_EAT,
        SFX_ERROR, SFX_HARVEST, SFX_HEART, SFX_HOE, SFX_PICK, SFX_PLANT, SFX_SCYTHE, SFX_SHEEP,
        SFX_UPGRADE, SFX_WATER,
    },
};

use crate::{
    materials::{
        build_splat_bytes, make_pixel_art_image, SharedMaterials, WindExtension, WindMaterial,
        WindParams,
    },
    meshes::{build_contact_shadow_disc, build_grounded_sprite_quad, build_tile_selector_mesh},
};

/// Controlled ECS resource owning the real `Game` simulation without any `UnsafeCell` globals.
#[derive(Resource)]
pub struct SimResource {
    pub game: Game,
    pub time_paused: bool,
}

#[derive(Component)]
pub struct MainCameraRig {
    pub pitch_deg: f32,
    pub viewport_height: f32,
    pub smooth_focus: Vec3,
}

#[derive(Component)]
pub struct PlayerVisual {
    pub last_key: (u8, u8, u16, u8, u8),
}

#[derive(Component)]
pub struct TileSelectorVisual;

#[derive(Component)]
pub struct PlotSpriteEntity;

#[derive(Component)]
pub struct AnimalVisual {
    pub index: usize,
}

#[derive(Component)]
pub struct ChimneySmokePuff {
    pub phase: f32,
}

#[derive(Component)]
pub struct AmbientDrifter {
    pub home: Vec3,
    pub seed: f32,
}

#[derive(Resource)]
pub struct SpriteCache {
    pub player_image: Handle<Image>,
    pub _player_mat: Handle<StandardMaterial>,
    pub crop_mats: Vec<[Handle<WindMaterial>; 4]>,
    pub obstacle_wind_mats: [Option<Handle<WindMaterial>>; 8],
    pub obstacle_rigid_mats: [Option<Handle<StandardMaterial>>; 8],
    pub animal_mats: [[[Handle<StandardMaterial>; 2]; 2]; 3],
    pub crop_mesh: Handle<Mesh>,
    pub obstacle_mesh: Handle<Mesh>,
    pub _animal_mesh: Handle<Mesh>,
    pub _small_shadow_mesh: Handle<Mesh>,
}

#[derive(Resource)]
pub struct PlotSyncCache {
    pub plots: [FarmPlot; FARM_W * FARM_H],
    pub entities: [Option<Entity>; FARM_W * FARM_H],
    pub initialized: bool,
}

impl Default for PlotSyncCache {
    fn default() -> Self {
        Self {
            plots: [FarmPlot::default(); FARM_W * FARM_H],
            entities: [None; FARM_W * FARM_H],
            initialized: false,
        }
    }
}

#[derive(Resource)]
pub struct PastoralAudio {
    pub muted: bool,
    pub note_timer: f32,
    pub note_step: usize,
}

impl Default for PastoralAudio {
    fn default() -> Self {
        Self {
            muted: false,
            note_timer: 1.2,
            note_step: 0,
        }
    }
}

/// Curates a rich, immediately playable showcase state on `MapId::Farm` using real `Game` structures:
/// - Multi-stage crops (`stages 0..=3`) across Turnip, Strawberry, Tomato, Corn, Carrot & Sunflower.
/// - Distinct dry tilled soil vs watered dark glossy soil side-by-side.
/// - Open tillable meadow & starter tools/seeds in the 10-slot hotbar.
/// - Friendly Cow, Sheep & Chickens grazing in the fenced pasture and homestead yard.
pub fn create_showcase_game() -> Game {
    let mut game = Game::new();
    game.map = MapId::Farm;
    game.minutes = 570.0; // 09:30 AM — bright, welcoming morning sunlight!
    game.px = 9.5 * TILE as f32;
    game.py = 10.2 * TILE as f32;
    game.pdir = 0;

    // Equip a versatile, ready-to-play 10-slot hotbar
    let starter_bar: [(u16, u16); HOTBAR_SIZE] = [
        (ITEM_HOE, 1),
        (ITEM_WATERING_CAN, 1),
        (ITEM_SEED_BASE + CropKind::Turnip as u16, 20),
        (ITEM_SEED_BASE + CropKind::Strawberry as u16, 15),
        (ITEM_SEED_BASE + CropKind::Sunflower as u16, 15),
        (ITEM_SEED_BASE + CropKind::Tomato as u16, 15),
        (ITEM_SCYTHE, 1),
        (ITEM_AXE, 1),
        (ITEM_PICKAXE, 1),
        (ITEM_FISHING_ROD, 1),
    ];
    for (i, (item, count)) in starter_bar.into_iter().enumerate() {
        game.inv[i] = InvSlot { item, count };
    }
    game.selected_slot = 0;
    game.water_charges = game.max_water;

    // Clear random obstacles right around the kitchen garden (x 10..=18, y 8..=13) & west patch (x 4..=7, y 8..=13)
    for y in 8..=13 {
        for x in 4..=18 {
            if game.get_tile(MapId::Farm, x as i32, y as i32) == 0 {
                game.farm_plots[y * FARM_W + x] = FarmPlot::default();
            }
        }
    }

    // Showcase Garden Patch A (x 11..=16, y 9..=12): all 4 growth stages + watered vs dry tilled soil!
    let showcase_beds: &[(usize, usize, Option<(CropKind, u8, bool)>, bool)] = &[
        // Row y=9: Harvest-ready & flowering Strawberries + Turnips (watered!)
        (11, 9, Some((CropKind::Strawberry, 5, true)), true),
        (12, 9, Some((CropKind::Strawberry, 5, true)), true),
        (13, 9, Some((CropKind::Strawberry, 3, false)), true),
        (14, 9, Some((CropKind::Turnip, 4, true)), true),
        (15, 9, Some((CropKind::Turnip, 4, true)), true),
        (16, 9, Some((CropKind::Turnip, 2, false)), true),
        // Row y=10: Sunflowers & Tomatoes across stages 1..3 (mix of watered & dry for clear visual contrast!)
        (11, 10, Some((CropKind::Sunflower, 4, true)), true),
        (12, 10, Some((CropKind::Sunflower, 3, false)), true),
        (13, 10, Some((CropKind::Tomato, 6, true)), true),
        (14, 10, Some((CropKind::Tomato, 3, false)), false),
        (15, 10, Some((CropKind::Carrot, 2, false)), false),
        (16, 10, Some((CropKind::Carrot, 0, false)), false),
        // Row y=11: Fresh sprouts & empty tilled beds (dry vs watered) ready for planting/watering!
        (11, 11, Some((CropKind::Corn, 4, false)), true),
        (12, 11, Some((CropKind::Corn, 1, false)), true),
        (13, 11, None, true),
        (14, 11, None, true),
        (15, 11, None, false),
        (16, 11, None, false),
    ];

    for &(x, y, crop_opt, watered) in showcase_beds {
        let idx = y * FARM_W + x;
        let mut plot = FarmPlot {
            tilled: true,
            watered,
            ..Default::default()
        };
        if let Some((kind, days, ready)) = crop_opt {
            plot.has_crop = true;
            plot.crop = kind as u8;
            plot.days_grown = days;
            plot.harvest_ready = ready;
        }
        game.farm_plots[idx] = plot;
    }

    // Ensure lively farm animals are grazing outside on MapId::Farm!
    if game.animals.len() < 4 {
        game.animals.push(Animal {
            kind: AnimalKind::Sheep,
            name: "Nuvem",
            map: MapId::Farm,
            x: 33.5 * 16.0,
            y: 9.5 * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 0,
            move_timer: 1.5,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: true,
            wool_days: 0,
            affection: 180,
            emote_timer: 0.0,
            emote_kind: 0,
        });
        game.animals.push(Animal {
            kind: AnimalKind::Chicken,
            name: "Pipoca",
            map: MapId::Farm,
            x: 35.5 * 16.0,
            y: 10.5 * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 3,
            move_timer: 1.1,
            anim_phase: 0.4,
            fed_today: true,
            petted_today: false,
            product_ready: false,
            wool_days: 0,
            affection: 160,
            emote_timer: 0.0,
            emote_kind: 0,
        });
    }
    for (ai, animal) in game.animals.iter_mut().enumerate() {
        animal.map = MapId::Farm;
        let spots = [(30.5, 9.2), (35.2, 8.6), (33.0, 10.8), (29.2, 11.2)];
        let (sx, sy) = spots[ai % spots.len()];
        animal.x = sx * 16.0;
        animal.y = sy * 16.0;
    }

    game.morning_summary.clear();
    game.show_toast("Fazendinha Vale Verde HD-2D — Use WASD, Mouse e 1-0!");
    game
}

fn crop_visual_stage(plot: &FarmPlot) -> usize {
    let Some(kind) = CropKind::from_u8(plot.crop) else {
        return 0;
    };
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

pub fn setup_simulation_visuals(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    images: &mut Assets<Image>,
    std_mats: &mut Assets<StandardMaterial>,
    wind_mats: &mut Assets<WindMaterial>,
    shared: &SharedMaterials,
    game: &Game,
) -> SpriteCache {
    // 1. Tilted 40° Orthographic HD-2D Camera Rig
    let px = game.px / TILE as f32;
    let pz = game.py / TILE as f32;
    let focus = Vec3::new(px, 0.45, pz);
    let pitch_deg = 40.0f32;
    let dist = 36.0f32;
    let pitch_rad = pitch_deg.to_radians();
    let cam_pos = focus + Vec3::new(0.0, dist * pitch_rad.sin(), dist * pitch_rad.cos());

    commands.spawn((
        Name::new("Hd2dOrthographicCamera"),
        MainCameraRig {
            pitch_deg,
            viewport_height: 13.5,
            smooth_focus: focus,
        },
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection {
            near: 0.1,
            far: 140.0,
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 13.5,
            },
            ..OrthographicProjection::default_3d()
        }),
        Msaa::Sample4,
        Transform::from_translation(cam_pos).looking_at(focus, Vec3::Y),
    ));

    // 2. Crisp Nearest-Neighbor Player Sprite + Grounded Contact Shadow
    let init_rgba = render_farmer_cell(game.pdir, 0, ITEM_HOE, 1, None);
    let player_image = images.add(make_pixel_art_image(
        PLAYER_CELL_W as u32,
        PLAYER_CELL_H as u32,
        init_rgba,
    ));
    let player_mat = std_mats.add(StandardMaterial {
        base_color_texture: Some(player_image.clone()),
        alpha_mode: AlphaMode::Mask(0.5),
        perceptual_roughness: 0.85,
        reflectance: 0.12,
        cull_mode: None,
        ..Default::default()
    });

    // 40x40px cell -> crisp 2.15x2.15 tile proportions matching 3D doors & fences
    let player_quad = meshes.add(build_grounded_sprite_quad(2.15, 2.15));
    let player_shadow = meshes.add(build_contact_shadow_disc(0.28, 0.17));

    commands
        .spawn((
            Name::new("FarmerPlayer"),
            PlayerVisual {
                last_key: (game.pdir, 0, ITEM_HOE, 1, 0),
            },
            Mesh3d(player_quad),
            MeshMaterial3d(player_mat.clone()),
            Transform::from_xyz(px, 0.01, pz + (2.0 / 16.0)),
        ))
        .with_children(|parent| {
            parent.spawn((
                Mesh3d(player_shadow),
                MeshMaterial3d(shared.shadow_disc.clone()),
                Transform::from_xyz(0.0, 0.005, -0.08),
            ));
        });

    // 3. 3D Ground-Plane Tile Selector Reticle
    commands.spawn((
        Name::new("TileSelector3d"),
        TileSelectorVisual,
        Mesh3d(meshes.add(build_tile_selector_mesh())),
        MeshMaterial3d(shared.tile_selector.clone()),
        Transform::from_xyz(10.0, 0.0, 10.0),
    ));

    // 4. Pre-bake all 12x4 Crop Sprites with Wind Sway + Mask(0.5) Depth & Sun Shadows!
    let (atlas_rgba, atlas_w, _atlas_h) = render_crop_atlas();
    let mut crop_mats = Vec::with_capacity(CROP_COUNT);
    for col in 0..CROP_COUNT {
        let mut stage_arr: [Handle<WindMaterial>; 4] = [
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        ];
        for stage in 0..4 {
            let mut cell_bytes = vec![0u8; CROP_CELL_W * CROP_CELL_H * 4];
            for row in 0..CROP_CELL_H {
                let src_y = stage * CROP_CELL_H + row;
                let src_x = col * CROP_CELL_W;
                let src_off = (src_y * atlas_w as usize + src_x) * 4;
                let dst_off = row * CROP_CELL_W * 4;
                cell_bytes[dst_off..dst_off + CROP_CELL_W * 4]
                    .copy_from_slice(&atlas_rgba[src_off..src_off + CROP_CELL_W * 4]);
            }
            let img = images.add(make_pixel_art_image(
                CROP_CELL_W as u32,
                CROP_CELL_H as u32,
                cell_bytes,
            ));
            stage_arr[stage] = wind_mats.add(WindMaterial {
                base: StandardMaterial {
                    base_color_texture: Some(img),
                    alpha_mode: AlphaMode::Mask(0.5),
                    perceptual_roughness: 0.80,
                    reflectance: 0.16,
                    cull_mode: None,
                    ..Default::default()
                },
                extension: WindExtension {
                    wind: WindParams {
                        strength: if stage == 0 { 0.015 } else { 0.045 },
                        speed: 2.1,
                        anchor_y: 0.05,
                        height_scale: 0.95,
                    },
                },
            });
        }
        crop_mats.push(stage_arr);
    }

    // 5. Pre-bake Obstacle Sprites (1..=7)
    let mut obstacle_wind_mats: [Option<Handle<WindMaterial>>; 8] = Default::default();
    let mut obstacle_rigid_mats: [Option<Handle<StandardMaterial>>; 8] = Default::default();
    for obs in 1..=7u8 {
        let (rgba, w, h) = render_obstacle_sprite(obs);
        let img = images.add(make_pixel_art_image(w, h, rgba));
        let sways = matches!(obs, 1 | 5 | 6);
        if sways {
            obstacle_wind_mats[obs as usize] = Some(wind_mats.add(WindMaterial {
                base: StandardMaterial {
                    base_color_texture: Some(img),
                    alpha_mode: AlphaMode::Mask(0.5),
                    perceptual_roughness: 0.82,
                    reflectance: 0.15,
                    cull_mode: None,
                    ..Default::default()
                },
                extension: WindExtension {
                    wind: WindParams {
                        strength: 0.05,
                        speed: 2.2,
                        anchor_y: 0.02,
                        height_scale: 0.85,
                    },
                },
            }));
        } else {
            obstacle_rigid_mats[obs as usize] = Some(std_mats.add(StandardMaterial {
                base_color_texture: Some(img),
                alpha_mode: AlphaMode::Mask(0.5),
                perceptual_roughness: 0.85,
                reflectance: 0.16,
                cull_mode: None,
                ..Default::default()
            }));
        }
    }

    // 6. Pre-bake Animal Sprites (Chicken, Cow, Sheep x Left/Right x Bob)
    let kinds = [AnimalKind::Chicken, AnimalKind::Cow, AnimalKind::Sheep];
    let animal_mats = std::array::from_fn(|ki| {
        std::array::from_fn(|facing_right| {
            std::array::from_fn(|bob| {
                let (rgba, w, h) =
                    render_animal_sprite(kinds[ki], facing_right == 1, bob == 1, true);
                let img = images.add(make_pixel_art_image(w, h, rgba));
                std_mats.add(StandardMaterial {
                    base_color_texture: Some(img),
                    alpha_mode: AlphaMode::Mask(0.5),
                    perceptual_roughness: 0.85,
                    reflectance: 0.12,
                    cull_mode: None,
                    ..Default::default()
                })
            })
        })
    });

    let crop_mesh = meshes.add(build_grounded_sprite_quad(1.25, 1.46));
    let obstacle_mesh = meshes.add(build_grounded_sprite_quad(1.15, 1.15));
    let animal_mesh = meshes.add(build_grounded_sprite_quad(1.55, 1.32));
    let small_shadow_mesh = meshes.add(build_contact_shadow_disc(0.25, 0.15));

    // Spawn wandering farm animals!
    for (idx, animal) in game.animals.iter().enumerate() {
        let ax = animal.x / TILE as f32;
        let az = animal.y / TILE as f32;
        let ki = match animal.kind {
            AnimalKind::Chicken => 0,
            AnimalKind::Cow => 1,
            AnimalKind::Sheep => 2,
        };
        commands
            .spawn((
                Name::new(format!("FarmAnimal_{idx}")),
                AnimalVisual { index: idx },
                Mesh3d(animal_mesh.clone()),
                MeshMaterial3d(animal_mats[ki][1][0].clone()),
                Transform::from_xyz(ax, 0.01, az),
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh3d(small_shadow_mesh.clone()),
                    MeshMaterial3d(shared.shadow_disc.clone()),
                    Transform::from_xyz(0.0, 0.005, -0.05),
                ));
            });
    }

    // 7. Cozy Chimney Smoke Puffs & Valley Fireflies / Floating Blossom Motes!
    let puff_mesh = meshes.add(Sphere::new(0.16).mesh().ico(1).unwrap());
    for i in 0..6 {
        commands.spawn((
            ChimneySmokePuff {
                phase: i as f32 / 6.0,
            },
            Mesh3d(puff_mesh.clone()),
            MeshMaterial3d(shared.smoke_puff.clone()),
            Transform::from_xyz(4.84, 5.5, 4.65),
        ));
    }

    let mote_mesh = meshes.add(Sphere::new(0.045).mesh().ico(1).unwrap());
    let drifter_spots = [
        Vec3::new(6.5, 0.6, 24.5),
        Vec3::new(8.8, 0.7, 26.2),
        Vec3::new(10.4, 0.8, 14.5),
        Vec3::new(12.5, 0.7, 9.8),
        Vec3::new(15.2, 0.9, 10.4),
        Vec3::new(18.5, 0.8, 7.2),
        Vec3::new(22.0, 0.9, 8.5),
        Vec3::new(7.5, 0.7, 8.8),
        Vec3::new(29.5, 0.8, 9.5),
        Vec3::new(35.0, 0.7, 10.0),
        Vec3::new(40.2, 0.8, 14.8),
        Vec3::new(5.2, 0.8, 19.5),
    ];
    for (i, &home) in drifter_spots.iter().enumerate() {
        commands.spawn((
            AmbientDrifter {
                home,
                seed: i as f32 * 2.37,
            },
            Mesh3d(mote_mesh.clone()),
            MeshMaterial3d(shared.firefly_glow.clone()),
            Transform::from_translation(home),
        ));
    }

    SpriteCache {
        player_image,
        _player_mat: player_mat,
        crop_mats,
        obstacle_wind_mats,
        obstacle_rigid_mats,
        animal_mats,
        crop_mesh,
        obstacle_mesh,
        _animal_mesh: animal_mesh,
        _small_shadow_mesh: small_shadow_mesh,
    }
}

/// Projects the mouse cursor onto the 3D ground plane (`Y = 0.0`) for exact tile selection,
/// processes movement, hotbar, tool usage, sleep/day-advance, and lighting presets.
pub fn handle_input_and_step_sim(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_btns: Res<ButtonInput<MouseButton>>,
    mut wheel_ev: MessageReader<MouseWheel>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut cam_q: Query<(&Camera, &GlobalTransform, &mut Projection, &mut MainCameraRig)>,
    mut sim: ResMut<SimResource>,
    mut audio_state: ResMut<PastoralAudio>,
) {
    let dt = time.delta_secs();

    // Hotbar number keys 1..9, 0
    let digit_keys = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
        KeyCode::Digit0,
    ];
    for (slot, &kc) in digit_keys.iter().enumerate() {
        if keys.just_pressed(kc) {
            sim.game.selected_slot = slot;
        }
    }
    for ev in wheel_ev.read() {
        if ev.y > 0.05 {
            sim.game.selected_slot = (sim.game.selected_slot + HOTBAR_SIZE - 1) % HOTBAR_SIZE;
        } else if ev.y < -0.05 {
            sim.game.selected_slot = (sim.game.selected_slot + 1) % HOTBAR_SIZE;
        }
    }

    // Time-of-day quick presets (F5 Dawn, F6 Noon, F7 Sunset, F8 Night, P pause clock)
    if keys.just_pressed(KeyCode::F5) {
        sim.game.minutes = 375.0; // 06:15 Amanhecer rosado
        sim.game.show_toast("Iluminação: Amanhecer (06:15)");
    }
    if keys.just_pressed(KeyCode::F6) {
        sim.game.minutes = 750.0; // 12:30 Meio-dia luminoso
        sim.game.show_toast("Iluminação: Meio-Dia Solar (12:30)");
    }
    if keys.just_pressed(KeyCode::F7) {
        sim.game.minutes = 1065.0; // 17:45 Entardecer pêssego
        sim.game.show_toast("Iluminação: Entardecer (17:45)");
    }
    if keys.just_pressed(KeyCode::F8) {
        sim.game.minutes = 1260.0; // 21:00 Noite azulada aconchegante
        sim.game.show_toast("Iluminação: Noite Tranquila (21:00)");
    }
    if keys.just_pressed(KeyCode::KeyP) {
        sim.time_paused = !sim.time_paused;
        let msg = if sim.time_paused {
            "Relógio solar pausado"
        } else {
            "Relógio solar retomado"
        };
        sim.game.show_toast(msg);
    }
    if keys.just_pressed(KeyCode::KeyM) {
        audio_state.muted = !audio_state.muted;
        let msg = if audio_state.muted {
            "Áudio silenciado (M)"
        } else {
            "Áudio pastoral ativado (M)"
        };
        sim.game.show_toast(msg);
    }

    // Rest until morning (N key) so players can watch watered crops grow overnight!
    if keys.just_pressed(KeyCode::KeyN) {
        rest_until_morning(&mut sim.game);
    }

    // Smooth camera zoom (+ / - or Z / X)
    if let Ok((camera, cam_gtf, mut proj, mut rig)) = cam_q.single_mut() {
        let zoom_delta = if keys.pressed(KeyCode::Equal) || keys.pressed(KeyCode::KeyZ) {
            -7.5 * dt
        } else if keys.pressed(KeyCode::Minus) || keys.pressed(KeyCode::KeyX) {
            7.5 * dt
        } else {
            0.0
        };
        if zoom_delta != 0.0 {
            rig.viewport_height = (rig.viewport_height + zoom_delta).clamp(9.0, 20.0);
            if let Projection::Orthographic(ref mut ortho) = *proj {
                ortho.scaling_mode = ScalingMode::FixedVertical {
                    viewport_height: rig.viewport_height,
                };
            }
        }

        // Raycast cursor onto 3D ground plane Y = 0.0 for exact visual-to-simulation tile selection!
        let mut cursor_set = false;
        if let Ok(window) = window_q.single() {
            if let Some(cursor_pos) = window.cursor_position() {
                if let Ok(ray) = camera.viewport_to_world(cam_gtf, cursor_pos) {
                    if let Some(dist) =
                        ray.intersect_plane(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))
                    {
                        let hit = ray.get_point(dist);
                        let tx = hit.x.floor() as i32;
                        let ty = hit.z.floor() as i32;
                        if tx >= 0 && ty >= 0 && tx < FARM_W as i32 && ty < FARM_H as i32 {
                            // Keep tool selection within natural reach (2 tiles) or highlight hovered tile
                            let ptx = (sim.game.px / TILE as f32).floor() as i32;
                            let pty = (sim.game.py / TILE as f32).floor() as i32;
                            if (tx - ptx).abs() <= 2 && (ty - pty).abs() <= 2 {
                                sim.game.hover_tx = tx;
                                sim.game.hover_ty = ty;
                                cursor_set = true;
                            }
                        }
                    }
                }
            }
        }
        if !cursor_set {
            let (ftx, fty) = sim.game.front_tile();
            sim.game.hover_tx = ftx.clamp(0, FARM_W as i32 - 1);
            sim.game.hover_ty = fty.clamp(0, FARM_H as i32 - 1);
        }
    }

    // Directional WASD / Arrow movement mask
    let mut mask = 0u8;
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
    sim.game.input_mask = mask;

    // Primary tool/seed action (Left Click or Space)
    if mouse_btns.just_pressed(MouseButton::Left) || keys.just_pressed(KeyCode::Space) {
        let tx = sim.game.hover_tx;
        let ty = sim.game.hover_ty;
        // Face toward clicked tile if adjacent
        let ptx = (sim.game.px / TILE as f32).floor() as i32;
        let pty = (sim.game.py / TILE as f32).floor() as i32;
        let dx = tx - ptx;
        let dy = ty - pty;
        if dx != 0 || dy != 0 {
            if dx.abs() > dy.abs() {
                sim.game.pdir = if dx > 0 { 3 } else { 2 };
            } else {
                sim.game.pdir = if dy > 0 { 0 } else { 1 };
            }
        }
        sim.game.use_active_item(tx, ty);
    }

    // Secondary interact / harvest / ship / sleep at Farmhouse door (Right Click or E)
    if mouse_btns.just_pressed(MouseButton::Right) || keys.just_pressed(KeyCode::KeyE) {
        let ptx = (sim.game.px / TILE as f32).floor() as i32;
        let pty = (sim.game.py / TILE as f32).floor() as i32;
        // Check if standing right at Farmhouse front porch door (x in 7..=9, y in 6..=8)
        if (7..=9).contains(&ptx) && (6..=8).contains(&pty) && sim.game.pdir == 1 {
            rest_until_morning(&mut sim.game);
        } else {
            // Try harvesting hovered tile first if within reach, else general interact()
            let htx = sim.game.hover_tx;
            let hty = sim.game.hover_ty;
            sim.game.interact();
            if sim.game.map != MapId::Farm {
                // Keep demo focused on the 3D outdoor farm area
                if sim.game.map == MapId::Farmhouse {
                    rest_until_morning(&mut sim.game);
                } else {
                    sim.game.map = MapId::Farm;
                    sim.game.px = (ptx as f32 + 0.5) * TILE as f32;
                    sim.game.py = ((pty + 1).min(30) as f32 + 0.5) * TILE as f32;
                    sim.game
                        .show_toast("Área experimental HD-2D: Fazenda Vale Verde");
                }
            } else {
                // Also support right-clicking directly on a ready crop at (htx, hty)
                let idx = (hty.clamp(0, FARM_H as i32 - 1) as usize) * FARM_W
                    + (htx.clamp(0, FARM_W as i32 - 1) as usize);
                if sim.game.farm_plots[idx].harvest_ready
                    && (htx - ptx).abs() <= 2
                    && (hty - pty).abs() <= 2
                {
                    let prev_slot = sim.game.selected_slot;
                    sim.game.use_active_item(htx, hty);
                    sim.game.selected_slot = prev_slot;
                }
            }
        }
    }

    // Step the authoritative Rust Game simulation!
    let saved_minutes = sim.game.minutes;
    sim.game.active_shop = 0;
    sim.game.active_dialogue_npc = -1;
    sim.game.kitchen_open = false;
    if !sim.game.morning_summary.is_empty() {
        let summary = sim.game.morning_summary.clone();
        sim.game.morning_summary.clear();
        sim.game.show_toast(&summary);
    }

    sim.game.tick(dt);

    if sim.time_paused {
        sim.game.minutes = saved_minutes;
    }

    // Keep player inside the playable 3D Farm area if walking past the eastern town border
    if sim.game.map != MapId::Farm {
        sim.game.map = MapId::Farm;
        sim.game.px = 42.2 * TILE as f32;
        sim.game.py = 15.5 * TILE as f32;
        sim.game
            .show_toast("Demonstração HD-2D concentrada na Fazenda Vale Verde!");
    }
}

fn rest_until_morning(game: &mut Game) {
    game.advance_day(false);
    game.map = MapId::Farm;
    game.px = 8.5 * TILE as f32;
    game.py = 8.0 * TILE as f32;
    game.pdir = 0;
    let msg = if !game.morning_summary.is_empty() {
        let s = game.morning_summary.replace('\n', " • ");
        game.morning_summary.clear();
        s
    } else {
        format!(
            "Bom dia! {} Dia {} — plantações regadas cresceram!",
            game.season.name(),
            game.day
        )
    };
    game.show_toast(&msg);
}

/// Smoothly glides the orthographic camera rig without input lag and syncs sprites, plots & particles.
pub fn sync_world_visuals(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<SimResource>,
    sprite_cache: Res<SpriteCache>,
    shared: Res<SharedMaterials>,
    mut plot_cache: ResMut<PlotSyncCache>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut cam_q: Query<(&mut Transform, &mut MainCameraRig), Without<PlayerVisual>>,
    mut player_q: Query<(&mut Transform, &mut PlayerVisual)>,
    mut selector_q: Query<
        &mut Transform,
        (
            With<TileSelectorVisual>,
            Without<PlayerVisual>,
            Without<MainCameraRig>,
        ),
    >,
    mut animal_q: Query<
        (
            &mut Transform,
            &mut MeshMaterial3d<StandardMaterial>,
            &mut Visibility,
            &AnimalVisual,
        ),
        (
            Without<PlayerVisual>,
            Without<TileSelectorVisual>,
            Without<MainCameraRig>,
        ),
    >,
    mut smoke_q: Query<
        (&mut Transform, &mut ChimneySmokePuff),
        (
            Without<PlayerVisual>,
            Without<TileSelectorVisual>,
            Without<MainCameraRig>,
            Without<AnimalVisual>,
        ),
    >,
    mut drifter_q: Query<
        (&mut Transform, &AmbientDrifter),
        (
            Without<PlayerVisual>,
            Without<TileSelectorVisual>,
            Without<MainCameraRig>,
            Without<AnimalVisual>,
            Without<ChimneySmokePuff>,
        ),
    >,
) {
    let dt = time.delta_secs();
    let elapsed = time.elapsed_secs();
    let game = &sim.game;

    let px = game.px / TILE as f32;
    let pz = game.py / TILE as f32;

    // 1. Update Player Transform & Dynamic Nearest-Neighbor Sprite (only when frame/tool changes!)
    if let Ok((mut ptf, mut pvis)) = player_q.single_mut() {
        ptf.translation = Vec3::new(px, 0.01, pz + (2.0 / 16.0));

        let walk_frame = if game.input_mask == 0 {
            0u8
        } else {
            ((game.walk_anim * 1.6) as u8 % 4).max(1)
        };
        let held_item = game.inv[game.selected_slot].item;
        let tool_tier = if (1..=5).contains(&held_item) {
            game.tool_levels[(held_item - 1) as usize]
        } else {
            1
        };
        let swing_bucket = if game.swing_timer > 0.0 {
            let prog = (1.0 - (game.swing_timer / 0.24)).clamp(0.0, 1.0);
            1 + (prog * 5.0).round() as u8
        } else {
            0
        };
        let key = (game.pdir, walk_frame, held_item, tool_tier, swing_bucket);
        if key != pvis.last_key {
            pvis.last_key = key;
            let swing_opt = if swing_bucket > 0 {
                Some(((swing_bucket - 1) as f32 / 5.0).clamp(0.0, 1.0))
            } else {
                None
            };
            let rgba = render_farmer_cell(game.pdir, walk_frame, held_item, tool_tier, swing_opt);
            if let Some(mut img) = images.get_mut(&sprite_cache.player_image) {
                img.data = Some(rgba);
            }
        }
    }

    // 2. Smoothly follow Player with Tilted Orthographic Camera
    if let Ok((mut cam_tf, mut rig)) = cam_q.single_mut() {
        let clamped_x = px.clamp(6.5, FARM_W as f32 - 6.5);
        let clamped_z = pz.clamp(5.0, FARM_H as f32 - 4.5);
        let desired_focus = Vec3::new(clamped_x, 0.45, clamped_z);
        let alpha = 1.0 - (-12.0 * dt).exp();
        rig.smooth_focus = rig.smooth_focus.lerp(desired_focus, alpha);

        let dist = 36.0f32;
        let pitch_rad = rig.pitch_deg.to_radians();
        let cam_pos =
            rig.smooth_focus + Vec3::new(0.0, dist * pitch_rad.sin(), dist * pitch_rad.cos());
        *cam_tf = Transform::from_translation(cam_pos).looking_at(rig.smooth_focus, Vec3::Y);
    }

    // 3. Update 3D Tile Selector Reticle
    if let Ok(mut sel_tf) = selector_q.single_mut() {
        let pulse = 1.0 + (elapsed * 4.5).sin() * 0.025;
        sel_tf.translation = Vec3::new(game.hover_tx as f32, 0.005, game.hover_ty as f32);
        sel_tf.scale = Vec3::new(pulse, 1.0, pulse);
    }

    // 4. Incrementally Sync Farm Plots (Splat Map + Crop / Obstacle 3D Sprites)
    let mut splat_dirty = !plot_cache.initialized;
    for idx in 0..(FARM_W * FARM_H) {
        let cur = game.farm_plots[idx];
        let prev = plot_cache.plots[idx];
        let same = cur.tilled == prev.tilled
            && cur.watered == prev.watered
            && cur.has_crop == prev.has_crop
            && cur.crop == prev.crop
            && cur.days_grown == prev.days_grown
            && cur.harvest_ready == prev.harvest_ready
            && cur.obstacle == prev.obstacle;
        if !plot_cache.initialized || !same {
            if !plot_cache.initialized || cur.tilled != prev.tilled || cur.watered != prev.watered {
                splat_dirty = true;
            }
            plot_cache.plots[idx] = cur;

            if let Some(old_ent) = plot_cache.entities[idx].take() {
                commands.entity(old_ent).despawn();
            }

            let tx = (idx % FARM_W) as f32 + 0.5;
            let tz = (idx / FARM_W) as f32 + 0.56;

            if cur.has_crop {
                let col = (cur.crop as usize).min(CROP_COUNT - 1);
                let stage = crop_visual_stage(&cur);
                let mat = sprite_cache.crop_mats[col][stage].clone();
                let ent = commands
                    .spawn((
                        PlotSpriteEntity,
                        Mesh3d(sprite_cache.crop_mesh.clone()),
                        MeshMaterial3d(mat),
                        Transform::from_xyz(tx, 0.01, tz),
                    ))
                    .id();
                plot_cache.entities[idx] = Some(ent);
            } else if cur.obstacle >= 1 && cur.obstacle <= 7 {
                let obs = cur.obstacle as usize;
                if let Some(ref wmat) = sprite_cache.obstacle_wind_mats[obs] {
                    let ent = commands
                        .spawn((
                            PlotSpriteEntity,
                            Mesh3d(sprite_cache.obstacle_mesh.clone()),
                            MeshMaterial3d(wmat.clone()),
                            Transform::from_xyz(tx, 0.01, tz),
                        ))
                        .id();
                    plot_cache.entities[idx] = Some(ent);
                } else if let Some(ref rmat) = sprite_cache.obstacle_rigid_mats[obs] {
                    let ent = commands
                        .spawn((
                            PlotSpriteEntity,
                            Mesh3d(sprite_cache.obstacle_mesh.clone()),
                            MeshMaterial3d(rmat.clone()),
                            Transform::from_xyz(tx, 0.01, tz),
                        ))
                        .id();
                    plot_cache.entities[idx] = Some(ent);
                }
            }
        }
    }
    plot_cache.initialized = true;

    if splat_dirty {
        if let Some(mut splat_img) = images.get_mut(&shared.splat_image) {
            splat_img.data = Some(build_splat_bytes(game));
        }
    }

    // 5. Update Wandering Farm Animals
    for (mut atf, mut amat, mut vis, avis) in &mut animal_q {
        if let Some(animal) = game.animals.get(avis.index) {
            if animal.map == MapId::Farm {
                *vis = Visibility::Visible;
                atf.translation =
                    Vec3::new(animal.x / TILE as f32, 0.01, animal.y / TILE as f32 + 0.12);
                let ki = match animal.kind {
                    AnimalKind::Chicken => 0,
                    AnimalKind::Cow => 1,
                    AnimalKind::Sheep => 2,
                };
                let facing_right = usize::from(animal.dir == 3 || animal.vx > 0.05);
                let moving = animal.vx.abs() + animal.vy.abs() > 0.05;
                let bob = usize::from(moving && ((animal.anim_phase * 2.0) as u32 % 2 == 1));
                amat.0 = sprite_cache.animal_mats[ki][facing_right][bob].clone();
            } else {
                *vis = Visibility::Hidden;
            }
        }
    }

    // 6. Animate Cozy Chimney Smoke & Floating Blossom Motes / Night Fireflies!
    for (mut stf, mut puff) in &mut smoke_q {
        puff.phase = (puff.phase + dt * 0.24).fract();
        let p = puff.phase;
        let rise = p * 2.4;
        let drift_x = p * 0.85 + (elapsed * 1.4 + p * 6.0).sin() * 0.12;
        let drift_z = -p * 0.25;
        let scale = (0.45 + p * 1.15) * (1.0 - p * 0.65);
        stf.translation = Vec3::new(4.84 + drift_x, 5.48 + rise, 4.65 + drift_z);
        stf.scale = Vec3::splat(scale.max(0.05));
    }

    let is_evening = !(375.0..=1095.0).contains(&game.minutes);
    if let Some(mut ff_mat) = std_mats.get_mut(&shared.firefly_glow) {
        if is_evening {
            ff_mat.base_color = Color::srgba(0.98, 0.92, 0.42, 0.92);
            ff_mat.emissive = LinearRgba::rgb(3.2, 2.5, 0.45);
        } else {
            // Soft sunlit floating spring pollen / blossom petals during daytime!
            ff_mat.base_color = Color::srgba(1.0, 0.88, 0.92, 0.72);
            ff_mat.emissive = LinearRgba::rgb(0.45, 0.36, 0.38);
        }
    }
    for (mut dtf, drifter) in &mut drifter_q {
        let t = elapsed * 0.9 + drifter.seed;
        dtf.translation = drifter.home
            + Vec3::new(
                (t * 0.8).sin() * 0.85,
                (t * 1.3).cos() * 0.28 + 0.15,
                (t * 0.65).cos() * 0.75,
            );
        let pulse = 0.75 + (t * 3.2).sin() * 0.30;
        dtf.scale = Vec3::splat(pulse);
    }
}

/// Synthesizes gentle pastoral acoustic notes and responsive tool SFX using Bevy's built-in `Pitch` source.
pub fn update_pastoral_audio(
    mut commands: Commands,
    time: Res<Time>,
    mut sim: ResMut<SimResource>,
    mut audio_state: ResMut<PastoralAudio>,
    mut pitches: ResMut<Assets<Pitch>>,
) {
    // Always drain SFX queue so it never backlogs while muted
    loop {
        let sfx = sim.game.pop_sfx();
        if sfx == 0 {
            break;
        }
        if audio_state.muted {
            continue;
        }
        let (freq, ms) = match sfx {
            SFX_HOE => (185.0, 75),
            SFX_WATER => (520.0, 95),
            SFX_PLANT => (440.0, 65),
            SFX_HARVEST => (660.0, 110),
            SFX_SCYTHE => (350.0, 65),
            SFX_CHOP => (155.0, 85),
            SFX_PICK => (295.0, 70),
            SFX_COIN | SFX_UPGRADE => (784.0, 120),
            SFX_HEART => (698.0, 130),
            SFX_COW => (146.0, 180),
            SFX_CHICKEN => (880.0, 70),
            SFX_SHEEP => (262.0, 140),
            SFX_DOOR => (247.0, 90),
            SFX_EAT => (494.0, 95),
            SFX_ERROR => (130.0, 110),
            _ => (392.0, 60),
        };
        commands.spawn((
            AudioPlayer(pitches.add(Pitch::new(freq, Duration::from_millis(ms)))),
            PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(0.11)),
        ));
    }

    if audio_state.muted {
        return;
    }

    // Gentle sunlit C-major / G-major pastoral pentatonic breeze chimes
    audio_state.note_timer -= time.delta_secs();
    if audio_state.note_timer <= 0.0 {
        const MELODY: &[(f32, f32, u64)] = &[
            (523.25, 1.8, 220), // C5
            (659.25, 1.4, 200), // E5
            (783.99, 2.2, 260), // G5
            (659.25, 1.6, 200), // E5
            (587.33, 1.5, 210), // D5
            (493.88, 2.6, 250), // B4
            (392.00, 2.8, 260), // G4
            (440.00, 1.9, 210), // A4
        ];
        let (freq, wait, dur_ms) = MELODY[audio_state.note_step % MELODY.len()];
        audio_state.note_step = audio_state.note_step.wrapping_add(1);
        audio_state.note_timer = wait;

        commands.spawn((
            AudioPlayer(pitches.add(Pitch::new(freq, Duration::from_millis(dur_ms)))),
            PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(0.035)),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn showcase_farm_contains_all_crop_stages_and_dry_vs_watered_soil() {
        let mut game = create_showcase_game();
        let mut stages_seen = [false; 4];
        let mut has_dry_tilled = false;
        let mut has_wet_tilled = false;

        for plot in &game.farm_plots {
            if plot.tilled {
                if plot.watered {
                    has_wet_tilled = true;
                } else {
                    has_dry_tilled = true;
                }
            }
            if plot.has_crop {
                stages_seen[crop_visual_stage(plot)] = true;
            }
        }

        assert!(has_dry_tilled && has_wet_tilled, "must show both dry and watered tilled soil");
        assert_eq!(stages_seen, [true, true, true, true], "must exhibit all 4 crop growth stages");

        // Verify real Game tilling -> planting -> watering -> sleeping -> growth works identically
        let tx = 6;
        let ty = 10;
        game.px = 6.5 * TILE as f32;
        game.py = 9.5 * TILE as f32;
        game.selected_slot = 0; // Hoe
        game.use_active_item(tx, ty);
        assert!(game.farm_plots[ty as usize * FARM_W + tx as usize].tilled);

        game.selected_slot = 2; // Turnip seeds
        game.use_active_item(tx, ty);
        assert!(game.farm_plots[ty as usize * FARM_W + tx as usize].has_crop);

        game.selected_slot = 1; // Watering can
        game.use_active_item(tx, ty);
        assert!(game.farm_plots[ty as usize * FARM_W + tx as usize].watered);

        rest_until_morning(&mut game);
        assert_eq!(game.farm_plots[ty as usize * FARM_W + tx as usize].days_grown, 1);
    }
}

