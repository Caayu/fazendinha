//! Pesca: escolha da água, arremesso, sorteio da espécie, espera da mordida e o minijogo da
//! barra de captura.

use super::*;
use crate::progression::{NODE_GENEROUS_ANGLER, NODE_STEADY_HAND, NODE_TREASURE_HUNTER, SKILL_FISHING};
use crate::tiles;

impl Game {
    pub fn find_cast_water_tile(&self, target_tx: i32, target_ty: i32) -> Option<(i32, i32, u8)> {
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        if target_tx >= 0 && target_ty >= 0 && (target_tx - ptx).abs() <= 4 && (target_ty - pty).abs() <= 4 {
            let t = self.get_tile(self.map, target_tx, target_ty);
            if matches!(t, tiles::WATER | tiles::FOUNTAIN) {
                return Some((target_tx, target_ty, t));
            }
        }
        let (dx, dy) = match self.pdir {
            0 => (0, 1),
            1 => (0, -1),
            2 => (-1, 0),
            _ => (1, 0),
        };
        for dist in [2, 3, 1, 4] {
            let wx = ptx + dx * dist;
            let wy = pty + dy * dist;
            let t = self.get_tile(self.map, wx, wy);
            if matches!(t, tiles::WATER | tiles::FOUNTAIN) {
                return Some((wx, wy, t));
            }
        }
        None
    }

    pub(super) fn try_cast_fishing_rod(&mut self, target_tx: i32, target_ty: i32) {
        if let Some((wtx, wty, wtile)) = self.find_cast_water_tile(target_tx, target_ty) {
            let cost = if self.buff_active(BUFF_VIGOR) { 3 } else { 4 };
            if self.energy < cost {
                self.show_toast("Sem energia para pescar! Coma algo ou descanse!");
                self.push_sfx(SFX_ERROR);
                return;
            }
            self.energy -= cost;
            let ptx = (self.px as i32) >> 4;
            let pty = (self.py as i32) >> 4;
            if (wtx - ptx).abs() > (wty - pty).abs() {
                self.pdir = if wtx > ptx { 3 } else { 2 };
            } else {
                self.pdir = if wty > pty { 0 } else { 1 };
            }

            // Roll fish species based on habitat, weather & night!
            let r = self.rand_u32() % 100;
            let night_or_rain = self.weather == Weather::Rainy || self.minutes >= 1080.0;
            let fish_idx = if r < 10 {
                7 // Rei Dourado!
            } else if night_or_rain && r < 48 {
                6 // Enguia da Chuva!
            } else if wtile == tiles::FOUNTAIN {
                if r < 65 { 3 } else { 0 } // Carpa Rosada na Fonte!
            } else if self.map == MapId::Town {
                if r < 42 {
                    2 // Truta Arco-Íris
                } else if r < 72 {
                    5 // Salmão Rubi
                } else if r < 88 {
                    4 // Tucunaré Dourado
                } else {
                    0
                }
            } else {
                // Farm Pond
                if r < 38 {
                    1 // Tilápia do Vale
                } else if r < 65 {
                    0 // Lambari Prateado
                } else if r < 84 {
                    3 // Carpa Rosada
                } else {
                    4 // Tucunaré Dourado
                }
            };

            let bx = (wtx * 16 + 8) as f32;
            let by = (wty * 16 + 8) as f32;
            self.fishing = FishingState {
                mode: FishingMode::WaitingBite,
                bobber_x: bx,
                bobber_y: by,
                timer: 1.1 + ((self.rand_u32() % 14) as f32) * 0.1,
                fish_idx,
                bar_pos: 0.12,
                bar_vel: 0.0,
                bar_size: if self.has_node(NODE_STEADY_HAND) { 0.39 } else { 0.30 }
                    + if self.buff_active(BUFF_FISHING) { 0.10 } else { 0.0 },
                fish_pos: 0.22,
                fish_vel: 0.0,
                fish_target: 0.55,
                fish_ai_timer: 0.6,
                progress: 0.36,
                has_treasure: (self.rand_u32() % 100) < if self.has_node(NODE_TREASURE_HUNTER) { 60 } else { 35 },
                treasure_pos: 0.20 + ((self.rand_u32() % 60) as f32) * 0.01,
                treasure_prog: 0.0,
                treasure_claimed: false,
                reel_hold: false,
            };
            self.push_sfx(SFX_WATER);
            self.spawn_particles(bx, by, 8, hex(0x8CD6FF), 2);
            self.show_toast("🎣 Boia na água! Aperte Espaço ou Clique quando surgir '!'");
        } else {
            self.show_toast("Chegue perto do Lago, Rio ou Fonte para arremessar a Vara de Pesca!");
            self.push_sfx(SFX_ERROR);
        }
    }

    pub fn start_fishing_minigame(&mut self) {
        self.fishing.mode = FishingMode::Reeling;
        self.fishing.progress = 0.36;
        self.fishing.bar_pos = 0.12;
        self.fishing.bar_vel = 0.0;
        self.fishing.fish_pos = 0.24;
        self.push_sfx(SFX_HARVEST);
    }

    pub(super) fn tick_fishing(&mut self, dt: f32) {
        match self.fishing.mode {
            FishingMode::WaitingBite => {
                // Waiting for bite
                self.fishing.timer -= dt;
                if self.fishing.timer <= 0.0 {
                    self.fishing.mode = FishingMode::BiteAlert;
                    self.fishing.timer = 1.65; // Generous 1.65s reaction window!
                    self.push_sfx(SFX_HEART);
                    let bx = self.fishing.bobber_x;
                    let by = self.fishing.bobber_y;
                    self.spawn_particles(bx, by, 10, hex(0xFFE03B), 4);
                }
            }
            FishingMode::BiteAlert => {
                // Bite alert ("!") flashing!
                self.fishing.timer -= dt;
                if self.fishing.timer <= 0.0 {
                    self.fishing.mode = FishingMode::Idle;
                    self.push_sfx(SFX_ERROR);
                    self.show_toast("💨 O peixe beliscou a isca e fugiu! Seja rápido no '!'");
                }
            }
            FishingMode::Reeling => {
                // Stardew-style Vertical Catch Bar Minigame!
                let diff = FISHES[self.fishing.fish_idx as usize].difficulty;
                if self.fishing.reel_hold {
                    self.fishing.bar_vel += 2.65 * dt;
                } else {
                    self.fishing.bar_vel -= 2.25 * dt;
                }
                self.fishing.bar_vel *= (1.0 - 3.0 * dt).max(0.0);
                self.fishing.bar_pos += self.fishing.bar_vel * dt;

                let max_bar = 1.0 - self.fishing.bar_size;
                if self.fishing.bar_pos < 0.0 {
                    self.fishing.bar_pos = 0.0;
                    if self.fishing.bar_vel < -0.2 {
                        self.fishing.bar_vel = -self.fishing.bar_vel * 0.28;
                    } else {
                        self.fishing.bar_vel = 0.0;
                    }
                } else if self.fishing.bar_pos > max_bar {
                    self.fishing.bar_pos = max_bar;
                    self.fishing.bar_vel = 0.0;
                }

                // Fish AI swimming up and down
                self.fishing.fish_ai_timer -= dt;
                if self.fishing.fish_ai_timer <= 0.0 {
                    let span = ((self.rand_u32() % 82) as f32) * 0.01 + 0.08;
                    self.fishing.fish_target = span.clamp(0.06, 0.92);
                    self.fishing.fish_ai_timer = (1.25 - diff * 0.65).max(0.38)
                        + ((self.rand_u32() % 40) as f32) * 0.01;
                }
                let delta = self.fishing.fish_target - self.fishing.fish_pos;
                let max_spd = 0.30 + diff * 0.62;
                let desired_v = (delta * (2.2 + diff * 2.0)).clamp(-max_spd, max_spd);
                self.fishing.fish_vel += (desired_v - self.fishing.fish_vel) * (5.5 * dt).min(1.0);
                self.fishing.fish_pos = (self.fishing.fish_pos + self.fishing.fish_vel * dt).clamp(0.04, 0.95);

                // Check Green Bar overlap with Fish
                let fpos = self.fishing.fish_pos;
                let b0 = self.fishing.bar_pos - 0.03;
                let b1 = self.fishing.bar_pos + self.fishing.bar_size + 0.03;
                if fpos >= b0 && fpos <= b1 {
                    self.fishing.progress = (self.fishing.progress + 0.32 * dt).min(1.0);
                } else {
                    self.fishing.progress = (self.fishing.progress - 0.15 * dt).max(0.0);
                }

                // Check Treasure Chest overlap!
                if self.fishing.has_treasure && !self.fishing.treasure_claimed {
                    let tpos = self.fishing.treasure_pos;
                    if tpos >= b0 && tpos <= b1 {
                        self.fishing.treasure_prog += 0.60 * dt;
                        if self.fishing.treasure_prog >= 1.0 {
                            self.fishing.treasure_claimed = true;
                            self.push_sfx(SFX_COIN);
                        }
                    } else {
                        self.fishing.treasure_prog = (self.fishing.treasure_prog - 0.20 * dt).max(0.0);
                    }
                }

                // Check Catch Complete or Escape!
                if self.fishing.progress >= 1.0 {
                    let fidx = self.fishing.fish_idx as usize;
                    let item_id = ITEM_FISH_BASE + fidx as u16;
                    let got_chest = self.fishing.treasure_claimed;
                    let bx = self.fishing.bobber_x;
                    let by = self.fishing.bobber_y;
                    self.fishing.mode = FishingMode::Idle;
                    self.fish_caught[fidx] = self.fish_caught[fidx].saturating_add(1);
                    self.add_item(item_id, 1);
                    let bonus_fish = self.has_node(NODE_GENEROUS_ANGLER) && self.rand_u32() % 100 < 20 && self.add_item(item_id, 1);
                    if bonus_fish {
                        self.fish_caught[fidx] = self.fish_caught[fidx].saturating_add(1);
                    }
                    let xp = 20 + (FISHES[fidx].difficulty * 30.0) as u32;
                    let cm = 18 + (self.rand_u32() % 42) + (fidx as u32) * 5;
                    let bonus = if bonus_fish { " + peixe extra!" } else { "" };
                    if got_chest {
                        self.gold += 95;
                        self.add_item(ITEM_ORE, 2);
                        self.show_toast(&format!(
                            "🐟 Pescou {} ({}cm){} + 🎁 Baú (+95g e 2 Minérios) · +{} XP",
                            FISHES[fidx].name, cm, bonus, xp
                        ));
                    } else {
                        self.show_toast(&format!("🐟 Pescou {} ({}cm){} · +{} XP", FISHES[fidx].name, cm, bonus, xp));
                    }
                    self.gain_skill_xp(SKILL_FISHING, xp);
                    self.push_sfx(SFX_UPGRADE);
                    self.spawn_particles(bx, by, 14, hex(0xFFE059), 4);
                    self.spawn_particles(self.px, self.py - 12.0, 10, hex(0x7CE8FF), 4);
                } else if self.fishing.progress <= 0.0 {
                    self.fishing.mode = FishingMode::Idle;
                    self.push_sfx(SFX_ERROR);
                    self.show_toast("💨 O peixe escapou! Segure Espaço ou Clique para controlar a barra verde.");
                }
            }
            FishingMode::Idle => {}
        }
    }
}
