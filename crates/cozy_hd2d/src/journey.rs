//! `--journey <dir>`: a scripted end-to-end run of the real executable through its real input.
//!
//! It plays a complete session on a throw-away save folder (`<dir>/saves`, never the player's
//! real saves). Buttons are pressed by **tapping them**: a touch is injected into Bevy's input
//! messages at the button's on-screen centre, so the tap goes through Bevy UI focus,
//! [`crate::ui::ui_pointer_system`], the action queue and the simulation exactly like a click.
//! World tools are used by tapping the tile, animal or villager on screen (camera projection →
//! `update_hover` → `gameplay_input` → `Game::click_world`). Long lists are scrolled by dragging
//! a finger over them (touch down, moves, lift). Walking, `E`, `Esc`, `Space`
//! (reeling a fish) and the farm name are injected key presses. Nothing moves the real mouse
//! pointer and nothing writes gameplay state: the only shortcut is one teleport inside the town
//! (already crossed on foot earlier), listed in the report like the other test set-ups (a
//! reopened save folder, an old `.faz` file dropped into `importar/`).
//!
//! Walking follows a breadth-first path over the core's own collision (`Game::is_solid`) and
//! steers with W/A/S/D like a player, so doors, edges and the cave are entered on foot. When a
//! villager or animal is in the way it re-plans around them, and steps back when a villager
//! politely stops in the only passage. Animals and villagers are approached on foot too.
//! Results go to `<dir>/journey.json`, screenshots to `<dir>/shots/`. Each step is PASS, FAIL
//! (a defect of its own) or CASCADE (it failed after a step it builds on failed: see [`NEEDS`]),
//! so one root cause is never counted as many. Nothing is retried silently: every second
//! attempt (a re-planned walk, a new cast after a fish got away) is written in the step's
//! detail and counted in `retries`. The step also records what the environment did to the
//! window while it ran (`env`: frames without a size, focus lost, real mouse events), which
//! tells a broken game apart from a minimised window or a hand on the mouse.

use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
};

use bevy::{
    input::{
        keyboard::{Key, KeyboardInput, NativeKeyCode},
        mouse::MouseButtonInput,
        touch::{TouchInput, TouchPhase},
        ButtonState,
    },
    platform::time::Instant,
    prelude::*,
    ui::{CalculatedClip, ComputedNode, ScrollPosition, UiGlobalTransform},
    window::{CursorMoved, PrimaryWindow, WindowFocused},
};
use fazendinha_wasm::{
    npcs::NPC_ANN,
    types::{
        AnimalKind, FishingMode, MapId, Season, FISH_COUNT, ITEM_EGG, ITEM_FISHING_ROD, ITEM_FISH_BASE, ITEM_FODDER, ITEM_HOE, ITEM_MILK, ITEM_MILKER, ITEM_OMELET, ITEM_PICKAXE, ITEM_SEED_BASE,
        ITEM_SHEARS, ITEM_STONE_PATH, ITEM_WATERING_CAN, ITEM_WOOL,
    },
    world::{Game, FARM_W, INDOOR_W, TOWN_W},
};

use crate::{
    actors::{AnimalSprite, MainCamera},
    coords::sim_to_world,
    persistence::SaveStore,
    scene::{ActiveScene, SceneKey},
    sim::{Hover, Panel, Screen, SimResource, UiState},
    ui::{
        screens::{MenuPage, MenuState},
        Action, UiButton, UiScroll,
    },
};

#[derive(Clone, Debug)]
enum Tap {
    Button(Action),
    Tile(i32, i32),
    /// A point on the ground in simulation pixels (animals, villagers).
    Sim(f32, f32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Walk {
    Walking,
    Arrived,
    NoPath,
    Stuck,
}

#[derive(Default)]
pub struct Memory {
    profile_id: String,
    tile: Option<(i32, i32)>,
    energy: i32,
    gold: u32,
    count: u32,
    day: u32,
    broken: u8,
    animals: usize,
    attempts: u32,
    variant: u16,
    weathers: Vec<String>,
    imported_id: String,
    stage: u8,
    stage_t: f32,
    last_pos: (f32, f32),
    still_for: f32,
    notes: Vec<String>,
    path: Vec<(i32, i32)>,
    path_i: usize,
    path_map: Option<MapId>,
    /// Keys to hold: movement bits as `Game::input_mask`, 16 = Space.
    want_mask: u8,
    tap: Option<Tap>,
    keys: Vec<(KeyCode, Key, Option<&'static str>)>,
    /// Reticle tile when the last world tap landed.
    reticle_at_tap: Option<(i32, i32)>,
    /// Ground point (sim pixels) the game read under the pointer when the last tap landed,
    /// and the window-space point the finger was put on.
    cursor_at_tap: Option<(f32, f32)>,
    finger_at: Option<Vec2>,
    tap_error: Option<String>,
    /// A finger drag to make: down on a button, slide by this many logical pixels, lift.
    drag: Option<(Action, Vec2)>,
    /// True from the finger coming down until it lifts.
    dragging: bool,
    /// A button the current step is after (e.g. one that a drag should bring into view).
    target: Option<Action>,
    scroll_start: f32,
    resize: Option<Vec2>,
    /// Map the current step started on: a walk “to X” that began in X proves nothing.
    from: Option<MapId>,
    /// Times the current walk was re-planned around villagers or animals in the way.
    replans: u32,
    /// Seconds the way has been blocked by someone (waiting for them to walk on).
    blocked_for: f32,
    /// `approach`: next to the target, stepping towards it until close enough.
    pushing: bool,
    /// `approach`: times it bumped into the target (or a fence) and walked up to it again.
    approach_retries: u32,
    /// Second attempts the step made for any reason (each one is also written in `notes`).
    retries: u32,
}

/// What the journey can see of the running app besides the simulation.
#[derive(Default)]
struct View {
    /// Visible animal sprites: (animal index, world position).
    animal_sprites: Vec<(usize, Vec3)>,
    ui_scale: f32,
    scene_key: Option<SceneKey>,
    window: Vec2,
    /// The visible scrollable column: (scroll offset, largest offset), in UI pixels.
    scroll: Option<(f32, f32)>,
    /// Enabled buttons on screen that their panel clips away (scrolled out of view).
    clipped: Vec<Action>,
}

pub struct Ctx<'a> {
    sim: &'a mut SimResource,
    ui: &'a mut UiState,
    menu: &'a mut MenuState,
    store: &'a mut SaveStore,
    mem: &'a mut Memory,
    view: &'a View,
    dir: &'a PathBuf,
    dt: f32,
    t: f32,
}

type Outcome = Option<Result<String, String>>;
type Enter = Box<dyn Fn(&mut Ctx) + Send + Sync>;
type Poll = Box<dyn Fn(&mut Ctx) -> Outcome + Send + Sync>;

struct JStep {
    name: String,
    enter: Enter,
    poll: Poll,
    timeout: f32,
}

fn step(name: &str, timeout: f32, enter: impl Fn(&mut Ctx) + Send + Sync + 'static, poll: impl Fn(&mut Ctx) -> Outcome + Send + Sync + 'static) -> JStep {
    JStep { name: name.to_string(), enter: Box::new(enter), poll: Box::new(poll), timeout }
}

#[derive(Resource)]
pub struct Journey {
    pub dir: Option<PathBuf>,
    steps: Vec<JStep>,
    index: usize,
    started: Option<Instant>,
    entered: bool,
    mem: Memory,
    results: Vec<StepResult>,
    exit_at: Option<Instant>,
    /// Window size asked for on the command line (physical pixels) and the size it had when
    /// the first step started (a smaller screen or a DPI clamp changes every layout).
    requested: (u32, u32),
    window_at_start: Option<(u32, u32)>,
    /// What happened to the window while the current step ran.
    env: EnvLog,
    /// The window lost focus and has not got it back: keys held then must be pressed again.
    focus_gone: bool,
    held_mask: u8,
    touch_down: bool,
    touch_id: u64,
    /// The drag in progress: where the finger came down, how far it goes, frames so far.
    drag: Option<(Vec2, Vec2, u32)>,
    /// Frames the pending button tap or drag has waited for its button to be on screen.
    tap_waits: u32,
}

/// Frames a tap waits for its button (a panel that just changed is rebuilt and its new buttons
/// are only laid out and visible on the next frame, as for a player's eye).
const TAP_WAIT_FRAMES: u32 = 30;

/// Frames a journey drag takes from touch-down to lift (about 0.1 s, like a quick flick).
const DRAG_FRAMES: u32 = 12;

impl Journey {
    pub fn new(dir: Option<PathBuf>, requested: (u32, u32)) -> Self {
        Self {
            dir,
            steps: steps(),
            index: 0,
            started: None,
            entered: false,
            mem: Memory::default(),
            results: Vec::new(),
            exit_at: None,
            requested,
            window_at_start: None,
            env: EnvLog::default(),
            focus_gone: false,
            held_mask: 0,
            touch_down: false,
            touch_id: 0,
            drag: None,
            tap_waits: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Status {
    Pass,
    /// Failed on its own: every step it builds on passed.
    Fail,
    /// Failed after a step it builds on failed; `caused_by` names the first failure in the chain.
    Cascade,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Status::Pass => "PASS",
            Status::Fail => "FAIL",
            Status::Cascade => "CASCADE",
        }
    }
}

/// What the environment did to the window during one step.
#[derive(Clone, Copy, Default, Debug)]
struct EnvLog {
    /// Frames the window had no size (minimised, or mid-resize): nothing can be tapped then.
    unsized_frames: u32,
    /// Times the window lost focus (the OS releases every held key when that happens).
    focus_lost: u32,
    /// Real mouse events that reached the window (the journey never uses the mouse, and the
    /// window lets the pointer through while it runs, so any count here is a hand on the mouse).
    os_mouse_events: u32,
    /// The final screenshot was skipped because the window had no size.
    shot_skipped: bool,
}

struct StepResult {
    name: String,
    status: Status,
    caused_by: Option<String>,
    detail: String,
    seconds: f32,
    clock: String,
    retries: u32,
    env: EnvLog,
}

/// What each step builds on: the place it starts from and the items or unlocks it uses. A step
/// that fails after one of these failed is a CASCADE of that failure, not a defect of its own.
/// `journey_needs_name_real_earlier_steps` checks every name.
const NEEDS: &[(&str, &[&str])] = &[
    ("02_tap_start_game", &["01_title_screen"]),
    ("03_create_farm_typed_name", &["02_tap_start_game"]),
    ("04_hotbar_tap_does_not_reach_world", &["03_create_farm_typed_name"]),
    ("05_till_plant_water_by_tapping_tiles", &["03_create_farm_typed_name"]),
    ("06_walk_into_farmhouse", &["03_create_farm_typed_name"]),
    ("07_walk_out_of_farmhouse", &["06_walk_into_farmhouse"]),
    ("08_milk_cow_by_tapping_it", &["07_walk_out_of_farmhouse"]),
    ("09_shear_and_hand_feed_sheep", &["07_walk_out_of_farmhouse"]),
    ("10_collect_field_egg", &["07_walk_out_of_farmhouse"]),
    ("11_walk_into_barn", &["07_walk_out_of_farmhouse"]),
    ("12_fill_barn_trough_by_tapping", &["11_walk_into_barn"]),
    ("13_walk_out_of_barn", &["11_walk_into_barn"]),
    ("14_walk_into_coop", &["13_walk_out_of_barn"]),
    ("15_collect_nest_egg", &["14_walk_into_coop"]),
    ("16_walk_out_of_coop", &["14_walk_into_coop"]),
    ("17_fish_at_the_pond", &["16_walk_out_of_coop"]),
    ("18_atlas_blocks_world_then_sleep", &["03_create_farm_typed_name"]),
    ("19_morning_summary_and_autosave", &["18_atlas_blocks_world_then_sleep"]),
    ("20_walk_out_of_farmhouse_morning", &["19_morning_summary_and_autosave"]),
    ("21_walk_to_town", &["20_walk_out_of_farmhouse_morning"]),
    ("22_walk_into_general_store", &["21_walk_to_town"]),
    ("23_counter_E_and_buy_by_tapping", &["22_walk_into_general_store"]),
    ("23b_drag_shop_list_with_finger", &["23_counter_E_and_buy_by_tapping"]),
    ("24_close_shop_by_tapping", &["23_counter_E_and_buy_by_tapping"]),
    ("25_walk_out_of_general_store", &["22_walk_into_general_store"]),
    ("26_walk_into_ranch", &["25_walk_out_of_general_store"]),
    ("27_buy_chicken_at_ranch", &["26_walk_into_ranch"]),
    ("28_walk_out_of_ranch", &["26_walk_into_ranch"]),
    ("29_walk_into_blacksmith", &["28_walk_out_of_ranch"]),
    ("30_walk_out_of_blacksmith", &["29_walk_into_blacksmith"]),
    ("31_walk_into_tavern", &["30_walk_out_of_blacksmith"]),
    ("32_walk_out_of_tavern", &["31_walk_into_tavern"]),
    ("33_talk_to_ann_by_tapping_her", &["32_walk_out_of_tavern"]),
    ("34_walk_west_edge_back_to_farm", &["32_walk_out_of_tavern"]),
    ("35_new_chicken_is_drawn_on_the_farm", &["27_buy_chicken_at_ranch", "34_walk_west_edge_back_to_farm"]),
    ("36_walk_into_farmhouse_to_cook", &["34_walk_west_edge_back_to_farm"]),
    // The omelette takes two eggs (field and nest), the cow's milk and Ann's recipe.
    ("37_cook_and_eat_omelet", &["36_walk_into_farmhouse_to_cook", "08_milk_cow_by_tapping_it", "10_collect_field_egg", "15_collect_nest_egg", "33_talk_to_ann_by_tapping_her"]),
    ("38_buy_decoration_and_change_roof", &["03_create_farm_typed_name"]),
    ("39_walk_out_to_see_new_roof", &["36_walk_into_farmhouse_to_cook"]),
    ("40_roof_rebuilt_and_path_placed", &["38_buy_decoration_and_change_roof", "39_walk_out_to_see_new_roof"]),
    ("41_walk_to_town_again", &["39_walk_out_to_see_new_roof"]),
    ("42_town_east_edge_to_mountain", &["41_walk_to_town_again"]),
    ("43_walk_into_cave", &["42_town_east_edge_to_mountain"]),
    ("44_mine_rocks_until_mining_level_2", &["43_walk_into_cave"]),
    ("45_unlock_mining_skill_by_tapping", &["44_mine_rocks_until_mining_level_2"]),
    ("46_elevator_back_to_mountain", &["43_walk_into_cave"]),
    ("46b_walk_mountain_west_edge_to_town", &["46_elevator_back_to_mountain"]),
    ("47_sleep_through_spring_to_summer", &["03_create_farm_typed_name"]),
    ("48_walk_out_into_summer", &["47_sleep_through_spring_to_summer"]),
    ("49_summer_scene_is_built", &["47_sleep_through_spring_to_summer", "48_walk_out_into_summer"]),
    ("50_save_button", &["03_create_farm_typed_name"]),
    ("51_escape_pause_to_title", &["03_create_farm_typed_name"]),
    // Continuing checks the progress of the whole session: beds, the bought chicken, the path,
    // Ann's recipe and the mining skill.
    ("52_continue_from_disk", &["50_save_button", "51_escape_pause_to_title", "05_till_plant_water_by_tapping_tiles", "27_buy_chicken_at_ranch", "33_talk_to_ann_by_tapping_her", "40_roof_rebuilt_and_path_placed", "45_unlock_mining_skill_by_tapping"]),
    ("53_resize_window_and_keep_playing", &["52_continue_from_disk"]),
    ("54_import_old_2d_save_and_reform_house", &["52_continue_from_disk"]),
    ("55_delete_asks_and_cancel_keeps", &["54_import_old_2d_save_and_reform_house"]),
    ("56_delete_confirmed", &["55_delete_asks_and_cancel_keeps"]),
];

/// The first failed step behind `name`'s prerequisites, if any of them did not pass.
fn failed_prerequisite(results: &[StepResult], name: &str) -> Option<String> {
    let needs = NEEDS.iter().find(|(n, _)| *n == name).map(|(_, d)| *d).unwrap_or(&[]);
    needs.iter().find_map(|need| {
        results.iter().find(|r| r.name == *need).and_then(|r| match r.status {
            Status::Pass => None,
            Status::Fail => Some(r.name.clone()),
            Status::Cascade => r.caused_by.clone(),
        })
    })
}

fn ok(s: impl Into<String>) -> Outcome {
    Some(Ok(s.into()))
}

fn fail(s: impl Into<String>) -> Outcome {
    Some(Err(s.into()))
}

fn noop(_: &mut Ctx) {}

fn pos(g: &Game) -> String {
    format!("{} ({:.1}, {:.1})", g.map.name(), g.px / 16.0, g.py / 16.0)
}

/// In-game date and time, e.g. “Primavera 2, 14:35”.
fn clock(g: &Game) -> String {
    let m = g.minutes as u32;
    format!("{:?} {}, {:02}:{:02}", g.season, g.day, m / 60, m % 60)
}

fn tile_of(g: &Game) -> (i32, i32) {
    ((g.px as i32) >> 4, (g.py as i32) >> 4)
}

fn count(g: &Game, item: u16) -> u32 {
    g.inv.iter().filter(|s| s.item == item).map(|s| s.count as u32).sum()
}

fn fish_count(g: &Game) -> u32 {
    (0..FISH_COUNT).map(|i| count(g, ITEM_FISH_BASE + i as u16)).sum()
}

fn tilled_count(g: &Game) -> u32 {
    g.farm_plots.iter().filter(|p| p.tilled).count() as u32
}

/// W/A/S/D bits (`Game::input_mask`) that move the player towards a tile's centre.
fn steer(g: &Game, (tx, ty): (i32, i32)) -> u8 {
    let (dx, dy) = ((tx as f32 + 0.5) * 16.0 - g.px, (ty as f32 + 0.5) * 16.0 - g.py);
    if dx.abs() > 1.5 {
        if dx > 0.0 { 8 } else { 4 }
    } else if dy > 0.0 {
        2
    } else {
        1
    }
}

fn neighbours((x, y): (i32, i32)) -> [(i32, i32); 4] {
    [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
}

/// Tiles a villager's or animal's body covers right now (the core stops the player against
/// them), except the player's own tile.
fn blocked_by_actors(g: &Game) -> HashSet<(i32, i32)> {
    let me = tile_of(g);
    let mut out = HashSet::new();
    let mut add = |cx: f32, cy: f32| {
        for ty in ((cy - 12.0) as i32 >> 4)..=((cy + 12.0) as i32 >> 4) {
            for tx in ((cx - 14.0) as i32 >> 4)..=((cx + 14.0) as i32 >> 4) {
                if (tx, ty) != me {
                    out.insert((tx, ty));
                }
            }
        }
    };
    for n in g.npcs.iter().filter(|n| n.map == g.map) {
        add(n.x, n.y);
    }
    for a in g.animals.iter().filter(|a| a.map == g.map) {
        add(a.x + 8.0, a.y + 8.0);
    }
    out
}

/// Shortest walk over the core's collision from the player's tile to a tile matching `goal`,
/// avoiding the `avoid` tiles.
fn bfs(g: &Game, goal: &dyn Fn(&Game, i32, i32) -> bool, avoid: &HashSet<(i32, i32)>) -> Option<Vec<(i32, i32)>> {
    let (w, h) = g.map_dims(g.map);
    let (w, h) = (w as i32, h as i32);
    let start = tile_of(g);
    let inside = |(x, y): (i32, i32)| x >= 0 && y >= 0 && x < w && y < h;
    if !inside(start) {
        return None;
    }
    let idx = |(x, y): (i32, i32)| (y * w + x) as usize;
    let mut prev = vec![usize::MAX; (w * h) as usize];
    prev[idx(start)] = idx(start);
    let mut queue = VecDeque::from([start]);
    while let Some(at) = queue.pop_front() {
        if goal(g, at.0, at.1) {
            let mut path = vec![at];
            let mut i = idx(at);
            while i != idx(start) {
                i = prev[i];
                path.push(((i as i32) % w, (i as i32) / w));
            }
            path.reverse();
            return Some(path);
        }
        for n in neighbours(at) {
            if inside(n) && prev[idx(n)] == usize::MAX && !g.is_solid(g.map, n.0, n.1) && !avoid.contains(&n) {
                prev[idx(n)] = idx(at);
                queue.push_back(n);
            }
        }
    }
    None
}

impl Ctx<'_> {
    fn g(&self) -> &Game {
        &self.sim.game
    }

    fn tap(&mut self, action: Action) {
        self.mem.tap = Some(Tap::Button(action));
    }

    fn tap_tile(&mut self, t: (i32, i32)) {
        self.mem.tap = Some(Tap::Tile(t.0, t.1));
    }

    fn tap_sim(&mut self, x: f32, y: f32) {
        self.mem.tap = Some(Tap::Sim(x, y));
    }

    /// Puts a finger on a button and slides it by `by` (logical pixels) before lifting it.
    fn drag(&mut self, from: Action, by: Vec2) {
        self.mem.drag = Some((from, by));
        self.mem.dragging = true;
    }

    fn key(&mut self, code: KeyCode, key: Key) {
        self.mem.keys.push((code, key, None));
    }

    fn esc(&mut self) {
        self.key(KeyCode::Escape, Key::Escape);
    }

    fn type_text(&mut self, text: &'static str) {
        let mut start = 0;
        for (i, _) in text.char_indices().skip(1).chain(std::iter::once((text.len(), ' '))) {
            let ch = &text[start..i];
            self.mem.keys.push((KeyCode::Unidentified(NativeKeyCode::Unidentified), Key::Character(ch.into()), Some(ch)));
            start = i;
        }
    }

    /// Advances to the next stage after `wait` seconds in the current one.
    fn after(&mut self, stage: u8, wait: f32) -> bool {
        if self.mem.stage == stage && self.t - self.mem.stage_t >= wait {
            self.next_stage();
            true
        } else {
            false
        }
    }

    fn next_stage(&mut self) {
        self.mem.stage += 1;
        self.mem.stage_t = self.t;
    }

    fn in_stage(&self, stage: u8) -> bool {
        self.mem.stage == stage
    }

    fn stage_time(&self) -> f32 {
        self.t - self.mem.stage_t
    }

    /// Holds movement keys and reports whether the player has not moved for a while.
    fn hold(&mut self, mask: u8) -> bool {
        self.mem.want_mask = mask;
        let p = (self.g().px, self.g().py);
        if (p.0 - self.mem.last_pos.0).abs() + (p.1 - self.mem.last_pos.1).abs() < 0.01 {
            self.mem.still_for += self.dt;
        } else {
            self.mem.still_for = 0.0;
        }
        self.mem.last_pos = p;
        self.mem.still_for > 1.2
    }

    fn stop(&mut self) {
        self.mem.want_mask = 0;
        self.mem.path.clear();
    }

    /// Walks a breadth-first path to a tile matching `goal`, steering with W/A/S/D.
    fn go(&mut self, goal: &dyn Fn(&Game, i32, i32) -> bool) -> Walk {
        if self.mem.path.is_empty() || self.mem.path_map != Some(self.g().map) {
            // After bumping into someone, plan around the bodies in the way (as a player would).
            let avoid = if self.mem.replans > 0 { blocked_by_actors(self.g()) } else { HashSet::new() };
            match bfs(self.g(), goal, &avoid) {
                Some(p) => {
                    self.mem.path = p;
                    self.mem.path_i = 0;
                    self.mem.path_map = Some(self.g().map);
                    self.mem.still_for = 0.0;
                }
                None if self.mem.replans > 0 => {
                    // Someone stands in the only way through. Villagers stop and face the player
                    // while they are within 30 px, so step back out of their reach and give
                    // them time to walk on — as a player would.
                    self.mem.blocked_for += self.dt;
                    if self.mem.blocked_for > 20.0 {
                        return Walk::Stuck;
                    }
                    if self.mem.blocked_for < self.dt * 1.5 {
                        self.mem.notes.push(format!("esperou alguém sair do caminho em {}", pos(self.g())));
                    }
                    self.back_off();
                    return Walk::Walking;
                }
                None => {
                    self.mem.want_mask = 0;
                    return Walk::NoPath;
                }
            }
        }
        let (px, py) = (self.g().px, self.g().py);
        while let Some(&(tx, ty)) = self.mem.path.get(self.mem.path_i) {
            let (dx, dy) = ((tx as f32 + 0.5) * 16.0 - px, (ty as f32 + 0.5) * 16.0 - py);
            if dx.abs() <= 1.5 && dy.abs() <= 1.5 {
                self.mem.path_i += 1;
                continue;
            }
            let mask = steer(self.g(), (tx, ty));
            if !self.hold(mask) {
                return Walk::Walking;
            }
            if self.mem.replans >= 10 {
                return Walk::Stuck;
            }
            if self.mem.replans == 0 {
                self.mem.notes.push(format!("desviou de morador/animal no caminho em {}", pos(self.g())));
            }
            self.mem.replans += 1;
            self.mem.path.clear();
            self.mem.still_for = 0.0;
            self.mem.want_mask = 0;
            return Walk::Walking;
        }
        self.stop();
        Walk::Arrived
    }

    /// Moves away from villagers within 44 px (or waits once out of their reach).
    fn back_off(&mut self) {
        let g = self.g();
        let near: Vec<(f32, f32)> = g.npcs.iter().filter(|n| n.map == g.map).map(|n| (n.x, n.y)).filter(|&(x, y)| (x - g.px).hypot(y - g.py) < 44.0).collect();
        if near.is_empty() {
            self.mem.want_mask = 0;
            return;
        }
        let clear = move |_: &Game, tx: i32, ty: i32| near.iter().all(|&(x, y)| ((tx as f32 * 16.0 + 8.0) - x).hypot((ty as f32 * 16.0 + 8.0) - y) > 48.0);
        let away = bfs(g, &clear, &blocked_by_actors(g)).and_then(|p| p.get(1).copied());
        self.mem.want_mask = match away {
            Some(t) => steer(g, t),
            None => 0,
        };
    }

    /// Walks until the player stands within `within` pixels of a moving point (an animal's or
    /// villager's centre): first to a free tile near it, then straight at it until close enough
    /// or bumping into its body.
    fn approach(&mut self, target: (f32, f32), within: f32) -> Option<Result<(), String>> {
        let (x, y) = target;
        let (px, py) = (self.g().px, self.g().py);
        if (px - x).hypot(py - y) <= within {
            self.stop();
            self.mem.pushing = false;
            return Some(Ok(()));
        }
        if self.mem.pushing {
            let (dx, dy) = (x - px, y - py);
            let mask = if dx.abs() > dy.abs() {
                if dx > 0.0 { 8 } else { 4 }
            } else if dy > 0.0 {
                2
            } else {
                1
            };
            if self.hold(mask) {
                // Bumped into it (or a fence) without getting close enough: plan again.
                self.mem.pushing = false;
                self.mem.want_mask = 0;
                self.mem.attempts += 1;
                self.mem.approach_retries += 1;
                if self.mem.attempts > 8 {
                    return Some(Err(format!("não conseguiu chegar perto de ({:.1}, {:.1}) a partir de {}", x / 16.0, y / 16.0, pos(self.g()))));
                }
            }
            return None;
        }
        let goal = move |_: &Game, tx: i32, ty: i32| {
            let (cx, cy) = (tx as f32 * 16.0 + 8.0, ty as f32 * 16.0 + 8.0);
            (cx - x).hypot(cy - y) <= 36.0 && ((cx - x).abs() >= 14.0 || (cy - y).abs() >= 12.0)
        };
        match self.go(&goal) {
            Walk::Arrived => {
                self.mem.pushing = true;
                self.mem.still_for = 0.0;
                None
            }
            Walk::NoPath => {
                // Pressed against a fence or wall: wait for it to wander to a reachable spot.
                if self.mem.blocked_for == 0.0 {
                    self.mem.notes.push(format!("alvo fora de alcance a pé em ({:.1}, {:.1}): esperou ele se mover", x / 16.0, y / 16.0));
                }
                self.mem.blocked_for += self.dt;
                (self.mem.blocked_for > 15.0).then(|| Err(format!("sem caminho até ({:.1}, {:.1}) a partir de {}", x / 16.0, y / 16.0, pos(self.g()))))
            }
            Walk::Stuck => Some(Err(format!("travado indo até ({:.1}, {:.1}) em {}", x / 16.0, y / 16.0, pos(self.g())))),
            Walk::Walking => None,
        }
    }

    /// Selects `item` on the hotbar; if it sits in the bag, opens “Mochila”, taps the item and
    /// then hotbar cell `target` (the swap selects it) and closes the bag. Uses stages
    /// `base..=base + 3` and returns once the item is in hand and the bag is closed.
    fn bring_to_hotbar(&mut self, item: u16, target: usize, base: u8) -> Option<Result<(), String>> {
        if self.in_stage(base) {
            match self.slot_of(item) {
                None => return Some(Err(format!("item {item} não está na mochila"))),
                Some(s) if s < 10 => {
                    self.tap(Action::SelectSlot(s));
                    self.mem.stage = base + 3;
                    self.mem.stage_t = self.t;
                }
                Some(_) => {
                    self.tap(Action::TogglePanel(Panel::Bag));
                    self.next_stage();
                }
            }
            return None;
        }
        if self.after(base + 1, 0.7) {
            if self.ui.panel != Some(Panel::Bag) {
                return Some(Err("toque em “Mochila I” não abriu a mochila".into()));
            }
            let Some(s) = self.slot_of(item) else { return Some(Err(format!("item {item} sumiu"))) };
            self.tap(Action::InvCell(s));
            self.mem.notes.push(format!("mochila: tocou o item do espaço {} e o espaço {} da hotbar", s + 1, target + 1));
        }
        if self.after(base + 2, 0.5) {
            self.tap(Action::InvCell(target));
        }
        if self.in_stage(base + 3) && self.stage_time() > 0.5 {
            let g = self.g();
            if g.inv[g.selected_slot].item != item {
                return Some(Err(format!("item {item} não ficou na mão (espaço {} tem {})", g.selected_slot + 1, g.inv[g.selected_slot].item)));
            }
            if self.ui.panel.is_some() {
                self.tap(Action::CloseAll);
            }
            self.next_stage();
        }
        if self.in_stage(base + 4) {
            return (self.stage_time() > 0.5).then_some(Ok(()));
        }
        None
    }

    /// Walks to `goal`, then keeps walking `mask` (through a door or off a map edge) until the
    /// map changes to `to`.
    fn go_then(&mut self, goal: &dyn Fn(&Game, i32, i32) -> bool, mask: u8, to: MapId) -> Outcome {
        if self.g().map == to {
            self.stop();
            if self.mem.from == Some(to) {
                return fail(format!("o passo já começou em {} — nada foi atravessado", to.name()));
            }
            return ok(format!("chegou em {}", pos(self.g())));
        }
        if self.mem.stage == 0 {
            match self.go(goal) {
                Walk::Arrived => {
                    self.mem.still_for = 0.0;
                    self.next_stage();
                }
                Walk::NoPath => return fail(format!("sem caminho a partir de {}", pos(self.g()))),
                Walk::Stuck => return fail(format!("travado andando em {}", pos(self.g()))),
                Walk::Walking => {}
            }
            return None;
        }
        if self.hold(mask) {
            return fail(format!("travado em {} tentando seguir até {}", pos(self.g()), to.name()));
        }
        None
    }

    fn teleport(&mut self, tx: f32, ty: f32) {
        self.sim.game.px = tx * 16.0;
        self.sim.game.py = ty * 16.0;
        self.mem.notes.push(format!("teleporte para {}", pos(&self.sim.game)));
        self.mem.still_for = 0.0;
        self.mem.last_pos = (self.sim.game.px, self.sim.game.py);
        self.mem.path.clear();
    }

    fn slot_of(&self, item: u16) -> Option<usize> {
        self.g().inv.iter().position(|s| s.item == item && s.count > 0)
    }

    fn select(&mut self, item: u16) -> Result<(), String> {
        match self.slot_of(item) {
            Some(s) if s < 10 => {
                self.tap(Action::SelectSlot(s));
                Ok(())
            }
            Some(s) => Err(format!("item {item} está no espaço {} da mochila, fora da hotbar", s + 1)),
            None => Err(format!("item {item} não está na mochila")),
        }
    }

    fn reopened(&self) -> SaveStore {
        SaveStore::open(Some(self.dir.join("saves")))
    }
}

fn reset(c: &mut Ctx) {
    c.mem.still_for = 0.0;
    c.mem.last_pos = (c.g().px, c.g().py);
    c.stop();
}

fn plot(g: &Game, t: (i32, i32)) -> fazendinha_wasm::types::FarmPlot {
    g.farm_plots[t.1 as usize * FARM_W + t.0 as usize]
}

fn seeds(g: &Game) -> u32 {
    count(g, ITEM_SEED_BASE)
}

/// Entering an interior on foot: walk to the tile below its door, then press W.
fn walk_in(name: &str, door: (i32, i32), inside: MapId, timeout: f32) -> JStep {
    step(name, timeout, reset, move |c| {
        let out = c.go_then(&move |_, x, y| (x, y) == (door.0, door.1 + 1), 1, inside);
        match out {
            Some(Ok(_)) => ok(format!("Andou até a porta ({}, {}) e apertou W: entrou em {}", door.0, door.1, inside.name())),
            other => other,
        }
    })
}

/// Leaving an interior on foot: walk to the doormat row, then press S.
fn walk_out(name: &str, to: MapId, timeout: f32) -> JStep {
    step(name, timeout, reset, move |c| {
        let out = c.go_then(&|g, x, y| (7..=8).contains(&x) && y == 9 && !g.is_solid(g.map, x, y), 2, to);
        match out {
            Some(Ok(_)) => ok(format!("Saiu a pé pela porta para {}", pos(c.g()))),
            other => other,
        }
    })
}

/// Inside a shop: walk up to the counter, press E and expect shop `kind`.
fn open_counter(c: &mut Ctx, kind: u8) -> Option<Result<(), String>> {
    if c.in_stage(0) {
        if c.hold(1) || c.stage_time() > 4.0 {
            c.mem.want_mask = 0;
            c.next_stage();
        }
        return None;
    }
    if c.after(1, 0.3) {
        c.key(KeyCode::KeyE, Key::Character("e".into()));
    }
    if c.in_stage(2) && c.stage_time() > 0.6 {
        return Some(if c.g().active_shop == kind { Ok(()) } else { Err(format!("E no balcão não abriu a loja {kind} (aberta: {}) em {}", c.g().active_shop, pos(c.g()))) });
    }
    None
}

fn steps() -> Vec<JStep> {
    let mut s = vec![
        step("01_title_screen", 5.0, noop, |c| {
            if c.t < 1.5 {
                return None;
            }
            let empty = c.store.slots().iter().all(|s| s.is_none());
            if c.ui.screen == Screen::MainMenu && c.menu.page == MenuPage::Title && empty {
                ok("Título aberto (Game::new() por trás, nada carregado); pasta de saves vazia")
            } else {
                fail(format!("tela {:?}, página {:?}, slots vazios: {empty}", c.ui.screen, c.menu.page))
            }
        }),
        step("02_tap_start_game", 3.0, |c| c.tap(Action::OpenSlots { load: false }), |c| {
            (c.t > 0.8).then(|| if c.menu.page == MenuPage::Slots { Ok("Toque em “Iniciar jogo” abriu os 3 espaços".into()) } else { Err(format!("página {:?}", c.menu.page)) })
        }),
        step("03_create_farm_typed_name", 8.0, |c| c.tap(Action::NewInSlot(0)), |c| {
            if c.after(0, 0.6) {
                if c.menu.page != MenuPage::Create {
                    return fail("toque em “Criar fazenda aqui” não abriu a criação");
                }
                for _ in 0..30 {
                    c.key(KeyCode::Backspace, Key::Backspace);
                }
                c.type_text("Jornada HD2D");
            }
            if c.after(1, 0.8) {
                if c.menu.name_input != "Jornada HD2D" {
                    return fail(format!("nome digitado ficou “{}”", c.menu.name_input));
                }
                c.tap(Action::CreateFarm);
            }
            if c.after(2, 1.2) {
                let Some(p) = c.store.active().cloned() else { return fail("nenhum save ativo após criar") };
                c.mem.profile_id = p.id.clone();
                return match c.store.load(&p.id) {
                    Ok(Some(_)) if c.ui.screen == Screen::Playing && p.name == "Jornada HD2D" && p.slot == 0 => ok(format!("Nome digitado no teclado; “Criar e começar” criou “{}” no espaço 1 e gravou em disco", p.name)),
                    other => fail(format!("tela {:?}, save em disco: {:?}", c.ui.screen, other.map(|g| g.is_some()))),
                };
            }
            None
        }),
        step(
            "04_hotbar_tap_does_not_reach_world",
            3.0,
            |c| {
                let hoe = c.slot_of(ITEM_HOE).unwrap_or(0);
                c.mem.energy = c.g().energy;
                c.mem.count = tilled_count(c.g());
                c.sim.game.select_slot((hoe + 1) % 10);
                c.tap(Action::SelectSlot(hoe));
            },
            |c| {
                if c.t < 0.8 {
                    return None;
                }
                let g = c.g();
                let hoe = c.slot_of(ITEM_HOE).unwrap_or(0);
                if g.selected_slot == hoe && g.energy == c.mem.energy && tilled_count(g) == c.mem.count {
                    ok(format!("Toque no slot {} da hotbar selecionou a enxada sem usar a ferramenta no mundo (energia {}, canteiros {})", hoe + 1, g.energy, c.mem.count))
                } else {
                    fail(format!("slot {}, energia {} → {}, canteiros {} → {}", g.selected_slot, c.mem.energy, g.energy, c.mem.count, tilled_count(g)))
                }
            },
        ),
        step(
            "05_till_plant_water_by_tapping_tiles",
            8.0,
            |c| {
                let g = &c.sim.game;
                let (ptx, pty) = tile_of(g);
                let target = [(0, 1), (1, 1), (-1, 1), (1, 0), (-1, 0), (0, 2), (1, 2), (-1, 2)].into_iter().map(|(dx, dy)| (ptx + dx, pty + dy)).find(|&t| {
                    let p = plot(g, t);
                    g.get_tile(MapId::Farm, t.0, t.1) == 0 && p.obstacle == 0 && !p.tilled && g.click_target(t.0, t.1).is_some()
                });
                c.mem.tile = target;
                c.mem.energy = g.energy;
                if let Some(t) = target {
                    c.tap_tile(t);
                }
            },
            |c| {
                let Some(t) = c.mem.tile else { return fail(format!("nenhum tile livre ao alcance em {}", pos(c.g()))) };
                if c.after(0, 0.7) {
                    if !plot(c.g(), t).tilled {
                        return fail(format!("toque no tile {t:?} não arou (retícula {:?})", c.mem.reticle_at_tap));
                    }
                    let seed = c.slot_of(ITEM_SEED_BASE).unwrap_or(0);
                    c.tap(Action::SelectSlot(seed));
                }
                if c.after(1, 0.6) {
                    c.tap_tile(t);
                }
                if c.after(2, 0.7) {
                    let can = c.slot_of(ITEM_WATERING_CAN).unwrap_or(0);
                    c.tap(Action::SelectSlot(can));
                }
                if c.after(3, 0.6) {
                    c.tap_tile(t);
                }
                if c.after(4, 0.8) {
                    let p = plot(c.g(), t);
                    let reticle_ok = c.mem.reticle_at_tap == Some(t);
                    return if p.tilled && p.has_crop && p.watered && reticle_ok {
                        ok(format!("Tocando o tile {t:?} na tela: arado, semeado (nabo) e regado; a retícula estava no mesmo tile; energia {} → {}", c.mem.energy, c.g().energy))
                    } else {
                        fail(format!("tile {t:?}: arado {}, cultura {}, regado {}, retícula {:?} (dedo em {:?}, chão lido {:?})", p.tilled, p.has_crop, p.watered, c.mem.reticle_at_tap, c.mem.finger_at, c.mem.cursor_at_tap))
                    };
                }
                None
            },
        ),
        walk_in("06_walk_into_farmhouse", (8, 6), MapId::Farmhouse, 12.0),
        walk_out("07_walk_out_of_farmhouse", MapId::Farm, 10.0),
    ];

    // Animals: milk the cow, shear and hand-feed the sheep, by tapping them.
    s.push(step("08_milk_cow_by_tapping_it", 40.0, reset, |c| {
        let Some(cow) = c.g().animals.iter().position(|a| a.kind == AnimalKind::Cow && a.map == MapId::Farm) else { return fail("nenhuma vaca na fazenda") };
        let at = {
            let a = &c.g().animals[cow];
            (a.x + 8.0, a.y + 8.0)
        };
        if c.in_stage(0) {
            c.mem.count = count(c.g(), ITEM_MILK);
        }
        if c.mem.stage <= 4 {
            match c.bring_to_hotbar(ITEM_MILKER, 5, 0) {
                Some(Ok(())) => c.next_stage(),
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.in_stage(5) {
            match c.approach(at, 24.0) {
                Some(Ok(())) => {
                    c.tap_sim(at.0, at.1);
                    c.next_stage();
                }
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.after(6, 0.8) {
            let now = count(c.g(), ITEM_MILK);
            return if now == c.mem.count + 1 { ok(format!("Ordenhadeira na mão; andou até a vaca {} e a tocou na tela: leite {} → {now}", c.g().animals[cow].name, c.mem.count)) } else { fail(format!("leite {} → {now}", c.mem.count)) };
        }
        None
    }));
    s.push(step("09_shear_and_hand_feed_sheep", 40.0, reset, |c| {
        let Some(sheep) = c.g().animals.iter().position(|a| a.kind == AnimalKind::Sheep && a.map == MapId::Farm) else { return fail("nenhuma ovelha na fazenda") };
        let at = {
            let a = &c.g().animals[sheep];
            (a.x + 8.0, a.y + 8.0)
        };
        if c.in_stage(0) {
            c.mem.count = count(c.g(), ITEM_WOOL);
        }
        if c.mem.stage <= 4 {
            match c.bring_to_hotbar(ITEM_SHEARS, 6, 0) {
                Some(Ok(())) => c.next_stage(),
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.in_stage(5) || c.in_stage(12) {
            match c.approach(at, 24.0) {
                Some(Ok(())) => {
                    c.tap_sim(at.0, at.1);
                    c.next_stage();
                }
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.after(6, 0.8) {
            if count(c.g(), ITEM_WOOL) != c.mem.count + 1 {
                return fail(format!("lã {} → {}", c.mem.count, count(c.g(), ITEM_WOOL)));
            }
            c.mem.gold = c.mem.count;
            c.mem.count = count(c.g(), ITEM_FODDER);
            c.mem.energy = c.g().animals[sheep].affection as i32;
            return None;
        }
        if (7..=11).contains(&c.mem.stage) {
            // The fodder starts in the bag (slot 12): bring it to hotbar slot 10.
            match c.bring_to_hotbar(ITEM_FODDER, 9, 7) {
                Some(Ok(())) => c.next_stage(),
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.after(13, 0.8) {
            let (fodder, affection) = (count(c.g(), ITEM_FODDER), c.g().animals[sheep].affection as i32);
            return if fodder + 1 == c.mem.count && affection > c.mem.energy {
                ok(format!("Tesoura na mão: tocar a ovelha rendeu lã ({} → {}); feno levado da mochila à hotbar; tocar a ovelha a alimentou (feno {} → {fodder}, afeto {} → {affection})", c.mem.gold, c.mem.gold + 1, c.mem.count, c.mem.energy))
            } else {
                fail(format!("feno {} → {fodder}, afeto {} → {affection}", c.mem.count, c.mem.energy))
            };
        }
        None
    }));
    s.push(step("10_collect_field_egg", 12.0, reset, |c| {
        let egg = (35, 10);
        if c.in_stage(0) {
            if plot(c.g(), egg).obstacle != 7 {
                return fail("o ovo inicial do pasto não está em (35, 10)");
            }
            c.mem.count = count(c.g(), ITEM_EGG);
            if let Err(e) = c.select(ITEM_HOE) {
                return fail(e);
            }
            c.next_stage();
        }
        if c.in_stage(1) {
            match c.go(&move |g, x, y| neighbours(egg).contains(&(x, y)) && !g.is_solid(g.map, x, y)) {
                Walk::Arrived => c.next_stage(),
                Walk::NoPath | Walk::Stuck => return fail(format!("não chegou ao ovo a partir de {}", pos(c.g()))),
                Walk::Walking => {}
            }
        }
        if c.in_stage(2) {
            // A tap lands on an animal within 14 px before the tile: wait for it to walk off.
            let at = (egg.0 as f32 * 16.0 + 8.0, egg.1 as f32 * 16.0 + 8.0);
            let busy = c.g().animals.iter().any(|a| a.map == MapId::Farm && ((a.x + 8.0 - at.0).powi(2) + (a.y + 8.0 - at.1).powi(2)).sqrt() <= 18.0);
            if busy {
                if c.mem.notes.is_empty() {
                    c.mem.notes.push("esperou um animal sair de cima do ovo".into());
                }
                return None;
            }
            c.tap_tile(egg);
            c.next_stage();
        }
        if c.after(3, 0.7) {
            let now = count(c.g(), ITEM_EGG);
            return if now == c.mem.count + 1 && plot(c.g(), egg).obstacle == 0 { ok(format!("Andou até o ovo no pasto e o tocou: ovos {} → {now}", c.mem.count)) } else { fail(format!("ovos {} → {now}", c.mem.count)) };
        }
        None
    }));
    s.push(walk_in("11_walk_into_barn", (30, 5), MapId::Barn, 14.0));
    s.push(step("12_fill_barn_trough_by_tapping", 10.0, reset, |c| {
        if c.in_stage(0) {
            c.mem.count = count(c.g(), ITEM_FODDER);
            c.mem.energy = c.g().trough_feed as i32;
            c.next_stage();
        }
        if c.in_stage(1) {
            let trough = |g: &Game, x: i32, y: i32| neighbours((x, y)).iter().any(|&(nx, ny)| g.get_tile(g.map, nx, ny) == 12) && !g.is_solid(g.map, x, y);
            match c.go(&trough) {
                Walk::Arrived => {
                    let g = c.g();
                    let me = tile_of(g);
                    let Some(&t) = neighbours(me).iter().find(|&&(x, y)| g.get_tile(g.map, x, y) == 12) else { return fail("cocho sumiu") };
                    c.mem.tile = Some(t);
                    c.tap_tile(t);
                    c.next_stage();
                }
                Walk::NoPath | Walk::Stuck => return fail(format!("não chegou ao cocho a partir de {}", pos(c.g()))),
                Walk::Walking => {}
            }
        }
        if c.after(2, 0.7) {
            let (fodder, feed) = (count(c.g(), ITEM_FODDER), c.g().trough_feed as i32);
            return if fodder + 1 == c.mem.count && feed == c.mem.energy + 3 { ok(format!("Andou até o cocho {:?} e o tocou: ração {} → {feed}, feno {} → {fodder}", c.mem.tile.unwrap(), c.mem.energy, c.mem.count)) } else { fail(format!("ração {} → {feed}, feno {} → {fodder}", c.mem.energy, c.mem.count)) };
        }
        None
    }));
    s.push(walk_out("13_walk_out_of_barn", MapId::Farm, 10.0));
    s.push(walk_in("14_walk_into_coop", (36, 5), MapId::Coop, 12.0));
    s.push(step("15_collect_nest_egg", 10.0, reset, |c| {
        let nest = (4, 3);
        if c.in_stage(0) {
            if c.g().coop_eggs[3 * INDOOR_W + 4] == 0 {
                return fail("não há ovo no ninho (4, 3)");
            }
            c.mem.count = count(c.g(), ITEM_EGG);
            c.next_stage();
        }
        if c.in_stage(1) {
            match c.go(&move |g, x, y| (x - nest.0).abs() <= 1 && (y - nest.1).abs() <= 1 && (x, y) != nest && !g.is_solid(g.map, x, y)) {
                Walk::Arrived => {
                    c.tap_tile(nest);
                    c.next_stage();
                }
                Walk::NoPath | Walk::Stuck => return fail(format!("não chegou ao ninho a partir de {}", pos(c.g()))),
                Walk::Walking => {}
            }
        }
        if c.after(2, 0.7) {
            let now = count(c.g(), ITEM_EGG);
            return if now == c.mem.count + 1 { ok(format!("Andou até o ninho do galinheiro e o tocou: ovos {} → {now}", c.mem.count)) } else { fail(format!("ovos {} → {now}", c.mem.count)) };
        }
        None
    }));
    s.push(walk_out("16_walk_out_of_coop", MapId::Farm, 10.0));

    // Fishing: cast by tapping the water, hook on '!' by tapping, reel by holding Space.
    s.push(step("17_fish_at_the_pond", 80.0, reset, |c| {
        let water = |g: &Game, x: i32, y: i32| matches!(g.get_tile(g.map, x, y), 3 | 16);
        match c.mem.stage {
            0 => {
                c.mem.count = fish_count(c.g());
                let shore = move |g: &Game, x: i32, y: i32| !g.is_solid(g.map, x, y) && (-2..=2).any(|dy| (-2..=2).any(|dx| water(g, x + dx, y + dy)));
                match c.go(&shore) {
                    Walk::Arrived => {
                        if let Err(e) = c.select(ITEM_FISHING_ROD) {
                            return fail(e);
                        }
                        c.next_stage();
                    }
                    Walk::NoPath | Walk::Stuck => return fail(format!("não chegou à margem a partir de {}", pos(c.g()))),
                    Walk::Walking => {}
                }
            }
            1 if c.stage_time() > 0.6 => {
                // Cast at the nearest water tile.
                let g = c.g();
                let (px, py) = tile_of(g);
                let t = (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (px + dx, py + dy))).filter(|&(x, y)| water(g, x, y)).min_by_key(|&(x, y)| (x - px).abs() + (y - py).abs());
                let Some(t) = t else { return fail("sem água ao alcance") };
                c.mem.attempts += 1;
                c.mem.tile = Some(t);
                c.tap_tile(t);
                c.next_stage();
            }
            2 => {
                let mode = c.g().fishing.mode;
                if mode == FishingMode::BiteAlert {
                    // '!' on the bobber: tap the water again to hook it.
                    let t = c.mem.tile.unwrap();
                    c.tap_tile(t);
                    c.next_stage();
                } else if mode == FishingMode::Idle && c.stage_time() > 0.8 {
                    if c.mem.attempts >= 5 {
                        return fail("a boia não ficou na água em 5 arremessos");
                    }
                    c.mem.retries += 1;
                    c.mem.notes.push(format!("arremesso {}: sem fisgada (a linha saiu da água antes do '!')", c.mem.attempts));
                    c.mem.stage = 1;
                }
            }
            3 => {
                let f = c.g().fishing;
                match f.mode {
                    FishingMode::Reeling => {
                        // Watch the bar like a player and hold Space to lift it toward the fish.
                        let centre = f.bar_pos + f.bar_size * 0.5;
                        let lift = f.fish_pos - centre - f.bar_vel * 0.25 > 0.0;
                        c.mem.want_mask = if lift { 16 } else { 0 };
                    }
                    FishingMode::Idle if c.stage_time() > 0.3 => {
                        c.mem.want_mask = 0;
                        let now = fish_count(c.g());
                        if now > c.mem.count {
                            return ok(format!("Andou até a margem, tocou a água para arremessar, tocou de novo no '!' e segurou Espaço para recolher: peixes {} → {now} (arremesso {})", c.mem.count, c.mem.attempts));
                        }
                        if c.mem.attempts >= 5 {
                            return fail(format!("nenhum peixe em {} arremessos", c.mem.attempts));
                        }
                        c.mem.retries += 1;
                        c.mem.notes.push(format!("arremesso {}: o peixe escapou no minijogo", c.mem.attempts));
                        c.mem.stage = 1;
                        c.mem.stage_t = c.t;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        None
    }));

    s.push(step(
        "18_atlas_blocks_world_then_sleep",
        6.0,
        |c| {
            c.mem.day = c.g().day;
            c.tap(Action::TogglePanel(Panel::Atlas));
        },
        |c| {
            if c.after(0, 0.8) {
                if c.ui.panel != Some(Panel::Atlas) {
                    return fail("toque em “Mapa M” não abriu o atlas");
                }
                c.mem.energy = c.g().energy;
                c.mem.count = tilled_count(c.g());
                let (x, y) = tile_of(c.g());
                c.tap_tile((x, y + 1));
            }
            if c.after(1, 0.7) {
                if tilled_count(c.g()) != c.mem.count || c.g().energy != c.mem.energy {
                    return fail("toque no mundo atravessou o painel do atlas");
                }
                c.tap(Action::SleepNow);
            }
            if c.after(2, 1.5) {
                let g = c.g();
                return if g.day == c.mem.day + 1 && !g.morning_summary.is_empty() && g.map == MapId::Farmhouse {
                    ok(format!("Atlas bloqueou o toque no mundo; “Dormir agora” levou do dia {} ao {} e abriu o resumo da manhã", c.mem.day, g.day))
                } else {
                    fail(format!("dia {}, resumo vazio {}, mapa {}", g.day, g.morning_summary.is_empty(), g.map.name()))
                };
            }
            None
        },
    ));
    s.push(step("19_morning_summary_and_autosave", 4.0, |c| c.tap(Action::DismissMorning), |c| {
        if c.t < 1.0 {
            return None;
        }
        let on_disk = c.store.load(&c.mem.profile_id.clone()).ok().flatten().map(|g| g.day);
        if c.g().morning_summary.is_empty() && on_disk == Some(c.g().day) {
            ok(format!("Toque em “Levantar da cama” fechou o resumo; autosave da troca de dia gravou o dia {}", c.g().day))
        } else {
            fail(format!("resumo aberto {}, dia em disco {:?}", !c.g().morning_summary.is_empty(), on_disk))
        }
    }));
    s.push(walk_out("20_walk_out_of_farmhouse_morning", MapId::Farm, 10.0));
    s.push(step("21_walk_to_town", 30.0, reset, |c| {
        let out = c.go_then(&|_, x, y| x == FARM_W as i32 - 2 && y == 15, 8, MapId::Town);
        match out {
            Some(Ok(_)) => ok(format!("Atravessou a fazenda a pé até a borda leste: chegou à Vila em {}", pos(c.g()))),
            other => other,
        }
    }));
    s.push(walk_in("22_walk_into_general_store", (10, 8), MapId::GeneralStore, 14.0));
    s.push(step("23_counter_E_and_buy_by_tapping", 10.0, reset, |c| {
        if c.mem.stage < 3 {
            if let Some(r) = open_counter(c, 1) {
                if let Err(e) = r {
                    return fail(e);
                }
                let g = &c.sim.game;
                c.mem.gold = g.gold;
                c.mem.count = seeds(g);
                c.mem.last_pos = (g.px, g.py);
                c.tap(Action::BuyItem(ITEM_SEED_BASE, 1));
                c.mem.want_mask = 2; // walking must stay blocked while the shop is open
                c.next_stage();
            }
            return None;
        }
        if c.after(3, 1.2) {
            c.mem.want_mask = 0;
            let g = c.g();
            let now = seeds(g);
            let moved = (g.px - c.mem.last_pos.0).abs() + (g.py - c.mem.last_pos.1).abs() > 0.01;
            return if g.gold < c.mem.gold && now == c.mem.count + 1 && g.active_shop == 1 && !moved {
                ok(format!("E no balcão abriu a loja (que continua aberta); toque em “x1 (20g)” comprou: ouro {} → {}, sementes {} → {now}; S pressionado não moveu o jogador", c.mem.gold, g.gold, c.mem.count))
            } else {
                fail(format!("ouro {} → {}, sementes {} → {now}, loja {}, moveu {moved}", c.mem.gold, g.gold, c.mem.count, g.active_shop))
            };
        }
        None
    }));
    s.push(step("23b_drag_shop_list_with_finger", 14.0, noop, |c| {
        // The shop's list is taller than the window. A finger that comes down on “x1 (20g)” and
        // slides up scrolls the list (it does not buy); a tap then buys an item that was out of
        // view; sliding back down returns to the top, again without buying.
        let seed_x1 = Action::BuyItem(ITEM_SEED_BASE, 1);
        if c.in_stage(0) {
            let Some((y, max)) = c.view.scroll else { return fail("loja aberta sem coluna rolável na tela") };
            if max < 120.0 {
                return fail(format!("a lista da loja cabe na janela (rolagem máxima {max:.0}); nada para arrastar"));
            }
            let Some(target) = c.view.clipped.iter().find(|a| matches!(a, Action::BuyItem(_, 1))).cloned() else {
                return fail(format!("nenhum “x1” fora da área visível antes de arrastar ({} botões cortados)", c.view.clipped.len()));
            };
            c.mem.target = Some(target);
            c.mem.scroll_start = y;
            c.mem.gold = c.g().gold;
            c.mem.count = seeds(c.g());
            c.drag(seed_x1, Vec2::new(0.0, -340.0));
            c.next_stage();
            return None;
        }
        if c.in_stage(1) && !c.mem.dragging && c.stage_time() > 0.5 {
            let g = c.g();
            let y = c.view.scroll.map_or(0.0, |s| s.0);
            let target = c.mem.target.clone().unwrap();
            if g.gold != c.mem.gold || seeds(g) != c.mem.count || g.active_shop != 1 {
                return fail(format!("arrastar a partir de “x1 (20g)” comprou ou fechou: ouro {} → {}, sementes {} → {}, loja {}", c.mem.gold, g.gold, c.mem.count, seeds(g), g.active_shop));
            }
            if y < c.mem.scroll_start + 150.0 {
                return fail(format!("o dedo subiu 340 px e a lista rolou de {:.0} para {y:.0}", c.mem.scroll_start));
            }
            if c.view.clipped.contains(&target) {
                return fail(format!("depois de rolar até {y:.0}, {target:?} continua fora da área visível"));
            }
            let held = if let Action::BuyItem(item, _) = target { (item, count(g, item) as i32) } else { (0, 0) };
            let note = format!("lista rolada {:.0} → {y:.0} pelo dedo", c.mem.scroll_start);
            c.mem.notes.push(note);
            c.mem.scroll_start = y;
            (c.mem.variant, c.mem.energy) = held;
            c.tap(target);
            c.next_stage();
            return None;
        }
        if c.after(2, 0.8) {
            let g = c.g();
            let item = c.mem.variant;
            if count(g, item) as i32 != c.mem.energy + 1 || g.gold >= c.mem.gold {
                return fail(format!("toque em {:?} depois de rolar: item {item} {} → {}, ouro {} → {}", c.mem.target, c.mem.energy, count(g, item), c.mem.gold, g.gold));
            }
            let (gold, held) = (g.gold, count(g, item) as i32);
            c.mem.gold = gold;
            c.mem.energy = held;
            let target = c.mem.target.clone().unwrap();
            c.drag(target, Vec2::new(0.0, 900.0));
        }
        if c.in_stage(3) && !c.mem.dragging && c.stage_time() > 0.5 {
            let g = c.g();
            let y = c.view.scroll.map_or(-1.0, |s| s.0);
            let item = c.mem.variant;
            return if y.abs() < 0.5 && g.gold == c.mem.gold && count(g, item) as i32 == c.mem.energy {
                ok(format!(
                    "Dedo sobre “x1 (20g)” arrastado 340 px para cima: a lista rolou e nada foi comprado (ouro {} igual); toque em {:?}, antes fora da vista, comprou o item {item}; arrasto para baixo começando nesse botão voltou ao topo (rolagem {y:.0}) sem comprar",
                    g.gold, c.mem.target
                ))
            } else {
                fail(format!("arrasto para baixo: rolagem {y:.0} (esperado 0), ouro {} → {}, item {item} {} → {}", c.mem.gold, g.gold, c.mem.energy, count(g, item)))
            };
        }
        None
    }));
    s.push(step("24_close_shop_by_tapping", 3.0, |c| c.tap(Action::CloseAll), |c| {
        (c.t > 0.7).then(|| if c.g().active_shop == 0 { Ok("Toque em “Fechar (Esc)” fechou a loja".into()) } else { Err("loja não fechou".into()) })
    }));
    s.push(walk_out("25_walk_out_of_general_store", MapId::Town, 10.0));
    s.push(walk_in("26_walk_into_ranch", (10, 25), MapId::RanchShop, 20.0));
    s.push(step("27_buy_chicken_at_ranch", 10.0, reset, |c| {
        if c.mem.stage < 3 {
            if let Some(r) = open_counter(c, 2) {
                if let Err(e) = r {
                    return fail(e);
                }
                c.mem.gold = c.g().gold;
                c.mem.animals = c.g().animals.len();
                c.tap(Action::BuyAnimal(0));
                c.next_stage();
            }
            return None;
        }
        if c.after(3, 1.0) {
            let g = c.g();
            let new = g.animals.last().filter(|_| g.animals.len() == c.mem.animals + 1);
            return match new {
                Some(a) if a.kind == AnimalKind::Chicken && g.gold + 450 == c.mem.gold => {
                    let msg = format!("E no balcão do Rancho; toque em “Adotar Galinha (450g)”: {} foi para a fazenda; ouro {} → {}", a.name, c.mem.gold, g.gold);
                    c.tap(Action::CloseAll);
                    ok(msg)
                }
                _ => fail(format!("animais {} → {}, ouro {} → {}", c.mem.animals, g.animals.len(), c.mem.gold, g.gold)),
            };
        }
        None
    }));
    s.push(walk_out("28_walk_out_of_ranch", MapId::Town, 10.0));
    s.push(walk_in("29_walk_into_blacksmith", (31, 8), MapId::Blacksmith, 24.0));
    s.push(walk_out("30_walk_out_of_blacksmith", MapId::Town, 10.0));
    s.push(walk_in("31_walk_into_tavern", (30, 25), MapId::Tavern, 24.0));
    s.push(walk_out("32_walk_out_of_tavern", MapId::Town, 10.0));
    s.push(step("33_talk_to_ann_by_tapping_her", 45.0, reset, |c| {
        // Ann walks around the town by day and sits in the tavern in the evening or rain: find
        // her where she is, on foot.
        let (ann_map, ann_x, ann_y) = {
            let n = &c.g().npcs[NPC_ANN];
            (n.map, n.x, n.y)
        };
        match c.mem.stage {
            0 if ann_map == c.g().map => {
                c.mem.count = c.g().recipe_unlocks as u32;
                if let Err(e) = c.select(ITEM_HOE) {
                    return fail(e);
                }
                c.next_stage();
            }
            0 if ann_map == MapId::Tavern && c.g().map == MapId::Town => match c.go(&|_, x, y| (x, y) == (30, 26)) {
                Walk::Arrived => {
                    c.mem.variant = 1;
                    c.mem.stage = 10;
                    c.mem.still_for = 0.0;
                }
                Walk::NoPath => return fail(format!("sem caminho até a Taverna a partir de {}", pos(c.g()))),
                Walk::Stuck => return fail(format!("travado indo à Taverna em {}", pos(c.g()))),
                Walk::Walking => {}
            },
            0 => return fail(format!("Ann está em {} (jogador em {})", ann_map.name(), c.g().map.name())),
            10 => {
                if c.g().map == MapId::Tavern {
                    c.stop();
                    c.mem.notes.push(format!("às {} a Ann estava na Taverna: entrou a pé para falar com ela", clock(c.g())));
                    c.mem.stage = 0;
                } else if c.hold(1) {
                    return fail(format!("travado na porta da Taverna em {}", pos(c.g())));
                }
            }
            1 if c.stage_time() > 0.4 => match c.approach((ann_x, ann_y), 40.0) {
                Some(Ok(())) => {
                    c.tap_sim(ann_x, ann_y - 6.0);
                    c.next_stage();
                }
                Some(Err(e)) => return fail(e),
                None => {}
            },
            2 if c.stage_time() > 0.8 => {
                if c.g().active_dialogue_npc != NPC_ANN as i32 {
                    return fail(format!("toque na Ann não abriu o diálogo (diálogo {})", c.g().active_dialogue_npc));
                }
                c.esc();
                c.next_stage();
            }
            3 if c.stage_time() > 0.6 => {
                let learned = c.g().recipe_unlocks & 1 != 0 && c.mem.count & 1 == 0;
                if c.g().active_dialogue_npc >= 0 || !learned {
                    return fail(format!("diálogo {}, receitas {:b}", c.g().active_dialogue_npc, c.g().recipe_unlocks));
                }
                if c.mem.variant != 1 {
                    return ok("Tocar a Ann abriu o diálogo com retrato; ela ensinou a receita de Omelete; Esc fechou o diálogo");
                }
                c.next_stage();
            }
            4 => match c.go(&|g, x, y| (7..=8).contains(&x) && y == 9 && !g.is_solid(g.map, x, y)) {
                Walk::Arrived => {
                    c.next_stage();
                    c.mem.still_for = 0.0;
                }
                Walk::NoPath | Walk::Stuck => return fail(format!("não achou a saída da Taverna em {}", pos(c.g()))),
                Walk::Walking => {}
            },
            5 => {
                if c.g().map == MapId::Town {
                    c.stop();
                    return ok("Ann estava na Taverna; tocá-la abriu o diálogo com retrato; ela ensinou a receita de Omelete; Esc fechou o diálogo; saiu a pé de volta à Vila");
                }
                if c.hold(2) {
                    return fail(format!("travado na saída da Taverna em {}", pos(c.g())));
                }
            }
            _ => {}
        }
        None
    }));
    s.push(step("34_walk_west_edge_back_to_farm", 30.0, reset, |c| {
        let out = c.go_then(&|_, x, y| x == 1 && y == 15, 4, MapId::Farm);
        match out {
            Some(Ok(_)) => ok(format!("Borda oeste da Vila levou à Fazenda em {}", pos(c.g()))),
            other => other,
        }
    }));
    s.push(step("35_new_chicken_is_drawn_on_the_farm", 40.0, reset, |c| {
        // From 18:30 (or in rain) the animals shelter in the barn and coop: look for the new
        // chicken where the game put it, on foot.
        let newest = c.g().animals.len() - 1;
        let home = c.g().animals[newest].map;
        let drawn_here = |c: &Ctx| {
            let g = c.g();
            let here: Vec<usize> = g.animals.iter().enumerate().filter(|(_, a)| a.map == g.map).map(|(i, _)| i).collect();
            let drawn: Vec<usize> = c.view.animal_sprites.iter().map(|(i, _)| *i).collect();
            let near = c.view.animal_sprites.iter().find(|(i, _)| *i == newest).map(|(_, p)| {
                let a = &g.animals[newest];
                let want = sim_to_world(a.x + 8.0, a.y + 8.0);
                Vec2::new(p.x - want.x, p.z - want.z).length()
            });
            match near {
                Some(d) if here.iter().all(|i| drawn.contains(i)) && d < 1.0 => Ok(format!("{} animais em {}, todos com sprite visível; a galinha nova ({}) está desenhada a {d:.2} tile da posição da simulação", here.len(), g.map.name(), g.animals[newest].name)),
                _ => Err(format!("em {}: animais {here:?}, desenhados {drawn:?}, distância da nova {near:?}", g.map.name())),
            }
        };
        match c.mem.stage {
            0 if c.stage_time() > 1.0 => {
                if home == c.g().map {
                    return match drawn_here(c) {
                        Ok(m) => ok(m),
                        Err(e) => fail(e),
                    };
                }
                if home != MapId::Coop || c.g().map != MapId::Farm {
                    return fail(format!("galinha nova em {} (jogador em {})", home.name(), c.g().map.name()));
                }
                c.mem.notes.push(format!("às {} os animais já estavam abrigados: foi ao galinheiro", clock(c.g())));
                c.next_stage();
            }
            1 => match c.go(&|_, x, y| (x, y) == (36, 6)) {
                Walk::Arrived => {
                    c.next_stage();
                    c.mem.still_for = 0.0;
                }
                Walk::NoPath | Walk::Stuck => return fail(format!("não chegou à porta do galinheiro a partir de {}", pos(c.g()))),
                Walk::Walking => {}
            },
            2 => {
                if c.g().map == MapId::Coop {
                    c.stop();
                    c.next_stage();
                } else if c.hold(1) {
                    return fail(format!("travado na porta do galinheiro em {}", pos(c.g())));
                }
            }
            3 if c.stage_time() > 1.0 => {
                if let Err(e) = drawn_here(c) {
                    return fail(e);
                }
                c.mem.notes.push(drawn_here(c).unwrap_or_default());
                c.next_stage();
            }
            4 => match c.go(&|g, x, y| (7..=8).contains(&x) && y == 9 && !g.is_solid(g.map, x, y)) {
                Walk::Arrived => {
                    c.next_stage();
                    c.mem.still_for = 0.0;
                }
                Walk::NoPath | Walk::Stuck => return fail(format!("não achou a saída do galinheiro em {}", pos(c.g()))),
                Walk::Walking => {}
            },
            5 => {
                if c.g().map == MapId::Farm {
                    c.stop();
                    return ok("A galinha nova foi para o galinheiro com os outros animais à noite; entrou a pé e a viu desenhada na posição da simulação; saiu de volta à fazenda");
                }
                if c.hold(2) {
                    return fail(format!("travado na saída do galinheiro em {}", pos(c.g())));
                }
            }
            _ => {}
        }
        None
    }));
    s.push(walk_in("36_walk_into_farmhouse_to_cook", (8, 6), MapId::Farmhouse, 20.0));
    s.push(step("37_cook_and_eat_omelet", 14.0, |c| c.tap(Action::TogglePanel(Panel::Kitchen)), |c| {
        if c.after(0, 0.8) {
            if c.ui.panel != Some(Panel::Kitchen) && !c.g().kitchen_open {
                return fail("toque em “Cozinha C” não abriu a cozinha");
            }
            c.mem.count = count(c.g(), ITEM_OMELET);
            c.tap(Action::Cook(0));
        }
        if c.after(1, 0.8) {
            if count(c.g(), ITEM_OMELET) != c.mem.count + 1 {
                return fail(format!("omelete {} → {} (ovos {}, leite {})", c.mem.count, count(c.g(), ITEM_OMELET), count(c.g(), ITEM_EGG), count(c.g(), ITEM_MILK)));
            }
            c.tap(Action::CloseAll);
        }
        if c.after(2, 0.6) && (c.ui.panel.is_some() || c.g().kitchen_open) {
            return fail("“Fechar” não fechou a cozinha");
        }
        if (3..=7).contains(&c.mem.stage) {
            // The dish lands in the bag: bring it to hotbar slot 9.
            match c.bring_to_hotbar(ITEM_OMELET, 8, 3) {
                Some(Ok(())) => c.next_stage(),
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.in_stage(8) {
            let g = c.g();
            let me = tile_of(g);
            let floor = neighbours(me).into_iter().find(|&(x, y)| !g.is_solid(g.map, x, y) && !matches!(g.get_tile(g.map, x, y), 8 | 10 | 12 | 13 | 54));
            let Some(t) = floor else { return fail("sem piso livre ao lado") };
            c.mem.energy = g.energy;
            c.tap_tile(t);
            c.next_stage();
        }
        if c.after(9, 0.8) {
            let g = c.g();
            return if g.buff_kind == fazendinha_wasm::cooking::BUFF_VIGOR && count(g, ITEM_OMELET) == c.mem.count {
                ok(format!("Cozinha: “Preparar prato” fez a Omelete (2 ovos + leite); “Fechar”; omelete levada à mão; tocar o chão a comeu (energia {} → {}, bônus Vigor ativo)", c.mem.energy, g.energy))
            } else {
                fail(format!("bônus {}, omeletes {}", g.buff_kind, count(g, ITEM_OMELET)))
            };
        }
        None
    }));
    s.push(step("38_buy_decoration_and_change_roof", 8.0, |c| c.tap(Action::TogglePanel(Panel::Decor)), |c| {
        if c.after(0, 0.8) {
            if c.ui.panel != Some(Panel::Decor) {
                return fail("toque em “Decorar B” não abriu a decoração");
            }
            c.mem.gold = c.g().gold;
            c.mem.count = count(c.g(), ITEM_STONE_PATH);
            c.tap(Action::BuyDecor(ITEM_STONE_PATH));
        }
        if c.after(1, 0.7) {
            if count(c.g(), ITEM_STONE_PATH) != c.mem.count + 5 || c.g().gold + 35 != c.mem.gold {
                return fail(format!("caminho de pedra {} → {}, ouro {} → {}", c.mem.count, count(c.g(), ITEM_STONE_PATH), c.mem.gold, c.g().gold));
            }
            c.mem.variant = c.g().house_style as u16;
            c.tap(Action::HouseStyle((c.g().house_style + 1) % 3));
        }
        if c.after(2, 0.7) {
            if c.g().house_style as u16 == c.mem.variant {
                return fail("estilo do telhado não mudou");
            }
            c.tap(Action::CloseAll);
            return ok(format!("Decorar: comprou 5 Caminhos de Pedra (ouro {} → {}); trocou o telhado para o estilo {}", c.mem.gold, c.g().gold, c.g().house_style));
        }
        None
    }));
    s.push(walk_out("39_walk_out_to_see_new_roof", MapId::Farm, 10.0));
    s.push(step("40_roof_rebuilt_and_path_placed", 10.0, noop, |c| {
        if c.after(0, 1.0) {
            let want = c.g().house_level as u16 * 4 + c.g().house_style as u16;
            if c.view.scene_key.map(|k| k.variant) != Some(want) {
                return fail(format!("cena da fazenda com variante {:?}, esperado {want}", c.view.scene_key.map(|k| k.variant)));
            }
            c.mem.count = c.g().decorations.len() as u32;
        }
        if (1..=5).contains(&c.mem.stage) {
            match c.bring_to_hotbar(ITEM_STONE_PATH, 9, 1) {
                Some(Ok(())) => {
                    c.next_stage();
                    c.mem.stage_t -= 1.0;
                }
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if (6..12).contains(&c.mem.stage) && c.stage_time() > 0.6 {
            if c.g().decorations.len() > c.mem.count as usize {
                let d = c.g().decorations.last().unwrap();
                return ok(format!("A cena da fazenda foi refeita com o novo telhado (variante {}); caminho de pedra trazido à hotbar pela mochila e posto tocando a grama em ({}, {})", c.view.scene_key.unwrap().variant, d.x, d.y));
            }
            let g = c.g();
            let (px, py) = tile_of(g);
            let tries: Vec<(i32, i32)> = [(1, 1), (-1, 1), (0, 2), (1, 2), (-1, 2), (2, 1)].into_iter().map(|(dx, dy)| (px + dx, py + dy)).filter(|&(x, y)| g.get_tile(MapId::Farm, x, y) == 0 && plot(g, (x, y)).obstacle == 0 && !plot(g, (x, y)).tilled).collect();
            let Some(&t) = tries.get((c.mem.stage - 6) as usize) else { return fail(format!("nenhum tile de grama aceitou o caminho perto de {}", pos(g))) };
            c.tap_tile(t);
            c.next_stage();
        }
        None
    }));
    s.push(step("41_walk_to_town_again", 30.0, reset, |c| {
        let out = c.go_then(&|_, x, y| x == FARM_W as i32 - 2 && y == 15, 8, MapId::Town);
        match out {
            Some(Ok(_)) => ok(format!("Borda leste da Fazenda → Vila em {}", pos(c.g()))),
            other => other,
        }
    }));
    s.push(step(
        "42_town_east_edge_to_mountain",
        20.0,
        |c| {
            // Crossing the whole town on foot was already covered (steps 21–34): shortened.
            reset(c);
            if c.g().map == MapId::Town {
                c.teleport(TOWN_W as f32 - 6.5, 15.5);
            }
        },
        |c| {
            let out = c.go_then(&|_, x, y| x == TOWN_W as i32 - 2 && y == 15, 8, MapId::Mountain);
            match out {
                Some(Ok(_)) => ok(format!("Borda leste da Vila → Montanha em {}", pos(c.g()))),
                other => other,
            }
        },
    ));
    s.push(step("43_walk_into_cave", 20.0, reset, |c| {
        let out = c.go_then(&|g, x, y| x == 27 && (12..=13).contains(&y) && !g.is_solid(g.map, x, y), 8, MapId::Mine);
        match out {
            Some(Ok(_)) if c.g().mine_floor == 1 => ok(format!("Andou pela trilha até a caverna: andar 1 ({})", pos(c.g()))),
            Some(Ok(_)) => fail(format!("andar {}", c.g().mine_floor)),
            other => other,
        }
    }));
    s.push(step(
        "44_mine_rocks_until_mining_level_2",
        90.0,
        |c| {
            reset(c);
            c.mem.broken = c.g().mine_broken;
            c.mem.count = c.g().skill_xp[3];
        },
        |c| {
            if c.g().skill_level(3) >= 2 {
                c.stop();
                return ok(format!("Picareta na hotbar; andou até {} rochas e as tocou até quebrar: XP de mineração {} → {} (nível 2, +1 ponto)", c.g().mine_broken - c.mem.broken, c.mem.count, c.g().skill_xp[3]));
            }
            let rock = |g: &Game, x: i32, y: i32| (43..=46).contains(&g.get_tile(MapId::Mine, x, y));
            match c.mem.stage {
                0 => {
                    if let Err(e) = c.select(ITEM_PICKAXE) {
                        return fail(e);
                    }
                    c.next_stage();
                }
                1 if c.stage_time() > 0.5 => match c.go(&move |g, x, y| !g.is_solid(g.map, x, y) && neighbours((x, y)).iter().any(|&(nx, ny)| rock(g, nx, ny))) {
                    Walk::Arrived => {
                        let g = c.g();
                        let me = tile_of(g);
                        c.mem.tile = neighbours(me).into_iter().find(|&(x, y)| rock(g, x, y));
                        c.mem.attempts = 0;
                        c.next_stage();
                    }
                    Walk::NoPath => return fail("nenhuma rocha alcançável no andar"),
                    Walk::Stuck => return fail(format!("travado em {}", pos(c.g()))),
                    Walk::Walking => {}
                },
                2 if c.stage_time() > 0.4 => {
                    let Some(t) = c.mem.tile else { return fail("sem rocha alvo") };
                    if !rock(c.g(), t.0, t.1) {
                        c.mem.stage = 1;
                        c.mem.stage_t = c.t;
                    } else if c.mem.attempts >= 6 {
                        return fail(format!("6 toques não quebraram a rocha {t:?}"));
                    } else {
                        c.mem.attempts += 1;
                        c.tap_tile(t);
                        c.mem.stage_t = c.t;
                    }
                }
                _ => {}
            }
            None
        },
    ));
    s.push(step("45_unlock_mining_skill_by_tapping", 6.0, |c| c.tap(Action::TogglePanel(Panel::Skills)), |c| {
        if c.after(0, 0.8) {
            if c.ui.panel != Some(Panel::Skills) {
                return fail("toque em “Habilidades H” não abriu o painel");
            }
            c.mem.count = c.g().skill_points as u32;
            c.tap(Action::SkillTab(3));
        }
        if c.after(1, 0.6) {
            c.tap(Action::UnlockNode(8));
        }
        if c.after(2, 0.8) {
            let g = c.g();
            if g.has_node(8) && g.skill_points as u32 + 1 == c.mem.count {
                let msg = format!("Habilidades → aba Mineração → “Olho de Garimpeiro” desbloqueado (pontos {} → {})", c.mem.count, g.skill_points);
                c.tap(Action::CloseAll);
                return ok(msg);
            }
            return fail(format!("nó 8: {}, pontos {} → {}", g.has_node(8), c.mem.count, g.skill_points));
        }
        None
    }));
    s.push(step("46_elevator_back_to_mountain", 5.0, |c| c.tap(Action::TogglePanel(Panel::MineLift)), |c| {
        if c.after(0, 0.8) {
            if c.ui.panel != Some(Panel::MineLift) {
                return fail("toque em “Mina G” não abriu o elevador");
            }
            c.tap(Action::MineTravel(0));
        }
        if c.after(1, 1.4) {
            return if c.g().map == MapId::Mountain && c.ui.panel.is_none() { ok(format!("Toque em “Voltar à Montanha da Mina” → {}", pos(c.g()))) } else { fail(format!("mapa {}, painel {:?}", c.g().map.name(), c.ui.panel)) };
        }
        None
    }));
    s.push(step("46b_walk_mountain_west_edge_to_town", 40.0, reset, |c| {
        let out = c.go_then(&|_, x, y| x == 1 && y == 15, 4, MapId::Town);
        match out {
            Some(Ok(_)) => ok(format!("Trilha da Montanha até a borda oeste → Vila em {}", pos(c.g()))),
            other => other,
        }
    }));
    s.push(step("47_sleep_through_spring_to_summer", 150.0, reset, |c| {
        // Repeats atlas → “Dormir agora” → “Levantar da cama” until the season turns.
        if c.g().season == Season::Verao && c.g().morning_summary.is_empty() && c.ui.panel.is_none() {
            let mut kinds = c.mem.weathers.clone();
            kinds.sort();
            kinds.dedup();
            return ok(format!("{} noites dormidas pelo atlas até o Verão (dia {}); climas vistos ao acordar: {}", c.mem.weathers.len(), c.g().day, kinds.join(", ")));
        }
        match c.mem.stage % 3 {
            0 if c.stage_time() > 0.5 => {
                c.tap(Action::TogglePanel(Panel::Atlas));
                c.next_stage();
            }
            1 if c.stage_time() > 0.6 => {
                c.mem.day = c.g().day;
                c.tap(Action::SleepNow);
                c.next_stage();
            }
            2 if c.stage_time() > 1.0 => {
                if c.g().morning_summary.is_empty() {
                    return fail(format!("sem resumo da manhã após dormir no dia {}", c.mem.day));
                }
                let w = format!("{:?}", c.g().weather);
                c.mem.weathers.push(w);
                c.tap(Action::DismissMorning);
                c.next_stage();
                if c.mem.stage > 120 {
                    c.mem.stage = 0;
                }
            }
            _ => {}
        }
        None
    }));
    s.push(walk_out("48_walk_out_into_summer", MapId::Farm, 10.0));
    s.push(step("49_summer_scene_is_built", 3.0, noop, |c| {
        (c.t > 1.0).then(|| match c.view.scene_key {
            Some(k) if k.season == Season::Verao as u8 && k.map == MapId::Farm as u8 => Ok("A fazenda foi remontada com a paleta de Verão".into()),
            k => Err(format!("cena {k:?}")),
        })
    }));
    s.push(step("50_save_button", 3.0, |c| c.tap(Action::SaveNow), |c| {
        if c.t < 0.9 {
            return None;
        }
        let g = &c.sim.game;
        c.mem.day = g.day;
        c.mem.gold = g.gold;
        match c.store.load(&c.mem.profile_id.clone()) {
            Ok(Some(d)) if d.map == g.map && d.day == g.day && d.gold == g.gold && d.season == g.season && d.house_style == g.house_style && d.has_node(8) => ok(format!("Toque em “Salvar” gravou {}, dia {} do Verão, ouro {}, telhado e habilidade", d.map.name(), d.day, d.gold)),
            Ok(Some(d)) => fail(format!("em disco: mapa {}, dia {}, ouro {}", d.map.name(), d.day, d.gold)),
            other => fail(format!("falha ao ler: {:?}", other.err())),
        }
    }));
    s.push(step("51_escape_pause_to_title", 4.0, |c| c.esc(), |c| {
        if c.after(0, 0.7) {
            if c.ui.screen != Screen::Paused {
                return fail(format!("Esc não pausou (tela {:?})", c.ui.screen));
            }
            c.tap(Action::ToMenu);
        }
        if c.after(1, 0.9) {
            return if c.ui.screen == Screen::MainMenu && c.menu.page == MenuPage::Title { ok("Esc abriu a pausa; “Sair para o menu principal” salvou e voltou ao título") } else { fail(format!("tela {:?}", c.ui.screen)) };
        }
        None
    }));
    s.push(step(
        "52_continue_from_disk",
        5.0,
        |c| {
            // Re-open the folder from scratch: the slot index and save must come from disk.
            *c.store = c.reopened();
            c.sim.game = Game::new();
            c.sim.epoch += 1;
            c.mem.notes.push("SaveStore reaberto do disco e Game zerado antes de continuar".into());
        },
        |c| {
            if c.after(0, 0.6) {
                c.tap(Action::Continue);
            }
            if c.after(1, 1.4) {
                let g = c.g();
                let kept = g.farm_plots.iter().any(|p| p.tilled) && g.has_node(8) && g.animals.len() == 4 && g.decorations.len() == 1 && g.recipe_unlocks & 1 != 0;
                return if c.ui.screen == Screen::Playing && g.day == c.mem.day && g.gold == c.mem.gold && g.season == Season::Verao && kept {
                    ok(format!("Toque em “Continuar” restaurou dia {} do Verão, ouro {}, canteiros, 4 animais, caminho de pedra, receita e habilidade", g.day, g.gold))
                } else {
                    fail(format!("tela {:?}, dia {}, ouro {}, estação {:?}, progresso mantido {kept}", c.ui.screen, g.day, g.gold, g.season))
                };
            }
            None
        },
    ));
    s.push(step("53_resize_window_and_keep_playing", 10.0, |c| c.mem.resize = Some(Vec2::new(1280.0, 720.0)), |c| {
        if c.after(0, 1.2) {
            if (c.view.ui_scale - 0.8).abs() > 0.01 || (c.view.window - Vec2::new(1280.0, 720.0)).length() > 1.0 {
                return fail(format!("1280×720: janela {:?}, escala da UI {}", c.view.window, c.view.ui_scale));
            }
            c.tap(Action::TogglePanel(Panel::Bag));
        }
        if c.after(1, 0.7) {
            if c.ui.panel != Some(Panel::Bag) {
                return fail("em 1280×720 o toque em “Mochila I” não abriu a mochila");
            }
            c.tap(Action::CloseAll);
        }
        if c.after(2, 0.6) {
            if c.ui.panel.is_some() {
                return fail("em 1280×720 o toque em “Fechar (Esc)” não fechou a mochila");
            }
            c.mem.resize = Some(Vec2::new(1024.0, 640.0));
        }
        if c.after(3, 1.2) {
            if (c.view.ui_scale - 0.7).abs() > 0.01 || (c.view.window - Vec2::new(1024.0, 640.0)).length() > 1.0 {
                return fail(format!("1024×640: janela {:?}, escala da UI {}", c.view.window, c.view.ui_scale));
            }
            let hoe = c.slot_of(ITEM_HOE).unwrap_or(0);
            c.tap(Action::SelectSlot(hoe));
        }
        if c.after(4, 0.6) {
            let (x, y) = tile_of(c.g());
            c.mem.tile = Some((x + 1, y + 1));
            c.tap_tile((x + 1, y + 1));
        }
        if c.after(5, 0.6) {
            if c.mem.reticle_at_tap != c.mem.tile {
                return fail(format!("1024×640: toque no tile {:?} pôs a retícula em {:?} (dedo em {:?}, chão lido {:?}, janela {:?})", c.mem.tile, c.mem.reticle_at_tap, c.mem.finger_at, c.mem.cursor_at_tap, c.view.window));
            }
            c.mem.resize = Some(Vec2::new(1600.0, 900.0));
        }
        if c.after(6, 1.2) {
            return if (c.view.ui_scale - 1.0).abs() < 0.01 { ok("1280×720 (UI 0,8×, mochila aberta por toque) → 1024×640 (UI 0,7×, retícula no tile tocado) → 1600×900 (UI 1,0×)") } else { fail(format!("de volta a 1600×900: escala {}", c.view.ui_scale)) };
        }
        None
    }));
    s.push(step(
        "54_import_old_2d_save_and_reform_house",
        14.0,
        |c| {
            // A save as the first 2D release wrote it: no skills, mine, structures, house, cooking
            // or decoration sections.
            let mut old = Game::new();
            old.gold = 777;
            old.day = 5;
            let text: Vec<String> = old.export_save().lines().filter(|l| !["SKILLS|", "MINE|", "STRUCTS", "HOUSE|", "COOK|", "DECOR"].iter().any(|p| l.starts_with(p))).map(str::to_string).collect();
            let dir = c.dir.join("saves").join("importar");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("fazenda_antiga.faz"), text.join("\n"));
            c.mem.notes.push("save antigo (sem SKILLS/MINE/STRUCTS/HOUSE/COOK/DECOR) posto em saves/importar/".into());
            c.esc();
        },
        |c| {
            if c.after(0, 0.7) {
                c.tap(Action::ToMenu);
            }
            if c.after(1, 0.9) {
                c.tap(Action::ImportSave);
            }
            if c.after(2, 0.9) {
                let Some(p) = c.store.slots().iter().flatten().find(|s| s.profile.name == "fazenda antiga").map(|s| s.profile.id.clone()) else { return fail(format!("“Importar save (.faz)” não criou o espaço (mensagem {:?})", c.menu.message)) };
                c.mem.imported_id = p;
                c.tap(Action::OpenSlots { load: true });
            }
            if c.after(3, 0.7) {
                c.tap(Action::PlaySlot(c.mem.imported_id.clone()));
            }
            if c.after(4, 1.2) {
                let g = c.g();
                if !(c.ui.screen == Screen::Playing && g.gold == 777 && g.day == 5 && g.recipe_unlocks == 0 && g.house_level == 0 && g.mine_deepest == 1 && g.skill_points == 0) {
                    return fail(format!("tela {:?}, ouro {}, dia {}, casa {}, receitas {}", c.ui.screen, g.gold, g.day, g.house_level, g.recipe_unlocks));
                }
                if g.map != MapId::Farm {
                    return fail(format!("o save antigo abriu em {} (esperado: Fazenda)", g.map.name()));
                }
                // With the old farm's 777 g, the house reform fits the budget: do it by tapping.
                c.tap(Action::TogglePanel(Panel::Decor));
            }
            if c.after(5, 0.8) {
                if c.ui.panel != Some(Panel::Decor) {
                    return fail("toque em “Decorar B” não abriu a decoração");
                }
                c.tap(Action::UpgradeHouse);
            }
            if c.after(6, 0.8) {
                if c.g().house_level != 1 || c.g().gold != 477 {
                    return fail(format!("“Reformar (300g)”: casa nível {}, ouro {}", c.g().house_level, c.g().gold));
                }
                c.tap(Action::CloseAll);
            }
            if c.after(7, 1.0) {
                let want = 4 + c.g().house_style as u16;
                return match c.view.scene_key {
                    Some(k) if k.map == MapId::Farm as u8 && k.variant == want => ok(format!("Título → “Importar save (.faz)” leu o save antigo do 2D; “Jogar” abriu-o com ouro 777, dia 5 e casa, mina, receitas e habilidades nos valores iniciais; Decorar → “Reformar (300g)”: casa nível 1, ouro 477, fazenda remontada (variante {want})")),
                    k => fail(format!("cena após a reforma: {k:?}, esperado variante {want}")),
                };
            }
            None
        },
    ));
    s.push(step("55_delete_asks_and_cancel_keeps", 6.0, |c| c.esc(), |c| {
        if c.after(0, 0.6) {
            c.tap(Action::ToMenu);
        }
        if c.after(1, 0.7) {
            c.tap(Action::OpenSlots { load: true });
        }
        if c.after(2, 0.7) {
            c.tap(Action::AskDelete(c.mem.profile_id.clone()));
        }
        if c.after(3, 0.7) {
            if c.ui.confirm.is_none() {
                return fail("toque em “Apagar save” não pediu confirmação");
            }
            c.tap(Action::ConfirmNo);
        }
        if c.after(4, 0.8) {
            let still = c.store.slots()[0].is_some() && c.reopened().load(&c.mem.profile_id).ok().flatten().is_some();
            return if c.ui.confirm.is_none() && still { ok("“Apagar save” pediu confirmação; “Cancelar” manteve o save em disco") } else { fail("save sumiu após cancelar") };
        }
        None
    }));
    s.push(step("56_delete_confirmed", 4.0, |c| c.tap(Action::AskDelete(c.mem.profile_id.clone())), |c| {
        if c.after(0, 0.7) {
            if c.ui.confirm.is_none() {
                return fail("confirmação não apareceu");
            }
            c.tap(Action::ConfirmYes);
        }
        if c.after(1, 1.0) {
            let reopened = c.reopened();
            let gone = c.store.slots()[0].is_none() && reopened.slots()[0].is_none() && !matches!(reopened.load(&c.mem.profile_id), Ok(Some(_)));
            let other_kept = reopened.load(&c.mem.imported_id).ok().flatten().is_some();
            return if gone && other_kept { ok("“Sim, apagar” removeu a fazenda do índice e do disco (confirmado reabrindo a pasta); a fazenda importada continuou intacta") } else { fail(format!("apagada {gone}, importada intacta {other_kept}")) };
        }
        None
    }));
    s
}

/// Bevy key codes for the held-key bits.
const HELD_KEYS: [(u8, KeyCode, &str); 5] = [(1, KeyCode::KeyW, "w"), (2, KeyCode::KeyS, "s"), (4, KeyCode::KeyA, "a"), (8, KeyCode::KeyD, "d"), (16, KeyCode::Space, " ")];

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn drive_journey(
    mut commands: Commands,
    mut journey: ResMut<Journey>,
    mut sim: ResMut<SimResource>,
    mut ui: ResMut<UiState>,
    mut menu: ResMut<MenuState>,
    mut store: ResMut<SaveStore>,
    (hover, ui_scale, active, time): (Res<Hover>, Res<UiScale>, Res<ActiveScene>, Res<Time<Real>>),
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    buttons: Query<(&UiButton, &UiGlobalTransform, &InheritedVisibility, Option<&CalculatedClip>)>,
    animals: Query<(&AnimalSprite, &GlobalTransform, &InheritedVisibility)>,
    columns: Query<(&ScrollPosition, &ComputedNode, &InheritedVisibility), With<UiScroll>>,
    (mut touch_out, mut key_out, mut exit): (MessageWriter<TouchInput>, MessageWriter<KeyboardInput>, MessageWriter<AppExit>),
    (mut focus_in, mut cursor_in, mut mouse_in): (MessageReader<WindowFocused>, MessageReader<CursorMoved>, MessageReader<MouseButtonInput>),
) {
    let Some(dir) = journey.dir.clone() else { return };
    let Ok((window_entity, mut window)) = windows.single_mut() else { return };
    let j = &mut *journey;
    // The environment's share: a minimised window, focus taken by another app, a hand on the
    // mouse. Counted for the step that is running, so its report tells them apart from defects.
    j.env.os_mouse_events += (cursor_in.read().count() + mouse_in.read().count()) as u32;
    if window.physical_width() == 0 || window.physical_height() == 0 {
        j.env.unsized_frames += 1;
    }
    for f in focus_in.read() {
        if !f.focused {
            j.env.focus_lost += 1;
            j.focus_gone = true;
        } else if j.focus_gone {
            j.focus_gone = false;
            // The OS released the keys the journey was holding: press them again, as a player
            // whose window came back would, and say so in the step's report.
            if j.held_mask != 0 {
                for (bit, code, ch) in HELD_KEYS {
                    if j.held_mask & bit != 0 {
                        key_out.write(KeyboardInput { key_code: code, logical_key: Key::Character(ch.into()), state: ButtonState::Pressed, text: None, repeat: false, window: window_entity });
                    }
                }
                j.mem.retries += 1;
                j.mem.notes.push("a janela perdeu o foco: as teclas seguradas foram pressionadas de novo".into());
            }
        }
    }
    // The journey starts on the title screen, after the shader warm-up.
    if ui.loading.is_some() {
        return;
    }
    let now = Instant::now();
    if j.window_at_start.is_none() {
        j.window_at_start = Some((window.physical_width(), window.physical_height()));
    }

    // Read the reticle on the frame the previous tap was processed, then lift the finger. A tap
    // fires when the finger lifts, so the next touch waits a frame for the screen to answer it
    // (a finger cannot lift and land again in the same instant).
    let mut lifted = false;
    if j.touch_down {
        if j.mem.reticle_at_tap.is_none() {
            j.mem.reticle_at_tap = hover.tile;
            j.mem.cursor_at_tap = hover.cursor_sim;
        }
        touch_out.write(TouchInput { phase: TouchPhase::Ended, position: Vec2::ZERO, window: window_entity, force: None, id: j.touch_id });
        j.touch_down = false;
        lifted = true;
    }

    if let Some(at) = j.exit_at {
        if now >= at {
            let failed = j.results.iter().any(|r| r.status != Status::Pass);
            exit.write(if failed { AppExit::from_code(1) } else { AppExit::Success });
            j.dir = None;
        }
        return;
    }
    if j.index >= j.steps.len() {
        write_report(j, &dir);
        j.exit_at = Some(now + std::time::Duration::from_millis(1500));
        return;
    }

    let view = View {
        animal_sprites: animals.iter().filter(|(_, _, v)| v.get()).map(|(a, tf, _)| (a.index, tf.translation())).collect(),
        ui_scale: ui_scale.0,
        scene_key: active.key,
        window: Vec2::new(window.width(), window.height()),
        scroll: columns.iter().find(|(_, _, v)| v.get()).map(|(pos, node, _)| (pos.0.y, ((node.content_size.y - node.size.y) * node.inverse_scale_factor).max(0.0))),
        clipped: buttons
            .iter()
            .filter(|(b, tf, vis, clip)| vis.get() && b.enabled && clip.is_some_and(|c| !c.contains_point(tf.translation)))
            .map(|(b, _, _, _)| b.action.clone())
            .collect(),
    };
    let elapsed = j.started.map(|s| now.duration_since(s).as_secs_f32()).unwrap_or(0.0);
    let mut cx = Ctx { sim: &mut sim, ui: &mut ui, menu: &mut menu, store: &mut store, mem: &mut j.mem, view: &view, dir: &dir, dt: time.delta_secs(), t: elapsed };
    let mut outcome = None;
    if !j.entered {
        cx.mem.stage = 0;
        cx.mem.stage_t = 0.0;
        cx.mem.attempts = 0;
        cx.mem.tap_error = None;
        cx.mem.replans = 0;
        cx.mem.blocked_for = 0.0;
        cx.mem.pushing = false;
        cx.mem.approach_retries = 0;
        cx.mem.retries = 0;
        cx.mem.from = Some(cx.sim.game.map);
        (j.steps[j.index].enter)(&mut cx);
        j.entered = true;
        j.started = Some(now);
        j.env = EnvLog::default();
    } else {
        outcome = (j.steps[j.index].poll)(&mut cx);
        if outcome.is_none() {
            if let Some(e) = cx.mem.tap_error.take() {
                outcome = Some(Err(e));
            } else if elapsed > j.steps[j.index].timeout {
                outcome = Some(Err(format!("tempo esgotado ({:.0} s) em {}", j.steps[j.index].timeout, pos(&cx.sim.game))));
            }
        }
    }

    // Window size changes, as a player dragging the window border would.
    if let Some(size) = j.mem.resize.take() {
        window.resolution.set(size.x, size.y);
    }

    // Held keys: press/release only what changed (like a player holding keys).
    let want = if outcome.is_some() { 0 } else { j.mem.want_mask };
    for (bit, code, ch) in HELD_KEYS {
        let (had, has) = (j.held_mask & bit != 0, want & bit != 0);
        if had != has {
            key_out.write(KeyboardInput { key_code: code, logical_key: Key::Character(ch.into()), state: if has { ButtonState::Pressed } else { ButtonState::Released }, text: None, repeat: false, window: window_entity });
        }
    }
    j.held_mask = want;

    // One-shot keys and typed text: press and release.
    for (code, key, text) in j.mem.keys.drain(..) {
        key_out.write(KeyboardInput { key_code: code, logical_key: key.clone(), state: ButtonState::Pressed, text: text.map(Into::into), repeat: false, window: window_entity });
        key_out.write(KeyboardInput { key_code: code, logical_key: key, state: ButtonState::Released, text: None, repeat: false, window: window_entity });
    }

    // Taps: put a finger on the target's on-screen position (logical pixels).
    let scale = window.scale_factor();
    let button_point = |action: &Action| {
        buttons
            .iter()
            .filter(|(b, _, vis, _)| vis.get() && b.enabled && &b.action == action)
            .max_by_key(|(b, _, _, _)| b.layer)
            .ok_or_else(|| {
                if buttons.iter().any(|(b, _, vis, _)| vis.get() && &b.action == action) {
                    format!("botão {action:?} está na tela, mas desabilitado")
                } else {
                    format!("botão {action:?} não está visível na tela")
                }
            })
            .and_then(|(_, tf, _, clip)| match clip {
                Some(c) if !c.contains_point(tf.translation) => Err(format!("botão {action:?} está fora da área visível do painel (precisa rolar)")),
                _ => Ok(tf.translation / scale),
            })
    };
    // Drags: finger down on a button, slides over DRAG_FRAMES frames, lifts where it ended.
    let pending_drag = if lifted { None } else { j.mem.drag.take() };
    if let Some((from, by)) = pending_drag {
        match button_point(&from) {
            Ok(p) => {
                j.tap_waits = 0;
                j.touch_id += 1;
                j.mem.finger_at = Some(p);
                touch_out.write(TouchInput { phase: TouchPhase::Started, position: p, window: window_entity, force: None, id: j.touch_id });
                j.drag = Some((p, by, 0));
            }
            Err(_) if j.tap_waits < TAP_WAIT_FRAMES => {
                j.tap_waits += 1;
                j.mem.drag = Some((from, by));
            }
            Err(e) => {
                j.tap_waits = 0;
                j.mem.dragging = false;
                j.mem.tap_error = Some(e);
            }
        }
    } else if let Some((start, by, frame)) = j.drag.as_mut() {
        *frame += 1;
        let at = *start + *by * (*frame).min(DRAG_FRAMES) as f32 / DRAG_FRAMES as f32;
        let phase = if *frame > DRAG_FRAMES { TouchPhase::Ended } else { TouchPhase::Moved };
        touch_out.write(TouchInput { phase, position: at, window: window_entity, force: None, id: j.touch_id });
        if phase == TouchPhase::Ended {
            j.drag = None;
            j.mem.dragging = false;
            lifted = true;
        }
    }
    let pending_tap = if lifted { None } else { j.mem.tap.take() };
    if let Some(tap) = pending_tap {
        let ground = |x: f32, y: f32| cam_q.single().ok().and_then(|(cam, cam_tf)| cam.world_to_viewport(cam_tf, sim_to_world(x, y)).ok());
        let point = match &tap {
            Tap::Button(action) => button_point(action),
            Tap::Tile(x, y) => ground(*x as f32 * 16.0 + 8.0, *y as f32 * 16.0 + 8.0).ok_or_else(|| format!("tile ({x}, {y}) fora da tela")),
            Tap::Sim(x, y) => ground(*x, *y).ok_or_else(|| format!("ponto ({x:.0}, {y:.0}) fora da tela")),
        };
        match point {
            Ok(p) if p.x >= 0.0 && p.y >= 0.0 && p.x <= window.width() && p.y <= window.height() => {
                j.tap_waits = 0;
                j.touch_id += 1;
                j.mem.finger_at = Some(p);
                touch_out.write(TouchInput { phase: TouchPhase::Started, position: p, window: window_entity, force: None, id: j.touch_id });
                j.touch_down = true;
                if !matches!(tap, Tap::Button(_)) {
                    j.mem.reticle_at_tap = None;
                }
            }
            Ok(p) => j.mem.tap_error = Some(format!("{tap:?} cairia fora da janela em {p:?}")),
            Err(_) if matches!(tap, Tap::Button(_)) && j.tap_waits < TAP_WAIT_FRAMES => {
                j.tap_waits += 1;
                j.mem.tap = Some(tap);
            }
            Err(e) => {
                j.tap_waits = 0;
                j.mem.tap_error = Some(e);
            }
        }
    }

    let Some(result) = outcome else { return };
    // Second attempts the walking helpers made: written down, never hidden in a PASS.
    if j.mem.replans > 1 {
        j.mem.notes.push(format!("replanejou o caminho {} vezes", j.mem.replans));
    }
    if j.mem.approach_retries > 0 {
        j.mem.notes.push(format!("esbarrou no alvo e se aproximou de novo {} vez(es)", j.mem.approach_retries));
    }
    if j.mem.blocked_for > 0.0 {
        j.mem.notes.push(format!("{:.1} s com o caminho bloqueado", j.mem.blocked_for));
    }
    let retries = j.mem.retries + j.mem.replans + j.mem.approach_retries;
    let name = j.steps[j.index].name.clone();
    let env = j.env;
    if env.unsized_frames > 0 {
        j.mem.notes.push(format!("ambiente: a janela ficou sem tamanho por {} quadro(s)", env.unsized_frames));
    }
    if env.focus_lost > 0 {
        j.mem.notes.push(format!("ambiente: a janela perdeu o foco {} vez(es)", env.focus_lost));
    }
    if env.os_mouse_events > 0 {
        j.mem.notes.push(format!("ambiente: {} evento(s) do mouse real chegaram à janela", env.os_mouse_events));
    }
    let notes = std::mem::take(&mut j.mem.notes);
    j.mem.want_mask = 0;
    j.mem.path.clear();
    let (passed, mut detail) = match result {
        Ok(d) => (true, d),
        Err(d) => (false, d),
    };
    if !notes.is_empty() {
        detail.push_str(&format!(" [{}]", notes.join("; ")));
    }
    let caused_by = if passed { None } else { failed_prerequisite(&j.results, &name) };
    let status = match (passed, &caused_by) {
        (true, _) => Status::Pass,
        (false, None) => Status::Fail,
        (false, Some(_)) => Status::Cascade,
    };
    let cause = caused_by.as_ref().map(|c| format!(" (cascata de {c})")).unwrap_or_default();
    info!("journey {name}: {}{cause} — {detail} ({})", status.label(), clock(&sim.game));
    #[cfg(not(target_arch = "wasm32"))]
    {
        // A window without a size has nothing to show: skip the capture (and say so) instead
        // of writing an empty image.
        if window.physical_width() == 0 || window.physical_height() == 0 {
            j.env.shot_skipped = true;
        } else {
            let shots = dir.join("shots");
            let _ = std::fs::create_dir_all(&shots);
            commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(shots.join(format!("{name}.png"))));
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = &mut commands;
    j.results.push(StepResult { name, status, caused_by, detail, seconds: elapsed, clock: clock(&sim.game), retries, env: j.env });
    j.index += 1;
    j.entered = false;
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn write_report(journey: &Journey, dir: &std::path::Path) {
    let tally = |s: Status| journey.results.iter().filter(|r| r.status == s).count();
    let (passed, failed, cascade) = (tally(Status::Pass), tally(Status::Fail), tally(Status::Cascade));
    let steps: Vec<String> = journey
        .results
        .iter()
        .map(|r| {
            let cause = r.caused_by.as_ref().map(|c| format!("\"caused_by\":\"{}\",", esc(c))).unwrap_or_default();
            let e = r.env;
            format!(
                "  {{\"step\":\"{}\",\"status\":\"{}\",{cause}\"seconds\":{:.2},\"game_clock\":\"{}\",\"retries\":{},\"env\":{{\"unsized_frames\":{},\"focus_lost\":{},\"os_mouse_events\":{},\"screenshot_skipped\":{}}},\"detail\":\"{}\"}}",
                esc(&r.name),
                r.status.label(),
                r.seconds,
                esc(&r.clock),
                r.retries,
                e.unsized_frames,
                e.focus_lost,
                e.os_mouse_events,
                e.shot_skipped,
                esc(&r.detail)
            )
        })
        .collect();
    let (rw, rh) = journey.requested;
    let (sw, sh) = journey.window_at_start.unwrap_or((0, 0));
    let roots: Vec<String> = journey.results.iter().filter(|r| r.status == Status::Fail).map(|r| format!("\"{}\"", esc(&r.name))).collect();
    let json = format!(
        "{{\n\"passed\":{passed},\n\"failed\":{failed},\n\"cascade\":{cascade},\n\"root_failures\":[{}],\n\"retries\":{},\n\"window\":{{\"requested\":[{rw},{rh}],\"at_start\":[{sw},{sh}],\"matches\":{}}},\n\"total\":{},\n\"input\":\"taps (TouchInput) on button centres and on-screen tiles, animals and villagers; injected key presses (KeyboardInput) for walking, E, Esc, Space and typing; the OS mouse pointer is never moved and no gameplay state is written (teleports are listed per step)\",\n\"save_dir\":\"{}\",\n\"steps\":[\n{}\n]\n}}\n",
        roots.join(","),
        journey.results.iter().map(|r| r.retries).sum::<u32>(),
        (rw, rh) == (sw, sh),
        journey.results.len(),
        esc(&dir.join("saves").display().to_string()),
        steps.join(",\n")
    );
    info!("journey finished: {passed}/{} PASS, {failed} FAIL, {cascade} CASCADE (window {sw}x{sh}, requested {rw}x{rh})", journey.results.len());
    #[cfg(not(target_arch = "wasm32"))]
    let _ = std::fs::write(dir.join("journey.json"), json);
    #[cfg(target_arch = "wasm32")]
    let _ = json;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journey_needs_name_real_earlier_steps() {
        let names: Vec<String> = steps().into_iter().map(|s| s.name).collect();
        for (step, needs) in NEEDS {
            let at = names.iter().position(|n| n == step).unwrap_or_else(|| panic!("NEEDS names a step that does not exist: {step}"));
            for need in *needs {
                let before = names.iter().position(|n| n == need).unwrap_or_else(|| panic!("{step} needs a step that does not exist: {need}"));
                assert!(before < at, "{step} needs {need}, which runs after it");
            }
        }
        // Every step but the first builds on something.
        for name in names.iter().skip(1) {
            assert!(NEEDS.iter().any(|(n, _)| n == name), "{name} has no entry in NEEDS");
        }
    }

    #[test]
    fn a_failure_after_a_failed_prerequisite_is_a_cascade_of_the_root() {
        let r = |name: &str, status: Status, caused_by: Option<&str>| StepResult {
            name: name.into(),
            status,
            caused_by: caused_by.map(Into::into),
            detail: String::new(),
            seconds: 0.0,
            clock: String::new(),
            retries: 0,
            env: EnvLog::default(),
        };
        let results = vec![
            r("13_walk_out_of_barn", Status::Pass, None),
            r("14_walk_into_coop", Status::Fail, None),
            r("15_collect_nest_egg", Status::Cascade, Some("14_walk_into_coop")),
            r("16_walk_out_of_coop", Status::Cascade, Some("14_walk_into_coop")),
            r("36_walk_into_farmhouse_to_cook", Status::Pass, None),
        ];
        assert_eq!(failed_prerequisite(&results, "17_fish_at_the_pond").as_deref(), Some("14_walk_into_coop"));
        assert_eq!(failed_prerequisite(&results, "37_cook_and_eat_omelet").as_deref(), Some("14_walk_into_coop"));
        assert_eq!(failed_prerequisite(&results, "14_walk_into_coop"), None);
    }
}
