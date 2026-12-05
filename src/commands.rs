//! Player commands shared by every frontend (2D WASM host and the HD-2D Bevy app).
//!
//! These used to live inside the `extern "C"` exports in `lib.rs`, which only worked on the
//! global WASM `Game`. Keeping them as `Game` methods lets each frontend drive its own instance
//! with identical rules; the exports are now thin wrappers.

use crate::npcs::{NPCS, NPC_COUNT};
use crate::types::*;
use crate::world::*;

pub const COW_NAMES: [&str; 6] = ["Mimosa", "Malhada", "Estrela", "Bela", "Amora", "Caramelo"];
pub const CHICKEN_NAMES: [&str; 6] = ["Cocó", "Pintadinha", "Pipoca", "Mel", "Canjica", "Nina"];
pub const SHEEP_NAMES: [&str; 6] = ["Nuvem", "Algodão", "Floco", "Pérola", "Lua", "Baunilha"];

/// Maximum number of animals the pasture, barn and coop can hold together.
pub const ANIMAL_CAPACITY: usize = 14;

pub fn item_buy_price(item: u16) -> u32 {
    if item >= ITEM_SEED_BASE && item < ITEM_SEED_BASE + CROP_COUNT as u16 {
        return CROPS[(item - ITEM_SEED_BASE) as usize].seed_price;
    }
    match item {
        ITEM_FODDER => 20,
        ITEM_MILKER => 250,
        ITEM_SHEARS => 250,
        ITEM_FISHING_ROD => 250,
        ITEM_ORE => 110,
        ITEM_BREAD => 65,
        ITEM_OMELET => 120,
        ITEM_CAKE => 210,
        ITEM_JUICE => 130,
        ITEM_BOUQUET => 350,
        ITEM_BLUE_FEATHER => 1000,
        _ => 0,
    }
}

pub fn tool_upgrade_cost(next_tier: u8) -> (u32, u16, &'static str) {
    match next_tier {
        2 => (300, 2, "Cobre (Área 1x3)"),
        3 => (650, 4, "Prata (Área 3x2)"),
        4 => (1200, 6, "Ouro (Área 3x3)"),
        5 => (2200, 8, "Mithril (Mestre 3x3)"),
        _ => (0, 0, "Máximo"),
    }
}

/// Animal names follow the same rotation used when buying and when loading a save.
pub fn animal_name(kind: AnimalKind, index_of_kind: usize) -> &'static str {
    match kind {
        AnimalKind::Cow => COW_NAMES[index_of_kind % COW_NAMES.len()],
        AnimalKind::Chicken => CHICKEN_NAMES[index_of_kind % CHICKEN_NAMES.len()],
        AnimalKind::Sheep => SHEEP_NAMES[index_of_kind % SHEEP_NAMES.len()],
    }
}

impl Game {
    /// True while a simulation-owned modal (shop, dialogue, kitchen or morning summary) is open.
    /// The clock is frozen and world actions must be ignored while this holds.
    pub fn modal_open(&self) -> bool {
        self.active_shop != 0
            || self.active_dialogue_npc >= 0
            || self.kitchen_open
            || !self.morning_summary.is_empty()
    }

    /// Closes every simulation-owned modal and cancels an ongoing fishing attempt.
    pub fn close_modals(&mut self) {
        self.active_shop = 0;
        self.kitchen_open = false;
        self.active_dialogue_npc = -1;
        self.morning_summary.clear();
        if self.fishing.mode != FishingMode::Idle {
            self.fishing.mode = FishingMode::Idle;
        }
    }

    /// `E` / right button: dismisses the top-most modal, otherwise interacts with the world.
    pub fn press_interact(&mut self) {
        if !self.morning_summary.is_empty() {
            self.morning_summary.clear();
            return;
        }
        if self.active_dialogue_npc >= 0 {
            self.active_dialogue_npc = -1;
            return;
        }
        if self.active_shop != 0 {
            self.active_shop = 0;
            return;
        }
        if self.kitchen_open {
            self.kitchen_open = false;
            return;
        }
        self.interact();
    }

    /// `Space`: uses the selected item on the tile in front of the player.
    pub fn press_action(&mut self) {
        if self.modal_open() {
            return;
        }
        let (ftx, fty) = self.front_tile();
        self.use_active_item(ftx, fty);
    }

    /// Mouse click on the world at simulation pixel coordinates `(wx, wy)`.
    ///
    /// Characters and animals under the cursor take priority; otherwise the left button uses
    /// the held item on the clicked tile and the right button interacts.
    pub fn click_world(&mut self, wx: f32, wy: f32, right_click: bool) {
        if self.modal_open() {
            return;
        }
        let tx = (wx.floor() as i32) >> 4;
        let ty = (wy.floor() as i32) >> 4;

        for i in 0..NPC_COUNT {
            if self.npcs[i].map == self.map {
                let dx_click = (self.npcs[i].x - wx).abs();
                let dy_click = ((self.npcs[i].y - 6.0) - wy).abs();
                let dist_player = ((self.npcs[i].x - self.px).powi(2) + (self.npcs[i].y - self.py).powi(2)).sqrt();
                if dx_click <= 14.0 && dy_click <= 18.0 && dist_player <= 48.0 {
                    let held = self.inv[self.selected_slot].item;
                    if NPCS[i].vendor_kind > 0 {
                        self.active_shop = NPCS[i].vendor_kind;
                        self.push_sfx(SFX_DOOR);
                    } else if !right_click && held != ITEM_NONE && !item_is_tool(held) {
                        self.gift_to_npc(i, self.selected_slot);
                    } else {
                        self.talk_to_npc(i);
                    }
                    return;
                }
            }
        }

        for i in 0..self.animals.len() {
            if self.animals[i].map == self.map {
                let ax = self.animals[i].x + 8.0;
                let ay = self.animals[i].y + 8.0;
                let dist_click = ((ax - wx).powi(2) + (ay - wy).powi(2)).sqrt();
                let dist_player = ((ax - self.px).powi(2) + (ay - self.py).powi(2)).sqrt();
                if dist_click <= 14.0 && dist_player <= 44.0 {
                    let held = self.inv[self.selected_slot].item;
                    if !right_click && (held == ITEM_MILKER || held == ITEM_SHEARS || held == ITEM_FODDER) {
                        // Care tools act on the animal that was clicked or tapped — not on
                        // whichever one happens to stand nearest the player.
                        if dist_player <= 26.0 && self.care_for_animal(i) {
                            return;
                        }
                        self.use_active_item(tx, ty);
                    } else {
                        self.interact();
                    }
                    return;
                }
            }
        }

        if right_click {
            self.interact();
        } else {
            self.use_active_item(tx, ty);
        }
    }

    pub fn select_slot(&mut self, slot: usize) {
        if slot < INV_SIZE {
            self.selected_slot = slot;
        }
    }

    pub fn swap_slots(&mut self, a: usize, b: usize) {
        if a < INV_SIZE && b < INV_SIZE && a != b {
            self.inv.swap(a, b);
        }
    }

    pub fn shop_buy_item(&mut self, item: u16, qty: u16) {
        let qty = qty.max(1);
        let unit = item_buy_price(item);
        let total = unit * (qty as u32);
        if unit == 0 {
            return;
        }
        if self.gold < total {
            self.show_toast("Ouro insuficiente! Venda colheitas, ovos, leite ou lã!");
            self.push_sfx(SFX_ERROR);
            return;
        }
        if item_is_tool(item) && self.inv.iter().any(|s| s.item == item) {
            self.show_toast("Você já possui esta ferramenta na mochila!");
            self.push_sfx(SFX_ERROR);
            return;
        }
        if self.add_item(item, qty) {
            self.gold -= total;
            self.push_sfx(SFX_COIN);
            self.show_toast(&format!("Comprou {}x {} (-{}g)!", qty, item_name(item), total));
        } else {
            self.show_toast("Mochila cheia!");
            self.push_sfx(SFX_ERROR);
        }
    }

    pub fn shop_sell_slot(&mut self, slot: usize, sell_all: bool) {
        if slot >= INV_SIZE {
            return;
        }
        let item = self.inv[slot].item;
        let count = self.inv[slot].count;
        let unit = item_sell_price(item, self.season);
        if item == ITEM_NONE || item_is_tool(item) || unit == 0 || count == 0 {
            self.show_toast("Este item não pode ser vendido.");
            self.push_sfx(SFX_ERROR);
            return;
        }
        let qty = if sell_all { count } else { 1 };
        let earned = unit * (qty as u32);
        let iname = item_name(item);
        self.consume_slot(slot, qty);
        self.gold += earned;
        self.total_earned += earned;
        self.push_sfx(SFX_COIN);
        self.show_toast(&format!("Vendeu {}x {} por +{}g!", qty, iname, earned));
    }

    /// `kind_id`: 0 = galinha, 1 = vaca, anything else = ovelha (legacy export contract).
    pub fn shop_buy_animal(&mut self, kind_id: u32) -> bool {
        if self.animals.len() >= ANIMAL_CAPACITY {
            self.show_toast("O pasto já atingiu a capacidade máxima de 14 animais!");
            self.push_sfx(SFX_ERROR);
            return false;
        }
        let kind = match kind_id {
            0 => AnimalKind::Chicken,
            1 => AnimalKind::Cow,
            _ => AnimalKind::Sheep,
        };
        let price = kind.buy_price();
        if self.gold < price {
            self.show_toast("Ouro insuficiente para comprar este animal!");
            self.push_sfx(SFX_ERROR);
            return false;
        }
        let idx_same = self.animals.iter().filter(|a| a.kind == kind).count();
        let name = animal_name(kind, idx_same);
        self.gold -= price;
        let rx = 29.0 + ((self.rand_u32() % 80) as f32) * 0.1;
        let ry = 8.0 + ((self.rand_u32() % 35) as f32) * 0.1;
        self.animals.push(Animal {
            kind,
            name,
            map: MapId::Farm,
            x: rx * 16.0,
            y: ry * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 0,
            move_timer: 1.0,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: kind != AnimalKind::Chicken,
            wool_days: 0,
            affection: 100,
            emote_timer: 2.0,
            emote_kind: 1,
        });
        self.sync_animal_locations();
        self.trough_feed += 2;
        self.push_sfx(match kind {
            AnimalKind::Cow => SFX_COW,
            AnimalKind::Chicken => SFX_CHICKEN,
            AnimalKind::Sheep => SFX_SHEEP,
        });
        self.show_toast(&format!(
            "Nova {} ({}) enviada para o pasto da sua fazenda! ❤️",
            kind.name(),
            name
        ));
        true
    }

    /// Upgrades tool `idx` (0 = enxada .. 4 = foice) at the blacksmith.
    pub fn shop_upgrade_tool(&mut self, idx: usize) -> bool {
        if idx >= 5 {
            return false;
        }
        let cur = self.tool_levels[idx];
        if cur >= 5 {
            self.show_toast("Esta ferramenta já está no nível máximo (Mithril)!");
            return false;
        }
        let (gold_cost, ore_cost, tier_label) = tool_upgrade_cost(cur + 1);
        let total_ore: u16 = self.inv.iter().filter(|s| s.item == ITEM_ORE).map(|s| s.count).sum();
        if self.gold < gold_cost || total_ore < ore_cost {
            self.show_toast(&format!("Precisa de {}g e {}x Minério Brilhante!", gold_cost, ore_cost));
            self.push_sfx(SFX_ERROR);
            return false;
        }
        self.gold -= gold_cost;
        let mut rem_ore = ore_cost;
        for sl in 0..INV_SIZE {
            if self.inv[sl].item == ITEM_ORE && rem_ore > 0 {
                let take = self.inv[sl].count.min(rem_ore);
                self.consume_slot(sl, take);
                rem_ore -= take;
            }
        }
        self.tool_levels[idx] = cur + 1;
        if idx == 1 {
            self.max_water += 30;
            self.water_charges = self.max_water;
        }
        self.push_sfx(SFX_UPGRADE);
        let tname = item_name((idx + 1) as u16);
        self.show_toast(&format!("✨ {} aprimorada para {}!", tname, tier_label));
        true
    }

    /// Gives the item in `slot` to the villager whose dialogue is open.
    pub fn gift_dialogue_npc(&mut self, slot: usize) {
        if self.active_dialogue_npc >= 0 {
            let nid = self.active_dialogue_npc as usize;
            self.gift_to_npc(nid, slot);
        }
    }

    /// Sleeps right away, as the 2D atlas shortcut does. Frontends must only call this from an
    /// explicit player action (bed or the atlas sleep button).
    pub fn sleep_now(&mut self) {
        self.advance_day(false);
    }

    /// The tile a left click on `(tx, ty)` would act on, mirroring `use_active_item`.
    ///
    /// Returns `None` when the click is out of reach: frontends should then ignore the click
    /// instead of silently acting on the tile in front of the player.
    pub fn click_target(&self, tx: i32, ty: i32) -> Option<(i32, i32)> {
        if tx < 0 || ty < 0 {
            return None;
        }
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        let held = self.inv[self.selected_slot].item;
        let reach = if held == ITEM_FISHING_ROD { 4 } else { 2 };
        if (tx - ptx).abs() <= reach && (ty - pty).abs() <= reach {
            Some((tx, ty))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modal_state_blocks_world_actions_and_closes_in_order() {
        let mut g = Game::new();
        g.morning_summary.push_str("Bom dia");
        g.active_shop = 1;
        assert!(g.modal_open());
        let gold = g.gold;
        g.click_world(g.px, g.py + 16.0, false);
        assert_eq!(g.gold, gold);
        g.press_interact();
        assert!(g.morning_summary.is_empty());
        assert_eq!(g.active_shop, 1, "the shop stays open until dismissed separately");
        g.press_interact();
        assert!(!g.modal_open());
    }

    #[test]
    fn a_crop_planted_by_clicks_grows_when_watered_and_is_harvested_by_a_click() {
        let mut g = Game::new();
        g.map = MapId::Farm;
        g.px = 12.5 * 16.0;
        g.py = 12.5 * 16.0;
        let free = |g: &Game, x: i32, y: i32| g.get_tile(MapId::Farm, x, y) == 0 && {
            let p = g.farm_plots[y as usize * FARM_W + x as usize];
            p.obstacle == 0 && !p.tilled && !p.has_crop
        };
        let (x, y) = [(13, 12), (12, 13), (13, 13), (11, 12), (12, 11)].into_iter().find(|&(x, y)| free(&g, x, y)).expect("a free grass tile next to the player");
        let plot = |g: &Game| g.farm_plots[y as usize * FARM_W + x as usize];
        let click = |g: &mut Game| g.click_world(x as f32 * 16.0 + 8.0, y as f32 * 16.0 + 8.0, false);
        let slot_of = |g: &Game, item: u16| g.inv.iter().position(|s| s.item == item).unwrap();

        g.select_slot(slot_of(&g, ITEM_HOE));
        click(&mut g);
        assert!(plot(&g).tilled, "hoe click tills");
        g.select_slot(slot_of(&g, ITEM_SEED_BASE + CropKind::Turnip as u16));
        click(&mut g);
        assert!(plot(&g).has_crop, "seed click plants");
        let days = CropKind::Turnip.def().days_to_grow as u32;
        for _ in 0..days + 2 {
            if plot(&g).harvest_ready {
                break;
            }
            g.select_slot(slot_of(&g, ITEM_WATERING_CAN));
            g.water_charges = g.max_water;
            click(&mut g);
            assert!(plot(&g).watered, "watering can click waters on day {}", g.day);
            g.advance_day(false);
            // Dismiss the morning summary (a modal blocks world clicks, as in the game).
            g.close_modals();
            g.map = MapId::Farm;
            g.px = 12.5 * 16.0;
            g.py = 12.5 * 16.0;
        }
        assert!(plot(&g).harvest_ready, "a watered turnip is ripe after {days} days");
        let before = g.item_count(ITEM_CROP_BASE + CropKind::Turnip as u16);
        let xp = g.skill_xp[0];
        click(&mut g);
        assert!(g.item_count(ITEM_CROP_BASE + CropKind::Turnip as u16) > before, "click harvests the turnip");
        assert!(g.skill_xp[0] > xp, "harvest gives farming XP");
        assert!(!plot(&g).has_crop, "turnips do not regrow");
    }

    #[test]
    fn care_tools_act_on_the_clicked_animal_not_the_nearest_one() {
        let mut g = Game::new();
        let sheep = g.animals.iter().position(|a| a.kind == AnimalKind::Sheep).unwrap();
        let cow = g.animals.iter().position(|a| a.kind == AnimalKind::Cow).unwrap();
        g.map = MapId::Farm;
        for a in g.animals.iter_mut() {
            a.map = MapId::Barn;
        }
        g.px = 30.0 * 16.0;
        g.py = 12.0 * 16.0;
        // The cow stands right next to the player; the sheep a little further, still in reach.
        g.animals[cow].map = MapId::Farm;
        g.animals[cow].x = g.px - 8.0 + 10.0;
        g.animals[cow].y = g.py - 8.0;
        g.animals[sheep].map = MapId::Farm;
        g.animals[sheep].x = g.px - 8.0 - 22.0;
        g.animals[sheep].y = g.py - 8.0;
        g.inv[9] = InvSlot { item: ITEM_FODDER, count: 3 };
        g.select_slot(9);
        let (cow_love, sheep_love) = (g.animals[cow].affection, g.animals[sheep].affection);
        let (sx, sy) = (g.animals[sheep].x + 8.0, g.animals[sheep].y + 8.0);
        g.click_world(sx, sy, false);
        assert_eq!(g.animals[sheep].affection, sheep_love + 25, "the clicked sheep is fed");
        assert_eq!(g.animals[cow].affection, cow_love, "the nearer cow is left alone");
        assert_eq!(g.inv[9].count, 2, "one fodder from the held stack");
    }

    #[test]
    fn buying_an_animal_spawns_it_on_the_farm_with_rotating_names() {
        let mut g = Game::new();
        g.gold = 10_000;
        let before = g.animals.len();
        assert!(g.shop_buy_animal(1));
        assert_eq!(g.animals.len(), before + 1);
        let cow = g.animals.last().unwrap();
        assert_eq!(cow.kind, AnimalKind::Cow);
        assert_eq!(cow.name, COW_NAMES[1]);
    }

    #[test]
    fn upgrading_a_tool_spends_gold_and_ore() {
        let mut g = Game::new();
        g.gold = 1000;
        g.add_item(ITEM_ORE, 3);
        assert!(g.shop_upgrade_tool(0));
        assert_eq!(g.tool_levels[0], 2);
        assert_eq!(g.gold, 700);
        assert_eq!(g.item_count(ITEM_ORE), 1);
        assert!(!g.shop_upgrade_tool(0), "silver needs 4 ore");
    }

    #[test]
    fn out_of_reach_clicks_have_no_target() {
        let mut g = Game::new();
        let ptx = (g.px as i32) >> 4;
        let pty = (g.py as i32) >> 4;
        g.selected_slot = 0;
        assert_eq!(g.click_target(ptx + 2, pty), Some((ptx + 2, pty)));
        assert_eq!(g.click_target(ptx + 3, pty), None);
        g.selected_slot = 7; // fishing rod reaches farther
        assert_eq!(g.inv[7].item, ITEM_FISHING_ROD);
        assert_eq!(g.click_target(ptx + 4, pty), Some((ptx + 4, pty)));
    }
}
