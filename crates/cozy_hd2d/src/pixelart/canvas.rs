//! Pixel canvas used by every procedural sprite of the HD-2D renderer.
//!
//! Shapes are drawn as *volumes* (ellipsoids, capsules, cylinders) and shaded per pixel from a
//! single key light (upper left, towards the viewer), then quantised to a five-step hue-shifted
//! ramp. Each body part is drawn on its own [`Layer`], outlined in a darker tone of its own ramp
//! ("selective outline") and composited back to front, which gives the hand-shaded look of
//! commercial pixel art without hand-placing every pixel.

use bevy::math::{Vec2, Vec3};

pub type Px = [u8; 4];

pub const CLEAR: Px = [0, 0, 0, 0];

/// Key light in canvas space: x right, y down, z towards the viewer.
pub fn light_dir() -> Vec3 {
    Vec3::new(-0.52, -0.68, 0.52).normalize()
}

pub fn rgb(hex: u32) -> Px {
    [((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8, 255]
}

pub fn mix(a: Px, b: Px, t: f32) -> Px {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2]), l(a[3], b[3])]
}

pub fn scale(a: Px, k: f32) -> Px {
    let s = |x: u8| (x as f32 * k).round().clamp(0.0, 255.0) as u8;
    [s(a[0]), s(a[1]), s(a[2]), a[3]]
}

fn to_hsl(p: Px) -> (f32, f32, f32) {
    let r = p[0] as f32 / 255.0;
    let g = p[1] as f32 / 255.0;
    let b = p[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-5 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    (h, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> Px {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    let q = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    [q(r), q(g), q(b), 255]
}

/// Moves hue `h` towards `target` by at most `amount` degrees along the shortest arc.
fn hue_towards(h: f32, target: f32, amount: f32) -> f32 {
    let mut d = (target - h).rem_euclid(360.0);
    if d > 180.0 {
        d -= 360.0;
    }
    h + d.clamp(-amount, amount)
}

/// Six tones of one material: outline, deep shadow, shadow, base, light, highlight.
/// Shadows drift towards blue-violet and lights towards warm yellow (hue shifting), the way
/// pixel artists build ramps, so shading never turns muddy.
#[derive(Clone, Copy, Debug)]
pub struct Ramp(pub [Px; 6]);

impl Ramp {
    pub fn new(base_hex: u32) -> Self {
        Self::from_px(rgb(base_hex))
    }

    pub fn from_px(base: Px) -> Self {
        let (h, s, l) = to_hsl(base);
        let cool = 235.0;
        let warm = 52.0;
        let tone = |dl: f32, dh: f32, target: f32, ds: f32| from_hsl(hue_towards(h, target, dh), (s + ds).clamp(0.0, 1.0), (l + dl).clamp(0.02, 0.98));
        let outline = {
            let (oh, os, ol) = (hue_towards(h, 285.0, 26.0), (s * 0.55 + 0.12).min(0.6), (l * 0.30).clamp(0.06, 0.18));
            from_hsl(oh, os, ol)
        };
        let lum = |p: Px| p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32;
        // Near-white bases cannot get lighter: keep the lights at least as bright as the base.
        let lighter = |p: Px| if lum(p) < lum(base) { base } else { p };
        let deep = tone(-0.26 * (0.6 + l), 16.0, cool, 0.06);
        // Near-black bases: the outline must never be lighter than the deepest shade.
        let outline = if lum(outline) > lum(deep) { deep } else { outline };
        Ramp([
            outline,
            deep,
            tone(-0.13 * (0.6 + l), 9.0, cool, 0.04),
            base,
            lighter(tone(0.10 * (1.2 - l), 6.0, warm, -0.02)),
            lighter(tone(0.20 * (1.25 - l), 12.0, warm, -0.10)),
        ])
    }

    pub fn outline(&self) -> Px {
        self.0[0]
    }
    pub fn deep(&self) -> Px {
        self.0[1]
    }
    pub fn shadow(&self) -> Px {
        self.0[2]
    }
    pub fn base(&self) -> Px {
        self.0[3]
    }
    pub fn light(&self) -> Px {
        self.0[4]
    }
    pub fn hi(&self) -> Px {
        self.0[5]
    }

    /// Tone for a surface normal (canvas space).
    pub fn lit(&self, n: Vec3) -> Px {
        self.0[shade_index(n)]
    }
}

/// Quantises the key-light term into ramp indices 1..=5 (0 is the outline).
pub fn shade_index(n: Vec3) -> usize {
    let i = n.normalize_or_zero().dot(light_dir());
    if i > 0.80 {
        5
    } else if i > 0.42 {
        4
    } else if i > -0.06 {
        3
    } else if i > -0.48 {
        2
    } else {
        1
    }
}

/// One drawing surface (also used as the final canvas).
#[derive(Clone)]
pub struct Layer {
    pub w: i32,
    pub h: i32,
    pub px: Vec<Px>,
}

impl Layer {
    pub fn new(w: i32, h: i32) -> Self {
        Self { w, h, px: vec![CLEAR; (w * h) as usize] }
    }

    #[inline]
    pub fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }

    #[inline]
    pub fn get(&self, x: i32, y: i32) -> Px {
        if self.inside(x, y) {
            self.px[(y * self.w + x) as usize]
        } else {
            CLEAR
        }
    }

    #[inline]
    pub fn opaque(&self, x: i32, y: i32) -> bool {
        self.get(x, y)[3] > 0
    }

    #[inline]
    pub fn set(&mut self, x: i32, y: i32, c: Px) {
        if self.inside(x, y) {
            let i = (y * self.w + x) as usize;
            if c[3] == 255 || self.px[i][3] == 0 {
                self.px[i] = c;
            } else if c[3] > 0 {
                let a = c[3] as f32 / 255.0;
                let mut m = mix(self.px[i], c, a);
                m[3] = self.px[i][3].max(c[3]);
                self.px[i] = m;
            }
        }
    }

    /// Sets a pixel only where the layer already has paint (details inside a shape).
    #[inline]
    pub fn paint(&mut self, x: i32, y: i32, c: Px) {
        if self.opaque(x, y) {
            self.set(x, y, c);
        }
    }

    pub fn hline(&mut self, x0: i32, x1: i32, y: i32, c: Px) {
        for x in x0.min(x1)..=x0.max(x1) {
            self.set(x, y, c);
        }
    }

    /// Bresenham line.
    pub fn line(&mut self, a: Vec2, b: Vec2, c: Px) {
        let (mut x0, mut y0) = (a.x.floor() as i32, a.y.floor() as i32);
        let (x1, y1) = (b.x.floor() as i32, b.y.floor() as i32);
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.set(x0, y0, c);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    /// Shaded ellipsoid (the workhorse for heads, bodies, wool puffs and fruit).
    pub fn ellipsoid(&mut self, c: Vec2, r: Vec2, ramp: &Ramp) {
        self.ellipsoid_tilt(c, r, ramp, Vec3::ZERO);
    }

    /// Ellipsoid whose normals are bent by `bias` (e.g. a flatter top, a rounder belly).
    pub fn ellipsoid_tilt(&mut self, c: Vec2, r: Vec2, ramp: &Ramp, bias: Vec3) {
        let (x0, x1) = ((c.x - r.x).floor() as i32 - 1, (c.x + r.x).ceil() as i32 + 1);
        let (y0, y1) = ((c.y - r.y).floor() as i32 - 1, (c.y + r.y).ceil() as i32 + 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = Vec2::new((x as f32 + 0.5 - c.x) / r.x.max(0.3), (y as f32 + 0.5 - c.y) / r.y.max(0.3));
                let r2 = d.length_squared();
                if r2 <= 1.0 {
                    let n = Vec3::new(d.x, d.y, (1.0 - r2).sqrt()) + bias;
                    self.set(x, y, ramp.lit(n));
                }
            }
        }
    }

    /// Shaded capsule between `a` and `b` (limbs, handles, stems), radius in pixels.
    pub fn capsule(&mut self, a: Vec2, b: Vec2, r: f32, ramp: &Ramp) {
        self.capsule2(a, b, r, r, ramp);
    }

    /// Capsule tapering from `ra` at `a` to `rb` at `b`.
    pub fn capsule2(&mut self, a: Vec2, b: Vec2, ra: f32, rb: f32, ramp: &Ramp) {
        let rmax = ra.max(rb);
        let (x0, x1) = ((a.x.min(b.x) - rmax).floor() as i32 - 1, (a.x.max(b.x) + rmax).ceil() as i32 + 1);
        let (y0, y1) = ((a.y.min(b.y) - rmax).floor() as i32 - 1, (a.y.max(b.y) + rmax).ceil() as i32 + 1);
        let ab = b - a;
        let len2 = ab.length_squared().max(1e-4);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
                let q = a + ab * t;
                let r = ra + (rb - ra) * t;
                let d = (p - q) / r.max(0.3);
                let r2 = d.length_squared();
                if r2 <= 1.0 {
                    self.set(x, y, ramp.lit(Vec3::new(d.x, d.y, (1.0 - r2).sqrt())));
                }
            }
        }
    }

    /// Axis-aligned rounded block shaded like a vertical cylinder (torsos, barrels, boots).
    pub fn cylinder(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, round: f32, ramp: &Ramp) {
        let cx = (x0 + x1) * 0.5;
        let hw = (x1 - x0) * 0.5;
        for y in y0.floor() as i32..y1.ceil() as i32 {
            for x in x0.floor() as i32..x1.ceil() as i32 {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                if px < x0 || px > x1 || py < y0 || py > y1 {
                    continue;
                }
                // Rounded corners.
                let cxr = (px - (x0 + round)).min(0.0).abs().max((px - (x1 - round)).max(0.0));
                let cyr = (py - (y0 + round)).min(0.0).abs().max((py - (y1 - round)).max(0.0));
                if round > 0.0 && cxr * cxr + cyr * cyr > round * round {
                    continue;
                }
                let dx = ((px - cx) / hw.max(0.5)).clamp(-1.0, 1.0);
                let top = ((y0 + 1.5 - py) / 1.5).clamp(0.0, 1.0);
                let bottom = ((py - (y1 - 1.5)) / 1.5).clamp(0.0, 1.0);
                let n = Vec3::new(dx, -top * 0.8 + bottom * 0.7, (1.0 - dx * dx).max(0.0).sqrt());
                self.set(x, y, ramp.lit(n));
            }
        }
    }

    /// Filled convex or concave polygon (even-odd rule), flat colour.
    pub fn poly(&mut self, pts: &[Vec2], col: Px) {
        if pts.len() < 3 {
            return;
        }
        let y0 = pts.iter().map(|p| p.y).fold(f32::MAX, f32::min).floor() as i32;
        let y1 = pts.iter().map(|p| p.y).fold(f32::MIN, f32::max).ceil() as i32;
        let mut xs: Vec<f32> = Vec::with_capacity(8);
        for y in y0..=y1 {
            let sy = y as f32 + 0.5;
            xs.clear();
            for i in 0..pts.len() {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                if (a.y <= sy && b.y > sy) || (b.y <= sy && a.y > sy) {
                    xs.push(a.x + (sy - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            for pair in xs.chunks(2) {
                if pair.len() == 2 {
                    let xa = (pair[0] - 0.5).ceil() as i32;
                    let xb = (pair[1] - 0.5).floor() as i32;
                    for x in xa..=xb {
                        self.set(x, y, col);
                    }
                }
            }
        }
    }

    /// Outline whose colour follows the neighbouring paint (selective outline / "sel-out"):
    /// darker and cooler on the shadow side, softer on the lit side.
    pub fn sel_outline(&mut self, dark: Px) {
        let snapshot = self.px.clone();
        let w = self.w;
        let h = self.h;
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                if snapshot[i][3] > 0 {
                    continue;
                }
                let mut found: Option<Px> = None;
                let mut lit_side = false;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w || ny >= h {
                        continue;
                    }
                    let p = snapshot[(ny * w + nx) as usize];
                    if p[3] > 0 {
                        found = Some(p);
                        // Paint to the right/below means this outline pixel sits on the lit side.
                        lit_side |= dx > 0 || dy > 0;
                    }
                }
                if let Some(p) = found {
                    let k = if lit_side { 0.42 } else { 0.72 };
                    self.px[i] = mix(scale(p, 0.55), dark, k);
                }
            }
        }
    }

    /// Composites `src` over `self` (straight alpha).
    pub fn over(&mut self, src: &Layer) {
        for (d, s) in self.px.iter_mut().zip(src.px.iter()) {
            if s[3] == 0 {
                continue;
            }
            if s[3] == 255 || d[3] == 0 {
                *d = *s;
            } else {
                let a = s[3] as f32 / 255.0;
                let mut m = mix(*d, *s, a);
                m[3] = d[3].max(s[3]);
                *d = m;
            }
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            if p[3] == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                out.extend_from_slice(p);
            }
        }
        out
    }

    #[cfg(test)]
    pub fn opaque_count(&self) -> usize {
        self.px.iter().filter(|p| p[3] > 0).count()
    }
}

/// Deterministic per-pixel hash for texture noise (straw weave, wool, dirt).
pub fn noise(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ seed.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// Minimal PNG encoder (stored deflate blocks) used to export sprite sheets for review.
pub fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = Vec::with_capacity(4 + data.len());
        body.extend_from_slice(kind);
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    let mut raw = Vec::with_capacity((w * h * 4 + h) as usize);
    for y in 0..h as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w as usize * 4..(y + 1) * w as usize * 4]);
    }
    let mut z = vec![0x78, 0x01];
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in &raw {
        a = (a + byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    let mut chunks = raw.chunks(65_535).peekable();
    while let Some(block) = chunks.next() {
        z.push(if chunks.peek().is_none() { 1 } else { 0 });
        let len = block.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramps_get_darker_towards_the_outline_and_lighter_towards_the_highlight() {
        for hex in [0x3B6EC2, 0xD94848, 0xE8C15A, 0x9BA4B5, 0xFFFFFF, 0x202020] {
            let r = Ramp::new(hex);
            let lum = |p: Px| p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32;
            for i in 0..5 {
                assert!(lum(r.0[i]) <= lum(r.0[i + 1]) + 30, "{hex:06X}: tone {i} brighter than {}", i + 1);
            }
        }
    }

    #[test]
    fn png_has_signature_and_chunks() {
        let png = encode_png(2, 2, &[255; 16]);
        assert_eq!(&png[1..4], b"PNG");
        assert!(png.windows(4).any(|w| w == b"IEND"));
    }
}
