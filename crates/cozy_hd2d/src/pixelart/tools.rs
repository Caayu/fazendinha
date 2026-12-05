//! Hand tools drawn in the character's 3D frame and projected with the same view as the body,
//! so the handle always ends in the hands and the head turns with the swing.

use bevy::math::{Vec2, Vec3};

use super::{
    canvas::{rgb, Layer, Ramp},
    humanoid::{ToolKind, ToolPose},
};

/// Metal colour of each tool tier (iron, copper, silver, gold, mithril).
pub fn tier_ramp(tier: u8) -> Ramp {
    Ramp::new(match tier {
        0 | 1 => 0x9AA3B4,
        2 => 0xD9824A,
        3 => 0xDDE5F2,
        4 => 0xF2C53D,
        _ => 0x56D9EE,
    })
}

/// Distance from the grip to the working end, in pixels.
pub fn head_distance(kind: ToolKind) -> f32 {
    match kind {
        ToolKind::Hoe => 15.0,
        ToolKind::Axe => 13.5,
        ToolKind::Pickaxe => 14.0,
        ToolKind::Scythe => 17.0,
        ToolKind::Rod => 24.0,
        _ => 5.0,
    }
}

/// Unit vector across a blade (perpendicular to both the handle and the edge).
fn lateral(axis: Vec3, edge: Vec3) -> Vec3 {
    let w = axis.cross(edge);
    if w.length_squared() < 1e-4 {
        Vec3::X
    } else {
        w.normalize()
    }
}

type Proj<'a> = &'a dyn Fn(Vec3) -> Vec2;
type Depth<'a> = &'a dyn Fn(Vec3) -> f32;

pub fn draw_tool(l: &mut Layer, t: &ToolPose, p: Proj, depth: Depth, side: bool) {
    let wood = Ramp::new(0xA8713F);
    let metal = tier_ramp(t.tier);
    let axis = t.axis.normalize_or_zero();
    let edge = t.edge.normalize_or_zero();
    let g = t.grip;
    match t.kind {
        ToolKind::Hoe => {
            let end = g + axis * head_distance(t.kind);
            l.capsule(p(g - axis * 3.0), p(end), 1.15, &wood);
            // Socket, then a broad flat blade hanging back towards the user (a plate spanned by
            // the edge and the lateral width, with a little thickness along the handle).
            l.capsule(p(end - axis * 1.0), p(end + edge * 1.6), 1.4, &metal);
            let w = lateral(axis, edge);
            let plate = |off: Vec3| -> Vec<Vec2> {
                [end + edge * 1.2 - w * 2.4, end + edge * 1.2 + w * 2.4, end + edge * 6.4 + w * 2.9, end + edge * 6.4 - w * 2.9].iter().map(|&v| p(v + off)).collect()
            };
            let back = plate(axis * 1.4);
            let front = plate(Vec3::ZERO);
            l.poly(&back, metal.shadow());
            l.poly(&front, metal.base());
            // Lit upper face and a bright cutting edge.
            l.line(front[0], front[1], metal.light());
            l.line(front[2], front[3], metal.hi());
            let _ = side;
        }
        ToolKind::Axe => {
            let end = g + axis * head_distance(t.kind);
            l.capsule(p(g - axis * 3.0), p(end + axis * 1.5), 1.2, &wood);
            let c = end;
            let w = lateral(axis, edge);
            // Wedge head: poll behind, flared bit in front; two faces give it thickness.
            let head = |off: Vec3| -> Vec<Vec2> {
                [c - edge * 2.2 - axis * 1.6, c - edge * 2.2 + axis * 1.6, c + edge * 3.4 + axis * 1.8, c + edge * 5.8 + axis * 3.6, c + edge * 6.4 - axis * 3.4, c + edge * 3.4 - axis * 1.8]
                    .iter()
                    .map(|&v| p(v + off))
                    .collect()
            };
            l.poly(&head(-w * 1.1), metal.shadow());
            let pts = head(w * 1.1);
            l.poly(&pts, metal.base());
            l.line(pts[3], pts[4], metal.hi());
            l.line(pts[0], pts[1], metal.shadow());
            l.line(p(c - axis * 1.2 + w * 1.1), p(c + edge * 3.0 - axis * 1.4 + w * 1.1), metal.light());
        }
        ToolKind::Pickaxe => {
            let end = g + axis * head_distance(t.kind);
            l.capsule(p(g - axis * 3.0), p(end + axis * 1.0), 1.15, &wood);
            // Curved double pick.
            let c = end;
            for s in [1.0f32, -1.0] {
                let mid = c + edge * (3.6 * s) - axis * 0.4;
                let tip = c + edge * (7.4 * s) - axis * 2.6;
                l.capsule2(p(c), p(mid), 1.9, 1.5, &metal);
                l.capsule2(p(mid), p(tip), 1.5, 0.55, &metal);
            }
            l.ellipsoid(p(c), Vec2::splat(1.9), &metal);
            l.ellipsoid(p(c + axis * 0.4), Vec2::splat(0.9), &wood);
        }
        ToolKind::Scythe => {
            let end = g + axis * head_distance(t.kind);
            l.capsule(p(g - axis * 4.0), p(end), 1.05, &wood);
            // Side grip peg.
            l.capsule(p(g + axis * 6.0), p(g + axis * 6.0 + edge * 2.6), 0.9, &wood);
            // Crescent blade sweeping from the head along the edge direction, curving back.
            let mut prev = end;
            for i in 1..=9 {
                let k = i as f32 / 9.0;
                let pt = end + edge * (10.5 * k) - axis * (3.6 * k * k) + axis * 0.6;
                let r = 1.5 - k * 1.05;
                l.capsule2(p(prev), p(pt), r + 0.15, r, &metal);
                prev = pt;
            }
            let mut prev = end + axis * 0.6;
            for i in 1..=9 {
                let k = i as f32 / 9.0;
                let pt = end + edge * (10.0 * k) - axis * (3.6 * k * k) + axis * 1.4 - axis * k * 0.6;
                l.line(p(prev), p(pt), metal.hi());
                prev = pt;
            }
        }
        ToolKind::Can => draw_can(l, t, p, depth, &metal),
        ToolKind::Rod => {
            let bamboo = Ramp::new(0xD1A64E);
            let cork = Ramp::new(0x8A5A34);
            let len = head_distance(t.kind);
            l.capsule(p(g - axis * 3.5), p(g + axis * 2.5), 1.3, &cork);
            // The rod bends towards the line when a fish pulls.
            let down = Vec3::new(0.0, -1.0, 0.0);
            let mut prev = g + axis * 2.5;
            for i in 1..=8 {
                let k = i as f32 / 8.0;
                let pt = g + axis * (2.5 + (len - 2.5) * k) + down * (t.bend * 6.0 * k * k);
                let r = 0.95 - k * 0.5;
                l.capsule2(p(prev), p(pt), r + 0.1, r, &bamboo);
                prev = pt;
            }
            // Reel.
            let reel = g + axis * 1.0 + edge * 1.8;
            l.ellipsoid(p(reel), Vec2::new(1.6, 1.6), &Ramp::new(0x6E7686));
            l.set(p(reel).x as i32, p(reel).y as i32, rgb(0xE8ECF2));
        }
        ToolKind::Pouch => {
            let sack = Ramp::new(0xB98C55);
            let c = p(g + Vec3::new(0.0, -1.5, 0.6));
            l.ellipsoid(c, Vec2::new(2.8, 2.4), &sack);
            l.hline(c.x as i32 - 1, c.x as i32 + 1, (c.y - 2.0) as i32, Ramp::new(0x6E4A2C).base());
        }
        ToolKind::Shears => {
            let m = tier_ramp(3);
            let c = g + axis * 2.0;
            for s in [-1.0f32, 1.0] {
                l.capsule2(p(c), p(c + axis * 5.5 + edge * (0.9 * s)), 0.9, 0.45, &m);
            }
            l.ellipsoid(p(g), Vec2::splat(1.4), &Ramp::new(0xC8423A));
        }
        ToolKind::Bucket => {
            let pail = Ramp::new(0xB8C2CE);
            let c = p(g + Vec3::new(0.0, -3.0, 0.5));
            l.cylinder(c.x - 3.0, c.y - 2.0, c.x + 3.0, c.y + 3.0, 1.0, &pail);
            l.line(Vec2::new(c.x - 3.0, c.y - 2.0), p(g), pail.shadow());
            l.line(Vec2::new(c.x + 3.0, c.y - 2.0), p(g), pail.shadow());
        }
    }
}

/// Watering can: body hangs from the handle; the spout points along `edge` (tilted to pour).
fn draw_can(l: &mut Layer, t: &ToolPose, p: Proj, depth: Depth, metal: &Ramp) {
    let g = t.grip;
    let spout_dir = t.edge.normalize_or_zero();
    // Body centre below and slightly in front of the hand.
    let body = g + Vec3::new(0.0, -3.8, 0.0) + spout_dir * 1.0;
    let c = p(body);
    let spout_base = body + spout_dir * 3.4;
    let spout_tip = body + spout_dir * 9.5 + Vec3::Y * 1.8;
    let behind = depth(spout_tip) < depth(body);
    if behind {
        l.capsule2(p(spout_base), p(spout_tip), 1.1, 0.8, metal);
        l.ellipsoid(p(spout_tip), Vec2::splat(1.4), metal);
    }
    l.cylinder(c.x - 4.4, c.y - 3.6, c.x + 4.4, c.y + 3.6, 1.8, metal);
    // Rim and a painted band.
    l.hline(c.x as i32 - 3, c.x as i32 + 3, (c.y - 3.1) as i32, metal.hi());
    let band = Ramp::new(0x4F8FC0);
    for x in (c.x - 4.2) as i32..=(c.x + 4.0) as i32 {
        l.paint(x, (c.y + 0.8) as i32, band.base());
    }
    // Handle arc from the top of the can to the hand.
    l.line(p(body + Vec3::new(0.0, 3.0, 0.0) - spout_dir * 2.2), p(g), metal.shadow());
    l.line(p(body + Vec3::new(0.0, 3.0, 0.0) + spout_dir * 1.2), p(g), metal.base());
    if !behind {
        l.capsule2(p(spout_base), p(spout_tip), 1.1, 0.8, metal);
        l.ellipsoid(p(spout_tip), Vec2::splat(1.5), metal);
    }
    if t.pouring {
        // Water falling from the rose in a few pixel streams.
        let tip = p(spout_tip);
        let water = [150, 214, 255, 230];
        let light = [228, 248, 255, 240];
        for (dx, len) in [(-1.0f32, 7.0f32), (0.0, 9.0), (1.0, 6.0)] {
            for k in 0..len as i32 {
                let col = if (k + dx as i32) % 3 == 0 { light } else { water };
                l.set((tip.x + dx) as i32, (tip.y + 1.0) as i32 + k, col);
            }
        }
    }
}

/// Tip of the fishing rod in the character frame (where the line leaves the rod).
pub fn rod_tip(t: &ToolPose) -> Vec3 {
    let axis = t.axis.normalize_or_zero();
    let len = head_distance(ToolKind::Rod);
    t.grip + axis * len + Vec3::new(0.0, -t.bend * 6.0, 0.0)
}
