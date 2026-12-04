//! `--journey <dir>`: a scripted end-to-end run of the real executable.
//!
//! It plays a complete session on a throw-away save folder (`<dir>/saves`, never the player's
//! real saves): title screen → create a farm → till, plant and water → walk into the farmhouse
//! and out again → sleep and read the morning summary → walk to town → open a shop and buy →
//! walk up the mountain into the mine → elevator out → save → back to the title → continue from
//! disk in a freshly opened store → delete with confirmation (cancel once, then confirm).
//!
//! Menu steps go through the same [`Action`] queue the buttons use; world steps use the same
//! simulation calls as the keyboard and mouse (movement mask, `click_world`, `press_interact`).
//! Each step is recorded as PASS/FAIL with details in `<dir>/journey.json`, with screenshots in
//! `<dir>/shots/`. Teleports are only used to skip long walks and are listed in the report.

use std::path::PathBuf;

use bevy::{platform::time::Instant, prelude::*};
use fazendinha_wasm::{
    types::{MapId, ITEM_HOE, ITEM_SEED_BASE, ITEM_WATERING_CAN},
    world::{Game, FARM_W, TOWN_W},
};

use crate::{
    persistence::SaveStore,
    sim::{Panel, Screen, SimResource, UiState},
    ui::{
        screens::{MenuPage, MenuState},
        Action, PendingActions,
    },
};

#[derive(Default)]
pub struct Memory {
    profile_id: String,
    tilled: Option<(i32, i32)>,
    gold_before: u32,
    seeds_before: u16,
    saved_day: u32,
    saved_gold: u32,
    sent: u8,
    last_pos: (f32, f32),
    still_for: f32,
    notes: Vec<String>,
}

pub struct Ctx<'a> {
    pub sim: &'a mut SimResource,
    pub ui: &'a mut UiState,
    pub menu: &'a mut MenuState,
    pub store: &'a mut SaveStore,
    pub pending: &'a mut PendingActions,
    pub mem: &'a mut Memory,
    pub dir: &'a PathBuf,
    pub dt: f32,
}

type Poll = fn(&mut Ctx, f32) -> Option<Result<String, String>>;

struct JStep {
    name: &'static str,
    enter: fn(&mut Ctx),
    poll: Poll,
    timeout: f32,
}

#[derive(Resource)]
pub struct Journey {
    pub dir: Option<PathBuf>,
    steps: Vec<JStep>,
    index: usize,
    started: Option<Instant>,
    entered: bool,
    mem: Memory,
    results: Vec<(String, bool, String, f32)>,
    exit_at: Option<Instant>,
}

impl Journey {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self { dir, steps: steps(), index: 0, started: None, entered: false, mem: Memory::default(), results: Vec::new(), exit_at: None }
    }
}

fn ok(s: impl Into<String>) -> Option<Result<String, String>> {
    Some(Ok(s.into()))
}

fn fail(s: impl Into<String>) -> Option<Result<String, String>> {
    Some(Err(s.into()))
}

fn noop(_: &mut Ctx) {}

fn pos(g: &Game) -> String {
    format!("{} ({:.1}, {:.1})", g.map.name(), g.px / 16.0, g.py / 16.0)
}

/// Holds a movement direction (same bits as the keyboard) and reports whether the player is stuck.
fn hold(c: &mut Ctx, mask: u8) -> bool {
    c.sim.scripted_mask = mask;
    let p = (c.sim.game.px, c.sim.game.py);
    if (p.0 - c.mem.last_pos.0).abs() + (p.1 - c.mem.last_pos.1).abs() < 0.01 {
        c.mem.still_for += c.dt;
    } else {
        c.mem.still_for = 0.0;
    }
    c.mem.last_pos = p;
    c.mem.still_for > 1.0
}

/// Walks toward a tile centre, first horizontally then vertically. Returns true on arrival.
fn walk_to(c: &mut Ctx, tx: f32, ty: f32) -> bool {
    let g = &c.sim.game;
    let (dx, dy) = (tx * 16.0 - g.px, ty * 16.0 - g.py);
    let mask = if dx.abs() > 1.5 {
        if dx > 0.0 { 8 } else { 4 }
    } else if dy.abs() > 1.5 {
        if dy > 0.0 { 2 } else { 1 }
    } else {
        0
    };
    hold(c, mask);
    mask == 0
}

/// Lines up with a doorway column, then keeps walking `mask` (down to leave a room).
fn exit_through(c: &mut Ctx, tx: f32, mask: u8) -> bool {
    let dx = tx * 16.0 - c.sim.game.px;
    if dx.abs() > 1.5 {
        hold(c, if dx > 0.0 { 8 } else { 4 });
        false
    } else {
        hold(c, mask)
    }
}

fn teleport(c: &mut Ctx, tx: f32, ty: f32) {
    c.sim.game.px = tx * 16.0;
    c.sim.game.py = ty * 16.0;
    c.mem.notes.push(format!("teleporte para {}", pos(&c.sim.game)));
}

fn reset_walk(c: &mut Ctx) {
    c.mem.still_for = 0.0;
    c.mem.last_pos = (c.sim.game.px, c.sim.game.py);
}

fn slot_of(g: &Game, item: u16) -> Option<usize> {
    g.inv.iter().position(|s| s.item == item && s.count > 0)
}

/// Clicks the centre of a tile exactly like the mouse path in `gameplay_input`.
fn click_tile(g: &mut Game, t: (i32, i32)) -> bool {
    if g.click_target(t.0, t.1).is_none() {
        return false;
    }
    g.click_world(t.0 as f32 * 16.0 + 8.0, t.1 as f32 * 16.0 + 8.0, false);
    true
}

fn steps() -> Vec<JStep> {
    vec![
        JStep {
            name: "01_title_screen",
            enter: noop,
            poll: |c, t| {
                if t < 1.5 {
                    return None;
                }
                let empty = c.store.slots().iter().all(|s| s.is_none());
                if c.ui.screen == Screen::MainMenu && c.menu.page == MenuPage::Title && empty {
                    ok("Título aberto com Game::new(); pasta de saves vazia")
                } else {
                    fail(format!("tela {:?}, página {:?}, slots vazios: {empty}", c.ui.screen, c.menu.page))
                }
            },
            timeout: 5.0,
        },
        JStep {
            name: "02_slots_screen",
            enter: |c| c.pending.0.push(Action::OpenSlots { load: false }),
            poll: |c, t| (t > 0.6 && c.menu.page == MenuPage::Slots).then(|| Ok("Lista de 3 espaços aberta".into())),
            timeout: 3.0,
        },
        JStep {
            name: "03_create_farm",
            enter: |c| c.pending.0.push(Action::NewInSlot(0)),
            poll: |c, t| {
                if c.mem.sent == 0 && c.menu.page == MenuPage::Create && t > 0.6 {
                    c.menu.name_input = "Jornada HD2D".into();
                    c.pending.0.push(Action::CreateFarm);
                    c.mem.sent = 1;
                    return None;
                }
                if c.mem.sent == 1 && c.ui.screen == Screen::Playing && t > 1.2 {
                    let Some(p) = c.store.active().cloned() else { return fail("nenhum save ativo após criar") };
                    c.mem.profile_id = p.id.clone();
                    return match c.store.load(&p.id) {
                        Ok(Some(_)) if p.name == "Jornada HD2D" && p.slot == 0 => ok(format!("Fazenda “{}” criada no espaço 1 e gravada em disco", p.name)),
                        other => fail(format!("save não persistido: {:?}", other.map(|g| g.is_some()))),
                    };
                }
                None
            },
            timeout: 6.0,
        },
        JStep {
            name: "04_till_plant_water",
            enter: |c| c.mem.sent = 0,
            poll: |c, t| {
                if t < 0.8 {
                    return None;
                }
                let g = &mut c.sim.game;
                let (ptx, pty) = ((g.px as i32) >> 4, (g.py as i32) >> 4);
                let Some(hoe) = slot_of(g, ITEM_HOE) else { return fail("sem enxada") };
                g.select_slot(hoe);
                let energy = g.energy;
                let candidates = [(0, 1), (1, 1), (-1, 1), (1, 0), (-1, 0), (0, 2), (1, 2), (-1, 2), (2, 1), (-2, 1)];
                let mut target = None;
                for (dx, dy) in candidates {
                    let tile = (ptx + dx, pty + dy);
                    let idx = tile.1 as usize * FARM_W + tile.0 as usize;
                    if g.get_tile(MapId::Farm, tile.0, tile.1) == 0 && g.farm_plots[idx].obstacle == 0 && !g.farm_plots[idx].tilled && click_tile(g, tile) && g.farm_plots[idx].tilled {
                        target = Some(tile);
                        break;
                    }
                }
                let Some(tile) = target else { return fail(format!("nenhum tile arável aceitou a enxada perto de {}", pos(g))) };
                let idx = tile.1 as usize * FARM_W + tile.0 as usize;
                let seed = ITEM_SEED_BASE; // Nabo (turnip) seeds are in the starter kit.
                let Some(seed_slot) = slot_of(g, seed) else { return fail("sem sementes iniciais") };
                g.select_slot(seed_slot);
                click_tile(g, tile);
                let Some(can) = slot_of(g, ITEM_WATERING_CAN) else { return fail("sem regador") };
                g.select_slot(can);
                click_tile(g, tile);
                let p = g.farm_plots[idx];
                c.mem.tilled = Some(tile);
                if p.tilled && p.has_crop && p.watered && g.energy < energy {
                    ok(format!("Tile {tile:?}: arado, semeado (nabo) e regado; energia {energy} → {}", g.energy))
                } else {
                    fail(format!("tile {tile:?}: arado {}, cultura {}, regado {}", p.tilled, p.has_crop, p.watered))
                }
            },
            timeout: 4.0,
        },
        JStep {
            name: "05_enter_farmhouse",
            enter: reset_walk,
            poll: |c, _| {
                if c.sim.game.map == MapId::Farmhouse {
                    c.sim.scripted_mask = 0;
                    return ok("Porta da casa (8,6) levou para dentro da Casa — não fez dormir");
                }
                let stuck = if walk_to(c, 8.5, 6.4) { hold(c, 1) } else { c.mem.still_for > 1.0 };
                if stuck && c.mem.still_for > 2.0 {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 12.0,
        },
        JStep {
            name: "06_leave_farmhouse",
            enter: reset_walk,
            poll: |c, _| {
                if c.sim.game.map == MapId::Farm {
                    c.sim.scripted_mask = 0;
                    return ok(format!("Saiu para a Fazenda em {}", pos(&c.sim.game)));
                }
                if exit_through(c, 7.6, 2) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 10.0,
        },
        JStep {
            name: "07_sleep_from_atlas",
            enter: |c| {
                c.mem.saved_day = c.sim.game.day;
                c.pending.0.push(Action::TogglePanel(Panel::Atlas));
                c.mem.sent = 0;
            },
            poll: |c, t| {
                if c.mem.sent == 0 && t > 0.8 {
                    if c.ui.panel != Some(Panel::Atlas) {
                        return fail("painel do mapa não abriu");
                    }
                    c.pending.0.push(Action::SleepNow);
                    c.mem.sent = 1;
                    return None;
                }
                if c.mem.sent == 1 && t > 2.0 {
                    let g = &c.sim.game;
                    return if g.day == c.mem.saved_day + 1 && !g.morning_summary.is_empty() && g.map == MapId::Farmhouse {
                        ok(format!("Dia {} → {}; resumo da manhã aberto como modal", c.mem.saved_day, g.day))
                    } else {
                        fail(format!("dia {}, resumo vazio {}, mapa {}", g.day, g.morning_summary.is_empty(), g.map.name()))
                    };
                }
                None
            },
            timeout: 5.0,
        },
        JStep {
            name: "08_morning_autosave",
            enter: |c| c.pending.0.push(Action::DismissMorning),
            poll: |c, t| {
                if t < 1.0 {
                    return None;
                }
                let id = c.mem.profile_id.clone();
                let on_disk = c.store.load(&id).ok().flatten().map(|g| g.day);
                if c.sim.game.morning_summary.is_empty() && on_disk == Some(c.sim.game.day) {
                    ok(format!("“Levantar da cama” fechou o resumo; autosave da troca de dia gravou o dia {}", c.sim.game.day))
                } else {
                    fail(format!("resumo aberto {}, dia em disco {:?}", !c.sim.game.morning_summary.is_empty(), on_disk))
                }
            },
            timeout: 4.0,
        },
        JStep {
            name: "09_walk_to_town",
            enter: |c| {
                reset_walk(c);
                c.mem.sent = 0;
            },
            poll: |c, _| {
                let g = &c.sim.game;
                if g.map == MapId::Town {
                    c.sim.scripted_mask = 0;
                    return ok(format!("Borda leste da Fazenda levou à Vila em {}", pos(g)));
                }
                if g.map == MapId::Farmhouse {
                    exit_through(c, 7.6, 2);
                    return None;
                }
                if c.mem.sent == 0 {
                    teleport(c, FARM_W as f32 - 2.5, 15.5);
                    reset_walk(c);
                    c.mem.sent = 1;
                }
                if hold(c, 8) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 12.0,
        },
        JStep {
            name: "10_enter_general_store",
            enter: |c| {
                teleport(c, 10.5, 9.6);
                reset_walk(c);
            },
            poll: |c, _| {
                if c.sim.game.map == MapId::GeneralStore {
                    c.sim.scripted_mask = 0;
                    return ok("Porta (10,8) da Vila levou ao Armazém");
                }
                if hold(c, 1) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 8.0,
        },
        JStep {
            name: "11_open_shop_and_buy",
            enter: |c| {
                reset_walk(c);
                c.mem.sent = 0;
            },
            poll: |c, t| {
                if c.mem.sent == 0 {
                    if hold(c, 1) || t > 4.0 {
                        c.sim.scripted_mask = 0;
                        c.sim.game.press_interact();
                        c.mem.sent = 1;
                    }
                    return None;
                }
                if c.mem.sent == 1 {
                    if c.sim.game.active_shop != 1 {
                        return fail(format!("E no balcão não abriu a loja (active_shop {}) em {}", c.sim.game.active_shop, pos(&c.sim.game)));
                    }
                    c.mem.gold_before = c.sim.game.gold;
                    c.mem.seeds_before = c.sim.game.inv.iter().filter(|s| s.item == ITEM_SEED_BASE).map(|s| s.count).sum();
                    c.pending.0.push(Action::BuyItem(ITEM_SEED_BASE, 1));
                    c.mem.sent = 2;
                    return None;
                }
                if c.mem.sent == 2 && t > 5.5 {
                    let g = &c.sim.game;
                    let seeds: u16 = g.inv.iter().filter(|s| s.item == ITEM_SEED_BASE).map(|s| s.count).sum();
                    return if g.gold < c.mem.gold_before && seeds == c.mem.seeds_before + 1 && g.active_shop == 1 {
                        ok(format!("Loja aberta pelo balcão e continua aberta; comprou 1 semente: ouro {} → {}, sementes {} → {}", c.mem.gold_before, g.gold, c.mem.seeds_before, seeds))
                    } else {
                        fail(format!("ouro {} → {}, sementes {} → {seeds}, loja {}", c.mem.gold_before, g.gold, c.mem.seeds_before, g.active_shop))
                    };
                }
                None
            },
            timeout: 9.0,
        },
        JStep {
            name: "12_close_shop_leave",
            enter: |c| {
                // Escape path of gameplay_input: closes the simulation modal.
                c.sim.game.close_modals();
                reset_walk(c);
            },
            poll: |c, _| {
                if c.sim.game.map == MapId::Town {
                    c.sim.scripted_mask = 0;
                    return ok(format!("Loja fechada; saiu para a Vila em {}", pos(&c.sim.game)));
                }
                if c.sim.game.active_shop != 0 {
                    return fail("loja não fechou");
                }
                if exit_through(c, 7.6, 2) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 10.0,
        },
        JStep {
            name: "13_town_to_mountain",
            enter: |c| {
                teleport(c, TOWN_W as f32 - 2.5, 15.5);
                reset_walk(c);
            },
            poll: |c, _| {
                if c.sim.game.map == MapId::Mountain {
                    c.sim.scripted_mask = 0;
                    return ok(format!("Borda leste da Vila levou à Montanha em {}", pos(&c.sim.game)));
                }
                if hold(c, 8) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 8.0,
        },
        JStep {
            name: "14_enter_mine",
            enter: |c| {
                teleport(c, 24.5, 12.5);
                reset_walk(c);
            },
            poll: |c, _| {
                let g = &c.sim.game;
                if g.map == MapId::Mine {
                    c.sim.scripted_mask = 0;
                    return if g.mine_floor == 1 { ok(format!("Entrada da caverna levou ao andar 1 ({})", pos(g))) } else { fail(format!("andar {}", g.mine_floor)) };
                }
                if hold(c, 8) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 8.0,
        },
        JStep {
            name: "15_mine_lift_exit",
            enter: |c| {
                c.pending.0.push(Action::TogglePanel(Panel::MineLift));
                c.mem.sent = 0;
            },
            poll: |c, t| {
                if c.mem.sent == 0 && t > 1.0 {
                    if c.ui.panel != Some(Panel::MineLift) {
                        return fail("elevador não abriu");
                    }
                    c.pending.0.push(Action::MineTravel(0));
                    c.mem.sent = 1;
                    return None;
                }
                if c.mem.sent == 1 && t > 2.2 {
                    return if c.sim.game.map == MapId::Mountain && c.ui.panel.is_none() {
                        ok(format!("Elevador “Voltar à Montanha” → {}", pos(&c.sim.game)))
                    } else {
                        fail(format!("mapa {}, painel {:?}", c.sim.game.map.name(), c.ui.panel))
                    };
                }
                None
            },
            timeout: 5.0,
        },
        JStep {
            name: "16_save_now",
            enter: |c| {
                c.sim.scripted_mask = 0;
                c.pending.0.push(Action::SaveNow);
            },
            poll: |c, t| {
                if t < 0.8 {
                    return None;
                }
                let g = &c.sim.game;
                c.mem.saved_day = g.day;
                c.mem.saved_gold = g.gold;
                match c.store.load(&c.mem.profile_id.clone()) {
                    Ok(Some(d)) if d.map == MapId::Mountain && d.day == g.day && d.gold == g.gold => ok(format!("Salvar gravou mapa {}, dia {}, ouro {}", d.map.name(), d.day, d.gold)),
                    Ok(Some(d)) => fail(format!("em disco: mapa {}, dia {}, ouro {}", d.map.name(), d.day, d.gold)),
                    other => fail(format!("falha ao ler: {:?}", other.err())),
                }
            },
            timeout: 3.0,
        },
        JStep {
            name: "17_back_to_title",
            enter: |c| {
                c.ui.screen = Screen::Paused;
                c.pending.0.push(Action::ToMenu);
            },
            poll: |c, t| (t > 1.0).then(|| if c.ui.screen == Screen::MainMenu && c.menu.page == MenuPage::Title { Ok("Pausa → Sair para o menu principal (salvou antes)".into()) } else { Err(format!("tela {:?}", c.ui.screen)) }),
            timeout: 3.0,
        },
        JStep {
            name: "18_continue_from_disk",
            enter: |c| {
                // Re-open the folder from scratch: proves the slot index and save are on disk.
                *c.store = SaveStore::open(Some(c.dir.join("saves")));
                c.sim.game = Game::new();
                c.pending.0.push(Action::Continue);
            },
            poll: |c, t| {
                if t < 1.5 {
                    return None;
                }
                let g = &c.sim.game;
                let tile_ok = c.mem.tilled.is_some_and(|(x, y)| {
                    let p = g.farm_plots[y as usize * FARM_W + x as usize];
                    p.tilled && p.has_crop
                });
                if c.ui.screen == Screen::Playing && g.map == MapId::Mountain && g.day == c.mem.saved_day && g.gold == c.mem.saved_gold && tile_ok {
                    ok(format!("Continuar (índice relido do disco) restaurou Montanha, dia {}, ouro {}, plantação no tile {:?}", g.day, g.gold, c.mem.tilled.unwrap()))
                } else {
                    fail(format!("tela {:?}, mapa {}, dia {}, ouro {}, plantação {}", c.ui.screen, g.map.name(), g.day, g.gold, tile_ok))
                }
            },
            timeout: 4.0,
        },
        JStep {
            name: "19_delete_cancel",
            enter: |c| {
                c.pending.0.push(Action::ToMenu);
                c.mem.sent = 0;
            },
            poll: |c, t| {
                if c.mem.sent == 0 && t > 0.8 {
                    c.pending.0.push(Action::OpenSlots { load: true });
                    c.pending.0.push(Action::AskDelete(c.mem.profile_id.clone()));
                    c.mem.sent = 1;
                    return None;
                }
                if c.mem.sent == 1 && t > 1.8 {
                    if c.ui.confirm.is_none() {
                        return fail("confirmação de exclusão não apareceu");
                    }
                    c.pending.0.push(Action::ConfirmNo);
                    c.mem.sent = 2;
                    return None;
                }
                if c.mem.sent == 2 && t > 2.6 {
                    let still = c.store.slots()[0].is_some() && c.store.load(&c.mem.profile_id).ok().flatten().is_some();
                    return if c.ui.confirm.is_none() && still { ok("“Apagar save” pediu confirmação; “Cancelar” manteve o save") } else { fail("save sumiu após cancelar") };
                }
                None
            },
            timeout: 5.0,
        },
        JStep {
            name: "20_delete_confirm",
            enter: |c| {
                c.pending.0.push(Action::AskDelete(c.mem.profile_id.clone()));
                c.mem.sent = 0;
            },
            poll: |c, t| {
                if c.mem.sent == 0 && t > 1.0 {
                    if c.ui.confirm.is_none() {
                        return fail("confirmação não apareceu");
                    }
                    c.pending.0.push(Action::ConfirmYes);
                    c.mem.sent = 1;
                    return None;
                }
                if c.mem.sent == 1 && t > 2.0 {
                    let reopened = SaveStore::open(Some(c.dir.join("saves")));
                    let gone = c.store.slots()[0].is_none() && reopened.slots().iter().all(|s| s.is_none()) && !matches!(reopened.load(&c.mem.profile_id), Ok(Some(_)));
                    return if gone { ok("“Sim, apagar” removeu o save do índice e do disco") } else { fail("save ainda presente") };
                }
                None
            },
            timeout: 4.0,
        },
    ]
}

#[allow(clippy::too_many_arguments)]
pub fn drive_journey(
    mut commands: Commands,
    mut journey: ResMut<Journey>,
    mut sim: ResMut<SimResource>,
    mut ui: ResMut<UiState>,
    mut menu: ResMut<MenuState>,
    mut store: ResMut<SaveStore>,
    mut pending: ResMut<PendingActions>,
    time: Res<Time<Real>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(dir) = journey.dir.clone() else { return };
    let now = Instant::now();
    if let Some(at) = journey.exit_at {
        if now >= at {
            let failed = journey.results.iter().any(|r| !r.1);
            exit.write(if failed { AppExit::from_code(1) } else { AppExit::Success });
            journey.dir = None;
        }
        return;
    }
    if journey.index >= journey.steps.len() {
        write_report(&journey, &dir);
        journey.exit_at = Some(now + std::time::Duration::from_millis(1500));
        return;
    }
    let j = &mut *journey;
    let step = &j.steps[j.index];
    let mut cx = Ctx { sim: &mut sim, ui: &mut ui, menu: &mut menu, store: &mut store, pending: &mut pending, mem: &mut j.mem, dir: &dir, dt: time.delta_secs() };
    if !j.entered {
        (step.enter)(&mut cx);
        j.entered = true;
        j.started = Some(now);
        return;
    }
    let elapsed = now.duration_since(j.started.unwrap()).as_secs_f32();
    let mut outcome = (step.poll)(&mut cx, elapsed);
    if outcome.is_none() && elapsed > step.timeout {
        outcome = Some(Err(format!("tempo esgotado ({:.0} s) em {}", step.timeout, pos(&cx.sim.game))));
    }
    let Some(result) = outcome else { return };
    cx.sim.scripted_mask = 0;
    let notes = std::mem::take(&mut cx.mem.notes);
    let (passed, mut detail) = match result {
        Ok(d) => (true, d),
        Err(d) => (false, d),
    };
    if !notes.is_empty() {
        detail.push_str(&format!(" [{}]", notes.join("; ")));
    }
    let name = step.name;
    info!("journey {name}: {} — {detail}", if passed { "PASS" } else { "FAIL" });
    #[cfg(not(target_arch = "wasm32"))]
    {
        let shots = dir.join("shots");
        let _ = std::fs::create_dir_all(&shots);
        commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(shots.join(format!("{name}.png"))));
    }
    #[cfg(target_arch = "wasm32")]
    let _ = &mut commands;
    j.results.push((name.to_string(), passed, detail, elapsed));
    j.index += 1;
    j.entered = false;
    j.mem.sent = 0;
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn write_report(journey: &Journey, dir: &std::path::Path) {
    let passed = journey.results.iter().filter(|r| r.1).count();
    let steps: Vec<String> = journey
        .results
        .iter()
        .map(|(n, p, d, s)| format!("  {{\"step\":\"{}\",\"status\":\"{}\",\"seconds\":{:.2},\"detail\":\"{}\"}}", esc(n), if *p { "PASS" } else { "FAIL" }, s, esc(d)))
        .collect();
    let json = format!("{{\n\"passed\":{passed},\n\"total\":{},\n\"save_dir\":\"{}\",\n\"steps\":[\n{}\n]\n}}\n", journey.results.len(), esc(&dir.join("saves").display().to_string()), steps.join(",\n"));
    info!("journey finished: {passed}/{} PASS", journey.results.len());
    #[cfg(not(target_arch = "wasm32"))]
    let _ = std::fs::write(dir.join("journey.json"), json);
    #[cfg(target_arch = "wasm32")]
    let _ = json;
}
