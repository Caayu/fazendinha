//! `--journey <dir>`: a scripted end-to-end run of the real executable through its real input.
//!
//! It plays a complete session on a throw-away save folder (`<dir>/saves`, never the player's
//! real saves). Buttons are pressed by **tapping them**: a touch is injected into Bevy's input
//! messages at the button's on-screen centre, so the tap goes through Bevy UI focus,
//! [`crate::ui::ui_pointer_system`], the action queue and the simulation exactly like a click.
//! World tools are used by tapping the tile on screen (camera projection → `update_hover` →
//! `gameplay_input` → `Game::click_world`), and walking, `E` and `Esc` are injected key
//! presses. Nothing moves the real mouse pointer.
//!
//! Route: title → create a farm (typed name) → hotbar + till/plant/water by tapping → farmhouse
//! in and out → atlas “Dormir agora” → morning summary → town → shop counter (`E`) and buy →
//! mountain → mine, break a rock → elevator out → save → `Esc` → title → continue from a store
//! re-opened from disk → delete with confirmation (cancel once, then confirm).
//! Long walks between map edges are shortened with teleports, listed in the report.
//! Results (PASS/FAIL with details) go to `<dir>/journey.json`, screenshots to `<dir>/shots/`.

use std::path::PathBuf;

use bevy::{
    input::{
        keyboard::{Key, KeyboardInput, NativeKeyCode},
        touch::{TouchInput, TouchPhase},
        ButtonState,
    },
    platform::time::Instant,
    prelude::*,
    ui::UiGlobalTransform,
    window::PrimaryWindow,
};
use fazendinha_wasm::{
    types::{MapId, ITEM_HOE, ITEM_PICKAXE, ITEM_SEED_BASE, ITEM_WATERING_CAN},
    world::{Game, FARM_W, TOWN_W},
};

use crate::{
    actors::MainCamera,
    coords::sim_to_world,
    persistence::SaveStore,
    sim::{Hover, Panel, Screen, SimResource, UiState},
    ui::{
        screens::{MenuPage, MenuState},
        Action, UiButton,
    },
};

#[derive(Clone, Debug)]
enum Tap {
    Button(Action),
    Tile(i32, i32),
}

#[derive(Default)]
pub struct Memory {
    profile_id: String,
    tile: Option<(i32, i32)>,
    energy: i32,
    gold: u32,
    count: u16,
    day: u32,
    broken: u8,
    stage: u8,
    stage_t: f32,
    last_pos: (f32, f32),
    still_for: f32,
    notes: Vec<String>,
    /// Movement keys to hold (same bits as `Game::input_mask`).
    want_mask: u8,
    tap: Option<Tap>,
    keys: Vec<(KeyCode, Key, Option<&'static str>)>,
    /// Reticle tile when the last world tap landed.
    reticle_at_tap: Option<(i32, i32)>,
    tap_error: Option<String>,
}

pub struct Ctx<'a> {
    sim: &'a mut SimResource,
    ui: &'a mut UiState,
    menu: &'a mut MenuState,
    store: &'a mut SaveStore,
    mem: &'a mut Memory,
    dir: &'a PathBuf,
    dt: f32,
    t: f32,
}

type Outcome = Option<Result<String, String>>;

struct JStep {
    name: &'static str,
    enter: fn(&mut Ctx),
    poll: fn(&mut Ctx) -> Outcome,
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
    held_mask: u8,
    touch_down: bool,
    touch_id: u64,
}

impl Journey {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self { dir, steps: steps(), index: 0, started: None, entered: false, mem: Memory::default(), results: Vec::new(), exit_at: None, held_mask: 0, touch_down: false, touch_id: 0 }
    }
}

fn ok(s: impl Into<String>) -> Outcome {
    Some(Ok(s.into()))
}

fn fail(s: impl Into<String>) -> Outcome {
    Some(Err(s.into()))
}

fn noop(_: &mut Ctx) {}

fn pos(g: &Game) -> String {
    format!("{} ({:.1}, {:.1})", g.map.name(), g.px / 16.0, g.py / 16.0)
}

impl Ctx<'_> {
    fn tap(&mut self, action: Action) {
        self.mem.tap = Some(Tap::Button(action));
    }

    fn tap_tile(&mut self, t: (i32, i32)) {
        self.mem.tap = Some(Tap::Tile(t.0, t.1));
    }

    fn key(&mut self, code: KeyCode, key: Key) {
        self.mem.keys.push((code, key, None));
    }

    fn type_text(&mut self, text: &'static str) {
        let mut start = 0;
        for (i, _) in text.char_indices().skip(1).chain(std::iter::once((text.len(), ' '))) {
            let ch = &text[start..i];
            self.mem.keys.push((KeyCode::Unidentified(NativeKeyCode::Unidentified), Key::Character(ch.into()), Some(ch)));
            start = i;
        }
    }

    /// Advances to the next stage after `wait` seconds in the current one.
    fn after(&mut self, stage: u8, wait: f32) -> bool {
        if self.mem.stage == stage && self.t - self.mem.stage_t >= wait {
            self.mem.stage += 1;
            self.mem.stage_t = self.t;
            true
        } else {
            false
        }
    }

    /// Holds movement keys and reports whether the player has not moved for a while.
    fn hold(&mut self, mask: u8) -> bool {
        self.mem.want_mask = mask;
        let p = (self.sim.game.px, self.sim.game.py);
        if (p.0 - self.mem.last_pos.0).abs() + (p.1 - self.mem.last_pos.1).abs() < 0.01 {
            self.mem.still_for += self.dt;
        } else {
            self.mem.still_for = 0.0;
        }
        self.mem.last_pos = p;
        self.mem.still_for > 1.0
    }

    /// Lines up with a doorway column, then keeps walking `mask`.
    fn through(&mut self, tx: f32, mask: u8) -> bool {
        let dx = tx * 16.0 - self.sim.game.px;
        if dx.abs() > 1.5 {
            self.hold(if dx > 0.0 { 8 } else { 4 });
            false
        } else {
            self.hold(mask)
        }
    }

    fn walk_to(&mut self, tx: f32, ty: f32) -> bool {
        let g = &self.sim.game;
        let (dx, dy) = (tx * 16.0 - g.px, ty * 16.0 - g.py);
        let mask = if dx.abs() > 1.5 {
            if dx > 0.0 { 8 } else { 4 }
        } else if dy.abs() > 1.5 {
            if dy > 0.0 { 2 } else { 1 }
        } else {
            0
        };
        self.hold(mask);
        mask == 0
    }

    fn teleport(&mut self, tx: f32, ty: f32) {
        self.sim.game.px = tx * 16.0;
        self.sim.game.py = ty * 16.0;
        self.mem.notes.push(format!("teleporte para {}", pos(&self.sim.game)));
        self.mem.still_for = 0.0;
        self.mem.last_pos = (self.sim.game.px, self.sim.game.py);
    }

    fn slot_of(&self, item: u16) -> Option<usize> {
        self.sim.game.inv.iter().position(|s| s.item == item && s.count > 0)
    }

    fn reopened(&self) -> SaveStore {
        SaveStore::open(Some(self.dir.join("saves")))
    }
}

fn reset(c: &mut Ctx) {
    c.mem.still_for = 0.0;
    c.mem.last_pos = (c.sim.game.px, c.sim.game.py);
}

fn plot(g: &Game, t: (i32, i32)) -> fazendinha_wasm::types::FarmPlot {
    g.farm_plots[t.1 as usize * FARM_W + t.0 as usize]
}

fn tilled_count(g: &Game) -> u16 {
    g.farm_plots.iter().filter(|p| p.tilled).count() as u16
}

fn seeds(g: &Game) -> u16 {
    g.inv.iter().filter(|s| s.item == ITEM_SEED_BASE).map(|s| s.count).sum()
}

fn steps() -> Vec<JStep> {
    vec![
        JStep {
            name: "01_title_screen",
            enter: noop,
            poll: |c| {
                if c.t < 1.5 {
                    return None;
                }
                let empty = c.store.slots().iter().all(|s| s.is_none());
                if c.ui.screen == Screen::MainMenu && c.menu.page == MenuPage::Title && empty {
                    ok("Título aberto (Game::new() por trás, nada carregado); pasta de saves vazia")
                } else {
                    fail(format!("tela {:?}, página {:?}, slots vazios: {empty}", c.ui.screen, c.menu.page))
                }
            },
            timeout: 5.0,
        },
        JStep {
            name: "02_tap_start_game",
            enter: |c| c.tap(Action::OpenSlots { load: false }),
            poll: |c| (c.t > 0.8).then(|| if c.menu.page == MenuPage::Slots { Ok("Toque em “Iniciar jogo” abriu os 3 espaços".into()) } else { Err(format!("página {:?}", c.menu.page)) }),
            timeout: 3.0,
        },
        JStep {
            name: "03_create_farm_typed_name",
            enter: |c| c.tap(Action::NewInSlot(0)),
            poll: |c| {
                if c.after(0, 0.6) {
                    if c.menu.page != MenuPage::Create {
                        return fail("toque em “Criar fazenda aqui” não abriu a criação");
                    }
                    for _ in 0..30 {
                        c.key(KeyCode::Backspace, Key::Backspace);
                    }
                    c.type_text("Jornada HD2D");
                }
                if c.after(1, 0.8) {
                    if c.menu.name_input != "Jornada HD2D" {
                        return fail(format!("nome digitado ficou “{}”", c.menu.name_input));
                    }
                    c.tap(Action::CreateFarm);
                }
                if c.after(2, 1.2) {
                    let Some(p) = c.store.active().cloned() else { return fail("nenhum save ativo após criar") };
                    c.mem.profile_id = p.id.clone();
                    return match c.store.load(&p.id) {
                        Ok(Some(_)) if c.ui.screen == Screen::Playing && p.name == "Jornada HD2D" && p.slot == 0 => ok(format!("Nome digitado no teclado; “Criar e começar” criou “{}” no espaço 1 e gravou em disco", p.name)),
                        other => fail(format!("tela {:?}, save em disco: {:?}", c.ui.screen, other.map(|g| g.is_some()))),
                    };
                }
                None
            },
            timeout: 8.0,
        },
        JStep {
            name: "04_hotbar_tap_does_not_reach_world",
            enter: |c| {
                let hoe = c.slot_of(ITEM_HOE).unwrap_or(0);
                c.mem.energy = c.sim.game.energy;
                c.mem.count = tilled_count(&c.sim.game);
                c.sim.game.select_slot((hoe + 1) % 10);
                c.tap(Action::SelectSlot(hoe));
            },
            poll: |c| {
                if c.t < 0.8 {
                    return None;
                }
                let g = &c.sim.game;
                let hoe = c.slot_of(ITEM_HOE).unwrap_or(0);
                if g.selected_slot == hoe && g.energy == c.mem.energy && tilled_count(g) == c.mem.count {
                    ok(format!("Toque no slot {} da hotbar selecionou a enxada sem usar a ferramenta no mundo (energia {}, canteiros {})", hoe + 1, g.energy, c.mem.count))
                } else {
                    fail(format!("slot {}, energia {} → {}, canteiros {} → {}", g.selected_slot, c.mem.energy, g.energy, c.mem.count, tilled_count(g)))
                }
            },
            timeout: 3.0,
        },
        JStep {
            name: "05_till_plant_water_by_tapping_tiles",
            enter: |c| {
                let g = &c.sim.game;
                let (ptx, pty) = ((g.px as i32) >> 4, (g.py as i32) >> 4);
                let target = [(0, 1), (1, 1), (-1, 1), (1, 0), (-1, 0), (0, 2), (1, 2), (-1, 2)].into_iter().map(|(dx, dy)| (ptx + dx, pty + dy)).find(|&t| {
                    let p = plot(g, t);
                    g.get_tile(MapId::Farm, t.0, t.1) == 0 && p.obstacle == 0 && !p.tilled && g.click_target(t.0, t.1).is_some()
                });
                c.mem.tile = target;
                c.mem.energy = g.energy;
                if let Some(t) = target {
                    c.tap_tile(t);
                }
            },
            poll: |c| {
                let Some(t) = c.mem.tile else { return fail(format!("nenhum tile livre ao alcance em {}", pos(&c.sim.game))) };
                if c.after(0, 0.7) {
                    if !plot(&c.sim.game, t).tilled {
                        return fail(format!("toque no tile {t:?} não arou (retícula {:?})", c.mem.reticle_at_tap));
                    }
                    let seed = c.slot_of(ITEM_SEED_BASE).unwrap_or(0);
                    c.tap(Action::SelectSlot(seed));
                }
                if c.after(1, 0.6) {
                    c.tap_tile(t);
                }
                if c.after(2, 0.7) {
                    let can = c.slot_of(ITEM_WATERING_CAN).unwrap_or(0);
                    c.tap(Action::SelectSlot(can));
                }
                if c.after(3, 0.6) {
                    c.tap_tile(t);
                }
                if c.after(4, 0.8) {
                    let p = plot(&c.sim.game, t);
                    let reticle_ok = c.mem.reticle_at_tap == Some(t);
                    return if p.tilled && p.has_crop && p.watered && reticle_ok {
                        ok(format!("Tocando o tile {t:?} na tela: arado, semeado (nabo) e regado; a retícula estava no mesmo tile; energia {} → {}", c.mem.energy, c.sim.game.energy))
                    } else {
                        fail(format!("tile {t:?}: arado {}, cultura {}, regado {}, retícula {:?}", p.tilled, p.has_crop, p.watered, c.mem.reticle_at_tap))
                    };
                }
                None
            },
            timeout: 8.0,
        },
        JStep {
            name: "06_walk_into_farmhouse",
            enter: reset,
            poll: |c| {
                if c.sim.game.map == MapId::Farmhouse {
                    c.mem.want_mask = 0;
                    return ok("Andando com W/A até a porta da casa (8,6): entrou na Casa — não dormiu");
                }
                let stuck = if c.walk_to(8.5, 6.4) { c.hold(1) } else { false };
                if stuck {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 12.0,
        },
        JStep {
            name: "07_walk_out_of_farmhouse",
            enter: reset,
            poll: |c| {
                if c.sim.game.map == MapId::Farm {
                    c.mem.want_mask = 0;
                    return ok(format!("Andando com S pela porta: voltou à Fazenda em {}", pos(&c.sim.game)));
                }
                if c.through(7.6, 2) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 10.0,
        },
        JStep {
            name: "08_atlas_blocks_world_then_sleep",
            enter: |c| {
                c.mem.day = c.sim.game.day;
                c.tap(Action::TogglePanel(Panel::Atlas));
            },
            poll: |c| {
                if c.after(0, 0.8) {
                    if c.ui.panel != Some(Panel::Atlas) {
                        return fail("toque em “Mapa M” não abriu o atlas");
                    }
                    // A tap on the world area while the atlas is open must not reach the farm.
                    c.mem.energy = c.sim.game.energy;
                    c.mem.count = tilled_count(&c.sim.game);
                    let g = &c.sim.game;
                    c.tap_tile(((g.px as i32) >> 4, ((g.py as i32) >> 4) + 1));
                }
                if c.after(1, 0.7) {
                    if tilled_count(&c.sim.game) != c.mem.count || c.sim.game.energy != c.mem.energy {
                        return fail("toque no mundo atravessou o painel do atlas");
                    }
                    c.tap(Action::SleepNow);
                }
                if c.after(2, 1.5) {
                    let g = &c.sim.game;
                    return if g.day == c.mem.day + 1 && !g.morning_summary.is_empty() && g.map == MapId::Farmhouse {
                        ok(format!("Atlas bloqueou o toque no mundo; “Dormir agora” levou do dia {} ao {} e abriu o resumo da manhã", c.mem.day, g.day))
                    } else {
                        fail(format!("dia {}, resumo vazio {}, mapa {}", g.day, g.morning_summary.is_empty(), g.map.name()))
                    };
                }
                None
            },
            timeout: 6.0,
        },
        JStep {
            name: "09_morning_summary_and_autosave",
            enter: |c| c.tap(Action::DismissMorning),
            poll: |c| {
                if c.t < 1.0 {
                    return None;
                }
                let on_disk = c.store.load(&c.mem.profile_id.clone()).ok().flatten().map(|g| g.day);
                if c.sim.game.morning_summary.is_empty() && on_disk == Some(c.sim.game.day) {
                    ok(format!("Toque em “Levantar da cama” fechou o resumo; autosave da troca de dia gravou o dia {}", c.sim.game.day))
                } else {
                    fail(format!("resumo aberto {}, dia em disco {:?}", !c.sim.game.morning_summary.is_empty(), on_disk))
                }
            },
            timeout: 4.0,
        },
        JStep {
            name: "10_walk_to_town",
            enter: reset,
            poll: |c| {
                let map = c.sim.game.map;
                if map == MapId::Town {
                    c.mem.want_mask = 0;
                    return ok(format!("Borda leste da Fazenda levou à Vila em {}", pos(&c.sim.game)));
                }
                if map == MapId::Farmhouse {
                    c.through(7.6, 2);
                    return None;
                }
                if c.mem.stage == 0 {
                    c.teleport(FARM_W as f32 - 2.5, 15.5);
                    c.mem.stage = 1;
                }
                if c.hold(8) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 14.0,
        },
        JStep {
            name: "11_walk_into_general_store",
            enter: |c| c.teleport(10.5, 9.6),
            poll: |c| {
                if c.sim.game.map == MapId::GeneralStore {
                    c.mem.want_mask = 0;
                    return ok("Andando com W pela porta (10,8) da Vila: entrou no Armazém");
                }
                if c.hold(1) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 8.0,
        },
        JStep {
            name: "12_counter_E_and_buy_by_tapping",
            enter: reset,
            poll: |c| {
                if c.mem.stage == 0 {
                    if c.hold(1) || c.t > 4.0 {
                        c.mem.want_mask = 0;
                        c.mem.stage = 1;
                        c.mem.stage_t = c.t;
                    }
                    return None;
                }
                if c.after(1, 0.3) {
                    c.key(KeyCode::KeyE, Key::Character("e".into()));
                }
                if c.after(2, 0.6) {
                    if c.sim.game.active_shop != 1 {
                        return fail(format!("E no balcão não abriu a loja (active_shop {}) em {}", c.sim.game.active_shop, pos(&c.sim.game)));
                    }
                    let g = &c.sim.game;
                    c.mem.gold = g.gold;
                    c.mem.count = seeds(g);
                    c.mem.last_pos = (g.px, g.py);
                    c.tap(Action::BuyItem(ITEM_SEED_BASE, 1));
                    // Walking must stay blocked while the shop is open.
                    c.mem.want_mask = 2;
                }
                if c.after(3, 1.2) {
                    c.mem.want_mask = 0;
                    let g = &c.sim.game;
                    let now = seeds(g);
                    let moved = (g.px - c.mem.last_pos.0).abs() + (g.py - c.mem.last_pos.1).abs() > 0.01;
                    return if g.gold < c.mem.gold && now == c.mem.count + 1 && g.active_shop == 1 && !moved {
                        ok(format!("E no balcão abriu a loja (que continua aberta); toque em “x1 (20g)” comprou: ouro {} → {}, sementes {} → {now}; S pressionado não moveu o jogador", c.mem.gold, g.gold, c.mem.count))
                    } else {
                        fail(format!("ouro {} → {}, sementes {} → {now}, loja {}, moveu {moved}", c.mem.gold, g.gold, c.mem.count, g.active_shop))
                    };
                }
                None
            },
            timeout: 10.0,
        },
        JStep {
            name: "13_close_shop_and_leave",
            enter: |c| c.tap(Action::CloseAll),
            poll: |c| {
                if c.sim.game.map == MapId::Town {
                    c.mem.want_mask = 0;
                    return ok(format!("Toque em “Fechar (Esc)” fechou a loja; saiu para a Vila em {}", pos(&c.sim.game)));
                }
                if c.t < 0.7 {
                    return None;
                }
                if c.sim.game.active_shop != 0 {
                    return fail("loja não fechou");
                }
                if c.through(7.6, 2) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 10.0,
        },
        JStep {
            name: "14_town_to_mountain",
            enter: |c| c.teleport(TOWN_W as f32 - 2.5, 15.5),
            poll: |c| {
                if c.sim.game.map == MapId::Mountain {
                    c.mem.want_mask = 0;
                    return ok(format!("Borda leste da Vila levou à Montanha em {}", pos(&c.sim.game)));
                }
                if c.hold(8) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 8.0,
        },
        JStep {
            name: "15_cave_into_mine",
            enter: |c| c.teleport(24.5, 12.5),
            poll: |c| {
                let g = &c.sim.game;
                if g.map == MapId::Mine {
                    c.mem.want_mask = 0;
                    return if g.mine_floor == 1 { ok(format!("Entrada da caverna levou ao andar 1 ({})", pos(g))) } else { fail(format!("andar {}", g.mine_floor)) };
                }
                if c.hold(8) {
                    return fail(format!("travado em {}", pos(&c.sim.game)));
                }
                None
            },
            timeout: 8.0,
        },
        JStep {
            name: "16_break_rock_by_tapping",
            enter: |c| {
                let pick = c.slot_of(ITEM_PICKAXE).unwrap_or(3);
                c.tap(Action::SelectSlot(pick));
                c.mem.broken = c.sim.game.mine_broken;
                reset(c);
            },
            poll: |c| {
                if c.mem.stage == 0 && c.t > 0.6 {
                    // Walk next to the nearest rock first.
                    let g = &c.sim.game;
                    let (ptx, pty) = ((g.px as i32) >> 4, (g.py as i32) >> 4);
                    let rock = (1..25).flat_map(|y| (1..35).map(move |x| (x, y))).filter(|&(x, y)| (43..=46).contains(&g.get_tile(MapId::Mine, x, y))).min_by_key(|&(x, y)| (x - ptx).abs() + (y - pty).abs());
                    let Some(rock) = rock else { return fail("nenhuma rocha no andar") };
                    c.mem.tile = Some(rock);
                    c.mem.stage = 1;
                    c.mem.stage_t = c.t;
                }
                if c.mem.stage == 1 {
                    let rock = c.mem.tile.unwrap();
                    if c.sim.game.click_target(rock.0, rock.1).is_some() {
                        c.mem.want_mask = 0;
                        c.mem.stage = 2;
                        c.mem.stage_t = c.t;
                    } else {
                        let g = &c.sim.game;
                        let (ptx, pty) = ((g.px as i32) >> 4, (g.py as i32) >> 4);
                        let mask = if (rock.0 - ptx).abs() > 1 { if rock.0 > ptx { 8 } else { 4 } } else if rock.1 > pty { 2 } else { 1 };
                        if c.hold(mask) {
                            return fail(format!("não alcançou a rocha {rock:?} a partir de {}", pos(&c.sim.game)));
                        }
                    }
                    return None;
                }
                if (2..8).contains(&c.mem.stage) && c.t - c.mem.stage_t > 0.45 {
                    if c.sim.game.mine_broken > c.mem.broken {
                        return ok(format!("Picareta selecionada na hotbar; tocar a rocha {:?} na tela quebrou-a ({} → {} rochas)", c.mem.tile.unwrap(), c.mem.broken, c.sim.game.mine_broken));
                    }
                    let rock = c.mem.tile.unwrap();
                    c.tap_tile(rock);
                    c.mem.stage += 1;
                    c.mem.stage_t = c.t;
                }
                if c.mem.stage >= 8 && c.t - c.mem.stage_t > 0.6 {
                    return if c.sim.game.mine_broken > c.mem.broken { ok("rocha quebrada") } else { fail(format!("6 toques não quebraram a rocha {:?}", c.mem.tile)) };
                }
                None
            },
            timeout: 14.0,
        },
        JStep {
            name: "17_elevator_back_to_mountain",
            enter: |c| c.tap(Action::TogglePanel(Panel::MineLift)),
            poll: |c| {
                if c.after(0, 0.8) {
                    if c.ui.panel != Some(Panel::MineLift) {
                        return fail("toque em “Mina G” não abriu o elevador");
                    }
                    c.tap(Action::MineTravel(0));
                }
                if c.after(1, 1.4) {
                    return if c.sim.game.map == MapId::Mountain && c.ui.panel.is_none() {
                        ok(format!("Toque em “Voltar à Montanha da Mina” → {}", pos(&c.sim.game)))
                    } else {
                        fail(format!("mapa {}, painel {:?}", c.sim.game.map.name(), c.ui.panel))
                    };
                }
                None
            },
            timeout: 5.0,
        },
        JStep {
            name: "18_save_button",
            enter: |c| c.tap(Action::SaveNow),
            poll: |c| {
                if c.t < 0.9 {
                    return None;
                }
                let g = &c.sim.game;
                c.mem.day = g.day;
                c.mem.gold = g.gold;
                match c.store.load(&c.mem.profile_id.clone()) {
                    Ok(Some(d)) if d.map == MapId::Mountain && d.day == g.day && d.gold == g.gold && d.mine_broken == g.mine_broken => ok(format!("Toque em “Salvar” gravou mapa {}, dia {}, ouro {}", d.map.name(), d.day, d.gold)),
                    Ok(Some(d)) => fail(format!("em disco: mapa {}, dia {}, ouro {}", d.map.name(), d.day, d.gold)),
                    other => fail(format!("falha ao ler: {:?}", other.err())),
                }
            },
            timeout: 3.0,
        },
        JStep {
            name: "19_escape_pause_to_title",
            enter: |c| c.key(KeyCode::Escape, Key::Escape),
            poll: |c| {
                if c.after(0, 0.7) {
                    if c.ui.screen != Screen::Paused {
                        return fail(format!("Esc não pausou (tela {:?})", c.ui.screen));
                    }
                    c.tap(Action::ToMenu);
                }
                if c.after(1, 0.9) {
                    return if c.ui.screen == Screen::MainMenu && c.menu.page == MenuPage::Title { ok("Esc abriu a pausa; “Sair para o menu principal” salvou e voltou ao título") } else { fail(format!("tela {:?}", c.ui.screen)) };
                }
                None
            },
            timeout: 4.0,
        },
        JStep {
            name: "20_continue_from_disk",
            enter: |c| {
                // Re-open the folder from scratch: the slot index and save must come from disk.
                *c.store = c.reopened();
                c.sim.game = Game::new();
                c.sim.epoch += 1;
                c.mem.notes.push("SaveStore reaberto do disco e Game zerado antes de continuar".into());
            },
            poll: |c| {
                if c.after(0, 0.6) {
                    c.tap(Action::Continue);
                }
                if c.after(1, 1.4) {
                    let g = &c.sim.game;
                    let farm_ok = c.mem.tile.is_some() && g.farm_plots.iter().any(|p| p.tilled && p.has_crop);
                    return if c.ui.screen == Screen::Playing && g.map == MapId::Mountain && g.day == c.mem.day && g.gold == c.mem.gold && farm_ok {
                        ok(format!("Toque em “Continuar” restaurou Montanha, dia {}, ouro {} e a plantação", g.day, g.gold))
                    } else {
                        fail(format!("tela {:?}, mapa {}, dia {}, ouro {}, plantação {farm_ok}", c.ui.screen, g.map.name(), g.day, g.gold))
                    };
                }
                None
            },
            timeout: 5.0,
        },
        JStep {
            name: "21_delete_asks_and_cancel_keeps",
            enter: |c| c.key(KeyCode::Escape, Key::Escape),
            poll: |c| {
                if c.after(0, 0.6) {
                    c.tap(Action::ToMenu);
                }
                if c.after(1, 0.7) {
                    c.tap(Action::OpenSlots { load: true });
                }
                if c.after(2, 0.7) {
                    c.tap(Action::AskDelete(c.mem.profile_id.clone()));
                }
                if c.after(3, 0.7) {
                    if c.ui.confirm.is_none() {
                        return fail("toque em “Apagar save” não pediu confirmação");
                    }
                    c.tap(Action::ConfirmNo);
                }
                if c.after(4, 0.8) {
                    let still = c.store.slots()[0].is_some() && c.reopened().load(&c.mem.profile_id).ok().flatten().is_some();
                    return if c.ui.confirm.is_none() && still { ok("“Apagar save” pediu confirmação; “Cancelar” manteve o save em disco") } else { fail("save sumiu após cancelar") };
                }
                None
            },
            timeout: 6.0,
        },
        JStep {
            name: "22_delete_confirmed",
            enter: |c| c.tap(Action::AskDelete(c.mem.profile_id.clone())),
            poll: |c| {
                if c.after(0, 0.7) {
                    if c.ui.confirm.is_none() {
                        return fail("confirmação não apareceu");
                    }
                    c.tap(Action::ConfirmYes);
                }
                if c.after(1, 1.0) {
                    let reopened = c.reopened();
                    let gone = c.store.slots()[0].is_none() && reopened.slots().iter().all(|s| s.is_none()) && !matches!(reopened.load(&c.mem.profile_id), Ok(Some(_)));
                    return if gone { ok("“Sim, apagar” removeu o save do índice e do disco (confirmado reabrindo a pasta)") } else { fail("save ainda presente") };
                }
                None
            },
            timeout: 4.0,
        },
    ]
}

/// Bevy key codes for the movement bits.
const MOVE_KEYS: [(u8, KeyCode, &str); 4] = [(1, KeyCode::KeyW, "w"), (2, KeyCode::KeyS, "s"), (4, KeyCode::KeyA, "a"), (8, KeyCode::KeyD, "d")];

#[allow(clippy::too_many_arguments)]
pub fn drive_journey(
    mut commands: Commands,
    mut journey: ResMut<Journey>,
    mut sim: ResMut<SimResource>,
    mut ui: ResMut<UiState>,
    mut menu: ResMut<MenuState>,
    mut store: ResMut<SaveStore>,
    hover: Res<Hover>,
    time: Res<Time<Real>>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    buttons: Query<(&UiButton, &UiGlobalTransform, &InheritedVisibility)>,
    mut touch_out: MessageWriter<TouchInput>,
    mut key_out: MessageWriter<KeyboardInput>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(dir) = journey.dir.clone() else { return };
    let Ok((window_entity, window)) = windows.single() else { return };
    let now = Instant::now();
    let j = &mut *journey;

    // Read the reticle on the frame the previous tap was processed, then lift the finger.
    if j.touch_down {
        if j.mem.reticle_at_tap.is_none() {
            j.mem.reticle_at_tap = hover.tile;
        }
        touch_out.write(TouchInput { phase: TouchPhase::Ended, position: Vec2::ZERO, window: window_entity, force: None, id: j.touch_id });
        j.touch_down = false;
    }

    if let Some(at) = j.exit_at {
        if now >= at {
            let failed = j.results.iter().any(|r| !r.1);
            exit.write(if failed { AppExit::from_code(1) } else { AppExit::Success });
            j.dir = None;
        }
        return;
    }
    if j.index >= j.steps.len() {
        write_report(j, &dir);
        j.exit_at = Some(now + std::time::Duration::from_millis(1500));
        return;
    }

    let elapsed = j.started.map(|s| now.duration_since(s).as_secs_f32()).unwrap_or(0.0);
    let mut cx = Ctx { sim: &mut sim, ui: &mut ui, menu: &mut menu, store: &mut store, mem: &mut j.mem, dir: &dir, dt: time.delta_secs(), t: elapsed };
    let mut outcome = None;
    if !j.entered {
        cx.mem.stage = 0;
        cx.mem.stage_t = 0.0;
        cx.mem.tap_error = None;
        (j.steps[j.index].enter)(&mut cx);
        j.entered = true;
        j.started = Some(now);
    } else {
        outcome = (j.steps[j.index].poll)(&mut cx);
        if outcome.is_none() {
            if let Some(e) = cx.mem.tap_error.take() {
                outcome = Some(Err(e));
            } else if elapsed > j.steps[j.index].timeout {
                outcome = Some(Err(format!("tempo esgotado ({:.0} s) em {}", j.steps[j.index].timeout, pos(&cx.sim.game))));
            }
        }
    }

    // Movement keys: press/release only what changed (like a player holding keys).
    let want = if outcome.is_some() { 0 } else { j.mem.want_mask };
    for (bit, code, ch) in MOVE_KEYS {
        let (had, has) = (j.held_mask & bit != 0, want & bit != 0);
        if had != has {
            key_out.write(KeyboardInput { key_code: code, logical_key: Key::Character(ch.into()), state: if has { ButtonState::Pressed } else { ButtonState::Released }, text: None, repeat: false, window: window_entity });
        }
    }
    j.held_mask = want;

    // One-shot keys and typed text: press and release.
    for (code, key, text) in j.mem.keys.drain(..) {
        key_out.write(KeyboardInput { key_code: code, logical_key: key.clone(), state: ButtonState::Pressed, text: text.map(Into::into), repeat: false, window: window_entity });
        key_out.write(KeyboardInput { key_code: code, logical_key: key, state: ButtonState::Released, text: None, repeat: false, window: window_entity });
    }

    // Taps: put a finger on the target's on-screen position (logical pixels).
    if let Some(tap) = j.mem.tap.take() {
        let scale = window.scale_factor();
        let point = match &tap {
            Tap::Button(action) => buttons
                .iter()
                .filter(|(b, _, vis)| vis.get() && b.enabled && &b.action == action)
                .max_by_key(|(b, _, _)| b.layer)
                .map(|(_, tf, _)| tf.translation / scale)
                .ok_or_else(|| format!("botão {action:?} não está visível na tela")),
            Tap::Tile(x, y) => cam_q
                .single()
                .ok()
                .and_then(|(cam, cam_tf)| cam.world_to_viewport(cam_tf, sim_to_world(*x as f32 * 16.0 + 8.0, *y as f32 * 16.0 + 8.0)).ok())
                .ok_or_else(|| format!("tile ({x}, {y}) fora da tela")),
        };
        match point {
            Ok(p) => {
                j.touch_id += 1;
                touch_out.write(TouchInput { phase: TouchPhase::Started, position: p, window: window_entity, force: None, id: j.touch_id });
                j.touch_down = true;
                if let Tap::Tile(..) = tap {
                    j.mem.reticle_at_tap = None;
                }
            }
            Err(e) => j.mem.tap_error = Some(e),
        }
    }

    let Some(result) = outcome else { return };
    let notes = std::mem::take(&mut j.mem.notes);
    let (passed, mut detail) = match result {
        Ok(d) => (true, d),
        Err(d) => (false, d),
    };
    if !notes.is_empty() {
        detail.push_str(&format!(" [{}]", notes.join("; ")));
    }
    let name = j.steps[j.index].name;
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
    let json = format!(
        "{{\n\"passed\":{passed},\n\"total\":{},\n\"input\":\"taps (TouchInput) on button centres and on-screen tiles, injected key presses (KeyboardInput); the OS mouse pointer is never moved\",\n\"save_dir\":\"{}\",\n\"steps\":[\n{}\n]\n}}\n",
        journey.results.len(),
        esc(&dir.join("saves").display().to_string()),
        steps.join(",\n")
    );
    info!("journey finished: {passed}/{} PASS", journey.results.len());
    #[cfg(not(target_arch = "wasm32"))]
    let _ = std::fs::write(dir.join("journey.json"), json);
    #[cfg(target_arch = "wasm32")]
    let _ = json;
}
