//! Procedural pixel art for the HD-2D renderer: layered humanoids (farmer and villagers) with a
//! 3D skeleton, hand tools, animals and crops, all shaded per pixel from one key light and
//! quantised to hue-shifted ramps. Frames are rendered on demand and cached by the caller.
//!
//! `--sprite-sheet <dir>` writes every clip of every character as PNG contact sheets for review.

pub mod anim;
pub mod canvas;
pub mod creatures;
pub mod crops;
pub mod humanoid;
pub mod looks;
pub mod tools;

use fazendinha_wasm::types::Season;
use std::path::Path;

pub use anim::{Clip, Extra};
pub use humanoid::{Look, CELL_H, CELL_W, FEET_Y};

use canvas::{encode_png, rgb, Layer};

/// Renders one frame of a humanoid clip.
pub fn render_humanoid(look: &Look, clip: Clip, frame: u8, dir: u8, extra: Extra) -> Layer {
    let pose = anim::pose(clip, frame, dir, extra);
    humanoid::render(look, &pose)
}

/// Pastes `src` into `dst` at `(ox, oy)` scaled by `k` (nearest), over a flat background.
fn blit(dst: &mut [u8], dw: usize, src: &Layer, ox: usize, oy: usize, k: usize) {
    for y in 0..src.h as usize {
        for x in 0..src.w as usize {
            let p = src.px[y * src.w as usize + x];
            if p[3] == 0 {
                continue;
            }
            for sy in 0..k {
                for sx in 0..k {
                    let i = ((oy + y * k + sy) * dw + ox + x * k + sx) * 4;
                    if i + 3 < dst.len() {
                        let a = p[3] as f32 / 255.0;
                        for c in 0..3 {
                            dst[i + c] = (dst[i + c] as f32 * (1.0 - a) + p[c] as f32 * a).round() as u8;
                        }
                    }
                }
            }
        }
    }
}

/// A contact sheet: one row per entry, one column per frame, upscaled `k` times.
pub fn sheet(rows: &[Vec<Layer>], k: usize) -> (u32, u32, Vec<u8>) {
    let cw = rows.iter().flat_map(|r| r.iter()).map(|l| l.w).max().unwrap_or(1) as usize;
    let ch = rows.iter().flat_map(|r| r.iter()).map(|l| l.h).max().unwrap_or(1) as usize;
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
    let (w, h) = (cols * cw * k, rows.len() * ch * k);
    let mut out = vec![0u8; w * h * 4];
    let bg_a = rgb(0x86AD5E);
    let bg_b = rgb(0x7BA155);
    for y in 0..h {
        for x in 0..w {
            let col = ((x / (cw * k)) + (y / (ch * k))) % 2;
            let bg = if col == 0 { bg_a } else { bg_b };
            let i = (y * w + x) * 4;
            out[i..i + 4].copy_from_slice(&bg);
        }
    }
    for (r, row) in rows.iter().enumerate() {
        for (c, l) in row.iter().enumerate() {
            blit(&mut out, w, l, c * cw * k, r * ch * k, k);
        }
    }
    (w as u32, h as u32, out)
}

pub fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, encode_png(w, h, rgba))
}

/// Writes the review sheets into `dir`.
pub fn export_sheets(dir: &Path) -> std::io::Result<Vec<String>> {
    std::fs::create_dir_all(dir)?;
    let mut written = Vec::new();
    let farmer = Look::farmer();
    let groups: [(&str, &[Clip]); 4] = [
        ("moves", &[Clip::Idle, Clip::Walk, Clip::Interact, Clip::Eat, Clip::Plant, Clip::Harvest]),
        ("tools", &[Clip::Hoe, Clip::Axe, Clip::Pickaxe, Clip::Scythe, Clip::Water]),
        ("fishing", &[Clip::Cast, Clip::FishWait, Clip::FishBite, Clip::FishReel, Clip::Catch]),
        ("care", &[Clip::Care, Clip::Shear, Clip::Milk]),
    ];
    for (name, clips) in groups {
        for dir_i in 0..4u8 {
            let rows: Vec<Vec<Layer>> = clips
                .iter()
                .map(|&clip| (0..clip.frames().len() as u8).map(|f| render_humanoid(&farmer, clip, f, dir_i, Extra { tier: 1, blink: false })).collect())
                .collect();
            let (w, h, px) = sheet(&rows, 3);
            let file = format!("farmer_{name}_dir{dir_i}.png");
            write_png(&dir.join(&file), w, h, &px)?;
            written.push(file);
        }
    }
    // Villagers: idle in the four directions plus two walk frames.
    let npcs: Vec<Vec<Layer>> = (0..fazendinha_wasm::npcs::NPC_COUNT)
        .map(|id| {
            let look = looks::npc_look(id);
            let mut row: Vec<Layer> = [0u8, 3, 1, 2].iter().map(|&d| render_humanoid(&look, Clip::Idle, 0, d, Extra::default())).collect();
            row.push(render_humanoid(&look, Clip::Walk, 2, 3, Extra::default()));
            row.push(render_humanoid(&look, Clip::Walk, 6, 0, Extra::default()));
            row
        })
        .collect();
    let (w, h, px) = sheet(&npcs, 3);
    write_png(&dir.join("villagers.png"), w, h, &px)?;
    written.push("villagers.png".into());
    // Animals: every act and frame, both facings (sheep with and without wool).
    let mut beasts: Vec<Vec<Layer>> = Vec::new();
    for (sp, wool) in [(creatures::Species::Cow, true), (creatures::Species::Sheep, true), (creatures::Species::Sheep, false), (creatures::Species::Chicken, true)] {
        for right in [false, true] {
            let mut row = Vec::new();
            for act in creatures::Act::ALL {
                for f in 0..act.frames() {
                    row.push(creatures::render(sp, act, f, right, wool, 0));
                }
            }
            beasts.push(row);
        }
    }
    let (w, h, px) = sheet(&beasts, 3);
    write_png(&dir.join("animals.png"), w, h, &px)?;
    written.push("animals.png".into());
    // Crops: one row per crop, four stages; then the obstacles.
    let mut field: Vec<Vec<Layer>> = (0..12u8).map(|k| (0..4u8).map(|s| crops::render_crop(k, s)).collect()).collect();
    for season in [Season::Primavera, Season::Verao, Season::Outono, Season::Inverno] {
        field.push((1..=7u8).map(|o| crops::render_obstacle(o, season)).collect());
    }
    let (w, h, px) = sheet(&field, 3);
    write_png(&dir.join("crops.png"), w, h, &px)?;
    written.push("crops.png".into());
    // Close-ups at 6x to judge the pixel work itself.
    let e = Extra { tier: 1, blink: false };
    let close = vec![
        vec![render_humanoid(&farmer, Clip::Idle, 0, 0, e), render_humanoid(&farmer, Clip::Idle, 0, 3, e), render_humanoid(&farmer, Clip::Idle, 0, 1, e)],
        vec![render_humanoid(&farmer, Clip::Hoe, 2, 0, e), render_humanoid(&farmer, Clip::Hoe, 4, 0, e), render_humanoid(&farmer, Clip::Hoe, 4, 3, e)],
    ];
    let (w, h, px) = sheet(&close, 6);
    write_png(&dir.join("farmer_closeup.png"), w, h, &px)?;
    written.push("farmer_closeup.png".into());
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_clip_renders_in_every_direction() {
        let look = Look::farmer();
        for clip in Clip::ALL {
            for dir in 0..4u8 {
                for f in 0..clip.frames().len() as u8 {
                    let l = render_humanoid(&look, clip, f, dir, Extra { tier: 3, blink: false });
                    assert!(l.opaque_count() > 500, "{clip:?} dir {dir} frame {f} is nearly empty");
                }
            }
        }
    }

    #[test]
    fn tool_impact_lands_after_a_visible_anticipation() {
        for clip in [Clip::Hoe, Clip::Axe, Clip::Pickaxe, Clip::Scythe] {
            let t = clip.impact_time();
            assert!((0.15..0.3).contains(&t), "{clip:?} impact at {t}");
            assert!(clip.duration() < 0.5, "{clip:?} too long");
        }
    }

    #[test]
    fn arms_follow_the_tool_through_the_swing() {
        // The right hand stays on the handle at every frame of every tool clip.
        for clip in [Clip::Hoe, Clip::Axe, Clip::Pickaxe, Clip::Scythe, Clip::Cast, Clip::FishReel] {
            for f in 0..clip.frames().len() as u8 {
                let p = anim::pose(clip, f, 0, Extra::default());
                let t = p.tool.expect("tool clip without a tool");
                assert!((p.hand_r - t.grip).length() < 0.01);
            }
        }
        // And the hands really travel: raised above the head, then down at the ground.
        let hi = anim::pose(Clip::Hoe, 2, 0, Extra::default());
        let lo = anim::pose(Clip::Hoe, 4, 0, Extra::default());
        assert!(hi.hand_r.y > 30.0 && lo.hand_r.y < 14.0);
    }
}
