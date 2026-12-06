//! `--journey <dir>`: uma partida de ponta a ponta, roteirizada, do executável real pela sua
//! entrada real.
//!
//! **Para que serve.** É o teste de aceitação do HD-2D: joga uma sessão completa (criar a
//! fazenda, arar, plantar e regar, cuidar dos animais, pescar, dormir, ir à vila, comprar, falar
//! com a Ann, cozinhar, decorar, minerar, passar de estação, salvar, continuar do disco,
//! redimensionar a janela, importar um save antigo do 2D e apagar saves) numa pasta de saves
//! descartável (`<dir>/saves`, nunca os saves reais do jogador). É ferramental de teste, não
//! regra de jogo.
//!
//! **Como se ativa.** `--journey <dir>` (`main.rs`, campo `journey_dir`). O app abre
//! `<dir>/saves` como `SaveStore`, começa na tela de título sobre `Game::new()`, desliga o *hit
//! test* do cursor da janela (os eventos do mouse real atravessam a janela, D-26) e cria o
//! recurso `Journey` com a pasta. Sem a opção, `Journey::dir` é `None` e `drive_journey` retorna
//! na primeira linha.
//!
//! **Entrada.** Os botões são apertados **tocando-os**: um toque (`TouchInput`) é injetado nas
//! mensagens de entrada do Bevy no centro do botão na tela, então o toque passa pelo foco da UI
//! do Bevy, por `ui::ui_pointer_system`, pela fila de ações e pela simulação exatamente como um
//! clique. As ferramentas do mundo são usadas tocando o tile, o animal ou o morador na tela
//! (projeção da câmera → `update_hover` → `gameplay_input` → `Game::click_world`). Listas longas
//! são roladas arrastando um dedo sobre elas (encostar, mover, levantar). Andar, `E`, `Esc`,
//! `Espaço` (recolher um peixe) e o nome da fazenda são teclas injetadas (`KeyboardInput`). Nada
//! move o ponteiro real do mouse e nada escreve estado de jogo: o único atalho é um teleporte
//! dentro da vila (já atravessada a pé antes), listado no relatório como os outros preparativos
//! de teste (uma pasta de saves reaberta, um `.faz` antigo posto em `importar/`).
//!
//! **Navegação.** Andar segue um caminho de busca em largura (BFS, `bfs`) sobre a própria
//! colisão do núcleo (`Game::is_solid`) e dirige com W/A/S/D como um jogador (`Ctx::go`), então
//! portas, bordas de mapa e a caverna são atravessadas a pé. Quando um morador ou animal está no
//! caminho, replaneja desviando dos corpos, e recua quando um morador para educadamente na única
//! passagem. Animais e moradores também são abordados a pé (`Ctx::approach`).
//!
//! **Roteiro e veredito.** `steps()` monta a lista de etapas (`JStep`). Cada uma tem um `enter`
//! (roda uma vez: prepara e dispara o primeiro toque), um `poll` (roda a cada quadro e devolve
//! `None` = continua, `Some(Ok(texto))` = passou, `Some(Err(texto))` = falhou) e um tempo-limite
//! em segundos reais. Dentro de uma etapa, `Memory::stage` é uma pequena máquina de estados
//! (sub-etapas numeradas, cada uma com o instante de entrada; ver `Ctx::after`). Uma etapa falha
//! por `Err`, por um toque impossível (`Memory::tap_error`) ou por tempo esgotado. Cada etapa sai
//! PASS, FAIL (um defeito dela mesma) ou CASCADE (falhou depois que uma etapa da qual depende
//! falhou: ver `NEEDS`), então uma causa raiz nunca é contada várias vezes. Nada é repetido em
//! silêncio: toda segunda tentativa (um caminho replanejado, um novo arremesso depois que um
//! peixe fugiu) é escrita no detalhe da etapa e contada em `retries`. A etapa também registra o
//! que o ambiente fez com a janela enquanto ela rodava (`env`: quadros sem tamanho, foco
//! perdido, eventos do mouse real), o que distingue um jogo quebrado de uma janela minimizada ou
//! de uma mão no mouse.
//!
//! **O que produz.** `<dir>/journey.json` (totais, causas raiz, tentativas extras, tamanho da
//! janela e uma entrada por etapa), `<dir>/shots/<etapa>.png` (a tela no fim de cada etapa) e os
//! saves da partida em `<dir>/saves/`. O processo sai com código 0 se todas as etapas passaram e
//! 1 se não. No navegador nada é gravado em disco.
//!
//! **Onde entra no schedule.** `drive_journey` roda no último grupo da cadeia serial de `Update`
//! (`main.rs`), depois do HUD e das telas, então lê o estado final do quadro. As mensagens que
//! ele escreve (toques e teclas) só são lidas pelos sistemas de entrada do Bevy no `PreUpdate` do
//! quadro seguinte: um toque leva um quadro para chegar ao jogo.
//!
//! Ordem sugerida de leitura: `Ctx` e `Memory`, `bfs` e `Ctx::go` (navegação), `NEEDS` e
//! `failed_prerequisite` (cascata), `steps()` (o roteiro), `drive_journey` (o laço por quadro) e
//! `write_report`.

use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
};

use bevy::{
    input::{
        keyboard::{Key, KeyboardInput, NativeKeyCode},
        mouse::MouseButtonInput,
        touch::{TouchInput, TouchPhase},
        ButtonState,
    },
    platform::time::Instant,
    prelude::*,
    ui::{CalculatedClip, ComputedNode, ScrollPosition, UiGlobalTransform},
    window::{CursorMoved, PrimaryWindow, WindowFocused},
};
use fazendinha_wasm::{
    npcs::NPC_ANN,
    types::{
        AnimalKind, FishingMode, MapId, Season, FISH_COUNT, ITEM_EGG, ITEM_FISHING_ROD,
        ITEM_FISH_BASE, ITEM_FODDER, ITEM_HOE, ITEM_MILK, ITEM_MILKER, ITEM_OMELET, ITEM_PICKAXE,
        ITEM_SEED_BASE, ITEM_SHEARS, ITEM_STONE_PATH, ITEM_WATERING_CAN, ITEM_WOOL,
    },
    world::{Game, FARM_W, INDOOR_W, TOWN_W},
};

use crate::{
    actors::{AnimalSprite, MainCamera},
    coords::sim_to_world,
    persistence::SaveStore,
    scene::{ActiveScene, SceneKey},
    sim::{Hover, Panel, Screen, SimResource, UiState},
    ui::{
        screens::{MenuPage, MenuState},
        Action, UiButton, UiScroll,
    },
};

/// Um toque a dar: onde o dedo vai encostar.
#[derive(Clone, Debug)]
enum Tap {
    /// No centro do botão da UI que dispara esta ação.
    Button(Action),
    /// No centro do tile `(tx, ty)` do mapa atual, projetado na tela pela câmera.
    Tile(i32, i32),
    /// Num ponto do chão em pixels da simulação (animais, moradores).
    Sim(f32, f32),
}

/// Resultado de um quadro de caminhada (`Ctx::go`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Walk {
    /// Ainda a caminho (ou esperando alguém sair da passagem).
    Walking,
    /// Chegou ao fim do caminho: o jogador está no centro de um tile-alvo.
    Arrived,
    /// A BFS não achou caminho até nenhum tile-alvo.
    NoPath,
    /// Travou: 10 replanejamentos ou mais de 20 s com a passagem bloqueada.
    Stuck,
}

/// A memória de trabalho da etapa em curso (e o que passa de uma etapa para outra).
///
/// Os campos genéricos (`energy`, `gold`, `count`, `variant`, `tile`...) guardam o "antes" que
/// a etapa compara com o "depois"; algumas etapas os reaproveitam para outros números (por
/// exemplo, `energy` guarda a afeição da ovelha na etapa 09). `drive_journey` zera os campos de
/// controle (`stage`, `attempts`, `replans`...) ao entrar em cada etapa; os demais persistem.
#[derive(Default)]
pub struct Memory {
    /// Id do perfil criado na etapa 03 (usado para ler o save do disco e para apagá-lo).
    profile_id: String,
    /// Tile-alvo da etapa (o canteiro, o cocho, a água, a rocha...).
    tile: Option<(i32, i32)>,
    /// Energia antes da ação (ou outro número inteiro a comparar).
    energy: i32,
    /// Ouro antes da ação (ou outro contador).
    gold: u32,
    /// Quantidade antes da ação: itens, canteiros arados, receitas...
    count: u32,
    /// Dia do jogo antes de dormir.
    day: u32,
    /// Rochas quebradas no andar da mina ao entrar na etapa 44 (`Game::mine_broken`).
    broken: u8,
    /// Número de animais antes de comprar a galinha.
    animals: usize,
    /// Tentativas da sub-tarefa atual (arremessos, toques na rocha, aproximações); zerado ao
    /// entrar na etapa.
    attempts: u32,
    /// Um número pequeno com significado por etapa: estilo do telhado antes de trocar, id do item
    /// comprado depois de rolar, 1 = "foi à Taverna atrás da Ann".
    variant: u16,
    /// Climas vistos ao acordar em cada noite dormida até o verão (etapa 47).
    weathers: Vec<String>,
    /// Id do perfil criado ao importar o save antigo (etapa 54).
    imported_id: String,
    /// Sub-etapa atual da etapa (máquina de estados interna; 0 ao entrar).
    stage: u8,
    /// Instante (segundos desde o início da etapa) em que a sub-etapa atual começou.
    stage_t: f32,
    /// Posição do jogador (pixels da simulação) no quadro anterior, para detectar que ele parou.
    last_pos: (f32, f32),
    /// Segundos seguidos com o jogador parado enquanto segura teclas de movimento.
    still_for: f32,
    /// Observações da etapa (desvios, esperas, tentativas extras), anexadas ao detalhe do
    /// relatório.
    notes: Vec<String>,
    /// Caminho atual da BFS, do tile de partida ao alvo.
    path: Vec<(i32, i32)>,
    /// Índice do próximo ponto de `path` a alcançar.
    path_i: usize,
    /// Mapa em que `path` foi planejado (trocar de mapa invalida o caminho).
    path_map: Option<MapId>,
    /// Teclas a segurar: bits de movimento como `Game::input_mask` (1 W, 2 S, 4 A, 8 D), 16 =
    /// Espaço.
    want_mask: u8,
    /// Toque pendente, consumido por `drive_journey` neste quadro (ou depois, esperando o botão).
    tap: Option<Tap>,
    /// Teclas de um toque só (apertar e soltar no mesmo quadro): código físico, tecla lógica e
    /// texto digitado.
    keys: Vec<(KeyCode, Key, Option<&'static str>)>,
    /// Tile da retícula quando o último toque no mundo foi processado (o que o jogo entendeu).
    reticle_at_tap: Option<(i32, i32)>,
    /// Ponto do chão (pixels da simulação) que o jogo leu sob o ponteiro quando o último toque
    /// foi processado.
    cursor_at_tap: Option<(f32, f32)>,
    /// Ponto da janela (pixels lógicos) onde o dedo do último toque encostou.
    finger_at: Option<Vec2>,
    /// Um toque que não pôde ser dado (botão ausente, desabilitado, cortado, ou fora da tela):
    /// vira a falha da etapa.
    tap_error: Option<String>,
    /// Um arrasto a fazer: encosta num botão, desliza este tanto (pixels lógicos), levanta.
    drag: Option<(Action, Vec2)>,
    /// Verdadeiro do pedido do arrasto até o dedo levantar.
    dragging: bool,
    /// Um botão que a etapa procura (por exemplo, um que o arrasto deve trazer para a vista).
    target: Option<Action>,
    /// Rolagem da lista (pixels de UI) antes do arrasto.
    scroll_start: f32,
    /// Novo tamanho de janela pedido (pixels lógicos), aplicado e limpo por `drive_journey`.
    resize: Option<Vec2>,
    /// Mapa em que a etapa atual começou: uma caminhada "até X" que começou em X não prova nada.
    from: Option<MapId>,
    /// Vezes que a caminhada atual foi replanejada desviando de moradores ou animais.
    replans: u32,
    /// Segundos com o caminho bloqueado por alguém (esperando que saia).
    blocked_for: f32,
    /// `approach`: já ao lado do alvo, andando direto para ele até ficar perto o bastante.
    pushing: bool,
    /// `approach`: vezes que esbarrou no alvo (ou numa cerca) e se aproximou de novo.
    approach_retries: u32,
    /// Segundas tentativas da etapa por qualquer motivo (cada uma também vai para `notes`).
    retries: u32,
}

/// O que a jornada enxerga do app rodando além da simulação.
///
/// Montado por `drive_journey` a cada quadro a partir de consultas ao ECS (sprites, botões,
/// colunas roláveis, janela) e passado às etapas como somente leitura.
#[derive(Default)]
struct View {
    /// Sprites de animal visíveis: (índice em `Game::animals`, posição no mundo 3D).
    animal_sprites: Vec<(usize, Vec3)>,
    /// Escala da UI (`UiScale`): 1,0 em 1440×900, menor em janelas menores.
    ui_scale: f32,
    /// Chave da cena 3D na tela (mapa, estação, variante da casa...).
    scene_key: Option<SceneKey>,
    /// Tamanho da janela em pixels lógicos.
    window: Vec2,
    /// A coluna rolável visível: (deslocamento atual, deslocamento máximo), em pixels de UI.
    scroll: Option<(f32, f32)>,
    /// Botões habilitados que o painel corta (rolados para fora da vista).
    clipped: Vec<Action>,
}

/// Contexto passado a `enter` e `poll` de cada etapa: empréstimos dos recursos do Bevy que a
/// etapa lê ou muda, a memória e o tempo.
///
/// Um `Ctx` vive um quadro: `drive_journey` o monta com os `ResMut` do sistema e o descarta no
/// fim. Por ele as etapas leem a simulação e pedem toques e teclas; quem os entrega ao Bevy é
/// `drive_journey`.
pub struct Ctx<'a> {
    /// A simulação (lida pelas etapas; escrita só nos preparativos listados no relatório).
    sim: &'a mut SimResource,
    /// Estado da UI (tela, painel aberto, confirmação).
    ui: &'a mut UiState,
    /// Estado do menu principal (página, nome digitado, mensagem).
    menu: &'a mut MenuState,
    /// Os saves da pasta da jornada.
    store: &'a mut SaveStore,
    /// Memória da etapa.
    mem: &'a mut Memory,
    /// O que está na tela.
    view: &'a View,
    /// Pasta da jornada (`--journey`).
    dir: &'a PathBuf,
    /// Duração do quadro anterior, em segundos reais.
    dt: f32,
    /// Segundos reais desde o início da etapa.
    t: f32,
}

/// Veredito de um quadro de `poll`: `None` = continua; `Some(Ok(d))` = passou com a descrição
/// `d`; `Some(Err(d))` = falhou com o motivo `d`.
type Outcome = Option<Result<String, String>>;
/// Função de entrada de uma etapa. `Box<dyn Fn>` guarda closures de tipos diferentes na mesma
/// lista; `Send + Sync` é exigido porque o `Journey` é um recurso do Bevy (compartilhável entre
/// threads).
type Enter = Box<dyn Fn(&mut Ctx) + Send + Sync>;
/// Função chamada a cada quadro enquanto a etapa roda.
type Poll = Box<dyn Fn(&mut Ctx) -> Outcome + Send + Sync>;

/// Uma etapa da jornada.
struct JStep {
    /// Nome único (`NN_descricao`), usado no relatório, nas capturas e em `NEEDS`.
    name: String,
    /// Roda uma vez, no primeiro quadro da etapa.
    enter: Enter,
    /// Roda a cada quadro seguinte até dar um veredito.
    poll: Poll,
    /// Tempo-limite em segundos reais desde a entrada; estourado, a etapa falha.
    timeout: f32,
}

/// Cria uma etapa, encaixotando as closures.
fn step(
    name: &str,
    timeout: f32,
    enter: impl Fn(&mut Ctx) + Send + Sync + 'static,
    poll: impl Fn(&mut Ctx) -> Outcome + Send + Sync + 'static,
) -> JStep {
    JStep {
        name: name.to_string(),
        enter: Box::new(enter),
        poll: Box::new(poll),
        timeout,
    }
}

/// Estado da jornada (recurso do Bevy criado em `main.rs`; inativo sem `--journey`).
///
/// Só `drive_journey` o lê e escreve.
#[derive(Resource)]
pub struct Journey {
    /// Pasta da jornada; `None` desliga tudo (sem `--journey`, ou depois do fim).
    pub dir: Option<PathBuf>,
    /// O roteiro (`steps()`).
    steps: Vec<JStep>,
    /// Índice da etapa atual.
    index: usize,
    /// Instante (relógio real) em que a etapa atual entrou.
    started: Option<Instant>,
    /// O `enter` da etapa atual já rodou.
    entered: bool,
    /// Memória compartilhada pelas etapas.
    mem: Memory,
    /// Resultados das etapas já concluídas, em ordem.
    results: Vec<StepResult>,
    /// Quando o app deve fechar (1,5 s depois do relatório, para a última captura ser gravada).
    exit_at: Option<Instant>,
    /// Tamanho de janela pedido na linha de comando (pixels físicos). Comparado com
    /// `window_at_start`: uma tela menor ou um limite de DPI mudam todo o layout.
    requested: (u32, u32),
    /// Tamanho físico da janela quando a primeira etapa começou.
    window_at_start: Option<(u32, u32)>,
    /// O que aconteceu com a janela enquanto a etapa atual rodava.
    env: EnvLog,
    /// A janela perdeu o foco e ainda não o recuperou: as teclas seguradas terão de ser
    /// apertadas de novo.
    focus_gone: bool,
    /// Teclas seguradas agora (bits como `Memory::want_mask`), para mandar só as mudanças.
    held_mask: u8,
    /// Há um dedo encostado de um toque simples (levanta no próximo quadro).
    touch_down: bool,
    /// Id do último toque; cada toque novo usa um id novo, como um dedo novo.
    touch_id: u64,
    /// O arrasto em curso: onde o dedo encostou, quanto vai deslizar (pixels lógicos), quadros
    /// já passados.
    drag: Option<(Vec2, Vec2, u32)>,
    /// Quadros que o toque ou arrasto pendente já esperou o botão aparecer na tela.
    tap_waits: u32,
}

/// Quadros que um toque espera pelo seu botão (um painel que acabou de mudar é reconstruído e
/// seus botões novos só ficam dispostos e visíveis no quadro seguinte, como para o olho de um
/// jogador). Passado isso, o toque vira falha da etapa.
const TAP_WAIT_FRAMES: u32 = 30;

/// Quadros que um arrasto da jornada leva de encostar a levantar (cerca de 0,1 s a 120 FPS,
/// 0,2 s a 60 FPS: um deslize rápido).
const DRAG_FRAMES: u32 = 12;

impl Journey {
    /// Cria o estado; `dir = None` deixa a jornada inativa. `requested` é o tamanho de janela
    /// pedido (pixels físicos).
    pub fn new(dir: Option<PathBuf>, requested: (u32, u32)) -> Self {
        Self {
            dir,
            steps: steps(),
            index: 0,
            started: None,
            entered: false,
            mem: Memory::default(),
            results: Vec::new(),
            exit_at: None,
            requested,
            window_at_start: None,
            env: EnvLog::default(),
            focus_gone: false,
            held_mask: 0,
            touch_down: false,
            touch_id: 0,
            drag: None,
            tap_waits: 0,
        }
    }
}

/// Veredito de uma etapa no relatório.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Status {
    /// Passou.
    Pass,
    /// Falhou por conta própria: todas as etapas das quais depende passaram.
    Fail,
    /// Falhou depois que uma etapa da qual depende falhou; `caused_by` nomeia a primeira falha
    /// da cadeia.
    Cascade,
}

impl Status {
    /// Rótulo em maiúsculas usado no JSON e no log.
    fn label(self) -> &'static str {
        match self {
            Status::Pass => "PASS",
            Status::Fail => "FAIL",
            Status::Cascade => "CASCADE",
        }
    }
}

/// O que o ambiente fez com a janela durante uma etapa.
#[derive(Clone, Copy, Default, Debug)]
struct EnvLog {
    /// Quadros em que a janela não tinha tamanho (minimizada ou no meio de um redimensionamento):
    /// nada pode ser tocado nesses quadros.
    unsized_frames: u32,
    /// Vezes que a janela perdeu o foco (o sistema solta todas as teclas seguradas quando isso
    /// acontece).
    focus_lost: u32,
    /// Eventos do mouse real que chegaram à janela (a jornada nunca usa o mouse e a janela deixa
    /// o ponteiro atravessar enquanto ela roda, então qualquer contagem aqui é uma mão no mouse).
    os_mouse_events: u32,
    /// A captura final foi pulada porque a janela não tinha tamanho.
    shot_skipped: bool,
}

/// O resultado de uma etapa concluída (uma entrada de `steps` no `journey.json`).
struct StepResult {
    /// Nome da etapa.
    name: String,
    /// Veredito.
    status: Status,
    /// Para CASCADE: a etapa raiz que falhou primeiro.
    caused_by: Option<String>,
    /// Descrição do que aconteceu (ou do motivo da falha), com as notas entre colchetes.
    detail: String,
    /// Duração da etapa em segundos reais.
    seconds: f32,
    /// Data e hora do jogo no fim da etapa ("Primavera 2, 14:35").
    clock: String,
    /// Segundas tentativas: as da etapa mais replanejamentos e reaproximações.
    retries: u32,
    /// O que o ambiente fez com a janela durante a etapa.
    env: EnvLog,
}

/// Do que cada etapa depende: o lugar de onde parte e os itens ou desbloqueios que usa. Uma
/// etapa que falha depois que uma destas falhou é CASCADE dessa falha, não um defeito próprio.
/// `journey_needs_name_real_earlier_steps` confere cada nome (e que toda etapa, exceto a
/// primeira, tem uma entrada aqui).
///
/// Tabela estática de pares (etapa, dependências diretas). As dependências transitivas não
/// precisam ser listadas: uma dependência CASCADE já carrega a causa raiz.
const NEEDS: &[(&str, &[&str])] = &[
    ("02_tap_start_game", &["01_title_screen"]),
    ("03_create_farm_typed_name", &["02_tap_start_game"]),
    (
        "04_hotbar_tap_does_not_reach_world",
        &["03_create_farm_typed_name"],
    ),
    (
        "05_till_plant_water_by_tapping_tiles",
        &["03_create_farm_typed_name"],
    ),
    ("06_walk_into_farmhouse", &["03_create_farm_typed_name"]),
    ("07_walk_out_of_farmhouse", &["06_walk_into_farmhouse"]),
    ("08_milk_cow_by_tapping_it", &["07_walk_out_of_farmhouse"]),
    (
        "09_shear_and_hand_feed_sheep",
        &["07_walk_out_of_farmhouse"],
    ),
    ("10_collect_field_egg", &["07_walk_out_of_farmhouse"]),
    ("11_walk_into_barn", &["07_walk_out_of_farmhouse"]),
    ("12_fill_barn_trough_by_tapping", &["11_walk_into_barn"]),
    ("13_walk_out_of_barn", &["11_walk_into_barn"]),
    ("14_walk_into_coop", &["13_walk_out_of_barn"]),
    ("15_collect_nest_egg", &["14_walk_into_coop"]),
    ("16_walk_out_of_coop", &["14_walk_into_coop"]),
    ("17_fish_at_the_pond", &["16_walk_out_of_coop"]),
    (
        "18_atlas_blocks_world_then_sleep",
        &["03_create_farm_typed_name"],
    ),
    (
        "19_morning_summary_and_autosave",
        &["18_atlas_blocks_world_then_sleep"],
    ),
    (
        "20_walk_out_of_farmhouse_morning",
        &["19_morning_summary_and_autosave"],
    ),
    ("21_walk_to_town", &["20_walk_out_of_farmhouse_morning"]),
    ("22_walk_into_general_store", &["21_walk_to_town"]),
    (
        "23_counter_E_and_buy_by_tapping",
        &["22_walk_into_general_store"],
    ),
    (
        "23b_drag_shop_list_with_finger",
        &["23_counter_E_and_buy_by_tapping"],
    ),
    (
        "24_close_shop_by_tapping",
        &["23_counter_E_and_buy_by_tapping"],
    ),
    (
        "25_walk_out_of_general_store",
        &["22_walk_into_general_store"],
    ),
    ("26_walk_into_ranch", &["25_walk_out_of_general_store"]),
    ("27_buy_chicken_at_ranch", &["26_walk_into_ranch"]),
    ("28_walk_out_of_ranch", &["26_walk_into_ranch"]),
    ("29_walk_into_blacksmith", &["28_walk_out_of_ranch"]),
    ("30_walk_out_of_blacksmith", &["29_walk_into_blacksmith"]),
    ("31_walk_into_tavern", &["30_walk_out_of_blacksmith"]),
    ("32_walk_out_of_tavern", &["31_walk_into_tavern"]),
    ("33_talk_to_ann_by_tapping_her", &["32_walk_out_of_tavern"]),
    ("34_walk_west_edge_back_to_farm", &["32_walk_out_of_tavern"]),
    (
        "35_new_chicken_is_drawn_on_the_farm",
        &["27_buy_chicken_at_ranch", "34_walk_west_edge_back_to_farm"],
    ),
    (
        "36_walk_into_farmhouse_to_cook",
        &["34_walk_west_edge_back_to_farm"],
    ),
    // A omelete leva dois ovos (do pasto e do ninho), o leite da vaca e a receita da Ann.
    (
        "37_cook_and_eat_omelet",
        &[
            "36_walk_into_farmhouse_to_cook",
            "08_milk_cow_by_tapping_it",
            "10_collect_field_egg",
            "15_collect_nest_egg",
            "33_talk_to_ann_by_tapping_her",
        ],
    ),
    (
        "38_buy_decoration_and_change_roof",
        &["03_create_farm_typed_name"],
    ),
    (
        "39_walk_out_to_see_new_roof",
        &["36_walk_into_farmhouse_to_cook"],
    ),
    (
        "40_roof_rebuilt_and_path_placed",
        &[
            "38_buy_decoration_and_change_roof",
            "39_walk_out_to_see_new_roof",
        ],
    ),
    ("41_walk_to_town_again", &["39_walk_out_to_see_new_roof"]),
    ("42_town_east_edge_to_mountain", &["41_walk_to_town_again"]),
    ("43_walk_into_cave", &["42_town_east_edge_to_mountain"]),
    ("44_mine_rocks_until_mining_level_2", &["43_walk_into_cave"]),
    (
        "45_unlock_mining_skill_by_tapping",
        &["44_mine_rocks_until_mining_level_2"],
    ),
    ("46_elevator_back_to_mountain", &["43_walk_into_cave"]),
    (
        "46b_walk_mountain_west_edge_to_town",
        &["46_elevator_back_to_mountain"],
    ),
    (
        "47_sleep_through_spring_to_summer",
        &["03_create_farm_typed_name"],
    ),
    (
        "48_walk_out_into_summer",
        &["47_sleep_through_spring_to_summer"],
    ),
    (
        "49_summer_scene_is_built",
        &[
            "47_sleep_through_spring_to_summer",
            "48_walk_out_into_summer",
        ],
    ),
    ("50_save_button", &["03_create_farm_typed_name"]),
    ("51_escape_pause_to_title", &["03_create_farm_typed_name"]),
    // Continuar confere o progresso da sessão inteira: canteiros, a galinha comprada, o
    // caminho de pedra, a receita da Ann e a habilidade de mineração.
    (
        "52_continue_from_disk",
        &[
            "50_save_button",
            "51_escape_pause_to_title",
            "05_till_plant_water_by_tapping_tiles",
            "27_buy_chicken_at_ranch",
            "33_talk_to_ann_by_tapping_her",
            "40_roof_rebuilt_and_path_placed",
            "45_unlock_mining_skill_by_tapping",
        ],
    ),
    (
        "53_resize_window_and_keep_playing",
        &["52_continue_from_disk"],
    ),
    (
        "54_import_old_2d_save_and_reform_house",
        &["52_continue_from_disk"],
    ),
    (
        "55_delete_asks_and_cancel_keeps",
        &["54_import_old_2d_save_and_reform_house"],
    ),
    ("56_delete_confirmed", &["55_delete_asks_and_cancel_keeps"]),
];

/// A primeira etapa que falhou por trás dos pré-requisitos de `name`, se algum não passou.
///
/// Percorre as dependências diretas em ordem: uma FAIL é a própria raiz; uma CASCADE devolve a
/// raiz que ela já registrou; uma que passou ou ainda não rodou é ignorada. O(dependências ×
/// resultados), com buscas lineares (poucas dezenas de etapas).
fn failed_prerequisite(results: &[StepResult], name: &str) -> Option<String> {
    let needs = NEEDS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, d)| *d)
        .unwrap_or(&[]);
    needs.iter().find_map(|need| {
        results
            .iter()
            .find(|r| r.name == *need)
            .and_then(|r| match r.status {
                Status::Pass => None,
                Status::Fail => Some(r.name.clone()),
                Status::Cascade => r.caused_by.clone(),
            })
    })
}

/// Veredito "passou" com esta descrição.
fn ok(s: impl Into<String>) -> Outcome {
    Some(Ok(s.into()))
}

/// Veredito "falhou" com este motivo.
fn fail(s: impl Into<String>) -> Outcome {
    Some(Err(s.into()))
}

/// Entrada que não faz nada (etapas que só observam ou começam no `poll`).
fn noop(_: &mut Ctx) {}

/// Mapa e posição do jogador em tiles, com uma casa decimal ("Fazenda (12.5, 10.3)"), para
/// mensagens.
fn pos(g: &Game) -> String {
    format!("{} ({:.1}, {:.1})", g.map.name(), g.px / 16.0, g.py / 16.0)
}

/// Data e hora do jogo, por exemplo "Primavera 2, 14:35" (`minutes` são minutos de jogo desde
/// a meia-noite).
fn clock(g: &Game) -> String {
    let m = g.minutes as u32;
    format!("{:?} {}, {:02}:{:02}", g.season, g.day, m / 60, m % 60)
}

/// Tile em que o jogador está (`>> 4` = divisão por 16 arredondando para baixo).
fn tile_of(g: &Game) -> (i32, i32) {
    ((g.px as i32) >> 4, (g.py as i32) >> 4)
}

/// Quantidade total de `item` na mochila, somando todos os espaços.
fn count(g: &Game, item: u16) -> u32 {
    g.inv
        .iter()
        .filter(|s| s.item == item)
        .map(|s| s.count as u32)
        .sum()
}

/// Total de peixes na mochila, somando as `FISH_COUNT` espécies.
fn fish_count(g: &Game) -> u32 {
    (0..FISH_COUNT)
        .map(|i| count(g, ITEM_FISH_BASE + i as u16))
        .sum()
}

/// Quantos tiles da fazenda estão arados.
fn tilled_count(g: &Game) -> u32 {
    g.farm_plots.iter().filter(|p| p.tilled).count() as u32
}

/// Bits W/A/S/D (`Game::input_mask`) que levam o jogador ao centro de um tile.
///
/// Um eixo por vez, como os passos de 4 vizinhos da BFS: primeiro alinha x (até 1,5 px do
/// centro), depois anda em y. Devolve 8 (D) ou 4 (A) se `|dx| > 1,5` px; senão 2 (S) se o alvo
/// está ao sul e 1 (W) caso contrário (inclusive com `dy = 0`; quem chama só usa fora da
/// tolerância).
fn steer(g: &Game, (tx, ty): (i32, i32)) -> u8 {
    let (dx, dy) = (
        (tx as f32 + 0.5) * 16.0 - g.px,
        (ty as f32 + 0.5) * 16.0 - g.py,
    );
    if dx.abs() > 1.5 {
        if dx > 0.0 {
            8
        } else {
            4
        }
    } else if dy > 0.0 {
        2
    } else {
        1
    }
}

/// Os quatro vizinhos de um tile: leste, oeste, sul, norte (sem diagonais).
fn neighbours((x, y): (i32, i32)) -> [(i32, i32); 4] {
    [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
}

/// Tiles que o corpo de um morador ou animal cobre agora (o núcleo para o jogador contra eles),
/// exceto o tile do próprio jogador.
///
/// Para cada ator no mapa atual, marca os tiles tocados por uma caixa de ±14 px na horizontal e
/// ±12 px na vertical em volta do centro (moradores: `x`, `y` já são os pés; animais: canto do
/// sprite + 8 px). Serve de `avoid` para a BFS depois de um esbarrão.
fn blocked_by_actors(g: &Game) -> HashSet<(i32, i32)> {
    let me = tile_of(g);
    let mut out = HashSet::new();
    let mut add = |cx: f32, cy: f32| {
        for ty in ((cy - 12.0) as i32 >> 4)..=((cy + 12.0) as i32 >> 4) {
            for tx in ((cx - 14.0) as i32 >> 4)..=((cx + 14.0) as i32 >> 4) {
                if (tx, ty) != me {
                    out.insert((tx, ty));
                }
            }
        }
    };
    for n in g.npcs.iter().filter(|n| n.map == g.map) {
        add(n.x, n.y);
    }
    for a in g.animals.iter().filter(|a| a.map == g.map) {
        add(a.x + 8.0, a.y + 8.0);
    }
    out
}

/// Caminho mais curto pela colisão do núcleo, do tile do jogador até um tile que satisfaça
/// `goal`, evitando os tiles de `avoid`.
///
/// Devolve os tiles do início (inclusive) ao alvo (inclusive), ou `None` se nenhum tile
/// alcançável satisfaz `goal` (ou se o jogador está fora do mapa).
///
/// Algoritmo (busca em largura sobre o grid de tiles, vizinhança de 4):
///
/// ```text
/// 1. prev[i] = MAX para todo tile; prev[início] = início; fila = [início]
/// 2. enquanto a fila não está vazia:
///      at = tira da frente
///      se goal(at): segue prev de at até o início, inverte e devolve o caminho
///      para cada vizinho n (leste, oeste, sul, norte) dentro do mapa, ainda não visitado
///      (prev[n] = MAX), sem colisão (!is_solid) e fora de avoid:
///          prev[n] = at; põe n no fim da fila
/// 3. fila vazia: None
/// ```
///
/// Como todo passo custa o mesmo (um tile), a BFS tira os tiles da fila em ordem de distância, e
/// o primeiro tile-alvo tirado está à menor distância em passos. `prev` serve ao mesmo tempo de
/// marca de "visitado" e de ponteiro para reconstruir o caminho; o índice linear é
/// `y * largura + x`. Complexidade: O(L × A) em tempo e memória por planejamento (L × A = tiles
/// do mapa, no máximo 48 × 34 na vila), com um `Vec` de L × A índices alocado por chamada.
///
/// **Por que basta aqui:** os mapas são pequenos, o custo é uniforme, o alvo pode ser um
/// predicado (qualquer tile "ao lado do cocho") e só se planeja ao começar uma caminhada, ao
/// trocar de mapa ou ao replanejar depois de travar, não a cada quadro. A* (a mesma busca
/// guiada por uma heurística, como a distância de Manhattan até um alvo único) só compensaria
/// com mapas bem maiores ou replanejamento a cada quadro; custos diferentes por terreno (preferir
/// a estrada) pediriam Dijkstra ou A* com pesos. O caminho ignora os atores (salvo os de `avoid`)
/// e trata o jogador como um ponto no centro do tile.
fn bfs(
    g: &Game,
    goal: &dyn Fn(&Game, i32, i32) -> bool,
    avoid: &HashSet<(i32, i32)>,
) -> Option<Vec<(i32, i32)>> {
    let (w, h) = g.map_dims(g.map);
    let (w, h) = (w as i32, h as i32);
    let start = tile_of(g);
    let inside = |(x, y): (i32, i32)| x >= 0 && y >= 0 && x < w && y < h;
    if !inside(start) {
        return None;
    }
    let idx = |(x, y): (i32, i32)| (y * w + x) as usize;
    let mut prev = vec![usize::MAX; (w * h) as usize];
    prev[idx(start)] = idx(start);
    let mut queue = VecDeque::from([start]);
    while let Some(at) = queue.pop_front() {
        if goal(g, at.0, at.1) {
            let mut path = vec![at];
            let mut i = idx(at);
            while i != idx(start) {
                i = prev[i];
                path.push(((i as i32) % w, (i as i32) / w));
            }
            path.reverse();
            return Some(path);
        }
        for n in neighbours(at) {
            if inside(n)
                && prev[idx(n)] == usize::MAX
                && !g.is_solid(g.map, n.0, n.1)
                && !avoid.contains(&n)
            {
                prev[idx(n)] = idx(at);
                queue.push_back(n);
            }
        }
    }
    None
}

/// Ações e utilidades das etapas: pedir toques e teclas, controlar as sub-etapas, andar.
impl Ctx<'_> {
    /// A simulação, só para leitura.
    fn g(&self) -> &Game {
        &self.sim.game
    }

    /// Pede um toque no botão que dispara `action` (entregue por `drive_journey`).
    fn tap(&mut self, action: Action) {
        self.mem.tap = Some(Tap::Button(action));
    }

    /// Pede um toque no centro do tile `t` na tela.
    fn tap_tile(&mut self, t: (i32, i32)) {
        self.mem.tap = Some(Tap::Tile(t.0, t.1));
    }

    /// Pede um toque no ponto do chão `(x, y)` em pixels da simulação.
    fn tap_sim(&mut self, x: f32, y: f32) {
        self.mem.tap = Some(Tap::Sim(x, y));
    }

    /// Encosta um dedo num botão e o desliza `by` (pixels lógicos) antes de levantá-lo.
    fn drag(&mut self, from: Action, by: Vec2) {
        self.mem.drag = Some((from, by));
        self.mem.dragging = true;
    }

    /// Pede um toque de tecla (apertar e soltar no mesmo quadro), sem texto.
    fn key(&mut self, code: KeyCode, key: Key) {
        self.mem.keys.push((code, key, None));
    }

    /// Toca `Esc`.
    fn esc(&mut self) {
        self.key(KeyCode::Escape, Key::Escape);
    }

    /// Digita `text`, um caractere por evento de tecla, como um teclado faria.
    ///
    /// Cada evento leva `KeyCode::Unidentified` (não importa qual tecla física), a tecla lógica
    /// `Key::Character` e o texto do caractere. O laço percorre as fronteiras de caractere UTF-8
    /// (`char_indices`, mais o fim do texto) para fatiar um caractere de cada vez.
    fn type_text(&mut self, text: &'static str) {
        let mut start = 0;
        for (i, _) in text
            .char_indices()
            .skip(1)
            .chain(std::iter::once((text.len(), ' ')))
        {
            let ch = &text[start..i];
            self.mem.keys.push((
                KeyCode::Unidentified(NativeKeyCode::Unidentified),
                Key::Character(ch.into()),
                Some(ch),
            ));
            start = i;
        }
    }

    /// Avança para a próxima sub-etapa depois de `wait` segundos na sub-etapa `stage`.
    ///
    /// Devolve `true` no quadro em que avançou: o padrão `if c.after(n, s) { ... }` roda o
    /// bloco uma única vez, na saída da sub-etapa `n`. É o tique da máquina de estados das
    /// etapas.
    fn after(&mut self, stage: u8, wait: f32) -> bool {
        if self.mem.stage == stage && self.t - self.mem.stage_t >= wait {
            self.next_stage();
            true
        } else {
            false
        }
    }

    /// Vai para a sub-etapa seguinte e marca o instante de entrada.
    fn next_stage(&mut self) {
        self.mem.stage += 1;
        self.mem.stage_t = self.t;
    }

    /// Se a sub-etapa atual é `stage`.
    fn in_stage(&self, stage: u8) -> bool {
        self.mem.stage == stage
    }

    /// Segundos desde o início da sub-etapa atual.
    fn stage_time(&self) -> f32 {
        self.t - self.mem.stage_t
    }

    /// Segura as teclas de movimento `mask` e diz se o jogador está parado há um tempo.
    ///
    /// "Parado" = deslocamento de menos de 0,01 px (soma dos eixos) desde o quadro anterior;
    /// devolve `true` depois de mais de 1,2 s seguidos assim (bateu em parede, cerca ou alguém).
    fn hold(&mut self, mask: u8) -> bool {
        self.mem.want_mask = mask;
        let p = (self.g().px, self.g().py);
        if (p.0 - self.mem.last_pos.0).abs() + (p.1 - self.mem.last_pos.1).abs() < 0.01 {
            self.mem.still_for += self.dt;
        } else {
            self.mem.still_for = 0.0;
        }
        self.mem.last_pos = p;
        self.mem.still_for > 1.2
    }

    /// Solta as teclas de movimento e esquece o caminho.
    fn stop(&mut self) {
        self.mem.want_mask = 0;
        self.mem.path.clear();
    }

    /// Anda por um caminho de BFS até um tile que satisfaça `goal`, dirigindo com W/A/S/D.
    ///
    /// Chamado a cada quadro pelo `poll` de uma etapa até devolver algo diferente de `Walking`.
    ///
    /// ```text
    /// 1. sem caminho (ou o mapa mudou): planeja com bfs; depois de um esbarrão
    ///    (replans > 0) evita os tiles ocupados por moradores e animais;
    ///    - sem caminho e já replanejou: alguém bloqueia a única passagem → recua
    ///      (back_off) e espera; mais de 20 s assim → Stuck;
    ///    - sem caminho de primeira → NoPath;
    /// 2. pula os pontos já alcançados (|dx| e |dy| <= 1,5 px do centro do tile). O primeiro
    ///    ponto é o próprio tile de partida: o jogador se centraliza antes de seguir, o que
    ///    evita raspar em quinas;
    /// 3. segura a tecla de `steer` até o próximo ponto; se o jogador ficou parado por mais de
    ///    1,2 s (`hold`), esbarrou em alguém: descarta o caminho para replanejar no próximo
    ///    quadro (anota o primeiro desvio; com 10 replanejamentos → Stuck);
    /// 4. caminho esgotado → solta as teclas e devolve Arrived.
    /// ```
    fn go(&mut self, goal: &dyn Fn(&Game, i32, i32) -> bool) -> Walk {
        if self.mem.path.is_empty() || self.mem.path_map != Some(self.g().map) {
            // Depois de esbarrar em alguém, planeja contornando os corpos no caminho (como um
            // jogador faria).
            let avoid = if self.mem.replans > 0 {
                blocked_by_actors(self.g())
            } else {
                HashSet::new()
            };
            match bfs(self.g(), goal, &avoid) {
                Some(p) => {
                    self.mem.path = p;
                    self.mem.path_i = 0;
                    self.mem.path_map = Some(self.g().map);
                    self.mem.still_for = 0.0;
                }
                None if self.mem.replans > 0 => {
                    // Alguém está parado na única passagem. Moradores param e olham para o
                    // jogador enquanto ele está a menos de 30 px, então recua para fora do
                    // alcance deles e dá tempo para seguirem, como um jogador faria.
                    self.mem.blocked_for += self.dt;
                    if self.mem.blocked_for > 20.0 {
                        return Walk::Stuck;
                    }
                    // Só no primeiro quadro de bloqueio (`blocked_for` ainda menor que um quadro e
                    // meio): anota uma vez.
                    if self.mem.blocked_for < self.dt * 1.5 {
                        self.mem.notes.push(format!(
                            "esperou alguém sair do caminho em {}",
                            pos(self.g())
                        ));
                    }
                    self.back_off();
                    return Walk::Walking;
                }
                None => {
                    self.mem.want_mask = 0;
                    return Walk::NoPath;
                }
            }
        }
        let (px, py) = (self.g().px, self.g().py);
        while let Some(&(tx, ty)) = self.mem.path.get(self.mem.path_i) {
            let (dx, dy) = ((tx as f32 + 0.5) * 16.0 - px, (ty as f32 + 0.5) * 16.0 - py);
            if dx.abs() <= 1.5 && dy.abs() <= 1.5 {
                self.mem.path_i += 1;
                continue;
            }
            let mask = steer(self.g(), (tx, ty));
            if !self.hold(mask) {
                return Walk::Walking;
            }
            if self.mem.replans >= 10 {
                return Walk::Stuck;
            }
            if self.mem.replans == 0 {
                self.mem.notes.push(format!(
                    "desviou de morador/animal no caminho em {}",
                    pos(self.g())
                ));
            }
            self.mem.replans += 1;
            self.mem.path.clear();
            self.mem.still_for = 0.0;
            self.mem.want_mask = 0;
            return Walk::Walking;
        }
        self.stop();
        Walk::Arrived
    }

    /// Afasta-se dos moradores a menos de 44 px (ou espera, quando já está fora do alcance).
    ///
    /// Procura com a BFS (evitando os corpos) o tile mais próximo cujo centro fica a mais de
    /// 48 px de todos esses moradores e anda um passo em direção a ele (o segundo ponto do
    /// caminho). Se o próprio tile já serve ou não há caminho, só solta as teclas.
    fn back_off(&mut self) {
        let g = self.g();
        let near: Vec<(f32, f32)> = g
            .npcs
            .iter()
            .filter(|n| n.map == g.map)
            .map(|n| (n.x, n.y))
            .filter(|&(x, y)| (x - g.px).hypot(y - g.py) < 44.0)
            .collect();
        if near.is_empty() {
            self.mem.want_mask = 0;
            return;
        }
        let clear = move |_: &Game, tx: i32, ty: i32| {
            near.iter().all(|&(x, y)| {
                ((tx as f32 * 16.0 + 8.0) - x).hypot((ty as f32 * 16.0 + 8.0) - y) > 48.0
            })
        };
        let away = bfs(g, &clear, &blocked_by_actors(g)).and_then(|p| p.get(1).copied());
        self.mem.want_mask = match away {
            Some(t) => steer(g, t),
            None => 0,
        };
    }

    /// Anda até o jogador ficar a até `within` pixels de um ponto que se move (o centro de um
    /// animal ou morador): primeiro até um tile livre perto dele, depois direto até ele, até
    /// ficar perto o bastante ou esbarrar no corpo.
    ///
    /// `target` em pixels da simulação. Devolve `None` enquanto anda, `Some(Ok(()))` ao chegar
    /// e `Some(Err(..))` depois de 8 esbarrões, de 15 s sem caminho ou se `go` travar.
    ///
    /// ```text
    /// 1. já perto (distância <= within) → para e devolve Ok;
    /// 2. empurrando (pushing): segura a tecla do eixo de maior diferença até o alvo; parado
    ///    por 1,2 s = esbarrou → volta a planejar (attempts e approach_retries + 1);
    /// 3. senão, go() até um tile cujo centro fica a até 36 px do alvo, mas fora do corpo
    ///    dele (|dx| >= 14 px ou |dy| >= 12 px); ao chegar passa a empurrar;
    ///    sem caminho: espera o alvo andar para um lugar alcançável.
    /// ```
    fn approach(&mut self, target: (f32, f32), within: f32) -> Option<Result<(), String>> {
        let (x, y) = target;
        let (px, py) = (self.g().px, self.g().py);
        if (px - x).hypot(py - y) <= within {
            self.stop();
            self.mem.pushing = false;
            return Some(Ok(()));
        }
        if self.mem.pushing {
            let (dx, dy) = (x - px, y - py);
            let mask = if dx.abs() > dy.abs() {
                if dx > 0.0 {
                    8
                } else {
                    4
                }
            } else if dy > 0.0 {
                2
            } else {
                1
            };
            if self.hold(mask) {
                // Esbarrou nele (ou numa cerca) sem chegar perto o bastante: planeja de novo.
                self.mem.pushing = false;
                self.mem.want_mask = 0;
                self.mem.attempts += 1;
                self.mem.approach_retries += 1;
                if self.mem.attempts > 8 {
                    return Some(Err(format!(
                        "não conseguiu chegar perto de ({:.1}, {:.1}) a partir de {}",
                        x / 16.0,
                        y / 16.0,
                        pos(self.g())
                    )));
                }
            }
            return None;
        }
        // Tile de parada: centro a até 36 px do alvo, mas fora da caixa do corpo (±14 px em x,
        // ±12 px em y, a mesma de `blocked_by_actors`).
        let goal = move |_: &Game, tx: i32, ty: i32| {
            let (cx, cy) = (tx as f32 * 16.0 + 8.0, ty as f32 * 16.0 + 8.0);
            (cx - x).hypot(cy - y) <= 36.0 && ((cx - x).abs() >= 14.0 || (cy - y).abs() >= 12.0)
        };
        match self.go(&goal) {
            Walk::Arrived => {
                self.mem.pushing = true;
                self.mem.still_for = 0.0;
                None
            }
            Walk::NoPath => {
                // Alvo do outro lado de uma cerca ou parede: espera ele passear até um ponto
                // alcançável.
                if self.mem.blocked_for == 0.0 {
                    self.mem.notes.push(format!(
                        "alvo fora de alcance a pé em ({:.1}, {:.1}): esperou ele se mover",
                        x / 16.0,
                        y / 16.0
                    ));
                }
                self.mem.blocked_for += self.dt;
                (self.mem.blocked_for > 15.0).then(|| {
                    Err(format!(
                        "sem caminho até ({:.1}, {:.1}) a partir de {}",
                        x / 16.0,
                        y / 16.0,
                        pos(self.g())
                    ))
                })
            }
            Walk::Stuck => Some(Err(format!(
                "travado indo até ({:.1}, {:.1}) em {}",
                x / 16.0,
                y / 16.0,
                pos(self.g())
            ))),
            Walk::Walking => None,
        }
    }

    /// Seleciona `item` na hotbar; se ele está na mochila, abre "Mochila", toca o item e depois
    /// o espaço `target` da hotbar (a troca o seleciona) e fecha a mochila.
    ///
    /// Usa as sub-etapas `base..=base + 4` e devolve `Some(Ok(()))` quando o item está na mão e
    /// a mochila fechada (meio segundo depois de fechar):
    ///
    /// ```text
    /// base:     item na hotbar (espaço < 10) → toca o espaço e pula para base + 3;
    ///           senão toca "Mochila";
    /// base + 1: após 0,7 s confere que a mochila abriu e toca o item;
    /// base + 2: após 0,5 s toca o espaço `target` da hotbar;
    /// base + 3: após 0,5 s confere o item na mão e fecha painéis abertos;
    /// base + 4: após 0,5 s → Ok.
    /// ```
    fn bring_to_hotbar(
        &mut self,
        item: u16,
        target: usize,
        base: u8,
    ) -> Option<Result<(), String>> {
        if self.in_stage(base) {
            match self.slot_of(item) {
                None => return Some(Err(format!("item {item} não está na mochila"))),
                Some(s) if s < 10 => {
                    self.tap(Action::SelectSlot(s));
                    self.mem.stage = base + 3;
                    self.mem.stage_t = self.t;
                }
                Some(_) => {
                    self.tap(Action::TogglePanel(Panel::Bag));
                    self.next_stage();
                }
            }
            return None;
        }
        if self.after(base + 1, 0.7) {
            if self.ui.panel != Some(Panel::Bag) {
                return Some(Err("toque em “Mochila I” não abriu a mochila".into()));
            }
            let Some(s) = self.slot_of(item) else {
                return Some(Err(format!("item {item} sumiu")));
            };
            self.tap(Action::InvCell(s));
            self.mem.notes.push(format!(
                "mochila: tocou o item do espaço {} e o espaço {} da hotbar",
                s + 1,
                target + 1
            ));
        }
        if self.after(base + 2, 0.5) {
            self.tap(Action::InvCell(target));
        }
        if self.in_stage(base + 3) && self.stage_time() > 0.5 {
            let g = self.g();
            if g.inv[g.selected_slot].item != item {
                return Some(Err(format!(
                    "item {item} não ficou na mão (espaço {} tem {})",
                    g.selected_slot + 1,
                    g.inv[g.selected_slot].item
                )));
            }
            if self.ui.panel.is_some() {
                self.tap(Action::CloseAll);
            }
            self.next_stage();
        }
        if self.in_stage(base + 4) {
            return (self.stage_time() > 0.5).then_some(Ok(()));
        }
        None
    }

    /// Anda até `goal` e então continua segurando `mask` (por uma porta ou para fora da borda
    /// do mapa) até o mapa virar `to`.
    ///
    /// Sub-etapa 0: `go(goal)`; 1: segura `mask`. Passa quando o mapa é `to`, a menos que a
    /// etapa já tenha começado nele (nada foi atravessado). Falha sem caminho, travado
    /// andando, ou parado por 1,2 s segurando `mask`.
    fn go_then(&mut self, goal: &dyn Fn(&Game, i32, i32) -> bool, mask: u8, to: MapId) -> Outcome {
        if self.g().map == to {
            self.stop();
            if self.mem.from == Some(to) {
                return fail(format!(
                    "o passo já começou em {} — nada foi atravessado",
                    to.name()
                ));
            }
            return ok(format!("chegou em {}", pos(self.g())));
        }
        if self.mem.stage == 0 {
            match self.go(goal) {
                Walk::Arrived => {
                    self.mem.still_for = 0.0;
                    self.next_stage();
                }
                Walk::NoPath => return fail(format!("sem caminho a partir de {}", pos(self.g()))),
                Walk::Stuck => return fail(format!("travado andando em {}", pos(self.g()))),
                Walk::Walking => {}
            }
            return None;
        }
        if self.hold(mask) {
            return fail(format!(
                "travado em {} tentando seguir até {}",
                pos(self.g()),
                to.name()
            ));
        }
        None
    }

    /// Teleporta o jogador para `(tx, ty)` em tiles: o único atalho da jornada, sempre anotado.
    fn teleport(&mut self, tx: f32, ty: f32) {
        self.sim.game.px = tx * 16.0;
        self.sim.game.py = ty * 16.0;
        self.mem
            .notes
            .push(format!("teleporte para {}", pos(&self.sim.game)));
        self.mem.still_for = 0.0;
        self.mem.last_pos = (self.sim.game.px, self.sim.game.py);
        self.mem.path.clear();
    }

    /// Primeiro espaço da mochila com `item` (e quantidade > 0).
    fn slot_of(&self, item: u16) -> Option<usize> {
        self.g()
            .inv
            .iter()
            .position(|s| s.item == item && s.count > 0)
    }

    /// Toca o espaço da hotbar (0..10) que tem `item`; erro se o item não existe ou está fora da
    /// hotbar.
    fn select(&mut self, item: u16) -> Result<(), String> {
        match self.slot_of(item) {
            Some(s) if s < 10 => {
                self.tap(Action::SelectSlot(s));
                Ok(())
            }
            Some(s) => Err(format!(
                "item {item} está no espaço {} da mochila, fora da hotbar",
                s + 1
            )),
            None => Err(format!("item {item} não está na mochila")),
        }
    }

    /// Reabre a pasta de saves da jornada do zero, para conferir o que de fato está em disco.
    fn reopened(&self) -> SaveStore {
        SaveStore::open(Some(self.dir.join("saves")))
    }
}

/// Entrada padrão das etapas de caminhada: zera a detecção de parado e solta as teclas.
fn reset(c: &mut Ctx) {
    c.mem.still_for = 0.0;
    c.mem.last_pos = (c.g().px, c.g().py);
    c.stop();
}

/// O canteiro da fazenda no tile `t` (cópia).
fn plot(g: &Game, t: (i32, i32)) -> fazendinha_wasm::types::FarmPlot {
    g.farm_plots[t.1 as usize * FARM_W + t.0 as usize]
}

/// Sementes de nabo na mochila (`ITEM_SEED_BASE` + 0).
fn seeds(g: &Game) -> u32 {
    count(g, ITEM_SEED_BASE)
}

/// Entrar a pé num interior: andar até o tile abaixo da porta `door` (tiles) e segurar W até o
/// mapa virar `inside`.
fn walk_in(name: &str, door: (i32, i32), inside: MapId, timeout: f32) -> JStep {
    step(name, timeout, reset, move |c| {
        let out = c.go_then(&move |_, x, y| (x, y) == (door.0, door.1 + 1), 1, inside);
        match out {
            Some(Ok(_)) => ok(format!(
                "Andou até a porta ({}, {}) e apertou W: entrou em {}",
                door.0,
                door.1,
                inside.name()
            )),
            other => other,
        }
    })
}

/// Sair a pé de um interior: andar até a linha do capacho (x 7..=8, y 9, livre) e segurar S
/// até o mapa virar `to`.
fn walk_out(name: &str, to: MapId, timeout: f32) -> JStep {
    step(name, timeout, reset, move |c| {
        let out = c.go_then(
            &|g, x, y| (7..=8).contains(&x) && y == 9 && !g.is_solid(g.map, x, y),
            2,
            to,
        );
        match out {
            Some(Ok(_)) => ok(format!("Saiu a pé pela porta para {}", pos(c.g()))),
            other => other,
        }
    })
}

/// Dentro de uma loja: andar até o balcão, apertar E e esperar a loja `kind`.
///
/// Sub-etapas 0..=2: segura W até parar (no balcão) ou por 4 s; 0,3 s depois toca E; 0,6 s
/// depois confere `Game::active_shop`. Devolve `Some` com o veredito no fim.
fn open_counter(c: &mut Ctx, kind: u8) -> Option<Result<(), String>> {
    if c.in_stage(0) {
        if c.hold(1) || c.stage_time() > 4.0 {
            c.mem.want_mask = 0;
            c.next_stage();
        }
        return None;
    }
    if c.after(1, 0.3) {
        c.key(KeyCode::KeyE, Key::Character("e".into()));
    }
    if c.in_stage(2) && c.stage_time() > 0.6 {
        return Some(if c.g().active_shop == kind {
            Ok(())
        } else {
            Err(format!(
                "E no balcão não abriu a loja {kind} (aberta: {}) em {}",
                c.g().active_shop,
                pos(c.g())
            ))
        });
    }
    None
}

/// O roteiro da jornada, na ordem em que as etapas rodam.
///
/// Uma sessão de jogo do título ao fim, cada etapa construindo sobre as anteriores (ver
/// `NEEDS`):
///
/// ```text
/// 01–05  título, "Iniciar jogo", criar a fazenda digitando o nome, toque na hotbar não vaza
///        para o mundo, arar/plantar/regar tocando o tile
/// 06–17  casa (entrar/sair), ordenhar a vaca, tosquiar e alimentar a ovelha, ovo do pasto,
///        celeiro e cocho, galinheiro e ninho, pescar no lago
/// 18–19  o atlas bloqueia o toque no mundo; dormir; resumo da manhã e autosave
/// 20–35  ir à vila a pé; armazém (balcão, comprar, arrastar a lista, fechar), rancho (comprar
///        galinha), ferreiro, taverna, falar com a Ann, voltar à fazenda e achar a galinha nova
/// 36–40  cozinhar e comer a omelete; comprar decoração e trocar o telhado; ver o telhado novo
///        e pôr o caminho de pedra
/// 41–46b vila → montanha → caverna; minerar até o nível 2; desbloquear a habilidade; elevador;
///        trilha de volta à vila
/// 47–49  dormir até o verão e ver a fazenda remontada com a paleta de verão
/// 50–56  salvar; pausa → título; continuar do disco; redimensionar a janela; importar um save
///        antigo do 2D e reformar a casa; apagar (cancelar e confirmar)
/// ```
///
/// Os `poll` seguem o mesmo molde: medir o "antes" em `Memory`, pedir um toque, esperar a
/// resposta da UI ou do mundo por algumas sub-etapas cronometradas (`Ctx::after`) e comparar o
/// "depois" com o esperado, devolvendo `ok` com uma frase do que foi feito ou `fail` com os
/// números observados.
fn steps() -> Vec<JStep> {
    let mut s = vec![
        // Tela de título com a pasta de saves vazia (nada carregado sozinho).
        step("01_title_screen", 5.0, noop, |c| {
            if c.t < 1.5 {
                return None;
            }
            let empty = c.store.slots().iter().all(|s| s.is_none());
            if c.ui.screen == Screen::MainMenu && c.menu.page == MenuPage::Title && empty {
                ok("Título aberto (Game::new() por trás, nada carregado); pasta de saves vazia")
            } else {
                fail(format!(
                    "tela {:?}, página {:?}, slots vazios: {empty}",
                    c.ui.screen, c.menu.page
                ))
            }
        }),
        step(
            "02_tap_start_game",
            3.0,
            |c| c.tap(Action::OpenSlots { load: false }),
            |c| {
                (c.t > 0.8).then(|| {
                    if c.menu.page == MenuPage::Slots {
                        Ok("Toque em “Iniciar jogo” abriu os 3 espaços".into())
                    } else {
                        Err(format!("página {:?}", c.menu.page))
                    }
                })
            },
        ),
        // Cria a fazenda no espaço 1: apaga o nome sugerido (30 Backspaces), digita o nome e toca
        // "Criar e começar"; confere o save em disco.
        step(
            "03_create_farm_typed_name",
            8.0,
            |c| c.tap(Action::NewInSlot(0)),
            |c| {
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
                    let Some(p) = c.store.active().cloned() else {
                        return fail("nenhum save ativo após criar");
                    };
                    c.mem.profile_id = p.id.clone();
                    return match c.store.load(&p.id) {
                    Ok(Some(_)) if c.ui.screen == Screen::Playing && p.name == "Jornada HD2D" && p.slot == 0 => ok(format!("Nome digitado no teclado; “Criar e começar” criou “{}” no espaço 1 e gravou em disco", p.name)),
                    other => fail(format!("tela {:?}, save em disco: {:?}", c.ui.screen, other.map(|g| g.is_some()))),
                };
                }
                None
            },
        ),
        step(
            "04_hotbar_tap_does_not_reach_world",
            3.0,
            |c| {
                let hoe = c.slot_of(ITEM_HOE).unwrap_or(0);
                c.mem.energy = c.g().energy;
                c.mem.count = tilled_count(c.g());
                c.sim.game.select_slot((hoe + 1) % 10);
                c.tap(Action::SelectSlot(hoe));
            },
            |c| {
                if c.t < 0.8 {
                    return None;
                }
                let g = c.g();
                let hoe = c.slot_of(ITEM_HOE).unwrap_or(0);
                if g.selected_slot == hoe
                    && g.energy == c.mem.energy
                    && tilled_count(g) == c.mem.count
                {
                    ok(format!("Toque no slot {} da hotbar selecionou a enxada sem usar a ferramenta no mundo (energia {}, canteiros {})", hoe + 1, g.energy, c.mem.count))
                } else {
                    fail(format!(
                        "slot {}, energia {} → {}, canteiros {} → {}",
                        g.selected_slot,
                        c.mem.energy,
                        g.energy,
                        c.mem.count,
                        tilled_count(g)
                    ))
                }
            },
        ),
        step(
            // Procura um tile de grama livre e clicável perto do jogador (abaixo e aos lados
            // primeiro).
            "05_till_plant_water_by_tapping_tiles",
            8.0,
            |c| {
                let g = &c.sim.game;
                let (ptx, pty) = tile_of(g);
                let target = [
                    (0, 1),
                    (1, 1),
                    (-1, 1),
                    (1, 0),
                    (-1, 0),
                    (0, 2),
                    (1, 2),
                    (-1, 2),
                ]
                .into_iter()
                .map(|(dx, dy)| (ptx + dx, pty + dy))
                .find(|&t| {
                    let p = plot(g, t);
                    g.get_tile(MapId::Farm, t.0, t.1) == 0
                        && p.obstacle == 0
                        && !p.tilled
                        && g.click_target(t.0, t.1).is_some()
                });
                c.mem.tile = target;
                c.mem.energy = g.energy;
                if let Some(t) = target {
                    c.tap_tile(t);
                }
            },
            |c| {
                let Some(t) = c.mem.tile else {
                    return fail(format!("nenhum tile livre ao alcance em {}", pos(c.g())));
                };
                if c.after(0, 0.7) {
                    if !plot(c.g(), t).tilled {
                        return fail(format!(
                            "toque no tile {t:?} não arou (retícula {:?})",
                            c.mem.reticle_at_tap
                        ));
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
                    let p = plot(c.g(), t);
                    let reticle_ok = c.mem.reticle_at_tap == Some(t);
                    return if p.tilled && p.has_crop && p.watered && reticle_ok {
                        ok(format!("Tocando o tile {t:?} na tela: arado, semeado (nabo) e regado; a retícula estava no mesmo tile; energia {} → {}", c.mem.energy, c.g().energy))
                    } else {
                        fail(format!("tile {t:?}: arado {}, cultura {}, regado {}, retícula {:?} (dedo em {:?}, chão lido {:?})", p.tilled, p.has_crop, p.watered, c.mem.reticle_at_tap, c.mem.finger_at, c.mem.cursor_at_tap))
                    };
                }
                None
            },
        ),
        walk_in("06_walk_into_farmhouse", (8, 6), MapId::Farmhouse, 12.0),
        walk_out("07_walk_out_of_farmhouse", MapId::Farm, 10.0),
    ];

    // Animais: ordenhar a vaca, tosquiar e alimentar na mão a ovelha, tocando-os.
    s.push(step("08_milk_cow_by_tapping_it", 40.0, reset, |c| {
        let Some(cow) = c
            .g()
            .animals
            .iter()
            .position(|a| a.kind == AnimalKind::Cow && a.map == MapId::Farm)
        else {
            return fail("nenhuma vaca na fazenda");
        };
        let at = {
            let a = &c.g().animals[cow];
            (a.x + 8.0, a.y + 8.0)
        };
        if c.in_stage(0) {
            c.mem.count = count(c.g(), ITEM_MILK);
        }
        // Sub-etapas 0..=4: ordenhadeira para o espaço 6 da hotbar; 5: andar até a vaca e tocá-la;
        // 6: conferir o leite.
        if c.mem.stage <= 4 {
            match c.bring_to_hotbar(ITEM_MILKER, 5, 0) {
                Some(Ok(())) => c.next_stage(),
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.in_stage(5) {
            match c.approach(at, 24.0) {
                Some(Ok(())) => {
                    c.tap_sim(at.0, at.1);
                    c.next_stage();
                }
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.after(6, 0.8) {
            let now = count(c.g(), ITEM_MILK);
            return if now == c.mem.count + 1 {
                ok(format!(
                    "Ordenhadeira na mão; andou até a vaca {} e a tocou na tela: leite {} → {now}",
                    c.g().animals[cow].name,
                    c.mem.count
                ))
            } else {
                fail(format!("leite {} → {now}", c.mem.count))
            };
        }
        None
    }));
    s.push(step("09_shear_and_hand_feed_sheep", 40.0, reset, |c| {
        let Some(sheep) = c.g().animals.iter().position(|a| a.kind == AnimalKind::Sheep && a.map == MapId::Farm) else { return fail("nenhuma ovelha na fazenda") };
        let at = {
            let a = &c.g().animals[sheep];
            (a.x + 8.0, a.y + 8.0)
        };
        if c.in_stage(0) {
            c.mem.count = count(c.g(), ITEM_WOOL);
        }
        // 0..=4: tesoura para a hotbar; 5: andar até a ovelha e tocá-la; 6: conferir a lã;
        // 7..=11: feno para a hotbar; 12: andar até a ovelha e tocá-la; 13: conferir feno e
        // afeição.
        if c.mem.stage <= 4 {
            match c.bring_to_hotbar(ITEM_SHEARS, 6, 0) {
                Some(Ok(())) => c.next_stage(),
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.in_stage(5) || c.in_stage(12) {
            match c.approach(at, 24.0) {
                Some(Ok(())) => {
                    c.tap_sim(at.0, at.1);
                    c.next_stage();
                }
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.after(6, 0.8) {
            if count(c.g(), ITEM_WOOL) != c.mem.count + 1 {
                return fail(format!("lã {} → {}", c.mem.count, count(c.g(), ITEM_WOOL)));
            }
            c.mem.gold = c.mem.count;
            c.mem.count = count(c.g(), ITEM_FODDER);
            c.mem.energy = c.g().animals[sheep].affection as i32;
            return None;
        }
        if (7..=11).contains(&c.mem.stage) {
            // O feno começa na mochila (espaço 12): leva-o para o espaço 10 da hotbar.
            match c.bring_to_hotbar(ITEM_FODDER, 9, 7) {
                Some(Ok(())) => c.next_stage(),
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.after(13, 0.8) {
            let (fodder, affection) = (count(c.g(), ITEM_FODDER), c.g().animals[sheep].affection as i32);
            return if fodder + 1 == c.mem.count && affection > c.mem.energy {
                ok(format!("Tesoura na mão: tocar a ovelha rendeu lã ({} → {}); feno levado da mochila à hotbar; tocar a ovelha a alimentou (feno {} → {fodder}, afeto {} → {affection})", c.mem.gold, c.mem.gold + 1, c.mem.count, c.mem.energy))
            } else {
                fail(format!("feno {} → {fodder}, afeto {} → {affection}", c.mem.count, c.mem.energy))
            };
        }
        None
    }));
    s.push(step("10_collect_field_egg", 12.0, reset, |c| {
        // O ovo que o estado inicial deixa no pasto (obstáculo 7 = ovo no chão).
        let egg = (35, 10);
        if c.in_stage(0) {
            if plot(c.g(), egg).obstacle != 7 {
                return fail("o ovo inicial do pasto não está em (35, 10)");
            }
            c.mem.count = count(c.g(), ITEM_EGG);
            if let Err(e) = c.select(ITEM_HOE) {
                return fail(e);
            }
            c.next_stage();
        }
        if c.in_stage(1) {
            match c
                .go(&move |g, x, y| neighbours(egg).contains(&(x, y)) && !g.is_solid(g.map, x, y))
            {
                Walk::Arrived => c.next_stage(),
                Walk::NoPath | Walk::Stuck => {
                    return fail(format!("não chegou ao ovo a partir de {}", pos(c.g())))
                }
                Walk::Walking => {}
            }
        }
        if c.in_stage(2) {
            // Um toque acerta um animal a até 14 px antes do tile: espera ele sair de cima (a
            // folga aqui é de 18 px).
            let at = (egg.0 as f32 * 16.0 + 8.0, egg.1 as f32 * 16.0 + 8.0);
            let busy = c.g().animals.iter().any(|a| {
                a.map == MapId::Farm
                    && ((a.x + 8.0 - at.0).powi(2) + (a.y + 8.0 - at.1).powi(2)).sqrt() <= 18.0
            });
            if busy {
                if c.mem.notes.is_empty() {
                    c.mem
                        .notes
                        .push("esperou um animal sair de cima do ovo".into());
                }
                return None;
            }
            c.tap_tile(egg);
            c.next_stage();
        }
        if c.after(3, 0.7) {
            let now = count(c.g(), ITEM_EGG);
            return if now == c.mem.count + 1 && plot(c.g(), egg).obstacle == 0 {
                ok(format!(
                    "Andou até o ovo no pasto e o tocou: ovos {} → {now}",
                    c.mem.count
                ))
            } else {
                fail(format!("ovos {} → {now}", c.mem.count))
            };
        }
        None
    }));
    s.push(walk_in("11_walk_into_barn", (30, 5), MapId::Barn, 14.0));
    s.push(step("12_fill_barn_trough_by_tapping", 10.0, reset, |c| {
        if c.in_stage(0) {
            c.mem.count = count(c.g(), ITEM_FODDER);
            c.mem.energy = c.g().trough_feed as i32;
            c.next_stage();
        }
        if c.in_stage(1) {
            // Tile livre ao lado de um cocho (tile 12 = `tiles::TROUGH`).
            let trough = |g: &Game, x: i32, y: i32| {
                neighbours((x, y))
                    .iter()
                    .any(|&(nx, ny)| g.get_tile(g.map, nx, ny) == 12)
                    && !g.is_solid(g.map, x, y)
            };
            match c.go(&trough) {
                Walk::Arrived => {
                    let g = c.g();
                    let me = tile_of(g);
                    let Some(&t) = neighbours(me)
                        .iter()
                        .find(|&&(x, y)| g.get_tile(g.map, x, y) == 12)
                    else {
                        return fail("cocho sumiu");
                    };
                    c.mem.tile = Some(t);
                    c.tap_tile(t);
                    c.next_stage();
                }
                Walk::NoPath | Walk::Stuck => {
                    return fail(format!("não chegou ao cocho a partir de {}", pos(c.g())))
                }
                Walk::Walking => {}
            }
        }
        if c.after(2, 0.7) {
            let (fodder, feed) = (count(c.g(), ITEM_FODDER), c.g().trough_feed as i32);
            return if fodder + 1 == c.mem.count && feed == c.mem.energy + 3 {
                ok(format!(
                    "Andou até o cocho {:?} e o tocou: ração {} → {feed}, feno {} → {fodder}",
                    c.mem.tile.unwrap(),
                    c.mem.energy,
                    c.mem.count
                ))
            } else {
                fail(format!(
                    "ração {} → {feed}, feno {} → {fodder}",
                    c.mem.energy, c.mem.count
                ))
            };
        }
        None
    }));
    s.push(walk_out("13_walk_out_of_barn", MapId::Farm, 10.0));
    s.push(walk_in("14_walk_into_coop", (36, 5), MapId::Coop, 12.0));
    s.push(step("15_collect_nest_egg", 10.0, reset, |c| {
        // Ninho do galinheiro com ovo (`coop_eggs` usa o índice linear de um interior).
        let nest = (4, 3);
        if c.in_stage(0) {
            if c.g().coop_eggs[3 * INDOOR_W + 4] == 0 {
                return fail("não há ovo no ninho (4, 3)");
            }
            c.mem.count = count(c.g(), ITEM_EGG);
            c.next_stage();
        }
        if c.in_stage(1) {
            match c.go(&move |g, x, y| {
                (x - nest.0).abs() <= 1
                    && (y - nest.1).abs() <= 1
                    && (x, y) != nest
                    && !g.is_solid(g.map, x, y)
            }) {
                Walk::Arrived => {
                    c.tap_tile(nest);
                    c.next_stage();
                }
                Walk::NoPath | Walk::Stuck => {
                    return fail(format!("não chegou ao ninho a partir de {}", pos(c.g())))
                }
                Walk::Walking => {}
            }
        }
        if c.after(2, 0.7) {
            let now = count(c.g(), ITEM_EGG);
            return if now == c.mem.count + 1 {
                ok(format!(
                    "Andou até o ninho do galinheiro e o tocou: ovos {} → {now}",
                    c.mem.count
                ))
            } else {
                fail(format!("ovos {} → {now}", c.mem.count))
            };
        }
        None
    }));
    s.push(walk_out("16_walk_out_of_coop", MapId::Farm, 10.0));

    // Pesca: lança tocando a água, fisga no '!' tocando de novo, recolhe segurando Espaço.
    s.push(step("17_fish_at_the_pond", 80.0, reset, |c| {
        // Água: tiles 3 (lago) e 16 (fonte). Sub-etapas: 0 andar até a margem (água a até 2
        // tiles) e pegar a vara; 1 lançar; 2 esperar a mordida e fisgar; 3 recolher. Até 5
        // arremessos.
        let water = |g: &Game, x: i32, y: i32| matches!(g.get_tile(g.map, x, y), 3 | 16);
        match c.mem.stage {
            0 => {
                c.mem.count = fish_count(c.g());
                let shore = move |g: &Game, x: i32, y: i32| !g.is_solid(g.map, x, y) && (-2..=2).any(|dy| (-2..=2).any(|dx| water(g, x + dx, y + dy)));
                match c.go(&shore) {
                    Walk::Arrived => {
                        if let Err(e) = c.select(ITEM_FISHING_ROD) {
                            return fail(e);
                        }
                        c.next_stage();
                    }
                    Walk::NoPath | Walk::Stuck => return fail(format!("não chegou à margem a partir de {}", pos(c.g()))),
                    Walk::Walking => {}
                }
            }
            1 if c.stage_time() > 0.6 => {
                // Lança no tile de água mais próximo.
                let g = c.g();
                let (px, py) = tile_of(g);
                let t = (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (px + dx, py + dy))).filter(|&(x, y)| water(g, x, y)).min_by_key(|&(x, y)| (x - px).abs() + (y - py).abs());
                let Some(t) = t else { return fail("sem água ao alcance") };
                c.mem.attempts += 1;
                c.mem.tile = Some(t);
                c.tap_tile(t);
                c.next_stage();
            }
            2 => {
                let mode = c.g().fishing.mode;
                if mode == FishingMode::BiteAlert {
                    // '!' sobre a boia: toca a água de novo para fisgar.
                    let t = c.mem.tile.unwrap();
                    c.tap_tile(t);
                    c.next_stage();
                } else if mode == FishingMode::Idle && c.stage_time() > 0.8 {
                    if c.mem.attempts >= 5 {
                        return fail("a boia não ficou na água em 5 arremessos");
                    }
                    c.mem.retries += 1;
                    c.mem.notes.push(format!("arremesso {}: sem fisgada (a linha saiu da água antes do '!')", c.mem.attempts));
                    c.mem.stage = 1;
                }
            }
            3 => {
                let f = c.g().fishing;
                match f.mode {
                    FishingMode::Reeling => {
                        // Observa a barra como um jogador e segura Espaço para erguê-la até o
                        // peixe (com 0,25 s de previsão da velocidade da barra).
                        let centre = f.bar_pos + f.bar_size * 0.5;
                        let lift = f.fish_pos - centre - f.bar_vel * 0.25 > 0.0;
                        c.mem.want_mask = if lift { 16 } else { 0 };
                    }
                    FishingMode::Idle if c.stage_time() > 0.3 => {
                        c.mem.want_mask = 0;
                        let now = fish_count(c.g());
                        if now > c.mem.count {
                            return ok(format!("Andou até a margem, tocou a água para arremessar, tocou de novo no '!' e segurou Espaço para recolher: peixes {} → {now} (arremesso {})", c.mem.count, c.mem.attempts));
                        }
                        if c.mem.attempts >= 5 {
                            return fail(format!("nenhum peixe em {} arremessos", c.mem.attempts));
                        }
                        c.mem.retries += 1;
                        c.mem.notes.push(format!("arremesso {}: o peixe escapou no minijogo", c.mem.attempts));
                        c.mem.stage = 1;
                        c.mem.stage_t = c.t;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        None
    }));

    s.push(step(
        // Com o atlas aberto, um toque no mundo não pode arar nem gastar energia; depois "Dormir
        // agora" leva ao dia seguinte com o resumo da manhã.
        "18_atlas_blocks_world_then_sleep",
        6.0,
        |c| {
            c.mem.day = c.g().day;
            c.tap(Action::TogglePanel(Panel::Atlas));
        },
        |c| {
            if c.after(0, 0.8) {
                if c.ui.panel != Some(Panel::Atlas) {
                    return fail("toque em “Mapa M” não abriu o atlas");
                }
                c.mem.energy = c.g().energy;
                c.mem.count = tilled_count(c.g());
                let (x, y) = tile_of(c.g());
                c.tap_tile((x, y + 1));
            }
            if c.after(1, 0.7) {
                if tilled_count(c.g()) != c.mem.count || c.g().energy != c.mem.energy {
                    return fail("toque no mundo atravessou o painel do atlas");
                }
                c.tap(Action::SleepNow);
            }
            if c.after(2, 1.5) {
                let g = c.g();
                return if g.day == c.mem.day + 1 && !g.morning_summary.is_empty() && g.map == MapId::Farmhouse {
                    ok(format!("Atlas bloqueou o toque no mundo; “Dormir agora” levou do dia {} ao {} e abriu o resumo da manhã", c.mem.day, g.day))
                } else {
                    fail(format!("dia {}, resumo vazio {}, mapa {}", g.day, g.morning_summary.is_empty(), g.map.name()))
                };
            }
            None
        },
    ));
    // Fechar o resumo da manhã; a troca de dia já gravou o save (autosave).
    s.push(step("19_morning_summary_and_autosave", 4.0, |c| c.tap(Action::DismissMorning), |c| {
        if c.t < 1.0 {
            return None;
        }
        let on_disk = c.store.load(&c.mem.profile_id.clone()).ok().flatten().map(|g| g.day);
        if c.g().morning_summary.is_empty() && on_disk == Some(c.g().day) {
            ok(format!("Toque em “Levantar da cama” fechou o resumo; autosave da troca de dia gravou o dia {}", c.g().day))
        } else {
            fail(format!("resumo aberto {}, dia em disco {:?}", !c.g().morning_summary.is_empty(), on_disk))
        }
    }));
    s.push(walk_out(
        "20_walk_out_of_farmhouse_morning",
        MapId::Farm,
        10.0,
    ));
    // Borda leste da fazenda (x = largura - 2, y = 15) → Vila.
    s.push(step("21_walk_to_town", 30.0, reset, |c| {
        let out = c.go_then(&|_, x, y| x == FARM_W as i32 - 2 && y == 15, 8, MapId::Town);
        match out {
            Some(Ok(_)) => ok(format!(
                "Atravessou a fazenda a pé até a borda leste: chegou à Vila em {}",
                pos(c.g())
            )),
            other => other,
        }
    }));
    s.push(walk_in(
        "22_walk_into_general_store",
        (10, 8),
        MapId::GeneralStore,
        14.0,
    ));
    // Balcão com E, comprar uma semente tocando "x1 (20g)" e conferir que S segurado não anda
    // com a loja aberta.
    s.push(step("23_counter_E_and_buy_by_tapping", 10.0, reset, |c| {
        if c.mem.stage < 3 {
            if let Some(r) = open_counter(c, 1) {
                if let Err(e) = r {
                    return fail(e);
                }
                let g = &c.sim.game;
                c.mem.gold = g.gold;
                c.mem.count = seeds(g);
                c.mem.last_pos = (g.px, g.py);
                c.tap(Action::BuyItem(ITEM_SEED_BASE, 1));
                c.mem.want_mask = 2; // andar precisa continuar bloqueado com a loja aberta
                c.next_stage();
            }
            return None;
        }
        if c.after(3, 1.2) {
            c.mem.want_mask = 0;
            let g = c.g();
            let now = seeds(g);
            let moved = (g.px - c.mem.last_pos.0).abs() + (g.py - c.mem.last_pos.1).abs() > 0.01;
            return if g.gold < c.mem.gold && now == c.mem.count + 1 && g.active_shop == 1 && !moved {
                ok(format!("E no balcão abriu a loja (que continua aberta); toque em “x1 (20g)” comprou: ouro {} → {}, sementes {} → {now}; S pressionado não moveu o jogador", c.mem.gold, g.gold, c.mem.count))
            } else {
                fail(format!("ouro {} → {}, sementes {} → {now}, loja {}, moveu {moved}", c.mem.gold, g.gold, c.mem.count, g.active_shop))
            };
        }
        None
    }));
    s.push(step("23b_drag_shop_list_with_finger", 14.0, noop, |c| {
        // A lista da loja é mais alta que a janela. Um dedo que encosta em "x1 (20g)" e desliza
        // para cima rola a lista (não compra); um toque então compra um item que estava fora da
        // vista; deslizar de volta para baixo volta ao topo, de novo sem comprar.
        let seed_x1 = Action::BuyItem(ITEM_SEED_BASE, 1);
        if c.in_stage(0) {
            let Some((y, max)) = c.view.scroll else { return fail("loja aberta sem coluna rolável na tela") };
            if max < 120.0 {
                return fail(format!("a lista da loja cabe na janela (rolagem máxima {max:.0}); nada para arrastar"));
            }
            let Some(target) = c.view.clipped.iter().find(|a| matches!(a, Action::BuyItem(_, 1))).cloned() else {
                return fail(format!("nenhum “x1” fora da área visível antes de arrastar ({} botões cortados)", c.view.clipped.len()));
            };
            c.mem.target = Some(target);
            c.mem.scroll_start = y;
            c.mem.gold = c.g().gold;
            c.mem.count = seeds(c.g());
            c.drag(seed_x1, Vec2::new(0.0, -340.0));
            c.next_stage();
            return None;
        }
        if c.in_stage(1) && !c.mem.dragging && c.stage_time() > 0.5 {
            let g = c.g();
            let y = c.view.scroll.map_or(0.0, |s| s.0);
            let target = c.mem.target.clone().unwrap();
            if g.gold != c.mem.gold || seeds(g) != c.mem.count || g.active_shop != 1 {
                return fail(format!("arrastar a partir de “x1 (20g)” comprou ou fechou: ouro {} → {}, sementes {} → {}, loja {}", c.mem.gold, g.gold, c.mem.count, seeds(g), g.active_shop));
            }
            if y < c.mem.scroll_start + 150.0 {
                return fail(format!("o dedo subiu 340 px e a lista rolou de {:.0} para {y:.0}", c.mem.scroll_start));
            }
            if c.view.clipped.contains(&target) {
                return fail(format!("depois de rolar até {y:.0}, {target:?} continua fora da área visível"));
            }
            let held = if let Action::BuyItem(item, _) = target { (item, count(g, item) as i32) } else { (0, 0) };
            let note = format!("lista rolada {:.0} → {y:.0} pelo dedo", c.mem.scroll_start);
            c.mem.notes.push(note);
            c.mem.scroll_start = y;
            (c.mem.variant, c.mem.energy) = held;
            c.tap(target);
            c.next_stage();
            return None;
        }
        if c.after(2, 0.8) {
            let g = c.g();
            let item = c.mem.variant;
            if count(g, item) as i32 != c.mem.energy + 1 || g.gold >= c.mem.gold {
                return fail(format!("toque em {:?} depois de rolar: item {item} {} → {}, ouro {} → {}", c.mem.target, c.mem.energy, count(g, item), c.mem.gold, g.gold));
            }
            let (gold, held) = (g.gold, count(g, item) as i32);
            c.mem.gold = gold;
            c.mem.energy = held;
            let target = c.mem.target.clone().unwrap();
            c.drag(target, Vec2::new(0.0, 900.0));
        }
        if c.in_stage(3) && !c.mem.dragging && c.stage_time() > 0.5 {
            let g = c.g();
            let y = c.view.scroll.map_or(-1.0, |s| s.0);
            let item = c.mem.variant;
            return if y.abs() < 0.5 && g.gold == c.mem.gold && count(g, item) as i32 == c.mem.energy {
                ok(format!(
                    "Dedo sobre “x1 (20g)” arrastado 340 px para cima: a lista rolou e nada foi comprado (ouro {} igual); toque em {:?}, antes fora da vista, comprou o item {item}; arrasto para baixo começando nesse botão voltou ao topo (rolagem {y:.0}) sem comprar",
                    g.gold, c.mem.target
                ))
            } else {
                fail(format!("arrasto para baixo: rolagem {y:.0} (esperado 0), ouro {} → {}, item {item} {} → {}", c.mem.gold, g.gold, c.mem.energy, count(g, item)))
            };
        }
        None
    }));
    s.push(step(
        "24_close_shop_by_tapping",
        3.0,
        |c| c.tap(Action::CloseAll),
        |c| {
            (c.t > 0.7).then(|| {
                if c.g().active_shop == 0 {
                    Ok("Toque em “Fechar (Esc)” fechou a loja".into())
                } else {
                    Err("loja não fechou".into())
                }
            })
        },
    ));
    s.push(walk_out("25_walk_out_of_general_store", MapId::Town, 10.0));
    s.push(walk_in(
        "26_walk_into_ranch",
        (10, 25),
        MapId::RanchShop,
        20.0,
    ));
    // Balcão do rancho com E; "Adotar Galinha" custa 450 de ouro e põe um animal novo no fim da
    // lista.
    s.push(step("27_buy_chicken_at_ranch", 10.0, reset, |c| {
        if c.mem.stage < 3 {
            if let Some(r) = open_counter(c, 2) {
                if let Err(e) = r {
                    return fail(e);
                }
                c.mem.gold = c.g().gold;
                c.mem.animals = c.g().animals.len();
                c.tap(Action::BuyAnimal(0));
                c.next_stage();
            }
            return None;
        }
        if c.after(3, 1.0) {
            let g = c.g();
            let new = g.animals.last().filter(|_| g.animals.len() == c.mem.animals + 1);
            return match new {
                Some(a) if a.kind == AnimalKind::Chicken && g.gold + 450 == c.mem.gold => {
                    let msg = format!("E no balcão do Rancho; toque em “Adotar Galinha (450g)”: {} foi para a fazenda; ouro {} → {}", a.name, c.mem.gold, g.gold);
                    c.tap(Action::CloseAll);
                    ok(msg)
                }
                _ => fail(format!("animais {} → {}, ouro {} → {}", c.mem.animals, g.animals.len(), c.mem.gold, g.gold)),
            };
        }
        None
    }));
    s.push(walk_out("28_walk_out_of_ranch", MapId::Town, 10.0));
    s.push(walk_in(
        "29_walk_into_blacksmith",
        (31, 8),
        MapId::Blacksmith,
        24.0,
    ));
    s.push(walk_out("30_walk_out_of_blacksmith", MapId::Town, 10.0));
    s.push(walk_in(
        "31_walk_into_tavern",
        (30, 25),
        MapId::Tavern,
        24.0,
    ));
    s.push(walk_out("32_walk_out_of_tavern", MapId::Town, 10.0));
    s.push(step("33_talk_to_ann_by_tapping_her", 45.0, reset, |c| {
        // A Ann passeia pela vila de dia e fica na taverna à noite ou com chuva: procura-a onde
        // ela estiver, a pé. Sub-etapas: 0 decidir (mesmo mapa → 1; ela na taverna → andar até
        // a porta e ir a 10); 10 entrar na taverna; 1 aproximar e tocá-la; 2 conferir o
        // diálogo e fechar com Esc; 3 conferir a receita; 4–5 sair da taverna se entrou.
        let (ann_map, ann_x, ann_y) = {
            let n = &c.g().npcs[NPC_ANN];
            (n.map, n.x, n.y)
        };
        match c.mem.stage {
            0 if ann_map == c.g().map => {
                c.mem.count = c.g().recipe_unlocks as u32;
                // Uma ferramenta na mão: com um item comum, tocar um morador daria um presente em
                // vez de conversar (`Game::click_world`).
                if let Err(e) = c.select(ITEM_HOE) {
                    return fail(e);
                }
                c.next_stage();
            }
            0 if ann_map == MapId::Tavern && c.g().map == MapId::Town => match c.go(&|_, x, y| (x, y) == (30, 26)) {
                Walk::Arrived => {
                    c.mem.variant = 1;
                    c.mem.stage = 10;
                    c.mem.still_for = 0.0;
                }
                Walk::NoPath => return fail(format!("sem caminho até a Taverna a partir de {}", pos(c.g()))),
                Walk::Stuck => return fail(format!("travado indo à Taverna em {}", pos(c.g()))),
                Walk::Walking => {}
            },
            0 => return fail(format!("Ann está em {} (jogador em {})", ann_map.name(), c.g().map.name())),
            10 => {
                if c.g().map == MapId::Tavern {
                    c.stop();
                    c.mem.notes.push(format!("às {} a Ann estava na Taverna: entrou a pé para falar com ela", clock(c.g())));
                    c.mem.stage = 0;
                } else if c.hold(1) {
                    return fail(format!("travado na porta da Taverna em {}", pos(c.g())));
                }
            }
            1 if c.stage_time() > 0.4 => match c.approach((ann_x, ann_y), 40.0) {
                Some(Ok(())) => {
                    // 6 px acima dos pés: no corpo da personagem.
                    c.tap_sim(ann_x, ann_y - 6.0);
                    c.next_stage();
                }
                Some(Err(e)) => return fail(e),
                None => {}
            },
            2 if c.stage_time() > 0.8 => {
                if c.g().active_dialogue_npc != NPC_ANN as i32 {
                    return fail(format!("toque na Ann não abriu o diálogo (diálogo {})", c.g().active_dialogue_npc));
                }
                c.esc();
                c.next_stage();
            }
            3 if c.stage_time() > 0.6 => {
                let learned = c.g().recipe_unlocks & 1 != 0 && c.mem.count & 1 == 0;
                if c.g().active_dialogue_npc >= 0 || !learned {
                    return fail(format!("diálogo {}, receitas {:b}", c.g().active_dialogue_npc, c.g().recipe_unlocks));
                }
                if c.mem.variant != 1 {
                    return ok("Tocar a Ann abriu o diálogo com retrato; ela ensinou a receita de Omelete; Esc fechou o diálogo");
                }
                c.next_stage();
            }
            4 => match c.go(&|g, x, y| (7..=8).contains(&x) && y == 9 && !g.is_solid(g.map, x, y)) {
                Walk::Arrived => {
                    c.next_stage();
                    c.mem.still_for = 0.0;
                }
                Walk::NoPath | Walk::Stuck => return fail(format!("não achou a saída da Taverna em {}", pos(c.g()))),
                Walk::Walking => {}
            },
            5 => {
                if c.g().map == MapId::Town {
                    c.stop();
                    return ok("Ann estava na Taverna; tocá-la abriu o diálogo com retrato; ela ensinou a receita de Omelete; Esc fechou o diálogo; saiu a pé de volta à Vila");
                }
                if c.hold(2) {
                    return fail(format!("travado na saída da Taverna em {}", pos(c.g())));
                }
            }
            _ => {}
        }
        None
    }));
    // Borda oeste da vila (x = 1, y = 15) → Fazenda.
    s.push(step("34_walk_west_edge_back_to_farm", 30.0, reset, |c| {
        let out = c.go_then(&|_, x, y| x == 1 && y == 15, 4, MapId::Farm);
        match out {
            Some(Ok(_)) => ok(format!(
                "Borda oeste da Vila levou à Fazenda em {}",
                pos(c.g())
            )),
            other => other,
        }
    }));
    s.push(step("35_new_chicken_is_drawn_on_the_farm", 40.0, reset, |c| {
        // A partir das 18:30 (ou com chuva) os animais se abrigam no celeiro e no galinheiro:
        // procura a galinha nova onde o jogo a pôs, a pé. A última da lista é a comprada.
        let newest = c.g().animals.len() - 1;
        let home = c.g().animals[newest].map;
        // Todos os animais deste mapa têm sprite visível e o da galinha nova está a menos de 1
        // unidade de mundo (1 tile) da posição da simulação.
        let drawn_here = |c: &Ctx| {
            let g = c.g();
            let here: Vec<usize> = g.animals.iter().enumerate().filter(|(_, a)| a.map == g.map).map(|(i, _)| i).collect();
            let drawn: Vec<usize> = c.view.animal_sprites.iter().map(|(i, _)| *i).collect();
            let near = c.view.animal_sprites.iter().find(|(i, _)| *i == newest).map(|(_, p)| {
                let a = &g.animals[newest];
                let want = sim_to_world(a.x + 8.0, a.y + 8.0);
                Vec2::new(p.x - want.x, p.z - want.z).length()
            });
            match near {
                Some(d) if here.iter().all(|i| drawn.contains(i)) && d < 1.0 => Ok(format!("{} animais em {}, todos com sprite visível; a galinha nova ({}) está desenhada a {d:.2} tile da posição da simulação", here.len(), g.map.name(), g.animals[newest].name)),
                _ => Err(format!("em {}: animais {here:?}, desenhados {drawn:?}, distância da nova {near:?}", g.map.name())),
            }
        };
        match c.mem.stage {
            0 if c.stage_time() > 1.0 => {
                if home == c.g().map {
                    return match drawn_here(c) {
                        Ok(m) => ok(m),
                        Err(e) => fail(e),
                    };
                }
                if home != MapId::Coop || c.g().map != MapId::Farm {
                    return fail(format!("galinha nova em {} (jogador em {})", home.name(), c.g().map.name()));
                }
                c.mem.notes.push(format!("às {} os animais já estavam abrigados: foi ao galinheiro", clock(c.g())));
                c.next_stage();
            }
            1 => match c.go(&|_, x, y| (x, y) == (36, 6)) {
                Walk::Arrived => {
                    c.next_stage();
                    c.mem.still_for = 0.0;
                }
                Walk::NoPath | Walk::Stuck => return fail(format!("não chegou à porta do galinheiro a partir de {}", pos(c.g()))),
                Walk::Walking => {}
            },
            2 => {
                if c.g().map == MapId::Coop {
                    c.stop();
                    c.next_stage();
                } else if c.hold(1) {
                    return fail(format!("travado na porta do galinheiro em {}", pos(c.g())));
                }
            }
            3 if c.stage_time() > 1.0 => {
                if let Err(e) = drawn_here(c) {
                    return fail(e);
                }
                c.mem.notes.push(drawn_here(c).unwrap_or_default());
                c.next_stage();
            }
            4 => match c.go(&|g, x, y| (7..=8).contains(&x) && y == 9 && !g.is_solid(g.map, x, y)) {
                Walk::Arrived => {
                    c.next_stage();
                    c.mem.still_for = 0.0;
                }
                Walk::NoPath | Walk::Stuck => return fail(format!("não achou a saída do galinheiro em {}", pos(c.g()))),
                Walk::Walking => {}
            },
            5 => {
                if c.g().map == MapId::Farm {
                    c.stop();
                    return ok("A galinha nova foi para o galinheiro com os outros animais à noite; entrou a pé e a viu desenhada na posição da simulação; saiu de volta à fazenda");
                }
                if c.hold(2) {
                    return fail(format!("travado na saída do galinheiro em {}", pos(c.g())));
                }
            }
            _ => {}
        }
        None
    }));
    s.push(walk_in(
        "36_walk_into_farmhouse_to_cook",
        (8, 6),
        MapId::Farmhouse,
        20.0,
    ));
    // Cozinha: preparar a omelete, fechar, levar o prato da mochila à hotbar e comê-lo tocando o
    // chão (fica o bônus Vigor).
    s.push(step("37_cook_and_eat_omelet", 14.0, |c| c.tap(Action::TogglePanel(Panel::Kitchen)), |c| {
        if c.after(0, 0.8) {
            if c.ui.panel != Some(Panel::Kitchen) && !c.g().kitchen_open {
                return fail("toque em “Cozinha C” não abriu a cozinha");
            }
            c.mem.count = count(c.g(), ITEM_OMELET);
            c.tap(Action::Cook(0));
        }
        if c.after(1, 0.8) {
            if count(c.g(), ITEM_OMELET) != c.mem.count + 1 {
                return fail(format!("omelete {} → {} (ovos {}, leite {})", c.mem.count, count(c.g(), ITEM_OMELET), count(c.g(), ITEM_EGG), count(c.g(), ITEM_MILK)));
            }
            c.tap(Action::CloseAll);
        }
        if c.after(2, 0.6) && (c.ui.panel.is_some() || c.g().kitchen_open) {
            return fail("“Fechar” não fechou a cozinha");
        }
        if (3..=7).contains(&c.mem.stage) {
            // O prato vai para a mochila: leva-o para o espaço 9 da hotbar.
            match c.bring_to_hotbar(ITEM_OMELET, 8, 3) {
                Some(Ok(())) => c.next_stage(),
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if c.in_stage(8) {
            let g = c.g();
            let me = tile_of(g);
            // Piso livre ao lado, que não seja balcão (8), caixa de envio (10), cocho (12), cama
            // (13) nem fogão (54): tocar ali usa o item da mão (comer).
            let floor = neighbours(me).into_iter().find(|&(x, y)| !g.is_solid(g.map, x, y) && !matches!(g.get_tile(g.map, x, y), 8 | 10 | 12 | 13 | 54));
            let Some(t) = floor else { return fail("sem piso livre ao lado") };
            c.mem.energy = g.energy;
            c.tap_tile(t);
            c.next_stage();
        }
        if c.after(9, 0.8) {
            let g = c.g();
            return if g.buff_kind == fazendinha_wasm::cooking::BUFF_VIGOR && count(g, ITEM_OMELET) == c.mem.count {
                ok(format!("Cozinha: “Preparar prato” fez a Omelete (2 ovos + leite); “Fechar”; omelete levada à mão; tocar o chão a comeu (energia {} → {}, bônus Vigor ativo)", c.mem.energy, g.energy))
            } else {
                fail(format!("bônus {}, omeletes {}", g.buff_kind, count(g, ITEM_OMELET)))
            };
        }
        None
    }));
    // Painel Decorar: 5 caminhos de pedra por 35 de ouro e o próximo estilo de telhado (0..=2).
    s.push(step("38_buy_decoration_and_change_roof", 8.0, |c| c.tap(Action::TogglePanel(Panel::Decor)), |c| {
        if c.after(0, 0.8) {
            if c.ui.panel != Some(Panel::Decor) {
                return fail("toque em “Decorar B” não abriu a decoração");
            }
            c.mem.gold = c.g().gold;
            c.mem.count = count(c.g(), ITEM_STONE_PATH);
            c.tap(Action::BuyDecor(ITEM_STONE_PATH));
        }
        if c.after(1, 0.7) {
            if count(c.g(), ITEM_STONE_PATH) != c.mem.count + 5 || c.g().gold + 35 != c.mem.gold {
                return fail(format!("caminho de pedra {} → {}, ouro {} → {}", c.mem.count, count(c.g(), ITEM_STONE_PATH), c.mem.gold, c.g().gold));
            }
            c.mem.variant = c.g().house_style as u16;
            c.tap(Action::HouseStyle((c.g().house_style + 1) % 3));
        }
        if c.after(2, 0.7) {
            if c.g().house_style as u16 == c.mem.variant {
                return fail("estilo do telhado não mudou");
            }
            c.tap(Action::CloseAll);
            return ok(format!("Decorar: comprou 5 Caminhos de Pedra (ouro {} → {}); trocou o telhado para o estilo {}", c.mem.gold, c.g().gold, c.g().house_style));
        }
        None
    }));
    s.push(walk_out("39_walk_out_to_see_new_roof", MapId::Farm, 10.0));
    // A cena da fazenda tem de ter a variante nova (`house_level * 4 + house_style`); depois leva
    // o caminho de pedra à hotbar e tenta até 6 tiles de grama perto do jogador (sub-etapas 6..12).
    s.push(step("40_roof_rebuilt_and_path_placed", 10.0, noop, |c| {
        if c.after(0, 1.0) {
            let want = c.g().house_level as u16 * 4 + c.g().house_style as u16;
            if c.view.scene_key.map(|k| k.variant) != Some(want) {
                return fail(format!("cena da fazenda com variante {:?}, esperado {want}", c.view.scene_key.map(|k| k.variant)));
            }
            c.mem.count = c.g().decorations.len() as u32;
        }
        if (1..=5).contains(&c.mem.stage) {
            match c.bring_to_hotbar(ITEM_STONE_PATH, 9, 1) {
                Some(Ok(())) => {
                    c.next_stage();
                    // Recua o relógio da sub-etapa: a primeira tentativa de pôr o caminho sai já.
                    c.mem.stage_t -= 1.0;
                }
                Some(Err(e)) => return fail(e),
                None => {}
            }
            return None;
        }
        if (6..12).contains(&c.mem.stage) && c.stage_time() > 0.6 {
            if c.g().decorations.len() > c.mem.count as usize {
                let d = c.g().decorations.last().unwrap();
                return ok(format!("A cena da fazenda foi refeita com o novo telhado (variante {}); caminho de pedra trazido à hotbar pela mochila e posto tocando a grama em ({}, {})", c.view.scene_key.unwrap().variant, d.x, d.y));
            }
            let g = c.g();
            let (px, py) = tile_of(g);
            let tries: Vec<(i32, i32)> = [(1, 1), (-1, 1), (0, 2), (1, 2), (-1, 2), (2, 1)].into_iter().map(|(dx, dy)| (px + dx, py + dy)).filter(|&(x, y)| g.get_tile(MapId::Farm, x, y) == 0 && plot(g, (x, y)).obstacle == 0 && !plot(g, (x, y)).tilled).collect();
            let Some(&t) = tries.get((c.mem.stage - 6) as usize) else { return fail(format!("nenhum tile de grama aceitou o caminho perto de {}", pos(g))) };
            c.tap_tile(t);
            c.next_stage();
        }
        None
    }));
    s.push(step("41_walk_to_town_again", 30.0, reset, |c| {
        let out = c.go_then(&|_, x, y| x == FARM_W as i32 - 2 && y == 15, 8, MapId::Town);
        match out {
            Some(Ok(_)) => ok(format!("Borda leste da Fazenda → Vila em {}", pos(c.g()))),
            other => other,
        }
    }));
    s.push(step(
        "42_town_east_edge_to_mountain",
        20.0,
        |c| {
            // Atravessar a vila inteira a pé já foi coberto (etapas 21–34): encurtado com um
            // teleporte até perto da borda leste.
            reset(c);
            if c.g().map == MapId::Town {
                c.teleport(TOWN_W as f32 - 6.5, 15.5);
            }
        },
        |c| {
            let out = c.go_then(
                &|_, x, y| x == TOWN_W as i32 - 2 && y == 15,
                8,
                MapId::Mountain,
            );
            match out {
                Some(Ok(_)) => ok(format!("Borda leste da Vila → Montanha em {}", pos(c.g()))),
                other => other,
            }
        },
    ));
    // Entrada da caverna na montanha (x = 27, y 12..=13), segurando D: andar 1 da mina.
    s.push(step("43_walk_into_cave", 20.0, reset, |c| {
        let out = c.go_then(
            &|g, x, y| x == 27 && (12..=13).contains(&y) && !g.is_solid(g.map, x, y),
            8,
            MapId::Mine,
        );
        match out {
            Some(Ok(_)) if c.g().mine_floor == 1 => ok(format!(
                "Andou pela trilha até a caverna: andar 1 ({})",
                pos(c.g())
            )),
            Some(Ok(_)) => fail(format!("andar {}", c.g().mine_floor)),
            other => other,
        }
    }));
    s.push(step(
        "44_mine_rocks_until_mining_level_2",
        90.0,
        |c| {
            reset(c);
            c.mem.broken = c.g().mine_broken;
            c.mem.count = c.g().skill_xp[3];
        },
        |c| {
            if c.g().skill_level(3) >= 2 {
                c.stop();
                return ok(format!("Picareta na hotbar; andou até {} rochas e as tocou até quebrar: XP de mineração {} → {} (nível 2, +1 ponto)", c.g().mine_broken - c.mem.broken, c.mem.count, c.g().skill_xp[3]));
            }
            // Rochas quebráveis da mina: 43 rocha, 44 veio de minério, 45 de gema, 46 de cristal.
            // Sub-etapas: 0 pegar a picareta; 1 andar até ao lado de uma rocha; 2 tocá-la a cada
            // 0,4 s (até 6 toques) até sumir e voltar a 1. Passa quando a mineração (habilidade
            // 3) chega ao nível 2.
            let rock = |g: &Game, x: i32, y: i32| (43..=46).contains(&g.get_tile(MapId::Mine, x, y));
            match c.mem.stage {
                0 => {
                    if let Err(e) = c.select(ITEM_PICKAXE) {
                        return fail(e);
                    }
                    c.next_stage();
                }
                1 if c.stage_time() > 0.5 => match c.go(&move |g, x, y| !g.is_solid(g.map, x, y) && neighbours((x, y)).iter().any(|&(nx, ny)| rock(g, nx, ny))) {
                    Walk::Arrived => {
                        let g = c.g();
                        let me = tile_of(g);
                        c.mem.tile = neighbours(me).into_iter().find(|&(x, y)| rock(g, x, y));
                        c.mem.attempts = 0;
                        c.next_stage();
                    }
                    Walk::NoPath => return fail("nenhuma rocha alcançável no andar"),
                    Walk::Stuck => return fail(format!("travado em {}", pos(c.g()))),
                    Walk::Walking => {}
                },
                2 if c.stage_time() > 0.4 => {
                    let Some(t) = c.mem.tile else { return fail("sem rocha alvo") };
                    if !rock(c.g(), t.0, t.1) {
                        c.mem.stage = 1;
                        c.mem.stage_t = c.t;
                    } else if c.mem.attempts >= 6 {
                        return fail(format!("6 toques não quebraram a rocha {t:?}"));
                    } else {
                        c.mem.attempts += 1;
                        c.tap_tile(t);
                        c.mem.stage_t = c.t;
                    }
                }
                _ => {}
            }
            None
        },
    ));
    // Habilidades → aba Mineração (3) → nó 8 ("Olho de Garimpeiro"), gastando um ponto.
    s.push(step("45_unlock_mining_skill_by_tapping", 6.0, |c| c.tap(Action::TogglePanel(Panel::Skills)), |c| {
        if c.after(0, 0.8) {
            if c.ui.panel != Some(Panel::Skills) {
                return fail("toque em “Habilidades H” não abriu o painel");
            }
            c.mem.count = c.g().skill_points as u32;
            c.tap(Action::SkillTab(3));
        }
        if c.after(1, 0.6) {
            c.tap(Action::UnlockNode(8));
        }
        if c.after(2, 0.8) {
            let g = c.g();
            if g.has_node(8) && g.skill_points as u32 + 1 == c.mem.count {
                let msg = format!("Habilidades → aba Mineração → “Olho de Garimpeiro” desbloqueado (pontos {} → {})", c.mem.count, g.skill_points);
                c.tap(Action::CloseAll);
                return ok(msg);
            }
            return fail(format!("nó 8: {}, pontos {} → {}", g.has_node(8), c.mem.count, g.skill_points));
        }
        None
    }));
    s.push(step(
        "46_elevator_back_to_mountain",
        5.0,
        |c| c.tap(Action::TogglePanel(Panel::MineLift)),
        |c| {
            if c.after(0, 0.8) {
                if c.ui.panel != Some(Panel::MineLift) {
                    return fail("toque em “Mina G” não abriu o elevador");
                }
                c.tap(Action::MineTravel(0));
            }
            if c.after(1, 1.4) {
                return if c.g().map == MapId::Mountain && c.ui.panel.is_none() {
                    ok(format!(
                        "Toque em “Voltar à Montanha da Mina” → {}",
                        pos(c.g())
                    ))
                } else {
                    fail(format!(
                        "mapa {}, painel {:?}",
                        c.g().map.name(),
                        c.ui.panel
                    ))
                };
            }
            None
        },
    ));
    s.push(step(
        "46b_walk_mountain_west_edge_to_town",
        40.0,
        reset,
        |c| {
            let out = c.go_then(&|_, x, y| x == 1 && y == 15, 4, MapId::Town);
            match out {
                Some(Ok(_)) => ok(format!(
                    "Trilha da Montanha até a borda oeste → Vila em {}",
                    pos(c.g())
                )),
                other => other,
            }
        },
    ));
    s.push(step("47_sleep_through_spring_to_summer", 150.0, reset, |c| {
        // Repete atlas → "Dormir agora" → "Levantar da cama" até a estação virar. A sub-etapa
        // cicla de 3 em 3 (`stage % 3`) e volta a 0 depois de 120 para não estourar o `u8`.
        if c.g().season == Season::Verao && c.g().morning_summary.is_empty() && c.ui.panel.is_none() {
            let mut kinds = c.mem.weathers.clone();
            kinds.sort();
            kinds.dedup();
            return ok(format!("{} noites dormidas pelo atlas até o Verão (dia {}); climas vistos ao acordar: {}", c.mem.weathers.len(), c.g().day, kinds.join(", ")));
        }
        match c.mem.stage % 3 {
            0 if c.stage_time() > 0.5 => {
                c.tap(Action::TogglePanel(Panel::Atlas));
                c.next_stage();
            }
            1 if c.stage_time() > 0.6 => {
                c.mem.day = c.g().day;
                c.tap(Action::SleepNow);
                c.next_stage();
            }
            2 if c.stage_time() > 1.0 => {
                if c.g().morning_summary.is_empty() {
                    return fail(format!("sem resumo da manhã após dormir no dia {}", c.mem.day));
                }
                let w = format!("{:?}", c.g().weather);
                c.mem.weathers.push(w);
                c.tap(Action::DismissMorning);
                c.next_stage();
                if c.mem.stage > 120 {
                    c.mem.stage = 0;
                }
            }
            _ => {}
        }
        None
    }));
    s.push(walk_out("48_walk_out_into_summer", MapId::Farm, 10.0));
    s.push(step("49_summer_scene_is_built", 3.0, noop, |c| {
        (c.t > 1.0).then(|| match c.view.scene_key {
            Some(k) if k.season == Season::Verao as u8 && k.map == MapId::Farm as u8 => {
                Ok("A fazenda foi remontada com a paleta de Verão".into())
            }
            k => Err(format!("cena {k:?}")),
        })
    }));
    s.push(step("50_save_button", 3.0, |c| c.tap(Action::SaveNow), |c| {
        if c.t < 0.9 {
            return None;
        }
        let g = &c.sim.game;
        c.mem.day = g.day;
        c.mem.gold = g.gold;
        match c.store.load(&c.mem.profile_id.clone()) {
            Ok(Some(d)) if d.map == g.map && d.day == g.day && d.gold == g.gold && d.season == g.season && d.house_style == g.house_style && d.has_node(8) => ok(format!("Toque em “Salvar” gravou {}, dia {} do Verão, ouro {}, telhado e habilidade", d.map.name(), d.day, d.gold)),
            Ok(Some(d)) => fail(format!("em disco: mapa {}, dia {}, ouro {}", d.map.name(), d.day, d.gold)),
            other => fail(format!("falha ao ler: {:?}", other.err())),
        }
    }));
    s.push(step(
        "51_escape_pause_to_title",
        4.0,
        |c| c.esc(),
        |c| {
            if c.after(0, 0.7) {
                if c.ui.screen != Screen::Paused {
                    return fail(format!("Esc não pausou (tela {:?})", c.ui.screen));
                }
                c.tap(Action::ToMenu);
            }
            if c.after(1, 0.9) {
                return if c.ui.screen == Screen::MainMenu && c.menu.page == MenuPage::Title {
                    ok("Esc abriu a pausa; “Sair para o menu principal” salvou e voltou ao título")
                } else {
                    fail(format!("tela {:?}", c.ui.screen))
                };
            }
            None
        },
    ));
    s.push(step(
        "52_continue_from_disk",
        5.0,
        |c| {
            // Reabre a pasta do zero: o índice de espaços e o save precisam vir do disco.
            *c.store = c.reopened();
            c.sim.game = Game::new();
            c.sim.epoch += 1;
            c.mem.notes.push("SaveStore reaberto do disco e Game zerado antes de continuar".into());
        },
        |c| {
            if c.after(0, 0.6) {
                c.tap(Action::Continue);
            }
            if c.after(1, 1.4) {
                let g = c.g();
                let kept = g.farm_plots.iter().any(|p| p.tilled) && g.has_node(8) && g.animals.len() == 4 && g.decorations.len() == 1 && g.recipe_unlocks & 1 != 0;
                return if c.ui.screen == Screen::Playing && g.day == c.mem.day && g.gold == c.mem.gold && g.season == Season::Verao && kept {
                    ok(format!("Toque em “Continuar” restaurou dia {} do Verão, ouro {}, canteiros, 4 animais, caminho de pedra, receita e habilidade", g.day, g.gold))
                } else {
                    fail(format!("tela {:?}, dia {}, ouro {}, estação {:?}, progresso mantido {kept}", c.ui.screen, g.day, g.gold, g.season))
                };
            }
            None
        },
    ));
    // 1280×720 → 1024×640 → 1600×900: confere a escala da UI (0,8, 0,7, 1,0, de
    // `ui::ui_scale_system`), toques em botões e a retícula num tile tocado na janela pequena.
    s.push(step("53_resize_window_and_keep_playing", 10.0, |c| c.mem.resize = Some(Vec2::new(1280.0, 720.0)), |c| {
        if c.after(0, 1.2) {
            if (c.view.ui_scale - 0.8).abs() > 0.01 || (c.view.window - Vec2::new(1280.0, 720.0)).length() > 1.0 {
                return fail(format!("1280×720: janela {:?}, escala da UI {}", c.view.window, c.view.ui_scale));
            }
            c.tap(Action::TogglePanel(Panel::Bag));
        }
        if c.after(1, 0.7) {
            if c.ui.panel != Some(Panel::Bag) {
                return fail("em 1280×720 o toque em “Mochila I” não abriu a mochila");
            }
            c.tap(Action::CloseAll);
        }
        if c.after(2, 0.6) {
            if c.ui.panel.is_some() {
                return fail("em 1280×720 o toque em “Fechar (Esc)” não fechou a mochila");
            }
            c.mem.resize = Some(Vec2::new(1024.0, 640.0));
        }
        if c.after(3, 1.2) {
            if (c.view.ui_scale - 0.7).abs() > 0.01 || (c.view.window - Vec2::new(1024.0, 640.0)).length() > 1.0 {
                return fail(format!("1024×640: janela {:?}, escala da UI {}", c.view.window, c.view.ui_scale));
            }
            let hoe = c.slot_of(ITEM_HOE).unwrap_or(0);
            c.tap(Action::SelectSlot(hoe));
        }
        if c.after(4, 0.6) {
            let (x, y) = tile_of(c.g());
            c.mem.tile = Some((x + 1, y + 1));
            c.tap_tile((x + 1, y + 1));
        }
        if c.after(5, 0.6) {
            if c.mem.reticle_at_tap != c.mem.tile {
                return fail(format!("1024×640: toque no tile {:?} pôs a retícula em {:?} (dedo em {:?}, chão lido {:?}, janela {:?})", c.mem.tile, c.mem.reticle_at_tap, c.mem.finger_at, c.mem.cursor_at_tap, c.view.window));
            }
            c.mem.resize = Some(Vec2::new(1600.0, 900.0));
        }
        if c.after(6, 1.2) {
            return if (c.view.ui_scale - 1.0).abs() < 0.01 { ok("1280×720 (UI 0,8×, mochila aberta por toque) → 1024×640 (UI 0,7×, retícula no tile tocado) → 1600×900 (UI 1,0×)") } else { fail(format!("de volta a 1600×900: escala {}", c.view.ui_scale)) };
        }
        None
    }));
    s.push(step(
        "54_import_old_2d_save_and_reform_house",
        14.0,
        |c| {
            // Um save como a primeira versão 2D o gravava: sem as seções de habilidades, mina,
            // estruturas, casa, cozinha e decoração.
            let mut old = Game::new();
            old.gold = 777;
            old.day = 5;
            let text: Vec<String> = old.export_save().lines().filter(|l| !["SKILLS|", "MINE|", "STRUCTS", "HOUSE|", "COOK|", "DECOR"].iter().any(|p| l.starts_with(p))).map(str::to_string).collect();
            let dir = c.dir.join("saves").join("importar");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("fazenda_antiga.faz"), text.join("\n"));
            c.mem.notes.push("save antigo (sem SKILLS/MINE/STRUCTS/HOUSE/COOK/DECOR) posto em saves/importar/".into());
            c.esc();
        },
        |c| {
            if c.after(0, 0.7) {
                c.tap(Action::ToMenu);
            }
            if c.after(1, 0.9) {
                c.tap(Action::ImportSave);
            }
            if c.after(2, 0.9) {
                let Some(p) = c.store.slots().iter().flatten().find(|s| s.profile.name == "fazenda antiga").map(|s| s.profile.id.clone()) else { return fail(format!("“Importar save (.faz)” não criou o espaço (mensagem {:?})", c.menu.message)) };
                c.mem.imported_id = p;
                c.tap(Action::OpenSlots { load: true });
            }
            if c.after(3, 0.7) {
                c.tap(Action::PlaySlot(c.mem.imported_id.clone()));
            }
            if c.after(4, 1.2) {
                let g = c.g();
                if !(c.ui.screen == Screen::Playing && g.gold == 777 && g.day == 5 && g.recipe_unlocks == 0 && g.house_level == 0 && g.mine_deepest == 1 && g.skill_points == 0) {
                    return fail(format!("tela {:?}, ouro {}, dia {}, casa {}, receitas {}", c.ui.screen, g.gold, g.day, g.house_level, g.recipe_unlocks));
                }
                if g.map != MapId::Farm {
                    return fail(format!("o save antigo abriu em {} (esperado: Fazenda)", g.map.name()));
                }
                // Com os 777 de ouro da fazenda antiga, a reforma da casa cabe no orçamento:
                // faz tocando.
                c.tap(Action::TogglePanel(Panel::Decor));
            }
            if c.after(5, 0.8) {
                if c.ui.panel != Some(Panel::Decor) {
                    return fail("toque em “Decorar B” não abriu a decoração");
                }
                c.tap(Action::UpgradeHouse);
            }
            if c.after(6, 0.8) {
                if c.g().house_level != 1 || c.g().gold != 477 {
                    return fail(format!("“Reformar (300g)”: casa nível {}, ouro {}", c.g().house_level, c.g().gold));
                }
                c.tap(Action::CloseAll);
            }
            if c.after(7, 1.0) {
                let want = 4 + c.g().house_style as u16;
                return match c.view.scene_key {
                    Some(k) if k.map == MapId::Farm as u8 && k.variant == want => ok(format!("Título → “Importar save (.faz)” leu o save antigo do 2D; “Jogar” abriu-o com ouro 777, dia 5 e casa, mina, receitas e habilidades nos valores iniciais; Decorar → “Reformar (300g)”: casa nível 1, ouro 477, fazenda remontada (variante {want})")),
                    k => fail(format!("cena após a reforma: {k:?}, esperado variante {want}")),
                };
            }
            None
        },
    ));
    // Esc → título → espaços → "Apagar save" pede confirmação → "Cancelar" mantém o save.
    s.push(step(
        "55_delete_asks_and_cancel_keeps",
        6.0,
        |c| c.esc(),
        |c| {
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
                let still = c.store.slots()[0].is_some()
                    && c.reopened()
                        .load(&c.mem.profile_id)
                        .ok()
                        .flatten()
                        .is_some();
                return if c.ui.confirm.is_none() && still {
                    ok("“Apagar save” pediu confirmação; “Cancelar” manteve o save em disco")
                } else {
                    fail("save sumiu após cancelar")
                };
            }
            None
        },
    ));
    // "Sim, apagar" remove a fazenda criada do índice e do disco e preserva a importada.
    s.push(step("56_delete_confirmed", 4.0, |c| c.tap(Action::AskDelete(c.mem.profile_id.clone())), |c| {
        if c.after(0, 0.7) {
            if c.ui.confirm.is_none() {
                return fail("confirmação não apareceu");
            }
            c.tap(Action::ConfirmYes);
        }
        if c.after(1, 1.0) {
            let mut reopened = c.reopened();
            let gone = c.store.slots()[0].is_none() && reopened.slots()[0].is_none() && !matches!(reopened.load(&c.mem.profile_id), Ok(Some(_)));
            let other_kept = reopened.load(&c.mem.imported_id).ok().flatten().is_some();
            return if gone && other_kept { ok("“Sim, apagar” removeu a fazenda do índice e do disco (confirmado reabrindo a pasta); a fazenda importada continuou intacta") } else { fail(format!("apagada {gone}, importada intacta {other_kept}")) };
        }
        None
    }));
    s
}

/// Teclas do Bevy para os bits de tecla segurada: (bit, código físico, texto da tecla lógica).
const HELD_KEYS: [(u8, KeyCode, &str); 5] = [
    (1, KeyCode::KeyW, "w"),
    (2, KeyCode::KeyS, "s"),
    (4, KeyCode::KeyA, "a"),
    (8, KeyCode::KeyD, "d"),
    (16, KeyCode::Space, " "),
];

/// Conduz a jornada: um quadro da etapa atual e a entrega dos toques e teclas pedidos.
///
/// Sistema de `Update`, no último grupo da cadeia de `main.rs`. Parâmetros do Bevy: `Commands`
/// (capturas de tela), `ResMut` dos recursos que as etapas leem e mudam, uma tupla de `Res`
/// (agrupar em tupla é uma forma de passar mais parâmetros como um só), consultas ao ECS
/// (janela, câmera, botões da UI, sprites de animal, colunas roláveis), `MessageWriter` para
/// injetar `TouchInput`, `KeyboardInput` e `AppExit`, e `MessageReader` para ouvir foco e
/// mouse real da janela.
///
/// Por quadro:
///
/// ```text
/// 1. registra o ambiente (mouse real, janela sem tamanho, foco perdido; ao recuperar o foco,
///    reaperta as teclas seguradas e anota uma tentativa extra);
/// 2. espera o pré-aquecimento de shaders (ui.loading);
/// 3. se há um dedo encostado de um toque simples: lê a retícula e o ponto do chão que o jogo
///    entendeu e levanta o dedo (o próximo toque espera um quadro);
/// 4. fim do roteiro: grava o relatório, espera 1,5 s e sai (código 1 se algo não passou);
/// 5. monta a `View` e o `Ctx`; primeiro quadro da etapa → zera os controles e roda `enter`;
///    senão roda `poll` (sem veredito: erro de toque ou tempo esgotado viram falha);
/// 6. aplica um redimensionamento pedido;
/// 7. teclas seguradas: manda só as que mudaram (com veredito, solta tudo);
/// 8. teclas de um toque: aperta e solta;
/// 9. arrasto: encosta no botão e depois desliza por DRAG_FRAMES quadros até levantar;
/// 10. toque: projeta o alvo (botão, tile ou ponto) para a tela e encosta o dedo; botões
///     ausentes esperam até TAP_WAIT_FRAMES quadros;
/// 11. com veredito: anexa as notas, decide PASS/FAIL/CASCADE, loga, pede a captura
///     `shots/<etapa>.png` e passa à próxima etapa.
/// ```
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn drive_journey(
    mut commands: Commands,
    mut journey: ResMut<Journey>,
    mut sim: ResMut<SimResource>,
    mut ui: ResMut<UiState>,
    mut menu: ResMut<MenuState>,
    mut store: ResMut<SaveStore>,
    (hover, ui_scale, active, time): (Res<Hover>, Res<UiScale>, Res<ActiveScene>, Res<Time<Real>>),
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    buttons: Query<(
        &UiButton,
        &UiGlobalTransform,
        &InheritedVisibility,
        Option<&CalculatedClip>,
    )>,
    animals: Query<(&AnimalSprite, &GlobalTransform, &InheritedVisibility)>,
    columns: Query<(&ScrollPosition, &ComputedNode, &InheritedVisibility), With<UiScroll>>,
    (mut touch_out, mut key_out, mut exit): (
        MessageWriter<TouchInput>,
        MessageWriter<KeyboardInput>,
        MessageWriter<AppExit>,
    ),
    (mut focus_in, mut cursor_in, mut mouse_in): (
        MessageReader<WindowFocused>,
        MessageReader<CursorMoved>,
        MessageReader<MouseButtonInput>,
    ),
) {
    let Some(dir) = journey.dir.clone() else {
        return;
    };
    let Ok((window_entity, mut window)) = windows.single_mut() else {
        return;
    };
    let j = &mut *journey;
    // A parte do ambiente: janela minimizada, foco tomado por outro app, uma mão no mouse.
    // Contada para a etapa em curso, para o relatório separá-la de defeitos.
    j.env.os_mouse_events += (cursor_in.read().count() + mouse_in.read().count()) as u32;
    if window.physical_width() == 0 || window.physical_height() == 0 {
        j.env.unsized_frames += 1;
    }
    for f in focus_in.read() {
        if !f.focused {
            j.env.focus_lost += 1;
            j.focus_gone = true;
        } else if j.focus_gone {
            j.focus_gone = false;
            // O sistema soltou as teclas que a jornada segurava: aperta de novo, como faria um
            // jogador cuja janela voltou, e diz isso no relatório da etapa.
            if j.held_mask != 0 {
                for (bit, code, ch) in HELD_KEYS {
                    if j.held_mask & bit != 0 {
                        key_out.write(KeyboardInput {
                            key_code: code,
                            logical_key: Key::Character(ch.into()),
                            state: ButtonState::Pressed,
                            text: None,
                            repeat: false,
                            window: window_entity,
                        });
                    }
                }
                j.mem.retries += 1;
                j.mem.notes.push(
                    "a janela perdeu o foco: as teclas seguradas foram pressionadas de novo".into(),
                );
            }
        }
    }
    // A jornada começa na tela de título, depois do pré-aquecimento de shaders.
    if ui.loading.is_some() {
        return;
    }
    let now = Instant::now();
    if j.window_at_start.is_none() {
        j.window_at_start = Some((window.physical_width(), window.physical_height()));
    }

    // Lê a retícula no quadro em que o toque anterior foi processado e então levanta o dedo. Um
    // botão dispara quando o dedo levanta (um toque no mundo age já ao encostar), então o
    // próximo toque espera um quadro pela resposta da tela (um dedo não levanta e encosta de
    // novo no mesmo instante). A posição do levantar não importa para a UI, que lembra o botão
    // em que o dedo encostou.
    let mut lifted = false;
    if j.touch_down {
        if j.mem.reticle_at_tap.is_none() {
            j.mem.reticle_at_tap = hover.tile;
            j.mem.cursor_at_tap = hover.cursor_sim;
        }
        touch_out.write(TouchInput {
            phase: TouchPhase::Ended,
            position: Vec2::ZERO,
            window: window_entity,
            force: None,
            id: j.touch_id,
        });
        j.touch_down = false;
        lifted = true;
    }

    if let Some(at) = j.exit_at {
        if now >= at {
            let failed = j.results.iter().any(|r| r.status != Status::Pass);
            exit.write(if failed {
                AppExit::from_code(1)
            } else {
                AppExit::Success
            });
            j.dir = None;
        }
        return;
    }
    if j.index >= j.steps.len() {
        write_report(j, &dir);
        j.exit_at = Some(now + std::time::Duration::from_millis(1500));
        return;
    }

    // Coluna rolável: deslocamento atual e máximo, `(conteúdo - visível)` convertido de pixels
    // físicos para pixels de UI. Botões cortados: o centro fica fora do retângulo de recorte.
    let view = View {
        animal_sprites: animals
            .iter()
            .filter(|(_, _, v)| v.get())
            .map(|(a, tf, _)| (a.index, tf.translation()))
            .collect(),
        ui_scale: ui_scale.0,
        scene_key: active.key,
        window: Vec2::new(window.width(), window.height()),
        scroll: columns
            .iter()
            .find(|(_, _, v)| v.get())
            .map(|(pos, node, _)| {
                (
                    pos.0.y,
                    ((node.content_size.y - node.size.y) * node.inverse_scale_factor).max(0.0),
                )
            }),
        clipped: buttons
            .iter()
            .filter(|(b, tf, vis, clip)| {
                vis.get() && b.enabled && clip.is_some_and(|c| !c.contains_point(tf.translation))
            })
            .map(|(b, _, _, _)| b.action.clone())
            .collect(),
    };
    // Segundos reais desde a entrada da etapa (no quadro de entrada, ainda os da etapa anterior;
    // o `enter` não os usa).
    let elapsed = j
        .started
        .map(|s| now.duration_since(s).as_secs_f32())
        .unwrap_or(0.0);
    let mut cx = Ctx {
        sim: &mut sim,
        ui: &mut ui,
        menu: &mut menu,
        store: &mut store,
        mem: &mut j.mem,
        view: &view,
        dir: &dir,
        dt: time.delta_secs(),
        t: elapsed,
    };
    let mut outcome = None;
    if !j.entered {
        cx.mem.stage = 0;
        cx.mem.stage_t = 0.0;
        cx.mem.attempts = 0;
        cx.mem.tap_error = None;
        cx.mem.replans = 0;
        cx.mem.blocked_for = 0.0;
        cx.mem.pushing = false;
        cx.mem.approach_retries = 0;
        cx.mem.retries = 0;
        cx.mem.from = Some(cx.sim.game.map);
        (j.steps[j.index].enter)(&mut cx);
        j.entered = true;
        j.started = Some(now);
        j.env = EnvLog::default();
    } else {
        outcome = (j.steps[j.index].poll)(&mut cx);
        if outcome.is_none() {
            if let Some(e) = cx.mem.tap_error.take() {
                outcome = Some(Err(e));
            } else if elapsed > j.steps[j.index].timeout {
                outcome = Some(Err(format!(
                    "tempo esgotado ({:.0} s) em {}",
                    j.steps[j.index].timeout,
                    pos(&cx.sim.game)
                )));
            }
        }
    }

    // Mudanças de tamanho da janela, como um jogador arrastando a borda faria.
    if let Some(size) = j.mem.resize.take() {
        window.resolution.set(size.x, size.y);
    }

    // Teclas seguradas: aperta/solta só o que mudou (como um jogador segurando teclas).
    let want = if outcome.is_some() {
        0
    } else {
        j.mem.want_mask
    };
    for (bit, code, ch) in HELD_KEYS {
        let (had, has) = (j.held_mask & bit != 0, want & bit != 0);
        if had != has {
            key_out.write(KeyboardInput {
                key_code: code,
                logical_key: Key::Character(ch.into()),
                state: if has {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                },
                text: None,
                repeat: false,
                window: window_entity,
            });
        }
    }
    j.held_mask = want;

    // Teclas de um toque e texto digitado: aperta e solta.
    for (code, key, text) in j.mem.keys.drain(..) {
        key_out.write(KeyboardInput {
            key_code: code,
            logical_key: key.clone(),
            state: ButtonState::Pressed,
            text: text.map(Into::into),
            repeat: false,
            window: window_entity,
        });
        key_out.write(KeyboardInput {
            key_code: code,
            logical_key: key,
            state: ButtonState::Released,
            text: None,
            repeat: false,
            window: window_entity,
        });
    }

    // Toques: põe um dedo na posição do alvo na tela (pixels lógicos). `UiGlobalTransform` está
    // em pixels físicos, por isso a divisão pelo fator de escala da janela; entre botões iguais
    // vale o da camada mais alta.
    let scale = window.scale_factor();
    let button_point = |action: &Action| {
        buttons
            .iter()
            .filter(|(b, _, vis, _)| vis.get() && b.enabled && &b.action == action)
            .max_by_key(|(b, _, _, _)| b.layer)
            .ok_or_else(|| {
                if buttons
                    .iter()
                    .any(|(b, _, vis, _)| vis.get() && &b.action == action)
                {
                    format!("botão {action:?} está na tela, mas desabilitado")
                } else {
                    format!("botão {action:?} não está visível na tela")
                }
            })
            .and_then(|(_, tf, _, clip)| match clip {
                Some(c) if !c.contains_point(tf.translation) => Err(format!(
                    "botão {action:?} está fora da área visível do painel (precisa rolar)"
                )),
                _ => Ok(tf.translation / scale),
            })
    };
    // Arrastos: dedo encosta num botão, desliza ao longo de DRAG_FRAMES quadros (interpolação
    // linear de `start` a `start + by`) e levanta onde terminou.
    let pending_drag = if lifted { None } else { j.mem.drag.take() };
    if let Some((from, by)) = pending_drag {
        match button_point(&from) {
            Ok(p) => {
                j.tap_waits = 0;
                j.touch_id += 1;
                j.mem.finger_at = Some(p);
                touch_out.write(TouchInput {
                    phase: TouchPhase::Started,
                    position: p,
                    window: window_entity,
                    force: None,
                    id: j.touch_id,
                });
                j.drag = Some((p, by, 0));
            }
            Err(_) if j.tap_waits < TAP_WAIT_FRAMES => {
                j.tap_waits += 1;
                j.mem.drag = Some((from, by));
            }
            Err(e) => {
                j.tap_waits = 0;
                j.mem.dragging = false;
                j.mem.tap_error = Some(e);
            }
        }
    } else if let Some((start, by, frame)) = j.drag.as_mut() {
        *frame += 1;
        let at = *start + *by * (*frame).min(DRAG_FRAMES) as f32 / DRAG_FRAMES as f32;
        let phase = if *frame > DRAG_FRAMES {
            TouchPhase::Ended
        } else {
            TouchPhase::Moved
        };
        touch_out.write(TouchInput {
            phase,
            position: at,
            window: window_entity,
            force: None,
            id: j.touch_id,
        });
        if phase == TouchPhase::Ended {
            j.drag = None;
            j.mem.dragging = false;
            lifted = true;
        }
    }
    // `ground` projeta um ponto do chão (pixels da simulação → mundo 3D) na tela com a câmera.
    let pending_tap = if lifted { None } else { j.mem.tap.take() };
    if let Some(tap) = pending_tap {
        let ground = |x: f32, y: f32| {
            cam_q
                .single()
                .ok()
                .and_then(|(cam, cam_tf)| cam.world_to_viewport(cam_tf, sim_to_world(x, y)).ok())
        };
        let point = match &tap {
            Tap::Button(action) => button_point(action),
            Tap::Tile(x, y) => ground(*x as f32 * 16.0 + 8.0, *y as f32 * 16.0 + 8.0)
                .ok_or_else(|| format!("tile ({x}, {y}) fora da tela")),
            Tap::Sim(x, y) => {
                ground(*x, *y).ok_or_else(|| format!("ponto ({x:.0}, {y:.0}) fora da tela"))
            }
        };
        match point {
            Ok(p)
                if p.x >= 0.0 && p.y >= 0.0 && p.x <= window.width() && p.y <= window.height() =>
            {
                j.tap_waits = 0;
                j.touch_id += 1;
                j.mem.finger_at = Some(p);
                touch_out.write(TouchInput {
                    phase: TouchPhase::Started,
                    position: p,
                    window: window_entity,
                    force: None,
                    id: j.touch_id,
                });
                j.touch_down = true;
                if !matches!(tap, Tap::Button(_)) {
                    j.mem.reticle_at_tap = None;
                }
            }
            Ok(p) => j.mem.tap_error = Some(format!("{tap:?} cairia fora da janela em {p:?}")),
            Err(_) if matches!(tap, Tap::Button(_)) && j.tap_waits < TAP_WAIT_FRAMES => {
                j.tap_waits += 1;
                j.mem.tap = Some(tap);
            }
            Err(e) => {
                j.tap_waits = 0;
                j.mem.tap_error = Some(e);
            }
        }
    }

    let Some(result) = outcome else { return };
    // Segundas tentativas dos auxiliares de caminhada: escritas, nunca escondidas num PASS.
    if j.mem.replans > 1 {
        j.mem
            .notes
            .push(format!("replanejou o caminho {} vezes", j.mem.replans));
    }
    if j.mem.approach_retries > 0 {
        j.mem.notes.push(format!(
            "esbarrou no alvo e se aproximou de novo {} vez(es)",
            j.mem.approach_retries
        ));
    }
    if j.mem.blocked_for > 0.0 {
        j.mem.notes.push(format!(
            "{:.1} s com o caminho bloqueado",
            j.mem.blocked_for
        ));
    }
    let retries = j.mem.retries + j.mem.replans + j.mem.approach_retries;
    let name = j.steps[j.index].name.clone();
    let env = j.env;
    if env.unsized_frames > 0 {
        j.mem.notes.push(format!(
            "ambiente: a janela ficou sem tamanho por {} quadro(s)",
            env.unsized_frames
        ));
    }
    if env.focus_lost > 0 {
        j.mem.notes.push(format!(
            "ambiente: a janela perdeu o foco {} vez(es)",
            env.focus_lost
        ));
    }
    if env.os_mouse_events > 0 {
        j.mem.notes.push(format!(
            "ambiente: {} evento(s) do mouse real chegaram à janela",
            env.os_mouse_events
        ));
    }
    let notes = std::mem::take(&mut j.mem.notes);
    j.mem.want_mask = 0;
    j.mem.path.clear();
    let (passed, mut detail) = match result {
        Ok(d) => (true, d),
        Err(d) => (false, d),
    };
    if !notes.is_empty() {
        detail.push_str(&format!(" [{}]", notes.join("; ")));
    }
    let caused_by = if passed {
        None
    } else {
        failed_prerequisite(&j.results, &name)
    };
    let status = match (passed, &caused_by) {
        (true, _) => Status::Pass,
        (false, None) => Status::Fail,
        (false, Some(_)) => Status::Cascade,
    };
    let cause = caused_by
        .as_ref()
        .map(|c| format!(" (cascata de {c})"))
        .unwrap_or_default();
    info!(
        "journey {name}: {}{cause} — {detail} ({})",
        status.label(),
        clock(&sim.game)
    );
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Uma janela sem tamanho não tem o que mostrar: pula a captura (e diz isso) em vez de
        // gravar uma imagem vazia.
        if window.physical_width() == 0 || window.physical_height() == 0 {
            j.env.shot_skipped = true;
        } else {
            let shots = dir.join("shots");
            let _ = std::fs::create_dir_all(&shots);
            commands
                .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
                .observe(bevy::render::view::screenshot::save_to_disk(
                    shots.join(format!("{name}.png")),
                ));
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = &mut commands;
    j.results.push(StepResult {
        name,
        status,
        caused_by,
        detail,
        seconds: elapsed,
        clock: clock(&sim.game),
        retries,
        env: j.env,
    });
    j.index += 1;
    j.entered = false;
}

/// Escapa barra invertida e aspas para caber numa string JSON (o relatório é montado à mão,
/// sem biblioteca de JSON).
fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Grava `<dir>/journey.json` e loga o placar.
///
/// O JSON traz: contagens de PASS/FAIL/CASCADE, as causas raiz (as etapas FAIL), a soma das
/// tentativas extras, o tamanho de janela pedido e o do início (e se batem), o total de etapas,
/// uma descrição da forma de entrada, a pasta de saves e uma entrada por etapa (status, causa,
/// segundos, relógio do jogo, tentativas, ambiente e detalhe). No navegador não grava nada.
fn write_report(journey: &Journey, dir: &std::path::Path) {
    let tally = |s: Status| journey.results.iter().filter(|r| r.status == s).count();
    let (passed, failed, cascade) = (
        tally(Status::Pass),
        tally(Status::Fail),
        tally(Status::Cascade),
    );
    let steps: Vec<String> = journey
        .results
        .iter()
        .map(|r| {
            let cause = r.caused_by.as_ref().map(|c| format!("\"caused_by\":\"{}\",", esc(c))).unwrap_or_default();
            let e = r.env;
            format!(
                "  {{\"step\":\"{}\",\"status\":\"{}\",{cause}\"seconds\":{:.2},\"game_clock\":\"{}\",\"retries\":{},\"env\":{{\"unsized_frames\":{},\"focus_lost\":{},\"os_mouse_events\":{},\"screenshot_skipped\":{}}},\"detail\":\"{}\"}}",
                esc(&r.name),
                r.status.label(),
                r.seconds,
                esc(&r.clock),
                r.retries,
                e.unsized_frames,
                e.focus_lost,
                e.os_mouse_events,
                e.shot_skipped,
                esc(&r.detail)
            )
        })
        .collect();
    let (rw, rh) = journey.requested;
    let (sw, sh) = journey.window_at_start.unwrap_or((0, 0));
    let roots: Vec<String> = journey
        .results
        .iter()
        .filter(|r| r.status == Status::Fail)
        .map(|r| format!("\"{}\"", esc(&r.name)))
        .collect();
    let json = format!(
        "{{\n\"passed\":{passed},\n\"failed\":{failed},\n\"cascade\":{cascade},\n\"root_failures\":[{}],\n\"retries\":{},\n\"window\":{{\"requested\":[{rw},{rh}],\"at_start\":[{sw},{sh}],\"matches\":{}}},\n\"total\":{},\n\"input\":\"taps (TouchInput) on button centres and on-screen tiles, animals and villagers; injected key presses (KeyboardInput) for walking, E, Esc, Space and typing; the OS mouse pointer is never moved and no gameplay state is written (teleports are listed per step)\",\n\"save_dir\":\"{}\",\n\"steps\":[\n{}\n]\n}}\n",
        roots.join(","),
        journey.results.iter().map(|r| r.retries).sum::<u32>(),
        (rw, rh) == (sw, sh),
        journey.results.len(),
        esc(&dir.join("saves").display().to_string()),
        steps.join(",\n")
    );
    info!("journey finished: {passed}/{} PASS, {failed} FAIL, {cascade} CASCADE (window {sw}x{sh}, requested {rw}x{rh})", journey.results.len());
    #[cfg(not(target_arch = "wasm32"))]
    let _ = std::fs::write(dir.join("journey.json"), json);
    #[cfg(target_arch = "wasm32")]
    let _ = json;
}

/// Testes da tabela de dependências e da classificação em cascata.
#[cfg(test)]
mod tests {
    use super::*;

    /// Fixa que `NEEDS` só nomeia etapas que existem e rodam antes, e que toda etapa depois da
    /// primeira tem uma entrada.
    #[test]
    fn journey_needs_name_real_earlier_steps() {
        let names: Vec<String> = steps().into_iter().map(|s| s.name).collect();
        for (step, needs) in NEEDS {
            let at = names
                .iter()
                .position(|n| n == step)
                .unwrap_or_else(|| panic!("NEEDS names a step that does not exist: {step}"));
            for need in *needs {
                let before = names
                    .iter()
                    .position(|n| n == need)
                    .unwrap_or_else(|| panic!("{step} needs a step that does not exist: {need}"));
                assert!(before < at, "{step} needs {need}, which runs after it");
            }
        }
        // Toda etapa, exceto a primeira, depende de alguma.
        for name in names.iter().skip(1) {
            assert!(
                NEEDS.iter().any(|(n, _)| n == name),
                "{name} has no entry in NEEDS"
            );
        }
    }

    /// Fixa que a falha de uma dependência CASCADE aponta para a raiz e que uma etapa sem
    /// dependências falhas não tem causa.
    #[test]
    fn a_failure_after_a_failed_prerequisite_is_a_cascade_of_the_root() {
        let r = |name: &str, status: Status, caused_by: Option<&str>| StepResult {
            name: name.into(),
            status,
            caused_by: caused_by.map(Into::into),
            detail: String::new(),
            seconds: 0.0,
            clock: String::new(),
            retries: 0,
            env: EnvLog::default(),
        };
        let results = vec![
            r("13_walk_out_of_barn", Status::Pass, None),
            r("14_walk_into_coop", Status::Fail, None),
            r(
                "15_collect_nest_egg",
                Status::Cascade,
                Some("14_walk_into_coop"),
            ),
            r(
                "16_walk_out_of_coop",
                Status::Cascade,
                Some("14_walk_into_coop"),
            ),
            r("36_walk_into_farmhouse_to_cook", Status::Pass, None),
        ];
        assert_eq!(
            failed_prerequisite(&results, "17_fish_at_the_pond").as_deref(),
            Some("14_walk_into_coop")
        );
        assert_eq!(
            failed_prerequisite(&results, "37_cook_and_eat_omelet").as_deref(),
            Some("14_walk_into_coop")
        );
        assert_eq!(failed_prerequisite(&results, "14_walk_into_coop"), None);
    }
}
