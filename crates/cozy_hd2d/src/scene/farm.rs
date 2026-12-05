//! Fazenda Vale Verde: the original Cozy HD-2D homestead (by the experiment), now one scene among
//! eleven. The farmhouse roof follows `house_style`, renovations follow `house_level`, and the
//! ground, pond and relief come from the shared tile-derived terrain.

use bevy::prelude::*;
use fazendinha_wasm::{
    types::{MapId, Season},
    world::{Game, FARM_H, FARM_W},
};
use fazendinha_wasm::tiles;

use super::{
    ground::{build_terrain_mesh, build_water_mesh, HeightField},
    kit::{c, grow_pine, grow_tree, push_boulder, push_bush, push_meadow_tile, push_shore, push_window_box, Kit, WHITE},
    Batches, BuildCtx, LightingKind, Occluder, SceneBuild, SceneKey, SceneMat,
};
use crate::{
    materials::create_terrain_material,
    meshes::{srgb_lin, MeshBuilder},
};

pub fn build(ctx: &mut BuildCtx, game: &Game, key: SceneKey) -> SceneBuild {
    let shared = ctx.shared;
    let profile = ctx.profile;
    let _ = profile;
    let mut out = SceneBuild::new(key, Vec2::new(FARM_W as f32, FARM_H as f32), LightingKind::Outdoor);
    let field = HeightField::new(game, MapId::Farm);
    let (terrain, splat) = create_terrain_material(ctx.images, ctx.terrain_mats, game, MapId::Farm);
    out.splat = Some(splat);
    out.push("FarmTerrain", ctx.meshes.add(build_terrain_mesh(&field, 14.0)), SceneMat::Terrain(terrain), false);
    if let Some(water) = build_water_mesh(&field, 0) {
        out.push("SpringPondWater", ctx.meshes.add(water), SceneMat::Water(shared.water.clone()), false);
    }
    out.smoke_vents.push(Vec3::new(4.84, 5.48, 4.65));
    for home in [
        Vec3::new(6.5, 0.6, 24.5), Vec3::new(8.8, 0.7, 26.2), Vec3::new(10.4, 0.8, 14.5),
        Vec3::new(12.5, 0.7, 9.8), Vec3::new(15.2, 0.9, 10.4), Vec3::new(18.5, 0.8, 7.2),
        Vec3::new(22.0, 0.9, 8.5), Vec3::new(7.5, 0.7, 8.8), Vec3::new(29.5, 0.8, 9.5),
        Vec3::new(35.0, 0.7, 10.0), Vec3::new(40.2, 0.8, 14.8), Vec3::new(5.2, 0.8, 19.5),
    ] {
        out.drifters.push(home);
    }
    // Tall shapes that can hide the player (silhouette is drawn through them).
    for (min, max) in [
        (Vec3::new(4.5, 0.0, 2.6), Vec3::new(11.4, 5.1, 7.4)),
        (Vec3::new(26.7, 0.0, 1.7), Vec3::new(33.3, 4.8, 6.2)),
        (Vec3::new(33.8, 0.0, 2.0), Vec3::new(39.2, 3.6, 6.1)),
    ] {
        out.occluders.push(Occluder { min, max, group: None });
    }
    for ty in 0..FARM_H as i32 {
        for tx in 0..FARM_W as i32 {
            if game.get_tile(MapId::Farm, tx, ty) == tiles::TREE {
                let c = Vec3::new(tx as f32 + 0.5, 0.0, ty as f32 + 0.5);
                out.occluders.push(Occluder { min: c - Vec3::new(1.0, 0.0, 0.9), max: c + Vec3::new(1.0, 4.0, 0.9), group: None });
            }
        }
    }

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
    // Boulders, shore reeds and fruit, flushed with the shared kit materials.
    let mut farm_kit = Kit::default();
    let mut meadow_foliage = MeshBuilder::default();
    let mut house_roof = MeshBuilder::default();
    let mut b = Batches::default();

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
    house_roof.push_shingled_gable_roof(4.65, 11.35, 2.65, 7.35, 2.52, 4.62, 7, white);
    walnut.push_beam(Vec3::new(4.60, 4.64, 5.00), Vec3::new(11.40, 4.64, 5.00), 0.14, white);
    walnut.push_beam(Vec3::new(4.66, 2.50, 7.36), Vec3::new(4.66, 4.64, 5.00), 0.12, white);
    walnut.push_beam(Vec3::new(4.66, 2.50, 2.64), Vec3::new(4.66, 4.64, 5.00), 0.12, white);
    walnut.push_beam(Vec3::new(11.34, 2.50, 7.36), Vec3::new(11.34, 4.64, 5.00), 0.12, white);
    walnut.push_beam(Vec3::new(11.34, 2.50, 2.64), Vec3::new(11.34, 4.64, 5.00), 0.12, white);

    // Cozy Front Dormer Window centered above porch (x in 7.75..9.25)
    plaster.push_box(Vec3::new(7.82, 3.05, 5.30), Vec3::new(9.18, 4.02, 6.72), white);
    house_roof.push_shingled_gable_roof(7.68, 9.32, 5.20, 6.86, 3.92, 4.52, 3, white);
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
    oak.push_box(Vec3::new(7.25, 0.0, 6.92), Vec3::new(9.75, 0.10, 7.62), white);
    stone.push_box(Vec3::new(7.92, -0.02, 7.58), Vec3::new(9.08, 0.05, 7.92), white);
    for &px in &[7.36, 9.64] {
        walnut.push_box(Vec3::new(px - 0.07, 0.10, 7.46), Vec3::new(px + 0.07, 2.18, 7.60), white);
    }
    // Side porch handrails (leaving door approach x in 7.9..9.1 wide open!)
    oak.push_box(Vec3::new(7.32, 0.88, 7.48), Vec3::new(7.92, 0.96, 7.58), white);
    oak.push_box(Vec3::new(9.08, 0.88, 7.48), Vec3::new(9.68, 0.96, 7.58), white);
    // Sloped porch awning roof
    house_roof.push_quad(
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
    out.light(Vec3::new(8.5, 2.0, 8.1), Color::srgb(1.0, 0.78, 0.44), 24_000.0, 9.5, true);

    // =========================================================================
    let mut upgrades = Kit::default();
    push_house_upgrades(&mut upgrades, &mut out, game.house_level, game.season);
    upgrades.flush("HouseUpgrades", &mut b, shared, None);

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

    // Barn dressing: vertical board seams, white corner and eave trim, cross-braced side windows,
    // a wall lantern by the doors and a rooster weathervane on the ridge.
    {
        let seam = [0.62, 0.62, 0.66, 1.0];
        let mut x = 27.24;
        while x < 32.9 {
            if !(29.45..=31.55).contains(&x) {
                barn_red.push_box(Vec3::new(x - 0.018, 0.36, 5.92), Vec3::new(x + 0.018, 2.72, 5.945), seam);
            }
            x += 0.34;
        }
        let mut z = 2.3;
        while z < 5.8 {
            barn_red.push_box(Vec3::new(32.96, 0.36, z - 0.018), Vec3::new(32.985, 2.72, z + 0.018), seam);
            z += 0.34;
        }
        for &cx in &[27.04f32, 32.96] {
            plaster.push_box(Vec3::new(cx - 0.08, 0.34, 5.84), Vec3::new(cx + 0.08, 2.78, 6.0), white);
        }
        plaster.push_box(Vec3::new(26.98, 2.66, 5.9), Vec3::new(33.02, 2.78, 6.0), white);
        plaster.push_box(Vec3::new(26.98, 0.34, 5.9), Vec3::new(33.02, 0.44, 5.99), white);
        for &(x0, x1) in &[(27.85f32, 28.85f32), (31.95, 32.75)] {
            win_glow.push_quad(Vec3::new(x0, 1.25, 5.95), Vec3::new(x1, 1.25, 5.95), Vec3::new(x1, 1.95, 5.95), Vec3::new(x0, 1.95, 5.95), white);
            plaster.push_box(Vec3::new(x0 - 0.07, 1.18, 5.92), Vec3::new(x1 + 0.07, 1.25, 6.03), white);
            plaster.push_box(Vec3::new(x0 - 0.07, 1.95, 5.92), Vec3::new(x1 + 0.07, 2.02, 6.03), white);
            plaster.push_box(Vec3::new(x0 - 0.07, 1.25, 5.92), Vec3::new(x0, 1.95, 6.03), white);
            plaster.push_box(Vec3::new(x1, 1.25, 5.92), Vec3::new(x1 + 0.07, 1.95, 6.03), white);
            plaster.push_beam(Vec3::new(x0, 1.27, 6.0), Vec3::new(x1, 1.93, 6.0), 0.045, white);
            plaster.push_beam(Vec3::new(x1, 1.27, 6.0), Vec3::new(x0, 1.93, 6.0), 0.045, white);
            // Sill planter with a little hay.
            oak.push_box(Vec3::new(x0 - 0.05, 1.06, 5.95), Vec3::new(x1 + 0.05, 1.18, 6.16), white);
        }
        // Lantern on an iron bracket to the right of the doors.
        iron.push_beam(Vec3::new(31.62, 2.18, 5.95), Vec3::new(31.62, 2.18, 6.16), 0.04, white);
        iron.push_box(Vec3::new(31.55, 2.18, 6.10), Vec3::new(31.69, 2.24, 6.24), white);
        lantern_glass.push_box(Vec3::new(31.57, 1.98, 6.12), Vec3::new(31.67, 2.17, 6.22), white);
        iron.push_box(Vec3::new(31.55, 1.94, 6.10), Vec3::new(31.69, 1.98, 6.24), white);
        // Weathervane.
        let ridge = Vec3::new(31.8, 4.72, 3.99);
        iron.push_beam(ridge, ridge + Vec3::Y * 0.78, 0.045, white);
        iron.push_beam(ridge + Vec3::new(-0.28, 0.48, 0.0), ridge + Vec3::new(0.28, 0.48, 0.0), 0.03, white);
        iron.push_beam(ridge + Vec3::new(0.0, 0.48, -0.22), ridge + Vec3::new(0.0, 0.48, 0.22), 0.03, white);
        iron.push_box(ridge + Vec3::new(-0.14, 0.64, -0.025), ridge + Vec3::new(0.16, 0.80, 0.025), white);
        iron.push_box(ridge + Vec3::new(0.08, 0.78, -0.025), ridge + Vec3::new(0.18, 0.9, 0.025), white);
        iron.push_box(ridge + Vec3::new(-0.22, 0.70, -0.02), ridge + Vec3::new(-0.12, 0.86, 0.02), white);
    }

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

    // Coop dressing: horizontal clapboard lines, cream trim around door and windows, a nest-box
    // bump on the east wall, ramp slats and a small egg sign above the door.
    {
        let seam = [0.70, 0.74, 0.70, 1.0];
        let mut y = 0.62;
        while y < 2.1 {
            coop_sage.push_box(Vec3::new(34.04, y - 0.016, 5.88), Vec3::new(38.96, y + 0.016, 5.905), seam);
            y += 0.28;
        }
        for &cx in &[34.04f32, 38.96] {
            plaster.push_box(Vec3::new(cx - 0.07, 0.30, 5.82), Vec3::new(cx + 0.07, 2.18, 5.96), white);
        }
        plaster.push_box(Vec3::new(36.04, 0.30, 5.86), Vec3::new(36.12, 1.66, 5.99), white);
        plaster.push_box(Vec3::new(36.88, 0.30, 5.86), Vec3::new(36.96, 1.66, 5.99), white);
        plaster.push_box(Vec3::new(36.04, 1.58, 5.86), Vec3::new(36.96, 1.66, 5.99), white);
        for &(x0, x1) in &[(34.72f32, 35.48f32), (37.52, 38.28)] {
            plaster.push_box(Vec3::new(x0 - 0.06, 0.98, 5.86), Vec3::new(x1 + 0.06, 1.05, 6.0), white);
            plaster.push_box(Vec3::new(x0 - 0.06, 1.68, 5.86), Vec3::new(x1 + 0.06, 1.75, 6.0), white);
            plaster.push_box(Vec3::new(x0 - 0.06, 1.05, 5.86), Vec3::new(x0, 1.68, 6.0), white);
            plaster.push_box(Vec3::new(x1, 1.05, 5.86), Vec3::new(x1 + 0.06, 1.68, 6.0), white);
            plaster.push_box(Vec3::new((x0 + x1) * 0.5 - 0.025, 1.05, 5.9), Vec3::new((x0 + x1) * 0.5 + 0.025, 1.68, 5.97), white);
        }
        push_window_box(&mut farm_kit, 35.1, 5.9, 0.98, 0.9, game.season);
        push_window_box(&mut farm_kit, 37.9, 5.9, 0.98, 0.9, game.season);
        // Nest boxes with a small lid on the east wall.
        coop_sage.push_box(Vec3::new(38.96, 0.62, 3.2), Vec3::new(39.32, 1.22, 4.9), white);
        roof.push_quad(Vec3::new(38.96, 1.40, 3.12), Vec3::new(38.96, 1.40, 4.98), Vec3::new(39.42, 1.18, 4.98), Vec3::new(39.42, 1.18, 3.12), white);
        // Ramp slats.
        for k in 0..4 {
            let t = (k as f32 + 0.5) / 4.0;
            let p = Vec3::new(36.22, 0.02 + 0.30 * t, 6.38 - 0.48 * t) + Vec3::Y * 0.02;
            walnut.push_box(p + Vec3::new(0.0, 0.0, -0.025), p + Vec3::new(0.56, 0.035, 0.025), white);
        }
        // Egg sign.
        oak.push_box(Vec3::new(36.08, 1.74, 5.9), Vec3::new(36.92, 2.02, 5.98), white);
        farm_kit.solid.push_foliage_lobe(Vec3::new(36.5, 1.88, 5.99), Vec3::new(0.07, 0.09, 0.02), 3, 8, c(0.86, 0.80, 0.68), c(0.98, 0.95, 0.86), c(1.0, 1.0, 0.96), 1.0);
    }

    // Feed Troughs inside NE pasture (tiles (28,6), (32,6), (38,6))
    for &tx in &[28.0f32, 32.0, 38.0] {
        oak.push_box(
            Vec3::new(tx + 0.10, 0.0, 6.22),
            Vec3::new(tx + 0.90, 0.44, 6.78),
            white,
        );
        // Golden hay fill
        oak.push_box(
            Vec3::new(tx + 0.16, 0.36, 6.22 + 0.06),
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

            if t == tiles::FENCE {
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
                if east == tiles::FENCE || east == tiles::WALL {
                    for &ry in &[0.32f32, 0.66f32] {
                        oak.push_box(
                            Vec3::new(cx, ry - 0.045, cz - 0.035),
                            Vec3::new(cx + 1.0, ry + 0.045, cz + 0.035),
                            srgb_lin(0.95, 0.92, 0.88),
                        );
                    }
                }
                let south = game.get_tile(MapId::Farm, tx, ty + 1);
                if south == tiles::FENCE || south == tiles::WALL {
                    for &ry in &[0.32f32, 0.66f32] {
                        oak.push_box(
                            Vec3::new(cx - 0.035, ry - 0.045, cz),
                            Vec3::new(cx + 0.035, ry + 0.045, cz + 1.0),
                            srgb_lin(0.95, 0.92, 0.88),
                        );
                    }
                }
            } else if t == tiles::STREETLAMP {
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
                out.light(Vec3::new(cx, 1.85, cz + 0.35), Color::srgb(1.0, 0.80, 0.46), 18_500.0, 8.5, true);
            } else if t == tiles::BENCH {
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
            } else if t == tiles::HAY_BALE {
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
            } else if t == tiles::BERRY_BUSH {
                let mut bush = Kit::default();
                push_bush(&mut bush, cx, cz, game.season);
                bush.flush("FarmBushes", &mut b, shared, None);
            } else if t == tiles::LOG_PILE {
                push_boulder(&mut farm_kit, cx, cz, 1.0, game.season);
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
    // (x, z, blossom, pine): every third edge tree is an evergreen pine, so the woods around the
    // farm keep some green under the winter snow while the broadleaf trees stand bare.
    let mut tree_coords: Vec<(f32, f32, bool, bool)> = Vec::new();
    for ty in 0..FARM_H as i32 {
        for tx in 0..FARM_W as i32 {
            if game.get_tile(MapId::Farm, tx, ty) == tiles::TREE {
                // Thin border trees slightly to natural staggered rhythm while keeping all interior trees!
                let is_border =
                    tx == 0 || ty == 0 || tx == FARM_W as i32 - 1 || ty == FARM_H as i32 - 1;
                if is_border && ((tx + ty * 3) % 2 != 0) {
                    continue;
                }
                let is_pine = is_border && (tx * 5 + ty * 7) % 3 == 0;
                let is_blossom = !is_pine && (tx * 7 + ty * 13) % 9 == 0;
                tree_coords.push((tx as f32 + 0.5, ty as f32 + 0.5, is_blossom, is_pine));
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
        tree_coords.push((hx, hz, blossom, false));
    }

    for (tx, tz, is_blossom, is_pine) in tree_coords {
        let base_y = field.height(tx, tz);
        if is_pine {
            grow_pine(&mut tree_trunks, &mut tree_canopies, tx, tz, base_y, game.season);
            continue;
        }
        grow_tree(&mut tree_trunks, &mut tree_canopies, &mut farm_kit.gloss, tx, tz, base_y, game.season, tx * 3.7 + tz * 1.9, is_blossom);
    }
    // Reeds, cattails and pebbles around the pond and the river banks.
    push_shore(&mut farm_kit, &field, game, MapId::Farm, game.season);

    // =========================================================================
    // 7. MEADOW GRASS beyond the fence line (in-bounds grass is rebuilt per chunk by
    //    `actors::sync_meadow_chunks` so tilled soil and decorations never show blades).
    // =========================================================================
    for ty in -4..(FARM_H as i32 + 4) {
        for tx in -4..(FARM_W as i32 + 4) {
            let in_bounds = tx >= 0 && ty >= 0 && tx < FARM_W as i32 && ty < FARM_H as i32;
            if !in_bounds {
                push_meadow_tile(&mut meadow_foliage, game, MapId::Farm, &field, tx, ty, 1, game.season);
            }
        }
    }

    // Spawn each batched architectural/botanical group as a single entity!
    let house_roof_mat = match game.house_style {
        1 => shared.roof_blue.clone(),
        2 => shared.roof_rose.clone(),
        _ => shared.roof_terracotta.clone(),
    };
    let batches = [
        ("HomesteadPlaster", plaster, shared.plaster_cream.clone()),
        ("HomesteadWalnut", walnut, shared.timber_walnut.clone()),
        ("HomesteadOak", oak, shared.timber_oak.clone()),
        ("HomesteadRoof", roof, shared.roof_terracotta.clone()),
        ("FarmhouseRoof", house_roof, house_roof_mat),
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
            let glow = name == "WindowGlowPanes" || name == "LanternGlass";
            out.push(name, ctx.meshes.add(builder.into_mesh()), SceneMat::Std(mat), !glow);
        }
    }
    if !tree_canopies.is_empty() {
        out.push("TreeCanopiesWind", ctx.meshes.add(tree_canopies.into_mesh()), SceneMat::Wind(shared.tree_canopy_wind.clone()), true);
    }
    if !meadow_foliage.is_empty() {
        out.push("MeadowFoliageWind", ctx.meshes.add(meadow_foliage.into_mesh()), SceneMat::Wind(shared.meadow_foliage_wind.clone()), false);
    }
    farm_kit.flush("FarmDressing", &mut b, shared, None);
    b.finish(ctx.meshes, &mut out);
    out
}

/// Renovations of the farmhouse (`house_level`): level 1 adds porch lanterns, hanging baskets
/// and flowering planters; level 2 adds two lit side dormers with gilded trim, a weathervane and
/// a broad flagstone doorstep.
fn push_house_upgrades(kit: &mut Kit, out: &mut SceneBuild, level: u8, season: Season) {
    if level >= 1 {
        for px in [7.36f32, 9.64] {
            let p = Vec3::new(px, 1.72, 7.74);
            kit.gloss.push_beam(Vec3::new(px, 1.98, 7.6), Vec3::new(px, 1.98, 7.76), 0.03, c(0.18, 0.18, 0.2));
            kit.lantern.push_box(p - Vec3::new(0.09, 0.13, 0.09), p + Vec3::new(0.09, 0.13, 0.09), WHITE);
            kit.gloss.push_box(p + Vec3::new(-0.11, 0.13, -0.11), p + Vec3::new(0.11, 0.17, 0.11), c(0.18, 0.18, 0.2));
            out.light(p + Vec3::Z * 0.25, Color::srgb(1.0, 0.80, 0.46), 6_500.0, 5.0, true);
        }
        for px in [6.1f32, 10.9] {
            // Hanging basket under the eaves.
            let p = Vec3::new(px, 2.05, 7.45);
            kit.gloss.push_beam(p + Vec3::Y * 0.4, p, 0.012, c(0.3, 0.3, 0.3));
            push_window_box(kit, px, 7.32, 2.02, 0.34, season);
        }
        for px in [5.55f32, 11.45] {
            // Terracotta planters at the front corners.
            kit.solid.push_tapered_cylinder(Vec3::new(px, 0.0, 7.35), 0.42, 0.22, 0.28, 10, c(0.70, 0.36, 0.22), c(0.82, 0.48, 0.30));
            push_window_box(kit, px, 7.24, 0.5, 0.42, season);
        }
    }
    if level >= 2 {
        for (x0, x1) in [(5.55f32, 6.85f32), (9.55, 10.85)] {
            let xm = (x0 + x1) * 0.5;
            kit.solid.push_box(Vec3::new(x0, 2.9, 5.6), Vec3::new(x1, 3.86, 6.66), c(0.98, 0.94, 0.86));
            kit.solid.push_shingled_gable_roof(x0 - 0.12, x1 + 0.12, 5.5, 6.82, 3.78, 4.32, 3, c(0.82, 0.70, 0.40));
            kit.solid.push_box(Vec3::new(x0 + 0.12, 3.06, 6.64), Vec3::new(x1 - 0.12, 3.7, 6.7), c(0.40, 0.26, 0.16));
            kit.window.push_quad(Vec3::new(x0 + 0.2, 3.12, 6.71), Vec3::new(x1 - 0.2, 3.12, 6.71), Vec3::new(x1 - 0.2, 3.64, 6.71), Vec3::new(x0 + 0.2, 3.64, 6.71), WHITE);
            kit.solid.push_box(Vec3::new(xm - 0.02, 3.12, 6.7), Vec3::new(xm + 0.02, 3.64, 6.73), c(0.40, 0.26, 0.16));
            kit.gloss.push_box(Vec3::new(x0 - 0.06, 3.82, 6.62), Vec3::new(x1 + 0.06, 3.9, 6.86), c(0.94, 0.78, 0.36));
        }
        // Weathervane on the ridge.
        kit.gloss.push_beam(Vec3::new(10.4, 4.66, 5.0), Vec3::new(10.4, 5.5, 5.0), 0.03, c(0.2, 0.2, 0.22));
        kit.gloss.push_box(Vec3::new(10.1, 5.36, 4.97), Vec3::new(10.7, 5.44, 5.03), c(0.94, 0.78, 0.36));
        kit.gloss.push_box(Vec3::new(10.55, 5.3, 4.95), Vec3::new(10.75, 5.5, 5.05), c(0.94, 0.78, 0.36));
        // Broad flagstone doorstep (flush with the path).
        for (i, x) in [7.6f32, 8.2, 8.8].into_iter().enumerate() {
            kit.solid.push_box(Vec3::new(x, -0.02, 7.94), Vec3::new(x + 0.56, 0.03, 8.5), shade3(i));
        }
    }
}

fn shade3(i: usize) -> [f32; 4] {
    [c(0.80, 0.76, 0.70), c(0.74, 0.71, 0.66), c(0.84, 0.80, 0.74)][i % 3]
}
