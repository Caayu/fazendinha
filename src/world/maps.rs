//! Autoria dos mapas e do estado inicial de um jogo novo: o traçado de tiles da Fazenda, da
//! Vila, da Montanha e dos sete interiores, os obstáculos espalhados no campo, as ferramentas e os
//! animais iniciais e as borboletas/pardais do cenário.

use super::*;
use crate::tiles::{self, obstacle};

impl Game {
    pub(super) fn build_maps(&mut self) {
        // 1. Build Farm (44 x 32)
        self.farm_tiles.fill(tiles::GRASS);
        for x in 0..FARM_W {
            self.farm_tiles[x] = tiles::TREE; // Top border trees
            self.farm_tiles[(FARM_H - 1) * FARM_W + x] = tiles::TREE; // Bottom border trees
        }
        for y in 0..FARM_H {
            self.farm_tiles[y * FARM_W] = tiles::TREE; // Left border trees
            if !(14..=17).contains(&y) {
                self.farm_tiles[y * FARM_W + (FARM_W - 1)] = tiles::TREE; // Right border trees except road
            }
        }

        // Main dirt roads on Farm
        for x in 8..FARM_W {
            self.farm_tiles[15 * FARM_W + x] = tiles::DIRT_PATH;
            self.farm_tiles[16 * FARM_W + x] = tiles::DIRT_PATH;
        }
        for y in 7..=16 {
            self.farm_tiles[y * FARM_W + 8] = tiles::DIRT_PATH;
            self.farm_tiles[y * FARM_W + 9] = tiles::DIRT_PATH;
        }
        for y in 13..=15 {
            self.farm_tiles[y * FARM_W + 27] = tiles::DIRT_PATH;
            self.farm_tiles[y * FARM_W + 28] = tiles::DIRT_PATH;
        }

        // Farmhouse footprint at bx=5, by=3, w=6, h=4 (door at x=8, y=6)
        for y in 3..7 {
            for x in 5..11 {
                self.farm_tiles[y * FARM_W + x] = tiles::WALL;
            }
        }
        self.farm_tiles[6 * FARM_W + 8] = tiles::DOOR_MAT; // Farmhouse Door!

        // Shipping Bin & Water Well & Streetlamp
        self.farm_tiles[6 * FARM_W + 12] = tiles::SHIPPING_BIN;
        self.farm_tiles[6 * FARM_W + 13] = tiles::SHIPPING_BIN;
        self.farm_tiles[6 * FARM_W + 15] = tiles::WELL; // Well
        self.farm_tiles[14 * FARM_W + 10] = tiles::STREETLAMP; // Lantern by porch
        self.farm_tiles[14 * FARM_W + 41] = tiles::STREETLAMP; // Lantern by East exit

        // Scenic Pond in SW
        for y in 23..=27 {
            for x in 4..=9 {
                self.farm_tiles[y * FARM_W + x] = tiles::WATER;
            }
        }

        // Fenced Animal Pasture in NE: x in 26..=40, y in 3..=13
        for x in 26..=40 {
            self.farm_tiles[3 * FARM_W + x] = tiles::FENCE;
            if !(27..=29).contains(&x) {
                self.farm_tiles[13 * FARM_W + x] = tiles::FENCE;
            } else {
                self.farm_tiles[13 * FARM_W + x] = tiles::DIRT_PATH; // Open pasture walkway
            }
        }
        for y in 3..=13 {
            self.farm_tiles[y * FARM_W + 26] = tiles::FENCE;
            self.farm_tiles[y * FARM_W + 40] = tiles::FENCE;
        }
        // Barn (bx=27, by=2, w=6, h=4, door at 30,5) & Coop (bx=34, by=2, w=5, h=4, door at 36,5)
        for y in 2..6 {
            for x in 27..33 {
                self.farm_tiles[y * FARM_W + x] = tiles::WALL;
            }
            for x in 34..39 {
                self.farm_tiles[y * FARM_W + x] = tiles::WALL;
            }
        }
        self.farm_tiles[5 * FARM_W + 30] = tiles::DOOR_MAT; // Celeiro Door!
        self.farm_tiles[5 * FARM_W + 36] = tiles::DOOR_MAT; // Galinheiro Door!
        // Feed Troughs inside pasture (keeping door approaches 30,6 & 36,6 clear!)
        for tx in [28, 32, 38] {
            self.farm_tiles[6 * FARM_W + tx] = tiles::TROUGH;
        }

        // Small landmarks break up the open field without closing the main paths.
        for (x, y, tile) in [
            (18, 5, tiles::TREE), (22, 7, tiles::TREE), (4, 19, tiles::TREE), (16, 25, tiles::TREE),
            (20, 5, tiles::BERRY_BUSH), (23, 9, tiles::BERRY_BUSH), (18, 11, tiles::BERRY_BUSH), (21, 21, tiles::BERRY_BUSH),
            (35, 18, tiles::BERRY_BUSH), (38, 20, tiles::BERRY_BUSH), (17, 8, tiles::LOG_PILE), (20, 12, tiles::LOG_PILE),
            (27, 7, tiles::HAY_BALE), (37, 8, tiles::HAY_BALE), (13, 7, tiles::BENCH),
        ] {
            let idx = y * FARM_W + x;
            if self.farm_tiles[idx] == tiles::GRASS { self.farm_tiles[idx] = tile; }
        }

        // Scatter natural farm obstacles (weeds, stones, branches, ore rocks, tall grass, flowers)
        for y in 8..29 {
            for x in 3..39 {
                let idx = y * FARM_W + x;
                if self.farm_tiles[idx] != tiles::GRASS {
                    continue;
                }
                // Keep immediate porch & pasture interior clean
                if (6..=15).contains(&x) && (7..=11).contains(&y) {
                    continue;
                }
                if (26..=40).contains(&x) && (3..=13).contains(&y) {
                    if (self.rand_u32() % 9) == 0 && y >= 8 {
                        self.farm_plots[idx].obstacle = obstacle::TALL_GRASS; // Tall fodder grass in pasture!
                    }
                    continue;
                }
                let r = self.rand_u32() % 100;
                if r < 7 {
                    self.farm_plots[idx].obstacle = obstacle::WEED; // Weed
                } else if r < 12 {
                    self.farm_plots[idx].obstacle = obstacle::STONE; // Stone
                } else if r < 16 {
                    self.farm_plots[idx].obstacle = obstacle::BRANCH; // Wood branch
                } else if r < 19 {
                    self.farm_plots[idx].obstacle = obstacle::ORE_ROCK; // Ore rock!
                } else if r < 22 {
                    self.farm_plots[idx].obstacle = obstacle::WILDFLOWER; // Wildflower!
                } else if r < 29 {
                    self.farm_plots[idx].obstacle = obstacle::TALL_GRASS; // Tall grass (Scythe -> Fodder!)
                }
            }
        }

        // Starter demo patch right near Farmhouse & Well!
        for x in 11..=14 {
            let idx = 9 * FARM_W + x;
            self.farm_plots[idx].obstacle = obstacle::NONE;
            self.farm_plots[idx].tilled = true;
            if x <= 12 {
                self.farm_plots[idx].has_crop = true;
                self.farm_plots[idx].crop = CropKind::Turnip as u8;
                self.farm_plots[idx].days_grown = 2;
                self.farm_plots[idx].watered = true;
            }
        }

        // 2. Build Vila Mineral (Town: 48 x 34)
        self.town_tiles.fill(tiles::GRASS);
        for x in 0..TOWN_W {
            self.town_tiles[x] = tiles::TREE;
            self.town_tiles[(TOWN_H - 1) * TOWN_W + x] = tiles::TREE;
        }
        for y in 0..TOWN_H {
            if !(14..=17).contains(&y) {
                self.town_tiles[y * TOWN_W] = tiles::TREE;
            }
            if !(14..=17).contains(&y) {
                self.town_tiles[y * TOWN_W + (TOWN_W - 1)] = tiles::TREE;
            }
        }

        // West Road from Farm -> Rose Square -> East Bridge -> Scenic Garden
        for x in 0..45 {
            for y in 14..=17 {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
        }
        // Rose Square Cobblestone Plaza (center)
        for y in 11..=21 {
            for x in 16..=32 {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
        }
        // Flowerbeds framing Rose Square
        for x in [17, 18, 29, 30] {
            self.town_tiles[11 * TOWN_W + x] = tiles::FLOWERBED;
            self.town_tiles[21 * TOWN_W + x] = tiles::FLOWERBED;
        }
        // Fountain in Rose Square center (2x2 footprint at 24..=25, 16..=17)
        self.town_tiles[16 * TOWN_W + 24] = tiles::FOUNTAIN;
        self.town_tiles[16 * TOWN_W + 25] = tiles::FOUNTAIN;
        self.town_tiles[17 * TOWN_W + 24] = tiles::FOUNTAIN;
        self.town_tiles[17 * TOWN_W + 25] = tiles::FOUNTAIN;

        // North & South Shop Avenues
        for y in 9..=26 {
            for x in 9..=11 {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
            for x in 29..=31 {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
        }

        // Crystal River + Wooden Bridge
        for y in 1..(TOWN_H - 1) {
            for x in 39..=41 {
                self.town_tiles[y * TOWN_W + x] = if (14..=17).contains(&y) { tiles::WOOD_FLOOR } else { tiles::WATER };
            }
        }
        // Scenic East Garden Flowers & Trees
        for y in [11, 20] {
            for x in 43..=45 {
                self.town_tiles[y * TOWN_W + x] = tiles::FLOWERBED;
            }
        }

        // 4 Town Shop Buildings:
        // (1) Armazém Geral do Jeff: bx=7, by=4, w=7, h=5, door at (10, 8)
        self.place_town_building(7, 4, 7, 5, 10, 8);
        // (2) Rancho Yodel do Barley: bx=7, by=22, w=7, h=5, door at (10, 26) -> wait: if door is at bottom, approach from top or bottom?
        // Let's put South buildings at by=24, h=5 with door at (10, 28) AND avenue going down to y=30 so player walks easily around front door!
        for y in 26..=30 {
            for x in 8..=33 {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
        }
        self.place_town_building(7, 21, 7, 5, 10, 25);
        // (3) Ferraria do Saibara: bx=28, by=4, w=7, h=5, door at (31, 8)
        self.place_town_building(28, 4, 7, 5, 31, 8);
        // (4) Pousada & Taverna do Doug: bx=27, by=21, w=8, h=5, door at (30, 25)
        self.place_town_building(27, 21, 8, 5, 30, 25);

        // Town Streetlamps
        for (lx, ly) in [(15, 13), (15, 19), (33, 13), (33, 19), (12, 9), (33, 9), (12, 26), (33, 26), (43, 15)] {
            self.town_tiles[ly * TOWN_W + lx] = tiles::STREETLAMP;
        }

        // Decorative trees in Town corners
        for (tx, ty) in [(4, 5), (4, 10), (19, 5), (24, 5), (4, 24), (19, 24), (44, 8), (44, 23)] {
            self.town_tiles[ty * TOWN_W + tx] = tiles::TREE;
        }

        // Shaded seating and little planted corners around the plaza and river.
        for (x, y, tile) in [
            (5, 12, tiles::TREE), (6, 20, tiles::TREE), (14, 11, tiles::TREE), (14, 22, tiles::TREE),
            (35, 11, tiles::TREE), (36, 21, tiles::TREE), (43, 19, tiles::TREE), (45, 27, tiles::TREE),
            (13, 18, tiles::BENCH), (35, 19, tiles::BENCH), (36, 25, tiles::BENCH),
            (13, 13, tiles::BERRY_BUSH), (34, 12, tiles::BERRY_BUSH), (35, 23, tiles::BERRY_BUSH), (42, 12, tiles::BERRY_BUSH),
            (5, 18, tiles::BERRY_BUSH), (15, 28, tiles::BERRY_BUSH),
        ] {
            let idx = y * TOWN_W + x;
            if self.town_tiles[idx] == tiles::GRASS { self.town_tiles[idx] = tile; }
        }
        for (x, y) in [(21, 14), (28, 14), (21, 19), (28, 19)] {
            self.town_tiles[y * TOWN_W + x] = tiles::ROSE_INLAY; // Rose Square stone inlays
        }
        for (x, y) in [(19, 13), (30, 13), (19, 20), (30, 20)] {
            self.town_tiles[y * TOWN_W + x] = tiles::RAISED_PLANTER; // Raised plaza planters
        }
        // Cobblestones continue past the bridge to the mountain trail.
        for y in 14..=17 {
            for x in 43..TOWN_W {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
        }
        self.town_tiles[13 * TOWN_W + 44] = tiles::SIGN; // Trail sign

        // 3. Mountain trail: a separate outdoor map ending in a rocky cave.
        self.mountain_tiles.fill(tiles::GRASS);
        for x in 0..MOUNTAIN_W {
            self.mountain_tiles[x] = tiles::TREE;
            self.mountain_tiles[(MOUNTAIN_H - 1) * MOUNTAIN_W + x] = tiles::TREE;
        }
        for y in 0..MOUNTAIN_H {
            if !(14..=17).contains(&y) { self.mountain_tiles[y * MOUNTAIN_W] = tiles::TREE; }
            self.mountain_tiles[y * MOUNTAIN_W + MOUNTAIN_W - 1] = tiles::CLIFF;
        }
        for x in 0..=11 {
            for y in 14..=16 { self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::DIRT_PATH; }
        }
        for x in 10..=21 {
            for y in 12..=15 { self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::DIRT_PATH; }
        }
        for x in 20..=27 {
            for y in 11..=13 { self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::DIRT_PATH; }
        }
        for y in 6..=20 {
            for x in 27..MOUNTAIN_W { self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::CLIFF; }
        }
        for y in 8..=14 {
            for x in 25..=26 {
                if self.mountain_tiles[y * MOUNTAIN_W + x] == tiles::GRASS {
                    self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::CLIFF;
                }
            }
        }
        for y in 11..=13 { self.mountain_tiles[y * MOUNTAIN_W + 27] = tiles::DIRT_PATH; }
        for y in 12..=13 {
            for x in 28..=29 { self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::CAVE_ENTRANCE; }
        }
        self.mountain_tiles[13 * MOUNTAIN_W + 22] = tiles::SIGN;
        // Mountain pines, flower patches, boulders and a spring frame the path.
        for (x, y) in [(3, 5), (6, 7), (9, 5), (14, 6), (18, 8), (22, 5),
            (4, 19), (8, 21), (13, 20), (18, 22), (22, 18), (24, 21)] {
            self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::TREE;
        }
        for y in 18..=21 {
            for x in 2..=5 { self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::WATER; }
        }
        for (x, y, tile) in [(5, 12, tiles::FLOWERBED), (7, 11, tiles::FLOWERBED), (15, 17, tiles::FLOWERBED), (20, 17, tiles::FLOWERBED),
            (11, 8, tiles::BERRY_BUSH), (17, 19, tiles::BERRY_BUSH), (23, 9, tiles::BERRY_BUSH), (12, 18, tiles::LOG_PILE), (21, 8, tiles::LOG_PILE)] {
            self.mountain_tiles[y * MOUNTAIN_W + x] = tile;
        }

        // 3. Build all 7 Interiors (16 x 12)
        for m in 0..7 {
            let tiles = &mut self.indoor_tiles[m];
            tiles.fill(if m >= 5 { tiles::STRAW_FLOOR } else { tiles::WOOD_FLOOR }); // Straw floor for Barn & Coop, wood planks for houses/shops
            for x in 0..INDOOR_W {
                tiles[x] = tiles::WALL;
                tiles[INDOOR_W + x] = tiles::WALL;
                tiles[(INDOOR_H - 1) * INDOOR_W + x] = tiles::WALL;
            }
            for y in 0..INDOOR_H {
                tiles[y * INDOOR_W] = tiles::WALL;
                tiles[y * INDOOR_W + (INDOOR_W - 1)] = tiles::WALL;
            }
            // Exit door mats at (7, 10) and (8, 10) & open threshold at row 11
            tiles[10 * INDOOR_W + 7] = tiles::DOOR_MAT;
            tiles[10 * INDOOR_W + 8] = tiles::DOOR_MAT;
            tiles[11 * INDOOR_W + 7] = tiles::DOOR_MAT;
            tiles[11 * INDOOR_W + 8] = tiles::DOOR_MAT;

            if m == 0 {
                // Farmhouse: Bed at (2, 3) & (2, 4)
                tiles[3 * INDOOR_W + 2] = tiles::BED;
                tiles[4 * INDOOR_W + 2] = tiles::BED;
                tiles[4 * INDOOR_W + 12] = tiles::STOVE; // Fogão da cozinha
                tiles[4 * INDOOR_W + 13] = tiles::STOVE;
                tiles[2 * INDOOR_W + 13] = tiles::FLOWERBED; // Potted plant
            } else if m <= 4 {
                // Shop Counter across x in 4..=11, y = 4
                for x in 4..=11 {
                    tiles[4 * INDOOR_W + x] = tiles::COUNTER;
                }
                tiles[2 * INDOOR_W + 2] = tiles::FLOWERBED;
                tiles[2 * INDOOR_W + 13] = tiles::FLOWERBED;
            } else if m == 5 {
                // Celeiro (Barn): Long feed troughs along north wall!
                for x in 3..=12 {
                    tiles[2 * INDOOR_W + x] = tiles::TROUGH;
                }
            } else {
                // Galinheiro (Coop): Nesting boxes on left + feed troughs on right!
                for x in 3..=7 {
                    tiles[2 * INDOOR_W + x] = tiles::NESTING_BOX;
                }
                for x in 9..=12 {
                    tiles[2 * INDOOR_W + x] = tiles::TROUGH;
                }
            }

            let furnishings: &[(usize, usize, u8)] = match m {
                0 => &[(10, 4, tiles::TABLE), (12, 2, tiles::BOOKSHELF), (13, 7, tiles::POTTED_PLANT), (4, 7, tiles::CRATE)],
                1 => &[(2, 5, tiles::BOOKSHELF), (13, 5, tiles::BOOKSHELF), (3, 8, tiles::CRATE), (12, 8, tiles::BARREL)],
                2 => &[(2, 5, tiles::HAY_BALE), (13, 5, tiles::BARREL), (3, 8, tiles::CRATE), (12, 8, tiles::HAY_BALE)],
                3 => &[(2, 5, tiles::BARREL), (13, 5, tiles::CRATE), (3, 8, tiles::CRATE), (12, 8, tiles::BARREL)],
                4 => &[(3, 6, tiles::TABLE), (12, 6, tiles::TABLE), (3, 8, tiles::BARREL), (12, 8, tiles::BARREL)],
                5 => &[(2, 5, tiles::HAY_BALE), (13, 5, tiles::HAY_BALE), (3, 8, tiles::HAY_BALE), (12, 8, tiles::BARREL)],
                _ => &[(2, 5, tiles::HAY_BALE), (13, 5, tiles::HAY_BALE), (3, 8, tiles::BARREL), (12, 8, tiles::CRATE)],
            };
            for &(x, y, tile) in furnishings {
                tiles[y * INDOOR_W + x] = tile;
            }
            // Woven rugs leave the central route from the door walkable.
            if m <= 4 {
                for y in 6..=7 {
                    for x in 6..=9 {
                        tiles[y * INDOOR_W + x] = tiles::RUG;
                    }
                }
            }
        }
    }

    fn place_town_building(&mut self, bx: usize, by: usize, bw: usize, bh: usize, dx: usize, dy: usize) {
        for y in by..(by + bh) {
            for x in bx..(bx + bw) {
                self.town_tiles[y * TOWN_W + x] = tiles::WALL;
            }
        }
        self.town_tiles[dy * TOWN_W + dx] = tiles::DOOR_MAT;
    }

    pub(super) fn setup_starter_state(&mut self) {
        // Starter 5 Core Tools + 2 Animal Tools + Fishing Rod in Hotbar!
        self.inv[0] = InvSlot { item: ITEM_HOE, count: 1 };
        self.inv[1] = InvSlot { item: ITEM_WATERING_CAN, count: 1 };
        self.inv[2] = InvSlot { item: ITEM_AXE, count: 1 };
        self.inv[3] = InvSlot { item: ITEM_PICKAXE, count: 1 };
        self.inv[4] = InvSlot { item: ITEM_SCYTHE, count: 1 };
        self.inv[5] = InvSlot { item: ITEM_MILKER, count: 1 };
        self.inv[6] = InvSlot { item: ITEM_SHEARS, count: 1 };
        self.inv[7] = InvSlot { item: ITEM_FISHING_ROD, count: 1 };
        // Starter Seeds so the player can plant immediately!
        self.inv[8] = InvSlot { item: ITEM_SEED_BASE + CropKind::Turnip as u16, count: 8 };
        self.inv[9] = InvSlot { item: ITEM_SEED_BASE + CropKind::Strawberry as u16, count: 4 };
        self.inv[10] = InvSlot { item: ITEM_SEED_BASE + CropKind::Potato as u16, count: 4 };
        self.inv[11] = InvSlot { item: ITEM_FODDER, count: 10 };

        // Starter Cow, Chicken, and Sheep in the Pasture!
        self.animals.push(Animal {
            kind: AnimalKind::Cow,
            name: "Mimosa",
            map: MapId::Farm,
            x: 30.5 * 16.0,
            y: 9.0 * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 0,
            move_timer: 2.0,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: true,
            wool_days: 0,
            affection: 140,
            emote_timer: 0.0,
            emote_kind: 0,
        });
        self.animals.push(Animal {
            kind: AnimalKind::Chicken,
            name: "Cocó",
            map: MapId::Farm,
            x: 34.5 * 16.0,
            y: 10.0 * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 3,
            move_timer: 1.4,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: false,
            wool_days: 0,
            affection: 140,
            emote_timer: 0.0,
            emote_kind: 0,
        });
        // Put a fresh Egg in the pasture next to Cocó AND one inside the Galinheiro nest!
        self.farm_plots[10 * FARM_W + 35].obstacle = obstacle::EGG;
        self.coop_eggs[3 * INDOOR_W + 4] = 1;

        self.animals.push(Animal {
            kind: AnimalKind::Sheep,
            name: "Nuvem",
            map: MapId::Farm,
            x: 37.0 * 16.0,
            y: 9.5 * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 2,
            move_timer: 2.5,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: true,
            wool_days: 0,
            affection: 140,
            emote_timer: 0.0,
            emote_kind: 0,
        });
    }

    pub(super) fn init_critters(&mut self) {
        let colors = [0xFFFF75A0, 0xFFFFD447, 0xFF70C8FF, 0xFFC58CFF];
        for i in 0..self.critters.len() {
            let on_town = i >= 7;
            let kind = if i % 3 == 2 { 1 } else { 0 }; // 0=butterfly, 1=sparrow
            let rx = if on_town {
                (14 + (i * 5) % 24) as f32 * 16.0
            } else {
                (6 + (i * 5) % 30) as f32 * 16.0
            };
            let ry = if on_town {
                (11 + (i * 3) % 14) as f32 * 16.0
            } else {
                (8 + (i * 4) % 18) as f32 * 16.0
            };
            self.critters[i] = Critter {
                kind,
                map: if on_town { MapId::Town } else { MapId::Farm },
                x: rx,
                y: ry,
                z: if kind == 0 { 6.0 } else { 0.0 },
                vx: 8.0,
                vy: 0.0,
                phase: (i as f32) * 1.7,
                color: colors[i % colors.len()],
                scared: false,
            };
        }
    }
}
