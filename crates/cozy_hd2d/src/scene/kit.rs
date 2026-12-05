//! Modular, reusable prop kit shared by every scene.
//!
//! Props are pushed into a [`Kit`] (one mesh builder per material family) and flushed into the
//! scene's batches, so a whole map renders in a handful of draw calls. Colours are linear vertex
//! colours over white materials, keeping one material per family.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use fazendinha_wasm::{
    types::{MapId, Season},
    world::Game,
};
use fazendinha_wasm::tiles;

use super::{ground::HeightField, Batches, SceneMat};
use crate::{
    materials::SharedMaterials,
    meshes::{hash2, srgb_lin, MeshBuilder},
};

pub const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

pub fn c(r: f32, g: f32, b: f32) -> [f32; 4] {
    srgb_lin(r, g, b)
}

pub fn shade(col: [f32; 4], k: f32) -> [f32; 4] {
    [(col[0] * k).min(1.0), (col[1] * k).min(1.0), (col[2] * k).min(1.0), col[3]]
}

/// One builder per material family. Flush once per occluder group.
#[derive(Default)]
pub struct Kit {
    /// Matte painted wood, plaster, stone, cloth.
    pub solid: MeshBuilder,
    /// Varnish, glass, metal.
    pub gloss: MeshBuilder,
    /// Window panes (glow at night).
    pub window: MeshBuilder,
    /// Lamp glass (always faintly lit, bright at night).
    pub lantern: MeshBuilder,
    /// Embers, forge, crystals (self-lit, vertex-coloured).
    pub ember: MeshBuilder,
    /// Swaying tree crowns and shrubs.
    pub canopy: MeshBuilder,
    /// Swaying grass and flowers (no shadows).
    pub meadow: MeshBuilder,
    /// Interior window panes: bright daylight by day, deep blue at night.
    pub sky: MeshBuilder,
}

impl Kit {
    pub fn flush(self, name: &str, b: &mut Batches, shared: &SharedMaterials, group: Option<u16>) {
        let parts = [
            ("solid", self.solid, SceneMat::Std(shared.painted.clone()), true),
            ("gloss", self.gloss, SceneMat::Std(shared.painted_gloss.clone()), true),
            ("window", self.window, SceneMat::Std(shared.window_glow.clone()), false),
            ("lantern", self.lantern, SceneMat::Std(shared.lantern_glow.clone()), false),
            ("ember", self.ember, SceneMat::Std(shared.ember_glow.clone()), false),
            ("canopy", self.canopy, SceneMat::Wind(shared.tree_canopy_wind.clone()), true),
            ("meadow", self.meadow, SceneMat::Wind(shared.meadow_foliage_wind.clone()), false),
            ("sky", self.sky, SceneMat::Std(shared.window_indoor.clone()), false),
        ];
        for (suffix, builder, mat, shadows) in parts {
            if builder.is_empty() {
                continue;
            }
            let key = format!("{name}_{suffix}");
            let target = if shadows { b.get(&key, &mat, group) } else { b.get_unshadowed(&key, &mat, group) };
            append(target, builder);
        }
    }
}

pub fn append(dst: &mut MeshBuilder, src: MeshBuilder) {
    let base = dst.positions.len() as u32;
    dst.positions.extend(src.positions);
    dst.normals.extend(src.normals);
    dst.uvs.extend(src.uvs);
    dst.colors.extend(src.colors);
    dst.indices.extend(src.indices.into_iter().map(|i| i + base));
}

// ---------------------------------------------------------------------------------------------
// Vegetation
// ---------------------------------------------------------------------------------------------

/// Seasonal crown palette, `None` keeps the experiment's spring palette.
pub fn seasonal_canopy(season: Season, blossom: bool, hue: f32) -> Option<([f32; 4], [f32; 4], [f32; 4])> {
    match season {
        Season::Primavera => None,
        Season::Verao => Some((
            c(0.06, 0.26 + hue * 0.3, 0.15),
            c(0.12 + hue * 0.3, 0.46 + hue, 0.14),
            c(0.32 + hue, 0.70, 0.20),
        )),
        Season::Outono => {
            if blossom || hue > 0.05 {
                Some((c(0.46, 0.14, 0.08), c(0.86, 0.36, 0.12), c(1.0, 0.70, 0.26)))
            } else {
                Some((c(0.36, 0.16, 0.05), c(0.80, 0.46, 0.10), c(0.97, 0.72, 0.22)))
            }
        }
        Season::Inverno => Some((c(0.16, 0.26, 0.26), c(0.34, 0.46, 0.44), c(0.93, 0.96, 1.0))),
    }
}

/// Stylised multi-lobe tree matching the farm's trees.
pub fn push_tree(kit: &mut Kit, x: f32, z: f32, base_y: f32, season: Season, seed: f32) {
    let blossom = (seed as i32).rem_euclid(9) == 0;
    grow_tree(&mut kit.solid, &mut kit.canopy, &mut kit.gloss, x, z, base_y, season, seed, blossom);
}

/// Broadleaf tree shared by every outdoor map: a flared, rooted trunk with forked limbs and a
/// "cumulus" crown of many small foliage puffs around a core. Puffs on the sun side and on top are
/// lighter, those underneath and behind darker, which reads as volume and ambient occlusion from
/// the game camera. Some trees carry fruit in summer and autumn.
#[allow(clippy::too_many_arguments)]
pub fn grow_tree(trunk: &mut MeshBuilder, crown: &mut MeshBuilder, fruit: &mut MeshBuilder, x: f32, z: f32, base_y: f32, season: Season, seed: f32, blossom: bool) {
    let jx = (hash2(x, z) - 0.5) * 0.24;
    let jz = (hash2(z, x) - 0.5) * 0.24;
    let x = x + jx;
    let z = z + jz;
    let scale = 0.88 + hash2(x * 2.1, z * 1.7) * 0.34;
    let trunk_h = 1.6 * scale;
    let bark_dark = c(0.30, 0.19, 0.13);
    let bark_warm = c(0.50, 0.33, 0.21);
    trunk.push_tapered_cylinder(Vec3::new(x, base_y - 0.08, z), trunk_h, 0.25 * scale, 0.13 * scale, 9, bark_dark, bark_warm);
    // Root flare.
    for i in 0..4 {
        let a = i as f32 * 1.571 + hash2(x * 1.9, z) * 1.2;
        trunk.push_beam(Vec3::new(x, base_y + 0.2 * scale, z), Vec3::new(x + a.cos() * 0.4 * scale, base_y - 0.03, z + a.sin() * 0.34 * scale), 0.085 * scale, bark_dark);
    }
    if season == Season::Inverno {
        // Broadleaf trees are deciduous: bare limbs with snow in winter (D-29).
        bare_crown(trunk, Vec3::new(x, base_y, z), trunk_h, scale, seed, bark_dark, bark_warm);
        return;
    }
    // Forked limbs reaching into the crown.
    for (dx, dz, k) in [(-0.46f32, -0.16f32, 0.70f32), (0.44, 0.2, 0.76), (0.06, -0.42, 0.82)] {
        trunk.push_beam(
            Vec3::new(x, base_y + trunk_h * k, z),
            Vec3::new(x + dx * scale, base_y + trunk_h * (k + 0.42), z + dz * scale),
            0.10 * scale,
            bark_warm,
        );
    }
    let hue = hash2(x * 5.3, z * 3.9) * 0.08;
    let (cb, cm, ct) = seasonal_canopy(season, blossom, hue).unwrap_or(if blossom {
        (c(0.68, 0.38, 0.54), c(0.95, 0.64, 0.76), c(1.00, 0.86, 0.90))
    } else {
        (c(0.07, 0.27 + hue * 0.5, 0.18), c(0.16 + hue * 0.4, 0.52 + hue, 0.18), c(0.46 + hue, 0.80, 0.26))
    });
    let cy = base_y + trunk_h + 0.5 * scale;
    let center = Vec3::new(x, cy, z);
    // The whole crown's volume: every puff is lit and shaded as part of it (soft canopy, no
    // separate balls), with a little of its own roundness for clumpy detail.
    let crown_c = center + Vec3::Y * 0.36 * scale;
    let crown_r = Vec3::new(1.28, 0.92, 1.18) * scale;
    // Core mass (darker, mostly hidden).
    crown.push_crown_puff(center + Vec3::Y * 0.12 * scale, Vec3::new(0.92, 0.74, 0.86) * scale, 6, 10, crown_c, crown_r, (shade(cb, 0.85), shade(cm, 0.85), cm), seed);
    // Rim puffs: a lower ring and an upper ring, offset so the silhouette is bumpy.
    // The sun stays south of the valley (towards the camera), drifting east to west.
    let sun = Vec3::new(0.12, 0.0, 1.0).normalize();
    let mut puff = |off: Vec3, r: f32, i: usize| {
        let dir = Vec3::new(off.x, 0.0, off.z).normalize_or_zero();
        // Small per-puff value shifts keep the clumps readable under the shared shading.
        let lit = (0.97 + 0.04 * dir.dot(sun) + 0.05 * (off.y / scale).clamp(-0.4, 0.8) + (hash2(seed, i as f32) - 0.5) * 0.06).clamp(0.9, 1.04);
        let rr = Vec3::new(r, r * 0.84, r) * scale;
        crown.push_crown_puff(center + off, rr, 6, 10, crown_c, crown_r, (shade(cb, lit * 0.95), shade(cm, lit), shade(ct, lit)), seed * 1.3 + i as f32 * 2.7);
    };
    let n_low = 8;
    for i in 0..n_low {
        let a = i as f32 / n_low as f32 * TAU + hash2(seed, x) * 0.8;
        let rad = (0.78 + hash2(a, seed) * 0.16) * scale;
        let off = Vec3::new(a.cos() * rad, -0.08 * scale + hash2(seed, a) * 0.16 * scale, a.sin() * rad * 0.9);
        puff(off, 0.44 + hash2(a * 3.1, seed) * 0.12, i);
    }
    let n_high = 5;
    for i in 0..n_high {
        let a = i as f32 / n_high as f32 * TAU + 0.6 + hash2(x, seed) * 0.6;
        let rad = 0.46 * scale;
        let off = Vec3::new(a.cos() * rad, 0.52 * scale + hash2(a, x) * 0.12 * scale, a.sin() * rad * 0.9);
        puff(off, 0.42 + hash2(seed, a * 1.7) * 0.1, n_low + i);
    }
    puff(Vec3::new(0.05, 0.86, 0.0) * scale, 0.42, n_low + n_high);
    // Fruit on some trees in summer and autumn: red apples or golden pears on the outer puffs.
    let fruiting = !blossom && hash2(seed * 0.37, x) > 0.62 && matches!(season, Season::Verao | Season::Outono);
    if fruiting {
        let col = if hash2(z, seed) > 0.5 { c(0.86, 0.16, 0.14) } else { c(0.96, 0.74, 0.22) };
        for i in 0..9 {
            let a = i as f32 * 2.39 + seed;
            let y = -0.1 + (i % 3) as f32 * 0.32;
            let p = center + Vec3::new(a.cos() * 0.98 * scale, y * scale, a.sin() * 0.9 * scale + 0.08);
            fruit.push_foliage_lobe(p, Vec3::splat(0.075), 3, 6, shade(col, 0.7), col, shade(col, 1.25), a);
        }
    }
}

/// Winter crown of a deciduous tree: a leader and five limbs fanning up and out, each forking
/// into twigs, with snow lying on the limbs and in the forks. Fewer triangles than a leafy crown.
fn bare_crown(trunk: &mut MeshBuilder, base: Vec3, trunk_h: f32, scale: f32, seed: f32, bark_dark: [f32; 4], bark_warm: [f32; 4]) {
    let snow = c(0.94, 0.96, 1.0);
    let snow_shade = c(0.74, 0.80, 0.90);
    let twig = shade(bark_dark, 1.25);
    let top = base + Vec3::Y * trunk_h;
    trunk.push_beam(top - Vec3::Y * 0.12, top + Vec3::new(0.04, 0.78, -0.02) * scale, 0.09 * scale, bark_warm);
    trunk.push_foliage_lobe(top + Vec3::new(0.04, 0.80, -0.02) * scale, Vec3::new(0.10, 0.05, 0.10) * scale, 3, 6, snow_shade, snow, snow, seed);
    let n = 5;
    for i in 0..n {
        let a = i as f32 / n as f32 * TAU + hash2(seed, base.x) * 1.3;
        let k = 0.62 + 0.12 * (i % 3) as f32;
        let start = base + Vec3::Y * (trunk_h * k);
        let reach = (0.70 + hash2(a, seed) * 0.30) * scale;
        let rise = (0.62 + hash2(seed, a) * 0.36) * scale;
        let end = start + Vec3::new(a.cos() * reach, rise, a.sin() * reach * 0.9);
        trunk.push_beam(start, end, 0.08 * scale, bark_warm);
        // Snow along the upper side of the limb.
        let lift = Vec3::Y * 0.045 * scale;
        trunk.push_beam(start + lift + (end - start) * 0.25, end + lift, 0.05 * scale, snow);
        // Twigs fanning out of the limb's end.
        for j in 0..3 {
            let b = a + (j as f32 - 1.0) * 0.62 + (hash2(a, j as f32) - 0.5) * 0.3;
            let tip = end + Vec3::new(b.cos() * 0.34, 0.26 + 0.10 * j as f32, b.sin() * 0.30) * scale;
            trunk.push_beam(end, tip, 0.032 * scale, twig);
        }
        // A tuft of snow caught in the fork.
        trunk.push_foliage_lobe(end + Vec3::Y * 0.03 * scale, Vec3::new(0.11, 0.055, 0.11) * scale, 3, 6, snow_shade, snow, snow, seed + i as f32);
    }
}

/// Mountain pine: stacked cones of foliage.
pub fn push_pine(kit: &mut Kit, x: f32, z: f32, base_y: f32, season: Season) {
    grow_pine(&mut kit.solid, &mut kit.canopy, x, z, base_y, season);
}

/// Pine into separate trunk and crown builders (the farm keeps its trees in their own meshes).
/// Evergreen: the needles stay dark green in every season, only the snow load changes.
pub fn grow_pine(trunk: &mut MeshBuilder, crown: &mut MeshBuilder, x: f32, z: f32, base_y: f32, season: Season) {
    let s = 0.9 + hash2(x, z) * 0.35;
    trunk.push_tapered_cylinder(Vec3::new(x, base_y - 0.05, z), 1.0 * s, 0.17 * s, 0.10 * s, 6, c(0.30, 0.19, 0.12), c(0.42, 0.28, 0.18));
    let (lo, hi) = match season {
        // Evergreen: dark needles under a snow load.
        Season::Inverno => (c(0.05, 0.20, 0.12), c(0.92, 0.95, 1.0)),
        Season::Outono => (c(0.07, 0.22, 0.14), c(0.30, 0.50, 0.24)),
        _ => (c(0.05, 0.24, 0.14), c(0.22, 0.52, 0.26)),
    };
    for i in 0..4 {
        let y = base_y + 0.7 * s + i as f32 * 0.62 * s;
        let r = (1.05 - i as f32 * 0.22) * s;
        crown.push_tapered_cylinder(Vec3::new(x, y, z), 0.95 * s, r, 0.04, 9, lo, shade(hi, 0.9 + i as f32 * 0.05));
    }
}

/// Round berry bush (tile 19).
pub fn push_bush(kit: &mut Kit, x: f32, z: f32, season: Season) {
    let (cb, cm, ct) = match season {
        Season::Outono => (c(0.32, 0.18, 0.06), c(0.70, 0.42, 0.12), c(0.95, 0.66, 0.22)),
        // Evergreen box shrubs: still green under the snow.
        Season::Inverno => (c(0.05, 0.20, 0.11), c(0.14, 0.34, 0.18), c(0.90, 0.94, 1.0)),
        _ => (c(0.07, 0.28, 0.13), c(0.16, 0.50, 0.18), c(0.40, 0.74, 0.26)),
    };
    for (i, (ox, oz, r)) in [(0.0, 0.0, 0.46), (-0.26, 0.12, 0.32), (0.27, 0.10, 0.30)].into_iter().enumerate() {
        kit.canopy.push_foliage_lobe(Vec3::new(x + ox, 0.34, z + oz), Vec3::new(r, r * 0.82, r), 5, 8, cb, cm, ct, x * 2.0 + i as f32);
    }
    if season != Season::Inverno {
        for i in 0..7 {
            let a = i as f32 * 2.4 + x;
            let p = Vec3::new(x + a.cos() * 0.38, 0.30 + (i % 3) as f32 * 0.15, z + 0.22 + a.sin() * 0.16);
            let berry = if season == Season::Verao { c(0.30, 0.22, 0.78) } else { c(0.86, 0.14, 0.22) };
            kit.gloss.push_box(p - Vec3::splat(0.045), p + Vec3::splat(0.045), berry);
        }
    }
}

/// Grass tufts and wildflowers on one tile (skips anything that is not open grass). Berry-bush
/// tiles (19) are solid props: they only keep a sparse fringe of short blades around the bush so
/// no grass or flowers poke through its foliage.
#[allow(clippy::too_many_arguments)]
pub fn push_meadow_tile(m: &mut MeshBuilder, game: &Game, map: MapId, field: &HeightField, tx: i32, ty: i32, tufts: u32, season: Season) {
    let (w, h) = game.map_dims(map);
    let in_bounds = tx >= 0 && ty >= 0 && tx < w as i32 && ty < h as i32;
    let bush_tile = in_bounds && game.get_tile(map, tx, ty) == tiles::BERRY_BUSH;
    if in_bounds {
        let t = game.get_tile(map, tx, ty);
        if t != tiles::GRASS && t != tiles::BERRY_BUSH {
            return;
        }
        if map == MapId::Farm {
            let plot = game.farm_plots[ty as usize * w + tx as usize];
            if plot.tilled || plot.has_crop {
                return;
            }
        }
    }
    let count = tufts;
    let (bot_c, top_base) = match season {
        Season::Verao => (c(0.10, 0.32, 0.10), [0.40, 0.68, 0.18]),
        Season::Outono => (c(0.30, 0.24, 0.08), [0.82, 0.60, 0.20]),
        Season::Inverno => (c(0.30, 0.36, 0.36), [0.86, 0.90, 0.94]),
        Season::Primavera => (c(0.11, 0.36, 0.12), [0.36, 0.72, 0.20]),
    };
    for k in 0..count {
        let s1 = hash2(tx as f32 * 13.7 + k as f32 * 7.1, ty as f32 * 9.3);
        let s2 = hash2(ty as f32 * 17.3 + k as f32 * 5.9, tx as f32 * 11.1);
        if s1 > 0.62 {
            continue;
        }
        let gx = tx as f32 + 0.12 + s1 * 0.76;
        let gz = ty as f32 + 0.12 + s2 * 0.76;
        if bush_tile && Vec2::new(gx - tx as f32 - 0.5, gz - ty as f32 - 0.5).length() < 0.36 {
            continue;
        }
        let gy = field.height(gx, gz);
        if gy < -0.05 {
            continue;
        }
        let hgt = if season == Season::Inverno || bush_tile { 0.14 + s2 * 0.10 } else { 0.24 + s2 * 0.22 };
        let top_c = c(top_base[0] + s1 * 0.14, top_base[1], top_base[2]);
        for blade in 0..3 {
            let ang = s1 * TAU + blade as f32 * (TAU / 3.0);
            let (dx, dz) = (ang.cos() * 0.055, ang.sin() * 0.055);
            let lean = Vec3::new((ang + 0.7).cos() * 0.09, 0.0, (ang + 0.7).sin() * 0.09);
            let p0 = Vec3::new(gx - dx, gy, gz - dz);
            let p1 = Vec3::new(gx + dx, gy, gz + dz);
            let tip = Vec3::new(gx, gy + hgt, gz) + lean;
            let idx = m.positions.len() as u32;
            let n = [0.0, 0.92, 0.38];
            m.positions.extend_from_slice(&[p0.to_array(), p1.to_array(), tip.to_array()]);
            m.normals.extend_from_slice(&[n, n, n]);
            m.uvs.extend_from_slice(&[[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]]);
            m.colors.extend_from_slice(&[bot_c, bot_c, top_c]);
            m.indices.extend_from_slice(&[idx, idx + 1, idx + 2]);
        }
        let blooms = season != Season::Inverno && !bush_tile && (s1 * 100.0) as u32 % 5 == 0;
        if blooms {
            let petal = match (tx.unsigned_abs() + ty.unsigned_abs() + k) % 4 {
                0 => c(1.00, 0.96, 0.88),
                1 => c(1.00, 0.82, 0.24),
                2 => c(0.98, 0.58, 0.72),
                _ => c(0.68, 0.72, 0.98),
            };
            let fc = Vec3::new(gx, gy + hgt + 0.03, gz);
            let r = 0.065;
            m.push_quad_with_normal(
                fc + Vec3::new(-r, 0.01, -r),
                fc + Vec3::new(r, 0.01, -r),
                fc + Vec3::new(r, 0.02, r),
                fc + Vec3::new(-r, 0.02, r),
                Vec3::Y,
                petal,
            );
        }
    }
}

/// Mossy boulder: a main rock, a smaller one leaning on it and a mossy cap (snow in winter).
pub fn push_boulder(kit: &mut Kit, x: f32, z: f32, size: f32, season: Season) {
    let top = if season == Season::Inverno { c(0.90, 0.93, 0.98) } else { c(0.38, 0.58, 0.30) };
    let (lo, mid) = (c(0.36, 0.37, 0.40), c(0.56, 0.57, 0.56));
    let seed = x * 2.3 + z;
    kit.solid.push_foliage_lobe(Vec3::new(x, 0.2 * size, z), Vec3::new(0.48, 0.34, 0.40) * size, 5, 8, lo, mid, top, seed);
    let ox = (hash2(x, z) - 0.5) * 0.5;
    kit.solid.push_foliage_lobe(Vec3::new(x + 0.42 * size + ox * 0.2, 0.1 * size, z + 0.18 * size), Vec3::new(0.24, 0.18, 0.22) * size, 4, 7, lo, mid, shade(mid, 1.1), seed + 3.0);
    kit.solid.push_foliage_lobe(Vec3::new(x - 0.38 * size, 0.06 * size, z + 0.26 * size), Vec3::new(0.13, 0.09, 0.12) * size, 3, 6, lo, mid, mid, seed + 5.0);
}

// ---------------------------------------------------------------------------------------------
// Street furniture
// ---------------------------------------------------------------------------------------------

/// Iron street lamp; returns the bulb position for a night light.
pub fn push_streetlamp(kit: &mut Kit, x: f32, z: f32) -> Vec3 {
    kit.solid.push_tapered_cylinder(Vec3::new(x, 0.0, z), 0.32, 0.18, 0.13, 8, c(0.55, 0.55, 0.58), c(0.72, 0.72, 0.74));
    kit.gloss.push_tapered_cylinder(Vec3::new(x, 0.30, z), 1.85, 0.06, 0.045, 8, c(0.16, 0.18, 0.21), c(0.22, 0.24, 0.27));
    kit.gloss.push_beam(Vec3::new(x, 2.08, z), Vec3::new(x, 2.08, z + 0.34), 0.05, c(0.18, 0.20, 0.23));
    kit.lantern.push_box(Vec3::new(x - 0.11, 1.76, z + 0.23), Vec3::new(x + 0.11, 2.02, z + 0.45), WHITE);
    kit.gloss.push_tapered_cylinder(Vec3::new(x, 2.02, z + 0.34), 0.14, 0.16, 0.02, 6, c(0.18, 0.20, 0.23), c(0.22, 0.24, 0.27));
    Vec3::new(x, 1.85, z + 0.35)
}

/// Wooden slatted bench facing south.
pub fn push_bench(kit: &mut Kit, x: f32, z: f32) {
    let wood = c(0.62, 0.42, 0.25);
    let iron = c(0.20, 0.21, 0.24);
    for sx in [-0.40, 0.40] {
        kit.gloss.push_box(Vec3::new(x + sx - 0.04, 0.0, z - 0.18), Vec3::new(x + sx + 0.04, 0.42, z + 0.18), iron);
        kit.gloss.push_box(Vec3::new(x + sx - 0.04, 0.42, z - 0.22), Vec3::new(x + sx + 0.04, 0.82, z - 0.16), iron);
    }
    for i in 0..3 {
        let zz = z - 0.16 + i as f32 * 0.12;
        kit.solid.push_box(Vec3::new(x - 0.50, 0.40, zz), Vec3::new(x + 0.50, 0.45, zz + 0.10), shade(wood, 0.95 + i as f32 * 0.04));
    }
    for i in 0..2 {
        let y = 0.56 + i as f32 * 0.13;
        kit.solid.push_box(Vec3::new(x - 0.50, y, z - 0.23), Vec3::new(x + 0.50, y + 0.09, z - 0.19), wood);
    }
}

/// Ground-level flower patch (tile 9 outdoors). The core lets the player walk through it,
/// so it has no raised border: just low leaves and blooms.
pub fn push_flowerbed(kit: &mut Kit, x: f32, z: f32, season: Season, seed: u32) {
    if season == Season::Inverno {
        for i in 0..5 {
            let a = i as f32 * 1.26 + seed as f32;
            kit.canopy.push_foliage_lobe(Vec3::new(x + a.cos() * 0.28, 0.06, z + a.sin() * 0.28), Vec3::new(0.14, 0.08, 0.14), 3, 6, c(0.22, 0.30, 0.28), c(0.60, 0.68, 0.66), c(0.94, 0.96, 1.0), x + a);
        }
        return;
    }
    let palette = match season {
        Season::Outono => [c(0.96, 0.56, 0.20), c(0.86, 0.30, 0.22), c(1.0, 0.80, 0.30), c(0.70, 0.36, 0.50), c(0.98, 0.92, 0.70)],
        _ => [c(0.98, 0.52, 0.68), c(1.0, 0.86, 0.34), c(0.80, 0.64, 0.98), c(1.0, 0.97, 0.90), c(0.96, 0.40, 0.32)],
    };
    for i in 0..10 {
        let s1 = hash2(x * 3.1 + i as f32, z * 1.3);
        let s2 = hash2(z * 2.7 + i as f32 * 1.7, x * 0.9);
        let fx = x - 0.40 + s1 * 0.80;
        let fz = z - 0.40 + s2 * 0.80;
        let top = palette[(seed as usize + i) % palette.len()];
        let hgt = 0.14 + s2 * 0.12;
        kit.canopy.push_foliage_lobe(Vec3::new(fx, hgt, fz), Vec3::new(0.11, 0.09, 0.11), 4, 6, c(0.14, 0.42, 0.16), c(0.26, 0.62, 0.22), top, fx * 3.1 + fz);
        kit.meadow.push_beam(Vec3::new(fx, 0.0, fz), Vec3::new(fx, hgt, fz), 0.02, c(0.20, 0.50, 0.18));
    }
}

/// Stone planter with a clipped shrub (tile 30).
pub fn push_planter(kit: &mut Kit, x: f32, z: f32, season: Season) {
    let stone = c(0.78, 0.74, 0.68);
    kit.solid.push_box(Vec3::new(x - 0.44, 0.0, z - 0.44), Vec3::new(x + 0.44, 0.52, z + 0.44), stone);
    kit.solid.push_box(Vec3::new(x - 0.48, 0.48, z - 0.48), Vec3::new(x + 0.48, 0.58, z + 0.48), shade(stone, 1.08));
    // Clipped evergreen: green all year, snow-capped in winter.
    let (cb, cm, ct) = match season {
        Season::Inverno => (c(0.05, 0.22, 0.12), c(0.14, 0.36, 0.18), c(0.90, 0.94, 1.0)),
        Season::Outono => (c(0.07, 0.26, 0.14), c(0.16, 0.46, 0.20), c(0.40, 0.66, 0.26)),
        _ => (c(0.08, 0.30, 0.16), c(0.16, 0.52, 0.20), c(0.40, 0.76, 0.26)),
    };
    kit.canopy.push_foliage_lobe(Vec3::new(x, 0.92, z), Vec3::new(0.40, 0.40, 0.40), 5, 8, cb, cm, ct, x + z);
}

/// Decorative stone inlay on the plaza (tile 29), flush with the ground.
pub fn push_inlay(kit: &mut Kit, x: f32, z: f32) {
    let ring = c(0.86, 0.80, 0.70);
    let rose = c(0.80, 0.44, 0.46);
    for i in 0..8 {
        let a0 = i as f32 / 8.0 * TAU;
        let a1 = (i as f32 + 1.0) / 8.0 * TAU;
        let p = |a: f32, r: f32| Vec3::new(x + a.cos() * r, 0.012, z + a.sin() * r);
        kit.solid.push_quad_with_normal(p(a0, 0.18), p(a1, 0.18), p(a1, 0.44), p(a0, 0.44), Vec3::Y, if i % 2 == 0 { ring } else { shade(ring, 0.9) });
        kit.solid.push_quad_with_normal(p(a0, 0.0), p(a1, 0.0), p(a1, 0.18), p(a0, 0.18), Vec3::Y, rose);
    }
}

/// Wooden trail signpost (tiles 27 / 53).
pub fn push_signpost(kit: &mut Kit, x: f32, z: f32, arrow_east: bool) {
    let post = c(0.40, 0.26, 0.16);
    let board = c(0.70, 0.50, 0.30);
    kit.solid.push_box(Vec3::new(x - 0.06, 0.0, z - 0.06), Vec3::new(x + 0.06, 1.30, z + 0.06), post);
    let (x0, x1) = if arrow_east { (x - 0.30, x + 0.48) } else { (x - 0.48, x + 0.30) };
    kit.solid.push_box(Vec3::new(x0, 0.86, z - 0.08), Vec3::new(x1, 1.16, z + 0.08), board);
    kit.solid.push_box(Vec3::new(x0 + 0.05, 0.96, z + 0.08), Vec3::new(x1 - 0.12, 1.02, z + 0.10), c(0.95, 0.90, 0.78));
}

/// Stack of split logs.
pub fn push_log_pile(kit: &mut Kit, x: f32, z: f32) {
    for row in 0..3 {
        for col in 0..(4 - row) {
            let lx = x - 0.36 + col as f32 * 0.24 + row as f32 * 0.12;
            let y = 0.12 + row as f32 * 0.20;
            kit.solid.push_beam(Vec3::new(lx, y, z - 0.34), Vec3::new(lx, y, z + 0.34), 0.20, c(0.52, 0.34, 0.20));
            kit.solid.push_box(Vec3::new(lx - 0.08, y - 0.08, z + 0.34), Vec3::new(lx + 0.08, y + 0.08, z + 0.36), c(0.86, 0.68, 0.46));
        }
    }
}

pub fn push_barrel(kit: &mut Kit, x: f32, z: f32) {
    kit.solid.push_tapered_cylinder(Vec3::new(x, 0.0, z), 0.82, 0.30, 0.27, 12, c(0.52, 0.33, 0.19), c(0.66, 0.44, 0.26));
    for y in [0.14, 0.62] {
        kit.gloss.push_tapered_cylinder(Vec3::new(x, y, z), 0.06, 0.31, 0.31, 12, c(0.22, 0.22, 0.24), c(0.30, 0.30, 0.32));
    }
}

pub fn push_crate(kit: &mut Kit, x: f32, z: f32, h: f32) {
    let wood = c(0.74, 0.56, 0.34);
    kit.solid.push_box(Vec3::new(x - 0.34, 0.0, z - 0.34), Vec3::new(x + 0.34, h, z + 0.34), wood);
    for (a, b) in [(Vec3::new(x - 0.34, 0.04, z + 0.35), Vec3::new(x + 0.34, h - 0.04, z + 0.35)), (Vec3::new(x + 0.34, 0.04, z + 0.35), Vec3::new(x - 0.34, h - 0.04, z + 0.35))] {
        kit.solid.push_beam(a, b, 0.05, shade(wood, 0.75));
    }
}

pub fn push_hay_bale(kit: &mut Kit, x: f32, z: f32) {
    let straw = c(0.92, 0.76, 0.36);
    kit.solid.push_box(Vec3::new(x - 0.42, 0.0, z - 0.30), Vec3::new(x + 0.42, 0.52, z + 0.30), straw);
    for sx in [-0.2, 0.2] {
        kit.solid.push_box(Vec3::new(x + sx - 0.025, 0.0, z - 0.31), Vec3::new(x + sx + 0.025, 0.53, z + 0.31), c(0.66, 0.48, 0.22));
    }
}

/// Split-rail fence post connected to neighbouring fence tiles.
pub fn push_fence(kit: &mut Kit, x: f32, z: f32, east: bool, south: bool) {
    let oak = c(0.58, 0.39, 0.23);
    kit.solid.push_box(Vec3::new(x - 0.09, 0.0, z - 0.09), Vec3::new(x + 0.09, 0.88, z + 0.09), oak);
    kit.solid.push_box(Vec3::new(x - 0.11, 0.86, z - 0.11), Vec3::new(x + 0.11, 0.93, z + 0.11), c(0.35, 0.22, 0.14));
    for ry in [0.32f32, 0.66] {
        if east {
            kit.solid.push_box(Vec3::new(x, ry - 0.045, z - 0.035), Vec3::new(x + 1.0, ry + 0.045, z + 0.035), shade(oak, 1.05));
        }
        if south {
            kit.solid.push_box(Vec3::new(x - 0.035, ry - 0.045, z), Vec3::new(x + 0.035, ry + 0.045, z + 1.0), shade(oak, 1.05));
        }
    }
}

/// 2x2 stone fountain with a basin of water; returns the jet origin.
pub fn push_fountain(kit: &mut Kit, x0: f32, z0: f32) -> Vec3 {
    let center = Vec3::new(x0 + 1.0, 0.0, z0 + 1.0);
    let stone = c(0.84, 0.80, 0.74);
    let sides = 16;
    for i in 0..sides {
        let a0 = i as f32 / sides as f32 * TAU;
        let a1 = (i + 1) as f32 / sides as f32 * TAU;
        let ring = |a: f32, r: f32, y: f32| center + Vec3::new(a.cos() * r, y, a.sin() * r);
        // Outer rim wall and top lip.
        kit.solid.push_quad(ring(a1, 1.0, 0.0), ring(a0, 1.0, 0.0), ring(a0, 1.0, 0.50), ring(a1, 1.0, 0.50), shade(stone, 0.9));
        kit.solid.push_quad(ring(a1, 1.0, 0.50), ring(a0, 1.0, 0.50), ring(a0, 0.82, 0.52), ring(a1, 0.82, 0.52), stone);
        kit.solid.push_quad(ring(a0, 0.82, 0.52), ring(a1, 0.82, 0.52), ring(a1, 0.82, 0.18), ring(a0, 0.82, 0.18), shade(stone, 0.8));
        // Water surface inside the basin.
        kit.gloss.push_quad(center + Vec3::new(0.0, 0.40, 0.0), ring(a1, 0.82, 0.40), ring(a0, 0.82, 0.40), center + Vec3::new(0.0, 0.40, 0.0), c(0.30, 0.66, 0.80));
    }
    kit.solid.push_tapered_cylinder(center, 1.25, 0.20, 0.14, 10, shade(stone, 0.9), stone);
    kit.solid.push_tapered_cylinder(center + Vec3::Y * 1.15, 0.16, 0.48, 0.42, 12, shade(stone, 0.95), stone);
    kit.gloss.push_tapered_cylinder(center + Vec3::Y * 1.22, 0.06, 0.40, 0.40, 12, c(0.36, 0.72, 0.86), c(0.46, 0.80, 0.92));
    kit.solid.push_tapered_cylinder(center + Vec3::Y * 1.3, 0.28, 0.08, 0.05, 8, stone, WHITE);
    center
}

// ---------------------------------------------------------------------------------------------
// Interior furniture
// ---------------------------------------------------------------------------------------------

pub fn push_table(kit: &mut Kit, x: f32, z: f32, cloth: Option<[f32; 4]>) {
    let wood = c(0.60, 0.40, 0.24);
    kit.gloss.push_box(Vec3::new(x - 0.44, 0.66, z - 0.40), Vec3::new(x + 0.44, 0.74, z + 0.40), wood);
    for (dx, dz) in [(-0.36, -0.32), (0.36, -0.32), (-0.36, 0.32), (0.36, 0.32)] {
        kit.solid.push_box(Vec3::new(x + dx - 0.04, 0.0, z + dz - 0.04), Vec3::new(x + dx + 0.04, 0.66, z + dz + 0.04), shade(wood, 0.8));
    }
    if let Some(cloth) = cloth {
        kit.solid.push_box(Vec3::new(x - 0.30, 0.74, z - 0.30), Vec3::new(x + 0.30, 0.75, z + 0.30), cloth);
        kit.gloss.push_tapered_cylinder(Vec3::new(x + 0.12, 0.75, z - 0.05), 0.16, 0.06, 0.07, 8, c(0.94, 0.92, 0.88), WHITE);
    }
}

pub fn push_chair(kit: &mut Kit, x: f32, z: f32, facing_north: bool) {
    let wood = c(0.56, 0.36, 0.22);
    kit.solid.push_box(Vec3::new(x - 0.18, 0.38, z - 0.18), Vec3::new(x + 0.18, 0.43, z + 0.18), wood);
    for (dx, dz) in [(-0.15, -0.15), (0.15, -0.15), (-0.15, 0.15), (0.15, 0.15)] {
        kit.solid.push_box(Vec3::new(x + dx - 0.025, 0.0, z + dz - 0.025), Vec3::new(x + dx + 0.025, 0.38, z + dz + 0.025), shade(wood, 0.8));
    }
    let bz = if facing_north { z + 0.16 } else { z - 0.18 };
    kit.solid.push_box(Vec3::new(x - 0.18, 0.43, bz), Vec3::new(x + 0.18, 0.86, bz + 0.03), wood);
}

/// Tall bookshelf against a wall.
pub fn push_bookshelf(kit: &mut Kit, x: f32, z: f32, seed: u32) {
    let wood = c(0.46, 0.29, 0.17);
    kit.solid.push_box(Vec3::new(x - 0.46, 0.0, z - 0.30), Vec3::new(x + 0.46, 1.9, z + 0.10), wood);
    let spines = [c(0.72, 0.24, 0.22), c(0.24, 0.42, 0.66), c(0.30, 0.56, 0.32), c(0.90, 0.74, 0.36), c(0.56, 0.36, 0.62)];
    for shelf in 0..4 {
        let y = 0.12 + shelf as f32 * 0.45;
        kit.solid.push_box(Vec3::new(x - 0.42, y - 0.03, z - 0.24), Vec3::new(x + 0.42, y, z + 0.14), shade(wood, 1.2));
        let mut bx = x - 0.40;
        let mut i = 0;
        while bx < x + 0.36 {
            let wdt = 0.06 + hash2(bx * 9.0 + seed as f32, y) * 0.05;
            let hgt = 0.26 + hash2(y + seed as f32, bx * 7.0) * 0.12;
            kit.solid.push_box(Vec3::new(bx, y, z - 0.2), Vec3::new(bx + wdt, y + hgt, z + 0.12), spines[(i + shelf + seed as usize) % spines.len()]);
            bx += wdt + 0.01;
            i += 1;
        }
    }
}

pub fn push_potted_plant(kit: &mut Kit, x: f32, z: f32, flowering: bool) {
    kit.solid.push_tapered_cylinder(Vec3::new(x, 0.0, z), 0.34, 0.16, 0.22, 10, c(0.66, 0.34, 0.22), c(0.80, 0.46, 0.30));
    let top = if flowering { c(0.98, 0.52, 0.68) } else { c(0.42, 0.74, 0.30) };
    kit.canopy.push_foliage_lobe(Vec3::new(x, 0.62, z), Vec3::new(0.30, 0.34, 0.30), 5, 8, c(0.10, 0.34, 0.16), c(0.20, 0.56, 0.22), top, x * 4.0 + z);
}

/// Woven rug laid flat on the floor (covers `w x d` tiles from `(x0, z0)`).
pub fn push_rug(kit: &mut Kit, x0: f32, z0: f32, w: f32, d: f32, base: [f32; 4], trim: [f32; 4]) {
    let y = 0.012;
    kit.solid.push_quad_with_normal(Vec3::new(x0 + 0.06, y, z0 + d - 0.06), Vec3::new(x0 + w - 0.06, y, z0 + d - 0.06), Vec3::new(x0 + w - 0.06, y, z0 + 0.06), Vec3::new(x0 + 0.06, y, z0 + 0.06), Vec3::Y, trim);
    kit.solid.push_quad_with_normal(Vec3::new(x0 + 0.18, y + 0.002, z0 + d - 0.18), Vec3::new(x0 + w - 0.18, y + 0.002, z0 + d - 0.18), Vec3::new(x0 + w - 0.18, y + 0.002, z0 + 0.18), Vec3::new(x0 + 0.18, y + 0.002, z0 + 0.18), Vec3::Y, base);
    // Diamond motif.
    let cx = x0 + w * 0.5;
    let cz = z0 + d * 0.5;
    let r = (w.min(d) * 0.28).max(0.18);
    kit.solid.push_quad_with_normal(Vec3::new(cx, y + 0.004, cz + r), Vec3::new(cx + r, y + 0.004, cz), Vec3::new(cx, y + 0.004, cz - r), Vec3::new(cx - r, y + 0.004, cz), Vec3::Y, trim);
}

/// Shop counter segment (tile 8): varnished top over panelled front.
pub fn push_counter(kit: &mut Kit, x: f32, z: f32, top: [f32; 4], front: [f32; 4]) {
    kit.solid.push_box(Vec3::new(x, 0.0, z + 0.12), Vec3::new(x + 1.0, 0.92, z + 0.82), front);
    kit.gloss.push_box(Vec3::new(x - 0.02, 0.92, z + 0.06), Vec3::new(x + 1.02, 1.0, z + 0.88), top);
    kit.solid.push_box(Vec3::new(x + 0.12, 0.16, z + 0.83), Vec3::new(x + 0.88, 0.76, z + 0.85), shade(front, 1.12));
}

/// Single bed spanning two tiles north-south starting at `(x, z)`.
pub fn push_bed(kit: &mut Kit, x: f32, z: f32) {
    let wood = c(0.50, 0.32, 0.20);
    kit.solid.push_box(Vec3::new(x + 0.08, 0.0, z + 0.05), Vec3::new(x + 0.92, 0.42, z + 1.95), wood);
    kit.solid.push_box(Vec3::new(x + 0.06, 0.0, z + 0.02), Vec3::new(x + 0.94, 1.05, z + 0.16), shade(wood, 1.1));
    kit.solid.push_box(Vec3::new(x + 0.12, 0.42, z + 0.16), Vec3::new(x + 0.88, 0.56, z + 1.90), c(0.97, 0.96, 0.93));
    kit.solid.push_box(Vec3::new(x + 0.20, 0.56, z + 0.22), Vec3::new(x + 0.80, 0.70, z + 0.58), WHITE);
    kit.solid.push_box(Vec3::new(x + 0.10, 0.50, z + 0.70), Vec3::new(x + 0.90, 0.64, z + 1.92), c(0.42, 0.62, 0.80));
    for i in 0..4 {
        let zz = z + 0.78 + i as f32 * 0.28;
        kit.solid.push_box(Vec3::new(x + 0.10, 0.641, zz), Vec3::new(x + 0.90, 0.645, zz + 0.12), c(0.96, 0.86, 0.56));
    }
}

/// Wood-burning kitchen stove spanning two tiles east-west; returns the ember position.
pub fn push_stove(kit: &mut Kit, x: f32, z: f32) -> Vec3 {
    let iron = c(0.20, 0.20, 0.22);
    kit.gloss.push_box(Vec3::new(x + 0.06, 0.0, z + 0.10), Vec3::new(x + 1.94, 0.90, z + 0.86), iron);
    kit.gloss.push_box(Vec3::new(x + 0.02, 0.90, z + 0.06), Vec3::new(x + 1.98, 0.98, z + 0.90), c(0.32, 0.32, 0.34));
    kit.ember.push_box(Vec3::new(x + 0.30, 0.18, z + 0.87), Vec3::new(x + 0.90, 0.52, z + 0.88), c(1.0, 0.50, 0.16));
    kit.gloss.push_box(Vec3::new(x + 1.10, 0.20, z + 0.87), Vec3::new(x + 1.70, 0.70, z + 0.89), c(0.36, 0.36, 0.38));
    kit.gloss.push_tapered_cylinder(Vec3::new(x + 1.5, 0.98, z + 0.45), 0.24, 0.20, 0.18, 10, c(0.70, 0.40, 0.24), c(0.82, 0.52, 0.30));
    kit.gloss.push_tapered_cylinder(Vec3::new(x + 0.5, 0.98, z + 0.40), 0.10, 0.24, 0.24, 10, c(0.24, 0.24, 0.26), c(0.30, 0.30, 0.32));
    kit.gloss.push_tapered_cylinder(Vec3::new(x + 1.8, 0.98, z + 0.24), 1.4, 0.10, 0.10, 8, iron, iron);
    Vec3::new(x + 0.6, 0.4, z + 1.1)
}

/// Feed trough (tile 12) with hay.
pub fn push_trough(kit: &mut Kit, x: f32, z: f32) {
    let wood = c(0.56, 0.38, 0.22);
    kit.solid.push_box(Vec3::new(x + 0.06, 0.0, z + 0.20), Vec3::new(x + 0.94, 0.44, z + 0.80), wood);
    kit.solid.push_box(Vec3::new(x + 0.12, 0.34, z + 0.26), Vec3::new(x + 0.88, 0.48, z + 0.74), c(0.95, 0.80, 0.36));
}

/// Coop nesting box (tile 18) with straw.
pub fn push_nest_box(kit: &mut Kit, x: f32, z: f32) {
    let wood = c(0.62, 0.42, 0.26);
    kit.solid.push_box(Vec3::new(x + 0.05, 0.0, z + 0.05), Vec3::new(x + 0.95, 0.30, z + 0.90), wood);
    kit.solid.push_box(Vec3::new(x + 0.05, 0.30, z + 0.05), Vec3::new(x + 0.95, 0.90, z + 0.16), shade(wood, 0.9));
    kit.solid.push_box(Vec3::new(x + 0.05, 0.30, z + 0.10), Vec3::new(x + 0.12, 0.70, z + 0.90), shade(wood, 0.9));
    kit.solid.push_box(Vec3::new(x + 0.88, 0.30, z + 0.10), Vec3::new(x + 0.95, 0.70, z + 0.90), shade(wood, 0.9));
    kit.solid.push_foliage_lobe(Vec3::new(x + 0.5, 0.32, z + 0.52), Vec3::new(0.34, 0.10, 0.30), 4, 8, c(0.80, 0.62, 0.26), c(0.92, 0.76, 0.36), c(0.98, 0.86, 0.46), x * 3.0);
}

/// Floor lamp with a warm shade; returns light position.
pub fn push_floor_lamp(kit: &mut Kit, x: f32, z: f32) -> Vec3 {
    kit.gloss.push_tapered_cylinder(Vec3::new(x, 0.0, z), 0.05, 0.18, 0.18, 10, c(0.30, 0.24, 0.18), c(0.30, 0.24, 0.18));
    kit.gloss.push_tapered_cylinder(Vec3::new(x, 0.05, z), 1.2, 0.03, 0.03, 6, c(0.30, 0.24, 0.18), c(0.36, 0.30, 0.22));
    kit.lantern.push_tapered_cylinder(Vec3::new(x, 1.15, z), 0.34, 0.26, 0.14, 12, c(1.0, 0.90, 0.70), c(1.0, 0.94, 0.80));
    Vec3::new(x, 1.25, z)
}

/// Hanging string of warm bulbs between two points.
pub fn push_bulb_string(kit: &mut Kit, a: Vec3, b: Vec3, bulbs: usize) {
    let mut prev = a;
    for i in 1..=bulbs {
        let t = i as f32 / (bulbs + 1) as f32;
        let p = a.lerp(b, t) - Vec3::Y * (PI * t).sin() * 0.25;
        kit.gloss.push_beam(prev, p, 0.015, c(0.15, 0.15, 0.15));
        kit.lantern.push_box(p - Vec3::splat(0.04) - Vec3::Y * 0.06, p + Vec3::splat(0.04) - Vec3::Y * 0.06, WHITE);
        prev = p;
    }
    kit.gloss.push_beam(prev, b, 0.015, c(0.15, 0.15, 0.15));
}

// ---------------------------------------------------------------------------------------------
// Buildings
// ---------------------------------------------------------------------------------------------

/// Parameters of a gabled building whose south face holds the entrance.
pub struct Shell {
    pub x0: f32,
    pub x1: f32,
    pub z0: f32,
    /// South (front) face.
    pub z1: f32,
    pub wall_h: f32,
    pub ridge_h: f32,
    pub wall: [f32; 4],
    pub trim: [f32; 4],
    pub roof: [f32; 4],
    pub plinth: [f32; 4],
    pub door_x: f32,
    pub door: [f32; 4],
    /// Window centres along the front face (x).
    pub windows: Vec<f32>,
    pub half_timber: bool,
}

/// Plinth, walls, gable ends, shingled roof, door, framed windows and corner posts.
pub fn push_shell(kit: &mut Kit, s: &Shell) {
    let Shell { x0, x1, z0, z1, wall_h, ridge_h, .. } = *s;
    kit.solid.push_box(Vec3::new(x0 - 0.08, -0.12, z0 - 0.08), Vec3::new(x1 + 0.08, 0.34, z1 + 0.04), s.plinth);
    kit.solid.push_box(Vec3::new(x0 + 0.02, 0.34, z0 + 0.02), Vec3::new(x1 - 0.02, wall_h, z1 - 0.04), s.wall);
    kit.solid.push_gable_wall_triangle(x0 + 0.02, z0 + 0.02, z1 - 0.04, wall_h, ridge_h - 0.1, false, s.wall);
    kit.solid.push_gable_wall_triangle(x1 - 0.02, z0 + 0.02, z1 - 0.04, wall_h, ridge_h - 0.1, true, s.wall);
    let courses = ((ridge_h - wall_h) * 3.0).round().max(3.0) as usize;
    kit.solid.push_shingled_gable_roof(x0 - 0.34, x1 + 0.34, z0 - 0.34, z1 + 0.34, wall_h - 0.14, ridge_h, courses, s.roof);
    kit.solid.push_beam(Vec3::new(x0 - 0.40, ridge_h + 0.02, (z0 + z1) * 0.5), Vec3::new(x1 + 0.40, ridge_h + 0.02, (z0 + z1) * 0.5), 0.13, shade(s.trim, 0.8));
    // Corner posts and sill / eave beams.
    for x in [x0, x1] {
        for z in [z0, z1] {
            kit.solid.push_box(Vec3::new(x - 0.07, 0.30, z - 0.07), Vec3::new(x + 0.07, wall_h, z + 0.07), s.trim);
        }
    }
    kit.solid.push_box(Vec3::new(x0, wall_h - 0.12, z1 - 0.06), Vec3::new(x1, wall_h, z1 + 0.02), s.trim);
    kit.solid.push_box(Vec3::new(x0, 0.34, z1 - 0.06), Vec3::new(x1, 0.46, z1 + 0.02), s.trim);
    if s.half_timber {
        let mut x = x0 + 1.0;
        while x < x1 - 0.5 {
            if (x - s.door_x).abs() > 0.9 && s.windows.iter().all(|w| (x - w).abs() > 0.65) {
                kit.solid.push_box(Vec3::new(x - 0.06, 0.40, z1 - 0.05), Vec3::new(x + 0.06, wall_h, z1 + 0.01), s.trim);
            }
            x += 1.0;
        }
        kit.solid.push_box(Vec3::new(x0, wall_h * 0.55, z1 - 0.05), Vec3::new(x1, wall_h * 0.55 + 0.1, z1 + 0.01), s.trim);
    }
    // Door: frame, planked leaf, brass knob and a flat stone step (walkable, so flush).
    let dx = s.door_x;
    kit.solid.push_box(Vec3::new(dx - 0.52, 0.30, z1 - 0.06), Vec3::new(dx + 0.52, 2.12, z1 + 0.03), s.trim);
    kit.gloss.push_box(Vec3::new(dx - 0.42, 0.34, z1 - 0.03), Vec3::new(dx + 0.42, 2.02, z1 + 0.05), s.door);
    for i in 0..3 {
        let px = dx - 0.28 + i as f32 * 0.28;
        kit.solid.push_box(Vec3::new(px - 0.01, 0.40, z1 + 0.05), Vec3::new(px + 0.01, 1.96, z1 + 0.06), shade(s.door, 0.7));
    }
    kit.gloss.push_box(Vec3::new(dx + 0.24, 1.10, z1 + 0.05), Vec3::new(dx + 0.32, 1.20, z1 + 0.10), c(0.95, 0.80, 0.36));
    kit.solid.push_box(Vec3::new(dx - 0.55, -0.02, z1 + 0.02), Vec3::new(dx + 0.55, 0.03, z1 + 0.40), shade(s.plinth, 1.1));
    for &wx in &s.windows {
        push_window(kit, wx, z1, 1.15, 0.86, 0.80, s.trim);
    }
}

/// Framed, mullioned window on a south-facing wall (`z` = wall face).
pub fn push_window(kit: &mut Kit, x: f32, z: f32, y0: f32, w: f32, h: f32, frame: [f32; 4]) {
    let hw = w * 0.5;
    kit.solid.push_box(Vec3::new(x - hw - 0.07, y0 - 0.07, z - 0.05), Vec3::new(x + hw + 0.07, y0 + h + 0.07, z + 0.03), frame);
    kit.window.push_quad(Vec3::new(x - hw, y0, z + 0.035), Vec3::new(x + hw, y0, z + 0.035), Vec3::new(x + hw, y0 + h, z + 0.035), Vec3::new(x - hw, y0 + h, z + 0.035), WHITE);
    kit.solid.push_box(Vec3::new(x - 0.025, y0, z + 0.03), Vec3::new(x + 0.025, y0 + h, z + 0.06), frame);
    kit.solid.push_box(Vec3::new(x - hw, y0 + h * 0.5 - 0.02, z + 0.03), Vec3::new(x + hw, y0 + h * 0.5 + 0.02, z + 0.06), frame);
    kit.solid.push_box(Vec3::new(x - hw - 0.12, y0 - 0.14, z - 0.02), Vec3::new(x + hw + 0.12, y0 - 0.06, z + 0.14), shade(frame, 1.15));
}

/// Window box with blooms under a front window.
pub fn push_window_box(kit: &mut Kit, x: f32, z: f32, y: f32, w: f32, season: Season) {
    kit.solid.push_box(Vec3::new(x - w * 0.5, y - 0.18, z), Vec3::new(x + w * 0.5, y, z + 0.24), c(0.56, 0.36, 0.22));
    if season == Season::Inverno {
        kit.solid.push_box(Vec3::new(x - w * 0.5, y, z), Vec3::new(x + w * 0.5, y + 0.05, z + 0.24), c(0.92, 0.95, 1.0));
        return;
    }
    let n = (w / 0.19).floor() as i32;
    for i in 0..n {
        let fx = x - w * 0.5 + 0.1 + i as f32 * 0.19;
        let top = if i % 2 == 0 { c(0.98, 0.52, 0.68) } else { c(1.0, 0.86, 0.34) };
        kit.canopy.push_foliage_lobe(Vec3::new(fx, y + 0.06, z + 0.12), Vec3::new(0.12, 0.10, 0.11), 4, 6, c(0.14, 0.42, 0.16), c(0.26, 0.62, 0.22), top, fx * 3.1 + z);
    }
}

/// Striped fabric awning over a shop front (slopes from the wall down to the south).
pub fn push_awning(kit: &mut Kit, x0: f32, x1: f32, z: f32, y: f32, depth: f32, a: [f32; 4], b: [f32; 4]) {
    let stripes = ((x1 - x0) / 0.32).round().max(2.0) as i32;
    let sw = (x1 - x0) / stripes as f32;
    for i in 0..stripes {
        let sx0 = x0 + i as f32 * sw;
        let col = if i % 2 == 0 { a } else { b };
        kit.solid.push_quad(Vec3::new(sx0, y - 0.55, z + depth), Vec3::new(sx0 + sw, y - 0.55, z + depth), Vec3::new(sx0 + sw, y, z), Vec3::new(sx0, y, z), col);
        kit.solid.push_quad(Vec3::new(sx0, y, z), Vec3::new(sx0 + sw, y, z), Vec3::new(sx0 + sw, y - 0.55, z + depth), Vec3::new(sx0, y - 0.55, z + depth), shade(col, 0.7));
        // Scalloped valance.
        kit.solid.push_quad(Vec3::new(sx0, y - 0.74, z + depth), Vec3::new(sx0 + sw, y - 0.74, z + depth), Vec3::new(sx0 + sw, y - 0.55, z + depth), Vec3::new(sx0, y - 0.55, z + depth), col);
    }
}

/// Hanging shop sign on a bracket, painted with a simple emblem colour.
pub fn push_hanging_sign(kit: &mut Kit, x: f32, z: f32, y: f32, board: [f32; 4], emblem: [f32; 4]) {
    kit.gloss.push_beam(Vec3::new(x, y + 0.6, z), Vec3::new(x, y + 0.6, z + 0.62), 0.05, c(0.18, 0.18, 0.20));
    for ox in [-0.22, 0.22] {
        kit.gloss.push_beam(Vec3::new(x + ox, y + 0.6, z + 0.48), Vec3::new(x + ox, y + 0.40, z + 0.48), 0.02, c(0.18, 0.18, 0.20));
    }
    kit.solid.push_box(Vec3::new(x - 0.32, y - 0.06, z + 0.44), Vec3::new(x + 0.32, y + 0.40, z + 0.52), board);
    kit.solid.push_box(Vec3::new(x - 0.16, y + 0.04, z + 0.52), Vec3::new(x + 0.16, y + 0.30, z + 0.54), emblem);
}

/// Chimney stack; returns the smoke vent.
pub fn push_chimney(kit: &mut Kit, x: f32, z: f32, top: f32, col: [f32; 4]) -> Vec3 {
    kit.solid.push_box(Vec3::new(x - 0.30, 2.0, z - 0.30), Vec3::new(x + 0.30, top, z + 0.30), col);
    kit.solid.push_box(Vec3::new(x - 0.36, top, z - 0.36), Vec3::new(x + 0.36, top + 0.14, z + 0.36), shade(col, 1.2));
    Vec3::new(x, top + 0.2, z)
}

// ---------------------------------------------------------------------------------------------
// Shared outdoor tile dressing (town and mountain)
// ---------------------------------------------------------------------------------------------

/// Dresses the common outdoor tile ids of a map: trees (15), bushes (19), lamps (14),
/// benches (27), log piles (28), flowerbeds (9), inlays (29), planters (30) and signs (53).
/// Border trees are thinned for rhythm; scenic trees are added beyond the edges.
pub fn push_outdoor_tiles(kit: &mut Kit, out: &mut super::SceneBuild, game: &Game, map: MapId, field: &HeightField, pines: bool) {
    let (w, h) = game.map_dims(map);
    let (w, h) = (w as i32, h as i32);
    let season = game.season;
    for ty in 0..h {
        for tx in 0..w {
            let t = game.get_tile(map, tx, ty);
            let cx = tx as f32 + 0.5;
            let cz = ty as f32 + 0.5;
            match t {
                tiles::TREE => {
                    let border = tx == 0 || ty == 0 || tx == w - 1 || ty == h - 1;
                    if border && (tx + ty * 3) % 2 != 0 {
                        continue;
                    }
                    if pines && (tx * 7 + ty * 3) % 3 != 0 {
                        push_pine(kit, cx, cz, 0.0, season);
                    } else {
                        push_tree(kit, cx, cz, 0.0, season, (tx * 7 + ty * 13) as f32);
                    }
                    out.occluders.push(super::Occluder { min: Vec3::new(cx - 1.0, 0.0, cz - 0.9), max: Vec3::new(cx + 1.0, 4.0, cz + 0.9), group: None });
                }
                tiles::BERRY_BUSH => push_bush(kit, cx, cz, season),
                tiles::STREETLAMP => {
                    let bulb = push_streetlamp(kit, cx, cz);
                    out.light(bulb, Color::srgb(1.0, 0.80, 0.46), 18_500.0, 8.5, true);
                }
                tiles::BENCH => push_bench(kit, cx, cz),
                tiles::LOG_PILE => push_log_pile(kit, cx, cz),
                tiles::FLOWERBED => push_flowerbed(kit, cx, cz, season, (tx * 3 + ty) as u32),
                tiles::ROSE_INLAY => push_inlay(kit, cx, cz),
                tiles::RAISED_PLANTER => push_planter(kit, cx, cz, season),
                tiles::SIGN => push_signpost(kit, cx, cz, true),
                _ => {}
            }
        }
    }
    // Scenic trees on the surrounding hills (never on the exits).
    let mut i = 0;
    for ring in [2.5f32, 5.5, 9.0] {
        let step = 2.6 + ring * 0.3;
        let mut s = -ring;
        while s < w as f32 + ring {
            for (x, z) in [(s, -ring), (s, h as f32 + ring * 0.7)] {
                i += 1;
                let jx = x + (hash2(x, z) - 0.5) * 1.6;
                let jz = z + (hash2(z, x) - 0.5) * 1.2;
                if field.height(jx, jz) < 0.15 {
                    continue; // road exits, rivers
                }
                let y = field.height(jx, jz) - 0.05;
                if pines || i % 3 == 0 {
                    push_pine(kit, jx, jz, y, season);
                } else {
                    push_tree(kit, jx, jz, y, season, i as f32);
                }
            }
            s += step;
        }
        let mut s = -ring;
        while s < h as f32 + ring {
            for x in [-ring, w as f32 + ring] {
                let z = s;
                i += 1;
                let jx = x + (hash2(x * 1.3, z) - 0.5) * 1.2;
                let jz = z + (hash2(z, x * 0.7) - 0.5) * 1.6;
                if field.height(jx, jz) < 0.15 {
                    continue; // keep road exits clear
                }
                let y = field.height(jx, jz) - 0.05;
                if pines || i % 3 == 0 {
                    push_pine(kit, jx, jz, y, season);
                } else {
                    push_tree(kit, jx, jz, y, season, i as f32);
                }
            }
            s += step;
        }
    }
    push_shore(kit, field, game, map, season);
    // Grass tufts beyond the playable edges (in-bounds grass is dynamic).
    for ty in -4..h + 4 {
        for tx in -4..w + 4 {
            if tx < 0 || ty < 0 || tx >= w || ty >= h {
                push_meadow_tile(&mut kit.meadow, game, map, field, tx, ty, 1, season);
            }
        }
    }
}

/// Reeds, cattails and pebbles where grass meets water, so ponds and rivers lose their tile
/// edges. `field` tells which tiles are water.
pub fn push_shore(kit: &mut Kit, field: &HeightField, game: &Game, map: MapId, season: Season) {
    let (w, h) = game.map_dims(map);
    let reed_lo = match season {
        Season::Outono => c(0.40, 0.34, 0.14),
        Season::Inverno => c(0.46, 0.44, 0.36),
        _ => c(0.18, 0.40, 0.16),
    };
    let reed_hi = match season {
        Season::Outono => c(0.80, 0.62, 0.30),
        Season::Inverno => c(0.86, 0.86, 0.80),
        _ => c(0.52, 0.76, 0.30),
    };
    for ty in 0..h as i32 {
        for tx in 0..w as i32 {
            if field.water_at(tx, ty) || game.get_tile(map, tx, ty) != tiles::GRASS {
                continue;
            }
            for (dx, dz) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                if !field.water_at(tx + dx, ty + dz) {
                    continue;
                }
                let r = hash2(tx as f32 * 3.1 + dx as f32, ty as f32 * 1.7 + dz as f32);
                // Point on the shared edge, a little inside the grass tile.
                let along = 0.2 + r * 0.6;
                let (ex, ez) = if dx != 0 { (tx as f32 + 0.5 + dx as f32 * 0.38, ty as f32 + along) } else { (tx as f32 + along, ty as f32 + 0.5 + dz as f32 * 0.38) };
                if r < 0.55 {
                    // A clump of reeds leaning out over the water, some with cattail heads.
                    for k in 0..9 {
                        let a = hash2(ex * 7.0 + k as f32, ez) * TAU;
                        let base = Vec3::new(ex + a.cos() * 0.12, -0.02, ez + a.sin() * 0.12);
                        let hgt = 0.5 + hash2(ez + k as f32, ex) * 0.45;
                        let lean = Vec3::new(dx as f32 * 0.12 + a.cos() * 0.05, 0.0, dz as f32 * 0.12 + a.sin() * 0.05);
                        let tip = base + Vec3::Y * hgt + lean;
                        let side = Vec3::new(-(tip - base).z, 0.0, (tip - base).x).normalize_or_zero() * 0.045;
                        let side = if side.length_squared() < 1e-6 { Vec3::X * 0.045 } else { side };
                        let i = kit.meadow.positions.len() as u32;
                        let n = [0.0, 0.9, 0.4];
                        kit.meadow.positions.extend_from_slice(&[(base - side).to_array(), (base + side).to_array(), tip.to_array()]);
                        kit.meadow.normals.extend_from_slice(&[n, n, n]);
                        kit.meadow.uvs.extend_from_slice(&[[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]]);
                        kit.meadow.colors.extend_from_slice(&[reed_lo, reed_lo, reed_hi]);
                        kit.meadow.indices.extend_from_slice(&[i, i + 1, i + 2]);
                        if k % 3 == 0 && season != Season::Inverno {
                            let head = base + (tip - base) * 0.82;
                            kit.solid.push_beam(head, head + (tip - base) * 0.16, 0.075, c(0.40, 0.22, 0.12));
                        }
                    }
                } else if r < 0.8 {
                    // Rounded shore pebbles.
                    for k in 0..3 {
                        let a = hash2(ex + k as f32 * 1.3, ez) * TAU;
                        let p = Vec3::new(ex + a.cos() * 0.16, 0.0, ez + a.sin() * 0.14);
                        let s = 0.07 + hash2(ez, ex + k as f32) * 0.08;
                        let g = 0.52 + hash2(p.x, p.z) * 0.16;
                        kit.solid.push_foliage_lobe(p, Vec3::new(s * 1.3, s * 0.7, s), 3, 6, c(g * 0.7, g * 0.7, g * 0.72), c(g, g, g * 1.02), c(g * 1.1, g * 1.1, g * 1.08), p.x);
                    }
                }
            }
        }
    }
}

/// Pennant bunting strung between two points.
pub fn push_bunting(kit: &mut Kit, a: Vec3, b: Vec3, flags: usize) {
    let colors = [c(0.95, 0.42, 0.42), c(1.0, 0.84, 0.36), c(0.46, 0.72, 0.92), c(0.56, 0.82, 0.50), c(0.96, 0.62, 0.80)];
    let mut prev = a;
    for i in 1..=flags {
        let t0 = (i as f32 - 0.5) / flags as f32;
        let t = i as f32 / flags as f32;
        let p = a.lerp(b, t) - Vec3::Y * (PI * t).sin() * 0.45;
        let mid = a.lerp(b, t0) - Vec3::Y * (PI * t0).sin() * 0.45;
        kit.gloss.push_beam(prev, p, 0.012, c(0.9, 0.9, 0.85));
        let dir = (b - a).normalize_or_zero() * 0.13;
        let col = colors[i % colors.len()];
        let tip = mid - Vec3::Y * 0.3;
        kit.solid.push_quad(mid - dir, mid + dir, tip, tip, col);
        kit.solid.push_quad(mid + dir, mid - dir, tip, tip, col);
        prev = p;
    }
}
