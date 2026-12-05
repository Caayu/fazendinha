//! Lavoura e coleta: área das ferramentas, efeito de cada ferramenta no tile, colheita, coleta de
//! ovos e flores e a caixa de envio.

use super::*;
use crate::progression::{NODE_HARVEST_HANDS, SKILL_FARMING};
use crate::tiles::{self, obstacle};

impl Game {
    pub(super) fn compute_tool_area(&self, tx: i32, ty: i32, item: u16, tier: u8) -> Vec<(i32, i32)> {
        let mut out = Vec::with_capacity(9);
        out.push((tx, ty));
        if matches!(item, ITEM_HOE | ITEM_WATERING_CAN | ITEM_SCYTHE) && tier >= 2 {
            let (dx, dy) = match self.pdir {
                0 => (0, 1),
                1 => (0, -1),
                2 => (-1, 0),
                _ => (1, 0),
            };
            // Copper (2): 3 tiles in a line!
            out.push((tx + dx, ty + dy));
            out.push((tx + dx * 2, ty + dy * 2));
            // Silver+ (3+): 3x2 / 3x3 area!
            if tier >= 3 {
                let (px, py) = (-dy, dx);
                for step in 0..=2 {
                    if step == 2 && tier < 4 {
                        break;
                    }
                    out.push((tx + dx * step + px, ty + dy * step + py));
                    out.push((tx + dx * step - px, ty + dy * step - py));
                }
            }
        }
        out
    }

    pub(super) fn apply_tool_on_tile(&mut self, item: u16, _tier: u8, tx: i32, ty: i32) -> bool {
        if item == ITEM_PICKAXE && self.retrieve_decoration(tx, ty) { return true; }
        if self.map != MapId::Farm || tx < 1 || ty < 1 || tx >= (FARM_W as i32 - 1) || ty >= (FARM_H as i32 - 1) {
            return false;
        }
        let idx = (ty as usize) * FARM_W + (tx as usize);
        let tile = self.farm_tiles[idx];
        let wx = (tx * 16 + 8) as f32;
        let wy = (ty * 16 + 8) as f32;

        match item {
            ITEM_HOE => {
                self.push_sfx(SFX_HOE);
                // Prevent tilling inside fenced animal pasture (x 26..=40, y 3..=13)
                if tile == tiles::GRASS && !((26..=40).contains(&tx) && (3..=13).contains(&ty)) {
                    let obs = self.farm_plots[idx].obstacle;
                    if obs == obstacle::NONE && !self.farm_plots[idx].tilled {
                        self.farm_plots[idx].tilled = true;
                        if self.weather == Weather::Rainy {
                            self.farm_plots[idx].watered = true;
                        }
                        self.spawn_particles(wx, wy, 5, hex(0x8F5D38), 0);
                        // Small chance to unearth bonus gold coin or ore!
                        if (self.rand_u32() % 35) == 0 {
                            self.gold += 15;
                            self.show_toast("Achou +15g enterrados na terra!");
                        }
                        return true;
                    }
                }
                false
            }
            ITEM_WATERING_CAN => {
                if self.water_charges <= 0 {
                    self.show_toast("Regador vazio! Recarregue no Poço ou Lago!");
                    self.push_sfx(SFX_ERROR);
                    return false;
                }
                if self.farm_plots[idx].tilled {
                    let was_dry = !self.farm_plots[idx].watered;
                    self.farm_plots[idx].watered = true;
                    self.water_charges = (self.water_charges - 1).max(0);
                    self.push_sfx(SFX_WATER);
                    self.spawn_particles(wx, wy, 6, hex(0x5CC8FF), 2);
                    return was_dry;
                }
                false
            }
            ITEM_AXE => {
                self.push_sfx(SFX_CHOP);
                if self.farm_plots[idx].obstacle == obstacle::BRANCH {
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    self.add_item(ITEM_WOOD, 2);
                    self.spawn_particles(wx, wy, 8, hex(0xB57845), 0);
                    return true;
                } else if self.farm_plots[idx].obstacle == obstacle::WEED {
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    self.spawn_particles(wx, wy, 5, hex(0x59B548), 0);
                    return true;
                }
                false
            }
            ITEM_PICKAXE => {
                self.push_sfx(SFX_PICK);
                if self.retrieve_structure(tx, ty) { return true; }
                let obs = self.farm_plots[idx].obstacle;
                if obs == obstacle::STONE {
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    self.add_item(ITEM_STONE, 2);
                    self.spawn_particles(wx, wy, 8, hex(0x9BA4B5), 0);
                    return true;
                } else if obs == obstacle::ORE_ROCK {
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    self.add_item(ITEM_STONE, 1);
                    self.add_item(ITEM_ORE, 2);
                    self.spawn_particles(wx, wy, 10, hex(0xFFA03B), 4);
                    self.show_toast("+2 Minérios Brilhantes coletados!");
                    return true;
                } else if self.farm_plots[idx].tilled && !self.farm_plots[idx].has_crop {
                    self.farm_plots[idx].tilled = false;
                    self.farm_plots[idx].watered = false;
                    return true;
                }
                false
            }
            ITEM_SCYTHE => {
                self.push_sfx(SFX_SCYTHE);
                let obs = self.farm_plots[idx].obstacle;
                if obs == obstacle::TALL_GRASS {
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    self.add_item(ITEM_FODDER, 2);
                    self.spawn_particles(wx, wy, 7, hex(0x8BE05C), 0);
                    return true;
                } else if obs == obstacle::WEED {
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    if (self.rand_u32() & 3) == 0 {
                        let seed_off = (self.rand_u32() % 4) as u16;
                        self.add_item(ITEM_SEED_BASE + seed_off, 1);
                        self.show_toast("Achou uma Semente Silvestre cortando o mato!");
                    }
                    self.spawn_particles(wx, wy, 6, hex(0x59B548), 0);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    pub(super) fn try_harvest_or_pickup(&mut self, tx: i32, ty: i32) -> bool {
        if self.map == MapId::Coop && tx >= 0 && ty >= 0 && (tx as usize) < INDOOR_W && (ty as usize) < INDOOR_H {
            let cidx = (ty as usize) * INDOOR_W + (tx as usize);
            let eg = self.coop_eggs[cidx];
            if eg > 0 {
                self.coop_eggs[cidx] = 0;
                let it = if eg == 2 { ITEM_GOLDEN_EGG } else { ITEM_EGG };
                self.add_item(it, 1);
                self.push_sfx(SFX_HARVEST);
                self.spawn_particles((tx * 16 + 8) as f32, (ty * 16 + 8) as f32, 7, hex(0xFFF3B0), 4);
                self.show_toast(&format!("{} coletado no Galinheiro! 🥚", item_name(it)));
                return true;
            }
            return false;
        }
        if self.map != MapId::Farm || tx < 0 || ty < 0 || (tx as usize) >= FARM_W || (ty as usize) >= FARM_H {
            return false;
        }
        let idx = (ty as usize) * FARM_W + (tx as usize);
        let wx = (tx * 16 + 8) as f32;
        let wy = (ty * 16 + 8) as f32;

        if self.farm_plots[idx].obstacle == obstacle::EGG {
            self.farm_plots[idx].obstacle = obstacle::NONE;
            self.add_item(ITEM_EGG, 1);
            self.push_sfx(SFX_HARVEST);
            self.spawn_particles(wx, wy, 7, hex(0xFFF3B0), 4);
            self.show_toast("Ovo Fresco coletado! 🥚");
            return true;
        }
        if self.farm_plots[idx].obstacle == obstacle::WILDFLOWER {
            self.farm_plots[idx].obstacle = obstacle::NONE;
            self.add_item(ITEM_WILDFLOWER, 1);
            self.push_sfx(SFX_HARVEST);
            self.spawn_particles(wx, wy, 6, hex(0xFF85AD), 4);
            self.show_toast("Flor Silvestre colhida! 🌸");
            return true;
        }
        if self.farm_plots[idx].has_crop && self.farm_plots[idx].harvest_ready {
            if let Some(kind) = CropKind::from_u8(self.farm_plots[idx].crop) {
                let def = kind.def();
                let span = (def.harvest_max - def.harvest_min + 1) as u32;
                let qty = def.harvest_min as u16 + (self.rand_u32() % span) as u16
                    + self.has_node(NODE_HARVEST_HANDS) as u16 + self.scarecrow_near(tx, ty) as u16
                    + self.buff_active(BUFF_HARVEST) as u16;
                let item_id = ITEM_CROP_BASE + kind as u16;
                if !self.add_item(item_id, qty) {
                    self.show_toast("Mochila cheia! Venda itens na Caixa de Envio!");
                    self.push_sfx(SFX_ERROR);
                    return true;
                }
                if def.regrow_days > 0 {
                    // Regrowing crop stays planted!
                    self.farm_plots[idx].harvest_ready = false;
                    self.farm_plots[idx].days_grown = def.days_to_grow.saturating_sub(def.regrow_days);
                } else {
                    self.farm_plots[idx].has_crop = false;
                    self.farm_plots[idx].harvest_ready = false;
                    self.farm_plots[idx].days_grown = 0;
                }
                self.push_sfx(SFX_HARVEST);
                let xp = 14 + qty as u32 * 4;
                self.spawn_particles(wx, wy, 10, hex(0xFFE566), 4);
                self.show_toast(&format!("Colheu {}x {}! 🌾 +{} XP", qty, def.name, xp));
                self.gain_skill_xp(SKILL_FARMING, xp);
                return true;
            }
        }
        false
    }

    pub(super) fn ship_selected_item(&mut self) {
        let item = self.inv[self.selected_slot].item;
        let price = item_sell_price(item, self.season);
        if item == ITEM_NONE || item_is_tool(item) || price == 0 {
            self.show_toast("Selecione uma colheita, ovo, leite ou recurso para enviar!");
            self.push_sfx(SFX_ERROR);
            return;
        }
        let name = item_name(item);
        self.consume_slot(self.selected_slot, 1);
        self.pending_shipping_gold += price;
        self.push_sfx(SFX_COIN);
        self.spawn_particles(self.px, self.py - 8.0, 8, hex(0xFFD23F), 4);
        self.show_toast(&format!(
            "Enviou {} (+{}g amanhã! Total na caixa: {}g)",
            name, price, self.pending_shipping_gold
        ));
    }
}

#[cfg(test)]
mod progression_tests {
    use super::*;

    #[test]
    fn harvesting_near_scarecrow_gives_extra_crop_and_xp() {
        let mut game = Game::new();
        let (tx, ty) = (10, 10);
        let idx = ty as usize * FARM_W + tx as usize;
        game.farm_plots[idx] = FarmPlot {
            tilled: true, watered: true, has_crop: true,
            crop: CropKind::Turnip as u8, days_grown: 4,
            harvest_ready: true, obstacle: 0,
        };
        game.structures.push(PlacedStructure { x: 11, y: 10, kind: 0 });
        let before = game.item_count(ITEM_CROP_BASE);
        assert!(game.try_harvest_or_pickup(tx, ty));
        assert_eq!(game.item_count(ITEM_CROP_BASE), before + 2);
        assert_eq!(game.skill_xp[0], 22);
    }
}
