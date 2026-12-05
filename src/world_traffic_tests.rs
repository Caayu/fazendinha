//! Shared-space scenarios: animals and villagers in doorways, gates and narrow passages.
//!
//! Every scenario runs the real `Game::tick` at a fixed 60 Hz with held movement keys (the same
//! path as the keyboard and the touch joystick) and checks, on every tick:
//! * nobody moves faster than walking/yielding speed (no teleports, no position snaps);
//! * no animal or villager stands inside a wall, fence or other solid tile;
//! * the player never overlaps an animal or a villager.

use super::*;
use crate::traffic::{keep_clear_at, ZONES};

const DT: f32 = 1.0 / 60.0;
const UP: u32 = 1;
const DOWN: u32 = 2;
const RIGHT: u32 = 8;

/// The fastest any animal may move in one tick (yielding chicken) plus float slack.
const ANIMAL_MAX_STEP: f32 = 34.0 * DT + 1e-3;
/// The fastest any villager may move in one tick (yielding) plus float slack.
const NPC_MAX_STEP: f32 = 30.0 * DT + 1e-3;

fn template(game: &Game, kind: AnimalKind) -> Animal {
    game.animals.iter().find(|a| a.kind == kind).expect("starting animal of each kind").clone()
}

/// A game with only the given animals, parked (they would never move on their own) at the given
/// centres in tile units.
fn scene(map: MapId, player: (f32, f32), animals: &[(AnimalKind, MapId, f32, f32)]) -> Game {
    let mut game = Game::new();
    let list = animals
        .iter()
        .map(|&(kind, amap, cx, cy)| {
            let mut a = template(&game, kind);
            a.map = amap;
            a.x = cx * 16.0 - 8.0;
            a.y = cy * 16.0 - 8.0;
            a.vx = 0.0;
            a.vy = 0.0;
            a.move_timer = 1.0e6;
            a
        })
        .collect();
    game.animals = list;
    game.map = map;
    game.px = player.0 * 16.0;
    game.py = player.1 * 16.0;
    game
}

fn park_villager(game: &mut Game, id: usize, at: (f32, f32), route_step: u8) {
    let route = Game::npc_town_route(id);
    let n = &mut game.npcs[id];
    n.map = MapId::Town;
    n.x = at.0 * 16.0;
    n.y = at.1 * 16.0;
    n.route_step = route_step;
    n.target_x = route[route_step as usize].0 * 16.0;
    n.target_y = route[route_step as usize].1 * 16.0;
    n.wait_timer = 0.0;
}

fn overlaps(a: (f32, f32), b: (f32, f32), half: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < half.0 - 0.01 && (a.1 - b.1).abs() < half.1 - 0.01
}

fn corners_solid(game: &Game, map: MapId, c: (f32, f32), r: f32) -> bool {
    [(c.0 - r, c.1 - r), (c.0 + r, c.1 - r), (c.0 - r, c.1 + r), (c.0 + r, c.1 + r)]
        .iter()
        .any(|&(x, y)| game.is_solid(map, x.floor() as i32 >> 4, y.floor() as i32 >> 4))
}

/// One tick plus the invariants above.
fn step(game: &mut Game, mask: u32) {
    let animals_before: Vec<(MapId, f32, f32)> = game.animals.iter().map(|a| (a.map, a.x, a.y)).collect();
    let npcs_before: Vec<(MapId, f32, f32)> = game.npcs.iter().map(|n| (n.map, n.x, n.y)).collect();
    game.input_mask = mask as _;
    game.tick(DT);
    for (i, a) in game.animals.iter().enumerate() {
        let (m, x, y) = animals_before[i];
        if m == a.map {
            let d = ((a.x - x).powi(2) + (a.y - y).powi(2)).sqrt();
            assert!(d <= ANIMAL_MAX_STEP, "animal {i} jumped {d:.2}px in one tick");
        }
        let c = (a.x + 8.0, a.y + 8.0);
        assert!(!corners_solid(game, a.map, c, Game::animal_radius(a.kind)), "animal {i} inside a solid at {c:?}");
        if a.map == game.map {
            let body = Game::animal_body(a.kind);
            assert!(!overlaps(c, (game.px, game.py), (body.0 + 7.0, body.1 + 6.0)), "player overlaps animal {i}");
        }
    }
    for i in 0..ROMANCE_COUNT {
        let n = &game.npcs[i];
        let (m, x, y) = npcs_before[i];
        if m == n.map && n.map == MapId::Town {
            let d = ((n.x - x).powi(2) + (n.y - y).powi(2)).sqrt();
            assert!(d <= NPC_MAX_STEP, "villager {i} jumped {d:.2}px in one tick");
            assert!(!corners_solid(game, MapId::Town, (n.x, n.y), 6.0), "villager {i} inside a solid");
            if game.map == MapId::Town {
                assert!(!overlaps((n.x, n.y), (game.px, game.py), (14.0, 12.0)), "player overlaps villager {i}");
            }
        }
    }
}

/// Holds `mask` until `done` or `secs` run out; returns the seconds it took.
fn hold_until(game: &mut Game, mask: u32, secs: f32, done: impl Fn(&Game) -> bool) -> Option<f32> {
    let ticks = (secs / DT).round() as u32;
    for t in 0..ticks {
        step(game, mask);
        if done(game) {
            return Some((t + 1) as f32 * DT);
        }
    }
    None
}

#[test]
fn chicken_parked_in_front_of_the_coop_lets_the_player_in() {
    // Just outside the keep-clear strip, standing still for good: only yielding can clear it.
    let mut game = scene(MapId::Farm, (36.5, 10.6), &[(AnimalKind::Chicken, MapId::Farm, 36.5, 8.7)]);
    let t = hold_until(&mut game, UP, 3.0, |g| g.map == MapId::Coop);
    assert!(t.is_some(), "the chicken kept the player out; player at ({:.1}, {:.1})", game.px / 16.0, game.py / 16.0);
    // Free walking takes ~0.8 s; stepping aside should cost well under a second more.
    assert!(t.unwrap() < 1.8, "took {:.2}s", t.unwrap());
}

#[test]
fn cow_and_sheep_parked_in_front_of_the_barn_let_the_player_in() {
    let mut game = scene(
        MapId::Farm,
        (30.5, 11.0),
        &[(AnimalKind::Cow, MapId::Farm, 30.5, 8.9), (AnimalKind::Sheep, MapId::Farm, 31.8, 8.9)],
    );
    let t = hold_until(&mut game, UP, 4.0, |g| g.map == MapId::Barn);
    assert!(t.is_some(), "blocked at ({:.1}, {:.1})", game.px / 16.0, game.py / 16.0);
    assert!(t.unwrap() < 2.5, "took {:.2}s", t.unwrap());
}

#[test]
fn a_cow_boxed_in_by_resting_animals_passes_the_push_on() {
    // The recorded scene that jammed: the cow in front of the player has a resting cow on one
    // side and a resting sheep on the other (both overlapping it a little), so it cannot step
    // aside. It asks the animal in its way to make room instead of pushing the same blocked side
    // for ever (chained yield).
    let mut game = scene(
        MapId::Farm,
        (30.5, 11.2),
        &[(AnimalKind::Cow, MapId::Farm, 31.0, 9.5), (AnimalKind::Cow, MapId::Farm, 30.5, 8.9), (AnimalKind::Sheep, MapId::Farm, 31.8, 8.9)],
    );
    let t = hold_until(&mut game, UP, 6.0, |g| g.map == MapId::Barn);
    assert!(t.is_some(), "jammed at ({:.1}, {:.1})", game.px / 16.0, game.py / 16.0);
    assert!(t.unwrap() < 4.5, "took {:.2}s", t.unwrap());
}

#[test]
fn a_hen_boxed_in_by_resting_hens_in_front_of_the_coop_passes_the_push_on() {
    // Same jam in front of the coop: resting hens on both sides of the one the player walks into
    // (level with it, the wall is right above them) and one more in the doorway behind it.
    let mut game = scene(
        MapId::Farm,
        (36.5, 10.8),
        &[
            (AnimalKind::Chicken, MapId::Farm, 36.5, 9.4),
            (AnimalKind::Chicken, MapId::Farm, 35.8, 9.4),
            (AnimalKind::Chicken, MapId::Farm, 37.2, 9.4),
            (AnimalKind::Chicken, MapId::Farm, 36.5, 8.6),
        ],
    );
    let t = hold_until(&mut game, UP, 6.0, |g| g.map == MapId::Coop);
    assert!(t.is_some(), "jammed at ({:.1}, {:.1})", game.px / 16.0, game.py / 16.0);
    assert!(t.unwrap() < 4.0, "took {:.2}s", t.unwrap());
}

#[test]
fn animal_standing_in_a_doorway_walks_out_by_itself() {
    // Inside the strip in front of each door and inside the pasture gate, nobody around.
    for (kind, cx, cy) in [(AnimalKind::Chicken, 36.5, 7.8), (AnimalKind::Cow, 30.5, 7.9), (AnimalKind::Sheep, 28.5, 12.3)] {
        let mut game = scene(MapId::Farm, (20.0, 16.0), &[(kind, MapId::Farm, cx, cy)]);
        let out = hold_until(&mut game, 0, 3.0, |g| {
            let a = &g.animals[0];
            keep_clear_at(MapId::Farm, a.x + 8.0, a.y + 8.0).is_none()
        });
        assert!(out.is_some(), "{kind:?} stayed in the doorway");
        // ...and does not wander back in.
        for _ in 0..(20.0 / DT) as u32 {
            step(&mut game, 0);
            let a = &game.animals[0];
            assert!(keep_clear_at(MapId::Farm, a.x + 8.0, a.y + 8.0).is_none(), "{kind:?} wandered back into a doorway");
        }
    }
}

#[test]
fn player_leaves_the_coop_through_a_crowd_of_chickens_and_walks_away() {
    let mut game = scene(
        MapId::Coop,
        (8.0, 6.0),
        &[
            (AnimalKind::Chicken, MapId::Coop, 8.0, 8.2),
            (AnimalKind::Chicken, MapId::Coop, 7.2, 7.4),
            (AnimalKind::Chicken, MapId::Coop, 8.9, 7.4),
            // And one more right outside the door.
            (AnimalKind::Chicken, MapId::Farm, 36.5, 8.8),
        ],
    );
    let t = hold_until(&mut game, DOWN, 4.0, |g| g.map == MapId::Farm);
    assert!(t.is_some(), "stuck inside the coop at ({:.1}, {:.1})", game.px / 16.0, game.py / 16.0);
    let t2 = hold_until(&mut game, DOWN, 3.0, |g| g.py >= 10.0 * 16.0);
    assert!(t2.is_some(), "stuck outside the coop door at ({:.1}, {:.1})", game.px / 16.0, game.py / 16.0);
}

#[test]
fn player_leaves_the_barn_past_cows_near_the_exit() {
    let mut game = scene(
        MapId::Barn,
        (8.0, 5.5),
        &[(AnimalKind::Cow, MapId::Barn, 8.0, 8.0), (AnimalKind::Sheep, MapId::Barn, 6.8, 7.0)],
    );
    let t = hold_until(&mut game, DOWN, 4.0, |g| g.map == MapId::Farm);
    assert!(t.is_some(), "stuck inside the barn at ({:.1}, {:.1})", game.px / 16.0, game.py / 16.0);
}

#[test]
fn villager_walking_into_a_shop_door_lets_the_player_out() {
    // The player has just left the general store; Karen is walking up to its door.
    let mut game = scene(MapId::Town, (10.5, 9.6), &[]);
    park_villager(&mut game, NPC_KAREN, (10.5, 10.6), 3);
    let t = hold_until(&mut game, DOWN, 3.0, |g| g.py >= 12.0 * 16.0);
    assert!(t.is_some(), "Karen kept the player at the door; player ({:.1}, {:.1}) Karen ({:.1}, {:.1})",
        game.px / 16.0, game.py / 16.0, game.npcs[NPC_KAREN].x / 16.0, game.npcs[NPC_KAREN].y / 16.0);
    // Karen does not stop at the door either: within a few seconds she is out of the doorway.
    let clear = hold_until(&mut game, 0, 4.0, |g| keep_clear_at(MapId::Town, g.npcs[NPC_KAREN].x, g.npcs[NPC_KAREN].y).is_none());
    assert!(clear.is_some(), "Karen lingered at the door");
}

#[test]
fn villager_coming_the_other_way_on_the_bridge_lets_the_player_cross() {
    let mut game = scene(MapId::Town, (37.0, 14.5), &[]);
    park_villager(&mut game, NPC_CLIFF, (40.0, 14.5), 1);
    let t = hold_until(&mut game, RIGHT, 4.0, |g| g.px >= 43.0 * 16.0);
    assert!(t.is_some(), "Cliff blocked the bridge; player ({:.1}, {:.1}) Cliff ({:.1}, {:.1})",
        game.px / 16.0, game.py / 16.0, game.npcs[NPC_CLIFF].x / 16.0, game.npcs[NPC_CLIFF].y / 16.0);
}

#[test]
fn player_walks_through_the_pasture_gate_past_a_cow() {
    let mut game = scene(MapId::Farm, (28.5, 15.5), &[(AnimalKind::Cow, MapId::Farm, 28.5, 11.3)]);
    let t = hold_until(&mut game, UP, 4.0, |g| g.py <= 9.5 * 16.0);
    assert!(t.is_some(), "blocked at the gate at ({:.1}, {:.1})", game.px / 16.0, game.py / 16.0);
}

#[test]
fn herds_left_alone_never_linger_in_doorways() {
    let mut game = Game::new();
    let cow = template(&game, AnimalKind::Cow);
    let chicken = template(&game, AnimalKind::Chicken);
    let sheep = template(&game, AnimalKind::Sheep);
    let mut herd = vec![cow.clone(), cow, chicken.clone(), chicken.clone(), sheep.clone(), sheep];
    // A barn and a coop full too.
    for (k, base) in [chicken.clone(), chicken].into_iter().enumerate() {
        let mut a = base;
        a.map = MapId::Coop;
        a.x = (5.0 + k as f32 * 3.0) * 16.0;
        a.y = 7.5 * 16.0;
        herd.push(a);
    }
    for (i, a) in herd.iter_mut().enumerate().take(6) {
        a.map = MapId::Farm;
        a.x = (28.5 + ((i * 3) % 10) as f32) * 16.0;
        a.y = (8.0 + (i % 4) as f32) * 16.0;
    }
    game.animals = herd;
    game.map = MapId::Town; // the player is away
    game.px = 20.0 * 16.0;
    game.py = 16.0 * 16.0;
    let mut inside = vec![0.0f32; game.animals.len()];
    let mut worst = 0.0f32;
    for _ in 0..(60.0 / DT) as u32 {
        step(&mut game, 0);
        for (i, a) in game.animals.iter().enumerate() {
            if keep_clear_at(a.map, a.x + 8.0, a.y + 8.0).is_some() {
                inside[i] += DT;
                worst = worst.max(inside[i]);
            } else {
                inside[i] = 0.0;
            }
        }
    }
    assert!(worst < 1.5, "an animal stood in a doorway for {worst:.2}s");
    assert!(ZONES.iter().any(|z| z.map == MapId::Coop));
}

#[test]
fn shared_space_is_deterministic_and_ignores_the_frame_counter() {
    fn run(tick_offset: u32) -> Vec<(u32, u32)> {
        let mut game = Game::new();
        game.tick_count = tick_offset;
        game.map = MapId::Farm;
        game.px = 33.0 * 16.0;
        game.py = 10.0 * 16.0;
        // Walk around the pasture bumping into whatever is there.
        let script = [(UP, 1.0), (RIGHT, 1.2), (DOWN, 1.5), (UP | RIGHT, 0.8), (0, 4.0), (DOWN | 4, 1.0), (0, 6.0)];
        for (mask, secs) in script {
            for _ in 0..(secs / DT) as u32 {
                step(&mut game, mask);
            }
        }
        let mut out: Vec<(u32, u32)> = game.animals.iter().map(|a| (a.x.to_bits(), a.y.to_bits())).collect();
        out.extend(game.npcs.iter().map(|n| (n.x.to_bits(), n.y.to_bits())));
        out.push((game.px.to_bits(), game.py.to_bits()));
        out
    }
    let a = run(0);
    assert_eq!(a, run(0), "same inputs, same paths");
    assert_eq!(a, run(987_654), "paths must not depend on the frame counter");
}
