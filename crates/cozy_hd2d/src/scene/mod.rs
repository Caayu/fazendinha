//! Scene management driven by the simulation's current map.
//!
//! The simulation (`Game::map`, `mine_floor`, `mine_seed`, `season`) decides which scene is
//! shown. Every entity that belongs to the active map carries [`SceneEntity`] and is despawned
//! when the scene changes. Built geometry is cached per [`SceneKey`] so walking back and forth
//! between maps re-spawns cached meshes instead of regenerating them.
//!
//! Static geometry is derived from `Game::get_tile`, so collisions, doors and interactions keep
//! a single definition in the core.

pub mod farm;
pub mod ground;
pub mod interior;
pub mod kit;
pub mod mine;
pub mod mountain;
pub mod town;

use std::collections::HashMap;

use bevy::{light::NotShadowCaster, prelude::*};
use fazendinha_wasm::{types::MapId, world::Game};

use crate::{
    lighting::CozyNightPointLight,
    materials::{GraphicsProfile, SharedMaterials, TerrainMaterial, WaterMaterial, WindMaterial},
    meshes::MeshBuilder,
    sim::SimResource,
};

/// Marks every entity owned by the active scene.
#[derive(Component)]
pub struct SceneEntity;

/// A building (or other tall group) that turns translucent while it hides the player.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub struct OccluderGroup(pub u16);

/// Smoke puff rising from a chimney or forge vent.
#[derive(Component)]
pub struct SmokePuff {
    pub vent: Vec3,
    pub phase: f32,
}

/// Floating pollen during the day, fireflies at night, dust motes indoors.
#[derive(Component)]
pub struct AmbientDrifter {
    pub home: Vec3,
    pub seed: f32,
}

/// The town fountain's animated water jet.
#[derive(Component)]
pub struct FountainJet {
    pub base: Vec3,
    pub phase: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SceneKey {
    pub map: u8,
    pub season: u8,
    pub mine_floor: u16,
    pub mine_seed: u32,
    /// Farm: renovation level and roof style (they change the farmhouse geometry).
    pub variant: u16,
}

impl SceneKey {
    pub fn of(game: &Game) -> Self {
        let mine = game.map == MapId::Mine;
        Self {
            map: game.map as u8,
            season: if game.map.is_indoor() { 0 } else { game.season as u8 },
            mine_floor: if mine { game.mine_floor } else { 0 },
            mine_seed: if mine { game.mine_seed } else { 0 },
            variant: if game.map == MapId::Farm { game.house_level as u16 * 4 + game.house_style as u16 } else { 0 },
        }
    }

    pub fn map(self) -> MapId {
        MapId::from_u8(self.map)
    }
}

#[derive(Clone)]
pub enum SceneMat {
    Std(Handle<StandardMaterial>),
    Wind(Handle<WindMaterial>),
    Terrain(Handle<TerrainMaterial>),
    Water(Handle<WaterMaterial>),
}

impl SceneMat {
    fn same(&self, other: &SceneMat) -> bool {
        match (self, other) {
            (SceneMat::Std(a), SceneMat::Std(b)) => a.id() == b.id(),
            (SceneMat::Wind(a), SceneMat::Wind(b)) => a.id() == b.id(),
            (SceneMat::Terrain(a), SceneMat::Terrain(b)) => a.id() == b.id(),
            (SceneMat::Water(a), SceneMat::Water(b)) => a.id() == b.id(),
            _ => false,
        }
    }
}

#[derive(Clone)]
pub struct SceneMesh {
    pub name: String,
    pub mesh: Handle<Mesh>,
    pub mat: SceneMat,
    pub group: Option<u16>,
    pub cast_shadows: bool,
}

#[derive(Clone, Copy)]
pub struct SceneLight {
    pub pos: Vec3,
    pub color: Color,
    pub intensity: f32,
    pub range: f32,
    /// Lamps and windows only glow after dusk; hearths, forges and mine lights are always on.
    pub night_only: bool,
    pub shadows: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightingKind {
    Outdoor,
    Interior,
    Mine,
}

/// Axis-aligned box that can hide the player from the camera.
#[derive(Clone, Copy, Debug)]
pub struct Occluder {
    pub min: Vec3,
    pub max: Vec3,
    pub group: Option<u16>,
}

#[derive(Clone)]
pub struct SceneBuild {
    pub key: SceneKey,
    pub meshes: Vec<SceneMesh>,
    pub lights: Vec<SceneLight>,
    pub occluders: Vec<Occluder>,
    pub smoke_vents: Vec<Vec3>,
    pub drifters: Vec<Vec3>,
    pub fountain: Option<Vec3>,
    pub splat: Option<Handle<Image>>,
    pub lighting: LightingKind,
    /// Playable size in tiles (camera bounds).
    pub size: Vec2,
}

impl SceneBuild {
    pub fn new(key: SceneKey, size: Vec2, lighting: LightingKind) -> Self {
        Self {
            key,
            meshes: Vec::new(),
            lights: Vec::new(),
            occluders: Vec::new(),
            smoke_vents: Vec::new(),
            drifters: Vec::new(),
            fountain: None,
            splat: None,
            lighting,
            size,
        }
    }

    pub fn push(&mut self, name: impl Into<String>, mesh: Handle<Mesh>, mat: SceneMat, cast_shadows: bool) {
        self.meshes.push(SceneMesh { name: name.into(), mesh, mat, group: None, cast_shadows });
    }

    pub fn light(&mut self, pos: Vec3, color: Color, intensity: f32, range: f32, night_only: bool) {
        self.lights.push(SceneLight { pos, color, intensity, range, night_only, shadows: false });
    }
}

/// Mesh builders keyed by (name, material, occluder group); flushed into one mesh each.
#[derive(Default)]
pub struct Batches {
    list: Vec<(String, SceneMat, Option<u16>, bool, MeshBuilder)>,
}

impl Batches {
    pub fn get(&mut self, name: &str, mat: &SceneMat, group: Option<u16>) -> &mut MeshBuilder {
        self.get_with(name, mat, group, true)
    }

    /// Same as [`Batches::get`] for geometry that should not cast shadows (glows, decals).
    pub fn get_unshadowed(&mut self, name: &str, mat: &SceneMat, group: Option<u16>) -> &mut MeshBuilder {
        self.get_with(name, mat, group, false)
    }

    fn get_with(&mut self, name: &str, mat: &SceneMat, group: Option<u16>, shadows: bool) -> &mut MeshBuilder {
        let pos = self
            .list
            .iter()
            .position(|(n, m, g, _, _)| n == name && m.same(mat) && *g == group);
        let idx = match pos {
            Some(i) => {
                if !shadows {
                    self.list[i].3 = false;
                }
                i
            }
            None => {
                self.list.push((name.to_string(), mat.clone(), group, shadows, MeshBuilder::default()));
                self.list.len() - 1
            }
        };
        &mut self.list[idx].4
    }

    pub fn finish(self, meshes: &mut Assets<Mesh>, out: &mut SceneBuild) {
        for (name, mat, group, shadows, builder) in self.list {
            if builder.is_empty() {
                continue;
            }
            out.meshes.push(SceneMesh {
                name,
                mesh: meshes.add(builder.into_mesh()),
                mat,
                group,
                cast_shadows: shadows,
            });
        }
    }
}

/// Built scenes kept alive between visits (keyed by map and season; one mine floor at a time).
#[derive(Resource, Default)]
pub struct SceneCache {
    pub scenes: HashMap<SceneKey, SceneBuild>,
    pub builds: u32,
    /// How long each scene build took (milliseconds), for the benchmark report.
    pub build_log: Vec<(SceneKey, f32)>,
}

#[derive(Resource, Default)]
pub struct ActiveScene {
    pub key: Option<SceneKey>,
    pub lighting: Option<LightingKind>,
    pub occluders: Vec<Occluder>,
    pub splat: Option<Handle<Image>>,
    pub size: Vec2,
    /// Set for one frame after a scene switch (camera snaps, actors resync).
    pub just_changed: bool,
    pub transitions: u32,
    /// `SimResource::epoch` the scene was built for (a loaded game rebuilds everything).
    pub epoch: u32,
}

pub struct BuildCtx<'a> {
    pub meshes: &'a mut Assets<Mesh>,
    pub images: &'a mut Assets<Image>,
    pub terrain_mats: &'a mut Assets<TerrainMaterial>,
    pub shared: &'a SharedMaterials,
    pub profile: GraphicsProfile,
}

pub fn build_scene(ctx: &mut BuildCtx, game: &Game, key: SceneKey) -> SceneBuild {
    match key.map() {
        MapId::Farm => farm::build(ctx, game, key),
        MapId::Town => town::build(ctx, game, key),
        MapId::Mountain => mountain::build(ctx, game, key),
        MapId::Mine => mine::build(ctx, game, key),
        _ => interior::build(ctx, game, key),
    }
}

/// Rebuilds the visible world when the simulation enters another map, floor or season.
#[allow(clippy::too_many_arguments)]
pub fn manage_scene(
    mut commands: Commands,
    sim: Res<SimResource>,
    mut active: ResMut<ActiveScene>,
    mut cache: ResMut<SceneCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut terrain_mats: ResMut<Assets<TerrainMaterial>>,
    shared: Res<SharedMaterials>,
    profile: Res<GraphicsProfile>,
    existing: Query<Entity, With<SceneEntity>>,
) {
    active.just_changed = false;
    let key = SceneKey::of(&sim.game);
    let new_game = active.epoch != sim.epoch;
    if active.key == Some(key) && !new_game {
        return;
    }
    if new_game {
        cache.scenes.clear();
        active.epoch = sim.epoch;
    }
    for e in &existing {
        commands.entity(e).despawn();
    }
    if !cache.scenes.contains_key(&key) {
        // Keep a single mine floor and only the current season's outdoor scenes.
        cache.scenes.retain(|k, _| {
            let other_mine = k.map == MapId::Mine as u8 && key.map == MapId::Mine as u8;
            let stale_season = k.season != key.season && !k.map().is_indoor() && !key.map().is_indoor();
            let stale_variant = k.map == key.map && k.variant != key.variant;
            !other_mine && !stale_season && !stale_variant
        });
        let mut ctx = BuildCtx {
            meshes: &mut meshes,
            images: &mut images,
            terrain_mats: &mut terrain_mats,
            shared: &shared,
            profile: *profile,
        };
        let started = bevy::platform::time::Instant::now();
        let built = build_scene(&mut ctx, &sim.game, key);
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        debug_assert!(built.key == key, "scene builder returned another key");
        cache.build_log.push((built.key, ms));
        cache.builds += 1;
        cache.scenes.insert(key, built);
    }
    let scene = cache.scenes.get(&key).expect("scene just cached").clone();
    spawn_scene(&mut commands, &scene, &shared);
    active.key = Some(key);
    active.lighting = Some(scene.lighting);
    active.occluders = scene.occluders.clone();
    active.splat = scene.splat.clone();
    active.size = scene.size;
    active.just_changed = true;
    active.transitions += 1;
}

fn spawn_scene(commands: &mut Commands, scene: &SceneBuild, shared: &SharedMaterials) {
    for m in &scene.meshes {
        let mut e = commands.spawn((
            SceneEntity,
            Name::new(m.name.clone()),
            Mesh3d(m.mesh.clone()),
            Transform::IDENTITY,
        ));
        match &m.mat {
            SceneMat::Std(h) => e.insert(MeshMaterial3d(h.clone())),
            SceneMat::Wind(h) => e.insert(MeshMaterial3d(h.clone())),
            SceneMat::Terrain(h) => e.insert(MeshMaterial3d(h.clone())),
            SceneMat::Water(h) => e.insert(MeshMaterial3d(h.clone())),
        };
        if !m.cast_shadows {
            e.insert(NotShadowCaster);
        }
        if let Some(g) = m.group {
            e.insert(OccluderGroup(g));
        }
    }
    for l in &scene.lights {
        let mut e = commands.spawn((
            SceneEntity,
            PointLight {
                color: l.color,
                intensity: if l.night_only { 0.0 } else { l.intensity },
                range: l.range,
                radius: 0.3,
                shadow_maps_enabled: l.shadows,
                ..Default::default()
            },
            Transform::from_translation(l.pos),
        ));
        if l.night_only {
            e.insert(CozyNightPointLight { max_intensity: l.intensity });
        }
    }
    let puff = shared.smoke_puff.clone();
    for (vi, vent) in scene.smoke_vents.iter().enumerate() {
        for i in 0..6 {
            commands.spawn((
                SceneEntity,
                SmokePuff { vent: *vent, phase: i as f32 / 6.0 + vi as f32 * 0.37 },
                Mesh3d(crate::actors::shared_puff_mesh()),
                MeshMaterial3d(puff.clone()),
                NotShadowCaster,
                Transform::from_translation(*vent),
            ));
        }
    }
    for (i, home) in scene.drifters.iter().enumerate() {
        commands.spawn((
            SceneEntity,
            AmbientDrifter { home: *home, seed: i as f32 * 2.37 },
            Mesh3d(crate::actors::shared_mote_mesh()),
            MeshMaterial3d(shared.firefly_glow.clone()),
            NotShadowCaster,
            Transform::from_translation(*home),
        ));
    }
    if let Some(base) = scene.fountain {
        for i in 0..10 {
            commands.spawn((
                SceneEntity,
                FountainJet { base, phase: i as f32 / 10.0 },
                Mesh3d(crate::actors::shared_droplet_mesh()),
                MeshMaterial3d(shared.droplet.clone()),
                NotShadowCaster,
                Transform::from_translation(base),
            ));
        }
    }
}

/// Animates chimney smoke, drifting motes and the fountain jet of the active scene.
pub fn animate_scene_fx(
    time: Res<Time>,
    sim: Res<SimResource>,
    shared: Res<SharedMaterials>,
    active: Res<ActiveScene>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut smoke_q: Query<(&mut Transform, &mut SmokePuff), (Without<AmbientDrifter>, Without<FountainJet>)>,
    mut drifter_q: Query<(&mut Transform, &AmbientDrifter), (Without<SmokePuff>, Without<FountainJet>)>,
    mut jet_q: Query<(&mut Transform, &mut FountainJet), (Without<SmokePuff>, Without<AmbientDrifter>)>,
    mut last_mode: Local<Option<u8>>,
) {
    let dt = time.delta_secs();
    let t = time.elapsed_secs();
    for (mut tf, mut puff) in &mut smoke_q {
        puff.phase = (puff.phase + dt * 0.24).fract();
        let p = puff.phase;
        let drift = Vec3::new(p * 0.85 + (t * 1.4 + p * 6.0).sin() * 0.12, p * 2.4, -p * 0.25);
        tf.translation = puff.vent + drift;
        tf.scale = Vec3::splat(((0.45 + p * 1.15) * (1.0 - p * 0.65)).max(0.05));
    }
    let night = !(375.0..=1095.0).contains(&sim.game.minutes);
    let indoor = active.lighting != Some(LightingKind::Outdoor);
    let mode = if indoor { 0 } else if night { 1 } else { 2 };
    if *last_mode != Some(mode) {
        *last_mode = Some(mode);
        if let Some(mut m) = std_mats.get_mut(&shared.firefly_glow) {
        if indoor {
            m.base_color = Color::srgba(1.0, 0.95, 0.82, 0.55);
            m.emissive = LinearRgba::rgb(0.35, 0.30, 0.22);
        } else if night {
            m.base_color = Color::srgba(0.98, 0.92, 0.42, 0.92);
            m.emissive = LinearRgba::rgb(3.2, 2.5, 0.45);
        } else {
            m.base_color = Color::srgba(1.0, 0.88, 0.92, 0.72);
            m.emissive = LinearRgba::rgb(0.45, 0.36, 0.38);
        }
    }
    }
    for (mut tf, d) in &mut drifter_q {
        let k = t * 0.9 + d.seed;
        tf.translation = d.home + Vec3::new((k * 0.8).sin() * 0.85, (k * 1.3).cos() * 0.28 + 0.15, (k * 0.65).cos() * 0.75);
        tf.scale = Vec3::splat(0.75 + (k * 3.2).sin() * 0.30);
    }
    for (mut tf, mut jet) in &mut jet_q {
        jet.phase = (jet.phase + dt * 0.9).fract();
        let p = jet.phase;
        let ang = jet.phase * 37.0;
        let r = p * 0.55;
        tf.translation = jet.base + Vec3::new(ang.cos() * r, 1.35 + p * 0.9 - p * p * 1.9, ang.sin() * r);
        tf.scale = Vec3::splat(1.0 - p * 0.5);
    }
}

/// Builds scenes without a running app, for tests.
#[cfg(test)]
pub(crate) mod testing {
    use bevy::{mesh::VertexAttributeValues, prelude::*};
    use fazendinha_wasm::{
        mine::{MINE_H, MINE_W},
        types::MapId,
        world::Game,
    };

    use super::{build_scene, kit::Kit, Batches, BuildCtx, LightingKind, SceneBuild, SceneKey};
    use crate::materials::{create_shared_materials, GraphicsProfile, SharedMaterials, TerrainMaterial, WaterMaterial, WindMaterial};

    pub struct Rig {
        meshes: Assets<Mesh>,
        images: Assets<Image>,
        terrain: Assets<TerrainMaterial>,
        shared: SharedMaterials,
    }

    impl Rig {
        pub fn new() -> Self {
            let mut images = Assets::<Image>::default();
            let shared = create_shared_materials(&mut images, &mut Assets::<StandardMaterial>::default(), &mut Assets::<WaterMaterial>::default(), &mut Assets::<WindMaterial>::default());
            Self { meshes: Assets::default(), images, terrain: Assets::default(), shared }
        }

        pub fn scene(&mut self, game: &Game) -> SceneBuild {
            let mut ctx = BuildCtx { meshes: &mut self.meshes, images: &mut self.images, terrain_mats: &mut self.terrain, shared: &self.shared, profile: GraphicsProfile::Desktop };
            build_scene(&mut ctx, game, SceneKey::of(game))
        }

        /// Dynamic props exactly as `actors::sync_mine_props` builds them.
        pub fn props(&mut self, game: &Game) -> usize {
            let pal = super::mine::mine_palette(game.mine_floor);
            let mut kit = Kit::default();
            for i in 0..MINE_W * MINE_H {
                let t = game.mine_tiles[i];
                if (43..=51).contains(&t) && t != 47 {
                    super::mine::push_mine_prop(&mut kit, t, (i % MINE_W) as i32, (i / MINE_W) as i32, game.mine_damage[i], &pal, game.mine_floor);
                }
            }
            self.flush(kit)
        }

        pub fn flush(&mut self, kit: Kit) -> usize {
            let mut b = Batches::default();
            kit.flush("MineProps", &mut b, &self.shared, None);
            let mut out = SceneBuild::new(SceneKey { map: MapId::Mine as u8, season: 0, mine_floor: 0, mine_seed: 0, variant: 0 }, Vec2::ZERO, LightingKind::Mine);
            b.finish(&mut self.meshes, &mut out);
            self.vertices(&out)
        }

        pub fn vertices(&self, out: &SceneBuild) -> usize {
            out.meshes
                .iter()
                .map(|m| match self.meshes.get(&m.mesh).and_then(|mesh| mesh.attribute(Mesh::ATTRIBUTE_POSITION)) {
                    Some(VertexAttributeValues::Float32x3(v)) => {
                        assert!(v.iter().flatten().all(|c| c.is_finite()), "{}: non-finite vertex", m.name);
                        v.len()
                    }
                    _ => panic!("{}: mesh without positions", m.name),
                })
                .sum()
        }
    }

}

#[cfg(test)]
mod tests {
    use fazendinha_wasm::types::{MapId, Season};

    use super::{testing::Rig, *};

    /// Every map of the game builds in every season it can be seen in, with finite geometry,
    /// its own lighting and the playable size of the core map.
    #[test]
    fn every_map_builds_in_every_season() {
        let mut rig = Rig::new();
        let mut game = Game::new();
        let mut keys = std::collections::HashSet::new();
        for map in 0..=10u8 {
            let map = MapId::from_u8(map);
            if map == MapId::Mine {
                continue; // the 100 floors have their own test in scene::mine
            }
            for season in [Season::Primavera, Season::Verao, Season::Outono, Season::Inverno] {
                game.map = map;
                game.season = season;
                let key = SceneKey::of(&game);
                let scene = rig.scene(&game);
                let (w, h) = game.map_dims(map);
                assert_eq!(scene.key, key);
                assert_eq!(scene.size, Vec2::new(w as f32, h as f32), "{map:?}");
                let verts = rig.vertices(&scene);
                assert!(verts > 2_000, "{map:?} {season:?}: only {verts} vertices");
                assert!(scene.lights.iter().all(|l| l.pos.is_finite() && l.range > 0.0), "{map:?}");
                keys.insert(key);
            }
        }
        // 3 outdoor maps x 4 seasons + 7 interiors (season-independent).
        assert_eq!(keys.len(), 3 * 4 + 7);
    }
}
