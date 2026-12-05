use crate::types::*;
use crate::cooking::BUFF_MINING;
use crate::progression::{NODE_LAPIDARY, NODE_MOUNTAIN_ECHO, NODE_PROSPECTOR_EYE, SKILL_MINING};
use crate::render::hex;
use crate::tiles;
use crate::world::{Game, SFX_COIN, SFX_DOOR, SFX_ERROR, SFX_PICK, SFX_UPGRADE};

pub const MINE_W: usize = 36;
pub const MINE_H: usize = 26;
pub const MINE_FLOORS: u16 = 100;
pub const MINE_ENTRY: (usize, usize) = (3, 3);
pub const MINE_STAIRS: (usize, usize) = (32, 22);

// 41 floor, 42 wall, 43 stone, 44 ore, 45 gem, 46 crystal,
// 47 lift, 48 stairs, 49 chest, 50 sealed stairs, 51 mushroom.
fn mix(mut v: u32) -> u32 {
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846ca68b);
    v ^ (v >> 16)
}

pub fn mine_biome(floor: u16) -> &'static str {
    match floor {
        1..=25 => "Galerias de Musgo",
        26..=50 => "Veios de Âmbar",
        51..=75 => "Abismo Azul",
        _ => "Coração da Montanha",
    }
}

impl Game {
    pub fn mine_stairs_needed(&self) -> u8 {
        if self.has_node(NODE_MOUNTAIN_ECHO) { 4 } else { 7 }
    }

    pub fn generate_mine_floor(&mut self) {
        for y in 0..MINE_H {
            for x in 0..MINE_W {
                let idx = y * MINE_W + x;
                self.mine_damage[idx] = 0;
                if x == 0 || y == 0 || x == MINE_W - 1 || y == MINE_H - 1 {
                    self.mine_tiles[idx] = tiles::CAVE_WALL;
                    continue;
                }
                let near_entry = x <= 6 && y <= 6;
                let near_stairs = x >= MINE_STAIRS.0 - 2 && y >= MINE_STAIRS.1 - 2;
                let near_chest = (x as i32 - 18).abs() <= 2 && (y as i32 - 13).abs() <= 2;
                let route = (y == 4 && (3..=18).contains(&x))
                    || (x == 18 && (4..=17).contains(&y))
                    || (y == 17 && (18..=32).contains(&x))
                    || (x == 32 && (17..=22).contains(&y));
                let h = mix(self.mine_seed ^ (self.mine_floor as u32).wrapping_mul(0x9e3779b9)
                    ^ (x as u32).wrapping_mul(0x85ebca6b) ^ (y as u32).wrapping_mul(0xc2b2ae35));
                let roll = h % 100;
                let cluster_x = (x + self.mine_floor as usize % 5) % 10;
                let cluster_y = (y + self.mine_floor as usize % 3) % 8;
                let wall_cluster = cluster_x < 3 && cluster_y < 2
                    && mix(self.mine_seed ^ ((x / 10) as u32) ^ ((y / 8) as u32).wrapping_mul(7919)) % 4 != 0;
                self.mine_tiles[idx] = if near_entry || near_stairs || route || (self.mine_floor % 10 == 0 && near_chest) {
                    tiles::CAVE_FLOOR
                } else if wall_cluster {
                    tiles::CAVE_WALL
                } else if roll < 13 {
                    tiles::ROCK
                } else if roll < 20 {
                    tiles::ORE_VEIN
                } else if roll < 23 && self.mine_floor >= 12 {
                    tiles::GEM_VEIN
                } else if roll < 25 && self.mine_floor >= 45 {
                    tiles::CRYSTAL_VEIN
                } else if roll == 99 {
                    tiles::MUSHROOM
                } else {
                    tiles::CAVE_FLOOR
                };
            }
        }
        self.mine_tiles[MINE_ENTRY.1 * MINE_W + MINE_ENTRY.0] = tiles::LIFT;
        if self.mine_floor < MINE_FLOORS {
            self.mine_tiles[MINE_STAIRS.1 * MINE_W + MINE_STAIRS.0] =
                if self.mine_broken >= self.mine_stairs_needed() { tiles::STAIRS_OPEN } else { tiles::STAIRS_SEALED };
        }
        if self.mine_floor % 10 == 0 {
            let bit = 1 << (self.mine_floor / 10 - 1);
            if self.mine_chests & bit == 0 {
                self.mine_tiles[13 * MINE_W + 18] = tiles::CHEST;
            }
        }
    }

    pub fn enter_mine_floor(&mut self, floor: u16) {
        self.mine_floor = floor.clamp(1, MINE_FLOORS);
        self.mine_deepest = self.mine_deepest.max(self.mine_floor);
        self.mine_seed = self.rand_u32();
        self.mine_broken = 0;
        self.generate_mine_floor();
        self.map = MapId::Mine;
        self.px = 3.5 * 16.0;
        self.py = 4.4 * 16.0;
        self.pdir = 0;
        self.push_sfx(SFX_DOOR);
        if self.mine_floor % 5 == 0 {
            self.show_toast(&format!("Andar {} descoberto! Elevador liberado.", self.mine_floor));
        } else {
            self.show_toast(&format!("Andar {} · {}. Quebre rochas para abrir a escada!", self.mine_floor, mine_biome(self.mine_floor)));
        }
    }

    pub fn leave_mine(&mut self) {
        self.map = MapId::Mountain;
        self.px = 24.5 * 16.0;
        self.py = 12.5 * 16.0;
        self.pdir = 2;
        self.push_sfx(SFX_DOOR);
        self.show_toast("De volta à Montanha da Mina.");
    }

    pub fn travel_mine(&mut self, floor: u16) -> bool {
        if self.map != MapId::Mine && self.map != MapId::Mountain { return false; }
        if floor == 0 {
            if self.map == MapId::Mine { self.leave_mine(); return true; }
            return false;
        }
        if floor > self.mine_deepest || floor > MINE_FLOORS || (floor != 1 && floor % 5 != 0) {
            self.push_sfx(SFX_ERROR);
            return false;
        }
        self.enter_mine_floor(floor);
        true
    }

    pub fn mine_hit(&mut self, tx: i32, ty: i32) -> bool {
        if self.map != MapId::Mine || tx < 1 || ty < 1 || tx >= MINE_W as i32 - 1 || ty >= MINE_H as i32 - 1 {
            return false;
        }
        let idx = ty as usize * MINE_W + tx as usize;
        let tile = self.mine_tiles[idx];
        if !(tiles::ROCK..=tiles::CRYSTAL_VEIN).contains(&tile) { return false; }
        let item = match tile { tiles::ROCK => ITEM_STONE, tiles::ORE_VEIN if self.mine_floor >= 26 => ITEM_IRON, tiles::ORE_VEIN => ITEM_ORE, tiles::GEM_VEIN => ITEM_GEM, _ => ITEM_CRYSTAL };
        if !self.inv.iter().any(|slot| slot.item == item || slot.item == ITEM_NONE) {
            self.show_toast("Mochila cheia! Guarde ou venda itens antes de minerar.");
            self.push_sfx(SFX_ERROR);
            return true;
        }
        let cost = if self.buff_active(crate::cooking::BUFF_VIGOR) { 1 } else { 2 };
        if self.energy < cost {
            self.show_toast("Sem energia para minerar! Coma algo ou descanse.");
            self.push_sfx(SFX_ERROR);
            return true;
        }
        let strength = 1 + u8::from(self.tool_levels[3] >= 3) + u8::from(self.tool_levels[3] >= 5);
        let toughness = match tile { tiles::ROCK => 1, tiles::ORE_VEIN => 2, _ => 3 };
        self.mine_damage[idx] = self.mine_damage[idx].saturating_add(strength);
        self.energy -= cost;
        self.swing_timer = 0.32;
        self.push_sfx(SFX_PICK);
        let wx = (tx * 16 + 8) as f32;
        let wy = (ty * 16 + 8) as f32;
        self.spawn_particles(wx, wy, 7, hex(0xB9A4D4), 0);
        if self.mine_damage[idx] < toughness {
            self.show_toast("A rocha rachou! Mais um golpe de picareta.");
            return true;
        }
        self.mine_tiles[idx] = tiles::CAVE_FLOOR;
        self.mine_damage[idx] = 0;
        self.mine_broken = self.mine_broken.saturating_add(1);
        let extra = if (tile == tiles::ORE_VEIN && self.has_node(NODE_PROSPECTOR_EYE) && self.rand_u32() % 4 == 0)
            || (tile >= tiles::GEM_VEIN && self.has_node(NODE_LAPIDARY) && self.rand_u32() % 3 == 0) { 1 } else { 0 };
        let amount = 1 + extra + u16::from(tile == tiles::ORE_VEIN && self.buff_active(BUFF_MINING));
        self.add_item(item, amount);
        self.gain_skill_xp(SKILL_MINING, if tile == tiles::ROCK { 6 } else { 12 });
        if tile >= tiles::GEM_VEIN { self.push_sfx(SFX_COIN); }
        if self.mine_floor < MINE_FLOORS && self.mine_broken >= self.mine_stairs_needed()
            && self.mine_tiles[MINE_STAIRS.1 * MINE_W + MINE_STAIRS.0] == tiles::STAIRS_SEALED {
            self.mine_tiles[MINE_STAIRS.1 * MINE_W + MINE_STAIRS.0] = tiles::STAIRS_OPEN;
            self.push_sfx(SFX_UPGRADE);
            self.show_toast(&format!("Escada revelada! Vá até o sudeste do andar {}.", self.mine_floor));
        } else {
            self.show_toast(&format!("+{} {} · {}/{} rochas para a escada", amount, item_name(item), self.mine_broken.min(self.mine_stairs_needed()), self.mine_stairs_needed()));
        }
        true
    }

    pub fn mine_interact_tile(&mut self, tx: i32, ty: i32) -> bool {
        if self.map != MapId::Mine || tx < 0 || ty < 0 || tx >= MINE_W as i32 || ty >= MINE_H as i32 { return false; }
        let idx = ty as usize * MINE_W + tx as usize;
        match self.mine_tiles[idx] {
            tiles::CHEST => {
                let bit = 1 << (self.mine_floor / 10 - 1);
                let item = if self.mine_floor >= 50 { ITEM_CRYSTAL } else { ITEM_GEM };
                if !self.inv.iter().any(|slot| slot.item == item || slot.item == ITEM_NONE) {
                    self.show_toast("Mochila cheia! Volte ao baú depois de liberar espaço.");
                    return true;
                }
                self.mine_chests |= bit;
                self.mine_tiles[idx] = tiles::CAVE_FLOOR;
                self.add_item(item, 2);
                let bonus = 100 + self.mine_floor as u32 * 20;
                self.gold = self.gold.saturating_add(bonus);
                self.energy = (self.energy + 30).min(self.max_energy);
                self.gain_skill_xp(SKILL_MINING, 40);
                self.push_sfx(SFX_UPGRADE);
                self.show_toast(&format!("Baú do andar {}: 2 {} + {}g + 30 energia!", self.mine_floor, item_name(item), bonus));
                true
            }
            tiles::MUSHROOM => {
                if self.add_item(ITEM_CAVE_MUSHROOM, 1) {
                    self.mine_tiles[idx] = tiles::CAVE_FLOOR;
                    self.push_sfx(SFX_COIN);
                    self.show_toast("Cogumelo Luminoso coletado! Recupera energia.");
                } else {
                    self.show_toast("Mochila cheia!");
                }
                true
            }
            tiles::STAIRS_SEALED => {
                self.show_toast(&format!("Quebre {}/{} rochas para revelar a escada.", self.mine_stairs_needed() - self.mine_broken.min(self.mine_stairs_needed()), self.mine_stairs_needed()));
                true
            }
            _ => false,
        }
    }
}
