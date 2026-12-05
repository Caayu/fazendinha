//! `--record <dir>`: short videos of the running game, for review.
//!
//! Each clip stages a scene (a fresh showcase farm, a spot, a season, the animals that matter
//! parked nearby) and then plays a script of key presses through Bevy's `ButtonInput<KeyCode>`,
//! the resource the keyboard fills and `gameplay_input` reads. Number keys pick the tool, Space
//! swings or casts, E pets, W/A/S/D walk: every action goes through the normal
//! input → command → simulation → animation path, nothing is posed by hand.
//!
//! Time advances exactly 1/30 s per frame (`TimeUpdateStrategy::ManualDuration`) and every frame
//! is saved as `<dir>/<clip>/NNNN.png`, so the videos play at real speed however long a frame
//! takes to render and save. `tools/encode-clips.ps1` turns the folders into MP4.
//!
//! Every clip also writes `<dir>/<clip>/events.csv`: per frame, the keys the script pressed, the
//! farmer's position, facing, energy and water, the animation clip and frame on screen, whether
//! the world is held for an impact, and the fishing state. `<dir>/summary.txt` sums each clip up
//! (energy spent, swings shown, items gained), so a reviewer can check the video against the
//! numbers: one swing, one impact and one energy charge per action.

use std::{fmt::Write as _, path::PathBuf, time::Duration};

use bevy::{platform::time::Instant, prelude::*};
use fazendinha_wasm::{
    types::{AnimalKind, CropKind, FarmPlot, FishingMode, InvSlot, MapId, Season, Weather, ITEM_MILKER, TILE},
    world::{Game, FARM_H, FARM_W},
};

use crate::{
    actors::MainCamera,
    animator::{ImpactGate, PlayerAnim},
    pixelart::Clip as AnimClip,
    showcase::create_showcase_game,
    sim::{Screen, SimResource, UiState},
};

/// Frames per second of the recording (and of the encoded videos).
pub const FPS: f64 = 30.0;

/// Frames after staging a clip before recording starts (camera and scene settle).
const SETTLE_FRAMES: u32 = 45;

/// Movement bits as in `Game::input_mask`, plus Space.
const W: u8 = 1;
const S: u8 = 2;
const A: u8 = 4;
const D: u8 = 8;
const SPACE: u8 = 16;
const HELD: [(u8, KeyCode); 5] = [(W, KeyCode::KeyW), (S, KeyCode::KeyS), (A, KeyCode::KeyA), (D, KeyCode::KeyD), (SPACE, KeyCode::Space)];
const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Digit0,
];

/// What the script does on one frame.
#[derive(Clone, Copy, Default)]
struct Keys {
    /// Keys held this frame (released as soon as a frame leaves them out).
    hold: u8,
    /// A key pressed this frame and released the next.
    tap: Option<KeyCode>,
    done: bool,
}

/// Script state: a phase and the frame it started on.
#[derive(Clone, Copy, Default)]
struct Cue {
    phase: u32,
    mark: u32,
}

type Script = fn(f: u32, g: &Game, cue: &mut Cue) -> Keys;

struct Clip {
    name: &'static str,
    zoom: f32,
    hud: bool,
    season: Season,
    minutes: f32,
    /// Hotbar slot picked with its number key at the start (as a player would).
    slot: Option<usize>,
    setup: fn(&mut Game) -> Result<(), String>,
    script: Script,
}

fn clips() -> Vec<Clip> {
    type Setup = fn(&mut Game) -> Result<(), String>;
    let tool = |name: &'static str, slot: usize, setup: Setup| Clip { name, zoom: 7.5, hud: true, season: Season::Primavera, minutes: 600.0, slot: Some(slot), setup, script: four_swings };
    let walk_in = |name: &'static str, season: Season, setup: Setup| Clip { name, zoom: 13.5, hud: false, season, minutes: 720.0, slot: None, setup, script: stroll };
    vec![
        tool("01_enxada", 0, |g| open_ground(g, |_, _| {})),
        tool("02_regador", 1, |g| {
            open_ground(g, |p, i| {
                p.tilled = true;
                if i % 2 == 0 {
                    p.has_crop = true;
                    p.crop = CropKind::Turnip as u8;
                    p.days_grown = 1;
                }
            })
        }),
        tool("03_machado", 7, |g| open_ground(g, |p, _| p.obstacle = 3)),
        tool("04_picareta", 8, |g| open_ground(g, |p, i| p.obstacle = if i % 2 == 0 { 2 } else { 4 })),
        tool("05_foice", 6, |g| open_ground(g, |p, i| p.obstacle = [6, 1, 6, 1][i])),
        Clip { name: "06_pesca", zoom: 7.5, hud: true, season: Season::Primavera, minutes: 630.0, slot: Some(9), setup: by_the_pond, script: angler },
        Clip { name: "07_colheita", zoom: 7.5, hud: true, season: Season::Primavera, minutes: 600.0, slot: Some(2), setup: at_the_beds, script: harvest_three },
        Clip { name: "08_ordenha", zoom: 7.5, hud: true, season: Season::Primavera, minutes: 640.0, slot: Some(0), setup: beside_the_cow, script: twice_space },
        Clip { name: "09_carinho", zoom: 7.5, hud: true, season: Season::Primavera, minutes: 640.0, slot: None, setup: beside_the_cow, script: twice_e },
        Clip { name: "10_porta_galinheiro_com_galinhas", zoom: 9.0, hud: false, season: Season::Primavera, minutes: 640.0, slot: None, setup: coop_crowd, script: in_and_out },
        Clip { name: "11_porta_celeiro_com_vaca_e_ovelha", zoom: 9.0, hud: false, season: Season::Primavera, minutes: 640.0, slot: None, setup: barn_crowd, script: in_and_out },
        walk_in("12_estacao_primavera", Season::Primavera, by_the_road),
        walk_in("13_estacao_verao", Season::Verao, by_the_road),
        walk_in("14_estacao_outono", Season::Outono, by_the_road),
        walk_in("15_estacao_inverno", Season::Inverno, by_the_road),
    ]
}

// ---------------------------------------------------------------------------------------------
// Scene staging
// ---------------------------------------------------------------------------------------------

fn place(g: &mut Game, tx: f32, ty: f32, dir: u8) {
    g.map = MapId::Farm;
    g.px = tx * TILE as f32;
    g.py = ty * TILE as f32;
    g.pdir = dir;
}

fn open_tile(g: &Game, x: i32, y: i32) -> bool {
    if x < 1 || y < 1 || x >= FARM_W as i32 - 1 || y >= FARM_H as i32 - 1 {
        return false;
    }
    let i = y as usize * FARM_W + x as usize;
    let p = g.farm_plots[i];
    g.farm_tiles[i] == 0 && !g.is_solid(MapId::Farm, x, y) && !p.tilled && !p.has_crop && p.obstacle == 0
}

/// Puts the farmer on open grass whose four neighbours are open too (nearest to the bed area,
/// away from the animals), facing east, and lets `prepare` dress the neighbours in the order the
/// script works them: east, south, west, north.
fn open_ground(g: &mut Game, prepare: fn(&mut FarmPlot, usize)) -> Result<(), String> {
    let near = (8, 12);
    let spot = (0..FARM_H as i32)
        .flat_map(|y| (0..FARM_W as i32).map(move |x| (x, y)))
        .filter(|&(x, y)| open_tile(g, x, y) && [(1, 0), (0, 1), (-1, 0), (0, -1)].iter().all(|(dx, dy)| open_tile(g, x + dx, y + dy)))
        .min_by_key(|&(x, y)| (x - near.0).abs() + (y - near.1).abs())
        .ok_or("no open ground for the tool clip")?;
    for (i, (dx, dy)) in [(1, 0), (0, 1), (-1, 0), (0, -1)].into_iter().enumerate() {
        let idx = (spot.1 + dy) as usize * FARM_W + (spot.0 + dx) as usize;
        let mut plot = g.farm_plots[idx];
        prepare(&mut plot, i);
        g.farm_plots[idx] = plot;
    }
    place(g, spot.0 as f32 + 0.5, spot.1 as f32 + 0.5, 3);
    Ok(())
}

/// The pond shore of the capture tour's fishing shot, facing the water.
fn by_the_pond(g: &mut Game) -> Result<(), String> {
    place(g, 10.4, 25.2, 2);
    Ok(())
}

/// Standing on the beds with ripe strawberries ahead, sunflowers to the west and tomatoes to the
/// east (the showcase's beds).
fn at_the_beds(g: &mut Game) -> Result<(), String> {
    for (x, y) in [(12, 9), (11, 10), (13, 10)] {
        let p = &g.farm_plots[y * FARM_W + x];
        if !p.harvest_ready {
            return Err(format!("bed ({x}, {y}) is not ripe"));
        }
    }
    place(g, 12.5, 10.3, 1);
    Ok(())
}

/// The cow parked at the pasture with the farmer a step to her west, facing her; the milker in
/// the first hotbar slot.
fn beside_the_cow(g: &mut Game) -> Result<(), String> {
    let cow = g.animals.iter().position(|a| a.kind == AnimalKind::Cow && a.map == MapId::Farm).ok_or("no cow on the farm")?;
    let a = &mut g.animals[cow];
    a.x = 31.0 * 16.0;
    a.y = 10.5 * 16.0;
    a.vx = 0.0;
    a.vy = 0.0;
    a.move_timer = 1.0e6;
    a.dir = 2;
    a.product_ready = true;
    a.petted_today = false;
    let (cx, cy) = (a.x + 8.0, a.y + 8.0);
    g.inv[0] = InvSlot { item: ITEM_MILKER, count: 1 };
    g.map = MapId::Farm;
    g.px = cx - 20.0;
    g.py = cy;
    g.pdir = 3;
    Ok(())
}

/// Parks one animal of `kind` at a tile centre (it never wanders off on its own; it still
/// steps aside when the farmer bumps into it).
fn park(g: &mut Game, kind: AnimalKind, map: MapId, cx: f32, cy: f32) -> Result<(), String> {
    let mut a = g.animals.iter().find(|a| a.kind == kind).cloned().ok_or(format!("no {kind:?} to copy"))?;
    a.map = map;
    a.x = cx * 16.0 - 8.0;
    a.y = cy * 16.0 - 8.0;
    a.vx = 0.0;
    a.vy = 0.0;
    a.move_timer = 1.0e6;
    g.animals.push(a);
    Ok(())
}

/// Hens in front of the coop door (one right in the way) and a crowd inside by the exit.
fn coop_crowd(g: &mut Game) -> Result<(), String> {
    park(g, AnimalKind::Chicken, MapId::Farm, 36.5, 8.7)?;
    park(g, AnimalKind::Chicken, MapId::Farm, 35.4, 9.6)?;
    park(g, AnimalKind::Chicken, MapId::Coop, 8.0, 8.2)?;
    park(g, AnimalKind::Chicken, MapId::Coop, 7.2, 7.4)?;
    park(g, AnimalKind::Chicken, MapId::Coop, 8.9, 7.4)?;
    place(g, 36.5, 10.8, 1);
    Ok(())
}

/// A cow and a sheep in front of the barn door and a cow inside by the exit.
fn barn_crowd(g: &mut Game) -> Result<(), String> {
    park(g, AnimalKind::Cow, MapId::Farm, 30.5, 8.9)?;
    park(g, AnimalKind::Sheep, MapId::Farm, 31.8, 8.9)?;
    park(g, AnimalKind::Cow, MapId::Barn, 8.0, 8.0)?;
    park(g, AnimalKind::Sheep, MapId::Barn, 6.8, 7.0)?;
    place(g, 30.5, 11.2, 1);
    Ok(())
}

/// On the farm road west of the beds, facing east.
fn by_the_road(g: &mut Game) -> Result<(), String> {
    place(g, 6.5, 15.5, 3);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Scripts
// ---------------------------------------------------------------------------------------------

fn tap(k: KeyCode) -> Keys {
    Keys { tap: Some(k), ..Default::default() }
}

/// Four swings: east (as staged), then a short tap of S, A and W turns the farmer south, west
/// and north before each of the other three.
fn four_swings(f: u32, _: &Game, _: &mut Cue) -> Keys {
    let mut k = match f {
        20 | 56 | 92 | 128 => tap(KeyCode::Space),
        _ => Keys::default(),
    };
    for (at, mask) in [(50, S), (86, A), (122, W)] {
        if (at..at + 2).contains(&f) {
            k.hold = mask;
        }
    }
    k.done = f >= 170;
    k
}

/// Harvests north, then turns west and east for the next two beds.
fn harvest_three(f: u32, _: &Game, _: &mut Cue) -> Keys {
    let mut k = match f {
        20 | 56 | 92 => tap(KeyCode::Space),
        _ => Keys::default(),
    };
    for (at, mask) in [(50, A), (86, D)] {
        if (at..at + 2).contains(&f) {
            k.hold = mask;
        }
    }
    k.done = f >= 135;
    k
}

/// Space twice: the second press shows that there is nothing more to take today.
fn twice_space(f: u32, _: &Game, _: &mut Cue) -> Keys {
    let mut k = if f == 20 || f == 80 { tap(KeyCode::Space) } else { Keys::default() };
    k.done = f >= 130;
    k
}

/// E twice: a happy reaction each time (affection is given once a day).
fn twice_e(f: u32, _: &Game, _: &mut Cue) -> Keys {
    let mut k = if f == 20 || f == 80 { tap(KeyCode::KeyE) } else { Keys::default() };
    k.done = f >= 140;
    k
}

/// Casts with Space, waits for the '!', hooks with Space after a player's reaction time and
/// holds Space whenever the bar has to rise to stay on the fish.
fn angler(f: u32, g: &Game, cue: &mut Cue) -> Keys {
    let mut k = Keys::default();
    let fishing = &g.fishing;
    match cue.phase {
        0 => {
            if f == 20 {
                k.tap = Some(KeyCode::Space);
            } else if f > 20 && fishing.mode == FishingMode::BiteAlert {
                *cue = Cue { phase: 1, mark: f };
            } else if f > 40 && fishing.mode == FishingMode::Idle {
                *cue = Cue { phase: 3, mark: f };
            }
        }
        1 => {
            if f == cue.mark + 9 {
                k.tap = Some(KeyCode::Space);
                *cue = Cue { phase: 2, mark: f };
            }
        }
        2 => match fishing.mode {
            FishingMode::Reeling => {
                let centre = fishing.bar_pos + fishing.bar_size * 0.5;
                if fishing.fish_pos - centre - fishing.bar_vel * 0.25 > 0.0 {
                    k.hold = SPACE;
                }
            }
            FishingMode::Idle if f > cue.mark + 3 => *cue = Cue { phase: 3, mark: f },
            _ => {}
        },
        _ => k.done = f >= cue.mark + 90,
    }
    k.done |= f >= 1200;
    k
}

/// Walks up through the doorway until inside, steps in, turns round and walks out past the
/// animals inside, then a few steps away from the door.
fn in_and_out(f: u32, g: &Game, cue: &mut Cue) -> Keys {
    let mut k = Keys::default();
    match cue.phase {
        0 if f >= 15 => {
            k.hold = W;
            if g.map != MapId::Farm {
                *cue = Cue { phase: 1, mark: f };
            }
        }
        1 => {
            if f < cue.mark + 10 {
                k.hold = W;
            } else if f >= cue.mark + 40 {
                *cue = Cue { phase: 2, mark: f };
            }
        }
        2 => {
            k.hold = S;
            if g.map == MapId::Farm {
                *cue = Cue { phase: 3, mark: f };
            }
        }
        3 => {
            if f < cue.mark + 22 {
                k.hold = S;
            }
            k.done = f >= cue.mark + 50;
        }
        _ => {}
    }
    k.done |= f >= 600;
    k
}

/// A slow walk east along the farm road.
fn stroll(f: u32, _: &Game, _: &mut Cue) -> Keys {
    Keys { hold: if (15..110).contains(&f) { D } else { 0 }, tap: None, done: f >= 135 }
}

// ---------------------------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    /// Shader warm-up still running.
    Waiting,
    Settle(u32),
    Play(u32),
    /// Every clip done: wait for the last frames to reach the disk.
    Drain,
}

#[derive(Resource)]
pub struct Recorder {
    dir: Option<PathBuf>,
    clips: Vec<Clip>,
    index: usize,
    phase: Phase,
    cue: Cue,
    held: u8,
    /// Keys the script pressed this frame (for the log).
    pressed: String,
    log: String,
    summary: String,
    start: Option<Snapshot>,
    /// One-shot animation clips (not idle or walk) that started during the clip.
    swings: u32,
    last_shown: Option<(AnimClip, u8)>,
    /// The key tapped last frame, released this frame.
    tapped: Option<KeyCode>,
    drain_until: Option<Instant>,
}

/// What a clip changed, for `summary.txt`.
#[derive(Clone)]
struct Snapshot {
    energy: i32,
    water: i32,
    items: Vec<(u16, u32)>,
}

fn snapshot(g: &Game) -> Snapshot {
    let mut items: Vec<(u16, u32)> = Vec::new();
    for s in g.inv.iter().filter(|s| s.item != 0) {
        match items.iter_mut().find(|(i, _)| *i == s.item) {
            Some(e) => e.1 += s.count as u32,
            None => items.push((s.item, s.count as u32)),
        }
    }
    Snapshot { energy: g.energy, water: g.water_charges, items }
}

impl Recorder {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            clips: clips(),
            index: 0,
            phase: Phase::Waiting,
            cue: Cue::default(),
            held: 0,
            pressed: String::new(),
            log: String::new(),
            summary: String::new(),
            start: None,
            swings: 0,
            last_shown: None,
            tapped: None,
            drain_until: None,
        }
    }

    pub fn active(&self) -> bool {
        self.dir.is_some()
    }

    fn clip_dir(&self) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(self.clips.get(self.index)?.name))
    }
}

/// The fixed time step of a recording.
pub fn time_step() -> bevy::time::TimeUpdateStrategy {
    bevy::time::TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / FPS))
}

/// Before `gameplay_input`: stages clips and presses the script's keys.
#[allow(clippy::too_many_arguments)]
pub fn drive_recorder(
    mut rec: ResMut<Recorder>,
    mut sim: ResMut<SimResource>,
    mut ui: ResMut<UiState>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut cam_q: Query<&mut MainCamera>,
    mut exit: MessageWriter<AppExit>,
) {
    let rec = &mut *rec;
    if !rec.active() {
        return;
    }
    rec.pressed.clear();
    match rec.phase {
        Phase::Waiting => {
            if ui.loading.is_none() {
                stage(rec, &mut sim, &mut ui, &mut keys, &mut cam_q);
            }
        }
        Phase::Settle(n) => {
            rec.phase = if n + 1 >= SETTLE_FRAMES { Phase::Play(0) } else { Phase::Settle(n + 1) };
            if let Phase::Play(_) = rec.phase {
                rec.start = Some(snapshot(&sim.game));
            }
        }
        Phase::Play(f) => {
            let clip = &rec.clips[rec.index];
            let mut cue = rec.cue;
            let mut k = (clip.script)(f, &sim.game, &mut cue);
            if f == 6 {
                if let Some(slot) = clip.slot {
                    k.tap = Some(DIGITS[slot]);
                }
            }
            rec.cue = cue;
            if k.done {
                finish_clip(rec, &sim.game);
                release_all(rec, &mut keys);
                rec.index += 1;
                if rec.index < rec.clips.len() {
                    stage(rec, &mut sim, &mut ui, &mut keys, &mut cam_q);
                } else {
                    rec.phase = Phase::Drain;
                    if let Some(dir) = &rec.dir {
                        let _ = std::fs::write(dir.join("summary.txt"), &rec.summary);
                    }
                }
                return;
            }
            // Last frame's tap lifts. If the script holds that key from now on, the hold below
            // presses it again: a new press, as the reel needs (holding on from the hook does
            // not reel, for a player either).
            if let Some(code) = rec.tapped.take() {
                keys.release(code);
                for (bit, c) in HELD {
                    if c == code {
                        rec.held &= !bit;
                    }
                }
            }
            // Held keys: press what the script holds (again after a focus loss released them),
            // release what it let go of.
            for (bit, code) in HELD {
                if k.hold & bit != 0 {
                    keys.press(code);
                    if rec.held & bit == 0 {
                        let _ = write!(rec.pressed, "+{code:?} ");
                    }
                } else if rec.held & bit != 0 {
                    keys.release(code);
                    let _ = write!(rec.pressed, "-{code:?} ");
                }
            }
            rec.held = k.hold;
            if let Some(code) = k.tap {
                keys.press(code);
                rec.tapped = Some(code);
                let _ = write!(rec.pressed, "tap {code:?} ");
            }
        }
        Phase::Drain => {
            let until = *rec.drain_until.get_or_insert(Instant::now() + Duration::from_millis(2500));
            if Instant::now() >= until {
                exit.write(AppExit::Success);
                rec.dir = None;
            }
        }
    }
}

fn release_all(rec: &mut Recorder, keys: &mut ButtonInput<KeyCode>) {
    for (_, code) in HELD {
        keys.release(code);
    }
    for code in DIGITS {
        keys.release(code);
    }
    keys.release(KeyCode::KeyE);
    rec.held = 0;
    rec.tapped = None;
}

fn stage(rec: &mut Recorder, sim: &mut SimResource, ui: &mut UiState, keys: &mut ButtonInput<KeyCode>, cam_q: &mut Query<&mut MainCamera>) {
    release_all(rec, keys);
    let clip = &rec.clips[rec.index];
    let mut g = create_showcase_game();
    g.season = clip.season;
    g.weather = Weather::Sunny;
    g.minutes = clip.minutes;
    g.energy = g.max_energy;
    g.water_charges = g.max_water;
    g.sync_animal_locations();
    if let Err(e) = (clip.setup)(&mut g) {
        let _ = writeln!(rec.summary, "{}: STAGING FAILED: {e}", clip.name);
        warn!("record {}: staging failed: {e}", clip.name);
    }
    sim.game = g;
    sim.epoch += 1;
    sim.clock_frozen = true;
    sim.scripted_mask = 0;
    sim.pose_override = None;
    ui.screen = Screen::Playing;
    ui.panel = None;
    ui.confirm = None;
    ui.hud_visible = clip.hud;
    if let Ok(mut cam) = cam_q.single_mut() {
        cam.viewport_height = clip.zoom;
    }
    rec.cue = Cue::default();
    rec.log = String::from("frame,keys,map,x,y,dir,energy,water,anim_clip,anim_frame,world_held,fishing_mode\n");
    rec.swings = 0;
    rec.last_shown = None;
    rec.phase = Phase::Settle(0);
    if let Some(dir) = rec.clip_dir() {
        let _ = std::fs::create_dir_all(&dir);
    }
    info!("record {}: staged", rec.clips[rec.index].name);
}

fn finish_clip(rec: &mut Recorder, g: &Game) {
    let Some(dir) = rec.clip_dir() else { return };
    let _ = std::fs::write(dir.join("events.csv"), &rec.log);
    let name = rec.clips[rec.index].name;
    let Some(start) = rec.start.take() else { return };
    let end = snapshot(g);
    let mut changes: Vec<String> = Vec::new();
    for (item, n) in &end.items {
        let before = start.items.iter().find(|(i, _)| i == item).map_or(0, |e| e.1);
        if *n != before {
            changes.push(format!("item {item}: {before} -> {n}"));
        }
    }
    for (item, n) in &start.items {
        if !end.items.iter().any(|(i, _)| i == item) {
            changes.push(format!("item {item}: {n} -> 0"));
        }
    }
    let frames = match rec.phase {
        Phase::Play(f) => f,
        _ => 0,
    };
    let _ = writeln!(
        rec.summary,
        "{name}: {frames} frames ({:.1} s); energy {} -> {}; water {} -> {}; one-shot clips started {}; {}",
        frames as f64 / FPS,
        start.energy,
        end.energy,
        start.water,
        end.water,
        rec.swings,
        if changes.is_empty() { "no item changes".to_string() } else { changes.join(", ") }
    );
    info!("record {name}: {frames} frames");
}

/// End of the frame: logs what is on screen and saves the frame.
pub fn capture_recorder(mut commands: Commands, mut rec: ResMut<Recorder>, sim: Res<SimResource>, anim: Res<PlayerAnim>, gate: Res<ImpactGate>, time: Res<Time>) {
    let rec = &mut *rec;
    let Phase::Play(f) = rec.phase else { return };
    let Some(dir) = rec.clip_dir() else { return };
    let g = &sim.game;
    let (clip, frame) = anim.key.map_or((String::from("-"), 0), |k| (format!("{:?}", k.clip), k.frame));
    // A one-shot clip starting (not a loop: idle, walk, the fishing wait/bite/reel): a new clip, or the same clip back on
    // an earlier frame (two swings of one tool in a row). Counts the swings the video shows.
    if let Some(k) = anim.key {
        let looping = k.clip.looping();
        if !looping && rec.last_shown.is_none_or(|(c, fr)| c != k.clip || k.frame < fr) {
            rec.swings += 1;
        }
        rec.last_shown = (!looping).then_some((k.clip, k.frame));
    }
    let held = gate.closed(time.elapsed_secs());
    let line = format!(
        "{f},{},{},{:.1},{:.1},{},{},{},{clip},{frame},{},{}\n",
        rec.pressed.trim(),
        g.map.name(),
        g.px / 16.0,
        g.py / 16.0,
        g.pdir,
        g.energy,
        g.water_charges,
        held,
        g.fishing.mode as u8
    );
    rec.log.push_str(&line);
    #[cfg(not(target_arch = "wasm32"))]
    commands
        .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
        .observe(bevy::render::view::screenshot::save_to_disk(dir.join(format!("{f:04}.png"))));
    #[cfg(target_arch = "wasm32")]
    let _ = (&mut commands, dir);
    rec.phase = Phase::Play(f + 1);
}
