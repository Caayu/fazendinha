//! O passo da simulação (`Game::tick`): relógio, movimento do jogador, IA de animais e
//! moradores, bichinhos do cenário e partículas ambientes.

use super::*;

impl Game {
    pub fn tick(&mut self, dt: f32) {
        self.tick_count = self.tick_count.wrapping_add(1);
        let dt = dt.clamp(0.0, 0.05);

        if self.toast_timer > 0.0 {
            self.toast_timer = (self.toast_timer - dt).max(0.0);
        }
        if self.swing_timer > 0.0 {
            self.swing_timer = (self.swing_timer - dt).max(0.0);
        }

        let paused_modal = self.active_shop != 0 || self.active_dialogue_npc >= 0 || self.kitchen_open || !self.morning_summary.is_empty();

        if !paused_modal {
            // Advance game clock: 1 real second = 7 in-game minutes (~2.8 min per full day, super fun pace!)
            let prev_hour = (self.minutes as u32) / 60;
            self.minutes += dt * 7.0;
            self.buff_minutes = (self.buff_minutes - dt * 7.0).max(0.0);
            if self.buff_minutes == 0.0 { self.buff_kind = BUFF_NONE; }
            let new_hour = (self.minutes as u32) / 60;
            if new_hour != prev_hour {
                self.update_npc_schedules();
            }
            if self.minutes >= 1560.0 {
                // Passed out at 02:00 AM!
                self.fishing.mode = FishingMode::Idle;
                self.advance_day(true);
                return;
            }

            if self.fishing.mode != FishingMode::Idle {
                self.walk_anim = 0.0;
                self.tick_fishing(dt);
                // Allow WASD to cancel waiting_bite (mode 1) if player walks away
                if self.fishing.mode == FishingMode::WaitingBite && self.input_mask != 0 {
                    self.fishing.mode = FishingMode::Idle;
                    self.show_toast("Recolheu a linha de pesca.");
                }
            } else {
                // Player movement
                let mut dx = 0.0f32;
                let mut dy = 0.0f32;
                if (self.input_mask & 1) != 0 {
                    dy -= 1.0;
                    self.pdir = 1;
                }
                if (self.input_mask & 2) != 0 {
                    dy += 1.0;
                    self.pdir = 0;
                }
                if (self.input_mask & 4) != 0 {
                    dx -= 1.0;
                    self.pdir = 2;
                }
                if (self.input_mask & 8) != 0 {
                    dx += 1.0;
                    self.pdir = 3;
                }

                if dx != 0.0 || dy != 0.0 {
                    let len = (dx * dx + dy * dy).sqrt();
                    let speed = if self.buff_active(BUFF_SPEED) { 110.4 } else { 96.0 };
                    let vx = (dx / len) * speed * dt;
                    let vy = (dy / len) * speed * dt;
                    self.walk_anim += dt * 9.0;

                    self.try_move_player(vx, 0.0);
                    self.try_move_player(0.0, vy);
                    self.check_warps();
                } else {
                    self.walk_anim = 0.0;
                }
            }
        }

        // Livestock AI (pasture, barn and coop) and villager routes. Shared-space rules: `traffic.rs`.
        self.traffic.fit(self.animals.len(), self.npcs.len());
        let bump = self.traffic.player_bump.take();
        for i in 0..self.animals.len() {
            self.tick_animal(i, dt, bump);
        }
        for i in 0..ROMANCE_COUNT {
            self.tick_villager(i, dt, bump);
        }
        let (p_map, px, py) = (self.map, self.px, self.py);

        // Update Butterflies & Sparrows!
        for i in 0..self.critters.len() {
            let mut c = self.critters[i];
            c.phase += dt * 3.0;
            if c.kind == 0 {
                // Butterfly gentle figure-8 drift
                c.vx = (c.phase * 0.9).cos() * 14.0;
                c.vy = (c.phase * 1.4).sin() * 10.0;
                c.x += c.vx * dt;
                c.y += c.vy * dt;
                c.z = 6.0 + (c.phase * 2.5).sin() * 2.5;
            } else {
                // Sparrow hops or flies up when player approaches!
                if c.map == p_map && !c.scared {
                    let d2 = (c.x - px).powi(2) + (c.y - py).powi(2);
                    if d2 < 36.0 * 36.0 {
                        c.scared = true;
                        c.vx = if c.x >= px { 58.0 } else { -58.0 };
                        c.vy = -22.0;
                    }
                }
                if c.scared {
                    c.x += c.vx * dt;
                    c.y += c.vy * dt;
                    c.z += 38.0 * dt;
                    if c.z > 65.0 {
                        c.scared = false;
                        c.z = 0.0;
                        c.x = if c.map == MapId::Town { 22.0 * 16.0 } else { 16.0 * 16.0 } + ((i * 23 % 140) as f32);
                        c.y = (11.0 + (i % 10) as f32) * 16.0;
                        c.vx = 0.0;
                        c.vy = 0.0;
                    }
                } else if ((self.tick_count + i as u32 * 13) % 90) == 0 {
                    c.vx = if (i & 1) == 0 { 9.0 } else { -9.0 };
                    c.x += c.vx * 0.25;
                }
            }
            self.critters[i] = c;
        }

        // Cozy Chimney Smoke puffs on Farm & Town!
        if !self.map.is_indoor() && (self.tick_count % 28 == 0) {
            let chimney = if self.map == MapId::Farm {
                Some((10.2 * 16.0, 2.3 * 16.0))
            } else if self.map == MapId::Town {
                if (self.tick_count / 28) & 1 == 0 {
                    Some((34.2 * 16.0, 3.3 * 16.0)) // Blacksmith forge smoke!
                } else {
                    Some((34.2 * 16.0, 20.3 * 16.0)) // Tavern kitchen smoke!
                }
            } else {
                None
            };
            if let Some((smx, smy)) = chimney {
                for p in self.particles.iter_mut() {
                    if !p.active {
                        p.active = true;
                        p.x = smx;
                        p.y = smy;
                        p.vx = 6.0;
                        p.vy = -12.0;
                        p.max_life = 1.8;
                        p.life = 1.8;
                        p.color = rgba(235, 240, 248, 165);
                        p.size = 3;
                        p.kind = 5;
                        break;
                    }
                }
            }
        }

        // Ambient weather particles (Rain, Spring Petals, Autumn Leaves, Summer Fireflies)
        if !self.map.is_indoor() && (self.tick_count % 4 == 0) {
            let cam_x = self.camera_pos().0 as f32;
            let cam_y = self.camera_pos().1 as f32;
            let rx = cam_x + (self.rand_u32() % (SCREEN_W as u32)) as f32;
            let ry = cam_y + (self.rand_u32() % (SCREEN_H as u32)) as f32;
            if self.weather == Weather::Rainy {
                for p in self.particles.iter_mut() {
                    if !p.active {
                        p.active = true;
                        p.x = rx;
                        p.y = ry - 80.0;
                        p.vx = -35.0;
                        p.vy = 190.0;
                        p.max_life = 0.8;
                        p.life = 0.8;
                        p.color = hex(0x8FD3FF);
                        p.kind = 2;
                        break;
                    }
                }
            } else if self.season == Season::Primavera || self.season == Season::Outono || self.minutes >= 1140.0 {
                for p in self.particles.iter_mut() {
                    if !p.active {
                        p.active = true;
                        p.x = rx;
                        p.y = ry - 20.0;
                        p.vx = -12.0;
                        p.vy = if self.minutes >= 1140.0 { -6.0 } else { 16.0 };
                        p.max_life = 2.4;
                        p.life = 2.4;
                        p.color = if self.minutes >= 1140.0 {
                            hex(0xEBFF75) // Night fireflies!
                        } else if self.season == Season::Primavera {
                            hex(0xFFA6C4) // Pink cherry petals!
                        } else {
                            hex(0xF07B32) // Autumn maple leaves!
                        };
                        p.kind = 3;
                        break;
                    }
                }
            }
        }

        // Update particles
        for p in self.particles.iter_mut() {
            if p.active {
                p.x += p.vx * dt;
                p.y += p.vy * dt;
                if p.kind == 0 {
                    p.vy += 65.0 * dt;
                }
                p.life -= dt;
                if p.life <= 0.0 {
                    p.active = false;
                }
            }
        }

        self.update_context_hint();
    }
}
