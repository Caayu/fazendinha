//! Overlays de tela cheia: tela de título e espaços de save, menu de pausa, prompt de
//! confirmação, os modais da simulação (resumo da manhã, diálogo, lojas, cozinha) e os painéis
//! do jogador (mochila, habilidades, decoração, moradores, atlas, elevador da mina). Também
//! moram aqui a aplicação das ações da UI (`apply_actions`), o teclado dos menus e o autosave.
//!
//! # Reconstrução por assinatura (hash)
//!
//! Em vez de atualizar campo a campo como o HUD, o overlay inteiro é *reconstruído*, mas só
//! quando muda o que ele mostra (como o `lastModalSignature` do jogo 2D), então menus parados
//! não custam nada além de um hash por quadro. A cada quadro `refresh_overlay` faz:
//!
//! ```text
//! view = current_view(ui, menu, game)           // que tela/modal está no topo
//! sig  = signature(view, ui, menu, store, game) // hash u64 de tudo o que essa tela exibe
//! se sig == menu.last_sig: fim                  // caso comum: custo = calcular o hash
//! senão: apaga os filhos de OverlayRoot e chama build_view (recria a árvore toda)
//! ```
//!
//! `signature` usa os traits `std::hash::Hash`/`Hasher`: cada valor relevante é "alimentado" num
//! `DefaultHasher` com `.hash(&mut h)` (inteiros, `bool`, `String`, `Option`, tuplas e enums com
//! `#[derive(Hash)]` já implementam `Hash`) e `h.finish()` devolve o resumo de 64 bits. A ideia
//! lembra uma UI de "modo imediato" (como o `OnGUI` da Unity), mas a árvore de nós do Bevy é
//! reaproveitada enquanto o hash não muda.
//!
//! O contrato: **todo dado que a tela exibe precisa entrar na assinatura**; o que ficar de fora
//! só aparece atualizado na próxima reconstrução provocada por outra mudança. Dado demais só
//! custa reconstruções extras. Valores `f32` não implementam `Hash` e entram quantizados
//! (`(ui.volume * 10.0) as i32`; posição do jogador em blocos de 64 px no atlas).
//!
//! # Leitura do `Game` sem duplicar regras
//!
//! Os construtores (`shop_modal`, `skills_panel`...) recebem `&Game` dentro de `Cx` e só leem.
//! Cada botão carrega uma `Action`; `apply` a converte numa chamada a um método do `Game`
//! (`shop_buy_item`, `unlock_node`, `craft_recipe`...), que revalida a regra. O `enabled` dos
//! botões é uma prévia para o jogador; alguns preços e limites são repetidos aqui só para
//! exibir, e o núcleo continua decidindo.
//!
//! # Ordem de leitura
//!
//! `MenuState`/`View`/`current_view` → `signature` → `refresh_overlay`/`build_view` → uma tela
//! qualquer (`shop_modal` é a mais completa) → `apply` (o que cada botão faz) → `menu_keys` e
//! autosave, no fim.

use std::hash::{Hash, Hasher};

use bevy::{
    app::AppExit,
    ecs::hierarchy::ChildSpawnerCommands,
    input::{keyboard::KeyboardInput, ButtonState},
    prelude::*,
    ui::RelativeCursorPosition,
    window::WindowCloseRequested,
};
use fazendinha_wasm::{
    commands::{item_buy_price, tool_tier_label, tool_upgrade_cost},
    cooking::COOKING_RECIPES,
    mine::mine_biome,
    npcs::{heart_color_name, RelationStatus, NPCS},
    progression::{
        decor_offer, xp_for_level, NODES, NODE_MASTER_SEASONING, RECIPES, SKILL_COUNT, SKILL_NAMES,
    },
    types::{
        item_edible_energy, item_name, item_sell_price, AnimalKind, MapId, CROPS, FISHES,
        FISH_COUNT, HOTBAR_SIZE, INV_SIZE, ITEM_CROP_BASE, ITEM_FISH_BASE,
    },
    world::Game,
};

use super::{
    button_with, card, clean, col, hearts, image, item_tier, row, text, text_centered, wrap_row,
    Action, BtnKind, Confirm, Glyph, PendingActions, UiBlocker, UiFonts, UiIcons, UiScroll,
    BACKDROP, BAD, CARD_LINE, FRAME, GOOD, INK, INK_SOFT, LAYER_CONFIRM, LAYER_OVERLAY, PAPER,
    PAPER_DEEP,
};
use crate::{
    persistence::{now_ms, relative_time, SaveStore, NAME_MAX, SLOT_LIMIT},
    sim::{Panel, Screen, SimResource, UiState},
};

/// Marcador da raiz do overlay: o nó de tela cheia cujos filhos `refresh_overlay` recria.
#[derive(Component)]
pub struct OverlayRoot;

/// Página do menu principal (também usada pelo fluxo "carregar outro save" da pausa).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MenuPage {
    /// Tela de título (o valor padrão, marcado com `#[default]` para o `derive(Default)`).
    #[default]
    Title,
    /// Lista dos espaços de save.
    Slots,
    /// Digitação do nome de uma fazenda nova.
    Create,
}

/// Estado próprio dos menus e painéis, que não pertence à simulação.
///
/// O `Game` guarda o que é do jogo (loja aberta, diálogo...); aqui ficam escolhas de
/// apresentação (aba ativa, texto digitado, mensagem do menu) e a memória do padrão de
/// reconstrução (`last_sig`, `last_view`, `scroll_y`). Escrito por `apply`, `menu_keys` e
/// `refresh_overlay`, e também pela automação (`journey.rs`, `showcase.rs`, `warmup.rs`).
#[derive(Resource, Default)]
pub struct MenuState {
    /// Página atual do menu (título, espaços ou criação).
    pub page: MenuPage,
    /// A lista de espaços foi aberta para carregar (muda só o título da janela).
    pub slots_load: bool,
    /// A lista de espaços foi aberta pelo menu de pausa ("Carregar outro save").
    pub from_pause: bool,
    /// Nome digitado na tela de criação (até `NAME_MAX` caracteres).
    pub name_input: String,
    /// Índice (a partir de 0) do espaço onde a fazenda nova será criada.
    pub create_slot: usize,
    /// `(texto, é_erro)` mostrado nos menus (verde para sucesso, vermelho para erro).
    pub message: Option<(String, bool)>,
    /// Aba de venda ativa na loja aberta.
    pub shop_sell: bool,
    /// Última loja vista (`Game::active_shop`); quando muda, a loja abre na aba de compra.
    pub last_shop: u8,
    /// Aba da mochila: 0 itens, 1 rebanho, 2 plantações, 3 peixes.
    pub bag_tab: u8,
    /// Habilidade cuja trilha a árvore mostra (0 a `SKILL_COUNT - 1`).
    pub skill_tab: u8,
    /// Espaço do inventário escolhido como origem de uma troca (o primeiro clique).
    pub swap_source: Option<usize>,
    /// Assinatura (hash) da última tela construída; igual à atual = nada a refazer.
    last_sig: u64,
    /// Última `View` construída; decide se a rolagem é preservada na reconstrução.
    last_view: Option<View>,
    /// Rolagem (pixels de UI) aplicada à coluna da janela na reconstrução atual.
    scroll_y: f32,
}

/// Que tela o overlay mostra: entra na assinatura e escolhe o construtor em `build_view`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    /// Nada (jogo sem modal nem painel); o prompt de confirmação ainda pode aparecer.
    None,
    /// Aquecimento de shaders: painel de carregamento opaco sobre os visuais sendo preparados.
    Loading,
    /// Tela de título.
    Title,
    /// Lista de espaços de save.
    Slots,
    /// Criação de fazenda.
    Create,
    /// Menu de pausa.
    Pause,
    /// Resumo da manhã (`Game::morning_summary`).
    Morning,
    /// Diálogo com morador (`Game::active_dialogue_npc`).
    Dialogue,
    /// Loja aberta (`Game::active_shop`, de 1 a 4).
    Shop(u8),
    /// Cozinha aberta pela simulação (`Game::kitchen_open`).
    Kitchen,
    /// Painel do jogador aberto pela barra de ferramentas ou por atalho de teclado.
    Panel(Panel),
}

/// O que o overlay mostra agora; a prioridade dos modais segue a do jogo 2D.
///
/// Ordem: carregamento > tela do menu ou da pausa > (em jogo) resumo da manhã > diálogo >
/// loja > cozinha > painel > nada. Função pura (só lê), barata de chamar todo quadro.
pub fn current_view(ui: &UiState, menu: &MenuState, game: &Game) -> View {
    if ui.loading.is_some() {
        return View::Loading;
    }
    match ui.screen {
        Screen::MainMenu => match menu.page {
            MenuPage::Title => View::Title,
            MenuPage::Slots => View::Slots,
            MenuPage::Create => View::Create,
        },
        Screen::Paused => match (menu.from_pause, menu.page) {
            (true, MenuPage::Slots) => View::Slots,
            (true, MenuPage::Create) => View::Create,
            _ => View::Pause,
        },
        Screen::Playing => {
            if !game.morning_summary.is_empty() {
                View::Morning
            } else if game.active_dialogue_npc >= 0 {
                View::Dialogue
            } else if game.active_shop > 0 {
                View::Shop(game.active_shop)
            } else if game.kitchen_open {
                View::Kitchen
            } else if let Some(p) = ui.panel {
                View::Panel(p)
            } else {
                View::None
            }
        }
    }
}

/// Resumo de 64 bits de tudo o que a tela `view` exibe; muda sempre que ela precisa ser refeita.
///
/// Padrão `Hash`/`Hasher`: cria um `DefaultHasher`, alimenta cada valor com `.hash(&mut h)`
/// (tuplas agrupam vários valores numa chamada) e lê o resultado com `h.finish()`. Entram:
///
/// * sempre: a view, o carregamento, o prompt, o estado de `MenuState`, som/volume e
///   `SaveStore::revision`;
/// * só em modais e painéis: ouro, mapa, inventário, nós aprendidos, animais, moradores, textos
///   de diálogo e os demais campos do `Game` que algum deles mostra.
///
/// Regra de manutenção: quem passar a exibir um dado novo do `Game` deve acrescentá-lo aqui, ou
/// a tela ficará desatualizada até outra mudança. Uma colisão (dois estados com o mesmo u64)
/// também pularia uma reconstrução; com 64 bits isso é improvável. Custo por quadro: O(espaços
/// do inventário + nós + animais + moradores), sem alocar além das cópias de `String` do
/// prompt.
fn signature(view: View, ui: &UiState, menu: &MenuState, store: &SaveStore, g: &Game) -> u64 {
    // `DefaultHasher::new()` usa chaves fixas: o mesmo conteúdo dá o mesmo u64 a cada quadro.
    let mut h = std::collections::hash_map::DefaultHasher::new();
    view.hash(&mut h);
    ui.loading.hash(&mut h);
    // Do prompt bastam título e corpo, que o identificam.
    ui.confirm
        .as_ref()
        .map(|c| (c.title.clone(), c.body.clone()))
        .hash(&mut h);
    (
        menu.page,
        menu.slots_load,
        menu.from_pause,
        &menu.name_input,
        menu.create_slot,
        &menu.message,
    )
        .hash(&mut h);
    // `f32` não implementa `Hash`: o volume entra quantizado em décimos.
    (
        menu.shop_sell,
        menu.bag_tab,
        menu.skill_tab,
        menu.swap_source,
        ui.muted,
        (ui.volume * 10.0) as i32,
    )
        .hash(&mut h);
    // `revision` muda a cada mudança nos saves: a lista de espaços se redesenha.
    store.revision.hash(&mut h);
    // Telas de menu não mostram o `Game`; os modais e painéis, sim.
    match view {
        View::None | View::Loading | View::Title | View::Slots | View::Create | View::Pause => {}
        _ => {
            // Campos escalares que algum modal ou painel exibe (`as u8`: esses enums do núcleo não
            // derivam `Hash`).
            (
                g.gold,
                g.map as u8,
                g.selected_slot,
                g.tool_levels,
                g.house_level,
                g.house_style,
                g.recipe_unlocks,
                g.skill_points,
                g.skill_xp,
            )
                .hash(&mut h);
            (
                g.trough_feed,
                g.mine_floor,
                g.mine_deepest,
                g.mine_broken,
                g.active_dialogue_npc,
                g.active_shop,
                g.kitchen_open,
                g.fish_caught,
            )
                .hash(&mut h);
            (
                &g.dialogue_text,
                &g.dialogue_sub,
                &g.morning_summary,
                g.day,
                g.season as u8,
            )
                .hash(&mut h);
            // Coleções: cada elemento entra no hash (mudar o tamanho também muda o hash).
            for s in &g.inv {
                (s.item, s.count).hash(&mut h);
            }
            for i in 0..NODES.len() {
                g.has_node(i).hash(&mut h);
            }
            for a in &g.animals {
                (a.affection, a.fed_today, a.product_ready, a.map as u8).hash(&mut h);
            }
            for n in &g.npcs {
                (n.points, n.status as u8, n.map as u8).hash(&mut h);
            }
            // Só o atlas mostra a posição do jogador, em blocos de 64 px (4 tiles), para não
            // reconstruir o painel a cada passo.
            if view == View::Panel(Panel::Atlas) {
                ((g.px / 64.0) as i32, (g.py / 64.0) as i32).hash(&mut h);
            }
        }
    }
    h.finish()
}

/// Cria a raiz vazia do overlay (tela cheia, `GlobalZIndex(20)`: acima do HUD, que usa 10).
///
/// Chamada por `setup_ui`. `GlobalZIndex` ordena nós em relação à tela inteira, enquanto
/// `ZIndex` só ordena entre irmãos.
pub fn spawn_overlay_root(commands: &mut Commands) {
    commands.spawn((
        Name::new("OverlayRoot"),
        OverlayRoot,
        Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            position_type: PositionType::Absolute,
            ..Default::default()
        },
        GlobalZIndex(20),
        Pickable::IGNORE,
    ));
}

/// Contexto passado a todos os construtores de tela (para não repetir oito parâmetros).
///
/// `Cx<'a>` guarda referências emprestadas com o mesmo tempo de vida `'a` (uma chamada de
/// `refresh_overlay`). `icons` e `images` são `&mut` porque ícones novos são criados sob
/// demanda; o resto é só leitura (`game` em especial: os construtores nunca mudam o jogo).
struct Cx<'a> {
    /// Fontes da UI.
    fonts: &'a UiFonts,
    /// Cache de ícones (pode ganhar entradas).
    icons: &'a mut UiIcons,
    /// Armazém de imagens onde os ícones novos entram.
    images: &'a mut Assets<Image>,
    /// O jogo, só para leitura.
    game: &'a Game,
    /// Estado dos menus (abas, mensagem, texto digitado).
    menu: &'a MenuState,
    /// Saves (lista de espaços, perfil ativo, local de gravação).
    store: &'a SaveStore,
    /// Estado da UI (tela, som, prompt, carregamento).
    ui: &'a UiState,
    /// Rolagem a restaurar na coluna da janela (pixels de UI).
    scroll_y: f32,
}

impl Cx<'_> {
    /// Ícone do item `id`, no nível atual da ferramenta se for uma.
    fn item(&mut self, id: u16) -> Handle<Image> {
        let tier = item_tier(self.game, id);
        self.icons.item(self.images, id, tier)
    }

    /// Retrato do morador `npc` com humor `mood` (0 a 2).
    fn portrait(&mut self, npc: usize, mood: u8) -> Handle<Image> {
        self.icons.portrait(self.images, npc, mood)
    }
}

/// Atalho de `text` com as fontes de `cx` (descarta a entidade criada).
fn t(p: &mut ChildSpawnerCommands, cx: &Cx, s: &str, px: f32, color: Color, bold: bool) {
    text(p, cx.fonts, s, px, color, bold);
}

/// Botão de texto de 14 px na camada do overlay.
fn btn(
    p: &mut ChildSpawnerCommands,
    cx: &Cx,
    label: &str,
    action: Action,
    kind: BtnKind,
    enabled: bool,
) {
    button_with(
        p,
        cx.fonts,
        label,
        None,
        action,
        kind,
        enabled,
        LAYER_OVERLAY,
        14.0,
    );
}

/// Botão com o ícone do item `item` e um rótulo, na camada do overlay.
fn btn_icon(
    p: &mut ChildSpawnerCommands,
    cx: &mut Cx,
    label: &str,
    item: u16,
    action: Action,
    kind: BtnKind,
    enabled: bool,
) {
    let icon = cx.item(item);
    button_with(
        p,
        cx.fonts,
        label,
        Some(icon),
        action,
        kind,
        enabled,
        LAYER_OVERLAY,
        14.0,
    );
}

/// Etiqueta arredondada com texto de 12 px em negrito, fundo `bg` e texto `fg`.
///
/// `align_self: FlexStart` impede que ela estique na largura da coluna onde está.
fn badge(p: &mut ChildSpawnerCommands, cx: &Cx, s: &str, bg: Color, fg: Color) {
    p.spawn((
        Node {
            padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(8.0)),
            align_self: AlignSelf::FlexStart,
            ..Default::default()
        },
        BackgroundColor(bg),
        Pickable::IGNORE,
    ))
    .with_children(|b| t(b, cx, s, 12.0, fg, true));
}

/// Linha com `MenuState::message`, se houver: verde para sucesso, vermelho para erro.
fn message_line(p: &mut ChildSpawnerCommands, cx: &Cx) {
    if let Some((msg, err)) = &cx.menu.message {
        let (bg, fg) = if *err {
            (Color::srgb(0.99, 0.88, 0.85), BAD)
        } else {
            (Color::srgb(0.88, 0.96, 0.85), GOOD)
        };
        p.spawn((
            Node {
                padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..Default::default()
            },
            BackgroundColor(bg),
            Pickable::IGNORE,
        ))
        .with_children(|b| t(b, cx, msg, 14.0, fg, true));
    }
}

/// Janela de papel centralizada: cabeçalho fixo e corpo rolável preenchido por `body`.
///
/// * `title`: texto do cabeçalho; `width`: largura em pixels lógicos (no máximo 94% da tela);
/// * `close`: ação do botão "Fechar (Esc)", se houver; `gold`: mostra o ouro no cabeçalho;
/// * `body`: closure chamada uma vez para criar o conteúdo.
///
/// Layout: coluna flexbox com `max_height: 100%` e `overflow: clip`. O cabeçalho tem
/// `flex_shrink: 0` (nunca encolhe); o corpo tem `flex_grow`/`flex_shrink: 1`,
/// `min_height: 0` (pode ficar menor que o conteúdo, a regra clássica do flexbox) e
/// `overflow: scroll_y`, então só ele rola. O corpo começa no `ScrollPosition` guardado em
/// `cx.scroll_y`, para a reconstrução não pular de volta ao topo.
///
/// A closure recebe `cx` como parâmetro em vez de capturá-lo: `window` já tem o empréstimo
/// `&mut` de `cx` e o Rust não permite dois `&mut` vivos ao mesmo tempo.
fn window(
    p: &mut ChildSpawnerCommands,
    cx: &mut Cx,
    title: &str,
    width: f32,
    close: Option<Action>,
    gold: bool,
    body: impl FnOnce(&mut ChildSpawnerCommands, &mut Cx),
) {
    let scroll = cx.scroll_y;
    p.spawn((
        Node {
            width: Val::Px(width),
            max_width: Val::Percent(94.0),
            max_height: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            border: UiRect::all(Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(16.0)),
            overflow: Overflow::clip(),
            ..Default::default()
        },
        BackgroundColor(PAPER),
        BorderColor::all(FRAME),
        UiBlocker(LAYER_OVERLAY),
        RelativeCursorPosition::default(),
    ))
    .with_children(|w| {
        // Cabeçalho: título à esquerda; ouro e botão de fechar à direita (`SpaceBetween`).
        w.spawn((
            Node {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(12.0),
                padding: UiRect::axes(Val::Px(18.0), Val::Px(11.0)),
                border: UiRect::bottom(Val::Px(2.0)),
                flex_shrink: 0.0,
                ..Default::default()
            },
            BackgroundColor(PAPER_DEEP),
            BorderColor::all(CARD_LINE),
            Pickable::IGNORE,
        ))
        .with_children(|h| {
            t(h, cx, title, 21.0, INK, true);
            h.spawn((row(10.0), Pickable::IGNORE)).with_children(|r| {
                if gold {
                    image(r, cx.icons.glyph(Glyph::Coin), 18.0);
                    t(
                        r,
                        cx,
                        &format!("{}g", cx.game.gold),
                        16.0,
                        Color::srgb(0.66, 0.46, 0.06),
                        true,
                    );
                }
                if let Some(a) = close {
                    btn(r, cx, "Fechar (Esc)", a, BtnKind::Secondary, true);
                }
            });
        });
        // Corpo rolável.
        w.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(12.0),
                padding: UiRect::all(Val::Px(16.0)),
                overflow: Overflow::scroll_y(),
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_height: Val::Px(0.0),
                ..Default::default()
            },
            ScrollPosition(Vec2::new(0.0, scroll)),
            UiScroll,
            RelativeCursorPosition::default(),
        ))
        .with_children(|b| body(b, cx));
    });
}

/// Título de seção (16 px) com uma nota opcional menor ao lado.
fn section(p: &mut ChildSpawnerCommands, cx: &Cx, title: &str, note: &str) {
    p.spawn((row(10.0), Pickable::IGNORE)).with_children(|r| {
        t(r, cx, title, 16.0, INK, true);
        if !note.is_empty() {
            t(r, cx, note, 12.0, INK_SOFT, false);
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Reconstrução

/// Sistema que reconstrói o overlay quando a assinatura da tela muda.
///
/// Roda no fim de `Update`, depois da simulação e das ações. Passos:
///
/// ```text
/// 1. ajustes de MenuState (aba da loja, seleção de troca)
/// 2. view = current_view(...); sig = signature(...)
/// 3. sig == last_sig → fim (caso comum)
/// 4. guarda a rolagem se a view é a mesma; apaga os filhos de OverlayRoot
/// 5. cria o véu de fundo da view (UiBlocker em LAYER_OVERLAY) e chama build_view
/// 6. se há prompt, build_confirm por cima
/// ```
///
/// Reconstruir tudo é simples e não deixa estado velho para trás; o custo (recriar todas as
/// entidades da tela) só é pago no quadro em que algo visível mudou. `Query<Entity,
/// With<OverlayRoot>>` pede só o id das entidades que têm o marcador.
#[allow(clippy::too_many_arguments)]
pub fn refresh_overlay(
    mut commands: Commands,
    root_q: Query<Entity, With<OverlayRoot>>,
    scroll_q: Query<&ScrollPosition, With<UiScroll>>,
    fonts: Res<UiFonts>,
    mut icons: ResMut<UiIcons>,
    mut images: ResMut<Assets<Image>>,
    sim: Res<SimResource>,
    ui: Res<UiState>,
    mut menu: ResMut<MenuState>,
    store: Res<SaveStore>,
) {
    // let-else: sai cedo se a raiz não existir.
    let Ok(root) = root_q.single() else { return };
    // Loja diferente da última: começa na aba de compra.
    if sim.game.active_shop != menu.last_shop {
        menu.last_shop = sim.game.active_shop;
        menu.shop_sell = false;
    }
    let view = current_view(&ui, &menu, &sim.game);
    // A seleção de troca só vale enquanto a mochila está aberta.
    if !matches!(view, View::Panel(Panel::Bag)) && menu.swap_source.is_some() {
        menu.swap_source = None;
    }
    let sig = signature(view, &ui, &menu, &store, &sim.game);
    // O coração do padrão: mesmo hash = mesma tela; nada a fazer neste quadro.
    if sig == menu.last_sig {
        return;
    }
    // Mesma tela com dados novos (ex.: comprou algo): mantém a rolagem; tela nova: topo.
    let keep_scroll = menu.last_view == Some(view);
    let current_scroll = scroll_q.iter().next().map(|s| s.0.y).unwrap_or(0.0);
    menu.scroll_y = if keep_scroll { current_scroll } else { 0.0 };
    menu.last_sig = sig;
    menu.last_view = Some(view);
    // Apaga a árvore antiga (recursivamente). Os comandos de apagar e criar são aplicados juntos
    // depois do sistema, então nenhum quadro é desenhado com a tela vazia.
    commands.entity(root).despawn_children();
    if view == View::None && ui.confirm.is_none() {
        return;
    }
    // Daqui em diante só leitura: reempresta o `ResMut` como `&` para guardar em `Cx`.
    let menu: &MenuState = &menu;
    let mut cx = Cx {
        fonts: &fonts,
        icons: &mut icons,
        images: &mut images,
        game: &sim.game,
        menu,
        store: &store,
        ui: &ui,
        scroll_y: menu.scroll_y,
    };
    commands.entity(root).with_children(|p| {
        if view != View::None {
            let dim = match view {
                View::Title => Color::srgba(0.08, 0.10, 0.12, 0.18),
                // Opaco: os visuais sendo preparados atrás dele não são para o jogador.
                View::Loading => LOADING_BG,
                _ => BACKDROP,
            };
            // Janelas do jogo ficam entre a barra de ferramentas e a hotbar, sem cobrir nenhuma
            // delas.
            let in_game = !matches!(
                view,
                View::Loading | View::Title | View::Slots | View::Create | View::Pause
            );
            let pad = if in_game {
                UiRect {
                    left: Val::Px(24.0),
                    right: Val::Px(24.0),
                    top: Val::Px(100.0),
                    bottom: Val::Px(96.0),
                }
            } else {
                UiRect::all(Val::Px(24.0))
            };
            p.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    position_type: PositionType::Absolute,
                    justify_content: if view == View::Title {
                        JustifyContent::FlexStart
                    } else {
                        JustifyContent::Center
                    },
                    align_items: AlignItems::Center,
                    padding: pad,
                    ..Default::default()
                },
                BackgroundColor(dim),
                UiBlocker(LAYER_OVERLAY),
                RelativeCursorPosition::default(),
            ))
            .with_children(|b| build_view(b, &mut cx, view));
        }
        // O prompt vem por último, acima da tela (`ZIndex(5)` em `build_confirm`).
        if let Some(c) = &ui.confirm {
            build_confirm(p, &mut cx, c);
        }
    });
}

/// Chama o construtor da `view` dentro do véu de fundo `p`.
///
/// A cozinha aberta pela simulação e o painel da cozinha usam a mesma tela.
fn build_view(p: &mut ChildSpawnerCommands, cx: &mut Cx, view: View) {
    match view {
        View::None => {}
        View::Loading => loading_screen(p, cx),
        View::Title => title_screen(p, cx),
        View::Slots => slots_screen(p, cx),
        View::Create => create_screen(p, cx),
        View::Pause => pause_screen(p, cx),
        View::Morning => morning_modal(p, cx),
        View::Dialogue => dialogue_modal(p, cx),
        View::Shop(id) => shop_modal(p, cx, id),
        View::Kitchen | View::Panel(Panel::Kitchen) => kitchen_panel(p, cx),
        View::Panel(Panel::Bag) => bag_panel(p, cx),
        View::Panel(Panel::Skills) => skills_panel(p, cx),
        View::Panel(Panel::Decor) => decor_panel(p, cx),
        View::Panel(Panel::Residents) => residents_panel(p, cx),
        View::Panel(Panel::Atlas) => atlas_panel(p, cx),
        View::Panel(Panel::MineLift) => mine_panel(p, cx),
    }
}

/// Cria o prompt de confirmação: véu escuro em tela cheia e cartão com "sim" e "Cancelar".
///
/// Véu e cartão são `UiBlocker(LAYER_CONFIRM)`, então nada abaixo recebe hover ou clique.
/// `ZIndex(5)` desenha o prompt acima do irmão (o véu da tela).
fn build_confirm(p: &mut ChildSpawnerCommands, cx: &mut Cx, c: &Confirm) {
    p.spawn((
        Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            position_type: PositionType::Absolute,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..Default::default()
        },
        BackgroundColor(Color::srgba(0.05, 0.06, 0.08, 0.55)),
        UiBlocker(LAYER_CONFIRM),
        RelativeCursorPosition::default(),
        ZIndex(5),
    ))
    .with_children(|b| {
        b.spawn((
            Node {
                width: Val::Px(470.0),
                max_width: Val::Percent(92.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(14.0),
                padding: UiRect::all(Val::Px(22.0)),
                border: UiRect::all(Val::Px(3.0)),
                border_radius: BorderRadius::all(Val::Px(16.0)),
                ..Default::default()
            },
            BackgroundColor(PAPER),
            BorderColor::all(FRAME),
            UiBlocker(LAYER_CONFIRM),
            RelativeCursorPosition::default(),
        ))
        .with_children(|w| {
            t(w, cx, &c.title, 19.0, INK, true);
            t(w, cx, &c.body, 15.0, INK_SOFT, false);
            w.spawn((row(10.0), Pickable::IGNORE)).with_children(|r| {
                button_with(
                    r,
                    cx.fonts,
                    &c.yes,
                    None,
                    Action::ConfirmYes,
                    BtnKind::Danger,
                    true,
                    LAYER_CONFIRM,
                    15.0,
                );
                button_with(
                    r,
                    cx.fonts,
                    "Cancelar",
                    None,
                    Action::ConfirmNo,
                    BtnKind::Secondary,
                    true,
                    LAYER_CONFIRM,
                    15.0,
                );
            });
        });
    });
}

// ---------------------------------------------------------------------------------------------
// Menus

/// Azul-noite atrás do cartão de carregamento (a tela de carregamento da página usa a mesma cor).
const LOADING_BG: Color = Color::srgb(0.071, 0.094, 0.141);

/// Cartão de carregamento com a barra de progresso das cenas do aquecimento de shaders.
///
/// `ui.loading = (feitas, total)`, escrito por `warmup.rs`; a barra tem largura
/// `feitas / total` (`max(1)` evita dividir por zero). `BoxShadow` desenha uma sombra
/// projetada sob o cartão.
fn loading_screen(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    let (done, all) = cx.ui.loading.unwrap_or((0, 1));
    let share = (done as f32 / all.max(1) as f32).clamp(0.0, 1.0);
    p.spawn((
        Node {
            width: Val::Px(440.0),
            max_width: Val::Percent(92.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(12.0),
            padding: UiRect::all(Val::Px(26.0)),
            border: UiRect::all(Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(20.0)),
            ..Default::default()
        },
        BackgroundColor(PAPER),
        BorderColor::all(FRAME),
        BoxShadow::new(
            Color::srgba(0.0, 0.0, 0.0, 0.35),
            Val::Px(0.0),
            Val::Px(10.0),
            Val::Px(0.0),
            Val::Px(24.0),
        ),
        UiBlocker(LAYER_OVERLAY),
        RelativeCursorPosition::default(),
    ))
    .with_children(|c| {
        t(
            c,
            cx,
            "Fazendinha",
            34.0,
            Color::srgb(0.30, 0.52, 0.22),
            true,
        );
        t(
            c,
            cx,
            "Vale Verde",
            20.0,
            Color::srgb(0.62, 0.36, 0.16),
            true,
        );
        t(c, cx, "Preparando os gráficos…", 15.0, INK_SOFT, false);
        c.spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(12.0),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..Default::default()
            },
            BackgroundColor(PAPER_DEEP),
            Pickable::IGNORE,
        ))
        .with_children(|bar| {
            bar.spawn((
                Node {
                    width: Val::Percent(share * 100.0),
                    height: Val::Percent(100.0),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..Default::default()
                },
                BackgroundColor(Color::srgb(0.36, 0.62, 0.28)),
                Pickable::IGNORE,
            ));
        });
        t(
            c,
            cx,
            &format!("{done} de {all} cenas"),
            12.0,
            INK_SOFT,
            false,
        );
    });
}

/// Tela de título: logotipo, Continuar (save mais recente), Iniciar, Carregar e importações.
///
/// O cartão fica à esquerda (`margin` de 4% e véu com `JustifyContent::FlexStart`) para deixar
/// a fazenda visível ao fundo, e rola sozinho (`UiScroll`) em janelas baixas. O tempo relativo
/// ("salvo há 5 min") é calculado na construção e não entra na assinatura.
fn title_screen(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    let latest = cx.store.latest();
    let legacy = cx.store.legacy_saves().len();
    p.spawn((
        Node {
            width: Val::Px(470.0),
            max_width: Val::Percent(94.0),
            max_height: Val::Percent(94.0),
            margin: UiRect::left(Val::Percent(4.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(12.0),
            padding: UiRect::all(Val::Px(26.0)),
            border: UiRect::all(Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(20.0)),
            overflow: Overflow::scroll_y(),
            ..Default::default()
        },
        BackgroundColor(Color::srgba(0.995, 0.965, 0.89, 0.96)),
        BorderColor::all(FRAME),
        UiBlocker(LAYER_OVERLAY),
        RelativeCursorPosition::default(),
        UiScroll,
        ScrollPosition::default(),
    ))
    .with_children(|c| {
        t(c, cx, "Fazendinha", 44.0, Color::srgb(0.30, 0.52, 0.22), true);
        t(c, cx, "Vale Verde", 26.0, Color::srgb(0.62, 0.36, 0.16), true);
        t(c, cx, "Bem-vindo ao Vale Verde! Cultive, crie animais, pesque, explore a mina e faça amigos na Vila Mineral.", 15.0, INK_SOFT, false);
        c.spawn((col(4.0), Pickable::IGNORE)).with_children(|b| {
            btn(b, cx, "Continuar", Action::Continue, BtnKind::Primary, latest.is_some());
            let hint = match &latest {
                Some(p) => format!("{} · {}", p.name, relative_time(p.updated_at, now_ms())),
                None => "Nenhuma fazenda salva ainda".into(),
            };
            t(b, cx, &hint, 12.0, INK_SOFT, false);
        });
        c.spawn((col(4.0), Pickable::IGNORE)).with_children(|b| {
            btn(b, cx, "Iniciar jogo", Action::OpenSlots { load: false }, BtnKind::Secondary, true);
            t(b, cx, "Escolher um dos três espaços de save", 12.0, INK_SOFT, false);
        });
        btn(c, cx, "Carregar", Action::OpenSlots { load: true }, BtnKind::Secondary, true);
        if legacy > 0 {
            c.spawn((col(4.0), Pickable::IGNORE)).with_children(|b| {
                btn(b, cx, &format!("Importar saves do jogo 2D ({legacy})"), Action::ImportLegacy, BtnKind::Secondary, true);
                t(b, cx, "Copia as fazendas da versão 2D deste navegador. Os saves originais não são alterados.", 12.0, INK_SOFT, false);
            });
        }
        btn(c, cx, "Importar save (.faz)", Action::ImportSave, BtnKind::Ghost, true);
        // `cfg!` vira um `bool` constante; ao contrário de `#[cfg]`, os dois lados ainda compilam.
        if !cfg!(target_arch = "wasm32") {
            btn(c, cx, "Sair do jogo", Action::Quit, BtnKind::Ghost, true);
        }
        message_line(c, cx);
        t(c, cx, &format!("Saves em: {}", cx.store.location), 11.0, INK_SOFT, false);
        t(c, cx, "WASD/setas andar · clique ou Espaço usar · E interagir · 1–0 itens · roda do mouse troca item · Esc menu", 11.0, INK_SOFT, false);
    });
}

/// Lista dos `SLOT_LIMIT` espaços de save, cada um com resumo e Jogar/Exportar/Apagar (ou
/// "Criar fazenda aqui", se vazio).
///
/// A etiqueta "em jogo" marca o perfil ativo quando a lista foi aberta pela pausa. Save
/// danificado mostra o aviso e desabilita "Jogar".
fn slots_screen(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    let title = if cx.menu.slots_load {
        "Carregar fazenda"
    } else {
        "Iniciar jogo · escolha um espaço"
    };
    window(p, cx, title, 720.0, None, false, |b, cx| {
        let slots = cx.store.slots();
        let active = cx.store.active().map(|p| p.id.clone());
        for (i, slot) in slots.iter().enumerate() {
            b.spawn((card(Val::Percent(100.0)), Pickable::IGNORE))
                .with_children(|c| match slot {
                    Some(info) => {
                        c.spawn((row(10.0), Pickable::IGNORE)).with_children(|r| {
                            t(
                                r,
                                cx,
                                &format!("Espaço {} · {}", i + 1, info.profile.name),
                                17.0,
                                INK,
                                true,
                            );
                            if active.as_deref() == Some(info.profile.id.as_str())
                                && cx.ui.screen != Screen::MainMenu
                            {
                                badge(r, cx, "em jogo", Color::srgb(0.84, 0.94, 0.80), GOOD);
                            }
                        });
                        // Danificado sem cópia boa: o motivo e o que o jogador pode fazer
                        // (o jogo nunca apaga sozinho). Danificado com cópia boa: o resumo da
                        // cópia, que é o que "Jogar" abre, com o aviso.
                        let detail = if info.corrupt {
                            format!(
                                "Save danificado: {} Exporte para guardar ou apague para liberar o espaço.",
                                info.problem.as_deref().unwrap_or("")
                            )
                        } else if let (true, Some(s)) = (info.from_backup, &info.summary) {
                            format!(
                                "Save atual danificado; abrirá a cópia anterior (Dia {} · {} · Ano {} · {}g).",
                                s.day, s.season, s.year, s.gold
                            )
                        } else if let Some(s) = &info.summary {
                            format!(
                                "Dia {} · {} · Ano {} · {}g · {}",
                                s.day, s.season, s.year, s.gold, s.map
                            )
                        } else {
                            "Ainda sem progresso salvo".to_string()
                        };
                        t(
                            c,
                            cx,
                            &detail,
                            14.0,
                            if info.corrupt || info.from_backup {
                                BAD
                            } else {
                                INK_SOFT
                            },
                            false,
                        );
                        t(
                            c,
                            cx,
                            &relative_time(info.profile.updated_at, now_ms()),
                            12.0,
                            INK_SOFT,
                            false,
                        );
                        c.spawn((row(8.0), Pickable::IGNORE)).with_children(|r| {
                            let label = if info.has_save { "Jogar" } else { "Começar" };
                            btn(
                                r,
                                cx,
                                label,
                                Action::PlaySlot(info.profile.id.clone()),
                                BtnKind::Primary,
                                !info.corrupt,
                            );
                            if info.has_save {
                                btn(
                                    r,
                                    cx,
                                    "Exportar",
                                    Action::ExportSlot(info.profile.id.clone()),
                                    BtnKind::Secondary,
                                    true,
                                );
                            }
                            btn(
                                r,
                                cx,
                                "Apagar save",
                                Action::AskDelete(info.profile.id.clone()),
                                BtnKind::Danger,
                                true,
                            );
                        });
                    }
                    None => {
                        t(
                            c,
                            cx,
                            &format!("Espaço {} · vazio", i + 1),
                            17.0,
                            INK_SOFT,
                            true,
                        );
                        t(
                            c,
                            cx,
                            "Comece uma fazenda nova neste espaço.",
                            14.0,
                            INK_SOFT,
                            false,
                        );
                        btn(
                            c,
                            cx,
                            "Criar fazenda aqui",
                            Action::NewInSlot(i),
                            BtnKind::Primary,
                            true,
                        );
                    }
                });
        }
        message_line(b, cx);
        b.spawn((row(10.0), Pickable::IGNORE)).with_children(|r| {
            btn(
                r,
                cx,
                "← Voltar",
                Action::BackToTitle,
                BtnKind::Secondary,
                true,
            );
            t(
                r,
                cx,
                &format!("{} espaços · saves em {}", SLOT_LIMIT, cx.store.location),
                11.0,
                INK_SOFT,
                false,
            );
        });
    });
}

/// Tela de criação: campo com o nome digitado e "Criar e começar" (só com nome não vazio).
fn create_screen(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    let slot = cx.menu.create_slot;
    window(
        p,
        cx,
        &format!("Nova fazenda · espaço {}", slot + 1),
        560.0,
        None,
        false,
        |b, cx| {
            t(b, cx, "Nome da fazenda", 15.0, INK, true);
            // Campo de texto "falso": cartão branco com o nome e uma barra como cursor; as teclas são
            // tratadas por `menu_keys`.
            b.spawn((
                Node {
                    padding: UiRect::axes(Val::Px(12.0), Val::Px(10.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    min_height: Val::Px(44.0),
                    ..Default::default()
                },
                BackgroundColor(Color::WHITE),
                BorderColor::all(Color::srgb(0.40, 0.62, 0.30)),
                Pickable::IGNORE,
            ))
            .with_children(|f| t(f, cx, &format!("{}|", cx.menu.name_input), 18.0, INK, true));
            t(
                b,
                cx,
                &format!("Digite até {NAME_MAX} letras e aperte Enter. Backspace apaga."),
                12.0,
                INK_SOFT,
                false,
            );
            message_line(b, cx);
            b.spawn((row(10.0), Pickable::IGNORE)).with_children(|r| {
                btn(
                    r,
                    cx,
                    "Criar e começar",
                    Action::CreateFarm,
                    BtnKind::Primary,
                    !cx.menu.name_input.trim().is_empty(),
                );
                btn(
                    r,
                    cx,
                    "Cancelar",
                    Action::BackToTitle,
                    BtnKind::Secondary,
                    true,
                );
            });
        },
    );
}

/// Menu de pausa: continuar, salvar, carregar outro save, sair para o menu, som e volume.
fn pause_screen(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    window(p, cx, "Menu do jogo", 460.0, None, false, |b, cx| {
        btn(b, cx, "Continuar", Action::Resume, BtnKind::Primary, true);
        btn(
            b,
            cx,
            "Salvar agora",
            Action::SaveNow,
            BtnKind::Secondary,
            true,
        );
        btn(
            b,
            cx,
            "Carregar outro save",
            Action::PauseLoad,
            BtnKind::Secondary,
            true,
        );
        btn(
            b,
            cx,
            "Sair para o menu principal",
            Action::ToMenu,
            BtnKind::Secondary,
            true,
        );
        b.spawn((row(8.0), Pickable::IGNORE)).with_children(|r| {
            btn(
                r,
                cx,
                if cx.ui.muted {
                    "Som: desligado"
                } else {
                    "Som: ligado"
                },
                Action::ToggleMute,
                BtnKind::Ghost,
                true,
            );
            btn(r, cx, "−", Action::Volume(-1), BtnKind::Ghost, !cx.ui.muted);
            t(
                r,
                cx,
                &format!("Volume {}%", (cx.ui.volume * 100.0).round() as i32),
                14.0,
                INK,
                true,
            );
            btn(r, cx, "+", Action::Volume(1), BtnKind::Ghost, !cx.ui.muted);
        });
        if !cfg!(target_arch = "wasm32") {
            btn(
                b,
                cx,
                "Salvar e sair do jogo",
                Action::Quit,
                BtnKind::Ghost,
                true,
            );
        }
        message_line(b, cx);
        t(
            b,
            cx,
            "O jogo também salva sozinho a cada manhã e a cada 20 segundos de jogo.",
            12.0,
            INK_SOFT,
            false,
        );
        t(b, cx, "Controles: WASD/setas · clique/Espaço usar · botão direito ou E interagir · 1–0 e roda do mouse itens · I H B C R M G painéis · +/− ou Z/X zoom · F2 esconder HUD · F3 desempenho", 12.0, INK_SOFT, false);
    });
}

// ---------------------------------------------------------------------------------------------
// Modais da simulação

/// Modal do resumo da manhã (`Game::morning_summary`), fechado por "Levantar da cama".
fn morning_modal(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    window(
        p,
        cx,
        "Novo amanhecer na Fazenda Vale Verde!",
        620.0,
        None,
        false,
        |b, cx| {
            b.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(12.0),
                    ..Default::default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|c| {
                image(c, cx.icons.glyph(Glyph::Sun), 54.0);
                text_centered(c, cx.fonts, &cx.game.morning_summary, 17.0, INK, true);
                text_centered(
                    c,
                    cx.fonts,
                    "Seu progresso foi salvo automaticamente.",
                    13.0,
                    INK_SOFT,
                    false,
                );
                btn(
                    c,
                    cx,
                    "Levantar da cama",
                    Action::DismissMorning,
                    BtnKind::Primary,
                    true,
                );
            });
        },
    );
}

/// Nome do estado de relacionamento para a UI.
fn status_name(s: RelationStatus) -> &'static str {
    match s {
        RelationStatus::Single => "Solteiro(a)",
        RelationStatus::Dating => "Namorando",
        RelationStatus::Married => "Casado(a)",
    }
}

/// Corações (pontos / 100) a partir dos quais o retrato de um morador usa o humor 2
/// (apaixonado, com coraçãozinho). Fonte única para o diálogo e a lista de relacionamentos:
/// antes um usava 6 e o outro 5, e o mesmo morador aparecia com caras diferentes (AUD-23).
const PORTRAIT_LOVE_HEARTS: u16 = 6;

/// Modal de diálogo: retrato, corações e estado (pretendentes), fala atual e presentes.
///
/// Lê `active_dialogue_npc` (índice em `NPCS` e `game.npcs`) e os textos do diálogo do `Game`.
/// Corações = `pontos / 100`. Os botões de presente usam `Action::Gift(espaço)`; a regra
/// (aceitar ou não, quanto vale) fica em `Game::gift_dialogue_npc`.
fn dialogue_modal(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    let g = cx.game;
    let id = g.active_dialogue_npc.max(0) as usize;
    let Some(npc) = g.npcs.get(id) else { return };
    let def = &NPCS[id.min(NPCS.len() - 1)];
    let hearts_n = npc.points / 100;
    // Humor do retrato: sorri com 2+ corações e ganha um coraçãozinho com
    // `PORTRAIT_LOVE_HEARTS`+.
    let mood = if hearts_n >= PORTRAIT_LOVE_HEARTS {
        2
    } else if hearts_n >= 2 {
        1
    } else {
        0
    };
    let status = npc.status;
    window(
        p,
        cx,
        &format!("{} · {}", def.name, def.role),
        760.0,
        Some(Action::CloseAll),
        false,
        |b, cx| {
            b.spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(16.0),
                    align_items: AlignItems::FlexStart,
                    ..Default::default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|r| {
                let portrait = cx.portrait(id, mood);
                r.spawn((
                    Node {
                        border: UiRect::all(Val::Px(3.0)),
                        border_radius: BorderRadius::all(Val::Px(10.0)),
                        overflow: Overflow::clip(),
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    BorderColor::all(FRAME),
                    Pickable::IGNORE,
                ))
                .with_children(|f| {
                    image(f, portrait, 132.0);
                });
                r.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(8.0),
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|c| {
                    if def.romanceable {
                        c.spawn((row(8.0), Pickable::IGNORE)).with_children(|h| {
                            hearts(h, cx.icons, hearts_n, 10, 16.0);
                            t(
                                h,
                                cx,
                                &format!(
                                    "({}/10 · Coração {} · {})",
                                    hearts_n,
                                    heart_color_name(hearts_n),
                                    status_name(status)
                                ),
                                13.0,
                                INK,
                                true,
                            );
                        });
                    }
                    t(
                        c,
                        cx,
                        &format!("“{}”", cx.game.dialogue_text),
                        17.0,
                        INK,
                        true,
                    );
                    if !cx.game.dialogue_sub.is_empty() {
                        badge(
                            c,
                            cx,
                            &cx.game.dialogue_sub,
                            Color::srgb(0.98, 0.90, 0.70),
                            Color::srgb(0.50, 0.30, 0.10),
                        );
                    }
                    if def.romanceable {
                        t(
                            c,
                            cx,
                            &format!("Presentes favoritos: {}", def.loves_hint),
                            13.0,
                            INK_SOFT,
                            false,
                        );
                    }
                });
            });
            if def.romanceable {
                section(
                    b,
                    cx,
                    "Entregar presente, Buquê ou Pena Azul da mochila",
                    "",
                );
                // Filtro só da UI: oferece itens de id ≥ 30 (colheitas em diante; 80 e 81 já estão
                // nessa faixa). O núcleo (`gift_to_npc`) só recusa espaço vazio e ferramentas.
                let gifts: Vec<(usize, u16, u16)> = cx
                    .game
                    .inv
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.count > 0 && (s.item >= 30 || s.item == 80 || s.item == 81))
                    .map(|(i, s)| (i, s.item, s.count))
                    .collect();
                if gifts.is_empty() {
                    t(b, cx, &format!("Colha plantações, ovos, flores ou compre bolos, Buquê e Pena Azul nas lojas para presentear {}!", def.name), 13.0, INK_SOFT, false);
                } else {
                    b.spawn((wrap_row(6.0), Pickable::IGNORE))
                        .with_children(|w| {
                            for (slot, item, count) in gifts {
                                btn_icon(
                                    w,
                                    cx,
                                    &format!("Dar {} ({})", item_name(item), count),
                                    item,
                                    Action::Gift(slot),
                                    BtnKind::Secondary,
                                    true,
                                );
                            }
                        });
                }
            }
        },
    );
}

/// Lojas da vila, indexadas por `Game::active_shop - 1`: `(morador em NPCS, título, saudação)`.
///
/// O índice do morador escolhe o retrato do vendedor no topo da loja.
const VENDORS: [(usize, &str, &str); 4] = [
    (5, "Armazém Geral do Jeff · 12 sementes e romance", "Temos todas as 12 sementes para sua fazenda! Culturas na estação ideal rendem +30% de ouro!"),
    (6, "Rancho Yodel do Barley · vacas, galinhas e ovelhas", "Cuide bem das suas vacas, galinhas e ovelhas! Dê carinho e feno todos os dias!"),
    (7, "Ferraria do Saibara · melhoria das 5 ferramentas", "Aprimore enxada, regador, machado, picareta e foice para aumentar o alcance na roça!"),
    (8, "Pousada e Taverna do Doug · refeições e energia", "Pratos quentinhos restauram sua energia na hora ou conquistam corações na Vila Mineral!"),
];

/// Cartão de oferta: ícone do item, título, linha de detalhes, etiqueta opcional e botões.
///
/// * `extra`: `(texto, destaque)`; com destaque a etiqueta fica dourada;
/// * `buttons`: `(rótulo, ação, habilitado)`; o primeiro é `Primary`, os demais `Secondary`.
///
/// Também serve de cartão informativo (sem botões) nos catálogos da mochila e na oficina.
fn shop_card(
    p: &mut ChildSpawnerCommands,
    cx: &mut Cx,
    item: u16,
    title: &str,
    meta: &str,
    extra: Option<(&str, bool)>,
    buttons: Vec<(String, Action, bool)>,
) {
    let icon = cx.item(item);
    p.spawn((card(Val::Px(262.0)), Pickable::IGNORE))
        .with_children(|c| {
            c.spawn((row(10.0), Pickable::IGNORE)).with_children(|r| {
                image(r, icon, 40.0);
                r.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(3.0),
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|m| {
                    t(m, cx, title, 15.0, INK, true);
                    t(m, cx, meta, 12.0, INK_SOFT, false);
                    if let Some((badge_text, good)) = extra {
                        let (bg, fg) = if good {
                            (Color::srgb(0.99, 0.93, 0.62), Color::srgb(0.52, 0.34, 0.02))
                        } else {
                            (PAPER_DEEP, INK_SOFT)
                        };
                        badge(m, cx, badge_text, bg, fg);
                    }
                });
            });
            c.spawn((wrap_row(6.0), Pickable::IGNORE))
                .with_children(|r| {
                    for (i, (label, action, enabled)) in buttons.into_iter().enumerate() {
                        btn(
                            r,
                            cx,
                            &label,
                            action,
                            if i == 0 {
                                BtnKind::Primary
                            } else {
                                BtnKind::Secondary
                            },
                            enabled,
                        );
                    }
                });
        });
}

/// Modal de loja: saudação do vendedor, abas comprar/vender e a grade de ofertas da loja `shop`.
///
/// `shop`: 1 Armazém (sementes, vara, buquê, pena), 2 Rancho (animais, feno, ferramentas),
/// 3 Ferraria (melhorias e minério), 4 Taverna (refeições). Preços vêm de `item_buy_price`,
/// `CROPS`, `AnimalKind::buy_price` e `tool_upgrade_cost`; alguns cartões repetem o preço no
/// rótulo. `enabled` = dá para pagar (prévia; `Game::shop_buy_item` e afins validam a compra).
fn shop_modal(p: &mut ChildSpawnerCommands, cx: &mut Cx, shop: u8) {
    // `clamp` protege o índice: lojas vão de 1 a 4.
    let (npc, title, greet) = VENDORS[(shop.clamp(1, 4) - 1) as usize];
    window(
        p,
        cx,
        title,
        920.0,
        Some(Action::CloseAll),
        true,
        |b, cx| {
            let g = cx.game;
            b.spawn((row(14.0), Pickable::IGNORE)).with_children(|r| {
                let portrait = cx.portrait(npc, 1);
                image(r, portrait, 76.0);
                r.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|c| {
                    t(c, cx, &format!("“{greet}”"), 15.0, INK, true);
                    t(
                        c,
                        cx,
                        &format!(
                            "Animais na fazenda: {}/14 · Ração no cocho: {}",
                            g.animals.len(),
                            g.trough_feed
                        ),
                        13.0,
                        INK_SOFT,
                        false,
                    );
                });
            });
            b.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
                btn(
                    r,
                    cx,
                    "Comprar / Aprimorar",
                    Action::ShopTab(false),
                    if cx.menu.shop_sell {
                        BtnKind::Tab
                    } else {
                        BtnKind::TabActive
                    },
                    true,
                );
                btn(
                    r,
                    cx,
                    "Vender colheitas e produtos",
                    Action::ShopTab(true),
                    if cx.menu.shop_sell {
                        BtnKind::TabActive
                    } else {
                        BtnKind::Tab
                    },
                    true,
                );
            });
            // Aba de venda: grade própria e fim.
            if cx.menu.shop_sell {
                sell_grid(b, cx);
                return;
            }
            b.spawn((wrap_row(10.0), Pickable::IGNORE)).with_children(|grid| match shop {
            // 1: Armazém Geral (sementes e itens de romance).
            1 => {
                for (i, crop) in CROPS.iter().enumerate() {
                    // Sementes ocupam os ids 10.. na ordem de `CROPS` (`ITEM_SEED_BASE` no núcleo).
                    let seed = 10 + i as u16;
                    let price = crop.seed_price;
                    let regrow = if crop.regrow_days > 0 { format!(" · rebrota ({}d)", crop.regrow_days) } else { String::new() };
                    // Colheita vendida na estação ideal rende +30% (`item_sell_price`).
                    let bonus = crop.best_season == g.season;
                    let badge_text = if bonus { "Estação ideal (+30% de ouro!)".to_string() } else { format!("Bônus em: {}", crop.best_season.name()) };
                    shop_card(
                        grid,
                        cx,
                        ITEM_CROP_BASE + i as u16,
                        crop.seed_name,
                        &format!("Cresce: {}d{} · venda ~{}g", crop.days_to_grow, regrow, crop.sell_price),
                        Some((badge_text.as_str(), bonus)),
                        vec![(format!("x1 ({}g)", price), Action::BuyItem(seed, 1), g.gold >= price), (format!("x5 ({}g)", price * 5), Action::BuyItem(seed, 5), g.gold >= price * 5)],
                    );
                }
                for (item, title, meta) in [
                    (8u16, "Vara de Pesca", "Pesque 8 espécies de peixes e baús no lago, no rio e na fonte!"),
                    (80, "Buquê de Flores", "Inicia o namoro ao entregar com 6+ corações!"),
                    (81, "Pena Azul", "Pedido de casamento oficial com 8+ corações!"),
                ] {
                    let price = item_buy_price(item);
                    shop_card(grid, cx, item, title, meta, None, vec![(format!("Comprar ({price}g)"), Action::BuyItem(item, 1), g.gold >= price)]);
                }
            }
            // 2: Rancho (animais, feno e ferramentas de criação).
            2 => {
                for (kind_id, kind, icon, title, meta) in [
                    (0u32, AnimalKind::Chicken, 50u16, "Comprar galinha", "Bota ovos frescos (e ovos dourados com 4+ corações) todas as manhãs!"),
                    (1, AnimalKind::Cow, 52, "Comprar vaca leiteira", "Produz leite fresco todos os dias com a ordenhadeira!"),
                    (2, AnimalKind::Sheep, 54, "Comprar ovelha lanuda", "Produz lã valiosa a cada 3 dias com a tosquiadeira!"),
                ] {
                    let price = kind.buy_price();
                    // 14 = `ANIMAL_CAPACITY` do núcleo, repetido aqui só para a prévia do botão.
                    let room = g.animals.len() < 14;
                    shop_card(grid, cx, icon, title, meta, None, vec![(format!("Adotar {} ({}g)", kind.name(), price), Action::BuyAnimal(kind_id), room && g.gold >= price)]);
                }
                // Preços lidos do núcleo (`item_buy_price`): 63 feno, 6 ordenhadeira, 7
                // tosquiadeira. Antes eram escritos à mão nos rótulos (AUD-15).
                let (fodder, milker, shears) = (item_buy_price(63), item_buy_price(6), item_buy_price(7));
                shop_card(grid, cx, 63, "Feno / ração animal", "Abasteça o cocho do pasto para manter os animais felizes!", None, vec![(format!("x1 ({fodder}g)"), Action::BuyItem(63, 1), g.gold >= fodder), (format!("x5 ({}g)", fodder * 5), Action::BuyItem(63, 5), g.gold >= fodder * 5)]);
                shop_card(grid, cx, 6, "Ordenhadeira", "Ferramenta para ordenhar suas vacas.", None, vec![(format!("Comprar ({milker}g)"), Action::BuyItem(6, 1), g.gold >= milker)]);
                shop_card(grid, cx, 7, "Tosquiadeira", "Ferramenta para tosquiar a lã das ovelhas.", None, vec![(format!("Comprar ({shears}g)"), Action::BuyItem(7, 1), g.gold >= shears)]);
            }
            // 3: Ferraria (melhoria das ferramentas e minério).
            3 => {
                let names = ["Enxada", "Regador", "Machado", "Picareta", "Foice"];
                for (idx, name) in names.iter().enumerate() {
                    let cur = g.tool_levels[idx];
                    // `(ouro, minérios, rótulo)` do próximo nível, lidos do núcleo.
                    let (gold, ore, next_label) = tool_upgrade_cost(cur + 1);
                    let maxed = cur >= 5;
                    let meta = if maxed { "Nível máximo (Mithril)!".to_string() } else { format!("Próximo: {next_label} ({gold}g + {ore} minérios)") };
                    // 62 = minério brilhante (`ITEM_ORE`), gasto junto com o ouro.
                    let buttons = if maxed { vec![] } else { vec![(format!("Aprimorar ({gold}g)"), Action::UpgradeTool(idx), g.gold >= gold && g.item_count(62) >= ore as u32)] };
                    shop_card(grid, cx, idx as u16 + 1, &format!("{} ({})", name, tool_tier_label(cur)), &meta, maxed.then_some(("Mestre", true)), buttons);
                }
                // Preço repetido de `item_buy_price(62)`.
                shop_card(grid, cx, 62, "Minério brilhante", "Usado para forjar melhorias nas suas 5 ferramentas!", None, vec![("x1 (110g)".into(), Action::BuyItem(62, 1), g.gold >= 110), ("x2 (220g)".into(), Action::BuyItem(62, 2), g.gold >= 220)]);
            }
            // 4: Taverna (refeições).
            _ => {
                for (item, desc) in [(70u16, "+35 energia · amado por Cliff!"), (71, "+65 energia · amado por Ann e Cliff!"), (73, "+55 energia · favorito da Karen!"), (72, "+90 energia · presente amado de romance!")] {
                    let price = item_buy_price(item);
                    shop_card(grid, cx, item, item_name(item), desc, None, vec![(format!("Comprar ({price}g)"), Action::BuyItem(item, 1), g.gold >= price)]);
                }
            }
        });
        },
    );
}

/// Grade de venda: um cartão por espaço do inventário com item vendável (preço > 0).
///
/// Ferramentas (id < 10) ficam de fora; o preço vem de `item_sell_price`, que considera a
/// estação (bônus de colheita na estação ideal). Vende 1 unidade ou a pilha toda.
fn sell_grid(b: &mut ChildSpawnerCommands, cx: &mut Cx) {
    let g = cx.game;
    let items: Vec<(usize, u16, u16, u32)> = g
        .inv
        .iter()
        .enumerate()
        .filter(|(_, s)| s.item >= 10 && s.count > 0)
        .filter_map(|(i, s)| {
            let price = item_sell_price(s.item, g.season);
            (price > 0).then_some((i, s.item, s.count, price))
        })
        .collect();
    if items.is_empty() {
        t(
            b,
            cx,
            "Você não tem colheitas ou produtos vendáveis na mochila no momento.",
            14.0,
            INK_SOFT,
            false,
        );
        return;
    }
    b.spawn((wrap_row(10.0), Pickable::IGNORE))
        .with_children(|grid| {
            for (slot, item, count, price) in items {
                shop_card(
                    grid,
                    cx,
                    item,
                    &format!("{} (x{})", item_name(item), count),
                    &format!("Valor unitário: {price}g"),
                    None,
                    vec![
                        (
                            format!("Vender 1 (+{price}g)"),
                            Action::Sell(slot, false),
                            true,
                        ),
                        (
                            format!("Tudo (+{}g)", price * count as u32),
                            Action::Sell(slot, true),
                            true,
                        ),
                    ],
                );
            }
        });
}

/// Caderno de receitas: cada receita com professor, ingredientes (tenho/preciso) e "Preparar".
///
/// Receita conhecida = bit ligado em `recipe_unlocks`. "Preparar" só fica habilitado em casa
/// (`MapId::Farmhouse`) e com todos os ingredientes; `Game::cook_recipe` confere de novo.
fn kitchen_panel(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    let g = cx.game;
    // `recipe_unlocks` é um campo de bits: bit i ligado = receita i aprendida.
    let learned = (0..COOKING_RECIPES.len())
        .filter(|i| g.recipe_unlocks & (1 << i) != 0)
        .count();
    let at_home = g.map == MapId::Farmhouse;
    window(
        p,
        cx,
        &format!(
            "Caderno de receitas · {}/{} descobertas",
            learned,
            COOKING_RECIPES.len()
        ),
        900.0,
        Some(Action::CloseAll),
        false,
        |b, cx| {
            b.spawn((card(Val::Percent(100.0)), Pickable::IGNORE)).with_children(|c| {
            t(c, cx, "Cozinha da Fazenda", 16.0, INK, true);
            t(c, cx, "Moradores compartilham segredos conforme a amizade cresce. Colha, cuide dos animais e cozinhe pratos que ajudam nas suas aventuras.", 13.0, INK_SOFT, false);
            t(c, cx, if at_home { "Você está em casa. Ingredientes são retirados da mochila." } else { "Visite sua casa para preparar os pratos." }, 13.0, if at_home { GOOD } else { BAD }, true);
        });
            b.spawn((wrap_row(10.0), Pickable::IGNORE))
                .with_children(|grid| {
                    for (i, r) in COOKING_RECIPES.iter().enumerate() {
                        let known = g.recipe_unlocks & (1 << i) != 0;
                        let teacher = NPCS[r.teacher].name;
                        // `(item, quantidade pedida, quantidade na mochila)`; id 0 marca posição vazia da
                        // receita.
                        let ingredients: Vec<(u16, u16, u32)> = r
                            .ingredients
                            .iter()
                            .filter(|(it, _)| *it != 0)
                            .map(|&(it, q)| (it, q, g.item_count(it)))
                            .collect();
                        let ready = known
                            && at_home
                            && ingredients.iter().all(|(_, q, have)| *have >= *q as u32);
                        let icon = if known { Some(cx.item(r.item)) } else { None };
                        // Ícones resolvidos antes de montar o cartão (`cx.item` pede `&mut`: pode criar a
                        // textura).
                        let ing_icons: Vec<Handle<Image>> =
                            ingredients.iter().map(|(it, _, _)| cx.item(*it)).collect();
                        grid.spawn((card(Val::Px(275.0)), Pickable::IGNORE))
                            .with_children(|c| {
                                c.spawn((row(10.0), Pickable::IGNORE)).with_children(|h| {
                                    match &icon {
                                        Some(i) => {
                                            image(h, i.clone(), 38.0);
                                        }
                                        None => {
                                            image(h, cx.icons.glyph(Glyph::Lock), 30.0);
                                        }
                                    }
                                    h.spawn((col(2.0), Pickable::IGNORE)).with_children(|m| {
                                        t(
                                            m,
                                            cx,
                                            if known {
                                                "RECEITA APRENDIDA"
                                            } else {
                                                "RECEITA DESCONHECIDA"
                                            },
                                            11.0,
                                            INK_SOFT,
                                            true,
                                        );
                                        t(
                                            m,
                                            cx,
                                            if known {
                                                item_name(r.item)
                                            } else {
                                                "Receita por descobrir"
                                            },
                                            15.0,
                                            INK,
                                            true,
                                        );
                                    });
                                });
                                let teach = if known {
                                    format!("Ensinada por {teacher}")
                                } else if r.hearts > 0 {
                                    format!(
                                        "Converse com {teacher} quando tiver {} {}",
                                        r.hearts,
                                        if r.hearts == 1 {
                                            "coração"
                                        } else {
                                            "corações"
                                        }
                                    )
                                } else {
                                    format!("Converse com {teacher}")
                                };
                                t(c, cx, &teach, 12.0, INK_SOFT, false);
                                if known {
                                    c.spawn((wrap_row(6.0), Pickable::IGNORE))
                                        .with_children(|w| {
                                            for ((it, q, have), ic) in
                                                ingredients.iter().zip(ing_icons.iter())
                                            {
                                                w.spawn((row(3.0), Pickable::IGNORE))
                                                    .with_children(|x| {
                                                        image(x, ic.clone(), 18.0);
                                                        t(
                                                            x,
                                                            cx,
                                                            &format!(
                                                                "{} {}/{}",
                                                                item_name(*it),
                                                                have,
                                                                q
                                                            ),
                                                            12.0,
                                                            if *have >= *q as u32 {
                                                                GOOD
                                                            } else {
                                                                BAD
                                                            },
                                                            true,
                                                        );
                                                    });
                                            }
                                        });
                                    // +60 min com "Tempero de Mestre" (regra do núcleo repetida só para
                                    // exibir).
                                    let minutes = if r.minutes > 0 {
                                        format!(
                                            " ({} min)",
                                            r.minutes
                                                + if g.has_node(NODE_MASTER_SEASONING) {
                                                    60
                                                } else {
                                                    0
                                                }
                                        )
                                    } else {
                                        String::new()
                                    };
                                    t(
                                        c,
                                        cx,
                                        &format!(
                                            "+{} energia · {}{}",
                                            item_edible_energy(r.item),
                                            r.note,
                                            minutes
                                        ),
                                        12.0,
                                        INK,
                                        false,
                                    );
                                    btn(
                                        c,
                                        cx,
                                        "Preparar prato",
                                        Action::Cook(i),
                                        BtnKind::Primary,
                                        ready,
                                    );
                                }
                            });
                    }
                });
            t(b, cx, "Use o prato na barra de itens para comer. Um bônus substitui o anterior e termina ao dormir.", 12.0, INK_SOFT, false);
        },
    );
}

// ---------------------------------------------------------------------------------------------
// Painéis do jogador

/// Mochila com quatro abas: inventário (com troca de espaços), rebanho, plantações e peixes.
///
/// Na aba de itens cada espaço é um botão `InvCell`: o primeiro clique escolhe a origem
/// (`MenuState::swap_source`, destacada), o segundo troca. Os 10 primeiros espaços são a hotbar
/// (fundo `Secondary`); os demais usam o estilo `Tab`.
fn bag_panel(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    window(
        p,
        cx,
        "Mochila, animais, plantações e pesca",
        900.0,
        Some(Action::CloseAll),
        true,
        |b, cx| {
            let g = cx.game;
            let tab = cx.menu.bag_tab;
            b.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
                for (i, label) in [
                    format!("Mochila ({INV_SIZE})"),
                    format!("Rebanho ({})", g.animals.len()),
                    "12 plantações".to_string(),
                    format!("{FISH_COUNT} peixes"),
                ]
                .iter()
                .enumerate()
                {
                    btn(
                        r,
                        cx,
                        label,
                        Action::BagTab(i as u8),
                        if tab == i as u8 {
                            BtnKind::TabActive
                        } else {
                            BtnKind::Tab
                        },
                        true,
                    );
                }
            });
            match tab {
                0 => {
                    let hint = match cx.menu.swap_source {
                    Some(s) if g.inv[s].item != 0 => format!("Selecionado: {} — clique em outro espaço para trocar (ou no mesmo para cancelar).", item_name(g.inv[s].item)),
                    _ => "Clique em um item e depois em outro espaço para trocar. Os 10 primeiros espaços formam a barra rápida (1–0).".to_string(),
                };
                    t(b, cx, &hint, 13.0, INK_SOFT, false);
                    b.spawn((wrap_row(6.0), Pickable::IGNORE))
                        .with_children(|grid| {
                            for i in 0..INV_SIZE {
                                let s = g.inv[i];
                                let has = s.item != 0 && s.count > 0;
                                let icon = has.then(|| cx.item(s.item));
                                let selected = cx.menu.swap_source == Some(i);
                                let kind = if selected {
                                    BtnKind::TabActive
                                } else if i < HOTBAR_SIZE {
                                    BtnKind::Secondary
                                } else {
                                    BtnKind::Tab
                                };
                                // O botão nasce com o `Node` padrão de `button_with`; `insert` troca o
                                // `Node` inteiro (cada tipo de componente aparece uma vez por entidade) por
                                // uma célula 92×70 em coluna.
                                let cell = button_with(
                                    grid,
                                    cx.fonts,
                                    "",
                                    None,
                                    Action::InvCell(i),
                                    kind,
                                    true,
                                    LAYER_OVERLAY,
                                    12.0,
                                );
                                grid.commands().entity(cell).insert(Node {
                                    width: Val::Px(92.0),
                                    height: Val::Px(70.0),
                                    flex_direction: FlexDirection::Column,
                                    align_items: AlignItems::Center,
                                    justify_content: JustifyContent::Center,
                                    border: UiRect::all(Val::Px(2.0)),
                                    border_radius: BorderRadius::all(Val::Px(9.0)),
                                    ..Default::default()
                                });
                                // `&UiFonts` é `Copy`: cópia da referência para a closure abaixo.
                                let fonts = cx.fonts;
                                grid.commands().entity(cell).with_children(|c| {
                                    if let Some(ic) = icon {
                                        image(c, ic, 34.0);
                                        c.spawn((
                                            Text::new(clean(item_name(s.item))),
                                            fonts.font(10.0, true),
                                            TextColor(INK),
                                            TextLayout::new(
                                                Justify::Center,
                                                LineBreak::WordBoundary,
                                            ),
                                            Pickable::IGNORE,
                                        ));
                                    }
                                    if i < HOTBAR_SIZE {
                                        c.spawn((
                                            Text::new(if i == 9 {
                                                "0".to_string()
                                            } else {
                                                (i + 1).to_string()
                                            }),
                                            fonts.font(11.0, true),
                                            TextColor(INK_SOFT),
                                            Node {
                                                position_type: PositionType::Absolute,
                                                left: Val::Px(5.0),
                                                top: Val::Px(2.0),
                                                ..Default::default()
                                            },
                                            Pickable::IGNORE,
                                        ));
                                    }
                                    // Mesma regra do HUD: ferramentas (id < 10) não mostram "1".
                                    if has && (s.count > 1 || s.item >= 10) {
                                        c.spawn((
                                            Text::new(s.count.to_string()),
                                            fonts.font(12.0, true),
                                            TextColor(INK),
                                            Node {
                                                position_type: PositionType::Absolute,
                                                right: Val::Px(6.0),
                                                top: Val::Px(2.0),
                                                ..Default::default()
                                            },
                                            Pickable::IGNORE,
                                        ));
                                    }
                                });
                            }
                        });
                }
                // 1: rebanho.
                1 => {
                    t(b, cx, &format!("Ração disponível nos cochos do pasto: {} porções. Use a ordenhadeira nas vacas, a tosquiadeira nas ovelhas e recolha os ovos das galinhas!", g.trough_feed), 13.0, INK_SOFT, false);
                    if g.animals.is_empty() {
                        t(
                            b,
                            cx,
                            "Você ainda não tem animais. Visite o Rancho do Barley na vila!",
                            14.0,
                            INK_SOFT,
                            true,
                        );
                    }
                    b.spawn((wrap_row(10.0), Pickable::IGNORE))
                        .with_children(|grid| {
                            for a in &g.animals {
                                let icon_item = match a.kind {
                                    AnimalKind::Chicken => 50,
                                    AnimalKind::Cow => 52,
                                    AnimalKind::Sheep => 54,
                                };
                                let icon = cx.item(icon_item);
                                // 100 pontos de afeto = 1 coração; animais vão até 5.
                                let hearts_n = (a.affection / 100).min(5);
                                grid.spawn((card(Val::Px(268.0)), Pickable::IGNORE))
                                    .with_children(|c| {
                                        c.spawn((row(8.0), Pickable::IGNORE)).with_children(|r| {
                                            image(r, icon, 28.0);
                                            t(
                                                r,
                                                cx,
                                                &format!("{} ({})", a.name, a.kind.name()),
                                                15.0,
                                                INK,
                                                true,
                                            );
                                        });
                                        c.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
                                            hearts(r, cx.icons, hearts_n, 5, 14.0);
                                            t(
                                                r,
                                                cx,
                                                &format!("({hearts_n}/5) · {}", a.map.name()),
                                                12.0,
                                                INK_SOFT,
                                                false,
                                            );
                                        });
                                        t(
                                            c,
                                            cx,
                                            &format!(
                                                "{} · {}",
                                                if a.fed_today {
                                                    "Alimentado(a) hoje"
                                                } else {
                                                    "Precisa de feno"
                                                },
                                                if a.product_ready {
                                                    "produto pronto!"
                                                } else {
                                                    "descansando"
                                                }
                                            ),
                                            12.0,
                                            if a.fed_today { GOOD } else { BAD },
                                            true,
                                        );
                                    });
                            }
                        });
                }
                // 2: catálogo das plantações (só informativo).
                2 => {
                    b.spawn((wrap_row(10.0), Pickable::IGNORE))
                        .with_children(|grid| {
                            for (i, c) in CROPS.iter().enumerate() {
                                let regrow = if c.regrow_days > 0 {
                                    format!("rebrota a cada {}d", c.regrow_days)
                                } else {
                                    "colheita única".to_string()
                                };
                                shop_card(
                                    grid,
                                    cx,
                                    ITEM_CROP_BASE + i as u16,
                                    c.name,
                                    &format!(
                                        "Semente {}g · venda {}g · {} dias · {}",
                                        c.seed_price, c.sell_price, c.days_to_grow, regrow
                                    ),
                                    Some((
                                        format!("Melhor estação: {}", c.best_season.name())
                                            .as_str(),
                                        c.best_season == cx.game.season,
                                    )),
                                    vec![],
                                );
                            }
                        });
                }
                // 3: catálogo dos peixes, com quantos de cada já foram pescados.
                _ => {
                    t(b, cx, "Use a vara de pesca no lago da fazenda, no rio da Vila Mineral ou na fonte da praça!", 13.0, INK_SOFT, false);
                    b.spawn((wrap_row(10.0), Pickable::IGNORE))
                        .with_children(|grid| {
                            for (i, f) in FISHES.iter().enumerate() {
                                let caught = cx.game.fish_caught[i];
                                shop_card(
                                    grid,
                                    cx,
                                    ITEM_FISH_BASE + i as u16,
                                    f.name,
                                    &format!(
                                        "Venda {}g · +{} energia · {}",
                                        f.sell_price, f.energy, f.habitat
                                    ),
                                    Some((format!("Pescados: {caught}").as_str(), caught > 0)),
                                    vec![],
                                );
                            }
                        });
                }
            }
        },
    );
}

/// Árvore de habilidades: abas por habilidade com barra de XP, nós da trilha e a oficina.
///
/// Cada aba é um `button_with` vazio cujo `Node` é trocado por uma coluna (nome, barra, XP).
/// Os nós mostram por que estão bloqueados (nível, pré-requisito, ponto) e só habilitam
/// "Aprender" quando `Game::unlock_node` aceitaria. Na aba de Cultivo aparece a oficina
/// (`RECIPES`) e na de Culinária uma dica sobre receitas.
fn skills_panel(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    window(
        p,
        cx,
        "Árvore de habilidades",
        940.0,
        Some(Action::CloseAll),
        false,
        |b, cx| {
            let g = cx.game;
            let tab = cx.menu.skill_tab as usize;
            b.spawn((row(10.0), Pickable::IGNORE)).with_children(|r| {
                image(r, cx.icons.glyph(Glyph::Star), 22.0);
                t(
                    r,
                    cx,
                    &format!(
                        "{} {} {}",
                        g.skill_points,
                        if g.skill_points == 1 {
                            "ponto"
                        } else {
                            "pontos"
                        },
                        if g.skill_points == 1 {
                            "disponível"
                        } else {
                            "disponíveis"
                        }
                    ),
                    16.0,
                    INK,
                    true,
                );
                t(
                    r,
                    cx,
                    "Cada nível conquistado concede 1 ponto de habilidade.",
                    12.0,
                    INK_SOFT,
                    false,
                );
            });
            b.spawn((wrap_row(8.0), Pickable::IGNORE))
                .with_children(|r| {
                    for i in 0..SKILL_COUNT {
                        let level = g.skill_level(i);
                        // XP acumulado para chegar ao nível atual e ao próximo (`25 · (n − 1) · n`, até o
                        // nível 10).
                        let start = xp_for_level(level);
                        let next = xp_for_level((level + 1).min(10));
                        // Progresso dentro do nível, em %:
                        // (xp − xp do nível) / (xp do próximo − xp do nível).
                        let pct = if level >= 10 {
                            100.0
                        } else {
                            ((g.skill_xp[i].saturating_sub(start)) as f32
                                / (next - start).max(1) as f32
                                * 100.0)
                                .clamp(0.0, 100.0)
                        };
                        let kind = if tab == i {
                            BtnKind::TabActive
                        } else {
                            BtnKind::Tab
                        };
                        let e = button_with(
                            r,
                            cx.fonts,
                            "",
                            None,
                            Action::SkillTab(i as u8),
                            kind,
                            true,
                            LAYER_OVERLAY,
                            13.0,
                        );
                        let fonts = cx.fonts;
                        r.commands().entity(e).insert(Node {
                            width: Val::Px(200.0),
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Stretch,
                            row_gap: Val::Px(4.0),
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                            border: UiRect::all(Val::Px(2.0)),
                            border_radius: BorderRadius::all(Val::Px(9.0)),
                            ..Default::default()
                        });
                        let xp_text = if level >= 10 {
                            "Nível máximo".to_string()
                        } else {
                            format!("{} / {} XP", g.skill_xp[i], next)
                        };
                        r.commands().entity(e).with_children(|c| {
                            c.spawn((
                                Text::new(format!("{} · Nv. {}", SKILL_NAMES[i], level)),
                                fonts.font(14.0, true),
                                TextColor(INK),
                                Pickable::IGNORE,
                            ));
                            c.spawn((
                                Node {
                                    height: Val::Px(8.0),
                                    border_radius: BorderRadius::all(Val::Px(4.0)),
                                    overflow: Overflow::clip(),
                                    ..Default::default()
                                },
                                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.15)),
                                Pickable::IGNORE,
                            ))
                            .with_children(|bar| {
                                bar.spawn((
                                    Node {
                                        width: Val::Percent(pct),
                                        height: Val::Percent(100.0),
                                        ..Default::default()
                                    },
                                    BackgroundColor(Color::srgb(0.40, 0.70, 0.32)),
                                    Pickable::IGNORE,
                                ));
                            });
                            c.spawn((
                                Text::new(xp_text),
                                fonts.font(11.0, false),
                                TextColor(INK_SOFT),
                                Pickable::IGNORE,
                            ));
                        });
                    }
                });
            // Nós da trilha da aba atual, do nível exigido mais baixo ao mais alto.
            let mut nodes: Vec<usize> = (0..NODES.len())
                .filter(|&n| NODES[n].skill == tab)
                .collect();
            nodes.sort_by_key(|&n| NODES[n].level);
            if nodes.is_empty() {
                t(
                    b,
                    cx,
                    "Nenhuma habilidade nesta trilha ainda.",
                    13.0,
                    INK_SOFT,
                    false,
                );
            }
            b.spawn((wrap_row(10.0), Pickable::IGNORE))
                .with_children(|grid| {
                    for n in nodes {
                        let node = &NODES[n];
                        let level = g.skill_level(node.skill);
                        let prereq_ok = node.prerequisite.is_none_or(|p| g.has_node(p));
                        let unlocked = g.has_node(n);
                        // Prévia da regra de `Game::unlock_node` (que revalida tudo ao clicar).
                        let eligible =
                            !unlocked && g.skill_points > 0 && level >= node.level && prereq_ok;
                        let reason = if unlocked {
                            "Aprendida".to_string()
                        } else if level < node.level {
                            format!("Requer nível {}", node.level)
                        } else if !prereq_ok {
                            format!("Requer {}", NODES[node.prerequisite.unwrap_or(0)].name)
                        } else if g.skill_points == 0 {
                            "Falta 1 ponto".to_string()
                        } else {
                            "Aprender (1 ponto)".to_string()
                        };
                        // Estágio só decorativo, pelo nível exigido.
                        let stage = match node.level {
                            0..=2 => "I · Fundamentos",
                            3..=4 => "II · Especialização",
                            _ => "III · Mestria",
                        };
                        grid.spawn((card(Val::Px(282.0)), Pickable::IGNORE))
                            .with_children(|c| {
                                c.spawn((row(8.0), Pickable::IGNORE)).with_children(|r| {
                                    image(
                                        r,
                                        cx.icons.glyph(if unlocked {
                                            Glyph::Check
                                        } else if eligible {
                                            Glyph::Star
                                        } else {
                                            Glyph::Lock
                                        }),
                                        22.0,
                                    );
                                    r.spawn((col(1.0), Pickable::IGNORE)).with_children(|m| {
                                        t(
                                            m,
                                            cx,
                                            &format!(
                                                "{} · {} · Nível {}",
                                                stage, SKILL_NAMES[node.skill], node.level
                                            ),
                                            11.0,
                                            INK_SOFT,
                                            true,
                                        );
                                        t(m, cx, node.name, 15.0, INK, true);
                                    });
                                });
                                t(c, cx, node.description, 13.0, INK_SOFT, false);
                                btn(
                                    c,
                                    cx,
                                    &reason,
                                    Action::UnlockNode(n),
                                    if unlocked {
                                        BtnKind::Tab
                                    } else {
                                        BtnKind::Primary
                                    },
                                    eligible,
                                );
                            });
                    }
                });
            // 2 = `SKILL_COOKING`: receitas vêm dos moradores.
            if tab == 2 {
                t(b, cx, "Converse com moradores para aprender receitas. Veja o caderno de receitas com C.", 13.0, INK_SOFT, false);
            }
            // 0 = `SKILL_FARMING`: a oficina de fabricação fica nesta aba.
            if tab == 0 {
                section(b, cx, "Oficina da Fazenda", "Fabrique, equipe pela mochila e coloque na grama. Use a picareta para recolher.");
                b.spawn((wrap_row(10.0), Pickable::IGNORE))
                    .with_children(|grid| {
                        for (i, r) in RECIPES.iter().enumerate() {
                            let unlocked = g.has_node(r.node);
                            let costs: Vec<(u16, u16, u32)> = r
                                .costs
                                .iter()
                                .filter(|(it, _)| *it != 0)
                                .map(|&(it, q)| (it, q, g.item_count(it)))
                                .collect();
                            let affordable = costs.iter().all(|(_, q, have)| *have >= *q as u32);
                            let meta = costs
                                .iter()
                                .map(|(it, q, have)| format!("{}: {}/{}", item_name(*it), have, q))
                                .collect::<Vec<_>>()
                                .join(" · ");
                            let label = if !unlocked {
                                "Requer habilidade"
                            } else if affordable {
                                "Fabricar"
                            } else {
                                "Materiais insuficientes"
                            };
                            shop_card(
                                grid,
                                cx,
                                r.item,
                                r.name,
                                &meta,
                                None,
                                vec![(label.to_string(), Action::Craft(i), unlocked && affordable)],
                            );
                        }
                    });
            }
        },
    );
}

/// Ateliê de decoração: peças de jardim e de interior à venda e a reforma da casa (nível e
/// cor do telhado).
fn decor_panel(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    window(
        p,
        cx,
        "Ateliê de decoração",
        900.0,
        Some(Action::CloseAll),
        true,
        |b, cx| {
            let g = cx.game;
            t(b, cx, "Dê seu estilo ao Vale Verde: compre peças, equipe pela mochila (I) e clique em um espaço livre perto de você. Recolha com a picareta.", 13.0, INK_SOFT, false);
            for (title, note, items) in [
                (
                    "Jardim e caminhos",
                    "Coloque na grama da fazenda",
                    [120u16, 121].as_slice(),
                ),
                (
                    "Interior da casa",
                    "Coloque no piso livre",
                    [122u16, 123, 124, 125].as_slice(),
                ),
            ] {
                section(b, cx, title, note);
                b.spawn((wrap_row(10.0), Pickable::IGNORE))
                    .with_children(|grid| {
                        for &item in items {
                            // `(preço, peças por compra)` vêm do núcleo; item sem oferta é pulado.
                            let Some((price, count)) = decor_offer(item) else {
                                continue;
                            };
                            let meta = if count > 1 {
                                format!(
                                    "{count} peças · {price}g · na mochila: {}",
                                    g.item_count(item)
                                )
                            } else {
                                format!("{price}g · na mochila: {}", g.item_count(item))
                            };
                            shop_card(
                                grid,
                                cx,
                                item,
                                item_name(item),
                                &meta,
                                None,
                                vec![("Comprar".into(), Action::BuyDecor(item), g.gold >= price)],
                            );
                        }
                    });
            }
            section(
                b,
                cx,
                "Reforma da casa",
                "Melhore a fachada e escolha a cor do telhado",
            );
            b.spawn((card(Val::Percent(100.0)), Pickable::IGNORE))
                .with_children(|c| {
                    let lvl = g.house_level.min(2) as usize;
                    let desc = [
                        "Casa clássica",
                        "Varanda e floreiras",
                        "Janelas de sótão e acabamento especial",
                    ][lvl];
                    t(
                        c,
                        cx,
                        &format!("Nível {} de 3 · {}", lvl + 1, desc),
                        15.0,
                        INK,
                        true,
                    );
                    // Preço da próxima reforma pelo nível atual (0 → 300g, 1 → 800g; 2 = casa completa),
                    // repetido de `Game::upgrade_house` para exibir.
                    match [300u32, 800].get(lvl) {
                        Some(&price) => btn(
                            c,
                            cx,
                            &format!("Reformar ({price}g)"),
                            Action::UpgradeHouse,
                            BtnKind::Primary,
                            g.gold >= price,
                        ),
                        None => {
                            badge(
                                c,
                                cx,
                                "Casa completa!",
                                Color::srgb(0.99, 0.93, 0.62),
                                Color::srgb(0.52, 0.34, 0.02),
                            );
                        }
                    }
                    c.spawn((row(8.0), Pickable::IGNORE)).with_children(|r| {
                        t(r, cx, "Telhado:", 14.0, INK, true);
                        for (i, name) in ["Terracota", "Azul", "Rosa"].iter().enumerate() {
                            btn(
                                r,
                                cx,
                                name,
                                Action::HouseStyle(i as u8),
                                if g.house_style as usize == i {
                                    BtnKind::TabActive
                                } else {
                                    BtnKind::Tab
                                },
                                true,
                            );
                        }
                    });
                });
        },
    );
}

/// Diário de moradores: pretendentes (corações, estado, presentes favoritos) e comerciantes.
///
/// Para cada morador mostra retrato, onde ele está agora (`npc.map`) e a biografia de `NPCS`.
fn residents_panel(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    window(
        p,
        cx,
        "Diário de moradores e romances · Vila Mineral",
        900.0,
        Some(Action::CloseAll),
        false,
        |b, cx| {
            let g = cx.game;
            t(b, cx, "Converse todos os dias e entregue presentes favoritos! Aos 2, 4, 6 e 8 corações acontecem eventos especiais. Com 6 corações entregue o Buquê para namorar e com 8 a Pena Azul para casar!", 13.0, INK_SOFT, false);
            for (title, romance) in [
                ("Pretendentes de romance", true),
                ("Comerciantes da Vila Mineral", false),
            ] {
                section(b, cx, title, "");
                b.spawn((col(8.0), Pickable::IGNORE)).with_children(|list| {
                    for (i, def) in NPCS
                        .iter()
                        .enumerate()
                        .filter(|(_, d)| d.romanceable == romance)
                    {
                        let n = &g.npcs[i];
                        let hearts_n = n.points / 100;
                        // Retrato apaixonado (humor 2) com o mesmo limiar do diálogo.
                        let love = romance && hearts_n >= PORTRAIT_LOVE_HEARTS;
                        let portrait = cx.portrait(i, if love { 2 } else { 1 });
                        list.spawn((card(Val::Percent(100.0)), Pickable::IGNORE))
                            .with_children(|c| {
                                c.spawn((
                                    Node {
                                        flex_direction: FlexDirection::Row,
                                        column_gap: Val::Px(12.0),
                                        ..Default::default()
                                    },
                                    Pickable::IGNORE,
                                ))
                                .with_children(|r| {
                                    image(r, portrait, 64.0);
                                    r.spawn((
                                        Node {
                                            flex_direction: FlexDirection::Column,
                                            row_gap: Val::Px(3.0),
                                            flex_shrink: 1.0,
                                            ..Default::default()
                                        },
                                        Pickable::IGNORE,
                                    ))
                                    .with_children(|m| {
                                        m.spawn((row(8.0), Pickable::IGNORE)).with_children(|h| {
                                            t(h, cx, def.name, 15.0, INK, true);
                                            if romance {
                                                badge(
                                                    h,
                                                    cx,
                                                    status_name(n.status),
                                                    Color::srgb(0.99, 0.88, 0.92),
                                                    Color::srgb(0.62, 0.20, 0.36),
                                                );
                                            } else {
                                                t(h, cx, def.role, 12.0, INK_SOFT, true);
                                            }
                                        });
                                        if romance {
                                            hearts(m, cx.icons, hearts_n, 10, 14.0);
                                            t(
                                                m,
                                                cx,
                                                &format!(
                                                    "Agora em: {} · Coração: {}",
                                                    n.map.name(),
                                                    heart_color_name(hearts_n)
                                                ),
                                                12.0,
                                                INK_SOFT,
                                                false,
                                            );
                                            t(
                                                m,
                                                cx,
                                                &format!("Ama: {}", def.loves_hint),
                                                12.0,
                                                INK_SOFT,
                                                false,
                                            );
                                        } else {
                                            t(
                                                m,
                                                cx,
                                                &format!("Agora em: {}", n.map.name()),
                                                12.0,
                                                INK_SOFT,
                                                false,
                                            );
                                        }
                                        t(m, cx, def.bio, 12.0, INK, false);
                                    });
                                });
                            });
                    }
                });
            }
        },
    );
}

/// Região na faixa do atlas (0 fazenda, 1 vila, 2 montanha) e posição dentro dela (0 a 1).
///
/// Em mapas abertos a posição vem do jogador: `px / 16` (pixels da simulação → tiles) dividido
/// pela largura do mapa em tiles, limitado a 5–95% (x) e 8–92% (y) para o alfinete não sair da
/// região. Interiores têm um ponto fixo sobre o prédio desenhado na faixa.
fn atlas_spot(g: &Game) -> (usize, f32, f32) {
    let (w, h) = g.map_dims(g.map);
    let fx = (g.px / 16.0 / w as f32).clamp(0.05, 0.95);
    let fy = (g.py / 16.0 / h as f32).clamp(0.08, 0.92);
    match g.map {
        MapId::Farm => (0, fx, fy),
        MapId::Farmhouse => (0, 0.2, 0.25),
        MapId::Barn => (0, 0.78, 0.25),
        MapId::Coop => (0, 0.62, 0.22),
        MapId::Town => (1, fx, fy),
        MapId::GeneralStore => (1, 0.22, 0.2),
        MapId::RanchShop => (1, 0.22, 0.75),
        MapId::Blacksmith => (1, 0.66, 0.2),
        MapId::Tavern => (1, 0.66, 0.75),
        MapId::Mountain => (2, fx, fy),
        MapId::Mine => (2, 0.9, 0.45),
    }
}

/// Atlas: faixa com as três regiões desenhadas (prédios, lago, rio), alfinete "VOCÊ", cartões
/// das regiões e o atalho "Dormir agora".
#[allow(clippy::type_complexity)]
fn atlas_panel(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    window(
        p,
        cx,
        "Atlas do Vale Verde",
        960.0,
        Some(Action::CloseAll),
        false,
        |b, cx| {
            let g = cx.game;
            let (region, fx, fy) = atlas_spot(g);
            t(
                b,
                cx,
                "UM VALE INTEIRO PARA EXPLORAR · OESTE → LESTE",
                12.0,
                INK_SOFT,
                true,
            );
            b.spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    height: Val::Px(230.0),
                    column_gap: Val::Px(0.0),
                    border_radius: BorderRadius::all(Val::Px(14.0)),
                    overflow: Overflow::clip(),
                    ..Default::default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|strip| {
                // Por região: nome, cor de fundo e retângulos `(x, y, largura, altura, cor)` em
                // frações da região (0 a 1), desenhados como nós absolutos em porcentagem.
                let regions: [(&str, Color, &[(f32, f32, f32, f32, Color)]); 3] = [
                    (
                        "Fazenda Vale Verde",
                        Color::srgb(0.55, 0.78, 0.40),
                        &[
                            (0.12, 0.14, 0.22, 0.24, Color::srgb(0.86, 0.46, 0.30)),
                            (0.40, 0.45, 0.38, 0.30, Color::srgb(0.52, 0.38, 0.22)),
                            (0.70, 0.12, 0.20, 0.22, Color::srgb(0.70, 0.22, 0.20)),
                            (0.14, 0.70, 0.24, 0.20, Color::srgb(0.36, 0.64, 0.90)),
                        ],
                    ),
                    (
                        "Vila Mineral",
                        Color::srgb(0.86, 0.80, 0.62),
                        &[
                            (0.10, 0.10, 0.22, 0.20, Color::srgb(0.30, 0.62, 0.62)),
                            (0.10, 0.70, 0.22, 0.20, Color::srgb(0.70, 0.26, 0.22)),
                            (0.56, 0.10, 0.22, 0.20, Color::srgb(0.48, 0.46, 0.48)),
                            (0.56, 0.70, 0.22, 0.20, Color::srgb(0.62, 0.40, 0.22)),
                            (0.38, 0.42, 0.12, 0.14, Color::srgb(0.70, 0.86, 0.96)),
                            (0.84, 0.0, 0.08, 1.0, Color::srgb(0.36, 0.64, 0.90)),
                        ],
                    ),
                    (
                        "Montanha da Mina",
                        Color::srgb(0.62, 0.66, 0.56),
                        &[
                            (0.70, 0.08, 0.30, 0.50, Color::srgb(0.48, 0.45, 0.42)),
                            (0.82, 0.40, 0.10, 0.12, Color::srgb(0.12, 0.10, 0.10)),
                            (0.06, 0.70, 0.16, 0.16, Color::srgb(0.36, 0.64, 0.90)),
                        ],
                    ),
                ];
                for (ri, (name, base, shapes)) in regions.iter().enumerate() {
                    strip
                        .spawn((
                            Node {
                                flex_grow: 1.0,
                                flex_basis: Val::Px(0.0),
                                height: Val::Percent(100.0),
                                ..Default::default()
                            },
                            BackgroundColor(*base),
                            Pickable::IGNORE,
                        ))
                        .with_children(|r| {
                            // Estrada que atravessa o vale.
                            r.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(0.0),
                                    right: Val::Px(0.0),
                                    top: Val::Percent(46.0),
                                    height: Val::Px(10.0),
                                    ..Default::default()
                                },
                                BackgroundColor(Color::srgb(0.80, 0.66, 0.44)),
                                Pickable::IGNORE,
                            ));
                            for &(x, y, w, h, c) in shapes.iter() {
                                r.spawn((
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: Val::Percent(x * 100.0),
                                        top: Val::Percent(y * 100.0),
                                        width: Val::Percent(w * 100.0),
                                        height: Val::Percent(h * 100.0),
                                        border_radius: BorderRadius::all(Val::Px(5.0)),
                                        ..Default::default()
                                    },
                                    BackgroundColor(c),
                                    Pickable::IGNORE,
                                ));
                            }
                            r.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(8.0),
                                    bottom: Val::Px(6.0),
                                    padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                                    border_radius: BorderRadius::all(Val::Px(6.0)),
                                    ..Default::default()
                                },
                                BackgroundColor(Color::srgba(1.0, 0.98, 0.92, 0.85)),
                                Pickable::IGNORE,
                            ))
                            .with_children(|l| t(l, cx, name, 13.0, INK, true));
                            // Marcador: a margem negativa (−14, −30 px) põe a ponta do alfinete de
                            // 28 px no ponto.
                            if ri == region {
                                r.spawn((
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: Val::Percent(fx * 100.0),
                                        top: Val::Percent(fy * 100.0),
                                        margin: UiRect {
                                            left: Val::Px(-14.0),
                                            top: Val::Px(-30.0),
                                            ..Default::default()
                                        },
                                        flex_direction: FlexDirection::Column,
                                        align_items: AlignItems::Center,
                                        ..Default::default()
                                    },
                                    Pickable::IGNORE,
                                ))
                                .with_children(|m| {
                                    image(m, cx.icons.glyph(Glyph::Pin), 28.0);
                                    m.spawn((
                                        Node {
                                            padding: UiRect::axes(Val::Px(5.0), Val::Px(1.0)),
                                            border_radius: BorderRadius::all(Val::Px(5.0)),
                                            ..Default::default()
                                        },
                                        BackgroundColor(Color::srgb(0.88, 0.32, 0.24)),
                                        Pickable::IGNORE,
                                    ))
                                    .with_children(|l| t(l, cx, "VOCÊ", 11.0, Color::WHITE, true));
                                });
                            }
                        });
                }
            });
            b.spawn((row(10.0), Pickable::IGNORE)).with_children(|r| {
                image(r, cx.icons.glyph(Glyph::Pin), 22.0);
                t(
                    r,
                    cx,
                    &format!("VOCÊ ESTÁ AQUI: {}", g.map.name()),
                    15.0,
                    INK,
                    true,
                );
                if g.map == MapId::Mine {
                    badge(
                        r,
                        cx,
                        &format!("ANDAR {} / 100", g.mine_floor),
                        Color::srgb(0.86, 0.90, 1.0),
                        Color::srgb(0.20, 0.26, 0.52),
                    );
                }
            });
            b.spawn((wrap_row(10.0), Pickable::IGNORE))
                .with_children(|w| {
                    for (ri, (name, desc, dirs)) in [
                        (
                            "Fazenda Vale Verde",
                            "Casa, plantações, pasto, poço e lago.",
                            "Saída para a vila →",
                        ),
                        (
                            "Vila Mineral",
                            "Armazém, rancho, ferraria, pousada e praça.",
                            "← Fazenda · Montanha →",
                        ),
                        (
                            "Montanha da Mina",
                            "Trilha, nascente e entrada da caverna.",
                            "← Vila · mina no fim da trilha",
                        ),
                    ]
                    .iter()
                    .enumerate()
                    {
                        w.spawn((card(Val::Px(280.0)), Pickable::IGNORE))
                            .with_children(|c| {
                                t(
                                    c,
                                    cx,
                                    name,
                                    15.0,
                                    if ri == region { GOOD } else { INK },
                                    true,
                                );
                                t(c, cx, desc, 12.0, INK_SOFT, false);
                                t(c, cx, dirs, 12.0, INK_SOFT, true);
                            });
                    }
                });
            b.spawn((row(10.0), Pickable::IGNORE)).with_children(|r| {
            t(r, cx, "O marcador mostra onde você está. Em interiores, aparece sobre o prédio correspondente.", 12.0, INK_SOFT, false);
            btn(r, cx, "Dormir agora", Action::SleepNow, BtnKind::Secondary, true);
        });
        },
    );
}

/// Paradas do elevador para um save: a entrada (andar 1) e cada quinto andar já alcançado.
///
/// `deepest` é o andar mais fundo alcançado (`Game::mine_deepest`), limitado a `MINE_FLOORS`.
/// Ex.: `deepest = 12` → `[1, 5, 10]`. Repete a regra de `Game::travel_mine`; o teste
/// `lift_panel_offers_exactly_the_floors_the_core_accepts` (em `scene/mine.rs`) garante que as
/// duas concordam.
pub fn lift_floors(deepest: u16) -> Vec<u16> {
    let mut floors = vec![1u16];
    floors.extend((5..=deepest.min(fazendinha_wasm::mine::MINE_FLOORS)).step_by(5));
    floors
}

/// Painel da mina: profundidade, dicas e os botões do elevador (só na Montanha ou na mina).
fn mine_panel(p: &mut ChildSpawnerCommands, cx: &mut Cx) {
    window(
        p,
        cx,
        "Mina do Vale · 100 andares",
        820.0,
        Some(Action::CloseAll),
        false,
        |b, cx| {
            let g = cx.game;
            let can_travel = matches!(g.map, MapId::Mine | MapId::Mountain);
            b.spawn((card(Val::Percent(100.0)), Pickable::IGNORE))
                .with_children(|c| {
                    t(
                        c,
                        cx,
                        &format!("Profundidade alcançada: {}/100", g.mine_deepest),
                        16.0,
                        INK,
                        true,
                    );
                    let s = if g.map == MapId::Mine {
                        format!(
                            "Andar atual: {} · {}",
                            g.mine_floor,
                            mine_biome(g.mine_floor)
                        )
                    } else {
                        "Atravesse a vila até a Montanha da Mina e siga a trilha até a caverna."
                            .to_string()
                    };
                    t(c, cx, &s, 13.0, INK_SOFT, false);
                });
            b.spawn((wrap_row(10.0), Pickable::IGNORE)).with_children(|w| {
            for (title, body) in [
                ("1 · Minere", "Equipe a picareta e use Espaço ou clique nas rochas. Minérios, gemas e cristais ficam mais valiosos nas profundezas."),
                ("2 · Revele a escada", "Quebre rochas suficientes para abrir a escada selada e descer ao próximo andar."),
                ("3 · Biomas", "Galerias de Musgo (1–25), Veios de Âmbar (26–50), Abismo Azul (51–75) e Coração da Montanha (76–100)."),
            ] {
                w.spawn((card(Val::Px(240.0)), Pickable::IGNORE)).with_children(|c| {
                    t(c, cx, title, 14.0, INK, true);
                    t(c, cx, body, 12.0, INK_SOFT, false);
                });
            }
        });
            section(
                b,
                cx,
                "Elevador descoberto",
                "Os andares explorados ficam disponíveis neste save.",
            );
            b.spawn((wrap_row(8.0), Pickable::IGNORE))
                .with_children(|w| {
                    for f in lift_floors(g.mine_deepest) {
                        btn(
                            w,
                            cx,
                            &if f == 1 {
                                "Entrada · 1".to_string()
                            } else {
                                format!("Andar {f}")
                            },
                            Action::MineTravel(f),
                            BtnKind::Secondary,
                            can_travel,
                        );
                    }
                });
            if g.map == MapId::Mine {
                btn(
                    b,
                    cx,
                    "Voltar à Montanha da Mina",
                    Action::MineTravel(0),
                    BtnKind::Primary,
                    true,
                );
            }
            if !can_travel {
                t(
                    b,
                    cx,
                    "Vá até a Montanha da Mina para usar o elevador.",
                    13.0,
                    BAD,
                    true,
                );
            }
        },
    );
}

// ---------------------------------------------------------------------------------------------
// Ações

/// Estado do autosave: relógio periódico, pedido avulso e o dia visto por último.
///
/// Pedidos (`request`) chegam fora do ciclo periódico, depois de ações importantes (cozinhar,
/// fabricar, comprar decoração...); `autosave_system` grava no mesmo quadro em que os vê.
#[derive(Resource)]
pub struct Autosave {
    /// Segundos de jogo (só na tela `Playing`) desde o último save.
    pub timer: f32,
    /// Pedido de save fora do ciclo periódico.
    pub request: bool,
    /// `(dia, estação, ano)` visto no quadro anterior; quando muda, é manhã nova e o jogo salva.
    pub last_day: (u32, u8, u32),
    /// Quantos saves foram feitos nesta sessão.
    pub saves: u32,
    /// Falso em execuções automatizadas (captura, benchmark, gravação): o autosave fica desligado.
    pub enabled: bool,
}

impl Default for Autosave {
    /// Autosave ligado, sem pedidos e sem dia registrado (`(0, 0, 0)`).
    fn default() -> Self {
        Self {
            timer: 0.0,
            request: false,
            last_day: (0, 0, 0),
            saves: 0,
            enabled: true,
        }
    }
}

/// Grava o jogo no perfil ativo e zera o relógio do autosave.
///
/// Devolve `Err` com a mensagem para o jogador (pt-BR) se não há perfil ativo ou se a gravação
/// falhou.
fn save_current(store: &mut SaveStore, game: &Game, autosave: &mut Autosave) -> Result<(), String> {
    if store.active().is_none() {
        return Err("Nenhum espaço de save ativo.".into());
    }
    let r = store.save_active(game);
    if r.is_ok() {
        autosave.saves += 1;
        autosave.timer = 0.0;
    }
    r
}

/// Troca o jogo em execução por `game` e entra na tela de jogo.
///
/// `epoch += 1` avisa a cena 3D para se reconstruir do zero (o `Game` inteiro mudou); o relógio
/// é descongelado, o movimento zerado, painel e prompt fechados e o menu volta ao título.
fn begin_play(sim: &mut SimResource, ui: &mut UiState, menu: &mut MenuState, game: Game) {
    sim.game = game;
    sim.epoch += 1;
    sim.clock_frozen = false;
    sim.game.input_mask = 0;
    ui.screen = Screen::Playing;
    ui.panel = None;
    ui.confirm = None;
    menu.page = MenuPage::Title;
    menu.from_pause = false;
    menu.message = None;
    menu.swap_source = None;
}

/// Sistema que aplica, em ordem, todas as ações enfileiradas neste quadro.
///
/// Roda logo depois de `ui_pointer_system` e `menu_keys`, antes da simulação; `drain(..)`
/// esvazia a fila. `MessageWriter<AppExit>` envia a mensagem que fecha o app.
#[allow(clippy::too_many_arguments)]
pub fn apply_actions(
    mut pending: ResMut<PendingActions>,
    mut sim: ResMut<SimResource>,
    mut ui: ResMut<UiState>,
    mut menu: ResMut<MenuState>,
    mut store: ResMut<SaveStore>,
    mut autosave: ResMut<Autosave>,
    mut exit: MessageWriter<AppExit>,
) {
    let actions: Vec<Action> = std::mem::take(&mut pending.0);
    for action in actions {
        apply(
            action,
            &mut sim,
            &mut ui,
            &mut menu,
            &mut store,
            &mut autosave,
            &mut exit,
        );
    }
}

/// Aplica uma ação: muda o estado da UI e dos menus e chama os métodos do `Game` que têm a
/// regra.
///
/// É o único lugar onde um clique vira efeito. Grupos:
///
/// * menus e saves: `SaveStore` (carregar, criar, apagar, exportar, importar) e `begin_play`;
/// * pausa e som: `UiState`;
/// * HUD e painéis: só com o jogo rodando (`in_game`);
/// * regras de jogo: `Game::shop_buy_item`, `unlock_node`, `craft_recipe`, `travel_mine`...;
///   quando a ação muda progresso importante e dá certo, pede autosave.
///
/// Erros viram `MenuState::message` (menus) ou um aviso no jogo (`Game::show_toast`). Recursiva
/// em `Continue` (vira `PlaySlot`) e em `ConfirmYes` (aplica a ação do prompt).
#[allow(clippy::too_many_arguments)]
fn apply(
    action: Action,
    sim: &mut SimResource,
    ui: &mut UiState,
    menu: &mut MenuState,
    store: &mut SaveStore,
    autosave: &mut Autosave,
    exit: &mut MessageWriter<AppExit>,
) {
    // Ações do HUD (painéis, hotbar, pausa) só valem com o jogo rodando.
    let in_game = ui.screen == Screen::Playing;
    match action {
        // Recursão: "Continuar" é "Jogar" no perfil mais recente.
        Action::Continue => match store.latest() {
            Some(p) => apply(Action::PlaySlot(p.id), sim, ui, menu, store, autosave, exit),
            None => menu.message = Some(("Nenhuma fazenda salva ainda.".into(), true)),
        },
        Action::OpenSlots { load } => {
            menu.page = MenuPage::Slots;
            menu.slots_load = load;
            menu.message = None;
        }
        Action::PlaySlot(id) => match store.load(&id) {
            Ok(loaded) => {
                if let Err(e) = store.select(&id) {
                    menu.message = Some((e, true));
                    return;
                }
                // Perfil sem save ainda: começa um `Game` novo e grava logo.
                let fresh = loaded.is_none();
                begin_play(sim, ui, menu, loaded.unwrap_or_else(Game::new));
                if fresh {
                    let _ = save_current(store, &sim.game, autosave);
                }
                let name = store.active().map(|p| p.name.clone()).unwrap_or_default();
                sim.game
                    .show_toast(&format!("Bem-vindo de volta à {name}!"));
            }
            Err(e) => menu.message = Some((e, true)),
        },
        Action::NewInSlot(slot) => {
            menu.page = MenuPage::Create;
            menu.create_slot = slot;
            menu.message = None;
            // Sugere o primeiro nome padrão que nenhum espaço usa (sem diferenciar maiúsculas).
            let taken = |n: &str| {
                store
                    .slots()
                    .iter()
                    .flatten()
                    .any(|s| s.profile.name.to_lowercase() == n.to_lowercase())
            };
            menu.name_input = ["Minha Fazenda", "Sítio Vale Verde", "Recanto Florido"]
                .iter()
                .find(|n| !taken(n))
                .map(|s| s.to_string())
                .unwrap_or_default();
        }
        Action::CreateFarm => match store.create(&menu.name_input, menu.create_slot) {
            Ok(p) => {
                begin_play(sim, ui, menu, Game::new());
                if let Err(e) = save_current(store, &sim.game, autosave) {
                    sim.game.show_toast(&format!("Atenção: {e}"));
                }
                sim.game.show_toast(&format!(
                    "Bem-vindo à {}! Seu progresso é salvo automaticamente.",
                    p.name
                ));
            }
            Err(e) => menu.message = Some((e, true)),
        },
        Action::AskDelete(id) => {
            let name = store
                .profile(&id)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            ui.confirm = Some(Confirm {
                title: format!("Apagar “{name}” e todo o progresso?"),
                body: "Esta ação não pode ser desfeita.".into(),
                yes: "Sim, apagar".into(),
                action: Action::Delete(id),
            });
        }
        Action::Delete(id) => {
            let was_active = store.active().is_some_and(|p| p.id == id);
            match store.remove(&id) {
                Ok(()) => {
                    menu.message = Some((
                        "Fazenda apagada. O espaço está livre para um novo jogo.".into(),
                        false,
                    ));
                    if was_active && ui.screen != Screen::MainMenu {
                        // A partida em andamento perdeu o espaço: volta para a tela de título.
                        ui.screen = Screen::MainMenu;
                        menu.page = MenuPage::Slots;
                        menu.from_pause = false;
                        sim.game = Game::new();
                        sim.epoch += 1;
                    }
                }
                Err(e) => menu.message = Some((e, true)),
            }
        }
        Action::ExportSlot(id) => {
            menu.message = Some(match store.export(&id) {
                Ok(path) => (format!("Save exportado para {path}"), false),
                Err(e) => (e, true),
            });
        }
        Action::ImportSave => {
            // Desktop: todo `.faz` da pasta de importação. Navegador: o seletor de arquivos do
            // sistema; o arquivo escolhido é importado por `import_picked_saves` quando o navegador
            // terminar de lê-lo.
            #[cfg(not(target_arch = "wasm32"))]
            let result = store
                .import_from_dir()
                .map(|n| format!("{n} save(s) importado(s). Escolha a fazenda em Carregar."));
            #[cfg(target_arch = "wasm32")]
            let result = crate::persistence::browser_pick_save_file()
                .map(|()| "Escolha o arquivo .faz na janela do navegador.".to_string());
            menu.message = Some(match result {
                Ok(text) => (text, false),
                Err(e) => (e, true),
            });
        }
        Action::ImportLegacy => {
            menu.message = Some(match store.import_legacy() {
                Ok(n) => (format!("{n} fazenda(s) do jogo 2D importada(s). Os saves originais continuam intactos."), false),
                Err(e) => (e, true),
            });
        }
        Action::BackToTitle => {
            menu.message = None;
            match menu.page {
                MenuPage::Create => menu.page = MenuPage::Slots,
                _ => {
                    menu.page = MenuPage::Title;
                    menu.from_pause = false;
                }
            }
        }
        Action::Quit => {
            if ui.screen != Screen::MainMenu {
                let _ = save_current(store, &sim.game, autosave);
            }
            exit.write(AppExit::Success);
        }
        Action::Resume => {
            ui.screen = Screen::Playing;
            menu.message = None;
        }
        Action::SaveNow => {
            let r = save_current(store, &sim.game, autosave);
            let msg = match &r {
                Ok(()) => ("Fazenda salva.".to_string(), false),
                Err(e) => (format!("Não foi possível salvar: {e}"), true),
            };
            if ui.screen == Screen::Paused {
                menu.message = Some(msg);
            } else {
                sim.game.show_toast(&msg.0);
            }
        }
        Action::PauseLoad => {
            if let Err(e) = save_current(store, &sim.game, autosave) {
                menu.message = Some((
                    format!("Não foi possível salvar antes de trocar: {e}"),
                    true,
                ));
                return;
            }
            ui.screen = Screen::Paused;
            menu.page = MenuPage::Slots;
            menu.slots_load = true;
            menu.from_pause = true;
            menu.message = None;
        }
        Action::ToMenu => {
            if let Err(e) = save_current(store, &sim.game, autosave) {
                menu.message = Some((format!("Não foi possível salvar: {e}"), true));
                return;
            }
            ui.screen = Screen::MainMenu;
            ui.panel = None;
            sim.game.close_modals();
            sim.game.input_mask = 0;
            menu.page = MenuPage::Title;
            menu.from_pause = false;
            menu.message = Some(("Fazenda salva.".into(), false));
        }
        Action::ToggleMute => ui.muted = !ui.muted,
        // Volume em décimos inteiros (evita acumular erro de f32): round(v · 10) + d, entre 0 e 10.
        Action::Volume(d) => {
            ui.volume = ((ui.volume * 10.0).round() + d as f32).clamp(0.0, 10.0) / 10.0
        }
        // `take()` tira o prompt e aplica a ação guardada (recursão).
        Action::ConfirmYes => {
            if let Some(c) = ui.confirm.take() {
                apply(c.action, sim, ui, menu, store, autosave, exit);
            }
        }
        Action::ConfirmNo => ui.confirm = None,
        Action::TogglePanel(p) => {
            if !in_game {
                return;
            }
            // A cozinha pode estar aberta como modal da simulação (fogão) ou como painel.
            let open = ui.panel == Some(p) || (p == Panel::Kitchen && sim.game.kitchen_open);
            sim.game.close_modals();
            ui.panel = if open { None } else { Some(p) };
        }
        Action::SelectSlot(i) => {
            if in_game {
                sim.game.select_slot(i);
            }
        }
        Action::OpenPause => {
            if in_game {
                ui.screen = Screen::Paused;
                ui.panel = None;
                sim.game.input_mask = 0;
                menu.page = MenuPage::Title;
                menu.from_pause = false;
                menu.message = None;
            }
        }
        Action::CloseAll => {
            ui.panel = None;
            sim.game.close_modals();
            menu.swap_source = None;
        }
        Action::DismissMorning => sim.game.close_modals(),
        Action::ShopTab(sell) => menu.shop_sell = sell,
        Action::BuyItem(item, qty) => sim.game.shop_buy_item(item, qty),
        Action::BuyAnimal(kind) => {
            sim.game.shop_buy_animal(kind);
        }
        Action::UpgradeTool(idx) => {
            sim.game.shop_upgrade_tool(idx);
        }
        Action::Sell(slot, all) => sim.game.shop_sell_slot(slot, all),
        Action::Gift(slot) => sim.game.gift_dialogue_npc(slot),
        // Daqui em diante: ações que mudam progresso pedem autosave quando o `Game` diz que deram
        // certo (`true`).
        Action::Cook(i) => {
            if sim.game.cook_recipe(i) {
                autosave.request = true;
            }
        }
        Action::BagTab(tab) => {
            menu.bag_tab = tab;
            menu.swap_source = None;
        }
        // Troca em dois cliques: o primeiro escolhe a origem, o segundo troca (o mesmo cancela).
        Action::InvCell(i) => match menu.swap_source {
            None => {
                if sim.game.inv[i].item != 0 && sim.game.inv[i].count > 0 {
                    menu.swap_source = Some(i);
                }
            }
            Some(src) if src == i => menu.swap_source = None,
            Some(src) => {
                sim.game.swap_slots(src, i);
                // Soltar na hotbar já seleciona o espaço de destino.
                if i < HOTBAR_SIZE {
                    sim.game.select_slot(i);
                }
                menu.swap_source = None;
            }
        },
        Action::SkillTab(tab) => menu.skill_tab = tab,
        Action::UnlockNode(n) => {
            if sim.game.unlock_node(n) {
                autosave.request = true;
            }
        }
        Action::Craft(r) => {
            if sim.game.craft_recipe(r) {
                autosave.request = true;
            }
        }
        Action::BuyDecor(item) => {
            if sim.game.buy_decoration(item) {
                autosave.request = true;
            }
        }
        Action::UpgradeHouse => {
            if sim.game.upgrade_house() {
                autosave.request = true;
            }
        }
        Action::HouseStyle(s) => {
            if sim.game.set_house_style(s) {
                autosave.request = true;
            }
        }
        Action::MineTravel(f) => {
            if sim.game.travel_mine(f) {
                ui.panel = None;
                autosave.request = true;
            }
        }
        Action::SleepNow => {
            ui.panel = None;
            sim.game.sleep_now();
        }
    }
}

/// Teclado dos menus: digitar o nome da fazenda, Enter, e Esc fora do jogo.
///
/// `MessageReader<KeyboardInput>` entrega cada tecla com o texto que ela produz (`ev.text`, já
/// com o layout do teclado), diferente de `ButtonInput<KeyCode>`, que só diz quais teclas
/// físicas estão pressionadas. `clear()` marca as mensagens como lidas por este leitor, para
/// que teclas digitadas fora da tela de criação não apareçam no nome depois. Esc fecha o
/// prompt, volta um nível nos menus ou tira da pausa, e liga `UiState::esc_consumed` para
/// `sim::gameplay_input` não tratar a mesma tecla.
pub fn menu_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut typed: MessageReader<KeyboardInput>,
    mut ui: ResMut<UiState>,
    mut menu: ResMut<MenuState>,
    mut pending: ResMut<PendingActions>,
) {
    // Zerado a cada quadro; ligado quando o Esc é tratado aqui.
    ui.esc_consumed = false;
    if ui.loading.is_some() {
        // Nada a digitar ou fechar no painel de carregamento.
        typed.clear();
        return;
    }
    let esc = keys.just_pressed(KeyCode::Escape);
    if ui.confirm.is_some() {
        typed.clear();
        if esc {
            ui.confirm = None;
            ui.esc_consumed = true;
        }
        return;
    }
    // Digitando o nome: tela de criação no menu principal ou aberta a partir da pausa.
    let creating = ui.screen != Screen::Playing
        && menu.page == MenuPage::Create
        && (ui.screen == Screen::MainMenu || menu.from_pause);
    if creating {
        for ev in typed.read() {
            if ev.state != ButtonState::Pressed {
                continue;
            }
            match ev.key_code {
                KeyCode::Backspace => {
                    menu.name_input.pop();
                }
                KeyCode::Enter | KeyCode::NumpadEnter => pending.0.push(Action::CreateFarm),
                _ => {
                    if let Some(s) = &ev.text {
                        for c in s.chars() {
                            // '|' é o cursor desenhado por `create_screen`; `NAME_MAX` conta
                            // caracteres, não bytes.
                            if !c.is_control()
                                && c != '|'
                                && menu.name_input.chars().count() < NAME_MAX
                            {
                                menu.name_input.push(c);
                            }
                        }
                    }
                }
            }
        }
    } else {
        typed.clear();
    }
    // Esc durante o jogo é de `sim::gameplay_input` (painel > modal > pausa).
    if !esc || ui.screen == Screen::Playing {
        return;
    }
    ui.esc_consumed = true;
    // Esc volta um nível.
    match (ui.screen, menu.page) {
        (_, MenuPage::Create) => {
            menu.page = MenuPage::Slots;
            menu.message = None;
        }
        (Screen::MainMenu, MenuPage::Slots) => {
            menu.page = MenuPage::Title;
            menu.message = None;
        }
        (Screen::Paused, MenuPage::Slots) if menu.from_pause => {
            menu.page = MenuPage::Title;
            menu.from_pause = false;
            menu.message = None;
        }
        (Screen::Paused, _) => {
            ui.screen = Screen::Playing;
            menu.message = None;
        }
        _ => {}
    }
}

/// Navegador: importa os `.faz` que o jogador escolheu (o navegador os lê fora do laço do jogo).
///
/// O seletor de arquivos é assíncrono: `browser_pick_save_file` abre a janela e o conteúdo chega
/// depois, numa fila que `take_picked_saves` esvazia aqui, a cada quadro. Cada arquivo vira um
/// perfil novo (nome tirado do nome do arquivo); o resultado vai para a mensagem do menu.
pub fn import_picked_saves(mut store: ResMut<SaveStore>, mut menu: ResMut<MenuState>) {
    for picked in crate::persistence::take_picked_saves() {
        let imported = picked.and_then(|(file, text)| {
            store.import_text(&crate::persistence::import_name_from_file(&file), &text)
        });
        menu.message = Some(match imported {
            Ok(profile) => (
                format!(
                    "“{}” importada. Escolha a fazenda em Carregar.",
                    profile.name
                ),
                false,
            ),
            Err(e) => (e, true),
        });
    }
}

/// Salva o espaço ativo a cada manhã, a cada 20 s de jogo e depois de ações importantes.
///
/// Só conta e grava com a tela `Playing` (pausa e menus não contam tempo), perfil ativo e
/// autosave ligado. No navegador, além disso, prepara a cada 1 s uma cópia do estado para a
/// página gravar se a aba for escondida ou fechada. `Local<f32>` é um estado privado deste
/// sistema (como uma variável `static` só dele), aqui o tempo desde a última preparação.
/// `Time` é o tempo virtual do jogo, em segundos.
pub fn autosave_system(
    time: Res<Time>,
    ui: Res<UiState>,
    sim: Res<SimResource>,
    mut store: ResMut<SaveStore>,
    mut autosave: ResMut<Autosave>,
    mut stage_timer: Local<f32>,
) {
    let g = &sim.game;
    let day = (g.day, g.season as u8, g.year);
    // Navegador: mantém o estado mais recente preparado para a página gravar quando a aba for
    // escondida ou fechada (o jogo 2D também salva no `pagehide`). No máximo 1 s de jogo fica de
    // fora.
    if cfg!(target_arch = "wasm32") && store.is_persistent() && autosave.enabled {
        let in_farm =
            matches!(ui.screen, Screen::Playing | Screen::Paused) && store.active().is_some();
        *stage_timer += time.delta_secs();
        if !in_farm {
            crate::persistence::discard_staged_exit_save();
        } else if *stage_timer >= 1.0 {
            *stage_timer = 0.0;
            store.stage_exit_save(g);
        }
    }
    if ui.screen != Screen::Playing || store.active().is_none() || !autosave.enabled {
        autosave.last_day = day;
        return;
    }
    autosave.timer += time.delta_secs();
    // `(0, 0, 0)` = nenhum dia registrado ainda: não conta como virada de dia.
    let new_day = autosave.last_day != (0, 0, 0) && autosave.last_day != day;
    autosave.last_day = day;
    if new_day || autosave.request || autosave.timer >= 20.0 {
        autosave.request = false;
        autosave.timer = 0.0;
        if store.save_active(g).is_ok() {
            autosave.saves += 1;
        }
    }
}

/// Desktop: salva quando a janela é fechada durante uma partida (jogando ou na pausa).
///
/// `WindowCloseRequested` é a mensagem do pedido de fechar; `read().count()` também marca as
/// mensagens como lidas.
pub fn save_on_close(
    mut closes: MessageReader<WindowCloseRequested>,
    ui: Res<UiState>,
    sim: Res<SimResource>,
    mut store: ResMut<SaveStore>,
) {
    if closes.read().count() > 0 && ui.screen != Screen::MainMenu && store.active().is_some() {
        let _ = store.save_active(&sim.game);
    }
}

/// Testes da importação de saves escolhidos no navegador (nome do arquivo e laço do jogo).
#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::{import_name_from_file, queue_picked_save};

    /// O nome vem do arquivo: sem pasta, extensão e carimbo de exportação; `-`/`_` viram espaço.
    #[test]
    fn imported_files_are_named_after_the_file_without_the_export_stamp() {
        assert_eq!(
            import_name_from_file("minha-fazenda-1733312345.faz"),
            "minha fazenda"
        );
        assert_eq!(
            import_name_from_file("fazenda_antiga.faz"),
            "fazenda antiga"
        );
        assert_eq!(
            import_name_from_file(r"C:\fakepath\Sítio Ipê.txt"),
            "Sítio Ipê"
        );
        assert_eq!(
            import_name_from_file("2024.faz"),
            "2024",
            "a name made only of digits stays"
        );
        assert_eq!(
            import_name_from_file("fazenda.do.vale.faz"),
            "fazenda.do.vale"
        );
    }

    /// Arquivo escolhido vai para um espaço livre sem ser jogado; inválido só vira mensagem.
    #[test]
    fn a_picked_file_is_imported_into_a_free_slot_by_the_game_loop() {
        let mut app = App::new();
        app.insert_resource(SaveStore::memory())
            .init_resource::<MenuState>()
            .add_systems(Update, import_picked_saves);
        let mut farm = Game::new();
        farm.gold = 4321;
        queue_picked_save(Ok((
            "sitio-do-ipe-1733312345.faz".into(),
            farm.export_save(),
        )));
        app.update();
        let mut store = app.world_mut().resource_mut::<SaveStore>();
        let slot = store
            .slots()
            .into_iter()
            .flatten()
            .find(|s| s.profile.name == "sitio do ipe")
            .expect("imported into a slot");
        assert_eq!(store.load(&slot.profile.id).unwrap().unwrap().gold, 4321);
        assert!(
            store.active().is_none(),
            "importing never starts playing it"
        );
        assert_eq!(
            app.world().resource::<MenuState>().message,
            Some((
                "“sitio do ipe” importada. Escolha a fazenda em Carregar.".into(),
                false
            ))
        );

        // Um arquivo que não é save, ou que o navegador não conseguiu ler, só mostra o motivo.
        queue_picked_save(Ok(("foto.txt".into(), "não é save".into())));
        app.update();
        assert!(app
            .world()
            .resource::<MenuState>()
            .message
            .as_ref()
            .is_some_and(|(_, error)| *error));
        queue_picked_save(Err("Nenhum arquivo escolhido.".into()));
        app.update();
        assert_eq!(
            app.world().resource::<MenuState>().message,
            Some(("Nenhum arquivo escolhido.".into(), true))
        );
        assert_eq!(
            app.world()
                .resource::<SaveStore>()
                .slots()
                .into_iter()
                .flatten()
                .count(),
            1
        );
    }
}
