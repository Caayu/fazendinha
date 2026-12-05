use crate::npcs::*;

mod frame;
use crate::types::*;
use crate::tiles::{self, obstacle};

#[inline(always)]
pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16) | ((a as u32) << 24)
}

#[inline(always)]
pub const fn hex(rgb: u32) -> u32 {
    let r = ((rgb >> 16) & 0xFF) as u8;
    let g = ((rgb >> 8) & 0xFF) as u8;
    let b = (rgb & 0xFF) as u8;
    rgba(r, g, b, 255)
}

#[inline(always)]
pub fn darken(c: u32, num: u32, den: u32) -> u32 {
    let r = ((c & 0xFF) * num / den).min(255);
    let g = (((c >> 8) & 0xFF) * num / den).min(255);
    let b = (((c >> 16) & 0xFF) * num / den).min(255);
    let a = (c >> 24) & 0xFF;
    r | (g << 8) | (b << 16) | (a << 24)
}

#[inline(always)]
pub fn blend(dst: u32, src: u32, alpha: u32) -> u32 {
    let inv = 256 - alpha;
    let r = (((dst & 0xFF) * inv + (src & 0xFF) * alpha) >> 8).min(255);
    let g = ((((dst >> 8) & 0xFF) * inv + ((src >> 8) & 0xFF) * alpha) >> 8).min(255);
    let b = ((((dst >> 16) & 0xFF) * inv + ((src >> 16) & 0xFF) * alpha) >> 8).min(255);
    rgba(r as u8, g as u8, b as u8, 255)
}

pub struct Canvas<'a> {
    pub buf: &'a mut [u32],
    pub w: i32,
    pub h: i32,
}

impl<'a> Canvas<'a> {
    #[inline(always)]
    pub fn pset(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let a = (c >> 24) & 0xFF;
            let idx = (y * self.w + x) as usize;
            if a == 255 || (a > 0 && (self.buf[idx] >> 24) == 0) {
                self.buf[idx] = c;
            } else if a > 0 {
                self.buf[idx] = blend(self.buf[idx], c, a);
            }
        }
    }

    #[inline(always)]
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let a = (c >> 24) & 0xFF;
        for py in y0..y1 {
            let row = (py * self.w) as usize;
            for px in x0..x1 {
                let idx = row + px as usize;
                if a == 255 || (a > 0 && (self.buf[idx] >> 24) == 0) {
                    self.buf[idx] = c;
                } else if a > 0 {
                    self.buf[idx] = blend(self.buf[idx], c, a);
                }
            }
        }
    }

    pub fn rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.rect(x, y, w, 1, c);
        self.rect(x, y + h - 1, w, 1, c);
        self.rect(x, y, 1, h, c);
        self.rect(x + w - 1, y, 1, h, c);
    }

    pub fn ellipse_shadow(&mut self, cx: i32, cy: i32, rx: i32, ry: i32) {
        let sh = rgba(15, 20, 30, 85);
        for dy in -ry..=ry {
            for dx in -rx..=rx {
                if dx * dx * ry * ry + dy * dy * rx * rx <= rx * rx * ry * ry {
                    self.pset(cx + dx, cy + dy, sh);
                }
            }
        }
    }

    pub fn add_light(&mut self, cx: i32, cy: i32, radius: i32, r_add: i32, g_add: i32, b_add: i32) {
        let x0 = (cx - radius).max(0);
        let y0 = (cy - radius).max(0);
        let x1 = (cx + radius).min(self.w - 1);
        let y1 = (cy + radius).min(self.h - 1);
        let r2 = radius * radius;
        for py in y0..=y1 {
            let dy = py - cy;
            let row = (py * self.w) as usize;
            for px in x0..=x1 {
                let dx = px - cx;
                let d2 = dx * dx + dy * dy;
                if d2 < r2 {
                    let falloff = 256 - (d2 * 256 / r2);
                    let f = (falloff * falloff) >> 8;
                    let idx = row + px as usize;
                    let dst = self.buf[idx];
                    let nr = ((dst & 0xFF) as i32 + ((r_add * f) >> 8)).min(255) as u8;
                    let ng = (((dst >> 8) & 0xFF) as i32 + ((g_add * f) >> 8)).min(255) as u8;
                    let nb = (((dst >> 16) & 0xFF) as i32 + ((b_add * f) >> 8)).min(255) as u8;
                    self.buf[idx] = rgba(nr, ng, nb, 255);
                }
            }
        }
    }
}

#[inline(always)]
fn tile_hash(tx: i32, ty: i32) -> u32 {
    let mut h = (tx as u32).wrapping_mul(374761393).wrapping_add((ty as u32).wrapping_mul(668265263));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}

// Tile ids: see the catalog in `crate::tiles`.

pub fn draw_tile(
    cv: &mut Canvas,
    sx: i32,
    sy: i32,
    tx: i32,
    ty: i32,
    tile: u8,
    neighbors: u8, // bit0=N, bit1=E, bit2=S, bit3=W same-type connectivity
    map: MapId,
    season: Season,
    tick: u32,
) {
    let h = tile_hash(tx, ty);
    let (grass_base, grass_hi, grass_lo) = match season {
        Season::Primavera => (hex(0x5DAE49), hex(0x76CC58), hex(0x498F38)),
        Season::Verao => (hex(0x63B33B), hex(0x82CA49), hex(0x4D942E)),
        Season::Outono => (hex(0xB88A3E), hex(0xCFA04E), hex(0x996F2E)),
        Season::Inverno => (hex(0xBFD6DC), hex(0xD8EBEF), hex(0x9FBAC4)),
    };

    match tile {
        tiles::GRASS | tiles::FENCE | tiles::FLOWERBED | tiles::SHIPPING_BIN | tiles::WELL | tiles::TROUGH | tiles::STREETLAMP | tiles::TREE | tiles::BERRY_BUSH | tiles::BENCH | tiles::LOG_PILE | tiles::SCARECROW | tiles::SPRINKLER | tiles::SPRINKLER_PLUS | tiles::DECOR_FENCE => {
            cv.rect(sx, sy, 16, 16, grass_base);
            // Richer lush pixel grass tufts & clover details
            let gx = ((h & 11) + 2) as i32;
            let gy = (((h >> 4) & 11) + 2) as i32;
            cv.pset(sx + gx, sy + gy, grass_hi);
            cv.pset(sx + gx + 1, sy + gy - 1, grass_hi);
            cv.pset(sx + gx, sy + gy + 1, grass_lo);
            let gx2 = (((h >> 7) & 11) + 2) as i32;
            let gy2 = (((h >> 11) & 11) + 2) as i32;
            cv.pset(sx + gx2, sy + gy2, grass_lo);
            cv.pset(sx + gx2 + 1, sy + gy2, grass_hi);
            if (h & 19) == 0 {
                let fc = if season == Season::Outono {
                    hex(0xF26D3D)
                } else if (h & 32) == 0 {
                    hex(0xFFF185)
                } else {
                    hex(0xFFA8C5)
                };
                cv.pset(sx + 5, sy + 10, fc);
                cv.pset(sx + 6, sy + 10, hex(0xFFFFFF));
                cv.pset(sx + 5, sy + 11, grass_lo);
            }
            if tile == tiles::GRASS {
                if (h % 5) == 0 {
                    let x = 2 + ((h >> 5) & 5) as i32;
                    let y = 5 + ((h >> 12) & 5) as i32;
                    cv.rect(sx + x, sy + y + 2, 7, 2, grass_lo);
                    cv.rect(sx + x + 1, sy + y + 1, 5, 2, grass_base);
                    cv.pset(sx + x + 3, sy + y, grass_hi);
                }
                if (h % 9) == 0 {
                    let x = 5 + ((h >> 8) & 3) as i32;
                    let y = 5 + ((h >> 13) & 3) as i32;
                    cv.rect(sx + x, sy + y, 2, 2, grass_hi);
                    cv.rect(sx + x + 2, sy + y + 1, 2, 2, grass_lo);
                    cv.pset(sx + x + 1, sy + y + 2, grass_hi);
                    if (h & 1) == 0 && season != Season::Inverno {
                        cv.pset(sx + x + 1, sy + y, hex(0xFFE7A2));
                    }
                }
                if (h % 17) == 0 && season != Season::Inverno {
                    let x = 3 + ((h >> 7) & 7) as i32;
                    let flower = if season == Season::Outono { hex(0xEBA45E) } else { hex(0xF4C7DB) };
                    cv.pset(sx + x, sy + 9, flower);
                    cv.pset(sx + x + 1, sy + 9, hex(0xFFF3C0));
                    cv.pset(sx + x, sy + 10, grass_lo);
                }
            }
        }
        tiles::DECOR_PATH => {
            cv.rect(sx, sy, 16, 16, grass_base);
            cv.rect(sx + 1, sy + 1, 14, 14, hex(0x9A9D91));
            cv.rect(sx + 2, sy + 2, 6, 5, hex(0xC9C8B5));
            cv.rect(sx + 9, sy + 2, 5, 5, hex(0xB6B9AD));
            cv.rect(sx + 2, sy + 8, 5, 6, hex(0xADB1A6));
            cv.rect(sx + 8, sy + 8, 6, 6, hex(0xD1CEB9));
            cv.pset(sx + 4, sy + 3, hex(0xE5DDC6));
        }
        tiles::DIRT_PATH => {
            // Auto-tiled warm sandy dirt road with organic grassy borders!
            let base = hex(0xC99A63);
            let hi = hex(0xDBAF79);
            let lo = hex(0x9E6F3C);
            cv.rect(sx, sy, 16, 16, base);
            cv.rect(sx + ((h & 7) as i32) + 2, sy + (((h >> 3) & 7) as i32) + 2, 2, 2, hi);
            cv.pset(sx + (((h >> 6) & 11) as i32) + 2, sy + (((h >> 9) & 11) as i32) + 2, lo);
            if (h & 3) == 0 {
                cv.rect(sx + 4, sy + 10, 4, 1, lo);
                cv.rect(sx + 6, sy + 9, 3, 1, hi);
            }
            if (h & 15) == 1 {
                cv.pset(sx + 10, sy + 5, hex(0xEEE0BD));
                cv.pset(sx + 11, sy + 6, lo);
            }

            // Soft organic grass borders on edges not connected to path/door
            if (neighbors & 1) == 0 {
                cv.rect(sx, sy, 16, 2, grass_base);
                cv.rect(sx + 1, sy + 2, 14, 1, lo);
                if (h & 3) == 0 { cv.pset(sx + 6, sy + 2, grass_lo); }
            }
            if (neighbors & 4) == 0 {
                cv.rect(sx, sy + 14, 16, 2, grass_base);
                cv.rect(sx + 1, sy + 13, 14, 1, lo);
            }
            if (neighbors & 8) == 0 {
                cv.rect(sx, sy, 2, 16, grass_base);
                cv.rect(sx + 2, sy + 1, 1, 14, lo);
            }
            if (neighbors & 2) == 0 {
                cv.rect(sx + 14, sy, 2, 16, grass_base);
                cv.rect(sx + 13, sy + 1, 1, 14, lo);
            }
            // Rounded outer corners
            if (neighbors & 9) == 0 { cv.rect(sx, sy, 4, 4, grass_base); }
            if (neighbors & 3) == 0 { cv.rect(sx + 12, sy, 4, 4, grass_base); }
            if (neighbors & 12) == 0 { cv.rect(sx, sy + 12, 4, 4, grass_base); }
            if (neighbors & 6) == 0 { cv.rect(sx + 12, sy + 12, 4, 4, grass_base); }
        }
        tiles::COBBLESTONE | tiles::FOUNTAIN | tiles::ROSE_INLAY | tiles::RAISED_PLANTER => {
            // Mineral Town cobblestone with auto-tiled stone curb along grass!
            cv.rect(sx, sy, 16, 16, hex(0x828691));
            let c1 = if (h & 1) == 0 { hex(0xAEB3BF) } else { hex(0xA4ABB8) };
            let c2 = if (h & 2) == 0 { hex(0x9A9FA9) } else { hex(0x9299A7) };
            let hi = hex(0xC2C7D4);
            let dark = hex(0x636773);
            cv.rect(sx + 1, sy + 1, 6, 6, c1);
            cv.rect(sx + 1, sy + 1, 5, 1, hi);
            cv.rect(sx + 8, sy + 1, 7, 6, c2);
            cv.rect(sx + 1, sy + 8, 7, 7, c2);
            cv.rect(sx + 9, sy + 8, 6, 7, c1);
            cv.rect(sx + 9, sy + 8, 5, 1, hi);
            cv.pset(sx + 1, sy + 6, dark);
            cv.pset(sx + 8, sy + 6, dark);
            cv.pset(sx + 9, sy + 14, dark);
            if (h % 7) == 0 {
                cv.rect(sx + 4, sy + 4, 3, 1, dark);
                cv.pset(sx + 12, sy + 10, hi);
            }
            if (h % 11) == 0 {
                cv.rect(sx + 10, sy + 3, 2, 1, dark);
                cv.pset(sx + 5, sy + 11, hi);
            }
            if tile == tiles::COBBLESTONE {
                if (neighbors & 1) == 0 { cv.rect(sx, sy, 16, 2, dark); cv.rect(sx, sy, 16, 1, grass_lo); }
                if (neighbors & 4) == 0 { cv.rect(sx, sy + 14, 16, 2, dark); cv.rect(sx, sy + 15, 16, 1, grass_lo); }
                if (neighbors & 8) == 0 { cv.rect(sx, sy, 2, 16, dark); cv.rect(sx, sy, 1, 16, grass_lo); }
                if (neighbors & 2) == 0 { cv.rect(sx + 14, sy, 2, 16, dark); cv.rect(sx + 15, sy, 1, 16, grass_lo); }
            }
        }
        tiles::WATER => {
            // Auto-tiled shimmering pixel water with shoreline banks & animated foam!
            let w0 = hex(0x2E7BC2);
            let w1 = hex(0x4CA2E6);
            let bank = hex(0x8A633E);
            let foam = if ((tick / 16) & 1) == 0 { hex(0xD4F2FF) } else { hex(0x8FD4FF) };
            cv.rect(sx, sy, 16, 16, w0);
            let shift = ((tick / 18) as i32 + tx * 3 + ty * 2) & 7;
            cv.rect(sx + shift + 2, sy + 5, 5, 1, w1);
            cv.rect(sx + ((shift + 4) & 7) + 3, sy + 11, 5, 1, w1);
            if (h % 13) == 0 && neighbors == 15 {
                cv.rect(sx + 6, sy + 7, 5, 2, hex(0x3E995F));
                cv.pset(sx + 10, sy + 7, w0);
                cv.pset(sx + 7, sy + 6, hex(0x77C973));
            }

            if (neighbors & 1) == 0 {
                cv.rect(sx, sy, 16, 2, grass_lo);
                cv.rect(sx, sy + 2, 16, 1, bank);
                cv.rect(sx + 1, sy + 3, 14, 1, foam);
            }
            if (neighbors & 4) == 0 {
                cv.rect(sx, sy + 14, 16, 2, grass_lo);
                cv.rect(sx, sy + 13, 16, 1, bank);
                cv.rect(sx + 1, sy + 12, 14, 1, foam);
            }
            if (neighbors & 8) == 0 {
                cv.rect(sx, sy, 2, 16, grass_lo);
                cv.rect(sx + 2, sy, 1, 16, bank);
                cv.rect(sx + 3, sy + 1, 1, 14, foam);
            }
            if (neighbors & 2) == 0 {
                cv.rect(sx + 14, sy, 2, 16, grass_lo);
                cv.rect(sx + 13, sy, 1, 16, bank);
                cv.rect(sx + 12, sy + 1, 1, 14, foam);
            }
            if (neighbors & 1) == 0 && (h & 3) == 0 {
                cv.rect(sx + 4, sy - 2, 1, 5, hex(0x3D8D55));
                cv.rect(sx + 6, sy - 1, 1, 4, hex(0x68AE67));
            }
        }
        tiles::WOOD_FLOOR | tiles::DOOR_MAT | tiles::COUNTER | tiles::BED | tiles::BARREL | tiles::CRATE | tiles::TABLE | tiles::BOOKSHELF | tiles::POTTED_PLANT | tiles::RUG | tiles::DECOR_RUG..=tiles::DECOR_LAMP | tiles::STOVE => {
            // Warm wooden planks
            if map == MapId::Blacksmith && matches!(tile, tiles::WOOD_FLOOR | tiles::BARREL | tiles::CRATE) {
                cv.rect(sx, sy, 16, 16, hex(0x77767A));
                cv.rect(sx + 1, sy + 1, 7, 7, hex(0x969397));
                cv.rect(sx + 9, sy + 1, 6, 7, hex(0x858388));
                cv.rect(sx + 1, sy + 9, 7, 6, hex(0x888589));
                cv.rect(sx + 9, sy + 9, 6, 6, hex(0xA19A99));
                cv.pset(sx + 4, sy + 4, hex(0xB2AA9E));
                cv.pset(sx + 11, sy + 12, hex(0x56565E));
            } else {
            let (p0, p1, line) = match map {
                MapId::Tavern => (hex(0x9D6841), hex(0x88552F), hex(0x644027)),
                MapId::RanchShop => (hex(0xC49355), hex(0xAA7842), hex(0x80552E)),
                _ => (hex(0xB87D4B), hex(0xA36B3B), hex(0x7D4E27)),
            };
            cv.rect(sx, sy, 16, 16, p0);
            cv.rect(sx, sy + 4, 16, 4, p1);
            cv.rect(sx, sy + 12, 16, 4, p1);
            cv.rect(sx, sy + 3, 16, 1, line);
            cv.rect(sx, sy + 7, 16, 1, line);
            cv.rect(sx, sy + 11, 16, 1, line);
            cv.rect(sx, sy + 15, 16, 1, line);
            cv.pset(sx + ((tx * 5) & 15), sy + 1, line);
            cv.pset(sx + ((tx * 5 + 8) & 15), sy + 9, line);
            for y in [1, 9] {
                let x = 3 + (((h >> (y + 2)) & 7) as i32);
                cv.rect(sx + x, sy + y, 4, 1, hex(0xC48C57));
                cv.pset(sx + x + 2, sy + y + 1, line);
            }
            cv.pset(sx + 2, sy + 5, hex(0x73502D));
            cv.pset(sx + 13, sy + 13, hex(0x73502D));
            }
        }
        tiles::WALL => {
            // Cozy interior timber/plaster wall
            cv.rect(sx, sy, 16, 16, hex(0x5E402B));
            cv.rect(sx, sy + 2, 16, 10, hex(0xE8D8BE));
            cv.rect(sx, sy + 12, 16, 4, hex(0x7A5438));
            cv.rect(sx + 7, sy + 2, 2, 10, hex(0x8C6243));
            cv.rect(sx + 2, sy + 4, 3, 1, hex(0xF5E8D1));
            cv.pset(sx + 11, sy + 9, hex(0xD2BE9F));
            cv.pset(sx + 7, sy + 14, hex(0xC08A5C));
            if map.is_indoor() && ty == 1 && (tx == 4 || tx == 11) {
                let glass = if map == MapId::Blacksmith { hex(0xF7BF72) } else { hex(0x91C5DD) };
                cv.rect(sx + 1, sy + 1, 14, 12, hex(0x5E3C26));
                cv.rect(sx + 3, sy + 2, 10, 9, glass);
                cv.rect(sx + 7, sy + 2, 2, 9, hex(0x704729));
                cv.rect(sx + 3, sy + 6, 10, 1, hex(0x704729));
                cv.pset(sx + 4, sy + 3, hex(0xD9F2F3));
                cv.rect(sx + 1, sy + 12, 14, 2, hex(0xA36B40));
            } else if map.is_indoor() && ty == 1 && tx == 7 {
                cv.rect(sx + 4, sy + 2, 8, 8, hex(0x795039));
                cv.rect(sx + 5, sy + 3, 6, 6, hex(0xE3C886));
                cv.pset(sx + 8, sy + 5, hex(0xBA6153));
            } else if map.is_indoor() && (tx == 0 || tx == 15) && (ty == 4 || ty == 7) {
                cv.rect(sx + 5, sy + 4, 6, 8, hex(0x5C3C29));
                cv.rect(sx + 7, sy + 4, 2, 5, hex(0xF4CB70));
                cv.pset(sx + 8, sy + 3, hex(0xFFF1A3));
            }
        }
        tiles::STRAW_FLOOR | tiles::NESTING_BOX | tiles::HAY_BALE => {
            // Warm golden straw Barn / Coop floor!
            cv.rect(sx, sy, 16, 16, hex(0xC9984B));
            cv.rect(sx + 1, sy + 1, 14, 14, hex(0xDEC068));
            cv.rect(sx + ((h & 7) as i32) + 2, sy + (((h >> 3) & 7) as i32) + 3, 5, 1, hex(0xF5DF8B));
            cv.rect(sx + (((h >> 5) & 7) as i32) + 3, sy + 11, 4, 1, hex(0xB8873D));
            cv.rect(sx + 3, sy + 7, 4, 1, hex(0xEECF76));
            cv.rect(sx + 9, sy + 4, 3, 1, hex(0xA87936));
            cv.pset(sx + 12, sy + 10, hex(0xF5DF8B));
        }
        _ => {
            cv.rect(sx, sy, 16, 16, grass_base);
        }
    }

    // Tile overlay props
    match tile {
        tiles::STOVE => {
            // Two-tile iron stove with brass knobs and an animated ember.
            cv.rect(sx, sy + 3, 16, 11, hex(0x3D4247));
            cv.rect(sx, sy + 2, 16, 3, hex(0x6E7476));
            cv.rect(sx + 1, sy + 4, 14, 1, hex(0xA1A19A));
            cv.rect(sx + 2, sy + 6, 12, 6, hex(0x252C30));
            cv.rect(sx + 3, sy + 7, 10, 4, hex(0x555D5D));
            if tx == 12 {
                cv.rect(sx + 5, sy + 7, 6, 3, hex(0xA65B34));
                cv.rect(sx + 6, sy + 8, 4, 2, if tick % 40 < 20 { hex(0xF4AE49) } else { hex(0xE47637) });
            } else {
                for x in [4, 10] { cv.rect(sx + x, sy + 7, 2, 2, hex(0xD8B878)); }
            }
            cv.rect(sx + 2, sy + 13, 3, 2, hex(0x26292A));
            cv.rect(sx + 11, sy + 13, 3, 2, hex(0x26292A));
        }
        tiles::CLIFF => {
            // Weathered rock face around the mine mouth.
            cv.rect(sx, sy, 16, 16, hex(0x444B52));
            cv.rect(sx + 1, sy + 1, 14, 14, hex(0x636B6D));
            cv.rect(sx + 2, sy + 2, 11, 3, hex(0x7F8580));
            cv.rect(sx + 4, sy + 6, 10, 2, hex(0x343D46));
            cv.rect(sx + 1, sy + 10, 9, 2, hex(0x3B444B));
            cv.rect(sx + 11, sy + 12, 4, 2, hex(0x91948A));
            cv.pset(sx + 3 + ((h & 7) as i32), sy + 9, hex(0xA2A497));
            if (neighbors & 8) == 0 { cv.rect(sx, sy, 2, 16, hex(0x303942)); }
            if (neighbors & 1) == 0 { cv.rect(sx, sy, 16, 2, hex(0x9A9B8F)); }
        }
        tiles::SIGN => {
            // A small pickaxe sign marks the trail before the bridge ends.
            cv.rect(sx + 7, sy + 7, 2, 9, hex(0x513729));
            cv.rect(sx + 2, sy + 2, 12, 8, hex(0x4D3223));
            cv.rect(sx + 3, sy + 3, 10, 6, hex(0xB9844D));
            cv.rect(sx + 4, sy + 4, 8, 1, hex(0xD7B077));
            cv.rect(sx + 7, sy + 5, 1, 3, hex(0x594539));
            cv.rect(sx + 5, sy + 5, 5, 1, hex(0xD3D8C8));
            cv.pset(sx + 5, sy + 6, hex(0xE7E7CE));
        }
        tiles::CAVE_ENTRANCE => {
            // Town cave entrance: dark arch framed by weathered stone.
            cv.rect(sx, sy, 16, 16, hex(0x736B62));
            cv.rect(sx + 2, sy + 3, 12, 13, hex(0x302D39));
            cv.rect(sx + 4, sy + 5, 8, 11, hex(0x101924));
            cv.rect(sx + 1, sy + 2, 14, 3, hex(0xA79B84));
            cv.rect(sx + 2, sy + 5, 2, 9, hex(0x938778));
            cv.rect(sx + 12, sy + 5, 2, 9, hex(0x938778));
            cv.pset(sx + 7, sy + 9, hex(0x88D7CE));
            cv.pset(sx + 8, sy + 8, hex(0xC8FFFF));
        }
        tiles::FENCE => {
            // Auto-connected wooden fence rails + outlined post!
            let out = hex(0x3B2110);
            let rail_hi = hex(0xBD7E48);
            let rail_lo = hex(0x8F5A30);
            if (neighbors & 8) != 0 {
                cv.rect(sx, sy + 5, 8, 3, rail_hi);
                cv.rect(sx, sy + 10, 8, 3, rail_lo);
                cv.rect(sx, sy + 4, 8, 1, out);
            }
            if (neighbors & 2) != 0 {
                cv.rect(sx + 8, sy + 5, 8, 3, rail_hi);
                cv.rect(sx + 8, sy + 10, 8, 3, rail_lo);
                cv.rect(sx + 8, sy + 4, 8, 1, out);
            }
            if (neighbors & 1) != 0 {
                cv.rect(sx + 6, sy, 4, 5, rail_lo);
            }
            if (neighbors & 4) != 0 {
                cv.rect(sx + 6, sy + 12, 4, 4, rail_lo);
            }
            // Center vertical post
            cv.rect(sx + 5, sy + 2, 6, 13, out);
            cv.rect(sx + 6, sy + 3, 4, 11, rail_hi);
            cv.rect(sx + 6, sy + 2, 4, 2, hex(0xDFB07A));
        }
        tiles::NESTING_BOX => {
            // Cozy Chicken Nesting Box (inside Galinheiro!)
            cv.rect(sx + 1, sy + 2, 14, 12, hex(0x5C361B));
            cv.rect(sx + 2, sy + 3, 12, 10, hex(0x8C5630));
            cv.rect(sx + 3, sy + 6, 10, 6, hex(0xF0D269)); // Soft golden nest hay
            cv.pset(sx + 5, sy + 8, hex(0xFFF3A8));
            cv.pset(sx + 10, sy + 9, hex(0xFFF3A8));
        }
        tiles::DOOR_MAT => {
            // Welcome mat / doorway warp
            cv.rect(sx + 2, sy + 3, 12, 10, hex(0xC44747));
            cv.rect_outline(sx + 2, sy + 3, 12, 10, hex(0xF0C665));
        }
        tiles::COUNTER => {
            // Polished shop counter
            cv.rect(sx, sy + 2, 16, 12, hex(0x6E4223));
            cv.rect(sx, sy + 2, 16, 5, hex(0xCFA06B));
            cv.rect(sx, sy + 7, 16, 1, hex(0x4A2B15));
            if tx % 3 == 0 {
                match map {
                    MapId::GeneralStore => {
                        for x in [4, 9] {
                            cv.rect(sx + x, sy, 3, 5, hex(0xD9B56E));
                            cv.pset(sx + x + 1, sy + 2, hex(0x6EAF52));
                        }
                    }
                    MapId::RanchShop => {
                        cv.rect(sx + 4, sy, 4, 6, hex(0xF2EFE4));
                        cv.rect(sx + 5, sy - 1, 2, 2, hex(0x83A9D8));
                        cv.rect(sx + 10, sy + 1, 4, 4, hex(0xE8C765));
                    }
                    MapId::Blacksmith => {
                        cv.rect(sx + 3, sy + 2, 6, 3, hex(0x88939D));
                        cv.rect(sx + 5, sy + 1, 4, 1, hex(0xD8E0E3));
                        cv.rect(sx + 11, sy, 2, 5, hex(0x8A6238));
                        cv.rect(sx + 9, sy, 6, 2, hex(0x55565D));
                    }
                    MapId::Tavern => {
                        cv.rect(sx + 4, sy, 4, 5, hex(0xF1D8AB));
                        cv.rect(sx + 5, sy + 2, 2, 2, hex(0xA7653D));
                        cv.rect(sx + 10, sy + 1, 5, 4, hex(0xE8B75A));
                        cv.pset(sx + 12, sy + 1, hex(0xF6D58A));
                    }
                    _ => {}
                }
            }
        }
        tiles::FLOWERBED => {
            // Lush flowerbed
            cv.rect(sx + 1, sy + 2, 14, 12, hex(0x3B8236));
            let c_a = hex(0xFF6B97);
            let c_b = hex(0xFFD94A);
            let c_c = hex(0x7CC6FF);
            cv.rect(sx + 3, sy + 4, 3, 3, c_a);
            cv.rect(sx + 9, sy + 3, 3, 3, c_b);
            cv.rect(sx + 5, sy + 9, 3, 3, c_c);
            cv.rect(sx + 11, sy + 9, 3, 3, c_a);
        }
        tiles::SHIPPING_BIN => {
            // Stardew-style Shipping Bin!
            cv.ellipse_shadow(sx + 8, sy + 14, 7, 2);
            cv.rect(sx + 1, sy + 4, 14, 11, hex(0x7A4924));
            cv.rect(sx + 2, sy + 5, 12, 9, hex(0xA86A38));
            cv.rect(sx + 1, sy + 2, 14, 4, hex(0xC9884B));
            cv.rect(sx + 1, sy + 6, 14, 1, hex(0x4A2B13));
            // Iron bands
            cv.rect(sx + 3, sy + 2, 2, 12, hex(0x525866));
            cv.rect(sx + 11, sy + 2, 2, 12, hex(0x525866));
        }
        tiles::WELL => {
            // Stone water well
            cv.ellipse_shadow(sx + 8, sy + 14, 7, 3);
            cv.rect(sx + 2, sy + 6, 12, 8, hex(0x7C828D));
            cv.rect(sx + 3, sy + 7, 10, 6, hex(0x9BA1AD));
            cv.rect(sx + 4, sy + 7, 8, 3, hex(0x3685C7));
            cv.rect(sx + 2, sy + 1, 2, 7, hex(0x6E4223));
            cv.rect(sx + 12, sy + 1, 2, 7, hex(0x6E4223));
            cv.rect(sx + 1, sy, 14, 3, hex(0xB84A39));
        }
        tiles::TROUGH => {
            // Animal feed trough (Cocho)
            cv.rect(sx + 1, sy + 5, 14, 8, hex(0x754724));
            cv.rect(sx + 2, sy + 6, 12, 5, hex(0xE8C252)); // Golden hay!
            cv.pset(sx + 5, sy + 7, hex(0xFFF099));
            cv.pset(sx + 10, sy + 8, hex(0xCCA033));
        }
        tiles::BED => {
            // Cozy Farmhouse Bed
            cv.rect(sx + 1, sy + 1, 14, 14, hex(0x6E4223));
            cv.rect(sx + 2, sy + 2, 12, 4, hex(0xFFF7EB)); // Pillow
            cv.rect(sx + 2, sy + 6, 12, 8, hex(0xD94E5A)); // Warm quilt
            cv.rect(sx + 2, sy + 6, 12, 2, hex(0xF59AA2));
        }
        tiles::STREETLAMP => {
            // Iron streetlamp
            cv.ellipse_shadow(sx + 8, sy + 14, 4, 2);
            cv.rect(sx + 7, sy + 3, 2, 12, hex(0x303642));
            cv.rect(sx + 5, sy + 13, 6, 2, hex(0x303642));
            cv.rect(sx + 5, sy, 6, 4, hex(0xFFE07D));
            cv.rect_outline(sx + 4, sy - 1, 8, 5, hex(0x303642));
        }
        tiles::FOUNTAIN => {
            // Fountain base tile (full fountain drawn in building/prop pass so neighbor tiles never clip it!)
        }
        tiles::BERRY_BUSH => {
            // Rounded berry bush with two leaf tones and seasonal fruit.
            cv.ellipse_shadow(sx + 8, sy + 13, 7, 2);
            cv.rect(sx + 3, sy + 7, 11, 7, hex(0x245E2E));
            cv.rect(sx + 2, sy + 5, 12, 7, hex(0x36863A));
            cv.rect(sx + 4, sy + 3, 9, 7, hex(0x55AA48));
            cv.rect(sx + 5, sy + 4, 3, 2, hex(0x80CA5A));
            cv.rect(sx + 9, sy + 6, 3, 2, hex(0x80CA5A));
            let berry = if season == Season::Outono { hex(0xEAA84B) } else { hex(0xD75067) };
            cv.pset(sx + 4, sy + 8, berry);
            cv.pset(sx + 11, sy + 5, berry);
            cv.pset(sx + 8, sy + 10, berry);
        }
        tiles::BARREL => {
            cv.ellipse_shadow(sx + 8, sy + 14, 6, 2);
            cv.rect(sx + 3, sy + 3, 10, 11, hex(0x57371F));
            cv.rect(sx + 4, sy + 4, 8, 9, hex(0x9C6335));
            cv.rect(sx + 5, sy + 5, 2, 7, hex(0xBB824A));
            for y in [5, 10] { cv.rect(sx + 3, sy + y, 10, 2, hex(0x656C72)); }
            cv.rect(sx + 4, sy + 2, 8, 2, hex(0xC38B55));
        }
        tiles::HAY_BALE => {
            cv.ellipse_shadow(sx + 8, sy + 14, 7, 2);
            cv.rect(sx + 2, sy + 4, 12, 10, hex(0x9D672C));
            cv.rect(sx + 3, sy + 3, 10, 9, hex(0xE5B84F));
            cv.rect(sx + 4, sy + 4, 8, 2, hex(0xF6D36D));
            cv.rect(sx + 5, sy + 3, 2, 10, hex(0xA47A39));
            cv.rect(sx + 10, sy + 3, 2, 10, hex(0xA47A39));
            cv.pset(sx + 8, sy + 8, hex(0xFFF09B));
        }
        tiles::CRATE => {
            cv.ellipse_shadow(sx + 8, sy + 14, 7, 2);
            cv.rect(sx + 2, sy + 3, 12, 11, hex(0x5B351D));
            cv.rect(sx + 3, sy + 4, 10, 8, hex(0xB77B43));
            cv.rect(sx + 4, sy + 4, 2, 8, hex(0xDAA265));
            cv.rect(sx + 10, sy + 4, 2, 8, hex(0xDAA265));
            cv.rect(sx + 3, sy + 7, 10, 2, hex(0x86532C));
            cv.pset(sx + 7, sy + 6, hex(0xE8BF79));
        }
        tiles::TABLE => {
            cv.ellipse_shadow(sx + 8, sy + 14, 7, 2);
            cv.rect(sx + 3, sy + 8, 2, 6, hex(0x60391F));
            cv.rect(sx + 11, sy + 8, 2, 6, hex(0x60391F));
            cv.rect(sx + 1, sy + 5, 14, 5, hex(0x59341D));
            cv.rect(sx + 2, sy + 4, 12, 4, hex(0xB77D49));
            cv.rect(sx + 3, sy + 4, 10, 1, hex(0xE5B47A));
            cv.rect(sx + 6, sy + 3, 4, 3, hex(0xEEE2B9));
        }
        tiles::BOOKSHELF => {
            cv.rect(sx + 1, sy, 14, 15, hex(0x5C371D));
            cv.rect(sx + 2, sy + 1, 12, 12, hex(0x9A6237));
            for y in [5, 10] { cv.rect(sx + 2, sy + y, 12, 2, hex(0x5C371D)); }
            for (x, col) in [(3, 0xC75555), (5, 0x6D9CB9), (8, 0xE7C15F), (11, 0x71A561)] {
                cv.rect(sx + x, sy + 2, 2, 3, hex(col));
                cv.rect(sx + x, sy + 7, 2, 3, hex(col));
            }
        }
        tiles::POTTED_PLANT => {
            cv.ellipse_shadow(sx + 8, sy + 14, 5, 2);
            cv.rect(sx + 4, sy + 9, 8, 5, hex(0xA75B3A));
            cv.rect(sx + 3, sy + 8, 10, 2, hex(0xD88658));
            cv.rect(sx + 7, sy + 2, 2, 8, hex(0x397E3D));
            cv.rect(sx + 3, sy + 3, 5, 3, hex(0x68AD50));
            cv.rect(sx + 8, sy + 5, 5, 3, hex(0x4E9A47));
            cv.pset(sx + 5, sy + 3, hex(0xEF7996));
        }
        tiles::RUG => {
            let red = hex(0xA84550);
            cv.rect(sx, sy, 16, 16, red);
            cv.rect(sx + 2, sy + 2, 12, 12, hex(0xCB7A5E));
            cv.rect(sx + 4, sy + 4, 8, 8, hex(0x8E4C59));
            cv.pset(sx + 7, sy + 7, hex(0xEBCB85));
            cv.pset(sx + 9, sy + 9, hex(0xEBCB85));
            if (neighbors & 1) == 0 { cv.rect(sx, sy, 16, 2, hex(0xE4BD79)); }
            if (neighbors & 4) == 0 { cv.rect(sx, sy + 14, 16, 2, hex(0xE4BD79)); }
            if (neighbors & 8) == 0 { cv.rect(sx, sy, 2, 16, hex(0xE4BD79)); }
            if (neighbors & 2) == 0 { cv.rect(sx + 14, sy, 2, 16, hex(0xE4BD79)); }
        }
        tiles::BENCH => {
            cv.ellipse_shadow(sx + 8, sy + 14, 7, 2);
            cv.rect(sx + 2, sy + 3, 2, 11, hex(0x573A25));
            cv.rect(sx + 12, sy + 3, 2, 11, hex(0x573A25));
            cv.rect(sx + 3, sy + 4, 10, 2, hex(0xD39A62));
            cv.rect(sx + 3, sy + 7, 10, 2, hex(0xA9683C));
            cv.rect(sx + 2, sy + 10, 12, 3, hex(0x75462A));
            cv.rect(sx + 3, sy + 10, 10, 1, hex(0xD39A62));
        }
        tiles::LOG_PILE => {
            cv.ellipse_shadow(sx + 8, sy + 14, 7, 2);
            for y in [5, 9] {
                cv.rect(sx + 2, sy + y, 12, 4, hex(0x6A3F25));
                cv.rect(sx + 3, sy + y, 10, 2, hex(0xA87344));
                cv.rect(sx + 4, sy + y + 1, 2, 1, hex(0xDBA670));
                cv.rect(sx + 10, sy + y + 1, 2, 1, hex(0xDBA670));
            }
            cv.rect(sx + 3, sy + 4, 2, 10, hex(0x4B3225));
        }
        tiles::ROSE_INLAY => {
            let stone = hex(0xD6C598);
            cv.rect(sx + 5, sy + 2, 6, 1, stone);
            cv.rect(sx + 3, sy + 4, 2, 7, stone);
            cv.rect(sx + 11, sy + 4, 2, 7, stone);
            cv.rect(sx + 5, sy + 12, 6, 1, stone);
            cv.rect(sx + 6, sy + 6, 4, 4, hex(0xC95D69));
            cv.pset(sx + 7, sy + 5, hex(0xF49AA0));
            cv.pset(sx + 5, sy + 9, hex(0x62A96D));
            cv.pset(sx + 10, sy + 9, hex(0x62A96D));
        }
        tiles::RAISED_PLANTER => {
            cv.ellipse_shadow(sx + 8, sy + 14, 7, 2);
            cv.rect(sx + 1, sy + 7, 14, 7, hex(0x565D68));
            cv.rect(sx + 2, sy + 6, 12, 6, hex(0xA6ADB7));
            cv.rect(sx + 3, sy + 5, 10, 4, hex(0x493B30));
            cv.rect(sx + 2, sy + 6, 12, 1, hex(0xD5D4CD));
            for (x, y, color) in [(5, 2, 0xE67D88), (10, 3, 0xF6D36B), (8, 0, 0xF4A4B1)] {
                cv.rect(sx + x, sy + y + 3, 1, 4, hex(0x3C7B48));
                cv.rect(sx + x - 1, sy + y + 1, 3, 3, hex(color));
                cv.pset(sx + x, sy + y + 2, hex(0xFFF0B9));
            }
        }
        tiles::SCARECROW => {
            cv.ellipse_shadow(sx + 8, sy + 14, 6, 2);
            cv.rect(sx + 7, sy + 3, 2, 12, hex(0x684529));
            cv.rect(sx + 1, sy + 5, 14, 2, hex(0x684529));
            cv.rect(sx + 4, sy + 5, 8, 8, hex(0x526D8A));
            cv.rect(sx + 5, sy + 6, 6, 5, hex(0x7291AA));
            cv.rect(sx + 5, sy + 1, 6, 6, hex(0xD9B866));
            cv.rect(sx + 3, sy + 2, 10, 2, hex(0xAF843C));
            cv.rect(sx + 6, sy, 4, 2, hex(0xF1D886));
            cv.pset(sx + 6, sy + 4, hex(0x4E3927));
            cv.pset(sx + 10, sy + 4, hex(0x4E3927));
            cv.rect(sx + 7, sy + 10, 3, 2, hex(0xE29C62));
        }
        tiles::DECOR_FENCE => {
            let rail = hex(0xAB7744);
            let shade = hex(0x6B4429);
            if neighbors & 8 != 0 { cv.rect(sx, sy + 5, 8, 2, rail); cv.rect(sx, sy + 10, 8, 2, shade); }
            if neighbors & 2 != 0 { cv.rect(sx + 8, sy + 5, 8, 2, rail); cv.rect(sx + 8, sy + 10, 8, 2, shade); }
            cv.rect(sx + 5, sy + 2, 5, 13, shade);
            cv.rect(sx + 6, sy + 2, 3, 11, hex(0xD5A36A));
            cv.rect(sx + 5, sy + 1, 5, 2, hex(0xE6C18B));
        }
        tiles::DECOR_RUG => {
            cv.rect(sx + 1, sy + 1, 14, 14, hex(0x6D4250));
            cv.rect(sx + 2, sy + 2, 12, 12, hex(0xC76775));
            cv.rect(sx + 4, sy + 4, 8, 8, hex(0xEAA4A7));
            cv.rect(sx + 7, sy + 4, 2, 8, hex(0xF2D09A));
            cv.rect(sx + 4, sy + 7, 8, 2, hex(0xF2D09A));
        }
        tiles::DECOR_TABLE => {
            cv.ellipse_shadow(sx + 8, sy + 14, 7, 2);
            cv.rect(sx + 3, sy + 9, 2, 5, hex(0x684127));
            cv.rect(sx + 11, sy + 9, 2, 5, hex(0x684127));
            cv.rect(sx + 1, sy + 5, 14, 5, hex(0x70472C));
            cv.rect(sx + 2, sy + 4, 12, 4, hex(0xC18A54));
            cv.rect(sx + 4, sy + 5, 8, 1, hex(0xE7B77F));
        }
        tiles::DECOR_FLOWERPOT => {
            cv.ellipse_shadow(sx + 8, sy + 14, 5, 2);
            cv.rect(sx + 4, sy + 9, 8, 5, hex(0xA96946));
            cv.rect(sx + 5, sy + 7, 6, 3, hex(0x7C4B31));
            cv.rect(sx + 7, sy + 3, 2, 6, hex(0x3E8B4F));
            cv.rect(sx + 4, sy + 4, 3, 3, hex(0xE884A3));
            cv.rect(sx + 9, sy + 2, 3, 3, hex(0xF5D179));
            cv.pset(sx + 5, sy + 5, hex(0xFFF0B0));
        }
        tiles::DECOR_LAMP => {
            cv.ellipse_shadow(sx + 8, sy + 14, 5, 2);
            cv.rect(sx + 7, sy + 5, 2, 9, hex(0x6A4A36));
            cv.rect(sx + 4, sy + 3, 8, 5, hex(0xE2B86C));
            cv.rect(sx + 5, sy + 4, 6, 3, hex(0xFFE5A0));
            cv.rect(sx + 5, sy + 13, 6, 2, hex(0x6A4A36));
        }
        tiles::SPRINKLER | tiles::SPRINKLER_PLUS => {
            let advanced = tile == tiles::SPRINKLER_PLUS;
            let metal = if advanced { hex(0xD0B15D) } else { hex(0x9AAEB8) };
            cv.ellipse_shadow(sx + 8, sy + 14, 6, 2);
            cv.rect(sx + 5, sy + 7, 6, 7, hex(0x45556B));
            cv.rect(sx + 6, sy + 8, 4, 5, metal);
            cv.rect(sx + 3, sy + 5, 10, 3, hex(0x40536C));
            cv.rect(sx + 4, sy + 4, 8, 3, metal);
            cv.rect(sx + 7, sy + 2, 2, 3, hex(0x65C5E8));
            if advanced {
                cv.pset(sx + 3, sy + 3, hex(0xFFD965));
                cv.pset(sx + 12, sy + 3, hex(0xFFD965));
            }
            if ((tick / 18) & 1) == 0 {
                cv.pset(sx + 1, sy + 4, hex(0x9AE7FF));
                cv.pset(sx + 14, sy + 5, hex(0x9AE7FF));
            }
        }
        _ => {}
    }
}

pub fn draw_mountain_cave(cv: &mut Canvas, sx: i32, sy: i32) {
    let shadow = hex(0x303942);
    let stone = hex(0x626A6C);
    let light = hex(0x9A9D94);
    let moss = hex(0x465D4A);
    // Broad, uneven stone face with a two-tile-wide dark cave mouth.
    cv.rect(sx + 5, sy + 4, 71, 44, shadow);
    cv.rect(sx + 2, sy + 12, 77, 34, stone);
    cv.rect(sx + 8, sy + 5, 61, 12, light);
    cv.rect(sx + 17, sy + 1, 43, 8, stone);
    cv.rect(sx + 48, sy + 46, 32, 34, stone);
    cv.rect(sx + 16, sy + 45, 32, 35, shadow);
    cv.rect(sx + 20, sy + 50, 26, 30, hex(0x121C29));
    cv.rect(sx + 24, sy + 54, 18, 26, hex(0x0A121F));
    cv.rect(sx + 13, sy + 40, 38, 6, light);
    cv.rect(sx + 12, sy + 45, 5, 35, hex(0x808883));
    cv.rect(sx + 47, sy + 45, 5, 35, hex(0x424D53));
    // Rock strata, chipped edges and a little moss keep the facade legible.
    for (x, y, w) in [(9, 22, 18), (34, 16, 21), (58, 27, 14), (6, 36, 12), (54, 55, 19)] {
        cv.rect(sx + x, sy + y, w, 3, hex(0x414B51));
        cv.rect(sx + x + 2, sy + y - 2, w - 5, 1, light);
    }
    cv.rect(sx + 4, sy + 44, 9, 3, moss);
    cv.rect(sx + 54, sy + 45, 13, 3, moss);
    cv.rect(sx + 69, sy + 63, 6, 2, moss);
    cv.pset(sx + 30, sy + 64, hex(0x446374));
    cv.pset(sx + 31, sy + 65, hex(0x66838A));
}

pub fn draw_mine_tile(cv: &mut Canvas, sx: i32, sy: i32, tx: i32, ty: i32, tile: u8, floor: u16, damage: u8, tick: u32) {
    let h = tile_hash(tx + floor as i32 * 3, ty + floor as i32);
    let (ground, ground_hi, wall, wall_hi, glow) = match floor {
        1..=25 => (0x343C43, 0x4E5C56, 0x50575B, 0x808982, 0x9FD47D),
        26..=50 => (0x433A3C, 0x66504B, 0x604B47, 0xA5795E, 0xF4B967),
        51..=75 => (0x273849, 0x416078, 0x354F65, 0x6C91A9, 0x72DDF2),
        _ => (0x302C48, 0x55456E, 0x50406A, 0x9476B0, 0xDCA4FF),
    };
    cv.rect(sx, sy, 16, 16, hex(ground));
    let fx = 2 + (h & 11) as i32;
    let fy = 2 + ((h >> 5) & 11) as i32;
    cv.rect(sx + fx, sy + fy, 3, 1, hex(ground_hi));
    cv.pset(sx + 3 + ((h >> 10) & 9) as i32, sy + 5 + ((h >> 14) & 7) as i32, hex(wall));
    if (h & 15) == 0 { cv.rect(sx + 7, sy + 11, 5, 1, hex(ground_hi)); }
    if h % 7 == 0 {
        cv.rect(sx + 2, sy + 9, 5, 2, hex(ground_hi));
        cv.rect(sx + 4, sy + 8, 2, 1, hex(wall));
    }
    if h % 19 == 0 {
        cv.rect(sx + 10, sy + 4, 2, 5, hex(wall));
        cv.pset(sx + 11, sy + 3, hex(glow));
        cv.pset(sx + 12, sy + 7, hex(glow));
    }
    if h % 29 == 0 {
        cv.rect(sx + 3, sy + 12, 6, 1, hex(wall));
        cv.rect(sx + 5, sy + 11, 4, 1, hex(ground_hi));
        cv.pset(sx + 4, sy + 10, hex(glow));
    }

    match tile {
        tiles::CAVE_WALL => {
            cv.rect(sx, sy, 16, 16, hex(wall));
            cv.rect(sx + 1, sy + 1, 13, 6, hex(wall_hi));
            cv.rect(sx + 3, sy + 8, 13, 6, hex(ground));
            cv.rect(sx + 6, sy + 7, 2, 7, hex(wall_hi));
            cv.rect(sx, sy + 14, 16, 2, hex(ground_hi));
            if (h & 3) == 0 { cv.pset(sx + 11, sy + 4, hex(glow)); }
        }
        tiles::ROCK..=tiles::CRYSTAL_VEIN => {
            let ore = match tile { tiles::ORE_VEIN => 0xE5A560, tiles::GEM_VEIN => 0xF37AB8, tiles::CRYSTAL_VEIN => 0x75E7F4, _ => wall_hi };
            cv.rect(sx + 2, sy + 12, 13, 3, hex(ground));
            cv.rect(sx + 2, sy + 6, 12, 7, hex(wall));
            cv.rect(sx + 4, sy + 3, 8, 10, hex(wall_hi));
            cv.rect(sx + 5, sy + 4, 5, 2, hex(0xB6B5B3));
            cv.rect(sx + 2, sy + 10, 4, 3, hex(ground_hi));
            if tile != tiles::ROCK {
                cv.rect(sx + 5, sy + 6, 3, 3, hex(ore));
                cv.rect(sx + 10, sy + 9, 3, 2, hex(ore));
                cv.pset(sx + 7, sy + 5, hex(0xFFF5DA));
                if ((tick / 20 + h) & 3) == 0 { cv.pset(sx + 12, sy + 3, hex(ore)); }
            }
            if damage > 0 {
                cv.rect(sx + 7, sy + 7, 1, 5, hex(ground));
                cv.rect(sx + 8, sy + 9, 3, 1, hex(ground));
            }
        }
        tiles::LIFT => {
            cv.rect(sx + 2, sy + 2, 12, 12, hex(0x171A24));
            cv.rect_outline(sx + 2, sy + 2, 12, 12, hex(wall_hi));
            cv.rect(sx + 5, sy + 3, 2, 11, hex(0xBFA76E));
            cv.rect(sx + 10, sy + 3, 2, 11, hex(0xBFA76E));
            for row in [5, 8, 11] { cv.rect(sx + 5, sy + row, 7, 2, hex(0xD7BC7C)); }
        }
        tiles::STAIRS_OPEN | tiles::STAIRS_SEALED => {
            let open = tile == tiles::STAIRS_OPEN;
            cv.rect(sx + 1, sy + 2, 14, 12, hex(if open { 0x171A24 } else { wall }));
            cv.rect_outline(sx + 1, sy + 2, 14, 12, hex(if open { glow } else { wall_hi }));
            for i in 0..3 { cv.rect(sx + 4 + i * 2, sy + 5 + i * 3, 9 - i * 2, 2, hex(if open { 0x8C8390 } else { 0x716A72 })); }
            if !open { cv.rect(sx + 4, sy + 3, 8, 2, hex(0xD1876C)); }
        }
        tiles::CHEST => {
            cv.rect(sx + 2, sy + 6, 12, 8, hex(0x3A241F));
            cv.rect(sx + 3, sy + 7, 10, 6, hex(0xB27A43));
            cv.rect(sx + 3, sy + 4, 10, 3, hex(0xDFB66A));
            cv.rect(sx + 7, sy + 5, 3, 8, hex(glow));
            cv.pset(sx + 8, sy + 2, hex(0xFFF5C5));
        }
        tiles::MUSHROOM => {
            cv.rect(sx + 7, sy + 8, 3, 6, hex(0xECE4CC));
            cv.rect(sx + 4, sy + 6, 9, 4, hex(glow));
            cv.rect(sx + 6, sy + 4, 5, 3, hex(glow));
            cv.pset(sx + 7, sy + 5, hex(0xFFFFFF));
        }
        _ => {}
    }
}

pub fn draw_fountain(cv: &mut Canvas, sx: i32, sy: i32, tick: u32) {
    // 32x32 (2x2 tiles) ornate stone fountain in Rose Square!
    cv.rect(sx + 1, sy + 3, 30, 28, rgba(15, 20, 30, 80));
    cv.rect(sx + 2, sy + 2, 28, 28, hex(0x6D7582));
    cv.rect(sx + 4, sy + 4, 24, 24, hex(0x9BA3B0));
    cv.rect(sx + 6, sy + 6, 20, 20, hex(0x3689D4));
    let sp = ((tick / 10) & 3) as i32;
    // Shimmering water ripples
    cv.rect(sx + 8 + sp, sy + 10, 5, 1, hex(0x8CD6FF));
    cv.rect(sx + 16 - sp, sy + 21, 6, 1, hex(0x8CD6FF));
    // Center stone pedestal + cascading water jets!
    cv.rect(sx + 13, sy + 11, 6, 10, hex(0xB8C0CC));
    cv.rect(sx + 12, sy + 10, 8, 3, hex(0xDCE2EC));
    cv.rect(sx + 14, sy + 6 - (sp & 1), 4, 5, hex(0xD6F4FF));
    cv.pset(sx + 10 - (sp & 1), sy + 12, hex(0xE8FAFF));
    cv.pset(sx + 21 + (sp & 1), sy + 12, hex(0xE8FAFF));
    cv.pset(sx + 11, sy + 16 + (sp & 1), hex(0xBCEBFF));
    cv.pset(sx + 20, sy + 16 + (sp & 1), hex(0xBCEBFF));
}

pub fn draw_tree(cv: &mut Canvas, sx: i32, sy: i32, season: Season, sway: i32) {
    cv.ellipse_shadow(sx + 8, sy + 14, 9, 4);
    // Trunk
    cv.rect(sx + 5, sy + 3, 6, 12, hex(0x6E4224));
    cv.rect(sx + 6, sy + 3, 3, 11, hex(0x8A5632));
    // Canopy colors by season
    let (c_dark, c_mid, c_hi) = match season {
        Season::Primavera => (hex(0x2F7A3E), hex(0x47A34E), hex(0x7CE06C)),
        Season::Verao => (hex(0x266E34), hex(0x3B9642), hex(0x69C955)),
        Season::Outono => (hex(0xA33B24), hex(0xD9652B), hex(0xF5A638)),
        Season::Inverno => (hex(0x4E757A), hex(0x7CA3A8), hex(0xE8F6FA)),
    };
    let ox = sx + sway;
    cv.rect(ox - 4, sy - 12, 24, 14, c_dark);
    cv.rect(ox - 2, sy - 16, 20, 16, c_mid);
    cv.rect(ox + 1, sy - 19, 14, 8, c_hi);
    cv.rect(ox - 1, sy - 13, 8, 6, c_hi);
    cv.rect(ox - 6, sy - 9, 5, 6, c_dark);
    cv.rect(ox + 17, sy - 11, 5, 7, c_dark);
    cv.rect(ox + 3, sy - 21, 10, 3, c_mid);
    cv.rect(ox + 2, sy - 15, 5, 3, c_hi);
    cv.rect(ox + 11, sy - 17, 5, 3, c_hi);
    cv.rect(ox + 15, sy - 8, 4, 2, c_mid);
    cv.pset(ox + 4, sy - 8, c_dark);
    cv.pset(ox + 13, sy - 5, c_dark);
    // Blossoms in spring!
    if season == Season::Primavera {
        cv.pset(ox + 2, sy - 14, hex(0xFF9EBB));
        cv.pset(ox + 11, sy - 11, hex(0xFF9EBB));
        cv.pset(ox + 6, sy - 7, hex(0xFFC2D4));
    }
}

pub fn draw_farm_plot(cv: &mut Canvas, sx: i32, sy: i32, plot: &FarmPlot, soil_neighbors: u8, tick: u32) {
    if plot.tilled {
        let border = if plot.watered { hex(0x2E180B) } else { hex(0x5E381D) };
        let soil = if plot.watered { hex(0x4F2D17) } else { hex(0x915E38) };
        let ridge = if plot.watered { hex(0x381E0E) } else { hex(0x734727) };
        let hi = if plot.watered { hex(0x694024) } else { hex(0xAD754B) };

        let x0 = if (soil_neighbors & 8) != 0 { 0 } else { 1 };
        let x1 = if (soil_neighbors & 2) != 0 { 16 } else { 15 };
        let y0 = if (soil_neighbors & 1) != 0 { 0 } else { 1 };
        let y1 = if (soil_neighbors & 4) != 0 { 16 } else { 15 };

        cv.rect(sx + x0, sy + y0, x1 - x0, y1 - y0, soil);
        if (soil_neighbors & 1) == 0 { cv.rect(sx + x0, sy + y0, x1 - x0, 1, border); }
        if (soil_neighbors & 4) == 0 { cv.rect(sx + x0, sy + y1 - 1, x1 - x0, 1, border); }
        if (soil_neighbors & 8) == 0 { cv.rect(sx + x0, sy + y0, 1, y1 - y0, border); }
        if (soil_neighbors & 2) == 0 { cv.rect(sx + x1 - 1, sy + y0, 1, y1 - y0, border); }

        for ry in [4, 8, 12] {
            cv.rect(sx + x0 + 1, sy + ry, (x1 - x0 - 2).max(2), 2, ridge);
            cv.rect(sx + x0 + 1, sy + ry - 1, (x1 - x0 - 2).max(2), 1, hi);
        }
        if plot.watered {
            // Subtle wet soil sheen!
            cv.pset(sx + 4, sy + 5, hex(0x7DA6C4));
            cv.pset(sx + 11, sy + 10, hex(0x7DA6C4));
        }
    }

    // Obstacles
    match plot.obstacle {
        obstacle::WEED => {
            // Weed
            cv.rect(sx + 4, sy + 8, 8, 6, hex(0x3E8A34));
            cv.rect(sx + 3, sy + 6, 3, 4, hex(0x59B548));
            cv.rect(sx + 9, sy + 5, 4, 5, hex(0x59B548));
            cv.pset(sx + 6, sy + 5, hex(0x7CE065));
        }
        obstacle::STONE => {
            // Stone
            cv.ellipse_shadow(sx + 8, sy + 13, 6, 2);
            cv.rect(sx + 3, sy + 6, 10, 7, hex(0x6D7380));
            cv.rect(sx + 4, sy + 5, 8, 6, hex(0x949BA8));
            cv.rect(sx + 5, sy + 6, 4, 2, hex(0xB9C0CC));
        }
        obstacle::BRANCH => {
            // Wood branch / stump
            cv.rect(sx + 2, sy + 8, 12, 5, hex(0x6E4223));
            cv.rect(sx + 3, sy + 7, 10, 3, hex(0x966038));
            cv.rect(sx + 11, sy + 8, 2, 3, hex(0xCFA06B));
        }
        obstacle::ORE_ROCK => {
            // Copper/Gold Ore Rock
            cv.ellipse_shadow(sx + 8, sy + 13, 6, 2);
            cv.rect(sx + 3, sy + 5, 10, 8, hex(0x585E6B));
            cv.rect(sx + 4, sy + 4, 8, 7, hex(0x767E8F));
            cv.rect(sx + 5, sy + 6, 2, 2, hex(0xF08B3E));
            cv.rect(sx + 9, sy + 8, 2, 2, hex(0xFFD24D));
            cv.pset(sx + 7, sy + 5, hex(0xFFAE52));
        }
        obstacle::WILDFLOWER => {
            // Wildflower
            cv.rect(sx + 7, sy + 8, 2, 6, hex(0x3D9436));
            cv.rect(sx + 5, sy + 4, 6, 5, hex(0xFF75A0));
            cv.rect(sx + 7, sy + 6, 2, 2, hex(0xFFE45E));
        }
        obstacle::TALL_GRASS => {
            // Swaying tall fodder grass
            let sw = (((tick / 20) as i32 + sx) & 1) - 1;
            for gx in [3, 6, 9, 12] {
                cv.rect(sx + gx, sy + 6, 2, 8, hex(0x459939));
                cv.rect(sx + gx + sw, sy + 2, 2, 5, hex(0x6FD156));
            }
        }
        obstacle::EGG => {
            // Fresh Egg laid in pasture!
            cv.ellipse_shadow(sx + 8, sy + 13, 4, 2);
            cv.rect(sx + 5, sy + 6, 6, 7, hex(0xF5EFE0));
            cv.rect(sx + 6, sy + 5, 4, 7, hex(0xFFFFFF));
        }
        _ => {}
    }

    if plot.has_crop {
        if let Some(kind) = CropKind::from_u8(plot.crop) {
            let def = kind.def();
            let stage = if plot.harvest_ready {
                3
            } else if plot.days_grown == 0 {
                0
            } else if plot.days_grown * 2 < def.days_to_grow {
                1
            } else {
                2
            };
            draw_crop_sprite(cv, sx, sy, kind, stage, tick);
        }
    }
}

pub fn draw_crop_sprite(cv: &mut Canvas, sx: i32, sy: i32, kind: CropKind, stage: u8, tick: u32) {
    match stage {
        0 => {
            // Planted seeds
            let sc = hex(0xE3C178);
            cv.pset(sx + 5, sy + 6, sc);
            cv.pset(sx + 10, sy + 6, sc);
            cv.pset(sx + 7, sy + 10, sc);
            cv.pset(sx + 11, sy + 11, sc);
        }
        1 => {
            // Cute green sprouts
            cv.rect(sx + 7, sy + 8, 2, 5, hex(0x4CA638));
            cv.rect(sx + 4, sy + 6, 3, 2, hex(0x76D957));
            cv.rect(sx + 9, sy + 6, 3, 2, hex(0x76D957));
            cv.pset(sx + 5, sy + 6, hex(0xB4EB7D));
            cv.pset(sx + 10, sy + 6, hex(0xB4EB7D));
            cv.rect(sx + 6, sy + 12, 4, 1, hex(0x284F24));
        }
        2 => {
            // Leafy growing plant
            cv.rect(sx + 4, sy + 5, 8, 8, hex(0x33852E));
            cv.rect(sx + 3, sy + 4, 10, 5, hex(0x52B844));
            cv.rect(sx + 5, sy + 2, 6, 3, hex(0x74D95B));
            cv.rect(sx + 7, sy + 5, 2, 7, hex(0x286D2C));
            cv.pset(sx + 4, sy + 5, hex(0xA5E771));
            cv.pset(sx + 11, sy + 6, hex(0xA5E771));
            cv.rect(sx + 5, sy + 10, 2, 2, hex(0x4AA43A));
            match kind {
                CropKind::Corn | CropKind::Sunflower => {
                    cv.rect(sx + 7, sy - 2, 2, 7, hex(0x368832));
                    cv.rect(sx + 5, sy + 2, 2, 3, hex(0x91D564));
                    cv.rect(sx + 9, sy + 1, 2, 3, hex(0x91D564));
                    if kind == CropKind::Sunflower {
                        cv.rect(sx + 6, sy - 3, 4, 3, hex(0xCBA841));
                    }
                }
                CropKind::Strawberry | CropKind::Tomato | CropKind::Blueberry => {
                    cv.pset(sx + 5, sy + 6, hex(0xFFF4DF));
                    cv.pset(sx + 10, sy + 7, hex(0xFFF4DF));
                    cv.pset(sx + 5, sy + 5, hex(0xEBCB74));
                }
                CropKind::Pumpkin | CropKind::Melon => {
                    cv.rect(sx + 2, sy + 9, 4, 2, hex(0x69B44E));
                    cv.rect(sx + 10, sy + 10, 4, 2, hex(0x69B44E));
                }
                _ => {}
            }
        }
        _ => {
            // Stage 3: Ripe, distinct pixel art for all 12 crops!
            let leaf_d = hex(0x2D7A2B);
            let leaf_l = hex(0x56BD48);
            match kind {
                CropKind::Turnip => {
                    cv.rect(sx + 4, sy + 1, 8, 5, leaf_l);
                    cv.rect(sx + 4, sy + 6, 8, 8, hex(0xF5F2FA));
                    cv.rect(sx + 4, sy + 6, 8, 3, hex(0xA84EC9)); // Purple crown
                    cv.rect(sx + 6, sy + 9, 3, 4, hex(0xFFFFFF));
                }
                CropKind::Potato => {
                    cv.rect(sx + 3, sy + 2, 10, 6, leaf_l);
                    cv.rect(sx + 3, sy + 8, 5, 5, hex(0xC9934B));
                    cv.rect(sx + 8, sy + 9, 5, 4, hex(0xDEB068));
                }
                CropKind::Strawberry => {
                    cv.rect(sx + 2, sy + 3, 12, 9, leaf_d);
                    cv.rect(sx + 3, sy + 2, 10, 6, leaf_l);
                    cv.rect(sx + 4, sy + 7, 3, 4, hex(0xF0324B));
                    cv.rect(sx + 9, sy + 6, 3, 4, hex(0xF0324B));
                    cv.pset(sx + 5, sy + 8, hex(0xFFAEC0));
                    cv.pset(sx + 10, sy + 7, hex(0xFFAEC0));
                }
                CropKind::Carrot => {
                    cv.rect(sx + 4, sy + 1, 8, 5, leaf_l);
                    cv.rect(sx + 5, sy + 6, 6, 7, hex(0xF57A22));
                    cv.rect(sx + 6, sy + 12, 4, 2, hex(0xD95E14));
                    cv.rect(sx + 6, sy + 7, 2, 4, hex(0xFFA347));
                }
                CropKind::Tomato => {
                    cv.rect(sx + 7, sy - 1, 2, 14, hex(0x7A512E)); // Stake
                    cv.rect(sx + 3, sy + 2, 10, 10, leaf_d);
                    cv.rect(sx + 4, sy + 1, 8, 6, leaf_l);
                    cv.rect(sx + 3, sy + 5, 4, 4, hex(0xEB2F2F));
                    cv.rect(sx + 9, sy + 7, 4, 4, hex(0xEB2F2F));
                    cv.pset(sx + 4, sy + 6, hex(0xFF9E9E));
                }
                CropKind::Corn => {
                    cv.rect(sx + 5, sy - 4, 6, 17, leaf_d);
                    cv.rect(sx + 4, sy - 2, 8, 8, leaf_l);
                    cv.rect(sx + 3, sy + 2, 3, 6, hex(0xFFD238));
                    cv.rect(sx + 10, sy + 4, 3, 6, hex(0xFFD238));
                    cv.rect(sx + 6, sy - 6, 4, 2, hex(0xE8BA4A));
                }
                CropKind::Blueberry => {
                    cv.rect(sx + 2, sy + 3, 12, 10, leaf_d);
                    cv.rect(sx + 3, sy + 2, 10, 7, leaf_l);
                    for (bx, by) in [(4, 6), (8, 5), (10, 8), (6, 9)] {
                        cv.rect(sx + bx, sy + by, 3, 3, hex(0x3B5CE6));
                        cv.pset(sx + bx, sy + by, hex(0x8CA8FF));
                    }
                }
                CropKind::Melon => {
                    cv.rect(sx + 2, sy + 8, 12, 4, leaf_l);
                    cv.rect(sx + 3, sy + 3, 10, 10, hex(0xF26D85));
                    cv.rect(sx + 4, sy + 2, 8, 10, hex(0xFF8FA3));
                    cv.rect(sx + 5, sy + 4, 3, 3, hex(0xFFC4CF));
                    cv.rect(sx + 7, sy + 1, 2, 2, leaf_d);
                }
                CropKind::Eggplant => {
                    cv.rect(sx + 3, sy + 2, 10, 9, leaf_d);
                    cv.rect(sx + 4, sy + 1, 8, 5, leaf_l);
                    cv.rect(sx + 4, sy + 6, 3, 6, hex(0x632A8C));
                    cv.rect(sx + 9, sy + 5, 3, 6, hex(0x632A8C));
                    cv.pset(sx + 5, sy + 7, hex(0xAE73DB));
                }
                CropKind::Pumpkin => {
                    cv.rect(sx + 2, sy + 4, 12, 9, hex(0xD96518));
                    cv.rect(sx + 4, sy + 4, 8, 9, hex(0xF58225));
                    cv.rect(sx + 6, sy + 4, 4, 9, hex(0xFFA03B));
                    cv.rect(sx + 7, sy + 1, 2, 3, leaf_d);
                }
                CropKind::Sunflower => {
                    cv.rect(sx + 7, sy + 5, 2, 9, leaf_d);
                    cv.rect(sx + 4, sy + 8, 8, 3, leaf_l);
                    cv.rect(sx + 3, sy - 3, 10, 10, hex(0xFFD026));
                    cv.rect(sx + 5, sy - 1, 6, 6, hex(0x6E3D1C));
                }
                CropKind::Cauliflower => {
                    cv.rect(sx + 1, sy + 5, 14, 8, leaf_l);
                    cv.rect(sx + 3, sy + 3, 10, 8, hex(0xEDEADE));
                    cv.rect(sx + 4, sy + 2, 8, 7, hex(0xFFFFFF));
                }
            }
            // Subtle ripe sparkle pulse!
            if ((tick / 15) & 3) == 0 {
                cv.pset(sx + 2, sy + 1, hex(0xFFF9B0));
                cv.pset(sx + 1, sy + 2, hex(0xFFFFFF));
                cv.pset(sx + 3, sy + 2, hex(0xFFFFFF));
            }
        }
    }
}

pub fn draw_building(
    cv: &mut Canvas,
    sx: i32,
    sy: i32,
    w_tiles: i32,
    h_tiles: i32,
    roof_col: u32,
    wall_col: u32,
    door_offset_tiles: i32,
    sign_kind: u8,
    is_night: bool,
) {
    let pw = w_tiles * 16;
    let ph = h_tiles * 16;
    let roof_h = (ph * 55) / 100;

    // Ground shadow
    cv.rect(sx + 3, sy + ph - 2, pw, 5, rgba(15, 20, 30, 80));

    // Walls
    cv.rect(sx + 2, sy + roof_h - 4, pw - 4, ph - roof_h + 4, wall_col);
    cv.rect_outline(sx + 2, sy + roof_h - 4, pw - 4, ph - roof_h + 4, darken(wall_col, 65, 100));

    // Timber beams
    let beam = hex(0x593A22);
    cv.rect(sx + 2, sy + roof_h - 4, 3, ph - roof_h + 4, beam);
    cv.rect(sx + pw - 5, sy + roof_h - 4, 3, ph - roof_h + 4, beam);
    for wx in (sx + 19..sx + pw - 6).step_by(18) {
        cv.rect(wx, sy + roof_h + 1, 2, ph - roof_h - 5, darken(wall_col, 82, 100));
        cv.pset(wx + 4, sy + ph - 9, hex(0xE6D2B3));
    }
    cv.rect(sx + 3, sy + ph - 5, pw - 6, 3, hex(0x847D75));
    for wx in (sx + 8..sx + pw - 5).step_by(13) {
        cv.rect(wx, sy + ph - 5, 1, 2, hex(0x5E5A59));
    }

    // Pitched shingled roof
    let roof_dark = darken(roof_col, 72, 100);
    let roof_hi = blend(roof_col, hex(0xFFFFFF), 45);
    cv.rect(sx - 2, sy + 4, pw + 4, roof_h, roof_col);
    cv.rect(sx, sy, pw, 6, roof_hi);
    for ry in (8..roof_h).step_by(6) {
        cv.rect(sx - 2, sy + ry, pw + 4, 2, roof_dark);
        let offset = if (ry / 6) & 1 == 0 { 2 } else { 8 };
        for rx in (offset..pw - 3).step_by(12) {
            cv.rect(sx + rx, sy + ry + 2, 5, 1, roof_hi);
            cv.pset(sx + rx + 7, sy + ry + 4, roof_dark);
        }
    }
    cv.rect_outline(sx - 2, sy + 4, pw + 4, roof_h, darken(roof_col, 50, 100));

    // Chimney
    cv.rect(sx + pw - 16, sy - 8, 9, 14, hex(0x8C4A3E));
    cv.rect(sx + pw - 17, sy - 9, 11, 3, hex(0x633229));

    // Door
    let dx = sx + door_offset_tiles * 16;
    let dy = sy + ph - 20;
    cv.rect(dx + 1, dy, 14, 20, hex(0x4F2D18));
    cv.rect(dx + 3, dy + 2, 10, 18, hex(0x7D4A28));
    cv.rect(dx + 4, dy + 3, 2, 15, hex(0x966039));
    cv.rect(dx + 8, dy + 3, 1, 15, hex(0x5D361D));
    cv.rect(dx + 10, dy + 10, 2, 2, hex(0xFFD24D)); // Golden doorknob
    cv.rect(dx - 2, dy + 19, 20, 2, hex(0xB2A695));

    // Cozy windows (glow warm amber at dusk/night!)
    let win_col = if is_night { hex(0xFFE17D) } else { hex(0x8ED2FF) };
    for wx in [sx + 10, sx + pw - 24] {
        if (wx - dx).abs() > 14 {
            cv.rect(wx, sy + roof_h + 4, 12, 11, hex(0x4F2D18));
            cv.rect(wx + 2, sy + roof_h + 6, 8, 7, win_col);
            cv.rect(wx + 5, sy + roof_h + 6, 2, 7, hex(0x4F2D18));
            cv.rect(wx - 2, sy + roof_h + 5, 2, 9, hex(0x8D603B));
            cv.rect(wx + 12, sy + roof_h + 5, 2, 9, hex(0x8D603B));
            cv.pset(wx + 3, sy + roof_h + 7, hex(0xE9F4FF));
            // Flowerbox under window!
            cv.rect(wx - 1, sy + roof_h + 15, 14, 3, hex(0x7D4A28));
            cv.pset(wx + 2, sy + roof_h + 14, hex(0xFF6B8B));
            cv.pset(wx + 9, sy + roof_h + 14, hex(0xFFE059));
        }
    }

    // Hanging shop signboard icon!
    if sign_kind > 0 {
        let sgx = dx + 18;
        let sgy = dy - 2;
        cv.rect(sgx, sgy, 14, 12, hex(0xF5E6C8));
        cv.rect_outline(sgx, sgy, 14, 12, hex(0x593A22));
        match sign_kind {
            1 => {
                // Seed/Turnip sign (General Store)
                cv.rect(sgx + 5, sgy + 2, 4, 3, hex(0x4BB543));
                cv.rect(sgx + 4, sgy + 5, 6, 5, hex(0xA84EC9));
            }
            2 => {
                // Cow/Ranch sign
                cv.rect(sgx + 3, sgy + 3, 8, 6, hex(0xFFFFFF));
                cv.rect(sgx + 4, sgy + 3, 3, 3, hex(0x2B2D38));
                cv.rect(sgx + 4, sgy + 7, 6, 3, hex(0xFFA6B8));
            }
            3 => {
                // Blacksmith anvil/pickaxe sign
                cv.rect(sgx + 3, sgy + 6, 8, 4, hex(0x4A5263));
                cv.rect(sgx + 5, sgy + 3, 4, 3, hex(0xF08B3E));
            }
            4 => {
                // Tavern mug/cake sign
                cv.rect(sgx + 4, sgy + 4, 6, 6, hex(0xE09B36));
                cv.rect(sgx + 4, sgy + 2, 6, 3, hex(0xFFFFFF));
            }
            _ => {}
        }
    }
}

pub fn draw_animal(cv: &mut Canvas, sx: i32, sy: i32, a: &Animal, tick: u32) {
    let bob = if (a.vx.abs() + a.vy.abs()) > 0.1 {
        (a.anim_phase as i32) & 1
    } else {
        0
    };
    let y = sy - bob;
    let flip = a.dir == 3; // facing right
    let out = hex(0x24191E);

    match a.kind {
        AnimalKind::Chicken => {
            cv.ellipse_shadow(sx + 8, sy + 14, 5, 2);
            // 1px dark silhouette outline + plump white body
            cv.rect(sx + 3, y + 5, 10, 8, out);
            cv.rect(sx + 4, y + 4, 8, 9, out);
            cv.rect(sx + 4, y + 6, 8, 6, hex(0xFFFDF7));
            cv.rect(sx + 5, y + 5, 6, 7, hex(0xFFFFFF));
            cv.rect(sx + 4, y + 10, 8, 2, hex(0xE8DEC8)); // Shaded belly
            // Wing
            cv.rect(sx + 6, y + 7, 4, 3, hex(0xE0D4BE));
            cv.rect(sx + 7, y + 7, 2, 1, hex(0xFFFFFF));
            cv.pset(sx + 10, y + 9, hex(0xBFB39E));
            cv.rect(if flip { sx + 2 } else { sx + 12 }, y + 5, 2, 3, hex(0xF2EBDD));
            // Red comb, wattle & beak
            let hx = if flip { sx + 9 } else { sx + 4 };
            let bx = if flip { sx + 13 } else { sx + 2 };
            cv.rect(hx, y + 2, 3, 2, hex(0xE63946));
            cv.pset(bx, y + 6, hex(0xFFA826));
            cv.pset(bx, y + 7, hex(0xD94545));
            cv.pset(if flip { sx + 10 } else { sx + 5 }, y + 5, out); // eye
            cv.pset(if flip { sx + 10 } else { sx + 5 }, y + 4, hex(0xFFFFFF));
            // Feet
            cv.pset(sx + 6, sy + 13, hex(0xEB9426));
            cv.pset(sx + 9, sy + 13, hex(0xEB9426));
            cv.rect(sx + 5, sy + 14, 3, 1, hex(0xEB9426));
            cv.rect(sx + 8, sy + 14, 3, 1, hex(0xEB9426));
        }
        AnimalKind::Cow => {
            cv.ellipse_shadow(sx + 8, sy + 15, 8, 3);
            // Outlined plump spotted dairy cow!
            cv.rect(sx, y + 3, 16, 10, out);
            cv.rect(sx + 1, y + 4, 14, 8, hex(0xFFFFFF));
            cv.rect(sx + 1, y + 10, 14, 2, hex(0xE0D8CE));
            cv.rect(sx + 3, y + 4, 4, 4, hex(0x2B2E3B));
            cv.rect(sx + 9, y + 6, 4, 4, hex(0x2B2E3B));
            cv.pset(sx + 5, y + 5, hex(0x515466));
            cv.pset(sx + 11, y + 7, hex(0x515466));
            cv.rect(sx + 7, y + 4, 3, 1, hex(0xFFF8EC));
            let tail_x = if flip { sx } else { sx + 15 };
            cv.rect(tail_x, y + 6, 2, 5, hex(0xE0D8CE));
            cv.rect(tail_x, y + 10, 2, 2, out);
            // Pink udder
            cv.rect(sx + 6, y + 12, 4, 2, hex(0xFF9EB5));
            cv.pset(sx + 7, sy + 14, hex(0xD9778E));
            cv.pset(sx + 9, sy + 14, hex(0xD9778E));
            // Legs
            cv.rect(sx + 2, sy + 12, 2, 3, out);
            cv.rect(sx + 12, sy + 12, 2, 3, out);
            // Head + pink snout + horns + golden bell
            let hx = if flip { sx + 10 } else { sx - 2 };
            cv.rect(hx - 1, y + 1, 9, 9, out);
            cv.rect(hx, y + 2, 7, 7, hex(0xFFFFFF));
            cv.rect(hx, y + 6, 7, 3, hex(0xFFB0C2));
            cv.pset(hx + 1, y + 7, hex(0xD9778E));
            cv.pset(hx + 5, y + 7, hex(0xD9778E));
            cv.pset(hx + 1, y, hex(0xE8D29B));
            cv.pset(hx + 5, y, hex(0xE8D29B));
            cv.pset(hx + 1, y + 4, out);
            cv.pset(hx + 5, y + 4, out);
            cv.pset(hx + 2, y + 3, hex(0xFFFFFF));
            cv.rect(hx + 1, y + 9, 6, 1, hex(0xA46F44));
            cv.rect(hx + 2, y + 9, 3, 2, hex(0xFFD23F));
        }
        AnimalKind::Sheep => {
            cv.ellipse_shadow(sx + 8, sy + 15, 7, 3);
            if a.wool_days == 0 {
                // Outlined cloud-fluffy wool coat!
                cv.rect(sx, y + 2, 16, 11, out);
                cv.rect(sx + 2, y + 1, 12, 12, out);
                cv.rect(sx + 1, y + 3, 14, 9, hex(0xEDE3CE));
                cv.rect(sx + 2, y + 2, 12, 9, hex(0xFFFDF5));
                cv.pset(sx + 4, y + 5, hex(0xD9CEB8));
                cv.pset(sx + 10, y + 8, hex(0xD9CEB8));
                for (wx, wy) in [(3, 3), (8, 2), (12, 4), (5, 9), (10, 10)] {
                    cv.rect(sx + wx, y + wy, 2, 1, hex(0xFFFFFF));
                }
                cv.pset(sx + 7, y + 6, hex(0xC9BEA9));
            } else {
                // Outlined cute shorn coat!
                cv.rect(sx + 2, y + 5, 12, 7, out);
                cv.rect(sx + 3, y + 6, 10, 5, hex(0xE6D8C5));
                cv.rect(sx + 4, y + 7, 7, 1, hex(0xF4EBDD));
            }
            // Legs
            cv.rect(sx + 4, sy + 12, 2, 3, hex(0x3B2A23));
            cv.rect(sx + 10, sy + 12, 2, 3, hex(0x3B2A23));
            // Cute dark face
            let hx = if flip { sx + 10 } else { sx };
            cv.rect(hx - 1, y + 3, 8, 7, out);
            cv.rect(hx, y + 4, 6, 5, hex(0x4A3830));
            cv.rect(hx + 1, y + 2, 4, 2, hex(0xFFFDF5));
            cv.pset(hx + 1, y + 6, hex(0xFFFFFF));
            cv.pset(hx + 4, y + 6, hex(0xFFFFFF));
            cv.pset(hx + 2, y + 7, hex(0xBC9987));
        }
    }

    // Floating emote bubble above animal
    if a.emote_timer > 0.0 || (a.product_ready && ((tick / 30) & 1) == 0) {
        let ey = y - 8 - (((tick / 8) & 1) as i32);
        if a.emote_timer > 0.0 && a.emote_kind == 1 {
            draw_mini_heart(cv, sx + 5, ey, hex(0xFF4769));
        } else if a.product_ready {
            cv.pset(sx + 8, ey + 1, hex(0xFFE866));
            cv.pset(sx + 7, ey + 2, hex(0xFFFFFF));
            cv.pset(sx + 9, ey + 2, hex(0xFFFFFF));
            cv.pset(sx + 8, ey + 3, hex(0xFFE866));
        }
    }
}

pub fn draw_critter(cv: &mut Canvas, sx: i32, sy: i32, c: &Critter, tick: u32) {
    let gy = sy;
    let ay = sy - (c.z as i32);
    cv.pset(sx + 1, gy + 3, rgba(15, 20, 30, 75));
    if c.kind == 0 {
        // Fluttering butterfly!
        let flap = ((tick / 5 + (c.phase as u32)) & 1) == 0;
        let col = hex(c.color & 0xFFFFFF);
        cv.rect(sx + 2, ay, 1, 3, hex(0x2B2129));
        if flap {
            cv.rect(sx, ay - 1, 2, 2, col);
            cv.rect(sx + 3, ay - 1, 2, 2, col);
            cv.pset(sx, ay + 1, hex(0xFFFFFF));
            cv.pset(sx + 4, ay + 1, hex(0xFFFFFF));
        } else {
            cv.rect(sx + 1, ay, 1, 2, col);
            cv.rect(sx + 3, ay, 1, 2, col);
        }
    } else {
        // Cute little sparrow bird!
        let flap = c.z > 1.0 && ((tick / 4) & 1) == 0;
        let flip = c.vx >= 0.0;
        cv.rect(sx, ay, 5, 3, hex(0x8C5E3C));
        cv.rect(sx + 1, ay + 1, 3, 2, hex(0xDFC9A6));
        let bx = if flip { sx + 5 } else { sx - 1 };
        cv.pset(bx, ay + 1, hex(0xFFA826));
        if flap {
            cv.rect(sx + 1, ay - 2, 3, 2, hex(0xA87650));
        }
    }
}

pub fn draw_mini_heart(cv: &mut Canvas, x: i32, y: i32, col: u32) {
    cv.rect(x + 1, y, 2, 2, col);
    cv.rect(x + 4, y, 2, 2, col);
    cv.rect(x, y + 1, 7, 2, col);
    cv.rect(x + 1, y + 3, 5, 1, col);
    cv.rect(x + 2, y + 4, 3, 1, col);
    cv.pset(x + 3, y + 5, col);
}

pub fn draw_humanoid(
    cv: &mut Canvas,
    sx: i32,
    sy: i32,
    dir: u8,
    walk_frame: u8,
    skin: u32,
    hair: u32,
    outfit: u32,
    accent: u32,
    has_straw_hat: bool,
) {
    let bob = if walk_frame == 1 || walk_frame == 3 { 1 } else { 0 };
    let y = sy - 6 - bob;
    let out = hex(0x23191E);
    let hair_hi = blend(hair, hex(0xFFFFFF), 55);
    let boots = hex(0x4A2E1B);
    let outfit_hi = blend(outfit, hex(0xFFFFFF), 45);
    let outfit_lo = blend(outfit, out, 55);
    let skin_hi = blend(skin, hex(0xFFFFFF), 35);
    let skin_lo = blend(skin, out, 85);

    cv.ellipse_shadow(sx + 8, sy + 14, 6, 2);

    if dir == 2 || dir == 3 {
        // True side-profile sprite for Left (2) and Right (3)!
        let right = dir == 3;
        let stride = if walk_frame == 1 { 2 } else if walk_frame == 3 { -2 } else { 0 };

        // Side-stepping boots with outline
        cv.rect(sx + 5 + stride, sy + 9, 3, 5, out);
        cv.rect(sx + 8 - stride, sy + 9, 3, 5, out);
        cv.rect(sx + 6 + stride, sy + 10, 2, 3, boots);
        cv.rect(sx + 8 - stride, sy + 10, 2, 3, boots);
        cv.pset(sx + 6 + stride, sy + 11, hex(0x765033));
        cv.pset(sx + 9 - stride, sy + 11, hex(0x765033));

        // Profile torso
        cv.rect(sx + 4, y + 9, 8, 8, out);
        cv.rect(sx + 5, y + 10, 6, 6, outfit);
        cv.rect(sx + 6, y + 11, 4, 5, accent);
        cv.rect(sx + 5, y + 10, 1, 5, outfit_hi);
        cv.rect(sx + 5, y + 15, 6, 1, outfit_lo);
        cv.pset(sx + 8, y + 13, hex(0xE7C477));

        // Profile head + hair
        cv.rect(sx + 3, y + 1, 10, 9, out);
        cv.rect(sx + 4, y + 2, 8, 7, skin);
        cv.rect(sx + 6, y + 3, 3, 1, skin_hi);
        if right {
            cv.rect(sx + 3, y + 1, 6, 7, hair);
            cv.rect(sx + 4, y + 1, 6, 2, hair_hi);
            cv.pset(sx + 10, y + 5, out); // Profile eye
            cv.pset(sx + 9, y + 6, rgba(255, 130, 150, 140)); // Cheek blush
            cv.pset(sx + 11, y + 7, skin_lo);
        } else {
            cv.rect(sx + 7, y + 1, 6, 7, hair);
            cv.rect(sx + 6, y + 1, 6, 2, hair_hi);
            cv.pset(sx + 5, y + 5, out); // Profile eye
            cv.pset(sx + 6, y + 6, rgba(255, 130, 150, 140));
            cv.pset(sx + 4, y + 7, skin_lo);
        }

        // Swinging foreground arm
        let arm_x = sx + 7 - stride / 2;
        cv.rect(arm_x - 1, y + 10, 4, 6, out);
        cv.rect(arm_x, y + 10, 2, 4, outfit);
        cv.pset(arm_x, y + 11, outfit_hi);
        cv.rect(arm_x, y + 14, 2, 2, skin);
    } else {
        // Front (0) & Back (1) 16-bit outlined character!
        let l_up = if walk_frame == 1 { 1 } else { 0 };
        let r_up = if walk_frame == 3 { 1 } else { 0 };

        // Outlined boots planted cleanly on ground
        cv.rect(sx + 4, sy + 9 - l_up, 4, 5, out);
        cv.rect(sx + 8, sy + 9 - r_up, 4, 5, out);
        cv.rect(sx + 5, sy + 10 - l_up, 2, 3, boots);
        cv.rect(sx + 9, sy + 10 - r_up, 2, 3, boots);
        cv.pset(sx + 5, sy + 11 - l_up, hex(0x765033));
        cv.pset(sx + 9, sy + 11 - r_up, hex(0x765033));

        // Outlined torso & swinging arms
        cv.rect(sx + 2, y + 9, 12, 8, out);
        cv.rect(sx + 4, y + 10, 8, 6, outfit);
        cv.rect(sx + 5, y + 11, 6, 5, accent);
        cv.rect(sx + 4, y + 10, 1, 5, outfit_hi);
        cv.rect(sx + 11, y + 10, 1, 5, outfit_lo);
        cv.rect(sx + 5, y + 15, 6, 1, outfit_lo);
        cv.rect(sx + 5, y + 11, 1, 4, outfit_hi);
        cv.pset(sx + 8, y + 14, hex(0xE7C477));
        cv.rect(sx + 2, y + 10 + r_up, 2, 4, outfit);
        cv.rect(sx + 12, y + 10 + l_up, 2, 4, outfit);
        cv.pset(sx + 2, y + 14 + r_up, skin);
        cv.pset(sx + 13, y + 14 + l_up, skin);

        // Outlined head & hair
        cv.rect(sx + 2, y, 12, 10, out);
        cv.rect(sx + 4, y + 2, 8, 7, skin);
        cv.rect(sx + 5, y + 3, 2, 1, skin_hi);
        cv.rect(sx + 3, y + 1, 10, 3, hair);
        cv.rect(sx + 5, y + 1, 6, 1, hair_hi);

        if dir == 1 {
            // Facing up: full shaded back of hair
            cv.rect(sx + 3, y + 2, 10, 7, hair);
            cv.rect(sx + 5, y + 2, 6, 2, hair_hi);
            cv.pset(sx + 9, y + 6, blend(hair, out, 35));
        } else {
            cv.rect(sx + 3, y + 3, 2, 5, hair);
            cv.rect(sx + 11, y + 3, 2, 5, hair);
            cv.pset(sx + 6, y + 5, out);
            cv.pset(sx + 9, y + 5, out);
            cv.pset(sx + 5, y + 6, rgba(255, 130, 150, 130));
            cv.pset(sx + 10, y + 6, rgba(255, 130, 150, 130));
            cv.rect(sx + 7, y + 7, 2, 1, skin_lo);
            cv.pset(sx + 4, y + 4, hair_hi);
        }
    }

    if has_straw_hat {
        cv.rect(sx, y + 1, 16, 3, out);
        cv.rect(sx + 1, y + 2, 14, 1, hex(0xE8C15A));
        cv.rect(sx + 3, y - 1, 10, 3, out);
        cv.rect(sx + 4, y, 8, 2, hex(0xF5D778));
        cv.rect(sx + 4, y + 1, 8, 1, hex(0xD94545)); // Red ribbon!
        cv.rect(sx + 5, y, 2, 1, hex(0xFFF0AD));
        cv.pset(sx + 11, y + 2, hex(0xB98238));
    }
}

pub fn tool_tier_color(tier: u8) -> u32 {
    match tier {
        1 => hex(0x9BA4B5), // Normal Iron
        2 => hex(0xE07D42), // Copper (Cobre)
        3 => hex(0xDCE6F7), // Silver (Prata)
        4 => hex(0xFFD23F), // Gold (Ouro)
        _ => hex(0x4EE8FF), // Mithril!
    }
}

pub fn draw_tool_swing(cv: &mut Canvas, sx: i32, sy: i32, dir: u8, item: u16, tier: u8, progress: f32) {
    // progress goes from 0.0 (start of swing) to 1.0 (end of swing)
    let metal = tool_tier_color(tier);
    let metal_hi = blend(metal, hex(0xFFFFFF), 110);
    let wood = hex(0x8C552B);

    if item == ITEM_WATERING_CAN {
        // Tilted watering can held in front + animated pouring water droplets!
        let (cx, cy, sp_dx) = match dir {
            0 => (sx + 4, sy + 6, 0),
            1 => (sx + 4, sy - 9, 0),
            2 => (sx - 8, sy + 2, -4),
            _ => (sx + 12, sy + 2, 7),
        };
        cv.rect(cx, cy + 2, 7, 6, metal);
        cv.rect(cx + 1, cy + 1, 5, 2, metal_hi);
        cv.rect(cx + sp_dx, cy + 4, 3, 2, metal);
        // Animated water stream pouring onto target tile!
        let drop_shift = ((progress * 12.0) as i32) & 3;
        let wx = cx + sp_dx + 1;
        let wy = cy + 6;
        cv.pset(wx, wy + drop_shift, hex(0x8CE0FF));
        cv.pset(wx - 2, wy + 2 + drop_shift, hex(0x52B8FF));
        cv.pset(wx + 2, wy + 3 + drop_shift, hex(0x8CE0FF));
        cv.rect(wx - 2, wy + 6, 5, 1, rgba(130, 220, 255, 190));
        return;
    }

    if item == ITEM_SCYTHE || item == ITEM_SHEARS {
        // Wide horizontal crescent slash arc!
        let slash = rgba(235, 248, 255, 210);
        match dir {
            0 => {
                cv.rect(sx - 4, sy + 11, 24, 2, slash);
                cv.rect(sx - 1, sy + 13, 18, 2, metal_hi);
                cv.rect(sx + 6, sy + 6, 2, 6, wood);
            }
            1 => {
                cv.rect(sx - 4, sy - 8, 24, 2, slash);
                cv.rect(sx - 1, sy - 10, 18, 2, metal_hi);
                cv.rect(sx + 6, sy - 5, 2, 6, wood);
            }
            2 => {
                cv.rect(sx - 11, sy - 4, 2, 20, slash);
                cv.rect(sx - 13, sy - 1, 2, 14, metal_hi);
                cv.rect(sx - 6, sy + 4, 6, 2, wood);
            }
            _ => {
                cv.rect(sx + 24, sy - 4, 2, 20, slash);
                cv.rect(sx + 26, sy - 1, 2, 14, metal_hi);
                cv.rect(sx + 16, sy + 4, 6, 2, wood);
            }
        }
        return;
    }

    // Overhead wind-up -> strike arc -> impact for Enxada, Machado, Picareta, Ordenhadeira!
    if progress < 0.32 {
        // Wind-up: tool raised overhead!
        cv.rect(sx + 7, sy - 13, 2, 8, wood);
        cv.rect(sx + 4, sy - 15, 8, 3, metal);
        cv.rect(sx + 5, sy - 15, 6, 1, metal_hi);
    } else {
        // Downward strike in facing direction + motion swoosh!
        let swoosh = rgba(240, 248, 255, 175);
        match dir {
            0 => {
                if progress < 0.72 {
                    cv.rect(sx + 9, sy - 4, 2, 12, swoosh);
                }
                cv.rect(sx + 7, sy + 5, 2, 8, wood);
                cv.rect(sx + 4, sy + 12, 8, 3, metal);
                cv.pset(sx + 5, sy + 12, metal_hi);
            }
            1 => {
                if progress < 0.72 {
                    cv.rect(sx + 5, sy - 12, 2, 8, swoosh);
                }
                cv.rect(sx + 7, sy - 11, 2, 8, wood);
                cv.rect(sx + 4, sy - 13, 8, 3, metal);
            }
            2 => {
                if progress < 0.72 {
                    cv.rect(sx - 8, sy - 5, 8, 2, swoosh);
                }
                cv.rect(sx - 8, sy + 4, 8, 2, wood);
                cv.rect(sx - 11, sy + 1, 3, 7, metal);
                cv.pset(sx - 11, sy + 2, metal_hi);
            }
            _ => {
                if progress < 0.72 {
                    cv.rect(sx + 16, sy - 5, 8, 2, swoosh);
                }
                cv.rect(sx + 16, sy + 4, 8, 2, wood);
                cv.rect(sx + 24, sy + 1, 3, 7, metal);
                cv.pset(sx + 25, sy + 2, metal_hi);
            }
        }
    }
}

pub fn draw_fishing_world(
    cv: &mut Canvas,
    psx: i32,
    psy: i32,
    pdir: u8,
    bx: i32,
    by: i32,
    mode: FishingMode,
    tick: u32,
) {
    // Bamboo rod extending from player's hands in facing direction
    let bamboo = hex(0xC99E44);
    let bamboo_hi = hex(0xE8C76B);
    let out = hex(0x23191E);
    let (tip_x, tip_y) = match pdir {
        0 => {
            cv.rect(psx + 8, psy + 6, 2, 11, bamboo);
            cv.pset(psx + 8, psy + 7, bamboo_hi);
            (psx + 9, psy + 17)
        }
        1 => {
            cv.rect(psx + 8, psy - 10, 2, 11, bamboo);
            (psx + 9, psy - 10)
        }
        2 => {
            cv.rect(psx - 10, psy + 3, 12, 2, bamboo);
            cv.rect(psx - 10, psy + 2, 10, 1, bamboo_hi);
            (psx - 10, psy + 3)
        }
        _ => {
            cv.rect(psx + 14, psy + 3, 12, 2, bamboo);
            cv.rect(psx + 16, psy + 2, 10, 1, bamboo_hi);
            (psx + 25, psy + 3)
        }
    };

    // Animated water ripples around bobber
    let bob_y = if mode == FishingMode::BiteAlert {
        by + (((tick / 2) & 1) as i32) * 2
    } else {
        by + (((tick / 16) & 1) as i32)
    };
    let ring = if ((tick / 12) & 1) == 0 { 6 } else { 4 };
    cv.rect_outline(bx - ring, bob_y - 2, ring * 2, 5, rgba(190, 240, 255, 165));

    // Curved pixel fishing line from rod tip to bobber!
    let steps = 18;
    for s in 0..=steps {
        let t = (s as f32) / (steps as f32);
        let sag = (t * (1.0 - t)) * if mode == FishingMode::Reeling { 3.0 } else { 14.0 };
        let lx = tip_x as f32 + (bx as f32 - tip_x as f32) * t;
        let ly = tip_y as f32 + (bob_y as f32 - tip_y as f32) * t + sag;
        cv.pset(lx as i32, ly as i32, rgba(245, 250, 255, 215));
    }

    // Classic Red & White Pixel Bobber!
    cv.rect(bx - 2, bob_y - 3, 5, 6, out);
    cv.rect(bx - 1, bob_y - 2, 3, 2, hex(0xEB3443));
    cv.rect(bx - 1, bob_y, 3, 2, hex(0xFFFFFF));

    // Golden "!" Bite Alert above bobber & player!
    if mode == FishingMode::BiteAlert {
        for (ax, ay) in [(bx - 2, bob_y - 16), (psx + 6, psy - 19)] {
            cv.rect(ax - 1, ay - 1, 5, 11, out);
            cv.rect(ax, ay, 3, 6, hex(0xFFE03B));
            cv.rect(ax, ay + 7, 3, 2, hex(0xFFE03B));
        }
    }
}

// Renders a crisp 16x16 RGBA item icon directly in WASM!
pub fn render_item_icon_buf(buf: &mut [u32; 256], item: u16, tool_tier: u8) {
    buf.fill(0);
    let mut cv = Canvas { buf, w: 16, h: 16 };
    let metal = tool_tier_color(tool_tier);
    let wood = hex(0x8C552B);

    if item >= ITEM_FISH_BASE && item < ITEM_FISH_BASE + FISH_COUNT as u16 {
        let f = &FISHES[(item - ITEM_FISH_BASE) as usize];
        let body = hex(f.body_col);
        let body_hi = blend(body, hex(0xFFFFFF), 85);
        let fin = hex(f.fin_col);
        let out = hex(0x23191E);
        // Tail fin
        cv.rect(1, 5, 4, 6, out);
        cv.rect(2, 6, 3, 4, fin);
        // Dorsal & ventral fins
        cv.rect(6, 2, 4, 3, fin);
        cv.rect(7, 11, 3, 2, fin);
        // Outlined plump fish body
        cv.rect(4, 4, 10, 8, out);
        cv.rect(5, 3, 8, 10, out);
        cv.rect(5, 5, 8, 6, body);
        cv.rect(6, 4, 6, 8, body);
        cv.rect(6, 4, 5, 2, body_hi);
        cv.rect(6, 10, 6, 2, hex(0xF5EFE6)); // Cream belly
        cv.pset(11, 6, out); // Eye
        if item == ITEM_FISH_BASE + 7 {
            // Tiny golden crown on Rei Dourado!
            cv.rect(8, 1, 4, 2, hex(0xFFE866));
        }
        return;
    }

    if item >= ITEM_SEED_BASE && item < ITEM_SEED_BASE + CROP_COUNT as u16 {
        let idx = (item - ITEM_SEED_BASE) as u8;
        cv.rect(3, 2, 10, 12, hex(0xE8D4AE));
        cv.rect_outline(3, 2, 10, 12, hex(0x7A5835));
        let stripe = match idx {
            0 => hex(0xA84EC9),
            1 => hex(0xC9934B),
            2 => hex(0xF0324B),
            3 => hex(0xF57A22),
            4 => hex(0xEB2F2F),
            5 => hex(0xFFD238),
            6 => hex(0x3B5CE6),
            7 => hex(0xFF8FA3),
            8 => hex(0x632A8C),
            9 => hex(0xF58225),
            10 => hex(0xFFD026),
            _ => hex(0x56BD48),
        };
        cv.rect(4, 5, 8, 4, stripe);
        cv.pset(6, 11, hex(0x5E4022));
        cv.pset(9, 11, hex(0x5E4022));
        return;
    }

    if item >= ITEM_CROP_BASE && item < ITEM_CROP_BASE + CROP_COUNT as u16 {
        if let Some(kind) = CropKind::from_u8((item - ITEM_CROP_BASE) as u8) {
            draw_crop_sprite(&mut cv, 0, 1, kind, 3, 1);
        }
        return;
    }

    match item {
        ITEM_HOE => {
            for i in 0..9 {
                cv.rect(3 + i, 12 - i, 2, 2, wood);
            }
            cv.rect(9, 2, 5, 3, metal);
            cv.rect(12, 4, 2, 4, metal);
        }
        ITEM_WATERING_CAN => {
            cv.rect(4, 5, 8, 8, metal);
            cv.rect(2, 6, 2, 5, darken(metal, 75, 100));
            cv.rect(12, 6, 3, 2, metal);
            cv.rect(13, 4, 2, 2, hex(0x66CCFF));
        }
        ITEM_AXE => {
            for i in 0..9 {
                cv.rect(3 + i, 12 - i, 2, 2, wood);
            }
            cv.rect(8, 2, 6, 5, metal);
            cv.rect(12, 3, 2, 5, hex(0xFFFFFF));
        }
        ITEM_PICKAXE => {
            for i in 0..9 {
                cv.rect(3 + i, 12 - i, 2, 2, wood);
            }
            cv.rect(6, 2, 8, 2, metal);
            cv.rect(12, 3, 2, 5, metal);
        }
        ITEM_SCYTHE => {
            for i in 0..10 {
                cv.rect(3 + i / 2, 13 - i, 2, 2, wood);
            }
            cv.rect(6, 2, 8, 2, metal);
            cv.rect(11, 4, 3, 3, hex(0xFFFFFF));
        }
        ITEM_MILKER => {
            cv.rect(4, 5, 8, 9, hex(0xDCE6F2));
            cv.rect_outline(4, 5, 8, 9, hex(0x6C7A8E));
            cv.rect(5, 2, 6, 2, hex(0x6C7A8E));
        }
        ITEM_SHEARS => {
            cv.rect(3, 9, 4, 4, hex(0xD94545));
            cv.rect(8, 9, 4, 4, hex(0xD94545));
            cv.rect(5, 3, 2, 7, hex(0xDCE6F7));
            cv.rect(8, 3, 2, 7, hex(0xDCE6F7));
        }
        ITEM_FISHING_ROD => {
            // Bamboo rod + line + red/white bobber!
            for i in 0..11 {
                cv.rect(2 + i, 13 - i, 2, 2, hex(0xC99E44));
            }
            cv.rect(12, 4, 1, 6, hex(0xDCEAF7));
            cv.rect(11, 10, 3, 2, hex(0xEB3443));
            cv.rect(11, 12, 3, 2, hex(0xFFFFFF));
        }
        ITEM_EGG | ITEM_GOLDEN_EGG => {
            let c = if item == ITEM_GOLDEN_EGG { hex(0xFFD23F) } else { hex(0xFFFBF0) };
            cv.rect(4, 4, 8, 9, c);
            cv.rect(5, 3, 6, 10, c);
            cv.pset(6, 5, hex(0xFFFFFF));
        }
        ITEM_MILK | ITEM_GOLDEN_MILK => {
            let c = if item == ITEM_GOLDEN_MILK { hex(0xFFE680) } else { hex(0xFFFFFF) };
            cv.rect(5, 2, 6, 3, hex(0xD94E5A));
            cv.rect(4, 5, 8, 9, c);
            cv.rect_outline(4, 5, 8, 9, hex(0x88AACC));
        }
        ITEM_WOOL | ITEM_FINE_WOOL => {
            let c = if item == ITEM_FINE_WOOL { hex(0xFFEBA8) } else { hex(0xFFFDF5) };
            cv.rect(3, 4, 10, 8, c);
            cv.rect(5, 3, 6, 10, c);
            cv.rect(6, 4, 4, 8, hex(0xD94E5A)); // Ribbon around wool bundle
        }
        ITEM_WOOD => {
            cv.rect(2, 5, 12, 6, hex(0x8C552B));
            cv.rect(11, 5, 3, 6, hex(0xD9AD7C));
        }
        ITEM_STONE => {
            cv.rect(3, 5, 10, 7, hex(0x8C93A0));
            cv.rect(5, 4, 6, 4, hex(0xB8C0CC));
        }
        ITEM_ORE => {
            cv.rect(3, 4, 10, 8, hex(0x687080));
            cv.rect(5, 5, 3, 3, hex(0xFF9638));
            cv.rect(9, 8, 3, 3, hex(0xFFD24D));
        }
        ITEM_IRON => {
            cv.rect(3, 5, 10, 8, hex(0x4F5C6A));
            cv.rect(5, 4, 6, 4, hex(0x8FA4AD));
            cv.rect(6, 6, 3, 2, hex(0xC8D5CF));
        }
        ITEM_GEM | ITEM_CRYSTAL => {
            let gem = if item == ITEM_GEM { hex(0xF479BC) } else { hex(0x75E7F4) };
            cv.rect(5, 2, 6, 2, hex(0xFFFFFF));
            cv.rect(3, 4, 10, 5, gem);
            cv.rect(5, 9, 6, 3, gem);
            cv.rect(7, 12, 2, 2, hex(0xFFFFFF));
            cv.pset(6, 5, hex(0xFFFFFF));
        }
        ITEM_CAVE_MUSHROOM => {
            cv.rect(6, 7, 4, 7, hex(0xE7DDC8));
            cv.rect(3, 5, 10, 4, hex(0x90DAB1));
            cv.rect(5, 3, 6, 3, hex(0xA5F2CD));
            cv.pset(7, 4, hex(0xFFFFFF));
        }
        ITEM_FODDER => {
            cv.rect(3, 4, 10, 9, hex(0xE8C252));
            cv.rect(3, 8, 10, 2, hex(0xB57435));
        }
        ITEM_WILDFLOWER => {
            cv.rect(7, 8, 2, 6, hex(0x47A33E));
            cv.rect(4, 3, 8, 6, hex(0xFF709B));
            cv.rect(6, 5, 4, 2, hex(0xFFE866));
        }
        ITEM_BREAD => {
            cv.rect(2, 6, 12, 6, hex(0xC97D36));
            cv.rect(3, 5, 10, 4, hex(0xE8A454));
        }
        ITEM_OMELET => {
            cv.rect(2, 6, 12, 6, hex(0xFFD43B));
            cv.rect(5, 7, 6, 2, hex(0xEB3B3B));
        }
        ITEM_CAKE => {
            cv.rect(3, 6, 10, 7, hex(0xFFF3E0));
            cv.rect(3, 9, 10, 2, hex(0xFF6B8B));
            cv.rect(6, 3, 4, 3, hex(0xEB2F48));
        }
        ITEM_JUICE => {
            cv.rect(5, 2, 6, 3, hex(0xC79352));
            cv.rect(4, 5, 8, 9, hex(0x8E3CC9));
            cv.pset(6, 7, hex(0xD49EFF));
        }
        ITEM_SOUP => {
            cv.rect(2, 7, 12, 6, hex(0x5B6E75));
            cv.rect(3, 5, 10, 5, hex(0xD9B267));
            cv.rect(5, 6, 3, 2, hex(0x83A55B));
            cv.rect(10, 7, 2, 2, hex(0xE6864B));
        }
        ITEM_MINER_STEW => {
            cv.rect(2, 7, 12, 6, hex(0x4A555B));
            cv.rect(3, 5, 10, 5, hex(0x915A3C));
            cv.rect(5, 6, 3, 2, hex(0xE0C68A));
            cv.rect(10, 6, 2, 2, hex(0xA6CB75));
        }
        ITEM_BOUQUET => {
            cv.rect(6, 9, 4, 5, hex(0xE8D4AE));
            cv.rect(3, 3, 10, 6, hex(0x45A842));
            cv.rect(4, 2, 3, 3, hex(0xFF4769));
            cv.rect(9, 2, 3, 3, hex(0xFFD23F));
            cv.rect(6, 4, 4, 3, hex(0xFF85B3));
        }
        ITEM_BLUE_FEATHER => {
            for i in 0..10 {
                cv.rect(3 + i, 12 - i, 3, 3, hex(0x33A8FF));
                cv.pset(4 + i, 11 - i, hex(0xB8F0FF));
            }
        }
        ITEM_SCARECROW => {
            cv.rect(7, 4, 2, 11, wood);
            cv.rect(2, 6, 12, 2, wood);
            cv.rect(5, 5, 6, 8, hex(0x6386A4));
            cv.rect(5, 2, 6, 4, hex(0xE9C879));
            cv.rect(3, 3, 10, 2, hex(0xAA753F));
            cv.pset(6, 5, hex(0x35251B));
        }
        ITEM_SPRINKLER | ITEM_SPRINKLER_PLUS => {
            let metal = if item == ITEM_SPRINKLER_PLUS { hex(0xD0B15D) } else { hex(0x9AAEB8) };
            cv.rect(6, 7, 4, 7, hex(0x45556B));
            cv.rect(3, 5, 10, 3, metal);
            cv.rect(7, 2, 2, 3, hex(0x65C5E8));
            cv.pset(2, 4, hex(0x9AE7FF));
            cv.pset(13, 4, hex(0x9AE7FF));
        }
        ITEM_STONE_PATH => {
            cv.rect(2, 4, 12, 10, hex(0x8C938E));
            cv.rect(3, 5, 5, 4, hex(0xC8C9BC));
            cv.rect(9, 5, 4, 4, hex(0xB3BBB5));
            cv.rect(3, 10, 4, 3, hex(0xB3BBB5));
            cv.rect(8, 10, 5, 3, hex(0xD2D0BF));
        }
        ITEM_GARDEN_FENCE => {
            cv.rect(2, 5, 12, 2, hex(0xBF8A53));
            cv.rect(2, 10, 12, 2, hex(0x86532F));
            for x in [3, 11] { cv.rect(x, 2, 3, 12, hex(0xD5A46A)); }
        }
        ITEM_RUG => {
            cv.rect(2, 3, 12, 10, hex(0x69445B));
            cv.rect(3, 4, 10, 8, hex(0xD17B88));
            cv.rect(7, 4, 2, 8, hex(0xF4D4A2));
            cv.rect(3, 7, 10, 2, hex(0xF4D4A2));
        }
        ITEM_TABLE => {
            cv.rect(3, 8, 2, 6, hex(0x704329));
            cv.rect(11, 8, 2, 6, hex(0x704329));
            cv.rect(2, 5, 12, 5, hex(0xBE8750));
            cv.rect(3, 5, 10, 1, hex(0xE0AA70));
        }
        ITEM_POTTED_FLOWER => {
            cv.rect(4, 9, 8, 5, hex(0xAE7048));
            cv.rect(7, 4, 2, 6, hex(0x4A9855));
            cv.rect(4, 4, 3, 3, hex(0xE884A3));
            cv.rect(9, 3, 3, 3, hex(0xF5D179));
        }
        ITEM_LAMP => {
            cv.rect(7, 6, 2, 8, hex(0x795237));
            cv.rect(4, 4, 8, 5, hex(0xD6A762));
            cv.rect(5, 5, 6, 3, hex(0xFFEAAC));
            cv.rect(5, 13, 6, 2, hex(0x604634));
        }
        _ => {}
    }
}

// Renders a 48x48 pixel-art character portrait in WASM!
pub fn render_portrait_buf(buf: &mut [u32; 48 * 48], npc_id: usize, mood: u8) {
    let def = &NPCS[npc_id.min(NPC_COUNT - 1)];
    let bg = if def.romanceable { hex(0x3A2D4D) } else { hex(0x2D3D4A) };
    buf.fill(bg);
    let mut cv = Canvas { buf, w: 48, h: 48 };

    // Soft background gradient & border
    cv.rect(2, 2, 44, 20, blend(bg, hex(0xFFFFFF), 28));
    cv.rect_outline(0, 0, 48, 48, hex(0xCFA063));
    cv.rect_outline(1, 1, 46, 46, hex(0x6E4726));

    let skin = hex(def.skin_color & 0xFFFFFF);
    let hair = hex(def.hair_color & 0xFFFFFF);
    let outfit = hex(def.outfit_color & 0xFFFFFF);
    let accent = hex(def.accent_color & 0xFFFFFF);

    // Shoulders & outfit
    cv.rect(10, 33, 28, 13, outfit);
    cv.rect(16, 34, 16, 12, accent);
    cv.rect(20, 29, 8, 6, skin); // Neck

    // Back hair for long-haired characters
    if matches!(npc_id, NPC_KAREN | NPC_POPURI | NPC_ANN | NPC_CLIFF) {
        cv.rect(11, 12, 26, 23, darken(hair, 80, 100));
    }

    // Face
    cv.rect(14, 12, 20, 19, skin);
    cv.rect(16, 10, 16, 21, skin);

    // Hair bangs & styles
    cv.rect(12, 7, 24, 8, hair);
    cv.rect(12, 12, 4, 12, hair);
    cv.rect(32, 12, 4, 12, hair);

    if npc_id == NPC_GRAY {
        // Gray's iconic blue/red cap!
        cv.rect(11, 6, 26, 7, hex(0x3D5278));
        cv.rect(10, 12, 28, 3, hex(0xCC3E3E));
    } else if npc_id == NPC_ANN {
        // High ponytail
        cv.rect(33, 6, 7, 12, hair);
    }

    // Eyes
    let eye = hex(0x262335);
    cv.rect(18, 19, 3, 4, eye);
    cv.rect(27, 19, 3, 4, eye);
    cv.pset(18, 19, hex(0xFFFFFF));
    cv.pset(27, 19, hex(0xFFFFFF));

    // Rosy cheeks + expression
    if mood >= 1 || def.romanceable {
        cv.rect(15, 24, 4, 2, rgba(255, 115, 145, 150));
        cv.rect(29, 24, 4, 2, rgba(255, 115, 145, 150));
    }

    // Smile
    cv.rect(22, 26, 4, 1, hex(0xB85C5C));
    if mood >= 1 {
        cv.pset(21, 25, hex(0xB85C5C));
        cv.pset(26, 25, hex(0xB85C5C));
    }

    if mood >= 2 {
        draw_mini_heart(&mut cv, 37, 6, hex(0xFF4769));
    }
}
