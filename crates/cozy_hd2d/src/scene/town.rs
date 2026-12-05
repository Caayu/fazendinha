//! Vila Mineral: the town square, four distinct shop buildings, the Crystal River with its
//! wooden bridge, gardens and the trail toward the mountain. Layout comes from the core tiles.

use bevy::prelude::*;
use fazendinha_wasm::{
    types::{MapId, Season},
    world::{Game, TOWN_H, TOWN_W},
};
use fazendinha_wasm::tiles;

use super::{
    ground::{build_terrain_mesh, build_water_mesh, HeightField},
    kit::*,
    Batches, BuildCtx, LightingKind, Occluder, SceneBuild, SceneKey, SceneMat,
};
use crate::materials::create_terrain_material;

pub const GROUP_GENERAL: u16 = 1;
pub const GROUP_RANCH: u16 = 2;
pub const GROUP_SMITH: u16 = 3;
pub const GROUP_TAVERN: u16 = 4;

pub fn build(ctx: &mut BuildCtx, game: &Game, key: SceneKey) -> SceneBuild {
    let shared = ctx.shared;
    let season = game.season;
    let mut out = SceneBuild::new(key, Vec2::new(TOWN_W as f32, TOWN_H as f32), LightingKind::Outdoor);
    let field = HeightField::new(game, MapId::Town);
    let (terrain, splat) = create_terrain_material(ctx.images, ctx.terrain_mats, game, MapId::Town);
    out.splat = Some(splat);
    out.push("TownTerrain", ctx.meshes.add(build_terrain_mesh(&field, 14.0)), SceneMat::Terrain(terrain), false);
    if let Some(water) = build_water_mesh(&field, 8) {
        out.push("CrystalRiver", ctx.meshes.add(water), SceneMat::Water(shared.water.clone()), false);
    }
    let mut b = Batches::default();

    // --- Shops -----------------------------------------------------------------------------
    let mut general = Kit::default();
    push_general_store(&mut general, &mut out, season);
    general.flush("GeneralStore", &mut b, shared, Some(GROUP_GENERAL));

    let mut ranch = Kit::default();
    push_ranch(&mut ranch, &mut out, season);
    ranch.flush("RanchShop", &mut b, shared, Some(GROUP_RANCH));

    let mut smith = Kit::default();
    push_blacksmith(&mut smith, &mut out);
    smith.flush("Blacksmith", &mut b, shared, Some(GROUP_SMITH));

    let mut tavern = Kit::default();
    push_tavern(&mut tavern, &mut out, season);
    tavern.flush("Tavern", &mut b, shared, Some(GROUP_TAVERN));

    // --- Square, river and gardens -----------------------------------------------------------
    let mut kit = Kit::default();
    out.fountain = Some(push_fountain(&mut kit, 24.0, 16.0));
    out.occluders.push(Occluder { min: Vec3::new(24.0, 0.0, 16.0), max: Vec3::new(26.0, 2.4, 18.0), group: None });
    out.light(Vec3::new(25.0, 0.9, 18.4), Color::srgb(0.70, 0.86, 1.0), 4_000.0, 4.0, true);
    push_bridge(&mut kit);
    push_outdoor_tiles(&mut kit, &mut out, game, MapId::Town, &field, false);
    // Festive bunting across Rose Square between the plaza lamps.
    push_bunting(&mut kit, Vec3::new(15.5, 2.15, 13.85), Vec3::new(33.5, 2.15, 13.85), 34);
    push_bunting(&mut kit, Vec3::new(15.5, 2.15, 19.85), Vec3::new(33.5, 2.15, 19.85), 34);
    // Reeds and river stones along the banks.
    for z in 0..TOWN_H as i32 {
        for x in [38, 42] {
            if (14..=17).contains(&z) || game.get_tile(MapId::Town, x, z) != tiles::GRASS {
                continue;
            }
            let cx = x as f32 + if x == 38 { 0.82 } else { 0.18 };
            let cz = z as f32 + 0.5;
            if (x * 5 + z * 3) % 4 == 0 {
                push_reeds(&mut kit, cx, cz, season);
            } else if (x + z) % 5 == 0 {
                push_boulder(&mut kit, cx, cz, 0.45, season);
            }
        }
    }
    kit.flush("TownProps", &mut b, shared, None);

    for (x0, z0, x1, z1, h, g) in [
        (7.0, 4.0, 14.0, 9.0, 5.2, GROUP_GENERAL),
        (7.0, 21.0, 14.0, 26.0, 5.4, GROUP_RANCH),
        (28.0, 4.0, 35.0, 9.0, 5.6, GROUP_SMITH),
        (27.0, 21.0, 35.0, 26.0, 6.6, GROUP_TAVERN),
    ] {
        out.occluders.push(Occluder { min: Vec3::new(x0 - 0.4, 0.0, z0 - 0.4), max: Vec3::new(x1 + 0.4, h, z1 + 0.4), group: Some(g) });
    }
    for home in [
        Vec3::new(20.0, 0.8, 13.0), Vec3::new(28.5, 0.9, 19.5), Vec3::new(44.0, 0.8, 11.5),
        Vec3::new(44.5, 0.7, 20.5), Vec3::new(17.5, 0.8, 21.5), Vec3::new(5.0, 0.9, 16.0),
        Vec3::new(37.0, 0.8, 9.0), Vec3::new(37.0, 0.7, 27.0), Vec3::new(22.0, 0.8, 28.5),
    ] {
        out.drifters.push(home);
    }
    b.finish(ctx.meshes, &mut out);
    out
}

/// Armazém Geral do Jeff: cheerful cream plaster, teal trim, striped awning and display windows.
fn push_general_store(kit: &mut Kit, out: &mut SceneBuild, season: Season) {
    let s = Shell {
        x0: 7.0,
        x1: 14.0,
        z0: 4.0,
        z1: 9.0,
        wall_h: 2.7,
        ridge_h: 4.9,
        wall: c(0.97, 0.90, 0.70),
        trim: c(0.20, 0.44, 0.44),
        roof: c(0.30, 0.58, 0.54),
        plinth: c(0.70, 0.66, 0.60),
        door_x: 10.5,
        door: c(0.30, 0.56, 0.52),
        windows: vec![8.3, 12.7],
        half_timber: false,
    };
    push_shell(kit, &s);
    push_awning(kit, 7.4, 9.4, 9.0, 2.45, 0.7, c(0.30, 0.62, 0.50), c(0.98, 0.96, 0.90));
    push_awning(kit, 11.6, 13.6, 9.0, 2.45, 0.7, c(0.30, 0.62, 0.50), c(0.98, 0.96, 0.90));
    push_window_box(kit, 8.3, 9.0, 1.08, 1.0, season);
    push_window_box(kit, 12.7, 9.0, 1.08, 1.0, season);
    // Gable sign board with a wheat-sack emblem.
    kit.solid.push_box(Vec3::new(9.4, 2.78, 8.9), Vec3::new(11.6, 3.38, 9.06), c(0.36, 0.24, 0.15));
    kit.solid.push_box(Vec3::new(9.5, 2.86, 9.06), Vec3::new(11.5, 3.30, 9.08), c(0.98, 0.92, 0.72));
    kit.solid.push_box(Vec3::new(10.25, 2.92, 9.08), Vec3::new(10.75, 3.24, 9.10), c(0.86, 0.66, 0.30));
    push_hanging_sign(kit, 11.3, 9.0, 1.7, c(0.36, 0.24, 0.15), c(0.98, 0.84, 0.36));
    out.smoke_vents.push(push_chimney(kit, 12.8, 5.6, 5.3, c(0.66, 0.40, 0.32)));
    out.light(Vec3::new(10.5, 1.6, 9.8), Color::srgb(1.0, 0.82, 0.52), 9_000.0, 6.0, true);
}

/// Rancho Yodel: red plank barn-shop with white trim, a cupola and a cow weathervane.
fn push_ranch(kit: &mut Kit, out: &mut SceneBuild, season: Season) {
    let s = Shell {
        x0: 7.0,
        x1: 14.0,
        z0: 21.0,
        z1: 26.0,
        wall_h: 2.8,
        ridge_h: 5.0,
        wall: c(0.72, 0.26, 0.20),
        trim: c(0.96, 0.94, 0.88),
        roof: c(0.40, 0.31, 0.25),
        plinth: c(0.58, 0.54, 0.50),
        door_x: 10.5,
        door: c(0.62, 0.22, 0.18),
        windows: vec![8.3, 12.7],
        half_timber: false,
    };
    push_shell(kit, &s);
    // Vertical board battens and white X-braced barn doors flanking the entrance.
    let mut x: f32 = 7.25;
    while x < 13.9 {
        if (x - 10.5).abs() > 0.6 && (x - 8.3).abs() > 0.55 && (x - 12.7).abs() > 0.55 {
            kit.solid.push_box(Vec3::new(x - 0.02, 0.46, 25.95), Vec3::new(x + 0.02, 2.68, 25.99), c(0.56, 0.18, 0.14));
        }
        x += 0.25;
    }
    for (a, b) in [(Vec3::new(9.98, 0.4, 26.06), Vec3::new(11.02, 2.0, 26.06)), (Vec3::new(11.02, 0.4, 26.06), Vec3::new(9.98, 2.0, 26.06))] {
        kit.solid.push_beam(a, b, 0.07, c(0.96, 0.94, 0.88));
    }
    // Cupola with weathervane on the ridge.
    kit.solid.push_box(Vec3::new(10.0, 4.7, 23.0), Vec3::new(11.0, 5.6, 24.0), c(0.96, 0.94, 0.88));
    kit.window.push_quad(Vec3::new(10.2, 4.95, 24.01), Vec3::new(10.8, 4.95, 24.01), Vec3::new(10.8, 5.4, 24.01), Vec3::new(10.2, 5.4, 24.01), WHITE);
    kit.solid.push_shingled_gable_roof(9.8, 11.2, 22.8, 24.2, 5.55, 6.05, 2, c(0.40, 0.31, 0.25));
    kit.gloss.push_beam(Vec3::new(10.5, 6.05, 23.5), Vec3::new(10.5, 6.7, 23.5), 0.03, c(0.20, 0.20, 0.22));
    kit.gloss.push_box(Vec3::new(10.25, 6.55, 23.47), Vec3::new(10.75, 6.75, 23.53), c(0.20, 0.20, 0.22));
    push_window_box(kit, 8.3, 26.0, 1.08, 1.0, season);
    push_window_box(kit, 12.7, 26.0, 1.08, 1.0, season);
    push_hanging_sign(kit, 11.3, 26.0, 1.7, c(0.96, 0.94, 0.88), c(0.20, 0.18, 0.18));
    out.light(Vec3::new(10.5, 1.6, 26.8), Color::srgb(1.0, 0.82, 0.52), 9_000.0, 6.0, true);
}

/// Ferraria do Saibara: fieldstone walls, slate roof, a glowing forge window and a tall stack.
fn push_blacksmith(kit: &mut Kit, out: &mut SceneBuild) {
    let s = Shell {
        x0: 28.0,
        x1: 35.0,
        z0: 4.0,
        z1: 9.0,
        wall_h: 2.7,
        ridge_h: 4.8,
        wall: c(0.62, 0.60, 0.58),
        trim: c(0.32, 0.22, 0.15),
        roof: c(0.28, 0.33, 0.40),
        plinth: c(0.44, 0.43, 0.42),
        door_x: 31.5,
        door: c(0.36, 0.25, 0.17),
        windows: vec![29.4],
        half_timber: false,
    };
    push_shell(kit, &s);
    // Fieldstone courses.
    for row in 0..6 {
        let y = 0.5 + row as f32 * 0.36;
        let mut x = 28.1 + if row % 2 == 0 { 0.0 } else { 0.24 };
        while x < 34.8 {
            let w = 0.34 + crate::meshes::hash2(x, y) * 0.22;
            if !((x - 31.5).abs() < 0.62 || (x - 29.4).abs() < 0.6 || (33.0..=34.4).contains(&x)) {
                let k = 0.86 + crate::meshes::hash2(y, x) * 0.24;
                kit.solid.push_box(Vec3::new(x, y, 8.95), Vec3::new((x + w).min(34.9), y + 0.3, 8.99), shade(c(0.62, 0.60, 0.58), k));
            }
            x += w + 0.04;
        }
    }
    // Open forge hatch: brick arch with glowing coals (always lit).
    kit.solid.push_box(Vec3::new(32.9, 0.3, 8.9), Vec3::new(34.5, 2.1, 9.05), c(0.52, 0.28, 0.20));
    kit.ember.push_quad(Vec3::new(33.1, 0.6, 9.06), Vec3::new(34.3, 0.6, 9.06), Vec3::new(34.3, 1.7, 9.06), Vec3::new(33.1, 1.7, 9.06), c(1.0, 0.46, 0.14));
    kit.gloss.push_box(Vec3::new(33.0, 0.55, 9.05), Vec3::new(34.4, 0.62, 9.3), c(0.22, 0.22, 0.24));
    out.lights.push(super::SceneLight { pos: Vec3::new(33.7, 1.1, 9.8), color: Color::srgb(1.0, 0.55, 0.22), intensity: 14_000.0, range: 5.5, night_only: false, shadows: false });
    // Anvil emblem sign and a tall forge stack with smoke.
    push_hanging_sign(kit, 30.3, 9.0, 1.7, c(0.30, 0.30, 0.32), c(0.70, 0.72, 0.76));
    out.smoke_vents.push(push_chimney(kit, 33.7, 6.0, 6.1, c(0.46, 0.44, 0.42)));
    out.light(Vec3::new(31.5, 1.6, 9.8), Color::srgb(1.0, 0.82, 0.52), 8_000.0, 6.0, true);
}

/// Pousada & Taverna do Doug: a two-storey half-timbered inn with string lights.
fn push_tavern(kit: &mut Kit, out: &mut SceneBuild, season: Season) {
    let s = Shell {
        x0: 27.0,
        x1: 35.0,
        z0: 21.0,
        z1: 26.0,
        wall_h: 3.9,
        ridge_h: 6.3,
        wall: c(0.97, 0.91, 0.80),
        trim: c(0.36, 0.22, 0.14),
        roof: c(0.68, 0.32, 0.24),
        plinth: c(0.62, 0.58, 0.52),
        door_x: 30.5,
        door: c(0.50, 0.30, 0.18),
        windows: vec![28.4, 32.6, 34.0],
        half_timber: true,
    };
    push_shell(kit, &s);
    for wx in [28.4, 30.5, 32.6] {
        push_window(kit, wx, 26.0, 2.65, 0.8, 0.82, s.trim);
        push_window_box(kit, wx, 26.0, 2.58, 0.96, season);
    }
    push_bulb_string(kit, Vec3::new(27.1, 3.75, 26.1), Vec3::new(34.9, 3.75, 26.1), 16);
    push_hanging_sign(kit, 31.6, 26.0, 1.75, c(0.36, 0.22, 0.14), c(0.96, 0.70, 0.24));
    out.smoke_vents.push(push_chimney(kit, 28.2, 22.6, 6.8, c(0.62, 0.36, 0.28)));
    out.light(Vec3::new(30.5, 2.2, 27.0), Color::srgb(1.0, 0.76, 0.42), 16_000.0, 8.0, true);
    out.light(Vec3::new(33.5, 3.4, 26.7), Color::srgb(1.0, 0.84, 0.56), 7_000.0, 6.0, true);
}

/// Wooden bridge over the Crystal River (tiles 39..=41, rows 14..=17); deck flush with the road.
fn push_bridge(kit: &mut Kit) {
    let plank = c(0.62, 0.44, 0.28);
    let mut z = 13.9;
    let mut i = 0;
    while z < 18.1 {
        let k = 0.9 + (i % 3) as f32 * 0.06;
        kit.solid.push_box(Vec3::new(38.6, -0.06, z), Vec3::new(42.4, 0.02, z + 0.2), shade(plank, k));
        z += 0.21;
        i += 1;
    }
    for x in [38.6f32, 42.4] {
        kit.solid.push_box(Vec3::new(x - 0.12, -0.7, 13.7), Vec3::new(x + 0.12, 0.04, 18.3), c(0.44, 0.30, 0.19));
    }
    for z in [13.82f32, 18.18] {
        for x in [38.6f32, 39.9, 41.1, 42.4] {
            kit.solid.push_box(Vec3::new(x - 0.07, 0.0, z - 0.07), Vec3::new(x + 0.07, 0.92, z + 0.07), c(0.48, 0.32, 0.20));
        }
        kit.solid.push_box(Vec3::new(38.5, 0.82, z - 0.05), Vec3::new(42.5, 0.92, z + 0.05), c(0.58, 0.40, 0.25));
        kit.solid.push_box(Vec3::new(38.5, 0.44, z - 0.04), Vec3::new(42.5, 0.52, z + 0.04), c(0.52, 0.36, 0.22));
    }
    // Piers under the deck.
    for z in [14.6f32, 17.4] {
        for x in [39.6f32, 41.4] {
            kit.solid.push_tapered_cylinder(Vec3::new(x, -0.9, z), 0.9, 0.16, 0.14, 8, c(0.36, 0.26, 0.18), c(0.44, 0.30, 0.20));
        }
    }
}

/// Cattail reeds on a riverbank.
fn push_reeds(kit: &mut Kit, x: f32, z: f32, season: Season) {
    let stem = if season == Season::Outono { c(0.62, 0.52, 0.22) } else if season == Season::Inverno { c(0.60, 0.62, 0.56) } else { c(0.30, 0.52, 0.20) };
    for i in 0..5 {
        let a = i as f32 * 1.3 + x;
        let p = Vec3::new(x + a.cos() * 0.18, -0.1, z + a.sin() * 0.25);
        let top = p + Vec3::new(0.04, 0.9 + (i % 2) as f32 * 0.25, 0.0);
        kit.meadow.push_beam(p, top, 0.025, stem);
        if i % 2 == 0 {
            kit.meadow.push_box(top - Vec3::new(0.035, 0.22, 0.035), top + Vec3::new(0.035, -0.04, 0.035), c(0.40, 0.24, 0.14));
        }
    }
}
