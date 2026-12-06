//! Interface do app HD-2D (Bevy UI): tela de título e espaços de save, menu de pausa, HUD, os
//! modais da simulação (lojas, diálogo, cozinha, resumo da manhã) e os painéis do jogador
//! (mochila, habilidades, decoração, moradores, atlas, elevador da mina).
//!
//! # Onde fica na arquitetura
//!
//! O núcleo de simulação em Rust puro (`src/`, crate `fazendinha_wasm`) é a fonte da verdade e
//! tem dois frontends: o 2D em WASM (`web/` + `src/render`) e este app HD-2D em Bevy
//! (`crates/cozy_hd2d`). Aqui o `Game` mora dentro do recurso `SimResource` e o ECS cuida só da
//! apresentação. A UI segue duas regras para não duplicar regras de jogo:
//!
//! * **leitura**: HUD e telas recebem `Res<SimResource>` e só *mostram* campos do `Game` (ouro,
//!   inventário, relógio...). Um botão desabilitado é apenas uma prévia para o jogador;
//! * **escrita**: um clique vira uma `Action` na fila `PendingActions`; `screens::apply_actions`
//!   a traduz numa chamada a um método do `Game` (`shop_buy_item`, `unlock_node`...), que
//!   revalida tudo. Se prévia e regra divergirem, vale a regra do núcleo.
//!
//! # Fluxo de um quadro (`Update`, ver `main.rs`)
//!
//! ```text
//! record_frame_time → ui_scale_system → ui_pointer_system → ui_scroll_system
//!   → screens::menu_keys → screens::apply_actions     (a UI tem a vez primeiro)
//!   → sim::update_hover → sim::gameplay_input          (respeitam cursor_over_ui e
//!                                                        click_consumed)
//!   → sim::step_simulation (Game::tick) → autosave → cena 3D
//!   → hud::update_hud → hud::update_fishing_widget → screens::refresh_overlay
//! ```
//!
//! # Conceitos de `bevy_ui` usados
//!
//! * `Node`: o "div" do Bevy. Carrega o layout em estilo CSS/flexbox (`flex_direction`,
//!   `justify_content` no eixo principal, `align_items` no eixo cruzado, `column_gap`/`row_gap`,
//!   `padding`, `border`, `position_type: Absolute` + `left/top`). `Val::Px` são pixels lógicos
//!   multiplicados por `UiScale`; `Val::Percent` é relativo ao pai. O Bevy resolve o layout
//!   depois de `Update`.
//! * `BackgroundColor`, `BorderColor`, `ImageNode` e `Text` são outros componentes na mesma
//!   entidade: cor de fundo, cor da borda, imagem esticada no retângulo do nó e texto.
//! * `Visibility::Hidden` esconde o nó e os filhos, mas ele continua ocupando espaço no layout;
//!   `Display::None` (campo de `Node`) o tira do layout. `InheritedVisibility` é a visibilidade
//!   já combinada com a dos ancestrais, calculada pelo Bevy no fim do quadro.
//! * Hierarquia: `commands.spawn(...).with_children(|p| ...)` cria filhos por meio de
//!   `ChildSpawnerCommands`. `Commands` são *adiados*: as entidades só passam a existir quando os
//!   comandos são aplicados, depois do sistema que os emitiu.
//! * `GlobalZIndex`/`ZIndex`: ordem de desenho (HUD em 10, overlay em 20, prompt acima dele).
//!
//! # Entrada: camadas em vez de `Interaction`
//!
//! O Bevy oferece o componente `Interaction` (`None`/`Hovered`/`Pressed`) para botões. Este
//! projeto não o usa: cada nó clicável tem `RelativeCursorPosition` (o Bevy diz se o ponteiro
//! está no retângulo do nó, respeitando recortes, mas não se outro nó o cobre) e um `UiButton`
//! com uma camada (`LAYER_HUD < LAYER_OVERLAY < LAYER_CONFIRM`). `ui_pointer_system` acha a
//! camada mais alta sob o ponteiro e só ela reage. Assim um clique tratado aqui nunca chega ao
//! mundo (`UiState::click_consumed`) e um toque pode disparar ao *levantar* o dedo
//! (`TouchGesture`).
//!
//! # Detecção de mudança
//!
//! Escrever num componente por `Mut<T>`/`ResMut<T>` o marca como alterado mesmo que o valor seja
//! igual, e os sistemas internos do Bevy (layout, texto, renderização) só refazem trabalho para o
//! que mudou (filtros `Changed<T>` e afins). Por isso o código daqui sempre compara antes de
//! escrever (`if bg.0 != want { bg.0 = want }`). A UI não usa filtros `Changed<T>` nas próprias
//! consultas: ela evita *gerar* mudanças falsas para os sistemas que usam.
//!
//! # Ordem de leitura
//!
//! 1. paleta, `Action`, `UiButton`/`UiBlocker` (o vocabulário);
//! 2. helpers de widget (`text`, `button_with`, `card`...);
//! 3. `setup_ui` e `ui_pointer_system` (entrada);
//! 4. `hud.rs` (atualização campo a campo) e `screens.rs` (reconstrução por assinatura);
//! 5. telemetria de quadros e glifos procedurais, no fim deste arquivo.
//!
//! O texto usa a Fira Sans embutida para que os acentos saiam iguais no desktop e no navegador;
//! símbolos que a fonte não tem (corações, estações, clima) são ícones desenhados em código.

/// HUD de jogo: status, hotbar, dica, aviso e minijogo de pesca (atualizado a cada quadro).
pub mod hud;
/// Telas e modais de tela cheia (reconstruídos por assinatura), ações, teclado dos menus e
/// autosave.
pub mod screens;

use std::collections::HashMap;

use bevy::{
    ecs::hierarchy::ChildSpawnerCommands,
    input::mouse::{MouseScrollUnit, MouseWheel},
    prelude::*,
    text::{FontSize, FontSource},
    ui::RelativeCursorPosition,
    window::PrimaryWindow,
};
use fazendinha_wasm::{
    hd2d_sprites::render_item_icon_rgba, render::render_portrait_buf, types::item_is_tool,
    world::Game,
};

use crate::{
    materials::make_pixel_art_image,
    sim::{Panel, UiState},
};

// ---------------------------------------------------------------------------------------------
// Paleta (papel creme quente, tinta de nogueira, botões verde-prado — nunca sépia ou medieval).
// Cores em sRGB com componentes de 0 a 1; `srgba` acrescenta a opacidade (alfa).

/// Fundo das janelas de papel (creme claro).
pub const PAPER: Color = Color::srgb(0.995, 0.962, 0.885);
/// Papel mais escuro: cabeçalhos de janela, abas inativas e trilhos de barra.
pub const PAPER_DEEP: Color = Color::srgb(0.965, 0.905, 0.790);
/// Fundo dos cartões (`card`) sobre o papel.
pub const CARD: Color = Color::srgb(1.0, 0.985, 0.945);
/// Borda dos cartões e das abas e linha sob o cabeçalho das janelas.
pub const CARD_LINE: Color = Color::srgb(0.86, 0.75, 0.57);
/// Moldura marrom das janelas, do prompt de confirmação e dos retratos.
pub const FRAME: Color = Color::srgb(0.56, 0.38, 0.22);
/// Tinta principal: títulos e textos importantes sobre o papel.
pub const INK: Color = Color::srgb(0.30, 0.20, 0.12);
/// Tinta suave: textos secundários, notas e dicas.
pub const INK_SOFT: Color = Color::srgb(0.47, 0.35, 0.24);
/// Verde de estado positivo (sucesso, ingredientes suficientes, região atual no atlas).
pub const GOOD: Color = Color::srgb(0.20, 0.52, 0.24);
/// Vermelho de estado negativo (erros, falta de ingredientes, save danificado).
pub const BAD: Color = Color::srgb(0.72, 0.24, 0.20);
/// Fundo escuro translúcido do HUD (alfa 0,84: o mundo aparece levemente por trás).
pub const HUD_BG: Color = Color::srgba(0.17, 0.14, 0.11, 0.84);
/// Borda dourada translúcida dos cartões e botões do HUD.
pub const HUD_LINE: Color = Color::srgba(0.90, 0.78, 0.54, 0.80);
/// Texto claro sobre o fundo escuro do HUD.
pub const HUD_TEXT: Color = Color::srgb(0.99, 0.96, 0.89);
/// Texto secundário do HUD (habilidades, números das teclas da hotbar).
pub const HUD_SOFT: Color = Color::srgb(0.86, 0.80, 0.68);
/// Véu escuro translúcido atrás das janelas do overlay (o mundo fica visível, mas apagado).
pub const BACKDROP: Color = Color::srgba(0.10, 0.12, 0.16, 0.46);

/// Camada de ponteiro do HUD, a mais baixa.
///
/// Camadas decidem quem recebe o clique quando nós se sobrepõem: `ui_pointer_system` calcula a
/// camada mais alta sob o ponteiro e só os botões dela reagem. Ordem:
/// `LAYER_HUD < LAYER_OVERLAY < LAYER_CONFIRM`.
pub const LAYER_HUD: u8 = 0;
/// Camada das janelas de tela cheia (menus, modais e painéis de `screens.rs`).
pub const LAYER_OVERLAY: u8 = 1;
/// Camada do prompt de confirmação, acima de tudo.
pub const LAYER_CONFIRM: u8 = 2;

// ---------------------------------------------------------------------------------------------
// Ações: o que cada botão pede quando é clicado.

/// Pedido feito por um botão da UI, aplicado depois por `screens::apply_actions`.
///
/// Os botões não executam código ao serem clicados: cada `UiButton` guarda uma `Action` (um
/// dado, não uma closure) e `ui_pointer_system` a empurra em `PendingActions`. Separar "o que
/// foi pedido" de "como aplicar" deixa a ação comparável (`PartialEq`, usado pelo toque que
/// sobrevive à reconstrução do painel), testável e fora do código de layout. Ações de jogo
/// viram chamadas a métodos do `Game`, que revalidam as regras.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    // Tela de título e espaços de save.
    /// Joga o save mais recente (`SaveStore::latest`); vira um `PlaySlot`.
    Continue,
    /// Abre a lista de espaços; `load` só troca o título ("Carregar" × "Iniciar jogo").
    OpenSlots { load: bool },
    /// Joga o perfil com este id: carrega o save ou começa um `Game` novo se ainda não houver.
    PlaySlot(String),
    /// Abre a tela de criação para o espaço de índice dado (0 a `SLOT_LIMIT - 1`).
    NewInSlot(usize),
    /// Mostra o prompt de confirmação antes de apagar o perfil com este id.
    AskDelete(String),
    /// Apaga de fato o perfil (só chega aqui pelo "sim" do prompt).
    Delete(String),
    /// Grava uma cópia do save do perfil para o jogador guardar.
    ExportSlot(String),
    /// Importa arquivos `.faz` (pasta de importação no desktop, seletor de arquivo no navegador).
    ImportSave,
    /// Copia os saves do jogo 2D deste navegador para espaços livres.
    ImportLegacy,
    /// Cria a fazenda com o nome digitado (`MenuState::name_input`) e começa a jogar.
    CreateFarm,
    /// Volta um nível: da criação para a lista de espaços, da lista para o título.
    BackToTitle,
    /// Salva (se houver partida em andamento) e fecha o app.
    Quit,
    // Menu de pausa.
    /// Fecha o menu de pausa e volta ao jogo.
    Resume,
    /// Salva agora; a resposta vai para a mensagem do menu ou para um aviso (toast) no jogo.
    SaveNow,
    /// Salva e abre a lista de espaços para carregar outro save.
    PauseLoad,
    /// Salva e volta à tela de título.
    ToMenu,
    /// Liga ou desliga o som (`UiState::muted`).
    ToggleMute,
    /// Muda o volume em passos de 10% (`+1` ou `-1`), limitado a 0–100%.
    Volume(i8),
    // Prompt de confirmação.
    /// Executa a ação guardada em `UiState::confirm` e fecha o prompt.
    ConfirmYes,
    /// Fecha o prompt sem fazer nada.
    ConfirmNo,
    // HUD.
    /// Abre o painel (ou o fecha, se já estiver aberto) e fecha os modais da simulação.
    TogglePanel(Panel),
    /// Seleciona o espaço da hotbar (0 a `HOTBAR_SIZE - 1`).
    SelectSlot(usize),
    /// Abre o menu de pausa.
    OpenPause,
    // Modais da simulação e painéis do jogador.
    /// Fecha o painel, os modais da simulação e a seleção de troca da mochila.
    CloseAll,
    /// Fecha o resumo da manhã ("Levantar da cama").
    DismissMorning,
    /// Troca a aba da loja: `true` = vender, `false` = comprar/aprimorar.
    ShopTab(bool),
    /// Compra `(id do item, quantidade)` por `Game::shop_buy_item`.
    BuyItem(u16, u16),
    /// Compra um animal: 0 galinha, 1 vaca, 2 ovelha (`Game::shop_buy_animal`).
    BuyAnimal(u32),
    /// Aprimora a ferramenta de índice 0–4 em `Game::tool_levels` (enxada ... foice).
    UpgradeTool(usize),
    /// Vende do espaço de inventário dado; `true` vende a pilha inteira, `false` uma unidade.
    Sell(usize, bool),
    /// Dá ao morador do diálogo aberto o item do espaço de inventário dado.
    Gift(usize),
    /// Prepara a receita de índice dado em `COOKING_RECIPES`.
    Cook(usize),
    /// Aba da mochila: 0 itens, 1 rebanho, 2 plantações, 3 peixes.
    BagTab(u8),
    /// Clique num espaço do inventário (0 a `INV_SIZE - 1`): escolhe a origem da troca ou troca.
    InvCell(usize),
    /// Aba da árvore de habilidades (índice da habilidade, 0 a `SKILL_COUNT - 1`).
    SkillTab(u8),
    /// Aprende o nó de índice dado em `NODES` (gasta 1 ponto de habilidade).
    UnlockNode(usize),
    /// Fabrica a receita de oficina de índice dado em `RECIPES`.
    Craft(usize),
    /// Compra a peça de decoração com este id de item.
    BuyDecor(u16),
    /// Reforma a casa para o próximo nível.
    UpgradeHouse,
    /// Cor do telhado: 0 terracota, 1 azul, 2 rosa.
    HouseStyle(u8),
    /// Elevador da mina: vai ao andar dado; `0` volta à Montanha da Mina.
    MineTravel(u16),
    /// Dorme agora (atalho do atlas) e avança para o próximo dia.
    SleepNow,
}

/// Prompt de sim/não mostrado acima de tudo (camada `LAYER_CONFIRM`).
///
/// Fica em `UiState::confirm`. Enquanto existe, bloqueia o que está abaixo
/// (`UiState::accepts_world_input` fica falso) e `screens::build_confirm` o desenha.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirm {
    /// Título em negrito (ex.: "Apagar “X” e todo o progresso?").
    pub title: String,
    /// Texto explicativo abaixo do título.
    pub body: String,
    /// Rótulo do botão de confirmar (vermelho, `BtnKind::Danger`).
    pub yes: String,
    /// Ação aplicada se o jogador confirmar (`Action::ConfirmYes`).
    pub action: Action,
}

/// Estilo visual de um botão: define as cores de fundo, de hover e do texto (`colors`).
///
/// `hud::update_hud` troca o estilo em tempo de execução (ex.: `Slot` ↔ `SlotActive` quando o
/// espaço selecionado muda) e `ui_pointer_system` repinta o fundo no quadro seguinte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnKind {
    /// Ação principal (verde): jogar, comprar, preparar.
    Primary,
    /// Ação secundária (areia).
    Secondary,
    /// Ação destrutiva (vermelho): apagar save, confirmar o prompt.
    Danger,
    /// Aba inativa.
    Tab,
    /// Aba ativa ou item selecionado (laranja).
    TabActive,
    /// Botão escuro da barra de ferramentas do HUD.
    Hud,
    /// Botão do HUD cujo painel está aberto.
    HudActive,
    /// Espaço da hotbar.
    Slot,
    /// Espaço da hotbar selecionado.
    SlotActive,
    /// Botão sem fundo (só texto), com um realce leve no hover.
    Ghost,
}

impl BtnKind {
    /// Cores do botão: `(fundo, fundo com o ponteiro em cima, texto)`.
    ///
    /// Desabilitado, qualquer estilo vira cinza (escuro no HUD, claro no papel) e o hover não muda
    /// a cor. Chamada por `button_with` ao criar o botão e por `ui_pointer_system` a cada quadro.
    fn colors(self, enabled: bool) -> (Color, Color, Color) {
        // (fundo, fundo com hover, texto)
        if !enabled {
            return match self {
                BtnKind::Hud | BtnKind::HudActive => (
                    Color::srgba(0.30, 0.27, 0.24, 0.7),
                    Color::srgba(0.30, 0.27, 0.24, 0.7),
                    HUD_SOFT,
                ),
                _ => (
                    Color::srgb(0.84, 0.81, 0.75),
                    Color::srgb(0.84, 0.81, 0.75),
                    Color::srgb(0.52, 0.48, 0.43),
                ),
            };
        }
        match self {
            BtnKind::Primary => (
                Color::srgb(0.33, 0.60, 0.29),
                Color::srgb(0.40, 0.70, 0.35),
                Color::WHITE,
            ),
            BtnKind::Secondary => (
                Color::srgb(0.93, 0.80, 0.55),
                Color::srgb(0.98, 0.87, 0.62),
                INK,
            ),
            BtnKind::Danger => (
                Color::srgb(0.76, 0.30, 0.25),
                Color::srgb(0.86, 0.38, 0.31),
                Color::WHITE,
            ),
            BtnKind::Tab => (PAPER_DEEP, Color::srgb(0.99, 0.92, 0.78), INK_SOFT),
            BtnKind::TabActive => (
                Color::srgb(0.98, 0.76, 0.36),
                Color::srgb(1.0, 0.82, 0.44),
                INK,
            ),
            BtnKind::Hud => (HUD_BG, Color::srgba(0.30, 0.25, 0.19, 0.94), HUD_TEXT),
            BtnKind::HudActive => (
                Color::srgba(0.52, 0.38, 0.16, 0.95),
                Color::srgba(0.60, 0.45, 0.20, 0.95),
                HUD_TEXT,
            ),
            BtnKind::Slot => (
                Color::srgba(0.20, 0.17, 0.13, 0.86),
                Color::srgba(0.30, 0.25, 0.19, 0.92),
                HUD_TEXT,
            ),
            BtnKind::SlotActive => (
                Color::srgba(0.45, 0.33, 0.13, 0.95),
                Color::srgba(0.52, 0.39, 0.16, 0.95),
                HUD_TEXT,
            ),
            BtnKind::Ghost => (Color::NONE, Color::srgba(0.55, 0.38, 0.22, 0.12), INK),
        }
    }
}

/// Componente de um nó clicável: ação, camada, se está habilitado e estilo.
///
/// `Component` é um dado anexado a uma entidade (como um componente de GameObject na Unity, mas
/// sem comportamento); quem age sobre ele são os sistemas, aqui `ui_pointer_system`. O nó
/// também precisa de `RelativeCursorPosition` (ponteiro em cima?) e de `BackgroundColor`
/// (repintado no hover); `button_with` monta tudo isso.
#[derive(Component, Clone)]
pub struct UiButton {
    /// O que o clique pede (empurrado em `PendingActions`).
    pub action: Action,
    /// Camada de ponteiro (`LAYER_*`); só a camada mais alta sob o ponteiro reage.
    pub layer: u8,
    /// Falso: o botão fica cinza e não dispara, mas ainda consome o clique.
    pub enabled: bool,
    /// Estilo visual; pode ser trocado em tempo de execução (ver `hud::update_hud`).
    pub kind: BtnKind,
}

/// Nó que captura o ponteiro na sua camada (painéis, cartões do HUD, véus de fundo).
///
/// O campo é a camada (`LAYER_*`). Um bloqueador não tem ação: ele só faz a camada dele contar
/// como "a mais alta sob o ponteiro", o que tira o hover dos botões de camadas inferiores e
/// impede que o clique chegue ao mundo. Também precisa de `RelativeCursorPosition`.
#[derive(Component, Clone, Copy)]
pub struct UiBlocker(pub u8);

/// Marcador de coluna rolável pela roda do mouse ou por arrasto de dedo.
///
/// Componente sem dados (*marker*), usado como filtro (`With<UiScroll>`). O deslocamento fica no
/// `ScrollPosition` do Bevy, em pixels de UI; o nó precisa de `overflow: Overflow::scroll_y()` e
/// de `RelativeCursorPosition`.
#[derive(Component)]
pub struct UiScroll;

/// Estado do dedo que está tocando a UI (telas sensíveis ao toque).
///
/// Um toque dispara o botão quando o dedo *levanta* sem ter arrastado; assim um arrasto que
/// começa num botão (o “x1 (20g)” de uma loja) rola a lista em vez de comprar, e um arrasto
/// sobre uma coluna `UiScroll` a rola. O mouse continua clicando ao *pressionar*.
///
/// É um `Resource`: um valor global único no `World` (como um singleton), acessado por sistemas
/// com `Res<T>` (leitura) ou `ResMut<T>` (escrita). Só `ui_pointer_system` o usa.
#[derive(Resource, Default)]
pub struct TouchGesture {
    /// O dedo na UI (`None` sem toque, ou se o toque começou fora da UI).
    finger: Option<FingerOnUi>,
    /// Instante (segundos reais, `Time<Real>`) em que o último dedo levantou: um clique de mouse
    /// que o sistema gera a partir desse toque logo em seguida não é um segundo clique.
    last_lift: Option<f32>,
}

/// Um dedo que pousou sobre a UI e ainda não levantou.
struct FingerOnUi {
    /// Identificador do toque no Bevy, estável enquanto o dedo fica na tela.
    id: u64,
    /// O que o botão sob o dedo faz. Guarda-se a ação, não o nó: o painel pode ser reconstruído
    /// enquanto o dedo está pousado (o texto ou o estado mudou) e o toque continua pertencendo ao
    /// mesmo botão no painel novo.
    button: Option<Action>,
    /// Coluna sob o dedo e o deslocamento dela (pixels de UI) quando o dedo pousou.
    scroll: Option<(Entity, f32)>,
    /// O dedo já andou mais que `DRAG_START_PX`: é arrasto (rola) e não toque (não clica).
    dragging: bool,
}

/// Pixels lógicos de janela que o dedo pode andar antes de o toque virar arrasto.
///
/// Maior: toques trêmulos continuam sendo toques, mas o arrasto demora mais a rolar. Menor: a
/// lista rola com menos movimento, e toques imprecisos deixam de clicar.
pub const DRAG_START_PX: f32 = 10.0;
/// Janela (segundos reais) após um dedo levantar em que um clique de mouse é tratado como a
/// cópia que o sistema faz do toque, e ignorado.
const GHOST_CLICK_SECS: f32 = 0.5;

/// Deslocamento de rolagem para um dedo que andou `finger_dy` pixels lógicos de janela desde
/// que pousou.
///
/// * `start`: deslocamento da coluna (pixels de UI) quando o dedo pousou;
/// * `finger_dy`: deslocamento vertical do dedo (positivo = para baixo);
/// * `ui_scale`: o `UiScale` atual (converte pixels de janela em pixels de UI);
/// * `max`: maior deslocamento possível (altura do conteúdo − altura visível, pixels de UI).
///
/// ```text
/// offset = clamp(start − finger_dy / ui_scale, 0, max)
/// ```
///
/// O conteúdo segue o dedo: arrastar para cima (`finger_dy < 0`) aumenta o deslocamento. O
/// `max(0.01)` evita divisão por zero e `max.max(0.0)` cobre conteúdo menor que a coluna.
pub fn drag_scroll_offset(start: f32, finger_dy: f32, ui_scale: f32, max: f32) -> f32 {
    (start - finger_dy / ui_scale.max(0.01)).clamp(0.0, max.max(0.0))
}

/// Fila das ações clicadas neste quadro, esvaziada por `screens::apply_actions`.
///
/// `ui_pointer_system` e `screens::menu_keys` (Enter na criação) escrevem; `apply_actions`, que
/// roda logo depois na mesma cadeia, consome tudo. Um recurso faz a ponte entre sistemas sem
/// que um precise conhecer o outro.
#[derive(Resource, Default)]
pub struct PendingActions(pub Vec<Action>);

// ---------------------------------------------------------------------------------------------
// Fontes e ícones

/// As duas fontes da UI (Fira Sans normal e negrito), carregadas uma vez por `setup_ui`.
///
/// `Handle<Font>` é uma referência barata (com contagem) a um asset guardado em `Assets<Font>`;
/// cloná-la não copia a fonte.
#[derive(Resource, Clone)]
pub struct UiFonts {
    /// Fira Sans Regular.
    pub regular: Handle<Font>,
    /// Fira Sans Bold.
    pub bold: Handle<Font>,
}

impl UiFonts {
    /// Componente `TextFont` para texto de `px` pixels lógicos, em negrito ou não.
    pub fn font(&self, px: f32, bold: bool) -> TextFont {
        TextFont {
            font: FontSource::Handle(if bold {
                self.bold.clone()
            } else {
                self.regular.clone()
            }),
            font_size: FontSize::Px(px),
            ..Default::default()
        }
    }
}

/// Ícones desenhados em código (`draw_glyph`) para símbolos que a fonte não tem.
///
/// `Hash` + `Eq` permitem usar o glifo como chave do `HashMap` de `UiIcons`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glyph {
    /// Coração cheio (amizade, afeto dos animais).
    Heart,
    /// Coração vazio.
    HeartEmpty,
    /// Moeda (ouro).
    Coin,
    /// Estrela (pontos de habilidade, baú de tesouro da pesca).
    Star,
    /// Raio (energia).
    Bolt,
    /// Gota (água do regador).
    Drop,
    /// Flor da primavera.
    Spring,
    /// Sol do verão (mesmo desenho de `Sun`).
    Summer,
    /// Folha do outono.
    Autumn,
    /// Floco de neve do inverno.
    Winter,
    /// Tempo ensolarado.
    Sun,
    /// Tempo de brisa.
    Breeze,
    /// Tempo chuvoso.
    Rain,
    /// Cadeado (receita ou habilidade bloqueada).
    Lock,
    /// Alfinete de mapa (local atual).
    Pin,
    /// Relógio.
    Clock,
    /// Marca de concluído (habilidade aprendida).
    Check,
}

/// Cache de texturas de ícones: itens, retratos de moradores e glifos.
///
/// Itens e retratos são renderizados pelo núcleo (`render_item_icon_rgba`, `render_portrait_buf`,
/// os mesmos desenhos do jogo 2D) na primeira vez que são pedidos e guardados aqui; as chamadas
/// seguintes só clonam o `Handle`. Os glifos são todos criados em `setup_ui`. Nada é removido: o
/// número de chaves é limitado (itens × níveis, moradores × humores).
#[derive(Resource, Default)]
pub struct UiIcons {
    /// `(id do item, nível da ferramenta)` → textura 16×16.
    items: HashMap<(u16, u8), Handle<Image>>,
    /// `(índice do morador em NPCS, humor 0–2)` → textura 48×48.
    portraits: HashMap<(usize, u8), Handle<Image>>,
    /// Uma textura 32×32 por variante de `Glyph`.
    glyphs: HashMap<Glyph, Handle<Image>>,
}

impl UiIcons {
    /// Textura do ícone de `item` no nível de ferramenta `tier` (0 para itens comuns).
    ///
    /// Na primeira chamada para a chave, renderiza 16×16 RGBA e a adiciona em `images` (efeito
    /// colateral: um asset novo); depois só devolve o handle guardado.
    pub fn item(&mut self, images: &mut Assets<Image>, item: u16, tier: u8) -> Handle<Image> {
        self.items
            .entry((item, tier))
            .or_insert_with(|| {
                images.add(make_pixel_art_image(
                    16,
                    16,
                    render_item_icon_rgba(item, tier).to_vec(),
                ))
            })
            .clone()
    }

    /// Retrato 48×48 do morador `npc` com humor `mood` (0 neutro, 1 sorrindo, 2 com coraçãozinho).
    ///
    /// O núcleo pinta pixels `u32` com o vermelho no byte menos significativo; `to_le_bytes` os
    /// abre na ordem `[r, g, b, a]` que a textura RGBA espera.
    pub fn portrait(&mut self, images: &mut Assets<Image>, npc: usize, mood: u8) -> Handle<Image> {
        self.portraits
            .entry((npc, mood))
            .or_insert_with(|| {
                let mut buf = [0u32; 48 * 48];
                render_portrait_buf(&mut buf, npc, mood);
                let bytes: Vec<u8> = buf.iter().flat_map(|px| px.to_le_bytes()).collect();
                images.add(make_pixel_art_image(48, 48, bytes))
            })
            .clone()
    }

    /// Textura do glifo `g` (handle padrão se não foi registrado, o que `setup_ui` evita).
    pub fn glyph(&self, g: Glyph) -> Handle<Image> {
        self.glyphs.get(&g).cloned().unwrap_or_default()
    }
}

/// Nível usado para desenhar o ícone de `item`: ferramentas aprimoráveis seguem o nível atual.
///
/// Só os ids 1–5 (enxada, regador, machado, picareta, foice) têm nível, guardado em
/// `game.tool_levels[item - 1]` (1 Normal ... 5 Mithril); ordenhadeira, tosquiadeira, vara de
/// pesca e os demais itens devolvem 0 (desenho único).
pub fn item_tier(game: &Game, item: u16) -> u8 {
    if item_is_tool(item) && (1..=5).contains(&item) {
        game.tool_levels[item as usize - 1]
    } else {
        0
    }
}

/// Remove caracteres que a fonte embutida não tem (emoji das mensagens da simulação), para que
/// o texto nunca mostre quadrados vazios, no desktop ou no navegador.
///
/// Algoritmo, O(n) sobre os caracteres:
///
/// ```text
/// para cada caractere c:
///   mantém só faixas Unicode que a Fira Sans cobre: ASCII visível (0x20–0x7E), Latin-1 e
///   Latin Extended-A (0xA0–0x17F: acentos, ç, ·, ×), pontuação tipográfica (0x2010–0x2027:
///   travessões, aspas curvas, •, …), 0x2030–0x203A (‰, ‹ ›), setas ←↑→↓ e o sinal de menos −
///   espaços seguidos viram um só (um emoji removido entre dois espaços não deixa buraco duplo)
///   '\n' é mantido, e espaços logo depois dele são descartados
/// no fim: tira espaços das pontas e o espaço antes de cada quebra de linha
/// ```
///
/// Todos os helpers de texto deste módulo passam por aqui.
pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    // Começa verdadeiro para descartar espaços no início do texto.
    let mut last_space = true;
    for c in s.chars() {
        let ok = matches!(c as u32,
            0x20..=0x7E | 0xA0..=0x17F | 0x2010..=0x2027 | 0x2030..=0x203A | 0x2190..=0x2193 | 0x2212)
            || c == '\n';
        if !ok {
            continue;
        }
        if c == ' ' {
            if last_space {
                continue;
            }
            last_space = true;
        } else {
            last_space = c == '\n';
        }
        out.push(c);
    }
    out.trim().replace(" \n", "\n").replace("\n ", "\n")
}

// ---------------------------------------------------------------------------------------------
// Helpers de widget (todo texto passa por `clean`).

/// Cria um filho de texto em `p` (tamanho `px` em pixels lógicos) e devolve a entidade.
///
/// `ChildSpawnerCommands` é o "pai" recebido dentro de `with_children`: o que ele cria vira
/// filho daquele nó. A tupla `(Text, TextFont, TextColor, Pickable)` é um *bundle*: vários
/// componentes inseridos de uma vez na mesma entidade (o Bevy acrescenta os obrigatórios, como
/// `Node`). `Pickable::IGNORE` deixa o nó fora do picking do Bevy (`bevy_picking`); aqui quem
/// decide cliques é `ui_pointer_system`.
pub fn text(
    p: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    s: &str,
    px: f32,
    color: Color,
    bold: bool,
) -> Entity {
    p.spawn((
        Text::new(clean(s)),
        fonts.font(px, bold),
        TextColor(color),
        Pickable::IGNORE,
    ))
    .id()
}

/// Como `text`, mas centralizado e com quebra de linha entre palavras.
pub fn text_centered(
    p: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    s: &str,
    px: f32,
    color: Color,
    bold: bool,
) -> Entity {
    p.spawn((
        Text::new(clean(s)),
        fonts.font(px, bold),
        TextColor(color),
        TextLayout::new(Justify::Center, LineBreak::WordBoundary),
        Pickable::IGNORE,
    ))
    .id()
}

/// Cria um filho com uma imagem quadrada de `size` pixels lógicos.
///
/// `ImageNode` desenha a textura esticada no retângulo do `Node`; `flex_shrink: 0.0` impede o
/// flexbox de espremer o ícone quando falta espaço na linha.
pub fn image(p: &mut ChildSpawnerCommands, img: Handle<Image>, size: f32) -> Entity {
    p.spawn((
        ImageNode::new(img),
        Node {
            width: Val::Px(size),
            height: Val::Px(size),
            flex_shrink: 0.0,
            ..Default::default()
        },
        Pickable::IGNORE,
    ))
    .id()
}

/// `Node` de linha flexbox: filhos lado a lado, centralizados na vertical, `gap` px entre eles.
///
/// No flexbox, `flex_direction` define o eixo principal (aqui o horizontal), `justify_content`
/// alinha nesse eixo e `align_items` no eixo cruzado; `column_gap` é o espaço entre colunas.
pub fn row(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: Val::Px(gap),
        ..Default::default()
    }
}

/// `Node` de coluna flexbox: filhos empilhados com `gap` px entre eles.
pub fn col(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(gap),
        ..Default::default()
    }
}

/// Linha flexbox que passa para a linha seguinte quando falta largura (grades de cartões).
pub fn wrap_row(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Wrap,
        column_gap: Val::Px(gap),
        row_gap: Val::Px(gap),
        ..Default::default()
    }
}

/// Bundle de um cartão arredondado sobre o papel, com a largura dada.
///
/// Devolve uma tupla de componentes para o chamador acrescentar outros (`Pickable::IGNORE`)
/// antes de criar a entidade.
pub fn card(width: Val) -> (Node, BackgroundColor, BorderColor) {
    (
        Node {
            width,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            padding: UiRect::all(Val::Px(10.0)),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(10.0)),
            ..Default::default()
        },
        BackgroundColor(CARD),
        BorderColor::all(CARD_LINE),
    )
}

/// Cria um botão com ícone opcional e rótulo e devolve a entidade.
///
/// Parâmetros: `label` (vazio = sem texto), `icon` (handle da imagem), `action` (o que o clique
/// pede), `kind` (estilo), `enabled`, `layer` (camada de ponteiro) e `px` (tamanho do texto; o
/// ícone mede `px + 4`). A entidade recebe `Node` (linha centralizada, borda arredondada),
/// `BackgroundColor`/`BorderColor`, `RelativeCursorPosition` (atualizado pelo Bevy antes de
/// `Update`: diz se o ponteiro está no retângulo do nó) e `UiButton`. Quem chama pode trocar o
/// `Node` depois com `insert` (células da mochila, abas de habilidade).
#[allow(clippy::too_many_arguments)]
pub fn button_with(
    p: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    label: &str,
    icon: Option<Handle<Image>>,
    action: Action,
    kind: BtnKind,
    enabled: bool,
    layer: u8,
    px: f32,
) -> Entity {
    let (bg, _, fg) = kind.colors(enabled);
    // Borda: dourada no HUD, nenhuma no fantasma, linha de cartão nas abas, sombra leve no resto.
    let border = match kind {
        BtnKind::Hud | BtnKind::HudActive | BtnKind::Slot | BtnKind::SlotActive => HUD_LINE,
        BtnKind::Ghost => Color::NONE,
        BtnKind::Tab | BtnKind::TabActive => CARD_LINE,
        _ => Color::srgba(0.0, 0.0, 0.0, 0.18),
    };
    p.spawn((
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            column_gap: Val::Px(6.0),
            padding: UiRect::axes(Val::Px(12.0), Val::Px(7.0)),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(9.0)),
            ..Default::default()
        },
        BackgroundColor(bg),
        BorderColor::all(border),
        RelativeCursorPosition::default(),
        UiButton {
            action,
            layer,
            enabled,
            kind,
        },
    ))
    .with_children(|b| {
        if let Some(img) = icon {
            image(b, img, px + 4.0);
        }
        if !label.is_empty() {
            b.spawn((
                Text::new(clean(label)),
                fonts.font(px, true),
                TextColor(fg),
                Pickable::IGNORE,
            ));
        }
    })
    .id()
}

/// Linha de `total` corações, dos quais os `filled` primeiros cheios, cada um com `size` px.
pub fn hearts(p: &mut ChildSpawnerCommands, icons: &UiIcons, filled: u16, total: u16, size: f32) {
    p.spawn((row(1.0), Pickable::IGNORE)).with_children(|r| {
        for i in 0..total {
            image(
                r,
                icons.glyph(if i < filled {
                    Glyph::Heart
                } else {
                    Glyph::HeartEmpty
                }),
                size,
            );
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Inicialização, escala e tratamento do ponteiro

/// Sistema de `Startup`: carrega fontes, desenha os glifos e cria o HUD e a raiz do overlay.
///
/// Roda uma vez, no fim da cadeia de `Startup` de `main.rs`. As fontes vêm de `include_bytes!`
/// (embutidas no binário na compilação), então não há carregamento assíncrono de asset e o
/// mesmo código funciona no navegador. Parâmetros de sistema: `Commands` (fila de criação de
/// entidades e recursos, aplicada depois do sistema) e `ResMut<Assets<T>>` (armazéns de assets
/// onde `add` devolve um `Handle`). Insere os recursos `UiFonts` e `UiIcons`.
pub fn setup_ui(
    mut commands: Commands,
    mut fonts: ResMut<Assets<Font>>,
    mut images: ResMut<Assets<Image>>,
) {
    let regular = fonts.add(Font::from_bytes(
        include_bytes!("../../assets/fonts/FiraSans-Regular.ttf").to_vec(),
    ));
    let bold = fonts.add(Font::from_bytes(
        include_bytes!("../../assets/fonts/FiraSans-Bold.ttf").to_vec(),
    ));
    let ui_fonts = UiFonts { regular, bold };
    let mut icons = UiIcons::default();
    // Todos os glifos são desenhados agora, uma única vez.
    for g in [
        Glyph::Heart,
        Glyph::HeartEmpty,
        Glyph::Coin,
        Glyph::Star,
        Glyph::Bolt,
        Glyph::Drop,
        Glyph::Spring,
        Glyph::Summer,
        Glyph::Autumn,
        Glyph::Winter,
        Glyph::Sun,
        Glyph::Breeze,
        Glyph::Rain,
        Glyph::Lock,
        Glyph::Pin,
        Glyph::Clock,
        Glyph::Check,
    ] {
        icons.glyphs.insert(g, images.add(draw_glyph(g)));
    }
    hud::spawn_hud(&mut commands, &ui_fonts, &icons);
    screens::spawn_overlay_root(&mut commands);
    commands.insert_resource(ui_fonts);
    commands.insert_resource(icons);
}

/// Escala a UI inteira com a janela para que continue legível de 720p a 4K.
///
/// ```text
/// s = clamp(min(altura / 900, largura / 1440), 0.62, 2.2), arredondado a passos de 0,05
/// ```
///
/// 1440×900 é a resolução de referência (escala 1). O menor dos dois fatores faz a UI caber nas
/// duas direções; o arredondamento evita trocar a escala por variações mínimas de tamanho.
/// `UiScale` multiplica todo `Val::Px`. Só escreve quando muda: escrever num `ResMut` o marca
/// como alterado e o Bevy refaria o layout da UI à toa.
pub fn ui_scale_system(windows: Query<&Window, With<PrimaryWindow>>, mut scale: ResMut<UiScale>) {
    // `With<PrimaryWindow>` filtra a janela principal; `single` falha se não houver exatamente uma.
    let Ok(w) = windows.single() else { return };
    let h = w.height().max(1.0);
    let wd = w.width().max(1.0);
    let s = (h / 900.0).min(wd / 1440.0).clamp(0.62, 2.2);
    let s = (s * 20.0).round() / 20.0;
    if (scale.0 - s).abs() > 0.001 {
        scale.0 = s;
    }
}

/// Descobre o que está sob o ponteiro, realça botões e enfileira as ações clicadas.
///
/// O mouse clica ao pressionar. Um dedo clica ao levantar sem arrastar; arrastar rola a coluna
/// onde ele pousou (ver `TouchGesture`). Roda no início de `Update`, antes de
/// `sim::gameplay_input`, que consulta `UiState::cursor_over_ui` e `UiState::click_consumed`
/// para não agir no mundo sob a UI.
///
/// Algoritmo (por quadro, O(bloqueadores + botões + colunas)):
///
/// ```text
/// 1. top = maior camada entre UiBlocker e UiButton visíveis com o ponteiro em cima
/// 2. cursor_over_ui = top existe
/// 3. clique de mouse com dedo na tela, ou até GHOST_CLICK_SECS após um levantar = fantasma
/// 4. por botão: cor de hover se está na camada top, habilitado e sem arrasto em curso;
///    clique de mouse dispara o primeiro botão assim; dedo novo lembra a ação do botão
/// 5. clique, toque ou fantasma sobre a UI → click_consumed (o mundo ignora)
/// 6. dedo já pousado: passou de DRAG_START_PX → arrasto, rola a coluna guardada;
///    levantou sem arrastar → dispara a ação lembrada se ainda há botão igual habilitado
/// 7. dedo novo sobre a UI: guarda id, ação e coluna com o deslocamento inicial
/// 8. dedo levantado ou cancelado → last_lift = agora
/// 9. ação disparada → PendingActions
/// ```
///
/// Consultas: `Query<(A, B, ...), F>` percorre as entidades que têm todos os componentes da
/// tupla e passam no filtro `F`; `&T` lê e `&mut T` escreve. `With<UiScroll>` só filtra (não lê
/// o componente). `InheritedVisibility::get` diz se o nó e todos os ancestrais estão visíveis.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn ui_pointer_system(
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    time: Res<Time<Real>>,
    ui_scale: Res<UiScale>,
    mut gesture: ResMut<TouchGesture>,
    mut ui: ResMut<UiState>,
    mut pending: ResMut<PendingActions>,
    blockers: Query<(&UiBlocker, &RelativeCursorPosition, &InheritedVisibility)>,
    mut buttons: Query<(
        Entity,
        &UiButton,
        &RelativeCursorPosition,
        &InheritedVisibility,
        &mut BackgroundColor,
    )>,
    mut columns: Query<
        (
            Entity,
            &RelativeCursorPosition,
            &ComputedNode,
            &mut ScrollPosition,
        ),
        With<UiScroll>,
    >,
) {
    // Segundos reais desde o início do app.
    let now = time.elapsed_secs();
    // Passo 1: a camada mais alta sob o ponteiro (`None` = ponteiro fora da UI).
    let mut top: Option<u8> = None;
    for (b, rel, vis) in &blockers {
        if vis.get() && rel.cursor_over() {
            top = Some(top.map_or(b.0, |t| t.max(b.0)));
        }
    }
    for (_, b, rel, vis, _) in &buttons {
        if vis.get() && rel.cursor_over() {
            top = Some(top.map_or(b.layer, |t| t.max(b.layer)));
        }
    }
    // Passo 2: lido por `sim::update_hover` e `sim::gameplay_input` neste mesmo quadro.
    ui.cursor_over_ui = top.is_some();
    ui.click_consumed = false;
    // Passo 3: uma tela de toque também pode mandar um clique de mouse para cada toque; ele é
    // ignorado com um dedo na tela e logo depois de um levantar, aqui e no mundo.
    let mouse_press = mouse.just_pressed(MouseButton::Left);
    let ghost = mouse_press
        && (touches.iter().next().is_some()
            || gesture
                .last_lift
                .is_some_and(|t| now - t < GHOST_CLICK_SECS));
    let mouse_click = mouse_press && !ghost;
    let finger_down = touches.iter_just_pressed().next().map(|t| t.id());
    let dragging = gesture.finger.as_ref().is_some_and(|f| f.dragging);
    let mut fired: Option<Action> = None;
    let mut pressed_button: Option<Action> = None;
    // Passo 4: hover e disparo de cada botão.
    for (_, b, rel, vis, mut bg) in &mut buttons {
        let hovered = vis.get() && rel.cursor_over() && Some(b.layer) == top;
        let (base, hover, _) = b.kind.colors(b.enabled);
        let want = if hovered && b.enabled && !dragging {
            hover
        } else {
            base
        };
        // Compara antes de escrever para não marcar `BackgroundColor` como alterado à toa.
        if bg.0 != want {
            bg.0 = want;
        }
        if hovered && b.enabled {
            if mouse_click && fired.is_none() {
                fired = Some(b.action.clone());
            }
            if finger_down.is_some() && pressed_button.is_none() {
                pressed_button = Some(b.action.clone());
            }
        }
    }
    // Passo 5: o clique fica com a UI.
    if ghost || ((mouse_click || finger_down.is_some()) && top.is_some()) {
        // Um clique na UI nunca chega ao mundo, nem num botão desabilitado ou num cartão.
        ui.click_consumed = true;
    }

    // Passo 6: o dedo que já está na UI rola enquanto anda e dispara o botão ao levantar.
    if let Some(finger) = gesture.finger.as_mut() {
        if let Some(t) = touches.get_pressed(finger.id) {
            // Vetor da posição inicial à atual do dedo, em pixels lógicos de janela.
            let moved = t.distance();
            if !finger.dragging && moved.length() > DRAG_START_PX {
                finger.dragging = true;
            }
            if let (true, Some((col, start))) = (finger.dragging, finger.scroll) {
                if let Ok((_, _, node, mut pos)) = columns.get_mut(col) {
                    // `ComputedNode` mede em pixels físicos; `inverse_scale_factor` converte
                    // para pixels de UI.
                    let max = (node.content_size.y - node.size.y) * node.inverse_scale_factor;
                    let y = drag_scroll_offset(start, moved.y, ui_scale.0, max);
                    if pos.0.y != y {
                        pos.0.y = y;
                    }
                }
            }
            // O gesto inteiro pertence à UI, mesmo se o dedo deslizar sobre o mundo.
            ui.cursor_over_ui = true;
        } else if let Some(finger) = gesture.finger.take() {
            // O dedo não está mais pressionado: `take()` já encerrou o gesto.
            if touches.just_released(finger.id) && !finger.dragging && fired.is_none() {
                // Ainda na tela e habilitado (um nó reconstruído neste quadro ainda não está
                // visível, então a visibilidade não é exigida: o dedo pousou num botão visível).
                if let Some(action) = finger.button {
                    if buttons
                        .iter()
                        .any(|(_, b, _, _, _)| b.enabled && b.action == action)
                    {
                        fired = Some(action);
                    }
                }
            }
        }
    }
    // Passo 7: dedo novo; lembra onde pousou (dispara ao levantar, a menos que arraste).
    if let Some(id) = finger_down {
        if gesture.finger.is_none() && top.is_some() {
            let scroll = columns
                .iter()
                .find(|(_, rel, _, _)| rel.cursor_over())
                .map(|(e, _, _, pos)| (e, pos.0.y));
            gesture.finger = Some(FingerOnUi {
                id,
                button: pressed_button,
                scroll,
                dragging: false,
            });
        }
    }
    // Passo 8: referência do filtro de clique fantasma.
    if touches.any_just_released() || touches.any_just_canceled() {
        gesture.last_lift = Some(now);
    }
    // Passo 9.
    if let Some(a) = fired {
        pending.0.push(a);
    }
}

/// Rolagem pela roda do mouse das colunas `UiScroll` sob o ponteiro.
///
/// `MessageReader<MouseWheel>` lê as mensagens de roda chegadas desde a última execução deste
/// sistema; cada leitor tem o próprio cursor, então `sim::gameplay_input` também as recebe (e
/// as ignora com `cursor_over_ui`). Unidade `Line` (roda com degraus) vale 48 px por degrau;
/// `Pixel` (touchpad) já vem em pixels. `y` positivo (rolar para cima) diminui o deslocamento.
pub fn ui_scroll_system(
    mut wheel: MessageReader<MouseWheel>,
    ui: Res<UiState>,
    mut q: Query<(&RelativeCursorPosition, &ComputedNode, &mut ScrollPosition), With<UiScroll>>,
) {
    let mut dy = 0.0;
    for ev in wheel.read() {
        dy += match ev.unit {
            MouseScrollUnit::Line => ev.y * 48.0,
            MouseScrollUnit::Pixel => ev.y,
        };
    }
    if dy == 0.0 || !ui.cursor_over_ui {
        return;
    }
    for (rel, node, mut pos) in &mut q {
        if !rel.cursor_over() {
            continue;
        }
        let max = ((node.content_size.y - node.size.y) * node.inverse_scale_factor).max(0.0);
        pos.0.y = (pos.0.y - dy).clamp(0.0, max);
    }
}

// ---------------------------------------------------------------------------------------------
// Telemetria honesta de quadros: todo quadro é registrado (nenhum pico é descartado).

/// Telemetria de tempo de quadro: janela recente para percentis e contadores da sessão.
///
/// `record_frame_time` grava um tempo por quadro; o overlay F3 (`hud::update_hud`), o tour de
/// captura (`showcase.rs`) e o aquecimento de shaders (`warmup.rs`, que chama `mark`) leem.
#[derive(Resource)]
pub struct FrameTelemetry {
    /// Buffer circular com os últimos `TELEMETRY_WINDOW` tempos de quadro, em ms.
    pub samples_ms: Vec<f32>,
    /// Quantas amostras já foram gravadas; a próxima vai em `cursor % TELEMETRY_WINDOW`.
    pub cursor: usize,
    /// Overlay de desempenho visível (F3 ou opção de linha de comando).
    pub show_overlay: bool,
    /// Quadros registrados na sessão inteira.
    pub total_frames: u64,
    /// Quadros da sessão acima de 50 ms (travadas visíveis).
    pub stutters_50ms: u64,
    /// Pior quadro da sessão, em ms.
    pub worst_ms: f32,
    /// Quadros desde a última chamada de `mark` (o fim do aquecimento de shaders).
    pub mark_frames: u64,
    /// Travadas (> 50 ms) desde `mark`.
    pub mark_stutters: u64,
    /// Pior quadro desde `mark`, em ms.
    pub mark_worst_ms: f32,
}

/// Tamanho da janela de amostras dos percentis: 600 quadros (cerca de 10 s a 60 FPS).
///
/// Maior: percentis mais estáveis, que demoram mais a refletir uma mudança; `stats` ordena uma
/// cópia da janela, então o custo cresce junto.
const TELEMETRY_WINDOW: usize = 600;

impl Default for FrameTelemetry {
    /// Telemetria zerada, com a janela já reservada (sem realocação durante o jogo).
    fn default() -> Self {
        Self {
            samples_ms: Vec::with_capacity(TELEMETRY_WINDOW),
            cursor: 0,
            show_overlay: false,
            total_frames: 0,
            stutters_50ms: 0,
            worst_ms: 0.0,
            mark_frames: 0,
            mark_stutters: 0,
            mark_worst_ms: 0.0,
        }
    }
}

/// Resumo estatístico de uma janela de tempos de quadro (tempos em ms).
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    /// Quadros por segundo médios: `1000 / média dos tempos`.
    pub fps: f32,
    /// Mediana do tempo de quadro.
    pub p50: f32,
    /// 95% dos quadros levaram no máximo isto.
    pub p95: f32,
    /// 99% dos quadros levaram no máximo isto.
    pub p99: f32,
    /// Pior quadro da janela.
    pub max: f32,
}

impl FrameTelemetry {
    /// Registra um quadro de `ms` milissegundos (valores ≤ 0 são ignorados).
    ///
    /// Atualiza os contadores da sessão e os desde `mark` e grava no buffer circular: enquanto ele
    /// não está cheio, `push`; depois sobrescreve a amostra mais antiga, na posição
    /// `cursor % TELEMETRY_WINDOW`.
    pub fn record(&mut self, ms: f32) {
        if ms <= 0.0 {
            return;
        }
        self.total_frames += 1;
        self.mark_frames += 1;
        if ms > 50.0 {
            self.stutters_50ms += 1;
            self.mark_stutters += 1;
        }
        self.worst_ms = self.worst_ms.max(ms);
        self.mark_worst_ms = self.mark_worst_ms.max(ms);
        if self.samples_ms.len() < TELEMETRY_WINDOW {
            self.samples_ms.push(ms);
        } else {
            self.samples_ms[self.cursor % TELEMETRY_WINDOW] = ms;
        }
        self.cursor = self.cursor.wrapping_add(1);
    }

    /// Zera os contadores `mark_*` (os contadores da sessão continuam com todos os quadros).
    pub fn mark(&mut self) {
        self.mark_frames = 0;
        self.mark_stutters = 0;
        self.mark_worst_ms = 0.0;
    }

    /// Estatísticas da janela recente (ver `stats_of`).
    pub fn stats(&self) -> FrameStats {
        stats_of(&self.samples_ms)
    }
}

/// Calcula `FrameStats` de uma lista de tempos de quadro em ms.
///
/// Percentil pelo método do posto mais próximo (*nearest rank*):
///
/// ```text
/// ordenado = amostras em ordem crescente (n itens)
/// pct(p)   = ordenado[ceil(n · p / 100) − 1]
/// fps      = 1000 / média
/// ```
///
/// Ex.: com 100 amostras, `pct(99)` é a 99ª menor. O(n log n) pela ordenação; aloca uma cópia
/// por chamada (o HUD chama a cada quadro enquanto o overlay F3 está aberto).
pub fn stats_of(samples: &[f32]) -> FrameStats {
    if samples.is_empty() {
        return FrameStats::default();
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let n = sorted.len();
    let pct = |p: usize| sorted[((n * p).div_ceil(100)).saturating_sub(1).min(n - 1)];
    let mean = sorted.iter().sum::<f32>() / n as f32;
    FrameStats {
        fps: if mean > 0.0 { 1000.0 / mean } else { 0.0 },
        p50: pct(50),
        p95: pct(95),
        p99: pct(99),
        max: sorted[n - 1],
    }
}

/// Sistema que grava o tempo do quadro anterior em `FrameTelemetry`.
///
/// `Time<Real>` é o relógio real do app, independente da escala ou pausa do tempo virtual.
/// Roda no começo de `Update`, na cadeia da UI de `main.rs`.
pub fn record_frame_time(time: Res<Time<Real>>, mut telemetry: ResMut<FrameTelemetry>) {
    telemetry.record(time.delta_secs() * 1000.0);
}

// ---------------------------------------------------------------------------------------------
// Glifos procedurais (ícones suaves de 32×32 com superamostragem 4×4).
//
// Cada glifo é uma função "cor neste ponto" em coordenadas normalizadas (u, v) ∈ [−1, 1]
// (centro = 0, u para a direita, v para BAIXO, como as linhas da imagem). As formas são testes
// geométricos: dentro de um círculo, distância a um segmento, ponto num polígono e a curva
// implícita do coração.

/// Rasteriza o glifo `g` numa imagem RGBA 32×32 com antisserrilhado por superamostragem.
///
/// ```text
/// para cada pixel (x, y) e cada uma das 4×4 subamostras (sx, sy):
///   u = ((x + (sx + 0.5) / 4) / 32) · 2 − 1      // centro da subamostra em [−1, 1]
///   v = ((y + (sy + 0.5) / 4) / 32) · 2 − 1
///   c = glyph_color(g, u, v); acumula rgb·alfa e alfa
/// cor  = Σ(rgb·alfa) / Σalfa                      // média das subamostras cobertas
/// alfa = Σalfa / 16                               // fração coberta = borda suave
/// ```
///
/// O(32 · 32 · 16) avaliações por glifo, só em `setup_ui`. Ao contrário dos ícones de item (pixel
/// art, filtro "nearest"), o glifo usa amostragem linear para continuar liso ao ser escalado.
fn draw_glyph(g: Glyph) -> Image {
    // Lado da imagem em pixels.
    const N: usize = 32;
    let mut px = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let mut acc = [0.0f32; 4];
            for sy in 0..4 {
                for sx in 0..4 {
                    let u = ((x as f32 + (sx as f32 + 0.5) / 4.0) / N as f32) * 2.0 - 1.0;
                    let v = ((y as f32 + (sy as f32 + 0.5) / 4.0) / N as f32) * 2.0 - 1.0;
                    if let Some(c) = glyph_color(g, u, v) {
                        let a = c[3];
                        acc[0] += c[0] * a;
                        acc[1] += c[1] * a;
                        acc[2] += c[2] * a;
                        acc[3] += a;
                    }
                }
            }
            let i = (y * N + x) * 4;
            if acc[3] > 0.0 {
                px[i] = (acc[0] / acc[3] * 255.0) as u8;
                px[i + 1] = (acc[1] / acc[3] * 255.0) as u8;
                px[i + 2] = (acc[2] / acc[3] * 255.0) as u8;
                px[i + 3] = (acc[3] / 16.0 * 255.0) as u8;
            }
        }
    }
    let mut img = make_pixel_art_image(N as u32, N as u32, px);
    img.sampler = bevy::image::ImageSampler::linear();
    img
}

/// Converte `0xRRGGBB` em `[r, g, b, 1.0]` com componentes de 0 a 1.
fn rgb(hex: u32) -> [f32; 4] {
    [
        ((hex >> 16) & 255) as f32 / 255.0,
        ((hex >> 8) & 255) as f32 / 255.0,
        (hex & 255) as f32 / 255.0,
        1.0,
    ]
}

/// Verdadeiro se `(u, v)` está no disco de centro `(cx, cy)` e raio `r` (compara r², sem raiz).
fn circle(u: f32, v: f32, cx: f32, cy: f32, r: f32) -> bool {
    (u - cx).powi(2) + (v - cy).powi(2) <= r * r
}

/// Distância de `(u, v)` ao segmento `a`–`b` (raios do sol, ponteiros do relógio, flocos).
///
/// Projeta o ponto na reta: `t = ((p − a) · (b − a)) / |b − a|²`, limitado a `[0, 1]` para ficar
/// no segmento; a resposta é `|p − (a + t·(b − a))|`. Pré-condição: `a ≠ b`.
fn seg_dist(u: f32, v: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (px, py) = (u - a.0, v - a.1);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((px - dx * t).powi(2) + (py - dy * t).powi(2)).sqrt()
}

/// Função implícita do coração: negativa ou zero dentro, positiva fora.
///
/// Curva clássica `(x² + y² − 1)³ − x²·y³ = 0`. `y = −v · 1,18 + 0,28` inverte o eixo (na imagem
/// `v` cresce para baixo; na fórmula `y` cresce para cima) e desloca o desenho para o centro; o
/// fator 1,18 o encolhe para caber no quadrado.
fn heart(u: f32, v: f32) -> f32 {
    let x = u * 1.18;
    let y = -v * 1.18 + 0.28;
    (x * x + y * y - 1.0).powi(3) - x * x * y * y * y
}

/// Cor RGBA (0 a 1) do glifo `g` no ponto `(u, v)`, ou `None` se o ponto é transparente.
///
/// Cada braço monta a forma com os testes acima; cores em `0xRRGGBB`. Destaques:
///
/// * `Star`: em coordenadas polares, `k = fract(ângulo · 5 / 2π)` é a posição dentro de cada um
///   dos 5 setores e `r(k) = 0,42 + 0,52 · (1 − 2·|k − 0,5|)^2,2` vai de 0,42 (vale entre
///   pontas, `k = 0`) a 0,94 (ponta, `k = 0,5`); o expoente afina as pontas;
/// * `Spring`, `Summer`/`Sun` e `Winter`: elementos repetidos por rotação (`ângulo = i · 2π / n`);
/// * `Autumn`: elipse girada 45° (`x = (u + v)/√2`, `y = (v − u)/√2`), nervura em `|y| < 0,05`;
/// * `Bolt`: polígono de 6 vértices testado por `point_in_poly`.
fn glyph_color(g: Glyph, u: f32, v: f32) -> Option<[f32; 4]> {
    match g {
        // Coração com um brilho claro no alto à esquerda.
        Glyph::Heart => (heart(u, v) <= 0.0).then(|| {
            if circle(u, v, -0.38, -0.38, 0.17) {
                rgb(0xFFC7D2)
            } else {
                rgb(0xE8445A)
            }
        }),
        Glyph::HeartEmpty => {
            let h = heart(u, v);
            if h > 0.0 {
                None
            } else if heart(u * 1.32, v * 1.32 + 0.06) <= 0.0 {
                Some([1.0, 0.93, 0.93, 0.55])
            } else {
                Some(rgb(0xC9A9AE))
            }
        }
        Glyph::Coin => {
            if !circle(u, v, 0.0, 0.0, 0.92) {
                None
            } else if !circle(u, v, 0.0, 0.0, 0.70) {
                Some(rgb(0xD99A1E))
            } else if (u.abs() < 0.14 && v.abs() < 0.42) || circle(u, v, -0.25, -0.3, 0.16) {
                Some(rgb(0xFFF1A8))
            } else {
                Some(rgb(0xF7C83C))
            }
        }
        Glyph::Star => {
            // Ângulo polar girado 90°: com v para baixo, a = 0 aponta para cima. Como a ponta
            // fica em k = 0,5, o topo (k = 0) cai num vale e uma das pontas aponta para baixo.
            let a = v.atan2(u) + std::f32::consts::FRAC_PI_2;
            let k = (a * 5.0 / std::f32::consts::TAU).fract();
            let r = 0.42 + 0.52 * (1.0 - (k - 0.5).abs() * 2.0).powf(2.2);
            ((u * u + v * v).sqrt() <= r).then(|| rgb(0xFFD447))
        }
        Glyph::Bolt => {
            let pts = [
                (0.25, -0.95),
                (-0.55, 0.12),
                (-0.02, 0.12),
                (-0.25, 0.95),
                (0.58, -0.18),
                (0.05, -0.18),
            ];
            point_in_poly(u, v, &pts).then(|| rgb(0xFFCF3A))
        }
        Glyph::Drop => {
            let inside = circle(u, v, 0.0, 0.25, 0.62)
                || (v < 0.25 && v > -0.95 && u.abs() < (v + 0.95) * 0.5);
            inside.then(|| {
                if circle(u, v, -0.22, 0.18, 0.15) {
                    rgb(0xDDF4FF)
                } else {
                    rgb(0x3FA2E8)
                }
            })
        }
        Glyph::Spring => {
            // Cinco pétalas em volta do centro, a primeira para cima (−1,57 rad ≈ −π/2).
            for i in 0..5 {
                let a = i as f32 * std::f32::consts::TAU / 5.0 - 1.57;
                if circle(u, v, a.cos() * 0.48, a.sin() * 0.48, 0.38)
                    && !circle(u, v, 0.0, 0.0, 0.22)
                {
                    return Some(rgb(0xF59AC0));
                }
            }
            circle(u, v, 0.0, 0.0, 0.26).then(|| rgb(0xFFD35A))
        }
        Glyph::Summer | Glyph::Sun => {
            if circle(u, v, 0.0, 0.0, 0.48) {
                return Some(rgb(0xFFC93C));
            }
            // Oito raios: segmentos do raio 0,64 ao 0,92.
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                if seg_dist(
                    u,
                    v,
                    (a.cos() * 0.64, a.sin() * 0.64),
                    (a.cos() * 0.92, a.sin() * 0.92),
                ) < 0.09
                {
                    return Some(rgb(0xFFA928));
                }
            }
            None
        }
        Glyph::Autumn => {
            let (x, y) = (
                (u + v) * std::f32::consts::FRAC_1_SQRT_2,
                (v - u) * std::f32::consts::FRAC_1_SQRT_2,
            );
            if (x / 0.92).powi(2) + (y / 0.52).powi(2) <= 1.0 {
                return Some(if y.abs() < 0.05 {
                    rgb(0x9A3E12)
                } else {
                    rgb(0xE0722A)
                });
            }
            (seg_dist(u, v, (0.5, 0.5), (0.85, 0.85)) < 0.07).then(|| rgb(0x7A4A22))
        }
        Glyph::Winter => {
            // Três eixos a 0°, 60° e 120°; cada braço tem dois galhos a ±0,6 rad, a 55% do
            // comprimento.
            for i in 0..3 {
                let a = i as f32 * std::f32::consts::PI / 3.0;
                let (c, s) = (a.cos(), a.sin());
                if seg_dist(u, v, (-c * 0.9, -s * 0.9), (c * 0.9, s * 0.9)) < 0.08 {
                    return Some(rgb(0x8FD0F5));
                }
                for sign in [-1.0f32, 1.0] {
                    let (bx, by) = (c * 0.55 * sign, s * 0.55 * sign);
                    for d in [0.6f32, -0.6] {
                        let (ca, sa) = ((a + d).cos() * sign, (a + d).sin() * sign);
                        if seg_dist(u, v, (bx, by), (bx + ca * 0.28, by + sa * 0.28)) < 0.06 {
                            return Some(rgb(0x8FD0F5));
                        }
                    }
                }
            }
            None
        }
        Glyph::Breeze => {
            // Três linhas onduladas (seno de amplitude 0,08) e uma pétala rosa levada pelo vento.
            for (cy, len) in [(-0.45f32, 0.8f32), (0.0, 1.0), (0.45, 0.65)] {
                let wave = cy + (u * 3.0).sin() * 0.08;
                if (v - wave).abs() < 0.08 && u > -0.9 && u < -0.9 + len * 1.6 {
                    return Some(rgb(0x7CC6A6));
                }
            }
            circle(u, v, 0.62, -0.5, 0.2).then(|| rgb(0xF59AC0))
        }
        Glyph::Rain => {
            if circle(u, v, -0.3, -0.2, 0.38)
                || circle(u, v, 0.2, -0.35, 0.45)
                || circle(u, v, 0.55, -0.05, 0.3)
                || (v > -0.2 && v < 0.12 && u > -0.65 && u < 0.8)
            {
                return Some(rgb(0xB9C6D6));
            }
            for x0 in [-0.45f32, 0.05, 0.5] {
                if seg_dist(u, v, (x0, 0.35), (x0 - 0.12, 0.85)) < 0.07 {
                    return Some(rgb(0x4C9BE0));
                }
            }
            None
        }
        Glyph::Lock => {
            if u.abs() < 0.62 && v > -0.1 && v < 0.85 {
                return Some(if circle(u, v, 0.0, 0.32, 0.13) {
                    rgb(0x5B4632)
                } else {
                    rgb(0xC99A42)
                });
            }
            let d = (u * u + (v + 0.12).powi(2)).sqrt();
            (v < -0.05 && d > 0.3 && d < 0.48).then(|| rgb(0x8E8A84))
        }
        Glyph::Pin => {
            let inside = circle(u, v, 0.0, -0.3, 0.52)
                || (v > -0.3 && v < 0.92 && u.abs() < (0.92 - v) * 0.42);
            inside.then(|| {
                if circle(u, v, 0.0, -0.3, 0.2) {
                    rgb(0xFFF2E0)
                } else {
                    rgb(0xE0533D)
                }
            })
        }
        Glyph::Clock => {
            if !circle(u, v, 0.0, 0.0, 0.9) {
                None
            } else if !circle(u, v, 0.0, 0.0, 0.72) {
                Some(rgb(0xC9925A))
            } else if seg_dist(u, v, (0.0, 0.0), (0.0, -0.5)) < 0.08
                || seg_dist(u, v, (0.0, 0.0), (0.38, 0.0)) < 0.08
            {
                Some(rgb(0x5B4632))
            } else {
                Some(rgb(0xFFF6E6))
            }
        }
        Glyph::Check => (seg_dist(u, v, (-0.6, 0.0), (-0.15, 0.5)) < 0.14
            || seg_dist(u, v, (-0.15, 0.5), (0.65, -0.55)) < 0.14)
            .then(|| rgb(0x3E9B4B)),
    }
}

/// Teste ponto-em-polígono por contagem de cruzamentos (*ray casting*).
///
/// Lança um raio horizontal de `(x, y)` para a direita e inverte `inside` a cada aresta `(i, j)`
/// que ele cruza: a aresta atravessa a altura `y` (`(yi > y) != (yj > y)`) e o ponto de
/// cruzamento, por interpolação linear, fica à direita de `x`. Número ímpar de cruzamentos =
/// dentro. O(n) sobre os vértices; funciona com polígonos côncavos como o raio.
fn point_in_poly(x: f32, y: f32, pts: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Testes do ponteiro (toque, arrasto, clique fantasma), de `clean` e da telemetria.
///
/// Montam um `App` mínimo (`MinimalPlugins` + `InputPlugin`) só com `ui_pointer_system` e
/// injetam mensagens de toque e de mouse; `RelativeCursorPosition` e `ComputedNode` são criados
/// à mão, já que não há janela nem layout.
#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::{
        mouse::MouseButtonInput,
        touch::{TouchInput, TouchPhase},
        ButtonState, InputPlugin,
    };

    /// App de teste: coluna rolável mais alta que a área visível (1000 px de conteúdo em 300 px) e
    /// um botão `CloseAll` na camada 2, ambos sob o dedo. Devolve o app e a coluna.
    fn pointer_app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, InputPlugin));
        app.init_resource::<UiState>()
            .init_resource::<PendingActions>()
            .init_resource::<TouchGesture>()
            .insert_resource(UiScale(1.0));
        app.add_systems(Update, ui_pointer_system);
        let over = RelativeCursorPosition {
            cursor_over: true,
            normalized: Some(Vec2::splat(0.5)),
        };
        let node = ComputedNode {
            size: Vec2::new(400.0, 300.0),
            content_size: Vec2::new(400.0, 1000.0),
            inverse_scale_factor: 1.0,
            ..Default::default()
        };
        let column = app
            .world_mut()
            .spawn((UiScroll, over, node, ScrollPosition::default()))
            .id();
        app.world_mut().spawn((
            UiButton {
                action: Action::CloseAll,
                layer: 2,
                enabled: true,
                kind: BtnKind::Primary,
            },
            over,
            InheritedVisibility::VISIBLE,
            BackgroundColor::default(),
        ));
        (app, column)
    }

    /// Envia uma mensagem de toque (dedo de id 7) na fase e posição dadas e roda um quadro.
    fn finger(app: &mut App, phase: TouchPhase, x: f32, y: f32) {
        app.world_mut().write_message(TouchInput {
            phase,
            position: Vec2::new(x, y),
            window: Entity::PLACEHOLDER,
            force: None,
            id: 7,
        });
        app.update();
    }

    /// Pressiona e solta o botão esquerdo do mouse, um quadro para cada.
    fn mouse_click(app: &mut App) {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state,
                window: Entity::PLACEHOLDER,
            });
            app.update();
        }
    }

    /// Retira e devolve as ações enfileiradas em `PendingActions`.
    fn fired(app: &mut App) -> Vec<Action> {
        std::mem::take(&mut app.world_mut().resource_mut::<PendingActions>().0)
    }

    /// Deslocamento vertical atual da coluna, em pixels de UI.
    fn scroll(app: &App, column: Entity) -> f32 {
        app.world().get::<ScrollPosition>(column).unwrap().0.y
    }

    /// Um toque dispara ao levantar, consome o clique e tolera um tremor menor que o limiar.
    #[test]
    fn a_tap_fires_when_the_finger_lifts() {
        let (mut app, column) = pointer_app();
        finger(&mut app, TouchPhase::Started, 100.0, 100.0);
        assert!(
            fired(&mut app).is_empty(),
            "nothing fires while the finger is down"
        );
        assert!(
            app.world().resource::<UiState>().click_consumed,
            "the press never reaches the world"
        );
        finger(&mut app, TouchPhase::Moved, 104.0, 97.0); // um toque trêmulo ainda é um toque
        finger(&mut app, TouchPhase::Ended, 104.0, 97.0);
        assert_eq!(fired(&mut app), vec![Action::CloseAll]);
        assert_eq!(scroll(&app, column), 0.0);
    }

    /// Arrastar rola a coluna (limitada às pontas e convertida pela escala) e nunca clica o botão.
    #[test]
    fn a_drag_scrolls_the_column_and_never_clicks_the_button_it_started_on() {
        let (mut app, column) = pointer_app();
        finger(&mut app, TouchPhase::Started, 100.0, 250.0);
        finger(&mut app, TouchPhase::Moved, 100.0, 230.0);
        finger(&mut app, TouchPhase::Moved, 100.0, 100.0);
        assert_eq!(
            scroll(&app, column),
            150.0,
            "the content follows the finger"
        );
        finger(&mut app, TouchPhase::Moved, 100.0, -2000.0);
        assert_eq!(
            scroll(&app, column),
            700.0,
            "clamped at the end of the content (1000 − 300)"
        );
        finger(&mut app, TouchPhase::Ended, 100.0, -2000.0);
        assert!(fired(&mut app).is_empty(), "a drag is not a tap");

        // Arrastar para baixo rola de volta, limitado ao topo; a escala da UI converte os pixels.
        app.insert_resource(UiScale(2.0));
        finger(&mut app, TouchPhase::Started, 100.0, 100.0);
        finger(&mut app, TouchPhase::Moved, 100.0, 300.0);
        assert_eq!(
            scroll(&app, column),
            600.0,
            "200 window pixels are 100 UI pixels at 2×"
        );
        finger(&mut app, TouchPhase::Moved, 100.0, 5000.0);
        finger(&mut app, TouchPhase::Ended, 100.0, 5000.0);
        assert_eq!(scroll(&app, column), 0.0);
        assert!(fired(&mut app).is_empty());
    }

    /// O toque sobrevive à reconstrução do painel com o dedo pousado; botão sumido não dispara.
    #[test]
    fn a_tap_survives_its_panel_being_rebuilt_while_the_finger_is_down() {
        let (mut app, _) = pointer_app();
        finger(&mut app, TouchPhase::Started, 100.0, 100.0);
        // O painel é reconstruído (o texto mudou): o botão antigo some e um idêntico volta, ainda
        // invisível neste quadro.
        let old: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<UiButton>>()
            .iter(app.world())
            .collect();
        for e in old {
            app.world_mut().despawn(e);
        }
        let over = RelativeCursorPosition {
            cursor_over: true,
            normalized: Some(Vec2::splat(0.5)),
        };
        app.world_mut().spawn((
            UiButton {
                action: Action::CloseAll,
                layer: 2,
                enabled: true,
                kind: BtnKind::Primary,
            },
            over,
            InheritedVisibility::HIDDEN,
            BackgroundColor::default(),
        ));
        finger(&mut app, TouchPhase::Ended, 100.0, 100.0);
        assert_eq!(fired(&mut app), vec![Action::CloseAll]);

        // Um botão que sumiu (o painel fechou) não dispara.
        finger(&mut app, TouchPhase::Started, 100.0, 100.0);
        let old: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<UiButton>>()
            .iter(app.world())
            .collect();
        for e in old {
            app.world_mut().despawn(e);
        }
        app.world_mut().resource_mut::<TouchGesture>().last_lift = None;
        finger(&mut app, TouchPhase::Ended, 100.0, 100.0);
        assert!(fired(&mut app).is_empty());
    }

    /// O mouse clica ao pressionar, mas a cópia de mouse de um toque é ignorada e consumida.
    #[test]
    fn the_mouse_clicks_on_press_but_a_click_copied_from_a_tap_is_ignored() {
        let (mut app, _) = pointer_app();
        finger(&mut app, TouchPhase::Started, 100.0, 100.0);
        finger(&mut app, TouchPhase::Ended, 100.0, 100.0);
        assert_eq!(fired(&mut app), vec![Action::CloseAll]);
        // Logo depois do levantar chega a cópia de mouse que o sistema faz do toque: não é
        // um 2º clique.
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        assert!(fired(&mut app).is_empty());
        assert!(
            app.world().resource::<UiState>().click_consumed,
            "and it does not reach the world either"
        );
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Released,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        // Um clique de mouse de verdade, mais tarde, dispara ao pressionar.
        app.world_mut().resource_mut::<TouchGesture>().last_lift = Some(-10.0);
        mouse_click(&mut app);
        assert_eq!(fired(&mut app), vec![Action::CloseAll]);
    }

    /// `clean` remove emoji e mantém os acentos e a pontuação do português.
    #[test]
    fn clean_strips_emoji_but_keeps_portuguese() {
        assert_eq!(
            clean("✨ Enxada aprimorada para Cobre!"),
            "Enxada aprimorada para Cobre!"
        );
        assert_eq!(clean("Coração • Ação — Pão"), "Coração • Ação — Pão");
        assert_eq!(clean("🌅 Novo dia\n💾 Salvo"), "Novo dia\nSalvo");
    }

    /// Os percentis usam todas as amostras: um quadro longo nunca é descartado.
    #[test]
    fn stats_keep_every_sample() {
        let mut t = FrameTelemetry::default();
        for _ in 0..98 {
            t.record(8.0);
        }
        t.record(250.0);
        t.record(40.0);
        let s = t.stats();
        assert_eq!(s.max, 250.0, "long frames are never discarded");
        assert_eq!(s.p50, 8.0);
        assert_eq!(s.p99, 40.0);
        assert_eq!(t.stutters_50ms, 1);
    }
}
