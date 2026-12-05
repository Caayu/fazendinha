//! Farm animals in side view (with a touch of top-down 3/4): cows, sheep and chickens.
//!
//! Each animal is built from shaded volumes like the humanoids; both facings are drawn (not
//! mirrored) so the key light always comes from the upper left. Behaviours: idle (breathing,
//! tail swish, ear flick, blink), walk, graze/peck (head down, chewing) and a happy reaction.

use bevy::math::{Vec2, Vec3};

use super::canvas::{mix, noise, rgb, Layer, Ramp};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Species {
    Chicken,
    Cow,
    Sheep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    Idle,
    Walk,
    /// Cows and sheep graze, chickens peck.
    Graze,
    /// Happy reaction after petting or feeding.
    React,
}

impl Act {
    pub const ALL: [Act; 4] = [Act::Idle, Act::Walk, Act::Graze, Act::React];

    pub fn frames(self) -> u8 {
        match self {
            Act::React => 2,
            _ => 4,
        }
    }
}

impl Species {
    /// Canvas size; the feet stand on the last row.
    pub fn cell(self) -> (i32, i32) {
        match self {
            Species::Chicken => (32, 30),
            _ => (64, 48),
        }
    }
}

/// Smooth value noise in 0..1 (cow patches, wool clumps).
fn vnoise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let h = |a: i32, b: i32| (noise(a, b, seed) & 0xFFFF) as f32 / 65_535.0;
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let top = h(xi, yi) + (h(xi + 1, yi) - h(xi, yi)) * s(fx);
    let bot = h(xi, yi + 1) + (h(xi + 1, yi + 1) - h(xi, yi + 1)) * s(fx);
    top + (bot - top) * s(fy)
}

/// Mirror helper: the art is authored facing left; `right` mirrors positions only.
#[derive(Clone, Copy)]
struct M {
    right: bool,
    w: f32,
}

impl M {
    fn v(&self, x: f32, y: f32) -> Vec2 {
        Vec2::new(if self.right { self.w - x } else { x }, y)
    }
    fn x(&self, x: f32) -> f32 {
        if self.right {
            self.w - x
        } else {
            x
        }
    }
}

struct Phase {
    bob: f32,
    breath: f32,
    /// Leg swing per leg (front-near, front-far, hind-near, hind-far), pixels forward.
    legs: [f32; 4],
    lift: [f32; 4],
    /// 0 = head up, 1 = muzzle on the ground.
    head_down: f32,
    chew: bool,
    tail: f32,
    ear: f32,
    blink: bool,
    happy: bool,
    hop: f32,
    wing: f32,
}

fn phase(act: Act, frame: u8) -> Phase {
    let f = frame as f32;
    let mut p = Phase { bob: 0.0, breath: 0.0, legs: [0.0; 4], lift: [0.0; 4], head_down: 0.0, chew: false, tail: 0.0, ear: 0.0, blink: false, happy: false, hop: 0.0, wing: 0.0 };
    match act {
        Act::Idle => {
            let b = (f * std::f32::consts::FRAC_PI_2).sin();
            p.breath = b;
            p.tail = [0.0, 1.0, 0.4, -0.6][frame as usize % 4];
            p.ear = if frame == 2 { 1.0 } else { 0.0 };
            p.blink = frame == 3;
        }
        Act::Walk => {
            let a = f * std::f32::consts::FRAC_PI_2;
            let s = a.sin();
            let c = a.cos();
            // Diagonal pairs move together (walk gait).
            p.legs = [2.6 * s, -2.6 * s, -2.6 * s, 2.6 * s];
            p.lift = [c.max(0.0) * 1.6, (-c).max(0.0) * 1.6, (-c).max(0.0) * 1.6, c.max(0.0) * 1.6];
            p.bob = 0.8 * s.abs() - 0.4;
            p.tail = 0.6 * c;
            p.wing = 0.3 * s.abs();
        }
        Act::Graze => {
            p.head_down = if frame == 0 { 0.7 } else { 1.0 };
            p.chew = frame % 2 == 1;
            p.tail = [0.2, 0.8, -0.3, 0.5][frame as usize % 4];
            p.ear = if frame == 3 { 1.0 } else { 0.0 };
        }
        Act::React => {
            p.happy = true;
            p.hop = if frame == 0 { 2.0 } else { 0.5 };
            p.tail = if frame == 0 { 1.2 } else { -1.0 };
            p.wing = if frame == 0 { 1.0 } else { 0.4 };
            p.breath = 0.8;
        }
    }
    p
}

/// Renders one animal frame. `variant` changes coat markings (cows) a little per animal.
pub fn render(species: Species, act: Act, frame: u8, right: bool, wool: bool, variant: u8) -> Layer {
    let (w, h) = species.cell();
    let mut l = Layer::new(w, h);
    let m = M { right, w: w as f32 };
    let ph = phase(act, frame);
    match species {
        Species::Cow => draw_cow(&mut l, m, &ph, h as f32, variant),
        Species::Sheep => draw_sheep(&mut l, m, &ph, h as f32, wool),
        Species::Chicken => draw_chicken(&mut l, m, &ph, h as f32),
    }
    l
}

fn outline_into(dst: &mut Layer, mut src: Layer, ramp: &Ramp) {
    src.sel_outline(ramp.outline());
    dst.over(&src);
}

/// Quadruped legs with hooves; `far` legs sit higher and darker (3/4 view depth).
#[allow(clippy::too_many_arguments)]
fn leg(l: &mut Layer, m: M, x: f32, top: f32, ground: f32, swing: f32, lift: f32, far: bool, ramp: &Ramp, hoof: &Ramp, r: f32) {
    let up = if far { 1.6 } else { 0.0 };
    let foot = Vec2::new(x - swing, ground - 0.6 - up - lift);
    let knee = Vec2::new(x - swing * 0.4 + 0.4, (top + foot.y) * 0.5);
    let r_used = if far { r * 0.9 } else { r };
    l.capsule2(m.v(x, top), m.v(knee.x, knee.y), r_used + 0.4, r_used, ramp);
    l.capsule2(m.v(knee.x, knee.y), m.v(foot.x, foot.y - 1.6), r_used, r_used * 0.85, ramp);
    // Hoof.
    let hx = m.x(foot.x);
    l.cylinder(hx - r_used, foot.y - 2.2, hx + r_used, foot.y + 0.6, 0.6, hoof);
}

fn darker(r: &Ramp) -> Ramp {
    let mut out = *r;
    for i in 1..6 {
        out.0[i] = mix(r.0[i], r.0[i - 1], 0.42);
    }
    out
}

fn eye(l: &mut Layer, m: M, x: f32, y: f32, blink: bool, happy: bool) {
    let dark = rgb(0x231A22);
    let (xi, yi) = (m.x(x).floor() as i32, y.floor() as i32);
    if blink {
        l.set(xi, yi + 1, dark);
        l.set(xi + 1, yi + 1, dark);
    } else if happy {
        l.set(xi, yi, dark);
        l.set(xi + 1, yi, dark);
        l.set(xi - 1, yi + 1, dark);
        l.set(xi + 2, yi + 1, dark);
    } else {
        l.set(xi, yi, dark);
        l.set(xi + 1, yi, dark);
        l.set(xi, yi + 1, dark);
        l.set(xi + 1, yi + 1, dark);
        l.set(xi + if m.right { 1 } else { 0 }, yi, rgb(0xFFFFFF));
    }
}

fn draw_cow(l: &mut Layer, m: M, p: &Phase, h: f32, variant: u8) {
    let ground = h;
    let white = Ramp::new(0xF3EEE4);
    let patch = Ramp::new([0x7A4B33, 0x3A3238, 0xA8683E][variant as usize % 3]);
    let pink = Ramp::new(0xF2A9A6);
    let hoof = Ramp::new(0x4A3A3A);
    let horn = Ramp::new(0xEDE0C4);
    let bob = p.bob - p.hop;
    let body_c = Vec2::new(34.0, 30.0 + bob);
    let body_r = Vec2::new(16.5, 10.2 + p.breath * 0.35);
    let legs_top = body_c.y + 4.5;

    // Far legs and the tail behind the body.
    let mut back = Layer::new(l.w, l.h);
    let wd = darker(&white);
    leg(&mut back, m, 22.0, legs_top, ground, p.legs[1], p.lift[1], true, &wd, &hoof, 2.3);
    leg(&mut back, m, 45.0, legs_top, ground, p.legs[3], p.lift[3], true, &wd, &hoof, 2.4);
    let tail_root = Vec2::new(50.0, body_c.y - 5.0);
    let tail_end = Vec2::new(53.0 + p.tail * 1.8, body_c.y + 9.0);
    back.capsule2(m.v(tail_root.x, tail_root.y), m.v(tail_end.x, tail_end.y), 1.1, 0.8, &white);
    back.ellipsoid(m.v(tail_end.x, tail_end.y + 1.6), Vec2::new(1.6, 2.2), &patch);
    outline_into(l, back, &white);

    // Body with coat patches that stick to the body.
    let mut body = Layer::new(l.w, l.h);
    let seed = 11 + variant as u32 * 7;
    for y in (body_c.y - body_r.y - 1.0) as i32..=(body_c.y + body_r.y + 1.0) as i32 {
        for xx in (body_c.x - body_r.x - 1.0) as i32..=(body_c.x + body_r.x + 1.0) as i32 {
            let d = Vec2::new((xx as f32 + 0.5 - body_c.x) / body_r.x, (y as f32 + 0.5 - body_c.y) / body_r.y);
            let r2 = d.length_squared();
            if r2 > 1.0 {
                continue;
            }
            // Slightly flat back, rounder belly.
            let n = Vec3::new(d.x, d.y * 0.9 - 0.08, (1.0 - r2).sqrt());
            let local = Vec2::new(xx as f32 + 0.5 - body_c.x, y as f32 + 0.5 - body_c.y);
            let spot = vnoise(local.x / 6.5 + 3.0, local.y / 5.0 + 1.0, seed) > 0.62;
            let ramp = if spot { &patch } else { &white };
            let x = m.x(xx as f32 + 0.5).floor() as i32;
            body.set(x, y, ramp.lit(n));
        }
    }
    // Udder.
    body.ellipsoid(m.v(42.0, body_c.y + body_r.y - 0.8), Vec2::new(3.4, 2.2), &pink);
    outline_into(l, body, &white);

    // Near legs.
    let mut front = Layer::new(l.w, l.h);
    leg(&mut front, m, 24.0, legs_top, ground, p.legs[0], p.lift[0], false, &white, &hoof, 2.6);
    leg(&mut front, m, 46.5, legs_top, ground, p.legs[2], p.lift[2], false, &white, &hoof, 2.7);
    outline_into(l, front, &white);

    // Neck and head (lowered when grazing).
    let mut head = Layer::new(l.w, l.h);
    let down = p.head_down;
    let hc = Vec2::new(13.5 - down * 1.5, body_c.y - 5.5 + down * 13.0 - if p.happy { 1.5 } else { 0.0 });
    head.capsule2(m.v(25.0, body_c.y - 3.0), m.v(hc.x + 3.0, hc.y + 1.0), 5.2, 4.2, &white);
    // Horns and ear behind the skull.
    head.capsule2(m.v(hc.x + 2.0, hc.y - 4.5), m.v(hc.x + 4.0 + down, hc.y - 8.0), 1.1, 0.6, &horn);
    let ear_y = hc.y - 2.5 - p.ear * 1.2;
    head.ellipsoid(m.v(hc.x + 6.5, ear_y), Vec2::new(3.0, 1.5), &patch);
    head.ellipsoid(m.v(hc.x, hc.y), Vec2::new(6.6, 6.0), &white);
    // Forelock patch and muzzle.
    head.ellipsoid(m.v(hc.x + 1.5, hc.y - 3.8), Vec2::new(3.6, 2.0), &patch);
    let mz = Vec2::new(hc.x - 4.0, hc.y + 3.2 + if p.chew { 0.6 } else { 0.0 });
    head.ellipsoid(m.v(mz.x, mz.y), Vec2::new(4.4, 3.4), &pink);
    head.capsule(m.v(hc.x + 2.0, hc.y - 4.6), m.v(hc.x + 2.6, hc.y - 7.0), 0.9, &horn);
    outline_into(l, head, &white);
    // Nostrils, eye, bell.
    let nx = m.x(mz.x - 2.4).floor() as i32;
    l.set(nx, mz.y as i32, pink.deep());
    l.set(nx, mz.y as i32 + 1, pink.deep());
    eye(l, m, hc.x - 1.2, hc.y - 1.6, p.blink || down > 0.8, p.happy);
    if down < 0.5 {
        let bell = Ramp::new(0xE8B83E);
        let bc = Vec2::new(22.0, body_c.y + 1.8);
        l.ellipsoid(m.v(bc.x, bc.y), Vec2::new(1.9, 2.1), &bell);
        let collar = Ramp::new(0xC8423A);
        l.line(m.v(19.5, bc.y - 3.0), m.v(23.0, bc.y - 1.4), collar.base());
    }
}

fn draw_sheep(l: &mut Layer, m: M, p: &Phase, h: f32, wool: bool) {
    let ground = h;
    let fleece = Ramp::new(0xF4EFE4);
    let shorn = Ramp::new(0xEAD8C6);
    let face = Ramp::new(0x5E4A44);
    let legr = Ramp::new(0x4A3A38);
    let bob = p.bob - p.hop;
    let body_c = Vec2::new(34.0, 31.5 + bob);
    let body_r = if wool { Vec2::new(14.5, 10.0 + p.breath * 0.4) } else { Vec2::new(12.0, 7.4 + p.breath * 0.3) };
    let legs_top = body_c.y + 4.0;

    let mut back = Layer::new(l.w, l.h);
    leg(&mut back, m, 25.0, legs_top, ground, p.legs[1], p.lift[1], true, &darker(&legr), &legr, 1.5);
    leg(&mut back, m, 43.0, legs_top, ground, p.legs[3], p.lift[3], true, &darker(&legr), &legr, 1.5);
    back.ellipsoid(m.v(48.5 + p.tail, body_c.y - 4.0), Vec2::new(2.4, 2.0), if wool { &fleece } else { &shorn });
    outline_into(l, back, &legr);

    let mut body = Layer::new(l.w, l.h);
    if wool {
        // A cloud of curls: a core plus puffs around the rim, each shaded on its own.
        body.ellipsoid(body_c, body_r - Vec2::splat(1.0), &fleece);
        for i in 0..14 {
            let a = i as f32 / 14.0 * std::f32::consts::TAU;
            let rim = Vec2::new(a.cos() * (body_r.x - 3.0), a.sin() * (body_r.y - 2.6));
            let r = 3.6 + (noise(i, 3, 5) % 3) as f32 * 0.5;
            body.ellipsoid(m.v(body_c.x + rim.x, body_c.y + rim.y), Vec2::new(r, r * 0.92), &fleece);
        }
        // Curl texture.
        for y in 0..body.h {
            for x in 0..body.w {
                if body.opaque(x, y) && noise(x / 2, y / 2, 9).is_multiple_of(7) {
                    let c = body.get(x, y);
                    body.set(x, y, mix(c, fleece.shadow(), 0.5));
                }
            }
        }
    } else {
        body.ellipsoid_tilt(body_c, body_r, &shorn, Vec3::new(0.0, -0.05, 0.0));
        // Short stubble flecks.
        for y in 0..body.h {
            for x in 0..body.w {
                if body.opaque(x, y) && noise(x, y, 4).is_multiple_of(9) {
                    body.set(x, y, shorn.light());
                }
            }
        }
    }
    outline_into(l, body, &fleece);

    let mut front = Layer::new(l.w, l.h);
    leg(&mut front, m, 26.5, legs_top, ground, p.legs[0], p.lift[0], false, &legr, &legr, 1.7);
    leg(&mut front, m, 44.5, legs_top, ground, p.legs[2], p.lift[2], false, &legr, &legr, 1.7);
    outline_into(l, front, &legr);

    let mut head = Layer::new(l.w, l.h);
    let down = p.head_down;
    let hc = Vec2::new(17.0 - down * 2.0, body_c.y - 6.5 + down * 13.0 - if p.happy { 1.5 } else { 0.0 });
    head.capsule2(m.v(23.0, body_c.y - 3.0), m.v(hc.x + 2.0, hc.y + 0.5), 2.6, 2.2, &face);
    // Ears stick out sideways and flick.
    head.capsule2(m.v(hc.x + 3.0, hc.y - 2.2), m.v(hc.x + 7.5, hc.y - 1.0 - p.ear * 1.6), 1.3, 1.0, &face);
    head.ellipsoid_tilt(m.v(hc.x, hc.y), Vec2::new(4.2, 4.8), &face, Vec3::new(0.0, 0.0, 0.1));
    head.ellipsoid(m.v(hc.x - 2.4, hc.y + 2.4 + if p.chew { 0.5 } else { 0.0 }), Vec2::new(2.6, 2.2), &face);
    outline_into(l, head, &face);
    if wool {
        // Woolly topknot.
        let mut top = Layer::new(l.w, l.h);
        top.ellipsoid(m.v(hc.x + 1.0, hc.y - 4.4), Vec2::new(3.4, 2.4), &fleece);
        outline_into(l, top, &fleece);
    }
    let ey = hc.y - 1.0;
    let ex = m.x(hc.x - 1.8).floor() as i32;
    let dark = rgb(0x1A1418);
    if p.blink || down > 0.8 {
        l.set(ex, ey as i32 + 1, dark);
    } else if p.happy {
        l.set(ex, ey as i32, rgb(0xF4E8D8));
        l.set(ex + 1, ey as i32, rgb(0xF4E8D8));
    } else {
        l.set(ex, ey as i32, rgb(0xF4E8D8));
        l.set(ex, ey as i32 + 1, dark);
    }
    if !p.happy {
        let blush = [236, 120, 132, 140];
        l.set(ex, ey as i32 + 3, blush);
    }
}

fn draw_chicken(l: &mut Layer, m: M, p: &Phase, h: f32) {
    let ground = h;
    let feather = Ramp::new(0xF8F4EA);
    let comb = Ramp::new(0xE0483E);
    let beak = Ramp::new(0xF0B33A);
    let legs = Ramp::new(0xE89A3A);
    let bob = p.bob * 0.6 - p.hop;
    let down = p.head_down;
    let body_c = Vec2::new(17.0, 18.5 + bob + down * 0.8);

    // Legs with three toes.
    let mut back = Layer::new(l.w, l.h);
    for (i, lx) in [(1usize, 18.6f32), (0usize, 15.6f32)] {
        let swing = p.legs[i] * 0.6;
        let foot = Vec2::new(lx - swing, ground - 1.0 - p.lift[i] * 0.6);
        back.line(m.v(lx, body_c.y + 4.0), m.v(foot.x, foot.y), legs.base());
        back.line(m.v(lx + 0.6, body_c.y + 4.0), m.v(foot.x + 0.6, foot.y), legs.shadow());
        back.hline(m.x(foot.x - 2.0).floor() as i32, m.x(foot.x + 1.0).floor() as i32, foot.y as i32 + 1, legs.base());
    }
    l.over(&back);

    let mut body = Layer::new(l.w, l.h);
    // Tail feathers fan up and back.
    let tail_tip = Vec2::new(26.0 + p.tail * 0.8, body_c.y - 8.0 - down * 2.0);
    body.capsule2(m.v(22.0, body_c.y - 2.0), m.v(tail_tip.x, tail_tip.y), 3.0, 1.4, &feather);
    body.capsule2(m.v(21.0, body_c.y - 1.0), m.v(tail_tip.x + 1.5, tail_tip.y + 3.0), 2.4, 1.0, &feather);
    body.ellipsoid_tilt(body_c, Vec2::new(7.6, 6.2), &feather, Vec3::new(0.0, -0.1, 0.0));
    // Wing, raised when flapping.
    let wing_c = Vec2::new(19.0, body_c.y - 0.5 - p.wing * 2.4);
    body.ellipsoid_tilt(m.v(wing_c.x, wing_c.y), Vec2::new(4.6, 3.2 + p.wing * 0.8), &feather, Vec3::new(0.2, 0.3, -0.2));
    for k in 0..3 {
        let y = wing_c.y + 1.0 + k as f32;
        body.paint(m.x(wing_c.x + 1.0 + k as f32).floor() as i32, y as i32, feather.shadow());
    }
    outline_into(l, body, &feather);

    // Head: pecks down to the ground.
    let mut head = Layer::new(l.w, l.h);
    let hc = Vec2::new(10.0 - down * 3.0, 11.0 + down * 11.0 + bob - if p.happy { 1.0 } else { 0.0 });
    head.capsule2(m.v(14.0, body_c.y - 3.0), m.v(hc.x + 1.0, hc.y + 1.0), 3.0, 2.6, &feather);
    head.ellipsoid(m.v(hc.x, hc.y), Vec2::new(3.8, 3.6), &feather);
    // Comb: three bumps; wattle under the beak.
    for (ox, r) in [(-1.6f32, 1.3f32), (0.2, 1.6), (2.0, 1.3)] {
        head.ellipsoid(m.v(hc.x + ox, hc.y - 3.6 - r * 0.4), Vec2::new(r, r), &comb);
    }
    head.ellipsoid(m.v(hc.x - 2.0, hc.y + 3.0), Vec2::new(1.2, 1.6), &comb);
    outline_into(l, head, &feather);
    // Beak.
    let bx = hc.x - 3.6;
    let by = hc.y + 0.2;
    l.poly(&[m.v(bx + 0.6, by - 1.2), m.v(bx + 0.6, by + 1.4), m.v(bx - 2.4, by + 0.4)], beak.base());
    l.set(m.x(bx - 1.0).floor() as i32, (by + 1.0) as i32, beak.shadow());
    eye(l, m, hc.x - 1.2, hc.y - 1.0, p.blink, p.happy);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_animal_frame_has_a_body() {
        for sp in [Species::Chicken, Species::Cow, Species::Sheep] {
            for act in Act::ALL {
                for f in 0..act.frames() {
                    for right in [false, true] {
                        let l = render(sp, act, f, right, true, 0);
                        let min = if sp == Species::Chicken { 120 } else { 450 };
                        assert!(l.opaque_count() > min, "{sp:?} {act:?} {f}");
                    }
                }
            }
        }
    }
}
