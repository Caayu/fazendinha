//! Fazendinha Vale Verde — Cozy HD-2D (Rust + Bevy 0.20 + WESL/WGSL).
//!
//! O jogo inteiro roda sobre a simulação compartilhada `fazendinha_wasm::world::Game` (o núcleo
//! em `src/`, fonte da verdade, o mesmo do jogo 2D em `web/`); esta crate só o desenha em HD-2D
//! (cenário 3D com personagens em pixel art), encaminha a entrada do jogador para ele e guarda
//! os seus saves `FAZ1`. Roda nativo no Windows e no navegador via WebAssembly + WebGPU.
//!
//! A partida sempre mostra a tela de título com os três espaços de save. Os atalhos de
//! desenvolvedor exigem `--dev` (ou `?dev=1`); a fazenda de demonstração exige `--showcase`
//! (ou `?showcase=1`).
//!
//! **Este arquivo** monta o `App` do Bevy: lê os argumentos de linha de comando (desktop) ou a
//! *query string* da página (web), configura a janela, registra plugins e recursos e define a
//! ordem dos sistemas. Conceitos do Bevy usados aqui:
//!
//! * `App`: o programa; guarda o `World` (entidades, componentes, recursos) e os *schedules*;
//! * `Plugin`: um pacote de configuração que se registra no `App` (`DefaultPlugins` traz
//!   janela, entrada, renderização, áudio...);
//! * `Resource`: valor global único no `World` (`insert_resource` com um valor pronto,
//!   `init_resource` com `Default`);
//! * *schedules*: `Startup` roda uma vez no início, `Update` a cada quadro;
//! * `.chain()`: transforma uma tupla de sistemas numa sequência com ordem fixa.
//!
//! Mapa dos módulos: `sim` (ponte com a simulação e entrada), `scene/` (cenários 3D por mapa),
//! `actors` (câmera e entidades dinâmicas), `animator` e `pixelart/` (sprites e animação),
//! `materials` e `lighting` (aparência), `ambience` e `audio` (atmosfera), `ui/` (HUD e telas),
//! `persistence` (saves), `warmup` (pré-aquecimento de shaders), `showcase`, `journey` e
//! `recorder` (automação, testes de ponta a ponta e vídeos). Leia `ARCHITECTURE.md` em
//! `docs/hd2d-full-world/` para a visão geral.

mod actors;
mod ambience;
mod animator;
mod audio;
mod coords;
mod journey;
mod lighting;
mod materials;
mod meshes;
mod persistence;
mod pixelart;
mod recorder;
mod scene;
mod showcase;
mod sim;
mod ui;
mod warmup;

use std::path::PathBuf;

use bevy::{
    prelude::*,
    window::{PresentMode, WindowResolution},
};

use crate::{
    actors::{
        setup_actors, sync_animals, sync_coop_eggs, sync_critters, sync_fishing, sync_meadow,
        sync_mine_props, sync_npcs, sync_placed, sync_player, sync_plots, sync_reticle, sync_splat,
        sync_weather, update_camera, DynamicSync,
    },
    animator::{animate_player, setup_animator, update_fx_particles, ImpactGate, PlayerAnim},
    audio::{update_audio, AudioState},
    journey::{drive_journey, Journey},
    lighting::{spawn_lighting, update_lighting, LightingState},
    materials::{
        create_shared_materials, CozyMaterialsPlugin, GraphicsProfile, WaterMaterial, WindMaterial,
    },
    persistence::SaveStore,
    scene::{animate_scene_fx, manage_scene, ActiveScene, SceneCache},
    showcase::{automation_store, create_showcase_game, drive_automation, soak_probe, Automation},
    sim::{
        gameplay_input, step_simulation, update_hover, DevMode, Hover, Screen, SimResource, UiState,
    },
    ui::{
        hud::{update_fishing_widget, update_hud},
        record_frame_time,
        screens::{
            apply_actions, autosave_system, import_picked_saves, menu_keys, refresh_overlay,
            save_on_close, Autosave, MenuState,
        },
        setup_ui, ui_pointer_system, ui_scale_system, ui_scroll_system, FrameTelemetry,
        PendingActions, TouchGesture,
    },
    warmup::{drive_warmup, WarmUp, WarmUpPlugin},
};
use fazendinha_wasm::world::Game;

/// Opções de inicialização, lidas da linha de comando (desktop) ou da URL (navegador).
///
/// Valores padrão em `Default`; preenchidas por `parse_launch_args` e consumidas por `main`.
#[derive(Clone)]
struct LaunchArgs {
    /// Perfil gráfico (`--profile web|desktop`, `?profile=desktop`): sombras, cascatas, grama.
    profile: GraphicsProfile,
    /// Largura da janela em pixels (`--width`, padrão 1600).
    width: u32,
    /// Altura da janela em pixels (`--height`, padrão 900).
    height: u32,
    /// Sincronia vertical (`--vsync off|false|0` desliga; o benchmark também desliga).
    vsync: bool,
    /// Mostra o painel de desempenho (`--show-perf`, `?perf=1`).
    show_perf: bool,
    /// Atalhos de desenvolvedor (`--dev`, `?dev=1`); ver `sim::DevMode`.
    dev: bool,
    /// Começa direto na fazenda de demonstração (`--showcase`, `?showcase=1`), com saves só em
    /// memória.
    showcase: bool,
    /// Pasta de saves no lugar da pasta do usuário (`--save-dir <dir>`).
    save_dir: Option<PathBuf>,
    /// Tour de capturas de tela: grava as imagens nesta pasta (`--capture <dir>` ou
    /// `--capture-showcase <dir>`).
    capture_dir: Option<PathBuf>,
    /// Benchmark: grava o resultado JSON neste arquivo (`--benchmark <arquivo>`).
    benchmark_out: Option<PathBuf>,
    /// Jornada de testes de ponta a ponta: relatório e saves nesta pasta (`--journey <dir>`).
    journey_dir: Option<PathBuf>,
    /// Benchmark no navegador (`?bench=1`); o resultado sai por `hd2d_bench_json`.
    browser_bench: bool,
    /// Duração do benchmark em segundos reais (`--bench-seconds`, padrão 8).
    bench_seconds: f32,
    /// Teste de vazamento (*soak*): só a fase de troca de mapas (andares da mina incluídos), por
    /// esta quantidade de segundos (`--soak-seconds`).
    soak_seconds: Option<f32>,
    /// Pré-aquecimento de shaders atrás de um painel de carregamento na partida
    /// (`--no-warmup` / `?warmup=0` pulam).
    warmup: bool,
    /// Grava as folhas de revisão da pixel art nesta pasta e encerra (`--sprite-sheet <dir>`).
    sprite_sheet: Option<PathBuf>,
    /// Grava os quadros dos vídeos de revisão nesta pasta e encerra (`--record <dir>`).
    record_dir: Option<PathBuf>,
}

impl Default for LaunchArgs {
    /// Jogo normal: perfil da plataforma, janela 1600 × 900 com vsync, pré-aquecimento ligado,
    /// nenhum modo de automação.
    fn default() -> Self {
        Self {
            profile: GraphicsProfile::default_for_platform(),
            width: 1600,
            height: 900,
            vsync: true,
            show_perf: false,
            dev: false,
            showcase: false,
            save_dir: None,
            capture_dir: None,
            benchmark_out: None,
            journey_dir: None,
            browser_bench: false,
            bench_seconds: 8.0,
            soak_seconds: None,
            warmup: true,
            sprite_sheet: None,
            record_dir: None,
        }
    }
}

/// Lê as opções de inicialização da plataforma atual.
///
/// * **Desktop** (`not(wasm32)`): percorre `std::env::args()`. Cada opção que leva valor olha o
///   argumento seguinte (`next`) e, se o usar, avança `i` uma posição a mais. Opções
///   desconhecidas, ou com valor faltando no fim da linha, são ignoradas; números inválidos
///   mantêm o padrão.
/// * **Navegador** (`wasm32`): lê `window.location.search` e procura pares `chave=valor`
///   exatos (`?dev=1` liga; `?dev=true` não).
///
/// `#[cfg(...)]` compila só um dos dois blocos, conforme o alvo; o outro nem existe no binário.
fn parse_launch_args() -> LaunchArgs {
    let mut cfg = LaunchArgs::default();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let args: Vec<String> = std::env::args().collect();
        // `args[0]` é o caminho do executável.
        let mut i = 1;
        while i < args.len() {
            let next = args.get(i + 1).cloned();
            match (args[i].as_str(), next) {
                ("--profile", Some(v)) => {
                    cfg.profile = if v.eq_ignore_ascii_case("web") {
                        GraphicsProfile::Web
                    } else {
                        GraphicsProfile::Desktop
                    };
                    i += 1;
                }
                ("--width", Some(v)) => {
                    cfg.width = v.parse().unwrap_or(cfg.width);
                    i += 1;
                }
                ("--height", Some(v)) => {
                    cfg.height = v.parse().unwrap_or(cfg.height);
                    i += 1;
                }
                ("--vsync", Some(v)) => {
                    cfg.vsync = !matches!(v.as_str(), "off" | "false" | "0");
                    i += 1;
                }
                ("--save-dir", Some(v)) => {
                    cfg.save_dir = Some(PathBuf::from(v));
                    i += 1;
                }
                ("--capture", Some(v)) | ("--capture-showcase", Some(v)) => {
                    cfg.capture_dir = Some(PathBuf::from(v));
                    i += 1;
                }
                ("--benchmark", Some(v)) => {
                    cfg.benchmark_out = Some(PathBuf::from(v));
                    // Sem vsync o benchmark mede quantos quadros a máquina aguenta.
                    cfg.vsync = false;
                    i += 1;
                }
                ("--journey", Some(v)) => {
                    cfg.journey_dir = Some(PathBuf::from(v));
                    i += 1;
                }
                ("--soak-seconds", Some(v)) => {
                    cfg.soak_seconds = v.parse().ok();
                    i += 1;
                }
                ("--bench-seconds", Some(v)) => {
                    cfg.bench_seconds = v.parse().unwrap_or(cfg.bench_seconds);
                    i += 1;
                }
                ("--sprite-sheet", Some(v)) => {
                    cfg.sprite_sheet = Some(PathBuf::from(v));
                    i += 1;
                }
                ("--show-perf", _) => cfg.show_perf = true,
                ("--no-warmup", _) => cfg.warmup = false,
                ("--record", Some(v)) => {
                    cfg.record_dir = Some(PathBuf::from(v));
                    i += 1;
                }
                ("--dev", _) => cfg.dev = true,
                ("--showcase", _) => cfg.showcase = true,
                _ => {}
            }
            i += 1;
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(search) = web_sys::window().and_then(|w| w.location().search().ok()) {
            // `has("dev=1")`: algum par da query string é exatamente esse texto.
            let has = |k: &str| search.trim_start_matches('?').split('&').any(|p| p == k);
            if has("profile=desktop") {
                cfg.profile = GraphicsProfile::Desktop;
            }
            cfg.show_perf = has("perf=1");
            cfg.dev = has("dev=1");
            cfg.showcase = has("showcase=1");
            cfg.browser_bench = has("bench=1");
            cfg.warmup = !has("warmup=0");
        }
    }
    cfg
}

/// Ponto de entrada: monta e roda o `App` do Bevy.
///
/// Passos:
///
/// 1. lê as opções; `--sprite-sheet` só exporta as folhas de pixel art e encerra (sem janela);
/// 2. configura a janela (título, tamanho, vsync; no navegador, o `<canvas id="bevy-canvas">`);
/// 3. escolhe onde ficam os saves e qual `Game` começa:
///    * jornada → pasta própria e descartável (`<journey>/saves`);
///    * automação (captura, benchmark, gravação) ou `--showcase` → saves só em memória, com a
///      fazenda de demonstração já no espaço 0 e a tela já em `Playing`;
///    * jogo normal → pasta real do jogador e tela de título sobre uma fazenda nova (nenhum save
///      é carregado nem alterado sem o jogador pedir);
/// 4. registra plugins, recursos e sistemas e chama `run()`, que só retorna quando o app fecha.
///
/// **Por que o `Update` é uma cadeia serial (`.chain()`).** No Bevy, sistemas do mesmo schedule
/// rodam em paralelo quando os dados que acessam não conflitam e, quando conflitam, numa ordem
/// que o agendador escolhe e que não é garantida. Aqui quase todos os sistemas leem ou escrevem
/// `SimResource` e `UiState`, então pouco paralelismo seria possível de qualquer forma; em troca
/// da ordem fixa, cada quadro vira um pipeline determinístico:
///
/// ```text
/// 1. UI:            pré-aquecimento → tempo do quadro → escala → ponteiro → rolagem → teclas
///                   de menu → ações dos botões → saves escolhidos no navegador
/// 2. Mundo:         gravador → update_hover → gameplay_input → step_simulation → autosave →
///                   gravar ao fechar
/// 3. Cena:          manage_scene (troca/reconstrói o cenário 3D do mapa atual)
/// 4. Sincronização: jogador, animação, partículas, retícula, moradores, animais, canteiros,
///                   terreno, objetos, ovos, mina, grama, bichinhos, pesca, chuva
/// 5. Apresentação:  câmera → efeitos da cena → iluminação → partículas ambientes → áudio
/// 6. Saída:         HUD → pesca → telas sobrepostas → automação/jornada → captura do quadro
/// ```
///
/// O que a ordem garante, por exemplo: a UI marca `click_consumed` **antes** de
/// `gameplay_input` ler (um clique na hotbar nunca vira também um golpe no mundo); o raio do
/// cursor é calculado antes de ser usado; o autosave grava o estado já avançado deste quadro;
/// `manage_scene` monta a cena nova antes que os `sync_*` criem atores nela; a câmera segue o
/// jogador já reposicionado; a captura e a jornada veem o estado final do quadro. Sem a
/// cadeia, qualquer uma dessas dependências poderia se inverter de um quadro para outro,
/// causando atrasos de um quadro ou resultados diferentes entre execuções da jornada e das
/// gravações. As tuplas internas têm `.chain()` próprio (ordem dentro do grupo) e o `.chain()`
/// externo ordena os grupos entre si.
fn main() {
    let launch = parse_launch_args();
    if let Some(dir) = &launch.sprite_sheet {
        match pixelart::export_sheets(dir) {
            Ok(files) => println!("sprite sheets: {} files in {}", files.len(), dir.display()),
            Err(e) => eprintln!("sprite sheets failed: {e}"),
        }
        return;
    }
    // Execuções dirigidas por código: nenhum jogador, saves só em memória, autosave desligado.
    let automated = launch.capture_dir.is_some()
        || launch.benchmark_out.is_some()
        || launch.browser_bench
        || launch.record_dir.is_some();

    // `fit_canvas_to_parent` (web) faz o canvas acompanhar o tamanho do elemento pai;
    // `prevent_default_event_handling` (web) impede o navegador de reagir por conta própria às
    // teclas e gestos que o jogo usa (por exemplo, rolar a página).
    let mut window = Window {
        title: "Fazendinha Vale Verde — Cozy HD-2D".to_string(),
        resolution: WindowResolution::new(launch.width, launch.height),
        present_mode: if launch.vsync {
            PresentMode::AutoVsync
        } else {
            PresentMode::AutoNoVsync
        },
        fit_canvas_to_parent: true,
        prevent_default_event_handling: true,
        ..Default::default()
    };
    #[cfg(target_arch = "wasm32")]
    {
        // Seletor CSS do `<canvas>` que a página já tem.
        window.canvas = Some("#bevy-canvas".to_string());
    }
    #[cfg(not(target_arch = "wasm32"))]
    if automated || launch.journey_dir.is_some() {
        // Capturas e benchmarks renderizam exatamente no tamanho físico pedido (ignora a escala
        // de DPI do sistema operacional).
        window.resolution.set_scale_factor_override(Some(1.0));
    }

    // A jornada joga na sua própria pasta descartável; a automação e a vitrine ficam em memória.
    let store = if let Some(dir) = &launch.journey_dir {
        SaveStore::open(Some(dir.join("saves")))
    } else if automated || launch.showcase {
        automation_store()
    } else {
        SaveStore::open(launch.save_dir.clone())
    };
    let mut ui_state = UiState::default();
    let game = if launch.showcase || automated {
        ui_state.screen = Screen::Playing;
        create_showcase_game()
    } else {
        // Tela de título sobre uma fazenda nova e quieta (nunca carrega nem altera um save
        // sozinha).
        Game::new()
    };
    let mut store = store;
    if launch.showcase || automated {
        // Deixa ativo o perfil do espaço 0 (a fazenda de demonstração).
        if let Some(id) = store.slots()[0].as_ref().map(|s| s.profile.id.clone()) {
            let _ = store.select(&id);
        }
    }
    let telemetry = FrameTelemetry {
        show_overlay: launch.show_perf,
        ..Default::default()
    };

    let mut app = App::new();
    if launch.record_dir.is_some() {
        // Cada quadro de uma gravação equivale a exatamente 1/30 s de tempo de jogo. Inserido
        // antes dos plugins: o `TimePlugin` usa `init_resource`, que não substitui um recurso
        // que já existe.
        app.insert_resource(recorder::time_step());
    }
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(window),
            // A jornada dirige o jogo com toques sintéticos; a UI do Bevy prefere a posição
            // do cursor do sistema a um toque, então um mouse real parado sobre a janela
            // roubaria todos os toques. Enquanto ela roda, os eventos do mouse atravessam a
            // janela (D-26).
            primary_cursor_options: Some(bevy::window::CursorOptions {
                hit_test: launch.journey_dir.is_none(),
                ..Default::default()
            }),
            ..Default::default()
        }),
        // Shaders e tipos de material próprios (terreno, água, vento, raio-X).
        CozyMaterialsPlugin,
        // Liga o mundo de renderização ao pré-aquecimento de pipelines.
        WarmUpPlugin,
    ))
    .insert_resource(WarmUp::new(launch.warmup))
    .insert_resource(launch.profile)
    // A única instância do `Game`, que todos os sistemas compartilham.
    .insert_resource(SimResource {
        game,
        epoch: 0,
        clock_frozen: false,
        scripted_mask: 0,
        pose_override: None,
    })
    .insert_resource(ui_state)
    .insert_resource(DevMode(launch.dev))
    .insert_resource(store)
    .insert_resource(Autosave {
        enabled: !automated,
        ..Default::default()
    })
    .insert_resource(telemetry)
    .insert_resource(Journey::new(
        launch.journey_dir.clone(),
        (launch.width, launch.height),
    ))
    .insert_resource(recorder::Recorder::new(launch.record_dir.clone()))
    .insert_resource(Automation::new(
        launch.capture_dir.clone(),
        launch.benchmark_out.clone(),
        launch.browser_bench,
        launch.bench_seconds,
        (launch.width, launch.height),
        launch.soak_seconds,
    ))
    // Recursos que começam no valor `Default`: alvo do cursor, estado dos menus, ações dos
    // botões, gesto de toque, cena ativa e cache de cenas, assinaturas da sincronização,
    // iluminação, áudio, animação do jogador, portão de impacto, fila de comandos,
    // partículas ambientes.
    .init_resource::<Hover>()
    .init_resource::<MenuState>()
    .init_resource::<PendingActions>()
    .init_resource::<TouchGesture>()
    .init_resource::<ActiveScene>()
    .init_resource::<SceneCache>()
    .init_resource::<DynamicSync>()
    .init_resource::<LightingState>()
    .init_resource::<AudioState>()
    .init_resource::<PlayerAnim>()
    .init_resource::<ImpactGate>()
    .init_resource::<sim::HeldCommands>()
    .init_resource::<ambience::AmbienceState>()
    // Inicialização em ordem: materiais compartilhados e luzes → câmera e atores → animador
    // → partículas ambientes → UI. Encadear também garante que os `Commands` de um sistema
    // (por exemplo, o recurso `SharedMaterials` inserido por `setup_materials`) já foram
    // aplicados quando o próximo roda: o Bevy insere um ponto de sincronização entre
    // sistemas ordenados.
    .add_systems(
        Startup,
        (
            setup_materials,
            setup_actors,
            setup_animator,
            ambience::setup_ambience,
            setup_ui,
        )
            .chain(),
    )
    .add_systems(
        Update,
        (
            // 1. UI: marca cursor_over_ui / click_consumed e aplica as ações dos botões.
            (
                drive_warmup,
                record_frame_time,
                ui_scale_system,
                ui_pointer_system,
                ui_scroll_system,
                menu_keys,
                apply_actions,
                import_picked_saves,
            )
                .chain(),
            // 2. Mundo: entrada → simulação → saves.
            (
                recorder::drive_recorder,
                update_hover,
                gameplay_input,
                step_simulation,
                autosave_system,
                save_on_close,
            )
                .chain(),
            // 3. Cena do mapa atual.
            manage_scene,
            // 4. Entidades que espelham o estado do `Game`.
            (
                sync_player,
                animate_player,
                update_fx_particles,
                sync_reticle,
                sync_npcs,
                sync_animals,
                sync_plots,
                sync_splat,
                sync_placed,
                sync_coop_eggs,
                sync_mine_props,
                sync_meadow,
                sync_critters,
                sync_fishing,
                sync_weather,
            )
                .chain(),
            // 5. Apresentação.
            (
                update_camera,
                animate_scene_fx,
                update_lighting,
                ambience::update_ambience,
                update_audio,
            )
                .chain(),
            // 6. HUD, telas sobrepostas, automação e captura do quadro pronto.
            (
                update_hud,
                update_fishing_widget,
                refresh_overlay,
                soak_probe,
                drive_automation,
                drive_journey,
                recorder::capture_recorder,
            )
                .chain(),
        )
            .chain(),
    )
    .run();
}

/// Cria os materiais compartilhados e a iluminação (primeiro sistema do `Startup`).
///
/// Recebe as coleções de assets (`ResMut<Assets<T>>`) onde os materiais e texturas são
/// guardados, chama `materials::create_shared_materials` e `lighting::spawn_lighting` (sol, luz
/// ambiente, céu) e insere o resultado como o recurso `SharedMaterials` via `Commands`. Os
/// `Commands` são aplicados no fim do sistema, antes de `setup_actors` (que lê
/// `Res<SharedMaterials>`).
fn setup_materials(
    mut commands: Commands,
    profile: Res<GraphicsProfile>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut water_mats: ResMut<Assets<WaterMaterial>>,
    mut wind_mats: ResMut<Assets<WindMaterial>>,
) {
    let shared =
        create_shared_materials(&mut images, &mut std_mats, &mut water_mats, &mut wind_mats);
    spawn_lighting(&mut commands, *profile);
    commands.insert_resource(shared);
}

/// Funções exportadas para o JavaScript da página (`crates/cozy_hd2d/web/index.html`), só no
/// build para navegador.
///
/// `#[wasm_bindgen]` gera a "cola" que deixa o JavaScript chamar estas funções Rust. Elas leem
/// estáticos globais (`warmup::READY`, `showcase::BENCH_JSON`...) em vez de recursos do Bevy,
/// porque a página não tem acesso ao `World`.
#[cfg(target_arch = "wasm32")]
mod wasm_bridge {
    use wasm_bindgen::prelude::*;

    /// Versão do build (`fazendinha-cozy-hd2d-<versão do Cargo.toml>`), para conferir qual
    /// build a página carregou.
    #[wasm_bindgen]
    pub fn hd2d_version() -> String {
        format!("fazendinha-cozy-hd2d-{}", env!("CARGO_PKG_VERSION"))
    }

    /// Grava o estado mais recente da fazenda; a página chama em `pagehide` e quando a aba fica
    /// oculta (o loop do Bevy não roda numa aba oculta). Devolve se algo foi gravado.
    #[wasm_bindgen]
    pub fn hd2d_flush_exit_save() -> bool {
        crate::persistence::flush_staged_exit_save()
    }

    /// Verdadeiro quando o pré-aquecimento de shaders acabou (a página mantém o cartão de
    /// carregamento até lá).
    #[wasm_bindgen]
    pub fn hd2d_ready() -> bool {
        crate::warmup::READY.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Progresso do pré-aquecimento para o cartão de carregamento, no formato
    /// `"visuais feitos/total"`.
    #[wasm_bindgen]
    pub fn hd2d_loading_progress() -> String {
        use std::sync::atomic::Ordering::Relaxed;
        format!(
            "{}/{}",
            crate::warmup::PROGRESS.0.load(Relaxed),
            crate::warmup::PROGRESS.1.load(Relaxed)
        )
    }

    /// O relatório do pré-aquecimento (JSON; vazio até terminar).
    #[wasm_bindgen]
    pub fn hd2d_warmup_json() -> String {
        crate::warmup::REPORT
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    /// Resultado do benchmark de `?bench=1` (JSON; vazio até terminar).
    #[wasm_bindgen]
    pub fn hd2d_bench_json() -> String {
        crate::showcase::BENCH_JSON
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }
}
