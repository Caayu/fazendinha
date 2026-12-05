//! Terrain relief and water surfaces derived from the simulation tile grid.
//!
//! Every walkable tile stays at `Y = 0` so cursor picking (a ray against `Y = 0`), sprite
//! grounding and collisions agree exactly. Relief only happens under water and outside the
//! playable rectangle.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use fazendinha_wasm::{types::MapId, world::Game};
use fazendinha_wasm::tiles;

/// Tiles rendered as water. The town bridge (5) spans the river, so the river flows under it.
fn is_water(game: &Game, map: MapId, tx: i32, ty: i32) -> bool {
    let t = game.get_tile(map, tx, ty);
    t == tiles::WATER || (map == MapId::Town && t == tiles::WOOD_FLOOR && (38..=42).contains(&tx))
}

pub struct HeightField {
    pub map: MapId,
    pub w: i32,
    pub h: i32,
    water: Vec<bool>,
}

impl HeightField {
    pub fn new(game: &Game, map: MapId) -> Self {
        let (w, h) = game.map_dims(map);
        let mut water = vec![false; w * h];
        for ty in 0..h as i32 {
            for tx in 0..w as i32 {
                water[(ty * w as i32 + tx) as usize] = is_water(game, map, tx, ty);
            }
        }
        Self { map, w: w as i32, h: h as i32, water }
    }

    pub fn water_at(&self, tx: i32, ty: i32) -> bool {
        if tx < 0 || ty < 0 || tx >= self.w || ty >= self.h {
            // The town river keeps flowing past the map's north and south edges.
            return self.map == MapId::Town && (39..=41).contains(&tx);
        }
        self.water[(ty * self.w + tx) as usize]
    }

    /// Signed distance to the shoreline: positive inside water, negative on land (clamped to 3).
    pub fn shore_distance(&self, x: f32, z: f32) -> f32 {
        let tx = x.floor() as i32;
        let tz = z.floor() as i32;
        let inside = self.water_at(tx, tz);
        let mut best = 3.0f32;
        for dz in -3..=3 {
            for dx in -3..=3 {
                let nx = tx + dx;
                let nz = tz + dz;
                if self.water_at(nx, nz) == inside {
                    continue;
                }
                // Distance from (x, z) to the tile square [nx, nx+1] x [nz, nz+1].
                let cx = x.clamp(nx as f32, nx as f32 + 1.0);
                let cz = z.clamp(nz as f32, nz as f32 + 1.0);
                best = best.min(((x - cx).powi(2) + (z - cz).powi(2)).sqrt());
            }
        }
        if inside {
            best
        } else {
            -best
        }
    }

    /// Exits keep the ground flat so roads leave the map without climbing a hill.
    fn exit_open(&self, x: f32, z: f32) -> bool {
        let road = (13.0..=18.5).contains(&z);
        match self.map {
            MapId::Farm => x > self.w as f32 && road,
            MapId::Town => road && (x < 0.0 || x > self.w as f32) || ((38.6..=42.4).contains(&x)),
            MapId::Mountain => x < 0.0 && road,
            _ => false,
        }
    }

    pub fn height(&self, x: f32, z: f32) -> f32 {
        let d = self.shore_distance(x, z);
        if d > -0.35 {
            let t = ((d + 0.35) / 1.5).clamp(0.0, 1.0);
            return -0.55 * t * t * (3.0 - 2.0 * t);
        }
        let out_w = (-x).max(0.0);
        let out_e = (x - self.w as f32).max(0.0);
        let out_n = (-z).max(0.0);
        let out_s = (z - self.h as f32).max(0.0);
        let border_d = (out_w * out_w + out_e * out_e + out_n * out_n + out_s * out_s).sqrt();
        if border_d > 0.35 && !self.exit_open(x, z) {
            let steep = if self.map == MapId::Mountain { 0.62 } else { 0.28 };
            let cap = if self.map == MapId::Mountain { 7.5 } else { 3.8 };
            let rise = ((border_d - 0.35) * steep).min(cap);
            let undulation = ((x * 0.22).sin() * (z * 0.19).cos() + 1.0) * 0.38;
            return rise * (0.72 + undulation * 0.45);
        }
        0.0
    }
}

/// Ground mesh covering the map plus a scenic margin. `uv` spans the playable rectangle.
pub fn build_terrain_mesh(field: &HeightField, margin: f32) -> Mesh {
    let w = field.w as f32;
    let h = field.h as f32;
    let (min_x, max_x, min_z, max_z) = (-margin, w + margin, -margin, h + margin * 0.85);
    let step = 0.5f32;
    let nx = ((max_x - min_x) / step).round() as usize;
    let nz = ((max_z - min_z) / step).round() as usize;
    let stride = nx + 1;
    let cap = (nx + 1) * (nz + 1);
    let mut positions = Vec::with_capacity(cap);
    let mut normals = Vec::with_capacity(cap);
    let mut uvs = Vec::with_capacity(cap);
    let mut colors = Vec::with_capacity(cap);
    for iz in 0..=nz {
        let z = min_z + iz as f32 * step;
        for ix in 0..=nx {
            let x = min_x + ix as f32 * step;
            let y = field.height(x, z);
            let n = Vec3::new(
                field.height(x - 0.35, z) - field.height(x + 0.35, z),
                0.70,
                field.height(x, z - 0.35) - field.height(x, z + 0.35),
            )
            .normalize_or_zero();
            positions.push([x, y, z]);
            normals.push(n.to_array());
            uvs.push([x / w, z / h]);
            colors.push([1.0, 1.0, 1.0, 1.0]);
        }
    }
    let mut indices = Vec::with_capacity(nx * nz * 6);
    for iz in 0..nz {
        for ix in 0..nx {
            let i0 = (iz * stride + ix) as u32;
            let i2 = i0 + stride as u32;
            indices.extend_from_slice(&[i0, i2, i0 + 1, i0 + 1, i2, i2 + 1]);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Water surface over every water region of the map (`uv.x` = depth factor for the shader:
/// 0 at the shore, 1 in deep water). Returns `None` when the map has no water.
pub fn build_water_mesh(field: &HeightField, extra_rows: i32) -> Option<Mesh> {
    let step = 0.25f32;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for tz in -extra_rows..field.h + extra_rows {
        for tx in -1..=field.w {
            // Only cells near water need a surface.
            let near = (-1..=1).any(|dz| (-1..=1).any(|dx| field.water_at(tx + dx, tz + dz)));
            if !near {
                continue;
            }
            for sz in 0..4 {
                for sx in 0..4 {
                    let x0 = tx as f32 + sx as f32 * step;
                    let z0 = tz as f32 + sz as f32 * step;
                    let cx = x0 + step * 0.5;
                    let cz = z0 + step * 0.5;
                    if field.shore_distance(cx, cz) < -0.12 {
                        continue;
                    }
                    let base = positions.len() as u32;
                    for (x, z) in [(x0, z0), (x0 + step, z0), (x0 + step, z0 + step), (x0, z0 + step)] {
                        let depth = (field.shore_distance(x, z) / 1.6).clamp(0.0, 1.0);
                        positions.push([x, -0.13, z]);
                        normals.push([0.0, 1.0, 0.0]);
                        uvs.push([depth, z / field.h.max(1) as f32]);
                        colors.push([1.0, 1.0, 1.0, 1.0]);
                    }
                    indices.extend_from_slice(&[base, base + 3, base + 1, base + 1, base + 3, base + 2]);
                }
            }
        }
    }
    if indices.is_empty() {
        return None;
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    Some(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walkable_tiles_stay_flat_on_every_outdoor_map() {
        let game = Game::new();
        for map in [MapId::Farm, MapId::Town, MapId::Mountain] {
            let field = HeightField::new(&game, map);
            let (w, h) = game.map_dims(map);
            for ty in 0..h as i32 {
                for tx in 0..w as i32 {
                    if game.is_solid(map, tx, ty) || field.water_at(tx, ty) {
                        continue;
                    }
                    let near_water = (-1..=1).any(|d| field.water_at(tx + d, ty) || field.water_at(tx, ty + d));
                    if near_water {
                        continue;
                    }
                    let y = field.height(tx as f32 + 0.5, ty as f32 + 0.5);
                    assert_eq!(y, 0.0, "{map:?} tile ({tx},{ty}) must be flat");
                }
            }
        }
    }

    #[test]
    fn farm_pond_and_town_river_have_water_surfaces() {
        let game = Game::new();
        assert!(build_water_mesh(&HeightField::new(&game, MapId::Farm), 0).is_some());
        assert!(build_water_mesh(&HeightField::new(&game, MapId::Town), 3).is_some());
        assert!(HeightField::new(&game, MapId::Farm).height(7.0, 25.5) < -0.4);
    }
}
