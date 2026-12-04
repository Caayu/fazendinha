//! Procedural 3D architectural & organic environment meshes for Fazendinha Vale Verde HD-2D.
//!
//! Every 3D structure aligns 1:1 with the authoritative `44x32` tile grid in `fazendinha_wasm::world::Game`
//! (`1.0` world unit = `1` tile = `16` simulation pixels; `X = tx`, `Z = ty`, ground plane `Y = 0.0`).

use std::f32::consts::{PI, TAU};

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use fazendinha_wasm::{
    types::MapId,
    world::{Game, FARM_H, FARM_W},
};

use crate::{
    lighting::CozyNightPointLight,
    materials::{GraphicsProfile, SharedMaterials},
};

/// Accumulates indexed triangle geometry with positions, normals, UVs, and linear RGBA vertex colors
/// so complex multi-part architectural and botanical assets batch into minimal draw calls.
#[derive(Default)]
pub struct MeshBuilder {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

fn srgb_lin(r: f32, g: f32, b: f32) -> [f32; 4] {
    Color::srgb(r, g, b).to_linear().to_f32_array()
}

fn hash2(x: f32, z: f32) -> f32 {
    let s = (x * 127.1 + z * 311.7).sin() * 43758.547;
    s - s.floor()
}

impl MeshBuilder {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn push_quad(&mut self, p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, color: [f32; 4]) {
        let normal = (p1 - p0).cross(p2 - p0).normalize_or_zero();
        self.push_quad_with_normal(p0, p1, p2, p3, normal, color);
    }

    pub fn push_quad_with_normal(
        &mut self,
        p0: Vec3,
        p1: Vec3,
        p2: Vec3,
        p3: Vec3,
        normal: Vec3,
        color: [f32; 4],
    ) {
        let base = self.positions.len() as u32;
        let n = normal.to_array();
        self.positions
            .extend_from_slice(&[p0.to_array(), p1.to_array(), p2.to_array(), p3.to_array()]);
        self.normals.extend_from_slice(&[n, n, n, n]);
        self.uvs
            .extend_from_slice(&[[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        self.colors.extend_from_slice(&[color, color, color, color]);
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Axis-aligned box spanning `min` to `max`, with subtle vertical ambient-occlusion darkening near the bottom.
    pub fn push_box(&mut self, min: Vec3, max: Vec3, color: [f32; 4]) {
        let base_dark = [
            color[0] * 0.82,
            color[1] * 0.84,
            color[2] * 0.88,
            color[3],
        ];
        let p000 = Vec3::new(min.x, min.y, min.z);
        let p100 = Vec3::new(max.x, min.y, min.z);
        let p101 = Vec3::new(max.x, min.y, max.z);
        let p001 = Vec3::new(min.x, min.y, max.z);
        let p010 = Vec3::new(min.x, max.y, min.z);
        let p110 = Vec3::new(max.x, max.y, min.z);
        let p111 = Vec3::new(max.x, max.y, max.z);
        let p011 = Vec3::new(min.x, max.y, max.z);

        // Front (+Z), Back (-Z), Right (+X), Left (-X), Top (+Y), Bottom (-Y)
        self.push_quad_gradient(p001, p101, p111, p011, base_dark, color);
        self.push_quad_gradient(p100, p000, p010, p110, base_dark, color);
        self.push_quad_gradient(p101, p100, p110, p111, base_dark, color);
        self.push_quad_gradient(p000, p001, p011, p010, base_dark, color);
        self.push_quad(p011, p111, p110, p010, color);
        self.push_quad(p000, p100, p101, p001, base_dark);
    }

    pub fn push_quad_gradient(
        &mut self,
        p0: Vec3,
        p1: Vec3,
        p2: Vec3,
        p3: Vec3,
        bottom_col: [f32; 4],
        top_col: [f32; 4],
    ) {
        let normal = (p1 - p0).cross(p2 - p0).normalize_or_zero().to_array();
        let base = self.positions.len() as u32;
        self.positions
            .extend_from_slice(&[p0.to_array(), p1.to_array(), p2.to_array(), p3.to_array()]);
        self.normals
            .extend_from_slice(&[normal, normal, normal, normal]);
        self.uvs
            .extend_from_slice(&[[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        self.colors
            .extend_from_slice(&[bottom_col, bottom_col, top_col, top_col]);
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Oriented beam between `a` and `b` with square cross-section `thickness`.
    pub fn push_beam(&mut self, a: Vec3, b: Vec3, thickness: f32, color: [f32; 4]) {
        let dir = (b - a).normalize_or_zero();
        if dir.length_squared() < 0.001 {
            return;
        }
        let ref_up = if dir.y.abs() > 0.92 { Vec3::X } else { Vec3::Y };
        let side = dir.cross(ref_up).normalize() * (thickness * 0.5);
        let up = side.cross(dir).normalize() * (thickness * 0.5);

        let a0 = a - side - up;
        let a1 = a + side - up;
        let a2 = a + side + up;
        let a3 = a - side + up;
        let b0 = b - side - up;
        let b1 = b + side - up;
        let b2 = b + side + up;
        let b3 = b - side + up;

        self.push_quad(a0, a1, b1, b0, color);
        self.push_quad(a1, a2, b2, b1, color);
        self.push_quad(a2, a3, b3, b2, color);
        self.push_quad(a3, a0, b0, b3, color);
        self.push_quad(b0, b1, b2, b3, color);
        self.push_quad(a3, a2, a1, a0, color);
    }

    /// Tapered vertical cylinder / tree trunk / column.
    pub fn push_tapered_cylinder(
        &mut self,
        base_center: Vec3,
        height: f32,
        r_bottom: f32,
        r_top: f32,
        sides: usize,
        bottom_col: [f32; 4],
        top_col: [f32; 4],
    ) {
        let start = self.positions.len() as u32;
        for i in 0..=sides {
            let a = (i as f32 / sides as f32) * TAU;
            let (s, c) = a.sin_cos();
            let dir = Vec3::new(c, 0.15, s).normalize();
            let pb = base_center + Vec3::new(c * r_bottom, 0.0, s * r_bottom);
            let pt = base_center + Vec3::new(c * r_top, height, s * r_top);
            let u = i as f32 / sides as f32;
            self.positions.push(pb.to_array());
            self.normals.push(dir.to_array());
            self.uvs.push([u, 1.0]);
            self.colors.push(bottom_col);

            self.positions.push(pt.to_array());
            self.normals.push(dir.to_array());
            self.uvs.push([u, 0.0]);
            self.colors.push(top_col);
        }
        for i in 0..sides as u32 {
            let i0 = start + i * 2;
            self.indices
                .extend_from_slice(&[i0, i0 + 3, i0 + 2, i0, i0 + 1, i0 + 3]);
        }
        // Cap top if r_top > 0.01
        if r_top > 0.01 {
            let center_idx = self.positions.len() as u32;
            self.positions
                .push((base_center + Vec3::Y * height).to_array());
            self.normals.push([0.0, 1.0, 0.0]);
            self.uvs.push([0.5, 0.5]);
            self.colors.push(top_col);
            for i in 0..sides as u32 {
                let a = ((i as f32) / sides as f32) * TAU;
                let b = (((i + 1) as f32) / sides as f32) * TAU;
                let p0 = base_center + Vec3::new(a.cos() * r_top, height, a.sin() * r_top);
                let p1 = base_center + Vec3::new(b.cos() * r_top, height, b.sin() * r_top);
                let idx0 = self.positions.len() as u32;
                self.positions.extend_from_slice(&[p0.to_array(), p1.to_array()]);
                self.normals.extend_from_slice(&[[0.0, 1.0, 0.0]; 2]);
                self.uvs.extend_from_slice(&[[0.5, 0.5]; 2]);
                self.colors.extend_from_slice(&[top_col, top_col]);
                self.indices.extend_from_slice(&[center_idx, idx0 + 1, idx0]);
            }
        }
    }

    /// Pitched gable roof running along X (ridge parallel to X axis), with layered 3D shingle courses!
    pub fn push_shingled_gable_roof(
        &mut self,
        x0: f32,
        x1: f32,
        z0: f32,
        z1: f32,
        eave_y: f32,
        ridge_y: f32,
        courses: usize,
        base_col: [f32; 4],
    ) {
        let z_mid = (z0 + z1) * 0.5;
        let half_span = (z1 - z0) * 0.5;

        // Solid underside & roof deck so zero light leaks occur in shadow map
        let fl = Vec3::new(x0, eave_y, z1);
        let fr = Vec3::new(x1, eave_y, z1);
        let bl = Vec3::new(x0, eave_y, z0);
        let br = Vec3::new(x1, eave_y, z0);
        let rl = Vec3::new(x0, ridge_y, z_mid);
        let rr = Vec3::new(x1, ridge_y, z_mid);
        let underside = [
            base_col[0] * 0.55,
            base_col[1] * 0.55,
            base_col[2] * 0.60,
            1.0,
        ];
        self.push_quad(fl, fr, rr, rl, base_col);
        self.push_quad(br, bl, rl, rr, base_col);
        self.push_quad(bl, br, fr, fl, underside);

        // Layered overlapping 3D shingle courses on both front (+Z) and back (-Z) slopes!
        for c in 0..courses {
            let t0 = c as f32 / courses as f32;
            let t1 = (c + 1) as f32 / courses as f32;
            let shade = 0.88 + 0.20 * ((c * 7 % 5) as f32 / 4.0) + t0 * 0.08;
            let col = [
                (base_col[0] * shade).min(1.0),
                (base_col[1] * shade).min(1.0),
                (base_col[2] * shade).min(1.0),
                1.0,
            ];
            let step_lift = 0.045;

            // Front slope (+Z: t=0 at eave z1, t=1 at ridge z_mid)
            let fz0 = z1 - half_span * t0 + 0.03;
            let fz1 = z1 - half_span * t1;
            let fy0 = eave_y + (ridge_y - eave_y) * t0 + step_lift;
            let fy1 = eave_y + (ridge_y - eave_y) * t1 + step_lift * 0.35;
            self.push_quad(
                Vec3::new(x0, fy0, fz0),
                Vec3::new(x1, fy0, fz0),
                Vec3::new(x1, fy1, fz1),
                Vec3::new(x0, fy1, fz1),
                col,
            );
            // Shingle lip step face
            self.push_quad(
                Vec3::new(x0, fy0 - step_lift, fz0),
                Vec3::new(x1, fy0 - step_lift, fz0),
                Vec3::new(x1, fy0, fz0),
                Vec3::new(x0, fy0, fz0),
                underside,
            );

            // Back slope (-Z: t=0 at eave z0, t=1 at ridge z_mid)
            let bz0 = z0 + half_span * t0 - 0.03;
            let bz1 = z0 + half_span * t1;
            self.push_quad(
                Vec3::new(x1, fy0, bz0),
                Vec3::new(x0, fy0, bz0),
                Vec3::new(x0, fy1, bz1),
                Vec3::new(x1, fy1, bz1),
                col,
            );
        }
    }

    /// Triangular gable wall infill at `x` spanning `(z0..z1)` from `eave_y` up to `ridge_y`.
    pub fn push_gable_wall_triangle(
        &mut self,
        x: f32,
        z0: f32,
        z1: f32,
        eave_y: f32,
        ridge_y: f32,
        facing_pos_x: bool,
        color: [f32; 4],
    ) {
        let z_mid = (z0 + z1) * 0.5;
        let base = self.positions.len() as u32;
        let n = if facing_pos_x {
            [1.0, 0.0, 0.0]
        } else {
            [-1.0, 0.0, 0.0]
        };
        let p0 = Vec3::new(x, eave_y, z0);
        let p1 = Vec3::new(x, eave_y, z1);
        let p2 = Vec3::new(x, ridge_y, z_mid);
        self.positions
            .extend_from_slice(&[p0.to_array(), p1.to_array(), p2.to_array()]);
        self.normals.extend_from_slice(&[n, n, n]);
        self.uvs
            .extend_from_slice(&[[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]]);
        self.colors.extend_from_slice(&[color, color, color]);
        if facing_pos_x {
            self.indices.extend_from_slice(&[base + 1, base, base + 2]);
        } else {
            self.indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
    }

    /// Organic sculpted foliage puff (lat-lon spheroid with gentle botanical bump & sunlit-to-cool-sky vertex gradient).
    pub fn push_foliage_lobe(
        &mut self,
        center: Vec3,
        radii: Vec3,
        rings: usize,
        sectors: usize,
        bottom_col: [f32; 4],
        mid_col: [f32; 4],
        top_col: [f32; 4],
        seed: f32,
    ) {
        let start = self.positions.len() as u32;
        for r in 0..=rings {
            let v = r as f32 / rings as f32;
            let phi = v * PI; // 0 = top (+Y), PI = bottom (-Y)
            let (sin_p, cos_p) = phi.sin_cos();

            let h_t = (cos_p * 0.5 + 0.5).clamp(0.0, 1.0); // 1 at top, 0 at bottom
            let col = if h_t > 0.5 {
                let k = (h_t - 0.5) * 2.0;
                [
                    mid_col[0] + (top_col[0] - mid_col[0]) * k,
                    mid_col[1] + (top_col[1] - mid_col[1]) * k,
                    mid_col[2] + (top_col[2] - mid_col[2]) * k,
                    1.0,
                ]
            } else {
                let k = h_t * 2.0;
                [
                    bottom_col[0] + (mid_col[0] - bottom_col[0]) * k,
                    bottom_col[1] + (mid_col[1] - bottom_col[1]) * k,
                    bottom_col[2] + (mid_col[2] - bottom_col[2]) * k,
                    1.0,
                ]
            };

            for s in 0..=sectors {
                let u = s as f32 / sectors as f32;
                let theta = u * TAU;
                let (sin_t, cos_t) = theta.sin_cos();
                let unit = Vec3::new(sin_p * cos_t, cos_p, sin_p * sin_t);

                // Gentle organic puffiness so tree crowns feel plush and hand-sculpted
                let lobe_bump = 1.0
                    + 0.11 * (theta * 3.0 + seed).sin() * sin_p
                    + 0.07 * (phi * 4.0 + seed * 1.7).cos();
                let pos = center + unit * radii * lobe_bump;
                // Upward-biased painterly normal for lush Ghibli/ACNH canopy lighting!
                let painterly_n = (unit + Vec3::Y * 0.35).normalize_or_zero();

                self.positions.push(pos.to_array());
                self.normals.push(painterly_n.to_array());
                self.uvs.push([u, v]);
                self.colors.push(col);
            }
        }

        let stride = (sectors + 1) as u32;
        for r in 0..rings as u32 {
            for s in 0..sectors as u32 {
                let i0 = start + r * stride + s;
                let i1 = i0 + 1;
                let i2 = i0 + stride;
                let i3 = i2 + 1;
                self.indices
                    .extend_from_slice(&[i0, i1, i2, i1, i3, i2]);
            }
        }
    }

    pub fn into_mesh(self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

/// Computes terrain elevation `y(x, z)`:
/// - Strictly `0.0` across all walkable & farmable tiles on `MapId::Farm` for 100% exact raycast & sprite grounding!
/// - Smoothly depressed basin (`y = -0.52`) inside the SW Spring Pond (`x in 4.0..10.0, z in 23.0..28.0`).
/// - Gentle scenic rolling hills outside the `44x32` farm perimeter framing the horizon.
pub fn terrain_height_at(x: f32, z: f32) -> f32 {
    // Pond basin depression (pond tiles are x in 4..=9 -> 4.0..10.0, z in 23..=27 -> 23.0..28.0)
    let pond_dx = ((x - 7.0).abs() - 2.2).max(0.0);
    let pond_dz = ((z - 25.5).abs() - 1.7).max(0.0);
    let pond_dist = (pond_dx * pond_dx + pond_dz * pond_dz).sqrt();
    if pond_dist < 1.15 {
        let t = (1.0 - pond_dist / 1.15).clamp(0.0, 1.0);
        let smooth = t * t * (3.0 - 2.0 * t);
        return -0.55 * smooth;
    }

    // Scenic valley hills beyond the 44x32 farm border (keeping East road z in 13.5..18.5 flat!)
    let out_w = (-x).max(0.0);
    let out_e = if (13.0..=18.5).contains(&z) {
        0.0
    } else {
        (x - FARM_W as f32).max(0.0)
    };
    let out_n = (-z).max(0.0);
    let out_s = (z - FARM_H as f32).max(0.0);
    let border_d = (out_w * out_w + out_e * out_e + out_n * out_n + out_s * out_s).sqrt();
    if border_d > 0.35 {
        let rise = ((border_d - 0.35) * 0.28).min(3.8);
        let undulation = ((x * 0.22).sin() * (z * 0.19).cos() + 1.0) * 0.38;
        return rise * (0.72 + undulation * 0.45);
    }

    0.0
}

pub fn build_terrain_mesh() -> Mesh {
    let min_x = -14.0f32;
    let max_x = FARM_W as f32 + 14.0;
    let min_z = -14.0f32;
    let max_z = FARM_H as f32 + 12.0;
    let step = 0.5f32;

    let nx = ((max_x - min_x) / step).round() as usize;
    let nz = ((max_z - min_z) / step).round() as usize;
    let stride = nx + 1;

    let mut positions = Vec::with_capacity((nx + 1) * (nz + 1));
    let mut normals = Vec::with_capacity((nx + 1) * (nz + 1));
    let mut uvs = Vec::with_capacity((nx + 1) * (nz + 1));
    let mut colors = Vec::with_capacity((nx + 1) * (nz + 1));

    for iz in 0..=nz {
        let z = min_z + iz as f32 * step;
        for ix in 0..=nx {
            let x = min_x + ix as f32 * step;
            let y = terrain_height_at(x, z);
            let h_l = terrain_height_at(x - 0.35, z);
            let h_r = terrain_height_at(x + 0.35, z);
            let h_d = terrain_height_at(x, z - 0.35);
            let h_u = terrain_height_at(x, z + 0.35);
            let n = Vec3::new(h_l - h_r, 0.70, h_d - h_u).normalize_or_zero();

            positions.push([x, y, z]);
            normals.push(n.to_array());
            uvs.push([x / FARM_W as f32, z / FARM_H as f32]);
            colors.push([1.0, 1.0, 1.0, 1.0]);
        }
    }

    let mut indices = Vec::with_capacity(nx * nz * 6);
    for iz in 0..nz {
        for ix in 0..nx {
            let i0 = (iz * stride + ix) as u32;
            let i1 = i0 + 1;
            let i2 = i0 + stride as u32;
            let i3 = i2 + 1;
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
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

/// Builds the SW Spring Pond water surface (`x in 3.85..10.15, z in 22.85..28.15` at `y = -0.14`),
/// encoding radial shore distance in `uv.x` (`0.0` at shore -> `1.0` at deep center) for shoreline foam & turquoise depth!
pub fn build_pond_water_mesh() -> Mesh {
    let x0 = 3.88f32;
    let x1 = 10.12f32;
    let z0 = 22.88f32;
    let z1 = 28.12f32;
    let nx = 24usize;
    let nz = 20usize;
    let stride = nx + 1;

    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut colors = Vec::new();

    for iz in 0..=nz {
        let v = iz as f32 / nz as f32;
        let z = z0 + (z1 - z0) * v;
        for ix in 0..=nx {
            let u = ix as f32 / nx as f32;
            let x = x0 + (x1 - x0) * u;
            let dx = ((x - 7.0) / 3.12).abs();
            let dz = ((z - 25.5) / 2.62).abs();
            let edge = dx.max(dz);
            let depth_factor = (1.0 - edge).clamp(0.0, 1.0);
            positions.push([x, -0.13, z]);
            normals.push([0.0, 1.0, 0.0]);
            uvs.push([depth_factor, v]);
            colors.push([1.0, 1.0, 1.0, 1.0]);
        }
    }

    let mut indices = Vec::new();
    for iz in 0..nz {
        for ix in 0..nx {
            let i0 = (iz * stride + ix) as u32;
            let i1 = i0 + 1;
            let i2 = i0 + stride as u32;
            let i3 = i2 + 1;
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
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

/// Spawns the detailed 3D Farmhouse (`x in 5.0..11.0, z in 3.0..7.0`, front door at `(8.5, 7.0)`),
/// Barn (`27..33, 2..6`), Coop (`34..39, 2..6`), Stone Well (`(15.5, 6.5)`), Shipping Bin (`12..14, 6..7`),
/// connected Split-Rail Fences, Lanterns, Jetty, Signpost, Flowerboxes, Trees, and Meadow Foliage!
pub fn spawn_static_farm_environment(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    shared: &SharedMaterials,
    game: &Game,
    profile: GraphicsProfile,
) {
    // 1. Sculpted Terrain + Animated Pond Water
    commands.spawn((
        Name::new("FarmTerrain"),
        Mesh3d(meshes.add(build_terrain_mesh())),
        MeshMaterial3d(shared.terrain.clone()),
        Transform::IDENTITY,
    ));
    commands.spawn((
        Name::new("SpringPondWater"),
        Mesh3d(meshes.add(build_pond_water_mesh())),
        MeshMaterial3d(shared.water.clone()),
        Transform::IDENTITY,
    ));

    // Accumulate architectural materials across the entire homestead for ultra-low draw call count!
    let mut plaster = MeshBuilder::default();
    let mut walnut = MeshBuilder::default();
    let mut oak = MeshBuilder::default();
    let mut roof = MeshBuilder::default();
    let mut barn_red = MeshBuilder::default();
    let mut coop_sage = MeshBuilder::default();
    let mut stone = MeshBuilder::default();
    let mut brick = MeshBuilder::default();
    let mut iron = MeshBuilder::default();
    let mut win_glow = MeshBuilder::default();
    let mut lantern_glass = MeshBuilder::default();
    let mut tree_trunks = MeshBuilder::default();
    let mut tree_canopies = MeshBuilder::default();
    let mut meadow_foliage = MeshBuilder::default();

    let white = [1.0, 1.0, 1.0, 1.0];

    // =========================================================================
    // 2. DETAILED PLAYER FARMHOUSE (footprint x in 5.0..11.0, z in 3.0..7.0; door at x=8.5, z=7.0)
    // =========================================================================
    // Raised masonry stone plinth + individual corner quoins
    stone.push_box(Vec3::new(4.92, -0.15, 2.92), Vec3::new(11.08, 0.42, 7.02), white);
    for &(qx, qz) in &[(4.88, 2.88), (10.82, 2.88), (4.88, 6.76), (10.82, 6.76)] {
        for step_i in 0..3 {
            let y0 = 0.42 + step_i as f32 * 0.72;
            stone.push_box(
                Vec3::new(qx, y0, qz),
                Vec3::new(qx + 0.30, y0 + 0.48, qz + 0.30),
                srgb_lin(0.92, 0.90, 0.86),
            );
        }
    }

    // Cream lime-plaster main walls + gable triangles
    plaster.push_box(Vec3::new(5.02, 0.42, 3.02), Vec3::new(10.98, 2.68, 6.94), white);
    plaster.push_gable_wall_triangle(5.02, 3.02, 6.94, 2.68, 4.48, false, white);
    plaster.push_gable_wall_triangle(10.98, 3.02, 6.94, 2.68, 4.48, true, white);

    // Half-timber dark walnut framing (sills, eave beams, corner posts, studs, diagonal Tudor braces!)
    for &(x0, x1, y, z) in &[
        (4.98, 11.02, 0.46, 6.96),
        (4.98, 11.02, 1.52, 6.96),
        (4.98, 11.02, 2.64, 6.96),
        (4.98, 11.02, 0.46, 3.00),
        (4.98, 11.02, 2.64, 3.00),
    ] {
        walnut.push_box(
            Vec3::new(x0, y - 0.07, z - 0.05),
            Vec3::new(x1, y + 0.07, z + 0.05),
            white,
        );
    }
    for &vx in &[5.02, 6.95, 7.92, 9.08, 10.96] {
        walnut.push_box(
            Vec3::new(vx - 0.07, 0.42, 6.91),
            Vec3::new(vx + 0.07, 2.68, 7.00),
            white,
        );
    }
    // Diagonal half-timber wall braces
    walnut.push_beam(Vec3::new(5.08, 1.55, 6.96), Vec3::new(5.85, 2.62, 6.96), 0.09, white);
    walnut.push_beam(Vec3::new(10.92, 1.55, 6.96), Vec3::new(10.15, 2.62, 6.96), 0.09, white);

    // Steep layered-shingle main gable roof + bargeboards + ridge beam
    roof.push_shingled_gable_roof(4.65, 11.35, 2.65, 7.35, 2.52, 4.62, 7, white);
    walnut.push_beam(Vec3::new(4.60, 4.64, 5.00), Vec3::new(11.40, 4.64, 5.00), 0.14, white);
    walnut.push_beam(Vec3::new(4.66, 2.50, 7.36), Vec3::new(4.66, 4.64, 5.00), 0.12, white);
    walnut.push_beam(Vec3::new(4.66, 2.50, 2.64), Vec3::new(4.66, 4.64, 5.00), 0.12, white);
    walnut.push_beam(Vec3::new(11.34, 2.50, 7.36), Vec3::new(11.34, 4.64, 5.00), 0.12, white);
    walnut.push_beam(Vec3::new(11.34, 2.50, 2.64), Vec3::new(11.34, 4.64, 5.00), 0.12, white);

    // Cozy Front Dormer Window centered above porch (x in 7.75..9.25)
    plaster.push_box(Vec3::new(7.82, 3.05, 5.30), Vec3::new(9.18, 4.02, 6.72), white);
    roof.push_shingled_gable_roof(7.68, 9.32, 5.20, 6.86, 3.92, 4.52, 3, white);
    win_glow.push_quad(
        Vec3::new(8.12, 3.22, 6.74),
        Vec3::new(8.88, 3.22, 6.74),
        Vec3::new(8.88, 3.84, 6.74),
        Vec3::new(8.12, 3.84, 6.74),
        white,
    );
    walnut.push_box(Vec3::new(8.06, 3.16, 6.72), Vec3::new(8.94, 3.90, 6.77), srgb_lin(0.95, 0.95, 0.95));
    // Re-expose glass pane slightly forward of frame backing
    win_glow.push_quad(
        Vec3::new(8.14, 3.24, 6.78),
        Vec3::new(8.86, 3.24, 6.78),
        Vec3::new(8.86, 3.82, 6.78),
        Vec3::new(8.14, 3.82, 6.78),
        white,
    );
    walnut.push_box(Vec3::new(8.48, 3.22, 6.77), Vec3::new(8.52, 3.84, 6.81), white);

    // Tall Weathered Brick Chimney on West gable (x = 4.55..5.18, z = 4.25..5.05)
    brick.push_box(Vec3::new(4.52, 0.0, 4.25), Vec3::new(5.16, 4.95, 5.05), white);
    stone.push_box(Vec3::new(4.44, 4.88, 4.18), Vec3::new(5.24, 5.08, 5.12), white);
    brick.push_tapered_cylinder(
        Vec3::new(4.84, 5.08, 4.65),
        0.38,
        0.16,
        0.19,
        8,
        srgb_lin(0.75, 0.42, 0.30),
        srgb_lin(0.85, 0.50, 0.36),
    );

    // Front Porch Deck, Stone Steps, Turned Posts & Porch Awning (centered on door x=8.5, z=7.0!)
    oak.push_box(Vec3::new(7.25, 0.18, 6.92), Vec3::new(9.75, 0.38, 7.62), white);
    stone.push_box(Vec3::new(7.92, 0.0, 7.58), Vec3::new(9.08, 0.20, 7.92), white);
    for &px in &[7.36, 9.64] {
        walnut.push_box(Vec3::new(px - 0.07, 0.38, 7.46), Vec3::new(px + 0.07, 2.18, 7.60), white);
    }
    // Side porch handrails (leaving door approach x in 7.9..9.1 wide open!)
    oak.push_box(Vec3::new(7.32, 0.88, 7.48), Vec3::new(7.92, 0.96, 7.58), white);
    oak.push_box(Vec3::new(9.08, 0.88, 7.48), Vec3::new(9.68, 0.96, 7.58), white);
    // Sloped porch awning roof
    roof.push_quad(
        Vec3::new(7.15, 2.12, 7.72),
        Vec3::new(9.85, 2.12, 7.72),
        Vec3::new(9.85, 2.52, 6.90),
        Vec3::new(7.15, 2.52, 6.90),
        white,
    );

    // Front Oak Door (x in 8.08..8.92, y in 0.40..2.08, z = 6.96) + Brass Handle
    walnut.push_box(Vec3::new(7.98, 0.38, 6.92), Vec3::new(9.02, 2.16, 7.01), white);
    oak.push_box(Vec3::new(8.08, 0.40, 6.95), Vec3::new(8.92, 2.08, 7.04), white);
    iron.push_box(Vec3::new(8.74, 1.12, 7.04), Vec3::new(8.83, 1.24, 7.10), srgb_lin(0.95, 0.82, 0.35));

    // Flanking Front Casement Windows + Sage Shutters + Flowerboxes!
    for &wx in &[6.02f32, 9.98f32] {
        walnut.push_box(
            Vec3::new(wx - 0.50, 1.08, 6.92),
            Vec3::new(wx + 0.50, 2.02, 6.99),
            white,
        );
        win_glow.push_quad(
            Vec3::new(wx - 0.42, 1.16, 7.01),
            Vec3::new(wx + 0.42, 1.16, 7.01),
            Vec3::new(wx + 0.42, 1.94, 7.01),
            Vec3::new(wx - 0.42, 1.94, 7.01),
            white,
        );
        // Window muntin crossbars
        walnut.push_box(Vec3::new(wx - 0.03, 1.14, 7.00), Vec3::new(wx + 0.03, 1.96, 7.04), white);
        walnut.push_box(Vec3::new(wx - 0.44, 1.53, 7.00), Vec3::new(wx + 0.44, 1.58, 7.04), white);
        // Sage-green shutters
        coop_sage.push_box(Vec3::new(wx - 0.74, 1.10, 6.94), Vec3::new(wx - 0.52, 2.00, 7.02), white);
        coop_sage.push_box(Vec3::new(wx + 0.52, 1.10, 6.94), Vec3::new(wx + 0.74, 2.00, 7.02), white);
        // Cedar flowerbox + lush blossoms!
        oak.push_box(Vec3::new(wx - 0.52, 0.88, 6.95), Vec3::new(wx + 0.52, 1.08, 7.22), white);
        for fi in 0..5 {
            let fx = wx - 0.38 + fi as f32 * 0.19;
            tree_canopies.push_foliage_lobe(
                Vec3::new(fx, 1.14, 7.10),
                Vec3::new(0.13, 0.11, 0.12),
                4,
                6,
                srgb_lin(0.14, 0.42, 0.16),
                srgb_lin(0.26, 0.62, 0.22),
                if fi % 2 == 0 {
                    srgb_lin(0.98, 0.52, 0.68)
                } else {
                    srgb_lin(1.0, 0.86, 0.34)
                },
                fx * 3.1,
            );
        }
    }

    // East Gable Side Window + Stacked Firewood Rack (x = 11.0..11.45, z = 4.2..5.8)
    win_glow.push_quad(
        Vec3::new(11.01, 1.24, 5.42),
        Vec3::new(11.01, 1.24, 4.58),
        Vec3::new(11.01, 1.96, 4.58),
        Vec3::new(11.01, 1.96, 5.42),
        white,
    );
    walnut.push_box(Vec3::new(10.97, 1.18, 4.52), Vec3::new(11.03, 2.02, 5.48), white);
    for row in 0..3 {
        for col_i in 0..4 {
            oak.push_tapered_cylinder(
                Vec3::new(11.16 + col_i as f32 * 0.14, 0.10 + row as f32 * 0.14, 3.65),
                0.55,
                0.065,
                0.065,
                6,
                srgb_lin(0.56, 0.38, 0.22),
                srgb_lin(0.76, 0.58, 0.38),
            );
        }
    }

    // Warm Farmhouse Window PointLight (activates smoothly at dusk & night)
    commands.spawn((
        CozyNightPointLight {
            max_intensity: 24_000.0,
        },
        PointLight {
            color: Color::srgb(1.0, 0.78, 0.44),
            intensity: 0.0,
            range: 9.5,
            radius: 0.4,
            shadow_maps_enabled: profile.point_light_shadows(),
            ..Default::default()
        },
        Transform::from_xyz(8.5, 2.0, 8.1),
    ));

    // =========================================================================
    // 3. SHIPPING BIN (x in 12.0..14.0, z in 6.0..7.0) & STONE WATER WELL (15.5, 6.5)
    // =========================================================================
    stone.push_box(Vec3::new(12.05, 0.0, 6.08), Vec3::new(13.95, 0.16, 6.95), white);
    oak.push_box(Vec3::new(12.12, 0.16, 6.14), Vec3::new(13.88, 0.92, 6.90), white);
    // Sloped chest lid + iron straps
    walnut.push_quad(
        Vec3::new(12.08, 0.92, 6.94),
        Vec3::new(13.92, 0.92, 6.94),
        Vec3::new(13.92, 1.14, 6.10),
        Vec3::new(12.08, 1.14, 6.10),
        white,
    );
    for &sx in &[12.32, 13.00, 13.68] {
        iron.push_box(Vec3::new(sx - 0.04, 0.16, 6.12), Vec3::new(sx + 0.04, 0.95, 6.92), white);
    }

    // Stone Water Well at (15.5, 6.5)
    stone.push_tapered_cylinder(
        Vec3::new(15.5, 0.0, 6.5),
        0.82,
        0.52,
        0.48,
        12,
        srgb_lin(0.55, 0.56, 0.58),
        srgb_lin(0.78, 0.77, 0.74),
    );
    walnut.push_box(Vec3::new(15.04, 0.78, 6.44), Vec3::new(15.14, 1.92, 6.56), white);
    walnut.push_box(Vec3::new(15.86, 0.78, 6.44), Vec3::new(15.96, 1.92, 6.56), white);
    iron.push_beam(Vec3::new(15.04, 1.48, 6.50), Vec3::new(16.06, 1.48, 6.50), 0.05, white);
    oak.push_tapered_cylinder(
        Vec3::new(15.50, 1.05, 6.50),
        0.24,
        0.11,
        0.13,
        8,
        srgb_lin(0.52, 0.34, 0.18),
        srgb_lin(0.68, 0.46, 0.26),
    );
    roof.push_shingled_gable_roof(14.86, 16.14, 5.95, 7.05, 1.82, 2.38, 3, white);

    // =========================================================================
    // 4. RED TIMBER BARN (x in 27..33, z in 2..6; door at 30.5, 6.0) & SAGE COOP (34..39, 2..6)
    // =========================================================================
    stone.push_box(Vec3::new(26.95, 0.0, 1.95), Vec3::new(33.05, 0.34, 5.96), white);
    barn_red.push_box(Vec3::new(27.04, 0.34, 2.04), Vec3::new(32.96, 2.75, 5.92), white);
    barn_red.push_gable_wall_triangle(27.04, 2.04, 5.92, 2.75, 4.65, false, white);
    barn_red.push_gable_wall_triangle(32.96, 2.04, 5.92, 2.75, 4.65, true, white);
    roof.push_shingled_gable_roof(26.72, 33.28, 1.78, 6.20, 2.65, 4.72, 6, srgb_lin(0.58, 0.30, 0.24));
    // White-trimmed Barn double doors & cross-braces at x in 29.6..31.4, z = 5.94
    plaster.push_box(Vec3::new(29.55, 0.34, 5.88), Vec3::new(31.45, 2.24, 5.97), white);
    oak.push_box(Vec3::new(29.66, 0.36, 5.92), Vec3::new(31.34, 2.14, 6.00), white);
    plaster.push_beam(Vec3::new(29.68, 0.40, 6.02), Vec3::new(30.46, 2.10, 6.02), 0.07, white);
    plaster.push_beam(Vec3::new(30.46, 0.40, 6.02), Vec3::new(29.68, 2.10, 6.02), 0.07, white);
    plaster.push_beam(Vec3::new(30.54, 0.40, 6.02), Vec3::new(31.32, 2.10, 6.02), 0.07, white);
    plaster.push_beam(Vec3::new(31.32, 0.40, 6.02), Vec3::new(30.54, 2.10, 6.02), 0.07, white);
    // Hayloft window
    win_glow.push_quad(
        Vec3::new(30.10, 2.42, 5.98),
        Vec3::new(30.90, 2.42, 5.98),
        Vec3::new(30.90, 3.05, 5.98),
        Vec3::new(30.10, 3.05, 5.98),
        white,
    );

    // Sage & Cream Chicken Coop (x in 34..39, z in 2..6; door at 36.5, 6.0)
    stone.push_box(Vec3::new(33.96, 0.0, 2.15), Vec3::new(39.04, 0.30, 5.92), white);
    coop_sage.push_box(Vec3::new(34.04, 0.30, 2.22), Vec3::new(38.96, 2.15, 5.88), white);
    coop_sage.push_gable_wall_triangle(34.04, 2.22, 5.88, 2.15, 3.45, false, white);
    coop_sage.push_gable_wall_triangle(38.96, 2.22, 5.88, 2.15, 3.45, true, white);
    roof.push_shingled_gable_roof(33.80, 39.20, 2.00, 6.12, 2.06, 3.52, 5, white);
    oak.push_box(Vec3::new(36.12, 0.30, 5.86), Vec3::new(36.88, 1.58, 5.96), white);
    // Chicken ramp + glowing coop window
    oak.push_quad(
        Vec3::new(36.22, 0.02, 6.38),
        Vec3::new(36.78, 0.02, 6.38),
        Vec3::new(36.78, 0.32, 5.90),
        Vec3::new(36.22, 0.32, 5.90),
        white,
    );
    win_glow.push_quad(
        Vec3::new(34.72, 1.05, 5.92),
        Vec3::new(35.48, 1.05, 5.92),
        Vec3::new(35.48, 1.68, 5.92),
        Vec3::new(34.72, 1.68, 5.92),
        white,
    );
    win_glow.push_quad(
        Vec3::new(37.52, 1.05, 5.92),
        Vec3::new(38.28, 1.05, 5.92),
        Vec3::new(38.28, 1.68, 5.92),
        Vec3::new(37.52, 1.68, 5.92),
        white,
    );

    // Feed Troughs inside NE pasture (tiles (28,6), (32,6), (38,6))
    for &tx in &[28.0f32, 32.0, 38.0] {
        oak.push_box(
            Vec3::new(tx + 0.10, 0.0, 6.22),
            Vec3::new(tx + 0.90, 0.44, 6.78),
            white,
        );
        // Golden hay fill
        oak.push_box(
            Vec3::new(tx + 0.16, 0.36, 6.28),
            Vec3::new(tx + 0.84, 0.49, 6.72),
            srgb_lin(1.0, 0.86, 0.38),
        );
    }

    // =========================================================================
    // 5. CONNECTED SPLIT-RAIL FENCES, LANTERNS, POND JETTY & LANDMARKS
    // =========================================================================
    for ty in 0..FARM_H as i32 {
        for tx in 0..FARM_W as i32 {
            let t = game.get_tile(MapId::Farm, tx, ty);
            let cx = tx as f32 + 0.5;
            let cz = ty as f32 + 0.5;

            if t == 4 {
                // Sturdy tapered oak fence post + cap
                oak.push_box(
                    Vec3::new(cx - 0.09, 0.0, cz - 0.09),
                    Vec3::new(cx + 0.09, 0.88, cz + 0.09),
                    white,
                );
                walnut.push_box(
                    Vec3::new(cx - 0.11, 0.86, cz - 0.11),
                    Vec3::new(cx + 0.11, 0.93, cz + 0.11),
                    white,
                );
                // Connect rails to East (+X) and South (+Z) fence/building neighbors
                let east = game.get_tile(MapId::Farm, tx + 1, ty);
                if east == 4 || east == 6 {
                    for &ry in &[0.32f32, 0.66f32] {
                        oak.push_box(
                            Vec3::new(cx, ry - 0.045, cz - 0.035),
                            Vec3::new(cx + 1.0, ry + 0.045, cz + 0.035),
                            srgb_lin(0.95, 0.92, 0.88),
                        );
                    }
                }
                let south = game.get_tile(MapId::Farm, tx, ty + 1);
                if south == 4 || south == 6 {
                    for &ry in &[0.32f32, 0.66f32] {
                        oak.push_box(
                            Vec3::new(cx - 0.035, ry - 0.045, cz),
                            Vec3::new(cx + 0.035, ry + 0.045, cz + 1.0),
                            srgb_lin(0.95, 0.92, 0.88),
                        );
                    }
                }
            } else if t == 14 {
                // Cozy wrought-iron & timber streetlamp ((10,14) and (41,14))
                stone.push_tapered_cylinder(
                    Vec3::new(cx, 0.0, cz),
                    0.32,
                    0.18,
                    0.13,
                    8,
                    srgb_lin(0.55, 0.55, 0.58),
                    srgb_lin(0.72, 0.72, 0.74),
                );
                iron.push_tapered_cylinder(
                    Vec3::new(cx, 0.30, cz),
                    1.85,
                    0.06,
                    0.045,
                    8,
                    white,
                    white,
                );
                iron.push_beam(
                    Vec3::new(cx, 2.08, cz),
                    Vec3::new(cx, 2.08, cz + 0.34),
                    0.05,
                    white,
                );
                lantern_glass.push_box(
                    Vec3::new(cx - 0.11, 1.76, cz + 0.23),
                    Vec3::new(cx + 0.11, 2.02, cz + 0.45),
                    white,
                );
                iron.push_tapered_cylinder(
                    Vec3::new(cx, 2.02, cz + 0.34),
                    0.14,
                    0.16,
                    0.02,
                    6,
                    white,
                    white,
                );
                commands.spawn((
                    CozyNightPointLight {
                        max_intensity: 18_500.0,
                    },
                    PointLight {
                        color: Color::srgb(1.0, 0.80, 0.46),
                        intensity: 0.0,
                        range: 8.5,
                        radius: 0.3,
                        shadow_maps_enabled: false,
                        ..Default::default()
                    },
                    Transform::from_xyz(cx, 1.85, cz + 0.35),
                ));
            } else if t == 27 {
                // Wooden signpost at (13, 7)
                walnut.push_box(
                    Vec3::new(cx - 0.06, 0.0, cz - 0.06),
                    Vec3::new(cx + 0.06, 1.25, cz + 0.06),
                    white,
                );
                oak.push_box(
                    Vec3::new(cx - 0.36, 0.82, cz - 0.09),
                    Vec3::new(cx + 0.42, 1.14, cz + 0.09),
                    white,
                );
            } else if t == 21 {
                // Golden hay bale / wooden barrel landmark
                oak.push_tapered_cylinder(
                    Vec3::new(cx, 0.0, cz),
                    0.68,
                    0.32,
                    0.30,
                    10,
                    srgb_lin(0.76, 0.56, 0.28),
                    srgb_lin(0.95, 0.78, 0.36),
                );
            } else if t == 28 {
                // Sculpted mossy valley boulder
                tree_canopies.push_foliage_lobe(
                    Vec3::new(cx, 0.22, cz),
                    Vec3::new(0.44, 0.32, 0.38),
                    5,
                    7,
                    srgb_lin(0.38, 0.40, 0.42),
                    srgb_lin(0.52, 0.55, 0.53),
                    srgb_lin(0.35, 0.56, 0.30),
                    cx * 2.3 + cz,
                );
            }
        }
    }

    // Small wooden fishing jetty & waterlilies on the East edge of the SW Spring Pond!
    oak.push_box(Vec3::new(9.65, 0.02, 24.95), Vec3::new(10.85, 0.14, 26.05), white);
    for &(px, pz) in &[(9.75, 25.05), (9.75, 25.95), (10.72, 25.05), (10.72, 25.95)] {
        walnut.push_box(
            Vec3::new(px - 0.06, -0.45, pz - 0.06),
            Vec3::new(px + 0.06, 0.38, pz + 0.06),
            white,
        );
    }
    // Floating pond lily pads & lotus blossoms
    for &(lx, lz, has_flower) in &[
        (5.4f32, 24.4f32, true),
        (5.9, 24.8, false),
        (8.3, 26.6, true),
        (7.7, 26.9, false),
        (6.2, 26.5, false),
    ] {
        meadow_foliage.push_tapered_cylinder(
            Vec3::new(lx, -0.11, lz),
            0.02,
            0.24,
            0.22,
            8,
            srgb_lin(0.14, 0.48, 0.20),
            srgb_lin(0.24, 0.62, 0.26),
        );
        if has_flower {
            meadow_foliage.push_foliage_lobe(
                Vec3::new(lx, -0.04, lz),
                Vec3::new(0.10, 0.09, 0.10),
                4,
                6,
                srgb_lin(0.92, 0.46, 0.64),
                srgb_lin(0.98, 0.72, 0.84),
                srgb_lin(1.0, 0.94, 0.76),
                lx * 5.0,
            );
        }
    }

    // =========================================================================
    // 6. VOLUMETRIC MULTI-LOBE STYLIZED TREES (Map border + landmarks + scenic hills)
    // =========================================================================
    let mut tree_coords: Vec<(f32, f32, bool)> = Vec::new();
    for ty in 0..FARM_H as i32 {
        for tx in 0..FARM_W as i32 {
            if game.get_tile(MapId::Farm, tx, ty) == 15 {
                // Thin border trees slightly to natural staggered rhythm while keeping all interior trees!
                let is_border =
                    tx == 0 || ty == 0 || tx == FARM_W as i32 - 1 || ty == FARM_H as i32 - 1;
                if is_border && ((tx + ty * 3) % 2 != 0) {
                    continue;
                }
                let is_blossom = (tx * 7 + ty * 13) % 9 == 0;
                tree_coords.push((tx as f32 + 0.5, ty as f32 + 0.5, is_blossom));
            }
        }
    }
    // Scenic backdrop trees on the northern & western rolling hills
    for &(hx, hz, blossom) in &[
        (-3.5, 2.0, false),
        (-6.0, 8.5, false),
        (-4.2, 16.0, true),
        (-5.5, 24.0, false),
        (3.5, -3.5, true),
        (10.0, -4.5, false),
        (17.5, -3.2, false),
        (25.0, -4.8, true),
        (33.5, -3.6, false),
        (41.0, -4.0, false),
        (47.0, 6.0, false),
        (47.5, 22.0, true),
    ] {
        tree_coords.push((hx, hz, blossom));
    }

    for (tx, tz, is_blossom) in tree_coords {
        let jx = (hash2(tx, tz) - 0.5) * 0.24;
        let jz = (hash2(tz, tx) - 0.5) * 0.24;
        let x = tx + jx;
        let z = tz + jz;
        let base_y = terrain_height_at(x, z);
        let scale = 0.88 + hash2(tx * 2.1, tz * 1.7) * 0.34;
        let trunk_h = 1.65 * scale;

        // Tapered grooved bark trunk + 2 primary Y-branches
        let bark_dark = srgb_lin(0.32, 0.20, 0.13);
        let bark_warm = srgb_lin(0.48, 0.31, 0.20);
        tree_trunks.push_tapered_cylinder(
            Vec3::new(x, base_y - 0.08, z),
            trunk_h,
            0.24 * scale,
            0.14 * scale,
            7,
            bark_dark,
            bark_warm,
        );
        tree_trunks.push_beam(
            Vec3::new(x, base_y + trunk_h * 0.72, z),
            Vec3::new(x - 0.42 * scale, base_y + trunk_h * 1.12, z - 0.15 * scale),
            0.12 * scale,
            bark_warm,
        );
        tree_trunks.push_beam(
            Vec3::new(x, base_y + trunk_h * 0.76, z),
            Vec3::new(x + 0.40 * scale, base_y + trunk_h * 1.15, z + 0.18 * scale),
            0.11 * scale,
            bark_warm,
        );

        let (c_bot, c_mid, c_top) = if is_blossom {
            // Delicate spring sakura-peach blossom tree!
            (
                srgb_lin(0.68, 0.38, 0.54),
                srgb_lin(0.95, 0.64, 0.76),
                srgb_lin(1.00, 0.86, 0.90),
            )
        } else {
            // Vibrant natural Vale Verde emerald & sunlit lime palette (cool sky-tinted underside!)
            let hue_shift = hash2(tx * 5.3, tz * 3.9) * 0.08;
            (
                srgb_lin(0.08, 0.30 + hue_shift * 0.5, 0.20),
                srgb_lin(0.16 + hue_shift * 0.4, 0.54 + hue_shift, 0.18),
                srgb_lin(0.42 + hue_shift, 0.78, 0.24),
            )
        };

        // 5 overlapping volumetric canopy puffs forming a lush stylized crown!
        let crown_y = base_y + trunk_h + 0.52 * scale;
        let lobes = [
            (Vec3::new(0.0, 0.48, 0.0), Vec3::new(0.96, 0.78, 0.92)),
            (Vec3::new(-0.56, 0.08, 0.18), Vec3::new(0.76, 0.62, 0.74)),
            (Vec3::new(0.58, 0.12, 0.14), Vec3::new(0.74, 0.60, 0.72)),
            (Vec3::new(-0.18, 0.15, -0.52), Vec3::new(0.78, 0.64, 0.72)),
            (Vec3::new(0.22, 0.04, 0.52), Vec3::new(0.70, 0.56, 0.68)),
        ];
        for (li, (off, rad)) in lobes.iter().enumerate() {
            tree_canopies.push_foliage_lobe(
                Vec3::new(x, crown_y, z) + *off * scale,
                *rad * scale,
                6,
                9,
                c_bot,
                c_mid,
                c_top,
                tx * 3.7 + tz * 1.9 + li as f32 * 2.1,
            );
        }
    }

    // =========================================================================
    // 7. ABUNDANT SWAYING MEADOW GRASS BLADES & WILDFLOWERS (1 batched draw call!)
    // =========================================================================
    let tufts_per_tile = profile.meadow_tufts_per_tile();
    for ty in -4..(FARM_H as i32 + 4) {
        for tx in -4..(FARM_W as i32 + 4) {
            let in_bounds = tx >= 0 && ty >= 0 && tx < FARM_W as i32 && ty < FARM_H as i32;
            if in_bounds {
                let t = game.get_tile(MapId::Farm, tx, ty);
                let plot = game.farm_plots[ty as usize * FARM_W + tx as usize];
                // Don't place permanent meadow grass on roads, water, buildings, or pre-tilled beds!
                // Also leave prime central crop-field area (x 9..24, y 8..14) lightly trimmed so newly tilled soil stays clean!
                if (t != 0 && t != 19) || plot.tilled {
                    continue;
                }
                if (9..=23).contains(&tx) && (8..=14).contains(&ty) && t != 19 {
                    continue;
                }
            }

            let count = if in_bounds && game.get_tile(MapId::Farm, tx, ty) == 19 {
                tufts_per_tile * 3 + 4
            } else if in_bounds {
                tufts_per_tile
            } else {
                1
            };

            for k in 0..count {
                let s1 = hash2(tx as f32 * 13.7 + k as f32 * 7.1, ty as f32 * 9.3);
                let s2 = hash2(ty as f32 * 17.3 + k as f32 * 5.9, tx as f32 * 11.1);
                if s1 > 0.62 && (!in_bounds || game.get_tile(MapId::Farm, tx, ty) != 19) {
                    continue;
                }
                let gx = tx as f32 + 0.12 + s1 * 0.76;
                let gz = ty as f32 + 0.12 + s2 * 0.76;
                let gy = terrain_height_at(gx, gz);
                if gy < -0.05 {
                    continue;
                }

                // 3 crossed curved grass blades per tuft
                let h = 0.24 + s2 * 0.22;
                let bot_c = srgb_lin(0.11, 0.36, 0.12);
                let top_c = srgb_lin(0.36 + s1 * 0.14, 0.72, 0.20);
                for b in 0..3 {
                    let ang = s1 * TAU + b as f32 * (TAU / 3.0);
                    let dx = ang.cos() * 0.055;
                    let dz = ang.sin() * 0.055;
                    let lean_x = (ang + 0.7).cos() * 0.09;
                    let lean_z = (ang + 0.7).sin() * 0.09;
                    let p0 = Vec3::new(gx - dx, gy, gz - dz);
                    let p1 = Vec3::new(gx + dx, gy, gz + dz);
                    let tip = Vec3::new(gx + lean_x, gy + h, gz + lean_z);

                    let idx = meadow_foliage.positions.len() as u32;
                    let n = [0.0, 0.92, 0.38];
                    meadow_foliage
                        .positions
                        .extend_from_slice(&[p0.to_array(), p1.to_array(), tip.to_array()]);
                    meadow_foliage.normals.extend_from_slice(&[n, n, n]);
                    meadow_foliage
                        .uvs
                        .extend_from_slice(&[[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]]);
                    meadow_foliage
                        .colors
                        .extend_from_slice(&[bot_c, bot_c, top_c]);
                    meadow_foliage
                        .indices
                        .extend_from_slice(&[idx, idx + 1, idx + 2]);
                }

                // Scatter cheerful wildflowers (daisy white, buttercup gold, blush pink, periwinkle)
                let is_flower_tile = in_bounds && game.get_tile(MapId::Farm, tx, ty) == 19;
                if is_flower_tile || (s1 * 100.0) as u32 % 5 == 0 {
                    let petal_col = match (tx.unsigned_abs() + ty.unsigned_abs() + k) % 4 {
                        0 => srgb_lin(1.00, 0.96, 0.88), // Warm daisy white
                        1 => srgb_lin(1.00, 0.82, 0.24), // Sunlit buttercup
                        2 => srgb_lin(0.98, 0.58, 0.72), // Blush cosmos
                        _ => srgb_lin(0.68, 0.72, 0.98), // Valley periwinkle
                    };
                    let fc = Vec3::new(gx, gy + h + 0.03, gz);
                    let r = 0.065;
                    meadow_foliage.push_quad_with_normal(
                        fc + Vec3::new(-r, 0.01, -r),
                        fc + Vec3::new(r, 0.01, -r),
                        fc + Vec3::new(r, 0.02, r),
                        fc + Vec3::new(-r, 0.02, r),
                        Vec3::Y,
                        petal_col,
                    );
                }
            }
        }
    }

    // Spawn each batched architectural/botanical group as a single entity!
    let batches = [
        ("HomesteadPlaster", plaster, shared.plaster_cream.clone()),
        ("HomesteadWalnut", walnut, shared.timber_walnut.clone()),
        ("HomesteadOak", oak, shared.timber_oak.clone()),
        ("HomesteadRoof", roof, shared.roof_terracotta.clone()),
        ("BarnRedWalls", barn_red, shared.barn_red.clone()),
        ("CoopSageWalls", coop_sage, shared.coop_sage.clone()),
        ("HomesteadStone", stone, shared.stone_warm.clone()),
        ("ChimneyBrick", brick, shared.brick_chimney.clone()),
        ("HomesteadIron", iron, shared.iron_dark.clone()),
        ("WindowGlowPanes", win_glow, shared.window_glow.clone()),
        ("LanternGlass", lantern_glass, shared.lantern_glow.clone()),
        ("TreeTrunks", tree_trunks, shared.timber_walnut.clone()),
    ];
    for (name, builder, mat) in batches {
        if !builder.is_empty() {
            commands.spawn((
                Name::new(name),
                Mesh3d(meshes.add(builder.into_mesh())),
                MeshMaterial3d(mat),
                Transform::IDENTITY,
            ));
        }
    }

    if !tree_canopies.is_empty() {
        commands.spawn((
            Name::new("TreeCanopiesWind"),
            Mesh3d(meshes.add(tree_canopies.into_mesh())),
            MeshMaterial3d(shared.tree_canopy_wind.clone()),
            Transform::IDENTITY,
        ));
    }
    if !meadow_foliage.is_empty() {
        commands.spawn((
            Name::new("MeadowFoliageWind"),
            Mesh3d(meshes.add(meadow_foliage.into_mesh())),
            MeshMaterial3d(shared.meadow_foliage_wind.clone()),
            Transform::IDENTITY,
        ));
    }
}

/// Builds a bottom-pivoted (`y = 0.0`) sprite quad with a gentle `-6°` lean and orthographic
/// foreshortening compensation (`1.0 / cos(34°)`), preserving 1:1 square pixel-art proportions
/// without ever clipping into adjacent vertical walls or fences!
pub fn build_grounded_sprite_quad(width: f32, visual_height: f32) -> Mesh {
    let lean_rad = -6.0_f32.to_radians();
    // Compensate vertical height for 40° camera pitch (-6° sprite lean -> 34° angle to view ray)
    let world_h = visual_height / 34.0_f32.to_radians().cos();
    let top_y = world_h * lean_rad.cos();
    let top_z = world_h * lean_rad.sin();
    let hw = width * 0.5;

    let mut mb = MeshBuilder::default();
    // Point normal slightly upward + toward camera so sprites receive soft natural sunlight & sky fill evenly!
    let sprite_normal = Vec3::new(0.0, 0.58, 0.81).normalize();
    mb.push_quad_with_normal(
        Vec3::new(-hw, 0.0, 0.0),
        Vec3::new(hw, 0.0, 0.0),
        Vec3::new(hw, top_y, top_z),
        Vec3::new(-hw, top_y, top_z),
        sprite_normal,
        [1.0, 1.0, 1.0, 1.0],
    );
    mb.into_mesh()
}

/// Builds a flat ground contact-shadow ellipse (`y = 0.015`) anchoring characters/animals/crops to the soil.
pub fn build_contact_shadow_disc(rx: f32, rz: f32) -> Mesh {
    let segs = 16usize;
    let mut positions = vec![[0.0, 0.014, 0.0]];
    let mut normals = vec![[0.0, 1.0, 0.0]];
    let mut uvs = vec![[0.5, 0.5]];
    let mut colors = vec![[1.0, 1.0, 1.0, 1.0]];
    let mut indices = Vec::with_capacity(segs * 3);

    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * TAU;
        positions.push([a.cos() * rx, 0.014, a.sin() * rz]);
        normals.push([0.0, 1.0, 0.0]);
        uvs.push([0.5 + a.cos() * 0.5, 0.5 + a.sin() * 0.5]);
        colors.push([1.0, 1.0, 1.0, 0.0]);
    }
    for i in 1..=segs as u32 {
        indices.extend_from_slice(&[0, i + 1, i]);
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

/// Builds a crisp 3D corner-bracket tile selector reticle hovering right above `y = 0.02`.
pub fn build_tile_selector_mesh() -> Mesh {
    let mut mb = MeshBuilder::default();
    let y = 0.024;
    let w = 0.065;
    let arm = 0.28;
    let col = [1.0, 1.0, 1.0, 1.0];

    // 4 L-shaped corners inside [0.03..0.97] x [0.03..0.97]
    for &(cx, sx) in &[(0.03f32, 1.0f32), (0.97f32, -1.0f32)] {
        for &(cz, sz) in &[(0.03f32, 1.0f32), (0.97f32, -1.0f32)] {
            let x_a = cx.min(cx + sx * arm);
            let x_b = cx.max(cx + sx * arm);
            let z_w0 = cz.min(cz + sz * w);
            let z_w1 = cz.max(cz + sz * w);
            mb.push_quad_with_normal(
                Vec3::new(x_a, y, z_w1),
                Vec3::new(x_b, y, z_w1),
                Vec3::new(x_b, y, z_w0),
                Vec3::new(x_a, y, z_w0),
                Vec3::Y,
                col,
            );

            let x_w0 = cx.min(cx + sx * w);
            let x_w1 = cx.max(cx + sx * w);
            let z_a = cz.min(cz + sz * arm);
            let z_b = cz.max(cz + sz * arm);
            mb.push_quad_with_normal(
                Vec3::new(x_w0, y, z_b),
                Vec3::new(x_w1, y, z_b),
                Vec3::new(x_w1, y, z_a),
                Vec3::new(x_w0, y, z_a),
                Vec3::Y,
                col,
            );
        }
    }
    mb.into_mesh()
}
