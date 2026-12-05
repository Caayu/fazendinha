use crate::npcs::*;
use crate::cooking::*;
use crate::mine::{MINE_FLOORS, MINE_H, MINE_W};
use crate::progression::{PlacedDecoration, PlacedStructure, SKILL_COUNT};
use crate::render::*;
use crate::types::*;

mod actions;
mod calendar;
mod farming;
mod fishing;
mod livestock;
mod maps;
mod movement;
mod terrain;
mod tick;
mod villagers;
mod warps;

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
mod traffic_tests;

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
}
