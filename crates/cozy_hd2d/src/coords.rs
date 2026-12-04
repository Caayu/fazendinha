//! Single source of truth for converting between simulation space and the 3D world.
//!
//! Simulation: pixels, `TILE = 16` per tile, `x` east, `y` south; actors stand on `(x, y)`.
//! World: `1.0` unit per tile, `X = x / 16`, `Z = y / 16`, walkable ground at `Y = 0`.
//! Tile `(tx, ty)` covers `[tx, tx + 1] x [ty, ty + 1]` on the `XZ` plane.

use bevy::prelude::*;
use fazendinha_wasm::types::TILE;

pub const T: f32 = TILE as f32;

/// World position (on the ground) of a simulation pixel position.
#[inline]
pub fn sim_to_world(px: f32, py: f32) -> Vec3 {
    Vec3::new(px / T, 0.0, py / T)
}

/// Simulation pixel position of a world ground position.
#[inline]
pub fn world_to_sim(p: Vec3) -> (f32, f32) {
    (p.x * T, p.z * T)
}

/// Tile containing a world ground position (same rounding as the simulation's `>> 4`).
#[inline]
pub fn world_to_tile(p: Vec3) -> (i32, i32) {
    ((p.x * T).floor() as i32 >> 4, (p.z * T).floor() as i32 >> 4)
}

/// Tile containing a simulation pixel position.
#[inline]
#[cfg(test)]
pub fn sim_to_tile(px: f32, py: f32) -> (i32, i32) {
    ((px as i32) >> 4, (py as i32) >> 4)
}

/// Center of a tile on the ground.
#[inline]
#[cfg(test)]
pub fn tile_center(tx: i32, ty: i32) -> Vec3 {
    Vec3::new(tx as f32 + 0.5, 0.0, ty as f32 + 0.5)
}

/// Animals are stored by their sprite's top-left corner; their feet sit at `+8` pixels.
#[inline]
pub fn animal_feet(x: f32, y: f32) -> Vec3 {
    sim_to_world(x + 8.0, y + 8.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_round_trip_matches_simulation_rounding() {
        for (px, py) in [(0.0, 0.0), (15.9, 16.0), (183.2, 131.2), (703.0, 255.99)] {
            let w = sim_to_world(px, py);
            assert_eq!(world_to_tile(w), sim_to_tile(px, py));
            let (bx, by) = world_to_sim(w);
            assert!((bx - px).abs() < 1e-3 && (by - py).abs() < 1e-3);
        }
        assert_eq!(world_to_tile(tile_center(7, 3)), (7, 3));
    }
}
