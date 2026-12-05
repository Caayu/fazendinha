//! The seven interiors (Farmhouse, General Store, Ranch, Blacksmith, Tavern, Barn, Coop).
//!
//! Rooms are drawn as cutaways: a full-height back wall with windows, side walls that slope down
//! toward the camera and a knee-high front wall, so the whole room stays readable from the
//! 40-degree camera. Furniture follows the core's tile ids (so collisions match exactly); each
//! room adds its own wall dressing. Player decorations and coop eggs are dynamic (actors).

use bevy::prelude::*;
use fazendinha_wasm::{
    types::MapId,
    world::{Game, INDOOR_H, INDOOR_W},
};
use fazendinha_wasm::tiles;

use super::{kit::*, Batches, BuildCtx, LightingKind, SceneBuild, SceneKey, SceneLight};
use crate::meshes::hash2;

struct Theme {
    floor: [f32; 4],
    wall: [f32; 4],
    wainscot: [f32; 4],
    trim: [f32; 4],
    counter_top: [f32; 4],
    counter_front: [f32; 4],
    straw: bool,
    stone_floor: bool,
}

fn theme(map: MapId) -> Theme {
    let t = |floor, wall, wainscot, trim, counter_top, counter_front| Theme {
        floor,
        wall,
        wainscot,
        trim,
        counter_top,
        counter_front,
        straw: false,
        stone_floor: false,
    };
    match map {
        MapId::Farmhouse => t(c(0.76, 0.54, 0.33), c(0.97, 0.90, 0.74), c(0.56, 0.68, 0.52), c(0.40, 0.26, 0.16), c(0.70, 0.48, 0.30), c(0.60, 0.40, 0.24)),
        MapId::GeneralStore => t(c(0.82, 0.64, 0.42), c(0.80, 0.91, 0.84), c(0.26, 0.50, 0.48), c(0.30, 0.22, 0.15), c(0.97, 0.91, 0.76), c(0.28, 0.54, 0.50)),
        MapId::RanchShop => t(c(0.64, 0.44, 0.27), c(0.70, 0.34, 0.27), c(0.42, 0.28, 0.18), c(0.95, 0.92, 0.84), c(0.72, 0.52, 0.32), c(0.56, 0.36, 0.22)),
        MapId::Blacksmith => Theme { stone_floor: true, ..t(c(0.54, 0.52, 0.50), c(0.60, 0.58, 0.56), c(0.36, 0.30, 0.26), c(0.30, 0.22, 0.16), c(0.26, 0.27, 0.30), c(0.42, 0.30, 0.20)) },
        MapId::Tavern => t(c(0.68, 0.46, 0.28), c(0.97, 0.87, 0.72), c(0.42, 0.27, 0.17), c(0.36, 0.22, 0.14), c(0.52, 0.31, 0.19), c(0.44, 0.27, 0.16)),
        MapId::Barn => Theme { straw: true, ..t(c(0.90, 0.76, 0.42), c(0.55, 0.38, 0.24), c(0.44, 0.30, 0.19), c(0.34, 0.22, 0.14), WHITE, WHITE) },
        _ => Theme { straw: true, ..t(c(0.92, 0.80, 0.46), c(0.80, 0.64, 0.44), c(0.62, 0.46, 0.30), c(0.44, 0.30, 0.19), WHITE, WHITE) },
    }
}

const WALL_H: f32 = 3.3;

pub fn build(ctx: &mut BuildCtx, game: &Game, key: SceneKey) -> SceneBuild {
    let map = key.map();
    let th = theme(map);
    let mut out = SceneBuild::new(key, Vec2::new(INDOOR_W as f32, INDOOR_H as f32), LightingKind::Interior);
    let mut kit = Kit::default();
    let (w, h) = (INDOOR_W as i32, INDOOR_H as i32);

    // Dark surround so the clear colour never shows through gaps.
    kit.solid.push_quad_with_normal(Vec3::new(-20.0, -0.05, 30.0), Vec3::new(36.0, -0.05, 30.0), Vec3::new(36.0, -0.05, -20.0), Vec3::new(-20.0, -0.05, -20.0), Vec3::Y, c(0.10, 0.08, 0.07));

    // Floor.
    for ty in 1..h {
        for tx in 1..w - 1 {
            push_floor_tile(&mut kit, &th, tx, ty);
        }
    }
    push_room_shell(&mut kit, &th);

    // Furniture from the core's tiles.
    let mut rug_done = false;
    for ty in 0..h {
        for tx in 0..w {
            let t = game.get_tile(map, tx, ty);
            let (x, z) = (tx as f32, ty as f32);
            let (cx, cz) = (x + 0.5, z + 0.5);
            match t {
                tiles::BED if game.get_tile(map, tx, ty - 1) != tiles::BED => push_bed(&mut kit, x, z),
                tiles::STOVE if game.get_tile(map, tx - 1, ty) != tiles::STOVE => {
                    let ember = push_stove(&mut kit, x, z);
                    out.lights.push(SceneLight { pos: ember, color: Color::srgb(1.0, 0.58, 0.26), intensity: 9_000.0, range: 4.5, night_only: false, shadows: false });
                    out.smoke_vents.push(Vec3::new(x + 1.8, 2.5, z + 0.24));
                }
                tiles::FLOWERBED => push_potted_plant(&mut kit, cx, cz, false),
                tiles::POTTED_PLANT => push_potted_plant(&mut kit, cx, cz, true),
                tiles::COUNTER => push_counter(&mut kit, x, z, th.counter_top, th.counter_front),
                tiles::TROUGH => push_trough(&mut kit, x, z),
                tiles::NESTING_BOX => push_nest_box(&mut kit, x, z),
                tiles::BARREL => push_barrel(&mut kit, cx, cz),
                tiles::HAY_BALE => push_hay_bale(&mut kit, cx, cz),
                tiles::CRATE => push_crate(&mut kit, cx, cz, 0.62),
                tiles::TABLE => {
                    let cloth = if map == MapId::Tavern { c(0.86, 0.30, 0.30) } else { c(0.96, 0.94, 0.86) };
                    push_table(&mut kit, cx, cz, Some(cloth));
                    push_chair(&mut kit, cx - 0.38, cz + 0.05, false);
                    push_chair(&mut kit, cx + 0.38, cz + 0.05, false);
                }
                tiles::BOOKSHELF => push_bookshelf(&mut kit, cx, z + 0.55, (tx * 7 + ty) as u32),
                tiles::RUG if !rug_done => {
                    rug_done = true;
                    let (rx0, rz0, rw, rd) = rug_extent(game, map);
                    let (base, trim) = match map {
                        MapId::GeneralStore => (c(0.30, 0.52, 0.56), c(0.94, 0.86, 0.62)),
                        MapId::Blacksmith => (c(0.42, 0.30, 0.24), c(0.80, 0.58, 0.34)),
                        MapId::Tavern => (c(0.56, 0.22, 0.20), c(0.94, 0.76, 0.40)),
                        _ => (c(0.66, 0.27, 0.31), c(0.90, 0.74, 0.48)),
                    };
                    push_rug(&mut kit, rx0, rz0, rw, rd, base, trim);
                }
                _ => {}
            }
        }
    }

    dress_room(&mut kit, &mut out, game, map, &th);

    // Warm room light and sconces (always on; windows carry the time of day).
    out.lights.push(SceneLight { pos: Vec3::new(8.0, 3.4, 7.0), color: Color::srgb(1.0, 0.86, 0.66), intensity: 26_000.0, range: 12.0, night_only: false, shadows: false });
    for sx in [2.6f32, 13.4] {
        let p = Vec3::new(sx, 2.25, 1.95);
        kit.gloss.push_box(p - Vec3::new(0.06, 0.25, 0.04), p + Vec3::new(0.06, -0.12, 0.08), c(0.25, 0.22, 0.20));
        kit.lantern.push_tapered_cylinder(p + Vec3::new(0.0, -0.12, 0.14), 0.26, 0.10, 0.08, 8, WHITE, WHITE);
        out.lights.push(SceneLight { pos: p + Vec3::new(0.0, 0.0, 0.5), color: Color::srgb(1.0, 0.78, 0.48), intensity: 5_500.0, range: 5.0, night_only: false, shadows: false });
    }
    for i in 0..8 {
        let f = i as f32;
        out.drifters.push(Vec3::new(2.5 + (f * 1.7) % 11.0, 1.2 + (f * 0.37) % 1.2, 3.5 + (f * 2.3) % 6.0));
    }

    let mut b = Batches::default();
    kit.flush("Room", &mut b, ctx.shared, None);
    b.finish(ctx.meshes, &mut out);
    out
}

fn rug_extent(game: &Game, map: MapId) -> (f32, f32, f32, f32) {
    let (mut x0, mut z0, mut x1, mut z1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for ty in 0..INDOOR_H as i32 {
        for tx in 0..INDOOR_W as i32 {
            if game.get_tile(map, tx, ty) == tiles::RUG {
                x0 = x0.min(tx);
                z0 = z0.min(ty);
                x1 = x1.max(tx);
                z1 = z1.max(ty);
            }
        }
    }
    (x0 as f32, z0 as f32, (x1 - x0 + 1) as f32, (z1 - z0 + 1) as f32)
}

fn push_floor_tile(kit: &mut Kit, th: &Theme, tx: i32, ty: i32) {
    let (x, z) = (tx as f32, ty as f32);
    if th.straw {
        let k = 0.92 + hash2(x, z) * 0.12;
        kit.solid.push_quad_with_normal(Vec3::new(x, 0.0, z + 1.0), Vec3::new(x + 1.0, 0.0, z + 1.0), Vec3::new(x + 1.0, 0.0, z), Vec3::new(x, 0.0, z), Vec3::Y, shade(th.floor, k));
        for i in 0..7 {
            let s1 = hash2(x * 3.1 + i as f32, z * 1.7);
            let s2 = hash2(z * 2.3 + i as f32 * 1.9, x);
            let p = Vec3::new(x + 0.1 + s1 * 0.8, 0.01, z + 0.1 + s2 * 0.8);
            let a = s1 * std::f32::consts::TAU;
            let d = Vec3::new(a.cos() * 0.18, 0.0, a.sin() * 0.18);
            let n = Vec3::new(-d.z, 0.0, d.x).normalize_or_zero() * 0.02;
            kit.solid.push_quad_with_normal(p - d - n, p + d - n, p + d + n, p - d + n, Vec3::Y, shade(th.floor, 0.75 + s2 * 0.4));
        }
        return;
    }
    if th.stone_floor {
        for (ox, oz) in [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)] {
            let k = 0.86 + hash2(x + ox, z + oz) * 0.22;
            let (a, b) = (x + ox + 0.02, z + oz + 0.02);
            kit.solid.push_quad_with_normal(Vec3::new(a, 0.0, b + 0.46), Vec3::new(a + 0.46, 0.0, b + 0.46), Vec3::new(a + 0.46, 0.0, b), Vec3::new(a, 0.0, b), Vec3::Y, shade(th.floor, k));
        }
        kit.solid.push_quad_with_normal(Vec3::new(x, -0.01, z + 1.0), Vec3::new(x + 1.0, -0.01, z + 1.0), Vec3::new(x + 1.0, -0.01, z), Vec3::new(x, -0.01, z), Vec3::Y, shade(th.floor, 0.55));
        return;
    }
    // Planks run east-west, four per tile, with staggered joints.
    for p in 0..4 {
        let z0 = z + p as f32 * 0.25;
        let k = 0.86 + hash2(x * 1.3 + p as f32, z) * 0.22;
        let col = shade(th.floor, k);
        kit.solid.push_quad_with_normal(Vec3::new(x, 0.0, z0 + 0.24), Vec3::new(x + 1.0, 0.0, z0 + 0.24), Vec3::new(x + 1.0, 0.0, z0), Vec3::new(x, 0.0, z0), Vec3::Y, col);
        kit.solid.push_quad_with_normal(Vec3::new(x, -0.002, z0 + 0.25), Vec3::new(x + 1.0, -0.002, z0 + 0.25), Vec3::new(x + 1.0, -0.002, z0 + 0.24), Vec3::new(x, -0.002, z0 + 0.24), Vec3::Y, shade(th.floor, 0.55));
        if (tx + p) % 2 == 0 {
            let jx = x + 0.5;
            kit.solid.push_quad_with_normal(Vec3::new(jx - 0.01, 0.001, z0 + 0.24), Vec3::new(jx + 0.01, 0.001, z0 + 0.24), Vec3::new(jx + 0.01, 0.001, z0), Vec3::new(jx - 0.01, 0.001, z0), Vec3::Y, shade(th.floor, 0.6));
        }
    }
}

/// Back wall with wainscot, sloped side walls and the knee-high front wall (door gap 7..9).
fn push_room_shell(kit: &mut Kit, th: &Theme) {
    let (w, h) = (INDOOR_W as f32, INDOOR_H as f32);
    // Back wall: face at z = 2.
    kit.solid.push_box(Vec3::new(0.7, 0.0, 1.65), Vec3::new(w - 0.7, WALL_H, 2.0), th.wall);
    kit.solid.push_box(Vec3::new(0.7, 0.0, 1.98), Vec3::new(w - 0.7, 1.05, 2.04), th.wainscot);
    kit.solid.push_box(Vec3::new(0.7, 1.05, 1.98), Vec3::new(w - 0.7, 1.13, 2.08), th.trim);
    kit.solid.push_box(Vec3::new(0.6, WALL_H, 1.55), Vec3::new(w - 0.6, WALL_H + 0.14, 2.1), th.trim);
    if !th.straw {
        // Wallpaper stripes.
        let mut x = 1.2;
        while x < w - 1.0 {
            kit.solid.push_box(Vec3::new(x, 1.13, 1.995), Vec3::new(x + 0.12, WALL_H, 2.01), shade(th.wall, 0.93));
            x += 0.6;
        }
    } else {
        // Vertical boards.
        let mut x = 1.0;
        while x < w - 1.0 {
            kit.solid.push_box(Vec3::new(x, 0.0, 1.995), Vec3::new(x + 0.03, WALL_H, 2.02), shade(th.wall, 0.7));
            x += 0.42;
        }
    }
    // Side walls slope from full height at the back to knee height at the front.
    for (x_in, x_out, nx) in [(1.0f32, 0.7f32, 1.0f32), (w - 1.0, w - 0.7, -1.0)] {
        let top = |z: f32| 0.55 + (WALL_H - 0.55) * (1.0 - ((z - 2.0) / (h - 2.6)).clamp(0.0, 1.0)).powf(0.8);
        let steps = 12;
        for i in 0..steps {
            let za = 2.0 + (h - 0.6 - 2.0) * i as f32 / steps as f32;
            let zb = 2.0 + (h - 0.6 - 2.0) * (i + 1) as f32 / steps as f32;
            let (ya, yb) = (top(za), top(zb));
            let n = Vec3::new(nx, 0.0, 0.0);
            let col = th.wall;
            if nx > 0.0 {
                kit.solid.push_quad_with_normal(Vec3::new(x_in, 0.0, zb), Vec3::new(x_in, 0.0, za), Vec3::new(x_in, ya, za), Vec3::new(x_in, yb, zb), n, col);
            } else {
                kit.solid.push_quad_with_normal(Vec3::new(x_in, 0.0, za), Vec3::new(x_in, 0.0, zb), Vec3::new(x_in, yb, zb), Vec3::new(x_in, ya, za), n, col);
            }
            let (xa, xb) = if nx > 0.0 { (x_out, x_in) } else { (x_in, x_out) };
            kit.solid.push_quad_with_normal(Vec3::new(xa, ya, za), Vec3::new(xb, ya, za), Vec3::new(xb, yb, zb), Vec3::new(xa, yb, zb), Vec3::Y, th.trim);
            kit.solid.push_quad_with_normal(Vec3::new(xa, 0.0, za), Vec3::new(xb, 0.0, za), Vec3::new(xb, ya, za), Vec3::new(xa, ya, za), Vec3::NEG_Z, shade(th.trim, 0.8));
            kit.solid.push_box(Vec3::new(x_in.min(x_in + nx * 0.06), 0.0, za), Vec3::new(x_in.max(x_in + nx * 0.06), 0.16, zb), th.trim);
        }
    }
    // Front wall (knee height) leaves the doorway (x 7..9) open.
    for (x0, x1) in [(0.7f32, 7.0f32), (9.0, w - 0.7)] {
        kit.solid.push_box(Vec3::new(x0, 0.0, h - 0.95), Vec3::new(x1, 0.55, h - 0.62), th.wall);
        kit.solid.push_box(Vec3::new(x0 - 0.04, 0.55, h - 0.99), Vec3::new(x1 + 0.04, 0.65, h - 0.58), th.trim);
    }
    // Door mat.
    kit.solid.push_quad_with_normal(Vec3::new(7.1, 0.006, 11.4), Vec3::new(8.9, 0.006, 11.4), Vec3::new(8.9, 0.006, 10.2), Vec3::new(7.1, 0.006, 10.2), Vec3::Y, c(0.66, 0.50, 0.30));
}

/// Window in the back wall looking outside.
fn back_window(kit: &mut Kit, th: &Theme, x: f32, y0: f32, w: f32, h: f32, curtains: Option<[f32; 4]>) {
    let hw = w * 0.5;
    kit.solid.push_box(Vec3::new(x - hw - 0.08, y0 - 0.08, 1.97), Vec3::new(x + hw + 0.08, y0 + h + 0.08, 2.06), th.trim);
    kit.sky.push_quad(Vec3::new(x - hw, y0, 2.065), Vec3::new(x + hw, y0, 2.065), Vec3::new(x + hw, y0 + h, 2.065), Vec3::new(x - hw, y0 + h, 2.065), WHITE);
    kit.solid.push_box(Vec3::new(x - 0.025, y0, 2.06), Vec3::new(x + 0.025, y0 + h, 2.09), th.trim);
    kit.solid.push_box(Vec3::new(x - hw, y0 + h * 0.5 - 0.02, 2.06), Vec3::new(x + hw, y0 + h * 0.5 + 0.02, 2.09), th.trim);
    kit.solid.push_box(Vec3::new(x - hw - 0.14, y0 - 0.16, 2.0), Vec3::new(x + hw + 0.14, y0 - 0.08, 2.2), shade(th.trim, 1.2));
    if let Some(cur) = curtains {
        for side in [-1.0f32, 1.0] {
            let cx = x + side * (hw + 0.05);
            kit.solid.push_box(Vec3::new(cx - 0.14, y0 - 0.1, 2.08), Vec3::new(cx + 0.14, y0 + h + 0.12, 2.16), cur);
        }
        kit.gloss.push_beam(Vec3::new(x - hw - 0.3, y0 + h + 0.2, 2.14), Vec3::new(x + hw + 0.3, y0 + h + 0.2, 2.14), 0.04, c(0.30, 0.22, 0.14));
    }
}

/// Small framed picture on the back wall.
fn picture(kit: &mut Kit, x: f32, y: f32, w: f32, h: f32, frame: [f32; 4], art: [[f32; 4]; 3]) {
    kit.solid.push_box(Vec3::new(x - w * 0.5, y, 1.99), Vec3::new(x + w * 0.5, y + h, 2.06), frame);
    kit.solid.push_box(Vec3::new(x - w * 0.5 + 0.06, y + 0.06, 2.06), Vec3::new(x + w * 0.5 - 0.06, y + h - 0.06, 2.065), art[0]);
    kit.solid.push_box(Vec3::new(x - w * 0.5 + 0.06, y + 0.06, 2.065), Vec3::new(x + w * 0.5 - 0.06, y + h * 0.45, 2.07), art[1]);
    kit.solid.push_box(Vec3::new(x - 0.08, y + h * 0.45, 2.065), Vec3::new(x + 0.12, y + h * 0.75, 2.072), art[2]);
}

/// Wall shelf with goods (jars, boxes, bottles).
fn wall_shelf(kit: &mut Kit, x0: f32, x1: f32, y: f32, wood: [f32; 4], seed: u32, bottles: bool) {
    kit.solid.push_box(Vec3::new(x0, y - 0.05, 2.0), Vec3::new(x1, y, 2.32), wood);
    for bx in [x0 + 0.1, x1 - 0.1] {
        kit.solid.push_box(Vec3::new(bx - 0.03, y - 0.25, 2.0), Vec3::new(bx + 0.03, y - 0.05, 2.25), shade(wood, 0.8));
    }
    let goods = [c(0.86, 0.36, 0.32), c(0.40, 0.62, 0.86), c(0.98, 0.84, 0.40), c(0.52, 0.76, 0.46), c(0.90, 0.62, 0.78), c(0.96, 0.94, 0.86)];
    let mut x = x0 + 0.12;
    let mut i = seed as usize;
    while x < x1 - 0.2 {
        let w = 0.14 + hash2(x, y + seed as f32) * 0.12;
        let h = 0.16 + hash2(y, x * 3.0) * 0.18;
        let col = goods[i % goods.len()];
        if bottles {
            kit.gloss.push_tapered_cylinder(Vec3::new(x + w * 0.5, y, 2.16), h + 0.08, 0.06, 0.035, 8, shade(col, 0.6), col);
        } else if i % 3 == 0 {
            kit.gloss.push_tapered_cylinder(Vec3::new(x + w * 0.5, y, 2.16), h, w * 0.45, w * 0.42, 10, col, shade(col, 1.15));
        } else {
            kit.solid.push_box(Vec3::new(x, y, 2.06), Vec3::new(x + w, y + h, 2.28), col);
        }
        x += w + 0.06;
        i += 1;
    }
}

fn dress_room(kit: &mut Kit, out: &mut SceneBuild, game: &Game, map: MapId, th: &Theme) {
    let _ = game;
    match map {
        MapId::Farmhouse => {
            back_window(kit, th, 4.6, 1.35, 1.2, 1.1, Some(c(0.92, 0.62, 0.66)));
            back_window(kit, th, 9.6, 1.35, 1.2, 1.1, Some(c(0.92, 0.62, 0.66)));
            picture(kit, 7.1, 1.6, 0.9, 0.7, c(0.50, 0.32, 0.20), [c(0.62, 0.82, 0.96), c(0.36, 0.66, 0.34), c(0.96, 0.92, 0.70)]);
            // Wall clock.
            kit.solid.push_box(Vec3::new(10.75, 2.05, 1.99), Vec3::new(11.25, 2.55, 2.06), c(0.50, 0.32, 0.20));
            kit.solid.push_box(Vec3::new(10.82, 2.12, 2.06), Vec3::new(11.18, 2.48, 2.07), c(0.98, 0.96, 0.90));
            kit.solid.push_box(Vec3::new(10.99, 2.3, 2.07), Vec3::new(11.01, 2.45, 2.08), c(0.2, 0.2, 0.2));
            wall_shelf(kit, 5.8, 8.4, 2.75, c(0.56, 0.38, 0.24), 3, false);
            // Bedside lamp and quilt chest.
            let lamp = push_floor_lamp(kit, 1.45, 5.6);
            out.lights.push(SceneLight { pos: lamp, color: Color::srgb(1.0, 0.80, 0.52), intensity: 4_000.0, range: 4.0, night_only: false, shadows: false });
        }
        MapId::GeneralStore => {
            back_window(kit, th, 2.4, 1.4, 1.0, 1.1, None);
            back_window(kit, th, 13.6, 1.4, 1.0, 1.1, None);
            for (i, y) in [1.35f32, 1.95, 2.55].into_iter().enumerate() {
                wall_shelf(kit, 3.6, 12.4, y, c(0.52, 0.36, 0.22), i as u32 * 5, false);
            }
            // Store sign above the shelves.
            kit.solid.push_box(Vec3::new(6.2, 2.85, 1.98), Vec3::new(9.8, 3.22, 2.08), c(0.28, 0.52, 0.48));
            kit.solid.push_box(Vec3::new(6.35, 2.92, 2.08), Vec3::new(9.65, 3.15, 2.09), c(0.98, 0.92, 0.70));
            // Grain sacks under the counter ends.
            for x in [3.4f32, 12.6] {
                kit.solid.push_foliage_lobe(Vec3::new(x, 0.32, 4.5), Vec3::new(0.28, 0.34, 0.24), 5, 8, c(0.70, 0.58, 0.40), c(0.86, 0.74, 0.54), c(0.94, 0.86, 0.66), x);
            }
        }
        MapId::RanchShop => {
            back_window(kit, th, 3.0, 1.4, 1.1, 1.1, Some(c(0.94, 0.92, 0.84)));
            back_window(kit, th, 13.0, 1.4, 1.1, 1.1, Some(c(0.94, 0.92, 0.84)));
            // Saddle rack, horseshoe and rope coils.
            kit.solid.push_box(Vec3::new(5.0, 1.7, 2.0), Vec3::new(6.4, 1.78, 2.4), c(0.40, 0.26, 0.16));
            kit.solid.push_foliage_lobe(Vec3::new(5.7, 1.92, 2.22), Vec3::new(0.55, 0.2, 0.22), 4, 8, c(0.42, 0.22, 0.12), c(0.62, 0.36, 0.20), c(0.74, 0.46, 0.26), 2.0);
            for i in 0..7 {
                let a = std::f32::consts::PI * (0.15 + i as f32 / 6.0 * 0.7);
                let p = Vec3::new(8.0 + a.cos() * 0.28, 2.3 + a.sin() * 0.28, 2.03);
                kit.gloss.push_box(p - Vec3::splat(0.04), p + Vec3::splat(0.04), c(0.60, 0.60, 0.64));
            }
            for x in [9.8f32, 10.6] {
                kit.solid.push_tapered_cylinder(Vec3::new(x, 1.6, 2.1), 0.6, 0.22, 0.22, 10, c(0.78, 0.66, 0.44), c(0.86, 0.74, 0.52));
            }
            wall_shelf(kit, 11.2, 12.4, 2.7, c(0.44, 0.30, 0.18), 1, false);
        }
        MapId::Blacksmith => {
            back_window(kit, th, 7.6, 1.8, 1.0, 0.9, None);
            // Forge hearth built into the back wall with glowing coals and a hood.
            kit.solid.push_box(Vec3::new(10.0, 0.0, 1.7), Vec3::new(13.4, 0.95, 2.3), c(0.48, 0.30, 0.22));
            kit.ember.push_box(Vec3::new(10.35, 0.95, 1.8), Vec3::new(13.05, 1.02, 2.22), c(1.0, 0.42, 0.12));
            kit.solid.push_quad(Vec3::new(10.0, 2.0, 2.4), Vec3::new(13.4, 2.0, 2.4), Vec3::new(13.0, 3.2, 2.0), Vec3::new(10.4, 3.2, 2.0), c(0.34, 0.34, 0.36));
            out.lights.push(SceneLight { pos: Vec3::new(11.7, 1.4, 2.8), color: Color::srgb(1.0, 0.50, 0.18), intensity: 16_000.0, range: 6.5, night_only: false, shadows: false });
            // Tool rack: hammers, tongs and a pickaxe silhouette.
            kit.solid.push_box(Vec3::new(2.4, 2.25, 2.0), Vec3::new(6.2, 2.33, 2.16), c(0.36, 0.26, 0.18));
            for (i, x) in [2.8f32, 3.6, 4.4, 5.2, 5.9].into_iter().enumerate() {
                kit.solid.push_beam(Vec3::new(x, 2.2, 2.1), Vec3::new(x, 1.35, 2.1), 0.05, c(0.52, 0.36, 0.22));
                let head = if i % 2 == 0 { Vec3::new(0.18, 0.08, 0.06) } else { Vec3::new(0.06, 0.18, 0.06) };
                kit.gloss.push_box(Vec3::new(x, 1.35, 2.1) - head, Vec3::new(x, 1.35, 2.1) + head, c(0.32, 0.33, 0.36));
            }
        }
        MapId::Tavern => {
            back_window(kit, th, 2.4, 1.4, 1.0, 1.1, Some(c(0.70, 0.24, 0.22)));
            // Bottle shelves behind the bar and a stone fireplace.
            for (i, y) in [1.5f32, 2.1, 2.7].into_iter().enumerate() {
                wall_shelf(kit, 4.2, 10.6, y, c(0.40, 0.25, 0.15), i as u32 * 3, true);
            }
            kit.solid.push_box(Vec3::new(11.8, 0.0, 1.6), Vec3::new(14.6, 1.6, 2.25), c(0.66, 0.62, 0.58));
            kit.solid.push_box(Vec3::new(12.3, 0.1, 2.2), Vec3::new(14.1, 1.05, 2.27), c(0.16, 0.12, 0.10));
            kit.ember.push_box(Vec3::new(12.5, 0.1, 2.0), Vec3::new(13.9, 0.32, 2.24), c(1.0, 0.50, 0.16));
            kit.solid.push_box(Vec3::new(11.7, 1.6, 1.55), Vec3::new(14.7, 1.74, 2.35), c(0.42, 0.27, 0.17));
            kit.solid.push_box(Vec3::new(12.3, 1.74, 1.6), Vec3::new(14.1, WALL_H, 2.05), c(0.62, 0.58, 0.54));
            out.lights.push(SceneLight { pos: Vec3::new(13.2, 0.6, 2.9), color: Color::srgb(1.0, 0.56, 0.24), intensity: 12_000.0, range: 6.0, night_only: false, shadows: false });
            push_bulb_string(kit, Vec3::new(1.1, 3.1, 2.1), Vec3::new(14.9, 3.1, 2.1), 18);
        }
        MapId::Barn => {
            back_window(kit, th, 4.5, 2.2, 0.9, 0.7, None);
            back_window(kit, th, 11.5, 2.2, 0.9, 0.7, None);
            for x in [2.5f32, 5.5, 8.0, 10.5, 13.5] {
                kit.solid.push_box(Vec3::new(x - 0.08, 0.0, 1.9), Vec3::new(x + 0.08, WALL_H, 2.12), c(0.40, 0.27, 0.17));
            }
            kit.solid.push_box(Vec3::new(1.0, 1.6, 2.0), Vec3::new(15.0, 1.7, 2.14), c(0.40, 0.27, 0.17));
            for x in [5.5f32, 10.5] {
                let p = Vec3::new(x, 2.0, 2.3);
                kit.lantern.push_box(p - Vec3::new(0.1, 0.14, 0.1), p + Vec3::new(0.1, 0.14, 0.1), WHITE);
                out.lights.push(SceneLight { pos: p + Vec3::Z * 0.4, color: Color::srgb(1.0, 0.76, 0.42), intensity: 6_000.0, range: 5.0, night_only: false, shadows: false });
            }
        }
        _ => {
            back_window(kit, th, 8.0, 2.0, 0.8, 0.8, None);
            // Perches.
            for (y, x0, x1) in [(1.3f32, 9.0f32, 14.0f32), (2.1, 1.5, 6.5)] {
                kit.solid.push_beam(Vec3::new(x0, y, 2.35), Vec3::new(x1, y, 2.35), 0.07, c(0.56, 0.40, 0.24));
                for x in [x0 + 0.2, x1 - 0.2] {
                    kit.solid.push_box(Vec3::new(x - 0.03, y - 0.03, 2.0), Vec3::new(x + 0.03, y + 0.03, 2.38), c(0.44, 0.30, 0.19));
                }
            }
            let p = Vec3::new(8.0, 2.9, 2.3);
            kit.lantern.push_box(p - Vec3::new(0.1, 0.14, 0.1), p + Vec3::new(0.1, 0.14, 0.1), WHITE);
        }
    }
}
