//! Moradores da Vila Mineral: agenda por horário e clima, rotas pela vila, passo de lado quando
//! empurrados, conversa e presentes.

use super::*;
use crate::traffic::{keep_clear_at, Blocker, Yield, YIELD_SECS, YIELD_SPEED_VILLAGER};

impl Game {
    pub(super) fn npc_town_route(id: usize) -> &'static [(f32, f32)] {
        match id {
            NPC_KAREN => &[(21.5, 16.2), (17.5, 16.2), (10.5, 15.5), (10.5, 10.2), (10.5, 15.5), (21.5, 19.5)],
            NPC_ANN => &[(27.5, 26.5), (24.5, 26.5), (24.5, 20.0), (26.5, 18.5), (20.5, 18.5), (24.5, 20.0)],
            NPC_POPURI => &[(14.5, 26.5), (10.5, 26.5), (10.5, 19.5), (17.5, 19.5), (18.5, 13.0), (10.5, 19.5)],
            NPC_CLIFF => &[(42.5, 14.5), (38.5, 14.5), (32.0, 14.5), (27.5, 13.5), (32.0, 14.5), (38.5, 14.5)],
            _ => &[(31.5, 10.2), (30.5, 14.8), (25.0, 14.2), (19.5, 14.2), (25.0, 14.2), (30.5, 14.8)],
        }
    }

    pub fn update_npc_schedules(&mut self) {
        let hour = ((self.minutes as u32) / 60) as u8;
        let evening_or_rain = hour >= 18 || self.weather == Weather::Rainy;

        // 4 Vendors always manning their shop counters!
        self.place_npc(NPC_JEFF, MapId::GeneralStore, 7.5, 2.8, 0);
        self.place_npc(NPC_BARLEY, MapId::RanchShop, 7.5, 2.8, 0);
        self.place_npc(NPC_SAIBARA, MapId::Blacksmith, 7.5, 2.8, 0);
        self.place_npc(NPC_DOUG, MapId::Tavern, 7.5, 2.8, 0);

        // 5 Romanceable Characters:
        for id in 0..ROMANCE_COUNT {
            if self.married_to == Some(id) && (hour < 9 || hour >= 20) {
                self.place_npc(id, MapId::Farmhouse, 5.5, 5.5, 0);
                continue;
            }
            if evening_or_rain {
                match id {
                    NPC_KAREN => self.place_npc(id, MapId::Tavern, 4.5, 7.0, 3),
                    NPC_ANN => self.place_npc(id, MapId::Tavern, 10.5, 6.2, 2),
                    NPC_POPURI => self.place_npc(id, MapId::RanchShop, 11.5, 6.5, 0),
                    NPC_CLIFF => self.place_npc(id, MapId::Tavern, 6.5, 7.0, 2),
                    _ => self.place_npc(id, MapId::Tavern, 12.0, 7.5, 2),
                }
            } else if self.npcs[id].map != MapId::Town {
                let route = Self::npc_town_route(id);
                let (sx, sy) = route[0];
                self.place_npc(id, MapId::Town, sx, sy, 0);
                self.npcs[id].route_step = 1;
                self.npcs[id].target_x = route[1].0 * 16.0;
                self.npcs[id].target_y = route[1].1 * 16.0;
                self.npcs[id].wait_timer = 1.5;
            }
        }
        self.sync_animal_locations();
    }

    fn place_npc(&mut self, id: usize, map: MapId, tx: f32, ty: f32, dir: u8) {
        let n = &mut self.npcs[id];
        if n.map != map {
            n.map = map;
            n.x = tx * 16.0;
            n.y = ty * 16.0;
            n.home_x = tx * 16.0;
            n.home_y = ty * 16.0;
            n.target_x = tx * 16.0;
            n.target_y = ty * 16.0;
            n.walk_anim = 0.0;
            n.dir = dir;
        }
    }

    /// One villager for one tick on their town route. Villagers step aside when bumped, and
    /// never stop (to wait at a waypoint or greet the player) inside a keep-clear zone.
    pub(super) fn tick_villager(&mut self, i: usize, dt: f32, bump: Option<(Blocker, f32, f32)>) {
        self.npcs[i].anim_phase += dt * 2.0;
        if self.npcs[i].map != MapId::Town {
            self.npcs[i].walk_anim = 0.0;
            self.traffic.npc_yield[i] = Yield::default();
            return;
        }
        let center = (self.npcs[i].x, self.npcs[i].y);
        let body = (7.0, 6.0);
        if let Some((Blocker::Npc(b), push_x, push_y)) = bump {
            if b == i && self.map == MapId::Town {
                if self.traffic.npc_yield[i].timer > 0.0 {
                    self.traffic.npc_yield[i].timer = YIELD_SECS;
                } else {
                    let d = self.pick_sidestep(MapId::Town, center, (push_x, push_y), (self.px, self.py), 6.0, body, None, Some(i));
                    self.traffic.npc_yield[i] = Yield { timer: YIELD_SECS, vx: d.0 * YIELD_SPEED_VILLAGER, vy: d.1 * YIELD_SPEED_VILLAGER };
                }
            }
        }
        if self.traffic.npc_yield[i].timer > 0.0 {
            let y = self.traffic.npc_yield[i];
            self.traffic.npc_yield[i].timer -= dt;
            let to = (center.0 + y.vx * dt, center.1 + y.vy * dt);
            let moved = self.actor_can_move(MapId::Town, center, to, 6.0, body, None, Some(i), true);
            let n = &mut self.npcs[i];
            if moved {
                n.x = to.0;
                n.y = to.1;
                n.walk_anim += dt * 6.5;
                n.dir = if y.vx.abs() > y.vy.abs() { if y.vx > 0.0 { 3 } else { 2 } } else if y.vy > 0.0 { 0 } else { 1 };
            } else {
                n.walk_anim = 0.0;
                self.traffic.npc_yield[i].timer = 0.0;
            }
            return;
        }

        let in_zone = keep_clear_at(MapId::Town, center.0, center.1).is_some();
        let (dx_p, dy_p) = (self.px - center.0, self.py - center.1);
        if self.map == MapId::Town && !in_zone && (dx_p * dx_p + dy_p * dy_p) < 30.0 * 30.0 {
            // Pause politely & face the player (never in a doorway, on the bridge or at an exit).
            let n = &mut self.npcs[i];
            n.walk_anim = 0.0;
            if dx_p.abs() > dy_p.abs() {
                n.dir = if dx_p > 0.0 { 3 } else { 2 };
            } else {
                n.dir = if dy_p > 0.0 { 0 } else { 1 };
            }
            return;
        }
        let n = &mut self.npcs[i];
        if n.wait_timer > 0.0 {
            if in_zone {
                n.wait_timer = 0.0;
            } else {
                n.wait_timer -= dt;
                n.walk_anim = 0.0;
                return;
            }
        }
        let dx = n.target_x - n.x;
        let dy = n.target_y - n.y;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < 3.0 {
            let route = Self::npc_town_route(i);
            n.route_step = (n.route_step + 1) % (route.len() as u8);
            let (nx, ny) = route[n.route_step as usize];
            n.target_x = nx * 16.0;
            n.target_y = ny * 16.0;
            // A waypoint at a door only turns the villager around: no waiting in the way.
            n.wait_timer = if in_zone { 0.0 } else { 2.6 + (i as f32) * 0.6 };
            n.walk_anim = 0.0;
            return;
        }
        let step = (28.0 * dt).min(dist);
        let mx = (dx / dist) * step;
        let my = (dy / dist) * step;
        let from = (n.x, n.y);
        let to = (n.x + mx, n.y + my);
        let moved_to = if self.actor_can_move(MapId::Town, from, to, 6.0, body, None, Some(i), true) {
            Some(to)
        } else {
            // Walk around another villager instead of locking both routes.
            let side = if i & 1 == 0 { (-my, mx) } else { (my, -mx) };
            let next = (from.0 + side.0, from.1 + side.1);
            self.actor_can_move(MapId::Town, from, next, 6.0, body, None, Some(i), true).then_some(next)
        };
        let n = &mut self.npcs[i];
        if let Some((nx, ny)) = moved_to {
            n.x = nx;
            n.y = ny;
            n.walk_anim += dt * 6.5;
        } else {
            n.walk_anim = 0.0;
        }
        if dx.abs() > dy.abs() {
            n.dir = if dx > 0.0 { 3 } else { 2 };
        } else {
            n.dir = if dy > 0.0 { 0 } else { 1 };
        }
    }

    pub fn find_nearby_npc(&self, max_dist: f32) -> Option<usize> {
        let mut best = None;
        let mut best_d2 = max_dist * max_dist;
        for (i, n) in self.npcs.iter().enumerate() {
            if n.map == self.map {
                let dx = n.x - self.px;
                let dy = n.y - self.py;
                let d2 = dx * dx + dy * dy;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best = Some(i);
                }
            }
        }
        best
    }

    pub fn talk_to_npc(&mut self, nid: usize) {
        if nid >= NPC_COUNT {
            return;
        }
        if !self.npcs[nid].talked_today {
            self.npcs[nid].talked_today = true;
            self.npcs[nid].points = (self.npcs[nid].points + 25).min(1000);
        }
        let hour = ((self.minutes as u32) / 60) as u8;
        let (line, ev_sub) = get_dialogue(&self.npcs[nid], self.season, self.weather, hour);

        // Mark heart event seen if triggered!
        let hearts = self.npcs[nid].points / 100;
        if NPCS[nid].romanceable && ev_sub.is_some() {
            if hearts >= 2 && (self.npcs[nid].heart_events_seen & 1) == 0 {
                self.npcs[nid].heart_events_seen |= 1;
                self.npcs[nid].points = (self.npcs[nid].points + 20).min(1000);
            } else if hearts >= 4 && (self.npcs[nid].heart_events_seen & 2) == 0 {
                self.npcs[nid].heart_events_seen |= 2;
                self.npcs[nid].points = (self.npcs[nid].points + 20).min(1000);
            } else if hearts >= 6 && (self.npcs[nid].heart_events_seen & 4) == 0 {
                self.npcs[nid].heart_events_seen |= 4;
            } else if hearts >= 8 && (self.npcs[nid].heart_events_seen & 8) == 0 {
                self.npcs[nid].heart_events_seen |= 8;
            }
            self.push_sfx(SFX_HEART);
        } else {
            self.push_sfx(SFX_DOOR);
        }

        self.active_dialogue_npc = nid as i32;
        self.dialogue_text.clear();
        self.dialogue_text.push_str(line);
        self.dialogue_sub.clear();
        if let Some(sub) = ev_sub {
            self.dialogue_sub.push_str(sub);
        }
        if let Some(recipe) = self.teach_recipe_from_npc(nid) {
            if !self.dialogue_sub.is_empty() { self.dialogue_sub.push_str(" · "); }
            self.dialogue_sub.push_str(&format!("📖 Aprendeu: {}! Veja no livro de receitas (C).", item_name(COOKING_RECIPES[recipe].item)));
            self.push_sfx(SFX_UPGRADE);
        }
    }

    pub fn gift_to_npc(&mut self, nid: usize, slot: usize) {
        if nid >= NPC_COUNT || slot >= INV_SIZE {
            return;
        }
        let item = self.inv[slot].item;
        if item == ITEM_NONE || item_is_tool(item) {
            return;
        }
        let name = NPCS[nid].name;
        let hearts = self.npcs[nid].points / 100;

        // Special Romance Items: Bouquet (Dating at 6+ hearts) & Blue Feather (Marriage at 8+ hearts)!
        if item == ITEM_BOUQUET {
            if !NPCS[nid].romanceable {
                self.show_toast("Apenas pretendentes solteiros aceitam o Buquê!");
                return;
            }
            if hearts < 6 {
                self.show_toast(&format!("{} precisa ter pelo menos 6 ❤️ para aceitar o Buquê!", name));
                self.push_sfx(SFX_ERROR);
                return;
            }
            self.consume_slot(slot, 1);
            self.npcs[nid].status = RelationStatus::Dating;
            self.npcs[nid].points = (self.npcs[nid].points + 100).min(1000);
            self.active_dialogue_npc = nid as i32;
            self.dialogue_text = format!(
                "💐 {} cora profundamente e abraça você: 'Eu aceito namorar com você! Estava sonhando com esse momento!'",
                name
            );
            self.dialogue_sub = String::from("Vocês agora estão namorando! 💕");
            self.push_sfx(SFX_HEART);
            let nx = self.npcs[nid].x;
            let ny = self.npcs[nid].y - 10.0;
            self.spawn_particles(nx, ny, 14, hex(0xFF4769), 1);
            return;
        }

        if item == ITEM_BLUE_FEATHER {
            if !NPCS[nid].romanceable {
                return;
            }
            if hearts < 8 {
                self.show_toast(&format!("Alcance 8 ❤️ com {} antes de entregar a Pena Azul!", name));
                self.push_sfx(SFX_ERROR);
                return;
            }
            if self.married_to.is_some() {
                self.show_toast("Você já se casou na Vila Mineral!");
                return;
            }
            self.consume_slot(slot, 1);
            self.npcs[nid].status = RelationStatus::Married;
            self.npcs[nid].points = 1000;
            self.married_to = Some(nid);
            self.active_dialogue_npc = nid as i32;
            self.dialogue_text = format!(
                "🪶💍 {} segura a Pena Azul com lágrimas de alegria: 'SIM! Mil vezes sim! Vamos viver juntos na Fazenda Vale Verde para sempre!'",
                name
            );
            self.dialogue_sub = format!("Casamento celebrado com {}! ❤️🎉", name);
            self.push_sfx(SFX_UPGRADE);
            let nx = self.npcs[nid].x;
            let ny = self.npcs[nid].y - 10.0;
            self.spawn_particles(nx, ny, 22, hex(0xFF4769), 1);
            return;
        }

        if self.npcs[nid].gifted_today {
            self.show_toast(&format!("Você já entregou um presente para {} hoje!", name));
            self.push_sfx(SFX_ERROR);
            return;
        }

        let (pts, tier) = evaluate_gift(nid, item);
        let iname = item_name(item);
        self.consume_slot(slot, 1);
        self.npcs[nid].gifted_today = true;
        self.npcs[nid].points = (self.npcs[nid].points + pts).min(1000);

        let msg = match tier {
            2 => format!("😍 'Uau!! Eu AMO {}! Muito obrigado(a), você lembrou do meu favorito!'", iname),
            1 => format!("😊 'Que gentileza! Eu gosto bastante de {}! Obrigado(a)!'", iname),
            _ => format!("🙂 'Obrigado(a) pelo presente ({})! Foi muita consideração sua.'", iname),
        };
        self.active_dialogue_npc = nid as i32;
        self.dialogue_text = msg;
        self.dialogue_sub = format!("+{} Afeição com {} ({}/10 ❤️)", pts, name, self.npcs[nid].points / 100);
        self.push_sfx(SFX_HEART);
        let nx = self.npcs[nid].x;
        let ny = self.npcs[nid].y - 10.0;
        self.spawn_particles(nx, ny, 10, hex(0xFF4769), 1);
    }
}
