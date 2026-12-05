//! Crops (12 kinds x 4 growth stages) and field obstacles, drawn with shaded volumes and leaf
//! plates at the same pixel density as the characters.

use bevy::math::{Vec2, Vec3};

use fazendinha_wasm::types::Season;

use super::canvas::{mix, noise, rgb, Layer, Px, Ramp};

pub const CROP_W: i32 = 40;
pub const CROP_H: i32 = 46;
pub const OBST_W: i32 = 40;
pub const OBST_H: i32 = 40;

/// A leaf as a curved plate from `base` to `tip`: the half facing the light is lighter, with a
/// darker midrib.
pub fn leaf(l: &mut Layer, base: Vec2, tip: Vec2, w: f32, ramp: &Ramp) {
    let d = tip - base;
    if d.length_squared() < 0.01 {
        return;
    }
    let perp = Vec2::new(-d.y, d.x).normalize() * w;
    let a = [base, base + d * 0.22 + perp * 0.75, base + d * 0.55 + perp, tip];
    let b = [base, base + d * 0.22 - perp * 0.75, base + d * 0.55 - perp, tip];
    let lit_side_pos = (perp.x + perp.y) < 0.0;
    let mut half = |pts: &[Vec2; 4], lit: bool| {
        let poly = [pts[0], pts[1], pts[2], pts[3], base + d * 0.55];
        l.poly(&poly, if lit { ramp.light() } else { ramp.shadow() });
    };
    half(&a, lit_side_pos);
    half(&b, !lit_side_pos);
    // Midrib.
    l.line(base + d * 0.1, base + d * 0.8, ramp.deep());
}

fn stem(l: &mut Layer, a: Vec2, b: Vec2, ramp: &Ramp) {
    l.line(a, b, ramp.base());
    l.line(a + Vec2::X, b + Vec2::X, ramp.shadow());
}

fn fruit(l: &mut Layer, c: Vec2, r: Vec2, ramp: &Ramp) {
    l.ellipsoid(c, r, ramp);
    // Specular glint.
    l.set((c.x - r.x * 0.45).floor() as i32, (c.y - r.y * 0.5).floor() as i32, mix(ramp.hi(), rgb(0xFFFFFF), 0.5));
}

fn mound(l: &mut Layer, cx: f32, ground: f32, w: f32) {
    let soil = Ramp::new(0x6E4A34);
    l.ellipsoid_tilt(Vec2::new(cx, ground - 1.2), Vec2::new(w, 2.4), &soil, Vec3::new(0.0, -0.5, 0.0));
    for x in (cx - w + 1.0) as i32..(cx + w - 1.0) as i32 {
        if noise(x, 3, 21).is_multiple_of(3) {
            l.paint(x, (ground - 2.0) as i32, soil.light());
        }
    }
}

fn finish(mut l: Layer, dark: Px) -> Layer {
    l.sel_outline(dark);
    l
}

/// Renders crop `kind` (`CropKind as u8`) at `stage` 0 (sprout) ..= 3 (ready to harvest).
pub fn render_crop(kind: u8, stage: u8) -> Layer {
    let mut l = Layer::new(CROP_W, CROP_H);
    let g = CROP_H as f32; // ground line
    let cx = CROP_W as f32 * 0.5;
    let leafy = Ramp::new(0x5DAA45);
    let deep_leaf = Ramp::new(0x3F8A3E);
    let stalk = Ramp::new(0x6FA040);
    let outline = rgb(0x1F3A2A);
    if stage == 0 {
        mound(&mut l, cx, g, 6.5);
        let sprout = if kind == 10 || kind == 5 { &stalk } else { &leafy };
        stem(&mut l, Vec2::new(cx, g - 2.0), Vec2::new(cx, g - 6.5), sprout);
        leaf(&mut l, Vec2::new(cx, g - 6.0), Vec2::new(cx - 4.5, g - 8.5), 1.6, sprout);
        leaf(&mut l, Vec2::new(cx + 1.0, g - 6.0), Vec2::new(cx + 5.0, g - 9.0), 1.6, sprout);
        return finish(l, outline);
    }
    let grown = stage >= 2;
    let ready = stage == 3;
    match kind {
        // Turnip, carrot and cauliflower: a rosette of leaves; the root shows when ready.
        0 | 3 | 11 => {
            let (lr, n, len) = match kind {
                3 => (Ramp::new(0x4FA03C), 7, 12.0),
                11 => (Ramp::new(0x6E9F6A), 6, 9.0),
                _ => (leafy, 6, 10.0),
            };
            let size = if grown { 1.0 } else { 0.65 };
            if kind == 0 && ready {
                // Plump white-and-violet bulb half out of the ground.
                let bulb = Ramp::new(0xF2ECEA);
                let violet = Ramp::new(0xB565B8);
                l.ellipsoid(Vec2::new(cx, g - 6.0), Vec2::new(6.4, 5.6), &bulb);
                for y in (g - 11.5) as i32..(g - 7.0) as i32 {
                    for x in (cx - 6.0) as i32..(cx + 6.0) as i32 {
                        let p = l.get(x, y);
                        if p[3] > 0 {
                            l.set(x, y, violet.lit(Vec3::new((x as f32 + 0.5 - cx) / 6.0, -0.6, 0.6)));
                        }
                    }
                }
                l.set(cx as i32, (g - 1.0) as i32, bulb.shadow());
            }
            if kind == 3 && ready {
                let carrot = Ramp::new(0xEE8A2E);
                l.ellipsoid(Vec2::new(cx, g - 4.0), Vec2::new(4.2, 3.6), &carrot);
                for k in 0..3 {
                    l.paint((cx - 2.0 + k as f32 * 2.0) as i32, (g - 4.0 + k as f32 * 0.6) as i32, carrot.shadow());
                }
            }
            let top = if kind == 0 && ready { g - 11.0 } else { g - 3.0 };
            for i in 0..n {
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32 - (n - 1) as f32 * 0.5) * 0.42;
                let tip = Vec2::new(cx + a.cos() * len * size * 0.9, top + a.sin() * len * size);
                let w = if kind == 3 { 1.3 } else { 2.6 * size };
                leaf(&mut l, Vec2::new(cx, top), tip, w, if i % 2 == 0 { &lr } else { &deep_leaf });
                if kind == 3 {
                    // Feathery carrot fronds.
                    let mid = Vec2::new(cx, top).lerp(tip, 0.6);
                    l.line(mid, mid + Vec2::new(a.cos() * 3.0 + 1.5, -1.5), lr.light());
                }
            }
            if kind == 11 && grown {
                // Wrapping leaves and, when ready, the white curd.
                for s in [-1.0f32, 1.0] {
                    leaf(&mut l, Vec2::new(cx + s * 1.0, g - 2.0), Vec2::new(cx + s * 10.0, g - 9.0), 3.4, &lr);
                }
                if ready {
                    let curd = Ramp::new(0xF4EED8);
                    for (ox, oy, r) in [(-2.6f32, -9.0f32, 3.0f32), (2.4, -9.2, 3.0), (0.0, -11.0, 3.2), (-0.4, -8.2, 3.0)] {
                        l.ellipsoid(Vec2::new(cx + ox, g + oy), Vec2::splat(r), &curd);
                    }
                }
            }
            if kind == 0 && !ready {
                mound(&mut l, cx, g, 5.0);
            }
        }
        // Potato: bushy leaves, lilac flowers, tubers at the base when ready.
        1 => {
            mound(&mut l, cx, g, 8.0);
            let n = if grown { 9 } else { 5 };
            for i in 0..n {
                let a = -std::f32::consts::PI + (i as f32 + 0.5) / n as f32 * std::f32::consts::PI;
                let base = Vec2::new(cx + a.cos() * 2.0, g - 3.0);
                let tip = Vec2::new(cx + a.cos() * 11.0, g - 4.0 + a.sin() * (if grown { 15.0 } else { 9.0 }));
                leaf(&mut l, base, tip, 3.2, if i % 2 == 0 { &leafy } else { &deep_leaf });
            }
            if grown {
                let lilac = Ramp::new(0xC9A2E6);
                for (ox, oy) in [(-4.0f32, -15.0f32), (3.0, -16.5), (6.0, -12.0)] {
                    l.ellipsoid(Vec2::new(cx + ox, g + oy), Vec2::splat(1.4), &lilac);
                    l.set((cx + ox) as i32, (g + oy) as i32, rgb(0xF5D547));
                }
            }
            if ready {
                let tuber = Ramp::new(0xC9A066);
                for (ox, r) in [(-6.0f32, 2.8f32), (5.0, 2.6), (0.0, 3.0)] {
                    fruit(&mut l, Vec2::new(cx + ox, g - 2.4), Vec2::new(r, r * 0.8), &tuber);
                }
            }
        }
        // Strawberry: low trifoliate leaves, white flowers, red berries.
        2 => {
            let n = if grown { 8 } else { 5 };
            for i in 0..n {
                let a = -std::f32::consts::PI + (i as f32 + 0.5) / n as f32 * std::f32::consts::PI;
                let tip = Vec2::new(cx + a.cos() * 10.0, g - 3.0 + a.sin() * 9.0);
                leaf(&mut l, Vec2::new(cx, g - 2.0), tip, 3.0, if i % 2 == 0 { &leafy } else { &deep_leaf });
            }
            if grown && !ready {
                for (ox, oy) in [(-6.0f32, -9.0f32), (5.0, -10.0)] {
                    l.ellipsoid(Vec2::new(cx + ox, g + oy), Vec2::splat(1.6), &Ramp::new(0xFBF8F0));
                    l.set((cx + ox) as i32, (g + oy) as i32, rgb(0xF2C63C));
                }
            }
            if ready {
                let berry = Ramp::new(0xE2384A);
                for (ox, oy) in [(-7.0f32, -4.5f32), (6.5, -5.0), (-1.5, -3.5), (3.0, -9.5)] {
                    let c = Vec2::new(cx + ox, g + oy);
                    fruit(&mut l, c, Vec2::new(2.4, 2.8), &berry);
                    l.set(c.x as i32, (c.y - 2.6) as i32, leafy.light());
                    l.set(c.x as i32 - 1, c.y as i32, rgb(0xF6E08A));
                    l.set(c.x as i32 + 1, c.y as i32 + 1, rgb(0xF6E08A));
                }
            }
        }
        // Tomato and eggplant: a staked vine; fruit hangs from the branches.
        4 | 8 => {
            let height = if grown { 30.0 } else { 18.0 };
            let stake = Ramp::new(0xB88A56);
            l.cylinder(cx + 5.0, g - height - 4.0, cx + 7.0, g, 0.5, &stake);
            stem(&mut l, Vec2::new(cx, g), Vec2::new(cx + 1.0, g - height), &stalk);
            let n = if grown { 6 } else { 3 };
            for i in 0..n {
                let y = g - 6.0 - i as f32 * (height - 6.0) / n as f32;
                let s = if i % 2 == 0 { -1.0 } else { 1.0 };
                leaf(&mut l, Vec2::new(cx + 0.5, y), Vec2::new(cx + s * 9.0, y - 4.0), 2.8, if i % 2 == 0 { &leafy } else { &deep_leaf });
            }
            // Twine ties.
            for k in 0..3 {
                l.set((cx + 5.0) as i32, (g - 8.0 - k as f32 * 9.0) as i32, rgb(0xE8D8A8));
            }
            if grown && !ready {
                let flower = if kind == 4 { 0xF5D547 } else { 0xB98ADB };
                for (ox, oy) in [(-5.0f32, -18.0f32), (4.0, -24.0)] {
                    l.ellipsoid(Vec2::new(cx + ox, g + oy), Vec2::splat(1.4), &Ramp::new(flower));
                }
            }
            if ready {
                if kind == 4 {
                    let tomato = Ramp::new(0xE4473A);
                    for (ox, oy, r) in [(-5.5f32, -13.0f32, 3.2f32), (4.5, -19.0, 3.0), (-3.0, -24.0, 2.8), (3.0, -9.0, 2.6)] {
                        let c = Vec2::new(cx + ox, g + oy);
                        fruit(&mut l, c, Vec2::splat(r), &tomato);
                        l.set(c.x as i32, (c.y - r) as i32, leafy.base());
                        l.set(c.x as i32 + 1, (c.y - r) as i32, leafy.shadow());
                    }
                } else {
                    let egg = Ramp::new(0x6E3A8C);
                    for (ox, oy) in [(-6.0f32, -16.0f32), (5.0, -12.0), (-2.0, -26.0)] {
                        let c = Vec2::new(cx + ox, g + oy);
                        fruit(&mut l, c + Vec2::new(0.0, 3.0), Vec2::new(2.6, 4.6), &egg);
                        l.ellipsoid(c - Vec2::new(0.0, 1.0), Vec2::new(2.0, 1.2), &deep_leaf);
                    }
                }
            }
        }
        // Corn: a tall stalk with long ribbon leaves, tassel and cobs.
        5 => {
            let height = if grown { 40.0 } else { 22.0 };
            l.capsule2(Vec2::new(cx, g), Vec2::new(cx, g - height), 1.6, 1.0, &stalk);
            let n = if grown { 6 } else { 4 };
            for i in 0..n {
                let y = g - 4.0 - i as f32 * (height - 8.0) / n as f32;
                let s = if i % 2 == 0 { -1.0 } else { 1.0 };
                let tip = Vec2::new(cx + s * 13.0, y + 2.0);
                leaf(&mut l, Vec2::new(cx, y), Vec2::new(cx + s * 7.0, y - 6.0), 1.8, &leafy);
                leaf(&mut l, Vec2::new(cx + s * 7.0, y - 6.0), tip, 1.4, &leafy);
            }
            if grown {
                let tassel = Ramp::new(0xD9B65A);
                for k in -2..=2 {
                    l.line(Vec2::new(cx, g - height), Vec2::new(cx + k as f32 * 1.6, g - height - 4.0 - (k as f32).abs() * -0.5), tassel.base());
                }
            }
            if ready {
                let husk = Ramp::new(0x9CC26A);
                let kernel = Ramp::new(0xF2C94C);
                for (s, y) in [(1.0f32, g - 20.0), (-1.0, g - 27.0)] {
                    let c = Vec2::new(cx + s * 3.6, y);
                    l.ellipsoid(c, Vec2::new(2.6, 5.4), &kernel);
                    for k in 0..4 {
                        l.paint((c.x - 1.0) as i32, (c.y - 3.0 + k as f32 * 2.0) as i32, kernel.shadow());
                    }
                    leaf(&mut l, c + Vec2::new(0.0, 5.0), c + Vec2::new(-s * 2.0, -4.0), 1.6, &husk);
                    l.line(c - Vec2::new(0.0, 5.5), c - Vec2::new(-s * 1.5, 8.0), rgb(0xC98A4A));
                }
            }
        }
        // Blueberry: a round shrub with clusters of dusky berries.
        6 => {
            let r = if grown { 11.0 } else { 7.0 };
            let bush = Ramp::new(0x4F9150);
            let c = Vec2::new(cx, g - r - 1.0);
            l.capsule(Vec2::new(cx, g), Vec2::new(cx, g - 4.0), 1.4, &Ramp::new(0x7A5A3A));
            for (ox, oy, k) in [(-r * 0.5, 1.0, 0.7), (r * 0.5, 1.5, 0.7), (0.0, -r * 0.3, 0.85)] {
                l.ellipsoid(c + Vec2::new(ox, oy), Vec2::new(r * k, r * k * 0.85), &bush);
            }
            for y in 0..l.h {
                for x in 0..l.w {
                    if l.opaque(x, y) && noise(x, y, 31).is_multiple_of(5) {
                        let p = l.get(x, y);
                        l.set(x, y, mix(p, bush.deep(), 0.5));
                    }
                }
            }
            if ready {
                let berry = Ramp::new(0x4C64C8);
                for (ox, oy) in [(-6.0f32, -2.0f32), (-4.0, 1.0), (5.0, -4.0), (7.0, -1.0), (0.0, -8.0), (2.0, -6.0), (-1.0, 3.0)] {
                    let p = c + Vec2::new(ox, oy);
                    l.ellipsoid(p, Vec2::splat(1.5), &berry);
                    l.set(p.x as i32, p.y as i32 - 1, rgb(0xB8C8F2));
                }
            } else if grown {
                for (ox, oy) in [(-5.0f32, -3.0f32), (4.0, -5.0)] {
                    l.ellipsoid(c + Vec2::new(ox, oy), Vec2::splat(1.2), &Ramp::new(0xF4F0F6));
                }
            }
        }
        // Melon and pumpkin: sprawling vines with big round fruit.
        7 | 9 => {
            let n = if grown { 7 } else { 4 };
            for i in 0..n {
                let a = -std::f32::consts::PI + (i as f32 + 0.5) / n as f32 * std::f32::consts::PI;
                let tip = Vec2::new(cx + a.cos() * 14.0, g - 4.0 + a.sin() * 9.0);
                l.line(Vec2::new(cx, g - 3.0), tip, stalk.base());
                l.ellipsoid(tip, Vec2::new(3.6, 2.8), if i % 2 == 0 { &leafy } else { &deep_leaf });
            }
            if grown {
                let (base_col, size) = if kind == 9 { (0xEE8A2E, if ready { Vec2::new(9.0, 7.0) } else { Vec2::new(4.0, 3.2) }) } else { (0x8CC06A, if ready { Vec2::new(8.4, 6.6) } else { Vec2::new(3.6, 3.0) }) };
                let ramp = Ramp::new(if ready { base_col } else { 0x7DB65A });
                let c = Vec2::new(cx + 2.0, g - size.y - 0.5);
                l.ellipsoid(c, size, &ramp);
                // Ribs (pumpkin) or stripes (melon).
                for k in [-0.55f32, 0.0, 0.55] {
                    let x = c.x + k * size.x;
                    for y in (c.y - size.y * 0.8) as i32..=(c.y + size.y * 0.8) as i32 {
                        l.paint(x as i32, y, if kind == 9 { ramp.shadow() } else { Ramp::new(0x4E8A3E).base() });
                    }
                }
                if kind == 7 && ready {
                    for y in 0..l.h {
                        for x in 0..l.w {
                            if l.get(x, y) == ramp.base() && noise(x, y, 3).is_multiple_of(4) {
                                l.set(x, y, ramp.light());
                            }
                        }
                    }
                }
                l.capsule(c - Vec2::new(0.0, size.y), c - Vec2::new(-1.5, size.y + 3.0), 1.0, &Ramp::new(0x6E8A3A));
            }
        }
        // Sunflower: tall stalk, broad leaves and a big golden head.
        _ => {
            let height = if ready { 34.0 } else if grown { 36.0 } else { 20.0 };
            l.capsule2(Vec2::new(cx, g), Vec2::new(cx + 1.0, g - height), 1.6, 1.1, &stalk);
            for (i, y) in [g - 8.0, g - 15.0, g - 22.0].iter().enumerate() {
                if *y > g - height {
                    let s = if i % 2 == 0 { -1.0 } else { 1.0 };
                    leaf(&mut l, Vec2::new(cx, *y), Vec2::new(cx + s * 10.0, *y - 3.0), 3.6, &leafy);
                }
            }
            let head = Vec2::new(cx + 1.0, g - height - 3.0);
            if ready {
                let petal = Ramp::new(0xF6C531);
                for i in 0..12 {
                    let a = i as f32 / 12.0 * std::f32::consts::TAU;
                    l.ellipsoid(head + Vec2::new(a.cos() * 6.4, a.sin() * 5.6), Vec2::new(2.2, 2.2), &petal);
                }
                let seeds = Ramp::new(0x6E4426);
                l.ellipsoid(head, Vec2::new(4.6, 4.2), &seeds);
                for y in (head.y - 3.0) as i32..=(head.y + 3.0) as i32 {
                    for x in (head.x - 4.0) as i32..=(head.x + 4.0) as i32 {
                        if (x + y) % 2 == 0 {
                            l.paint(x, y, seeds.shadow());
                        }
                    }
                }
            } else if grown {
                l.ellipsoid(head, Vec2::new(3.6, 3.2), &deep_leaf);
                l.ellipsoid(head - Vec2::new(0.0, 1.5), Vec2::new(2.0, 1.4), &Ramp::new(0xE8C04A));
            }
        }
    }
    finish(l, outline)
}

/// Colours of the plant obstacles in one season. Spring and summer are green and in flower;
/// autumn turns them gold and rust; in winter they are dry, flowerless and capped with snow
/// (D-29: only evergreens stay green in winter).
struct Flora {
    weed: [u32; 2],
    weed_heads: u32,
    grass: [u32; 3],
    grass_heads: u32,
    stems: u32,
    petals: Option<[u32; 4]>,
    twig_leaves: Option<[u32; 2]>,
    /// Height multiplier: winter growth is flattened by frost and snow.
    height: f32,
    snow: bool,
}

fn flora(season: Season) -> Flora {
    match season {
        Season::Primavera => Flora {
            weed: [0x4E8C3A, 0x6A9A3A],
            weed_heads: 0xC8B866,
            grass: [0x6AAE4A, 0x4E9440, 0x88BE58],
            grass_heads: 0xD8C67A,
            stems: 0x5E9A44,
            petals: Some([0xF27CA4, 0xF6D547, 0xFFFFFF, 0xB98ADB]),
            twig_leaves: Some([0x7AAA48, 0x9AB050]),
            height: 1.0,
            snow: false,
        },
        Season::Verao => Flora {
            weed: [0x3E7E32, 0x5A8E30],
            weed_heads: 0xD0BC62,
            grass: [0x5AA040, 0x3E8438, 0x78B04A],
            grass_heads: 0xE0CC70,
            stems: 0x4E8A3A,
            petals: Some([0xF25C7C, 0xF6C537, 0xFFFFFF, 0x8A7ADB]),
            twig_leaves: Some([0x5E9A40, 0x7AA048]),
            height: 1.08,
            snow: false,
        },
        Season::Outono => Flora {
            weed: [0x9A963A, 0xB08A36],
            weed_heads: 0x9A7A4A,
            grass: [0xC8A44A, 0xB08A3A, 0xD8BC66],
            grass_heads: 0xA07A44,
            stems: 0x8A8A3A,
            petals: Some([0xE07A3A, 0xB98ADB, 0xF0B040, 0xC85A50]),
            twig_leaves: Some([0xD08A30, 0xB8602A]),
            height: 0.95,
            snow: false,
        },
        Season::Inverno => Flora {
            weed: [0x8A7A5E, 0x9E8C68],
            weed_heads: 0x6E5A44,
            grass: [0xC8B07A, 0xB49A66, 0xD8C690],
            grass_heads: 0x8E7656,
            stems: 0x7E6E56,
            petals: None,
            twig_leaves: None,
            height: 0.72,
            snow: true,
        },
    }
}

/// Dusts the top of every column of the sprite with snow, `depth` pixels deep.
fn snow_cap(l: &mut Layer, depth: i32) {
    let (snow, shade) = (rgb(0xF4F8FF), rgb(0xCFDCEC));
    for x in 0..l.w {
        if let Some(y0) = (0..l.h).find(|&y| l.opaque(x, y)) {
            for d in 0..depth {
                if l.opaque(x, y0 + d) {
                    l.set(x, y0 + d, if d == depth - 1 && depth > 1 { shade } else { snow });
                }
            }
        }
    }
}

/// A low drift of snow around the base of a winter plant, so it sits in the snowy ground.
fn snow_drift(l: &mut Layer, cx: f32, g: f32, rx: f32) {
    l.ellipsoid(Vec2::new(cx, g - 1.6), Vec2::new(rx, 2.2), &Ramp::new(0xEEF3FA));
}

/// Renders field obstacle `kind` (1 weed, 2 stone, 3 branch, 4 ore rock, 5 wildflower, 6 tall
/// grass, 7 egg) as it looks in `season`.
pub fn render_obstacle(kind: u8, season: Season) -> Layer {
    let mut l = Layer::new(OBST_W, OBST_H);
    let g = OBST_H as f32;
    let cx = OBST_W as f32 * 0.5;
    let f = flora(season);
    match kind {
        1 => {
            if f.snow {
                snow_drift(&mut l, cx, g, 9.0);
            }
            let weed = Ramp::new(f.weed[0]);
            let weed2 = Ramp::new(f.weed[1]);
            for i in 0..9 {
                let a = -std::f32::consts::PI + (i as f32 + 0.5) / 9.0 * std::f32::consts::PI;
                let len = (8.0 + (noise(i, 1, 4) % 5) as f32) * f.height;
                let tip = Vec2::new(cx + a.cos() * len, g - 2.0 + a.sin() * len * 1.1);
                leaf(&mut l, Vec2::new(cx, g - 1.5), tip, if f.snow { 1.2 } else { 1.8 }, if i % 3 == 0 { &weed2 } else { &weed });
            }
            for (ox, oy) in [(-3.0f32, -13.0f32), (4.0, -11.0)] {
                l.ellipsoid(Vec2::new(cx + ox, g + oy * f.height), Vec2::new(1.2, 1.6), &Ramp::new(f.weed_heads));
            }
            if f.snow {
                snow_cap(&mut l, 1);
            }
        }
        2 | 4 => {
            let stone = Ramp::new(if kind == 2 { 0x9A9AA2 } else { 0x7E7A86 });
            let r = if kind == 2 { Vec2::new(10.0, 7.0) } else { Vec2::new(13.0, 9.5) };
            let c = Vec2::new(cx, g - r.y - 0.5);
            // Faceted rock: a lit ellipsoid with planar facets.
            for y in (c.y - r.y) as i32..=(c.y + r.y) as i32 {
                for x in (c.x - r.x) as i32..=(c.x + r.x) as i32 {
                    let d = Vec2::new((x as f32 + 0.5 - c.x) / r.x, (y as f32 + 0.5 - c.y) / r.y);
                    let r2 = d.length_squared();
                    let bump = (noise(x / 4, y / 3, 8) % 3) as f32 * 0.04;
                    if r2 > 1.0 - bump {
                        continue;
                    }
                    // Quantise the normal into facets.
                    let fx = (d.x * 2.5).round() / 2.5;
                    let fy = (d.y * 2.5).round() / 2.5;
                    let n = Vec3::new(fx, fy - 0.25, (1.0 - (fx * fx + fy * fy).min(0.95)).sqrt());
                    l.set(x, y, stone.lit(n));
                }
            }
            if kind == 4 {
                let ore = Ramp::new(0xE09048);
                for (ox, oy) in [(-5.0f32, -2.0f32), (3.0, -5.0), (6.0, 1.0), (-1.0, 3.0)] {
                    l.ellipsoid(c + Vec2::new(ox, oy), Vec2::new(1.6, 1.3), &ore);
                    l.set((c.x + ox) as i32 - 1, (c.y + oy) as i32 - 1, rgb(0xFFF0C8));
                }
            } else if !f.snow {
                // Moss on the shaded side (gold in autumn).
                let moss = Ramp::new(if season == Season::Outono { 0x9A9A44 } else { 0x6E9A44 });
                for y in 0..l.h {
                    for x in 0..l.w {
                        if l.opaque(x, y) && (x as f32) > c.x + 2.0 && (y as f32) < c.y && noise(x, y, 17).is_multiple_of(3) {
                            l.set(x, y, moss.base());
                        }
                    }
                }
            }
            if f.snow {
                snow_cap(&mut l, 3);
            }
        }
        3 => {
            let bark = Ramp::new(0x8A5E3A);
            l.capsule2(Vec2::new(cx - 13.0, g - 4.0), Vec2::new(cx + 12.0, g - 7.0), 2.4, 1.8, &bark);
            l.capsule2(Vec2::new(cx + 2.0, g - 5.5), Vec2::new(cx + 7.0, g - 12.0), 1.4, 0.8, &bark);
            if let Some([a, b]) = f.twig_leaves {
                leaf(&mut l, Vec2::new(cx + 7.0, g - 12.0), Vec2::new(cx + 11.0, g - 15.0), 2.0, &Ramp::new(a));
                leaf(&mut l, Vec2::new(cx - 9.0, g - 5.0), Vec2::new(cx - 12.0, g - 10.0), 1.8, &Ramp::new(b));
            }
            // Bark rings at the cut end.
            l.ellipsoid(Vec2::new(cx + 12.0, g - 7.0), Vec2::new(1.4, 1.8), &Ramp::new(0xD8B07A));
            if f.snow {
                snow_cap(&mut l, 2);
            }
        }
        5 => {
            if f.snow {
                snow_drift(&mut l, cx, g, 8.0);
            }
            let stemr = Ramp::new(f.stems);
            for (i, (ox, h)) in [(-6.0f32, 14.0f32), (-1.0, 19.0), (4.0, 15.0), (8.0, 11.0)].iter().enumerate() {
                let top = Vec2::new(cx + ox, g - h * f.height);
                stem(&mut l, Vec2::new(cx + ox * 0.4, g - 1.0), top, &stemr);
                match f.petals {
                    Some(cols) => {
                        leaf(&mut l, Vec2::new(cx + ox * 0.6, g - 5.0), Vec2::new(cx + ox * 0.6 + 4.0, g - 8.0), 1.4, &stemr);
                        let petal = Ramp::new(cols[i % 4]);
                        for k in 0..5 {
                            let a = k as f32 / 5.0 * std::f32::consts::TAU;
                            l.ellipsoid(top + Vec2::new(a.cos() * 2.0, a.sin() * 1.8), Vec2::splat(1.3), &petal);
                        }
                        l.set(top.x as i32, top.y as i32, rgb(0xF2B53A));
                    }
                    // Dried seed heads, no petals.
                    None => l.ellipsoid(top, Vec2::new(1.5, 1.3), &Ramp::new(0x6E5440)),
                }
            }
            if f.snow {
                snow_cap(&mut l, 1);
            }
        }
        6 => {
            if f.snow {
                snow_drift(&mut l, cx, g, 11.0);
            }
            let blades = [Ramp::new(f.grass[0]), Ramp::new(f.grass[1]), Ramp::new(f.grass[2])];
            for i in 0..14 {
                let x = cx - 10.0 + i as f32 * 1.5;
                let h = (12.0 + (noise(i, 2, 9) % 9) as f32) * f.height;
                // Winter stalks are bent over by the snow.
                let lean = ((noise(i, 5, 9) % 7) as f32 - 3.0) * if f.snow { 1.6 } else { 0.9 };
                leaf(&mut l, Vec2::new(x, g), Vec2::new(x + lean, g - h), 1.1, &blades[i as usize % 3]);
                if i % 4 == 1 {
                    l.ellipsoid(Vec2::new(x + lean, g - h - 1.0), Vec2::new(0.9, 1.8), &Ramp::new(f.grass_heads));
                }
            }
            if f.snow {
                snow_cap(&mut l, 1);
            }
        }
        _ => {
            let straw = Ramp::new(0xD9B866);
            l.ellipsoid_tilt(Vec2::new(cx, g - 3.0), Vec2::new(9.0, 3.4), &straw, Vec3::new(0.0, -0.4, 0.0));
            for i in 0..10 {
                let a = i as f32 / 10.0 * std::f32::consts::TAU;
                l.line(Vec2::new(cx + a.cos() * 6.0, g - 3.0 + a.sin() * 2.0), Vec2::new(cx + a.cos() * 10.0, g - 3.5 + a.sin() * 3.0), straw.shadow());
            }
            fruit(&mut l, Vec2::new(cx, g - 7.0), Vec2::new(4.0, 5.0), &Ramp::new(0xF6EEDC));
        }
    }
    finish(l, rgb(0x2A2A2A))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_crop_stage_and_obstacle_draws_something() {
        for kind in 0..12u8 {
            let mut prev = 0;
            for stage in 0..4u8 {
                let n = render_crop(kind, stage).opaque_count();
                assert!(n > 40, "crop {kind} stage {stage}");
                if stage == 1 {
                    prev = n;
                }
                if stage == 3 {
                    assert!(n >= prev / 2, "crop {kind} shrinks when ready");
                }
            }
        }
        for season in [Season::Primavera, Season::Verao, Season::Outono, Season::Inverno] {
            for o in 1..=7u8 {
                assert!(render_obstacle(o, season).opaque_count() > 40, "obstacle {o} in {season:?}");
            }
        }
    }

    /// Pixels a viewer reads as fresh green foliage or as a flower petal.
    fn green_and_petals(l: &Layer) -> (usize, usize) {
        let (mut green, mut petals) = (0, 0);
        for y in 0..l.h {
            for x in 0..l.w {
                let [r, g, b, a] = l.get(x, y);
                if a == 0 {
                    continue;
                }
                let (r, g, b) = (r as i32, g as i32, b as i32);
                if g > r + 24 && g > b + 24 {
                    green += 1;
                }
                // Pink, magenta, violet and saturated yellow blooms.
                if (r > 200 && b > 120 && g < 170) || (b > g + 40 && r > g + 20) || (r > 220 && g > 190 && b < 110) {
                    petals += 1;
                }
            }
        }
        (green, petals)
    }

    #[test]
    fn plants_are_green_in_spring_and_dry_without_flowers_in_winter() {
        for o in [1u8, 3, 5, 6] {
            let (spring_green, _) = green_and_petals(&render_obstacle(o, Season::Primavera));
            let (winter_green, winter_petals) = green_and_petals(&render_obstacle(o, Season::Inverno));
            assert!(spring_green > 10, "obstacle {o} should be green in spring");
            assert_eq!(winter_green, 0, "obstacle {o} is still green in winter");
            assert_eq!(winter_petals, 0, "obstacle {o} still flowers in winter");
        }
        let (_, spring_petals) = green_and_petals(&render_obstacle(5, Season::Primavera));
        assert!(spring_petals > 10, "wildflowers bloom in spring");
        // Autumn turns them: much less green than spring.
        for o in [1u8, 6] {
            let (spring, _) = green_and_petals(&render_obstacle(o, Season::Primavera));
            let (autumn, _) = green_and_petals(&render_obstacle(o, Season::Outono));
            assert!(autumn * 4 < spring, "obstacle {o}: autumn {autumn} vs spring {spring}");
        }
    }
}
