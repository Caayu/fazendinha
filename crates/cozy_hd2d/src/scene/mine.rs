//! Mina da Montanha: 100 floors across four biomes (Galerias de Musgo, Veios de Âmbar, Abismo
//! Azul, Coração da Montanha). The floor, walls, lift and wall torches are static per floor;
//! rocks, ores, gems, crystals, mushrooms, chests and stairs change while mining and are rebuilt
//! by `actors::sync_mine_props` through [`push_mine_prop`].

use bevy::prelude::*;
use fazendinha_wasm::{
    mine::{MINE_H, MINE_W},
    world::Game,
};
use fazendinha_wasm::tiles;

use super::{kit::*, Batches, BuildCtx, LightingKind, Occluder, SceneBuild, SceneKey, SceneLight};
use crate::meshes::{hash2, srgb_lin};

#[derive(Clone, Copy)]
pub struct MinePalette {
    pub ground: [f32; 4],
    pub ground_hi: [f32; 4],
    pub wall: [f32; 4],
    pub wall_hi: [f32; 4],
    pub glow: [f32; 4],
    pub glow_light: Color,
}

fn hexc(v: u32) -> [f32; 4] {
    srgb_lin(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0)
}

/// Same palettes as the 2D renderer, lifted slightly so the 3D lighting keeps them readable.
pub fn mine_palette(floor: u16) -> MinePalette {
    let (g, gh, w, wh, gl, light) = match floor {
        1..=25 => (0x3E4A50, 0x5A6A62, 0x5A6266, 0x8A938C, 0x9FD47D, Color::srgb(0.62, 0.95, 0.52)),
        26..=50 => (0x50443F, 0x76605A, 0x6C5650, 0xB08468, 0xF4B967, Color::srgb(1.0, 0.74, 0.40)),
        51..=75 => (0x30455A, 0x4C6E88, 0x3E5A72, 0x7AA0B8, 0x72DDF2, Color::srgb(0.46, 0.86, 1.0)),
        _ => (0x3A3454, 0x61507C, 0x5A4A76, 0xA084BC, 0xDCA4FF, Color::srgb(0.86, 0.62, 1.0)),
    };
    MinePalette { ground: hexc(g), ground_hi: hexc(gh), wall: hexc(w), wall_hi: hexc(wh), glow: hexc(gl), glow_light: light }
}

fn wall_height(tx: i32, ty: i32) -> f32 {
    if ty == MINE_H as i32 - 1 {
        return 0.45; // south rim stays low so the bottom row is visible
    }
    if ty == 0 {
        return 2.6;
    }
    1.15 + hash2(tx as f32 * 1.3, ty as f32 * 0.7) * 0.5
}

pub fn build(ctx: &mut BuildCtx, game: &Game, key: SceneKey) -> SceneBuild {
    let pal = mine_palette(key.mine_floor);
    let mut out = SceneBuild::new(key, Vec2::new(MINE_W as f32, MINE_H as f32), LightingKind::Mine);
    let mut kit = Kit::default();
    let (w, h) = (MINE_W as i32, MINE_H as i32);
    let floor_seed = key.mine_floor as f32 * 3.7 + (key.mine_seed % 997) as f32;

    // Dark surround.
    kit.solid.push_quad_with_normal(Vec3::new(-20.0, -0.3, 40.0), Vec3::new(56.0, -0.3, 40.0), Vec3::new(56.0, -0.3, -20.0), Vec3::new(-20.0, -0.3, -20.0), Vec3::Y, c(0.03, 0.03, 0.04));

    for ty in 0..h {
        for tx in 0..w {
            let t = game.get_tile(fazendinha_wasm::types::MapId::Mine, tx, ty);
            let (x, z) = (tx as f32, ty as f32);
            if t == tiles::CAVE_WALL {
                let hh = wall_height(tx, ty);
                let n = hash2(x + floor_seed, z);
                kit.solid.push_box(Vec3::new(x - 0.03, -0.1, z - 0.03), Vec3::new(x + 1.03, hh, z + 1.03), shade(pal.wall, 0.9 + n * 0.2));
                kit.solid.push_foliage_lobe(Vec3::new(x + 0.5, hh, z + 0.5), Vec3::new(0.56, 0.22 + n * 0.12, 0.56), 4, 7, pal.wall, pal.wall_hi, shade(pal.wall_hi, 1.1), x * 2.0 + z + floor_seed);
                if n > 0.86 && ty > 0 {
                    // Glinting vein in the wall.
                    kit.ember.push_box(Vec3::new(x + 0.3, hh * 0.4, z + 1.03), Vec3::new(x + 0.5, hh * 0.4 + 0.12, z + 1.05), pal.glow);
                }
                continue;
            }
            // Floor slabs with subtle variation and pebbles.
            let n = hash2(x * 1.7 + floor_seed, z * 2.1);
            kit.solid.push_quad_with_normal(Vec3::new(x, 0.0, z + 1.0), Vec3::new(x + 1.0, 0.0, z + 1.0), Vec3::new(x + 1.0, 0.0, z), Vec3::new(x, 0.0, z), Vec3::Y, shade(pal.ground, 0.85 + n * 0.3));
            if n > 0.7 {
                let p = Vec3::new(x + 0.2 + n * 0.5, 0.0, z + 0.3 + hash2(z, x) * 0.5);
                kit.solid.push_foliage_lobe(p, Vec3::new(0.08, 0.05, 0.07), 3, 5, pal.ground, pal.ground_hi, pal.ground_hi, p.x);
            }
            if n < 0.06 {
                kit.ember.push_box(Vec3::new(x + 0.45, 0.0, z + 0.45), Vec3::new(x + 0.52, 0.03, z + 0.52), pal.glow);
            }
            if t == tiles::LIFT {
                push_lift(&mut kit, x, z, &pal);
                out.lights.push(SceneLight { pos: Vec3::new(x + 0.5, 2.0, z + 1.2), color: Color::srgb(1.0, 0.80, 0.50), intensity: 6_000.0, range: 5.0, night_only: false, shadows: false });
            }
        }
    }

    // Wall torches on wall faces that look onto open floor (deterministic per floor).
    let mut torches = 0;
    for ty in 1..h - 2 {
        for tx in 1..w - 1 {
            if torches >= 9 {
                break;
            }
            let wall = game.get_tile(fazendinha_wasm::types::MapId::Mine, tx, ty) == tiles::CAVE_WALL;
            let open_south = game.get_tile(fazendinha_wasm::types::MapId::Mine, tx, ty + 1) == tiles::CAVE_FLOOR;
            if wall && open_south && hash2(tx as f32 + floor_seed, ty as f32 * 3.3) > 0.86 {
                let p = Vec3::new(tx as f32 + 0.5, 1.0, ty as f32 + 1.05);
                kit.solid.push_box(p - Vec3::new(0.04, 0.3, 0.0), p + Vec3::new(0.04, 0.0, 0.12), c(0.36, 0.24, 0.16));
                kit.ember.push_foliage_lobe(p + Vec3::new(0.0, 0.08, 0.08), Vec3::new(0.07, 0.12, 0.07), 3, 6, c(1.0, 0.42, 0.10), c(1.0, 0.70, 0.24), c(1.0, 0.94, 0.60), p.x);
                out.lights.push(SceneLight { pos: p + Vec3::new(0.0, 0.2, 0.5), color: Color::srgb(1.0, 0.66, 0.34), intensity: 5_500.0, range: 5.5, night_only: false, shadows: false });
                torches += 1;
            }
        }
    }
    // Ambient glow lights so each biome reads by colour.
    for (gx, gz) in [(9.0f32, 7.0f32), (26.0, 7.0), (9.0, 19.0), (26.0, 19.0)] {
        out.lights.push(SceneLight { pos: Vec3::new(gx, 2.6, gz), color: pal.glow_light, intensity: 7_000.0, range: 11.0, night_only: false, shadows: false });
    }
    for i in 0..10 {
        let f = i as f32;
        out.drifters.push(Vec3::new(3.0 + (f * 3.3) % 30.0, 1.0, 3.0 + (f * 2.1) % 20.0));
    }
    // North rim can hide the player on row 1.
    out.occluders.push(Occluder { min: Vec3::new(0.0, 0.0, 0.0), max: Vec3::new(MINE_W as f32, 2.6, 1.0), group: None });

    let mut b = Batches::default();
    kit.flush("MineFloor", &mut b, ctx.shared, None);
    b.finish(ctx.meshes, &mut out);
    out
}

/// Wooden elevator cage at the floor entry (tile 47).
fn push_lift(kit: &mut Kit, x: f32, z: f32, pal: &MinePalette) {
    let wood = c(0.74, 0.60, 0.36);
    kit.solid.push_box(Vec3::new(x + 0.06, 0.0, z + 0.06), Vec3::new(x + 0.94, 0.06, z + 0.94), c(0.10, 0.10, 0.12));
    for (dx, dz) in [(0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9)] {
        kit.solid.push_box(Vec3::new(x + dx - 0.05, 0.0, z + dz - 0.05), Vec3::new(x + dx + 0.05, 2.2, z + dz + 0.05), wood);
    }
    for y in [0.9f32, 2.1] {
        kit.solid.push_box(Vec3::new(x + 0.05, y, z + 0.05), Vec3::new(x + 0.95, y + 0.08, z + 0.12), wood);
        kit.solid.push_box(Vec3::new(x + 0.05, y, z + 0.05), Vec3::new(x + 0.12, y + 0.08, z + 0.95), wood);
        kit.solid.push_box(Vec3::new(x + 0.88, y, z + 0.05), Vec3::new(x + 0.95, y + 0.08, z + 0.95), wood);
    }
    kit.gloss.push_beam(Vec3::new(x + 0.5, 2.2, z + 0.5), Vec3::new(x + 0.5, 4.0, z + 0.5), 0.03, c(0.30, 0.30, 0.32));
    kit.lantern.push_box(Vec3::new(x + 0.42, 1.75, z + 0.42), Vec3::new(x + 0.58, 1.95, z + 0.58), WHITE);
    kit.ember.push_box(Vec3::new(x + 0.3, 0.07, z + 0.92), Vec3::new(x + 0.7, 0.09, z + 0.96), pal.glow);
}

/// Dynamic mine props: rock (43), ore (44), gem (45), crystal (46), stairs (48), chest (49),
/// sealed stairs (50) and mushroom (51). `damage` cracks the rock.
pub fn push_mine_prop(kit: &mut Kit, tile: u8, tx: i32, ty: i32, damage: u8, pal: &MinePalette, floor: u16) {
    let (x, z) = (tx as f32, ty as f32);
    let (cx, cz) = (x + 0.5, z + 0.5);
    let n = hash2(x * 1.3 + floor as f32, z * 0.9);
    match tile {
        tiles::ROCK..=tiles::CRYSTAL_VEIN => {
            let s = 0.9 + n * 0.2;
            let crack = damage as f32 * 0.08;
            kit.solid.push_foliage_lobe(Vec3::new(cx, 0.26 * s - crack * 0.5, cz), Vec3::new(0.46, 0.36 - crack, 0.42) * s, 5, 8, pal.wall, pal.wall_hi, shade(pal.wall_hi, 1.12), x * 3.0 + z);
            kit.solid.push_foliage_lobe(Vec3::new(cx + 0.22, 0.14, cz + 0.18), Vec3::new(0.2, 0.16, 0.18), 4, 6, pal.wall, pal.wall_hi, pal.wall_hi, x + z * 2.0);
            let ore = match tile {
                tiles::ORE_VEIN => Some(c(0.92, 0.62, 0.36)),
                tiles::GEM_VEIN => Some(c(0.98, 0.46, 0.72)),
                tiles::CRYSTAL_VEIN => Some(c(0.46, 0.92, 0.96)),
                _ => None,
            };
            if let Some(col) = ore {
                for (ox, oy, oz) in [(-0.16, 0.42, 0.22), (0.18, 0.30, 0.3), (0.02, 0.56, 0.05)] {
                    let p = Vec3::new(cx + ox, oy * s, cz + oz);
                    if tile == tiles::CRYSTAL_VEIN {
                        kit.ember.push_tapered_cylinder(p - Vec3::Y * 0.1, 0.34, 0.08, 0.0, 5, col, WHITE);
                    } else {
                        kit.ember.push_box(p - Vec3::splat(0.07), p + Vec3::splat(0.07), col);
                    }
                }
            }
            if damage > 0 {
                kit.solid.push_box(Vec3::new(cx - 0.02, 0.1, cz + 0.36), Vec3::new(cx + 0.02, 0.4, cz + 0.4), c(0.05, 0.05, 0.06));
            }
        }
        tiles::STAIRS_OPEN | tiles::STAIRS_SEALED => {
            let open = tile == tiles::STAIRS_OPEN;
            kit.solid.push_box(Vec3::new(x + 0.04, -0.02, z + 0.04), Vec3::new(x + 0.96, 0.08, z + 0.96), if open { c(0.06, 0.06, 0.08) } else { pal.wall });
            for i in 0..3 {
                let y = 0.08 - i as f32 * 0.0;
                let z0 = z + 0.2 + i as f32 * 0.22;
                kit.solid.push_box(Vec3::new(x + 0.18 + i as f32 * 0.08, y, z0), Vec3::new(x + 0.82 - i as f32 * 0.08, y + 0.04, z0 + 0.16), if open { c(0.56, 0.52, 0.56) } else { c(0.44, 0.42, 0.45) });
            }
            let frame = if open { pal.glow } else { c(0.82, 0.52, 0.42) };
            for (a, b) in [((0.0, 0.0), (1.0, 0.06)), ((0.0, 0.94), (1.0, 1.0)), ((0.0, 0.0), (0.06, 1.0)), ((0.94, 0.0), (1.0, 1.0))] {
                let target = if open { &mut kit.ember } else { &mut kit.solid };
                target.push_box(Vec3::new(x + a.0, 0.08, z + a.1), Vec3::new(x + b.0, 0.14, z + b.1), frame);
            }
            if !open {
                kit.solid.push_box(Vec3::new(x + 0.25, 0.14, z + 0.35), Vec3::new(x + 0.75, 0.22, z + 0.6), c(0.82, 0.52, 0.42));
            }
        }
        tiles::CHEST => {
            kit.solid.push_box(Vec3::new(x + 0.14, 0.0, z + 0.28), Vec3::new(x + 0.86, 0.46, z + 0.86), c(0.66, 0.44, 0.24));
            kit.gloss.push_box(Vec3::new(x + 0.12, 0.44, z + 0.26), Vec3::new(x + 0.88, 0.62, z + 0.88), c(0.86, 0.66, 0.34));
            kit.ember.push_box(Vec3::new(x + 0.44, 0.24, z + 0.87), Vec3::new(x + 0.56, 0.5, z + 0.89), pal.glow);
            for bx in [0.2f32, 0.8] {
                kit.gloss.push_box(Vec3::new(x + bx - 0.03, 0.0, z + 0.27), Vec3::new(x + bx + 0.03, 0.63, z + 0.89), c(0.30, 0.28, 0.26));
            }
        }
        tiles::MUSHROOM => {
            for (ox, oz, s) in [(0.0f32, 0.0f32, 1.0f32), (-0.22, 0.12, 0.7), (0.2, 0.16, 0.6)] {
                let p = Vec3::new(cx + ox, 0.0, cz + oz);
                kit.solid.push_tapered_cylinder(p, 0.26 * s, 0.06 * s, 0.05 * s, 6, c(0.92, 0.90, 0.82), c(0.98, 0.96, 0.90));
                kit.ember.push_foliage_lobe(p + Vec3::Y * 0.28 * s, Vec3::new(0.2, 0.1, 0.2) * s, 4, 7, shade(pal.glow, 0.7), pal.glow, WHITE, p.x);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    //! The 100 floors, structurally and by play: every floor is generated by the core, built as
    //! an HD-2D scene, mined until its stairs open and left by walking onto them.

    use std::collections::HashSet;

    use fazendinha_wasm::{
        mine::{mine_biome, MINE_ENTRY, MINE_FLOORS, MINE_STAIRS},
        types::{MapId, ITEM_CRYSTAL, ITEM_GEM, ITEM_IRON, ITEM_ORE, ITEM_STONE},
    };

    use super::*;
    use crate::{scene::testing::Rig, ui::screens::lift_floors};

    fn tile(game: &Game, (x, y): (usize, usize)) -> u8 {
        game.mine_tiles[y * MINE_W + x]
    }

    fn count(game: &Game, item: u16) -> u32 {
        game.inv.iter().filter(|s| s.item == item).map(|s| s.count as u32).sum()
    }

    fn biome_start(floor: u16) -> u16 {
        [1, 26, 51, 76][(floor as usize - 1) / 25]
    }

    /// Floor tiles reachable on foot from where the player arrives.
    fn reachable(game: &Game) -> HashSet<(i32, i32)> {
        let start = ((game.px as i32) >> 4, (game.py as i32) >> 4);
        let mut seen = HashSet::from([start]);
        let mut queue = vec![start];
        while let Some((x, y)) = queue.pop() {
            for n in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if !game.is_solid(MapId::Mine, n.0, n.1) && seen.insert(n) {
                    queue.push(n);
                }
            }
        }
        seen
    }

    /// Mines rocks of every kind in turn (ore, gem, crystal, stone) until the sealed stairs open.
    /// Energy is refilled per swing: stamina has its own tests, this one is about the floors.
    fn mine_until_stairs(game: &mut Game) -> u32 {
        let mut swings = 0;
        while game.mine_broken < game.mine_stairs_needed() {
            let order = [44u8, 45, 46, 43];
            let first = game.mine_broken as usize % order.len();
            let target = (0..order.len()).map(|k| order[(first + k) % order.len()]).find_map(|kind| (0..MINE_W * MINE_H).find(|&i| game.mine_tiles[i] == kind)).expect("floor ran out of rocks before the stairs opened");
            game.energy = game.max_energy;
            assert!(game.mine_hit((target % MINE_W) as i32, (target / MINE_W) as i32));
            swings += 1;
            assert!(swings < 200, "floor {} never opened its stairs", game.mine_floor);
        }
        swings
    }

    /// Walks east from the tile west of the stairs, as a player would.
    fn walk_onto_stairs(game: &mut Game) {
        game.px = (MINE_STAIRS.0 as f32 - 0.5) * 16.0;
        game.py = (MINE_STAIRS.1 as f32 + 0.5) * 16.0;
        let floor = game.mine_floor;
        game.input_mask = 8;
        for _ in 0..30 {
            game.tick(0.05);
            if game.mine_floor != floor {
                break;
            }
        }
        game.input_mask = 0;
    }

    #[test]
    fn biome_palettes_follow_the_core_biome_ranges() {
        let glow: Vec<[f32; 4]> = [1, 26, 51, 76].iter().map(|&f| mine_palette(f).glow).collect();
        for a in 0..4 {
            for b in a + 1..4 {
                assert_ne!(glow[a], glow[b], "biomes {a} and {b} must not look alike");
            }
        }
        for floor in 1..=MINE_FLOORS {
            let first = biome_start(floor);
            assert_eq!(mine_biome(floor), mine_biome(first), "floor {floor}");
            assert_eq!(mine_palette(floor).glow, mine_palette(first).glow, "floor {floor} uses another biome's palette");
            assert_eq!(mine_palette(floor).ground, mine_palette(first).ground, "floor {floor}");
        }
    }

    #[test]
    fn every_floor_is_built_mined_and_descended_from_1_to_100() {
        let mut rig = Rig::new();
        let mut game = Game::new();
        assert!(!game.travel_mine(1), "the lift only works from the mountain or the mine");
        game.map = MapId::Mountain;
        assert!(!game.travel_mine(5), "floor 5 is not reached yet");
        assert!(game.travel_mine(1));

        let mut keys = HashSet::new();
        let mut per_biome = [[0u32; 5]; 4];
        let mut chests = 0;
        loop {
            let floor = game.mine_floor;
            let biome = (floor as usize - 1) / 25;
            assert_eq!(game.map, MapId::Mine);
            assert_eq!(game.mine_deepest, floor);

            // Structure: lift at the entry, sealed stairs at the far corner, a chest every 10 floors.
            assert_eq!(tile(&game, MINE_ENTRY), 47, "floor {floor}: lift");
            let walkable = reachable(&game);
            if floor < MINE_FLOORS {
                assert_eq!(tile(&game, MINE_STAIRS), 50, "floor {floor}: stairs start sealed");
                assert!(walkable.contains(&(MINE_STAIRS.0 as i32, MINE_STAIRS.1 as i32)), "floor {floor}: stairs unreachable on foot");
            } else {
                assert!((0..MINE_W * MINE_H).all(|i| !matches!(game.mine_tiles[i], 48 | 50)), "floor 100 is the bottom");
            }
            assert!(walkable.contains(&(MINE_ENTRY.0 as i32, MINE_ENTRY.1 as i32)), "floor {floor}: lift unreachable");
            let rocks = (0..MINE_W * MINE_H).filter(|&i| (43..=46).contains(&game.mine_tiles[i])).count();
            assert!(rocks >= game.mine_stairs_needed() as usize * 3, "floor {floor}: only {rocks} rocks");
            assert!(floor >= 12 || !game.mine_tiles.contains(&45), "floor {floor}: gems only from floor 12");
            assert!(floor >= 45 || !game.mine_tiles.contains(&46), "floor {floor}: crystals only from floor 45");

            // HD-2D scene: a fresh key per floor, finite geometry, lift light + biome glow.
            let key = SceneKey::of(&game);
            assert!(keys.insert(key), "floor {floor} reuses another floor's scene key");
            let scene = rig.scene(&game);
            assert_eq!(scene.lighting, LightingKind::Mine);
            assert_eq!(scene.size, Vec2::new(MINE_W as f32, MINE_H as f32));
            assert!(rig.vertices(&scene) > 10_000, "floor {floor}: scene too small");
            assert!(scene.lights.len() >= 5 && scene.lights.len() <= 14, "floor {floor}: {} lights", scene.lights.len());
            assert!(scene.lights.iter().all(|l| l.color == Color::srgb(1.0, 0.80, 0.50) || l.color == Color::srgb(1.0, 0.66, 0.34) || l.color == mine_palette(floor).glow_light));
            let props_before = rig.props(&game);
            assert!(props_before > 0, "floor {floor}: no rocks drawn");

            if floor % 10 == 0 {
                let chest = (18, 13);
                assert_eq!(tile(&game, chest), 49, "floor {floor}: chest");
                let gold = game.gold;
                assert!(game.mine_interact_tile(chest.0 as i32, chest.1 as i32));
                assert_eq!(game.gold, gold + 100 + floor as u32 * 20, "floor {floor}: chest reward");
                assert_eq!(tile(&game, chest), 41);
                chests += 1;
            }

            if floor == MINE_FLOORS {
                walk_onto_stairs(&mut game);
                assert_eq!((game.map, game.mine_floor), (MapId::Mine, MINE_FLOORS), "there is no floor 101");
                break;
            }

            let before: Vec<u32> = [ITEM_STONE, ITEM_ORE, ITEM_IRON, ITEM_GEM, ITEM_CRYSTAL].iter().map(|&i| count(&game, i)).collect();
            mine_until_stairs(&mut game);
            for (k, &item) in [ITEM_STONE, ITEM_ORE, ITEM_IRON, ITEM_GEM, ITEM_CRYSTAL].iter().enumerate() {
                per_biome[biome][k] += count(&game, item) - before[k];
            }
            assert_eq!(tile(&game, MINE_STAIRS), 48, "floor {floor}: stairs did not open");
            let props_after = rig.props(&game);
            assert_ne!(props_after, props_before, "floor {floor}: props were not rebuilt after mining");

            walk_onto_stairs(&mut game);
            assert_eq!(game.mine_floor, floor + 1, "floor {floor}: walking onto the open stairs did not go down");
        }

        assert_eq!(keys.len(), 100);
        assert_eq!(chests, 10);
        assert_eq!(game.mine_deepest, 100);
        // Drops follow the biome: copper ore above floor 26, iron below; crystals from 45.
        let [moss, amber, blue, heart] = per_biome;
        assert!(moss[1] > 0 && moss[2] == 0 && moss[4] == 0, "Galerias de Musgo drops {moss:?}");
        assert!(amber[2] > 0 && amber[1] == 0 && amber[4] > 0, "Veios de Âmbar drops {amber:?}");
        assert!(blue[2] > 0 && blue[3] + blue[4] > 0, "Abismo Azul drops {blue:?}");
        assert!(heart[2] > 0 && heart[3] + heart[4] > 0, "Coração da Montanha drops {heart:?}");
        assert!(game.skill_xp[3] > 0, "mining XP");

        // The lift offers 1 and every fifth floor; each stop works and nothing else does.
        let stops = lift_floors(game.mine_deepest);
        assert_eq!(stops.len(), 21);
        for f in 0..=MINE_FLOORS + 5 {
            let in_mine = game.map == MapId::Mine;
            let moved = game.travel_mine(f);
            assert_eq!(moved, (f == 0 && in_mine) || stops.contains(&f), "lift to {f}");
            if moved && f > 0 {
                assert_eq!((game.mine_floor, game.mine_deepest), (f, 100));
                let scene = rig.scene(&game);
                assert!(rig.vertices(&scene) > 10_000);
            }
        }
        // Opened chests stay opened.
        assert!(game.travel_mine(10));
        assert_ne!(tile(&game, (18, 13)), 49, "chest on floor 10 came back");
        assert!(game.travel_mine(0));
        assert_eq!(game.map, MapId::Mountain);
        game.map = MapId::Farm;
        assert!(!game.travel_mine(100), "no lift from the farm");
    }

    #[test]
    fn lift_panel_offers_exactly_the_floors_the_core_accepts() {
        let mut game = Game::new();
        for deepest in 1..=MINE_FLOORS {
            let stops = lift_floors(deepest);
            for f in 1..=MINE_FLOORS + 1 {
                game.map = MapId::Mountain;
                game.mine_deepest = deepest;
                assert_eq!(game.travel_mine(f), stops.contains(&f), "deepest {deepest}, floor {f}");
            }
        }
    }

    #[test]
    fn every_prop_kind_is_drawn_in_every_biome() {
        let mut rig = Rig::new();
        for floor in [1u16, 26, 51, 76, 100] {
            let pal = mine_palette(floor);
            for kind in [43u8, 44, 45, 46, 48, 49, 50, 51] {
                let mut kit = Kit::default();
                push_mine_prop(&mut kit, kind, 10, 10, 0, &pal, floor);
                assert!(rig.flush(kit) > 0, "tile {kind} invisible on floor {floor}");
            }
            // A cracked rock looks different from an intact one.
            let (mut a, mut b) = (Kit::default(), Kit::default());
            push_mine_prop(&mut a, 44, 10, 10, 0, &pal, floor);
            push_mine_prop(&mut b, 44, 10, 10, 1, &pal, floor);
            assert_ne!(a.solid.positions, b.solid.positions, "cracks are not shown on floor {floor}");
        }
    }
}
