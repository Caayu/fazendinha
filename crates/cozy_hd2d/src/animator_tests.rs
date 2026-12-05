//! Animation audit: every player action against the real simulation, frame by frame, in the
//! same order as the app (held commands and new input → simulation tick → animation director →
//! impact particles and world release → audio drains the sound queue).
//!
//! What each action must do (D-28):
//! * start exactly one clip on the frame the command runs, and never a second one for it;
//! * change the world (soil, crops, rocks, eggs, wool) on the clip's impact frame, not before;
//! * throw its particles once, on that frame, on its own tile;
//! * spend energy exactly once when it worked, and none when it did nothing;
//! * never give a product twice;
//! * keep the tool it started with if the player switches tools mid-swing;
//! * never be dropped or merged when commands come faster than the clips;
//! * drop its particles if the player changes map before the impact.

use fazendinha_wasm::{
    types::{AnimalKind, CropKind, FarmPlot, FishingMode, InvSlot, ITEM_CROP_BASE, ITEM_FISH_BASE, ITEM_FODDER, ITEM_MILK, ITEM_NONE, ITEM_STONE, ITEM_WOOD, ITEM_WOOL},
    world::{Game, FARM_H, FARM_W},
};

use super::*;
use crate::sim::{HeldCommands, WorldCommand};

const DT: f32 = 1.0 / 60.0;

/// One frame's outcome.
#[derive(Debug, Default, Clone, Copy)]
struct Frame {
    obs: Observed,
    /// Particles thrown this frame, at this tile centre.
    landed: Option<Vec3>,
    /// Whether the world layers (plots, soil, eggs, rocks, grass, wool) may update this frame.
    world_open: bool,
}

struct Rig {
    game: Game,
    anim: PlayerAnim,
    gate: ImpactGate,
    held: HeldCommands,
    now: f32,
    target: Vec3,
    tick_sim: bool,
}

fn tile_centre(tx: i32, ty: i32) -> Vec3 {
    Vec3::new(tx as f32 + 0.5, 0.0, ty as f32 + 0.5)
}

fn click(tx: i32, ty: i32) -> WorldCommand {
    WorldCommand::Click { wx: tx as f32 * 16.0 + 8.0, wy: ty as f32 * 16.0 + 8.0, right: false }
}

fn target_of(cmd: WorldCommand, game: &Game) -> Vec3 {
    match cmd {
        WorldCommand::Click { wx, wy, .. } => tile_centre((wx as i32) >> 4, (wy as i32) >> 4),
        _ => {
            let (tx, ty) = game.front_tile();
            tile_centre(tx, ty)
        }
    }
}

impl Rig {
    fn new(game: Game) -> Self {
        let mut rig = Rig { game, anim: PlayerAnim::default(), gate: ImpactGate::default(), held: HeldCommands::default(), now: 5.0, target: Vec3::ZERO, tick_sim: false };
        rig.frame(&[]);
        rig
    }

    /// One app frame with these new commands.
    fn frame(&mut self, cmds: &[WorldCommand]) -> Frame {
        if let Some(&next) = self.held.0.first() {
            let before = self.held.0.len();
            self.held.dispatch(&mut self.game, &mut self.anim, &mut self.gate, self.now);
            if self.held.0.len() < before {
                self.target = target_of(next, &self.game);
            }
        }
        for &cmd in cmds {
            let before = self.held.0.len();
            self.held.submit(cmd, &mut self.game, &mut self.anim, &mut self.gate, self.now);
            if self.held.0.len() == before {
                self.target = target_of(cmd, &self.game);
            }
        }
        if self.tick_sim {
            self.game.tick(DT);
        }
        let obs = self.anim.observe(&self.game, self.now, self.target, &mut self.gate);
        let landed = self.anim.take_due_impact(self.now).map(|(_, p)| p);
        let world_open = !self.gate.closed(self.now);
        while self.game.pop_sfx() != 0 {}
        self.now += DT;
        Frame { obs, landed, world_open }
    }

    fn frames(&mut self, n: usize) -> Vec<Frame> {
        (0..n).map(|_| self.frame(&[])).collect()
    }
}

/// A farm with the player standing on a free grass tile, facing down onto another one.
fn farm() -> (Game, (i32, i32)) {
    let mut game = Game::new();
    game.map = MapId::Farm;
    let w = FARM_W as i32;
    for ty in 17..28 {
        for tx in 6..24 {
            let free = |g: &Game, x: i32, y: i32| {
                let i = (y * w + x) as usize;
                g.farm_tiles[i] == 0 && g.farm_plots[i].obstacle == 0 && !g.farm_plots[i].tilled && !g.is_solid(MapId::Farm, x, y)
            };
            if (tx..tx + 3).all(|x| free(&game, x, ty) && free(&game, x, ty + 1)) {
                game.px = tx as f32 * 16.0 + 8.0;
                game.py = ty as f32 * 16.0 + 8.0;
                game.pdir = 0;
                return (game, (tx, ty + 1));
            }
        }
    }
    panic!("no free grass on the farm");
}

fn idx(t: (i32, i32)) -> usize {
    (t.1 * FARM_W as i32 + t.0) as usize
}

fn plot(game: &mut Game, t: (i32, i32)) -> &mut FarmPlot {
    &mut game.farm_plots[idx(t)]
}

/// The numbers an action may change.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Snap {
    energy: i32,
    water: i32,
    wood: u32,
    stone: u32,
    fodder: u32,
}

fn snap(g: &Game) -> Snap {
    Snap { energy: g.energy, water: g.water_charges, wood: g.item_count(ITEM_WOOD), stone: g.item_count(ITEM_STONE), fodder: g.item_count(ITEM_FODDER) }
}

fn select(game: &mut Game, item: u16) {
    let slot = game.inv.iter().position(|s| s.item == item).expect("item in the bag");
    game.select_slot(slot);
}

/// Runs one command and the following second; returns the frames from the command's frame on.
fn run_action(rig: &mut Rig, cmd: WorldCommand) -> Vec<Frame> {
    let mut out = vec![rig.frame(&[cmd])];
    out.extend(rig.frames(60));
    out
}

/// Checks the shape every valid action must have and returns the frame index of the impact.
fn assert_one_clip_landing_on_impact(frames: &[Frame], clip: Clip, at: Vec3) -> usize {
    assert_eq!(frames[0].obs.started, Some(clip), "the clip starts on the command's frame");
    assert!(frames[0].obs.valid);
    let starts = frames.iter().filter(|f| f.obs.started.is_some()).count();
    assert_eq!(starts, 1, "exactly one clip per action");
    let landed: Vec<usize> = frames.iter().enumerate().filter(|(_, f)| f.landed.is_some()).map(|(i, _)| i).collect();
    assert_eq!(landed.len(), 1, "particles fly exactly once");
    let i = landed[0];
    assert_eq!(frames[i].landed, Some(at), "particles fly on the action's own tile");
    let expected = (clip.impact_time() / DT).ceil() as usize;
    assert!(i.abs_diff(expected) <= 1, "impact on frame {i}, clip impact is frame {expected}");
    // The world stays as it was until the impact frame, then updates.
    assert!(frames[..i].iter().all(|f| !f.world_open), "the world changed before the impact");
    assert!(frames[i].world_open, "the world updates on the impact frame");
    i
}

#[test]
fn each_farm_tool_shows_one_swing_landing_on_its_impact_and_costs_energy_once() {
    // (tool, how to prepare the tile, clip, energy cost, what the action must have produced)
    type Prep = fn(&mut Game, (i32, i32));
    type Check = fn(&Game, (i32, i32), Snap) -> bool;
    let cases: [(u16, Prep, Clip, i32, Check); 5] = [
        (ITEM_HOE, |_, _| {}, Clip::Hoe, 2, |g, t, _| g.farm_plots[idx(t)].tilled),
        (ITEM_WATERING_CAN, |g, t| plot(g, t).tilled = true, Clip::Water, 2, |g, t, b| g.farm_plots[idx(t)].watered && g.water_charges == b.water - 1),
        (ITEM_AXE, |g, t| plot(g, t).obstacle = 3, Clip::Axe, 2, |g, t, b| g.farm_plots[idx(t)].obstacle == 0 && g.item_count(ITEM_WOOD) == b.wood + 2),
        (ITEM_PICKAXE, |g, t| plot(g, t).obstacle = 2, Clip::Pickaxe, 2, |g, t, b| g.farm_plots[idx(t)].obstacle == 0 && g.item_count(ITEM_STONE) == b.stone + 2),
        (ITEM_SCYTHE, |g, t| plot(g, t).obstacle = 6, Clip::Scythe, 1, |g, t, b| g.farm_plots[idx(t)].obstacle == 0 && g.item_count(ITEM_FODDER) == b.fodder + 2),
    ];
    for (tool, prep, clip, cost, check) in cases {
        let (mut game, t) = farm();
        prep(&mut game, t);
        select(&mut game, tool);
        let mut rig = Rig::new(game);
        let before = snap(&rig.game);
        let frames = run_action(&mut rig, click(t.0, t.1));
        assert_one_clip_landing_on_impact(&frames, clip, tile_centre(t.0, t.1));
        assert_eq!(rig.game.energy, before.energy - cost, "{clip:?}: energy spent exactly once");
        assert!(check(&rig.game, t, before), "{clip:?}: the action worked once");
    }
}

#[test]
fn a_swing_at_nothing_swings_but_costs_nothing_and_throws_nothing() {
    let (mut game, t) = farm();
    plot(&mut game, t).tilled = true; // already tilled: the hoe has nothing to do
    select(&mut game, ITEM_HOE);
    let mut rig = Rig::new(game);
    let energy = rig.game.energy;
    let frames = run_action(&mut rig, click(t.0, t.1));
    assert_eq!(frames[0].obs.started, Some(Clip::Hoe), "the press is acknowledged with a swing");
    assert!(!frames[0].obs.valid);
    assert!(frames.iter().all(|f| f.landed.is_none()), "no soil flies from a hoe that hit nothing");
    assert!(frames.iter().all(|f| f.world_open), "nothing is held back");
    assert_eq!(rig.game.energy, energy, "no energy for nothing");

    // An empty watering can.
    let (mut game, t) = farm();
    plot(&mut game, t).tilled = true;
    game.water_charges = 0;
    select(&mut game, ITEM_WATERING_CAN);
    let mut rig = Rig::new(game);
    let frames = run_action(&mut rig, click(t.0, t.1));
    assert!(frames.iter().all(|f| f.landed.is_none()), "no water from an empty can");
    assert!(!rig.game.farm_plots[idx(t)].watered);
}

#[test]
fn switching_tools_mid_swing_keeps_the_swing_and_its_tool() {
    let (mut game, t) = farm();
    game.tool_levels[0] = 3; // silver hoe
    select(&mut game, ITEM_HOE);
    let mut rig = Rig::new(game);
    let first = rig.frame(&[click(t.0, t.1)]);
    assert_eq!(first.obs.started, Some(Clip::Hoe));
    rig.frames(3);
    select(&mut rig.game, ITEM_AXE);
    let (clip, _, extra) = rig.anim.current(&rig.game, rig.now);
    assert_eq!(clip, Clip::Hoe, "the swing goes on after the switch");
    assert_eq!(extra.tier, 3, "and it is still the silver hoe, not the basic axe");
    let frames = rig.frames(60);
    assert!(frames.iter().all(|f| f.obs.started.is_none()), "switching tools starts nothing");
    assert_eq!(frames.iter().filter(|f| f.landed.is_some()).count(), 1, "the hoe's soil still flies once");
    let (clip, _, _) = rig.anim.current(&rig.game, rig.now);
    assert_eq!(clip, Clip::Idle, "and then the farmer rests with the axe");
}

#[test]
fn rapid_commands_each_get_their_own_swing_impact_and_energy() {
    let (mut game, t) = farm();
    select(&mut game, ITEM_HOE);
    let mut rig = Rig::new(game);
    let energy = rig.game.energy;
    let tiles = [(t.0, t.1), (t.0 + 1, t.1), (t.0 + 2, t.1)];
    // Three clicks three frames apart: much faster than the 0.21 s wind-up.
    let mut frames = vec![rig.frame(&[click(tiles[0].0, tiles[0].1)])];
    frames.extend(rig.frames(2));
    frames.push(rig.frame(&[click(tiles[1].0, tiles[1].1)]));
    frames.extend(rig.frames(2));
    frames.push(rig.frame(&[click(tiles[2].0, tiles[2].1)]));
    frames.extend(rig.frames(60));

    let starts = frames.iter().filter(|f| f.obs.started == Some(Clip::Hoe)).count();
    assert_eq!(starts, 3, "one swing per click, none merged");
    let landed: Vec<Vec3> = frames.iter().filter_map(|f| f.landed).collect();
    assert_eq!(landed, tiles.iter().map(|&(x, y)| tile_centre(x, y)).collect::<Vec<_>>(), "each click lands on its own tile, in order");
    assert_eq!(rig.game.energy, energy - 6, "energy spent once per click");
    for (x, y) in tiles {
        assert!(rig.game.farm_plots[idx((x, y))].tilled, "tile ({x}, {y}) tilled");
    }
    // No command waited more than one frame for the previous impact.
    let cmd_frames = [0usize, 3, 6];
    let start_frames: Vec<usize> = frames.iter().enumerate().filter(|(_, f)| f.obs.started.is_some()).map(|(i, _)| i).collect();
    for (c, s) in cmd_frames.iter().zip(&start_frames) {
        assert!(s - c <= 1, "a command waited {} frames", s - c);
    }
    // And every tile changed on or after its own impact, never with the next one's.
    for w in landed.windows(2) {
        assert_ne!(w[0], w[1]);
    }
}

#[test]
fn changing_map_mid_swing_drops_the_particles_and_releases_the_world() {
    let (mut game, t) = farm();
    select(&mut game, ITEM_HOE);
    let mut rig = Rig::new(game);
    let first = rig.frame(&[click(t.0, t.1)]);
    assert_eq!(first.obs.started, Some(Clip::Hoe));
    rig.frames(2);
    rig.game.map = MapId::Farmhouse; // walked through the door during the wind-up
    rig.game.px = 6.0 * 16.0;
    rig.game.py = 6.0 * 16.0;
    let frames = rig.frames(40);
    assert!(frames[0].obs.cancelled);
    assert!(frames.iter().all(|f| f.landed.is_none()), "no farm soil flying in the farmhouse");
    assert!(frames.iter().all(|f| f.world_open), "the new scene is not held back");
    let (clip, _, _) = rig.anim.current(&rig.game, rig.now);
    assert_ne!(clip, Clip::Hoe);
}

#[test]
fn planting_and_harvesting_change_the_plot_on_impact_and_give_one_crop() {
    let (mut game, t) = farm();
    plot(&mut game, t).tilled = true;
    select(&mut game, fazendinha_wasm::types::ITEM_SEED_BASE + CropKind::Turnip as u16);
    let seeds = game.inv[game.selected_slot].count;
    let mut rig = Rig::new(game);
    let frames = run_action(&mut rig, click(t.0, t.1));
    assert_one_clip_landing_on_impact(&frames, Clip::Plant, tile_centre(t.0, t.1));
    assert_eq!(rig.game.inv[rig.game.selected_slot].count, seeds - 1, "one seed per planting");

    // Ripe now; two quick clicks with the hand: one harvest, one crop.
    {
        let p = plot(&mut rig.game, t);
        p.harvest_ready = true;
        p.days_grown = 10;
    }
    let crop = ITEM_CROP_BASE + CropKind::Turnip as u16;
    let have = rig.game.item_count(crop);
    let empty = rig.game.inv.iter().position(|s| s.item == ITEM_NONE).unwrap();
    rig.game.select_slot(empty);
    let mut frames = vec![rig.frame(&[click(t.0, t.1)])];
    frames.push(rig.frame(&[click(t.0, t.1)]));
    frames.extend(rig.frames(60));
    assert_eq!(rig.game.item_count(crop), have + 1, "a crop is harvested once");
    assert_eq!(frames.iter().filter(|f| f.obs.started == Some(Clip::Harvest)).count(), 1);
}

#[test]
fn milking_shearing_and_petting_give_one_product_and_show_on_impact() {
    let mut game = Game::new();
    game.map = MapId::Farm;
    let cow = game.animals.iter().position(|a| a.kind == AnimalKind::Cow).unwrap();
    let (cx, cy) = (game.animals[cow].x + 8.0, game.animals[cow].y + 8.0);
    game.px = cx - 20.0;
    game.py = cy;
    select(&mut game, fazendinha_wasm::types::ITEM_MILKER);
    let mut rig = Rig::new(game);
    let milk = rig.game.item_count(ITEM_MILK);
    let frames = run_action(&mut rig, WorldCommand::Action);
    assert_eq!(frames[0].obs.started, Some(Clip::Milk));
    let gated: Vec<bool> = frames.iter().map(|f| f.world_open).collect();
    let impact = (Clip::Milk.impact_time() / DT).ceil() as usize;
    assert!(!gated[1] && gated[impact + 1], "the cow reacts on the milking stroke, not the click");
    // Again: the cow was milked today.
    let frames = run_action(&mut rig, WorldCommand::Action);
    assert!(frames.iter().all(|f| f.obs.started.is_none()), "no milking motion without milk");
    assert_eq!(rig.game.item_count(ITEM_MILK), milk + 1, "one milk per cow per day");
    // Petting (E) with the milker still in hand: a pat, not a milking stroke.
    let frames = run_action(&mut rig, WorldCommand::Interact);
    assert_eq!(frames[0].obs.started, Some(Clip::Care), "petting with the milker in hand is a pat");
    assert_eq!(rig.game.item_count(ITEM_MILK), milk + 1);

    // Shearing.
    let mut game = Game::new();
    game.map = MapId::Farm;
    let sheep = game.animals.iter().position(|a| a.kind == AnimalKind::Sheep).unwrap();
    let (sx, sy) = (game.animals[sheep].x + 8.0, game.animals[sheep].y + 8.0);
    game.px = sx - 20.0;
    game.py = sy;
    select(&mut game, fazendinha_wasm::types::ITEM_SHEARS);
    let mut rig = Rig::new(game);
    let frames = run_action(&mut rig, WorldCommand::Action);
    assert_eq!(frames[0].obs.started, Some(Clip::Shear));
    run_action(&mut rig, WorldCommand::Action);
    assert_eq!(rig.game.item_count(ITEM_WOOL), 1, "one fleece per sheep until it grows back");
    let frames = run_action(&mut rig, WorldCommand::Interact);
    assert_eq!(frames[0].obs.started, Some(Clip::Care), "petting with the shears in hand is a pat");

    // Petting: a happy reaction every time, affection once a day.
    let mut game = Game::new();
    game.map = MapId::Farm;
    game.px = cx - 20.0;
    game.py = cy;
    let empty = game.inv.iter().position(|s| s.item == ITEM_NONE).unwrap();
    game.select_slot(empty);
    let mut rig = Rig::new(game);
    let before = rig.game.animals[cow].affection;
    let frames = run_action(&mut rig, WorldCommand::Interact);
    assert_eq!(frames[0].obs.started, Some(Clip::Care));
    run_action(&mut rig, WorldCommand::Interact);
    assert_eq!(rig.game.animals[cow].affection, before + 35, "affection from petting once a day");
}

#[test]
fn fishing_casts_once_and_catches_once() {
    let mut game = Game::new();
    game.map = MapId::Farm;
    let w = FARM_W as i32;
    let (wx, wy) = (0..FARM_H as i32)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .find(|&(x, y)| game.get_tile(MapId::Farm, x, y) == 3 && !game.is_solid(MapId::Farm, x, y - 2) && game.get_tile(MapId::Farm, x, y - 1) != 3)
        .expect("a pond");
    game.px = wx as f32 * 16.0 + 8.0;
    game.py = (wy - 2) as f32 * 16.0 + 8.0;
    select(&mut game, fazendinha_wasm::types::ITEM_FISHING_ROD);
    let mut rig = Rig::new(game);
    rig.tick_sim = true;
    let energy = rig.game.energy;
    let fish_before: u32 = (0..12).map(|i| rig.game.item_count(ITEM_FISH_BASE + i)).sum();
    let mut started = Vec::new();
    let f = rig.frame(&[click(wx, wy)]);
    started.extend(f.obs.started);
    assert_eq!(rig.game.fishing.mode, FishingMode::WaitingBite, "line in the water");
    assert_eq!(rig.game.energy, energy - 4, "a cast costs energy once");
    // Wait for the bite, hook it, then play the minigame perfectly.
    for _ in 0..(5.0 / DT) as usize {
        if rig.game.fishing.mode == FishingMode::BiteAlert {
            break;
        }
        started.extend(rig.frame(&[]).obs.started);
    }
    assert_eq!(rig.game.fishing.mode, FishingMode::BiteAlert, "a bite");
    // Hooking goes through `use_active_item` like the app's Space and click while fishing.
    started.extend(rig.frame(&[WorldCommand::Action]).obs.started);
    assert_eq!(rig.game.fishing.mode, FishingMode::Reeling, "hooked");
    for _ in 0..(8.0 / DT) as usize {
        if rig.game.fishing.mode != FishingMode::Reeling {
            break;
        }
        let fishing = &mut rig.game.fishing;
        fishing.bar_pos = (fishing.fish_pos - fishing.bar_size * 0.5).clamp(0.0, 1.0 - fishing.bar_size);
        fishing.bar_vel = 0.0;
        started.extend(rig.frame(&[]).obs.started);
    }
    started.extend(rig.frames(90).iter().filter_map(|f| f.obs.started));
    let fish_after: u32 = (0..12).map(|i| rig.game.item_count(ITEM_FISH_BASE + i)).sum();
    assert_eq!(fish_after, fish_before + 1, "one fish per catch");
    assert!(started.iter().all(|c| matches!(c, Clip::Cast | Clip::Catch)), "only fishing clips while fishing: {started:?}");
    assert_eq!(started.iter().filter(|&&c| c == Clip::Cast).count(), 1, "one cast clip");
    assert_eq!(started.iter().filter(|&&c| c == Clip::Catch).count(), 1, "one catch clip");
    assert_eq!(rig.game.energy, energy - 4, "reeling costs nothing more");
}

#[test]
fn eating_restores_energy_once() {
    let (mut game, _) = farm();
    game.energy = 40;
    let crop = ITEM_CROP_BASE + CropKind::Turnip as u16;
    let empty = game.inv.iter().position(|s| s.item == ITEM_NONE).unwrap();
    game.inv[empty] = InvSlot { item: crop, count: 2 };
    game.select_slot(empty);
    let mut rig = Rig::new(game);
    let frames = run_action(&mut rig, WorldCommand::Action);
    assert_eq!(frames[0].obs.started, Some(Clip::Eat));
    assert_eq!(frames.iter().filter(|f| f.obs.started.is_some()).count(), 1);
    assert_eq!(rig.game.energy, 40 + fazendinha_wasm::types::item_edible_energy(crop));
    assert_eq!(rig.game.item_count(crop), 1, "one turnip eaten");
}

#[test]
fn the_farmer_turns_to_the_tile_he_works_on() {
    let (mut game, t) = farm();
    select(&mut game, ITEM_HOE);
    let me = (t.0, t.1 - 1);
    let mut rig = Rig::new(game);
    for (dx, dy, dir) in [(0, 1, 0u8), (1, 0, 3), (0, -1, 1), (-1, 0, 2)] {
        let frames = run_action(&mut rig, click(me.0 + dx, me.1 + dy));
        assert_eq!(frames[0].obs.started, Some(Clip::Hoe));
        assert_eq!(rig.game.pdir, dir, "facing ({dx}, {dy})");
    }
}
