//! Consultas ao grid de tiles de cada mapa: dimensões, leitura de tile, vizinhança (auto-tiling)
//! e solidez — a base de colisão, picking e renderização.

use super::*;
use crate::tiles::{self, obstacle};

impl Game {
    pub fn map_dims(&self, map: MapId) -> (usize, usize) {
        match map {
            MapId::Farm => (FARM_W, FARM_H),
            MapId::Town => (TOWN_W, TOWN_H),
            MapId::Mountain => (MOUNTAIN_W, MOUNTAIN_H),
            MapId::Mine => (MINE_W, MINE_H),
            _ => (INDOOR_W, INDOOR_H),
        }
    }

    pub fn get_tile(&self, map: MapId, tx: i32, ty: i32) -> u8 {
        let (w, h) = self.map_dims(map);
        if tx < 0 || ty < 0 || tx >= w as i32 || ty >= h as i32 {
            return tiles::TREE;
        }
        let idx = (ty as usize) * w + (tx as usize);
        match map {
            MapId::Farm => self.farm_tiles[idx],
            MapId::Town => self.town_tiles[idx],
            MapId::Mountain => self.mountain_tiles[idx],
            MapId::Farmhouse => self.indoor_tiles[0][idx],
            MapId::GeneralStore => self.indoor_tiles[1][idx],
            MapId::RanchShop => self.indoor_tiles[2][idx],
            MapId::Blacksmith => self.indoor_tiles[3][idx],
            MapId::Tavern => self.indoor_tiles[4][idx],
            MapId::Barn => self.indoor_tiles[5][idx],
            MapId::Coop => self.indoor_tiles[6][idx],
            MapId::Mine => self.mine_tiles[idx],
        }
    }

    pub fn tile_neighbors(&self, map: MapId, tx: i32, ty: i32, tile: u8) -> u8 {
        let same = |nt: u8| -> bool {
            match tile {
                tiles::DIRT_PATH => matches!(nt, tiles::DIRT_PATH | tiles::COBBLESTONE | tiles::DOOR_MAT),
                tiles::COBBLESTONE => matches!(nt, tiles::DIRT_PATH | tiles::COBBLESTONE | tiles::WOOD_FLOOR | tiles::DOOR_MAT | tiles::FOUNTAIN),
                tiles::WATER => matches!(nt, tiles::WATER | tiles::WOOD_FLOOR),
                tiles::FENCE => matches!(nt, tiles::FENCE | tiles::WALL),
                _ => nt == tile,
            }
        };
        let mut m = 0u8;
        if same(self.get_tile(map, tx, ty - 1)) { m |= 1; }
        if same(self.get_tile(map, tx + 1, ty)) { m |= 2; }
        if same(self.get_tile(map, tx, ty + 1)) { m |= 4; }
        if same(self.get_tile(map, tx - 1, ty)) { m |= 8; }
        m
    }

    pub fn soil_neighbors(&self, tx: i32, ty: i32) -> u8 {
        let is_t = |x: i32, y: i32| -> bool {
            if x < 0 || y < 0 || x >= FARM_W as i32 || y >= FARM_H as i32 {
                return false;
            }
            self.farm_plots[(y as usize) * FARM_W + (x as usize)].tilled
        };
        let mut m = 0u8;
        if is_t(tx, ty - 1) { m |= 1; }
        if is_t(tx + 1, ty) { m |= 2; }
        if is_t(tx, ty + 1) { m |= 4; }
        if is_t(tx - 1, ty) { m |= 8; }
        m
    }

    pub fn is_solid(&self, map: MapId, tx: i32, ty: i32) -> bool {
        let (w, h) = self.map_dims(map);
        if tx < 0 || ty < 0 || tx >= w as i32 || ty >= h as i32 {
            // Allow edge exits on Farm East and Town West!
            if map == MapId::Farm && tx >= w as i32 && (14..=17).contains(&ty) {
                return false;
            }
            if map == MapId::Town && tx < 0 && (14..=17).contains(&ty) {
                return false;
            }
            if map == MapId::Mountain && tx < 0 && (14..=17).contains(&ty) {
                return false;
            }
            return true;
        }
        let t = self.get_tile(map, tx, ty);
        if matches!(
            t,
            tiles::WATER
                | tiles::FENCE
                | tiles::WALL
                | tiles::COUNTER
                | tiles::SHIPPING_BIN
                | tiles::WELL
                | tiles::TROUGH
                | tiles::BED
                | tiles::STREETLAMP
                | tiles::TREE
                | tiles::FOUNTAIN
                | tiles::NESTING_BOX
                | tiles::BERRY_BUSH..=tiles::POTTED_PLANT
                | tiles::BENCH
                | tiles::LOG_PILE
                | tiles::RAISED_PLANTER..=tiles::SPRINKLER_PLUS
                | tiles::DECOR_FENCE
                | tiles::DECOR_TABLE..=tiles::DECOR_LAMP
                | tiles::CAVE_WALL..=tiles::CRYSTAL_VEIN
                | tiles::CHEST
                | tiles::CLIFF
                | tiles::SIGN
                | tiles::STOVE
        ) {
            return true;
        }
        if map == MapId::Farm {
            let obs = self.farm_plots[(ty as usize) * FARM_W + (tx as usize)].obstacle;
            if matches!(obs, obstacle::STONE | obstacle::BRANCH | obstacle::ORE_ROCK) {
                return true; // Rocks & branches block walking until cleared!
            }
        }
        false
    }
}
