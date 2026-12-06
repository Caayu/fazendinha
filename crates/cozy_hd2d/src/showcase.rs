//! Estado de vitrine, tour roteirizado de capturas de tela e benchmark de tempo de quadro.
//!
//! É ferramental de evidência e medição do app HD-2D (`crates/cozy_hd2d`), não regra de jogo.
//! Os modos são escolhidos pela linha de comando (`main.rs`, `parse_launch_args`):
//!
//! * `--showcase` (ou `?showcase=1` no navegador) começa direto numa fazenda curada (todos os
//!   estágios de cultura, animais) sem tocar nos saves: `create_showcase_game`.
//! * `--capture <dir>` (ou `--capture-showcase <dir>`) visita cada mapa, bioma da mina, estação,
//!   hora do dia e tela de UI do jogo real e salva um PNG por passo, `<dir>/<passo>.png` (só no
//!   desktop): `capture_steps`.
//! * `--benchmark <arquivo.json>` percorre cenas representativas e registra **todos** os tempos
//!   de quadro depois de um período de assentamento (nenhum valor extremo é descartado), além
//!   dos tempos de construção de cena e das travadas nas trocas: `benchmark_steps`. Desliga o
//!   vsync; `--bench-seconds` define a duração de cada cena (padrão 8 s). No navegador,
//!   `?bench=1` roda o mesmo benchmark e expõe o JSON à página (`BENCH_JSON`,
//!   `hd2d_bench_json`).
//! * `--soak-seconds <s>` junto com o benchmark pula as cenas e só troca mapas e andares da mina
//!   por `s` segundos, com sondas de vazamento a cada 30 s (`soak_probe`).
//!
//! A automação sempre usa espaços de save em memória (`automation_store`): os saves do jogador
//! nunca são tocados.
//!
//! **Onde entra no schedule.** `soak_probe` e `drive_automation` rodam no último grupo da cadeia
//! serial de `Update` (`main.rs`), depois de HUD e telas sobrepostas e antes da jornada e do
//! gravador, então veem o quadro já montado. O recurso `Automation` guarda a máquina de fases.
//! `warmup.rs` reaproveita `step`, `apply_step` e `create_showcase_game` para visitar as cenas no
//! pré-aquecimento de shaders.
//!
//! Ordem sugerida de leitura: `create_showcase_game`, `Step` e `capture_steps`,
//! `Automation`, `apply_step`, `drive_automation` (a máquina de fases), `result_json`, `finish`.

use std::path::PathBuf;

use bevy::{app::AppExit, platform::time::Instant, prelude::*};
use fazendinha_wasm::{
    npcs::get_dialogue,
    types::{
        Animal, AnimalKind, CropKind, FarmPlot, FishingMode, InvSlot, MapId, Season, Weather,
        HOTBAR_SIZE, ITEM_AXE, ITEM_FISHING_ROD, ITEM_HOE, ITEM_PICKAXE, ITEM_SCYTHE,
        ITEM_SEED_BASE, ITEM_WATERING_CAN, TILE,
    },
    world::{Game, FARM_W},
};

use crate::{
    actors::MainCamera,
    materials::{TerrainMaterial, WaterMaterial, WindMaterial, XrayMaterial},
    persistence::SaveStore,
    scene::SceneCache,
    sim::{Panel, Screen, SimResource, UiState},
    ui::{
        screens::{MenuPage, MenuState},
        stats_of, FrameTelemetry,
    },
};

/// Uma fazenda curada usada por `--showcase`, pelas capturas, pelos benchmarks e pelo gravador
/// de vídeos (nunca pelo jogo normal).
///
/// Parte de `Game::new()` e ajusta: fazenda às 09:30 (570 min), jogador no tile (9,5; 10,2)
/// olhando para baixo, 2400 de ouro; a hotbar com as cinco ferramentas, quatro sementes e a vara
/// (espaços 0 enxada, 1 regador, 2–5 sementes de nabo, morango, girassol e tomate, 6 foice,
/// 7 machado, 8 picareta, 9 vara); na mochila, ids crus 50 ovo, 52 leite, 30 nabo, 31 batata,
/// 60 madeira, 61 pedra, 62 minério e 80 buquê. Limpa os canteiros de grama da região x 4..=18,
/// y 8..=13 e planta 18 canteiros com todos os estágios (alguns maduros, alguns regados).
/// Acrescenta três animais (ovelha, galinha, vaca) se houver menos de 4, dá amizade a dois
/// moradores, XP e pontos de habilidade, duas receitas, mina até o andar 35 e esvazia o resumo
/// da manhã.
#[allow(clippy::type_complexity)]
pub fn create_showcase_game() -> Game {
    let mut game = Game::new();
    game.map = MapId::Farm;
    game.minutes = 570.0;
    game.px = 9.5 * TILE as f32;
    game.py = 10.2 * TILE as f32;
    game.pdir = 0;
    game.gold = 2_400;
    let starter_bar: [(u16, u16); HOTBAR_SIZE] = [
        (ITEM_HOE, 1),
        (ITEM_WATERING_CAN, 1),
        (ITEM_SEED_BASE + CropKind::Turnip as u16, 20),
        (ITEM_SEED_BASE + CropKind::Strawberry as u16, 15),
        (ITEM_SEED_BASE + CropKind::Sunflower as u16, 15),
        (ITEM_SEED_BASE + CropKind::Tomato as u16, 15),
        (ITEM_SCYTHE, 1),
        (ITEM_AXE, 1),
        (ITEM_PICKAXE, 1),
        (ITEM_FISHING_ROD, 1),
    ];
    for (i, (item, count)) in starter_bar.into_iter().enumerate() {
        game.inv[i] = InvSlot { item, count };
    }
    // Mochila (depois da hotbar): (id do item, quantidade).
    for (i, (item, count)) in [
        (50u16, 6u16),
        (52, 3),
        (30, 8),
        (31, 5),
        (60, 24),
        (61, 18),
        (62, 6),
        (80, 1),
    ]
    .into_iter()
    .enumerate()
    {
        game.inv[HOTBAR_SIZE + i] = InvSlot { item, count };
    }
    game.selected_slot = 0;
    game.water_charges = game.max_water;
    for y in 8..=13 {
        for x in 4..=18 {
            if game.get_tile(MapId::Farm, x as i32, y as i32) == 0 {
                game.farm_plots[y * FARM_W + x] = FarmPlot::default();
            }
        }
    }
    // (x, y, cultura: (espécie, dias crescidos, pronta), regado).
    let beds: &[(usize, usize, Option<(CropKind, u8, bool)>, bool)] = &[
        (11, 9, Some((CropKind::Strawberry, 5, true)), true),
        (12, 9, Some((CropKind::Strawberry, 5, true)), true),
        (13, 9, Some((CropKind::Strawberry, 3, false)), true),
        (14, 9, Some((CropKind::Turnip, 4, true)), true),
        (15, 9, Some((CropKind::Turnip, 4, true)), true),
        (16, 9, Some((CropKind::Turnip, 2, false)), true),
        (11, 10, Some((CropKind::Sunflower, 4, true)), true),
        (12, 10, Some((CropKind::Sunflower, 3, false)), true),
        (13, 10, Some((CropKind::Tomato, 6, true)), true),
        (14, 10, Some((CropKind::Tomato, 3, false)), false),
        (15, 10, Some((CropKind::Carrot, 2, false)), false),
        (16, 10, Some((CropKind::Carrot, 0, false)), false),
        (11, 11, Some((CropKind::Corn, 4, false)), true),
        (12, 11, Some((CropKind::Corn, 1, false)), true),
        (13, 11, None, true),
        (14, 11, None, true),
        (15, 11, None, false),
        (16, 11, None, false),
    ];
    for &(x, y, crop, watered) in beds {
        let mut plot = FarmPlot {
            tilled: true,
            watered,
            ..Default::default()
        };
        if let Some((kind, days, ready)) = crop {
            plot.has_crop = true;
            plot.crop = kind as u8;
            plot.days_grown = days;
            plot.harvest_ready = ready;
        }
        game.farm_plots[y * FARM_W + x] = plot;
    }
    let needs_animals = game.animals.len() < 4;
    // Acrescenta um animal com o canto superior esquerdo em `(x, y)` tiles, alimentado hoje,
    // com produto pronto (exceto galinhas) e 180 de afeição.
    let mut add = |kind: AnimalKind, name: &'static str, x: f32, y: f32, dir: u8| {
        game.animals.push(Animal {
            kind,
            name,
            map: MapId::Farm,
            x: x * 16.0,
            y: y * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir,
            move_timer: 1.5,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: kind != AnimalKind::Chicken,
            wool_days: 0,
            affection: 180,
            emote_timer: 0.0,
            emote_kind: 0,
        });
    };
    if needs_animals {
        add(AnimalKind::Sheep, "Nuvem", 33.5, 9.5, 0);
        add(AnimalKind::Chicken, "Pipoca", 35.5, 10.5, 3);
        add(AnimalKind::Cow, "Mimosa", 30.5, 11.0, 2);
    }
    game.npcs[0].points = 420;
    game.npcs[1].points = 260;
    game.skill_xp = [180, 60, 20, 90];
    game.skill_points = 2;
    game.recipe_unlocks = 0b11;
    game.mine_deepest = 35;
    game.morning_summary.clear();
    game
}

/// Tela ou painel aberto por cima do mundo num passo da automação.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overlay {
    /// Só o mundo (e o HUD, se o passo o mostra).
    None,
    /// Menu principal na página de título.
    Title,
    /// Menu principal na lista de espaços de save (modo carregar).
    Slots,
    /// Tela de pausa.
    Pause,
    /// Um painel do HUD (mochila, habilidades, decoração, atlas...).
    Panel(Panel),
    /// Uma loja: 1 armazém, 2 rancho, 3 ferreiro, 4 taverna (`Game::active_shop`).
    Shop(u8),
    /// Diálogo com o morador deste índice de `Game::npcs`.
    Dialogue(usize),
    /// Resumo da manhã (dorme na hora para gerá-lo).
    Morning,
    /// Cozinha aberta.
    Kitchen,
    /// Minijogo de pesca com um estado montado à mão.
    Fishing,
}

/// Um passo do tour de capturas ou do benchmark: onde, quando e o que mostrar.
#[derive(Clone, Debug)]
pub struct Step {
    /// Nome do arquivo (`<nome>.png`) ou da cena no JSON do benchmark.
    pub name: &'static str,
    /// Mapa do passo (`Mine` quando `mine_floor > 0`).
    pub map: MapId,
    /// Posição do jogador em tiles (fracionários); ignorada na mina, onde
    /// `Game::enter_mine_floor` posiciona o jogador.
    pub tile: (f32, f32),
    /// Direção do jogador: 0 baixo, 1 cima, 2 esquerda, 3 direita.
    pub dir: u8,
    /// Hora do jogo em minutos desde a meia-noite (360 = 06:00, 1260 = 21:00).
    pub minutes: f32,
    /// Estação.
    pub season: Season,
    /// Clima.
    pub weather: Weather,
    /// Andar da mina (1..=100); 0 = fora da mina.
    pub mine_floor: u16,
    /// Tela ou painel por cima.
    pub overlay: Overlay,
    /// Altura visível da câmera, em unidades de mundo (tiles); 13,5 é o padrão, menor aproxima.
    pub zoom: f32,
    /// Mostra o HUD.
    pub hud: bool,
    /// Anda para a esquerda e para a direita durante a gravação (benchmark).
    pub walk: bool,
    /// Ação congelada do jogador para closes: (item na mão, progresso da animação 0..1).
    pub action: Option<(u16, f32)>,
    /// Linha de pesca montada: boia neste tile (modo `WaitingBite`, esperando a mordida).
    pub bobber: Option<(f32, f32)>,
}

/// Cria um passo com os valores padrão: primavera, sol, olhando para baixo, zoom 13,5, HUD,
/// sem tela por cima, sem andar e sem pose.
///
/// `tile` em tiles; `minutes` em minutos de jogo. Os métodos de `Step` ajustam o resto no estilo
/// *builder* (cada um consome e devolve o passo).
pub(crate) fn step(name: &'static str, map: MapId, tile: (f32, f32), minutes: f32) -> Step {
    Step {
        name,
        map,
        tile,
        dir: 0,
        minutes,
        season: Season::Primavera,
        weather: Weather::Sunny,
        mine_floor: 0,
        overlay: Overlay::None,
        zoom: 13.5,
        hud: true,
        walk: false,
        action: None,
        bobber: None,
    }
}

impl Step {
    /// Troca a estação.
    pub(crate) fn season(mut self, s: Season) -> Self {
        self.season = s;
        self
    }
    /// Troca o clima.
    pub(crate) fn weather(mut self, w: Weather) -> Self {
        self.weather = w;
        self
    }
    /// Abre uma tela ou painel por cima.
    pub(crate) fn overlay(mut self, o: Overlay) -> Self {
        self.overlay = o;
        self
    }
    /// Vai para o andar `floor` da mina (e põe o mapa em `Mine`).
    pub(crate) fn mine(mut self, floor: u16) -> Self {
        self.mine_floor = floor;
        self.map = MapId::Mine;
        self
    }
    /// Troca o zoom (altura visível da câmera em tiles).
    pub(crate) fn zoom(mut self, z: f32) -> Self {
        self.zoom = z;
        self
    }
    /// Esconde o HUD.
    fn no_hud(mut self) -> Self {
        self.hud = false;
        self
    }
    /// Troca a direção do jogador (0 baixo, 1 cima, 2 esquerda, 3 direita).
    pub(crate) fn dir(mut self, d: u8) -> Self {
        self.dir = d;
        self
    }
    /// Faz o jogador andar durante a medição (benchmark).
    fn walk(mut self) -> Self {
        self.walk = true;
        self
    }
    /// Congela uma pose de ação: `item` na mão (0 = colheita) e `progress` 0..1 do clipe.
    fn act(mut self, item: u16, progress: f32) -> Self {
        self.action = Some((item, progress));
        self
    }
    /// Monta uma linha de pesca com a boia no tile `(tx, ty)`.
    fn bobber(mut self, tx: f32, ty: f32) -> Self {
        self.bobber = Some((tx, ty));
        self
    }
}

/// Os passos do tour de capturas (`--capture`), um PNG por passo.
///
/// Cobre título e espaços de save, a fazenda em várias horas (375 = 06:15, 570 = 09:30,
/// 750 = 12:30, 1065 = 17:45, 1260 = 21:00), chuva e as quatro estações, a vila, todos os
/// interiores, a montanha, os quatro biomas da mina (andares 1, 30, 60, 90), todas as telas de
/// UI, uma vista afastada e closes da arte (fazendeiro, ferramentas no meio do golpe, pesca,
/// animais, moradores, colheita). O teste `capture_tour_covers_every_map_and_biome` fixa a
/// cobertura.
pub fn capture_steps() -> Vec<Step> {
    use MapId::*;
    vec![
        step("00_title_screen", Farm, (11.0, 10.5), 570.0).overlay(Overlay::Title),
        step("01_slots_screen", Farm, (11.0, 10.5), 570.0).overlay(Overlay::Slots),
        step("02_farm_morning_hud", Farm, (12.5, 12.4), 570.0),
        step("03_farm_dawn", Farm, (10.5, 8.6), 375.0).no_hud(),
        step("04_farm_noon_pasture", Farm, (31.5, 10.0), 750.0).no_hud(),
        step("05_farm_sunset", Farm, (10.5, 8.6), 1065.0)
            .no_hud()
            .dir(3),
        step("06_farm_night", Farm, (10.5, 8.8), 1260.0).no_hud(),
        step("07_farm_rain", Farm, (12.5, 12.0), 660.0)
            .weather(Weather::Rainy)
            .no_hud(),
        step("08_farm_summer", Farm, (12.5, 12.0), 720.0)
            .season(Season::Verao)
            .no_hud(),
        step("09_farm_autumn", Farm, (12.5, 12.0), 720.0)
            .season(Season::Outono)
            .no_hud(),
        step("10_farm_winter", Farm, (12.5, 12.0), 720.0)
            .season(Season::Inverno)
            .no_hud(),
        step("11_farm_pond", Farm, (9.2, 24.8), 630.0)
            .no_hud()
            .dir(2),
        step("12_town_noon", Town, (20.5, 16.5), 720.0),
        step("13_town_shops_north", Town, (11.0, 11.0), 640.0).no_hud(),
        step("14_town_river_bridge", Town, (37.5, 16.0), 820.0).no_hud(),
        step("15_town_south_tavern", Town, (30.5, 27.2), 900.0).no_hud(),
        step("16_town_night", Town, (21.0, 16.0), 1250.0).no_hud(),
        step("17_town_autumn", Town, (21.0, 16.0), 740.0)
            .season(Season::Outono)
            .no_hud(),
        step("18_town_winter", Town, (21.0, 16.0), 740.0)
            .season(Season::Inverno)
            .no_hud(),
        step("19_farmhouse_day", Farmhouse, (8.0, 8.5), 600.0).dir(1),
        step("20_farmhouse_night", Farmhouse, (8.0, 8.5), 1260.0)
            .no_hud()
            .dir(1),
        step("21_general_store", GeneralStore, (8.0, 7.5), 640.0).dir(1),
        step("22_ranch_shop", RanchShop, (8.0, 7.5), 640.0)
            .dir(1)
            .no_hud(),
        step("23_blacksmith", Blacksmith, (8.0, 7.5), 640.0)
            .dir(1)
            .no_hud(),
        step("24_tavern", Tavern, (8.0, 7.5), 1150.0)
            .dir(1)
            .no_hud(),
        step("25_barn", Barn, (8.0, 8.0), 640.0).dir(1).no_hud(),
        step("26_coop", Coop, (8.0, 8.0), 640.0).dir(1).no_hud(),
        step("27_mountain_day", Mountain, (18.0, 13.0), 700.0),
        step("28_mountain_cave", Mountain, (25.5, 12.8), 940.0)
            .no_hud()
            .dir(3),
        step("29_mountain_spring", Mountain, (6.0, 18.0), 600.0).no_hud(),
        step("30_mountain_winter", Mountain, (18.0, 13.0), 700.0)
            .season(Season::Inverno)
            .no_hud(),
        step("31_mine_floor_1_moss", Mine, (0.0, 0.0), 700.0).mine(1),
        step("32_mine_floor_30_amber", Mine, (0.0, 0.0), 700.0)
            .mine(30)
            .no_hud(),
        step("33_mine_floor_60_blue", Mine, (0.0, 0.0), 700.0)
            .mine(60)
            .no_hud(),
        step("34_mine_floor_90_heart", Mine, (0.0, 0.0), 700.0)
            .mine(90)
            .no_hud(),
        step("35_ui_bag", Farm, (12.5, 12.4), 600.0).overlay(Overlay::Panel(Panel::Bag)),
        step("36_ui_skills", Farm, (12.5, 12.4), 600.0).overlay(Overlay::Panel(Panel::Skills)),
        step("37_ui_decor", Farm, (12.5, 12.4), 600.0).overlay(Overlay::Panel(Panel::Decor)),
        step("38_ui_kitchen", Farmhouse, (8.0, 8.5), 600.0).overlay(Overlay::Kitchen),
        step("39_ui_residents", Town, (20.5, 16.5), 600.0)
            .overlay(Overlay::Panel(Panel::Residents)),
        step("40_ui_atlas", Town, (20.5, 16.5), 600.0).overlay(Overlay::Panel(Panel::Atlas)),
        step("41_ui_mine_lift", Mountain, (25.5, 12.8), 600.0)
            .overlay(Overlay::Panel(Panel::MineLift)),
        step("42_ui_shop_general", GeneralStore, (8.0, 7.5), 600.0).overlay(Overlay::Shop(1)),
        step("43_ui_shop_ranch", RanchShop, (8.0, 7.5), 600.0).overlay(Overlay::Shop(2)),
        step("44_ui_shop_blacksmith", Blacksmith, (8.0, 7.5), 600.0).overlay(Overlay::Shop(3)),
        step("45_ui_shop_tavern", Tavern, (8.0, 7.5), 600.0).overlay(Overlay::Shop(4)),
        step("46_ui_dialogue", Town, (20.5, 16.5), 600.0).overlay(Overlay::Dialogue(0)),
        step("47_ui_morning", Farmhouse, (8.0, 8.5), 400.0).overlay(Overlay::Morning),
        step("48_ui_pause", Farm, (12.5, 12.4), 600.0).overlay(Overlay::Pause),
        step("49_ui_fishing", Farm, (9.2, 24.8), 600.0)
            .overlay(Overlay::Fishing)
            .dir(2),
        step("50_zoomed_out_farm", Farm, (20.0, 14.0), 720.0)
            .zoom(19.0)
            .no_hud(),
        // Closes para a revisão de arte: o fazendeiro, ferramentas no meio do golpe, pesca,
        // animais, moradores.
        step("51_closeup_farmer_front", Farm, (12.5, 12.3), 600.0)
            .zoom(7.0)
            .no_hud(),
        step("52_closeup_farmer_side", Farm, (12.5, 12.3), 600.0)
            .zoom(7.0)
            .no_hud()
            .dir(3),
        step("53_tool_hoe_strike", Farm, (12.5, 12.3), 600.0)
            .zoom(7.0)
            .no_hud()
            .dir(3)
            .act(ITEM_HOE, 0.48),
        step("54_tool_axe_windup", Farm, (12.5, 12.3), 600.0)
            .zoom(7.0)
            .no_hud()
            .dir(0)
            .act(ITEM_AXE, 0.28),
        step("55_tool_pickaxe_impact", Farm, (12.5, 12.3), 600.0)
            .zoom(7.0)
            .no_hud()
            .dir(2)
            .act(ITEM_PICKAXE, 0.48),
        step("56_tool_watering", Farm, (12.5, 12.3), 600.0)
            .zoom(7.0)
            .no_hud()
            .dir(0)
            .act(ITEM_WATERING_CAN, 0.6),
        step("57_tool_scythe_sweep", Farm, (12.5, 12.3), 600.0)
            .zoom(7.0)
            .no_hud()
            .dir(3)
            .act(ITEM_SCYTHE, 0.41),
        step("58_fishing_pond", Farm, (10.4, 25.2), 630.0)
            .zoom(7.5)
            .no_hud()
            .dir(2)
            .act(ITEM_FISHING_ROD, 1.0)
            .bobber(7.2, 25.6),
        step("59_animals_closeup", Farm, (32.0, 10.6), 640.0)
            .zoom(8.0)
            .no_hud(),
        step("60_town_villagers_closeup", Town, (21.0, 16.0), 700.0)
            .zoom(8.5)
            .no_hud(),
        step("61_harvest_pose", Farm, (12.5, 10.3), 600.0)
            .zoom(7.0)
            .no_hud()
            .dir(1)
            .act(0, 0.56),
    ]
}

/// As cenas do benchmark (`--benchmark`, `?bench=1`): dia, noite e chuva na fazenda, vila,
/// interiores, montanha, mina, vista afastada (quase todas andando) e uma loja aberta (custo da
/// UI).
pub fn benchmark_steps() -> Vec<Step> {
    use MapId::*;
    vec![
        step("farm_day_walk", Farm, (12.5, 12.4), 600.0).walk(),
        step("farm_night_walk", Farm, (12.5, 12.4), 1260.0).walk(),
        step("farm_rain", Farm, (12.5, 12.4), 660.0)
            .weather(Weather::Rainy)
            .walk(),
        step("town_day_walk", Town, (20.5, 16.5), 720.0).walk(),
        step("town_night", Town, (20.5, 16.5), 1250.0).walk(),
        step("farmhouse", Farmhouse, (8.0, 8.5), 640.0).walk(),
        step("tavern", Tavern, (8.0, 7.5), 1150.0).walk(),
        step("mountain", Mountain, (18.0, 13.0), 700.0).walk(),
        step("mine_floor_60", Mine, (0.0, 0.0), 700.0)
            .mine(60)
            .walk(),
        step("farm_zoomed_out", Farm, (20.0, 14.0), 720.0)
            .zoom(19.0)
            .walk(),
        step("ui_shop_open", GeneralStore, (8.0, 7.5), 600.0).overlay(Overlay::Shop(1)),
    ]
}

/// Fase da automação.
///
/// ```text
/// por passo:  (aplica o passo) → Settle ─┬─ captura: salva o PNG → próximo passo
///                                        └─ benchmark: Record → próximo passo
/// depois do último passo: captura → espera 1,5 s → finish;
///                         benchmark/soak → Transitions → finish (Done)
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// A cena do passo acabou de ser aplicada: espera ela assentar (construção, shaders,
    /// câmera) e mede o tempo dos quadros dessa janela separadamente.
    Settle,
    /// Benchmark: grava os tempos de quadro da cena durante `record_seconds`.
    Record,
    /// Última fase do benchmark (ou a única do soak): troca de mapa a cada 12 quadros.
    Transitions,
    /// Terminou (ou nunca começou); `drive_automation` não faz mais nada.
    Done,
}

/// Estado da automação: tour de capturas, benchmark ou soak.
///
/// Recurso criado em `main.rs` a partir das opções da linha de comando; inativo (`active =
/// false`) no jogo normal. Escrito por `drive_automation` e `soak_probe`.
#[derive(Resource)]
pub struct Automation {
    /// Pasta do tour de capturas (`--capture`); `Some` = modo captura.
    pub capture_dir: Option<PathBuf>,
    /// Arquivo JSON do benchmark (`--benchmark`). Só no desktop: o navegador entrega o
    /// benchmark à página em vez de um arquivo.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub benchmark_out: Option<PathBuf>,
    /// Passos a visitar (`capture_steps`, `benchmark_steps` ou vazio no soak).
    pub steps: Vec<Step>,
    /// Índice do passo atual em `steps`.
    pub index: usize,
    /// Fase atual.
    pub phase: Phase,
    /// Instante (relógio real) em que a fase atual começou; `None` = aplicar o próximo passo.
    pub phase_start: Option<Instant>,
    /// Quadros desde o início da fase atual.
    pub phase_frames: u32,
    /// Segundos reais de medição por cena (`--bench-seconds`) ou duração do soak.
    pub record_seconds: f32,
    /// Tempos de quadro (ms) da fase `Record` ou `Transitions` atual.
    pub samples: Vec<f32>,
    /// Um objeto JSON por cena medida (e o resumo do soak).
    pub results: Vec<String>,
    /// Tamanho de `SceneCache::build_log` no início da fase: as construções novas vêm depois.
    pub builds_seen: usize,
    /// Instante em que a automação começou (depois do pré-aquecimento).
    pub started: Option<Instant>,
    /// Há alguma automação ligada.
    pub active: bool,
    /// Resolução pedida na linha de comando (pixels físicos), registrada no JSON.
    pub resolution: (u32, u32),
    /// Fim da espera depois da última captura (para o PNG chegar ao disco).
    pub drain_until: Option<Instant>,
    /// Tamanho físico da superfície da janela de fato renderizada (não só o pedido).
    pub surface: (u32, u32),
    /// Tempos de quadro (ms) da janela de assentamento que segue cada troca de cena (a própria
    /// travada da troca).
    pub settle: Vec<f32>,
    /// Teste de vazamento (`--soak-seconds`): pula as cenas e só cicla mapas e andares da mina.
    pub soak: bool,
    /// Sondas de vazamento do soak (objetos JSON): entidades e assets de cena contados a cada
    /// 30 s.
    pub probes: Vec<String>,
    /// Instante (segundos de `Time<Real>`) da próxima sonda.
    next_probe: f32,
}

impl Automation {
    /// Cria o estado a partir das opções da linha de comando.
    ///
    /// Ativo se houver captura, benchmark em arquivo ou benchmark no navegador. Soak só quando
    /// ativo, sem captura e com `soak_seconds`; nesse caso `record_seconds` vira a duração do
    /// soak. Passos: captura → `capture_steps`; benchmark (não soak) → `benchmark_steps`; senão
    /// nenhum.
    pub fn new(
        capture_dir: Option<PathBuf>,
        benchmark_out: Option<PathBuf>,
        browser_bench: bool,
        record_seconds: f32,
        resolution: (u32, u32),
        soak_seconds: Option<f32>,
    ) -> Self {
        let active = capture_dir.is_some() || benchmark_out.is_some() || browser_bench;
        let soak = active && capture_dir.is_none() && soak_seconds.is_some();
        let record_seconds = if soak {
            soak_seconds.unwrap_or(record_seconds)
        } else {
            record_seconds
        };
        let steps = if capture_dir.is_some() {
            capture_steps()
        } else if active && !soak {
            benchmark_steps()
        } else {
            Vec::new()
        };
        Self {
            capture_dir,
            benchmark_out,
            steps,
            index: 0,
            phase: Phase::Settle,
            phase_start: None,
            phase_frames: 0,
            record_seconds,
            samples: Vec::new(),
            results: Vec::new(),
            builds_seen: 0,
            started: None,
            active,
            resolution,
            drain_until: None,
            surface: (0, 0),
            settle: Vec::new(),
            soak,
            probes: Vec::new(),
            next_probe: 0.0,
        }
    }

    /// Se é o tour de capturas (e não o benchmark).
    fn capturing(&self) -> bool {
        self.capture_dir.is_some()
    }
}

/// O JSON mais recente do benchmark (lido pela página do navegador via `hd2d_bench_json`).
///
/// Um `static` com `Mutex` em vez de um recurso do Bevy porque a função exportada ao JavaScript
/// roda fora dos sistemas do ECS. Vazio até o benchmark terminar.
pub static BENCH_JSON: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Aplica um passo: põe o jogo, a UI, o menu e a câmera no estado que o passo descreve.
///
/// Fecha modais e a pesca, volta à tela de jogo, ajusta estação e clima, entra no andar da mina
/// ou no mapa e posição do passo, direção e hora, reposiciona os animais conforme a hora e o
/// clima, some com o aviso (*toast*), ajusta o zoom, congela o relógio e limpa a pose congelada;
/// por fim abre a tela pedida. Chamada por `drive_automation` no início de cada passo e por
/// `warmup.rs`.
pub(crate) fn apply_step(
    s: &Step,
    sim: &mut SimResource,
    ui: &mut UiState,
    menu: &mut MenuState,
    cam: &mut MainCamera,
) {
    let g = &mut sim.game;
    g.close_modals();
    g.fishing.mode = FishingMode::Idle;
    ui.panel = None;
    ui.confirm = None;
    ui.screen = Screen::Playing;
    ui.hud_visible = s.hud;
    g.season = s.season;
    g.weather = s.weather;
    if s.mine_floor > 0 {
        g.enter_mine_floor(s.mine_floor);
    } else {
        g.map = s.map;
        g.px = s.tile.0 * TILE as f32;
        g.py = s.tile.1 * TILE as f32;
    }
    g.pdir = s.dir;
    g.minutes = s.minutes;
    // Os animais ficam onde o clima e a hora deste passo os põem (no pasto de dia).
    g.sync_animal_locations();
    g.toast_timer = 0.0;
    cam.viewport_height = s.zoom;
    sim.clock_frozen = true;
    sim.pose_override = None;
    match s.overlay {
        Overlay::None => {}
        Overlay::Title => {
            ui.screen = Screen::MainMenu;
            menu.page = MenuPage::Title;
        }
        Overlay::Slots => {
            ui.screen = Screen::MainMenu;
            menu.page = MenuPage::Slots;
            menu.slots_load = true;
        }
        Overlay::Pause => ui.screen = Screen::Paused,
        Overlay::Panel(p) => ui.panel = Some(p),
        Overlay::Shop(id) => sim.game.active_shop = id,
        Overlay::Kitchen => sim.game.kitchen_open = true,
        Overlay::Dialogue(id) => {
            // A fala que o morador diria nesta estação, clima e hora.
            let g = &mut sim.game;
            let hour = (g.minutes / 60.0) as u8;
            let (text, sub) = get_dialogue(&g.npcs[id], g.season, g.weather, hour);
            g.dialogue_text = text.to_string();
            g.dialogue_sub = sub.unwrap_or("").to_string();
            g.active_dialogue_npc = id as i32;
        }
        Overlay::Morning => {
            // Dormir gera o resumo da manhã; a estação é reposta porque a virada do dia pode
            // mudá-la.
            let g = &mut sim.game;
            g.sleep_now();
            g.season = s.season;
        }
        Overlay::Fishing => {
            // Estado do minijogo montado para a captura da UI (o minijogo real precisa de uma
            // mordida). Posições de 0 a 1 ao longo da trilha.
            let f = &mut sim.game.fishing;
            f.mode = FishingMode::Reeling;
            f.fish_idx = 2;
            f.bar_pos = 0.38;
            f.bar_size = 0.28;
            f.fish_pos = 0.5;
            f.progress = 0.55;
            f.has_treasure = true;
            f.treasure_pos = 0.78;
            f.treasure_claimed = false;
        }
    }
}

/// Roda o tour de capturas ou o benchmark, um passo de cada vez.
///
/// Sistema de `Update` (penúltimo grupo da cadeia de `main.rs`). Parâmetros do Bevy: `Commands`
/// (para pedir screenshots), `ResMut` dos recursos que altera, `Res<FrameTelemetry>` (contadores
/// da sessão), `Res<SceneCache>` (tempos de construção), `Res<Time<Real>>` (tempo real do
/// quadro, imune a pausa), a câmera, uma `Query<Entity>` só para contar entidades, a janela
/// principal e um `MessageWriter<AppExit>`.
///
/// Algoritmo por quadro (espera o pré-aquecimento terminar):
///
/// ```text
/// sem fase em curso (phase_start = None):
///   passos acabaram → captura: espera 1,5 s e finish;
///                     benchmark: entra em Transitions (relógio congelado, HUD, sem modais);
///   senão → apply_step, Settle, zera contadores e a janela de assentamento;
/// Settle:      guarda o tempo do quadro em `settle`; anda/segura a pose; espera
///              4 s (1º passo), 1,4 s (captura) ou 2 s (benchmark) e no mínimo 20 quadros;
///              captura → pede o PNG e passa ao próximo passo; benchmark → Record;
/// Record:      guarda o tempo do quadro; anda; após record_seconds grava o JSON da cena
///              (com as construções de cena novas) e passa ao próximo passo;
/// Transitions: guarda o tempo do quadro; a cada 12 quadros troca de mapa (o soak inclui a
///              mina, num andar novo por volta); após max(record_seconds, 6 s) grava o
///              resultado (e o resumo do soak) e chama finish.
/// ```
///
/// Os tempos vêm de `Time<Real>::delta_secs` (ms) e as durações das fases de `Instant` (relógio
/// real), então medem o que o jogador sentiria.
#[allow(clippy::too_many_arguments)]
pub fn drive_automation(
    mut commands: Commands,
    mut auto: ResMut<Automation>,
    mut sim: ResMut<SimResource>,
    mut ui: ResMut<UiState>,
    mut menu: ResMut<MenuState>,
    telemetry: Res<FrameTelemetry>,
    cache: Res<SceneCache>,
    time: Res<Time<Real>>,
    mut cam_q: Query<&mut MainCamera>,
    entities: Query<Entity>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut exit: MessageWriter<AppExit>,
) {
    // O pré-aquecimento de shaders roda primeiro (o painel de carregamento fica aberto até ele
    // terminar).
    if !auto.active || auto.phase == Phase::Done || ui.loading.is_some() {
        return;
    }
    let now = Instant::now();
    if auto.started.is_none() {
        auto.started = Some(now);
    }
    if let Ok(w) = windows.single() {
        auto.surface = (w.physical_width(), w.physical_height());
    }
    let Ok(mut cam) = cam_q.single_mut() else {
        return;
    };
    if auto.phase_start.is_none() {
        if auto.index >= auto.steps.len() {
            if auto.capturing() {
                // Dá tempo para a última captura chegar ao disco antes de sair.
                let until = *auto
                    .drain_until
                    .get_or_insert(now + std::time::Duration::from_millis(1500));
                if now >= until {
                    finish(&mut auto, &telemetry, &mut exit);
                }
            } else {
                // Última fase do benchmark: trocas rápidas de mapa.
                auto.phase = Phase::Transitions;
                auto.phase_start = Some(now);
                auto.phase_frames = 0;
                auto.samples.clear();
                auto.builds_seen = cache.build_log.len();
                sim.clock_frozen = true;
                sim.scripted_mask = 0;
                ui.hud_visible = true;
                ui.screen = Screen::Playing;
                sim.game.close_modals();
            }
            return;
        }
        let s = auto.steps[auto.index].clone();
        apply_step(&s, &mut sim, &mut ui, &mut menu, &mut cam);
        auto.phase = Phase::Settle;
        auto.phase_start = Some(now);
        auto.phase_frames = 0;
        auto.builds_seen = cache.build_log.len();
        auto.settle.clear();
        return;
    }
    auto.phase_frames += 1;
    // Segundos reais desde o início da fase.
    let elapsed = now.duration_since(auto.phase_start.unwrap()).as_secs_f32();
    let first = auto.index == 0;
    match auto.phase {
        Phase::Settle => {
            auto.settle.push(time.delta_secs() * 1000.0);
            // Segundos de assentamento: o primeiro passo espera mais (primeira cena e shaders).
            let settle = if first {
                4.0
            } else if auto.capturing() {
                1.4
            } else {
                2.0
            };
            if let Some(s) = auto.steps.get(auto.index) {
                if s.walk {
                    walk(&mut sim, elapsed);
                }
                hold_action(s, &mut sim);
            }
            if elapsed < settle || auto.phase_frames < 20 {
                return;
            }
            if auto.capturing() {
                let name = auto.steps[auto.index].name;
                if let Some(dir) = &auto.capture_dir {
                    let path = dir.join(format!("{name}.png"));
                    #[cfg(not(target_arch = "wasm32"))]
                    commands
                        .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
                        .observe(bevy::render::view::screenshot::save_to_disk(path));
                    #[cfg(target_arch = "wasm32")]
                    let _ = (path, &mut commands);
                }
                auto.index += 1;
                auto.phase_start = None;
            } else {
                auto.phase = Phase::Record;
                auto.phase_start = Some(now);
                auto.phase_frames = 0;
                auto.samples.clear();
            }
        }
        Phase::Record => {
            auto.samples.push(time.delta_secs() * 1000.0);
            let s = auto.steps[auto.index].clone();
            if s.walk {
                walk(&mut sim, elapsed);
            }
            if elapsed < auto.record_seconds {
                return;
            }
            sim.scripted_mask = 0;
            // Tempos (ms) das cenas construídas desde o início do passo.
            let builds: Vec<String> = cache.build_log
                [auto.builds_seen.min(cache.build_log.len())..]
                .iter()
                .map(|(_, ms)| format!("{ms:.1}"))
                .collect();
            let line = result_json(
                s.name,
                &auto.samples,
                &auto.settle,
                entities.iter().count(),
                &builds,
            );
            auto.results.push(line);
            auto.index += 1;
            auto.phase_start = None;
        }
        Phase::Transitions => {
            // Passa por todos os mapas rapidamente (o cache de cenas já está quente depois da
            // primeira volta).
            auto.samples.push(time.delta_secs() * 1000.0);
            // O soak também entra num andar novo da mina uma vez por volta (cada um é uma
            // construção nova).
            let order = [
                MapId::Farm,
                MapId::Town,
                MapId::Farmhouse,
                MapId::GeneralStore,
                MapId::RanchShop,
                MapId::Blacksmith,
                MapId::Tavern,
                MapId::Barn,
                MapId::Coop,
                MapId::Mountain,
                MapId::Mine,
            ];
            // Sem soak, a mina (último da lista) fica de fora.
            let count = if auto.soak {
                order.len()
            } else {
                order.len() - 1
            };
            if auto.phase_frames.is_multiple_of(12) {
                // k = número da troca; k / count = número da volta.
                let k = (auto.phase_frames / 12) as usize;
                let m = order[k % count];
                let g = &mut sim.game;
                if m == MapId::Mine {
                    // Andar 1 + (volta × 7 mod 100): cada volta visita um andar diferente.
                    g.enter_mine_floor(1 + ((k / count) * 7 % 100) as u16);
                } else {
                    // Jogador no centro do mapa: (largura, altura) em tiles × 8 px = metade em
                    // pixels da simulação.
                    g.map = m;
                    let (w, h) = g.map_dims(m);
                    g.px = w as f32 * 8.0;
                    g.py = h as f32 * 8.0;
                }
            }
            if elapsed < auto.record_seconds.max(6.0) {
                return;
            }
            let new_builds = &cache.build_log[auto.builds_seen.min(cache.build_log.len())..];
            let builds: Vec<String> = new_builds
                .iter()
                .map(|(_, ms)| format!("{ms:.1}"))
                .collect();
            if auto.soak {
                let max = new_builds.iter().map(|(_, ms)| *ms).fold(0.0f32, f32::max);
                let avg = new_builds.iter().map(|(_, ms)| *ms).sum::<f32>()
                    / new_builds.len().max(1) as f32;
                let line = result_json(
                    "soak_map_and_mine_transitions",
                    &auto.samples,
                    &[],
                    entities.iter().count(),
                    &[],
                );
                auto.results.push(line);
                let summary = format!("{{\"name\":\"soak_summary\",\"transitions\":{},\"scene_builds\":{},\"build_avg_ms\":{avg:.2},\"build_max_ms\":{max:.2},\"cached_scenes_at_end\":{},\"probes\":[{}]}}", auto.phase_frames / 12, new_builds.len(), cache.scenes.len(), auto.probes.join(","));
                auto.results.push(summary);
            } else {
                let line = result_json(
                    "map_transitions",
                    &auto.samples,
                    &[],
                    entities.iter().count(),
                    &builds,
                );
                auto.results.push(line);
            }
            auto.phase = Phase::Done;
            finish(&mut auto, &telemetry, &mut exit);
        }
        Phase::Done => {}
    }
}

/// Os tipos de material próprios da crate, contados pela sonda do soak.
///
/// Uma tupla de `Res` vale como um único parâmetro de sistema no Bevy: serve para agrupar
/// parâmetros (o limite de parâmetros por sistema é finito) e para dar nome ao conjunto.
type CustomMaterialAssets<'w> = (
    Res<'w, Assets<TerrainMaterial>>,
    Res<'w, Assets<WaterMaterial>>,
    Res<'w, Assets<WindMaterial>>,
    Res<'w, Assets<XrayMaterial>>,
);

/// Sonda de vazamento do soak: a cada 30 s, conta as entidades e cada tipo de asset que cenas e
/// atores criam. Um vazamento por troca de mapa ou por andar da mina aparece aqui como uma
/// contagem que não para de crescer, faça o driver gráfico o que fizer com a própria memória.
///
/// Sistema de `Update` que só age com soak ligado e na fase `Transitions`. `Assets<T>` é a
/// coleção de assets do tipo `T` (malhas, imagens, materiais); `len()` conta quantos estão vivos.
/// Acrescenta um objeto JSON a `Automation::probes`.
#[allow(clippy::too_many_arguments)]
pub fn soak_probe(
    mut auto: ResMut<Automation>,
    cache: Res<SceneCache>,
    time: Res<Time<Real>>,
    entities: Query<Entity>,
    meshes: Res<Assets<Mesh>>,
    images: Res<Assets<Image>>,
    std_mats: Res<Assets<StandardMaterial>>,
    ext_mats: CustomMaterialAssets,
) {
    if !auto.soak || auto.phase != Phase::Transitions {
        return;
    }
    // Segundos reais desde o início do app.
    let t = time.elapsed_secs();
    if t < auto.next_probe {
        return;
    }
    auto.next_probe = t + 30.0;
    let (terrain, water, wind, xray) = ext_mats;
    let line = format!(
        "{{\"t\":{t:.0},\"scene_builds\":{},\"cached_scenes\":{},\"entities\":{},\"meshes\":{},\"images\":{},\"std_materials\":{},\"custom_materials\":{}}}",
        cache.build_log.len(),
        cache.scenes.len(),
        entities.iter().count(),
        meshes.len(),
        images.len(),
        std_mats.len(),
        terrain.len() + water.len() + wind.len() + xray.len()
    );
    auto.probes.push(line);
}

/// Mantém na tela a ação congelada de um close: a ferramenta na mão, o golpe no seu progresso e
/// a linha de pesca montada (o relógio está congelado, mas o cronômetro do golpe ainda desce a
/// cada quadro).
///
/// Chamada a cada quadro da fase `Settle`. Seleciona o item na hotbar; para ferramentas (não
/// colheita nem vara) rearma `Game::swing_timer` em `0,24 × (1 − progresso) + 0,016` s; publica
/// a pose em `SimResource::pose_override`, que `animator::animate_player` desenha no lugar da
/// animação normal; e, com boia, põe a pesca em `WaitingBite` com a boia em pixels e 30 s de
/// espera.
fn hold_action(s: &Step, sim: &mut SimResource) {
    let g = &mut sim.game;
    if let Some((item, progress)) = s.action {
        if let Some(slot) = (0..HOTBAR_SIZE).find(|&i| g.inv[i].item == item) {
            g.selected_slot = slot;
        }
        if item != 0 && item != ITEM_FISHING_ROD {
            g.swing_timer = 0.24 * (1.0 - progress).clamp(0.0, 1.0) + 0.016;
        }
    }
    sim.pose_override = s.action;
    if let Some((bx, by)) = s.bobber {
        let f = &mut sim.game.fishing;
        f.mode = FishingMode::WaitingBite;
        f.bobber_x = bx * TILE as f32;
        f.bobber_y = by * TILE as f32;
        f.timer = 30.0;
    }
}

/// Movimento roteirizado do benchmark: escreve em `SimResource::scripted_mask` (bits de
/// `Game::input_mask`: 1 cima, 2 baixo, 4 esquerda, 8 direita) conforme `t`, segundos desde o
/// início da fase.
///
/// Ciclo de 6,4 s em quatro fases de 1,6 s: esquerda, esquerda + baixo, direita,
/// direita + cima. O jogador vai e volta sem sair muito do lugar.
fn walk(sim: &mut SimResource, t: f32) {
    // Esquerda por 3,2 s (descendo na segunda metade) e direita por 3,2 s (subindo na segunda
    // metade): o desvio vertical se cancela a cada ciclo.
    let phase = (t / 1.6) as u32 % 4;
    sim.scripted_mask = match phase {
        0 => 4,
        1 => 4 | 2,
        2 => 8,
        _ => 8 | 1,
    };
}

/// Um objeto JSON com as estatísticas de uma cena medida.
///
/// `samples` e `settle` são tempos de quadro em ms. Campos: quadros e segundos medidos, FPS
/// médio, percentis 50/95/99 e máximo (`ui::stats_of`, posto mais próximo), quadros acima de
/// 16,7 ms (abaixo de 60 FPS), 33,3 ms (30 FPS) e 50 ms (travada visível), tamanho, máximo e
/// travadas da janela de troca de cena, entidades vivas e tempos de construção de cena (ms).
fn result_json(
    name: &str,
    samples: &[f32],
    settle: &[f32],
    entities: usize,
    builds: &[String],
) -> String {
    let s = stats_of(samples);
    let over = |ms: f32| samples.iter().filter(|&&x| x > ms).count();
    let total: f32 = samples.iter().sum();
    let settle_max = settle.iter().copied().fold(0.0f32, f32::max);
    let settle_over_50 = settle.iter().filter(|&&x| x > 50.0).count();
    format!(
        "{{\"name\":\"{name}\",\"frames\":{},\"seconds\":{:.2},\"avg_fps\":{:.1},\"p50_ms\":{:.2},\"p95_ms\":{:.2},\"p99_ms\":{:.2},\"max_ms\":{:.2},\"frames_over_16_7ms\":{},\"frames_over_33ms\":{},\"frames_over_50ms\":{},\"switch_window_frames\":{},\"switch_window_max_ms\":{settle_max:.1},\"switch_window_over_50ms\":{settle_over_50},\"entities\":{entities},\"scene_builds_ms\":[{}]}}",
        samples.len(),
        total / 1000.0,
        s.fps,
        s.p50,
        s.p95,
        s.p99,
        s.max,
        over(16.7),
        over(33.3),
        over(50.0),
        settle.len(),
        builds.join(",")
    )
}

/// Encerra a automação.
///
/// No benchmark, monta o JSON final (plataforma, resolução pedida e superfície real, duração,
/// contadores da sessão inteira e desde o fim do pré-aquecimento, o relatório do
/// pré-aquecimento e as cenas), publica-o em `BENCH_JSON`, grava o arquivo de `--benchmark`
/// (desktop) e o imprime no log. Depois pede `AppExit::Success` no desktop; no navegador a página
/// continua aberta e lê o JSON.
fn finish(auto: &mut Automation, telemetry: &FrameTelemetry, exit: &mut MessageWriter<AppExit>) {
    auto.phase = Phase::Done;
    let total = auto
        .started
        .map(|s| s.elapsed().as_secs_f32())
        .unwrap_or(0.0);
    if !auto.capturing() {
        let warmup = crate::warmup::REPORT
            .lock()
            .map(|r| r.clone())
            .unwrap_or_default();
        let json = format!(
            "{{\n\"platform\":\"{}\",\n\"resolution\":[{},{}],\n\"surface_physical\":[{},{}],\n\"total_seconds\":{:.1},\n\"all_frames_recorded\":{},\n\"session_stutters_over_50ms\":{},\n\"session_worst_frame_ms\":{:.1},\n\"after_warmup_frames\":{},\n\"after_warmup_stutters_over_50ms\":{},\n\"after_warmup_worst_frame_ms\":{:.1},\n\"warmup\":{},\n\"note\":\"Steady-state stats use every frame after each 2 s settle; the settle window right after each scene switch is reported separately as switch_window_*; session_* counters cover every frame of the run (startup, the shader warm-up behind the loading panel and shader compilation included); after_warmup_* cover every frame from the end of the warm-up on. No frame time is discarded.\",\n\"scenes\":[\n{}\n]\n}}\n",
            if cfg!(target_arch = "wasm32") { "web" } else { "desktop" },
            auto.resolution.0,
            auto.resolution.1,
            auto.surface.0,
            auto.surface.1,
            total,
            telemetry.total_frames,
            telemetry.stutters_50ms,
            telemetry.worst_ms,
            telemetry.mark_frames,
            telemetry.mark_stutters,
            telemetry.mark_worst_ms,
            if warmup.is_empty() { "null".to_string() } else { warmup },
            auto.results.join(",\n")
        );
        if let Ok(mut g) = BENCH_JSON.lock() {
            *g = json.clone();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = &auto.benchmark_out {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, &json);
        }
        info!("benchmark finished:\n{json}");
    }
    #[cfg(not(target_arch = "wasm32"))]
    exit.write(AppExit::Success);
    #[cfg(target_arch = "wasm32")]
    let _ = exit;
}

/// A automação nunca toca em saves reais: joga num perfil de demonstração em memória.
///
/// Cria um `SaveStore` só em memória com o perfil "Fazenda Demonstração" no espaço 0 e grava
/// nele a fazenda de vitrine. Usado por `main.rs` com `--showcase` e com qualquer automação.
pub fn automation_store() -> SaveStore {
    let mut store = SaveStore::memory();
    if let Ok(p) = store.create("Fazenda Demonstração", 0) {
        let _ = store.save(&p.id, &create_showcase_game());
    }
    store
}

/// Testes da fazenda de vitrine e da cobertura do tour de capturas.
#[cfg(test)]
mod tests {
    use super::*;

    /// Fixa que a vitrine tem solo regado e seco, culturas maduras e pelo menos três animais.
    #[test]
    fn showcase_farm_has_all_crop_stages_and_soil_states() {
        let game = create_showcase_game();
        let tilled: Vec<&FarmPlot> = game.farm_plots.iter().filter(|p| p.tilled).collect();
        assert!(tilled.iter().any(|p| p.watered) && tilled.iter().any(|p| !p.watered));
        assert!(tilled.iter().any(|p| p.harvest_ready));
        assert!(game.animals.len() >= 3);
    }

    /// Fixa que o tour de capturas visita todos os mapas, os quatro biomas da mina (faixas de 25
    /// andares) e as quatro estações.
    #[test]
    fn capture_tour_covers_every_map_and_biome() {
        let steps = capture_steps();
        for map in [
            MapId::Farm,
            MapId::Town,
            MapId::Farmhouse,
            MapId::GeneralStore,
            MapId::RanchShop,
            MapId::Blacksmith,
            MapId::Tavern,
            MapId::Barn,
            MapId::Coop,
            MapId::Mountain,
            MapId::Mine,
        ] {
            assert!(
                steps.iter().any(|s| s.map == map),
                "{map:?} missing from the capture tour"
            );
        }
        let floors: Vec<u16> = steps
            .iter()
            .filter(|s| s.mine_floor > 0)
            .map(|s| s.mine_floor)
            .collect();
        for range in [1..=25, 26..=50, 51..=75, 76..=100] {
            assert!(
                floors.iter().any(|f| range.contains(f)),
                "biome {range:?} missing"
            );
        }
        for season in [
            Season::Primavera,
            Season::Verao,
            Season::Outono,
            Season::Inverno,
        ] {
            assert!(steps.iter().any(|s| s.season == season));
        }
    }
}
