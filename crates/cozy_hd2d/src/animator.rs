//! Player animation director: turns what the simulation did this frame (sound events, the tool
//! swing timer, fishing state, inventory changes) into layered pixel-art clips, and adds the
//! game feel around them: the world changes on the impact frame instead of on the click, impact
//! particles, the harvested item lifted overhead and the 3D fishing line from the rod tip.
//!
//! Nothing here changes the simulation; it only reads it.

use std::collections::HashMap;

use bevy::{light::NotShadowCaster, prelude::*};
use fazendinha_wasm::{
    hd2d_sprites::render_item_icon_rgba,
    types::{ITEM_AXE, ITEM_CROP_BASE, ITEM_FISHING_ROD, ITEM_HOE, ITEM_MILKER, ITEM_PICKAXE, ITEM_SCYTHE, ITEM_SEED_BASE, ITEM_SHEARS, ITEM_WATERING_CAN},
    types::{FishingMode, MapId},
    world::{Game, SFX_CHICKEN, SFX_CHOP, SFX_COIN, SFX_COW, SFX_DOOR, SFX_EAT, SFX_HARVEST, SFX_HEART, SFX_HOE, SFX_PICK, SFX_PLANT, SFX_SCYTHE, SFX_SHEEP, SFX_WATER},
};

use crate::{
    actors::{PlayerSprite, SpriteAssets, PITCH_DEG},
    coords::sim_to_world,
    materials::make_pixel_art_image,
    meshes::upright_sprite_offset,
    pixelart::{self, anim, humanoid, tools, Clip, Extra, Look, CELL_H, CELL_W, FEET_Y},
    scene::SceneEntity,
    sim::{Hover, SimResource},
};

/// World units per pixel of the layered sprites (the farmer stands ~1.5 tiles tall).
pub const PXN: f32 = 0.032;

/// Particle count, mesh, material choices, speed, upward kick, lifetime and size of a burst.
type FxRecipe<'a> = (u32, &'a Handle<Mesh>, Vec<&'a Handle<StandardMaterial>>, f32, f32, f32, f32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FrameKey {
    pub clip: Clip,
    pub frame: u8,
    pub dir: u8,
    pub extra: Extra,
}

/// Visual effect families spawned on impact frames.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fx {
    Soil,
    Wood,
    Stone,
    Grass,
    Water,
    Seeds,
    Harvest,
    Wool,
}

/// A one-shot clip in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OneShot {
    pub clip: Clip,
    pub start: f32,
    /// Tool tier when the action started: switching tools mid-swing keeps the swing's tool.
    pub tier: u8,
}

/// Particles waiting for the clip's impact frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PendingImpact {
    at: f32,
    fx: Fx,
    pos: Vec3,
}

/// What the director saw and did in one frame (for tests and diagnostics).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Observed {
    /// A clip started this frame.
    pub started: Option<Clip>,
    /// The action changed the world (tool swings at nothing still swing, without particles).
    pub valid: bool,
    /// A map change ended the clip and dropped its pending particles.
    pub cancelled: bool,
}

#[derive(Resource)]
pub struct PlayerAnim {
    oneshot: Option<OneShot>,
    prev_swing: f32,
    prev_fish: FishingMode,
    prev_inv: Vec<(u16, u16)>,
    prev_energy: i32,
    prev_water: i32,
    prev_map: Option<MapId>,
    shown_item: Option<(u16, u8)>,
    impact: Option<PendingImpact>,
    fish_cast_until: f32,
    pub key: Option<FrameKey>,
    cache: HashMap<FrameKey, Vec<u8>>,
    pub rod_tip: Option<Vec3>,
    look: Look,
    pub frames_rendered: u32,
}

impl Default for PlayerAnim {
    fn default() -> Self {
        Self {
            oneshot: None,
            prev_swing: 0.0,
            prev_fish: FishingMode::Idle,
            prev_inv: Vec::new(),
            prev_energy: 0,
            prev_water: 0,
            prev_map: None,
            shown_item: None,
            impact: None,
            fish_cast_until: 0.0,
            key: None,
            cache: HashMap::new(),
            rod_tip: None,
            look: Look::farmer(),
            frames_rendered: 0,
        }
    }
}

impl PlayerAnim {
    pub fn pixels(&mut self, key: FrameKey) -> &Vec<u8> {
        if !self.cache.contains_key(&key) {
            self.frames_rendered += 1;
            let layer = pixelart::render_humanoid(&self.look, key.clip, key.frame, key.dir, key.extra);
            self.cache.insert(key, layer.bytes());
        }
        &self.cache[&key]
    }

    /// Reads what the simulation did since the last frame (sound events, the swing timer, energy,
    /// water, inventory and fishing changes) and starts clips, schedules impact particles and
    /// closes the impact gate. `target` is the tile the action worked on.
    pub fn observe(&mut self, game: &Game, now: f32, target: Vec3, gate: &mut ImpactGate) -> Observed {
        let mut out = Observed::default();
        let held = game.inv[game.selected_slot].item;
        let inv = inventory(game);
        if self.prev_inv.len() != inv.len() {
            self.prev_inv = inv.clone();
        }
        if self.prev_map.is_none() {
            self.prev_energy = game.energy;
            self.prev_water = game.water_charges;
        }

        // A map change ends whatever was playing: its particles belong to the old scene, and the
        // new scene is built from the current state anyway.
        if self.prev_map.is_some_and(|m| m != game.map) {
            out.cancelled = self.oneshot.is_some() || self.impact.is_some();
            self.oneshot = None;
            self.impact = None;
            self.shown_item = None;
            gate.until = gate.until.min(now);
        }
        self.prev_map = Some(game.map);

        // While fishing, the clips come from the fishing state alone: its sounds (the splash of
        // the cast, the bite's chime, the hook) are not tool work, care or harvests.
        let fishing = game.fishing.mode != FishingMode::Idle || self.prev_fish != FishingMode::Idle;
        let swung = game.swing_timer > self.prev_swing + 0.05;
        let mut best: Option<(Clip, u8)> = None;
        let mut i = if fishing { game.sfx_tail } else { game.sfx_head };
        while i != game.sfx_tail {
            if let Some(c) = clip_for_sfx(game.sfx_queue[i], held, swung) {
                if best.is_none_or(|b| c.1 > b.1) {
                    best = Some(c);
                }
            }
            i = (i + 1) % game.sfx_queue.len();
        }
        if best.is_none() && swung && !fishing {
            best = Some((clip_for_item(held), 1));
        }
        if let Some((clip, _)) = best {
            // Farm tools only cost energy when they worked; a swing at nothing (a hoe on the
            // path, an empty can) still swings, but throws no particles and holds nothing back.
            let valid = match clip {
                Clip::Hoe | Clip::Axe | Clip::Pickaxe | Clip::Scythe => game.energy < self.prev_energy,
                Clip::Water => game.energy < self.prev_energy || game.water_charges != self.prev_water,
                _ => true,
            };
            out.started = Some(clip);
            out.valid = valid;
            self.oneshot = Some(OneShot { clip, start: now, tier: tier_of(game, held) });
            self.shown_item = None;
            if clip == Clip::Harvest {
                self.shown_item = gained(&self.prev_inv, &inv).map(|i| (i, 1));
            }
            let impact = clip.impact_time();
            self.impact = None;
            if valid {
                if let Some(fx) = fx_for(clip) {
                    self.impact = Some(PendingImpact { at: now + impact, fx, pos: target });
                }
                if impact > 0.0 && clip != Clip::Interact {
                    gate.until = now + impact;
                }
            }
        }
        // Fishing transitions.
        let mode = game.fishing.mode;
        if mode != self.prev_fish {
            if self.prev_fish == FishingMode::Idle && mode != FishingMode::Idle {
                self.oneshot = Some(OneShot { clip: Clip::Cast, start: now, tier: tier_of(game, held) });
                self.fish_cast_until = now + Clip::Cast.duration();
                out.started = Some(Clip::Cast);
                out.valid = true;
            } else if mode == FishingMode::Idle && matches!(self.prev_fish, FishingMode::BiteAlert | FishingMode::Reeling) {
                if let Some(item) = gained(&self.prev_inv, &inv) {
                    self.oneshot = Some(OneShot { clip: Clip::Catch, start: now, tier: tier_of(game, held) });
                    self.shown_item = Some((item, 1));
                    out.started = Some(Clip::Catch);
                    out.valid = true;
                }
            }
        }
        self.prev_fish = mode;
        self.prev_swing = game.swing_timer;
        self.prev_inv = inv;
        self.prev_energy = game.energy;
        self.prev_water = game.water_charges;
        out
    }

    /// Whether an action's impact is still to come (its world change is being held back).
    pub fn impact_pending(&self, now: f32, gate: &ImpactGate) -> bool {
        gate.closed(now) || self.impact.is_some_and(|p| p.at > now)
    }

    /// Lands the pending impact right now: its particles fly and its world change shows this
    /// frame, and the clip jumps to its impact frame. Used when the next command arrives before
    /// the impact, so every action still shows its own result (see D-28).
    pub fn land_now(&mut self, now: f32, gate: &mut ImpactGate) {
        if let Some(p) = &mut self.impact {
            p.at = p.at.min(now);
        }
        gate.until = gate.until.min(now);
        if let Some(os) = &mut self.oneshot {
            let since = now - os.start;
            if since < os.clip.impact_time() {
                os.start = now - os.clip.impact_time();
            }
        }
    }

    /// The pending impact, if it is due: where its particles go.
    fn take_due_impact(&mut self, now: f32) -> Option<(Fx, Vec3)> {
        match self.impact {
            Some(p) if now >= p.at => {
                self.impact = None;
                Some((p.fx, p.pos))
            }
            _ => None,
        }
    }

    /// The clip and frame to show and the tier of the tool drawn.
    pub fn current(&mut self, game: &Game, now: f32) -> (Clip, u8, Extra) {
        let held = game.inv[game.selected_slot].item;
        let moving = game.input_mask != 0 && game.walk_anim > 0.0 && game.fishing.mode == FishingMode::Idle;
        let mut extra = Extra { tier: tier_of(game, held), blink: false };
        let (clip, frame) = if let Some(os) = self.oneshot.filter(|os| {
            let t = now - os.start;
            // Walking cancels a one-shot once its impact has landed.
            t < os.clip.duration() && !(moving && t > os.clip.impact_time() + 0.05)
        }) {
            extra.tier = os.tier;
            (os.clip, os.clip.frame_at(now - os.start))
        } else {
            self.oneshot = None;
            self.shown_item = None;
            match game.fishing.mode {
                FishingMode::WaitingBite => (Clip::FishWait, Clip::FishWait.frame_at(now)),
                FishingMode::BiteAlert => (Clip::FishBite, Clip::FishBite.frame_at(now)),
                FishingMode::Reeling => (Clip::FishReel, Clip::FishReel.frame_at(now)),
                _ if moving => (Clip::Walk, Clip::Walk.frame_at_phase(game.walk_anim / 4.5)),
                _ => {
                    extra.blink = now.rem_euclid(3.7) < 0.12;
                    (Clip::Idle, Clip::Idle.frame_at(now))
                }
            }
        };
        if !matches!(clip, Clip::Hoe | Clip::Axe | Clip::Pickaxe | Clip::Scythe | Clip::Water | Clip::Cast | Clip::FishWait | Clip::FishBite | Clip::FishReel | Clip::Catch) {
            extra.tier = 1;
        }
        (clip, frame, extra)
    }
}

/// Holds dynamic world updates (soil, crops, obstacles) until the action's impact frame.
#[derive(Resource, Default)]
pub struct ImpactGate {
    pub until: f32,
}

impl ImpactGate {
    pub fn closed(&self, now: f32) -> bool {
        now < self.until
    }
}

#[derive(Component)]
pub struct FxParticle {
    vel: Vec3,
    life: f32,
    max: f32,
    spin: f32,
    size: f32,
}

#[derive(Component)]
pub struct HeldIcon;

#[derive(Component)]
pub struct FishLine(pub usize);

pub const FISH_LINE_SEGMENTS: usize = 8;

#[derive(Resource)]
pub struct FxAssets {
    chip: Handle<Mesh>,
    mote: Handle<Mesh>,
    blade: Handle<Mesh>,
    soil: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    stone: Handle<StandardMaterial>,
    spark: Handle<StandardMaterial>,
    leaf: Handle<StandardMaterial>,
    water: Handle<StandardMaterial>,
    seed: Handle<StandardMaterial>,
    dust: Handle<StandardMaterial>,
    wool: Handle<StandardMaterial>,
    icon_quad: Handle<Mesh>,
    icons: HashMap<(u16, u8), Handle<StandardMaterial>>,
}

pub fn setup_animator(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let solid = |mats: &mut Assets<StandardMaterial>, r: f32, g: f32, b: f32| mats.add(StandardMaterial { base_color: Color::srgb(r, g, b), perceptual_roughness: 0.9, ..Default::default() });
    let fx = FxAssets {
        chip: meshes.add(Cuboid::new(0.07, 0.05, 0.06)),
        mote: meshes.add(Sphere::new(0.04).mesh().ico(0).unwrap()),
        blade: meshes.add(Cuboid::new(0.025, 0.11, 0.025)),
        soil: solid(&mut mats, 0.42, 0.29, 0.18),
        wood: solid(&mut mats, 0.86, 0.66, 0.42),
        stone: solid(&mut mats, 0.62, 0.62, 0.66),
        spark: mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.86, 0.45), emissive: LinearRgba::rgb(2.4, 1.6, 0.5), unlit: true, ..Default::default() }),
        leaf: solid(&mut mats, 0.42, 0.70, 0.30),
        water: mats.add(StandardMaterial { base_color: Color::srgba(0.62, 0.86, 1.0, 0.8), alpha_mode: AlphaMode::Blend, unlit: true, ..Default::default() }),
        seed: solid(&mut mats, 0.80, 0.66, 0.40),
        dust: mats.add(StandardMaterial { base_color: Color::srgba(0.86, 0.78, 0.64, 0.55), alpha_mode: AlphaMode::Blend, unlit: true, ..Default::default() }),
        wool: solid(&mut mats, 0.97, 0.95, 0.90),
        icon_quad: meshes.add(Rectangle::new(0.46, 0.46)),
        icons: HashMap::new(),
    };
    commands.spawn((Name::new("HeldIcon"), HeldIcon, Mesh3d(fx.icon_quad.clone()), MeshMaterial3d(fx.dust.clone()), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden));
    let seg = meshes.add(Cuboid::new(0.012, 0.012, 1.0));
    let line_mat = mats.add(StandardMaterial { base_color: Color::srgba(0.95, 0.97, 1.0, 0.85), alpha_mode: AlphaMode::Blend, unlit: true, ..Default::default() });
    for i in 0..FISH_LINE_SEGMENTS {
        commands.spawn((Name::new("FishLine"), FishLine(i), Mesh3d(seg.clone()), MeshMaterial3d(line_mat.clone()), NotShadowCaster, Transform::IDENTITY, Visibility::Hidden));
    }
    commands.insert_resource(fx);
}

fn clip_for_item(item: u16) -> Clip {
    match item {
        ITEM_HOE => Clip::Hoe,
        ITEM_WATERING_CAN => Clip::Water,
        ITEM_AXE => Clip::Axe,
        ITEM_PICKAXE => Clip::Pickaxe,
        ITEM_SCYTHE => Clip::Scythe,
        ITEM_MILKER => Clip::Milk,
        ITEM_SHEARS => Clip::Shear,
        i if (ITEM_SEED_BASE..ITEM_CROP_BASE).contains(&i) => Clip::Plant,
        _ => Clip::Interact,
    }
}

/// Clip for a sound event, with its priority (tool work beats the coin of a sale). A cow's moo
/// or a sheep's bleat is a milking or shearing only when the core made a stroke (`swung`):
/// petting with the milker or the shears in hand makes the same sound and is a pat.
fn clip_for_sfx(sfx: u8, held: u16, swung: bool) -> Option<(Clip, u8)> {
    Some(match sfx {
        SFX_HOE => (Clip::Hoe, 9),
        SFX_WATER => (Clip::Water, 9),
        SFX_CHOP => (Clip::Axe, 9),
        SFX_PICK => (Clip::Pickaxe, 9),
        SFX_SCYTHE => (Clip::Scythe, 9),
        SFX_PLANT => (Clip::Plant, 8),
        SFX_HARVEST => (Clip::Harvest, 8),
        SFX_COW if held == ITEM_MILKER && swung => (Clip::Milk, 7),
        SFX_SHEEP if held == ITEM_SHEARS && swung => (Clip::Shear, 7),
        SFX_COW | SFX_SHEEP | SFX_CHICKEN | SFX_HEART => (Clip::Care, 6),
        SFX_EAT => (Clip::Eat, 5),
        SFX_DOOR | SFX_COIN => (Clip::Interact, 2),
        _ => return None,
    })
}

fn fx_for(clip: Clip) -> Option<Fx> {
    Some(match clip {
        Clip::Hoe => Fx::Soil,
        Clip::Axe => Fx::Wood,
        Clip::Pickaxe => Fx::Stone,
        Clip::Scythe => Fx::Grass,
        Clip::Water => Fx::Water,
        Clip::Plant => Fx::Seeds,
        Clip::Harvest => Fx::Harvest,
        Clip::Shear => Fx::Wool,
        _ => return None,
    })
}

/// Clip and progress for a frozen capture pose (`SimResource::pose_override`).
fn override_clip(item: u16, progress: f32, fishing: FishingMode) -> (Clip, u8) {
    let clip = match item {
        0 => Clip::Harvest,
        ITEM_FISHING_ROD => match fishing {
            FishingMode::BiteAlert => Clip::FishBite,
            FishingMode::Reeling => Clip::FishReel,
            FishingMode::Idle | FishingMode::WaitingBite => Clip::FishWait,
        },
        i => clip_for_item(i),
    };
    let frames = clip.frames();
    let best = frames.iter().enumerate().min_by(|a, b| (a.1 .0 - progress).abs().partial_cmp(&(b.1 .0 - progress).abs()).unwrap()).map(|(i, _)| i).unwrap_or(0);
    (clip, best as u8)
}

fn tier_of(game: &Game, item: u16) -> u8 {
    if (1..=5).contains(&item) {
        game.tool_levels[(item - 1) as usize]
    } else {
        1
    }
}

fn inventory(game: &Game) -> Vec<(u16, u16)> {
    game.inv.iter().map(|s| (s.item, s.count)).collect()
}

/// The item whose count went up since the last frame.
fn gained(prev: &[(u16, u16)], now: &[(u16, u16)]) -> Option<u16> {
    let total = |list: &[(u16, u16)], item: u16| list.iter().filter(|s| s.0 == item).map(|s| s.1 as u32).sum::<u32>();
    now.iter().map(|s| s.0).filter(|&i| i != 0).find(|&i| total(now, i) > total(prev, i))
}

/// Tile the action works on: the reticle tile when in reach, else the tile ahead.
fn target_tile(game: &Game, hover: &Hover) -> Vec3 {
    if let (Some((tx, ty)), true) = (hover.tile, hover.in_reach) {
        return Vec3::new(tx as f32 + 0.5, 0.0, ty as f32 + 0.5);
    }
    let feet = sim_to_world(game.px, game.py + 4.0);
    let (tx, tz) = (feet.x.floor(), feet.z.floor());
    let (dx, dz) = match game.pdir {
        0 => (0.0, 1.0),
        1 => (0.0, -1.0),
        2 => (-1.0, 0.0),
        _ => (1.0, 0.0),
    };
    Vec3::new(tx + dx + 0.5, 0.0, tz + dz + 0.5)
}

/// Picks the player's clip and frame, updates the sprite image, the impact gate, the item held
/// overhead and the rod tip used by the fishing line.
#[allow(clippy::too_many_arguments)]
pub fn animate_player(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<SimResource>,
    hover: Res<Hover>,
    sprites: Res<SpriteAssets>,
    mut anim_state: ResMut<PlayerAnim>,
    mut gate: ResMut<ImpactGate>,
    mut fx: ResMut<FxAssets>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    player_q: Query<&Transform, (With<PlayerSprite>, Without<HeldIcon>)>,
    mut icon_q: Query<(&mut Transform, &mut MeshMaterial3d<StandardMaterial>, &mut Visibility), With<HeldIcon>>,
) {
    let now = time.elapsed_secs();
    let game = &sim.game;
    let st = &mut *anim_state;

    // 1. Events of this frame.
    if sim.pose_override.is_none() {
        st.observe(game, now, target_tile(game, &hover), &mut gate);
    } else {
        st.oneshot = None;
    }

    // 2. Impact frame: release the world update and throw particles.
    if let Some((kind, pos)) = st.take_due_impact(now) {
        spawn_fx(&mut commands, &fx, kind, pos, now);
    }

    // 3. Which clip and frame?
    let (clip, frame, extra) = if let Some((item, progress)) = sim.pose_override {
        if item == 0 {
            st.shown_item = Some((ITEM_CROP_BASE, 1));
        }
        let (clip, frame) = override_clip(item, progress, game.fishing.mode);
        (clip, frame, Extra { tier: tier_of(game, item), blink: false })
    } else {
        st.current(game, now)
    };
    let key = FrameKey { clip, frame, dir: game.pdir & 3, extra };
    if st.key != Some(key) {
        st.key = Some(key);
        let px = st.pixels(key).clone();
        if let Some(mut img) = images.get_mut(&sprites.player_image) {
            img.data = Some(px);
        }
    }

    // 4. Rod tip (for the 3D line) and the item lifted overhead.
    let pose = anim::pose(clip, frame, key.dir, extra);
    let base = player_q.single().map(|t| t.translation).unwrap_or(Vec3::ZERO);
    st.rod_tip = pose.tool.filter(|t| t.kind == humanoid::ToolKind::Rod).map(|t| {
        let s = humanoid::project(key.dir, tools::rod_tip(&t));
        base + upright_sprite_offset(s.x - CELL_W as f32 * 0.5, FEET_Y + 1.0 - s.y, PXN)
    });
    if let Ok((mut tf, mut mat, mut vis)) = icon_q.single_mut() {
        let anchor = anim::shown_item_anchor(clip, frame);
        match (anchor, st.shown_item) {
            (Some(a), Some((item, tier))) => {
                let s = humanoid::project(key.dir, a);
                let pop = if let Some(os) = st.oneshot { ((now - os.start - clip.impact_time()) * 6.0).clamp(0.4, 1.0) } else { 1.0 };
                tf.translation = base + upright_sprite_offset(s.x - CELL_W as f32 * 0.5, FEET_Y + 1.0 - s.y, PXN) + Vec3::new(0.0, 0.0, 0.05);
                tf.rotation = Quat::from_rotation_x(-PITCH_DEG.to_radians());
                tf.scale = Vec3::splat(pop);
                let want = fx
                    .icons
                    .entry((item, tier))
                    .or_insert_with(|| {
                        let img = images.add(make_pixel_art_image(16, 16, render_item_icon_rgba(item, tier).to_vec()));
                        std_mats.add(StandardMaterial { base_color_texture: Some(img), alpha_mode: AlphaMode::Mask(0.5), unlit: true, cull_mode: None, ..Default::default() })
                    })
                    .clone();
                if mat.0 != want {
                    mat.0 = want;
                }
                *vis = Visibility::Visible;
            }
            _ => *vis = Visibility::Hidden,
        }
    }
    let _ = CELL_H;
}

fn spawn_fx(commands: &mut Commands, fx: &FxAssets, kind: Fx, at: Vec3, now: f32) {
    let seed = (now * 1000.0) as u32;
    let rnd = |i: u32, k: u32| -> f32 {
        let mut h = i.wrapping_mul(2_654_435_761) ^ k.wrapping_mul(40_503) ^ seed.wrapping_mul(97);
        h = (h ^ (h >> 15)).wrapping_mul(2_246_822_519);
        ((h ^ (h >> 13)) & 0xFFFF) as f32 / 65_535.0
    };
    let (count, mesh, mats, speed, up, life, size): FxRecipe = match kind {
        Fx::Soil => (12, &fx.chip, vec![&fx.soil, &fx.soil, &fx.dust], 1.5, 2.6, 0.55, 0.9),
        Fx::Wood => (10, &fx.chip, vec![&fx.wood, &fx.wood, &fx.soil], 2.0, 2.8, 0.6, 0.85),
        Fx::Stone => (12, &fx.chip, vec![&fx.stone, &fx.stone, &fx.spark], 2.2, 2.6, 0.5, 0.8),
        Fx::Grass => (12, &fx.blade, vec![&fx.leaf], 2.0, 1.8, 0.6, 1.0),
        Fx::Water => (14, &fx.mote, vec![&fx.water], 1.0, 1.4, 0.45, 0.9),
        Fx::Seeds => (6, &fx.mote, vec![&fx.seed], 0.6, 1.0, 0.4, 0.6),
        Fx::Harvest => (10, &fx.mote, vec![&fx.leaf, &fx.spark, &fx.soil], 1.4, 2.4, 0.6, 0.8),
        Fx::Wool => (8, &fx.mote, vec![&fx.wool], 0.8, 1.2, 0.8, 1.6),
    };
    for i in 0..count {
        let a = rnd(i, 1) * std::f32::consts::TAU;
        let r = 0.2 + rnd(i, 2) * 0.8;
        let vel = Vec3::new(a.cos() * speed * r, up * (0.6 + rnd(i, 3) * 0.6), a.sin() * speed * r * 0.8);
        let start = at + Vec3::new((rnd(i, 4) - 0.5) * 0.4, 0.08 + rnd(i, 5) * 0.1, (rnd(i, 6) - 0.5) * 0.4) + if kind == Fx::Water { Vec3::Y * 0.4 } else { Vec3::ZERO };
        let mat = mats[(i as usize) % mats.len()].clone();
        let s = size * (0.7 + rnd(i, 7) * 0.6);
        commands.spawn((
            SceneEntity,
            FxParticle { vel, life: life * (0.8 + rnd(i, 8) * 0.4), max: life, spin: (rnd(i, 9) - 0.5) * 18.0, size: s },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mat),
            NotShadowCaster,
            Transform::from_translation(start).with_scale(Vec3::splat(s)),
        ));
    }
}

/// Moves impact particles (gravity, ground bounce) and removes them when they fade.
pub fn update_fx_particles(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut FxParticle, &mut Transform)>) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut p, mut tf) in &mut q {
        p.life -= dt;
        if p.life <= 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        p.vel.y -= 9.0 * dt;
        tf.translation += p.vel * dt;
        if tf.translation.y < 0.03 {
            tf.translation.y = 0.03;
            p.vel = Vec3::new(p.vel.x * 0.4, -p.vel.y * 0.25, p.vel.z * 0.4);
        }
        tf.rotate_local_z(p.spin * dt);
        tf.rotate_local_x(p.spin * 0.6 * dt);
        let k = (p.life / (p.max * 0.35)).clamp(0.0, 1.0);
        tf.scale = Vec3::splat(p.size * k);
    }
}

#[cfg(test)]
#[path = "animator_tests.rs"]
mod tests;
