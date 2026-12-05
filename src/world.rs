use crate::traffic::{keep_clear_at, sidesteps, Blocker, Yield, YIELD_SECS, YIELD_SPEED_LARGE, YIELD_SPEED_SMALL, YIELD_SPEED_VILLAGER};
use crate::npcs::*;
use crate::cooking::*;
use crate::mine::{MINE_FLOORS, MINE_H, MINE_W};
use crate::progression::{PlacedDecoration, PlacedStructure, SKILL_COUNT};
use crate::render::*;
use crate::types::*;

pub const FARM_W: usize = 44;
pub const FARM_H: usize = 32;
pub const TOWN_W: usize = 48;
pub const TOWN_H: usize = 34;
pub const MOUNTAIN_W: usize = 32;
pub const MOUNTAIN_H: usize = 26;
pub const INDOOR_W: usize = 16;
pub const INDOOR_H: usize = 12;

// Sound event IDs popped by JS WebAudio synth
pub const SFX_HOE: u8 = 1;
pub const SFX_WATER: u8 = 2;
pub const SFX_CHOP: u8 = 3;
pub const SFX_PICK: u8 = 4;
pub const SFX_SCYTHE: u8 = 5;
pub const SFX_PLANT: u8 = 6;
pub const SFX_HARVEST: u8 = 7;
pub const SFX_COIN: u8 = 8;
pub const SFX_COW: u8 = 9;
pub const SFX_CHICKEN: u8 = 10;
pub const SFX_SHEEP: u8 = 11;
pub const SFX_HEART: u8 = 12;
pub const SFX_DOOR: u8 = 13;
pub const SFX_UPGRADE: u8 = 14;
pub const SFX_EAT: u8 = 15;
pub const SFX_ERROR: u8 = 16;

pub struct Game {
    pub rng: u32,
    pub tick_count: u32,
    /// Shared-space rules: keep-clear zones, yielding, deterministic wander (not saved).
    pub traffic: crate::traffic::Traffic,

    // Calendar & Clock
    pub day: u32,          // 1..=14 per season
    pub season: Season,
    pub year: u32,
    pub weather: Weather,
    pub minutes: f32,      // 360.0 (06:00) .. 1560.0 (02:00 AM)

    // Player
    pub map: MapId,
    pub px: f32,
    pub py: f32,
    pub pdir: u8,          // 0=down, 1=up, 2=left, 3=right
    pub walk_anim: f32,
    pub swing_timer: f32,
    pub energy: i32,
    pub max_energy: i32,
    pub gold: u32,
    pub pending_shipping_gold: u32,
    pub last_shipped_gold: u32,
    pub total_earned: u32,

    // Watering can & Tool levels (indices 0..5 for Hoe, WateringCan, Axe, Pickaxe, Scythe)
    pub water_charges: i32,
    pub max_water: i32,
    pub tool_levels: [u8; 5], // 1=Normal, 2=Cobre, 3=Prata, 4=Ouro, 5=Mithril
    pub fishing: FishingState,
    pub fish_caught: [u16; FISH_COUNT],
    pub skill_xp: [u32; SKILL_COUNT],
    pub skill_points: u16,
    pub skill_unlocks: u16,
    pub structures: Vec<PlacedStructure>,
    pub decorations: Vec<PlacedDecoration>,
    pub house_level: u8,
    pub house_style: u8,
    pub recipe_unlocks: u16,
    pub kitchen_open: bool,
    pub buff_kind: u8,
    pub buff_minutes: f32,

    // Inventory
    pub inv: [InvSlot; INV_SIZE],
    pub selected_slot: usize,

    // Input state
    pub input_mask: u8,    // bit0=up, 1=down, 2=left, 3=right
    pub hover_tx: i32,
    pub hover_ty: i32,

    // Maps & Farm
    pub farm_tiles: [u8; FARM_W * FARM_H],
    pub farm_plots: [FarmPlot; FARM_W * FARM_H],
    pub town_tiles: [u8; TOWN_W * TOWN_H],
    pub mountain_tiles: [u8; MOUNTAIN_W * MOUNTAIN_H],
    pub indoor_tiles: [[u8; INDOOR_W * INDOOR_H]; 7], // Farmhouse, General, Ranch, Blacksmith, Tavern, Barn, Coop
    pub mine_tiles: [u8; MINE_W * MINE_H],
    pub mine_damage: [u8; MINE_W * MINE_H],
    pub mine_floor: u16,
    pub mine_deepest: u16,
    pub mine_broken: u8,
    pub mine_seed: u32,
    pub mine_chests: u16,
    pub coop_eggs: [u8; INDOOR_W * INDOOR_H],         // 0=none, 1=egg, 2=golden_egg

    // Livestock & Pasture
    pub animals: Vec<Animal>,
    pub trough_feed: u16,

    // Villagers & Romances
    pub npcs: [NpcState; NPC_COUNT],
    pub married_to: Option<usize>,

    // Particles & Ambient Wildlife
    pub particles: [Particle; 160],
    pub critters: [Critter; 14],

    // UI Modal / Event feedback for JS frontend
    pub active_shop: u8,          // 0=none, 1=GeneralStore, 2=Ranch, 3=Blacksmith, 4=Tavern
    pub active_dialogue_npc: i32, // -1 = none, 0..8 = NPC id
    pub dialogue_text: String,
    pub dialogue_sub: String,
    pub toast_text: String,
    pub toast_timer: f32,
    pub morning_summary: String,
    pub context_hint: String,

    // Audio queue
    pub sfx_queue: [u8; 16],
    pub sfx_head: usize,
    pub sfx_tail: usize,

    // Framebuffers in WASM memory
    pub fb: Vec<u32>,
    pub icon_buf: [u32; 16 * 16],
    pub portrait_buf: [u32; 48 * 48],
    pub ui_json: String,
    pub save_json: String,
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

#[cfg(test)]
#[path = "world_traffic_tests.rs"]
mod traffic_tests;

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

impl Game {
    pub fn new() -> Self {
        let mut g = Self {
            rng: 0xC0FFEE42,
            tick_count: 0,
            traffic: Default::default(),
            day: 1,
            season: Season::Primavera,
            year: 1,
            weather: Weather::Sunny,
            minutes: 360.0, // 06:00 AM
            map: MapId::Farm,
            px: 11.5 * 16.0,
            py: 8.2 * 16.0,
            pdir: 0,
            walk_anim: 0.0,
            swing_timer: 0.0,
            energy: 150,
            max_energy: 150,
            gold: 650,
            pending_shipping_gold: 0,
            last_shipped_gold: 0,
            total_earned: 0,
            water_charges: 40,
            max_water: 40,
            tool_levels: [1, 1, 1, 1, 1],
            fishing: FishingState::default(),
            fish_caught: [0; FISH_COUNT],
            skill_xp: [0; SKILL_COUNT],
            skill_points: 0,
            skill_unlocks: 0,
            structures: Vec::new(),
            decorations: Vec::new(),
            house_level: 0,
            house_style: 0,
            inv: [InvSlot::default(); INV_SIZE],
            selected_slot: 0,
            input_mask: 0,
            hover_tx: -1,
            hover_ty: -1,
            farm_tiles: [0; FARM_W * FARM_H],
            farm_plots: [FarmPlot::default(); FARM_W * FARM_H],
            town_tiles: [0; TOWN_W * TOWN_H],
            mountain_tiles: [0; MOUNTAIN_W * MOUNTAIN_H],
            indoor_tiles: [[0; INDOOR_W * INDOOR_H]; 7],
            mine_tiles: [41; MINE_W * MINE_H],
            mine_damage: [0; MINE_W * MINE_H],
            mine_floor: 1,
            mine_deepest: 1,
            mine_broken: 0,
            mine_seed: 0xA17E_2026,
            mine_chests: 0,
            coop_eggs: [0; INDOOR_W * INDOOR_H],
            animals: Vec::with_capacity(16),
            trough_feed: 6,
            npcs: core::array::from_fn(|id| NpcState {
                id,
                map: MapId::Farmhouse,
                x: 20.0 * 16.0,
                y: 16.0 * 16.0,
                home_x: 20.0 * 16.0,
                home_y: 16.0 * 16.0,
                target_x: 20.0 * 16.0,
                target_y: 16.0 * 16.0,
                route_step: 0,
                wait_timer: 1.5,
                walk_anim: 0.0,
                dir: 0,
                anim_phase: 0.0,
                points: 50,
                talked_today: false,
                gifted_today: false,
                status: RelationStatus::Single,
                heart_events_seen: 0,
            }),
            married_to: None,
            particles: [Particle::default(); 160],
            critters: [Critter::default(); 14],
            active_shop: 0,
            recipe_unlocks: 0,
            kitchen_open: false,
            buff_kind: BUFF_NONE,
            buff_minutes: 0.0,
            active_dialogue_npc: -1,
            dialogue_text: String::new(),
            dialogue_sub: String::new(),
            toast_text: String::from("Bem-vindo à Fazenda Vale Verde! Use WASD para andar e 1-9/Clique para ferramentas!"),
            toast_timer: 6.5,
            morning_summary: String::new(),
            context_hint: String::new(),
            sfx_queue: [0; 16],
            sfx_head: 0,
            sfx_tail: 0,
            fb: vec![0; SCREEN_W * SCREEN_H],
            icon_buf: [0; 256],
            portrait_buf: [0; 48 * 48],
            ui_json: String::with_capacity(8192),
            save_json: String::with_capacity(16384),
        };
        g.build_maps();
        g.generate_mine_floor();
        g.setup_starter_state();
        g.init_critters();
        g.update_npc_schedules();
        g.sync_animal_locations();
        g
    }

    #[inline]
    pub fn rand_u32(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    pub fn push_sfx(&mut self, sfx: u8) {
        let next = (self.sfx_tail + 1) % self.sfx_queue.len();
        if next != self.sfx_head {
            self.sfx_queue[self.sfx_tail] = sfx;
            self.sfx_tail = next;
        }
    }

    pub fn pop_sfx(&mut self) -> u8 {
        if self.sfx_head == self.sfx_tail {
            return 0;
        }
        let s = self.sfx_queue[self.sfx_head];
        self.sfx_head = (self.sfx_head + 1) % self.sfx_queue.len();
        s
    }

    pub fn show_toast(&mut self, msg: &str) {
        self.toast_text.clear();
        self.toast_text.push_str(msg);
        self.toast_timer = 3.8;
    }

    pub fn spawn_particles(&mut self, wx: f32, wy: f32, count: usize, color: u32, kind: u8) {
        let mut spawned = 0;
        for i in 0..self.particles.len() {
            if !self.particles[i].active {
                let r1 = (self.rand_u32() % 100) as f32 / 50.0 - 1.0;
                let r2 = (self.rand_u32() % 100) as f32 / 50.0 - 1.3;
                let p = &mut self.particles[i];
                p.active = true;
                p.x = wx + r1 * 4.0;
                p.y = wy + r2 * 3.0;
                p.vx = r1 * 26.0;
                p.vy = if kind == 1 || kind == 5 { -18.0 - (r2.abs() * 10.0) } else { r2 * 28.0 - 10.0 };
                p.max_life = if kind == 1 { 1.1 } else { 0.55 };
                p.life = p.max_life;
                p.color = color;
                p.size = 2;
                p.kind = kind;
                spawned += 1;
                if spawned >= count {
                    break;
                }
            }
        }
    }

    fn build_maps(&mut self) {
        // 1. Build Farm (44 x 32)
        self.farm_tiles.fill(0);
        for x in 0..FARM_W {
            self.farm_tiles[x] = 15; // Top border trees
            self.farm_tiles[(FARM_H - 1) * FARM_W + x] = 15; // Bottom border trees
        }
        for y in 0..FARM_H {
            self.farm_tiles[y * FARM_W] = 15; // Left border trees
            if !(14..=17).contains(&y) {
                self.farm_tiles[y * FARM_W + (FARM_W - 1)] = 15; // Right border trees except road
            }
        }

        // Main dirt roads on Farm
        for x in 8..FARM_W {
            self.farm_tiles[15 * FARM_W + x] = 1;
            self.farm_tiles[16 * FARM_W + x] = 1;
        }
        for y in 7..=16 {
            self.farm_tiles[y * FARM_W + 8] = 1;
            self.farm_tiles[y * FARM_W + 9] = 1;
        }
        for y in 13..=15 {
            self.farm_tiles[y * FARM_W + 27] = 1;
            self.farm_tiles[y * FARM_W + 28] = 1;
        }

        // Farmhouse footprint at bx=5, by=3, w=6, h=4 (door at x=8, y=6)
        for y in 3..7 {
            for x in 5..11 {
                self.farm_tiles[y * FARM_W + x] = 6;
            }
        }
        self.farm_tiles[6 * FARM_W + 8] = 7; // Farmhouse Door!

        // Shipping Bin & Water Well & Streetlamp
        self.farm_tiles[6 * FARM_W + 12] = 10;
        self.farm_tiles[6 * FARM_W + 13] = 10;
        self.farm_tiles[6 * FARM_W + 15] = 11; // Well
        self.farm_tiles[14 * FARM_W + 10] = 14; // Lantern by porch
        self.farm_tiles[14 * FARM_W + 41] = 14; // Lantern by East exit

        // Scenic Pond in SW
        for y in 23..=27 {
            for x in 4..=9 {
                self.farm_tiles[y * FARM_W + x] = 3;
            }
        }

        // Fenced Animal Pasture in NE: x in 26..=40, y in 3..=13
        for x in 26..=40 {
            self.farm_tiles[3 * FARM_W + x] = 4;
            if !(27..=29).contains(&x) {
                self.farm_tiles[13 * FARM_W + x] = 4;
            } else {
                self.farm_tiles[13 * FARM_W + x] = 1; // Open pasture walkway
            }
        }
        for y in 3..=13 {
            self.farm_tiles[y * FARM_W + 26] = 4;
            self.farm_tiles[y * FARM_W + 40] = 4;
        }
        // Barn (bx=27, by=2, w=6, h=4, door at 30,5) & Coop (bx=34, by=2, w=5, h=4, door at 36,5)
        for y in 2..6 {
            for x in 27..33 {
                self.farm_tiles[y * FARM_W + x] = 6;
            }
            for x in 34..39 {
                self.farm_tiles[y * FARM_W + x] = 6;
            }
        }
        self.farm_tiles[5 * FARM_W + 30] = 7; // Celeiro Door!
        self.farm_tiles[5 * FARM_W + 36] = 7; // Galinheiro Door!
        // Feed Troughs inside pasture (keeping door approaches 30,6 & 36,6 clear!)
        for tx in [28, 32, 38] {
            self.farm_tiles[6 * FARM_W + tx] = 12;
        }

        // Small landmarks break up the open field without closing the main paths.
        for (x, y, tile) in [
            (18, 5, 15), (22, 7, 15), (4, 19, 15), (16, 25, 15),
            (20, 5, 19), (23, 9, 19), (18, 11, 19), (21, 21, 19),
            (35, 18, 19), (38, 20, 19), (17, 8, 28), (20, 12, 28),
            (27, 7, 21), (37, 8, 21), (13, 7, 27),
        ] {
            let idx = y * FARM_W + x;
            if self.farm_tiles[idx] == 0 { self.farm_tiles[idx] = tile; }
        }

        // Scatter natural farm obstacles (weeds, stones, branches, ore rocks, tall grass, flowers)
        for y in 8..29 {
            for x in 3..39 {
                let idx = y * FARM_W + x;
                if self.farm_tiles[idx] != 0 {
                    continue;
                }
                // Keep immediate porch & pasture interior clean
                if (6..=15).contains(&x) && (7..=11).contains(&y) {
                    continue;
                }
                if (26..=40).contains(&x) && (3..=13).contains(&y) {
                    if (self.rand_u32() % 9) == 0 && y >= 8 {
                        self.farm_plots[idx].obstacle = 6; // Tall fodder grass in pasture!
                    }
                    continue;
                }
                let r = self.rand_u32() % 100;
                if r < 7 {
                    self.farm_plots[idx].obstacle = 1; // Weed
                } else if r < 12 {
                    self.farm_plots[idx].obstacle = 2; // Stone
                } else if r < 16 {
                    self.farm_plots[idx].obstacle = 3; // Wood branch
                } else if r < 19 {
                    self.farm_plots[idx].obstacle = 4; // Ore rock!
                } else if r < 22 {
                    self.farm_plots[idx].obstacle = 5; // Wildflower!
                } else if r < 29 {
                    self.farm_plots[idx].obstacle = 6; // Tall grass (Scythe -> Fodder!)
                }
            }
        }

        // Starter demo patch right near Farmhouse & Well!
        for x in 11..=14 {
            let idx = 9 * FARM_W + x;
            self.farm_plots[idx].obstacle = 0;
            self.farm_plots[idx].tilled = true;
            if x <= 12 {
                self.farm_plots[idx].has_crop = true;
                self.farm_plots[idx].crop = CropKind::Turnip as u8;
                self.farm_plots[idx].days_grown = 2;
                self.farm_plots[idx].watered = true;
            }
        }

        // 2. Build Vila Mineral (Town: 48 x 34)
        self.town_tiles.fill(0);
        for x in 0..TOWN_W {
            self.town_tiles[x] = 15;
            self.town_tiles[(TOWN_H - 1) * TOWN_W + x] = 15;
        }
        for y in 0..TOWN_H {
            if !(14..=17).contains(&y) {
                self.town_tiles[y * TOWN_W] = 15;
            }
            if !(14..=17).contains(&y) {
                self.town_tiles[y * TOWN_W + (TOWN_W - 1)] = 15;
            }
        }

        // West Road from Farm -> Rose Square -> East Bridge -> Scenic Garden
        for x in 0..45 {
            for y in 14..=17 {
                self.town_tiles[y * TOWN_W + x] = 2;
            }
        }
        // Rose Square Cobblestone Plaza (center)
        for y in 11..=21 {
            for x in 16..=32 {
                self.town_tiles[y * TOWN_W + x] = 2;
            }
        }
        // Flowerbeds framing Rose Square
        for x in [17, 18, 29, 30] {
            self.town_tiles[11 * TOWN_W + x] = 9;
            self.town_tiles[21 * TOWN_W + x] = 9;
        }
        // Fountain in Rose Square center (2x2 footprint at 24..=25, 16..=17)
        self.town_tiles[16 * TOWN_W + 24] = 16;
        self.town_tiles[16 * TOWN_W + 25] = 16;
        self.town_tiles[17 * TOWN_W + 24] = 16;
        self.town_tiles[17 * TOWN_W + 25] = 16;

        // North & South Shop Avenues
        for y in 9..=26 {
            for x in 9..=11 {
                self.town_tiles[y * TOWN_W + x] = 2;
            }
            for x in 29..=31 {
                self.town_tiles[y * TOWN_W + x] = 2;
            }
        }

        // Crystal River + Wooden Bridge
        for y in 1..(TOWN_H - 1) {
            for x in 39..=41 {
                self.town_tiles[y * TOWN_W + x] = if (14..=17).contains(&y) { 5 } else { 3 };
            }
        }
        // Scenic East Garden Flowers & Trees
        for y in [11, 20] {
            for x in 43..=45 {
                self.town_tiles[y * TOWN_W + x] = 9;
            }
        }

        // 4 Town Shop Buildings:
        // (1) Armazém Geral do Jeff: bx=7, by=4, w=7, h=5, door at (10, 8)
        self.place_town_building(7, 4, 7, 5, 10, 8);
        // (2) Rancho Yodel do Barley: bx=7, by=22, w=7, h=5, door at (10, 26) -> wait: if door is at bottom, approach from top or bottom?
        // Let's put South buildings at by=24, h=5 with door at (10, 28) AND avenue going down to y=30 so player walks easily around front door!
        for y in 26..=30 {
            for x in 8..=33 {
                self.town_tiles[y * TOWN_W + x] = 2;
            }
        }
        self.place_town_building(7, 21, 7, 5, 10, 25);
        // (3) Ferraria do Saibara: bx=28, by=4, w=7, h=5, door at (31, 8)
        self.place_town_building(28, 4, 7, 5, 31, 8);
        // (4) Pousada & Taverna do Doug: bx=27, by=21, w=8, h=5, door at (30, 25)
        self.place_town_building(27, 21, 8, 5, 30, 25);

        // Town Streetlamps
        for (lx, ly) in [(15, 13), (15, 19), (33, 13), (33, 19), (12, 9), (33, 9), (12, 26), (33, 26), (43, 15)] {
            self.town_tiles[ly * TOWN_W + lx] = 14;
        }

        // Decorative trees in Town corners
        for (tx, ty) in [(4, 5), (4, 10), (19, 5), (24, 5), (4, 24), (19, 24), (44, 8), (44, 23)] {
            self.town_tiles[ty * TOWN_W + tx] = 15;
        }

        // Shaded seating and little planted corners around the plaza and river.
        for (x, y, tile) in [
            (5, 12, 15), (6, 20, 15), (14, 11, 15), (14, 22, 15),
            (35, 11, 15), (36, 21, 15), (43, 19, 15), (45, 27, 15),
            (13, 18, 27), (35, 19, 27), (36, 25, 27),
            (13, 13, 19), (34, 12, 19), (35, 23, 19), (42, 12, 19),
            (5, 18, 19), (15, 28, 19),
        ] {
            let idx = y * TOWN_W + x;
            if self.town_tiles[idx] == 0 { self.town_tiles[idx] = tile; }
        }
        for (x, y) in [(21, 14), (28, 14), (21, 19), (28, 19)] {
            self.town_tiles[y * TOWN_W + x] = 29; // Rose Square stone inlays
        }
        for (x, y) in [(19, 13), (30, 13), (19, 20), (30, 20)] {
            self.town_tiles[y * TOWN_W + x] = 30; // Raised plaza planters
        }
        // Cobblestones continue past the bridge to the mountain trail.
        for y in 14..=17 {
            for x in 43..TOWN_W {
                self.town_tiles[y * TOWN_W + x] = 2;
            }
        }
        self.town_tiles[13 * TOWN_W + 44] = 53; // Trail sign

        // 3. Mountain trail: a separate outdoor map ending in a rocky cave.
        self.mountain_tiles.fill(0);
        for x in 0..MOUNTAIN_W {
            self.mountain_tiles[x] = 15;
            self.mountain_tiles[(MOUNTAIN_H - 1) * MOUNTAIN_W + x] = 15;
        }
        for y in 0..MOUNTAIN_H {
            if !(14..=17).contains(&y) { self.mountain_tiles[y * MOUNTAIN_W] = 15; }
            self.mountain_tiles[y * MOUNTAIN_W + MOUNTAIN_W - 1] = 52;
        }
        for x in 0..=11 {
            for y in 14..=16 { self.mountain_tiles[y * MOUNTAIN_W + x] = 1; }
        }
        for x in 10..=21 {
            for y in 12..=15 { self.mountain_tiles[y * MOUNTAIN_W + x] = 1; }
        }
        for x in 20..=27 {
            for y in 11..=13 { self.mountain_tiles[y * MOUNTAIN_W + x] = 1; }
        }
        for y in 6..=20 {
            for x in 27..MOUNTAIN_W { self.mountain_tiles[y * MOUNTAIN_W + x] = 52; }
        }
        for y in 8..=14 {
            for x in 25..=26 {
                if self.mountain_tiles[y * MOUNTAIN_W + x] == 0 {
                    self.mountain_tiles[y * MOUNTAIN_W + x] = 52;
                }
            }
        }
        for y in 11..=13 { self.mountain_tiles[y * MOUNTAIN_W + 27] = 1; }
        for y in 12..=13 {
            for x in 28..=29 { self.mountain_tiles[y * MOUNTAIN_W + x] = 40; }
        }
        self.mountain_tiles[13 * MOUNTAIN_W + 22] = 53;
        // Mountain pines, flower patches, boulders and a spring frame the path.
        for (x, y) in [(3, 5), (6, 7), (9, 5), (14, 6), (18, 8), (22, 5),
            (4, 19), (8, 21), (13, 20), (18, 22), (22, 18), (24, 21)] {
            self.mountain_tiles[y * MOUNTAIN_W + x] = 15;
        }
        for y in 18..=21 {
            for x in 2..=5 { self.mountain_tiles[y * MOUNTAIN_W + x] = 3; }
        }
        for (x, y, tile) in [(5, 12, 9), (7, 11, 9), (15, 17, 9), (20, 17, 9),
            (11, 8, 19), (17, 19, 19), (23, 9, 19), (12, 18, 28), (21, 8, 28)] {
            self.mountain_tiles[y * MOUNTAIN_W + x] = tile;
        }

        // 3. Build all 7 Interiors (16 x 12)
        for m in 0..7 {
            let tiles = &mut self.indoor_tiles[m];
            tiles.fill(if m >= 5 { 17 } else { 5 }); // Straw floor for Barn & Coop, wood planks for houses/shops
            for x in 0..INDOOR_W {
                tiles[x] = 6;
                tiles[INDOOR_W + x] = 6;
                tiles[(INDOOR_H - 1) * INDOOR_W + x] = 6;
            }
            for y in 0..INDOOR_H {
                tiles[y * INDOOR_W] = 6;
                tiles[y * INDOOR_W + (INDOOR_W - 1)] = 6;
            }
            // Exit door mats at (7, 10) and (8, 10) & open threshold at row 11
            tiles[10 * INDOOR_W + 7] = 7;
            tiles[10 * INDOOR_W + 8] = 7;
            tiles[11 * INDOOR_W + 7] = 7;
            tiles[11 * INDOOR_W + 8] = 7;

            if m == 0 {
                // Farmhouse: Bed at (2, 3) & (2, 4)
                tiles[3 * INDOOR_W + 2] = 13;
                tiles[4 * INDOOR_W + 2] = 13;
                tiles[4 * INDOOR_W + 12] = 54; // Fogão da cozinha
                tiles[4 * INDOOR_W + 13] = 54;
                tiles[2 * INDOOR_W + 13] = 9; // Potted plant
            } else if m <= 4 {
                // Shop Counter across x in 4..=11, y = 4
                for x in 4..=11 {
                    tiles[4 * INDOOR_W + x] = 8;
                }
                tiles[2 * INDOOR_W + 2] = 9;
                tiles[2 * INDOOR_W + 13] = 9;
            } else if m == 5 {
                // Celeiro (Barn): Long feed troughs along north wall!
                for x in 3..=12 {
                    tiles[2 * INDOOR_W + x] = 12;
                }
            } else {
                // Galinheiro (Coop): Nesting boxes on left + feed troughs on right!
                for x in 3..=7 {
                    tiles[2 * INDOOR_W + x] = 18;
                }
                for x in 9..=12 {
                    tiles[2 * INDOOR_W + x] = 12;
                }
            }

            let furnishings: &[(usize, usize, u8)] = match m {
                0 => &[(10, 4, 23), (12, 2, 24), (13, 7, 25), (4, 7, 22)],
                1 => &[(2, 5, 24), (13, 5, 24), (3, 8, 22), (12, 8, 20)],
                2 => &[(2, 5, 21), (13, 5, 20), (3, 8, 22), (12, 8, 21)],
                3 => &[(2, 5, 20), (13, 5, 22), (3, 8, 22), (12, 8, 20)],
                4 => &[(3, 6, 23), (12, 6, 23), (3, 8, 20), (12, 8, 20)],
                5 => &[(2, 5, 21), (13, 5, 21), (3, 8, 21), (12, 8, 20)],
                _ => &[(2, 5, 21), (13, 5, 21), (3, 8, 20), (12, 8, 22)],
            };
            for &(x, y, tile) in furnishings {
                tiles[y * INDOOR_W + x] = tile;
            }
            // Woven rugs leave the central route from the door walkable.
            if m <= 4 {
                for y in 6..=7 {
                    for x in 6..=9 {
                        tiles[y * INDOOR_W + x] = 26;
                    }
                }
            }
        }
    }

    fn place_town_building(&mut self, bx: usize, by: usize, bw: usize, bh: usize, dx: usize, dy: usize) {
        for y in by..(by + bh) {
            for x in bx..(bx + bw) {
                self.town_tiles[y * TOWN_W + x] = 6;
            }
        }
        self.town_tiles[dy * TOWN_W + dx] = 7;
    }

    fn setup_starter_state(&mut self) {
        // Starter 5 Core Tools + 2 Animal Tools + Fishing Rod in Hotbar!
        self.inv[0] = InvSlot { item: ITEM_HOE, count: 1 };
        self.inv[1] = InvSlot { item: ITEM_WATERING_CAN, count: 1 };
        self.inv[2] = InvSlot { item: ITEM_AXE, count: 1 };
        self.inv[3] = InvSlot { item: ITEM_PICKAXE, count: 1 };
        self.inv[4] = InvSlot { item: ITEM_SCYTHE, count: 1 };
        self.inv[5] = InvSlot { item: ITEM_MILKER, count: 1 };
        self.inv[6] = InvSlot { item: ITEM_SHEARS, count: 1 };
        self.inv[7] = InvSlot { item: ITEM_FISHING_ROD, count: 1 };
        // Starter Seeds so the player can plant immediately!
        self.inv[8] = InvSlot { item: ITEM_SEED_BASE + CropKind::Turnip as u16, count: 8 };
        self.inv[9] = InvSlot { item: ITEM_SEED_BASE + CropKind::Strawberry as u16, count: 4 };
        self.inv[10] = InvSlot { item: ITEM_SEED_BASE + CropKind::Potato as u16, count: 4 };
        self.inv[11] = InvSlot { item: ITEM_FODDER, count: 10 };

        // Starter Cow, Chicken, and Sheep in the Pasture!
        self.animals.push(Animal {
            kind: AnimalKind::Cow,
            name: "Mimosa",
            map: MapId::Farm,
            x: 30.5 * 16.0,
            y: 9.0 * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 0,
            move_timer: 2.0,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: true,
            wool_days: 0,
            affection: 140,
            emote_timer: 0.0,
            emote_kind: 0,
        });
        self.animals.push(Animal {
            kind: AnimalKind::Chicken,
            name: "Cocó",
            map: MapId::Farm,
            x: 34.5 * 16.0,
            y: 10.0 * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 3,
            move_timer: 1.4,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: false,
            wool_days: 0,
            affection: 140,
            emote_timer: 0.0,
            emote_kind: 0,
        });
        // Put a fresh Egg in the pasture next to Cocó AND one inside the Galinheiro nest!
        self.farm_plots[10 * FARM_W + 35].obstacle = 7;
        self.coop_eggs[3 * INDOOR_W + 4] = 1;

        self.animals.push(Animal {
            kind: AnimalKind::Sheep,
            name: "Nuvem",
            map: MapId::Farm,
            x: 37.0 * 16.0,
            y: 9.5 * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 2,
            move_timer: 2.5,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: true,
            wool_days: 0,
            affection: 140,
            emote_timer: 0.0,
            emote_kind: 0,
        });
    }

    fn init_critters(&mut self) {
        let colors = [0xFFFF75A0, 0xFFFFD447, 0xFF70C8FF, 0xFFC58CFF];
        for i in 0..self.critters.len() {
            let on_town = i >= 7;
            let kind = if i % 3 == 2 { 1 } else { 0 }; // 0=butterfly, 1=sparrow
            let rx = if on_town {
                (14 + (i * 5) % 24) as f32 * 16.0
            } else {
                (6 + (i * 5) % 30) as f32 * 16.0
            };
            let ry = if on_town {
                (11 + (i * 3) % 14) as f32 * 16.0
            } else {
                (8 + (i * 4) % 18) as f32 * 16.0
            };
            self.critters[i] = Critter {
                kind,
                map: if on_town { MapId::Town } else { MapId::Farm },
                x: rx,
                y: ry,
                z: if kind == 0 { 6.0 } else { 0.0 },
                vx: 8.0,
                vy: 0.0,
                phase: (i as f32) * 1.7,
                color: colors[i % colors.len()],
                scared: false,
            };
        }
    }

    pub fn add_item(&mut self, item: u16, mut count: u16) -> bool {
        if item == ITEM_NONE || count == 0 {
            return true;
        }
        // Stack with existing
        if !item_is_tool(item) {
            for s in self.inv.iter_mut() {
                if s.item == item {
                    s.count = s.count.saturating_add(count);
                    return true;
                }
            }
        }
        // Empty slot
        for s in self.inv.iter_mut() {
            if s.item == ITEM_NONE {
                s.item = item;
                s.count = count;
                count = 0;
                break;
            }
        }
        count == 0
    }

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
            return 15;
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
                1 => matches!(nt, 1 | 2 | 7),
                2 => matches!(nt, 1 | 2 | 5 | 7 | 16),
                3 => matches!(nt, 3 | 5),
                4 => matches!(nt, 4 | 6),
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
        if matches!(t, 3 | 4 | 6 | 8 | 10 | 11 | 12 | 13 | 14 | 15 | 16 | 18 | 19..=25 | 27 | 28 | 30..=33 | 35 | 37..=39 | 42..=46 | 49 | 52 | 53 | 54) {
            return true;
        }
        if map == MapId::Farm {
            let obs = self.farm_plots[(ty as usize) * FARM_W + (tx as usize)].obstacle;
            if matches!(obs, 2 | 3 | 4) {
                return true; // Rocks & branches block walking until cleared!
            }
        }
        false
    }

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

    fn npc_town_route(id: usize) -> &'static [(f32, f32)] {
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
                self.fishing.mode = 0;
                self.advance_day(true);
                return;
            }

            if self.fishing.mode > 0 {
                self.walk_anim = 0.0;
                self.tick_fishing(dt);
                // Allow WASD to cancel waiting_bite (mode 1) if player walks away
                if self.fishing.mode == 1 && self.input_mask != 0 {
                    self.fishing.mode = 0;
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

    fn animal_radius(kind: AnimalKind) -> f32 {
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
    fn tick_animal(&mut self, i: usize, dt: f32, bump: Option<(Blocker, f32, f32)>) {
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

    /// One villager for one tick on their town route. Villagers step aside when bumped, and
    /// never stop (to wait at a waypoint or greet the player) inside a keep-clear zone.
    fn tick_villager(&mut self, i: usize, dt: f32, bump: Option<(Blocker, f32, f32)>) {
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

    fn animal_body(kind: AnimalKind) -> (f32, f32) {
        if kind == AnimalKind::Chicken { (6.0, 6.0) } else { (9.0, 8.0) }
    }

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
    fn actor_can_move(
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

    fn try_move_player(&mut self, dx: f32, dy: f32) {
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
    fn pick_sidestep(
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

    fn check_warps(&mut self) {
        let tx = (self.px as i32) >> 4;
        let ty = (self.py as i32) >> 4;

        match self.map {
            MapId::Farm => {
                if tx >= (FARM_W as i32 - 1) && (14..=17).contains(&ty) {
                    self.map = MapId::Town;
                    self.px = 1.6 * 16.0;
                    self.py = 15.8 * 16.0;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Vila Mineral • Lojas, Praça da Rosa e Romances!");
                    return;
                }
                if tx == 8 && ty == 6 {
                    self.map = MapId::Farmhouse;
                    self.px = 8.0 * 16.0;
                    self.py = 9.2 * 16.0;
                    self.pdir = 1;
                    self.push_sfx(SFX_DOOR);
                } else if tx == 30 && ty == 5 {
                    self.map = MapId::Barn;
                    self.px = 8.0 * 16.0;
                    self.py = 9.2 * 16.0;
                    self.pdir = 1;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Celeiro • Vacas & Ovelhas");
                } else if tx == 36 && ty == 5 {
                    self.map = MapId::Coop;
                    self.px = 8.0 * 16.0;
                    self.py = 9.2 * 16.0;
                    self.pdir = 1;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Galinheiro • Galinhas & Ninhos de Ovos");
                }
            }
            MapId::Town => {
                if tx >= TOWN_W as i32 - 1 && (14..=17).contains(&ty) {
                    self.map = MapId::Mountain;
                    self.px = 1.6 * 16.0;
                    self.py = 15.5 * 16.0;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Trilha da Montanha · siga o caminho até a caverna!");
                    return;
                }
                if tx <= 0 && (14..=17).contains(&ty) {
                    self.map = MapId::Farm;
                    self.px = (FARM_W as f32 - 2.0) * 16.0;
                    self.py = 15.8 * 16.0;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Fazenda Vale Verde");
                    return;
                }
                if self.get_tile(MapId::Town, tx, ty) == 7 {
                    let dest = if tx == 10 && ty == 8 {
                        Some(MapId::GeneralStore)
                    } else if tx == 10 && ty == 25 {
                        Some(MapId::RanchShop)
                    } else if tx == 31 && ty == 8 {
                        Some(MapId::Blacksmith)
                    } else if tx == 30 && ty == 25 {
                        Some(MapId::Tavern)
                    } else {
                        None
                    };
                    if let Some(d) = dest {
                        self.map = d;
                        self.px = 8.0 * 16.0;
                        self.py = 9.2 * 16.0;
                        self.pdir = 1;
                        self.push_sfx(SFX_DOOR);
                        self.show_toast(d.name());
                    }
                }
            }
            MapId::Mountain => {
                if (28..=29).contains(&tx) && (12..=13).contains(&ty) {
                    self.enter_mine_floor(1);
                    return;
                }
                if tx <= 0 && (14..=17).contains(&ty) {
                    self.map = MapId::Town;
                    self.px = (TOWN_W as f32 - 2.0) * 16.0;
                    self.py = 15.5 * 16.0;
                    self.pdir = 2;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("De volta à Vila Mineral");
                }
            }
            MapId::Mine => {
                match self.get_tile(MapId::Mine, tx, ty) {
                    47 => self.leave_mine(),
                    48 if self.mine_floor < MINE_FLOORS => self.enter_mine_floor(self.mine_floor + 1),
                    _ => {}
                }
            }
            indoor => {
                if ty >= 10 && (7..=8).contains(&tx) {
                    let (out_map, ox, oy) = match indoor {
                        MapId::Farmhouse => (MapId::Farm, 8.5, 7.5),
                        MapId::Barn => (MapId::Farm, 30.5, 6.6),
                        MapId::Coop => (MapId::Farm, 36.5, 6.6),
                        MapId::GeneralStore => (MapId::Town, 10.5, 9.6),
                        MapId::RanchShop => (MapId::Town, 10.5, 26.6),
                        MapId::Blacksmith => (MapId::Town, 31.5, 9.6),
                        _ => (MapId::Town, 30.5, 26.6),
                    };
                    self.map = out_map;
                    self.px = ox * 16.0;
                    self.py = oy * 16.0;
                    self.pdir = 0;
                    self.push_sfx(SFX_DOOR);
                }
            }
        }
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

    fn update_context_hint(&mut self) {
        self.context_hint.clear();
        let (fx, fy) = self.front_tile();
        if self.map == MapId::Mine {
            let tile = self.get_tile(self.map, fx, fy);
            self.context_hint = match tile {
                43..=46 => "[Picareta + Espaço / Clique] Quebrar rocha".into(),
                49 => "[E / Clique] Abrir baú de marco".into(),
                50 => format!("Escada selada · {}/{} rochas", self.mine_broken, self.mine_stairs_needed()),
                51 => "[E / Clique] Coletar Cogumelo Luminoso".into(),
                47 => "Elevador de saída · caminhe sobre ele".into(),
                48 => "Escada revelada · caminhe sobre ela".into(),
                _ => format!("Mina {} / {} · {}", self.mine_floor, MINE_FLOORS, crate::mine::mine_biome(self.mine_floor)),
            };
            return;
        }
        if self.map == MapId::Mountain && self.get_tile(self.map, fx, fy) == 40 {
            self.context_hint.push_str("Entrada da Mina · caminhe pela abertura da caverna");
            return;
        }
        if self.map == MapId::Farmhouse && self.get_tile(self.map, fx, fy) == 54 {
            self.context_hint.push_str("[E / Clique] Cozinhar no fogão · [C] livro de receitas");
            return;
        }
        // Check nearby NPC
        if let Some(nid) = self.find_nearby_npc(28.0) {
            let name = NPCS[nid].name;
            let held = self.inv[self.selected_slot].item;
            if NPCS[nid].vendor_kind > 0 {
                self.context_hint.push_str(&format!("[E / Clique] Abrir Loja de {}", name));
            } else if held != ITEM_NONE && !item_is_tool(held) {
                self.context_hint.push_str(&format!(
                    "[E] Conversar • [Espaço/Clique] Entregar {} para {}",
                    item_name(held),
                    name
                ));
            } else {
                self.context_hint.push_str(&format!("[E / Clique] Conversar com {}", name));
            }
            return;
        }

        // Check nearby Animal (in Pasture, Barn, or Coop!)
        if let Some(aidx) = self.find_nearby_animal(24.0) {
            let a = &self.animals[aidx];
            let held = self.inv[self.selected_slot].item;
            if a.kind == AnimalKind::Cow && held == ITEM_MILKER && a.product_ready {
                self.context_hint.push_str(&format!("[Espaço / Clique] Ordenhar {}", a.name));
            } else if a.kind == AnimalKind::Sheep && held == ITEM_SHEARS && a.wool_days == 0 {
                self.context_hint.push_str(&format!("[Espaço / Clique] Tosquiar {}", a.name));
            } else {
                self.context_hint.push_str(&format!("[E / Clique] Fazer carinho em {} ({})", a.name, a.kind.name()));
            }
            return;
        }

        let (ftx, fty) = self.front_tile();
        let t = self.get_tile(self.map, ftx, fty);
        let held = self.inv[self.selected_slot].item;
        if self.fishing.mode == 1 {
            self.context_hint.push_str("🎣 Aguarde o sinal '!' dourado aparecer na boia...");
            return;
        } else if self.fishing.mode == 2 {
            self.context_hint.push_str("⚡ [Espaço / Clique] FISGOU!! Puxe agora!!");
            return;
        } else if held == ITEM_FISHING_ROD && self.find_cast_water_tile(-1, -1).is_some() {
            self.context_hint.push_str("🎣 [Espaço / Clique na Água] Arremessar Vara de Pesca!");
            return;
        }
        match t {
            54 => self.context_hint.push_str("[E / Clique] Cozinhar no fogão"),
            8 => self.context_hint.push_str("[E / Clique] Atender no Balcão da Loja"),
            10 => self.context_hint.push_str("[Espaço / E] Vender item selecionado na Caixa de Envio"),
            11 | 3 | 16 => self.context_hint.push_str("[Espaço] Recarregar Regador na Água"),
            12 => self.context_hint.push_str(&format!("[Espaço / E] Cocho de Ração ({} porções)", self.trough_feed)),
            13 => self.context_hint.push_str("[E / Clique] Dormir na Cama (Avançar para o próximo dia)"),
            _ => {
                if self.map == MapId::Coop && ftx >= 0 && fty >= 0 && (ftx as usize) < INDOOR_W && (fty as usize) < INDOOR_H {
                    if self.coop_eggs[(fty as usize) * INDOOR_W + (ftx as usize)] > 0 {
                        self.context_hint.push_str("[E / Clique] Coletar Ovo do Ninho!");
                    }
                } else if self.map == MapId::Farm && ftx >= 0 && fty >= 0 && (ftx as usize) < FARM_W && (fty as usize) < FARM_H {
                    let plot = &self.farm_plots[(fty as usize) * FARM_W + (ftx as usize)];
                    if plot.harvest_ready {
                        if let Some(ck) = CropKind::from_u8(plot.crop) {
                            self.context_hint.push_str(&format!("[E / Clique] Colher {} maduro!", ck.def().name));
                        }
                    } else if plot.obstacle == 7 {
                        self.context_hint.push_str("[E / Clique] Coletar Ovo Fresco!");
                    } else if plot.obstacle == 5 {
                        self.context_hint.push_str("[E / Clique] Colher Flor Silvestre!");
                    }
                }
            }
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

    // Interact key ('E' or right-click): Talk, Open Shop Counter, Sleep, Harvest, Collect Egg/Flower, Pet Animal!
    pub fn interact(&mut self) {
        let (ftx, fty) = self.front_tile();
        let t = self.get_tile(self.map, ftx, fty);
        if self.map == MapId::Mine {
            if self.mine_interact_tile(ftx, fty) { return; }
            if self.inv[self.selected_slot].item == ITEM_PICKAXE {
                self.mine_hit(ftx, fty);
            }
            return;
        }
        if self.map == MapId::Farmhouse && t == 54 {
            self.kitchen_open = true;
            self.push_sfx(SFX_DOOR);
            return;
        }

        // Shop counter inside any shop!
        if t == 8 {
            self.active_shop = match self.map {
                MapId::GeneralStore => 1,
                MapId::RanchShop => 2,
                MapId::Blacksmith => 3,
                MapId::Tavern => 4,
                _ => 0,
            };
            if self.active_shop != 0 {
                self.push_sfx(SFX_DOOR);
                return;
            }
        }

        // Bed -> Sleep!
        if t == 13 {
            self.advance_day(false);
            return;
        }

        // Nearby NPC -> Talk or open shop!
        if let Some(nid) = self.find_nearby_npc(30.0) {
            if NPCS[nid].vendor_kind > 0 {
                self.active_shop = NPCS[nid].vendor_kind;
                self.push_sfx(SFX_DOOR);
            } else {
                self.talk_to_npc(nid);
            }
            return;
        }

        // Shipping bin
        if t == 10 {
            self.ship_selected_item();
            return;
        }

        // Feed trough
        if t == 12 {
            self.fill_trough();
            return;
        }

        // Pet nearby animal!
        if let Some(aidx) = self.find_nearby_animal(26.0) {
            self.pet_animal(aidx);
            return;
        }

        // Check player's own tile or front tile for ripe crop / egg / wildflower
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        if self.try_harvest_or_pickup(ftx, fty) || self.try_harvest_or_pickup(ptx, pty) {
            return;
        }
    }

    // Action / Use Held Item ('Space' or left-click on tile)
    pub fn use_active_item(&mut self, target_tx: i32, target_ty: i32) {
        // If already fishing, handle bite hook / cancel!
        if self.fishing.mode > 0 {
            if self.fishing.mode == 1 {
                self.fishing.mode = 0;
                self.push_sfx(SFX_ERROR);
                self.show_toast("Puxou cedo demais! Espere o '!' aparecer sobre a boia.");
            } else if self.fishing.mode == 2 {
                self.start_fishing_minigame();
            }
            return;
        }

        // Face towards target
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        let (tx, ty) = if target_tx >= 0 && target_ty >= 0 && (target_tx - ptx).abs() <= 4 && (target_ty - pty).abs() <= 4 {
            if (target_tx - ptx).abs() > (target_ty - pty).abs() {
                self.pdir = if target_tx > ptx { 3 } else { 2 };
            } else if target_ty != pty {
                self.pdir = if target_ty > pty { 0 } else { 1 };
            }
            (target_tx, target_ty)
        } else {
            self.front_tile()
        };

        let held = self.inv[self.selected_slot].item;

        if held == ITEM_FISHING_ROD {
            self.try_cast_fishing_rod(target_tx, target_ty);
            return;
        }

        // Restrict regular farm tools/seeds to 2-tile reach
        let (tx, ty) = if (tx - ptx).abs() <= 2 && (ty - pty).abs() <= 2 {
            (tx, ty)
        } else {
            self.front_tile()
        };

        if self.map == MapId::Mine {
            if held == ITEM_PICKAXE {
                self.mine_hit(tx, ty);
                return;
            }
            if self.mine_interact_tile(tx, ty) { return; }
            if item_edible_energy(held) == 0 {
                self.show_toast("Use a Picareta para minerar. Cogumelos dão energia!");
                return;
            }
        }

        // First: if clicking ripe crop / egg / flower with non-destructive hand/seed, harvest it!
        if !matches!(held, ITEM_PICKAXE | ITEM_AXE) && self.try_harvest_or_pickup(tx, ty) {
            return;
        }

        // Check tile interactions (Shipping Bin, Bed, Shop Counter, Trough)
        let tile = self.get_tile(self.map, tx, ty);
        if matches!(held, ITEM_SCARECROW | ITEM_SPRINKLER | ITEM_SPRINKLER_PLUS) {
            self.place_structure(tx, ty);
            return;
        }
        if (ITEM_STONE_PATH..=ITEM_LAMP).contains(&held) {
            self.place_decoration(tx, ty);
            return;
        }
        if tile == 54 && self.map == MapId::Farmhouse {
            self.kitchen_open = true;
            self.push_sfx(SFX_DOOR);
            return;
        }
        if tile == 8 {
            self.interact();
            return;
        }
        if tile == 13 {
            self.advance_day(false);
            return;
        }
        if tile == 10 && held != ITEM_NONE && !item_is_tool(held) {
            self.ship_selected_item();
            return;
        }
        if tile == 12 {
            self.fill_trough();
            return;
        }

        // Check gifting to nearby NPC when holding non-tool item!
        if held != ITEM_NONE && !item_is_tool(held) {
            if let Some(nid) = self.find_nearby_npc(28.0) {
                if NPCS[nid].romanceable {
                    self.gift_to_npc(nid, self.selected_slot);
                    return;
                }
            }
        }

        // Check animal care tools (Milker, Shears, Fodder, or Petting!)
        if let Some(aidx) = self.find_nearby_animal(26.0) {
            if self.care_for_animal(aidx) {
                return;
            }
            if held == ITEM_NONE {
                self.pet_animal(aidx);
                return;
            }
        }

        // Check eating edible food if holding food!
        let restore = item_edible_energy(held);
        let (food_buff_kind, food_buff_minutes) = food_buff(held);
        if restore > 0 && (self.energy < self.max_energy || food_buff_kind != BUFF_NONE) && item_is_seed(held).is_none() {
            // Only eat if not clicking shipping bin or NPC
            if tile != 10 {
                self.energy = (self.energy + restore).min(self.max_energy);
                if food_buff_kind != BUFF_NONE {
                    self.buff_kind = food_buff_kind;
                    self.buff_minutes = food_buff_minutes + if self.has_node(7) { 60.0 } else { 0.0 };
                }
                self.consume_slot(self.selected_slot, 1);
                self.push_sfx(SFX_EAT);
                self.spawn_particles(self.px, self.py - 10.0, 8, hex(0x7CE868), 4);
                self.show_toast(&format!("Delícia! +{} Energia{}", restore,
                    if food_buff_kind != BUFF_NONE { " e bônus temporário!" } else { " recuperada!" }));
                return;
            }
        }

        // Planting Seeds on Farm!
        if let Some(crop_kind) = item_is_seed(held) {
            if self.map == MapId::Farm && tx >= 0 && ty >= 0 && (tx as usize) < FARM_W && (ty as usize) < FARM_H {
                let idx = (ty as usize) * FARM_W + (tx as usize);
                let plot = &mut self.farm_plots[idx];
                if plot.tilled && !plot.has_crop && plot.obstacle == 0 {
                    plot.has_crop = true;
                    plot.crop = crop_kind as u8;
                    plot.days_grown = 0;
                    plot.harvest_ready = false;
                    self.consume_slot(self.selected_slot, 1);
                    self.push_sfx(SFX_PLANT);
                    self.spawn_particles((tx * 16 + 8) as f32, (ty * 16 + 8) as f32, 6, hex(0x8CE063), 0);
                    return;
                } else if !plot.tilled {
                    self.show_toast("Are a terra com a Enxada (1) antes de plantar!");
                    self.push_sfx(SFX_ERROR);
                    return;
                }
            }
        }

        // Using one of the 5 Core Farm Tools!
        if (ITEM_HOE..=ITEM_SCYTHE).contains(&held) {
            //Refill watering can at any water tile or well without spending energy!
            if held == ITEM_WATERING_CAN && matches!(tile, 3 | 11 | 16) {
                self.water_charges = self.max_water;
                self.swing_timer = 0.32;
                self.push_sfx(SFX_WATER);
                self.spawn_particles((tx * 16 + 8) as f32, (ty * 16 + 8) as f32, 10, hex(0x66CCFF), 2);
                self.show_toast("Regador totalmente recarregado! 💧");
                return;
            }

            let cost = if self.buff_active(BUFF_VIGOR) || held == ITEM_SCYTHE { 1 } else { 2 };
            if self.energy < cost {
                self.show_toast("Sem energia! Coma algo na Pousada ou durma na Cama!");
                self.push_sfx(SFX_ERROR);
                return;
            }

            let tier = self.tool_levels[(held - 1) as usize];
            self.swing_timer = 0.32;

            // Upgraded Hoe & Watering Can affect wider multi-tile areas!
            let tiles_to_affect = self.compute_tool_area(tx, ty, held, tier);
            let mut worked_any = false;
            for (atx, aty) in tiles_to_affect {
                if self.apply_tool_on_tile(held, tier, atx, aty) {
                    worked_any = true;
                }
            }
            if worked_any {
                self.energy = (self.energy - cost).max(0);
            }
        }
    }

    pub fn find_cast_water_tile(&self, target_tx: i32, target_ty: i32) -> Option<(i32, i32, u8)> {
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        if target_tx >= 0 && target_ty >= 0 && (target_tx - ptx).abs() <= 4 && (target_ty - pty).abs() <= 4 {
            let t = self.get_tile(self.map, target_tx, target_ty);
            if matches!(t, 3 | 16) {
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
            if matches!(t, 3 | 16) {
                return Some((wx, wy, t));
            }
        }
        None
    }

    fn try_cast_fishing_rod(&mut self, target_tx: i32, target_ty: i32) {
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
            } else if wtile == 16 {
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
                mode: 1,
                bobber_x: bx,
                bobber_y: by,
                timer: 1.1 + ((self.rand_u32() % 14) as f32) * 0.1,
                fish_idx,
                bar_pos: 0.12,
                bar_vel: 0.0,
                bar_size: if self.has_node(4) { 0.39 } else { 0.30 }
                    + if self.buff_active(BUFF_FISHING) { 0.10 } else { 0.0 },
                fish_pos: 0.22,
                fish_vel: 0.0,
                fish_target: 0.55,
                fish_ai_timer: 0.6,
                progress: 0.36,
                has_treasure: (self.rand_u32() % 100) < if self.has_node(5) { 60 } else { 35 },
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
        self.fishing.mode = 3;
        self.fishing.progress = 0.36;
        self.fishing.bar_pos = 0.12;
        self.fishing.bar_vel = 0.0;
        self.fishing.fish_pos = 0.24;
        self.push_sfx(SFX_HARVEST);
    }

    fn tick_fishing(&mut self, dt: f32) {
        match self.fishing.mode {
            1 => {
                // Waiting for bite
                self.fishing.timer -= dt;
                if self.fishing.timer <= 0.0 {
                    self.fishing.mode = 2;
                    self.fishing.timer = 1.65; // Generous 1.65s reaction window!
                    self.push_sfx(SFX_HEART);
                    let bx = self.fishing.bobber_x;
                    let by = self.fishing.bobber_y;
                    self.spawn_particles(bx, by, 10, hex(0xFFE03B), 4);
                }
            }
            2 => {
                // Bite alert ("!") flashing!
                self.fishing.timer -= dt;
                if self.fishing.timer <= 0.0 {
                    self.fishing.mode = 0;
                    self.push_sfx(SFX_ERROR);
                    self.show_toast("💨 O peixe beliscou a isca e fugiu! Seja rápido no '!'");
                }
            }
            3 => {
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
                    self.fishing.mode = 0;
                    self.fish_caught[fidx] = self.fish_caught[fidx].saturating_add(1);
                    self.add_item(item_id, 1);
                    let bonus_fish = self.has_node(6) && self.rand_u32() % 100 < 20 && self.add_item(item_id, 1);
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
                    self.gain_skill_xp(1, xp);
                    self.push_sfx(SFX_UPGRADE);
                    self.spawn_particles(bx, by, 14, hex(0xFFE059), 4);
                    self.spawn_particles(self.px, self.py - 12.0, 10, hex(0x7CE8FF), 4);
                } else if self.fishing.progress <= 0.0 {
                    self.fishing.mode = 0;
                    self.push_sfx(SFX_ERROR);
                    self.show_toast("💨 O peixe escapou! Segure Espaço ou Clique para controlar a barra verde.");
                }
            }
            _ => {}
        }
    }

    fn compute_tool_area(&self, tx: i32, ty: i32, item: u16, tier: u8) -> Vec<(i32, i32)> {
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

    fn apply_tool_on_tile(&mut self, item: u16, _tier: u8, tx: i32, ty: i32) -> bool {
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
                if tile == 0 && !((26..=40).contains(&tx) && (3..=13).contains(&ty)) {
                    let obs = self.farm_plots[idx].obstacle;
                    if obs == 0 && !self.farm_plots[idx].tilled {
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
                if self.farm_plots[idx].obstacle == 3 {
                    self.farm_plots[idx].obstacle = 0;
                    self.add_item(ITEM_WOOD, 2);
                    self.spawn_particles(wx, wy, 8, hex(0xB57845), 0);
                    return true;
                } else if self.farm_plots[idx].obstacle == 1 {
                    self.farm_plots[idx].obstacle = 0;
                    self.spawn_particles(wx, wy, 5, hex(0x59B548), 0);
                    return true;
                }
                false
            }
            ITEM_PICKAXE => {
                self.push_sfx(SFX_PICK);
                if self.retrieve_structure(tx, ty) { return true; }
                let obs = self.farm_plots[idx].obstacle;
                if obs == 2 {
                    self.farm_plots[idx].obstacle = 0;
                    self.add_item(ITEM_STONE, 2);
                    self.spawn_particles(wx, wy, 8, hex(0x9BA4B5), 0);
                    return true;
                } else if obs == 4 {
                    self.farm_plots[idx].obstacle = 0;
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
                if obs == 6 {
                    self.farm_plots[idx].obstacle = 0;
                    self.add_item(ITEM_FODDER, 2);
                    self.spawn_particles(wx, wy, 7, hex(0x8BE05C), 0);
                    return true;
                } else if obs == 1 {
                    self.farm_plots[idx].obstacle = 0;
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

    fn try_harvest_or_pickup(&mut self, tx: i32, ty: i32) -> bool {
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

        if self.farm_plots[idx].obstacle == 7 {
            self.farm_plots[idx].obstacle = 0;
            self.add_item(ITEM_EGG, 1);
            self.push_sfx(SFX_HARVEST);
            self.spawn_particles(wx, wy, 7, hex(0xFFF3B0), 4);
            self.show_toast("Ovo Fresco coletado! 🥚");
            return true;
        }
        if self.farm_plots[idx].obstacle == 5 {
            self.farm_plots[idx].obstacle = 0;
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
                    + self.has_node(2) as u16 + self.scarecrow_near(tx, ty) as u16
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
                self.gain_skill_xp(0, xp);
                return true;
            }
        }
        false
    }

    pub fn consume_slot(&mut self, slot: usize, qty: u16) -> bool {
        if slot >= INV_SIZE || self.inv[slot].item == ITEM_NONE || self.inv[slot].count < qty {
            return false;
        }
        self.inv[slot].count -= qty;
        if self.inv[slot].count == 0 {
            self.inv[slot].item = ITEM_NONE;
        }
        true
    }

    fn ship_selected_item(&mut self) {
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

    fn fill_trough(&mut self) {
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

    fn pet_animal(&mut self, idx: usize) {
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
            if self.farm_tiles[idx] == 0 && !self.farm_plots[idx].tilled && self.farm_plots[idx].obstacle == 0 {
                self.farm_plots[idx].obstacle = if (self.rand_u32() & 1) == 0 { 6 } else { 5 };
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
            if self.fishing.mode > 0 {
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
                if self.get_tile(map, tx, ty) == 15 {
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
                        if self.get_tile(map, tx, ty) == 14 {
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
