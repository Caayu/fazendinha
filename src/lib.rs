pub mod npcs;
pub mod cooking;
pub mod hd2d_sprites;
pub mod mine;
pub mod progression;
pub mod render;
pub mod types;
pub mod world;

use npcs::*;
use cooking::*;
use mine::*;
use progression::*;
use render::*;
use std::cell::UnsafeCell;
use std::fmt::Write;
use types::*;
use world::*;

struct WasmCell<T>(UnsafeCell<T>);
unsafe impl<T> Sync for WasmCell<T> {}

static GAME: WasmCell<Option<Game>> = WasmCell(UnsafeCell::new(None));
static IMPORT_BUF: WasmCell<Vec<u8>> = WasmCell(UnsafeCell::new(Vec::new()));

#[inline]
fn game() -> &'static mut Game {
    unsafe {
        let slot = &mut *GAME.0.get();
        if slot.is_none() {
            *slot = Some(Game::new());
        }
        slot.as_mut().unwrap()
    }
}

const COW_NAMES: [&str; 6] = ["Mimosa", "Malhada", "Estrela", "Bela", "Amora", "Caramelo"];
const CHICKEN_NAMES: [&str; 6] = ["Cocó", "Pintadinha", "Pipoca", "Mel", "Canjica", "Nina"];
const SHEEP_NAMES: [&str; 6] = ["Nuvem", "Algodão", "Floco", "Pérola", "Lua", "Baunilha"];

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

fn json_escape(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
}

#[no_mangle]
pub extern "C" fn init_game() {
    unsafe {
        *GAME.0.get() = Some(Game::new());
    }
}

#[no_mangle]
pub extern "C" fn unlock_skill(node: u32) -> u8 {
    game().unlock_node(node as usize) as u8
}

#[no_mangle]
pub extern "C" fn craft_item(recipe: u32) -> u8 {
    game().craft_recipe(recipe as usize) as u8
}

#[no_mangle]
pub extern "C" fn cook_recipe(recipe: u32) -> u8 {
    game().cook_recipe(recipe as usize) as u8
}

#[no_mangle]
pub extern "C" fn buy_decoration(item: u32) -> u8 {
    game().buy_decoration(item as u16) as u8
}

#[no_mangle]
pub extern "C" fn upgrade_house() -> u8 {
    game().upgrade_house() as u8
}

#[no_mangle]
pub extern "C" fn set_house_style(style: u32) -> u8 {
    game().set_house_style(style as u8) as u8
}

#[no_mangle]
pub extern "C" fn mine_travel(floor: u32) -> u8 {
    game().travel_mine(floor as u16) as u8
}

#[no_mangle]
pub extern "C" fn screen_w() -> u32 {
    SCREEN_W as u32
}

#[no_mangle]
pub extern "C" fn screen_h() -> u32 {
    SCREEN_H as u32
}

#[no_mangle]
pub extern "C" fn tick_game(dt: f32) {
    game().tick(dt);
}

#[no_mangle]
pub extern "C" fn render_frame() -> *const u32 {
    let g = game();
    g.render();
    g.fb.as_ptr()
}

#[no_mangle]
pub extern "C" fn pop_sfx() -> u8 {
    game().pop_sfx()
}

#[no_mangle]
pub extern "C" fn set_input(mask: u8) {
    game().input_mask = mask;
}

#[no_mangle]
pub extern "C" fn set_hover_pixel(sx: i32, sy: i32) {
    let g = game();
    if sx < 0 || sy < 0 || sx >= SCREEN_W as i32 || sy >= SCREEN_H as i32 {
        g.hover_tx = -1;
        g.hover_ty = -1;
        return;
    }
    let (cx, cy) = g.camera_pos();
    g.hover_tx = (sx + cx) >> 4;
    g.hover_ty = (sy + cy) >> 4;
}

#[no_mangle]
pub extern "C" fn click_canvas(sx: i32, sy: i32, right_click: u8) {
    let g = game();
    if g.active_shop != 0 || g.active_dialogue_npc >= 0 || g.kitchen_open || !g.morning_summary.is_empty() {
        return;
    }
    let (cx, cy) = g.camera_pos();
    let wx = (sx + cx) as f32;
    let wy = (sy + cy) as f32;
    let tx = (sx + cx) >> 4;
    let ty = (sy + cy) >> 4;

    // Check if player clicked directly on a nearby NPC!
    for i in 0..NPC_COUNT {
        if g.npcs[i].map == g.map {
            let dx_click = (g.npcs[i].x - wx).abs();
            let dy_click = ((g.npcs[i].y - 6.0) - wy).abs();
            let dist_player = ((g.npcs[i].x - g.px).powi(2) + (g.npcs[i].y - g.py).powi(2)).sqrt();
            if dx_click <= 14.0 && dy_click <= 18.0 && dist_player <= 48.0 {
                let held = g.inv[g.selected_slot].item;
                if NPCS[i].vendor_kind > 0 {
                    g.active_shop = NPCS[i].vendor_kind;
                    g.push_sfx(SFX_DOOR);
                } else if right_click == 0 && held != ITEM_NONE && !item_is_tool(held) {
                    g.gift_to_npc(i, g.selected_slot);
                } else {
                    g.talk_to_npc(i);
                }
                return;
            }
        }
    }

    // Check if player clicked directly on a nearby Animal (in Pasture, Barn, or Coop)!
    for i in 0..g.animals.len() {
        if g.animals[i].map == g.map {
            let ax = g.animals[i].x + 8.0;
            let ay = g.animals[i].y + 8.0;
            let dist_click = ((ax - wx).powi(2) + (ay - wy).powi(2)).sqrt();
            let dist_player = ((ax - g.px).powi(2) + (ay - g.py).powi(2)).sqrt();
            if dist_click <= 14.0 && dist_player <= 44.0 {
                let held = g.inv[g.selected_slot].item;
                if right_click == 0 && (held == ITEM_MILKER || held == ITEM_SHEARS || held == ITEM_FODDER) {
                    g.use_active_item(tx, ty);
                } else {
                    g.interact();
                }
                return;
            }
        }
    }

    if right_click != 0 {
        g.interact();
    } else {
        g.use_active_item(tx, ty);
    }
}

#[no_mangle]
pub extern "C" fn press_interact() {
    let g = game();
    if !g.morning_summary.is_empty() {
        g.morning_summary.clear();
        return;
    }
    if g.active_dialogue_npc >= 0 {
        g.active_dialogue_npc = -1;
        return;
    }
    if g.active_shop != 0 {
        g.active_shop = 0;
        return;
    }
    if g.kitchen_open {
        g.kitchen_open = false;
        return;
    }
    g.interact();
}

#[no_mangle]
pub extern "C" fn press_action() {
    let g = game();
    if g.active_shop != 0 || g.active_dialogue_npc >= 0 || g.kitchen_open || !g.morning_summary.is_empty() {
        return;
    }
    let (ftx, fty) = g.front_tile();
    g.use_active_item(ftx, fty);
}

#[no_mangle]
pub extern "C" fn set_reel_hold(hold: u8) {
    game().fishing.reel_hold = hold != 0;
}

#[no_mangle]
pub extern "C" fn fishing_mode() -> u8 {
    game().fishing.mode
}

#[no_mangle]
pub extern "C" fn fishing_fish_item() -> u32 {
    let g = game();
    (ITEM_FISH_BASE + g.fishing.fish_idx as u16) as u32
}

#[no_mangle]
pub extern "C" fn fishing_bar_pos() -> f32 {
    game().fishing.bar_pos
}

#[no_mangle]
pub extern "C" fn fishing_bar_size() -> f32 {
    game().fishing.bar_size
}

#[no_mangle]
pub extern "C" fn fishing_fish_pos() -> f32 {
    game().fishing.fish_pos
}

#[no_mangle]
pub extern "C" fn fishing_progress() -> f32 {
    game().fishing.progress
}

#[no_mangle]
pub extern "C" fn fishing_treasure_state() -> f32 {
    let f = &game().fishing;
    if !f.has_treasure {
        -1.0
    } else if f.treasure_claimed {
        2.0
    } else {
        f.treasure_pos
    }
}

#[no_mangle]
pub extern "C" fn close_modals() {
    let g = game();
    g.active_shop = 0;
    g.kitchen_open = false;
    g.active_dialogue_npc = -1;
    g.morning_summary.clear();
    if g.fishing.mode > 0 {
        g.fishing.mode = 0;
    }
}

#[no_mangle]
pub extern "C" fn sleep_now() {
    let g = game();
    g.advance_day(false);
}

#[no_mangle]
pub extern "C" fn select_slot(slot: u32) {
    let g = game();
    if (slot as usize) < INV_SIZE {
        g.selected_slot = slot as usize;
    }
}

#[no_mangle]
pub extern "C" fn swap_slots(a: u32, b: u32) {
    let g = game();
    let (a, b) = (a as usize, b as usize);
    if a < INV_SIZE && b < INV_SIZE && a != b {
        g.inv.swap(a, b);
    }
}

#[no_mangle]
pub extern "C" fn shop_buy_item(item_id: u32, qty: u32) {
    let g = game();
    let item = item_id as u16;
    let qty = qty.max(1) as u16;
    let unit = item_buy_price(item);
    let total = unit * (qty as u32);
    if unit == 0 {
        return;
    }
    if g.gold < total {
        g.show_toast("Ouro insuficiente! Venda colheitas, ovos, leite ou lã!");
        g.push_sfx(SFX_ERROR);
        return;
    }
    // Prevent duplicate tool purchase
    if item_is_tool(item) && g.inv.iter().any(|s| s.item == item) {
        g.show_toast("Você já possui esta ferramenta na mochila!");
        g.push_sfx(SFX_ERROR);
        return;
    }
    if g.add_item(item, qty) {
        g.gold -= total;
        g.push_sfx(SFX_COIN);
        g.show_toast(&format!("Comprou {}x {} (-{}g)!", qty, item_name(item), total));
    } else {
        g.show_toast("Mochila cheia!");
        g.push_sfx(SFX_ERROR);
    }
}

#[no_mangle]
pub extern "C" fn shop_sell_slot(slot: u32, sell_all: u8) {
    let g = game();
    let sl = slot as usize;
    if sl >= INV_SIZE {
        return;
    }
    let item = g.inv[sl].item;
    let count = g.inv[sl].count;
    let unit = item_sell_price(item, g.season);
    if item == ITEM_NONE || item_is_tool(item) || unit == 0 || count == 0 {
        g.show_toast("Este item não pode ser vendido.");
        g.push_sfx(SFX_ERROR);
        return;
    }
    let qty = if sell_all != 0 { count } else { 1 };
    let earned = unit * (qty as u32);
    let iname = item_name(item);
    g.consume_slot(sl, qty);
    g.gold += earned;
    g.total_earned += earned;
    g.push_sfx(SFX_COIN);
    g.show_toast(&format!("Vendeu {}x {} por +{}g!", qty, iname, earned));
}

#[no_mangle]
pub extern "C" fn shop_buy_animal(kind_id: u32) {
    let g = game();
    if g.animals.len() >= 14 {
        g.show_toast("O pasto já atingiu a capacidade máxima de 14 animais!");
        g.push_sfx(SFX_ERROR);
        return;
    }
    let kind = match kind_id {
        0 => AnimalKind::Chicken,
        1 => AnimalKind::Cow,
        _ => AnimalKind::Sheep,
    };
    let price = kind.buy_price();
    if g.gold < price {
        g.show_toast("Ouro insuficiente para comprar este animal!");
        g.push_sfx(SFX_ERROR);
        return;
    }
    let idx_same = g.animals.iter().filter(|a| a.kind == kind).count();
    let name = match kind {
        AnimalKind::Cow => COW_NAMES[idx_same % COW_NAMES.len()],
        AnimalKind::Chicken => CHICKEN_NAMES[idx_same % CHICKEN_NAMES.len()],
        AnimalKind::Sheep => SHEEP_NAMES[idx_same % SHEEP_NAMES.len()],
    };
    g.gold -= price;
    let rx = 29.0 + ((g.rand_u32() % 80) as f32) * 0.1;
    let ry = 8.0 + ((g.rand_u32() % 35) as f32) * 0.1;
    g.animals.push(Animal {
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
    g.sync_animal_locations();
    g.trough_feed += 2;
    g.push_sfx(match kind {
        AnimalKind::Cow => SFX_COW,
        AnimalKind::Chicken => SFX_CHICKEN,
        AnimalKind::Sheep => SFX_SHEEP,
    });
    g.show_toast(&format!(
        "Nova {} ({}) enviada para o pasto da sua fazenda! ❤️",
        kind.name(),
        name
    ));
}

#[no_mangle]
pub extern "C" fn shop_upgrade_tool(tool_idx: u32) {
    let g = game();
    let idx = tool_idx as usize;
    if idx >= 5 {
        return;
    }
    let cur = g.tool_levels[idx];
    if cur >= 5 {
        g.show_toast("Esta ferramenta já está no nível máximo (Mithril)!");
        return;
    }
    let (gold_cost, ore_cost, tier_label) = tool_upgrade_cost(cur + 1);
    let total_ore: u16 = g.inv.iter().filter(|s| s.item == ITEM_ORE).map(|s| s.count).sum();
    if g.gold < gold_cost || total_ore < ore_cost {
        g.show_toast(&format!(
            "Precisa de {}g e {}x Minério Brilhante!",
            gold_cost, ore_cost
        ));
        g.push_sfx(SFX_ERROR);
        return;
    }
    g.gold -= gold_cost;
    let mut rem_ore = ore_cost;
    for sl in 0..INV_SIZE {
        if g.inv[sl].item == ITEM_ORE && rem_ore > 0 {
            let take = g.inv[sl].count.min(rem_ore);
            g.consume_slot(sl, take);
            rem_ore -= take;
        }
    }
    g.tool_levels[idx] = cur + 1;
    if idx == 1 {
        // Watering can capacity upgrade!
        g.max_water += 30;
        g.water_charges = g.max_water;
    }
    g.push_sfx(SFX_UPGRADE);
    let tname = item_name((idx + 1) as u16);
    g.show_toast(&format!("✨ {} aprimorada para {}!", tname, tier_label));
}

#[no_mangle]
pub extern "C" fn gift_dialogue_npc(slot: u32) {
    let g = game();
    if g.active_dialogue_npc >= 0 {
        let nid = g.active_dialogue_npc as usize;
        g.gift_to_npc(nid, slot as usize);
    }
}

#[no_mangle]
pub extern "C" fn render_item_icon(item_id: u32) -> *const u32 {
    let g = game();
    let item = item_id as u16;
    let tier = if (1..=5).contains(&item) {
        g.tool_levels[(item - 1) as usize]
    } else {
        1
    };
    render_item_icon_buf(&mut g.icon_buf, item, tier);
    g.icon_buf.as_ptr()
}

#[no_mangle]
pub extern "C" fn render_portrait(npc_id: u32, mood: u32) -> *const u32 {
    let g = game();
    render_portrait_buf(&mut g.portrait_buf, npc_id as usize, mood as u8);
    g.portrait_buf.as_ptr()
}

#[no_mangle]
pub extern "C" fn build_ui_json() -> *const u8 {
    let g = game();
    let mut s = String::with_capacity(8192);

    let total_m = g.minutes as u32;
    let disp_h = (total_m / 60) % 24;
    let disp_m = (total_m % 60 / 10) * 10;

    let _ = write!(
        s,
        "{{\"day\":{},\"season\":\"{}\",\"seasonIdx\":{},\"year\":{},\"weather\":\"{}\",\"weatherIdx\":{},\"hour\":{},\"min\":{},\"map\":\"{}\",\"mapIdx\":{},\"px\":{},\"py\":{},\"houseLevel\":{},\"houseStyle\":{},\"gold\":{},\"pendingGold\":{},\"energy\":{},\"maxEnergy\":{},\"water\":{},\"maxWater\":{},\"selected\":{},\"trough\":{},\"activeShop\":{},\"dialogueNpc\":{},",
        g.day,
        g.season.name(),
        g.season as u8,
        g.year,
        g.weather.name(),
        g.weather as u8,
        disp_h,
        disp_m,
        g.map.name(),
        g.map as u8,
        g.px as i32,
        g.py as i32,
        g.house_level,
        g.house_style,
        g.gold,
        g.pending_shipping_gold,
        g.energy,
        g.max_energy,
        g.water_charges,
        g.max_water,
        g.selected_slot,
        g.trough_feed,
        g.active_shop,
        g.active_dialogue_npc
    );

    s.push_str("\"dialogueText\":\"");
    json_escape(&mut s, &g.dialogue_text);
    s.push_str("\",\"dialogueSub\":\"");
    json_escape(&mut s, &g.dialogue_sub);
    s.push_str("\",\"toast\":\"");
    if g.toast_timer > 0.0 {
        json_escape(&mut s, &g.toast_text);
    }
    s.push_str("\",\"morning\":\"");
    json_escape(&mut s, &g.morning_summary);
    s.push_str("\",\"hint\":\"");
    json_escape(&mut s, &g.context_hint);
    s.push_str("\",");

    // Tool levels & Fish caught counts
    let _ = write!(
        s,
        "\"toolLevels\":[{},{},{},{},{}],\"fishCaught\":[{},{},{},{},{},{},{},{}],",
        g.tool_levels[0],
        g.tool_levels[1],
        g.tool_levels[2],
        g.tool_levels[3],
        g.tool_levels[4],
        g.fish_caught[0],
        g.fish_caught[1],
        g.fish_caught[2],
        g.fish_caught[3],
        g.fish_caught[4],
        g.fish_caught[5],
        g.fish_caught[6],
        g.fish_caught[7]
    );

    let _ = write!(s, "\"skillPoints\":{},\"skills\":[", g.skill_points);
    for i in 0..SKILL_COUNT {
        if i > 0 { s.push(','); }
        let level = g.skill_level(i);
        let next = if level < 10 { xp_for_level(level + 1) } else { xp_for_level(10) };
        let _ = write!(s, "{{\"name\":\"{}\",\"level\":{},\"xp\":{},\"nextXp\":{}}}",
            SKILL_NAMES[i], level, g.skill_xp[i], next);
    }
    s.push_str("],\"skillNodes\":[");
    for (i, node) in NODES.iter().enumerate() {
        if i > 0 { s.push(','); }
        let _ = write!(s, "{{\"id\":{},\"skill\":{},\"level\":{},\"prerequisite\":{},\"unlocked\":{},\"name\":\"",
            i, node.skill, node.level, node.prerequisite.map(|n| n as i32).unwrap_or(-1), g.has_node(i));
        json_escape(&mut s, node.name);
        s.push_str("\",\"description\":\"");
        json_escape(&mut s, node.description);
        s.push_str("\"}");
    }
    s.push_str("],\"recipes\":[");
    for (i, recipe) in RECIPES.iter().enumerate() {
        if i > 0 { s.push(','); }
        let _ = write!(s, "{{\"id\":{},\"item\":{},\"node\":{},\"name\":\"{}\",\"costs\":[", i, recipe.item, recipe.node, recipe.name);
        let mut first = true;
        for &(item, qty) in &recipe.costs {
            if item == 0 { continue; }
            if !first { s.push(','); }
            first = false;
            let _ = write!(s, "{{\"item\":{},\"name\":\"{}\",\"qty\":{},\"have\":{}}}", item, item_name(item), qty, g.item_count(item));
        }
        s.push_str("]}");
    }
    s.push_str("],");

    let _ = write!(s, "\"kitchenOpen\":{},\"recipeUnlocks\":{},\"buffKind\":{},\"buffMinutes\":{},\"cookingRecipes\":[",
        g.kitchen_open, g.recipe_unlocks, g.buff_kind, g.buff_minutes.ceil() as u32);
    for (i, recipe) in COOKING_RECIPES.iter().enumerate() {
        if i > 0 { s.push(','); }
        let _ = write!(s, "{{\"id\":{},\"item\":{},\"name\":\"{}\",\"teacher\":\"{}\",\"hearts\":{},\"learned\":{},\"energy\":{},\"buff\":{},\"minutes\":{},\"note\":\"{}\",\"ingredients\":[",
            i, recipe.item, item_name(recipe.item), NPCS[recipe.teacher].name, recipe.hearts,
            g.recipe_unlocks & (1 << i) != 0, item_edible_energy(recipe.item), recipe.buff, recipe.minutes, recipe.note);
        let mut first = true;
        for &(item, qty) in &recipe.ingredients {
            if item == 0 { continue; }
            if !first { s.push(','); }
            first = false;
            let _ = write!(s, "{{\"item\":{},\"name\":\"{}\",\"qty\":{},\"have\":{}}}",
                item, item_name(item), qty, g.item_count(item));
        }
        s.push_str("]}");
    }
    s.push_str("],");

    let _ = write!(s, "\"mineFloor\":{},\"mineDeepest\":{},\"mineBroken\":{},\"mineNeeded\":{},\"mineBiome\":\"{}\",",
        g.mine_floor, g.mine_deepest, g.mine_broken, g.mine_stairs_needed(), mine_biome(g.mine_floor));

    // Inventory slots
    s.push_str("\"inv\":[");
    for i in 0..INV_SIZE {
        if i > 0 {
            s.push(',');
        }
        let it = g.inv[i].item;
        let cnt = g.inv[i].count;
        let sell = item_sell_price(it, g.season);
        let _ = write!(s, "{{\"id\":{},\"count\":{},\"sell\":{},\"name\":\"", it, cnt, sell);
        json_escape(&mut s, item_name(it));
        s.push_str("\",\"desc\":\"");
        json_escape(&mut s, item_desc(it));
        s.push_str("\"}");
    }
    s.push_str("],");

    // Animals summary
    s.push_str("\"animals\":[");
    for (i, a) in g.animals.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"kind\":\"{}\",\"name\":\"{}\",\"hearts\":{},\"fed\":{},\"ready\":{},\"location\":\"{}\"}}",
            a.kind.name(),
            a.name,
            a.affection / 100,
            a.fed_today,
            a.product_ready,
            a.map.name()
        );
    }
    s.push_str("],");

    // NPCs & Romance summary
    s.push_str("\"npcs\":[");
    for i in 0..NPC_COUNT {
        if i > 0 {
            s.push(',');
        }
        let n = &g.npcs[i];
        let def = &NPCS[i];
        let hearts = n.points / 100;
        let st = match n.status {
            RelationStatus::Single => "Solteiro(a)",
            RelationStatus::Dating => "Namorando 💕",
            RelationStatus::Married => "Casado(a) 💍",
        };
        let _ = write!(
            s,
            "{{\"id\":{},\"name\":\"{}\",\"role\":\"{}\",\"romance\":{},\"hearts\":{},\"pts\":{},\"heartColor\":\"{}\",\"status\":\"{}\",\"location\":\"{}\",\"loves\":\"{}\",\"bio\":\"",
            i,
            def.name,
            def.role,
            def.romanceable,
            hearts,
            n.points,
            heart_color_name(hearts),
            st,
            n.map.name(),
            def.loves_hint
        );
        json_escape(&mut s, def.bio);
        s.push_str("\"}");
    }
    s.push_str("]}");

    g.ui_json = s;
    g.ui_json.as_ptr()
}

#[no_mangle]
pub extern "C" fn ui_json_len() -> usize {
    game().ui_json.len()
}

// Compact line-based Save / Load serialization for browser localStorage!
#[no_mangle]
pub extern "C" fn export_save() -> *const u8 {
    let g = game();
    let mut out = String::with_capacity(16384);
    let married = g.married_to.map(|v| v as i32).unwrap_or(-1);
    let _ = writeln!(
        out,
        "FAZ1|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        g.day,
        g.season as u8,
        g.year,
        g.weather as u8,
        g.minutes as u32,
        g.gold,
        g.pending_shipping_gold,
        g.energy,
        g.water_charges,
        g.max_water,
        g.trough_feed,
        married,
        g.map as u8,
        (g.px as i32) * 10000 + (g.py as i32)
    );
    let _ = writeln!(
        out,
        "TOOLS|{}|{}|{}|{}|{}",
        g.tool_levels[0], g.tool_levels[1], g.tool_levels[2], g.tool_levels[3], g.tool_levels[4]
    );
    out.push_str("FISH");
    for c in g.fish_caught.iter() {
        let _ = write!(out, "|{}", c);
    }
    out.push('\n');
    out.push_str("INV");
    for s in g.inv.iter() {
        let _ = write!(out, "|{},{}", s.item, s.count);
    }
    out.push('\n');

    out.push_str("NPCS");
    for n in g.npcs.iter() {
        let _ = write!(
            out,
            "|{},{},{},{},{}",
            n.points,
            n.status as u8,
            n.heart_events_seen,
            n.talked_today as u8,
            n.gifted_today as u8
        );
    }
    out.push('\n');

    out.push_str("ANIMALS");
    for a in g.animals.iter() {
        let _ = write!(
            out,
            "|{},{},{},{},{}",
            a.kind as u8, a.affection, a.fed_today as u8, a.product_ready as u8, a.wool_days
        );
    }
    out.push('\n');

    out.push_str("PLOTS");
    for (idx, p) in g.farm_plots.iter().enumerate() {
        if p.tilled || p.has_crop || p.obstacle != 0 {
            let _ = write!(
                out,
                "|{}:{},{},{},{},{},{},{}",
                idx,
                p.tilled as u8,
                p.watered as u8,
                p.has_crop as u8,
                p.crop,
                p.days_grown,
                p.harvest_ready as u8,
                p.obstacle
            );
        }
    }
    out.push('\n');

    let _ = writeln!(out, "SKILLS|{}|{}|{}|{}|{}|{}", g.skill_xp[0], g.skill_xp[1], g.skill_xp[2], g.skill_points, g.skill_unlocks, g.skill_xp[3]);
    let _ = write!(out, "MINE|{}|{}|{}|{}|{}|", g.mine_floor, g.mine_deepest, g.mine_broken, g.mine_seed, g.mine_chests);
    for (&tile, &damage) in g.mine_tiles.iter().zip(g.mine_damage.iter()) {
        let _ = write!(out, "{:02X}{:X}", tile, damage.min(15));
    }
    out.push('\n');
    out.push_str("STRUCTS");
    for structure in &g.structures {
        let _ = write!(out, "|{},{},{}", structure.x, structure.y, structure.kind);
    }
    out.push('\n');
    let _ = writeln!(out, "HOUSE|{}|{}", g.house_level, g.house_style);
    let _ = writeln!(out, "COOK|{}|{}|{}", g.recipe_unlocks, g.buff_kind, g.buff_minutes.ceil() as u32);
    out.push_str("DECOR");
    for decor in &g.decorations {
        let _ = write!(out, "|{},{},{},{}", decor.map as u8, decor.x, decor.y, decor.kind);
    }
    out.push('\n');

    g.save_json = out;
    g.save_json.as_ptr()
}

#[no_mangle]
pub extern "C" fn export_save_len() -> usize {
    game().save_json.len()
}

#[no_mangle]
pub extern "C" fn alloc_import_buf(len: usize) -> *mut u8 {
    unsafe {
        let buf = &mut *IMPORT_BUF.0.get();
        buf.clear();
        buf.resize(len, 0);
        buf.as_mut_ptr()
    }
}

#[no_mangle]
pub extern "C" fn import_save_buf(len: usize) -> u8 {
    let data = unsafe {
        let buf = &*IMPORT_BUF.0.get();
        if len > buf.len() {
            return 0;
        }
        match core::str::from_utf8(&buf[..len]) {
            Ok(s) => s,
            Err(_) => return 0,
        }
    };
    let g = game();
    for structure in &g.structures {
        g.farm_tiles[structure.y as usize * FARM_W + structure.x as usize] = 0;
    }
    g.structures.clear();
    for decor in &g.decorations {
        if decor.map == MapId::Farm { g.farm_tiles[decor.y as usize * FARM_W + decor.x as usize] = 0; }
        else {
            g.indoor_tiles[0][decor.y as usize * INDOOR_W + decor.x as usize] =
                if decor.y == 4 && (decor.x == 12 || decor.x == 13) { 54 } else { 5 };
        }
    }
    g.decorations.clear();
    g.house_level = 0;
    g.house_style = 0;
    g.recipe_unlocks = 0;
    g.kitchen_open = false;
    g.buff_kind = BUFF_NONE;
    g.buff_minutes = 0.0;
    g.skill_xp = [0; SKILL_COUNT];
    g.skill_points = 0;
    g.skill_unlocks = 0;
    g.mine_floor = 1;
    g.mine_deepest = 1;
    g.mine_broken = 0;
    g.mine_seed = 0xA17E_2026;
    g.mine_chests = 0;
    g.generate_mine_floor();
    for line in data.lines() {
        let parts: Vec<&str> = line.split('|').collect();
        if parts.is_empty() {
            continue;
        }
        match parts[0] {
            "FAZ1" if parts.len() >= 15 => {
                g.day = parts[1].parse().unwrap_or(1);
                g.season = Season::from_u8(parts[2].parse().unwrap_or(0));
                g.year = parts[3].parse().unwrap_or(1);
                g.weather = Weather::from_u8(parts[4].parse().unwrap_or(0));
                g.minutes = parts[5].parse::<u32>().unwrap_or(360) as f32;
                g.gold = parts[6].parse().unwrap_or(650);
                g.pending_shipping_gold = parts[7].parse().unwrap_or(0);
                g.energy = parts[8].parse().unwrap_or(150);
                g.water_charges = parts[9].parse().unwrap_or(40);
                g.max_water = parts[10].parse().unwrap_or(40);
                g.trough_feed = parts[11].parse().unwrap_or(6);
                let m: i32 = parts[12].parse().unwrap_or(-1);
                g.married_to = if m >= 0 && (m as usize) < ROMANCE_COUNT {
                    Some(m as usize)
                } else {
                    None
                };
                g.map = MapId::from_u8(parts[13].parse().unwrap_or(0));
                let packed: i32 = parts[14].parse().unwrap_or(1360130);
                g.px = (packed / 10000) as f32;
                g.py = (packed % 10000) as f32;
            }
            "TOOLS" if parts.len() >= 6 => {
                for i in 0..5 {
                    g.tool_levels[i] = parts[i + 1].parse().unwrap_or(1);
                }
            }
            "SKILLS" if parts.len() >= 6 => {
                for i in 0..3 {
                    g.skill_xp[i] = parts[i + 1].parse::<u32>().unwrap_or(0).min(xp_for_level(10));
                }
                g.skill_xp[3] = parts.get(6).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0).min(xp_for_level(10));
                g.skill_points = parts[4].parse::<u16>().unwrap_or(0).min(36);
                g.skill_unlocks = parts[5].parse::<u16>().unwrap_or(0) & ((1 << NODES.len()) - 1);
            }
            "MINE" if parts.len() >= 7 => {
                g.mine_floor = parts[1].parse::<u16>().unwrap_or(1).clamp(1, MINE_FLOORS);
                g.mine_deepest = parts[2].parse::<u16>().unwrap_or(1).clamp(g.mine_floor, MINE_FLOORS);
                g.mine_broken = parts[3].parse::<u8>().unwrap_or(0);
                g.mine_seed = parts[4].parse().unwrap_or(0xA17E_2026);
                g.mine_chests = parts[5].parse::<u16>().unwrap_or(0) & 0x03ff;
                g.generate_mine_floor();
                let raw = parts[6].as_bytes();
                if raw.len() == MINE_W * MINE_H * 3 {
                    for idx in 0..g.mine_tiles.len() {
                        let chunk = &raw[idx * 3..idx * 3 + 3];
                        if let Ok(piece) = core::str::from_utf8(chunk) {
                            if let (Ok(tile), Ok(damage)) = (u8::from_str_radix(&piece[..2], 16), u8::from_str_radix(&piece[2..], 16)) {
                                if (41..=51).contains(&tile) && damage <= 3 {
                                    g.mine_tiles[idx] = tile;
                                    g.mine_damage[idx] = damage;
                                }
                            }
                        }
                    }
                }
            }
            "STRUCTS" => {
                g.structures.clear();
                for raw in parts.iter().skip(1).take(64) {
                    let vals: Vec<u8> = raw.split(',').filter_map(|v| v.parse().ok()).collect();
                    if vals.len() != 3 || vals[2] > 2 || vals[0] == 0 || vals[1] == 0
                        || vals[0] as usize >= FARM_W - 1 || vals[1] as usize >= FARM_H - 1 { continue; }
                    let idx = vals[1] as usize * FARM_W + vals[0] as usize;
                    let plot = g.farm_plots[idx];
                    if g.farm_tiles[idx] == 0 && !plot.tilled && !plot.has_crop && plot.obstacle == 0 {
                        g.farm_tiles[idx] = 31 + vals[2];
                        g.structures.push(PlacedStructure { x: vals[0], y: vals[1], kind: vals[2] });
                    }
                }
            }
            "HOUSE" if parts.len() >= 3 => {
                g.house_level = parts[1].parse::<u8>().unwrap_or(0).min(2);
                g.house_style = parts[2].parse::<u8>().unwrap_or(0).min(2);
            }
            "COOK" if parts.len() >= 4 => {
                g.recipe_unlocks = parts[1].parse::<u16>().unwrap_or(0) & ((1 << COOKING_RECIPES.len()) - 1);
                g.buff_kind = parts[2].parse::<u8>().unwrap_or(0).min(BUFF_MINING);
                g.buff_minutes = parts[3].parse::<u32>().unwrap_or(0).min(360) as f32;
                if g.buff_minutes == 0.0 { g.buff_kind = BUFF_NONE; }
            }
            "DECOR" => {
                for raw in parts.iter().skip(1).take(160) {
                    let vals: Vec<u8> = raw.split(',').filter_map(|v| v.parse().ok()).collect();
                    if vals.len() != 4 || vals[3] > 5 { continue; }
                    let (map, w, h, base) = match vals[0] {
                        0 if vals[3] <= 1 => (MapId::Farm, FARM_W, FARM_H, 0),
                        2 if vals[3] >= 2 => (MapId::Farmhouse, INDOOR_W, INDOOR_H, 5),
                        _ => continue,
                    };
                    let (mut x, mut y) = (vals[1] as usize, vals[2] as usize);
                    if x < 1 || y < 1 || x >= w - 1 || y >= h - 2 { continue; }
                    if map == MapId::Farmhouse && g.get_tile(map, x as i32, y as i32) != base {
                        if let Some((nx, ny)) = (3..=9).flat_map(|row| (3..=13).map(move |col| (col, row)))
                            .find(|&(col, row)| g.get_tile(map, col, row) == base) {
                            x = nx as usize;
                            y = ny as usize;
                        } else {
                            g.add_item(ITEM_STONE_PATH + vals[3] as u16, 1);
                            continue;
                        }
                    }
                    if g.get_tile(map, x as i32, y as i32) != base { continue; }
                    if map == MapId::Farm {
                        let plot = g.farm_plots[y * FARM_W + x];
                        if plot.tilled || plot.has_crop || plot.obstacle != 0 { continue; }
                        g.farm_tiles[y * FARM_W + x] = 34 + vals[3];
                    } else { g.indoor_tiles[0][y * INDOOR_W + x] = 34 + vals[3]; }
                    g.decorations.push(PlacedDecoration { map, x: x as u8, y: y as u8, kind: vals[3] });
                }
            }
            "FISH" => {
                for i in 0..FISH_COUNT.min(parts.len() - 1) {
                    g.fish_caught[i] = parts[i + 1].parse().unwrap_or(0);
                }
            }
            "INV" => {
                for i in 0..INV_SIZE.min(parts.len() - 1) {
                    let mut sp = parts[i + 1].split(',');
                    g.inv[i].item = sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    g.inv[i].count = sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                }
            }
            "NPCS" => {
                for i in 0..NPC_COUNT.min(parts.len() - 1) {
                    let mut sp = parts[i + 1].split(',');
                    g.npcs[i].points = sp.next().and_then(|v| v.parse().ok()).unwrap_or(50);
                    g.npcs[i].status = match sp.next().and_then(|v| v.parse::<u8>().ok()).unwrap_or(0) {
                        1 => RelationStatus::Dating,
                        2 => RelationStatus::Married,
                        _ => RelationStatus::Single,
                    };
                    g.npcs[i].heart_events_seen = sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    g.npcs[i].talked_today = sp.next().unwrap_or("0") == "1";
                    g.npcs[i].gifted_today = sp.next().unwrap_or("0") == "1";
                }
            }
            "ANIMALS" => {
                g.animals.clear();
                for (ai, raw) in parts.iter().skip(1).enumerate() {
                    let mut sp = raw.split(',');
                    let kind = match sp.next().and_then(|v| v.parse::<u8>().ok()).unwrap_or(0) {
                        0 => AnimalKind::Chicken,
                        1 => AnimalKind::Cow,
                        _ => AnimalKind::Sheep,
                    };
                    let aff: u16 = sp.next().and_then(|v| v.parse().ok()).unwrap_or(100);
                    let fed = sp.next().unwrap_or("1") == "1";
                    let rdy = sp.next().unwrap_or("1") == "1";
                    let wool: u8 = sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    let name = match kind {
                        AnimalKind::Cow => COW_NAMES[ai % COW_NAMES.len()],
                        AnimalKind::Chicken => CHICKEN_NAMES[ai % CHICKEN_NAMES.len()],
                        AnimalKind::Sheep => SHEEP_NAMES[ai % SHEEP_NAMES.len()],
                    };
                    g.animals.push(Animal {
                        kind,
                        name,
                        map: MapId::Farm,
                        x: (29.0 + ((ai * 2) % 9) as f32) * 16.0,
                        y: (8.5 + (ai % 4) as f32) * 16.0,
                        vx: 0.0,
                        vy: 0.0,
                        dir: 0,
                        move_timer: 1.0,
                        anim_phase: 0.0,
                        fed_today: fed,
                        petted_today: false,
                        product_ready: rdy,
                        wool_days: wool,
                        affection: aff,
                        emote_timer: 0.0,
                        emote_kind: 0,
                    });
                }
            }
            "PLOTS" => {
                g.farm_plots.fill(FarmPlot::default());
                for raw in parts.iter().skip(1) {
                    if let Some((idx_s, rest)) = raw.split_once(':') {
                        if let Ok(idx) = idx_s.parse::<usize>() {
                            if idx < g.farm_plots.len() {
                                let vals: Vec<u8> = rest.split(',').filter_map(|v| v.parse().ok()).collect();
                                if vals.len() >= 7 {
                                    g.farm_plots[idx] = FarmPlot {
                                        tilled: vals[0] != 0,
                                        watered: vals[1] != 0,
                                        has_crop: vals[2] != 0,
                                        crop: vals[3],
                                        days_grown: vals[4],
                                        harvest_ready: vals[5] != 0,
                                        obstacle: vals[6],
                                    };
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // Preserve crops and gathered objects from older saves where new scenery now sits.
    for idx in 0..g.farm_tiles.len() {
        let plot = &g.farm_plots[idx];
        if matches!(g.farm_tiles[idx], 15 | 19 | 21 | 27 | 28 | 31)
            && (plot.tilled || plot.has_crop || plot.obstacle != 0) {
            g.farm_tiles[idx] = 0;
        }
    }
    g.update_npc_schedules();
    // Retroactively grant Fishing Rod to older saves!
    if !g.inv.iter().any(|s| s.item == ITEM_FISHING_ROD) {
        g.add_item(ITEM_FISHING_ROD, 1);
        g.show_toast("🎣 Vara de Pesca adicionada à sua mochila!");
    } else {
        g.show_toast("Progresso carregado com sucesso! 💾");
    }
    1
}
