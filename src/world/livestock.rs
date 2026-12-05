//! Animais da fazenda: onde ficam (pasto, celeiro, galinheiro), como passeiam, dão passagem e
//! saem das portas, e os cuidados do jogador (carinho, ração, ordenha e tosquia).

use super::*;
use crate::traffic::{keep_clear_at, Blocker, Yield, YIELD_SECS, YIELD_SPEED_LARGE, YIELD_SPEED_SMALL};

impl Game {
    pub fn sync_animal_locations(&mut self) {
        let shelter_inside = self.weather == Weather::Rainy || self.minutes >= 1110.0;
        for (i, a) in self.animals.iter_mut().enumerate() {
            let target_map = if shelter_inside {
                if a.kind == AnimalKind::Chicken {
                    MapId::Coop
                } else {
                    MapId::Barn
                }
            } else {
                MapId::Farm
            };
            if a.map != target_map {
                a.map = target_map;
                if target_map == MapId::Farm {
                    a.x = (28.5 + ((i * 3) % 10) as f32) * 16.0;
                    a.y = (8.0 + (i % 4) as f32) * 16.0;
                } else {
                    a.x = (4.0 + ((i * 2) % 8) as f32) * 16.0;
                    a.y = (5.0 + (i % 3) as f32) * 16.0;
                }
            }
        }
    }

    pub(super) fn animal_radius(kind: AnimalKind) -> f32 {
        if kind == AnimalKind::Chicken { 5.0 } else { 8.0 }
    }

    /// Roaming box of an animal's top-left corner on its map.
    fn animal_bounds(map: MapId) -> (f32, f32, f32, f32) {
        if map == MapId::Farm {
            (27.3 * 16.0, 38.8 * 16.0, 7.2 * 16.0, 12.0 * 16.0)
        } else {
            (2.5 * 16.0, 12.5 * 16.0, 4.2 * 16.0, 8.6 * 16.0)
        }
    }

    /// One animal for one tick: step aside if the player bumped into it, walk out of a
    /// keep-clear zone, or wander (never into a keep-clear zone).
    pub(super) fn tick_animal(&mut self, i: usize, dt: f32, bump: Option<(Blocker, f32, f32)>) {
        if self.animals[i].emote_timer > 0.0 {
            self.animals[i].emote_timer = (self.animals[i].emote_timer - dt).max(0.0);
        }
        let (kind, map) = (self.animals[i].kind, self.animals[i].map);
        let radius = Self::animal_radius(kind);
        let body = Self::animal_body(kind);
        let center = (self.animals[i].x + 8.0, self.animals[i].y + 8.0);
        let yield_speed = if kind == AnimalKind::Chicken { YIELD_SPEED_SMALL } else { YIELD_SPEED_LARGE };

        if let Some((Blocker::Animal(b), push_x, push_y)) = bump {
            if b == i && map == self.map {
                if self.traffic.animal_yield[i].timer > 0.0 {
                    // Still pushed: keep going the same way (no jitter).
                    self.traffic.animal_yield[i].timer = YIELD_SECS;
                } else {
                    let d = self.pick_sidestep(map, center, (push_x, push_y), (self.px, self.py), radius, body, Some(i), None);
                    self.traffic.animal_yield[i] = Yield { timer: YIELD_SECS, vx: d.0 * yield_speed, vy: d.1 * yield_speed };
                }
            }
        }
        // A neighbour that had to step aside but was boxed in by this animal asks it to make room.
        if let Some((push_x, push_y, ox, oy)) = self.traffic.animal_push[i].take() {
            if self.traffic.animal_yield[i].timer <= 0.0 {
                let d = self.pick_sidestep(map, center, (push_x, push_y), (ox, oy), radius, body, Some(i), None);
                self.traffic.animal_yield[i] = Yield { timer: YIELD_SECS, vx: d.0 * yield_speed, vy: d.1 * yield_speed };
            }
        }

        enum Mode { Yield, Leave, Wander }
        let (mode, vx, vy) = if self.traffic.animal_yield[i].timer > 0.0 {
            let y = &mut self.traffic.animal_yield[i];
            y.timer -= dt;
            (Mode::Yield, y.vx, y.vy)
        } else if let Some(zone) = keep_clear_at(map, center.0, center.1) {
            let d = self.zone_exit_direction(map, center, zone, radius, body, i);
            (Mode::Leave, d.0 * yield_speed, d.1 * yield_speed)
        } else {
            self.animals[i].move_timer -= dt;
            if self.animals[i].move_timer <= 0.0 {
                let h = self.traffic.next_decision(i);
                let (wx, wy, timer) = self.wander_choice(i, h);
                let a = &mut self.animals[i];
                a.move_timer = timer;
                a.vx = wx;
                a.vy = wy;
            }
            (Mode::Wander, self.animals[i].vx, self.animals[i].vy)
        };
        let wandering = matches!(mode, Mode::Wander);

        // Move one axis at a time against solids, the player, villagers and other animals.
        let (min_x, max_x, min_y, max_y) = Self::animal_bounds(map);
        let mut blocked_x = false;
        let mut blocked_y = false;
        // The animal that blocked a step, for the chained yield below.
        let mut in_the_way = None;
        let a = &self.animals[i];
        let next_x = (a.x + vx * dt).clamp(min_x, max_x);
        let from = (a.x + 8.0, a.y + 8.0);
        let to = (next_x + 8.0, from.1);
        let into_zone = wandering && keep_clear_at(map, to.0, to.1).is_some();
        let blocker = if into_zone { Some(Blocker::Solid) } else { self.actor_blocker(map, from, to, radius, body, Some(i), None, true) };
        if blocker.is_none() {
            self.animals[i].x = next_x;
        } else if vx != 0.0 {
            blocked_x = true;
            if let Some(Blocker::Animal(j)) = blocker {
                in_the_way = Some(j);
            }
        }
        let a = &self.animals[i];
        let next_y = (a.y + vy * dt).clamp(min_y, max_y);
        let from = (a.x + 8.0, a.y + 8.0);
        let to = (from.0, next_y + 8.0);
        let into_zone = wandering && keep_clear_at(map, to.0, to.1).is_some();
        let blocker = if into_zone { Some(Blocker::Solid) } else { self.actor_blocker(map, from, to, radius, body, Some(i), None, true) };
        if blocker.is_none() {
            self.animals[i].y = next_y;
        } else if vy != 0.0 {
            blocked_y = true;
            if let Some(Blocker::Animal(j)) = blocker {
                in_the_way.get_or_insert(j);
            }
        }
        // Not moving at all on the axes it tried.
        let stuck = (vx != 0.0 || vy != 0.0) && (vx == 0.0 || blocked_x) && (vy == 0.0 || blocked_y);

        let a = &mut self.animals[i];
        match mode {
            Mode::Wander => {
                if blocked_x {
                    a.vx = 0.0;
                }
                if blocked_y {
                    a.vy = 0.0;
                }
                if blocked_x || blocked_y {
                    a.move_timer = a.move_timer.min(0.25);
                }
            }
            Mode::Yield | Mode::Leave => {
                if stuck {
                    if matches!(mode, Mode::Yield) {
                        // Nowhere to go this way: the next bump picks another side.
                        self.traffic.animal_yield[i].timer = 0.0;
                    }
                    // Boxed in by another animal: ask it to make room (chained yield), so a
                    // crowd standing still cannot hold a doorway or the player forever.
                    if let Some(j) = in_the_way {
                        self.traffic.animal_push[j] = Some((vx, vy, center.0, center.1));
                    }
                }
                // Shown as walking; a fresh wander decision follows once it is done.
                a.vx = if blocked_x { 0.0 } else { vx };
                a.vy = if blocked_y { 0.0 } else { vy };
                a.move_timer = 0.0;
            }
        }
        if a.vx.abs() > 0.05 {
            a.dir = if a.vx >= 0.0 { 3 } else { 2 };
        }
        if a.vx.abs() + a.vy.abs() > 0.1 {
            a.anim_phase += dt * 7.0;
        }
    }

    /// A wander decision from hash `h`: (vx, vy, seconds). Directions whose next few steps lead
    /// into a keep-clear zone are skipped.
    fn wander_choice(&self, i: usize, h: u32) -> (f32, f32, f32) {
        let a = &self.animals[i];
        let timer = 1.2 + ((h % 20) as f32) * 0.12;
        if (h & 3) == 0 {
            return (0.0, 0.0, timer);
        }
        let speed = if a.kind == AnimalKind::Chicken { 22.0 } else { 14.0 };
        let center = (a.x + 8.0, a.y + 8.0);
        let first = (h >> 8) % 8;
        for k in 0..8 {
            let ang = (((first + k) % 8) as f32) * std::f32::consts::FRAC_PI_4;
            let (dx, dy) = (ang.cos(), ang.sin());
            if keep_clear_at(a.map, center.0 + dx * 24.0, center.1 + dy * 24.0).is_none() {
                return (dx * speed, dy * speed, timer);
            }
        }
        (0.0, 0.0, timer)
    }

    /// Which way an animal standing in `zone` walks out: the zone's exit direction, or the
    /// nearest free direction around it.
    fn zone_exit_direction(&self, map: MapId, center: (f32, f32), zone: &crate::traffic::Zone, radius: f32, body: (f32, f32), i: usize) -> (f32, f32) {
        let mut out = zone.leave;
        if out == (0.0, 0.0) {
            let mid = ((zone.x0 + zone.x1) * 8.0, (zone.y0 + zone.y1) * 8.0);
            let d = (center.0 - mid.0, center.1 - mid.1);
            let l = (d.0 * d.0 + d.1 * d.1).sqrt();
            out = if l > 1e-3 { (d.0 / l, d.1 / l) } else { (0.0, 1.0) };
        }
        let turn = |d: (f32, f32), ang: f32| (d.0 * ang.cos() - d.1 * ang.sin(), d.0 * ang.sin() + d.1 * ang.cos());
        use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
        for ang in [0.0, FRAC_PI_4, -FRAC_PI_4, FRAC_PI_2, -FRAC_PI_2] {
            let d = turn(out, ang);
            let probe = (center.0 + d.0 * 10.0, center.1 + d.1 * 10.0);
            if self.actor_can_move(map, center, probe, radius, body, Some(i), None, true) {
                return d;
            }
        }
        (0.0, 0.0)
    }

    pub(super) fn animal_body(kind: AnimalKind) -> (f32, f32) {
        if kind == AnimalKind::Chicken { (6.0, 6.0) } else { (9.0, 8.0) }
    }

    pub fn find_nearby_animal(&self, max_dist: f32) -> Option<usize> {
        let mut best = None;
        let mut best_d2 = max_dist * max_dist;
        for (i, a) in self.animals.iter().enumerate() {
            if a.map == self.map {
                let dx = a.x + 8.0 - self.px;
                let dy = a.y + 8.0 - self.py;
                let d2 = dx * dx + dy * dy;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best = Some(i);
                }
            }
        }
        best
    }

    pub(super) fn fill_trough(&mut self) {
        // Check if holding Fodder or any Fodder in inventory
        let mut f_slot = None;
        if self.inv[self.selected_slot].item == ITEM_FODDER {
            f_slot = Some(self.selected_slot);
        } else {
            for (i, s) in self.inv.iter().enumerate() {
                if s.item == ITEM_FODDER {
                    f_slot = Some(i);
                    break;
                }
            }
        }
        if let Some(sl) = f_slot {
            self.consume_slot(sl, 1);
            self.trough_feed += 3;
            for a in self.animals.iter_mut() {
                a.fed_today = true;
            }
            self.push_sfx(SFX_PLANT);
            self.show_toast(&format!("Abasteceu o cocho! Ração disponível: {} porções 🌾", self.trough_feed));
        } else {
            self.show_toast(&format!(
                "Cocho tem {} porções. Corte grama alta com a Foice para obter Feno!",
                self.trough_feed
            ));
        }
    }

    pub(super) fn pet_animal(&mut self, idx: usize) {
        let ax = self.animals[idx].x + 8.0;
        let ay = self.animals[idx].y;
        let kind = self.animals[idx].kind;
        let name = self.animals[idx].name;
        if !self.animals[idx].petted_today {
            self.animals[idx].petted_today = true;
            self.animals[idx].affection = (self.animals[idx].affection + 35).min(500);
        }
        self.animals[idx].emote_timer = 1.4;
        self.animals[idx].emote_kind = 1;
        let hearts = self.animals[idx].affection / 100;
        self.push_sfx(match kind {
            AnimalKind::Cow => SFX_COW,
            AnimalKind::Chicken => SFX_CHICKEN,
            AnimalKind::Sheep => SFX_SHEEP,
        });
        self.spawn_particles(ax, ay, 5, hex(0xFF4769), 1);
        self.show_toast(&format!("{} adorou o carinho! ({}/5 ❤️)", name, hearts));
    }

    /// Uses the held care tool on one animal: milker on a cow, shears on a sheep, fodder on
    /// any. Returns whether the tool applied to that animal.
    pub(crate) fn care_for_animal(&mut self, idx: usize) -> bool {
        let held = self.inv[self.selected_slot].item;
        let kind = self.animals[idx].kind;
        let applies = match held {
            ITEM_MILKER => kind == AnimalKind::Cow,
            ITEM_SHEARS => kind == AnimalKind::Sheep,
            ITEM_FODDER => true,
            _ => false,
        };
        if !applies {
            return false;
        }
        // Face the animal, as `use_active_item` faces its target tile.
        let (dx, dy) = (self.animals[idx].x + 8.0 - self.px, self.animals[idx].y + 8.0 - self.py);
        self.pdir = if dx.abs() > dy.abs() {
            if dx > 0.0 { 3 } else { 2 }
        } else if dy > 0.0 {
            0
        } else {
            1
        };
        match held {
            ITEM_MILKER => self.milk_cow(idx),
            ITEM_SHEARS => self.shear_sheep(idx),
            _ => self.hand_feed_animal(idx),
        }
        true
    }

    fn hand_feed_animal(&mut self, idx: usize) {
        if self.consume_slot(self.selected_slot, 1) {
            self.animals[idx].fed_today = true;
            self.animals[idx].affection = (self.animals[idx].affection + 25).min(500);
            self.animals[idx].emote_timer = 1.3;
            self.animals[idx].emote_kind = 1;
            let name = self.animals[idx].name;
            self.push_sfx(SFX_HEART);
            self.show_toast(&format!("Alimentou {} com Feno fresquinho! 🌾", name));
        }
    }

    fn milk_cow(&mut self, idx: usize) {
        if !self.animals[idx].product_ready {
            self.show_toast("Esta vaca já foi ordenhada hoje!");
            return;
        }
        let high = self.animals[idx].affection >= 350;
        let item = if high { ITEM_GOLDEN_MILK } else { ITEM_MILK };
        if self.add_item(item, 1) {
            self.animals[idx].product_ready = false;
            self.animals[idx].affection = (self.animals[idx].affection + 15).min(500);
            self.swing_timer = 0.22;
            self.push_sfx(SFX_COW);
            self.show_toast(&format!("Ordenhou {} e obteve {}! 🥛", self.animals[idx].name, item_name(item)));
        }
    }

    fn shear_sheep(&mut self, idx: usize) {
        if self.animals[idx].wool_days > 0 {
            self.show_toast(&format!(
                "A lã de {} crescerá novamente em {} dia(s)!",
                self.animals[idx].name, self.animals[idx].wool_days
            ));
            return;
        }
        let high = self.animals[idx].affection >= 350;
        let item = if high { ITEM_FINE_WOOL } else { ITEM_WOOL };
        if self.add_item(item, 1) {
            self.animals[idx].wool_days = 3;
            self.animals[idx].product_ready = false;
            self.animals[idx].affection = (self.animals[idx].affection + 20).min(500);
            self.swing_timer = 0.22;
            self.push_sfx(SFX_SHEEP);
            self.show_toast(&format!("Tosquiou {} e obteve {}! 🧶", self.animals[idx].name, item_name(item)));
        }
    }
}
