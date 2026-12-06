//! HUD do jogo: cartão de status (fazenda, mapa, data, clima, hora, ouro, barras de energia e
//! água, habilidades, bônus de comida, progresso da mina), barra de ferramentas com os painéis,
//! hotbar, dica de contexto, aviso (toast), minijogo de pesca e o overlay opcional de tempo de
//! quadro (F3). F2 esconde o HUD para capturas de tela.
//!
//! # Padrão: criar uma vez, atualizar campo a campo
//!
//! Ao contrário das telas de `screens.rs` (reconstruídas quando a assinatura muda), o HUD é
//! criado uma única vez por `spawn_hud` (chamado por `setup_ui` no `Startup`) e depois só tem
//! valores trocados. Cada nó que muda recebe um *componente marcador*: um enum que diz o que o nó
//! representa (`HudText::Gold` = "este texto é o ouro", `HudImg::Slot(3)` = "ícone do 4º espaço").
//! A cada quadro `update_hud` percorre as consultas por marcador, calcula o valor a partir do
//! `Game` e só escreve se mudou (escrever um valor igual ainda marcaria o componente como
//! alterado e faria o Bevy refazer o layout do texto). É como guardar referências a widgets num
//! script da Unity, só que por consulta ECS.
//!
//! # Consultas disjuntas (`With`/`Without`)
//!
//! Um sistema do Bevy não pode ter duas consultas que possam dar `&mut` do mesmo componente na
//! mesma entidade: isso quebraria as regras de empréstimo do Rust, e o Bevy recusa o sistema com
//! um pânico ao inicializá-lo. Quando duas consultas mexem no mesmo tipo (`&mut Visibility`,
//! `&mut Node`), filtros `Without<Marcador>` provam ao Bevy que os conjuntos de entidades não se
//! cruzam. Exemplos: `img_q` usa `Without<HudVis>` e `fill_q` usa `Without<HudText>` em
//! `update_hud`; `update_fishing_widget` separa as cinco peças do minijogo do mesmo jeito.
//!
//! O HUD só lê o `Game` (`Res<SimResource>`); os botões dele empurram `Action`s que
//! `screens::apply_actions` aplica com as regras do núcleo.

use bevy::{ecs::hierarchy::ChildSpawnerCommands, prelude::*, ui::RelativeCursorPosition};
use fazendinha_wasm::{
    cooking::{BUFF_FISHING, BUFF_HARVEST, BUFF_MINING, BUFF_SPEED, BUFF_VIGOR},
    mine::mine_biome,
    progression::{SKILL_COUNT, SKILL_NAMES},
    types::{
        item_desc, item_name, FishingMode, MapId, Season, Weather, HOTBAR_SIZE, ITEM_FISH_BASE,
    },
};

use super::{
    button_with, clean, image, item_tier, row, Action, BtnKind, FrameTelemetry, Glyph, UiBlocker,
    UiButton, UiFonts, UiIcons, HUD_BG, HUD_LINE, HUD_SOFT, HUD_TEXT, INK, LAYER_HUD,
};
use crate::{
    persistence::SaveStore,
    sim::{DevMode, Panel, Screen, SimResource, UiState},
};

/// Marcador dos textos do HUD: diz que informação do `Game` o nó mostra.
///
/// Os nós nascem vazios (`txt`) e `update_hud` preenche cada um conforme a variante. Um único
/// componente-enum (em vez de um tipo por texto) permite uma só consulta para todos.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudText {
    /// Nome do perfil ativo (ou "Fazenda Vale Verde" sem perfil).
    Farm,
    /// Nome do mapa atual; na mina, também o andar.
    Map,
    /// "Dia N · estação (Ano N)".
    Date,
    /// Nome do clima do dia.
    Weather,
    /// Relógio `HH:MM` (ver `clock_text`).
    Time,
    /// Ouro, mais o ouro de remessa que chega amanhã.
    Gold,
    /// Energia `atual/máx`, ao lado da barra.
    Energy,
    /// Cargas do regador `atual/máx`, ao lado da barra.
    Water,
    /// Nível das quatro habilidades e os pontos livres.
    Skills,
    /// Bônus de comida ativo; o nó sai do layout (`Display::None`) quando não há bônus.
    Buff,
    /// Bioma, rochas quebradas e profundidade máxima; só aparece na mina.
    Mine,
    /// Texto do aviso temporário (`Game::toast_text`).
    Toast,
    /// Dica de contexto (`Game::context_hint`): o que o clique faria agora.
    Hint,
    /// Nome, nível e descrição do item selecionado na hotbar.
    ItemLabel,
    /// Rótulo do botão de som.
    Mute,
    /// Linha do overlay de desempenho (F3).
    Perf,
    /// Quantidade no espaço de índice dado da hotbar.
    Count(usize),
}

/// Marcador dos blocos do HUD cuja visibilidade (`Visibility`) `update_hud` liga e desliga.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudVis {
    /// O HUD inteiro (escondido na tela de título e com F2).
    Root,
    /// Caixa do aviso temporário.
    Toast,
    /// Caixa da dica de contexto.
    Hint,
    /// Overlay de desempenho (F3).
    Perf,
    /// Faixa com os atalhos do modo de desenvolvedor (`--dev`).
    Dev,
}

/// Marcador das imagens do HUD cuja textura (`ImageNode::image`) muda.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudImg {
    /// Glifo da estação.
    Season,
    /// Glifo do clima.
    Weather,
    /// Ícone do item no espaço de índice dado da hotbar (escondido se o espaço está vazio).
    Slot(usize),
}

/// Marcador do preenchimento de uma barra; `update_hud` ajusta a largura em porcentagem.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudFill {
    /// Barra de energia.
    Energy,
    /// Barra de água do regador.
    Water,
}

/// Marcador da caixa do minijogo de pesca (visível só durante a puxada).
#[derive(Component)]
pub struct FishWidget;
/// Marcador da barra de captura que o jogador move (posição e altura vêm do núcleo).
#[derive(Component)]
pub struct FishBar;
/// Marcador do ícone do peixe que sobe e desce no trilho.
#[derive(Component)]
pub struct FishIcon;
/// Marcador da estrela do baú de tesouro (quando a fisgada tem tesouro).
#[derive(Component)]
pub struct FishTreasure;
/// Marcador do preenchimento da barra de progresso da captura.
#[derive(Component)]
pub struct FishProgress;

/// Cria um texto vazio de `px` pixels lógicos com o marcador `marker`; `update_hud` o preenche.
fn txt(
    p: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    px: f32,
    bold: bool,
    color: Color,
    marker: HudText,
) {
    p.spawn((
        Text::new(""),
        fonts.font(px, bold),
        TextColor(color),
        marker,
        Pickable::IGNORE,
    ));
}

/// Cria uma barra de status: ícone, trilho de 150×11 px com preenchimento e o texto `atual/máx`.
///
/// O preenchimento (marcador `fill`) começa com 100% de largura; `overflow: clip` no trilho
/// recorta o preenchimento nos cantos arredondados.
fn bar(
    parent: &mut ChildSpawnerCommands,
    fonts: &UiFonts,
    icon: Handle<Image>,
    fill_color: Color,
    fill: HudFill,
    label: HudText,
) {
    parent
        .spawn((row(6.0), Pickable::IGNORE))
        .with_children(|r| {
            image(r, icon, 16.0);
            r.spawn((
                Node {
                    width: Val::Px(150.0),
                    height: Val::Px(11.0),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    overflow: Overflow::clip(),
                    ..Default::default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.35)),
                BorderColor::all(Color::srgba(1.0, 0.95, 0.8, 0.35)),
                Pickable::IGNORE,
            ))
            .with_children(|t| {
                t.spawn((
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..Default::default()
                    },
                    BackgroundColor(fill_color),
                    fill,
                    Pickable::IGNORE,
                ));
            });
            txt(r, fonts, 13.0, true, HUD_TEXT, label);
        });
}

/// Bundle de um glifo 16×16 com o marcador `marker` (estação ou clima, trocados depois).
///
/// `impl Bundle` deixa a função devolver "alguma tupla de componentes" sem escrever o tipo.
fn glyph_node(icons: &UiIcons, g: Glyph, marker: HudImg) -> impl Bundle {
    (
        ImageNode::new(icons.glyph(g)),
        Node {
            width: Val::Px(16.0),
            height: Val::Px(16.0),
            flex_shrink: 0.0,
            ..Default::default()
        },
        marker,
        Pickable::IGNORE,
    )
}

/// Cria a árvore inteira do HUD, uma única vez (chamada por `setup_ui` no `Startup`).
///
/// ```text
/// HudRoot (tela inteira, absoluto, GlobalZIndex 10, começa Hidden)
/// ├─ cartão de status (canto superior esquerdo; UiBlocker)
/// ├─ barra de ferramentas (canto superior direito): painéis, som, salvar, menu
/// ├─ toast (centro, abaixo da barra de ferramentas)
/// ├─ rodapé: dica de contexto, rótulo do item, hotbar (UiBlocker + 10 botões SelectSlot)
/// ├─ minijogo de pesca (lado direito; FishWidget)
/// └─ overlay de desempenho e faixa do modo dev (canto inferior esquerdo)
/// ```
///
/// `position_type: Absolute` com `left/right/top/bottom` prende cada bloco a um canto da tela,
/// fora do fluxo flexbox do pai. Os botões usam `LAYER_HUD`, a camada mais baixa, para que as
/// janelas do overlay os cubram. `Name` só dá um nome legível à entidade (inspetores, logs).
pub fn spawn_hud(commands: &mut Commands, fonts: &UiFonts, icons: &UiIcons) {
    commands
        .spawn((
            Name::new("HudRoot"),
            HudVis::Root,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                position_type: PositionType::Absolute,
                ..Default::default()
            },
            // Acima do mundo e abaixo do overlay de telas (GlobalZIndex 20).
            GlobalZIndex(10),
            // Começa escondido; `update_hud` o mostra fora da tela de título.
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            // Cartão de status (canto superior esquerdo).
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(14.0),
                    top: Val::Px(14.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(5.0),
                    padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(12.0)),
                    ..Default::default()
                },
                BackgroundColor(HUD_BG),
                BorderColor::all(HUD_LINE),
                // O cartão segura o ponteiro: clicar nele não age no mundo.
                UiBlocker(LAYER_HUD),
                RelativeCursorPosition::default(),
            ))
            .with_children(|c| {
                txt(
                    c,
                    fonts,
                    17.0,
                    true,
                    Color::srgb(1.0, 0.90, 0.62),
                    HudText::Farm,
                );
                c.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
                    image(r, icons.glyph(Glyph::Pin), 15.0);
                    txt(r, fonts, 14.0, true, HUD_TEXT, HudText::Map);
                });
                c.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
                    r.spawn(glyph_node(icons, Glyph::Spring, HudImg::Season));
                    txt(r, fonts, 14.0, false, HUD_TEXT, HudText::Date);
                });
                c.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
                    r.spawn(glyph_node(icons, Glyph::Sun, HudImg::Weather));
                    txt(r, fonts, 14.0, false, HUD_TEXT, HudText::Weather);
                    image(r, icons.glyph(Glyph::Clock), 15.0);
                    txt(r, fonts, 15.0, true, HUD_TEXT, HudText::Time);
                });
                c.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
                    image(r, icons.glyph(Glyph::Coin), 16.0);
                    txt(
                        r,
                        fonts,
                        15.0,
                        true,
                        Color::srgb(1.0, 0.86, 0.36),
                        HudText::Gold,
                    );
                });
                bar(
                    c,
                    fonts,
                    icons.glyph(Glyph::Bolt),
                    Color::srgb(0.98, 0.78, 0.25),
                    HudFill::Energy,
                    HudText::Energy,
                );
                bar(
                    c,
                    fonts,
                    icons.glyph(Glyph::Drop),
                    Color::srgb(0.32, 0.66, 0.95),
                    HudFill::Water,
                    HudText::Water,
                );
                txt(c, fonts, 12.0, false, HUD_SOFT, HudText::Skills);
                // Bônus e mina começam fora do layout (`Display::None`); `update_hud` os liga
                // quando valem.
                c.spawn((
                    Text::new(""),
                    fonts.font(13.0, true),
                    TextColor(Color::srgb(0.70, 0.95, 0.62)),
                    HudText::Buff,
                    Node {
                        display: Display::None,
                        ..Default::default()
                    },
                    Pickable::IGNORE,
                ));
                c.spawn((
                    Text::new(""),
                    fonts.font(13.0, true),
                    TextColor(Color::srgb(0.80, 0.86, 1.0)),
                    HudText::Mine,
                    Node {
                        display: Display::None,
                        max_width: Val::Px(320.0),
                        ..Default::default()
                    },
                    Pickable::IGNORE,
                ));
            });

            // Barra de ferramentas (canto superior direito).
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(14.0),
                    top: Val::Px(14.0),
                    // Uma linha em janelas 16:9; só quebra em janelas estreitas.
                    max_width: Val::Percent(72.0),
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::FlexEnd,
                    column_gap: Val::Px(6.0),
                    row_gap: Val::Px(6.0),
                    ..Default::default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|t| {
                for (label, panel) in [
                    ("Mochila  I", Panel::Bag),
                    ("Habilidades  H", Panel::Skills),
                    ("Decorar  B", Panel::Decor),
                    ("Cozinha  C", Panel::Kitchen),
                    ("Moradores  R", Panel::Residents),
                    ("Mapa  M", Panel::Atlas),
                    ("Mina  G", Panel::MineLift),
                ] {
                    button_with(
                        t,
                        fonts,
                        label,
                        None,
                        Action::TogglePanel(panel),
                        BtnKind::Hud,
                        true,
                        LAYER_HUD,
                        13.0,
                    );
                }
                // Botão de som sem rótulo fixo: o texto é um filho `HudText::Mute`, que muda com o
                // estado.
                let mute = button_with(
                    t,
                    fonts,
                    "",
                    None,
                    Action::ToggleMute,
                    BtnKind::Hud,
                    true,
                    LAYER_HUD,
                    13.0,
                );
                t.commands().entity(mute).with_children(|b| {
                    txt(b, fonts, 13.0, true, HUD_TEXT, HudText::Mute);
                });
                button_with(
                    t,
                    fonts,
                    "Salvar",
                    None,
                    Action::SaveNow,
                    BtnKind::Hud,
                    true,
                    LAYER_HUD,
                    13.0,
                );
                button_with(
                    t,
                    fonts,
                    "Menu  Esc",
                    None,
                    Action::OpenPause,
                    BtnKind::Hud,
                    true,
                    LAYER_HUD,
                    13.0,
                );
            });

            // Aviso (toast), no topo e centralizado.
            root.spawn((
                // Abaixo da barra de ferramentas (mesmo quando ela quebra em duas linhas), para
                // nunca cobrir um botão.
                Node {
                    position_type: PositionType::Absolute,
                    top: Val::Px(104.0),
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    ..Default::default()
                },
                HudVis::Toast,
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .with_children(|w| {
                w.spawn((
                    Node {
                        max_width: Val::Px(560.0),
                        padding: UiRect::axes(Val::Px(18.0), Val::Px(9.0)),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(14.0)),
                        ..Default::default()
                    },
                    BackgroundColor(Color::srgba(0.99, 0.95, 0.84, 0.96)),
                    BorderColor::all(Color::srgb(0.62, 0.44, 0.26)),
                    Pickable::IGNORE,
                ))
                .with_children(|b| {
                    b.spawn((
                        Text::new(""),
                        fonts.font(15.0, true),
                        TextColor(INK),
                        TextLayout::new(Justify::Center, LineBreak::WordBoundary),
                        HudText::Toast,
                        Pickable::IGNORE,
                    ));
                });
            });

            // Rodapé: dica, rótulo do item e hotbar.
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(12.0),
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(6.0),
                    ..Default::default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|b| {
                b.spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)),
                        border_radius: BorderRadius::all(Val::Px(10.0)),
                        ..Default::default()
                    },
                    BackgroundColor(Color::srgba(0.12, 0.16, 0.12, 0.80)),
                    HudVis::Hint,
                    Visibility::Hidden,
                    Pickable::IGNORE,
                ))
                .with_children(|h| {
                    txt(
                        h,
                        fonts,
                        14.0,
                        true,
                        Color::srgb(0.92, 1.0, 0.86),
                        HudText::Hint,
                    )
                });
                b.spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(12.0), Val::Px(5.0)),
                        border_radius: BorderRadius::all(Val::Px(9.0)),
                        max_width: Val::Px(720.0),
                        ..Default::default()
                    },
                    BackgroundColor(HUD_BG),
                    Pickable::IGNORE,
                ))
                .with_children(|h| {
                    h.spawn((
                        Text::new(""),
                        fonts.font(13.0, false),
                        TextColor(HUD_TEXT),
                        TextLayout::new(Justify::Center, LineBreak::WordBoundary),
                        HudText::ItemLabel,
                        Pickable::IGNORE,
                    ));
                });
                b.spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(5.0),
                        padding: UiRect::all(Val::Px(6.0)),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(14.0)),
                        ..Default::default()
                    },
                    BackgroundColor(Color::srgba(0.13, 0.11, 0.08, 0.80)),
                    BorderColor::all(HUD_LINE),
                    UiBlocker(LAYER_HUD),
                    RelativeCursorPosition::default(),
                ))
                .with_children(|bar| {
                    // Um botão por espaço da hotbar: ícone, tecla (canto superior esquerdo) e
                    // quantidade.
                    for slot in 0..HOTBAR_SIZE {
                        bar.spawn((
                            Node {
                                width: Val::Px(54.0),
                                height: Val::Px(54.0),
                                border: UiRect::all(Val::Px(2.0)),
                                border_radius: BorderRadius::all(Val::Px(9.0)),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..Default::default()
                            },
                            BackgroundColor(BtnKind::Slot.colors(true).0),
                            BorderColor::all(HUD_LINE),
                            RelativeCursorPosition::default(),
                            UiButton {
                                action: Action::SelectSlot(slot),
                                layer: LAYER_HUD,
                                enabled: true,
                                kind: BtnKind::Slot,
                            },
                        ))
                        .with_children(|s| {
                            s.spawn((
                                ImageNode::default(),
                                Node {
                                    width: Val::Px(38.0),
                                    height: Val::Px(38.0),
                                    ..Default::default()
                                },
                                HudImg::Slot(slot),
                                Visibility::Hidden,
                                Pickable::IGNORE,
                            ));
                            // Tecla do espaço: 1 a 9 e 0 para o décimo.
                            s.spawn((
                                Text::new(if slot == 9 {
                                    "0".to_string()
                                } else {
                                    (slot + 1).to_string()
                                }),
                                fonts.font(11.0, true),
                                TextColor(HUD_SOFT),
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(4.0),
                                    top: Val::Px(1.0),
                                    ..Default::default()
                                },
                                Pickable::IGNORE,
                            ));
                            s.spawn((
                                Text::new(""),
                                fonts.font(13.0, true),
                                TextColor(Color::WHITE),
                                Node {
                                    position_type: PositionType::Absolute,
                                    right: Val::Px(4.0),
                                    bottom: Val::Px(1.0),
                                    ..Default::default()
                                },
                                HudText::Count(slot),
                                Pickable::IGNORE,
                            ));
                        });
                    }
                });
            });

            // Minijogo de pesca (lado direito).
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(70.0),
                    top: Val::Percent(26.0),
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(8.0),
                    padding: UiRect::all(Val::Px(10.0)),
                    border: UiRect::all(Val::Px(3.0)),
                    border_radius: BorderRadius::all(Val::Px(14.0)),
                    ..Default::default()
                },
                BackgroundColor(Color::srgba(0.18, 0.26, 0.34, 0.92)),
                BorderColor::all(Color::srgb(0.86, 0.74, 0.50)),
                FishWidget,
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .with_children(|w| {
                // Trilho de 300 px: as posições do minijogo (0 a 1) viram `bottom` em porcentagem
                // dele.
                w.spawn((
                    Node {
                        width: Val::Px(46.0),
                        height: Val::Px(300.0),
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        ..Default::default()
                    },
                    BackgroundColor(Color::srgb(0.38, 0.66, 0.86)),
                    Pickable::IGNORE,
                ))
                .with_children(|track| {
                    track.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(3.0),
                            right: Val::Px(3.0),
                            bottom: Val::Percent(0.0),
                            height: Val::Percent(20.0),
                            border_radius: BorderRadius::all(Val::Px(6.0)),
                            ..Default::default()
                        },
                        BackgroundColor(Color::srgba(0.50, 0.92, 0.42, 0.78)),
                        FishBar,
                        Pickable::IGNORE,
                    ));
                    track.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(4.0),
                            width: Val::Px(36.0),
                            height: Val::Px(36.0),
                            bottom: Val::Percent(50.0),
                            ..Default::default()
                        },
                        ImageNode::default(),
                        FishIcon,
                        Pickable::IGNORE,
                    ));
                    track.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(11.0),
                            width: Val::Px(24.0),
                            height: Val::Px(24.0),
                            bottom: Val::Percent(30.0),
                            ..Default::default()
                        },
                        ImageNode::new(icons.glyph(Glyph::Star)),
                        FishTreasure,
                        Visibility::Hidden,
                        Pickable::IGNORE,
                    ));
                });
                // Coluna de progresso; `ColumnReverse` faz o preenchimento crescer de baixo para
                // cima.
                w.spawn((
                    Node {
                        width: Val::Px(12.0),
                        height: Val::Px(300.0),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        overflow: Overflow::clip(),
                        flex_direction: FlexDirection::ColumnReverse,
                        ..Default::default()
                    },
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.4)),
                    Pickable::IGNORE,
                ))
                .with_children(|p| {
                    p.spawn((
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Percent(2.0),
                            ..Default::default()
                        },
                        BackgroundColor(Color::srgb(1.0, 0.82, 0.28)),
                        FishProgress,
                        Pickable::IGNORE,
                    ));
                });
            });

            // Overlay de tempo de quadro (canto inferior esquerdo) e faixa do modo de
            // desenvolvedor.
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(14.0),
                    bottom: Val::Px(14.0),
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..Default::default()
                },
                BackgroundColor(Color::srgba(0.05, 0.07, 0.09, 0.80)),
                HudVis::Perf,
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .with_children(|p| {
                txt(
                    p,
                    fonts,
                    12.0,
                    false,
                    Color::srgb(0.80, 1.0, 0.86),
                    HudText::Perf,
                )
            });
            root.spawn((
                Text::new("MODO DEV · F5–F8 hora · F9 estação · F10 clima · N dormir · P relógio"),
                fonts.font(11.0, true),
                TextColor(Color::srgb(1.0, 0.70, 0.55)),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(14.0),
                    bottom: Val::Px(52.0),
                    ..Default::default()
                },
                HudVis::Dev,
                Visibility::Hidden,
                Pickable::IGNORE,
            ));
        });
}

/// Nome do bônus de comida (`BUFF_*` do núcleo) para o HUD; vazio se desconhecido.
fn buff_name(kind: u8) -> &'static str {
    match kind {
        BUFF_VIGOR => "Vigor",
        BUFF_HARVEST => "Colheita",
        BUFF_FISHING => "Reflexos",
        BUFF_SPEED => "Passo leve",
        BUFF_MINING => "Garimpo",
        _ => "",
    }
}

/// Glifo da estação.
pub fn season_glyph(season: Season) -> Glyph {
    match season {
        Season::Primavera => Glyph::Spring,
        Season::Verao => Glyph::Summer,
        Season::Outono => Glyph::Autumn,
        Season::Inverno => Glyph::Winter,
    }
}

/// Glifo do clima.
pub fn weather_glyph(w: Weather) -> Glyph {
    match w {
        Weather::Sunny => Glyph::Sun,
        Weather::Breezy => Glyph::Breeze,
        Weather::Rainy => Glyph::Rain,
    }
}

/// Relógio `HH:MM` em passos de dez minutos, como no HUD 2D.
///
/// `minutes` são minutos de jogo desde a meia-noite (06:00 = 360). O dia continua depois da
/// meia-noite até 26:00 (1560), e `% 24` mostra esse trecho como 00:00–02:00. Os minutos são
/// truncados para a dezena (`(m % 60) / 10 * 10`).
pub fn clock_text(minutes: f32) -> String {
    let total = minutes.max(0.0) as u32;
    format!("{:02}:{:02}", (total / 60) % 24, (total % 60) / 10 * 10)
}

/// Sufixo com o nível da ferramenta no rótulo do item (1 Normal ... 5 Mithril; 0 = nenhum).
fn tier_label(tier: u8) -> &'static str {
    match tier {
        1 => " [Normal]",
        2 => " [Cobre]",
        3 => " [Prata]",
        4 => " [Ouro]",
        5 => " [Mithril]",
        _ => "",
    }
}

/// Atualiza o HUD a partir do `Game`, a cada quadro.
///
/// Roda no fim de `Update` (depois da simulação), então mostra o estado deste quadro. Passos:
/// teclas F2/F3; visibilidade dos blocos; e, se o HUD está visível, textos, imagens, barras e o
/// estilo dos botões. Tudo compara antes de escrever (ver o topo do módulo).
///
/// Parâmetros de sistema: `Res<T>`/`ResMut<T>` são recursos (leitura/escrita) e cada `Query`
/// pega as entidades com o marcador e os componentes indicados. `Option<&mut Node>` aceita
/// entidades com ou sem o componente. Os filtros `Without<HudVis>` em `img_q` e
/// `Without<HudText>` em `fill_q` provam ao Bevy que elas não alcançam as entidades de `vis_q`
/// e `text_q`, que também pedem `&mut Visibility`/`&mut Node`.
///
/// Efeitos colaterais: alterna `UiState::hud_visible` e `FrameTelemetry::show_overlay` e pode
/// criar texturas de ícone novas em `Assets<Image>`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_hud(
    keys: Res<ButtonInput<KeyCode>>,
    mut ui: ResMut<UiState>,
    sim: Res<SimResource>,
    store: Res<SaveStore>,
    dev: Res<DevMode>,
    mut icons: ResMut<UiIcons>,
    mut images: ResMut<Assets<Image>>,
    mut telemetry: ResMut<FrameTelemetry>,
    mut vis_q: Query<(&HudVis, &mut Visibility)>,
    mut text_q: Query<(&HudText, &mut Text, Option<&mut Node>)>,
    mut img_q: Query<(&HudImg, &mut ImageNode, Option<&mut Visibility>), Without<HudVis>>,
    mut fill_q: Query<(&HudFill, &mut Node), Without<HudText>>,
    mut buttons: Query<&mut UiButton>,
    profile: Res<crate::materials::GraphicsProfile>,
) {
    // F2 esconde/mostra o HUD; F3 liga/desliga o overlay de desempenho.
    if keys.just_pressed(KeyCode::F2) {
        ui.hud_visible = !ui.hud_visible;
    }
    if keys.just_pressed(KeyCode::F3) {
        telemetry.show_overlay = !telemetry.show_overlay;
    }
    // Só leitura: o `Game` é a fonte da verdade e o HUD apenas o reflete.
    let g = &sim.game;
    let show = ui.screen != Screen::MainMenu && ui.hud_visible;
    let toast_on = g.toast_timer > 0.0 && !clean(&g.toast_text).is_empty();
    let hint = clean(&g.context_hint);
    // A dica só aparece quando um clique no mundo faria algo: sem painel, modal ou pesca.
    let hint_on = !hint.is_empty()
        && ui.accepts_world_input()
        && !g.modal_open()
        && g.fishing.mode == FishingMode::Idle;
    // 1. Visibilidade dos blocos (`Inherited` = segue o pai; `Hidden` = esconde com os filhos).
    for (v, mut vis) in &mut vis_q {
        let on = match v {
            HudVis::Root => show,
            HudVis::Toast => toast_on,
            HudVis::Hint => hint_on,
            HudVis::Perf => telemetry.show_overlay,
            HudVis::Dev => dev.0,
        };
        let want = if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != want {
            *vis = want;
        }
    }
    // HUD escondido: nada mais a atualizar neste quadro.
    if !show {
        return;
    }

    // Percentis só com o overlay visível (`stats` ordena a janela de amostras).
    let stats = telemetry.show_overlay.then(|| telemetry.stats());
    // 2. Textos: cada marcador sabe que campo do `Game` mostrar; `None` = não mexer.
    for (kind, mut t, node) in &mut text_q {
        let s: Option<String> = match *kind {
            HudText::Farm => Some(clean(&store.active().map(|p| p.name.clone()).unwrap_or_else(|| "Fazenda Vale Verde".into()))),
            HudText::Map => Some(if g.map == MapId::Mine { format!("{} · Andar {}/100", g.map.name(), g.mine_floor) } else { g.map.name().to_string() }),
            HudText::Date => Some(format!("Dia {} · {} (Ano {})", g.day, g.season.name(), g.year)),
            HudText::Weather => Some(g.weather.name().to_string()),
            HudText::Time => Some(clock_text(g.minutes)),
            HudText::Gold => Some(if g.pending_shipping_gold > 0 { format!("{}g   +{}g amanhã", g.gold, g.pending_shipping_gold) } else { format!("{}g", g.gold) }),
            HudText::Energy => Some(format!("{}/{}", g.energy.max(0), g.max_energy)),
            HudText::Water => Some(format!("{}/{}", g.water_charges.max(0), g.max_water)),
            HudText::Skills => {
                let mut s = (0..SKILL_COUNT).map(|i| format!("{} {}", SKILL_NAMES[i], g.skill_level(i))).collect::<Vec<_>>().join(" · ");
                if g.skill_points > 0 {
                    s.push_str(&format!(" · {} {} (H)", g.skill_points, if g.skill_points == 1 { "ponto" } else { "pontos" }));
                }
                Some(s)
            }
            HudText::Buff => {
                let active = g.buff_kind != 0 && g.buff_minutes > 0.0;
                if let Some(mut n) = node {
                    let d = if active { Display::Flex } else { Display::None };
                    if n.display != d {
                        n.display = d;
                    }
                }
                active.then(|| format!("Bônus: {} · {} min", buff_name(g.buff_kind), g.buff_minutes.ceil() as u32))
            }
            HudText::Mine => {
                let in_mine = g.map == MapId::Mine;
                if let Some(mut n) = node {
                    let d = if in_mine { Display::Flex } else { Display::None };
                    if n.display != d {
                        n.display = d;
                    }
                }
                in_mine.then(|| {
                    let needed = g.mine_stairs_needed();
                    format!("{} · Rochas {}/{} · Profundidade máxima {}", mine_biome(g.mine_floor), g.mine_broken.min(needed), needed, g.mine_deepest)
                })
            }
            HudText::Toast => toast_on.then(|| clean(&g.toast_text)),
            HudText::Hint => hint_on.then(|| hint.clone()),
            HudText::ItemLabel => {
                // `min` protege contra um índice fora do inventário.
                let slot = g.inv[g.selected_slot.min(g.inv.len() - 1)];
                Some(if slot.item == 0 || slot.count == 0 {
                    "Mão livre — clique ou aperte E para colher, conversar ou fazer carinho".to_string()
                } else {
                    clean(&format!("{}{} — {}", item_name(slot.item), tier_label(item_tier(g, slot.item)), item_desc(slot.item)))
                })
            }
            HudText::Mute => Some(if ui.muted { "Som: desligado".into() } else { "Som: ligado".into() }),
            HudText::Perf => stats.map(|s| format!("{} · {:.0} FPS · P50 {:.1} ms · P95 {:.1} · P99 {:.1} · máx {:.1} · travadas >50 ms: {}", profile.label(), s.fps, s.p50, s.p95, s.p99, s.max, telemetry.stutters_50ms)),
            HudText::Count(i) => {
                let slot = g.inv[i];
                // Ferramentas (ids < 10) não mostram "1"; os demais itens mostram sempre a
                // quantidade.
                Some(if slot.item != 0 && slot.count > 0 && (slot.count > 1 || slot.item >= 10) { slot.count.to_string() } else { String::new() })
            }
        };
        // Compara antes de escrever: um `Text` alterado faz o Bevy refazer o layout do texto.
        if let Some(s) = s {
            if t.0 != s {
                t.0 = s;
            }
        }
    }

    // 3. Imagens: estação, clima e ícones da hotbar (criados sob demanda em `UiIcons`).
    for (kind, mut img, vis) in &mut img_q {
        let want = match *kind {
            HudImg::Season => icons.glyph(season_glyph(g.season)),
            HudImg::Weather => icons.glyph(weather_glyph(g.weather)),
            HudImg::Slot(i) => {
                let slot = g.inv[i];
                let has = slot.item != 0 && slot.count > 0;
                if let Some(mut v) = vis {
                    let w = if has {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    };
                    if *v != w {
                        *v = w;
                    }
                }
                if !has {
                    continue;
                }
                icons.item(&mut images, slot.item, item_tier(g, slot.item))
            }
        };
        if img.image != want {
            img.image = want;
        }
    }

    // 4. Barras: largura = atual / máximo (`max(1)` evita dividir por zero).
    for (kind, mut n) in &mut fill_q {
        let pct = match kind {
            HudFill::Energy => g.energy.max(0) as f32 / g.max_energy.max(1) as f32,
            HudFill::Water => g.water_charges.max(0) as f32 / g.max_water.max(1) as f32,
        };
        let want = Val::Percent((pct * 100.0).clamp(0.0, 100.0));
        if n.width != want {
            n.width = want;
        }
    }

    // 5. Estilo dos botões: o espaço selecionado e o painel aberto ficam destacados.
    for mut b in &mut buttons {
        let want = match &b.action {
            Action::SelectSlot(i) => Some(if *i == g.selected_slot {
                BtnKind::SlotActive
            } else {
                BtnKind::Slot
            }),
            Action::TogglePanel(p) => Some(
                if ui.panel == Some(*p) || (*p == Panel::Kitchen && g.kitchen_open) {
                    BtnKind::HudActive
                } else {
                    BtnKind::Hud
                },
            ),
            _ => None,
        };
        if let Some(k) = want {
            if b.kind != k {
                b.kind = k;
            }
        }
    }
}

/// Atualiza o widget do minijogo de pesca (visível só durante a puxada, `FishingMode::Reeling`).
///
/// Lê `game.fishing` e converte frações do trilho (0 = fundo, 1 = topo) em `bottom`/`height`
/// percentuais. Cada uma das cinco peças tem a própria consulta; como várias pedem `&mut Node`
/// ou `&mut Visibility`, os filtros `With<X>`/`Without<Y>` mostram ao Bevy que nenhuma entidade
/// aparece em duas consultas. `single_mut` devolve `Err` se não houver exatamente uma entidade.
/// Diferente de `update_hud`, escreve posições sem comparar: elas mudam a cada quadro da puxada.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn update_fishing_widget(
    sim: Res<SimResource>,
    ui: Res<UiState>,
    mut icons: ResMut<UiIcons>,
    mut images: ResMut<Assets<Image>>,
    mut widget: Query<&mut Visibility, (With<FishWidget>, Without<FishTreasure>)>,
    mut bar: Query<
        (&mut Node, &mut BackgroundColor),
        (
            With<FishBar>,
            Without<FishIcon>,
            Without<FishTreasure>,
            Without<FishProgress>,
        ),
    >,
    mut fish: Query<
        (&mut Node, &mut ImageNode),
        (
            With<FishIcon>,
            Without<FishBar>,
            Without<FishTreasure>,
            Without<FishProgress>,
        ),
    >,
    mut treasure: Query<
        (&mut Node, &mut Visibility),
        (
            With<FishTreasure>,
            Without<FishBar>,
            Without<FishIcon>,
            Without<FishProgress>,
            Without<FishWidget>,
        ),
    >,
    mut progress: Query<
        &mut Node,
        (
            With<FishProgress>,
            Without<FishBar>,
            Without<FishIcon>,
            Without<FishTreasure>,
        ),
    >,
) {
    // Estado do minijogo no núcleo: posições são frações (0 = fundo, 1 = topo) do trilho.
    let f = &sim.game.fishing;
    let on = f.mode == FishingMode::Reeling && ui.screen == Screen::Playing;
    if let Ok(mut v) = widget.single_mut() {
        let want = if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *v != want {
            *v = want;
        }
    }
    if !on {
        return;
    }
    if let Ok((mut n, mut bg)) = bar.single_mut() {
        n.bottom = Val::Percent(f.bar_pos * 100.0);
        n.height = Val::Percent(f.bar_size * 100.0);
        // Peixe dentro da barra (com 0,03 de folga): verde; fora: amarelo.
        let on_fish = f.fish_pos >= f.bar_pos - 0.03 && f.fish_pos <= f.bar_pos + f.bar_size + 0.03;
        bg.0 = if on_fish {
            Color::srgba(0.50, 0.95, 0.42, 0.85)
        } else {
            Color::srgba(0.95, 0.85, 0.40, 0.70)
        };
    }
    if let Ok((mut n, mut img)) = fish.single_mut() {
        // O ícone mede 36 de 300 px (12%): −6% centraliza o ícone na posição do peixe.
        n.bottom = Val::Percent((f.fish_pos * 100.0 - 6.0).clamp(0.0, 92.0));
        let h = icons.item(&mut images, ITEM_FISH_BASE + f.fish_idx as u16, 0);
        if img.image != h {
            img.image = h;
        }
    }
    if let Ok((mut n, mut v)) = treasure.single_mut() {
        if !f.has_treasure {
            *v = Visibility::Hidden;
        } else {
            *v = Visibility::Inherited;
            // Estrela de 24 px (8%): −4% a centraliza; depois de pego, o baú fica parado no alto.
            n.bottom = Val::Percent(if f.treasure_claimed {
                92.0
            } else {
                (f.treasure_pos * 100.0 - 4.0).clamp(0.0, 92.0)
            });
        }
    }
    if let Ok(mut n) = progress.single_mut() {
        // Mínimo de 2% para a barra de progresso nunca sumir.
        n.height = Val::Percent((f.progress * 100.0).clamp(2.0, 100.0));
    }
}
