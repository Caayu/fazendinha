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

pub fn srgb_lin(r: f32, g: f32, b: f32) -> [f32; 4] {
    Color::srgb(r, g, b).to_linear().to_f32_array()
}

pub fn hash2(x: f32, z: f32) -> f32 {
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

    /// A foliage puff that belongs to a larger tree crown. Each vertex blends the puff's own
    /// roundness with the crown's overall volume (`crown_center`, `crown_radii`), for both its
    /// normal and its colour gradient, so the puffs light and shade as one soft canopy with
    /// gentle clumps instead of a pile of separate, faceted balls. Same vertex count as
    /// [`Self::push_foliage_lobe`].
    #[allow(clippy::too_many_arguments)]
    pub fn push_crown_puff(
        &mut self,
        center: Vec3,
        radii: Vec3,
        rings: usize,
        sectors: usize,
        crown_center: Vec3,
        crown_radii: Vec3,
        cols: ([f32; 4], [f32; 4], [f32; 4]),
        seed: f32,
    ) {
        const VOLUME: f32 = 0.68;
        let (bottom_col, mid_col, top_col) = cols;
        let grad = |h: f32| -> [f32; 4] {
            let (a, b, k) = if h > 0.5 { (mid_col, top_col, (h - 0.5) * 2.0) } else { (bottom_col, mid_col, h * 2.0) };
            [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k, 1.0]
        };
        let start = self.positions.len() as u32;
        for r in 0..=rings {
            let v = r as f32 / rings as f32;
            let phi = v * PI;
            let (sin_p, cos_p) = phi.sin_cos();
            for s in 0..=sectors {
                let u = s as f32 / sectors as f32;
                let theta = u * TAU;
                let (sin_t, cos_t) = theta.sin_cos();
                let unit = Vec3::new(sin_p * cos_t, cos_p, sin_p * sin_t);
                let lobe_bump = 1.0 + 0.09 * (theta * 3.0 + seed).sin() * sin_p + 0.05 * (phi * 4.0 + seed * 1.7).cos();
                let pos = center + unit * radii * lobe_bump;
                // Position inside the whole crown, in -1..1 per axis.
                let rel = (pos - crown_center) / crown_radii;
                // Ellipsoid normal of the crown at this point.
                let crown_n = (rel / crown_radii).normalize_or_zero();
                let n = (unit * (1.0 - VOLUME) + crown_n * VOLUME + Vec3::Y * 0.22).normalize_or_zero();
                // Colour: mostly by height in the crown, a little by height in the puff.
                let h_puff = cos_p * 0.5 + 0.5;
                let h_crown = (rel.y * 0.5 + 0.5).clamp(0.0, 1.0);
                let h = (h_puff * 0.35 + h_crown * 0.65).clamp(0.0, 1.0);
                self.positions.push(pos.to_array());
                self.normals.push(n.to_array());
                self.uvs.push([u, v]);
                self.colors.push(grad(h));
            }
        }
        let stride = (sectors + 1) as u32;
        for r in 0..rings as u32 {
            for s in 0..sectors as u32 {
                let i0 = start + r * stride + s;
                let i1 = i0 + 1;
                let i2 = i0 + stride;
                let i3 = i2 + 1;
                self.indices.extend_from_slice(&[i0, i1, i2, i1, i3, i2]);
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

/// Sprite lean and the screen-height compensation shared by every upright sprite.
pub const SPRITE_LEAN_DEG: f32 = -6.0;
pub const SPRITE_COMP_DEG: f32 = 34.0;

/// A grounded sprite quad whose bottom `apron_visual` (in screen units) folds forward onto the
/// ground: rows below the feet line lie flat in front of the character, so a tool striking the
/// tile ahead (front view) lands on that tile instead of sinking under the terrain.
/// The texture's upper `upright_visual / (upright_visual + apron_visual)` maps to the upright part.
pub fn build_folded_sprite_quad(width: f32, upright_visual: f32, apron_visual: f32) -> Mesh {
    let lean = SPRITE_LEAN_DEG.to_radians();
    let world_h = upright_visual / SPRITE_COMP_DEG.to_radians().cos();
    let top_y = world_h * lean.cos();
    let top_z = world_h * lean.sin();
    // Ground length that shows the apron at the same pixel size on screen (40° camera pitch).
    let apron_len = apron_visual / 40.0_f32.to_radians().sin();
    let v_split = upright_visual / (upright_visual + apron_visual);
    let hw = width * 0.5;
    let n = Vec3::new(0.0, 0.58, 0.81).normalize().to_array();
    let mut mb = MeshBuilder::default();
    let y_apron = 0.022;
    mb.positions.extend_from_slice(&[
        [-hw, 0.0, 0.0],
        [hw, 0.0, 0.0],
        [hw, top_y, top_z],
        [-hw, top_y, top_z],
        [-hw, y_apron, apron_len],
        [hw, y_apron, apron_len],
        [hw, y_apron, 0.0],
        [-hw, y_apron, 0.0],
    ]);
    mb.normals.extend_from_slice(&[n; 8]);
    mb.uvs.extend_from_slice(&[[0.0, v_split], [1.0, v_split], [1.0, 0.0], [0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, v_split], [0.0, v_split]]);
    mb.colors.extend_from_slice(&[[1.0, 1.0, 1.0, 1.0]; 8]);
    mb.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
    mb.into_mesh()
}

/// World offset (from the sprite's ground anchor) of a point of an upright sprite drawn at
/// `px` world units per pixel: `sx` pixels right of the centre, `above` pixels above the feet line.
pub fn upright_sprite_offset(sx: f32, above: f32, px: f32) -> Vec3 {
    let lean = SPRITE_LEAN_DEG.to_radians();
    let h = above * px / SPRITE_COMP_DEG.to_radians().cos();
    Vec3::new(sx * px, h * lean.cos(), h * lean.sin())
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
