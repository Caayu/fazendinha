//! Pré-aquecimento dos shaders atrás da tela de carregamento (OPEN-05, decisão D-20).
//!
//! **O problema.** O renderizador do Bevy só cria uma *pipeline* de renderização (o shader
//! compilado mais todo o estado fixo da GPU para um tipo de material, malha e visão) na primeira
//! vez em que algo precisa ser desenhado com ela. No navegador (WebGPU) essa compilação acontece
//! dentro do próprio quadro, então o primeiro quadro de cada "visual" novo travava o jogo: 2,1 s
//! no primeiríssimo quadro, e de novo na primeira noite, no primeiro interior ou no primeiro
//! bioma da mina. No desktop a compilação roda em segundo plano, mas os primeiros quadros ainda
//! engasgavam e objetos podiam aparecer um quadro atrasados.
//!
//! **A solução.** Na partida o jogo mostra um painel de carregamento e, por trás dele, visita
//! esses visuais numa fazenda de demonstração descartável (nunca um save) até o renderizador
//! informar que não há mais nada compilando. Então o estado real volta exatamente como estava
//! (o título sobre uma fazenda nova, ou a demo da automação) e o jogo começa com as pipelines
//! prontas, sem engasgos. Os saves não podem ser tocados enquanto isso: a tela fica no menu
//! principal, onde o autosave, a gravação de saída do navegador e a gravação ao fechar estão
//! desligados. `--no-warmup` (desktop) ou `?warmup=0` (navegador) pulam o pré-aquecimento,
//! para medir a diferença.
//!
//! **Como o mundo principal sabe o que o renderizador está fazendo.** O Bevy roda a renderização
//! num *sub-app* separado (`RenderApp`) com o seu próprio `World`; recursos de um não são vistos
//! pelo outro. `WarmUpPlugin` coloca o mesmo `PipelineBacklog` (dois `Arc<AtomicUsize>`) nos dois
//! mundos: o sistema `count_pipelines` escreve as contagens no fim de cada quadro de renderização
//! e `drive_warmup` as lê no quadro seguinte do mundo principal.
//!
//! Ordem de leitura sugerida: `WarmUpPlugin` → `warmup_steps` → `WarmUp` → `drive_warmup`.
//! A página do navegador acompanha o progresso pelos estáticos `READY`, `PROGRESS` e `REPORT`
//! (expostos em `main.rs::wasm_bridge`).

use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};

use bevy::{
    platform::time::Instant,
    prelude::*,
    render::{render_resource::PipelineCache, Render, RenderApp, RenderSystems},
};
use fazendinha_wasm::{
    types::{MapId, Season, Weather},
    world::Game,
};

use crate::{
    actors::MainCamera,
    scene::SceneCache,
    showcase::{apply_step, create_showcase_game, step, Overlay, Step},
    sim::{Panel, Screen, SimResource, UiState},
    ui::{
        screens::{MenuPage, MenuState},
        FrameTelemetry,
    },
};

/// Quadros mínimos em que cada visual fica na tela.
///
/// O mundo de renderização trabalha um ou dois quadros atrás do mundo principal; sem esse
/// mínimo, o passo poderia terminar antes de o renderizador sequer ver a cena nova.
const MIN_FRAMES: u32 = 5;
/// Quadros seguidos sem nada compilando e sem pipeline nova antes de passar ao próximo visual.
///
/// Aumentar deixa o pré-aquecimento mais seguro (pega pipelines que demoram a ser pedidas) e
/// mais lento; diminuir arrisca passar adiante com algo ainda por compilar.
const STABLE_FRAMES: u32 = 3;
/// Segundos reais: um visual que continua compilando por mais tempo que isso é abandonado
/// mesmo assim (e anotado no relatório como `timed_out`).
const STEP_TIMEOUT_S: f32 = 6.0;

/// Quantas pipelines o renderizador conhece e quantas ainda estão compilando.
///
/// Escrito pelo mundo de renderização a cada quadro (`count_pipelines`) e lido pelo mundo
/// principal (`drive_warmup`). Os campos são `Arc<AtomicUsize>`: o `Arc` permite que o mesmo
/// contador esteja nos dois `World`s (clonar o recurso clona só o ponteiro), e o atômico permite
/// escrever numa thread e ler noutra sem `Mutex`.
#[derive(Resource, Clone, Default)]
pub struct PipelineBacklog {
    /// Total de pipelines conhecidas pelo `PipelineCache`, em qualquer estado.
    pub total: Arc<AtomicUsize>,
    /// Pipelines ainda esperando compilação.
    pub waiting: Arc<AtomicUsize>,
}

/// Copia as contagens do `PipelineCache` para o `PipelineBacklog` compartilhado.
///
/// Sistema do mundo de renderização, agendado em `Render` no conjunto `RenderSystems::Cleanup`
/// (fim do quadro de renderização, quando as pipelines pedidas neste quadro já entraram no
/// cache). `Ordering::Relaxed` basta: são contadores independentes, lidos só como estimativa.
/// Custo: percorre a lista de pipelines duas vezes por quadro (O(pipelines)).
fn count_pipelines(cache: Res<PipelineCache>, backlog: Res<PipelineBacklog>) {
    backlog
        .total
        .store(cache.pipelines().count(), Ordering::Relaxed);
    backlog
        .waiting
        .store(cache.waiting_pipelines().count(), Ordering::Relaxed);
}

/// Plugin que liga o mundo de renderização ao pré-aquecimento.
///
/// Um `Plugin` do Bevy é um pacote de configuração: o método `build` recebe o `App` e registra
/// recursos e sistemas, como um módulo que se instala sozinho. Registrado em `main.rs`.
pub struct WarmUpPlugin;

impl Plugin for WarmUpPlugin {
    /// Insere o mesmo `PipelineBacklog` no mundo principal e no sub-app de renderização e
    /// agenda `count_pipelines` no fim do quadro de renderização.
    ///
    /// `get_sub_app_mut(RenderApp)` devolve `None` quando o `RenderPlugin` não foi adicionado
    /// (um app sem renderizador); nesse caso as contagens ficam em zero.
    fn build(&self, app: &mut App) {
        let backlog = PipelineBacklog::default();
        app.insert_resource(backlog.clone());
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .insert_resource(backlog)
                .add_systems(Render, count_pipelines.in_set(RenderSystems::Cleanup));
        }
    }
}

/// Verdadeiro quando o pré-aquecimento terminou (a página do navegador esconde o cartão de
/// carregamento nesse momento; ver `hd2d_ready`).
///
/// É um `static` atômico, e não um recurso, porque a página JavaScript o lê de fora do
/// `World` do Bevy.
pub static READY: AtomicBool = AtomicBool::new(false);
/// Visuais já visitados e total de visuais (`(feitos, total)`), para a barra de progresso da
/// página (`hd2d_loading_progress`).
pub static PROGRESS: (AtomicUsize, AtomicUsize) = (AtomicUsize::new(0), AtomicUsize::new(0));
/// Relatório do pré-aquecimento em JSON (vazio até terminar), lido pelo benchmark e pela
/// página (`hd2d_warmup_json`).
pub static REPORT: Mutex<String> = Mutex::new(String::new());

/// Lista dos visuais visitados: todos os mapas, dia e noite, chuva (e neve), as quatro estações,
/// pesca, a fazenda com o zoom máximo e os quatro biomas da mina.
///
/// Cada `step(nome, mapa, (tx, ty), minutos)` põe o jogador no tile `(tx, ty)` do mapa, com o
/// relógio em `minutos` de jogo (600 = 10:00, 1260 = 21:00); os modificadores ajustam clima,
/// estação, sobreposição de UI, direção do jogador (`dir`: 0 sul, 1 norte, 2 oeste, 3 leste),
/// andar da mina (1, 30, 60, 90: um andar de cada bioma) e zoom (altura da visão em unidades
/// de mundo). A ideia é cobrir cada combinação de material, iluminação e efeito que o jogo
/// pode mostrar, para que nenhuma pipeline seja compilada pela primeira vez durante o jogo.
/// Chuva no inverno é neve.
pub fn warmup_steps() -> Vec<Step> {
    use MapId::*;
    vec![
        step("farm_day", Farm, (12.5, 12.4), 600.0),
        step("farm_night", Farm, (12.5, 12.4), 1260.0),
        step("farm_rain", Farm, (12.5, 12.4), 660.0).weather(Weather::Rainy),
        step("farm_rain_night", Farm, (12.5, 12.4), 1260.0).weather(Weather::Rainy),
        step("farm_breeze", Farm, (31.5, 10.0), 750.0).weather(Weather::Breezy),
        step("farm_pond_fishing", Farm, (9.2, 24.8), 630.0)
            .overlay(Overlay::Fishing)
            .dir(2),
        step("farm_zoomed_out", Farm, (20.0, 14.0), 720.0).zoom(19.0),
        step("town_day", Town, (20.5, 16.5), 720.0),
        step("town_night", Town, (21.0, 16.0), 1250.0),
        step("town_rain", Town, (20.5, 16.5), 700.0).weather(Weather::Rainy),
        step("mountain_day", Mountain, (18.0, 13.0), 700.0),
        step("mountain_night", Mountain, (25.5, 12.8), 1250.0),
        step("farmhouse_day", Farmhouse, (8.0, 8.5), 600.0).dir(1),
        step("farmhouse_night", Farmhouse, (8.0, 8.5), 1260.0).dir(1),
        step("general_store", GeneralStore, (8.0, 7.5), 640.0).dir(1),
        step("ranch_shop", RanchShop, (8.0, 7.5), 640.0).dir(1),
        step("blacksmith", Blacksmith, (8.0, 7.5), 640.0).dir(1),
        step("tavern_evening", Tavern, (8.0, 7.5), 1150.0).dir(1),
        step("barn", Barn, (8.0, 8.0), 640.0).dir(1),
        step("coop", Coop, (8.0, 8.0), 640.0).dir(1),
        step("mine_moss", Mine, (0.0, 0.0), 700.0).mine(1),
        step("mine_amber", Mine, (0.0, 0.0), 700.0).mine(30),
        step("mine_blue", Mine, (0.0, 0.0), 700.0).mine(60),
        step("mine_heart", Mine, (0.0, 0.0), 700.0).mine(90),
        step("farm_summer", Farm, (12.5, 12.0), 720.0).season(Season::Verao),
        step("farm_autumn", Farm, (12.5, 12.0), 720.0).season(Season::Outono),
        step("farm_winter", Farm, (12.5, 12.0), 720.0).season(Season::Inverno),
        step("farm_winter_snow_night", Farm, (12.5, 12.0), 1260.0)
            .season(Season::Inverno)
            .weather(Weather::Rainy),
    ]
}

/// O estado real guardado de lado enquanto o pré-aquecimento mostra os seus visuais.
///
/// Tudo o que `apply_step` altera e que precisa voltar exatamente como estava no fim.
struct Saved {
    /// O `Game` real (título sobre fazenda nova, ou a demo da automação), trocado pela demo.
    game: Game,
    /// Tela em que o jogo estava.
    screen: Screen,
    /// Se o HUD estava visível.
    hud: bool,
    /// Painel aberto, se havia.
    panel: Option<Panel>,
    /// Página do menu principal.
    page: MenuPage,
    /// Zoom da câmera (altura da visão ortográfica, em unidades de mundo).
    zoom: f32,
    /// Estado do congelamento do relógio (`apply_step` congela o relógio).
    clock_frozen: bool,
}

/// Recurso que conduz o pré-aquecimento, um visual por vez (máquina de estados simples).
///
/// Estados: não iniciado (`saved == None`) → mostrando o visual `index` → concluído
/// (`done == true`). Inserido em `main.rs` com `WarmUp::new(launch.warmup)`.
#[derive(Resource)]
pub struct WarmUp {
    /// Falso com `--no-warmup`/`?warmup=0`: o primeiro quadro já marca tudo como pronto.
    enabled: bool,
    /// Verdadeiro quando terminou (ou foi desligado). A automação e a jornada esperam isso.
    pub done: bool,
    /// Visuais a visitar (`warmup_steps`), vazio se desligado.
    steps: Vec<Step>,
    /// Índice do visual em exibição em `steps`.
    index: usize,
    /// Quadros desde que o visual atual apareceu.
    frames: u32,
    /// Quadros seguidos sem pipeline nova nem compilação pendente.
    stable: u32,
    /// Total de pipelines visto no último quadro.
    last_total: usize,
    /// Total de pipelines quando o visual atual começou (para contar quantas ele acrescentou).
    step_total: usize,
    /// Instante em que o visual atual começou (para o tempo limite e o relatório).
    step_started: Option<Instant>,
    /// Instante em que o pré-aquecimento começou.
    started: Option<Instant>,
    /// Total de pipelines antes do primeiro visual.
    first_total: usize,
    /// Estado real guardado no primeiro quadro; `None` antes de começar e depois de terminar.
    saved: Option<Saved>,
    /// Uma linha por visual: (nome, milissegundos, pipelines que ele acrescentou, estourou o
    /// tempo limite).
    log: Vec<(&'static str, f32, usize, bool)>,
}

impl WarmUp {
    /// Cria o condutor; com `enabled == false` não carrega a lista de visuais.
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            done: false,
            steps: if enabled { warmup_steps() } else { Vec::new() },
            index: 0,
            frames: 0,
            stable: 0,
            last_total: 0,
            step_total: 0,
            step_started: None,
            started: None,
            first_total: 0,
            saved: None,
            log: Vec::new(),
        }
    }
}

/// Monta na tela o visual `warm.index` e zera os contadores desse passo.
///
/// `apply_step` (de `showcase.rs`) muda mapa, hora, clima, estação, posição e zoom do `Game`
/// de demonstração e põe a tela em `Playing`; logo em seguida esta função a devolve ao
/// `MainMenu` (onde nenhum caminho de gravação de save está ativo), fecha painéis, esconde o HUD
/// e publica o progresso em `UiState::loading` (para o painel) e em `PROGRESS` (para a página).
/// `now` é o instante atual, guardado como início do passo.
fn show_step(
    warm: &mut WarmUp,
    sim: &mut SimResource,
    ui: &mut UiState,
    menu: &mut MenuState,
    cam: &mut MainCamera,
    now: Instant,
) {
    let s = warm.steps[warm.index].clone();
    apply_step(&s, sim, ui, menu, cam);
    // O menu principal mantém desligados todos os caminhos de gravação e esconde o HUD; o
    // painel de carregamento cobre a cena.
    ui.screen = Screen::MainMenu;
    ui.panel = None;
    ui.hud_visible = false;
    ui.loading = Some((warm.index as u16, warm.steps.len() as u16));
    PROGRESS.0.store(warm.index, Ordering::Relaxed);
    PROGRESS.1.store(warm.steps.len(), Ordering::Relaxed);
    warm.frames = 0;
    warm.stable = 0;
    warm.step_total = warm.last_total;
    warm.step_started = Some(now);
}

/// Conduz o pré-aquecimento, um visual por vez, e no fim devolve o estado real.
///
/// Sistema de `Update`, o primeiro da cadeia (ver `main.rs`), para que o resto do quadro já veja
/// o visual escolhido. Depois de concluído, sai na primeira linha (custo desprezível).
///
/// Algoritmo (por quadro):
///
/// ```text
/// se done: fim
/// se desligado: done = true; READY = true; REPORT = {"enabled":false}; fim
/// se ainda não começou (saved == None):
///     guarda o estado real e troca o Game por uma demo; mostra o visual 0; fim
/// frames += 1
/// se total de pipelines mudou ou há pipelines esperando: stable = 0
/// senão: stable += 1
/// se não (frames >= MIN_FRAMES e stable >= STABLE_FRAMES) e não estourou STEP_TIMEOUT_S: fim
/// registra o visual no log; index += 1
/// se ainda há visuais: mostra o próximo; fim
/// restaura o estado real; epoch += 1; escreve REPORT (JSON); READY = true; done = true
/// ```
///
/// Efeitos colaterais: troca `SimResource::game` (com `std::mem::replace`, que move o valor
/// sem cloná-lo) e o restaura no fim; incrementa `SimResource::epoch`, o que faz `manage_scene`
/// reconstruir a cena do jogo real do zero; zera o `build_log` do `SceneCache` e o marcador da
/// telemetria (`FrameTelemetry::mark`), para que as medições depois do pré-aquecimento não
/// misturem os quadros dele; escreve `READY`, `PROGRESS` e `REPORT`; registra no log do Bevy.
#[allow(clippy::too_many_arguments)]
pub fn drive_warmup(
    mut warm: ResMut<WarmUp>,
    backlog: Res<PipelineBacklog>,
    mut sim: ResMut<SimResource>,
    mut ui: ResMut<UiState>,
    mut menu: ResMut<MenuState>,
    mut cache: ResMut<SceneCache>,
    mut telemetry: ResMut<FrameTelemetry>,
    mut cam_q: Query<&mut MainCamera>,
) {
    if warm.done {
        return;
    }
    if !warm.enabled {
        warm.done = true;
        READY.store(true, Ordering::Relaxed);
        if let Ok(mut r) = REPORT.lock() {
            *r = "{\"enabled\":false}".into();
        }
        return;
    }
    // A câmera é criada no `Startup`; sem ela ainda não há o que mostrar.
    let Ok(mut cam) = cam_q.single_mut() else {
        return;
    };
    let now = Instant::now();
    let total = backlog.total.load(Ordering::Relaxed);
    let waiting = backlog.waiting.load(Ordering::Relaxed);
    // Reempréstimo como `&mut WarmUp` simples: permite emprestar campos diferentes ao mesmo
    // tempo (através de `ResMut` cada acesso passaria pelo `DerefMut` inteiro).
    let warm = &mut *warm;
    let Some(_) = warm.saved else {
        // Primeiro quadro: guarda o estado real e mostra o primeiro visual numa fazenda demo.
        warm.saved = Some(Saved {
            game: std::mem::replace(&mut sim.game, create_showcase_game()),
            screen: ui.screen,
            hud: ui.hud_visible,
            panel: ui.panel,
            page: menu.page,
            zoom: cam.viewport_height,
            clock_frozen: sim.clock_frozen,
        });
        warm.started = Some(now);
        warm.first_total = total;
        warm.last_total = total;
        show_step(warm, &mut sim, &mut ui, &mut menu, &mut cam, now);
        return;
    };

    warm.frames += 1;
    if total != warm.last_total || waiting > 0 {
        warm.stable = 0;
        warm.last_total = total;
    } else {
        warm.stable += 1;
    }
    // Segundos reais desde o início deste visual.
    let elapsed = warm
        .step_started
        .map_or(0.0, |t| now.duration_since(t).as_secs_f32());
    let timed_out = elapsed > STEP_TIMEOUT_S;
    if !(warm.frames >= MIN_FRAMES && warm.stable >= STABLE_FRAMES) && !timed_out {
        return;
    }
    let name = warm.steps[warm.index].name;
    // Pipelines criadas durante este visual (saturando em 0, por segurança).
    let added = warm.last_total.saturating_sub(warm.step_total);
    warm.log.push((name, elapsed * 1000.0, added, timed_out));
    if timed_out {
        warn!("warm-up: {name} still compiling after {STEP_TIMEOUT_S} s ({waiting} pipelines waiting)");
    }
    warm.index += 1;
    if warm.index < warm.steps.len() {
        show_step(warm, &mut sim, &mut ui, &mut menu, &mut cam, now);
        return;
    }

    // Fim: o estado real volta exatamente como estava; a cena dele é reconstruída do zero
    // (`epoch` novo).
    let saved = warm.saved.take().expect("saved on the first frame");
    sim.game = saved.game;
    sim.epoch += 1;
    sim.clock_frozen = saved.clock_frozen;
    ui.screen = saved.screen;
    ui.hud_visible = saved.hud;
    ui.panel = saved.panel;
    ui.loading = None;
    menu.page = saved.page;
    cam.viewport_height = saved.zoom;
    // Duração total em segundos reais.
    let seconds = warm
        .started
        .map_or(0.0, |t| now.duration_since(t).as_secs_f32());
    // Quantas cenas foram construídas durante o pré-aquecimento.
    let builds = cache.build_log.len();
    cache.build_log.clear();
    let frames = telemetry.total_frames;
    let (worst, stutters) = (telemetry.worst_ms, telemetry.stutters_50ms);
    telemetry.mark();
    // JSON montado à mão com `format!` (sem dependência de serde): `{{`/`}}` são chaves
    // literais dentro do `format!`.
    let looks: Vec<String> = warm
        .log
        .iter()
        .map(|(n, ms, added, t)| {
            format!(
                "{{\"look\":\"{n}\",\"ms\":{ms:.0},\"new_pipelines\":{added},\"timed_out\":{t}}}"
            )
        })
        .collect();
    let json = format!(
        "{{\"enabled\":true,\"seconds\":{seconds:.2},\"frames\":{frames},\"worst_frame_ms\":{worst:.1},\"frames_over_50ms\":{stutters},\"pipelines_before\":{},\"pipelines_after\":{},\"scene_builds\":{builds},\"looks\":[{}]}}",
        warm.first_total,
        warm.last_total,
        looks.join(",")
    );
    info!(
        "warm-up finished in {seconds:.2} s: {} pipelines, {frames} frames, worst {worst:.1} ms",
        warm.last_total
    );
    if let Ok(mut r) = REPORT.lock() {
        *r = json;
    }
    PROGRESS.0.store(warm.steps.len(), Ordering::Relaxed);
    warm.done = true;
    READY.store(true, Ordering::Relaxed);
}
