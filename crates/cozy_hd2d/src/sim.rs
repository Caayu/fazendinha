//! Ponte entre o Bevy (entrada, tempo, câmera) e a simulação autoritativa `Game`.
//!
//! **Arquitetura híbrida.** A regra do jogo inteira mora num `fazendinha_wasm::world::Game`
//! comum, em Rust puro (o mesmo núcleo que o jogo 2D usa via WASM). O app HD-2D guarda a única
//! instância dele dentro de um `Resource` do Bevy (`SimResource`) e usa o ECS só para a
//! apresentação: cena 3D, atores, UI, áudio. Os sistemas deste módulo são o único lugar em que
//! a entrada do jogador vira chamadas à API pública do `Game` (`press_action`, `click_world`,
//! `select_slot`...) e em que o relógio do Bevy faz a simulação andar (`step_simulation`).
//!
//! **Entrada em camadas.** A entrada é consumida em camadas: primeiro menus e painéis (os
//! sistemas de UI rodam antes destes, na cadeia do `Update`, e preenchem
//! `UiState::cursor_over_ui` / `UiState::click_consumed`), depois os modais da simulação (loja,
//! diálogo, cozinha, resumo da manhã) e por fim o mundo. Um clique no mundo só age sobre o tile
//! sob o cursor se ele estiver ao alcance; a retícula mostra exatamente esse tile.
//!
//! **Fluxo por quadro** (ordem fixada pela cadeia em `main.rs`):
//!
//! ```text
//! UI (marca cursor_over_ui / click_consumed)
//!   → update_hover      raio do cursor contra o chão Y = 0 → tile alvo, alcance
//!   → gameplay_input    teclas, mouse, toque → comandos no Game, input_mask
//!   → step_simulation   Game::tick(dt)
//! ```
//!
//! Ordem de leitura sugerida: `SimResource` → `UiState` → `update_hover` → `gameplay_input` →
//! `HeldCommands` → `step_simulation`.

use bevy::{
    input::mouse::MouseWheel,
    prelude::*,
    window::{PrimaryWindow, WindowFocused},
};
use fazendinha_wasm::{
    types::{FishingMode, HOTBAR_SIZE},
    world::Game,
};

use crate::{
    actors::MainCamera,
    animator::{ImpactGate, PlayerAnim},
    coords::{world_to_sim, world_to_tile},
};

/// Um comando de mundo vindo do teclado ou do ponteiro.
///
/// Representar o comando como valor (em vez de chamar o `Game` direto) permite guardá-lo para
/// o quadro seguinte (`HeldCommands`) sem perder nenhum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WorldCommand {
    /// `Space`: usa o item na mão no tile à frente do jogador.
    Action,
    /// `E`: conversar, abrir, dormir, fazer carinho...
    Interact,
    /// Toque/clique numa posição da simulação (`wx`, `wy` em pixels da simulação); o botão
    /// esquerdo usa o item na mão, o direito interage (`right == true`).
    Click { wx: f32, wy: f32, right: bool },
    /// Botão direito sem nenhuma posição do mundo sob o ponteiro: interage com o que está à
    /// frente do jogador.
    InteractAhead,
}

impl WorldCommand {
    /// Executa o comando no `Game`, chamando o método público correspondente.
    ///
    /// `InteractAhead` usa `Game::interact` (interage com o que está à frente), não
    /// `press_interact` (que antes fecharia modais); a entrada do mundo já fica desligada com
    /// modais abertos.
    pub fn apply(self, game: &mut Game) {
        match self {
            Self::Action => game.press_action(),
            Self::Interact => game.press_interact(),
            Self::Click { wx, wy, right } => game.click_world(wx, wy, right),
            Self::InteractAhead => game.interact(),
        }
    }
}

/// Comandos que chegaram enquanto o impacto da ação anterior ainda estava por vir (D-28).
///
/// O animador segura a mudança visual do mundo (solo arado, rega...) até o quadro de impacto do
/// golpe (`ImpactGate`). Se um comando novo chega antes disso, esse impacto acontece na hora (as
/// partículas e a mudança no mundo aparecem neste quadro) e o comando novo roda no quadro
/// seguinte. Assim cada ação mostra o próprio resultado e nenhuma é perdida ou fundida com
/// outra; o atraso extra é de um quadro. Fila FIFO: o mais antigo fica no índice 0.
#[derive(Resource, Default)]
pub struct HeldCommands(pub Vec<WorldCommand>);

impl HeldCommands {
    /// Roda `cmd` agora ou, se o impacto de uma ação anterior ainda estiver por vir (ou já
    /// houver comandos na fila), faz esse impacto acontecer na hora e guarda `cmd` para depois.
    ///
    /// `now` é o tempo do Bevy em segundos (`Time::elapsed_secs`). Efeitos: pode mudar o `Game`
    /// (quando roda o comando) ou o estado do animador e do portão de impacto (quando adianta o
    /// impacto). Manter a ordem da fila evita que um comando novo "fure" a fila.
    pub fn submit(
        &mut self,
        cmd: WorldCommand,
        game: &mut Game,
        anim: &mut PlayerAnim,
        gate: &mut ImpactGate,
        now: f32,
    ) {
        if !self.0.is_empty() || anim.impact_pending(now, gate) {
            anim.land_now(now, gate);
            self.0.push(cmd);
        } else {
            cmd.apply(game);
        }
    }

    /// Roda o comando guardado mais antigo, uma vez que o impacto anterior já aconteceu (e o
    /// adianta, se ainda não aconteceu).
    ///
    /// Chamada por `gameplay_input` uma vez por quadro, antes de processar entrada nova: em cada
    /// quadro, ou um impacto pendente é adiantado ou um comando da fila roda (nunca os dois).
    /// `remove(0)` é O(n), mas a fila tem poucos itens.
    pub fn dispatch(
        &mut self,
        game: &mut Game,
        anim: &mut PlayerAnim,
        gate: &mut ImpactGate,
        now: f32,
    ) {
        if self.0.is_empty() {
            return;
        }
        if anim.impact_pending(now, gate) {
            anim.land_now(now, gate);
        } else {
            let cmd = self.0.remove(0);
            cmd.apply(game);
        }
    }
}

/// A simulação inteira do jogo, guardada como recurso do Bevy.
///
/// `Resource` é um valor único e global do `World`, acessado pelos sistemas com
/// `Res<SimResource>` (só leitura) ou `ResMut<SimResource>` (leitura e escrita). O agendador do
/// Bevy usa essas declarações para saber quais sistemas podem rodar em paralelo: dois sistemas
/// com `ResMut<SimResource>` nunca rodam ao mesmo tempo. É o coração da arquitetura híbrida: o
/// `Game` não sabe nada de Bevy, e o Bevy só o enxerga por este recurso.
#[derive(Resource)]
pub struct SimResource {
    /// A simulação autoritativa (estado do mundo, jogador, relógio, inventário...).
    pub game: Game,
    /// Incrementado sempre que `game` é substituído (jogo novo, carregar save, fim do
    /// pré-aquecimento): `manage_scene` compara com o seu próprio valor e reconstrói a cena do
    /// zero, limpando o cache.
    pub epoch: u32,
    /// Congela o relógio do jogo: atalho `P` com `--dev`; também usado pelo tour de capturas e
    /// pelo pré-aquecimento.
    pub clock_frozen: bool,
    /// Movimento injetado pelo benchmark, nos mesmos bits de `Game::input_mask` (1 = cima,
    /// 2 = baixo, 4 = esquerda, 8 = direita); somado (OU bit a bit) ao do teclado.
    pub scripted_mask: u8,
    /// Só no tour de capturas: uma ação congelada do jogador, `(item na mão, progresso 0..1 do
    /// golpe)`, para closes.
    pub pose_override: Option<(u16, f32)>,
}

/// Atalhos de desenvolvedor (horários pré-definidos, dormir na hora, congelar o relógio) só
/// existem com `--dev` (ou `?dev=1` no navegador); o jogo normal nunca os vê.
///
/// *Newtype* (`struct X(pub bool)`): um tipo próprio em volta de um `bool`, para poder ser um
/// recurso distinto de qualquer outro `bool`.
#[derive(Resource, Default, Clone, Copy)]
pub struct DevMode(pub bool);

/// Tela principal em que o app está.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// Tela de título com os espaços de save. A simulação não anda e nada é salvo
    /// automaticamente.
    MainMenu,
    /// Jogando: a simulação anda e a entrada vai para o mundo.
    Playing,
    /// Menu de pausa: a simulação para e a ambiência sonora silencia.
    Paused,
}

/// Painéis da UI que cobrem o mundo (abertos pelas teclas de atalho ou por botões da UI).
///
/// Enquanto um painel está aberto, o jogador não anda nem age no mundo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel {
    /// Mochila (tecla `I`).
    Bag,
    /// Habilidades (tecla `H`).
    Skills,
    /// Decoração (tecla `B`).
    Decor,
    /// Cozinha (tecla `C`).
    Kitchen,
    /// Moradores (tecla `R`).
    Residents,
    /// Mapa/atlas (tecla `M`).
    Atlas,
    /// Elevador da mina (tecla `G`).
    MineLift,
}

/// Estado da interface que não pertence à simulação: tela, painel, ponteiro, som, carregamento.
///
/// Escrito pelos sistemas de UI (`ui/`) e por `gameplay_input`; lido por quase todos os
/// sistemas de apresentação. Fica fora do `Game` porque não faz parte do save nem da regra.
#[derive(Resource)]
pub struct UiState {
    /// Tela atual (título, jogando, pausa).
    pub screen: Screen,
    /// Painel aberto, se houver.
    pub panel: Option<Panel>,
    /// Escrito pela camada de UI a cada quadro: o ponteiro está sobre um nó interativo da UI.
    pub cursor_over_ui: bool,
    /// Escrito pela camada de UI quando ela tratou o clique deste quadro (o mundo o ignora).
    pub click_consumed: bool,
    /// A última entrada veio do mouse/toque (a retícula segue o cursor) ou do teclado (a
    /// retícula marca o tile à frente do jogador).
    pub mouse_mode: bool,
    /// HUD visível.
    pub hud_visible: bool,
    /// Som desligado.
    pub muted: bool,
    /// Volume geral, `0..1` (padrão 0,8), lido por `audio::update_audio`.
    pub volume: f32,
    /// Pergunta de confirmação (por exemplo, apagar um save); bloqueia tudo abaixo dela.
    pub confirm: Option<crate::ui::Confirm>,
    /// Puxando a linha da pesca com o botão esquerdo/toque (trava até soltar).
    pub reel_mouse: bool,
    /// Puxando a linha da pesca com `Space` (trava até soltar).
    pub reel_key: bool,
    /// `Esc` já foi tratado pelos menus neste quadro.
    pub esc_consumed: bool,
    /// Pré-aquecimento de shaders em andamento `(visuais feitos, total)`: o painel de
    /// carregamento está na tela (ver `warmup.rs`).
    pub loading: Option<(u16, u16)>,
}

impl Default for UiState {
    /// Estado inicial: tela de título, nada aberto, modo mouse, HUD visível, volume 0,8.
    fn default() -> Self {
        Self {
            screen: Screen::MainMenu,
            panel: None,
            cursor_over_ui: false,
            click_consumed: false,
            mouse_mode: true,
            hud_visible: true,
            muted: false,
            volume: 0.8,
            confirm: None,
            reel_mouse: false,
            reel_key: false,
            esc_consumed: false,
            loading: None,
        }
    }
}

impl UiState {
    /// Verdadeiro quando cliques no mundo e a retícula estão ativos: jogando, sem painel e sem
    /// confirmação aberta. (Modais da simulação são checados à parte com `Game::modal_open`.)
    pub fn accepts_world_input(&self) -> bool {
        self.screen == Screen::Playing && self.panel.is_none() && self.confirm.is_none()
    }

    /// Verdadeiro quando teclas de mundo (como o zoom da câmera) são aceitas. Hoje é a mesma
    /// regra de `accepts_world_input`; o nome separado deixa a intenção clara em quem chama.
    pub fn accepts_world_keys(&self) -> bool {
        self.accepts_world_input()
    }
}

/// O tile que a próxima ação vai afetar, como a retícula o mostra.
///
/// Escrito por `update_hover`; lido por `gameplay_input`, pela retícula
/// (`actors::sync_reticle`), pelo animador e pela jornada de testes.
#[derive(Resource, Default)]
pub struct Hover {
    /// Tile alvo `(tx, ty)`, ou `None` se estiver fora do mapa.
    pub tile: Option<(i32, i32)>,
    /// Ponto do chão sob o cursor (pixels da simulação), se o cursor estiver sobre o mundo.
    pub cursor_sim: Option<(f32, f32)>,
    /// O tile alvo está ao alcance da ferramenta (senão a retícula fica vermelha e o clique
    /// esquerdo não age).
    pub in_reach: bool,
}

/// Projeta o cursor no chão andável (`Y = 0`) e decide o tile alvo.
///
/// Sistema de `Update`, logo depois da UI e antes de `gameplay_input`. Parâmetros do Bevy:
///
/// * `Query<&Window, With<PrimaryWindow>>`: a janela principal (o filtro `With` exige o
///   componente marcador sem lê-lo); `Query<(&Camera, &GlobalTransform), With<MainCamera>>`:
///   a câmera do jogo e a sua transformação já propagada para o espaço do mundo;
/// * `MessageReader<CursorMoved>`: lê as mensagens (eventos) de movimento do cursor emitidas
///   desde a última execução deste sistema; cada sistema tem o seu próprio "cursor de leitura";
/// * `Res<ButtonInput<KeyCode>>` e `Res<Touches>`: estado de teclas e toques neste quadro.
///
/// **Picking por raio.** A câmera é ortográfica e olha para baixo a 40°. Para o pixel `pos`
/// (pixels lógicos, origem no canto superior esquerdo), `viewport_to_world` devolve um raio
/// `origem + d · direção`: numa câmera ortográfica todos os raios têm a mesma direção (a da
/// câmera) e só a origem muda com o pixel. A interseção com o plano do chão (ponto `P0 = 0`,
/// normal `n = +Y`) resolve
///
/// ```text
/// (origem + d · direção - P0) · n = 0
/// d = (P0 - origem) · n / (direção · n) = -origem.y / direção.y
/// ```
///
/// `intersect_plane` devolve `None` se o raio for paralelo ao plano (`direção · n ≈ 0`) ou se o
/// ponto ficar atrás da origem (`d <= 0`); aqui `direção.y < 0` e `origem.y > 0`, então `d > 0`.
/// O ponto `origem + d · direção` tem `Y = 0` e vira pixels da simulação com `world_to_sim`.
/// Funciona porque todo tile andável fica exatamente em `Y = 0` (teste
/// `walkable_tiles_stay_flat_on_every_outdoor_map`).
///
/// **Decisão do tile.** No modo mouse, com o cursor fora da UI e dentro do mapa, o alvo é o
/// tile sob o cursor e `in_reach` vem de `Game::click_target` (a mesma regra que o núcleo usa
/// para agir). Caso contrário (teclado, cursor sobre a UI ou fora do mapa), o alvo é o tile à
/// frente do jogador, sempre ao alcance. O alvo também é copiado para `Game::hover_tx/ty`
/// (campos que o renderizador 2D usa; nenhum sistema do HD-2D os lê).
#[allow(clippy::too_many_arguments)]
pub fn update_hover(
    windows: Query<&Window, With<PrimaryWindow>>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut cursor_moved: MessageReader<CursorMoved>,
    keys: Res<ButtonInput<KeyCode>>,
    touches: Res<Touches>,
    mut ui: ResMut<UiState>,
    mut sim: ResMut<SimResource>,
    mut hover: ResMut<Hover>,
) {
    // Mexer o mouse ou tocar na tela volta ao modo mouse; andar ou usar `Space` volta ao modo
    // teclado (a retícula passa a marcar o tile à frente).
    if cursor_moved.read().count() > 0 || touches.any_just_pressed() {
        ui.mouse_mode = true;
    }
    let movement = [
        KeyCode::KeyW,
        KeyCode::KeyA,
        KeyCode::KeyS,
        KeyCode::KeyD,
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
        KeyCode::ArrowLeft,
        KeyCode::ArrowRight,
        KeyCode::Space,
    ];
    if keys.any_just_pressed(movement) {
        ui.mouse_mode = false;
    }
    hover.cursor_sim = None;
    let game = &mut sim.game;
    if let (Ok(window), Ok((camera, cam_tf))) = (windows.single(), cam_q.single()) {
        // O dedo nas telas de toque, senão o cursor do mouse (o mesmo caminho de ponteiro para
        // os dois). O dedo vence: num notebook com tela de toque o cursor parado do mouse pode
        // estar sobre a janela.
        if let Some(pos) = touches
            .first_pressed_position()
            .or_else(|| window.cursor_position())
        {
            if let Ok(ray) = camera.viewport_to_world(cam_tf, pos) {
                if let Some(d) = ray.intersect_plane(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y)) {
                    let hit = ray.get_point(d);
                    hover.cursor_sim = Some(world_to_sim(hit));
                }
            }
        }
    }
    // Tile sob o cursor, com o mesmo arredondamento do núcleo (`floor` e `>> 4`).
    let cursor_tile = hover
        .cursor_sim
        .map(|(x, y)| world_to_tile(crate::coords::sim_to_world(x, y)));
    // Dimensões do mapa atual, em tiles.
    let (w, h) = game.map_dims(game.map);
    let inside = |t: (i32, i32)| t.0 >= 0 && t.1 >= 0 && t.0 < w as i32 && t.1 < h as i32;
    if ui.mouse_mode && !ui.cursor_over_ui {
        if let Some(t) = cursor_tile.filter(|t| inside(*t)) {
            hover.tile = Some(t);
            hover.in_reach = game.click_target(t.0, t.1).is_some();
            game.hover_tx = t.0;
            game.hover_ty = t.1;
            return;
        }
    }
    let front = game.front_tile();
    hover.tile = if inside(front) { Some(front) } else { None };
    hover.in_reach = true;
    game.hover_tx = front.0;
    game.hover_ty = front.1;
}

/// Teclado, mouse e toque durante o jogo (depois que a camada de UI teve a sua vez).
///
/// Sistema de `Update`, entre `update_hover` e `step_simulation`. Lê `ButtonInput` (que
/// distingue `just_pressed`, só no quadro em que a tecla desceu, de `pressed`, enquanto estiver
/// segurada), `Touches`, as mensagens da roda do mouse e de foco da janela.
///
/// Ordem de prioridade, de cima para baixo:
///
/// 1. perdeu o foco da janela → solta tudo (movimento, pesca, fila) e sai;
/// 2. fora da tela `Playing` → idem, descartando a roda do mouse;
/// 3. `Esc`: fecha confirmação > painel > modal da simulação > abre a pausa;
/// 4. confirmação aberta → nada mais;
/// 5. roda um comando guardado (`HeldCommands::dispatch`), salvo com painel/modal aberto;
/// 6. atalhos de painel (`I H B C R M G`), números da hotbar (`1..9, 0`), roda do mouse;
/// 7. `E` (interagir), pesca (segurar `Space`/botão para puxar), `Space` (ação);
/// 8. clique esquerdo/direito no mundo (só se a UI não consumiu o clique);
/// 9. movimento `WASD`/setas → `Game::input_mask`;
/// 10. atalhos de desenvolvedor, com `--dev`.
///
/// Efeitos colaterais: chama métodos do `Game` (direto ou via `HeldCommands`), escreve
/// `Game::input_mask`, `Game::fishing.reel_hold` e campos de `UiState`; pode adiantar impactos
/// do animador. Um toque conta como clique esquerdo; um dedo segurado puxa a linha como o botão.
#[allow(clippy::too_many_arguments)]
pub fn gameplay_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    mut wheel: MessageReader<MouseWheel>,
    mut focus: MessageReader<WindowFocused>,
    dev: Res<DevMode>,
    hover: Res<Hover>,
    time: Res<Time>,
    mut ui: ResMut<UiState>,
    mut sim: ResMut<SimResource>,
    mut anim: ResMut<PlayerAnim>,
    mut gate: ResMut<ImpactGate>,
    mut held_cmds: ResMut<HeldCommands>,
) {
    // Segundos desde o início do app (relógio do Bevy, não o do jogo).
    let now = time.elapsed_secs();
    let lost_focus = focus.read().any(|f| !f.focused);
    // Um toque é um clique esquerdo; segurar o dedo puxa a linha como segurar o botão.
    let left_pressed = mouse.just_pressed(MouseButton::Left) || touches.any_just_pressed();
    let left_held = mouse.pressed(MouseButton::Left) || touches.iter().next().is_some();
    let scripted = sim.scripted_mask;
    let game = &mut sim.game;
    if lost_focus {
        // Nunca continuar andando ou puxando a linha depois que a janela perde o foco (o aviso
        // de tecla solta pode nunca chegar).
        game.input_mask = 0;
        game.fishing.reel_hold = false;
        ui.reel_key = false;
        ui.reel_mouse = false;
        held_cmds.0.clear();
        return;
    }
    if ui.screen != Screen::Playing {
        game.input_mask = 0;
        game.fishing.reel_hold = false;
        // Marca as mensagens da roda como lidas, para não serem aplicadas ao voltar ao jogo.
        wheel.clear();
        held_cmds.0.clear();
        return;
    }

    // Esc: confirmação > painel > modal da simulação > menu de pausa.
    if keys.just_pressed(KeyCode::Escape) && !ui.esc_consumed {
        if ui.confirm.is_some() {
            ui.confirm = None;
        } else if ui.panel.is_some() {
            ui.panel = None;
        } else if game.modal_open() {
            game.close_modals();
        } else {
            ui.screen = Screen::Paused;
            game.input_mask = 0;
            held_cmds.0.clear();
            return;
        }
    }
    if ui.confirm.is_some() {
        game.input_mask = 0;
        held_cmds.0.clear();
        return;
    }

    // Comandos guardados no quadro anterior rodam agora, um por quadro, cada um depois do
    // impacto do anterior.
    if ui.panel.is_some() || game.modal_open() {
        held_cmds.0.clear();
    } else {
        held_cmds.dispatch(game, &mut anim, &mut gate, now);
    }
    // Comandos de mundo novos: rodam na hora, a não ser que o impacto de uma ação anterior
    // ainda esteja por vir. A closure captura `held_cmds`, `anim`, `gate` e `now` por
    // referência; o `Game` é passado a cada chamada porque também é usado fora dela.
    let mut submit =
        |cmd: WorldCommand, game: &mut Game| held_cmds.submit(cmd, game, &mut anim, &mut gate, now);

    // Atalhos de painel (as mesmas letras do jogo 2D): a mesma tecla abre e fecha; abrir um
    // painel fecha os modais da simulação.
    for (key, panel) in [
        (KeyCode::KeyI, Panel::Bag),
        (KeyCode::KeyH, Panel::Skills),
        (KeyCode::KeyB, Panel::Decor),
        (KeyCode::KeyC, Panel::Kitchen),
        (KeyCode::KeyR, Panel::Residents),
        (KeyCode::KeyM, Panel::Atlas),
        (KeyCode::KeyG, Panel::MineLift),
    ] {
        if keys.just_pressed(key) {
            ui.panel = if ui.panel == Some(panel) {
                None
            } else {
                Some(panel)
            };
            game.close_modals();
        }
    }

    // `1`..`9` escolhem os espaços 0..8 da hotbar e `0` o espaço 9.
    for (i, key) in [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
        KeyCode::Digit0,
    ]
    .into_iter()
    .enumerate()
    {
        if keys.just_pressed(key) {
            game.select_slot(i);
        }
    }
    if !ui.cursor_over_ui && ui.panel.is_none() && !game.modal_open() {
        // Roda para cima: espaço anterior; para baixo: próximo, dando a volta na hotbar. Somar
        // `HOTBAR_SIZE - 1` em vez de subtrair 1 evita o estouro negativo de `usize` no espaço 0.
        // Valores de `ev.y` entre -0,05 e 0,05 são ignorados.
        for ev in wheel.read() {
            if ev.y > 0.05 {
                game.select_slot((game.selected_slot + HOTBAR_SIZE - 1) % HOTBAR_SIZE);
            } else if ev.y < -0.05 {
                game.select_slot((game.selected_slot + 1) % HOTBAR_SIZE);
            }
        }
    } else {
        wheel.clear();
    }

    if keys.just_pressed(KeyCode::KeyE) {
        if ui.panel.is_some() {
            ui.panel = None;
        } else {
            submit(WorldCommand::Interact, game);
        }
    }

    // Minijogo da pesca: segurar `Space` ou o botão esquerdo para puxar a linha. Cada fonte
    // "trava" ao ser pressionada durante a fase de puxar e solta quando é liberada.
    let reeling = game.fishing.mode == FishingMode::Reeling;
    if reeling {
        if keys.just_pressed(KeyCode::Space) {
            ui.reel_key = true;
        }
        if left_pressed && !ui.click_consumed {
            ui.reel_mouse = true;
        }
    }
    if !keys.pressed(KeyCode::Space) {
        ui.reel_key = false;
    }
    if !left_held {
        ui.reel_mouse = false;
    }
    game.fishing.reel_hold = reeling && (ui.reel_key || ui.reel_mouse);

    if keys.just_pressed(KeyCode::Space) && !reeling {
        // `Space` primeiro dispensa o resumo da manhã ou o diálogo; senão é a ação do item.
        if !game.morning_summary.is_empty() || game.active_dialogue_npc >= 0 {
            game.close_modals();
        } else if ui.panel.is_none() {
            submit(WorldCommand::Action, game);
        }
    }

    // O clique pertence ao mundo: sem painel, ponteiro fora da UI, clique não consumido, sem
    // modal da simulação.
    let world =
        ui.panel.is_none() && !ui.cursor_over_ui && !ui.click_consumed && !game.modal_open();
    if world && !reeling {
        if left_pressed {
            ui.mouse_mode = true;
            if game.fishing.mode != FishingMode::Idle {
                // Fisga o peixe (ou cancela uma puxada cedo demais), como no jogo 2D.
                let (fx, fy) = game.front_tile();
                game.use_active_item(fx, fy);
            } else if let Some((wx, wy)) = hover.cursor_sim {
                // Tile do clique com o mesmo arredondamento de `Game::click_world`.
                let tile = ((wx.floor() as i32) >> 4, (wy.floor() as i32) >> 4);
                if game.click_target(tile.0, tile.1).is_some() || character_under(game, wx, wy) {
                    submit(
                        WorldCommand::Click {
                            wx,
                            wy,
                            right: false,
                        },
                        game,
                    );
                }
                // Fora do alcance: a retícula vermelha já avisa; nunca agir sobre outro tile.
            }
        }
        if mouse.just_pressed(MouseButton::Right) {
            if let Some((wx, wy)) = hover.cursor_sim {
                submit(
                    WorldCommand::Click {
                        wx,
                        wy,
                        right: true,
                    },
                    game,
                );
            } else {
                submit(WorldCommand::InteractAhead, game);
            }
        }
    }

    // Movimento bloqueado sob painéis e modais. Bits de `Game::input_mask`:
    // 1 = cima (norte), 2 = baixo (sul), 4 = esquerda (oeste), 8 = direita (leste).
    let mut mask = 0u8;
    if ui.panel.is_none() && !game.modal_open() {
        if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
            mask |= 1;
        }
        if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
            mask |= 2;
        }
        if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
            mask |= 4;
        }
        if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
            mask |= 8;
        }
    }
    game.input_mask = mask | scripted;

    if dev.0 {
        dev_shortcuts(&keys, &mut sim);
    }
}

/// Espelha a prioridade de personagens de `Game::click_world`: cliques em moradores ou animais
/// próximos funcionam mesmo quando o tile deles está um pouco fora do alcance da ferramenta.
///
/// Usa os próprios testes de acerto da simulação (`npc_at_click`, `animal_at_click`), então os
/// dois frontends não podem discordar sobre o que está sob o cursor. `wx`, `wy` em pixels da
/// simulação.
fn character_under(game: &Game, wx: f32, wy: f32) -> bool {
    game.npc_at_click(wx, wy).is_some() || game.animal_at_click(wx, wy).is_some()
}

/// Atalhos de desenvolvedor (só com `--dev`/`?dev=1`), chamados no fim de `gameplay_input`.
///
/// * `F5`–`F8`: põem o relógio em 06:15, 12:30, 17:45 e 21:00 (minutos de jogo 375, 750, 1065 e
///   1260), para conferir a iluminação;
/// * `P`: congela/descongela o relógio (`SimResource::clock_frozen`);
/// * `N`: dorme na hora (`Game::sleep_now`, avança o dia);
/// * `F9`/`F10`: próxima estação/próximo clima (`from_u8` dá a volta: `& 3` e `% 3`).
///
/// Cada atalho mostra um aviso (*toast*) no jogo.
fn dev_shortcuts(keys: &ButtonInput<KeyCode>, sim: &mut SimResource) {
    let presets = [
        (KeyCode::F5, 375.0, "Amanhecer (06:15)"),
        (KeyCode::F6, 750.0, "Meio-dia (12:30)"),
        (KeyCode::F7, 1065.0, "Entardecer (17:45)"),
        (KeyCode::F8, 1260.0, "Noite (21:00)"),
    ];
    for (k, minutes, label) in presets {
        if keys.just_pressed(k) {
            sim.game.minutes = minutes;
            sim.game.show_toast(&format!("[dev] Iluminação: {label}"));
        }
    }
    if keys.just_pressed(KeyCode::KeyP) {
        sim.clock_frozen = !sim.clock_frozen;
        sim.game.show_toast(if sim.clock_frozen {
            "[dev] Relógio pausado"
        } else {
            "[dev] Relógio retomado"
        });
    }
    if keys.just_pressed(KeyCode::KeyN) {
        sim.game.sleep_now();
    }
    if keys.just_pressed(KeyCode::F9) {
        sim.game.season = fazendinha_wasm::types::Season::from_u8(sim.game.season as u8 + 1);
        sim.game
            .show_toast(&format!("[dev] Estação: {}", sim.game.season.name()));
    }
    if keys.just_pressed(KeyCode::F10) {
        sim.game.weather = fazendinha_wasm::types::Weather::from_u8(sim.game.weather as u8 + 1);
        sim.game
            .show_toast(&format!("[dev] Clima: {}", sim.game.weather.name()));
    }
}

/// Avança a simulação enquanto se joga. Menus e a pausa a congelam; os modais ficam a cargo da
/// própria simulação (ela congela o relógio enquanto eles estão abertos).
///
/// Sistema de `Update`, depois de `gameplay_input` (então o `input_mask` deste quadro já está
/// valendo) e antes do autosave e da sincronização dos atores.
///
/// **Passo de tempo variável.** Chama `Game::tick(dt)` uma vez por quadro renderizado, com
/// `dt` = duração do quadro anterior em segundos reais, limitada a 0,1 s aqui (e a 0,05 s
/// dentro de `Game::tick`). O núcleo multiplica velocidades por `dt` (o relógio anda 7 minutos
/// de jogo por segundo real), então o jogo anda na mesma velocidade a 30 ou 144 quadros por
/// segundo. Com o limite, num engasgo longo a simulação anda mais devagar que o tempo real em
/// vez de dar um passo grande de uma vez.
/// Não há passo fixo com acumulador (o `FixedUpdate` do Bevy não é usado); nas gravações de
/// vídeo o tempo do Bevy é que avança exatamente 1/30 s por quadro (`recorder::time_step`).
///
/// **Relógio congelado.** Com `clock_frozen`, os minutos voltam ao valor de antes do `tick`,
/// a não ser que o dia ou a estação tenham mudado no meio (por exemplo, ao dormir); o resto da
/// simulação (movimento, animais) continua andando.
pub fn step_simulation(time: Res<Time>, ui: Res<UiState>, mut sim: ResMut<SimResource>) {
    if ui.screen != Screen::Playing {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    let minutes = sim.game.minutes;
    let (day, season) = (sim.game.day, sim.game.season);
    sim.game.tick(dt);
    if sim.clock_frozen && sim.game.day == day && sim.game.season == season {
        sim.game.minutes = minutes;
    }
}
