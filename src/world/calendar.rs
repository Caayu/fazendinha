//! A virada do dia (`Game::advance_day`): pagamento da caixa de envio, calendário e clima,
//! crescimento das culturas, produção dos animais e o resumo da manhã.

use super::*;
use crate::tiles::{self, obstacle};

impl Game {
    pub fn advance_day(&mut self, passed_out: bool) {
        self.buff_kind = BUFF_NONE;
        self.buff_minutes = 0.0;
        self.kitchen_open = false;
        // Settle Shipping Bin earnings!
        let shipped = self.pending_shipping_gold;
        self.last_shipped_gold = shipped;
        self.gold += shipped;
        self.total_earned += shipped;
        self.pending_shipping_gold = 0;

        // Advance calendar (14 days per season)
        self.day += 1;
        if self.day > 14 {
            self.day = 1;
            let next_s = (self.season as u8 + 1) & 3;
            self.season = Season::from_u8(next_s);
            if self.season == Season::Primavera {
                self.year += 1;
            }
        }

        // Roll weather
        let wr = self.rand_u32() % 100;
        self.weather = if wr < 58 {
            Weather::Sunny
        } else if wr < 80 {
            Weather::Breezy
        } else {
            Weather::Rainy
        };

        // Grow watered crops & update soil
        let mut ripe_count = 0u32;
        for idx in 0..(FARM_W * FARM_H) {
            let p = &mut self.farm_plots[idx];
            if p.has_crop {
                if p.watered {
                    if let Some(ck) = CropKind::from_u8(p.crop) {
                        let def = ck.def();
                        if !p.harvest_ready {
                            p.days_grown = p.days_grown.saturating_add(1);
                            if p.days_grown >= def.days_to_grow {
                                p.harvest_ready = true;
                            }
                        }
                    }
                }
                if p.harvest_ready {
                    ripe_count += 1;
                }
            }
            p.watered = self.weather == Weather::Rainy && p.tilled;
        }
        self.water_with_sprinklers();

        // Spawn occasional new forage / tall grass
        for _ in 0..5 {
            let rx = (self.rand_u32() as usize) % (FARM_W - 4) + 2;
            let ry = (self.rand_u32() as usize) % (FARM_H - 4) + 2;
            let idx = ry * FARM_W + rx;
            if self.farm_tiles[idx] == tiles::GRASS && !self.farm_plots[idx].tilled && self.farm_plots[idx].obstacle == obstacle::NONE {
                self.farm_plots[idx].obstacle = if (self.rand_u32() & 1) == 0 { obstacle::TALL_GRASS } else { obstacle::WILDFLOWER };
            }
        }

        // Update Livestock overnight!
        let mut eggs_laid = 0u32;
        for i in 0..self.animals.len() {
            let fed = self.animals[i].fed_today || self.trough_feed > 0;
            if !self.animals[i].fed_today && self.trough_feed > 0 {
                self.trough_feed -= 1;
            }
            self.animals[i].fed_today = self.trough_feed > 0;
            self.animals[i].petted_today = false;

            if fed {
                self.animals[i].affection = (self.animals[i].affection + 10).min(500);
                match self.animals[i].kind {
                    AnimalKind::Chicken => {
                        let high = self.animals[i].affection >= 350;
                        // Place egg inside Galinheiro nest front row (3..=7, y=3) first, then pasture!
                        let mut placed = false;
                        for cx in 3..=7 {
                            let cidx = 3 * INDOOR_W + cx;
                            if self.coop_eggs[cidx] == 0 {
                                self.coop_eggs[cidx] = if high { 2 } else { 1 };
                                placed = true;
                                eggs_laid += 1;
                                break;
                            }
                        }
                        if !placed {
                            self.add_item(if high { ITEM_GOLDEN_EGG } else { ITEM_EGG }, 1);
                            eggs_laid += 1;
                        }
                    }
                    AnimalKind::Cow => {
                        self.animals[i].product_ready = true;
                    }
                    AnimalKind::Sheep => {
                        if self.animals[i].wool_days > 0 {
                            self.animals[i].wool_days -= 1;
                        }
                        self.animals[i].product_ready = self.animals[i].wool_days == 0;
                    }
                }
            }
        }

        // Reset NPC daily flags
        for n in self.npcs.iter_mut() {
            n.talked_today = false;
            n.gifted_today = false;
        }

        // Spouse morning gift!
        let mut spouse_note = String::new();
        if let Some(sid) = self.married_to {
            if (self.rand_u32() % 2) == 0 {
                self.add_item(ITEM_OMELET, 1);
                spouse_note = format!(" • {} preparou um Omelete Dourado para você! ❤️", NPCS[sid].name);
            }
        }

        // Wake up at 06:00 AM inside Farmhouse!
        self.minutes = 360.0;
        self.energy = if passed_out { (self.max_energy * 3) / 4 } else { self.max_energy };
        self.map = MapId::Farmhouse;
        self.px = 4.2 * 16.0;
        self.py = 4.5 * 16.0;
        self.pdir = 0;
        self.active_shop = 0;
        self.active_dialogue_npc = -1;
        self.update_npc_schedules();
        self.push_sfx(SFX_COIN);

        self.morning_summary = format!(
            "Dia {} de {} (Ano {}) • Clima: {}{} • Caixa de Envio: +{}g • Colheitas prontas: {} • Ovos novos: {}{}",
            self.day,
            self.season.name(),
            self.year,
            self.weather.name(),
            if self.weather == Weather::Rainy { " (Plantações regadas pela chuva!)" } else { "" },
            shipped,
            ripe_count,
            eggs_laid,
            spouse_note
        );
    }
}
