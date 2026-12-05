//! Colisão e movimento: o teste de passo de qualquer personagem contra tiles sólidos, jogador,
//! moradores e animais; o movimento do jogador; a escolha do passo de lado; o tile à frente.

use super::*;
use crate::traffic::{keep_clear_at, sidesteps, Blocker};

impl Game {
    fn deepens_overlap(
        from: (f32, f32), to: (f32, f32), other: (f32, f32),
        half_width: f32, half_height: f32,
    ) -> bool {
        let area = |p: (f32, f32)| {
            (half_width - (p.0 - other.0).abs()).max(0.0)
                * (half_height - (p.1 - other.1).abs()).max(0.0)
        };
        let old_area = area(from);
        let new_area = area(to);
        // Block entry and deeper overlap, while allowing escape after a save or warp.
        new_area > 0.0 && (old_area == 0.0 || new_area > old_area + 0.001)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn actor_can_move(
        &self,
        map: MapId,
        from: (f32, f32),
        to: (f32, f32),
        radius: f32,
        body: (f32, f32),
        ignore_animal: Option<usize>,
        ignore_npc: Option<usize>,
        collide_player: bool,
    ) -> bool {
        self.actor_blocker(map, from, to, radius, body, ignore_animal, ignore_npc, collide_player).is_none()
    }

    /// What would stop a character of `radius`/`body` stepping from `from` to `to`, if anything.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn actor_blocker(
        &self,
        map: MapId,
        from: (f32, f32),
        to: (f32, f32),
        radius: f32,
        body: (f32, f32),
        ignore_animal: Option<usize>,
        ignore_npc: Option<usize>,
        collide_player: bool,
    ) -> Option<Blocker> {
        let corners = [
            ((to.0 - radius).floor() as i32 >> 4, (to.1 - radius).floor() as i32 >> 4),
            ((to.0 + radius).floor() as i32 >> 4, (to.1 - radius).floor() as i32 >> 4),
            ((to.0 - radius).floor() as i32 >> 4, (to.1 + radius).floor() as i32 >> 4),
            ((to.0 + radius).floor() as i32 >> 4, (to.1 + radius).floor() as i32 >> 4),
        ];
        if corners.iter().any(|&(tx, ty)| self.is_solid(map, tx, ty)) {
            return Some(Blocker::Solid);
        }
        if collide_player && map == self.map && Self::deepens_overlap(from, to, (self.px, self.py), body.0 + 7.0, body.1 + 6.0) {
            return Some(Blocker::Player);
        }
        for (i, n) in self.npcs.iter().enumerate() {
            if Some(i) != ignore_npc && n.map == map && Self::deepens_overlap(from, to, (n.x, n.y), body.0 + 7.0, body.1 + 6.0) {
                return Some(Blocker::Npc(i));
            }
        }
        for (i, a) in self.animals.iter().enumerate() {
            let animal_body = Self::animal_body(a.kind);
            if Some(i) != ignore_animal && a.map == map
                && Self::deepens_overlap(from, to, (a.x + 8.0, a.y + 8.0), body.0 + animal_body.0, body.1 + animal_body.1) {
                return Some(Blocker::Animal(i));
            }
        }
        None
    }

    pub(super) fn try_move_player(&mut self, dx: f32, dy: f32) {
        let nx = self.px + dx;
        let ny = self.py + dy;
        match self.actor_blocker(self.map, (self.px, self.py), (nx, ny), 5.0, (7.0, 6.0), None, None, false) {
            None => {
                self.px = nx;
                self.py = ny;
            }
            // Walking into a character asks it to step aside (see `traffic.rs`).
            Some(b @ (Blocker::Animal(_) | Blocker::Npc(_))) => {
                self.traffic.player_bump = match self.traffic.player_bump {
                    Some((prev, x, y)) if prev == b => Some((b, x + dx, y + dy)),
                    _ => Some((b, dx, dy)),
                };
            }
            Some(_) => {}
        }
    }

    /// Picks the sideways walk of a character pushed from `pusher` (the player, or an animal
    /// that was itself boxed in): away from the push line first, then the other side, then
    /// straight ahead; out of keep-clear zones if possible.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pick_sidestep(
        &self,
        map: MapId,
        center: (f32, f32),
        push: (f32, f32),
        pusher: (f32, f32),
        radius: f32,
        body: (f32, f32),
        me_animal: Option<usize>,
        me_npc: Option<usize>,
    ) -> (f32, f32) {
        let rel = (center.0 - pusher.0, center.1 - pusher.1);
        let [a, b] = sidesteps(push, rel);
        let len = (push.0 * push.0 + push.1 * push.1).sqrt().max(1e-6);
        let ahead = (push.0 / len, push.1 / len);
        let free = |d: (f32, f32)| {
            let probe = (center.0 + d.0 * 10.0, center.1 + d.1 * 10.0);
            self.actor_can_move(map, center, probe, radius, body, me_animal, me_npc, true)
        };
        let clear = |d: (f32, f32)| keep_clear_at(map, center.0 + d.0 * 10.0, center.1 + d.1 * 10.0).is_none();
        [a, b].into_iter().find(|&d| free(d) && clear(d)).or_else(|| [a, b, ahead].into_iter().find(|&d| free(d))).unwrap_or(a)
    }

    pub fn front_tile(&self) -> (i32, i32) {
        let tx = (self.px as i32) >> 4;
        let ty = (self.py as i32) >> 4;
        match self.pdir {
            0 => (tx, ty + 1),
            1 => (tx, ty - 1),
            2 => (tx - 1, ty),
            _ => (tx + 1, ty),
        }
    }
}

#[cfg(test)]
mod collision_tests {
    use super::*;

    #[test]
    fn player_stops_at_characters_but_can_slide_and_leave_an_overlap() {
        let mut game = Game::new();
        let cow = &game.animals[0];
        let (cow_x, cow_y) = (cow.x + 8.0, cow.y + 8.0);
        game.px = cow_x - 22.0;
        game.py = cow_y;
        for _ in 0..12 { game.try_move_player(2.0, 0.0); }
        assert!(game.px <= cow_x - 13.0);
        let stopped_x = game.px;
        game.try_move_player(0.0, 4.0);
        assert_eq!(game.px, stopped_x);
        assert!(game.py > cow_y);
        assert_eq!(game.find_nearby_animal(28.0), Some(0));

        game.map = MapId::Town;
        let (npc_x, npc_y) = (game.npcs[NPC_KAREN].x, game.npcs[NPC_KAREN].y);
        game.px = npc_x - 20.0;
        game.py = npc_y;
        for _ in 0..12 { game.try_move_player(2.0, 0.0); }
        assert!(game.px <= npc_x - 11.0);
        assert_eq!(game.find_nearby_npc(28.0), Some(NPC_KAREN));

        game.px = npc_x;
        game.py = npc_y;
        game.try_move_player(-2.0, 0.0);
        assert!(game.px < npc_x, "existing overlaps must be escapable");
    }

    #[test]
    fn player_cannot_cut_through_an_animals_corner() {
        let mut game = Game::new();
        for i in 0..game.animals.len() {
            let animal = &game.animals[i];
            let (half_w, half_h) = Game::animal_body(animal.kind);
            let center_x = animal.x + 8.0;
            let center_y = animal.y + 8.0;
            game.px = center_x - half_w - 7.0;
            game.py = center_y - half_h - 6.0;
            let start = (game.px, game.py);
            game.try_move_player(2.0, 0.0);
            game.try_move_player(0.0, 2.0);
            assert!(game.px > start.0, "player should reach animal {i}");
            assert_eq!(game.py, start.1, "player entered animal {i} diagonally");
        }
    }

    #[test]
    fn roaming_animals_respect_player_each_other_and_fences() {
        let mut game = Game::new();
        let (cow_x, cow_y) = (game.animals[0].x + 8.0, game.animals[0].y + 8.0);
        game.px = cow_x + 18.0;
        game.py = cow_y;
        game.animals[0].vx = 14.0;
        game.animals[0].vy = 0.0;
        game.animals[0].move_timer = 100.0;
        for _ in 0..40 { game.tick(0.05); }
        assert!(game.px - (game.animals[0].x + 8.0) >= 13.0 - 0.01);

        game.px = 11.5 * 16.0;
        game.py = 8.2 * 16.0;
        game.animals[0].x = 30.5 * 16.0;
        game.animals[0].y = 9.0 * 16.0;
        game.animals[0].vx = 14.0;
        game.animals[0].move_timer = 100.0;
        game.animals[1].x = game.animals[0].x + 25.0;
        game.animals[1].y = game.animals[0].y;
        game.animals[1].vx = 0.0;
        game.animals[1].vy = 0.0;
        game.animals[1].move_timer = 100.0;
        for _ in 0..40 { game.tick(0.05); }
        let dx = game.animals[1].x - game.animals[0].x;
        let dy = game.animals[1].y - game.animals[0].y;
        assert!(dx * dx + dy * dy >= 13.0 * 13.0 - 0.1,
            "cow=({}, {}) chicken=({}, {})", game.animals[0].x, game.animals[0].y, game.animals[1].x, game.animals[1].y);

        let from = (27.5 * 16.0, 10.0 * 16.0);
        let into_fence = (26.5 * 16.0, 10.0 * 16.0);
        assert!(!game.actor_can_move(MapId::Farm, from, into_fence, 8.0, (9.0, 8.0), Some(0), None, true));
    }

    #[test]
    fn villagers_follow_walkable_routes_without_overlapping() {
        let mut game = Game::new();
        for frame in 0..1200 {
            game.tick(0.05);
            for i in 0..ROMANCE_COUNT {
                let npc = &game.npcs[i];
                if npc.map != MapId::Town { continue; }
                let corners = [
                    (npc.x - 6.0, npc.y - 6.0), (npc.x + 6.0, npc.y - 6.0),
                    (npc.x - 6.0, npc.y + 6.0), (npc.x + 6.0, npc.y + 6.0),
                ];
                for (x, y) in corners {
                    assert!(!game.is_solid(MapId::Town, x.floor() as i32 >> 4, y.floor() as i32 >> 4), "NPC {i} crossed a wall");
                }
                for other in game.npcs.iter().take(i) {
                    if other.map != MapId::Town { continue; }
                    let d2 = (npc.x - other.x).powi(2) + (npc.y - other.y).powi(2);
                    assert!(d2 >= 12.0 * 12.0 - 0.1,
                        "villagers {i} and {} overlapped at frame {frame}: ({}, {}) and ({}, {})",
                        other.id, npc.x, npc.y, other.x, other.y);
                }
            }
        }
        assert!(game.npcs[NPC_ANN].y < 25.0 * 16.0, "Ann should leave the shop avenue");
    }

    #[test]
    fn east_road_and_bridge_reach_the_mountain_on_foot() {
        let mut game = Game::new();
        for x in 8..FARM_W {
            assert!(!game.is_solid(MapId::Farm, x as i32, 15), "farm road blocked at {x}");
        }
        for x in 1..TOWN_W {
            assert!(!game.is_solid(MapId::Town, x as i32, 15), "town road blocked at {x}");
        }

        game.map = MapId::Town;
        game.px = 41.5 * 16.0;
        game.py = 16.5 * 16.0;
        for _ in 0..48 {
            game.try_move_player(2.0, 0.0);
            game.check_warps();
            if game.map == MapId::Mountain { break; }
        }
        assert_eq!(game.map, MapId::Mountain, "the town road should lead to the mountain");
        assert_eq!(game.get_tile(MapId::Mountain, 28, 12), 40);
        game.px = 27.5 * 16.0;
        game.py = 12.5 * 16.0;
        for _ in 0..8 {
            game.try_move_player(2.0, 0.0);
            game.check_warps();
            if game.map == MapId::Mine { break; }
        }
        assert_eq!(game.map, MapId::Mine, "walking into the cave should enter the mine");
        assert_eq!(game.mine_floor, 1);
    }
}
