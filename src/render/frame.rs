//! Quadro do renderizador 2D: a câmera em pixels e a composição de um quadro inteiro no
//! framebuffer do `Game` (terreno, prédios, personagens, copas, partículas e iluminação).

use super::*;
use crate::mine::MINE_W;
use crate::tiles;
use crate::world::*;

impl Game {
    pub fn camera_pos(&self) -> (i32, i32) {
        let (mw, mh) = self.map_dims(self.map);
        let pw = (mw as i32) * 16;
        let ph = (mh as i32) * 16;
        let cx = if pw <= SCREEN_W as i32 {
            -(SCREEN_W as i32 - pw) / 2
        } else {
            (self.px as i32 - (SCREEN_W as i32) / 2).clamp(0, pw - SCREEN_W as i32)
        };
        let cy = if ph <= SCREEN_H as i32 {
            -(SCREEN_H as i32 - ph) / 2
        } else {
            (self.py as i32 - (SCREEN_H as i32) / 2).clamp(0, ph - SCREEN_H as i32)
        };
        (cx, cy)
    }

    pub fn render(&mut self) {
        let (cam_x, cam_y) = self.camera_pos();
        let (mw, mh) = self.map_dims(self.map);
        let map = self.map;
        let season = self.season;
        let tick = self.tick_count;
        let is_night = self.minutes >= 1110.0; // after 18:30

        self.fb.fill(hex(0x181C28));

        let tx0 = (cam_x >> 4).max(0);
        let ty0 = (cam_y >> 4).max(0);
        let tx1 = (((cam_x + SCREEN_W as i32) >> 4) + 2).min(mw as i32);
        let ty1 = (((cam_y + SCREEN_H as i32) >> 4) + 2).min(mh as i32);

        // 1. Draw Terrain & Farm Plots (with 4-neighbor auto-tiling!)
        for ty in ty0..ty1 {
            for tx in tx0..tx1 {
                let tile = self.get_tile(map, tx, ty);
                let nmask = self.tile_neighbors(map, tx, ty, tile);
                let smask = if map == MapId::Farm { self.soil_neighbors(tx, ty) } else { 0 };
                let sx = tx * 16 - cam_x;
                let sy = ty * 16 - cam_y;
                {
                    let mut cv = Canvas {
                        buf: &mut self.fb,
                        w: SCREEN_W as i32,
                        h: SCREEN_H as i32,
                    };
                    if map == MapId::Mine {
                        let damage = self.mine_damage[ty as usize * MINE_W + tx as usize];
                        draw_mine_tile(&mut cv, sx, sy, tx, ty, tile, self.mine_floor, damage, tick);
                    } else {
                        draw_tile(&mut cv, sx, sy, tx, ty, tile, nmask, map, season, tick);
                    }
                    if map == MapId::Farm {
                        let plot = &self.farm_plots[(ty as usize) * FARM_W + (tx as usize)];
                        draw_farm_plot(&mut cv, sx, sy, plot, smask, tick);
                    } else if map == MapId::Coop {
                        let eg = self.coop_eggs[(ty as usize) * INDOOR_W + (tx as usize)];
                        if eg > 0 {
                            let col = if eg == 2 { hex(0xFFD23F) } else { hex(0xFFFFFF) };
                            cv.ellipse_shadow(sx + 8, sy + 13, 4, 2);
                            cv.rect(sx + 5, sy + 6, 6, 7, hex(0xEAE0CE));
                            cv.rect(sx + 6, sy + 5, 4, 7, col);
                        }
                    }
                }
            }
        }

        if map == MapId::Mountain {
            let mut cv = Canvas { buf: &mut self.fb, w: SCREEN_W as i32, h: SCREEN_H as i32 };
            draw_mountain_cave(&mut cv, 27 * 16 - cam_x, 9 * 16 - cam_y);
        }

        // Front-tile & hover-tile target cursor on Farm and in the Mine.
        if map == MapId::Farm || map == MapId::Mine {
            let held = self.inv[self.selected_slot].item;
            if (map == MapId::Farm && (item_is_tool(held) || item_is_seed(held).is_some()))
                || (map == MapId::Mine && held == ITEM_PICKAXE) {
                let (ftx, fty) = self.front_tile();
                let fsx = ftx * 16 - cam_x;
                let fsy = fty * 16 - cam_y;
                let mut cv = Canvas {
                    buf: &mut self.fb,
                    w: SCREEN_W as i32,
                    h: SCREEN_H as i32,
                };
                // Subtle corner reticle showing the exact tile Space bar will hit!
                let col = rgba(255, 255, 255, 130);
                cv.rect(fsx + 1, fsy + 1, 4, 1, col);
                cv.rect(fsx + 1, fsy + 1, 1, 4, col);
                cv.rect(fsx + 11, fsy + 1, 4, 1, col);
                cv.rect(fsx + 14, fsy + 1, 1, 4, col);
                cv.rect(fsx + 1, fsy + 14, 4, 1, col);
                cv.rect(fsx + 1, fsy + 11, 1, 4, col);
                cv.rect(fsx + 11, fsy + 14, 4, 1, col);
                cv.rect(fsx + 14, fsy + 11, 1, 4, col);
            }
            if self.hover_tx >= 0 && self.hover_ty >= 0 {
                let hsx = self.hover_tx * 16 - cam_x;
                let hsy = self.hover_ty * 16 - cam_y;
                let mut cv = Canvas {
                    buf: &mut self.fb,
                    w: SCREEN_W as i32,
                    h: SCREEN_H as i32,
                };
                cv.rect_outline(hsx + 1, hsy + 1, 14, 14, rgba(255, 240, 140, 175));
            }
        }

        // 2. Draw Exterior Buildings
        {
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            if map == MapId::Farm {
                // Farmhouse (bx=5, by=3, w=6, h=4, door_offset=3)
                draw_building(
                    &mut cv,
                    5 * 16 - cam_x,
                    3 * 16 - cam_y,
                    6,
                    4,
                    match self.house_style { 1 => hex(0x4D789F), 2 => hex(0xB66483), _ => hex(0xC94C42) },
                    if self.house_level >= 2 { hex(0xFFF0D6) } else { hex(0xF5E6CB) },
                    3,
                    0,
                    is_night,
                );
                let (hx, hy) = (5 * 16 - cam_x, 3 * 16 - cam_y);
                if self.house_level >= 1 {
                    // A timber porch and flower boxes make the first renovation visible.
                    cv.rect(hx + 31, hy + 49, 48, 4, hex(0x704629));
                    cv.rect(hx + 34, hy + 53, 3, 11, hex(0x9B6B43));
                    cv.rect(hx + 73, hy + 53, 3, 11, hex(0x9B6B43));
                    for px in [hx + 10, hx + 75] {
                        cv.rect(px, hy + 54, 12, 3, hex(0x855131));
                        cv.pset(px + 3, hy + 53, hex(0xF284A2));
                        cv.pset(px + 8, hy + 52, hex(0xFFD879));
                    }
                }
                if self.house_level >= 2 {
                    // Second renovation: dormer windows, gilded trim and a broad doorstep.
                    for px in [hx + 14, hx + 67] {
                        cv.rect(px, hy + 14, 14, 15, hex(0x68422F));
                        cv.rect(px + 2, hy + 16, 10, 10, if is_night { hex(0xFFE4A0) } else { hex(0x8DCCDD) });
                        cv.rect(px + 6, hy + 16, 2, 10, hex(0x68422F));
                        cv.rect(px - 2, hy + 12, 18, 3, hex(0xE9C66C));
                    }
                    cv.rect(hx + 47, hy + 60, 32, 3, hex(0xD7C39A));
                    cv.rect(hx + 51, hy + 63, 24, 2, hex(0xB9A477));
                }
                // Celeiro / Barn (bx=27, by=2, w=6, h=4, door_offset=3 -> 30,5)
                draw_building(
                    &mut cv,
                    27 * 16 - cam_x,
                    2 * 16 - cam_y,
                    6,
                    4,
                    hex(0xB83D35),
                    hex(0xE09B5A),
                    3,
                    2,
                    is_night,
                );
                // Galinheiro / Coop (bx=34, by=2, w=5, h=4, door_offset=2 -> 36,5)
                draw_building(
                    &mut cv,
                    34 * 16 - cam_x,
                    2 * 16 - cam_y,
                    5,
                    4,
                    hex(0xD9822B),
                    hex(0xF5E3C4),
                    2,
                    0,
                    is_night,
                );
            } else if map == MapId::Town {
                // Armazém Geral (7, 4, 7, 5, door=3)
                draw_building(
                    &mut cv,
                    7 * 16 - cam_x,
                    4 * 16 - cam_y,
                    7,
                    5,
                    hex(0x3B8C5E),
                    hex(0xF2E5CE),
                    3,
                    1,
                    is_night,
                );
                // Rancho Yodel (7, 21, 7, 5, door=3)
                draw_building(
                    &mut cv,
                    7 * 16 - cam_x,
                    21 * 16 - cam_y,
                    7,
                    5,
                    hex(0xBA5A36),
                    hex(0xF5DEC4),
                    3,
                    2,
                    is_night,
                );
                // Ferraria Saibara (28, 4, 7, 5, door=3)
                draw_building(
                    &mut cv,
                    28 * 16 - cam_x,
                    4 * 16 - cam_y,
                    7,
                    5,
                    hex(0x4E576B),
                    hex(0xC5CBD6),
                    3,
                    3,
                    is_night,
                );
                // Pousada & Taverna (27, 21, 8, 5, door=3)
                draw_building(
                    &mut cv,
                    27 * 16 - cam_x,
                    21 * 16 - cam_y,
                    8,
                    5,
                    hex(0xAD3D48),
                    hex(0xF5E4C8),
                    3,
                    4,
                    is_night,
                );
                // Ornate Rose Square Fountain (2x2 at 24, 16)
                draw_fountain(&mut cv, 24 * 16 - cam_x, 16 * 16 - cam_y, tick);
            }
        }

        // 3. Y-sorted Entities (Animals, NPCs, Player, Trees)
        // Trees above player y first, then entities, then lower trees!
        let sway = (((tick / 45) & 1) as i32) - 0;

        // Draw animals on current map (Pasture, Barn, or Coop!)
        {
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            for a in self.animals.iter() {
                if a.map == map {
                    draw_animal(&mut cv, (a.x as i32) - cam_x, (a.y as i32) - cam_y, a, tick);
                }
            }
        }

        // Draw NPCs on current map (with real walking animation!)
        {
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            for (i, n) in self.npcs.iter().enumerate() {
                if n.map == map {
                    let def = &NPCS[i];
                    let n_wf = (n.walk_anim as u8) & 3;
                    draw_humanoid(
                        &mut cv,
                        (n.x as i32) - 8 - cam_x,
                        (n.y as i32) - 10 - cam_y,
                        n.dir,
                        n_wf,
                        hex(def.skin_color & 0xFFFFFF),
                        hex(def.hair_color & 0xFFFFFF),
                        hex(def.outfit_color & 0xFFFFFF),
                        hex(def.accent_color & 0xFFFFFF),
                        false,
                    );
                    // Romanceable heart indicator above head!
                    if def.romanceable && n.points >= 200 {
                        draw_mini_heart(&mut cv, (n.x as i32) - 3 - cam_x, (n.y as i32) - 24 - cam_y, hex(0xFF5C82));
                    }
                }
            }
        }

        // Draw Player + Tool Swing
        {
            let psx = (self.px as i32) - 8 - cam_x;
            let psy = (self.py as i32) - 10 - cam_y;
            let wf = (self.walk_anim as u8) & 3;
            let held = self.inv[self.selected_slot].item;
            let tier = if (1..=5).contains(&held) {
                self.tool_levels[(held - 1) as usize]
            } else {
                1
            };
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            draw_humanoid(
                &mut cv,
                psx,
                psy,
                self.pdir,
                wf,
                hex(0xFFDBBE),
                hex(0x734629),
                hex(0x3B6EC2),
                hex(0xD94848),
                true,
            );
            if self.fishing.mode != FishingMode::Idle {
                let bx = (self.fishing.bobber_x as i32) - cam_x;
                let by = (self.fishing.bobber_y as i32) - cam_y;
                draw_fishing_world(&mut cv, psx, psy, self.pdir, bx, by, self.fishing.mode, tick);
            } else if self.swing_timer > 0.0 && item_is_tool(held) {
                let progress = (1.0 - self.swing_timer / 0.32).clamp(0.0, 1.0);
                draw_tool_swing(&mut cv, psx, psy, self.pdir, held, tier, progress);
            }
        }

        // Draw Tree canopies & Wildlife Critters!
        for ty in ty0..ty1 {
            for tx in tx0..tx1 {
                if self.get_tile(map, tx, ty) == tiles::TREE {
                    let mut cv = Canvas {
                        buf: &mut self.fb,
                        w: SCREEN_W as i32,
                        h: SCREEN_H as i32,
                    };
                    draw_tree(&mut cv, tx * 16 - cam_x, ty * 16 - cam_y, season, sway);
                }
            }
        }
        if !map.is_indoor() && self.weather != Weather::Rainy && !is_night {
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            for c in self.critters.iter() {
                if c.map == map {
                    draw_critter(&mut cv, (c.x as i32) - cam_x, (c.y as i32) - cam_y, c, tick);
                }
            }
        }

        // 4. Particles
        {
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            for p in self.particles.iter() {
                if p.active {
                    let sx = (p.x as i32) - cam_x;
                    let sy = (p.y as i32) - cam_y;
                    if p.kind == 1 {
                        draw_mini_heart(&mut cv, sx - 3, sy - 3, p.color);
                    } else if p.kind == 2 && self.weather == Weather::Rainy {
                        cv.pset(sx, sy, p.color);
                        cv.pset(sx - 1, sy + 2, p.color);
                    } else {
                        cv.rect(sx, sy, p.size as i32, p.size as i32, p.color);
                    }
                }
            }
        }

        // 5. Dynamic Sunset / Night Lighting & Warm Lantern Glows!
        if !map.is_indoor() {
            let mins = self.minutes;
            let (tint_col, alpha) = if self.weather == Weather::Rainy && mins < 1080.0 {
                (hex(0x283C5E), 52u32)
            } else if mins >= 1020.0 && mins < 1140.0 {
                // Sunset 17:00 - 19:00 warm golden-coral!
                let t = ((mins - 1020.0) / 120.0 * 68.0) as u32;
                (hex(0xC9582E), t)
            } else if mins >= 1140.0 {
                // Nighttime cozy deep blue
                let t = (((mins - 1140.0) / 120.0).min(1.0) * 125.0) as u32 + 45;
                (hex(0x141B38), t.min(145))
            } else {
                (0, 0)
            };

            if alpha > 0 {
                for px in self.fb.iter_mut() {
                    *px = blend(*px, tint_col, alpha);
                }
            }

            if mins >= 1080.0 {
                let mut lamps = Vec::with_capacity(12);
                for ty in ty0..ty1 {
                    for tx in tx0..tx1 {
                        if self.get_tile(map, tx, ty) == tiles::STREETLAMP {
                            lamps.push((tx * 16 + 8 - cam_x, ty * 16 + 2 - cam_y));
                        }
                    }
                }
                let mut cv = Canvas {
                    buf: &mut self.fb,
                    w: SCREEN_W as i32,
                    h: SCREEN_H as i32,
                };
                // Player cozy lantern aura
                cv.add_light((self.px as i32) - cam_x, (self.py as i32) - cam_y, 54, 68, 48, 18);
                // Streetlamps
                for (lx, ly) in lamps {
                    cv.add_light(lx, ly, 58, 95, 70, 22);
                }
            }
        }
    }
}
