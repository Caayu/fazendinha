//! Animation clips for the layered humanoid.
//!
//! Every clip is a continuous function of a normalised time `u` (0..1, or a loop phase) that
//! returns a [`Pose`]; a short frame table samples it at hand-picked moments with hand-picked
//! holds, the way pixel animators time key poses: a long anticipation, a one-frame smear, a held
//! impact and an eased recovery. The renderer caches each sampled frame, so the cost is paid once.

use bevy::math::Vec3;

use super::humanoid::{Eyes, Mouth, Pose, ToolKind, ToolPose};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clip {
    Idle,
    Walk,
    Hoe,
    Axe,
    Pickaxe,
    Scythe,
    Water,
    Plant,
    Harvest,
    Interact,
    Care,
    Shear,
    Milk,
    Eat,
    Cast,
    FishWait,
    FishBite,
    FishReel,
    Catch,
}

impl Clip {
    #[cfg(test)]
    pub const ALL: [Clip; 19] = [
        Clip::Idle,
        Clip::Walk,
        Clip::Hoe,
        Clip::Axe,
        Clip::Pickaxe,
        Clip::Scythe,
        Clip::Water,
        Clip::Plant,
        Clip::Harvest,
        Clip::Interact,
        Clip::Care,
        Clip::Shear,
        Clip::Milk,
        Clip::Eat,
        Clip::Cast,
        Clip::FishWait,
        Clip::FishBite,
        Clip::FishReel,
        Clip::Catch,
    ];

    /// Loops repeat; one-shots end on their last frame.
    pub fn looping(self) -> bool {
        matches!(self, Clip::Idle | Clip::Walk | Clip::FishWait | Clip::FishBite | Clip::FishReel)
    }

    /// `(u, hold seconds)` of each frame.
    pub fn frames(self) -> &'static [(f32, f32)] {
        match self {
            Clip::Idle => &[(0.0, 0.55), (0.25, 0.55), (0.5, 0.55), (0.75, 0.55)],
            Clip::Walk => &[(0.0, 0.062), (0.125, 0.062), (0.25, 0.062), (0.375, 0.062), (0.5, 0.062), (0.625, 0.062), (0.75, 0.062), (0.875, 0.062)],
            // ready, lift, anticipation hold, smear, IMPACT hold, settle, recover x2
            Clip::Hoe | Clip::Axe | Clip::Pickaxe => &[(0.0, 0.035), (0.15, 0.05), (0.28, 0.09), (0.39, 0.035), (0.48, 0.085), (0.58, 0.06), (0.78, 0.05), (1.0, 0.04)],
            Clip::Scythe => &[(0.0, 0.035), (0.16, 0.05), (0.3, 0.08), (0.41, 0.035), (0.5, 0.07), (0.62, 0.06), (0.8, 0.05), (1.0, 0.04)],
            Clip::Water => &[(0.0, 0.04), (0.15, 0.05), (0.3, 0.06), (0.44, 0.1), (0.6, 0.1), (0.74, 0.08), (0.88, 0.05), (1.0, 0.04)],
            Clip::Plant => &[(0.0, 0.04), (0.18, 0.06), (0.34, 0.08), (0.46, 0.07), (0.58, 0.07), (0.78, 0.06), (1.0, 0.04)],
            Clip::Harvest => &[(0.0, 0.04), (0.16, 0.05), (0.3, 0.08), (0.38, 0.05), (0.47, 0.06), (0.56, 0.16), (0.74, 0.16), (0.88, 0.07), (1.0, 0.05)],
            Clip::Interact => &[(0.0, 0.04), (0.3, 0.06), (0.55, 0.1), (0.8, 0.06), (1.0, 0.04)],
            Clip::Care | Clip::Shear | Clip::Milk => &[(0.0, 0.05), (0.2, 0.07), (0.36, 0.09), (0.52, 0.09), (0.68, 0.09), (0.84, 0.07), (1.0, 0.05)],
            Clip::Eat => &[(0.0, 0.05), (0.2, 0.08), (0.38, 0.12), (0.52, 0.12), (0.66, 0.12), (0.8, 0.1), (1.0, 0.06)],
            Clip::Cast => &[(0.0, 0.04), (0.18, 0.06), (0.34, 0.12), (0.44, 0.035), (0.52, 0.07), (0.7, 0.08), (1.0, 0.06)],
            Clip::FishWait => &[(0.0, 0.7), (0.5, 0.7)],
            Clip::FishBite => &[(0.0, 0.09), (0.5, 0.09)],
            Clip::FishReel => &[(0.0, 0.08), (0.25, 0.08), (0.5, 0.08), (0.75, 0.08)],
            Clip::Catch => &[(0.0, 0.05), (0.2, 0.06), (0.4, 0.3), (0.7, 0.3), (1.0, 0.1)],
        }
    }

    /// Seconds from the start to the frame where the action lands (soil turns, wood splits).
    pub fn impact_time(self) -> f32 {
        let idx = match self {
            Clip::Hoe | Clip::Axe | Clip::Pickaxe => 4,
            Clip::Scythe => 4,
            Clip::Water => 3,
            Clip::Plant => 3,
            Clip::Harvest => 3,
            Clip::Interact => 2,
            Clip::Care | Clip::Shear | Clip::Milk => 2,
            Clip::Cast => 3,
            _ => 0,
        };
        self.frames()[..idx].iter().map(|f| f.1).sum()
    }

    pub fn duration(self) -> f32 {
        self.frames().iter().map(|f| f.1).sum()
    }

    /// Frame index at `t` seconds since the clip started.
    pub fn frame_at(self, t: f32) -> u8 {
        let frames = self.frames();
        let total = self.duration();
        let mut t = if self.looping() { t.rem_euclid(total) } else { t.min(total - 1e-4) };
        for (i, f) in frames.iter().enumerate() {
            if t < f.1 {
                return i as u8;
            }
            t -= f.1;
        }
        (frames.len() - 1) as u8
    }

    /// Frame index of a looping clip from a phase in 0..1 (the walk follows the simulation's
    /// stride counter instead of wall time).
    pub fn frame_at_phase(self, phase: f32) -> u8 {
        let n = self.frames().len();
        ((phase.rem_euclid(1.0) * n as f32) as usize).min(n - 1) as u8
    }
}

/// What the character holds and how it looks, beyond the clip itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Extra {
    /// Tool tier (1..5) for metal colour.
    pub tier: u8,
    /// Idle blink.
    pub blink: bool,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn lerp3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a + (b - a) * t
}
fn seg(u: f32, a: f32, b: f32) -> f32 {
    ((u - a) / (b - a)).clamp(0.0, 1.0)
}
fn ease_in(t: f32) -> f32 {
    t * t
}
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t) * (1.0 - t)
}
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}
fn deg(a: f32) -> f32 {
    a.to_radians()
}

/// Axis of a tool swung in the character's sagittal plane: `theta` from straight ahead (0) up
/// over the head (90+) or down to the ground (negative); raised tools lean over the right shoulder.
fn sagittal(theta: f32, lateral: f32) -> (Vec3, Vec3) {
    let axis = Vec3::new(lateral * theta.sin().max(0.0), theta.sin(), theta.cos()).normalize();
    let mut edge = Vec3::new(0.0, -theta.cos(), theta.sin());
    edge -= axis * edge.dot(axis);
    (axis, edge.normalize_or_zero())
}

fn tool(kind: ToolKind, grip: Vec3, axis: Vec3, edge: Vec3, tier: u8) -> ToolPose {
    ToolPose { kind, grip, axis, edge, smear_from: None, tier, pouring: false, bend: 0.0 }
}

/// Pose of `clip` at frame `frame` facing `dir`.
pub fn pose(clip: Clip, frame: u8, dir: u8, extra: Extra) -> Pose {
    let frames = clip.frames();
    let u = frames[(frame as usize).min(frames.len() - 1)].0;
    let mut p = sample(clip, u, dir, extra);
    if extra.blink && matches!(p.eyes, Eyes::Open) {
        p.eyes = Eyes::Closed;
    }
    p
}

/// The continuous clip curves.
pub fn sample(clip: Clip, u: f32, dir: u8, extra: Extra) -> Pose {
    let mut p = Pose::rest(dir);
    let tier = extra.tier.max(1);
    match clip {
        Clip::Idle => {
            // Slow breathing: chest rises, shoulders lift, hands drift.
            let b = (u * std::f32::consts::TAU).sin();
            p.squash = -0.22 * b;
            p.bob = 0.0;
            p.hand_r.y += 0.35 * b;
            p.hand_l.y += 0.35 * b;
            p.hair_lag = -0.25 * b;
            p.head.y = 0.15 * b;
            p.sway = 0.2 * b;
        }
        Clip::Walk => {
            let a = u * std::f32::consts::TAU;
            let (s, c) = (a.sin(), a.cos());
            let stride = if dir >= 2 { 4.0 } else { 3.0 };
            p.foot_r = Vec3::new(2.5, (c.max(0.0)) * 2.0, stride * s);
            p.foot_l = Vec3::new(-2.5, ((-c).max(0.0)) * 2.0, -stride * s);
            // Highest when the feet pass, lowest on contact.
            p.bob = 0.9 * c * c - 0.5;
            p.squash = 0.18 * (0.5 - c * c);
            p.lean = 0.7;
            p.hand_r = Vec3::new(6.2, 14.4 + 0.7 * s.abs(), 0.9 - 3.2 * s);
            p.hand_l = Vec3::new(-6.2, 14.4 + 0.7 * s.abs(), 0.9 + 3.2 * s);
            // Hair and hat trail the bob by a quarter step (follow-through).
            p.hair_lag = -(2.0 * a).sin() * 0.7;
            p.head = Vec3::new(0.0, -0.15 * c * c, 0.0);
            p.sway = s * 0.8;
        }
        Clip::Hoe | Clip::Axe | Clip::Pickaxe => {
            let kind = match clip {
                Clip::Hoe => ToolKind::Hoe,
                Clip::Axe => ToolKind::Axe,
                _ => ToolKind::Pickaxe,
            };
            let (raise, strike) = match kind {
                ToolKind::Hoe => (118.0, -42.0),
                ToolKind::Axe => (112.0, -20.0),
                _ => (126.0, -50.0),
            };
            let ready_th = 12.0;
            let ready = Vec3::new(1.5, 16.0, 4.0);
            let high = Vec3::new(6.6, 31.2, -1.6);
            let low = Vec3::new(1.0, 12.0, 7.2);
            let (th, grip, smear) = if u <= 0.28 {
                let t = smooth(seg(u, 0.0, 0.28));
                (lerp(ready_th, raise, t), lerp3(ready, high, t), None)
            } else if u <= 0.48 {
                // Strike accelerates (ease-in) and leaves a smear on the in-between frame.
                let t = ease_in(seg(u, 0.28, 0.48));
                let th = lerp(raise, strike, t);
                let s = if u > 0.3 && u < 0.47 { Some(sagittal(deg(raise), 0.45).0) } else { None };
                (th, lerp3(high, low, t), s)
            } else if u <= 0.58 {
                // Recoil from the impact.
                let t = seg(u, 0.48, 0.58);
                (strike + 5.0 * (t * std::f32::consts::PI).sin(), low, None)
            } else {
                let t = ease_out(seg(u, 0.58, 1.0));
                (lerp(strike, ready_th, t), lerp3(low, ready, t), None)
            };
            let (axis, edge) = sagittal(deg(th), 0.45);
            let mut t = tool(kind, grip, axis, edge, tier);
            t.smear_from = smear;
            p.tool = Some(t);
            p.hand_r = grip;
            p.hand_l = grip - axis * 4.2;
            // Body: rise and stretch on the wind-up, drop and squash into the impact.
            let up = smooth(seg(u, 0.0, 0.28)) * (1.0 - seg(u, 0.30, 0.46));
            let hit = seg(u, 0.38, 0.48) * (1.0 - smooth(seg(u, 0.56, 1.0)));
            p.lean = -1.1 * up + 2.4 * hit + 0.3;
            p.squash = -0.55 * up + 0.75 * hit * (1.0 - 0.6 * seg(u, 0.48, 0.58));
            p.crouch = 0.08 + 0.36 * hit;
            p.bob = 0.6 * up;
            p.head = Vec3::new(0.0, 0.4 * up - 0.7 * hit, -0.3 * up + 0.5 * hit);
            p.hair_lag = -1.2 * up + 1.8 * seg(u, 0.44, 0.52) * (1.0 - seg(u, 0.58, 0.8));
            p.foot_r = Vec3::new(2.8, 0.0, 1.6 * hit);
            p.foot_l = Vec3::new(-2.8, 0.0, -1.2 * hit);
            p.eyes = if (0.15..0.47).contains(&u) {
                Eyes::Focus
            } else if (0.47..0.62).contains(&u) {
                Eyes::Wide
            } else {
                Eyes::Open
            };
            p.mouth = if (0.44..0.66).contains(&u) {
                Mouth::Effort
            } else if u > 0.12 {
                Mouth::Neutral
            } else {
                Mouth::Smile
            };
        }
        Clip::Scythe => {
            let ready_a = 60.0f32;
            let wind = 8.0f32;
            let end = 168.0f32;
            let (phi, smear) = if u <= 0.3 {
                (lerp(ready_a, wind, smooth(seg(u, 0.0, 0.3))), None)
            } else if u <= 0.5 {
                let t = ease_in(seg(u, 0.3, 0.5));
                (lerp(wind, end, t), if u > 0.32 && u < 0.49 { Some(scythe_axis(deg(wind))) } else { None })
            } else if u <= 0.62 {
                (end + 6.0 * seg(u, 0.5, 0.62), None)
            } else {
                (lerp(end + 6.0, ready_a, ease_out(seg(u, 0.62, 1.0))), None)
            };
            let a = deg(phi);
            let axis = scythe_axis(a);
            let edge = Vec3::new(-a.sin(), 0.0, a.cos());
            let grip = Vec3::new(1.5 + 1.5 * a.cos(), 13.8, 3.2 + 1.0 * a.sin());
            let mut t = tool(ToolKind::Scythe, grip, axis, edge, tier);
            t.smear_from = smear;
            p.tool = Some(t);
            p.hand_r = grip;
            p.hand_l = grip - axis * 3.6;
            let wind_k = smooth(seg(u, 0.0, 0.3)) * (1.0 - seg(u, 0.32, 0.5));
            let cut = seg(u, 0.4, 0.5) * (1.0 - smooth(seg(u, 0.62, 1.0)));
            p.lean = 0.4 + 1.3 * cut - 0.4 * wind_k;
            p.crouch = 0.12 + 0.25 * cut + 0.1 * wind_k;
            p.squash = 0.4 * cut - 0.25 * wind_k;
            p.head = Vec3::new(0.9 * wind_k - 0.9 * cut, -0.4 * cut, 0.3 * cut);
            p.hair_lag = 1.0 * cut;
            p.sway = 1.0 * wind_k - 1.0 * cut;
            p.foot_r = Vec3::new(3.0, 0.0, 1.0);
            p.foot_l = Vec3::new(-2.8, 0.0, -1.0);
            p.eyes = if u > 0.12 && u < 0.62 { Eyes::Focus } else { Eyes::Open };
            p.mouth = if (0.42..0.64).contains(&u) { Mouth::Effort } else { Mouth::Neutral };
        }
        Clip::Water => {
            let lift = smooth(seg(u, 0.0, 0.22)) * (1.0 - smooth(seg(u, 0.82, 1.0)));
            let tilt_k = smooth(seg(u, 0.18, 0.34)) * (1.0 - smooth(seg(u, 0.74, 0.9)));
            let wobble = (u * 40.0).sin() * 3.0 * seg(u, 0.36, 0.72);
            let tilt = deg(52.0 * tilt_k + wobble);
            let grip = lerp3(Vec3::new(6.4, 14.0, 1.2), Vec3::new(4.8, 19.5, 6.2), lift);
            let edge = Vec3::new(0.42, -tilt.sin() * 0.95, tilt.cos()).normalize();
            let mut t = tool(ToolKind::Can, grip, Vec3::Y, edge, tier);
            t.pouring = tilt_k > 0.6;
            p.tool = Some(t);
            p.hand_r = grip;
            p.hand_l = lerp3(Pose::rest(dir).hand_l, Vec3::new(-3.4, 15.2, 4.2), lift);
            p.lean = 1.2 * lift;
            p.crouch = 0.12 * tilt_k;
            p.head = Vec3::new(0.3, -0.6 * tilt_k, 0.4 * tilt_k);
            p.eyes = if tilt_k > 0.5 { Eyes::Focus } else { Eyes::Open };
            p.mouth = Mouth::Smile;
        }
        Clip::Plant => {
            let bend = smooth(seg(u, 0.0, 0.32)) * (1.0 - smooth(seg(u, 0.66, 1.0)));
            let shake = (seg(u, 0.32, 0.64) * std::f32::consts::TAU * 2.0).sin() * (1.0 - seg(u, 0.6, 0.7)) * seg(u, 0.3, 0.36);
            // Kneel low enough for the pouch hand to reach just above the soil (an arm stretched
            // past its length would leave the pouch floating under the hand).
            let reach = Vec3::new(2.8 + 1.3 * shake, 10.6 + 0.6 * shake.abs(), 6.2);
            let grip = lerp3(Pose::rest(dir).hand_r, reach, bend);
            p.tool = Some(tool(ToolKind::Pouch, grip, Vec3::Y, Vec3::Z, tier));
            p.hand_r = grip;
            p.hand_l = lerp3(Pose::rest(dir).hand_l, Vec3::new(-4.6, 12.0, 4.6), bend);
            p.crouch = 0.95 * bend;
            p.lean = 3.0 * bend;
            p.head = Vec3::new(0.0, -0.9 * bend, 0.7 * bend);
            p.foot_r = Vec3::new(2.8, 0.0, 1.8 * bend);
            p.eyes = if bend > 0.6 { Eyes::Focus } else { Eyes::Open };
            p.mouth = Mouth::Smile;
        }
        Clip::Harvest => {
            let down = smooth(seg(u, 0.0, 0.3));
            let pull = seg(u, 0.3, 0.38);
            let rise = smooth(seg(u, 0.38, 0.56));
            let back = smooth(seg(u, 0.86, 1.0));
            let ground = Vec3::new(2.0, 4.8, 6.6);
            let tug = Vec3::new(1.8, 11.0, 5.0);
            let over = Vec3::new(3.4, 36.5, 1.6);
            let hr = if u < 0.3 {
                lerp3(Pose::rest(dir).hand_r, ground, down)
            } else if u < 0.38 {
                lerp3(ground, tug, ease_out(pull))
            } else {
                lerp3(lerp3(tug, over, rise), Pose::rest(dir).hand_r, back)
            };
            p.hand_r = hr;
            p.hand_l = Vec3::new(-hr.x, hr.y, hr.z);
            p.crouch = (0.85 * down) * (1.0 - pull) + 0.25 * pull * (1.0 - rise);
            p.lean = 3.0 * down * (1.0 - pull) + 1.0 * pull * (1.0 - rise) - 0.6 * rise * (1.0 - back);
            p.squash = -0.5 * pull * (1.0 - rise) + 0.2 * down * (1.0 - pull);
            p.bob = 0.8 * rise * (1.0 - seg(u, 0.56, 0.7)) + 0.2 * rise * (1.0 - back);
            p.head = Vec3::new(0.0, -down * (1.0 - pull) + 0.6 * rise * (1.0 - back), 0.7 * down * (1.0 - pull));
            p.hair_lag = -rise * (1.0 - seg(u, 0.56, 0.7)) + 0.8 * pull;
            p.eyes = if (0.47..0.9).contains(&u) {
                Eyes::Happy
            } else if u > 0.1 && u < 0.4 {
                Eyes::Focus
            } else {
                Eyes::Open
            };
            p.mouth = if (0.47..0.9).contains(&u) {
                Mouth::Open
            } else if (0.3..0.4).contains(&u) {
                Mouth::Effort
            } else {
                Mouth::Smile
            };
        }
        Clip::Interact => {
            let r = (seg(u, 0.0, 0.55) * std::f32::consts::PI * 0.5).sin() * (1.0 - smooth(seg(u, 0.6, 1.0)));
            p.hand_r = lerp3(Pose::rest(dir).hand_r, Vec3::new(3.2, 18.0, 8.4), r);
            p.lean = 1.0 * r;
            p.head = Vec3::new(0.0, 0.0, 0.4 * r);
        }
        Clip::Care | Clip::Shear | Clip::Milk => {
            let k = smooth(seg(u, 0.0, 0.2)) * (1.0 - smooth(seg(u, 0.84, 1.0)));
            let stroke = (seg(u, 0.2, 0.84) * std::f32::consts::TAU * 2.0).sin();
            let target = match clip {
                Clip::Milk => Vec3::new(2.4, 6.5 + 1.0 * stroke.abs(), 6.2),
                Clip::Shear => Vec3::new(2.6 + 1.2 * stroke, 12.8, 6.6),
                _ => Vec3::new(1.4 + 1.8 * stroke, 10.4, 7.2),
            };
            let grip = lerp3(Pose::rest(dir).hand_r, target, k);
            p.hand_r = grip;
            p.hand_l = lerp3(Pose::rest(dir).hand_l, Vec3::new(-3.0, 9.6 + if clip == Clip::Milk { 1.0 * (1.0 - stroke.abs()) } else { 0.0 }, 6.6), k * 0.8);
            p.crouch = (match clip {
                Clip::Milk => 0.75,
                Clip::Shear => 0.55,
                _ => 0.38,
            }) * k;
            p.lean = 1.8 * k;
            p.head = Vec3::new(0.0, -0.6 * k, 0.5 * k);
            p.tool = match clip {
                Clip::Shear => Some(tool(ToolKind::Shears, grip, Vec3::new(-0.3, 0.2, 1.0).normalize(), Vec3::X, tier)),
                Clip::Milk => Some(tool(ToolKind::Bucket, Vec3::new(0.0, 2.6 * k + 1.0, 6.0), Vec3::Y, Vec3::Z, tier)),
                _ => None,
            };
            p.eyes = if k > 0.5 { Eyes::Happy } else { Eyes::Open };
            p.mouth = Mouth::Smile;
        }
        Clip::Eat => {
            let k = smooth(seg(u, 0.0, 0.22)) * (1.0 - smooth(seg(u, 0.8, 1.0)));
            p.hand_r = lerp3(Pose::rest(dir).hand_r, Vec3::new(1.4, 28.6, 4.8), k);
            p.head = Vec3::new(0.0, -0.3 * k, 0.2 * k);
            let chew = ((u - 0.3) * 14.0).max(0.0) as i32 % 2 == 0;
            p.eyes = if k > 0.5 { Eyes::Happy } else { Eyes::Open };
            p.mouth = if k > 0.5 && u > 0.3 && u < 0.8 {
                if chew {
                    Mouth::Chew
                } else {
                    Mouth::Smile
                }
            } else {
                Mouth::Open
            };
            p.squash = 0.15 * k;
        }
        Clip::Cast | Clip::FishWait | Clip::FishBite | Clip::FishReel | Clip::Catch => fishing(&mut p, clip, u, dir, tier),
    }
    p
}

fn scythe_axis(a: f32) -> Vec3 {
    Vec3::new(a.cos() * 0.72, -0.6, a.sin() * 0.72).normalize()
}

/// The rod is held in the right hand with the left on the cork; its tip drives the 3D line.
fn fishing(p: &mut Pose, clip: Clip, u: f32, dir: u8, tier: u8) {
    let rest_grip = Vec3::new(2.6, 16.8, 5.6);
    let (th, grip, bend, smear) = match clip {
        Clip::Cast => {
            if u <= 0.34 {
                let t = smooth(seg(u, 0.0, 0.34));
                (lerp(30.0, 122.0, t), lerp3(rest_grip, Vec3::new(3.2, 30.0, -1.0), t), 0.0, None)
            } else if u <= 0.52 {
                let t = ease_in(seg(u, 0.34, 0.52));
                let s = if u > 0.36 && u < 0.5 { Some(sagittal(deg(122.0), 0.18).0) } else { None };
                (lerp(122.0, 14.0, t), lerp3(Vec3::new(3.2, 30.0, -1.0), Vec3::new(2.4, 18.5, 7.0), t), 0.3 * t, s)
            } else {
                let t = ease_out(seg(u, 0.52, 1.0));
                (lerp(14.0, 28.0, t), lerp3(Vec3::new(2.4, 18.5, 7.0), rest_grip, t), 0.3 * (1.0 - t), None)
            }
        }
        Clip::FishWait => {
            let b = (u * std::f32::consts::TAU).sin();
            (28.0 + 1.5 * b, rest_grip + Vec3::Y * 0.3 * b, 0.05, None)
        }
        Clip::FishBite => {
            let j = if u < 0.5 { 1.0 } else { 0.0 };
            (36.0 + 4.0 * j, rest_grip + Vec3::new(0.0, 0.6 * j, -0.6 * j), 0.55 + 0.3 * j, None)
        }
        Clip::FishReel => {
            let a = u * std::f32::consts::TAU;
            (40.0 + 4.0 * a.sin(), rest_grip + Vec3::new(0.0, 1.0, -1.0), 0.55 + 0.3 * a.cos(), None)
        }
        _ => {
            let t = smooth(seg(u, 0.0, 0.4)) * (1.0 - smooth(seg(u, 0.75, 1.0)));
            (lerp(30.0, 78.0, t), lerp3(rest_grip, Vec3::new(4.4, 26.0, 2.0), t), 0.2 * t, None)
        }
    };
    let (axis, edge) = sagittal(deg(th), 0.18);
    let mut t = tool(ToolKind::Rod, grip, axis, edge, tier);
    t.bend = bend;
    t.smear_from = smear;
    p.tool = Some(t);
    p.hand_r = grip;
    p.hand_l = grip - axis * 3.4;
    match clip {
        Clip::FishReel => {
            // The left hand cranks the reel in small circles.
            let a = u * std::f32::consts::TAU;
            p.hand_l = grip + axis * 0.8 + Vec3::new(-1.6 + 1.2 * a.cos(), -1.4 + 1.2 * a.sin(), 0.0);
            p.lean = -1.2;
            p.crouch = 0.18;
            p.eyes = Eyes::Focus;
            p.mouth = Mouth::Effort;
            p.squash = 0.2;
        }
        Clip::FishBite => {
            p.lean = -0.9;
            p.eyes = Eyes::Wide;
            p.mouth = Mouth::Open;
            p.hair_lag = if u < 0.5 { -0.8 } else { 0.4 };
        }
        Clip::Catch => {
            let t = smooth(seg(u, 0.0, 0.4)) * (1.0 - smooth(seg(u, 0.75, 1.0)));
            p.hand_l = lerp3(Pose::rest(dir).hand_l, Vec3::new(-3.4, 36.5, 1.6), t);
            p.bob = 0.6 * t;
            p.eyes = if t > 0.4 { Eyes::Happy } else { Eyes::Open };
            p.mouth = if t > 0.4 { Mouth::Open } else { Mouth::Smile };
            p.lean = -0.5 * t;
        }
        Clip::Cast => {
            let up = smooth(seg(u, 0.0, 0.34)) * (1.0 - seg(u, 0.36, 0.5));
            let snap = seg(u, 0.42, 0.52) * (1.0 - smooth(seg(u, 0.6, 1.0)));
            p.lean = -1.2 * up + 1.8 * snap;
            p.squash = -0.4 * up + 0.4 * snap;
            p.hair_lag = 1.2 * snap - 0.6 * up;
            p.eyes = if up > 0.3 { Eyes::Focus } else { Eyes::Open };
            p.mouth = if snap > 0.3 { Mouth::Open } else { Mouth::Neutral };
        }
        _ => {
            p.eyes = Eyes::Open;
            p.mouth = Mouth::Smile;
        }
    }
}

/// Where an item held overhead sits (sprite pixels, local frame), for clips that show one.
pub fn shown_item_anchor(clip: Clip, frame: u8) -> Option<Vec3> {
    let u = clip.frames().get(frame as usize)?.0;
    match clip {
        Clip::Harvest if (0.47..0.9).contains(&u) => Some(Vec3::new(0.0, 41.5, 1.6)),
        Clip::Catch if (0.2..0.8).contains(&u) => Some(Vec3::new(-3.4, 41.5, 1.6)),
        _ => None,
    }
}
