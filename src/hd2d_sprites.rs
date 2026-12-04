//! Transparent RGBA sprite & texture-atlas builders that reuse the procedural
//! pixel-art routines in `crate::render` without duplicating artwork or touching
//! the 2D software framebuffer.

use crate::npcs::{NPCS, NPC_COUNT};
use crate::render::{
    draw_animal, draw_crop_sprite, draw_humanoid, draw_tool_swing, hex, render_item_icon_buf,
    Canvas,
};
use crate::types::{
    item_is_tool, Animal, AnimalKind, CropKind, CROP_COUNT,
};

/// Converts packed little-endian ABGR `u32` pixels into `[R, G, B, A]` byte Vec,
/// stripping baked 2D ground-shadow pixels (`alpha < 120`) so 3D shadows ground the sprite naturally.
fn pack_rgba_bytes(words: &[u32], strip_soft_shadow: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(words.len() * 4);
    for &px in words {
        let a = ((px >> 24) & 0xFF) as u8;
        if a == 0 || (strip_soft_shadow && a < 120) {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            out.push((px & 0xFF) as u8);
            out.push(((px >> 8) & 0xFF) as u8);
            out.push(((px >> 16) & 0xFF) as u8);
            out.push(a);
        }
    }
    out
}

/// Renders a single `40x40` transparent RGBA frame of the farmer (feet anchored at y = 38),
/// optionally including an active tool swing frame.
pub const PLAYER_CELL_W: usize = 40;
pub const PLAYER_CELL_H: usize = 40;

pub fn render_farmer_cell(
    dir: u8,
    walk_frame: u8,
    held_item: u16,
    tool_tier: u8,
    swing_progress: Option<f32>,
) -> Vec<u8> {
    let mut buf = [0u32; PLAYER_CELL_W * PLAYER_CELL_H];
    {
        let mut cv = Canvas {
            buf: &mut buf,
            w: PLAYER_CELL_W as i32,
            h: PLAYER_CELL_H as i32,
        };
        // In draw_humanoid(sx, sy): boots bottom is at sy + 14.
        // Setting sx = 12, sy = 24 places feet center at (20, 38)!
        let sx = 12;
        let sy = 24;
        draw_humanoid(
            &mut cv,
            sx,
            sy,
            dir,
            walk_frame,
            hex(0xFFDBBE),
            hex(0x734629),
            hex(0x3B6EC2),
            hex(0xD94848),
            true,
        );
        if let Some(prog) = swing_progress {
            if item_is_tool(held_item) {
                draw_tool_swing(&mut cv, sx, sy, dir, held_item, tool_tier, prog);
            }
        }
    }
    pack_rgba_bytes(&buf, true)
}

/// Renders a `24x28` transparent RGBA sprite for any crop (`0..12`) at stage `0..=3`
/// with base anchored at the bottom of the cell (`y = 27`).
pub const CROP_CELL_W: usize = 24;
pub const CROP_CELL_H: usize = 28;

pub fn render_crop_atlas() -> (Vec<u8>, u32, u32) {
    // 12 columns (CropKind) x 4 rows (stages 0..=3)
    let cols = CROP_COUNT;
    let rows = 4usize;
    let atlas_w = cols * CROP_CELL_W;
    let atlas_h = rows * CROP_CELL_H;
    let mut words = vec![0u32; atlas_w * atlas_h];

    for col in 0..cols {
        if let Some(kind) = CropKind::from_u8(col as u8) {
            for stage in 0..rows {
                let mut cell = [0u32; CROP_CELL_W * CROP_CELL_H];
                {
                    let mut cv = Canvas {
                        buf: &mut cell,
                        w: CROP_CELL_W as i32,
                        h: CROP_CELL_H as i32,
                    };
                    // Tall crops (Corn, Sunflower, Tomato) extend up to sy - 6;
                    // placing sy = 13 puts their base cleanly at y = 26..27!
                    // Pass tick = 15 so the 2D HUD sparkle dot isn't statically baked into the 3D sprite.
                    draw_crop_sprite(&mut cv, 4, 13, kind, stage as u8, 15);
                }
                let ox = col * CROP_CELL_W;
                let oy = stage * CROP_CELL_H;
                for y in 0..CROP_CELL_H {
                    for x in 0..CROP_CELL_W {
                        words[(oy + y) * atlas_w + (ox + x)] = cell[y * CROP_CELL_W + x];
                    }
                }
            }
        }
    }

    (pack_rgba_bytes(&words, true), atlas_w as u32, atlas_h as u32)
}

/// Renders a `24x24` transparent RGBA sprite for Farm Obstacles:
/// `1=weed, 2=stone, 3=branch, 4=ore_rock, 5=wildflower, 6=tall_grass, 7=egg`
pub fn render_obstacle_sprite(obstacle: u8) -> (Vec<u8>, u32, u32) {
    let w = 24usize;
    let h = 24usize;
    let mut buf = vec![0u32; w * h];
    {
        let mut cv = Canvas {
            buf: &mut buf,
            w: w as i32,
            h: h as i32,
        };
        let mut plot = crate::types::FarmPlot::default();
        plot.obstacle = obstacle;
        crate::render::draw_farm_plot(&mut cv, 4, 9, &plot, 0, 0);
    }
    (pack_rgba_bytes(&buf, true), w as u32, h as u32)
}

/// Renders a `28x24` transparent RGBA sprite for an Animal (Chicken, Cow, Sheep).
pub fn render_animal_sprite(kind: AnimalKind, facing_right: bool, bob_frame: bool, wool_ready: bool) -> (Vec<u8>, u32, u32) {
    let w = 28usize;
    let h = 24usize;
    let mut buf = vec![0u32; w * h];
    {
        let mut cv = Canvas {
            buf: &mut buf,
            w: w as i32,
            h: h as i32,
        };
        let dummy = Animal {
            kind,
            name: "",
            map: crate::types::MapId::Farm,
            x: 0.0,
            y: 0.0,
            vx: if bob_frame { 1.0 } else { 0.0 },
            vy: 0.0,
            dir: if facing_right { 3 } else { 2 },
            move_timer: 1.0,
            anim_phase: if bob_frame { 1.0 } else { 0.0 },
            fed_today: true,
            petted_today: true,
            product_ready: false,
            wool_days: if wool_ready { 0 } else { 2 },
            affection: 200,
            emote_timer: 0.0,
            emote_kind: 0,
        };
        // Feet end around sy + 15 -> sy = 8 anchors feet at y = 23!
        draw_animal(&mut cv, 6, 8, &dummy, 1);
    }
    (pack_rgba_bytes(&buf, true), w as u32, h as u32)
}

/// Renders a `28x32` transparent RGBA sprite for an NPC (`0..NPC_COUNT`).
pub fn render_npc_sprite(npc_id: usize, dir: u8, walk_frame: u8) -> (Vec<u8>, u32, u32) {
    let w = 28usize;
    let h = 32usize;
    let mut buf = vec![0u32; w * h];
    let def = &NPCS[npc_id.min(NPC_COUNT - 1)];
    {
        let mut cv = Canvas {
            buf: &mut buf,
            w: w as i32,
            h: h as i32,
        };
        draw_humanoid(
            &mut cv,
            6,
            17,
            dir,
            walk_frame,
            hex(def.skin_color & 0xFFFFFF),
            hex(def.hair_color & 0xFFFFFF),
            hex(def.outfit_color & 0xFFFFFF),
            hex(def.accent_color & 0xFFFFFF),
            false,
        );
    }
    (pack_rgba_bytes(&buf, true), w as u32, h as u32)
}

/// Renders a `16x16` transparent RGBA item icon for HUD hotbar slots.
pub fn render_item_icon_rgba(item: u16, tool_tier: u8) -> [u8; 16 * 16 * 4] {
    let mut words = [0u32; 256];
    render_item_icon_buf(&mut words, item, tool_tier);
    let vec = pack_rgba_bytes(&words, false);
    let mut out = [0u8; 16 * 16 * 4];
    out.copy_from_slice(&vec);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ITEM_HOE;

    #[test]
    fn transparent_sprites_preserve_alpha_and_strip_ground_shadow() {
        let farmer = render_farmer_cell(0, 0, ITEM_HOE, 1, Some(0.5));
        assert_eq!(farmer.len(), PLAYER_CELL_W * PLAYER_CELL_H * 4);
        // Top-left corner must be completely transparent
        assert_eq!(&farmer[0..4], &[0, 0, 0, 0]);
        // Center body must have opaque pixels
        let opaque_count = farmer.chunks_exact(4).filter(|px| px[3] == 255).count();
        assert!(opaque_count > 80, "farmer sprite should contain crisp opaque pixels");

        let (crop_atlas, aw, ah) = render_crop_atlas();
        assert_eq!(aw as usize, CROP_COUNT * CROP_CELL_W);
        assert_eq!(ah as usize, 4 * CROP_CELL_H);
        assert_eq!(crop_atlas.len(), (aw * ah * 4) as usize);
    }
}
