//! API C exportada para o jogo 2D no navegador (`web/app.js`).
//!
//! Cada função `extern "C"` com `#[no_mangle]` vira uma exportação do módulo WebAssembly
//! `web/fazendinha.wasm`; o JavaScript as chama diretamente. Elas operam sobre uma instância
//! global de [`Game`](crate::world::Game), porque a fronteira C não carrega referências Rust.

use std::cell::UnsafeCell;
use std::fmt::Write;

use crate::{cooking::*, mine::*, npcs::*, progression::*, render::*, types::*, world::*};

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
    let (cx, cy) = g.camera_pos();
    g.click_world((sx + cx) as f32, (sy + cy) as f32, right_click != 0);
}

#[no_mangle]
pub extern "C" fn press_interact() {
    game().press_interact();
}

#[no_mangle]
pub extern "C" fn press_action() {
    game().press_action();
}

#[no_mangle]
pub extern "C" fn set_reel_hold(hold: u8) {
    game().fishing.reel_hold = hold != 0;
}

#[no_mangle]
pub extern "C" fn fishing_mode() -> u8 {
    game().fishing.mode as u8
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
    game().close_modals();
}

#[no_mangle]
pub extern "C" fn sleep_now() {
    game().sleep_now();
}

#[no_mangle]
pub extern "C" fn select_slot(slot: u32) {
    game().select_slot(slot as usize);
}

#[no_mangle]
pub extern "C" fn swap_slots(a: u32, b: u32) {
    game().swap_slots(a as usize, b as usize);
}

#[no_mangle]
pub extern "C" fn shop_buy_item(item_id: u32, qty: u32) {
    game().shop_buy_item(item_id as u16, qty.min(u16::MAX as u32) as u16);
}

#[no_mangle]
pub extern "C" fn shop_sell_slot(slot: u32, sell_all: u8) {
    game().shop_sell_slot(slot as usize, sell_all != 0);
}

#[no_mangle]
pub extern "C" fn shop_buy_animal(kind_id: u32) {
    game().shop_buy_animal(kind_id);
}

#[no_mangle]
pub extern "C" fn shop_upgrade_tool(tool_idx: u32) {
    game().shop_upgrade_tool(tool_idx as usize);
}

#[no_mangle]
pub extern "C" fn gift_dialogue_npc(slot: u32) {
    game().gift_dialogue_npc(slot as usize);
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
    g.save_json = g.export_save();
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
    game().import_save_unchecked(data);
    1
}
