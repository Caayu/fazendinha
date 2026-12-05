//! Shared-space rules for the player, farm animals and villagers ("traffic").
//!
//! * **Keep-clear zones**: the ground in front of doors, the pasture gate, map exits and the town
//!   bridge. Animals never choose to wander into one and walk out of it if they find themselves
//!   inside; villagers walk through without stopping (no waiting at a waypoint, no pausing to
//!   greet the player).
//! * **Yielding**: when the player walks into an animal or a villager, the one in the way steps
//!   aside — it *walks* sideways for a moment (never jumps) and then resumes what it was doing.
//!   Nobody is ever pushed through a wall, a fence or another character.
//! * **Determinism**: each animal draws its wander decisions from its own counter (not from the
//!   frame counter), so the same inputs and time steps always give the same paths.
//!
//! Collisions themselves are unchanged (`Game::actor_blocker`). This module only decides where
//! characters *want* to go; it is the seed of the future Animal Life and Living Village systems.

use crate::types::MapId;

/// How long a character keeps stepping aside after the player bumped into it.
pub const YIELD_SECS: f32 = 0.6;
/// Walking speeds while yielding or leaving a keep-clear zone (sim pixels per second).
pub const YIELD_SPEED_SMALL: f32 = 34.0;
pub const YIELD_SPEED_LARGE: f32 = 24.0;
pub const YIELD_SPEED_VILLAGER: f32 = 30.0;

/// A rectangle in tile units with the direction an animal should walk to leave it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    pub map: MapId,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// Unit direction (sim axes: +y is south) towards open ground for animals.
    pub leave: (f32, f32),
}

impl Zone {
    const fn new(map: MapId, x0: f32, y0: f32, x1: f32, y1: f32, leave: (f32, f32)) -> Self {
        Self { map, x0, y0, x1, y1, leave }
    }

    /// Whether a point in sim pixels lies inside.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let (tx, ty) = (x / 16.0, y / 16.0);
        tx >= self.x0 && tx <= self.x1 && ty >= self.y0 && ty <= self.y1
    }
}

const SOUTH: (f32, f32) = (0.0, 1.0);
const NORTH: (f32, f32) = (0.0, -1.0);
const NONE: (f32, f32) = (0.0, 0.0);

/// Every keep-clear zone of the world.
pub const ZONES: [Zone; 13] = [
    // Farm: the strip in front of the barn and coop doors and the pasture's south gate.
    Zone::new(MapId::Farm, 29.0, 5.6, 32.0, 8.4, SOUTH),
    Zone::new(MapId::Farm, 35.0, 5.6, 38.0, 8.4, SOUTH),
    Zone::new(MapId::Farm, 26.6, 11.6, 30.4, 14.0, NORTH),
    // Barn and coop: the floor inside the exit (the player arrives at 8.0, 9.2).
    Zone::new(MapId::Barn, 5.8, 8.4, 10.2, 10.8, NORTH),
    Zone::new(MapId::Coop, 5.8, 8.4, 10.2, 10.8, NORTH),
    // Town: the four shop doors (players leave a shop at x.5, y+1.6), both road exits and the bridge.
    Zone::new(MapId::Town, 9.0, 8.6, 12.0, 10.8, NONE),
    Zone::new(MapId::Town, 30.0, 8.6, 33.0, 10.8, NONE),
    Zone::new(MapId::Town, 9.0, 25.6, 12.0, 27.8, NONE),
    Zone::new(MapId::Town, 29.0, 25.6, 32.0, 27.8, NONE),
    Zone::new(MapId::Town, -0.5, 13.6, 2.6, 18.4, NONE),
    Zone::new(MapId::Town, 45.4, 13.6, 48.5, 18.4, NONE),
    Zone::new(MapId::Town, 38.6, 13.6, 42.4, 18.4, NONE),
    // Farm east exit to town.
    Zone::new(MapId::Farm, 41.4, 13.6, 44.5, 18.4, NONE),
];

/// The keep-clear zone containing a point (sim pixels), if any.
pub fn keep_clear_at(map: MapId, x: f32, y: f32) -> Option<&'static Zone> {
    ZONES.iter().find(|z| z.map == map && z.contains(x, y))
}

/// What stopped a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocker {
    Solid,
    Player,
    Npc(usize),
    Animal(usize),
}

/// A short sideways walk.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Yield {
    pub timer: f32,
    pub vx: f32,
    pub vy: f32,
}

/// Runtime traffic state. Not saved: it only lasts a few seconds at a time.
#[derive(Clone, Debug, Default)]
pub struct Traffic {
    /// Per-animal decision counter for the deterministic wander.
    pub animal_decisions: Vec<u32>,
    pub animal_yield: Vec<Yield>,
    pub npc_yield: Vec<Yield>,
    /// The character that stopped the player's step this tick, and the direction pushed.
    pub player_bump: Option<(Blocker, f32, f32)>,
    /// Chained yield: an animal that had to step aside but was boxed in by this one asks it to
    /// make room (push direction, and the asking animal's centre).
    pub animal_push: Vec<Option<(f32, f32, f32, f32)>>,
}

impl Traffic {
    /// Keeps the per-character tables as long as the character lists.
    pub fn fit(&mut self, animals: usize, npcs: usize) {
        self.animal_decisions.resize(animals, 0);
        self.animal_yield.resize(animals, Yield::default());
        self.animal_push.resize(animals, None);
        self.npc_yield.resize(npcs, Yield::default());
    }

    /// Next wander decision of animal `i` (a well-mixed 32-bit value).
    pub fn next_decision(&mut self, i: usize) -> u32 {
        let n = self.animal_decisions[i];
        self.animal_decisions[i] = n.wrapping_add(1);
        mix(i as u32 ^ 0x9E37_79B9, n)
    }
}

/// 32-bit integer hash of two values (splitmix-style finaliser).
pub fn mix(a: u32, b: u32) -> u32 {
    let mut h = a.wrapping_mul(0x85EB_CA6B) ^ b.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}

/// The two sideways directions to a push `(px, py)`, the one leading away from the pusher first.
/// `rel` is the yielding character's position relative to whoever pushed it.
pub fn sidesteps(push: (f32, f32), rel: (f32, f32)) -> [(f32, f32); 2] {
    let len = (push.0 * push.0 + push.1 * push.1).sqrt().max(1e-6);
    let (px, py) = (push.0 / len, push.1 / len);
    let left = (-py, px);
    let right = (py, -px);
    // Which side of the push line the character is on.
    let side = rel.0 * left.0 + rel.1 * left.1;
    // A little forward motion too, so the character clears the path instead of shuffling in place.
    let blend = |d: (f32, f32)| {
        let v = (d.0 * 0.88 + px * 0.35, d.1 * 0.88 + py * 0.35);
        let l = (v.0 * v.0 + v.1 * v.1).sqrt();
        (v.0 / l, v.1 / l)
    };
    if side >= 0.0 {
        [blend(left), blend(right)]
    } else {
        [blend(right), blend(left)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_are_well_formed() {
        for z in ZONES {
            assert!(z.x0 < z.x1 && z.y0 < z.y1, "{z:?}");
            let l = (z.leave.0 * z.leave.0 + z.leave.1 * z.leave.1).sqrt();
            assert!(l == 0.0 || (l - 1.0).abs() < 1e-5, "{z:?}");
        }
        assert!(keep_clear_at(MapId::Farm, 36.5 * 16.0, 6.5 * 16.0).is_some(), "coop door");
        assert!(keep_clear_at(MapId::Farm, 33.0 * 16.0, 10.0 * 16.0).is_none(), "middle of the pasture");
    }

    #[test]
    fn sidestep_prefers_the_side_the_character_is_already_on() {
        // Player pushes east; the animal is slightly north of the line: it steps north (-y).
        let [first, second] = sidesteps((1.0, 0.0), (10.0, -2.0));
        assert!(first.1 < 0.0 && second.1 > 0.0);
        assert!(first.0 > 0.0, "and a bit forward, away from the player");
    }

    #[test]
    fn decisions_do_not_depend_on_anything_but_the_animal_and_its_counter() {
        let mut a = Traffic::default();
        let mut b = Traffic::default();
        a.fit(3, 0);
        b.fit(3, 0);
        let seq_a: Vec<u32> = (0..8).map(|_| a.next_decision(1)).collect();
        let _ = b.next_decision(0);
        let seq_b: Vec<u32> = (0..8).map(|_| b.next_decision(1)).collect();
        assert_eq!(seq_a, seq_b);
        assert_ne!(seq_a[0], seq_a[1]);
    }
}
