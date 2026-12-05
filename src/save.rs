//! `FAZ1` save serialization shared by the 2D WASM host and the HD-2D app.
//!
//! The format is the compact line-based text the browser has always stored. Both functions work
//! on any `Game` instance, so a frontend that owns its own simulation (the Bevy app) saves and
//! loads exactly what the player sees instead of the global WASM instance.

use std::fmt::Write;

use crate::commands::animal_name;
use crate::cooking::{BUFF_MINING, BUFF_NONE, COOKING_RECIPES};
use crate::mine::{MINE_FLOORS, MINE_H, MINE_W};
use crate::npcs::{NPC_COUNT, ROMANCE_COUNT};
use crate::progression::{xp_for_level, PlacedDecoration, PlacedStructure, NODES, SKILL_COUNT};
use crate::tiles::{self, obstacle};
use crate::types::*;
use crate::world::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveError {
    /// The text is empty.
    Empty,
    /// The text does not start with a `FAZ1|` header.
    NotFaz1,
    /// The header line lacks fields every `FAZ1` save has.
    TruncatedHeader,
}

impl SaveError {
    pub fn message(self) -> &'static str {
        match self {
            SaveError::Empty => "O arquivo de save está vazio.",
            SaveError::NotFaz1 => "Este arquivo não é um save FAZ1 da Fazendinha.",
            SaveError::TruncatedHeader => "O save está incompleto ou corrompido.",
        }
    }
}

/// Checks that `data` looks like a `FAZ1` save without touching any game state.
pub fn validate_save(data: &str) -> Result<(), SaveError> {
    let data = data.trim_start_matches('\u{feff}');
    if data.trim().is_empty() {
        return Err(SaveError::Empty);
    }
    let header = data.lines().next().unwrap_or("");
    if !header.starts_with("FAZ1|") {
        return Err(SaveError::NotFaz1);
    }
    let parts: Vec<&str> = header.split('|').collect();
    if parts.len() < 15 || parts[1..15].iter().any(|p| p.trim().parse::<i64>().is_err()) {
        return Err(SaveError::TruncatedHeader);
    }
    Ok(())
}

impl Game {
    /// A fresh game restored from `data`. Fails without side effects when `data` is not a save.
    pub fn from_save(data: &str) -> Result<Game, SaveError> {
        validate_save(data)?;
        let mut game = Game::new();
        game.import_save_unchecked(data.trim_start_matches('\u{feff}'));
        Ok(game)
    }

    pub fn export_save(&self) -> String {
        let g = self;
        let mut out = String::with_capacity(16384);
        let married = g.married_to.map(|v| v as i32).unwrap_or(-1);
        let _ = writeln!(
            out,
            "FAZ1|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            g.day,
            g.season as u8,
            g.year,
            g.weather as u8,
            g.minutes as u32,
            g.gold,
            g.pending_shipping_gold,
            g.energy,
            g.water_charges,
            g.max_water,
            g.trough_feed,
            married,
            g.map as u8,
            (g.px as i32) * 10000 + (g.py as i32)
        );
        let _ = writeln!(
            out,
            "TOOLS|{}|{}|{}|{}|{}",
            g.tool_levels[0], g.tool_levels[1], g.tool_levels[2], g.tool_levels[3], g.tool_levels[4]
        );
        out.push_str("FISH");
        for c in g.fish_caught.iter() {
            let _ = write!(out, "|{}", c);
        }
        out.push('\n');
        out.push_str("INV");
        for s in g.inv.iter() {
            let _ = write!(out, "|{},{}", s.item, s.count);
        }
        out.push('\n');

        out.push_str("NPCS");
        for n in g.npcs.iter() {
            let _ = write!(
                out,
                "|{},{},{},{},{}",
                n.points,
                n.status as u8,
                n.heart_events_seen,
                n.talked_today as u8,
                n.gifted_today as u8
            );
        }
        out.push('\n');

        out.push_str("ANIMALS");
        for a in g.animals.iter() {
            let _ = write!(
                out,
                "|{},{},{},{},{}",
                a.kind as u8, a.affection, a.fed_today as u8, a.product_ready as u8, a.wool_days
            );
        }
        out.push('\n');

        out.push_str("PLOTS");
        for (idx, p) in g.farm_plots.iter().enumerate() {
            if p.tilled || p.has_crop || p.obstacle != obstacle::NONE {
                let _ = write!(
                    out,
                    "|{}:{},{},{},{},{},{},{}",
                    idx,
                    p.tilled as u8,
                    p.watered as u8,
                    p.has_crop as u8,
                    p.crop,
                    p.days_grown,
                    p.harvest_ready as u8,
                    p.obstacle
                );
            }
        }
        out.push('\n');

        let _ = writeln!(
            out,
            "SKILLS|{}|{}|{}|{}|{}|{}",
            g.skill_xp[0], g.skill_xp[1], g.skill_xp[2], g.skill_points, g.skill_unlocks, g.skill_xp[3]
        );
        let _ = write!(
            out,
            "MINE|{}|{}|{}|{}|{}|",
            g.mine_floor, g.mine_deepest, g.mine_broken, g.mine_seed, g.mine_chests
        );
        for (&tile, &damage) in g.mine_tiles.iter().zip(g.mine_damage.iter()) {
            let _ = write!(out, "{:02X}{:X}", tile, damage.min(15));
        }
        out.push('\n');
        out.push_str("STRUCTS");
        for structure in &g.structures {
            let _ = write!(out, "|{},{},{}", structure.x, structure.y, structure.kind);
        }
        out.push('\n');
        let _ = writeln!(out, "HOUSE|{}|{}", g.house_level, g.house_style);
        let _ = writeln!(out, "COOK|{}|{}|{}", g.recipe_unlocks, g.buff_kind, g.buff_minutes.ceil() as u32);
        out.push_str("DECOR");
        for decor in &g.decorations {
            let _ = write!(out, "|{},{},{},{}", decor.map as u8, decor.x, decor.y, decor.kind);
        }
        out.push('\n');
        out
    }

    /// Applies a save onto this instance with the permissive rules of the original 2D import.
    /// Prefer [`Game::from_save`], which validates and starts from a fresh game.
    pub fn import_save_unchecked(&mut self, data: &str) {
        let g = self;
        for structure in &g.structures {
            g.farm_tiles[structure.y as usize * FARM_W + structure.x as usize] = tiles::GRASS;
        }
        g.structures.clear();
        for decor in &g.decorations {
            if decor.map == MapId::Farm {
                g.farm_tiles[decor.y as usize * FARM_W + decor.x as usize] = tiles::GRASS;
            } else {
                g.indoor_tiles[0][decor.y as usize * INDOOR_W + decor.x as usize] =
                    if decor.y == 4 && (decor.x == 12 || decor.x == 13) { tiles::STOVE } else { tiles::WOOD_FLOOR };
            }
        }
        g.decorations.clear();
        g.house_level = 0;
        g.house_style = 0;
        g.recipe_unlocks = 0;
        g.kitchen_open = false;
        g.buff_kind = BUFF_NONE;
        g.buff_minutes = 0.0;
        g.skill_xp = [0; SKILL_COUNT];
        g.skill_points = 0;
        g.skill_unlocks = 0;
        g.mine_floor = 1;
        g.mine_deepest = 1;
        g.mine_broken = 0;
        g.mine_seed = 0xA17E_2026;
        g.mine_chests = 0;
        g.generate_mine_floor();
        for line in data.lines() {
            let parts: Vec<&str> = line.split('|').collect();
            if parts.is_empty() {
                continue;
            }
            match parts[0] {
                "FAZ1" if parts.len() >= 15 => {
                    g.day = parts[1].parse().unwrap_or(1);
                    g.season = Season::from_u8(parts[2].parse().unwrap_or(0));
                    g.year = parts[3].parse().unwrap_or(1);
                    g.weather = Weather::from_u8(parts[4].parse().unwrap_or(0));
                    g.minutes = parts[5].parse::<u32>().unwrap_or(360) as f32;
                    g.gold = parts[6].parse().unwrap_or(650);
                    g.pending_shipping_gold = parts[7].parse().unwrap_or(0);
                    g.energy = parts[8].parse().unwrap_or(150);
                    g.water_charges = parts[9].parse().unwrap_or(40);
                    g.max_water = parts[10].parse().unwrap_or(40);
                    g.trough_feed = parts[11].parse().unwrap_or(6);
                    let m: i32 = parts[12].parse().unwrap_or(-1);
                    g.married_to = if m >= 0 && (m as usize) < ROMANCE_COUNT { Some(m as usize) } else { None };
                    g.map = MapId::from_u8(parts[13].parse().unwrap_or(0));
                    let packed: i32 = parts[14].parse().unwrap_or(1360130);
                    g.px = (packed / 10000) as f32;
                    g.py = (packed % 10000) as f32;
                }
                "TOOLS" if parts.len() >= 6 => {
                    for i in 0..5 {
                        g.tool_levels[i] = parts[i + 1].parse().unwrap_or(1);
                    }
                }
                "SKILLS" if parts.len() >= 6 => {
                    for i in 0..3 {
                        g.skill_xp[i] = parts[i + 1].parse::<u32>().unwrap_or(0).min(xp_for_level(10));
                    }
                    g.skill_xp[3] = parts.get(6).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0).min(xp_for_level(10));
                    g.skill_points = parts[4].parse::<u16>().unwrap_or(0).min(36);
                    g.skill_unlocks = parts[5].parse::<u16>().unwrap_or(0) & ((1 << NODES.len()) - 1);
                }
                "MINE" if parts.len() >= 7 => {
                    g.mine_floor = parts[1].parse::<u16>().unwrap_or(1).clamp(1, MINE_FLOORS);
                    g.mine_deepest = parts[2].parse::<u16>().unwrap_or(1).clamp(g.mine_floor, MINE_FLOORS);
                    g.mine_broken = parts[3].parse::<u8>().unwrap_or(0);
                    g.mine_seed = parts[4].parse().unwrap_or(0xA17E_2026);
                    g.mine_chests = parts[5].parse::<u16>().unwrap_or(0) & 0x03ff;
                    g.generate_mine_floor();
                    let raw = parts[6].as_bytes();
                    if raw.len() == MINE_W * MINE_H * 3 {
                        for idx in 0..g.mine_tiles.len() {
                            let chunk = &raw[idx * 3..idx * 3 + 3];
                            if let Ok(piece) = core::str::from_utf8(chunk) {
                                if let (Ok(tile), Ok(damage)) =
                                    (u8::from_str_radix(&piece[..2], 16), u8::from_str_radix(&piece[2..], 16))
                                {
                                    if (41..=51).contains(&tile) && damage <= 3 {
                                        g.mine_tiles[idx] = tile;
                                        g.mine_damage[idx] = damage;
                                    }
                                }
                            }
                        }
                    }
                }
                "STRUCTS" => {
                    g.structures.clear();
                    for raw in parts.iter().skip(1).take(64) {
                        let vals: Vec<u8> = raw.split(',').filter_map(|v| v.parse().ok()).collect();
                        if vals.len() != 3
                            || vals[2] > 2
                            || vals[0] == 0
                            || vals[1] == 0
                            || vals[0] as usize >= FARM_W - 1
                            || vals[1] as usize >= FARM_H - 1
                        {
                            continue;
                        }
                        let idx = vals[1] as usize * FARM_W + vals[0] as usize;
                        let plot = g.farm_plots[idx];
                        if g.farm_tiles[idx] == tiles::GRASS && !plot.tilled && !plot.has_crop && plot.obstacle == obstacle::NONE {
                            g.farm_tiles[idx] = tiles::SCARECROW + vals[2];
                            g.structures.push(PlacedStructure { x: vals[0], y: vals[1], kind: vals[2] });
                        }
                    }
                }
                "HOUSE" if parts.len() >= 3 => {
                    g.house_level = parts[1].parse::<u8>().unwrap_or(0).min(2);
                    g.house_style = parts[2].parse::<u8>().unwrap_or(0).min(2);
                }
                "COOK" if parts.len() >= 4 => {
                    g.recipe_unlocks = parts[1].parse::<u16>().unwrap_or(0) & ((1 << COOKING_RECIPES.len()) - 1);
                    g.buff_kind = parts[2].parse::<u8>().unwrap_or(0).min(BUFF_MINING);
                    g.buff_minutes = parts[3].parse::<u32>().unwrap_or(0).min(360) as f32;
                    if g.buff_minutes == 0.0 {
                        g.buff_kind = BUFF_NONE;
                    }
                }
                "DECOR" => {
                    for raw in parts.iter().skip(1).take(160) {
                        let vals: Vec<u8> = raw.split(',').filter_map(|v| v.parse().ok()).collect();
                        if vals.len() != 4 || vals[3] > 5 {
                            continue;
                        }
                        let (map, w, h, base) = match vals[0] {
                            0 if vals[3] <= 1 => (MapId::Farm, FARM_W, FARM_H, 0),
                            2 if vals[3] >= 2 => (MapId::Farmhouse, INDOOR_W, INDOOR_H, 5),
                            _ => continue,
                        };
                        let (mut x, mut y) = (vals[1] as usize, vals[2] as usize);
                        if x < 1 || y < 1 || x >= w - 1 || y >= h - 2 {
                            continue;
                        }
                        if map == MapId::Farmhouse && g.get_tile(map, x as i32, y as i32) != base {
                            if let Some((nx, ny)) = (3..=9)
                                .flat_map(|row| (3..=13).map(move |col| (col, row)))
                                .find(|&(col, row)| g.get_tile(map, col, row) == base)
                            {
                                x = nx as usize;
                                y = ny as usize;
                            } else {
                                g.add_item(ITEM_STONE_PATH + vals[3] as u16, 1);
                                continue;
                            }
                        }
                        if g.get_tile(map, x as i32, y as i32) != base {
                            continue;
                        }
                        if map == MapId::Farm {
                            let plot = g.farm_plots[y * FARM_W + x];
                            if plot.tilled || plot.has_crop || plot.obstacle != obstacle::NONE {
                                continue;
                            }
                            g.farm_tiles[y * FARM_W + x] = tiles::DECOR_PATH + vals[3];
                        } else {
                            g.indoor_tiles[0][y * INDOOR_W + x] = tiles::DECOR_PATH + vals[3];
                        }
                        g.decorations.push(PlacedDecoration { map, x: x as u8, y: y as u8, kind: vals[3] });
                    }
                }
                "FISH" => {
                    for i in 0..FISH_COUNT.min(parts.len() - 1) {
                        g.fish_caught[i] = parts[i + 1].parse().unwrap_or(0);
                    }
                }
                "INV" => {
                    for i in 0..INV_SIZE.min(parts.len() - 1) {
                        let mut sp = parts[i + 1].split(',');
                        g.inv[i].item = sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        g.inv[i].count = sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    }
                }
                "NPCS" => {
                    for i in 0..NPC_COUNT.min(parts.len() - 1) {
                        let mut sp = parts[i + 1].split(',');
                        g.npcs[i].points = sp.next().and_then(|v| v.parse().ok()).unwrap_or(50);
                        g.npcs[i].status = match sp.next().and_then(|v| v.parse::<u8>().ok()).unwrap_or(0) {
                            1 => crate::npcs::RelationStatus::Dating,
                            2 => crate::npcs::RelationStatus::Married,
                            _ => crate::npcs::RelationStatus::Single,
                        };
                        g.npcs[i].heart_events_seen = sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        g.npcs[i].talked_today = sp.next().unwrap_or("0") == "1";
                        g.npcs[i].gifted_today = sp.next().unwrap_or("0") == "1";
                    }
                }
                "ANIMALS" => {
                    g.animals.clear();
                    let mut per_kind = [0usize; 3];
                    for (ai, raw) in parts.iter().skip(1).enumerate() {
                        let mut sp = raw.split(',');
                        let kind = match sp.next().and_then(|v| v.parse::<u8>().ok()).unwrap_or(0) {
                            0 => AnimalKind::Chicken,
                            1 => AnimalKind::Cow,
                            _ => AnimalKind::Sheep,
                        };
                        let aff: u16 = sp.next().and_then(|v| v.parse().ok()).unwrap_or(100);
                        let fed = sp.next().unwrap_or("1") == "1";
                        let rdy = sp.next().unwrap_or("1") == "1";
                        let wool: u8 = sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        // Names are not stored: rebuild them with the same per-kind rotation used
                        // when the animal was bought, so "Cocó" stays "Cocó" after loading.
                        let kind_idx = kind as usize;
                        let name = animal_name(kind, per_kind[kind_idx]);
                        per_kind[kind_idx] += 1;
                        g.animals.push(Animal {
                            kind,
                            name,
                            map: MapId::Farm,
                            x: (29.0 + ((ai * 2) % 9) as f32) * 16.0,
                            y: (8.5 + (ai % 4) as f32) * 16.0,
                            vx: 0.0,
                            vy: 0.0,
                            dir: 0,
                            move_timer: 1.0,
                            anim_phase: 0.0,
                            fed_today: fed,
                            petted_today: false,
                            product_ready: rdy,
                            wool_days: wool,
                            affection: aff,
                            emote_timer: 0.0,
                            emote_kind: 0,
                        });
                    }
                }
                "PLOTS" => {
                    g.farm_plots.fill(FarmPlot::default());
                    for raw in parts.iter().skip(1) {
                        if let Some((idx_s, rest)) = raw.split_once(':') {
                            if let Ok(idx) = idx_s.parse::<usize>() {
                                if idx < g.farm_plots.len() {
                                    let vals: Vec<u8> = rest.split(',').filter_map(|v| v.parse().ok()).collect();
                                    if vals.len() >= 7 {
                                        g.farm_plots[idx] = FarmPlot {
                                            tilled: vals[0] != 0,
                                            watered: vals[1] != 0,
                                            has_crop: vals[2] != 0,
                                            crop: vals[3],
                                            days_grown: vals[4],
                                            harvest_ready: vals[5] != 0,
                                            obstacle: vals[6],
                                        };
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // Preserve crops and gathered objects from older saves where new scenery now sits.
        for idx in 0..g.farm_tiles.len() {
            let plot = &g.farm_plots[idx];
            if matches!(g.farm_tiles[idx], tiles::TREE | tiles::BERRY_BUSH | tiles::HAY_BALE | tiles::BENCH | tiles::LOG_PILE | tiles::SCARECROW)
                && (plot.tilled || plot.has_crop || plot.obstacle != obstacle::NONE)
            {
                g.farm_tiles[idx] = tiles::GRASS;
            }
        }
        g.update_npc_schedules();
        if !g.inv.iter().any(|s| s.item == ITEM_FISHING_ROD) {
            g.add_item(ITEM_FISHING_ROD, 1);
            g.show_toast("🎣 Vara de Pesca adicionada à sua mochila!");
        } else {
            g.show_toast("Progresso carregado com sucesso! 💾");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_text_that_is_not_a_save_without_side_effects() {
        assert_eq!(validate_save(""), Err(SaveError::Empty));
        assert_eq!(validate_save("hello"), Err(SaveError::NotFaz1));
        assert_eq!(validate_save("FAZ1|1|2"), Err(SaveError::TruncatedHeader));
        assert!(Game::from_save("FAZ1|x|0|1|0|360|1|0|1|1|1|1|-1|0|1").is_err());
    }

    #[test]
    fn round_trip_restores_every_persistent_field() {
        let mut g = Game::new();
        g.gold = 4321;
        g.day = 9;
        g.season = Season::Outono;
        g.year = 2;
        g.house_level = 1;
        g.house_style = 2;
        g.tool_levels = [2, 3, 1, 4, 1];
        g.skill_xp = [120, 40, 900, 15];
        g.skill_points = 3;
        g.recipe_unlocks = 0b101;
        g.mine_deepest = 35;
        g.mine_chests = 0b11;
        g.map = MapId::Barn;
        g.px = 8.0 * 16.0;
        g.py = 9.0 * 16.0;
        g.npcs[0].points = 512;
        g.add_item(ITEM_STONE_PATH, 2);
        g.farm_plots[20 * FARM_W + 20] = FarmPlot { tilled: true, watered: true, has_crop: true, crop: 3, days_grown: 2, harvest_ready: false, obstacle: 0 };

        let text = g.export_save();
        let back = Game::from_save(&text).expect("valid save");
        assert_eq!(back.export_save(), text, "export(import(x)) must be stable");
        assert_eq!(back.map, MapId::Barn);
        assert_eq!(back.gold, 4321);
        assert_eq!(back.tool_levels, [2, 3, 1, 4, 1]);
        assert_eq!(back.mine_deepest, 35);
        assert_eq!(back.npcs[0].points, 512);
        assert_eq!(back.farm_plots[20 * FARM_W + 20].crop, 3);
    }

    #[test]
    fn animal_names_survive_save_and_load() {
        let mut g = Game::new();
        g.gold = 50_000;
        g.shop_buy_animal(0);
        g.shop_buy_animal(1);
        let names: Vec<&str> = g.animals.iter().map(|a| a.name).collect();
        let back = Game::from_save(&g.export_save()).unwrap();
        let loaded: Vec<&str> = back.animals.iter().map(|a| a.name).collect();
        assert_eq!(loaded, names);
    }

    #[test]
    fn every_map_round_trips_including_the_mine() {
        for id in 0..=10u8 {
            let mut g = Game::new();
            let map = MapId::from_u8(id);
            if map == MapId::Mine {
                g.enter_mine_floor(17);
                g.px = 10.0 * 16.0;
                g.py = 8.0 * 16.0;
            } else {
                g.map = map;
                let (w, h) = g.map_dims(map);
                g.px = (w as f32 / 2.0) * 16.0;
                g.py = (h as f32 / 2.0) * 16.0;
            }
            let back = Game::from_save(&g.export_save()).unwrap();
            assert_eq!(back.map, map, "map {id}");
            assert_eq!((back.px as i32, back.py as i32), (g.px as i32, g.py as i32));
            if map == MapId::Mine {
                assert_eq!(back.mine_floor, 17);
                assert_eq!(back.mine_tiles, g.mine_tiles);
            }
        }
    }
}
