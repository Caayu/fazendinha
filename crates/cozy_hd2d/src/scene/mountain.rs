//! Montanha da Mina: winding trail, terraced cliffs, the timber-framed cave mouth, an alpine
//! spring and a cascade on the northern slope. Cliffs (tile 52) step down toward the camera so
//! the trail to the cave is never hidden.

use bevy::prelude::*;
use fazendinha_wasm::{
    types::{MapId, Season},
    world::{Game, MOUNTAIN_H, MOUNTAIN_W},
};
use fazendinha_wasm::tiles;

use super::{
    ground::{build_terrain_mesh, build_water_mesh, HeightField},
    kit::*,
    Batches, BuildCtx, LightingKind, Occluder, SceneBuild, SceneKey, SceneLight, SceneMat,
};
use crate::{materials::create_terrain_material, meshes::hash2};

/// Height of a cliff tile: a tall massif north of the cave passage, low ledges south of it.
pub fn cliff_height(tx: i32, ty: i32) -> f32 {
    let n = hash2(tx as f32 * 1.7, ty as f32 * 2.3);
    let east = (tx - 25).max(0) as f32 * 0.12;
    if ty <= 11 {
        (3.1 + (11 - ty).min(5) as f32 * 0.22 + n * 0.5 + east).min(5.2)
    } else if ty <= 13 {
        2.5 + n * 0.3
    } else {
        0.9 + n * 0.45 + (ty - 14).min(4) as f32 * 0.06
    }
}

pub fn build(ctx: &mut BuildCtx, game: &Game, key: SceneKey) -> SceneBuild {
    let shared = ctx.shared;
    let season = game.season;
    let mut out = SceneBuild::new(key, Vec2::new(MOUNTAIN_W as f32, MOUNTAIN_H as f32), LightingKind::Outdoor);
    let field = HeightField::new(game, MapId::Mountain);
    let (terrain, splat) = create_terrain_material(ctx.images, ctx.terrain_mats, game, MapId::Mountain);
    out.splat = Some(splat);
    out.push("MountainTerrain", ctx.meshes.add(build_terrain_mesh(&field, 16.0)), SceneMat::Terrain(terrain), false);
    if let Some(water) = build_water_mesh(&field, 0) {
        out.push("AlpineSpring", ctx.meshes.add(water), SceneMat::Water(shared.water.clone()), false);
    }
    let mut kit = Kit::default();
    let mut cliffs = Kit::default();

    // Terraced cliffs.
    let snow = season == Season::Inverno;
    let rock = [c(0.50, 0.48, 0.46), c(0.58, 0.55, 0.51), c(0.46, 0.44, 0.43)];
    let cap = if snow { c(0.92, 0.95, 1.0) } else if season == Season::Outono { c(0.62, 0.52, 0.26) } else { c(0.36, 0.58, 0.30) };
    for ty in 0..MOUNTAIN_H as i32 {
        for tx in 0..MOUNTAIN_W as i32 {
            if game.get_tile(MapId::Mountain, tx, ty) != tiles::CLIFF {
                continue;
            }
            let (x, z) = (tx as f32, ty as f32);
            let h = cliff_height(tx, ty);
            let bands = (h / 0.55).ceil() as i32;
            for i in 0..bands {
                let y0 = i as f32 * 0.55 - 0.1;
                let y1 = ((i + 1) as f32 * 0.55).min(h);
                let inset = hash2(x + i as f32, z) * 0.06;
                cliffs.solid.push_box(Vec3::new(x - 0.02 + inset, y0, z - 0.02 + inset), Vec3::new(x + 1.02 - inset, y1, z + 1.02 - inset), rock[(i as usize + tx as usize) % 3]);
            }
            cliffs.solid.push_box(Vec3::new(x - 0.04, h, z - 0.04), Vec3::new(x + 1.04, h + 0.12, z + 1.04), cap);
            if hash2(z, x) > 0.72 {
                let s = 0.25 + hash2(x * 3.0, z) * 0.2;
                cliffs.solid.push_foliage_lobe(Vec3::new(x + 0.5, h + 0.1, z + 0.5), Vec3::new(s, s * 0.7, s), 4, 6, rock[0], rock[1], cap, x + z);
            }
            if ty <= 9 && hash2(x * 1.9, z * 0.7) > 0.8 {
                push_pine(&mut cliffs, x + 0.5, z + 0.5, h + 0.05, season);
            }
        }
    }
    // Rock massif rising beyond the east edge (fills the view behind the cave).
    for ty in -6..MOUNTAIN_H as i32 + 4 {
        for tx in MOUNTAIN_W as i32..MOUNTAIN_W as i32 + 6 {
            let h = 3.0 + (tx - MOUNTAIN_W as i32) as f32 * 0.6 + hash2(tx as f32, ty as f32) * 0.8 - if ty > 13 { 1.2 } else { 0.0 };
            let (x, z) = (tx as f32, ty as f32);
            cliffs.solid.push_box(Vec3::new(x, -0.1, z), Vec3::new(x + 1.0, h, z + 1.0), rock[(tx + ty).rem_euclid(3) as usize]);
            cliffs.solid.push_box(Vec3::new(x - 0.03, h, z - 0.03), Vec3::new(x + 1.03, h + 0.1, z + 1.03), cap);
        }
    }

    push_cave_mouth(&mut kit, &mut out);
    out.occluders.push(Occluder { min: Vec3::new(25.0, 0.0, 6.0), max: Vec3::new(32.0, 5.5, 12.0), group: None });

    // Spring dressing: stones around the pool, lily pads, reeds.
    for ty in 17..=22 {
        for tx in 1..=6 {
            if game.get_tile(MapId::Mountain, tx, ty) == tiles::WATER || game.is_solid(MapId::Mountain, tx, ty) {
                continue;
            }
            let near = (-1..=1).any(|d| game.get_tile(MapId::Mountain, tx + d, ty) == tiles::WATER || game.get_tile(MapId::Mountain, tx, ty + d) == tiles::WATER);
            if near && (tx + ty) % 2 == 0 {
                push_boulder(&mut kit, tx as f32 + 0.5, ty as f32 + 0.5, 0.42, season);
            }
        }
    }
    for (lx, lz) in [(2.8f32, 18.9f32), (4.6, 20.3), (3.4, 20.9)] {
        kit.meadow.push_tapered_cylinder(Vec3::new(lx, -0.11, lz), 0.02, 0.22, 0.20, 8, c(0.14, 0.48, 0.20), c(0.24, 0.62, 0.26));
    }
    push_cascade(&mut kit, &field, 13.0, &mut out);
    push_outdoor_tiles(&mut kit, &mut out, game, MapId::Mountain, &field, true);
    for home in [Vec3::new(4.0, 0.7, 19.5), Vec3::new(13.0, 0.9, 1.0), Vec3::new(10.0, 0.8, 9.0), Vec3::new(18.0, 0.8, 17.0), Vec3::new(23.0, 0.9, 15.0)] {
        out.drifters.push(home);
    }

    let mut b = Batches::default();
    cliffs.flush("Cliffs", &mut b, shared, None);
    kit.flush("MountainProps", &mut b, shared, None);
    b.finish(ctx.meshes, &mut out);
    out
}

/// Timber-framed mine entrance cut into the massif's south face, with cart rails and a lamp.
fn push_cave_mouth(kit: &mut Kit, out: &mut SceneBuild) {
    let dark = c(0.05, 0.05, 0.07);
    // Recessed dark opening on the south face (z = 12) above the cave tiles (x 28..30).
    kit.solid.push_quad(Vec3::new(28.05, 0.0, 12.02), Vec3::new(29.95, 0.0, 12.02), Vec3::new(29.95, 2.0, 12.02), Vec3::new(28.05, 2.0, 12.02), dark);
    kit.solid.push_quad_with_normal(Vec3::new(28.0, 0.004, 14.0), Vec3::new(30.0, 0.004, 14.0), Vec3::new(30.0, 0.004, 12.0), Vec3::new(28.0, 0.004, 12.0), Vec3::Y, c(0.20, 0.18, 0.17));
    let timber = c(0.46, 0.31, 0.19);
    for x in [28.05f32, 29.95] {
        kit.solid.push_box(Vec3::new(x - 0.1, 0.0, 12.0), Vec3::new(x + 0.1, 2.15, 12.25), timber);
    }
    kit.solid.push_box(Vec3::new(27.8, 2.0, 11.95), Vec3::new(30.2, 2.28, 12.3), timber);
    kit.solid.push_box(Vec3::new(28.3, 2.32, 12.2), Vec3::new(29.7, 2.7, 12.28), c(0.66, 0.50, 0.30));
    // Mine cart rails leading in from the trail.
    for z in [12.62f32, 13.38] {
        kit.gloss.push_box(Vec3::new(26.4, 0.0, z - 0.03), Vec3::new(30.0, 0.05, z + 0.03), c(0.42, 0.40, 0.40));
    }
    let mut x = 26.5;
    while x < 29.9 {
        kit.solid.push_box(Vec3::new(x, 0.0, 12.45), Vec3::new(x + 0.14, 0.03, 13.55), c(0.38, 0.26, 0.17));
        x += 0.42;
    }
    let lamp = Vec3::new(30.2, 1.8, 12.35);
    kit.gloss.push_beam(Vec3::new(29.95, 2.05, 12.3), lamp + Vec3::Y * 0.2, 0.03, c(0.2, 0.2, 0.2));
    kit.lantern.push_box(lamp - Vec3::new(0.1, 0.12, 0.1), lamp + Vec3::new(0.1, 0.12, 0.1), WHITE);
    out.lights.push(SceneLight { pos: lamp + Vec3::Z * 0.4, color: Color::srgb(1.0, 0.74, 0.40), intensity: 7_000.0, range: 6.0, night_only: false, shadows: false });
    push_crate(kit, 30.55, 14.6, 0.5);
}

/// Cascade tumbling down the northern slope outside the trail (scenery only).
fn push_cascade(kit: &mut Kit, field: &HeightField, x: f32, out: &mut SceneBuild) {
    let steps = 24;
    let (z_top, z_bot) = (-9.0f32, -0.9f32);
    for i in 0..steps {
        let za = z_top + (z_bot - z_top) * i as f32 / steps as f32;
        let zb = z_top + (z_bot - z_top) * (i + 1) as f32 / steps as f32;
        let ya = field.height(x, za) + 0.08;
        let yb = field.height(x, zb) + 0.08;
        let w = 0.55 + i as f32 * 0.015;
        let k = 0.85 + ((i * 7) % 5) as f32 * 0.05;
        kit.gloss.push_quad(Vec3::new(x - w, ya, za), Vec3::new(x + w, ya, za), Vec3::new(x + w, yb, zb), Vec3::new(x - w, yb, zb), shade(c(0.74, 0.90, 1.0), k));
        if i % 3 == 0 {
            kit.solid.push_foliage_lobe(Vec3::new(x - w - 0.15, ya, za), Vec3::new(0.3, 0.22, 0.3), 4, 6, c(0.40, 0.40, 0.42), c(0.54, 0.54, 0.54), c(0.62, 0.62, 0.60), za);
            kit.solid.push_foliage_lobe(Vec3::new(x + w + 0.15, ya, za), Vec3::new(0.3, 0.22, 0.3), 4, 6, c(0.40, 0.40, 0.42), c(0.54, 0.54, 0.54), c(0.62, 0.62, 0.60), za + 1.0);
        }
    }
    let base = Vec3::new(x, field.height(x, z_bot) + 0.12, z_bot);
    kit.gloss.push_foliage_lobe(base, Vec3::new(0.9, 0.18, 0.5), 4, 8, c(0.80, 0.92, 1.0), c(0.92, 0.97, 1.0), WHITE, x);
    out.drifters.push(base + Vec3::Y * 0.6);
}
